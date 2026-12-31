// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Matrix — fs-core (FATREPLACE, LEDGER SR10253: the kernel half of `fatswap_core`'s chain swap)
//!
//! FATREPLACE — the kernel's [`ChainVolume`] for the FAT backend, and the four kernel-only pieces around
//! it. The ORDER of a whole-file replace and its ANSWER live in `fatswap_core::replace` and nowhere else;
//! this file supplies the device calls (through the existing `FatFs` primitives, a child module so it
//! calls them rather than copying them) and the kernel's own concurrency:
//!
//! * the per-volume FAT lock ([`vol_lock`]): every `FatBackend` mutator, `replace` and a FAT composite take
//!   it, so a mount-table unlink, write, truncate, rename or create never interleaves a swap;
//! * the slot compare ([`slot_matches`]): the swap's publish, `write_grow`'s publish
//!   ([`publish_dirent_if`]) and the deferred SD publish write a directory slot only while it still names
//!   the chain the writer started from; a stale writer gets `FatError::Stale` and publishes nothing;
//! * the reader fence ([`seq_read`]): `FatBackend::read` re-runs when a publish happened under it;
//! * the old chain's free: deferred to the last close of an aarch64 EL0 descriptor that still holds it
//!   (`openfile_mark_pending_or_none_by_dir`, under the NAMESPACE hold), else freed after the publish.
//!
//! Every FAT source answers `IssueOrderOnly` except the two with a real device flush (AHCI under
//! `ahciroot`, NVMe), where FAT writes are refused anyway: no FAT replace today is `Durable`.
//! X86 ROSTER: the volume lock serializes the `FatBackend` mutators and `replace` among themselves; the direct
//! `FatFs` writers of the roster are not behind it, but since R12 every FAT-table write on x86 passes the REAL
//! `with_fat_lock` (preempt-off + `FAT_MUTATION`), so no two writers can claim one cluster, and since R14 every
//! directory write on both arches passes the REAL `with_dir_lock` and re-checks the bytes it overwrites (`Stale`
//! when they moved; the one exception is this file's own fixture cleanups); the swap reads its slot back under that
//! lock before it frees the old chain. AARCH64 (R15, R16): on the EL0 FAT volume the `FatBackend` mutators take NAMESPACE
//! after the volume lock ([`ns_hold`]) over their directory writes only (locate to write; a write's publish), never
//! across `mount_source` or a chain free; the EL0 syscalls hold NAMESPACE only; every delete on either side compares
//! the chain it located (`mark_dir_deleted_if`), so a slot freed and reused between a locate and a write is refused.

use super::{with_dir_lock_src, BlockSource, FatError, FatFs, FatKind, SECTOR_SIZE};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use fatswap_core::{BarrierKind, ChainVolume, EntryFacts, EntryVolume, Fault, Lookup, Publish, PublishNew, Stage};

// ───────────────────────────── the directory slot ─────────────────────────────

/// Where the file's 8.3 entry lives, and the short-name bytes it had when the caller located it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SlotAt {
    pub lba: u64,
    pub off: usize,
    pub name: [u8; 11],
}

/// The first cluster a 32-byte slot names (bytes 20-21 high, 26-27 low).
pub(crate) fn slot_first(buf: &[u8], off: usize) -> u32 {
    let hi = u16::from_le_bytes([buf[off + 20], buf[off + 21]]) as u32;
    let lo = u16::from_le_bytes([buf[off + 26], buf[off + 27]]) as u32;
    (hi << 16) | lo
}

fn slot_size(buf: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([buf[off + 28], buf[off + 29], buf[off + 30], buf[off + 31]])
}

/// A live regular file: not free (0x00), not deleted (0xE5), not an LFN run slot, a directory or a label.
fn slot_live_file(buf: &[u8], off: usize) -> bool {
    let b0 = buf[off];
    let attr = buf[off + 11];
    b0 != 0x00 && b0 != 0xE5 && attr != 0x0F && attr & 0x18 == 0
}

/// R14: a live directory entry (a file OR a directory; not free, not a long-name component, not a label) carrying the
/// 11-byte `name` and, when given, naming `first`: the check every fs/fat.rs directory write that overwrites a located
/// entry makes under DIR (rmdir and directory rename write directory entries, so directories are admitted here).
pub(super) fn slot_entry_is(buf: &[u8], off: usize, name: Option<&[u8; 11]>, first: Option<u32>) -> bool {
    let b0 = buf[off];
    let attr = buf[off + 11];
    b0 != 0x00 && b0 != 0xE5 && attr != 0x0F && attr & 0x08 == 0 && name.map_or(true, |n| buf[off..off + 11] == n[..]) && first.map_or(true, |f| slot_first(buf, off) == f)
}

/// THE one compare every conditional slot write in this file asks: the slot is a live file naming
/// `first` (and `size`, and the 8.3 `name`, when given).
pub(crate) fn slot_matches(buf: &[u8], off: usize, name: Option<&[u8; 11]>, first: u32, size: Option<u32>) -> bool {
    slot_live_file(buf, off)
        && slot_first(buf, off) == first
        && size.map_or(true, |s| slot_size(buf, off) == s)
        && name.map_or(true, |n| buf[off..off + 11] == n[..])
}

/// Write first cluster + size + the last-write stamp into the slot (the bytes `write_dir_entry_fields_mtime` writes).
fn slot_put(buf: &mut [u8], off: usize, first: u32, size: u32) {
    buf[off + 20..off + 22].copy_from_slice(&((first >> 16) as u16).to_le_bytes());
    buf[off + 26..off + 28].copy_from_slice(&((first & 0xFFFF) as u16).to_le_bytes());
    buf[off + 28..off + 32].copy_from_slice(&size.to_le_bytes());
    let (mt, md) = crate::clock::fat_stamp();
    if (mt, md) != (0, 0) {
        buf[off + 22..off + 24].copy_from_slice(&mt.to_le_bytes());
        buf[off + 24..off + 26].copy_from_slice(&md.to_le_bytes());
    }
}

/// The 8.3 name bytes and first cluster of the slot at `(lba, off)`; `None` when it is not a live file.
pub(crate) fn slot_read(fs: &FatFs, lba: u64, off: usize) -> Result<Option<([u8; 11], u32)>, FatError> {
    if off + 32 > SECTOR_SIZE {
        return Err(FatError::Io);
    }
    let mut buf = [0u8; SECTOR_SIZE];
    fs.rd_sector(lba, &mut buf)?;
    if !slot_live_file(&buf, off) {
        return Ok(None);
    }
    let mut n = [0u8; 11];
    n.copy_from_slice(&buf[off..off + 11]);
    Ok(Some((n, slot_first(&buf, off))))
}

// ───────────────────────────── the FAT volume mutation lock (one per volume) ─────────────────────────────
//
// A per-VOLUME try-lock (FATREPLACE R4/R12, the seat's ruling): `FatBackend::replace` holds its volume's slot from
// its locate to the old chain's free; every other `FatBackend` mutator holds it for its body; `MountTable::put_file`
// / `put_file_atomic` / `write_all_at` hold it across their steps when their path is on FAT (`VfsBackend::fat_source`),
// so a composite answers busy only before its first step. A composite holds only ITS volume's slot (its temp and its
// target are one volume, and `MountTable::rename` refuses a cross-volume move), so no slot order is needed. Slot =
// the DEVICE (`slot_of`, R14: `source_unit`, so two names for one card share a slot), an overflow folded onto slot 9. Re-entrant by owner: the owner is the
// current task id, or `cpu | 1<<63` outside a task, READ WITH INTERRUPTS MASKED (no steal between the CPU read and the
// id load). Release decrements the depth and, at 0, clears the owner BEFORE the flag. A waiter with interrupts on retries
// (`hlt`) for 4 x `hw_wait_budget()`; a masked waiter inside an x86 `ParkScope` sleeps a tick per step until the scope's
// deadline; every other masked waiter (all of aarch64's syscalls) gets `MASKED_TRY` (about 2 ms) and no more (READSIDE10).
// Then: busy, nothing written, the holder said once. Its holder may sleep (a parked path syscall does), which is why no
// masked waiter may spin for it. Never taken from IRQ context. A masked aarch64 path write holds it for its own span, as it
// holds the device: no other lock is waited for under it. A task that
// dies holding a slot has it released by `lockowner::release_dead` (x86; aarch64 still leaks it, stated). Order:
// SAVE_LOCK -> FAT volume slot -> NAMESPACE -> DIR -> PEND_LOCK -> FAT_MUTATION -> block loan, slot -> UnaFS MOUNT; no MOUNT or NAMESPACE holder may
// call a `MountTable` composite or a `FatBackend` mutator. The x86 FAT-table lock itself (`fs/fat.rs` `with_fat_lock`)
// is REAL since R12 (preempt-off + `FAT_MUTATION`), so every cluster claim on x86 is exclusive across CPUs, the direct
// `FatFs` writers' included, and the directory lock is REAL on x86 since R14 (DIR before FAT_MUTATION; owner-keyed,
// re-entrant); this slot is the coarser exclusion that keeps mount-table writers off a file mid-swap.

const SLOTS: usize = 10;
static VOL_LOCK: [AtomicBool; SLOTS] = [const { AtomicBool::new(false) }; SLOTS];
static VOL_OWNER: [AtomicU64; SLOTS] = [const { AtomicU64::new(0) }; SLOTS];
static VOL_DEPTH: [AtomicU32; SLOTS] = [const { AtomicU32::new(0) }; SLOTS];

/// R14 (D2): the slot is keyed by DEVICE, not by the source's name: `Default` and `Usb` are two names for one card on
/// x86 and tegra (`fat::source_unit`), so a USB registry unit `u` is slot `1 + u % 8` whatever name reached it;
/// `Default` that is no USB unit (the Pi's microSD, nothing) is slot 0; the card, SATA and NVMe share the last.
/// A hotplug that moves `source_unit(Default)` between two lockers only serializes less in that window (the DIR
/// and FAT locks are global); a nested `vol_lock` that lands on another slot then answers busy (bounded, 8 s).
pub(crate) fn slot_of(source: BlockSource) -> usize {
    match super::source_unit(source) {
        Some(u) => 1 + (u as usize % 8),
        None if source == BlockSource::Default => 0,
        None => SLOTS - 1,
    }
}

/// Witness builds: the last owner seen WAITING on each slot (`me()`), for `contended`'s proof that the other task
/// was blocked on this lock and not merely slow.
#[cfg(feature = "witness")]
pub(crate) static VOL_WAITER: [AtomicU64; SLOTS] = [const { AtomicU64::new(0) }; SLOTS];

pub(super) fn me() -> u64 { // FATREPLACE R14: also the directory lock's owner (fs/fat.rs `dir_lock_body`)
    crate::arch::without_interrupts(|| {
        let cpu = crate::arch::percpu::this_cpu().cpu_index as usize;
        crate::arch::sched::current_task_id(cpu).unwrap_or((cpu as u64) | (1 << 63))
    })
}

/// One level of a held FAT volume slot; released on drop.
pub(crate) struct VolGuard(usize);

impl Drop for VolGuard {
    fn drop(&mut self) {
        let i = self.0;
        if VOL_DEPTH[i].fetch_sub(1, Ordering::SeqCst) == 1 {
            VOL_OWNER[i].store(0, Ordering::SeqCst);
            VOL_LOCK[i].store(false, Ordering::SeqCst);
            // R18 closing: the volume-released event. A waiter that parked on the release (the aarch64 reaper) is woken.
            if VOL_RELEASE_WANTED[i].swap(false, Ordering::SeqCst) {
                #[cfg(all(target_arch = "aarch64", feature = "aarch64_el0"))]
                crate::arch::syscall::reaper_kick();
            }
        }
    }
}

/// R18 closing: set by a waiter that will park until `i`'s slot is released (see `vol_release_wanted`).
static VOL_RELEASE_WANTED: [AtomicBool; SLOTS] = [const { AtomicBool::new(false) }; SLOTS];

/// R18 closing: ask for the volume-released event on `source`'s slot. The caller must re-try the lock AFTER this
/// call (a release between its failed try and this call would otherwise be missed), then park.
#[allow(dead_code)]
pub(crate) fn vol_release_wanted(source: BlockSource) {
    VOL_RELEASE_WANTED[slot_of(source)].store(true, Ordering::SeqCst);
}

/// Take `source`'s FAT volume slot for `by`; `None` = held by another owner past the budget (the caller answers busy,
/// nothing written).
/// R18: the volume lock with NO wait — one compare-and-swap (re-entrant by owner like [`vol_lock`]); `None` when
/// another holder has it. The orphan reapers (`fs::openobj`, both arches; aarch64 `syscall.rs`) ask again at the next quiet point.
#[allow(dead_code)]
pub(crate) fn vol_try_lock(source: BlockSource) -> Option<VolGuard> {
    let i = slot_of(source);
    let id = me();
    if VOL_LOCK[i].load(Ordering::SeqCst) && VOL_OWNER[i].load(Ordering::SeqCst) == id {
        VOL_DEPTH[i].fetch_add(1, Ordering::SeqCst);
        return Some(VolGuard(i));
    }
    if VOL_LOCK[i].compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst).is_ok() {
        VOL_OWNER[i].store(id, Ordering::SeqCst);
        VOL_DEPTH[i].store(1, Ordering::SeqCst);
        return Some(VolGuard(i));
    }
    None
}

pub(crate) fn vol_lock(by: &'static str, source: BlockSource) -> Option<VolGuard> {
    let i = slot_of(source);
    let id = me();
    if VOL_LOCK[i].load(Ordering::SeqCst) && VOL_OWNER[i].load(Ordering::SeqCst) == id {
        VOL_DEPTH[i].fetch_add(1, Ordering::SeqCst);
        return Some(VolGuard(i));
    }
    let start = crate::arch::now_cycles();
    let budget = crate::arch::hw_wait_budget().saturating_mul(4);
    let masked_try = crate::arch::hw_wait_budget() / 1000; // MASKED_TRY: the budget is about 2 s on both arches, so about 2 ms
    loop {
        if VOL_LOCK[i].compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst).is_ok() {
            VOL_OWNER[i].store(id, Ordering::SeqCst);
            VOL_DEPTH[i].store(1, Ordering::SeqCst);
            return Some(VolGuard(i));
        }
        #[cfg(feature = "witness")]
        VOL_WAITER[i].store(id, Ordering::SeqCst);
        // BLKBUSY (SR10274): a masked waiter that is an eligible parker (an x86 ring-3 path syscall's scope) sleeps a tick per
        // step until its scope's deadline, then answers busy; any other masked waiter has `masked_try` (READSIDE10: the holder may
        // be a sleeper of this very CPU, so spinning here only keeps it from waking); a waiter with interrupts on keeps the 4 x budget.
        let masked = crate::arch::irqs_masked();
        if masked {
            match crate::drivers::block::busy_park(crate::drivers::block::PARK_SITE_VOL) {
                crate::drivers::block::ParkStep::Slept => continue,
                crate::drivers::block::ParkStep::Stop => return None,
                crate::drivers::block::ParkStep::NotMine => {}
            }
        }
        if crate::arch::now_cycles().wrapping_sub(start) >= if masked { masked_try } else { budget } {
            static SAID: AtomicBool = AtomicBool::new(false);
            if !SAID.swap(true, Ordering::Relaxed) {
                serial_println!("[fatreplace] FAT volume lock busy by={} slot={} holder={:#x} (bounded wait over; nothing written)", by, i, VOL_OWNER[i].load(Ordering::SeqCst));
            }
            crate::drivers::block::park_note_inelig(crate::drivers::block::PARK_SITE_VOL);
            return None;
        }
        if masked {
            core::hint::spin_loop();
        } else {
            crate::hlt();
        }
    }
}

/// `lockowner::release_dead`: every FAT volume slot the dead task `tid` holds goes back, said once per slot.
pub(crate) fn release_dead(tid: u64) {
    let mut mask = 0u32;
    release_dead_inner(tid, &mut mask);
    for i in 0..SLOTS {
        if mask & (1 << i) != 0 {
            serial_println!("[fatreplace] FAT volume lock released on death slot={} tid={}", i, tid);
        }
    }
}

/// BLKBUSY (SR10274): [`release_dead`] without its print, for x86 `reap_killed` (the scheduler stack, IF=0: atomics only).
/// The number of slots given back. Ids are monotonic (`NEXT_TID`), so a live task's slot never matches.
#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
pub(crate) fn release_dead_quiet(tid: u64) -> u32 {
    let mut mask = 0u32;
    release_dead_inner(tid, &mut mask);
    mask.count_ones()
}

#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
fn release_dead_inner(tid: u64, mask: &mut u32) {
    if tid == 0 {
        return;
    }
    for i in 0..SLOTS {
        if VOL_LOCK[i].load(Ordering::SeqCst) && VOL_OWNER[i].load(Ordering::SeqCst) == tid {
            VOL_DEPTH[i].store(0, Ordering::SeqCst);
            VOL_OWNER[i].store(0, Ordering::SeqCst);
            VOL_LOCK[i].store(false, Ordering::SeqCst);
            *mask |= 1 << i;
        }
    }
}

/// The 32-byte slot's attribute byte at `(lba, off)` (`None` when it is not a live file).
pub(crate) fn slot_attr(fs: &FatFs, lba: u64, off: usize) -> Option<u8> {
    let mut buf = [0u8; SECTOR_SIZE];
    fs.rd_sector(lba, &mut buf).ok()?;
    if slot_live_file(&buf, off) { Some(buf[off + 11]) } else { None }
}

// ───────────────────────────── the reader fence ─────────────────────────────

/// Moved by 2 at every publish attempt of a swap: a reader that saw it move re-reads.
static FAT_SWAP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Run a resolve-then-read so that it is wholly before or wholly after any swap's publish: re-run while
/// the counter moved under it (whatever the read answered, Ok or Err), at most 8 tries, then
/// `Backend("busy")`. Readers never wait for a writer and never block one.
pub(crate) fn seq_read<T>(mut f: impl FnMut() -> Result<T, crate::fs::vfs::VfsError>) -> Result<T, crate::fs::vfs::VfsError> {
    for _ in 0..8 {
        let g1 = FAT_SWAP_SEQ.load(Ordering::SeqCst);
        let r = f();
        if FAT_SWAP_SEQ.load(Ordering::SeqCst) == g1 {
            return r;
        }
    }
    Err(crate::fs::vfs::VfsError::Backend("busy"))
}

// ───────────────────────────── write_grow's publish ─────────────────────────────

/// `write_grow`'s step-4 publish, conditional: the slot must still name `expect` (the chain the writer
/// remembered), else `FatError::Stale` and nothing is published; a stale grow that had allocated the
/// file's FIRST chain (`expect == 0`) frees it (nothing names it). On the internal SD card with `sdw`
/// the publish is deferred (PEND) exactly as before, with the compare made at the defer and again when
/// the deferred slot is written.
pub(crate) fn publish_dirent_if(fs: &FatFs, expect: u32, lba: u64, off: usize, first: u32, size: u32) -> Result<(), FatError> {
    let r = {
        let _ns = if fs.ns_pub { ns_hold(fs.source) } else { None }; // R16: NAMESPACE (aarch64 EL0 volume) over the compared publish only, taken before DIR, never across the free below
        publish_if_inner(fs, expect, lba, off, first, size)
    };
    if r == Err(FatError::Stale) && expect == 0 && first != 0 {
        let _ = fs.free_chain(first);
    }
    r
}

fn publish_if_inner(fs: &FatFs, expect: u32, lba: u64, off: usize, first: u32, size: u32) -> Result<(), FatError> {
    if off + 32 > SECTOR_SIZE {
        return Err(FatError::Io);
    }
    #[cfg(all(target_arch = "x86_64", feature = "sdhcblk", feature = "sdw"))]
    if fs.source == BlockSource::Sdhc {
        return pend_defer_if(fs, expect, lba, off, first, size);
    }
    let ok = with_dir_lock_src(fs.source, "write_grow_publish_if", || {
        let mut buf = [0u8; SECTOR_SIZE];
        fs.rd_sector(lba, &mut buf)?;
        if buf[off] == 0xE5 && expect != 0 && slot_first(&buf, off) == expect {
            return Ok(true); // the writer's own file was unlinked while it held it: its chain grows, nothing is published (POSIX)
        }
        if !slot_matches(&buf, off, None, expect, None) {
            return Ok(false);
        }
        slot_put(&mut buf, off, first, size);
        fs.wr_sector(lba, &buf)?;
        Ok(true)
    })?;
    if !ok {
        stale_note(lba);
        return Err(FatError::Stale);
    }
    super::DIRENT_WRITES.fetch_add(1, Ordering::Relaxed);
    Ok(())
}

/// One line per boot: a writer's publish was refused because the slot no longer names its chain.
pub(crate) fn stale_note(lba: u64) {
    static SAID: AtomicBool = AtomicBool::new(false);
    if !SAID.swap(true, Ordering::Relaxed) {
        serial_println!("[fatreplace] stale publish refused lba={} (the entry names another chain: a replace landed; nothing published)", lba);
    }
}

// ───────────────────────────── the ChainVolume ─────────────────────────────

/// The aarch64 NAMESPACE hold, when the volume is the EL0 FAT (`BlockSource::Default`).
#[cfg(all(target_arch = "aarch64", feature = "aarch64_el0"))]
pub(crate) type NsHold = Option<crate::arch::syscall::FatSwapNs>;
#[cfg(not(all(target_arch = "aarch64", feature = "aarch64_el0")))]
pub(crate) type NsHold = Option<()>;
/// R17b: a reserved place on the aarch64 reaper's queue for one deferred chain (see `admit_old`).
#[cfg(all(target_arch = "aarch64", feature = "aarch64_el0"))]
pub(crate) type AdmHold = Option<crate::arch::syscall::FatSwapAdmit>;
#[cfg(not(all(target_arch = "aarch64", feature = "aarch64_el0")))]
pub(crate) type AdmHold = Option<()>;

