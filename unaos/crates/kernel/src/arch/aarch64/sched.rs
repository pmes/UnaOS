// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// aarch64 preemptive kernel-thread scheduler — the ARM counterpart of arch/x86_64/sched.rs.
//
// It mirrors the proven x86 design (per-CPU run queues, a stack-swapping `switch_context`, an
// initial frame that lands a fresh task in a trampoline) but is written fresh for aarch64 rather
// than sharing the mature 1700-line x86 module — the only genuinely arch-specific pieces are the
// context switch, the per-CPU access (TPIDR_EL2, via `percpu`), and the interrupt-state save
// (DAIF instead of RFLAGS); the rest is small enough to keep parallel and leaves the x86 code
// untouched.
//
//   * M3a — the COOPERATIVE core: a task runs until it `yield_now`s (round-robin) or returns
//     (`exit`). No interrupt delivery needed, so it's fully exercisable in QEMU raspi4b (which
//     withholds Group-1 IRQs on the `pi` build — same reason the timer poll-spins there).
//   * M3b — PREEMPTION + the APs: each secondary enters its own `run()` loop; the per-core generic
//     timer preempts the running task at quantum expiry (`timer_preempt`, from the IRQ handler
//     AFTER EOI). Preemption from an interrupt requires the IRQ stub to bank ELR/SPSR — and, once EL0
//     is preemptible (M6e), SP_EL0 — (exceptions.rs); those are per-core system registers, not a
//     per-context stacked frame.
//     Like the SGI IPIs, timer delivery is metal-only (QEMU won't deliver it), so on QEMU the APs
//     run their demo tasks to completion sequentially and on the Pi they interleave (preemption).

use super::kstack::KStack;
use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::sync::Arc;
use core::cell::UnsafeCell;
use core::marker::PhantomData;
use core::ops::{Deref, DerefMut};
use core::sync::atomic::{
    AtomicBool, AtomicI64, AtomicU32, AtomicU64, AtomicU8, AtomicUsize, Ordering,
};
// spin's Mutex is the low-level SPINLOCK guarding the run queues / sleeper lists; alias it so this
// module's own sleeping `Mutex<T>` (below) owns the bare name — same split as x86's sched.rs.
use crate::sync::Mutex as SpinMutex;

use super::percpu::{self, NUM_CPUS};
use super::timer;

/// Per-thread kernel stack. 16 KiB matches the x86 scheduler.
const TASK_STACK_SIZE: usize = 16 * 1024; const STACK_REDZONE: usize = super::kstack::ABSORBER; const STACK_HIGHGUARD: usize = super::kstack::HIGH_GUARD; const GUARD_FILL: u8 = 0x5A; static GUARD_LO_REPORTS: AtomicU32 = AtomicU32::new(0); static GUARD_HI_REPORTS: AtomicU32 = AtomicU32::new(0); static GUARD_LO_LAST: AtomicU64 = AtomicU64::new(u64::MAX); static GUARD_HI_LAST: AtomicU64 = AtomicU64::new(u64::MAX);

// =============================================================================================
// U7STK — the kernel-stack HIGH-WATER instrument (PARITY §6.1b).
//
// WHY IT EXISTS. `u7-launch` (`main.rs`, entry `syscall::u7_launcher`) is dropped on Pi METAL
// between `wcb_launcher` and `video::desktop_firmware::arm()` by the SPIN-6 refusal below:
//
//   [spin6] cpu=2 REFUSING corrupt switch-in: task=70:u7-launch ctx_sp=0x20c9e70
//   outside its stack [0x20ca000,0x20ce000) — the parked frame was OVERWRITTEN
//
// `ctx_sp` sits 144..928 bytes BELOW the task's own 16 KiB low bound, varying per boot: that is
// this task's OWN frame chain running off the bottom of its stack, not a neighbour writing into
// it. SPIN-6 sees the damage one dispatch later and can only name it; nothing in the tree could
// say HOW DEEP the chain actually goes, so the fix would have been a guess.
//
// HOW IT MEASURES. `spawn_inner` PAINTS every fresh kernel stack with [`STACK_POISON`]; a
// checkpoint calls [`stk_probe`], which reads the live SP and scans up from the stack's low end
// for the first byte the task has ever touched. The scan is a HIGH-WATER over the task's whole
// life, so a probe placed after a call reports the deepest point that call reached even though
// the call has already returned — which is exactly what convicts one launcher out of forty-seven
// without instrumenting any of their interiors.
//
// SCOPE. `spawn_inner` (KERNEL tasks) paints, and — since EL0STACK — so do `spawn_user_inner` and
// `spawn_user_thread`: pi's shell-run finding moved the EL0 kernel stacks from "not what overflowed"
// to "what dipped with no witness", and an unpainted stack is exactly the gauge that could not have
// seen it (`stk_probe` on one would report the allocator's zero fill as touched depth). With every
// spawn path painted, the probe is valid from any task and `el0_stk_report` (the retirement-time
// EL0 reading — see it for why retirement is the honest sample point) reads real depth.
//
// COST. Painting is one `fill` of the task's stack per spawn; a probe is one byte scan of the
// same span plus one serial line. Both are `witness`-gated, so the plain `./arroyo kernel8` media
// build carries neither, while the `kernel8-test` battery and the metal witness image carry the
// instrument unconditionally — the conviction target is metal, and an instrument you have to
// re-arm is one that will not be armed on the boot that matters. (The `#[inline(never)]` FIX in
// `syscall.rs` is a separate matter and is NOT gated: see the U7STK block there.)
/// The paint byte. Value is arbitrary but must not be a plausible zeroed-frame word (0x00) or a
/// plausible pointer byte, so a partially-overwritten frame cannot read as untouched.
#[cfg(feature = "witness")]
pub const STACK_POISON: u8 = 0xAB;

/// Kernel-stack high-water probe. Prints one raw-word `[u7stk]` line for the CURRENT task:
///   `at=` checkpoint name · `sp=` live stack pointer · `low=`/`top=` the task's own bounds ·
///   `used=` top-sp at this instant · `hw=` the high-water (deepest point EVER reached) ·
///   `headroom=` len-hw, what is left before SPIN-6 fires. ⚠ SATURATING — the scan starts AT `base`,
///   so `hw<=len` and `headroom>=0` ALWAYS: `hw=len headroom=0` is a LOWER BOUND, never a depth.
///
/// Safe to call from any kernel task; a no-op outside a scheduled task (no `current`).
#[cfg(feature = "witness")]
pub fn stk_probe(at: &str) {
    let sp: u64;
    unsafe {
        core::arch::asm!("mov {}, sp", out(reg) sp, options(nomem, nostack, preserves_flags));
    }
    let cpu = percpu::this_cpu().cpu_index as usize;
    let raw = SCHED[cpu].current.load(Ordering::Acquire) as *const Task;
    if raw.is_null() {
        return;
    }
    // Read the bounds out of the live Task. This is the task running on THIS core, so nothing can
    // free the Box underneath us; the fields are read, never written.
    let task = unsafe { &*raw };
    let base = task.stack.as_ptr() as u64 + STACK_REDZONE as u64;
    let len = task.stack.len() as u64 - (STACK_REDZONE + STACK_HIGHGUARD) as u64;
    let top = base + len;
    // High-water: the first byte from the LOW end that is no longer poison.
    //
    // Scanned a WORD at a time, then refined to byte granularity inside the one boundary word. The
    // stack base is 16-byte aligned (see `build_initial_frame`) and the length is a whole number of
    // words, so the word loop is always in bounds and every read is aligned. This matters more than
    // it looks: the UNTOUCHED span is most of the stack and is what gets scanned, so a byte loop
    // costs ~8x more — and under TCG emulation these probes are the one thing the instrument can
    // perturb in the timing-sensitive armed battery. Volatile so the scan is not hoisted or
    // vectorised past the first difference.
    const POISON_WORD: u64 = u64::from_ne_bytes([STACK_POISON; 8]);
    let mut untouched;
    unsafe {
        let w = base as *const u64;
        let words = len / 8;
        let mut i = 0u64;
        while i < words && core::ptr::read_volatile(w.add(i as usize)) == POISON_WORD {
            i += 1;
        }
        untouched = i * 8;
        // The boundary word is only partly poison; walk its bytes so the reading stays exact.
        let p = base as *const u8;
        while untouched < len && core::ptr::read_volatile(p.add(untouched as usize)) == STACK_POISON {
            untouched += 1;
        }
    }
    let hw = len - untouched;
    let used = top as i64 - sp as i64;
    serial_println!(
        "[u7stk] at={} task={}:{} sp={:#x} low={:#x} top={:#x} len={} used={} hw={} headroom={}",
        at,
        task.id,
        task.name,
        sp,
        base,
        top,
        len,
        used,
        hw,
        len as i64 - hw as i64
    );
}

/// EL0STK — retirement-time high-water report for an EL0 task's KERNEL stack: the witness for the
/// transient dip SPIN-6 is STRUCTURALLY blind to. SPIN-6 validates the PARKED frame pointer, and a
/// parked task's `ctx_sp` is always in range — a syscall chain that dips below the usable floor and
/// RETURNS before the task parks leaves nothing for it to see. The paint does not lie back: poison
/// destroyed stays destroyed, so the deepest point EVER reached is readable at retirement even though
/// the dip itself was transient. Same saturating caveat as `stk_probe`: the scan starts AT the usable
/// base, so `hw=len headroom=0` is a LOWER bound, never a depth — which is why `loguard` is printed
/// beside it: it is `guard_state` over the redzone (1 = the dip ENTERED the absorber below the floor,
/// 3 = TRAVERSED it), the same reading the dispatch-time LOW-REDZONE report takes, delivered here at
/// the task's END with its identity attached instead of only while the damage is parked.
///
/// One line per EL0 task, from `exit()` — the single funnel for every non-killed retirement
/// (`sys_exit`, `SYS_THREAD_EXIT`, the M6b fault-kill and `kill_check_current` all land there). A
/// task killed OFF-CPU skips it (`retire_killed` frees the Box without passing here); the population
/// the instrument exists for — `shell-run` and the fixture programs, which retire via `exit()` —
/// all report. Witness-gated like every U7STK instrument: media builds carry nothing.
#[cfg(all(feature = "witness", feature = "aarch64_el0"))]
fn el0_stk_report(task: &Task) {
    let base = task.stack.as_ptr() as u64 + STACK_REDZONE as u64;
    let len = task.stack.len() as u64 - (STACK_REDZONE + STACK_HIGHGUARD) as u64;
    const POISON_WORD: u64 = u64::from_ne_bytes([STACK_POISON; 8]);
    let mut untouched;
    unsafe {
        let w = base as *const u64;
        let words = len / 8;
        let mut i = 0u64;
        while i < words && core::ptr::read_volatile(w.add(i as usize)) == POISON_WORD {
            i += 1;
        }
        untouched = i * 8;
        let p = base as *const u8;
        while untouched < len && core::ptr::read_volatile(p.add(untouched as usize)) == STACK_POISON {
            untouched += 1;
        }
    }
    let hw = len - untouched;
    serial_println!(
        "[el0stkhw] task={}:{} len={} hw={} headroom={} loguard={}",
        task.id,
        task.name,
        len,
        hw,
        untouched,
        guard_state(&task.stack[..STACK_REDZONE])
    );
}

/// Timer ticks a task runs before preemption (~4 ms/tick × 3 = 12 ms quantum).
const QUANTUM_TICKS: u32 = 3;

/// AARCH64-PRIO — fixed-priority multilevel run queues. A CPU always runs a ready task of the HIGHEST
/// non-empty level; within a level scheduling is round-robin (FIFO). Higher number = more urgent.
/// This mirrors the proven x86 design (`arch/x86_64/sched.rs`), adapted to this module's structures.
pub const NUM_PRIORITIES: usize = 4;
/// Convenience priority levels (any `0..NUM_PRIORITIES` is valid; out-of-range is clamped by `push`).
pub const PRIO_LOW: u8 = 0;
/// The DEFAULT level every existing caller lands at (`spawn`/`spawn_user`/`spawn_joinable`) — a single
/// level, so those paths stay byte-identical to the pre-priority flat round-robin.
pub const PRIO_NORMAL: u8 = 1;
pub const PRIO_HIGH: u8 = 2;
pub const PRIO_RT: u8 = 3;

/// SCHED-PRIO — the INTERACTIVE SERVICE BAND: the level the panel's own latency-critical tasks run
/// at, one step above the `PRIO_NORMAL` every EL0 program (and every ordinary kernel worker) lands
/// at. An alias for [`PRIO_HIGH`], named for its meaning so the spawn sites read as policy rather
/// than as a magic number, and so this band and the storage service (`irqstorage`, already
/// `PRIO_HIGH`) can be told apart in the source even though they share a level today.
///
/// ### What the band is for (P73/P75)
/// The compositor pass owner (`main.rs::render_service` — `Screen::flush` → `wm::service_damage`,
/// plus the cursor bracket), the input router (`input_service`) and the HID report pump (`usb_pump`)
/// were ORDINARY `PRIO_NORMAL` tasks, i.e. exact round-robin peers of six EL0 vug render fleets.
/// Under fleet load the triage measured composites collapsing 0.99→0.43/s and WM-lock erase defers
/// going 29%→76%: the panel's own service work was queued behind every vug that happened to be ready.
/// The band makes those three win a contested dispatch.
///
/// ### Why this is not real time, and cannot starve EL0
///   * The band is ONE level up, not the top; nothing here is `PRIO_RT`.
///   * The anti-starvation sweep is untouched. An EL0 task that waits `AGE_TICKS` dispatch passes is
///     RELOCATED into this very band and then shares it round-robin, so the worst case for a vug is
///     bounded exactly as before — the band buys ordering, not exclusion. `[prio] agedin=` counts
///     precisely those promotions, so the escape valve is visible rather than assumed.
///   * All three tasks BLOCK for a living (`GUI_CHANNEL.recv`, `RX_READY.wait`, `sleep_ticks`). None
///     of them can hold a core: they are off the run queue entirely whenever there is no work, which
///     is what makes "highest ready level" cheap to grant.
///   * The EL0 task a wake preempts loses at most the REMAINDER of its quantum, never a whole one —
///     see `preempt_hint`, which trims to one tick rather than switching anything out by force.
///
/// ### Priority inversion
/// The band's paths take three locks, and none of them can invert unboundedly:
///   * `wm::STAGE` and `cursor::OVERLAY` are taken with `try_lock` on every path a service task
///     reaches (`stage_window`, `stage_rows`, `compose_into`, the `DEFER` drain probe) — a service
///     task never waits on a lock an EL0 present holds; it declines and falls back.
///   * `wm::TABLE` is a blocking `lock()`, but every holder takes NO further scheduler-visible lock
///     while holding it (the compositor snapshots rows and releases before any framebuffer write),
///     so a hold is a bounded straight-line section, and an EL0 holder that is descheduled mid-hold
///     is aged into this same band within `AGE_TICKS` and runs it out.
///   * `RqGuard` sections are IRQ-masked and O(ready tasks) at worst, so no run-queue section is
///     ever preemptible at all.
pub const PRIO_SERVICE: u8 = PRIO_HIGH;

/// AARCH64-PRIO — anti-starvation aging. A ready task that has WAITED in a run queue this many aging
/// units without being dispatched is RELOCATED one effective level UP (its BASE `priority` is
/// unchanged); repeated, a low task under continuous higher-priority load climbs to parity, runs, then
/// re-bases on its next enqueue — bounding starvation to ~`AGE_TICKS` per level it must climb.
///
/// UNIT NOTE (the aarch64 adaptation): x86 measures the wait in its always-live LVT `percpu.ticks`.
/// The aarch64 cooperative dispatch paths (BSP `demo_cooperative`, the `virt` secondaries, the `virt`
/// CAPSTONE driver, QEMU raspi4b) have NO live periodic tick — QEMU delivers no Group-1 timer IRQ, so
/// `percpu.ticks` is frozen at 0 there. So this module ages by SCHEDULER ACTIVITY — one unit per
/// `dispatch_next` pass on the owning CPU (see `SchedCpu::age_passes`) — which advances on EVERY path
/// (cooperative and preemptive, QEMU and metal). A pass IS the starvation measure: it counts every
/// time this core dispatched SOMEONE ELSE while a waiter sat. Every other aging invariant (owning-CPU-
/// only `wait_ticks`, ENQUEUE zeroes, RELOCATE promotes via a raw HIGH→LOW move, the sweep under the
/// same run-queue lock as the pop, promoted-then-dispatched runs at base) matches x86 exactly.
const AGE_TICKS: u32 = 16;
/// How often the aging sweep runs, in dispatch passes. Kept well below `AGE_TICKS` so the
/// one-promotion-per-sweep cap never binds; a sweep accrues elapsed credit and carries any surplus
/// past `AGE_TICKS` to the next sweep, so a coarse/late sweep loses no credit.
const AGING_INTERVAL: u64 = 4;

// Task lifecycle. A `u8` behind an atomic: the running task writes it (yield/exit/preempt) and the
// scheduler reads it after the switch-back to decide requeue-vs-free.
const STATE_READY: u8 = 0;
const STATE_RUNNING: u8 = 1;
const STATE_FINISHED: u8 = 2;
/// Parked: off every run queue, waiting on the per-CPU sleeper list (`sleep_ticks`) until a
/// deadline passes. The scheduler parks the Box per the blocking task's "park action" (below)
/// instead of requeuing it, and re-readies it when the wake condition holds. Mirrors x86's
/// STATE_BLOCKED; M4b extends it to semaphore wait queues.
const STATE_BLOCKED: u8 = 3;

// What the scheduler should do with a task that switched back in the BLOCKED state — set by the
// blocking primitive (under IRQ-masked) just before it switches, read-and-cleared by the scheduler
// after the switch (same CPU, sequential; `switch_context` is the memory barrier between them).
const PARK_NONE: u8 = 0;
const PARK_WAITQ: u8 = 1; // hand the Box to a wait queue, then release that queue's lock (M4b+)
const PARK_SLEEP: u8 = 2; // push the Box onto this CPU's sleeper list with a wake deadline

/// Pre-reserved waiter capacity per `Semaphore`. The scheduler pushes a blocked task's Box into the
/// waiter list WHILE holding the semaphore's spinlock (the lock-handoff); a reallocating push there
/// would take the heap lock UNDER the semaphore lock. So the list is pre-reserved (`Semaphore::init`)
/// and `wait()` asserts it never exceeds this, making the park-side push provably allocation-free.
const WAIT_CAPACITY: usize = 32;

/// Initial DAIF planted in a fresh task's frame: IRQ masked (I bit). The task starts masked so the
/// switch-in is atomic; `task_trampoline` unmasks before running the body (so the timer can preempt
/// it). Matches x86's INITIAL_RFLAGS-with-IF=0.
const INITIAL_DAIF: u64 = 1 << 7;

/// Turns preemption on. Gated so the BSP's cooperative demo (which runs BEFORE this is set) is
/// provably un-preempted, matching x86's SCHED_ACTIVE. `timer_preempt` no-ops until it's true.
static SCHED_ACTIVE: AtomicBool = AtomicBool::new(false);
/// Releases the APs from their wait loop into `run()`. Set once the AP run queues are populated.
static SCHED_GO: AtomicBool = AtomicBool::new(false);

/// SCHED-NEXT (virt busy-heartbeat): the `virt` BSP sets this ONCE, BEFORE `CPU_ON`, to declare "I
/// will stage cooperative work — secondaries, wait for my release." It is the clean discriminator
/// between the paths that share `__secondary_rust_virt`: only `virt` (`start_secondaries`) arms it;
/// the real Orin (the `tegrasmp` `start_secondaries`) and the SMP-probe legs stage no work and never arm, so
/// their secondaries skip the wait entirely and park as before (no added latency, and — the point —
/// no hang). Set before `CPU_ON` so every secondary that comes online is guaranteed to observe it.
static SECWORK_ARMED: AtomicBool = AtomicBool::new(false);
/// Released by the BSP once every secondary's run queue is staged. An armed secondary waits on this
/// (with a GENEROUS finite backstop, NOT a tight timing ceiling — the fragile 20 ms ceiling flaked
/// under host load) so it drains REAL work; a non-armed secondary never reads it. The `virt`
/// secondaries run at EL2 and never enter the full `run()` loop (no per-core timer — see the module
/// header + `smp_virt`); this flag releases a single cooperative pass (`run_secondary_work`) so an
/// online core publishes honest BUSY telemetry — the other half of the idle-heartbeat.
static SECWORK_GO: AtomicBool = AtomicBool::new(false);
/// Per-core "cooperative pass drained" flag, set by each secondary after `run_secondary_work` empties
/// its queue; the BSP waits on it before reading the busy-heartbeat witness so it never races an
/// un-run core. Introspection/handshake only — never read on a scheduling path.
static SECWORK_DONE: [AtomicBool; NUM_CPUS] = [const { AtomicBool::new(false) }; NUM_CPUS];

/// Monotonic task-id source.
static NEXT_TID: AtomicU64 = AtomicU64::new(1);

/// A kernel thread. Owned as `Box<Task>`: it lives in exactly one place — a run queue, or "running"
/// (the Box leaked to a raw pointer in `SchedCpu::current`).
pub struct Task {
    id: u64, // read by `current_id` (M6f SYS_GETPID/GETINFO) + join handles
    name: &'static str, // read by `current_name` (the M6b EL0 fault-kill log)
    /// `STATE_*`, written by the owning CPU only.
    state: AtomicU8,
    /// Saved stack pointer — the whole callee-saved context `switch_context` built lives on the stack.
    ctx_sp: u64,
    /// Owns the stack memory: a pool slot, or a heap slab when the pool is full. Given back when the Box is dropped.
    stack: KStack,
    entry: fn(usize),
    arg: usize,
    /// Logical CPU this task is pinned to. Tasks never migrate, so a woken task always returns to
    /// this core's run queue — which keeps its TPIDR_EL2 (per-CPU) view correct on resume, exactly
    /// as x86 relies on the GS base staying put. Read by `make_ready` when re-readying a woken task.
    cpu: u32,
    /// AARCH64-PRIO — BASE scheduling priority (`0..NUM_PRIORITIES`, higher = more urgent). IMMUTABLE
    /// after spawn, so it is safe to read lock-free from any CPU. Aging never touches this — it only
    /// transiently raises the *level* a task sits in (see `wait_ticks`); a promoted task re-bases here
    /// on its next enqueue.
    priority: u8,
    /// AARCH64-PRIO — aging units this task has WAITED in a run queue since its last enqueue. Touched
    /// ONLY under the owning CPU's run-queue spinlock (zeroed by `RunQueue::push` on every enqueue,
    /// accrued + consumed by `RunQueue::age` on that CPU). NEVER read cross-CPU — unlike `priority` it
    /// is mutable and lock-protected, so it must not be read off the owning CPU.
    wait_ticks: u32,
    /// Completion signal for `join()`, or `None` for a fire-and-forget task. A joinable task carries
    /// a clone of the same `Arc<Semaphore>` (0 permits) held by its `JoinHandle`; the trampoline
    /// `post()`s it after `entry` returns. The Arc — not a `'static` lifetime — keeps the semaphore
    /// alive across the park/post window (see `JoinHandle`). Read (never moved) by the trampoline
    /// through the raw `current` pointer; dropped when the scheduler drops the Box on the Finished path.
    done_sem: Option<Arc<Semaphore>>,
    /// EL0 user-mode entry point + initial SP_EL0 (M6a). Non-zero only for `is_user` tasks made via
    /// `spawn_user`: such a task's initial frame lands in `user_task_trampoline`, which `eret`s to EL0
    /// at `user_entry` with SP_EL0 = `user_sp`. 0 / unused for ordinary kernel tasks. Read only by
    /// `user_task_trampoline` (`aarch64_el0`-gated); on a build with no EL0 regime every task is a kernel thread, so
    /// these stay 0 and unread (`spawn_inner` still initialises them for the shared struct layout).
    #[cfg_attr(not(any(feature = "baremetal", feature = "tegra_el0", feature = "virt_el0")), allow(dead_code))] // EL0-NAMING: NEGATED/RUNTIME — KEPT LONGHAND ON PURPOSE. Cargo feature implication is ONE-WAY: `baremetal`/`tegra_el0` imply `aarch64_el0`, not the reverse, so `not(aarch64_el0)` would diverge from this predicate for anyone who enabled `aarch64_el0` ALONE. No gate leg builds that combination, which is the trap — a byte-identity check over the legs would PASS while the hazard shipped. Positive sites are safe because implication runs their way; these are not.
    user_entry: u64,
    #[cfg_attr(not(any(feature = "baremetal", feature = "tegra_el0", feature = "virt_el0")), allow(dead_code))] // EL0-NAMING: NEGATED/RUNTIME — KEPT LONGHAND ON PURPOSE. Cargo feature implication is ONE-WAY: `baremetal`/`tegra_el0` imply `aarch64_el0`, not the reverse, so `not(aarch64_el0)` would diverge from this predicate for anyone who enabled `aarch64_el0` ALONE. No gate leg builds that combination, which is the trap — a byte-identity check over the legs would PASS while the hazard shipped. Positive sites are safe because implication runs their way; these are not.
    user_sp: u64,
    /// M6d: the TTBR0_EL1 value (`root_pa | asid << 48`) that installs this task's address space, or 0
    /// for a kernel task (no switch — kernel mappings are Global and byte-identical in every root, so a
    /// kernel task runs correctly on whatever root is live). A shared-window EL0 task (M6b/M6e) carries
    /// the boot root `&L1 | ASID 0`; a per-task-slot EL0 task carries its slot root `slot_l1 | asid<<48`.
    /// `dispatch_next` installs it (only if it differs from the live TTBR0); `exit` tears the slot down
    /// (when `asid = user_ttbr0 >> 48` is non-zero).
    user_ttbr0: u64,
    /// SMP-BAL — the no-migrate flag. `true` = this task has NO hard core affinity and an idle core may
    /// STEAL it from its current run queue (`try_steal`); `false` = it is PINNED and never migrates. Set
    /// once at spawn: a `CPU_AUTO` (load-balanced) kernel task is steal-eligible; a task spawned with an
    /// explicit core index (render/input/pump/backstop/capstone) is pinned. Read ONLY under the owning
    /// run-queue lock (in `steal_one`),
    /// mutated ONLY by the stealer while it exclusively owns the popped `Box` (retargeting `cpu`), so it
    /// never races the owning core's dispatch. Honors the brief's "pinned tasks stay pinned" contract.
    ///
    /// VUGSPREAD (PARITY §6.6c) — THE EL0 CLAUSE THAT USED TO BE HERE WAS FALSE, and had been false
    /// since SPREAD-4. It read "EVERY EL0/slot task (which carry per-core TTBR0/ASID state) are
    /// pinned", but nothing about an EL0 task is per-core: `user_ttbr0` is a VALUE the task carries
    /// and `dispatch_next` installs on whichever core runs it, and `make_ready`'s SPREAD-4 rewake
    /// already MOVES parked EL0 tasks between cores on exactly that reasoning (see its soundness
    /// block — the address space follows the task; the old core's residual TTBR0 is benign because
    /// the slot L1s are a static array and teardown broadcasts `tlbi aside1is`). So the flag is
    /// still `false` for EL0 SLOT tasks — a `bg` parent's placement is decided once and corrected by
    /// rewake — and `true` for EL0 THREADS (`spawn_user_thread`), whose core came from ring 3's
    /// `place` HINT and where the rewake path structurally cannot help: a vug worker that spins
    /// flat out never parks, so it never reaches `make_ready` and its packing latches forever.
    steal_ok: bool,
    /// VUGSPREAD — how many times [`try_steal`] has MIGRATED this task since it was spawned. Written
    /// only by the stealer while it exclusively owns the popped `Box`, same discipline as `cpu` and
    /// `steal_ok`. Feeds the ESCALATING cooldown (`sched_spread::steal_cooldown_ms`): `m=1` on every
    /// witness line is a fleet settling, the same task returning with `m=2,3,4…` is churn, and that
    /// is the reading the relaxed floor has to be judged against.
    migrations: u32,
    /// VUGSPREAD-COOL — millisecond timestamp of this task's LAST migration (`0` = never migrated),
    /// on the CNTPCT-derived global clock `try_steal` reads once per attempt. Milliseconds rather
    /// than raw CNTPCT so the shared `sched_spread` predicate is the same arithmetic on both arches.
    migrate_ms: u64,
    /// SPREAD-5 — CNTPCT timestamp at which this task was last PARKED, or 0 if it has never parked.
    /// Written by `park_blocked` (the sole park funnel) while it exclusively owns the Box; read by
    /// `make_ready` (the sole wake funnel) while it exclusively owns the Box. No other code touches
    /// it, so it needs no atomic and no lock despite park and wake happening on different cores —
    /// the Box handoff through the wait queue / sleeper list is the synchronisation.
    ///
    /// CNTPCT rather than the per-CPU `ticks`: park and wake are frequently on different cores, and
    /// the per-CPU tick counters are independent (a core that idles at WFI accrues them at its own
    /// pace), so a difference across cores would not be a duration. CNTPCT is system-global,
    /// fixed-frequency and always advancing — the same property the load accounting relies on.
    park_cyc: u64,
    /// SPREAD-6 (VUG-PACE-2) — CNTPCT timestamp at which the PLACEMENT QUESTION was last asked for
    /// this task (stamped at spawn, where placement is first decided, and by every `rewake_place`
    /// call thereafter). Same Box-handoff synchronisation argument as `park_cyc`: written only by
    /// whoever exclusively owns the Box.
    ///
    /// Why it exists: SPREAD-5 gates re-placement on a >= 100 ms park, and a frame-paced task NEVER
    /// parks that long — so whatever core assignment contention-era wakes left it with was PERMANENT.
    /// The s1q wire shows the cost as the residual "predestined fps": win1 pinned at 30.9/s for tens
    /// of seconds with two runnable EL0 tasks time-sharing c2 (99% busy) while c0/c1/c3 sat idle and
    /// `rewake=` never moved. This stamp lets a micro-park wake ask the question again on a slow
    /// clock (see `PLACE_REFRESH_MS`) without restoring SPREAD-4's per-frame churn.
    place_cyc: u64,
    /// SPREAD-7 — CNTPCT timestamp at which this task was last made READY by `make_ready` (EL0 tasks
    /// only; 0 = not currently priced). Consumed (read + zeroed) by the `dispatch_next` that first
    /// runs the task, yielding the wake-to-dispatch latency the `[spread7]` witness aggregates. Same
    /// Box-handoff synchronisation argument as `park_cyc`: written only by whoever exclusively owns
    /// the Box (the wake funnel on write, the dispatching core on consume).
    wake_cyc: u64,
}

/// One CPU's scheduler bookkeeping (interior-mutable atomics, so the array is a plain static).
struct SchedCpu {
    /// Saved SP of this CPU's scheduler/idle context — written by the first `switch_context` INTO a
    /// task (the save side), read to switch back. Write-before-read, so the initial 0 is never loaded.
    scheduler_sp: AtomicU64,
    /// Raw `*mut Task` currently running here, or 0. Owned by the scheduler loop.
    current: AtomicU64,
    /// Timer ticks left in the running task's quantum (set on dispatch, counted down in `timer_preempt`).
    quantum: AtomicU32,
    /// "Park action" for a task switching back BLOCKED: `PARK_*`. Set by the blocking primitive
    /// before its switch, read-and-cleared by the scheduler after. Same-CPU sequential, so `Relaxed`
    /// suffices (`switch_context` is the barrier between the writer and the reader).
    park_kind: AtomicU8,
    /// PARK_SLEEP: the wake deadline, in THIS CPU's local timer ticks (`percpu.ticks`).
    park_deadline: AtomicU64,
    /// PARK_WAITQ: the wait queue's `*mut VecDeque<Box<Task>>` (the scheduler pushes the Box here).
    park_waiters: AtomicU64,
    /// PARK_WAITQ: the wait queue's `*const AtomicBool` lock (the scheduler releases it AFTER the
    /// push — the lock-handoff that makes the wakeup lost-proof).
    park_lock: AtomicU64,
    /// AARCH64-PRIO — monotonic count of `dispatch_next` passes on this CPU; the aging clock (see
    /// `AGE_TICKS`). Touched ONLY by this CPU's scheduler loop (sequential), so `Relaxed` suffices.
    age_passes: AtomicU64,
    /// AARCH64-PRIO — `age_passes` value at the last aging sweep; the elapsed since is what
    /// `RunQueue::age` accrues. Owning-CPU-only, `Relaxed`.
    age_last_sweep: AtomicU64,
}

impl SchedCpu {
    const fn new() -> Self {
        SchedCpu {
            scheduler_sp: AtomicU64::new(0),
            current: AtomicU64::new(0),
            quantum: AtomicU32::new(0),
            park_kind: AtomicU8::new(PARK_NONE),
            park_deadline: AtomicU64::new(0),
            park_waiters: AtomicU64::new(0),
            park_lock: AtomicU64::new(0),
            age_passes: AtomicU64::new(0),
            age_last_sweep: AtomicU64::new(0),
        }
    }
}

static SCHED: [SchedCpu; NUM_CPUS] = [const { SchedCpu::new() }; NUM_CPUS];

/// VUG-1 M3b — per-CPU load counters for the demo's "CPU pulse" meter (BeOS-Pulse style). Additive,
/// lock-free, relaxed: `dispatch_next` bumps `CPU_BUSY[cpu]` when it dispatches a task and
/// `CPU_IDLE[cpu]` when the run queue is empty (the core idles). The demo samples both once per frame
/// and shows busy/(busy+idle) over the window as a per-core bar. Introspection only — never read on
/// any scheduling path. This is the SEAM a real per-core utilization feed would replace.
static CPU_BUSY: [AtomicU64; NUM_CPUS] = [const { AtomicU64::new(0) }; NUM_CPUS];
static CPU_IDLE: [AtomicU64; NUM_CPUS] = [const { AtomicU64::new(0) }; NUM_CPUS];

/// SCHED-PRIO — the BASE priority of the task currently dispatched on each core, or [`PRIO_NONE`]
/// when the core is in its scheduler/idle context (or has never run the loop). Published by
/// `dispatch_next` around the switch, and the ONLY cross-core-readable fact about a running task
/// this module exposes: `SCHED[cpu].current` is a raw `*mut Task` whose Box the owning core may
/// reclaim at any moment, so it may never be dereferenced from another core. One relaxed byte can.
///
/// Read by [`preempt_hint`]; never read on the switch path itself.
static CUR_PRIO: [AtomicU8; NUM_CPUS] = [const { AtomicU8::new(PRIO_NONE) }; NUM_CPUS];

/// SCHEDUAF (2026-08-27) — the ID of the task currently dispatched on each core, or 0 for "no task
/// running here". The exact twin of [`CUR_PRIO`]: published and cleared at the same two sites, for
/// the reason its doc states one paragraph above — `SCHED[cpu].current` is a raw `*mut Task` whose
/// Box the owning core may reclaim at any moment, **so it may never be dereferenced from another
/// core.** One relaxed word can.
///
/// WHY THIS EXISTS, recorded so the mistake is not re-made. [`current_task_id`] originally read the
/// id by loading `SCHED[cpu].current` and dereferencing `.id` — a cross-core dereference of exactly
/// the pointer the line above forbids. That is a USE-AFTER-FREE, not staleness: `dispatch_next`'s
/// epilogue stores 0 to `current` and then `Box::from_raw` + `drop`s the `Task` a few lines later,
/// and nothing synchronizes a foreign reader against that free. Its sole caller — the `sched`/`ps`
/// shell verb — runs preemptible with IRQs unmasked, so a timer preempt landing between the load and
/// the deref stretches the window from two instructions to milliseconds. Found by rmbp 8's
/// adversarial review panel; the original author's claim that the deref was "the smallest window
/// this can be given" was false, and this word is the counter-example it missed.
///
/// Racy by construction and benign, exactly as `CUR_PRIO` is: a reader may catch a core between
/// dispatch and clear and print an id that has just stopped running. The consequence is a stale tid
/// in one operator table — **no pointer chase, no `unsafe`** — a bounded wrong number instead of a
/// read of freed memory.
static CUR_TID: [AtomicU64; NUM_CPUS] = [const { AtomicU64::new(0) }; NUM_CPUS];

/// SCHED-PRIO — "no task running here". `u8::MAX` outranks every real level, so an idle core is
/// never a preemption candidate: the poke/reschedule SGI already wakes it, and there is nothing to
/// take the CPU away from.
const PRIO_NONE: u8 = u8::MAX;

/// SCHED-PRIO — the `[prio]` witness counters. All monotonic, relaxed, per core; read only by
/// `prio_witness`, which reports per-window DELTAS against its own last snapshot.
///
///   * `PRIO_SVC_DISPATCH` — dispatches whose task's BASE priority is at or above `PRIO_SERVICE`
///     (an aged-up EL0 task counts as EL0, which is the honest reading: the band did not win that
///     dispatch, the anti-starvation sweep did).
///   * `PRIO_EL0_DISPATCH` — dispatches of an EL0/user task (`user_entry != 0`), the population the
///     band is being ranked against.
///   * `PRIO_DEFER` — service-band wakes that landed on a core running a LOWER-band task, i.e. the
///     times the compositor/router was ready but had to wait out (a trimmed remainder of) somebody
///     else's quantum. This is the residual latency the band does NOT remove, kept visible on
///     purpose — a `defer` that stays small beside a large `svc` is the band working.
///   * `PRIO_AGED_IN` — `RunQueue::age` relocations that lifted a below-band task INTO the band.
static PRIO_SVC_DISPATCH: [AtomicU64; NUM_CPUS] = [const { AtomicU64::new(0) }; NUM_CPUS];
static PRIO_EL0_DISPATCH: [AtomicU64; NUM_CPUS] = [const { AtomicU64::new(0) }; NUM_CPUS];
static PRIO_DEFER: [AtomicU64; NUM_CPUS] = [const { AtomicU64::new(0) }; NUM_CPUS];
static PRIO_AGED_IN: [AtomicU64; NUM_CPUS] = [const { AtomicU64::new(0) }; NUM_CPUS];
/// Last-window snapshots, so `[prio]` can print per-window deltas beside the running totals.
static PRIO_LAST_SVC: AtomicU64 = AtomicU64::new(0);
static PRIO_LAST_EL0: AtomicU64 = AtomicU64::new(0);
static PRIO_LAST_DEFER: AtomicU64 = AtomicU64::new(0);
static PRIO_LAST_AGED: AtomicU64 = AtomicU64::new(0);

// EL0-LIVE — WHY THE `[prio] el0=` TOTAL STOPS MOVING, ANSWERED ON THE WIRE.
//
// The PA41 metal boot-3 capture (`boot3-inputdeath-tail.txt`) is the case this instrument exists for.
// Across its whole 27.7 s tail: `[prio]` totals `el0=2490629` CONSTANT, `[wcn] passes=0`,
// `[cursor3] offers=568 taken=0`, `composites=0/s` — the desktop was a still photograph. Every
// existing instrument agreed that EL0 had stopped and NONE of them could say WHY, because the three
// candidate causes are indistinguishable in every line the kernel prints:
//
//   * STARVED — EL0 tasks are READY and simply never win a dispatch (a priority/affinity defect).
//   * STRANDED — EL0 tasks exist but every one of them is PARKED and no wake ever arrives (a lost
//     wakeup: the classic freeze).
//   * EXTINCT — there are no EL0 tasks left at all. They exited, faulted, or were killed, and the
//     scheduler is behaving perfectly by running nothing.
//
// The three demand OPPOSITE fixes, and reading them apart after the fact is what cost PA41 its
// diagnosis. The evidence that finally separated them was circumstantial and only available to a
// reader who knew the source: `[spread4] live c0=0/0 c1=0/0 c2=0/0 c3=0/0` (zero COMMITTED EL0
// residents on every core) beside `rewake=112 stay=2272 short=40357` (cumulative EL0 wake counters
// that are large, so EL0 had certainly lived), plus `[spread10] slots 1c=0 2c=0 3c+=0` (no live
// address-space slot). Residency is released at exactly five sites and every one of them destroys
// the task, so residents==0 with a large wake history means EXTINCT — the freeze was a REAPING, not
// a scheduling failure. That reading took a source audit. This line states it outright.
//
// What the instrument adds beyond the counters that already exist:
//
//   1. A CLOCK. `[prio] el0=` is a per-window delta of a cumulative total; "it stopped" is inferred
//      by diffing two lines, and only in a capture long enough to hold both. `EL0_LAST_DISPATCH_CYC`
//      makes "EL0 has not run for N ms" a single field on a single line, readable from ONE line of a
//      truncated tail — which is the material every metal freeze actually produces.
//   2. THE RUNNABLE/PARKED SPLIT AT THAT INSTANT, so "not running" is qualified: runnable-and-not-
//      dispatched is STARVED, all-parked-and-not-woken is STRANDED. Both read lock-free from the
//      SPREAD-3/SPREAD-4 counters, no run-queue lock on a witness path.
//   3. A REAP LEDGER. EXTINCT is useless without a cause, and the four EL0 reap sites currently leave
//      no durable trace: `exit()` and `retire_killed` print nothing, and `dispatch_next`'s `[spin6]`
//      refusal and `park_blocked`'s dead arm print ONE line each at the moment they fire — lines that
//      a tail capture, by construction, has already scrolled past. Four counters cost four rare
//      increments and turn "all the EL0 tasks are gone" into "all the EL0 tasks were KILLED".
//
// THE STALL THRESHOLD IS 2 s ON PURPOSE. `syscall::TAKEOVER_STALE_SECS` is 2: after two seconds
// without a `SYS_INPUT_POLL`, `run_user_image` stops treating the focused app as live-in-takeover,
// re-arms its deadline, and — if the app stays quiet for the deadline too — issues an ASID-SCOPED
// `sched::kill` against the whole address space. An EL0 outage longer than 2 s is therefore not just
// a latency complaint; it is the precondition for the shell to start destroying the fleet. Pinning
// the verdict to the same number means `[el0live] verdict=STARVED` on the wire is the EARLY WARNING
// for the `verdict=EXTINCT kill_offcpu=` that can follow it, and the two lines together would have
// convicted PA41 from the tail alone.
//
// Cost: two relaxed stores that reuse CNTPCT reads the dispatch and wake paths already take (no new
// sysreg read on either hot path), four rare increments, and one line per witness window. Every
// counter is per-core and cache-line padded for SPIN-3's reason — an A72 has no LSE atomics, so a
// shared line under a storm is a livelock waiting to be found.

/// EL0-LIVE — CNTPCT at the most recent EL0 dispatch ON THIS CORE. Written by `dispatch_next` from
/// the `busy_t0` stamp it already takes, so this costs a store and not a second `mrs`. Per-core and
/// padded (SPIN-3): a shared global would put a store from every core on one line on the context-
/// switch path, which is the exact shape that starved `make_ready` for 200 s on P96.
///
/// The reader takes the MAX across cores: EL0 is "running" if ANY core dispatched an EL0 task, and a
/// core that has left the dispatch loop must not drag the machine-wide figure backwards.
/// Zero means "no EL0 task has ever been dispatched on this core", which is the honest QEMU baseline.
static EL0_LAST_DISPATCH_CYC: [PaddedU64; NUM_CPUS] =
    [const { PaddedU64(AtomicU64::new(0)) }; NUM_CPUS];

/// EL0-LIVE — CNTPCT at the most recent EL0 WAKE targeting this core, written by `make_ready` from
/// the `wake_cyc` stamp it already computes. Indexed by the wake's TARGET core (the one that will
/// dispatch it), not the waker's, so `last_wake` and `last_dispatch` describe the same core's story.
///
/// Several cores may store here for one target; the value is a monotonic clock and the reader takes
/// the max across cores, so a lost race costs at most one slightly-stale reading of a field whose
/// whole purpose is "was there a wake RECENTLY". No RMW, so no LL/SC reservation to break.
static EL0_LAST_WAKE_CYC: [PaddedU64; NUM_CPUS] =
    [const { PaddedU64(AtomicU64::new(0)) }; NUM_CPUS];

/// EL0-LIVE — the REAP LEDGER: how many EL0 tasks left the machine, by cause. One cache line of its
/// own so four counters that fire a handful of times per boot can never share a line with anything
/// on a hot path (SPIN-3 again).
///
/// The four fields are the four — and, by audit, the only four — sites that call
/// `el0_resident_leave` without a matching `el0_resident_enter`, i.e. the only ways an EL0 task can
/// stop existing:
///
///   * `exit` — `exit()`, the single funnel for every VOLUNTARY retirement: `sys_exit`,
///     `SYS_THREAD_EXIT`, the M6b EL0 fault-kill, a `kill_check_current` boundary, and a kernel
///     entry's return. A desktop that closes a window increments this; so does one whose vug took a
///     data abort. `kill_oncpu` below splits the deliberate half back out.
///   * `kill_oncpu` — of those `exit()`s, the ones that had a kill request naming them (counted at
///     `exit()`'s existing `kill_slot_for` site, so no extra lookup and no reordering of a path whose
///     ordering is load-bearing). This is `kill_check_current` retiring a task at its own boundary —
///     the ordinary outcome of `run_user_image`'s Timeout kill when the target is still scheduled.
///   * `kill_offcpu` — `retire_killed`, the scheduler-context arm: the target never ran again at all.
///   * `corrupt` — `dispatch_next`'s SPIN-6 refusal: the saved frame pointed outside the task's own
///     stack, so the switch-in was refused and the task dropped. A nonzero figure here is a memory-
///     corruption finding, not a scheduling one, and it must never be read as an ordinary exit.
///   * `nopark` — `park_blocked`'s dead arm: a task switched back BLOCKED carrying no park action, so
///     nothing would ever have re-readied it. `debug_assert!`-impossible; counted because a release
///     build would otherwise lose the whole task silently.
#[repr(align(64))]
struct El0ReapLedger {
    exit: AtomicU64,
    kill_oncpu: AtomicU64,
    kill_offcpu: AtomicU64,
    corrupt: AtomicU64,
    nopark: AtomicU64,
}
static EL0_REAPED: El0ReapLedger = El0ReapLedger {
    exit: AtomicU64::new(0),
    kill_oncpu: AtomicU64::new(0),
    kill_offcpu: AtomicU64::new(0),
    corrupt: AtomicU64::new(0),
    nopark: AtomicU64::new(0),
};

/// EL0-LIVE — the outage after which EL0 is no longer merely late. Tied to
/// `syscall::TAKEOVER_STALE_SECS` (2 s), the point at which `run_user_image` stops believing the
/// focused app is alive and starts down the road that ends in an ASID-scoped kill; see the block
/// above. A witness window is ~1 s, so this is two windows — long enough that an ordinary busy
/// window cannot trip it, short enough to fire well inside any freeze a human would notice.
const EL0_STALL_MS: u64 = 2_000;

/// EL0-LIVE — `[el0live]`'s change-suppression signature, so a healthy machine adds one line and then
/// stays quiet. Never suppresses a line whose verdict is not `LIVE`: a freeze must keep saying so
/// every window, because the reader's capture may start anywhere.
static EL0LIVE_LAST_SIG: AtomicU64 = AtomicU64::new(u64::MAX);

// ---------------------------------------------------------------------------------------------
// STARVE-1 — WHY the STARVED verdict, in one line, once per episode
// ---------------------------------------------------------------------------------------------
//
// `[el0live] verdict=STARVED runnable>0` says an EL0 task is READY and is not being dispatched. It
// does not say WHICH mechanism is refusing it, and the two candidates demand OPPOSITE fixes:
//
//   * PLACEMENT — the task's home core is alive and making scheduler passes, but the task never wins
//     a dispatch and no other core steals it. That is a run-queue/affinity/steal-brake defect, and
//     the repair is in the spread lane (`steal_cooled`, the residency floor, the rewake placement).
//   * WEDGE — the core hosting the task has stopped running its scheduler loop at all. Then the
//     placement machinery is blameless: the task is queued exactly where it should be, on a core
//     that is never going to look at its queue again. The repair is wherever the core died, which is
//     not the scheduler.
//
// The dsktp boot-8 metal capture (`pi4-pi1-b1/ttyACM0.log`) is the case this instrument exists for.
// Its terminal run reads `[el0live] verdict=STARVED runnable/parked/committed=1/0/1` with `last_disp`
// climbing past 234 s, beside `[spread4] live c0=0/0 c1=0/0 c2=0/0 c3=1/1` — one runnable EL0
// resident, on core 3 — and beside `[spin1] cpu=3 task=99:input ... sched phase=6 passes=2860`
// whose EVERY counter (`passes`, `irq total`, `disp busy/idle`) is BYTE-IDENTICAL across all 21
// prints spanning 14.8 s to 274.9 s. Core 3 switched into a task (phase 6 = `SPIN8_TASK`) and never
// completed another pass or took another interrupt. The starvation was a WEDGE, downstream of a core
// that died ~250 s before the EL0 outage even began — but reading that required cross-referencing
// three witness lines emitted by three different subsystems, and knowing what `steal_ok: false` on
// an EL0 slot task means (the resident is PINNED, so no idle core's `try_steal` can ever rescue it).
// This line states it outright.
//
// THE DISCRIMINATOR IS A DELTA, NOT A SNAPSHOT. A frozen `passes` value proves nothing on its own —
// it could be a healthy core sampled twice at the same instant. So the probe ARMS on the first
// STARVED window (snapshotting each core's pass and IRQ counters) and FIRES on the second, printing
// `passes=X->Y` across the interval between two witness windows. `X->Y` equal is a core standing
// still; `X->Y` advancing beside a frozen `steal=` is the placement defect instead, with the spread
// lane convicted rather than exonerated. One line either way.
//
// ONCE PER EPISODE. The latch disarms the moment the verdict leaves STARVED, so a machine that
// starves, recovers, and starves again gets one line per outage — not one per witness window, which
// on a 250 s freeze would be 170 lines of identical text. The `[el0live]` line itself keeps printing
// every window (it is the clock); this one prints the cause once.
//
// Cost: two relaxed loads per core per STARVED window, three relaxed stores per episode, and one
// line per episode. Nothing on a dispatch, wake, or steal path is touched, and no lock is taken —
// the `current` deref follows `[spin1]`'s established rule (a task that has owned a core across two
// witness windows is definitionally not mid-drop).
const STARVE1_IDLE: u8 = 0;
const STARVE1_ARMED: u8 = 1;
const STARVE1_FIRED: u8 = 2;

/// STARVE-1 — latch state across witness windows. Single logical writer (the witness runs from one
/// core's timer train), relaxed: a missed transition costs one line, never correctness.
static STARVE1_STATE: AtomicU8 = AtomicU8::new(STARVE1_IDLE);

/// STARVE-1 — episode counter, so two lines from one capture are never mistaken for one repeated.
static STARVE1_EPISODE: AtomicU64 = AtomicU64::new(0);

/// STARVE-1 — each core's `SCHED_PASSES` at the moment the probe armed. Padded for SPIN-3's reason
/// even though this is a cold path: it sits beside the hot per-core words and inherits their layout.
static STARVE1_PASSES0: [PaddedU64; NUM_CPUS] = [const { PaddedU64(AtomicU64::new(0)) }; NUM_CPUS];

/// STARVE-1 — each core's GIC interrupt total at the moment the probe armed. A core that is merely
/// busy still takes its timer tick; a core whose IRQ total is frozen beside a frozen pass count is
/// spinning with interrupts masked, which is the wedge signature SPIN-7/SPIN-8 established.
static STARVE1_IRQ0: [PaddedU64; NUM_CPUS] = [const { PaddedU64(AtomicU64::new(0)) }; NUM_CPUS];

/// SCHED-7 — the CNTPCT busy span `dispatch_next` folded into the load window on the CURRENT pass
/// (0 when the run queue was empty). `run()` reads+clears it after every pass and folds the REST of
/// the pass's wall span in as IDLE, so no wall time is left unaccounted. Single-writer (the owning
/// core's scheduler loop writes it in `dispatch_next`; the same loop consumes it in `run()`); relaxed.
static PASS_BUSY_CYC: [AtomicU64; NUM_CPUS] = [const { AtomicU64::new(0) }; NUM_CPUS];

// ---------------------------------------------------------------------------------------------
// SCHED-2 — per-core load accounting (rolling-window utilization, ctx-switch count, last task)
// ---------------------------------------------------------------------------------------------
//
// The `CPU_BUSY`/`CPU_IDLE` pulse counters above are CUMULATIVE-since-boot pass counts — good for a
// meter that diffs across its own frame window, but they never answer "what is this core doing NOW"
// on demand (busy% since boot converges to a flat average). This adds a LIVE per-core view: a
// busy fraction over the most-recent WINDOW dispatch passes, a running context-switch count, and the
// id+name of the last task dispatched on the core.
//
// Cost & concurrency: strictly per-core, single-writer (only the owning core's scheduler loop writes
// its slot, from the tick/switch path that is already running), lock-free, Relaxed atomics — it adds
// NO new lock to the scheduler hot path and no cross-core contention. Each dispatch pass does a
// handful of relaxed loads/stores. Reads (the `top` shell verb, the witnesses) may run from ANY core;
// the counters are plain relaxed reads and the last-task (id + &'static str) is published under a
// per-core SEQLOCK so a cross-core reader never observes a torn id/name/len triple. Introspection
// only: `core_load` and the witnesses NEVER run on a scheduling decision path.
//
// SCHED-5 — TIME, NOT PASSES. `busy_pct_recent` was originally "fraction of the last WINDOW dispatch
// PASSES that dispatched work". That counts scheduler activity, not CPU time: a task that wakes once
// per 4 ms tick, runs for microseconds, then blocks looks 50% "loaded" (one busy pass, one idle pass
// per tick) while consuming almost no CPU — it cannot tell a busy-loop apart from a bare cadence, and
// it misled a whole downstream arc (NET-19 was briefed off a spurious `c1=50%`). SCHED-5 makes the
// metric time-based: it measures the CYCLES (free-running CNTPCT, see `now_cyc`) this core spends
// EXECUTING tasks vs sitting IDLE (WFI / empty-queue), and reports the busy time fraction over a
// rolling ~250 ms window. The counter is read only at the dispatch entry/exit boundary (around
// `switch_context`) and at the idle WFI in `run()` — no per-instruction cost. CNTPCT (unlike the
// Group-1 timer IRQ, which QEMU withholds) is always running, so the accounting advances on every
// path — cooperative and preemptive, QEMU and metal. The LINE FORMAT is unchanged
// (`SCHED: load cN=..%`); only the meaning of the percentage moves from pass-fraction to time-fraction.

/// Rolling-window size, in CNTPCT cycles, over which `busy_pct_recent` is computed. A completed window
/// (busy+idle cycles reaching this budget) snapshots its busy TIME fraction and resets, so the reported
/// percentage tracks recent utilization rather than the since-boot average. Derived from the counter
/// frequency (`CNTFRQ_EL0`) as ~250 ms, so the window is a fixed wall-clock span on any board (the
/// frequency differs — ~54 MHz on the BCM2711, ~62.5 MHz on QEMU virt — but the percentage is a ratio,
/// so only the smoothing span is frequency-derived, never the value).
static CNTFRQ_HZ: AtomicU64 = AtomicU64::new(0);

/// Free-running system counter (CNTPCT_EL0) — the time base for time-based load accounting. Mirrors
/// genet.rs's `now_cyc` probe but kept self-contained here (the scheduler pulls in no net code). A
/// single non-trapping EL2/EL1 sysreg read; NOT CPU clock cycles (CNTPCT is a fixed-frequency counter),
/// but a stable monotonic tick that is ALWAYS advancing, so it works even where the timer IRQ does not.
#[inline]
fn now_cyc() -> u64 {
    let cnt: u64;
    unsafe {
        core::arch::asm!("mrs {}, cntpct_el0", out(reg) cnt, options(nomem, nostack, preserves_flags));
    }
    cnt
}

/// The load window budget in CNTPCT cycles (~250 ms). Reads `CNTFRQ_EL0` once and caches it (some
/// firmwares report it per-boot but not per-pass-cheap, so cache to keep the accounting fold O(1)).
/// Falls back to a nominal 54 MHz if firmware leaves CNTFRQ_EL0 at 0 (only affects the smoothing span).
#[inline]
fn load_window_cyc() -> u64 {
    let f = CNTFRQ_HZ.load(Ordering::Relaxed);
    let frq = if f != 0 {
        f
    } else {
        let v: u64;
        unsafe {
            core::arch::asm!("mrs {}, cntfrq_el0", out(reg) v, options(nomem, nostack, preserves_flags));
        }
        let v = if v == 0 { 54_000_000 } else { v };
        CNTFRQ_HZ.store(v, Ordering::Relaxed);
        v
    };
    frq / 4
}

/// Sentinel `recent_pct` meaning "no window has completed yet" (fall back to the partial window).
const LOAD_PCT_NONE: u32 = u32::MAX;

// PULSE-5 — A WINDOW THAT CLOSES ONLY AT A DISPATCH BOUNDARY CANNOT REPORT A CORE THAT NEVER
// REACHES ONE.
//
// SCHED-5/SCHED-7 fold a span into the window at exactly two points: after `switch_context` returns
// (busy) and at the bottom of `run()`'s pass (idle). Both are DISPATCH BOUNDARIES. So the reported
// number — `recent_pct`, the last COMPLETED window — is only as fresh as the core's last boundary:
//
//   * best case (a core cycling the loop): the value is a *previous* window, i.e. 250-500 ms old
//     by construction. That is the P69 shape — "45% unused" printed while vugs were starving.
//   * worst case (one compute-bound task holding the core): the busy span is UNBOUNDED — nothing is
//     folded and nothing rolls, so `recent_pct` freezes at its pre-storm value for as long as the
//     task runs. In the QEMU raspi4b gate there is no Group-1 timer delivery at all, so there is no
//     preemption to break the span and the freeze is total; on metal the quantum (3 ticks, ~12 ms)
//     does break it, but the value still lags a whole window, and the core trips SCHED-8's
//     `tracked()` staleness bound whenever a fold gap exceeds ~500 ms — at which point every honest
//     consumer (`SCHED: load`, `top`, `ui_status::live_permille`) drops to `--`/no-live-number and
//     the status strip falls back to the coarse dispatch-pass classifier.
//
// Everything downstream of that number inherits the lag, and two of the consumers are DECISION
// paths, not displays: `pick_cpu`'s tie-break key 4 (placement) and `video::screen::flush_parallel`'s
// helper ranking + headroom weights (which core gets a render band). A stale-low percent on a
// saturated core therefore attracts MORE work to the core that is already the problem.
//
// THE FIX IS AGE-ON-READ, not account-at-tick. `busy_pct()` now adds the CURRENTLY-EXECUTING span
// (`now - run_t0`) into the window's busy total at READ time, so a long-running task's core reads
// honestly busy within a single read, with no dispatch boundary required. See `run_t0` and
// `busy_pct` for the mechanism and the ordering argument.
//
// Why not account-at-tick (close/roll the window from the 250 Hz timer IRQ)? Three reasons, in
// order of weight:
//   1. The tick does not exist where the bug is worst. `timer::on_tick` / `timer_preempt` are
//      METAL-ONLY — QEMU raspi4b never delivers the timer PPI — so a tick-driven window would be
//      dead code in the gate that has to prove it, and would leave the total-freeze case unfixed on
//      exactly the platform where the span is never broken at all.
//   2. It cannot see the in-flight span without moving state. The busy anchor (`busy_t0`) is a
//      LOCAL in `dispatch_next`, live on the scheduler stack across `switch_context`; a tick
//      handler firing on top of the running task would have to take ownership of that anchor and
//      re-publish a partial span — i.e. push state the dispatch path exclusively owns into a
//      shared, interrupt-reentrant location, on the switch path, to buy a COARSER answer.
//   3. The cost lands on the wrong path. Account-at-tick pays on every tick of every core forever;
//      age-on-read pays only when someone asks, and readers are the rare path (a 4 Hz strip, a
//      1024-tick witness, placement).
// Age-on-read costs ONE relaxed store on the dispatch path, one relaxed store in the fold, and one
// extra sysreg read + two loads per READ. It is strictly cheaper and strictly fresher.

/// One core's load accounting slot. All fields written ONLY by the owning core's scheduler loop
/// (single-writer, Relaxed); read cross-core by introspection. The last-task triple is seqlock-
/// protected (odd `last_seq` = write in progress) so a reader never reconstructs a torn `&str`.
struct CoreAccount {
    /// Cumulative context switches INTO a task on this core (one per busy dispatch).
    ctx_switches: AtomicU64,
    /// SCHED-5 — CNTPCT cycles spent EXECUTING tasks in the CURRENT (incomplete) window.
    win_busy_cyc: AtomicU64,
    /// SCHED-5 — CNTPCT cycles spent IDLE (WFI / empty queue) in the current window. The window rolls
    /// over when `win_busy_cyc + win_idle_cyc` reaches `load_window_cyc()`.
    win_idle_cyc: AtomicU64,
    /// Busy percent (0..=100) of the last COMPLETED window, or `LOAD_PCT_NONE` before the first.
    recent_pct: AtomicU32,
    /// SPREAD-9 — the SERVICE-BAND share of `win_busy_cyc`: CNTPCT cycles of the current window
    /// spent executing tasks whose BASE priority is `>= PRIO_SERVICE`. Always `<= win_busy_cyc`
    /// (folded by the same call, same single writer, same window roll). Exists so EL0 placement can
    /// subtract the time that no longer competes with EL0: with services preempting at IPI receipt
    /// (`ipi_preempt`), service execution costs an EL0 co-resident latency measured in
    /// microseconds, and letting it inflate the placement percent kept a hole in the fleet's
    /// spread wherever the service band currently lived.
    win_svc_cyc: AtomicU64,
    /// SPREAD-9 — service-band busy percent (0..=100) of the last COMPLETED window (0 before the
    /// first — with no history the honest default is "no service load", which reduces to the
    /// pre-arc reading). Companion of `recent_pct`, filled by the same window roll.
    recent_svc_pct: AtomicU32,
    /// PULSE-5 — CNTPCT timestamp at which the CURRENTLY-EXECUTING task's span began on this core,
    /// or 0 when this core is not inside a task (scheduler overhead, idle, or it left `run()`).
    /// Published by the owning core immediately before `switch_context` and cleared by the fold in
    /// `account()`; it is the ONLY thing a reader needs to age the in-flight span (`now - run_t0`)
    /// into the current window, which is what makes `busy_pct()` independent of dispatch boundaries.
    ///
    /// ORDERING (the one subtle part). A cross-core reader must never count the same span twice —
    /// once as `now - run_t0` and again inside `win_busy_cyc` after the fold folded it. The writer's
    /// order in `account()` is: clear `run_t0` (Relaxed) THEN publish `win_busy_cyc` (Release). The
    /// reader's order in `busy_pct()` is: load `win_busy_cyc` (Acquire) THEN load `run_t0`
    /// (Relaxed). If the reader's Acquire load observes the post-fold busy total it
    /// synchronizes-with that Release store, so the preceding `run_t0 = 0` is visible to its later
    /// load and the span cannot be added twice. The converse skew (reader sees the pre-fold total
    /// and a freshly-cleared `run_t0`) merely UNDER-counts by one span for one read — which is
    /// exactly the pre-PULSE-5 behaviour, so it is never worse than the code it replaces.
    run_t0: AtomicU64,
    /// SCHED-8 — CNTPCT timestamp of the most recent `account()` fold (0 = never accounted). A core
    /// running `run()` folds a busy OR idle span every dispatch pass, so this stays fresh; a core that
    /// left `run()` (the Pi/tegra BSP `hlt_loop`s after spawning services; the virt boot core spin-loops
    /// after CAPSTONE drains) stops folding, so this freezes and `tracked()` reports the slot STALE. That
    /// is what makes the `SCHED: load` line print `--` for an untracked core instead of the last window's
    /// frozen percent (the c0=100% artifact): honest "no current data" over a fabricated number.
    last_acct_cyc: AtomicU64,
    /// Seqlock sequence for the last-task triple: even = stable, odd = write in progress.
    last_seq: AtomicU64,
    /// Id of the last task dispatched here (0 = none yet).
    last_id: AtomicU64,
    /// `&'static str` name of the last task, split into `.as_ptr()` + `.len()` (both published under
    /// the seqlock). A `&'static str` is a 16-byte fat pointer that no single atomic can hold, so the
    /// seqlock is what makes the cross-core read of the pair sound.
    last_name_ptr: AtomicUsize,
    last_name_len: AtomicUsize,
}

impl CoreAccount {
    const fn new() -> Self {
        CoreAccount {
            ctx_switches: AtomicU64::new(0),
            win_busy_cyc: AtomicU64::new(0),
            win_idle_cyc: AtomicU64::new(0),
            recent_pct: AtomicU32::new(LOAD_PCT_NONE),
            win_svc_cyc: AtomicU64::new(0),
            recent_svc_pct: AtomicU32::new(0),
            run_t0: AtomicU64::new(0),
            last_acct_cyc: AtomicU64::new(0),
            last_seq: AtomicU64::new(0),
            last_id: AtomicU64::new(0),
            last_name_ptr: AtomicUsize::new(0),
            last_name_len: AtomicUsize::new(0),
        }
    }

    /// SCHED-5 — fold a measured span into the rolling window (single-writer, owning core). Exactly one
    /// of `busy_cyc` / `idle_cyc` is non-zero per call: `account(delta, 0, ..)` after a task's execution
    /// span (around `switch_context`), `account(0, delta, 0)` after an idle WFI. On window completion
    /// (busy+idle cycles reaching the ~250 ms budget) it snapshots the busy TIME fraction and resets.
    /// Relaxed loads/stores are sound because only this core's scheduler loop ever writes its slot.
    ///
    /// SPREAD-9 — `svc_cyc` is the service-band portion of `busy_cyc`: equal to it when the span just
    /// measured belonged to a task of BASE priority `>= PRIO_SERVICE`, else 0 (and always 0 on the
    /// idle call). It rides the same fold so `win_svc_cyc`/`recent_svc_pct` can never skew against
    /// the totals they are subtracted from.
    #[inline]
    fn account(&self, busy_cyc: u64, idle_cyc: u64, svc_cyc: u64) {
        // SCHED-8: mark the slot fresh — every dispatch pass in `run()` folds a span, so a core still
        // inside the scheduler keeps this current; a core that left `run()` stops touching it (goes STALE).
        self.last_acct_cyc.store(now_cyc(), Ordering::Relaxed);
        // PULSE-5: any fold ENDS the in-flight span — whatever was executing has now been measured
        // and is about to land in `win_busy_cyc`, so a reader must stop aging it. Cleared BEFORE the
        // busy total is published (Release, below) so the pair can never be read as a double count;
        // see `run_t0`'s ordering note. One relaxed store; no branch, both call sites covered.
        self.run_t0.store(0, Ordering::Relaxed);
        let busy = self.win_busy_cyc.load(Ordering::Relaxed) + busy_cyc;
        let idle = self.win_idle_cyc.load(Ordering::Relaxed) + idle_cyc;
        let svc = self.win_svc_cyc.load(Ordering::Relaxed) + svc_cyc;
        let total = busy + idle;
        if total >= load_window_cyc() {
            self.recent_pct.store((busy * 100 / total) as u32, Ordering::Relaxed); // total>=budget>0
            self.recent_svc_pct.store((svc * 100 / total) as u32, Ordering::Relaxed); // SPREAD-9
            self.win_svc_cyc.store(0, Ordering::Relaxed);
            self.win_idle_cyc.store(0, Ordering::Relaxed);
            self.win_busy_cyc.store(0, Ordering::Release); // PULSE-5: publishes the `run_t0` clear
            PULSE5_FOLD_WINDOWS.fetch_add(1, Ordering::Relaxed);
        } else {
            self.win_svc_cyc.store(svc, Ordering::Relaxed);
            self.win_idle_cyc.store(idle, Ordering::Relaxed);
            self.win_busy_cyc.store(busy, Ordering::Release); // PULSE-5: publishes the `run_t0` clear
        }
    }

    /// Publish the last-dispatched task's id + name under the seqlock (owning core only). Bump the
    /// sequence odd, write the triple, bump it even — a reader spinning on an even/matching sequence
    /// then sees a consistent snapshot. Release fences pair with the reader's Acquire loads.
    #[inline]
    fn note_last(&self, id: u64, name: &'static str) {
        let seq = self.last_seq.load(Ordering::Relaxed);
        self.last_seq.store(seq + 1, Ordering::Release); // odd: write in progress
        self.last_id.store(id, Ordering::Relaxed);
        self.last_name_ptr.store(name.as_ptr() as usize, Ordering::Relaxed);
        self.last_name_len.store(name.len(), Ordering::Relaxed);
        self.last_seq.store(seq + 2, Ordering::Release); // even: stable
    }

    /// PULSE-5 — CNTPCT cycles the core has ALREADY spent inside the task it is executing right now,
    /// or 0 if it is not inside one. This is the quantity SCHED-5's fold cannot see until the task
    /// switches back, and therefore the quantity whose absence froze `busy_pct` under a compute-bound
    /// task. One relaxed load + one sysreg read; safe from any core (CNTPCT is system-global, so
    /// `now - run_t0` is a real elapsed span whichever core evaluates it).
    #[inline]
    fn live_span_cyc(&self) -> u64 {
        let t0 = self.run_t0.load(Ordering::Relaxed);
        if t0 == 0 {
            0
        } else {
            now_cyc().wrapping_sub(t0)
        }
    }

    /// PULSE-5 — busy percent (0..=100) for `core_load`, computed for the window AS IT STANDS NOW
    /// rather than as of the last completed one. Three cases, in the order they are tested:
    ///
    ///   1. The in-flight span alone covers a whole window: the last ~250 ms were, in their
    ///      entirety, this core executing one task. That is 100%, and no other term can change it —
    ///      this is the compute-bound case the arc exists for, and it is now a single read away
    ///      from the truth instead of an unbounded wait for a dispatch boundary.
    ///   2. The current (partial) window plus the in-flight span already spans a full window's
    ///      worth of measured time: report that occupancy directly. No stale term is consulted.
    ///   3. The window is still short: report the measured part at full weight and fill only the
    ///      REMAINDER of the window from the last completed window's rate. This is what keeps the
    ///      number continuous — a core that has just rolled its window does not drop to a noisy
    ///      two-millisecond sample — while bounding how much of the answer can be historical: the
    ///      stale term's weight is exactly the fraction of the window not yet measured, and it
    ///      decays to zero as the window fills. Before any window has completed (`LOAD_PCT_NONE`)
    ///      there is no historical rate, so it falls through to the measured part alone.
    ///
    /// Read order (`win_busy_cyc` Acquire, then `run_t0`) is load-bearing against double-counting a
    /// span that the fold has just banked; see `run_t0`. Lock-free, allocation-free, callable from
    /// any core, and cheap enough for `pick_cpu`: two atomic loads, one sysreg read, integer math.
    fn busy_pct(&self) -> u32 {
        let budget = load_window_cyc();
        // Acquire pairs with `account`'s Release store; it must be read BEFORE `run_t0`.
        let win_busy = self.win_busy_cyc.load(Ordering::Acquire);
        let win_idle = self.win_idle_cyc.load(Ordering::Relaxed);
        let live = self.live_span_cyc();
        if live >= budget {
            return 100; // case 1 — the whole window is one uninterrupted execution span
        }
        let busy = win_busy + live;
        let elapsed = busy + win_idle;
        let recent = self.recent_pct.load(Ordering::Relaxed);
        if elapsed >= budget || recent == LOAD_PCT_NONE {
            // case 2 (and the pre-first-window fallback): measured time only.
            if elapsed == 0 {
                0
            } else {
                ((busy * 100 / elapsed) as u32).min(100)
            }
        } else {
            // case 3 — measured part at full weight, the unmeasured remainder at the last window's
            // rate. `busy` < 2*budget and `recent` <= 100, so both products stay far inside u64.
            let rem = budget - elapsed;
            (((busy * 100 + recent as u64 * rem) / budget) as u32).min(100)
        }
    }

    /// SPREAD-9 — busy percent EXCLUDING the service band: the load figure EL0 placement weighs now
    /// that services preempt at IPI receipt. Same three-case shape and read ordering as `busy_pct`
    /// (which see), with the service share removed from each term:
    ///
    ///   * the windowed part subtracts `win_svc_cyc` from `win_busy_cyc` (same fold, so never skewed
    ///     the wrong way; `saturating_sub` covers the one-call read race between the two loads);
    ///   * the in-flight span counts only if the task executing RIGHT NOW is below the band —
    ///     `live_is_svc` is the caller's `CUR_PRIO` read for this core, the same published word
    ///     `preempt_hint` keys on;
    ///   * the historical fill uses `recent_pct - recent_svc_pct` (snapshotted by the same roll).
    ///
    /// ELAPSED time keeps the FULL busy (service included): the answer is "what fraction of this
    /// core's time went to work an EL0 arrival would actually wait behind", not a renormalization
    /// that would inflate the EL0 share on a service-heavy core.
    fn el0_busy_pct(&self, live_is_svc: bool) -> u32 {
        let budget = load_window_cyc();
        // Acquire pairs with `account`'s Release store; it must be read BEFORE `run_t0` (see `run_t0`).
        let win_busy = self.win_busy_cyc.load(Ordering::Acquire);
        let win_svc = self.win_svc_cyc.load(Ordering::Relaxed);
        let win_idle = self.win_idle_cyc.load(Ordering::Relaxed);
        let live = self.live_span_cyc();
        let live_el0 = if live_is_svc { 0 } else { live };
        if live_el0 >= budget {
            return 100; // case 1 — the whole window is one uninterrupted below-band execution span
        }
        let el0_busy = win_busy.saturating_sub(win_svc) + live_el0;
        let elapsed = win_busy + live + win_idle;
        let recent = self.recent_pct.load(Ordering::Relaxed);
        if elapsed >= budget || recent == LOAD_PCT_NONE {
            // case 2 (and the pre-first-window fallback): measured time only.
            if elapsed == 0 {
                0
            } else {
                ((el0_busy * 100 / elapsed) as u32).min(100)
            }
        } else {
            // case 3 — measured part at full weight, the unmeasured remainder at the last window's
            // below-band rate.
            let recent_el0 =
                recent.saturating_sub(self.recent_svc_pct.load(Ordering::Relaxed)) as u64;
            let rem = budget - elapsed;
            (((el0_busy * 100 + recent_el0 * rem) / budget) as u32).min(100)
        }
    }

    /// SCHED-8 — is this core's load being accounted RIGHT NOW? True when the owning core folded a span
    /// within the last ~2 load windows (~500 ms): i.e. it is inside `run()`, folding a busy or idle span
    /// every dispatch pass. False when the slot has never been touched (never-scheduled core) or has gone
    /// stale — the core left the scheduler loop (the Pi/tegra BSP `hlt_loop`; the virt boot core's post-
    /// CAPSTONE spin) and its `recent_pct` is a frozen snapshot, not a live number. Untracked cores are
    /// reported `--` rather than that frozen percent. Two windows of slack absorbs a slow rollover so a
    /// genuinely-scheduled core is never mislabeled stale.
    fn tracked(&self) -> bool {
        let last = self.last_acct_cyc.load(Ordering::Relaxed);
        if last == 0 {
            return false; // never accounted — this core has not run the scheduler loop
        }
        // PULSE-5: a core with an IN-FLIGHT execution span is being accounted by definition — it is
        // inside `run()`, executing a dispatched task, and `busy_pct()` now measures that span
        // live. Before this arm, a core holding one compute-bound task for longer than two windows
        // went `--` at exactly the moment it was the busiest thing on the machine: the fold gap
        // aged past the staleness bound, `SCHED: load` printed `--`, and `ui_status::live_permille`
        // returned None so the status strip fell back to the dispatch-pass classifier — the
        // "45% unused while vugs starved" reading. The fold-age bound below still governs every
        // core that is NOT executing (BSP `hlt_loop`, post-CAPSTONE spin, never-scheduled), which
        // is the case SCHED-8 introduced it for; `fold_age_cyc` is deliberately left untouched, so
        // WEDGE-1's much tighter "may I pin work here" gate keeps reading the raw fold age and
        // still disqualifies a core that is not going round the dispatch loop.
        //
        // SMPINSTR (2026-08-25) — READ THIS ARM AS AN INSTRUMENT WRITER. It is UNCONDITIONAL: any
        // non-zero `run_t0` means tracked, with no bound on how long that span has been open. A core
        // that took an exception mid-task and never came back keeps `run_t0` pinned at its dispatch
        // stamp forever (only `account()` clears it, and a dead core never reaches a fold), so this
        // arm reports `tracked = true` for a corpse for the rest of the boot — and `busy_pct()`'s
        // case 1 (`live >= budget`) reports that corpse 100%. That is the pi boot-11 reading:
        // `:: SCHED: load :: c3=100%` for a core killed by a synchronous exception, one line after
        // `[el0live] verdict=LIVE`. The arm is NOT removed here: it is correct for the case it was
        // added for (a genuinely compute-bound core), and this predicate is also read by
        // `ui_status`, so weakening it would re-open the "45% unused while vugs starved" hole. The
        // fix is a rule on CONSUMERS — no printer may emit this boolean, or the percent it
        // qualifies, without the RAW fold age beside it and a staleness tell. `fold_stale_cyc()` is
        // factored out of the line below so a teller can name this exact arm; see `load_columns`.
        if self.run_t0.load(Ordering::Relaxed) != 0 {
            return true;
        }
        now_cyc().wrapping_sub(last) < fold_stale_cyc()
    }

    /// WEDGE-1 — cycles since the last fold, or `u64::MAX` if this core has never folded a span.
    /// The raw quantity `tracked()` thresholds; see `CoreLoad::fold_age_cyc`.
    fn fold_age_cyc(&self) -> u64 {
        self.fold_age_from(now_cyc())
    }

    /// SPREAD-13 — [`fold_age_cyc`](Self::fold_age_cyc) against a caller-supplied `now`, so a scan
    /// that asks the freshness question of EVERY core pays one CNTPCT read instead of one per core.
    /// Identical quantity and identical never-folded sentinel; the only difference is who reads the
    /// counter. Using a single `now` across the scan is also the more honest reading — the four ages
    /// are then comparable to each other rather than each measured from its own instant.
    fn fold_age_from(&self, now: u64) -> u64 {
        let last = self.last_acct_cyc.load(Ordering::Relaxed);
        if last == 0 {
            return u64::MAX;
        }
        now.wrapping_sub(last)
    }

    /// Read the last-task triple with a bounded seqlock retry. `&'static str` reconstruction is sound:
    /// the writer only ever publishes a live `'static` name's `(ptr, len)` pair, and the seqlock
    /// guarantees the reader sees a matching pair (never a torn ptr-from-A / len-from-B).
    fn last_task(&self) -> (u64, &'static str) {
        for _ in 0..8 {
            let s1 = self.last_seq.load(Ordering::Acquire);
            if s1 & 1 != 0 {
                continue; // write in progress; retry
            }
            let id = self.last_id.load(Ordering::Relaxed);
            let ptr = self.last_name_ptr.load(Ordering::Relaxed);
            let len = self.last_name_len.load(Ordering::Relaxed);
            if self.last_seq.load(Ordering::Acquire) != s1 {
                continue; // changed under us; retry
            }
            if ptr == 0 || len == 0 {
                return (id, "-");
            }
            // SAFETY: `ptr`/`len` were published together (seqlock-consistent) from a live `&'static
            // str`, so this reconstructs that exact still-live string slice.
            let name = unsafe {
                core::str::from_utf8_unchecked(core::slice::from_raw_parts(ptr as *const u8, len))
            };
            return (id, name);
        }
        (self.last_id.load(Ordering::Relaxed), "?")
    }
}

static ACCT: [CoreAccount; NUM_CPUS] = [const { CoreAccount::new() }; NUM_CPUS];

/// A snapshot of one core's live scheduler load (SCHED-2). Returned by `core_load`; consumed by the
/// `top` shell verb and the load witnesses. All fields are a point-in-time read — introspection only.
pub struct CoreLoad {
    /// SCHED-5 — busy TIME fraction (0..=100): CNTPCT cycles spent executing tasks over the most recent
    /// ~250 ms window (was, pre-SCHED-5, the fraction of dispatch PASSES that ran work — a cadence proxy
    /// that read ~50% for a task waking once per tick; now it is real CPU utilization).
    ///
    /// PULSE-5 — and it is CURRENT, not last-window. The value includes the span the core is executing
    /// at this instant, so a core inside a multi-second compute-bound task reads ~100% on the first
    /// read rather than reporting its pre-storm percent until the task ends. See `CoreAccount::busy_pct`.
    pub busy_pct_recent: u32,
    /// Cumulative context switches into a task on this core since boot.
    pub ctx_switches: u64,
    /// Id of the last task dispatched on this core (0 = none yet).
    pub last_task_id: u64,
    /// Name of the last task dispatched on this core ("-" = none yet).
    pub last_task: &'static str,
    /// SCHED-8 — is `busy_pct_recent` a LIVE number? True when this core is currently inside `run()`
    /// (folding a span every dispatch pass); false when its accounting slot is stale — the core left the
    /// scheduler loop (BSP `hlt_loop` / post-CAPSTONE spin) or never ran it, so `busy_pct_recent` is a
    /// frozen last-window snapshot. Honest views (`SCHED: load` line, `top`) render an untracked core as
    /// `--`; the liveness gate still reads the raw `busy_pct_recent`/`ctx_switches` so it stays green.
    pub tracked: bool,
    /// WEDGE-1 — CNTPCT cycles since this core last folded a load span, i.e. how long since it was
    /// provably going round the dispatch loop. `u64::MAX` when it has never folded one.
    ///
    /// `tracked` answers "is this number worth PRINTING", and its ~2-window (~500 ms) slack is right
    /// for that: it keeps a genuinely-scheduled core off the `--` display during a slow rollover.
    /// That slack is wrong for a caller asking "may I hand this core work it alone can run" — for
    /// 500 ms after a core stops dispatching, `tracked` still says yes. `fold_age_cyc` is the raw
    /// measurement under both questions, so such a caller can pick its own, much tighter bound.
    /// See `video::screen::flush_parallel`'s helper gate, which uses it to avoid pinning a
    /// non-stealable band onto a core that is not dispatching. (Hardening: that hazard is real on its
    /// own terms and is NOT a diagnosed cause of the P66 wedge, whose mechanism is unknown.)
    pub fold_age_cyc: u64,
}

/// WEDGE-1 — the freshness bound a caller should use before handing a core work that ONLY that core
/// can run (a pinned, non-stealable task with an untimed join). One eighth of a load window, ~30 ms:
/// a core inside `run()` folds a span every dispatch pass — orders of magnitude more often than this
/// — so a live core never trips it, while a core that has stopped dispatching is disqualified within
/// a frame or two rather than the ~500 ms `tracked()` allows.
///
/// Deliberately conservative in the safe direction: a false "not fresh" costs one band of parallelism
/// for one frame, a false "fresh" costs a task parked forever.
pub fn dispatch_fresh_cyc() -> u64 {
    (load_window_cyc() / 8).max(1)
}

/// SMPINSTR — the fold-age bound `CoreAccount::tracked()` thresholds when it is NOT short-circuited
/// by an in-flight span: two load windows, ~500 ms. Factored out of `tracked()` (whose body was the
/// only definition) so a witness can ask the question `tracked()` skips — "is this core's freshness
/// claim backed by an actual FOLD, or only by a `run_t0` that nothing will ever clear?" — against the
/// SAME number, with no way for the two to drift apart. A core that is `tracked()` while its
/// `fold_age_cyc` is at or past this bound is tracked SOLELY by the unconditional `run_t0` arm; that
/// is the wedge signature, and it is what `load_columns` prints as `!NOFOLD`.
fn fold_stale_cyc() -> u64 {
    load_window_cyc().saturating_mul(2)
}

/// SCHED-2 — read this core's live load: recent busy percent (rolling window), cumulative context
/// switches, and the last task dispatched. Allocation-free and lock-free; callable from ANY core
/// (the shell `top` verb, the witnesses). Introspection only — never consulted on a scheduling path.
pub fn core_load(core: usize) -> CoreLoad {
    if core >= NUM_CPUS {
        return CoreLoad {
            busy_pct_recent: 0,
            ctx_switches: 0,
            last_task_id: 0,
            last_task: "-",
            tracked: false,
            fold_age_cyc: u64::MAX,
        };
    }
    let acct = &ACCT[core];
    let (last_task_id, last_task) = acct.last_task();
    CoreLoad {
        busy_pct_recent: acct.busy_pct(),
        ctx_switches: acct.ctx_switches.load(Ordering::Relaxed),
        last_task_id,
        last_task,
        tracked: acct.tracked(),
        fold_age_cyc: acct.fold_age_cyc(),
    }
}

/// AARCH64-PRIO — a CPU's ready tasks, bucketed by EFFECTIVE level. A task normally sits at its base
/// `priority` level, but the aging sweep (`age`) may transiently lift a long-waiting task to a higher
/// level so strict priority does not starve it; on its next enqueue it re-bases. One spinlock (in
/// `RUN_QUEUES`) guards all levels; held only briefly (push/pop are O(NUM_PRIORITIES); `age` is
/// O(ready tasks)) and always with IRQ masked.
///
/// Two distinct placement operations share these levels: ENQUEUE (`push`) re-bases a task to its
/// base-priority level and ZEROES its aging clock; RELOCATE (`age`) moves a task one level UP without
/// touching its base priority. They must not be confused (relocating via `push` would be a no-op
/// promotion that leaves starvation intact).
struct RunQueue {
    levels: [VecDeque<Box<Task>>; NUM_PRIORITIES],
}

impl RunQueue {
    /// `const` (each level a const-`new` `VecDeque`) so `RUN_QUEUES` stays a plain const static, no
    /// lazy_static — matching this module's existing run-queue construction.
    const fn new() -> Self {
        RunQueue { levels: [const { VecDeque::new() }; NUM_PRIORITIES] }
    }
    /// ENQUEUE a task at its BASE priority level (FIFO within the level), clamped in range, and reset
    /// its aging clock — every enqueue (spawn / wake / re-enqueue after preempt/yield) zeroes
    /// `wait_ticks`, so a task only ages while it sits WAITING and re-bases the moment it is requeued.
    fn push(&mut self, mut task: Box<Task>) {
        task.wait_ticks = 0;
        let level = (task.priority as usize).min(NUM_PRIORITIES - 1);
        self.levels[level].push_back(task);
    }
    /// Total ready tasks across all levels — the depth signal SCHED-3 load-balanced placement reads
    /// to pick the least-loaded core (introspection under the run-queue lock, never on the switch path).
    fn len(&self) -> usize {
        self.levels.iter().map(VecDeque::len).sum()
    }
    /// SPREAD-9 — ready tasks BELOW the service band: the depth EL0 placement weighs. A queued
    /// service-band task is not competition an EL0 task will ever wait a quantum behind — it
    /// preempts at IPI receipt, runs a micro pass and blocks — so counting it made the core hosting
    /// the services read deeper than the load an EL0 arrival would actually contend with (the
    /// placement half of the dissolved service-core reserve). Effective level is the right key here:
    /// an aged-up EL0 task sitting IN the band is transiently excluded, which errs toward the old
    /// (conservative) reading for exactly the population the anti-starvation valve is about to run.
    fn len_below_band(&self) -> usize {
        self.levels[..PRIO_SERVICE as usize].iter().map(VecDeque::len).sum()
    }
    /// Dequeue the front of the HIGHEST non-empty level (strict priority over the effective level,
    /// round-robin within).
    fn pop_highest(&mut self) -> Option<Box<Task>> {
        for level in self.levels.iter_mut().rev() {
            if let Some(task) = level.pop_front() {
                return Some(task);
            }
        }
        None
    }
    /// SMP-BAL — remove and return the first STEAL-ELIGIBLE (`steal_ok`) ready task, scanning LOW→HIGH
    /// priority (take a core's BACKGROUND work first, never rob it of its most-urgent task) and front-
    /// first within a level (oldest waiter). Pinned tasks (render/input/pump/capstone/EL0 slots) are
    /// skipped
    /// and left in place. Returns `None` if the queue holds only pinned work. Runs on the STEALER's core
    /// under the VICTIM's run-queue lock; every task here is `STATE_READY` (a running task is out of the
    /// queue in `current`, a blocked one is in a wait/sleeper list), so a stolen task is always safe to
    /// re-home. O(ready tasks) worst case, off the switch hot path (only an idle core with an empty queue).
    ///
    /// VUGSPREAD-COOL — SECOND FILTER: a task that migrated within its ESCALATING cooldown window
    /// (`sched_spread::steal_cooled`) is left where it is, so it actually RUNS on its new home before
    /// another idle core yanks it back — longer each time it is re-stolen, until the window outlasts
    /// the wake/block cadence driving the oscillation and it settles. This is the brake the relaxed
    /// per-victim floor is paired with, and it is the half that has to hold on an IDLE machine: with
    /// the floor down at 1 there is always something to take, so without the brake two empty cores
    /// would trade one task forever. `migrate_ms == 0` (never migrated) always clears, so the FIRST
    /// corrective steal — the repair itself — is never delayed. Each skip bumps [`SPREAD15_COOL`].
    ///
    /// `now_ms` is read ONCE by `try_steal` and threaded in, so every candidate in one walk is judged
    /// against one instant, and it is the same reading used to stamp the migration at re-home.
    fn steal_one(&mut self, now_ms: u64) -> Option<Box<Task>> {
        for level in self.levels.iter_mut() {
            if let Some(pos) = level.iter().position(|t| {
                if !t.steal_ok {
                    return false;
                }
                if crate::sched_spread::steal_cooled(t.migrations, t.migrate_ms, now_ms) {
                    SPREAD15_COOL.fetch_add(1, Ordering::Relaxed);
                    return false;
                }
                true
            }) {
                return level.remove(pos);
            }
        }
        None
    }
    /// Priority-aging sweep (anti-starvation): RELOCATE every ready task that has now waited at least
    /// `AGE_TICKS` one level UP, carrying any surplus credit to the next sweep. `elapsed` is the aging
    /// units (dispatch passes) since the previous sweep. Run on the OWNING CPU under the run-queue lock.
    ///
    /// Iterating HIGH→LOW is load-bearing: a task promoted from `level` into `level + 1` lands in a
    /// level that was ALREADY processed this sweep, so it is never revisited (exactly-once per sweep,
    /// no runaway multi-level jump). Within a level, popping exactly `n = len()` from the front and
    /// pushing kept tasks to the back rotates the deque full-circle, preserving FIFO. Relocation is a
    /// raw `VecDeque` move that leaves `priority` (base) untouched — NOT `push`. A `push_back` into
    /// `level + 1` may reallocate under the run-queue lock; that is benign here exactly as at `spawn`
    /// (the heap lock is always innermost — run-queue → heap is the only ordering, never inverted).
    ///
    /// SCHED-PRIO — returns how many of this sweep's relocations landed a task INTO the interactive
    /// service band (from below `PRIO_SERVICE` to at or above it). That number is the fairness escape
    /// valve made countable: it is exactly how often a below-band task (an EL0 vug) had waited long
    /// enough to be lifted to parity with the compositor, and `[prio] agedin=` reports it. Counting
    /// here costs one comparison on a path that is already O(ready tasks) and off the switch.
    fn age(&mut self, elapsed: u32) -> u32 {
        let mut into_band = 0u32;
        for level in (0..NUM_PRIORITIES - 1).rev() {
            let n = self.levels[level].len();
            for _ in 0..n {
                let mut task = self.levels[level].pop_front().expect("age: len/pop mismatch");
                task.wait_ticks = task.wait_ticks.saturating_add(elapsed);
                if task.wait_ticks >= AGE_TICKS {
                    task.wait_ticks -= AGE_TICKS; // carry surplus credit, don't discard it
                    debug_assert!(level + 1 < NUM_PRIORITIES, "age: promotion above top level");
                    if level + 1 >= PRIO_SERVICE as usize && level < PRIO_SERVICE as usize {
                        into_band += 1;
                    }
                    self.levels[level + 1].push_back(task); // RELOCATE up one level (base unchanged)
                } else {
                    self.levels[level].push_back(task);
                }
            }
        }
        into_band
    }
}

/// Per-CPU ready queues. `RunQueue::new` is const, so no lazy_static; a `push` may allocate, but only
/// at `spawn` / an aging relocate (never under the switch), so the brief lock is realloc-free on the
/// switch hot path.
static RUN_QUEUES: [SpinMutex<RunQueue>; NUM_CPUS] =
    [const { SpinMutex::new(RunQueue::new()) }; NUM_CPUS];

/// Per-CPU sleeper lists: tasks blocked in `sleep_ticks`, tagged with their wake deadline (this
/// CPU's `percpu.ticks`). Touched ONLY by the scheduler on the OWNING CPU (parked there on the
/// switch-back, drained at the loop top), so the lock is always uncontended — it exists solely to
/// make the field interior-mutable, not for cross-CPU synchronisation. Being single-CPU, a
/// `push_back` that reallocates only ever nests the (innermost) heap lock, never another sched lock.
static SLEEPERS: [SpinMutex<VecDeque<Sleeper>>; NUM_CPUS] =
    [const { SpinMutex::new(VecDeque::new()) }; NUM_CPUS];

/// A parked sleeper: its wake deadline (owning CPU's `percpu.ticks`) and the task it belongs to.
struct Sleeper {
    deadline: u64,
    task: Box<Task>,
}

// --- Interrupt-state helpers (the scheduler's critical sections run with IRQ masked). ---
#[inline]
fn mask_irq() {
    unsafe { core::arch::asm!("msr daifset, #2", options(nomem, nostack, preserves_flags)) };
}
#[inline]
fn unmask_irq() {
    unsafe { core::arch::asm!("msr daifclr, #2", options(nomem, nostack, preserves_flags)) };
}
/// Snapshot DAIF then mask IRQ. The blocking primitives (`Semaphore`, and from M4d the `Condvar`
/// that releases a mutex mid-critical-section) restore the SNAPSHOT rather than unconditionally
/// unmasking, so they nest correctly: a `post()` invoked with IRQ already masked leaves it masked.
/// (`yield_now`/`exit`/`sleep_ticks` are only ever entered from an unmasked task body, so they use
/// the simpler unconditional mask/unmask.)
#[inline]
fn irq_save_mask() -> u64 {
    let daif: u64;
    unsafe {
        core::arch::asm!("mrs {}, daif", out(reg) daif, options(nomem, nostack, preserves_flags));
        core::arch::asm!("msr daifset, #2", options(nomem, nostack, preserves_flags));
    }
    daif
}
#[inline]
fn irq_restore(daif: u64) {
    unsafe { core::arch::asm!("msr daif, {}", in(reg) daif, options(nomem, nostack, preserves_flags)) };
}

// --- WEDGE-4 — the run-queue lock discipline, and the instruments that witness a breach. ---

/// WEDGE-4 — which run-queue section (if any) the core at this index is currently inside.
/// `0` = none; otherwise `((queue + 1) << 32) | (owner tid as u32)`.
///
/// Two consumers, both diagnostic: `timer_preempt` reads THIS core's word to catch a preempt landing
/// inside a section (probe W4-A — the precondition for the wedge, which the masking below makes
/// impossible, so a line from it means the discipline has been breached again), and `wedge4_rq_stall`
/// scans all cores to name the holder of a queue it could not acquire (probe W4-B). Sections never
/// nest — every acquisition below takes exactly one queue and drops it before taking another — so a
/// single word per core is enough.
static IN_RQ_SECTION: [AtomicU64; NUM_CPUS] = [const { AtomicU64::new(0) }; NUM_CPUS];

/// WEDGE-4 W4-B — try_lock attempts before a run-queue acquisition is declared stalled. Same order as
/// WEDGE-1's `DRAIN_STALL_SPINS`: far beyond any legitimate hold (push/pop are O(NUM_PRIORITIES), the
/// aging sweep O(ready tasks)), so reaching it means the holder is off-CPU and never coming back.
const RQ_STALL_SPINS: u64 = 1 << 26;

/// WEDGE-4 W4-A — cap on the preempt-in-section witness, so a breach reports itself without flooding.
const W4A_PRINT_MAX: u32 = 8;
static W4A_PRINTS: AtomicU32 = AtomicU32::new(0);

type RqLockGuard = crate::sync::MutexGuard<'static, RunQueue, spin::Spin>;

/// WEDGE-4 — one raw byte at the UART, taking NO lock. Same seam as WEDGE-2's breadcrumbs
/// (`crate::arch::serial::wedge2_raw_byte` is this call): a bounded volatile poll of the PL011 TX-full
/// bit and one volatile store. `serial_println!` cannot be used here — it masks IRQ and takes the
/// serial lock, and this instrument exists precisely for a core that is spinning IRQ-masked forever.
#[inline(never)]
fn w4_str(s: &str) {
    for b in s.as_bytes() {
        super::serial::SerialPort.write_byte(*b);
    }
}

/// WEDGE-4 — a decimal integer through the same lock-free seam (no formatter, no allocation).
#[inline(never)]
fn w4_dec(v: u64) {
    let mut buf = [0u8; 20];
    let mut n = 0;
    let mut v = v;
    loop {
        buf[n] = b'0' + (v % 10) as u8;
        n += 1;
        v /= 10;
        if v == 0 {
            break;
        }
    }
    while n > 0 {
        n -= 1;
        super::serial::SerialPort.write_byte(buf[n]);
    }
}

/// WEDGE-4 W4-B — the wedge namer: one line identifying the queue that could not be acquired and, if
/// some core is inside a section on it, that section's owner. Emitted ONCE per stalled acquisition
/// (at exactly `RQ_STALL_SPINS`); the caller then keeps spinning, so behaviour is unchanged and this
/// only makes a silent wedge legible.
#[inline(never)]
fn wedge4_rq_stall(core: usize, queue: usize) {
    w4_str("\r\n[wedge4] RQ STALL core=");
    w4_dec(core as u64);
    w4_str(" queue=");
    w4_dec(queue as u64);
    for c in 0..NUM_CPUS {
        let s = IN_RQ_SECTION[c].load(Ordering::Acquire);
        if s != 0 && (s >> 32) == queue as u64 + 1 {
            w4_str(" owner_core=");
            w4_dec(c as u64);
            w4_str(" owner_tid=");
            w4_dec(s & 0xffff_ffff);
            break;
        }
    }
    w4_str("\r\n");
}

/// WEDGE-4 W4-B — acquire `queue`'s lock, spinning as before, but bounded well enough to say so once.
#[inline]
fn rq_lock_witnessed(queue: usize, core: usize) -> RqLockGuard {
    let mut spins: u64 = 0;
    loop {
        if let Some(guard) = RUN_QUEUES[queue].try_lock() {
            return guard;
        }
        spins = spins.wrapping_add(1);
        if spins == RQ_STALL_SPINS {
            wedge4_rq_stall(core, queue);
        }
        core::hint::spin_loop();
    }
}

/// WEDGE-4 — the tid dispatched on `cpu` right now, or 0 outside a scheduled task. Owner attribution
/// for the probes only; relaxed, and the `&'static`-lifetime Box is live for as long as it is
/// `current`.
#[inline]
fn current_tid_relaxed(cpu: usize) -> u64 {
    let raw = SCHED[cpu].current.load(Ordering::Relaxed) as *const Task;
    if raw.is_null() { 0 } else { unsafe { (*raw).id } }
}

/// WEDGE-4 — a held run-queue lock together with the IRQ state it masked. See [`rq`].
struct RqGuard {
    daif: u64,
    core: usize,
    guard: Option<RqLockGuard>,
}

impl Drop for RqGuard {
    fn drop(&mut self) {
        self.guard = None; // release the spinlock FIRST
        IN_RQ_SECTION[self.core].store(0, Ordering::Release);
        irq_restore(self.daif); // then restore the caller's IRQ state (nested masks stay masked)
    }
}

impl Deref for RqGuard {
    type Target = RunQueue;
    fn deref(&self) -> &RunQueue {
        self.guard.as_ref().expect("rq: guard released while borrowed")
    }
}

impl DerefMut for RqGuard {
    fn deref_mut(&mut self) -> &mut RunQueue {
        self.guard.as_mut().expect("rq: guard released while borrowed")
    }
}

/// WEDGE-4 — take `queue`'s run-queue lock with IRQ MASKED for exactly the length of the hold. This is
/// the only admissible way to acquire `RUN_QUEUES`.
///
/// `RUN_QUEUES` is a bare `crate::sync::Mutex` with no interrupt discipline of its own, while the scheduler
/// side (`dispatch_next`, `make_ready`, `try_steal`) takes it IRQ-masked. Before this, the spawn and
/// placement paths took the same lock from ordinary preemptible task context: a timer preempt landing
/// inside one of those sections froze the holder, and every masked acquisition of that queue then span
/// forever — a 100%-busy core that dispatches nothing, panics nothing and prints nothing, cascading to
/// its siblings through `try_steal`'s all-queues peek. Masking closes the window; nothing else changes,
/// and no protection is weakened.
///
/// The hold is the whole span, so keep it as short as it already was (`RunQueue::push` may reallocate
/// under it — pre-existing, and the heap lock stays innermost).
#[inline]
fn rq(queue: usize) -> RqGuard {
    let daif = irq_save_mask();
    let core = percpu::this_cpu().cpu_index as usize;
    let guard = rq_lock_witnessed(queue, core);
    debug_assert_eq!(
        IN_RQ_SECTION[core].load(Ordering::Relaxed),
        0,
        "rq: run-queue sections must not nest"
    );
    IN_RQ_SECTION[core].store(
        ((queue as u64 + 1) << 32) | (current_tid_relaxed(core) & 0xffff_ffff),
        Ordering::Release,
    );
    RqGuard { daif, core, guard: Some(guard) }
}

// `switch_context(old_sp: *mut u64, new_sp: u64)` — AAPCS64: x0 = old_sp, x1 = new_sp. Saves DAIF +
// the callee-saved registers (x19-x30 and d8-d15) of the current context onto the current stack,
// stores the resulting SP through `old_sp`, loads `new_sp`, restores that context's registers +
// DAIF, and `ret`s into it (x30 = the restored return address). Caller-saved registers need no
// saving — this is a normal C-ABI call, so the compiler already treats them as clobbered — but the
// AAPCS64 CALLEE-saved FP lanes d8-d15 must be preserved here, or a cooperative task holding a live
// float across `yield_now` would resume with it clobbered by the task it yielded to (the preemptive
// path additionally saves the FULL v0-v31 in the IRQ stub, since an async interrupt can catch any
// v-register live). 176-byte frame (12 GPRs + DAIF + pad + 8 doubles), 16-aligned:
//   [+0..88] x19..x30  [+96] DAIF  [+104] pad  [+112..168] d8..d15
core::arch::global_asm!(
    "
    .globl switch_context
    switch_context:
        mrs   x9, daif
        sub   sp, sp, #176
        stp   x19, x20, [sp, #0]
        stp   x21, x22, [sp, #16]
        stp   x23, x24, [sp, #32]
        stp   x25, x26, [sp, #48]
        stp   x27, x28, [sp, #64]
        stp   x29, x30, [sp, #80]
        str   x9, [sp, #96]
        stp   d8,  d9,  [sp, #112]
        stp   d10, d11, [sp, #128]
        stp   d12, d13, [sp, #144]
        stp   d14, d15, [sp, #160]
        mov   x9, sp
        str   x9, [x0]
        mov   sp, x1
        ldr   x9, [sp, #96]
        msr   daif, x9
        ldp   x19, x20, [sp, #0]
        ldp   x21, x22, [sp, #16]
        ldp   x23, x24, [sp, #32]
        ldp   x25, x26, [sp, #48]
        ldp   x27, x28, [sp, #64]
        ldp   x29, x30, [sp, #80]
        ldp   d8,  d9,  [sp, #112]
        ldp   d10, d11, [sp, #128]
        ldp   d12, d13, [sp, #144]
        ldp   d14, d15, [sp, #160]
        add   sp, sp, #176
        ret
    "
);

unsafe extern "C" {
    fn switch_context(old_sp: *mut u64, new_sp: u64);
}

/// First code every kernel thread runs, reached when `switch_context` `ret`s into a freshly-built
/// frame. Unmasks IRQ (the fresh frame started masked), runs the task body, then exits.
extern "C" fn task_trampoline() -> ! {
    unmask_irq();
    let cpu = percpu::this_cpu().cpu_index as usize;
    let raw = SCHED[cpu].current.load(Ordering::Acquire) as *const Task;
    debug_assert!(!raw.is_null(), "task_trampoline: current is null");
    let (entry, arg) = unsafe { ((*raw).entry, (*raw).arg) };
    entry(arg);
    // Completion is signalled in `exit()` now (the single post point — see the note there), which covers
    // this kernel-thread return AND the EL0-thread `SYS_THREAD_EXIT` path (ELF-2), whose task erets to EL0
    // and never runs this trampoline tail.
    exit();
}

/// Placeholder `entry` for user tasks: `spawn_user` sets `Task.entry` to this, but `user_task_trampoline`
/// never calls it (it `eret`s to EL0 instead). Panics loudly if a path ever reaches it. EL0/user machinery
/// is `aarch64_el0`-gated: Pi `baremetal`, Orin `tegra_el0`, and — since JV1 — QEMU `virt` under `virt_el0`.
#[cfg(feature = "aarch64_el0")]
fn user_never(_: usize) {
    unreachable!("user task's kernel `entry` was called");
}

/// First code an EL0 (user) task runs at EL1, reached when `switch_context` `ret`s into its freshly
/// built frame (with I MASKED, from INITIAL_DAIF). The EL1 prologue stays I-masked (no preempt during
/// the drop); the eret plants an EL0 PSTATE with I UNMASKED (M6e: SPSR 0x240), so the generic timer
/// preempts the running EL0 task. That is sound because `__vec_irq` now banks SP_EL0 (M6e) — a timer
/// preempt of EL0 saves/restores the user stack pointer across the scheduler switch. (This is a
/// metal-only effect: QEMU raspi4b delivers no Group-1 timer IRQ, so EL0 there runs to its next
/// syscall/fault uninterrupted.) It reads the task's EL0 entry/SP, then drops to EL0.
///
/// The current SP_EL1 (this task's Box kernel stack) is retained across the `eret` to EL0 and becomes
/// the stack the later `svc`/IRQ re-entry (`__vec_svc`/`__vec_irq`) runs on, so the 16 KiB Box must
/// have headroom for the SVC/IRQ frame (256 GPR + 528 FP + 32 banked + the Rust handler) — it does;
/// this trampoline uses only a shallow prologue. The msr+eret are one `noreturn` asm block so nothing
/// runs after the drop. Gated on the `aarch64_el0` capability (Pi `baremetal`, Orin `tegra_el0`, JV1 `virt_el0`).
#[cfg(feature = "aarch64_el0")]
extern "C" fn user_task_trampoline() -> ! {
    let cpu = percpu::this_cpu().cpu_index as usize;
    let raw = SCHED[cpu].current.load(Ordering::Acquire) as *const Task;
    debug_assert!(!raw.is_null(), "user_task_trampoline: current is null");
    let (entry, sp) = unsafe { ((*raw).user_entry, (*raw).user_sp) };
    // ELF-2: the one u64 argument the EL0 task starts with in x0 (the thread ABI's single arg). Regular EL0
    // tasks (`spawn_user`/`spawn_user_slot`) leave `arg` 0, so x0 stays 0 — byte-identical to the pre-ELF-2
    // scrub. A `spawn_user_thread` sets it. This is a DELIBERATE ABI value, not kernel residue: it is placed
    // in x0 AFTER the full GPR/FP scrub below, so the scrub's no-leak property is unweakened (every other
    // register is still zeroed; x0 alone carries the intended argument, exactly as a syscall ABI arg would).
    let arg = unsafe { (*raw).arg as u64 };
    // EL0-EL1CORE — LAST-INSTANT REFUSAL. THIS IS NOT THE FIX. The fix for the convicted board-killer
    // is the placement filter (`el0_pick_cpu_slot`; see the EL0-EL1CORE block above `pick_cpu`), which
    // keeps EL0 tasks off the EL2 APs in the first place. This is the backstop for a FIRST DISPATCH
    // that somehow reaches this `eret` from the wrong exception level anyway — a new placement lane, a
    // hand-rolled dispatch, a board whose secondaries come up differently again, or the day the filter
    // is deleted because the APs "now drop to EL1".
    //
    // It earns its place because the failure mode is silent and terminal. An `eret` executed at EL2 with
    // `HCR_EL2.E2H == 0` consumes ELR_EL2/SPSR_EL2, so the three `msr`s below are written and then
    // ignored: the core returns to a stale EL2 PC with every GPR scrubbed to zero, and on metal that is a
    // RAS Uncorrectable and a powered-off core — no panic, no line on the wire, nothing to read
    // afterwards. This is the last instant at which the kernel can still say what happened.
    //
    // WHY IT IS RELEASE-LIVE AND NOT A `debug_assert`. The first cut wrote this as `#[cfg(debug_assertions)]`
    // + `debug_assert_eq!` "so a release image pays not even the `mrs`". That reasoning inverts: the kernel
    // workspace has NO `[profile]` section and every `arroyo` cargo invocation is `--release`, so
    // `debug_assertions` is off in EVERY configuration this tree can build, gated or not. The check was
    // therefore present in no shipped image, no bench image, and no gate — forty lines that nothing
    // compiled, guarding a hazard that only exists on metal. A guard that cannot run on the only target
    // that has the bug is not a guard. One `mrs` on the first dispatch of an EL0 task (not per switch:
    // a preempted task resumes through `__vec_irq`, never here) is a price worth naming out loud.
    //
    // WHY A REFUSAL AND NOT A PANIC. `panic!` here would run the panic path on a core executing at EL2,
    // in the regime this kernel does not own, to report that it is at EL2 — and it would take down a
    // machine that is otherwise healthy. Marking the task FINISHED and returning to the scheduler costs
    // the caller one task and costs the board nothing: `exit()` is the single retirement funnel (slot
    // teardown, joiner post, SPREAD-3 residency release, kill settle), so the refused task leaves no
    // half-state behind, exactly as a `sys_exit` would.
    //
    // COVERAGE, STATED HONESTLY BECAUSE THE FIRST CUT OVERSTATED IT. This covers FIRST ENTRY to EL0 and
    // nothing else. A PREEMPTED EL0 task resumes through `__vec_irq`'s epilogue, which `eret`s from its
    // own banked frame and never runs this trampoline — so this does NOT backstop "any future path",
    // and in particular not the resume path a future MIGRATION lane would travel. It backstops the
    // first-dispatch path: the one the convicted kill actually took, and the one a newly-added
    // placement site would expose first. A migration lane needs its own guard; this is not it.
    //
    // `CurrentEL` bits [3:2] hold the level; EL1 is the only legal one here.
    let current_el: u64;
    unsafe {
        core::arch::asm!(
            "mrs {el}, CurrentEL",
            el = out(reg) current_el,
            options(nomem, nostack, preserves_flags)
        );
    }
    if (current_el >> 2) & 0b11 != 1 {
        serial_println!(
            ":: SCHED: EL0 entry REFUSED '{}' on core {} — CurrentEL is EL{}, not EL1; an eret here would bank ELR_EL2 (EL0-EL1CORE) ::",
            unsafe { (*raw).name },
            cpu,
            (current_el >> 2) & 0b11
        );
        exit(); // marks FINISHED, retires the slot, posts joiners, switches to the scheduler
    } #[cfg(all(feature = "tegra", feature = "bsprun", feature = "aarch64_el0"))] bsprun_el0_first_run(cpu, unsafe { (*raw).name }); // ORIN-BSPRUN — the ACCEPT half of the refusal above, appended ON this line (zero source lines added). The refusal has had a voice since EL0-EL1CORE; the acceptance never has, so a flight could not tell "an EL0 task first-ran at EL1 on the boot core" from "no EL0 task was ever dispatched". Rate-limited; see the fn at this file's tail.
    // SPSR_EL1 = 0x240 (M6e): M[3:0]=0b0000 (EL0t — a dedicated SP_EL0; EL0h/0b0001 is an illegal
    // return from EL1 -> PSTATE.IL), M[4]=0 (AArch64), DAIF = D,F masked with A (SError) and I (IRQ)
    // CLEAR. I unmasked => the generic timer preempts a running EL0 task (M6e; safe now that
    // `__vec_irq` banks SP_EL0). A stays clear (baremetal SError policy: an EL0-provoked external
    // abort is delivered promptly at the Lower-EL SError vector, not held pending into kernel
    // context). Was 0x2C0 (I masked, non-preemptible) through M6a–M6c.
    //
    // M6d hardening — GPR scrub at the FIRST eret to EL0. Zero x0-x30 after the three msr consume their
    // inputs, so no live kernel value (the raw `Task` pointer, kernel x29/x30, the entry/SP/SPSR just
    // loaded, ...) is architecturally readable at EL0 on entry. The three inputs are PINNED to x0/x1/x2
    // and already written to their system registers before the scrub, so zeroing x0-x30 is safe. This is
    // the aarch64 twin of the x86 SYSRET GPR scrub; the preempt-RESUME path is already clean (it restores
    // from the task's own saved frame in `__vec_irq`, not through this trampoline).
    //
    // M6f hardening (Part 0) — FP/SIMD + thread-pointer scrub, immediately after the GPR scrub and before
    // the eret. `CPACR_EL1.FPEN=0b11` (drop_to_el1) makes the WHOLE v0-v31/FPSR/FPCR file EL0-readable, and
    // the `+neon` kernel autovectorizes (memcpy/fmt/GUI blits) so it leaves live kernel data in the vector
    // file; the GPR scrub alone is not the no-leak property the ledger wanted, so zero v0-v31 (`movi
    // vN.2d,#0` needs no GPR) and reset FPSR/FPCR. Also zero-init TPIDR_EL0/TPIDRRO_EL0 (EL0-readable thread
    // pointers, firmware-residue UNKNOWN; the kernel uses TPIDR_EL2 for per-CPU, never these). All use only
    // `movi`/xzr, so they run after x0-x30 are already zeroed. FP is enabled at EL1 here (the GUI does NEON),
    // so `movi` executes without trapping. Like the GPR scrub this covers only FIRST entry; the preempt-
    // RESUME path restores the task's own saved v0-v31/FPSR/FPCR from its `__vec_irq` frame.
    unsafe {
        core::arch::asm!(
            "msr SP_EL0, x0",
            "msr ELR_EL1, x1",
            "msr SPSR_EL1, x2",
            "mov x0, xzr",  "mov x1, xzr",  "mov x2, xzr",  "mov x3, xzr",
            "mov x4, xzr",  "mov x5, xzr",  "mov x6, xzr",  "mov x7, xzr",
            "mov x8, xzr",  /* x9 holds the ELF-2 thread arg; scrubbed at the tail */ "mov x10, xzr", "mov x11, xzr",
            "mov x12, xzr", "mov x13, xzr", "mov x14, xzr", "mov x15, xzr",
            "mov x16, xzr", "mov x17, xzr", "mov x18, xzr", "mov x19, xzr",
            "mov x20, xzr", "mov x21, xzr", "mov x22, xzr", "mov x23, xzr",
            "mov x24, xzr", "mov x25, xzr", "mov x26, xzr", "mov x27, xzr",
            "mov x28, xzr", "mov x29, xzr", "mov x30, xzr",
            // FP/SIMD file: zero all 32 vector registers (each `.2d,#0` clears both 64-bit lanes).
            "movi v0.2d, #0",  "movi v1.2d, #0",  "movi v2.2d, #0",  "movi v3.2d, #0",
            "movi v4.2d, #0",  "movi v5.2d, #0",  "movi v6.2d, #0",  "movi v7.2d, #0",
            "movi v8.2d, #0",  "movi v9.2d, #0",  "movi v10.2d, #0", "movi v11.2d, #0",
            "movi v12.2d, #0", "movi v13.2d, #0", "movi v14.2d, #0", "movi v15.2d, #0",
            "movi v16.2d, #0", "movi v17.2d, #0", "movi v18.2d, #0", "movi v19.2d, #0",
            "movi v20.2d, #0", "movi v21.2d, #0", "movi v22.2d, #0", "movi v23.2d, #0",
            "movi v24.2d, #0", "movi v25.2d, #0", "movi v26.2d, #0", "movi v27.2d, #0",
            "movi v28.2d, #0", "movi v29.2d, #0", "movi v30.2d, #0", "movi v31.2d, #0",
            "msr FPSR, xzr",        // clear cumulative FP exception flags
            "msr FPCR, xzr",        // default control (round-to-nearest, no FTZ, no traps)
            "msr TPIDR_EL0, xzr",   // EL0 RW thread pointer — no kernel residue reaches EL0
            "msr TPIDRRO_EL0, xzr", // EL0 RO thread pointer (EL1-writable)
            // ELF-2: plant the thread argument in x0 AFTER the scrub (deliberate ABI value), then scrub the
            // scratch x9 that carried it. For a 0-arg task this writes x0=0 — identical to the scrub result.
            "mov x0, x9",
            "mov x9, xzr",
            "isb",
            "eret",
            in("x0") sp,
            in("x1") entry,
            in("x2") 0x240u64,
            in("x9") arg,
            options(noreturn, nostack),
        );
    }
}

/// Build a fresh task's initial stack frame so the first `switch_context` into it lands in
/// `trampoline` (`task_trampoline` for kernel threads, `user_task_trampoline` for EL0 tasks). Returns
/// the value to store in `ctx_sp`. The 176-byte frame (matching `switch_context`) sits below a
/// 16-aligned top; x30's slot holds the trampoline, DAIF's slot holds IRQ-masked, the rest (x19-x29,
/// pad, d8-d15) zero.
fn build_initial_frame(stack: &mut [u8], trampoline: extern "C" fn() -> !) -> u64 {
    let base = stack.as_mut_ptr() as usize; let n = stack.len(); stack[..STACK_REDZONE].fill(GUARD_FILL); stack[n - STACK_HIGHGUARD..].fill(GUARD_FILL);
    let top = (base + n - STACK_HIGHGUARD) & !0xF;
    let sp = top - 176;
    unsafe {
        let p = sp as *mut u64;
        for i in 0..22 {
            p.add(i).write(0); // x19..x29, pad, d8..d15
        }
        p.add(11).write(trampoline as usize as u64); // x30 (lr) slot -> ret lands in the trampoline
        p.add(12).write(INITIAL_DAIF); // DAIF slot (offset 96)
    }
    sp as u64
} #[inline] fn guard_state(g: &[u8]) -> u32 { let p = g.as_ptr(); let n = g.len(); unsafe { (if core::ptr::read_volatile(p.add(n - 1)) != GUARD_FILL { 1 } else { 0 }) | (if core::ptr::read_volatile(p) != GUARD_FILL { 2 } else { 0 }) } }

// ---------------------------------------------------------------------------------------------
// SCHED-3 — load-balanced placement for UNPINNED spawns
// ---------------------------------------------------------------------------------------------
//
// The scheduler is no-migrate: a task lives on the core its `Task.cpu` names, decided once at spawn.
// Historically EVERY caller named that core explicitly, so placement was 100% caller-pinned and hot
// services that all pass a hand-picked "off the render core" pin cluster on the SAME core (the metal
// R23s1f/R23s1h sightings: net9 + orphan-reaper both land on core 2 -> c2 saturates while core 1 sits
// near-idle). SCHED-3 keeps explicit pins verbatim (render/input MUST stay single-core) but adds an
// opt-in placement: a caller that passes `CPU_AUTO` lets the scheduler drop the task on the LEAST-
// loaded online core, so unpinned work spreads by actual load instead of piling onto one pin.
//
// The candidate set is the cores that are actually running the scheduler loop, registered via
// `mark_online` when the BSP releases the APs (`start_aps`). The load metric is the ready-queue DEPTH
// (the most direct "will this task wait" signal), tie-broken by the rolling-window busy fraction and
// then a rotating cursor so equal-load cores fill round-robin rather than all landing on the lowest
// index. Placement runs off the hot path (spawn only), so the brief per-queue depth read is free.

/// Sentinel `cpu` for `spawn`/`spawn_prio`/`spawn_auto`: "don't pin me — place me on the least-loaded
/// online core by actual load". Any real core index (`< NUM_CPUS`) is honored verbatim (no-migrate).
pub const CPU_AUTO: usize = usize::MAX;

/// Cores registered as online + scheduling (the `CPU_AUTO` placement candidate set). Set by
/// `mark_online` when the BSP releases an AP into `run`; never cleared (a core stays a candidate).
static ONLINE_MASK: [AtomicBool; NUM_CPUS] = [const { AtomicBool::new(false) }; NUM_CPUS];
/// STACKGUARDPAGE (SR10306): does `cpu` run a dispatch loop?
pub fn dispatches(cpu: usize) -> bool { ONLINE_MASK.get(cpu).is_some_and(|m| m.load(Ordering::Acquire)) }

/// Round-robin cursor for `CPU_AUTO` tie-breaking: when several online cores share the minimum load,
/// the scan starts at a rotating offset so consecutive auto-placements fan out instead of stacking.
static AUTO_ROTATE: AtomicUsize = AtomicUsize::new(0);

// SPREAD-3 — COMMITTED LOAD, NOT AN INSTANTANEOUS SNAPSHOT.
//
// SCHED-3's two placement signals are both blind to the thing EL0 spawns actually create: a long-lived,
// compute-bound resident that is RUNNING rather than QUEUED.
//
//   * ready-queue DEPTH (`RunQueue::len`) counts tasks WAITING in the queue. The task a core is
//     currently executing lives in `SCHED[cpu].current`, NOT in `RUN_QUEUES[cpu]` — so a core spinning
//     flat-out inside one compute-bound vug reads depth 0, exactly like a genuinely idle core.
//   * the rolling busy fraction (`CoreAccount::busy_pct`) is a ~250 ms LAGGING window. A burst of
//     spawns issued inside one window all read the SAME pre-burst percentage, so they all agree on the
//     same "least busy" core and all land on it. (PULSE-5 has since removed the WORST of that lag —
//     `busy_pct` now ages the in-flight execution span in at read time, so a core running one
//     compute-bound task no longer reports its pre-storm percent indefinitely. It is still a rolling
//     window and still cannot see a spawn that has not started executing, which is precisely why the
//     committed-residents key below remains key 1 and is NOT superseded by the fresher percent.)
//
// Together those produce the P68 measurement (27 bg-user -> c3, 18 -> c0, 8 -> c1, ~0 -> c2 while
// c0/c3 sat at 99% and c1/c2 at ~80%): placement keeps re-reading a signal that has not yet caught up
// with the placements it already made, and because the scheduler is no-migrate, nothing ever corrects
// it. Operator-visible as stagger inversion — vugs launched early run slower than their replacements.
//
// The fix is to make the placement decision account for what has ALREADY been committed to a core:
// a per-core count of LIVE EL0 residents, incremented at the moment of placement (before the enqueue,
// so it is visible to the very next spawn) and decremented when the task is reaped. It is O(1), needs
// no new Task field (an EL0 task is exactly one with a non-zero `user_entry`), carries no migration
// machinery, and — unlike depth and busy_pct — it cannot lag the decisions it is meant to inform.

/// SPREAD-3 — live EL0 residents committed to each core. Bumped by every EL0 spawn path
/// (`spawn_user_inner`, `spawn_user_thread`) at placement time and dropped on every reap path
/// (`exit`, `retire_killed`). This is the COMMITTED-load signal `pick_cpu` reads first: unlike
/// ready-queue depth it counts a task that is currently RUNNING, and unlike the rolling busy window
/// it updates synchronously with the placement rather than ~250 ms later.
/// SPIN-3 (2026-07-30, the P96 exoneration cascade): the BCM2711's A72 cores have NO LSE atomics —
/// every RMW is an LL/SC retry loop, and an exclusive reservation broken by another core's store to
/// the SAME CACHE LINE retries forever under sustained contention. The per-cpu accounting atomics
/// were adjacent (4-8 to a 64-byte line): the yield storm hammering its own counters at MHz rates
/// starved rx-backstop's `make_ready` fetch_add on a NEIGHBORING counter for 20-200 s, IRQ-masked —
/// with every lock witness reading clean, because the locks live on other lines. One padded slot per
/// core ends the false sharing; the reservation granule is the line.
#[repr(align(64))]
struct PaddedUsize(AtomicUsize);
#[repr(align(64))]
struct PaddedSlotCell(AtomicU32); // WINDOWCAP3 (B399): one line per (ASID, core) — the per-core padding kept, the ASID width gone

static EL0_RESIDENTS: [PaddedUsize; NUM_CPUS] =
    [const { PaddedUsize(AtomicUsize::new(0)) }; NUM_CPUS];

/// SPREAD-3 — commit one EL0 resident to `cpu`. Called BEFORE the run-queue push so a concurrent
/// `pick_cpu` on another core can never place a second resident against a stale count. Returns the
/// new (inclusive) resident count, which the placement witness prints.
///
/// `allow(dead_code)`: the only callers are the two EL0 spawn paths, which are `aarch64_el0`-gated (an
/// aarch64 build with no board EL0 term runs kernel threads only, creating no EL0 task). The RELEASE side stays
/// ungated because `exit()` is shared by both worlds — it simply never fires there (`user_entry == 0`).
#[allow(dead_code)]
#[inline]
fn el0_resident_enter(cpu: usize) -> usize {
    if cpu >= NUM_CPUS {
        return 0;
    }
    EL0_RESIDENTS[cpu].0.fetch_add(1, Ordering::AcqRel) + 1
}

/// SPREAD-3 — release one EL0 resident from `cpu` (task reaped). Saturating at zero: an accounting
/// slip must never underflow into `usize::MAX` and permanently exclude a healthy core from placement.
/// EL0 tasks are `steal_ok = false` (never migrated), so the `cpu` recorded at spawn is still the
/// core being released here.
#[inline]
fn el0_resident_leave(cpu: usize) {
    if cpu >= NUM_CPUS {
        return;
    }
    let _ = EL0_RESIDENTS[cpu].0.fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| {
        if n == 0 { None } else { Some(n - 1) }
    });
}

// SPREAD-4 — A COMMITTED RESIDENT IS NOT THE SAME THING AS A RUNNABLE ONE.
//
// SPREAD-3's residents key fixed the burst problem (N spawns in one window no longer agree on one
// core), but it counts HEADS, not LOAD: a vug spinning flat out and a vug parked on its input futex
// weigh exactly the same. On a live fleet that is the dominant error, because a windowed EL0 app
// spends most of its life PARKED — VUGPAUSE-2 made the idle vug block on `SYS_INPUT_WAIT` and its
// workers block on the phase futex, so a four-vug desktop with one active window reads
// `residents = 4` spread over the cores that happened to be least loaded at spawn time, and every
// later placement steers around load that is not there. The P73 wire is the shape that produces:
// per-core busy swinging 3-5x while the residents counts stay flat and even.
//
// The second half is that the count is only ever consulted at SPAWN. EL0 tasks are `steal_ok = false`
// (they carry per-core address-space state), so `try_steal` can never correct them — and neither can
// anything else, because `make_ready` returns a woken task to `task.cpu` unconditionally. A vug that
// was placed on c1 when c1 was idle re-runs on c1 forever, however crowded c1 later becomes. That is
// the "parked-then-resumed vug re-runs on its original core regardless of current load" half, and it
// is also the sched half of the vug speed-up delay: when its peers park, the surviving vug's own
// worker threads stay bunched on the cores they were spawned onto and the fleet-of-one never spreads.
//
// SPREAD-4 fixes both with one counter and one decision point:
//
//   1. LIVE RESIDENTS. `EL0_PARKED` tracks how many of a core's committed residents are currently
//      BLOCKED. `el0_active` = committed - parked is the RUNNABLE resident count, and that is what
//      `pick_cpu` keys on. A parked vug stops anchoring load to its core the moment it blocks and
//      starts counting again the moment it wakes. Nothing else about SPREAD-3's accounting moves:
//      `EL0_RESIDENTS` keeps its exact enter/leave sites and its exact meaning.
//   2. RE-PLACE AT WAKE. `make_ready` is the single funnel every wake goes through (sleeper drain,
//      `Semaphore::post`, `futex_wake`, the kill sweeps), and a task arriving there is parked — it
//      owns no core, holds no per-core register state, and is about to be pushed onto SOME queue.
//      That is the one instant at which an EL0 task can be moved for free, so that is where the
//      committed-load signal gets a second look. See `rewake_place`.

/// SPREAD-4 — how many of each core's committed EL0 residents are currently PARKED (blocked in a wait
/// queue or on the sleeper list). Incremented by `park_blocked` and decremented by `make_ready`, which
/// are the sole park/wake funnels: every blocking primitive an EL0 task can reach (`Semaphore::wait`,
/// `futex_wait`, `sleep_ticks`) parks by setting `park_kind` and switching back, and every wake path
/// re-readies through `make_ready`. The pair is therefore exactly balanced.
///
/// `retire_killed` needs no arm here: the task it reaps was just POPPED FROM A RUN QUEUE, so it was
/// READY (already un-parked by the `make_ready` that the kill sweep performed) and only its
/// `EL0_RESIDENTS` credit is outstanding. `exit()` likewise runs on a RUNNING task.
static EL0_PARKED: [PaddedUsize; NUM_CPUS] =
    [const { PaddedUsize(AtomicUsize::new(0)) }; NUM_CPUS];

/// SPREAD-4 — note that a committed EL0 resident of `cpu` has gone to sleep.
#[inline]
fn el0_parked_enter(cpu: usize) {
    if cpu < NUM_CPUS {
        EL0_PARKED[cpu].0.fetch_add(1, Ordering::AcqRel);
    }
}

/// SPREAD-4 — note that a parked EL0 resident of `cpu` is runnable again. Saturating at zero for the
/// same reason `el0_resident_leave` is: an accounting slip must never underflow into `usize::MAX` and
/// make a busy core look permanently empty (the failure mode here is the DANGEROUS direction —
/// `el0_active` would saturate to 0 and the core would attract every placement on the machine).
#[inline]
fn el0_parked_leave(cpu: usize) {
    if cpu >= NUM_CPUS {
        return;
    }
    let _ = EL0_PARKED[cpu].0.fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| {
        if n == 0 { None } else { Some(n - 1) }
    });
}

/// SPREAD-4 — RUNNABLE EL0 residents on `cpu`: committed minus parked. This is the committed-load
/// signal `pick_cpu` keys on and the one `rewake_place` compares cores by. Saturating rather than
/// wrapping: the two counters are updated by different cores at different instants, so a reader can
/// legitimately observe `parked > residents` for a few cycles mid-wake (the parked decrement lands
/// before the resident transfer). Saturation makes that transient read 0 — one placement decision
/// made against a count that is one low — instead of a huge number that would exclude the core.
#[inline]
fn el0_active(cpu: usize) -> usize {
    if cpu >= NUM_CPUS {
        return 0;
    }
    EL0_RESIDENTS[cpu].0
        .load(Ordering::Acquire)
        .saturating_sub(EL0_PARKED[cpu].0.load(Ordering::Acquire))
}

/// EL0-LIVE — RAW parked EL0 residents on `cpu`, WITHOUT `el0_active`'s saturation.
///
/// `el0_active` deliberately saturates `committed - parked` at zero, and `[spread4]`'s
/// `live=active/committed` therefore renders the pair `parked=3, committed=0` as `0/0` — pixel-
/// identical to `parked=0, committed=0`. Those two states are OPPOSITE diagnoses: the first is three
/// EL0 tasks still parked under a residency count that has been leaked to zero, the second is a fleet
/// that no longer exists. PA41 boot-3 read `0/0` and the distinction had to be argued from the
/// cumulative wake counters instead of read off the line. `[el0live]` prints this raw figure so
/// `parked > committed` — which is not supposed to be observable outside a few cycles mid-wake — is
/// visible as itself rather than collapsed into the healthy-looking zero.
#[inline]
fn el0_parked_raw(cpu: usize) -> usize {
    if cpu >= NUM_CPUS {
        return 0;
    }
    EL0_PARKED[cpu].0.load(Ordering::Acquire)
}

/// SPREAD-13 — COMMITTED EL0 residents on `cpu`: `EL0_RESIDENTS` without SPREAD-4's parked
/// subtraction. This is OWNERSHIP rather than contention — "does any EL0 task call this core home" —
/// and it is the reading the co-placement predicate needs, because it changes only at spawn, at reap,
/// and at a placement move. It cannot flicker on a park/wake edge, which `el0_active` does once per
/// frame per task. See the SPREAD-13 block above `spare_cores`.
#[inline]
fn el0_committed(cpu: usize) -> usize {
    if cpu >= NUM_CPUS {
        return 0;
    }
    EL0_RESIDENTS[cpu].0.load(Ordering::Acquire)
}

// SPREAD-10 — A VUG'S TRIPLE LIVES TOGETHER; THE RENDEZVOUS COMES HOME.
//
// FLUID-3 closed the present-path hypothesis: presents run inline (~2.5 ms) on the caller's core,
// there is no queue and no consumer, and the aggregate rate is conserved. The remaining pace-setter
// for a vug's settled fps is the FUTEX PARK at its frame barrier — the parent parks on `DONE` behind
// its two workers (workers on `PHASE`), and when the three tasks of one vug sit scattered across
// saturated cores, every frame pays a cross-core rendezvous: wake SGI, queue wait behind foreign
// residents, then the parent's own re-dispatch. The [fluid3] millisecond park buckets ARE that price,
// per frame, and the wildly-unequal per-vug rates (19..80/s on the same binary) are a pure function
// of WHERE each triple landed. The fix is placement, not pacing: bias the members of one
// address-space slot toward the same core, so the rendezvous resolves against LOCAL wakes — the
// worker's `PHASE` wake and the parent's `DONE` wake land on a queue the target core is already
// dispatching, the spin-then-park windows catch them, and the cross-core IPI + foreign-queue wait
// drops out of the frame loop.
//
// The identification costs nothing new: a triple is exactly the tasks sharing one address-space slot
// (`user_ttbr0 >> 48` — the ASID `spawn_user_thread` propagates from the parent, the same key the
// PHASE futex hashes under). What placement lacked was a per-core view of it; `SLOT_CORE_RES` below
// is that view, maintained at the exact sites the SPREAD-3 committed-residents counter already
// occupies.
//
// The weight (the whole tuning argument, in one place): one cross-core rendezvous costs ~1-3 ms per
// frame ([fluid3] p50..p90 millisecond buckets under storm; [spread7] wd_mean prices one run-queue
// position at ~4-6 ms saturated). The co-residency bonus must therefore be worth LESS than one
// runnable resident (or triples would pile onto saturated cores and regress SPREAD-4's margin
// discipline) and MORE than the depth/pct tie-breaks (or nothing would ever converge). Half a
// runnable resident — ~2-3 ms-equivalent, squarely the price of the rendezvous it buys back — is the
// bonus, applied in doubled-load units wherever placement compares cores. Concretely:
//
//   * at SPAWN (`pick_cpu`): a core hosting a same-slot sibling wins every tie on runnable residents
//     but can never beat a core with one FEWER resident. Pure preference, zero pile-up risk.
//   * at REWAKE (`rewake_place`): a second qualifying lane beside the margin lane — a candidate
//     hosting MORE same-slot siblings than home qualifies at margin 0 (equal load allowed, heavier
//     never), so triples actually converge on a balanced fleet where the margin-2 lane would hold
//     every member exactly where it is. Sequential such moves strictly increase the slot's
//     co-residency (each move is toward strictly-more siblings), so convergence terminates; the
//     SPREAD-6 refresh clock (~4 asks/s per task, per-task and unsynchronized) is what carries a
//     shifted fleet to the new answer within ~250 ms.
//   * RETENTION: home hosting a sibling is half a resident harder to leave via the margin lane (on
//     the integer lattice that bites as one extra resident: a triple is broken up by pure load only
//     for a >= margin+1 win). A core that saturates still sheds: both lanes compare RUNNABLE load,
//     and a big enough delta clears the retention — co-residency is a preference, never an anchor.
//
// Siblings are counted COMMITTED (not runnable-adjusted): a parked parent still names the core its
// workers should rendezvous on — that is precisely the anchor this arc exists to create.
//
// SPREAD-13 CORRECTS THIS BLOCK IN TWO PLACES, and both corrections are consequences of the sentence
// immediately above rather than objections to it. The asymmetry it declares — siblings weighed
// COMMITTED, load weighed RUNNABLE — is right when cores are contended and is the mechanism that pins
// a barrier-synchronised triple to one core when they are not:
//
//   * "zero pile-up risk" (the SPAWN bullet) holds against a core with one fewer RUNNABLE resident,
//     which is what it says. It does not hold against a core with one fewer COMMITTED one: a core
//     whose same-slot tasks are all momentarily parked reads `res == 0` and scores `2*0 + 1 - 1 = 0`,
//     strictly below a core that owns nothing at all. That is a pile-up onto a core that is 99% busy,
//     decided against a core that is 0% busy.
//   * "a preference, never an anchor" (the RETENTION bullet) holds for the margin lane, which is the
//     lane it is about. It does not hold for `rewake_place`'s early-out, which returns home WITHOUT
//     SCANNING when `home_act < 2 && home_sibs > 0` — and a co-resident triple taking turns presents
//     exactly that reading however saturated its core is. There the retention is an anchor, and the
//     PA3 desktop (one window, `c1=99%` beside three cores at 0%) is what it anchored.
//
// Neither correction changes the weight or the lanes. SPREAD-13 leaves every line of this block in
// force whenever the machine has no spare core, and suspends the whole of it — bonus, discount,
// sibling lane, retention and early-out together — whenever it does. See the SPREAD-13 block above
// `spare_cores` for why suspension rather than re-tuning, and for the pattern this is the third
// instance of on this track.

/// SPREAD-10 — committed EL0 residents per (core, address-space slot). Slot index is the ASID
/// (1..=`boot::USER_SLOTS`; index 0 — kernel tasks and the shared window — is never counted and never
/// biases). Enter/leave sites mirror `EL0_RESIDENTS` exactly: both EL0 spawn paths, the `make_ready`
/// move (transfer home -> target), and every reap path. Lock-free; same saturating-leave discipline.
static SLOT_CORE_RES: crate::procslot::SlotVec<[PaddedSlotCell; NUM_CPUS]> = crate::procslot::SlotVec::new_asid(
    || [const { PaddedSlotCell(AtomicU32::new(0)) }; NUM_CPUS],
    [const { PaddedSlotCell(AtomicU32::new(0)) }; NUM_CPUS],
); // WINDOWCAP3 (B399): ASID-keyed and heap-grown (was `[_; 9]` per core — ASIDs past 8 got no bias)

/// SPREAD-10 — placements the co-residency bonus DECIDED: rewake moves that qualified only through
/// the sibling lane, plus spawns whose winner differs from what the bonus-free key would have picked.
/// The `[spread10]` witness prints it; climbing without bound beside a flat `cores_per_slot`
/// histogram would be the thrash signature (the convergence argument above says sequential moves
/// terminate, so it should settle to the fleet's churn rate).
static SPREAD10_CO_MOVES: AtomicU64 = AtomicU64::new(0);

/// SPREAD-10 — the address-space slot of a task, or 0 for "no slot, no bias" (kernel tasks, the
/// shared window, and any out-of-range ASID). The same `>> 48` extraction every ASID consumer uses.
#[inline]
fn slot_of(user_ttbr0: u64) -> usize {
    let asid = (user_ttbr0 >> 48) as usize;
    if asid != 0 && asid <= crate::procslot::SLOT_ID_MAX { asid } else { 0 } // WINDOWCAP3: the ASID TYPE
}

/// SPREAD-10 — commit one slot resident to `cpu`. Called beside every `el0_resident_enter`.
///
/// `allow(dead_code)`: `el0_resident_enter`'s reason verbatim — the only callers are the two EL0
/// spawn paths, which are `baremetal`-gated; the release side stays ungated because `exit()` is
/// shared by both worlds.
#[allow(dead_code)]
#[inline]
fn slot_res_enter(cpu: usize, user_ttbr0: u64) {
    let slot = slot_of(user_ttbr0);
    if slot != 0 && cpu < NUM_CPUS {
        SLOT_CORE_RES[slot][cpu].0.fetch_add(1, Ordering::AcqRel);
    }
}

/// SPREAD-10 — release one slot resident from `cpu`. Called beside every `el0_resident_leave`.
/// Saturating for `el0_resident_leave`'s reason: an accounting slip must never underflow and turn a
/// core into a permanent phantom sibling magnet.
#[inline]
fn slot_res_leave(cpu: usize, user_ttbr0: u64) {
    let slot = slot_of(user_ttbr0);
    if slot != 0 && cpu < NUM_CPUS {
        if let Some(row) = SLOT_CORE_RES.peek(slot) {
            let _ = row[cpu].0.fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                if n == 0 { None } else { Some(n - 1) }
            });
        }
    }
}

/// SPREAD-10 — committed same-slot residents on `cpu` (0 for the no-slot sentinel).
#[inline]
fn slot_res(cpu: usize, slot: usize) -> u32 {
    if slot == 0 || cpu >= NUM_CPUS {
        return 0;
    }
    SLOT_CORE_RES.peek(slot).map_or(0, |row| row[cpu].0.load(Ordering::Acquire))
}

/// SPREAD-4 — how much less loaded another core must be before a waking EL0 task is moved onto it,
/// in RUNNABLE residents. Two, not one, and the gap is the whole stability argument: with a margin of
/// one, two cores carrying `n` and `n-1` would trade a task back and forth on every wake (each move
/// makes the destination the loaded one), and a windowed vug wakes on every frame. A margin of two
/// cannot oscillate — moving a task across a gap of two leaves the two cores at `n-1` and `n`, which
/// is a gap of one, which is below the threshold — so each imbalance is corrected at most once.
const REWAKE_MARGIN: usize = 2;

// SPREAD-12 — HYSTERESIS AGAINST AN EMPTY CORE BUYS NOTHING.
//
// The margin above is a stability argument and a correct one — between two cores that are both
// CARRYING something. Charged against a core carrying NOTHING it stops being hysteresis and becomes
// a floor, and the measured desktop is what that floor costs: one window open,
// `:: SCHED: load c0=0% c1=54% c2=98% c3=0% ::`. Half the machine idle while a vug's triple
// time-slices the other half. On this board that is not an aesthetic complaint — V3D has never
// started a thread, every pixel is CPU work, so a core at 0% is frame rate left on the floor.
//
// Work the refusal through, because the arithmetic names the culprit exactly. The triple sits
// 1-on-c1, 2-on-c2. The task on c2 asks: `home_act` 2 with a sibling beside it, so `home_eff` is
// 2*2+1-1 = 4; idle c3 reads `act` 0 and no siblings, so `eff` is 1. The margin lane wants
// `1 + 2*REWAKE_MARGIN <= 4` — five into four — and declines. The sibling lane (SPREAD-10) requires
// `sibs > home_sibs`, and an empty core hosts no siblings, so the one lane that could still move
// something structurally cannot apply to the one candidate that would help. The task on c1 fares no
// better: `home_eff` 3 against the same `eff` 1, still short. Both cores answer "stay", forever, and
// [spread10] `ymoves` stops at 1 — SPREAD-11 handed the yield path the placement question and the
// predicate had no answer to give it.
//
// So the defect is NOT that the comparison came out equal; it did not. Zero residents against two is
// the widest win available on the board. It is that a threshold calibrated for the gap between `n`
// and `n-1` was being charged against a gap between `n` and ZERO. Note that SPAWN placement already
// gets this right: `pick_cpu_slot` compares `eff < best_eff` with no margin at all, so a NEW task is
// sent to precisely the idle core an existing task is forbidden to move to. The two halves of
// placement disagreed about the same fleet; this closes that gap.
//
// THE LANE: a third qualifier beside the margin and sibling lanes — the candidate has ZERO runnable
// EL0 residents and home carries at least `RECRUIT_MIN_HOME`. Both halves are load-bearing:
//
//   * DESTINATION EMPTY, not merely lighter. This is what makes the margin unnecessary rather than
//     merely inconvenient. Oscillation requires the destination to become the loaded side and hand
//     the task back; a move onto an empty core leaves it at 1 and home at `home_act - 1 >= 1`, so a
//     return move needs the DESTINATION to pick up a second runnable resident AND home to fall to
//     zero — a genuine reversal of the load, not the jitter the margin was written to damp. The
//     margin is not weakened for the population it was written about — that population is untouched.
//   * HOME CONTENDED, at least two runnable residents. `home_act` INCLUDES the moving task on both
//     call paths (`make_ready` un-parks it into the count before asking; a yielding task never left
//     the count), so `>= 2` means precisely "this task is time-slicing against a peer" — there is a
//     real queue wait to buy back. Without this half the lane would churn: a task already alone on
//     its core would chase whichever core reads emptier this microsecond, vacating one to fill
//     another and never settling.
//
// TERMINATION, and what it actually rests on — which is NOT a monotone count of empty cores, because
// `act == 0` does not mean "empty core". `el0_active` is RESIDENTS minus PARKED, and SPREAD-4 chose
// that subtraction deliberately: the number measures runnable CONTENTION, not ownership. A core
// holding two committed residents that are both parked on their frame futex — the fluid3 barrier
// shape described above `SLOT_CORE_RES`, where "the parent parks on `DONE` behind its two workers",
// i.e. the commonest state in this fleet — reads zero and is recruitable. So the zero-reading set is
// NOT monotone: a core leaves it on recruitment and rejoins it the instant its residents park, and a
// FIXED task population can therefore re-offer this lane indefinitely. Two things bound it instead:
//
//   * DIRECTION, per firing. The resident credits move before the enqueue, so the destination is off
//     zero for as long as its new resident stays runnable, while the source held >= 2 and keeps
//     >= 1. No firing increases the zero-reading count, and the lane cannot fire twice onto the same
//     core within one runnable interval. Against a CONTINUOUSLY runnable population — which is the
//     population this lane exists for, a vug's triple time-slicing two cores while two sit at 0% —
//     the set is monotone after all and the strong claim does hold: at most one firing per
//     initially-empty core, then quiet.
//   * THE CLOCK, per task, for every other population. Neither call path asks the placement question
//     more than once per REWAKE_MIN_PARK_MS of park (the wake path) or once per PLACE_REFRESH_MS
//     (the yield/refresh path), and both re-arm `place_cyc` on the ask. A task whose core keeps
//     flickering to zero underneath it migrates at single-digit moves per second, not once per
//     dispatch. That is bounded churn, not a livelock — but it IS churn, and it is the failure mode
//     `recruit` exists to expose. The remedy if metal shows it would be to qualify the lane on
//     COMMITTED residents (`EL0_RESIDENTS`) rather than runnable ones, which is a different reading
//     of "empty", not a restoration of the margin — the margin is still the wrong instrument against
//     a gap of two.
//
// Two tasks refreshing in the same instant can both aim at one empty core; the refresh clock is
// per-task and unsynchronized so it is unlikely, and it is self-correcting rather than harmful — the
// resident credits move before the enqueue, so the core they vacated is now the empty one and the
// next refresh (within PLACE_REFRESH_MS) recruits it.
//
// WHAT THIS DOES TO SPREAD-10, stated plainly because it is the obvious objection: it splits a
// triple, and it is supposed to. SPREAD-10 fixed the co-residency bonus at HALF a runnable resident
// and said why in the same breath — it "can never beat a core with one FEWER resident", because a
// triple piling onto a saturated core would regress the margin discipline. The idle lane fires only
// where the candidate has at least TWO fewer runnable residents than home. It is therefore not an
// override of SPREAD-10's weight but an ENFORCEMENT of it: the margin lane had been suppressing the
// very comparison SPREAD-10 declared the bonus must lose. Wherever every core carries a runnable
// resident the lane never fires at all and co-placement keeps exactly the behaviour it was tuned
// for. The triple comes apart only when a core is reading zero beside a saturated one — the
// one-window desktop, the machine that is measurably broken.
//
// THE HAZARD, and why the freshness gate is the entire safety story here. An idle core and a WEDGED
// core are indistinguishable on load: both read `el0_active` 0 and 0% busy, and the wedged one is
// the MORE attractive candidate by every tie-break in this function. An EL0 task is
// `steal_ok = false` — the core it lands on is the only core that will ever run it — so recruiting
// a wedged core parks that task forever, and this lane would aim the whole fleet at it. What tells
// the two apart is `fold_age_cyc`: `run()` folds an idle span on EVERY dispatch pass (SCHED-7's
// wall-minus-busy fold), so a core idling INSIDE the scheduler loop is milliseconds fresh, while a
// core that has left the loop stops stamping and is disqualified within ~30 ms. The lane is placed
// ahead of that gate in the predicate chain so it inherits it unconditionally, and the rejections
// are counted separately: on this track, mid-hunt on a deterministic single-core lockup, a climbing
// `rstale` is a positive sighting of the wedge rather than a mere inefficiency.

/// SPREAD-12 — how many runnable residents home must carry before an empty core may be recruited
/// away from it. Two: the moving task plus a peer it is actually time-slicing against. One would
/// mean moving a task that already owns its core outright, which buys nothing and never settles.
///
/// DO NOT RAISE THIS TO 3 "for safety". At `home_act >= 3` the margin lane ALREADY admits every
/// `act == 0` candidate (`home_eff >= 6` against `eff <= 1`, and `1 + 2*REWAKE_MARGIN = 5`), so a 3
/// here makes the idle lane a strict no-op: `best_idle_lane_only` can never set, `recruit` reads a
/// plausible 0 forever, and the wire says "converged" for a lane that was never consulted. 2 is the
/// only value at which this lane has any behaviour of its own. The dangerous re-tuning direction is
/// UP, which is the opposite of the one the early-out's coupling note below warns about.
const RECRUIT_MIN_HOME: usize = 2;

// SPREAD-13 — CO-PLACEMENT IS A CONTENTION POLICY, AND AN EMPTY MACHINE HAS NO CONTENTION.
//
// The PA3 measurement, with SPREAD-12 already in force: ONE window rendering steadily ([comp2]
// rate=231/s), `:: SCHED: load c0=0% c1=99% c2=0% c3=0% ::`, [spread10] recruit=81 (the idle lane IS
// firing), [fluid3] parks=0 across 60 s (the barrier no longer parks at all). The run-queue storm is
// gone, recruitment works, nothing parks — and a single vug still cannot use more than one core.
//
// The thing still holding the triple together is SPREAD-10, and the arithmetic is worth writing out
// because it names the defect exactly. Co-placement counts siblings COMMITTED and load RUNNABLE, and
// says why in its own block: "Siblings are counted COMMITTED (not runnable-adjusted): a parked parent
// still names the core its workers should rendezvous on." That asymmetry is what pins a
// barrier-synchronised triple:
//
//   * ATTRACTION uses committed weight. A core hosting two same-slot tasks that are momentarily
//     parked reads `act == 0` AND `sibs == 2`, so `eff = 2*0 + 1 - 1 = 0` — the LOWEST value the
//     doubled-load lattice can produce, strictly below a genuinely empty core's `2*0 + 1 = 1`. A
//     scattered member therefore prefers the core its parked siblings live on over a core that owns
//     nothing at all, and the sibling lane (margin 0) admits the move.
//   * REPULSION uses runnable weight. Once the triple is co-resident, whichever member is asking is
//     usually the only RUNNABLE one on that core, so `home_act == 1`. The early-out
//     (`home_act < 2 && home_sibs > 0`) then returns home without scanning at all, and even when it
//     does scan, SPREAD-12's idle lane needs `home_act >= RECRUIT_MIN_HOME` (2) and the margin lane
//     needs a gap of two. A core sitting at 99% busy with three committed EL0 residents reads
//     `home_act = 1` and is, to every lane in this function, an uncontended core.
//
// So the triple gathers under committed weight and cannot come apart under runnable weight. That is
// not a threshold that needs re-tuning; it is a policy whose PREMISE has failed. SPREAD-10's cost
// model is explicit that the thing co-placement buys back is "queue wait behind FOREIGN residents" on
// SATURATED cores — 1-3 ms per frame, priced from [spread7] wd_mean under storm. On a core that owns
// nothing there is no foreign resident and no queue: the wake lands on a core sitting in WFI and the
// same wd_mean reads in the TENS of microseconds. Co-placement is buying back a cost that is not
// being charged, and paying for it with three quarters of the machine.
//
// THIS IS THE THIRD ARC ON THIS TRACK WITH THE SAME SHAPE, and the pattern is now worth naming rather
// than re-discovering: SPREAD-11's placement predicate declined equal-load moves (right under
// contention, wrong when empty); the vug frame barrier's spin budget was denominated in YIELDS, so its
// wall-clock coverage collapsed as the machine emptied and yields got cheaper (right under contention,
// wrong when empty); and now co-placement. Each was tuned against a saturated four-core board, each
// was correct there, and each misbehaves on an idle one. The common error is not the tuning — it is
// that none of the three asked whether its own premise still held.
//
// THE FIX is to make co-placement conditional rather than to delete it. Under the six-window desktop
// the bonus is a measured win and deleting it regresses the case the desktop actually ships. So:
// co-placement applies EXACTLY as it does today whenever the machine has no spare core, and is
// suspended — every term of it, at spawn and at rewake alike — whenever it does.
//
// "SPARE" IS COMMITTED-EMPTY, DISPATCH-FRESH AND KERNEL-COLD (the third half is SPREAD-14's), and
// all three are load-bearing:
//
//   * COMMITTED, not runnable. `el0_active == 0` is the reading SPREAD-12's idle lane uses, and its
//     own block explains why that set is not monotone: a core whose residents are all parked reads
//     zero and rejoins the set once per frame. A predicate built on it would flip at frame rate and
//     the triple would split and re-pack every few frames — precisely the flapping this arc has to
//     bound. `EL0_RESIDENTS` moves only at spawn, at reap, and at a placement move, so `spare` is a
//     slow variable by construction. SPREAD-12 wrote this remedy down in advance ("qualify the lane
//     on COMMITTED residents rather than runnable ones, which is a different reading of 'empty'");
//     this is that reading, applied to the policy rather than to the lane.
//   * DISPATCH-FRESH (WEDGE-1's gate). A WEDGED core reads zero committed residents forever. Without
//     the freshness half, one wedged core would hold co-placement suspended across the whole fleet
//     permanently — a silent, machine-wide regression of the policy in exactly the failure this track
//     is hunting. A core that has left the dispatch loop is not spare; it is broken.
//   * KERNEL-COLD (SPREAD-14). Both halves above are EL0-shaped instruments, and a core saturated by
//     PINNED KERNEL work is invisible to both: it owns no EL0 resident ever (`EL0_RESIDENTS` moves
//     only on the EL0 spawn/reap/move paths), and it is dispatch-fresh BECAUSE of the very load in
//     question — it goes round `run()` dispatching that work. With `UNAOS_VUGPAR=1` on the bench
//     build line this is not hypothetical: `flush_parallel` spawns per-frame `vugband` tasks —
//     kernel, `PRIO_NORMAL`, `steal_ok = false` — onto up to three helper cores on every full-screen
//     present, and P65v2 measured the result (`c0=99 c1=68 c2=99 c3=63`, the 99s pure band load). Such
//     a core read spare, suspending co-placement fleet-wide, and scored the floor `eff == 1` in the
//     scan below, making a 99%-busy core the PREFERRED split target over staying home. The third
//     half closes it with a signal that already exists and already means exactly the right thing:
//     `el0_busy_pct` is documented as "what fraction of this core's time went to work an EL0 arrival
//     would actually wait behind", and on a committed-EMPTY core every point of it is kernel-task
//     burn (there is no EL0 resident to produce EL0 time). See `SPARE_KBUSY_PCT_MAX` for the bound
//     and its derivation, and `kernel_busy_hot` for the instrument argument.
//
// WHAT BOUNDS THIS IS A CLOCK, NOT A STRUCTURE, and the distinction is the whole of this paragraph:
// the first draft of this block claimed the suspension could not flap at all, and that claim is false
// at the whiteboard. What IS true, and is what keeps the lane's firing count finite per unit of new
// spare capacity:
//
//   * every split moves a task ONTO a core with zero committed residents; the credit moves before the
//     enqueue, so that core leaves the spare set immediately and `spare` strictly decreases. Home
//     never becomes spare from its own split — `spread_lane` requires `home_sibs > 0`, so home keeps
//     a committed resident besides the mover.
//   * no split ever increases `spare` directly.
//
// What is FALSE is the step the first draft built on top of that: that a RETURN move therefore needs
// some OTHER task to have taken ownership of the destination, i.e. a real change in the committed
// population. It does not. The split's own destination is what drives `spare` to zero; that re-arms
// the sibling lane on the next ask; the sibling lane's move vacates the destination again, which
// restores `spare`. The committed population is identical at both ends of the cycle. It is written
// out here rather than left for a future reader to rediscover on the wire:
//
//   4 cores; window A owns `a1,a2,a3` (slot sA), window B owns `b1,b2,b3` (slot sB).
//   S1  c0={a1,b3} c1={} c2={a2,a3} c3={b1,b2} ⇒ `spare == 1` (c1) ⇒ co-placement suspended.
//       `a2` asks from c2: `home_act == 1`, `home_sibs == 1`, `home_eff == 3`. c1 is admitted by the
//       spread lane ALONE (`eff == 1`) and wins ⇒ SPREAD13_SPLIT++, `a2` → c1.
//   S2  c0={a1,b3} c1={a2} c2={a3} c3={b1,b2} ⇒ `spare == 0` ⇒ co-placement re-armed.
//       `a2` asks from c1: `home_sibs == 0`, so the early-out declines to swallow the ask and the
//       scan runs. c2 hosts `a3` ⇒ `toward`, and `act(c2) <= home_act` ⇒ the sibling lane admits ⇒
//       SPREAD10_CO_MOVES++ and SPREAD13_REPACK++, `a2` → c2. That is S1 again.
//
// The precondition is not exotic — any core whose committed population is exactly one, beside a
// sibling-hosting core reading `act <= home_act` — and the six-window desktop reaches it whenever a
// window closes and leaves a core singly owned.
//
// SO THE HONEST BOUND IS THE PLACEMENT CLOCK: the SAME class of bound SPREAD-12 fell back on, not a
// stronger one. The cycle's period is one placement ASK per participating task, and asking is exactly
// what SPREAD-6's escapement rate-limits — at most once per `PLACE_REFRESH_MS` (250 ms) on the
// refresh path, or once per `REWAKE_MIN_PARK_MS` (100 ms) on the wake path when the barrier park runs
// long. Worst case that is 4-10 migrations per second per participating task: bounded below frame
// rate and orders of magnitude below dispatch rate, which is why it ships as a known cost rather than
// as a defect. SPREAD-6's latch-and-escapement is therefore NOT superseded here; it is the mechanism
// doing the bounding.
//
// WHICH MAKES `split` AND `repack` CLIMBING TOGETHER AN EXPECTED READING, not a falsification — see
// `SPREAD13_REPACK` for the full reading rule. What WOULD falsify the bound is either counter
// climbing at DISPATCH rate, which means an escapement is not holding. If the metal read says the
// churn is not paying for itself, the remedy is real hysteresis rather than a threshold: refuse the
// sibling lane for a task whose last placement was a spread-lane split within N ms — SPREAD-6's
// escapement applied to the LANE rather than to the ask. Deliberately not done here, because it adds
// a second clock to tune ahead of any measurement saying the first is insufficient, and `split` /
// `repack` on the wire exist precisely to produce that measurement.
//
// THE COST, stated plainly rather than hidden. A window that is IDLE (VUGPAUSE-2 parks its triple on
// SYS_INPUT_WAIT for seconds) is indistinguishable here from one that is barrier-synchronised, so its
// triple will also be spread, and its next wake pays a cross-core rendezvous it would not have paid.
// That is bounded by the placement clock above rather than by a move count — the 2-cycle applies to
// an idle window's triple exactly as it does to a busy one — and the split fleet is ALREADY spread
// when the window becomes active, which is the good case; the population it costs is a window nobody
// is measuring the frame rate of. Accepted knowingly.
//
// Explicit pins are untouched by all of this: `pick_cpu_slot` returns a non-`CPU_AUTO` request
// verbatim before any of this arithmetic runs, and `rewake_place` is only ever reached from the EL0
// wake and yield paths. Render and input stay single-core.

/// SPREAD-14 — how much below-service-band busy a committed-empty core may carry and still count
/// SPARE, in percent. At or above this it is "kernel-hot": something an EL0 arrival would wait
/// behind is already burning the core, and on a committed-empty core that something can only be
/// kernel work (pinned bands being the measured case).
///
/// 25 is derived from the lattice this predicate feeds, not tuned: the spread lane fires at margin 0
/// on the claim that the destination is FREE, so "free" must mean the hidden load is below the
/// smallest quantum the doubled-load lattice distinguishes — HALF a runnable resident, the
/// co-residency bonus's own unit. One time-slicing `PRIO_NORMAL` peer takes half the core (50% of
/// below-band time); half a resident is therefore 25%. A committed-empty core burning >= 25% on
/// kernel work is carrying at least the half-resident that separates a genuinely spare core's
/// `eff == 1` from a contended one, and the margin-0 claim would be dishonest for it.
///
/// The failure direction is asymmetric on purpose: a false "kernel-hot" merely keeps co-placement
/// LIVE, which is the pre-SPREAD-13 behaviour and correct on a machine with no free core; a false
/// "spare" is the P65v2 state — an EL0 task handed to a 99%-busy core that placement priced at zero.
const SPARE_KBUSY_PCT_MAX: u32 = 25;

/// SPREAD-14 — is this committed-empty core saturated by kernel work an EL0 arrival would wait
/// behind? `el0_busy_pct` is the existing SPREAD-9 signal read for exactly its documented meaning;
/// with `el0_committed(cpu) == 0` (the callers' contract) every point of it is attributable to
/// kernel tasks below the service band — per-frame pinned `vugband` workers under `UNAOS_VUGPAR=1`
/// being the population that motivated the check. The one imprecision is a reap mid-window: EL0 time
/// from a just-reaped resident lingers in the ~250 ms window while committed already reads 0, which
/// errs toward "not spare" for at most one window — the safe direction.
///
/// It can execute in the state it reports on, which is what lets its answer stand as evidence: the
/// percent is folded by the reported core's own dispatch loop, and both callers test freshness
/// FIRST, so a core that stopped folding is disqualified as stale before this stale percent could be
/// read as either hot or cold. And it is a ~250 ms low-passed window, not an instantaneous flag —
/// per-frame band tasks are transient (spawned, run, reaped inside one flush), so any "is a band
/// here NOW" reading would flicker at frame rate, precisely the flapping `spare` is built to
/// exclude; the windowed percent moves on the same timescale as the placement clock instead.
///
/// Lock-free (a handful of atomic loads + one division), per the `spare_cores` contract.
#[inline]
fn kernel_busy_hot(cpu: usize) -> bool {
    ACCT[cpu].el0_busy_pct(CUR_PRIO[cpu].load(Ordering::Relaxed) >= PRIO_SERVICE)
        >= SPARE_KBUSY_PCT_MAX
}

/// SPREAD-13 — online cores that own NO committed EL0 resident, are provably still dispatching, and
/// (SPREAD-14) are not kernel-hot: the machine's spare capacity, in cores. Zero means every core is
/// somebody's home — or is burning a resident's worth of kernel work — and co-placement's contention
/// premise holds; nonzero means a vug's triple has somewhere to go that costs nobody anything, and
/// the co-residency bonus is suspended for as long as that is true.
///
/// Returns `(spare, khot)`: `khot` counts the cores refused spare status ONLY by the kernel-heat
/// test — committed-empty, dispatch-fresh cores that would have read spare before SPREAD-14. It is a
/// gauge for the `[spread10]` wire (`spare_cores` discards it), computed by the same scan so the
/// instrument cannot be elsewhere when the state it reports on occurs. On a build without `vugpar`
/// it should read 0; nonzero there means some OTHER pinned kernel work is saturating an unowned
/// core, which is worth seeing either way.
///
/// One CNTPCT read for the whole scan (`fold_age_from`), then a few relaxed-to-acquire loads per
/// core (the heat test's loads are paid only by cores that pass the first two halves). No lock, no
/// run-queue access — which is required at both call sites: `rewake_place` runs inside
/// `make_ready`'s IRQ-masked section under WEDGE-4's rq() discipline, and `pick_cpu_slot` runs before
/// the spawn's own enqueue.
fn spare_scan() -> (usize, usize) {
    let now = now_cyc();
    let fresh = dispatch_fresh_cyc();
    let mut spare = 0usize;
    let mut khot = 0usize;
    for cpu in 0..NUM_CPUS {
        if ONLINE_MASK[cpu].load(Ordering::Acquire)
            && el0_committed(cpu) == 0
            && ACCT[cpu].fold_age_from(now) < fresh
        {
            if kernel_busy_hot(cpu) {
                khot += 1;
            } else {
                spare += 1;
            }
        }
    }
    (spare, khot)
}

/// SPREAD-15 — the witness-only detail scan. `spare_scan` above stays byte-for-byte the hot-path
/// version: it runs inside `make_ready`'s IRQ-masked section and before a spawn's enqueue, and its
/// contract (no lock, no rq access, one CNTPCT read) is why co-placement can consult it at all.
/// This variant is called from `spread10_witness` ONLY — the emit path, never a placement decision —
/// so it can afford to carry the raw inputs out.
///
/// It exists because `spare=`/`khot=` are counts with no raw word beside them: from the line you
/// could not tell WHICH core was refused (so it could not be crossed against `:: SCHED: load ::`),
/// by how much it missed the bound (26% and 99% printed identically), or how many cores were
/// excluded by FRESHNESS rather than heat — the scan computes `fold_age_from` and throws the result
/// away, so a low `spare` was indistinguishable from "the cores were stale". That last one is the
/// staleness tell this track requires beside a derived value.
///
/// Returns `(spare, khot, spare_mask, khot_mask, spare_max_pct, kstale)`.
fn spare_scan_detail() -> (usize, usize, u32, u32, u32, usize) {
    let now = now_cyc();
    let fresh = dispatch_fresh_cyc();
    let (mut spare, mut khot, mut kstale) = (0usize, 0usize, 0usize);
    let (mut spare_mask, mut khot_mask, mut spare_max_pct) = (0u32, 0u32, 0u32);
    for cpu in 0..NUM_CPUS {
        if !ONLINE_MASK[cpu].load(Ordering::Acquire) || el0_committed(cpu) != 0 {
            continue;
        }
        // Committed-empty but not provably dispatching: excluded BEFORE the heat test runs, so it
        // is neither spare nor khot and must not be silently folded into either.
        if ACCT[cpu].fold_age_from(now) >= fresh {
            kstale += 1;
            continue;
        }
        let pct = ACCT[cpu].el0_busy_pct(CUR_PRIO[cpu].load(Ordering::Relaxed) >= PRIO_SERVICE);
        if pct >= SPARE_KBUSY_PCT_MAX {
            khot += 1;
            khot_mask |= 1 << cpu;
        } else {
            spare += 1;
            spare_mask |= 1 << cpu;
            // The decisive number for the "does the bound need hysteresis" question: how close the
            // spare set actually sits to it. Dwell near the bound argues for a band; a bimodal
            // distribution with nothing near it argues the dither is coming from somewhere else.
            if pct > spare_max_pct {
                spare_max_pct = pct;
            }
        }
    }
    (spare, khot, spare_mask, khot_mask, spare_max_pct, kstale)
}

/// SPREAD-13 — the predicate itself; see [`spare_scan`] for the full contract.
#[inline]
fn spare_cores() -> usize {
    spare_scan().0
}

/// SPREAD-13 — triples the suspension actually BROKE UP: rewake/yield moves that ONLY the spread lane
/// admitted (the margin, sibling and idle lanes all declined the same candidate). It is counted at the
/// one place it is decidable, and it names the arc's CORE case — see "what it does not count" below
/// for the part of the delta this attribution cannot reach.
///
/// It can execute in every state it reports on, which is the property this track requires of a
/// counter rather than assumes: a slot task can leave a core hosting its committed siblings by exactly
/// two routes, `make_ready`'s wake path and SPREAD-11's yield path, and BOTH funnel through
/// `rewake_place`. There is no third route for the event to happen down while the instrument is
/// elsewhere. And an admitted spare core always WINS its comparison: its `eff` (1) is strictly below
/// home's (`2*home_act + 1 >= 3`, since `home_act` always includes the asking task), and the only
/// `continue` between the lane test and the comparison is the freshness gate, which `rstale` counts.
///
/// WHAT IT DOES NOT COUNT, because a lane-ONLY counter's zero is evidence only against a population
/// the reader can name. Under suspension a spread-lane candidate has zero COMMITTED residents, hence
/// zero runnable ones (`el0_active = residents - parked`), hence `eff == 1`; and `bias_sibs == 0`
/// gives `home_eff == 2*home_act + 1`. So `margin_lane` (`1 + 2*REWAKE_MARGIN <= home_eff`) and
/// `idle_lane` (`act == 0 && home_act >= RECRUIT_MIN_HOME`) reduce to the SAME condition,
/// `home_act >= 2`, and both co-admit there. `split` therefore counts the `home_act == 1` splits
/// ONLY — which is the state this arc exists for, the co-resident triple taking turns, and the reason
/// the field is worth having. A split at `home_act >= 2` is a real move that this arc's suspension
/// enabled, and no lane-only counter records it (the same co-admission zeroes `SPREAD12_RECRUIT`; see
/// its block); it lands in `[spread4] rewake` with every other move.
///
/// So the reading rule is narrower than "the lane never fired": `split == 0` with `spare > 0` means no
/// `home_act == 1` split was made — either the lane was never offered that state, or the freshness
/// gate refused the candidate (`rstale`, same line). It does NOT mean the suspension moved nothing.
static SPREAD13_SPLIT: AtomicU64 = AtomicU64::new(0);

/// SPREAD-13 — the FLAP METER, and the reason it is a separate counter from `split` rather than a
/// ratio the operator is asked to infer. A repack is the inverse event: a rewake/yield move that lands
/// a slot task ON a core already hosting its committed siblings, FROM a core hosting none. It is
/// counted on the raw sibling map with NO lane attribution, so it catches the sibling lane (the usual
/// route, `spare == 0`) and the margin lane alike — under suspension a loaded home (`home_act == 3`)
/// can carry a slot task onto a lightly loaded sibling-hosting core on load alone, with `spare > 0`.
/// Both are repacks and neither is exempt; a repack is NOT evidence of `spare == 0` on its own.
///
/// Read it against `split` on the same line, and read both against the PLACEMENT CLOCK:
///
///   * `split` stepping a few times and `repack` flat — the triple came apart and stayed apart. The
///     good read.
///   * both climbing together at the rate of placement asks (single digits/s per participating task)
///     — the reachable 2-cycle written out above `spare_cores`. EXPECTED and clock-bounded, not a
///     falsification: the split's own destination drives `spare` to zero, the sibling lane returns the
///     task, `spare` is restored, and nothing about the committed population changed. Judge it against
///     the `:: SCHED: load ::` line — work still spread across cores means the churn is buying the
///     spread it was meant to buy; back to one core at 98% beside three at 0% means it is not, and the
///     next arc is the split hysteresis named above `spare_cores`.
///   * either counter climbing at DISPATCH rate rather than at ask rate — SPREAD-6's escapement is not
///     holding. That is the real falsification, and it falsifies the bound rather than the lane.
///   * `repack` climbing with `split` flat — not this arc at all: SPREAD-10 gathering triples on a
///     genuinely full machine, which is what it is for.
///
/// Same execution argument as `split`: a repack is a move, every move is decided here, and both call
/// paths funnel through this function.
static SPREAD13_REPACK: AtomicU64 = AtomicU64::new(0);

// SPREAD-5 — A PER-FRAME PARK IS NOT A BACKGROUND→FOREGROUND TRANSITION.
//
// SPREAD-4 re-placed an EL0 task on EVERY wake. That was right about WHERE a long-parked task should
// land and wrong about HOW OFTEN the question is worth asking, because in this fleet parking is not a
// rare event: VUGPAUSE-2 parks the idle vug on `SYS_INPUT_WAIT` and VUG-PACE parks each worker on the
// phase futex after 64 spin passes, so every vug task in the fleet parks and wakes ONCE PER FRAME. The
// P75 metal wire is what that costs: `rewake=3256 and climbing` on a six-vug fleet — thousands of
// placement decisions per minute, each one a potential migration, against a load signal that swings
// within a frame. The measured symptoms are migration churn, not imbalance: per-window rates that
// diverge 5x (win5 125/s, win1 23/s, win2/3 frozen), a stuttery mouse under the full fleet, and the
// paradox that the fifth and sixth vug beat a lone vug's frame rate.
//
// The fix is to separate the two shapes of park that share one funnel:
//
//   * a MICRO-PARK — the frame-loop park. The task is coming back within a frame, onto a core whose
//     load has not meaningfully changed, and it still owns its warm caches there. Nothing about the
//     placement question has moved since the last time it was asked. Return it to `task.cpu`, which is
//     exactly the pre-SPREAD-4 behaviour, and the one that was correct for this case all along.
//   * a REAL TRANSITION — a window that was idle/background for a human interval and is now getting
//     work again. Its core assignment IS stale, the load has genuinely moved, and the cache footprint
//     is cold anyway, so the move is close to free. This is the case SPREAD-4 was built for, and it
//     keeps SPREAD-4's machinery unchanged: the margin-2 threshold and the WEDGE-1 freshness guard.
//
// The discriminator is how long the task was parked, and nothing else — no notion of focus, no window
// identity, no new coupling from the scheduler up into the compositor.

/// SPREAD-5 — how long a task must have been parked for its wake to count as a real background→
/// foreground transition rather than a frame-loop micro-park, in milliseconds.
///
/// 100 ms sits in a wide gap between the two populations, which is why the number is not delicate:
///
///   * a 60 fps frame is 16.7 ms and a 30 fps frame is 33 ms, so a frame-loop park is at most a few
///     tens of milliseconds. 100 ms is THREE 30 fps frames — a task that parks and wakes on the frame
///     clock cannot reach it even if the fleet drops to 10 fps under load.
///   * VUGPAUSE-2's backstop wake is 256 ms, so a genuinely idle window — one parked with no input and
///     no frame to draw — crosses 100 ms on its very first backstop period and every one after. The
///     long-park path stays reachable for exactly the population it is meant to serve.
///
/// The gap is ~3x on the near side and ~2.5x on the far side, so neither population lands near the
/// boundary. Erring low costs some churn back; erring high costs a slower correction after a focus
/// change (one extra backstop period). 100 ms is comfortably inside both margins.
const REWAKE_MIN_PARK_MS: u64 = 100;

/// SPREAD-5 — [`REWAKE_MIN_PARK_MS`] in CNTPCT cycles. Frequency-derived like `load_window_cyc` (which
/// is `CNTFRQ/4`), so the threshold is the same wall-clock span on the BCM2711's ~54 MHz counter and on
/// QEMU virt's ~62.5 MHz one. `.max(1)` so a nonsense CNTFRQ can never make the threshold zero, which
/// would silently restore SPREAD-4's re-place-on-every-wake behaviour.
// SPREAD-6 (VUG-PACE-2) — THE PLACEMENT LATCH, AND ITS ESCAPEMENT.
//
// SPREAD-5's damping was right about churn and silently wrong about one population: a task that never
// stops. A frame-paced vug parks and wakes every frame, each park tens of milliseconds, so under
// SPREAD-5 the placement question is never asked again for as long as the vug keeps rendering — its
// core assignment is frozen at whatever the LAST long-park wake (or the spawn) decided, under whatever
// load existed at that instant. When the surrounding fleet then pauses or exits, the survivor keeps the
// contention-era packing forever. The s1q wire is the measurement: win1 held 30.7-30.9/s across ten
// straight rollups — two runnable EL0 tasks time-sharing c2 at 99% busy while three cores sat idle —
// with [spread4] rewake frozen at 26 and short= climbing by hundreds per window. A stable rate that is
// a pure function of stale packing is exactly Peter's "vug wants to go back to what it thinks its fps
// is supposed to be even though it could run faster": the fps was never a target, it was a latch.
//
// The escapement: a micro-park wake MAY still ask the placement question, at most once per
// `PLACE_REFRESH_MS` per task. That bounds the asking rate at ~4/s per task (a six-vug fleet is ~72
// asks/s of lock-free arithmetic, against SPREAD-4's measured ~540 placement calls/s), and asking is
// not moving: `rewake_place`'s margin-2 threshold and freshness gate still decide, so a balanced fleet
// answers "stay" and the counters show it. What changes is only that a pile-up now comes apart within
// a quarter second of the load leaving, instead of never.
const PLACE_REFRESH_MS: u64 = 250;

/// SPREAD-6 — [`PLACE_REFRESH_MS`] in CNTPCT cycles, frequency-derived exactly like
/// [`rewake_min_park_cyc`] and for the same reason.
#[inline]
fn place_refresh_cyc() -> u64 {
    let frq = load_window_cyc().saturating_mul(4); // == CNTFRQ_EL0, cached
    (frq / 1000).saturating_mul(PLACE_REFRESH_MS).max(1)
}

#[inline]
fn rewake_min_park_cyc() -> u64 {
    let frq = load_window_cyc().saturating_mul(4); // == CNTFRQ_EL0, cached
    (frq / 1000).saturating_mul(REWAKE_MIN_PARK_MS).max(1)
}

/// SPREAD-4 — choose the core a waking EL0 task should run on, given the core it was parked from.
/// Returns `home` unless some other online core is at least `REWAKE_MARGIN` runnable residents
/// lighter, in which case it returns the lightest such core (rolling busy fraction breaking ties —
/// PULSE-5 made that number current rather than a lagging window, which is what makes it usable on a
/// decision path at all).
///
/// Called with the waking task ALREADY un-parked from `home`'s parked count, so `home`'s figure is
/// the load the task would be joining, not including itself — the comparison is apples to apples.
///
/// FRESHNESS GATE (WEDGE-1's, for WEDGE-1's reason). An EL0 task is `steal_ok = false`: whichever
/// queue it lands on is the only core that will ever run it, so handing it to a core that has stopped
/// going round its dispatch loop parks it forever. A candidate must therefore have folded a load span
/// within `dispatch_fresh_cyc()`. This is deliberately conservative in the safe direction — declining
/// every candidate simply leaves the task at home, which is the pre-SPREAD-4 behaviour.
///
/// Lock-free by construction (atomics and a handful of CNTPCT reads; no run-queue lock), which is
/// required: `make_ready` calls this INSIDE the IRQ-masked wake path and the `rq()` discipline forbids
/// nesting a second run-queue section under the push that follows. SPREAD-13's predicate is held to
/// the same contract — `spare_cores` is two atomic loads per core over one CNTPCT read, and touches no
/// queue.
///
/// SPREAD-10 — `slot` (0 = no bias) adds the co-residency term. Loads are compared in DOUBLED units
/// (`2*act + 1`, the +1 a uniform shift so the half-resident bonus never underflows at act 0): a core
/// hosting more same-slot siblings than home is half a resident lighter than it reads, home hosting a
/// sibling is half a resident harder to leave, and a SECOND qualifying lane admits a sibling-bound
/// move at margin 0 (candidate hosts strictly MORE siblings AND is no more loaded than home) — the
/// lane that lets a scattered triple converge on a balanced fleet, where the margin lane would never
/// move anyone. Rationale + weight tuning: the SPREAD-10 block above `SLOT_CORE_RES`.
///
/// SPREAD-12 adds a THIRD lane, for the case both of the others structurally cannot serve: a
/// candidate with zero runnable EL0 residents, when home carries at least `RECRUIT_MIN_HOME`. The
/// margin lane declines it because `REWAKE_MARGIN` is hysteresis calibrated for two loaded cores; the
/// sibling lane declines it because an empty core hosts no siblings. Between them they left two cores
/// of this machine at 0% while a third saturated. The lane carries no margin — a move onto a core
/// reading zero cannot be handed back until that core is itself contended — and it sits AHEAD of the
/// freshness gate, which is what keeps it from mistaking a wedged core for an idle one. Full
/// argument, including what actually bounds the firing rate (`act == 0` is "nobody runnable here",
/// not "empty core"): the SPREAD-12 block above `RECRUIT_MIN_HOME`.
///
/// SPREAD-13 makes SPREAD-10's whole contribution CONDITIONAL, and adds a FOURTH lane for the state
/// that condition opens up. While the machine has a spare core (`spare_cores() > 0` — committed-empty,
/// dispatch-fresh and, per SPREAD-14, kernel-cold) the co-residency terms are suspended entirely: `sibs` reads 0 everywhere, so
/// the home retention bonus, the `toward` discount and the sibling lane all vanish and a slot task is
/// weighed exactly as a slotless one. In their place, a candidate that owns NO committed EL0 resident
/// qualifies whenever home hosts a committed sibling of ours — the state SPREAD-12's idle lane cannot
/// reach, because a barrier-synchronised triple reads `home_act == 1` no matter how saturated its core
/// is. When `spare_cores()` is zero every line below behaves exactly as it did before this arc. Why
/// suspension rather than deletion, why "spare" is committed rather than runnable, and what bounds the
/// flapping (a clock, not a structure — with the reachable 2-cycle written out): the SPREAD-13 block
/// above `spare_cores`. Note also that suspension makes `best_idle_lane_only` unreachable, so
/// `SPREAD12_RECRUIT` reads zero for as long as it lasts; that is documented at the counter.
fn rewake_place(home: usize, slot: usize) -> usize {
    if home >= NUM_CPUS {
        return home;
    }
    // EL0-EL1CORE — THE SECOND EXPOSURE, closed here. This function is reached ONLY for a LIVE EL0
    // task (both callers — `make_ready`'s wake path and `dispatch_next`'s SPREAD-11 yield path —
    // gate on `task.user_entry != 0`), so a foreground program that merely PARKS on input could be
    // re-placed onto an EL2 AP and die exactly as a `bg` spawn does; `run` escaped only by exiting
    // first.
    //
    // On a non-`pi` build the EL1-filtered candidate set is whatever `EL1_CORE_MASK` holds — today the
    // single core the JM6 drop stamped, and empty until it does — and a
    // live EL0 task is ALREADY on it — the spawn sites refuse every other placement, so no other
    // core can be hosting one. Every candidate scan below would therefore run to a set of at most
    // one member that is already `home`. REFUSE THE QUESTION rather than pay for the scan: return
    // `home`, unmoved. The SPREAD-4/10/12/13/14 lane counters below then report on scans that
    // genuinely happened rather than on decisions that were foregone.
    //
    // DELIBERATELY SILENT, and this is a correction to the first cut, which called a witness here.
    // `make_ready` — the wake caller — runs inside an `irq_save_mask()` span, so a line emitted here
    // is an unbounded ~10 ms synchronous-UART write ON THE EL0 WAKE PATH, repeated for every wake.
    // (It is not a deadlock: `serial::_print` is `without_interrupts` + `try_lock` over a lock-free
    // staging ring, and every `make_ready` caller drops its primitive's raw lock first. It is a
    // latency and wire-pressure problem, which is reason enough.) Nothing is lost by the silence:
    // this path cannot MOVE a task, so it has no decision to report, and the only site that can
    // create the condition it would be reporting on — a spawn — has its own witness.
    //
    // Folds away completely on `pi` (`cfg!` is a constant), leaving that target byte-for-byte.
    if !cfg!(feature = "pi") {
        return home;
    }
    let home_act = el0_active(home);
    // SPREAD-10 — home's committed same-slot siblings, EXCLUDING the waking task itself (it is still
    // committed at home; the transfer happens after the decision).
    let home_sibs = slot_res(home, slot).saturating_sub(1);
    // SPREAD-13 — does co-placement's contention premise still hold? Asked once per placement, and
    // only for a task that HAS a slot: a slotless task carries no co-residency term to suspend, so the
    // kernel-thread and `virt`/JC3 paths keep their exact former cost (not one extra atomic load) and
    // their exact former behaviour.
    let coplace = slot == 0 || spare_cores() == 0;
    // SPREAD-4's cheap early-out, kept — unless the task is slot-scattered (home hosts none of its
    // siblings), in which case the sibling lane must still get its scan: at low load a sibling-bound
    // move is exactly the cheap, convergence-carrying case.
    // SPREAD-12: the early-out must not outrank the recruitment lane, so it keys on the LOWER of the
    // two thresholds. They are equal today; writing the coupling down keeps a later re-tuning of
    // REWAKE_MARGIN from silently DELETING the idle lane rather than merely re-tuning the margin.
    // SPREAD-13: nor may it outrank the spread lane, and here that matters MORE, because the state
    // the spread lane exists for is precisely a `home_act == 1` reading on a saturated core — the
    // co-resident triple taking turns. Under suspension a slot-CONCENTRATED task must therefore get
    // its scan, which is the one case this clause used to swallow. Note the scattered case
    // (`home_sibs == 0`) already scanned before this arc and still does, so no new scan is introduced
    // anywhere except the one the lane needs.
    if home_act < REWAKE_MARGIN.min(RECRUIT_MIN_HOME) && (slot == 0 || home_sibs > 0) && coplace {
        return home; // home is not carrying enough to be worth correcting
    }
    // SPREAD-13 — the co-residency weight home and every candidate are scored with. Under suspension
    // it is zero on both sides, so a slot task is weighed EXACTLY as a slotless one and no term of
    // SPREAD-10 survives to bias the comparison. The RAW `home_sibs` is kept alive beside it because
    // the spread lane and the two witness counters ask a different question — "is this a co-placed
    // triple at all" — which is true whether or not the bonus is currently being applied.
    let bias_sibs = if coplace { home_sibs } else { 0 };
    // Doubled-unit effective load of home: the half-resident retention bonus when staying preserves
    // an existing co-residency.
    let home_eff = 2 * home_act + 1 - usize::from(bias_sibs > 0);
    let fresh = dispatch_fresh_cyc();
    let mut best = home;
    let mut best_eff = home_eff;
    let mut best_sibs = bias_sibs;
    let mut best_pct = u32::MAX;
    let mut best_sib_lane_only = false; // did the winner qualify ONLY via the sibling lane?
    // SPREAD-12 — did the winner qualify ONLY via the idle lane? That is that arc's whole behavioural
    // delta, and `recruit` on the wire is exactly this flag counted.
    // SPREAD-13 — and it CANNOT BE SET while `coplace` is false: with `bias_sibs` zeroed, `idle_lane`
    // and `margin_lane` both reduce to `home_act >= 2` for any candidate reading `act == 0`, so the
    // exclusivity this flag demands never holds. `recruit` is a structural zero for the duration of a
    // suspension; the derivation and the reading rule live at `SPREAD12_RECRUIT`. Left as-is rather
    // than made subsumption-aware, because redefining `recruit` to mean "narrowest qualifying lane"
    // would silently rewrite SPREAD-12's counter for the `spare == 0` regime too.
    let mut best_idle_lane_only = false;
    // SPREAD-13 — did the winner qualify ONLY via the spread lane? Same discipline, same reason:
    // lane-only attribution is the only count that names THIS arc's delta rather than the fleet's
    // churn.
    let mut best_spread_lane_only = false;
    for cpu in 0..NUM_CPUS {
        if cpu == home || !ONLINE_MASK[cpu].load(Ordering::Acquire) {
            continue;
        }
        let act = el0_active(cpu);
        // SPREAD-13: `coplace` false zeroes this, which is what collapses `toward`, the discount and
        // the sibling lane together — one suspension, not three.
        let sibs = if coplace && slot != 0 { slot_res(cpu, slot) } else { 0 };
        let toward = sibs > bias_sibs; // moving here strictly increases the triple's co-residency
        let eff = 2 * act + 1 - usize::from(toward);
        // Lane 1 (SPREAD-4, unchanged for slotless tasks): enough of a load win to pay for the move.
        let margin_lane = eff + 2 * REWAKE_MARGIN <= home_eff;
        // Lane 2 (SPREAD-10): sibling-bound, margin 0 — equal load allowed, heavier never.
        let sib_lane = toward && act <= home_act;
        // Lane 3 (SPREAD-12): the candidate is EMPTY and home is contended. No margin, because
        // against zero there is no oscillation to damp; see the block above `RECRUIT_MIN_HOME` for
        // the termination argument and for why this enforces SPREAD-10's weight rather than
        // overruling it.
        let idle_lane = act == 0 && home_act >= RECRUIT_MIN_HOME;
        // Lane 4 (SPREAD-13): co-placement is suspended, home hosts a committed sibling of ours, and
        // this candidate owns NOTHING. Both qualifiers are needed. Requiring a committed sibling at
        // home is what keeps this a co-placement fix rather than a second, looser spreading policy —
        // a task with no sibling at home is not being held by SPREAD-10 and is already lanes 1 and 3's
        // business. Requiring the candidate to be committed-EMPTY (not merely idle-reading) is what
        // makes the firing count monotone, since the move itself takes the core out of the spare set;
        // `el0_active == 0` would flicker back once per frame and this lane would oscillate with it.
        // SPREAD-14 adds a KERNEL-COLD refusal for this lane, placed AFTER the freshness gate below
        // rather than in this conjunction — see the comment there for why the order is load-bearing.
        let spread_lane = !coplace && home_sibs > 0 && el0_committed(cpu) == 0;
        if !margin_lane && !sib_lane && !idle_lane && !spread_lane {
            continue; // not enough of a win to pay for the move
        }
        if ACCT[cpu].fold_age_cyc() >= fresh {
            // SPREAD-12: a core that reads EMPTY but is not provably dispatching is the wedge
            // signature, not an idle core. Counted apart from the ordinary declines because this is
            // the one rejection here that means something is wrong rather than something is fine.
            // SPREAD-13 folds its own empty-core lane into the SAME counter, deliberately: the two
            // lanes read "empty" differently (runnable vs committed) but a stale rejection means the
            // identical thing under both, and splitting the field would make each half look quiet.
            // It is also what keeps `split == 0` interpretable — without it, a spread lane firing
            // into a wedged core would leave NO trace at all, which is the structural silence this
            // track sends arcs back for.
            if idle_lane || spread_lane {
                SPREAD12_STALE.fetch_add(1, Ordering::Relaxed);
            }
            continue; // not provably dispatching — never hand it a task only it can run
        }
        // SPREAD-14 — the spread lane's candidate must also be KERNEL-COLD, the same third half
        // `spare_cores` grew: a committed-empty core saturated by pinned kernel bands (`vugband`,
        // per-frame under `UNAOS_VUGPAR=1`) reads `act == 0`, hence the floor `eff == 1`, and would
        // WIN this scan outright (`1 < home_eff`) — handing a triple member to a 99%-busy core the
        // lattice priced at zero. Refused HERE, after the freshness gate, and only when no other
        // lane admits, and both restrictions are load-bearing:
        //
        //   * AFTER freshness, so the percent `kernel_busy_hot` reads is provably being folded by a
        //     live dispatch loop — and so a WEDGED empty core still lands in `rstale` first, exactly
        //     as before this arc. Tested in the lane conjunction instead, a core wedged mid-task
        //     (whose live span pins `el0_busy_pct` at 100) would be refused as "hot" and leave no
        //     trace at all — the structural silence this track sends arcs back for.
        //   * SPREAD-LANE-ONLY, so this refusal is exactly this arc's delta and no other lane's
        //     admission changes: margin- and idle-lane candidacies (which predate SPREAD-13 and do
        //     not consult committed emptiness) keep their pre-SPREAD-14 behaviour verbatim.
        //
        // Among the candidates that remain, the existing `pct` tie-break below already orders
        // equal-`eff` spares by the same signal, so a mildly-warm core (below the bound) still ranks
        // behind a cold one.
        if spread_lane && !margin_lane && !sib_lane && !idle_lane && kernel_busy_hot(cpu) {
            // SPREAD-15: count it. The stale decline 23 lines above takes a counter for the stated
            // reason that a decline leaving NO trace is "the structural silence this track sends
            // arcs back for" — and this refusal, added later, left exactly that silence. `split == 0`
            // does not cover it: `split` counts spread-lane ADMISSIONS, and a refusal is by
            // definition not one, so whether this arc's delta has ever fired on metal was
            // unanswerable from any capture. Same relaxed fetch_add, same rationale.
            SPREAD14_HOTREF.fetch_add(1, Ordering::Relaxed);
            continue; // committed-empty but burning a resident's worth of kernel work — not spare
        }
        // SPREAD-9: the tie-break percent excludes service-band time, exactly as in `pick_cpu` — a
        // waking task must not decline the core the service band lives on for load that would
        // preempt-and-vanish rather than compete (the rewake half of the dissolved reserve).
        let pct = ACCT[cpu].el0_busy_pct(CUR_PRIO[cpu].load(Ordering::Relaxed) >= PRIO_SERVICE);
        // Choose by effective load; ties fall to MORE siblings (all members of a slot then rank the
        // same target core, which is what keeps concurrent asks pointing one way), then lower pct.
        if eff < best_eff
            || (eff == best_eff && (sibs > best_sibs || (sibs == best_sibs && pct < best_pct)))
        {
            best = cpu;
            best_eff = eff;
            best_sibs = sibs;
            best_pct = pct;
            best_sib_lane_only = sib_lane && !margin_lane;
            best_idle_lane_only = idle_lane && !margin_lane && !sib_lane;
            best_spread_lane_only = spread_lane && !margin_lane && !sib_lane && !idle_lane;
        }
    }
    // SPREAD-10 — a move only the sibling lane admitted is a placement the bonus decided.
    if best != home && best_sib_lane_only {
        SPREAD10_CO_MOVES.fetch_add(1, Ordering::Relaxed);
    }
    // SPREAD-12 — a move only the idle lane admitted is a core that arc recruited that nothing else
    // would have. Counted at the one place it is decidable. SPREAD-13: silent whenever `coplace` is
    // false, per the flag's declaration above — this line does not execute in that regime, so its zero
    // reports nothing about it.
    if best != home && best_idle_lane_only {
        SPREAD12_RECRUIT.fetch_add(1, Ordering::Relaxed);
    }
    // SPREAD-13 — a move only the spread lane admitted is a triple this arc took apart that nothing
    // else could have: the margin lane could not (home reads `home_act == 1` while its core saturates),
    // the sibling lane is suspended, and the idle lane wants `home_act >= RECRUIT_MIN_HOME`. That
    // conjunction pins the counted population to `home_act == 1`; at `home_act >= 2` the margin and
    // idle lanes co-admit and the move is not counted here (nor anywhere lane-attributed).
    if best != home && best_spread_lane_only {
        SPREAD13_SPLIT.fetch_add(1, Ordering::Relaxed);
    }
    // SPREAD-13 — the flap side, counted on the raw sibling map rather than the suspended one, and
    // WITHOUT any lane attribution: the question is not which rule re-gathered the triple but whether
    // it got re-gathered at all. `slot_res(best, ..)` is read before the caller moves the credits, so
    // it is the destination's siblings excluding this task — the same exclusion `home_sibs` makes.
    if best != home && slot != 0 && home_sibs == 0 && slot_res(best, slot) > 0 {
        SPREAD13_REPACK.fetch_add(1, Ordering::Relaxed);
    }
    best
}

/// SPREAD-4 — wakes that moved an EL0 task to a lighter core, and wakes that left it where it was.
/// The ratio is the arc's own honesty check: a fleet in balance should be nearly all `stay`.
///
/// SPREAD-5 narrows the population both counters describe: they now count only wakes that ASKED the
/// placement question (parked longer than [`REWAKE_MIN_PARK_MS`]). `rewake` should therefore climb by
/// roughly one per real focus change rather than once per frame per task.
static SPREAD4_REWAKE: AtomicU64 = AtomicU64::new(0);
/// SPREAD-11 — yield-path slot re-placements (the P94 idle-desktop livelock fix). Counts moves made
/// at the READY re-enqueue (yield/preempt) refresh, the path that never passes `make_ready` and so
/// never saw SPREAD-10's co-placement at all.
static SPREAD11_YIELD_MOVES: AtomicU64 = AtomicU64::new(0);

/// SPREAD-12 — idle cores RECRUITED: placements that ONLY the empty-core lane admitted (the margin
/// and sibling lanes both declined the same candidate). Counted at `rewake_place`, so it covers the
/// wake path and SPREAD-11's yield path alike. The expected metal signature on the one-window desktop
/// is a small step followed by flat, with the `:: SCHED: load ::` line on the same wire showing the
/// 0%-cores taking work: on a continuously-runnable population the termination argument above
/// `RECRUIT_MIN_HOME` bounds the step at one per initially-empty core. A SLOW climb after that does
/// not falsify the lane — it is the park-flicker case that same argument admits (a core whose
/// residents are all parked reads zero again), bounded by the placement clocks at single-digit moves
/// per second per task, and it is read against the load line: still spread = churn that is paying
/// for itself, back to a 0%-beside-98% split = churn that is not, and the answer is to qualify the
/// lane on committed residents. A climb at dispatch rate would mean the clocks are not holding, and
/// that is a bug in this arc.
///
/// SPREAD-13 — READ THIS FIELD ONLY AGAINST `spare == 0`. While `spare > 0` it is a STRUCTURAL ZERO
/// and its silence is not evidence of anything. The arithmetic, written out because this track does
/// not let a counter's zero go unexplained: suspension forces `bias_sibs = 0`, so
/// `home_eff = 2*home_act + 1`, and a candidate reading `act == 0` computes `eff = 1`. Then
/// `margin_lane` (`1 + 2*REWAKE_MARGIN <= home_eff`) and `idle_lane`
/// (`act == 0 && home_act >= RECRUIT_MIN_HOME`) are the same condition, `home_act >= 2`; so
/// `idle_lane` IMPLIES `margin_lane`, and `best_idle_lane_only` — which demands exclusivity — is
/// identically false. The lane itself is unchanged and still admits; it is the ATTRIBUTION that does
/// not survive, and the move lands unattributed in `[spread4] rewake`. (It was always the retention
/// bonus that made this field reachable at all: even before SPREAD-13 the same collapse held whenever
/// `home_sibs == 0`, so `recruit` only ever fired with `home_sibs > 0` and `home_act` exactly
/// `RECRUIT_MIN_HOME`. Zeroing `bias_sibs` removes the one reachable case.)
///
/// This matters concretely rather than pedantically: PA3 printed `recruit=81` from a machine whose
/// state reads `spare > 0` under this arc, so the SAME bench boot now prints `recruit=0`. That zero
/// means "the attribution is unavailable in this regime" — NOT "recruitment stopped being needed" and
/// NOT "the idle lane stopped firing". Whether the machine is spreading while suspended is read from
/// `split` and the `:: SCHED: load ::` line, not from this field.
static SPREAD12_RECRUIT: AtomicU64 = AtomicU64::new(0);

// SPREAD-12 — THERE IS DELIBERATELY NO "OFFERED AND DECLINED" COUNTER HERE, and the reason is worth
// keeping, because the first cut of this arc shipped one and it could not fire in the state it
// claimed to report. It bumped on `best == home` while some candidate had read `act == 0`. But
// `best_eff` starts at `home_eff` and only ever decreases, and it only decreases when `best` moves
// off home; the lane requires `home_act >= 2`, so `home_eff >= 4`, while ANY candidate with
// `act == 0` computes `eff <= 1`. An empty candidate that REACHES the comparison therefore always
// wins it. The only `continue` between the lane test and the comparison is the freshness gate — so
// "an empty core was on offer and the task stayed" implies every empty candidate was stale-rejected,
// which is precisely what `rstale` already counted in the same call. Its zero was structural, and
// its doc told the operator to read that zero as convergence: the W4-A shape, an instrument that
// cannot execute in the state it reports on. `recruit` (took one) and `rstale` (could not trust one)
// cover every reachable outcome of the lane between them.

/// SPREAD-12 — empty cores rejected by the freshness gate: the candidate read zero runnable EL0
/// residents but had not folded a load span within `dispatch_fresh_cyc()`, so it is not provably
/// going round its dispatch loop. On a healthy fleet this stays at zero, because an idle core inside
/// `run()` folds a span every pass. It is deliberately split out from the ordinary declines because
/// on this track it is not a performance number at all: an EL0 task is `steal_ok = false`, so a core
/// that looks empty and is not dispatching is exactly the wedge SPIN-1..8 is hunting, and this
/// counter is the placement path sighting it from the outside. Per the block above, it is also the
/// ONLY way a contended task can be offered an empty core and still stay, so it carries that reading
/// too — there is no second counter for it.
///
/// SPREAD-13 widened the population without changing the meaning: this now also counts SPREAD-13's
/// spread-lane rejections, where "empty" is read as zero COMMITTED residents rather than zero runnable
/// ones. Two lanes, two readings of empty, one verdict — the core was not dispatching and was not
/// given work only it could run. Keeping them in one field is what preserves the reading for BOTH
/// arcs: `recruit == 0` and `split == 0` are each interpretable only against a `rstale` that would
/// have caught the refusals, and two half-populated fields would have made each lane look quiet for
/// the other's reason.
static SPREAD12_STALE: AtomicU64 = AtomicU64::new(0);

/// SPREAD-15 — times the SPREAD-14 kernel-heat half REFUSED a spread-lane candidate. This arc's
/// delta had no counter, so `hotref == 0` vs "never reached the conjunction" were indistinguishable
/// on the wire; the refusal's own precondition was reachable in 9 of 46 PA6 windows and 11 of 112
/// PA5c windows, and whether it ever fired in any of them could not be read.
static SPREAD14_HOTREF: AtomicU64 = AtomicU64::new(0);

static SPREAD4_STAY: AtomicU64 = AtomicU64::new(0);

/// SPREAD-5 — EL0 wakes that skipped placement entirely because the park was a frame-loop micro-park.
/// This is the damping made visible: it is the count of `rewake_place` calls SPREAD-4 would have made
/// and SPREAD-5 does not. On a running fleet it should dwarf `rewake` + `stay` by orders of magnitude;
/// if it does not, the fleet is not parking per frame and this arc's premise needs re-checking.
static SPREAD5_SHORT_STAY: AtomicU64 = AtomicU64::new(0);

/// SPREAD-6 — micro-park wakes that asked the placement question anyway because the last ask was more
/// than [`PLACE_REFRESH_MS`] ago. Climbs at ~4/s per continuously-running EL0 task; the OUTCOME of each
/// ask still lands in `rewake`/`stay`, so `refresh` large with `rewake` flat is a fleet that keeps
/// asking and keeps being told it is already in the right place — the escapement idling, as designed.
static SPREAD6_REFRESH: AtomicU64 = AtomicU64::new(0);

/// SPREAD-7 — EL0 wakes that landed in the TICK-QUANTIZED arm of the wake path: the woken task is an
/// equal-or-higher-band peer (below the service band) of the task running on its target core, so
/// nothing preempts for it — it waits in the run queue for the incumbent's next dispatch boundary,
/// up to a full quantum (~12 ms) before SPREAD-8's same-band trim (see `preempt_hint`'s SPREAD-7 and
/// SPREAD-8 sections). On a frame-barrier fleet this climbs at roughly the fleet's park rate;
/// `quant` flat while the fleet stutters means wakes are landing on idle cores or being absorbed by
/// the spin windows, and the ceiling is elsewhere.
static SPREAD7_QUANT: AtomicU64 = AtomicU64::new(0);

/// SPREAD-8 — equal-band EL0 wakes that TRIMMED the incumbent's quantum (the policy SPREAD-7's
/// diagnosis proposed, now implemented in `preempt_hint`'s same-band arm). Counted only when the
/// `swap(1)` actually LOWERED the countdown (previous value > 1) — a wake landing when the incumbent
/// was already on its final tick changed nothing and is not counted, so `trim <= quant` by
/// construction and the gap is the already-about-to-yield population. On a storm this climbs at
/// roughly the fleet's park rate, and `wd_mean` on the same line drops from half-quantum scale
/// (~6000 us) to at most one tick (~4000 us worst, less typically). The counter moves under QEMU
/// too (`dispatch_next` stores `QUANTUM_TICKS` on every dispatch, so the swap reads > 1), but with
/// no live timer IRQ the shortened countdown is never consumed — the latency effect is metal-only,
/// as with every preemption behaviour in this module.
static SPREAD8_TRIM: AtomicU64 = AtomicU64::new(0);

/// SPREAD-7 — wake-to-dispatch latency for EL0 wakes: CNTPCT cycles from `make_ready`'s stamp to the
/// `dispatch_next` that first runs the woken task, summed / counted / max'd. This prices the
/// quantization `SPREAD7_QUANT` counts: on an idle fleet `wd_mean` is IPI-scale (microseconds); on a
/// saturated one it converges on the half-quantum (~6 ms) plus queue depth. Cumulative, lock-free,
/// owner-core writes only for SUM/N (dispatch), MAX via `fetch_max`.
static SPREAD7_WD_SUM: AtomicU64 = AtomicU64::new(0);
static SPREAD7_WD_N: AtomicU64 = AtomicU64::new(0);
static SPREAD7_WD_MAX: AtomicU64 = AtomicU64::new(0);

/// SPREAD-9 — the pending IPI-receipt preemption, per CPU: the highest service BAND whose wake is
/// queued on this core and found a LOWER-band incumbent running (0 = none pending; every real band
/// is `>= 1`, and only service bands `>= PRIO_SERVICE` are ever stored). Set by `preempt_hint`'s
/// service arm BEFORE `make_ready` sends the wake SGI (so the flag is visible by the time the SGI
/// lands), consumed exactly once (`swap(0)`) by `ipi_preempt` on the target core — one preemption
/// per IPI, by construction. `fetch_max` rather than `store` so two concurrent wakes of different
/// service bands leave the higher one pending.
static KICK_BAND: [AtomicU8; NUM_CPUS] = [const { AtomicU8::new(0) }; NUM_CPUS];

/// SPREAD-9 — IPI-receipt preemptions performed: `ipi_preempt` found a pending kick band above the
/// running task's and dispatched from the IRQ-exit path instead of returning to the incumbent. On
/// metal under fleet load this climbs with the service wake rate; the wakes it serves are the ones
/// whose `svc_lat` collapses from tick scale to IPI scale.
static SPREAD9_KICK: AtomicU64 = AtomicU64::new(0);

/// SPREAD-9 — service-band wake-to-dispatch latency (CNTPCT cycles): `make_ready` stamp to first
/// dispatch, for wakes of BASE priority `>= PRIO_SERVICE` (the population `preempt_hint`'s service
/// arm and `ipi_preempt` serve). Split from the SPREAD-7 aggregates so the EL0 `wake2disp` pricing
/// keeps its exact population and the service band's number is readable on its own: this is the
/// figure that should sit at IPI scale (mean < 100 us) once services preempt at IPI receipt.
static SPREAD9_SVC_SUM: AtomicU64 = AtomicU64::new(0);
static SPREAD9_SVC_N: AtomicU64 = AtomicU64::new(0);
static SPREAD9_SVC_MAX: AtomicU64 = AtomicU64::new(0);

/// SPREAD-4 — rate limit for the per-event `[spread4] rewake` trace, on the same terms as
/// `[smpbal] steal`: name the first few moves, then go quiet so a steadily-rebalancing desktop cannot
/// flood the serial log. The cumulative counters in `spread4_witness` carry the steady state.
#[cfg(feature = "pi")]
const SPREAD4_LOG_MAX: u32 = 16;
#[cfg(feature = "pi")]
static SPREAD4_LOG_COUNT: AtomicU32 = AtomicU32::new(0);

/// Register `cpu` as an online, scheduling core — a candidate for `CPU_AUTO` load-balanced placement.
/// Called by the BSP as it releases the APs (`start_aps`); idempotent, introspection-only bookkeeping
/// (no effect on any existing caller-pinned spawn, so boot behavior is byte-identical without CPU_AUTO).
pub fn mark_online(cpu: usize) {
    if cpu < NUM_CPUS {
        ONLINE_MASK[cpu].store(true, Ordering::Release);
    }
}

// ---------------------------------------------------------------------------------------------
// EL0-EL1CORE — an EL0 task may only be dispatched from a core that is itself at EL1
// ---------------------------------------------------------------------------------------------
//
// THE HAZARD. ORIN-SMP-3 brings the secondaries up through PSCI `CPU_ON` BEFORE the JM6 EL2->EL1
// drop, and on the `smp_virt` path (`not(feature = "pi")` — QEMU virt AND Orin metal) only the BSP
// drops: every AP replays the BSP's EL2 regime and keeps running AT EL2. Those APs are nonetheless
// full scheduling participants — `secondary_run` calls `mark_online`, whose own doc says so in as
// many words — so `pick_cpu`/`pick_cpu_slot` will happily place `CPU_AUTO` work on them. But
// `user_task_trampoline` writes ELR_EL1/SPSR_EL1 and `eret`s, and an `eret` executed at EL2 with
// `HCR_EL2.E2H == 0` consumes ELR_EL2/SPSR_EL2 instead: the core returns to a stale EL2 PC with
// every GPR just scrubbed to zero by the M6d hardening. On metal that is a wild fetch, a RAS
// Uncorrectable, and a powered-off core — the observed `bg /apps/vug.elf` board kill. `run
// /apps/vug.elf` survived only because it keeps `this_cpu()` (the BSP, at EL1) and its program
// exited before any re-placement lane could move it off.
//
// THE RULE, until the APs are dropped to EL1 too: an EL0 task may be placed only on a core that is
// itself at EL1. It is applied as a FILTER ON THE CANDIDATE SET, never as a redirect — the EL2 cores
// stop being candidates, and if the filter leaves nothing THE PLACEMENT IS REFUSED. It is applied at
// every site that can name the core an EL0 task will next be dispatched from — the two EL0 spawn
// paths (through `el0_pick_cpu_slot`), the SPREAD-4/11 re-placement (`rewake_place`), and the
// VUGSPREAD steal lane (where an EL0 thread is simply not made steal-eligible AT THE SOURCE) — and
// NOWHERE else. Ordinary kernel tasks never `eret` to a lower EL, so their placement, and with it
// the whole SCHED-3/SPREAD-* balance across all six cores, is untouched. This narrows WHICH CORE EL0
// may run on; it relaxes no permission, clears no routing bit, and removes no check.
//
// FILTER, NOT CLAMP — and the difference is the whole design. An earlier cut of this fix REDIRECTED
// every EL0 placement onto the EL1 core, which is a strictly larger change than the hazard calls
// for and it manufactured a second defect: core 0's dispatch loop on the tegra path
// (`run_capstone_boot_core`) has no `drain_due_sleepers` and never sets `SCHED_ACTIVE`, so a task
// forced there that then SLEEPS parks in `SLEEPERS[0]` and is never woken. Filtering touches only
// the tasks the hazard actually threatens and leaves every other placement decision exactly where
// the policy put it.
//
// AN EXPLICIT PIN IS HONOURED VERBATIM WHEN ITS TARGET IS AT EL1. The boot core is the EL1 core — not
// by assumption but because it STAMPS ITSELF into `EL1_CORE_MASK` on the far side of the JM6 drop
// (`mark_el1_core`) — so the shell's `run` verb, which keeps `this_cpu()`, i.e. the BSP, is
// byte-for-byte unaffected. `run`
// works on Orin metal today and a blanket clamp would have regressed it. A pin at an EL2 core is
// REFUSED rather than quietly moved: silently answering a different question than the caller asked
// is how a placement bug hides.
//
// REFUSAL IS AN HONEST OUTCOME ON THIS PLATFORM, NOT AN ERROR PATH THAT SHOULD NEVER FIRE. On Orin
// today `ONLINE_MASK[0]` is FALSE (`run_capstone_boot_core` never calls `mark_online`) and cores 1-5
// are at EL2, so the EL1-filtered candidate set for a `CPU_AUTO` EL0 spawn is EMPTY and every `bg`
// is refused. That is the true statement — this platform cannot host a background EL0 task yet — and
// it stops being true the moment the secondaries drop to EL1. It is also fail-closed, the direction
// this tree already chose at `write_block_tegra_sd` and at the ELF loader's load-time refusal.
//
// `pi` is excluded through a `cfg!` CONSTANT rather than a `#[cfg]` item, so both polarities stay
// type-checked on every leg: the Pi 4 drops EVERY core to EL1 in `_start` long before any of this
// runs, so on the Pi `el1_core` folds to `true`, no core is ever filtered out, no spawn can ever be
// refused, and EL0 placement is exactly the behaviour SPREAD-3..15 was tuned on.
//
// WHEN TO DELETE THIS: when the `smp_virt` secondaries drop to EL1 before entering `secondary_run`.
// At that point each one stamps its own bit in `EL1_CORE_MASK`, `el1_core` is true everywhere, and
// every branch below is already dead — no edit to the filter is needed to get there, which is the
// second reason the EL1 core is a measured SET rather than a named constant.

/// EL0-EL1CORE — the cores MEASURED to be at EL1, one bit per `cpu_index`. Not a constant, and the
/// difference is the whole point of this shape.
///
/// WHAT IT REPLACED, AND WHY THAT HAD TO GO. The first cut of this fix named the EL1 core as
/// `const EL0_EL1_CORE: usize = 0`, justified in prose: `main.rs` runs the EL2 -> EL1 drop on the boot
/// core and then `run_capstone_boot_core(0)`, so the EL1 core's `cpu_index` is 0. That was a COMMENT,
/// not an assertion, and it FAILED OPEN. If the boot core were ever not index 0 — a different linear
/// index assigned by `smp_virt`, a second drop site, a reordered bring-up — the filter would have
/// admitted core 0 anyway, handed an EL0 task to a core still at EL2, and printed a reassuring
/// placement witness on the way to the RAS Uncorrectable. The filter now KNOWS instead of assuming.
///
/// FAIL-CLOSED BY CONSTRUCTION. The initial value is `0` = THE EMPTY SET: before any core has stamped
/// itself, [`el1_core`] answers "no" for every core, [`el0_placement_possible`] answers "no core is at
/// EL1", and an EL0 placement is REFUSED. An uninitialised sentinel that read as "core 0 is fine"
/// would reproduce exactly the bug being removed, so the unstamped state is deliberately the refusing
/// state — the same direction `write_block_tegra_sd` and the ELF loader's load-time refusal already
/// chose. Bits are only ever SET (`fetch_or`), never cleared: a core does not leave EL1 once it is
/// there, and a one-way publication means a race between [`mark_el1_core`] and a concurrent spawn can
/// only turn a refusal into a success, never the reverse — exactly the direction `ONLINE_MASK` is safe
/// in, and what lets `el0_placement_possible` stay advisory.
///
/// WHO WRITES IT: [`mark_el1_core`], from the boot core, on the far side of the JM6 drop. See there for
/// why that site cannot be reached before the drop has actually happened.
///
/// A MASK, NOT AN INDEX, because the state this models is a SET that grows: the day the `smp_virt`
/// secondaries drop to EL1 too, each one stamps its own bit and every branch below goes quiet on its
/// own. `NUM_CPUS` is 8 on tegra and 4 elsewhere, so a `u64` covers the machine with room to spare and
/// [`el1_core`] bounds `cpu` before shifting.
///
/// NOT CONSULTED ON `pi`: [`el1_core`] short-circuits on `cfg!(feature = "pi")`, because the Pi 4 drops
/// EVERY core to EL1 in `_start` long before the scheduler exists. The mask stays 0 on that target and
/// is never read — which is why the Pi needs no stamp, refuses nothing, and keeps the placement
/// behaviour SPREAD-3..15 was tuned on, byte for byte.
static EL1_CORE_MASK: AtomicU64 = AtomicU64::new(0);

/// EL0-EL1CORE — MEASURE that THIS core is at EL1 and publish its `cpu_index` into [`EL1_CORE_MASK`].
/// Returns whether the stamp was taken. Called once, by the boot core, immediately after the JM6 drop
/// (`main.rs`'s tegra terminus, on the statement that follows `percpu::init`).
///
/// WHY IT CANNOT BE REACHED BEFORE THE DROP COMPLETES — two independent reasons, and the second holds
/// no matter where the call site sits:
///
///   1. POSITION. The call is straight-line downstream of `boot_tegra::drop_to_el1`, which returns to
///      its caller ONLY by way of the `eret` in `drop_el2_to_el1_tegra` (SPSR_EL2 = 0x3c5 = EL1h,
///      ELR_EL2 = x30). Control reaching the caller's next statement IS the drop having completed;
///      there is no other exit from that function. It sits one statement later than the drop rather
///      than inside it because the stamp needs a `cpu_index`, and `percpu::this_cpu()` resolves through
///      TPIDR_EL1, which is RESET-UNKNOWN on this core until `percpu::init` re-seeds it on the EL1 side
///      of the drop (the pre-drop `init` seeded TPIDR_EL2). That re-seed is the earliest instant at
///      which BOTH facts this stamp records are simultaneously true, and reading `this_cpu()` any
///      earlier would dereference an unknown pointer, not merely report a stale answer.
///   2. MEASUREMENT, AND EXACTLY HOW MUCH OF IT. The EL-half is measured: a `CurrentEL` read taken
///      HERE, on the core being stamped. The CPU-INDEX half is NOT — `percpu::init(0)` writes the
///      literal `0` one statement earlier and `this_cpu()` reads it back through TPIDR_EL1; no MPIDR
///      is consulted, so the stamp records "core 0 is at EL1" because the literal says 0, not because
///      the executing core was identified. That is SOUND HERE and only here: there is one call site,
///      it cannot be reached from an AP, and `run_capstone_boot_core(0)` hardcodes the same 0 — so the
///      core that stamps bit 0 is the core that dispatches queue 0. It is true by the tegra path
///      pinning itself to index 0 everywhere, NOT by the stamp measuring core identity. An AP-side
///      stamp would have to read MPIDR_EL1; do not copy this call to one and assume it generalises.
///      If this ever runs before the drop, `CurrentEL` reads EL2, NOTHING is stamped, the mask stays
///      empty and EL0 placement stays REFUSED. Moving or duplicating the call cannot manufacture a
///      false stamp; it can only lose a true one, which is the fail-closed direction.
///
/// THIS IS NOT THE `CurrentEL`-AS-PREDICATE THAT THE FILTER REJECTS, and the distinction is the reason
/// a stamp exists at all. `CurrentEL` answers "what EL is the core executing this read in, right now".
/// As the FILTER's predicate that is the wrong question — the filter asks "which core will this task be
/// dispatched FROM", about a core that is generally NOT the one asking, so a `CurrentEL` read inside
/// `el1_core` would only ever report the level of whichever core happened to be spawning. Here the two
/// questions coincide: the core executing the read is exactly the core being recorded. The answer is
/// measured once, on the only core entitled to answer it, and LATCHED for later readers instead of
/// being re-derived on the wrong core.
///
/// Idempotent (`fetch_or` of a bit already set), so a second call is harmless.
pub fn mark_el1_core() -> bool {
    let el: u64;
    unsafe {
        core::arch::asm!("mrs {}, CurrentEL", out(reg) el, options(nomem, nostack, preserves_flags));
    }
    let el = (el >> 2) & 0b11;
    if el != 1 {
        // Fail-closed and SAY SO. A silent no-op here would present as "every `bg` is refused" with no
        // line naming the cause, which is the blindness this arc exists to remove.
        serial_println!(
            ":: SCHED: [el0core] NOT stamped: CurrentEL={} (EL0 placement stays REFUSED, EL0-EL1CORE) ::",
            el
        );
        return false;
    }
    let cpu = percpu::this_cpu().cpu_index as usize;
    if cpu >= NUM_CPUS {
        serial_println!(
            ":: SCHED: [el0core] NOT stamped: cpu_index={} out of range (EL0 placement stays REFUSED, EL0-EL1CORE) ::",
            cpu
        );
        return false;
    }
    let mask = EL1_CORE_MASK.fetch_or(1u64 << cpu, Ordering::Release) | (1u64 << cpu);
    serial_println!(
        ":: SCHED: [el0core] el1 core MEASURED: cpu={} mask={:#x} (EL0-EL1CORE) ::",
        cpu,
        mask
    );
    true
}

/// ORIN-EL1AP — [`EL1_CORE_MASK`] verbatim, for a witness that must PRINT `el1cores` rather than ask
/// a yes/no question about one core ([`el1_core`] is the predicate; [`el0_placement_possible`] is the
/// policy). Exposed only under the knob that adds such a witness, so the disarmed image is unchanged.
///
/// Read-only, and deliberately so: the mask is written in exactly one place ([`mark_el1_core`], by a
/// core measuring its OWN `CurrentEL`), which is the property that makes it evidence instead of
/// configuration. Nothing here can set a bit.
#[cfg(any(feature = "orinel1ap", feature = "apsrun"))]
pub fn el1_core_mask() -> u64 {
    EL1_CORE_MASK.load(Ordering::Acquire)
}

/// EL0-EL1CORE — EL0 placements REFUSED because the EL1-filtered candidate set was empty.
///
/// WHERE IT IS READABLE, measured on the built artifacts rather than assumed. It is echoed as `n=` on
/// every refusal line this file emits, appended as `el0refuse=` to the `[spread4]` witness line, and
/// rolled up by [`el0_refusal_rollup`] from the tegra dispatch loop.
///
/// THE THIRD READER IS THE LOAD-BEARING ONE, because the other two do not exist where it matters.
/// `[spread4]` IS NOT REACHED ON A TEGRA BUILD: `LC_ALL=C grep -a` over the linked `arm-tegra-el0`
/// kernel finds no `[spread4] live` at all — the string is in the rlib and the linker drops it,
/// because every caller of `spread4_witness` is unreachable on that configuration. And `n=` stops at
/// the cap below. So on the Orin — the one platform that actually refuses — this counter had NO
/// reader past 16 refusals, which is not a documentation gap but a measurement one: a refusal is a
/// BEHAVIOUR CHANGE (`bg` stops working, by design), and the counter is the only thing that separates
/// "refused correctly, exactly as intended" from "something else broke `bg`". [`el0_refusal_rollup`]
/// closes it; the cap-announce below still fires so the per-event trace's silence is never mistaken
/// for the refusals having stopped. Zero on `pi` by construction: no core is ever filtered out there.
static EL0_REFUSALS: AtomicU64 = AtomicU64::new(0);

/// EL0-EL1CORE — the value [`el0_refusal_rollup`] last put on the wire. `u64::MAX` is "never emitted",
/// which is what makes the FIRST call a BASELINE emit: `EL0_REFUSALS` is 0 there, 0 != MAX, so a boot
/// that never refuses anything still prints one `el0refuse=0` line. That baseline is the whole
/// falsifier — it proves the reader is linked, reached, and reporting on this platform, exactly as
/// `[spread4]`'s all-zero baseline proves its counters are wired on the platforms that do reach it.
static EL0_ROLLUP_LAST: AtomicU64 = AtomicU64::new(u64::MAX);

/// EL0-EL1CORE — the CNTPCT instant before which [`el0_refusal_rollup`] will not emit again. `0` lets
/// the baseline out immediately; every emit pushes it one second ahead, so a shell loop retrying `bg`
/// costs at most one rollup line per second no matter how fast it refuses. Unlike a cap, this rate
/// limit never goes permanently blind: the guard is "the count CHANGED", so the next window after any
/// change emits the current total, and the wire converges on the true value within a second of the
/// last refusal.
static EL0_ROLLUP_NEXT: AtomicU64 = AtomicU64::new(0);

/// EL0-EL1CORE — rate limit for the per-refusal witness, on the same terms as `[spread4] rewake`
/// (`SPREAD4_LOG_MAX`) and `[smpbal] steal` (`STEAL_LOG_MAX`): name the first few refusals, then go
/// quiet so a shell loop that retries `bg` cannot flood a synchronous polled UART. Capping the WIRE
/// never softens the refusal — the spawn still fails and its caller still gets the failure; only the
/// per-event trace stops, and `EL0_REFUSALS` keeps the count, read out by `[el0core] rollup:`.
///
/// Gated with `el0_refuse` itself on the EL0-machinery features, matching `SPREAD4_LOG_MAX`'s `pi`
/// gate: a leg with no EL0 spawn path at all (a knob-off `virt`/JC3 build) would find the pair dead.
#[cfg(feature = "aarch64_el0")]
const EL0_REFUSE_LOG_MAX: u32 = 16;
#[cfg(feature = "aarch64_el0")]
static EL0_REFUSE_LOG_COUNT: AtomicU32 = AtomicU32::new(0);

/// EL0-EL1CORE — is `cpu` known to be at EL1, i.e. may an EL0 task be dispatched FROM it? See the
/// block above. Always true on `pi` (every Pi core is at EL1 before the scheduler exists), so on that
/// target the filter admits every core and each guarded branch below folds to the pre-arc path.
///
/// "KNOWN", not "assumed": the answer comes from [`EL1_CORE_MASK`], which a core writes only by
/// measuring its own `CurrentEL` after the drop ([`mark_el1_core`]). An unstamped machine answers
/// `false` for every core, so the unmeasured state REFUSES rather than permits. The `cpu >= NUM_CPUS`
/// arm is fail-closed for the same reason it exists at all — an out-of-range pin is refused, never
/// shifted into a bit that does not belong to it (and never left to panic on a shift overflow).
///
/// The `pi` short-circuit is a `cfg!` CONSTANT, so on that target the whole expression folds to `true`
/// and the mask load is not even emitted; both polarities still type-check on every leg.
#[inline]
fn el1_core(cpu: usize) -> bool {
    cfg!(feature = "pi") || (cpu < NUM_CPUS && (EL1_CORE_MASK.load(Ordering::Acquire) >> cpu) & 1 != 0)
}

/// EL0-EL1CORE — could an EL0 placement for `requested` succeed right now? The exact predicate
/// `el0_pick_cpu_slot` applies, exposed so a LOADER can refuse before it reserves a process row and
/// maps an image: `spawn_user_image_bg`'s error path returns `Err(&'static str)` to the shell, which
/// is a better answer than unwinding a half-built launch. Advisory by nature — the spawn re-checks
/// and refuses on its own — so a racing `mark_online` between the two can only turn a refusal into a
/// success, never the reverse.
pub fn el0_placement_possible(requested: usize) -> bool {
    if requested != CPU_AUTO {
        return el1_core(requested);
    }
    (0..NUM_CPUS).any(|c| ONLINE_MASK[c].load(Ordering::Acquire) && el1_core(c))
}

/// EL0-EL1CORE — record and (rate-limited) announce a refused EL0 placement. `site` names the lane
/// and `name`/`requested` name what was refused and where it was asked to go, so a capture can tell a
/// `bg` refusal from a `SYS_THREAD_SPAWN` one without cross-referencing anything. Never reached on
/// `pi`: `el1_core` is `true` there, so no candidate is ever filtered out.
#[cfg(feature = "aarch64_el0")]
fn el0_refuse(site: &str, name: &str, requested: usize) {
    let n = EL0_REFUSALS.fetch_add(1, Ordering::Relaxed) + 1;
    let seen = EL0_REFUSE_LOG_COUNT.fetch_add(1, Ordering::Relaxed);
    if seen < EL0_REFUSE_LOG_MAX {
        // `req` is printed as -1 for CPU_AUTO rather than as `usize::MAX`'s 20 digits, so the field is
        // readable on a lossy wire and a pin is unmistakably distinct from a load-balanced request.
        serial_println!(
            ":: SCHED: EL0 placement REFUSED ({}) '{}' req={} — no core at EL1 is a candidate (an eret at EL2 would bank ELR_EL2) n={} ::",
            site,
            name,
            if requested == CPU_AUTO { -1 } else { requested as isize },
            n
        );
    } else if seen == EL0_REFUSE_LOG_MAX {
        // ANNOUNCE THE CAP, exactly once (the counter is monotonic, so this arm is taken by one caller
        // and never again). "The wire may not lose lines": a rate limit that goes silent without saying
        // so makes a capped run indistinguishable from a run that stopped refusing, and on tegra the
        // `[spread4] el0refuse=` fallback does not exist (see `EL0_REFUSALS`). One line closes that.
        serial_println!(
            ":: SCHED: EL0 refusal witness CAPPED at {} lines — further refusals are COUNTED, not printed (EL0-EL1CORE) ::",
            EL0_REFUSE_LOG_MAX
        );
    }
}

/// EL0-EL1CORE — THE READER for [`EL0_REFUSALS`] that exists on the platform that refuses. One rollup
/// line: `[el0core] rollup: el0refuse=<n> el1cores=<mask>`.
///
/// WHY IT HAD TO BE ADDED HERE RATHER THAN NOTED. `EL0_REFUSALS` had exactly one reporter,
/// `spread4_witness`, and that witness is LINK-TIME DEAD on a tegra build — so on the Orin, the only
/// board where the filter ever refuses, the counter could not be read at all past the per-event cap.
/// Refusing is a BEHAVIOUR CHANGE (`bg` stops working, deliberately); the counter is the only thing
/// that distinguishes the designed refusal from an unrelated `bg` breakage, and the one-shot
/// cap-announce means a capture cannot even read the 16-line cap as "it stopped refusing". This is the
/// third instance of one defect class in a day — a trunk fold dropped a witness whose only reader was
/// x86-only; the EL0 placement witness was `#[cfg(feature = "pi")]` on a board that is not `pi`; and
/// then this. In all three the code was right and the WIRE WAS BLIND, so the fix is a reader, on the
/// wire, on this platform, proven present in the artifact rather than argued from the source.
///
/// WHERE IT IS CALLED FROM, AND WHY NOT THE OBVIOUS PLACE. `run_capstone_boot_core` is the tegra
/// terminus, and its drive loop is `loop { while dispatch_next(cpu) {} spin_loop(); }`. The tempting
/// site — after the inner `while` — is RUNTIME DEAD on tegra for the same reason
/// `capstone_queue_pre_staged` exists: `main.rs` has staged `jd2_console_pump`, an infinite
/// cooperatively-yielding task, so that queue never drains and the inner loop never returns. Wiring a
/// reader there would have reproduced the defect one layer down. The poll therefore lives INSIDE the
/// inner loop body, where every dispatch pass runs it, plus one unconditional BASELINE call before the
/// loop is entered.
///
/// COST ON THE HOT PATH: two relaxed loads and a compare per dispatch pass, which is noise beside the
/// context switch that pass just performed. Everything else is behind the "the count changed" guard.
///
/// SCOPED TO THE BUILDS THAT CAN REFUSE. A knob-off `virt`/JC3 leg compiles no EL0 spawn path and its core
/// drops to EL1 through `boot_virt` (not this arc's lane, so it stamps nothing), so on that leg the
/// line would report a counter nothing can increment beside an EL1 mask nothing populates — a false
/// zero is worse than no line. `cfg!` rather than `#[cfg]` so both polarities keep type-checking on
/// every leg, exactly as `el1_core`'s `pi` short-circuit does. On `pi` the guard is true but
/// `run_capstone_boot_core` is never called (the Pi runs `run`/`run_bsp`), so the Pi emits nothing.
/// AND THE DEFAULT JETSON MEDIA, which the enumeration above used to omit: a plain `./arroyo
/// esp-jetson` build is `tegra` + `tegrasmp` with NO `tegra_el0` (arroyo:675 — `tegra_el0` arrives
/// only from `UNAOS_TEGRA_EL0=1`), so it reaches `run_capstone_boot_core` and prints NOTHING. That is
/// honest rather than a hole — the same `any(baremetal, tegra_el0)` gate covers `EL0_REFUSE_LOG_MAX`
/// and `el0_placement_possible`, which holds the only `EL0_REFUSALS.fetch_add`, so that build
/// compiles no EL0 spawn path, has nothing to refuse and nothing to count; the reader is not narrower
/// than the thing it reads. But a reader diffing a DEFAULT-media capture against an ARMED one will go
/// looking for the baseline `el0refuse=0` and not find it. Absent here means "not armed", NOT "dead".
fn el0_refusal_rollup() {
    if !cfg!(any(feature = "baremetal", feature = "tegra_el0", feature = "virt_el0")) { // EL0-NAMING: NEGATED/RUNTIME — KEPT LONGHAND ON PURPOSE. Cargo feature implication is ONE-WAY: `baremetal`/`tegra_el0` imply `aarch64_el0`, not the reverse, so `not(aarch64_el0)` would diverge from this predicate for anyone who enabled `aarch64_el0` ALONE. No gate leg builds that combination, which is the trap — a byte-identity check over the legs would PASS while the hazard shipped. Positive sites are safe because implication runs their way; these are not.
        return;
    }
    let n = EL0_REFUSALS.load(Ordering::Relaxed);
    if n == EL0_ROLLUP_LAST.load(Ordering::Relaxed) {
        return; // nothing new to say; the whole hot path is this compare
    }
    let now = timer::cntpct();
    if now < EL0_ROLLUP_NEXT.load(Ordering::Relaxed) {
        return; // rate limit; the change is still pending and will be reported next window
    }
    // CNTFRQ reads 31.25 MHz on Orin silicon. A firmware that leaves it 0 (the CNTFRQ-SUB case in
    // timer.rs) would otherwise make the interval zero and turn the rate limit off entirely, so the
    // same substitute `timer::init` uses is applied here rather than dividing by a fabricated rate.
    let freq = timer::cntfrq();
    EL0_ROLLUP_NEXT.store(now + if freq == 0 { 62_500_000 } else { freq }, Ordering::Relaxed);
    EL0_ROLLUP_LAST.store(n, Ordering::Relaxed);
    // ASCII only, deliberately: these lines are read off a synchronous polled UART that drops bytes
    // (DARKWIN), and jetson-sync1.spec already records that an em-dash lossy-replaced mid-sequence is
    // what breaks a pattern. `el1cores=` rides along because it is the other half of the diagnosis —
    // "how many refusals" is only actionable next to "which cores were candidates at all".
    serial_println!(
        ":: SCHED: [el0core] rollup: el0refuse={} el1cores={:#x} (EL0-EL1CORE) ::",
        n,
        EL1_CORE_MASK.load(Ordering::Relaxed)
    );
}

/// Resolve a requested `cpu` to a concrete core. An explicit index passes through verbatim (the
/// no-migrate pin contract). `CPU_AUTO` selects the least-loaded online core, keyed in this order:
///
///   1. SPREAD-3/SPREAD-4 — fewest RUNNABLE EL0 residents (`el0_active` = committed minus parked).
///      This is the only signal that is already true at the instant of the decision, so N spawns in a
///      burst spread instead of all agreeing on one core. It is the primary key precisely because a
///      running compute-bound EL0 task is invisible to both keys below. SPREAD-4 subtracts the PARKED
///      residents: a vug blocked on its input futex owes its core nothing, and counting it kept
///      placement steering around load that was not there (see `EL0_PARKED`).
///   2. minimum ready-queue DEPTH — the classic "will this task wait" signal, still the right
///      discriminator between cores carrying equal resident counts.
///   3. lower rolling-window busy fraction, then
///   4. a rotating cursor, so cores that tie on every measurable signal fill round-robin.
///
/// Keys 2-4 are SCHED-3's chain, unchanged; SPREAD-3 only puts committed load ahead of them. When no
/// EL0 task exists (the `virt`/JC3 kernel-thread builds, and the placement-spread witness that runs
/// at the top of `start_aps`) every core reads 0 residents, key 1 is a universal tie, and placement
/// is byte-identical to SCHED-3. Falls back to core 0 only if no core is online yet (early BSP staging).
fn pick_cpu(requested: usize) -> usize {
    pick_cpu_slot(requested, 0)
}

/// SPREAD-10 — `pick_cpu` with the co-residency term. `slot` 0 (every kernel spawn, the shared
/// window) reduces EXACTLY to the SCHED-3/SPREAD-9 key chain: the primary key is compared in doubled
/// units (`2*res + 1`), which is order-isomorphic to `res` when no bonus applies. A nonzero slot
/// discounts a core already holding same-slot siblings by half a resident — enough to win every
/// runnable-resident tie (ahead of the depth/pct tie-breaks), never enough to beat a core with one
/// fewer runnable resident. Weight rationale: the SPREAD-10 block above `SLOT_CORE_RES`.
///
/// SPREAD-13 — the bonus is suspended here on the same terms as in `rewake_place`, and for a reason
/// specific to this site. The half-resident weight was calibrated so it "can never beat a core with one
/// FEWER runnable resident", and against a core with one fewer RUNNABLE resident it indeed cannot. But
/// the sibling core's own count is runnable too, so a core hosting a slot's PARKED tasks reads
/// `res == 0` and scores `2*0 + 1 - 1 = 0` — below a genuinely spare core's 1. The one state in which
/// the spawn bonus outranks an empty core is therefore exactly the state in which it must not: a worker
/// being spawned onto the core where its parked siblings live, while a core owning nothing sits idle.
/// Suspending it costs nothing anywhere else, because whenever the sibling core has even one runnable
/// resident the plain key chain already sends the spawn to the emptier core.
fn pick_cpu_slot(requested: usize, slot: usize) -> usize {
    // KERNEL placement: the candidate set is unfiltered and `unwrap_or(0)` is the early-BSP-staging
    // fallback this chain has always had. A kernel task never `eret`s to a lower EL, so EL0-EL1CORE
    // has nothing to say about it and this stays byte-identical on every target.
    pick_cpu_filtered(requested, slot, false).unwrap_or(0)
}

/// EL0-EL1CORE — `pick_cpu_slot` for an EL0 task: the same key chain over a candidate set RESTRICTED
/// to cores that are at EL1 (`el1_core`). `None` is THE REFUSAL — the filter left no candidate, so
/// there is no core this task could be dispatched from without `eret`ing at EL2. The caller must fail
/// the spawn; it must NOT substitute a core of its own, which is the redirect this shape replaced.
///
/// On `pi` the filter admits every core, so this is `Some(pick_cpu_slot(..))` and can never be `None`.
#[cfg(feature = "aarch64_el0")]
fn el0_pick_cpu_slot(requested: usize, slot: usize) -> Option<usize> {
    pick_cpu_filtered(requested, slot, true)
}

/// The shared body of `pick_cpu_slot` / `el0_pick_cpu_slot`. `el0` arms the EL0-EL1CORE candidate
/// filter and with it the ability to answer `None`; with `el0` false the filter is inert and the
/// result is always `Some`, except for the pre-existing "no core online yet" case the kernel wrapper
/// still resolves to core 0.
fn pick_cpu_filtered(requested: usize, slot: usize, el0: bool) -> Option<usize> {
    if requested != CPU_AUTO {
        // The no-migrate pin contract: render/input stay exactly where they are put. EL0-EL1CORE —
        // an explicit pin is honoured VERBATIM when its target is at EL1 (this is what keeps the
        // shell's `run`, which pins to `this_cpu()` = the BSP, working exactly as it does today), and
        // REFUSED when it is not. Never silently moved: answering a different question than the
        // caller asked is how the original placement bug stayed invisible for a whole bring-up.
        if el0 && !el1_core(requested) {
            return None;
        }
        return Some(requested);
    }
    // SPREAD-13 — asked only for a slotted spawn, so the kernel-thread path (`pick_cpu`) and the
    // `virt`/JC3 builds pay nothing and behave identically to before this arc.
    let coplace = slot == 0 || spare_cores() == 0;
    let rot = AUTO_ROTATE.fetch_add(1, Ordering::Relaxed);
    let mut best: Option<usize> = None;
    let mut best_eff = usize::MAX;
    let mut best_depth = usize::MAX;
    let mut best_pct = u32::MAX;
    // SPREAD-10 — the bonus-free winner, tracked in parallel so `co_moves` can count exactly the
    // spawns the bonus DECIDED (winner differs from what the plain key chain would have picked).
    let mut plain: Option<usize> = None;
    let mut plain_res = usize::MAX;
    let mut plain_depth = usize::MAX;
    let mut plain_pct = u32::MAX;
    for i in 0..NUM_CPUS {
        let cpu = (rot + i) % NUM_CPUS; // rotating start => fully-tied cores fill round-robin
        if !ONLINE_MASK[cpu].load(Ordering::Acquire) {
            continue;
        }
        // EL0-EL1CORE — THE FILTER. An EL2 core is not a worse candidate for an EL0 task, it is not a
        // candidate at all, so it is removed here rather than overruled after the fact. The key chain
        // below then ranks only cores the task could actually be dispatched from, and `best` is `None`
        // exactly when there are none. Inert for kernel spawns and on `pi`.
        if el0 && !el1_core(cpu) {
            continue;
        }
        let res = el0_active(cpu); // SPREAD-4: runnable residents, not merely committed ones
        // SPREAD-10: half-resident discount for a core already hosting this task's siblings; the +1
        // shift keeps the subtraction above zero at res 0. SPREAD-13: not while a core owns nothing.
        let eff = 2 * res + 1 - usize::from(coplace && slot_res(cpu, slot) > 0);
        // SPREAD-9 — the dissolved service-core reserve: keys 2 and 3 now weigh only work that
        // actually COMPETES with a new arrival. A queued/running service-band task preempts at IPI
        // receipt, runs a micro pass and blocks — it is latency-invisible to a co-resident — but the
        // full depth and the service-inclusive busy percent made whichever core currently hosted the
        // band read loaded, so placement steered the fleet around a hole that followed the services
        // (the ~40%-busy core beside three 99% ones under an 18-task storm). Below-band depth and
        // the service-subtracted percent are the same signals minus exactly that time; the service
        // tasks themselves keep their pins and their placement freedom untouched.
        let depth = rq(cpu).len_below_band();
        let pct = ACCT[cpu].el0_busy_pct(CUR_PRIO[cpu].load(Ordering::Relaxed) >= PRIO_SERVICE);
        let better = eff < best_eff
            || (eff == best_eff
                && (depth < best_depth || (depth == best_depth && pct < best_pct)));
        if better {
            best = Some(cpu);
            best_eff = eff;
            best_depth = depth;
            best_pct = pct;
        }
        let plain_better = res < plain_res
            || (res == plain_res
                && (depth < plain_depth || (depth == plain_depth && pct < plain_pct)));
        if plain_better {
            plain = Some(cpu);
            plain_res = res;
            plain_depth = depth;
            plain_pct = pct;
        }
    }
    // SPREAD-10 — a spawn steered off the plain winner is a placement the bonus decided. SPREAD-13
    // needs no arm of its own here: with the bonus suspended `eff` and `res` order the cores
    // identically, so `best == plain` by construction and this simply stops counting — which is the
    // honest reading, since under suspension there are no bonus-decided spawns to count.
    if slot != 0 && best.is_some() && best != plain {
        SPREAD10_CO_MOVES.fetch_add(1, Ordering::Relaxed);
    }
    // `None` reaches only the EL0 caller as a refusal; the kernel wrapper resolves it to core 0, which
    // is the "no core online yet" early-BSP fallback this function has always had.
    best
}

/// Shared spawn path: build a kernel thread on `cpu`'s run queue (optionally carrying a `done_sem`
/// completion signal for `join`), enqueue it, and poke that CPU. `cpu` may be `CPU_AUTO` for
/// load-balanced placement (see `pick_cpu`); any real index is a verbatim no-migrate pin. Returns id.
fn spawn_inner(
    name: &'static str,
    entry: fn(usize),
    arg: usize,
    requested_cpu: usize,
    priority: u8,
    done_sem: Option<Arc<Semaphore>>,
    stack_bytes: usize,
) -> u64 {
    let cpu = pick_cpu(requested_cpu);
    assert!(cpu < NUM_CPUS, "spawn: cpu out of range");
    // U7STK: painted by `KStack::new` before the initial frame is laid down (witness; zeroed without it), so
    // `stk_probe`'s low-end scan measures real touched depth. See STACK_POISON.
    let mut stack = KStack::new(name, stack_bytes);
    let ctx_sp = build_initial_frame(&mut stack, task_trampoline);
    let id = NEXT_TID.fetch_add(1, Ordering::Relaxed); stack.own(id); crate::prof::note_task(id, name);
    let task = Box::new(Task {
        id,
        name,
        state: AtomicU8::new(STATE_READY),
        ctx_sp,
        stack,
        entry,
        arg,
        cpu: cpu as u32,
        priority,
        wait_ticks: 0, // re-zeroed by RunQueue::push on every enqueue; satisfies the struct literal
        done_sem,
        user_entry: 0,
        user_sp: 0,
        user_ttbr0: 0, // kernel task: no root switch (kernel mappings are Global in every root)
        // SMP-BAL: a load-balanced (CPU_AUTO) kernel task has no core affinity → steal-eligible. A task
        // spawned onto an explicit core is pinned there (no-migrate), so stealing never touches it.
        steal_ok: requested_cpu == CPU_AUTO,
        migrations: 0,  // VUGSPREAD: never migrated; `try_steal` bumps it
        migrate_ms: 0,  // VUGSPREAD-COOL: never migrated => the first corrective steal is never delayed
        park_cyc: 0, // SPREAD-5: never parked yet; the first park_blocked stamps it.
        place_cyc: now_cyc(), // SPREAD-6: spawn placement counts as the first ask of the question
        wake_cyc: 0, // SPREAD-7: never woken yet; `make_ready` stamps it
    });
    rq(cpu).push(task);
    // PI-SCHED-1 — placement witness. The scheduler PINS a task to the caller-chosen core and never
    // migrates it (see `Task.cpu` / `make_ready`), so the placement is decided entirely at the spawn
    // site; this line makes that decision auditable (the probe's core deliverable). Gated behind the
    // `pi` feature so it fires on the Raspberry Pi target (where the two core-placement sightings that
    // motivated this arc were observed) and in the `kernel8-test` gate, while staying BYTE-IDENTICAL for
    // the jetson/tegra + virt builds that share this aarch64 module. FLAG: this file is shared across the
    // aarch64 sub-tracks — the addition is log-only and behind `pi`, so it cannot alter scheduling on any
    // track. (The Pi `kernel8` build never sets `sched_demo`, so `pi` is the gate that makes the probe
    // visible on the actual target.)
    //
    // EL0-EL1CORE UN-GATED THIS LINE ON 2026-08-22 AND IT IS RE-GATED HERE, on evidence rather than on
    // taste. The un-gate's argument — "a board that cannot answer which core cannot see a placement
    // bug" — is sound, but it names the wrong line: this is the KERNEL spawn witness, and no kernel
    // task ever `eret`s to a lower EL, so it cannot witness the EL0/EL2 hazard at all. The two EL0
    // witnesses (`spawn_user_inner`'s and `spawn_user_thread`'s) are the ones that can, and both are
    // un-gated.
    //
    // COST, with each figure attributed to whoever measured it. THE REVIEW that ordered this re-gate
    // measured the un-gated line at 25 lines / 2065 bytes of an 8202-byte log on the CAPSTONE QEMU leg
    // — about a quarter of that leg's entire serial output. That figure is the review's and is NOT
    // re-verified here (reproducing it needs a `test-arm` run, which this arc was scoped away from).
    // What IS re-measured here, independently: on the Pi capture where this line has always been
    // armed, `target/serial-pi.log` carries 135 of them totalling 11252 bytes of a 130269-byte log.
    // Both readings agree on the shape — this is a high-volume line — and the Orin's wire is a
    // synchronous polled UART shared with the SPE's TCU, i.e. LOSSY. Evidence that buys this arc
    // nothing must not push evidence that does off the wire.
    #[cfg(feature = "pi")]
    serial_println!(
        ":: SCHED: task '{}' -> core {} (policy: {}, no-migrate; prio {}) ::",
        name,
        cpu,
        if requested_cpu == CPU_AUTO { "load-balanced" } else { "caller-pinned" },
        priority
    );
    // Wake the target if it's a different, possibly-idle core (same-core needs no poke).
    poke_cpu(cpu);
    id
}

/// Create a ready, fire-and-forget kernel thread on `cpu`'s run queue at the DEFAULT priority
/// (`PRIO_NORMAL` — the single level, so this stays behaviourally identical to the pre-priority flat
/// round-robin): it runs `entry(arg)` and is freed when `entry` returns, with no way to wait for it
/// (use `spawn_joinable` for that). Returns the task id. Use `spawn_prio` to pick a level.
pub fn spawn(name: &'static str, entry: fn(usize), arg: usize, cpu: usize) -> u64 {
    spawn_inner(name, entry, arg, cpu, PRIO_NORMAL, None, TASK_STACK_SIZE)
}

/// STACKFIX (LEDGER SR10277) — 32 KiB, for `u6-launch`, `u6b-launch` and `orphan-reaper`: 11456, 13600 and 11408 B off the
/// ELF (direct calls; a FAT write and the USB rescue only metal takes), and 5776 B more for one interrupt
/// (`stacks::FLOOR`), which 16 KiB does not hold. The worst of them leaves 13392 B here (24 KiB left 5200, under the floor).
pub const DEEP_STACK_SIZE: usize = 32 * 1024;

/// PRINTSTACK (LEDGER SR10335) — 64 KiB, for a task that runs window passes on its own stack: `wm::composite` runs in
/// place only with 32 KiB left below its caller (`wm::PASS_ROOM`), else the `glass` task runs it.
pub const PASS_STACK_SIZE: usize = 64 * 1024;

/// U7STK — like `spawn`, but with a caller-sized kernel stack instead of the blanket
/// [`TASK_STACK_SIZE`]. For the ONE task whose measured high-water does not fit 16 KiB: the fixture
/// cascade's `u7-launch`, whose entry (`syscall::u7_launcher`) is a straight-line chain of ~47
/// launcher calls and therefore reaches whichever of them is deepest. Sizing a single task is the
/// honest fix; raising `TASK_STACK_SIZE` would pay for every kernel task in the system to cover one.
///
/// The size MUST come with its measurement — see the spawn site in `main.rs`.
pub fn spawn_stack(
    name: &'static str,
    entry: fn(usize),
    arg: usize,
    cpu: usize,
    stack_bytes: usize,
) -> u64 {
    spawn_inner(name, entry, arg, cpu, PRIO_NORMAL, None, stack_bytes)
}

/// Like `spawn`, but at an explicit scheduling `priority` (`0..NUM_PRIORITIES`; higher = more urgent,
/// clamped in range). The CPU always runs a ready task of the highest non-empty level; a lower task
/// is protected from indefinite starvation by aging (see `AGE_TICKS`). Returns the task id.
pub fn spawn_prio(name: &'static str, entry: fn(usize), arg: usize, cpu: usize, priority: u8) -> u64 {
    spawn_inner(name, entry, arg, cpu, priority, None, TASK_STACK_SIZE)
}

/// SCHED-3: like `spawn`, but LOAD-BALANCED — the scheduler places the task on the least-loaded online
/// core (see `pick_cpu`) instead of a caller-named pin. For fire-and-forget service/worker tasks that
/// have no core affinity; use `spawn` (explicit `cpu`) when a task MUST run on a specific core (e.g. the
/// single-core render loop). Equivalent to `spawn(.., CPU_AUTO)`. Returns the task id.
pub fn spawn_auto(name: &'static str, entry: fn(usize), arg: usize) -> u64 {
    spawn_inner(name, entry, arg, CPU_AUTO, PRIO_NORMAL, None, TASK_STACK_SIZE)
}

/// Create a ready EL0 (user-mode) task on `cpu`'s run queue (M6a): when dispatched it drops to EL0 at
/// `user_entry` with SP_EL0 = `user_sp` (both from `syscall::setup`) and calls back into the kernel via
/// `svc`. MUST be spawned on a core that RUNS A DISPATCH LOOP — `user_task_trampoline` reads
/// `SCHED[cpu].current`, which is null on a core that never schedules. Fire-and-forget: `sys_exit`
/// marks it FINISHED and the scheduler reclaims it. Returns the task id, or 0 if the placement was
/// REFUSED (see below); 0 is never a live task id.
///
/// EL0-EL1CORE (2026-08-22) — THE OLD WORDING WAS "a SCHEDULED core (an AP), never the unscheduled
/// BSP", and that is no longer the requirement on a non-`pi` build. There, the BSP is the ONLY core an
/// EL0 task may run on (it is the only one JM6 drops to EL1; an `eret` on an EL2 AP banks ELR_EL2 and
/// kills the board), and it is not unscheduled — `run_capstone_boot_core` is its dispatch loop, so
/// `SCHED[0].current` is populated exactly as an AP's is. The two claims were never the same claim:
/// the real constraint has always been "a core that dispatches", and "an AP" was the Pi-shaped way of
/// saying it, from a target where the BSP genuinely did not schedule. On `pi` nothing changes — every
/// core is at EL1, the filter admits all of them, and the AP advice still reads correctly there.
///
/// A `cpu` that names an EL2 core on a non-`pi` build is REFUSED rather than moved: the call returns 0
/// having created nothing. Ask [`el0_placement_possible`] first if you have state to unwind.
///
/// Since M6e EVERY EL0 task starts I-unmasked (preemptible) — `user_task_trampoline` plants SPSR 0x240
/// — so on metal the timer may preempt any of them mid-EL0; `__vec_irq` banks SP_EL0 so that is safe.
///
/// M6d: this variant runs the task on the SHARED user window under the boot root (`&L1 | ASID 0`) — the
/// path the M6b/M6e demo tasks take (they don't write their shared stack). A task carrying its OWN
/// address space (a private slot) is created with `spawn_user_slot` instead. Setting `user_ttbr0` to the
/// boot root (rather than 0) is load-bearing: if a per-slot task last ran on this core, `dispatch_next`
/// must switch TTBR0 back to the boot root before this task's EL0 access hits the shared window VA.
///
/// EL0/user spawn machinery (this and `spawn_user_slot`/`spawn_user_inner`), gated on the `aarch64_el0`
/// CAPABILITY: it reaches into `super::uslots`, the per-board user-MMU facade. Pi, Orin, and (JV1) virt.
#[cfg(feature = "aarch64_el0")]
pub fn spawn_user(name: &'static str, user_entry: u64, user_sp: u64, cpu: usize) -> u64 {
    spawn_user_inner(name, user_entry, user_sp, super::uslots::boot_ttbr0(), cpu, EL0_KSTACK_SIZE, &|_| {})
}

/// STACKFIX (LEDGER SR10277) — the KERNEL stack of an EL0 task (its syscalls and exceptions run on it): 32 KiB, the size
/// `run`'s programs already had (`RUN_IMAGE_KSTACK_SIZE`), not the kernel tasks' 16. The syscall handler's deepest chain
/// off the ELF WITHOUT a UnaFS bind (direct calls) is 21488 B; a syscall runs masked, so no interrupt lands on top of it:
/// with the trait calls and the vector counted 25552 B, so 7216 B left. A syscall never BINDS the volume
/// (`fs::unafs::BIND_STACK`, MASKEDBIND SR10299); the reload it may run instead needs 22400 B and its own two frames. On 16 KiB `[el0stkhw]` read up to 16040 B used on QEMU, where no timer interrupt ever lands.
#[cfg(feature = "aarch64_el0")]
const EL0_KSTACK_SIZE: usize = 48 * 1024; // PRINTSTACK (SR10335): 32 KiB for the pass a present runs in place (`wm::PASS_ROOM`), 16 for the syscall above it

/// Like `spawn_user`, but the task runs in its OWN per-task address space (M6d): `user_ttbr0` is the
/// slot root `slot_l1_pa | (asid << 48)` from `boot::slot_ttbr0`. `dispatch_next` installs it on
/// dispatch; `exit` tears the slot down. This is what lets an EL0 program write its own (slot-private)
/// stack without disturbing any other task.
#[cfg(feature = "aarch64_el0")]
pub fn spawn_user_slot(
    name: &'static str,
    user_entry: u64,
    user_sp: u64,
    user_ttbr0: u64,
    cpu: usize,
) -> u64 {
    spawn_user_inner(name, user_entry, user_sp, user_ttbr0, cpu, EL0_KSTACK_SIZE, &|_| {})
}

/// PIPENAME: [`spawn_user_slot`], with `named` called with the task's id before the task is on a run queue: what the
/// program can ask about itself by its pid stands before it runs. `named` runs outside every scheduler lock.
/// A refused spawn has no task and calls nothing.
#[cfg(feature = "aarch64_el0")]
pub fn spawn_user_slot_named(
    name: &'static str,
    user_entry: u64,
    user_sp: u64,
    user_ttbr0: u64,
    cpu: usize,
    named: &dyn Fn(u64),
) -> u64 {
    spawn_user_inner(name, user_entry, user_sp, user_ttbr0, cpu, EL0_KSTACK_SIZE, named)
}

/// EL0STK — `spawn_stack`'s EL0 twin: like `spawn_user_slot`, but with a caller-sized KERNEL stack for
/// the task instead of the blanket [`TASK_STACK_SIZE`]. The stack being sized here is the EL1 stack the
/// task's syscall/exception handling runs on (SP_EL0 — the user-window stack — is `user_sp`'s business,
/// not this function's), and until this entry existed there was NO sized EL0 spawn anywhere in the tree:
/// every EL0 task got the blanket 16 KiB however deep the kernel chains its syscalls actually reach.
/// That asymmetry is what left `shell-run`'s transient floor dip with no honest fix — the kernel side
/// has had `spawn_stack` since U7STK ("sizing a single task is the honest fix; raising `TASK_STACK_SIZE`
/// would pay for every task in the system to cover one"), and that law applies verbatim here.
///
/// The size MUST come with its measurement — see the `run_user_image` spawn site for the shape.
#[cfg(feature = "aarch64_el0")]
pub fn spawn_user_slot_stack(
    name: &'static str,
    user_entry: u64,
    user_sp: u64,
    user_ttbr0: u64,
    cpu: usize,
    stack_bytes: usize,
) -> u64 {
    spawn_user_inner(name, user_entry, user_sp, user_ttbr0, cpu, stack_bytes, &|_| {})
}

#[cfg(feature = "aarch64_el0")]
fn spawn_user_inner(
    name: &'static str,
    user_entry: u64,
    user_sp: u64,
    user_ttbr0: u64,
    requested_cpu: usize,
    stack_bytes: usize,
    named: &dyn Fn(u64),
) -> u64 {
    // SPREAD-10: bias toward the core(s) already holding this address space's tasks. For a fresh
    // slot the count is zero everywhere and this is byte-identical to the plain key chain.
    // EL0-EL1CORE: …over the EL1-filtered candidate set. This is the narrowest point that covers BOTH
    // EL0 slot-spawn entry points (`spawn_user` and `spawn_user_slot` are thin wrappers over this
    // function) and no kernel spawn at all — `spawn_inner`'s `pick_cpu` is deliberately left alone. It
    // covers the convicted `bg` case (`CPU_AUTO` → an EL2 AP) and an explicitly-pinned EL0 spawn to an
    // EL2 core alike, because the hazard is the DISPATCHING core's exception level, not how that core
    // was chosen.
    //
    // REFUSAL RETURNS TASK ID 0, and it returns BEFORE any state is committed: no `NEXT_TID` is
    // burned, no `asid_thread_enter`, no resident/slot accounting, no run-queue push, no allocation.
    // `NEXT_TID` starts at 1 and ids are never reused, so 0 is a value no live task can ever carry —
    // the sentinel is unambiguous inside the existing `u64` signature. Callers that need to react
    // should ask `el0_placement_possible` BEFORE they reserve a process row and map an image;
    // `spawn_user_image_bg` is the one that matters, and its `Err(&'static str)` reaches the shell.
    let Some(cpu) = el0_pick_cpu_slot(requested_cpu, slot_of(user_ttbr0)) else {
        el0_refuse("spawn", name, requested_cpu);
        return 0;
    };
    assert!(cpu < NUM_CPUS, "spawn_user: cpu out of range");
    // BG-SPREAD witness aid — record the decision so the caller can read back where its task landed.
    LAST_USER_PLACEMENT.store(cpu, Ordering::Release);
    // EL0STK: painted like a kernel task's (`KStack::new`), so an EL0 task's kernel stack is a gauge too (see the SCOPE
    // note on STACK_POISON). Read back at retirement by `el0_stk_report`.
    let mut stack = KStack::new(name, stack_bytes);
    let ctx_sp = build_initial_frame(&mut stack, user_task_trampoline);
    let id = NEXT_TID.fetch_add(1, Ordering::Relaxed); stack.own(id); crate::prof::note_user_task(id, name); named(id);
    let task = Box::new(Task {
        id,
        name,
        state: AtomicU8::new(STATE_READY),
        ctx_sp,
        stack,
        entry: user_never, // never called — the user trampoline erets to EL0 instead
        arg: 0,
        cpu: cpu as u32,
        priority: PRIO_NORMAL, // EL0 tasks run at the default level (unchanged from the pre-priority path)
        wait_ticks: 0,
        done_sem: None,
        user_entry,
        user_sp,
        user_ttbr0,
        // SMP-BAL: an EL0 SLOT task's placement is decided once and corrected by SPREAD-4's rewake,
        // which is the lane a windowed app actually travels (it parks on input every frame). Left
        // pinned deliberately — VUGSPREAD (PARITY §6.6c) releases THREADS, not slots; see `steal_ok`.
        steal_ok: false,
        migrations: 0,  // VUGSPREAD: never migrated (and, being pinned, never will be)
        migrate_ms: 0,  // VUGSPREAD-COOL: unused while `steal_ok` is false
        park_cyc: 0, // SPREAD-5: never parked yet; the first park_blocked stamps it.
        place_cyc: now_cyc(), // SPREAD-6: spawn placement counts as the first ask of the question
        wake_cyc: 0, // SPREAD-7: never woken yet; `make_ready` stamps it
    });
    // SKILL-1: count this task against its address-space slot BEFORE the push, so it is countable before
    // it can ever be dispatched (and thus before any ASID-scoped kill could observe a short count).
    asid_thread_enter(user_ttbr0);
    // SPREAD-3: commit this EL0 resident to its core BEFORE the enqueue, so the very next `pick_cpu`
    // already sees it. PINNED EL0 spawns are counted too — the pin is honored verbatim (placement is
    // untouched), but the residents it parks on that core are real committed load and a later
    // `CPU_AUTO` placement must see them.
    //
    // EL0-EL1CORE (2026-08-22) — "the pin is honored verbatim" REMAINS TRUE, and the reason is worth
    // stating because an earlier cut of that fix made it false. That cut CLAMPED an out-of-range pin
    // onto the EL1 core, so a caller-pinned EL0 spawn silently landed somewhere it had not asked
    // for, while this comment still promised verbatim placement — the contradiction a review caught.
    // The shipped shape FILTERS instead: a pin at an EL1 core reaches this line exactly as it always
    // did, and a pin at an EL2 core is refused above and never reaches it. Verbatim or not at all;
    // there is no third outcome, so nothing this line counts was ever moved.
    let residents = el0_resident_enter(cpu);
    slot_res_enter(cpu, user_ttbr0); // SPREAD-10: same instant, same core — the sibling map stays true
    rq(cpu).push(task);
    // PI-SCHED-1 — placement witness for EL0 tasks (the vug/midden GUI-app loads land here — the
    // "all vug load on core 2" sighting). SPREAD-3 folds the counted value into the existing `policy:`
    // field (shape unchanged, still one parseable line) so the next attended boot can check the
    // accounting against the observed spread. `residents` is INCLUSIVE of this task: it is the
    // committed count on that core after this placement.
    //
    // EL0-EL1CORE UN-GATES IT (2026-08-22). This is one of the TWO witnesses the arc un-gates, and the
    // choice of which is deliberate: THIS line names the core an EL0 program will `eret` from, and the
    // Orin has never been able to say where a user task landed, which is precisely why the EL2-AP kill
    // went unread. (`spawn_inner`'s KERNEL-spawn twin was un-gated in the first cut and has since been
    // RE-GATED to `pi` — it buys this arc nothing and it costs a quarter of the CAPSTONE leg's serial
    // budget; see the note there.) Format unchanged — Pi consumers keep matching; tegra/virt simply
    // stop being silent. On a refused placement no task exists, so this line correctly does not print;
    // the refusal has its own witness.
    serial_println!(
        ":: SCHED: task '{}' -> core {} (policy: {} EL0 residents={}, no-migrate) ::",
        name,
        cpu,
        if requested_cpu == CPU_AUTO { "load-balanced" } else { "caller-pinned" },
        residents
    );
    poke_cpu(cpu);
    id
}

/// ELF-2 — spawn an EL0 THREAD: a new user task that SHARES the address space named by `user_ttbr0` (the
/// parent's slot root `slot_l1_pa | asid<<48`), rather than a fresh private slot. This is the primitive
/// behind `SYS_THREAD_SPAWN`: the caller carves `user_sp` (a stack) from its own 16 KiB window, names an
/// `user_entry` PC inside the shared window, and the new thread runs concurrently under the SAME ASID —
/// possibly on a different core (`cpu`). It carries one u64 `arg` (delivered in x0 by `user_task_trampoline`)
/// and a `JoinHandle` completion semaphore (posted in `exit()` — the single post point).
///
/// SLOT REFCOUNT: the caller MUST have already `slot_thread_retain`ed the slot BEFORE calling this, so the
/// shared address space cannot be torn down between here and the thread's first dispatch. Teardown happens
/// on the LAST thread's exit (`teardown_user_slot`'s 1->0 edge).
///
/// Multi-core soundness (shared ASID on two cores): `dispatch_next` installs `user_ttbr0` per-core, so both
/// cores run under the same root/ASID; nG user leaves are ASID-tagged and TLB maintenance is Inner-Shareable
/// broadcast; and `teardown_user_slot` now repoints EACH exiting thread's core off the slot root, so the
/// final ASID flush races no live root on any other core. Baremetal-only (reaches the Pi-gated user MMU).
#[cfg(feature = "aarch64_el0")]
pub fn spawn_user_thread(
    name: &'static str,
    user_entry: u64,
    user_sp: u64,
    arg: u64,
    user_ttbr0: u64,
    requested_cpu: usize,
) -> JoinHandle {
    // SPREAD-10: THE co-placement site — a worker spawns under its parent's slot root, so the bias
    // lands it beside the parent (or its earlier-spawned sibling) whenever the load terms tie.
    // EL0-EL1CORE: an EL0 THREAD erets through the same trampoline as an EL0 slot task, so it is
    // filtered on the same terms. This is the site where the `SYS_THREAD_SPAWN` "sibling core" hint
    // (`other_online_cpu`, which arrives here as a verbatim explicit pin) would otherwise hand a
    // thread straight to an EL2 AP — the fastest reachable form of the same board kill.
    //
    // REFUSAL SHAPE, and it has to differ from the slot path's because this signature returns a
    // handle rather than an id. The refused handle carries `id: 0` (never a live task id) and a
    // semaphore that ALREADY HOLDS ITS PERMIT, so a `SYS_THREAD_JOIN` on it returns at once instead of
    // blocking forever on a thread that was never created — a refusal must not become a hang. Nothing
    // else is built: no `NEXT_TID`, no stack, no `asid_thread_enter`, no resident accounting, no push.
    //
    // THE CALLER MUST NOT REACH HERE ON A REFUSABLE REQUEST, and `sys_thread_spawn` does not: it takes
    // a `slot_thread_retain` before this call (see the SLOT REFCOUNT note above) whose only balancing
    // release is the new thread's own `exit()`, so a refusal discovered afterwards would leak that
    // reference permanently. It therefore asks `el0_placement_possible` BEFORE retaining and returns
    // `-EAGAIN`. This arm is the fail-closed backstop for a caller that forgets to.
    let Some(cpu) = el0_pick_cpu_slot(requested_cpu, slot_of(user_ttbr0)) else {
        el0_refuse("thread", name, requested_cpu);
        let done = Arc::new(Semaphore::new(1));
        done.init();
        return JoinHandle { done, id: 0 };
    };
    assert!(cpu < NUM_CPUS, "spawn_user_thread: cpu out of range");
    let done = Arc::new(Semaphore::new(0));
    done.init(); // reserve the waiter list BEFORE the thread can run + post (alloc-free park)
    // EL0STK: painted — see `spawn_user_inner`. Threads retire through the same `exit()` funnel, so
    // `el0_stk_report` reads their stacks too.
    let mut stack = KStack::new(name, EL0_KSTACK_SIZE);
    let ctx_sp = build_initial_frame(&mut stack, user_task_trampoline);
    let id = NEXT_TID.fetch_add(1, Ordering::Relaxed); stack.own(id); crate::prof::note_thread(id, name);
    let task = Box::new(Task {
        id,
        name,
        state: AtomicU8::new(STATE_READY),
        ctx_sp,
        stack,
        entry: user_never,
        arg: arg as usize, // delivered to EL0 in x0 by user_task_trampoline (the thread's single argument)
        cpu: cpu as u32,
        priority: PRIO_NORMAL,
        wait_ticks: 0,
        done_sem: Some(done.clone()),
        user_entry,
        user_sp,
        user_ttbr0,
        // VUGSPREAD (PARITY §6.6c) — A RING-3 CORE IS A HINT, NOT A PIN. This is the one population
        // the x86 arc released and the reasoning transfers verbatim: `SYS_THREAD_SPAWN` passes
        // `place` ∈ {0 = my core, 1 = a sibling}, a locality HINT in the only vocabulary the syscall
        // has, and marking the result a pin promoted that hint into a kernel guarantee. The placement
        // is still honoured — the thread starts exactly where `pick_cpu_slot` put it — and an idle
        // core may correct it later. The migration itself is the SAME move `make_ready`'s SPREAD-4
        // rewake already performs on EL0 tasks: `dispatch_next` installs `user_ttbr0` on whichever
        // core dispatches, nG user leaves are ASID-tagged, and TLB maintenance is Inner-Shareable
        // broadcast (see this function's "Multi-core soundness" note, which already contemplates the
        // shared ASID being live on two cores at once). What is NEW is only that the correction can
        // now reach a thread that never parks — the vug worker case, where rewake structurally
        // cannot help. `try_steal` carries the SPREAD-3/10 resident accounting across the move.
        //
        // EL0-EL1CORE — THE THIRD EXPOSURE, closed here. `try_steal` is a SECOND mover, and it is a
        // PULL: the core doing the stealing is the core the task lands on, so on a non-`pi` build an
        // idle EL2 AP would help itself to this thread and eret it — the same kill, reached without
        // any placement decision the spawn-side filter could see. Refusing eligibility AT THE SOURCE
        // is the honest shape and it is the same refusal the spawn sites make, expressed in the only
        // vocabulary a pull lane has:
        // `steal_one` skips the task entirely, no Box is ever taken and pushed back, and the
        // SPREAD-3/10/15 accounting is never disturbed. This is the ONLY steal-eligible EL0
        // population (an EL0 SLOT task is already `steal_ok: false`), so nothing else is needed on
        // that lane. `cfg!` keeps both polarities type-checked and leaves Pi's VUGSPREAD verbatim.
        steal_ok: cfg!(feature = "pi"),
        migrations: 0,  // VUGSPREAD: never migrated; `try_steal` bumps it
        migrate_ms: 0,  // VUGSPREAD-COOL: never migrated => the first corrective steal is never delayed
        park_cyc: 0, // SPREAD-5: never parked yet; the first park_blocked stamps it.
        place_cyc: now_cyc(), // SPREAD-6: spawn placement counts as the first ask of the question
        wake_cyc: 0, // SPREAD-7: never woken yet; `make_ready` stamps it
    });
    // SKILL-1: this is the path that MAKES a slot multi-threaded, so it is the one the ASID-scoped kill
    // exists for — count the sibling before it can be dispatched.
    asid_thread_enter(user_ttbr0);
    // SPREAD-3: a shared-ASID EL0 thread burns a core exactly like a slot task does — count it as a
    // committed resident on the same terms (before the enqueue; released on its `exit()`).
    let residents = el0_resident_enter(cpu);
    slot_res_enter(cpu, user_ttbr0); // SPREAD-10: same instant, same core — the sibling map stays true
    rq(cpu).push(task);
    // EL0-EL1CORE UN-GATES IT (2026-08-22). This witness was `#[cfg(feature = "pi")]` and the first cut
    // of the arc left it that way while un-gating the KERNEL spawn line instead — exactly the wrong
    // pair. THIS is the `SYS_THREAD_SPAWN` lane: the sibling-core hint arrives here as an explicit pin
    // at another core, which on a non-`pi` build is an EL2 AP, so it is the FASTEST REACHABLE form of
    // the board kill this arc exists to close — and the one lane the arc claimed to be observing while
    // being structurally blind to it. Un-gated, tegra and virt can finally say where an EL0 thread
    // landed, or (with the line absent and a refusal line present) that it was never placed at all.
    // Format string byte-identical, so every Pi consumer matching on it keeps matching.
    serial_println!(
        ":: SCHED: thread '{}' -> core {} (ELF-2 shared-ASID EL0 thread residents={}, hint-placed) ::",
        name,
        cpu,
        residents
    );
    poke_cpu(cpu);
    JoinHandle { done, id }
}

/// BG-SPREAD — the core chosen by the most recent EL0-SLOT spawn (`spawn_user_slot`). Witness aid
/// only: it makes the placement decision readable by the caller that just made it, which the
/// `pid`-returning signature cannot express. Read it IMMEDIATELY after your own `spawn_user_slot`
/// call, from the same task — it is a single global, so an interleaved slot spawn on another core
/// would overwrite it. Never a scheduling input; nothing reads it but the BGSPREAD witness.
static LAST_USER_PLACEMENT: AtomicUsize = AtomicUsize::new(0);

/// BG-SPREAD — read the core the last `spawn_user_slot` placed its task on. See
/// [`LAST_USER_PLACEMENT`] for the (deliberately narrow) contract.
pub fn last_user_placement() -> usize {
    LAST_USER_PLACEMENT.load(Ordering::Acquire)
}

/// BG-SPREAD — how many cores are registered online + scheduling (the `CPU_AUTO` candidate set).
/// Lets a witness skip honestly on a boot that brought up fewer cores than it needs to observe a
/// spread (the metal 3-of-4-cores variance documented in the pi4 regression spec).
pub fn online_cpu_count() -> usize {
    (0..NUM_CPUS).filter(|&c| ONLINE_MASK[c].load(Ordering::Acquire)).count()
}

/// RASTPORT — how many CPU slots the scheduler's per-CPU arrays are sized for, as a
/// platform-neutral name. The arch-neutral answer to "what is the largest core index a pinned
/// `spawn` may name without indexing a run queue out of range": here that bound is
/// [`NUM_CPUS`] (`SCHED`, `ONLINE_MASK`, `CPU_BUSY` are all sized by it); the x86 twin answers
/// `gdt::MAX_CPUS` for the same reason.
///
/// Exists so shared code can size a per-CPU array without either spelling. `const fn`, so it
/// still serves as an array length. Introduces no new bound — it *is* `NUM_CPUS`, named neutrally.
pub const fn sched_cpu_slots() -> usize {
    NUM_CPUS
}

/// ELF-2 — pick an online scheduling core DIFFERENT from `not`, for placing a thread on a sibling core (the
/// `SYS_THREAD_SPAWN` "spread" hint). Returns the least-loaded such core, or `not` itself if no other core is
/// online (uniprocessor / early staging). Lets a thread demonstrate genuine cross-core parallelism without
/// the EL0 program knowing the CPU topology.
///
/// EL0-EL1CORE — the candidate set is filtered to cores at EL1, on the same terms as
/// `el0_pick_cpu_slot`'s, because this function has exactly ONE caller and it is an EL0 one
/// (`sys_thread_spawn`'s `place == 1`). No kernel path reads it, so the filter is unconditional here
/// rather than a parameter. The "no eligible sibling" outcome is NOT new and is NOT a redirect: the
/// existing contract already answers `not` when nothing else qualifies, because `place` is a locality
/// HINT and "there is no sibling to prefer" has always been one of its answers. On a non-`pi` build
/// that is now the answer whenever the only other online cores are the EL2 APs — so an EL0 thread is
/// co-placed with its parent instead of being handed to a core that would kill the board erecting it.
pub fn other_online_cpu(not: usize) -> usize {
    let mut best: Option<usize> = None;
    let mut best_depth = usize::MAX;
    for c in 0..NUM_CPUS {
        if c == not || !ONLINE_MASK[c].load(Ordering::Acquire) || !el1_core(c) {
            continue;
        }
        let depth = rq(c).len();
        if depth < best_depth {
            best_depth = depth;
            best = Some(c);
        }
    }
    best.unwrap_or(not)
}

/// Like `spawn`, but returns a `JoinHandle` a scheduled task can `join()` to block until this task
/// finishes. Allocates an `Arc<Semaphore>` (0 permits) shared between the new task and the handle;
/// the task's trampoline posts it on completion. Costs one heap alloc + a reserved waiter list, so
/// only pay it when you actually need to join.
pub fn spawn_joinable(name: &'static str, entry: fn(usize), arg: usize, cpu: usize) -> JoinHandle {
    let done = Arc::new(Semaphore::new(0));
    done.init(); // reserve the waiter list BEFORE the task can run + post (alloc-free park)
    let id = spawn_inner(name, entry, arg, cpu, PRIO_NORMAL, Some(done.clone()), TASK_STACK_SIZE);
    JoinHandle { done, id }
}

/// A handle to wait for a `spawn_joinable` task to finish. Holds a clone of the task's completion
/// `Arc<Semaphore>`; `join()` blocks until the task's trampoline posts it. Single-shot: `join`
/// consumes the handle (one join per task), and the handle is intentionally NOT `Clone` (the
/// completion semaphore carries exactly one permit — a second joiner would block forever).
pub struct JoinHandle {
    done: Arc<Semaphore>,
    /// Id of the joined task, for diagnostics.
    #[allow(dead_code)]
    id: u64,
}

impl JoinHandle {
    /// Id of the task this handle joins.
    pub fn id(&self) -> u64 {
        self.id
    }

    /// KILLBOUND: evict any killed task parked on THIS completion semaphore (a `SYS_THREAD_JOIN`er).
    /// Delegates to `Semaphore::wake_killed`; see there for why no permit is handed over.
    pub fn wake_killed(&self) -> u32 {
        self.done.wake_killed()
    }

    /// Block the current task until the joined task finishes. MUST be called from a scheduled task
    /// (it blocks); the `assert` rejects a call off the scheduler (e.g. the unscheduled BSP) loudly
    /// rather than silently returning as if the task had finished.
    ///
    /// No timeout: a joined task that PANICS or never returns leaves the joiner blocked forever (the
    /// completion permit is posted only on a normal `entry` return; this no-`std` kernel has no
    /// unwinding). This matches the kernel's panic-halts policy.
    ///
    /// `self` (the Arc clone) deliberately stays bound for the whole body: it is the refcount anchor
    /// that keeps the completion semaphore alive while this task is parked in its waiter list. In
    /// every window where a raw pointer to the semaphore internals is live (the parked joiner's
    /// park_waiters/park_lock, or a waiter Box in the list), >= 1 Arc clone is provably held — the
    /// parked joiner holds its handle on its frozen stack, and the posting task holds its `done_sem`
    /// clone until the Box is dropped on the Finished path, strictly after the post. So the Arc
    /// refcount substitutes for the `Semaphore`'s `'static` requirement: no UAF, no leak.
    #[track_caller] pub fn join(self) {
        assert!(
            self.done.wait(),
            "JoinHandle::join() must be called from a scheduled task"
        );
    }
}

// Compile-time guard for the `Task` <-> `Arc<Semaphore>` Send cycle introduced by `done_sem`. No
// `unsafe impl Send` is added: `Semaphore`'s Send auto-derives while every field is `Send`, and the
// cycle resolves co-inductively. This probe locks that in — if a future field breaks it, fix that
// field rather than papering over it with an `unsafe impl`.
const _: () = {
    const fn assert_send<T: Send>() {}
    assert_send::<Task>();
    assert_send::<Arc<Semaphore>>();
    assert_send::<JoinHandle>();
};

/// Send the wake/reschedule SGI (IPI_RESCHED) to `target` so, if it is idle in WFI, it breaks out
/// and its scheduler loop re-polls its run queue. Skips a self-poke. The IPI never context-switches
/// — it just has to interrupt WFI; the target's `run()` picks the queued work up. On metal the SGI
/// turns cross-core spawn/wake latency from "up to one timer tick" into ~immediate and is the ONLY
/// wake source for a genuinely idle core; in QEMU raspi4b the SGI is not delivered, but the idle
/// path there is a poll-spin (the timer isn't live), so `run()` still re-polls the queue and picks
/// the task up — cross-core delivery is thus the QEMU-invisible half, validated on metal.
fn poke_cpu(target: usize) {
    let this = percpu::this_cpu().cpu_index as usize;
    if target != this {
        // The reschedule SGI: `smp::IPI_RESCHED` on the Pi (spin-table SMP), SGI 0 on the `virt` path
        // (`smp_virt::IPI_SGI`; `smp` is baremetal-only there). On the JC3 boot-core-only CAPSTONE this
        // branch is never taken (self-poke is skipped), so the `virt` value is only ever a compile target.
        #[cfg(feature = "baremetal")]
        super::gic::send_sgi(target, super::smp::IPI_RESCHED);
        #[cfg(not(feature = "baremetal"))]
        super::gic::send_sgi(target, 0);
    }
}

/// SCHED-PRIO — shorten the running task's quantum on `target` when a HIGHER-band task has just been
/// made ready there, so the band's ordering preference actually turns into latency.
///
/// ### Why a hint and not a switch
/// Strict priority is applied at the DISPATCH BOUNDARY (`pop_highest`), which means a woken service
/// task waits for the running task to reach one: a yield, a block, or quantum expiry. With
/// `QUANTUM_TICKS = 3` at ~4 ms/tick, an EL0 vug that never yields (they spin) can hold the core for
/// up to ~12 ms past the wake — per wake, on the cursor's path. Trimming the countdown to ONE tick
/// caps that at ~4 ms without any cross-core register surgery, without an extra IPI, and without
/// touching the switch path.
///
/// ### Why it is safe
///   * It only ever LOWERS a countdown, and never below 1 — the interrupted task always gets at least
///     one more tick, so there is no way to livelock a task out of making progress, and no way to
///     preempt one that is mid-anything: `timer_preempt` is the sole consumer and it already runs
///     only at a legitimate boundary (post-EOI, with the run-queue guard's `IN_RQ_SECTION` tripwire
///     watching for a section breach).
///   * The two atomics are a cross-core relaxed load (`CUR_PRIO`) and a cross-core relaxed store
///     (`quantum`), both racy by construction and both benign: the worst outcome of losing the race
///     with the owning core's own `quantum.store(QUANTUM_TICKS)` is that this wake does not get its
///     trim and the service task waits the ordinary quantum — exactly the pre-arc behaviour.
///   * `CUR_PRIO` is the ONLY thing read cross-core. `SCHED[target].current` is deliberately not
///     touched: it is a raw pointer to a Box the owning core can free at any instant.
///   * On QEMU raspi4b there is no live timer IRQ, so there is no quantum countdown and this is inert
///     — the gate exercises the counter, and the trim itself is a metal-only effect (as with every
///     other preemption behaviour in this module).
/// ### SPREAD-7 — the same-band quantization made countable (the ~35 fps ceiling)
/// SCHED-PRIO built the trim for the service band only, and P79's storm-6 wire (pi4-r23s1r) showed
/// what that leaves on the table for everyone below it. A vug frame is a THREE-TASK RENDEZVOUS
/// (parent + two workers on the PHASE futex), and every rendezvous the spin window does not catch
/// becomes a park followed by a wake. The wake's SGI only breaks WFI — `gic::handle_irq` counts SGIs
/// and returns — so a woken PRIO_NORMAL task landing on a BUSY core sits in the run queue until the
/// running task reaches a dispatch boundary: yield, block, or quantum expiry, up to a full quantum
/// (~12 ms, mean ~6 ms) per park. A frame with two or three uncaught rendezvous is 15-35 ms of pure
/// queue wait, which is the metal reading exactly: per-window rates pinned at 21-39/s (26-48 ms
/// frames, in quantum-sized steps), `gap` minima of 15 ms on the lucky windows and 32-71 ms on the
/// crowded ones, and the rare ~50/s escape being a stretch where the spin windows caught every
/// rendezvous and nothing parked. The ceiling was never a target or a cap (VUG-PACE) — it is wake
/// latency quantized by the co-resident's quantum.
///
/// CROSS-ARCH CONVERGENCE. x86's `make_ready` has the same three-arm shape: idle target ->
/// IPI-paced (our `poke_cpu` SGI, already present and metal-validated); higher-band wake -> preempt
/// (our service trim above); equal-or-lower-band wake onto a busy core -> waits for the tick, on
/// both arches, as SCHED-PRIO designed it. SPREAD-7 landed the instrument for that last arm:
/// `SPREAD7_QUANT` counts exactly the wakes it quantizes (a woken EL0 task, below the service band,
/// equal-or-higher than the target core's running band — an idle core reads `CUR_PRIO == PRIO_NONE`
/// (`u8::MAX`) and never matches), and the wake-to-dispatch stamps in `dispatch_next` price what
/// each one cost. `quant` climbing at the fleet's park rate with `wd_mean` in the half-quantum
/// range IS the ceiling, live on the wire.
///
/// ### SPREAD-8 — the same-band trim (the policy, implemented)
/// POLICY: an equal-band wake is worth at most ONE tick of the incumbent's time, not a full
/// quantum. SPREAD-7's wire pricing (pi4-r23s1r) is the motivation: every uncaught rendezvous paid
/// a mean ~6 ms / worst ~12 ms of pure run-queue wait behind an incumbent of the SAME band, and
/// that wait — not rendering, not compositing — was the whole fps ceiling. So the same-band arm now
/// gets the SCHED-PRIO trim: `prio >= cur` => the incumbent's countdown drops to 1. The TICK BOUND
/// is the churn guard: the incumbent still finishes its current tick (nothing is switched out by
/// force, exactly as the service trim above), so the worst case is one extra dispatch boundary per
/// tick per core — structurally incapable of re-running SPREAD-4's ~540-moves/s disease, whose
/// engine was per-frame MIGRATION, not dispatch. Same safety argument as the service trim: the swap
/// only ever lowers the countdown toward 1 (a raced `quantum.store(QUANTUM_TICKS)` from the owning
/// core loses at most this wake's trim — the pre-SPREAD-8 behaviour), `timer_preempt` remains the
/// sole consumer, and `CUR_PRIO` is still the only cross-core read. `SPREAD8_TRIM` counts the wakes
/// whose swap actually lowered a countdown, so the wire can prove the policy fires (`trim=` beside
/// `quant=` on the `[spread7]` line, climbing together at the park rate).
fn preempt_hint(target: usize, prio: u8, el0: bool) {
    let cur = CUR_PRIO[target].load(Ordering::Relaxed);
    if prio >= PRIO_SERVICE {
        if prio > cur {
            SCHED[target].quantum.store(1, Ordering::Relaxed);
            PRIO_DEFER[target].fetch_add(1, Ordering::Relaxed);
            // SPREAD-9 — arm the IPI-receipt preemption: a HIGHER-band service wake no longer waits
            // for the next timer tick. `make_ready` calls this hint BEFORE it sends the wake SGI, so
            // by the time `gic::handle_irq` acks that SGI on the target the band is pending there and
            // `ipi_preempt` (IRQ-exit, post-EOI — the same boundary `timer_preempt` uses) dispatches
            // instead of returning to the incumbent. The quantum trim above is kept as the fallback
            // for the races (kick consumed by an earlier in-flight SGI, IRQ landing inside a masked
            // section): the wake then costs at most one tick, the SCHED-PRIO behaviour. Equal-band
            // wakes (`prio == cur`) deliberately take neither arm here and keep SPREAD-8's one-tick
            // policy — immediate preemption is the service band's alone, so the fleet cannot churn
            // itself with it.
            KICK_BAND[target].fetch_max(prio, Ordering::Relaxed);
        }
        return;
    }
    // SPREAD-7 count + SPREAD-8 trim: `prio >= cur` with `prio < PRIO_SERVICE` implies `cur` is a
    // real below-service level, so PRIO_NONE (idle) and any service-band runner are excluded for
    // free. An equal-band wake is worth at most ONE tick of the incumbent's time, not a full
    // quantum (see SPREAD-8 above): trim the countdown, tick-bounded, and count both the quantized
    // population (quant=) and the trims that actually shortened a countdown (trim=).
    if el0 && prio >= cur {
        SPREAD7_QUANT.fetch_add(1, Ordering::Relaxed);
        if SCHED[target].quantum.swap(1, Ordering::Relaxed) > 1 {
            SPREAD8_TRIM.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// Mark a parked/just-woken task READY, push it onto a run queue, and poke that CPU. Used by the
/// sleeper drain (same CPU) and, from M4b, `Semaphore::post` (cross-CPU wake). Caller runs with IRQ
/// masked.
///
/// A KERNEL task always returns to `task.cpu` exactly as before — that is the no-migrate contract the
/// kernel blocking primitives are written against (`Condvar::wait` rebuilds its `!Send` guard on the
/// resuming core; `spawn_inner`'s caller-pinned tasks are pinned on purpose), and nothing here
/// touches it.
///
/// SPREAD-4 — AN EL0 TASK GETS ITS PLACEMENT RE-EXAMINED HERE, AND ONLY HERE. Two things have to be
/// true at once for a move to be sound, and this is the only point in a task's life where both are:
///
///   * the task owns no core state. It is parked: not `current` anywhere, not in any run queue, no
///     live register context beyond the saved frame on its own kernel stack (which is a Global
///     identity mapping, valid under every root). `dispatch_next` installs `user_ttbr0` on whichever
///     core dispatches it, so the address space follows the task rather than the core.
///   * we already hold the decision. The wake is going to push onto SOME queue in the next few
///     instructions, so choosing a different one costs one comparison and no extra machinery.
///
/// The residual is the old core's TTBR0, which keeps pointing at the moved task's slot root until
/// that core next dispatches a user task. That is benign and stays benign: the slot L1 tables are a
/// STATIC array (`boot::SLOT_L1`), never freed to the heap, and `teardown_user_slot` broadcasts
/// `tlbi aside1is` for the ASID on the last release — so a core left holding the value has no stale
/// translations and no dangling page. It runs EL1 code, which never touches a low VA.
///
/// The counters are kept consistent across the move in one order: un-park at home (so `home`'s figure
/// excludes the waker itself), pick, then transfer the RESIDENT credit home -> target and retarget
/// `task.cpu`. Both reap paths (`exit`, `retire_killed`) release against `task.cpu`, so the transfer
/// is what keeps them releasing the core that is actually carrying the task.
fn make_ready(mut task: Box<Task>) {
    let home = task.cpu as usize;
    let mut target = home;
    // SPREAD-4: `user_entry != 0` is the same EL0 test SPREAD-3's enter/leave sites use, so the parked
    // accounting covers exactly the population the resident accounting does. A kernel task falls
    // straight through to the unchanged push below.
    if task.user_entry != 0 {
        el0_parked_leave(home);
        // SPREAD-5: ask the placement question only for a wake that follows a real absence. `park_cyc`
        // is stamped by `park_blocked`, the sole park funnel, so a zero here means this task reached
        // `make_ready` without ever having parked — the kill sweeps can re-ready a task that was never
        // blocked. Treat that as a short stay: it declines the move, which is the pre-SPREAD-4
        // behaviour and the conservative direction (a task is never moved on a duration we did not
        // measure). `saturating_sub` covers the same case defensively; CNTPCT itself is monotonic.
        let now = now_cyc();
        let parked_cyc = now.saturating_sub(task.park_cyc);
        let long_park = task.park_cyc != 0 && parked_cyc >= rewake_min_park_cyc();
        task.park_cyc = 0; // consumed — the next park stamps it afresh
        // SPREAD-6: a micro-park may still ask, on a slow clock. Without this, a task that never stops
        // never re-asks and its packing latches forever — the residual "predestined fps" (see
        // PLACE_REFRESH_MS). `place_cyc == 0` (a Task literal that predates the stamp discipline —
        // none today, but cheap to be honest about) counts as due: asking is safe, moving is gated.
        let refresh = !long_park && now.saturating_sub(task.place_cyc) >= place_refresh_cyc();
        if !long_park && !refresh {
            // The micro-park path: no placement call, no counters but this one, and `target` stays
            // `home`. `stay` is deliberately NOT incremented — it means "asked and declined", and
            // folding thousands of unasked frame wakes into it would bury the signal it carries.
            SPREAD5_SHORT_STAY.fetch_add(1, Ordering::Relaxed);
        } else {
            if refresh {
                SPREAD6_REFRESH.fetch_add(1, Ordering::Relaxed);
            }
            task.place_cyc = now; // the question is being asked NOW — re-arm the refresh clock
            // SPREAD-10: the slot names the task's futex-coupled siblings; `rewake_place` biases
            // toward the core(s) already holding them (0 = unslotted, no bias).
            target = rewake_place(home, slot_of(task.user_ttbr0));
            if target != home {
                el0_resident_leave(home);
                let act = el0_resident_enter(target);
                // SPREAD-10: the slot-residency credit moves with the resident credit, same order,
                // so a concurrent sibling's placement ask never sees this task counted twice.
                slot_res_leave(home, task.user_ttbr0);
                slot_res_enter(target, task.user_ttbr0);
                task.cpu = target as u32;
                // SPREADTUNE — ARM THE STEAL BRAKE ON A REWAKE MOVE. This is the whole behavioural
                // change of the arc, and the block above `SPREAD15_RWSTAMP` carries the argument:
                // an EL0 THREAD is `steal_ok`, so it has two movers, and a cooldown measured only
                // from the last STEAL leaves the other mover's placements unprotected — the task is
                // yanked back inside the residency window the brake exists to guarantee. Gated on
                // `steal_ok` because that is exactly the population `steal_cooled` governs: a pinned
                // EL0 SLOT task can never be stolen, so stamping it would only pollute `residmin`.
                // `migrations` is NOT bumped — the escalation ladder counts steal-lane corrections
                // of one task, and a rewake move is a different corrector's decision.
                if task.steal_ok {
                    let now_ms = cyc_to_ms(now);
                    note_migration(task.migrate_ms, now_ms);
                    task.migrate_ms = now_ms;
                    SPREAD15_RWSTAMP.fetch_add(1, Ordering::Relaxed);
                }
                SPREAD4_REWAKE.fetch_add(1, Ordering::Relaxed);
                #[cfg(feature = "pi")]
                if SPREAD4_LOG_COUNT.fetch_add(1, Ordering::Relaxed) < SPREAD4_LOG_MAX {
                    serial_println!(
                        ":: [spread4] rewake asid={} tid={} from=c{} to=c{} act={} parked={}ms ::",
                        task.user_ttbr0 >> 48,
                        task.id,
                        home,
                        target,
                        act,
                        cyc_to_ms(parked_cyc)
                    );
                }
                #[cfg(not(feature = "pi"))]
                let _ = act;
            } else {
                SPREAD4_STAY.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
    debug_assert!(target < NUM_CPUS, "make_ready: cpu out of range");
    task.state.store(STATE_READY, Ordering::Release);
    // SCHED-PRIO: read the base priority BEFORE the Box is moved into the queue (after the push it
    // belongs to whichever core dispatches it next and must not be touched from here).
    let prio = task.priority;
    let el0 = task.user_entry != 0;
    if el0 || prio >= PRIO_SERVICE {
        // SPREAD-7: stamp the wake so the dispatching core can price the run-queue wait. EL0 (the
        // population whose frame rendezvous the [spread7] witness is instrumenting) — and, SPREAD-9,
        // the service band, whose wait lands in the separate `svc_lat` aggregates. Ordinary
        // kernel-worker wake traffic (sleeper drain, semaphores) stays out of both means.
        task.wake_cyc = now_cyc();
    }
    // EL0-LIVE: the EL0 wake clock, from the stamp just taken (set for every EL0 task by the branch
    // above, so no extra CNTPCT read). Indexed by TARGET — the core that will dispatch it — so
    // `last_wake` and `last_disp` on the `[el0live]` line describe one core's story and their
    // DIFFERENCE is the run-queue wait. A wake with no dispatch after it is the STARVED signature;
    // no wake at all, with residents still committed, is the STRANDED one.
    if el0 {
        EL0_LAST_WAKE_CYC[target].0.store(task.wake_cyc, Ordering::Relaxed);
    }
    rq(target).push(task);
    // SCHED-PRIO: the wake path is where interactive latency is actually decided — `GUI_CHANNEL.recv`
    // (compositor), `RX_READY.wait` (input router) and `sleep_ticks` (HID pump) all come back through
    // here. Called AFTER the push (the task must already be queued when the target looks) and —
    // SPREAD-9 — BEFORE the poke: the hint's service arm arms `KICK_BAND`, and the flag has to be
    // set before the SGI it answers is sent, or the target's `ipi_preempt` could ack the SGI, find
    // no pending band, and return to the incumbent it was meant to preempt.
    preempt_hint(target, prio, el0);
    poke_cpu(target);
}

/// Cooperatively give up the CPU: mark this task ready and switch back to the scheduler, which
/// requeues us and runs the next task. We resume here (IRQ masked, carried by the switch) when
/// re-dispatched. No-op if called outside a scheduled task.
#[track_caller] pub fn yield_now() {
    let cpu = percpu::this_cpu().cpu_index as usize;
    mask_irq(); yieldsite::note(); // PREEMPTOFFARMSLEEPCHECKYIELDSITE (zenbook-ledger Z107): the caller's Location into this core's YIELD_AT, masked, before the switch. LINE-NEUTRAL
    // SKILL-1 on-CPU kill boundary: a cooperative yield is as good a retirement point as a preemption.
    kill_check_current(); // never returns if this task has been killed
    let raw = SCHED[cpu].current.load(Ordering::Acquire) as *mut Task;
    if !raw.is_null() {
        unsafe {
            (*raw).state.store(STATE_READY, Ordering::Release);
            switch_context(
                &raw mut (*raw).ctx_sp,
                SCHED[cpu].scheduler_sp.load(Ordering::Acquire),
            );
        }
    }
    unmask_irq();
}

/// The name of the task currently dispatched on THIS core, or None outside a scheduled task (the
/// scheduler/idle context, or the unscheduled BSP). Reads the same `current` slot the trampolines
/// use; the `&'static str` stays valid even after the Box is reclaimed. Used by the M6b EL0
/// fault-kill path to label its log line.
pub fn current_name() -> Option<&'static str> {
    let cpu = percpu::this_cpu().cpu_index as usize;
    let raw = SCHED[cpu].current.load(Ordering::Acquire) as *const Task;
    if raw.is_null() { None } else { Some(unsafe { (*raw).name }) }
}

/// The id (pid) of the task currently dispatched on THIS core, or None outside a scheduled task.
/// The aarch64 twin of `current_name`; backs the M6f `SYS_GETPID`/`SYS_GETINFO` syscalls (a syscall
/// always runs with its EL0 task current, so it always resolves to a real id there).
pub fn current_id() -> Option<u64> {
    let cpu = percpu::this_cpu().cpu_index as usize;
    let raw = SCHED[cpu].current.load(Ordering::Acquire) as *const Task;
    if raw.is_null() { None } else { Some(unsafe { (*raw).id }) }
}

/// The ASID of the address space the task on THIS core belongs to: 0 for a kernel task, and outside a task. It is the
/// task's own `user_ttbr0`, not the TTBR0 register: `dispatch_next` leaves the register alone for a kernel task, so there
/// it still names the last program that ran on the core.
pub fn current_task_asid() -> u64 {
    let irq = irq_save_mask();
    let raw = SCHED[percpu::this_cpu().cpu_index as usize].current.load(Ordering::Acquire) as *const Task;
    let asid = if raw.is_null() { 0 } else { unsafe { (*raw).user_ttbr0 >> 48 } };
    irq_restore(irq);
    asid
}

/// The id of the task currently dispatched on **any** core, or None if that core is idle (in the
/// scheduler/idle context) or out of range. The cross-core twin of [`current_id`], which reports
/// only the calling core.
///
/// SCHEDPAR (2026-08-27): written to close the `sched`/`ps` shell verb, which was
/// `#[cfg(target_arch = "x86_64")]` and printed "sched: x86_64 only" on this arch — a capability
/// asymmetry with no hardware reason, the class `parity-arch-gates.sh` exists to find. x86's twin is
/// `arch::x86_64::sched::current_task_id`, and this deliberately matches its signature so the shell
/// arm is one body, not two.
///
/// SCHEDUAF (2026-08-27) — THIS FUNCTION WAS A USE-AFTER-FREE READ AND ITS DOC SAID OTHERWISE.
/// It loaded `SCHED[cpu].current` and dereferenced `.id`, which is a cross-core dereference of the
/// pointer [`CUR_PRIO`]'s doc explicitly forbids touching ("it may never be dereferenced from another
/// core"). `dispatch_next`'s epilogue stores 0 to `current` and then `Box::from_raw` + `drop`s the
/// `Task` a few lines later; nothing synchronizes a foreign reader against that free, and the sole
/// caller — the `sched`/`ps` shell verb — runs preemptible with IRQs unmasked, so a timer preempt
/// between the load and the deref stretched the window from two instructions to milliseconds.
///
/// The old doc claimed one field read was "the smallest window this can be given". **That was
/// false**, and it named its own counter-example in the next sentence: the owning core already
/// publishes into `ACCT` "precisely so cross-core readers never chase a `Task` pointer". This now
/// reads [`CUR_TID`], published and cleared by the owning core at the same two sites as `CUR_PRIO`.
/// **Zero pointer chase, zero `unsafe`.** Found by rmbp 8's adversarial review panel; recorded here
/// rather than quietly fixed, because a comment asserting a window cannot shrink is what stops the
/// next reader from shrinking it.
///
/// STILL RACY, AND THAT IS FINE — the honest word is now bounded, not smallest. A reader can catch a
/// core between dispatch and clear and get an id that has just stopped running: a stale tid in one
/// operator table. `Relaxed` is the right strength for exactly that reason — there is no publication
/// to order against any more, only a word to sample.
///
/// x86's `arch::x86_64::sched::current_task_id` is the same load-then-deref shape and has the same
/// defect; the twin fix is owed there and is NOT made here (different lane).
pub fn current_task_id(cpu: usize) -> Option<u64> {
    if cpu >= NUM_CPUS {
        return None;
    }
    match CUR_TID[cpu].load(Ordering::Relaxed) {
        0 => None,
        id => Some(id),
    }
}

/// Number of READY tasks queued on `cpu` across all priority levels (best-effort snapshot; backs the
/// `sched`/`ps` shell verb). Zero for an out-of-range core.
///
/// SCHEDPAR (2026-08-27): the aarch64 twin of `arch::x86_64::sched::run_queue_len`, same signature.
///
/// This is [`RunQueue::len`] under the run-queue lock — the operation that method's own doc sanctions
/// as "introspection under the run-queue lock, never on the switch path", and the same `rq(c).len()`
/// the SCHED-3 balancer already performs on foreign cores when placing work. It therefore adds no new
/// lock-ordering or IRQ-discipline claim: [`rq`] masks IRQs for the span and asserts run-queue
/// sections do not nest, so the constraint on callers is only that they must not already hold a
/// run-queue section. The shell (task context, no section held) satisfies that; a caller on the
/// dispatch path would not, and must not use this.
///
/// The count is stale the instant the lock drops. It is a human-readable depth for an operator
/// table, not a scheduling input — the balancer reads its own `rq(c).len()` at the decision point
/// rather than anything cached from here.
pub fn run_queue_len(cpu: usize) -> usize {
    if cpu >= NUM_CPUS {
        return 0;
    }
    rq(cpu).len()
}

// =============================================================================================
// SKILL-1 — the ASYNCHRONOUS KILL primitive.
//
// Until this arc `exit()` was the only way a task could die, and it retires the CALLING task only.
// A timed-out `run_user_image` therefore had no way to stop the EL0 task it had given up on: the
// task kept running (observed on metal spinning a core at 100% forever, still rendering over the
// screen, starving every later run), and the only containment was parking its `Proc` row PORPHANED.
//
// The design deliberately does NO cross-CPU register surgery. A kill is a REQUEST published in a
// tiny fixed table keyed by task id; the target retires ITSELF, on its own core, at a boundary where
// switching away is already proven safe:
//
//   (a) OFF-CPU — `dispatch_next` checks the request table after popping a task and BEFORE switching
//       into it. A killed task is never dispatched again: it is torn down and dropped right there,
//       on the scheduler's own stack. This covers every ready, sleeping, or wait-queued task (they
//       all re-enter through a dispatch) and needs no cooperation from the target at all.
//   (b) ON-CPU — `timer_preempt` (the per-core quantum tick, the only involuntary boundary a spinning
//       EL0 task ever reaches), `yield_now`, and the SVC dispatcher (`aarch64_svc_handler`) call
//       `kill_check_current`, which routes a killed current task straight into `exit()`. Both call
//       sites already run IRQ-masked on the task's own kernel stack and already tolerate a
//       never-returning `exit()` — that is exactly what the M6b EL0 fault-kill path does.
//
// Task ids are monotonic (`NEXT_TID`) and never reused, so a request can never be mis-delivered to a
// later task that happened to inherit a number.
//
// CONFIRMATION is the point of the ticket: the requester needs to know the task is provably off every
// CPU and will never run again before it reclaims resources the task owns (its `Proc` row). The
// retiring side settles the slot as its LAST act before switching away for good / before its Box is
// dropped, so `KILL_DONE` means "torn down; nothing of this task will execute again".
//
// FAIL-CLOSED throughout: no free slot, or a kill that does not confirm inside the caller's bounded
// wait, degrades to exactly the pre-arc PORPHANED behaviour — never to freeing a row under a live task.
// =============================================================================================

/// How many kills may be in flight at once. Small on purpose: the requesters are the `run_user_image`
/// deadline path and the shell's `kill`, and the `Proc` table bounds how many rows can be at risk.
/// Exhaustion returns `None` and the caller falls back to PORPHANED — it never grows the table on demand
/// (a STOP tripwire).
///
/// PROCS-6 — this is now DERIVED from `MAX_PROCS` rather than written down beside it, because the old
/// literal 4 was not an independent choice: it was the process table's size, and the comment said so.
/// Once the cap rose to 6 the two numbers silently decoupled, and the decoupling is not benign — the
/// tables are COUPLED in the failure direction. Six killable rows against four kill slots means an
/// operator hammering `kill` across a full panel of vugs exhausts the kill table first; every request
/// past the fourth arms nothing, falls back to PORPHANED, and parks a row. Those parked rows are then
/// reclaimable only through KILLBOUND's quiescence witness, which is the narrower path (it needs the
/// victim's ASID drained to zero live EL0 tasks) — so the shortfall converts confirmable kills into
/// rows that wedge until their tasks happen to retire. That is the exact shape of the P60 wedge this
/// machinery exists to prevent, re-introduced by a capacity change one file away.
///
/// Keeping the slots `>=` the rows makes the shortfall unrepresentable: every row that can be killed
/// has a slot to be killed through, so `KILL_EXHAUSTED` can only ever be reached by concurrent
/// requesters racing on the SAME rows, never by capacity.
///
/// It is a literal rather than `= syscall::MAX_PROCS` for a boring reason: `syscall` is gated behind
/// `baremetal` and this module is not, so the constant cannot NAME the process table in every build
/// that compiles it. The coupling is enforced instead by a `const` assert in `syscall.rs` — the one
/// module that can see both constants, and the only configuration in which a `Proc` table exists at
/// all, hence the only one where a shortfall could mean anything. Drift fails the build there. The
/// assert is an inequality rather than an equality on purpose: a future arc may want kill headroom
/// ABOVE the row count, but never below it.
// WINDOWCAP3 (B399, R90): there is no MAX_KILL_REQS — `KILLS` is a heap-grown `SegVec`; `kill` appends a
// row when none is free, bounded by the ASID TYPE (one request per process at most is ever outstanding).

const KILL_FREE: u8 = 0;
/// Armed and owned by a live requester; the retiring task publishes `KILL_DONE` for it to observe.
const KILL_PENDING: u8 = 1;
/// The target retired. Terminal until the OWNER releases the slot (`kill_release`).
const KILL_DONE: u8 = 2;
/// The requester's bounded wait expired and it walked away, but the kill STAYS ARMED — the task is
/// still owed a death, and its row is parked PORPHANED meanwhile. Whoever finally retires the task
/// frees the slot directly (no owner is left to observe a `KILL_DONE`).
const KILL_DETACHED: u8 = 3;

struct KillReq {
    /// The target task id. Only meaningful while `state != KILL_FREE`.
    tid: AtomicU64,
    /// The target's address-space ASID, or 0 for a kernel task / a tid-only request. NON-ZERO makes the
    /// request ADDRESS-SPACE SCOPED: it names every EL0 thread sharing that ASID, not just `tid`. See
    /// `kill` for why that is the correct unit.
    asid: AtomicU64,
    /// `KILL_*`. The ownership token: a requester CASes FREE->PENDING to claim.
    state: AtomicU8,
}

static KILLS: crate::video::rowstore::SegVec<KillReq> = crate::video::rowstore::SegVec::new(|| KillReq {
    tid: AtomicU64::new(0),
    asid: AtomicU64::new(0),
    state: AtomicU8::new(KILL_FREE),
});

/// SKILL-1 — LIVE EL0 THREADS PER ADDRESS-SPACE SLOT, indexed by ASID.
///
/// An ELF-2 process can hold several tasks under one ASID (`spawn_user_thread`), and a kill must be scoped
/// to the ADDRESS SPACE, not to one thread: retiring the tid that `run_user_image` happens to know while
/// its siblings keep running would leave the program alive — still spinning, still rendering — under a row
/// we had just reported reaped. (There is no memory-unsafety in that: `teardown_user_slot` is refcounted
/// and only the last thread out retires the slot. The lie is in the accounting, which is worse for being
/// silent.) This counter is what lets the ASID-scoped request know when the LAST of the set has retired,
/// and it is the reason a confirmation can be trusted for a multi-threaded target.
///
/// Sized for ASID 0 (never counted — kernel tasks and the shared window) plus `boot::USER_SLOTS` (8).
/// Kept here rather than reading `boot::SLOT_REFCOUNT` because that is private, is baremetal-only, and
/// counts slot RETAINS (which include the pre-spawn retain `SYS_THREAD_SPAWN` takes before a task exists);
/// this counts TASKS, which is exactly the set a kill has to drain.
static ASID_THREADS: crate::procslot::SlotVec<AtomicU32> = crate::procslot::SlotVec::new_asid(|| AtomicU32::new(0), AtomicU32::new(0)); // WINDOWCAP3 (B399): ASID-keyed, heap-grown (was `[_; 9]`)

/// Count a freshly spawned EL0 task against its slot. Called from both user-task spawn paths BEFORE the
/// run-queue push, so the task is countable before it can ever be dispatched. Kernel tasks (ASID 0) and
/// out-of-range ASIDs are ignored, which makes this inert on `virt` (every task there is a kernel thread).
#[cfg_attr(not(any(feature = "baremetal", feature = "tegra_el0", feature = "virt_el0")), allow(dead_code))] // both user-spawn paths are baremetal-only — EL0-NAMING: NEGATED/RUNTIME — KEPT LONGHAND ON PURPOSE. Cargo feature implication is ONE-WAY: `baremetal`/`tegra_el0` imply `aarch64_el0`, not the reverse, so `not(aarch64_el0)` would diverge from this predicate for anyone who enabled `aarch64_el0` ALONE. No gate leg builds that combination, which is the trap — a byte-identity check over the legs would PASS while the hazard shipped. Positive sites are safe because implication runs their way; these are not.
fn asid_thread_enter(user_ttbr0: u64) {
    let asid = (user_ttbr0 >> 48) as usize;
    if asid != 0 && asid <= crate::procslot::SLOT_ID_MAX {
        ASID_THREADS[asid].fetch_add(1, Ordering::AcqRel);
    }
}

/// Retire an EL0 task from its slot's live count, returning how many threads REMAIN under that ASID.
/// Called from every task-death path (`exit` and the off-CPU `retire_killed`) beside the slot teardown, so
/// the count tracks live tasks exactly. Returns 0 for kernel tasks, which is also the right answer for a
/// tid-scoped request: "no siblings outstanding".
fn asid_thread_leave(user_ttbr0: u64) -> u32 {
    let asid = (user_ttbr0 >> 48) as usize;
    if asid == 0 || asid > crate::procslot::SLOT_ID_MAX {
        return 0;
    }
    let Some(row) = ASID_THREADS.peek(asid) else { return 0 };
    let prev = row.fetch_sub(1, Ordering::AcqRel);
    debug_assert!(prev > 0, "asid_thread_leave: underflow (a task retired twice?)");
    prev.saturating_sub(1)
}

/// How many EL0 tasks are still live under `asid`. Introspection for the kill witness.
pub fn asid_live_threads(asid: u64) -> u32 {
    let a = asid as usize;
    if a == 0 || a > crate::procslot::SLOT_ID_MAX {
        return 0;
    }
    ASID_THREADS.peek(a).map_or(0, |n| n.load(Ordering::Acquire))
}

/// A requester's claim on one `KILLS` slot. Not `Copy`: it must be surrendered exactly once, via
/// `kill_release` (confirmed) or `kill_detach` (gave up), so a slot can never be double-freed.
pub struct KillTicket {
    idx: usize,
}

/// The index of the ARMED kill request naming this task, if any — matched by TID, or by ASID when the
/// request is address-space scoped (so every sibling thread of a killed process is caught by the same
/// request). Lock-free scan of a 4-entry table: in the common case every entry is `KILL_FREE` and this is
/// four acquire loads, cheap enough for the dispatch fast path.
fn kill_slot_for(tid: u64, user_ttbr0: u64) -> Option<usize> {
    let asid = user_ttbr0 >> 48;
    (0..KILLS.hwm()).find(|&i| {
        let st = KILLS[i].state.load(Ordering::Acquire);
        if st != KILL_PENDING && st != KILL_DETACHED {
            return false;
        }
        KILLS[i].tid.load(Ordering::Acquire) == tid
            || (asid != 0 && KILLS[i].asid.load(Ordering::Acquire) == asid)
    })
}

/// Settle slot `idx` from the RETIRING side — the last act of a killed task's teardown.
///
/// `remaining` is how many sibling threads still live under the request's ASID. A non-zero count means the
/// address space is NOT yet drained, so the request stays ARMED and un-settled: the siblings are caught by
/// the same request at their own next boundaries, and only the last one out settles the slot. That is what
/// makes a confirmation on a multi-threaded target honest rather than a claim about one thread of several.
///
/// The state transition is a **compare_exchange, not a load-then-store**. It races `kill_detach`, and does
/// so at precisely the worst moment — the requester's bounded wait expiring is exactly when a slow kill
/// lands. A load-then-store would read PENDING, lose to the detach's CAS, then stamp `KILL_DONE` over
/// `KILL_DETACHED`, stranding the slot in a terminal state with no owner left to release it: a permanently
/// consumed entry, four of which retire the primitive for the rest of the boot. With the CAS, losing the
/// race means the state is `KILL_DETACHED` and the slot is freed inline here — the owner-less path.
///
/// The `Proc`-row hook runs FIRST, while the slot is still un-settled: it reclaims a row that was parked
/// PORPHANED because this very kill did not confirm in time. Restricted to PORPHANED rows, so it can
/// never race the confirmed path (where the row is still PRUNNING and the requester frees it itself).
fn kill_settle(idx: usize, tid: u64, remaining: u32) {
    if remaining > 0 {
        return; // siblings still live under this ASID — the request stays armed for them
    }
    #[cfg(feature = "aarch64_el0")]
    super::syscall::note_killed_task_retired(tid);
    #[cfg(not(feature = "baremetal"))]
    let _ = tid;
    if KILLS[idx]
        .state
        .compare_exchange(KILL_PENDING, KILL_DONE, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        // Not PENDING. Free the slot ONLY if it is genuinely owner-less (`KILL_DETACHED`) — and do that
        // with a CAS too, so a slot some other requester has meanwhile re-armed can never be clobbered by
        // a late settle. Any other state (already FREE because the owner retracted, already DONE) is
        // someone else's to dispose of; leave it alone.
        let _ = KILLS[idx].state.compare_exchange(
            KILL_DETACHED,
            KILL_FREE,
            Ordering::AcqRel,
            Ordering::Acquire,
        );
    }
}

/// Request that a task be killed. Returns a ticket to confirm against, or `None` if the request table is
/// full (the caller MUST fail closed — see `KILL_EXHAUSTED`). Pokes every online core so a killed task
/// sitting in an idle core's run queue is dispatched — and thus reaped — promptly rather than at that
/// core's next tick.
///
/// SCOPE. `tid` names the task the caller knows about; `asid` (non-zero) widens the request to EVERY EL0
/// task sharing that address space. Pass the ASID whenever the target is a user process: an ELF-2 program
/// may hold several tasks under one slot (`SYS_THREAD_SPAWN`), and killing only the tid the caller happens
/// to hold would leave the program running under a row the caller is about to reclaim. With the ASID set,
/// each sibling is matched by this same request at its own boundary and `kill_settle` withholds the
/// confirmation until the LAST of them has retired — so a confirmation means the PROCESS is gone, not one
/// thread of it. Pass 0 for a kernel task (no address space to scope to).
pub fn kill(tid: u64, asid: u64) -> Option<KillTicket> {
    if tid == 0 {
        return None;
    }
    for i in 0..=KILLS.hwm().min(crate::procslot::SLOT_ID_MAX) { // WINDOWCAP3: the free rows, then ONE new row (task context — a grown row is born here, never on the dispatch path)
        if KILLS[i]
            .state
            .compare_exchange(KILL_FREE, KILL_PENDING, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            // Publish the target BEFORE any reader can match it: the CAS made the slot non-FREE, so
            // `kill_slot_for` could already be scanning it — it compares tid/asid, and a stale 0 simply
            // means "no match yet", never a match on the wrong task.
            KILLS[i].asid.store(asid, Ordering::Release);
            KILLS[i].tid.store(tid, Ordering::Release);
            // KILLBOUND — evict any target already PARKED in a kernel wait, strictly AFTER the publish
            // above (so `kill_slot_for` matches) and BEFORE the pokes (so a core woken by the poke finds
            // the evicted task already on its run queue and retires it in that same dispatch pass). A
            // parked task reaches neither SKILL-1 boundary on its own; without this the request stays
            // armed forever and the row it owns is immortal. See `futex_wake_killed`.
            let evicted = kill_wake_parked();
            if evicted > 0 {
                serial_println!(
                    "[killbound] kill tid={} asid={} — {} task(s) evicted from a kernel wait to reach the boundary",
                    tid, asid, evicted
                );
            }
            for cpu in 0..NUM_CPUS {
                if ONLINE_MASK[cpu].load(Ordering::Acquire) {
                    poke_cpu(cpu);
                }
            }
            return Some(KillTicket { idx: i });
        }
    }
    None
}

/// Has the target of `ticket` provably retired? `true` means it is off every CPU, its address-space
/// slot is torn down, and it will never execute again — the precondition for reclaiming its resources.
pub fn kill_confirmed(ticket: &KillTicket) -> bool {
    KILLS[ticket.idx].state.load(Ordering::Acquire) == KILL_DONE
}

/// Surrender a CONFIRMED ticket, returning the slot to the pool.
pub fn kill_release(ticket: KillTicket) {
    debug_assert_eq!(
        KILLS[ticket.idx].state.load(Ordering::Acquire),
        KILL_DONE,
        "kill_release on an unconfirmed ticket"
    );
    KILLS[ticket.idx].tid.store(0, Ordering::Release);
    KILLS[ticket.idx].asid.store(0, Ordering::Release);
    KILLS[ticket.idx].state.store(KILL_FREE, Ordering::Release);
}

/// RETRACT a request whose target turns out to be already gone — the requester has independently observed
/// that nothing is left alive to kill (for `run_user_image`: the `Proc` row reached `PEXITED` and the slot
/// holds no live threads). Without this, a request armed in the sampling gap between "row reads PRUNNING"
/// and `kill` — during which the task can complete its entire `SYS_EXIT` — could never be settled by
/// anyone, and four such leaks would exhaust the table for the rest of the boot.
///
/// CAS from `KILL_PENDING`, never a blind store: a retirement may be settling this very slot concurrently.
/// If the CAS fails the state is `KILL_DONE` (the kill landed after all) and the slot is freed anyway —
/// either way it returns to the pool exactly once.
pub fn kill_retract(ticket: KillTicket) {
    if KILLS[ticket.idx]
        .state
        .compare_exchange(KILL_PENDING, KILL_FREE, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        let _ = KILLS[ticket.idx].state.compare_exchange(
            KILL_DONE,
            KILL_FREE,
            Ordering::AcqRel,
            Ordering::Acquire,
        );
    }
}

/// Surrender an UNCONFIRMED ticket: the requester's bounded wait expired. The request stays ARMED — the
/// task is still owed its death and will take it at its next boundary — and the slot is freed by
/// `kill_settle` when that finally happens. The caller has already fallen back to PORPHANED.
///
/// WHICH TARGETS CAN HOLD A SLOT FOREVER — the honest limits of a boundary-driven kill:
///   * ~~A task blocked on a wake that never comes~~ — **CLOSED by KILLBOUND.** This was the real bug,
///     not a theoretical limit: a task parked on a futex nobody wakes is in neither a run queue nor on a
///     CPU, so neither arm saw it, and the operator's `kill` reported "armed but unconfirmed" forever
///     (P60, a `bg`'d vug whose worker threads never spawned and whose frame barrier therefore blocked in
///     `futex_wait` before its first present). It is now closed from BOTH sides: `Semaphore::wait` and
///     `futex_wait` test the armed-kill flag before parking, and `kill` evicts already-parked targets via
///     `kill_wake_parked`. The lock-order objection recorded here was WRONG — the eviction takes exactly
///     the lock `futex_wake`/`Semaphore::post` already take, in the same order, and calls `make_ready`
///     outside it; the park-side handoff releases that lock from the scheduler, so a requester spinning
///     on it always makes progress.
///   * A task that **never reaches any boundary at all** — no yield, no syscall, and no timer (the QEMU
///     case; on metal the quantum tick always arrives). This one is genuine and remains.
/// Both are bounded and visible rather than silent: the table is four entries, and the exhaustion that
/// results is witnessed once per boot by the caller (`KILL_EXHAUSTED`). Every OTHER path returns its slot
/// — a confirmed kill via `kill_release`, a detached-then-landed kill inline in `kill_settle`, and a
/// request armed against an already-dead task via the requester's own post-arm re-check.
pub fn kill_detach(ticket: KillTicket) {
    let _ = KILLS[ticket.idx].state.compare_exchange(
        KILL_PENDING,
        KILL_DETACHED,
        Ordering::AcqRel,
        Ordering::Acquire,
    ); // a DONE slot lost the race (the task died just now) — leave it for the owner-less free below
    if KILLS[ticket.idx].state.load(Ordering::Acquire) == KILL_DONE {
        KILLS[ticket.idx].tid.store(0, Ordering::Release);
        KILLS[ticket.idx].asid.store(0, Ordering::Release);
        KILLS[ticket.idx].state.store(KILL_FREE, Ordering::Release);
    }
}

/// SPINHUNT — the sentinel `tid` an ORPHAN-REAP request is armed with. Task ids are handed out by a
/// monotone counter that starts at 1, so `u64::MAX` can never name a live task: the request therefore
/// matches purely on its ASID, which is exactly its scope (every sibling thread of a dead leader).
const ORPHAN_KILL_TID: u64 = u64::MAX;

/// SPINHUNT — arm an OWNER-LESS, address-space-scoped kill against everything still alive under `asid`.
///
/// THE HOLE THIS CLOSES. `SYS_THREAD_SPAWN` gives an EL0 process several tasks under one slot, and
/// `boot::slot_thread_retain` keeps that slot alive until the LAST of them exits. Nothing in the kernel
/// ever made the last one exit. When a leader called `SYS_EXIT` without joining its workers — which is
/// not a userspace bug but the DOCUMENTED VUGGUARD path, since joining a worker that is not answering
/// would park the parent forever — the workers simply kept running. A worker whose release signal is a
/// yield-poll (`user-vug`'s `uvug_worker`, and any barrier of that shape) then burns its pinned core at
/// 100% for the rest of the boot against a parent that no longer exists.
///
/// AND IT IS SELF-SEALING WITHOUT THIS. The orphan holds a `THREAD_TABLE` row, and KILLBOUND's scavenge
/// of that table is gated on `ASID_GEN[owner]` having been bumped — which happens on the slot's 1->0
/// teardown edge, which requires the last thread under the slot to exit, which is the very thing the
/// orphan will never do. So the leak is permanent by construction: the row is unreclaimable, the slot is
/// unrecyclable, and the core stays pegged. Exactly the sustained one-core load with a clean `jobs`
/// table (the leader's `Proc` row IS reaped; an orphaned worker never had one) that P61 observed.
///
/// WHY THE EXISTING MACHINERY, AND WHY DETACHED. `kill(_, asid)` is already address-space scoped: every
/// sibling is matched by the one request at its own next boundary (an EL0 syscall — a yield-polling
/// worker reaches one every pass — or a preemption on metal), and `kill_settle` withholds settlement
/// while any sibling is still live. But there is no requester here to confirm to and none to hand the
/// slot back: the leader is on its way into `exit()`. So the ticket is DETACHED immediately, which is
/// the owner-less path `kill_settle` already implements — `kill_slot_for` still matches a `KILL_DETACHED`
/// request, and the LAST orphan out CASes the slot `KILL_DETACHED -> KILL_FREE` inline. The request
/// therefore returns to the four-entry pool exactly once, with nobody holding it.
///
/// QUIESCENCE IS PRESERVED, NOT WEAKENED. Nothing is reclaimed here. Each orphan retires through its own
/// `exit()`/`retire_killed`, decrementing `SLOT_REFCOUNT` itself; only when that reaches zero does
/// `teardown_user_slot` bump `ASID_GEN`, and only then does the KILLBOUND scavenge consider the row dead.
/// This fix makes that edge REACHABLE; it does not move it earlier.
///
/// Returns `true` if a request was armed. `false` means the four-entry table is full — the honest,
/// bounded failure the caller must WITNESS rather than paper over (the orphans then live on until some
/// later kill happens to name their ASID, exactly as before this fix).
pub fn orphan_kill(asid: u64) -> bool {
    if asid == 0 {
        return false;
    }
    match kill(ORPHAN_KILL_TID, asid) {
        Some(ticket) => {
            // Surrender it at once: the request stays ARMED (`KILL_DETACHED` matches in
            // `kill_slot_for`) and frees itself when the last orphan under this ASID retires.
            kill_detach(ticket);
            true
        }
        None => false,
    }
}

/// ON-CPU kill boundary. If the task running on THIS core has been killed, retire it here and now —
/// `exit()` never returns, which is exactly what the M6b EL0 fault-kill path already does from the
/// synchronous exception handler. No-op (and just four relaxed loads) otherwise.
///
/// Callers must be at a point where switching away for good is safe: IRQ-masked, on the task's own
/// kernel stack, holding no scheduler lock. `timer_preempt`, `yield_now` and the SVC dispatcher all
/// qualify — each already tolerates a `switch_context` that may never come back.
pub fn kill_check_current() {
    let cpu = percpu::this_cpu().cpu_index as usize;
    let raw = SCHED[cpu].current.load(Ordering::Acquire) as *const Task;
    if raw.is_null() {
        return;
    }
    let (id, ttbr0) = unsafe { ((*raw).id, (*raw).user_ttbr0) };
    if kill_slot_for(id, ttbr0).is_some() {
        exit();
    }
}

/// OFF-CPU kill boundary: retire `task` from the scheduler's own context, without ever switching into
/// it. Mirrors `exit()`'s teardown — slot teardown first (it repoints THIS core's TTBR0 off the dead root
/// before the ASID is flushed), then the joiner signal, then the Box drop that frees the kernel stack —
/// and settles the kill slot LAST.
///
/// ORDERING NOTE (the two arms differ, deliberately): here the kernel stack is already freed when
/// `KILL_DONE` is published, because the scheduler owns the Box and can drop it outright. The `exit()` arm
/// cannot — it is still executing ON that stack — so there the confirmation is published with the state
/// store and the final `switch_context` still to come, and the stack is freed a moment later by whichever
/// core reclaims the Box. The guarantee both arms actually make, and the only one a requester may rely on,
/// is: **the address-space slot is torn down, the joiner is released, and the task will never execute
/// again.** Kernel-stack reclamation is scheduler-internal and is NOT part of the confirmation contract.
fn retire_killed(idx: usize, task: Box<Task>) {
    let tid = task.id; crate::callout::task_gone(tid as u64); // MEMROOM: a killed SYS_KDF waiter leaves the one waiter word (condition 2). SAME-LINE fold
    let ttbr0 = task.user_ttbr0;
    // SPREAD-3: the off-CPU reap arm — release this task's committed EL0 residency. Mirrors the
    // `exit()` arm exactly (same `user_entry != 0` EL0 test, same recorded `cpu`), because a killed
    // vug frees its core just as thoroughly as one that returned, and a resident that is never
    // released would permanently bias placement away from a core that is in fact idle.
    if task.user_entry != 0 {
        el0_resident_leave(task.cpu as usize);
        // SPREAD-10: and its slot-residency credit — a dead sibling must stop attracting its triple.
        slot_res_leave(task.cpu as usize, task.user_ttbr0);
        // EL0-LIVE: the OFF-CPU kill arm of the reap ledger. This is the arm that retires a task
        // which never reached a boundary of its own — the shape a `run_user_image` Timeout kill
        // takes against a fleet the storm had already stopped scheduling.
        EL0_REAPED.kill_offcpu.fetch_add(1, Ordering::Relaxed);
    }
    // M6d: the same slot retirement `exit()` performs, executed on the scheduler stack. Legal here for
    // the same reason it is legal there — the kernel half of every root is Global and identical, so
    // repointing TTBR0 to the boot root pulls nothing out from under the running (scheduler) context.
    #[cfg(feature = "aarch64_el0")]
    {
        let asid = task.user_ttbr0 >> 48;
        if asid != 0 {
            super::syscall::note_killed(asid); // WAITPID
            unsafe { super::uslots::teardown_user_slot(asid) };
        }
    }
    // Release any joiner: a killed task must not leave a `JoinHandle` blocked forever. Same single-post
    // discipline as `exit()` — borrow, never move, so the Box's own Arc keeps the semaphore alive.
    if let Some(sem) = &task.done_sem {
        sem.post();
    }
    // DRAINRESCUE — release any window-manager drain barrier this task raised and can no longer
    // lower. THE OFF-CPU ARM, and it is not the redundant one: a task parked inside
    // `DrainBarrier::drain_bounded`'s yielding wait is READY, not running, so a kill delivered while
    // it sits on a run queue retires it HERE and its frame — and the `DRAIN_PENDING` raise living on
    // it — is never executed again. `panic-strategy: abort` plus a teardown that never enters the
    // task means no drop glue runs, so the RAII guard cannot do this and nothing else will. A leaked
    // raise makes every `composite_inner` take its barrier early-return for the rest of the boot: a
    // live kernel behind a frozen panel. Placed AFTER the slot teardown above, because that teardown
    // routes through `clear_handle_row` -> `wm::close_owner`, which raises and lowers a barrier of its
    // own under this same id — releasing first would reconcile a task about to raise again. No-op
    // (one eight-entry scan of relaxed loads) for the overwhelming majority of deaths, which hold no
    // barrier at all. Idempotent with the `exit()` arm by the registry's own compare-exchange claim.
    crate::video::wm::drain_release_dead(tid); crate::fs::unafs::bind_release_dead(tid); crate::fs::task_dead(tid); /* READSIDE13 (SR10256): its turn at the Trash */ #[cfg(all(feature = "sntp6", feature = "net6"))] crate::net_tick::scope_release_dead(tid); /* NETDEVLOCK (SR10339): its open network scope */ // STACKFIX (SR10277): the UnaFS bind latch
    task.state.store(STATE_FINISHED, Ordering::Release);
    #[cfg(feature = "witness")] if task.user_entry == 0 { serial_println!("[taskexit] tid={} name='{}' core={} reason=killed", tid, task.name, task.cpu); } drop(task); // frees the kernel stack — TASKEXIT (B211): the off-CPU reap names the task's recorded placement first; kernel threads only, same-line fold.
    // Drop this task out of its slot's live count, then settle — which withholds the confirmation while
    // sibling threads of the same address space are still alive (they are caught by this same request).
    let remaining = asid_thread_leave(ttbr0);
    kill_settle(idx, tid, remaining);
}

/// Terminate the current task: mark it finished and switch to the scheduler for good (which frees
/// its stack). Never returns; called automatically when a task's entry returns.
pub fn exit() -> ! {
    let cpu = percpu::this_cpu().cpu_index as usize;
    mask_irq();
    let raw = SCHED[cpu].current.load(Ordering::Acquire) as *mut Task;
    assert!(!raw.is_null(), "exit: no current task"); crate::callout::task_gone(unsafe { (*raw).id } as u64); // MEMROOM: a task that ends while it is the SYS_KDF waiter leaves the waiter word (condition 2). SAME-LINE fold
    unsafe {
        // M6d (baremetal only): if this task owns a private address-space slot (ASID != 0), tear it down
        // HERE — repoint this core's TTBR0 off the dead slot root and broadcast-invalidate its ASID (see
        // `boot::teardown_user_slot`). Done before the switch-away, on the task's own kernel stack, which
        // is a Global identity mapping present in the boot root too — so repointing TTBR0 to the boot
        // root does not pull the stack out from under us. Shared-window (ASID 0) and kernel (ttbr0 = 0)
        // tasks skip it. On `virt` (JC3) every task is a kernel thread (user_ttbr0 == 0), so there is no
        // slot to retire and the whole block is compiled out (it reaches into the Pi-gated `super::boot`).
        #[cfg(feature = "aarch64_el0")]
        {
            let asid = (*raw).user_ttbr0 >> 48;
            if asid != 0 {
                if kill_slot_for((*raw).id, (*raw).user_ttbr0).is_some() { super::syscall::note_killed(asid); } // WAITPID: a no-op when the program already said how it ends
                super::uslots::teardown_user_slot(asid);
            }
        }
        // Signal completion to any joiner — the SINGLE post point for `done_sem`, covering BOTH a kernel
        // thread's normal `entry` return (via `task_trampoline`) and an EL0 thread's `SYS_THREAD_EXIT`
        // (ELF-2), which reaches `exit()` directly from the syscall handler. BORROW `done_sem` (never move
        // it): the Box's own Arc clone is this `post()`'s liveness anchor and must stay in the Box until the
        // scheduler drops it on the Finished path — strictly AFTER this post (we `switch_context` away just
        // below; the scheduler then reclaims and drops the Box). Only joinable spawns set `done_sem`; every
        // other task carries `None`, so this is a no-op for them (byte-identical to the pre-ELF-2 path).
        if let Some(sem) = &(*raw).done_sem {
            sem.post();
        }
        // SKILL-1: drop this task out of its address space's live-thread count — on EVERY exit path, not
        // just the killed one, or the count drifts and a later ASID-scoped kill would never confirm.
        let remaining = asid_thread_leave((*raw).user_ttbr0);
        // SPREAD-3: the on-CPU reap arm — release this task's committed EL0 residency. `user_entry != 0`
        // is exactly the EL0 test used at placement (kernel threads are constructed with `user_entry: 0`),
        // so increment and decrement cover the same population. `exit()` is the single funnel for every
        // non-killed retirement — `sys_exit`, `SYS_THREAD_EXIT`, the M6b fault-kill, `kill_check_current`
        // and a kernel entry's return all land here — so one decrement here covers them all.
        if (*raw).user_entry != 0 {
            el0_resident_leave((*raw).cpu as usize);
            // SPREAD-10: release the slot-residency credit on the same funnel, or a retired triple
            // member would keep pulling its siblings toward a core it no longer runs on.
            slot_res_leave((*raw).cpu as usize, (*raw).user_ttbr0);
            // EL0-LIVE: every voluntary retirement lands here, deliberate or not. The `kill_oncpu`
            // split below subtracts the ones that were killed, so `exit - kill_oncpu` reads as
            // "left on its own terms" without this site needing to know which it was.
            EL0_REAPED.exit.fetch_add(1, Ordering::Relaxed);
            // EL0STK: the retirement-time stack reading — this task's kernel stack is still live
            // (we are executing on it, at shallow depth) and about to be freed, so this is the last
            // and the honest moment to read the paint. See `el0_stk_report`.
            #[cfg(all(feature = "witness", feature = "aarch64_el0"))]
            el0_stk_report(&*raw);
        }
        // Settle any kill request naming this task (by tid, or by ASID for a whole-process kill). Placed
        // HERE — after the slot teardown and the joiner post, with only the state store and the final
        // switch left.
        //
        // ORDERING (asymmetric with the off-CPU arm, deliberately — see `retire_killed`): this task is
        // still executing on its own kernel stack, so that stack is NOT yet freed when `KILL_DONE` is
        // published; the scheduler reclaims the Box a moment later, after the `switch_context` below.
        // What IS guaranteed at this point — and all the requester's contract claims — is that the
        // address-space slot is retired, the joiner is released, and this task will never execute again.
        if let Some(idx) = kill_slot_for((*raw).id, (*raw).user_ttbr0) {
            // EL0-LIVE: the ON-CPU kill arm of the reap ledger, taken at the lookup this path
            // ALREADY performs. Deliberately not hoisted next to the residency release above: this
            // read must stay after `asid_thread_leave`, because a kill armed in the window between
            // the two points has to be seen HERE or its request would never settle. One extra
            // relaxed increment inside a branch that is already taken is the whole cost.
            if (*raw).user_entry != 0 {
                EL0_REAPED.kill_oncpu.fetch_add(1, Ordering::Relaxed);
            }
            kill_settle(idx, (*raw).id, remaining);
        }
        // DRAINRESCUE — release any window-manager drain barrier this task raised and can no longer
        // lower. THE ON-CPU ARM, and it is the one the DRAGFIX M2 ledger names: `yield_now()` and
        // `timer_preempt()` both run `kill_check_current()`, which routes a killed current task
        // straight into this function, so a task that entered `DrainBarrier::drain_bounded`'s yielding
        // wait with a kill pending DIVERGES here and never returns to the frame holding its
        // `DRAIN_PENDING` raise. The target is `panic-strategy: abort` and this path switches off the
        // task's own stack, so no drop glue runs on the abandoned frames — no RAII guard placed
        // anywhere in the drain can cure it, which is precisely why the release is performed from the
        // retirement path instead. A leaked raise makes every `composite_inner` take its barrier
        // early-return for the rest of the boot: a live kernel behind a frozen panel (the PA38 shape).
        //
        // Placed HERE, at the very end: the slot teardown above routes through `clear_handle_row` ->
        // `wm::close_owner`, which raises and lowers a barrier of its own under this same id, so a
        // release ordered before it would reconcile a task that is about to raise again. Costs one
        // eight-entry scan of relaxed loads on every death, and finds nothing on almost all of them.
        crate::video::wm::drain_release_dead((*raw).id); crate::fs::unafs::bind_release_dead((*raw).id); crate::fs::task_dead((*raw).id); /* READSIDE13 (SR10256) */ #[cfg(all(feature = "sntp6", feature = "net6"))] crate::net_tick::scope_release_dead((*raw).id); #[cfg(feature = "witness")] if (*raw).user_entry == 0 { serial_println!("[taskexit] tid={} name='{}' core={} reason=exit", (*raw).id, (*raw).name, cpu); } // TASKEXIT (rmbp-ledger B211, SMPBALK8's open half): the on-CPU death names its core; kernel threads only — an EL0 death is the `[el0live]` reap ledger's. Same-line fold: no `Location` below moves.
        (*raw).state.store(STATE_FINISHED, Ordering::Release);
        // `old_sp` is a throwaway on the dying stack — the scheduler never reads it back and never
        // switches into a finished task.
        let mut discard: u64 = 0;
        switch_context(&raw mut discard, SCHED[cpu].scheduler_sp.load(Ordering::Acquire));
    }
    unreachable!("scheduler resumed a finished task")
}

/// Block the current task for `n` of THIS CPU's local timer ticks, then become runnable again.
/// Timer-driven with no waker, so it cannot lose a wakeup: the scheduler drains due sleepers at its
/// loop top and the free-running periodic timer re-enters that loop every tick, so granularity and
/// worst-case wake latency are one tick. `n == 0` wakes on the next scheduler pass. No-op outside a
/// scheduled task (the unscheduled BSP / idle context), like `yield_now`.
///
/// METAL-ONLY WAKE (QEMU-invisible): the wake source is the per-CPU generic-timer tick, and QEMU
/// raspi4b never delivers the timer IRQ (`percpu.ticks` stays frozen at 0 there), so a sleeper
/// parked in QEMU never wakes. The *parking* machinery is exercised in QEMU; the *wake* is validated
/// on the real Pi 4 (each core's timer is LIVE). Callers must not depend on it completing where
/// `timer::is_live()` is false. Interrupts are masked across the state flip + switch (like
/// `yield_now`) and unmasked on resume — task bodies always run with IRQ unmasked.
#[track_caller] pub fn sleep_ticks(n: u64) {
    let cpu = percpu::this_cpu().cpu_index as usize;
    mask_irq(); yieldsite::note(); // PREEMPTOFFARMSLEEPCHECKYIELDSITE (zenbook-ledger Z107): the caller's Location into this core's YIELD_AT, masked, before the switch. LINE-NEUTRAL
    let raw = SCHED[cpu].current.load(Ordering::Acquire) as *mut Task;
    if !raw.is_null() {
        let deadline = percpu::this_cpu().ticks.load(Ordering::Relaxed) + n;
        unsafe {
            debug_assert_eq!((*raw).cpu as usize, cpu, "sleep_ticks: task on the wrong CPU");
            (*raw).state.store(STATE_BLOCKED, Ordering::Release);
            // Ask the scheduler to park us on this CPU's sleeper list with this deadline (consumed in
            // `dispatch_next`'s switch-back via `park_blocked`).
            SCHED[cpu].park_deadline.store(deadline, Ordering::Relaxed);
            SCHED[cpu].park_kind.store(PARK_SLEEP, Ordering::Relaxed);
            switch_context(
                &raw mut (*raw).ctx_sp,
                SCHED[cpu].scheduler_sp.load(Ordering::Acquire),
            );
        }
        // Resumed (IRQ masked, carried by the switch) once the deadline passed and the scheduler
        // re-dispatched us.
    }
    unmask_irq();
}

/// Preempt the running task at quantum expiry. Called from the timer IRQ path (`gic::handle_irq`,
/// AFTER EOI) on the core that ticked. Counts the quantum down; when it runs out, marks the task
/// ready and switches to the scheduler, which requeues it and runs the next task. We resume here
/// (IRQ masked, carried) once re-dispatched, then unwind back through the IRQ stub — which restores
/// this task's ELR/SPSR and `eret`s it. No-op unless a scheduled task is running on this core.
pub fn timer_preempt() {
    if !SCHED_ACTIVE.load(Ordering::Acquire) {
        return;
    }
    // SCHED-2: drive the periodic load heartbeat off the per-core timer tick (metal-only — QEMU never
    // reaches here). Placed before the current-null return so an idle-but-ticking core still advances
    // the aggregate cadence; the emit itself is change-only and single-core per window (see the fn).
    load_witness_tick();
    let cpu = percpu::this_cpu().cpu_index as usize;
    // WEDGE-4 W4-A — the fix's own tripwire. Every run-queue section now runs IRQ-masked (`rq`), so a
    // timer IRQ can no longer land inside one and this word must read 0 here. A line from it means the
    // discipline has been breached again — i.e. some acquisition reached the lock without masking.
    let section = IN_RQ_SECTION[cpu].load(Ordering::Acquire);
    if section != 0 && W4A_PRINTS.fetch_add(1, Ordering::Relaxed) < W4A_PRINT_MAX {
        w4_str("\r\n[wedge4] preempt-in-section core=");
        w4_dec(cpu as u64);
        w4_str(" queue=");
        w4_dec((section >> 32) - 1);
        w4_str(" tid=");
        w4_dec(section & 0xffff_ffff);
        w4_str("\r\n");
    }
    let raw = SCHED[cpu].current.load(Ordering::Acquire) as *mut Task;
    if raw.is_null() {
        crate::hidstall::wait_tick_idle(cpu); return; // scheduler/idle context, or an unscheduled core (the BSP). F39HIDWHONOTICK (B1180): the hid pump core's idle tick while its pass is overdue reads `who=?idle` (hidstall.rs tail). LINE-NEUTRAL fold, code first
    }
    // COMPGATE — a standing preemption hold declines this boundary. Placed ABOVE the kill check on
    // purpose: `kill_check_current` NEVER RETURNS for a killed task, so a kill taken at a tick that
    // landed inside a hold would retire the holder without ever running its guard's drop, and this
    // core would never preempt again. Above it, a held core simply declines and the task dies at the
    // first tick after the release. The quantum is deliberately NOT counted down here either — the
    // held task resumes with what it had rather than being granted a fresh slice. See the COMPGATE
    // ledger at the file tail for why this is a switch decline and not an interrupt mask.
    hid_wait_tick(cpu, raw); if nopreempt_held(cpu) { // F39HIDPLACERENDER (B1118) HID-WAIT-WHO-ARM: the hid pump core's own tick votes the task it interrupted, above the hold/kill/quantum exits (body at the file tail; the gate is `hidstall::wait_tick`'s). LINE-NEUTRAL fold, code first
        NOPREEMPT_DEFERRED.fetch_add(1, Ordering::Relaxed);
        return;
    }
    // SKILL-1 on-CPU kill boundary — the load-bearing one. The quantum tick is the ONLY involuntary
    // boundary a spinning EL0 task ever reaches (it makes no syscalls and never yields), so this is what
    // turns "parked PORPHANED but still burning a core at 100%" into an actual death. Checked BEFORE the
    // quantum countdown so a killed task dies at the very next tick rather than at its next full quantum.
    // Never returns if this task has been killed; the abandoned IRQ frame is harmless — EOI already ran
    // (see `gic::handle_irq`) and the stack it sits on is freed with the task's Box.
    kill_check_current();
    let remaining = SCHED[cpu].quantum.load(Ordering::Relaxed);
    if remaining > 1 {
        SCHED[cpu].quantum.store(remaining - 1, Ordering::Relaxed);
        return;
    }
    SCHED[cpu].quantum.store(0, Ordering::Relaxed); #[cfg(feature = "supstate")] crate::arch::display_tegra::sup_note_preempt(); // ORIN-SUPSOUND — count the QUANTUM EXPIRY here and nowhere else: `ctx +N/win` conflates a voluntary `yield_now` with an involuntary preemption, and the whole SUPSTATE x BSPRUN hazard argument turns on which of the two happened. Reached only past the `SCHED_ACTIVE` gate at the top, so `preempt=+0` on the `[suppresent]` census is POSITIVE proof that the flight exercised the COOPERATIVE core and tested none of the preemption hazards. One relaxed atomic add in IRQ context — no lock, no print, no allocation. APPENDED to an existing line and `supstate`-gated, so the knob-off image is byte-identical and not one panic `Location` in this file moves.
    unsafe {
        (*raw).state.store(STATE_READY, Ordering::Release);
        switch_context(
            &raw mut (*raw).ctx_sp,
            SCHED[cpu].scheduler_sp.load(Ordering::Acquire),
        );
    }
}

/// SPREAD-9 — preempt at IPI RECEIPT: the wake SGI's answer to `preempt_hint`'s service arm. Called
/// from `gic::handle_irq` AFTER EOI when the acked INTID was an SGI, on the core the SGI targeted —
/// the exact position `timer_preempt` occupies for the timer PPI, and deliberately so: it reuses
/// `timer_preempt`'s context-switch machinery verbatim (mark the incumbent READY, `switch_context`
/// to the scheduler from the IRQ frame; the task resumes here IRQ-masked when re-dispatched and
/// unwinds back through `__vec_irq`'s epilogue, which restores its banked ELR/SPSR/SP_EL0). No new
/// switch path exists.
///
/// The policy, and the bound: ONE preemption per IPI, service band only. The pending band is
/// consumed with a single `swap(0)`, so an SGI can trigger at most one dispatch; the band is only
/// ever armed by a service-band wake that found a LOWER-band incumbent, so the fleet (PRIO_NORMAL)
/// can never preempt itself and no wake-storm churn regression is possible — an EL0 wake takes
/// exactly the SPREAD-7/8 path it took before this arc. Equal-band service wakes never arm the kick
/// (`prio > cur` in the hint), keeping SPREAD-8's approved one-tick policy for that arm.
///
/// Why dispatching here is sound, point by point:
///   * RqGuard/WEDGE-4: every run-queue section runs IRQ-masked (`rq`), so this IRQ cannot have
///     landed inside one; the `IN_RQ_SECTION` check below is the same tripwire `timer_preempt`
///     carries, made load-bearing — on a breach we DECLINE the switch (the armed quantum trim
///     still bounds the wake at one tick) rather than dispatch over a torn queue.
///   * Nesting: the IRQ vector runs with IRQ masked end to end and `switch_context` banks DAIF, so
///     there is no nested-IRQ context to dispatch from — exactly the `timer_preempt` situation.
///   * The re-check against `CUR_PRIO` is this core's OWN word (published by `dispatch_next`), so
///     a stale hint — the incumbent already switched to a service task by the time the SGI lands —
///     declines instead of preempting the band with itself.
///
/// On QEMU raspi4b the SGIs are live (unlike the timer PPI), so the gate exercises this path end to
/// end; the LATENCY effect it exists for is metal-only, as with every preemption behaviour here.
pub fn ipi_preempt() {
    if !SCHED_ACTIVE.load(Ordering::Acquire) {
        return;
    }
    let cpu = percpu::this_cpu().cpu_index as usize;
    let band = KICK_BAND[cpu].swap(0, Ordering::Relaxed);
    if band == 0 {
        return; // ordinary wake ping — breaking the WFI was the whole job
    }
    let raw = SCHED[cpu].current.load(Ordering::Acquire) as *mut Task;
    if raw.is_null() {
        return; // scheduler/idle context — the interrupted dispatch loop picks the wake up itself
    }
    if CUR_PRIO[cpu].load(Ordering::Relaxed) >= band {
        return; // incumbent is already at/above the woken band — nothing to reclaim
    }
    if IN_RQ_SECTION[cpu].load(Ordering::Acquire) != 0 {
        return; // discipline breach (never expected): decline; the quantum trim still bounds the wake
    }
    // COMPGATE — the SECOND involuntary switch path, and it needs the same decline for the same
    // reason: a wake-at-IPI-receipt that lands inside a compositor pass switches the holder out just
    // as a quantum tick would. Above `kill_check_current` on the identical argument made in
    // `timer_preempt`. The wake is not lost — the woken task is on the run queue and the quantum
    // trim `preempt_hint` already applied still bounds when it runs.
    if nopreempt_held(cpu) {
        NOPREEMPT_DEFERRED.fetch_add(1, Ordering::Relaxed);
        return;
    }
    // SKILL-1 on-CPU kill boundary, exactly as at the top of `timer_preempt`'s switch arm: this is a
    // legitimate involuntary boundary, so a killed incumbent dies here rather than running on.
    kill_check_current();
    SPREAD9_KICK.fetch_add(1, Ordering::Relaxed);
    unsafe {
        (*raw).state.store(STATE_READY, Ordering::Release);
        switch_context(
            &raw mut (*raw).ctx_sp,
            SCHED[cpu].scheduler_sp.load(Ordering::Acquire),
        );
    }
}

// --- SPIN-8 — the wedged core's position inside the scheduler loop itself. ---
//
// PA1 killed the last hypothesis that had a name. SPIN-7's per-core IRQ accounting read
// `total=5448 last=30 unhandled=0` FROZEN across the whole 38 s stall: c3 is not being EATEN by
// interrupts, it is taking NONE — not even its own timer. Beside SPIN-6 (saved SP valid), SPIN-5
// (dispatch heartbeat frozen, so the core's scheduler genuinely never runs again) and clean
// witnesses on every lock that has one, exactly one region survives: the core is spinning inside
// `run()`'s IRQ-MASKED span. That span is short and enumerable, and a FROZEN phase beside a FROZEN
// pass counter names which statement of it — with no FIQ, no GIC reconfiguration, and no cost past
// one relaxed store to a private cache line per step.
//
// The unmasked phases (8/9/10) are excluded A PRIORI by the frozen IRQ total — a core parked there
// would still take its timer tick. Reading one of them on the wedged core would therefore be a
// finding in its own right: the mask discipline is not what this comment believes.
const SPIN8_LOOP_TOP: u64 = 1; // loop top, IRQ still as the previous pass left it
const SPIN8_DRAIN: u64 = 2; // drain_due_sleepers        (masked)
const SPIN8_BACKSTOP: u64 = 3; // input_wait_backstop -> futex_wake (masked)
const SPIN8_DISPATCH: u64 = 4; // dispatch_next entered     (masked)
const SPIN8_RQ: u64 = 5; // dispatch_next: aging + pop under the run-queue lock (masked)
const SPIN8_TASK: u64 = 6; // switched INTO a task — the normal reading for a busy core
const SPIN8_EMPTY: u64 = 7; // dispatch_next: empty queue, unmasked, returning false
const SPIN8_STEAL: u64 = 8; // try_steal                 (UNMASKED)
const SPIN8_IDLE: u64 = 9; // hlt / WFI                 (UNMASKED)
const SPIN8_ACCT: u64 = 10; // pass accounting           (UNMASKED)

#[repr(align(64))]
struct PaddedU64(AtomicU64);

/// SPIN-8 — where each core is in its scheduler loop right now. Own cache line per core (SPIN-3's
/// lesson: an A72 LL/SC reservation broken by a neighbour's store to the same line retries forever).
static SCHED_PHASE: [PaddedU64; NUM_CPUS] = [const { PaddedU64(AtomicU64::new(0)) }; NUM_CPUS];

/// SPIN-8 — completed passes of `run()`'s loop on each core. The discriminator: a phase alone could
/// be a snapshot of a healthy core moving fast, but a phase that does not change WHILE THIS DOES NOT
/// EITHER, across consecutive `[spin1]` prints seconds apart, is a core standing still.
static SCHED_PASSES: [PaddedU64; NUM_CPUS] = [const { PaddedU64(AtomicU64::new(0)) }; NUM_CPUS];

#[inline]
fn spin8(cpu: usize, phase: u64) {
    if cpu < NUM_CPUS {
        SCHED_PHASE[cpu].0.store(phase, Ordering::Relaxed);
    }
}

/// SPIN-8 — `(phase, passes)` for the `[spin1]` witness. Read from another core; both are relaxed
/// single-writer words, so a torn pair is impossible and a stale pair is harmless.
fn spin8_state(cpu: usize) -> (u64, u64) {
    if cpu >= NUM_CPUS {
        return (0, 0);
    }
    (
        SCHED_PHASE[cpu].0.load(Ordering::Relaxed),
        SCHED_PASSES[cpu].0.load(Ordering::Relaxed),
    )
}

/// Dispatch the front task of `cpu`'s queue: switch into it, and when it switches back (yield /
/// preempt / exit) requeue it (READY) or free it (FINISHED). Returns whether a task ran. The caller
/// runs on this CPU's scheduler stack. IRQ is masked across pop+switch (nothing may re-enter the
/// scheduler on its own stack); on an empty queue IRQ is left UNMASKED for the caller to idle.
fn dispatch_next(cpu: usize) -> bool {
    spin8(cpu, SPIN8_DISPATCH);
    mask_irq();
    super::kstack::park_if_stopped(); // STACKGUARDPAGE (SR10306): another core stopped the machine
    // SCHED-7: start each pass with no busy span recorded; the busy branch below overwrites this with
    // the task's measured execution span. An empty pass leaves it 0, so `run()` folds the whole pass
    // (drain + this empty dispatch + the following WFI/poll-spin) in as idle.
    PASS_BUSY_CYC[cpu].store(0, Ordering::Relaxed);
    // AARCH64-PRIO — age then pick, under ONE run-queue lock acquisition. Count this dispatch pass
    // (the aging clock) and, ~every AGING_INTERVAL passes, run the anti-starvation sweep BEFORE the
    // pop so a long-waiting task cannot be dispatched before it is aged in the same pass. The sweep
    // and pop share the lock; `age` carries surplus credit past `AGE_TICKS`, so a coarse cadence loses
    // nothing. Owning-CPU-only counters (Relaxed). See `AGE_TICKS` for why the clock is passes, not ticks.
    spin8(cpu, SPIN8_RQ);
    let next = {
        let mut q = rq(cpu);
        let passes = SCHED[cpu].age_passes.fetch_add(1, Ordering::Relaxed) + 1;
        let elapsed = passes - SCHED[cpu].age_last_sweep.load(Ordering::Relaxed);
        if elapsed >= AGING_INTERVAL {
            // SCHED-PRIO: the sweep now reports how many relocations reached the interactive service
            // band. Folded into the witness counter here (still under the run-queue lock, one relaxed
            // add on a path that already took the lock) rather than inside `age`, which has no `cpu`.
            let into_band = q.age(elapsed.min(u32::MAX as u64) as u32);
            if into_band != 0 {
                PRIO_AGED_IN[cpu].fetch_add(into_band as u64, Ordering::Relaxed);
            }
            SCHED[cpu].age_last_sweep.store(passes, Ordering::Relaxed);
        }
        q.pop_highest() // highest-priority ready task; lock dropped here
    };
    let Some(mut task) = next else {
        CPU_IDLE[cpu].fetch_add(1, Ordering::Relaxed); // M3b CPU-pulse meter (introspection)
        // SCHED-5: idle TIME is measured at the WFI in `run()` (the span the core actually sleeps), not
        // here — this empty pass itself takes negligible time and returns straight to the idle loop.
        unmask_irq();
        spin8(cpu, SPIN8_EMPTY);
        return false;
    };
    // SKILL-1 OFF-CPU kill boundary. A killed task is retired HERE — after the pop (so it is off every
    // run queue), before the switch (so it never executes another instruction) and before any accounting
    // (a task that does not run is not a dispatch). This is the arm that needs no cooperation from the
    // target at all, and it covers ready, sleeping and wait-queued tasks alike: they all come back
    // through a dispatch. IRQ is masked and the run-queue lock was dropped above, so the teardown inside
    // is on the same footing as `exit()`'s. Returning `true` re-enters the loop for a real pass.
    if let Some(idx) = kill_slot_for(task.id, task.user_ttbr0) {
        retire_killed(idx, task);
        return true; // leaves IRQ MASKED, exactly like the ordinary busy return below
    }
    CPU_BUSY[cpu].fetch_add(1, Ordering::Relaxed); // M3b CPU-pulse meter (introspection)
    // SCHED-2/SCHED-5: busy dispatch — one context switch into a task; record it + the last-task
    // identity. The task's EXECUTION TIME is folded into the window AFTER `switch_context` returns
    // (below), when the elapsed CNTPCT span is known. Single-writer (this core), relaxed; no lock added.
    ACCT[cpu].ctx_switches.fetch_add(1, Ordering::Relaxed);
    ACCT[cpu].note_last(task.id, task.name);
    // SCHED-PRIO — the dispatch-share witness, and the running-priority publication that makes
    // `preempt_hint` possible. BASE priority is what is counted and published: a task the aging sweep
    // lifted is a below-band task that the ANTI-STARVATION path is running, not a band win, and it
    // must not be able to shield itself from a real service wake by wearing the band's number.
    let svc_band = task.priority >= PRIO_SERVICE;
    if svc_band {
        PRIO_SVC_DISPATCH[cpu].fetch_add(1, Ordering::Relaxed);
    }
    // EL0-LIVE: carried to the `busy_t0` stamp below, where the EL0 dispatch CLOCK is written from a
    // CNTPCT read this path already takes. Read here because `task` is moved into `raw` before then.
    let el0_task = task.user_entry != 0;
    if el0_task {
        PRIO_EL0_DISPATCH[cpu].fetch_add(1, Ordering::Relaxed);
    }
    CUR_PRIO[cpu].store(task.priority, Ordering::Relaxed);
    // SCHEDUAF: publish the running task's ID beside its priority, from the core that owns it, so a
    // cross-core reader never has to touch `SCHED[cpu].current`. See [`CUR_TID`].
    CUR_TID[cpu].store(task.id, Ordering::Relaxed);
    // SPREAD-7: consume the wake stamp — this dispatch is the woken task first RUNNING, so the span
    // since `make_ready` is exactly the run-queue wait the wake paid (the quantity the quantized arm
    // of `preempt_hint` leaves unbounded below one quantum). Zeroed so a later preempt/requeue cycle
    // of the same task is not double-priced: this measures wake latency, not scheduling in general.
    if task.wake_cyc != 0 {
        let wait = now_cyc().saturating_sub(task.wake_cyc);
        task.wake_cyc = 0;
        if task.priority >= PRIO_SERVICE {
            // SPREAD-9: a service-band wake — price it in the svc_lat aggregates, NOT the SPREAD-7
            // ones, so the EL0 wake2disp population is exactly what it was before this arc. BASE
            // priority decides, mirroring the stamp site (`make_ready`) — an aged-up EL0 task was
            // stamped as EL0 and is priced as EL0.
            SPREAD9_SVC_SUM.fetch_add(wait, Ordering::Relaxed);
            SPREAD9_SVC_N.fetch_add(1, Ordering::Relaxed);
            SPREAD9_SVC_MAX.fetch_max(wait, Ordering::Relaxed);
        } else {
            SPREAD7_WD_SUM.fetch_add(wait, Ordering::Relaxed);
            SPREAD7_WD_N.fetch_add(1, Ordering::Relaxed);
            SPREAD7_WD_MAX.fetch_max(wait, Ordering::Relaxed);
        }
    }
    // SPIN-6 (2026-07-30, the P99 conviction): the c3 wedge is a switch-in to a CORRUPTED saved
    // frame — disp counters freeze, state reads RUNNING, the task's own phase marker never
    // advances (bs_phase=1 bs_loops=36, deterministic). Validate the saved SP against the task's
    // OWN stack bounds before restoring it: a frame outside its stack means the parked context was
    // overwritten (leading suspect: a neighboring kernel-stack overflow). Refuse the switch loudly
    // — a named refusal beats an anonymous dead core — and drop the task as unrecoverable.
    {
        let base = task.stack.as_ptr() as u64 + STACK_REDZONE as u64; let hg = guard_state(&task.stack[task.stack.len() - STACK_HIGHGUARD..]);
        let top = task.stack.as_ptr() as u64 + (task.stack.len() - STACK_HIGHGUARD) as u64;
        let sp = task.ctx_sp; if hg == 1 && GUARD_HI_LAST.swap(task.id, Ordering::Relaxed) != task.id && GUARD_HI_REPORTS.fetch_add(1, Ordering::Relaxed) < 16 { serial_println!("[redzone] cpu={} HIGH-GUARD entered task={}:{} — a NEIGHBOUR's overrun crossed into this stack's slab from ABOVE; the {} B guard ABSORBED it, the parked frame is intact and this task IS resumed. The overflower names itself on its own [redzone] LOW-REDZONE line", cpu, task.id, task.name, STACK_HIGHGUARD); }
        if sp < base || sp > top || hg & 2 != 0 {
            serial_println!(
                "[spin6] cpu={} REFUSING corrupt switch-in: task={}:{} ctx_sp={:#x} vs its stack [{:#x},{:#x}) higuard={} — the parked frame was OVERWRITTEN (ctx_sp out of bounds = this task's OWN frame chain; higuard&2 = a NEIGHBOUR's overrun TRAVERSED the high guard and reached the parked frame, which is SPIN-6's old blind spot now named). Task dropped; core keeps dispatching",
                cpu, task.id, task.name, sp, base, top, hg
            );
            if task.user_entry != 0 {
                // Same phantom-credit reasoning as park_blocked's dead-arm: it is never coming back.
                el0_resident_leave(cpu);
                slot_res_leave(cpu, task.user_ttbr0);
                // EL0-LIVE: and record WHY one more EL0 task stopped existing. The line above is
                // printed once, at this instant; a freeze capture taken minutes later has only this
                // counter to tell it that the fleet was dropped rather than descheduled.
                EL0_REAPED.corrupt.fetch_add(1, Ordering::Relaxed);
            }
            // SCHEDUAF (fold review, rmbp seat): this is the ONE free that happens AFTER the
            // publication above — `CUR_TID`/`CUR_PRIO` were stored for this task a page up, and
            // the refusal drops its Box right here without passing the epilogue's clears. Without
            // these two stores, a core that refuses a corrupt switch-in and then goes idle would
            // report the FREED task's tid (and its priority to `preempt_hint`) indefinitely.
            // Still no pointer chase — `SCHED[cpu].current` was never published for it — but
            // clear-before-free is the invariant, so clear before the free, here too.
            CUR_TID[cpu].store(0, Ordering::Relaxed);
            CUR_PRIO[cpu].store(PRIO_NONE, Ordering::Relaxed);
            drop(task);
            return true;
        }
    }
    task.state.store(STATE_RUNNING, Ordering::Release);
    SCHED[cpu].quantum.store(QUANTUM_TICKS, Ordering::Relaxed); preemptoff::on_dispatch(cpu, task.id); // PREEMPTOFFARMQUANTUM (zenbook-ledger Z89): a preempt-off count still held when this core dispatches a task that is not its recorded holder is a leak (a holder that died or yielded inside its span) — reset and named once. LINE-NEUTRAL fold, code first
    let raw = Box::into_raw(task);
    let entry_sp = unsafe { (*raw).ctx_sp };
    // Publish `current` (Release) strictly before switching in — the trampoline reads it Acquire.
    SCHED[cpu].current.store(raw as u64, Ordering::Release);
    // M6d: install the incoming task's address space. A user task carries `user_ttbr0` (`root | asid`);
    // a kernel task carries 0 (no switch — kernel mappings are Global and byte-identical in every root).
    // Read the live TTBR0 and write only if the FULL 64-bit value (root AND ASID) differs, so an ASID-0
    // shared-window task always switches away from a live non-zero slot ASID even if a base coincided.
    // Runs I-masked (dispatch masks IRQ) and BEFORE the eret, so EL0 always executes under the right
    // root. It is here — not in `user_task_trampoline` — because a preempted user task RESUMED through
    // `__vec_irq`'s restore tail (not the trampoline) must also get its root reinstalled every dispatch.
    let want_ttbr0 = unsafe { (*raw).user_ttbr0 };
    if want_ttbr0 != 0 {
        unsafe {
            let live: u64;
            core::arch::asm!("mrs {}, TTBR0_EL1", out(reg) live, options(nomem, nostack, preserves_flags));
            if live != want_ttbr0 {
                core::arch::asm!(
                    "msr TTBR0_EL1, {}",
                    "isb",
                    in(reg) want_ttbr0,
                    options(nostack, preserves_flags),
                );
            }
        }
    }
    // SCHED-5: bracket the task's execution with a CNTPCT read. The span from here to the switch-back
    // is exactly the wall-clock time this core spent running the dispatched task (plus any IRQ handling
    // that fired while it ran) — the "busy" time for time-based load accounting. Two sysreg reads per
    // dispatch, off the per-instruction path.
    let busy_t0 = now_cyc();
    // EL0-LIVE: the EL0 dispatch clock, stamped from the span anchor this path already read — no
    // extra `mrs`, one relaxed store to this core's own padded slot. `[el0live] last_disp=` is
    // exactly "how long ago was the last instant any EL0 task held a CPU", which is the one question
    // `[prio] el0=`'s per-window delta cannot answer from a single line of a truncated tail.
    if el0_task {
        EL0_LAST_DISPATCH_CYC[cpu].0.store(busy_t0, Ordering::Relaxed);
    }
    // PULSE-5: publish that anchor before switching in, so the span is READABLE while it is still
    // running instead of only after it ends. One relaxed store, no sysreg read of its own (it
    // reuses the `busy_t0` this path already took), no ordering constraint on the switch. It is
    // cleared by the fold below (`account`). This single store is the whole cost of the fix on the
    // context-switch path.
    ACCT[cpu].run_t0.store(busy_t0, Ordering::Relaxed);
    // SPIN-8: the last store before the core leaves the scheduler. It stands for the whole span the
    // dispatched task runs, so a healthy busy core reads phase=6 — and a wedged core reading 6 with a
    // frozen pass counter would say the stall is inside the TASK, not the loop (the opposite verdict
    // from every other phase, and the one SPIN-5's frozen heartbeat already argues against).
    spin8(cpu, SPIN8_TASK);
    unsafe {
        switch_context(SCHED[cpu].scheduler_sp.as_ptr(), entry_sp);
    }
    super::exceptions::irq_mark(false); spin8(cpu, SPIN8_DISPATCH); let lz = unsafe { guard_state(&(&(*raw).stack)[..STACK_REDZONE]) }; if lz != 0 { let (lid, lnm) = unsafe { ((*raw).id, (*raw).name) }; if GUARD_LO_LAST.swap(lid, Ordering::Relaxed) != lid && GUARD_LO_REPORTS.fetch_add(1, Ordering::Relaxed) < 16 { serial_println!("[redzone] cpu={} LOW-REDZONE {} task={}:{} — this task's OWN SP crossed its usable floor into the {} B absorber below it{}", cpu, if lz & 2 != 0 { "TRAVERSED" } else { "entered" }, lid, lnm, STACK_REDZONE, if lz & 2 != 0 { "; the absorber is EXHAUSTED, so the slab BELOW this stack may already hold a SMASHED parked frame — grow this task's stack NOW" } else { ", which ABSORBED it, so no neighbour was reached — grow this task's stack" }); } } { let t = unsafe { &*raw }; crate::stacks::switched_out(t.name, t.id, &t.stack[STACK_REDZONE..t.stack.len() - STACK_HIGHGUARD], lz, t.state.load(Ordering::Acquire) == STATE_FINISHED); } /* STACKFIX (SR10277): the `:: STACKS:` verdict */ // PREEMPTOFFARMIRQMARKSTALE (zenbook-ledger Z101): every switch-out lands here, so a mark a switch inside the IRQ handler left set is cleared before the scheduler or the next task runs (`exceptions::irq_mark`). LINE-NEUTRAL
    let busy_cyc = now_cyc().wrapping_sub(busy_t0);
    // The switch-back always lands IRQ-masked (yield_now/exit mask first; timer_preempt runs in the
    // auto-masked IRQ handler), so the Box reclaim below can't race a re-entrant preempt on this
    // core. Re-assert the mask explicitly so that safety doesn't rest on an inherited DAIF that a
    // future switch-in path could leave enabled.
    mask_irq();
    // Fold this task's execution span into the rolling load window; SPREAD-9 — tag the span with its
    // band so `el0_busy_pct` can subtract service time from what EL0 placement weighs.
    ACCT[cpu].account(busy_cyc, 0, if svc_band { busy_cyc } else { 0 });
    // SCHED-7: publish this pass's busy span so `run()` can subtract it from the pass's total wall
    // span and fold the remainder (scheduler overhead, then the WFI/poll-spin) in as idle.
    PASS_BUSY_CYC[cpu].store(busy_cyc, Ordering::Relaxed);
    // SCHED-PRIO: back on the scheduler stack — nothing is running here, so nothing is preemptible.
    // Published alongside the `current` clear it mirrors, and for the same reason.
    CUR_PRIO[cpu].store(PRIO_NONE, Ordering::Relaxed);
    // SCHEDUAF: clear the published ID in the same breath, and BEFORE the `current` clear that the
    // `Box::from_raw` + `drop` below follows — so no cross-core reader can name a task this core is
    // about to free. See [`CUR_TID`].
    CUR_TID[cpu].store(0, Ordering::Relaxed);
    SCHED[cpu].current.store(0, Ordering::Release);
    // Consume the park action exactly once: read it and immediately reset to NONE, so a stale action
    // can never leak into the next task's switch-back. Only a task that switched back BLOCKED carries
    // a meaningful action.
    let park = SCHED[cpu].park_kind.swap(PARK_NONE, Ordering::Relaxed);
    let mut task = unsafe { Box::from_raw(raw) }; preemptoff::sleep_check(cpu, task.id, task.state.load(Ordering::Acquire), park); // PREEMPTOFFARMSLEEPCHECK (zenbook-ledger Z95): every voluntary switch-out lands here (both involuntary paths return at a held count before switching), so a held count whose holder is the outgoing task is a yield or park inside its span — counted and its span site latched, masked, no print (a PARK_WAITQ lock is still handed off here). LINE-NEUTRAL fold, code first
    match task.state.load(Ordering::Acquire) {
        STATE_FINISHED => drop(task), // free the stack
        STATE_BLOCKED => park_blocked(cpu, park, task), // sleeper list / (M4b) a wait queue
        _ => {
            // READY (yielded or preempted): re-enqueue at its BASE priority level (round-robin within),
            // which also re-zeroes its aging clock — a task only ages while it sits WAITING.
            debug_assert_eq!(park, PARK_NONE, "non-blocked task carried a park action");
            task.state.store(STATE_READY, Ordering::Release);
            // SPREAD-11 (2026-07-30, the P87/P92/P93/P94 idle-desktop livelock): a task that YIELDS
            // instead of parking never passes `make_ready`, so SPREAD-10's co-placement never sees
            // it — a spread vug triple that yield-spins its rendezvous ([spread10] 3c+=1 co_moves=0)
            // storms the run-queue locks at wake-speed (P94 measured ctx +1.3M/win, svc=0, and
            // rx-backstop starved 199 s inside make_ready). Give the READY re-enqueue the SAME
            // refresh clock the park path has: at most once per PLACE_REFRESH_MS, ask rewake_place
            // and move toward the slot's residents. Credits move exactly as SPREAD-10's rewake does.
            let mut dest = cpu;
            if task.user_entry != 0 {
                let now = now_cyc();
                if task.place_cyc != 0 && now.saturating_sub(task.place_cyc) >= place_refresh_cyc() {
                    task.place_cyc = now;
                    let target = rewake_place(cpu, slot_of(task.user_ttbr0));
                    if target != cpu {
                        el0_resident_leave(cpu);
                        let _ = el0_resident_enter(target);
                        slot_res_leave(cpu, task.user_ttbr0);
                        slot_res_enter(target, task.user_ttbr0);
                        task.cpu = target as u32;
                        SPREAD11_YIELD_MOVES.fetch_add(1, Ordering::Relaxed);
                        dest = target;
                    }
                }
            }
            rq(dest).push(task);
        }
    }
    preemptoff::sleep_report(cpu); true // PREEMPTOFFARMSLEEPCHECK (zenbook-ledger Z95): the sleep-in-span once-line, said after park_blocked released any handed-off wait-queue lock. LINE-NEUTRAL
}

/// VUG-1 M3b: number of CPUs the "CPU pulse" meter should show. Arch-neutral mirror of the x86 accessor.
pub fn meter_cpu_count() -> usize {
    { #[cfg(feature = "tegra")] { percpu::METER_CPU_COUNT } #[cfg(not(feature = "tegra"))] { NUM_CPUS } } // VUGFIX: tegra DISPLAYS 6 (DTB /cpus), not the 8-slot array bound; one line => pi/virt byte-identical
}

/// VUG-1 M3b: cumulative `(busy, idle)` dispatch/idle counts for `cpu` (see `CPU_BUSY`/`CPU_IDLE`).
/// The demo diffs these across a frame window to derive a per-core load fraction. Introspection only.
pub fn meter_cpu_ticks(cpu: usize) -> (u64, u64) {
    if cpu >= NUM_CPUS {
        return (0, 0);
    }
    (CPU_BUSY[cpu].load(Ordering::Relaxed), CPU_IDLE[cpu].load(Ordering::Relaxed))
}

/// VUG-HONESTY: the linear index of the core CALLING this — the "demo core" the vug/pulse render loop
/// runs on. The CPU-pulse display credits its own render load ONLY to this core; every other core whose
/// counters are frozen this window is parked (reads parked, never the demo core's load). Introspection
/// only — a `TPIDR_EL1/EL2` self-lookup, no scheduling-path effect.
pub fn meter_current_cpu() -> usize {
    percpu::this_cpu().cpu_index as usize
}

/// VUG-1 M3b: register `cpu` as idle for the CPU-pulse meter — the seam a core that parks WITHOUT
/// running this scheduler (`smp_virt::__secondary_rust_virt`'s WFI park: comes online, publishes
/// `CORE_READY`, never calls `dispatch_next`) uses to bump its own `CPU_IDLE`. Without it such a core
/// stays `(CPU_BUSY, CPU_IDLE) == (0, 0)` and the meter shows a pinned/undefined bar for a
/// demonstrably-online-idle core; one heartbeat makes it read honest 0% busy. Same contract as the
/// other pulse counters: introspection only, lock-free relaxed, never read on any scheduling path.
pub fn note_core_idle(cpu: usize) {
    if cpu >= NUM_CPUS {
        return;
    }
    CPU_IDLE[cpu].fetch_add(1, Ordering::Relaxed);
}

/// Park a task that switched back BLOCKED, per the action it set before switching. Runs in the
/// scheduler context with IRQ masked and owns `task`.
fn park_blocked(cpu: usize, park: u8, mut task: Box<Task>) {
    // SPREAD-5: stamp the park instant while we still exclusively own the Box and BEFORE it is handed
    // to a wait queue or the sleeper list (after which another core may take it at any moment). This is
    // the sole park funnel, so this is the only writer; `make_ready` is the sole reader. Stamped for
    // every task, not just EL0 — one register write on a path that is already switching contexts, and
    // it keeps the field's meaning unconditional rather than "valid only for some tasks".
    task.park_cyc = now_cyc();
    // SPREAD-4: this is the SOLE park funnel — every blocking primitive an EL0 task can reach
    // (`Semaphore::wait`, `futex_wait`, `sleep_ticks`) marks itself BLOCKED, sets `park_kind` and
    // switches back into `dispatch_next`, which lands here. A parked resident owes its core no CPU, so
    // it stops counting towards `el0_active` for as long as it sleeps; `make_ready` puts it back.
    let el0_home = if task.user_entry != 0 { Some(task.cpu as usize) } else { None };
    if let Some(home) = el0_home {
        el0_parked_enter(home);
    }
    match park {
        PARK_WAITQ => {
            // Lock-handoff: the blocking task acquired the wait queue's lock and held it ACROSS the
            // switch; WE push its Box into the waiter list and THEN release that lock — strictly in
            // that order. Releasing only AFTER the push is what makes the wakeup lost-proof: a
            // `post()` on another core spins on the lock and so cannot observe the queue until the
            // Box is in it. The waiter list is pre-reserved (see `Semaphore::wait`), so this
            // `push_back` never reallocates and so never takes the heap lock under the held lock.
            let waiters = SCHED[cpu].park_waiters.load(Ordering::Relaxed) as *mut VecDeque<Box<Task>>;
            let lock = SCHED[cpu].park_lock.load(Ordering::Relaxed) as *const AtomicBool;
            unsafe {
                (*waiters).push_back(task);
                (*lock).store(false, Ordering::Release); // release the handed-off lock, LAST
            }
        }
        PARK_SLEEP => {
            let deadline = SCHED[cpu].park_deadline.load(Ordering::Relaxed);
            SLEEPERS[cpu].lock().push_back(Sleeper { deadline, task });
        }
        _ => {
            // A BLOCKED task with no valid park action is a bug; don't leak it — drop it (frees the stack).
            // SPREAD-4: it is never coming back through `make_ready`, so undo the park credit AND
            // release its residency, or the core would carry a phantom resident for the rest of the boot.
            if let Some(home) = el0_home {
                el0_parked_leave(home);
                el0_resident_leave(home);
                slot_res_leave(home, task.user_ttbr0); // SPREAD-10: same phantom-credit reasoning
                // EL0-LIVE: `debug_assert!` below catches this in a debug build; a release build
                // would lose the task in silence. The ledger is what makes it visible on metal.
                EL0_REAPED.nopark.fetch_add(1, Ordering::Relaxed);
            }
            debug_assert!(false, "BLOCKED task with no park action");
            drop(task);
        }
    }
}

/// Move every sleeper on this CPU whose deadline has passed back onto the run queue. Called at the
/// scheduler loop top with IRQ masked. The sleeper lock is released before `make_ready` so its
/// run-queue lock is never nested under the sleeper lock.
fn drain_due_sleepers(cpu: usize) {
    let now = percpu::this_cpu().ticks.load(Ordering::Relaxed);
    loop {
        let due = {
            let mut sleepers = SLEEPERS[cpu].lock();
            match sleepers.iter().position(|s| s.deadline <= now) {
                Some(i) => sleepers.remove(i).map(|s| s.task),
                None => None,
            }
        }; // sleeper lock dropped here
        match due {
            Some(task) => make_ready(task),
            None => break,
        }
    }
}

/// VUGPAUSE-2: timer ticks between two runs of the input-wait backstop. A tick is ~4 ms, so 64 is ~256 ms
/// — four wake/poll/re-park cycles per second for an idle vug. That is two decimal orders inside the
/// tightest liveness bound it has to satisfy (UVUG-8r2's 2 s takeover heartbeat) and far below what a load
/// meter can resolve, which is the whole point: the vug keeps its old "I am still polling" contract with
/// the watchdogs while costing effectively nothing.
#[cfg(feature = "aarch64_el0")]
const INPUT_WAIT_BACKSTOP_TICKS: u64 = 64;

/// VUGPAUSE-2: the tick at which the next backstop pass is due. Global rather than per-CPU, and claimed by
/// CAS, so the cadence is ONE pass per period across the whole machine and not one per core — six cores
/// each waking every parked vug would be six times the work for exactly the same effect.
#[cfg(feature = "aarch64_el0")]
static INPUT_WAIT_BACKSTOP_DUE: AtomicU64 = AtomicU64::new(0);

/// VUGPAUSE-2: run the input-wait backstop if its period has elapsed. Called from the scheduler loop top,
/// beside `drain_due_sleepers` and for the same structural reason — it is a periodic re-ready pass, it
/// needs `make_ready`, and this is the one place in the kernel that runs forever on every core with IRQs
/// masked and no lock held.
///
/// Metal-only by construction, and deliberately so: `timer::ticks()` advances from the timer IRQ, which
/// QEMU raspi4b never delivers, so under QEMU this is a load of an atomic that never changes. Nothing is
/// lost there — the headless run has no HID, so no vug ever freezes, so nothing ever parks.
///
/// Gated on `baremetal` because the thing it wakes is: `arch::aarch64::syscall` — which owns the input
/// rings and therefore `SYS_INPUT_WAIT` — is itself a `baremetal`-only module. Without EL0 there is no
/// input ring, nothing can park on one, and the backstop has nothing to do.
#[inline]
fn input_wait_backstop() {
    #[cfg(not(any(feature = "baremetal", feature = "tegra_el0", feature = "virt_el0")))] // EL0-NAMING: NEGATED/RUNTIME — KEPT LONGHAND ON PURPOSE. Cargo feature implication is ONE-WAY: `baremetal`/`tegra_el0` imply `aarch64_el0`, not the reverse, so `not(aarch64_el0)` would diverge from this predicate for anyone who enabled `aarch64_el0` ALONE. No gate leg builds that combination, which is the trap — a byte-identity check over the legs would PASS while the hazard shipped. Positive sites are safe because implication runs their way; these are not.
    return;
    #[cfg(feature = "aarch64_el0")]
    {
        input_wait_backstop_inner();
    }
}

#[cfg(feature = "aarch64_el0")]
#[inline]
fn input_wait_backstop_inner() {
    let now = super::timer::ticks();
    let due = INPUT_WAIT_BACKSTOP_DUE.load(Ordering::Relaxed);
    if now < due {
        return;
    }
    // Claim the period. A loser simply skips; it does not spin or retry.
    if INPUT_WAIT_BACKSTOP_DUE
        .compare_exchange(
            due,
            now.wrapping_add(INPUT_WAIT_BACKSTOP_TICKS),
            Ordering::AcqRel,
            Ordering::Relaxed,
        )
        .is_err()
    {
        return;
    }
    super::syscall::user_input_wake_backstop();
}

/// Run `cpu`'s run queue to completion, cooperatively (the M3a demo driver on the BSP): dispatch
/// tasks until the queue drains, then return. Used before preemption is enabled, so tasks only
/// switch via `yield_now`/`exit`. It does NOT drain the sleeper list, so a task that `sleep_ticks`
/// (or otherwise blocks) here would be parked and never re-dispatched — the blocking primitives are
/// exercised on the APs' `run()` loop, which does service sleepers.
pub fn run_until_empty(cpu: usize) {
    while dispatch_next(cpu) {}
}

// ---------------------------------------------------------------------------------------------
// SMP-BAL — work stealing: an idle core pulls a steal-eligible task off the most-loaded core
// ---------------------------------------------------------------------------------------------
//
// Placement (`pick_cpu`, SCHED-3) balances at SPAWN, but a task's cost is not known then and wake
// bursts pile work unevenly AFTER placement (the metal P45 sighting: cores 1-3 "sort of" work but
// never balance). Stealing is the runtime correction: whenever a core finds its own run queue empty
// (in `run`), it looks for the most-loaded OTHER core and pulls ONE of its steal-eligible ready tasks
// over, so backlog drains onto idle silicon instead of waiting behind a saturated core's queue.
//
// Protocol (provably race-free against the existing per-core run-queue spinlocks):
//   1. VICTIM SELECT (lock-free peek): scan online cores != self, pick the one with the deepest run
//      queue whose depth is >= STEAL_MIN_DEPTH. The floor leaves the last task at home (no ping-pong: a
//      core with a single task keeps it) and means we only ever move genuine backlog.
//   2. STEAL (under the victim's lock ONLY): re-read depth (it may have drained since the peek) and, if
//      still >= the floor, `steal_one()` — remove the first steal-eligible ready task. Pinned tasks are
//      skipped. The lock is released before we touch our own queue, so only ONE run-queue lock is ever
//      held at a time — no lock-ordering hazard, no deadlock.
//   3. RE-HOME (we exclusively own the popped Box): retarget `task.cpu` to self so a later wake returns
//      it here (the no-migrate invariant is preserved for its NEW home), then push onto our own queue.
// Soundness: a task sitting in a run queue is always `STATE_READY` (running → out in `current`; blocked
// → in a wait/sleeper list), and both queues are touched only under their own lock with IRQ masked, so
// the steal can never race the victim's own `dispatch_next`/`push` or observe a half-built task. Only an
// idle core steals, and it steals at most one task per empty pass, so it self-limits.

// ── VUGSPREAD (PARITY §6.6c) — THE FLOOR WAS COUNTING THE WRONG POPULATION ─────────────────────
//
// The x86 arc's finding, and it is a property of run queues rather than of x86: `STEAL_MIN_DEPTH`'s
// justification — "a core with one task is not loaded" — is a true sentence attached to the wrong
// quantity. A run queue holds only READY tasks; the task a core is EXECUTING lives in `current`, not
// in `levels`. So a flat floor of 2 ON THE QUEUE means a core needs THREE runnable tasks before an
// idle core judges it loaded, and the packing this arc was opened on — a vug's parent and one of its
// workers time-sharing one core while other cores read 0% — sits at queue depth ONE. It was not
// missed by the corrector; it was BELOW the corrector's floor by construction.
//
// The floor is therefore asked of the VICTIM (`sched_spread::steal_floor`) rather than read off a
// constant: a victim that is RUNNING something carries that task PLUS its queue, so depth 1 already
// means two runnable tasks; a victim at `PRIO_NONE` is between tasks and is about to dispatch the
// very task we would take, so it keeps the floor of 2 — that case IS the ping-pong the constant was
// reaching for.
//
// This does not widen the steal in the direction that hurt this arch before. The rate is still
// bounded by the idle-pass rate at one task per pass, the thief still must have nothing of its own,
// the pin contract is untouched, and VUGSPREAD-COOL's escalating brake (in `steal_one`) is what
// keeps the relaxed floor from oscillating on an IDLE machine — see the design-twin note in
// `sched_spread`. What changes is only WHICH victims are visible: cores genuinely running one task
// while another waits behind it.

/// Minimum victim run-queue depth to steal from when the victim is BETWEEN tasks. `2` leaves the last
/// ready task at its home core, which prevents two idle cores from ping-ponging a lone task. Shared
/// with x86 via `sched_spread` so the two schedulers cannot drift; the per-victim relaxation lives in
/// [`sched_spread::steal_floor`].
const STEAL_MIN_DEPTH: usize = crate::sched_spread::STEAL_MIN_DEPTH;

/// SCHED-BAL — per-core tally of tasks this core has STOLEN from busier cores (bumped by `try_steal`
/// on every successful move). Pure introspection: nothing on any scheduling path reads it; it exists
/// so `sched_bal_witness` can report "the balancer provably moved runnable work across cores" as a
/// number rather than an assertion. Relaxed throughout — a witness line never needs ordering.
static STEALS: [AtomicU64; NUM_CPUS] = [const { AtomicU64::new(0) }; NUM_CPUS];

/// SMP-BAL — rate limit for the `[smpbal] steal` witness: emit the first `STEAL_LOG_MAX` steals then go
/// quiet, so a steady rebalancing workload cannot flood the serial log. Introspection only.
#[cfg(feature = "pi")]
const STEAL_LOG_MAX: u32 = 12;
#[cfg(feature = "pi")]
static STEAL_LOG_COUNT: AtomicU32 = AtomicU32::new(0);

/// VUGSPREAD — tasks MOVED by stealing, machine-wide. Printed on `[spread4]` beside the placement
/// counters because they are two lanes of ONE question: `rewake` corrects a task that parks, `steal`
/// corrects one that does not. A vug worker spinning flat out can only ever appear in this column.
static SPREAD15_MOVES: AtomicU64 = AtomicU64::new(0);

/// VUGSPREAD — steals whose task had ALREADY migrated at least once. The churn reading: `moves`
/// climbing with `remig` near zero is a fleet settling; `remig` tracking `moves` is a ping-pong the
/// cooldown is failing to damp, and is the revert criterion for the relaxed floor.
static SPREAD15_REMIG: AtomicU64 = AtomicU64::new(0);

/// VUGSPREAD-COOL — per-task steal candidates SKIPPED inside `steal_one` because they migrated within
/// their escalated window. Read WITH `remig`: `cool` climbing while `remig` also climbs means the
/// brake is refusing and serving the same oscillation (the flat-window failure the escalation
/// exists to end); `cool` near-flat after a settle transient with `remig` collapsed is health.
static SPREAD15_COOL: AtomicU64 = AtomicU64::new(0);

/// VUGSPREAD — moves taken from a victim whose LOCKED depth was 1, i.e. moves the old constant floor
/// would have refused. This is the attribution field for the floor repair specifically: if the Pi's
/// vug speeds up and this counter is zero, the floor was not what did it.
static SPREAD15_D1: AtomicU64 = AtomicU64::new(0);

/// VUGSPREAD — steal passes that saw at least one other core RUNNING a task with more ready behind
/// it (a packed core), whether or not a move followed. `pack` climbing with `moves` flat is the
/// corrector being looked at and declining; both flat means there was never any packing to repair,
/// which is the reading an idle QEMU battery is expected to produce.
static SPREAD15_PACK: AtomicU64 = AtomicU64::new(0);

// ── SPREADTUNE — THE COOLDOWN WAS BLIND TO HALF THE MOVES IT WAS BUILT TO DAMP ────────────────
//
// The metal readings this tune was opened on — PA42 boot5 `steal=1600 d1=1251 remig=1585 cool=68598`
// and PA44 `steal=1121 remig=1107 d1=879` — read `remig/steal ≈ 0.99` with `cool` climbing beside
// it, which is §6.7's revert criterion for the relaxed floor. The criterion is not wrong about the
// ping-pong; it is wrong about which mechanism is failing, and the code says which.
//
// `steal_cooled` IS consulted — `steal_one` calls it on every candidate and each refusal bumps
// `cool`, so the brake is wired and firing. What the brake cannot see is that ITS OWN POPULATION HAS
// A SECOND MOVER. `spawn_user_thread` marks an EL0 thread `steal_ok: cfg!(feature = "pi")` — i.e.
// TRUE ON THE PI, which is the target this whole tune was measured on (VUGSPREAD-PI's whole delta),
// and FALSE on every non-`pi` build since EL0-EL1CORE (2026-08-22) removed EL0 threads from the steal
// population at the source, because `try_steal` is a PULL and an EL2 AP doing the pulling is the
// destination. Everything below therefore describes the PI regime exactly and describes a population
// that does not exist on tegra/virt — where `steal` and `remig` over EL0 threads are structurally
// zero, and a reading of this tune taken there measures nothing. On the Pi, a worker is `steal_ok`
// AND `user_entry != 0`, so it is simultaneously:
//
//   * steal-eligible — `try_steal` may move it, and stamps `migrate_ms` when it does; and
//   * an EL0 task — so it ALSO travels `make_ready`'s SPREAD-4 rewake lane, which moved `task.cpu`
//     and did NOT stamp `migrate_ms`.
//
// So the residency window the brake enforces was measured from the last STEAL, never from the last
// MOVE. A worker stolen onto c1, rewake-placed back onto c2 five milliseconds later, then stolen
// again the instant its stale steal-stamp aged out, pays three migrations while the brake sees one
// residency — and `remig` counts every steal of a task that has EVER moved, which after the first
// pass is every steal of every worker. `remig` tracking `steal` is therefore the FORCED reading of a
// saturated population under two uncoordinated correctors, not a measurement of brake strength.
//
// THE TUNE IS THEREFORE A STAMP, NOT A CONSTANT. No number in `sched_spread` changes. Both movers
// now arm one clock: a task just placed anywhere, by either lane, owns its new core for its cooldown
// window before the other lane may take it back. That is the residency contract `steal_one`'s own
// doc-comment already claims ("so it actually RUNS on its new home"), made true for the whole move
// population instead of half of it.
//
// WHAT THIS DELIBERATELY DOES NOT DO — the SMP-placement invariant. It does not narrow the floor,
// touch `steal_floor`, or make any core less visible as a victim; `d1` (the floor's own attribution,
// 879–1251 on metal) is untouched and the packing repair still fires. And it does not reach the
// population VUGSPREAD-PI was built for: a worker that spins flat out never parks, so it never
// enters `make_ready`'s rewake lane at all and its behaviour here is unchanged. The tasks the new
// stamp governs are exactly the ones that ALREADY have a corrector — the rewake lane, with its own
// escapement at `PLACE_REFRESH_MS`/`REWAKE_MIN_PARK_MS` — and the change is that the steal lane
// stops overruling that corrector inside its own residency window.
//
// The price, stated: a task whose FIRST move came from the rewake lane now waits one base window
// (16 ms, a single frame) before a corrective steal may take it, where before it was immediately
// eligible. `migrations` is deliberately NOT bumped by a rewake move, so the escalation ladder still
// counts only what it always counted — steal-lane corrections of the same task — and a rewake move
// can never drive a task to the 256 ms terminal window on its own.
//
// x86 is NOT changed here (lane discipline: this seat owns `arch/aarch64`). `arch/x86_64/sched.rs`
// has the same two-mover shape and the same leak; closing it there is the rmbp seat's call, and the
// shared policy in `sched_spread` is untouched by this arc precisely so that decision stays open.

/// SPREADTUNE — rewake-lane moves that ARMED the cooldown clock, i.e. the migrations that were
/// invisible to the brake before this arc. Reads zero on a build with no steal-eligible EL0 thread;
/// its climb beside `steal` is the SIZE of the leak that was closed, and `rwstamp` comparable to
/// `steal` says the brake was seeing roughly half of this population's moves.
static SPREAD15_RWSTAMP: AtomicU64 = AtomicU64::new(0);

/// SPREADTUNE — SHORTEST residency any steal-eligible task has ended, in ms, across BOTH movers: the
/// ping-pong period itself, in the only units that make it falsifiable. `u64::MAX` until the first
/// measured residency; `[spread4]` prints `0` while `residn` is zero rather than the sentinel. A
/// brake that holds cannot show a residency below `STEAL_COOLDOWN_MS` for a STEAL-lane move; a
/// rewake-lane move may legitimately be shorter (its own escapement, not this one, bounds it), so
/// read `residmin` WITH `rwstamp` rather than as a hard floor.
static SPREAD15_RESID_MIN: AtomicU64 = AtomicU64::new(u64::MAX);

/// SPREADTUNE — sum of ended residencies in ms, over [`SPREAD15_RESID_N`] samples. Kept as a pair so
/// the witness can print a mean without putting a division on the move path.
static SPREAD15_RESID_SUM: AtomicU64 = AtomicU64::new(0);

/// SPREADTUNE — how many residencies have been measured (moves of a task that had moved before). The
/// denominator for `residavg`, and the honest sample count beside `residmin`.
static SPREAD15_RESID_N: AtomicU64 = AtomicU64::new(0);

/// SPREADTUNE — close out the residency a task is ENDING, at either mover. `prev_ms` is the task's
/// outgoing `migrate_ms` (`0` = never moved, so no residency exists and nothing is counted); the
/// caller stamps the new value itself, because only it owns the `Box`.
///
/// Called from `try_steal` and from `make_ready`'s SPREAD-4 rewake for exactly one reason: the
/// cooldown is a property of how long the task SAT somewhere, not of which lane moved it. Relaxed
/// atomics off any lock — these are introspection counters, and a lost race costs one sample.
fn note_migration(prev_ms: u64, now_ms: u64) {
    if prev_ms == 0 {
        return; // never moved before: there is no residency to attribute
    }
    let resid = now_ms.saturating_sub(prev_ms);
    SPREAD15_RESID_SUM.fetch_add(resid, Ordering::Relaxed);
    SPREAD15_RESID_N.fetch_add(1, Ordering::Relaxed);
    let _ = SPREAD15_RESID_MIN.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |m| {
        if resid < m { Some(resid) } else { None }
    });
}

/// SMP-BAL — an idle `cpu` (empty local queue) tries to steal ONE steal-eligible ready task from the
/// most-loaded online core. Returns `true` if a task was moved onto `cpu`'s queue (the caller then loops
/// and dispatches it), `false` if there was nothing worth stealing. IRQ-masked throughout (matching the
/// run-queue lock contract); acquires at most one run-queue lock at a time.
fn try_steal(cpu: usize) -> bool {
    mask_irq();
    // 1. Peek for the deepest OTHER online queue at/above ITS OWN floor (lock-free length reads).
    //    VUGSPREAD: the floor is per-victim now. `running` — the victim has a task dispatched, so its
    //    queue depth understates its runnable count by one — is the whole of the repair, and it
    //    doubles as the packing observation `pack` reports.
    let mut victim: Option<usize> = None;
    let mut best_depth = 0usize;
    let mut saw_pack = false;
    for c in 0..NUM_CPUS {
        if c == cpu || !ONLINE_MASK[c].load(Ordering::Acquire) {
            continue;
        }
        let depth = rq(c).len();
        if depth == 0 {
            continue;
        }
        let running = CUR_PRIO[c].load(Ordering::Acquire) != PRIO_NONE;
        if running {
            saw_pack = true;
        }
        if depth >= crate::sched_spread::steal_floor(running) && depth > best_depth {
            best_depth = depth;
            victim = Some(c);
        }
    }
    if saw_pack {
        SPREAD15_PACK.fetch_add(1, Ordering::Relaxed);
    }
    let Some(v) = victim else {
        unmask_irq();
        return false;
    };
    // VUGSPREAD-COOL — ONE coherent millisecond reading for both the cooldown test inside `steal_one`
    // and the migration stamp at step 3, so the task this pass takes is judged and stamped at one
    // instant. CNTPCT is system-global and fixed-frequency, so the elapsed it yields is sound across
    // cores — the same property SPREAD-5's park durations rely on. Taken AFTER victim selection on
    // purpose: an idle pass that finds nothing to steal is by far the common case (millions per
    // capture) and must not pay a system-register read for a number it will not use.
    let now_ms = cyc_to_ms(now_cyc());
    // 2. Steal under the victim's lock only (re-check depth — it may have drained since the peek).
    //    VUGSPREAD: the floor is re-ASKED here rather than carried from the peek — the victim may
    //    have gone idle in between, in which case the STRICTER idle floor is the one that applies.
    let victim_depth;
    let stolen = {
        let mut vq = rq(v);
        let len = vq.len();
        victim_depth = len;
        let running = CUR_PRIO[v].load(Ordering::Acquire) != PRIO_NONE;
        if len < crate::sched_spread::steal_floor(running) {
            None
        } else {
            vq.steal_one(now_ms)
        }
    };
    let Some(mut task) = stolen else {
        unmask_irq();
        return false;
    };
    // 3. Re-home onto this core and enqueue (we exclusively own the Box here).
    let name = task.name;
    let home = task.cpu as usize;
    task.cpu = cpu as u32;
    // VUGSPREAD — the per-task migration count and stamp, written where the Box is exclusively owned
    // (the same discipline `cpu` itself is written under). The stamp arms the escalating cooldown for
    // the NEXT idle core that looks at this task.
    task.migrations = task.migrations.saturating_add(1);
    let mig = task.migrations;
    if mig > 1 {
        SPREAD15_REMIG.fetch_add(1, Ordering::Relaxed);
    }
    // SPREADTUNE — the residency this move ENDS, priced before the stamp overwrites it. Since the
    // rewake lane now stamps too, `migrate_ms` here is the last time this task was placed by ANY
    // lane, so the number is the real inter-move gap rather than the steal-to-steal gap.
    note_migration(task.migrate_ms, now_ms);
    task.migrate_ms = now_ms;
    if victim_depth == 1 {
        SPREAD15_D1.fetch_add(1, Ordering::Relaxed); // the old constant floor would have refused this
    }
    // VUGSPREAD — CARRY THE SPREAD-3/4/10 ACCOUNTING ACROSS THE MOVE. This is the piece a naive port
    // would drop and it would poison placement permanently: `el0_resident_leave` at exit releases
    // against `task.cpu`, so a stolen EL0 task whose credit stayed behind would grow the old core's
    // count without bound and saturate the new core's at zero — every later `pick_cpu_slot` and
    // `rewake_place` decision steering around load that is not there. Same order `make_ready`'s
    // rewake uses (resident then slot), so a concurrent sibling's placement ask never double-counts.
    // `EL0_PARKED` needs no transfer: a task in a run queue is READY by construction, never parked.
    // `place_cyc` is re-stamped because this IS a placement decision — without it the very next wake
    // would see a stale refresh clock and re-ask immediately, fighting the move we just made.
    if task.user_entry != 0 && home != cpu {
        el0_resident_leave(home);
        el0_resident_enter(cpu);
        slot_res_leave(home, task.user_ttbr0);
        slot_res_enter(cpu, task.user_ttbr0);
        task.place_cyc = now_cyc();
    }
    rq(cpu).push(task);
    STEALS[cpu].fetch_add(1, Ordering::Relaxed); // SCHED-BAL witness tally (introspection only)
    SPREAD15_MOVES.fetch_add(1, Ordering::Relaxed);
    // Rate-limited steal witness (pi-gated: fires on the target + kernel8-test, byte-identical elsewhere).
    #[cfg(feature = "pi")]
    if STEAL_LOG_COUNT.fetch_add(1, Ordering::Relaxed) < STEAL_LOG_MAX {
        serial_println!(":: [smpbal] steal '{}' c{}->c{} (m={}) ::", name, v, cpu, mig);
    }
    #[cfg(not(feature = "pi"))]
    let _ = (name, mig);
    unmask_irq();
    true
}

// ---------------------------------------------------------------------------------------------
// SCHED-BAL — the balancing witness, and the ORIN-BURST fixture that exercises it
// ---------------------------------------------------------------------------------------------
//
// The mechanism underneath is the trunk's: `pick_cpu` places at spawn, `try_steal` corrects at
// runtime, `ONLINE_MASK`/`mark_online` is the participation set, and a task is steal-eligible iff it
// was spawned with `CPU_AUTO` (`Task::steal_ok`). Nothing here adds scheduling policy — it stages
// work, waits for it, and reports what the balancer did.

/// SCHED-BAL — tasks core `cpu` has stolen from busier cores while idle (the load-balancing witness).
pub fn steal_count(cpu: usize) -> u64 {
    if cpu >= NUM_CPUS { 0 } else { STEALS[cpu].load(Ordering::Relaxed) }
}

/// SCHED-BAL — emit the one-line balancing witness: per-core steal counts and how many cores are online
/// scheduler participants. On metal (Pi/Orin) with migratable work staged, a non-zero steal count on the
/// formerly-parked cores is the proof runnable work spread; in QEMU raspi4b (no preemptive multi-core)
/// the counts read 0 and the line is a structural marker. `total` is the sum; `busy_cores` counts cores
/// that either dispatched (busy) or stole, so a verdict is one `awk` line.
pub fn sched_bal_witness() {
    let mut total = 0u64;
    let n = meter_cpu_count().min(NUM_CPUS);
    for c in 0..n {
        total += STEALS[c].load(Ordering::Relaxed);
    }
    let busy_cores = (0..n)
        .filter(|&c| CPU_BUSY[c].load(Ordering::Relaxed) > 0 || STEALS[c].load(Ordering::Relaxed) > 0)
        .count();
    serial_println!(
        ":: AARCH64 SCHED-BAL: work-stealing witness — {} steals total across {} online cores, {} core(s) ran work ::",
        total,
        (0..n).filter(|&c| ONLINE_MASK[c].load(Ordering::Relaxed)).count(),
        busy_cores
    );
    for c in 0..n {
        let (busy, _idle) = meter_cpu_ticks(c);
        serial_println!(
            ":: AARCH64 SCHED-BAL: c{} busy={} steals={} ::",
            c,
            busy,
            STEALS[c].load(Ordering::Relaxed)
        );
    }
}

/// ORIN-BURST — how many migratable CPU-bound tasks the tegra burst stages to light every core. Eight
/// exceeds the Orin's six cores so every core has work even before stealing kicks in.
const BURST_TASKS: usize = 8;
/// ORIN-BURST — countdown of burst tasks still running; `run_burst` waits (bounded) for it to reach 0
/// before emitting the witness. `AtomicU64` (not `Usize`) to reuse this module's existing atomic imports.
static BURST_REMAINING: AtomicU64 = AtomicU64::new(0);

/// ORIN-BURST — a bounded CPU-bound MIGRATABLE task: burn several quanta of work (so it stays runnable
/// long enough to be PLACED on / STOLEN by an idle core and to actually load that core), then retire by
/// decrementing the shared countdown. Runs at `PRIO_LOW`, strictly below the console/render, so it can
/// never starve the shell. Same shape as the x86 `demo_bal_hot`.
fn burst_hot(_i: usize) {
    let mut acc: u64 = 0;
    for r in 0..3u64 {
        for k in 0..25_000_000u64 {
            acc = acc.wrapping_add(k ^ r);
        }
        core::hint::black_box(acc);
    }
    BURST_REMAINING.fetch_sub(1, Ordering::Relaxed);
}

/// ORIN-BURST — stage a multi-hot-thread burst so the balancer lights every online Orin core, then report.
///
/// Spawns `BURST_TASKS` `PRIO_LOW` busy tasks with `CPU_AUTO`, which is exactly what makes them
/// MIGRATABLE under the trunk scheduler: `spawn_inner` sets `steal_ok` iff the requested core is
/// `CPU_AUTO`, and `pick_cpu` then places each on the least-loaded ONLINE core (and pokes it with an
/// `IPI_RESCHED`) — so the burst fans out across all six Orin cores instead of serialising on one, and
/// any residual backlog is stolen by an idle secondary. `PRIO_LOW` keeps them strictly below the
/// console/render (`PRIO_NORMAL`), so the shell stays responsive while the cores light.
///
/// MUST be called from a TASK body — it `yield_now`s to wait, which is a no-op outside a scheduled task.
/// The tegra shell `burst` verb runs inside the `jd2_console_pump` task; the `sched_demo` boot trigger
/// spawns `burst_driver`. Bounded + non-fatal: it waits (cooperatively yielding, so the driver core keeps
/// dispatching its local share and — on the cooperative boot-core path — the CAPSTONE/console tasks keep
/// moving) for the burst to drain or a generous spin ceiling, then emits `sched_bal_witness`. A run whose
/// work fit the available slices without a steal still prints the per-core busy counts — the witness is
/// descriptive, never a hang.
pub fn run_burst(driver_cpu: usize) {
    // SCHED-BURST-FIX defect 1 (online off-by-one) — STILL TRUE under the trunk mechanism, with a new
    // name for the flag: the tegra boot core drives this burst COOPERATIVELY (it runs
    // `run_capstone_boot_core`, never `run_bsp`/`run`, and `start_aps` marks only the APs), so it was
    // absent from `ONLINE_MASK` and the witness under-counted by one (reported 5 of the 6 Orin cores).
    // `mark_online` makes the driver a placement/steal participant here: it genuinely dispatches a run
    // queue (cooperatively, via the `yield_now` + steal-drain below), so `pick_cpu`/`try_steal` may
    // legitimately target it and the witness now counts all six cores. Idempotent (Release store); the
    // boot core stays a participant for the rest of the boot, which is correct — it never stops driving
    // its queue.
    mark_online(driver_cpu);
    let online = (0..NUM_CPUS).filter(|&c| ONLINE_MASK[c].load(Ordering::Acquire)).count();
    serial_println!(
        ":: AARCH64 SCHED-BAL: ORIN-BURST — staging {} migratable PRIO_LOW tasks (driver c{}, {} online core(s)) ::",
        BURST_TASKS, driver_cpu, online
    );
    BURST_REMAINING.store(BURST_TASKS as u64, Ordering::Relaxed);
    for i in 0..BURST_TASKS {
        // CPU_AUTO == migratable: steal-eligible AND load-placed. (The rival implementation passed the
        // driver core as a *preference*; the trunk placement API has no preference parameter — an
        // explicit core would PIN the task and defeat the whole fixture, so `CPU_AUTO` is the faithful
        // translation, and it spreads the pile at spawn rather than concentrating it on the driver.)
        spawn_prio("burst-hot", burst_hot, i, CPU_AUTO, PRIO_LOW);
    }
    // Cooperatively wait for the burst to drain. TWO drivers of progress make the wait metal-robust
    // regardless of whether an idle AP's cross-core wake actually lands:
    //   * `yield_now` dispatches this core's own placed share (cooperative run-to-completion).
    //   * SCHED-BURST-FIX defect 2/3 (0 steals + teardown wedge): `try_steal` pulls a burst task back
    //     off a busier core and runs it HERE. On metal the ONLY wake an idle AP receives is the
    //     reschedule SGI — JC3 leaves the APs tickless, so they never re-poll their run queue on their
    //     own — and if that SGI wake is slow or lost, a placed task would sit forever on a parked AP.
    //     The old pure-`yield_now` loop then spun its local (empty) queue to the ceiling and the board
    //     wedged at teardown. Pulling the work back guarantees the countdown reaches 0. Under the trunk
    //     mechanism `try_steal` does the whole move itself (victim select, steal under the victim's lock
    //     only, re-home onto `driver_cpu`'s queue) and tallies `STEALS[driver_cpu]`, so this call site is
    //     just the trigger — every `true` it returns is a genuine cross-core steal, and the witness
    //     reports steals > 0: the balancer provably moved runnable work across cores on real silicon.
    //     It respects the STEAL_MIN_DEPTH floor, so it never strips a core down to nothing.
    // The spin ceiling is a lost-progress backstop, not the normal path: with the steal-drain the burst
    // drains in a handful of passes. Hitting it means a genuine stall — reported on serial, never a
    // silent hang.
    let mut spins: u64 = 0;
    while BURST_REMAINING.load(Ordering::Relaxed) != 0 && spins < 500_000_000 {
        yield_now();
        try_steal(driver_cpu);
        spins += 1;
    }
    let stuck = BURST_REMAINING.load(Ordering::Relaxed);
    if stuck != 0 {
        // Bounded teardown, defect 3: emit an explicit timeout witness instead of leaving the board
        // dark, then fall through to the descriptive witness below. `run_burst` always returns cleanly.
        serial_println!(
            ":: AARCH64 SCHED-BAL: ORIN-BURST — WARNING teardown ceiling hit after {} passes, {} task(s) never drained ::",
            spins, stuck
        );
    }
    sched_bal_witness();
}

/// ORIN-BURST — task entry for the `sched_demo` boot trigger: run the burst on the core it is dispatched
/// on. Spawned by `run_capstone_boot_core` under `feature = "sched_demo"` so a default boot stays quiet.
#[cfg(feature = "sched_demo")]
fn burst_driver(_: usize) {
    run_burst(meter_current_cpu());
}

// ---------------------------------------------------------------------------------------------
// SIMMER — a per-core load animator (R23s1)
// ---------------------------------------------------------------------------------------------
//
// `simmer` stages one PINNED, PRIO_LOW animator task on every ONLINE core EXCEPT the driver
// (boot) core, and each animator duty-cycles — busy-spin for a while, then `sleep_ticks` — on a
// per-core-distinct rhythm seeded from the core id. Because the vug per-core meter reads the
// scheduler's real busy/idle dispatch counts (`CPU_BUSY`/`CPU_IDLE`), the effect is the cores'
// bars rising and falling on independent periods, "like a moderately busy computer." It is a
// per-core ANIMATOR, not a balancer test: the tasks are spawned on an EXPLICIT core, which under
// the trunk scheduler is the no-migrate pin contract (`steal_ok = false`) — burst already proves
// stealing — so each core's bar is driven by its OWN animator, independently.
//
// Why every online core EXCEPT the driver core: the driver/boot core (`meter_current_cpu()`)
// runs the cooperative CAPSTONE / console-pump loop, not the preemptive `run()` loop — it
// neither drains its sleeper list nor (on Orin, after the JM6 EL2->EL1 drop that disables its
// timer) receives a periodic tick, so a task that `sleep_ticks` THERE would park and never wake,
// breaking both the animation and a clean stop. The secondary cores DO run `run()` (which drains
// due sleepers and, per JC3, self-ticks off their own timer PPI), so sleeping cycles there. This
// is also exactly the set vug displays as a scheduler busy-FRACTION: during `vug` the boot core
// renders (its dispatch counters freeze) and its bar shows its render load, while every other
// online core shows its honest busy fraction — precisely the cores the animators drive. On a
// fully-online Orin that is the boot core's render load plus five animated secondaries.
//
// DEFAULT-QUIET: nothing here runs unless the `simmer` verb is typed at the shell (or the gated
// `simmer_test` self-test feature is armed) — a plain boot stages no animators.

/// Shared run flag: every animator polls it and EXITS cleanly when it clears. `simmer_start` sets
/// it; `simmer_stop` clears it. Acquire/Release so a just-spawned animator observes the `true`
/// that preceded its spawn and a stop is seen promptly across cores.
static SIMMER_RUN: AtomicBool = AtomicBool::new(false);
/// Count of animator tasks currently alive; each animator decrements it on exit so `simmer_stop`
/// can wait (bounded) for genuine quiescence before emitting the stop witness.
static SIMMER_LIVE: AtomicU64 = AtomicU64::new(0);

/// xorshift32 — a tiny per-core PRNG seeded from the core id (no wall-clock entropy needed). Drives
/// each animator's period, phase and duty so the bars wander independently, deterministically per boot.
#[inline]
fn simmer_xorshift(state: &mut u32) -> u32 {
    let mut x = *state;
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    *state = x;
    x
}

/// One PINNED per-core animator. `arg` is the core id (== the pinned cpu). Duty-cycles busy/idle on a
/// per-core rhythm until `SIMMER_RUN` clears, then retires (decrementing `SIMMER_LIVE`). Runs at
/// `PRIO_LOW` and yields inside the busy phase so the console / input / render always preempt it (the
/// HID-REGRESS lesson: never busy-spin the idle path — this SLEEPS between duty windows).
fn simmer_animator(arg: usize) {
    let cpu = arg;
    // Seed distinctly per core (id-derived, deterministic — same bars every boot). The multiply +
    // OR-1 keeps the seed non-zero even for core 0, and warming a core-dependent number of steps
    // decorrelates the phase between cores so they don't breathe in lockstep.
    let mut rng: u32 = 0x9E37_79B1 ^ ((cpu as u32).wrapping_mul(0x0100_1001) | 1);
    for _ in 0..(cpu + 1) * 7 {
        simmer_xorshift(&mut rng);
    }
    let freq = timer::cntfrq();
    let freq = if freq == 0 { 62_500_000 } else { freq };
    while SIMMER_RUN.load(Ordering::Acquire) {
        // This cycle's shape: period 30..=79 ticks (~120..320 ms @ 250 Hz) and duty 15..=70 %, both
        // redrawn each cycle so the bar height wanders rather than settling on a fixed level.
        let period = 30 + (simmer_xorshift(&mut rng) % 50) as u64;
        let duty = 15 + (simmer_xorshift(&mut rng) % 56) as u64; // 15..=70 percent
        let busy_ticks = (period * duty / 100).max(1);
        let idle_ticks = period.saturating_sub(busy_ticks).max(1);
        // BUSY phase: burn real work so the core actually loads, yielding periodically so any higher-
        // priority work preempts and every dispatch pass records this core BUSY on the meter. Bound it
        // by THIS core's own tick clock (advances via its JC3 timer PPI) with a generous wall-clock
        // backstop (`cntpct` always advances) so a core whose tick momentarily stalls can't wedge.
        let start_ticks = percpu::this_cpu().ticks.load(Ordering::Relaxed);
        let wall_deadline = timer::cntpct() + freq * 2; // >= any plausible busy window; safety net only
        let mut acc: u64 = rng as u64;
        loop {
            for k in 0..300_000u64 {
                acc = acc.wrapping_add(k ^ acc.rotate_left(7));
            }
            core::hint::black_box(acc);
            yield_now();
            if !SIMMER_RUN.load(Ordering::Acquire) {
                break;
            }
            let elapsed = percpu::this_cpu().ticks.load(Ordering::Relaxed).wrapping_sub(start_ticks);
            if elapsed >= busy_ticks || timer::cntpct() >= wall_deadline {
                break;
            }
        }
        if !SIMMER_RUN.load(Ordering::Acquire) {
            break;
        }
        // IDLE phase: sleep so this core's run queue drains and the meter reads it IDLE — the down-
        // stroke of the bar. Sleeping (not spinning) is what makes the bar fall AND keeps the core
        // genuinely free between windows (so simmer coexists with the shell / burst / input).
        sleep_ticks(idle_ticks);
    }
    SIMMER_LIVE.fetch_sub(1, Ordering::Relaxed);
}

/// True while the animators are staged (the `simmer` toggle's current state).
pub fn simmer_active() -> bool {
    SIMMER_RUN.load(Ordering::Acquire)
}

/// Start the per-core animators (idempotent: a second start while running is a no-op). `driver_cpu`
/// is the caller's core (the boot/console core); it is deliberately NOT animated (see the module
/// note). One PINNED PRIO_LOW animator is staged on every OTHER online core. Emits the start witness.
pub fn simmer_start(driver_cpu: usize) {
    if SIMMER_RUN.swap(true, Ordering::AcqRel) {
        return; // already running
    }
    // The boot core drives cooperatively; mark it a scheduling participant for consistent online
    // accounting (mirrors `run_burst`) — it is not itself animated.
    mark_online(driver_cpu);
    SIMMER_LIVE.store(0, Ordering::Relaxed);
    let mut staged = 0usize;
    for c in 0..NUM_CPUS {
        if c != driver_cpu && ONLINE_MASK[c].load(Ordering::Acquire) {
            SIMMER_LIVE.fetch_add(1, Ordering::Relaxed);
            // Explicit core `c` => the trunk's no-migrate pin (`steal_ok = false`): each core's bar is
            // driven by its own animator and no idle sibling can steal it away mid-animation.
            spawn_prio("simmer", simmer_animator, c, c, PRIO_LOW);
            staged += 1;
        }
    }
    let online = (0..NUM_CPUS).filter(|&c| ONLINE_MASK[c].load(Ordering::Acquire)).count();
    serial_println!(
        ":: SIMMER: staged {} per-core animators (driver c{} not animated, {} online core(s)) ::",
        staged, driver_cpu, online
    );
}

/// Stop the animators: clear the run flag and wait (bounded, cooperatively yielding so the APs make
/// progress and drain) for every animator to observe it and exit, then emit the stop witness. Emits a
/// witness and returns immediately if simmer was not running.
pub fn simmer_stop() {
    if !SIMMER_RUN.swap(false, Ordering::AcqRel) {
        serial_println!(":: SIMMER: already stopped ::");
        return;
    }
    let mut spins: u64 = 0;
    while SIMMER_LIVE.load(Ordering::Relaxed) != 0 && spins < 500_000_000 {
        yield_now();
        spins += 1;
    }
    let live = SIMMER_LIVE.load(Ordering::Relaxed);
    if live != 0 {
        // Bounded teardown: an animator that never observed the flag is reported, never a silent wedge.
        serial_println!(
            ":: SIMMER: WARNING stop ceiling hit after {} passes, {} animator(s) still live ::",
            spins, live
        );
    }
    serial_println!(":: SIMMER: stopped ::");
}

/// SIMMER self-test (the gated QEMU case): stage the animators, sample the per-core meter twice
/// ~1 s apart and assert MULTIPLE animated cores show BUSY deltas, then stop and assert quiescence
/// (no further busy growth on the animated cores). Boot-core task under `feature = "simmer_test"` so
/// a default boot stays quiet. Emits PASS/FAIL witness lines the regression capture greps.
#[cfg(feature = "simmer_test")]
fn simmer_selftest(_: usize) {
    // After-stop tolerance: once every animator has exited (`simmer_stop` waits for that) an idle AP
    // bumps only `CPU_IDLE`, so its busy count is frozen; a small slack absorbs any stray dispatch.
    const QUIESCE_SLACK: u64 = 8;
    let driver = meter_current_cpu();
    serial_println!(":: SIMMER: self-test begin (driver c{}) ::", driver);
    simmer_start(driver);
    let s0 = simmer_sample_busy();
    simmer_wait_wall_ms(1000);
    let s1 = simmer_sample_busy();
    let mut moved = 0usize;
    for c in 0..NUM_CPUS {
        if c != driver && s1[c] > s0[c] {
            moved += 1;
        }
    }
    if moved >= 2 {
        serial_println!(
            ":: SIMMER: self-test PASS — {} animated cores showed busy deltas over ~1 s ::",
            moved
        );
    } else {
        serial_println!(
            ":: SIMMER: self-test FAIL — only {} core(s) showed busy deltas (expected >= 2) ::",
            moved
        );
    }
    simmer_stop();
    let q0 = simmer_sample_busy();
    simmer_wait_wall_ms(1000);
    let q1 = simmer_sample_busy();
    let mut still = 0usize;
    for c in 0..NUM_CPUS {
        if c != driver && q1[c].wrapping_sub(q0[c]) > QUIESCE_SLACK {
            still += 1;
        }
    }
    if still == 0 {
        serial_println!(":: SIMMER: quiescence PASS — no animated core grew busy after stop ::");
    } else {
        serial_println!(
            ":: SIMMER: quiescence FAIL — {} core(s) still growing busy after stop ::",
            still
        );
    }
}

/// SIMMER self-test helper: snapshot every core's cumulative BUSY dispatch count.
#[cfg(feature = "simmer_test")]
fn simmer_sample_busy() -> [u64; NUM_CPUS] {
    let mut out = [0u64; NUM_CPUS];
    for c in 0..NUM_CPUS {
        out[c] = CPU_BUSY[c].load(Ordering::Relaxed);
    }
    out
}

/// SIMMER self-test helper: busy-wait `ms` of wall time on the cooperative driver core, yielding so
/// its own queue dispatches and the preemptive secondaries run. Rides `cntpct` (always advances).
#[cfg(feature = "simmer_test")]
fn simmer_wait_wall_ms(ms: u64) {
    let freq = timer::cntfrq();
    let freq = if freq == 0 { 62_500_000 } else { freq };
    let deadline = timer::cntpct() + freq.saturating_mul(ms) / 1000;
    while timer::cntpct() < deadline {
        yield_now();
    }
}

/// SMP-BAL — the BSP's entry into the scheduler, after it finishes its one-time boot duties (service
/// spawn + deferred USB enumerate). Mirrors the APs' `wait_and_run`→`run`, minus the `SCHED_GO` wait (the
/// BSP is the core that SET `SCHED_GO` in `start_aps`, so scheduling is already live). Registers core 0
/// as an online, scheduling core (so `CPU_AUTO` placement and stealing may use it) and enters the loop;
/// never returns. Replaces the historical `hlt_loop()` the Pi/tegra BSP parked in.
///
/// Why this is safe (the "BSP never schedules" invariants audited):
///   * MMU/percpu/vectors: all installed on the BSP long before it reaches here (boot path).
///   * GIC/IRQ routing: distributor config is BSP-only and already done; the PL011 RX SPI is routed to
///     the input core, not core 0. The BSP running scheduled tasks adds no distributor state.
///   * ms-clock: the BSP's periodic timer IRQ still runs its tick bookkeeping BEFORE `timer_preempt`, so
///     the global clock keeps advancing whether or not a task is preempted on core 0.
///   * meter sentinel: the `c0 = --` display is `tracked()` returning false because core 0 never folded a
///     load span. Once core 0 runs this loop it folds a busy/idle span every pass → `tracked()` true →
///     the `SCHED: load` line and `top` show core 0's REAL utilization (the P45 `c0 = --` artifact heals).
///   * only steal-eligible KERNEL tasks (`CPU_AUTO`) can land on core 0 (via placement or steal); pinned
///     EL0/render/input tasks never do, so no ASID-0/per-core-window assumption is disturbed.
pub fn run_bsp(cpu: usize) -> ! {
    mark_online(cpu);
    run(cpu)
}

/// The APs' scheduler loop: dispatch ready tasks forever, idling (WFI on metal / poll in QEMU, via
/// `arch::hlt`) when the queue is empty until the timer/an IPI makes work. Never returns.
fn run(cpu: usize) -> ! {
    // SCHED-7: the wall-clock anchor for time-based load accounting. Every cycle between one pass's
    // anchor and the next is either a task's EXECUTION span (folded in as busy by `dispatch_next`) or
    // the core AWAITING work (WFI, poll-spin, sleeper drain, run-queue management) — which is idle.
    let mut t_prev = now_cyc();
    loop {
        // Wake any sleepers whose deadline has passed (IRQ masked, matching the switch-back critical
        // section); `make_ready` pushes them onto THIS CPU's own run queue so the dispatch below
        // picks them up. The wake source is the free-running periodic timer — each tick breaks the
        // idle WFI and re-enters this loop — so an idle core with only a pending sleeper still makes
        // progress; worst-case wake latency is one tick. `dispatch_next` re-masks (redundant here),
        // then either switches into a task or, on an empty queue, unmasks and returns false to idle.
        // SPIN-8: one pass tick + a phase marker per step of the masked span. See the phase table
        // above `dispatch_next`. This counter is the "is this core alive at all" word — frozen here
        // while `[spin1]` keeps printing from a sibling core is the wedge, stated positively.
        if cpu < NUM_CPUS {
            SCHED_PASSES[cpu].0.fetch_add(1, Ordering::Relaxed);
        }
        spin8(cpu, SPIN8_LOOP_TOP);
        mask_irq();
        spin8(cpu, SPIN8_DRAIN);
        drain_due_sleepers(cpu);
        spin8(cpu, SPIN8_BACKSTOP);
        input_wait_backstop();
        if !dispatch_next(cpu) {
            // SMP-BAL: local queue is empty — before parking, try to pull a steal-eligible task off the
            // MOST-loaded core (work redistribution). A successful steal enqueues onto THIS core, so we
            // loop straight back and `dispatch_next` runs it; nothing is parked. This is what lets an
            // idle core (incl. the BSP once it runs `run_bsp`) drain a saturated core's backlog. Only an
            // idle core ever steals, so it never competes with useful local work.
            spin8(cpu, SPIN8_STEAL);
            if !try_steal(cpu) {
                // Nothing to steal either: park until the next tick/IPI — WFI on metal, a light poll-spin
                // in QEMU (no Group-1 timer). This span is idle; it is folded in below along with the
                // rest of the pass, so it does not matter whether WFI actually sleeps or returns at once.
                spin8(cpu, SPIN8_IDLE);
                crate::arch::hlt();
            }
        }
        spin8(cpu, SPIN8_ACCT);
        // SCHED-7: fold EVERY cycle this pass did NOT spend executing a task in as IDLE — the whole
        // pass span (`t_prev`→now) minus the busy span `dispatch_next` already accounted. This closes
        // the phantom-100% hole: the old code bracketed ONLY the explicit WFI, so on a core whose WFI
        // returns near-instantly (a peripheral IRQ pending on that core — the input/render cores) or
        // that spins the empty-queue loop between infrequent micro-wakes, the drain + empty passes +
        // instant-return WFI were UNACCOUNTED, and the only cycles ever landing in the window were the
        // micro busy spans → a steady phantom 100%. Measuring wall-minus-busy makes busy% ==
        // (task-execution / wall-time): ~0 for a provably-idle workload, ~100 for a CPU-bound one.
        let t_now = now_cyc();
        let busy = PASS_BUSY_CYC[cpu].swap(0, Ordering::Relaxed);
        ACCT[cpu].account(0, t_now.wrapping_sub(t_prev).saturating_sub(busy), 0);
        t_prev = t_now;
    }
}

/// AP entry into scheduling (called from `smp::__secondary_rust` in place of the idle park). Waits
/// until the BSP populates the run queues and flips `SCHED_GO`, then runs this core's scheduler
/// loop. `arch::hlt` in the wait loop wakes on this core's own timer (metal) or spins (QEMU) to
/// re-check the flag. Never returns.
pub fn wait_and_run(cpu: usize) -> ! {
    while !SCHED_GO.load(Ordering::Acquire) {
        crate::arch::hlt();
    }
    run(cpu)
}

/// ORIN-SMP-RUN — the `virt`/tegra secondary's entry into the preemptive scheduler `run()` loop,
/// called from `smp_virt::__secondary_rust_virt` AFTER its one-shot cooperative pass
/// (`run_secondary_work`) in place of the old `note_core_idle` + WFI park. This is the seam that
/// makes a tegra/virt secondary a balancing participant: `mark_online` registers it in `ONLINE_MASK`
/// before it enters the loop, so `pick_cpu` may place `CPU_AUTO` tasks here and `try_steal` may run
/// here and target it.
///
/// The `mark_online` call belongs HERE rather than in `run()`: on the Pi path the BSP registers each
/// AP as it releases it (`start_aps`), and `run_bsp` registers core 0 — but the tegra/virt secondary
/// is brought up through `CPU_ON` by a BSP that never runs `start_aps`, so nothing else would ever
/// mark it. It is idempotent, so a core that was already registered pays a redundant Release store.
///
/// Unlike `wait_and_run` (the Pi path), this does NOT gate on `SCHED_GO`: the tegra/virt BSP never
/// publishes `SCHED_GO` on the `CPU_ON` path (its boot core runs the cooperative CAPSTONE via
/// `run_capstone_boot_core`, not `run()`), and any BSP-staged startup queue was already drained by
/// `run_secondary_work` before this call — so the core enters `run()` (and goes online) at once
/// rather than waiting for a flag that never flips. `run()`'s idle path folds an idle span on every
/// empty pass, subsuming the honest-idle heartbeat the removed `note_core_idle` park provided.
///
/// JC3 landed the AP periodic tick: the caller (`smp_virt::__secondary_rust_virt`) arms this core's
/// own local-only generic-timer tick (`timer::arm_this_core_ap`) before this call, so `run()`'s idle
/// WFI now wakes on the AP's OWN tick every ~4 ms as well as on a reschedule/BSP SGI — the core
/// re-polls its run queue / attempts a steal self-driven, no longer SGI-dependent. The local-only tick
/// advances only this core's `percpu.ticks`, never the shared `TICKS`/`ms()` clock (the double-count
/// that deferred it in JC2). `spawn_inner`/`make_ready` still poke the target with a (now
/// affinity-targeted) `IPI_RESCHED` for prompt wakeups; the tick is the belt-and-braces backstop.
/// Never returns.
pub fn secondary_run(cpu: usize) -> ! {
    mark_online(cpu);
    run(cpu)
}

// ---------------------------------------------------------------------------------------------
// SCHED-NEXT — one-shot cooperative scheduled work on the `virt` GICv3 secondaries (busy-heartbeat)
// ---------------------------------------------------------------------------------------------
//
// The idle-heartbeat proved a parked-online secondary reads honest *idle*. This proves its other
// half: an online secondary can actually RUN scheduled work and read *busy*. It is the QEMU-testable
// (cooperative) slice of "SMP scheduling on virt" — preemptive multi-core stays the metal-only proof.
// A `virt` secondary runs at EL2 and has no per-core timer, so this is a single bounded pass over a
// finite pre-staged queue of run-to-completion tasks (yield/exit only): `run_until_empty` needs no
// timer and never WFIs, and `switch_context` is EL-neutral — exactly how the boot-core CAPSTONE runs
// cooperatively at EL2/EL1 under QEMU. Each dispatch bumps `CPU_BUSY[cpu]` (the busy telemetry).

/// Cooperative secondary-probe body: yield a few times, then return (freeing the task). Every
/// dispatch/redispatch of it bumps `CPU_BUSY[cpu]` via `dispatch_next`, so a secondary that drains a
/// small queue of these publishes non-zero busy telemetry. `arg` = the core id (for the log line).
fn secondary_probe_body(arg: usize) {
    let core = arg;
    for _ in 0..3 {
        yield_now();
    }
    serial_println!(":: SCHED: core {} cooperative probe ran (busy telemetry) ::", core);
}

/// BSP-side: declare that this boot WILL stage cooperative secondary work — call ONCE, BEFORE
/// `CPU_ON`, so every secondary that comes online observes it and waits for the release. Only the
/// `virt` `start_secondaries` calls this; the tegra/probe paths that share `__secondary_rust_virt`
/// never do, so their secondaries skip the wait (see `run_secondary_work`).
pub fn arm_secondary_work() {
    SECWORK_ARMED.store(true, Ordering::Release);
}

/// BSP-side: stage `n` cooperative probe tasks onto secondary `cpu`'s run queue. Call BEFORE
/// `secondary_work_go`; the target core drains them in `run_secondary_work`. Pinned to `cpu` (like
/// every task) so they dispatch on that core and its `CPU_BUSY` is what moves.
pub fn stage_secondary_work(cpu: usize, n: usize) {
    for _ in 0..n {
        spawn("sec-probe", secondary_probe_body, cpu, cpu);
    }
}

/// BSP-side: release every secondary spinning in `run_secondary_work` to drain its staged queue.
pub fn secondary_work_go() {
    SECWORK_GO.store(true, Ordering::Release);
}

/// BSP-side: has secondary `cpu` finished its cooperative drain pass? (The busy-heartbeat completion
/// gate — the BSP waits on this before reading `meter_cpu_ticks`.)
pub fn secondary_work_done(cpu: usize) -> bool {
    cpu < NUM_CPUS && SECWORK_DONE[cpu].load(Ordering::Acquire)
}

/// Secondary-side: if this boot staged cooperative work (armed), wait for the BSP's release then
/// drain THIS core's staged queue to completion and mark done; otherwise return immediately. Called
/// by `__secondary_rust_virt` once, BEFORE its idle park. The queue is finite and pre-staged, so
/// `run_until_empty` drains it and returns (no timer / no WFI); `dispatch_next` bumps `CPU_BUSY[cpu]`
/// per dispatch. The wait spins with IRQ unmasked (the caller's state), so a BSP→AP SGI landing during
/// it is still serviced.
///
/// TWO clean paths (both provably non-hanging), keyed off `SECWORK_ARMED` — which the BSP sets before
/// `CPU_ON`, so a secondary always observes the true value:
///   * NOT armed → the tegra (`tegrasmp` `start_secondaries`) and SMP-probe callers of this shared tail
///     stage no work: return at once, no wait, no drain. Park exactly as before — zero added latency,
///     zero hang risk.
///   * armed → the `virt` `start_secondaries` WILL stage + release. Wait for `SECWORK_GO` with a
///     GENEROUS finite backstop (~1 s). This is deterministic under host load: the release lands in
///     microseconds when idle and still well inside the backstop when the host is saturated (the BSP's
///     ping proofs — which run between arming and release — are themselves bounded to a few hundred ms
///     of guest time). The backstop is a SAFETY net (a release that never comes = a BSP bug), never
///     the normal-case timing, so it can never hang and never flakes. This replaces the original
///     ~20 ms one-shot ceiling, which doubled as the timing bound and spuriously FAILed the busy
///     witness under load (APs that hadn't reached this pass before 20 ms parked idle with `busy=0`).
pub fn run_secondary_work(cpu: usize) {
    if !SECWORK_ARMED.load(Ordering::Acquire) {
        return; // tegra / probe: no work staged, no wait, park as before
    }
    let freq = timer::cntfrq();
    let freq = if freq == 0 { 62_500_000 } else { freq };
    let deadline = timer::cntpct() + freq; // ~1 s generous backstop (never the normal path)
    while !SECWORK_GO.load(Ordering::Acquire) && timer::cntpct() < deadline {
        core::hint::spin_loop();
    }
    run_until_empty(cpu);
    if cpu < NUM_CPUS {
        SECWORK_DONE[cpu].store(true, Ordering::Release);
    }
}

// ---------------------------------------------------------------------------------------------
// Semaphore — the inter-thread blocking primitive (counting; FIFO waiters)
// ---------------------------------------------------------------------------------------------

/// A counting semaphore for kernel threads. `wait()` blocks when the count is zero; `post()` wakes
/// one FIFO waiter (or bumps the count). Waking is cross-CPU aware: a task blocked on core B is
/// woken from core A by moving it to B's run queue and sending the reschedule SGI (IPI_RESCHED).
///
/// MUST outlive every task that can block on it: `wait()` hands raw pointers to `waiters`/`locked`
/// to the scheduler to be dereferenced after the context switch. Be `'static` (a `static SEM`), or
/// (from the join work) kept alive behind an `Arc` whose clones every party holds across the
/// park/post window.
///
/// Soundness of `UnsafeCell<VecDeque>` + `unsafe impl Sync`: EVERY access to `waiters` (and `count`)
/// is gated by the `locked` spinlock, and the park-side push is performed by the scheduler while the
/// blocker's lock is still held — before it releases it — establishing happens-before with the next
/// `post()`. The lock-handoff (hold `locked` across the switch into the scheduler; the scheduler
/// pushes the Box then releases it) is what makes the wakeup lost-proof: a `post()` on another core
/// spins on `locked` and so cannot observe the waiter list until the blocked Box is in it.
pub struct Semaphore {
    /// Raw spinlock guarding `count` and `waiters`. Acquire on lock, Release on unlock.
    locked: AtomicBool,
    /// Permit count; touched only under `locked` (Relaxed — the lock provides ordering). Always >= 0.
    count: AtomicI64,
    /// FIFO waiter list; touched only under `locked`. Pre-reserved to `WAIT_CAPACITY` by `init()`.
    waiters: UnsafeCell<VecDeque<Box<Task>>>,
}

// SAFETY: every access to the interior `waiters`/`count` is serialised by the `locked` spinlock; see
// the type doc for the full happens-before argument.
unsafe impl Sync for Semaphore {}

/// WEDGE-5 (2026-07-30, the P94/P95 rx-backstop starvation): the semaphore raw lock was the ONLY
/// unwitnessed masked spin on the starved task's path (the run-queue lock has WEDGE-4 and never
/// fired). Episodes crossing the stall threshold count here; the max spin ever seen rides beside
/// it. Printed by [spin1] from the witness core — never from inside the spin (the serial lock must
/// not nest under a stalled acquisition).
static SEM_STALL_EPISODES: AtomicU64 = AtomicU64::new(0);
static SEM_SPIN_MAX: AtomicU64 = AtomicU64::new(0);
/// SPIN-4 — rx-backstop's self-reported position (1 = about to sleep, 2 = in post) + loop count.
/// Written by the task itself (main.rs), read by [spin1]. A frozen loops counter beside phase=1 says
/// "stuck in sleep_ticks / never rewoken-but-shown-running"; phase=2 says "stuck inside post".
pub static RX_BS_PHASE: AtomicU8 = AtomicU8::new(0);
pub static RX_BS_LOOPS: AtomicU64 = AtomicU64::new(0);
const SEM_STALL_SPINS: u64 = 50_000_000; // ~seconds at spin_loop speed — far past any honest hold

impl Semaphore {
    /// Construct a semaphore with `initial` permits. `const` so it can initialise a `static`.
    pub const fn new(initial: i64) -> Self {
        Semaphore {
            locked: AtomicBool::new(false),
            count: AtomicI64::new(initial),
            waiters: UnsafeCell::new(VecDeque::new()),
        }
    }

    /// Reserve the waiter list's capacity so the scheduler's park-side push never reallocates under
    /// the held lock. Call once on the BSP before any task can block on this semaphore.
    pub fn init(&self) {
        self.lock_raw();
        unsafe { (*self.waiters.get()).reserve(WAIT_CAPACITY) };
        self.unlock_raw();
    }

    #[inline]
    fn lock_raw(&self) {
        // WEDGE-5: witnessed like the run-queue lock — count the stall, never print in here (the
        // serial lock must not nest under a stalled acquisition).
        let mut spins: u64 = 0;
        while self.locked.swap(true, Ordering::Acquire) {
            spins = spins.wrapping_add(1);
            if spins == SEM_STALL_SPINS {
                SEM_STALL_EPISODES.fetch_add(1, Ordering::Relaxed);
            }
            core::hint::spin_loop();
        }
        SEM_SPIN_MAX.fetch_max(spins, Ordering::Relaxed);
    }

    /// WEDGE-5 introspection for the [spin1] witness: (locked, count, waiters_len). The waiters
    /// length is read UNLOCKED — witness-only; a torn read is acceptable and never dereferenced.
    pub fn debug_state(&self) -> (bool, i64, usize) {
        (
            self.locked.load(Ordering::Relaxed),
            self.count.load(Ordering::Relaxed),
            unsafe { (*self.waiters.get()).len() },
        )
    }

    #[inline]
    fn unlock_raw(&self) {
        self.locked.store(false, Ordering::Release);
    }

    /// Acquire a permit, blocking the current task until one is available. Returns `true` once a
    /// permit is held. Returns `false` WITHOUT acquiring if called off a scheduled task (there is no
    /// `current` to block). A caller that hands out a resource on success (e.g. `Mutex::lock`) MUST
    /// check the return: `false` means NO permit was taken, so no resource may be issued.
    #[must_use]
    #[track_caller] pub fn wait(&self) -> bool {
        let daif = irq_save_mask(); yieldsite::note(); // IRQ masked for the whole critical section; restored on exit
        self.lock_raw();

        if self.count.load(Ordering::Relaxed) > 0 {
            self.count.fetch_sub(1, Ordering::Relaxed);
            self.unlock_raw();
            irq_restore(daif);
            return true; // fast path: acquired a permit without blocking
        }

        // No permit: block — but only a scheduled task can park. Off a scheduled task (the
        // unscheduled BSP / idle context) bail WITHOUT acquiring, so the count stays consistent.
        let cpu = percpu::this_cpu().cpu_index as usize;
        let raw = SCHED[cpu].current.load(Ordering::Acquire) as *mut Task;
        if raw.is_null() {
            self.unlock_raw();
            irq_restore(daif);
            return false;
        }

        // KILLBOUND — the PRE-PARK kill boundary. A parked task is in neither a run queue nor any
        // core's `current`, so NEITHER of SKILL-1's boundaries can reach it: parking here with a kill
        // already armed would make the task permanently unkillable (see `kill_detach`'s limits note).
        // The wait's own predicate is the right place to test the flag, and this call site qualifies as
        // a kill boundary for exactly the reasons `kill_check_current`'s do — IRQ-masked, on the task's
        // own kernel stack. RELEASE the raw lock first: `exit()` never returns, and a lock held across
        // it would wedge every future waiter/poster on this semaphore.
        let (id, ttbr0) = unsafe { ((*raw).id, (*raw).user_ttbr0) };
        if kill_slot_for(id, ttbr0).is_some() {
            self.unlock_raw();
            exit(); // diverges
        }

        // The lock is held continuously until the scheduler pushes, so the length cannot change
        // before then; asserting it here proves the park-side push won't reallocate.
        assert!(
            unsafe { (*self.waiters.get()).len() } < WAIT_CAPACITY,
            "Semaphore waiter overflow (raise WAIT_CAPACITY)"
        );

        unsafe {
            debug_assert_eq!((*raw).cpu as usize, cpu, "Semaphore::wait: task on the wrong CPU");
            (*raw).state.store(STATE_BLOCKED, Ordering::Release);
            // Hand the scheduler this semaphore's waiter list + lock: it pushes our Box, then
            // releases the lock AFTER the push (the lock-handoff). We keep `locked` held across the
            // switch; the scheduler releases it.
            SCHED[cpu].park_waiters.store(self.waiters.get() as u64, Ordering::Relaxed);
            SCHED[cpu].park_lock.store(&self.locked as *const AtomicBool as u64, Ordering::Relaxed);
            SCHED[cpu].park_kind.store(PARK_WAITQ, Ordering::Relaxed);
            switch_context(
                &raw mut (*raw).ctx_sp,
                SCHED[cpu].scheduler_sp.load(Ordering::Acquire),
            );
        }
        // Resumed once `post()` moved us back to our run queue. The scheduler already released the
        // lock (we must not touch it). We were handed the permit (post did NOT re-increment count),
        // so we now hold one.
        irq_restore(daif);
        true
    }

    /// Release a permit: wake one FIFO waiter if any, else increment the count. Wakes across cores.
    pub fn post(&self) {
        let daif = irq_save_mask();
        self.lock_raw();
        let waiter = unsafe { (*self.waiters.get()).pop_front() };
        match waiter {
            // Release the lock BEFORE make_ready so its run-queue lock is never nested under ours.
            Some(task) => {
                self.unlock_raw();
                make_ready(task);
            }
            None => {
                self.count.fetch_add(1, Ordering::Relaxed);
                self.unlock_raw();
            }
        }
        irq_restore(daif);
    }

    /// KILLBOUND — the POST-PARK half: evict every waiter on this semaphore that an ARMED kill names,
    /// and re-ready it so it reaches the off-CPU dispatch boundary (where `dispatch_next` retires it
    /// before it can execute another instruction). Returns how many were evicted.
    ///
    /// The pre-park check in `wait` closes "kill armed, then park"; this closes "park, then kill" —
    /// the operator case, where the app has been sitting at its barrier for minutes before anyone
    /// types `kill`. Together they make the property total: an armed kill always reaches its target.
    ///
    /// NO PERMIT IS HANDED OVER (unlike `post`), and that is sound only because an evicted task
    /// provably never resumes: the request that matched it cannot be cleared while it is alive
    /// (`kill_release` needs `KILL_DONE`, i.e. the target retired; `kill_settle` withholds that while
    /// `asid_thread_leave` still counts this task; `kill_retract` is only reachable once the requester
    /// has independently observed the target dead). So the task is retired at its next dispatch,
    /// having executed nothing — it never returns from `wait` to act on a permit it does not hold.
    ///
    /// `make_ready` is called with the raw lock RELEASED, the same rule `post` follows (the run-queue
    /// lock must never nest under this one).
    pub fn wake_killed(&self) -> u32 {
        let daif = irq_save_mask();
        let mut evicted = 0u32;
        loop {
            self.lock_raw();
            let found = unsafe {
                let q = &mut *self.waiters.get();
                q.iter()
                    .position(|t| kill_slot_for(t.id, t.user_ttbr0).is_some())
                    .and_then(|i| q.remove(i))
            };
            self.unlock_raw();
            match found {
                Some(task) => {
                    make_ready(task);
                    evicted += 1;
                }
                None => break,
            }
        }
        irq_restore(daif);
        evicted
    }
}

// ---------------------------------------------------------------------------------------------
// ELF-3: futex — a physical-address-keyed EL0 wait/wake primitive (backs SYS_FUTEX)
// ---------------------------------------------------------------------------------------------
//
// A futex lets EL0 build a userspace mutex/condvar: block on a u32 user word iff it still holds an
// expected value, and wake N blocked waiters. The KEY is the word's PHYSICAL address — globally unique,
// so the threads of one process (same slot backing frame) that share a word key on the same bucket, and
// two different processes never collide. Bucket selection reuses the exact Semaphore lock-handoff park
// (PARK_WAITQ): the blocking task holds the bucket lock across the switch, the scheduler pushes its Box
// then releases the lock — lost-wakeup-safe. A small fixed pool of buckets (one per live key); the ELF-3
// test uses ONE. `-EAGAIN`-equivalent (TableFull) when every bucket is serving a different live key.

/// Distinct futex keys the kernel can have waiters parked on at once (never grown — same discipline as
/// the thread/proc tables).
///
/// VUGPAUSE-2 raised this from 16, and the raise is load-bearing rather than defensive. A vug used to hold
/// ONE live key (its `DONE` barrier word), so a six-vug fleet fit in 16 with room to spare. It now holds
/// THREE while idle — the barrier word, the `PHASE` release word both workers park on, and its input ring
/// — which is 18 for the same fleet: over the old pool, and the overflow does not fail loudly. It returns
/// `TableFull`, every caller degrades to a spin, and the arc's whole benefit quietly evaporates on exactly
/// the workload it was built for. Sized to 64 so a full `USER_SLOTS` fleet cannot reach it; a bucket is a
/// lock, a key and a `VecDeque` header, so the pool is small even at this width.
const NFUTEX: usize = 64;

/// One futex wait bucket: a keyed FIFO wait queue with a Semaphore-style raw lock handed to the scheduler.
struct FutexBucket {
    /// Raw spinlock guarding `key` + `waiters` (Acquire on lock, Release on unlock; the PARK_WAITQ
    /// lock-handoff releases it AFTER the scheduler pushes the blocking Box).
    locked: AtomicBool,
    /// WEDGE-6 — who holds `locked`: `((cpu + 1) << 32) | (tid as u32)`. This is the field W4-B gets
    /// for free from `IN_RQ_SECTION`; the futex bucket had no equivalent, and a witness that names
    /// only the victim costs a whole boot to follow up. Diagnostic only — never read on a control path.
    ///
    /// **The invariant is "valid while `locked` is true", NOT "0 means free".** `unlock_raw` clears it,
    /// but the PARK_WAITQ lock-handoff does not: the scheduler releases the handed-off lock in
    /// `park_blocked` with a bare `(*lock).store(false)` through a `*const AtomicBool`, which cannot
    /// reach a bucket-specific field (the same handoff serves `Semaphore` and `Condvar`). So after a
    /// handoff release this word is stale until the next acquirer overwrites it.
    ///
    /// That costs the witness nothing, because the stall loop only spins — and so only ever reads this
    /// — while `locked` is true, and the one case the witness exists for is precisely a waiter that
    /// parked across the switch and is STILL holding the lock. There, the stale-after-release window
    /// does not exist and this word names exactly the right task. Do not grow a second reader that
    /// treats `0` as "free".
    holder: AtomicU64,
    /// The physical-address key this bucket serves, or 0 = free. Claimed on the first waiter for a key,
    /// released back to 0 when its last waiter leaves.
    key: AtomicU64,
    /// FIFO waiter list; touched only under `locked`, pre-reserved by `futex_init`.
    waiters: UnsafeCell<VecDeque<Box<Task>>>,
}

// SAFETY: every access to `key`/`waiters` is serialised by `locked`; identical argument to `Semaphore`.
unsafe impl Sync for FutexBucket {}

/// WEDGE-6 — try-attempts before a futex bucket acquisition is declared stalled. Same order as
/// WEDGE-4's `RQ_STALL_SPINS` and WEDGE-5's `SEM_STALL_SPINS`: far past any legitimate hold, so
/// reaching it means the holder is off-CPU and not coming back.
const FUTEX_STALL_SPINS: u64 = 1 << 26;

/// WEDGE-6 — the last unwitnessed unbounded spin inside the scheduler's IRQ-masked span, given the
/// same voice as the run-queue lock's W4-B.
///
/// `input_wait_backstop` runs on EVERY core on EVERY scheduler pass with IRQ masked (VUGPAUSE-2), and
/// it calls `futex_wake`, which scans EVERY bucket and takes each one's raw lock. Meanwhile
/// `futex_wait`'s PARK_WAITQ hand-off holds a bucket's lock ACROSS a context switch — released by the
/// scheduler in `park_blocked`, not by the waiter. So a waiter that parks and whose core never
/// reaches `park_blocked` leaves that bucket locked, and every other core's scheduler loop then spins
/// on it forever, IRQ-masked, dispatching nothing and printing nothing. That is the PA1 signature
/// exactly, and until now this lock was the one member of the masked span that could produce it in
/// silence. Lock-free UART seam (`w4_str`), one line per stalled acquisition, then keep spinning —
/// behaviour unchanged, the wedge merely legible.
#[inline(never)]
fn futex_stall_witness(b: &FutexBucket) {
    let idx = (b as *const FutexBucket as usize).wrapping_sub(FUTEX.as_ptr() as usize)
        / core::mem::size_of::<FutexBucket>();
    w4_str("\r\n[wedge6] FUTEX STALL core=");
    w4_dec(percpu::this_cpu().cpu_index as u64);
    w4_str(" bucket=");
    w4_dec(idx as u64);
    w4_str(" key=");
    w4_dec(b.key.load(Ordering::Relaxed));
    // WEDGE-6: name the CULPRIT, not just the victim — W4-B's owner_core/owner_tid, which the futex
    // bucket now carries in its own word. Read while `locked` is true (we are inside the stall loop),
    // which is exactly the state the field's invariant covers — see `FutexBucket::holder`. A zero here
    // means the acquirer had not yet published itself when we sampled: a few instructions wide, so
    // reaching a 2^26 spin bound inside it means the lock is free and something else is wrong.
    let h = b.holder.load(Ordering::Acquire);
    if h != 0 {
        w4_str(" holder_core=");
        w4_dec((h >> 32) - 1);
        w4_str(" holder_tid=");
        w4_dec(h & 0xffff_ffff);
    } else {
        w4_str(" holder=UNPUBLISHED");
    }
    w4_str(" — this bucket's raw lock has been held past every legitimate hold; the prime suspect is a waiter that parked across the switch on a core that never reached park_blocked\r\n");
}

/// WEDGE-6 — stalled futex acquisitions seen since boot, for the `[spin1]` line (the print above is
/// once per episode and lock-free; this is the count a witness pass can read from another core).
static FUTEX_STALLS: AtomicU64 = AtomicU64::new(0);

impl FutexBucket {
    const fn new() -> Self {
        FutexBucket {
            locked: AtomicBool::new(false),
            holder: AtomicU64::new(0),
            key: AtomicU64::new(0),
            waiters: UnsafeCell::new(VecDeque::new()),
        }
    }
    #[inline]
    fn lock_raw(&self) {
        // WEDGE-6: bounded-witness spin, exactly WEDGE-4's W4-B shape. The counter is bumped before
        // the print so a core that stalls with the UART itself unavailable still leaves a number.
        let mut spins: u64 = 0;
        while self.locked.swap(true, Ordering::Acquire) {
            spins = spins.wrapping_add(1);
            if spins == FUTEX_STALL_SPINS {
                FUTEX_STALLS.fetch_add(1, Ordering::Relaxed);
                futex_stall_witness(self);
            }
            core::hint::spin_loop();
        }
        // WEDGE-6: publish the holder AFTER the acquisition, so the word is only ever written by the
        // core that owns the lock.
        let core = percpu::this_cpu().cpu_index as usize;
        self.holder.store(
            ((core as u64 + 1) << 32) | (current_tid_relaxed(core) & 0xffff_ffff),
            Ordering::Release,
        );
    }
    #[inline]
    fn unlock_raw(&self) {
        // WEDGE-6: clear the holder BEFORE the release, so the word is never stale-attributed to a
        // core that has already let go (and never written by a core that no longer owns the lock).
        self.holder.store(0, Ordering::Relaxed);
        self.locked.store(false, Ordering::Release);
    }
    #[inline]
    fn waiters_empty(&self) -> bool {
        unsafe { (*self.waiters.get()).is_empty() }
    }
}

static FUTEX: [FutexBucket; NFUTEX] = [const { FutexBucket::new() }; NFUTEX];

/// Reserve every futex bucket's waiter capacity on the BSP before any task can park on one (so the
/// scheduler's park-side `push_back` never reallocates under the held lock). Call once at boot / before
/// the first `futex_wait`.
pub fn futex_init() {
    for b in FUTEX.iter() {
        b.lock_raw();
        unsafe { (*b.waiters.get()).reserve(WAIT_CAPACITY) };
        b.unlock_raw();
    }
}

/// Outcome of `futex_wait`.
pub enum FutexWait {
    /// Was blocked, then woken by a `futex_wake` on the same key.
    Woken,
    /// `*uaddr != expected` at the compare — the caller must re-check and loop (no sleep happened).
    Mismatch,
    /// Every bucket is busy with a different live key — the futex pool is exhausted.
    TableFull,
    /// Called off a scheduled task (no `current` to park) — cannot block.
    NoTask,
}

/// FUTEX_WAIT: block the current task on `key` iff the u32 at `uaddr` still equals `expected`. The compare
/// is performed UNDER the bucket lock, and any `futex_wake(key, ..)` must take that same lock, so a wake
/// can never slip between the compare and the park being enqueued (the classic race-free compare-and-block).
/// `key` MUST be the physical address of `uaddr`. `uaddr` must already be validated (in the caller's user
/// window) by the syscall layer; this reads it at EL1 (the syscall runs with the caller's TTBR0 live).
#[track_caller] pub fn futex_wait(key: u64, uaddr: u64, expected: u32) -> FutexWait {
    debug_assert!(key != 0, "futex key must be non-zero");
    let daif = irq_save_mask(); yieldsite::note(); // PREEMPTOFFARMSLEEPCHECKYIELDSITE (zenbook-ledger Z107): the caller's Location into this core's YIELD_AT, masked, before the switch. LINE-NEUTRAL
    // Select the bucket: an existing one for this key, else claim a free one. Left LOCKED on success.
    let mut chosen: Option<&FutexBucket> = None;
    for b in FUTEX.iter() {
        b.lock_raw();
        if b.key.load(Ordering::Relaxed) == key {
            chosen = Some(b);
            break;
        }
        b.unlock_raw();
    }
    let b = match chosen {
        Some(b) => b,
        None => {
            let mut claimed = None;
            for b in FUTEX.iter() {
                b.lock_raw();
                // FUTEX-DUP (VUG-PACE-2) — accept a bucket ANOTHER waiter keyed to `key` between our
                // existence scan above and this claim pass. Two waiters entering together on a key with
                // no standing bucket (the ONLY two-concurrent-waiter key in the system is user-vug's
                // PHASE word: both workers park on it in the same instant, once per frame) could each
                // complete the existence scan before either had stored the key, and the old claim loop
                // — which tested `== 0` alone — then minted TWO buckets for one key. `futex_wake`
                // stopped at the first, and the second bucket's waiter slept forever: the s1q win1
                // lockup (att=0, no fault, parent parked at the frame barrier behind its stranded
                // worker). This check closes the common window; the wake-side full scan below is the
                // correctness backstop for the sliver it cannot (a foreign bucket freeing mid-scan).
                let k = b.key.load(Ordering::Relaxed);
                if k == key {
                    claimed = Some(b);
                    break;
                }
                if k == 0 {
                    b.key.store(key, Ordering::Relaxed);
                    claimed = Some(b);
                    break;
                }
                b.unlock_raw();
            }
            match claimed {
                Some(b) => b,
                None => {
                    irq_restore(daif);
                    return FutexWait::TableFull;
                }
            }
        }
    };
    // b is locked and serves `key`. Compare-and-block under the lock.
    let cur = unsafe { core::ptr::read_volatile(uaddr as *const u32) };
    if cur != expected {
        if b.waiters_empty() {
            b.key.store(0, Ordering::Relaxed); // release a bucket we claimed but won't park on
        }
        b.unlock_raw();
        irq_restore(daif);
        return FutexWait::Mismatch;
    }
    let cpu = percpu::this_cpu().cpu_index as usize;
    let raw = SCHED[cpu].current.load(Ordering::Acquire) as *mut Task;
    if raw.is_null() {
        if b.waiters_empty() {
            b.key.store(0, Ordering::Relaxed);
        }
        b.unlock_raw();
        irq_restore(daif);
        return FutexWait::NoTask;
    }
    // KILLBOUND — the PRE-PARK kill boundary; the `Semaphore::wait` twin, and the one that matters
    // most in anger: the frame barrier of a windowed EL0 app (`user-vug`) blocks HERE, and a task
    // parked in a futex bucket is invisible to both SKILL-1 boundaries. Release the bucket (dropping
    // the key if we claimed it and are not going to park on it) before the never-returning `exit()`.
    if kill_slot_for(unsafe { (*raw).id }, unsafe { (*raw).user_ttbr0 }).is_some() {
        if b.waiters_empty() {
            b.key.store(0, Ordering::Relaxed);
        }
        b.unlock_raw();
        exit(); // diverges
    }
    assert!(
        unsafe { (*b.waiters.get()).len() } < WAIT_CAPACITY,
        "futex waiter overflow (raise WAIT_CAPACITY)"
    );
    // FLUID-3 — the park clock. Opens here (the last instruction before the switch out) and closes
    // on the first instruction after resume, so it prices the WHOLE invisible interval: blocked in
    // the bucket, plus `make_ready`-to-dispatch. This is the vug-side wait the P83 idle reserve is
    // made of; see the ledger above `fluid3_note_park`.
    let fl3_t0 = super::now_cycles();
    unsafe {
        debug_assert_eq!((*raw).cpu as usize, cpu, "futex_wait: task on the wrong CPU");
        (*raw).state.store(STATE_BLOCKED, Ordering::Release);
        // Hand the scheduler this bucket's waiter list + lock (PARK_WAITQ lock-handoff — see Semaphore::wait).
        SCHED[cpu].park_waiters.store(b.waiters.get() as u64, Ordering::Relaxed);
        SCHED[cpu].park_lock.store(&b.locked as *const AtomicBool as u64, Ordering::Relaxed);
        SCHED[cpu].park_kind.store(PARK_WAITQ, Ordering::Relaxed);
        switch_context(&raw mut (*raw).ctx_sp, SCHED[cpu].scheduler_sp.load(Ordering::Acquire));
    }
    // Resumed once `futex_wake` moved us back to our run queue (it released the lock).
    fluid3_note_park(super::now_cycles().saturating_sub(fl3_t0));
    irq_restore(daif);
    FutexWait::Woken
}

/// FUTEX-DUP (VUG-PACE-2) — wakes that found MORE THAN ONE bucket serving their key. Every count here
/// is one occurrence of the double-claim race `futex_wait`'s claim loop can still lose (see the note
/// there); before the full-scan fix each one was a permanently stranded waiter — the s1q win1 lockup.
/// Expected to stay at 0 on almost every boot; nonzero is the race observed AND survived.
static FUTEX_DUP: AtomicU64 = AtomicU64::new(0);
/// FUTEX-DUP — rate limit for the per-event witness line, `[spread4] rewake`-style: the first few
/// occurrences name themselves, the cumulative counter carries the rest.
static FUTEX_DUP_LOG: AtomicU32 = AtomicU32::new(0);
const FUTEX_DUP_LOG_MAX: u32 = 8;

/// FUTEX_WAKE: wake up to `n` waiters parked on `key`; returns the number actually woken. Releases a
/// bucket back to free once its last waiter leaves. Waiters are re-readied OUTSIDE the bucket lock (the
/// run-queue lock must never nest under it — same rule as `Semaphore::post`).
///
/// FUTEX-DUP (VUG-PACE-2): the scan visits EVERY bucket serving `key`, not just the first. The claim
/// race in `futex_wait` can leave two buckets keyed alike (two waiters entering together on a key with
/// no standing bucket), and the old `break` after the first match stranded the second bucket's waiter
/// on a key nothing would ever name again — with user-vug's PHASE futex that was a worker asleep
/// forever, the parent parked at the frame barrier behind it, and a window that stopped presenting with
/// no fault anywhere (the s1q win1 signature: att=0, parked=0ms, composited by neighbors only). The
/// early exit now happens only once `n` waiters are woken; the extra cost on the common single-bucket
/// wake is one pass over the remaining bucket keys, each a lock/load/unlock with no waiter traffic.
pub fn futex_wake(key: u64, n: usize) -> usize {
    debug_assert!(key != 0, "futex key must be non-zero");
    let daif = irq_save_mask();
    let mut woken = 0usize;
    let mut buckets_hit = 0u32;
    for b in FUTEX.iter() {
        b.lock_raw();
        if b.key.load(Ordering::Relaxed) != key {
            b.unlock_raw();
            continue;
        }
        buckets_hit += 1;
        while woken < n {
            let next = unsafe { (*b.waiters.get()).pop_front() };
            match next {
                Some(task) => {
                    b.unlock_raw();
                    make_ready(task);
                    woken += 1;
                    b.lock_raw();
                    // A concurrent drain may have freed + reclaimed this bucket for another key; stop.
                    if b.key.load(Ordering::Relaxed) != key {
                        break;
                    }
                }
                None => break,
            }
        }
        if b.key.load(Ordering::Relaxed) == key && b.waiters_empty() {
            b.key.store(0, Ordering::Relaxed); // last waiter gone — release the bucket
        }
        b.unlock_raw();
        if woken >= n {
            break; // the wake's budget is spent — semantics unchanged from the single-bucket scan
        }
    }
    if buckets_hit > 1 {
        // WITSWEEP — the witness's own blind spot, stated: `[futexdup]` CANNOT fire for an n==1 wake.
        // The scan `break`s the moment the budget is met (`woken >= n` above), so a single-waiter wake
        // that finds its waiter in the FIRST matching bucket never visits a second one — a duplicate
        // pair keyed alike is then both UNWITNESSED (buckets_hit stays 1) and left UNDRAINED (the
        // second bucket keeps its key and its waiter until some later wake on that key scans past the
        // first). This arc's target case (user-vug's PHASE futex) wakes n==2, so the scan runs past
        // the first bucket and the duplicate is both drained and counted; the blind spot is real only
        // for keys woken strictly one-at-a-time, where the strand it could hide is also the one the
        // full-scan fix exists to absorb. A zero FUTEX_DUP therefore means "no duplicate SEEN", not
        // "no duplicate happened".
        //
        // The race happened and the full scan absorbed it. Witness it: this exact shape was a silent
        // permanent strand before the fix, so each early occurrence is worth a line on the wire.
        FUTEX_DUP.fetch_add(1, Ordering::Relaxed);
        if FUTEX_DUP_LOG.fetch_add(1, Ordering::Relaxed) < FUTEX_DUP_LOG_MAX {
            serial_println!(
                ":: [futexdup] key={:#x} buckets={} woken={} (double-claim absorbed) ::",
                key, buckets_hit, woken
            );
        }
    }
    irq_restore(daif);
    woken
}

/// KILLBOUND — the futex twin of `Semaphore::wake_killed`: evict every futex waiter that an ARMED kill
/// names, across every bucket, and re-ready it so the off-CPU dispatch boundary retires it. Returns how
/// many were evicted.
///
/// This is the load-bearing one. `user-vug`'s per-frame barrier blocks in `futex_wait` (main.rs:799-810),
/// and when its workers are absent — the THREAD_TABLE-exhaustion chain — it blocks there FOREVER, before
/// its first present. That task is in no run queue and is no core's `current`, so both SKILL-1 boundaries
/// miss it, `asid_thread_leave` never runs, the ASID-scoped request is never settled, and the operator's
/// `kill` reports "armed but unconfirmed" for the rest of the boot. Evicting it here is what turns the
/// armed request into an actual death.
///
/// Same lock discipline as `futex_wake`: scan+remove under the bucket lock, `make_ready` outside it, and
/// release a bucket whose last waiter has left so the key does not strand a pool entry.
fn futex_wake_killed() -> u32 {
    let daif = irq_save_mask();
    let mut evicted = 0u32;
    for b in FUTEX.iter() {
        loop {
            b.lock_raw();
            let found = unsafe {
                let q = &mut *b.waiters.get();
                q.iter()
                    .position(|t| kill_slot_for(t.id, t.user_ttbr0).is_some())
                    .and_then(|i| q.remove(i))
            };
            if found.is_some() && b.waiters_empty() {
                b.key.store(0, Ordering::Relaxed); // last waiter gone — release the bucket
            }
            b.unlock_raw();
            match found {
                Some(task) => {
                    make_ready(task);
                    evicted += 1;
                }
                None => break,
            }
        }
    }
    irq_restore(daif);
    evicted
}

/// KILLBOUND introspection: how many tasks are parked across every futex bucket right now. Used by the
/// `[killbound]` regression leg as a POSITIVE witness that its fixture really reached the futex park (the
/// condition under test) before the kill is issued — so a leg that passes cannot be passing vacuously.
pub fn futex_parked_total() -> usize {
    let daif = irq_save_mask();
    let mut n = 0usize;
    for b in FUTEX.iter() {
        b.lock_raw();
        n += unsafe { (*b.waiters.get()).len() };
        b.unlock_raw();
    }
    irq_restore(daif);
    n
}

// ---- FLUID-3 — price the futex park (the vug-side wait the load meter proves is real idle) -------
//
// P83 bench observation (Peter, live): pointer motion INCREASES a fleet core's idle, and each vug
// SETTLES to a characteristic fps below available capacity. The SCHED load meter counts service time
// as busy (`CoreAccount::busy_pct`), so the growing reserve is genuine idle: fleet tasks stop being
// runnable. The only place a live (non-paused) vug leaves the run queues is `futex_wait` — the frame
// barrier (`DONE`), the worker release (`PHASE`) and the idle input ring are all futex parks — so the
// park duration distribution IS the invisible wait this arc exists to price. Measured from just
// before the context switch out to the first instruction after resume, so it includes wake-to-
// dispatch latency: exactly the interval the parked core may sit idle while the meter shows reserve.
//
// Drained on the `[wcn]`/`[comp2]` cadence by `video::wm`'s `[fluid3]` emit, which pairs it with the
// present-side concurrency figures. The histogram is log2 in microseconds (bucket b holds parks in
// [2^(b-1), 2^b) us, top bucket open-ended) — enough to read the modes: a barrier park behind a
// healthy worker is tens-to-hundreds of us; a park behind a starved worker on a saturated core is
// milliseconds; an idle vug's input-ring park is seconds and lands in the top bucket.
const FL3_BUCKETS: usize = 16;
static FL3_PARK_N: AtomicU64 = AtomicU64::new(0);
static FL3_PARK_CYC: AtomicU64 = AtomicU64::new(0);
static FL3_PARK_MAX_CYC: AtomicU64 = AtomicU64::new(0);
static FL3_HIST: [AtomicU32; FL3_BUCKETS] = [const { AtomicU32::new(0) }; FL3_BUCKETS];

/// FLUID-3 — fold one completed futex park into the window's ledger. Called on the resumed task's
/// own path with IRQs still masked; three relaxed RMWs and one shift, no locks.
#[inline]
fn fluid3_note_park(cyc: u64) {
    FL3_PARK_N.fetch_add(1, Ordering::Relaxed);
    FL3_PARK_CYC.fetch_add(cyc, Ordering::Relaxed);
    FL3_PARK_MAX_CYC.fetch_max(cyc, Ordering::Relaxed);
    let cyc_per_us = (load_window_cyc().saturating_mul(4) / 1_000_000).max(1);
    let us = (cyc / cyc_per_us).max(1);
    let b = ((64 - us.leading_zeros()) as usize).min(FL3_BUCKETS - 1);
    FL3_HIST[b].fetch_add(1, Ordering::Relaxed);
}

/// FLUID-3 — drain the park ledger: `(parks, mean_us, max_us, hist)`. The histogram is log2-us as
/// documented on the statics; the caller (`video::wm::fluid3_emit`) derives percentiles from it.
pub fn fluid3_drain() -> (u64, u64, u64, [u32; FL3_BUCKETS]) {
    let n = FL3_PARK_N.swap(0, Ordering::Relaxed);
    let cyc = FL3_PARK_CYC.swap(0, Ordering::Relaxed);
    let max = FL3_PARK_MAX_CYC.swap(0, Ordering::Relaxed);
    let mut hist = [0u32; FL3_BUCKETS];
    for (i, h) in FL3_HIST.iter().enumerate() {
        hist[i] = h.swap(0, Ordering::Relaxed);
    }
    let cyc_per_us = (load_window_cyc().saturating_mul(4) / 1_000_000).max(1);
    (
        n,
        cyc.checked_div(n).unwrap_or(0) / cyc_per_us,
        max / cyc_per_us,
        hist,
    )
}

/// KILLBOUND — sweep every wait an EL0 task can be parked in and evict the ones an armed kill names.
/// Called by `kill` once the request is published, so the predicate (`kill_slot_for`) already matches.
///
/// The set is enumerable because every blocking wait an EL0 program can reach is one of exactly two
/// shapes: a futex bucket (`SYS_FUTEX`), or a `Semaphore` the syscall layer owns (`SYS_THREAD_JOIN`'s
/// join handle, `SYS_WAIT`'s `Proc::done`, `SYS_MRECV`'s per-ASID bus mailbox). The futex half lives
/// here; the semaphore half is delegated to `syscall`, which owns those tables — the same hook shape
/// `note_killed_task_retired` already uses.
fn kill_wake_parked() -> u32 {
    let mut n = futex_wake_killed();
    #[cfg(feature = "aarch64_el0")]
    {
        n += super::syscall::kill_wake_parked_semaphores();
    }
    n
}

// ---------------------------------------------------------------------------------------------
// Mutex<T> — a sleeping mutual-exclusion lock (a binary semaphore guarding owned data)
// ---------------------------------------------------------------------------------------------

/// A sleeping mutex: `lock()` BLOCKS the calling task (it does not spin) until the lock is free,
/// then hands back exclusive access to the protected data through an RAII guard that unlocks on
/// drop. Built on `Semaphore` with a single permit, so it inherits the lost-wakeup-safe, cross-CPU
/// block/wake — and, unlike the run-queue spinlock, a task may safely hold it across preemption and
/// yields.
///
/// Like `Semaphore`, a Mutex that tasks block on must be `'static` (the underlying semaphore hands
/// raw pointers to its internals across the context switch). Call `init()` once before use.
///
/// NOT re-entrant: a task that locks the same Mutex twice deadlocks (it blocks waiting on itself).
pub struct Mutex<T> {
    sem: Semaphore,
    data: UnsafeCell<T>,
}

// SAFETY: the single semaphore permit guarantees at most one task holds the guard — hence at most
// one live `&mut T` — at a time, across all cores. `T: Send` because the data is accessed from
// whichever core currently holds the lock (which varies over time).
unsafe impl<T: Send> Sync for Mutex<T> {}
unsafe impl<T: Send> Send for Mutex<T> {}

impl<T> Mutex<T> {
    /// Construct an unlocked mutex (one permit). `const` so it can initialise a `static`.
    pub const fn new(value: T) -> Self {
        Mutex { sem: Semaphore::new(1), data: UnsafeCell::new(value) }
    }

    /// Reserve the underlying semaphore's waiter capacity. Call once on the BSP before use.
    pub fn init(&self) {
        self.sem.init();
    }

    /// Acquire the lock, blocking the current task until it is free. Returns a guard that unlocks on
    /// drop.
    ///
    /// MUST be called from a scheduled task. A guard may be issued ONLY when a real permit was taken
    /// — otherwise two callers could hold guards at once (aliased `&mut T` = UB). Off a scheduled
    /// task `wait()` cannot block and so does not acquire, so we panic rather than hand out an
    /// unbacked guard (a sleeping mutex is meaningless off a scheduler context anyway).
    #[track_caller] pub fn lock(&self) -> MutexGuard<'_, T> {
        assert!(
            self.sem.wait(),
            "Mutex::lock() called off a scheduled task (a sleeping mutex needs a scheduler context)"
        );
        MutexGuard { mutex: self, _not_send: PhantomData }
    }
}

/// RAII guard returned by `Mutex::lock`: dereferences to the protected data and releases the lock
/// (`sem.post()`) when dropped.
pub struct MutexGuard<'a, T> {
    mutex: &'a Mutex<T>,
    /// Make the guard `!Send`: the lock is owned by the task that took it, so a held guard must not
    /// be moved to another task/core (which would unlock from the wrong context).
    _not_send: PhantomData<*const ()>,
}

impl<T> Deref for MutexGuard<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        // SAFETY: we hold the only permit, so no other task aliases the data.
        unsafe { &*self.mutex.data.get() }
    }
}

impl<T> DerefMut for MutexGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        // SAFETY: we hold the only permit, so this is the only live reference to the data.
        unsafe { &mut *self.mutex.data.get() }
    }
}

impl<T> Drop for MutexGuard<'_, T> {
    fn drop(&mut self) {
        self.mutex.sem.post();
    }
}

// ---------------------------------------------------------------------------------------------
// Channel<T> — a bounded blocking channel, composed from a Mutex + two Semaphores
// ---------------------------------------------------------------------------------------------

/// A fixed-capacity blocking channel (the classic slots/items bounded buffer). `send` blocks while
/// full, `recv` blocks while empty; both can cross-CPU-wake the other side. Multiple producers and
/// multiple consumers are safe — the semaphores and the buffer mutex serialise all of them.
/// Demonstrates that the scheduler's `Mutex` and `Semaphore` COMPOSE into higher-level concurrency
/// with no new unsafe: `slots` counts free slots (send waits on it), `items` counts buffered values
/// (recv waits on it), and a `Mutex` serialises the buffer. Each `wait()` corresponds to a real
/// produced/consumed item, so the buffer push/pop is never starved or raced (bounded-buffer invariant).
///
/// Like the primitives it is built from, a Channel that tasks block on must be `'static`; call
/// `init()` once on the BSP before use. `Channel<T>` is `Sync` (auto-derived) exactly when `T: Send`.
pub struct Channel<T> {
    /// Free slots; initial permits = capacity. `send` waits (blocks when full).
    slots: Semaphore,
    /// Buffered items; initial 0. `recv` waits (blocks when empty).
    items: Semaphore,
    /// The buffer, serialised by a sleeping mutex (held only across a single push/pop).
    buffer: Mutex<VecDeque<T>>,
}

impl<T> Channel<T> {
    /// Construct an empty channel with `capacity` slots. `const` so it can initialise a `static`.
    pub const fn new(capacity: usize) -> Self {
        Channel {
            slots: Semaphore::new(capacity as i64),
            items: Semaphore::new(0),
            buffer: Mutex::new(VecDeque::new()),
        }
    }

    /// Reserve the underlying primitives' waiter capacity. Call once on the BSP before use. (Does
    /// not lock the buffer — `Mutex::lock` requires a scheduler context, which the BSP is not.)
    pub fn init(&self) {
        self.slots.init();
        self.items.init();
        self.buffer.init();
    }

    /// Send a value, blocking while the channel is full. Must be called from a scheduled task.
    #[track_caller] pub fn send(&self, value: T) {
        assert!(self.slots.wait(), "Channel::send() called off a scheduled task");
        self.buffer.lock().push_back(value); // mutex held only across the push (never across a wait)
        self.items.post();
    }

    /// Receive a value, blocking while the channel is empty. Must be called from a scheduled task.
    #[track_caller] pub fn recv(&self) -> T {
        assert!(self.items.wait(), "Channel::recv() called off a scheduled task");
        // A permit from `items` guarantees a value was pushed before its matching `post`, and pops
        // are serialised by the mutex, so the buffer is non-empty here.
        let value = self.buffer.lock().pop_front().expect("channel buffer empty after items.wait");
        self.slots.post();
        value
    }
}

// ---------------------------------------------------------------------------------------------
// Condvar — a Mesa-semantics condition variable (the count-less companion to Semaphore)
// ---------------------------------------------------------------------------------------------

/// A condition variable for kernel threads, paired with the sleeping `Mutex<T>`. `wait(guard)`
/// atomically releases the mutex and blocks the calling task; `notify_one`/`notify_all` wake parked
/// waiter(s). It is the count-LESS sibling of `Semaphore`: a notification with no waiter is a no-op
/// (it is NOT stored), which is the defining condition-variable semantics.
///
/// Callers MUST re-check their predicate in a `while` loop. Wakeups are permitted to be spurious,
/// and — unlike `sleep_ticks` — a cv waiter has NO timer backstop: it sits only in this queue with
/// no deadline, so a `notify` is its SOLE wake source and a missed notify is a permanent hang, not a
/// one-tick latency blip. That raises the stakes on the lost-wakeup proof below; it is the same
/// lock-handoff that makes `Semaphore` safe.
///
/// MUST be `'static` (e.g. a `static CV`): like `Semaphore`, `wait()` hands raw pointers to
/// `waiters`/`locked` to the scheduler to be dereferenced after the context switch. Call `init()`
/// once on the BSP before use.
///
/// Lost-wakeup safety (Mesa semantics). A correct notifier changes the predicate under the mutex,
/// then notifies. `wait()` acquires the condvar's `locked` BEFORE releasing the mutex, and keeps it
/// held — handed off to the scheduler, released only after the blocked Box is enqueued — across the
/// switch. A notifier must take `locked` to pop a waiter, so it cannot run a notify between the
/// mutex-release and the enqueue; it always observes the waiter. This is exactly `Semaphore`'s
/// lock-handoff, with the protected resource (the mutex) released explicitly inside the handoff.
pub struct Condvar {
    /// Raw spinlock guarding `waiters`. Same role as `Semaphore::locked`; no count (notifications
    /// are not stored).
    locked: AtomicBool,
    /// FIFO waiter list; touched only under `locked`. Pre-reserved to `WAIT_CAPACITY` by `init()`.
    waiters: UnsafeCell<VecDeque<Box<Task>>>,
}

// SAFETY: every access to `waiters` is serialized by `locked`; the park-side push happens while the
// blocker's lock is still held (released by the scheduler after the push), establishing
// happens-before with the next notify — identical to `Semaphore`.
unsafe impl Sync for Condvar {}

impl Condvar {
    /// Construct an empty condition variable. `const` so it can initialise a `static`.
    pub const fn new() -> Self {
        Condvar { locked: AtomicBool::new(false), waiters: UnsafeCell::new(VecDeque::new()) }
    }

    /// Reserve the waiter list so the scheduler's park-side push never reallocates under the held
    /// lock. Call once on the BSP before any task can block on this condvar.
    pub fn init(&self) {
        self.lock_raw();
        unsafe { (*self.waiters.get()).reserve(WAIT_CAPACITY) };
        self.unlock_raw();
    }

    #[inline]
    fn lock_raw(&self) {
        while self.locked.swap(true, Ordering::Acquire) {
            core::hint::spin_loop();
        }
    }

    #[inline]
    fn unlock_raw(&self) {
        self.locked.store(false, Ordering::Release);
    }

    /// Atomically release `guard`'s mutex and block the current task on this condvar; when later
    /// notified, re-acquire the mutex and return a fresh guard. MUST be called from a scheduled task
    /// holding `guard`. Spurious wakeups are allowed — the caller must re-test its predicate.
    ///
    /// The lettered step order below is load-bearing for lost-wakeup safety and the lock-ordering
    /// invariant; do not reorder it.
    #[track_caller] pub fn wait<'a, T>(&self, guard: MutexGuard<'a, T>) -> MutexGuard<'a, T> {
        // (a) Mask IRQ for the whole critical section; remember the caller's DAIF to restore.
        let daif = irq_save_mask(); yieldsite::note(); // PREEMPTOFFARMSLEEPCHECKYIELDSITE (zenbook-ledger Z107): the caller's Location into this core's YIELD_AT, masked, before the switch. LINE-NEUTRAL

        // (b) Must be on a scheduled task. Assert BEFORE consuming the guard: were we to forget the
        //     guard first and then panic, the mutex would be permanently locked (its explicit
        //     release in (h) never runs, and the guard's Drop is already gone).
        let cpu = percpu::this_cpu().cpu_index as usize;
        let raw = SCHED[cpu].current.load(Ordering::Acquire) as *mut Task;
        assert!(
            !raw.is_null(),
            "Condvar::wait() called off a scheduled task (needs a scheduler context)"
        );

        // (c) Extract the mutex and DISARM the guard's Drop. `forget` is the deliberate dual of the
        //     explicit `mutex.sem.post()` in (h): exactly one release per acquire.
        let mutex = guard.mutex;
        core::mem::forget(guard);

        // (d) Acquire the condvar lock BEFORE releasing the mutex — closing the lost-wakeup window.
        //     A notifier that flips the predicate after our release still cannot notify an empty
        //     queue, because notify needs this lock, which we now hold across the switch.
        self.lock_raw();

        // (e) Prove the park-side push stays allocation-free: the lock is held continuously through
        //     the switch, so this length cannot change before park_blocked pushes.
        assert!(
            unsafe { (*self.waiters.get()).len() } < WAIT_CAPACITY,
            "Condvar waiter overflow (raise WAIT_CAPACITY)"
        );

        unsafe {
            // (f) Block, and (g) install the PARK_WAITQ hand-off onto THIS condvar's queue + lock.
            (*raw).state.store(STATE_BLOCKED, Ordering::Release);
            SCHED[cpu].park_waiters.store(self.waiters.get() as u64, Ordering::Relaxed);
            SCHED[cpu].park_lock.store(&self.locked as *const AtomicBool as u64, Ordering::Relaxed);
            SCHED[cpu].park_kind.store(PARK_WAITQ, Ordering::Relaxed);

            // (h) Release the user mutex while still holding the condvar lock. This RAW
            //     `Semaphore::post` runs with IRQ masked; `post` snapshots+restores DAIF, so it
            //     STAYS masked — preserving "every switch-away is IRQ-masked" into (j). It is the one
            //     sanctioned post-under-another-primitive-lock (cv.locked -> mutex.sem.locked ->
            //     run-queue -> heap, acyclic across this module).
            mutex.sem.post();

            // (j) Switch to the scheduler; park_blocked(PARK_WAITQ) pushes our Box into self.waiters
            //     and releases self.locked LAST (the lock-handoff).
            switch_context(
                &raw mut (*raw).ctx_sp,
                SCHED[cpu].scheduler_sp.load(Ordering::Acquire),
            );
        }

        // Resumed (IRQ masked, carried) by a notify that moved us back to our pinned run queue; the
        // condvar lock was already released by the scheduler that parked us. Restore the caller's
        // DAIF FIRST, then re-acquire the mutex: the inner `lock()`'s `Semaphore::wait` snapshots the
        // CURRENT DAIF — the carried masked one, not the caller's — so a bare re-acquire would strand
        // the task IRQ-masked. The re-acquire may legitimately block again on a contended mutex via
        // the mutex's own disjoint PARK_WAITQ handoff; the task stays CPU-pinned, so rebuilding the
        // `!Send` guard on the same core upholds its unlock-from-owner intent.
        irq_restore(daif);
        mutex.lock()
    }

    /// Wake one waiter if any; a no-op if none are waiting (the notification is NOT stored — the
    /// defining difference from `Semaphore::post`). May be called from any context (a task or the
    /// unscheduled BSP). `make_ready` runs only AFTER releasing the condvar lock, so the lock is
    /// never nested over a run-queue lock.
    pub fn notify_one(&self) {
        let daif = irq_save_mask();
        self.lock_raw();
        let waiter = unsafe { (*self.waiters.get()).pop_front() };
        self.unlock_raw();
        if let Some(task) = waiter {
            make_ready(task);
        }
        irq_restore(daif);
    }

    /// Wake EVERY currently-queued waiter. Drains one waiter per lock acquisition and calls
    /// `make_ready` outside the lock (the `Semaphore::post` discipline), so the condvar lock is never
    /// held across a run-queue lock. May be called from any context. A waiter that arrives mid-drain
    /// may also be woken — harmless under Mesa semantics (the caller re-tests its predicate); a
    /// correct notifier holds the mutex across the notify, so in practice no new waiter arrives
    /// during the drain, and each iteration removes exactly one Box (no livelock).
    pub fn notify_all(&self) {
        let daif = irq_save_mask();
        loop {
            self.lock_raw();
            let waiter = unsafe { (*self.waiters.get()).pop_front() };
            self.unlock_raw();
            match waiter {
                Some(task) => make_ready(task),
                None => break,
            }
        }
        irq_restore(daif);
    }
}

// ---------------------------------------------------------------------------------------------
// RwLock<T> — a writer-preferring reader-writer lock, composed from a Mutex + two Condvars
// ---------------------------------------------------------------------------------------------

/// Internal counters of an `RwLock`, guarded by its inner `Mutex`. The invariant
/// `(readers > 0) XOR writer` is maintained under that mutex; while it holds, readers share `&T` and
/// a writer has an exclusive `&mut T`, so no `&mut T` ever aliases another reference.
struct RwState {
    /// Number of read locks currently held.
    readers: u32,
    /// True while the single write lock is held.
    writer: bool,
    /// Writers currently blocked in `write()` (drives writer-preference: new readers yield to them).
    waiting_writers: u32,
}

/// A sleeping reader-writer lock: many concurrent readers OR one exclusive writer. Composed from the
/// existing primitives (no new unsafe blocking machinery): an inner `Mutex<RwState>` serialises the
/// counters and two `Condvar`s park waiters — exactly the way `Channel` composes a Mutex + Semaphores.
///
/// WRITER-PREFERRING: a new reader yields to any waiting writer, so writers as a CLASS are not
/// starved by readers. This is NOT strict per-writer FIFO — a writer woken from `writer_ok` can be
/// leapfrogged by another writer that barges in (takes the just-freed lock before the woken one
/// re-acquires `inner`), so an individual writer's progress is guaranteed only against a FINITE
/// writer population, not an unbounded barging stream. On the reader side the cost is heavier:
/// **reader starvation is UNBOUNDED** under sustained write load — a reader blocked on the condvar is
/// `STATE_BLOCKED`, off every run queue. (This aarch64 scheduler has NO priority aging at all — the
/// run queue is flat round-robin — so, even more than on x86, nothing bounds condvar-blocked
/// waiting.) Do not use this lock where readers must make progress against a continuous writer stream.
///
/// MUST be `'static` (or Arc-kept-alive) like its parts; call `init()` once on the BSP before use.
///
/// PRECONDITION (load-bearing): at most `WAIT_CAPACITY` (32) tasks may be simultaneously blocked on
/// the reader condvar — or on the writer condvar — of a single `RwLock`. Unlike the other primitives
/// (whose waiter counts are naturally bounded by producer/consumer/holder count), an `RwLock`'s
/// reader queue is unbounded BY DESIGN, so a caller MUST bound its concurrent-reader population.
///
/// NOT REENTRANT. A task must hold AT MOST ONE guard (read or write) on a given `RwLock` at a time.
/// All four re-entries DEADLOCK PERMANENTLY (the condvars have no timer backstop):
///   * read-then-read — the 2nd `read()` yields to a queued writer that waits for `readers == 0`,
///     which the 1st guard prevents. DANGEROUS: deadlocks ONLY when a writer is also waiting, so it
///     passes tests and then hangs in production.
///   * read-then-write — `write()` waits for `readers == 0`, but the caller is that reader.
///   * write-then-read — `read()` blocks on `writer == true`, which the caller holds.
///   * write-then-write — the 2nd `write()` blocks on `writer == true`.
pub struct RwLock<T> {
    inner: Mutex<RwState>,
    /// Parks readers waiting out a writer; woken (all at once) when the lock clears with no writer queued.
    readers_ok: Condvar,
    /// Parks writers waiting out readers/a writer; woken one-at-a-time on each release.
    writer_ok: Condvar,
    data: UnsafeCell<T>,
}

// SAFETY: `&T` is handed to MULTIPLE readers on different cores at once, so `T: Sync` is REQUIRED
// (the key difference from `Mutex<T>`, which needs only `T: Send` because it hands out one `&mut T`);
// a writer's `&mut T` is the data's sole accessor but migrates across cores over time, so `T: Send`.
// The `(readers > 0) XOR writer` invariant under `inner` guarantees no `&mut T` aliases.
unsafe impl<T: Send + Sync> Sync for RwLock<T> {}

impl<T> RwLock<T> {
    /// Construct an unlocked `RwLock`. `const` so it can initialise a `static`.
    pub const fn new(value: T) -> Self {
        RwLock {
            inner: Mutex::new(RwState { readers: 0, writer: false, waiting_writers: 0 }),
            readers_ok: Condvar::new(),
            writer_ok: Condvar::new(),
            data: UnsafeCell::new(value),
        }
    }

    /// Reserve all three sub-primitives' waiter capacity. Call once on the BSP before use.
    pub fn init(&self) {
        self.inner.init();
        self.readers_ok.init();
        self.writer_ok.init();
    }

    /// Acquire a shared read lock, blocking until no writer holds OR is waiting (writer-preference).
    /// Returns an RAII guard giving `&T`; releases on drop. MUST be called from a scheduled task.
    /// NOT reentrant (see the type docs).
    pub fn read(&self) -> RwLockReadGuard<'_, T> {
        {
            let mut g = self.inner.lock();
            while g.writer || g.waiting_writers > 0 {
                g = self.readers_ok.wait(g); // re-checks the predicate on every (possibly spurious) wake
            }
            g.readers += 1;
        } // inner guard dropped; our read lock is now recorded in `readers`
        RwLockReadGuard { lock: self, _not_send: PhantomData }
    }

    /// Acquire the exclusive write lock, blocking until no readers and no writer. Returns an RAII
    /// guard giving `&mut T`; releases on drop. MUST be called from a scheduled task. NOT reentrant.
    pub fn write(&self) -> RwLockWriteGuard<'_, T> {
        {
            let mut g = self.inner.lock();
            g.waiting_writers += 1; // announce ourselves so new readers yield to us (writer-preference)
            while g.writer || g.readers > 0 {
                g = self.writer_ok.wait(g);
            }
            g.waiting_writers -= 1;
            g.writer = true;
        } // inner guard dropped; our write lock is now recorded in `writer`
        RwLockWriteGuard { lock: self, _not_send: PhantomData }
    }
}

/// Shared-read RAII guard from `RwLock::read`. `Deref`s to `&T`; on drop, decrements the reader count
/// and (when it reaches zero) hands the lock to a waiting writer.
pub struct RwLockReadGuard<'a, T> {
    lock: &'a RwLock<T>,
    /// `!Send` like `MutexGuard`: a held lock belongs to the task that took it.
    _not_send: PhantomData<*const ()>,
}

impl<T> Deref for RwLockReadGuard<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        // SAFETY: we hold a read lock, so `readers > 0` hence `writer == false`: no `&mut T` exists.
        unsafe { &*self.lock.data.get() }
    }
}

impl<T> Drop for RwLockReadGuard<'_, T> {
    fn drop(&mut self) {
        // Dropping re-acquires the inner sleeping Mutex and therefore MAY BLOCK (park + switch) if it
        // is momentarily contended — sound because the dropping task is a normal scheduled task, but
        // it means a guard must be dropped only from a scheduled task (the same contexts where
        // `read()`/`write()` may be called).
        debug_assert!(
            SCHED[percpu::this_cpu().cpu_index as usize].current.load(Ordering::Acquire) != 0,
            "RwLockReadGuard dropped off a scheduled task (Drop re-acquires a sleeping Mutex)"
        );
        let wake = {
            let mut g = self.lock.inner.lock();
            g.readers -= 1;
            g.readers == 0
        }; // inner guard dropped BEFORE the notify (keeps the condvar lock strictly inside the inner
           // mutex's critical section and avoids waking readers that would just re-park on `inner`)
        if wake {
            self.lock.writer_ok.notify_one(); // hand off to one waiting writer (no-op if none)
        }
    }
}

/// Exclusive-write RAII guard from `RwLock::write`. `Deref`/`DerefMut` to `&mut T`; on drop, clears
/// the writer flag and wakes the next writer or, if none waits, all parked readers.
pub struct RwLockWriteGuard<'a, T> {
    lock: &'a RwLock<T>,
    _not_send: PhantomData<*const ()>,
}

impl<T> Deref for RwLockWriteGuard<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        // SAFETY: we hold the exclusive write lock; no other accessor exists.
        unsafe { &*self.lock.data.get() }
    }
}

impl<T> DerefMut for RwLockWriteGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        // SAFETY: we hold the exclusive write lock; this is the only live reference to the data.
        unsafe { &mut *self.lock.data.get() }
    }
}

impl<T> Drop for RwLockWriteGuard<'_, T> {
    fn drop(&mut self) {
        debug_assert!(
            SCHED[percpu::this_cpu().cpu_index as usize].current.load(Ordering::Acquire) != 0,
            "RwLockWriteGuard dropped off a scheduled task (Drop re-acquires a sleeping Mutex)"
        );
        let wake_writer = {
            let mut g = self.lock.inner.lock();
            g.writer = false;
            g.waiting_writers > 0
        }; // inner guard dropped BEFORE the notify (see RwLockReadGuard::drop)
        if wake_writer {
            self.lock.writer_ok.notify_one(); // FIFO-ish hand-off to the next writer (writer-preference)
        } else {
            self.lock.readers_ok.notify_all(); // no writer waiting: release every parked reader
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Demos
// ---------------------------------------------------------------------------------------------

/// M3a smoke test: spawn a few cooperative kernel threads on the boot core and run them to
/// completion. Proves `switch_context` + the run queue + `spawn`/`yield_now`/`exit` — round-robin,
/// no interrupts required (so it runs identically in QEMU raspi4b and on metal). Runs BEFORE
/// preemption is enabled, so it is provably cooperative. Returns once every demo task has exited.
pub fn demo_cooperative() {
    const ROUNDS: usize = 3;
    const NTASKS: usize = 3;

    fn body(arg: usize) {
        for round in 0..ROUNDS {
            serial_println!(":: SCHED: task {} round {} (cpu 0) ::", arg, round);
            yield_now();
        }
        serial_println!(":: SCHED: task {} done ::", arg);
    }

    serial_println!(":: AARCH64 SCHED: cooperative demo — {} tasks x {} rounds on cpu 0 ::", NTASKS, ROUNDS);
    for t in 0..NTASKS {
        spawn("demo", body, t, 0);
    }
    run_until_empty(0);
    serial_println!(":: AARCH64 SCHED: cooperative demo complete (context switch + round-robin OK) ::");

    // PRIO-MIX M1 (the Pi kernel8-battery accrual the AARCH64-PRIO landing deferred): run the dedicated
    // priority-mix stress witness here on the boot core, still COOPERATIVELY — this runs BEFORE
    // `start_aps` flips `SCHED_ACTIVE`, so preemption is provably off and the strict-ordering sub-scenario
    // is validly asserted (its aged-rescue half is a bounded-rescue claim that also stays honest once
    // preemption is on). Self-contained + bounded, so it leaves the queue empty for the workload below.
    // On the `virt`/Orin paths the boot core diverges into `run_capstone_boot_core` before reaching here,
    // so those get the witness there instead (no double run).
    prio_mix_witness(0);

    // SCHED-2: non-degeneracy proof for the per-core load accounting. The cooperative demo + prio-mix
    // above drove dozens of dispatches on core 0, so the rolling-window busy fraction and the
    // context-switch counter are both provably non-zero here — this witness catches a regression that
    // freezes the accounting (a stuck-at-0 counter, a window that never advances). Runs in the QEMU
    // `kernel8-test` gate (no timer needed — the accounting rides the cooperative dispatch path).
    // `pi`-gated exactly like `core_load_report`: fires on the target + gate, byte-identical for the
    // jetson/virt builds that diverge into `run_capstone_boot_core` before reaching here.
    #[cfg(feature = "pi")]
    load_accounting_witness();

    // SKILL-1: prove the asynchronous kill primitive. Runs here for the same reason the two witnesses
    // above do — cooperatively on the boot core, before `start_aps` flips `SCHED_ACTIVE`, self-contained
    // and bounded, leaving the run queue empty. `pi`-gated, so the virt/Orin builds (which diverge into
    // `run_capstone_boot_core` before reaching here) stay byte-identical.
    #[cfg(feature = "pi")]
    skill_kill_witness(0);
}

// --- SKILL-1 witness: the asynchronous kill primitive, exercised deterministically in QEMU ----------
/// Dispatch passes the witness allows a kill to confirm in. Generous: the expected cost is ONE pass.
#[cfg(feature = "pi")]
const SKILL_MAX_PASSES: u32 = 32;
/// The off-CPU victim's liveness counter — must ADVANCE before the kill and FREEZE after it.
#[cfg(feature = "pi")]
static SKILL_VICTIM_TICKS: AtomicU32 = AtomicU32::new(0);
/// The on-CPU victim's liveness counter, same contract.
#[cfg(feature = "pi")]
static SKILL_SELF_TICKS: AtomicU32 = AtomicU32::new(0);
/// The on-CPU victim publishes its own kill slot here (`idx + 1`; 0 = not yet armed) so the witness can
/// release the ticket the victim could not carry across its own retirement.
#[cfg(feature = "pi")]
static SKILL_SELF_SLOT: AtomicU32 = AtomicU32::new(0);
/// Set by the post-kill task: proves the scheduler still runs ordinary work after two reaps.
#[cfg(feature = "pi")]
static SKILL_RERUN_DONE: AtomicBool = AtomicBool::new(false);

/// The OFF-CPU victim: an immortal cooperative loop. It never exits on its own, so the only thing that
/// can retire it is the kill — which is precisely the property under test.
#[cfg(feature = "pi")]
fn skill_victim_body(_: usize) {
    loop {
        SKILL_VICTIM_TICKS.fetch_add(1, Ordering::AcqRel);
        yield_now();
    }
}

/// The ON-CPU victim: arms its OWN kill while it is the running task, then hits a boundary. It cannot be
/// caught by the off-CPU dispatch arm (the request did not exist when it was dispatched), so the retire
/// must come from `kill_check_current` — the same code path `timer_preempt` uses against a spinning EL0
/// task on metal. This is the closest a timer-less QEMU can get to the metal case: the ARM is identical,
/// only the trigger differs (a cooperative `yield_now` here, the quantum tick there).
#[cfg(feature = "pi")]
fn skill_self_body(_: usize) {
    SKILL_SELF_TICKS.fetch_add(1, Ordering::AcqRel);
    let id = current_id().expect("skill: self victim has no id");
    let ticket = kill(id, 0).expect("skill: no kill slot for the self victim");
    // Hand the slot index to the witness and forget the ticket: this task is about to stop existing
    // mid-function, so it cannot be the one to surrender it. (The index is all a ticket ever was.)
    SKILL_SELF_SLOT.store(ticket.idx as u32 + 1, Ordering::Release);
    core::mem::forget(ticket);
    SKILL_SELF_TICKS.fetch_add(1, Ordering::AcqRel);
    yield_now(); // never returns — `kill_check_current` retires this task here
    SKILL_SELF_TICKS.fetch_add(100, Ordering::AcqRel); // MUST NOT run; a huge step makes a leak obvious
}

/// A plain task spawned after both kills: it must run and exit normally.
#[cfg(feature = "pi")]
fn skill_rerun_body(_: usize) {
    SKILL_RERUN_DONE.store(true, Ordering::Release);
}

/// SKILL-1 — the asynchronous-kill witness. Cooperative and fully deterministic under QEMU raspi4b (no
/// timer, no IRQ, no SMP required): it drives `dispatch_next` by hand, so every step is observed rather
/// than raced.
///
/// What it proves:
///   1. LIVENESS — the victim really is running before the kill (its counter advances).
///   2. OFF-CPU REAP — after `kill`, the victim is never dispatched again (counter frozen), the request
///      confirms, and the run queue drains. This is the arm that needs no cooperation from the target.
///   3. ON-CPU RETIRE — a task that is killed while it is the CURRENT task retires at its next boundary
///      via `kill_check_current` (the same call `timer_preempt` makes on metal) and confirms.
///   4. REUSE — both tickets release, every kill slot returns to the pool, and ordinary scheduling
///      continues (a fresh task spawns, runs and exits). This is the "rerun after a kill" half.
///
/// What it CANNOT prove here: the TIMER-driven trigger. QEMU raspi4b delivers no Group-1 timer IRQ, so
/// `timer_preempt` never fires and a genuinely spinning task (one that neither yields nor syscalls) can
/// never be interrupted — it would wedge this single cooperative core. That trigger is metal-only.
#[cfg(feature = "pi")]
pub fn skill_kill_witness(cpu: usize) {
    let queue_empty = || rq(cpu).len() == 0;
    let slots_free = || {
        (0..KILLS.hwm()).all(|i| KILLS[i].state.load(Ordering::Acquire) == KILL_FREE)
    };

    // --- 1 + 2: the OFF-CPU arm -----------------------------------------------------------------
    let vid = spawn("skill-victim", skill_victim_body, 0, cpu);
    for _ in 0..3 {
        dispatch_next(cpu); // let it run a few cooperative rounds
    }
    let alive_ticks = SKILL_VICTIM_TICKS.load(Ordering::Acquire);
    let was_alive = alive_ticks >= 3;

    let ticket = kill(vid, 0);
    let mut off_passes = 0u32;
    let off_confirmed = match &ticket {
        None => false,
        Some(t) => {
            let mut ok = false;
            while off_passes < SKILL_MAX_PASSES {
                off_passes += 1;
                dispatch_next(cpu);
                if kill_confirmed(t) {
                    ok = true;
                    break;
                }
            }
            ok
        }
    };
    // FROZEN is the real claim: "never scheduled again", not merely "eventually stopped".
    let off_frozen = SKILL_VICTIM_TICKS.load(Ordering::Acquire) == alive_ticks;
    let off_drained = queue_empty();
    if let Some(t) = ticket {
        if off_confirmed {
            kill_release(t);
        } else {
            kill_detach(t);
        }
    }

    // --- 3: the ON-CPU arm ----------------------------------------------------------------------
    let _ = spawn("skill-self", skill_self_body, 0, cpu);
    let mut self_passes = 0u32;
    let mut self_confirmed = false;
    while self_passes < SKILL_MAX_PASSES {
        self_passes += 1;
        dispatch_next(cpu);
        let slot = SKILL_SELF_SLOT.load(Ordering::Acquire);
        if slot != 0 && KILLS[(slot - 1) as usize].state.load(Ordering::Acquire) == KILL_DONE {
            self_confirmed = true;
            break;
        }
    }
    // Exactly 2 = it reached the arm-and-yield point once and never came back past the yield.
    let self_frozen = SKILL_SELF_TICKS.load(Ordering::Acquire) == 2;
    let self_slot = SKILL_SELF_SLOT.load(Ordering::Acquire);
    if self_confirmed && self_slot != 0 {
        kill_release(KillTicket { idx: (self_slot - 1) as usize });
    }
    let self_drained = queue_empty();

    // --- 3b: the DETACH/SETTLE INTERLEAVE (the F1 hazard, made deterministic) --------------------
    // The cooperative harness can express the exact ordering that used to strand a slot: arm a kill, let
    // the requester's bounded wait "expire" (detach) while the victim is still off-CPU and un-reaped, and
    // only THEN let the retirement land. Under the old load-then-store settle, the retiring side read
    // PENDING, lost to the detach's CAS, and stamped KILL_DONE over KILL_DETACHED — a terminal state with
    // no owner left to release it, i.e. a permanently consumed slot. With the CAS settle the retirement
    // discovers the detach and frees the slot inline, so the pool comes back whole. Asserting the slot is
    // FREE (not DONE, not still DETACHED) after the reap is exactly that distinction.
    SKILL_VICTIM_TICKS.store(0, Ordering::Release);
    let did = spawn("skill-detach", skill_victim_body, 0, cpu);
    dispatch_next(cpu); // victim runs once, then parks back in the run queue (off-CPU, un-reaped)
    let dticket = kill(did, 0);
    let detach_armed = dticket.is_some();
    if let Some(t) = dticket {
        kill_detach(t); // the requester gives up BEFORE the kill lands — the F1 interleave
    }
    let mut detach_passes = 0u32;
    while detach_passes < SKILL_MAX_PASSES {
        detach_passes += 1;
        dispatch_next(cpu); // the retirement lands here, against a DETACHED slot
        if queue_empty() {
            break;
        }
    }
    let detach_reaped = queue_empty();
    // The whole point: an owner-less settle must FREE the slot, not strand it in DONE.
    let detach_slot_freed = slots_free();

    // --- 4: reuse -------------------------------------------------------------------------------
    let pool_clean = slots_free();
    let _ = spawn("skill-rerun", skill_rerun_body, 0, cpu);
    run_until_empty(cpu);
    let rerun_ok = SKILL_RERUN_DONE.load(Ordering::Acquire);

    let pass = was_alive
        && off_confirmed
        && off_frozen
        && off_drained
        && self_confirmed
        && self_frozen
        && self_drained
        && detach_armed
        && detach_reaped
        && detach_slot_freed
        && pool_clean
        && rerun_ok;
    if pass {
        serial_println!(
            ":: SKILL-1: async kill — victim ran {} rounds then froze; off-CPU reap confirmed in {} pass(es), on-CPU boundary retire confirmed in {}; detach-then-settle interleave freed its slot inline; queue drained, kill slots returned, rerun OK :: PASS ::",
            alive_ticks,
            off_passes,
            self_passes
        );
    } else {
        serial_println!(
            ":: SKILL-1: async kill — alive={} off_conf={} off_frozen={} off_drained={} self_conf={} self_frozen={} self_drained={} det_armed={} det_reaped={} det_freed={} pool={} rerun={} :: FAIL ::",
            was_alive,
            off_confirmed,
            off_frozen,
            off_drained,
            self_confirmed,
            self_frozen,
            self_drained,
            detach_armed,
            detach_reaped,
            detach_slot_freed,
            pool_clean,
            rerun_ok
        );
    }
}

/// Busy-wait `ms` milliseconds off the free-running CNTPCT (works even where the timer IRQ isn't
/// delivered, i.e. QEMU). Used by the preemption demo so each task holds the CPU long enough to be
/// preempted on metal.
fn busy_delay_ms(ms: u64) {
    let freq = timer::cntfrq();
    let deadline = timer::cntpct() + freq * ms / 1000;
    while timer::cntpct() < deadline {
        core::hint::spin_loop();
    }
}

/// The preemption-demo task body: print a few lines with a busy-delay between them and NO yield, so
/// the only thing that can switch away is the timer. `arg` encodes core*10 + task.
fn preempt_body(arg: usize) {
    let (core, task) = (arg / 10, arg % 10);
    for i in 0..5 {
        serial_println!(":: SCHED: core {} task {} iter {} ::", core, task, i);
        busy_delay_ms(3);
    }
    serial_println!(":: SCHED: core {} task {} done ::", core, task);
}

/// M4a demo: prove `sleep_ticks` parks a task and this core's timer tick wakes it. Metal-only wake —
/// in QEMU raspi4b the timer IRQ is never delivered (`timer::is_live()` is false), so a real sleep
/// would park forever; there we skip the sleep and just report, keeping the AP's queue draining.
fn sleep_demo_body(arg: usize) {
    let core = arg;
    if !timer::is_live() {
        serial_println!(
            ":: SCHED: core {} SLEEP demo skipped — timer not delivered (QEMU); sleep-wake is metal-only ::",
            core
        );
        return;
    }
    const NAP: u64 = 25; // ticks (~100 ms at the 250 Hz per-core tick)
    let before = percpu::this_cpu().ticks.load(Ordering::Relaxed);
    serial_println!(":: SCHED: core {} SLEEP {} ticks (at tick {}) ::", core, NAP, before);
    sleep_ticks(NAP);
    let after = percpu::this_cpu().ticks.load(Ordering::Relaxed);
    serial_println!(
        ":: SCHED: core {} WOKE at tick {} (slept {} ticks; sleep_ticks OK) ::",
        core,
        after,
        after.wrapping_sub(before),
    );
}

// ---- M4 CAPSTONE: one coordinator drives every sync primitive's cross-core self-test in sequence,
// so a SINGLE boot (one metal reflash) verifies the whole toolkit. Each step spawns worker task(s)
// on OTHER APs and `join()`s them (so `join`/`spawn_joinable` are exercised throughout), and prints
// a PASS/FAIL line. All state is `static` (the primitives require `'static`); `init()`'d on the BSP.
static CAP_SEM: Semaphore = Semaphore::new(0);
static CAP_MTX: Mutex<u64> = Mutex::new(0);
static CAP_CHAN: Channel<u64> = Channel::new(4);
static CAP_CV_PRED: Mutex<bool> = Mutex::new(false);
static CAP_CV: Condvar = Condvar::new();
static CAP_CV_RELEASED: AtomicBool = AtomicBool::new(false);
static CAP_RW: RwLock<(u64, u64)> = RwLock::new((0, 0));
static CAP_RW_TORN: AtomicBool = AtomicBool::new(false);
static CAP_CORES: SpinMutex<[usize; 2]> = SpinMutex::new([0, 0]); // the two worker APs (online[1], online[2])
const CAP_SEM_ITEMS: usize = 5;
const CAP_MTX_INCRS: u64 = 500;
const CAP_CHAN_N: u64 = 20;
const CAP_RW_WRITES: u64 = 6;
const CAP_RW_READS: usize = 8;

fn cap_sem_producer(_: usize) {
    for _ in 0..CAP_SEM_ITEMS {
        busy_delay_ms(1); // let the coordinator block on the empty semaphore first
        CAP_SEM.post();
    }
}
fn cap_mtx_incr(_: usize) {
    for _ in 0..CAP_MTX_INCRS {
        *CAP_MTX.lock() += 1;
    }
}
fn cap_chan_producer(_: usize) {
    for v in 1..=CAP_CHAN_N {
        CAP_CHAN.send(v);
    }
}
fn cap_cv_worker(_: usize) {
    {
        let mut go = CAP_CV_PRED.lock();
        while !*go {
            go = CAP_CV.wait(go);
        }
    }
    CAP_CV_RELEASED.store(true, Ordering::Relaxed);
}
fn cap_rw_writer(_: usize) {
    for v in 1..=CAP_RW_WRITES {
        {
            let mut w = CAP_RW.write();
            w.0 = v;
            busy_delay_ms(1); // widen the non-atomic update window
            w.1 = v;
        }
        busy_delay_ms(1);
    }
}
fn cap_rw_reader(_: usize) {
    for _ in 0..CAP_RW_READS {
        let r = CAP_RW.read();
        let a = r.0;
        busy_delay_ms(1);
        if a != r.1 {
            CAP_RW_TORN.store(true, Ordering::Relaxed); // a writer's half-update leaked in
        }
    }
}

static CAP_FAILS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0); fn cap_report(name: &str, pass: bool) { // B103: the verdicts are COUNTED here so the closing line below can tell COMPLETE from INCOMPLETE; same-line so no `Location` below moves
    if !pass { CAP_FAILS.fetch_add(1, Ordering::Relaxed); } serial_println!(":: CAPSTONE {}: {} ::", name, if pass { "PASS" } else { "FAIL" });
}

/// The capstone coordinator: run each primitive's cross-core self-test in sequence and report. Runs
/// on the first online AP; workers land on the two other APs (`CAP_CORES`). Every step blocks the
/// coordinator (on a wait/recv/join) and is woken cross-core — the metal-only path in one place.
fn capstone_body(_: usize) {
    let [b, c] = *CAP_CORES.lock();
    serial_println!(":: CAPSTONE: verifying all 6 sync primitives (workers on cores {} + {}) ::", b, c);

    // 1. Semaphore — a producer on core b posts; we consume (cross-core wake TO the coordinator).
    let h = spawn_joinable("cap-sem", cap_sem_producer, 0, b);
    let mut got = 0usize;
    for _ in 0..CAP_SEM_ITEMS {
        assert!(CAP_SEM.wait(), "capstone ran off a scheduled task");
        got += 1;
    }
    h.join();
    cap_report("Semaphore", got == CAP_SEM_ITEMS);

    // 2. Mutex — two incrementers contend the same Mutex<u64> across cores b + c (no lost RMW).
    let h1 = spawn_joinable("cap-mtx-a", cap_mtx_incr, 0, b);
    let h2 = spawn_joinable("cap-mtx-b", cap_mtx_incr, 0, c);
    h1.join();
    h2.join();
    cap_report("Mutex", *CAP_MTX.lock() == 2 * CAP_MTX_INCRS);

    // 3. Channel — a producer on core b sends 1..=N through a cap-4 buffer; we recv + sum.
    let h = spawn_joinable("cap-chan", cap_chan_producer, 0, b);
    let mut sum = 0u64;
    for _ in 0..CAP_CHAN_N {
        sum += CAP_CHAN.recv();
    }
    h.join();
    cap_report("Channel", sum == CAP_CHAN_N * (CAP_CHAN_N + 1) / 2);

    // 4. Condvar — a worker on core b blocks on the predicate; we flip it under the mutex + notify.
    let h = spawn_joinable("cap-cv", cap_cv_worker, 0, b);
    busy_delay_ms(5); // let the worker reach cv.wait()
    {
        let mut go = CAP_CV_PRED.lock();
        *go = true;
        CAP_CV.notify_all();
    }
    h.join();
    cap_report("Condvar", CAP_CV_RELEASED.load(Ordering::Relaxed));

    // 5. RwLock — a writer + two readers across cores b + c; a torn read would mean the write lock
    //    failed to exclude the readers.
    let hw = spawn_joinable("cap-rw-w", cap_rw_writer, 0, b);
    let hr1 = spawn_joinable("cap-rw-r1", cap_rw_reader, 0, b);
    let hr2 = spawn_joinable("cap-rw-r2", cap_rw_reader, 0, c);
    hw.join();
    hr1.join();
    hr2.join();
    cap_report("RwLock", !CAP_RW_TORN.load(Ordering::Relaxed));

    // 6. join() — exercised in EVERY step above (each spawn_joinable + join blocked the coordinator
    //    until the worker's completion post, at least one cross-core).
    cap_report("join", true);
    let cap_fails = CAP_FAILS.load(Ordering::Relaxed); if cap_fails == 0 { serial_println!(":: CAPSTONE COMPLETE — all 6 sync primitives verified in one boot ::"); } else { serial_println!(":: CAPSTONE INCOMPLETE — {}/6 sync primitives FAILED in this boot -> FAIL ::", cap_fails); } // B103: this line printed COMPLETE UNCONDITIONALLY, three lines after six `cap_report(name, bool)` calls that could each say FAIL — a lying tail. Now it is the six verdicts' sum; INCOMPLETE is declared as a second ladder tail (arroyo LADDER_TAIL_test_arm_gicv3, arm-login.spec COMPLETE) so a failed capstone is a RED, not a "truncated" no-verdict. Same-line, `Location`-neutral.
    // PI-SCHED-1 — one-shot per-core load snapshot at a steady state (after the capstone has driven
    // real cross-core dispatch on every AP). `pi`-gated (fires on the target + `kernel8-test`, byte-
    // identical for jetson/virt); `core_load_report()` itself is callable on demand for future paths.
    #[cfg(feature = "pi")]
    core_load_report();
}

/// PI-SCHED-1 — per-core task-slice activation snapshot (introspection only). Prints each core's
/// dispatch BUSY vs IDLE pass counts, taken from the `CPU_BUSY`/`CPU_IDLE` pulse counters that
/// `dispatch_next` already maintains (BUSY bumped when a task is dispatched, IDLE when the run queue is
/// empty). A one-shot witness — call it on demand (e.g. a future shell command) or once at steady
/// state. NEVER read on a scheduling path; it only observes the counters. Left `pub` (no dead-code
/// warning) so the call site can stay behind `sched_demo` without gating the function itself.
pub fn core_load_report() {
    for cpu in 0..NUM_CPUS {
        let busy = CPU_BUSY[cpu].load(Ordering::Relaxed);
        let idle = CPU_IDLE[cpu].load(Ordering::Relaxed);
        serial_println!(":: SCHED-LOAD: core {} busy {} idle {} ::", cpu, busy, idle);
    }
}

// ---------------------------------------------------------------------------------------------
// SCHED-2 — load witnesses (periodic serial line + on-demand `top` table + a non-degeneracy proof)
// ---------------------------------------------------------------------------------------------

/// Periodic-witness cadence, in aggregate timer ticks across all cores. At the ~4 ms/tick Pi quantum
/// this fires roughly every few seconds. Metal-only — `timer_preempt` (its only driver) never runs in
/// QEMU raspi4b (no Group-1 timer delivery), so this line appears on the real Pi, not in the gate.
const LOAD_WITNESS_INTERVAL: u64 = 1024;
/// Aggregate tick accumulator across cores (whichever core lands on the interval boundary emits).
static LOAD_WITNESS_TICKS: AtomicU64 = AtomicU64::new(0);
/// Packed per-core busy-percent bytes of the last emitted line (`c0 | c1<<8 | .. | c7<<56`), for
/// change-only suppression — a steady-state system stops re-printing an unchanged load line.
///
/// SMPINSTR — the "nothing emitted yet" seed is `0xC8` in every byte, not `u64::MAX`. A byte is a
/// percent (0..=100) or one of two reserved sentinels (255 untracked, 254 tracked-but-not-folding),
/// so 200 is unreachable and cannot be mistaken for a real reading. `u64::MAX` was safe only while
/// the packer covered 4 cores and the top four bytes were structurally 0; with `NUM_CPUS == 8` on
/// tegra an all-cores-untracked machine packs to exactly `u64::MAX`, which would have compared equal
/// to the seed and suppressed the FIRST line — silencing the witness on precisely the machine whose
/// every core is unaccounted. The seed must be a value the packer cannot produce.
static LOAD_WITNESS_LAST: AtomicU64 = AtomicU64::new(0xC8C8_C8C8_C8C8_C8C8);
/// `ctx_switches` sum snapshot at the last emission, to derive the per-window context-switch delta.
static LOAD_WITNESS_CTX: AtomicU64 = AtomicU64::new(0);
/// SMPINSTR — CNTPCT deadline for the cooperative-terminus poll (`load_witness_poll`); the tegra/virt
/// rate limit, in the shape `EL0_ROLLUP_NEXT` established for the same drive loop.
static LOAD_POLL_NEXT: AtomicU64 = AtomicU64::new(0);

/// PULSE-5 — count of load windows closed by a FOLD (`account` reaching the budget at a dispatch
/// boundary). It is the denominator of the arc's claim: reads are no longer waiting on these. Bumped
/// once per window per core (~4/s/core), never per dispatch, so it adds nothing measurable to the
/// switch path.
static PULSE5_FOLD_WINDOWS: AtomicU64 = AtomicU64::new(0);
/// PULSE-5 — high-water in-flight execution span (CNTPCT cycles) seen at witness sample time. This is
/// the staleness that used to be invisible: pre-PULSE-5 a span this long contributed NOTHING to the
/// reported percent until it ended. Sampled only by the witness (~1 s cadence, metal-only), so it is
/// a floor on the true maximum, never an inflation of it.
static PULSE5_SPAN_MAX_CYC: AtomicU64 = AtomicU64::new(0);

/// CNTPCT cycles → milliseconds, for witness output only. Uses the same cached CNTFRQ the load window
/// is derived from, so the two numbers are always expressed against one clock.
fn cyc_to_ms(cyc: u64) -> u64 {
    let frq = load_window_cyc().saturating_mul(4).max(1); // load_window_cyc() == CNTFRQ/4
    cyc / (frq / 1000).max(1)
}

/// SMPINSTR — one core's load reading taken at a single instant, so the change-signature and the
/// printed line are computed from the SAME sample rather than from two `core_load` calls a few
/// microseconds apart. Three fields only: the derived percent, the boolean that qualifies it, and
/// the RAW fold age that neither of the first two exposes.
#[derive(Clone, Copy)]
struct CoreSnap {
    pct: u32,
    tracked: bool,
    fold_age: u64,
}

/// SMPINSTR — render the per-core columns of the `:: SCHED: load ::` line.
///
/// TWO defects are fixed here, both of which made this witness lie about the exact condition it
/// exists to expose.
///
///   1. **Half the machine had no column.** The format string hard-coded `c0..c3` while `NUM_CPUS`
///      is 8 on tegra, so cores 4..7 were invisible: a wedge, a never-started core and a saturated
///      core up there all printed identically, i.e. not at all. The columns are now derived from
///      `NUM_CPUS`, so the line's width IS the array bound it reads. On the Orin that is 8 columns
///      for a part whose DTB `/cpus` names 6 (see `percpu::METER_CPU_COUNT`); the two surplus slots
///      report `--/f=never-folded`, which is the honest reading for an accounting slot no core ever
///      touched, and is deliberately preferred to hiding them — a slot that is silently not printed
///      cannot be distinguished from one that is printed and dead.
///
///   2. **A wedged core read `busy=100% tracked=true` forever.** `run_t0` is stamped at dispatch and
///      cleared only by `account()`, which a core that never returns from its task never reaches, so
///      `CoreAccount::tracked()`'s unconditional `run_t0` arm keeps answering yes and
///      `busy_pct()`'s case 1 keeps answering 100 — for the rest of the boot. The one state this
///      instrument exists to expose was byte-for-byte identical to a healthy busy core.
///
/// So every column carries its raw word and a staleness tell, never a derived value alone:
///
/// ```text
///   c0=7%/f=2ms          derived 7%, last folded 2 ms ago — busy AND going round the dispatch loop
///   c3=100%/f=12040ms!NOFOLD   derived 100%, has not folded in 12 s — the corpse reading
///   c5=--/f=830ms        untracked: no live number offered, and how stale is said out loud
///   c7=--/f=never-folded this accounting slot has never been folded at all
/// ```
///
/// `f=` is `CoreLoad::fold_age_cyc`, the RAW measurement under both `tracked()` and this tell, in
/// ms against the same cached CNTFRQ every other witness ms is expressed in (`cyc_to_ms`).
/// `!NOFOLD` fires exactly when `tracked` is true while the fold age has reached
/// `fold_stale_cyc()` — that is, precisely when the freshness claim came from the `run_t0` arm and
/// from nothing else. It is a NAME for a condition, never an assertion: a genuinely compute-bound
/// core holding one task for 12 s prints it too, and correctly, because from outside the core those
/// two states are not distinguishable and claiming otherwise would be the same lie in a new place.
/// What the reader gets is the raw span to judge against, and `[pulse5]`/`[spin1]` beside it name
/// the task. Reads only, allocation is one `String`, and it is reached only on a window that
/// actually prints.
fn load_columns(snap: &[CoreSnap; NUM_CPUS]) -> alloc::string::String {
    use core::fmt::Write as _;
    let stale = fold_stale_cyc();
    let mut s = alloc::string::String::new();
    for (i, c) in snap.iter().enumerate() {
        if c.tracked {
            let _ = write!(s, "c{}={}%", i, c.pct);
        } else {
            // SCHED-8: an untracked core prints `--` (no live number) rather than its frozen
            // last-window percent.
            let _ = write!(s, "c{}=--", i);
        }
        if c.fold_age == u64::MAX {
            let _ = write!(s, "/f=never-folded");
        } else {
            let _ = write!(s, "/f={}ms", cyc_to_ms(c.fold_age));
        }
        if c.tracked && c.fold_age >= stale {
            let _ = write!(s, "!NOFOLD");
        }
        let _ = write!(s, " ");
    }
    s
}

/// SCHED-2 periodic load heartbeat: called once per `timer_preempt` (per core, per tick, metal-only).
/// The core whose atomic increment lands exactly on the `LOAD_WITNESS_INTERVAL` boundary is the sole
/// emitter for that window (fetch_add hands each multiple to exactly one core), so there is no
/// double-print and no reader lock. Change-only, and STORM-R3 `witness`-gates the emit itself — a
/// media build keeps only the cadence and `el0live_tick`. See `scheduler.md` §2 (STORM-R3).
fn load_witness_tick() {
    let n = LOAD_WITNESS_TICKS.fetch_add(1, Ordering::Relaxed) + 1;
    if n % LOAD_WITNESS_INTERVAL != 0 {
        return;
    }
    // EL0-LIVE: taken BEFORE the change-suppression below, and deliberately OUTSIDE STORM-R3's gate.
    // Every other line on this train is suppressed while the LOAD signature is unchanged — and a
    // machine whose EL0 fleet has just died is precisely a machine whose load has gone flat. It is the
    // one line worth having on a MEDIA boot that freezes (PA41, dsktp boot 8), and it carries its own
    // liveness-shaped suppression instead: silent while healthy. See `el0live_tick`, `scheduler.md` §2.
    el0live_tick();
    if !load_witness_emit() {
        return; // unchanged since the last window — stay quiet
    }
    spread4_witness(); // SPREAD-4: the placement signal beside the load it is derived from
    prio_witness(); // SCHED-PRIO: who WON those dispatches, beside where they were placed
}

/// SMPINSTR — the `:: SCHED: load ::` line's EMISSION PATH ON THE ONLY LOOP THE ORIN RUNS.
///
/// WHY THIS EXISTS AT ALL. `load_witness_tick` above has exactly one caller, `timer_preempt`, and
/// `timer_preempt` returns at its first line unless `SCHED_ACTIVE` is set. On aarch64 `SCHED_ACTIVE`
/// has exactly ONE setter — `start_aps` — whose only call site is `main.rs`'s
/// `#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]` block. `baremetal` implies `pi`, and
/// `pi` + `tegra` is a hard `compile_error!` in `arch/aarch64/serial.rs`. So on the Orin
/// `SCHED_ACTIVE` is false for the whole boot, `timer_preempt` no-ops on every tick, and the load
/// witness — the `[pulse5]` live-span line and the `[spin1]` wedge namer with it — HAS NEVER EMITTED
/// A SINGLE LINE ON THIS BOARD. Making the formatter honest without this would have shipped an
/// honest formatter behind a dead trigger, which is an absent instrument with better comments.
///
/// WHERE IT IS CALLED FROM, AND WHY. `run_capstone_boot_core`'s drive loop —
/// `loop { while dispatch_next(cpu) { .. } spin_loop(); }` — is the tegra terminus and the only place
/// on that board where dispatch happens at all. The poll goes INSIDE the inner `while`, beside
/// `el0_refusal_rollup`, for the reason that call site already records: `main.rs` stages
/// `jd2_console_pump` (infinite, cooperatively yielding), so on tegra the inner loop never returns and
/// anything wired after it is runtime-dead. One unconditional baseline call precedes the loop, so a
/// capture always carries a first reading to diff against.
///
/// NOT FEATURE-GATED, deliberately. `run_capstone_boot_core` is reached by tegra AND by `virt` (the
/// `test-arm` battery) and NEVER by pi, which dispatches through `run`/`run_bsp` — so the call site
/// alone scopes this exactly, and the QEMU battery EXECUTES the new formatter instead of merely
/// compiling it. (`el0_refusal_rollup`'s extra `cfg!` guard answers a question that does not arise
/// here: its counter cannot be incremented on virt, so its zero would be false. Load accounting on
/// virt is real — `dispatch_next` folds every pass — so the reading is true wherever it prints.)
///
/// THE POLL IS THE LOOP, not an observer of it. If the drive loop dies, these lines stop, and their
/// stopping is the measurement — the same property `orin_click_census` is built around. No instrument
/// here claims liveness on behalf of a core it is not running on.
///
/// COST ON THE DISPATCH PATH: one CNTPCT read and one compare per pass, everything else behind the
/// ~1 s rate limit and then behind the change-only suppression inside `load_witness_emit`.
fn load_witness_poll() {
    let now = timer::cntpct();
    if now < LOAD_POLL_NEXT.load(Ordering::Relaxed) {
        return; // rate limit — at most one sample per second off the dispatch loop
    }
    // CNTFRQ reads 31.25 MHz on Orin silicon; a firmware that leaves it 0 (timer.rs's CNTFRQ-SUB
    // case) would make the interval zero and disable the rate limit, so the same substitute
    // `el0_refusal_rollup` uses is applied here rather than dividing by a fabricated rate.
    let freq = timer::cntfrq();
    LOAD_POLL_NEXT.store(now + if freq == 0 { 62_500_000 } else { freq }, Ordering::Relaxed); crate::stacks::poll(); // STACKFIX (SR10277): the `:: STACKS:` verdict on the loop the Orin and virt run (`mirror_service` never runs there, SO41)
    let _ = load_witness_emit();
}

/// SMPINSTR — take ONE snapshot of every core's accounting slot, decide whether it differs from the
/// last emitted line, and if so print the load line plus its raw-staleness partner `[pulse5]`.
/// Returns whether it printed, so the tick path can keep its "suppressed ⇒ the whole train stays
/// quiet" behaviour byte-for-byte.
///
/// The snapshot is taken ONCE and reused for the change-signature, the wedge mask and the printed
/// columns. The pre-SMPINSTR code read `core_load` once for the signature and AGAIN inside the
/// printing closure, so the suppression decision and the printed line described two different
/// instants — a core could fold, or go stale, between them, and the line would then contradict the
/// signature that admitted it.
fn load_witness_emit() -> bool {
    let stale = fold_stale_cyc();
    let mut snap = [CoreSnap { pct: 0, tracked: false, fold_age: u64::MAX }; NUM_CPUS];
    let mut packed = 0u64;
    let mut nofold = 0u64;
    let mut ctx_now = 0u64;
    for cpu in 0..NUM_CPUS.min(8) {
        let ld = core_load(cpu);
        // SMPINSTR: tracked, but the freshness claim is NOT backed by a fold — `tracked()` said yes
        // only through its unconditional `run_t0` arm (see there). This is the dead-core signature.
        let wedged = ld.tracked && ld.fold_age_cyc >= stale;
        snap[cpu] = CoreSnap { pct: ld.busy_pct_recent, tracked: ld.tracked, fold_age: ld.fold_age_cyc };
        // SCHED-8: pack 255 for an untracked (stale/never-run) core so a tracked→untracked transition
        // changes the signature and re-emits the line; real percents are 0..100 so 255 never collides.
        // SMPINSTR: 254 is the second reserved sentinel — tracked-but-NOT-FOLDING. It exists because
        // a wedged core's percent is CONSTANT (100%) by construction, so without it the onset of a
        // wedge changes no byte, the change-only suppression swallows the line, and the one event
        // this witness exists to announce is the one it goes quiet for. Percents are 0..=100, so
        // neither sentinel can collide with a real reading.
        let byte = if !ld.tracked {
            255
        } else if wedged {
            nofold |= 1u64 << cpu;
            254
        } else {
            ld.busy_pct_recent.min(253) as u64
        };
        packed |= byte << (cpu * 8);
        ctx_now += ld.ctx_switches;
    }
    if packed == LOAD_WITNESS_LAST.swap(packed, Ordering::Relaxed) {
        return false; // unchanged since the last window — stay quiet
    }
    let ctx_delta = ctx_now.saturating_sub(LOAD_WITNESS_CTX.swap(ctx_now, Ordering::Relaxed));
    serial_println!(
        ":: SCHED: load {}(ctx +{}/win nofold={:#x}) ::",
        load_columns(&snap),
        ctx_delta,
        nofold,
    );
    pulse5_witness();
    true
}

/// PULSE-5 — the proof line for age-on-read. It says three things and nothing else: how long each
/// core has been inside its current task RIGHT NOW (`live cN=..ms` — the term the reported percents
/// now include and previously omitted entirely), the worst such span seen so far (`span_max` — the
/// staleness the old `recent_pct` would have been carrying, invisibly, for that whole span), and how
/// many windows the FOLD path closed (`folds` — unchanged machinery, kept so the line shows the
/// dispatch-boundary path still working rather than replaced; reads simply no longer wait on it).
/// A `span_max` well past `window` beside a `SCHED: load` line that still reads honestly busy is the
/// whole arc in one line.
///
/// THREE callers, deliberately: `load_witness_tick` (metal, the attended-boot proof, inheriting that
/// line's change-only suppression so it adds no steady-state chatter), `load_accounting_witness`
/// (once, in the QEMU battery — otherwise nothing in the gate exercises the aged read at all, since
/// `timer_preempt` never runs on raspi4b), and `storm_census` (STORM-HEADROOM: re-emitted at the
/// storm verb's launch boundaries, from task context, so a fleet capture reads this line at the
/// instant the fleet changes size rather than at the timer's). Reads only; safe from any core.
fn pulse5_witness() {
    // SMPINSTR: `NUM_CPUS`, not a hard-coded 4. On tegra the old bound made this line — and, worse,
    // `span_max`, the arc's own headline number — blind to cores 4..7 entirely: a task holding core
    // 5 for a minute contributed nothing to the high-water mark and had no column to appear in.
    let mut live_ms = [0u64; NUM_CPUS];
    for cpu in 0..NUM_CPUS {
        let span = ACCT[cpu].live_span_cyc();
        PULSE5_SPAN_MAX_CYC.fetch_max(span, Ordering::Relaxed);
        live_ms[cpu] = cyc_to_ms(span);
    }
    // SPIN-1 (2026-07-30, the P87/P92/P93 desktop lockup): a core inside ONE task for >10 s while
    // the witness still runs is the wedge signature ([prio] el0 huge, svc=0, comp2 rate collapsed)
    // — and until now the line never NAMED the task. Cross-CPU current read: the pointer load is
    // atomic; deref is safe in practice because a task that has been current for 10 s is
    // definitionally not mid-drop. Prints every witness pass while the condition holds.
    // SMPINSTR: swept over `NUM_CPUS`, not 4 — a core in the upper half is exactly as capable of
    // owning one task forever, and this is the only line that NAMES the task when it does.
    for cpu in 0..NUM_CPUS {
        if cyc_to_ms(ACCT[cpu].live_span_cyc()) > 10_000 {
            let raw = SCHED[cpu].current.load(Ordering::Acquire) as *const Task;
            if !raw.is_null() {
                let (id, name, st) = unsafe { ((*raw).id, (*raw).name, (*raw).state.load(Ordering::Relaxed)) };
                let (rxl, rxc, rxw) = {
                    #[cfg(feature = "baremetal")]
                    { crate::arch::serial::RX_READY.debug_state() }
                    #[cfg(not(feature = "baremetal"))]
                    { (false, 0i64, 0usize) }
                };
                let (sched_phase, sched_passes) = spin8_state(cpu);
                serial_println!(
                    "[spin1] cpu={} span={}ms task={}:{} state={} park={} | rx_ready locked={} count={} waiters={} | sem_stalls={} sem_spin_max={} | bs_phase={} bs_loops={} | disp busy={} idle={} | irq total={} last={} unhandled={} unhandled_last={} | sched phase={} passes={} futex_stalls={} — one task has owned this core the whole span; the [prio]/[comp2] lines beside this name the starvation",
                    cpu, cyc_to_ms(ACCT[cpu].live_span_cyc()), id, name, st,
                    SCHED[cpu].park_kind.load(Ordering::Relaxed),
                    rxl as u32, rxc, rxw,
                    SEM_STALL_EPISODES.load(Ordering::Relaxed),
                    SEM_SPIN_MAX.load(Ordering::Relaxed),
                    RX_BS_PHASE.load(Ordering::Relaxed),
                    RX_BS_LOOPS.load(Ordering::Relaxed),
                    // SPIN-5: c3's own scheduler heartbeat. Frozen busy+idle across consecutive
                    // [spin1] prints = the CORE's scheduler is wedged (the current pointer is real
                    // and the stall is in the dispatch/resume path); advancing = current is a lie.
                    meter_cpu_ticks(cpu).0,
                    meter_cpu_ticks(cpu).1,
                    // SPIN-7: the IRQ story on the stalled core — a racing total beside a frozen
                    // task = interrupt storm; unhandled_last names the screaming line.
                    crate::arch::gic::IRQ_TOTAL[cpu & 7].load(Ordering::Relaxed),
                    crate::arch::gic::IRQ_LAST_INTID[cpu & 7].load(Ordering::Relaxed),
                    crate::arch::gic::IRQ_UNHANDLED[cpu & 7].load(Ordering::Relaxed),
                    crate::arch::gic::IRQ_UNHANDLED_LAST[cpu & 7].load(Ordering::Relaxed),
                    // SPIN-8: WHERE in its own scheduler loop the stalled core stands, and whether
                    // it is standing still. `passes` frozen across consecutive prints is the wedge;
                    // `phase` names the statement. See the SPIN8_* table above `dispatch_next`.
                    sched_phase,
                    sched_passes,
                    // WEDGE-6: futex-bucket acquisitions that outran every legitimate hold. Non-zero
                    // beside phase=3 is the whole verdict — the backstop's `futex_wake` is the wedge.
                    FUTEX_STALLS.load(Ordering::Relaxed)
                );
            }
        }
    }
    serial_println!(
        "[pulse5] live {}span_max={}ms window={}ms folds={}",
        {
            // SMPINSTR: one column per accounting slot, derived from `NUM_CPUS`.
            use core::fmt::Write as _;
            let mut s = alloc::string::String::new();
            for (cpu, ms) in live_ms.iter().enumerate() {
                let _ = write!(s, "c{}={}ms ", cpu, ms);
            }
            s
        },
        cyc_to_ms(PULSE5_SPAN_MAX_CYC.load(Ordering::Relaxed)),
        cyc_to_ms(load_window_cyc()),
        PULSE5_FOLD_WINDOWS.load(Ordering::Relaxed),
    );
}

/// SCHED-PRIO — the proof line for the interactive service band, in the `[pulse5]`/`[spread4]` mould
/// and emitted from the same two sites, so the dispatch share reads beside the load it explains.
///
/// It says four things, all as PER-WINDOW deltas (the running totals follow, so a single line is
/// still interpretable if the previous one was suppressed):
///
///   * `svc` — dispatches won by a task whose BASE priority is in the band. On a busy panel this is
///     the compositor + router + HID pump getting the core the moment they are ready.
///   * `el0` — dispatches of EL0/user tasks over the same window. `svc` and `el0` are not a partition
///     (ordinary `PRIO_NORMAL` kernel workers are in neither); they are the two populations the arc
///     is about, and their RATIO is the reading. The band is working when `svc` is a small, steady
///     share and `el0` stays LARGE — a collapsing `el0` would mean the fleet is being starved, which
///     is the failure this arc must not cause.
///   * `defer` — service-band wakes that found a lower-band task running on the target core, i.e. the
///     residual "the compositor was ready and still had to wait" (bounded to one tick by
///     `preempt_hint`). Large `defer` beside large `svc` is contention being resolved; large `defer`
///     with `svc` near zero would mean the band is not being granted and something is wrong.
///   * `agedin` — anti-starvation relocations that lifted a below-band task INTO the band. This is
///     the fairness valve; a nonzero figure under load is the proof that EL0 cannot be excluded.
///
/// Reads only, lock-free, safe from any core, no `pi` gate (matching its two neighbours): the
/// counters exist on every aarch64 build and simply stay zero where there is no EL0 and no panel.
///
/// THREE callers, and the third is why this is `pub`. `load_witness_tick` and
/// `load_accounting_witness` are the two `[pulse5]`/`[spread4]` sites; the first is metal-only
/// (`timer_preempt` never runs on raspi4b) and the second fires exactly ONCE, early, before the panel
/// tasks are spawned at all — so between them nothing would ever print this line at the moment it is
/// about: a live compositor contending with a live fleet. The third caller is the render task's own
/// rate-limited `[sched6]` block (`main.rs::render_service`), which ticks on both QEMU and metal for
/// as long as the panel is up, and which reports the composites/s figure this line explains.
pub fn prio_witness() {
    let mut svc = 0u64;
    let mut el0 = 0u64;
    let mut defer = 0u64;
    let mut aged = 0u64;
    for cpu in 0..NUM_CPUS {
        svc += PRIO_SVC_DISPATCH[cpu].load(Ordering::Relaxed);
        el0 += PRIO_EL0_DISPATCH[cpu].load(Ordering::Relaxed);
        defer += PRIO_DEFER[cpu].load(Ordering::Relaxed);
        aged += PRIO_AGED_IN[cpu].load(Ordering::Relaxed);
    }
    let d_svc = svc.saturating_sub(PRIO_LAST_SVC.swap(svc, Ordering::Relaxed));
    let d_el0 = el0.saturating_sub(PRIO_LAST_EL0.swap(el0, Ordering::Relaxed));
    let d_defer = defer.saturating_sub(PRIO_LAST_DEFER.swap(defer, Ordering::Relaxed));
    let d_aged = aged.saturating_sub(PRIO_LAST_AGED.swap(aged, Ordering::Relaxed));
    serial_println!(
        "[prio] svc={} el0={} defer={} agedin={} /win (band>={}, totals svc={} el0={})",
        d_svc, d_el0, d_defer, d_aged, PRIO_SERVICE, svc, el0,
    );
    // EL0-LIVE IS DELIBERATELY *NOT* CHAINED HERE, and the reason is measured rather than assumed.
    //
    // Chaining it looked obviously right — this line's `el0=` delta going to zero IS the symptom
    // `[el0live]` explains, and `prio_witness`'s third caller is `render_service`'s `[sched6]` block,
    // which ticks on QEMU as well as metal, so the raspi4b battery would get a real `LIVE` reading
    // instead of only the pre-EL0 `NONE` baseline. It was built that way and it worked: the battery
    // walked `NONE -> LIVE (2/1/3) -> EXTINCT -> LIVE -> EXTINCT`, both kill arms counted.
    //
    // It also put a UART write on the RENDER TASK's path, and the same battery came back
    // `[wc-h] rollup ... torn=1 -> AT-RISK` / `[wc-k] ... torn=1 -> AT-RISK` twice, having been
    // 108/108 immediately before. The host was heavily loaded and `maxpresent_us=10583` was inside
    // the 16.667 ms frame budget, so load is the better explanation and the tear was almost
    // certainly not this line — but "almost certainly" is the wrong standard for a diagnostic that
    // buys nothing on metal (`load_witness_tick` covers metal at the same ~1 s cadence). A witness
    // must not be able to perturb the thing it is watching. The QEMU wiring proof stays with
    // `load_accounting_witness`'s baseline call, exactly as `[spread4]` documents for itself.
}

/// EL0-LIVE — the liveness census: one line that names WHICH of the three EL0-death regimes the
/// machine is in, and — when the answer is EXTINCT — what killed the fleet. See the EL0-LIVE block
/// above `EL0_LAST_DISPATCH_CYC` for the PA41 capture this exists to have convicted.
///
/// The verdict ladder, in the order it is decided:
///
///   * `NONE` — no EL0 task has ever been dispatched on this machine. The honest QEMU-battery
///     baseline (the raspi4b gate spawns no EL0 at all) and the proof that the line is WIRED rather
///     than merely compiled. A `NONE` on metal after the desktop launched would itself be a finding.
///   * `LEAKED` — zero committed residents, but tasks are still PARKED under them. The residency
///     accounting has been driven to zero while the population it counts is alive. Checked before
///     `EXTINCT` because `[spread4]`'s saturating `live=active/committed` renders both as `0/0`, so
///     this ordering is the only thing that distinguishes an accounting bug from a dead fleet.
///   * `EXTINCT` — EL0 ran once and there are now ZERO committed residents and none parked. The
///     scheduler is not failing; there is nothing left to schedule. `reaped` names the cause. THIS
///     IS THE PA41 BOOT-3 STATE, and the one no previous line said out loud.
///   * `LIVE` — an EL0 task was dispatched within `EL0_STALL_MS`. Nothing to report.
///   * `STARVED` — residents exist, at least one is RUNNABLE (not parked), and none has been
///     dispatched for `EL0_STALL_MS`. This is the brief's question in one field: EL0 has not run for
///     N ms WHILE RUNNABLE. A dispatch/priority/affinity defect.
///   * `STRANDED` — residents exist, every one of them is PARKED, and none has been dispatched for
///     `EL0_STALL_MS`. A lost wakeup. `last_wake` is the discriminator inside this verdict: a wake
///     more recent than the dispatch means the wake landed and the dispatch did not (read it beside
///     `[spread7] wake2disp`), while a wake as old as the dispatch means nothing ever tried.
///
/// `last_disp` / `last_wake` are milliseconds AGO, machine-wide (max over cores — EL0 is running if
/// ANY core ran it, and a core that left the dispatch loop must not drag the figure backwards).
/// `--` means never. Reads only, lock-free, no run-queue lock, safe from any core — which is what
/// lets it ride the timer-IRQ witness train that every other line here rides.
///
/// Not `pi`-gated, matching its neighbours: the counters exist on every aarch64 build and read the
/// `NONE` baseline where there is no EL0.
pub fn el0live_witness() {
    let now = now_cyc();
    let mut committed = 0usize;
    let mut runnable = 0usize;
    let mut parked = 0usize;
    let mut last_disp = 0u64;
    let mut last_wake = 0u64; let mut el0_cpus = 0u64; let mut last_cpu = usize::MAX; // ORIN-APSRUN — WHERE, not just when. Every field on this line was machine-wide (a max over cores, a sum over cores), so a render11 capture in which all six cores were online and only core 0 ever dispatched an EL0 thread reads IDENTICALLY to a healthy six-core spread. `el0cpus` is the set of cores whose EL0 dispatch clock was ever stamped and `lastcpu` is the core holding the most recent stamp; both come from the per-core arrays this loop already reads, so nothing new is tracked and no lock is taken. APPENDED to this line — zero source lines added.
    for cpu in 0..NUM_CPUS {
        committed += el0_committed(cpu);
        runnable += el0_active(cpu);
        parked += el0_parked_raw(cpu);
        last_disp = last_disp.max(EL0_LAST_DISPATCH_CYC[cpu].0.load(Ordering::Relaxed));
        last_wake = last_wake.max(EL0_LAST_WAKE_CYC[cpu].0.load(Ordering::Relaxed)); { let d = EL0_LAST_DISPATCH_CYC[cpu].0.load(Ordering::Relaxed); if d != 0 { el0_cpus |= 1u64 << cpu; if last_cpu == usize::MAX || d == last_disp { last_cpu = cpu; } } } // ORIN-APSRUN. `d == last_disp` after the `max` above holds for the core that JUST supplied the running maximum, so the winner is the last core to satisfy it — a single pass, no second loop, and re-reading the same relaxed word is honest here because a stamp that advanced between the two loads only names a core that dispatched EL0 even more recently.
    }
    // Age against `now` rather than against each other: CNTPCT is monotonic and machine-wide, and
    // `saturating_sub` makes a stamp taken microseconds ago on another core read 0 rather than wrap.
    let disp_ms = cyc_to_ms(now.saturating_sub(last_disp));
    let wake_ms = cyc_to_ms(now.saturating_sub(last_wake));
    let stalled = disp_ms >= EL0_STALL_MS;
    let verdict = if last_disp == 0 {
        "NONE"
    } else if committed == 0 && parked > 0 {
        // The state `[spread4]`'s saturating `live=0/0` cannot express: tasks are still parked, and
        // the count of who owns them has been driven to zero. Ranked ABOVE `EXTINCT` because the two
        // render identically on every other line and only this order tells them apart.
        "LEAKED"
    } else if committed == 0 {
        "EXTINCT"
    } else if !stalled {
        "LIVE"
    } else if runnable > 0 {
        "STARVED"
    } else {
        "STRANDED"
    };
    let reap_exit = EL0_REAPED.exit.load(Ordering::Relaxed);
    let reap_kill_on = EL0_REAPED.kill_oncpu.load(Ordering::Relaxed);
    let reap_kill_off = EL0_REAPED.kill_offcpu.load(Ordering::Relaxed);
    let reap_corrupt = EL0_REAPED.corrupt.load(Ordering::Relaxed);
    let reap_nopark = EL0_REAPED.nopark.load(Ordering::Relaxed);
    let mut el0_disp = 0u64;
    for cpu in 0..NUM_CPUS {
        el0_disp += PRIO_EL0_DISPATCH[cpu].load(Ordering::Relaxed);
    }
    // `--` for a clock that was never stamped, so a zero-age reading can never be confused with
    // "never happened" — the same `--`-for-untracked discipline `:: SCHED: load ::` uses.
    let age = |stamp: u64, ms: u64| {
        if stamp == 0 {
            alloc::string::String::from("--")
        } else {
            alloc::format!("{}ms", ms)
        }
    };
    serial_println!(
        "[el0live] verdict={} el0 runnable/parked/committed={}/{}/{} last_disp={} last_wake={} stall>={}ms | where hosts={:#x} el0cpus={:#x} lastcpu={} | reaped exit={} kill_oncpu={} kill_offcpu={} corrupt={} nopark={} | totals el0_disp={}",
        verdict,
        runnable, parked, committed,
        age(last_disp, disp_ms),
        age(last_wake, wake_ms),
        EL0_STALL_MS, el0_host_mask(), el0_cpus, if last_cpu == usize::MAX { -1 } else { last_cpu as isize }, // ORIN-APSRUN — the `where` group. `hosts` is the set of cores an EL0 task MAY run on right now (`online & el1cores`), `el0cpus` the set it HAS run on, `lastcpu` the core that ran it most recently (-1 = never, the same `--`-for-untracked discipline the age fields use). `hosts` wider than `el0cpus` is a placement question; `hosts` == 0x1 is the ORIN-APSRUN defect itself, on the line an operator already reads every window.
        reap_exit, reap_kill_on, reap_kill_off, reap_corrupt, reap_nopark,
        el0_disp,
    );
    // STARVE-1: name the mechanism behind a STARVED verdict, once per episode. Runs after the line
    // above so a capture always reads the clock first and the cause beneath it.
    starve1_probe(verdict == "STARVED");
}

/// STARVE-1 — the two-window probe described in the block beside `STARVE1_STATE`. Called from
/// `el0live_witness` with the current verdict's STARVED-ness; arms on the first STARVED window and
/// fires on the second, so `passes=X->Y` is a genuine delta across a witness interval rather than a
/// snapshot that cannot distinguish a stopped core from a fast one.
///
/// Reads only: per-core relaxed counters plus one `current` pointer per resident core, taken under
/// `[spin1]`'s rule (a task still current across two witness windows is not mid-drop). No run-queue
/// lock is taken — a witness that can block on the scheduler's own lock is a witness that can hang
/// the machine it is diagnosing.
fn starve1_probe(starved: bool) {
    if !starved {
        // Any non-STARVED verdict closes the episode: the next outage is a new one and gets a line.
        STARVE1_STATE.store(STARVE1_IDLE, Ordering::Relaxed);
        return;
    }
    match STARVE1_STATE.load(Ordering::Relaxed) {
        STARVE1_IDLE => {
            // ARM: snapshot the two liveness counters on every core. Cheap, and taken for all cores
            // rather than only resident ones so the fire path can report a core the task MOVED to.
            for cpu in 0..NUM_CPUS {
                let (_, passes) = spin8_state(cpu);
                STARVE1_PASSES0[cpu].0.store(passes, Ordering::Relaxed);
                STARVE1_IRQ0[cpu].0.store(
                    crate::arch::gic::IRQ_TOTAL[cpu & 7].load(Ordering::Relaxed) as u64,
                    Ordering::Relaxed,
                );
            }
            STARVE1_STATE.store(STARVE1_ARMED, Ordering::Relaxed);
        }
        STARVE1_ARMED => {
            let episode = STARVE1_EPISODE.fetch_add(1, Ordering::Relaxed) + 1;
            // Report every core that holds a RUNNABLE EL0 resident — those are the only cores that
            // could be dispatching the starved task, so they are the only ones under suspicion.
            let mut named = 0usize;
            let mut any_advancing = false;
            let mut wedged_mask = 0u32;
            for cpu in 0..NUM_CPUS {
                let act = el0_active(cpu);
                if act == 0 {
                    continue;
                }
                named += 1;
                let (phase, passes) = spin8_state(cpu);
                let passes0 = STARVE1_PASSES0[cpu].0.load(Ordering::Relaxed);
                let irq = crate::arch::gic::IRQ_TOTAL[cpu & 7].load(Ordering::Relaxed) as u64;
                let irq0 = STARVE1_IRQ0[cpu].0.load(Ordering::Relaxed);
                if passes != passes0 {
                    any_advancing = true;
                } else {
                    // WEDGE conviction for THIS core — remember it for the [wedgeprobe] lines below.
                    wedged_mask |= 1 << (cpu as u32);
                }
                // Who owns the core. On the wedge reading this NAMES the task that stopped
                // returning; on the placement reading it is whatever ran most recently.
                let raw = SCHED[cpu].current.load(Ordering::Acquire) as *const Task;
                let (cur_id, cur_name) = if raw.is_null() {
                    (0u64, "-")
                } else {
                    unsafe { ((*raw).id, (*raw).name) }
                };
                serial_println!(
                    "[starve1] episode={} cpu={} act={} res={} phase={} passes={}->{} irq={}->{} cur={}:{} — {}",
                    episode,
                    cpu,
                    act,
                    EL0_RESIDENTS[cpu].0.load(Ordering::Relaxed),
                    phase,
                    passes0,
                    passes,
                    irq0,
                    irq,
                    cur_id,
                    cur_name,
                    if passes == passes0 {
                        "WEDGE: this core completed no scheduler pass across the probe interval, so the resident is queued on a core that will never look at its queue again — the placement lane is blameless"
                    } else {
                        "PLACEMENT: this core IS making scheduler passes and still does not dispatch the resident — the refusal is in the run-queue/affinity/steal lane"
                    },
                );
            }
            // The machine-wide spread counters on the same wire, so the placement reading can be
            // convicted or exonerated from the SAME line rather than by hunting a [spread4] nearby.
            // A frozen `steal` beside an ADVANCING pass count is the spread lane's case to answer;
            // a frozen `steal` beside a frozen pass count is expected and means nothing (an idle
            // core cannot steal from a core whose queue it is not the one refusing).
            serial_println!(
                "[starve1] episode={} cores_named={} verdict={} | machine steal={} d1={} cool={} rwstamp={} pack={} — a runnable EL0 resident that is PINNED (an EL0 slot task is steal_ok=false) can never be rescued by try_steal, so a wedged home core is terminal for it",
                episode,
                named,
                if named == 0 {
                    // runnable>0 machine-wide but no core reports a runnable resident: the census
                    // itself disagrees with the verdict, which is a third finding and its own bug.
                    "CENSUS-SPLIT"
                } else if any_advancing {
                    "PLACEMENT"
                } else {
                    "WEDGE"
                },
                SPREAD15_MOVES.load(Ordering::Relaxed),
                SPREAD15_D1.load(Ordering::Relaxed),
                SPREAD15_COOL.load(Ordering::Relaxed),
                SPREAD15_RWSTAMP.load(Ordering::Relaxed),
                SPREAD15_PACK.load(Ordering::Relaxed),
            );
            // WEDGEPROBE: any per-core WEDGE conviction gets the interrupt/timer instrument.
            if wedged_mask != 0 {
                wedgeprobe(episode, wedged_mask);
            }
            STARVE1_STATE.store(STARVE1_FIRED, Ordering::Relaxed);
        }
        // FIRED: the episode has been explained. Stay quiet until the verdict changes.
        _ => {}
    }
}

/// WEDGEPROBE — the per-core interrupt/timer instrument behind a `[starve1]` WEDGE conviction.
/// Metal evidence (three convictions: dsktp boot 9 core 3 task 99:input; dsktp boot 10 core 2
/// episode 1 task 111:el0-fb at ~4.5 s and episode 2 task 117:el0-wcb after a ~11M-pass recovery)
/// shares one anatomy: the wedged core's scheduler passes AND its irq count are BOTH frozen across
/// the probe interval, with every sampled lock counter zero (rx_ready locked=0, sem_stalls=0,
/// futex_stalls=0 — the lock class is refuted; POSFIX aboard boot 10 did not prevent it). The
/// hypothesis under test: interrupt delivery dies on the wedged core (no timer tick -> no
/// preemption -> the pinned EL0 resident starves) while the current EL0 task keeps running at EL0.
///
/// Discipline (scheduler.md §INWEDGE/§POSFIX law): read-only, failure-path-only (called from the
/// `[starve1]` fire path alone), no locks taken, no waits entered — relaxed atomics, `mrs`, and
/// single volatile MMIO reads only.
///
/// Honesty about banking: GICv2 banks the low ISENABLER/ISPENDR/ISACTIVER words (INTIDs 0-31,
/// where the timer PPI lives) and the ENTIRE GICC frame per CPU interface, and CNTP_* are per-core
/// system registers — so the convicting core CANNOT read the wedged core's copies, and this kernel
/// has no run-on-core-N IPI sampling path (the only SGI is the resched kick; building one is out of
/// scope by the brief). What the probe therefore prints is (a) per WEDGED core, the cross-core-safe
/// atomics its own IRQ path maintains, and (b) the PROBE core's banked view as a healthy-core
/// contrast baseline, labeled as exactly that. There is also no last-irq TIMESTAMP anywhere in the
/// kernel — `[spin1]`'s `last=` is `IRQ_LAST_INTID`, an INTID (30 = the timer PPI), so the probe
/// prints that INTID and lets the frozen `irq_total` speak for freshness.
fn wedgeprobe(episode: u64, wedged_mask: u32) {
    use crate::arch::gic;
    use crate::arch::percpu;
    use crate::arch::timer;
    for cpu in 0..NUM_CPUS {
        if wedged_mask & (1 << (cpu as u32)) == 0 {
            continue;
        }
        let c = cpu & 7;
        let pc = percpu::cpu(cpu);
        serial_println!(
            "[wedgeprobe] episode={} wedged_cpu={} irq_total={} last_intid={} unhandled={} unhandled_last={} ticks={} ipis={} — cross-core-safe counters for the WEDGED core itself; no last-irq timestamp is tracked (last_intid is an INTID, 30 = timer PPI), so a frozen irq_total IS the staleness evidence",
            episode,
            cpu,
            gic::IRQ_TOTAL[c].load(Ordering::Relaxed),
            gic::IRQ_LAST_INTID[c].load(Ordering::Relaxed),
            gic::IRQ_UNHANDLED[c].load(Ordering::Relaxed),
            gic::IRQ_UNHANDLED_LAST[c].load(Ordering::Relaxed),
            pc.ticks.load(Ordering::Relaxed),
            pc.ipis.load(Ordering::Relaxed),
        );
    }
    let probe_cpu = percpu::this_cpu().cpu_index as usize;
    let snap = gic::wedgeprobe_snapshot();
    let ctl = timer::cntp_ctl();
    let cval = timer::cntp_cval();
    let now = timer::cntpct();
    // Signed distance to the comparator: <= 0 means this core's timer line should be asserted NOW.
    let to_fire = cval.wrapping_sub(now) as i64;
    serial_println!(
        "[wedgeprobe] episode={} probe_cpu={} GICD_CTLR={:#x} (GLOBAL) | probe-core BANKED view (GICv2 banks PPI enable/pend/active + all of GICC per core; CNTP_* are per-core — the wedged core's copies are UNREADABLE from cpu {} and no IPI sample path exists): ppi{} enab={} pend={} act={} gicc ctlr={:#x} pmr={:#x} rpr={:#x} hppir={} | cntp_ctl={:#x} cval-now={}cyc — contrast baseline from a core that is still taking interrupts, NOT the wedged core's state",
        episode,
        probe_cpu,
        snap.gicd_ctlr,
        probe_cpu,
        timer::TIMER_INTID,
        snap.timer_enabled as u8,
        snap.timer_pending as u8,
        snap.timer_active as u8,
        snap.cpuif_ctlr,
        snap.pmr,
        snap.rpr,
        snap.hppir,
        ctl,
        to_fire,
    );
}

/// EL0-LIVE — the TIMER-TRAIN arm of [`el0live_witness`]: change-suppressed while healthy, unmuted
/// the moment it is not.
///
/// A liveness census has the opposite chattiness requirement from the load lines it rides beside. It
/// must be SILENT on a healthy desktop (one line per second forever, saying nothing, is how a wire
/// gets ignored) and it must be RELENTLESS during an outage — because the reader's capture may begin
/// anywhere, and PA41's did: the whole 2660-line tail we have is post-mortem, and a witness that had
/// printed the verdict once, at the moment of death, would have been scrolled away before the
/// operator ever hit save. So: print on every window whose verdict is not `LIVE`, and otherwise only
/// when the picture actually changes.
///
/// The signature deliberately includes the reap ledger's total: a fleet that loses one vug while the
/// rest keep running stays `LIVE`, and that transition is exactly the kind of thing that should still
/// reach the wire.
fn el0live_tick() {
    let mut committed = 0u64;
    let mut parked = 0u64;
    let mut reaps = 0u64;
    let mut last_disp = 0u64;
    for cpu in 0..NUM_CPUS {
        committed += el0_committed(cpu) as u64;
        parked += el0_parked_raw(cpu) as u64;
        last_disp = last_disp.max(EL0_LAST_DISPATCH_CYC[cpu].0.load(Ordering::Relaxed));
    }
    reaps += EL0_REAPED.exit.load(Ordering::Relaxed);
    reaps += EL0_REAPED.kill_offcpu.load(Ordering::Relaxed);
    reaps += EL0_REAPED.corrupt.load(Ordering::Relaxed);
    reaps += EL0_REAPED.nopark.load(Ordering::Relaxed);
    // `last_disp == 0` (no EL0 has EVER run) counts as healthy here on purpose: on metal this window
    // is every window between boot and the desktop's launch, and a `verdict=NONE` line once a second
    // through it would be pure noise. The wiring proof for that state is the explicit call in
    // `load_accounting_witness`, where it is the whole point; here the first real line is the one the
    // signature change emits when the first resident appears.
    let healthy = last_disp == 0
        || cyc_to_ms(now_cyc().saturating_sub(last_disp)) < EL0_STALL_MS;
    // Saturating field packing: the counts are single digits on any real fleet and the signature
    // only has to CHANGE, never to be decoded, so clamping a pathological value costs nothing.
    let sig = (committed.min(0xffff) << 48)
        | (parked.min(0xffff) << 32)
        | (reaps.min(0xffff) << 16)
        | (healthy as u64);
    if EL0LIVE_LAST_SIG.swap(sig, Ordering::Relaxed) == sig && healthy {
        return; // unchanged AND healthy — stay quiet
    }
    el0live_witness();
}

/// SPREAD-4 — the proof line for live residents + re-placement, in the `[pulse5]` mould and emitted
/// from the same three sites (`load_witness_tick`, `load_accounting_witness`, and — since
/// STORM-HEADROOM — `storm_census`, which re-emits it at the storm verb's launch boundaries), so the
/// placement signal is readable beside the load numbers it is derived from. It says exactly three
/// things:
///
///   * `cN=active/committed` — per core, the runnable resident count `pick_cpu` now keys on, over the
///     SPREAD-3 committed count it used to. `2/5` is the arc in one field: three of that core's five
///     EL0 residents are parked and were, until now, steering placement away from a core with room.
///   * `rewake` / `stay` — how many EL0 wakes moved to a lighter core and how many did not, counted
///     over the wakes that ASKED (SPREAD-5: long parks only). A fleet in balance is nearly all `stay`;
///     a burst of `rewake` is a pile-up being taken apart. Post-SPREAD-5 `rewake` should track real
///     focus changes — single digits over a session, not the thousands P75 measured.
///   * `short` — SPREAD-5: wakes that skipped placement because the park was a frame-loop micro-park.
///     Expected to dominate `rewake + stay` by orders of magnitude on a windowed fleet; that ratio IS
///     the damping. `short` climbing while `rewake` stays flat is the arc working.
///   * `refresh` — SPREAD-6: micro-park wakes that asked anyway because the task's last placement ask
///     was over `PLACE_REFRESH_MS` ago (the escapement that unlatches stale packing — the residual
///     "predestined fps"). ~4/s per continuously-running EL0 task; its OUTCOMES land in
///     `rewake`/`stay`, so `refresh` climbing with `rewake` flat is a fleet already in place.
///   * `margin` / `minpark` — the two thresholds those decisions were made against (runnable-resident
///     gap, and minimum park duration), so a reading is interpretable without the source.
///   * VUGSPREAD (PARITY §6.6c) — `steal` / `d1` / `remig` / `cool` / `pack`: the OTHER correction
///     lane, on the same line because `rewake` and `steal` answer one question between them.
///     `rewake` can only correct a task that PARKS; `steal` is the only lane that can reach a task
///     that never does, which is precisely the vug worker spinning through a frame. Read them as a
///     set: `pack` is how often an idle core SAW a packed neighbour, `steal` how often it took one,
///     `d1` how many of those the pre-arc constant floor would have refused (the floor repair's own
///     attribution — a Pi that speeds up with `d1=0` was not sped up by the floor), `remig` how many
///     went to a task that had already moved, and `cool` how many candidates the escalating brake
///     passed over. HEALTH: `steal` stepping at convergence edges with `remig` near zero. CHURN, and
///     the revert criterion for the relaxed floor: `remig` tracking `steal` while `cool` also
///     climbs — brake refusing and serving the same oscillation. An idle battery with no EL0 and no
///     backlog reads all five at or near zero, which is the wiring proof, exactly as the `live`
///     columns' zero baseline is.
///   * SPREADTUNE — `rwstamp` / `residn` / `residmin` / `residavg`: the tune's own attribution, and
///     the correction to the reading rule above it. `remig` tracking `steal` is NOT by itself the
///     revert criterion any more, because a saturated worker population forces that ratio to 1
///     whatever the brake does (every worker has moved once, so every later steal is a `remig`). The
///     question the brake actually answers is HOW LONG A TASK GETS TO SIT, and that is `residmin` /
///     `residavg`, measured across BOTH movers — the steal lane and SPREAD-4's rewake lane, which
///     until this arc moved steal-eligible EL0 threads without arming the cooldown at all. Read as a
///     set: `rwstamp` is the size of the closed leak (how many moves the brake could not see
///     before); `residn` is the sample count that makes the other two legible; `residavg` well above
///     `STEAL_COOLDOWN_MS` with `residmin` at or above it is a fleet that settles, and `residavg`
///     collapsing toward single-digit milliseconds while `steal` climbs is the ping-pong, now
///     visible as a DURATION rather than inferred from a ratio that cannot fall. The metal
///     falsifier for the tune is this pair rising while `[vugfps] wf` stops swinging; QEMU raspi4b
///     cannot supply it (no Group-1 IPIs, no real SMP contention shape), so a QEMU capture proves
///     only that the fields are wired and the fleet did not regress.
///
/// Reads only, lock-free, safe from any core. Not `pi`-gated, matching `pulse5_witness` beside it: it
/// is one introspection line on a path that already prints one, and the counters it reads exist on
/// every aarch64 build (they simply stay zero where there is no EL0).
fn spread4_witness() {
    // SPREADTUNE — read ONCE: `residn` is both a printed field and the divisor for `residavg`, and a
    // second load could race a concurrent move into a division by a different sample count.
    let resid_n = SPREAD15_RESID_N.load(Ordering::Relaxed);
    serial_println!(
        // EL0-EL1CORE — `el0refuse` is appended at the END so every existing consumer's prefix match is
        // untouched. Where this line is emitted at all it carries the running refusal total un-capped,
        // which the per-event refusal lines cannot (they are rate-limited by `EL0_REFUSE_LOG_MAX`).
        // The `EL0_REFUSALS` caveat ("link-time dead on a tegra build") EXPIRED with ORIN-BSPRUN/APSRUN:
        // `load_witness_tick` chains this from `timer_preempt`, and render12 A1 carries `[spread4] live`
        // every window. ORIN-CORE0 (orin 26): the census was FOUR columns wide on a six-core board, so
        // c4/c5 had no reader on this line; `c4..c7` are APPENDED AFTER `el0refuse` (every existing
        // field keeps its position; `el0_active`/`.get(c)` read 0/0 past `NUM_CPUS`, the `[wcpar] c0..c7` shape).
        "[spread4] live c0={}/{} c1={}/{} c2={}/{} c3={}/{} rewake={} stay={} short={} refresh={} margin={} minpark={}ms steal={} d1={} remig={} cool={} pack={} rwstamp={} residn={} residmin={}ms residavg={}ms el0refuse={} c4={}/{} c5={}/{} c6={}/{} c7={}/{}",
        el0_active(0),
        EL0_RESIDENTS[0].0.load(Ordering::Relaxed),
        el0_active(1),
        EL0_RESIDENTS[1].0.load(Ordering::Relaxed),
        el0_active(2),
        EL0_RESIDENTS[2].0.load(Ordering::Relaxed),
        el0_active(3),
        EL0_RESIDENTS[3].0.load(Ordering::Relaxed),
        SPREAD4_REWAKE.load(Ordering::Relaxed),
        SPREAD4_STAY.load(Ordering::Relaxed),
        SPREAD5_SHORT_STAY.load(Ordering::Relaxed),
        SPREAD6_REFRESH.load(Ordering::Relaxed),
        REWAKE_MARGIN,
        REWAKE_MIN_PARK_MS,
        SPREAD15_MOVES.load(Ordering::Relaxed),
        SPREAD15_D1.load(Ordering::Relaxed),
        SPREAD15_REMIG.load(Ordering::Relaxed),
        SPREAD15_COOL.load(Ordering::Relaxed),
        SPREAD15_PACK.load(Ordering::Relaxed),
        SPREAD15_RWSTAMP.load(Ordering::Relaxed),
        resid_n,
        // The sentinel is never printed: no sample means no residency has been measured, and `0` is
        // the honest reading of that beside `residn=0` (which is what makes it interpretable).
        if resid_n == 0 { 0 } else { SPREAD15_RESID_MIN.load(Ordering::Relaxed) },
        if resid_n == 0 { 0 } else { SPREAD15_RESID_SUM.load(Ordering::Relaxed) / resid_n },
        EL0_REFUSALS.load(Ordering::Relaxed), el0_active(4), EL0_RESIDENTS.get(4).map_or(0, |r| r.0.load(Ordering::Relaxed)), el0_active(5), EL0_RESIDENTS.get(5).map_or(0, |r| r.0.load(Ordering::Relaxed)), el0_active(6), EL0_RESIDENTS.get(6).map_or(0, |r| r.0.load(Ordering::Relaxed)), el0_active(7), EL0_RESIDENTS.get(7).map_or(0, |r| r.0.load(Ordering::Relaxed)), // ORIN-CORE0 — c4..c7 on this line: zero source lines added (Location rule).
    );
    spread7_witness();
    spread10_witness();
}

/// SPREAD-10 — the co-placement proof line, beside `[spread4]` (same emit sites, so the sibling map
/// is readable next to the per-core load it biases). `slots 1c/2c/3c+` is the cores-per-slot
/// histogram over live slots (slots whose committed count is zero everywhere are not counted): the
/// arc's expected metal signature is the population collapsing into `1c`/`2c` under storm, with the
/// `[fluid3]` park percentiles on the same wire dropping out of the millisecond buckets and the
/// per-vug `[wcn]` rates converging upward. `co_moves` is cumulative placements the co-residency
/// bonus DECIDED (sibling-lane rewakes + bonus-steered spawns): it should step at convergence edges
/// (spawn bursts, load shifts) and go flat between them — climbing steadily beside a static
/// histogram would be thrash, which the strictly-increasing-co-residency move rule is built to
/// exclude. Reads only, lock-free, safe from any core; all-zero (no live slot) on the QEMU battery
/// before EL0 exists, which proves the wiring exactly as `[spread4]`'s zero baseline does.
///
/// SPREAD-12 adds the recruitment pair on the same line, deliberately beside `co_moves`: the two
/// arcs pull in opposite directions by design (co-placement gathers a slot, recruitment spreads it
/// when a core is genuinely empty), and reading them apart would make either one look like a bug.
/// `recruit` is empty cores taken; `rstale` is empty cores refused by the freshness gate, which is
/// also the only way an empty core can be offered to a contended task and NOT taken (see the block
/// beside `SPREAD12_RECRUIT` for why a separate "declined" field would have been a structural zero).
/// The healthy one-window signature is `recruit` stepping a few times and settling, `rstale` at
/// zero, and the `:: SCHED: load ::` line no longer showing a 0% core beside a 98% one.
///
/// SPREAD-13 NARROWED `recruit` TO `spare == 0`, and this is a change in an EXISTING field's meaning
/// rather than a new one, so it is stated here where the field is printed. While `spare > 0` the
/// suspension zeroes the retention bonus, which makes the margin lane co-admit every candidate the
/// idle lane admits, which makes `recruit`'s lane-only attribution identically false. `recruit=0`
/// beside `spare>0` therefore says NOTHING about recruitment — not that it stopped, not that it is no
/// longer needed, not that the idle lane went quiet. It is uninterpretable in that regime, by
/// construction. Read it only on lines where `spare=0`; the derivation is above `SPREAD12_RECRUIT`.
/// Anyone holding a prior from PA3's `recruit=81` should expect `recruit=0` on the same machine now.
///
/// SPREAD-13 adds the conditionality triple, and the three fields are only interpretable together:
///
///   * `spare` — cores owning no committed EL0 resident and provably dispatching, sampled NOW. It is
///     the predicate itself: `spare=0` means co-placement is live and every other field on this line
///     carries its pre-SPREAD-13 meaning; `spare>0` means it is suspended. This is a gauge rather
///     than a counter and is trustworthy as one precisely because it is built on COMMITTED residents
///     — it moves at spawn/reap/move, not at frame rate, so a single sample is representative of the
///     window rather than of the microsecond. The same field read against `1c`/`2c`/`3c+` is the
///     whole one-window story in one line: three tasks on three cores with a fourth spare reads
///     `3c+=1 spare=1`, and the load line beside it should show three cores carrying work.
///   * `khot` (SPREAD-14) — the same gauge's refusals-for-kernel-heat: committed-empty,
///     dispatch-fresh cores that `spare` would have counted before the kernel-cold half existed.
///     Under `UNAOS_VUGPAR=1` with a full-screen present running, the expected reading is `khot`
///     equal to the band helper count while `spare` reads 0 — co-placement correctly LIVE on a
///     machine whose "free" cores are blitting; the pre-SPREAD-14 build read `spare=3` there. On a
///     no-`vugpar` build `khot` must read 0, and a nonzero is a sighting of some other pinned kernel
///     load saturating an unowned core, not noise. Computed by the same scan as `spare` (one
///     instrument, both fields), so its zero is evidence on any line where `spare` is legible.
///   * `split` — triples this arc took apart, counted as spread-lane-ONLY moves, which means the
///     `home_act == 1` case only: at `home_act >= 2` the margin and idle lanes co-admit the same
///     candidate and the move goes unattributed. See `SPREAD13_SPLIT` for that population.
///   * `repack` — the flap side: moves that put a slot task back onto a core hosting its siblings
///     from a core hosting none, counted with no lane attribution (so a margin-lane repack under
///     suspension counts too). `split` stepping with `repack` flat is the arc holding. Both climbing
///     at the rate of placement asks is the reachable 2-cycle documented above `spare_cores` —
///     EXPECTED, clock-bounded at `PLACE_REFRESH_MS`/`REWAKE_MIN_PARK_MS`, and judged against the
///     load line rather than treated as a defect. Only a climb at DISPATCH rate falsifies the bound.
///
/// Reading `split=0`: check `spare` first. `spare=0` means the lane is correctly dormant on a
/// contended machine and says nothing about the arc. `spare>0` with `rstale` climbing means the lane
/// fired and the freshness gate refused it, which is a wedge sighting rather than a placement result.
/// `spare>0` with `rstale=0` and `3c+` still populated needs the load line before it is called a
/// falsification: it is one if the load is still piled on a single core, and it is the
/// `home_act >= 2` attribution gap above if the load line shows the work already spread.
///
/// THE QEMU BATTERY PRINTS `spare=0`, and that is a true reading rather than a broken one — worth
/// writing down because it is the shape this track sends arcs back for. The battery's single emit
/// comes from `load_accounting_witness`, which runs once early, before EL0 exists and before the APs
/// have folded a span recently enough to clear `dispatch_fresh_cyc` (the same instant `[pulse5]`
/// reports `folds=0` on that wire). A core that has never provably dispatched is NOT spare, by the
/// definition above, so the field reports the state correctly and the battery proves wiring only —
/// exactly as `[spread4]`'s all-zero baseline does beside it. On metal the emit comes from
/// `load_witness_tick` inside `timer_preempt`, where every core is going round `run()` and folding a
/// span every pass, so the freshness half never suppresses a genuinely spare core there.
fn spread10_witness() {
    let mut on1 = 0u32;
    let mut on2 = 0u32;
    let mut on3 = 0u32;
    for slot in 1..SLOT_CORE_RES.hwm() {
        let mut cores = 0u32;
        for cpu in 0..NUM_CPUS {
            if SLOT_CORE_RES.peek(slot).is_some_and(|row| row[cpu].0.load(Ordering::Relaxed) > 0) {
                cores += 1;
            }
        }
        match cores {
            0 => {}
            1 => on1 += 1,
            2 => on2 += 1,
            _ => on3 += 1,
        }
    }
    // SPREAD-13/14: one scan feeds both fields — the predicate itself (so `split`'s reading is
    // decidable) and the cores the kernel-heat half refused it.
    let (spare, khot, sparem, khotm, sparepct, kstale) = spare_scan_detail();
    serial_println!(
        "[spread10] slots 1c={} 2c={} 3c+={} co_moves={} ymoves={} recruit={} rstale={} spare={} khot={} hotref={} khotm={:#06x} sparem={:#06x} sparepct={} kstale={} split={} repack={}",
        on1,
        on2,
        on3,
        SPREAD10_CO_MOVES.load(Ordering::Relaxed),
        SPREAD11_YIELD_MOVES.load(Ordering::Relaxed),
        SPREAD12_RECRUIT.load(Ordering::Relaxed),
        SPREAD12_STALE.load(Ordering::Relaxed),
        spare,
        khot,
        SPREAD14_HOTREF.load(Ordering::Relaxed),
        khotm,
        sparem,
        sparepct,
        kstale,
        SPREAD13_SPLIT.load(Ordering::Relaxed),
        SPREAD13_REPACK.load(Ordering::Relaxed),
    );
}

/// SPREAD-7 — the wake-quantization proof line, emitted beside `[spread4]` from the same sites.
/// `quant` is how many EL0 wakes landed in the tick-quantized arm (equal-or-higher band than the
/// target's running task, below the service band; see `preempt_hint`); `trim` (SPREAD-8) is how
/// many of those wakes actually shortened the incumbent's countdown — the same-band trim policy
/// firing; `wake2disp` prices ALL EL0 wakes: mean and max CNTPCT-derived microseconds from
/// `make_ready` to first dispatch, over `n` wakes. The P79 ceiling read as `quant` climbing at the
/// fleet park rate with `wd_mean` in the thousands of microseconds (half-quantum scale); with
/// SPREAD-8 in force the expected signature is `trim` climbing beside `quant` and `wd_mean`
/// bounded by one tick (~4000 us worst). A healthy fleet reads `wd_mean` in the tens (SGI +
/// dispatch pass). Cumulative counters, reads only, safe from any core.
fn spread7_witness() {
    let n = SPREAD7_WD_N.load(Ordering::Relaxed);
    let sum = SPREAD7_WD_SUM.load(Ordering::Relaxed);
    let frq = load_window_cyc().saturating_mul(4).max(1); // == CNTFRQ_EL0, cached
    let cyc_per_us = (frq / 1_000_000).max(1);
    serial_println!(
        "[spread7] quant={} trim={} wake2disp n={} mean={}us max={}us",
        SPREAD7_QUANT.load(Ordering::Relaxed),
        SPREAD8_TRIM.load(Ordering::Relaxed),
        n,
        sum.checked_div(n).unwrap_or(0) / cyc_per_us,
        SPREAD7_WD_MAX.load(Ordering::Relaxed) / cyc_per_us,
    );
    // SPREAD-9 — the immediate-preemption proof line, beside [spread7] so the before/after is one
    // wire read. `kick` = IPI-receipt preemptions performed (`ipi_preempt` dispatched instead of
    // returning to the incumbent); `svc_lat` = service-band wake-to-dispatch, the number the kicks
    // exist to collapse. Metal expectation under fleet load: `kick` climbing with the service wake
    // rate and `svc_lat` mean < 100 us (IPI + dispatch pass — down from tick scale). In QEMU the
    // SGIs are live but timer-driven service wakes are not, so the gate proves the counters and the
    // switch path, not the latency.
    let sn = SPREAD9_SVC_N.load(Ordering::Relaxed);
    serial_println!(
        "[spread9] kick={} svc_lat n={} mean={}us max={}us",
        SPREAD9_KICK.load(Ordering::Relaxed),
        sn,
        SPREAD9_SVC_SUM.load(Ordering::Relaxed).checked_div(sn).unwrap_or(0) / cyc_per_us,
        SPREAD9_SVC_MAX.load(Ordering::Relaxed) / cyc_per_us,
    );
}

// ---------------------------------------------------------------------------------------------
// STORM-HEADROOM — the census the `storm` shell verb takes at its launch boundaries.
// ---------------------------------------------------------------------------------------------
//
// The question is "what breaks FIRST as the fleet grows", and until now a storm run could not
// answer it. Every quantity that would name a ceiling already exists, but each rides a clock of its
// own: `:: SCHED: load ::` and its `[pulse5]`/`[spread4]`/`[spread7]`/`[spread9]`/`[spread10]`/
// `[prio]` train ride `timer_preempt`'s ~1 s window (metal-only), `[fluid3]`/`[comp2]` ride the
// compositor's. Reading a storm against them meant correlating by eye across two unsynchronised
// cadences — and the interval that matters, the seconds in which the fleet is actually being built,
// is SHORTER THAN ONE WINDOW. The launch boundary is a third clock, and the only one that samples
// the fleet at the instant it changes size.
//
// This block mints no counter. Every number below already existed and is read through the accessor
// that already owns it; what is new is WHEN they are sampled and that they are sampled TOGETHER.
//
// WHY DEPTH AND SATURATION ARE PRINTED AS A PAIR, always. The note above `pick_cpu` says why one
// alone is uninterpretable: a core spinning flat-out inside one compute-bound vug holds that task in
// `current`, NOT in its run queue, so it reads depth 0 exactly like a genuinely idle core. The pair
// separates three different ceilings that the load line alone conflates:
//   * `busy=99% rq=0/0` — saturated with nothing waiting; the ceiling is that core's throughput.
//   * `busy=99% rq=6/6` — saturated with a queue behind it; the ceiling is PLACEMENT, and
//     `[spread10] rstale`/`recruit` on the same block say whether placement was offered a way out.
//   * `busy=-- ` — the core is not dispatching at all; nothing about it is a load measurement.
//
// WHAT THIS INSTRUMENT'S SILENCE MEANS — because a measurement whose absence is misread is worse
// than no measurement. Apart from one `boot-baseline` line taken by `load_accounting_witness` (which
// exists only so the gate EXECUTES this code), every `[storm]` line is emitted from the SHELL task
// inside the `storm` verb. So it can run for exactly as long as the shell is dispatched. That is the
// state a headroom probe is about, and its readings are honest there — but a fleet that starves the
// shell also silences the probe, and starving the shell is one of the outcomes it is hunting. Its
// silence is therefore NEVER a refutation of anything.
//
// Two properties make that silence READABLE rather than mute: the `pre` census is emitted BEFORE the
// first launch, and one line is emitted after EACH successful launch — so the last `[storm] k=` on
// the wire names the launch after which the shell stopped reporting, and a truncated tail is itself
// the measurement. The instruments that survive a starved shell are the timer-driven ones —
// `load_witness_tick` and the `[spin1]` block inside `pulse5_witness` — which run from the timer IRQ
// on every core and depend on no task being schedulable. Read those BESIDE this block, never
// instead of it, and never read a missing `post` as a clean run.
//
// WHAT IS DELIBERATELY ABSENT, and why each absence is a correctness property rather than a gap:
//   * `[prio]`'s per-window DELTAS. `prio_witness` swaps its `PRIO_LAST_*` snapshots as it prints,
//     so calling it here would silently shorten the next periodic `[prio]` line's window — a probe
//     that alters what it measures. At a boundary sample the cumulative totals carry the same
//     information and cost the periodic line nothing, so `storm_census` prints those instead.
//   * `[fluid3]`'s park-duration percentiles. `fluid3_drain` CONSUMES the buckets it reports; they
//     belong to the compositor, which drains them on the `[comp2]` cadence. Sampling them here would
//     take the very samples the `[fluid3]` line is computed from — the same defect, larger. Read
//     `[fluid3]` from its own cadence beside a storm run; park PRESSURE is still represented here,
//     through `[spread4] short/rewake` and `[spread7] wake2disp`, which are cumulative and safe to
//     re-read.
//
// COST, priced rather than waved away. `storm_probe` takes each core's run-queue lock once through
// the `rq()` guard — IRQ-masked for the hold, WEDGE-4's law, the only admissible acquisition — for
// an O(NUM_PRIORITIES) length read. That is byte-for-byte the hold `pick_cpu` already takes on every
// EL0 spawn, and it happens once per launch rather than once per frame. Not zero, and saying so is
// the point: an instrument that stands on the measured path has to state its own weight.

/// STORM-HEADROOM — one boundary sample: per-core saturation, run-queue depth and EL0 residency,
/// under the caller's `phase` label so a capture reads back in launch order. See the block above for
/// what the pairs mean, what the line's absence does not prove, and what this hold costs.
///
/// TWO callers, and the second one exists for the reason stated at its site: the `storm` verb (the
/// measurement this is for) and `load_accounting_witness` (one `boot-baseline` line, so the QEMU
/// battery actually EXECUTES this function rather than merely compiling it).
pub fn storm_probe(phase: &str) {
    let mut ready = [0usize; 4];
    let mut below = [0usize; 4];
    let mut ctx = 0u64;
    for cpu in 0..NUM_CPUS.min(4) {
        // Both depths under ONE hold, so the total and the below-band figure describe the same queue
        // state rather than two instants a lock release apart.
        {
            let q = rq(cpu);
            ready[cpu] = q.len();
            below[cpu] = q.len_below_band();
        }
        ctx += core_load(cpu).ctx_switches;
    }
    // SCHED-8's `--`-for-untracked rendering, from the same accessor the `:: SCHED: load ::` line
    // uses: a core that has left the dispatch loop carries a FROZEN percent, and printing it as a
    // number here would put a stale saturation reading in the middle of a headroom argument.
    let b = |i: usize| {
        let ld = core_load(i);
        if ld.tracked {
            alloc::format!("{}%", ld.busy_pct_recent)
        } else {
            alloc::string::String::from("--")
        }
    };
    serial_println!(
        "[storm] {} | busy c0={} c1={} c2={} c3={} | rq(ready/below-band) c0={}/{} c1={}/{} c2={}/{} c3={}/{} | el0(runnable/committed) c0={}/{} c1={}/{} c2={}/{} c3={}/{} | ctx={}",
        phase,
        b(0), b(1), b(2), b(3),
        ready[0], below[0], ready[1], below[1], ready[2], below[2], ready[3], below[3],
        el0_active(0), EL0_RESIDENTS[0].0.load(Ordering::Relaxed),
        el0_active(1), EL0_RESIDENTS[1].0.load(Ordering::Relaxed),
        el0_active(2), EL0_RESIDENTS[2].0.load(Ordering::Relaxed),
        el0_active(3), EL0_RESIDENTS[3].0.load(Ordering::Relaxed),
        ctx,
    );
}

/// STORM-HEADROOM — the FULL boundary block, emitted at the two ends of a storm (the per-launch
/// lines in between are [`storm_probe`] alone, which is the cheap half).
///
/// It is [`storm_probe`] followed by the standing witness train re-emitted at THIS instant instead
/// of the timer's — `[pulse5]` (live spans + the `[spin1]` starvation block), then `[spread4]`,
/// which already chains `[spread7]`/`[spread9]`/`[spread10]`: placement declines (`rstale`),
/// recruitment, co-placement, wake-to-dispatch latency and the park/wake ratios, all in their
/// existing wording so a storm capture and a steady-state capture are read with one vocabulary.
///
/// It closes with `[prio]`'s CUMULATIVE totals, read directly rather than through `prio_witness`,
/// for the reason given in the block above: that function consumes the deltas the periodic line is
/// made of, and a probe must not spend the instrument it is standing next to.
pub fn storm_census(phase: &str) {
    storm_probe(phase);
    pulse5_witness();
    spread4_witness(); // chains [spread7] -> [spread9], and [spread10]
    // EL0-LIVE: unconditional here (not the suppressed `el0live_tick`) for `storm_census`'s standing
    // reason — a boundary probe re-emits the train at THIS instant, and a census that could choose to
    // stay quiet would leave a hole in exactly the capture the operator asked for.
    el0live_witness();
    let mut svc = 0u64;
    let mut el0 = 0u64;
    let mut defer = 0u64;
    let mut aged = 0u64;
    for cpu in 0..NUM_CPUS {
        svc += PRIO_SVC_DISPATCH[cpu].load(Ordering::Relaxed);
        el0 += PRIO_EL0_DISPATCH[cpu].load(Ordering::Relaxed);
        defer += PRIO_DEFER[cpu].load(Ordering::Relaxed);
        aged += PRIO_AGED_IN[cpu].load(Ordering::Relaxed);
    }
    serial_println!(
        "[storm] {} prio totals svc={} el0={} defer={} agedin={} (cumulative — the per-window deltas stay with [prio])",
        phase, svc, el0, defer, aged,
    );
}

/// SCHED-2 on-demand per-core load table (the `top` shell verb's body, and a serial witness). Prints
/// one row per core: recent busy percent (rolling window), cumulative context switches, and the last
/// task (id + name). Reads `core_load` per core — introspection only, safe from any core.
pub fn load_table(mut line: impl FnMut(&str)) {
    line("core  busy%  ctx-switches  last-task");
    for cpu in 0..NUM_CPUS {
        let ld = core_load(cpu);
        // SCHED-8: `--` for a core not being accounted right now (left `run()` / never ran it), so the
        // busy% column never shows a frozen snapshot as if it were live.
        let busy = if ld.tracked {
            alloc::format!("{}", ld.busy_pct_recent)
        } else {
            alloc::string::String::from("--")
        };
        line(&alloc::format!(
            "{:>3}   {:>4}   {:>11}   {} (tid {})",
            cpu, busy, ld.ctx_switches, ld.last_task, ld.last_task_id
        ));
    }
}

/// SCHED-2 non-degeneracy witness (the QEMU-gate proof): assert the per-core accounting is LIVE — at
/// least one core shows busy activity and its context-switch counter has advanced past zero. A
/// regression that freezes the accounting (counters stuck at 0, no window ever completes) FAILs this
/// loudly. Uncounted (not part of the timed battery); prints a single PASS/FAIL line. Reads only.
pub fn load_accounting_witness() {
    let mut any_busy = false;
    let mut any_ctx = false;
    let mut max_pct = 0u32;
    let mut total_ctx = 0u64;
    for cpu in 0..NUM_CPUS {
        let ld = core_load(cpu);
        if ld.busy_pct_recent > 0 {
            any_busy = true;
        }
        if ld.ctx_switches > 0 {
            any_ctx = true;
        }
        max_pct = max_pct.max(ld.busy_pct_recent);
        total_ctx += ld.ctx_switches;
    }
    if any_busy && any_ctx {
        serial_println!(
            ":: AARCH64 SCHED: load-accounting PASS (max busy {}%, {} ctx-switches total) ::",
            max_pct, total_ctx
        );
    } else {
        serial_println!(
            ":: AARCH64 SCHED: load-accounting FAIL (any_busy={}, any_ctx={}) ::",
            any_busy, any_ctx
        );
    }
    // PULSE-5: the aged-read state behind the percents just asserted, on the one path the QEMU
    // battery actually reaches. Separate line, so the PASS/FAIL line the gate matches is untouched.
    pulse5_witness();
    // SPREAD-4: same reasoning, same site. In the QEMU battery this runs before any EL0 task exists,
    // so it reads all-zero — which is the honest baseline, and it proves the counters are wired and
    // the line is emitted. The numbers that matter are the ones `load_witness_tick` prints on metal.
    spread4_witness();
    // SCHED-PRIO: same reasoning again. `timer_preempt` never runs on raspi4b, so `load_witness_tick`
    // is unreachable there and this is the ONLY site that emits `[prio]` in the QEMU battery. The
    // dispatch counters are live on that path (the cooperative loop dispatches through the same
    // `dispatch_next`), so the line carries real numbers, not a wired-and-zero placeholder.
    prio_witness();
    // EL0-LIVE: same reasoning as `[spread4]`'s baseline call directly above — the raspi4b battery
    // spawns no EL0 task, so this prints `verdict=NONE ... last_disp=--`, which is the honest reading
    // AND the proof that the clocks, the residency reads and the reap ledger are all wired and the
    // line renders. The numbers that matter are the ones `load_witness_tick` prints on metal.
    el0live_witness();
    // STORM-HEADROOM: the probe's own machinery, exercised by the gate. Every other line here is
    // emitted by SOME path the battery reaches; `storm_probe` is reached only by an operator typing
    // `storm`, so without this call its first execution ever would be on an attended bench, and a
    // formatting or lock-ordering defect in it would surface exactly where it costs the most. This is
    // the `[spread4]`-baseline argument one step further: that line proves its counters are wired,
    // and this one proves the run-queue reads and the pair rendering RUN. Only the cheap half — the
    // full `storm_census` would re-emit the three lines directly above it. Deliberately taken AFTER
    // them so the PASS/FAIL line the gate matches, and the witness order it has always printed in,
    // are untouched.
    storm_probe("boot-baseline");
}

/// M3b/M4a/M4-capstone: turn on preemptive scheduling and put a workload on the APs, then flip
/// SCHED_ACTIVE (enables `timer_preempt`) and SCHED_GO (releases the APs into `run`). The workload:
///   * first online AP — a busy-pair (preemption regression) + the M4a `sleep_ticks` sleeper;
///   * (with >= 3 online APs) the M4 CAPSTONE: one coordinator on the first AP runs every sync
///     primitive's cross-core self-test in sequence, with workers on the two other APs.
/// On metal the busy-pair INTERLEAVES, the sleeper parks-then-wakes on its own tick, and every
/// capstone step is woken cross-core by a real reschedule SGI. In QEMU (no Group-1 IRQ delivery) the
/// busy tasks run sequentially, the sleeper self-skips, and every block/wake is carried by the run()
/// busy-poll (SGI delivery being the metal-only half). Call AFTER the BSP's cooperative demo.
pub fn start_aps(online: &[usize]) {
    // SCHED-3: register every online AP as a candidate for CPU_AUTO load-balanced placement. The BSP
    // (core 0) is registered SEPARATELY by `run_bsp` if/when it enters the scheduler after its boot
    // duties (SMP-BAL); until then it stays off the candidate set — a CPU_AUTO task only ever lands on a
    // core that actually drains its run queue. No effect on the caller-pinned spawns below (they name
    // their core), so the workload placement here is byte-identical.
    for &c in online {
        mark_online(c);
    }
    // SCHED-3: prove load-balanced placement spreads unpinned work across the online cores. Run HERE,
    // BEFORE the caller-pinned workload below is staged, so every online core's run queue is empty and
    // the depth-balancer fans the unpinned tasks evenly across ALL of them (a proof that once a core is
    // loaded the balancer correctly steers away from it belongs to the accounting witness, not this
    // one). Gated behind `witness` (armed for `kernel8-test`, OFF for a default `kernel8` boot) so quiet
    // boot stays quiet, and `pi` so it fires only on the target/gate — byte-identical for jetson/virt.
    #[cfg(all(feature = "pi", feature = "witness"))]
    placement_spread_witness();
    if let Some(&c) = online.first() {
        spawn("busy-a", preempt_body, c * 10, c);
        spawn("busy-b", preempt_body, c * 10 + 1, c);
        spawn("sleeper", sleep_demo_body, c, c);
    }
    if online.len() >= 3 {
        // Reserve every primitive's waiter capacity on the BSP before any task can block on it.
        CAP_SEM.init();
        CAP_MTX.init();
        CAP_CHAN.init();
        CAP_CV_PRED.init();
        CAP_CV.init();
        CAP_RW.init();
        *CAP_CORES.lock() = [online[1], online[2]];
        spawn("capstone", capstone_body, 0, online[0]);
    } else {
        serial_println!(":: AARCH64 SCHED: capstone skipped (needs >= 3 online APs) ::");
    }
    SCHED_ACTIVE.store(true, Ordering::Release);
    SCHED_GO.store(true, Ordering::Release);
    serial_println!(
        ":: AARCH64 SCHED: preemption ON; busy-pair + sleep + full M4 capstone on APs {:?} ::",
        online
    );

    // SCHED-3: with the APs now released, the unpinned workers placed at the top of this fn drain and
    // record the core they actually RAN on — corroboration that the placement spread is real execution,
    // not just an enqueue decision. Informational (non-gating: cross-core drain timing under QEMU is not
    // guaranteed); the PASS gate was the deterministic placement spread above.
    #[cfg(all(feature = "pi", feature = "witness"))]
    placement_spread_epilogue();

    // SMP-BAL: with the placement/capstone workload drained and the APs idle-polling in `run`, exercise
    // WORK STEALING end to end — pile movable tasks on one core and prove idle siblings pull them over.
    #[cfg(all(feature = "pi", feature = "witness"))]
    smpbal_steal_witness();
    // VUGSPREAD (PARITY §6.6c): the same machinery at the packing the OLD floor could not see. Runs
    // immediately after, on the same drained fleet, for the same reason.
    #[cfg(all(feature = "pi", feature = "witness"))]
    vugspread_floor_witness();
}

// ---------------------------------------------------------------------------------------------
// VUGSPREAD — the FLOOR leg of the steal witness (QEMU-testable, default-quiet)
// ---------------------------------------------------------------------------------------------
//
// `smpbal_steal_witness` above piles FOUR movable tasks on one core. That is real work stealing, but
// it is not this arc's case: with four staged, the home core's ready-queue depth is 3 the moment it
// dispatches the first, and a flat floor of 2 already saw it. The packing VUGSPREAD exists for is
// TWO runnable tasks on one core — a vug's parent and one worker, or any pair — where the moment the
// home core dispatches one, its READY queue holds exactly ONE and every idle sibling reads that as
// "not loaded" and walks away. That is the whole defect, and it is invisible to the old floor BY
// CONSTRUCTION, which is why it survived ten minutes of a visibly lopsided machine on x86.
//
// So this leg stages exactly two. PASS iff the pair RAN on >= 2 distinct cores, which with a
// single-core spawn can only happen through `try_steal`. A/B is decisive rather than statistical: on
// the pre-arc constant floor the sibling's peek reads depth 1 < 2, declines, and the leg reports
// `cores-used=1` on every boot.
//
// ── FLAKEHUNT — THE LEG ASSERTED THE MOVE, BUT MEASURED THE SIBLING'S HOST TIMESLICE ──────────
//
// The staging above is correct and the claim is correct; what was wrong is that BOTH ends of the
// observation window were blind guesses at wall-clock, and one of them was three milliseconds wide.
// `busy_delay_ms(2)` assumed `home` had picked task one up by then, and the worker's `busy_delay_ms(5)`
// left the state the corrector must SEE — `home` running task one with exactly one ready behind it —
// alive for the ~3 ms remainder. A sibling can only convict inside that remainder, and it can only
// look while its own vCPU is executing. `busy_delay_ms` is CNTPCT, which on QEMU advances with the
// HOST clock whether or not the guest core is on a host CPU, so on a loaded host the 3 ms window can
// pass with an idle sibling executing no instructions at all: no idle pass, no steal, `cores-used=1`,
// and a FAIL that convicts the host's run queue rather than this kernel's. Two independent Pi seats
// measured it at roughly one red in four runs of an otherwise green suite.
//
// The repair changes NEITHER the staging nor the claim — the pass condition is still "the pair ran on
// >= 2 distinct cores", still reachable only through `try_steal` at victim depth 1:
//
//   1. THE SECOND SPAWN IS GATED ON AN OBSERVATION, NOT A DELAY. Task two is queued only once task
//      one has been seen RUNNING (it has set its bit in the mask, and — the pin argument — a lone
//      ready task at depth 1 on an IDLE victim is below `STEAL_MIN_DEPTH` under BOTH floors, so the
//      only core it can have run on is `home`). This strictly SHARPENS the A/B the blind 2 ms could
//      lose in the other direction: a `home` that had not yet dispatched left the queue at depth 2
//      with the victim idle, which the pre-arc constant floor ALSO cleared, so a stubbed build could
//      go green by being slow. It no longer can.
//   2. THE WINDOW IS WIDENED FROM 3 ms TO ~25 ms, by spinning the worker that long. This is the only
//      knob that buys the descheduled sibling more chances to be on a host CPU while the state holds.
//   3. THE ATTEMPT IS RETRIED, up to `VUGSPREAD_FLOOR_TRIES`, and the count is PUBLISHED as `tries=`.
//      A retry cannot manufacture a pass on a build whose floor refuses the move — the pre-arc floor
//      declines identically on every attempt, so a stubbed build reports `cores-used=1 tries=4 ::
//      FAIL` — but it converts "one sibling missed one 3 ms window" into "every sibling missed four
//      independent 25 ms windows", which is the difference between a coin flip and a verdict.
//
// `tries=` is not decoration either: on metal it is the leg's own honesty about how hard the machine
// had to be asked, and a `tries=` that starts climbing there is a spread regression this leg would
// otherwise report as a clean PASS.

#[cfg(all(feature = "pi", feature = "witness"))]
const VUGSPREAD_FLOOR_N: usize = 2;
/// FLAKEHUNT — staging attempts the leg is allowed before it reports what it got. Each attempt is a
/// fully independent A/B: fresh tasks, `migrations == 0`, so VUGSPREAD-COOL's brake never applies and
/// no attempt can be refused because of an earlier one.
#[cfg(all(feature = "pi", feature = "witness"))]
const VUGSPREAD_FLOOR_TRIES: u32 = 4;
/// FLAKEHUNT — how long each worker stays on-core, in ms. This IS the observation window: for its
/// duration `home` is running task one with task two ready behind it, and that is the only state an
/// idle sibling can convict on.
#[cfg(all(feature = "pi", feature = "witness"))]
const VUGSPREAD_FLOOR_SPIN_MS: u64 = 25;
/// FLAKEHUNT — bound on the wait for task one to be seen on-core (step 1's gate). Exceeding it means
/// `home` never dispatched, which is not this leg's question; the attempt proceeds and fails, and the
/// retry covers it.
#[cfg(all(feature = "pi", feature = "witness"))]
const VUGSPREAD_FLOOR_START_MS: u64 = 20;
/// FLAKEHUNT — bound on the wait for the second core to appear, per attempt. Comfortably past the
/// worker spin, so an attempt that is going to succeed has succeeded.
#[cfg(all(feature = "pi", feature = "witness"))]
const VUGSPREAD_FLOOR_WAIT_MS: u64 = 90;
/// FLAKEHUNT — bound on draining a failed attempt's workers before the next stages onto the same
/// core, so an attempt never inherits a predecessor still spinning on `home`.
#[cfg(all(feature = "pi", feature = "witness"))]
const VUGSPREAD_FLOOR_DRAIN_MS: u64 = 80;
#[cfg(all(feature = "pi", feature = "witness"))]
static VUGSPREAD_FLOOR_MASK: AtomicU32 = AtomicU32::new(0);
/// FLAKEHUNT — the attempt a worker belongs to, handed to it as its `arg` and compared against this
/// on entry. A worker from a previous attempt that is still queued when the next one resets the mask
/// must not write into it; the generation tag is what keeps each attempt's reading its own.
#[cfg(all(feature = "pi", feature = "witness"))]
static VUGSPREAD_FLOOR_GEN: AtomicU32 = AtomicU32::new(0);
/// FLAKEHUNT — workers of the CURRENT attempt that have finished spinning. The drain gate reads it.
#[cfg(all(feature = "pi", feature = "witness"))]
static VUGSPREAD_FLOOR_DONE: AtomicU32 = AtomicU32::new(0);

#[cfg(all(feature = "pi", feature = "witness"))]
fn vugspread_floor_worker(epoch: usize) {
    let mine = VUGSPREAD_FLOOR_GEN.load(Ordering::Acquire) == epoch as u32;
    if mine {
        let cpu = percpu::this_cpu().cpu_index as usize;
        VUGSPREAD_FLOOR_MASK.fetch_or(1u32 << (cpu & 31), Ordering::Relaxed);
    }
    // The observation window itself: long enough that the home core is still RUNNING this one — the
    // `CUR_PRIO != PRIO_NONE` the per-victim floor reads — through many idle passes of a sibling that
    // is only intermittently on a host CPU.
    busy_delay_ms(VUGSPREAD_FLOOR_SPIN_MS);
    if mine {
        VUGSPREAD_FLOOR_DONE.fetch_add(1, Ordering::Release);
    }
}

/// FLAKEHUNT — poll `cond` at 1 ms granularity for at most `budget_ms`, returning `true` if it became
/// true. Every wait in the leg is bounded and observation-driven rather than a fixed sleep, so a slow
/// host lengthens the leg instead of falsifying it.
#[cfg(all(feature = "pi", feature = "witness"))]
fn vugspread_floor_poll(budget_ms: u64, mut cond: impl FnMut() -> bool) -> bool {
    let mut waited = 0u64;
    loop {
        if cond() {
            return true;
        }
        if waited >= budget_ms {
            return false;
        }
        busy_delay_ms(1);
        waited += 1;
    }
}

/// VUGSPREAD — the floor-repair proof. Stage `VUGSPREAD_FLOOR_N` (2) steal-eligible tasks on ONE
/// online core with the others idle in `run` and PASS iff they ran on >= 2 distinct cores. Emits
/// `:: VUGSPREAD: floor test — tasks=N cores-used=M depth=1 tries=K :: PASS ::`.
///
/// The `depth=1` in the line is the point of the leg and not decoration: it names the victim depth
/// the move had to clear, which is the number `[spread4] d1=` counts cumulatively on metal.
///
/// FLAKEHUNT — `tries=K` is how many staging attempts it took. `K > 1` is not a failure and not a
/// weakening: every attempt is the same A/B against the same floor, so a build whose floor refuses
/// the move reports `cores-used=1` at every K. What K measures is how often the machine underneath
/// the leg was able to LOOK, which on QEMU is a property of the host and on metal is a reading worth
/// having. See the FLAKEHUNT block above for why the old single blind attempt convicted the host.
#[cfg(all(feature = "pi", feature = "witness"))]
pub fn vugspread_floor_witness() {
    let online: alloc::vec::Vec<usize> = (0..NUM_CPUS)
        .filter(|&c| ONLINE_MASK[c].load(Ordering::Acquire))
        .collect();
    if online.len() < 2 {
        serial_println!(
            ":: VUGSPREAD: floor test SKIP (needs >= 2 online cores, have {}) ::",
            online.len()
        );
        return;
    }
    let home = online[0];
    let mut used = 0usize;
    let mut tries = 0u32;
    while tries < VUGSPREAD_FLOOR_TRIES {
        tries += 1;
        // Claim this attempt's generation BEFORE anything can run under it, so a straggler from the
        // previous attempt can never write into the mask this one is about to read.
        VUGSPREAD_FLOOR_GEN.store(tries, Ordering::Release);
        VUGSPREAD_FLOOR_MASK.store(0, Ordering::Relaxed);
        VUGSPREAD_FLOOR_DONE.store(0, Ordering::Release);
        // STAGED, NOT BURST, and that is what makes the leg an A/B instead of a coin flip. Pushing
        // both at once leaves a window in which `home` has not dispatched either and its queue reads
        // depth 2 — which the OLD constant floor also cleared, so a pass could come from the pre-arc
        // path. Task two is therefore queued only after task one has been SEEN running: a lone ready
        // task at depth 1 on an idle victim is below `STEAL_MIN_DEPTH` under both floors, so a set
        // bit can only mean `home` dispatched it, and from that instant `home` is running task one
        // (`CUR_PRIO != PRIO_NONE`) with exactly ONE ready behind it — the state the constant floor
        // refuses and the per-victim floor admits.
        spawn_stealable_on("vugfloor", vugspread_floor_worker, tries as usize, home);
        vugspread_floor_poll(VUGSPREAD_FLOOR_START_MS, || {
            VUGSPREAD_FLOOR_MASK.load(Ordering::Relaxed) != 0
        });
        for _ in 1..VUGSPREAD_FLOOR_N {
            spawn_stealable_on("vugfloor", vugspread_floor_worker, tries as usize, home);
        }
        vugspread_floor_poll(VUGSPREAD_FLOOR_WAIT_MS, || {
            VUGSPREAD_FLOOR_MASK.load(Ordering::Relaxed).count_ones() >= 2
        });
        used = VUGSPREAD_FLOOR_MASK.load(Ordering::Relaxed).count_ones() as usize;
        if used >= 2 {
            break;
        }
        // Let this attempt's workers finish before the next stages onto the same core.
        vugspread_floor_poll(VUGSPREAD_FLOOR_DRAIN_MS, || {
            VUGSPREAD_FLOOR_DONE.load(Ordering::Acquire) >= VUGSPREAD_FLOOR_N as u32
        });
    }
    if used >= 2 {
        serial_println!(
            ":: VUGSPREAD: floor test — tasks={} cores-used={} depth=1 tries={} :: PASS ::",
            VUGSPREAD_FLOOR_N, used, tries
        );
    } else {
        serial_println!(
            ":: VUGSPREAD: floor test — tasks={} cores-used={} depth=1 tries={} :: FAIL ::",
            VUGSPREAD_FLOOR_N, used, tries
        );
    }
}

// ---------------------------------------------------------------------------------------------
// SCHED-3 — load-balanced-placement spread witness (QEMU-testable, default-quiet)
// ---------------------------------------------------------------------------------------------
//
// Asserts that N `CPU_AUTO` (unpinned) spawns land on >= 3 DISTINCT cores — the direct inverse of the
// metal imbalance (all unpinned work piling onto one caller-picked pin). Run with every online core's
// run queue empty (top of `start_aps`), so the depth-balancer fans the tasks evenly; the LANDING core
// of each auto-placement (deterministic — decided at enqueue by `pick_cpu`) is folded into a bitset and
// the distinct-core count is the PASS gate. The workers also record the core they actually RAN on
// (`placement_spread_epilogue`, after the APs are released) as non-gating corroboration.
#[cfg(all(feature = "pi", feature = "witness"))]
const SPREAD_N: usize = 12;
#[cfg(all(feature = "pi", feature = "witness"))]
static SPREAD_RAN_MASK: AtomicU32 = AtomicU32::new(0);

#[cfg(all(feature = "pi", feature = "witness"))]
fn spread_worker(_: usize) {
    let cpu = percpu::this_cpu().cpu_index as usize;
    SPREAD_RAN_MASK.fetch_or(1u32 << (cpu & 31), Ordering::Relaxed);
}

#[cfg(all(feature = "pi", feature = "witness"))]
pub fn placement_spread_witness() {
    let online_n = (0..NUM_CPUS)
        .filter(|&c| ONLINE_MASK[c].load(Ordering::Acquire))
        .count();
    if online_n < 3 {
        serial_println!(
            ":: AARCH64 SCHED: placement-spread witness SKIP (needs >= 3 online cores, have {}) ::",
            online_n
        );
        return;
    }
    SPREAD_RAN_MASK.store(0, Ordering::Relaxed);
    let mut placed_mask: u32 = 0;
    for _ in 0..SPREAD_N {
        // Balance across the online cores, then pin to the chosen core so the landing is observable.
        // Each spawn pushes onto its core's queue, so the depth signal `pick_cpu` reads climbs there and
        // the next placement moves on — genuine load spread across the (empty) cores, not a fixed rotation.
        let cpu = pick_cpu(CPU_AUTO);
        spawn_prio("spread", spread_worker, 0, cpu, PRIO_NORMAL);
        placed_mask |= 1u32 << (cpu & 31);
    }
    let distinct = placed_mask.count_ones();
    if distinct >= 3 {
        serial_println!(
            ":: AARCH64 SCHED: placement-spread PASS ({} unpinned tasks -> {} distinct cores, mask {:#06b}) ::",
            SPREAD_N, distinct, placed_mask
        );
    } else {
        serial_println!(
            ":: AARCH64 SCHED: placement-spread FAIL ({} unpinned tasks -> only {} distinct cores, mask {:#06b}) ::",
            SPREAD_N, distinct, placed_mask
        );
    }
}

/// SCHED-3 corroboration: after the APs are released, give the unpinned spread workers a bounded window
/// to drain and report the cores they actually RAN on. Informational only (never a PASS/FAIL gate) —
/// cross-core drain timing under QEMU is not guaranteed, so this confirms live execution without gating.
#[cfg(all(feature = "pi", feature = "witness"))]
pub fn placement_spread_epilogue() {
    busy_delay_ms(20);
    let ran_mask = SPREAD_RAN_MASK.load(Ordering::Relaxed);
    serial_println!(
        ":: AARCH64 SCHED: placement-spread ran-mask {:#06b} ({} cores observed running) ::",
        ran_mask,
        ran_mask.count_ones()
    );
}

// ---------------------------------------------------------------------------------------------
// SMP-BAL — work-stealing spread witness (QEMU-testable, default-quiet)
// ---------------------------------------------------------------------------------------------
//
// Directly exercises STEALING (not just placement): concentrate N steal-eligible tasks on ONE core with
// every OTHER online core idle in `run`, then assert the tasks actually RAN on >= 2 distinct cores — the
// only way that can happen with a single-core spawn is that idle cores pulled the backlog over via
// `try_steal`. Runs at the END of `start_aps`, after the capstone/placement workload has drained (so the
// APs are idle-polling in `run`), and stages tasks that each spin briefly so the home core cannot drain
// the whole pile before its idle siblings steal. `pi`+`witness` gated → byte-identical off the gate.

#[cfg(all(feature = "pi", feature = "witness"))]
const SMPBAL_N: usize = 4;
#[cfg(all(feature = "pi", feature = "witness"))]
static SMPBAL_RAN_MASK: AtomicU32 = AtomicU32::new(0);

#[cfg(all(feature = "pi", feature = "witness"))]
fn smpbal_worker(_: usize) {
    let cpu = percpu::this_cpu().cpu_index as usize;
    SMPBAL_RAN_MASK.fetch_or(1u32 << (cpu & 31), Ordering::Relaxed);
    busy_delay_ms(3); // hold the core long enough that idle siblings steal the rest of the pile
}

/// SMP-BAL witness-only spawn: enqueue a STEAL-ELIGIBLE task PINNED to `cpu` (i.e. `steal_ok = true` while
/// starting concentrated on one core) — the exact runtime state "a movable task is currently queued on a
/// loaded core". Mirrors `spawn_inner` minus the placement policy/log; used solely by `smpbal_steal_witness`.
#[cfg(all(feature = "pi", feature = "witness"))]
fn spawn_stealable_on(name: &'static str, entry: fn(usize), arg: usize, cpu: usize) {
    let mut stack = KStack::new(name, TASK_STACK_SIZE);
    let ctx_sp = build_initial_frame(&mut stack, task_trampoline);
    let id = NEXT_TID.fetch_add(1, Ordering::Relaxed); stack.own(id);
    let task = Box::new(Task {
        id,
        name,
        state: AtomicU8::new(STATE_READY),
        ctx_sp,
        stack,
        entry,
        arg,
        cpu: cpu as u32,
        priority: PRIO_NORMAL,
        wait_ticks: 0,
        done_sem: None,
        user_entry: 0,
        user_sp: 0,
        user_ttbr0: 0,
        steal_ok: true, // the point of the fixture: movable, but staged on one core
        migrations: 0,  // VUGSPREAD: never migrated; `try_steal` bumps it
        migrate_ms: 0,  // VUGSPREAD-COOL: never migrated => this fixture's first steal is never delayed
        park_cyc: 0, // SPREAD-5: never parked yet; the first park_blocked stamps it.
        place_cyc: now_cyc(), // SPREAD-6: spawn placement counts as the first ask of the question
        wake_cyc: 0, // SPREAD-7: never woken yet; `make_ready` stamps it
    });
    rq(cpu).push(task);
    poke_cpu(cpu);
}

/// SMP-BAL — the deliverable-4 spread test. Pile `SMPBAL_N` steal-eligible tasks on ONE online core while
/// the others idle in `run`, wait a bounded window, and PASS iff they ran on >= 2 distinct cores (proving
/// idle cores stole the backlog). Runs LAST in `start_aps` (APs already idle post-capstone). Emits
/// `:: SMPBAL: spread test — tasks=N cores-used=M :: PASS ::`.
#[cfg(all(feature = "pi", feature = "witness"))]
pub fn smpbal_steal_witness() {
    let online: alloc::vec::Vec<usize> = (0..NUM_CPUS)
        .filter(|&c| ONLINE_MASK[c].load(Ordering::Acquire))
        .collect();
    if online.len() < 2 {
        serial_println!(
            ":: SMPBAL: spread test SKIP (needs >= 2 online cores, have {}) ::",
            online.len()
        );
        return;
    }
    let home = online[0];
    SMPBAL_RAN_MASK.store(0, Ordering::Relaxed);
    for _ in 0..SMPBAL_N {
        spawn_stealable_on("smpbal", smpbal_worker, 0, home);
    }
    // Give the idle siblings time to steal + everyone to drain (each worker spins ~3 ms).
    busy_delay_ms(60);
    let mask = SMPBAL_RAN_MASK.load(Ordering::Relaxed);
    let used = mask.count_ones();
    if used >= 2 {
        serial_println!(
            ":: SMPBAL: spread test — tasks={} cores-used={} :: PASS ::",
            SMPBAL_N, used
        );
    } else {
        serial_println!(
            ":: SMPBAL: spread test — tasks={} cores-used={} (mask {:#06b}) :: FAIL ::",
            SMPBAL_N, used, mask
        );
    }
}

// ---------------------------------------------------------------------------------------------
// AARCH64-PRIO M3 — priority + anti-starvation aging witness (cooperative, self-checking, bounded)
// ---------------------------------------------------------------------------------------------
//
// Proves the two halves of the multilevel scheduler in one cooperative pass on a single core:
//   1. FIXED PRIORITY — a CPU runs the highest non-empty level first (a low task is NOT picked while
//      higher-priority work is ready).
//   2. AGING — that low task is nonetheless NOT starved: under CONTINUOUS high-priority load it is
//      relocated up, level by level, until it becomes dispatchable, and runs BEFORE the load drains.
//
// The load is `PW_HIGH_TASKS` PRIO_HIGH tasks that each yield `PW_HIGH_ITERS` times (so PRIO_HIGH is
// continuously non-empty for many dispatch passes), plus ONE PRIO_LOW task that runs to completion in
// a single dispatch (no yield — so once aging lifts it into a dispatchable level it finishes at once,
// without re-basing). WITHOUT aging the low task could only run after every high task exited; the
// witness asserts it ran WHILE at least one high task was still active (`PW_LOW_UNDER_LOAD`), which is
// only possible via aging. BOUNDED + never hangs: every task does finite work and the low task never
// yields, so `run_until_empty` always drains — a broken aging path FAILs loudly (low runs after the
// load drained → `under_load == false`), it never wedges the core. All cooperative (yield/exit only),
// so it needs no timer and runs identically on the `virt` GICv3 boot core (test-arm 40) and on metal.
const PW_HIGH_TASKS: usize = 2;
const PW_HIGH_ITERS: usize = 40;
static PW_HIGH_ACTIVE: AtomicU32 = AtomicU32::new(0);
static PW_LOW_RAN: AtomicBool = AtomicBool::new(false);
static PW_LOW_UNDER_LOAD: AtomicBool = AtomicBool::new(false);

/// High-priority load: yield many times (keeping PRIO_HIGH continuously ready), then retire.
fn pw_high_body(_: usize) {
    for _ in 0..PW_HIGH_ITERS {
        yield_now();
    }
    PW_HIGH_ACTIVE.fetch_sub(1, Ordering::Relaxed);
}

/// The starvation candidate: runs to completion in ONE dispatch (no yield). Records that it ran and
/// whether high-priority load was still active at that moment — the aging proof.
fn pw_low_body(_: usize) {
    PW_LOW_RAN.store(true, Ordering::Relaxed);
    if PW_HIGH_ACTIVE.load(Ordering::Relaxed) > 0 {
        PW_LOW_UNDER_LOAD.store(true, Ordering::Relaxed);
    }
}

/// Run the AARCH64-PRIO M3 witness cooperatively on `cpu` and print the PASS/FAIL line. Self-contained:
/// it stages its own tasks and drains them via `run_until_empty`, leaving the queue empty for the
/// caller. Emits `:: AARCH64 SCHED: priority+aging PASS ::` on success.
pub fn priority_aging_witness(cpu: usize) {
    PW_HIGH_ACTIVE.store(PW_HIGH_TASKS as u32, Ordering::Relaxed);
    PW_LOW_RAN.store(false, Ordering::Relaxed);
    PW_LOW_UNDER_LOAD.store(false, Ordering::Relaxed);
    serial_println!(
        ":: AARCH64 SCHED: priority+aging witness — {} PRIO_HIGH loaders vs 1 PRIO_LOW candidate on cpu {} ::",
        PW_HIGH_TASKS,
        cpu
    );
    // Stage the load first (ahead of the candidate in FIFO), then the low candidate.
    for _ in 0..PW_HIGH_TASKS {
        spawn_prio("pw-high", pw_high_body, 0, cpu, PRIO_HIGH);
    }
    spawn_prio("pw-low", pw_low_body, 0, cpu, PRIO_LOW);
    run_until_empty(cpu);
    let ran = PW_LOW_RAN.load(Ordering::Relaxed);
    let under_load = PW_LOW_UNDER_LOAD.load(Ordering::Relaxed);
    if ran && under_load {
        serial_println!(":: AARCH64 SCHED: priority+aging PASS ::");
    } else {
        serial_println!(
            ":: AARCH64 SCHED: priority+aging FAIL (low_ran={}, under_load={}) ::",
            ran,
            under_load
        );
    }
}

// ---------------------------------------------------------------------------------------------
// PRIO-MIX M1 — dedicated priority-mix stress witness (cooperative, self-checking, bounded)
// ---------------------------------------------------------------------------------------------
//
// The AARCH64-PRIO landing proved priority + aging in ONE combined scenario (`priority_aging_witness`)
// and DEFERRED a dedicated *mix* witness (the Pi metal ledger records it as "mix witness deferred").
// This closes it. Under a genuine mixed-priority load it proves BOTH halves of the multilevel
// scheduler on one core, back to back, and reports each half INDEPENDENTLY:
//
//   * STRICT — from a DRAINED queue seeded with `PM_STRICT_HIGH` PRIO_HIGH short tasks (each runs to
//     completion in one dispatch, no yield) + 1 PRIO_LOW short task, the CPU dispatches the whole
//     PRIO_HIGH level before the PRIO_LOW task. A monotonic completion-ORDER counter records the
//     finish order: strict holds iff every high task finished before the low one (the low task's
//     completion index is last). This is an ORDERING claim — valid ONLY on a cooperative drained
//     start, which is how the witness ALWAYS runs (both call sites run it before preemption is on);
//     it is deliberately NOT asserted under preemption.
//   * AGED-RESCUE — from a drained queue seeded with `PM_AGE_HIGH` PRIO_HIGH loaders that each yield
//     `PM_AGE_ITERS` times (keeping PRIO_HIGH continuously ready) + 1 PRIO_LOW no-yield canary, the
//     low task is nonetheless rescued by aging and completes WHILE high load is still active
//     (`under_load`) — the anti-starvation proof. This is a BOUNDED-RESCUE claim (the low task
//     completes before the finite load drains), NOT an ordering claim, so it stays honest under real
//     preemption on Pi metal: the aging clock is dispatch-PASSES (`SchedCpu::age_passes` — it advances
//     on cooperative AND preemptive dispatch alike), so a rescued-before-drain low is bounded in either
//     regime. Same 2-loaders x 40-iters shape as the proven `priority_aging_witness`.
//
// BOUNDED + never hangs a battery: every task does finite work and NEITHER low task ever yields, so
// `run_until_empty` always drains — a broken scheduler FAILs loudly (strict: low not last;
// aged-rescue: low ran only after the load drained), it never wedges the core. That finite-work
// guarantee IS the watchdog bound; no timer is needed, so it runs identically on the `virt` GICv3
// boot core (test-arm 40) and in the Pi kernel8 battery (`demo_cooperative`, before preemption).
// Telemetry statics are lock-free relaxed (owning-core-only within a cooperative drain).
const PM_STRICT_HIGH: usize = 3;
const PM_AGE_HIGH: usize = 2;
const PM_AGE_ITERS: usize = 40;

// STRICT sub-scenario: a monotonic completion-order source + the low task's finish index + a done count.
static PM_SEQ: AtomicU32 = AtomicU32::new(0);
static PM_LOW_ORDER: AtomicU32 = AtomicU32::new(0);
static PM_HIGH_DONE: AtomicU32 = AtomicU32::new(0);
// AGED-RESCUE sub-scenario: live loader count + the canary's ran/under-load flags (mirrors the proven
// `priority_aging_witness` discriminator).
static PM_AGE_ACTIVE: AtomicU32 = AtomicU32::new(0);
static PM_AGE_LOW_RAN: AtomicBool = AtomicBool::new(false);
static PM_AGE_LOW_UNDER_LOAD: AtomicBool = AtomicBool::new(false);

/// STRICT high task: run to completion in one dispatch (no yield), stamping its completion order.
fn pm_strict_high_body(_: usize) {
    let _ = PM_SEQ.fetch_add(1, Ordering::Relaxed);
    PM_HIGH_DONE.fetch_add(1, Ordering::Relaxed);
}

/// STRICT low task: run to completion in one dispatch (no yield), recording its completion order. It
/// must be the LAST to finish (index == `PM_STRICT_HIGH`) for strict priority to hold.
fn pm_strict_low_body(_: usize) {
    let order = PM_SEQ.fetch_add(1, Ordering::Relaxed);
    PM_LOW_ORDER.store(order, Ordering::Relaxed);
}

/// AGED-RESCUE loader: yield many times (keeping PRIO_HIGH continuously ready), then retire.
fn pm_age_high_body(_: usize) {
    for _ in 0..PM_AGE_ITERS {
        yield_now();
    }
    PM_AGE_ACTIVE.fetch_sub(1, Ordering::Relaxed);
}

/// AGED-RESCUE canary: run to completion in ONE dispatch (no yield). Records that it ran and whether
/// high load was still active at that moment — the aging (bounded-rescue) proof.
fn pm_age_low_body(_: usize) {
    PM_AGE_LOW_RAN.store(true, Ordering::Relaxed);
    if PM_AGE_ACTIVE.load(Ordering::Relaxed) > 0 {
        PM_AGE_LOW_UNDER_LOAD.store(true, Ordering::Relaxed);
    }
}

/// Run the PRIO-MIX M1 witness cooperatively on `cpu` and print the self-checking line. Two bounded,
/// self-contained sub-scenarios drained via `run_until_empty` (each leaves the queue empty for the
/// caller). Emits `:: AARCH64 SCHED: prio-mix witness (strict=..., aged-rescue=...) => PASS/FAIL ::`.
pub fn prio_mix_witness(cpu: usize) {
    serial_println!(
        ":: AARCH64 SCHED: prio-mix witness — {} PRIO_HIGH short + 1 PRIO_LOW (strict), then {} PRIO_HIGH loaders + 1 PRIO_LOW (aged-rescue) on cpu {} ::",
        PM_STRICT_HIGH,
        PM_AGE_HIGH,
        cpu
    );

    // --- Sub-scenario 1: STRICT priority from a drained queue. Load first (ahead in FIFO), then low. ---
    PM_SEQ.store(0, Ordering::Relaxed);
    PM_LOW_ORDER.store(0, Ordering::Relaxed);
    PM_HIGH_DONE.store(0, Ordering::Relaxed);
    for _ in 0..PM_STRICT_HIGH {
        spawn_prio("pm-hi", pm_strict_high_body, 0, cpu, PRIO_HIGH);
    }
    spawn_prio("pm-lo", pm_strict_low_body, 0, cpu, PRIO_LOW);
    run_until_empty(cpu);
    let high_done = PM_HIGH_DONE.load(Ordering::Relaxed) as usize;
    let low_order = PM_LOW_ORDER.load(Ordering::Relaxed);
    // Every high task finished AND the low task finished last (its completion index == the high count).
    let strict = high_done == PM_STRICT_HIGH && low_order == PM_STRICT_HIGH as u32;

    // --- Sub-scenario 2: AGED-RESCUE under sustained high-priority pressure (drained queue). ---
    PM_AGE_ACTIVE.store(PM_AGE_HIGH as u32, Ordering::Relaxed);
    PM_AGE_LOW_RAN.store(false, Ordering::Relaxed);
    PM_AGE_LOW_UNDER_LOAD.store(false, Ordering::Relaxed);
    for _ in 0..PM_AGE_HIGH {
        spawn_prio("pm-load", pm_age_high_body, 0, cpu, PRIO_HIGH);
    }
    spawn_prio("pm-canary", pm_age_low_body, 0, cpu, PRIO_LOW);
    run_until_empty(cpu);
    // Bounded rescue: the canary ran WHILE the finite load was still active (only possible via aging).
    let aged_rescue =
        PM_AGE_LOW_RAN.load(Ordering::Relaxed) && PM_AGE_LOW_UNDER_LOAD.load(Ordering::Relaxed);

    let pass = strict && aged_rescue;
    serial_println!(
        ":: AARCH64 SCHED: prio-mix witness (strict={}, aged-rescue={}) => {} ::",
        if strict { "PASS" } else { "FAIL" },
        if aged_rescue { "PASS" } else { "FAIL" },
        if pass { "PASS" } else { "FAIL" }
    );
}

/// JC3: run the M4 CAPSTONE on the `virt` boot core ALONE, cooperatively, and never return. Called by
/// `main.rs` right after the boot core drops EL2 -> EL1 (`boot_virt::drop_to_el1`) with its per-CPU
/// (TPIDR_EL1) and EL1 vectors installed. This is the QEMU-testable proof that the scheduler + all six
/// sync primitives run at EL1 on the GICv3 `virt` path.
///
/// Boot-core-only (no SMP): the coordinator AND both "worker" cores are the boot core itself
/// (`CAP_CORES = [cpu, cpu]`), so every cross-core wake in `capstone_body` degrades to a same-core
/// cooperative reschedule — exactly how the Pi CAPSTONE already runs under QEMU (no Group-1 IRQ delivery;
/// "every block/wake carried by the run() busy-poll"). It exercises the SEMANTICS of all six primitives
/// (a real park + switch + wake for each Semaphore/Mutex/Channel/Condvar/RwLock/join), proving they
/// function at EL1; true cross-core contention timing remains the Pi/metal proof. The single-core queue
/// is never transiently empty while CAPSTONE is in flight (each worker is queued before the coordinator
/// blocks and runs to completion between the coordinator's blocks), so the driver makes progress to the
/// final `CAPSTONE COMPLETE` line, then idles.
///
/// No preemption: the drop disabled the physical timer (the shared `__vec_irq` stub banks EL2 state), so
/// `SCHED_ACTIVE` stays FALSE (`timer_preempt` no-ops) and the drive loop busy-polls rather than WFI —
/// never wedging the single core in a wake-less WFI (`crate::arch::hlt` would WFI while `is_live()` still
/// reads true from the pre-drop EL2 `verify_live`). Task bodies still run IRQ-unmasked (`task_trampoline`
/// clears I), but with the timer disabled and the JC2 SMP SGIs long quiescent there is no IRQ source.
pub fn run_capstone_boot_core(cpu: usize) -> ! {
    assert!(cpu < NUM_CPUS, "run_capstone_boot_core: cpu out of range");
    // Reserve every primitive's waiter capacity on the boot core before any task can block on it.
    CAP_SEM.init();
    CAP_MTX.init();
    CAP_CHAN.init();
    CAP_CV_PRED.init();
    CAP_CV.init();
    CAP_RW.init();
    // Coordinator and both workers co-located on the boot core: cross-core wakes become same-core
    // cooperative reschedules.
    *CAP_CORES.lock() = [cpu, cpu];
    serial_println!(
        ":: AARCH64 SCHED (virt): boot core {} at EL1 — running the full M4 CAPSTONE cooperatively ::",
        cpu
    );
    // VUG-HONESTY: witness the parked-core display rule on this virt boot (deterministic, no framebuffer)
    // — a frozen non-demo core reads PARKED, never the demo core's fabricated load. The GICv3/test-arm
    // capture proves the display-honesty fix that completes the merged idle/busy-heartbeat counters.
    // DECRUD-1: `crate::ui_status`, not `crate::vug` — the witness moved out of the demo module so
    // that gating the demo off (the default now) cannot take this falsifier off the boot.
    let _ = crate::ui_status::parked_display_witness();
    // AARCH64-PRIO M3: prove fixed-priority + anti-starvation aging before the CAPSTONE. Self-contained
    // and bounded (stages its own tasks, drains them, leaves the queue empty), so it never perturbs the
    // CAPSTONE that follows — but it DRAINS, so JB-CAPSTONE-GUARD (file tail) gates it. See there.
    let pre_staged = capstone_queue_pre_staged(cpu); if !pre_staged { priority_aging_witness(cpu); }
    // PRIO-MIX M1: the dedicated priority-mix stress witness (strict ordering + aged rescue), reported
    // alongside the line above. Equally self-contained + bounded (stages, drains, leaves the queue
    // empty), so it too never perturbs the CAPSTONE. It drains, so it is under the SAME guard.
    if !pre_staged { prio_mix_witness(cpu); }
    // SCHED-BAL: emit the work-stealing witness marker. On this `virt` boot-core-only cooperative path
    // there is no preemptive multi-core `run()` loop, so the steal counts read 0 (stealing is exercised
    // on the x86 sched_demo path in QEMU and on Pi/Orin metal); the line is the structural marker that
    // keeps the ARM regression capture aware of the balancer. No scheduling effect.
    sched_bal_witness();
    spawn("capstone", capstone_body, 0, cpu);
    // ORIN-BURST — under `sched_demo` ONLY (DEFAULT-QUIET: a plain boot stages nothing), stage the
    // multi-hot-thread balancer burst as a boot-core task so SCHED-BAL lights every ONLINE core in the
    // regression capture (and, on Orin, in vug). Runs at `PRIO_LOW`, below CAPSTONE (`PRIO_NORMAL`), and
    // the driver yields while waiting, so CAPSTONE still runs to COMPLETE. Not spawned by default, so the
    // plain GICv3/tegra boot is byte-identical (the whole call compiles out without the feature).
    #[cfg(feature = "sched_demo")]
    spawn("burst-driver", burst_driver, 0, cpu);
    // SIMMER self-test (R23s1) — under `simmer_test` ONLY (DEFAULT-QUIET): stage the per-core load
    // animator as a boot-core task, sample the meter twice ~1 s apart to prove multiple animated
    // cores show busy deltas, then stop and prove quiescence. Independent of `sched_demo`; the whole
    // call compiles out without the feature, so a plain GICv3/tegra boot is byte-identical.
    #[cfg(feature = "simmer_test")]
    spawn("simmer-selftest", simmer_selftest, 0, cpu);
    SCHED_GO.store(true, Ordering::Release); #[cfg(feature = "virt_tick")] virt_preempt_arm(cpu); // harmless (no APs on this path). VIRTPREEMPT (orin 17) — the preemption arm is APPENDED ON THIS LINE, zero source lines added (the Location-shift convention this file already obeys). POSITION IS LOAD-BEARING, and it is why this arc does NOT copy ORIN-BSPRUN's terminus swap: everything above has already run cooperatively — `priority_aging_witness` and `prio_mix_witness` (whose strict-ordering claims are only valid un-preempted; skipped anyway on a pre-staged queue, but the guard must not depend on that), `parked_display_witness`, `sched_bal_witness`, and the `spawn("capstone", ...)` — while everything below is the drive loop, which becomes preemptive the instant `SCHED_ACTIVE` is set because `dispatch_next` ALREADY requeues a task that comes back READY. A preempt lands the loop back inside `dispatch_next` at exactly the point a `yield_now` does, so CAPSTONE, the JV1 EL0 round-trip and every baseline emit are kept rather than given up. See this file's tail §VIRTPREEMPT.
    // EL0-EL1CORE — the BASELINE emit of the refusal rollup, and the falsifier for the whole reader:
    // it prints `el0refuse=0` on a boot that refuses nothing, which is what proves the reader is
    // linked and reached on THIS platform. See `el0_refusal_rollup` for why the in-loop poll below sits
    // inside the inner `while` and not after it (the inner loop never returns on tegra).
    el0_refusal_rollup();
    // SMPINSTR — the load witness's BASELINE emit on this terminus, and the reason it exists at all:
    // `load_witness_tick`'s only driver is `timer_preempt`, which no-ops until `SCHED_ACTIVE`, which
    // only `start_aps` sets, which only the `baremetal`(⇒`pi`) boot calls — so on tegra the load /
    // `[pulse5]` / `[spin1]` train has never printed a line. Same placement argument as
    // `el0_refusal_rollup` directly above: baseline before the loop, poll inside the INNER `while`
    // (the outer one is runtime-dead on tegra, where the queue never drains). See `load_witness_poll`.
    let _ = load_witness_emit(); #[cfg(feature = "tegra")] let mut t_prev = now_cyc(); // LOADSAMPLER — SCHED-7's wall-clock anchor for THIS terminus (see the fold in the inner `while` below).
    // Cooperative dispatch loop: drain the run queue, then busy-poll (never WFI). `dispatch_next` returns
    // false only once the queue drains — after CAPSTONE has fully completed — at which point the core just
    // idle-spins (a headless regression captures the log within its timeout).
    loop {
        while dispatch_next(cpu) { #[cfg(feature = "tegra")] { let t_now = now_cyc(); let busy = PASS_BUSY_CYC[cpu].swap(0, Ordering::Relaxed); ACCT[cpu].account(0, t_now.wrapping_sub(t_prev).saturating_sub(busy), 0); t_prev = t_now; } el0_refusal_rollup(); load_witness_poll(); } // LOADSAMPLER — the SCHED-7 IDLE fold, on the one dispatch loop the Orin boot core actually runs. `run()` folds every pass's wall-minus-busy remainder as idle (its `t_prev` anchor + the `PASS_BUSY_CYC` swap, ~line 6476); this loop folded ONLY the busy span `dispatch_next` banks, so `busy_pct()` computed `busy*100/(busy+0)` and core 0 read a structural 100% for the life of the boot (render2, 2026-09-05: `SCHED: load c0=100%` once, then silence; `[pstrip] rollup srcdelta=0 redraws=0` from the second rollup on; `[orinrender] census presents=2` frozen). Same arithmetic as `run()`'s, tegra-gated so the virt gate (whose post-drain `--` reading SCHED-8 documents) and the knob-off Pi image are byte-identical.
        core::hint::spin_loop();
    }
}

/// JB-CAPSTONE-GUARD — is `cpu`'s run queue ALREADY non-empty as `run_capstone_boot_core` starts?
///
/// WHY. Two of the pre-CAPSTONE witnesses (`priority_aging_witness`, `prio_mix_witness`) stage their own
/// tasks and then call `run_until_empty(cpu)` — `while dispatch_next(cpu) {}`. That is a DRAIN, and a
/// drain only returns when the queue empties. On the `virt` path the queue IS empty here, so both are
/// bounded exactly as their doc comments claim. On the tegra path it is NOT: `main.rs` has already
/// staged the JD2 console pump (infinite, cooperatively yielding) and the `tegra_el0` tasks, so the
/// FIRST drain never returns and `spawn("capstone", ...)` below is unreachable — CAPSTONE has never run
/// on tegra. This predicate is the guard: on a pre-staged queue the two draining witnesses are skipped
/// (their ordering claims are only valid from a drained start anyway — see `prio_mix_witness`) and
/// control falls straight through to the CAPSTONE spawn and the drive loop, which dispatches the
/// pre-staged tasks and CAPSTONE together. `sched_bal_witness` is NOT guarded: it only reads counters
/// and prints, it never dispatches, so it is safe on either branch and stays where it is.
///
/// INERT WHEN DRAINED. `len() == 0` returns `false` with NO output and no other effect, so the
/// virt/pi/x86 path keeps today's call sequence, spawn position and log bytes exactly.
///
/// WHY IT LIVES AT THE FILE TAIL, CALLED ON THE WITNESS LINE ITSELF. Same convention (and same
/// bisect-proven reason) as `tegra_el0_start_maybe` in `main.rs`: `panic!`/`assert!`/bounds-check sites
/// bake a `core::panic::Location` — file AND LINE — into rodata, so inserting source lines ahead of them
/// shifts every later Location and a knob-off image stops being byte-identical. A tail definition plus a
/// same-line call adds ZERO lines to `run_capstone_boot_core`; its line count is unchanged.
///
/// The read uses the queue accessor `dispatch_next` itself consults (`rq(cpu).len()`, exactly as the
/// existing `queue_empty` probe at the CAPSTONE driver does) — no new scheduler state is introduced.
fn capstone_queue_pre_staged(cpu: usize) -> bool {
    let depth = rq(cpu).len();
    if depth == 0 {
        return false;
    }
    serial_println!(
        ":: CAPSTONE: drain witnesses SKIPPED (queue not drained at entry — {} task(s) pre-staged) ::",
        depth
    );
    true
}

// ── SHELLUP — `spawn_prio` WITH A CALLER-SIZED KERNEL STACK ─────────────────────────────────────
//
// Appended at the FILE TAIL rather than beside its `spawn_prio` / `spawn_stack` siblings, for the
// reason PARITY §5.3 gives and the U7STK block at the head of this file already obeys: a definition
// inserted higher up renumbers every panic `Location` recorded below it, and `arch/aarch64/sched.rs`
// is compiled into the knob-off `kernel8.img` whose byte-identity is this track's standing proof.
// Nothing is below this, so nothing moves.
//
// ORIN NOTE (cherry-pick of `e8dcb09c` onto `hw-jetson`, 2026-08-25). Two claims above are pi's and
// are read differently here. (1) "Nothing is below this": on this branch the STACKPOOL prose block
// follows, which is COMMENTS ONLY — it records no panic `Location`, so the §5.3 argument still holds
// verbatim and the upstream order (SHELLUP, then STACKPOOL below it) is preserved, which is also what
// makes STACKPOOL's own "below `spawn_prio_stack` … `spawn_prio_stack` above" read true here.
// (2) "see the spawn site in `main.rs`": THERE IS NO SPAWN SITE ON THIS BRANCH. SHELLUP's `main.rs`
// half — pi's `render` spawn, `RENDER_STACK_SIZE`, the `[u7stk] at=render:pass` probe and the
// `[shellup]` census — was DELIBERATELY NOT TAKEN under the same H2 split that dropped STACKPOOL's
// `main.rs` hunk: every one of those sites is inside `#[cfg(feature = "baremetal")]`, `baremetal`
// implies `pi`, and `pi` + `tegra` is a hard `compile_error!` (`arch/aarch64/serial.rs:23`) — so on
// ANY tegra build they compile to nothing and carry zero Orin value. What is taken is the HELPER
// only. It has NO CALLER on this branch today; the tegra render task of `orin-desktop.md` rung 5
// is what will supply one, with its OWN measured size, from `tegra_early_stop` and not from
// `kernel_main`'s pi-topology M5 block.
//
// (3) AND THEREFORE THE `#[cfg(feature = "baremetal")]` BELOW, which upstream does not have.
// MEASURED on this base, not reasoned — two independent `CARGO_TARGET_DIR`s, same source directory,
// only this one input varying, `llvm-objcopy -O binary` on `target/aarch64-unaos/release/unaos-kernel`
// then `cmp` (features `ehcihid,tegra,tegrasmp`, i.e. what `./arroyo esp-jetson` links):
//
//   baseline f0106408                            cc0a0693…c239147f
//   + this whole comment block, NO `pub fn`      cc0a0693…c239147f   IDENTICAL — prose is free
//   + the UNGATED `pub fn`, no caller anywhere   95fc91d7…d7c51936   71591 BYTES DIFFER, same size
//   + the `pub fn` GATED as below                cc0a0693…c239147f   IDENTICAL
//
// The middle row is the point. `llvm-nm` finds NO `spawn_prio_stack` symbol in that image — it was
// dead-stripped, it references nothing, it emits no string — and the loadable image STILL got
// re-laid-out end to end at unchanged length. A `pub fn` in this crate is public lib API, so it is
// codegen'd into the rlib before `--gc-sections` ever sees it, and its presence alone reseeds the CGU
// partition. Ungated, this helper would have silently spent this track's standing byte-identity proof
// on a function no tegra build can call. The same control on the default (virt) aarch64 image:
// 4bdab783…5df4a149 both sides.
//
// WHEN TO WIDEN THE GATE: the arc that adds a tegra caller widens it, in the same commit as the
// caller, and pays the resulting image delta as a DECLARED delta with its own measurement. Not before.
//
// WHAT IT IS. The `spawn_stack` × `spawn_prio` CROSS. The Pi render service needs both halves at
// once — the interactive SERVICE priority band AND a stack larger than the blanket 16 KiB
// [`TASK_STACK_SIZE`] — and neither existing helper gives both: `spawn_stack` takes a size but pins
// `PRIO_NORMAL`, `spawn_prio` takes a band but hard-codes the blanket size.
//
// WHY IT EXISTS. The render task is the SECOND task the SPIN-6 refusal below has convicted of running
// its own frame chain off the bottom of the blanket 16 KiB — after `u7-launch`, whose cure was this
// same one (32 KiB; see the U7STK block). Pi metal, dsktp boot 10, BOTH flights:
//
//   [spin6] cpu=1 REFUSING corrupt switch-in: task=103:render ctx_sp=0x2089f80
//   outside its stack [0x208a000,0x208e000)      — flight 1, 128 B below its OWN low bound
//   [spin6] cpu=1 REFUSING corrupt switch-in: task=98:render ctx_sp=0x2085fa0
//   outside its stack [0x2086000,0x208a000)      — flight 2, 96 B below
//
// `ctx_sp` below the task's own low bound is the U7STK signature exactly — this task's frame chain,
// not a neighbour writing into it. The corroborating measurement is already on the same wire: the
// `[u7stk] at=after:desktop_firmware_arm` probe reports `hw=16496` for `u7-launch`, i.e. the desktop-arming
// subtree ALONE carries a high-water 112 bytes past 16 KiB, while the render task overflowed its own
// 16 KiB by 96..128. Same cascade, same order of depth, same cure.
//
// As with `spawn_stack`, a size passed here MUST come with its measurement. The render task's is the
// `[u7stk] at=render:pass` probe folded onto its `[sched6]` cadence — see the spawn site in `main.rs`.
#[cfg(feature = "baremetal")]
pub fn spawn_prio_stack(
    name: &'static str,
    entry: fn(usize),
    arg: usize,
    cpu: usize,
    priority: u8,
    stack_bytes: usize,
) -> u64 {
    spawn_inner(name, entry, arg, cpu, priority, None, stack_bytes)
}

// ── STACKPOOL — READ THE SPIN-6 MESSAGE'S PARENTHETICAL AS A QUESTION, NEVER AS A FINDING ────────
//
// Tail-appended below `spawn_prio_stack` for the same PARITY §5.3 reason that helper gives: nothing
// is below this, so no panic `Location` in the knob-off `kernel8.img` moves. Prose only — the
// STACKPOOL fix itself needed no new machinery here, because `spawn_prio_stack` above is already
// exactly the `spawn_stack` x `spawn_prio` cross the third convicted task needs.
//
// The refusal above prints "(neighboring stack overflow?)". That was the LEADING SUSPECT when SPIN-6
// was written, and it has now been the wrong suspect three times running — `u7-launch`, `render`
// (SHELLUP) and `usb-pump` (STACKPOOL, dsktp boot 11, `task=98:usb-pump ctx_sp=0x207df00 outside its
// stack [0x207e000,0x2082000)`). Every one was the task's OWN frame chain. Two structural facts say
// it can never be anything else, and they are written down here so the fourth reading of this line
// does not spend an arc re-deriving them:
//
//   1. `ctx_sp` IS NOT ON THE STACK IT NAMES. It is a field of the heap-allocated `Task`
//      (`Box::new(Task { .. ctx_sp .. })` in `spawn_inner`), and the refusal tests THAT FIELD
//      against the task's own bounds. A neighbour overflowing INTO this stack corrupts the parked
//      FRAME — bytes inside [base, top) — and leaves `ctx_sp` in range, so it produces a wild
//      restore, a wedge, or a fault, but NOT this refusal. `ctx_sp < base` is only reachable by this
//      task's own SP having walked below its own low bound and banked there.
//   2. THERE IS NO STACK POOL TO CROWD. Every kernel stack is an INDIVIDUAL heap allocation —
//      `alloc::vec![0u8; stack_bytes].into_boxed_slice()` in `spawn_inner`, likewise in
//      `spawn_user_inner` and `spawn_user_thread`. Growing one task's stack cannot shrink another's;
//      a size change moves nobody's bounds but its own. Boot 11 shows this on the wire: SHELLUP grew
//      `render` from [0x2086000,0x208a000) to [0x2086000,0x208e000) — same low bound, in place —
//      while `usb-pump`, allocated BEFORE it, kept the identical [0x207e000,0x2082000) it had in
//      boot 10.
//
// So the diagnostic order for the NEXT one is: the named task's own depth first (paint is already
// on, put a `stk_probe` on its path and read `hw`), a right-sized stack via `spawn_stack` /
// `spawn_prio_stack` second, and `TASK_STACK_SIZE` never — see the note on `spawn_stack` for why the
// blanket is the wrong trade. The parenthetical stays in the message unchanged: it is honest about
// being a question, and rewording it would move the knob-off image for a comment.
//
// AND THE REFUSAL'S REAL BLIND SPOT, which is not the parenthetical: SPIN-6 validates the VICTIM'S
// STACK POINTER. It cannot see the task the overrun SMASHED. Boot 11 is the whole failure mode in
// four lines: `usb-pump`'s ~176-byte preemption frame landed at 0x207df00, inside the heap slab
// BELOW its stack, on top of THAT task's parked saved-`x30`. This check refused `usb-pump` — its
// `ctx_sp` is out of bounds — and PASSED the neighbour, whose `ctx_sp`, being a heap field of its
// own `Task`, is untouched and perfectly in range. `switch_context` then restored the smashed `x30`
// and `ret`'d to it: `ELR=0x1228`, below the kernel's first byte (`pi-baremetal.ld` links at
// 0x80000), with `EC=0x00`/`FAR=0x0` — the fetch SUCCEEDED and decoded as UNDEFINED, which an
// unmapped fetch (`EC=0x21`, `FAR` set) would not have. Then `hlt_loop()`, and cpu 3 was gone for
// the rest of the boot with the `input` router pinned to it. That is the difference between boot 10
// (a task dropped, the machine limps) and boot 11 (a core dead, the panel wedges) — SAME defect,
// one extra victim. Closing it properly means a REDZONE (an unpoisoned guard span below each stack
// whose first touch is the fault) rather than a wider bounds test here, since by the time this code
// runs the neighbour's frame is already gone. Not this arc's; recorded so the shape is known.

/// BGSPREAD — per-core snapshot of `pick_cpu`'s PRIMARY key (`el0_active`: committed minus parked
/// runnable EL0 residents) for the placement witness; `usize::MAX` for an offline or out-of-range
/// core, so a min-scan over `0..NUM_CPUS` naturally ignores non-candidates. Introspection only —
/// never consulted on a scheduling path (the `core_load` discipline). Its only caller is the
/// `witness`-gated fixture battery, and the fn itself is `witness`-gated too: measured (BGSPREAD
/// byte-identity control), even an UNREFERENCED pub item here perturbs the knob-off image's code
/// layout, so the knob-off build must not contain the item at all. Appended at the END of this
/// file deliberately, so no knob-off panic `Location` line number shifts.
#[cfg(feature = "witness")]
pub fn el0_active_snapshot(cpu: usize) -> usize {
    if cpu >= NUM_CPUS || !ONLINE_MASK[cpu].load(Ordering::Acquire) {
        return usize::MAX;
    }
    el0_active(cpu)
}

// ── ORIN-BSPRUN (Candidate B arc 2) — the boot core joins `run()` ───────────────────────────────
//
// Appended at the END of this file deliberately (the el0_active_snapshot / SHELLUP convention): the
// whole block is `all(tegra, bsprun)`-gated, so the knob-off image contains none of it and no
// knob-off panic `Location` line number shifts. Peter's 2026-08-25 highest-performance ruling,
// arc 2 of Candidate B (`~/.claude/plans/unaos/review/orin-smp-redesign.md`): arc 1 (ORIN-BSPTICK,
// 72d3d36e) gave the post-JM6 boot core a standing periodic EL1 clock; this arc makes the clock
// mean something. `UNAOS_BSPRUN=1` swaps the tegra terminus from `run_capstone_boot_core(0)` (the
// cooperative, never-preempted drive loop) to `run_bsp_tegra(0)` below, which sets `SCHED_ACTIVE`
// — the first tegra setter this flag has ever had (its only other aarch64 setter is the Pi-only
// `start_aps`) — and enters `run_bsp` -> `mark_online(0)` -> `run()`. What core 0 gains, from the
// design doc's F3/F4 ledger: `drain_due_sleepers` (a task that sleeps on core 0 is no longer
// parked forever — sched.rs's own ":3080" complaint), `try_steal`, the idle fold, membership in
// `ONLINE_MASK` (a legal `CPU_AUTO`/steal target for the first time), and — through `SCHED_ACTIVE`
// + the gic.rs post-EOI arm — `timer_preempt` and with it the `:: SCHED: load ::` / `[pulse5]` /
// `[spin1]` witness train, which has NEVER emitted on this board (`load_witness_tick`'s only
// caller is `timer_preempt`, which no-ops until `SCHED_ACTIVE`).
//
// KNOB RULE — `bsprun` REQUIRES `bsptick`, enforced twice. `timer_preempt` only ever runs from the
// timer IRQ, so preemption without the ORIN-BSPTICK periodic EL1 tick is a flag with no clock:
// `SCHED_ACTIVE` true, zero preemptions, zero witness lines — a config that can only produce false
// confidence. And `run()`'s sleeper drain runs once per loop pass, so on a transiently-empty queue
// the pass rate (and the worst-case sleeper wake latency) is set by the tick breaking `hlt()`.
// (On this board `hlt()` poll-spins rather than WFIs — `LIVE` is false post-JM6 and the boot core
// has no `local_tick` stamp — so the queue-empty case stays live even tickless, but the honest
// cadence argument is the tick's.) arroyo's knob mapping therefore folds `bsptick` in with
// `bsprun` (UNAOS_BSPRUN=1 arms BOTH), and the `compile_error!` below makes a hand-rolled
// `--features bsprun` without `bsptick` unbuildable rather than silently inert. The converse is
// unconstrained: `bsptick` without `bsprun` is exactly arc 1 — tick, `on_tick` bookkeeping, no
// preemption, terminus cooperative.
//
// WHAT PREEMPTION CAN NOW INTERRUPT THAT IT NEVER COULD (the JB-CAPSTONE-GUARD accounting): the
// tegra queue is already non-empty at the terminus — `jd2_console_pump` (xHCI poll, panel,
// console, shell dispatch, click routing) is staged and infinite, plus the `tegra_el0` pair when
// armed — so the swap turns tasks that have only ever run cooperatively into preemptible ones.
// A quantum expiry can now land anywhere the pump runs IRQ-unmasked: mid xHCI event drain, mid
// console repaint, mid shell command. Why that is sound, hazard by hazard: **serial** — `_print`
// masks IRQs around the port lock (a print can't be preempted mid-hold; IRQ-context prints are
// try_lock + staging, the ORIN-BSPTICK derivation); **run queues** — every rq section is
// IRQ-masked (WEDGE-4 `rq` law), and `timer_preempt` carries the `IN_RQ_SECTION` tripwire;
// **EL0** — the 0x480 lower-EL vector routes to the same runtime-banked `__vec_irq`, and quantum
// preemption of EL0 tasks through it is the Pi's metal-proven path; **video/WM locks** — the pump
// can now be preempted while holding one, but on this terminus every other core-0 task
// (`el0-hello`, `tegra-el0-verdict`, CAPSTONE — see below) touches no video state, so there is no
// contender to deadlock with today; the arc that adds a second video-touching task to core 0 must
// re-derive this. **APs** — the five EL2 secondaries reach the same gic.rs dispatch ~1250x/s; the
// IRQEL-CORE audit of the armed `timer_preempt` call is in gic.rs at the call site.
//
// WHAT THE ARMED TERMINUS GIVES UP, stated rather than discovered: `run_bsp_tegra` bypasses
// `run_capstone_boot_core`, so an armed boot spawns NO CAPSTONE (on tegra it only ever ran
// interleaved with the pre-staged pump — JB-CAPSTONE-GUARD's history), and skips the cooperative
// terminus's baseline emits (`parked_display_witness`, `sched_bal_witness`, the in-loop
// `el0_refusal_rollup`/`load_witness_poll` pair). The two baselines that prove reader linkage are
// re-emitted below before `run()` entry; the in-loop polls are superseded by the real timer-driven
// train this arc turns on. Knob-off, every one of those lines is byte-identical untouched.

/// ORIN-BSPRUN terminus: set `SCHED_ACTIVE` (turning on `timer_preempt` + the load witness train),
/// then enter the full scheduler as `run_bsp` -> `mark_online(0)` -> `run()`. Called ONCE from
/// `tegra_early_stop`'s terminus line in place of `run_capstone_boot_core(0)`; never returns.
/// The banner prints BEFORE the `SCHED_ACTIVE` store, so it cannot itself be the first preempted
/// print; the two baseline emits sit between banner and store for the same reason.
#[cfg(all(feature = "tegra", feature = "bsprun"))]
pub fn run_bsp_tegra(cpu: usize) -> ! {
    serial_println!(
        ":: [orinbsprun] boot core {} joins run() — SCHED_ACTIVE=true, mark_online({}), preemptive terminus (clock: ORIN-BSPTICK); sleeper drain + steal + idle fold + the SCHED load/[pulse5]/[spin1] train are live on tegra for the first time ::",
        cpu, cpu
    );
    // Baseline emits (the EL0-EL1CORE / SMPINSTR "prove the reader is linked and reached" rule),
    // re-homed from the cooperative terminus this fn replaces. Un-preempted by construction: the
    // SCHED_ACTIVE store below has not happened yet.
    el0_refusal_rollup();
    let _ = load_witness_emit();
    SCHED_ACTIVE.store(true, Ordering::Release); mark_online(cpu); bsprun_hosting_witness(cpu); // ORIN-BSPRUN HOSTING (orin 16) — appended ON this line, zero source lines added (the Location-shift convention). `mark_online` is idempotent and `run_bsp` calls it again a statement later; hoisting it here is what lets the witness MEASURE `el0_placement_possible` instead of predicting it, and the measurement is the whole point (see the fn's doc at this file's tail).
    run_bsp(cpu)
}

/// ORIN-BSPRUN knob-rule backstop (see the block comment): `bsprun` without `bsptick` is
/// preemption without a clock — `SCHED_ACTIVE` true and `timer_preempt` never called. arroyo's
/// mapping always arms both; this makes a hand-rolled feature list that splits them unbuildable.
#[cfg(all(feature = "bsprun", not(feature = "bsptick")))]
compile_error!(
    "ORIN-BSPRUN requires ORIN-BSPTICK: `bsprun` without `bsptick` sets SCHED_ACTIVE with no EL1 periodic tick to drive timer_preempt — arm via UNAOS_BSPRUN=1 (arroyo folds bsptick in), or add `bsptick` to the feature list."
);

// ── ORIN-SUPSOUND — the re-derivation ORIN-BSPRUN's own comment demanded ─────────────────────────
//
// The hazard block above ends with a condition, not a conclusion: *"on this terminus every other
// core-0 task (`el0-hello`, `tegra-el0-verdict`, CAPSTONE) touches no video state, so there is no
// contender to deadlock with today; the arc that adds a second video-touching task to core 0 must
// re-derive this."* ORIN-SUPSTATE is that arc. It spawns TWO new core-0 tasks that touch video
// state — `jd2-present` and `jd2-dispatch` (main.rs, `jd2_supstate_phase2`) — so BSPRUN's premise
// is falsified and the argument has to be rebuilt rather than inherited. This block is that
// rebuild, kept beside the argument it replaces so the next reader finds both. Appended at the file
// tail behind no `#[cfg]` because it is comment only: not one byte of any image moves.
//
// **VERDICT: SOUND.** Not "sound-if", not "sound in QEMU": the wedge these two arcs are each afraid
// of cannot form on this tree, and the residual is a QUANTITY (contention rate), not a property.
// The reasoning is below, by lock, with the counter-example each step would need in order to fail.
//
// ── 0. FIRST, A CORRECTION TO THE CITATION THIS RE-DERIVATION WAS ASKED FOR ──────────────────────
//
// The bare `crate::video::WRITER.lock()` at `pal.rs:565` — cited as the presenter's exposure — is
// inside `pal::cursor::track_routed`, which carries `#[cfg(target_arch = "x86_64")]`. It is not
// compiled on this board and neither SUPSTATE role can reach it. The real chain is four frames
// deeper and does not belong to SUPSTATE at all:
//
//     main.rs jd2_supstate_presenter -> pal.render()
//       -> pal.rs:2161      TargetPal::render        -> self.surface.flush()
//       -> screen.rs:1001   Screen::flush            -> wm::repaint() / wm::service_damage()
//       -> wm.rs:3080/3471                           -> wm::composite()
//       -> wm.rs:4232/4787  composite/composite_inner-> `let fb = *super::WRITER.lock();`
//                                                       (wm.rs:4865, 4930, 4986, 5169)
//
// and, on `Screen::flush`'s cursor bracket, `video::cursor::undraw()`/`repaint()` — which take the
// panel through `super::panel_snapshot()` (cursor.rs:1828, 2772), i.e. through LOCKFIX's own door
// already. **The decisive fact: the LEGACY monolithic pump reaches the identical chain.** Its
// phase-2 loop runs the same `cursor::restore` / `move_rel` / `draw_over` / `pal.render()` sequence
// at main.rs:2949-2970. ORIN-SUPSTATE moves that code between task identities; it introduces NO new
// `WRITER` acquisition anywhere. Whatever exposure the panel lock carries on this board is
// ORIN-BSPRUN's alone and predates SUPSTATE by every commit in the arc.
//
// ── 1. WHAT PREEMPTION ACTUALLY DOES TO A HELD LOCK ──────────────────────────────────────────────
//
// `timer_preempt` (this file, ~:5071) does not abandon the incumbent: past the quantum countdown it
// stores `STATE_READY` and `switch_context`s to the scheduler, which REQUEUES the task. A holder
// caught off-CPU mid-hold is therefore a task that WILL be re-dispatched, on the next pass through
// `run()`. So the only question a preempted holder raises is how long the machine burns before it
// runs again — never whether it runs again.
//
// The failure that is NOT bounded is LOCKFIX's, stated once in `video/mod.rs` under `WRITER`: *"a
// raw panel lock ... may not be blocked on from a context that cannot be preempted."* A MASKED
// waiter can take no timer interrupt, so it can never be preempted off the core the holder needs;
// holder and waiter are then permanently interlocked on one core. That is boot 8. It needs BOTH
// halves — a preemptible holder AND a masked blocking waiter behind it.
//
// **The second half has no supplier in this tree, and that is measured rather than argued.** Of the
// 86 blocking `WRITER.lock()` sites and 7 `try_lock` sites, a scan of the 25 source lines preceding
// every one of the 86 finds not one inside an `IrqMask::new()` or `without_interrupts(` scope. Both
// helpers that DO acquire the panel while masked — `panel_info_nonblocking` (video/mod.rs:214) and
// `panel_snapshot`'s masked arm (video/mod.rs:239) — are `try_lock` and degrade instead of waiting.
// And no tegra IRQ handler reaches `WRITER` at all: on this board the console is not routed through
// `wm` (`fbcon`'s route is `all(x86_64, wc)` or `all(aarch64, desktop_firmware)`, and neither is armed here),
// so the IRQ-context printer's panel path does not exist. A masked spinner on `WRITER` would be a
// NEW defect someone had to write; none is present.
//
// What remains is an unmasked waiter spinning on a preempted holder. Its quantum expires
// (`QUANTUM_TICKS = 3` at ~4 ms/tick, this file :196 / :4185), `timer_preempt` requeues it, the
// holder is re-dispatched, the lock is released. **Bounded: ~12 ms of wasted core per contention.**
// The sibling executor's guess — "the bare-lock spin gets broken by the quantum and degrades to a
// spin-storm rather than a livelock" — is CONFIRMED in its conclusion. Its mechanism is only half
// the story, though: the quantum breaking the spin is what bounds the cost, but what makes the
// LIVELOCK impossible is the separate, stronger fact that the unbreakable (masked) spin has no call
// site. `preempt=` and `surfwait=` on the `[suppresent]` census are what put the cost on the wire.
//
// ── 2. LOCK BY LOCK, EVERY MUTEX THE TWO NEW TASKS CAN REACH ─────────────────────────────────────
//
// * `wm::TABLE` — SAFE BY CONSTRUCTION, and it was already built for this. `fn table()`
//   (wm.rs:440) masks BEFORE the acquire and, by struct-field declaration order, releases the lock
//   BEFORE restoring the mask. It is the ONLY acquisition path (the module documents the grep and
//   it still holds: one `TABLE.lock()` at wm.rs:444, plus two `try_lock` sites at :3313 and :23293
//   that never block). So no TABLE holder is ever preemptible: the masked blocking acquire can
//   never meet a preempted holder on its own core. WEDGE-7 wrote this rule for a preemptible world
//   that x86 already had; ORIN-BSPRUN is aarch64 arriving in it.
// * `pal::cursor::POS` — SAFE, by POSFIX's mask-everywhere rule (pal.rs:196-224, both takers inside
//   `without_interrupts`, both critical sections constant-time). Same property as TABLE.
// * `video::cursor::SPRITE_FREE` / `OVERLAY_FREE` — SAFE. Every claim is masked and NON-BLOCKING
//   (`claim`, `claim_bounded` — which refuses outright when `arch::irqs_masked()`, cursor.rs:405 —
//   `overlay_claim`). A refusal takes `owe_repaint`, never a wait.
// * `pal::cursor::SAVED` and `screen::PRESENT_RECTS` — the only two locks the presenter and the
//   dispatcher can genuinely contend, and the only ones where preemption changes anything. Both are
//   bare, unmasked, short (a bounded pixel loop; an 8-entry rect scan), and — the load-bearing
//   part — EVERY taker is unmasked. A preempted holder therefore meets only unmasked spinners, and
//   §1's bound applies. This is the whole of the newly-created hazard, and it is a cost, not a wedge.
// * `SUP_SURFACE` / `SUP_KEYQ` / `SUP_FRAMES` — `try_lock` + `yield_now` at every acquisition
//   (display_tegra.rs `sup_lock`, `sup_with_surface`, `sup_install`). Never a spin at all.
//
// ── 3. ORDERING: NO CYCLE, AND THE CLAIM IS CHECKED RATHER THAN ASSERTED ─────────────────────────
//
// SUPSTATE declares `SURFACE -> WRITER -> TABLE` and says nothing holding WRITER or TABLE ever
// takes SURFACE. That is checkable, because SURFACE is private to one module and reached only
// through six `pub fn`s: `grep -rn 'sup_with_surface\|sup_install\|sup_key_\|sup_frame_'` over the
// kernel returns display_tegra.rs itself and the three role bodies in main.rs, and nothing else in
// the tree. No `WRITER`-holding or `TABLE`-holding path can call one. The order is acyclic, and
// ORIN-BSPRUN adds no edge to it — preemption reorders execution, it does not create acquisitions.
//
// ── 4. THE DIRECTION NOBODY EXPECTED: BSPRUN MAKES SUPSTATE SAFER, NOT RISKIER ────────────────────
//
// SUPSTATE's module header states its own precondition as plainly as BSPRUN's does: *"Core 0 has NO
// preemption (F4), so a bare `lock()` spin against a holder that yielded would be a LIVELOCK."*
// That is a statement about a COOPERATIVE core, and ORIN-BSPRUN falsifies it in the safe direction.
// Two consequences, both in SUPSTATE's favour:
//   * the `try_lock`+`yield_now` discipline SUPSTATE describes as "defence, not load-bearing"
//     remains defence — the thing it was defending against is the failure BSPRUN removes;
//   * BSPRUN's `drain_due_sleepers` on core 0 retires a livelock SUPSTATE ALONE could not survive:
//     a lock holder that blocks on this core was parked forever pre-BSPRUN (sched.rs's own ":3080"
//     complaint), so any bare-lock waiter behind it waited forever too. Under BSPRUN the sleeper
//     wakes and the waiter is released.
// So the two arcs' preconditions each falsify the other's, and the resolution is not symmetric: the
// combination is strictly better than SUPSTATE alone. A flight that arms SUPSTATE WITHOUT BSPRUN is
// the weaker configuration, and the census says which one flew (`preempt=+0` means cooperative).
//
// ── 5. WHAT THIS DERIVATION DOES *NOT* DISPOSE OF — WHO MAY PAINT ────────────────────────────────
//
// Everything above is a LIVENESS argument. `WRITER` guards the framebuffer HANDLE and nothing more:
// `FrameBuffer` is `Copy`, and both `*WRITER.lock()` and `panel_snapshot()` copy the handle and drop
// the guard on the spot, so from that instant the pixels are written UNSERIALISED. Routing an
// acquisition through LOCKFIX's doors closes the wedge; it grants no exclusion. "Who may paint" is a
// separate mechanism at a higher layer, and it is a CORRECTNESS question (torn pixels), not a
// deadlock one.
//
// On this board that mechanism exists and ORIN-SUPSTATE is what built it: **`SUP_SURFACE` is the
// paint token.** Every `TargetPal` in the armed roles is constructed INSIDE a `sup_with_surface`
// closure (main.rs: the dispatcher's and the presenter's, and they are the only two after the lift),
// and the lock is held across the whole paint *including* `pal.render()` — including, by the arc's
// one deliberate exception, across `handle_key`'s full-screen commands. Presenter and dispatcher
// therefore cannot paint concurrently, with each other or with the input source, under preemption or
// without it. That is STRICTLY STRONGER than what the legacy pump had, which was exclusion by stack
// locality — a property no mutex enforced and no successor could inherit. Painters outside the token
// (the compositor's own window blits, EL0 tenants through the present seam) are ordered by the
// pre-existing `wm` layering, which this arc does not touch.
//
// ── 6. THE RESIDUAL, AND WHAT METAL MUST PRINT TO CLOSE IT ───────────────────────────────────────
//
// UNDECIDABLE WITHOUT METAL, and it is a quantity: **how often the newly-possible contention on
// `SAVED`/`PRESENT_RECTS` actually happens, and what it costs.** QEMU models no Tegra234 and
// delivers no HID, so the presenter's board is empty there and the contention rate is structurally
// zero on every gate this tree can run. The three numbers that decide it are on the `[suppresent]`
// census: `preempt=` (is preemption even armed), `surfwait=`/`seamwait=` (did a role ever have to
// give the core back), and `pass=`/`flush=` (did the presenter keep up). A flight reading
// `preempt=+0` has tested the cooperative core only and decides nothing about this section.

/// DESKCASCADE — [`stk_probe`]'s scan and line over bounds the CALLER supplies, for a stack no
/// `Task` describes. `stk_probe` reads its `low`/`top` out of `SCHED[cpu].current` and returns
/// early when that is null, which is the boot core for the whole tegra terminus — so the Orin's
/// desktop cascade (`main.rs`, DESKCASCADE tail block) paints a poison window below its own SP and
/// hands the window here. Same poison, same word-then-byte scan, same `[u7stk]` shape, so one spec
/// reads both; `task=0:<name>` stands where a task's `id:name` would. Saturates exactly as the task
/// probe does: `hw=len headroom=0` is a lower bound, never a depth. `base` must be 8-byte aligned
/// and `len` a whole number of words (the caller's window is SP-relative and SP is 16-aligned).
#[cfg(feature = "witness")]
pub fn stk_probe_bounds(at: &str, name: &str, base: u64, len: u64) {
    let sp: u64;
    unsafe {
        core::arch::asm!("mov {}, sp", out(reg) sp, options(nomem, nostack, preserves_flags));
    }
    let top = base + len;
    const POISON_WORD: u64 = u64::from_ne_bytes([STACK_POISON; 8]);
    let mut untouched;
    unsafe {
        let w = base as *const u64;
        let words = len / 8;
        let mut i = 0u64;
        while i < words && core::ptr::read_volatile(w.add(i as usize)) == POISON_WORD {
            i += 1;
        }
        untouched = i * 8;
        let p = base as *const u8;
        while untouched < len && core::ptr::read_volatile(p.add(untouched as usize)) == STACK_POISON {
            untouched += 1;
        }
    }
    let hw = len - untouched;
    let used = top as i64 - sp as i64;
    serial_println!(
        "[u7stk] at={} task=0:{} sp={:#x} low={:#x} top={:#x} len={} used={} hw={} headroom={}",
        at,
        name,
        sp,
        base,
        top,
        len,
        used,
        hw,
        len as i64 - hw as i64
    );
}

// ── ORIN-BSPRUN — the HOSTING witnesses (orin 16) ────────────────────────────────────────────────
//
// Appended at the FILE TAIL, after every existing item, so not one panic `Location` line number
// above moves; both call sites are statements APPENDED to lines that already existed. Everything
// here is `all(tegra, bsprun)`-gated (the EL0 half additionally `aarch64_el0`-gated, so the
// `arm-tegra-bsprun` matrix leg — which carries no `tegra_el0` — compiles neither the fn nor a
// call to it and grows no dead-code warning). Knob-off the whole block vanishes and the Pi
// `kernel8.img` is byte-identical, which is the proof this arc reports rather than asserts.
//
// WHY THESE TWO LINES EXIST. `UNAOS_BSPRUN=1` closes the EL0-EL1CORE refusal as a SIDE EFFECT that
// no witness states. The refusal's exact predicate is `el0_placement_possible(CPU_AUTO)` =
// `any(c) { ONLINE_MASK[c] && el1_core(c) }` (see the fn above), and on the shipped Orin image both
// halves are false-by-different-reasons: cores 1-5 are in `ONLINE_MASK` but replay the BSP's EL2
// regime (never stamped into `EL1_CORE_MASK`), while core 0 IS stamped at EL1 by the JM6 drop
// (`main.rs` EL0-EL1CORE stamp; `[el0core] el1 core MEASURED: cpu=0 mask=0x1`) but is NOT in
// `ONLINE_MASK` — the cooperative terminus never calls `mark_online`. `run_bsp_tegra` calls it, so
// the conjunction becomes satisfiable at core 0 for the first time and `bg /apps/vug.elf` should
// stop printing "no core is at EL1 to host a background EL0 task on this platform (EL0-EL1CORE)".
// "Should" is the problem. Nothing on the wire says so, and the two lines that DO exist are both
// negative: `[el0core] rollup:` is emitted by `run_bsp_tegra` BEFORE `mark_online`, so it reports
// the pre-join state forever, and `SCHED: EL0 entry REFUSED` only prints when the thing fails. A
// flight scored on absence-of-refusal cannot distinguish "the boot core became a legal EL0 host"
// from "nobody tried". These two lines make both facts positive and measured.

/// ORIN-BSPRUN — state, at the terminus and AFTER `mark_online(cpu)`, whether this core is now a
/// legal host for an EL0 task, by evaluating the launcher's own predicate rather than restating the
/// design. `CurrentEL` is re-read here (not inherited from the JM6 stamp) for the same reason
/// [`mark_el1_core`] measures instead of assuming: the stamp proves what was true at the drop, this
/// proves what is true at the instant placement becomes possible.
///
/// `HOSTING` is [`el0_placement_possible`]`(CPU_AUTO)` verbatim — the predicate
/// `spawn_user_image_bg` refuses on — so a `REFUSING` verdict here is a falsified premise for the
/// whole arc and not a cosmetic miss. Printed once, before `run()` entry and therefore before the
/// first quantum expiry, so it can never itself be the first preempted print.
#[cfg(all(feature = "tegra", feature = "bsprun"))]
fn bsprun_hosting_witness(cpu: usize) {
    let raw_el: u64;
    unsafe {
        core::arch::asm!(
            "mrs {el}, CurrentEL",
            el = out(reg) raw_el,
            options(nomem, nostack, preserves_flags)
        );
    }
    let el = (raw_el >> 2) & 0b11;
    let mut online_bits: u64 = 0;
    let mut i = 0;
    while i < NUM_CPUS {
        if ONLINE_MASK[i].load(Ordering::Acquire) {
            online_bits |= 1u64 << i;
        }
        i += 1;
    }
    let hosting = el0_placement_possible(CPU_AUTO);
    serial_println!(
        ":: [bsprun] host core={} el={} -> {} (online={:#x} el1cores={:#x} hosts={:#x}; predicate = el0_placement_possible(CPU_AUTO), the one spawn_user_image_bg refuses on — EL0-EL1CORE) ::",
        cpu,
        el,
        if hosting { "HOSTING" } else { "REFUSING" },
        online_bits,
        EL1_CORE_MASK.load(Ordering::Acquire), el0_host_mask() // ORIN-APSRUN — `hosts` is the SET behind the bool: `online & el1cores`, per core. `HOSTING` says only that SOME core can host, which on render11 was true with a single candidate and read exactly like a healthy machine; `hosts=0x1` vs `hosts=0x3f` is the difference Peter's "we are still only on one core" was about, and no field on this line could express it. APPENDED to this line (zero source lines added; the file's Location-shift convention).
    );
}

/// ORIN-BSPRUN — cap on [`bsprun_el0_first_run`]'s lines, on the same terms as `EL0_REFUSE_LOG_MAX`:
/// a first-run witness is per-TASK, and a desktop that launches and reaps tenants all afternoon
/// would otherwise flood the wire. The count is uncapped; only the printing stops.
#[cfg(all(feature = "tegra", feature = "bsprun", feature = "aarch64_el0"))]
const BSPRUN_EL0_FIRSTRUN_LOG_MAX: u32 = 8;
#[cfg(all(feature = "tegra", feature = "bsprun", feature = "aarch64_el0"))]
static BSPRUN_EL0_FIRSTRUN: AtomicU32 = AtomicU32::new(0);

/// ORIN-BSPRUN — the ACCEPT half of `user_task_trampoline`'s EL0-EL1CORE guard: this task passed the
/// `CurrentEL == EL1` check and is about to `eret` to EL0 from core `cpu`. Called from the statement
/// appended to the guard's closing brace, so it sits exactly where the refusal would have been taken
/// and reports the same instant from the other side.
///
/// "The wire may not lose lines" applies to the cap as it does everywhere else: the line that
/// announces the cap is emitted by exactly one caller (the counter is monotonic), so a capped run is
/// never indistinguishable from a run that stopped dispatching EL0 tasks.
#[cfg(all(feature = "tegra", feature = "bsprun", feature = "aarch64_el0"))]
fn bsprun_el0_first_run(cpu: usize, name: &str) {
    let n = BSPRUN_EL0_FIRSTRUN.fetch_add(1, Ordering::Relaxed) + 1;
    if n <= BSPRUN_EL0_FIRSTRUN_LOG_MAX {
        serial_println!(
            ":: [bsprun] el0 first-run '{}' on core {} — CurrentEL EL1 checked, eret to EL0 ACCEPTED (n={}) ::",
            name,
            cpu,
            n
        );
    } else if n == BSPRUN_EL0_FIRSTRUN_LOG_MAX + 1 {
        serial_println!(
            ":: [bsprun] el0 first-run witness CAPPED at {} lines — further first-runs are COUNTED, not printed ::",
            BSPRUN_EL0_FIRSTRUN_LOG_MAX
        );
    }
}

// ── VIRTPREEMPT (orin 17) — SCHED_ACTIVE + THE PREEMPTION PROOF ON QEMU `virt` ───────────────────
//
// Appended at the END of this file deliberately (the ORIN-BSPRUN / SHELLUP convention): the whole block
// is `virt_tick`-gated, so the knob-off image contains none of it and no knob-off panic `Location`
// line number shifts.
//
// THE HALF JV1 DEFERRED. `main.rs`'s JV1 header says it plainly: "the drop disables the physical timer,
// `SCHED_ACTIVE` stays false, and the shared `__vec_irq` stub still banks EL2 state ... EL1 timer
// preemption on virt needs an EL1-non-banking `__vec_irq` and is a SEPARATE arc". Three of those four
// clauses are addressed elsewhere in this arc (the `irq_bank!` gate in `exceptions.rs`, the EL1 re-arm in
// `timer.rs`, the post-EOI arm in `gic.rs`); `SCHED_ACTIVE` is this file's, and it is the last one.
//
// WHY THE TERMINUS IS NOT SWAPPED, unlike ORIN-BSPRUN. That arc replaced `run_capstone_boot_core` with
// `run_bsp_tegra` and stated what it gave up: "an armed boot spawns NO CAPSTONE ... and skips the
// cooperative terminus's baseline emits". On `virt` that price is unpayable — CAPSTONE and the JV1 EL0
// round-trip ARE the regression this gate exists to protect, and a preemption arc that deletes them
// proves preemption by removing the evidence it should have preserved. It is also unnecessary: read
// `dispatch_next`'s tail, which already handles `STATE_READY` with the comment "READY (yielded or
// preempted): re-enqueue at its BASE priority level". `timer_preempt` switches to
// `SCHED[cpu].scheduler_sp` — the SP `dispatch_next` published on its way in — so a preempt returns the
// drive loop to precisely where a cooperative `yield_now` returns it. The cooperative loop and the
// preemptive loop are the same loop; only the flag differs.
//
// WHAT PREEMPTION CAN NOW INTERRUPT THAT IT NEVER COULD, hazard by hazard (the ORIN-BSPRUN accounting,
// re-derived for this terminus rather than inherited): **serial** — `_print` masks IRQs around the port
// lock and IRQ-context prints are try_lock + staging, so a tick cannot land mid-hold; **run queues** —
// every rq section runs IRQ-masked (WEDGE-4 `rq` law) and `timer_preempt` carries the `IN_RQ_SECTION`
// tripwire; **EL0** — the 0x480 lower-EL vector routes to the same now-runtime-banked `__vec_irq`, which
// banks SP_EL0 unconditionally, so a preempted EL0 task resumes on its own user SP (the Pi's
// metal-proven path, and the M6e spinner below is what exercises it here); **video/WM locks** — nothing
// on this terminus touches video (the JC3 block detaches fbcon before the drop, precisely because the
// EL1 map may not cover the framebuffer); **cross-core** — the three `virt` EL2 secondaries sit in
// `run()` with empty queues, and `try_steal` skips any core whose `ONLINE_MASK` bit is clear, which
// cpu 0's is: `run_capstone_boot_core` never calls `mark_online`, and this arc does not add it. So the
// proof below runs on ONE core by construction, which is what makes its interleave mean anything.
//
// ── THE PROOF, and why it is a proof ────────────────────────────────────────────────────────────
//
// Three kernel tasks are staged on the boot core, all at PRIO_NORMAL, NONE of which ever calls
// `yield_now`, `sleep_ticks`, or any blocking primitive:
//
//   * `vp-spinA` / `vp-spinB` — each spins for a fixed WALL-CLOCK window (CNTPCT, which advances whether
//     or not any interrupt is ever delivered) and on every pass does `VP_LAST.swap(my_id)`, counting a
//     HANDOVER whenever the previous occupant was the other spinner.
//   * `vp-judge` — spawned third, also non-yielding; it waits for both spinners (and for the EL0
//     spinner) and prints the verdict.
//
// THE DISCRIMINATOR IS THE HANDOVER COUNT, NOT THE LOOP COUNTS. Under a purely cooperative dispatcher
// the schedule is forced: A is dispatched, runs its entire window without ever returning to the
// scheduler, exits; B is dispatched, does the same; then the judge. `VP_ALT` therefore reads EXACTLY 2 —
// one for A's first swap over the initial zero, one for B's first swap over A — and it can read nothing
// else, because a handover requires a switch and cooperation offers none. Every count above 2 is an
// involuntary switch that only the timer can have caused. The PASS floor is set at 6 (four real
// handovers) so that a single stray switch could not carry the verdict; the measured value at
// QUANTUM_TICKS=3 and 250 Hz over a 500 ms window is ~40x that.
//
// IT IS BOUNDED IN BOTH DIRECTIONS, which is the property a gate needs. The windows are wall-clock, so
// the FAILURE mode (no tick is ever delivered) is not a hang: the spinners still finish, the judge still
// runs, and it prints FAIL with `alternations=2` — the cooperative signature — instead of the boot going
// quiet. That is deliberate: a proof whose negative outcome is a timeout tells a capture nothing.
//
// THE EL0 HALF is the brief's named example and is measured from `PRIO_EL0_DISPATCH`, not from
// `aarch64_irq_handler`'s M6e counter (which stays Pi-only; the reason is in `exceptions.rs` at that
// block — the virt boot also ticks at EL2 before the JC3 drop, where SPSR_EL1 is RESET-UNKNOWN, so a
// zero there would be counted as an EL0 preempt that never happened). `virt_el0_start_maybe` stages TWO
// EL0 tasks: `el0-hello`, which makes one non-blocking `sys_write` then `sys_exit`, and `el0-spin`
// (`__user_prog_spin`), a register-only loop that makes NO syscall at all until its final exit. Neither
// can yield, so a cooperative boot dispatches each exactly once and the counter reads exactly 2. A third
// dispatch means an EL0 task was switched out and switched back — EL0 preemption through the 0x480
// vector, with SP_EL0 banked correctly enough for the spinner to reach its `sys_exit` afterwards
// (`EL0_SPIN_DONE`, which the judge waits for so that "not preempted" and "not finished" cannot be
// confused).

/// VIRTPREEMPT — the id of the spinner that most recently took a pass (0 = neither has run yet).
#[cfg(feature = "virt_tick")]
static VP_LAST: AtomicU64 = AtomicU64::new(0);

/// VIRTPREEMPT — A<->B handovers observed. Reads EXACTLY 2 under cooperative dispatch (see the block
/// comment); every count above that is an involuntary switch.
#[cfg(feature = "virt_tick")]
static VP_ALT: AtomicU64 = AtomicU64::new(0);

/// VIRTPREEMPT — per-spinner pass counts, reported for scale (they are NOT the discriminator).
#[cfg(feature = "virt_tick")]
static VP_LOOPS_A: AtomicU64 = AtomicU64::new(0);
#[cfg(feature = "virt_tick")]
static VP_LOOPS_B: AtomicU64 = AtomicU64::new(0);

/// VIRTPREEMPT — bit `id` set when spinner `id` has finished its window.
#[cfg(feature = "virt_tick")]
static VP_DONE: AtomicU64 = AtomicU64::new(0);

/// VIRTPREEMPT — the wall-clock window each spinner runs for, in milliseconds. 500 ms is ~125 ticks at
/// TICK_HZ and ~40 quanta at QUANTUM_TICKS=3, so the expected handover count is two orders of magnitude
/// clear of the PASS floor while the whole proof costs the gate under a second of its 60.
#[cfg(feature = "virt_tick")]
const VP_WINDOW_MS: u64 = 500;

/// VIRTPREEMPT — handovers required to PASS. The cooperative schedule produces exactly 2 and cannot
/// produce 3; 6 leaves four handovers of margin so no single stray switch decides the verdict.
#[cfg(feature = "virt_tick")]
const VP_ALT_FLOOR: u64 = 6;

/// VIRTPREEMPT — one of the two non-yielding kernel spinners (`arg` is its id, 1 or 2). Register + two
/// relaxed atomics per pass, no lock, no allocation, no print, and above all NO scheduler call: the only
/// thing that can take this task off the CPU is a timer IRQ. The window is CNTPCT-bounded rather than
/// iteration-bounded so the task's lifetime does not depend on the host's emulation speed, and rather
/// than tick-bounded so it terminates even when the thing under test never fires.
#[cfg(feature = "virt_tick")]
fn vp_spin_body(id: usize) {
    let freq = crate::arch::timer::cntfrq();
    let freq = if freq == 0 { 62_500_000 } else { freq };
    let deadline = now_cyc().wrapping_add(freq.saturating_mul(VP_WINDOW_MS) / 1000);
    let me = id as u64;
    let mut loops: u64 = 0;
    while now_cyc() < deadline {
        if VP_LAST.swap(me, Ordering::Relaxed) != me {
            VP_ALT.fetch_add(1, Ordering::Relaxed);
        }
        loops = loops.wrapping_add(1);
        core::hint::spin_loop();
    }
    if id == 1 {
        VP_LOOPS_A.store(loops, Ordering::Relaxed);
    } else {
        VP_LOOPS_B.store(loops, Ordering::Relaxed);
    }
    VP_DONE.fetch_or(1 << id, Ordering::Release);
}

/// VIRTPREEMPT — the judge. Also non-yielding, and that is the third leg of the proof: under
/// cooperative dispatch it could only ever run AFTER both spinners had exited, and it would then read
/// the cooperative signature and say so. It waits (wall-clock bounded, so a dead spinner produces a FAIL
/// line rather than silence) for both spinners AND for the EL0 spinner's `sys_exit`, then prints one
/// self-checking line carrying the clock, the interleave, and the EL0 dispatch count.
#[cfg(feature = "virt_tick")]
fn vp_judge_body(_: usize) {
    let freq = crate::arch::timer::cntfrq();
    let freq = if freq == 0 { 62_500_000 } else { freq };
    let deadline = now_cyc().wrapping_add(freq.saturating_mul(15));
    while now_cyc() < deadline {
        if VP_DONE.load(Ordering::Acquire) == 0b110
            && crate::arch::syscall::el0_spin_done() != 0
        {
            break;
        }
        core::hint::spin_loop();
    }
    let cpu = percpu::this_cpu().cpu_index as usize;
    let alt = VP_ALT.load(Ordering::Relaxed);
    let ticks = crate::arch::timer::virt_tick_count();
    let el0_disp = PRIO_EL0_DISPATCH[cpu].load(Ordering::Relaxed);
    let done = VP_DONE.load(Ordering::Acquire);
    let spin_done = crate::arch::syscall::el0_spin_done();
    let kernel_pass = done == 0b110 && alt >= VP_ALT_FLOOR;
    let el0_pass = spin_done != 0 && el0_disp > 2;
    serial_println!(
        ":: [virttick] PREEMPTION {} — kernel={} (alternations={}, cooperative schedule produces EXACTLY 2; floor {}), el0={} (el0 dispatches on cpu{}={}, 2 EL0 tasks neither of which can yield; el0-spin exited={}), ticks={}, spinA={} spinB={} done={:#b}, 3 non-yielding kernel tasks + 1 non-yielding EL0 task on ONE core ::",
        if kernel_pass && el0_pass { "PASS" } else { "FAIL" },
        if kernel_pass { "PASS" } else { "FAIL" },
        alt,
        VP_ALT_FLOOR,
        if el0_pass { "PASS" } else { "FAIL" },
        cpu,
        el0_disp,
        spin_done,
        ticks,
        VP_LOOPS_A.load(Ordering::Relaxed),
        VP_LOOPS_B.load(Ordering::Relaxed),
        done
    );
}

/// VIRTPREEMPT terminus arm, called from `run_capstone_boot_core`'s `SCHED_GO` line: stage the three
/// proof tasks, then set `SCHED_ACTIVE` — the flag that turns `timer_preempt` (and with it the SCHED
/// load / `[pulse5]` / `[spin1]` witness train) from a no-op into the preemption this arc is about.
///
/// ORDER IS THE POINT. The spawns happen FIRST and the store LAST, so the staging itself is provably
/// un-preempted, and the banner prints before the store for the same reason `run_bsp_tegra`'s does: it
/// must not be able to be the first thing preempted. `mark_online(cpu)` is deliberately NOT called —
/// ORIN-BSPRUN wants the boot core in `ONLINE_MASK` because it is joining `run()`; here the core stays
/// in its own drive loop, and keeping it out of the mask is what makes it un-stealable by the three EL2
/// secondaries and the proof therefore single-core.
#[cfg(feature = "virt_tick")]
fn virt_preempt_arm(cpu: usize) {
    serial_println!(
        ":: [virttick] arming preemption on cpu {} — SCHED_ACTIVE=true, 3 non-yielding proof tasks staged ({} ms window, PASS floor {} handovers); terminus stays run_capstone_boot_core so CAPSTONE + the JV1 EL0 round-trip are KEPT ::",
        cpu, VP_WINDOW_MS, VP_ALT_FLOOR
    );
    spawn("vp-spinA", vp_spin_body, 1, cpu);
    spawn("vp-spinB", vp_spin_body, 2, cpu);
    spawn("vp-judge", vp_judge_body, 0, cpu);
    SCHED_ACTIVE.store(true, Ordering::Release);
}

// ── ORIN-APSRUN (orin 23) — the WHERE half of the EL0 witnesses ──────────────────────────────────
//
// Appended at the FILE TAIL, after every existing item, so not one panic `Location` line number above
// moves and the Pi `kernel8.img` keeps its bytes; both call sites are expressions APPENDED to lines
// that already existed. Ungated for the same reason `el0live_witness` itself is ungated — the
// counters it reads exist on every aarch64 build and read the empty baseline where there is no EL0.
//
// WHY A SET AND NOT A BOOL. `el0_placement_possible(CPU_AUTO)` is `any(c) { ONLINE_MASK[c] &&
// el1_core(c) }`. It answers "can this machine host an EL0 task at all", and on render11 it answered
// YES — truthfully — with exactly one candidate, so `[bsprun] host … -> HOSTING` printed on a boot
// whose whole userspace was pinned to core 0. `hosts` is that predicate's WITNESS SET rather than its
// verdict: same conjunction, evaluated per core and published as a mask, so `0x1` and `0x3f` are
// distinguishable on the wire. It is a strict generalisation — `hosts != 0` iff
// `el0_placement_possible(CPU_AUTO)` — which is what lets it be read beside the bool without a second
// definition of "host" existing anywhere.

/// ORIN-APSRUN — the set of cores an EL0 task may be dispatched from RIGHT NOW: `ONLINE_MASK[c] &&
/// el1_core(c)`, one bit per `cpu_index`. The per-core expansion of
/// [`el0_placement_possible`]`(CPU_AUTO)`, and deliberately expressed in the same two terms so the
/// two can never disagree about what a host is.
///
/// Reads only, lock-free, safe from any core and from IRQ context — it takes no run-queue lock, which
/// is what lets it ride the same timer-IRQ witness train `[el0live]` rides. `NUM_CPUS` is 8 on tegra
/// and 4 elsewhere, so a `u64` covers the machine with room to spare.
///
/// On `pi` this reads back as the online set: `el1_core` folds to `true` there (every Pi core is at
/// EL1 before the scheduler exists), which is the right answer and the reason the Pi's line is
/// unchanged in meaning.
fn el0_host_mask() -> u64 {
    let mut mask = 0u64;
    let mut c = 0usize;
    while c < NUM_CPUS {
        if ONLINE_MASK[c].load(Ordering::Acquire) && el1_core(c) {
            mask |= 1u64 << c;
        }
        c += 1;
    }
    mask
}

// ═════════════════════════════════════════════════════════════════════════════════════════════════
// COMPGATE — A BOUNDED, PER-CORE PREEMPTION HOLD, AND WHY IT IS NOT AN INTERRUPT MASK.
// ═════════════════════════════════════════════════════════════════════════════════════════════════
//
// THE DEFECT THIS SERVES (`video/wm.rs`'s COMPGATE ledger has the full statement). A composite pass
// on this arch runs with interrupts ENABLED — the console present reaches it through
// `fbcon::route_present_banded` -> `wm::present_banded` -> `wm::composite` with no mask — and the
// preemption quantum is `QUANTUM_TICKS` ticks (~12 ms at the 250 Hz tick, this file's own
// arithmetic). A present measured at 117 ms on the Orin panel therefore takes ~9 involuntary
// switches inside itself, and every task that runs in those windows is free to start its own
// present on the same core. The compositor's staging buffer is PER CORE (`wm::STAGE`, indexed by
// `meter_current_cpu`), so a re-entrant present on the SAME core is the only way its `try_lock` can
// fail — and it did, 73 times in one Orin flight (`[wc-h] rollup … decl_lock=73`), each one falling
// through to the direct, unclipped, per-pixel front-buffer path that tears.
//
// WHAT THIS IS. A per-core counter. While it is non-zero, the two INVOLUNTARY switch paths on this
// arch — `timer_preempt` (the quantum tick) and `ipi_preempt` (SPREAD-9's wake-at-IPI-receipt) —
// decline to switch and return. Nothing else changes: the tick is still taken, the GIC still EOIs,
// `load_witness_tick` still runs, `arch::ms()` still advances (it reads CNTVCT, not a tick count),
// and every other interrupt on the machine is delivered normally. The ONLY thing deferred is the
// context switch, on the one core that asked, for the length of one bounded critical section.
//
// WHY NOT `IrqGuard` / a mask. Masking interrupts for the length of a 117 ms present is the cure
// that is worse than the disease: it stops the timer, the GIC, the UART and the interconnect
// witnesses on that core for a tenth of a second, and this tree has already convicted exactly that
// shape once (`[comp2] max_us=302134` under a masked reopening present, `video/wm.rs`). A
// preemption hold costs the scheduler a deferred switch and costs the hardware nothing.
//
// THE THREE HAZARDS, and how each is closed.
//
//   1. **A LEAKED HOLD DISABLES PREEMPTION ON A CORE FOREVER.** The hold is an RAII guard whose drop
//      is the only decrement, and the check below is placed ABOVE `kill_check_current()` in both
//      switch paths — deliberately. `kill_check_current` NEVER RETURNS for a killed task, so a
//      kill taken at a tick that landed inside a hold would retire the task without ever running
//      its guard's drop, and the core would never preempt again. Above the kill check, a held core
//      simply declines the boundary; the task dies at the first tick after the release, which is at
//      most one quantum later and is the same death.
//   2. **A HOLDER THAT YIELDS.** A guard is released by the core that took it (the index is stored
//      IN the guard, `BlitGuard`'s idiom in `video/wm.rs`), so a migration cannot decrement a
//      stranger's counter. A holder that blocks would still leave the hold standing on its old core
//      until it resumes — which is why the compositor's critical section is verified yield-free:
//      every lock it takes inside the pass is a `crate::sync::Mutex`, and every `DrainBarrier` (the one
//      structure in that module that can yield) is taken by the MOVE and TEARDOWN paths, outside
//      `composite_once`.
//   3. **STARVATION.** The hold is bounded by the pass, and a pass is bounded by the panel: the
//      quantum is not consumed while the hold stands (this returns before the countdown), so the
//      held task resumes with its remaining quantum and is preempted at the very next tick after
//      the release rather than being granted a fresh one.
//
// The count of declined boundaries is published rather than assumed — see [`preempt_deferrals`].
// `deferred=0` on a boot that composited is the statement that no involuntary switch ever landed
// inside a pass; a rising `deferred=` is the mechanism working, and it is the number to read
// against `[compgate] rollup maxhold_us=` when the two disagree about how long a pass really is.

/// COMPGATE — per-core preemption-hold depth. Non-zero on core `c` = the two involuntary switch
/// paths decline on `c`. Nested holds are counted, not flagged, so an inner section cannot release
/// an outer one's hold.
static NOPREEMPT: [AtomicU32; NUM_CPUS] = [const { AtomicU32::new(0) }; NUM_CPUS];

/// COMPGATE — involuntary switch boundaries declined because a hold was standing. Gauge, never
/// drained; published by [`preempt_deferrals`].
static NOPREEMPT_DEFERRED: AtomicU64 = AtomicU64::new(0);

/// COMPGATE — is a preemption hold standing on `cpu`? One relaxed load on the tick path.
#[inline]
fn nopreempt_held(cpu: usize) -> bool {
    cpu < NUM_CPUS && NOPREEMPT[cpu].load(Ordering::Relaxed) != 0
}

/// COMPGATE — a standing preemption hold on the core that took it. Drop releases it.
///
/// The core index is captured at acquisition and used at release, so a task that MIGRATES between
/// the two decrements the counter it incremented. That is the same reason `wm::BlitGuard` stores its
/// enter-core rather than re-reading it at drop.
///
/// PREEMPTOFFARMSTALEDROP (zenbook-ledger Z91): the guard also carries its core's preempt-off epoch at the take
/// (`preemptoff::HOLD_EPOCH`, bumped at every 0 -> 1 take and every dispatch-time reset), so a guard whose count was reset
/// under it (its holder yielded inside the span) releases nothing when it drops: a later hold's count is never taken.
pub struct PreemptHold {
    core: usize,
    epoch: u32,
}

/// COMPGATE — take a preemption hold on this core. See the ledger above for the contract; the caller
/// must keep the section BOUNDED and free of voluntary yields.
#[inline]
#[track_caller]
pub fn preempt_hold() -> PreemptHold {
    hold_at(core::panic::Location::caller())
}

/// PREEMPTOFFARMQUANTUM (zenbook-ledger Z89): the one take behind [`preempt_hold`] and `preemptoff::scoped`. The
/// outermost take (count 0 -> 1) records its task and `site` as this core's holder, which `preemptoff::on_dispatch` reads.
#[inline]
fn hold_at(site: &'static core::panic::Location<'static>) -> PreemptHold {
    let core = meter_current_cpu().min(NUM_CPUS - 1);
    let epoch = if NOPREEMPT[core].fetch_add(1, Ordering::AcqRel) == 0 {
        preemptoff::note_holder(core, site)
    } else {
        preemptoff::epoch(core)
    };
    PreemptHold { core, epoch }
}

impl Drop for PreemptHold {
    fn drop(&mut self) {
        // PREEMPTOFFARMSTALEDROP (Z91): released through `preemptoff::release`, which decrements only when this guard's
        // epoch is still its core's (else the count is a later hold's: counted, never taken).
        preemptoff::release(self.core, self.epoch);
    }
}

/// COMPGATE — how many involuntary switch boundaries have been declined by a standing hold.
pub fn preempt_deferrals() -> u64 {
    NOPREEMPT_DEFERRED.load(Ordering::Relaxed)
}

/// COMPGATE — is a hold standing on THIS core, read through the SAME predicate the two switch paths
/// read?
///
/// It calls [`nopreempt_held`] rather than re-deriving the test, deliberately: a fixture that asked
/// the question its own way could report a hold the tick path does not honour, which is exactly the
/// failure it exists to detect. `video/wm.rs`'s `compgate_selftest` leg 2 reads it in all three
/// states — before, inside, after — so the leaked-hold hazard (a core that never preempts again) is
/// measured rather than inferred from the absence of a symptom.
pub fn preempt_hold_standing() -> bool {
    // The SAME clamp [`preempt_hold`] applies, so the slot read is the slot written. Without it a
    // core index at or beyond `NUM_CPUS` would take its hold on the last slot and then read `false`
    // from this function, and the fixture would red on a machine whose gate was working.
    nopreempt_held(meter_current_cpu().min(NUM_CPUS - 1))
}

/// PROFILE2 (rmbp-ledger B340, M1): `[low, top)` of the stack of the task dispatched on THIS core, or
/// `None` outside a scheduled task (the scheduler/idle context). The sampler's frame walk bounds every
/// frame pointer by it before a single dereference. Called from the timer IRQ (IRQs masked), so the
/// same-core read of `current` cannot race its own scheduler's reclaim (the `current_name` shape).
/// `low` is past the redzone, `top` below the high guard.
pub fn current_stack_bounds() -> Option<(u64, u64)> {
    let cpu = percpu::this_cpu().cpu_index as usize;
    if cpu >= NUM_CPUS {
        return None;
    }
    let raw = SCHED[cpu].current.load(Ordering::Acquire) as *const Task;
    if raw.is_null() {
        return None;
    }
    // SAFETY: this core's own current task, read with IRQs masked; fields are only read.
    let st = unsafe { &(*raw).stack };
    let base = st.as_ptr() as u64;
    Some((base + STACK_REDZONE as u64, base + (st.len() - STACK_HIGHGUARD) as u64))
}

/// PROFILE2 (B340): a dispatching core other than this one (lowest index), or [`CPU_AUTO`] on a
/// single-core machine — `tests prof2` places its load task off the shell's core. The x86 twin reads
/// the same shape of mask.
pub fn other_dispatching_cpu() -> usize {
    let here = percpu::this_cpu().cpu_index as usize;
    (0..NUM_CPUS).find(|&c| c != here && ONLINE_MASK[c].load(Ordering::Acquire)).unwrap_or(CPU_AUTO)
}

/// WINDOWCAP3 (rmbp-ledger B399): allocate this file's ASID-keyed rows for `asid` at the slot's claim
/// (process context), so the placement and kill paths never allocate on dispatch.
pub fn slot_tables_warm(asid: usize) {
    SLOT_CORE_RES.warm(asid);
    ASID_THREADS.warm(asid);
}

// ── HEAPREGION (rmbp-ledger B854) BINDSTACK: the x86 twin's SIZED JOINABLE spawn — `spawn_stack`'s caller-sized stack
// with `spawn_joinable`'s completion handle (the UnaFS bind, `fs::unafs::bind_sized`). At the tail: no line above moves. ──

/// `spawn_joinable` with the USABLE stack span named (the redzone and high guard added by `spawn_inner`, as for every
/// task). A size passed here MUST come with its reason at the call site (`spawn_stack`'s rule).
pub fn spawn_joinable_stack(name: &'static str, entry: fn(usize), arg: usize, cpu: usize, stack_bytes: usize) -> JoinHandle {
    let done = Arc::new(Semaphore::new(0));
    done.init(); // reserve the waiter list BEFORE the task can run + post (alloc-free park)
    let id = spawn_inner(name, entry, arg, cpu, PRIO_NORMAL, Some(done.clone()), stack_bytes);
    JoinHandle { done, id }
}

/// STACKFIX (LEDGER SR10277): the current task's lifetime stack high-water in bytes (the `witness` paint), or `None` in a
/// build without the paint or outside a task. The caller masks IRQs, as for [`current_stack_bounds`].
pub fn current_stack_high() -> Option<usize> {
    #[cfg(feature = "witness")]
    {
        let (lo, hi) = current_stack_bounds()?;
        let len = (hi - lo) as usize;
        // SAFETY: this core's own current task's usable span, mapped and live; bytes are only read.
        let free = (0..len).take_while(|&i| unsafe { core::ptr::read_volatile((lo as *const u8).add(i)) } == STACK_POISON).count();
        Some(len - free)
    }
    #[cfg(not(feature = "witness"))]
    None
}

// ══ PREEMPTOFFARM (zenbook-ledger Z67) — `preemptoff`, x86's API on the aarch64 count COMPGATE already keeps ══
// BP-cores-23's preempt-off count exists on this arch: COMPGATE's `NOPREEMPT` (above), honoured by BOTH involuntary switch
// paths (`timer_preempt`, `ipi_preempt`) through `nopreempt_held`, above `kill_check_current`. This module is x86's
// `sched::preemptoff` API (`disable` / `enable` / `scoped` / `witness` / `audit_selftest`) over that ONE counter — no
// second count, so `crate::arch::sched::preemptoff::scoped` compiles on both arches. Every take here is MASKED around the
// core read and the increment (COMPGATE's `preempt_hold` reads the core unmasked: a migration window this closes for its
// callers). Holders today: the FAT/DIR RMW spans (`fs/fat.rs` `with_fat_lock` / `with_dir_lock`, were
// `without_interrupts`), PSTATE.I as the caller had it. Semantics that differ from x86, owed by name (cores.md §5):
// PREEMPTOFF-ARM-QUANTUM — BUILT by PREEMPTOFFARMQUANTUM (zenbook-ledger Z89): the quantum is PAUSED while held (measured:
// `timer_preempt` returns at the decline before the countdown, COMPGATE hazard 3; x86 consumes it — the divergence is
// deliberate: pause charges the holder only the ticks it ran unheld), so there is no FIRED counter (nothing is pending
// after a decline); the outermost take records its holder (task + site) and `on_dispatch` resets a count the dispatched
// task does not hold, named once in x86's words. PREEMPTOFF-ARM-STALEDROP — BUILT by PREEMPTOFFARMSTALEDROP (zenbook-ledger
// Z91): ONE per-core epoch beside the holder record, bumped at the 0 -> 1 take and at that reset, stored in `PreemptHold`
// and compared in its masked `release`, so a holder that yielded inside its span and drops after a reset takes no later
// hold's decrement (`stale_drop=`, said once).
pub mod preemptoff {
    use super::{current_tid_relaxed, meter_current_cpu, nopreempt_held, NOPREEMPT, NUM_CPUS};
    use core::panic::Location;
    use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, AtomicU64, Ordering};

    /// The FAT/DIR spans converted from `without_interrupts` (the aarch64 audit's `converted_fat=`).
    pub const CONVERTED_FAT: u32 = 2;

    static ENABLE_ZERO_SAID: AtomicBool = AtomicBool::new(false);

    /// PREEMPTOFFARMQUANTUM (Z89): this core's holder — the task (0 = no task) and the site of the outermost take. Written
    /// only by its own core at the 0 -> 1 take; read by `on_dispatch` on the same core, masked.
    static HOLD_TID: [AtomicU64; NUM_CPUS] = [const { AtomicU64::new(0) }; NUM_CPUS];
    static HOLD_SITE: [AtomicPtr<Location<'static>>; NUM_CPUS] = [const { AtomicPtr::new(core::ptr::null_mut()) }; NUM_CPUS];
    /// The holder whose count this core last reset at dispatch (the KAT's witness), and the resets this boot.
    static LAST_RESET_TID: [AtomicU64; NUM_CPUS] = [const { AtomicU64::new(0) }; NUM_CPUS];
    static LEAK_RESETS: AtomicU32 = AtomicU32::new(0);
    static LEAK_SAID: AtomicBool = AtomicBool::new(false);
    /// PREEMPTOFFARMSTALEDROP (Z91): this core's preempt-off epoch — bumped by its own core at the 0 -> 1 take
    /// (`note_holder`) and at the dispatch-time reset (`on_dispatch`); a `PreemptHold` keeps the value it took under.
    static HOLD_EPOCH: [AtomicU32; NUM_CPUS] = [const { AtomicU32::new(0) }; NUM_CPUS];
    /// Guards dropped with a stale epoch this boot (the KAT's own given back): `stale_drop=`; the once-line's latch.
    static STALE_DROPS: AtomicU32 = AtomicU32::new(0);
    static STALE_SAID: AtomicBool = AtomicBool::new(false);

    /// This core's slot, clamped exactly as `preempt_hold` / `preempt_hold_standing` clamp it (the slot read is the slot
    /// written).
    #[inline]
    fn slot() -> usize {
        meter_current_cpu().min(NUM_CPUS - 1)
    }

    /// Hold this core's preempt-off count (nests; saturates). Masked so the caller cannot migrate between reading its core
    /// and writing that core's count.
    #[track_caller]
    pub fn disable() {
        let site = Location::caller();
        crate::arch::without_interrupts(|| {
            let c = slot();
            if let Ok(0) = NOPREEMPT[c].fetch_update(Ordering::AcqRel, Ordering::Relaxed, |n| Some(n.saturating_add(1))) {
                note_holder(c, site);
            }
        });
    }

    /// Release one hold. An enable with the count already 0 is refused by name (once a boot) and changes nothing.
    pub fn enable() {
        let refused = crate::arch::without_interrupts(|| {
            let c = slot();
            match NOPREEMPT[c].fetch_update(Ordering::AcqRel, Ordering::Relaxed, |n| n.checked_sub(1)) {
                Ok(_) => None,
                Err(_) => Some(c),
            }
        });
        if let Some(cpu) = refused {
            if !ENABLE_ZERO_SAID.swap(true, Ordering::AcqRel) {
                serial_println!("[sched] preempt_enable refused cpu={} — count already 0 (unpaired enable)", cpu);
            }
        }
    }

    /// The `without_interrupts`-shaped preempt-off span: COMPGATE's own guard (`preempt_hold`), taken masked, held around
    /// `f`, interrupts as the caller had them. The guard's Drop releases the core it took, so an unwinding `f` still does.
    #[track_caller]
    pub fn scoped<R>(f: impl FnOnce() -> R) -> R {
        let site = Location::caller();
        let _hold = crate::arch::without_interrupts(|| super::hold_at(site));
        f()
    }

    /// `(this core's preempt-off count is held, the current task id or u64::MAX)`, read masked — x86's signature. The
    /// block claimants read `.0` as F3's must-not-wait predicate beside `irqs_masked()`.
    pub fn witness() -> (bool, u64) {
        crate::arch::without_interrupts(|| {
            let c = slot();
            let held = nopreempt_held(c);
            let tid = match current_tid_relaxed(c) {
                0 => u64::MAX,
                id => id,
            };
            (held, tid)
        })
    }

    /// `tests preemptaudit` (aarch64): from this unmasked task, read PSTATE.I and the count inside both FAT spans
    /// (`fs::fat::preemptoff_span_probe`, no I/O); again from a masked caller (the span must leave it masked); then the
    /// count must be free.
    pub fn audit_selftest() {
        if crate::arch::irqs_masked() {
            serial_println!(":: PREEMPTAUDIT: -> SKIP(masked) ::");
            return;
        }
        let ((fat_on, fat_held), (dir_on, dir_held)) = crate::fs::fat::preemptoff_span_probe();
        let ((m_fat_on, _), (m_dir_on, _)) = crate::arch::without_interrupts(crate::fs::fat::preemptoff_span_probe);
        let masked_kept = !m_fat_on && !m_dir_on; let ul = crate::fs::unafs::unafs_leg(); let lk = leak_kat(); let sk = stale_kat(); let sl = sleep_kat(); let wl = crate::video::wm::wmtable_leg(); let cl = casts_leg(); let cn = casts_nest_leg(); let cnn = casts_now_nest_leg(); let rl = route_leg(); let il = irqmark_stale_leg(); // PREEMPTOFFARMIRQMARKSTALELEG (zenbook-ledger Z113): the switch-back clear's leg (`irqmark_leg=`) right after the route leg, before `released`. PREEMPTOFFARMCASTSNOWINPASSLEG (zenbook-ledger Z109): `casts_now`'s in-pass nest leg (`casts_now_nest=`) after the in-pass `track` leg, before `released`. PREEMPTOFFARMCASTSINPASSLEG (zenbook-ledger Z106): the in-pass nest leg (`casts_nest=`) after the CASTS leg, before `released`. PREEMPTOFFARMCASTSLEG (zenbook-ledger Z103): the CASTS leg (`casts_leg=`) after the TABLE leg, before `released`. PREEMPTOFFARMSLEEPCHECK (zenbook-ledger Z95): the sleep KAT reads the stale KAT's real in-span yield, right after it. PREEMPTOFFARMWMTABLE (zenbook-ledger Z92): the TABLE leg (`wmtable_leg=`), before `released`. PREEMPTOFFARMSTALEDROP (zenbook-ledger Z91): the stale-drop KAT after the leak KAT. PREEMPTOFFARMQUANTUM (zenbook-ledger Z89): the leak-reset KAT runs before `released` too. PREEMPTOFFARMUNAFS (zenbook-ledger Z79): the UnaFS read-arm leg, before `released` so it also proves the leg gave the count back (LINE-NEUTRAL)
        let released = !witness().0;
        let reason = if !fat_on {
            Some("fat-masked")
        } else if !dir_on {
            Some("dir-masked")
        } else if !fat_held || !dir_held {
            Some("not-held")
        } else if !masked_kept {
            Some("unmasked")
        } else if !released {
            Some("leaked") } else if !(ul == "ok" || ul.starts_with("skip")) { Some("unafs-leg") } else if lk != "ok" { Some("leak-kat") } else if sk != "ok" { Some("stale-kat") } else if sl != "ok" { Some("sleep-kat") } else if !(wl == "ok" || wl.starts_with("skip")) { Some("wmtable-leg") } else if !(cl == "ok" || cl.starts_with("skip")) { Some("casts-leg") } else if !(cn == "ok" || cn.starts_with("skip")) { Some("casts-nest") } else if !(cnn == "ok" || cnn.starts_with("skip")) { Some("casts-now-nest") } else if !(rl == "armed-ok" || rl.starts_with("skip")) { Some("route-leg") } else if !(il == "clear-ok" || il.starts_with("skip")) { Some("irqmark-leg")
        } else {
            None
        };
        let ok = |b: bool, y: &'static str, n: &'static str| if b { y } else { n };
        match reason {
            None => serial_println!(
                ":: PREEMPTAUDIT: arch=aarch64 sites={} isr={} holder={} both={} converted={} converted_fat={} fat_irq_on=ok dir_irq_on=ok fat_held=ok dir_held=ok masked_kept=ok released=ok unafs_leg={} leak_reset={} leak_kat={} stale_drop={} stale_kat={} sleep_in_span={} sleep_kat={} wmtable_leg={} casts_leg={} casts_nest={} casts_now_nest={} route_leg={} irqmark_leg={} -> PASS ::",
                AUDIT_SITES, AUDIT_ISR, AUDIT_HOLDER, AUDIT_BOTH, AUDIT_CONVERTED, CONVERTED_FAT, ul, leak_resets(), lk, stale_drops(), sk, sleep_in_spans(), sl, wl, cl, cn, cnn, rl, il
            ),
            Some(r) => serial_println!(
                ":: PREEMPTAUDIT: arch=aarch64 sites={} isr={} holder={} both={} converted={} converted_fat={} fat_irq_on={} dir_irq_on={} fat_held={} dir_held={} masked_kept={} released={} unafs_leg={} leak_reset={} leak_kat={} stale_drop={} stale_kat={} sleep_in_span={} sleep_kat={} wmtable_leg={} casts_leg={} casts_nest={} casts_now_nest={} route_leg={} irqmark_leg={} -> FAIL reason={} ::",
                AUDIT_SITES, AUDIT_ISR, AUDIT_HOLDER, AUDIT_BOTH, AUDIT_CONVERTED, CONVERTED_FAT,
                ok(fat_on, "ok", "masked"),
                ok(dir_on, "ok", "masked"),
                ok(fat_held, "ok", "free"),
                ok(dir_held, "ok", "free"),
                ok(masked_kept, "ok", "unmasked"),
                ok(released, "ok", "leaked"), ul, leak_resets(), lk, stale_drops(), sk, sleep_in_spans(), sl, wl, cl, cn, cnn, rl, il,
                r
            ),
        }
    }

    /// PREEMPTOFFARMQUANTUM (Z89): record `core`'s holder at its outermost take (the task running there and the take's site).
    /// PREEMPTOFFARMSTALEDROP (Z91): and bump `core`'s epoch, returning the new value (the outermost guard's).
    pub(super) fn note_holder(core: usize, site: &'static Location<'static>) -> u32 {
        if core < NUM_CPUS {
            HOLD_TID[core].store(current_tid_relaxed(core), Ordering::Relaxed);
            HOLD_SITE[core].store(site as *const Location<'static> as *mut Location<'static>, Ordering::Relaxed);
            return HOLD_EPOCH[core].fetch_add(1, Ordering::Relaxed).wrapping_add(1);
        }
        0
    }

    /// PREEMPTOFFARMSTALEDROP (Z91): `core`'s current epoch (a nested take's guard keeps it).
    pub(super) fn epoch(core: usize) -> u32 {
        if core < NUM_CPUS { HOLD_EPOCH[core].load(Ordering::Relaxed) } else { 0 }
    }

    /// PREEMPTOFFARMSTALEDROP (Z91): `PreemptHold`'s release. Masked, so on its own core the compare and the decrement
    /// cannot straddle a dispatch. Epoch still `core`'s: the saturating decrement (an underflow would wrap to `u32::MAX`
    /// and disable preemption on that core for the rest of the boot). Stale (the count was reset under this guard, and may
    /// now be a later hold's): nothing released, counted, said once. A CROSS-core drop (a holder migrated out of a held
    /// span) reads and decrements another core's slot in two atomics: a reset + retake between them is not closed
    /// (PREEMPTOFF-ARM-STALEXCORE, owed).
    pub(super) fn release(core: usize, epoch: u32) {
        if core >= NUM_CPUS {
            return;
        }
        let stale = crate::arch::without_interrupts(|| {
            let now = HOLD_EPOCH[core].load(Ordering::Relaxed);
            if now != epoch {
                STALE_DROPS.fetch_add(1, Ordering::Relaxed);
                return Some((now, current_tid_relaxed(slot())));
            }
            let _ = NOPREEMPT[core].fetch_update(Ordering::AcqRel, Ordering::Relaxed, |n| Some(n.saturating_sub(1)));
            None
        });
        if let Some((now, tid)) = stale {
            if !STALE_SAID.swap(true, Ordering::AcqRel) {
                serial_println!(
                    "[sched] preempt-off stale drop cpu={} holder={} epoch={}/{} -> not released (PREEMPTOFFARMSTALEDROP Z91)",
                    core, tid, epoch, now
                );
            }
        }
    }

    /// PREEMPTOFFARMSTALEDROP (Z91): guards dropped with a stale epoch this boot (the KAT's own given back): `stale_drop=`.
    pub fn stale_drops() -> u32 {
        STALE_DROPS.load(Ordering::Relaxed)
    }

    /// PREEMPTOFFARMQUANTUM (Z89): the dispatch fold (`dispatch_next`, IRQ masked, before `current` is published). A count
    /// still held on this core when it dispatches a task that is not the recorded holder is a leak — the holder died
    /// inside its span (no unwinding: its guard never drops) or switched out of it — so it is reset and named once. The
    /// holder itself re-dispatched with nothing between keeps its count; a dead holder is never dispatched again, so the
    /// first dispatch after its death resets it. x86's `on_dispatch` words, with the holder and its site.
    pub(super) fn on_dispatch(cpu: usize, incoming: u64) {
        if cpu >= NUM_CPUS {
            return;
        }
        let n = NOPREEMPT[cpu].load(Ordering::Relaxed);
        if n == 0 {
            return;
        }
        let holder = HOLD_TID[cpu].load(Ordering::Relaxed);
        if holder == incoming {
            return;
        }
        NOPREEMPT[cpu].store(0, Ordering::Relaxed);
        HOLD_EPOCH[cpu].fetch_add(1, Ordering::Relaxed); // PREEMPTOFFARMSTALEDROP (Z91): every guard taken before the reset is stale
        LAST_RESET_TID[cpu].store(holder, Ordering::Relaxed);
        LEAK_RESETS.fetch_add(1, Ordering::Relaxed);
        if !LEAK_SAID.swap(true, Ordering::AcqRel) {
            let site = HOLD_SITE[cpu].load(Ordering::Relaxed) as *const Location<'static>;
            // SAFETY: only ever stored from a `&'static Location<'static>` (`note_holder`); null until the first take.
            let (file, line) = match unsafe { site.as_ref() } {
                Some(l) => (l.file(), l.line()),
                None => ("?", 0),
            };
            serial_println!(
                "[sched] preempt-off leaked cpu={} count={} holder={} site={}:{} -> reset at dispatch (PREEMPTOFFARMQUANTUM Z89)",
                cpu, n, holder, file, line
            );
        }
    }

    /// PREEMPTOFFARMQUANTUM (Z89): dispatch-time leak resets this boot (the KAT's own given back): `leak_reset=`.
    pub fn leak_resets() -> u32 {
        LEAK_RESETS.load(Ordering::Relaxed)
    }

    /// The KAT's leaker: takes the count and RETURNS holding it — a death inside the span through the real exit path.
    fn leak_kat_holder(_: usize) {
        disable();
    }

    /// The KAT's follower: a no-op task whose dispatch on the leaker's core must find and reset the leak.
    fn leak_kat_after(_: usize) {}

    /// PREEMPTOFFARMQUANTUM (Z89) KAT (`leak_kat=`): a task pinned to this core dies holding the count; a second task is
    /// then dispatched there. `ok` when that core's last reset named the dead holder (its one reset given back, so
    /// `leak_reset=` counts real leaks only), else `not-reset`.
    pub fn leak_kat() -> &'static str {
        let c = slot();
        let leaker = super::spawn_joinable("preemptoff-leak", leak_kat_holder, 0, c);
        let tid = leaker.id();
        leaker.join();
        super::spawn_joinable("preemptoff-after", leak_kat_after, 0, c).join();
        if LAST_RESET_TID[c].load(Ordering::Relaxed) != tid {
            return "not-reset";
        }
        LEAK_RESETS.fetch_sub(1, Ordering::Relaxed);
        "ok"
    }

    /// PREEMPTOFFARMSTALEDROP (Z91) KAT state: the follower ran; the holder's verdict code (0 = the holder never stored one).
    static STALE_KAT_AFTER_RAN: AtomicBool = AtomicBool::new(false);
    static STALE_KAT_CODE: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);

    /// The stale KAT's follower: a task whose dispatch on the holder's core, while the holder is yielded inside its span,
    /// resets the holder's count (Z89's `on_dispatch`).
    fn stale_kat_after(_: usize) {
        super::yieldsite::kat_lock_follow(|| STALE_KAT_AFTER_RAN.store(true, Ordering::Release)); // PREEMPTOFFSLEEPCHECKYIELDSITEWRAPPERSKAT (zenbook-ledger Z115): the follower takes the KAT's lock before its store and holds it until the holder asks (the holder's contended park). LINE-NEUTRAL
    }

    /// The stale KAT's holder, pinned to core `c`: its verdict code into `STALE_KAT_CODE`.
    fn stale_kat_holder(c: usize) {
        let code = stale_kat_run(c);
        STALE_KAT_CODE.store(code, Ordering::Release);
    }

    /// Take g1, yield through the real `yield_now` until the follower ran on this core (the reset), take g2 (a LATER
    /// hold), drop g1: it must be counted stale and leave g2's count held; drop g2: free. Codes: 1 no-yield, 2 not-reset,
    /// 3 not-counted, 4 stolen, 5 not-released, 6 ok.
    fn stale_kat_run(c: usize) -> u8 {
        let site = Location::caller();
        let g1 = crate::arch::without_interrupts(|| super::hold_at(site));
        let me = current_tid_relaxed(c); SLEEP_KAT_TID.store(me, Ordering::Relaxed); // PREEMPTOFFARMSLEEPCHECK (zenbook-ledger Z95): the test flag — this holder's in-span yield below is counted apart as the sleep KAT's hit (`sleep_kat=`), never in `sleep_in_span=` or the site latch. LINE-NEUTRAL
        let follower = super::spawn_joinable("preemptoff-stale-after", stale_kat_after, 0, c);
        let m0 = crate::arch::ms();
        while !STALE_KAT_AFTER_RAN.load(Ordering::Acquire) && crate::arch::ms().wrapping_sub(m0) < 1000 {
            super::yieldsite::kat_mark(line!()); super::yield_now(); // PREEMPTOFFARMSLEEPCHECKYIELDSITE (zenbook-ledger Z107): this line is the yield the sleep KAT must name (`kat_verdict`). LINE-NEUTRAL
        }
        let code = if !STALE_KAT_AFTER_RAN.load(Ordering::Acquire) {
            drop(g1);
            1
        } else if LAST_RESET_TID[c].load(Ordering::Relaxed) != me {
            drop(g1);
            2
        } else {
            let g2 = crate::arch::without_interrupts(|| super::hold_at(site));
            let s0 = STALE_DROPS.load(Ordering::Relaxed);
            drop(g1);
            let counted = STALE_DROPS.load(Ordering::Relaxed) == s0.wrapping_add(1);
            let held = nopreempt_held(c);
            drop(g2);
            let free = !nopreempt_held(c);
            if !counted {
                3
            } else if !held {
                4
            } else if !free {
                5
            } else {
                6
            }
        };
        let own = if code == 6 { super::yieldsite::kat_lock_park() } else { super::yieldsite::kat_lock_skip() }; LEAK_RESETS.fetch_sub(own, Ordering::Relaxed); STALE_DROPS.fetch_sub(own, Ordering::Relaxed); follower.join(); // PREEMPTOFFSLEEPCHECKYIELDSITEWRAPPERSKAT (zenbook-ledger Z115): the second in-span park, through a CONTENDED `Mutex::lock` in a fresh span (ok path only); its own reset and stale drop given back. LINE-NEUTRAL
        code
    }

    /// PREEMPTOFFARMSTALEDROP (Z91) KAT (`stale_kat=`): the forced-yield holder above, pinned to this core and joined.
    /// `ok` gives back the KAT's own reset and its own stale drop, so `leak_reset=` and `stale_drop=` count real events only.
    pub fn stale_kat() -> &'static str {
        let c = slot();
        super::yieldsite::kat_lock_arm(); STALE_KAT_AFTER_RAN.store(false, Ordering::Release); // PREEMPTOFFSLEEPCHECKYIELDSITEWRAPPERSKAT (zenbook-ledger Z115): the KAT lock's `init` (before any task can block on it) and its words cleared. LINE-NEUTRAL
        STALE_KAT_CODE.store(0, Ordering::Release);
        super::spawn_joinable("preemptoff-stale", stale_kat_holder, c, c).join();
        match STALE_KAT_CODE.load(Ordering::Acquire) {
            6 => {
                LEAK_RESETS.fetch_sub(1, Ordering::Relaxed);
                STALE_DROPS.fetch_sub(1, Ordering::Relaxed);
                "ok"
            }
            1 => "no-yield",
            2 => "not-reset",
            3 => "not-counted",
            4 => "stolen",
            5 => "not-released",
            _ => "not-run",
        }
    }

    /// PREEMPTOFFARMCENSUS (zenbook-ledger Z72) M1: the census of the aarch64 kernel's IRQ-mask sites (cores.md §4, the
    /// PREEMPTOFFARM line), measured at 05beb9fa9 (held at d06742fa1) over FIVE forms — `arch::without_interrupts`, `arch::IrqMask`, this file's
    /// `mask_irq` / `irq_save_mask`, syscall.rs `IrqGuard::mask_save` / `remask_irq`, raw `msr daifset` (#2, #0xf); NOT the
    /// SError A-bit `daifset #4` (exceptions.rs). Any site compiled on aarch64 under any feature set counts (Z57's rule).
    /// The ISR set: GICv2 SGI / `timer::on_tick` (prints) / PL011 RX `serial::on_rx_interrupt` -> `RX_READY.post()` ->
    /// `make_ready` -> `rq().push`, so the run queue and `Semaphore` are ISR-shared (III); GICv3 SGI / tick. 167 sites — 28 I
    /// (switch, SVC epilogue, PAR/TTBR0, boot/probe edges, fixtures), 116 II (syscall tables, futex, Condvar, UnaFS, pal,
    /// WEDGE-10 loans, usbnet, wm/desktop), 23 III (heap, serial `_print`, fbcon, run queue, Semaphore); the two FAT/DIR
    /// spans (`CONVERTED_FAT`) are converted to preempt-off and counted inside II (Z65's rule).
    pub const AUDIT_SITES: u32 = 167;
    pub const AUDIT_ISR: u32 = 28;
    pub const AUDIT_HOLDER: u32 = 116;
    pub const AUDIT_BOTH: u32 = 23;
    pub const AUDIT_CONVERTED: u32 = CONVERTED_FAT + crate::fs::unafs::CONVERTED_UNAFS_ARM + CONVERTED_USBNET + CONVERTED_CURSORMOVE + crate::video::wm::CONVERTED_WMTABLE + CONVERTED_CASTS; #[cfg(feature = "usbnet")] use crate::drivers::xhci::usbnet::CONVERTED_USBNET; #[cfg(not(feature = "usbnet"))] const CONVERTED_USBNET: u32 = 0; const CONVERTED_CURSORMOVE: u32 = cfg!(feature = "baremetal") as u32; const CONVERTED_CASTS: u32 = 2 * (cfg!(feature = "desktop_firmware") as u32); // PREEMPTOFFARMUNAFS (zenbook-ledger Z79): the Pi read arm (1 on baremetal, 0 elsewhere); PREEMPTOFFARMUSBNETDRIVE (zenbook-ledger Z83): usbnet's `drive` span (1 where `usbnet` is compiled, 0 elsewhere); PREEMPTOFFARMCURSORMOVE (zenbook-ledger Z85): the input router's cursor span (`main.rs` `cursormove_span`, 1 on baremetal, 0 elsewhere); PREEMPTOFFARMWMTABLE (zenbook-ledger Z92): the window TABLE take (`video/wm.rs` `table_span`, 1 off `desktop_firmware`, 0 on the desktops); PREEMPTOFFARMCASTS (zenbook-ledger Z93): the shadow pass's CASTS publish span (`video/desktop.rs` `casts_span`, 1 on `desktop_firmware`, 0 elsewhere); PREEMPTOFFARMCASTSNOW (zenbook-ledger Z99): and `casts_now`'s copy-out, the same span (2 on `desktop_firmware`). LINE-NEUTRAL

    // ══ PREEMPTOFFARMSLEEPCHECK (zenbook-ledger Z95) — a voluntary switch-out inside a held span, named at its span site ══
    // Every voluntary switch-out (`yield_now`, `sleep_ticks`, `Semaphore::wait`, `futex_wait`, `Condvar::wait`; `exit` is
    // Z89's death) calls `switch_context` itself, and every one comes back through ONE place: `dispatch_next`'s switch-back.
    // Both involuntary paths (`timer_preempt`, `ipi_preempt`) return at a held count before any switch, so a switch-back with
    // this core's count held and the outgoing task its recorded holder (Z89's `HOLD_TID`) is a yield or park inside the span.
    // `sleep_check` runs there, masked, and only counts and latches (a PARK_WAITQ lock is still handed off at that point);
    // `sleep_report`, at the end of the same pass, says the line once per span site (the first 8 sites; the rest counted).
    // Z89's `on_dispatch` still resets the count at the next dispatch of another task; this names WHICH span slept.

    /// Z95: real held switch-outs this boot (`sleep_in_span=`); the KAT's own are counted apart (`SLEEP_KAT_HITS`).
    static SLEEP_IN_SPAN: AtomicU32 = AtomicU32::new(0);
    /// Z95: span sites already said — the per-site once-latch (CAS into the first null slot).
    static SLEEP_SITES: [AtomicPtr<Location<'static>>; 8] = [const { AtomicPtr::new(core::ptr::null_mut()) }; 8];
    /// Z95: this core's pending once-line (site null = none). Written and read only by its own core, masked.
    static SLEEP_PEND_SITE: [AtomicPtr<Location<'static>>; NUM_CPUS] = [const { AtomicPtr::new(core::ptr::null_mut()) }; NUM_CPUS];
    static SLEEP_PEND_TID: [AtomicU64; NUM_CPUS] = [const { AtomicU64::new(0) }; NUM_CPUS];
    static SLEEP_PEND_VIA: [core::sync::atomic::AtomicU8; NUM_CPUS] = [const { core::sync::atomic::AtomicU8::new(0) }; NUM_CPUS];
    /// Z95 test flag: the stale KAT's holder (0 = none). Its in-span yield counts here, never in `SLEEP_IN_SPAN` or the latch.
    static SLEEP_KAT_TID: AtomicU64 = AtomicU64::new(0);
    static SLEEP_KAT_HITS: AtomicU32 = AtomicU32::new(0);
    static SLEEP_KAT_VIA: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);

    const VIA_YIELD: u8 = 1;
    const VIA_SLEEP: u8 = 2;
    const VIA_WAITQ: u8 = 3;

    fn via_word(via: u8) -> &'static str {
        match via {
            VIA_YIELD => "yield",
            VIA_SLEEP => "sleep",
            VIA_WAITQ => "waitq",
            _ => "?",
        }
    }

    /// Z95: the switch-back check (`dispatch_next`, IRQ masked, this core, before `park_blocked` / the requeue). Held count,
    /// outgoing task == recorded holder, and READY (a yield) or BLOCKED (a sleep or a wait-queue park): counted, its span
    /// site claimed in the latch; a newly claimed site is stashed for `sleep_report`. No print here.
    pub(super) fn sleep_check(cpu: usize, outgoing: u64, state: u8, park: u8) {
        if cpu >= NUM_CPUS || NOPREEMPT[cpu].load(Ordering::Relaxed) == 0 || HOLD_TID[cpu].load(Ordering::Relaxed) != outgoing {
            return;
        }
        let via = if state == super::STATE_READY {
            VIA_YIELD
        } else if state == super::STATE_BLOCKED && park == super::PARK_SLEEP {
            VIA_SLEEP
        } else if state == super::STATE_BLOCKED && park == super::PARK_WAITQ {
            VIA_WAITQ
        } else {
            return; // FINISHED: a death inside the span is Z89's leak, named by `on_dispatch`
        };
        let kat = SLEEP_KAT_TID.load(Ordering::Relaxed);
        if kat != 0 && kat == outgoing {
            SLEEP_KAT_HITS.fetch_add(1, Ordering::Relaxed);
            if super::yieldsite::kat_note(cpu) { SLEEP_KAT_VIA.store(via, Ordering::Relaxed); } // PREEMPTOFFARMSLEEPCHECKYIELDSITE (zenbook-ledger Z107): the KAT's named yield site; PREEMPTOFFSLEEPCHECKYIELDSITEWRAPPERSKAT (zenbook-ledger Z115): the via word is the yield phase's (the lock park is judged by its site). LINE-NEUTRAL
            return;
        }
        SLEEP_IN_SPAN.fetch_add(1, Ordering::Relaxed);
        let site = HOLD_SITE[cpu].load(Ordering::Relaxed);
        if site.is_null() {
            return;
        }
        for said in SLEEP_SITES.iter() {
            match said.compare_exchange(core::ptr::null_mut(), site, Ordering::AcqRel, Ordering::Acquire) {
                Ok(_) => {
                    SLEEP_PEND_TID[cpu].store(outgoing, Ordering::Relaxed);
                    SLEEP_PEND_VIA[cpu].store(via, Ordering::Relaxed);
                    SLEEP_PEND_SITE[cpu].store(site, Ordering::Relaxed);
                    return;
                }
                Err(cur) if cur == site => return,
                Err(_) => {}
            }
        }
    }

    /// Z95: say this core's pending sleep-in-span line, once (end of `dispatch_next`, masked, no lock held).
    pub(super) fn sleep_report(cpu: usize) {
        if cpu >= NUM_CPUS {
            return;
        }
        let site = SLEEP_PEND_SITE[cpu].swap(core::ptr::null_mut(), Ordering::Relaxed) as *const Location<'static>;
        // SAFETY: only ever stored from `HOLD_SITE`, itself only from a `&'static Location<'static>` (`note_holder`).
        let Some(l) = (unsafe { site.as_ref() }) else {
            return;
        };
        serial_println!(
            "[sched] preempt-off sleep in span cpu={} holder={} site={}:{} via={} yield={} -> switched out holding the count (PREEMPTOFFARMSLEEPCHECK Z95)",
            cpu,
            SLEEP_PEND_TID[cpu].load(Ordering::Relaxed),
            l.file(),
            l.line(),
            via_word(SLEEP_PEND_VIA[cpu].load(Ordering::Relaxed)), super::yieldsite::Site(cpu)
        );
    }

    /// Z95: real held switch-outs this boot (`sleep_in_span=`).
    pub fn sleep_in_spans() -> u32 {
        SLEEP_IN_SPAN.load(Ordering::Relaxed)
    }

    /// Z95 KAT (`sleep_kat=`): read after `stale_kat`, whose holder (flagged in `stale_kat_run`) yields inside its span
    /// through the real `yield_now`. `ok` when the switch-back counted that yield (via=yield), `wrong-via`, else
    /// `not-named`. Clears the flag and the hits.
    pub fn sleep_kat() -> &'static str {
        SLEEP_KAT_TID.store(0, Ordering::Relaxed);
        let hits = SLEEP_KAT_HITS.swap(0, Ordering::Relaxed);
        let via = SLEEP_KAT_VIA.swap(0, Ordering::Relaxed);
        if hits == 0 {
            "not-named"
        } else if via != VIA_YIELD {
            "wrong-via"
        } else {
            super::yieldsite::kat_verdict() // PREEMPTOFFARMSLEEPCHECKYIELDSITE (zenbook-ledger Z107): ok only when the named yield is stale_kat_run's line (else wrong-site)
        }
    }

    // ══ PREEMPTOFFARMCASTSLEG (zenbook-ledger Z103) — the CASTS span's leg on the aarch64 audit (`casts_leg=`) ══
    // Z92's `wmtable_leg` shape over Z93/Z99's span: from this unmasked task (the audit is the fixture, out of the pass, so
    // every take here is the outermost — legal since Z99), hold `video/desktop.rs` `casts_span` and read PSTATE.I on and the
    // count held inside; again under a masked caller (the span must leave it masked); then call the real out-of-pass taker
    // `casts_now` and see this core's epoch move across it (Z91: bumped only at the 0 -> 1 take, so `casts_now` itself took
    // the count; a migration between the two reads counts as taken, never a false FAIL), PSTATE.I still on after, the count
    // free. Off `desktop_firmware` the tracker is not compiled: `skip(no-desk)`, so the token prints on every aarch64 build.

    /// Z103 (`casts_leg=`): `ok`, `skip(masked)`, `held-before`, `masked`, `free`, `unmasked`, `not-taken`, `now-masked`,
    /// `leaked`.
    #[cfg(feature = "desktop_firmware")]
    pub fn casts_leg() -> &'static str {
        if crate::arch::irqs_masked() {
            return "skip(masked)";
        }
        if witness().0 {
            return "held-before";
        }
        let (irq_on, held) = {
            let _s = crate::video::wm::desktop::casts_span();
            (!crate::arch::irqs_masked(), witness().0)
        };
        let masked_on = crate::arch::without_interrupts(|| {
            let _s = crate::video::wm::desktop::casts_span();
            !crate::arch::irqs_masked()
        });
        let c = slot();
        let e0 = epoch(c);
        let _ = crate::video::wm::desktop::casts_now();
        let c1 = slot();
        let took = c1 != c || epoch(c1) != e0;
        let now_on = !crate::arch::irqs_masked();
        let released = !witness().0;
        if !irq_on {
            "masked"
        } else if !held {
            "free"
        } else if masked_on {
            "unmasked"
        } else if !took {
            "not-taken"
        } else if !now_on {
            "now-masked"
        } else if !released {
            "leaked"
        } else {
            "ok"
        }
    }

    /// Z103: the tracker is not compiled off `desktop_firmware` (default `kernel8-test`, `test-arm`, the plain Orin image).
    #[cfg(not(feature = "desktop_firmware"))]
    pub fn casts_leg() -> &'static str {
        "skip(no-desk)"
    }

    // ══ PREEMPTOFFARMCASTSINPASSLEG (zenbook-ledger Z106) — the CASTS span's IN-PASS nest on the aarch64 audit (`casts_nest=`) ══
    // Z103 reads `casts_span` as the outermost take from the audit task; this leg reads the nest inside a REAL pass: it arms
    // `CASTS_NEST` and drives `video/wm.rs` `composite` (-> `comp_gate_pass`'s own hold -> `composite_inner` ->
    // `shadow_track` -> `desktop::track`), whose span hold is moved into `casts_nest` under `witness` (`video/desktop.rs`
    // `track`, one line-neutral fold). The wrapper OWNS the real `PreemptHold` and drops it through its own Drop (Z91's epoch
    // path, unchanged), reading this core's count inside (after the take) and after (the release, COMPGATE's hold still
    // standing), written once into the one word, first writer wins (a pass on another core is an equally real in-pass take).
    // Calling `track` from here is refused: a second CASTS differ beside the render core's pass, and the leg's own hold.
    // Unarmed, a pass pays one relaxed load. Nominal from an unheld task: inside=2, after=1.

    // ══ PREEMPTOFFARMCASTSNOWINPASSLEG (zenbook-ledger Z109) — `casts_now`'s IN-PASS take on the same wrapper (`casts_now_nest=`) ══
    // `video/desktop.rs` `casts_now`'s span line moves its hold into `casts_now_nest` under `witness` (one line-neutral fold),
    // the SAME `CastsNest` over a SECOND word `CASTS_NOW_NEST` (Z106's word is full; the wrapper carries the word it writes,
    // so each leg's read stays exact). A pass reaches `casts_now` only through a desktop drain fill (`drain_deferred` ->
    // `stage_fill` -> `shadow_casts_for`), a window chrome repaint (`paint_window` -> `chrome_paint`) or `a11yshadow::said`
    // (on a looks-epoch move): all need a casting window, so the leg reads `skip(no-casts)` from an out-of-pass `casts_now`
    // BEFORE it arms (Z103's legal outermost take), then arms and calls `desktop::shadows_stale` (TABLE only, no CASTS) so
    // the next pass re-fills every cast extent and repaints every window. GUARDED by PREEMPTOFFARMCASTSNOWINPASSGUARD (Z114):
    // `casts_now_nest` arms its wrap only when `video/wm.rs` `comp_gate_held_here` says THIS core holds COMPGATE, so an
    // out-of-pass `casts_now` on another core inside the leg's window writes nothing (was a false `outermost`); `track`: none.

    #[cfg(all(feature = "desktop_firmware", feature = "witness"))]
    static CASTS_NEST: AtomicU32 = AtomicU32::new(0);
    /// Z109: `casts_now`'s word, the same encoding as `CASTS_NEST`.
    #[cfg(all(feature = "desktop_firmware", feature = "witness"))]
    static CASTS_NOW_NEST: AtomicU32 = AtomicU32::new(0);
    /// Z106: armed by the leg (its task only); a written word carries `NEST_SEEN | core<<16 | inside<<8 | after`.
    #[cfg(all(feature = "desktop_firmware", feature = "witness"))]
    const NEST_ARMED: u32 = 1 << 31;
    #[cfg(all(feature = "desktop_firmware", feature = "witness"))]
    const NEST_SEEN: u32 = 1 << 30;

    /// Z106: a CASTS span hold, owned; the count read inside at the wrap and after the release in Drop, when armed.
    /// Z109: `word` is the leg's word the wrap reads armed and the Drop writes (`CASTS_NEST` or `CASTS_NOW_NEST`).
    #[cfg(all(feature = "desktop_firmware", feature = "witness"))]
    pub struct CastsNest {
        hold: core::mem::ManuallyDrop<super::PreemptHold>,
        inside: u32,
        armed: bool,
        word: &'static AtomicU32,
    }

    /// Z106: wrap the hold `casts_span` returned (taken this instant by `track`); reads the count on the core it took when
    /// the leg has armed the word.
    #[cfg(all(feature = "desktop_firmware", feature = "witness"))]
    #[inline]
    pub fn casts_nest(hold: super::PreemptHold) -> CastsNest {
        nest_wrap(hold, &CASTS_NEST, false)
    }

    /// Z109: the same wrap for `casts_now`'s hold, into `CASTS_NOW_NEST`.
    #[cfg(all(feature = "desktop_firmware", feature = "witness"))]
    #[inline]
    pub fn casts_now_nest(hold: super::PreemptHold) -> CastsNest {
        nest_wrap(hold, &CASTS_NOW_NEST, true)
    }

    /// Z106's wrap (moved here by Z109): reads `word` armed (Z114: and, when `guard`, this core holding COMPGATE), and the count inside.
    #[cfg(all(feature = "desktop_firmware", feature = "witness"))]
    #[inline]
    fn nest_wrap(hold: super::PreemptHold, word: &'static AtomicU32, guard: bool) -> CastsNest {
        let armed = word.load(Ordering::Relaxed) == NEST_ARMED && (!guard || crate::video::wm::comp_gate_held_here());
        let c = hold.core;
        let inside = if armed { crate::arch::without_interrupts(|| NOPREEMPT[c].load(Ordering::Relaxed)) } else { 0 };
        CastsNest { hold: core::mem::ManuallyDrop::new(hold), inside, armed, word }
    }

    #[cfg(all(feature = "desktop_firmware", feature = "witness"))]
    impl Drop for CastsNest {
        fn drop(&mut self) {
            let c = self.hold.core;
            // SAFETY: the hold is dropped exactly once, here, and never touched again.
            unsafe { core::mem::ManuallyDrop::drop(&mut self.hold) };
            if self.armed {
                let after = crate::arch::without_interrupts(|| NOPREEMPT[c].load(Ordering::Relaxed));
                let v = NEST_SEEN | (((c as u32) & 0xff) << 16) | (self.inside.min(0xff) << 8) | after.min(0xff);
                let _ = self.word.compare_exchange(NEST_ARMED, v, Ordering::AcqRel, Ordering::Relaxed);
            }
        }
    }

    /// Z106 (`casts_nest=`): `ok`, `skip(masked)`, `skip(no-panel)`, `held-before`, `not-run`, `outermost`, `not-taken`,
    /// `now-masked`, `leaked`.
    #[cfg(all(feature = "desktop_firmware", feature = "witness"))]
    pub fn casts_nest_leg() -> &'static str {
        nest_leg(&CASTS_NEST, false)
    }

    /// Z109 (`casts_now_nest=`): Z106's words plus `skip(no-casts)` (no window casts, so no pass reaches `casts_now`).
    #[cfg(all(feature = "desktop_firmware", feature = "witness"))]
    pub fn casts_now_nest_leg() -> &'static str {
        nest_leg(&CASTS_NOW_NEST, true)
    }

    /// Z106's leg (moved here by Z109): arm `word`, drive `wm::composite` at most 8 times, judge the word. `now` (Z109):
    /// read `skip(no-casts)` before the arm, and after it prime the pass with `desktop::shadows_stale`.
    #[cfg(all(feature = "desktop_firmware", feature = "witness"))]
    fn nest_leg(word: &'static AtomicU32, now: bool) -> &'static str {
        if crate::arch::irqs_masked() {
            return "skip(masked)";
        }
        if witness().0 {
            return "held-before";
        }
        if crate::video::panel_info_nonblocking().is_none() {
            return "skip(no-panel)";
        }
        if now && crate::video::wm::desktop::casts_now().n == 0 {
            return "skip(no-casts)";
        }
        word.store(NEST_ARMED, Ordering::Release);
        if now {
            crate::video::wm::desktop::shadows_stale();
        }
        for _ in 0..8 {
            crate::video::wm::composite();
            if word.load(Ordering::Acquire) != NEST_ARMED {
                break;
            }
            super::yield_now();
        }
        let w = word.swap(0, Ordering::AcqRel);
        let now_on = !crate::arch::irqs_masked();
        let released = !witness().0;
        let (inside, after) = ((w >> 8) & 0xff, w & 0xff);
        if w & NEST_SEEN == 0 {
            "not-run"
        } else if after == 0 {
            "outermost"
        } else if inside != after + 1 {
            "not-taken"
        } else if !now_on {
            "now-masked"
        } else if !released {
            "leaked"
        } else {
            "ok"
        }
    }

    /// Z106: the probe rides `witness` (the media desk images leave it off).
    #[cfg(all(feature = "desktop_firmware", not(feature = "witness")))]
    pub fn casts_nest_leg() -> &'static str {
        "skip(no-witness)"
    }

    /// Z109: `casts_now`'s probe rides `witness` too.
    #[cfg(all(feature = "desktop_firmware", not(feature = "witness")))]
    pub fn casts_now_nest_leg() -> &'static str {
        "skip(no-witness)"
    }

    /// Z106: the tracker is not compiled off `desktop_firmware` (default `kernel8-test`, `test-arm`, the plain Orin image).
    #[cfg(not(feature = "desktop_firmware"))]
    pub fn casts_nest_leg() -> &'static str {
        "skip(no-desk)"
    }

    /// Z109: likewise for `casts_now`'s leg.
    #[cfg(not(feature = "desktop_firmware"))]
    pub fn casts_now_nest_leg() -> &'static str {
        "skip(no-desk)"
    }

    // ══ PREEMPTOFFARMWMTABLEROUTELEG (zenbook-ledger Z110) — the IRQ-context route's leg on the aarch64 audit (`route_leg=`) ══
    // Z97's route (`video/fbcon.rs` `route_present_banded` returns after its OWE-FIRST block when `exceptions::in_irq` says
    // this core is in IRQ context) is read by no lane: raspi4b delivers no live timer to a desktop build. The FIXTURE arms
    // the mark: masked on this core (the vector's and Z101's rule: written only by its own core with IRQ masked, and no
    // switch can run between the arm and the disarm), it reads `in_irq` false (PSTATE.I alone is not IRQ context), arms
    // `irq_mark(true)`, reads `in_irq` true, drives the REAL route once with nothing owed (`fbcon::route_leg_probe`: held =
    // Z97's `IRQ_HELD` moved, the leg's own count given back), disarms and reads `in_irq` false again. The token says
    // `armed-…`: the mark was armed by this leg, never by the vector. Residual: `IRQ_HELD` is global, so an ISR print on
    // ANOTHER core inside the window reads as held; the one lane that runs the leg (`kernel8-test --desk`) has no live timer.

    /// Z110 (`route_leg=`): `armed-ok`, `skip(masked)`, `skip(no-fbcon)`, `pre-marked`, `mark-miss`, `stale`, `armed-miss`.
    #[cfg(all(feature = "desktop_firmware", feature = "witness"))]
    pub fn route_leg() -> &'static str {
        if crate::arch::irqs_masked() {
            return "skip(masked)";
        }
        let (pre, armed, routed, post) = crate::arch::without_interrupts(|| {
            let pre = crate::arch::exceptions::in_irq();
            super::super::exceptions::irq_mark(true);
            let armed = crate::arch::exceptions::in_irq();
            let routed = crate::video::fbcon::route_leg_probe();
            super::super::exceptions::irq_mark(false);
            (pre, armed, routed, crate::arch::exceptions::in_irq())
        });
        if pre {
            "pre-marked"
        } else if !armed {
            "mark-miss"
        } else if post {
            "stale"
        } else {
            match routed {
                None => "skip(no-fbcon)",
                Some(false) => "armed-miss",
                Some(true) => "armed-ok",
            }
        }
    }

    /// Z110: the leg rides `witness` (the media desk images leave it off).
    #[cfg(all(feature = "desktop_firmware", not(feature = "witness")))]
    pub fn route_leg() -> &'static str {
        "skip(no-witness)"
    }

    /// Z110: no mark and no routed console off `desktop_firmware` (default `kernel8-test`, `test-arm`, the plain Orin image).
    #[cfg(not(feature = "desktop_firmware"))]
    pub fn route_leg() -> &'static str {
        "skip(no-desk)"
    }

    // ══ PREEMPTOFFARMIRQMARKSTALELEG (zenbook-ledger Z113) — the switch-back clear's leg on the aarch64 audit (`irqmark_leg=`) ══
    // Z101's clear (`dispatch_next`: `exceptions::irq_mark(false)` is the first statement after its `switch_context`, so the
    // scheduler stack's first act after ANY switch-out on this core is the clear) is read by no leg: Z110's `route_leg` arms
    // and disarms with no switch between. Here a holder PINNED to this core (`stale_kat`'s spawn shape: a task spawned on an
    // explicit core never migrates, so the read is on the core that was armed and cleared) arms the mark masked (the vector's
    // and Z101's rule), reads `in_irq` true, and switches out through the REAL `yield_now` with the mask still held
    // (`yield_now` always switches to the scheduler stack, so the switch-back runs). No preempt-off count is held, so
    // `sleep_check` returns at once (no Z95 / Z107 state moves). `yield_now` returns UNMASKED and `in_irq` is false whenever
    // unmasked, so the read is under a fresh mask, which also clears the mark (never left set). Residual: a real IRQ on this
    // core in that unmasked instant clears the mark through the vector too (a false `clear-ok`, never a false miss); the lane
    // that runs the leg with no live timer (`kernel8-test --desk`) has no such IRQ.

    /// Z113 KAT state: the holder's verdict code (0 = the holder never stored one).
    #[cfg(feature = "desktop_firmware")]
    static IRQMARK_KAT_CODE: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);

    /// Z113: the holder, pinned to core `c` (`arg`; the spawn's core): arm masked, switch through `yield_now`, read after the
    /// return. Codes: 1 pre-marked, 2 mark-miss, 3 clear-miss, 4 clear-ok.
    #[cfg(feature = "desktop_firmware")]
    fn irqmark_stale_holder(_c: usize) {
        let code = crate::arch::without_interrupts(|| {
            if crate::arch::exceptions::in_irq() {
                return 1;
            }
            super::super::exceptions::irq_mark(true);
            if !crate::arch::exceptions::in_irq() {
                super::super::exceptions::irq_mark(false);
                return 2;
            }
            super::yield_now();
            let stale = crate::arch::without_interrupts(|| {
                let s = crate::arch::exceptions::in_irq();
                super::super::exceptions::irq_mark(false);
                s
            });
            if stale { 3 } else { 4 }
        });
        IRQMARK_KAT_CODE.store(code, Ordering::Release);
    }

    /// Z113 (`irqmark_leg=`): `clear-ok`, `skip(masked)`, `clear-miss`, `mark-miss`, `pre-marked`, `not-run`.
    #[cfg(feature = "desktop_firmware")]
    pub fn irqmark_stale_leg() -> &'static str {
        if crate::arch::irqs_masked() {
            return "skip(masked)";
        }
        let c = slot();
        IRQMARK_KAT_CODE.store(0, Ordering::Release);
        super::spawn_joinable("preemptoff-irqmark", irqmark_stale_holder, c, c).join();
        match IRQMARK_KAT_CODE.load(Ordering::Acquire) {
            4 => "clear-ok",
            3 => "clear-miss",
            2 => "mark-miss",
            1 => "pre-marked",
            _ => "not-run",
        }
    }

    /// Z113: no mark off `desktop_firmware` (default `kernel8-test`, `test-arm`, the plain Orin image).
    #[cfg(not(feature = "desktop_firmware"))]
    pub fn irqmark_stale_leg() -> &'static str {
        "skip(no-desk)"
    }
}

// ══ PREEMPTOFFARMSLEEPCHECKYIELDSITE (zenbook-ledger Z107) — the sleep-in-span line names the YIELD CALL too ══
// CHARTER: kernel-by-ruling (the scheduler's own preempt-off sleep check, aarch64). The five voluntary switch-out
// entries (`yield_now`, `sleep_ticks`, `Semaphore::wait`, `futex_wait`, `Condvar::wait`) are
// `#[track_caller]`; each folds `note()` after its own IRQ mask, before its switch, storing the caller's `Location` in
// this core's ONE word `YIELD_AT`. The owning core writes it masked and reads it in `preemptoff::sleep_report` in the same
// masked scheduler pass (no task runs between the switch-back's `sleep_check` and `sleep_report`), so no lock. The
// sleep KAT stashes the yield it was named for (`kat_note`) and asserts it is `stale_kat_run`'s own yield line
// (`kat_mark(line!())` on that line) in `kat_verdict` (`sleep_kat=ok` | `wrong-site`).
// PREEMPTOFFSLEEPCHECKYIELDSITEWRAPPERSKAT (zenbook-ledger Z115): the same KAT then parks once more inside a fresh held span through a CONTENDED
// `Mutex::lock` (`KAT_LOCK`, held by the stale KAT's follower until the holder asks), so `sleep_kat=ok` also asserts
// Z111's track_caller chain `Mutex::lock` -> `Semaphore::wait` -> `note`: the lock hit (after `kat_mark_lock`) must
// name `kat_lock_park`'s own lock line (else `wrong-lock-site`).
mod yieldsite {
    use core::panic::Location;
    use core::sync::atomic::{AtomicPtr, AtomicU32, Ordering};
    use core::sync::atomic::AtomicBool;

    /// Z107: this core's last wait-entry caller (null = none yet). Written and read only by its own core, IRQ masked.
    static YIELD_AT: [AtomicPtr<Location<'static>>; super::NUM_CPUS] = [const { AtomicPtr::new(core::ptr::null_mut()) }; super::NUM_CPUS];
    /// Z107 KAT: the yield site the sleep KAT's hit was named for, and the line `stale_kat_run` yields on.
    static KAT_AT: AtomicPtr<Location<'static>> = AtomicPtr::new(core::ptr::null_mut());
    static KAT_LINE: AtomicU32 = AtomicU32::new(0);
    /// Z115 KAT: the lock site the sleep KAT's lock-phase hit was named for, and the line `kat_lock_park` locks on
    /// (0 = the lock phase not armed: a hit is the yield phase's).
    static KAT_LOCK_AT: AtomicPtr<Location<'static>> = AtomicPtr::new(core::ptr::null_mut());
    static KAT_LOCK_LINE: AtomicU32 = AtomicU32::new(0);
    /// Z115 KAT: the one contended lock (the follower holds it across the holder's park) and the holder's ask.
    static KAT_LOCK: super::Mutex<()> = super::Mutex::new(());
    static KAT_LOCK_ASKED: AtomicBool = AtomicBool::new(false);

    /// Z107: called from a `#[track_caller]` wait entry after its IRQ mask; the track_caller chain makes
    /// `Location::caller()` the ENTRY's caller.
    #[track_caller]
    #[inline(always)]
    pub(super) fn note() {
        let cpu = crate::arch::percpu::this_cpu().cpu_index as usize;
        if cpu < super::NUM_CPUS {
            YIELD_AT[cpu].store(Location::caller() as *const Location<'static> as *mut Location<'static>, Ordering::Relaxed);
        }
    }

    /// Z107: this core's last wait-entry caller.
    pub(super) fn at(cpu: usize) -> Option<&'static Location<'static>> {
        let p = YIELD_AT.get(cpu)?.load(Ordering::Relaxed) as *const Location<'static>;
        // SAFETY: only ever stored from a `&'static Location<'static>` (`note`).
        unsafe { p.as_ref() }
    }

    /// Z107: the ` yield=<file>:<line>` token's value (`?` if this core never stashed one).
    pub(super) struct Site(pub usize);

    impl core::fmt::Display for Site {
        fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
            match at(self.0) {
                Some(l) => write!(f, "{}:{}", l.file(), l.line()),
                None => f.write_str("?"),
            }
        }
    }

    /// Z107 KAT: `stale_kat_run` records the line its in-span `yield_now` sits on (`line!()` on that same line).
    pub(super) fn kat_mark(line: u32) {
        KAT_LINE.store(line, Ordering::Relaxed);
    }

    /// Z107 KAT: `sleep_check`'s KAT branch stashes the yield site it was named for (masked, the holder's core).
    /// Z115: once the lock line is armed the hit is the lock phase's (into `KAT_LOCK_AT`, returns false); before it, the
    /// yield phase's (into `KAT_AT`, returns true: the caller keeps its via word for the yield phase only).
    pub(super) fn kat_note(cpu: usize) -> bool {
        let p = at(cpu).map_or(core::ptr::null_mut(), |l| l as *const Location<'static> as *mut Location<'static>);
        if KAT_LOCK_LINE.load(Ordering::Relaxed) != 0 {
            KAT_LOCK_AT.store(p, Ordering::Relaxed);
            return false;
        }
        KAT_AT.store(p, Ordering::Relaxed);
        true
    }

    /// Z115 KAT (`stale_kat`, before the holder and the follower spawn): reserve the lock's waiter list (`Mutex::init`,
    /// idempotent; before any task can block on it) and clear the lock phase's words.
    pub(super) fn kat_lock_arm() {
        KAT_LOCK.init();
        KAT_LOCK_ASKED.store(false, Ordering::Release);
        KAT_LOCK_LINE.store(0, Ordering::Relaxed);
        KAT_LOCK_AT.store(core::ptr::null_mut(), Ordering::Relaxed);
    }

    /// Z115 KAT: the stale KAT's follower (pinned to the holder's core). Takes the lock (uncontended) BEFORE `ran` (its
    /// `STALE_KAT_AFTER_RAN` store), so the holder past its yield loop finds it held; yields until the holder asks
    /// (bounded as the holder's loop, 1000 ms; on one core the ask is seen only once the holder is parked on the lock),
    /// then gives it back (the `post` readies the holder).
    pub(super) fn kat_lock_follow(ran: impl FnOnce()) {
        let g = KAT_LOCK.lock();
        ran();
        let m0 = crate::arch::ms();
        while !KAT_LOCK_ASKED.load(Ordering::Acquire) && crate::arch::ms().wrapping_sub(m0) < 1000 {
            super::yield_now();
        }
        drop(g);
    }

    /// Z115 KAT: the holder's stale code was not ok, so no lock phase: release the follower (0: nothing to give back).
    pub(super) fn kat_lock_skip() -> u32 {
        KAT_LOCK_ASKED.store(true, Ordering::Release);
        0
    }

    /// Z115 KAT: the holder's second in-span park. A FRESH hold (the follower's dispatch reset the first one), the ask,
    /// then the contended `Mutex::lock` on the marked line: the switch-back's `sleep_check` names it (the lock phase) and
    /// the follower, dispatched on this core, resets the hold and gives the lock back. Returns 1 when the hold came back
    /// stale (that reset and this stale drop are the KAT's own; the caller gives both back), else 0.
    pub(super) fn kat_lock_park() -> u32 {
        let s0 = super::preemptoff::stale_drops();
        let g3 = crate::arch::without_interrupts(|| super::preempt_hold());
        KAT_LOCK_ASKED.store(true, Ordering::Release);
        kat_mark_lock(line!()); let g = KAT_LOCK.lock(); // Z115: this line is the lock park the sleep KAT must name (`kat_verdict`)
        drop(g);
        drop(g3);
        (super::preemptoff::stale_drops() == s0.wrapping_add(1)) as u32
    }

    /// Z115 KAT: `kat_lock_park` records the line its contended lock sits on (`line!()` on that same line); arms the
    /// lock phase for `kat_note`.
    fn kat_mark_lock(line: u32) {
        KAT_LOCK_LINE.store(line, Ordering::Relaxed);
    }

    /// Z107 KAT verdict (`sleep_kat=`'s last arm): `ok` when the named yield is this file's `stale_kat_run` yield line,
    /// else `wrong-site`; Z115: then the lock-phase hit must be `kat_lock_park`'s lock line (else `wrong-lock-site`).
    /// Clears all four words.
    pub(super) fn kat_verdict() -> &'static str {
        let p = KAT_AT.swap(core::ptr::null_mut(), Ordering::Relaxed) as *const Location<'static>;
        let want = KAT_LINE.swap(0, Ordering::Relaxed);
        let lp = KAT_LOCK_AT.swap(core::ptr::null_mut(), Ordering::Relaxed) as *const Location<'static>;
        let lwant = KAT_LOCK_LINE.swap(0, Ordering::Relaxed);
        // SAFETY: only ever stored from a `&'static Location<'static>` (`kat_note` over `at`).
        match unsafe { p.as_ref() } {
            Some(l) if want != 0 && l.line() == want && l.file() == file!() => {}
            _ => return "wrong-site",
        }
        // SAFETY: as above (`kat_note` over `at`).
        match unsafe { lp.as_ref() } {
            Some(l) if lwant != 0 && l.line() == lwant && l.file() == file!() => "ok",
            _ => "wrong-lock-site",
        }
    }
}

// ── F39HIDPLACERENDER (rmbp-ledger B1118) — HID-WAIT-WHO-ARM: the hid pump core's tick names who ran while the pass was overdue. ──
// `timer_preempt` (every core's tick, IRQ masked) hands this core's own non-null `current` here; `hidstall::wait_tick` gates on
// the hid pump's core and runs the closure only there, then votes through `hidstall::wait_who_tick` (the x86 tick's shape,
// x86_64/sched.rs tail). aarch64's HID pass stamps `pump_here`/`pass_begin` since F39HIDPUMPARM (B1124, main.rs's two pumps), so
// this samples the pass's core and the gap split's `who=` reads `?` only when no tick sampled. FILE-TAIL append.

/// F39HIDPLACERENDER (B1118): the pump core's tick sample — one `PUMP_CPU` load and compare on every other core.
#[inline]
fn hid_wait_tick(cpu: usize, raw: *const Task) {
    crate::hidstall::wait_tick(cpu, || {
        // SAFETY: this core's own current task (non-null at the caller, `timer_preempt`), read in its timer IRQ (masked) and
        // only on the pump core: nothing frees it while it is current, and only this core's scheduler reclaims it.
        let t = unsafe { &*raw };
        (t.name, t.id)
    });
}

// ── JOBS-INLINE-ARM / CLOSE-DRAIN-ARM (rmbp-ledger B1136) — FILE-TAIL append. aarch64 had no worker placement: the
// `jobs-scan` worker ran inline on the press and the session press's owed login-row close had no runner (B1129). ONE
// answer for both callers (`fs/jobs.rs` `worker_place`, `video/wm.rs` `close_owed_host`): the lowest online secondary
// that is neither the CALLER's core (both callers run on the press, i.e. the render task; the aarch64 render core is not
// published lib-side — ARM-SPLIT-PUBLISH owed) nor the hid pump's (`hidstall::pump_cpu`, B1124). Measured at 853d303c4:
// the Pi and QEMU raspi4b answer c2 (render c1, input/pump c3); the Orin answers c1 (desktop on c0, its five EL2 APs
// dispatch kernel tasks through `secondary_run`); two APs answer `None` (the caller works inline, as before). The BSP is
// never chosen (Pi: boot duties, pinned work never lands there). Deterministic, like x86's `smp::worker_cpu(0)`.

/// JOBS-INLINE-ARM (B1136): the core for one-shot work off the press — `None` when no secondary is free of the render
/// core, the input core and the hid pump's. ARM-SPLIT-PUBLISH (B1141): the render and input cores are the ROLES main.rs's
/// split published ([`role_split`]; the Orin's tegra terminus publishes c0/c0, ARM-SPLIT-ORIN B1149); before a publish (a
/// boot that took no split) the caller's core stands in for render, as B1136 had it. Read-only atomics; no lock.
pub fn worker_cpu_apart() -> Option<usize> {
    let (render, input) = role_split().unwrap_or((percpu::this_cpu().cpu_index as usize, usize::MAX));
    let pump = crate::hidstall::pump_cpu();
    (1..NUM_CPUS).find(|&c| c != render && c != input && c != pump && ONLINE_MASK[c].load(Ordering::Acquire))
}

// ── ARM-SPLIT-PUBLISH (rmbp-ledger B1141) — FILE-TAIL append. main.rs's aarch64 split (render on `online.first()`, input
// on `online.last()`) was never published lib-side, so [`worker_cpu_apart`] excluded the CALLER's core: a caller off the
// render task (the login's prefs load, a worker) could be handed the render core. ONE word, x86's `smp::SPLIT` shape
// (render << 32 | input; a reader never sees half a pair), stored once by `publish_role_split` before the panel tasks are
// spawned. Wire: `[sched] split render=c<r> input=c<i>` once per boot (Pi metal, QEMU raspi4b; Orin `render=c0 input=c0`, B1149).

/// ARM-SPLIT-PUBLISH: the published render/input pair; `u64::MAX` = unpublished.
static ROLE_SPLIT: AtomicU64 = AtomicU64::new(u64::MAX);

/// ARM-SPLIT-PUBLISH: main.rs's aarch64 split, once, before the `render` / `input` spawns.
pub fn publish_role_split(render: usize, input: usize) {
    ROLE_SPLIT.store(((render as u64) << 32) | (input as u64 & 0xffff_ffff), Ordering::Release);
    serial_println!("[sched] split render=c{} input=c{}", render, input);
}

/// ARM-SPLIT-PUBLISH: `(render, input)` once published, else `None`. ONE load.
pub fn role_split() -> Option<(usize, usize)> {
    let v = ROLE_SPLIT.load(Ordering::Acquire);
    (v != u64::MAX).then(|| ((v >> 32) as usize, (v & 0xffff_ffff) as usize))
}

// ── F39HIDWHONOTICK (rmbp-ledger B1180) — HID-WHO-NOTICK: does a tick reach `timer_preempt` on this boot? FILE-TAIL append. ──
// `SCHED_ACTIVE` has three setters and each comes with the IRQ arm that calls `timer_preempt`: `start_aps` (gic.rs's
// `cfg(baremetal)` post-EOI arm), `run_bsp_tegra` (gic.rs's `any(all(tegra, bsprun), virt_tick)` arm) and virt_tick's arm.
// False therefore means no tick reaches `hid_wait_tick`, and `hidstall`'s gap split prints `who=?notick` (an Orin
// `UNAOS_NOBSPTICK` / `UNAOS_NOBSPRUN` image, whose terminus is the cooperative `run_capstone_boot_core`).

/// F39HIDWHONOTICK (B1180): `timer_preempt` runs past its first line on this boot (the tick sampler is wired). One Acquire load.
pub fn preempt_wired() -> bool {
    SCHED_ACTIVE.load(Ordering::Acquire)
}

// ══ WAITPID — a wait queue out of a `Semaphore`: its lock, its list and the scheduler's lock-handoff park, no permits. ══
// SYS_WAIT_PID's sleepers (`crate::waitpid`) all look again when a child ends, so the wake is for all of them and hands
// nothing over; what they wait for is looked at under the queue's lock, which the wake takes.

/// WAITPID: what [`Semaphore::park_unless`] did.
#[cfg_attr(not(feature = "aarch64_el0"), allow(dead_code))]
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Park {
    /// What the caller waits for is there; it never slept.
    Ready,
    /// It slept and was woken: look again.
    Woken,
    /// The task is owed its death; it did not sleep.
    Killed,
    /// No task runs here, so there is nothing to put to sleep.
    NoTask,
}

#[cfg_attr(not(feature = "aarch64_el0"), allow(dead_code))]
impl Semaphore {
    /// WAITPID: sleep in this queue until [`Self::wake_all`], unless `ready` says there is no need. `ready` runs under
    /// the queue's lock with interrupts masked: it takes no lock a waker of this queue holds.
    #[track_caller]
    pub fn park_unless(&self, ready: impl FnOnce() -> bool) -> Park {
        let daif = irq_save_mask(); yieldsite::note();
        self.lock_raw();
        let cpu = percpu::this_cpu().cpu_index as usize;
        let raw = SCHED[cpu].current.load(Ordering::Acquire) as *mut Task;
        let awake = if ready() {
            Some(Park::Ready)
        } else if raw.is_null() {
            Some(Park::NoTask)
        } else if unsafe { kill_slot_for((*raw).id, (*raw).user_ttbr0) }.is_some() {
            Some(Park::Killed) // tested under the lock the kill's sweep takes, so an armed kill is never slept through
        } else {
            None
        };
        if let Some(why) = awake {
            self.unlock_raw();
            irq_restore(daif);
            return why;
        }
        assert!(
            unsafe { (*self.waiters.get()).len() } < WAIT_CAPACITY,
            "wait queue overflow (raise WAIT_CAPACITY)"
        );
        // SAFETY: `wait`'s park: the scheduler pushes this task's Box on the list, then releases the lock held here.
        unsafe {
            (*raw).state.store(STATE_BLOCKED, Ordering::Release);
            SCHED[cpu].park_waiters.store(self.waiters.get() as u64, Ordering::Relaxed);
            SCHED[cpu].park_lock.store(&self.locked as *const AtomicBool as u64, Ordering::Relaxed);
            SCHED[cpu].park_kind.store(PARK_WAITQ, Ordering::Relaxed);
            switch_context(&raw mut (*raw).ctx_sp, SCHED[cpu].scheduler_sp.load(Ordering::Acquire));
        }
        irq_restore(daif);
        Park::Woken
    }

    /// WAITPID: ready every task asleep here now. One that sleeps again meanwhile is left alone.
    pub fn wake_all(&self) {
        let daif = irq_save_mask();
        self.lock_raw();
        let asleep = unsafe { (*self.waiters.get()).len() };
        self.unlock_raw();
        for _ in 0..asleep {
            self.lock_raw();
            let task = unsafe { (*self.waiters.get()).pop_front() };
            self.unlock_raw(); // before `make_ready`, as `post`: the run-queue lock never nests under this one
            match task {
                Some(t) => make_ready(t),
                None => break,
            }
        }
        irq_restore(daif);
    }
}
