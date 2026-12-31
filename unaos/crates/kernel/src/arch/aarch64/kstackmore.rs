// SPDX-License-Identifier: GPL-3.0-or-later
// CHARTER: Kernel — driver (NATIVETHREADS: kernel stacks of program threads beyond the static pool; no preference, no store)
//! NATIVETHREADS — program kernel stacks beyond `kstack.rs`'s static ones, as many as the machine has memory for.
//!
//! A granule of 2 MiB from the frames pool holds [`EACH`] stacks, each with its guard page. The kernel's map has one
//! entry for a granule; it is changed to a table of pages in which the guard pages are absent. That is done while the
//! granule is nobody's: the entry is empty, on every core, before the table takes its place. Every program's root shares
//! these entries with the kernel's, because [`split`] made each GiB of memory a table before the map went live.
//!
//! An empty granule goes back to the pool with its guard pages mapped again; one is kept, so that a program that starts
//! and ends threads in turn does not change the map each time. Its table of pages stays for the next time.
//!
//! The Pi's first GiB is the exception: every program has its own copy of the table for it, so there the entry is changed
//! in all of them (`boot::low_block_to_pages`).

use super::kstack::{EDGES, Owner, PAGE, PROGRAM};
use super::mmu_wxn::{ADDR, BLOCK, CONTIG, TABLE, TYPE, Tbl};
use super::stackguard;
use crate::sync::{Mutex, MutexGuard};
use alloc::boxed::Box;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering::*};

const GRANULE: usize = 2 << 20;
/// Guard page and stack.
const STRIDE: usize = PAGE + PROGRAM + EDGES;
const EACH: usize = GRANULE / STRIDE;
const _: () = assert!(EACH == 36);

struct Granule {
    base: usize,
    taken: u64,
    owner: [Owner; EACH],
    run: crate::frames::Run,
}
static GRANULES: Mutex<Vec<Box<Granule>>> = Mutex::new(Vec::new());
/// Stacks out, the most at once, and granules taken since boot.
static OUT: AtomicU64 = AtomicU64::new(0);
static PEAK: AtomicU64 = AtomicU64::new(0);
static GROWN: AtomicU64 = AtomicU64::new(0);

/// Interrupts are masked while the list is held: a stack is given back by the scheduler.
fn with<R>(f: impl FnOnce(&mut Vec<Box<Granule>>) -> R) -> R {
    crate::arch::without_interrupts(|| f(&mut GRANULES.lock()))
}
fn free(v: &[Box<Granule>]) -> usize {
    v.iter().map(|g| EACH - g.taken.count_ones() as usize).sum()
}

/// `(out now, most at once, granules held, granules taken since boot)`.
pub fn tally() -> (u64, u64, usize, u64) {
    (OUT.load(Relaxed), PEAK.load(Relaxed), with(|v| v.len()), GROWN.load(Relaxed))
}

// ── The map ──────────────────────────────────────────────────────────────────────────────────────────────────────

/// The Pi maps memory in the first three GiB, the others below 64.
const GIBS: usize = if cfg!(feature = "baremetal") { 3 } else { 64 };
static mut L2S: [Tbl; GIBS] = [const { Tbl([0; 512]) }; GIBS];

/// Make a table of every GiB of memory in `l1` that is one entry. After `stackguard::punch`'s own splits; memory is what
/// has the attributes of the GiB the kernel's image is in.
///
/// # Safety
/// `l1` is the EL1 root, and no core translates through it yet. Called once.
pub unsafe fn split(l1: *mut u64) {
    const KIND: u64 = 0b111 << 2;
    unsafe {
        let here = l1.add(split as *const () as usize >> 30).read_volatile();
        let mut kind = here;
        // Down to the entry that maps this code.
        for shift in [21, 12] {
            if kind & TYPE == TABLE {
                kind = ((kind & ADDR) as *const u64).add(split as *const () as usize >> shift & 511).read_volatile();
            }
        }
        for g in 1..GIBS {
            let e = l1.add(g);
            let d = e.read_volatile();
            if d & TYPE == BLOCK && d & KIND == kind & KIND {
                stackguard::split(e, (g as u64) << 30, 21, Some(&raw mut L2S[g] as *mut u64));
            }
        }
    }
}

fn barrier() {
    // SAFETY: barriers.
    unsafe { core::arch::asm!("dsb ishst", "isb", options(nostack, preserves_flags)) };
}

/// The page entries of the granule at `base`. Made on its first use: from then on the granule is mapped by pages.
fn pages(base: usize) -> Option<*mut u64> {
    let root = stackguard::el1_root()?;
    // SAFETY: the live EL1 root, whose tables are never taken away; the granule is this caller's, so nothing is read or
    // written through the entry while it is empty.
    unsafe {
        let d1 = root.add(base >> 30).read_volatile();
        if base >> 30 >= GIBS || d1 & TYPE != TABLE {
            return None;
        }
        let e = ((d1 & ADDR) as *mut u64).add(base >> 21 & 511);
        let d2 = e.read_volatile();
        if d2 & TYPE == TABLE {
            return Some((d2 & ADDR) as *mut u64);
        }
        if d2 & TYPE != BLOCK {
            return None;
        }
        let t = crate::frames::alloc_page()? as *mut u64;
        let attrs = d2 & !ADDR & !TYPE & !CONTIG;
        for i in 0..512 {
            t.add(i).write_volatile((base + i * PAGE) as u64 | attrs | TABLE);
        }
        #[cfg(feature = "baremetal")]
        if base >> 30 == 0 {
            barrier();
            super::boot::low_block_to_pages(base >> 21, t as u64);
            return Some(t);
        }
        e.write_volatile(0);
        core::arch::asm!("dsb ishst", "tlbi vaae1is, {}", "dsb ish", "isb", in(reg) (base >> 12) as u64, options(nostack, preserves_flags));
        e.write_volatile(t as u64 | TABLE);
        barrier();
        Some(t)
    }
}