/// R15 (review item 1), narrowed in R16: a `FatBackend` mutator's NAMESPACE hold on the aarch64 EL0 FAT volume, taken
/// AFTER the volume lock and after `mount_source` (THE ORDER: volume slot, then NAMESPACE, then DIR / FAT), held only
/// from a locate to its directory write and dropped before any chain free (NAMESPACE's own span rule, aarch64
/// syscall.rs `NAMESPACE`). The EL0 syscalls on that volume (`sys_open`,
/// `sys_unlink`, the bus verbs) hold NAMESPACE only and never take the volume lock or call a `MountTable` composite
/// while holding it, so the order has no inversion; with both sides behind NAMESPACE, a slot an EL0 path located under
/// its hold cannot be freed and reused by a mount-table mutator before that path writes it. `None` elsewhere.
#[allow(unused_variables)]
pub(crate) fn ns_hold(source: BlockSource) -> NsHold {
    #[cfg(all(target_arch = "aarch64", feature = "aarch64_el0"))]
    if acl_on(source) {
        return Some(crate::arch::syscall::fat_swap_ns());
    }
    None
}

/// `fatswap_core`'s device, over one mounted FAT volume.
pub(crate) struct FatSwapVol<'a> {
    fs: &'a FatFs,
    at: Option<SlotAt>,
    old: Option<EntryFacts>,
    published: bool,
    new_first: u32,
    new_chain: Vec<u32>,
    /// Clusters this impl knows it could not return (a claim `Io`, a failed unwind): reported beside the core's own.
    leaked: bool,
    /// The old chain went to a descriptor's last close instead of being freed here.
    deferred: bool,
    ns: NsHold,
    adm: AdmHold, // R17b: the room reserved at the publish for a defer of the old chain to an EL0 opener
    /// R14: why the old chain was NOT freed after the publish (`publish-lost` = the read-back under DIR found the
    /// slot naming the old chain again; `readback-failed` = that read failed).
    lost: Option<&'static str>,
    /// `block::losses` before this swap wrote anything (FLUSHDOUBT SR10861).
    since: u32,
}

impl<'a> FatSwapVol<'a> {
    pub(crate) fn new(fs: &'a FatFs) -> Self {
        FatSwapVol { fs, at: None, old: None, published: false, new_first: 0, new_chain: Vec::new(), leaked: false, deferred: false, ns: None, adm: None, lost: None, since: crate::drivers::block::losses(super::handle_of(fs.source)) }
    }

    /// `(leaked, deferred)`; consumes the volume, which releases the NAMESPACE hold if one is still held.
    pub(crate) fn finish(self) -> (bool, bool) {
        (self.leaked, self.deferred)
    }

    /// R14: why the old chain was kept after a publish (`None` = it was not), and the facts the publish compared.
    /// R15 (review item 5): a swap from an EMPTY file has no free, so the core runs no read-back; it runs here,
    /// before the volume (and its aarch64 NAMESPACE hold) is dropped: the slot naming 0 again = `publish-lost`.
    pub(crate) fn lost(&mut self) -> (Option<&'static str>, Option<EntryFacts>) {
        if self.lost.is_none() && self.published && self.new_first != 0 && self.old.is_some_and(|o| o.first == 0) {
            if let Some(at) = self.at {
                if let Err(why) = self.readback(at, 0) {
                    self.lost = Some(why);
                }
            }
        }
        (self.lost, self.old)
    }

    /// R14: the read-back before the old chain's free, under the directory lock. `Ok(())` = the slot no longer names
    /// `old_first` (the publish stands, or a later write moved it on): free. `Err(why)` = do not free.
    fn readback(&self, at: SlotAt, old_first: u32) -> Result<(), &'static str> {
        let fs = self.fs;
        let r = super::with_dir_lock(|| {
            let mut buf = [0u8; SECTOR_SIZE];
            fs.rd_sector(at.lba, &mut buf).map(|_| slot_first(&buf, at.off))
        });
        match r {
            Ok(f) if f == old_first => Err("publish-lost"),
            Ok(_) => Ok(()),
            Err(_) => Err("readback-failed"),
        }
    }

    fn ns_enter(&mut self) {
        #[cfg(all(target_arch = "aarch64", feature = "aarch64_el0"))]
        if self.fs.source == BlockSource::Default && self.ns.is_none() {
            self.ns = Some(crate::arch::syscall::fat_swap_ns());
        }
    }

    /// Free a chain THIS impl claimed, by its cluster list (never a walk over a possibly half-linked chain).
    fn free_list(&mut self, list: &[u32]) -> bool {
        let mut ok = true;
        for &c in list {
            if self.fs.set_fat_entry(c, 0).is_err() {
                ok = false;
            }
        }
        if !ok {
            self.leaked = true;
        }
        ok
    }
}

fn dev(e: FatError) -> Fault<FatError> {
    Fault::Device(e)
}

impl ChainVolume for FatSwapVol<'_> {
    type Entry = SlotAt;
    type Error = FatError;

    fn cluster_bytes(&self) -> u32 {
        self.fs.cluster_size()
    }

    fn barrier_kind(&self) -> BarrierKind {
        barrier_kind_of(self.fs.source)
    }

    fn read_entry(&mut self, at: SlotAt) -> Result<EntryFacts, Fault<FatError>> {
        if at.off + 32 > SECTOR_SIZE {
            return Err(dev(FatError::Io));
        }
        let mut buf = [0u8; SECTOR_SIZE];
        self.fs.rd_sector(at.lba, &mut buf).map_err(|e| if e == FatError::Busy { Fault::Busy } else { dev(e) })?;
        let facts = EntryFacts {
            first: slot_first(&buf, at.off),
            size: slot_size(&buf, at.off),
            is_file: slot_live_file(&buf, at.off) && buf[at.off..at.off + 11] == at.name[..],
        };
        self.at = Some(at);
        self.old = Some(facts);
        Ok(facts)
    }

    fn claim_chain(&mut self, clusters: u32) -> Result<u32, Fault<FatError>> {
        let want = clusters as usize;
        let mut runs: Vec<Vec<u32>> = Vec::new();
        let mut got = 0usize;
        while got < want {
            match self.fs.claim_run(want - got, None, false) {
                Ok(r) => {
                    got += r.len();
                    runs.push(r);
                }
                Err(e) => {
                    let all: Vec<u32> = runs.concat();
                    let clean = self.free_list(&all);
                    return Err(match e {
                        FatError::Busy if clean => Fault::Busy,
                        FatError::NoSpace if clean => Fault::NoSpace,
                        other => {
                            if other == FatError::Io {
                                self.leaked = true; // a FAT copy may hold a run claim_run never returned
                            }
                            dev(other)
                        }
                    });
                }
            }
        }
        for i in 0..runs.len().saturating_sub(1) {
            let tail = *runs[i].last().unwrap_or(&0);
            let head = runs[i + 1][0];
            if let Err(e) = self.fs.set_fat_entry(tail, head) {
                let all: Vec<u32> = runs.concat();
                self.free_list(&all);
                return Err(dev(e));
            }
        }
        self.new_chain = runs.concat();
        self.new_first = self.new_chain[0];
        Ok(self.new_first)
    }

    fn write_span(&mut self, first: u32, offset: u32, data: &[u8]) -> Result<(), Fault<FatError>> {
        let w = if first == self.new_first && !self.new_chain.is_empty() {
            self.fs.write_span(&self.new_chain, offset as usize, data)
        } else {
            let cs = self.fs.cluster_size() as usize;
            let chain = self.fs.collect_chain(first, (offset as usize + data.len()).div_ceil(cs)).map_err(dev)?;
            self.fs.write_span(&chain, offset as usize, data)
        }
        .map_err(dev)?;
        if w != data.len() {
            return Err(dev(FatError::BadChain));
        }
        Ok(())
    }

    fn read_span(&mut self, first: u32, offset: u32, out: &mut [u8]) -> Result<(), Fault<FatError>> {
        let mut v = Vec::new();
        let n = if first == self.new_first && !self.new_chain.is_empty() {
            self.fs.read_span(&self.new_chain, offset as usize, out.len(), &mut v)
        } else {
            let cs = self.fs.cluster_size() as usize;
            let chain = self.fs.collect_chain(first, (offset as usize + out.len()).div_ceil(cs)).map_err(dev)?;
            self.fs.read_span(&chain, offset as usize, out.len(), &mut v)
        }
        .map_err(dev)?;
        if n != out.len() || v.len() != out.len() {
            return Err(dev(FatError::BadChain));
        }
        out.copy_from_slice(&v);
        Ok(())
    }

    fn barrier(&mut self) -> Result<(), Fault<FatError>> {
        barrier_of(self.fs.source, self.since, self.published)
    }

    fn publish_if(&mut self, at: SlotAt, old: EntryFacts, first: u32, size: u32) -> Result<Publish, Fault<FatError>> {
        self.ns_enter();
        // R17b: an EL0 opener of this slot would get the old chain deferred to it; with no room on the reaper's queue
        // the replace answers Busy here, before its publish writes anything.
        match admit_old(&self.ns, at.lba, at.off) {
            Ok(a) => self.adm = a,
            Err(()) => return Err(Fault::Busy),
        }
        wrhook::pre_publish(); // R14 witness: dirrace's trigger, before DIR, on both paths
        #[cfg(all(target_arch = "x86_64", feature = "sdhcblk", feature = "sdw"))]
        if self.fs.source == BlockSource::Sdhc {
            return self.publish_if_pend(at, old, first, size);
        }
        let src = self.fs.source;
        let fs = self.fs;
        let r = with_dir_lock_src(src, "fat_replace_publish", || -> Result<Result<(), EntryFacts>, FatError> {
            let mut buf = [0u8; SECTOR_SIZE];
            fs.rd_sector(at.lba, &mut buf)?;
            if !slot_matches(&buf, at.off, Some(&at.name), old.first, Some(old.size)) {
                return Ok(Err(EntryFacts {
                    first: slot_first(&buf, at.off),
                    size: slot_size(&buf, at.off),
                    is_file: slot_live_file(&buf, at.off),
                }));
            }
            slot_put(&mut buf, at.off, first, size);
            wrhook::publish_mark();
            let w = fs.wr_sector(at.lba, &buf);
            FAT_SWAP_SEQ.fetch_add(2, Ordering::SeqCst);
            w?;
            Ok(Ok(()))
        });
        match r {
            Ok(Ok(())) => {
                self.published = true;
                Ok(Publish::Done)
            }
            Ok(Err(seen)) => Ok(Publish::Changed(seen)),
            Err(FatError::Busy) => Err(Fault::Busy),
            Err(e) => Err(dev(e)),
        }
    }

    fn free_chain(&mut self, first: u32) -> Result<(), Fault<FatError>> {
        let is_old = self.published && first != 0 && self.old.map(|o| o.first) == Some(first);
        if is_old {
            let at = self.at.unwrap_or(SlotAt { lba: 0, off: 0, name: [0; 11] });
            if let Err(why) = self.readback(at, first) {
                self.ns = None;
                self.lost = Some(why); // R14: never free a chain the slot may still name
                self.leaked = true;
                serial_println!("[fatreplace] old chain kept: {} lba={} off={} first={}", why, at.lba, at.off, first);
                return Err(dev(FatError::Stale));
            }
            let held = defer_old(&self.ns, &mut self.adm, self.fs.source, at.lba, at.off, first, false); // R18: the name stays (a replace)
            self.ns = None; // the NAMESPACE hold ends here, before any free I/O
            if held {
                self.deferred = true;
                return Ok(());
            }
            return self.fs.free_chain(first).map(|_| ()).map_err(|e| {
                self.leaked = true;
                dev(e)
            });
        }
        self.ns = None;
        if first == self.new_first && !self.new_chain.is_empty() {
            let list = core::mem::take(&mut self.new_chain);
            return if self.free_list(&list) { Ok(()) } else { Err(dev(FatError::Io)) };
        }
        self.fs.free_chain(first).map(|_| ()).map_err(|e| {
            self.leaked = true;
            dev(e)
        })
    }
}

/// What the FAT source can promise about a barrier: `block::barrier`'s word for the disk under it, without asking the disk.
pub(crate) fn barrier_kind_of(source: BlockSource) -> BarrierKind {
    match source {
        #[cfg(all(target_arch = "x86_64", feature = "ahciroot"))]
        BlockSource::Ahci(_) => BarrierKind::Durable,
        #[cfg(all(target_arch = "x86_64", feature = "nvme"))]
        BlockSource::Nvme => BarrierKind::Durable,
        #[cfg(all(target_arch = "x86_64", feature = "sdhcblk"))]
        BlockSource::Sdhc => BarrierKind::Durable,
        _ => BarrierKind::IssueOrderOnly,
    }
}

/// `landed`: the new entry is written, so a busy disk is asked again (`block::landed`) and is never the reason that the old
/// clusters are left unfreed (FATBARRIERBUSY SR10863); before that it is the caller's to say "busy".
/// `since`: `block::losses` before the first write this barrier is for (FLUSHDOUBT SR10861).
fn barrier_of(source: BlockSource, since: u32, landed: bool) -> Result<(), Fault<FatError>> {
    let disk = super::handle_of(source);
    let ask = || crate::drivers::block::barrier(disk).map(|_| ());
    #[cfg(target_arch = "x86_64")]
    let r = if landed { crate::drivers::block::landed(ask) } else { ask() };
    #[cfg(not(target_arch = "x86_64"))]
    let r = {
        let _ = landed;
        ask()
    };
    match r {
        Ok(()) if crate::drivers::block::losses(disk) != since => Err(dev(FatError::Io)),
        Ok(()) => Ok(()),
        Err(crate::drivers::block::BlockError::Busy) => Err(Fault::Busy),
        Err(_) => Err(dev(FatError::Io)),
    }
}

/// `tests disksick` (FATBARRIERBUSY SR10863), the disk held by another program meanwhile: before the entry is written a busy disk
/// is "busy", after it the barrier waits its turn.
#[cfg(all(target_arch = "x86_64", feature = "witness"))]
pub fn barrier_leg(source: BlockSource, landed: bool) -> bool {
    let r = barrier_of(source, crate::drivers::block::losses(super::handle_of(source)), landed);
    if landed { r.is_ok() } else { matches!(r, Err(Fault::Busy)) }
}

/// Does an open descriptor still hold the old chain? aarch64 EL0 (the `Default` volume): the existing
/// open-file table, under the NAMESPACE hold the swap took at its publish — a live row for this slot is
/// marked pending with the old head and its last close frees it. Witness builds: also the fixture's hold.
#[allow(unused_variables)]
/// R18: `gone` = the caller just retired the NAME (an unlink / truncate(0)), not only the chain (a replace): every live
/// row of the slot is then marked name-gone, so a later `sys_unlink` through one of its descriptors answers ENOENT.
pub(crate) fn defer_old(ns: &NsHold, adm: &mut AdmHold, source: BlockSource, lba: u64, off: usize, first: u32, gone: bool) -> bool {
    if wrhook::hold_take(lba, off, first) {
        return true;
    }
    #[cfg(all(target_arch = "aarch64", feature = "aarch64_el0"))]
    if let Some(h) = ns.as_ref() {
        return crate::arch::syscall::fat_swap_defer_old(h, adm.take(), lba, off as u32, first, gone);
    }
    false
}

/// R17b: the reaper queue's room for a defer, reserved under the same NAMESPACE hold BEFORE the mutation (aarch64 EL0
/// volume). `Ok(None)`: no live EL0 opener, nothing to reserve. `Err(())`: an opener holds the slot and the queue is
/// full: the caller refuses Busy before writing. Elsewhere always `Ok(None)`.
#[allow(unused_variables)]
pub(crate) fn admit_old(ns: &NsHold, lba: u64, off: usize) -> Result<AdmHold, ()> {
    #[cfg(all(target_arch = "aarch64", feature = "aarch64_el0"))]
    if let Some(h) = ns.as_ref() {
        return crate::arch::syscall::fat_swap_admit(h, lba, off as u32);
    }
    Ok(None)
}

// ───────────────────────────── the write-fault hook (witness builds) ─────────────────────────────

/// FATREPLACE's fault injection at the two device-write funnels (`write_sector` / `write_sectors`), for
/// `tests replace` only. `take` is called before the device call and answers `0x80 | decision` for a
/// counted write on the armed source (0 = not counted): 1 refuse (nothing written), 2 write then report
/// an error, 4 answer Busy (nothing written). `after` runs the fixture's callback for the counted index
/// once the device call returned. Not compiled without `witness`.
#[cfg(feature = "witness")]
pub(crate) mod wrhook {
    use super::BlockSource;
    use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, AtomicUsize, Ordering};

    pub const NONE: u8 = 0;
    pub const ERR: u8 = 1;
    pub const ERR_AFTER: u8 = 2;
    pub const CUT: u8 = 3;
    pub const BUSY: u8 = 4;

    static ARMED: AtomicBool = AtomicBool::new(false);
    static IN_CB: AtomicBool = AtomicBool::new(false);
    static MODE: AtomicU8 = AtomicU8::new(0);
    static AT: AtomicU32 = AtomicU32::new(u32::MAX);
    static N: AtomicU32 = AtomicU32::new(0);
    static LAST: AtomicU32 = AtomicU32::new(0);
    static PUB_AT: AtomicU32 = AtomicU32::new(u32::MAX);
    static CB: AtomicUsize = AtomicUsize::new(0);
    static SRC: crate::sync::Mutex<Option<BlockSource>> = crate::sync::Mutex::new(None);
    static HOLD: AtomicBool = AtomicBool::new(false);
    static HOLD_LBA: AtomicU64 = AtomicU64::new(0);
    static HOLD_OFF: AtomicUsize = AtomicUsize::new(0);
    static HELD: AtomicU32 = AtomicU32::new(0);
    static PRE_CB: AtomicUsize = AtomicUsize::new(0);
    static LAST_LBA: AtomicU64 = AtomicU64::new(0);

    /// R14: a callback at `publish_if`'s entry (before DIR, both paths); `None` disarms. No write is counted for it.
    pub fn arm_pre(cb: Option<fn()>) {
        PRE_CB.store(cb.map_or(0, |f| f as usize), Ordering::SeqCst);
    }

    pub fn pre_publish() {
        let cb = PRE_CB.swap(0, Ordering::SeqCst); // one shot
        if cb != 0 {
            // SAFETY: `cb` was stored from a `fn()` in `arm_pre`.
            let f: fn() = unsafe { core::mem::transmute::<usize, fn()>(cb) };
            f();
        }
    }

    /// A one-shot callback at `race` (the pin-race legs): between a pin's resolve and its volume lock or its read.
    static RACE_CB: AtomicUsize = AtomicUsize::new(0);

    pub fn arm_race(cb: Option<fn()>) {
        RACE_CB.store(cb.map_or(0, |f| f as usize), Ordering::SeqCst);
    }

    pub fn race() {
        let cb = RACE_CB.swap(0, Ordering::SeqCst);
        if cb != 0 {
            // SAFETY: `cb` was stored from a `fn()` in `arm_race`.
            let f: fn() = unsafe { core::mem::transmute::<usize, fn()>(cb) };
            f();
        }
    }

    /// The lba of the last counted write (for a callback keyed to a sector, not an index).
    pub fn last_lba() -> u64 {
        LAST_LBA.load(Ordering::SeqCst)
    }

    pub fn arm(src: BlockSource, mode: u8, at: u32, cb: Option<fn(u32)>) {
        *SRC.lock() = Some(src);
        MODE.store(mode, Ordering::SeqCst);
        AT.store(at, Ordering::SeqCst);
        N.store(0, Ordering::SeqCst);
        PUB_AT.store(u32::MAX, Ordering::SeqCst);
        CB.store(cb.map_or(0, |f| f as usize), Ordering::SeqCst);
        ARMED.store(true, Ordering::SeqCst);
    }

    /// Disarm; the count of device writes seen while armed.
    pub fn disarm() -> u32 {
        ARMED.store(false, Ordering::SeqCst);
        CB.store(0, Ordering::SeqCst);
        N.load(Ordering::SeqCst)
    }

    /// The write index the last swap's publish was issued at (`u32::MAX` = none).
    pub fn publish_at() -> u32 {
        PUB_AT.load(Ordering::SeqCst)
    }

    pub fn take(source: BlockSource, lba: u64) -> u8 {
        if !ARMED.load(Ordering::SeqCst) || IN_CB.load(Ordering::SeqCst) {
            return 0;
        }
        if *SRC.lock() != Some(source) {
            return 0;
        }
        let i = N.fetch_add(1, Ordering::SeqCst);
        LAST.store(i, Ordering::SeqCst);
        LAST_LBA.store(lba, Ordering::SeqCst);
        let at = AT.load(Ordering::SeqCst);
        let d = match MODE.load(Ordering::SeqCst) {
            ERR if i == at => 1,
            ERR_AFTER if i == at => 2,
            CUT if i >= at => 1,
            BUSY if i == at => 4,
            _ => 0,
        };
        0x80 | d
    }

    pub fn after(fx: u8) {
        if fx & 0x80 == 0 || IN_CB.load(Ordering::SeqCst) {
            return;
        }
        let cb = CB.load(Ordering::SeqCst);
        if cb == 0 {
            return;
        }
        // SAFETY: `cb` was stored from a `fn(u32)` in `arm`.
        let f: fn(u32) = unsafe { core::mem::transmute::<usize, fn(u32)>(cb) };
        IN_CB.store(true, Ordering::SeqCst);
        f(LAST.load(Ordering::SeqCst));
        IN_CB.store(false, Ordering::SeqCst);
    }

    pub fn publish_mark() {
        if ARMED.load(Ordering::SeqCst) {
            PUB_AT.store(N.load(Ordering::SeqCst), Ordering::SeqCst);
        }
    }

    /// The fixture's stand-in for an open descriptor's hold on the slot `(lba, off)` (aarch64's open-file
    /// table on x86, which has no FAT descriptor that keeps a chain): the old chain is handed to the
    /// fixture's "last close" instead of being freed by the swap.
    pub fn hold(lba: u64, off: usize) {
        HOLD_LBA.store(lba, Ordering::SeqCst);
        HOLD_OFF.store(off, Ordering::SeqCst);
        HELD.store(0, Ordering::SeqCst);
        HOLD.store(true, Ordering::SeqCst);
    }

    /// Release the hold; the chain head it took (0 = none).
    pub fn unhold() -> u32 {
        HOLD.store(false, Ordering::SeqCst);
        HELD.swap(0, Ordering::SeqCst)
    }

    pub fn hold_take(lba: u64, off: usize, first: u32) -> bool {
        if HOLD.load(Ordering::SeqCst) && HOLD_LBA.load(Ordering::SeqCst) == lba && HOLD_OFF.load(Ordering::SeqCst) == off {
            HELD.store(first, Ordering::SeqCst);
            return true;
        }
        false
    }
}

