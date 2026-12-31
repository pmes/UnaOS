// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — driver
//!
//! A Linux program's address space and its record's inner part ([`AddrSpace`], [`LinuxProc`]). Moved whole out of `mod.rs` (LEDGER
//! SR10930) so that the host tests of `crates/linuxmem-host` compile this text itself, not a copy of it.

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use super::fd::FdEnt;
use super::{cow, holders, memory, vm};

pub const PAGE: u64 = 4096;
pub const BRK_BASE: u64 = 0x0000_0100_0100_0000;
pub const BRK_MAX: u64 = MMAP_BASE - BRK_BASE; // SELFBUILD3: lazy, so the brk may grow to the first mmap window (1008 MiB)
pub const MMAP_BASE: u64 = 0x0000_0100_4000_0000;
pub const MMAP_LIMIT: u64 = 0x0000_0100_7000_0000;
pub const STACK_TOP: u64 = 0x0000_0100_8000_0000;
pub const STACK_PAGES: u64 = 128;

pub(super) const P: u64 = 1;
pub(super) const W: u64 = 2;
pub(super) const U: u64 = 4;
pub(super) const PS: u64 = 1 << 7;
pub(super) const NX: u64 = 1 << 63;
pub(super) const ADDR: u64 = 0x000F_FFFF_FFFF_F000;
pub(super) const CANON_MAX: u64 = 0x0000_8000_0000_0000;

// ---------------------------------------------------------------------------------------------
// Address space
// ---------------------------------------------------------------------------------------------

/// A private x86_64 address space built over the kernel's. What it owns is written in its own page tables: [`MINE`] on the entry of
/// a table it made, [`OWN`] on the leaf of a page it holds; [`AddrSpace::release`] walks them. No list of pages or tables is kept
/// anywhere, so a process of any size costs the kernel heap nothing (LEDGER SR10809).
/// SELFBUILD3 (B353): the counts are atomics so a kernel-side `copy_in`/`copy_out` through a shared borrow can back a
/// lazy page (`vm.rs`); `vm` is the VMA list (lazy ranges: resident only once touched).
pub struct AddrSpace {
    pub pml4: u64,
    /// Readable without the process's lock ([`super::proc::ProcInfo::books`]).
    pub(super) books: Arc<Books>,
    pub vm: vm::Vm,
}

/// What a process is charged with.
#[derive(Default)]
pub struct Books {
    /// Pages held (leaves with [`OWN`]).
    pub pages: AtomicUsize,
    /// Page tables, the top one included; 0 = all was given back.
    pub tables: AtomicUsize,
    /// The bytes of its pages that are others' to answer for: of a page with `n` holders, `n - 1` parts of `n`. Kept as pages come and go;
    /// what the other holders do shows at the next [`AddrSpace::measure`].
    less: AtomicU64,
    /// Bytes the kernel heap keeps for it: its list of ranges (as of the last [`AddrSpace::measure`]), and what [`Books::keep`] gave out.
    list: AtomicUsize,
    /// The space's number in [`super::holders`], until its tables are gone.
    pub number: u16,
    kept: AtomicUsize,
    /// `arch::ms` when the disk last took a changed page of a mapped file (SR11025).
    pub wrote: AtomicU64,
    /// It could change pages of a mapped file (SR11157).
    pub changes: AtomicBool,
}

/// The most [`Books::keep`] gives out to one program: 256 socket pairs, or folders with some hundred thousand names; and to all together, a
/// quarter of the kernel heap: many programs may not do what one may not (SR10974).
const KEPT_MOST: usize = 32 << 20;
const KEPT_ALL_MOST: usize = 64 << 20;
/// A program that has more than this, 8 socket pairs, leaves the others so much of it (SR11121: it was reckoned from the most programs there may
/// be, 16, and is what it was).
const KEPT_SURE: usize = 1 << 20;
const KEPT_LEFT: usize = 16 * KEPT_SURE;
static KEPT_ALL: AtomicUsize = AtomicUsize::new(0);

fn take(from: &AtomicUsize, n: usize, most: usize) -> bool {
    from.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |k| k.checked_add(n).filter(|k| *k <= most)).is_ok()
}

/// Kernel memory held for a program that made the kernel keep it: a pipe, an open folder. Off its books when dropped (SR10936).
pub struct Charge {
    books: Arc<Books>,
    n: usize,
}

