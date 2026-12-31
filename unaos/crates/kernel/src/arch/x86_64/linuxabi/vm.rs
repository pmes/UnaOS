// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — driver
//!
//! SELFBUILD3 (B353) — lazy memory for the Linux ABI shim: mapped RANGES (VMAs) instead of eagerly allocated pages.
//!
//! * `mmap` records a [`Vma`] and allocates nothing. A ring-3 touch of an unbacked page takes the #PF path
//!   (`interrupts.rs::page_fault_handler` → [`fault`]), which allocates ONE frame, fills it (zero for anonymous memory; the
//!   file's bytes at `foff` for a file mapping, read through the VFS — UnaFS or FAT, and so through the block cache under
//!   them) and installs the PTE with the VMA's permissions. A kernel-side `copy_in`/`copy_out` to an unbacked page populates
//!   it the same way ([`AddrSpace::fault_in`]), so a `read()` into a fresh anonymous buffer works.
//! * `MAP_SHARED` file pages are written back (dirty PTEs only, clamped to the file's size) on `msync`, `munmap`, `execve`
//!   and process exit (`AddrSpace::free_frames`). `MAP_PRIVATE` file pages are private copies, never written back.
//! * `PROT_NONE` is real: an unbacked page in a PROT_NONE VMA is refused at fault time, a resident page is kept as a
//!   NOT-present leaf carrying its frame and [`SWN`] (an OS-available bit) so its contents survive `mprotect` back.
//! * `brk` is a lazy anonymous VMA from `BRK_BASE` (up to `MMAP_BASE`, 1008 MiB); the main stack is 128 eager pages under
//!   `STACK_TOP` plus a lazy VMA down to [`STACK_LAZY_LO`] (8 MiB in all); `mmap` is first-fit over two windows — the
//!   original [`super::MMAP_BASE`]..[`super::MMAP_LIMIT`] (768 MiB) and [`MMAP2_BASE`]..[`MMAP2_LIMIT`] (448 GiB, above
//!   the stack and the signal trampoline) — so `munmap`'d address space is reused and nothing collides with the ELF
//!   window (which stays below 64 MiB in PML4[0] since WINDOW2, never handed to `mmap`; a static-PIE sits at `elf::PIE_BASE`).
//! * The per-process cap is a budget on RESIDENT pages: `HEAP_SHARE` (the old 96 MiB cap, served from the kernel heap as
//!   before) plus every frame of the machine's Usable RAM above 16 MiB outside the heap window that the identity map
//!   reaches (the user frame POOL, [`pool_alloc`]). A refusal prints `[linuxabi] resident limit: …` with both numbers.
//!
//! What this is NOT (owed): a shared page cache (a MAP_SHARED page and `read()` of the same file are coherent only after
//! `msync`/`munmap`); MAP_SHARED across `fork` (the child gets a copy, as LINUXABI2's eager fork always did); SIGBUS past
//! EOF (pages wholly beyond EOF read as zeroes); lazy `execve` images (the ELF is still read whole and mapped eagerly).

use alloc::string::String;
use alloc::vec::Vec;
use crate::fs::{diskwait::Wait, vfs::is_busy};
use core::cell::Cell;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use super::filewait::Miss;
use super::{memory, AddrSpace, LinuxProc, ADDR, BRK_BASE, CANON_MAX, MMAP_BASE, MMAP_LIMIT, NX, OWN, P, PAGE, PS, STACK_PAGES, STACK_TOP, U, W};

/// Second mmap window: above the stack (`STACK_TOP`) and the signal trampoline page, inside PML4[2] (never inherited).
pub const MMAP2_BASE: u64 = 0x0000_0101_0000_0000;
pub const MMAP2_LIMIT: u64 = 0x0000_017F_0000_0000;
/// The main stack: 8 MiB, of which the top `STACK_PAGES` are mapped eagerly by the loader and the rest fault in.
pub const STACK_LAZY_LO: u64 = STACK_TOP - (8 << 20);
/// On a machine without a frame pool, the pages of a process that may come from the kernel heap (96 MiB). With a pool none does.
const HEAP_SHARE: usize = 24576;
/// The kernel heap is left this much by whatever a Linux program makes the kernel keep: asked before each thing that lasts.
const HEAP_FLOOR: usize = 32 << 20;
/// The most ranges a process may have (Linux's `max_map_count`).
const VMAS_MOST: usize = 65_530;
/// OS-available PTE bit 9: "resident but PROT_NONE" (the leaf is NOT present; its frame address is kept).
pub const SWN: u64 = 1 << 9;
const DIRTY: u64 = 1 << 6;

const ENOMEM: i64 = 12;
const EBADF: i64 = 9;
const EACCES: i64 = 13;
const EFAULT: i64 = 14;
const EEXIST: i64 = 17;
const EINVAL: i64 = 22;
const EINTR: i64 = 4;
const ENODEV: i64 = 19;
const EIO: i64 = 5;
const EAGAIN: i64 = 11;

// ---- counters (the `tests selfbuild3` kernel line) ----
pub static PEAK_RESIDENT: AtomicU64 = AtomicU64::new(0);
/// The most entries a process's range list had.
pub static VMAS_PEAK: AtomicU64 = AtomicU64::new(0);
pub static FAULTS_ANON: AtomicU64 = AtomicU64::new(0);
pub static FAULTS_FILE: AtomicU64 = AtomicU64::new(0);
pub static WRITEBACK_PAGES: AtomicU64 = AtomicU64::new(0);
pub static POOL_PAGES_USED: AtomicU64 = AtomicU64::new(0);
/// High-water mark of [`POOL_PAGES_USED`] (the `tests selfbuild3` big group drives a process past the heap share).
pub static POOL_PEAK: AtomicU64 = AtomicU64::new(0);
pub static REFUSALS: AtomicU64 = AtomicU64::new(0);

/// One mapped range `[start, end)` (page-aligned). `file` = the open object of a file mapping (PATHAUTH3 R2.5: a pin,
/// never a name); `foff` = the file offset of `start`.
#[derive(Clone)]
pub struct Vma {
    pub start: u64,
    pub end: u64,
    pub r: bool,
    pub w: bool,
    pub x: bool,
    pub shared: bool,
    pub file: Option<crate::fs::openobj::ObjRef>,
    pub foff: u64,
}

impl Vma {
    pub fn anon(start: u64, end: u64, w: bool) -> Vma {
        Vma { start, end, r: true, w, x: false, shared: false, file: None, foff: 0 }
    }
    fn none(&self) -> bool {
        !self.r && !self.w && !self.x
    }
}

/// The VMA list of one address space: one vector sorted by `start`, never overlapping. A page is looked up by halving, a range by two
/// halvings and the entries between them. Private memory without a file that touches the like is one entry (LEDGER SR10809): musl's
/// malloc has 43,684 maps at one time in the `rustc` that builds `core`, and they are 3,859 entries. The list grows only in [`room`](Self::room) and [`grow`](Self::grow).
#[derive(Default)]
pub struct Vm {
    pub vmas: Vec<Vma>,
    /// The resident-limit refusal line is printed once per address space.
    refused: Cell<bool>,
    /// LNXZEROPAGE (SR10336): the disk's errno (`-EIO`, `-EAGAIN`) of a page a syscall's copy could not back, 0 = none:
    /// `dispatch` answers it in place of -EFAULT.
    pub disk: Cell<i64>,
    /// PATHAUTH3 R1a (SR10269): the captured principal of the process owning this space — a MAP_SHARED writeback writes
    /// as it (copied at fork with the list; empty = no principal: the writeback writes nothing).
    pub who: String,
}

impl Vm {
    pub fn find(&self, va: u64) -> Option<&Vma> {
        let i = self.vmas.partition_point(|v| v.end <= va);
        self.vmas.get(i).filter(|v| v.start <= va)
    }

    /// Room for one entry of the loader's; `false` = no memory, nothing changed.
    #[must_use]
    pub fn grow(&mut self) -> bool {
        self.vmas.try_reserve(1).is_ok()
    }