/// Knob-off: no hook, no counter.
#[cfg(not(feature = "witness"))]
pub(crate) mod wrhook {
    use super::BlockSource;
    #[inline(always)]
    pub fn take(_source: BlockSource, _lba: u64) -> u8 {
        0
    }
    #[inline(always)]
    pub fn pre_publish() {}
    #[inline(always)]
    pub fn race() {}
    #[inline(always)]
    pub fn after(_fx: u8) {}
    #[inline(always)]
    pub fn publish_mark() {}
    #[inline(always)]
    pub fn hold_take(_lba: u64, _off: usize, _first: u32) -> bool {
        false
    }
}


// ───────────────────────────── a first save: `EntryVolume` for `fatswap_core::create` (8.3 names) ─────────────────────────────
//
// FATREPLACE Revision 10 (design §18-§20; core SR1307). Only an 8.3 name (`format_83`) is created here: a long
// name never reaches the core (`FatBackend::replace` answers Kept(Unsupported) first; `lookup_name` refuses it as a
// backstop). The slot rule (THE placement rule): walk the directory's slots, stop at the first 0x00 slot T
// (inclusive); a free slot S <= T whose predecessor is not a live long-name component is the short slot; else the
// first free S <= T after a live component whose successor is free gives spacer = S (written 0xE5) and short =
// S + 1; so no 0x00 terminator and no stale component run ever sits in front of the new entry. `stage_name` and
// `publish_staged` always re-run that choice over the directory as it is; lookup's `grow` is a projection only.

/// A slot of the directory walk: where, its first byte, its attribute.
#[derive(Clone, Copy)]
struct SlotInfo {
    lba: u64,
    off: usize,
    b0: u8,
    attr: u8,
}

/// The internal SD card with `sdw` defers directory writes (PEND); the create path does not carry the PEND
/// exclusion, so it refuses there (Kept(Unsupported), nothing written).
#[allow(unused_variables)]
pub(crate) fn create_refused(source: BlockSource) -> bool {
    #[cfg(all(target_arch = "x86_64", feature = "sdhcblk", feature = "sdw"))]
    if source == BlockSource::Sdhc {
        return true;
    }
    false
}

/// The run `stage_name` chose: the short slot and the spacer (0xE5) in front of it, if any.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Staged83 {
    short: (u64, usize),
    spacer: Option<(u64, usize)>,
}

impl FatSwapVol<'_> {
    fn dir_start(&self, dir: u32) -> Option<u32> {
        if dir != 0 {
            Some(dir)
        } else if self.fs.top != 0 {
            Some(self.fs.top)
        } else if self.fs.kind == FatKind::Fat32 {
            Some(self.fs.root_cluster)
        } else {
            None // the FAT16 fixed root
        }
    }

    fn dir_slots(&self, dir: u32) -> Result<Vec<SlotInfo>, FatError> {
        let mut out = Vec::new();
        self.fs.walk_dir_sectors(self.dir_start(dir), |lba, sec| {
            for i in 0..(SECTOR_SIZE / 32) {
                out.push(SlotInfo { lba, off: i * 32, b0: sec[i * 32], attr: sec[i * 32 + 11] });
            }
            false
        })?;
        Ok(out)
    }

    /// Present (with where and what) by THE platform predicate, `locate_in_dir`.
    fn present(&self, dir: u32, name: &str) -> Result<Option<(SlotAt, EntryFacts)>, FatError> {
        match self.fs.locate_in_dir(dir, name) {
            Ok((de, lba, off)) => {
                let mut n = [0u8; 11];
                if let Ok(Some((b, _))) = slot_read(self.fs, lba, off) {
                    n = b;
                }
                Ok(Some((SlotAt { lba, off, name: n }, EntryFacts { first: de.first_cluster(), size: de.size, is_file: !de.is_dir })))
            }
            Err(FatError::NotFound) => Ok(None),
            Err(e) => Err(e),
        }
    }
}

fn live_lfn(s: &SlotInfo) -> bool {
    s.b0 != 0x00 && s.b0 != 0xE5 && s.attr == 0x0F
}

fn free_slot(s: &SlotInfo) -> bool {
    s.b0 == 0x00 || s.b0 == 0xE5
}

/// THE slot rule (see the section head). `None` = no room in the directory as it is.
fn choose(slots: &[SlotInfo]) -> Option<Staged83> {
    if slots.is_empty() {
        return None;
    }
    let limit = slots.iter().position(|s| s.b0 == 0x00).unwrap_or(slots.len() - 1);
    for i in 0..=limit {
        if free_slot(&slots[i]) && (i == 0 || !live_lfn(&slots[i - 1])) {
            return Some(Staged83 { short: (slots[i].lba, slots[i].off), spacer: None });
        }
    }
    for i in 1..=limit {
        if free_slot(&slots[i]) && live_lfn(&slots[i - 1]) && i + 1 < slots.len() && free_slot(&slots[i + 1]) {
            return Some(Staged83 { short: (slots[i + 1].lba, slots[i + 1].off), spacer: Some((slots[i].lba, slots[i].off)) });
        }
    }
    None
}

fn devf(e: FatError) -> Fault<FatError> {
    if e == FatError::Busy { Fault::Busy } else { Fault::Device(e) }
}

/// Write one directory sector's slot `off` first byte to 0xE5 (the spacer), the sector read-modified-written once.
fn write_spacer(fs: &FatFs, lba: u64, off: usize) -> Result<(), FatError> {
    with_dir_lock_src(fs.source, "fat_create_spacer", || {
        let mut buf = [0u8; SECTOR_SIZE];
        fs.rd_sector(lba, &mut buf)?;
        if buf[off] != 0x00 && buf[off] != 0xE5 {
            return Err(FatError::Io); // no longer free: refuse (nothing written)
        }
        buf[off] = 0xE5;
        fs.wr_sector(lba, &buf)
    })
}

impl EntryVolume for FatSwapVol<'_> {
    type Dir = u32;
    type Staged = Staged83;

    fn lookup_name(&mut self, dir: u32, name: &str) -> Result<Lookup<SlotAt>, Fault<FatError>> {
        if let Some((at, facts)) = self.present(dir, name).map_err(devf)? {
            return Ok(Lookup::Present { at, facts });
        }
        if super::format_83(name).is_none() {
            return Err(Fault::Device(FatError::Unsupported)); // a long name is not created here (backstop)
        }
        let slots = self.dir_slots(dir).map_err(devf)?;
        if choose(&slots).is_some() {
            return Ok(Lookup::Absent { grow: 0 });
        }
        if self.dir_start(dir).is_none() {
            return Ok(Lookup::Full);
        }
        Ok(Lookup::Absent { grow: 1 }) // a projection: stage chooses over the linked directory ONCE and records it (R13); publish uses that record
    }

    fn link_dir(&mut self, dir: u32, first: u32) -> Result<(), Fault<FatError>> {
        let Some(start) = self.dir_start(dir) else { return Err(Fault::Device(FatError::Unsupported)) };
        let chain = self.fs.chain_clusters(start).map_err(Fault::Device)?;
        let Some(&tail) = chain.last() else { return Err(Fault::Device(FatError::BadChain)) };
        // Never Busy after a write: `set_fat_entry`'s retry can answer Busy with copy 0 already linked.
        self.fs.set_fat_entry(tail, first).map_err(Fault::Device)
    }

    fn stage_name(&mut self, dir: u32, name: &str) -> Result<Stage<SlotAt, Staged83>, Fault<FatError>> {
        self.ns_enter();
        if let Some((at, facts)) = self.present(dir, name).map_err(devf)? {
            return Ok(Stage::Present { at, facts });
        }
        let slots = self.dir_slots(dir).map_err(devf)?;
        let Some(st) = choose(&slots) else { return Ok(Stage::NoRoom) };
        let mut separate = false;
        if let Some((sl, so)) = st.spacer {
            if sl != st.short.0 {
                write_spacer(self.fs, sl, so).map_err(|e| if e == FatError::Busy { Fault::Busy } else { Fault::Device(e) })?;
                separate = true;
            }
        }
        Ok(Stage::Staged { staged: st, separate })
    }

    fn publish_staged(&mut self, dir: u32, name: &str, staged: Staged83, first: u32, size: u32) -> Result<PublishNew<SlotAt>, Fault<FatError>> {
        self.ns_enter();
        let Some(n11) = super::format_83(name) else { return Ok(PublishNew::NoRoom) };
        if let Some((at, facts)) = self.present(dir, name).map_err(devf)? {
            return Ok(PublishNew::Present { at, facts });
        }
        // PUBLISH USES THE STAGE'S CHOICE (fatswap_core, 077a0197c): the slot choice is never re-run here. The
        // stage's own spacer changed the directory the choice was made on; "free" means the recorded slots, read
        // back under the directory lock below. R15 (review item 4): the 8.3 duplicate scan runs INSIDE that hold, so no
        // second live entry with this 8.3 field can be written between the scan and the write. It compares the 11 short
        // bytes only: a long-name create of a case variant under another alias is not seen here (QUEUE, R16).
        let start = self.dir_start(dir);
        let (lba, off) = staged.short;
        let in_sector_spacer = staged.spacer.filter(|&(sl, _)| sl == lba).map(|(_, so)| so);
        let sep_spacer = staged.spacer.filter(|&(sl, _)| sl != lba);
        let fs = self.fs;
        let r = with_dir_lock_src(fs.source, "fat_create_publish", || -> Result<PublishNew<SlotAt>, FatError> {
            let mut dup = false;
            fs.walk_dir_sectors(start, |_, sec| {
                for i in 0..(SECTOR_SIZE / 32) {
                    let e = &sec[i * 32..i * 32 + 32];
                    if e[0] == 0x00 {
                        return true; // the end-of-directory mark: nothing live after it
                    }
                    if e[0] != 0xE5 && e[11] != 0x0F && e[11] & 0x08 == 0 && e[..11] == n11[..] {
                        dup = true;
                        return true;
                    }
                }
                false
            })?;
            if dup {
                return Ok(PublishNew::NoRoom); // a live entry already carries these 11 bytes
            }
            if let Some((sl, so)) = sep_spacer {
                let mut b = [0u8; SECTOR_SIZE];
                fs.rd_sector(sl, &mut b)?;
                if b[so] != 0xE5 {
                    return Ok(PublishNew::Disturbed);
                }
            }
            let mut buf = [0u8; SECTOR_SIZE];
            fs.rd_sector(lba, &mut buf)?;
            if !(buf[off] == 0x00 || buf[off] == 0xE5) || in_sector_spacer.is_some_and(|so| !(buf[so] == 0x00 || buf[so] == 0xE5)) {
                return Ok(PublishNew::NoRoom);
            }
            if let Some(so) = in_sector_spacer {
                buf[so] = 0xE5;
            }
            for b in buf[off..off + 32].iter_mut() {
                *b = 0;
            }
            buf[off..off + 11].copy_from_slice(&n11);
            buf[off + 11] = 0x20;
            let (mt, md) = crate::clock::fat_stamp();
            buf[off + 22..off + 24].copy_from_slice(&mt.to_le_bytes());
            buf[off + 24..off + 26].copy_from_slice(&md.to_le_bytes());
            buf[off + 20..off + 22].copy_from_slice(&((first >> 16) as u16).to_le_bytes());
            buf[off + 26..off + 28].copy_from_slice(&((first & 0xFFFF) as u16).to_le_bytes());
            buf[off + 28..off + 32].copy_from_slice(&size.to_le_bytes());
            wrhook::publish_mark();
            fs.wr_sector(lba, &buf)?;
            Ok(PublishNew::Done(SlotAt { lba, off, name: n11 }))
        });
        r.map_err(devf)
    }
}

// ───────────────────────────── `tests replace` ─────────────────────────────

/// `tests replace` (FATREPLACE): a whole-file replace of `/FRPL.TXT` on the FAT root with a fault at EACH
/// device write index in turn, readers inside the swap, a stale and a concurrent descriptor-style writer,
/// and the trash index writer through `MountTable::replace`. One verdict line.
#[cfg(feature = "witness")]
pub mod fixture {
    use super::{wrhook, slot_read, FatFs, FatKind, SECTOR_SIZE};
    use crate::fs::fat::BlockSource;
    use crate::fs::vfs::{FatBackend, MountTable, Order, ReplaceOpts, ReplaceOutcome, KERNEL_PRINCIPAL};
    use alloc::boxed::Box;
    use alloc::string::String;
    use alloc::vec::Vec;
    use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

    const LEAF: &str = "FRPL.TXT";
    const PATH: &str = "/FRPL.TXT";
    const K: &str = KERNEL_PRINCIPAL;

    /// FIXTURESAFE (SR10275): every root name the fixture writes, unlinks or rewrites (files, then its folders). `run`
    /// SKIPs when any of them is already on the volume.
    const OWN_ROOT_NAMES: [&str; 14] =
        ["FRPL.TXT", "FRPLC.TXT", "FRPLX.TXT", "FRPLN.TXT", "FRPLR.TXT", "FRMV.TXT", "FRPLTR.IDX", "FRSTW", "FRSTM", "FRMW1", "FRMWA", "FRMWB", "FRSPC", "FRSCH"];
    const OWN_DIRS: [&str; 7] = ["FRSTW", "FRSTM", "FRMW1", "FRMWA", "FRMWB", "FRSPC", "FRSCH"];

    /// The fixture's own folders and what it made in them (every one was absent when `run` began), then the folders.
    /// A name that will not go (the spacer leg leaves an entry it bent on purpose) leaves its folder, named on the wire.
    fn remove_own_dirs(mt: &MountTable) {
        let mut left: Vec<String> = Vec::new();
        for d in OWN_DIRS {
            let dir = alloc::format!("/{}", d);
            if mt.stat(&dir).is_err() {
                continue;
            }
            for e in mt.read_dir(&dir).unwrap_or_default() {
                if e.name != "." && e.name != ".." {
                    let _ = mt.unlink(&alloc::format!("{}/{}", dir, e.name), K);
                }
            }
            if mt.remove_dir(&dir, K).is_err() {
                left.push(dir);
            }
        }
        if !left.is_empty() {
            serial_println!("[fatreplace] own folders left {:?}: not empty after their own names were removed", left);
        }
    }

    fn old_bytes() -> Vec<u8> {
        (0..1700u32).map(|i| b'a' + (i % 23) as u8).collect()
    }
    fn new_bytes() -> Vec<u8> {
        (0..2600u32).map(|i| b'A' + (i % 19) as u8).collect()
    }

    static SRC_TAG: crate::sync::Mutex<Option<BlockSource>> = crate::sync::Mutex::new(None);
    static R_MIX: AtomicU32 = AtomicU32::new(0);
    static D_MIX: AtomicU32 = AtomicU32::new(0);
    static REVERTS: AtomicU32 = AtomicU32::new(0);
    static STALE_OK: AtomicU32 = AtomicU32::new(0);
    static CONC_OK: AtomicU32 = AtomicU32::new(0);
    static CB_AT: AtomicU32 = AtomicU32::new(u32::MAX);
    static D_FIRST: AtomicU32 = AtomicU32::new(0);
    static D_SIZE: AtomicU32 = AtomicU32::new(0);
    static D_LBA: AtomicU64 = AtomicU64::new(0);
    static D_OFF: AtomicU32 = AtomicU32::new(0);

    fn src() -> Option<BlockSource> {
        *SRC_TAG.lock()
    }

