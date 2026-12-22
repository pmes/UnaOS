// SPDX-License-Identifier: GPL-3.0-or-later
// CHARTER: Kernel — driver (LEDGER SR10306: the kernel's own stacks and what happens when one runs out; no preference, no store)
//! STACKGUARDPAGE (LEDGER SR10306) — kernel stacks on the aarch64 boards.
//!
//! The emergency stack: one per core, 16 KiB with 4 KiB below it. A synchronous fault taken in the kernel runs on it
//! (`exceptions::__vec_sync_el`), so a fault caused by a stack that ran out has a stack to be reported on.
//!
//! ```text
//! [stack] emerg cpu=<n> on_emerg=1 nested=1 regs=1 resumed=1            tests stackemerg, one line per core
//! [stack] EMERGENCY SPENT cpu=<n> sp=<sp> stack=<lo>..<hi> pc=<elr> fault=<far> esr=<esr> stopped=<n>/<n> -> core halted
//! ```

use super::percpu::{self, NUM_CPUS};
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::*};

const PAGE: usize = 4096;

// ── The emergency stacks ─────────────────────────────────────────────────────────────────────────────────────────────

/// 20 KiB a core: 80 KiB on the Pi and virt, 160 KiB on the Orin. The bounds are compared, so the stride need not be a
/// power of two.
const EMERG_SIZE: usize = 16 * 1024;
#[repr(C, align(4096))]
struct Emergency {
    /// Below the stack, never used. Mapped until the guards are armed; the entry compares SP with the stack's own bounds.
    guard: [u8; PAGE],
    stack: [u8; EMERG_SIZE],
}
static mut EMERGENCY: [Emergency; NUM_CPUS] = [const { Emergency { guard: [0; PAGE], stack: [0; EMERG_SIZE] } }; NUM_CPUS];

/// `(lowest address, end)` of core `cpu`'s emergency stack.
pub fn emergency_span(cpu: usize) -> (u64, u64) {
    let lo = unsafe { &raw const EMERGENCY[cpu].stack } as u64;
    (lo, lo + EMERG_SIZE as u64)
}

#[inline(always)]
fn sp_now() -> u64 {
    let sp: u64;
    unsafe { core::arch::asm!("mov {}, sp", out(reg) sp, options(nomem, nostack, preserves_flags)) };
    sp
}

fn cpu_now() -> usize {
    percpu::this_cpu().cpu_index as usize
}

/// `__vec_sync_el`'s last call on a core: the emergency stack itself is spent. SP is back at its top, `sp` is what it
/// was. A fault in here halts the core in the entry, without coming back.
#[unsafe(no_mangle)]
extern "C" fn aarch64_emergency_spent(sp: u64) -> ! {
    let (esr, elr, far) = super::exceptions::syndrome();
    let cpu = cpu_now();
    crate::serial_ring::enter_panic_mode();
    let (stopped, of) = stop_others();
    let (lo, hi) = emergency_span(cpu);
    serial_println!("[stack] EMERGENCY SPENT cpu={} sp={:#x} stack={:#x}..{:#x} pc={:#x} fault={:#x} esr={:#x} stopped={}/{} -> core halted", cpu, sp, lo, hi, elr, far, esr, stopped, of);
    crate::video::fbcon::panic_screen();
    serial_println!("UnaOS stopped.");
    serial_println!("The kernel failed again while it was reporting a failure.");
    serial_println!("Turn the power off and on to start again.");
    halt()
}

// ── Stopping the machine ─────────────────────────────────────────────────────────────────────────────────────────────

/// The core that stopped the machine, +1.
static STOP: AtomicU32 = AtomicU32::new(0);
static PARKED: AtomicU32 = AtomicU32::new(0);

/// Interrupts masked, for good.
fn halt() -> ! {
    unsafe { core::arch::asm!("msr daifset, #0xf", options(nomem, nostack, preserves_flags)) };
    loop {
        unsafe { core::arch::asm!("wfe", options(nomem, nostack, preserves_flags)) };
    }
}

/// Every interrupt and every dispatch pass asks. One relaxed load while nothing has stopped the machine.
#[inline(always)]
pub fn park_if_stopped() {
    let by = STOP.load(Relaxed);
    if by != 0 {
        park(by);
    }
}