    /// Room for what a call does to `[lo, hi)`: a cut at each end, `add` new entries, and with `drops` the entries inside go. `false` = the
    /// list would pass [`VMAS_MOST`] or the kernel's memory is low: nothing changed, and the call answers -ENOMEM. A call after which
    /// there are no more entries than before is refused only when there is no memory for its cuts, so what is mapped can always go (SR10935).
    #[must_use]
    pub fn room(&mut self, lo: u64, hi: u64, add: usize, drops: bool) -> bool {
        let cuts = [lo, hi].into_iter().filter(|a| self.find(*a).is_some_and(|v| v.start < *a)).count();
        let after = self.vmas.len() + cuts + add - if drops { self.over(lo, hi).len() } else { 0 };
        // The list doubles when it is full.
        let more = if after > self.vmas.capacity() { 2 * after * core::mem::size_of::<Vma>() } else { 0 };
        (after <= self.vmas.len() || (after <= VMAS_MOST && heap_has(more))) && self.vmas.try_reserve(cuts + add).is_ok()
    }

    /// The same list for a fork's child; `None` = no memory for it.
    pub fn copy(&self) -> Option<Vm> {
        if !heap_has(self.vmas.len() * core::mem::size_of::<Vma>()) {
            return None;
        }
        let (vmas, who) = (super::tab::copied(&self.vmas)?, super::tab::copied_str(&self.who)?);
        Some(Vm { vmas, refused: self.refused.clone(), disk: self.disk.clone(), who })
    }

    /// The entries that have a page in `[lo, hi)`.
    fn over(&self, lo: u64, hi: u64) -> &[Vma] {
        let i = self.vmas.partition_point(|v| v.end <= lo);
        &self.vmas[i..self.vmas.partition_point(|v| v.start < hi).max(i)]
    }

    /// Cut the VMA that strictly contains `a` into `[start, a)` and `[a, end)`.
    fn split(&mut self, a: u64) {
        let i = self.vmas.partition_point(|v| v.end <= a);
        if let Some(v) = self.vmas.get(i) {
            if v.start < a && a < v.end {
                let mut right = v.clone();
                right.foff += a - v.start;
                right.start = a;
                self.vmas[i].end = a;
                self.vmas.insert(i + 1, right);
            }
        }
    }

    /// May `b`, which starts where `a` ends, be one entry with it?
    fn like(a: &Vma, b: &Vma) -> bool {
        a.end == b.start && (a.r, a.w, a.x) == (b.r, b.w, b.x) && !a.shared && !b.shared && a.file.is_none() && b.file.is_none()
    }

    /// Entry `i` into the one before it, when they are alike.
    fn join(&mut self, i: usize) {
        if i > 0 && i < self.vmas.len() && Self::like(&self.vmas[i - 1], &self.vmas[i]) {
            self.vmas[i - 1].end = self.vmas.remove(i).end;
        }
    }

    pub fn remove(&mut self, lo: u64, hi: u64) {
        self.split(lo);
        self.split(hi);
        let i = self.vmas.partition_point(|v| v.end <= lo);
        let j = self.vmas.partition_point(|v| v.start < hi).max(i);
        self.vmas.drain(i..j);
    }

    pub fn insert(&mut self, v: Vma) {
        let i = self.vmas.partition_point(|x| x.start < v.start);
        if i > 0 && Self::like(&self.vmas[i - 1], &v) {
            self.vmas[i - 1].end = v.end;
            self.join(i);
        } else if i < self.vmas.len() && Self::like(&v, &self.vmas[i]) {
            self.vmas[i].start = v.start;
        } else {
            self.vmas.insert(i, v);
        }
    }

    pub fn overlaps(&self, lo: u64, hi: u64) -> bool {
        !self.over(lo, hi).is_empty()
    }

    /// First fit of `len` bytes in `[lo, hi)`.
    pub(super) fn gap(&self, len: u64, lo: u64, hi: u64) -> Option<u64> {
        let mut cur = lo;
        for v in self.over(lo, hi) {
            if v.start >= cur && v.start - cur >= len {
                return Some(cur);
            }
            cur = cur.max(v.end);
        }
        if cur.checked_add(len).is_some_and(|e| e <= hi) { Some(cur) } else { None }
    }

