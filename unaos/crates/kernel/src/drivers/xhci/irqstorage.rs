// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// STOR-1 (S1): the storage SERVICE TASK + the BlockRequest submit/complete handshake — the
// interrupt-driven x86 storage spine. See unaos/docs/dev/OS/07_USB_STORAGE/x86_interrupt_storage.md.
//
// The problem this exists to solve: every x86 storage syscall runs IF-masked (SFMASK clears IF on
// `syscall` entry), and the only kernel->sector path is the xHCI Bulk-Only Transport (BOT) pump,
// which `hlt()`s awaiting an asynchronous transfer-completion event. A `hlt` under IF=0 never wakes,
// so an in-handler disk read/write would hang the core. The whole staged-buffer family (U6bx staged
// read / U9x flush queue / U10x op-queue) exists to defer the disk half to an IF=1 context.
//
// This module gives x86 the aarch64 *semantics* (a syscall that blocks on a real transfer completion
// and reads/writes the live volume in place) via a different *mechanism* (interrupt completion + a
// sleeping syscall, since x86 storage is async DMA, not synchronous PIO):
//
//   * one scheduled kernel task — the STORAGE SERVICE TASK — owns the BOT pump. It runs at IF=1 (a
//     normal `sched::spawn`ed task, like the U6bx/U9x/U10x launchers already do their IF=1 drains),
//     so the pump's `hlt` wakes on the storage MSI-X IRQ.
//   * a storage syscall builds a `BlockRequest` on its OWN kernel stack, pushes its address onto
//     `REQ_QUEUE`, wakes the service task (`REQ_READY.post()`), and blocks on the request's own
//     `done` semaphore. `Semaphore::wait` restores the caller's IF snapshot as it switches away, so
//     the handler sleeps with IF=1 SEMANTICS even though it entered IF-masked — the crux that makes
//     it IF-safe. The task is off every run queue while blocked (STATE_BLOCKED), so nothing runs the
//     half-finished syscall on another core, and the frame (hence the request + its semaphore) stays
//     pinned and alive for the whole transfer — the same lifetime trick `Condvar::wait` relies on.
//   * the service task pops the request, runs the transaction (raw sector ops go through the block
//     layer; file ops through `fat.rs` — S2..S4), writes the result, and `done.post()`s, which
//     `make_ready`s the submitter back onto its pinned CPU. All wakeups happen HERE, at IF=1 — never
//     in interrupt context — so the wake-only MSI-X handler stays lock-free (SECURITY / sched.rs:28
//     invariant preserved: handlers never `make_ready`).
//
// The MSI-X handler is UNCHANGED: it still only acks + EOIs to wake the pump's `hlt`. The single BOT
// submitter when this path is active is the service task, so there is exactly one drainer — the
// self-deadlock the IRQ handler avoids today is avoided here by construction.
//
// x86_64 + `irqstorage` only (a compile-time knob; the default build never links this file, so the
// staged path is byte-identical). Metal-PENDING: transfer-event-driven I/O on the 2012 rMBP Panther
// Point xHCI is unproven — a bounded wall-clock timeout in `pump_until_bot_done` surfaces a wedged
// transfer as `BlockError::Io` to the sleeping submitter (it never hangs), and endpoint recovery
// beyond that is explicitly out of scope.

use core::sync::atomic::{AtomicBool, AtomicI32, AtomicU8, Ordering};

use alloc::collections::VecDeque;
use crate::sync::Mutex as SpinMutex;

use crate::arch::sched::{self, Semaphore, PRIO_NORMAL};
use crate::drivers::block;

/// Upper bound on a file name carried in a request. DIRNS (LEDGER SO20) widened it from `12` — a
/// dotted 8.3 LEAF — to `40`, a PATH, matching the syscall layer's `MAX_NAME` on both arches. This
/// bound is where x86's EL0 namespace was flattened at the TRANSPORT layer rather than at the
/// resolver: a request could not CARRY `/apps/STAT.ELF` even once something was willing to walk it.
/// The cost is 28 bytes on one `BlockRequest`, which lives on the submitter's kernel stack for the
/// duration of one blocked syscall — never an array, never static.
pub const NAME_MAX: usize = 40;

/// The kind of transaction a `BlockRequest` carries. S1: the raw single-sector ops (the block-layer
/// primitive + the `bx-blockreq` self-test). S2: `ReadFile` (a live in-place file-range read,
/// resolved BY NAME on the live volume). S3: `WriteFile` (in-place write-through). S4: the ALLOCATOR
/// ops (`Create`/`Grow`/`Delete`) — grow/create/delete run SYNCHRONOUSLY in-syscall via `fat.rs`, out
/// of the IF-masked handler, retiring the U10x deferred op-queue when the knob is on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BlockOp {
    /// Raw sector read: read one block at `lba` into `buf[..len]`.
    Read,
    /// Raw sector write: write `buf[..len]` (zero-padded to the block size) to the block at `lba`.
    Write,
    /// File-range read: resolve `name` on the live volume (`find_located`), then `read_at(cluster,
    /// on-disk size, offset, .., len)` into `buf`. Returns the byte count read (`>= 0`), or `-EIO`.
    ReadFile,
    /// File-range write-through: resolve `name`, then `write_at(cluster, on-disk size, offset,
    /// buf[..len])` IN PLACE (never grows/allocs/touches the dir or FAT). Returns the byte count
    /// written (`>= 0`), or `-EIO`.
    WriteFile,
    /// S4a CREATE: idempotently create a 0-length root-directory entry for `name` — `find_located`
    /// FIRST (idempotent: an already-present name is left untouched), else `create_in_root(name,
    /// 0x20)`. Allocates NO clusters, touches only the one directory sector. Returns `0` (present or
    /// created) or `-EIO`.
    Create,
    /// S4b GROW: resolve `name`, then `write_grow(first_cluster, on-disk size, dir_lba, dir_off,
    /// offset, buf[..len])` — extend the file past EOF (alloc + zero-fill + chain, RMW the data, bump
    /// the dir size LAST), or overwrite in place when the write stays within EOF. Returns the byte
    /// count written (`>= 0`), or `-EIO`.
    Grow,
    /// S4c DELETE: resolve `name`, then `delete_located(dir_lba, dir_off, first_cluster)` (dir entry
    /// `0xE5` FIRST, then free the whole chain in all FAT copies). Idempotent — a `name` already
    /// absent returns `0`. Returns `0` (deleted or already gone) or `-EIO`.
    Delete,
    /// S7 STAT: resolve `name` on the live volume (`find_located`) and return its ON-DISK SIZE (`>= 0`,
    /// bytes) — the one fact the IF-masked syscall handler cannot get itself (it can't mount/walk the
    /// FAT). `sys_open`'s arbitrary-file path submits this to size the read-only descriptor it opens over
    /// a PRE-EXISTING on-disk file that is neither staged nor a U10 name. `-ENOENT` (absent, or a
    /// directory — the file-open path never opens a dir), `-EIO` (no volume / I/O error / a size that does
    /// not fit the `i32` result channel). Allocates nothing, touches no sector beyond the directory walk.
    Stat,
    /// DIRNS (LEDGER SO20) MKDIR: create the DIRECTORY `name` names, walking to its parent through
    /// the shared resolver and calling `fat::create_dir` there. IDEMPOTENT — a leaf that is already a
    /// directory returns `0`; a leaf that exists as a FILE is `-ENOTDIR`, never an overwrite.
    ///
    /// Why the service task and not the syscall: x86's IF-masked handler cannot mount or walk the FAT
    /// (see `Stat`), so every namespace mutation on this arch belongs to the ONE task that drains this
    /// queue — which is also what keeps it serialized (`fs/fat.rs`'s X86 FAT-MUTATOR ROSTER row 3, the
    /// single writer). This op adds no new writer and therefore no new roster row.
    ///
    /// It is NOT a syscall: no `SYS_MKDIR` number is minted by this arc. Its callers are kernel-side —
    /// the DIRNS fixture builds the tree it then opens through the real `SYS_OPEN`.
    MkDir,
    /// DIRNS (LEDGER SO20) RMDIR: remove the DIRECTORY `name` names. `MkDir`'s twin and, for a
    /// fixture, its whole point — a witness that plants a tree and cannot remove it is a witness that
    /// changes the volume it is measuring. IDEMPOTENT (already absent -> `0`); a leaf that is a FILE is
    /// `-ENOTDIR`; a NON-EMPTY directory is refused by `fat::remove_dir` and surfaces as `-EIO`. Same
    /// single-writer context as `MkDir` (roster row 3), so it adds no roster row either.
    RmDir, Rename, // STOR-2 (B185): RENAME a root file IN PLACE — see `submit_rename` at the file tail. ⚠ SAME-LINE fold.
}

