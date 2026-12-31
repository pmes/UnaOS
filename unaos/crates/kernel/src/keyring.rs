// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Holocron — shared-core
//!
//! HOLOCRON2 (rmbp-ledger B355) — the KERNEL's three small parts of the metal secrets handler. Holocron
//! itself is `APPS/HOLOCRON.ELF` (crates/user-holocron), a ring-3 fulfiller of verbs 144..=151 linking
//! `holocron_core` — the ONE implementation of the formats, the ring and the policy. Nothing here keeps a
//! secret or answers a verb (the ONE key kernel RAM holds — the OPEN keyed root's data key — is KEYBOOT's `KB_KEY` in `fs/unafs.rs`, BP-security-11):
//!
//! 1. [`kdf`] — the body of `SYS_KDF` (66): Argon2id with CRYPTOCORE's `crypto_core::argon2`, the exact call
//!    `holocron_core::cc::CryptoCore::derive_key` makes. HOLOCRON2 needed it because the ring key's memory
//!    (19..=64 MiB) did not fit the 4 MiB ring-3 window; WINDOW2 (B361, R85) raised the window to 64 MiB and
//!    HOLOCRON.ELF derives in ring 3 again — SYS_KDF STAYS as a kernel service (and `tests window`'s
//!    reference computation), used by Holocron only to unlock a ring whose recorded memory the window cannot
//!    hold. The blocks come from the kernel heap FALLIBLY (`-ENOMEM`, never a panic) and are zeroed before
//!    they go back.
//! 2. [`after_login`] — the login path's launch: when the user's ring file exists
//!    (`<home>/.holocron/.ring`, `holocron_core::root`; a legacy root counts — B448) and `/apps/HOLOCRON.ELF` is staged, the fulfiller starts in
//!    the new session (locked; `holocron unlock <pw>` opens it). The session's end ends it (SECLOGIN).
//! 3. [`selftest`] — `tests holocron`: `holocron_core`'s service on a RAM ring (the production suite,
//!    floor parameters): put/get round trip, a second principal DENIED before its body is decoded, a
//!    tampered file CORRUPT, lock then get refused; plus whether the user has a ring on the UnaFS root and
//!    how many Holocron verbs have a live fulfiller.
//!
//! Design: docs/dev/evidence/rmbp-1005/HOLOCRON2.md.

use alloc::string::String;
use alloc::vec::Vec;

/// Zero `b` (the compiler may not elide it).
pub fn wipe(b: &mut [u8]) {
    holocron_core::zero::wipe(b);
}

// MEMROOM (SBRKCEIL §S1/§S2/§S7, CONDITIONS-R3 2 and 6, LEDGER SR10268) — THE RING KDF'S MEMORY IS ONE FRAMES RUN.
// `kdf_arm` takes a run of `RING_KDF_M_KIB` right after `frames::init` (before the first ring-3 spawn); `ring_login`
// grows it to the ring header's `m_kib` before Holocron starts; logout's tail returns it and takes it again. Every
// kernel KDF (login, unlock, rekey, the fixtures) and the ring's fulfiller's `SYS_KDF` borrow it under `KDF_RUN`;
// a busy run is waited for by at most ONE waiter (`KDF_WAITER` = that task's id + 1, cleared when the task ends
// — `kdf_task_gone`, called from both arches' `exit()` and kill reap — so a killed waiter never wedges the word),
// for at most one Argon2 run. Every other `SYS_KDF` is charged to the caller on the heap pool (`usermem`, `What::Kdf`)
// and takes a transient heap `Vec`, as before. Frames-none: no run; every KDF takes the transient heap `Vec`, and
// `RING_KDF_M_KIB` enters the heap pool's `K` so programs leave the session's unlock that much free.
use crypto_core::argon2::Block;

static KDF_RUN: crate::sync::Mutex<Option<crate::frames::Run>> = crate::sync::Mutex::new(None);
static KDF_WAITER: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
/// The ring KDF a login could not open for memory (its `m_kib`; 0 = none) — read once by the login / lock screen.
static DOOR_REFUSED: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

fn run_kib(r: &Option<crate::frames::Run>) -> u64 {
    r.as_ref().map_or(0, |r| crate::frames::run_bytes(r) >> 10)
}

/// At boot, right after `frames::init` (both boot paths): the run of `RING_KDF_M_KIB`, or under frames-none the
/// heap pool's `K`. One line either way.
pub fn kdf_arm() {
    let m = una_abi::RING_KDF_M_KIB;
    if crate::frames::source() == crate::frames::Source::None {
        crate::usermem::kernel_reserve(crate::usermem::Pool::Heap, m as u64 * 1024);
        serial_println!("[holocron] kdf run=heap reason=frames-none m_kib={} kept_free_kb={}", m, m);
        return;
    }
    let _ = kdf_take_run(m, "boot");
}

/// Take a run of `m_kib` (replacing a smaller one) and say it. `Err(false)` (said): the pool has no such run;
/// `Err(true)` (said): the run stayed busy past `KDF_WAIT_MS`.
fn kdf_take_run(m_kib: u32, at: &str) -> Result<(), bool> {
    let Some(r) = crate::frames::alloc_run(m_kib as u64 * 1024) else {
        serial_println!("[holocron] door none reason=kdf-no-run m_kib={} pool_free_kb={} largest_run_kb={} at={}", m_kib, crate::frames::free_bytes() >> 10, largest_run_kb(), at);
        return Err(false);
    };
    serial_println!("[holocron] kdf run=frames m_kib={} pa={:#x} granules={} at={}", m_kib, crate::frames::run_pa(&r), crate::frames::run_bytes(&r) >> 21, at);
    let old = match kdf_take_wait(at) {
        Some(mut g) => g.replace(r),
        None => {
            crate::frames::free_run(r);
            return Err(true);
        }
    };
    if let Some(o) = old {
        crate::frames::free_run(o);
    }
    Ok(())
}

/// The largest whole-granule run the frames pool can give now, by trial (said only on a refusal).
fn largest_run_kb() -> u64 {
    let (mut lo, mut hi) = (0u64, crate::frames::free_bytes() >> 21);
    while lo < hi {
        let mid = (lo + hi + 1) / 2;
        match crate::frames::alloc_run(mid << 21) {
            Some(r) => {
                crate::frames::free_run(r);
                lo = mid;
            }
            None => hi = mid - 1,
        }
    }
    lo << 11
}

/// At login, after the ring header is read and before Holocron starts: the run holds at least `m_kib`
/// (`max(RING_KDF_M_KIB, m_kib)`, at most `KDF_M_KIB_MAX`). `Err(false)` = no run of that size, `Err(true)` = the
/// run stayed busy past `KDF_WAIT_MS` (each said).
fn kdf_grow(m_kib: u32) -> Result<(), bool> {
    if crate::frames::source() == crate::frames::Source::None {
        return Ok(()); // frames-none: the transient heap Vec decides, at the KDF
    }
    let need = m_kib.max(una_abi::RING_KDF_M_KIB).min(una_abi::KDF_M_KIB_MAX);
    let Some(have) = kdf_take_wait("login").map(|g| run_kib(&g)) else { return Err(true) };
    if have >= need as u64 { Ok(()) } else { kdf_take_run(need, "login") }
}

/// REVIEW-0f144c0c4 condition 2: `DOOR_REFUSED`'s flag for "the run was busy" (the low bits are `m_kib`), so the
/// screen says busy, never "not enough memory".
pub const DOOR_BUSY: u32 = 1 << 31;

/// Logout's tail (right after the session's programs are ended, before the login screen takes input). REVIEW 2: the
/// run is KEPT as it is (freeing it and taking it again would open a window in which a program that outlived the
/// session takes the frames); only a run that is missing is taken again. Bounded: a run still held past the bound
/// is said, and logout goes on.
pub fn kdf_relogout() {
    if crate::frames::source() == crate::frames::Source::None {
        return;
    }
    let Some(g) = kdf_take_wait("logout") else { return };
    let have = run_kib(&g);
    drop(g);
    if have == 0 {
        let _ = kdf_take_run(una_abi::RING_KDF_M_KIB, "logout"); // said either way
    } else {
        serial_println!("[holocron] kdf run kept at logout m_kib={}", have);
    }
}

/// The longest a KERNEL caller waits for the run (one Argon2 run at the largest m takes seconds; a holder is never a
/// dead task: `kdf_task_gone` releases a reaped holder's run).
const KDF_WAIT_MS: u64 = 60_000;

/// The run for a kernel caller, waiting at most `KDF_WAIT_MS`; `None` past the bound, said once with `at`.
fn kdf_take_wait(at: &str) -> Option<RunGuard> {
    let dl = crate::arch::ms() + KDF_WAIT_MS;
    loop {
        if let Ok(g) = kdf_take() {
            return Some(g);
        }
        if crate::arch::ms() >= dl {
            serial_println!("[holocron] kdf run busy past {} ms at={} holder={} — the keyring step is skipped", KDF_WAIT_MS, at, KDF_HOLDER.load(core::sync::atomic::Ordering::Acquire));
            return None;
        }
        crate::arch::sched::yield_now();
    }
}

/// REVIEW B1: the run's holder (task id + 1) rides with the lock. A task reaped while it holds the run (preempted in
/// Argon2 and killed: x86 `reap_killed`, aarch64 `retire_killed`) never drops its guard; `kdf_task_gone` releases the
/// lock for it and marks the run to be wiped before the next holder reads it.
static KDF_HOLDER: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
static KDF_WIPE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

