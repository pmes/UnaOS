// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.

//! LINUXABI (rung 1 of self-hosting, ROADMAP §1c SH-5) — run a STATIC Linux x86_64 ELF as a ring-3 program.
//!
//! One process at a time. `linux <path> [args…]` reads the file, builds a PRIVATE address space (own PML4;
//! the kernel half is shared exactly like a slot's), maps the `PT_LOAD` segments at their fixed vaddrs
//! (Linux static binaries link at 0x400000, which the 16 KiB slot window cannot hold, so this layer owns
//! its page tables), builds the System V initial stack, and spawns a pinned preemptible ring-3 task named
//! [`TASK_NAME`]. The SYSCALL stub is unchanged in behaviour: `syscall_dispatch` asks
//! [`is_linux_task`] first and routes to [`dispatch`], which speaks the LINUX numbers.
//!
//! Layout (all private to the process): ELF at its own vaddrs (< 16 MiB, checked to be free RAM, never the
//! kernel image/heap); brk at [`BRK_BASE`]; anonymous/file mmaps bump up from [`MMAP_BASE`]; stack top at
//! [`STACK_TOP`] — everything but the ELF lives under PML4[2], which is NEVER inherited from the kernel.
//!
//! Memory safety: every user pointer is resolved by a SOFTWARE walk of the process's own tables
//! ([`AddrSpace::copy_in`]/[`AddrSpace::copy_out`]): the page must be present+USER (+WRITABLE for a write)
//! and the kernel touches the page through its identity-mapped frame, never through the user VA. A bad
//! pointer is `-EFAULT`, not a kernel fault.
//!
//! LINUXABI2 (rung 2): a PROCESS TABLE (`proc.rs`), fork (eager page copy), execve, wait4, pipes, dup, getdents64, stdin from the shell
//! window, files writable under `/home/<user>/` (`fd.rs`, `sys.rs`). Blocking syscalls are RETRY loops in [`dispatch`].
//!
//! Known limits: no threads/signals delivery (kill = end the task); fork copies eagerly (no CoW fault hook); FS_BASE is per-core, so every
//! process is PINNED to one core (the scheduler hook re-asserts it per switch-in); files are read through the VFS per call (SELFBUILD3; they
//! were slurped whole at open) and memory is lazy (`vm.rs`); x87/SSE state is
//! saved per process (LINUXABI3, `fpu.rs`: eager FXSAVE, CR4.OSFXSR only while a Linux task runs; no AVX); the cloned low-memory page-table copy does not see kernel mapping
//! edits made while the process runs.

pub mod elf;
pub mod fd;
pub mod fpu;
pub mod job; // SR11056: the group in front
pub mod tty; // SR10929: the terminal's settings, and the line that is not finished
pub mod keys; // SR10899: the one road from the keyboard to a program
pub mod proc;
pub mod selfbuild;
pub mod selfbuild2;
pub mod signal;
pub mod sys;
pub mod sys2;
pub mod sys3;
pub mod thread;
pub mod selfbuild3; // SELFBUILD3 (B353): `tests selfbuild3`
pub mod vm; // SELFBUILD3 (B353): lazy VMAs, the #PF hook, the resident budget, the user frame pool
pub mod cow; // SELFBUILD4 (B356): copy-on-write fork
pub mod exec; // SELFBUILD4 (B356): lazy execve images
pub mod selfbuild4; // SELFBUILD4 (B356): `tests selfbuild4`
pub mod remap; // SELFBUILD5 (B357): mremap, sigaltstack at delivery, getcpu
pub mod selfbuild5; // SELFBUILD5 (B357): `tests selfbuild5`
pub mod ldso; // SELFBUILD6 (B360): PT_INTERP programs through the shared loader core (ldso_core)
#[cfg(feature = "unafs")]
pub mod history; // UNLINKRING-SAVE (SR10262): `tests linuxhistory`
pub mod writeyield; // SR10885: `tests writeyield`
#[cfg(feature = "witness")]
pub mod spans; // SR10885: what keeps a core from its other tasks
#[cfg(all(feature = "witness", feature = "wc", feature = "login"))]
mod lockkeys; // SR10899: `tests lockkeys`
#[cfg(all(feature = "witness", feature = "wc", feature = "login"))]
mod jobwit; // SR11056: `tests linuxjobs`
#[cfg(all(feature = "witness", feature = "wc", feature = "login"))]
mod echowit; // SR10929: `tests linuxecho`
#[cfg(feature = "witness")]
mod sleepwake; // SR10885: `tests sleepwake`
#[cfg(feature = "witness")]
mod namewit; // SR10795: `tests linuxnames`
#[cfg(all(feature = "witness", feature = "unafs", feature = "tests-at-boot"))]
mod movecut; // `tests movecut`
#[cfg(all(feature = "witness", feature = "unafs", feature = "tests-at-boot"))]
pub mod writepause; // WRITEPAUSED (SR10431): `tests writepaused`
pub mod selfbuild6; // SELFBUILD6 (B360): `tests selfbuild6`
pub mod dev; // SELFBUILD7 (SR10800): /dev/null, the execute bit, the wall clock
pub mod reclock; // SELFBUILD7 (SR10803): fcntl record locks
pub mod names; // SELFBUILD7 (SR10795): what a name was, while the volume is unchanged
pub mod meta; // SELFBUILD7 (SR10796): utimensat, linkat, statfs, getrandom
pub mod pages; // SELFBUILD7 (SR10795): mapped files' pages, kept between runs
pub mod cost; // SELFBUILD7 (SR10795): where a program's time goes
pub mod calls; // SELFBUILD7 (SR10792): the last file calls that failed
#[cfg(feature = "witness")]
pub mod keptpages; // SELFBUILD7 (SR10795): `tests keptpages`
pub mod linuxmem;
pub mod memcard;
mod oom;
pub mod selfbuild7; // SELFBUILD7 (SR10794): `tests selfbuild7`
pub mod selfbuild8; // SELFBUILD8 (SR10884): `tests selfbuild8` to `selfbuild11`, the kernel's own sources
pub mod filewait; // LNXZEROPAGE (SR10336): a page's file reads, and `tests filewait`

use alloc::sync::Arc;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};

use fd::FdEnt;

use super::memory;

/// Task name — `syscall_dispatch` and `record_ring3_kill` match on it.
pub const TASK_NAME: &str = "linuxabi";
pub const PAGE: u64 = 4096;
pub const BRK_BASE: u64 = 0x0000_0100_0100_0000;
pub const BRK_MAX: u64 = MMAP_BASE - BRK_BASE; // SELFBUILD3: lazy, so the brk may grow to the first mmap window (1008 MiB)
pub const MMAP_BASE: u64 = 0x0000_0100_4000_0000;
pub const MMAP_LIMIT: u64 = 0x0000_0100_7000_0000;
pub const STACK_TOP: u64 = 0x0000_0100_8000_0000;
pub const STACK_PAGES: u64 = 128;

const P: u64 = 1;
const W: u64 = 2;
const U: u64 = 4;
const PS: u64 = 1 << 7;
const NX: u64 = 1 << 63;
const ADDR: u64 = 0x000F_FFFF_FFFF_F000;
const CANON_MAX: u64 = 0x0000_8000_0000_0000;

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
    held: Arc<core::sync::atomic::AtomicUsize>,
    tables: core::cell::Cell<usize>,
    pub vm: vm::Vm,
}