/// A storage transaction submitted to the service task. It lives on the SUBMITTER'S kernel stack:
/// the submitter is blocked in `done.wait()` for the whole transfer, so the frame is pinned and the
/// raw pointer the service task dereferences stays valid (the `Condvar::wait`/`done_sem` lifetime
/// discipline). `result` carries the outcome the syscall returns: `>= 0` is a byte count / success,
/// `< 0` is a negative errno.
pub struct BlockRequest {
    pub op: BlockOp,
    /// Raw ops: the target LBA. File ops: unused.
    pub lba: u64,
    /// File ops: the byte offset within the file the read/write starts at.
    pub offset: u32,
    /// The data buffer — ALWAYS a KERNEL address (the submitter's kernel stack, in the shared kernel
    /// half). It is NOT the ring-3 buffer: the user window lives in the submitter's private CR3
    /// (PML4[2]), unreachable by the service task under the kernel CR3, so a file syscall BOUNCES —
    /// the IF-masked handler copies user<->this kernel buffer, and the service task only ever touches
    /// this kernel buffer. Raw ops / the self-test pass a kernel stack buffer directly.
    pub buf: *mut u8,
    /// Bytes to transfer (raw ops: the block size; file ops: the requested/available byte count).
    pub len: usize,
    /// File ops: the 8.3 name to resolve on the live volume (`name[..name_len]`).
    pub name: [u8; NAME_MAX],
    pub name_len: usize,
    /// File ops: the folder a bare name starts in (`fs::battery::top` of the SUBMITTER: this service task is nobody's
    /// battery), 0 = the volume's root, [`NO_TOP`] = refuse. An absolute name always starts at the root.
    pub top: u32,
    /// `block::usb_publish_gen` when `top` was read: a folder's cluster number is of that disk only.
    pub of: u64,
    /// Outcome: `>= 0` a byte count / 0 success, `< 0` a negative errno. Written by the service task
    /// (Release) before `done.post()`; read by the submitter (Acquire) after `done.wait()` returns.
    pub result: AtomicI32,
    /// The submitter blocks here; the service task posts it on completion. Must be `init()`ed by the
    /// submitter before `submit()` (reserve the waiter list so the park-side push never reallocates).
    pub done: Semaphore,
}

impl BlockRequest {
    /// A fresh raw-op request. The submitter fills `buf`/`len`, calls `done.init()`, then `submit()`.
    pub const fn new_raw(op: BlockOp, lba: u64, buf: *mut u8, len: usize) -> Self {
        BlockRequest {
            op,
            lba,
            offset: 0,
            buf,
            len,
            name: [0u8; NAME_MAX],
            name_len: 0,
            top: 0,
            of: 0,
            result: AtomicI32::new(0),
            done: Semaphore::new(0),
        }
    }

    /// A fresh file-op request over `name[..name_len]` at byte `offset`, `len` bytes to/from the
    /// KERNEL buffer `buf`. The submitter calls `done.init()` then `submit()`.
    pub fn new_file(op: BlockOp, name: &[u8], offset: u32, buf: *mut u8, len: usize) -> Self {
        let of = block::usb_publish_gen(); // before `top`
        let mut nb = [0u8; NAME_MAX];
        let n = name.len().min(NAME_MAX);
        nb[..n].copy_from_slice(&name[..n]);
        BlockRequest {
            op,
            lba: 0,
            offset,
            buf,
            len,
            name: nb,
            name_len: n,
            top: if name.first() == Some(&b'/') { 0 } else { crate::fs::battery::top().unwrap_or(NO_TOP) },
            of,
            result: AtomicI32::new(0),
            done: Semaphore::new(0),
        }
    }
}

/// `BlockRequest::top` of a boot-battery program that outlived its folder: no name of its resolves.
const NO_TOP: u32 = u32::MAX;

/// Negative errno the block layer's failures map to (matches the syscall layer's `EIO`).
const EIO: i32 = -5;
/// S7: "no such file" — a `Stat` of a name absent from the live volume (or naming a directory). Distinct
/// from `EIO` so the syscall layer maps it to `-ENOENT` (name not found) vs. `-EIO` (a real I/O error).
/// Matches the syscall layer's `ENOENT`.
const ENOENT: i32 = -2;
/// DIRNS (LEDGER SO20): a PATH component that is a FILE, or a `MkDir` whose leaf already exists as one.
/// The namespace gave these ops a vocabulary they did not need while every name was a root leaf; kept
/// DISTINCT from `ENOENT` because "the parent is not a directory" and "it is not there" send a caller
/// to different fixes. Matches the syscall layer's `ENOTDIR`.
const ENOTDIR: i32 = -20;
/// DIRNS: a malformed EL0 path — no leaf at all (`""`, `"/"`), a leaf not representable as 8.3, or a
/// REFUSED `..` component. Matches the syscall layer's `EINVAL`.
const EINVAL: i32 = -22; #[cfg(feature = "login")] const EACCES: i32 = -13; // LOGIN13 M4 — `El0LocateError::KernelOwned` (the credential file): permission, not a malformed path. Matches the syscall layer's `EACCES`. ⚠ LINE-NEUTRAL fold.