struct RunGuard(Option<crate::sync::MutexGuard<'static, Option<crate::frames::Run>>>);
impl core::ops::Deref for RunGuard {
    type Target = Option<crate::frames::Run>;
    fn deref(&self) -> &Self::Target { self.0.as_ref().expect("RunGuard holds its guard until drop") }
}
impl core::ops::DerefMut for RunGuard {
    fn deref_mut(&mut self) -> &mut Self::Target { self.0.as_mut().expect("RunGuard holds its guard until drop") }
}
impl Drop for RunGuard {
    fn drop(&mut self) {
        // REVIEW-0f144c0c4 condition 1: the holder word and the lock change together (no preemption, so no reap,
        // between them): a holder never ends with the lock held and the word 0.
        let g = self.0.take();
        crate::arch::without_interrupts(|| {
            KDF_HOLDER.store(0, core::sync::atomic::Ordering::Release);
            drop(g);
        });
    }
}

/// The lock and the holder word, taken together with interrupts off (REVIEW-0f144c0c4 condition 1).
fn try_take() -> Option<crate::sync::MutexGuard<'static, Option<crate::frames::Run>>> {
    let me = crate::arch::sched::current_id().map_or(0, |t| t + 1);
    crate::arch::without_interrupts(|| {
        let g = KDF_RUN.try_lock()?;
        KDF_HOLDER.store(me, core::sync::atomic::Ordering::Release);
        Some(g)
    })
}

fn held_run(g: crate::sync::MutexGuard<'static, Option<crate::frames::Run>>) -> RunGuard {
    if KDF_WIPE.swap(false, core::sync::atomic::Ordering::AcqRel) {
        if let Some(r) = g.as_ref() {
            // SAFETY: identity-mapped RAM the guard owns alone; a dead holder's Argon2 state is cleared before reuse.
            unsafe { core::ptr::write_bytes(crate::frames::run_pa(r) as *mut u8, 0, crate::frames::run_bytes(r) as usize) };
        }
    }
    RunGuard(Some(g))
}

/// The run, or `-EBUSY` when another holds it and another task already waits (a second waiter is refused, never
/// queued). The one waiter yields until the holder's run ends.
fn kdf_take() -> Result<RunGuard, i64> {
    if let Some(g) = try_take() {
        return Ok(held_run(g));
    }
    let me = crate::arch::sched::current_id().map_or(0, |t| t + 1);
    if me == 0 || KDF_WAITER.compare_exchange(0, me, core::sync::atomic::Ordering::AcqRel, core::sync::atomic::Ordering::Acquire).is_err() {
        return Err(una_abi::EBUSY);
    }
    let g = loop {
        if let Some(g) = try_take() {
            break g;
        }
        crate::arch::sched::yield_now(); // a kill here never returns: `kdf_task_gone` clears the word on that task's way out
    };
    let _ = KDF_WAITER.compare_exchange(me, 0, core::sync::atomic::Ordering::AcqRel, core::sync::atomic::Ordering::Acquire);
    Ok(held_run(g))
}

/// Task `tid` ended (exit or kill reap, both arches): if it was the KDF waiter, the word is free again.
pub fn kdf_task_gone(tid: u64) {
    use core::sync::atomic::Ordering::{AcqRel, Relaxed};
    let _ = KDF_WAITER.compare_exchange(tid + 1, 0, AcqRel, Relaxed);
    // REVIEW B1: a holder that ends without dropping its guard (reaped where it stood) gives the run back here.
    if KDF_HOLDER.compare_exchange(tid + 1, 0, AcqRel, Relaxed).is_ok() {
        KDF_WIPE.store(true, core::sync::atomic::Ordering::Release);
        // SAFETY: the holder task is gone and never runs again; its guard on the dead stack is never dropped.
        unsafe { KDF_RUN.force_unlock() };
        KDF_REAPED.fetch_add(1, Relaxed);
    }
}

/// Runs released from a reaped holder since boot (tests memroom reads it).
static KDF_REAPED: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
pub fn kdf_reaped() -> u64 { KDF_REAPED.load(core::sync::atomic::Ordering::Acquire) }

/// The ring KDF a login could not open for memory, once (`m_kib`), for the login / lock screen's words.
pub fn door_refused_take() -> Option<u32> {
    match DOOR_REFUSED.swap(0, core::sync::atomic::Ordering::AcqRel) { 0 => None, m => Some(m) }
}

/// Argon2id over `mem` (wiped after).
fn derive(req: &[u8], mem: &mut [Block]) -> Result<[u8; 32], i64> {
    use crypto_core::argon2::{argon2, Params, Variant, Version};
    let (m_kib, t, p, pw, salt) = una_abi::kdf_parse(req).ok_or(una_abi::EINVAL)?;
    let params = Params { variant: Variant::Argon2id, version: Version::V0x13, m_kib, t, p };
    let n = params.blocks();
    if mem.len() < n {
        return Err(una_abi::ENOMEM);
    }
    let mut out = [0u8; 32];
    let r = argon2(&params, pw, salt, &[], &[], &mut mem[..n], &mut out);
    for b in mem[..n].iter_mut() {
        *b = Block::ZERO;
    }
    core::hint::black_box(&mem);
    match r {
        Ok(()) => Ok(out),
        Err(_) => Err(una_abi::EINVAL),
    }
}

/// The blocks a request needs, or `-EINVAL`.
fn blocks_of(req: &[u8]) -> Result<(u32, usize), i64> {
    use crypto_core::argon2::{Params, Variant, Version};
    let (m_kib, t, p, _, _) = una_abi::kdf_parse(req).ok_or(una_abi::EINVAL)?;
    Ok((m_kib, Params { variant: Variant::Argon2id, version: Version::V0x13, m_kib, t, p }.blocks()))
}

/// The transient heap `Vec` (fallible), as before the run existed.
fn derive_heap(req: &[u8], n: usize) -> Result<[u8; 32], i64> {
    let mut mem: Vec<Block> = Vec::new();
    if mem.try_reserve_exact(n).is_err() {
        return Err(una_abi::ENOMEM);
    }
    mem.resize(n, Block::ZERO);
    derive(req, &mut mem)
}

/// Borrow the run when it holds `n` blocks: `Some(result)`; `None` = no run that large (frames-none, or the run is
/// smaller). `wait` = the kernel's callers (they never give up); the fulfiller's `SYS_KDF` answers `-EBUSY` instead.
fn derive_run(req: &[u8], n: usize, wait: bool) -> Option<Result<[u8; 32], i64>> {
    let g = if wait {
        match kdf_take_wait("kdf") {
            Some(g) => g,
            None => return Some(Err(una_abi::EBUSY)),
        }
    } else {
        match kdf_take() {
            Ok(g) => g,
            Err(e) => return Some(Err(e)),
        }
    };
    let r = g.as_ref()?;
    let blocks = (crate::frames::run_bytes(r) as usize) / core::mem::size_of::<Block>();
    if blocks < n {
        return None;
    }
    // SAFETY: the run is identity-mapped RAM this guard owns alone (frames clips the pool to the identity map).
    let mem = unsafe { core::slice::from_raw_parts_mut(crate::frames::run_pa(r) as *mut Block, blocks) };
    Some(derive(req, mem))
}

/// The KERNEL's KDF (login, unlock, rekey, fixtures): the run when it is large enough (waiting at most one run),
/// else the transient heap `Vec`. The 32-byte key or `-errno`.
pub fn kdf(req: &[u8]) -> Result<[u8; 32], i64> {
    let (_, n) = blocks_of(req)?;
    match derive_run(req, n, true) {
        Some(r) => r,
        None => derive_heap(req, n),
    }
}

/// `SYS_KDF`'s body for the caller in slot `slot`: the ring's fulfiller borrows the run when it is large enough
/// (`-EBUSY` when it is busy and another waits); every other caller, and the fulfiller above the run, asks the heap
/// pool for `m` (`What::Kdf`) — refused = `-ENOMEM`, the line and the card — then the transient heap `Vec`.
pub fn kdf_for(req: &[u8], slot: usize, fulfiller: bool) -> Result<[u8; 32], i64> {
    use crate::usermem::{self as um, Ask, Pool, What};
    let (m_kib, n) = blocks_of(req)?;
    if fulfiller {
        if let Some(r) = derive_run(req, n, false) {
            return r;
        }
    }
    let g = um::ask(Ask { slot, pool: Pool::Heap, bytes: m_kib as u64 * 1024, kernel_extra: 0, limit: u64::MAX, what: What::Kdf { m_kib } }).map_err(um::refuse)?;
    let r = derive_heap(req, n);
    if r == Err(una_abi::ENOMEM) {
        return Err(um::refuse_after(g, um::Why::Heap, What::Kdf { m_kib })); // REVIEW 8: granted, but the heap had no `m` in one piece
    }
    um::cancel(g);
    r
}

/// The ring file's path under `home`: THE root, named once in `holocron_core::root` (HOLOCRONROOT, B448 —
/// this file used to spell `<home>/.config/unaos/holocron` while the host used `<home>/.holocron`).
fn ring_path(home: &str) -> String {
    holocron_core::root::ring_path(home)
}

/// Where `home`'s ring is: `".holocron"` (THE root), `"legacy"` (only under a `holocron_core::root::LEGACY`
/// root — HOLOCRON.ELF moves it on its next start), or `"none"`.
fn ring_root(home: &str) -> &'static str {
    let mt = crate::shell::vfs_mount_table();
    let has = |p: &str| matches!(mt.stat(p), Ok(st) if st.id.is_some());
    if has(&ring_path(home)) {
        return holocron_core::root::DIR;
    }
    if holocron_core::root::legacy_roots(home).iter().any(|r| has(&alloc::format!("{}/{}", r, holocron_core::root::RING))) {
        return "legacy";
    }
    "none"
}

/// `(name, uid, home)` of the open session.
#[cfg(feature = "login")]
fn session() -> Option<(String, u32, String)> {
    let mut nm = [0u8; crate::fs::users::NAME_MAX];
    let n = crate::fs::users::whoami(&mut nm)?;
    let name = &nm[..n];
    let uid = crate::fs::users::id_of(name)?;
    let mut h = [0u8; crate::fs::users::HOME_MAX];
    let hl = crate::fs::users::home_of(name, &mut h)?;
    Some((String::from(core::str::from_utf8(name).ok()?), uid, String::from(core::str::from_utf8(&h[..hl]).ok()?)))
}
#[cfg(not(feature = "login"))]
fn session() -> Option<(String, u32, String)> {
    None
}