impl Drop for Charge {
    fn drop(&mut self) {
        self.books.kept.fetch_sub(self.n, Ordering::Relaxed);
        KEPT_ALL.fetch_sub(self.n, Ordering::Relaxed);
    }
}

impl Books {
    /// What the program holds, in bytes, as the person is shown it: every page it has, shared or not, its page tables, and what the kernel
    /// heap keeps for it. Always as it is now. Programs that share a page each show it, so the sum of all is no total: that is the
    /// frames in use (SR10973).
    pub fn size(&self) -> u64 {
        (self.pages.load(Ordering::Relaxed) + self.tables.load(Ordering::Relaxed)) as u64 * PAGE + (self.list.load(Ordering::Relaxed) + self.kept.load(Ordering::Relaxed)) as u64
    }

    /// The same with each page divided by the number of its holders, as of the last [`AddrSpace::measure`]: for the choice of who ends
    /// (SR10934), which measures first.
    pub fn share(&self) -> u64 {
        self.size().saturating_sub(self.less.load(Ordering::Relaxed))
    }

    /// `n` bytes of the kernel heap for the program, at most [`KEPT_MOST`], and only when the heap has them to spare; `None`: -ENOMEM.
    /// It answers for them also when another program has the thing by then.
    pub fn keep(self: &Arc<Self>, n: usize) -> Option<Charge> {
        if !vm::heap_has(n) || !take(&self.kept, n, KEPT_MOST) {
            return None;
        }
        // Past its sure part a program leaves the others theirs.
        let all = if self.kept.load(Ordering::Relaxed) <= KEPT_SURE { KEPT_ALL_MOST } else { KEPT_ALL_MOST - KEPT_LEFT };
        if !take(&KEPT_ALL, n, all) {
            self.kept.fetch_sub(n, Ordering::Relaxed);
            return None;
        }
        Some(Charge { books: self.clone(), n })
    }

    fn less_add(&self, n: u64) {
        self.less.fetch_add(n, Ordering::Relaxed);
    }

    pub(super) fn less_sub(&self, n: u64) {
        let _ = self.less.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |l| Some(l.saturating_sub(n)));
    }
}

/// Counts the pages of a long walk, so that the core is let go after some thousand of them: a program may hold gigabytes, and a system
/// call is not preempted (SR10956). From the first rest on, the task is not ended where it stands: it holds a lock or loose pages.
#[derive(Default)]
pub(super) struct Pace {
    n: u64,
    kept: Option<crate::fs::diskwait::Kept>,
}

impl Pace {
    /// Pages between two rests: about a millisecond of the slowest walk that only looks or changes (a fork's).
    const PIECE: u64 = 4096;
    /// What a page counts that is given back: its frame goes to the pool, and its place in a list or a table is gone too. Of 4,096 in one piece the core
    /// was held for 2.5 ms on the host, on the average (SR11162).
    pub(super) const GIVEN: u64 = 4;

    /// `n` more were done. `true`: rest now, by `diskwait::pause` or `breathe`, with no translation left that is not to be used any more.
    #[must_use]
    pub(super) fn due(&mut self, n: u64) -> bool {
        self.n += n;
        if self.n < Self::PIECE {
            return false;
        }
        self.n = 0;
        self.kept.get_or_insert_with(crate::fs::diskwait::kept);
        true
    }
}

/// The part of the page `f` that its other holders answer for.
pub(super) fn others_part(f: u64) -> u64 {
    PAGE - PAGE / cow::holders(f) as u64
}

/// Bit 52, the system's in every entry: this space made the table the entry leads to.
pub(super) const MINE: u64 = 1 << 52;
/// Bit 52 of a leaf: this space holds the page, once.
pub(super) const OWN: u64 = 1 << 52;

/// Entry `i` of the top table `pml4` as the kernel has it. PML4[2] is the shared U1a window / the slots' private window: never inherited.
fn kernels(pml4: u64, i: usize) {
    // SAFETY: both are whole page tables behind the identity map and `i` < 512; this space's is written by its one owner.
    unsafe {
        let k = (memory::kernel_cr3() & ADDR) as *const u64;
        *(pml4 as *mut u64).add(i) = if i == 2 { 0 } else { *k.add(i) };
    }
}