/// The submission queue: raw `*mut BlockRequest` addresses (stored as `usize` so the static is
/// `Sync` — the scheduler's `park_waiters` idiom). Pushed by submitters (IF already masked in the
/// syscall handler), popped by the service task; never held across I/O, so it is a short spinlock.
static REQ_QUEUE: SpinMutex<VecDeque<usize>> = SpinMutex::new(VecDeque::new());

/// Counts pending requests: a submitter `post`s after pushing; the service task `wait`s before
/// popping. post-before-push-visible is impossible (push precedes post in program order; the
/// semaphore's lock release/acquire orders it before the service task's pop), so a `wait()` return
/// always finds its request.
static REQ_READY: Semaphore = Semaphore::new(0);

/// One-shot spawn guard for the service task.
static SERVICE_STARTED: AtomicBool = AtomicBool::new(false);
/// WITCORE: one-shot guard for the "no lock-safe core" decline line. `start_service_once` is called
/// once per device-service pass, so the decline must announce itself exactly once, not per pass.
static SERVICE_DECLINED: AtomicBool = AtomicBool::new(false);
/// One-shot guard for the `bx-blockreq` self-test.
static SELFTEST_DONE: AtomicBool = AtomicBool::new(false);
/// The self-test's verdict, recorded in memory as well as printed — so the witness is deterministic
/// even on the run where the best-effort console drops the verdict line under multi-AP contention
/// (the documented U8x/U10x console-drop). `0` = not run, `1` = PASS, `2` = FAIL. Readable via
/// `selftest_verdict()` for a stable re-print / metal-bench check.
static SELFTEST_RESULT: AtomicU8 = AtomicU8::new(0);
/// Best-effort bound so the queue never reallocates under the spinlock (reserved at spawn).
const REQ_QUEUE_CAP: usize = 16;

/// Submit a request and BLOCK until the service task completes it, then return its `result`. Called
/// from the submitter's context (the IF-masked syscall handler, or the self-test kernel task). MUST
/// be on a scheduled task — the block needs a `current` to switch away from; off one (the unscheduled
/// BSP) `done.wait()` returns false without blocking and we fall through with whatever `result` holds
/// (a caller off a scheduled task is a bug — the syscall paths always run on an AP task).
///
/// SAFETY: `req` must point at a live `BlockRequest` that outlives the call — it does, because the
/// caller is blocked in `done.wait()` for the whole transfer, pinning the stack frame it lives in.
/// The caller must have `done.init()`ed it (reserve the single-waiter capacity).
pub unsafe fn submit(req: *mut BlockRequest) -> i32 {
    // Push the address, then wake the service task. The REQ_QUEUE hold MUST be IRQ-masked: the service
    // task pops it at IF=1 and is timer-preemptible there, and run queues are per-CPU with no steal, so
    // a same-core submitter spinning at IF=0 against a preempted holder would deadlock the core (the
    // `sched.rs:31` "a lock holder can't be preempted" invariant a plain spinlock relies on). Mask BOTH
    // sides, scoped to the O(1) push — the mask ENDS here, never across the pump's `hlt`. A syscall
    // submitter already runs IF=0 (no-op); this closes the window for an IF=1 kernel-task submitter
    // (the self-test / any future one).
    x86_64::instructions::interrupts::without_interrupts(|| {
        REQ_QUEUE.lock().push_back(req as usize);
    });
    REQ_READY.post();
    // Block until the service task posts. On a scheduled task this restores the caller's IF snapshot
    // across the switch (IF-safe even though the handler entered IF=0). A submitter MUST be a scheduled
    // task — an off-scheduler `false` (no `current` to block) would leave the request queued for the
    // service task to DMA/post into a since-freed stack frame, so fail loud rather than dangle it
    // (unreachable today: every caller runs on an AP task).
    assert!(
        unsafe { (*req).done.wait() },
        "irqstorage::submit called off a scheduled task — the request would dangle"
    );
    unsafe { (*req).result.load(Ordering::Acquire) }
}

/// S2 helper the syscall layer calls: read `want` bytes of file `name` at byte `offset` from the
/// LIVE volume into the KERNEL buffer `kbuf`, returning the byte count (`>= 0`) or `-EIO`. Blocks the
/// caller on the service task. The caller then copies `kbuf` out to the ring-3 destination (the
/// bounce — `kbuf` is reachable by the service task; the user VA is not).
///
/// SAFETY: `kbuf` must be a live kernel buffer of at least `want` bytes on the caller's stack (pinned
/// while it blocks). The caller must be a scheduled task (so it can block).
pub unsafe fn submit_read_file(name: &[u8], offset: u32, kbuf: *mut u8, want: usize) -> i32 {
    let mut req = BlockRequest::new_file(BlockOp::ReadFile, name, offset, kbuf, want);
    req.done.init();
    unsafe { submit(&mut req as *mut BlockRequest) }
}

/// S3 helper the syscall layer calls: write `len` bytes at byte `offset` of file `name` on the LIVE
/// volume, IN PLACE, from the KERNEL buffer `kbuf` (into which the handler has already bounced the
/// ring-3 source). Returns the byte count written (`>= 0`) or `-EIO`. Blocks the caller on the
/// service task.
///
/// SAFETY: `kbuf` must be a live kernel buffer of at least `len` bytes on the caller's stack. The
/// caller must be a scheduled task.
pub unsafe fn submit_write_file(name: &[u8], offset: u32, kbuf: *mut u8, len: usize) -> i32 {
    let mut req = BlockRequest::new_file(BlockOp::WriteFile, name, offset, kbuf, len);
    req.done.init();
    unsafe { submit(&mut req as *mut BlockRequest) }
}

/// S4a helper the syscall layer calls: idempotently CREATE a 0-length root-directory entry for `name`
/// on the LIVE volume. Returns `0` (present or created) or `-EIO`. Blocks the caller on the service
/// task. No data buffer (a 0-length file owns no clusters).
///
/// SAFETY: the caller must be a scheduled task (so it can block on the service task).
pub unsafe fn submit_create(name: &[u8]) -> i32 {
    let mut req = BlockRequest::new_file(BlockOp::Create, name, 0, core::ptr::null_mut(), 0);
    req.done.init();
    unsafe { submit(&mut req as *mut BlockRequest) }
}

/// S4b helper the syscall layer calls: GROW file `name` on the LIVE volume — write `len` bytes at byte
/// `offset` from the KERNEL buffer `kbuf` (into which the handler has already bounced the ring-3
/// source), extending the file (alloc + chain) when the write runs past EOF. Returns the byte count
/// written (`>= 0`) or `-EIO`. Blocks the caller on the service task.
///
/// SAFETY: `kbuf` must be a live kernel buffer of at least `len` bytes on the caller's stack. The
/// caller must be a scheduled task.
pub unsafe fn submit_grow(name: &[u8], offset: u32, kbuf: *mut u8, len: usize) -> i32 {
    let mut req = BlockRequest::new_file(BlockOp::Grow, name, offset, kbuf, len);
    req.done.init();
    unsafe { submit(&mut req as *mut BlockRequest) }
}

