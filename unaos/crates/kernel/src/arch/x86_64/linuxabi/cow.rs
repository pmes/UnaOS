// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — driver
//!
//! SELFBUILD4 (B356) — copy-on-write fork for the Linux ABI shim (the compatibility box, as SELFBUILD3's `vm.rs`).
//!
//! LINUXABI2's fork copied every resident page of the parent eagerly (bounded at 64 MiB). A toolchain pipeline forks
//! a big process to exec a small one (`sh -c "a | b"`, make, cargo, the rustc driver), so almost every copied page is
//! thrown away by the child's `execve`. Here a fork SHARES every resident frame:
//!
//! * a private page (the ELF image, the eager stack, a MAP_PRIVATE VMA, brk) becomes read-only in BOTH spaces with
//!   [`COW`] (OS bit 10) set and its logical writability kept in [`CW`] (OS bit 11);
//! * a MAP_SHARED page (anonymous or file) stays writable in both — the frame IS the sharing (Linux semantics; before
//!   this arc the child got a copy). A MAP_SHARED VMA's pages are faulted in before the fork (bounded, [`SHARED_PREFAULT`])
//!   so a page first touched after the fork is shared too;
//! * a write fault on a [`COW`] leaf whose [`CW`] is set copies the frame if another space still holds it, else takes the
//!   frame back writable ([`AddrSpace::cow_break`]); a kernel store (`copy_out`, `writable_range`) breaks it the same way;
//! * [`COUNTS`] counts the spaces holding a frame; `vm::free_frame` asks [`unshare`]
//!   first, so a frame goes back to the heap or the pool only when its last holder drops it.
//!
//! All Linux tasks of a session run on one core (LINUXABI2), so a CR3 reload after the parent's PTEs are downgraded is
//! the whole TLB shoot-down.

use super::{vm, AddrSpace, ADDR, CANON_MAX, NX, OWN, P, PAGE, U, W};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicI64, AtomicU16, AtomicU64, Ordering};

/// OS-available PTE bit 10: "shared copy-on-write" (the leaf is read-only until a write breaks it).
pub const COW: u64 = 1 << 10;
/// OS-available PTE bit 11: the COW leaf is logically writable (the W bit the share took away).
pub const CW: u64 = 1 << 11;
/// A MAP_SHARED VMA with at most this many pages is faulted in whole before a fork (so the child shares every page).
pub const SHARED_PREFAULT: u64 = 16384;

/// How many hold each frame, 0 and 1 being one holder: a count for every page between the lowest and the highest address a frame can
/// have, made once and never grown (2 bytes for 4 KiB). It was a tree that grew with each shared page, on the kernel heap, and a fork
/// of a large process could take the last of that heap (LEDGER SR10809).
static COUNTS: crate::sync::Mutex<Option<(u64, &'static [AtomicU16])>> = crate::sync::Mutex::new(None);

fn counts() -> Option<(u64, &'static [AtomicU16])> {
    x86_64::instructions::interrupts::without_interrupts(|| *COUNTS.lock())
}

/// The counts are there, made now if need be; `false` = no memory for them, and no Linux program starts.
pub(super) fn ready() -> bool {
    if counts().is_some() {
        return true;
    }
    let (lo, hi) = if crate::frames::source() == crate::frames::Source::None {
        let (a, b) = crate::allocator::heap_bounds();
        (a as u64 & !(PAGE - 1), b as u64)
    } else {
        crate::frames::span()
    };
    let n = hi.saturating_sub(lo).div_ceil(PAGE) as usize;
    let mut v: Vec<AtomicU16> = Vec::new();
    if n == 0 || v.try_reserve_exact(n).is_err() || !super::holders::ready(lo, n) {
        serial_println!("[linuxabi] no memory for the counts of {} pages", n);
        return false;
    }
    v.resize_with(n, || AtomicU16::new(0));
    let v = x86_64::instructions::interrupts::without_interrupts(|| {
        let mut c = COUNTS.lock();
        if c.is_some() { Some(v) } else { *c = Some((lo, v.leak())); None }
    });
    drop(v); // another program was first
    true
}

fn count(f: u64) -> Option<&'static AtomicU16> {
    let (lo, c) = counts()?;
    c.get((f.checked_sub(lo)? / PAGE) as usize)
}