/// The top table of one that ran in another's memory leads to nothing of that any more. It has no tables of its own yet, and no task in ring 3.
pub(super) fn leads_nowhere(pml4: u64) {
    (0..512).for_each(|i| kernels(pml4, i));
    vm::flush();
}

impl AddrSpace {
    /// `None` = no memory for it: nothing was taken.
    pub fn new() -> Option<Self> {
        if !cow::ready() {
            return None;
        }
        let number = holders::join()?;
        let books = Arc::try_new(Books { tables: AtomicUsize::new(1), number, ..Books::default() }); // SR11150
        let Some((books, pml4)) = books.ok().and_then(|b| Some((b, vm::frame()?))) else {
            holders::leave(number);
            return None;
        };
        let a = AddrSpace { pml4, books, vm: vm::Vm::default() };
        for i in 0..512 {
            a.kernels(i);
        }
        Some(a)
    }

    fn kernels(&self, i: usize) {
        kernels(self.pml4, i);
    }

    /// An empty one that leads to the memory of `self`, for a child that runs in it; `None` = no memory for it.
    pub(super) fn lent(&self) -> Option<Self> {
        let who = super::tab::copied_str(&self.vm.who)?;
        let mut a = Self::new()?;
        a.vm.who = who;
        a.share_with(self);
        Some(a)
    }

    /// The top table leads to the tables of `of`, and does not say that they are its own. `of` takes none of these away while it lives and does not
    /// call `execve`; it may have made one since.
    pub(super) fn share_with(&self, of: &AddrSpace) {
        const SEEN: u64 = 1 << 5; // the processor's own mark
        let mut new = false;
        for i in 0..512 {
            // SAFETY: both top tables are whole, behind the identity map, and `i` < 512; this space's is written under its lock.
            unsafe {
                let (e, to) = (*(of.pml4 as *const u64).add(i) & !MINE, (self.pml4 as *mut u64).add(i));
                if (*to ^ e) & !SEEN != 0 {
                    *to = e;
                    new = true;
                }
            }
        }
        if new {
            vm::flush();
        }
    }

    pub fn books(&self) -> &Books {
        &self.books
    }

    pub fn pages(&self) -> usize {
        self.books.pages.load(Ordering::Relaxed)
    }

    /// Reckon again what of its pages is others' to answer for: a walk over all of them, with rests: the caller may sleep here.
    pub fn measure(&self) {
        let (mut less, mut pace) = (0, Pace::default());
        for (_, e) in self.leaves(0, CANON_MAX) {
            if e & OWN != 0 {
                less += others_part(e & ADDR);
            }
            if pace.due(1) {
                crate::fs::diskwait::breathe();
            }
        }
        self.books.less.store(less, Ordering::Relaxed);
        self.books.list.store(self.vm.vmas.capacity() * core::mem::size_of::<vm::Vma>(), Ordering::Relaxed);
    }

    /// One more page is held, `f`, whose holders are counted with this space.
    pub(super) fn book(&self, f: u64) -> usize {
        self.books.less_add(others_part(f));
        holders::hold(self.books.number, f);
        self.books.pages.fetch_add(1, Ordering::Relaxed) + 1
    }

    /// A held page, `f`, is about to go; its holders are still counted with this space.
    pub(super) fn unbook(&self, f: u64) {
        self.books.less_sub(others_part(f));
        holders::drop_one(self.books.number, f);
        self.books.pages.fetch_sub(1, Ordering::Relaxed);
    }

    /// The page `f` of this space got one more holder.
    pub(super) fn shared_once_more(&self, f: u64) {
        let n = cow::holders(f).max(2) as u64;
        self.books.less_add(PAGE / (n - 1) - PAGE / n);
    }

    /// Give back the tables that lead to nothing any more, of those that serve `[lo, hi)`, but for the topmost two levels. What has just
    /// gone from the range has left empty tables, and a program that touches a page here and there would hold them to its end (SR10934).
    pub(super) fn prune(&self, lo: u64, hi: u64) {
        let hi = hi.min(CANON_MAX);
        let (mut chain, mut n) = (0u64, 0);
        let mut va = lo;
        while va < hi {
            let next = ((va >> 30) + 1) << 30;
            // SAFETY: as `leaf_at`, for the first two levels.
            unsafe {
                let e = *(self.pml4 as *const u64).add(((va >> 39) & 511) as usize);
                if e & (P | MINE) != P | MINE {
                    va = ((va >> 39) + 1) << 39;
                    continue;
                }
                Self::prune_table(((e & ADDR) as *mut u64).add(((va >> 30) & 511) as usize), 21, va, hi.min(next), &mut chain, &mut n);
            }
            va = next;
        }
        if n == 0 {
            return;
        }
        vm::flush(); // nothing leads to them, and the processor remembers none of them
        while chain != 0 {
            // SAFETY: a table taken out by `prune_table`: this call's alone, its first word the next one's address.
            let next = unsafe { *(chain as *const u64) };
            vm::free_frame(chain);
            chain = next;
        }
        self.books.tables.fetch_sub(n, Ordering::Relaxed);
    }

