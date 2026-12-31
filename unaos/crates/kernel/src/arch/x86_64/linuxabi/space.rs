// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — driver
//!
//! A Linux program's address space and its record's inner part ([`AddrSpace`], [`LinuxProc`]). Moved whole out of `mod.rs` (LEDGER
//! SR10930) so that the host tests of `crates/linuxmem-host` compile this text itself, not a copy of it.

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::Ordering;

use super::fd::FdEnt;
use super::{cow, memory, vm};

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
/// SELFBUILD3 (B353): the two counts sit in `Cell`s so a kernel-side `copy_in`/`copy_out` through a shared borrow can back a
/// lazy page (`vm.rs`); `vm` is the VMA list (lazy ranges: resident only once touched).
pub struct AddrSpace {
    pub pml4: u64,
    /// Pages held (leaves with [`OWN`]), and page tables, this one included.
    /// Readable without the process's lock ([`proc::ProcInfo::held`]).
    pub(super) held: Arc<core::sync::atomic::AtomicUsize>,
    pub(super) tables: core::cell::Cell<usize>,
    pub vm: vm::Vm,
}

/// Bit 52, the system's in every entry: this space made the table the entry leads to.
pub(super) const MINE: u64 = 1 << 52;
/// Bit 52 of a leaf: this space holds the page, once.
pub(super) const OWN: u64 = 1 << 52;

impl AddrSpace {
    /// `None` = no memory for it: nothing was taken.
    pub fn new() -> Option<Self> {
        if !cow::ready() {
            return None;
        }
        let pml4 = vm::frame()?;
        let a = AddrSpace { pml4, held: Arc::new(core::sync::atomic::AtomicUsize::new(0)), tables: core::cell::Cell::new(1), vm: vm::Vm::default() };
        for i in 0..512 {
            a.kernels(i);
        }
        Some(a)
    }

    /// Entry `i` of the top table as the kernel has it. PML4[2] is the shared U1a window / the slots' private window: never inherited.
    fn kernels(&self, i: usize) {
        // SAFETY: both are whole page tables behind the identity map and `i` < 512; this space's is written by its one owner.
        unsafe {
            let k = (memory::kernel_cr3() & ADDR) as *const u64;
            *(self.pml4 as *mut u64).add(i) = if i == 2 { 0 } else { *k.add(i) };
        }
    }

    pub fn pages(&self) -> usize {
        self.held.load(Ordering::Relaxed)
    }

    /// An empty page table, a frame of the pool like any page of the process; `None` = none left.
    fn new_table(&self) -> Option<u64> {
        let f = vm::frame()?;
        self.tables.set(self.tables.get() + 1);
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

    /// Map one fresh zeroed page at `va`. `false` = already mapped, resident budget hit (SELFBUILD3: `vm::limit_pages`,
    /// the limit printed), or W+X asked.
    pub fn map_new(&mut self, va: u64, w: bool, x: bool) -> bool {
        if (w && x) || va & (PAGE - 1) != 0 || va >= CANON_MAX {
            return false;
        }
        if self.is_mapped(va) || self.raw_none(va) {
            return false;
        }
        match self.take_frame(va) {
            Ok(f) => self.install(va, f, Self::leaf_bits(w, x)),
            Err(_) => false,
        }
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

    /// Read a NUL-terminated string (≤ `max` bytes) from user memory.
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
        if self.tables.get() == 0 {
            return; // done before
        }
        self.reset();
        self.tables.set(0);
        vm::free_frame(self.pml4);
    }

    /// Give back every page and every table but the top one, which is the kernel's again.
    fn release(&self) {
        for i in 0..512 {
            // SAFETY: the top table is whole and behind the identity map.
            let e = unsafe { *(self.pml4 as *const u64).add(i) };
            if e & (P | MINE) == P | MINE {
                // The entry goes first and with it the translations; only then are the frames under it anyone's.
                self.kernels(i);
                // SAFETY: the same tables stay loaded; the kernel's half of them is not changed.
                unsafe { memory::load_cr3(memory::current_cr3()) };
                Self::free_tree(e & ADDR, 30);
            }
        }
        self.held.store(0, Ordering::Relaxed);
        self.tables.set(1);
    }

    /// The table `tbl`, whose entries map `1 << shift` bytes each, with all it leads to that is the space's own.
    fn free_tree(tbl: u64, shift: u32) {
        for i in 0..512 {
            // SAFETY: a table this space made, whole and behind the identity map, that nothing leads to any more.
            let e = unsafe { *(tbl as *const u64).add(i) };
            if shift > 12 && e & (P | MINE) == P | MINE {
                Self::free_tree(e & ADDR, shift - 9);
            } else if shift == 12 && e & OWN != 0 && e & (P | vm::SWN) != 0 {
                vm::free_frame(e & ADDR);
            }
        }
        vm::free_frame(tbl);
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