/// `"unafs"` when `home` holds a ring file on a volume with inode ids (UnaFS) — at THE root or a legacy one,
/// so the fulfiller starts and moves a legacy ring (B448) — else `"none"`.
fn ring_state(home: &str) -> &'static str {
    if ring_root(home) == "none" { "none" } else { "unafs" }
}

/// The login path's launch (called by `fs::users::login` once the session is open). MEMROOM (third review 2): a new
/// session starts the backstop's restart count again.
pub fn after_login(name: &[u8]) {
    use core::sync::atomic::Ordering::Release;
    HOLO_OOM_MS.store(0, Release);
    HOLO_RESTARTS.store(0, Release);
    HOLO_STOPPED_SAID.store(false, Release);
    holocron_start(name);
}

/// Start HOLOCRON.ELF for the session if it has something to serve and is not running.
fn holocron_start(name: &[u8]) {
    let _ = name;
    let Some((user, _uid, home)) = session() else { return };
    if ring_state(&home) != "unafs" && !door_create_pending() {
        return; // no ring (and no create waiting in the RINGLOGIN door): Holocron is not started (R82 — a resident only when it has something to serve)
    }
    if holocron_verbs_live() > 0 {
        return; // already running (a second login of the same boot)
    }
    let mt = crate::shell::vfs_mount_table();
    const APP: &str = "/apps/HOLOCRON.ELF";
    let bytes = match mt.stat(APP) {
        Ok(st) if st.size > 0 && st.size <= una_abi::USER_WINDOW_BYTES => mt.read(APP, 0, st.size as usize),
        _ => {
            serial_println!("[holocron] login user={} ring=unafs app=absent -> not started", user);
            return;
        }
    };
    match bytes {
        Ok(b) => match holocron_spawn(&b) {
            Ok((pid, slot, _)) => { HOLO_SLOT.store(holocron_um_slot(slot) + 1, core::sync::atomic::Ordering::Release); /* MEMROOM (third review 3): the slot THIS spawn placed */ crate::video::wm::app_name_arm_launch(crate::video::wm::owner_of_launch(slot as u64), APP); serial_println!("[holocron] login user={} ring=unafs -> started pid={} slot={}", user, pid, slot) } // SMALLFIX4 item 11: armed by APPRES
            Err(why) => serial_println!("[holocron] login user={} ring=unafs -> not started ({})", user, why),
        },
        Err(_) => serial_println!("[holocron] login user={} ring=unafs app=unreadable -> not started", user),
    }
}

/// MEMROOM (SBRKCEIL R8, 2): the usermem slot + 1 of the Holocron `holocron_start` started (0 = none), the time its end
/// was attributed to memory (0 = no restart pending), the last restart (at most one per 30 s), and the restarts this
/// session (third review 2: at most `HOLO_RESTART_MAX`, then it stays stopped and that is said once).
static HOLO_SLOT: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
static HOLO_OOM_MS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
static HOLO_RESTART_MS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
static HOLO_RESTARTS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
static HOLO_STOPPED_SAID: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
const HOLO_RESTART_GAP_MS: u64 = 30_000;
const HOLO_RESTART_MAX: u32 = 2;

/// `usermem::on_exit` attributed slot `s`'s end to memory: if it was Holocron, a restart is pending.
pub fn note_oom_end(s: usize) {
    use core::sync::atomic::Ordering::{AcqRel, Acquire, Release};
    if HOLO_SLOT.compare_exchange(s + 1, 0, AcqRel, Acquire).is_ok() {
        HOLO_OOM_MS.store(crate::arch::ms().max(1), Release);
        serial_println!("[holocron] ended cause=oom slot={} -> restart pending (once its verbs are gone, at most one per {} ms)", s, HOLO_RESTART_GAP_MS);
    }
}

/// The backstop (desktop notice pass): a Holocron closed by memory is started again once the old slot's verbs are gone,
/// at most once per 30 s and at most `HOLO_RESTART_MAX` times a session; the ring is served LOCKED (the password was
/// dropped at the door), so the card says to unlock again. Past the cap it stays stopped, said once (a line and a
/// card) until the next login. One line either way.
pub fn holocron_backstop() {
    use core::sync::atomic::Ordering::{AcqRel, Acquire, Release};
    if HOLO_OOM_MS.load(Acquire) == 0 || holocron_verbs_live() > 0 {
        return;
    }
    let (now, last) = (crate::arch::ms(), HOLO_RESTART_MS.load(Acquire));
    if last != 0 && now.saturating_sub(last) < HOLO_RESTART_GAP_MS {
        return;
    }
    HOLO_OOM_MS.store(0, Release);
    let n = HOLO_RESTARTS.load(Acquire);
    if n >= HOLO_RESTART_MAX {
        if !HOLO_STOPPED_SAID.swap(true, AcqRel) {
            serial_println!("[holocron] restart after oom -> refused restarts={} max={} (stays stopped until the next login)", n, HOLO_RESTART_MAX);
            let _ = crate::callout::post(b"system", b"Keyring stopped", b"Your keyring stopped: there is not enough memory to run it. Quit some apps, then log out and log in again.", b"", 0, b"");
        }
        return;
    }
    HOLO_RESTARTS.store(n + 1, Release);
    HOLO_RESTART_MS.store(now.max(1), Release);
    holocron_start(b"");
    let started = HOLO_SLOT.load(Acquire) != 0;
    serial_println!("[holocron] restart after oom -> {} restarts={} max={}", if started { "started (ring locked)" } else { "not started" }, n + 1, HOLO_RESTART_MAX);
    if started {
        let _ = crate::callout::post(b"system", b"Keyring restarted", b"It ran out of memory. Unlock it again to use your passwords.", b"", 0, b"");
    }
}

/// Holocron verbs with a registered fulfiller right now.
fn holocron_verbs_live() -> usize {
    #[cfg(all(feature = "busreg", any(target_arch = "x86_64", feature = "aarch64_el0")))]
    {
        return (una_abi::BUS_VERB_HOLOCRON_FIRST..=una_abi::BUS_VERB_HOLOCRON_LAST).filter(|&v| crate::bus_route::registered(v)).count();
    }
    #[cfg(not(all(feature = "busreg", any(target_arch = "x86_64", feature = "aarch64_el0"))))] // KNOBOFF (seat, 2026-10-26): bus_route is x86 / EL0 only
    0
}

/// `tests holocron`.
pub fn selftest() {
    use holocron_core::cc::{CryptoCore, DrbgEntropy};
    use holocron_core::seal::KdfParams;
    use holocron_core::service::{Holocron, MemStore};
    use holocron_core::wire::{status, Request};

    let (owner, ring, root) = match session() {
        Some((n, uid, home)) => (holocron_core::wire::user_principal(&n, uid), ring_state(&home), ring_root(&home)),
        None => (String::from("user:fixture#1000"), "none", "none"),
    };
    let verbs = holocron_verbs_live();
    let Ok(rng) = DrbgEntropy::new(crate::rand::KernelEntropy, b"holocron2 tests holocron") else {
        serial_println!(":: HOLOCRON: ring={} verbs={} owner={} entropy=refused -> FAIL ::", ring, verbs, owner);
        return;
    };
    let t0 = crate::arch::ms();
    let mut h = Holocron::new(CryptoCore, CryptoCore, MemStore::default(), rng, owner.clone(), KdfParams::FLOOR);
    let me = Some(owner.as_str());
    let call = |h: &mut Holocron<_, _, _, _>, who: Option<&str>, r: &Request| h.handle(who, r.verb(), &r.encode_body(), crate::arch::ms(), 0);
    let key: &[u8] = b"sk-ant-holocron2-fixture";
    let created = call(&mut h, me, &Request::Unlock { create: true, password: b"holocron2-fixture-pw".to_vec() }).status;
    let put = call(&mut h, me, &Request::Put { ns: "vein".into(), name: "claude.api_key".into(), kind: "api-key".into(), label: "Claude".into(), data: key.to_vec() }).status;
    let got = call(&mut h, me, &Request::Get { ns: "vein".into(), name: "claude.api_key".into() });
    let get_ok = got.status == status::OK && got.body.as_slice() == key;
    // A second principal: DENIED — and before its body is decoded (a malformed body answers DENIED, not INVALID).
    let mallory = Some("user:mallory#4242");
    let d1 = call(&mut h, mallory, &Request::Get { ns: "vein".into(), name: "claude.api_key".into() }).status;
    let d2 = h.handle(mallory, holocron_core::wire::VERB_SECRET_GET, b"\xff\xff", 0, 0).status;
    let denied = (d1 == status::DENIED && d2 == status::DENIED) as u32;
    // A tampered file: one byte of the sealed body flipped in the store.
    if let Some((f, _)) = h.store_mut().files.get_mut(&(String::from("vein"), String::from("claude.api_key"))) {
        let i = f.len() - 1;
        f[i] ^= 0x01;
    }
    let c = call(&mut h, me, &Request::Get { ns: "vein".into(), name: "claude.api_key".into() }).status;
    let corrupt = (c == status::CORRUPT) as u32;
    // Lock, then get: refused (LOCKED) — the key is gone from memory. Restore the byte first so the refusal
    // is the lock's, not the tamper's.
    if let Some((f, _)) = h.store_mut().files.get_mut(&(String::from("vein"), String::from("claude.api_key"))) {
        let i = f.len() - 1;
        f[i] ^= 0x01;
    }
    let lock = call(&mut h, me, &Request::Lock).status;
    let after = call(&mut h, me, &Request::Get { ns: "vein".into(), name: "claude.api_key".into() }).status;
    serial_println!(
        "[holocron] fx kdf=argon2id m={}KiB t={} create={} lock={} lock-then-get={} ms={}",
        KdfParams::FLOOR.m_kib, KdfParams::FLOOR.t, created, lock, after, crate::arch::ms().saturating_sub(t0)
    );
    let ok = |s: i32| if s == status::OK { "ok" } else { "FAIL" };
    let pass = created == status::OK && put == status::OK && get_ok && denied == 1 && corrupt == 1 && lock == status::OK && after == status::LOCKED;
    let user = owner.strip_prefix("user:").unwrap_or(&owner);
    serial_println!(
        ":: HOLOCRON: ring={} root={} verbs={} owner={} put={} get={} denied={} corrupt={} -> {} ::",
        ring, root, verbs, user, ok(put), if get_ok { "ok" } else { "FAIL" }, denied, corrupt, if pass { "PASS" } else { "FAIL" }
    );
}

