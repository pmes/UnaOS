// SPDX-License-Identifier: GPL-3.0-or-later
// CHARTER: Kernel — driver (LEDGER SR10306: the unmapped page below every aarch64 kernel stack; no preference, no store)
//! STACKGUARDPAGE (LEDGER SR10306) — the guard pages of the aarch64 boards.
//!
//! Every kernel stack lies in a static area with one 4 KiB page below it: the task slots (`kstack.rs`), each core's own
//! stack (the scheduler's), each core's emergency stack, the boot stack. [`punch`] leaves those pages out of a root table
//! before any core translates through it, so nothing has to be invalidated and a program's root, a copy of the kernel's,
//! has the same holes. A push past the end of a stack is then a data abort, which `kstack::overrun` names.
//!
//! What maps what: the Pi has one root. On the Orin the EL2 root and its EL1 twin are both punched. On virt the boot core
//! runs the kernel at EL1 on our root and the others stay at EL2, on [`super::boot_virt`]'s EL2 root. Without a GICv3 virt
//! stays on the firmware's map, which has no holes: it says `regime=el2-firmware`.
//!
//! No code may walk these areas by address: a cache clean of a guard page faults as a read does ([`clean_ap_stacks`]).
//!
//! ```text
//! [stack] guards armed cpu=<n> holes=<n> want=<n> neighbours=1 regime=<el1|el2|el2-firmware> page=4096     each core, its own walk
//! :: STACKGUARD: cores=<n> good=<n> roots=<n> want=<n> -> PASS ::                                    tests stackguard
//! ```

use super::kstack::{self, PAGE};
use super::mmu_wxn::{ADDR, BLOCK, CONTIG, TABLE, TYPE, Tbl};
use super::percpu::NUM_CPUS;
use core::hint::black_box;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::*};

/// A stack with its guard page below it.
#[repr(C, align(4096))]
pub struct Guarded<const N: usize> {
    guard: [u8; PAGE],
    pub stack: [u8; N],
}
impl<const N: usize> Guarded<N> {
    pub const NEW: Self = Guarded { guard: [0; PAGE], stack: [0; N] };
}

/// A secondary core's own stack: its bring-up, then its scheduler and idle loop.
pub const AP_STACK: usize = 64 * 1024;
/// From one core's stack to the next; the entry stubs compute `AP_STACKS + (core + 1) * AP_STRIDE`, the stack's end.
pub const AP_STRIDE: usize = PAGE + AP_STACK;
const _: () = assert!(core::mem::size_of::<Guarded<AP_STACK>>() == AP_STRIDE);
/// Slot 0 is the boot core's and unused: it has the boot stack.
pub static mut AP_STACKS: [Guarded<AP_STACK>; NUM_CPUS] = [const { Guarded::NEW }; NUM_CPUS];

/// The boot core's stack on virt and the Orin, entered in `_start`. The Pi's is in `pi-baremetal.ld`.
#[cfg(not(feature = "baremetal"))]
pub static mut BOOT_STACK: Guarded<{ 512 * 1024 }> = Guarded::NEW;

#[cfg(feature = "baremetal")]
unsafe extern "C" {
    static __boot_stack_guard: u8;
    static __stack_top: u8;
}

/// Write back and drop the cache lines of the secondary cores' stacks, before their first use with the MMU off. Stack by
/// stack: the pages between them are not mapped.
pub fn clean_ap_stacks() {
    for c in 0..NUM_CPUS {
        super::cache::clean_invalidate_range(unsafe { &raw const AP_STACKS[c].stack } as usize, AP_STACK);
    }
}

/// The stacks that belong to a core and not to a task: the boot stack, then the secondaries', then the emergency stacks.
const CORE_STACKS: usize = 1 + 2 * NUM_CPUS;
/// Every guard page there is.
const WANT: u32 = (CORE_STACKS + kstack::SLOTS) as u32;

/// Core stack `n`: `(name, core, guard page, end)`.
pub fn core_stack(n: usize) -> (&'static str, u64, u64, u64) {
    if n == 0 {
        #[cfg(feature = "baremetal")]
        let (g, end) = (&raw const __boot_stack_guard as u64, &raw const __stack_top as u64);
        #[cfg(not(feature = "baremetal"))]
        let (g, end) = (&raw const BOOT_STACK as u64, unsafe { (&raw const BOOT_STACK).add(1) } as u64);
        ("boot", 0, g, end)
    } else if n <= NUM_CPUS {
        let g = unsafe { &raw const AP_STACKS[n - 1] } as u64;
        ("ap", n as u64 - 1, g, g + AP_STRIDE as u64)
    } else {
        let c = n - 1 - NUM_CPUS;
        let (lo, hi) = kstack::emergency_span(c);
        ("emerg", c as u64, lo - PAGE as u64, hi)
    }
}