#[cold]
fn park(by: u32) {
    let me = cpu_now() as u32;
    if by != me + 1 {
        PARKED.fetch_or(1 << (me & 31), AcqRel);
        halt();
    }
}

/// Stop the other dispatching cores: an SGI each and up to 100 ms for them to park. `(parked, asked)`. A core that runs
/// with interrupts masked, or gets none (QEMU raspi4b), parks at its next dispatch pass, inside that time or after it.
/// Two cores that fail at once: the second one parks here and only the first reports.
fn stop_others() -> (u32, u32) {
    let me = cpu_now();
    if let Err(by) = STOP.compare_exchange(0, me as u32 + 1, AcqRel, Acquire) {
        park(by);
    }
    let mut asked = 0u32;
    for c in (0..NUM_CPUS).filter(|&c| c != me && super::sched::dispatches(c)) {
        asked |= 1 << c;
        #[cfg(feature = "baremetal")]
        super::gic::send_sgi(c, super::smp::IPI_RESCHED);
        #[cfg(not(feature = "pi"))]
        super::gic::send_sgi(super::smp_virt::sgi_target_for_index(c), 0);
    }
    let until = super::timer::cntpct().saturating_add(super::timer::cntfrq() / 10);
    while PARKED.load(Acquire) & asked != asked && super::timer::cntpct() < until {
        core::hint::spin_loop();
    }
    ((PARKED.load(Acquire) & asked).count_ones(), asked.count_ones())
}

// ── tests stackemerg, tests stackspent ───────────────────────────────────────────────────────────────────────────────

/// The fixtures' breakpoints: the outer one, the one taken inside its handler, and the one that runs the stack out.
const BRK_OUTER: u64 = 0x5E01;
const BRK_NESTED: u64 = 0x5E02;
const BRK_SPEND: u64 = 0x5E03;

/// What the handler saw, per core: bit 0 the outer fault ran on the emergency stack with the interrupted SP in hand,
/// bit 1 the nested one did too, below the outer frame.
static SEEN: [AtomicU32; NUM_CPUS] = [const { AtomicU32::new(0) }; NUM_CPUS];
static OUTER_AT: [AtomicU64; NUM_CPUS] = [const { AtomicU64::new(0) }; NUM_CPUS];

/// `aarch64_fault_handler`'s question about a breakpoint. `true` = it was a fixture's, and ELR is moved past it.
pub fn probe_hit(imm: u64, sp: u64, frame: *mut u64) -> bool {
    if !(BRK_OUTER..=BRK_SPEND).contains(&imm) || frame.is_null() {
        return false;
    }
    let cpu = cpu_now();
    let (lo, hi) = emergency_span(cpu);
    let on = (lo..hi).contains(&sp_now());
    match imm {
        BRK_OUTER => {
            OUTER_AT[cpu].store(frame as u64, Relaxed);
            if on && !(lo..=hi).contains(&sp) && percpu::this_cpu().emerg.depth.load(Relaxed) == 1 {
                SEEN[cpu].fetch_or(1, Relaxed);
            }
            unsafe { core::arch::asm!("brk #0x5e02") };
        }
        BRK_NESTED => {
            let below = (frame as u64) < OUTER_AT[cpu].load(Relaxed);
            if on && below && (lo..hi).contains(&sp) && percpu::this_cpu().emerg.depth.load(Relaxed) == 2 {
                SEEN[cpu].fetch_or(2, Relaxed);
            }
        }
        _ => unsafe {
            // SP to where the next push would leave the stack, and a fault there.
            core::arch::asm!("mov sp, {}", "brk #0x5e02", "b .", in(reg) lo + 512, options(noreturn));
        },
    }
    // SAFETY: the entry's own frame, on this stack; word 0 is the ELR it reloads.
    unsafe { *frame += 4 };
    true
}