/// S4c helper the syscall layer calls: DELETE file `name` from the LIVE volume (`0xE5` the dir entry,
/// free the chain in all FAT copies). Idempotent — a `name` already absent returns `0`. Returns `0`
/// (deleted or already gone) or `-EIO`. Blocks the caller on the service task.
///
/// SAFETY: the caller must be a scheduled task (so it can block on the service task).
pub unsafe fn submit_delete(name: &[u8]) -> i32 {
    let mut req = BlockRequest::new_file(BlockOp::Delete, name, 0, core::ptr::null_mut(), 0);
    req.done.init();
    unsafe { submit(&mut req as *mut BlockRequest) }
}

/// S7 helper the syscall layer calls: STAT file `name` on the LIVE volume — return its on-disk size
/// (`>= 0`, bytes) or a negative errno (`-ENOENT` absent / a directory, `-EIO` no volume / I/O error /
/// size overflow). Blocks the caller on the service task. No data buffer (a stat reads only the
/// directory). The arbitrary-file `sys_open` path uses the size to bound the read-only descriptor's EOF.
///
/// SAFETY: the caller must be a scheduled task (so it can block on the service task).
pub unsafe fn submit_stat(name: &[u8]) -> i32 {
    let mut req = BlockRequest::new_file(BlockOp::Stat, name, 0, core::ptr::null_mut(), 0);
    req.done.init();
    unsafe { submit(&mut req as *mut BlockRequest) }
}

/// DIRNS (LEDGER SO20) helper: MKDIR the directory `name` (a path) on the live volume. `0` on success
/// (created, or already a directory), `-ENOTDIR` when the leaf exists as a file, `-ENOENT` when a
/// parent component is absent, `-EINVAL` on a malformed path, `-EIO` otherwise. Blocks the caller on
/// the service task. No data buffer.
///
/// SAFETY: the caller must be a scheduled task (so it can block on the service task).
pub unsafe fn submit_mkdir(name: &[u8]) -> i32 {
    let mut req = BlockRequest::new_file(BlockOp::MkDir, name, 0, core::ptr::null_mut(), 0);
    req.done.init();
    unsafe { submit(&mut req as *mut BlockRequest) }
}

/// DIRNS (LEDGER SO20) helper: RMDIR the directory `name` (a path) on the live volume. `0` on success
/// (removed, or already absent), `-ENOTDIR` when the name is a file, `-EIO` when it is not empty.
/// Blocks the caller on the service task. No data buffer.
///
/// SAFETY: the caller must be a scheduled task (so it can block on the service task).
pub unsafe fn submit_rmdir(name: &[u8]) -> i32 {
    let mut req = BlockRequest::new_file(BlockOp::RmDir, name, 0, core::ptr::null_mut(), 0);
    req.done.init();
    unsafe { submit(&mut req as *mut BlockRequest) }
}

/// The service task body: pop one request, run it at IF=1, post the submitter. A normal scheduled
/// kernel task, so its `hlt` inside the BOT pump wakes on the storage MSI-X. Never returns (the
/// infinite loop makes the effective type `!`; `spawn` wants a `fn(usize)`, so it is left `()`).
fn service_task(_: usize) {
    // Cache the mounted volume's GEOMETRY across requests (the BPB fields are stable for the boot;
    // the FAT/dir/data are re-read fresh per op through the block layer, so a create/delete is always
    // seen). Lazily mounted on the first file op. Raw ops never touch it.
    let mut fs: Option<crate::fs::fat::FatFs> = None;
    loop {
        // Block until a request is queued. A counting semaphore, so each `wait()` return pairs with
        // exactly one queued request; a (should-not-happen) empty pop just loops back to wait.
        if !REQ_READY.wait() {
            // Off a scheduled task — impossible for this spawned task, but never busy-spin.
            sched::yield_now();
            continue;
        }
        // MF1: mask IF across the O(1) pop (see `submit`) — the service task runs IF=1 and is
        // preemptible, so a plain spinlock hold here could be preempted and deadlock a same-core
        // submitter. The mask ends BEFORE `service_one` — the pump's `hlt` runs IF=1 (the whole point).
        let addr = x86_64::instructions::interrupts::without_interrupts(|| REQ_QUEUE.lock().pop_front());
        let Some(addr) = addr else { continue };
        let req = addr as *mut BlockRequest;
        // SAFETY: the submitter is blocked in `done.wait()`, so `*req` is pinned + live until we post.
        let result = unsafe { service_one(&mut *req, &mut fs) };
        unsafe {
            (*req).result.store(result, Ordering::Release);
            (*req).done.post();
        }
    }
}

/// Mount the volume once, caching its geometry; return a reference for the file ops. `None` if no FAT
/// volume is present (the caller then fails the request `-EIO`).
/// `top` is the request's ([`BlockRequest::top`]), set on every call: the cache is shared by all submitters.
/// IRQTOP (SR10865): with another disk in place since the request was made (`of`), its folder is not on it: refused.
fn mounted<'a>(fs: &'a mut Option<crate::fs::fat::FatFs>, top: u32, of: u64) -> Option<&'a crate::fs::fat::FatFs> {
    if top == NO_TOP || (top != 0 && of != block::usb_publish_gen()) {
        return None;
    }
    // IRQSWAP (SR10847): another disk may stand where the cached one did.
    static OF: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
    let now = block::usb_publish_gen();
    if OF.swap(now, Ordering::AcqRel) != now {
        *fs = None;
    }
    if fs.is_none() {
        *fs = crate::fs::fat::mount().ok();
    }
    *fs = fs.take().map(|f| f.rooted_in(top));
    fs.as_ref()
}

/// Run one request to completion at IF=1 and return the submitter's `result`. Raw sector ops go
/// through the block layer; file ops resolve the name on the live volume and use `fat.rs` (both
/// lock the controller + drive the BOT pump, which wakes because we run IF=1). A timeout surfaces as
/// `BlockError::Io`/`FatError` -> `EIO` — never a hang.
fn service_one(req: &mut BlockRequest, fs: &mut Option<crate::fs::fat::FatFs>) -> i32 {
    match req.op {
        BlockOp::Read => {
            let buf = unsafe { core::slice::from_raw_parts_mut(req.buf, req.len) };
            match block::read_block(req.lba, buf) {
                Ok(n) => n as i32,
                Err(_) => EIO,
            }
        }
        BlockOp::Write => {
            let buf = unsafe { core::slice::from_raw_parts(req.buf, req.len) };
            match block::write_block(req.lba, buf) {
                Ok(()) => req.len as i32,
                Err(_) => EIO,
            }
        }
        BlockOp::ReadFile => service_read_file(req, fs),
        BlockOp::WriteFile => service_write_file(req, fs),
        BlockOp::Create => service_create_file(req, fs),
        BlockOp::Grow => service_grow_file(req, fs),
        BlockOp::Delete => service_delete_file(req, fs),
        BlockOp::Stat => service_stat_file(req, fs),
        BlockOp::MkDir => service_mkdir(req, fs),
        BlockOp::RmDir => service_rmdir(req, fs), BlockOp::Rename => service_rename(req, fs), // STOR-2. ⚠ SAME-LINE fold.
    }
}

