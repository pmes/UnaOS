// SPDX-License-Identifier: GPL-3.0-or-later
// CHARTER: Kernel — arch-aarch64
//! NATIVEMEMORY, the aarch64 part of `usermap.rs`: where a program's maps lie, the table entries and the flushes.
//!
//! Addresses have 39 bits and the root is the table of 1 GiB steps. Its low entries are the machine's own memory, which
//! the kernel runs on under every program's root; 480 to 482 are the window, the args page and the surfaces. The area is
//! the 29 GiB above them.

use super::{cache, uslots, xwin};

pub const AREA: (u64, u64) = ((xwin::SURF_L1 as u64 + 1) << 30, 512 << 30);
const _: () = assert!(AREA.0 == una_abi::MAP_BASE_ARM && AREA.1 == una_abi::MAP_END_ARM);

const ADDR: u64 = 0x0000_FFFF_FFFF_F000;
const AP_EL0: u64 = 1 << 6;
const AP_RO: u64 = 1 << 7;
/// Page, normal memory, inner shareable, accessed, this program's only, never the kernel's to run.
const PAGE: u64 = 0b11 | 0b11 << 8 | 1 << 10 | 1 << 11 | 1 << 53;
const UXN: u64 = 1 << 54;

pub fn holds(va: u64) -> bool {
    va >= AREA.0 && va < AREA.1
}
pub fn current() -> Option<usize> {
    xwin::current_slot()
}
/// The program's row in the handle table: its ASID.
pub fn row(s: usize) -> usize {
    s + 1
}
pub fn root(s: usize) -> u64 {
    uslots::slot_ttbr0(s) & ADDR
}
pub fn table(pa: u64) -> u64 {
    pa | 0b11
}
pub fn leaf(pa: u64, w: bool, x: bool) -> u64 {
    pa | PAGE | AP_EL0 | if w { 0 } else { AP_RO } | if x { 0 } else { UXN }
}
/// For the kernel's own copy only: EL0 faults on it.
pub fn kernel_leaf(pa: u64) -> u64 {
    pa | PAGE | UXN
}
pub fn user(e: u64, write: bool) -> bool {
    e & AP_EL0 != 0 && (!write || e & AP_RO == 0)
}
pub fn writable(e: u64) -> bool {
    e & AP_RO == 0
}
/// The walker sees the entries written so far.
pub fn wrote() {
    // SAFETY: barriers.
    unsafe { core::arch::asm!("dsb ishst", "isb", options(nostack, preserves_flags)) };
}
/// What was written to the page is what every core fetches from it: a program cannot do this itself (SCTLR_EL1.UCI is 0).
/// `ic ivau` works on the kernel's address of the page, which is enough where the instruction cache is looked up by
/// physical address; where it is not, all of it goes.
pub fn code_ready(pa: u64) {
    cache::icache_sync_range(pa as usize, 4096);
    let ctr: u64;
    // SAFETY: a read of an id register, then cache upkeep.
    unsafe {
        core::arch::asm!("mrs {}, CTR_EL0", out(reg) ctr, options(nomem, nostack, preserves_flags));
        if (ctr >> 14) & 3 != 3 {
            core::arch::asm!("ic ialluis", "dsb ish", "isb", options(nostack, preserves_flags));
        }
    }
}
fn tlbi(asid: u64) {
    // SAFETY: drops translations on every core.
    unsafe { core::arch::asm!("dsb ishst", "tlbi aside1is, {}", "dsb ish", "isb", in(reg) asid << 48, options(nostack, preserves_flags)) };
}
pub fn flush_here(va: u64) {
    let asid = current().map_or(0, |s| s as u64 + 1);
    // SAFETY: as `tlbi`, for one page.
    unsafe {
        core::arch::asm!("dsb ishst", "tlbi vae1is, {}", "dsb ish", "isb", in(reg) ((va >> 12) & 0xFFF_FFFF_FFFF) | asid << 48, options(nostack, preserves_flags))
    };
}
/// Every core has dropped what it remembered of slot `s`'s area.
pub fn flush(s: usize) {
    tlbi(uslots::slot_ttbr0(s) >> 48);
}
/// The slot's teardown flushed its ASID before the tables left the root, and it does so before the slot is used again.
pub fn flush_gone() {
    // SAFETY: as `tlbi`, for all programs: which one it was is not known here.
    unsafe { core::arch::asm!("dsb ishst", "tlbi vmalle1is", "dsb ish", "isb", options(nostack, preserves_flags)) };
}