// ---- counters (the `tests selfbuild4` kernel line) ----
pub static COW_FORKS: AtomicU64 = AtomicU64::new(0);
/// Pages a fork shared instead of copying (private + shared).
pub static COW_SHARED: AtomicU64 = AtomicU64::new(0);
/// Write faults / kernel stores that copied a still-shared frame.
pub static COW_COPIES: AtomicU64 = AtomicU64::new(0);
/// Write faults / kernel stores that found the frame no longer shared and took it back writable without a copy.
pub static COW_REUSES: AtomicU64 = AtomicU64::new(0);

/// The top bit of a count: the cache of kept pages is one of the holders.
const KEPT: u16 = 1 << 15;
/// Kept pages that nobody maps: counted as holders come and go, for a look at all of them ten times a second is too dear (SR10939).
static IDLE: AtomicI64 = AtomicI64::new(0);

/// Kept pages that can be given back now.
pub(super) fn idle() -> u64 {
    IDLE.load(Ordering::Relaxed).max(0) as u64
}

/// The cache keeps `f` from now on (its hold is counted already), or no more.
pub(super) fn keep(f: u64, on: bool) {
    let Some(c) = count(f) else { return };
    let old = if on { c.fetch_or(KEPT, Ordering::AcqRel) } else { c.fetch_and(!KEPT, Ordering::AcqRel) };
    if (old & KEPT != 0) != on && old & !KEPT <= 1 {
        IDLE.fetch_add(if on { 1 } else { -1 }, Ordering::Relaxed);
    }
}

/// One more holder of `f`: an address space, or the kept pages of a file (`pages.rs`). `false` = it cannot be counted: not shared.
#[must_use]
pub(super) fn share(f: u64) -> bool {
    let more = |n: u16| Some((n & !KEPT).max(1) + 1).filter(|m| *m < KEPT).map(|m| m | n & KEPT);
    let old = count(f).and_then(|c| c.fetch_update(Ordering::AcqRel, Ordering::Acquire, more).ok());
    if old.is_some_and(|n| n & KEPT != 0 && n & !KEPT <= 1) {
        IDLE.fetch_sub(1, Ordering::Relaxed);
    }
    old.is_some()
}

/// One holder lets go of `f`: `true` = another space still holds it (do NOT free it).
pub fn unshare(f: u64) -> bool {
    let less = |n: u16| match n & !KEPT { 0 | 1 => None, 2 => Some(n & KEPT), _ => Some(n - 1) };
    let old = count(f).and_then(|c| c.fetch_update(Ordering::AcqRel, Ordering::Acquire, less).ok());
    if old.is_some_and(|n| n & KEPT != 0 && n & !KEPT == 2) {
        IDLE.fetch_add(1, Ordering::Relaxed);
    }
    old.is_some()
}

/// Is it one of the kept pages of a file?
pub(super) fn is_kept(f: u64) -> bool {
    count(f).is_some_and(|c| c.load(Ordering::Relaxed) & KEPT != 0)
}

pub(super) fn holders(f: u64) -> u32 {
    count(f).map_or(1, |c| (c.load(Ordering::Acquire) & !KEPT).max(1) as u32)
}

/// Turn leaf `bits` into its copy-on-write form: W moves into [`CW`].
pub fn cowify(bits: u64) -> u64 {
    let b = bits | COW;
    if b & W != 0 { (b & !W) | CW } else { b & !CW }
}