/// The core stack whose guard page holds `addr`.
pub fn core_guard_of(addr: u64) -> Option<(&'static str, u64, u64, u64)> {
    (0..CORE_STACKS).map(core_stack).find(|s| (s.2..s.2 + PAGE as u64).contains(&addr))
}

fn each(mut f: impl FnMut(u64)) {
    for n in 0..CORE_STACKS {
        f(core_stack(n).2);
    }
    kstack::each_guard(&mut f);
}

// ── Punching ─────────────────────────────────────────────────────────────────────────────────────────────────────────

/// Two roots at most (EL1 and EL2). A root's guards lie in one image: two GiB at most, and 16 MiB of it that is not
/// split already. When a table is missing the page stays mapped, and the count on the wire is short.
const ROOTS: usize = 2;
const L2_N: usize = 2;
const L3_N: usize = 10;
static mut L2S: [[Tbl; L2_N]; ROOTS] = [const { [const { Tbl([0; 512]) }; L2_N] }; ROOTS];
static mut L3S: [[Tbl; L3_N]; ROOTS] = [const { [const { Tbl([0; 512]) }; L3_N] }; ROOTS];
/// The roots that were punched, for the line's `regime`.
static PUNCHED: [AtomicU64; ROOTS] = [const { AtomicU64::new(0) }; ROOTS];

unsafe fn put(at: *mut u64, desc: u64) {
    unsafe {
        at.write_volatile(desc);
        core::arch::asm!("dc cvac, {}", in(reg) at, options(nostack, preserves_flags));
    }
}

/// The table below entry `at`, which maps `base`: the one it points to, or `fresh` filled with what the block maps, piece
/// by piece with its attributes (never the contiguous bit: its neighbours no longer match).
pub(super) unsafe fn split(at: *mut u64, base: u64, shift: u32, fresh: Option<*mut u64>) -> Option<(*mut u64, bool)> {
    unsafe {
        let d = at.read_volatile();
        match d & TYPE {
            TABLE => Some(((d & ADDR) as *mut u64, false)),
            BLOCK => {
                let t = fresh?;
                let attrs = d & !ADDR & !TYPE & !CONTIG;
                for i in 0..512u64 {
                    put(t.add(i as usize), base | i << shift | attrs | if shift == 12 { TABLE } else { BLOCK });
                }
                put(at, t as u64 & ADDR | TABLE);
                Some((t, true))
            }
            _ => None,
        }
    }
}

/// Take every guard page out of `l1`. After `mmu_wxn::carve`, which wants whole 2 MiB blocks. Silent and allocation-free;
/// the Pi calls it with the MMU off.
///
/// # Safety
/// `l1` is an identity-mapped L1 (4 KiB granule, T0SZ=25) that no core translates through yet; `root` is used once.
pub unsafe fn punch(l1: *mut u64, root: usize) {
    let (mut n2, mut n3) = (0, 0);
    each(|g| unsafe {
        let new = (n2 < L2_N).then(|| &raw mut L2S[root][n2] as *mut u64);
        let Some((l2, used)) = split(l1.add((g >> 30) as usize), g >> 30 << 30, 21, new) else { return };
        n2 += used as usize;
        let new = (n3 < L3_N).then(|| &raw mut L3S[root][n3] as *mut u64);
        let Some((l3, used)) = split(l2.add((g >> 21 & 511) as usize), g >> 21 << 21, 12, new) else { return };
        n3 += used as usize;
        put(l3.add((g >> 12 & 511) as usize), 0);
    });
    if root == 0 {
        unsafe { super::kstackmore::split(l1) };
    }
    unsafe { core::arch::asm!("dsb sy", options(nostack, preserves_flags)) };
    PUNCHED[root].store(l1 as u64, Relaxed);
}

/// The kernel's own EL1 root, once it is built.
pub(super) fn el1_root() -> Option<*mut u64> {
    Some(PUNCHED[0].load(Relaxed) as *mut u64).filter(|p| !p.is_null())
}
/// Is `va` absent from this core's own map?
pub(super) fn is_hole(va: u64) -> bool {
    crate::arch::without_interrupts(|| !maps(va, regime() != "el1"))
}

// ── Asking the MMU ───────────────────────────────────────────────────────────────────────────────────────────────────

fn regime() -> &'static str {
    if super::exceptions::current_el() != 2 {
        return "el1";
    }
    let root: u64;
    unsafe { core::arch::asm!("mrs {}, TTBR0_EL2", out(reg) root, options(nomem, nostack, preserves_flags)) };
    if PUNCHED.iter().any(|p| p.load(Relaxed) == root & ADDR) { "el2" } else { "el2-firmware" }
}