// =================================================================================================
// RINGLOGIN (rmbp-ledger B465) — the ring opens WITH THE LOGIN. TAIL-APPENDED.
//
// `fs::users::login` (the one path holding a verified password; the `login-submit` worker core, never the
// render core) calls [`ring_login`]: the ring HEADER is read (salt + parameters; `holocron_core::format`),
// the ring key is derived ONCE with [`kdf`] (SYS_KDF's body — the Argon2id call `CryptoCore::derive_key`
// makes), and only that 32-byte output is posted in the DOOR, a take-once slot. No ring yet: a fresh salt
// from the kernel DRBG and una-abi's WINDOW2 parameters (= HOLOCRON.ELF's `METAL_KDF`), mode create — the
// first user's ring is made at FIRSTUSER's setup, and a user from before the fold gets it at the next login.
// HOLOCRON.ELF (the registered fulfiller, as the door's user) takes it through SYS_RINGKEY (67) and reports
// back; [`door_report`] says the witness. The lock screen posts a LOCK ([`door_lock`]); Log Out wipes the
// door ([`door_logout`]) and SECLOGIN M3 ends HOLOCRON.ELF with the session. The password is never kept,
// never printed; the salt and key never reach the wire. Design: docs/dev/evidence/rmbp-1005/ringlogin.md.
// =================================================================================================

/// The door: empty, a posted key (the encoded `una_abi::RingDoor`) for `uid`, or a lock for `uid`.
enum Door {
    Empty,
    Key { uid: u32, door: [u8; una_abi::RINGKEY_LEN] },
    Lock { uid: u32 },
}

static DOOR: crate::sync::Mutex<Door> = crate::sync::Mutex::new(Door::Empty);
/// Doors posted / taken this boot.
static RL_POSTED: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
static RL_TAKEN: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
/// The last report: status (`i32::MIN` = none yet) and mode (una-abi `RINGKEY_MODE_*`).
static RL_STATUS: core::sync::atomic::AtomicI32 = core::sync::atomic::AtomicI32::new(i32::MIN);
static RL_MODE: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);
/// The posted door's mode and login clock (for the report's `ms=`).
static RL_POST_MODE: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);
static RL_T0: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

fn wipe_door(d: &mut Door) {
    if let Door::Key { door, .. } = d {
        wipe(door);
    }
    *d = Door::Empty;
}

/// The ring file bytes for `home` — THE root first, then a legacy root (HOLOCRON.ELF moves it before it takes
/// the door; the salt does not change) — `Ok(None)` when the user has no ring.
fn ring_bytes(home: &str) -> Result<Option<Vec<u8>>, &'static str> {
    let mt = crate::shell::vfs_mount_table();
    let mut paths = alloc::vec![ring_path(home)];
    for r in holocron_core::root::legacy_roots(home) {
        paths.push(alloc::format!("{}/{}", r, holocron_core::root::RING));
    }
    for p in paths {
        match mt.stat(&p) {
            Ok(st) if st.id.is_some() && st.size > 0 && st.size <= 4096 => return mt.read(&p, 0, st.size as usize).map(Some).map_err(|_| "ring-unreadable"),
            Ok(st) if st.id.is_some() => return Err("ring-size"),
            _ => {}
        }
    }
    Ok(None)
}

/// The login's half (called by `fs::users::login` once the session is open, and by the lock screen's unlock
/// once the password verified). Derives the ring key and posts it; prints one line; never the password.
pub fn ring_login(name: &[u8], password: &[u8]) {
    #[cfg(all(feature = "lumen", feature = "login"))]
    {
        let t0 = crate::arch::ms();
        let Some(uid) = crate::fs::users::id_of(name) else { return };
        let mut h = [0u8; crate::fs::users::HOME_MAX];
        let Some(hl) = crate::fs::users::home_of(name, &mut h) else { return };
        let Ok(home) = core::str::from_utf8(&h[..hl]) else { return };
        let mt = crate::shell::vfs_mount_table();
        if !matches!(mt.stat(home), Ok(st) if st.id.is_some()) {
            serial_println!("[holocron] door none reason=home-not-unafs (the ring lives on UnaFS; `holocron unlock` stays)");
            return;
        }
        let (mode, salt, m, t, p) = match ring_bytes(home) {
            Ok(Some(b)) => match holocron_core::format::parse_ring(&b) {
                Ok((hdr, _, _)) => (una_abi::RINGKEY_MODE_OPEN, hdr.salt, hdr.kdf.m_kib, hdr.kdf.t, hdr.kdf.p),
                Err(_) => {
                    serial_println!("[holocron] door none reason=ring-unparsed (Holocron says CORRUPT on its own read)");
                    return;
                }
            },
            Ok(None) => {
                let mut s = [0u8; 16];
                crate::rand::drbg_fill(&mut s);
                (una_abi::RINGKEY_MODE_CREATE, s, una_abi::RING_KDF_M_KIB, una_abi::RING_KDF_T, una_abi::RING_KDF_P) // HOLOCRONARM (B484): the per-arch create parameters (x86 = WINDOW2's; aarch64 19 MiB, its heap is 48)
            }
            Err(why) => {
                serial_println!("[holocron] door none reason={}", why);
                return;
            }
        };
        if let Err(busy) = kdf_grow(m) {
            DOOR_REFUSED.store(if busy { DOOR_BUSY | m } else { m }, core::sync::atomic::Ordering::Release); // MEMROOM: no run of `m` in one piece, or the run busy past the bound (each said); the screen says which in plain words
            return;
        }
        let mut req = alloc::vec![0u8; una_abi::KDF_HDR_LEN + password.len() + salt.len()];
        let Some(n) = una_abi::kdf_request(m, t, p, password, &salt, &mut req) else {
            wipe(&mut req);
            serial_println!("[holocron] door none reason=password-length");
            return;
        };
        let r = kdf(&req[..n]);
        wipe(&mut req);
        let mut key = match r {
            Ok(k) => k,
            Err(e) if e == una_abi::ENOMEM => {
                serial_println!("[holocron] door none reason=kdf-frames-none m_kib={} heap_free_kb={}", m, crate::allocator::heap_free() >> 10); // MEMROOM: no run (frames-none) and the heap had no `m` in one piece
                DOOR_REFUSED.store(m, core::sync::atomic::Ordering::Release);
                return;
            }
            Err(e) if e == una_abi::EBUSY => {
                serial_println!("[holocron] door none reason=kdf-busy m_kib={} wait_ms={}", m, KDF_WAIT_MS); // REVIEW-0f144c0c4 condition 2
                DOOR_REFUSED.store(DOOR_BUSY | m, core::sync::atomic::Ordering::Release);
                return;
            }
            Err(_) => {
                serial_println!("[holocron] door none reason=kdf-refused m_kib={} t={} p={}", m, t, p);
                return;
            }
        };
        let mut door = [0u8; una_abi::RINGKEY_LEN];
        una_abi::ringdoor_encode(&una_abi::RingDoor { mode, m_kib: m, t, p, salt, key, t0_ms: t0, old_key: [0; 32] }, &mut door);
        wipe(&mut key);
        if !door_post(uid, &mut door) {
            return;
        }
        RL_POSTED.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        RL_POST_MODE.store(mode, core::sync::atomic::Ordering::Relaxed);
        RL_T0.store(t0, core::sync::atomic::Ordering::Relaxed);
        serial_println!(
            "[holocron] door kdf=kernel mode={} m_kib={} t={} p={} ms={} -> posted (the password is dropped here; HOLOCRON.ELF takes the key)",
            if mode == una_abi::RINGKEY_MODE_CREATE { "create" } else { "open" }, m, t, p, crate::arch::ms().saturating_sub(t0)
        );
    }
    #[cfg(not(all(feature = "lumen", feature = "login")))]
    let _ = (name, password);
}

/// A create is waiting in the door (the login launch starts HOLOCRON.ELF for it though no ring exists yet).
pub fn door_create_pending() -> bool {
    matches!(&*DOOR.lock(), Door::Key { door, .. } if door[0] == una_abi::RINGKEY_MODE_CREATE)
}

/// The lock screen: post a LOCK for the session user (any posted key is wiped first).
pub fn door_lock(reason: &str) {
    #[cfg(all(feature = "lumen", feature = "login"))]
    {
        let mut nm = [0u8; crate::fs::users::NAME_MAX];
        let Some(n) = crate::fs::users::whoami(&mut nm) else { return };
        let Some(uid) = crate::fs::users::id_of(&nm[..n]) else { return };
        let mut d = DOOR.lock();
        wipe_door(&mut d);
        *d = Door::Lock { uid };
        drop(d);
        serial_println!("[holocron] door lock reason={} -> posted", reason);
    }
    #[cfg(not(all(feature = "lumen", feature = "login")))]
    let _ = reason;
}

/// Put `uid`'s key in the door, and wipe the caller's copy. `false` = their session closed while the key was derived: nothing
/// is posted. [`door_logout`] runs again once the session's uid is 0, so a key posted just before that goes too.
#[cfg(all(feature = "lumen", feature = "login"))]
fn door_post(uid: u32, door: &mut [u8; una_abi::RINGKEY_LEN]) -> bool {
    let mut d = DOOR.lock();
    let open = crate::fs::users::session_uid() == Some(uid);
    if open {
        wipe_door(&mut d);
        *d = Door::Key { uid, door: *door };
    }
    drop(d);
    wipe(door);
    if !open {
        serial_println!("[holocron] door none reason=session-gone");
    }
    open
}