    /// The complete bytes the next reader finds by itself, or why it finds none: the entry, every cluster
    /// of its chain allocated and EOC-terminated at exactly ceil(size / cluster) clusters, then the bytes.
    fn observe(src: BlockSource) -> Result<Vec<u8>, &'static str> {
        observe_leaf(src, LEAF)
    }

    fn observe_leaf(src: BlockSource, leaf: &str) -> Result<Vec<u8>, &'static str> {
        let fs = crate::fs::fat::mount_source(src).map_err(|_| "mount")?;
        let (de, _, _) = fs.locate_in_dir(0, leaf).map_err(|_| "absent")?;
        let size = de.size as usize;
        let first = de.first_cluster();
        if first == 0 {
            return if size == 0 { Ok(Vec::new()) } else { Err("no-chain") };
        }
        let chain = fs.chain_clusters(first).map_err(|_| "chain-freed")?;
        if chain.len() != size.div_ceil(fs.cluster_size() as usize) {
            return Err("chain-length");
        }
        let mut v = Vec::new();
        fs.read_at(first, de.size, 0, &mut v, size).map_err(|_| "read")?;
        if v.len() != size {
            return Err("short");
        }
        Ok(v)
    }

    /// Free clusters in FAT copy 0.
    fn count_free(fs: &FatFs) -> Option<u32> {
        let eb: u64 = if fs.kind == FatKind::Fat32 { 4 } else { 2 };
        let last = fs.count_of_clusters as u64 + 2;
        let total_sec = (last * eb).div_ceil(SECTOR_SIZE as u64);
        let mut free = 0u32;
        let mut buf = alloc::vec![0u8; 64 * SECTOR_SIZE];
        let mut s = 0u64;
        while s < total_sec {
            let n = core::cmp::min(64, total_sec - s);
            let b = &mut buf[..n as usize * SECTOR_SIZE];
            fs.rd_sectors(fs.fat_start + s, b).ok()?;
            for (i, ch) in b.chunks(eb as usize).enumerate() {
                let c = s * (SECTOR_SIZE as u64 / eb) + i as u64;
                if c < 2 || c >= last {
                    continue;
                }
                let e = if eb == 4 { u32::from_le_bytes([ch[0], ch[1], ch[2], ch[3]]) & 0x0FFF_FFFF } else { u16::from_le_bytes([ch[0], ch[1]]) as u32 };
                if e == 0 {
                    free += 1;
                }
            }
            s += n;
        }
        Some(free)
    }

    fn free_now(src: BlockSource) -> i64 {
        crate::fs::fat::mount_source(src).ok().and_then(|fs| count_free(&fs)).map_or(-1, |f| f as i64)
    }

    /// `n` bytes in clusters of the volume on `src` (SR10469: 512 bytes was assumed, and a stick with larger ones read lost).
    fn cl(src: BlockSource, n: usize) -> i64 {
        crate::fs::fat::mount_source(src).map_or(-1, |fs| n.div_ceil(fs.cluster_size() as usize) as i64)
    }

    /// A small table over the same source: the reader a callback uses (`FatBackend::read`, fenced).
    fn reader_table(src: BlockSource) -> MountTable {
        let mut t = MountTable::new();
        t.mount("/", Box::new(FatBackend::new_source("frpl", K, true, src)));
        t
    }

    /// Callback after each device write of the swap (no fault): a mount-table read and the held
    /// descriptor's read; at the publish index, a stale descriptor grow that must be refused.
    fn reader_cb(i: u32) {
        let Some(src) = src() else { return };
        let (old, new) = (old_bytes(), new_bytes());
        match reader_table(src).read(PATH, 0, 1 << 20) {
            Ok(v) if v == old || v == new => {}
            _ => {
                R_MIX.fetch_add(1, Ordering::SeqCst);
            }
        }
        let Ok(fs) = crate::fs::fat::mount_source(src) else { return };
        let (df, ds) = (D_FIRST.load(Ordering::SeqCst), D_SIZE.load(Ordering::SeqCst));
        let mut v = Vec::new();
        if fs.read_at(df, ds, 0, &mut v, ds as usize).is_err() || v != old {
            D_MIX.fetch_add(1, Ordering::SeqCst);
        }
        if i == wrhook::publish_at() {
            let (lba, off) = (D_LBA.load(Ordering::SeqCst), D_OFF.load(Ordering::SeqCst) as usize);
            match fs.write_grow(df, ds, lba, off, ds, b"ZZZZ") {
                Err(crate::fs::fat::FatError::Stale) => {
                    STALE_OK.fetch_add(1, Ordering::SeqCst);
                }
                _ => {
                    REVERTS.fetch_add(1, Ordering::SeqCst);
                }
            }
            if let Ok(Some((_, f))) = slot_read(&fs, lba, off) {
                if f == df {
                    REVERTS.fetch_add(1, Ordering::SeqCst);
                }
            }
        }
    }

    /// Callback: at index `CB_AT`, a descriptor-style grow of the file as it is now (lands before the publish).
    fn conc_cb(i: u32) {
        if i != CB_AT.load(Ordering::SeqCst) {
            return;
        }
        let Some(src) = src() else { return };
        let Ok(fs) = crate::fs::fat::mount_source(src) else { return };
        if let Ok((de, lba, off)) = fs.locate_in_dir(0, LEAF) {
            if fs.write_grow(de.first_cluster(), de.size, lba, off, de.size, b"APPEND").is_ok() {
                CONC_OK.fetch_add(1, Ordering::SeqCst);
            }
        }
    }

    // ── R12 legs: the volume lock contended from another CPU, the name tie, the reader fence, x86 claim exclusion ──
    static CON_GO: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
    static CON_DONE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
    static CON_EARLY: AtomicU32 = AtomicU32::new(0);
    static XC_DUP: AtomicU32 = AtomicU32::new(0);
    static XC_CLAIMS: AtomicU32 = AtomicU32::new(0);
    static XC_DONE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
    static XC_HELD: [[AtomicU32; 8]; 2] = [[const { AtomicU32::new(0) }; 8], [const { AtomicU32::new(0) }; 8]];
    static XC_TOUCHED: crate::sync::Mutex<Vec<u32>> = crate::sync::Mutex::new(Vec::new());

    static CON_ID: AtomicU64 = AtomicU64::new(0);
    static CON_NOWAIT: AtomicU32 = AtomicU32::new(0);

    /// Another CPU: on GO, a `FatBackend` create through its own mount table (must wait for the swap's volume lock).
    #[cfg(target_arch = "x86_64")]
    fn contend_task(_: usize) {
        CON_ID.store(super::me(), Ordering::SeqCst); // R14: so `contended` can see THIS task recorded as the slot's waiter
        let t0 = crate::arch::ms();
        while !CON_GO.load(Ordering::SeqCst) && crate::arch::ms().saturating_sub(t0) < 60_000 {
            crate::hlt();
        }
        if let Some(src) = src() {
            let _ = reader_table(src).create("/FRPLX.TXT", crate::fs::vfs::NodeKind::File, K);
        }
        CON_DONE.store(true, Ordering::SeqCst);
    }

    /// Callback at the publish index: start the other CPU's create; R14: wait (5 s cap) until the volume lock records
    /// THAT task as its waiter (`VOL_WAITER == CON_ID`), then 20 ms more in which it must not finish. A task that never
    /// reached the lock is `nowait` (a FAIL), never a timing-only `blocked`.
    fn contend_cb(i: u32) {
        if i != wrhook::publish_at() {
            return;
        }
        CON_GO.store(true, Ordering::SeqCst);
        let slot = src().map_or(super::SLOTS - 1, super::slot_of);
        let t0 = crate::arch::ms();
        loop {
            if CON_DONE.load(Ordering::SeqCst) {
                CON_EARLY.fetch_add(1, Ordering::SeqCst);
                return;
            }
            let id = CON_ID.load(Ordering::SeqCst);
            if id != 0 && super::VOL_WAITER[slot].load(Ordering::SeqCst) == id {
                break;
            }
            if crate::arch::ms().saturating_sub(t0) >= 5_000 {
                CON_NOWAIT.fetch_add(1, Ordering::SeqCst);
                return;
            }
            core::hint::spin_loop();
        }
        let t1 = crate::arch::ms();
        while crate::arch::ms().saturating_sub(t1) < 20 {
            if CON_DONE.load(Ordering::SeqCst) {
                CON_EARLY.fetch_add(1, Ordering::SeqCst);
                return;
            }
            core::hint::spin_loop();
        }
    }

    // ── R14 legs: dirrace, lostpub, stalewriters, claimfault ──

    static RACE_GO: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
    static RACE_READ: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
    static RACE_DONE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
    static RACE_NOREAD: AtomicU32 = AtomicU32::new(0);
    static RACE_LBA: AtomicU64 = AtomicU64::new(0);
    static RACE_OFF: AtomicU32 = AtomicU32::new(0);
    static RACE_BYTE: AtomicU32 = AtomicU32::new(0);

    /// dirrace's racer, on another CPU: on GO, ONE directory RMW of the sector holding FRPL.TXT and FRPLR.TXT under the
    /// directory lock, with a fixed 200 ms hold between its read and its write; it flips the low byte of FRPLR.TXT's
    /// last-write time. (Expected while it holds: the `[lock]` held-too-long / spin-wait diagnostics.)
    #[cfg(target_arch = "x86_64")]
    fn racer_task(_: usize) {
        let t0 = crate::arch::ms();
        while !RACE_GO.load(Ordering::SeqCst) && crate::arch::ms().saturating_sub(t0) < 60_000 {
            crate::hlt();
        }
        if let Some(src) = src() {
            if let Ok(fs) = crate::fs::fat::mount_source(src) {
                let (lba, off) = (RACE_LBA.load(Ordering::SeqCst), RACE_OFF.load(Ordering::SeqCst) as usize);
                let _ = super::with_dir_lock_src(src, "frpl_racer", || {
                    let mut b = [0u8; SECTOR_SIZE];
                    fs.rd_sector(lba, &mut b)?;
                    RACE_READ.store(true, Ordering::SeqCst);
                    let t1 = crate::arch::ms();
                    while crate::arch::ms().saturating_sub(t1) < 200 {
                        core::hint::spin_loop();
                    }
                    b[off + 22] ^= 0x01;
                    RACE_BYTE.store(b[off + 22] as u32, Ordering::SeqCst);
                    fs.wr_sector(lba, &b)
                });
            }
        }
        RACE_DONE.store(true, Ordering::SeqCst);
    }

    /// dirrace's trigger at `publish_if`'s entry (before DIR): start the racer, wait (5 s cap) until it has read.
    fn dirrace_pre() {
        RACE_GO.store(true, Ordering::SeqCst);
        let t0 = crate::arch::ms();
        while !RACE_READ.load(Ordering::SeqCst) {
            if crate::arch::ms().saturating_sub(t0) >= 5_000 {
                RACE_NOREAD.fetch_add(1, Ordering::SeqCst);
                return;
            }
            core::hint::spin_loop();
        }
    }

    static LP_SEC: crate::sync::Mutex<[u8; SECTOR_SIZE]> = crate::sync::Mutex::new([0u8; SECTOR_SIZE]);
    static LP_LBA: AtomicU64 = AtomicU64::new(0);
    static LP_DONE: AtomicU32 = AtomicU32::new(0);

    /// lostpub: right after the publish's write (inside DIR, nested), a RAW write puts the pre-publish sector back — a
    /// writer outside the lock. The read-back must then keep the old chain.
    fn lostpub_cb(i: u32) {
        if i != wrhook::publish_at() || LP_DONE.load(Ordering::SeqCst) != 0 {
            return;
        }
        if let Some(src) = src() {
            if let Ok(fs) = crate::fs::fat::mount_source(src) {
                let sec = *LP_SEC.lock();
                if fs.wr_sector(LP_LBA.load(Ordering::SeqCst), &sec).is_ok() {
                    LP_DONE.store(1, Ordering::SeqCst);
                }
            }
        }
    }

    static MV_DST: AtomicU64 = AtomicU64::new(0);
    static MV_LBA: AtomicU64 = AtomicU64::new(0);
    static MV_OFF: AtomicU32 = AtomicU32::new(0);
    static MV_DONE: AtomicU32 = AtomicU32::new(0);

    /// stalewriters (c): on the first counted write to the destination directory's first sector (move_entry's create),
    /// a RAW write bumps the SOURCE slot's size by one — the facts move_entry located are now stale.
    fn move_cb(_i: u32) {
        if MV_DONE.load(Ordering::SeqCst) != 0 || wrhook::last_lba() != MV_DST.load(Ordering::SeqCst) {
            return;
        }
        if let Some(src) = src() {
            if let Ok(fs) = crate::fs::fat::mount_source(src) {
                let (l, o) = (MV_LBA.load(Ordering::SeqCst), MV_OFF.load(Ordering::SeqCst) as usize);
                let mut b = [0u8; SECTOR_SIZE];
                if fs.rd_sector(l, &mut b).is_ok() {
                    let sz = super::slot_size(&b, o).wrapping_add(1);
                    b[o + 28..o + 32].copy_from_slice(&sz.to_le_bytes());
                    if fs.wr_sector(l, &b).is_ok() {
                        MV_DONE.store(1, Ordering::SeqCst);
                    }
                }
            }
        }
    }

    /// A FAT sector (index from 0, at or after `from`) holding 8 free entries in a row in copy 0: (sector, first of them).
    fn free_fat_sector(fs: &FatFs, from: u64) -> Option<(u64, u32)> {
        let eb: u64 = if fs.kind == FatKind::Fat32 { 4 } else { 2 };
        let per = SECTOR_SIZE as u64 / eb;
        let last = fs.count_of_clusters as u64 + 2;
        let mut sec = from;
        while sec * per < last && sec < fs.fat_sz as u64 {
            let mut b = [0u8; SECTOR_SIZE];
            fs.rd_sector(fs.fat_start + sec, &mut b).ok()?;
            let mut run = 0u64;
            for i in 0..per {
                let c = sec * per + i;
                if c < 2 || c >= last {
                    run = 0;
                    continue;
                }
                let o = (i * eb) as usize;
                let e = if eb == 4 { u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) & 0x0FFF_FFFF } else { u16::from_le_bytes([b[o], b[o + 1]]) as u32 };
                run = if e == 0 { run + 1 } else { 0 };
                if run == 8 {
                    return Some((sec, (c + 1 - 8) as u32));
                }
            }
            sec += 1;
        }
        None
    }

    /// FAT sector `sec` (index from 0) of copies 0 and 1.
    fn fat_pair(fs: &FatFs, sec: u64) -> Option<([u8; SECTOR_SIZE], [u8; SECTOR_SIZE])> {
        let (mut a, mut b) = ([0u8; SECTOR_SIZE], [0u8; SECTOR_SIZE]);
        fs.rd_sector(fs.fat_start + sec, &mut a).ok()?;
        fs.rd_sector(fs.fat_start + fs.fat_sz as u64 + sec, &mut b).ok()?;
        Some((a, b))
    }

    /// MOVEWIN (R15, QUEUE MOVEWIN): `move_entry`'s window between naming the chain at the destination and retiring the
    /// source. Three legs, each one `fs.move_entry` with the write hook armed (writes counted from 0: the destination's
    /// create slot write is 0):
    /// - `same`: source and destination in ONE directory sector, every write from index 2 refused (a cut after two
    ///   writes). `one` = exactly one live name holds the chain afterwards; `two` = both do.
    /// - `stub`: across two directories, write 1 (the destination's head+size) refused. `withdrawn` = no destination
    ///   entry is left and the source still holds the chain; `left` = a 0-length destination entry is left.
    /// - `cross`: across two directories, every write from index 2 refused (the source's retire). TODAY'S STATE, asserted
    ///   plainly until the cross-sector design lands: `dup` = both names hold the chain (the hazard); `one` would be the
    ///   fixed answer and is reported as such, so the field cannot read green by accident.
    fn movewin(src: BlockSource, mt: &MountTable) -> (&'static str, &'static str, &'static str, &'static str, &'static str, &'static str) {
        let Ok(fs) = crate::fs::fat::mount_source(src) else { return ("mount", "mount", "mount", "mount", "mount", "mount") };
        let holds = |dc: u32, name: &str, head: u32| fs.locate_in_dir(dc, name).ok().is_some_and(|(d, _, _)| head != 0 && d.first_cluster() == head);
        // FIXTURESAFE (SR10275): the folder is the fixture's own. `create_dir` does not refuse an existing name (it would
        // add a second entry), so the guards are `run`'s check of every name before any leg and the one here; the
        // leftovers `clean` removes are then names this fixture made.
        let dir = |name: &str| -> Option<u32> {
            if crate::fs::fixture::taken_fat(&fs, 0, name) {
                return None;
            }
            fs.create_dir(0, name).ok()?;
            fs.locate_in_dir(0, name).ok().map(|(d, _, _)| d.first_cluster())
        };
        // Clean a leftover pair without freeing a shared chain twice: retire the destination's entry, then unlink the source.
        let clean = |dp: &str, dc: u32| {
            if fs.locate_in_dir(dc, "SRC.TXT").is_err() {
                let _ = mt.unlink(&alloc::format!("/{}/DST.TXT", dp), K);
                return;
            }
            if let Ok((_, l, o)) = fs.locate_in_dir(dc, "DST.TXT") {
                let _ = fs.mark_dir_deleted(l, o);
            }
            let _ = mt.unlink(&alloc::format!("/{}/SRC.TXT", dp), K);
        };
        let body: &[u8] = b"move window\n";
        // same
        let mut same = "setup";
        let mut samefail = "setup";
        let mut retirefail = "setup";
        let mut sameafter = "setup";
        if let Some(dc) = dir("FRMW1") {
            clean("FRMW1", dc);
            if mt.put_file("/FRMW1/SRC.TXT", body, K).is_ok() {
                if let Ok((de, sl, _)) = fs.locate_in_dir(dc, "SRC.TXT") {
                    let head = de.first_cluster();
                    wrhook::arm(src, wrhook::CUT, 2, None);
                    let _ = fs.move_entry(dc, "SRC.TXT", dc, "DST.TXT");
                    wrhook::disarm();
                    let same_sector = fs.locate_in_dir(dc, "DST.TXT").ok().is_none_or(|(_, dl, _)| dl == sl);
                    let n = holds(dc, "SRC.TXT", head) as u32 + holds(dc, "DST.TXT", head) as u32;
                    same = if !same_sector { "nosector" } else { match n { 1 => "one", 2 => "two", _ => "none" } };
                }
            }
            clean("FRMW1", dc);
            // R16 (review item 2b): the same-sector commit write fails (ERR at write 1, after the stub at write 0): the stub
            // is withdrawn and the source alone holds the chain.
            // R17 (review item 3): the leg is same-sector only if the stub went into the source's sector. The withdrawn stub
            // leaves no name to locate, so an unfaulted move after the leg takes the same first free slot and its sector is
            // compared (dl == sl); a different sector answers `nosector`.
            let same_sector_after = |sl: u64| -> bool {
                if fs.locate_in_dir(dc, "DST.TXT").is_err() {
                    let _ = fs.move_entry(dc, "SRC.TXT", dc, "DST.TXT");
                }
                fs.locate_in_dir(dc, "DST.TXT").ok().is_some_and(|(_, dl, _)| dl == sl)
            };
            if mt.put_file("/FRMW1/SRC.TXT", body, K).is_ok() {
                if let Ok((de, sl, _)) = fs.locate_in_dir(dc, "SRC.TXT") {
                    let head = de.first_cluster();
                    wrhook::arm(src, wrhook::ERR, 1, None);
                    let r = fs.move_entry(dc, "SRC.TXT", dc, "DST.TXT");
                    wrhook::disarm();
                    let d = fs.locate_in_dir(dc, "DST.TXT").ok().map(|(x, _, _)| x.first_cluster());
                    samefail = match (r, d, holds(dc, "SRC.TXT", head)) {
                        (Err(crate::fs::fat::FatError::Io), None, true) => "withdrawn",
                        (_, Some(0), true) => "left",
                        _ => "bad",
                    };
                    if !same_sector_after(sl) {
                        samefail = "nosector";
                    }
                }
            }
            clean("FRMW1", dc);
            // R17 (review item 3): the same-sector commit write LANDS but reports an error (ERR_AFTER at write 1): the stub's
            // compared withdraw (first == 0) refuses, so the destination alone holds the chain and the answer is Io.
            if mt.put_file("/FRMW1/SRC.TXT", body, K).is_ok() {
                if let Ok((de, sl, _)) = fs.locate_in_dir(dc, "SRC.TXT") {
                    let head = de.first_cluster();
                    wrhook::arm(src, wrhook::ERR_AFTER, 1, None);
                    let r = fs.move_entry(dc, "SRC.TXT", dc, "DST.TXT");
                    wrhook::disarm();
                    let s = holds(dc, "SRC.TXT", head);
                    let d = holds(dc, "DST.TXT", head);
                    sameafter = match (r, s, d) {
                        (Err(crate::fs::fat::FatError::Io), false, true) => "dst",
                        (Err(crate::fs::fat::FatError::Io), true, false) => "src",
                        (_, true, true) => "two",
                        _ => "bad",
                    };
                    if !same_sector_after(sl) {
                        sameafter = "nosector";
                    }
                }
            }
            clean("FRMW1", dc);
        }
        // stub and cross
        let mut stub = "setup";
        let mut cross = "setup";
        if let (Some(ac), Some(bc)) = (dir("FRMWA"), dir("FRMWB")) {
            for leg in 0..3 {
                clean("FRMWA", ac);
                clean("FRMWB", bc);
                if mt.put_file("/FRMWA/SRC.TXT", body, K).is_err() {
                    continue;
                }
                let Ok((de, _, _)) = fs.locate_in_dir(ac, "SRC.TXT") else { continue };
                let head = de.first_cluster();
                if leg == 0 {
                    wrhook::arm(src, wrhook::ERR, 1, None);
                } else if leg == 1 {
                    wrhook::arm(src, wrhook::CUT, 2, None);
                } else {
                    wrhook::arm(src, wrhook::ERR, 2, None); // R16 (review item 2c): the source retire fails, no cut
                }
                let r = fs.move_entry(ac, "SRC.TXT", bc, "DST.TXT");
                wrhook::disarm();
                let s = holds(ac, "SRC.TXT", head);
                let d = fs.locate_in_dir(bc, "DST.TXT").ok().map(|(x, _, _)| x.first_cluster());
                if leg == 0 {
                    stub = match d {
                        None if s => "withdrawn",
                        Some(0) if s => "left",
                        _ => "bad",
                    };
                } else if leg == 2 {
                    let io = matches!(r, Err(crate::fs::fat::FatError::Io)); // R17 (review item 3): the answer must be Io, not any error
                    retirefail = match (io, s, d) {
                        (true, true, None) => "withdrawn",
                        (true, false, Some(h)) if h == head => "kept",
                        (_, true, Some(_)) => "dup",
                        _ => "bad",
                    };
                } else {
                    cross = match (s, d == Some(head)) {
                        (true, true) => "dup",
                        (true, false) | (false, true) => "one",
                        _ => "none",
                    };
                }
                if fs.locate_in_dir(ac, "SRC.TXT").is_err() {
                    let _ = mt.unlink("/FRMWB/DST.TXT", K);
                } else {
                    if let Ok((_, l, o)) = fs.locate_in_dir(bc, "DST.TXT") {
                        let _ = fs.mark_dir_deleted(l, o);
                    }
                    let _ = mt.unlink("/FRMWA/SRC.TXT", K);
                }
            }
        }
        (same, stub, cross, samefail, retirefail, sameafter)
    }

    /// MOVEWIN R2 (SR10271): the resolve's legs and W2's whole-entry copy. Answers
    /// `[resolve, rorder, rskip, rcross, fields, rowmismatch, rdir]`.
    /// - `resolve`: a cross-directory move cut at write 2 (W3) leaves two names on one chain; after `resolve_duplicates`,
    ///   `one` = exactly one names it, and `nofree` = every FAT entry of the chain reads as before (`freed` otherwise).
    /// - `rorder`: every retired pair's steps ran row copy, 0xE5, row clear (M1; `bad` = another order).
    /// - `rskip`: two empty files (first 0), a folder (its `.`/`..`) all still listed, and no record below cluster 2.
    /// - `rcross`: a second entry on a live file's head with another size: both names stand (`left`).
    /// - `fields`: a source with attr 0x22, NTRes 0x08 and nonzero create fields, moved across folders: the destination's
    ///   bytes 11..32 equal the source's (`same`; `attr-only` = only attr, head and size carried).
    /// - `rowmismatch`: a cut pair whose owner rows differ (armed by `fx_rows_differ`): both names stand (`left`).
    /// - `rdir`: a same-parent folder pair from a relocating long-name rename cut after R1: one name left (`one`).
    fn movewin_r2(src: BlockSource, mt: &MountTable) -> [&'static str; 7] {
        let Ok(fs) = crate::fs::fat::mount_source(src) else { return ["mount"; 7] };
        let holds = |dc: u32, name: &str, head: u32| fs.locate_in_dir(dc, name).ok().is_some_and(|(d, _, _)| head != 0 && d.first_cluster() == head);
        let dir = |name: &str| -> Option<u32> {
            if !crate::fs::fixture::taken_fat(&fs, 0, name) {
                let _ = fs.create_dir(0, name); // `movewin` may have made it already; `create_dir` would add a second entry of the name
            }
            fs.locate_in_dir(0, name).ok().map(|(d, _, _)| d.first_cluster())
        };
        let body: &[u8] = b"move window r2\n";
        // Clean a leftover pair (FRMWA/s, FRMWB/d) without freeing a shared chain twice.
        let clean = |ac: u32, bc: u32, s: &str, d: &str| {
            if fs.locate_in_dir(ac, s).is_err() {
                let _ = mt.unlink(&alloc::format!("/FRMWB/{}", d), K);
                return;
            }
            if let Ok((_, l, o)) = fs.locate_in_dir(bc, d) {
                let _ = fs.mark_dir_deleted(l, o);
            }
            let _ = mt.unlink(&alloc::format!("/FRMWA/{}", s), K);
        };
        // A cut pair: FRMWA/s moved to FRMWB/d with every write from index 2 (W3) refused.
        let cut_pair = |ac: u32, bc: u32, s: &str, d: &str| -> Option<(u32, u64, usize)> {
            clean(ac, bc, s, d);
            mt.put_file(&alloc::format!("/FRMWA/{}", s), body, K).ok()?;
            let (de, sl, so) = fs.locate_in_dir(ac, s).ok()?;
            let head = de.first_cluster();
            wrhook::arm(src, wrhook::CUT, 2, None);
            let _ = fs.move_entry(ac, s, bc, d);
            wrhook::disarm();
            if holds(ac, s, head) && holds(bc, d, head) { Some((head, sl, so)) } else { None }
        };
        let mut out = ["setup"; 7];
        if let (Some(ac), Some(bc)) = (dir("FRMWA"), dir("FRMWB")) {
            // resolve + rorder
            if let Some((head, _, _)) = cut_pair(ac, bc, "R2S.TXT", "R2D.TXT") {
                let chain = fs.chain_clusters(head).unwrap_or_default();
                let snap: Vec<u32> = chain.iter().map(|&c| fs.fat_entry_copy(c, 0).unwrap_or(u32::MAX)).collect();
                let _ = super::rtrace::take();
                let _ = fs.resolve_duplicates("fixture");
                let tr = super::rtrace::take();
                let n = holds(ac, "R2S.TXT", head) as u32 + holds(bc, "R2D.TXT", head) as u32;
                let nofree = !chain.is_empty() && chain.iter().zip(snap.iter()).all(|(&c, &v)| fs.fat_entry_copy(c, 0).ok() == Some(v));
                out[0] = match (n, nofree) {
                    (1, true) => "one,nofree",
                    (1, false) => "one,freed",
                    (2, true) => "two,nofree",
                    (2, false) => "two,freed",
                    (_, true) => "none,nofree",
                    _ => "none,freed",
                };
                out[1] = if !tr.is_empty() && tr.len() % 3 == 0 && tr.chunks(3).all(|c| c == b"mec") { "ok" } else { "bad" };
            }
            clean(ac, bc, "R2S.TXT", "R2D.TXT");
            // fields
            let _ = mt.unlink("/FRMWB/FLD.TXT", K);
            let _ = mt.unlink("/FRMWA/FLD.TXT", K);
            if mt.put_file("/FRMWA/FLD.TXT", body, K).is_ok() {
                if let Ok((_, l, o)) = fs.locate_in_dir(ac, "FLD.TXT") {
                    let mut b = [0u8; SECTOR_SIZE];
                    if fs.rd_sector(l, &mut b).is_ok() {
                        b[o + 11] = 0x22; // hidden + archive
                        b[o + 12] = 0x08; // NTRes: lower-case base
                        b[o + 13] = 0x2A; // create tenths
                        b[o + 14..o + 16].copy_from_slice(&0x5A5Au16.to_le_bytes()); // create time
                        b[o + 16..o + 18].copy_from_slice(&0x4B21u16.to_le_bytes()); // create date
                        if fs.wr_sector(l, &b).is_ok() {
                            let mut want = [0u8; 21];
                            want.copy_from_slice(&b[o + 11..o + 32]);
                            out[4] = "moved";
                            if let Ok((_, dl, dof)) = fs.move_entry(ac, "FLD.TXT", bc, "FLD.TXT") {
                                let mut d = [0u8; SECTOR_SIZE];
                                if fs.rd_sector(dl, &mut d).is_ok() {
                                    out[4] = if d[dof + 11..dof + 32] == want[..] {
                                        "same"
                                    } else if d[dof + 11] == want[0] && d[dof + 20..dof + 22] == want[9..11] && d[dof + 26..dof + 32] == want[15..21] {
                                        "attr-only"
                                    } else {
                                        "diff"
                                    };
                                }
                            }
                        }
                    }
                }
            }
            let _ = mt.unlink("/FRMWB/FLD.TXT", K);
            let _ = mt.unlink("/FRMWA/FLD.TXT", K);
            // rowmismatch
            if let Some((head, sl, so)) = cut_pair(ac, bc, "RMS.TXT", "RMD.TXT") {
                super::fx_rows_differ(Some((sl, so)));
                let res = fs.resolve_duplicates("fixture");
                super::fx_rows_differ(None);
                out[5] = if holds(ac, "RMS.TXT", head) && holds(bc, "RMD.TXT", head) && res.left >= 1 { "left" } else { "bad" };
            }
            clean(ac, bc, "RMS.TXT", "RMD.TXT");
        }
        // rskip + rcross
        if let Some(sc) = dir("FRMWS") {
            let _ = fs.create_in_dir(sc, "E1.TXT", 0x20);
            let _ = fs.create_in_dir(sc, "E2.TXT", 0x20);
            let _ = fs.create_dir(sc, "SD");
            let res = fs.resolve_duplicates("fixture");
            let listed = ["E1.TXT", "E2.TXT", "SD"].iter().all(|n| fs.locate_in_dir(sc, n).is_ok());
            out[2] = if listed && !res.skipped && res.min_first >= 2 { "ok" } else { "bad" };
            let _ = mt.unlink("/FRMWS/CX.TXT", K);
            if mt.put_file("/FRMWS/CX.TXT", body, K).is_ok() {
                if let Ok((de, _, _)) = fs.locate_in_dir(sc, "CX.TXT") {
                    let head = de.first_cluster();
                    if let Ok((_, yl, yo)) = fs.create_in_dir(sc, "CY.TXT", 0x20) {
                        let yn = super::super::format_83("CY.TXT");
                        if fs.write_dir_entry_fields_if(yl, yo, yn.as_ref(), 0, head, de.size + 1).is_ok() {
                            let res = fs.resolve_duplicates("fixture");
                            out[3] = if holds(sc, "CX.TXT", head) && holds(sc, "CY.TXT", head) && res.left >= 1 { "left" } else { "bad" };
                        }
                        let _ = fs.mark_dir_deleted(yl, yo);
                    }
                }
                let _ = mt.unlink("/FRMWS/CX.TXT", K);
            }
        }
        // rdir: FRMWD holds `.`, `..`, SUB and 13 fillers in its first sector (16 slots), and 0xE5 slots in its second, so
        // the relocating rename's run lands in another sector (no fold) and no growth write precedes R1.
        if let Some(dc) = dir("FRMWD") {
            let _ = fs.create_dir(dc, "SUB");
            for k in 0..13u32 {
                let _ = fs.create_in_dir(dc, &alloc::format!("F{:02}.TXT", k), 0x20);
            }
            let mut tmp: Vec<(u64, usize)> = Vec::new();
            for k in 13..21u32 {
                if let Ok((_, l, o)) = fs.create_in_dir(dc, &alloc::format!("F{:02}.TXT", k), 0x20) {
                    tmp.push((l, o));
                }
            }
            for (l, o) in tmp {
                let _ = fs.mark_dir_deleted(l, o);
            }
            if let Ok((sde, sl, _)) = fs.locate_in_dir(dc, "SUB") {
                let head = sde.first_cluster();
                wrhook::arm(src, wrhook::CUT, 1, None);
                let _ = fs.rename_entry(dc, "SUB", "LongerSubName");
                wrhook::disarm();
                let two = holds(dc, "SUB", head) && fs.locate_in_dir(dc, "LongerSubName").ok().is_some_and(|(d, l, _)| d.first_cluster() == head && l != sl);
                out[6] = if !two {
                    "nocut"
                } else {
                    let _ = fs.resolve_duplicates("fixture");
                    match holds(dc, "SUB", head) as u32 + holds(dc, "LongerSubName", head) as u32 {
                        1 => "one",
                        2 => "two",
                        _ => "none",
                    }
                };
            }
        }
        out
    }

    /// claimfault: a claim whose copy-1 write fails, and a claim whose tail link's copy-1 write fails, must leave both
    /// FAT copies byte-identical to before (no copy-0 claim, no diverged copy). The allocator's hint is pinned.
    fn claimfault(src: BlockSource) -> &'static str {
        let Ok(fs) = crate::fs::fat::mount_source(src) else { return "mount" };
        if fs.num_fats() != 2 {
            return "fats";
        }
        let Some((sa, ca)) = free_fat_sector(&fs, 0) else { return "nospace" };
        // Case 1: ERR at write 1 (claim_run's copy-1 write).
        fs.set_alloc_hint(ca);
        let Some(before) = fat_pair(&fs, sa) else { return "read" };
        wrhook::arm(src, wrhook::ERR, 1, None);
        let r = fs.claim_run(1, None, false);
        wrhook::disarm();
        let Some(after) = fat_pair(&fs, sa) else { return "read" };
        if r.is_ok() || after != before {
            if let Ok(run) = r {
                let _ = fs.free_chain(run[0]);
            }
            return "diverged";
        }
        // Case 2: the tail T in sector A, the run in another sector B; ERR at write 3 (the tail link's copy-1 write).
        fs.set_alloc_hint(ca);
        let t = match fs.claim_run(1, None, false) {
            Ok(r) => r[0],
            Err(_) => return "setup",
        };
        let Some((sb, cb)) = free_fat_sector(&fs, sa + 1) else {
            let _ = fs.free_chain(t);
            return "nospace";
        };
        fs.set_alloc_hint(cb);
        let Some(before_b) = fat_pair(&fs, sb) else { return "read" };
        let t_before = (fs.fat_entry_copy(t, 0).ok(), fs.fat_entry_copy(t, 1).ok());
        wrhook::arm(src, wrhook::ERR, 3, None);
        let r = fs.claim_run(1, Some(t), true);
        wrhook::disarm();
        let after_b = fat_pair(&fs, sb);
        let t_after = (fs.fat_entry_copy(t, 0).ok(), fs.fat_entry_copy(t, 1).ok());
        let ok = r.is_err() && after_b == Some(before_b) && t_after == t_before;
        if let Ok(run) = r {
            let _ = fs.free_chain(run[0]);
        }
        if !ok {
            let _ = fs.free_chain(t);
            return "tail";
        }
        // Case 3: BUSY between the claim's two copies (write 1), then between the tail link's two (write 3). Nothing failed: the
        // claim is asked again and lands, linked, the same in both copies.
        let mut said = "ok";
        for (at, why) in [(1, "busy-claim"), (3, "busy-tail")] {
            fs.set_alloc_hint(cb);
            wrhook::arm(src, wrhook::BUSY, at, None);
            let r = fs.claim_run(1, Some(t), true);
            let writes = wrhook::disarm();
            let same = |c: u32| {
                let (a, b) = (fs.fat_entry_copy(c, 0).ok(), fs.fat_entry_copy(c, 1).ok());
                a.filter(|_| a == b)
            };
            // More writes than the four of a quiet claim: the refused one was asked again.
            let landed = r.as_ref().is_ok_and(|run| writes > 4 && same(t) == Some(run[0]) && same(run[0]).is_some_and(|e| e != 0));
            serial_println!("[fatreplace] claimfault busy at={} writes={} landed={} answer={:?}", at, writes, landed, r);
            if !landed && said == "ok" {
                said = why;
            }
            // The next round starts with `t` alone again.
            if let Ok(run) = r {
                if fs.set_fat_entry(t, 0x0FFF_FFFF).is_err() || fs.free_chain(run[0]).is_err() {
                    return "undo";
                }
            }
        }
        let _ = fs.free_chain(t);
        if said == "ok" { databusy(&fs, src) } else { said }
    }

    /// claimfault, case 4: a run of file data longer than two device operations, with BUSY at its second and then at its last
    /// operation. The disk is waited for at that piece: one more write than a quiet run, and every byte lands.
    fn databusy(fs: &crate::fs::fat::FatFs, src: BlockSource) -> &'static str {
        const OP: usize = crate::drivers::block::MAX_BLOCKS_PER_OP;
        let per = fs.sec_per_clus as usize;
        let sectors = (OP * 2 + 1).next_multiple_of(per);
        let run = match fs.claim_run(sectors / per, None, false) {
            Ok(r) if r.len() == sectors / per => r,
            Ok(r) => {
                let _ = fs.free_chain(r[0]);
                return "data-nospace";
            }
            Err(_) => return "data-nospace",
        };
        let (lba, pieces) = (fs.cluster_lba(run[0]), sectors.div_ceil(OP) as u32);
        let mut said = "ok";
        for at in [1, pieces - 1] {
            let data: Vec<u8> = (0..sectors * 512).map(|i| (i / 512 + i % 251) as u8 ^ at as u8).collect();
            let park = crate::handle::disk();
            wrhook::arm(src, wrhook::BUSY, at, None);
            let r = fs.wr_waiting(lba, &data);
            let writes = wrhook::disarm();
            drop(park);
            let mut back = alloc::vec![0u8; data.len()];
            let same = back.chunks_mut(OP * 512).enumerate().all(|(i, b)| fs.rd_sectors(lba + (i * OP) as u64, b).is_ok()) && back == data;
            serial_println!("[fatreplace] databusy sectors={} busy at={} writes={}/{} same={} answer={:?}", sectors, at, writes, pieces + 1, same, r);
            if r.is_err() || writes != pieces + 1 || !same {
                said = "busy-data";
            }
        }
        let _ = fs.free_chain(run[0]);
        said
    }

    static SC_LBA: AtomicU64 = AtomicU64::new(0);
    static SC_SPACER: AtomicU32 = AtomicU32::new(0);
    static SC_EARLY: AtomicU32 = AtomicU32::new(0);
    static SC_DONE: AtomicU32 = AtomicU32::new(0);

    /// stagechoice: after the device write that set the stage's spacer (slot 15 of the directory's first sector now
    /// 0xE5), mark an EARLIER entry (F00.TXT, empty) deleted in that sector — a raw sector write, so no directory
    /// lock nests. A re-run of the slot choice would now pick that earlier slot; the recorded slots stay free.
    fn stagechoice_cb(_i: u32) {
        if SC_DONE.load(Ordering::SeqCst) != 0 {
            return;
        }
        let Some(src) = src() else { return };
        let Ok(fs) = crate::fs::fat::mount_source(src) else { return };
        let lba = SC_LBA.load(Ordering::SeqCst);
        let mut b = [0u8; SECTOR_SIZE];
        if fs.rd_sector(lba, &mut b).is_err() || b[SC_SPACER.load(Ordering::SeqCst) as usize] != 0xE5 {
            return;
        }
        let off = SC_EARLY.load(Ordering::SeqCst) as usize;
        b[off] = 0xE5;
        if fs.wr_sector(lba, &b).is_ok() {
            SC_DONE.store(1, Ordering::SeqCst);
        }
    }

    /// A directory `name` under the root whose next first save needs a spacer in another sector: F00..F12 created,
    /// slot 14 (F12) made a live long-name component, slot 15 the 0x00 terminator (512-byte clusters).
    /// The directory's first cluster, the first sector's lba, and whether every setup write went through.
    fn spacer_dir(fs: &FatFs, name: &str) -> Option<(u32, u64, bool)> {
        if crate::fs::fixture::taken_fat(fs, 0, name) {
            return None; // create_dir would add a second entry of the name
        }
        fs.create_dir(0, name).ok()?;
        let (d, _, _) = fs.locate_in_dir(0, name).ok()?;
        let dc = d.first_cluster();
        let mut ok = true;
        for k in 0..13 {
            let nm = alloc::format!("F{:02}.TXT", k);
            ok &= fs.create_in_dir(dc, &nm, 0x20).is_ok();
        }
        let (_, l, o) = fs.locate_in_dir(dc, "F12.TXT").ok()?;
        let mut b = [0u8; SECTOR_SIZE];
        if fs.rd_sector(l, &mut b).is_ok() {
            b[o] = 0x41; // a component's ordinal (first and last)
            b[o + 11] = 0x0F; // the long-name attribute
            ok &= fs.wr_sector(l, &b).is_ok();
        } else {
            ok = false;
        }
        Some((dc, l, ok))
    }

    /// Callback at write 0: rename the file in place behind the swap's back (a direct `rename_entry`, as an EL0 path would).
    fn nametie_cb(i: u32) {
        if i != 0 {
            return;
        }
        if let Some(src) = src() {
            if let Ok(fs) = crate::fs::fat::mount_source(src) {
                let _ = fs.rename_entry(0, LEAF, "FRPLN.TXT");
            }
        }
    }

    /// One side of `xclaim`: a fixed count of 1-cluster claims, each checked EOC in both copies and absent from the other
    /// side's held set, held up to 8, then freed (checked EOC before the free).
    fn xclaim_side(side: usize) {
        let Some(src) = src() else { return };
        let Ok(fs) = crate::fs::fat::mount_source(src) else { return };
        let other = 1 - side;
        let mut held: Vec<u32> = Vec::new();
        let mut n = 0u32;
        let mut tries = 0u32;
        while n < 400 && tries < 4000 {
            tries += 1;
            let c = match fs.claim_run(1, None, false) {
                Ok(r) => r[0],
                Err(_) => continue, // Busy (every run lost a race): a retry, not a duplicate
            };
            n += 1;
            XC_CLAIMS.fetch_add(1, Ordering::SeqCst);
            XC_TOUCHED.lock().push(c);
            let eoc = |c: u32| (0..fs.num_fats()).all(|k| fs.fat_entry_copy(c, k).map_or(false, |e| fs.is_eoc(e)));
            if !eoc(c) || XC_HELD[other].iter().any(|h| h.load(Ordering::SeqCst) == c) {
                XC_DUP.fetch_add(1, Ordering::SeqCst);
            }
            if let Some(slot) = XC_HELD[side].iter().find(|h| h.load(Ordering::SeqCst) == 0) {
                slot.store(c, Ordering::SeqCst);
            }
            held.push(c);
            if held.len() >= 8 {
                for &h in &held {
                    if !eoc(h) {
                        XC_DUP.fetch_add(1, Ordering::SeqCst);
                    }
                    if let Some(slot) = XC_HELD[side].iter().find(|x| x.load(Ordering::SeqCst) == h) {
                        slot.store(0, Ordering::SeqCst);
                    }
                    let _ = fs.set_fat_entry(h, 0);
                }
                held.clear();
            }
        }
        for &h in &held {
            if let Some(slot) = XC_HELD[side].iter().find(|x| x.load(Ordering::SeqCst) == h) {
                slot.store(0, Ordering::SeqCst);
            }
            let _ = fs.set_fat_entry(h, 0);
        }
    }

    #[cfg(target_arch = "x86_64")]
    fn xclaim_task(_: usize) {
        xclaim_side(1);
        XC_DONE.store(true, Ordering::SeqCst);
    }

    /// The other CPU for a spawned leg (`None` = a uniprocessor boot: the leg says `skip`).
    #[cfg(target_arch = "x86_64")]
    fn other_cpu() -> Option<usize> {
        let me = crate::arch::percpu::this_cpu().cpu_index as usize;
        crate::arch::smp::online_aps().into_iter().find(|&c| c != me)
    }

    #[derive(Default)]
    struct Tally {
        cases: u32,
        replaced: u32,
        kept: u32,
        unsure: u32,
        mixed: u32,
        lost: i64,
        lost_max: i64,
        first_bad: Option<String>,
    }

    fn outcome_name(o: &ReplaceOutcome) -> &'static str {
        match o {
            ReplaceOutcome::Replaced => "replaced",
            ReplaceOutcome::Kept(_) => "kept",
            ReplaceOutcome::Unsure(_) => "unsure",
        }
    }

    /// One case: reset to OLD, replace with NEW under `mode`/`k`, judge the answer against the medium.
    fn case(mt: &MountTable, src: BlockSource, mode: u8, k: u32, t: &mut Tally) {
        let (old, new) = (old_bytes(), new_bytes());
        if mt.put_file(PATH, &old, K).is_err() {
            t.mixed += 1;
            t.first_bad.get_or_insert_with(|| alloc::format!("reset mode={} k={}", mode, k));
            return;
        }
        let free0 = free_now(src);
        wrhook::arm(src, mode, k, None);
        let a = mt.replace(PATH, &new, K, ReplaceOpts::default());
        wrhook::disarm();
        t.cases += 1;
        let seen = observe(src);
        let ok = match (&a.outcome, &seen) {
            (ReplaceOutcome::Replaced, Ok(v)) => *v == new,
            (ReplaceOutcome::Kept(_), Ok(v)) => *v == old,
            (ReplaceOutcome::Unsure(_), Ok(v)) => *v == old || *v == new,
            _ => false,
        };
        match a.outcome {
            ReplaceOutcome::Replaced => t.replaced += 1,
            ReplaceOutcome::Kept(_) => t.kept += 1,
            ReplaceOutcome::Unsure(_) => t.unsure += 1,
        }
        if !ok {
            t.mixed += 1;
            let s = match &seen {
                Ok(v) if *v == old => "old",
                Ok(v) if *v == new => "new",
                Ok(_) => "other-bytes",
                Err(e) => e,
            };
            t.first_bad.get_or_insert_with(|| alloc::format!("mode={} k={} answer={} medium={}", mode, k, outcome_name(&a.outcome), s));
        }
        if let Ok(v) = &seen {
            let free1 = free_now(src);
            if free0 >= 0 && free1 >= 0 {
                let lost = free0 + cl(src, old.len()) - cl(src, v.len()) - free1;
                t.lost += lost;
                t.lost_max = t.lost_max.max(lost);
            }
        }
    }

    pub fn run() {
        // The FAT volume this pass mounted (`fat::mount()`, the boot stick on the FAT-root lane), as the root of a
        // mount table of its own: the fixture never depends on the root binding's timing.
        let src = BlockSource::Default;
        if crate::fs::fat::mount_source(src).is_err() {
            serial_println!(":: FATREPLACE: no FAT volume on the global block device -> SKIP ::");
            return;
        }
        if let Some(why) = crate::fs::bootfat::unchosen_veto(src) {
            serial_println!(":: FATREPLACE: -> SKIP reason={} ::", why);
            return;
        }
        let mt = reader_table(src);
        // FIXTURESAFE (SR10275): every name this fixture writes, unlinks or rewrites sits in the volume's root, so it
        // runs only when NONE of them is there: a taken name (a file or folder of the person's, or one a stopped run
        // left) SKIPs before any leg and the volume is not touched. Every unlink and rewrite below is then of a name
        // this run made. Its folders are removed at the end. (The fault legs themselves are this file's purpose and
        // stay `witness`-only: they cut and fail writes on the volume they test.)
        if let Some(n) = OWN_ROOT_NAMES.iter().find(|n| crate::fs::fixture::taken(&mt, &alloc::format!("/{}", n))) {
            serial_println!(":: FATREPLACE: -> SKIP reason={} ::", crate::fs::fixture::taken_why(&mt, &alloc::format!("/{}", n)));
            return;
        }
        *SRC_TAG.lock() = Some(src);
        let barrier = match super::barrier_kind_of(src) {
            fatswap_core::BarrierKind::Durable => "durable",
            fatswap_core::BarrierKind::IssueOrderOnly => "issue-order-only",
        };
        let (old, new) = (old_bytes(), new_bytes());
        // R14 — claimfault (B): see `claimfault`. R16 (review item 7): run FIRST, before any leg changes files, so its
        // FAT sectors are not shaped by what an earlier (or mutated) leg left.
        let claimf = claimfault(src);

        // The clean replace: how many device writes, and at which index the publish goes out.
        let _ = mt.put_file(PATH, &old, K);
        wrhook::arm(src, wrhook::NONE, u32::MAX, None);
        let a0 = mt.replace(PATH, &new, K, ReplaceOpts::default());
        let n = wrhook::disarm();
        let p = wrhook::publish_at();
        let clean_ok = matches!(a0.outcome, ReplaceOutcome::Replaced) && observe(src).ok() == Some(new.clone());
        let order = match a0.order {
            Order::Durable => "durable",
            Order::IssueOrderOnly => "issue-order-only",
        };

        // The fault sweep: every index, four modes.
        let mut t = Tally::default();
        for mode in [wrhook::ERR, wrhook::ERR_AFTER, wrhook::CUT, wrhook::BUSY] {
            for k in 0..n {
                case(&mt, src, mode, k, &mut t);
            }
        }

        // The create sweep: an ABSENT 8.3 name by the core's `create`, every write index x 4 modes.
        const CPATH: &str = "/FRPLC.TXT";
        const CLEAF: &str = "FRPLC.TXT";
        let _ = mt.unlink(CPATH, K);
        wrhook::arm(src, wrhook::NONE, u32::MAX, None);
        let c0 = mt.replace(CPATH, &new, K, ReplaceOpts::default());
        let cn = wrhook::disarm();
        let create_clean_ok = matches!(c0.outcome, ReplaceOutcome::Replaced) && observe_leaf(src, CLEAF).ok() == Some(new.clone());
        let mut c = Tally::default();
        for mode in [wrhook::ERR, wrhook::ERR_AFTER, wrhook::CUT, wrhook::BUSY] {
            for k in 0..cn {
                let _ = mt.unlink(CPATH, K);
                if observe_leaf(src, CLEAF) != Err("absent") {
                    c.mixed += 1;
                    c.first_bad.get_or_insert_with(|| alloc::format!("create reset mode={} k={}", mode, k));
                    continue;
                }
                let free0 = free_now(src);
                wrhook::arm(src, mode, k, None);
                let a = mt.replace(CPATH, &new, K, ReplaceOpts::default());
                wrhook::disarm();
                c.cases += 1;
                let seen = observe_leaf(src, CLEAF);
                let ok = match (&a.outcome, &seen) {
                    (ReplaceOutcome::Replaced, Ok(v)) => *v == new,
                    (ReplaceOutcome::Kept(_), Err("absent")) => true,
                    (ReplaceOutcome::Unsure(_), Ok(v)) => *v == new,
                    (ReplaceOutcome::Unsure(_), Err("absent")) => true,
                    _ => false,
                };
                match a.outcome {
                    ReplaceOutcome::Replaced => c.replaced += 1,
                    ReplaceOutcome::Kept(_) => c.kept += 1,
                    ReplaceOutcome::Unsure(_) => c.unsure += 1,
                }
                if !ok {
                    c.mixed += 1;
                    let sname = match &seen { Ok(v) if *v == new => "new", Ok(_) => "other-bytes", Err(e) => e };
                    c.first_bad.get_or_insert_with(|| alloc::format!("create mode={} k={} answer={} medium={}", mode, k, outcome_name(&a.outcome), sname));
                }
                let free1 = free_now(src);
                if free0 >= 0 && free1 >= 0 {
                    let fin = if seen.is_ok() { cl(src, new.len()) } else { 0 };
                    let lost = free0 - fin - free1;
                    c.lost += lost;
                    c.lost_max = c.lost_max.max(lost);
                }
            }
        }
        let _ = mt.unlink(CPATH, K);

        // Readers inside the swap, and a descriptor opened before it.
        let _ = mt.put_file(PATH, &old, K);
        let fs = crate::fs::fat::mount_source(src);
        let mut rd_lost = 0i64;
        if let Ok(fs) = fs.as_ref() {
            if let Ok((de, lba, off)) = fs.locate_in_dir(0, LEAF) {
                D_FIRST.store(de.first_cluster(), Ordering::SeqCst);
                D_SIZE.store(de.size, Ordering::SeqCst);
                D_LBA.store(lba, Ordering::SeqCst);
                D_OFF.store(off as u32, Ordering::SeqCst);
                let free0 = free_now(src);
                wrhook::hold(lba, off);
                wrhook::arm(src, wrhook::NONE, u32::MAX, Some(reader_cb));
                let a = mt.replace(PATH, &new, K, ReplaceOpts::default());
                wrhook::disarm();
                if !matches!(a.outcome, ReplaceOutcome::Replaced) || observe(src).ok() != Some(new.clone()) {
                    t.mixed += 1;
                    t.first_bad.get_or_insert_with(|| String::from("reader leg: replace"));
                }
                // The descriptor still reads the old file after the swap, then closes (its last close frees).
                let mut v = Vec::new();
                if fs.read_at(de.first_cluster(), de.size, 0, &mut v, de.size as usize).is_err() || v != old {
                    D_MIX.fetch_add(1, Ordering::SeqCst);
                }
                let held = wrhook::unhold();
                if held != 0 {
                    let _ = fs.free_chain(held);
                } else {
                    D_MIX.fetch_add(1, Ordering::SeqCst); // the old chain was not held for the descriptor
                }
                let free1 = free_now(src);
                rd_lost = free0 + cl(src, old.len()) - cl(src, new.len()) - free1;
            }
        }

        // A descriptor-style grow lands before the publish (after the first write, and right before the publish).
        let mut clobbered = 0u32;
        for at in [0, p.saturating_sub(1)] {
            let _ = mt.put_file(PATH, &old, K);
            CB_AT.store(at, Ordering::SeqCst);
            CONC_OK.store(0, Ordering::SeqCst);
            wrhook::arm(src, wrhook::NONE, u32::MAX, Some(conc_cb));
            let a = mt.replace(PATH, &new, K, ReplaceOpts::default());
            wrhook::disarm();
            let mut want = old.clone();
            want.extend_from_slice(b"APPEND");
            let ok = CONC_OK.load(Ordering::SeqCst) == 1 && matches!(a.outcome, ReplaceOutcome::Kept(_)) && observe(src).ok() == Some(want);
            if !ok {
                clobbered += 1;
            }
        }

        // R12 — contended: a FatBackend create from another CPU during the swap must wait for the volume lock.
        #[cfg_attr(not(target_arch = "x86_64"), allow(unused_mut))]
        let mut contended = "skip";
        #[cfg(target_arch = "x86_64")]
        if let Some(cpu) = other_cpu() {
            let _ = mt.put_file(PATH, &old, K);
            let _ = mt.unlink("/FRPLX.TXT", K);
            CON_GO.store(false, Ordering::SeqCst);
            CON_DONE.store(false, Ordering::SeqCst);
            CON_EARLY.store(0, Ordering::SeqCst);
            CON_NOWAIT.store(0, Ordering::SeqCst);
            CON_ID.store(0, Ordering::SeqCst);
            crate::arch::sched::spawn("frpl-contend", contend_task, 0, cpu, crate::arch::sched::PRIO_NORMAL);
            wrhook::arm(src, wrhook::NONE, u32::MAX, Some(contend_cb));
            let a = mt.replace(PATH, &new, K, ReplaceOpts::default());
            wrhook::disarm();
            let t0 = crate::arch::ms();
            while !CON_DONE.load(Ordering::SeqCst) && crate::arch::ms().saturating_sub(t0) < 15_000 {
                crate::hlt();
            }
            let created = mt.stat("/FRPLX.TXT").is_ok();
            contended = if CON_EARLY.load(Ordering::SeqCst) != 0 {
                "interleaved"
            } else if CON_NOWAIT.load(Ordering::SeqCst) != 0 {
                "nowait"
            } else if CON_DONE.load(Ordering::SeqCst) && created && matches!(a.outcome, ReplaceOutcome::Replaced) {
                "blocked"
            } else {
                "unfinished"
            };
            let _ = mt.unlink("/FRPLX.TXT", K);
        }

        // R12 — nametie: an in-place rename between the locate and the publish must make the swap answer Kept.
        let _ = mt.put_file(PATH, &old, K);
        let _ = mt.unlink("/FRPLN.TXT", K);
        wrhook::arm(src, wrhook::NONE, u32::MAX, Some(nametie_cb));
        let a = mt.replace(PATH, &new, K, ReplaceOpts::default());
        wrhook::disarm();
        let renamed = mt.read("/FRPLN.TXT", 0, 1 << 20).ok();
        let nametie = matches!(a.outcome, ReplaceOutcome::Kept(_)) && observe(src) == Err("absent") && renamed.as_deref() == Some(&old[..]);
        if let Ok(fs) = crate::fs::fat::mount_source(src) {
            let _ = fs.rename_entry(0, "FRPLN.TXT", LEAF);
        }

        // R12 — fence: a reader whose first attempt resolved the OLD entry, then the swap published and freed it, then the
        // freed clusters were overwritten: the fence must re-run it and return the NEW bytes.
        let _ = mt.put_file(PATH, &old, K);
        let mut attempts = 0u32;
        let fenced = super::seq_read(|| {
            attempts += 1;
            let fs = crate::fs::fat::mount_source(src).map_err(|_| crate::fs::vfs::VfsError::Backend("mount"))?;
            let (de, _, _) = fs.locate_in_dir(0, LEAF).map_err(|_| crate::fs::vfs::VfsError::NoSuchPath)?;
            let mut v = Vec::new();
            if attempts == 1 {
                let chain = fs.chain_clusters(de.first_cluster()).unwrap_or_default();
                let _ = mt.replace(PATH, &new, K, ReplaceOpts::default());
                let junk = alloc::vec![b'#'; chain.len() * 512];
                let _ = fs.write_span(&chain, 0, &junk);
                let _ = fs.read_span(&chain, 0, de.size as usize, &mut v);
                return Ok(v);
            }
            fs.read_at(de.first_cluster(), de.size, 0, &mut v, de.size as usize).map_err(|_| crate::fs::vfs::VfsError::Backend("read"))?;
            Ok(v)
        });
        let fence = fenced.as_deref() == Ok(&new[..]) && attempts >= 2;

        // R12 — xclaim: two writers on two CPUs claim and free 1-cluster chains; no cluster may be claimed twice.
        #[cfg_attr(not(target_arch = "x86_64"), allow(unused_mut))]
        let mut xclaim = "skip";
        #[cfg(target_arch = "x86_64")]
        if let Some(cpu) = other_cpu() {
            XC_DUP.store(0, Ordering::SeqCst);
            XC_CLAIMS.store(0, Ordering::SeqCst);
            XC_DONE.store(false, Ordering::SeqCst);
            XC_TOUCHED.lock().clear();
            crate::arch::sched::spawn("frpl-xclaim", xclaim_task, 0, cpu, crate::arch::sched::PRIO_NORMAL);
            xclaim_side(0);
            let t0 = crate::arch::ms();
            while !XC_DONE.load(Ordering::SeqCst) && crate::arch::ms().saturating_sub(t0) < 60_000 {
                crate::hlt();
            }
            if let Ok(fs) = crate::fs::fat::mount_source(src) {
                for &c in XC_TOUCHED.lock().iter() {
                    if (0..fs.num_fats()).any(|k| fs.fat_entry_copy(c, k).map_or(true, |e| e != 0)) {
                        XC_DUP.fetch_add(1, Ordering::SeqCst);
                    }
                }
            }
            xclaim = if XC_DONE.load(Ordering::SeqCst) && XC_DUP.load(Ordering::SeqCst) == 0 && XC_CLAIMS.load(Ordering::SeqCst) >= 400 { "ok" } else { "bad" };
        }

        // R12 — spacer: a first save whose spacer lands in another sector (slot 14 a live long-name component, slot 15
        // the 0x00 terminator, 512-byte clusters: the entry goes into a grown cluster) must answer Replaced, not dir-full.
        let mut spacer = false;
        if let Ok(fs) = crate::fs::fat::mount_source(src) {
            if let Some((_, _, ok)) = spacer_dir(&fs, "FRSPC") {
                let a = mt.replace("/FRSPC/FRPLS.TXT", &new, K, ReplaceOpts::default());
                spacer = ok && matches!(a.outcome, ReplaceOutcome::Replaced) && mt.read("/FRSPC/FRPLS.TXT", 0, 1 << 20).ok() == Some(new.clone());
            }
        }

        // R13 — stagechoice (PUBLISH USES THE STAGE'S CHOICE): the same first save, and after the stage's spacer write
        // an EARLIER slot (F00.TXT) is freed. The publish must use the slots the stage recorded and answer Replaced
        // there; a re-run of the choice would pick the freed slot and answer a false Kept(dir-full).
        let mut stagechoice = false;
        if let Ok(fs) = crate::fs::fat::mount_source(src) {
            if let Some((dc, l, ok)) = spacer_dir(&fs, "FRSCH") {
                let early = fs.locate_in_dir(dc, "F00.TXT").ok().filter(|&(_, el, _)| el == l).map(|(_, _, eo)| eo);
                if let Some(eo) = early {
                    SC_LBA.store(l, Ordering::SeqCst);
                    SC_SPACER.store(15 * 32, Ordering::SeqCst);
                    SC_EARLY.store(eo as u32, Ordering::SeqCst);
                    SC_DONE.store(0, Ordering::SeqCst);
                    wrhook::arm(src, wrhook::NONE, u32::MAX, Some(stagechoice_cb));
                    let a = mt.replace("/FRSCH/FRPLC.TXT", &new, K, ReplaceOpts::default());
                    wrhook::disarm();
                    let at_stage = fs.locate_in_dir(dc, "FRPLC.TXT").ok().is_some_and(|(_, sl, so)| sl != l && so == 0);
                    stagechoice = ok
                        && SC_DONE.load(Ordering::SeqCst) == 1
                        && matches!(a.outcome, ReplaceOutcome::Replaced)
                        && at_stage
                        && mt.read("/FRSCH/FRPLC.TXT", 0, 1 << 20).ok() == Some(new.clone());
                }
            }
        }

        // R14 — dirrace (two CPUs): a directory RMW on another CPU, holding the lock 200 ms between its read and its
        // write of the sector that holds FRPL.TXT, starts just before the publish. The publish must wait for it: the
        // answer Replaced, FRPL.TXT reads NEW, and FRPLR.TXT carries the racer's byte.
        #[cfg_attr(not(target_arch = "x86_64"), allow(unused_mut))]
        let mut dirrace = "nocpu";
        #[cfg(target_arch = "x86_64")]
        if let Some(cpu) = other_cpu() {
            let _ = mt.put_file(PATH, &old, K);
            let _ = mt.put_file("/FRPLR.TXT", b"racer", K);
            dirrace = "nosector";
            if let Ok(fs) = crate::fs::fat::mount_source(src) {
                if let (Ok((_, la, _)), Ok((_, lr, orr))) = (fs.locate_in_dir(0, LEAF), fs.locate_in_dir(0, "FRPLR.TXT")) {
                    if la == lr {
                        RACE_LBA.store(lr, Ordering::SeqCst);
                        RACE_OFF.store(orr as u32, Ordering::SeqCst);
                        RACE_GO.store(false, Ordering::SeqCst);
                        RACE_READ.store(false, Ordering::SeqCst);
                        RACE_DONE.store(false, Ordering::SeqCst);
                        RACE_NOREAD.store(0, Ordering::SeqCst);
                        crate::arch::sched::spawn("frpl-racer", racer_task, 0, cpu, crate::arch::sched::PRIO_NORMAL);
                        wrhook::arm_pre(Some(dirrace_pre));
                        let a = mt.replace(PATH, &new, K, ReplaceOpts::default());
                        wrhook::arm_pre(None);
                        let t0 = crate::arch::ms();
                        while !RACE_DONE.load(Ordering::SeqCst) && crate::arch::ms().saturating_sub(t0) < 10_000 {
                            crate::hlt();
                        }
                        let mut b = [0u8; SECTOR_SIZE];
                        let byte_ok = fs.rd_sector(lr, &mut b).is_ok() && b[orr + 22] as u32 == RACE_BYTE.load(Ordering::SeqCst);
                        dirrace = if RACE_NOREAD.load(Ordering::SeqCst) != 0 {
                            "noread"
                        } else if !matches!(a.outcome, ReplaceOutcome::Replaced) {
                            "lost-answer"
                        } else if observe(src).ok() != Some(new.clone()) {
                            "lost-entry"
                        } else if !byte_ok {
                            "lost-racer"
                        } else {
                            "ok"
                        };
                    }
                }
            }
            let _ = mt.unlink("/FRPLR.TXT", K);
        }

        // R14 — lostpub: a raw write (outside the lock) puts the pre-publish sector back right after the publish. The
        // read-back must keep the old chain: the answer Unsure, FRPL.TXT reads OLD whole, the new chain the only loss.
        let _ = mt.put_file(PATH, &old, K);
        let mut lostpub = "setup";
        if let Ok(fs) = crate::fs::fat::mount_source(src) {
            if let Ok((_, l, _)) = fs.locate_in_dir(0, LEAF) {
                let mut b = [0u8; SECTOR_SIZE];
                if fs.rd_sector(l, &mut b).is_ok() {
                    *LP_SEC.lock() = b;
                    LP_LBA.store(l, Ordering::SeqCst);
                    LP_DONE.store(0, Ordering::SeqCst);
                    let f0 = free_now(src);
                    wrhook::arm(src, wrhook::NONE, u32::MAX, Some(lostpub_cb));
                    let a = mt.replace(PATH, &new, K, ReplaceOpts::default());
                    wrhook::disarm();
                    let leaked = f0 - free_now(src);
                    let (seen, want) = (observe(src), cl(src, new.len()));
                    let file = match &seen { Ok(v) if *v == old => "old", Ok(v) if *v == new => "new", Ok(_) => "neither", Err(e) => *e };
                    serial_println!("[fatreplace] lostpub: outcome={:?} file={} leaked={} want={}", a.outcome, file, leaked, want);
                    lostpub = match (&a.outcome, file) {
                        _ if LP_DONE.load(Ordering::SeqCst) == 0 => "nocb",
                        (ReplaceOutcome::Unsure("publish-lost"), "old") if leaked == want => "ok",
                        (ReplaceOutcome::Unsure("publish-lost"), "old") => "count", // SR10505: the file is whole; the free count is not the leg's own
                        (_, "neither") => "file-lost",
                        (ReplaceOutcome::Replaced, "old" | "new") => "replaced",
                        (_, "old" | "new") => "bad",
                        (_, e) => e,
                    };
                }
            }
        }
        let _ = mt.unlink(PATH, K);

        // R14 — stalewriters: a directory write whose located facts went stale must answer Stale and write nothing.
        let mut stale_a = "setup";
        let mut stale_b = "setup";
        let mut stale_c = "setup";
        if let Ok(fs) = crate::fs::fat::mount_source(src) {
            // (a) the create slot write into a slot taken since the scan.
            let made = !crate::fs::fixture::taken_fat(&fs, 0, "FRSTW") && fs.create_dir(0, "FRSTW").is_ok();
            if let (true, Ok((d, _, _))) = (made, fs.locate_in_dir(0, "FRSTW")) {
                let dc = d.first_cluster();
                if let Ok((_, l, o)) = fs.create_in_dir(dc, "OCC.TXT", 0x20) {
                    let r = fs.create_slot_at(l, o, "NEW.TXT");
                    let occ = fs.locate_in_dir(dc, "OCC.TXT").ok().is_some_and(|(_, l2, o2)| l2 == l && o2 == o);
                    stale_a = match r {
                        Err(crate::fs::fat::FatError::Stale) if occ && fs.locate_in_dir(dc, "NEW.TXT").is_err() => "ok",
                        Ok(_) => "erased",
                        _ => "bad",
                    };
                }
            }
            // (b) a delete with the located (lba, off, name, first) after a swap published a new chain there; the old
            // chain is kept allocated through the case by the fixture's hold.
            let _ = mt.put_file(PATH, &old, K);
            if let Ok((de, l, o)) = fs.locate_in_dir(0, LEAF) {
                let first = de.first_cluster();
                if let Ok(Some((name, _))) = slot_read(&fs, l, o) {
                    wrhook::hold(l, o);
                    let a = mt.replace(PATH, &new, K, ReplaceOpts::default());
                    let held = wrhook::unhold();
                    let r = fs.delete_located_named(l, o, &name, first);
                    let old_live = fs.chain_clusters(first).is_ok();
                    stale_b = match r {
                        _ if !matches!(a.outcome, ReplaceOutcome::Replaced) || held != first => "setup",
                        Err(crate::fs::fat::FatError::Stale) if observe(src).ok() == Some(new.clone()) && old_live => "ok",
                        Ok(_) => "erased",
                        _ => "bad",
                    };
                    if held != 0 {
                        let _ = fs.free_chain(held);
                    }
                }
            }
            let _ = mt.unlink(PATH, K);
            // (c) move_entry whose source changed (raw) after its destination create: Stale, destination absent.
            let _ = mt.put_file("/FRMV.TXT", &old, K);
            let made = !crate::fs::fixture::taken_fat(&fs, 0, "FRSTM") && fs.create_dir(0, "FRSTM").is_ok();
            if let (true, Ok((d, _, _)), Ok((_, sl, so))) = (made, fs.locate_in_dir(0, "FRSTM"), fs.locate_in_dir(0, "FRMV.TXT")) {
                let dc = d.first_cluster();
                MV_DST.store(fs.cluster_lba(dc), Ordering::SeqCst);
                MV_LBA.store(sl, Ordering::SeqCst);
                MV_OFF.store(so as u32, Ordering::SeqCst);
                MV_DONE.store(0, Ordering::SeqCst);
                wrhook::arm(src, wrhook::NONE, u32::MAX, Some(move_cb));
                let r = fs.move_entry(0, "FRMV.TXT", dc, "FRMV.TXT");
                wrhook::disarm();
                let src_there = fs.locate_in_dir(0, "FRMV.TXT").ok().is_some_and(|(_, l2, o2)| l2 == sl && o2 == so);
                let dst_absent = fs.locate_in_dir(dc, "FRMV.TXT").is_err();
                stale_c = match r {
                    _ if MV_DONE.load(Ordering::SeqCst) == 0 => "nocb",
                    Err(crate::fs::fat::FatError::Stale) if src_there && dst_absent => "ok",
                    Ok(_) => "moved",
                    _ => "bad",
                };
                // put the source's size back (the raw bump) so the cleanup reads a whole file
                let mut b = [0u8; SECTOR_SIZE];
                if fs.rd_sector(sl, &mut b).is_ok() && src_there {
                    b[so + 28..so + 32].copy_from_slice(&(old.len() as u32).to_le_bytes());
                    let _ = fs.wr_sector(sl, &b);
                }
            }
            let _ = mt.unlink("/FRMV.TXT", K);
        }

        // R15 — MOVEWIN: see `movewin`.
        let (mw_same, mw_stub, mw_cross, mw_samefail, mw_retirefail, mw_sameafter) = movewin(src, &mt);
        let r2 = movewin_r2(src, &mt); // MOVEWIN R2 (SR10271): the resolve and W2's whole-entry copy

        // R14 — alias (D2): `Default` and `Usb` name one card on this lane: one volume slot.
        let alias = if crate::fs::fat::source_unit(BlockSource::Default) == Some(0) {
            if super::slot_of(BlockSource::Default) == super::slot_of(BlockSource::Usb) { "same" } else { "split" }
        } else {
            "n/a"
        };

        let _ = mt.unlink(PATH, K);

        let (rmix, dmix, rev, stale) = (R_MIX.load(Ordering::SeqCst), D_MIX.load(Ordering::SeqCst), REVERTS.load(Ordering::SeqCst), STALE_OK.load(Ordering::SeqCst));
        let pass = clean_ok
            && n > 0
            && p != u32::MAX
            && t.mixed == 0
            && rmix == 0
            && dmix == 0
            && rev == 0
            && stale == 1
            && clobbered == 0
            && rd_lost == 0
            && t.replaced > 0
            && t.kept > 0
            && create_clean_ok
            && c.mixed == 0
            && c.replaced > 0
            && c.kept > 0
            && contended == "blocked"
            && nametie
            && fence
            && xclaim == "ok"
            && spacer
            && stagechoice
            && dirrace == "ok"
            && lostpub == "ok"
            && stale_a == "ok"
            && stale_b == "ok"
            && stale_c == "ok"
            && claimf == "ok"
            && alias == "same"
            && mw_same == "one"
            && mw_stub == "withdrawn"
            && mw_cross == "dup"
            && mw_samefail == "withdrawn"
            && mw_retirefail == "withdrawn"
            && mw_sameafter == "dst"
            && r2 == ["one,nofree", "ok", "ok", "left", "same", "left", "one"]; // MOVEWIN R2: resolve, rorder, rskip, rcross, fields, rowmismatch, rdir. MOVEWIN: today's cross-sector state, asserted plainly until its design lands (QUEUE MOVEWIN)
        remove_own_dirs(&mt);
        serial_println!(
            ":: FATREPLACE: writes={} publish_at={} cases={} replaced={} kept={} unsure={} mixed={} reader_mixed={} desc_mixed={} desc_reverts={} stale_refused={} clobbered={} lost_clusters={} lost_max={} reader_leg_lost={} create_writes={} create_cases={} created={} create_kept={} create_unsure={} create_mixed={} create_lost={} contended={} nametie={} fence={} fence_attempts={} xclaim={} xclaim_claims={} xclaim_dup={} spacer={} stagechoice={} dirrace={} lostpub={} stalewriters={},{},{} claimfault={} alias={} movewin={},{},{},{},{},{} resolve={} rorder={} rskip={} rcross={} fields={} rowmismatch={} rdir={} barrier={} order={} src={} -> {} ::",
            n, p, t.cases, t.replaced, t.kept, t.unsure, t.mixed, rmix, dmix, rev, stale, clobbered, t.lost, t.lost_max, rd_lost, cn, c.cases, c.replaced, c.kept, c.unsure, c.mixed, c.lost, contended, nametie, fence, attempts, xclaim, XC_CLAIMS.load(Ordering::SeqCst), XC_DUP.load(Ordering::SeqCst), spacer, stagechoice, dirrace, lostpub, stale_a, stale_b, stale_c, claimf, alias, mw_same, mw_stub, mw_cross, mw_samefail, mw_retirefail, mw_sameafter, r2[0], r2[1], r2[2], r2[3], r2[4], r2[5], r2[6], barrier, order, src.name(),
            if pass { "PASS" } else { "FAIL" }
        );
        if let Some(b) = t.first_bad.or(c.first_bad) {
            serial_println!("[fatreplace] first bad case: {}", b);
        }
    }
}