    /// The table that `slot` leads to, whose entries map `1 << shift` bytes each, for the addresses `[lo, hi)`, which it serves: taken out
    /// when it is empty, and put before `chain` by its first word, which is no valid entry (an address alone has no P).
    ///
    /// # Safety
    /// `slot` is an entry of a table of this space, whole and behind the identity map, and the caller has the space's lock.
    unsafe fn prune_table(slot: *mut u64, shift: u32, lo: u64, hi: u64, chain: &mut u64, n: &mut usize) {
        // SAFETY: the caller's word for `slot`; an entry with MINE leads to a whole table this space made.
        unsafe {
            let e = *slot;
            if e & (P | MINE) != P | MINE {
                return;
            }
            let t = (e & ADDR) as *mut u64;
            if shift > 12 {
                let mut va = lo;
                while va < hi {
                    let next = ((va >> shift) + 1) << shift;
                    Self::prune_table(t.add(((va >> shift) & 511) as usize), shift - 9, va, hi.min(next), chain, n);
                    va = next;
                }
            }
            if (0..512).all(|i| *t.add(i) == 0) {
                *slot = 0;
                *t = *chain;
                *chain = t as u64;
                *n += 1;
            }
        }
    }

    /// An empty page table, a frame of the pool like any page of the process; `None` = none left.
    fn new_table(&self) -> Option<u64> {
        let f = vm::frame()?;
        self.books.tables.fetch_add(1, Ordering::Relaxed);
        Some(f)
    }

    fn clone_table(&self, src: u64) -> Option<u64> {
        let f = self.new_table()?;
        // SAFETY: `src` is a live table of the kernel's, `f` a fresh frame only this call knows; both whole, behind the identity map.
        unsafe { core::ptr::copy_nonoverlapping(src as *const u64, f as *mut u64, 512) };
        Some(f)
    }

    /// Replace a huge leaf (`shift` 30 = 1 GiB, 21 = 2 MiB) by an equivalent table one level down.
    fn split_huge(&self, e: u64, shift: u32) -> Option<u64> {
        let f = self.new_table()?;
        let t = f as *mut u64;
        unsafe {
            if shift == 30 {
                let mask = 0x000F_FFFF_C000_0000u64;
                let (base, flags) = (e & mask, e & !mask);
                for i in 0..512u64 {
                    *t.add(i as usize) = (base + i * (2 << 20)) | flags;
                }
            } else {
                let mask = 0x000F_FFFF_FFE0_0000u64;
                let (base, all) = (e & mask, e & !mask);
                let mut fl = all & !PS & !(1 << 12);
                if all & (1 << 12) != 0 {
                    fl |= PS; // the 2M PAT bit (12) is the 4K PAT bit (7)
                }
                for i in 0..512u64 {
                    *t.add(i as usize) = (base + i * 4096) | fl;
                }
            }
        }
        Some(f)
    }

    /// Walk to `va`'s leaf slot, creating / cloning / splitting private tables on the way. `None` = no frame for one: what was made
    /// stays, empty, for the next try or the end.
    pub(super) fn leaf_slot(&self, va: u64) -> Option<*mut u64> {
        let mut tbl = self.pml4 as *mut u64;
        for shift in [39u32, 30, 21] {
            let idx = ((va >> shift) & 511) as usize;
            let ep = unsafe { tbl.add(idx) };
            let e = unsafe { *ep };
            let next = if e & P == 0 {
                self.new_table()?
            } else if e & PS != 0 && shift != 39 {
                self.split_huge(e, shift)?
            } else if e & MINE != 0 {
                e & ADDR
            } else {
                self.clone_table(e & ADDR)?
            };
            unsafe { *ep = next | P | W | U | MINE };
            tbl = next as *mut u64;
        }
        Some(unsafe { tbl.add(((va >> 12) & 511) as usize) })
    }