    /// The sub-ranges of `[lo, hi)` no VMA covers.
    fn holes(&self, lo: u64, hi: u64) -> impl Iterator<Item = (u64, u64)> + '_ {
        let mut cur = lo;
        self.over(lo, hi).iter().map(|v| (v.start, v.end)).chain([(hi, hi)]).filter_map(move |(a, b)| {
            let hole = (cur, a);
            cur = cur.max(b);
            (hole.0 < hole.1).then_some(hole)
        })
    }

    fn protect(&mut self, lo: u64, hi: u64, r: bool, w: bool, x: bool) {
        self.split(lo);
        self.split(hi);
        let i = self.vmas.partition_point(|v| v.end <= lo);
        let j = self.vmas.partition_point(|v| v.start < hi).max(i);
        for v in &mut self.vmas[i..j] {
            v.r = r;
            v.w = w;
            v.x = x;
        }
        for k in (i..=j).rev() {
            self.join(k);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The user frame pool: since BIGWIN F1 it is `crate::frames` (Usable RAM above the fixed-image window, outside the kernel
// heap, reachable through the identity map; whole 2 MiB granules). The shim keeps its counters and its one first-frame line.
// ---------------------------------------------------------------------------------------------

static POOL_LOGGED: AtomicBool = AtomicBool::new(false);

fn pool_contains(f: u64) -> bool {
    crate::frames::contains(f)
}

/// The pool's size in pages (granules x 512, fixed when `frames::init` builds it). It can deliver at most this less one
/// map page per granule split into pages, so a process can meet pool exhaustion (`alloc_frame` -> `None`) below
/// `limit_pages()`.
pub fn pool_total() -> u64 {
    crate::frames::pool_total() / PAGE
}

/// One zeroed frame from the pool, or `None` when it is exhausted (or the machine has no RAM past the heap).
pub fn pool_alloc() -> Option<u64> {
    // MEMROOM (REVIEW 6): a pool frame is an ask of the frames pool's global term (`What::Linux`, slotless): Linux programs together
    // come to the pool's reserve and no further (SR10809). A refusal is not said here: what is kept may go first, and what the program
    // then sees is said where it is decided (`oom.rs`).
    use crate::usermem::{self as um, Ask, Pool, What};
    let g = um::ask(Ask { slot: um::SLOT_NONE, pool: Pool::Frames, bytes: PAGE, kernel_extra: 0, limit: u64::MAX, what: What::Linux }).ok()?;
    let Some(f) = crate::frames::alloc_page_keeping(um::reserve(crate::frames::pool_total())) else {
        um::cancel(g);
        return None;
    };
    um::commit(g);
    let used = POOL_PAGES_USED.fetch_add(1, Ordering::Relaxed) + 1;
    POOL_PEAK.fetch_max(used, Ordering::Relaxed);
    if used % 256 == 0 {
        super::oom::look_early();
    }
    if !POOL_LOGGED.swap(true, Ordering::AcqRel) {
        serial_println!("[linuxabi] frame pool: first frame {:#x} (pool {} pages = {} MiB past the heap)", f, pool_total(), pool_total() / 256);
    }
    Some(f)
}

/// Is `len` bytes of new writable memory more than Linux programs can have now? Then the call that asks says so (-ENOMEM), and the
/// program can act on it. Only a hint: memory is taken at the first touch, and several ranges that each fit may not fit together.
pub(super) fn no_room(len: u64) -> bool {
    // The page tables are asked for too: 8 bytes a page.
    let tables = len / 512 + 16 * PAGE;
    pool_total() != 0 && len.saturating_add(tables) > crate::usermem::room_linux().saturating_add(super::pages::idle_bytes())
}

/// Is the kernel heap so low that a program may make the kernel keep nothing more? Then the call answers -ENOMEM.
pub fn heap_low() -> bool {
    !heap_has(0)
}

/// May a Linux program make the kernel keep `n` bytes more? Asked where they are taken, with no rest between the two: programs that all
/// asked first and took later passed the floor together (SR10974).
pub(super) fn heap_has(n: usize) -> bool {
    let free = crate::allocator::heap_free();
    HEAP_LEAST.fetch_min(free, Ordering::Relaxed);
    free >= HEAP_FLOOR.saturating_add(n)
}

/// The least [`heap_low`] has seen (`tests linuxmem`).
pub static HEAP_LEAST: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(usize::MAX);

/// A zeroed frame for a page or a page table of a process: from the pool, or, on a machine that has none, from the kernel heap under
/// its budget. The kept pages of files go before a program is refused (SR10795). `None` = refused; never a panic (SR10809).
pub(super) fn frame() -> Option<u64> {
    if crate::frames::source() == crate::frames::Source::None {
        return heap_frame();
    }
    loop {
        if let Some(f) = pool_alloc() {
            return Some(f);
        }
        if !super::pages::give_back() {
            return None;
        }
    }
}

fn heap_frame() -> Option<u64> {
    use crate::usermem::{self as um, Ask, Pool, What};
    let g = um::ask(Ask { slot: um::SLOT_NONE, pool: Pool::Heap, bytes: PAGE, kernel_extra: 0, limit: u64::MAX, what: What::Linux }).ok()?;
    let p = core::alloc::Layout::from_size_align(4096, 4096).map_or(core::ptr::null_mut(), |l| unsafe { alloc::alloc::alloc_zeroed(l) });
    if p.is_null() {
        um::cancel(g);
        return None;
    }
    um::commit(g);
    Some(p as u64)
}

/// Give a data frame back to whichever allocator it came from.
pub fn free_frame(f: u64) {
    if super::cow::unshare(f) {
        return; // SELFBUILD4: another address space still holds this frame (copy-on-write fork)
    }
    super::holders::freed(f);
    if pool_contains(f) {
        if crate::frames::free_page(f) {
            crate::usermem::release_what(crate::usermem::SLOT_NONE, crate::usermem::Pool::Frames, crate::usermem::What::Linux, PAGE); // MEMROOM (REVIEW 6)
            POOL_PAGES_USED.fetch_sub(1, Ordering::Relaxed); // only a page frames released (a refused free prints its free-bad line)
        }
    } else if let Ok(l) = core::alloc::Layout::from_size_align(4096, 4096) {
        unsafe { alloc::alloc::dealloc(f as *mut u8, l) };
        crate::usermem::release_what(crate::usermem::SLOT_NONE, crate::usermem::Pool::Heap, crate::usermem::What::Linux, PAGE); // MEMROOM: the heap frame leaves ring 3's H
    }
}

/// Has a process with `have` pages all it may have? Only on a machine without a pool. Where there is one, the room that all Linux programs
/// have is the limit: a page that is mapped several times is one frame (SR10975).
pub(super) fn past_share(have: usize) -> bool {
    pool_total() == 0 && have >= HEAP_SHARE
}

/// The most pages a process can hold: the whole pool (what all programs together may take of it is `usermem`'s).
pub fn limit_pages() -> usize {
    if pool_total() == 0 { HEAP_SHARE } else { pool_total() as usize }
}

// ---------------------------------------------------------------------------------------------
// Address-space side (lazy population, leaf walks, write-back)
// ---------------------------------------------------------------------------------------------

/// Why a page could not be populated.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Refuse {
    NoVma,
    Prot,
    Budget,
    /// SELFBUILD4: a file page wholly past EOF (SIGBUS).
    Bus,
    /// LNXZEROPAGE (SR10336): the disk is busy: nothing was mapped, ask again.
    Busy,
    /// LNXZEROPAGE (SR10336): the disk did not give the page's bytes (SIGBUS): nothing was mapped.
    Io,
    /// The file became shorter while the page was read (SIGBUS): nothing was mapped.
    Short,
    /// The mapped file is not there any more (SIGBUS): nothing was mapped.
    Gone,
}

impl Refuse {
    fn disk(e: crate::fs::vfs::VfsError) -> Refuse {
        match e {
            _ if is_busy(&e) => Refuse::Busy,
            crate::fs::vfs::VfsError::NoSuchPath => Refuse::Gone,
            _ => Refuse::Io,
        }
    }

    /// Why the program had to end, as its own terminal shows it. `None` = not the disk's or a file's doing.
    pub(super) fn sentence(self) -> Option<&'static str> {
        Some(match self {
            Refuse::Io => "This program was stopped: a file it needs could not be read from the disk.\n",
            Refuse::Busy => "This program was stopped: the disk stayed busy for too long.\n",
            Refuse::Short => "This program was stopped: a file it was using became shorter.\n",
            Refuse::Gone => "This program was stopped: a file it was using is no longer there.\n",
            _ => return None,
        })
    }
}

impl AddrSpace {
    /// The raw leaf for `va` (present OR not), provided every upper level is a present non-huge entry.
    pub(super) fn raw_leaf(&self, va: u64) -> Option<u64> {
        if va >= CANON_MAX {
            return None;
        }
        let mut tbl = self.pml4 as *const u64;
        for shift in [39u32, 30, 21] {
            let e = unsafe { *tbl.add(((va >> shift) & 511) as usize) };
            if e & P == 0 || (e & PS != 0 && shift != 39) {
                return None;
            }
            tbl = (e & ADDR) as *const u64;
        }
        Some(unsafe { *tbl.add(((va >> 12) & 511) as usize) })
    }

    /// A resident PROT_NONE page (`SWN` leaf)?
    pub(super) fn raw_none(&self, va: u64) -> bool {
        self.raw_leaf(va & !(PAGE - 1)).is_some_and(|e| e & P == 0 && e & SWN != 0 && e & U != 0)
    }

    /// Leaf bits for a VMA protection (`SWN` + not-present for PROT_NONE).
    pub(super) fn prot_bits(r: bool, w: bool, x: bool) -> u64 {
        if !r && !w && !x {
            U | NX | SWN
        } else {
            P | U | if w { W } else { 0 } | if x { 0 } else { NX }
        }
    }

    /// Budget check + one frame for this space. Prints the limit (once per space) on refusal.
    pub(super) fn take_frame(&self, va: u64) -> Result<u64, Refuse> {
        let have = self.pages();
        let limit = limit_pages();
        let f = if past_share(have) { None } else { frame() };
        match f {
            Some(f) => Ok(f),
            None => {
                REFUSALS.fetch_add(1, Ordering::Relaxed);
                if !self.vm.refused.replace(true) {
                    serial_println!(
                        "[linuxabi] resident limit: resident={} pages tables={} limit={} pages ({} MiB; pool in use {}) va={:#x} -> refused",
                        have, self.books.tables.load(Ordering::Relaxed), limit, limit / 256, POOL_PAGES_USED.load(Ordering::Relaxed), va
                    );
                }
                Err(Refuse::Budget)
            }
        }
    }

    /// Install frame `f` (already owned and filled) at `va` with leaf `bits`. `false` = no frame for a page table: `f` is given back.
    #[must_use]
    pub(super) fn install(&self, va: u64, f: u64, bits: u64) -> bool {
        let Some(slot) = self.leaf_slot(va) else {
            free_frame(f);
            return false;
        };
        unsafe { *slot = (f & ADDR) | OWN | bits };
        let held = self.book(f & ADDR);
        PEAK_RESIDENT.fetch_max(held as u64, Ordering::Relaxed);
        #[cfg(feature = "witness")]
        if held % 4096 == 0 {
            let _ = heap_low();
        }
        true
    }

    /// [`install`](Self::install) for [`populate`](Self::populate).
    fn put(&self, va: u64, f: u64, bits: u64) -> Result<(u64, u64), Refuse> {
        if self.install(va, f, bits) { Ok((f, (f & ADDR) | bits)) } else { Err(Refuse::Budget) }
    }

    /// Back one page of a VMA. `Ok((frame, pte))`; a page already resident answers as it is.
    pub fn populate(&self, va: u64, write: bool, fetch: bool) -> Result<(u64, u64), Refuse> {
        let va = va & !(PAGE - 1);
        let Some(v) = self.vm.find(va) else { return Err(Refuse::NoVma) };
        if v.none() || (write && !v.w) || (fetch && !v.x) {
            return Err(Refuse::Prot);
        }
        if let Some(pe) = self.user_page(va) {
            return Ok(pe);
        }
        if self.raw_none(va) {
            return Err(Refuse::Prot);
        }
        let bits = Self::prot_bits(v.r, v.w, v.x);
        let file = v.file.clone().map(|p| (p, v.foff + (va - v.start)));
        // SELFBUILD7 (SR10795): a private page of a file comes from the kept pages: the frame itself, copy-on-write.
        if let Some((pin, off)) = file.as_ref().filter(|_| !v.shared) {
            match super::pages::page(pin, *off).map_err(Refuse::disk)? {
                super::pages::Got::Eof => return Err(Refuse::Bus),
                super::pages::Got::No => {}
                super::pages::Got::Page(f) => {
                    FAULTS_FILE.fetch_add(1, Ordering::Relaxed);
                    if write {
                        // The program's own copy.
                        let own = self.take_frame(va);
                        if let Ok(own) = own {
                            // SAFETY: both are whole frames behind the identity map; `own` is this call's alone.
                            unsafe { core::ptr::copy_nonoverlapping(f as *const u8, own as *mut u8, PAGE as usize) };
                        }
                        free_frame(f);
                        return self.put(va, own?, bits);
                    }
                    return self.put(va, f, super::cow::cowify(bits));
                }
            }
        }
        if v.shared && v.w && file.is_some() {
            self.books.changes.store(true, Ordering::Relaxed);
        }
        let mut want = 0usize; // LNXZEROPAGE (SR10336): the page's bytes the file holds; fewer read is an error, not zeros
        if let Some((pin, off)) = &file {
            // SELFBUILD4: a page wholly past EOF is SIGBUS (Linux), not zeroes; the page holding EOF reads zero past it.
            let look = super::cost::span(super::cost::LOOK);
            let size = super::filewait::stat_page(pin).map_err(Refuse::disk)?.1;
            drop(look);
            if *off >= size {
                return Err(Refuse::Bus);
            }
            want = (size - *off).min(PAGE) as usize;
        }
        let f = self.take_frame(va)?;
        if let Some((pin, off)) = file {
            // Fill BEFORE the PTE goes live: no other thread of the process can see a half-read page.
            // LNXZEROPAGE (SR10336): all of them, or the page is not mapped.
            let _read = super::cost::span(super::cost::READ);
            let mut done = 0usize;
            while done < want {
                match super::filewait::read_page(&pin, off + done as u64, want - done) {
                    Ok(b) if !b.is_empty() => {
                        let n = b.len().min(want - done);
                        unsafe { core::ptr::copy_nonoverlapping(b.as_ptr(), (f as *mut u8).add(done), n) };
                        done += n;
                    }
                    r => {
                        free_frame(f);
                        return Err(r.err().map_or(Refuse::Short, Refuse::disk));
                    }
                }
            }
            FAULTS_FILE.fetch_add(1, Ordering::Relaxed);
        } else {
            FAULTS_ANON.fetch_add(1, Ordering::Relaxed);
        }
        self.put(va, f, bits)
    }

    /// `copy_in`/`copy_out`'s hook: back an unbacked page the kernel is about to touch for ring 3.
    pub(super) fn fault_in(&self, va: u64, write: bool) -> Option<(u64, u64)> {
        if self.vm.vmas.is_empty() {
            return None;
        }
        match self.populate_wait(va, write) {
            Ok(x) => Some(x),
            Err(r) => {
                match r {
                    Refuse::Io | Refuse::Short | Refuse::Gone => self.vm.disk.set(-EIO),
                    Refuse::Busy => self.vm.disk.set(-EAGAIN),
                    _ => {}
                }
                None
            }
        }
    }

    /// LNXZEROPAGE (SR10336): [`Self::populate`] for a kernel-side caller (a syscall, the loader): a busy disk is waited for.
    pub(super) fn populate_wait(&self, va: u64, write: bool) -> Result<(u64, u64), Refuse> {
        self.populate_or(va, write, true)
    }

    /// [`populate_wait`](Self::populate_wait); without `must` no program ends for the page: full memory is the answer `Budget` (SR10937).
    pub(super) fn populate_or(&self, va: u64, write: bool, must: bool) -> Result<(u64, u64), Refuse> {
        let mut w = Wait::new();
        loop {
            if crate::arch::sched::current_kill_armed() {
                return Err(Refuse::Busy); // F66 (SR10523): a call that touches many pages ends at the next
            }
            match self.populate(va, write, false) {
                Err(Refuse::Busy) if w.again() => {}
                Err(Refuse::Budget) if must && super::oom::again(&mut w, Some(self)) => {}
                r => return r,
            }
        }
    }

    /// Set the hardware dirty bit after the kernel stored into a user page (MAP_SHARED write-back sees it).
    pub(super) fn mark_dirty(&self, va: u64) {
        if self.vm.find(va).is_some_and(|v| v.shared && v.file.is_some()) {
            if let Some(slot) = self.leaf_at(va) {
                unsafe { *slot |= DIRTY };
            }
        }
    }

    /// Take the leaf of a resident page out: the frame it held, to be freed once the translation is forgotten.
    fn cut_page(&self, va: u64, e: u64) -> Option<u64> {
        let slot = self.leaf_at(va)?;
        unsafe { *slot = 0 };
        (e & OWN != 0).then(|| {
            self.unbook(e & ADDR);
            e & ADDR
        })
    }

    /// Drop one page (present or PROT_NONE-resident) and free its frame. `false` = nothing there.
    pub(super) fn drop_page(&self, va: u64) -> bool {
        let va = va & !(PAGE - 1);
        let Some(e) = self.raw_leaf(va).filter(|e| e & U != 0 && e & (P | SWN) != 0 && self.leaf_at(va).is_some()) else { return false };
        let f = self.cut_page(va, e);
        x86_64::instructions::tlb::flush(x86_64::VirtAddr::new_truncate(va));
        f.into_iter().for_each(free_frame);
        true
    }

    /// Rewrite a resident leaf's protection (keeps its frame and dirty bit).
    fn reprotect(&self, va: u64, e: u64, r: bool, w: bool, x: bool) {
        let Some(slot) = self.leaf_at(va) else { return };
        let mut b = Self::prot_bits(r, w, x);
        if e & super::cow::COW != 0 {
            b = super::cow::cowify(b); // SELFBUILD4: a shared page stays copy-on-write (W goes to CW)
        }
        unsafe { *slot = (e & ADDR) | (e & (DIRTY | OWN)) | b };
    }

    /// Write MAP_SHARED dirty pages in `[lo, hi)` back to their files; a page that reached its file is clean again, one that
    /// did not keeps its dirty bit, its frame and its bytes (LNXZEROPAGE SR10336: the caller must not drop it). `wait` = how
    /// a busy disk is waited for, one bound for the whole range; `None` = no wait. A busy answer that stands ends the asking: the
    /// pages after it are counted, not asked (each ask can take a second and more).
    pub fn writeback(&self, lo: u64, hi: u64, wait: Option<&mut Wait>) -> Home {
        self.writeback_of(lo, hi, None, wait)
    }

    /// [`writeback`](Self::writeback), of the one object `only` when it is given.
    fn writeback_of(&self, lo: u64, hi: u64, only: Option<&crate::fs::openobj::ObjKey>, mut wait: Option<&mut Wait>) -> Home {
        let who = self.vm.who.clone(); // PATHAUTH3 R1a (SR10269): as the CAPTURED principal, never the live session
        if who.is_empty() {
            return Home::default();
        }
        let shared = self.vm.over(lo, hi).iter().filter(|v| v.shared && v.file.as_ref().is_some_and(|f| only.is_none_or(|k| f.key == *k)));
        let mut n = 0u64;
        let mut home = Home::default();
        // F66 (SR10523): a program's own call (`msync`, `munmap`) stops when the program is being ended. The Log Out does not.
        let own = wait.is_some() && super::proc::cur_info().is_some();
        let ended = || own && crate::arch::sched::current_kill_armed();
        // The core is let go after each write and each look at some thousand pages (SR10978). `true` = as `ended`.
        let rest = || if own { crate::fs::diskwait::pause() } else { crate::fs::diskwait::breathe(); false };
        for v in shared {
            let Some(pin) = v.file.as_ref() else { continue };
            let (mut from, till) = (lo.max(v.start), hi.min(v.end));
            let mut stop = None; // what the pages after this one are told without an ask
            // Some thousand changed pages at a time, so that the list of them is small whatever the file's length (SR10809).
            loop {
            let (mut dirty, mut last) = (Vec::new(), None);
            for (va, e) in self.leaves(from, till).take(16 * HOME_RUN) {
                last = Some(va);
                if e & DIRTY != 0 {
                    dirty.push((va, e));
                }
            }
            let Some(last) = last else { break };
            from = last + PAGE;
            if rest() {
                stop = Some(Miss::Busy); // the changed ones among the rest are counted, and stay
            }
            if dirty.is_empty() {
                continue;
            }
            if home.busy {
                home.miss(Miss::Busy, dirty.len(), &pin.path);
                continue;
            }
            // PATHAUTH3 R2.5 (SR10269): the mapped OBJECT, written as the principal that opened it (captured at the
            // process's start): a logout, a new session or a new file under the name never redirects the bytes.
            let size = match super::filewait::home_stat(pin, wait.as_deref_mut()) {
                Ok(s) => s,
                Err(e) => {
                    home.miss(Miss::of(pin, &e), dirty.len(), &pin.path);
                    continue;
                }
            };
            // The dirty bits go FIRST, then the stale translations, then the bytes are read: a store another thread makes
            // while this write waits for the disk sets its bit again and is written next time (all threads of a process
            // run on the session's core, so this core's flush reaches them). A page that did not get home gets its bit back.
            for (va, _) in &dirty {
                if let Some(slot) = self.leaf_at(*va) {
                    unsafe { *slot &= !DIRTY };
                }
            }
            flush();
            let mut i = 0;
            while i < dirty.len() {
                if ended() {
                    stop = Some(Miss::Busy); // they stay changed, and the Log Out writes them
                }
                let va = dirty[i].0;
                let off = v.foff + (va - v.start);
                if off >= size {
                    break;
                }
                // SELFBUILD7 (SR10795): pages that follow one another go home in one write: each write is a commit of the
                // volume, and a linker's output is a thousand pages.
                let mut run = 1 + dirty[i..].windows(2).take(HOME_RUN - 1).take_while(|w| w[1].0 == w[0].0 + PAGE).count();
                let mut bytes = Vec::new();
                // A heap that has no room for them all may have it for a few (SR11024).
                let mut len = (size - off).min(run as u64 * PAGE) as usize;
                let mut room = stop.is_some() || bytes.try_reserve_exact(len).is_ok();
                while !room && run > 1 {
                    run /= 2;
                    len = len.min(run * PAGE as usize);
                    room = bytes.try_reserve_exact(len).is_ok();
                }
                let run = len.div_ceil(PAGE as usize);
                let r = match stop {
                    Some(why) => Err(why),
                    None => {
                        for (_, e) in dirty[i..i + run].iter().filter(|_| room) {
                            let n = (len - bytes.len()).min(PAGE as usize);
                            // SAFETY: the entry's frame is this space's own while `self` is borrowed (nothing unmaps it), whole
                            // and readable through the identity map; `n` is at most one page.
                            bytes.extend_from_slice(unsafe { core::slice::from_raw_parts((e & ADDR) as *const u8, n) });
                        }
                        if room { super::filewait::home_write(pin, off, &bytes, wait.as_deref_mut()) } else { Err(Miss::Busy) }
                    }
                };
                if let Err(why) = r {
                    if why != Miss::Disk {
                        stop = Some(why);
                    }
                    home.miss(why, run, &pin.path);
                    for (va, _) in &dirty[i..i + run] {
                        if let Some(slot) = self.leaf_at(*va) {
                            // SAFETY: as where the bit was cleared above: the leaf is resident and this space's.
                            unsafe { *slot |= DIRTY };
                        }
                    }
                } else {
                    n += run as u64;
                    self.books.wrote.store(crate::arch::ms(), Ordering::Relaxed);
                    rest();
                }
                i += run;
            }
            }
        }
        WRITEBACK_PAGES.fetch_add(n, Ordering::Relaxed);
        if !home.is_all() && (wait.is_some() || !home.busy) && !(own && crate::arch::sched::current_kill_armed()) {
            serial_println!("[linuxabi] mapped files not saved: kept={} busy={} gone={} files={}", home.kept, home.busy, home.gone, home.files.len()); // SR10516: the boot log is on a disk: a count, no names
        }
        home
    }

    /// Before the pages of `[lo, hi)` go: write them back, waiting for a busy disk. `false` = they must stay, for they are
    /// the only copy and another try may land. Changes no try can save go with the pages, and the person is told.
    #[must_use]
    pub fn may_go(&self, lo: u64, hi: u64) -> bool {
        let home = self.writeback(lo, hi, Some(&mut Wait::new()));
        if home.kept != 0 {
            return false;
        }
        home.tell(&self.vm.who);
        true
    }
}

/// LNXZEROPAGE (SR10336): did the changed pages of the mapped files get home?
#[derive(Default)]
pub struct Home {
    /// Pages that did not, and may on another try; `busy` = the disk was busy and the asking stopped there.
    kept: u64,
    busy: bool,
    /// Pages that never can (`Miss::Gone`).
    gone: u64,
    /// The files of both, each once.
    files: Vec<String>,
}

impl Home {
    fn miss(&mut self, why: Miss, pages: usize, path: &str) {
        self.busy |= why == Miss::Busy;
        if why == Miss::Gone { self.gone += pages as u64 } else { self.kept += pages as u64 }
        if !self.files.iter().any(|f| f == path) {
            self.files.push(String::from(path));
        }
    }

    /// What the program `name` had changed cannot be looked at any more: whether, and in which files.
    pub fn out_of_reach(name: &dyn core::fmt::Display) -> Home {
        Home { files: alloc::vec![alloc::format!("(whatever {name} had mapped)")], ..Home::default() }
    }

    pub fn is_all(&self) -> bool {
        self.files.is_empty()
    }

    pub fn is_busy(&self) -> bool {
        self.busy
    }

    /// `other`'s losses are said with these: one notice for the programs that end together.
    pub fn join(&mut self, other: Home) {
        self.kept += other.kept;
        self.gone += other.gone;
        self.busy |= other.busy;
        for f in other.files {
            if !self.files.contains(&f) {
                self.files.push(f);
            }
        }
    }

    /// The changes go now, unsaved. `who`, the person whose program it was, is told while their session is the one at the
    /// screen (nobody else is; Log Out takes the notice away). What a Log Out itself lost they are told at their next sign-in
    /// (F57, SR10509). The notice names what THIS run of a program has lost.
    /// `true` = the notice was posted.
    pub fn tell(&self, who: &str) -> bool {
        if self.files.is_empty() {
            return false;
        }
        let named = || {
            let mut t = TOLD.lock();
            for f in &self.files {
                if !t.contains(f) {
                    t.push(f.clone());
                }
            }
            lost_text(&t)
        };
        #[cfg(feature = "login")]
        if super::principal_ended(who) {
            serial_println!("[linuxabi] changes lost at log out: pages={} files={} told=next-sign-in", self.kept + self.gone, self.files.len());
            crate::fs::users::lost_later(who, named());
            return false;
        }
        let here = || crate::fs::pathauth::session_principal().is_some_and(|p| p == who);
        let mut shown = false;
        if here() {
            let text = named();
            shown = crate::fs::pathauth::notice(LOST_TITLE, text.as_bytes());
            if !here() {
                crate::fs::pathauth::notice_over(LOST_TITLE); // the session closed meanwhile
            }
        }
        serial_println!("[linuxabi] changes lost: pages={} files={} shown={}", self.kept + self.gone, self.files.len(), shown);
        shown
    }

    #[cfg(feature = "witness")]
    pub fn of_files(files: &[&str]) -> Home {
        let mut h = Home::default();
        for f in files {
            let mut one = Home::default();
            one.miss(Miss::Gone, 1, f);
            h.join(one);
        }
        h
    }

    #[cfg(feature = "witness")]
    pub fn text(&self) -> String {
        lost_text(&self.files)
    }
}

const LOST_TITLE: &[u8] = b"File not saved";
/// The files this run's notices named.
static TOLD: crate::sync::Mutex<Vec<String>> = crate::sync::Mutex::new(Vec::new());

/// A run is over: the next one's notice names its own files only.
pub fn told_reset() {
    TOLD.lock().clear();
}

fn lost_text(files: &[String]) -> String {
    let mut p: String = files.first().map_or("", |f| f).chars().filter(|c| (' '..='~').contains(c)).collect();
    if p.len() > 60 {
        p = alloc::format!("...{}", &p[p.len() - 57..]);
    }
    if files.len() > 1 {
        return alloc::format!("The last changes programs made to {} files could\nnot be saved and are lost. The first file is:\n{}", files.len(), p);
    }
    alloc::format!("The last changes a program made to this file\ncould not be saved and are lost:\n{}", p)
}

// ---------------------------------------------------------------------------------------------
// The #PF hook (interrupt context, IF=0, GS already swapped to the kernel's)
// ---------------------------------------------------------------------------------------------

/// LNXZEROPAGE (SR10336): what one ask about a fault answered.
enum Ask {
    Answer(bool),
    /// The disk is busy: nothing was mapped and no lock is held.
    Busy,
    /// The machine's memory is full: nothing was mapped and no lock is held.
    Full,
    /// Another thread of the process holds its lock; `true` = it is waiting for the disk.
    Held(bool),
}

/// A ring-3 page fault of a Linux task (see [`ask`]). A busy disk is waited for HERE, with the process's lock given back
/// (a task may sleep in its own fault as in its own syscall: its kernel stack, no lock held), bounded and killable; past
/// the bound the program ends (SIGBUS). A page the disk did not give is never mapped.
pub fn fault(cr2: u64, err: u64) -> bool {
    let _cost = super::cost::span(super::cost::FAULT);
    let mut mark = None; // SR10522
    let mut w = Wait::alone(); // the process's syscall clock belongs to the thread that holds its lock
    loop {
        match ask(cr2, err) {
            Ask::Answer(a) => return a,
            Ask::Held(disk) => {
                // Nothing is held here. Taking the same fault again at once would spin a core for as long as the disk is busy.
                if disk { crate::arch::sched::sleep_ticks(1) } else { crate::arch::sched::yield_now() }
                return true;
            }
            Ask::Busy if {
                mark.get_or_insert_with(super::thread::FaultMark::new);
                w.again()
            } => {}
            Ask::Busy => break,
            // SR10809: the largest Linux program is ended for this page; when that is this one, it ends just below.
            Ask::Full if {
                mark.get_or_insert_with(super::thread::FaultMark::new);
                super::oom::again(&mut w, None)
            } => {}
            Ask::Full => {
                drop((w, mark));
                crate::arch::sched::kill_check_current();
                return false;
            }
        }
    }
    drop((w, mark));
    crate::arch::sched::kill_check_current(); // a program being ended goes here, with nothing held
    if let Some(info) = super::proc::cur_info() {
        disk_gone(info.pid, cr2, err, Refuse::Busy);
    }
    false
}

/// LNXZEROPAGE (SR10336): the program ends by SIGBUS because the file did not give its page: said on the wire and to the person.
fn disk_gone(pid: u32, cr2: u64, err: u64, why: Refuse) {
    FAULT_SIG.store(((pid as u64) << 8) | 7, Ordering::Release);
    super::filewait::ENDED.fetch_add(1, Ordering::Relaxed);
    serial_println!("[linuxabi] fault va={:#x} err={:#x} -> disk (SIGBUS: {:?}; no page was mapped)", cr2, err, why);
    if let Some(t) = why.sentence() {
        super::fd::out_push(t.as_bytes());
    }
}

/// One ask about a ring-3 page fault: `Answer(true)` = resolved (or retry: another thread of the process holds its lock),
/// return to ring 3 and re-execute; `Answer(false)` = a real fault, kill as before.
fn ask(cr2: u64, err: u64) -> Ask {
    if !super::is_linux_task() {
        return Ask::Answer(false);
    }
    let Some(info) = super::proc::cur_info() else { return Ask::Answer(false) };
    let Some(p) = info.lp.try_lock() else { return Ask::Held(info.wait_t0.load(Ordering::Acquire) != 0) };
    let Some(of) = info.lender() else { return ask_in(&p.asp, info.pid, cr2, err) };
    // It runs in another's memory: the page is that one's, and on its books (SR11048).
    let Some(o) = of.lp.try_lock() else { return Ask::Held(of.wait_t0.load(Ordering::Acquire) != 0) };
    let a = ask_in(&o.asp, info.pid, cr2, err);
    p.asp.share_with(&o.asp);
    a
}

/// [`ask`], of the memory `asp`, which the process `pid` runs in and whose lock is held.
fn ask_in(asp: &AddrSpace, pid: u32, cr2: u64, err: u64) -> Ask {
    let _np = crate::drivers::block::NoPark::hold(); // the wait is in `fault`, after the lock is given back
    let va = cr2 & !(PAGE - 1);
    let (write, fetch) = (err & 2 != 0, err & 16 != 0);
    let mut low = false;
    if err & 1 != 0 {
        // Protection fault on a present page: legal only if the PTE already allows it (a stale TLB entry).
        if let Some((_, e)) = asp.user_page(va) {
            if write && e & super::cow::COW != 0 && e & super::cow::CW != 0 {
                return asp.cow_break(va, false).map_or(Ask::Full, |_| Ask::Answer(true)); // SELFBUILD4: copy-on-write; it fails only for want of a frame
            }
            if (!write || e & W != 0) && (!fetch || e & NX == 0) {
                flush();
                return Ask::Answer(true);
            }
            return Ask::Answer(false);
        }
        // SELFBUILD4: present but not USER = the kernel's identity map under a lazy ELF page (PML4[0]): back it below.
        if asp.vm.find(va).is_none() {
            return Ask::Answer(false);
        }
        low = true;
    }
    match asp.populate(va, write, fetch) {
        Ok(_) => {
            if low {
                flush(); // the supervisor translation (and the split huge entry) may be cached
            }
            Ask::Answer(true)
        }
        Err(Refuse::Busy) => Ask::Busy,
        Err(Refuse::Budget) => Ask::Full,
        Err(r) => {
            if r.sentence().is_some() {
                disk_gone(pid, cr2, err, r);
            } else if r == Refuse::Bus {
                FAULT_SIG.store(((pid as u64) << 8) | 7, Ordering::Release);
                serial_println!("[linuxabi] fault va={:#x} err={:#x} -> Bus (SIGBUS: file page past EOF)", cr2, err);
            } else {
                serial_println!("[linuxabi] fault va={:#x} err={:#x} -> {:?} (SIGSEGV)", cr2, err, r);
            }
            Ask::Answer(false)
        }
    }
}

/// SELFBUILD4: the signal a ring-3 fault ends the process with — `pid << 8 | sig`, set by [`fault`] for SIGBUS.
pub static FAULT_SIG: AtomicU64 = AtomicU64::new(0);

/// The wait status for process `pid`'s fatal fault: 7 (SIGBUS) when [`fault`] said so, else 11 (SIGSEGV).
pub fn take_fault_sig(pid: u32) -> i64 {
    let v = FAULT_SIG.load(Ordering::Acquire);
    if v != 0 && v >> 8 == pid as u64 {
        FAULT_SIG.store(0, Ordering::Release);
        return (v & 0xff) as i64;
    }
    11
}

pub(super) fn flush() {
    unsafe { memory::load_cr3(memory::current_cr3()) };
}

pub(super) fn page_up(v: u64) -> Option<u64> {
    v.checked_add(PAGE - 1).map(|x| x & !(PAGE - 1))
}

/// May a `MAP_FIXED` range live at `[lo, hi)`? (the two mmap windows; never the brk, the stack, the trampoline or PML4[0])
pub(super) fn fixed_ok(lo: u64, hi: u64) -> bool {
    // SELFBUILD4: the brk range too — musl's mallocng puts a PROT_NONE guard page at the brk start with MAP_FIXED.
    (lo >= MMAP_BASE && hi <= STACK_LAZY_LO) || (lo >= MMAP2_BASE && hi <= MMAP2_LIMIT) || (lo >= BRK_BASE && hi <= MMAP_BASE)
}

// ---------------------------------------------------------------------------------------------
// Syscalls (routed from sys.rs)
// ---------------------------------------------------------------------------------------------

/// `mmap(addr, len, prot, flags, fd, off)` (9).
pub fn mmap(p: &mut LinuxProc, addr: u64, len: u64, prot: u64, flags: u64, fd: u64, off: u64) -> i64 {
    use super::fd::Kind;
    if len == 0 {
        return -EINVAL;
    }
    let Some(len) = page_up(len) else { return -ENOMEM };
    let (r, w, x) = (prot & 1 != 0, prot & 2 != 0, prot & 4 != 0);
    if w && x {
        return -EACCES; // W^X
    }
    let anon = flags & 0x20 != 0;
    let shared = matches!(flags & 3, 1 | 3);
    if w && (anon || !shared) && flags & 0x4000 == 0 && no_room(len) {
        return -ENOMEM; // not for MAP_NORESERVE, whose asker means to touch little of it
    }
    if !anon && off & (PAGE - 1) != 0 {
        return -EINVAL;
    }
    let file = if anon {
        None
    } else {
        let Some(d) = super::sys::get(p, fd) else { return -EBADF };
        let k = super::fd::lk(&d.k);
        match &*k {
            Kind::File { pin, read, write, .. } => {
                if !*read || (shared && w && !*write) {
                    return -EACCES;
                }
                Some(pin.clone()) // PATHAUTH3 R2.5 (SR10269): the mapping holds the open object
            }
            Kind::Dir { .. } => return -ENODEV,
            _ => return -EACCES,
        }
    };
    let base = if flags & 0x10 != 0 || flags & 0x10_0000 != 0 {
        // MAP_FIXED / MAP_FIXED_NOREPLACE
        let Some(end) = addr.checked_add(len) else { return -ENOMEM };
        if addr & (PAGE - 1) != 0 || !fixed_ok(addr, end) {
            return -ENOMEM;
        }
        if flags & 0x10 == 0 && p.asp.vm.overlaps(addr, end) {
            return -EEXIST;
        }
        if !p.asp.vm.room(addr, end, 1, true) {
            return -ENOMEM;
        }
        if !unmap_range(p, addr, end) {
            return -EIO;
        }
        addr
    } else {
        match p.asp.vm.gap(len, MMAP_BASE, MMAP_LIMIT).or_else(|| p.asp.vm.gap(len, MMAP2_BASE, MMAP2_LIMIT)) {
            Some(b) if p.asp.vm.room(b, b, 1, false) => b,
            _ => return -ENOMEM,
        }
    };
    let r = r || w || x; // x86: write and execute imply read
    p.asp.vm.insert(Vma { start: base, end: base + len, r, w, x, shared, file, foff: off });
    VMAS_PEAK.fetch_max(p.asp.vm.vmas.len() as u64, Ordering::Relaxed);
    if flags & 0x8000 != 0 {
        // MAP_POPULATE: back it now (best effort, within the budget).
        let mut a = base;
        while a < base + len && p.asp.populate_or(a, false, false).is_ok() {
            a += PAGE;
            if (a - base) % STEP == 0 && crate::fs::diskwait::pause() {
                break;
            }
        }
    }
    base as i64
}

/// F66 (SR10523): the bytes of memory filled between two [`crate::fs::diskwait::pause`]s.
pub(super) const STEP: u64 = 1 << 20;

/// The most pages of a mapped file written home in one write.
const HOME_RUN: usize = 256;

/// The pages whose entries changed, to forget their translations: one by one when they are few, all of them otherwise, none for none
/// (an allocator's `madvise(DONTNEED)` often finds nothing there). Every thread of a process runs on this core.
struct Stale {
    few: [u64; 32],
    n: usize,
}

impl Stale {
    fn new() -> Stale {
        Stale { few: [0; 32], n: 0 }
    }

    fn add(&mut self, va: u64) {
        if let Some(s) = self.few.get_mut(self.n) {
            *s = va;
        }
        self.n += 1;
    }

    fn flush(self) {
        match self.few.get(..self.n) {
            None => flush(),
            Some(few) => few.iter().for_each(|va| x86_64::instructions::tlb::flush(x86_64::VirtAddr::new_truncate(*va))),
        }
    }
}

/// Drop every page of `[lo, hi)`, some hundred at a time: their entries, then the translations, and only then the frames, which are
/// another program's from that moment on. `false` = the task is being ended and the rest of them stays, for the end to give back (SR10956).
#[must_use]
fn drop_pages(asp: &AddrSpace, lo: u64, hi: u64) -> bool {
    let (mut out, mut from, mut pace) = ([0u64; 256], lo, super::space::Pace::default());
    loop {
        let (mut n, mut stale) = (0, Stale::new());
        for (va, e) in asp.leaves(from, hi) {
            from = va + PAGE;
            stale.add(va);
            if let Some(f) = asp.cut_page(va, e) {
                out[n] = f;
                n += 1;
                if n == out.len() {
                    break;
                }
            }
        }
        stale.flush();
        out[..n].iter().for_each(|f| free_frame(*f));
        if n < out.len() {
            asp.prune(lo, hi);
            return true;
        }
        if pace.due(n as u64 * super::space::Pace::GIVEN) && crate::fs::diskwait::pause() {
            return false;
        }
    }
}

/// Write back, unmap and forget `[lo, hi)`. `false` = a changed page of a mapped file did not reach the disk but may: NOTHING was
/// unmapped (LNXZEROPAGE SR10336: the pages are the only copy; the caller answers -EIO and the program may try again). Or the program is
/// being ended, and nobody reads the answer.
#[must_use]
pub(super) fn unmap_range(p: &mut LinuxProc, lo: u64, hi: u64) -> bool {
    if !p.asp.may_go(lo, hi) || !drop_pages(&p.asp, lo, hi) {
        return false;
    }
    p.asp.vm.remove(lo, hi);
    true
}

/// `munmap(addr, len)` (11).
pub fn munmap(p: &mut LinuxProc, addr: u64, len: u64) -> i64 {
    if addr & (PAGE - 1) != 0 || len == 0 {
        return -EINVAL;
    }
    let Some(len) = page_up(len) else { return -EINVAL };
    let Some(end) = addr.checked_add(len) else { return -EINVAL };
    if !p.asp.vm.room(addr, end, 0, true) {
        return -ENOMEM;
    }
    if unmap_range(p, addr, end.min(CANON_MAX)) { 0 } else { -EIO }
}

/// Is every page of `[lo, hi)` either inside a VMA or resident (the ELF image, the eager stack)?
fn mapped_all(p: &LinuxProc, lo: u64, hi: u64) -> bool {
    let mut pace = super::space::Pace::default();
    // A task that is being ended needs no true answer.
    p.asp.vm.holes(lo, hi).all(|(a, b)| p.asp.leaves(a, b).take_while(|_| !(pace.due(1) && crate::fs::diskwait::pause())).count() as u64 == (b - a) / PAGE)
}

/// `mprotect(addr, len, prot)` (10).
pub fn mprotect(p: &mut LinuxProc, addr: u64, len: u64, prot: u64) -> i64 {
    if addr & (PAGE - 1) != 0 {
        return -EINVAL;
    }
    let Some(len) = page_up(len) else { return -ENOMEM };
    let Some(end) = addr.checked_add(len) else { return -ENOMEM };
    let (r, w, x) = (prot & 1 != 0, prot & 2 != 0, prot & 4 != 0);
    if w && x {
        return -EACCES;
    }
    if end > CANON_MAX || !p.asp.vm.room(addr, end, 0, false) || !mapped_all(p, addr, end) {
        return -ENOMEM;
    }
    let r = r || w || x;
    p.asp.vm.protect(addr, end, r, w, x);
    if w && p.asp.vm.over(addr, end).iter().any(|v| v.shared && v.file.is_some()) {
        p.asp.books.changes.store(true, Ordering::Relaxed);
    }
    let (mut stale, mut pace) = (Stale::new(), super::space::Pace::default());
    for (va, e) in p.asp.leaves(addr, end) {
        p.asp.reprotect(va, e, r, w, x);
        stale.add(va);
        if pace.due(1) {
            core::mem::replace(&mut stale, Stale::new()).flush(); // another thread may run now
            if crate::fs::diskwait::pause() {
                return -EINTR; // the program is being ended (SR10978)
            }
        }
    }
    stale.flush();
    0
}

/// `madvise(addr, len, advice)` (28): DONTNEED / FREE drop the resident pages of VMAs (they fault back zeroed or re-read);
/// every other advice is accepted as a hint.
pub fn madvise(p: &mut LinuxProc, addr: u64, len: u64, advice: u64) -> i64 {
    if addr & (PAGE - 1) != 0 {
        return -EINVAL;
    }
    let Some(len) = page_up(len) else { return -EINVAL };
    let Some(end) = addr.checked_add(len) else { return -EINVAL };
    if advice == 4 || advice == 8 {
        // LNXZEROPAGE (SR10336): the program goes on and would read the old bytes: the pages stay, whatever the refusal.
        if !p.asp.writeback(addr, end, Some(&mut Wait::new())).is_all() {
            return -EIO;
        }
        for v in p.asp.vm.over(addr, end) {
            if !drop_pages(&p.asp, v.start.max(addr), v.end.min(end)) {
                return -EIO;
            }
        }
    }
    0
}

/// `msync(addr, len, flags)` (26).
pub fn msync(p: &mut LinuxProc, addr: u64, len: u64, _flags: u64) -> i64 {
    if addr & (PAGE - 1) != 0 {
        return -EINVAL;
    }
    let Some(len) = page_up(len) else { return -ENOMEM };
    let Some(end) = addr.checked_add(len) else { return -ENOMEM };
    if p.asp.vm.holes(addr, end).next().is_some() {
        return -ENOMEM;
    }
    if p.asp.writeback(addr, end, Some(&mut Wait::new())).is_all() { 0 } else { -EIO } // LNXZEROPAGE (SR10336): EIO, as Linux: the bytes are not on the disk
}

/// `fsync` / `fdatasync` (74, 75) of the open file `pin`: a `write` is in the file when it answers, a changed page of a shared
/// mapping is not, so this program's pages of the file go home first (SR10442). Then the size and place a FAT holds back for a
/// file that grew, on this file's disk only (SR10463, SR10476); a busy disk is waited for, as for the pages. A UnaFS write has
/// committed both when it answers. -EIO, as `msync`, when one did not.
pub fn fsync(p: &mut LinuxProc, pin: &crate::fs::openobj::ObjRef) -> i64 {
    let mut wait = Wait::new();
    if !p.asp.writeback_of(0, CANON_MAX, Some(&pin.key), Some(&mut wait)).is_all() {
        return -EIO;
    }
    let crate::fs::openobj::ObjKey::Fat { source, .. } = pin.key else { return 0 };
    loop {
        match crate::fs::fat::settle_dirent(source) {
            Ok(()) => return 0,
            Err(crate::fs::fat::FatError::Busy) if wait.again() => {}
            Err(_) => return -EIO,
        }
    }
}

/// `mincore(addr, len, vec)` (27): one byte per page, bit 0 = resident.
pub fn mincore(p: &mut LinuxProc, addr: u64, len: u64, vec: u64) -> i64 {
    if addr & (PAGE - 1) != 0 {
        return -EINVAL;
    }
    let Some(len) = page_up(len) else { return -ENOMEM };
    let Some(end) = addr.checked_add(len) else { return -ENOMEM };
    let pages = (len / PAGE) as usize;
    if pages > (1 << 22) {
        return -ENOMEM; // 16 GiB per call is plenty
    }
    if end > CANON_MAX || !mapped_all(p, addr, end) {
        return -ENOMEM;
    }
    for from in (0..pages).step_by(512) {
        let (at, mut v) = (addr + from as u64 * PAGE, [0u8; 512]);
        let v = &mut v[..(pages - from).min(512)];
        for (va, _) in p.asp.leaves(at, at + v.len() as u64 * PAGE) {
            v[((va - at) / PAGE) as usize] = 1;
        }
        if !p.asp.copy_out(vec.saturating_add(from as u64), v, false) {
            return -EFAULT;
        }
    }
    0
}

/// `brk(want)` (12): a lazy anonymous VMA `[BRK_BASE, page_up(brk))`.
pub fn brk(p: &mut LinuxProc, want: u64) -> i64 {
    if want < BRK_BASE || want > MMAP_BASE {
        return p.brk as i64;
    }
    let Some(end) = page_up(want) else { return p.brk as i64 };
    let cur_end = p.brk_mapped;
    if !p.asp.vm.room(BRK_BASE.max(end.min(cur_end)), cur_end.max(end), (end > cur_end) as usize, end < cur_end) || (end > cur_end && (p.asp.vm.overlaps(cur_end, end) || no_room(end - cur_end))) {
        return p.brk as i64; // SELFBUILD4: a MAP_FIXED mapping sits where the heap would grow (Linux refuses too)
    }
    if end > cur_end {
        p.asp.vm.remove(BRK_BASE, cur_end);
        p.asp.vm.insert(Vma::anon(BRK_BASE, end, true));
    } else if end < cur_end {
        if !drop_pages(&p.asp, end, cur_end) {
            return p.brk as i64;
        }
        p.asp.vm.remove(end, cur_end);
    }
    p.brk_mapped = end;
    if want < p.brk && want < end {
        // Linux hands back zeroes when the heap regrows: scrub the partial page that stays.
        if p.asp.is_mapped(want) && let Some((f, _)) = p.asp.page_for_store(want, true) {
            let off = (want & (PAGE - 1)) as usize;
            unsafe { core::ptr::write_bytes((f as *mut u8).add(off), 0, PAGE as usize - off) };
        }
    }
    p.brk = want;
    want as i64
}

/// The loader's lazy part of the main stack (below the eager `STACK_PAGES`).
pub fn add_stack_vma(asp: &mut AddrSpace) {
    let eager_lo = STACK_TOP - STACK_PAGES * PAGE;
    if !asp.vm.overlaps(STACK_LAZY_LO, eager_lo) {
        asp.vm.insert(Vma::anon(STACK_LAZY_LO, eager_lo, true));
    }
}

/// `sysinfo` totals: (total bytes, free bytes): what Linux programs can still have together (SR10939); `resident` = the caller's pages,
/// all there is to go by on a machine without a pool.
pub fn sysinfo_bytes(resident: usize) -> (u64, u64) {
    let total = limit_pages() as u64 * PAGE;
    if pool_total() == 0 {
        return (total, total.saturating_sub(resident as u64 * PAGE));
    }
    (total, (crate::usermem::room_linux() + super::pages::idle_bytes()).min(total))
}