impl AddrSpace {
    /// SELFBUILD4 fork: a new address space SHARING every resident frame (see the module note) with the same VMA list.
    pub fn fork_cow(&self) -> Option<AddrSpace> {
        // MAP_SHARED VMAs: back them whole first (bounded), so the child shares every page, not only the touched ones.
        for (lo, hi) in self.vm.vmas.iter().filter(|v| v.shared && v.r).map(|v| (v.start, v.end)) {
            if (hi - lo) / PAGE <= SHARED_PREFAULT {
                let mut a = lo;
                while a < hi {
                    match self.populate_or(a, false, false) {
                        Ok(_) => {}
                        Err(vm::Refuse::Budget) => return None, // the fork answers -ENOMEM and nobody ends for it (SR10937)
                        Err(_) => break,
                    }
                    a += PAGE;
                    if (a - lo) % vm::STEP == 0 && crate::fs::diskwait::pause() {
                        return None; // F66 (SR10523): the parent is being ended
                    }
                }
            }
        }
        let vm = self.vm.copy()?;
        let mut c = AddrSpace::new()?;
        super::holders::under_way(c.books.number, self.books.number); // the rests below let others ask what comes back
        c.vm = vm;
        c.books.changes.store(self.books.changes.load(Ordering::Relaxed), Ordering::Relaxed);
        let keep = P | W | U | NX | vm::SWN | COW | CW;
        let mut n = 0u64;
        let mut whole = true;
        let mut pace = super::space::Pace::default();
        for (va, e) in self.leaves(0, CANON_MAX).filter(|(_, e)| e & OWN != 0) {
            let f = e & ADDR;
            let in_shared = self.vm.find(va).is_some_and(|v| v.shared);
            let bits = if in_shared { e & keep & !(COW | CW) } else if e & COW != 0 { e & keep } else { cowify(e & keep) };
            if !in_shared && let Some(slot) = self.leaf_at(va) {
                unsafe { *slot = f | (e & (1 << 6)) | OWN | bits }; // the parent keeps its dirty bit (MAP_SHARED write-back)
            }
            whole = share(f) && {
                self.shared_once_more(f);
                c.install(va, f, bits)
            };
            if !whole {
                break; // no frame for the child's tables: the parent takes its pages back one by one as it writes them
            }
            n += 1;
            if pace.due(1) {
                vm::flush(); // another thread of the parent may run now: it writes no shared page through an old translation
                whole = !crate::fs::diskwait::pause();
                if !whole {
                    break; // the parent is being ended
                }
            }
        }
        vm::flush();
        if !whole {
            c.free_frames();
            self.measure();
            return None;
        }
        COW_FORKS.fetch_add(1, Ordering::Relaxed);
        COW_SHARED.fetch_add(n, Ordering::Relaxed);
        Some(c)
    }

    /// Break the share of `va`'s page for a write: `Some((frame, pte))` writable now, `None` = not a COW leaf, or a COW
    /// leaf that is not logically writable, or no frame for the copy (the budget line is printed by `take_frame`).
    /// `force` = the loader's own store: a page the program may not write is made its own too, and stays read-only.
    pub(super) fn cow_break(&self, va: u64, force: bool) -> Option<(u64, u64)> {
        let va = va & !(PAGE - 1);
        let e = self.raw_leaf(va)?;
        if e & COW == 0 || e & U == 0 || e & P == 0 || (e & CW == 0 && !force) {
            return None;
        }
        let f = e & ADDR;
        let bits = (e & !ADDR & !(COW | CW)) | if e & CW != 0 { W } else { 0 };
        let nf = if holders(f) > 1 {
            let nf = self.take_frame(va).ok()?;
            unsafe { core::ptr::copy_nonoverlapping(f as *const u8, nf as *mut u8, PAGE as usize) };
            self.books.less_sub(super::space::others_part(f));
            super::holders::drop_one(self.books.number, f);
            super::holders::hold(self.books.number, nf);
            vm::free_frame(f); // back to the pool if the others let go meanwhile
            COW_COPIES.fetch_add(1, Ordering::Relaxed);
            nf
        } else {
            COW_REUSES.fetch_add(1, Ordering::Relaxed);
            f
        };
        let slot = self.leaf_at(va)?;
        unsafe {
            *slot = nf | bits;
            x86_64::instructions::tlb::flush(x86_64::VirtAddr::new_truncate(va));
        }
        Some((nf, nf | bits))
    }

    /// [`cow_break`](Self::cow_break) of a page that may be broken, in a system call: when the machine's memory is full, room is made first.
    fn cow_wait(&self, va: u64, force: bool) -> Option<(u64, u64)> {
        let mut w = crate::fs::diskwait::Wait::new();
        loop {
            match self.cow_break(va, force) {
                None if super::oom::again(&mut w, Some(self)) => {}
                r => return r,
            }
        }
    }

    /// A user page for a kernel STORE: an existing writable page, a COW page broken for the write, or a lazy page backed.
    pub(super) fn page_for_store(&self, va: u64, force: bool) -> Option<(u64, u64)> {
        match self.user_page(va) {
            Some((_, e)) if force && e & COW != 0 => self.cow_wait(va, true), // never into a frame another holder sees
            Some((_, e)) if e & COW != 0 => if e & CW != 0 { self.cow_wait(va, false) } else { Some((e & ADDR, e)) },
            Some(pe) => Some(pe),
            None => self.fault_in(va, true),
        }
    }
}