/// DIRNS (LEDGER SO20): resolve a request's `name` as a PATH to an existing FILE. This is the one
/// place the file ops below turn a name into an entry, and it calls [`crate::fs::vfs::el0_locate`] —
/// the SAME resolver `arch/aarch64/syscall.rs`'s `sys_open` calls. That shared call is the whole
/// point of the arc: before it, aarch64 walked directories (knob-on) while x86 resolved a root 8.3
/// leaf here, so "what does this path mean" had two answers on one OS.
///
/// A bare leaf resolves `(parent = 0, leaf)` and therefore walks exactly the `find_located(name)`
/// this replaces — every pre-DIRNS x86 file op is byte-identical in behaviour. `..` is refused by the
/// resolver, so it is refused here too, and the refusal is counted on the same boot-wide witness.
/// Directories are rejected by the callers, not here, because `MkDir` wants the opposite answer.
fn resolve_path(fs: &crate::fs::fat::FatFs, name: &str) -> Option<(crate::fs::fat::DirEntry, u64, usize)> {
    let mut created = false;
    crate::fs::vfs::el0_locate(fs, name, false, &mut created).ok()
}

/// S2: a live in-place file-range read. Resolve `name` on the live volume, then `read_at` its
/// on-disk chain at `[offset, offset+len)` into the kernel bounce buffer. Returns the byte count
/// delivered (`>= 0`), or `-EIO` (no volume / not found / a directory / an I/O error). The syscall
/// already clamped `len` to the descriptor's EOF; `read_at` re-clamps to the live on-disk size.
fn service_read_file(req: &mut BlockRequest, fs: &mut Option<crate::fs::fat::FatFs>) -> i32 {
    let Some(fs) = mounted(fs, req.top, req.of) else { return EIO };
    let Ok(name) = core::str::from_utf8(&req.name[..req.name_len]) else { return EIO };
    // DIRNS: a PATH through the shared resolver (a bare leaf walks the old `find_located` exactly).
    let Some((de, _lba, _off)) = resolve_path(fs, name).filter(|t| !t.0.is_dir) else { return EIO };
    let mut out: alloc::vec::Vec<u8> = alloc::vec::Vec::new();
    if fs
        .read_at(de.first_cluster(), de.size, req.offset, &mut out, req.len)
        .is_err()
    {
        return EIO;
    }
    let n = out.len().min(req.len);
    unsafe {
        core::ptr::copy_nonoverlapping(out.as_ptr(), req.buf, n);
    }
    n as i32
}

/// S3: a live in-place file-range write-through. Resolve `name` on the live volume, then `write_at`
/// its on-disk chain at `[offset, offset+len)` from the kernel bounce buffer. `write_at` is strictly
/// bounded — it never grows the file, allocs/frees clusters, or touches the directory/FAT — so this
/// persists a bounded overwrite synchronously. Returns the byte count written (`>= 0`), or `-EIO`.
fn service_write_file(req: &mut BlockRequest, fs: &mut Option<crate::fs::fat::FatFs>) -> i32 {
    let Some(fs) = mounted(fs, req.top, req.of) else { return EIO };
    let Ok(name) = core::str::from_utf8(&req.name[..req.name_len]) else { return EIO };
    // DIRNS: a PATH through the shared resolver (a bare leaf walks the old `find_located` exactly).
    let Some((de, _lba, _off)) = resolve_path(fs, name).filter(|t| !t.0.is_dir) else { return EIO };
    let data = unsafe { core::slice::from_raw_parts(req.buf, req.len) };
    match fs.write_at(de.first_cluster(), de.size, req.offset, data) {
        Ok(w) => w as i32,
        Err(_) => EIO,
    }
}

/// S4a: idempotently CREATE a 0-length root-directory entry for `name` on the live volume. `find_located`
/// FIRST — an already-present name (a re-submit, or a metal card that still holds it) is left untouched
/// (the `create_in_root` "caller must confirm absent" contract; never plant a duplicate 8.3 slot) — else
/// `create_in_root(name, 0x20)`. Allocates NO clusters. Returns `0` (present or created) or `-EIO`.
fn service_create_file(req: &mut BlockRequest, fs: &mut Option<crate::fs::fat::FatFs>) -> i32 {
    let Some(fs) = mounted(fs, req.top, req.of) else { return EIO };
    let Ok(name) = core::str::from_utf8(&req.name[..req.name_len]) else { return EIO };
    // DIRNS: one call does BOTH halves — the shared resolver locates the leaf in its parent and, when
    // absent, creates it there (`create_in_dir`, which for the root IS `create_in_root`). The
    // idempotence this op has always promised is now structural rather than a `find_located` first
    // step: `el0_locate` only creates on a NotFound, so an already-present name is returned untouched
    // and no duplicate 8.3 slot can be planted. A real I/O error still never creates over it.
    let mut created = false;
    match crate::fs::vfs::el0_locate(fs, name, true, &mut created) {
        Ok(_) => 0, // present or created
        Err(crate::fs::vfs::El0LocateError::NotADirectory) => ENOTDIR, #[cfg(feature = "login")] Err(crate::fs::vfs::El0LocateError::KernelOwned) => EACCES, // LOGIN13 M4
        Err(_) => EIO,
    }
}

/// S4b: GROW file `name` on the live volume via `write_grow` — resolve its on-disk directory location +
/// chain head + size, then extend (alloc + zero-fill + chain, RMW the data, bump the dir size LAST) or
/// overwrite in place. Bounded by the caller's one-page grow. Returns the byte count written (`>= 0`) or
/// `-EIO` (no volume / not found / a directory / an I/O error). `write_grow` publishes the new size +
/// chain head to the directory itself.
fn service_grow_file(req: &mut BlockRequest, fs: &mut Option<crate::fs::fat::FatFs>) -> i32 {
    let Some(fs) = mounted(fs, req.top, req.of) else { return EIO };
    let Ok(name) = core::str::from_utf8(&req.name[..req.name_len]) else { return EIO };
    // DIRNS: a PATH through the shared resolver (a bare leaf walks the old `find_located` exactly).
    let Some((de, lba, off)) = resolve_path(fs, name).filter(|t| !t.0.is_dir) else { return EIO };
    let data = unsafe { core::slice::from_raw_parts(req.buf, req.len) };
    match fs.write_grow(de.first_cluster(), de.size, lba, off, req.offset, data) {
        Ok((w, _ns, _nf)) => w as i32,
        Err(_) => EIO,
    }
}