/// Does this core's own walk find `va`? Interrupts masked: PAR_EL1 is the core's.
fn maps(va: u64, el2: bool) -> bool {
    let par: u64;
    unsafe {
        if el2 {
            core::arch::asm!("at s1e2r, {}", "isb", "mrs {}, PAR_EL1", in(reg) va, lateout(reg) par, options(nostack, preserves_flags));
        } else {
            core::arch::asm!("at s1e1r, {}", "isb", "mrs {}, PAR_EL1", in(reg) va, lateout(reg) par, options(nostack, preserves_flags));
        }
    }
    par & 1 == 0
}

/// Ask for every guard page and the page on each side of it, and say it. `true` = all holes, and nothing else is one.
pub fn check_here() -> bool {
    let regime = regime();
    let (cpu, holes, beside) = crate::arch::without_interrupts(|| {
        let el2 = regime != "el1";
        let (mut holes, mut beside) = (0, true);
        each(|g| {
            holes += !maps(g, el2) as u32;
            beside &= maps(g + PAGE as u64, el2) && maps(g - PAGE as u64, el2);
        });
        (super::percpu::index_or_none(), holes, beside)
    });
    serial_println!("[stack] guards {} cpu={} holes={} want={} neighbours={} regime={} page={}", if holes == WANT { "armed" } else { "MISSING" }, cpu, holes, WANT, beside as u32, regime, PAGE);
    holes == WANT && beside
}

// ── tests stackguard ─────────────────────────────────────────────────────────────────────────────────────────────────

static SAW: [AtomicU32; NUM_CPUS] = [const { AtomicU32::new(0) }; NUM_CPUS];

fn guard_here(_: usize) {
    // Pinned: the spawn names the core.
    let good = check_here();
    SAW[super::percpu::index_or_none().min(NUM_CPUS - 1)].store(1 | (good as u32) << 1, Release);
}

/// `tests stackguard`: every dispatching core looks for the holes through its own tables, and every program's root is read
/// for them.
fn guard_fixture() {
    let want = kstack::on_every_core("stackguard", guard_here, &SAW);
    let good = (0..NUM_CPUS).filter(|&c| want >> c & 1 != 0 && SAW[c].load(Acquire) == 3).count() as u32;
    #[allow(unused_mut)]
    let (mut roots, mut bad) = (0u32, 0u32);
    #[cfg(feature = "aarch64_el0")]
    {
        use crate::arch::uslots;
        for r in (0..uslots::user_slots()).filter(|&s| uslots::slot_known(s)).map(|s| uslots::slot_ttbr0(s) & ADDR).filter(|&r| r != 0) {
            roots += 1;
            each(|g| bad += super::mmu_wxn::translate(r, g).is_some() as u32);
        }
    }
    if bad != 0 {
        serial_println!("[stack] guards MISSING in program roots: {} of {} in {} roots", bad, roots * WANT, roots);
    }
    let of = want.count_ones();
    serial_println!(":: STACKGUARD: cores={} good={} roots={} want={} -> {} ::", of, good, roots, WANT, if good == of && bad == 0 { "PASS" } else { "FAIL" });
}

/// Once, on the boot core, when it runs on the tables it keeps: its line, and the fixture.
pub fn ensure() {
    static DONE: AtomicBool = AtomicBool::new(false);
    if regime() == "el2-firmware" || DONE.swap(true, AcqRel) {
        return;
    }
    check_here();
    crate::tests::register("stackguard", guard_fixture);
}

// ── A stack that really runs out ─────────────────────────────────────────────────────────────────────────────────────

#[inline(never)]
fn deep(n: usize) -> usize {
    let mut frame = [n as u8; 256];
    black_box(&mut frame);
    if black_box(n) == usize::MAX {
        return 0;
    }
    deep(n + 1) + black_box(&frame)[n & 255] as usize
}

/// The task `sg-scratch`: call until the stack is gone (`how` = 0), or leave an interrupt no room for its first push (1).
/// Only on a stack whose guard page is out of this core's map.
pub fn scratch(how: usize) {
    let guard = crate::arch::without_interrupts(kstack::own_guard);
    let Some(guard) = guard.filter(|&g| crate::arch::without_interrupts(|| !maps(g, regime() != "el1"))) else {
        serial_println!("[stack] stackstop: not run, no unmapped page below this stack");
        return;
    };
    serial_println!("[stack] stackstop: running into {:#x}", guard);
    if how == 0 {
        black_box(deep(0));
        return;
    }
    // SAFETY: SP goes to the lowest mapped byte of this task's own slot and nothing is pushed there but by an interrupt.
    unsafe {
        core::arch::asm!(
            "mov {keep}, sp", "mov sp, {low}",
            "2: mrs {now}, cntpct_el0", "cmp {now}, {until}", "b.lo 2b",
            "mov sp, {keep}",
            keep = out(reg) _, now = out(reg) _, low = in(reg) guard + PAGE as u64,
            until = in(reg) super::timer::cntpct() + 2 * super::timer::cntfrq(),
        );
    }
    serial_println!("[stack] stackstop: no interrupt came in 2 s");
}