/// Bit 52, the system's in every entry: this space made the table the entry leads to.
const MINE: u64 = 1 << 52;
/// Bit 52 of a leaf: this space holds the page, once.
const OWN: u64 = 1 << 52;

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
    fn leaf_slot(&self, va: u64) -> Option<*mut u64> {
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
    fn leaf_at(&self, va: u64) -> Option<*mut u64> {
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
    fn next_leaf(&self, from: u64, hi: u64) -> Option<(u64, u64)> {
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
    fn user_page(&self, va: u64) -> Option<(u64, u64)> {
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
        self.vm.vmas.clear();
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

static ACTIVE: AtomicBool = AtomicBool::new(false);
static DONE: AtomicBool = AtomicBool::new(false);
static VIA_GROUP: AtomicBool = AtomicBool::new(false);
static EXIT_CODE: AtomicI64 = AtomicI64::new(-1);
/// `vec + 1` of a ring-3 fault that killed the ROOT process, 0 = none.
static FAULT: AtomicU64 = AtomicU64::new(0);
static FAULT_CR2: AtomicU64 = AtomicU64::new(0);
static NSYS: AtomicU64 = AtomicU64::new(0);
static ENOSYS_LIST: crate::sync::Mutex<Vec<u32>> = crate::sync::Mutex::new(Vec::new());

pub fn note_enosys(nr: u64) {
    let n = nr as u32;
    x86_64::instructions::interrupts::without_interrupts(|| {
        let mut l = ENOSYS_LIST.lock();
        if !l.contains(&n) {
            l.push(n);
            serial_println!("[linuxabi] enosys nr={}", nr);
        }
    });
}

pub fn root_exited(code: u64, group: bool) {
    VIA_GROUP.store(group, Ordering::Release);
    EXIT_CODE.store((code & 0xff) as i64, Ordering::Release);
    DONE.store(true, Ordering::Release);
}

// ---- FS_BASE per process (lock-free: read at the scheduler dispatch site) ----
static FS_TAB: [(AtomicU64, AtomicU64); thread::TASKS] = [const { (AtomicU64::new(0), AtomicU64::new(0)) }; thread::TASKS];

pub fn fs_tab_set(cr3: u64, fs: u64) {
    for (k, v) in FS_TAB.iter() {
        let cur = k.load(Ordering::Acquire);
        if cur == cr3 || (cur == 0 && k.compare_exchange(0, cr3, Ordering::AcqRel, Ordering::Acquire).is_ok()) {
            v.store(fs, Ordering::Release);
            return;
        }
    }
}

pub fn fs_tab_clear(cr3: u64) {
    for (k, v) in FS_TAB.iter() {
        if k.load(Ordering::Acquire) == cr3 {
            v.store(0, Ordering::Release);
            k.store(0, Ordering::Release);
        }
    }
}

/// Scheduler dispatch hook: the task about to run is in address space `cr3` — if it is one of ours, restore its FS_BASE.
pub fn on_dispatch(cr3: u64) {
    if !ACTIVE.load(Ordering::Acquire) {
        return;
    }
    let cr3 = thread::key_for(cr3); // SELFBUILD2: a thread's FS_BASE lives under its thread key
    for (k, v) in FS_TAB.iter() {
        if k.load(Ordering::Acquire) == cr3 {
            let fs = v.load(Ordering::Acquire);
            if fs != 0 {
                if let Ok(va) = x86_64::VirtAddr::try_new(fs) {
                    x86_64::registers::model_specific::FsBase::write(va);
                }
            }
            return;
        }
    }
}

// ---- fork child register files, keyed by the child's PML4 ----
/// SELFBUILD2: 12 registers — rbx rbp r12-r15, then rdi rsi rdx r10 r8 r9 (a thread gets its creator's; a fork child zeros).
static FORK_REGS: crate::sync::Mutex<Vec<(u64, [u64; 12])>> = crate::sync::Mutex::new(Vec::new());

pub fn push_fork_regs(key: u64, r: &[u64]) {
    let mut a = [0u64; 12];
    for (d, s) in a.iter_mut().zip(r.iter()) {
        *d = *s;
    }
    x86_64::instructions::interrupts::without_interrupts(|| FORK_REGS.lock().push((key, a)));
}

/// Called by `user_task_trampoline` (IF masked) for every first ring-3 entry: `Some` only for a fork child.
pub fn take_fork_regs(cr3: u64) -> Option<[u64; 12]> {
    if cr3 == 0 {
        return None;
    }
    let cr3 = thread::key_for(cr3); // SELFBUILD2: a new thread's registers are queued under its thread key
    let mut g = FORK_REGS.lock();
    let i = g.iter().position(|(c, _)| *c == cr3)?;
    Some(g.swap_remove(i).1)
}

/// Read user r8 (Linux arg 4) from the per-CPU scratch the SYSCALL stub parks it in (`linuxabi_r8!`).
/// MUST be the first thing `syscall_dispatch` does: the slot is a scratch, valid until IF opens.
#[inline(always)]
pub fn take_user_r8() -> u64 {
    let v: u64;
    unsafe {
        core::arch::asm!("mov {}, gs:[{o}]", out(reg) v,
            o = const super::percpu::USER_RSP_OFFSET, options(nostack, readonly, preserves_flags));
    }
    v
}

/// This task's kernel-stack top (the SYSCALL stub's frame anchor). Read BEFORE anything can block/yield.
#[inline(always)]
fn take_ktop() -> u64 {
    let v: u64;
    unsafe {
        core::arch::asm!("mov {}, gs:[{o}]", out(reg) v,
            o = const super::percpu::KERNEL_RSP_OFFSET, options(nostack, readonly, preserves_flags));
    }
    v
}

pub fn is_linux_task() -> bool {
    ACTIVE.load(Ordering::Acquire) && crate::arch::sched::current_name() == Some(TASK_NAME)
}

/// LNXZEROPAGE (SR10336): when did the calling syscall first find the disk busy? `now` if this is the first time; `None`
/// outside a Linux program. A megabyte written in 256 pieces waits [`crate::fs::diskwait::BOUND_MS`] in all, not per piece.
pub fn wait_clock(now: u64) -> Option<u64> {
    if !is_linux_task() {
        return None;
    }
    let t = &proc::cur_info()?.wait_t0;
    let _ = t.compare_exchange(0, now.max(1), Ordering::AcqRel, Ordering::Acquire);
    Some(t.load(Ordering::Acquire))
}

/// Called from `record_ring3_kill` when a Linux task faults.
pub fn note_fault(vec: u8, err: u64, cr2: u64) {
    if let Some(i) = proc::cur_info() {
        fault_line(&i, vec, err, cr2); // SELFBUILDMETAL (B367): rip/cr2/vma/path/last syscall, so a metal-only fault names itself
        if i.pid == proc::ROOT_PID.load(Ordering::Acquire) {
            FAULT_CR2.store(cr2, Ordering::Release);
            FAULT.store(vec as u64 + 1, Ordering::Release);
        }
        i.finish(vm::take_fault_sig(i.pid)); // SELFBUILD4: SIGBUS for a file page past EOF, else SIGSEGV
        thread::fault_current(&i); // SELFBUILD2: a fault takes the whole thread group
    }
}

/// The Linux syscall entry (called from `syscall_dispatch` in the task's context, IF masked by SFMASK).
pub fn dispatch(nr: u64, a0: u64, a1: u64, a2: u64, a3: u64, a4: u64, a5: u64) -> i64 {
    let ktop = take_ktop();
    let Some(info) = proc::cur_info() else { return -38 };
    NSYS.fetch_add(1, Ordering::AcqRel);
    let traced = TRACE_N.fetch_add(1, Ordering::AcqRel) < TRACE_MAX; // LINUXABI3 M5: the first TRACE_MAX syscalls of a session
    if nr == 60 || nr == 231 {
        if traced {
            serial_println!("[linux] sys={} {} pid={} a0={:#x} -> (exit)", nr, sys_name(nr), info.pid, a0);
        }
        cost::note_stack();
        thread::enter(&info, nr);
        thread::on_exit(&info, nr == 231); // SELFBUILD2: a thread's `exit` ends only that task (never returns then)
        proc::exit_current(&info, a0, nr == 231); // never returns
    }
    let args = [a0, a1, a2, a3, a4, a5];
    let t0 = cost::call_t0();
    let kind = cost::kind(nr, a1, a2);
    LAST_SYS.store(nr, Ordering::Release); // SELFBUILDMETAL (B367): the fault line's syscall=
    let lp = info.lp.clone();
    let mut blocked = false;
    let me = thread::cur(&info); // SELFBUILD2: None for a process without threads
    let call = me.as_ref().map_or(&info.call, |m| &m.call); // SR10522
    call.enter(nr);
    #[cfg(feature = "witness")]
    spans::call(true);
    let rc = loop {
        let rc = {
            let mut p = fd::lk(&lp);
            thread::sleep_in(&me, &mut p);
            p.asp.vm.disk.set(0);
            info.wait_t0.store(0, Ordering::Release);
            let r = match (sys::handle(&mut p, &info, ktop, nr, args), p.asp.vm.disk.get()) {
                (-14, d) if d != 0 => d, // LNXZEROPAGE (SR10336): the address is good; the disk did not give its page
                (r, _) => r,
            };
            info.wait_t0.store(0, Ordering::Release);
            thread::sleep_out(&me, &mut p);
            r
        };
        crate::arch::sched::kill_check_current(); // SR10528: before anything is looked up by pid, which may be the next session's by now
        crate::fs::openobj::reap(); // PATHAUTH3 R2.5 (SR10269): an orphan whose last pin this call dropped (no-op when none)
        if rc != sys::RETRY {
            break rc;
        }
        if signal::interrupts(&info, nr) {
            // SELFBUILD2 M3: a caught signal ends the blocking syscall (no SA_RESTART); the handler runs on the way out.
            thread::cancel_wait();
            {
                let mut p = fd::lk(&lp);
                thread::sleep_in(&me, &mut p);
                let left = sys::sleep_left(&mut p, nr, args);
                p.sleep_until = None;
                thread::sleep_out(&me, &mut p);
                if let Err(e) = left {
                    break e;
                }
            }
            break signal::eintr();
        }
        if !blocked {
            // LINUXABI3 M5: name every syscall that BLOCKS (always, not capped), and publish it so a timeout can say which.
            blocked = true;
            BLOCKED.store(nr + 1, Ordering::Release);
            BLOCKED_A0.store(a0, Ordering::Release);
            BLOCKED_T.store(crate::arch::ms(), Ordering::Release);
            serial_println!("[linux] sys={} {} pid={} a0={:#x} a1={:#x} a2={:#x} -> blocks", nr, sys_name(nr), info.pid, a0, a1, a2);
        }
        // would block: no lock is held now. Let the others (pipe peer, children, the verb's key pump) run.
        proc::gc();
        crate::arch::sched::kill_check_current();
        crate::arch::sched::yield_now();
    };
    if blocked {
        let _ = BLOCKED.compare_exchange(nr + 1, 0, Ordering::AcqRel, Ordering::Acquire);
    }
    if nr == 24 {
        crate::arch::sched::yield_now(); // sched_yield: here no lock is held
    }
    let rc = signal::deliver(&info, ktop, args, rc); // SELFBUILD2 M3: a pending caught signal enters its handler here
    if traced || blocked {
        serial_println!("[linux] sys={} {} pid={} a0={:#x} a1={:#x} a2={:#x} -> {}", nr, sys_name(nr), info.pid, a0, a1, a2, rc);
    }
    call.leave();
    #[cfg(feature = "witness")]
    spans::call(false);
    calls::note(info.pid, nr, rc);
    cost::call(kind, t0, blocked);
    sys::breathe();
    crate::arch::sched::kill_check_current();
    rc
}

/// The self-build fixtures, by name (`tests::selftest`'s registration asks once).
pub fn register_selfbuild(f: fn(&'static str, fn())) {
    f("selfbuild", selfbuild::selftest);
    f("selfbuild2", selfbuild2::selftest);
    f("selfbuild3", selfbuild3::selftest);
    f("selfbuild4", selfbuild4::selftest);
    f("selfbuild5", selfbuild5::selftest);
    f("selfbuild6", selfbuild6::selftest);
    f("selfbuild7", selfbuild7::selftest);
    f("selfbuild8", selfbuild8::elf_core);
    f("selfbuild9", selfbuild8::bootloader);
    f("selfbuild10", selfbuild8::kernel);
    f("selfbuild11", selfbuild8::kernel_image);
    f("linuxmem", linuxmem::selftest);
    f("writeyield", writeyield::selftest);
    #[cfg(feature = "witness")]
    f("sleepwake", sleepwake::selftest);
    #[cfg(feature = "witness")]
    f("linuxnames", namewit::selftest);
    #[cfg(all(feature = "witness", feature = "wc"))]
    f("ticketwait", namewit::ticketwait);
    #[cfg(all(feature = "witness", feature = "unafs", feature = "tests-at-boot"))]
    f("movecut", movecut::selftest);
    #[cfg(all(feature = "witness", feature = "wc", feature = "login"))]
    f("lockkeys", lockkeys::selftest);
    #[cfg(all(feature = "witness", feature = "wc", feature = "login"))]
    f("linuxecho", echowit::selftest);
    f("linuxjobs", jobwit::selftest);
    #[cfg(feature = "witness")]
    f("keptpages", keptpages::selftest);
}

// ---- LINUXABI3 M5: syscall trace + "which syscall is it stuck in" ----
const TRACE_MAX: u64 = 48;
static TRACE_N: AtomicU64 = AtomicU64::new(0);
/// `nr + 1` of the syscall a process of this session is blocked in right now (0 = none), its first arg, and since when (ms).
static BLOCKED: AtomicU64 = AtomicU64::new(0);
static BLOCKED_A0: AtomicU64 = AtomicU64::new(0);
static BLOCKED_T: AtomicU64 = AtomicU64::new(0);

/// Linux x86_64 syscall names for the trace and the FAIL line (the ones this layer answers, plus the usual libc start-up set).
pub fn sys_name(nr: u64) -> &'static str {
    match nr {
        0 => "read", 1 => "write", 2 => "open", 3 => "close", 4 => "stat", 5 => "fstat", 6 => "lstat", 7 => "poll",
        8 => "lseek", 9 => "mmap", 10 => "mprotect", 11 => "munmap", 12 => "brk", 13 => "rt_sigaction",
        14 => "rt_sigprocmask", 15 => "rt_sigreturn", 16 => "ioctl", 17 => "pread64", 19 => "readv", 20 => "writev",
        21 => "access", 22 => "pipe", 23 => "select", 24 => "sched_yield", 32 => "dup", 33 => "dup2", 35 => "nanosleep",
        39 => "getpid", 56 => "clone", 57 => "fork", 58 => "vfork", 59 => "execve", 60 => "exit", 61 => "wait4",
        62 => "kill", 63 => "uname", 72 => "fcntl", 78 => "getdents", 79 => "getcwd", 80 => "chdir", 82 => "rename",
        83 => "mkdir", 87 => "unlink", 89 => "readlink", 96 => "gettimeofday", 97 => "getrlimit", 102 => "getuid",
        104 => "getgid", 107 => "geteuid", 108 => "getegid", 109 => "setpgid", 110 => "getppid", 111 => "getpgrp",
        121 => "getpgid", 158 => "arch_prctl", 186 => "gettid", 200 => "tkill", 202 => "futex", 217 => "getdents64",
        218 => "set_tid_address", 228 => "clock_gettime", 230 => "clock_nanosleep", 231 => "exit_group",
        234 => "tgkill", 247 => "waitid", 257 => "openat", 262 => "newfstatat", 267 => "readlinkat", 269 => "faccessat",
        273 => "set_robust_list", 293 => "pipe2", 302 => "prlimit64", 318 => "getrandom", 332 => "statx", 334 => "rseq",
        131 => "sigaltstack", 157 => "prctl", 204 => "sched_getaffinity", 292 => "dup3", 52 => "getpeername", 435 => "clone3", 439 => "faccessat2", 263 => "unlinkat", // SELFBUILD1
        34 => "pause", 40 => "sendfile", 44 => "sendto", 45 => "recvfrom", 53 => "socketpair", 73 => "flock", 76 => "truncate",
        77 => "ftruncate", 130 => "rt_sigsuspend", 232 => "epoll_wait", 233 => "epoll_ctl", 281 => "epoll_pwait", 285 => "fallocate",
        284 => "eventfd", 290 => "eventfd2", 291 => "epoll_create1", 213 => "epoll_create", // SELFBUILD2
        86 => "link", 137 => "statfs", 138 => "fstatfs", 265 => "linkat", 280 => "utimensat", 235 => "utimes", 261 => "futimesat", // SELFBUILD7
        25 => "mremap", 309 => "getcpu", 28 => "madvise", // SELFBUILD5
        _ => "?",
    }
}

/// The blocked-syscall tag for a FAIL line: `read(fd=0)`, `wait4`, … (empty when nothing is blocked).
fn blocked_tag() -> String {
    let b = BLOCKED.load(Ordering::Acquire);
    if b == 0 {
        return String::new();
    }
    let nr = b - 1;
    match nr {
        0 | 1 | 3 | 5 | 16 | 17 | 72 | 217 => alloc::format!("{}(fd={})", sys_name(nr), BLOCKED_A0.load(Ordering::Acquire) as i64),
        _ => alloc::format!("{}({})", sys_name(nr), nr),
    }
}

// ---------------------------------------------------------------------------------------------
// Run one program (a SESSION: the root process and everything it forks)
// ---------------------------------------------------------------------------------------------

pub struct Report {
    pub pass: bool,
    pub exit: String,
    pub nsys: u64,
    pub enosys: Vec<u32>,
    pub ms: u64,
    pub forks: u64,
    pub child_ok: u64,
    /// LINUXABI3 M5: the syscall a process was blocked in when the session timed out / was interrupted (empty otherwise).
    pub blocked: String,
}

impl Report {
    pub fn witness(&self, path: &str) -> String {
        let mut e = String::new();
        for (i, n) in self.enosys.iter().enumerate() {
            if i > 0 {
                e.push(',');
            }
            e.push_str(&alloc::format!("{}", n));
        }
        let blk = if self.blocked.is_empty() { String::new() } else { alloc::format!(" blocked={}", self.blocked) };
        alloc::format!(
            ":: LINUXABI: path={} exit={} syscalls={} enosys=[{}] ms={}{} -> {} ::",
            path, self.exit, self.nsys, e, self.ms, blk, if self.pass { "PASS" } else { "FAIL" }
        )
    }
}

/// Load `path` as a static Linux ELF and run its session to completion (or `deadline_ms`). `interactive` pumps the keyboard into
/// the session's stdin; `out` receives each completed line of the session's stdout/stderr.
pub fn run_path(path: &str, argv: &[&str], deadline_ms: u64, interactive: bool, out: &mut dyn FnMut(&str)) -> Result<Report, String> {
    // Held until ACTIVE is given back (SR10929): Ctrl-C meanwhile, a second one too, ends the run and never the task that must clean up.
    let Some(keys) = keys::Keys::begin(interactive) else { return Err(String::from("interrupted")) };
    if ACTIVE.swap(true, Ordering::AcqRel) {
        return Err(String::from("another Linux program is running (one session at a time)"));
    }
    settle_left(); // F75 (SR10530): a lock of a program that is gone is free before this one asks
    let r = run_inner(path, argv, deadline_ms, interactive, &keys, out);
    ACTIVE.store(false, Ordering::Release);
    r
}

fn drain_out(pend: &mut String, out: &mut dyn FnMut(&str), flush: bool) {
    let b = fd::out_take();
    if !b.is_empty() {
        pend.push_str(&String::from_utf8_lossy(&b));
    }
    while let Some(i) = pend.find('\n') {
        let line: String = String::from(pend[..i].trim_end_matches('\r'));
        out(&line);
        pend.drain(..=i);
    }
    if flush && !pend.is_empty() {
        let l = core::mem::take(pend);
        out(&l);
    }
}

/// The verb's key pump: edits one line and, on Enter, hands it to the session's stdin. `true` = Ctrl-C. SR10899: it takes only the keys that
/// the desktop's route left to the shell window (keys.rs), never the lock screen's.
fn pump_keys(keys: &keys::Keys, edit: &mut String, pend: &mut String, out: &mut dyn FnMut(&str)) -> bool {
    for _ in 0..64 {
        if keys.stopped() {
            return true;
        }
        if tty::flush_asked() {
            edit.clear();
        }
        let t = tty::now();
        if !t.has(tty::ICANON) && !edit.is_empty() {
            fd::stdin_push(core::mem::take(edit).as_bytes()); // the program reads keys now: what was typed of a line is its
        }
        let Some(c) = keys.next() else { return false };
        if !t.intr(c) && !t.has(tty::ICANON) {
            let c = t.raw(c);
            fd::stdin_push(&[c]);
            if t.has(tty::ECHO) && matches!(c, b' '..=b'~' | b'\n') {
                pend.push(c as char);
            }
            continue;
        }
        {
            match c {
                _ if t.intr(c) => {
                    edit.clear(); // what was typed and not read goes, as with any terminal
                    fd::stdin_clear();
                    if job::interrupt() {
                        return true;
                    }
                }
                _ if t.eof(c) => {
                    // LINUXABI3 M5: Ctrl-D — a partial line is sent as-is (no newline); on an empty line it is end of input.
                    if edit.is_empty() {
                        fd::stdin_eof_set();
                    } else {
                        if t.has(tty::ECHO) {
                            pend.push_str(edit);
                        }
                        fd::stdin_push(core::mem::take(edit).as_bytes());
                    }
                }
                b'\n' | b'\r' => {
                    if t.has(tty::ECHO) {
                        pend.push_str(edit);
                        pend.push('\n'); // the echo: prompt-so-far + what was typed
                    } else if t.has(tty::ECHONL) {
                        pend.push('\n');
                    }
                    let mut l = core::mem::take(edit);
                    l.push('\n');
                    fd::stdin_push(l.as_bytes());
                    drain_out(pend, out, false);
                }
                _ if t.erase(c) => {
                    edit.pop();
                }
                _ if t.kill(c) => edit.clear(),
                0x20..=0x7e => {
                    if edit.len() < 1024 {
                        edit.push(c as char);
                    }
                }
                _ => {}
            }
        }
    }
    false
}

fn run_inner(path: &str, argv: &[&str], deadline_ms: u64, interactive: bool, keys: &keys::Keys, out: &mut dyn FnMut(&str)) -> Result<Report, String> {
    let dynfull = crate::shell::vfs_path(path); // SELFBUILD6: a PT_INTERP program goes through the loader (ldso.rs)
    let principal = sys::who(); // F57 (SR10509): and none starts while the Log Out ends them
    if session_closed(&principal) {
        return Err(String::from(CLOSED));
    }
    // PATHAUTH3 R1a (SR10269): captured here, once; every door of the session's processes acts as it
    let Some(mut asp) = AddrSpace::new() else { return Err(String::from("not enough memory to start a program (-ENOMEM)")) };
    asp.vm.who = principal.clone();
    // PATHAUTH3 R2.4 (SR10269): bind the image object as the captured principal before anything is built from it.
    let pin = match exec::bind(&dynfull, &principal) {
        Ok(x) => x,
        Err(e) => {
            asp.free_frames();
            return Err(alloc::format!("{}: {} ({})", dynfull, if e == -13 { "refused" } else if e == -2 { "no such file or not readable" } else { "read failed" }, match e { -13 => "-EACCES", -2 => "-ENOENT", _ => "-EIO" }));
        }
    };
    let dynamic = match ldso::wants(&pin) {
        Ok(d) => d,
        Err(e) => {
            asp.free_frames();
            return Err(alloc::format!("{}: read failed ({})", dynfull, if e == -11 { "-EAGAIN" } else { "-EIO" }));
        }
    };
    let (full, plan) = if dynamic {
        match ldso::load(&mut asp, &pin, &principal) {
            Ok(plan) => (dynfull, plan),
            Err(e) => {
                ldso::forget(asp.pml4);
                asp.free_frames();
                return Err(e);
            }
        }
    } else {
        let img = match exec::image(&pin) { // SELFBUILD4: the head only; the image pages in through file VMAs (exec.rs)
            Ok(i) => i,
            Err(e) => {
                asp.free_frames();
                return Err(e);
            }
        };
        exec::begin(&img);
        if let Err(e) = exec::load(&mut asp, &img) {
            asp.free_frames();
            return Err(String::from(e));
        }
        (img.full, img.plan)
    };
    let envp = ["PATH=/apps:/", "HOME=/", "TERM=linux"];
    let sp = match elf::build_stack(&mut asp, &plan, &full, argv, &envp) {
        Ok(s) => s,
        Err(e) => {
            asp.free_frames();
            return Err(String::from(e));
        }
    };
    serial_println!(
        "[linuxabi] load path={} segs={} entry={:#x} stack={:#x} brk={:#x}",
        full, plan.segs.len(), plan.entry, sp, BRK_BASE
    );
    let con = fd::Desc::new(fd::Kind::Console, 0);
    let mut fds: Vec<Option<FdEnt>> = Vec::new();
    for _ in 0..3 {
        fds.push(Some(FdEnt { d: con.clone(), cloexec: false }));
    }
    drop(con);
    DONE.store(false, Ordering::Release);
    VIA_GROUP.store(false, Ordering::Release);
    EXIT_CODE.store(-1, Ordering::Release);
    FAULT.store(0, Ordering::Release);
    NSYS.store(0, Ordering::Release);
    TRACE_N.store(0, Ordering::Release);
    BLOCKED.store(0, Ordering::Release);
    let _ = fd::stdin_eof_take();
    ENOSYS_LIST.lock().clear();
    proc::reset_session();
    let _ = fd::out_take();
    let kill = Arc::new(crate::arch::sched::KillSwitch::new());
    let pid = proc::new_pid();
    proc::ROOT_PID.store(pid, Ordering::Release);
    let cwd = crate::shell::cwd_now();
    let root = proc::make_info(pid, 0, pid, asp, kill.clone(), |asp| LinuxProc {
        asp,
        brk: BRK_BASE,
        brk_mapped: BRK_BASE,
        mmap_next: MMAP_BASE,
        fds,
        fs_base: 0,
        cwd,
        umask: 0o022,
        sleep_until: None,
        exe: full.clone(),
        principal: principal.clone(),
        exe_obj: Some(pin.clone()),
    });
    let pml4 = root.pml4;
    proc::register(root.clone());
    // F62 (SR10514): the Log Out marks the principal, then walks the table: it saw this process, or the mark is seen here.
    if session_closed(&principal) {
        {
            let mut lp = root.lp.lock();
            lp.fds.clear();
            lp.exe_obj = None;
            lp.asp.free_frames();
            root.freed.store(true, Ordering::Release);
            root.finish(9);
        }
        fs_tab_clear(pml4);
        fpu::release_slot(pml4);
        thread::release_all(pid, pml4);
        ldso::forget(pml4);
        proc::reset_session();
        crate::fs::openobj::reap();
        serial_println!("[linuxabi] pid={} not started: its session ended while it was loaded", pid);
        return Err(String::from(CLOSED));
    }
    memcard::begin();
    let t0 = crate::arch::ms();
    // Pinned to THIS core (not CPU_AUTO): FS_BASE is per-core state; the dispatch hook re-asserts it per switch-in.
    let cpu = crate::arch::percpu::this_cpu().cpu_index as usize;
    let _tid = crate::arch::sched::spawn_user_preemptible(TASK_NAME, plan.entry, sp, cpu, pml4, kill.clone());
    let deadline = crate::arch::ticks() + deadline_ms;
    let (mut pend, mut edit) = (String::new(), String::new());
    let mut line = tty::Line::begin(interactive);
    let mut ctrl_c = false;
    let mut hinted = false;
    while root.is_live() && crate::arch::ticks() < deadline && !ctrl_c && !proc::is_left(&root) {
        proc::gc();
        drain_out(&mut pend, out, false);
        ctrl_c = memcard::look() | keys.stopped();
        if interactive {
            ctrl_c |= pump_keys(keys, &mut edit, &mut pend, out);
            line.show(&pend, &edit);
            // LINUXABI3 M5: a program waiting on stdin is not a hang — say so once, after 1 s, with any half-printed prompt shown.
            if !hinted && !line.on() && edit.is_empty() && BLOCKED.load(Ordering::Acquire) == 1 && BLOCKED_A0.load(Ordering::Acquire) == 0
                && !fd::stdin_has_data() && crate::arch::ms().saturating_sub(BLOCKED_T.load(Ordering::Acquire)) >= 1000
            {
                hinted = true;
                drain_out(&mut pend, out, true);
                out("(linux: the program is waiting for a line on stdin: type it + Enter; Ctrl-D = end of input, Ctrl-C = stop)");
            }
        }
        crate::arch::sched::yield_now();
    }
    drop(line); // the shell has its prompt back
    let timed_out = root.is_live();
    let blocked = if timed_out { blocked_tag() } else { String::new() };
    // Let the finishing tasks leave their CR3 (sched::exit) before any table is freed.
    let settle = crate::arch::ticks() + 50;
    while crate::arch::ticks() < settle {
        drain_out(&mut pend, out, false);
        crate::arch::sched::yield_now();
    }
    // The session is the root's lifetime: end every survivor.
    let all = proc::snapshot();
    for i in all.iter().filter(|i| i.is_live()) {
        i.kill.request();
    }
    let kd = crate::arch::ticks() + 500;
    let mut safe_to_free = true;
    for i in all.iter() {
        let was_killed = !i.freed.load(Ordering::Acquire) && i.state.load(Ordering::Acquire) == -1;
        if was_killed {
            while !i.kill.is_reaped() && crate::arch::ticks() < kd {
                crate::arch::sched::yield_now();
            }
            if !i.kill.is_reaped() {
                safe_to_free = false;
            }
        }
    }
    if !thread::wait_all(kd) {
        safe_to_free = false; // SELFBUILD2: a thread task still on the tables
    }
    let ms = crate::arch::ms().saturating_sub(t0);
    drain_out(&mut pend, out, true);
    let fault = FAULT.load(Ordering::Acquire);
    let st = root.state.load(Ordering::Acquire);
    let exit = if timed_out {
        String::from(if ctrl_c { "INTERRUPTED" } else if proc::is_left(&root) { "SIG9" } else { "TIMEOUT" })
    } else if fault != 0 {
        alloc::format!("FAULT(vec={} cr2={:#x})", fault - 1, FAULT_CR2.load(Ordering::Acquire))
    } else if st >= 256 || st == 0 {
        alloc::format!("{}", st >> 8)
    } else {
        alloc::format!("SIG{}", st)
    };
    let (forks, child_ok) = (proc::FORKS.load(Ordering::Acquire), proc::CHILD_EXIT_OK.load(Ordering::Acquire));
    let nsys = NSYS.load(Ordering::Acquire);
    let enosys = ENOSYS_LIST.lock().clone();
    let mut lost = vm::Home::default();
    for i in proc::snapshot() {
        if !i.freed.load(Ordering::Acquire) {
            if safe_to_free {
                // LNXZEROPAGE (SR10336): a task ended while it slept for the disk may have died holding this: leak, never spin
                if let Some(mut lp) = i.lp.try_lock() {
                    lp.fds.clear();
                    lp.exe_obj = None; // F75 (SR10530): an ended task's stack keeps the process itself
                    lost.join(lp.asp.writeback(0, CANON_MAX, Some(&mut crate::fs::diskwait::Wait::new()))); // the last chance: bounded, then said
                    lp.asp.free_frames();
                    i.freed.store(true, Ordering::Release); // under its lock: `write_home` takes nothing from it any more
                } else {
                    serial_println!("[linuxabi] pid={} ended holding its own lock: its memory is not given back", i.pid);
                }
            } else {
                proc::left_add(&i, crate::arch::ms()); // leak the space rather than free tables a still-live task may be running on; its files go when its call returns (`settle_left`)
            }
            fs_tab_clear(i.pml4);
            fpu::release_slot(i.pml4); // LINUXABI3
            thread::release_all(i.pid, i.pml4); // SELFBUILD2: thread keys, waiters, signal state
            ldso::forget(i.pml4); // SELFBUILD6: the session's loader state
        }
    }
    lost.tell(&root.owner);
    proc::reset_session();
    crate::fs::openobj::reap(); // PATHAUTH3 R2.5 (SR10269): the session's pins are gone; so are its orphans
    x86_64::instructions::interrupts::without_interrupts(|| FORK_REGS.lock().clear());
    x86_64::instructions::interrupts::without_interrupts(|| fd::STDIN.lock().clear());
    Ok(Report { pass: !timed_out && VIA_GROUP.load(Ordering::Acquire) && fault == 0, exit, nsys, enosys, ms, forks, child_ok, blocked })
}

// ---------------------------------------------------------------------------------------------
// Shell verb + `tests linuxabi` / `tests linuxabi2`
// ---------------------------------------------------------------------------------------------

/// `linux <path> [args…]` — runs interactively, for as long as the program does: the verb hands the shell window's keys to its stdin; Ctrl-C
/// or closing the window ends it.
pub fn shell_verb(args: &[&str], console: &mut crate::console::Console) {
    let Some(&path) = args.first() else {
        console.println("usage: linux <path> [args...]   (run a static Linux x86_64 ELF; Ctrl-C ends it)");
        return;
    };
    // LINUXABI3: busybox picks its applet from argv[0]'s basename and accepts only names starting with lowercase "busybox";
    // the FAT 8.3 name reads BUSYBOX.LNX, so hand it "busybox" (then `linux /apps/BUSYBOX.LNX ls /` runs the ls applet).
    let mut argv: Vec<&str> = args.to_vec();
    if is_busybox(path) {
        argv[0] = "busybox";
    }
    report(path, &argv, console);
}

fn is_busybox(path: &str) -> bool {
    let base = path.rsplit('/').next().unwrap_or(path);
    base.len() >= 7 && base.as_bytes()[..7].eq_ignore_ascii_case(b"busybox")
}

fn report(path: &str, argv: &[&str], console: &mut crate::console::Console) {
    let session = crate::fs::pathauth::session_gen();
    let res = {
        let mut sink = |l: &str| console.println(l);
        run_path(path, argv, u64::MAX / 2, true, &mut sink) // SR10898: no time limit; Ctrl-C, closing the shell window or Log Out ends it
    };
    match res {
        Ok(r) => {
            let mut w = r.witness(path);
            if r.exit == "INTERRUPTED" || (r.exit == "SIG9" && crate::fs::pathauth::session_gen() != session) {
                w = w.replace("-> FAIL ::", "-> ENDED ::"); // by Ctrl-C, a closed window or Log Out: the person ended it, it did not fail
            }
            console.println(&w);
            serial_println!("{}", w);
        }
        Err(e) => {
            console.println(&alloc::format!("linux: {}", e));
            serial_println!(":: LINUXABI: path={} exit=? syscalls=0 enosys=[] ms=0 -> FAIL ({}) ::", path, e);
        }
    }
}

/// `tests linuxabi` — run `/apps/HELLO.LNX`. Absent fixture = SKIP (staging is the arroyo/builder lane's).
pub fn selftest() {
    const P: &str = "/apps/HELLO.LNX";
    match run_path(P, &[P], 5_000, false, &mut |_| {}) {
        Ok(r) => serial_println!("{}", r.witness(P)),
        Err(e) if e.contains("-ENOENT") => {
            serial_println!(":: LINUXABI: path={} exit=? syscalls=0 enosys=[] ms=0 -> SKIP reason=fixture-not-staged ::", P)
        }
        Err(e) => serial_println!(":: LINUXABI: path={} exit=? syscalls=0 enosys=[] ms=0 -> FAIL ({}) ::", P, e),
    }
    selfbuild::kat(); // SELFBUILD1 M2: the syscall known-answer tests (second witness, `:: LINUXABI-KAT:`)
}

/// `tests linuxabi2` — `PIPE.LNX` (fork + pipe + wait4) and `LS.LNX` (stdin line + getdents64 over `/`).
pub fn selftest2() {
    const PIPE: &str = "/apps/PIPE.LNX";
    const LS: &str = "/apps/LS.LNX";
    let mut cap1 = String::new();
    let r1 = run_path(PIPE, &[PIPE], 5_000, false, &mut |l| {
        cap1.push_str(l);
        cap1.push('\n');
    });
    let mut cap2 = String::new();
    fd::stdin_push(b"hello-stdin\n");
    let r2 = run_path(LS, &[LS], 5_000, false, &mut |l| {
        cap2.push_str(l);
        cap2.push('\n');
    });
    fd::stdin_take_line(1 << 16);
    let missing = |r: &Result<Report, String>| matches!(r, Err(e) if e.contains("-ENOENT"));
    // LINUXABI3 M5: a non-passing run prints its own witness first, which names the syscall it was blocked in on a timeout.
    for (r, path) in [(&r1, PIPE), (&r2, LS)] {
        if let Ok(rep) = r {
            if !rep.pass {
                serial_println!("{}", rep.witness(path));
            }
        }
    }
    if missing(&r1) || missing(&r2) {
        serial_println!(":: LINUXABI2: fork_ok=0 pipe_ok=0 dents=0 stdin=0 -> SKIP reason=fixtures-not-staged ::");
        return;
    }
    let (mut fork_ok, mut pipe_ok) = (false, false);
    match &r1 {
        Ok(r) => {
            fork_ok = r.forks >= 1 && r.child_ok >= 1;
            pipe_ok = r.pass && r.exit == "0" && cap1.contains("ping");
        }
        Err(e) => serial_println!("[linuxabi] PIPE.LNX: {}", e),
    }
    let (mut dents, mut stdin_ok) = (0usize, false);
    match &r2 {
        Ok(r) => {
            let mut it = cap2.lines();
            stdin_ok = it.next() == Some("hello-stdin");
            dents = it.filter(|l| !l.is_empty()).count();
            if !r.pass {
                dents = 0;
            }
        }
        Err(e) => serial_println!("[linuxabi] LS.LNX: {}", e),
    }
    let pass = fork_ok && pipe_ok && dents >= 3 && stdin_ok;
    serial_println!(
        ":: LINUXABI2: fork_ok={} pipe_ok={} dents={} stdin={} -> {} ::",
        fork_ok as u8, pipe_ok as u8, dents, stdin_ok as u8, if pass { "PASS" } else { "FAIL" }
    );
}

/// `tests linuxabi3` — `SSE.LNX` (SSE/SSE2 in ring 3, MXCSR, a 64-byte SSE memcpy, then two forks that verify inherited xmm8..15,
/// mutate them across context switches and re-verify; the parent re-verifies its own after reaping) and, when an operator staged one,
/// a static musl `BUSYBOX.LNX ls /`. Absent SSE.LNX = SKIP (staging is the arroyo/builder lane's); absent busybox = `busybox=skip`.
pub fn selftest3() {
    const SSE: &str = "/apps/SSE.LNX";
    const BB: &str = "/apps/BUSYBOX.LNX";
    let r0 = fpu::RESTORES.load(Ordering::Relaxed);
    let (s0, k0, f0) = (fpu::SAVES.load(Ordering::Relaxed), fpu::FORK_COPIES.load(Ordering::Relaxed), fpu::CR4_FLIPS.load(Ordering::Relaxed));
    let mut cap = String::new();
    let r = run_path(SSE, &[SSE], 5_000, false, &mut |l| {
        cap.push_str(l);
        cap.push('\n');
    });
    if matches!(&r, Err(e) if e.contains("-ENOENT")) {
        serial_println!(":: LINUXABI3: cr4=? save=fx sse_lnx=skip fork_fp=skip busybox=skip -> SKIP reason=fixture-not-staged ::");
        return;
    }
    let (mut sse_ok, mut fork_fp) = (false, false);
    match &r {
        Ok(rep) => {
            let clean = rep.pass && rep.exit == "0";
            sse_ok = clean && cap.lines().any(|l| l == "sse ok");
            fork_fp = clean && rep.forks >= 2 && rep.child_ok >= 2;
            if !clean {
                // SSE.LNX exits with the id of the check that failed: 11-16 parent (11 paddd, 12/13 cvt*, 14 initial MXCSR,
                // 15 parent xmm8..15 after the children, 16 MXCSR after the switches, 17 fork, 18/19 wait4), 21/22 a child.
                serial_println!("[linuxabi] SSE.LNX exit={} forks={} child_ok={} blocked={}", rep.exit, rep.forks, rep.child_ok, rep.blocked);
            }
        }
        Err(e) => serial_println!("[linuxabi] SSE.LNX: {}", e),
    }
    let restores = fpu::RESTORES.load(Ordering::Relaxed).wrapping_sub(r0);
    let mut cap2 = String::new();
    let rb = run_path(BB, &["busybox", "ls", "/"], 5_000, false, &mut |l| {
        cap2.push_str(l);
        cap2.push('\n');
    });
    let busybox = match &rb {
        Err(e) if e.contains("-ENOENT") => "skip",
        Ok(rep) if rep.pass && rep.exit == "0" && cap2.lines().filter(|l| !l.is_empty()).count() >= 3 => "ok",
        Ok(rep) => {
            serial_println!("{}", rep.witness(BB));
            "fail"
        }
        Err(e) => {
            serial_println!("[linuxabi] BUSYBOX.LNX: {}", e);
            "fail"
        }
    };
    let slots = fpu::in_use();
    serial_println!(
        "[linuxabi] fpu restores={} saves={} fork_copies={} cr4_flips={} slots_in_use_after={}",
        restores,
        fpu::SAVES.load(Ordering::Relaxed).wrapping_sub(s0),
        fpu::FORK_COPIES.load(Ordering::Relaxed).wrapping_sub(k0),
        fpu::CR4_FLIPS.load(Ordering::Relaxed).wrapping_sub(f0),
        slots
    );
    let ok = |b: bool| if b { "ok" } else { "fail" };
    let pass = sse_ok && fork_fp && busybox != "fail" && restores > 0 && slots == 0;
    serial_println!(
        ":: LINUXABI3: cr4={} save=fx sse_lnx={} fork_fp={} busybox={} -> {} ::",
        if restores > 0 { "osfxsr" } else { "off" },
        ok(sse_ok),
        ok(fork_fp),
        busybox,
        if pass { "PASS" } else { "FAIL" }
    );
}

/// SELFBUILD2: the FS_BASE recorded for thread key `key` (`None` = no entry).
pub fn fs_tab_get(key: u64) -> Option<u64> {
    FS_TAB.iter().find(|(k, _)| k.load(Ordering::Acquire) == key).map(|(_, v)| v.load(Ordering::Acquire))
}

/// SELFBUILDMETAL (B367): where the SYSCALL stub parks the user's six ARGUMENT registers on the task's kernel stack, as
/// `ktop - off`, in register order rdi rsi rdx r10 r8 r9 (under the rcx/r11/rsp/callee-saved frame at ktop-8..ktop-80). The
/// stub pops them back on the way out, so a write here is what ring 3 sees after the syscall: `execve` zeroes them, `rt_sigreturn`
/// reloads them from the `ucontext`, `fork` hands them to the child (Linux keeps every GPR but rax/rcx/r11 across a syscall).
pub const FRAME_ARGS: [u64; 6] = [88, 96, 104, 112, 120, 128];

/// SELFBUILDMETAL: the user's argument registers as the stub saved them (rdi rsi rdx r10 r8 r9).
pub fn frame_args(ktop: u64) -> [u64; 6] {
    FRAME_ARGS.map(|off| unsafe { *((ktop - off) as *const u64) })
}

/// SELFBUILDMETAL: overwrite the argument registers ring 3 gets back from this syscall.
pub fn set_frame_args(ktop: u64, v: [u64; 6]) {
    for (off, x) in FRAME_ARGS.iter().zip(v) {
        unsafe { *((ktop - off) as *mut u64) = x };
    }
}

// ---- SELFBUILDMETAL (B367): the fault line ----
/// The last syscall number a Linux task of this session entered (the fault line's `syscall=`).
static LAST_SYS: AtomicU64 = AtomicU64::new(u64::MAX);
/// The ring-3 rip of the fault being reported, parked by `interrupts::ring3_fault_kill` just before `record_ring3_kill`.
static FAULT_RIP: AtomicU64 = AtomicU64::new(0);

/// Called by `ring3_fault_kill` (IF=0) before the kill is recorded: the faulting rip for [`fault_line`].
pub fn note_fault_rip(rip: u64) {
    FAULT_RIP.store(rip, Ordering::Release);
}

/// `[linuxabi] fault pid= vec= err= rip= cr2= vma=<lo>-<hi> <rwxsp>|none rip_vma=… path=<file or exe> syscall=<nr> <name> nsys=`
/// — one line per fatal Linux-task fault, with what the RING-3 FAULT line cannot say: which mapping the address and the rip
/// fell in, the program, and the syscall it last made. Fault context: the process lock is only TRIED (a thread holding it =
/// `vma=locked`), never waited for.
fn fault_line(i: &proc::ProcInfo, vec: u8, err: u64, cr2: u64) {
    let rip = FAULT_RIP.swap(0, Ordering::AcqRel);
    let nr = LAST_SYS.load(Ordering::Acquire);
    let desc = |p: &LinuxProc, va: u64| -> String {
        match p.asp.vm.find(va) {
            Some(v) => alloc::format!(
                "{:#x}-{:#x} {}{}{}{}",
                v.start,
                v.end,
                if v.r { 'r' } else { '-' },
                if v.w { 'w' } else { '-' },
                if v.x { 'x' } else { '-' },
                if v.shared { 's' } else { 'p' }
            ),
            None => String::from("none"),
        }
    };
    let (vma, rvma, path) = match i.lp.try_lock() {
        Some(p) => {
            let path = p.asp.vm.find(cr2).and_then(|v| v.file.as_ref().map(|f| f.path.as_str().into())).unwrap_or_else(|| p.exe.clone());
            (desc(&p, cr2), desc(&p, rip), path)
        }
        None => (String::from("locked"), String::from("locked"), String::from("?")),
    };
    serial_println!(
        "[linuxabi] fault pid={} vec={} err={:#x} rip={:#x} cr2={:#x} vma={} rip_vma={} path={} syscall={} {} nsys={}",
        i.pid,
        vec,
        err,
        rip,
        cr2,
        vma,
        rvma,
        path,
        nr as i64,
        if nr == u64::MAX { "-" } else { sys_name(nr) },
        NSYS.load(Ordering::Acquire)
    );
}

/// PATHAUTH3 R2.12 (SR10269): logout ends the closing session's Linux programs. Every live process whose captured
/// principal is `closing` is asked to end (the run's own loop frees it, and its MAP_SHARED pages are written back as
/// that principal through their pins). The count asked.
///
/// Review c10cdcc19 C6: the principal is marked ENDED first, so a fork, vfork, clone or clone3 by any of its processes
/// answers -EAGAIN from then on (no child is made between the walk and the kill); then the walk repeats until no live
/// process carries it, for at most `END_BOUND_MS`. At the bound, the processes still running stay asked to end, the
/// mark stays (they can make no child), and the line says how many were left. The mark is lifted when the principal's
/// next session opens (`session_begin`).
///
/// Every pass asks the leader AND every other thread (review dfa26850e C1: each thread has its own kill switch, and a
/// threaded program's siblings outlive a reaped leader). A process is left while any task of it is still there
/// ([`thread::still_there`]). Whose it is is read outside its `lp` lock, which a syscall may hold for as long
/// as the disk keeps it waiting (LNXZEROPAGE SR10336).
/// Returns (distinct processes asked, processes left at the bound).
pub fn end_for(closing: &str) -> (usize, usize) {
    x86_64::instructions::interrupts::without_interrupts(|| {
        let mut g = ENDED.lock();
        if !g.iter().any(|e| e.0 == closing) {
            g.push((String::from(closing), false));
        }
    });
    let (deadline, t0) = (crate::arch::ticks() + END_BOUND_MS, crate::arch::ms());
    let mut asked: Vec<u32> = Vec::new();
    loop {
        let mut left = 0usize;
        for i in proc::snapshot().iter().filter(|i| thread::still_there(i)) {
            if !asked.contains(&i.pid) {
                if i.owner != closing {
                    continue;
                }
                asked.push(i.pid);
            }
            left += 1;
            i.kill.request();
            thread::kill_group(i.pid);
        }
        if left == 0 {
            write_home(closing);
            return (asked.len(), 0);
        }
        if crate::arch::ticks() >= deadline {
            for i in proc::snapshot().iter().filter(|i| asked.contains(&i.pid)) {
                proc::left_add(i, t0);
            }
            serial_println!("[linuxabi] session-end principal={} asked={} left={} reason=bound ms={} (killed: each ends with the call it is in)", closing, asked.len(), left, END_BOUND_MS);
            write_home(closing);
            return (asked.len(), left);
        }
        crate::arch::sched::yield_now();
    }
}

/// F57 (LEDGER SR10509): the changed pages of the mapped files of `closing`'s ended processes go to their files HERE, while the
/// session and its disks still stand; the run's own loop, which would write them, may come after the Log Out. A busy disk, or a
/// process still leaving, is waited for within one bound. What did not get home is told (`Home::tell`).
fn write_home(closing: &str) {
    let deadline = crate::arch::ticks() + END_BOUND_MS;
    let mut lost = vm::Home::default();
    for i in proc::snapshot().iter().filter(|i| i.owner == closing) {
        loop {
            let now = crate::arch::ticks();
            if i.freed.load(Ordering::Acquire) {
                break; // its run wrote them, and said what was lost
            }
            let over = thread::proc_reaped(i) || (!i.is_live() && now >= i.exit_tick.load(Ordering::Acquire) + 50 && thread::all_gone(i.pid));
            if over {
                if let Some(lp) = i.lp.try_lock() {
                    if i.freed.load(Ordering::Acquire) {
                        break;
                    }
                    let h = lp.asp.writeback(0, CANON_MAX, None);
                    if !h.is_busy() || now >= deadline {
                        lost.join(h);
                        break;
                    }
                }
            }
            if now >= deadline {
                serial_println!("[linuxabi] pid={} still leaving at log out: its mapped files are not written yet", i.pid);
                break; // its run writes them when it ends, and tells
            }
            crate::arch::sched::yield_now();
        }
    }
    lost.tell(closing);
}

/// How long `end_for` waits for the closing principal's processes to go.
const END_BOUND_MS: u64 = 2_000;

/// Principals whose session ends (`false`) or is over (`true`): their processes may make no child.
static ENDED: crate::sync::Mutex<Vec<(String, bool)>> = crate::sync::Mutex::new(Vec::new());

/// Has `principal`'s session ended (its processes may make no child)?
pub fn principal_ended(principal: &str) -> bool {
    x86_64::instructions::interrupts::without_interrupts(|| ENDED.lock().iter().any(|e| e.0 == principal))
}

const CLOSED: &str = "the session is ending";

/// F62 (SR10514): may no program of `principal` start? Its Log Out runs, or is over and the session now is not its own.
fn session_closed(principal: &str) -> bool {
    closing_now(principal) || (principal_ended(principal) && sys::who() != principal)
}

/// SR10515, SR10528: a sign-in never waits for the last session. A killed program does not get back to its own code; what can
/// still be alive is the one kernel call it is in, which ends as the person it was started for. The log names those calls.
pub fn left_behind() {
    for i in proc::snapshot().iter().filter(|i| principal_ended(&i.owner) && thread::still_there(i)) {
        i.kill.request();
        thread::kill_group(i.pid);
        proc::left_add(i, crate::arch::ms());
    }
    if hung() {
        proc::left_say();
    }
}

/// Is a killed program still in a kernel call (SR10521)?
pub fn hung() -> bool {
    settle_left();
    proc::left_in_call()
}

/// A killed program whose call has returned gives back its open files, also while nobody runs a Linux program.
pub fn settle_left() {
    if proc::left_any() && proc::left_settle() {
        crate::fs::openobj::reap();
    }
}

/// SR10528: is the current task a Linux program's that is being ended? It starts nothing new on a person's disk.
pub fn dying() -> bool {
    crate::arch::sched::current_kill_armed() && crate::arch::sched::current_name() == Some(TASK_NAME)
}

/// Is `principal`'s session being ended just now? Its programs still write their pages (F57).
fn closing_now(principal: &str) -> bool {
    x86_64::instructions::interrupts::without_interrupts(|| ENDED.lock().iter().any(|e| e.0 == principal && !e.1))
}

/// The Log Out is past `principal`'s last write: nothing of the closed session gets its home by name any more.
pub fn session_over(principal: &str) {
    x86_64::instructions::interrupts::without_interrupts(|| ENDED.lock().iter_mut().filter(|e| e.0 == principal).for_each(|e| e.1 = true));
}

/// Is `principal`'s session over, with no new one since?
pub fn principal_over(principal: &str) -> bool {
    x86_64::instructions::interrupts::without_interrupts(|| ENDED.lock().iter().any(|e| e.0 == principal && e.1))
}

/// `principal`'s new session opened: lift its ended mark.
pub fn session_begin(principal: &str) {
    x86_64::instructions::interrupts::without_interrupts(|| ENDED.lock().retain(|e| e.0 != principal));
}