/// S4c: DELETE file `name` from the live volume via `delete_located` (dir entry `0xE5` FIRST, then free
/// the whole chain in ALL FAT copies — crash-safe order). IDEMPOTENT: a `name` already absent returns
/// `0` (the last-close delete of an already-reaped file, or a metal re-run), so a benign double-delete
/// never surfaces as an error. Returns `0` (deleted or already gone) or `-EIO` (an I/O error).
fn service_delete_file(req: &mut BlockRequest, fs: &mut Option<crate::fs::fat::FatFs>) -> i32 {
    let Some(fs) = mounted(fs, req.top, req.of) else { return EIO };
    let Ok(name) = core::str::from_utf8(&req.name[..req.name_len]) else { return EIO };
    // DIRNS: resolved as a PATH. The three outcomes are unchanged — delete a file, refuse a directory,
    // treat an absent name as already done — but the resolver's error space says WHICH, so a missing
    // intermediate directory is `NotFound` (idempotent success, the name is certainly gone) and is not
    // confused with an I/O error the way a flat `find_located` miss would have been.
    let mut created = false;
    match crate::fs::vfs::el0_locate(fs, name, false, &mut created) {
        Ok((de, lba, off)) if !de.is_dir => match fs.delete_located(lba, off, de.first_cluster()) {
            Ok(_) => 0,
            Err(_) => EIO,
        },
        Ok(_) => EIO, // a directory under this name — never delete it via the file path
        Err(crate::fs::vfs::El0LocateError::NotFound) => 0, // already gone — idempotent
        #[cfg(feature = "login")] Err(crate::fs::vfs::El0LocateError::KernelOwned) => EACCES, Err(_) => EIO, // LOGIN13 M4 — the credential file is refused as permission, never as an I/O error
    }
}

/// S7: STAT file `name` on the live volume — resolve it (`find_located`) and return its on-disk SIZE
/// (`>= 0`, bytes), the EOF bound `sys_open`'s arbitrary-file path gives the read-only descriptor it
/// opens. A directory under this name is `-ENOENT` (the file path never opens a dir, mirroring
/// `service_read_file`'s `!is_dir` gate). A size that would not fit the `i32` result channel (`>
/// i32::MAX`) is `-EIO` — a >2 GiB arbitrary file is not openable via this path (documented S7 bound;
/// no demo/test file approaches it). Absent -> `-ENOENT`; a real mount/I/O error -> `-EIO`. Reads only
/// the directory (via `find_located`), allocates nothing.
fn service_stat_file(req: &mut BlockRequest, fs: &mut Option<crate::fs::fat::FatFs>) -> i32 {
    let Some(fs) = mounted(fs, req.top, req.of) else { return EIO };
    let Ok(name) = core::str::from_utf8(&req.name[..req.name_len]) else { return EIO };
    // DIRNS: resolved as a PATH — this is the call that gives x86's `SYS_OPEN` a directory namespace.
    // `sys_open`'s dynamic arm submits the whole path here and sizes the descriptor off the answer, so
    // `SYS_OPEN("/apps/STAT.ELF")` now resolves the same tree the aarch64 syscall walks in-process.
    let mut created = false;
    match crate::fs::vfs::el0_locate(fs, name, false, &mut created) {
        Ok((de, _lba, _off)) if !de.is_dir => {
            if de.size > i32::MAX as u32 {
                return EIO; // the size does not fit the i32 result channel — not openable via S7
            }
            de.size as i32 // >= 0: the on-disk byte size
        }
        Ok(_) => ENOENT, // a directory under this name — not an openable file
        Err(crate::fs::vfs::El0LocateError::NotFound) => ENOENT, // absent from the live volume
        Err(crate::fs::vfs::El0LocateError::NotADirectory) => ENOTDIR, // a component that is a file
        Err(crate::fs::vfs::El0LocateError::Invalid) => EINVAL, // no leaf, or a refused `..`
        #[cfg(feature = "login")] Err(crate::fs::vfs::El0LocateError::KernelOwned) => EACCES, Err(_) => EIO, // a real mount / I/O error; LOGIN13 M4 — the credential file is `-EACCES`, typed
    }
}

/// DIRNS (LEDGER SO20): MKDIR — create the directory `name` names, through the shared resolver's walk
/// to its parent. Idempotent (already a directory -> `0`); a leaf that exists as a FILE is `-ENOTDIR`.
/// This is the op that lets x86 BUILD the tree its path opens then walk, so the DIRNS fixture proves
/// the namespace end to end on this arch instead of depending on what the media script happened to
/// stage. Single-writer by construction: it runs on this task, roster row 3.
fn service_mkdir(req: &mut BlockRequest, fs: &mut Option<crate::fs::fat::FatFs>) -> i32 {
    let Some(fs) = mounted(fs, req.top, req.of) else { return EIO };
    let Ok(name) = core::str::from_utf8(&req.name[..req.name_len]) else { return EIO };
    match crate::fs::vfs::el0_mkdir(fs, name) {
        Ok(_) => 0, // created, or already a directory
        Err(crate::fs::vfs::El0LocateError::NotADirectory) => ENOTDIR,
        Err(crate::fs::vfs::El0LocateError::NotFound) => ENOENT, // a parent component is absent
        Err(crate::fs::vfs::El0LocateError::Invalid) => EINVAL,
        Err(_) => EIO,
    }
}

/// DIRNS (LEDGER SO20): RMDIR — `MkDir`'s twin, so a fixture that plants a tree can remove it and
/// leave the volume as it found it. Idempotent; a FILE under the name is `-ENOTDIR`; a non-empty
/// directory is refused by `fat::remove_dir` (it scans rather than orphaning a chain) and reports
/// `-EIO`. Single-writer by construction: it runs on this task, roster row 3.
fn service_rmdir(req: &mut BlockRequest, fs: &mut Option<crate::fs::fat::FatFs>) -> i32 {
    let Some(fs) = mounted(fs, req.top, req.of) else { return EIO };
    let Ok(name) = core::str::from_utf8(&req.name[..req.name_len]) else { return EIO };
    match crate::fs::vfs::el0_rmdir(fs, name) {
        Ok(_) => 0, // removed, or already absent
        Err(crate::fs::vfs::El0LocateError::NotADirectory) => ENOTDIR,
        Err(crate::fs::vfs::El0LocateError::NotFound) => 0, // a parent is gone, so the dir is too
        Err(crate::fs::vfs::El0LocateError::Invalid) => EINVAL,
        Err(_) => EIO,
    }
}