/// Log Out: the door is wiped (HOLOCRON.ELF itself is ended with the session's programs, SECLOGIN M3).
pub fn door_logout() {
    wipe_door(&mut DOOR.lock());
}

/// SYS_RINGKEY's TAKE: `holder` = the caller is Holocron's registered fulfiller; `uid` its live session user.
pub fn door_take(holder: bool, uid: u32, out: &mut [u8; una_abi::RINGKEY_LEN]) -> i64 {
    if !holder || uid == 0 {
        return una_abi::EACCES;
    }
    let mut d = DOOR.lock();
    match &*d {
        Door::Empty => una_abi::RINGKEY_NONE,
        Door::Key { uid: u, door } if *u == uid => {
            out.copy_from_slice(door);
            wipe_door(&mut d);
            RL_TAKEN.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
            una_abi::RINGKEY_KEY
        }
        Door::Lock { uid: u } if *u == uid => {
            *d = Door::Empty;
            una_abi::RINGKEY_LOCK
        }
        _ => una_abi::EACCES, // another user's door: not this process's
    }
}

/// SYS_RINGKEY's REPORT: Holocron's answer to the door it took. Says the witness.
pub fn door_report(holder: bool, uid: u32, status: i32, mode: u8) -> i64 {
    if !holder || uid == 0 {
        return una_abi::EACCES;
    }
    if mode == una_abi::RINGKEY_MODE_REKEY {
        return rekey_report(status); // RINGLOGIN2 (B479): a password change's answer — its own witness, not the login's
    }
    RL_STATUS.store(status, core::sync::atomic::Ordering::Relaxed);
    RL_MODE.store(mode, core::sync::atomic::Ordering::Relaxed);
    let user = session().map(|(n, _, _)| n).unwrap_or_default();
    let ms = crate::arch::ms().saturating_sub(RL_T0.load(core::sync::atomic::Ordering::Relaxed));
    match (mode, status) {
        (una_abi::RINGKEY_MODE_LOCKED, _) => serial_println!("[holocron] ring=locked at=lock-screen user={}", user),
        (_, 0) => serial_println!("[holocron] ring={} at=login user={} ms={}", if mode == una_abi::RINGKEY_MODE_CREATE { "created" } else { "opened" }, user, ms),
        (_, s) if s == holocron_core::wire::status::BAD_PASSWORD && RL_REFUSAL_SAID.swap(true, core::sync::atomic::Ordering::Relaxed) => {} // RINGLOGIN2: said ONCE per boot (a lock-screen unlock asks again)
        (_, s) => serial_println!("[holocron] ring=refused at=login user={} status={} ({})", user, s, status_word(s)),
    }
    0
}

/// STATUS-WORDS-ONE (SR399): the word is holocron_core's ONE table (`wire::status::word`); only the login's bad-password hint is local.
fn status_word(s: i32) -> &'static str {
    use holocron_core::wire::status as st;
    match s {
        st::BAD_PASSWORD => "bad-password: the ring is under another password (a `holocron init`, or a password reset by the administrator, which cannot re-key it); `holocron unlock <that password>` opens it",
        _ => st::word(s),
    }
}

/// `tests ringlogin`: did THIS boot's login open the ring (no typed `holocron unlock`), and does the running
/// Holocron answer unlocked — i.e. could a sealed Bluetooth bond reconnect now, before any typed unlock.
pub fn ringlogin_selftest() {
    use core::sync::atomic::Ordering::Relaxed;
    let (posted, taken, st, mode) = (RL_POSTED.load(Relaxed), RL_TAKEN.load(Relaxed), RL_STATUS.load(Relaxed), RL_MODE.load(Relaxed));
    let at_login = st == 0 && (mode == una_abi::RINGKEY_MODE_CREATE || mode == una_abi::RINGKEY_MODE_OPEN);
    let live = live_state();
    let ring = match live {
        Some(holocron_core::wire::RingState::Unlocked) => "open",
        Some(holocron_core::wire::RingState::Locked) => "locked",
        Some(holocron_core::wire::RingState::NoRing) => "none",
        None => "no-holocron",
    };
    let reconnect = at_login && ring == "open";
    let made = match RL_POST_MODE.load(Relaxed) {
        una_abi::RINGKEY_MODE_CREATE => "created",
        una_abi::RINGKEY_MODE_OPEN => "opened",
        _ => "none",
    };
    let rekey = rekey_fixture(); // RINGLOGIN2 (B479)
    let arm = if cfg!(target_arch = "aarch64") { "aarch64" } else { "x86" };
    let settings = settings_rekey_word(); // SETTINGSREKEY (B483)
    let pass = reconnect && rekey && settings != "FAIL"; let skip = if pass || !rekey || settings == "FAIL" { None } else { no_ring_home() }; // QEMUCLASS2 (B590): the login leg on a home the door refuses (file tail) is SKIP; the rekey legs still decide
    serial_println!(
        ":: RINGLOGIN: ring={} at={} reconnect_before_unlock={} rekey={} settings_rekey={} settings_rekeyed={} arm={} passwd_rekeyed={} door={} posted={} taken={} report={} -> {}{} ::",
        ring, if at_login { "login" } else { "none" }, if reconnect { "ok" } else if skip.is_some() { "-" } else { "FAIL" }, if rekey { "ok" } else { "FAIL" }, settings, RL_REKEYED_SETTINGS.load(Relaxed), arm,
        RL_REKEYED.load(Relaxed), made, posted, taken,
        if st == i32::MIN { "none" } else { status_word_short(st) }, if pass { "PASS" } else if skip.is_some() { "SKIP reason=" } else { "FAIL" }, skip.as_deref().unwrap_or("")
    );
}

fn status_word_short(s: i32) -> &'static str {
    if s == 0 { "ok" } else { status_word(s).split(':').next().unwrap_or("refused") }
}

/// Holocron's live state through its Status verb, asked as the session user (BTKEYSEAL's relay).
fn live_state() -> Option<holocron_core::wire::RingState> {
    #[cfg(all(feature = "lumen", feature = "busreg", feature = "login"))]
    {
        let (name, uid, _) = session()?;
        let s = holocron_core::wire::user_principal(&name, uid);
        if s.len() > 30 {
            return None;
        }
        let mut prin = [0u8; 32];
        prin[0] = 5; // PRIN_USER
        prin[1] = s.len() as u8;
        prin[2..2 + s.len()].copy_from_slice(s.as_bytes());
        return match crate::prefs_client::relay_tag(holocron_core::wire::VERB_STATUS, prin, &[], 500) {
            Ok((0, b)) => holocron_core::wire::decode_status(&b).map(|(st, _, _)| st),
            _ => None,
        };
    }
    #[cfg(not(all(feature = "lumen", feature = "busreg", feature = "login")))]
    None
}

// =================================================================================================
// RINGLOGIN2 (rmbp-ledger B479) — THE RING FOLLOWS THE PASSWORD. TAIL-APPENDED.
//
// `passwd` (fs::users, the session's own row) asks the CURRENT password first and verifies it; once the new
// credential is written it calls [`ring_rekey`]: the ring HEADER is read, BOTH keys are derived with [`kdf`] at
// the header's salt and parameters (which the re-wrap keeps), and a REKEY door (una-abi `RINGKEY_MODE_REKEY`, the
// old key beside the new) is posted for HOLOCRON.ELF, which re-wraps through `holocron_core`'s ONE re-wrap
// (`Ring::rewrap_keyed`, via `Holocron::rekey_with_keys`) and reports; [`rekey_report`] says the witness. A
// failed re-wrap keeps the old ring (holocron_core writes nothing until the re-wrap succeeds, and puts back
// what a failed write touched). An administrator's reset has no old password: the ring is NOT re-keyed
// ([`ring_kept_admin_reset`] says so once), and the next login's refusal is said once with the way back.
// Design: docs/dev/evidence/rmbp-1005/ringlogin2.md.
// =================================================================================================

/// A login refusal (bad-password) was said this boot — it is said once.
static RL_REFUSAL_SAID: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
/// Re-wraps reported OK this boot, and the posted REKEY's clock.
static RL_REKEYED: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
static RL_REKEY_T0: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
/// SETTINGSREKEY (B483): the posted REKEY's origin (0 `passwd`, 1 `settings`) and Settings' re-wraps reported OK.
static RL_REKEY_AT: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);
static RL_REKEYED_SETTINGS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// SYS_KDF's body over `password` at `salt` and parameters — the key or the wire's reason word.
#[cfg(all(feature = "lumen", feature = "login"))]
fn derive_at(password: &[u8], salt: &[u8; 16], m: u32, t: u32, p: u32) -> Result<[u8; 32], &'static str> {
    let mut req = alloc::vec![0u8; una_abi::KDF_HDR_LEN + password.len() + salt.len()];
    let Some(n) = una_abi::kdf_request(m, t, p, password, salt, &mut req) else {
        wipe(&mut req);
        return Err("password-length");
    };
    let r = kdf(&req[..n]);
    wipe(&mut req);
    r.map_err(|e| if e == una_abi::ENOMEM { "kdf-enomem" } else { "kdf-refused" })
}

/// `passwd`'s half: `name`'s password changed from `old` (verified by the caller) to `new` (already written).
/// Derives both ring keys and posts a REKEY door; starts HOLOCRON.ELF when it is not running. One line.
pub fn ring_rekey(name: &[u8], old: &[u8], new: &[u8]) {
    ring_rekey_at(name, old, new, "passwd");
}