// ───────────────────────────── the PEND paths (x86 internal SD card with `sdw`) ─────────────────────────────

/// `write_grow`'s deferred publish, conditional: compared at the defer (against the pending entry when it is
/// this slot's, else against the sector), and again when `pend_write_locked` writes it.
#[cfg(all(target_arch = "x86_64", feature = "sdhcblk", feature = "sdw"))]
pub(crate) fn pend_defer_if(fs: &FatFs, expect: u32, lba: u64, off: usize, first: u32, size: u32) -> Result<(), FatError> {
    fs.in_extent(lba, 1)?;
    super::with_dir_lock(|| pend_defer_if_locked(fs, expect, lba, off, first, size)) // R14: DIR outside PEND
}

/// [`pend_defer_if`]'s body; the directory lock is held.
#[cfg(all(target_arch = "x86_64", feature = "sdhcblk", feature = "sdw"))]
fn pend_defer_if_locked(fs: &FatFs, expect: u32, lba: u64, off: usize, first: u32, size: u32) -> Result<(), FatError> {
    super::pend_lock(true);
    // SAFETY: PEND_LOCK held.
    let slot = unsafe { &mut *super::PEND.0.get() };
    let disk_expect = match slot.as_ref() {
        Some(p) if p.lba == lba && p.off == off => {
            if p.first != expect {
                super::PEND_LOCK.store(false, Ordering::Release);
                stale_note(lba);
                return Err(FatError::Stale);
            }
            p.expect
        }
        _ => {
            if slot.is_some() {
                if let Err(e) = super::pend_write_locked() {
                    super::PEND_LOCK.store(false, Ordering::Release);
                    return Err(e); // the other file's entry is still owed: it is not lost for this one's
                }
            }
            let mut buf = [0u8; SECTOR_SIZE];
            if let Err(e) = super::read_sector(fs.source, lba, &mut buf) {
                super::PEND_LOCK.store(false, Ordering::Release);
                return Err(e);
            }
            if !slot_matches(&buf, off, None, expect, None) {
                super::PEND_LOCK.store(false, Ordering::Release);
                stale_note(lba);
                return Err(FatError::Stale);
            }
            Some(expect)
        }
    };
    // SAFETY: PEND_LOCK held.
    let slot = unsafe { &mut *super::PEND.0.get() };
    *slot = Some(super::PendDirent { source: fs.source, lba, off, first, size, expect: disk_expect });
    super::PEND_LBA.store(lba, Ordering::Relaxed);
    super::PEND_VALID.store(true, Ordering::Release);
    super::PEND_LOCK.store(false, Ordering::Release);
    Ok(())
}