/// Spawn the storage service task once, on an online AP, when a block device is present. Idempotent
/// (one-shot). Called from the x86 main loop under the `irqstorage` knob — BEFORE any storage syscall
/// can submit (the storage fixtures gate on the same block-device presence and run later in the loop).
/// Returns `true` once the task is (or was already) running.
pub fn start_service_once() -> bool {
    if SERVICE_STARTED.load(Ordering::Acquire) {
        return true;
    }
    if block::info().is_none() {
        return false; // retry next loop iteration until storage enumerates
    }
    // WITCORE: `xhci_worker_cpu`, NOT `online_aps().first()`. `service_one` -> `block::read_block`
    // takes the raw `XHCI_CONTROLLER` spin lock, and this task is PREEMPTIBLE — so it is exactly the
    // class SCHED-X86's rule 1 forbids co-locating with another preemptible taker. `.first()` named
    // the RENDER core (which takes the lock through FAT reads / `pal::pump_and_poll` / `lsusbo`),
    // and `.last()` is the pump's core, which takes it directly. `None` means no core is free of
    // both: DECLINE rather than start into a deadlock — the syscall layer's staged fallback covers a
    // missing service task (`service_ready()` gates every live route).
    let Some(cpu) = crate::arch::smp::xhci_worker_cpu(0) else {
        if !SERVICE_DECLINED.swap(true, Ordering::AcqRel) {
            serial_println!(
                ":: STOR-1: no core free of the render + service cores — storage service DECLINED (XHCI_CONTROLLER rule) ::"
            );
        }
        return false; // no lock-safe AP to host the service task
    };
    if SERVICE_STARTED.swap(true, Ordering::AcqRel) {
        return true; // lost the race — another pass already spawned it
    }
    REQ_READY.init(); // reserve the service task's wait-list before it can block
    // MF1: mask IF for uniformity with the push/pop sites (this runs once on the BSP before the service
    // task exists, so it can't deadlock — but keep every REQ_QUEUE hold masked by the same rule).
    x86_64::instructions::interrupts::without_interrupts(|| {
        REQ_QUEUE.lock().reserve(REQ_QUEUE_CAP); // never reallocate under the spinlock
    });
    // STOR-1 S5: the service task runs at PRIO_HIGH, NOT PRIO_NORMAL. It is a SYSTEM SERVICE that arbitrary
    // ring-3 tasks BLOCK on (a `submit` sleeps its caller until the service task completes the transfer), so it
    // must PREEMPT a lower-priority user task the moment a request lands — otherwise a cooperatively-spinning
    // ring-3 fixture co-located on the service task's core (a PRIO_NORMAL peer that never yields its round-robin
    // slot — e.g. u6gx's owner A parked on its GO word while the grantee B, on another core, awaits a live read)
    // STARVES the service task, and B's cross-core read never completes (a deadlock: the launcher waits on B, B
    // waits on the service task, the service task waits behind A's spin). A cross-core wake only sends the preempt
    // IPI when the new task out-ranks the running one (`poke_for`: `prio > running`), so PRIO_HIGH is what makes
    // the wake preempt. The task does BOUNDED work per request then blocks on `REQ_READY` (off every run queue),
    // so it never hogs a core when idle — high priority buys prompt I/O completion, not monopoly.
    sched::spawn("storage-svc", service_task, 0, cpu, sched::PRIO_HIGH);
    serial_println!(
        ":: STOR-1: storage service task live on cpu {} (irqstorage, PRIO_HIGH) ::",
        cpu
    );
    true
}

/// The S1 witness: `bx-blockreq`. A one-shot kernel self-test that reads a known sector BOTH directly
/// (polled `block::read_block`, IF=1) AND through a `BlockRequest` submitted to the service task, then
/// compares — proving the submit/block/complete handshake delivers the same bytes as the polled path.
/// Spawned once from the main loop after the service task is up. Prints a PASS/FAIL line.
pub fn selftest_once() {
    if SELFTEST_DONE.load(Ordering::Acquire) {
        return;
    }
    if !SERVICE_STARTED.load(Ordering::Acquire) || block::info().is_none() {
        return; // service not up yet — retry next pass
    }
    // Host the self-test on a DIFFERENT AP than the service task, so the submit crosses cores (the
    // metal wake path).
    //
    // WITCORE: from the xHCI-safe pool, not `online_aps()`, and STRICTLY the second entry.
    // `selftest_task` reads the sector BOTH through the service task AND directly via the polled
    // `block::read_block` — so it, too, is a preemptible `XHCI_CONTROLLER` taker, bound by the same
    // rule as the service task above. The old `.get(1).or(first())` fallback ("with one AP they
    // coincide and cooperate on that core") predates SCHED-X86 pinning the pool's head to the render
    // service; co-locating the two takers is now the rule-1 deadlock, not a degradation. Skip loudly
    // instead — `selftest_verdict()` stays 0 ("not run"), which is what a skipped witness must read.
    let Some(cpu) = crate::arch::smp::xhci_worker_cpu(1) else {
        if !SELFTEST_DONE.swap(true, Ordering::AcqRel) {
            serial_println!(
                ":: STOR-1: bx-blockreq SKIPPED — no second core free of render + service (XHCI_CONTROLLER rule) ::"
            );
        }
        return;
    };
    if SELFTEST_DONE.swap(true, Ordering::AcqRel) {
        return;
    }
    sched::spawn("bx-blockreq", selftest_task, 0, cpu, PRIO_NORMAL);
}

/// The self-test verdict for a stable re-print / metal check: `0` = not run, `1` = PASS, `2` = FAIL.
pub fn selftest_verdict() -> u8 {
    SELFTEST_RESULT.load(Ordering::Acquire)
}

/// Whether the storage service task is running — a syscall must only `submit()` once it is, else the
/// request would queue with no drainer. The storage syscalls (S2..S4) gate their live-routing on this
/// (AND a mounted volume), falling back to the staged path until the service task is up.
pub fn service_ready() -> bool {
    SERVICE_STARTED.load(Ordering::Acquire)
}

/// The self-test body (a scheduled kernel task, IF=1). LBA 0 (the boot sector / BPB — always present
/// on any enumerated volume) is read twice and compared.
fn selftest_task(_: usize) {
    const LBA: u64 = 0;
    let bs = match block::info() {
        Some(d) => (d.block_size as usize).min(512),
        None => {
            serial_println!(":: bx-blockreq: no block device — self-test skipped ::");
            return;
        }
    };
    // 1) The polled reference read (IF=1, directly through the block layer).
    let mut polled = [0u8; 512];
    let polled_ok = block::read_block(LBA, &mut polled[..bs]).is_ok();

    // 2) The SAME sector through a BlockRequest submitted to the service task (submit -> block on the
    //    completion -> resume). Proves the handshake delivers the same bytes as the polled path.
    let mut via = [0u8; 512];
    let mut req = BlockRequest::new_raw(BlockOp::Read, LBA, via.as_mut_ptr(), bs);
    req.done.init(); // reserve the single-waiter capacity before we block on it
    let rc = unsafe { submit(&mut req as *mut BlockRequest) };

    let matches = polled_ok && rc == bs as i32 && polled[..bs] == via[..bs];
    SELFTEST_RESULT.store(if matches { 1 } else { 2 }, Ordering::Release);
    if matches {
        serial_println!(
            ":: bx-blockreq: PASS — service-task read of LBA {} matched the polled read ({} bytes) ::",
            LBA, bs
        );
    } else {
        serial_println!(
            ":: bx-blockreq: FAIL — polled_ok={} rc={} equal={} ::",
            polled_ok, rc, polled[..bs] == via[..bs]
        );
    }
}