/// SETTINGSREKEY (B483): [`ring_rekey`] with the change's origin (`passwd` or `settings`) on every line it says
/// and on HOLOCRON.ELF's answer. Settings' change form calls this from the `login-submit` worker.
pub fn ring_rekey_at(name: &[u8], old: &[u8], new: &[u8], at: &'static str) {
    #[cfg(all(feature = "lumen", feature = "login"))]
    {
        let t0 = crate::arch::ms();
        let Some(uid) = crate::fs::users::id_of(name) else { return };
        let mut h = [0u8; crate::fs::users::HOME_MAX];
        let Some(hl) = crate::fs::users::home_of(name, &mut h) else { return };
        let Ok(home) = core::str::from_utf8(&h[..hl]) else { return };
        let hdr = match ring_bytes(home) {
            Ok(Some(b)) => match holocron_core::format::parse_ring(&b) {
                Ok((hdr, _, _)) => hdr,
                Err(_) => {
                    serial_println!("[holocron] door none at={} reason=ring-unparsed (the ring is NOT re-keyed; Holocron says CORRUPT on its own read)", at);
                    return;
                }
            },
            Ok(None) => {
                serial_println!("[holocron] ring=none at={} (nothing to re-key: the next login makes the ring under the new password)", at);
                return;
            }
            Err(why) => {
                serial_println!("[holocron] door none at={} reason={} (the ring is NOT re-keyed)", at, why);
                return;
            }
        };
        let (m, t, p) = (hdr.kdf.m_kib, hdr.kdf.t, hdr.kdf.p);
        let mut k_old = match derive_at(old, &hdr.salt, m, t, p) {
            Ok(k) => k,
            Err(why) => {
                serial_println!("[holocron] door none at={} reason={} m_kib={} t={} p={} (the ring is NOT re-keyed)", at, why, m, t, p);
                return;
            }
        };
        let mut k_new = match derive_at(new, &hdr.salt, m, t, p) {
            Ok(k) => k,
            Err(why) => {
                wipe(&mut k_old);
                serial_println!("[holocron] door none at={} reason={} m_kib={} t={} p={} (the ring is NOT re-keyed)", at, why, m, t, p);
                return;
            }
        };
        let mut door = [0u8; una_abi::RINGKEY_LEN];
        una_abi::ringdoor_encode(&una_abi::RingDoor { mode: una_abi::RINGKEY_MODE_REKEY, m_kib: m, t, p, salt: hdr.salt, key: k_new, t0_ms: t0, old_key: k_old }, &mut door);
        wipe(&mut k_old);
        wipe(&mut k_new);
        if !door_post(uid, &mut door) {
            return;
        }
        RL_POSTED.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        RL_REKEY_T0.store(t0, core::sync::atomic::Ordering::Relaxed);
        RL_REKEY_AT.store(if at == "settings" { 1 } else { 0 }, core::sync::atomic::Ordering::Relaxed); // SETTINGSREKEY: the answer says where the change was made
        serial_println!(
            "[holocron] door kdf=kernel mode=rekey m_kib={} t={} p={} ms={} at={} -> posted (both passwords are dropped here; HOLOCRON.ELF re-wraps, the salt and parameters kept)",
            m, t, p, crate::arch::ms().saturating_sub(t0), at
        );
        holocron_start(name); // HOLOCRON.ELF takes the door at its start when it is not already running (MEMROOM: not a new session, so the restart count stays)
    }
    #[cfg(not(all(feature = "lumen", feature = "login")))]
    let _ = (name, old, new, at);
}

/// `passwd <name>` by the administrator: no old password, so the ring is NOT re-keyed. Said once, at the change.
pub fn ring_kept_admin_reset(name: &[u8]) {
    ring_kept_admin_reset_at(name, "passwd");
}

/// SETTINGSREKEY (B483): [`ring_kept_admin_reset`] with the change's origin (Settings' Users pane Reset says `settings`).
pub fn ring_kept_admin_reset_at(name: &[u8], at: &'static str) {
    #[cfg(all(feature = "lumen", feature = "login"))]
    {
        let mut h = [0u8; crate::fs::users::HOME_MAX];
        let Some(hl) = crate::fs::users::home_of(name, &mut h) else { return };
        let Ok(home) = core::str::from_utf8(&h[..hl]) else { return };
        if ring_root(home) != "none" {
            serial_println!(
                "[holocron] ring=kept at={} user={} reason=admin-reset (no old password: the ring stays under the old one; the next login says the way back once)",
                at, core::str::from_utf8(name).unwrap_or("?")
            );
        }
    }
    #[cfg(not(all(feature = "lumen", feature = "login")))]
    let _ = (name, at);
}

/// HOLOCRON.ELF's answer to a REKEY door. Says the witness.
fn rekey_report(status: i32) -> i64 {
    let user = session().map(|(n, _, _)| n).unwrap_or_default();
    let ms = crate::arch::ms().saturating_sub(RL_REKEY_T0.load(core::sync::atomic::Ordering::Relaxed));
    let settings = RL_REKEY_AT.load(core::sync::atomic::Ordering::Relaxed) == 1; // SETTINGSREKEY (B483)
    let at = if settings { "settings" } else { "passwd" };
    if status == 0 {
        RL_REKEYED.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        if settings { RL_REKEYED_SETTINGS.fetch_add(1, core::sync::atomic::Ordering::Relaxed); }
        serial_println!("[holocron] ring=rekeyed at={} user={} ms={}", at, user, ms);
    } else {
        serial_println!(
            "[holocron] ring=rekey-refused at={} user={} status={} ({}) -> the old ring is kept: the next login reads bad-password; `holocron unlock <old password>` opens it",
            at, user, status, status_word_short(status)
        );
    }
    0
}

/// `tests ringlogin`'s `rekey=`: holocron_core's ONE re-wrap on a RAM ring (the production suite, floor
/// parameters, keys from [`kdf`] — the kernel's derivation): a wrong old key keeps the ring byte for byte; the
/// re-wrap keeps the salt; after it the new key opens the ring and its secret and the old key is refused.
fn rekey_fixture() -> bool {
    use holocron_core::cc::{CryptoCore, DrbgEntropy};
    use holocron_core::seal::KdfParams;
    use holocron_core::service::{Holocron, MemStore, Store};
    use holocron_core::wire::{status, Request};
    use holocron_core::zero::Key;
    let f = KdfParams::FLOOR;
    let salt = [0x52u8; 16];
    let key = |pw: &[u8]| -> Option<[u8; 32]> {
        let mut req = alloc::vec![0u8; una_abi::KDF_HDR_LEN + pw.len() + 16];
        let n = una_abi::kdf_request(f.m_kib, f.t, f.p, pw, &salt, &mut req)?;
        kdf(&req[..n]).ok()
    };
    let (Some(k1), Some(k2), Some(kx)) = (key(b"rl2-old"), key(b"rl2-new"), key(b"rl2-wrong")) else { return false };
    let owner = String::from("user:rl2fixture#4243");
    let me = Some(owner.as_str());
    let mk = |store: MemStore| DrbgEntropy::new(crate::rand::KernelEntropy, b"ringlogin2 rekey").ok().map(|rng| Holocron::new(CryptoCore, CryptoCore, store, rng, owner.clone(), f));
    let Some(mut h) = mk(MemStore::default()) else { return false };
    if h.unlock_with_key(true, salt, f, Key::from_bytes(k1)).is_err() {
        return false;
    }
    let put = Request::Put { ns: "bt".into(), name: "a1b2c3d4e5f6".into(), kind: "rl2-fixture".into(), label: "rl2".into(), data: alloc::vec![7; 16] };
    if h.handle(me, put.verb(), &put.encode_body(), 0, 0).status != status::OK {
        return false;
    }
    let before = h.store_mut().read_ring().ok().flatten();
    let wrong_kept = h.rekey_with_keys(Key::from_bytes(kx), Key::from_bytes(k2)) == Err(status::BAD_PASSWORD) && h.store_mut().read_ring().ok().flatten() == before;
    let done = h.rekey_with_keys(Key::from_bytes(k1), Key::from_bytes(k2)) == Ok(1);
    let after = h.store_mut().read_ring().ok().flatten();
    let salt_kept = match (&before, &after) {
        (Some(a), Some(b)) => matches!((holocron_core::format::parse_ring(a), holocron_core::format::parse_ring(b)), (Ok((x, _, _)), Ok((y, _, _))) if x.salt == y.salt && x.kdf == y.kdf),
        _ => false,
    };
    let store = h.store_mut().clone();
    let Some(mut h2) = mk(store) else { return false };
    let old_refused = h2.unlock_with_key(false, salt, f, Key::from_bytes(k1)) == Err(status::BAD_PASSWORD);
    let new_opens = h2.unlock_with_key(false, salt, f, Key::from_bytes(k2)) == Ok(());
    let get = Request::Get { ns: "bt".into(), name: "a1b2c3d4e5f6".into() };
    let r = h2.handle(me, get.verb(), &get.encode_body(), 0, 0);
    let secret_ok = r.status == status::OK && r.body.as_slice() == [7u8; 16];
    wrong_kept && done && salt_kept && old_refused && new_opens && secret_ok
}

// =================================================================================================
// SETTINGSREKEY (rmbp-ledger B483) — `tests ringlogin`'s `settings_rekey=`. TAIL-APPENDED.
// The Settings change form's mode map and its REAL worker body (`video::crystal::login`): see
// docs/dev/evidence/rmbp-1005/settingsrekey.md.
// =================================================================================================

fn settings_rekey_word() -> &'static str {
    #[cfg(all(feature = "login", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
    {
        crate::video::crystal::login::settings_rekey_fixture()
    }
    #[cfg(not(all(feature = "login", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))))]
    {
        "no-form"
    }
}

// QEMUCLASS2 (rmbp-ledger B590) — TAIL-APPENDED. QEMUIMAGE26 read `:: RINGLOGIN: ring=no-holocron at=none
// reconnect_before_unlock=FAIL … door=none posted=0 … -> FAIL ::`, and earlier on the same wire `[holocron] door none
// reason=home-not-unafs`: the login's half ([`ring_login`]) posts the ring key only when the session home has inode ids
// (`mt.stat(home)` `id.is_some()` — the ring lives on UnaFS), and [`after_login`] starts no Holocron without a ring or a
// create waiting in the door. QEMU's root is a FAT ESP (`fat:rw:`, no UnaFS): the login leg cannot run there, and the
// fixture printed FAIL for the environment. It now asks the door's own predicate and says SKIP with QEMUSKIP's (B613)
// word: `home-not-writable(<k>)` when `fs::vfs::home_unwritable` names the refusing volume, else the door's own
// `home-not-unafs`. A UnaFS home runs the leg as before; the RINGLOGIN2/SETTINGSREKEY legs still FAIL the line.