// Known values in x0-x17, v0, v31, SP and NZCV across the breakpoint. Returns 0 if all of them came back and TPIDRRO_EL0
// reads 0.
core::arch::global_asm!(
    r#"
    .section .text.__stack_emerg_probe, "ax", %progbits
    .globl __stack_emerg_probe
__stack_emerg_probe:
    stp   x29, x30, [sp, #-48]!
    stp   x20, x21, [sp, #16]
    str   x22, [sp, #32]
    .irp r,0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17
    mov   x\r, #(\r * 257 + 11)
    .endr
    movi  v0.16b, #0x3c
    movi  v31.16b, #0x5a
    mov   x22, sp
    cmp   xzr, xzr
    brk   #0x5e01
    cset  x21, ne
    .irp r,0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17
    mov   x20, #(\r * 257 + 11)
    eor   x20, x20, x\r
    orr   x21, x21, x20
    .endr
    mov   x20, sp
    eor   x20, x20, x22
    orr   x21, x21, x20
    movi  v1.16b, #0x3c
    movi  v30.16b, #0x5a
    eor   v1.16b, v1.16b, v0.16b
    eor   v30.16b, v30.16b, v31.16b
    orr   v1.16b, v1.16b, v30.16b
    umov  x20, v1.d[0]
    orr   x21, x21, x20
    umov  x20, v1.d[1]
    orr   x21, x21, x20
    mrs   x20, TPIDRRO_EL0
    orr   x21, x21, x20
    mov   x0, x21
    ldr   x22, [sp, #32]
    ldp   x20, x21, [sp, #16]
    ldp   x29, x30, [sp], #48
    ret
    .section .text
"#
);
unsafe extern "C" {
    fn __stack_emerg_probe() -> u64;
}

/// Per core: 0 not run, else bit 0 set + bit 1 the registers came back.
static DONE: [AtomicU32; NUM_CPUS] = [const { AtomicU32::new(0) }; NUM_CPUS];

fn probe_here(_: usize) {
    // Masked, so the task stays on this core from the first line to the last.
    crate::arch::without_interrupts(|| {
        let cpu = cpu_now();
        SEEN[cpu].store(0, Relaxed);
        let ok = unsafe { __stack_emerg_probe() } == 0;
        let back = percpu::this_cpu().emerg.depth.load(Relaxed) == 0;
        DONE[cpu].store(1 | (ok as u32) << 1 | (back as u32) << 2, Release);
    });
}

/// `tests stackemerg`: a marked breakpoint on every dispatching core, and one more inside its handler. The outer one must
/// run on the emergency stack, the nested one below it on the same stack, and the interrupted code must go on unchanged.
fn emerg_fixture() {
    let here = cpu_now();
    for d in &DONE {
        d.store(0, Relaxed);
    }
    probe_here(0);
    let mut want = 1u32 << here;
    for c in (0..NUM_CPUS).filter(|&c| c != here && super::sched::dispatches(c)) {
        want |= 1 << c;
        super::sched::spawn("stackemerg", probe_here, 0, c);
    }
    let t0 = crate::arch::ms();
    let done = |c: usize| DONE[c].load(Acquire) != 0;
    while (0..NUM_CPUS).any(|c| want >> c & 1 != 0 && !done(c)) && crate::arch::ms().wrapping_sub(t0) < 3000 {
        super::sched::yield_now();
    }
    let mut good = 0;
    for c in (0..NUM_CPUS).filter(|c| want >> c & 1 != 0) {
        let (d, s) = (DONE[c].load(Acquire), SEEN[c].load(Relaxed));
        if d == 0 {
            serial_println!("[stack] emerg cpu={} did not answer in 3000 ms", c);
            continue;
        }
        serial_println!("[stack] emerg cpu={} on_emerg={} nested={} regs={} resumed={}", c, s & 1, s >> 1 & 1, d >> 1 & 1, d >> 2 & 1);
        good += (d == 7 && s == 3) as u32;
    }
    let of = want.count_ones();
    serial_println!(":: STACKEMERG: cores={} good={} -> {} ::", of, good, if good == of { "PASS" } else { "FAIL" });
}

/// `tests stackspent stop`: runs this core's emergency stack out, which stops the machine. Only when typed with that word:
/// a boot battery and a bare `tests` pass none.
fn spent_fixture() {
    if cfg!(feature = "tests-at-boot") || crate::tests::arg().as_deref() != Some("stop") {
        serial_println!("[stack] spent: not run. `tests stackspent stop` runs it, and it stops the machine.");
        return;
    }
    serial_println!("[stack] spent: running this core's emergency stack out; the machine stops here");
    unsafe { core::arch::asm!("brk #0x5e03") };
}

/// Register the fixtures once.
pub fn ensure() {
    static DONE: AtomicBool = AtomicBool::new(false);
    if !DONE.swap(true, AcqRel) {
        crate::tests::register("stackemerg", emerg_fixture);
        crate::tests::register("stackspent", spent_fixture);
    }
}
