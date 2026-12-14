// SPDX-License-Identifier: GPL-3.0-or-later
// ARCHIVED by MEMROOM (SR10268): the x86 APPFAULT heap-ceiling block (rmbp-ledger B700) as it stood in
// unaos/crates/kernel/src/arch/x86_64/memory.rs at 30849bf66. Superseded by unaos/crates/kernel/src/usermem.rs
// (BP-ring3-20): the room refuses (-ENOMEM) instead of terminating. Not compiled.

/// APPFAULT: each slot's heap ceiling in bytes above `XWIN_BRK_LO` (0 = none: no heap armed).
static XWIN_CEIL: crate::procslot::SlotVec<AtomicU64> = crate::procslot::SlotVec::new(|| AtomicU64::new(0), AtomicU64::new(0));
/// APPFAULT: a one-shot ceiling for the NEXT heap armed (0 = the wincap rule) — `tests appfault` only.
static XWIN_CEIL_NEXT: AtomicU64 = AtomicU64::new(0);

/// APPFAULT: arm slot `s`'s ceiling: the one-shot override if set, else half the free kernel heap now; never
/// above the window (`max - lo`), never 0 (0 means "no heap").
fn xwin_ceil_arm(s: usize, lo: u64, max: u64) {
    let window = max.saturating_sub(lo);
    let ceil = match XWIN_CEIL_NEXT.swap(0, Ordering::AcqRel) {
        0 => (crate::allocator::heap_census(4096).free as u64 / 2).min(window),
        c => c.min(window),
    };
    XWIN_CEIL[s].store(ceil.max(4096), Ordering::Release);
}

/// APPFAULT: would a heap of `new - lo` bytes cross slot `s`'s ceiling?
fn xwin_over_ceiling(s: usize, lo: u64, new: u64) -> bool {
    let c = XWIN_CEIL[s].load(Ordering::Acquire);
    c != 0 && new.saturating_sub(lo) > c
}

/// APPFAULT: the OOM edge of `SYS_SBRK` — say it, then terminate the CALLER (the program that asked). The caller
/// has dropped `XWIN_SBRK_LOCK` (this never returns).
fn xwin_oom(s: usize, kb: u64, why: &str) -> ! {
    serial_println!("[task] oom slot={} heap_kb={} ceiling_kb={} reason={}", s, kb, XWIN_CEIL[s].load(Ordering::Acquire) >> 10, why);
    crate::arch::sched::terminate(crate::arch::sched::current_id().unwrap_or(0), crate::arch::sched::Cause::Oom { kb })
}