    /// The leaf slot of `va` when this space's own tables reach it: nothing is made.
    pub(super) fn leaf_at(&self, va: u64) -> Option<*mut u64> {
        if va >= CANON_MAX {
            return None;
        }
        let mut tbl = self.pml4;
        for shift in [39u32, 30, 21] {
            // SAFETY: `tbl` is this space's top table or one marked as made by it: whole, live, behind the identity map; the index is < 512.
            let e = unsafe { *(tbl as *const u64).add(((va >> shift) & 511) as usize) };
            if e & (P | MINE) != P | MINE {
                return None;
            }
            tbl = e & ADDR;
        }
        // SAFETY: as above, for the last table.
        Some(unsafe { (tbl as *mut u64).add(((va >> 12) & 511) as usize) })
    }

    /// The first USER leaf (present or PROT_NONE-resident) at or after `from` and below `hi`, skipping absent tables wholesale.
    pub(super) fn next_leaf(&self, from: u64, hi: u64) -> Option<(u64, u64)> {
        let (mut va, hi) = (from & !(PAGE - 1), hi.min(CANON_MAX));
        'table: while va < hi {
            let mut tbl = self.pml4;
            for shift in [39u32, 30, 21] {
                // SAFETY: as `leaf_at`.
                let e = unsafe { *(tbl as *const u64).add(((va >> shift) & 511) as usize) };
                if e & (P | MINE) != P | MINE {
                    va = ((va >> shift) + 1) << shift;
                    continue 'table;
                }
                tbl = e & ADDR;
            }
            loop {
                // SAFETY: as `leaf_at`.
                let e = unsafe { *(tbl as *const u64).add(((va >> 12) & 511) as usize) };
                if e & U != 0 && e & (P | vm::SWN) != 0 {
                    return Some((va, e));
                }
                va += PAGE;
                if va >= hi {
                    return None;
                }
                if va & ((2 << 20) - 1) == 0 {
                    continue 'table;
                }
            }
        }
        None
    }

    /// Every such leaf of `[lo, hi)` in address order, one by one: nothing is collected, and the page just given may be changed or dropped.
    pub fn leaves(&self, lo: u64, hi: u64) -> impl Iterator<Item = (u64, u64)> + '_ {
        let mut at = lo;
        core::iter::from_fn(move || {
            let (va, e) = self.next_leaf(at, hi)?;
            at = va + PAGE;
            Some((va, e))
        })
    }

    /// Software walk (no allocation): the leaf PTE for `va`, if present.
    pub fn pte(&self, va: u64) -> Option<u64> {
        if va >= CANON_MAX {
            return None;
        }
        let mut tbl = self.pml4 as *const u64;
        for shift in [39u32, 30, 21, 12] {
            let e = unsafe { *tbl.add(((va >> shift) & 511) as usize) };
            if e & P == 0 {
                return None;
            }
            if shift == 12 || (e & PS != 0 && shift != 39) {
                return Some(e);
            }
            tbl = (e & ADDR) as *const u64;
        }
        None
    }

    /// A USER page of this process: `(frame, pte)`. Kernel (non-USER) leaves answer `None`.
    pub(super) fn user_page(&self, va: u64) -> Option<(u64, u64)> {
        let e = self.pte(va & !(PAGE - 1))?;
        if e & U == 0 || e & PS != 0 {
            return None;
        }
        Some((e & ADDR, e))
    }

    pub fn is_mapped(&self, va: u64) -> bool {
        self.user_page(va).is_some()
    }

    fn leaf_bits(w: bool, x: bool) -> u64 {
        P | U | if w { W } else { 0 } | if x { 0 } else { NX }
    }

    /// Map one fresh zeroed page at `va`. `false` = already mapped, W+X asked, or no memory: then the program is ending and its terminal
    /// says why, or it is the first of a run and does not start.
    pub fn map_new(&mut self, va: u64, w: bool, x: bool) -> bool {
        if (w && x) || va & (PAGE - 1) != 0 || va >= CANON_MAX {
            return false;
        }
        if self.is_mapped(va) || self.raw_none(va) {
            return false;
        }
        // As a page that is touched: kept pages go first, then the largest program ends, and this waits (SR10937). A program that starts
        // another takes its stack here, when its old image is gone and there is no call left to refuse.
        let mut wait = crate::fs::diskwait::Wait::new();
        while !self.take_frame(va).is_ok_and(|f| self.install(va, f, Self::leaf_bits(w, x))) {
            if !super::oom::again(&mut wait, Some(self)) {
                return false;
            }
        }
        true
    }

    /// Change the permissions of an already-mapped page.
    pub fn set_perms(&mut self, va: u64, w: bool, x: bool) -> bool {
        if w && x {
            return false;
        }
        let Some((f, e)) = self.user_page(va) else { return false };
        let Some(slot) = self.leaf_at(va) else { return false };
        unsafe { *slot = (f & ADDR) | (e & OWN) | Self::leaf_bits(w, x) };
        true
    }

    /// Unmap `va`'s page (SELFBUILD3: also a PROT_NONE-resident one) and free its frame. `false` if nothing was there.
    pub fn unmap(&mut self, va: u64) -> bool {
        self.drop_page(va)
    }

    /// Copy `out.len()` bytes from user `va`. `false` = some page unmapped / not USER (SELFBUILD3: a lazy page is backed first).
    pub fn copy_in(&self, va: u64, out: &mut [u8]) -> bool {
        let Some(end) = va.checked_add(out.len() as u64) else { return false };
        if end > CANON_MAX {
            return false;
        }
        let (mut a, mut done) = (va, 0usize);
        while done < out.len() {
            let Some((f, _)) = self.user_page(a).or_else(|| self.fault_in(a, false)) else { return false };
            let off = (a & (PAGE - 1)) as usize;
            let n = core::cmp::min(4096 - off, out.len() - done);
            unsafe { core::ptr::copy_nonoverlapping((f as *const u8).add(off), out.as_mut_ptr().add(done), n) };
            done += n;
            a += n as u64;
        }
        true
    }

    /// Copy into user `va`. `force` (the loader only) ignores the WRITABLE bit; ring 3 never gets it.
    pub fn copy_out(&self, va: u64, data: &[u8], force: bool) -> bool {
        let Some(end) = va.checked_add(data.len() as u64) else { return false };
        if end > CANON_MAX {
            return false;
        }
        // Validate the whole range first so a bad pointer writes nothing (SELFBUILD3: backing lazy pages on the way).
        let mut a = va & !(PAGE - 1);
        while a < end {
            match self.page_for_store(a, force) { // SELFBUILD4: a copy-on-write page is broken for the store
                Some((_, e)) if force || e & W != 0 => {}
                _ => return false,
            }
            a += PAGE;
        }
        let (mut a, mut done) = (va, 0usize);
        while done < data.len() {
            let Some((f, _)) = self.user_page(a) else { return false };
            let off = (a & (PAGE - 1)) as usize;
            let n = core::cmp::min(4096 - off, data.len() - done);
            unsafe { core::ptr::copy_nonoverlapping(data.as_ptr().add(done), (f as *mut u8).add(off), n) };
            self.mark_dirty(a); // SELFBUILD3: a kernel store into a MAP_SHARED page must reach the file
            done += n;
            a += n as u64;
        }
        true
    }

    /// Read a NUL-terminated string (≤ `max` bytes) from user memory. `None` also when the kernel heap has no place for it.
    pub fn read_cstr(&self, va: u64, max: usize) -> Option<Vec<u8>> {
        let mut v = Vec::new();
        let mut a = va;
        while v.len() < max {
            let mut b = [0u8; 1];
            if !self.copy_in(a, &mut b) {
                return None;
            }
            if b[0] == 0 {
                return Some(v);
            }
            if v.len() == v.capacity() {
                v.try_reserve(1).ok()?;
            }
            v.push(b[0]);
            a += 1;
        }
        None
    }

    /// LINUXABI2: is `[va, va+len)` entirely mapped USER+WRITABLE? (validate BEFORE a read consumes pipe/stdin bytes)
    /// SELFBUILD3: a lazy page of a writable VMA is backed here.
    pub fn writable_range(&self, va: u64, len: usize) -> bool {
        let Some(end) = va.checked_add(len as u64) else { return false };
        if end > CANON_MAX {
            return false;
        }
        let mut a = va & !(PAGE - 1);
        while a < end {
            match self.page_for_store(a, false) { // SELFBUILD4: a copy-on-write page is broken for the store
                Some((_, e)) if e & W != 0 => {}
                _ => return false,
            }
            a += PAGE;
        }
        true
    }

    /// LINUXABI2 execve: drop every user mapping but KEEP this PML4 (the task's `user_cr3` must stay valid). The kernel half
    /// is restored from the kernel's PML4, the TLB is flushed (caller is running on this space), THEN the old tables/frames are freed.
    /// The VMA list is emptied. The caller has written the MAP_SHARED pages back (`vm::AddrSpace::writeback`).
    pub fn reset(&mut self) {
        self.vm.vmas = Vec::new(); // its room too: the list of a large program is megabytes (SR10933)
        self.release();
    }

    /// Free every frame and table. Call only when no core can be running on `pml4`.
    /// The caller of a process's end has written the MAP_SHARED pages back first (`proc::gc`, `run_inner`).
    pub fn free_frames(&mut self) {
        if self.books.tables.load(Ordering::Relaxed) == 0 {
            return; // done before
        }
        self.reset();
        holders::leave(self.books.number);
        self.books.tables.store(0, Ordering::Relaxed);
        vm::free_frame(self.pml4);
    }

    /// Give back every page and every table but the top one, which is the kernel's again. With rests, and to the end, also when the task
    /// is asked to end meanwhile.
    fn release(&self) {
        let mut pace = Pace::default();
        for i in 0..512 {
            // SAFETY: the top table is whole and behind the identity map.
            let e = unsafe { *(self.pml4 as *const u64).add(i) };
            if e & (P | MINE) == P | MINE {
                // The entry goes first and with it the translations; only then are the frames under it anyone's.
                self.kernels(i);
                // SAFETY: the same tables stay loaded; the kernel's half of them is not changed.
                unsafe { memory::load_cr3(memory::current_cr3()) };
                self.free_tree(e & ADDR, 30, &mut pace);
            }
        }
        self.books.pages.store(0, Ordering::Relaxed);
        self.books.less.store(0, Ordering::Relaxed);
        self.books.tables.store(1, Ordering::Relaxed);
    }

    /// The table `tbl`, whose entries map `1 << shift` bytes each, with all it leads to that is the space's own.
    fn free_tree(&self, tbl: u64, shift: u32, pace: &mut Pace) {
        let mut n = 0;
        for i in 0..512 {
            // SAFETY: a table this space made, whole and behind the identity map, that nothing leads to any more.
            let e = unsafe { *(tbl as *const u64).add(i) };
            if shift > 12 && e & (P | MINE) == P | MINE {
                self.free_tree(e & ADDR, shift - 9, pace);
            } else if shift == 12 && e & OWN != 0 && e & (P | vm::SWN) != 0 {
                holders::drop_one(self.books.number, e & ADDR);
                vm::free_frame(e & ADDR);
                n += 1;
            }
        }
        vm::free_frame(tbl);
        self.books.pages.fetch_sub(n, Ordering::Relaxed); // so that who looks for the largest program meanwhile sees what it still has
        if pace.due((n as u64 + 1) * Pace::GIVEN) {
            crate::fs::diskwait::breathe();
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Process state
// ---------------------------------------------------------------------------------------------

pub struct LinuxProc {
    pub asp: AddrSpace,
    pub brk: u64,
    pub brk_mapped: u64,
    pub mmap_next: u64,
    pub fds: Vec<Option<FdEnt>>,
    pub fs_base: u64,
    pub cwd: String,
    pub umask: u32,
    /// nanosleep/poll deadline (ms) while a RETRY loop is waiting.
    pub sleep_until: Option<u64>,
    /// SELFBUILD1: the image path as the VFS resolved it — what `readlink("/proc/self/exe")` answers.
    pub exe: String,
    /// PATHAUTH3 R1a (SR10269): the principal this process acts as on every file door, captured ONCE when the session's
    /// root process is made (the person at the glass then, `anon` with none), copied at fork, kept across execve, never
    /// re-read: a program started by alice never becomes the next person to log in.
    pub principal: String,
    /// PATHAUTH3 R2.4 (SR10269): the image object this process runs (`/proc/self/exe` execs it, not the name).
    pub exe_obj: Option<crate::fs::openobj::ObjRef>,
}