/// `Some(reason)` when the session's home is one [`ring_login`] refuses (no inode ids: not UnaFS); `None` otherwise.
fn no_ring_home() -> Option<String> {
    let (_, _, home) = session()?;
    let mt = crate::shell::vfs_mount_table();
    if matches!(mt.stat(&home), Ok(st) if st.id.is_some()) {
        return None;
    }
    Some(match crate::fs::vfs::home_unwritable(&mt, &home) {
        Some(k) => alloc::format!("home-not-writable({})", k),
        None => String::from("home-not-unafs"),
    })
}

// =================================================================================================
// VOLKEY (rmbp-ledger B684) M1 + M3 — the volume key slot's KERNEL half. TAIL-APPENDED.
//
// The slot format, the wraps and the mount gate are the `unafs` crate's (`unafs::keyslot`, unafs-records.md
// §R2a — ONE implementation, BP-storage-7); the kernel supplies the entropy (`rand::drbg_fill`) and proves the
// password KEK is SYS_KDF's (the same Argon2id call). Nothing here keeps a key (BP-security-11): `KeySlot::lock`
// returns the slot and the recovery words, and the words wipe themselves when the caller drops them.
//
// NOT here (VOLKEY's STOP, reported with the exact change): keying the LIVE root at the set-password screen.
// The kernel mounts the root before anyone can type (USERS.DAT is on it, BP-storage-13), and three mount sites
// outside this arc's files (`fs/unafs.rs:452` is in it; `install/unafsmirror.rs:149/161` and
// `arch/aarch64/sdmmc_tegra.rs:2333` are not) would answer `KeyRequired` for a keyed root on the next boot.
// KEYBOOT (B688) built that unlock (`fs::unafs::unlock_root`): `users::keyboot_key_root` now keys the LIVE root with the first administrator's password.
// =================================================================================================

/// The slot's randomness: the kernel's generator.
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
fn slot_draw(b: &mut [u8]) {
    let _ = crate::rand::drbg_fill(b);
}

/// How many times `needle` occurs in `hay` (the never-on-disk scan).
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
fn volkey_count(hay: &[u8], needle: &[u8]) -> usize {
    if needle.is_empty() || needle.len() > hay.len() {
        return 0;
    }
    hay.windows(needle.len()).filter(|w| *w == needle).count()
}

/// `tests volkey` (M3): on a RAM volume — key it, then: no key = refused, a wrong password = refused, the
/// password opens it, the 24 words (and the words cut to four letters) open it, a one-word typo is refused before
/// any key work; the slot survives a grow; the password KEK equals SYS_KDF's for the slot's salt; and the data
/// key, the recovery words, their bytes and the password occur 0 times in the volume's bytes (`sends=`). Floor
/// KDF costs; no secret on the wire — this fixture prints counts and words like `ok` only.
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
pub fn volkey_selftest() {
    use ::unafs::fs::FileSystemError;
    use ::unafs::{KdfParams, KeySlotError, MemDevice, UnaFS, Unlock};
    const PW: &[u8] = b"volkey-fixture-pw";
    const WRONG: &[u8] = b"volkey-fixture-pX";
    const WITNESS: &[u8] = b"VOLKEY witness: opened with the key";
    const FROM: u64 = 512;
    const TO: u64 = 640;
    let t0 = crate::arch::ms();
    let fail = |why: &str| serial_println!(":: VOLKEY: wrapped=0 mount_nokey=none mount_key=none recovery=none sends=0 -> FAIL ({}) ::", why);
    // ── a RAM volume with a witness file, locked with a password, then grown (block 0 rewritten: the slot must stay) ──────────
    let mut fs = match UnaFS::format(MemDevice::with_blocks(FROM), 0) {
        Ok(f) => f,
        Err(_) => return fail("format refused"),
    };
    let root = fs.superblock().root_inode;
    let wrote = fs.create_file(root, "w.txt".into()).and_then(|id| fs.write_data(id, 0, WITNESS)).is_ok();
    let mut dev = fs.into_device(); dev.resize_blocks(TO); // UNAFSCONTRACT3 (SR10250): the device is crate-private: resized between two mounts
    let Ok(mut fs) = UnaFS::mount(dev) else { return fail("remount of the resized image refused") };
    let (Some(open), Some(held)) = (fs.key_slot().cloned(), fs.volume_key().cloned()) else { return fail("a new volume has no slot") };
    let (slot, words, key) = match open.lock(&held, PW, KdfParams::FLOOR, &mut slot_draw) {
        Ok(x) => x,
        Err(e) => return fail(match e { KeySlotError::NoMemory => "kdf memory", _ => "seal refused" }),
    };
    let salt = *slot.salt();
    let set = fs.replace_key_slot(slot.clone(), &key).is_ok();
    let grown = fs.grow(TO).is_ok();
    let bytes = fs.into_device().into_bytes();
    let on_disk = matches!(::unafs::KeySlot::parse(&bytes[..::unafs::BLOCK_SIZE as usize]), Ok(Some(s)) if s == slot);
    // ── the wrap is SYS_KDF's: the kernel's body and the crate's KEK agree for the slot's salt ─────────────
    let mut req = alloc::vec![0u8; una_abi::KDF_HDR_LEN + PW.len() + salt.len()];
    let f = KdfParams::FLOOR;
    let sys = una_abi::kdf_request(f.m_kib, f.t, f.p, PW, &salt, &mut req).and_then(|n| kdf(&req[..n]).ok());
    let crate_kek = ::unafs::keyslot::password_kek(PW, &salt, f).ok();
    let same_kdf = matches!((&sys, &crate_kek), (Some(a), Some(b)) if a == b);
    if let Some(mut k) = sys { wipe(&mut k); }
    if let Some(mut k) = crate_kek { wipe(&mut k); }
    let wrapped = wrote && set && grown && on_disk && same_kdf;
    // ── no key, a wrong key: refused ────────────────────────────────────────────────────────────────────────
    let nokey = UnaFS::mount(MemDevice::from_bytes(bytes.clone()));
    let nokey_ok = matches!(nokey, Err(FileSystemError::KeyRequired));
    drop(nokey);
    let wrong = UnaFS::mount_with(MemDevice::from_bytes(bytes.clone()), &Unlock::Password(WRONG));
    let wrong_ok = matches!(wrong, Err(FileSystemError::KeySlot(KeySlotError::KeyRefused)));
    drop(wrong);
    let mount_nokey = if nokey_ok && wrong_ok { "refused" } else if !nokey_ok { "OPENED" } else { "wrong-key-OPENED" };
    // ── the password opens it, the witness reads back, the volume is the grown size ─────────────────────────
    let read_back = |m: &mut UnaFS<MemDevice>| m.resolve_path("/w.txt").and_then(|id| m.read_data(id, 0, WITNESS.len() as u64)).is_ok_and(|d| d == WITNESS);
    let (key_ok, pw_key) = match UnaFS::mount_with(MemDevice::from_bytes(bytes.clone()), &Unlock::Password(PW)) {
        Ok(mut m) => {
            let ok = read_back(&mut m) && m.superblock().block_count == TO;
            (ok, m.key_slot().and_then(|s| s.unwrap(&Unlock::Password(PW)).ok()))
        }
        Err(_) => (false, None),
    };
    // ── the recovery words open it (whole and cut to four letters); a one-word typo is refused first ───────
    let mut cut = String::new();
    for (i, w) in words.as_str().split(' ').enumerate() {
        if i > 0 { cut.push(' '); }
        cut.push_str(&w[..w.len().min(4)]);
    }
    let mut typo = String::new();
    for (i, w) in words.as_str().split(' ').enumerate() {
        if i > 0 { typo.push(' '); }
        typo.push_str(if i == 5 { if w == "zone" { "able" } else { "zone" } } else { w });
    }
    let rc_key = slot.unwrap(&Unlock::Recovery(words.as_str())).ok();
    let rc_mount = UnaFS::mount_with(MemDevice::from_bytes(bytes.clone()), &Unlock::Recovery(words.as_str())).is_ok_and(|mut m| read_back(&mut m));
    let rc_cut = slot.unwrap(&Unlock::Recovery(&cut)).is_ok();
    let rc_typo = matches!(slot.unwrap(&Unlock::Recovery(&typo)), Err(KeySlotError::BadRecovery) | Err(KeySlotError::KeyRefused)); // the checksum catches it (1 in 65536 reaches the tag, which refuses)
    let same_key = matches!((&pw_key, &rc_key), (Some(a), Some(b)) if a.bytes() == b.bytes());
    let recovery = rc_mount && rc_cut && rc_typo && same_key;
    // ── never on the disk: the data key, the words, their bytes, the password ──────────────────────────────
    let mut entropy = ::unafs::keyslot::parse_recovery(words.as_str()).unwrap_or([0; ::unafs::keyslot::RECOVERY_ENTROPY]);
    let mut sends = volkey_count(&bytes, PW) + volkey_count(&bytes, words.as_str().as_bytes()) + volkey_count(&bytes, &entropy);
    if let Some(k) = &pw_key { sends += volkey_count(&bytes, k.bytes()); }
    wipe(&mut entropy);
    let (mut cut, mut typo) = (cut.into_bytes(), typo.into_bytes());
    wipe(&mut cut);
    wipe(&mut typo);
    drop((pw_key, rc_key, words));
    serial_println!(
        "[volkey] fx kdf=argon2id m={}KiB t={} p={} slot=sector1 sys_kdf={} grow_kept={} typo={} cut4={} ms={}",
        f.m_kib, f.t, f.p, if same_kdf { "same" } else { "DIFFERS" }, if grown && on_disk { "yes" } else { "NO" },
        if rc_typo { "refused" } else { "ACCEPTED" }, if rc_cut { "ok" } else { "FAIL" }, crate::arch::ms().saturating_sub(t0)
    );
    let pass = wrapped && mount_nokey == "refused" && key_ok && recovery && sends == 0;
    serial_println!(
        ":: VOLKEY: wrapped={} mount_nokey={} mount_key={} recovery={} sends={} -> {} ::",
        wrapped as u8, mount_nokey, if key_ok { "ok" } else { "FAIL" }, if recovery { "ok" } else { "FAIL" }, sends, if pass { "PASS" } else { "FAIL" }
    );
}