#[cfg(all(target_arch = "x86_64", feature = "sdhcblk", feature = "sdw"))]
impl FatSwapVol<'_> {
    /// The swap's publish on the internal SD card: flush, then hold `PEND_LOCK` (bounded) across a raw
    /// read-compare-write, writing any entry deferred in between first, so no deferred RMW lands after it.
    fn publish_if_pend(&mut self, at: SlotAt, old: EntryFacts, first: u32, size: u32) -> Result<Publish, Fault<FatError>> {
        let fs = self.fs;
        super::flush_pending_dirent_by("replace");
        fs.in_extent(at.lba, 1).map_err(dev)?;
        super::with_dir_lock(|| self.publish_if_pend_locked(at, old, first, size)) // R14: DIR outside PEND
    }

    /// [`Self::publish_if_pend`]'s body; the directory lock is held.
    fn publish_if_pend_locked(&mut self, at: SlotAt, old: EntryFacts, first: u32, size: u32) -> Result<Publish, Fault<FatError>> {
        let fs = self.fs;
        let start = crate::arch::now_cycles();
        let budget = crate::arch::hw_wait_budget();
        while !super::pend_lock(false) {
            if crate::arch::now_cycles().wrapping_sub(start) >= budget {
                return Err(Fault::Busy);
            }
            core::hint::spin_loop();
        }
        let mut buf = [0u8; SECTOR_SIZE];
        let r = (|| -> Result<Result<(), EntryFacts>, FatError> {
            super::pend_write_locked()?;
            super::read_sector(fs.source, at.lba, &mut buf)?;
            if !slot_matches(&buf, at.off, Some(&at.name), old.first, Some(old.size)) {
                return Ok(Err(EntryFacts { first: slot_first(&buf, at.off), size: slot_size(&buf, at.off), is_file: slot_live_file(&buf, at.off) }));
            }
            slot_put(&mut buf, at.off, first, size);
            wrhook::publish_mark();
            let w = super::write_sector(fs.source, at.lba, &buf);
            FAT_SWAP_SEQ.fetch_add(2, Ordering::SeqCst);
            w?;
            Ok(Ok(()))
        })();
        super::PEND_LOCK.store(false, Ordering::Release);
        match r {
            Ok(Ok(())) => {
                self.published = true;
                Ok(Publish::Done)
            }
            Ok(Err(seen)) => Ok(Publish::Changed(seen)),
            Err(FatError::Busy) => Err(Fault::Busy),
            Err(e) => Err(dev(e)),
        }
    }
}