/// Take the guard pages of the granule out of the map, or put them back.
fn guards(t: *mut u64, base: usize, out: bool) {
    for i in 0..EACH {
        let p = i * STRIDE / PAGE;
        // SAFETY: `t` is the granule's own table (`pages`); the page after a guard is always mapped, and has its attributes.
        unsafe {
            let attrs = t.add(p + 1).read_volatile() & !ADDR;
            t.add(p).write_volatile(if out { 0 } else { (base + p * PAGE) as u64 | attrs });
        }
    }
    if out {
        for i in 0..EACH {
            // SAFETY: drops a translation on every core.
            unsafe { core::arch::asm!("dsb ishst", "tlbi vaae1is, {}", in(reg) ((base + i * STRIDE) >> 12) as u64, options(nostack, preserves_flags)) };
        }
        // SAFETY: waits for them.
        unsafe { core::arch::asm!("dsb ish", "isb", options(nostack, preserves_flags)) };
    } else {
        barrier();
    }
}

// ── The stacks ───────────────────────────────────────────────────────────────────────────────────────────────────

/// One more granule, on a core that runs the kernel's own map at EL1.
fn grow() -> bool {
    if super::exceptions::current_el() != 1 || with(|v| v.try_reserve(1).is_err()) {
        return false;
    }
    let Some(run) = crate::frames::alloc_run_top(GRANULE as u64) else { return false };
    let base = crate::frames::run_pa(&run) as usize;
    let Some(t) = pages(base) else {
        crate::frames::free_run(run);
        return false;
    };
    guards(t, base, true);
    let g = Box::new(Granule { base, taken: 0, owner: [const { Owner::NOBODY }; EACH], run });
    GROWN.fetch_add(1, Relaxed);
    with(|v| v.push(g));
    true
}

/// Is there a stack for one more, with `spare` left after it? Grows if not.
pub fn room(spare: usize) -> bool {
    with(|v| free(v)) > spare || grow() || with(|v| free(v)) > 0
}

/// A stack for the task `name`: its lowest byte, above the guard page.
pub fn take(name: &'static str, usable: usize) -> Option<*mut u8> {
    let at = with(|v| {
        let g = v.iter_mut().find(|g| g.taken.count_ones() < EACH as u32)?;
        let i = (!g.taken).trailing_zeros() as usize;
        g.taken |= 1 << i;
        g.owner[i].begin(name, usable);
        Some(g.base + i * STRIDE + PAGE)
    })?;
    PEAK.fetch_max(OUT.fetch_add(1, Relaxed) + 1, Relaxed);
    Some(at as *mut u8)
}

fn slot(v: &mut [Box<Granule>], at: usize) -> Option<(&mut Granule, usize)> {
    let g = v.iter_mut().find(|g| (g.base..g.base + EACH * STRIDE).contains(&at))?;
    let i = (at - g.base) / STRIDE;
    Some((g, i))
}

pub fn own(at: *mut u8, id: u64) {
    with(|v| slot(v, at as usize).map(|(g, i)| g.owner[i].id.store(id, Relaxed)));
}

/// The stack is nobody's. The last of its granule takes the granule with it, unless no other has room.
pub fn give(at: *mut u8) {
    let gone = with(|v| {
        let (g, i) = slot(v, at as usize)?;
        g.taken &= !(1 << i);
        g.owner[i].end();
        let base = g.base;
        let k = v.iter().position(|g| g.base == base && g.taken == 0)?;
        v.iter().any(|g| g.base != base && g.taken == 0).then(|| v.swap_remove(k))
    });
    OUT.fetch_sub(1, Relaxed);
    if let Some(g) = gone {
        let Granule { base, run, .. } = *g;
        if let Some(t) = pages(base) {
            guards(t, base, false);
            crate::frames::free_run(run);
        }
    }
}

/// The stack whose slot holds `addr`, for the report of a fault: its owner's words, its guard page. The list may be held
/// by what faulted; then nobody is named.
pub fn at(addr: usize) -> Option<((&'static str, u64, usize), usize)> {
    let mut v: MutexGuard<Vec<Box<Granule>>> = GRANULES.try_lock()?;
    let (g, i) = slot(&mut v, addr)?;
    Some((g.owner[i].who(), g.base + i * STRIDE))
}

/// Every guard page there is now: `(looked at, absent from this core's map)`.
pub fn audit() -> (usize, usize) {
    with(|v| {
        let all = v.iter().flat_map(|g| (0..EACH).map(|i| (g.base + i * STRIDE) as u64));
        all.fold((0, 0), |(n, out), g| (n + 1, out + stackguard::is_hole(g) as usize))
    })
}
