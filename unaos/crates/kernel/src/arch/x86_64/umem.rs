// SPDX-License-Identifier: GPL-3.0-or-later
// CHARTER: Kernel — arch-x86_64
//! NATIVEMEMORY, the x86 part of `usermap.rs`: where a program's maps lie, the table entries and the flushes.
//!
//! The area is what the program's own 512 GiB (its root's one private entry) has above the ELF window, the args page and
//! the surfaces: from 8 GiB in, to the end. The root here is the table of 1 GiB steps, not CR3's.

use super::{memory, stackguard};

const BASE: u64 = super::syscall::USER_BASE;
pub const AREA: (u64, u64) = (BASE + (8 << 30), BASE + (512 << 30));
const _: () = assert!(BASE % (512 << 30) == 0 && AREA.0 == una_abi::MAP_BASE_X86 && AREA.1 == una_abi::MAP_END_X86);

const PRESENT: u64 = 1;
const WRITE: u64 = 1 << 1;
const USER: u64 = 1 << 2;
const NX: u64 = 1 << 63;

pub fn holds(va: u64) -> bool {
    va >= AREA.0 && va < AREA.1
}
pub fn current() -> Option<usize> {
    memory::current_slot()
}
/// The program's row in the handle table.
pub fn row(s: usize) -> usize {
    s
}
pub fn root(s: usize) -> u64 {
    memory::slot_pdpt_pa(s)
}
pub fn table(pa: u64) -> u64 {
    pa | PRESENT | WRITE | USER
}
pub fn leaf(pa: u64, w: bool, x: bool) -> u64 {
    pa | PRESENT | USER | if w { WRITE } else { 0 } | if x { 0 } else { NX }
}
/// For the kernel's own copy only: ring 3 faults on it.
pub fn kernel_leaf(pa: u64) -> u64 {
    pa | PRESENT | WRITE | NX
}
pub fn user(e: u64, write: bool) -> bool {
    e & USER != 0 && (!write || e & WRITE != 0)
}
pub fn writable(e: u64) -> bool {
    e & WRITE != 0
}
/// Table writes are in order for the walker, and code is fetched coherently with what was written.
pub fn wrote() {
    core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);
}
pub fn code_ready(_pa: u64) {}
pub fn flush_here(va: u64) {
    // SAFETY: drops one translation of this core.
    unsafe { core::arch::asm!("invlpg [{}]", in(reg) va, options(nostack, preserves_flags)) };
}
/// Every core has dropped what it remembered of slot `s`'s area.
pub fn flush(s: usize) {
    memory::user_leaves_changed();
    if current() == Some(s) {
        // SAFETY: the root this core stands on already.
        unsafe { memory::load_cr3(memory::current_cr3()) };
    }
    flush_gone();
}
pub fn flush_gone() {
    let (_, _, g, missing) = stackguard::shootdown_g();
    while stackguard::tlb_behind(missing, g) {
        super::sched::yield_now(); // said by the shootdown; no frame goes back before it is true
    }
}