// ───────────────────────────── owner rows (aarch64, the EL0 FAT volume only) ─────────────────────────────

/// The owner-row hooks run only for the EL0 FAT volume, whose `(dir_lba, dir_off)` the rows are keyed by.
#[allow(unused_variables)]
pub(crate) fn acl_on(source: BlockSource) -> bool {
    #[cfg(all(target_arch = "aarch64", feature = "aarch64_el0"))]
    {
        source == BlockSource::Default
    }
    #[cfg(not(all(target_arch = "aarch64", feature = "aarch64_el0")))]
    {
        false
    }
}

/// Before a swap: the row's cluster corroboration to 0 (owner and grants unchanged). `false` = the write failed.
#[allow(unused_variables)]
pub(crate) fn acl_zero(source: BlockSource, lba: u64, off: usize, marked: bool) -> bool {
    #[cfg(all(target_arch = "aarch64", feature = "aarch64_el0"))]
    if acl_on(source) {
        return crate::arch::syscall::fat_replace_rekey(lba, off as u32, 0, false, marked);
    }
    true
}

/// After a swap: the row to `first`, only if it still holds the 0 the swap wrote (compare and write in one hold).
#[allow(unused_variables)]
pub(crate) fn acl_rekey(source: BlockSource, lba: u64, off: usize, first: u32, marked: bool) -> bool {
    #[cfg(all(target_arch = "aarch64", feature = "aarch64_el0"))]
    if acl_on(source) {
        return crate::arch::syscall::fat_replace_rekey(lba, off as u32, first, true, marked); // R14 (E): the result goes to the caller, which says a refusal
    }
    true
}

/// A mount-table delete of the file at the slot: its durable row cleared first (an owned file only). `false` = refuse.
#[allow(unused_variables)]
pub(crate) fn acl_clear(source: BlockSource, lba: u64, off: usize) -> bool {
    #[cfg(all(target_arch = "aarch64", feature = "aarch64_el0"))]
    if acl_on(source) {
        return crate::arch::syscall::fat_acl_clear(lba, off as u32);
    }
    true
}

/// Before a mount-table delete: who owns the slot (0 = no durable row). `acl_drop` takes it once the delete is done.
#[allow(unused_variables)]
pub(crate) fn acl_token(fs: &FatFs, source: BlockSource, lba: u64, off: usize) -> bool {
    #[cfg(all(target_arch = "aarch64", feature = "aarch64_el0"))]
    if acl_on(source) {
        return crate::arch::syscall::fat_acl_token(fs, lba, off as u32);
    }
    false
}

/// After the delete: the dead file's durable row goes. Cleared earlier, a delete that then failed left a living file with
/// no owner after the next boot. A cut between the two leaves a row whose name is gone: the rebuild skips it.
#[allow(unused_variables)]
pub(crate) fn acl_drop(source: BlockSource, lba: u64, off: usize, token: bool) {
    #[cfg(all(target_arch = "aarch64", feature = "aarch64_el0"))]
    if acl_on(source) && token && !crate::arch::syscall::fat_acl_drop(lba, off as u32) {
        serial_println!("[fat] unlink: the deleted file's owner row was not cleared {}:{}", lba, off);
    }
}

/// A mount-table in-place rename: the row's name refreshed (an owned file only).
#[allow(unused_variables)]
pub(crate) fn acl_rename(source: BlockSource, lba: u64, off: usize, new_name: &str) {
    #[cfg(all(target_arch = "aarch64", feature = "aarch64_el0"))]
    if acl_on(source) {
        let _ = crate::arch::syscall::fat_acl_rename(lba, off as u32, new_name);
    }
}

// ───────────────────────────── MOVEWIN R2 (SR10271): the owner row follows a relocated entry ─────────────────────────────

/// Copy the owner row from the old slot to the new one (aarch64 EL0 volume only; everywhere else `true`, no I/O).
/// `durable_name` = the rebuild's key for the new slot (`None` = this boot only). The old row is the caller's to clear.
#[allow(unused_variables)]
pub(crate) fn acl_move(source: BlockSource, old_lba: u64, old_off: usize, new_lba: u64, new_off: usize, durable_name: Option<&str>, first: u32, marked: bool) -> bool {
    #[cfg(all(target_arch = "aarch64", feature = "aarch64_el0"))]
    if acl_on(source) {
        return crate::arch::syscall::fat_acl_move(old_lba, old_off as u32, new_lba, new_off as u32, durable_name, first, marked);
    }
    true
}

/// MOVEWIN R2 (M4): the two slots' owner rows: 0 none, 1 only `a`, 2 only `b`, 3 equal, 4 different. Witness builds:
/// a pair armed by `fx_rows_differ` answers 4 (the x86 `rowmismatch` leg, which has no owner table).
#[allow(unused_variables)]
pub(crate) fn acl_rows(source: BlockSource, a: (u64, usize), b: (u64, usize)) -> u8 {
    #[cfg(feature = "witness")]
    {
        let k = ROWS_DIFFER.lock();
        if let Some(s) = *k {
            if s == a || s == b {
                return 4;
            }
        }
    }
    #[cfg(all(target_arch = "aarch64", feature = "aarch64_el0"))]
    if acl_on(source) {
        return crate::arch::syscall::fat_acl_rows(a.0, a.1 as u32, b.0, b.1 as u32);
    }
    0
}

/// Witness builds: make `acl_rows` answer "different" for any pair holding `slot` (`None` disarms).
#[cfg(feature = "witness")]
static ROWS_DIFFER: crate::sync::Mutex<Option<(u64, usize)>> = crate::sync::Mutex::new(None);
#[cfg(feature = "witness")]
pub(crate) fn fx_rows_differ(slot: Option<(u64, usize)>) {
    *ROWS_DIFFER.lock() = slot;
}

/// MOVEWIN R2: a live EL0 descriptor holds the slot (aarch64 EL0 volume only; asked under NAMESPACE).
#[allow(unused_variables)]
pub(crate) fn slot_open(source: BlockSource, lba: u64, off: usize) -> bool {
    #[cfg(all(target_arch = "aarch64", feature = "aarch64_el0"))]
    if acl_on(source) {
        return crate::arch::syscall::fat_slot_open(lba, off as u32);
    }
    false
}

/// MOVEWIN R2: is the slot a live entry (file or directory) naming `first`? `None` when the sector does not read.
pub(crate) fn slot_names(fs: &FatFs, lba: u64, off: usize, first: u32) -> Option<bool> {
    if off + 32 > SECTOR_SIZE {
        return None;
    }
    let mut buf = [0u8; SECTOR_SIZE];
    fs.rd_sector(lba, &mut buf).ok()?;
    Some(slot_entry_is(&buf, off, None, Some(first)))
}

/// MOVEWIN R2: the order of the resolve's steps per pair (`m` row copy, `e` 0xE5, `c` retired row clear), recorded in
/// witness builds for the x86 `rorder` leg (M-R4's red); nothing elsewhere.
pub(crate) mod rtrace {
    #[cfg(feature = "witness")]
    static STEPS: crate::sync::Mutex<alloc::vec::Vec<u8>> = crate::sync::Mutex::new(alloc::vec::Vec::new());
    #[cfg(feature = "witness")]
    pub fn step(c: u8) {
        let mut s = STEPS.lock();
        if s.len() < 256 {
            s.push(c);
        }
    }
    #[cfg(not(feature = "witness"))]
    #[inline(always)]
    pub fn step(_c: u8) {}
    /// Take (and clear) the recorded steps.
    #[cfg(feature = "witness")]
    pub fn take() -> alloc::vec::Vec<u8> {
        core::mem::take(&mut *STEPS.lock())
    }
}