// =================================================================================================
// STOR-2 (rmbp-ledger B185) — RENAME, the verb this service task was missing. Appended at the file
// tail so no line above moves (B94); the `BlockOp::Rename` variant and its dispatch arm are same-line
// folds above.
//
// WHY IT EXISTS. STOR-1 M2 gave x86 `SYS_RENAME`, but the x86 handler reaches the volume only through
// this task, and the submit set was create/grow/delete/read/stat/mkdir/rmdir — so knob-on the syscall
// layer RE-MATERIALISED a renamed file (create the destination, copy its bytes, delete the source),
// and had to refuse `-EBUSY` while the source was open, because re-materialising under a live writer
// drops whatever it wrote after the copy. aarch64 never had that problem: `bus_mv` calls
// `fat::rename_entry`, which rewrites the 11-byte 8.3 name of the SAME directory slot and touches
// nothing else. This op is that same call, run where x86 is allowed to block — so the file moves by
// reference, the refusal retires, and the two arches answer the same question the same way.
//
// SCOPE, and it is the matched ABI's scope rather than a new limit: ROOT LEAVES ONLY. `bus_mv` renames
// `rename_entry(0, src, dst)` — a file in the volume root — and x86's `SYS_RENAME` renames only the
// created-name namespace, whose names are all root 8.3 leaves. A single-component path (`/X`) is
// collapsed to its leaf by `el0_root_leaf` (the DIRNS security seam); anything with a directory
// component is `-EINVAL`, never a silent root lookup of a different file. Directories are refused
// (`-EISDIR`, `bus_mv`'s answer) — a created name is always a file.
//
// ⚠ `fat::rename_entry` IS CALLED, NOT EDITED. It rewrites only the 8.3 name field; a long-name run
// in front of the slot is the concern of the LFN work that owns that function. Every name this op is
// asked to move today is an 8.3 `U10_NAMES` entry created by `create_in_dir`, which writes a SHORT
// name only for an 8.3 leaf, so no long-name run exists on this path to go stale.
//
// ERRNOS (the syscall layer maps them): `0` renamed (or a same-slot no-op, `rename_entry`'s own
// rule) · `-ENOENT` no such source · `-EEXIST` the destination exists at a different slot (checked
// FIRST, locate-first, so `rename_entry`'s defensive `Unsupported` backstop is never what reports
// it) · `-EISDIR` the source is a directory · `-EINVAL` a malformed or non-root name, or a
// destination not representable as 8.3 · `-EIO` no volume / an I/O error.
// =================================================================================================

/// STOR-2: "the destination already exists" — distinct from `EIO` so the syscall layer can tell an
/// orphan under a reserved name (reclaimable) from a failed transfer. Matches the syscall layer's
/// `EEXIST`.
const EEXIST: i32 = -17;
/// STOR-2: the source names a directory. Matches `bus_mv`'s `-EISDIR` on aarch64.
const EISDIR: i32 = -21;

/// STOR-2 helper the syscall layer calls: RENAME root file `src` to `dst` on the LIVE volume, IN
/// PLACE (`fat::rename_entry` — one directory-sector rewrite, same slot, same chain, no data moved).
/// Returns `0` or a negative errno (see the block above). Blocks the caller on the service task.
///
/// The request carries TWO names and has one name field, so `dst` rides the data buffer — the shape
/// every file op already uses for its payload: a KERNEL copy on this caller's stack, pinned while it
/// blocks, never the ring-3 buffer.
///
/// SAFETY: the caller must be a scheduled task (so it can block on the service task).
pub unsafe fn submit_rename(src: &[u8], dst: &[u8]) -> i32 {
    if dst.is_empty() || dst.len() > NAME_MAX || src.is_empty() || src.len() > NAME_MAX {
        return EINVAL; // never truncate a name into a different one
    }
    let mut dbuf = [0u8; NAME_MAX];
    dbuf[..dst.len()].copy_from_slice(dst);
    let mut req = BlockRequest::new_file(BlockOp::Rename, src, 0, dbuf.as_mut_ptr(), dst.len());
    req.done.init();
    unsafe { submit(&mut req as *mut BlockRequest) }
}

/// STOR-2: the RENAME op on the service task. Locate-first on both names (the create discipline),
/// then `fat::rename_entry(0, src, dst)`. Single-writer by construction: it runs on this task (the
/// X86 FAT-MUTATOR ROSTER's row 3), so it adds no writer and no roster row.
fn service_rename(req: &mut BlockRequest, fs: &mut Option<crate::fs::fat::FatFs>) -> i32 {
    use crate::fs::fat::FatError;
    let Some(fs) = mounted(fs, req.top, req.of) else { return EIO };
    let Ok(src) = core::str::from_utf8(&req.name[..req.name_len]) else { return EINVAL };
    if req.buf.is_null() || req.len == 0 || req.len > NAME_MAX {
        return EINVAL;
    }
    let dbytes = unsafe { core::slice::from_raw_parts(req.buf, req.len) };
    let Ok(dst) = core::str::from_utf8(dbytes) else { return EINVAL };
    let (Some(src), Some(dst)) = (crate::fs::vfs::el0_root_leaf(src), crate::fs::vfs::el0_root_leaf(dst)) else {
        return EINVAL; // a directory component (or `..`): not this verb's namespace — see the block above
    };
    let (slba, soff) = match fs.locate_in_dir(0, src) {
        Ok((de, _, _)) if de.is_dir => return EISDIR,
        Ok((_, l, o)) => (l, o),
        Err(FatError::NotFound) => return ENOENT,
        Err(_) => return EIO,
    };
    match fs.locate_in_dir(0, dst) {
        Ok((_, l, o)) if l == slba && o == soff => return 0, // the same canonical name: a no-op
        Ok(_) => return EEXIST, // create-new-only, `bus_mv`'s contract
        Err(FatError::NotFound) => {}
        Err(_) => return EIO,
    }
    match fs.rename_entry(0, src, dst) {
        Ok(_) => 0,
        Err(FatError::Unsupported) => EINVAL, // `dst` is not representable as 8.3 (existence was pre-checked)
        Err(FatError::NotFound) => ENOENT,
        Err(_) => EIO,
    }
}