// =================================================================================================
// KEYBOOT (rmbp-ledger B688) — `tests keyboot`. TAIL-APPENDED, registered beside `volkey` (tests.rs, line-neutral).
//
// On a scratch RAM volume, through the crate calls the boot makes: KEY it as the first administrator's keying does
// (`KeySlot::lock` + `replace_key_slot`), then a remount without the key and with a wrong one is REFUSED (the gate every
// lazy bind of a locked root meets), the password and the 24 words each OPEN it (the two modes of the unlock form's
// `mount_with`) with the witness file read back, a second keying is refused, and the words go through the SAME
// one-shot hand-over the keying uses (`users::keyboot_words_park/take`): taken once, never again. The REKEY leg
// re-wraps the slot for a new password (`rewrap_password` + `replace_key_slot`, `users::keyboot_rekey`'s calls): the
// old password is refused, the new one and the unchanged words open it. Floor KDF costs; no secret on the wire.
// =================================================================================================

/// KEYBOOT: the rekey leg — open the keyed volume with `pw`, re-wrap its slot for `new` (`rewrap_password`, the
/// call `users::keyboot_rekey` makes) and replace it; then the old password is refused, the new one opens the volume
/// and the unchanged recovery words still do. `ok` or the first leg that failed.
#[cfg(all(feature = "login", any(target_arch = "aarch64", feature = "unafs")))]
fn keyboot_rekey_leg(bytes: &[u8], pw: &[u8], new: &[u8], words: &str) -> &'static str {
    use ::unafs::fs::FileSystemError;
    use ::unafs::{KeySlotError, MemDevice, UnaFS, Unlock};
    let Ok(mut fs) = UnaFS::mount_with(MemDevice::from_bytes(bytes.to_vec()), &Unlock::Password(pw)) else {
        return "open-FAIL";
    };
    let (Some(slot), Some(key)) = (fs.key_slot().cloned(), fs.volume_key().cloned()) else {
        return "unkeyed-FAIL";
    };
    let Ok(next) = slot.rewrap_password(&Unlock::Password(pw), new, &mut |b: &mut [u8]| {
        let _ = crate::rand::drbg_fill(b);
    }) else {
        return "rewrap-FAIL";
    };
    if fs.replace_key_slot(next, &key).is_err() {
        return "write-FAIL";
    }
    let after = fs.into_device().into_bytes();
    // UNAFSCONTRACT3 (SR10250): into_device ended the instance
    let old_refused = matches!(UnaFS::mount_with(MemDevice::from_bytes(after.clone()), &Unlock::Password(pw)), Err(FileSystemError::KeySlot(KeySlotError::KeyRefused)));
    let new_opens = UnaFS::mount_with(MemDevice::from_bytes(after.clone()), &Unlock::Password(new)).is_ok();
    let words_open = UnaFS::mount_with(MemDevice::from_bytes(after), &Unlock::Recovery(words)).is_ok();
    match (old_refused, new_opens, words_open) {
        (true, true, true) => "ok",
        (false, _, _) => "old-OPENS",
        (_, false, _) => "new-FAIL",
        _ => "words-FAIL",
    }
}

/// `tests keyboot` (see the section head).
#[cfg(all(feature = "login", any(target_arch = "aarch64", feature = "unafs")))]
pub fn keyboot_selftest() {
    use ::unafs::fs::FileSystemError;
    use ::unafs::{KdfParams, KeySlotError, MemDevice, UnaFS, Unlock};
    const PW: &[u8] = b"keyboot-fixture-pw";
    const WRONG: &[u8] = b"keyboot-fixture-pX";
    const WITNESS: &[u8] = b"KEYBOOT witness: the scratch root opened with its key";
    let t0 = crate::arch::ms();
    let fail = |why: &str| serial_println!(":: KEYBOOT: keyed=0 refused=0 unlock_pw=none unlock_words=none rekey=none words_shown_once=0 -> FAIL ({}) ::", why);
    let mut fs = match UnaFS::format(MemDevice::with_blocks(512), 0) {
        Ok(f) => f,
        Err(_) => return fail("format refused"),
    };
    let root = fs.superblock().root_inode;
    let wrote = fs.create_file(root, "w.txt".into()).and_then(|id| fs.write_data(id, 0, WITNESS)).is_ok();
    let (Some(open), Some(held)) = (fs.key_slot().cloned(), fs.volume_key().cloned()) else { return fail("a new volume has no slot") };
    let (slot, words, key) = match open.lock(&held, PW, KdfParams::FLOOR, &mut slot_draw) {
        Ok(x) => x,
        Err(KeySlotError::NoMemory) => return fail("kdf memory"),
        Err(_) => return fail("seal refused"),
    };
    let keyed = wrote && fs.replace_key_slot(slot.clone(), &key).is_ok() && fs.key_slot() == Some(&slot);
    let bytes = fs.into_device().into_bytes();
    // UNAFSCONTRACT3 (SR10250): into_device ended the instance
    // ── remount without the key, and with a wrong one: refused ─────────────────────────────────────────────────
    let nokey = matches!(UnaFS::mount(MemDevice::from_bytes(bytes.clone())), Err(FileSystemError::KeyRequired));
    let wrong = matches!(UnaFS::mount_with(MemDevice::from_bytes(bytes.clone()), &Unlock::Password(WRONG)), Err(FileSystemError::KeySlot(KeySlotError::KeyRefused)));
    let refused = nokey && wrong;
    // ── the password opens it (and a second keying is refused); the words open it ──────────────────────────────
    let read_back = |m: &mut UnaFS<MemDevice>| m.resolve_path("/w.txt").and_then(|id| m.read_data(id, 0, WITNESS.len() as u64)).is_ok_and(|d| d == WITNESS);
    let unlock_pw = UnaFS::mount_with(MemDevice::from_bytes(bytes.clone()), &Unlock::Password(PW)).is_ok_and(|mut m| {
        read_back(&mut m) && matches!(slot.lock(&key, WRONG, KdfParams::FLOOR, &mut slot_draw), Err(KeySlotError::AlreadyKeyed))
    });
    let unlock_words = UnaFS::mount_with(MemDevice::from_bytes(bytes.clone()), &Unlock::Recovery(words.as_str())).is_ok_and(|mut m| read_back(&mut m));
    let rekey = keyboot_rekey_leg(&bytes, PW, b"keyboot-fixture-new", words.as_str());
    // ── the words' one showing: the keying's own hand-over, taken once and never again ─────────────────────────
    let taken0 = crate::fs::users::keyboot_words_taken();
    let parked = crate::fs::users::keyboot_words_park(words);
    let first = crate::fs::users::keyboot_words_take().is_some();
    let second = crate::fs::users::keyboot_words_take().is_none();
    let once = parked && first && second && crate::fs::users::keyboot_words_taken() == taken0 + 1;
    serial_println!(
        "[keyboot] fx kdf=argon2id m={}KiB t={} p={} nokey={} wrong={} parked={} ms={}",
        KdfParams::FLOOR.m_kib, KdfParams::FLOOR.t, KdfParams::FLOOR.p,
        if nokey { "refused" } else { "OPENED" }, if wrong { "refused" } else { "OPENED" },
        if parked { "yes" } else { "busy" }, crate::arch::ms().saturating_sub(t0)
    );
    let pass = keyed && refused && unlock_pw && unlock_words && rekey == "ok" && once;
    serial_println!(
        ":: KEYBOOT: keyed={} refused={} unlock_pw={} unlock_words={} rekey={} words_shown_once={} -> {} ::",
        keyed as u8, refused as u8, if unlock_pw { "ok" } else { "FAIL" }, if unlock_words { "ok" } else { "FAIL" }, rekey, once as u8,
        if pass { "PASS" } else { "FAIL" }
    );
}

/// KNOBOFF (seat, 2026-10-26): the ring-3 spawn exists on x86 and the aarch64 EL0 image; the aarch64 leg without EL0
/// has no program to start, so the login's Holocron spawn reads as not started through this one fn.
#[cfg(any(target_arch = "x86_64", feature = "aarch64_el0"))]
fn holocron_spawn(b: &[u8]) -> Result<(u64, u64, u64), &'static str> { crate::arch::syscall::spawn_user_image_bg_argv(b, &["holocron"]) }
#[cfg(not(any(target_arch = "x86_64", feature = "aarch64_el0")))]
fn holocron_spawn(_b: &[u8]) -> Result<(u64, u64, u64), &'static str> { Err("no-el0") }

/// MEMROOM (third review 3): the usermem slot of what `holocron_spawn` placed, from its second field — x86's
/// `Mapped::slot` (the slot `slot_begin` opened), aarch64's ASID, which is slot + 1 (boot.rs, the slot table).
fn holocron_um_slot(spawned: u64) -> usize {
    #[cfg(target_arch = "aarch64")]
    { (spawned as usize).wrapping_sub(1) }
    #[cfg(not(target_arch = "aarch64"))]
    { spawned as usize }
}

/// tests memroom's kill leg: take the run and drop the guard WITHOUT releasing it — the state a holder reaped mid-run
/// leaves (its guard is never dropped). The run is released only by `kdf_task_gone` for this task.
pub fn test_hold_run_forever() -> bool {
    match kdf_take() {
        Ok(g) => {
            core::mem::forget(g);
            true
        }
        Err(_) => false,
    }
}

/// tests memroom: the run's lock is free now (a later kernel KDF would not wait).
pub fn test_run_free() -> bool {
    KDF_RUN.try_lock().is_some() && KDF_HOLDER.load(core::sync::atomic::Ordering::Acquire) == 0
}