// ══════════ BLKBUSY (LEDGER SR10274) — `tests blkbusy`: a ring-3 path syscall's body against a busy storage device ══════════
//
// TAIL-APPENDED, witness-only. Registered beside `tests replace` in `fat::probe_once` (the pass with a live FAT volume and a
// task stack; run there under tests-at-boot). The file `/BLKBUSY.TXT` holds 40 KiB of old bytes (over 64 clusters at spc=1,
// so the raised old-chain bound is exercised) on a mount table of the fixture's own over the global block device. x86 legs
// (6 CPUs on the lane): a HOLDER task takes the block loan and sheds it (`block::blkbusy_hold_loan`, the Z71 KAT shape) on
// one CPU; a CONTENDER task on another runs masked with a `ParkScope` open — the shape of an x86 `SYS_PATH_*` body — and
// calls the syscall's own body (`fs::pathauth::read_in` / `write_in`).
//   R  holder 300 ms; contender reads           -> the old bytes, no errno, waited >= 250 ms, PARK_WAITS moved
//   W  holder 300 ms; contender TRUNC 4 KiB     -> 4096, the new bytes, and the swap answered it (its own task's swaps = 1)
//   K  holder 300 ms, bound forced 50 ms        -> -EAGAIN, the old bytes. It shows: the bound spent answers -EAGAIN, and a
//      busy `stat` is not a missing file. It is refused at that `stat` (one sector, `read_sector`), so it reaches neither
//      the swap (leg P does) nor the run funnels `read_sectors` / `write_sectors` (leg A does)
//   P  no holder, bound forced 0, wrhook BUSY at the swap's publish write -> -EAGAIN, the old bytes
//   X1 holder 2 s; a KILLABLE contender holding the FAT volume slot parks; the fixture arms its kill once PARK_WAITS moves
//      -> reaped, then `vol_lock` at once, then no park slot names it
//   X2 as X1 with the witness hook "skip the kill probe once": the scheduler reaps the parker where it sleeps, holding the
//      slot, so only the reap backstop (`reap_killed`'s two calls) gives it back
// Each leg owns its cell and names the wait that expired (READSIDE12); the two CPUs are ones that dispatch a task now.
// Every arch, leg A: the caller holds the loan; a masked `FatBackend::read` -> -EAGAIN (never -EIO);
// the prefs half is `tests prefsbusy` (prefs.rs). Then `block::busy_census()`. RAII restores the forced bound and the wrhook state.
#[cfg(feature = "witness")]
pub mod blkbusy_fixture {
    use crate::fs::fat::BlockSource;
    use crate::fs::vfs::{FatBackend, MountTable, KERNEL_PRINCIPAL};
    use alloc::boxed::Box;
    use alloc::vec::Vec;
    #[cfg(target_arch = "x86_64")]
    use core::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, AtomicU8, Ordering};

    const PATH: &str = "/BLKBUSY.TXT";
    const K: &str = KERNEL_PRINCIPAL;

    fn old_bytes() -> Vec<u8> {
        (0..40 * 1024u32).map(|i| b'a' + (i % 23) as u8).collect()
    }
    #[cfg(target_arch = "x86_64")]
    fn new_bytes() -> Vec<u8> {
        (0..4096u32).map(|i| b'A' + (i % 19) as u8).collect()
    }

    fn table() -> MountTable {
        let mut t = MountTable::new();
        t.mount("/", Box::new(FatBackend::new_source("blkb", K, true, BlockSource::Default)));
        t
    }

    /// The file's bytes now, read unmasked with no scope (after the holder is done).
    fn file_now() -> Option<Vec<u8>> {
        table().read(PATH, 0, 1 << 20).ok()
    }

    fn reset_old(mt: &MountTable) -> bool {
        let old = old_bytes();
        mt.put_file(PATH, &old, K).is_ok() && file_now().as_deref() == Some(&old[..])
    }

    #[cfg(target_arch = "x86_64")]
    const LEG_R: usize = 0;
    #[cfg(target_arch = "x86_64")]
    const LEG_W: usize = 1;
    #[cfg(target_arch = "x86_64")]
    const LEG_K: usize = 2;
    #[cfg(target_arch = "x86_64")]
    const LEG_P: usize = 3;
    #[cfg(target_arch = "x86_64")]
    const LEG_X: usize = 4;

    /// READSIDE12 (SR10256, BLKBUSYFX-LATELEG): ONE leg's cell, shared by its holder, its contender and the leg itself, never by two
    /// legs. (The legs shared one set of statics: a contender first dispatched after leg R's 15 s wrote R's answer into leg W's.)
    #[cfg(target_arch = "x86_64")]
    struct LegCell {
        leg: usize,
        hold_ms: u64,
        /// The contender: 0 spawned, 1 running, 2 given up by the leg before it ran (it then touches nothing).
        ran: AtomicU8,
        /// The leg gave its holder up before it ran.
        no_hold: AtomicBool,
        /// `blkbusy_hold_loan`'s word: 0 not yet, 1 held, 2 put back, 9 never taken.
        held: AtomicU8,
        done: AtomicBool,
        res: AtomicI64,
        waited: AtomicU64,
        bytes_ok: AtomicBool,
        owned: AtomicBool,
        tid: AtomicU64,
    }

    /// A leg's answer; `why` is empty when the contender answered, else the wait that expired.
    #[cfg(target_arch = "x86_64")]
    struct Ans {
        why: &'static str,
        res: i64,
        waited: u64,
        bytes_ok: bool,
        owned: bool,
    }

    #[cfg(target_arch = "x86_64")]
    impl Ans {
        fn none(why: &'static str) -> Ans {
            Ans { why, res: i64::MIN, waited: 0, bytes_ok: false, owned: false }
        }
        /// `ok(` or `FAIL(why=<wait> `: the leg's word, naming its own expired wait.
        fn word(&self, ok: bool) -> alloc::string::String {
            match (ok, self.why) {
                (true, _) => alloc::string::String::from("ok("),
                (false, "") => alloc::string::String::from("FAIL("),
                (false, w) => alloc::format!("FAIL(why={} ", w),
            }
        }
    }

    /// A contender that ran and did not answer is still live: it may yet write the file, so no later leg starts.
    #[cfg(target_arch = "x86_64")]
    static LIVE: AtomicBool = AtomicBool::new(false);

    #[cfg(target_arch = "x86_64")]
    fn cell_of(arg: usize) -> alloc::sync::Arc<LegCell> {
        // SAFETY: `arg` is the `Arc::into_raw` `cell_arg` made for exactly this one task.
        unsafe { alloc::sync::Arc::from_raw(arg as *const LegCell) }
    }
    #[cfg(target_arch = "x86_64")]
    fn cell_arg(c: &alloc::sync::Arc<LegCell>) -> usize {
        alloc::sync::Arc::into_raw(c.clone()) as usize
    }

    #[cfg(target_arch = "x86_64")]
    fn holder_task(arg: usize) {
        let c = cell_of(arg);
        if !c.no_hold.load(Ordering::Acquire) {
            crate::drivers::block::blkbusy_hold_loan(c.hold_ms, &c.held);
        }
    }

    /// The contender: masked, a `ParkScope` open (an x86 path syscall's shape), the syscall's own body on the fixture's table.
    /// It is on its CPU before the holder takes the loan, so its wait is the hold and not its own dispatch. Leg X also holds the
    /// FAT volume slot across the call (the parker holds `VolGuard`), then sleeps until it is reaped (its cell is not freed).
    #[cfg(target_arch = "x86_64")]
    fn contender_task(arg: usize) {
        let c = cell_of(arg);
        c.tid.store(crate::arch::sched::current_id().unwrap_or(0), Ordering::SeqCst);
        if c.ran.compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire).is_err() {
            return; // the leg is over: read nothing, write nothing
        }
        if c.hold_ms > 0 && (!wait_until(10_000, || c.held.load(Ordering::Acquire) != 0) || c.held.load(Ordering::Acquire) == 9) {
            c.done.store(true, Ordering::SeqCst);
            return; // no holder: the leg says so from `held`
        }
        let leg = c.leg;
        if leg == LEG_W {
            crate::drivers::block::trunc_swaps_watch_me();
        }
        let mt = table();
        crate::arch::without_interrupts(|| {
            let scope = crate::drivers::block::ParkScope::open();
            let _g = if leg == LEG_X { super::vol_lock("blkbusy-xc", BlockSource::Default) } else { None };
            let r = if leg == LEG_R {
                match crate::fs::pathauth::read_in(&mt, PATH, 0, 0, 64 * 1024, K) {
                    Ok((v, _)) => {
                        c.bytes_ok.store(v == old_bytes(), Ordering::SeqCst);
                        v.len() as i64
                    }
                    Err(e) => e,
                }
            } else {
                crate::fs::pathauth::write_in(&mt, PATH, una_abi::PATH_W_TRUNC, 0, &new_bytes(), K)
            };
            c.waited.store(scope.waited_ms(), Ordering::SeqCst);
            c.owned.store(scope.owns(), Ordering::SeqCst);
            c.res.store(r, Ordering::SeqCst);
        });
        c.done.store(true, Ordering::SeqCst);
        if leg == LEG_X {
            loop {
                crate::arch::sched::sleep_ms(20); // a kill boundary: the PARK_SLEEP arm reaps it here
            }
        }
    }

    #[cfg(target_arch = "x86_64")]
    static CPU_RAN: AtomicU64 = AtomicU64::new(0);
    #[cfg(target_arch = "x86_64")]
    fn cpu_task(cpu: usize) {
        CPU_RAN.fetch_or(1 << (cpu & 63), Ordering::AcqRel);
    }

    /// Two CPUs other than this one that DISPATCH a task now (a cooperative ring-3 demo can hold a CPU for 40 s: LATE11, c2), and
    /// how many were asked and answered in 3 s. `Err(true)` = fewer than three online, `Err(false)` = online but not dispatching.
    #[cfg(target_arch = "x86_64")]
    fn two_cpus() -> Result<(usize, usize), bool> {
        let me = crate::arch::percpu::this_cpu().cpu_index as usize;
        let v: Vec<usize> = crate::arch::smp::online_aps().into_iter().filter(|&c| c != me).collect();
        if v.len() < 2 {
            return Err(true);
        }
        CPU_RAN.store(0, Ordering::SeqCst);
        for &c in &v {
            crate::arch::sched::spawn("blkb-cpu", cpu_task, c, c, crate::arch::sched::PRIO_NORMAL);
        }
        let all = v.iter().fold(0u64, |m, &c| m | 1 << (c & 63));
        let _ = wait_until(3_000, || CPU_RAN.load(Ordering::Acquire) & all == all);
        let ran = CPU_RAN.load(Ordering::Acquire);
        let live: Vec<usize> = v.iter().copied().filter(|&c| ran & (1 << (c & 63)) != 0).collect();
        if live.len() < v.len() {
            serial_println!("[blkbusy-fx] cpus asked={} dispatching={:?} (the others ran nothing for 3 s)", v.len(), live);
        }
        if live.len() >= 2 { Ok((live[0], live[1])) } else { Err(false) }
    }

    #[cfg(target_arch = "x86_64")]
    fn wait_until(ms: u64, f: impl Fn() -> bool) -> bool {
        let t0 = crate::arch::ms();
        while !f() {
            if crate::arch::ms().saturating_sub(t0) >= ms {
                return false;
            }
            crate::hlt();
        }
        true
    }

    /// Start one leg on a cell of its own: the contender first (on its CPU), then the holder (`hold_ms` = 0 runs none), then the
    /// loan taken. `Err` = the wait that expired; the contender given up before it ran does nothing when it is dispatched later.
    #[cfg(target_arch = "x86_64")]
    fn leg(cpus: (usize, usize), leg: usize, hold_ms: u64, kill: Option<alloc::sync::Arc<crate::arch::sched::KillSwitch>>) -> Result<alloc::sync::Arc<LegCell>, &'static str> {
        if LIVE.load(Ordering::Acquire) {
            return Err("not-started:an-earlier-contender-is-live");
        }
        let c = alloc::sync::Arc::new(LegCell {
            leg,
            hold_ms,
            ran: AtomicU8::new(0),
            no_hold: AtomicBool::new(false),
            held: AtomicU8::new(0),
            done: AtomicBool::new(false),
            res: AtomicI64::new(i64::MIN),
            waited: AtomicU64::new(0),
            bytes_ok: AtomicBool::new(false),
            owned: AtomicBool::new(false),
            tid: AtomicU64::new(0),
        });
        let k = kill.unwrap_or_else(|| alloc::sync::Arc::new(crate::arch::sched::KillSwitch::new()));
        crate::arch::sched::spawn_stack_killable("blkb-contend", contender_task, cell_arg(&c), cpus.1, crate::arch::sched::PRIO_NORMAL, 64 * 1024, k);
        if !wait_until(15_000, || c.ran.load(Ordering::Acquire) != 0) && c.ran.compare_exchange(0, 2, Ordering::AcqRel, Ordering::Acquire).is_ok() {
            return Err("contender-not-dispatched-15s");
        }
        if hold_ms > 0 {
            crate::arch::sched::spawn("blkb-hold", holder_task, cell_arg(&c), cpus.0, crate::arch::sched::PRIO_NORMAL);
            let took = wait_until(5_000, || c.held.load(Ordering::Acquire) != 0);
            if !took || c.held.load(Ordering::Acquire) == 9 {
                c.no_hold.store(true, Ordering::Release);
                if !wait_until(15_000, || c.done.load(Ordering::Acquire)) {
                    LIVE.store(true, Ordering::Release);
                }
                return Err(if took { "holder-refused-the-loan" } else { "holder-no-loan-5s" });
            }
        }
        Ok(c)
    }

    /// The contender's answer once it is done (bounded), then the holder's return (bounded).
    #[cfg(target_arch = "x86_64")]
    fn finish(c: Result<alloc::sync::Arc<LegCell>, &'static str>) -> Ans {
        let c = match c {
            Ok(c) => c,
            Err(why) => return Ans::none(why),
        };
        let done = wait_until(15_000, || c.done.load(Ordering::Acquire));
        let back = c.hold_ms == 0 || wait_until(15_000, || c.held.load(Ordering::Acquire) >= 2);
        if !done {
            LIVE.store(true, Ordering::Release);
            return Ans::none("contender-ran-no-answer-15s"); // THIS is a park that did not come back
        }
        Ans {
            why: if back { "" } else { "holder-kept-the-loan-15s" },
            res: c.res.load(Ordering::SeqCst),
            waited: c.waited.load(Ordering::SeqCst),
            bytes_ok: c.bytes_ok.load(Ordering::SeqCst),
            owned: c.owned.load(Ordering::SeqCst),
        }
    }

    /// Leg X (`skip` = X2: the probe skipped once). PASS = reaped, then `vol_lock` at once, then no park slot names the tid.
    #[cfg(target_arch = "x86_64")]
    fn leg_x(mt: &MountTable, cpus: (usize, usize), skip: bool) -> (bool, alloc::string::String) {
        use crate::drivers::block::busy_counts;
        if !reset_old(mt) {
            return (false, alloc::string::String::from("reset"));
        }
        let kill = alloc::sync::Arc::new(crate::arch::sched::KillSwitch::new());
        let w0 = busy_counts().0;
        let c = match leg(cpus, LEG_X, 2_000, Some(kill.clone())) {
            Ok(c) => c,
            Err(why) => return (false, alloc::format!("why={}", why)),
        };
        let parked = wait_until(5_000, || busy_counts().0 > w0);
        crate::drivers::block::park_skip_probe_once(skip);
        kill.request();
        let reaped = wait_until(10_000, || kill.is_reaped());
        crate::drivers::block::park_skip_probe_once(false);
        let tid = c.tid.load(Ordering::SeqCst);
        let t0 = crate::arch::ms();
        let g = super::vol_lock("blkbusy-x", BlockSource::Default);
        let lock_ms = crate::arch::ms().saturating_sub(t0);
        let got = g.is_some();
        drop(g);
        let slot_named = crate::drivers::block::park_slot_names(tid);
        let _ = wait_until(15_000, || c.held.load(Ordering::Acquire) >= 2);
        if !reaped {
            LIVE.store(true, Ordering::Release);
        }
        let unwound = c.done.load(Ordering::SeqCst);
        let old_kept = file_now().as_deref() == Some(&old_bytes()[..]);
        let ok = parked && reaped && got && lock_ms < 1_000 && !slot_named && old_kept;
        (
            ok,
            alloc::format!(
                "parked={} reaped={} vol_lock={}({}ms) slot_named={} unwound={} old_kept={}",
                parked, reaped, got, lock_ms, slot_named, unwound, old_kept
            ),
        )
    }

    pub fn run() {
        let src = BlockSource::Default;
        if crate::fs::fat::mount_source(src).is_err() {
            serial_println!(":: BLKBUSY-FX: no FAT volume on the global block device -> SKIP ::");
            crate::drivers::block::busy_census();
            return;
        }
        if let Some(why) = crate::fs::bootfat::unchosen_veto(src) {
            return serial_println!(":: BLKBUSY-FX: -> SKIP reason={} ::", why); // SR10494: the rule, not a fault
        }
        let mt = table();
        if crate::fs::fixture::taken(&mt, PATH) {
            serial_println!(":: BLKBUSY-FX: {} exists or could not be checked, left as it is -> SKIP ::", PATH); // FIXTURESAFE (SR10275)
            return;
        }
        let old = old_bytes();
        let mut fail = false;
        let mut skip = cfg!(not(target_arch = "x86_64")); // a leg that did not run: the verdict is SKIP, never PASS (READSIDE10)

        // Leg A (every arch): the caller holds the loan; a masked read is refused busy (prefs' strict read: `tests prefsbusy`, prefs.rs).
        let a = if !reset_old(&mt) {
            fail = true;
            alloc::string::String::from("reset")
        } else {
            let mut e = 0i64;
            // The run funnels (`read_sectors` / `write_sectors`) on the file's first two data sectors: unheld they read; held,
            // the run is refused at its FIRST chunk and must answer Busy (the fold `read_sector` alone never exercises).
            let run_at = crate::fs::fat::mount_source(src).ok().and_then(|fs| fs.locate_in_dir(0, "BLKBUSY.TXT").ok().map(|(de, _, _)| fs.cluster_lba(de.first_cluster())));
            let mut run_buf = alloc::vec![0u8; 2 * super::SECTOR_SIZE];
            let run_ok = run_at.is_some_and(|lba| crate::fs::fat::read_sectors(src, lba, &mut run_buf).is_ok() && run_buf[..] == old[..run_buf.len()]);
            let (mut run_r, mut run_w) = ("unrun", "unrun");
            let name = |r: Result<(), crate::fs::fat::FatError>| match r {
                Ok(()) => "ok",
                Err(crate::fs::fat::FatError::Busy) => "busy",
                Err(crate::fs::fat::FatError::Io) => "io",
                Err(_) => "other",
            };
            let taken = crate::drivers::block::blkbusy_with_loan(|| {
                crate::arch::without_interrupts(|| {
                    if let (true, Some(lba)) = (run_ok, run_at) {
                        let mut scratch = alloc::vec![0u8; 2 * super::SECTOR_SIZE];
                        run_r = name(crate::fs::fat::read_sectors(src, lba, &mut scratch));
                        run_w = name(crate::fs::fat::write_sectors(src, lba, &run_buf)); // the sectors' own bytes: a write that lands changes nothing
                    }
                    e = match table().read(PATH, 0, 1 << 20) {
                        Ok(_) => 0,
                        Err(err) => crate::fs::attrsys::errno_of(&err),
                    };
                });
            });
            let ok = taken && e == una_abi::EAGAIN && run_r == "busy" && run_w == "busy" && file_now().as_deref() == Some(&old[..]);
            fail |= !ok;
            alloc::format!("{}(errno={} run_read={} run_write={} loan={})", if ok { "ok" } else { "FAIL" }, e, run_r, run_w, taken)
        };

        #[cfg(target_arch = "x86_64")]
        let x86 = {
            use crate::drivers::block::{busy_counts, trunc_swaps_taken, ParkForce};
            let new = new_bytes();
            match two_cpus() {
                Err(false) => { fail = true; alloc::string::String::from("R..X2=FAIL(why=fewer-than-2-cpus-dispatch-in-3s)") }
                Err(true) => { skip = true; alloc::string::String::from("R=skip W=skip K=skip P=skip X1=skip X2=skip (fewer than 3 CPUs)") }
                Ok(cpus) => {
                    // R: a read parks behind a 300 ms holder.
                    let r = if !reset_old(&mt) {
                        fail = true;
                        alloc::string::String::from("FAIL(reset)")
                    } else {
                        let w0 = busy_counts().0;
                        let a = finish(leg(cpus, LEG_R, 300, None));
                        let ok = a.why.is_empty() && a.res == old.len() as i64 && a.bytes_ok && a.owned && a.waited >= 250 && busy_counts().0 > w0;
                        fail |= !ok;
                        alloc::format!("{}res={} waited_ms={} scope={})", a.word(ok), a.res, a.waited, a.owned)
                    };
                    // W: a TRUNC parks, then the swap answers it.
                    let w = if !reset_old(&mt) {
                        fail = true;
                        alloc::string::String::from("FAIL(reset)")
                    } else {
                        let a = finish(leg(cpus, LEG_W, 300, None));
                        let swaps = trunc_swaps_taken();
                        let ok = a.why.is_empty() && a.res == 4096 && file_now().as_deref() == Some(&new[..]) && swaps == 1;
                        fail |= !ok;
                        alloc::format!("{}res={} waited_ms={} swaps={})", a.word(ok), a.res, a.waited, swaps)
                    };
                    // K: the bound forced to 50 ms behind a 300 ms holder; refused at the TRUNC's `stat`, before the swap.
                    let k = if !reset_old(&mt) {
                        fail = true;
                        alloc::string::String::from("FAIL(reset)")
                    } else {
                        let a = {
                            let _f = ParkForce::set(50);
                            finish(leg(cpus, LEG_K, 300, None))
                        };
                        let kept = file_now().as_deref() == Some(&old[..]);
                        let ok = a.why.is_empty() && a.res == una_abi::EAGAIN && kept;
                        fail |= !ok;
                        alloc::format!("{}res={} old_kept={})", a.word(ok), a.res, kept)
                    };
                    // P: no holder; wrhook Busy at the swap's publish write, the bound forced to 0.
                    let p = if !reset_old(&mt) {
                        fail = true;
                        alloc::string::String::from("FAIL(reset)")
                    } else {
                        super::wrhook::arm(src, super::wrhook::NONE, u32::MAX, None);
                        let _ = mt.replace(PATH, &new, K, crate::fs::vfs::ReplaceOpts::default());
                        let _ = super::wrhook::disarm();
                        let at = super::wrhook::publish_at();
                        if !reset_old(&mt) {
                            fail = true;
                            alloc::string::String::from("FAIL(reset2)")
                        } else {
                            struct FxOff;
                            impl Drop for FxOff {
                                fn drop(&mut self) {
                                    let _ = super::wrhook::disarm();
                                }
                            }
                            let a = {
                                let _f = ParkForce::set(0);
                                super::wrhook::arm(src, super::wrhook::BUSY, at, None);
                                let _x = FxOff;
                                finish(leg(cpus, LEG_P, 0, None))
                            };
                            let kept = file_now().as_deref() == Some(&old[..]);
                            let ok = a.why.is_empty() && a.res == una_abi::EAGAIN && kept;
                            fail |= !ok;
                            alloc::format!("{}res={} publish_at={} old_kept={})", a.word(ok), a.res, at, kept)
                        }
                    };
                    let (x1ok, x1) = leg_x(&mt, cpus, false);
                    let (x2ok, x2) = leg_x(&mt, cpus, true);
                    fail |= !x1ok || !x2ok;
                    alloc::format!(
                        "R={} W={} K={} P={} X1={}({}) X2={}({})",
                        r, w, k, p, if x1ok { "ok" } else { "FAIL" }, x1, if x2ok { "ok" } else { "FAIL" }, x2
                    )
                }
            }
        };
        #[cfg(not(target_arch = "x86_64"))]
        let x86 = alloc::string::String::from("R..X2=skip (aarch64 never parks: PARK-ARM)");

        let _ = mt.unlink(PATH, K);
        serial_println!(":: BLKBUSY-FX: A={} {} -> {} ::", a, x86, if fail { "FAIL" } else if skip { "SKIP" } else { "PASS" });
        crate::drivers::block::busy_census();
    }
}

// JOINHOOK (SR10296): fixtures of other owners that need the live FAT volume (`tests trashwrite`, `tests prefsbusy`). They
// are held until `fat::probe_once` has the volume, then registered after `replace` and `blkbusy`; a later one registers at once.
#[cfg(feature = "witness")]
static VOLUME_FIXTURES: crate::sync::Mutex<(bool, alloc::vec::Vec<(&'static str, fn())>)> = crate::sync::Mutex::new((false, alloc::vec::Vec::new()));

#[cfg(feature = "witness")]
pub fn on_volume(name: &'static str, f: fn()) {
    {
        let mut g = VOLUME_FIXTURES.lock();
        if !g.0 {
            g.1.push((name, f));
            return;
        }
    }
    crate::tests::register(name, f);
}

#[cfg(feature = "witness")]
pub fn volume_up() {
    let held = {
        let mut g = VOLUME_FIXTURES.lock();
        g.0 = true;
        core::mem::take(&mut g.1)
    };
    for (name, f) in held {
        crate::tests::register(name, f);
    }
}

// ── MASKEDBIND x FATREPLACE (SR10299, SR10253) — TAIL-APPENDED: on the EL0 volume the owner rows in RAM are a cache of the
// stored ones, and a file's own mark says that it has one. Whoever moves, empties or replaces a slot asks for its row first. ──

/// The file at the slot, before its entry is changed (NAMESPACE held): `None` = no owner row, `Some(true)` = the file carries
/// the owned mark, `Some(false)` = a row of this boot only. The row of a marked file is in RAM afterwards unless it is lost or
/// names an owner this system does not know. `Err` = it cannot be told now: nothing may be changed.
pub(crate) fn acl_load(fs: &FatFs, source: BlockSource, lba: u64, off: usize, first: u32) -> Result<Option<bool>, i64> {
    #[cfg(all(target_arch = "aarch64", feature = "aarch64_el0"))]
    if acl_on(source) {
        return crate::arch::syscall::fat_row_load(fs, lba, off, first);
    }
    let _ = (fs, source, lba, off, first);
    Ok(None)
}

/// The name at the slot is gone (NAMESPACE still held): its row in RAM goes with it, so a file made in the slot later does not
/// meet it. The stored row goes after the hold ([`acl_drop`]).
pub(crate) fn acl_gone(source: BlockSource, lba: u64, off: usize) {
    #[cfg(all(target_arch = "aarch64", feature = "aarch64_el0"))]
    if acl_on(source) {
        crate::arch::syscall::fat_row_gone(lba, off as u32);
    }
    let _ = (source, lba, off);
}

/// The stored row stops naming the file's old first cluster, before the file does (a truncate to nothing).
pub(crate) fn acl_emptied(fs: &FatFs, source: BlockSource, lba: u64, off: usize) -> Result<(), i64> {
    #[cfg(all(target_arch = "aarch64", feature = "aarch64_el0"))]
    if acl_on(source) {
        return crate::arch::syscall::owned_emptied(fs, lba, off);
    }
    let _ = (fs, source, lba, off);
    Ok(())
}

/// NATIVEFILE: a cut file's entry was written and its clusters are about to be freed: a reader that resolved the longer file reads
/// again ([`seq_read`]).
pub(crate) fn seq_moved() {
    FAT_SWAP_SEQ.fetch_add(2, Ordering::SeqCst);
}

/// NATIVEFILE: what `nameover` asks of the disk: [`barrier_of`] in this volume's own errors.
pub(super) fn barrier(source: BlockSource, since: u32, landed: bool) -> Result<(), FatError> {
    barrier_of(source, since, landed).map_err(|e| if matches!(e, Fault::Busy) { FatError::Busy } else { FatError::Io })
}

/// `block::losses` of the disk under `source` now.
pub(super) fn losses(source: BlockSource) -> u32 {
    crate::drivers::block::losses(super::handle_of(source))
}
