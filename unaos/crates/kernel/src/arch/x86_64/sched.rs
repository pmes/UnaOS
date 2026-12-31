// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// Per-CPU, preemptive, round-robin scheduler for kernel threads (x86_64).
//
// Built on the SMP foundation already in place: per-CPU GDT/TSS/IST, x2APIC with a per-CPU LVT
// timer (vector `TIMER_VECTOR`), GS-based per-CPU data (`percpu::this_cpu()`), and the
// reschedule IPI (vector `IPI_VECTOR`). Each application processor (AP) runs its OWN scheduler
// loop and drains its OWN run queue; the BSP JOINS the scheduler too (`main.rs` `sched::run_bsp(0)`, the
// diverging tail of kernel_main — read at 1719fe54; this comment once said the BSP was not scheduled).
//
// Model (xv6-style). Every CPU has a private "scheduler context" — the stack it was already
// running on when it entered `run()`. A runnable kernel thread (a `Task`) is switched *into* by
// `switch_context`, runs until it yields (`yield_now`), is preempted (the timer tick), or
// finishes (`exit`), at which point control switches *back* to that CPU's scheduler context,
// which requeues or frees the task and picks the next one. Tasks are CPU-pinned: a task only
// ever runs on the CPU whose run queue it sits in, so the per-CPU GS base stays correct across a
// switch with no save/restore (there is no task migration yet).
//
// Correctness invariants (these were pinned by an adversarial design review; do not weaken them
// without re-deriving the proofs):
//   * `switch_context` saves/restores RFLAGS (pushfq/popfq), so the interrupt flag travels WITH
//     each context. Every switch-away happens with interrupts disabled, so every resume restores
//     IF=0; a task's "running with interrupts on" state is re-established explicitly (the
//     trampoline's `sti`, `yield_now`'s post-switch `sti`) or, for a preempted task, by the
//     timer handler's deferred `iretq`.
//   * `current` (the running task's raw pointer) is owned SOLELY by the scheduler loop. Interrupt
//     handlers may only READ it and flip the task's atomic `state`; they never requeue or free.
//     Exactly one `Box::from_raw` per `Box::into_raw`, performed only in `run()` after the switch
//     returns. The IPI handler is wake-only — it never context-switches.
//   * The run-queue spin lock is held only briefly, with IF=0, and never across a context switch.
//     A lock holder therefore cannot be preempted (IF=0 masks the timer/IPI) — no self-deadlock.
//   * The idle sleep is the atomic `sti; hlt` pair (`enable_and_hlt`); a wake (timer or IPI) that
//     was latched before the `sti` still fires the handler and returns past the `hlt`, and the
//     loop then re-checks the queue — so a `spawn`+IPI landing in the idle window is never lost.
//   * `Condvar::wait` holds the ONE sanctioned "release a sibling lock while holding a wait-queue
//     lock": it calls the user `Mutex`'s `Semaphore::post` while still holding the condvar's own
//     spin lock, immediately before the switch — inherent to atomically releasing the mutex and
//     blocking. The lock order is therefore `cv.locked -> mutex.sem.locked -> run-queue lock ->
//     heap`, and it is acyclic (nothing ever takes a wait-queue lock while holding a run-queue
//     lock). `notify_one`/`notify_all` must NOT add a second such nesting: they pop a waiter under
//     the condvar lock but call `make_ready` only AFTER releasing it (the `Semaphore::post`
//     discipline), so `notify_all` drains one waiter per lock acquisition.
//
// KERNEL-CLOCK layer (wall-clock timing): once `apic::calibrate` arms the local-APIC heartbeat at a
// real 1 kHz (`apic::TICK_HZ`), a tick is a millisecond, so `sleep_ms` is just `sleep_ticks` fed
// through `arch::ms_to_ticks`, and `JoinHandle::join_timeout` bounds a join by polling the
// completion `Semaphore` with the new non-blocking `Semaphore::try_wait` between `sleep_ticks` naps.
// `join_timeout` deliberately reuses ONLY the existing sleeper machinery (each nap is an ordinary
// `sleep_ticks`) — it adds no new park kind, no dual-deadline, and no lock-handoff, so none of the
// invariants above are touched. A timed-out joiner drops its handle while the joined task may still
// hold its own `done_sem` `Arc` clone, so a later `post()` into an empty waiter list stays sound
// (bumps the count on a soon-to-be-freed semaphore; no dangle, no leak).
//
// SCHED-POLISH layer (two §4 refinements, invariants above untouched):
//   * `effective_level` aging refinement (M1). A ready task carries a transient EFFECTIVE level
//     (`priority..NUM_PRIORITIES`) and always occupies `levels[effective_level]`. A FRESH enqueue
//     (`RunQueue::push`: spawn / wake) re-bases it to `priority`; the aging sweep (`RunQueue::age`)
//     bumps it up one on promotion; a RE-ENQUEUE after a dispatch (`RunQueue::requeue`: yield /
//     preempt) DECAYS it toward base by ONE level instead of resetting. So a task dispatched while
//     climbing under bursty load re-climbs at most one level, holding the starvation bound at
//     ~`AGE_TICKS` per level even when intermediate levels drain (the pre-refinement blow-up). The
//     field is owning-CPU-only + lock-protected exactly like `wait_ticks`; base `priority` stays the
//     immutable lock-free read for `poke_for`/`make_ready`/the dispatch publish.
//   * `Condvar::init_with_capacity(n)` (M2). The `WAIT_CAPACITY` (32) waiter-list reservation is now
//     per-`Condvar` (a `capacity` field, default 32, still exactly reserved by `init()`); `wait()`'s
//     alloc-free-park assert tracks the per-instance value. `RwLock::init_with_reader_capacity(n)`
//     threads it to the reader condvar (the writer queue + inner mutex keep the default), so a
//     `>32`-simultaneously-blocked-reader `RwLock` is constructible. `Condvar::new()` / `RwLock::new`
//     / `init()` behaviour is byte-identical to before.

use core::cell::UnsafeCell;
use core::marker::PhantomData;
use core::ops::{Deref, DerefMut};
use core::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicU64, AtomicU8, AtomicUsize, Ordering};

use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::sync::Arc;
use lazy_static::lazy_static;
// Aliased so the public `Mutex<T>` (a sleeping mutex, below) can own the nicer name. This spin
// lock guards the internal run/sleeper queues only.
use crate::sync::Mutex as SpinMutex;

use crate::arch::gdt::MAX_CPUS;
use crate::arch::{apic, percpu};

/// Per-task kernel stack. 16 KiB is generous for kernel threads (the deepest thing they do is
/// `serial_println!` formatting); bump if a workload needs more.
///
/// RENDSTACK: still the BLANKET, and still not to be raised. Raising it charges every kernel task
/// in the system for one path's frame chain; a path that outgrows it takes a right-sized stack of
/// its own through [`spawn_stack`] with the measurement that sized it. This is the aarch64 note on
/// `spawn_stack` verbatim, and it is the trade the Pi settled after dsktp boot 11.
const TASK_STACK_SIZE: usize = 16 * 1024;

/// The kernel stack of a ring-3 task (and of each of its threads): every syscall it makes runs here, the window verbs
/// down to the compositor's paint included. Measured at 16 KiB: `bg-user` (STAT.ELF, a window created, raised, tiled and
/// killed) kept 1024 B, exactly `stacks::FLOOR`, so one more frame or one deeper interrupt was the guard page.
const USER_TASK_STACK_SIZE: usize = 32 * 1024;

/// RENDSTACK — the GUARD SPAN below every x86 kernel stack, one 4 KiB page wide.
///
/// It is a POISONED span, not an unmapped page, and that is a measurement rather than a
/// preference. Every x86 kernel stack is an individual heap allocation (`alloc::vec![0u8; ..]`
/// in [`spawn_inner`], [`spawn_user_inner`] and [`spawn_user_thread`]); the kernel runs on the
/// firmware's IDENTITY map with `physical_memory_offset == 0` (`arch/x86_64/memory.rs::init`) and
/// the heap is a plain window inside it (`allocator::HEAP_SIZE`, 256 MiB, carved from the first
/// >=16 MiB Usable region). Unmapping a 4 KiB hole inside that window cannot work here for three
/// independent reasons, any one of which is sufficient:
///   1. the global allocator is `linked_list_allocator::Heap`, which writes its free-list `Hole`
///      node INTO the start of a block on `dealloc` — and the start of a stack block would be the
///      guard. Every task teardown would fault inside the allocator, with the heap lock held.
///   2. the identity map is the FIRMWARE's, and a 4 KiB hole inside a 2 MiB leaf needs that leaf
///      split — for a region that also backs xHCI rings and e1000 descriptors handed to devices as
///      physical==bus addresses. The unmap is not local to the stack.
///   3. a kernel-space unmap needs a cross-core TLB shootdown. This tree has core-local `invlpg`
///      plus the `AS_GEN` generation counter for USER leaves only; there is no kernel shootdown.
/// So the guard is the aarch64 `STACK_REDZONE` shape (`arch/aarch64/sched.rs:41`), widened to a
/// page: filled with [`GUARD_FILL`], and read by [`guard_state`] at two bytes — the span's TOP
/// byte (the first thing a dipping SP touches) and its BOTTOM byte (the guard exhausted). It is
/// UNGATED: it is the protection, not the instrument, so it is present in every x86 image.
pub const STACK_GUARD: usize = 8192; // SMALLFIX M6 (STACKGUARD, B380): TWO pages, so a whole page-aligned 4 KiB page always lies inside the span whatever the allocator's alignment — that page is UNMAPPED (`stackguard.rs`; the three reasons above are answered there and in `memory::stack_guard_page`), the rest stays the poisoned absorber. Usable sizes unchanged.

/// RENDSTACK — the guard byte. Arbitrary, but must not be a plausible zeroed-frame byte (0x00) or
/// a plausible pointer byte, so a partially-overwritten guard cannot read as intact. Same value as
/// the aarch64 twin, so one reader knows both.
const GUARD_FILL: u8 = 0x5A;

/// RENDSTACK — the high-water paint byte, `witness`-gated exactly like the aarch64 `STACK_POISON`.
/// A fresh stack's usable span is painted with it at spawn; the deepest point the task EVER reached
/// is the first byte from the low end that is no longer this value. Poison destroyed stays
/// destroyed, so the reading is a lifetime high-water and a probe placed after a call still reports
/// the subtree that call reached. Media builds (`./arroyo esp-x86`) carry none of it.
#[cfg(feature = "witness")]
pub const STACK_POISON: u8 = 0xAB;

/// RENDSTACK — the right-sized kernel stack for the x86 RENDER path, and the only caller of
/// [`spawn_stack`] in the tree today. 32 KiB. It agrees with the Pi's `PUMP_PATH_STACK_SIZE` /
/// `RENDER_STACK_SIZE` / `U7_LAUNCH_STACK_SIZE`, and that agreement is a CHECK on the number, not
/// the source of it — the number comes from this arch's own wire:
///
///   * MEASURED, x86, `UNAOS_WC=1 UNAOS_QUARRY=1 UNAOS_QEMU_FULL=1 ./arroyo test 120` at the
///     BLANKET 16 KiB — 16 `:: STACK:` lines over a 145.5 s capture: `render` climbs 6552 -> 6704
///     and then PLATEAUS at **`high=15600 of 16384`** for the last 13 dumps. **784 bytes of
///     headroom, 95.2 % of the stack consumed** — and that is the ORDINARY pass. This leg presses
///     nothing: it arms no pointer typist (`UNAOS_XHCIHUB`), so no `[dock] press` is delivered and
///     the QUARRYX86-2 chain this arc is named for IS NOT IN THAT NUMBER. 16 KiB was not "about to
///     become" too small; it was already spent.
///   * THE CHAIN THAT IS NOT IN IT, enumerated on the Pi's armed ELF for the identical
///     `quarry::open()` body (`main.rs`, the `PUMP_PATH_STACK_SIZE` block): the frames BELOW the
///     click router are `wc_click_route` 288 + `quarry::live::open` 928 + the deeper of its two
///     subtrees (repaint 992 + text 1232 + `wm::create_at` 64 + `wm::composite` 6736 = 9024,
///     against the listing side's 4224) = **10240 B**, itself a floor — it counts no leaf below
///     `composite` and no preemption frame. Cross-arch, so a bound and not a substitute for the
///     x86 reading; it is the only enumeration of this chain that exists.
///   * SO: 32768 - 15600 = **17168 B left above the measured pass**, 1.7x that 10240 B chain, and
///     32 KiB is 2.1x the measured pass. The same arithmetic at 16 KiB gives **-9456 B**: the
///     first dock press on this arch runs ~9.2 KiB past its floor.
///   * CORROBORATED at the NEW size, which is the check that the 15600 was a depth and not an
///     artefact of the stack it was read on: the same command at 32 KiB reports
///     **`high=15536 of 32768`** (20 dumps, 120.5 s wall, rc=0). Two independent runs on two
///     different stack sizes agree to **64 bytes** — a saturating gauge cannot do that, so the
///     reading is real and `headroom=17232` (52.6 %) is a true margin rather than an unsampled one.
///
/// ⚠ THE READING IS A LOWER BOUND ONCE IT SATURATES. [`stack_high_water`] scans UP from the usable
/// base, so `high <= size` by construction — a pass that stopped exactly at the floor and one that
/// ran past it both print `high=<size> of <size>`. 15600 is unsaturated and is therefore a real
/// depth; any FUTURE reading at the size is a floor, and the answer to one is a bigger number plus
/// the guard's own verdict, never a re-argued guess off a pegged instrument.
///
/// X86STACKPAPER (SR10335): 64 KiB. The numbers above are of ordinary passes; the deepest road by calls is 46,560 B (a line from
/// the serial door that sets a GIF as the wallpaper).
pub const RENDER_PATH_STACK_SIZE: usize = 64 * 1024;

/// Preemption quantum, in local-APIC timer ticks. After this many ticks a running task is
/// preempted and rotated to the back of its run queue. Small so round-robin sharing is visible.
///
/// `pub` so a fixture that must observe N PREEMPTIONS sizes its window from the scheduler's own
/// quantum rather than restating it (U3.5's property-(c) window, `syscall::U3_5_OBS_IRQS`). A second
/// copy of this number is exactly the kind of constant that survives a change to this one.
pub const QUANTUM_TICKS: u32 = 4;

/// Priority aging (anti-starvation). A ready task that has WAITED in the run queue this many local
/// ticks without being dispatched is promoted one effective level toward the top (its base priority
/// is unchanged). Repeated, a low task under continuous higher-priority load climbs to parity with
/// the load and runs; on dispatch it DECAYS one effective level (not all the way to base — the
/// `current_level`/`effective_level` refinement, see `RunQueue::requeue`/`age`), so it re-climbs at
/// most one level per turn. This holds the starvation bound at ~`AGE_TICKS` per level the task must
/// climb EVEN under bursty mixed load where intermediate levels drain (before the refinement a
/// dispatch at an intermediate level re-based the whole climb, making the bound finite-but-larger).
const AGE_TICKS: u32 = 16;

/// How often the scheduler runs the aging sweep, in local ticks. Kept well below `AGE_TICKS` so the
/// one-promotion-per-sweep cap never binds in steady state (a sweep accrues elapsed credit and
/// carries any surplus past `AGE_TICKS` to the next sweep, so coarse/late sweeps lose no credit).
const AGING_INTERVAL: u64 = 4;

/// Pre-reserved run-queue capacity per CPU. Sized so steady-state `push_back` never reallocates
/// (which would take the heap lock while the run-queue lock is held). Exceeding it is still
/// correct — the heap lock is always innermost — but avoid it.
const RUNQ_CAPACITY: usize = 64;

/// Pre-reserved waiter capacity per `Semaphore`. The scheduler pushes a blocked task's Box into the
/// waiter list WHILE holding the semaphore's spinlock (the lock-handoff); if that push reallocated
/// it would take the heap lock UNDER the semaphore lock — a lock-ordering inversion that can
/// deadlock a concurrent `post()`. So the waiter list is pre-reserved and `wait()` asserts it never
/// exceeds this, making the park-side push provably allocation-free.
const WAIT_CAPACITY: usize = 32;

/// RFLAGS planted in a fresh task's initial frame: reserved bit 1 set (always 1), IF=0, DF=0.
/// The task starts masked; its trampoline enables interrupts explicitly.
const INITIAL_RFLAGS: u64 = 0x0000_0002;

/// RFLAGS.IF (interrupt-enable, bit 9). U3.5: OR'd into a PREEMPTIBLE ring-3 task's `iretq` RFLAGS so
/// the timer can evict it; a cooperative (default) ring-3 task keeps IF clear and runs to completion.
const RFLAGS_IF: u64 = 1 << 9;

/// U3.5: external-termination handshake for a PREEMPTIBLE ring-3 task that never yields (a spinner).
/// A cooperative task exits via `sys_exit`; a never-syscalling one can only be stopped by the
/// scheduler REAPING it at a preemption boundary. The requester sets `requested`; the scheduler, on
/// the task's next switch-back, tears its address space down, drops it, and sets `reaped`. Shared by
/// `Arc` (exactly like `Task::done_sem`) so it outlives the dropped `Task` — the requester keeps a
/// clone across the request/reap window.
///
/// TEARDOWN-1 — "at a preemption boundary" was the whole defect. A kill was ARMED and then delivered
/// only from `run()`'s READY arm, i.e. only to a task that switched back yielded-or-preempted. A task
/// PARKED in a kernel wait switches back BLOCKED, never reaches that arm, and — if nothing ever wakes
/// it — never reaches any arm at all: `bg_kill` reported "kill armed — the task retires at its next
/// preemption" forever, and the row, the address-space slot and the compositor window it owned were
/// immortal. That is what the WINX-2 kill leg timed out on.
///
/// The kill is now delivered at THREE boundaries, and arming REACHES a parked target rather than
/// waiting for one:
///   * [`kill_check_current`] — the syscall boundary. A killed task retires at its next syscall
///     return, which for any program that talks to the kernel at all is the prompt case.
///   * `run()`'s READY arm — unchanged, and still the only boundary a never-syscalling spinner has.
///   * [`kill_wake_parked`] — called from `request` itself, so a target already parked on a futex or
///     a sleep is EVICTED through that park kind's own wake path (`make_ready`, exactly as
///     `futex_wake` / `drain_due_sleepers` do) and so arrives at the syscall boundary above. Nothing
///     mutates scheduler state behind a park's back: the eviction takes precisely the lock the
///     matching wake already takes, in the same order, and re-readies outside it.
/// The converse race — arm, THEN park — is closed at the two park sites (`futex_wait`, and the
/// PARK_SLEEP arm of `park_blocked`) by testing the flag under the very lock that publishes the Box
/// into its wait structure. That is what makes the pair lossless rather than merely likely: the
/// arming store precedes the eviction scan, and the scan takes that same lock, so a parker whose
/// under-lock test reads `false` is guaranteed to have published before the scan can look.
pub struct KillSwitch {
    requested: AtomicBool,
    reaped: AtomicBool,
}

impl KillSwitch {
    /// A fresh, un-requested kill switch. `const` so a fixture can build one before the Arc.
    pub const fn new() -> Self {
        KillSwitch { requested: AtomicBool::new(false), reaped: AtomicBool::new(false) }
    }
    /// Request termination at the target's next kill boundary (idempotent).
    ///
    /// TEARDOWN-1: arming also EVICTS a target that is already parked in a kernel wait, strictly after
    /// the publishing store above (so the eviction scan's under-lock test cannot read a stale `false`).
    /// Arming and evicting are one operation deliberately — there is no way for a caller to arm a kill
    /// without reaching a parked target, which is exactly the hole this closes.
    pub fn request(&self) {
        self.requested.store(true, Ordering::Release);
        let evicted = kill_wake_parked();
        if evicted > 0 {
            serial_println!(
                "[killbound-x86] kill armed — {} task(s) evicted from a kernel wait to reach a kill boundary",
                evicted
            );
        }
    }
    /// True once the scheduler has reaped the task (torn its address space down + dropped it).
    pub fn is_reaped(&self) -> bool {
        self.reaped.load(Ordering::Acquire)
    }
    fn is_requested(&self) -> bool {
        self.requested.load(Ordering::Acquire)
    }
    fn mark_reaped(&self) {
        self.reaped.store(true, Ordering::Release);
    }
}

impl Default for KillSwitch {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------------------------
// Task
// ---------------------------------------------------------------------------------------------

// Task state, as a `u8` behind an atomic (a handler on this CPU writes it while the scheduler
// reads it; making it atomic keeps that well-defined and future-proofs migration).
const STATE_READY: u8 = 0;
const STATE_RUNNING: u8 = 1;
const STATE_FINISHED: u8 = 2;
/// Parked: off every run queue, waiting in a semaphore's waiter list or the per-CPU sleeper list
/// until woken (`Semaphore::post` / a sleep deadline). The scheduler parks the Box per the
/// blocking task's "park action" (below) instead of requeuing it.
const STATE_BLOCKED: u8 = 3;

// What the scheduler should do with a task that switched back in the BLOCKED state — set by the
// blocking primitive (under IF=0) just before it switches, read-and-cleared by `run()` after the
// switch (same CPU, sequential; `switch_context` is the barrier).
const PARK_NONE: u8 = 0;
const PARK_WAITQ: u8 = 1; // hand the Box to a wait queue, then release that queue's lock
const PARK_SLEEP: u8 = 2; // push the Box onto this CPU's sleeper list with a wake deadline

/// Number of scheduling priority levels. A CPU always runs a ready task of the HIGHEST non-empty
/// level; within a level scheduling is round-robin (FIFO). Higher number = higher priority.
pub const NUM_PRIORITIES: usize = 4;
/// Convenience priority levels (any `0..NUM_PRIORITIES` is valid; out-of-range is clamped).
pub const PRIO_LOW: u8 = 0;
pub const PRIO_NORMAL: u8 = 1;
pub const PRIO_HIGH: u8 = 2;
pub const PRIO_RT: u8 = 3;
/// Sentinel for `SchedCpu::current_prio` meaning "no task running" (CPU idle). Compares below any
/// real priority so a newly-ready task always wakes an idle core.
const PRIO_IDLE: u8 = u8::MAX;

/// A kernel thread. Owned as `Box<Task>`: it lives in exactly one place at a time — a run queue
/// (`Box` in the `VecDeque`), or "running" (the `Box` leaked to a raw pointer in `current`).
pub struct Task {
    id: u64,
    /// Human-readable label, for the `sched` shell command and logs.
    #[allow(dead_code)]
    name: &'static str,
    /// `STATE_*`. Written by the owning CPU's handlers/scheduler only.
    state: AtomicU8,
    /// Saved stack pointer (the whole register context lives on the stack `switch_context` built).
    ctx_rsp: u64,
    /// Owns the stack memory; freed when the task is dropped (on the `Finished` path).
    #[allow(dead_code)]
    stack: Box<[u8]>,
    entry: fn(usize),
    arg: usize,
    /// Logical CPU this task is pinned to (only read by a `debug_assert`, hence the allow).
    #[allow(dead_code)]
    cpu: u32,
    /// BASE scheduling priority (`0..NUM_PRIORITIES`, higher = more urgent). IMMUTABLE after spawn,
    /// so it is safe to read lock-free from any CPU (the preemption decision when waking/spawning).
    /// Aging never touches this — it only transiently raises the *level* a task sits in (below).
    priority: u8,
    /// Ticks this task has WAITED in a run queue since its last enqueue, for priority aging. Touched
    /// ONLY under the owning CPU's run-queue spinlock (zeroed by `RunQueue::push`/`requeue` on every
    /// enqueue, accrued + consumed by `RunQueue::age` on that CPU). NEVER read cross-CPU — unlike
    /// `priority`, it is mutable and lock-protected, so it must not be read off the owning CPU.
    wait_ticks: u32,
    /// Transient EFFECTIVE level this task currently sits at in the run queue (`priority..NUM_PRIORITIES`).
    /// The refinement over plain reset-on-dispatch aging: a task always occupies `levels[effective_level]`,
    /// and the run-queue placement operations keep this field == that index. A FRESH enqueue
    /// (`RunQueue::push`, i.e. spawn / wake) re-bases it to `priority`; the aging sweep (`RunQueue::age`)
    /// bumps it up one on promotion; a RE-ENQUEUE after a dispatch (`RunQueue::requeue`, i.e. yield /
    /// preempt) DECAYS it toward base by one level rather than all the way — so an intermediate dispatch
    /// no longer erases a multi-level promotion, tightening the starvation bound (see `RunQueue::age`).
    /// Same discipline as `wait_ticks`: lock-protected, owning-CPU-only, NEVER read cross-CPU (the base
    /// `priority` — not this — is what `poke_for`/`make_ready`/the dispatch publish read lock-free).
    effective_level: u8,
    /// Completion signal for `join()`, or `None` for a fire-and-forget task. A joinable task carries
    /// a clone of the same `Arc<Semaphore>` (0 permits) held by its `JoinHandle`; the trampoline
    /// `post()`s it after `entry` returns. The Arc — not a `'static` lifetime — keeps the semaphore
    /// alive across the park/post window (see `JoinHandle`). Read (never moved) by the trampoline
    /// through the raw `current` pointer; dropped when `run()` drops the Box on the Finished path.
    done_sem: Option<Arc<Semaphore>>,
    /// U1a: ring-3 entry point + initial user rsp. Non-zero only for `is_user` tasks made via
    /// `spawn_user`: such a task's initial frame lands in `user_task_trampoline`, which `iretq`s to
    /// ring 3 at `user_entry` with rsp = `user_rsp`. 0 / unused for ordinary kernel tasks.
    user_entry: u64,
    user_rsp: u64,
    /// U3: this task's private CR3 (per-process PML4 physical base), or 0 to run in the SHARED kernel
    /// address space (the default — U1a/U1b/U2 keep 0). When non-zero, `user_task_trampoline` installs
    /// it before the `iretq` to ring 3, and `exit` restores the kernel CR3 + frees the slot on
    /// teardown. Ring 3 is cooperative (IF-masked), so one CR3 covers the task's whole ring-3 run.
    user_cr3: u64,
    /// U3.5: preemptible ring 3. When true, `user_task_trampoline` drops to ring 3 with RFLAGS.IF
    /// SET, so the timer can preempt this task and other work shares its core (the DoS fix). The
    /// default `false` (U1a/U1b/U2/U2.5/U3) keeps IF clear — cooperative, run-to-completion FIFO — so
    /// those fixtures stay byte-identical. Preemptible: the U3.5 spinner, and — knob-on
    /// (`s4_sync_storage()`) — the u6gx cooperative-spin fixtures (a non-preemptible spinner on the
    /// storage service task's core would starve a cross-core live created read; see STOR-1 S5).
    preemptible: bool,
    /// U3.5: external-kill handshake for a `preemptible` task that never yields, or `None` (every
    /// other task). The scheduler checks it on switch-back and REAPS the task (address-space teardown
    /// + drop + mark reaped) instead of requeuing. An `Arc` (like `done_sem`) so the requester's clone
    /// keeps it alive after the Box is dropped.
    kill: Option<Arc<KillSwitch>>,
    /// SMPBAL-X86: `true` = an idle core may STEAL this task out of its run queue ([`try_steal`]);
    /// `false` = it is PINNED to `cpu` and never migrates. The PIN CONTRACT: set once at spawn as
    /// `requested_cpu == CPU_AUTO`, so a caller that named a core gets exactly the core it named,
    /// forever, and only a caller that said "place me" is eligible to be re-placed later. Every
    /// pre-existing spawn site in the tree names a core, so all of them stay pinned and behave as
    /// before this arc — including render / input / usb-pump, which is why `SCHED-X86 PLACE-CHECK`
    /// needs no exemption and must not be given one.
    ///
    /// Read only under the owning run-queue's lock (`RunQueue::steal_one`); never mutated — the
    /// stealer re-homes `cpu`, not this. Unlike aarch64, ring-3 tasks are NOT categorically excluded:
    /// x86 has no ASID and no per-`(core, slot)` residency table, so `cpu` is a pure policy field on
    /// this arch. See `steal_one` for the one class that IS excluded, and `AS_GEN` in `memory.rs` for
    /// the TLB obligation migration creates here.
    steal_ok: bool,
    /// VUGSPREAD: how many times [`try_steal`] has MIGRATED this task since it was spawned.
    ///
    /// Written only by the thief, at step 3 of the steal protocol, where it owns the popped Box
    /// exclusively — so it needs no atomicity and no lock beyond the pop's own.
    ///
    /// It exists because a moves COUNT cannot tell balancing from ping-pong, and that distinction is
    /// the whole lesson aarch64 paid three arcs for. A fleet that SETTLES shows several distinct
    /// tasks each migrating once; a fleet that THRASHES shows one task's counter climbing. The
    /// per-steal witness prints it, and [`STEAL_REMIGS`] counts the steals that found it already
    /// non-zero — so the churn question survives past `STEAL_LOG_MAX`, on the rollup, rather than
    /// going quiet exactly when a long run would start to answer it.
    ///
    /// It is a LIFETIME TALLY and nothing else. From GR27 until SPREADSETTLE it was ALSO policy
    /// input — [`steal_cooldown_ms`] scaled the re-steal window by it — and that dual role is the
    /// defect SPREADSETTLE removes: a lifetime tally can only climb, so the window it drove could
    /// only saturate, and every long-lived task ended up permanently parked at the terminal 256 ms.
    /// Policy now reads [`Task::steal_esc`], which decays. This field keeps counting forever, for
    /// the witness, exactly as it always did.
    migrations: u32,
    /// SPREADSETTLE: this task's ESCALATION LEVEL for [`steal_cooldown_ms`] — `0..=STEAL_COOLDOWN_ESC_CAP`
    /// — the policy half that [`Task::migrations`] used to carry and structurally could not.
    ///
    /// It goes UP by one on every migration and DOWN by one for each full cooldown window the task
    /// has served sitting still ([`decayed_esc`]), so it measures the task's RECENT churn rather
    /// than its lifetime history. That is the distinction the brake needs and a lifetime tally
    /// cannot make: a task that ping-pongs is by definition re-stolen INSIDE its window, so it never
    /// serves a window and never decays — while a task that has held one home for half a second has
    /// by construction no ping-pong to damp, and must not be charged the terminal window for churn
    /// it has stopped exhibiting.
    ///
    /// Same write discipline as `migrations`: thief-only, at step 3 of the steal, where the popped
    /// Box is exclusively owned. CLAMPED to `STEAL_COOLDOWN_ESC_CAP` on write — that clamp is what
    /// bounds [`decayed_esc`]'s walk to four iterations, and it costs nothing, because the ladder
    /// saturates there anyway. The COOLDOWN TEST itself still reads this field raw and shifts once,
    /// with no walk at all (see [`decayed_esc`] for why decay can never change the test's answer).
    steal_esc: u32,
    /// VUGSPREAD-COOL: `arch::ms()` at this task's LAST migration (`0` = never migrated). The
    /// ping-pong brake for the RUNNING-victim floor reads it: a task stolen less than its
    /// escalating cooldown window ago ([`steal_cooldown_ms`], base [`STEAL_COOLDOWN_MS`], scaled by
    /// this task's own `migrations` history) is left where it is, so a freshly-stolen vug runs on
    /// its new home before another idle core may yank it back — longer each time it is re-stolen.
    ///
    /// Denominated in `ms()`, NOT `now_cycles()`, on purpose — the stamp is written by one thief core
    /// and read by another, and `rdtsc` is per-core (the same cross-core hazard the `busy_pct` contract
    /// and `pick_cpu`'s `live=0` note guard against); `ms()` (`APIC_TICKS`) is globally coherent, so
    /// `ms() - migrate_ms` is a sound cross-core elapsed. Written by the thief at step 3 of the steal,
    /// under the pop's own lock where it owns the Box exclusively (same discipline as `migrations`);
    /// read under the victim's lock in [`RunQueue::steal_one`]. A NEVER-migrated task carries `0`, and
    /// `ms() - 0` is always past the cooldown, so the FIRST corrective steal of any task is never
    /// delayed — only a re-steal within the window is.
    migrate_ms: u64,
    /// VUGSPREAD (review F16): this task's core came from a RING-3 PLACEMENT HINT — the `place`
    /// argument of `SYS_THREAD_SPAWN`, resolved by the kernel to an index. True for exactly the
    /// population that the pin contract used to freeze and this arc released; false for every kernel
    /// spawn site and for `CPU_AUTO` processes, which were already movable.
    ///
    /// Attribution only. It is never read on a scheduling path — `steal_ok` alone governs
    /// eligibility, and giving this field any authority would quietly recreate the two-class
    /// distinction the arc removed.
    hint_placed: bool,
    /// FPU (rmbp-ledger B666): this task's x87/SSE register file as a 512-byte FXSAVE image, 16-aligned
    /// (`FpuArea` is `align(16)`, so the `Box<Task>` is). Live in the registers while the task runs;
    /// `fpu::switch_out` saves it here at every switch-back and `fpu::dispatch` restores it at every
    /// dispatch, on whichever core that is. Only ring-3 tasks use it (kernel code is soft-float).
    fpu: fpu::FpuArea,

    // ── R1 / rtpi: PRIORITY-INHERITANCE state (feature-gated so a knob-off `Task` is byte-identical) ──
    //
    // RECLAMATION-SAFE BY DESIGN (review BLOCKER fix): the DONATION does NOT live on this Task — a
    // Task box is freed by `run()` the instant it exits, so a donor on another CPU that held a raw
    // pointer to it would use-after-free. Instead the donation lives on the LONG-LIVED lock (a
    // blockable `Mutex` is `'static`): each held lock's [`PiCtl::boost`] carries the inherited floor,
    // and this task's EFFECTIVE priority folds in the boost of every lock it holds (see `sched_prio`).
    // A donor therefore only ever touches `PiCtl`s (never a `Task`), and this task only ever reads
    // `PiCtl`s of locks IT holds — both live for the whole access. See the "R1 / rtpi" block.
    //
    /// `PiCtl` addresses of the PI locks this task currently HOLDS (0 = empty slot). `sched_prio`
    /// folds in each held lock's `boost`. Written only by this task on its own CPU (acquire adds,
    /// release removes). Bounded: a task holding more than `PI_HELD_MAX` PI locks at once drops the
    /// overflow from this set, which loses TWO things for the overflowed lock — its `boost` is not
    /// aggregated into this task's own priority, and (because `pi_held_set_waits` iterates only this
    /// set) its `owner_waits` uplink is never published, so TRANSITIVE propagation through it is
    /// severed. Direct donation to the lock itself still lands. A documented cap, never a safety
    /// issue.
    #[cfg(feature = "rtpi")]
    held: [AtomicU64; PI_HELD_MAX],
}

impl Task {
    /// SMPBAL-X86: a COOPERATIVE ring-3 task — one that drops to ring 3 with RFLAGS.IF clear and
    /// therefore runs to completion with the timer masked. `user_entry != 0` is what makes a task
    /// ring-3 (a kernel task leaves it 0 and is `preemptible == false` too, which is why both terms
    /// are needed). Such a task must never run on core 0: `timer_interrupt_handler`'s `cpu_index == 0`
    /// arm is the sole advancer of `APIC_TICKS`, so masking the timer there freezes `arch::ms()` for
    /// the machine.
    #[inline]
    fn is_cooperative_user(&self) -> bool {
        self.user_entry != 0 && !self.preemptible
    }
}

/// R1 / rtpi — a task's EFFECTIVE scheduling priority: the base `priority` raised by the inherited
/// floor of every PI lock it holds. This is the number every placement / preemption decision
/// consumes, so a task that holds a lock a higher-priority task is blocked on is enqueued, dispatched
/// and protected-from-preemption at the inherited level, not its base.
///
/// RECLAMATION-SAFE: the boost is read from the HELD LOCKS, not written onto the task. Each `held`
/// slot is a `PiCtl` address inside a lock this task currently holds; a blockable `Mutex` is
/// `'static`, so the `PiCtl` outlives every access — there is no freed-Task hazard here (this runs on
/// tasks the caller owns: a `Box` under the run-queue lock, or `current`). Owning-task reads its own
/// `held`; a donor never calls this.
///
/// KNOB-OFF BYTE-IDENTITY: this exists ONLY in the `rtpi` build. Each of its four call sites is
/// `#[cfg]`-paired with the original `task.priority` expression the site used before this arc, so a
/// knob-off build's source — and therefore its codegen — is token-for-token the pre-arc scheduler.
#[cfg(feature = "rtpi")]
#[inline]
fn sched_prio(task: &Task) -> u8 {
    let mut p = task.priority;
    for slot in task.held.iter() {
        let ctl = slot.load(Ordering::Relaxed);
        if ctl != 0 {
            // SAFETY: `ctl` addresses a `PiCtl` inside a lock this task holds; a blockable `Mutex` is
            // `'static`, so the `PiCtl` is live for this read.
            let b = unsafe { (*(ctl as *const PiCtl)).boost.load(Ordering::Relaxed) };
            if b > p {
                p = b;
            }
        }
    }
    p
}

// ---------------------------------------------------------------------------------------------
// Per-CPU scheduler state
// ---------------------------------------------------------------------------------------------

/// One CPU's scheduler bookkeeping. All interior-mutable (atomics), so the array is a plain
/// immutable `static` — no `static mut`, no lock for the fields themselves.
struct SchedCpu {
    /// Saved rsp of this CPU's scheduler/idle context (written by `switch_context` when the
    /// scheduler switches into a task; read to switch back). Write-before-read: the first switch
    /// targeting it is always the save side, so the initial 0 is never loaded into rsp.
    scheduler_rsp: AtomicU64,
    /// Raw `*mut Task` of the task currently running on this CPU, or 0. Owned by `run()`.
    current: AtomicU64,
    /// Ticks remaining in the current task's quantum.
    quantum: AtomicU32,
    /// Set when the running task should be preempted at the next safe point (quantum expiry, or
    /// an explicit reschedule request — e.g. a higher-priority task became ready). Single signal.
    need_resched: AtomicBool,
    /// Priority of the task currently running here, or `PRIO_IDLE` if none. Set on dispatch, reset
    /// on switch-back. Read (best-effort, Acquire) by a waker/spawner on another CPU to decide
    /// whether the newly-ready task outranks what's running and should preempt it.
    current_prio: AtomicU8,
    /// SCHEDUAF (2026-08-27) — the ID of the task currently running here, or 0 for "no task" (task
    /// ids start at 1, so 0 is never a live id). The tid twin of [`Self::current_prio`], and the x86
    /// mirror of aarch64's `CUR_TID`: published by the OWNING core at the dispatch site beside the
    /// `current_prio` store, cleared beside the `PRIO_IDLE` reset — BEFORE the `Box::from_raw` +
    /// drop that may follow — so a cross-core reader can name the running task WITHOUT dereferencing
    /// `current`.
    ///
    /// WHY: [`current_task_id`] originally loaded `current` and dereferenced `.id` from an arbitrary
    /// caller-named CPU. `current` is a raw `*mut Task` whose Box `run()` reclaims on switch-back;
    /// nothing synchronizes a foreign reader against that free, and the `sched`/`ps` shell caller
    /// runs preemptible — a use-after-free read with a preemption-widened window, found by the
    /// 2026-08-27 adversarial landing panel (the aarch64 twin had the identical defect). Racy by
    /// construction and benign, exactly as `current_prio` is: at worst a reader catches a core
    /// between dispatch and clear and reports a tid that has just stopped running — a bounded wrong
    /// number in one operator table, never a read of freed memory.
    current_tid: AtomicU64,
    /// "Park action" for a task switching back BLOCKED: `PARK_*`. Set by the blocking primitive
    /// before its switch, read-and-cleared by `run()` after. Same-CPU sequential, so `Relaxed`
    /// is sufficient (`switch_context` is the memory barrier between writer and reader).
    park_kind: AtomicU8,
    /// PARK_WAITQ: the wait queue's `*mut VecDeque<Box<Task>>` (the scheduler pushes the Box here).
    park_waiters: AtomicU64,
    /// PARK_WAITQ: the wait queue's `*const AtomicBool` lock (the scheduler releases it after the
    /// push — the lock-handoff that makes the wakeup lost-proof).
    park_lock: AtomicU64,
    /// PARK_SLEEP: the wake deadline, in this CPU's local timer ticks.
    park_deadline: AtomicU64,
    /// SMPBAL-X86: the `memory::as_gen()` value at which this core last UNCONDITIONALLY reloaded CR3,
    /// i.e. the generation of user page-table state its TLB is known to be consistent with. Written
    /// and read only by this core's `run()` at IF=0, so `Relaxed` is sufficient; the ordering that
    /// matters is on `AS_GEN` itself, which the mutating side publishes `AcqRel`.
    ///
    /// The initial 0 is deliberately BELOW the initial `AS_GEN` of 1, so a core's very first dispatch
    /// always takes the reload arm. That costs one `mov cr3` per core per boot and removes the need to
    /// reason about whether the pre-scheduler CR3 was ever validated.
    cr3_gen: AtomicU64,
    /// VUGSPREAD: the CR3 this core's SCHEDULER last installed — a shadow of the live register, kept
    /// so the dispatch site can count the address-space switches a migration causes without reading
    /// CR0/CR3 a second time per dispatch.
    ///
    /// INTROSPECTION ONLY, and that is load-bearing: the real skip decision is still
    /// `switch_cr3_if_needed`'s HARDWARE compare against the live register. This shadow only decides
    /// whether a counter is bumped, so a drift costs a miscount and can never install a wrong root.
    ///
    /// It is nevertheless exact, because every CR3 mutation on this arch is either a sched.rs site
    /// that maintains it (the two dispatch arms, `exit`'s teardown restore, `reap_killed`'s) or the
    /// `syscall.rs` probe pair, which saves and restores around itself and so is net-zero across any
    /// point the scheduler can observe. Written and read only by the owning core at IF=0, hence
    /// `Relaxed`. The initial 0 is not a real CR3, so a core's first dispatch always counts — one
    /// per core per boot, which is the truth.
    cr3_live: AtomicU64,
    /// SPREADSETTLE: `arch::ms()` at the moment this core last found its run queue EMPTY, or `0`
    /// while it is dispatching. The elapsed `ms() - idle_since_ms` is how long this core has been
    /// CONTINUOUSLY out of work, and it is the discriminator [`try_steal`] uses to tell a thief that
    /// is CORRECTING a real imbalance from a thief that is merely between quanta.
    ///
    /// The brake it gates is VUGSPREAD-COOL, whose whole premise is a TRANSIENTLY idle thief: a vug
    /// blocks for a few hundred microseconds inside `SYS_WIN_PRESENT`, its neighbour goes briefly
    /// empty, steals it, and the vug comes back to a home it no longer owns. A core that has been
    /// empty for at least one BASE cooldown window is not that thief — it has out-waited the
    /// shortest residency the brake will ever demand of anybody — and refusing it is exactly what
    /// this file's own `[spread]` reading table calls "the ping-pong brake working as specified and
    /// declining a move that would in fact have helped".
    ///
    /// Written only by the owning core in `run()` — set on the empty-queue arm, cleared on dispatch
    /// — and read only by that same core inside [`try_steal`], so `Relaxed` is sufficient on both
    /// sides and no cross-core ordering is implied or needed. `ms()` rather than `now_cycles()` for
    /// the reason `Task::migrate_ms` gives: `rdtsc` is per-core, `APIC_TICKS` is globally coherent.
    /// The stored value is forced to at least 1 so `0` stays an unambiguous "dispatching" sentinel
    /// even for a core that goes idle before the first tick lands.
    idle_since_ms: AtomicU64,
}

impl SchedCpu {
    const fn new() -> Self {
        SchedCpu {
            scheduler_rsp: AtomicU64::new(0),
            current: AtomicU64::new(0),
            quantum: AtomicU32::new(0),
            need_resched: AtomicBool::new(false),
            current_prio: AtomicU8::new(PRIO_IDLE),
            current_tid: AtomicU64::new(0),
            park_kind: AtomicU8::new(PARK_NONE),
            park_waiters: AtomicU64::new(0),
            park_lock: AtomicU64::new(0),
            park_deadline: AtomicU64::new(0),
            cr3_gen: AtomicU64::new(0),
            cr3_live: AtomicU64::new(0),
            idle_since_ms: AtomicU64::new(0),
        }
    }
}

static SCHED: [SchedCpu; MAX_CPUS] = [const { SchedCpu::new() }; MAX_CPUS];

/// VUG-1 M3b — per-CPU load counters for the demo's "CPU pulse" meter (BeOS-Pulse style). Additive,
/// lock-free, relaxed: `run()` bumps `CPU_BUSY[cpu]` each time it dispatches a task and `CPU_IDLE[cpu]`
/// each time it idles (`hlt`). The demo samples both once per frame and shows busy/(busy+idle) over
/// the window as a per-core bar. Introspection only — never read on any scheduling path. This is the
/// SEAM a real per-core utilization feed would replace.
///
/// SCHEDLOAD-X86 — the replacement now exists alongside (`ACCT` / [`core_load`]) and these two are
/// DELIBERATELY LEFT INTACT. They are an EVENT-COUNT feed with five live consumers that read them as
/// such (`SYS_CPUPULSE` -> `PULSE.ELF`, `vug.rs`'s meter, `ui_status`'s fallback, `selftest`, the
/// `sched` shell verb); silently redefining their currency to time would break every one of them and
/// would also destroy the arc's own cross-check, which is that the TIME feed and the EVENT feed must
/// agree about WHICH cores are idle while disagreeing about the magnitudes. Two instruments, one
/// question: that is the point, not a duplication to be tidied away.
static CPU_BUSY: [AtomicU64; MAX_CPUS] = [const { AtomicU64::new(0) }; MAX_CPUS];
static CPU_IDLE: [AtomicU64; MAX_CPUS] = [const { AtomicU64::new(0) }; MAX_CPUS];

// ── SCHEDLOAD-X86 ───────────────────────────────────────────────────────────────────────────────
// Per-core busy-TIME accounting: what fraction of the last ~250 ms each core spent EXECUTING a task,
// as opposed to how many times it was handed one.
//
// WHY A SECOND FEED. `CPU_BUSY`/`CPU_IDLE` count EVENTS — one increment per dispatch, one per `hlt`.
// The ratio they yield is a cadence proxy, not a duty cycle, and on the metal capture it reads (a)
// `c1 = 3/243 -> 1%` for the core that owns every pixel on the machine, because the render task
// blocks in `recv` and is therefore dispatch-SPARSE however expensive each pass is, and (b)
// `c3 = 1897489/0 -> 100%` for a ring-3 spinner, four orders of magnitude away from `c7`'s `348/157`
// while both are simply "the core was busy". Neither number can be compared to the other and neither
// can be compared across cores, so no balancer can be built on them. Exactly ONE reading from that
// feed is unambiguous — `busy == 0` means zero tasks ran — and it is that reading, and only that
// reading, which the new feed must reproduce (see [`emit_load_witness`]).
//
// DENOMINATED IN TSC, NOT IN APIC TICKS. `arch::now_cycles()` is `rdtsc`, invariant on Nehalem+ and
// calibrated against the ACPI PM timer at `t~116ms` (`apic::tsc_hz()`); the APIC TIMER's rate is a
// separate quantity and is NOT calibrated the same way (`scheduler.md:1766`). Spans are therefore
// measured in TSC, and the window budget is `tsc_hz()/4`.
//
// ...EXCEPT FRESHNESS, WHICH IS DENOMINATED IN MILLISECONDS, AND THAT DIVERGENCE FROM THE AARCH64
// TWIN IS THE ONE LOAD-BEARING DESIGN DECISION HERE. On aarch64 `CNTPCT` is a SYSTEM-global counter:
// core A can subtract a timestamp core B wrote and get a real elapsed span. `rdtsc` is a PER-CORE
// counter. Synchronization across packages/cores is a firmware property (the reset-time TSC sync,
// `IA32_TSC_ADJUST`) that this kernel neither programs nor verifies, so a cross-core `now_cycles() -
// their_timestamp` is NOT a sound elapsed time — a modest negative skew wraps to ~2^64 and a modest
// positive skew fabricates a full window of activity. Every quantity a REMOTE reader evaluates
// therefore uses `arch::ms()`, which is globally coherent by construction (`APIC_TICKS` is advanced
// by core 0 alone; see `run_bsp`'s clock note). Every quantity a core evaluates about ITSELF — the
// busy and idle spans — stays in TSC, where `rdtsc` is exact. Nothing in this module ever subtracts
// two TSC readings taken on different cores.
//
// AGE-ON-READ (aarch64's PULSE-5) FOR THE SELF ROW ONLY, AND A DIFFERENT MECHANISM FOR THE REST.
// PULSE-5 exists because the Pi's window can only close at a dispatch boundary, so one compute-bound
// task freezes the percent for an unbounded time; its remedy is to add `now - run_t0` into the window
// at READ time. Across cores that is exactly the unsound TSC subtraction ruled out above — but it is
// perfectly sound when the reader IS the owning core, and that case is not a corner: the witness is
// emitted from the render task, about the render core, at the end of its own pass. `core_load` tests
// `cpu == meter_current_cpu()` and takes the live span only there. See `live_span_cyc`, whose
// soundness argument is much simpler than the aarch64 twin's — a core's scheduler loop runs only when
// no task is running on that core, so there is no concurrency to order and no fence is needed.
//
// For REMOTE cores the freeze is still real — the arc's own QEMU smoke printed `c2=64%` and then
// `c2=--` on the next line, a core that had stopped folding because it was inside a task rather than
// because it had stopped working. That case is handled by a different and cheaper route: `core_load`
// reads `SCHED[cpu].current != 0` (a task is executing) together with `fold_age_ms >= LOAD_WINDOW_MS`
// (the span has already outlasted a whole window) and reports 100%. Both inputs are globally coherent
// — an atomic pointer and the core-0 ms clock — so this reaches PULSE-5's case-1 conclusion with no
// cross-core cycle arithmetic at all. It is an INFERENCE, not a measurement, and the witness marks it
// as such on the wire (`100%*`); see `CoreLoad::pegged` for why that distinction is not optional.
//
// The finer-grained half of PULSE-5 (a partial in-flight span shorter than one window, on a REMOTE
// core) is deliberately not reproduced: it is precisely the part that needs a live cross-core cycle
// delta. Its absence under-reports such a core for at most one window, which is the safe direction —
// an inflated percent would send a future balancer AWAY from a core that is actually free. That is a
// statement about THIS omission and must not be read as a claim that the instrument cannot
// over-report at all: it can, by exactly one mechanism, `busy_pct`'s partial-window blend, bounded by
// one decaying window and documented there. The omission also matters far less here than on the Pi:
// x86 has a live 1 kHz LVT timer on every core and `QUANTUM_TICKS = 4`, so an ordinary preemptible
// task's span is broken, and folded, every ~4 ms.
//
// NO `PaddedUsize`. The aarch64 padding fix is justified there by the A72 having no LSE atomics, so
// an LL/SC reservation broken by a same-cache-line store from a neighbour can livelock; x86 has no
// LL/SC and that argument does not exist here. `CoreAccount` IS cache-line aligned below, on its own
// (much weaker) merits, which are spelled out at the `repr(align)` attribute — do not read that as
// the A72 fix having been ported.

/// The rolling load window. ONE constant, expressed in milliseconds, from which both denominations
/// are derived — the TSC budget a core folds spans against ([`load_window_cyc`]) and the ms-clock
/// bounds a remote reader thresholds against ([`LOAD_STALE_MS`], and the pegged-core test in
/// [`core_load`]). Keeping it single-sourced is what makes "the window has elapsed" mean the same
/// thing to the writer and to the reader despite their using different clocks.
const LOAD_WINDOW_MS: u64 = 250;

/// The rolling load window in TSC cycles. Read from the calibrated `apic::tsc_hz()` on every call
/// rather than cached: unlike the aarch64 twin's `CNTFRQ_EL0` sysreg read this is one relaxed atomic
/// load, so a cache would buy nothing and would risk latching the pre-calibration fallback forever.
///
/// Before calibration (`tsc_hz() == 0`) it falls back to a nominal 2.3 GHz — the Ivy Bridge
/// MacBookPro10,1 base clock. That only stretches or shrinks the SMOOTHING span; it cannot bias the
/// percent, which is a ratio of two spans measured in the same units. Calibration completes at
/// `t~116ms` and the scheduler is not enabled until `t~243ms`, so on a real boot the fallback is
/// never actually the number in force.
#[inline]
fn load_window_cyc() -> u64 {
    let hz = apic::tsc_hz();
    let hz = if hz == 0 { 2_300_000_000 } else { hz };
    hz / 1000 * LOAD_WINDOW_MS
}

/// Sentinel `recent_pct` meaning "no window has completed yet" — fall back to the partial window.
const LOAD_PCT_NONE: u32 = u32::MAX;

/// Sentinel `last_acct_ms` meaning "this core has NEVER folded a span", i.e. it has never been inside
/// `run()`. A dedicated out-of-band value rather than `0`, because `arch::ms()` legitimately reads 0
/// during early boot and "folded at ms 0" must not be confusable with "never folded" — that
/// confusion is precisely what would make a never-scheduled core print a fabricated `0%`.
const ACCT_MS_NEVER: u64 = u64::MAX;

/// One core's busy-time accounting slot.
///
/// SINGLE-WRITER: every field is written ONLY by the owning core's `run()` loop, so `Relaxed` is
/// sufficient for the accounting arithmetic. Read cross-core by introspection ([`core_load`]) only —
/// never consulted on any scheduling path in this arc.
///
/// R1/§10 — the writes are NOT uniformly IF=0, and the distinction is worth stating precisely rather
/// than glossing. The busy-arm fold runs at the loop top with interrupts masked; the IDLE-arm fold
/// runs immediately after `enable_and_hlt` returns, i.e. with IF=1, so its load-add-store sequence is
/// technically interruptible. It is still sound, for a reason stronger than masking: **no interrupt
/// path anywhere touches `ACCT`.** The timer/IPI handlers write `SCHED[cpu]`, `percpu`, and the APIC,
/// and `timer_preempt` returns early on `current == 0` — which is exactly the state of a core running
/// that fold. There is therefore no writer to race with and no update that can be lost.
///
/// CACHE-LINE ALIGNED, on x86's own merits and NOT as a port of the aarch64 `PaddedUsize` fix (whose
/// justification is A72 LL/SC livelock and does not exist on this arch). The merit here is plain
/// write-write false sharing: the slot is ~72 bytes of atomics that the owning core STORES to on
/// every dispatch pass — thousands of times a second, per core — and eight unaligned slots would pack
/// two or three cores' write sets into one 64-byte line, so core 3's fold would steal the line from
/// core 4's in a loop that is on the dispatch path. 128 rather than 64: Sandy/Ivy Bridge L2 fetches
/// adjacent line pairs, making the effective sharing granularity 128 bytes on the bench machine. The
/// cost is 1 KiB of `.bss` for `MAX_CPUS = 8`.
#[repr(align(128))]
struct CoreAccount {
    /// Cumulative context switches INTO a task on this core (one per busy dispatch). This is the
    /// SAME quantity `CPU_BUSY[cpu]` counts; it is carried here as well so the witness line and the
    /// `CoreLoad` contract need not reach across to the other feed, and so that a divergence between
    /// the two is itself observable.
    ctx_switches: AtomicU64,
    /// TSC cycles spent EXECUTING tasks in the CURRENT (incomplete) window.
    win_busy_cyc: AtomicU64,
    /// TSC cycles spent IDLE (`hlt`, empty queue) in the current window. The window rolls over when
    /// `win_busy_cyc + win_idle_cyc` reaches [`load_window_cyc`].
    win_idle_cyc: AtomicU64,
    /// Busy percent (0..=100) of the last COMPLETED window, or [`LOAD_PCT_NONE`] before the first.
    recent_pct: AtomicU32,
    /// `arch::ms()` at the most recent fold, or [`ACCT_MS_NEVER`]. Milliseconds, not cycles — this is
    /// the one quantity a REMOTE core evaluates, and `rdtsc` is per-core (see the module note above).
    /// A core going round the dispatch loop folds a span every pass, so this stays fresh; a core that
    /// left `run()`, or that never entered it, stops touching it and reads STALE.
    last_acct_ms: AtomicU64,
    /// R1/M3 — the TSC instant at which the CURRENTLY-EXECUTING task's span began on this core, or 0
    /// when this core is not inside a task. Published immediately before `switch_context` and cleared
    /// by the fold in [`account`](Self::account), so while it is non-zero the span it anchors is
    /// provably NOT yet in `win_busy_cyc` and adding `now - run_t0` cannot double-count.
    ///
    /// READ BY THE OWNING CORE ONLY. This is the one place the aarch64 twin's age-on-read is adopted,
    /// and it is adopted for exactly the case where the cross-core `rdtsc` objection does not apply.
    /// See [`live_span_cyc`](Self::live_span_cyc) for the soundness argument, which is much simpler
    /// here than on aarch64 — it needs no fences at all.
    run_t0: AtomicU64,
    /// Seqlock sequence for the last-task pair: even = stable, odd = write in progress.
    last_seq: AtomicU64,
    /// Id of the last task dispatched here (0 = none yet).
    last_id: AtomicU64,
    /// `&'static str` name of the last task, split into `.as_ptr()` + `.len()`, both published under
    /// the seqlock. A `&'static str` is a 16-byte fat pointer no single atomic can hold, so the
    /// seqlock is what makes the cross-core read of the pair sound (never a torn ptr-from-A /
    /// len-from-B).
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
            last_acct_ms: AtomicU64::new(ACCT_MS_NEVER),
            run_t0: AtomicU64::new(0),
            last_seq: AtomicU64::new(0),
            last_id: AtomicU64::new(0),
            last_name_ptr: AtomicUsize::new(0),
            last_name_len: AtomicUsize::new(0),
        }
    }

    /// Fold one measured span into the rolling window (owning core only). Exactly one of
    /// `busy_cyc` / `idle_cyc` is non-zero per call: `account(delta, 0)` after a task's execution span
    /// (measured around `switch_context`), `account(0, delta)` after an idle `hlt`. On window
    /// completion — busy+idle reaching the ~250 ms budget — it snapshots the busy TIME fraction and
    /// resets.
    ///
    /// Marking the slot fresh is the FIRST thing it does, so a core that is dispatching is provably
    /// tracked even if the span it just measured was zero-length.
    #[inline]
    fn account(&self, busy_cyc: u64, idle_cyc: u64) {
        self.last_acct_ms.store(crate::arch::ms(), Ordering::Relaxed);
        // R1/M3: ANY fold ends the in-flight span — whatever was executing has now been measured and
        // is about to land in `win_busy_cyc`, so `live_span_cyc` must stop aging it. Cleared here
        // rather than in the busy arm alone so both call sites are covered with no branch.
        self.run_t0.store(0, Ordering::Relaxed);
        let busy = self.win_busy_cyc.load(Ordering::Relaxed) + busy_cyc;
        let idle = self.win_idle_cyc.load(Ordering::Relaxed) + idle_cyc;
        let total = busy + idle;
        if total >= load_window_cyc() {
            // `total >= budget > 0`, so the division is safe and the result is already 0..=100.
            self.recent_pct.store((busy * 100 / total) as u32, Ordering::Relaxed);
            self.win_idle_cyc.store(0, Ordering::Relaxed);
            self.win_busy_cyc.store(0, Ordering::Relaxed);
        } else {
            self.win_idle_cyc.store(idle, Ordering::Relaxed);
            self.win_busy_cyc.store(busy, Ordering::Relaxed);
        }
    }

    /// Publish the last-dispatched task's id + name under the seqlock (owning core only): bump the
    /// sequence ODD, write the pair, bump it EVEN. A reader that sees a stable even sequence on both
    /// sides of its loads therefore has a consistent snapshot.
    #[inline]
    fn note_last(&self, id: u64, name: &'static str) {
        let seq = self.last_seq.load(Ordering::Relaxed);
        self.last_seq.store(seq + 1, Ordering::Release); // odd: write in progress
        self.last_id.store(id, Ordering::Relaxed);
        self.last_name_ptr.store(name.as_ptr() as usize, Ordering::Relaxed);
        self.last_name_len.store(name.len(), Ordering::Relaxed);
        self.last_seq.store(seq + 2, Ordering::Release); // even: stable
    }

    /// R1/M3 — TSC cycles this core has ALREADY spent inside the task it is executing RIGHT NOW, or 0
    /// if it is not inside one.
    ///
    /// **CALLABLE ONLY ON THE OWNING CORE.** `rdtsc` is per-core, so `now_cycles() - run_t0` is an
    /// elapsed time only when both readings come from the same counter. [`core_load`] enforces this
    /// with an explicit `cpu == meter_current_cpu()` test and passes 0 otherwise; a remote caller
    /// simply loses the in-flight term, which is the pre-R1 behaviour.
    ///
    /// SOUNDNESS, and it is much simpler than the aarch64 twin's — it needs no fences and no
    /// double-count argument. `run_t0` is written only by THIS core's scheduler loop, and that loop
    /// runs only when no task is running on this core. So while the caller (a task, or the scheduler
    /// itself) is executing here, the writer provably is not: there is no concurrency to order. And
    /// the span cannot be counted twice, because `account()` clears `run_t0` BEFORE the busy total it
    /// folds becomes visible to anyone — while `run_t0` is non-zero its span is by construction not
    /// yet in `win_busy_cyc`. `emit_load_witness` additionally takes its snapshot with interrupts
    /// masked, so not even a preemption can land between the two reads.
    #[inline]
    fn live_span_cyc(&self) -> u64 {
        let t0 = self.run_t0.load(Ordering::Relaxed);
        if t0 == 0 { 0 } else { crate::arch::now_cycles().wrapping_sub(t0) }
    }

    /// Busy percent (0..=100) for the window AS IT STANDS, with `live` the in-flight execution span
    /// (see [`live_span_cyc`](Self::live_span_cyc)); pass 0 when the caller is not the owning core.
    /// Three cases, in the order tested:
    ///
    ///   1. The in-flight span alone covers a whole window: the last ~250 ms were, in their entirety,
    ///      this core executing one task. That is 100 %, MEASURED, and no other term can change it.
    ///   2. The current window already holds a full budget's worth of measured time (or no window has
    ///      ever completed, so there is no history to consult): report the measured occupancy alone.
    ///   3. The window is still short: report the measured part at FULL weight and fill only the
    ///      REMAINDER from the last completed window's rate. That is what keeps the number continuous
    ///      — a core that just rolled its window does not drop to a noisy two-millisecond sample —
    ///      while bounding how much of the answer can be historical: the stale term's weight is
    ///      exactly the fraction of the window not yet measured, and it decays to zero as the window
    ///      fills.
    ///
    /// R1/M1 — CASE 3 IS THE ONE WAY THIS INSTRUMENT CAN OVER-REPORT, and the bound is worth stating
    /// because a previous revision of these comments claimed it could never happen. A core that was
    /// 100 % busy in window N-1 and goes fully idle in window N reads its OLD percent at the start of
    /// N and decays linearly to 0 across ~250 ms, rather than dropping instantly. It is bounded by one
    /// window, it is always decaying, and it cannot fire for a core that has been idle for a whole
    /// window — but a core that finished work < 250 ms before a witness line WILL print a non-zero
    /// percent. Any refutation criterion phrased as "a percent on a core PULSE-A shows at `busy=0`"
    /// must tolerate that, or it is a false-refutation trigger.
    ///
    /// The alternative — dropping the blend and reporting `busy/elapsed` alone — is strictly worse:
    /// immediately after a roll `elapsed` is one span, so a single 2 ms busy sample would print 100 %
    /// outright. The blend trades an unbounded sampling error for a bounded, decaying one.
    ///
    /// Lock-free, allocation-free, no CROSS-core TSC subtraction.
    fn busy_pct(&self, live: u64) -> u32 {
        let budget = load_window_cyc();
        if live >= budget {
            return 100; // case 1 — the whole window is one uninterrupted execution span
        }
        let busy = self.win_busy_cyc.load(Ordering::Relaxed) + live;
        let idle = self.win_idle_cyc.load(Ordering::Relaxed);
        let elapsed = busy + idle;
        let recent = self.recent_pct.load(Ordering::Relaxed);
        if elapsed >= budget || recent == LOAD_PCT_NONE {
            if elapsed == 0 {
                0
            } else {
                ((busy * 100 / elapsed) as u32).min(100)
            }
        } else {
            // `busy` < 2*budget and `recent` <= 100, so both products stay far inside u64.
            let rem = budget - elapsed;
            (((busy * 100 + recent as u64 * rem) / budget) as u32).min(100)
        }
    }

    /// Is this core's load being accounted RIGHT NOW — i.e. is `busy_pct` a LIVE number?
    ///
    /// True when the owning core folded a span within [`LOAD_STALE_MS`]. False when the slot has never
    /// been touched (a core that has not entered `run()` — the BSP before its handoff, an AP not yet
    /// released) or has gone stale (a core that LEFT `run()`, or one masking its own timer under a
    /// cooperative ring-3 task). An untracked core is reported `--` by every honest view rather than
    /// as its frozen last percent, and never as `0%` — a fabricated zero on a core that is actually
    /// pegged is the exact failure this arc exists to make impossible.
    ///
    /// This is the fold-age half of the question only. [`core_load`] ORs in the pegged-core arm, which
    /// re-admits a core that stopped folding because it is inside one long execution span; a caller
    /// wanting the raw staleness reads `fold_age_ms`.
    fn tracked(&self) -> bool {
        self.fold_age_ms() < LOAD_STALE_MS
    }

    /// Milliseconds since this core last folded a span, or [`ACCT_MS_NEVER`] if it never has. The raw
    /// quantity [`tracked`](Self::tracked) thresholds.
    ///
    /// `saturating_sub` rather than `wrapping_sub`: `arch::ms()` is monotone, so a "negative" age can
    /// only come from a torn or racing read, and clamping it to 0 (freshest) is the reading that
    /// cannot invent staleness out of a race.
    fn fold_age_ms(&self) -> u64 {
        let last = self.last_acct_ms.load(Ordering::Relaxed);
        if last == ACCT_MS_NEVER {
            return ACCT_MS_NEVER;
        }
        crate::arch::ms().saturating_sub(last)
    }

    /// Read the last-task pair with a bounded seqlock retry. The `&'static str` reconstruction is
    /// sound: the writer only ever publishes a live `'static` name's `(ptr, len)`, and the seqlock
    /// guarantees the reader sees a MATCHING pair.
    ///
    /// R1/L1 — the `fence(Acquire)` before the second sequence read is the canonical seqlock shape and
    /// is not decoration. An Acquire *load* orders what follows it; what this reader needs is for the
    /// data loads ABOVE to be ordered before the validating load BELOW, which is a fence's job. On
    /// x86-TSO loads are never reordered with loads, so the code was already correct on this machine —
    /// the fence buys conformance to the memory model rather than to the microarchitecture, and costs
    /// nothing (it compiles to no instruction on x86-64).
    fn last_task(&self) -> (u64, &'static str) {
        for _ in 0..8 {
            let s1 = self.last_seq.load(Ordering::Acquire);
            if s1 & 1 != 0 {
                continue; // write in progress; retry
            }
            let id = self.last_id.load(Ordering::Relaxed);
            let ptr = self.last_name_ptr.load(Ordering::Relaxed);
            let len = self.last_name_len.load(Ordering::Relaxed);
            core::sync::atomic::fence(Ordering::Acquire);
            if self.last_seq.load(Ordering::Relaxed) != s1 {
                continue; // changed under us; retry
            }
            if ptr == 0 || len == 0 {
                return (id, "-");
            }
            // SAFETY: `ptr`/`len` were published together (seqlock-consistent) from a live
            // `&'static str`, so this reconstructs that exact, still-live string slice.
            let name = unsafe {
                core::str::from_utf8_unchecked(core::slice::from_raw_parts(ptr as *const u8, len))
            };
            return (id, name);
        }
        (self.last_id.load(Ordering::Relaxed), "?")
    }
}

/// How long a slot may go unfolded before its percent stops being reported as live. Two load windows
/// of slack, so a slow rollover never mislabels a genuinely-scheduled core as stale, while a core that
/// has actually stopped dispatching is disqualified within half a second.
const LOAD_STALE_MS: u64 = 2 * LOAD_WINDOW_MS;

static ACCT: [CoreAccount; MAX_CPUS] = [const { CoreAccount::new() }; MAX_CPUS];

/// A snapshot of one core's live scheduler load. Returned by [`core_load`]; consumed by the
/// `[schedx86] load` witness. Every field is a point-in-time read — introspection only, never
/// consulted on a scheduling path in this arc.
///
/// Mirrors the aarch64 `CoreLoad` contract field-for-field with three deliberate divergences:
///   * there is no `busy_pct_recent` EXCLUDING a service band, because x86 has no `PRIO_SERVICE`
///     (`spawn_prio` and the band are Arc 1's business);
///   * the freshness field is `fold_age_ms`, not `fold_age_cyc`. Same quantity, different
///     denomination, and the rename is deliberate rather than cosmetic: on this arch that age MUST be
///     measured in the globally-coherent ms clock, because `rdtsc` is per-core (see the module note
///     at `CoreAccount`). A field named `..._cyc` holding milliseconds would be the kind of quiet lie
///     this instrument exists to prevent;
///   * there is an extra field, `pegged`, which aarch64 has no need of. See it.
pub struct CoreLoad {
    /// Busy TIME fraction (0..=100). Only meaningful when `tracked` is true, and its PROVENANCE is
    /// `pegged` — read the two together or not at all.
    pub busy_pct_recent: u32,
    /// Cumulative context switches into a task on this core since boot.
    pub ctx_switches: u64,
    /// Id of the last task dispatched on this core (0 = none yet).
    pub last_task_id: u64,
    /// Name of the last task dispatched on this core ("-" = none yet). While `pegged` is true this is
    /// ALMOST CERTAINLY also the task the core is executing right now — but "almost" is the honest
    /// word and R2/L1 is why. [`core_load`] loads `current` before this name precisely so the name is
    /// as-new-or-newer than the `current` that set `pegged`, which closes the stale-name direction;
    /// the remaining window is a remote dispatch landing between the two loads, which the emit-side
    /// interrupt mask cannot help with because the racing writer is another core. Best-effort and
    /// stale-by-one-able, not proven. See the note at the `current_raw` load.
    pub last_task: &'static str,
    /// Is `busy_pct_recent` a LIVE number? False for a core that has never entered `run()` or has
    /// stopped folding spans WITHOUT a task executing; such a core renders `--`, never a percent.
    pub tracked: bool,
    /// R1/H2 — WAS `busy_pct_recent` MEASURED, OR INFERRED? True means inferred: no span was folded
    /// for this window, and the 100 % was DEDUCED from a live `current` plus a fold age past a full
    /// window (see [`core_load`]). False means every cycle in the number was measured and folded.
    ///
    /// This field exists because the arc's own thesis demands it. The module argues at length that
    /// `--` must not collapse into `0%` — that the absence of a measurement must not print as one.
    /// An INFERENCE printed as a measurement is the same category error one level up, and worse,
    /// because the inferred value is the extreme of the scale: an inferred `100%` is byte-identical to
    /// a core that folded a full window of real busy spans. Every renderer of this struct MUST make
    /// the two distinguishable; `emit_load_witness` does it with a trailing `*`.
    ///
    /// It also decides whether the arc's headline cross-check can be scored at all. If the core
    /// PULSE-A reports at 100 % reads 100 % here via the pegged arm, the two feeds are not agreeing
    /// for independent reasons — `current != 0` and "this core is dispatching" are near-identical
    /// facts, so the agreement would be structural rather than evidential.
    pub pegged: bool,
    /// Milliseconds since this core last folded a load span; [`ACCT_MS_NEVER`] if it never has.
    /// `tracked` answers "is this worth PRINTING" with ~500 ms of slack; this is the raw measurement,
    /// so a future caller asking the much tighter question "may I hand this core work only it can
    /// run" can pick its own bound.
    pub fold_age_ms: u64,
}

/// Read a core's live load: busy-TIME percent over the rolling ~250 ms window, whether that percent
/// was measured or inferred, cumulative context switches, the last task dispatched, and the freshness
/// of all of it. Allocation-free and lock-free; callable from ANY core. Introspection only.
///
/// An out-of-range core reads as never-tracked rather than as zero load — the same distinction the
/// `tracked` flag draws for a real core.
pub fn core_load(cpu: usize) -> CoreLoad {
    if cpu >= MAX_CPUS {
        return CoreLoad {
            busy_pct_recent: 0,
            ctx_switches: 0,
            last_task_id: 0,
            last_task: "-",
            tracked: false,
            pegged: false,
            fold_age_ms: ACCT_MS_NEVER,
        };
    }
    let acct = &ACCT[cpu];
    // R2/L1 — `current` is loaded BEFORE the task name, not after, and the reason is an ordering the
    // previous revision claimed but did not establish. The writer's order per dispatch is
    // `note_last(T)` then `current = T`; a reader that takes the NAME first and `current` second can
    // therefore observe a name from the previous dispatch beside a `current` from the new one, and the
    // writer's ordering buys it nothing. Reading `current` first inverts that: the `note_last(T)` that
    // precedes the `current = T` we observe has already happened, so the name we read afterwards is T
    // or NEWER.
    //
    // "Or newer" is the honest residue, and it is not closed here. If the core dispatches again
    // between the two loads the name advances past the `current` we tested — but that requires the
    // core to have folded a span, which makes `fold_age_ms` fresh and `pegged` false, so the row is
    // not printed with a name at all. What remains is a genuine tens-of-nanoseconds race against a
    // <=4/s dispatch rate on a core that is pegged by definition (order 1e-7 per emit). The mask in
    // `emit_load_witness` does NOT help, because the racing writer is a remote core. So: the pegged
    // attribution is BEST-EFFORT and stale-by-one-able, not proven — treat a `100%*(name)` as strong
    // evidence about the core and good-but-unwarranted evidence about the name.
    let current_raw = SCHED[cpu].current.load(Ordering::Acquire);
    let (last_task_id, last_task) = acct.last_task();
    let fold_age_ms = acct.fold_age_ms();
    // R1/M3 — SELF AGE-ON-READ. The module declines aarch64's PULSE-5 wholesale because
    // `now_cycles() - their_t0` is unsound across cores. That argument is correct and it does NOT
    // apply when the reader IS the owning core, where the subtraction is the same same-core rdtsc
    // pair the fold already performs twice per dispatch. Declining it there was a real loss of
    // resolution on the one core the survey most wants a number for: the witness is emitted from the
    // render task itself, at the END of its pass, and that task's span is folded only when it later
    // blocks in `recv` — so before this arm c1 reported its own load missing most of the current pass,
    // every single time, biased low by roughly 2x at exactly the sample point.
    let live = if cpu == meter_current_cpu() { acct.live_span_cyc() } else { 0 };
    // A CORE PEGGED BY ONE LONG SPAN MUST READ PEGGED, NOT `--`. This was found by the arc's own QEMU
    // smoke, which printed `c2=64%` and then `c2=--` on the next 5 s line: a core that had stopped
    // folding because it was INSIDE a task, not because it had stopped working. `--` is the right
    // answer for "no measurement"; it is the wrong answer for "one measurement that has not finished",
    // and on a balancer's input those are opposite readings.
    //
    // The test is sound on this arch, which is why it is worth having:
    //   * `SCHED[cpu].current != 0` says a task is executing here. It is published Release before the
    //     switch and cleared AFTER the fold that closes the span, so a reader can never see a live
    //     `current` paired with an already-banked span.
    //   * `fold_age_ms >= LOAD_WINDOW_MS` says the span it is executing has already outlasted a whole
    //     window. The two together mean the last window was, in its entirety, this core running one
    //     task — which is 100%, and no other term can change it.
    // Both quantities are globally coherent (an atomic pointer and the core-0 ms clock), so this
    // reaches aarch64 PULSE-5's case-1 conclusion WITHOUT the cross-core `rdtsc` subtraction that
    // mechanism would otherwise require and that this arch cannot honestly perform.
    //
    // `live == 0` gates it: when we DO have the in-flight span (the self row) the number is measured
    // and needs no inference, and `busy_pct`'s case 1 reaches the identical 100% by measurement. So
    // the pegged arm is, by construction, a REMOTE-core fallback — which is also why marking it on the
    // wire matters (R1/H2): everything it produces is deduced, not counted.
    //
    // Below `LOAD_WINDOW_MS` a remote core's in-flight span is simply not counted yet, so the
    // instrument under-reports it for at most one window. That direction is the safe one — an inflated
    // percent would send a future balancer AWAY from a core that is actually free. It is NOT, however,
    // a claim that the instrument can never over-report: `busy_pct`'s stale blend can, by up to one
    // decaying window, and that bound is documented there (R1/M1).
    let pegged = live == 0
        && fold_age_ms != ACCT_MS_NEVER
        && fold_age_ms >= LOAD_WINDOW_MS
        && current_raw != 0;
    // R2/H1 — THERE ARE THREE INDEPENDENT REASONS A ROW IS LIVE, AND ALL THREE MUST BE NAMED HERE.
    // This predicate was `pegged || acct.tracked()`, which was correct only until `pegged` was gated
    // on `live == 0` to make it a remote-only fallback. That gate silently removed the self row's
    // rescue: the witness is emitted from INSIDE the render task, so for c1 `run_t0` is always set,
    // `live > 0`, and `pegged` is therefore always FALSE — collapsing `tracked` to
    // `fold_age_ms < LOAD_STALE_MS`, which for the self row IS THE CURRENT PASS'S DURATION. Any render
    // pass reaching the emit >= 500 ms after its dispatch would have printed `c1=--`, the absence
    // token, for the core holding the longest, cleanest, same-core-measured span on the machine —
    // while `busy_pct`'s case 1 was sitting right there ready to return a MEASURED 100%. The emitter
    // tests `!tracked` first, so the absence token would have won over the measurement. Boot AH's
    // first render pass is 237 ms (dispatch 2553 ms -> first depth line 2790 ms) against that 500 ms
    // threshold: a 2.1x margin on a pass that builds a ~28 MiB back buffer, which a heavier first
    // paint (UNAOS_WC compositor path, 2880x1800) crosses. It would also have self-tripped the arc's
    // own refutation criterion, which declares any steady-line `--` a defect.
    //
    // The three reasons, none of which implies another:
    //   1. `live > 0`  — we HOLD a measured in-flight span for this core (self row only). A core
    //      executing a task is being accounted by definition; this is the most direct evidence of
    //      liveness there is, and it is exactly what the previous predicate omitted.
    //   2. `pegged`    — we can INFER the core is inside a long span (remote row).
    //   3. `acct.tracked()` — it folded a span recently (the fold-age test, which governs every core
    //      that is neither executing nor inferable: idle cores, and cores that left `run()`).
    // Anything added later that produces a percent must extend this list too, or it will be computed
    // and then thrown away behind a `--`.
    let tracked = live > 0 || pegged || acct.tracked();
    CoreLoad {
        busy_pct_recent: if pegged { 100 } else { acct.busy_pct(live) },
        ctx_switches: acct.ctx_switches.load(Ordering::Relaxed),
        last_task_id,
        last_task,
        tracked,
        pegged,
        fold_age_ms,
    }
}

/// One row of [`load_table`], snapshotted under IF=0 and formatted after. Separate from [`LoadRow`]
/// on purpose: that one is the witness LINE's row — it carries the queue depth, which the witness
/// prints and the table does not, and it drops the fold age and the task id, which the table prints
/// and the witness does not. Fusing them would force one renderer to carry the other's columns.
#[derive(Clone, Copy)]
struct TopRow {
    pct: u32,
    tracked: bool,
    pegged: bool,
    sw: u64,
    name: &'static str,
    tid: u64,
    age_ms: u64,
}

impl TopRow {
    const fn blank() -> Self {
        TopRow {
            pct: 0,
            tracked: false,
            pegged: false,
            sw: 0,
            name: "-",
            tid: 0,
            age_ms: ACCT_MS_NEVER,
        }
    }
}

/// TOPPORT — the `top` shell verb's body on x86: the signature-matched twin of aarch64's
/// `load_table`. One row per core — recent busy percent over the rolling window, cumulative context
/// switches, how long since the core last folded a span, and the last task dispatched on it. Reads
/// [`core_load`] per core: introspection only, allocation kept outside the interrupt-off snapshot,
/// and nothing here is consulted on a scheduling path. Callable from any core.
///
/// SCHED-8's honesty rule is aarch64's, and is kept in behaviour rather than merely in spirit: a core
/// with no live measurement renders `--`, never a percent and never a `0` a reader could take for
/// idle.
///
/// THREE THINGS DIFFER FROM THE AARCH64 TABLE, AND EACH IS THE ARCH SPEAKING RATHER THAN DRIFT. The
/// two tables are NOT symmetric, and this one must not pretend they are:
///
///   * THE PERCENT CARRIES A `*` WHEN IT WAS INFERRED. [`CoreLoad::pegged`] is documented as "read
///     the two together or not at all" — the percent's provenance is part of the percent. A table
///     printing `100%` for a measured window and `100%` for a deduced one would be exactly the blind
///     instrument that field exists to prevent. The marker is [`emit_load_witness`]'s, chosen over a
///     new column so that `top` and `[schedx86] load` say `100%*` with ONE meaning. aarch64 has no
///     such column because it has no such field.
///   * THE FRESHNESS COLUMN IS MILLISECONDS, because `fold_age_ms` is milliseconds — the ms clock is
///     globally coherent on this arch and `rdtsc` is not (see the module note at `CoreAccount`).
///     aarch64's field is cycles and its table would print cycles. NEITHER SIDE CONVERTS: the
///     conversion needs a rate this code does not honestly hold, and inventing one is how a plausible
///     number becomes a wrong one. The header names the unit, so a reader never has to infer which
///     arch's table is on screen.
///   * THE CENSUS IS [`meter_cpu_count`] — `min(acpi::cpu_count(), MAX_CPUS)`, the same span the
///     shell's `sched`/`ps` arm walks and the same one `emit_load_witness` walks, so the three views
///     of this machine agree on how many cores it has. When ACPI reports more than the table can
///     hold, the cap is stated: a table that silently dropped its last cores would read as a shorter
///     machine (R1/L4, the reason the witness line reports it too).
pub fn load_table(mut line: impl FnMut(&str)) {
    let seen = crate::arch::acpi::cpu_count().max(1);
    let n = meter_cpu_count();

    // Snapshot under IF=0, format afterwards — [`emit_load_witness`]'s discipline, for its reason:
    // every column of a row must describe ONE instant, or a reader diffing a percent against the
    // switch count beside it is diffing two different machines. Formatting allocates and paints, so
    // it stays outside the mask.
    let mut rows = [TopRow::blank(); MAX_CPUS];
    x86_64::instructions::interrupts::without_interrupts(|| {
        for (c, row) in rows.iter_mut().enumerate().take(n) {
            let ld = core_load(c);
            *row = TopRow {
                pct: ld.busy_pct_recent,
                tracked: ld.tracked,
                pegged: ld.pegged,
                sw: ld.ctx_switches,
                name: ld.last_task,
                tid: ld.last_task_id,
                age_ms: ld.fold_age_ms,
            };
        }
    });

    line("core   busy%   ctx-switches   fold-age(ms)   last-task");
    for (c, row) in rows.iter().enumerate().take(n) {
        let busy = if !row.tracked {
            // SCHED-8: no live measurement -> the absence token. Not a percent, not a zero.
            alloc::string::String::from("--")
        } else if row.pegged {
            // R1/H2: deduced, not counted — the same `*`, with the same meaning, as the witness line.
            alloc::format!("{}%*", row.pct)
        } else {
            alloc::format!("{}%", row.pct)
        };
        // `ACCT_MS_NEVER` is a sentinel, not a duration: print what it MEANS rather than a
        // 584-million-year age that would read, and sort, as a number.
        let age = if row.age_ms == ACCT_MS_NEVER {
            alloc::string::String::from("never")
        } else {
            alloc::format!("{}", row.age_ms)
        };
        line(&alloc::format!(
            "{:>4}   {:>5}   {:>12}   {:>12}   {} (tid {})",
            c, busy, row.sw, age, row.name, row.tid
        ));
    }
    // The two non-numeric tokens the columns above can produce, spelled out once. Both are claims
    // ABOUT the measurement rather than measurements, and a reader who does not know that reads `--`
    // as idle and `100%*` as counted.
    line("-- = no live measurement (core not dispatching); * = inferred, not measured");
    if seen > n {
        line(&alloc::format!(
            "cores {}/{} shown — the table is capped at MAX_CPUS ({})",
            n, seen, MAX_CPUS
        ));
    }
}

/// A bounded, allocation-free line buffer for [`emit_load_witness`], with an explicit overflow flag.
/// Truncation is recorded rather than silent: a witness that quietly loses its last two cores would
/// read as a shorter machine, which is exactly the class of lie this arc is built to exclude.
struct LineBuf {
    buf: [u8; LINEBUF_CAP],
    len: usize,
    overflow: bool,
}

/// Capacity of [`LineBuf`], with the bound proved rather than guessed — and R2/L2 corrected the proof
/// after the first version got the per-core term and the cap suffix wrong. It held, but a comment that
/// says "proved" and then miscounts is the exact class this arc exists to police, so the arithmetic is
/// spelled out term by term. Worst case for `MAX_CPUS = 8`:
///
/// | term | bytes |
/// | --- | --- |
/// | `"[schedx86] load"` | 15 |
/// | tag (`"-prejoin"`, budgeted) | 16 |
/// | 8 x `" cN=100%*(<16-byte name>+)"` — space, `cN=`, `100`, `%`, `*`, `(`, name, clip `+`, `)` = 28 | 224 |
/// | `" sw=["` + 8 x 20 digits of `u64::MAX` + 7 commas + `"]"` | 173 |
/// | `" q=["` + 8 x 10 digits + 7 commas + `"]"` | 92 |
/// | `" steal="` + 2 x 20 digits of `u64::MAX` + `"/"` (SMPBAL-X86) | 48 |
/// | `" asgen="` + 2 x 20 digits of `u64::MAX` + `"/"` (SMPBAL-X86) | 48 |
/// | `" cores=8/NNN <CAPPED>"` | 21 |
/// | **total** | **637** |
///
/// 768 carried ~131 bytes of headroom against that 637.
///
/// VUGSPREAD added a SECOND user, [`emit_spread_witness`], and the review round that followed added
/// five fields to it, so the buffer is now sized on THAT line rather than the load line. Worst case
/// for `MAX_CPUS = 8`, term by term:
///
/// | term | bytes |
/// | --- | --- |
/// | `"[spread] pack=8 spare=8 rqp=["` | 29 |
/// | 8 x `",1/<20 digits>/<20 digits>"` — comma, `1`, `/`, ready, `/`, pinned = 44 | 352 |
/// | `"] steal=<20>/<20> m1=<20> mh=<20> remig=<20> cool=<20> byp=<20> dcy=<20> packseen=<20> cr3sw=<20>"` | 256 |
/// | `" decl=t:<20> e:<20> f:<20> p:<20> d:<20> i:<20>"` | 144 |
/// | `" cores=8/NNN <CAPPED>"` | 21 |
/// | **total** | **802** |
///
/// 768 would already have been 34 bytes SHORT of that — the bound this note said was "one field from
/// binding" has since taken two more (SPREADSETTLE's `byp=` and `dcy=`, +50), which is exactly why
/// the cap sits at **1024**. Headroom is now ~222 bytes, i.e. eight more `u64` fields.
/// The cost is 256 more bytes of a 16 KiB kernel stack, on a witness path that allocates nothing and
/// is never nested. [`LineBuf`] reports overflow on the wire regardless, so the bound is belt and
/// braces either way — but a bound that is quietly one field from binding is not a bound.
const LINEBUF_CAP: usize = 1024;

/// Longest task name the witness will print for a pegged core, in bytes. Bounds the line (see
/// [`LINEBUF_CAP`]); truncation is at a UTF-8 character boundary and is marked with a trailing `+`
/// (R2/L3 — an earlier revision of this line said `…`, which the code never emitted).
const PEG_NAME_CAP: usize = 16;

impl LineBuf {
    const fn new() -> Self {
        LineBuf { buf: [0; LINEBUF_CAP], len: 0, overflow: false }
    }
    /// The accumulated bytes as a `&str`. Everything written is ASCII produced by this module's own
    /// `write!`s, plus (for pegged cores only) a task name — which is a `&'static str` literal from a
    /// spawn site, so the slice is valid UTF-8; the `from_utf8` is checked rather than assumed anyway,
    /// because an instrument that can emit garbage bytes on a bad read is worse than one that says so.
    fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("<witness: non-utf8>")
    }
}

/// One core's row in the witness snapshot. Taken ONCE per core under a single interrupt mask (see
/// [`emit_load_witness`]) so that a row's percent, its dispatch count and its queue depth all describe
/// the same instant — a reader diffing `sw` against a percent on the same line is exactly what the
/// cross-check criterion asks for, and two reads at two instants would quietly break it.
#[derive(Clone, Copy)]
struct LoadRow {
    pct: u32,
    tracked: bool,
    pegged: bool,
    name: &'static str,
    sw: u64,
    q: usize,
}

impl LoadRow {
    const fn blank() -> Self {
        LoadRow { pct: 0, tracked: false, pegged: false, name: "-", sw: 0, q: 0 }
    }
}

impl core::fmt::Write for LineBuf {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let b = s.as_bytes();
        if self.len + b.len() > LINEBUF_CAP {
            self.overflow = true;
            return Err(core::fmt::Error);
        }
        self.buf[self.len..self.len + b.len()].copy_from_slice(b);
        self.len += b.len();
        Ok(())
    }
}

/// SCHEDLOAD-X86 — the always-on per-core load witness. Emits ONE serial line:
///
/// ```text
/// [schedx86] load c0=0% c1=3% c2=-- c3=100%*(pulse) … sw=[..] q=[..] steal=M/P asgen=G/R
/// ```
///
/// THE PER-CORE TOKEN HAS EXACTLY THREE FORMS, and the distinction between them is the instrument:
///
/// | form | meaning |
/// | --- | --- |
/// | `cN=NN%` | **MEASURED.** Every cycle in the number was folded from a real span over the window. |
/// | `cN=100%*(name)` | **INFERRED.** No span was folded for this window; the value is deduced from a live `current` plus a fold age past a whole window. `name` is the task holding the core. |
/// | `cN=--` | **ABSENT.** No live measurement at all — the core never entered `run()`, or stopped folding with nothing executing. |
///
/// `sw` is cumulative context switches per core; `q` is the instantaneous ready-queue depth;
/// `steal=M/P` is SMPBAL-X86's cumulative migrations over the idle passes that attempted one (see
/// `STEAL_PASSES` for why both terms are printed); `asgen=G/R` is the live address-space generation
/// over the dispatches that had to re-validate CR3 against it (see `CR3_RELOADS`). `tag` is appended
/// to the `load` token (`""` for the steady heartbeat, `"-prejoin"` for the boot one-shot).
///
/// WHY THREE FORMS AND NOT TWO. `0%` is a MEASUREMENT — this core folded spans and none were busy.
/// `--` is the ABSENCE of one. Collapsing them would make an unaccounted core indistinguishable from a
/// provably idle one, which is how an instrument ends up certifying the very imbalance it was built to
/// detect. `100%*` is the same argument one level up (R1/H2): an inferred value printed identically to
/// a measured one is the same category error, and worse here because the inferred value is the extreme
/// of the scale. Without the marker the arc's headline PULSE-A cross-check cannot be scored — a core
/// agreeing at 100 % via the pegged arm agrees for a reason that is near-identical to PULSE-A's own
/// ("this core is dispatching"), i.e. structurally rather than evidentially.
///
/// WHY THE SNAPSHOT IS TAKEN WITH INTERRUPTS MASKED (R1/H1) — this is a correctness requirement, not
/// tidiness. `run_queue_len` takes `RUN_QUEUES[c]` through `rq_masked` since RQMASK (SR10310), one queue at a time;
/// the mask here covers the whole snapshot. This witness runs from `x86_render_service` — a
/// PREEMPTIBLE task on the core that owns the panel — so a hold taken unmasked would be a permanent, silent
/// self-deadlock waiting to happen: preempt the render task while it holds `RUN_QUEUES[1]`, and `run()`
/// on the same core then needs that identical lock at IF=0 to requeue the very task that holds it.
/// Nothing breaks the cycle, nothing panics, and because this witness is emitted FROM the dead task,
/// no instrument on the machine would report it. Masking removes the preemption that forms the cycle.
///
/// THE MASKED SECTION IS BOUNDED AND TAKES NOTHING ELSE. It is `n <= MAX_CPUS = 8` iterations of:
/// a handful of relaxed atomic loads, one bounded (8-retry) seqlock read, and ONE `RUN_QUEUES[c]`
/// acquisition held only across `len()` (a sum over `NUM_PRIORITIES = 4` `VecDeque::len`s). The locks
/// are taken and released one at a time — never nested, so no lock-order inversion is possible — and
/// no allocation, no UART and no other lock is touched inside. Order of tens of nanoseconds per core,
/// sub-microsecond total.
///
/// R2/M2 — WHY THE PRINT IS OUTSIDE THE MASK, corrected. A previous revision of this comment argued
/// that keeping `serial_println!` outside `without_interrupts` avoids "a guaranteed 8 ms of masked
/// interrupts on the render core every 5 seconds". **That was a false premise**: `serial::_print`
/// wraps its ENTIRE write in `interrupts::without_interrupts` itself (`serial.rs:105`), so the masked
/// wire time happens either way and nesting would change nothing measurable.
///
/// The real reasons, both of which survive checking:
///   * The snapshot is masked because `run_queue_len` NEEDS it (above). The print does not need it,
///     and extending a mask past its justification is how a mask stops being reviewable.
///   * The unmasked print cannot re-open the H1 shape, for a structural reason rather than a
///     probabilistic one: `_print` takes `SERIAL1` with **`try_lock()`, never `lock()`**, defers to
///     `serial_ring` when contended, and carries a lock-free `raw_byte` panic hatch. No core can
///     block on the UART lock, so no holder can be preempted into a cycle. The serial path is
///     immune to the wedge by construction, which is exactly why it is safe to leave alone.
///
/// Call from a rate-limited path only; it is introspection, never a scheduling decision.
pub fn emit_load_witness(tag: &str) {
    use core::fmt::Write; if !crate::census::on(crate::census::SCHEDX86) { return; } // QUIETBOOT (R80): a census, OFF until `census start schedx86`.
    let seen = crate::arch::acpi::cpu_count().max(1);
    let n = meter_cpu_count();

    // ── snapshot (IF=0) ─────────────────────────────────────────────────────────────────────────
    let mut rows = [LoadRow::blank(); MAX_CPUS];
    x86_64::instructions::interrupts::without_interrupts(|| {
        for (c, row) in rows.iter_mut().enumerate().take(n) {
            let ld = core_load(c);
            *row = LoadRow {
                pct: ld.busy_pct_recent,
                tracked: ld.tracked,
                pegged: ld.pegged,
                name: ld.last_task,
                sw: ld.ctx_switches,
                q: run_queue_len(c),
            };
        }
    });

    // ── format + emit (IF restored) ─────────────────────────────────────────────────────────────
    let mut w = LineBuf::new();
    let _ = write!(w, "[schedx86] load{}", tag);
    for (c, row) in rows.iter().enumerate().take(n) {
        if !row.tracked {
            let _ = write!(w, " c{}=--", c);
        } else if row.pegged {
            // R1/H2: the `*` says DEDUCED, not counted. The name is worth attributing here and only
            // here — a pegged core is by definition executing something — but it is BEST-EFFORT, not
            // proven: see R2/L1 at `core_load`'s `current_raw` load for the remaining stale-by-one
            // window. Read the `*` as evidence about the core and the name as a strong hint.
            let (nm, clip) = peg_name(row.name);
            let _ = write!(w, " c{}={}%*({}{})", c, row.pct, nm, clip);
        } else {
            let _ = write!(w, " c{}={}%", c, row.pct);
        }
    }
    let _ = write!(w, " sw=[");
    for (c, row) in rows.iter().enumerate().take(n) {
        let _ = write!(w, "{}{}", if c == 0 { "" } else { "," }, row.sw);
    }
    let _ = write!(w, "] q=[");
    for (c, row) in rows.iter().enumerate().take(n) {
        let _ = write!(w, "{}{}", if c == 0 { "" } else { "," }, row.q);
    }
    // SMPBAL-X86: cumulative migrations / idle passes that attempted one. Both numbers, never just
    // the first: a steal count alone cannot distinguish balancing from churn, and the ratio is the
    // arc's own falsifier (see `STEAL_PASSES`). It rides this line rather than a line of its own so
    // the moves can be read against the per-core percents they are supposed to have flattened.
    let (moves, passes) = steal_counters();
    let _ = write!(w, "] steal={}/{}", moves, passes);
    // SMPBAL-X86: the CR3-generation fix's only falsifiable reading — the live address-space
    // generation and the number of dispatches that had to re-validate against it. See `CR3_RELOADS`.
    let _ = write!(
        w,
        " asgen={}/{}",
        crate::arch::memory::as_gen(),
        CR3_RELOADS.load(Ordering::Relaxed)
    );
    // R1/L4: the column count is capped at `MAX_CPUS`. Say so when it BINDS, for the same reason
    // `LineBuf` reports truncation — a witness that quietly drops its last two cores reads as a
    // shorter machine, and the bench rMBP is exactly 8 logical cores, i.e. zero headroom.
    if seen > n {
        let _ = write!(w, " cores={}/{} <CAPPED>", n, seen);
    }
    if w.overflow {
        // Say so on the wire rather than shipping a line that merely LOOKS complete.
        serial_println!("{} <TRUNCATED>", w.as_str());
    } else {
        serial_println!("{}", w.as_str());
    }
    // VUGSPREAD: the placement half of the same question, on the same clock. `seen` rides along so
    // the column cap is reported on BOTH lines — review F13: a capped `[spread]` would under-count
    // `pack` and over-state `spare` for the invisible cores, which is the one direction that makes
    // this witness certify headroom the machine does not have.
    emit_spread_witness(n, seen);
    // RENDSTACK: the kernel-stack HIGH-WATER of whichever task is driving this dump. Riding this
    // instrument's existing gate rather than adding a clock is `emit_spread_witness`'s discipline,
    // and it puts the probe exactly where the sizing evidence is wanted: the PERIODIC caller is the
    // ~5 s gate inside `x86_render_service` (`main.rs`), so the task read on that cadence is the
    // render service — the task `RENDER_PATH_STACK_SIZE` sizes — with no plumbing through `main.rs`.
    // The other two callers are named for honesty, not as an afterthought: `storm_census` (the
    // shell's `storm` verb) reports whatever task ran it, which is a true reading of a different
    // task, and the `-prejoin` call runs on the BSP before it joins the scheduler, where there is no
    // `current` and the probe returns silently. Every line carries its own task name, so a capture
    // is never ambiguous about which stack it is describing.
    #[cfg(feature = "witness")]
    { emit_stack_witness(); crate::arch::interrupts::nmi_probe_selftest_once(); } // W5I2 — the NMI-probe self-test rides this same gate, once per boot, on its FIRST call (the BSP's `-prejoin` line: every AP dispatching, no render service yet holding a worker). One-shot inside `once()`; prints its own `:: W5: nmi selftest …` lines. ⚠ SAME-LINE fold, line-NEUTRAL: the block keeps the statement count of this cfg site and no `panic::Location` below moves (`./arroyo knoboff witness 891c4dec`).
}

/// VUGSPREAD — the PLACEMENT witness. One serial line, emitted from [`emit_load_witness`] so it
/// rides that instrument's existing rate limit and introduces no clock of its own:
///
/// ```text
/// [spread] pack=0 spare=3 rqp=[0/0/0,1/0/0,--,1/1/1,…] steal=4/812331 m1=3 mh=4 remig=0 cool=0 byp=0 dcy=0 packseen=12 cr3sw=91204 decl=t:0 e:812327 f:0 p:0 d:0 i:0
/// ```
///
/// `rqp` is one token per core, `running/ready/pinned`:
///   * `running` — 1 if a task is dispatched here right now (`SCHED[c].current != 0`), else 0. The
///     pointer is TESTED, never dereferenced: the Box is owned by that core's `run()` and a remote
///     read of its contents would be a use-after-free waiting for a teardown to line up.
///   * `ready` — tasks in the ready queue. Excludes the running one, which is the arithmetic the
///     old steal floor got wrong (see `steal_floor`).
///   * `pinned` — how many of those `ready` tasks `steal_one` may never take.
///   * `--` — this core never entered `run()`. Not an idle core, and not counted in `spare`.
///
/// `pack` counts DISPATCHING cores with `running + ready >= 2` — cores carrying more runnable work
/// than they can execute. `spare` counts dispatching cores with nothing running and nothing ready.
/// **`pack >= 1` together with `spare >= 1` is the defect this arc exists to remove**, and it is a
/// machine-wide statement rather than a per-core one because that is the shape a reader can score
/// against `[wpace]` on the same wire.
///
/// `m1` / `mh` attribute the moves (see `STEAL_M_DEPTH1` / `STEAL_M_HINT`); `packseen` is the
/// high-rate companion to `pack` (see `PACK_SEEN`); `cr3sw` is what the moves COST (see
/// `CR3_SWITCHES`); `decl` names every declined attempt (see `STEAL_D_*`).
///
/// SPREADSETTLE adds `cool` / `byp` / `dcy`, and they are a THREE-TERM READING, never one at a time.
/// `cool` counts re-steals the cooldown refused, `byp` counts the ones a sustained-idle thief
/// overrode ([`STEAL_COOL_BYPASS`]), `dcy` counts escalation levels shed by tasks that sat still
/// ([`STEAL_ESC_DECAYED`]). The boot-4 defect prints as `cool` climbing at thousands per second with
/// `byp` and `dcy` structurally absent — a brake refusing the same corrective move forever, which
/// `cool` alone cannot be distinguished from a brake earning its keep. The settle prints as all
/// three going flat together after the launch transient.
///
/// **THE CONSERVATION LAW, and its tolerance (review F11).** `e + f + p + d + i + moves == passes`,
/// with `t` outside `passes` because `STEAL_PASSES` is bumped after the thief exclusion. The terms
/// are read at slightly different instants from a machine that keeps incrementing them, so a
/// residual of a FEW is sampling skew and means nothing. A residual in the THOUSANDS, or one that
/// grows with the capture, means a return path was added without a counter — at which point the
/// `decl` breakdown is incomplete and every attribution below it is suspect. Score the magnitude,
/// not the equality.
///
/// WHAT THE NEXT BOOT CAN ACTUALLY PRODUCE — review F16 rewrote this table, because the first
/// version listed PRE-fix diagnoses that a POST-fix boot cannot reach, which is the same defect as a
/// witness that cannot fail. All three repairs are in force on the next capture; the rows below are
/// what that machine can print.
///
/// | the next boot shows | reading |
/// | --- | --- |
/// | `pack -> 0`, `moves` a handful then flat, `remig 0`, `win=1` off 19.1/s | **PASS.** Spread, and settled rather than oscillating. |
/// | `pack=0` and `packseen` near 0 at every sample, `win=1` still at 19.1/s | **REFUTED.** No packing existed at the 5 s census OR at the millions of steal-pass observations between them, so the frame time was never a placement problem. Go to the yield-spin barrier: the TIME feed already reads c0/c5 at 2–3 % where the EVENT feed reads 99 %. |
/// | `pack=0` but `packseen/passes` materially non-zero, rate unchanged | the packing is real and TRANSIENT — sub-census, forming and clearing inside a frame. Neither the floor nor the pin can hold a queue that is empty whenever it is looked at; this is a barrier/wake-latency story, not a placement one. |
/// | `pack>=1`, `spare>=1`, packed core's `pinned` > 0 | **THE FIX FAILED**, and this is the row that says so — not, as an earlier draft had it, a vindication of the pin repair. Post-fix a ring-3 thread is steal-eligible, so a pinned task still sitting on a packed core is either a kernel task that legitimately named that core (check the `[schedx86] load` name) or a ring-3 path that does not go through `spawn_user_thread`. Find which before touching anything else. |
/// | `pack>=1`, `spare>=1`, `pinned=0`, `decl i:` climbing | the idle-floor GUARD is what is holding the packing: every ready-holding core is going idle between the peek and the lock and re-raising its floor to 2. That is the ping-pong brake working as specified and declining a move that would in fact have helped. It is a tuning question, not a defect, and the change would be to let a depth-1 steal through when the thief has been idle for more than one pass. |
/// | `pack>=1`, `spare>=1`, `pinned=0`, `decl p:` and `cool` climbing together, `byp=0` | the row above's sibling, one filter deeper and MEASURED on 2026-08-19 (boot-4): the victim cleared the floor, but every ready task on it was inside its cooldown window. SPREADSETTLE is the answer this row asked for, in the form the row prescribed — see [`STEAL_COOL_BYPASS_MS`]. Post-fix this row is UNREACHABLE with `byp=0`: a spare core that stays spare earns the bypass within 16 ms, so either `byp` climbs or the thief is not actually idle and the `spare` column is lying. |
/// | `cool` climbing steadily with `dcy=0` and `remig/moves` at 1.00 | the escalation ladder is at EQUILIBRIUM — every task is re-stolen strictly inside its own window, so nothing ever serves a window and nothing decays. Not a decay failure; decay has nothing to act on. The term doing the work in this regime is `byp`, and if it is also flat the fleet is genuinely thrashing and the base window is the number to raise. |
/// | `byp` climbing steadily rather than settling flat | **THE BYPASS BECAME THE PING-PONG.** 16 ms of continuous idleness is not separating a correcting thief from a `SYS_WIN_PRESENT` blip on this hardware. Raise [`STEAL_COOL_BYPASS_MS`]; do not remove the mechanism, which would restore the boot-4 refusal storm verbatim. |
/// | `decl f:` climbing post-fix | narrower than it was: with the per-victim floor in force, `f` can only fire when EVERY ready-holding core is at `PRIO_IDLE` with depth 1. Same guard as the row above, observed one step earlier. It does NOT mean "the old floor hid it" — that diagnosis is unreachable now. |
/// | `moves` climbing with `remig` beside it, or `cr3sw` delta outrunning the `steal=` delta | churn. See `scheduler.md` for the numeric revert criterion; "climbing" against a baseline of one move in four and a half million passes is not a threshold. |
///
/// **THE TWO REPAIRS ARE NOT FULLY SEPARABLE, and `m1`/`mh` say how far separation goes.** A vug
/// worker packed behind its parent needed BOTH the pin release and the floor change, and it scores
/// on both counters — that is the honest answer, not a shortcoming. What the pair does settle is the
/// one-sided cases: `mh > 0` with `m1 == 0` means the pin was the whole story, `m1 > 0` with
/// `mh == 0` means the floor was. Anything else is a joint result and must be reported as one.
///
/// SNAPSHOT DISCIPLINE is `emit_load_witness`'s, verbatim and for its reasons: the scan takes
/// `RUN_QUEUES[c]` (a plain `crate::sync::Mutex`; masked per hold only by `rq_masked`) from a preemptible task on the render
/// core, so it runs inside `without_interrupts` or it is a latent self-deadlock. Bounded: `n <=
/// MAX_CPUS` iterations of one relaxed load plus one lock held across a walk of `NUM_PRIORITIES`
/// short deques, taken and released one at a time, no allocation and no UART inside. The census walks
/// the queue rather than calling `len()` because `pinned` cannot be counted any other way; the queues
/// it walks are the same ones `len()` already sums over.
fn emit_spread_witness(n: usize, seen: usize) {
    use core::fmt::Write;

    /// One core's placement row. `Copy` and plain, so the masked snapshot allocates nothing.
    #[derive(Clone, Copy)]
    struct SpreadRow {
        dispatching: bool,
        running: bool,
        ready: usize,
        pinned: usize,
    }

    let mut rows =
        [SpreadRow { dispatching: false, running: false, ready: 0, pinned: 0 }; MAX_CPUS];
    x86_64::instructions::interrupts::without_interrupts(|| {
        for (c, row) in rows.iter_mut().enumerate().take(n) {
            row.dispatching = cpu_dispatching(c);
            // TESTED, not dereferenced — see the doc above.
            row.running = SCHED[c].current.load(Ordering::Acquire) != 0;
            let (ready, pinned) = RUN_QUEUES[c].lock().census();
            row.ready = ready;
            row.pinned = pinned;
        }
    });

    let mut pack = 0usize;
    let mut spare = 0usize;
    for row in rows.iter().take(n) {
        if !row.dispatching {
            continue;
        }
        let runnable = usize::from(row.running) + row.ready;
        if runnable >= 2 {
            pack += 1;
        } else if runnable == 0 {
            spare += 1;
        }
    }

    let mut w = LineBuf::new();
    let _ = write!(w, "[spread] pack={} spare={} rqp=[", pack, spare);
    for (c, row) in rows.iter().enumerate().take(n) {
        // A core that is not dispatching gets `--` rather than `0/0/0`, the same distinction
        // `[schedx86] load` draws between a measured zero and an absent measurement: a core that
        // never entered `run()` is not an idle core, and printing it as one would let the witness
        // certify spare capacity the machine does not have.
        let sep = if c == 0 { "" } else { "," };
        if row.dispatching {
            let _ = write!(
                w,
                "{}{}/{}/{}",
                sep,
                u8::from(row.running),
                row.ready,
                row.pinned
            );
        } else {
            let _ = write!(w, "{}--", sep);
        }
    }
    let (moves, passes) = steal_counters();
    let _ = write!(
        w,
        "] steal={}/{} m1={} mh={} remig={} cool={} byp={} dcy={} packseen={} cr3sw={}",
        moves,
        passes,
        STEAL_M_DEPTH1.load(Ordering::Relaxed),
        STEAL_M_HINT.load(Ordering::Relaxed),
        STEAL_REMIGS.load(Ordering::Relaxed),
        STEAL_COOL_SKIP.load(Ordering::Relaxed),
        // SPREADSETTLE — the two new terms, and they are a PAIR with `cool` beside them. `byp`
        // counts cooldown overrides that took a task the window refused; `dcy` counts escalation
        // levels shed by tasks that sat still. `cool` alone could never say whether a refusal storm
        // was the brake working or the brake stuck, because both print the same rising number.
        STEAL_COOL_BYPASS.load(Ordering::Relaxed),
        STEAL_ESC_DECAYED.load(Ordering::Relaxed),
        PACK_SEEN.load(Ordering::Relaxed),
        CR3_SWITCHES.load(Ordering::Relaxed),
    );
    let _ = write!(
        w,
        " decl=t:{} e:{} f:{} p:{} d:{} i:{}",
        STEAL_D_THIEF.load(Ordering::Relaxed),
        STEAL_D_EMPTY.load(Ordering::Relaxed),
        STEAL_D_FLOOR.load(Ordering::Relaxed),
        STEAL_D_PINNED.load(Ordering::Relaxed),
        STEAL_D_DRAIN.load(Ordering::Relaxed),
        STEAL_D_IDLEFLOOR.load(Ordering::Relaxed),
    );
    // Review F13: carry the column cap onto THIS line too. `pack` and `spare` are sums over the
    // columns printed, so a capped machine under-reports packing and over-reports spare capacity —
    // the one direction in which this witness could certify headroom that is not there.
    if seen > n {
        let _ = write!(w, " cores={}/{} <CAPPED>", n, seen);
    }
    if w.overflow {
        serial_println!("{} <TRUNCATED>", w.as_str());
    } else {
        serial_println!("{}", w.as_str());
    }
}

// ── STORM-X86: the launch-boundary headroom probe ────────────────────────────────────────────────
//
// WHY IT EXISTS ON THIS ARCH. The `storm` verb raises a vug fleet in one command; on aarch64 it has
// always carried a census at the launch boundary, and the argument for that census is arch-neutral:
// every OTHER scheduler quantity is sampled on a clock of its own — `[schedx86] load` rides
// `x86_render_service`'s multi-second heartbeat, the vug CPU-pulse meter rides frames — and the few
// seconds in which a fleet is being BUILT are shorter than one of those windows. The launch boundary
// is the only clock that samples the machine at the instant its size changes. A `storm` that printed
// no census would be a load generator with no instrument, which is not what the verb is for.
//
// WHAT ITS SILENCE MEANS — the same rule as aarch64, for the same structural reason. Every `[storm]`
// line is emitted from the SHELL task, so it can only run while the shell is dispatched, and a fleet
// that starves the shell is one of the outcomes the probe is hunting. Its silence therefore refutes
// nothing. Two properties make that silence READABLE: `pre` is emitted before the first launch and
// one line after EACH successful launch, so the last `[storm] k=` on the wire names the launch after
// which the shell stopped reporting. On x86 NO instrument survives a starved shell — the
// `[schedx86] load` heartbeat is emitted from `x86_render_service`, the SAME task that dispatches
// shell commands, so both stop together (review-corrected: the aarch64 census can lean on its
// timer-driven train; this one cannot). A truncated `[storm]` tail plus a stopped `load` train is
// ONE silence, not two witnesses — never read a missing `post` as a clean run.
//
// WHAT IS DELIBERATELY DIFFERENT FROM THE aarch64 CENSUS, stated so a two-arch capture is not
// mis-read as a regression on one of them:
//   * no EL0 `runnable/committed` pair. x86 keeps no per-core ring-3 residency counters (aarch64's
//     `EL0_RESIDENTS` has no twin here), and the honest report of a quantity this arch does not
//     measure is its ABSENCE, not a zero. The ring-3 population is reported instead by the process
//     rows and user slots the verb prints around these lines.
//   * no `below-band` run-queue depth. There is no service priority band on x86 (`spawn_prio` and
//     `PRIO_SERVICE` are aarch64's), so `q` is the whole ready queue and there is nothing to split
//     it against.
//   * `busy` uses the THREE-form rendering of [`emit_load_witness`] verbatim — `NN%` measured,
//     `NN%*(name)` inferred, `--` absent. That distinction is the load instrument's whole thesis on
//     this arch, and a boundary sample that flattened it back into a bare percent would be the one
//     place a stale or deduced number is most likely to be read as a measurement.
//
// COST. One `RUN_QUEUES[c]` acquisition per core, held across `len()` only, taken with interrupts
// masked — the same bounded, non-nested snapshot `emit_load_witness` takes and for the identical
// WEDGE-4 `<W1>` reason (`run_queue_len` locks without masking; this runs from a preemptible task).
// The formatting and the UART write happen with IF restored. Once per launch, never per frame.

/// STORM-X86 — one boundary sample: per-core saturation, ready-queue depth, and cumulative context
/// switches, under the caller's `phase` label so a capture reads back in launch order.
///
/// Arch-neutral name-and-shape mirror of aarch64's `storm_probe`; see the block above for what the
/// fields mean on THIS arch, which two aarch64 columns are deliberately absent, and what this line's
/// absence does not prove.
pub fn storm_probe(phase: &str) {
    use core::fmt::Write;
    let seen = crate::arch::acpi::cpu_count().max(1);
    let n = meter_cpu_count();

    // ── snapshot (IF=0) — R1/H1's requirement, not tidiness: see the block above ────────────────
    let mut rows = [LoadRow::blank(); MAX_CPUS];
    x86_64::instructions::interrupts::without_interrupts(|| {
        for (c, row) in rows.iter_mut().enumerate().take(n) {
            let ld = core_load(c);
            *row = LoadRow {
                pct: ld.busy_pct_recent,
                tracked: ld.tracked,
                pegged: ld.pegged,
                name: ld.last_task,
                sw: ld.ctx_switches,
                q: run_queue_len(c),
            };
        }
    });

    // ── format + emit (IF restored) ─────────────────────────────────────────────────────────────
    let mut w = LineBuf::new();
    let _ = write!(w, "[storm] {} | busy", phase);
    for (c, row) in rows.iter().enumerate().take(n) {
        if !row.tracked {
            let _ = write!(w, " c{}=--", c);
        } else if row.pegged {
            let (nm, clip) = peg_name(row.name);
            let _ = write!(w, " c{}={}%*({}{})", c, row.pct, nm, clip);
        } else {
            let _ = write!(w, " c{}={}%", c, row.pct);
        }
    }
    let mut ctx = 0u64;
    let _ = write!(w, " | rq(ready)");
    for (c, row) in rows.iter().enumerate().take(n) {
        let _ = write!(w, " c{}={}", c, row.q);
        ctx += row.sw;
    }
    let _ = write!(w, " | ctx={}", ctx);
    if seen > n {
        let _ = write!(w, " cores={}/{} <CAPPED>", n, seen);
    }
    if w.overflow {
        serial_println!("{} <TRUNCATED>", w.as_str());
    } else {
        serial_println!("{}", w.as_str());
    }
}

/// STORM-X86 — the FULL boundary block, emitted at the two ends of a storm (the per-launch lines in
/// between are [`storm_probe`] alone, which is the cheap half).
///
/// It is [`storm_probe`] followed by the standing load witness re-emitted at THIS instant instead of
/// on its own heartbeat, tagged with the phase so a capture can tell a boundary emission from a
/// periodic one. That pairing is the point: the `[storm]` line carries the boundary-specific totals,
/// and the `[schedx86] load` line beside it is in the exact wording the rest of the capture uses, so
/// a storm run and a steady-state run are read with one vocabulary.
///
/// aarch64's census additionally chains `[pulse5]`/`[spread4]`/`[prio]`; those instruments have no
/// x86 twin in this arc, and re-emitting a line this arch does not produce is not available to be
/// got wrong. Nothing here CONSUMES a periodic instrument's state — `emit_load_witness` only reads
/// the per-core accounts, so calling it at a boundary does not shorten any window the heartbeat is
/// about to report (the defect aarch64's census documents at `prio_witness`).
pub fn storm_census(phase: &str) {
    storm_probe(phase);
    // VUGSPREAD (review F17/F7c): re-arm the per-steal witness at the launch boundary.
    //
    // `STEAL_LOG_MAX` names the first 24 migrations of a boot and then goes quiet forever. Before
    // this arc that cap was generous — Boot AS spent its whole 24 on nothing, because there was ONE
    // steal in ten minutes. With the corrector actually able to see the packing it is the opposite
    // problem: a settling fleet burns the cap during early boot on migrations nobody is asking
    // about, and the storm that the arc is *for* then reports its moves as an uninterpretable
    // increment on `steal=`, with no names, no source cores and no `m=` churn counts. The boot that
    // is supposed to settle this question would be the one boot that could not answer it.
    //
    // Reset at the boundary rather than raising the cap: the cap is what keeps a thrashing fleet
    // from flooding the wire, and raising it would trade a bounded silence for an unbounded flood.
    // Zeroing here re-arms exactly 24 named lines per storm phase, which is a launch's worth. The
    // cumulative `steal=`/`m1`/`mh`/`remig` totals on `[spread]` are untouched by this and keep
    // counting across the reset, so nothing measured is lost — only the naming is renewed.
    STEAL_LOG_COUNT.store(0, Ordering::Relaxed);
    emit_load_witness(&alloc::format!("-storm-{}", phase));
}

/// A task name clipped to [`PEG_NAME_CAP`] bytes at a UTF-8 character boundary, so the pegged-core
/// suffix cannot blow the line bound derived at [`LINEBUF_CAP`]. Returns the slice and a marker that
/// is `"+"` when clipping occurred — a silently shortened name is a name the reader would mis-match
/// against a spawn site, which is the same lie class `<TRUNCATED>` and `<CAPPED>` exist to prevent.
fn peg_name(name: &'static str) -> (&'static str, &'static str) {
    if name.len() <= PEG_NAME_CAP {
        return (name, "");
    }
    let mut end = PEG_NAME_CAP;
    while end > 0 && !name.is_char_boundary(end) {
        end -= 1;
    }
    (&name[..end], "+")
}

/// True once the BSP has finished SMP verification and turned scheduling on. Gates the timer
/// handler's preempt branch so the pre-scheduler smoke test (`smp::verify_smp`) is provably
/// identical to before (no context switches during it).
static SCHED_ACTIVE: AtomicBool = AtomicBool::new(false);

/// Releases the APs from their post-online wait loop into `run()`. Set by the BSP only after
/// `verify_smp` has run against idle APs.
static SCHED_GO: AtomicBool = AtomicBool::new(false);

/// Monotonic task-id source.
static NEXT_TID: AtomicU64 = AtomicU64::new(1);

/// A CPU's ready tasks, bucketed by EFFECTIVE level. A task normally sits at its base priority
/// level, but the aging sweep (`age`) may transiently lift a long-waiting task to a higher level so
/// strict priority does not starve it; on its next enqueue it re-bases. One spinlock (in
/// `RUN_QUEUES`) guards all levels; held only briefly (push/pop are O(NUM_PRIORITIES); `age` is
/// O(ready tasks)) and always with IF=0.
///
/// Two distinct placement operations share these levels: ENQUEUE (`push`) re-bases a task to its
/// base-priority level and ZEROES its aging clock; RELOCATE (`age`) moves a task one level UP
/// without touching its base priority. They must not be confused (relocating via `push` would be a
/// no-op promotion that leaves starvation intact).
struct RunQueue {
    levels: [VecDeque<Box<Task>>; NUM_PRIORITIES],
}

impl RunQueue {
    fn with_capacity(cap: usize) -> Self {
        RunQueue { levels: core::array::from_fn(|_| VecDeque::with_capacity(cap)) }
    }
    /// FRESH ENQUEUE at the task's BASE priority level (FIFO within the level), clamped in range, and
    /// reset its aging state. Used on spawn and on WAKE (`make_ready`) — a task that just became
    /// runnable (newly created, or unblocked after doing its work) starts over at base, so strict
    /// priority is preserved for genuinely new work. Zeroes `wait_ticks` (it only ages while WAITING)
    /// and re-bases `effective_level` to the base level. NOT used for a mere yield/preempt re-enqueue
    /// (that is `requeue`, which preserves promotion progress).
    fn push(&mut self, mut task: Box<Task>) {
        task.wait_ticks = 0;
        // R1 / rtpi: enqueue at the EFFECTIVE (inheritance-aware) priority, so a boosted holder that
        // becomes runnable lands above the mid-priority tasks it must not sit behind. The knob-off arm
        // is the pre-arc expression verbatim (`sched_prio` exists only in the `rtpi` build), so an
        // unarmed build is byte-identical here.
        #[cfg(feature = "rtpi")]
        let level = (sched_prio(&task) as usize).min(NUM_PRIORITIES - 1);
        #[cfg(not(feature = "rtpi"))]
        let level = (task.priority as usize).min(NUM_PRIORITIES - 1);
        task.effective_level = level as u8;
        self.levels[level].push_back(task);
    }
    /// RE-ENQUEUE a task that switched back READY from a DISPATCH (yield or timer preempt), decaying
    /// its transient effective level by ONE toward base rather than resetting all the way (as `push`
    /// would). This is the `current_level` refinement: an intermediate dispatch — the task got a slice
    /// while climbing, e.g. because a contended level momentarily drained under bursty load — no longer
    /// erases a multi-level promotion, so the task re-climbs at most one level instead of from base.
    /// Base `priority` is untouched (immutable); the new level is clamped to `>= base`, so a task never
    /// decays below its own priority and, absent contention, settles back at base within a few
    /// dispatches (strict priority restored). Resets the aging clock for the new level.
    fn requeue(&mut self, mut task: Box<Task>) {
        // R1 / rtpi: the decay floor is the EFFECTIVE priority, so a boosted holder preempted
        // mid-critical-section re-enqueues at (at least) its inherited level rather than decaying
        // toward its base and back under the mid-priority tasks. Knob-off arm is the pre-arc verbatim.
        #[cfg(feature = "rtpi")]
        let base = (sched_prio(&task) as usize).min(NUM_PRIORITIES - 1);
        #[cfg(not(feature = "rtpi"))]
        let base = (task.priority as usize).min(NUM_PRIORITIES - 1);
        let cur = (task.effective_level as usize).min(NUM_PRIORITIES - 1);
        let level = cur.saturating_sub(1).max(base);
        task.wait_ticks = 0;
        task.effective_level = level as u8;
        self.levels[level].push_back(task);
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
    /// SMPBAL-X86 — remove and return the first STEAL-ELIGIBLE ready task for a thief on `thief_cpu`,
    /// scanning LOW→HIGH priority (take a core's BACKGROUND work first, never rob it of its most
    /// urgent task — note `.iter_mut()`, NOT the `.rev()` `pop_highest` uses) and front-first within a
    /// level (oldest waiter). Returns `None` when the queue holds only pinned or excluded work.
    ///
    /// Runs on the THIEF's core under the VICTIM's run-queue lock. Every task in a run queue is
    /// `STATE_READY` — a running task is out of the queue in `current`, a blocked one is in a wait
    /// queue or a sleeper list — so anything reachable here is safe to re-home. `wait_ticks` and
    /// `effective_level` are read/written under this same lock, satisfying their "never cross-CPU"
    /// discipline; the thief's `push` re-bases both — which is a BEHAVIOUR CHANGE, not an
    /// assurance (review C6): a stolen task loses its aging promotion and restarts at base
    /// priority on the thief. Benign for the ring-3 fleet this arc places (they re-age in ms),
    /// stated so nobody reads a stolen task's level reset as a scheduler bug.
    ///
    /// THREE filters, and all three are load-bearing:
    ///   * `steal_ok` — the pin contract (`Task::steal_ok`). Render / input / usb-pump and every
    ///     fixture named a core, so they are skipped and left exactly where they were placed.
    ///   * cooperative ring-3 onto core 0 — a task with RFLAGS.IF clear in ring 3 masks the timer for
    ///     its lifetime, and core 0 is the sole advancer of the global ms-clock. `pick_cpu` encodes
    ///     the same rule for PLACEMENT; it has to be repeated here because a later migration is a
    ///     placement decision that `pick_cpu` never sees.
    ///   * VUGSPREAD-COOL — a task that migrated within its ESCALATING cooldown window
    ///     ([`steal_cooldown_ms`]: `STEAL_COOLDOWN_MS << min(steal_esc, cap)`, 32…256 ms) is left
    ///     where it is, so it runs on its new home before another idle core yanks it back — longer
    ///     each time it is re-stolen, until the window outlasts the wake/block cadence and it settles.
    ///     This is the RUNNING-victim ping-pong brake; each skip bumps [`STEAL_COOL_SKIP`]. A task whose only
    ///     obstacle was the cooldown is passed over exactly like a pinned one, so an empty return still
    ///     reads as `p`/[`STEAL_D_PINNED`] at the pass level — see that counter's doc.
    ///
    /// SPREADSETTLE — and the THIRD filter, and only the third, has an override. `cool_bypass` says
    /// the caller has established that this thief has been CONTINUOUSLY empty for at least
    /// [`STEAL_COOL_BYPASS_MS`] against a victim that is running with ready work behind it, i.e.
    /// that the cooldown here is declining a move that would in fact have helped rather than
    /// refusing a ping-pong. Under it the window is not consulted and a cooling task is taken. The
    /// first two filters are NEVER bypassed and the parameter cannot reach them: the pin contract
    /// and the cooperative-ring-3/core-0 rule are correctness, not tuning. Each override that
    /// actually took a task the window would have refused bumps [`STEAL_COOL_BYPASS`]; one that
    /// happened to land on an already-eligible task bumps nothing, so `byp` counts overrides that
    /// MATTERED and can be read straight against `cool`.
    ///
    /// `now_ms` is `arch::ms()`, read ONCE by the caller and threaded in: it is globally coherent
    /// (`APIC_TICKS`), so comparing it against each task's `migrate_ms` is a sound cross-core elapsed,
    /// and reading it once keeps every candidate in this walk judged against one instant.
    ///
    /// O(ready tasks) worst case, and off the switch hot path — only an idle core with an empty queue
    /// ever calls it.
    fn steal_one(&mut self, thief_cpu: usize, now_ms: u64, cool_bypass: bool) -> Option<Box<Task>> {
        for level in self.levels.iter_mut() {
            let pos = level.iter().position(|t| {
                if !t.steal_ok || (thief_cpu == 0 && t.is_cooperative_user()) {
                    return false;
                }
                // VUGSPREAD-COOL — refuse a re-steal inside the cooldown window. `migrate_ms == 0`
                // (never migrated) always clears it, so the first corrective steal is never delayed.
                // The window ESCALATES with the task's own RECENT churn (`steal_cooldown_ms` over
                // `Task::steal_esc`): Boot B proved a flat window only stretches the ping-pong's
                // period and boot-4 proved an undecaying one saturates; see the `STEAL_COOLDOWN_MS`
                // doc block for both readings and the shape that answers them.
                //
                // SPREADSETTLE — the test is EVALUATED even under `cool_bypass`, and then overridden.
                // Evaluating it is what lets `byp` count the overrides that actually took a task the
                // window would have refused, instead of every steal a long-idle thief happens to
                // make; the branch is one shift and one compare on a path that already took a remote
                // run-queue lock, so the honest number is free.
                #[cfg(not(feature = "rtpi"))]
                if t.migrate_ms != 0
                    && now_ms.saturating_sub(t.migrate_ms) < steal_cooldown_ms(t.steal_esc)
                {
                    if cool_bypass {
                        STEAL_COOL_BYPASS.fetch_add(1, Ordering::Relaxed);
                        return true;
                    }
                    STEAL_COOL_SKIP.fetch_add(1, Ordering::Relaxed);
                    return false;
                }
                // R1 / rtpi — the same cooldown, with ONE exemption: a PRIORITY-BOOSTED holder
                // (`sched_prio > priority` — it holds a lock a strictly-higher task is blocked on) is
                // ALWAYS stealable, cooldown or not. Holding such a task on a saturated home for up to
                // `STEAL_COOLDOWN_MS` is a bounded priority-inversion window — precisely what this arc
                // exists to close — so an idle core must be free to pull it and run the critical
                // section out, releasing the high-priority waiter. VUGSPREAD-COOL's ping-pong brake and
                // priority inheritance thus compose without reopening the inversion the cooldown would
                // otherwise create. (Knob-off, the `not(rtpi)` branch above is vug-storm's exact code.)
                #[cfg(feature = "rtpi")]
                if t.migrate_ms != 0
                    && now_ms.saturating_sub(t.migrate_ms) < steal_cooldown_ms(t.steal_esc)
                    && sched_prio(t.as_ref()) <= t.priority
                {
                    if cool_bypass {
                        STEAL_COOL_BYPASS.fetch_add(1, Ordering::Relaxed);
                        return true;
                    }
                    STEAL_COOL_SKIP.fetch_add(1, Ordering::Relaxed);
                    return false;
                }
                true
            });
            if let Some(pos) = pos {
                return level.remove(pos);
            }
        }
        None
    }
    /// VUGSPREAD: `(ready, pinned)` for this queue — how many READY tasks it holds, and how many of
    /// those [`steal_one`](Self::steal_one) may never take (`!steal_ok`). Taken under the queue's own
    /// lock, by the `[spread]` witness only; never consulted on a scheduling path.
    ///
    /// The PAIR is the instrument. `ready` alone cannot separate "this core is packed and no idle
    /// core has looked yet" from "this core is packed with work no idle core is ALLOWED to take",
    /// and those two diagnoses want opposite repairs — the first a corrector that runs, the second a
    /// pin contract that is too wide. A census that printed one number would read identically under
    /// both, which is the class of witness this tree does not accept.
    ///
    /// `pinned` counts the `steal_ok` filter ONLY, not `steal_one`'s second filter (a cooperative
    /// ring-3 task that a core-0 thief must skip). Those two differ: this census is a property of the
    /// QUEUE, while the second filter is a property of the (queue, thief) pair and would print a
    /// different number for every core that read it. Review F8-doc — say the bound rather than imply
    /// it: this is O(ready tasks) over `NUM_PRIORITIES` deques, i.e. the same walk `len()` sums over,
    /// and it is bounded in practice by `RUNQ_CAPACITY` (64) per level rather than by anything
    /// structural. It runs inside the witness's masked section, at the witness's rate, and nowhere
    /// else.
    fn census(&self) -> (usize, usize) {
        let mut ready = 0;
        let mut pinned = 0;
        for level in self.levels.iter() {
            for t in level.iter() {
                ready += 1;
                if !t.steal_ok {
                    pinned += 1;
                }
            }
        }
        (ready, pinned)
    }
    /// Priority-aging sweep (anti-starvation): RELOCATE every ready task that has now waited at
    /// least `AGE_TICKS` one level UP, carrying any surplus credit to the next sweep. `elapsed` is
    /// the local ticks since the previous sweep. Run on the OWNING CPU under the run-queue lock.
    ///
    /// Iterating HIGH→LOW is load-bearing: a task promoted from `level` into `level + 1` lands in a
    /// level that was ALREADY processed this sweep, so it is never revisited (exactly-once per
    /// sweep, no runaway multi-level jump). Within a level, popping exactly `n = len()` from the
    /// front and pushing kept tasks to the back rotates the deque full-circle, preserving FIFO.
    /// Relocation is a raw `VecDeque` move that leaves `priority` (base) untouched — NOT `push`.
    ///
    /// `effective_level` is kept == the level the task actually occupies (bumped on promotion), so a
    /// later `requeue` after a dispatch can decay it by ONE level instead of dropping it to base. This
    /// is the refinement: without it, reset-on-dispatch made the starvation bound `~2*AGE_TICKS` per
    /// level only when NO intermediate level drains, blowing up under bursty mixed load (a dispatch at
    /// an intermediate level re-based the climb); preserving the level across a dispatch caps the
    /// re-climb at one level, so the bound holds at `~2*AGE_TICKS` per level regardless of intermediate
    /// drains.
    fn age(&mut self, elapsed: u32) {
        for level in (0..NUM_PRIORITIES - 1).rev() {
            let n = self.levels[level].len();
            for _ in 0..n {
                let mut task = self.levels[level].pop_front().expect("age: len/pop mismatch");
                task.wait_ticks = task.wait_ticks.saturating_add(elapsed);
                if task.wait_ticks >= AGE_TICKS {
                    task.wait_ticks -= AGE_TICKS; // carry surplus credit, don't discard it
                    debug_assert!(level + 1 < NUM_PRIORITIES, "age: promotion above top level");
                    task.effective_level = (level + 1) as u8; // track the RELOCATE destination
                    self.levels[level + 1].push_back(task); // RELOCATE up one level (base unchanged)
                } else {
                    debug_assert_eq!(
                        task.effective_level as usize, level,
                        "age: effective_level out of sync with occupied level"
                    );
                    self.levels[level].push_back(task);
                }
            }
        }
    }
    fn len(&self) -> usize {
        self.levels.iter().map(VecDeque::len).sum()
    }

    /// R1 / rtpi — RELOCATE a READY task UP to `level` for priority inheritance. Finds the `Box` whose
    /// ADDRESS equals the identity token `owner` across all levels; if it sits BELOW `level`, removes
    /// and re-inserts it at `level` (updating `effective_level` to match, the invariant `age` keeps).
    /// Returns `true` iff a match was found (whether or not it needed moving).
    ///
    /// Runs under this queue's own lock (the DONOR may be on another CPU — the same cross-CPU-under-
    /// the-owner's-lock discipline `try_steal` uses), so touching `effective_level` here is sound
    /// exactly as the thief's `push` is. `owner` is COMPARED by address, never dereferenced, and the
    /// task it matches is dereferenced only through the queue's OWN live `Box` — so a stale/reused
    /// `owner` at worst relocates a wrong ready task upward; the unearned elevation then decays one
    /// level per requeue (`requeue` steps `effective_level` down a single level per dispatch, it does
    /// not snap back to `sched_prio` in one step) — never a use-after-free. A task NOT found raced out
    /// of the queue; its held locks' boosts re-level it on its next enqueue. O(ready tasks), off the
    /// hot path.
    #[cfg(feature = "rtpi")]
    fn pi_relocate(&mut self, owner: u64, level: usize) -> bool {
        let level = level.min(NUM_PRIORITIES - 1);
        for l in 0..NUM_PRIORITIES {
            if let Some(pos) = self.levels[l]
                .iter()
                .position(|t| t.as_ref() as *const Task as u64 == owner)
            {
                if l >= level {
                    return true; // already at or above the target level — nothing to do
                }
                let mut task = self.levels[l].remove(pos).expect("pi_relocate: pos/remove mismatch");
                task.effective_level = level as u8;
                self.levels[level].push_back(task);
                return true;
            }
        }
        false
    }
}

lazy_static! {
    /// Per-CPU multilevel run queues. The lock protects only the queue structure; a `Task`'s own
    /// fields are touched solely by the CPU that owns it. Cross-CPU `spawn`/wake pushes under the
    /// lock. Each level is pre-reserved so `push` never reallocates under the lock.
    static ref RUN_QUEUES: [SpinMutex<RunQueue>; MAX_CPUS] =
        core::array::from_fn(|_| SpinMutex::new(RunQueue::with_capacity(RUNQ_CAPACITY)));

    /// Per-CPU sleeper lists: tasks blocked in `sleep_ticks`, with their wake deadline (this CPU's
    /// tick count). Touched ONLY by `run()` on the owning CPU (parked there on switch-back, drained
    /// at the loop top), so the lock is always uncontended — it exists only so the field is
    /// interior-mutable, not for cross-CPU synchronisation.
    static ref SLEEPERS: [SpinMutex<VecDeque<Sleeper>>; MAX_CPUS] =
        core::array::from_fn(|_| SpinMutex::new(VecDeque::with_capacity(RUNQ_CAPACITY)));
}

/// RQMASK (SR10310) — run `f` on `cpu`'s run queue with interrupts off for the whole hold. A holder preempted by its own
/// core's tick can only run again through the dispatcher, which takes the same lock at IF=0 and spins for ever; every other
/// core then stops at its next idle pass, in [`try_steal`]'s peek. aarch64's twin is `RqGuard`. Every caller that may have
/// IF=1 goes through here; `f` must not block or print.
#[inline]
fn rq_masked<R>(cpu: usize, f: impl FnOnce(&mut RunQueue) -> R) -> R {
    x86_64::instructions::interrupts::without_interrupts(|| f(&mut RUN_QUEUES[cpu].lock()))
}

/// WEDGE-4 probe (x86 half of the cross-arch W4 candidate, relayed r23s1q). `RUN_QUEUES`' doc says
/// the lock is "held only briefly" — but briefly is not the same as ATOMICALLY. The dispatcher
/// (`run`) and `timer_preempt` both operate with IF=0, while the spawn/wake paths (`spawn_inner`,
/// `spawn_user_inner`, `make_ready`) acquired a queue lock with IF possibly 1 until RQMASK (SR10310) sent every
/// such caller through [`rq_masked`]; the probe stays to name a new one. A quantum expiry
/// landing inside one of those unmasked critical sections switches the holder out MID-HOLD; the
/// scheduler context then takes `RUN_QUEUES[cpu].lock()` IRQ-masked and spins on a lock whose
/// holder can only ever run again through this very dispatcher. Permanent, silent, no panic —
/// the P66/P68/s44 death shape, needing no Pi hardware.
///
/// Two probes, both using the WEDGE-2 raw-byte primitive (no lock, bounded poll) so the instrument
/// cannot itself block on anything the dying chain holds:
/// * `<W1>` — `timer_preempt` fired while this CPU was inside an unmasked run-queue critical
///   section AND is about to context-switch away from it. The window exists; capped at 16 emits.
/// * `<W2>` — the dispatcher's own run-queue acquisition exceeded its spin bound (~seconds). The
///   wedge is HAPPENING on this core, named at wedge time instead of spinning silently. Capped at
///   4 emits, then falls back to the ordinary blocking acquisition (behaviour unchanged).
///
/// Knob-gated with the rest of the wedge instrumentation family (`UNAOS_WEDGE2=1`): default-off
/// builds carry no flag writes, no tokens, no extra branch in the dispatch loop.
#[cfg(feature = "wedge2")]
mod wedge4 {
    use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

    /// Per-CPU: "this CPU is inside a run-queue critical section it entered with IRQs unmasked."
    /// Set BEFORE the acquisition begins (the spin is part of the window) and cleared after the
    /// guard drops. Relaxed everywhere: it gates a diagnostic token and orders nothing.
    pub static IN_RQ: [AtomicBool; super::MAX_CPUS] =
        [const { AtomicBool::new(false) }; super::MAX_CPUS];
    static W1_EMITS: AtomicU32 = AtomicU32::new(0);
    static W2_EMITS: AtomicU32 = AtomicU32::new(0);

    /// Mark this CPU inside the window. Caller clears with [`leave`] on the SAME INDEX it entered
    /// with, and every call site captures that index into a stack local before `enter` and passes
    /// the same local to `leave` — so the flag it sets is the flag it clears.
    ///
    /// SMPBAL-X86 CORRECTION. The justification used to be "a preempted task resumes on the
    /// queue-owning CPU it was pinned to". That is no longer true — `try_steal` migrates tasks — but
    /// the mechanism survives unchanged, because it never depended on the pin: it depends on the
    /// captured local, which travels with the task. What DOES change is the meaning of the `<W1>`
    /// token on the wire: read it as "some core was mid-enqueue", not "this core was". A task that
    /// migrates between `enter` and `leave` leaves the flag set on the core it entered on, which is
    /// the core whose lock it actually took, so the attribution is still the honest one.
    pub fn enter(cpu: usize) {
        IN_RQ[cpu].store(true, Ordering::Relaxed);
    }
    pub fn leave(cpu: usize) {
        IN_RQ[cpu].store(false, Ordering::Relaxed);
    }

    // Through `wedge2::mark`, not a local loop: `mark` is `#[inline(never)]`, which is what keeps
    // the token a real string in the image — the strings census depends on that (a local loop gets
    // unrolled into byte constants and the census reads 0 for a token that emits fine).
    fn emit(counter: &AtomicU32, cap: u32, tok: &str) {
        if counter.fetch_add(1, Ordering::Relaxed) < cap {
            crate::wedge2::mark(tok);
        }
    }

    /// W4-A: called from `timer_preempt` (IF=0) just before it switches away from the current task.
    pub fn note_preempt_in_rq(cpu: usize) {
        if IN_RQ[cpu].load(Ordering::Relaxed) {
            emit(&W1_EMITS, 16, "<W1>");
        }
    }

    /// W4-B: acquire `m` with a bounded spin; name the stall on the wire if the bound trips, then
    /// block exactly as the un-instrumented path would. The bound (~2e8 polls) is seconds of wall
    /// clock — three orders of magnitude past any legitimate hold of this lock.
    pub fn lock_or_squawk<'a, T>(m: &'a super::SpinMutex<T>) -> crate::sync::MutexGuard<'a, T, spin::Spin> {
        let mut spins: u64 = 0;
        loop {
            if let Some(g) = m.try_lock() {
                return g;
            }
            spins += 1;
            if spins == 200_000_000 {
                emit(&W2_EMITS, 4, "<W2>");
            }
            core::hint::spin_loop();
        }
    }
}

/// A parked sleeper: its wake deadline (owning CPU's tick count) and the task.
struct Sleeper {
    deadline: u64,
    task: Box<Task>,
}

/// TESTWATCH (B532/B533): is task `tid` in a timed park (a wake source exists)? `Some(true)` found in a
/// `SLEEPERS` list, `Some(false)` in none of them (every list read), `None` when a list was busy. Never waits.
pub fn sleeping(tid: u64) -> Option<bool> {
    let mut all_read = true;
    for cpu in 0..MAX_CPUS {
        match SLEEPERS[cpu].try_lock() {
            Some(l) => {
                if l.iter().any(|s| s.task.id as u64 == tid) {
                    return Some(true);
                }
            }
            None => all_read = false,
        }
    }
    if all_read { Some(false) } else { None }
}

// ---------------------------------------------------------------------------------------------
// Context switch (the only assembly in the scheduler)
// ---------------------------------------------------------------------------------------------

// `switch_context(old_rsp: *mut u64, new_rsp: u64)` — SysV: rdi = old_rsp, rsi = new_rsp.
// Saves RFLAGS + the callee-saved registers of the current context onto the current stack, stores
// the resulting rsp through `old_rsp`, loads `new_rsp`, restores that context's saved registers +
// RFLAGS, and `ret`s into it. Caller-saved registers need no saving — `switch_context` is a normal
// C-ABI call, so the compiler already treats them as clobbered around it. A true naked symbol (no
// compiler prologue/epilogue): the first instruction is `pushfq`, the last is `ret`.
//
// Stack frame it builds/consumes, from the saved rsp upward:
//   [rsp+ 0] r15  [+ 8] r14  [+16] r13  [+24] r12  [+32] rbx  [+40] rbp  [+48] RFLAGS  [+56] rip
core::arch::global_asm!(
    "
    .globl switch_context
    switch_context:
        pushfq
        push rbp
        push rbx
        push r12
        push r13
        push r14
        push r15
        mov [rdi], rsp
        mov rsp, rsi
        pop r15
        pop r14
        pop r13
        pop r12
        pop rbx
        pop rbp
        popfq
        ret
    "
);

unsafe extern "C" {
    fn switch_context(old_rsp: *mut u64, new_rsp: u64);
}

/// First code every kernel thread runs. Reached when `switch_context` `ret`s into a freshly-built
/// initial frame. Establishes an ABI-clean, interrupts-on context, then runs the task body.
extern "C" fn task_trampoline() -> ! {
    // The switch carried RFLAGS, but be belt-and-suspenders ABI-clean: DF=0 for rep-string ops.
    unsafe { core::arch::asm!("cld", options(nomem, nostack, preserves_flags)) };
    // Kernel threads run with interrupts ENABLED (so the timer can preempt them). The fresh frame
    // started masked (INITIAL_RFLAGS has IF=0); turn them on now.
    x86_64::instructions::interrupts::enable();

    // `current` was published (Release) by `run()` strictly before the switch into us.
    let cpu = percpu::this_cpu().cpu_index as usize;
    let raw = SCHED[cpu].current.load(Ordering::Acquire) as *const Task;
    debug_assert!(!raw.is_null(), "task_trampoline: current is null");
    let (entry, arg) = unsafe { ((*raw).entry, (*raw).arg) };

    entry(arg);

    // WINX-7: the completion `post()` moved DOWN into `exit()`, which this call reaches immediately.
    // It used to live here, which was correct while only KERNEL threads were joinable — a kernel
    // thread's one completion edge is "entry returned". A ring-3 THREAD (`spawn_user_thread`) never
    // runs `entry` at all: it `iretq`s to ring 3 and finishes at `SYS_THREAD_EXIT`, a fault-kill, or
    // the scheduler's `KillSwitch` reap, none of which pass through here. Putting the post at the
    // single terminus every task funnels through means one implementation covers all four edges and
    // a joiner can never be stranded on a thread that died some way its author did not anticipate.
    unsafe {
        debug_assert!(
            (*raw).state.load(Ordering::Acquire) == STATE_RUNNING && (*raw).cpu as usize == cpu,
            "task_trampoline: task not running on its own CPU at completion"
        );
    }
    exit();
}

/// Build a fresh task's initial stack frame so the first `switch_context` into it lands in
/// `trampoline` (`task_trampoline` for kernel threads, `user_task_trampoline` for ring-3 tasks)
/// with an ABI-correct stack. Returns the value to store in `ctx_rsp`.
///
/// SysV requires rsp ≡ 8 (mod 16) at a function's first instruction (a `call` pushes an 8-byte
/// return address onto a 16-aligned rsp). After `switch_context` pops 6 regs + RFLAGS and `ret`s,
/// the trampoline sees rsp = (rip slot) + 8, so the rip slot must be 16-aligned — equivalently
/// `new_rsp ≡ 8 (mod 16)`. We CONSTRUCT that (don't merely assume it) and assert it.
fn build_initial_frame(stack: &mut [u8], trampoline: extern "C" fn() -> !) -> u64 {
    let base = stack.as_mut_ptr() as usize;
    // Align the frame top DOWN to 16. The 8 frame qwords sit below it; the slot at `top` itself
    // is left unused padding.
    let top = (base + stack.len()) & !0xF;
    // new_rsp points at the lowest frame slot (r15). 9 qwords below `top` (one pad + rip + RFLAGS
    // + 6 regs) ⇒ new_rsp = top - 72, which is ≡ 8 (mod 16).
    let new_rsp = top - 72;
    assert_eq!(new_rsp % 16, 8, "build_initial_frame: misaligned task stack");

    unsafe {
        let p = new_rsp as *mut u64;
        // Callee-saved registers (zeroed) consumed by the 6 pops.
        for i in 0..6 {
            p.add(i).write(0);
        }
        p.add(6).write(INITIAL_RFLAGS); // consumed by popfq
        p.add(7).write(trampoline as *const () as u64); // consumed by ret
    }
    new_rsp as u64
}

// ---------------------------------------------------------------------------------------------
// Public API: spawn / yield / exit
// ---------------------------------------------------------------------------------------------

/// Shared spawn path: build a kernel thread at `priority` (optionally carrying a `done_sem`
/// completion signal for `join`), enqueue it on `target_cpu`'s run queue, and poke that CPU. Returns
/// the new task's id. `target_cpu` must be an online AP, or [`CPU_AUTO`] to let `pick_cpu` place it
/// (which also makes it steal-eligible — see `Task::steal_ok`).
fn spawn_inner_with(
    name: &'static str,
    entry: fn(usize),
    arg: usize,
    target_cpu: usize,
    priority: u8,
    mut stack: Box<[u8]>, slot: Box<core::mem::MaybeUninit<Task>>, // RESTARTALLOC (B1022): the slab (painted + armed) and the Task's box come in ALLOCATED: `spawn_inner` (file tail) allocates both, the singleton restart hands over its SPARE
    done_sem: Option<Arc<Semaphore>>, kill: Option<Arc<KillSwitch>>, // SHELLTASK2 (B474): a kernel task may carry a TEARDOWN-1 kill switch
) -> u64 {
    // SMPBAL-X86: the pin contract is decided from the REQUESTED value, before placement resolves it.
    // A kernel task is never a cooperative ring-3 task, so the core-0 exclusion does not apply.
    let steal_ok = target_cpu == CPU_AUTO;
    let target_cpu = pick_cpu(target_cpu, false, name);
    assert!(target_cpu < MAX_CPUS, "spawn: target_cpu out of range");

    // RENDSTACK: the slab is `stack_bytes` USABLE plus the guard span below it. `paint_stack` lays
    // the guard and (under `witness`) the high-water poison; `build_initial_frame` is handed the
    // usable span ONLY, so no frame can be built inside the guard.
    // RESTARTALLOC (B1022): the slab's allocation, paint and guard arm moved verbatim to `spawn_slab` (file tail): a
    // caller that must not allocate (the singleton restart) passes a slab it built while the heap was free.
    let ctx_rsp = build_initial_frame(&mut stack[STACK_GUARD..], task_trampoline);

    let id = NEXT_TID.fetch_add(1, Ordering::Relaxed); crate::prof::note_task(id, name);
    let task = Box::write(slot, Task { // RESTARTALLOC (B1022): the box was allocated by the caller (the restart's spare, or `spawn_inner`); the literal is unchanged
        id,
        name,
        state: AtomicU8::new(STATE_READY),
        ctx_rsp,
        stack,
        entry,
        arg,
        cpu: target_cpu as u32,
        priority,
        wait_ticks: 0, // re-zeroed by push() on every enqueue; this satisfies the struct literal
        effective_level: 0, // re-based to `priority` by push() on enqueue (just below)
        done_sem,
        user_entry: 0,
        user_rsp: 0,
        user_cr3: 0,
        preemptible: false,
        kill,
        steal_ok,
        migrations: 0,
        steal_esc: 0,
        migrate_ms: 0,
        hint_placed: false,
        fpu: fpu::FpuArea::INIT, // FPU (B666): a fresh task starts from the initial x87/SSE image
        #[cfg(feature = "rtpi")]
        held: [const { AtomicU64::new(0) }; PI_HELD_MAX],
    });

    // WEDGE-4 `<W1>`: the caller may have IF=1; the hold itself is masked (`rq_masked`, SR10310).
    #[cfg(feature = "wedge2")]
    let w4cpu = percpu::this_cpu().cpu_index as usize;
    #[cfg(feature = "wedge2")]
    wedge4::enter(w4cpu);
    rq_masked(target_cpu, |q| q.push(task));
    #[cfg(feature = "wedge2")]
    wedge4::leave(w4cpu);
    poke_for(target_cpu, priority);
    id
}

/// Create a fire-and-forget kernel thread at `priority` on `target_cpu`. The task runs `entry(arg)`
/// and is freed when `entry` returns; there is no way to wait for it (use `spawn_joinable` for that).
pub fn spawn(name: &'static str, entry: fn(usize), arg: usize, target_cpu: usize, priority: u8) {
    spawn_inner(name, entry, arg, target_cpu, priority, spawn_stack_size(name), None, None);
}

/// RENDSTACK — [`spawn`] with a CALLER-SIZED kernel stack: the x86 twin of aarch64's `spawn_stack`,
/// and the honest fix for one deep path. `stack_bytes` is the USABLE span; [`STACK_GUARD`] is added
/// below it by [`spawn_inner`] as it is for every other task.
///
/// A size passed here MUST come with its measurement. The one caller today is the render service
/// (`main.rs`, both spawn sites), sized from the `:: STACK: render high=` readings the `witness`
/// probe takes on the service dump's ~5 s cadence — see the RENDSTACK block at the file tail.
/// Sizing one task is the fix; raising [`TASK_STACK_SIZE`] is not (see its note).
pub fn spawn_stack(
    name: &'static str,
    entry: fn(usize),
    arg: usize,
    target_cpu: usize,
    priority: u8,
    stack_bytes: usize,
) {
    spawn_inner(name, entry, arg, target_cpu, priority, stack_bytes, None, None);
}

/// Placeholder `entry` for ring-3 tasks: `spawn_user` stores this in `Task.entry`, but
/// `user_task_trampoline` never calls it (it `iretq`s to ring 3 instead). Panics if ever reached.
fn user_never(_: usize) {
    unreachable!("user task's kernel `entry` was called");
}

/// First code a ring-3 task runs at ring 0, reached when `switch_context` `ret`s into its freshly
/// built frame (IF masked, from INITIAL_RFLAGS). Unlike `task_trampoline` it does NOT enable
/// interrupts: ring 3 stays non-preemptible for U1a (the `iretq` frame carries IF clear — the M6a
/// mirror; preemptible ring 3 is a later arc). It records this task's kernel-stack top for the
/// syscall + fault paths, then drops to ring 3.
///
/// The task's Box kernel stack is abandoned across the `iretq`; the SYSCALL stub re-enters on it at
/// `syscall_kernel_rsp` = the stack TOP, so the shallow frame this trampoline used is simply
/// overwritten (control never returns to it — ring 3 leaves only via `syscall` or a fault, both of
/// which reset rsp to the top). The Box therefore needs headroom for the syscall handler; it has it.
extern "C" fn user_task_trampoline() -> ! {
    let cpu = percpu::this_cpu().cpu_index as usize;
    let raw = SCHED[cpu].current.load(Ordering::Acquire) as *const Task;
    debug_assert!(!raw.is_null(), "user_task_trampoline: current is null");
    let (entry, user_rsp, preemptible, thread_arg) =
        unsafe { ((*raw).user_entry, (*raw).user_rsp, (*raw).preemptible, (*raw).arg) };
    // U4x: TSS.RSP0 (used by the CPU on a ring-3 FAULT or timer preemption) and the per-CPU SYSCALL
    // kernel-rsp anchor (used by the SYSCALL stub — SYSCALL does not switch stacks itself) are BOTH
    // installed at the scheduler DISPATCH site (`run`) — NOT here — so, exactly like the CR3 install
    // U3.5 moved there, they are correct for BOTH this first entry AND a task RESUMED after a block or
    // preemption (which never re-enters this trampoline). That single dispatch install is what makes a
    // SECOND concurrent user task per core safe (U4x's parent + children): a syscall or fault from a
    // resumed task lands on ITS OWN kernel stack, never a just-freed sibling's. See `run`.

    // U3/U3.5: this task's private CR3 was installed by the scheduler DISPATCH path (`run`) before it
    // switched into this trampoline — NOT here — so the same CR3 install covers a RESUMED preempted
    // task too (which never re-enters this trampoline). `exit` restores the kernel CR3 + frees the
    // slot on teardown. The kernel half (kernel code, this Box kernel stack, GDT/TSS/IDT/percpu, the
    // iretq frame below) is shared into every per-process PML4, so running under the process CR3 pulls
    // nothing out from under us — only PML4[2] (the USER_BASE window) is private.

    // U3.5: a PREEMPTIBLE task drops to ring 3 with RFLAGS.IF SET so the timer can evict it; the
    // default cooperative task keeps IF clear (INITIAL_RFLAGS), running to completion FIFO.
    let user_rflags = if preemptible { INITIAL_RFLAGS | RFLAGS_IF } else { INITIAL_RFLAGS };
    // LINUXABI2: a `fork` child enters ring 3 with the parent's callee-saved registers and rax = 0 (the register file the SYSCALL stub pushed).
    #[cfg(feature = "linuxabi")]
    if let Some(regs) = crate::arch::linuxabi::take_fork_regs(unsafe { (*raw).user_cr3 }) {
        unsafe {
            core::arch::asm!(
                "swapgs",
                "push {ss}",
                "push {ursp}",
                "push {rflags}",
                "push {cs}",
                "push {entry}",
                "mov rbx, [rax]",
                "mov rbp, [rax+8]",
                "mov r12, [rax+16]",
                "mov r13, [rax+24]",
                "mov r14, [rax+32]",
                "mov r15, [rax+40]",
                "mov rdi, [rax+48]", // SELFBUILD2: rdi rsi rdx r10 r8 r9 — a Linux THREAD gets its creator's (glibc's clone3 keeps
                "mov rsi, [rax+56]", // the thread function in rdx and its argument in r8); a fork child's are zero, as before
                "mov rdx, [rax+64]",
                "mov r10, [rax+72]",
                "mov r8, [rax+80]",
                "mov r9, [rax+88]",
                "xor eax, eax",
                "xor ecx, ecx",
                "xor r11d, r11d",
                "iretq",
                ss = in(reg) crate::arch::gdt::USER_DATA_SEL as u64,
                ursp = in(reg) user_rsp,
                rflags = in(reg) INITIAL_RFLAGS | RFLAGS_IF,
                cs = in(reg) crate::arch::gdt::USER_CODE_SEL as u64,
                entry = in(reg) entry,
                in("rax") regs.as_ptr(),
                options(noreturn),
            );
        }
    }

    // FPU (B666): enter a UnaOS program AS IF CALLED — rsp = 8 (mod 16), what a SysV `extern "C"` entry
    // (`_start`, a SYS_THREAD_SPAWN worker) assumes. The loaders and SYS_THREAD_SPAWN hand a 16-aligned
    // top; hardware-float code spills with `movaps`, which would #GP one slot off. A Linux task keeps its
    // exact rsp (argc lives at [rsp]). See `fpu::entry_pad`.
    let user_rsp = user_rsp - fpu::entry_pad(unsafe { (*raw).name });
    // Drop to ring 3. `swapgs` parks this CPU's PerCpuData pointer in the GS shadow for the syscall
    // path; the `iretq` frame is [SS, RSP, RFLAGS, CS, RIP] (RIP pushed LAST so `iretq` pops it
    // first). Interrupts are masked HERE, so the swapgs/iretq window can't take an IRQ; a preemptible
    // task only becomes interruptible once `iretq` loads its IF=1 RFLAGS in ring 3.
    //
    // U2 Part-0b: FIRST-ENTRY GPR SCRUB — the x86 twin of the aarch64 M6d first-`eret` scrub (and of
    // the U1b SYSRET-return scrub, which only covers the return half). Before this, the trampoline's
    // live kernel values reached ring 3 in registers at first entry (the Task Box pointer `raw`, the
    // kernel-stack top, the entry VA, ...). Zero every GPR except `rsp` (which must keep pointing at
    // the iretq frame) AFTER the five frame words are pushed and BEFORE `iretq`, so the user program
    // starts from an all-zero register file. The user entry ABI takes no register arguments — the
    // U1a blob and the U2 loaded HELLO.BIN both load their own registers — so this leaks nothing the
    // program needs.
    //
    // WINX-7 — the ONE EXCEPTION, and it is a DELIBERATE ABI VALUE rather than kernel residue: `rdi`
    // carries this task's `arg`, so a `SYS_THREAD_SPAWN`ed ring-3 thread enters its `extern "C"` worker
    // entry with the SysV first argument already in place (the aarch64 twin puts the same word in x0;
    // see `spawn_user_thread`). It is bound as an explicit `in("rdi")` operand — NOT left to the
    // register allocator — precisely so the scrub below can drop its `xor edi, edi` without opening a
    // hole: every task that is not a thread carries `arg == 0`, so rdi is provably zero for the U1a /
    // U2 / U3 / `run` / `bg` paths and the scrub property is preserved bit for bit. The value is one
    // the CALLER of `SYS_THREAD_SPAWN` chose from inside its own address space, so it discloses
    // nothing the program did not already know.
    unsafe {
        core::arch::asm!(
            "swapgs",
            "push {ss}",
            "push {ursp}",
            "push {rflags}",
            "push {cs}",
            "push {entry}",
            // U2.5 Part 0-i: FIRST-ENTRY x87/MMX SCRUB — the x86 twin of the aarch64 M6f FP/SIMD
            // first-entry scrub. x87/MMX state is ring-3-reachable (CR0.EM/TS are 0 out of INIT
            // reset, and neither the AP trampoline nor UEFI sets them), yet nothing zeros it, so
            // firmware/kernel-era residue would reach ring 3 in the FP register file. `fninit`
            // empties only the x87 TAGS; the physical mantissa bits survive and an MMX move reads
            // them regardless of tag. So `fninit` first, then push eight 0.0's (fldz) — overwriting
            // all eight physical registers R0..R7 — then pop them all (fstp st(0)), which stores 0.0
            // and re-marks every register empty. Safe at CPL 0: the kernel target is `+soft-float`
            // with SIMD/MMX disabled, so no kernel value lives in the FP file. SSE stays fenced
            // separately by CR4.OSFXSR=0 (#UD in ring 3) — untouched here. These touch no GPR/rsp,
            // so their placement before the GPR scrub is immaterial to the frame.
            "fninit",
            "fldz", "fldz", "fldz", "fldz", "fldz", "fldz", "fldz", "fldz",
            "fstp st(0)", "fstp st(0)", "fstp st(0)", "fstp st(0)",
            "fstp st(0)", "fstp st(0)", "fstp st(0)", "fstp st(0)",
            // Scrub every GPR but rsp. The five inputs above are dead after their pushes, so zeroing
            // the registers that carried them is safe; iretq reads only the pushed frame.
            "xor eax, eax",
            "xor ebx, ebx",
            "xor ecx, ecx",
            "xor edx, edx",
            "xor esi, esi",
            // NO `xor edi, edi` — rdi is the thread-argument ABI register (see the note above). It is
            // an explicit `in("rdi")` operand and is 0 for every non-thread task.
            "xor ebp, ebp",
            "xor r8d, r8d",
            "xor r9d, r9d",
            "xor r10d, r10d",
            "xor r11d, r11d",
            "xor r12d, r12d",
            "xor r13d, r13d",
            "xor r14d, r14d",
            "xor r15d, r15d",
            "iretq",
            ss = in(reg) crate::arch::gdt::USER_DATA_SEL as u64,
            ursp = in(reg) user_rsp,
            rflags = in(reg) user_rflags, // reserved bit set; IF clear (cooperative) or set (preemptible)
            cs = in(reg) crate::arch::gdt::USER_CODE_SEL as u64,
            entry = in(reg) entry,
            in("rdi") thread_arg as u64, // WINX-7: SysV arg0 for a SYS_THREAD_SPAWNed worker; 0 otherwise
            options(noreturn),
        );
    }
}

/// Create a ready ring-3 (user-mode) task on `target_cpu`'s run queue (U1a): when dispatched it
/// drops to ring 3 at `user_entry` with rsp = `user_rsp` (both from `syscall::setup`) and calls
/// back into the kernel via `syscall`. MUST be spawned on a core that is RUNNING THE SCHEDULER LOOP
/// — `user_task_trampoline` reads `SCHED[cpu].current`, which is null on a core that never dispatches.
/// Since SCHED-X86 that includes core 0 (the BSP calls `run_bsp` at the GUI handoff), so the
/// constraint is "a dispatching core", not "an AP"; a core still parked in `wait_and_run` is still
/// illegal. One placement rule survives and is SHARPER than the old one: this entry point builds a
/// COOPERATIVE ring-3 task (`INITIAL_RFLAGS` has IF=0), and core 0 is the sole advancer of the global
/// ms-clock, so a cooperative user task on core 0 would freeze `arch::ms()` for its lifetime — never
/// place one there. `spawn_user_preemptible` (IF=1) has no such restriction.
/// Fire-and-forget: `sys_exit` marks it FINISHED and the scheduler reclaims it. Returns the task id.
pub fn spawn_user(name: &'static str, user_entry: u64, user_rsp: u64, target_cpu: usize) -> u64 {
    spawn_user_in_space(name, user_entry, user_rsp, target_cpu, 0)
}

/// U3: like `spawn_user`, but the task runs in a PRIVATE address space `user_cr3` (a per-process
/// PML4 physical base from `memory::alloc_user_space`). `user_task_trampoline` installs that CR3
/// before dropping to ring 3, and `exit` restores the kernel CR3 + frees the slot on teardown.
/// `user_cr3 == 0` is exactly `spawn_user` (the shared kernel window — U1a/U1b/U2).
pub fn spawn_user_in_space(
    name: &'static str,
    user_entry: u64,
    user_rsp: u64,
    target_cpu: usize,
    user_cr3: u64,
) -> u64 {
    // ZEOLITEHOG (SR10256): a private space is always preemptible (IF=1 in ring 3): masked was U1a's rule, kept by every later
    // caller, and one polling program then owned its CPU. Only the shared window (`user_cr3 == 0`, the U1 witness fixtures,
    // which share one stack and run one after another) is still cooperative.
    spawn_user_inner(name, user_entry, user_rsp, target_cpu, user_cr3, user_cr3 != 0, None, &|_| {})
}

/// U3.5: like `spawn_user_in_space`, but the task drops to ring 3 PREEMPTIBLE (RFLAGS.IF set, so the
/// timer can evict it) and carries a `KillSwitch` the watchdog uses to reap it — it never yields, so
/// the scheduler is the only thing that can stop it. The x86 twin of aarch64 M6e's I-unmasked
/// `spawn_user`. `user_cr3` must be a real private address space (a preemptible task can be preempted
/// mid-run, and the CR3 is re-installed at every dispatch — including its resume). Returns the id.
pub fn spawn_user_preemptible(
    name: &'static str,
    user_entry: u64,
    user_rsp: u64,
    target_cpu: usize,
    user_cr3: u64,
    kill: Arc<KillSwitch>,
) -> u64 {
    spawn_user_inner(name, user_entry, user_rsp, target_cpu, user_cr3, true, Some(kill), &|_| {})
}

/// PIPENAME: [`spawn_user_preemptible`], with `named` called with the task's id before the task is on a run queue: what the
/// program can ask about itself by its pid stands before it runs. `named` runs outside every scheduler lock.
pub fn spawn_user_preemptible_named(
    name: &'static str,
    user_entry: u64,
    user_rsp: u64,
    target_cpu: usize,
    user_cr3: u64,
    kill: Arc<KillSwitch>,
    named: &dyn Fn(u64),
) -> u64 {
    spawn_user_inner(name, user_entry, user_rsp, target_cpu, user_cr3, true, Some(kill), named)
}

/// Shared ring-3 spawn: build the user task (cooperative or `preemptible`, with an optional external
/// `kill` handshake), enqueue it on `target_cpu`, and poke that CPU. `spawn_user_in_space` passes `kill=None`, and
/// `preemptible` for a private space; `spawn_user` (the shared window) stays cooperative.
fn spawn_user_inner(
    name: &'static str,
    user_entry: u64,
    user_rsp: u64,
    target_cpu: usize,
    user_cr3: u64,
    preemptible: bool,
    kill: Option<Arc<KillSwitch>>,
    named: &dyn Fn(u64),
) -> u64 {
    // SMPBAL-X86: pin contract from the REQUESTED value; `!preemptible` here means a COOPERATIVE
    // ring-3 task, which `pick_cpu` must keep off core 0 (the global ms-clock) — and which
    // `steal_one` must likewise never move onto core 0 later.
    let steal_ok = target_cpu == CPU_AUTO;
    let target_cpu = pick_cpu(target_cpu, !preemptible, name);
    assert!(target_cpu < MAX_CPUS, "spawn_user: target_cpu out of range");
    // RENDSTACK: guard span below the usable stack, same shape as `spawn_inner`'s.
    let mut stack: Box<[u8]> = alloc::vec![0u8; USER_TASK_STACK_SIZE + STACK_GUARD].into_boxed_slice();
    paint_stack(&mut stack); super::stackguard::arm(stack.as_ptr() as u64, stack.len(), name); // SMALLFIX M6 (STACKGUARD): the guard page goes NOT-PRESENT after the paint. ⚠ SAME-LINE fold, line-neutral.
    let ctx_rsp = build_initial_frame(&mut stack[STACK_GUARD..], user_task_trampoline);
    let id = NEXT_TID.fetch_add(1, Ordering::Relaxed); crate::prof::note_user_task(id, name); named(id);
    let task = Box::new(Task {
        id,
        name,
        state: AtomicU8::new(STATE_READY),
        ctx_rsp,
        stack,
        entry: user_never, // never called — the trampoline iretq's to ring 3 instead
        arg: 0,
        cpu: target_cpu as u32,
        priority: PRIO_NORMAL,
        wait_ticks: 0,
        effective_level: 0, // re-based to `priority` by push() on enqueue (just below)
        done_sem: None,
        user_entry,
        user_rsp,
        user_cr3,
        preemptible,
        kill,
        steal_ok,
        migrations: 0,
        steal_esc: 0,
        migrate_ms: 0,
        hint_placed: false,
        fpu: fpu::FpuArea::INIT, // FPU (B666): a fresh task starts from the initial x87/SSE image
        #[cfg(feature = "rtpi")]
        held: [const { AtomicU64::new(0) }; PI_HELD_MAX],
    });
    // WEDGE-4 `<W1>`: the caller may have IF=1; the hold itself is masked (`rq_masked`, SR10310).
    #[cfg(feature = "wedge2")]
    let w4cpu = percpu::this_cpu().cpu_index as usize;
    #[cfg(feature = "wedge2")]
    wedge4::enter(w4cpu);
    rq_masked(target_cpu, |q| q.push(task));
    #[cfg(feature = "wedge2")]
    wedge4::leave(w4cpu);
    poke_for(target_cpu, PRIO_NORMAL);
    id
}

// ---------------------------------------------------------------------------------------------
// WINX-7: ring-3 THREADS — several ring-3 tasks sharing ONE address space.
//
// `spawn_user_in_space` / `spawn_user_preemptible` already put a ring-3 task in a private CR3, and
// U4x's dispatch-site install of CR3 + TSS.RSP0 + `syscall_kernel_rsp` already made a SECOND
// concurrent user task per core safe (each task's syscalls and faults land on its OWN kernel stack,
// never a sibling's). What was missing for threads is not scheduling at all — it is LIFETIME. Two
// things follow from several tasks sharing one `user_cr3`:
//
//   1. TEARDOWN MUST BE REFCOUNTED. The pre-WINX-7 `exit`/reap paths called
//      `memory::free_user_space_by_cr3` unconditionally, so the first thread to finish freed the
//      slot — retiring its siblings' compositor windows, wiping the shared handle row, and handing
//      the backing frames to the next `alloc_user_space` while live ring-3 code was still executing
//      out of them. `user_space_retain`/`user_space_release` below make the LAST holder the one that
//      frees, which is the same rule aarch64 gets from `boot::slot_thread_retain` +
//      `teardown_user_slot`'s per-thread refcount.
//   2. A THREAD MUST BE JOINABLE. `spawn_user_thread` gives the task a `done_sem` (the same
//      `Arc<Semaphore>` machinery `spawn_joinable` uses for kernel threads) and hands the caller a
//      `JoinHandle`; the completion is posted at `exit()`, which is the single terminus every task
//      reaches however it dies.
//
// Threads are spawned PREEMPTIBLE (RFLAGS.IF set in ring 3). That is not a convenience: a worker
// thread's whole job is to run concurrently with its parent, and a cooperative (IF-masked) ring-3
// task runs to completion FIFO — so a co-located cooperative worker would monopolise its core until
// it made a syscall, and a `user-vug` worker's inner rasterisation loop makes none. The U3.5
// preemptible path is exactly the primitive this needs and it is already proven on the wire
// (`:: U3.5: ring-3 preemption — IRQs-at-ring3=…, co-task ran, spinner resumed -> PASS ::`).
// ---------------------------------------------------------------------------------------------

/// WINX-7: per-slot EXTRA-HOLDER counts for the user address spaces. `USER_SPACE_REFS[s]` is the
/// number of live tasks in slot `s` BEYOND the first — i.e. the number of `SYS_THREAD_SPAWN`ed ring-3
/// threads that have not yet retired. A single-task process keeps this at 0, so its first (and only)
/// `user_space_release` frees the slot and every pre-WINX-7 path behaves byte-identically.
///
/// Relaxed-free accounting is deliberately NOT used: `retain` and `release` can run on different
/// cores (a parent spawning on core A while a worker exits on core B), and the decision the counter
/// drives is "may I free this address space?", so both sides are `AcqRel`.
static USER_SPACE_REFS: crate::procslot::SlotVec<AtomicU32> =
    crate::procslot::SlotVec::new(|| AtomicU32::new(0), AtomicU32::new(0)); // WINDOWCAP3 (B399): per-slot, heap-grown

/// TEARDOWN-1: per-slot ADDRESS-SPACE DOOM — "every ring-3 task under this slot is owed its death".
///
/// WHY A KILL MUST BE ADDRESS-SPACE SCOPED, not task scoped. `SYS_THREAD_SPAWN` gives a ring-3 program
/// several tasks under one slot, and only the LAST of them to leave releases the address space (see
/// `USER_SPACE_REFS`). A `KillSwitch` names ONE task — the leader `run`/`bg` spawned — so killing it
/// reaped the leader and left its workers running: the refcount never reached zero, so
/// `free_user_space_by_cr3` never ran, so the slot's compositor windows were never retired. That is
/// exactly what the WINX-8 teardown leg read as `cleared=false` — a killed vug whose window stayed on the
/// panel, owned by a process the operator had been told was dead, with the slot unrecyclable and the
/// workers burning their cores against a parent that no longer exists.
///
/// A worker thread carries no `KillSwitch` of its own (nothing hands one out per thread, and sharing the
/// leader's Arc would let the first thread out publish `reaped` for the whole process). So the scope lives
/// here instead, in the one place that is genuinely shared: the slot. `reap_killed` arms it as the last
/// act of retiring a task that owned an address space, and every sibling then matches the same armed
/// predicate at its own next kill boundary.
///
/// QUIESCENCE IS PRESERVED, NOT WEAKENED. Nothing is reclaimed here. Each sibling still retires through
/// `reap_killed` and decrements `USER_SPACE_REFS` itself; only when that reaches zero does the slot free.
/// This makes that edge REACHABLE — it does not move it earlier.
static SLOT_DOOMED: crate::procslot::SlotVec<AtomicBool> =
    crate::procslot::SlotVec::new(|| AtomicBool::new(false), AtomicBool::new(false)); // WINDOWCAP3 (B399): per-slot, heap-grown

/// TEARDOWN-1: arm the address-space doom for the slot rooted at `cr3`. Idempotent; a `cr3` that is not a
/// live slot root is ignored (there is no address space to scope to). Disarmed on the slot's real free
/// edge in [`user_space_release`].
fn doom_address_space(cr3: u64) {
    if let Some(s) = cr3_slot(cr3) {
        SLOT_DOOMED[s].store(true, Ordering::Release);
    }
}

/// TEARDOWN-1: is the address space rooted at `cr3` doomed?
fn cr3_doomed(cr3: u64) -> bool {
    cr3 != 0 && cr3_slot(cr3).is_some_and(|s| SLOT_DOOMED[s].load(Ordering::Acquire))
}

/// TEARDOWN-1: THE kill predicate — is this task owed its death? Either its own `KillSwitch` is armed
/// (the leader a requester named) or its address space is doomed (a sibling thread of that leader).
/// Every kill boundary and every eviction sweep tests exactly this, so the two scopes can never drift.
fn task_kill_armed(task: &Task) -> bool {
    task.kill.as_ref().is_some_and(|k| k.is_requested()) || cr3_doomed(task.user_cr3)
}

/// WINX-7: the slot index whose page-table root is `cr3`, or `None` for the shared kernel window.
/// The `memory::current_slot` shape, but keyed off a STORED cr3 rather than the live one — a task's
/// `user_cr3` field is the authority on which address space it belongs to, and at reap time the live
/// CR3 has already been restored to the kernel's.
fn cr3_slot(cr3: u64) -> Option<usize> {
    (0..crate::arch::memory::user_slots()).find(|&s| crate::arch::memory::slot_known(s) && crate::arch::memory::slot_cr3(s) == cr3)
}

/// WINX-7: claim one extra hold on the address space `cr3` — called by the syscall layer BEFORE it
/// spawns a thread into that space, so the slot cannot be torn down in the window between the
/// decision to spawn and the new task's first dispatch. Idempotent-free and unbounded in principle;
/// bounded in practice by the syscall layer's fixed thread table.
pub fn user_space_retain(cr3: u64) {
    if let Some(s) = cr3_slot(cr3) {
        USER_SPACE_REFS[s].fetch_add(1, Ordering::AcqRel);
    }
}

/// WINX-7: drop one hold on the address space `cr3`, freeing it only when the LAST holder leaves.
/// The caller MUST already have restored the kernel CR3 (that `mov cr3` full-flush is what retires
/// this slot's user TLB entries) — the same precondition `free_user_space_by_cr3` has always had.
///
/// The count is decremented with a saturating CAS loop rather than `fetch_sub`, so a stray extra
/// release (a path that retained nothing) cannot wrap the counter to `u32::MAX` and make the slot
/// immortal — the fail-closed direction here is "free it", not "leak it forever".
fn user_space_release(cr3: u64, id: u64) { // APPFAULT (B700): `id` = the releasing task, named on the `[task] terminate` line
    let Some(s) = cr3_slot(cr3) else {
        // Not one of ours (a CR3 that is not a live slot root — nothing to free, nothing to count).
        return;
    };
    let mut cur = USER_SPACE_REFS[s].load(Ordering::Acquire);
    loop {
        if cur == 0 {
            // TEARDOWN-1: the slot is going away, so DISARM its doom before the root can be recycled.
            // Cleared here — on the real 1->0 free edge, under the same "last holder" test that frees —
            // because that is the only moment at which no task can still be looking for it. Leaving it
            // set would hand the doom to the NEXT tenant of this slot, which would kill a brand-new
            // program at its first syscall.
            SLOT_DOOMED[s].store(false, Ordering::Release);
            // Last holder: free the slot for real. `free_user_space_by_cr3` retires the slot's
            // compositor windows, drops its FB leaves, clears its handle/file rows and releases the
            // used-flag — the clear-before-release discipline it already documents.
            term_release_edge(s, cr3, id); // APPFAULT (B700): the free (`free_user_space_by_cr3`) inside the ONE edge that reads the windows/frames first and prints `[task] terminate`
            return;
        }
        match USER_SPACE_REFS[s].compare_exchange_weak(
            cur,
            cur - 1,
            Ordering::AcqRel,
            Ordering::Acquire,
        ) {
            Ok(_) => return, // a sibling is still live — the slot stays
            Err(observed) => cur = observed,
        }
    }
}

/// WINX-7: create a ring-3 THREAD inside the EXISTING address space `user_cr3` — a second (third, …)
/// task under the same page-table root as its parent, so a memory word is coherent across them and a
/// futex on that word is a real cross-thread wait/wake.
///
/// `user_entry` and `user_rsp` are VAs the CALLER carved out of its OWN window; the syscall layer
/// validates them against that window before we are called (this function performs no validation and
/// must not be reached from anywhere else). `arg` is delivered in `rdi` — SysV arg0 — by
/// `user_task_trampoline`, so a worker written as `extern "C" fn(usize)` receives it directly.
///
/// The returned `JoinHandle` is the caller's ONLY way to wait for this thread; the completion permit
/// is posted at the thread's `exit()` (whatever ends it). The caller MUST have called
/// `user_space_retain(user_cr3)` first — the retain has to precede the enqueue, because a preemptible
/// task can be dispatched on another core the instant it is pushed.
pub fn spawn_user_thread(
    name: &'static str,
    user_entry: u64,
    user_rsp: u64,
    arg: usize,
    target_cpu: usize,
    user_cr3: u64,
) -> JoinHandle {
    // SMPBAL-X86: a thread is spawned PREEMPTIBLE, so the core-0 exclusion does not apply.
    //
    // VUGSPREAD — this used to read `let steal_ok = target_cpu == CPU_AUTO;`, and the note beside it
    // observed, without alarm, that `sys_thread_spawn` always names a core so `steal_ok` is always
    // false. That was the defect, stated in the code and not recognised as one.
    //
    // Read the pin contract for what it says: a caller that NAMED a core gets that core forever. It
    // exists so that render, input, usb-pump and the fixtures — kernel spawn sites that name a core
    // because the core is part of their correctness — are never migrated. A `SYS_THREAD_SPAWN` core
    // is not that. Ring 3 passes `place` ∈ {0 = my core, 1 = a sibling}, which is a HINT about
    // locality expressed in the only vocabulary the syscall has; the kernel then resolves it to an
    // index. Marking the result a PIN promoted a user-space hint into a kernel guarantee, and the
    // consequence was measured on Boot AS: a vug is a parent plus two workers, `place=0` puts one
    // worker on the parent's own core BY REQUEST, and nothing in the system could ever undo it — two
    // ring-3 threads time-sharing one core at 19 fps while c3 and c4 sat at 0 %, for ten minutes.
    //
    // So a ring-3 thread is steal-eligible, full stop. Its placement is still honoured — it starts
    // exactly where `sys_thread_spawn` asked — and an idle core may correct it later, which is the
    // arch's whole stated model ("placement is a one-shot hint and `try_steal` is the correction").
    // Nothing about the migration is new or unproven here: a thread is preemptible, `steal_one`
    // already excludes the one class that must not move (a cooperative ring-3 task onto core 0, and
    // a thread is not cooperative), and the TLB obligation is discharged by `AS_GEN` exactly as it is
    // for the `bg-user` PROCESS this thread shares an address space with — a process that has been
    // steal-eligible since SMPBAL-X86 landed. Making the parent movable and its threads immovable was
    // never a considered position.
    //
    // REVIEW F2 — THE ARGUMENT ABOVE IS SCOPED TO THIS FUNCTION'S ONE CALLER, and that scope is now
    // asserted rather than assumed. Everything that makes the release safe is a property of a
    // `SYS_THREAD_SPAWN` thread: it is preemptible (so it is not `steal_one`'s excluded class), it
    // has a private address space whose TLB obligation `AS_GEN` discharges, and its core is a ring-3
    // HINT rather than a correctness requirement. A future KERNEL caller reaching this function with
    // a core that is part of its correctness would be handed `steal_ok = true` and silently migrated
    // — the exact failure the pin contract exists to prevent, arriving from the other direction.
    //
    // **STOP if you are about to add a second caller.** The unconditional `steal_ok` is not a
    // property of this function; it is a property of ring-3 threads. A caller that needs a real pin
    // needs a parameter here, not a comment.
    debug_assert!(
        user_cr3 != 0 && user_entry != 0,
        "spawn_user_thread: steal_ok is unconditional here on the strength of this being a ring-3 \
         thread — a kernel caller must not reach it"
    );
    let steal_ok = true;
    let target_cpu = pick_cpu(target_cpu, false, name);
    assert!(target_cpu < MAX_CPUS, "spawn_user_thread: target_cpu out of range");
    assert!(user_cr3 != 0, "spawn_user_thread: a thread needs a real private address space");
    let done = Arc::new(Semaphore::new(0));
    done.init(); // reserve the waiter list BEFORE the thread can run + post (alloc-free park)

    // RENDSTACK: guard span below the usable stack, same shape as `spawn_inner`'s.
    let mut stack: Box<[u8]> = alloc::vec![0u8; USER_TASK_STACK_SIZE + STACK_GUARD].into_boxed_slice();
    paint_stack(&mut stack); super::stackguard::arm(stack.as_ptr() as u64, stack.len(), name); // SMALLFIX M6 (STACKGUARD): the guard page goes NOT-PRESENT after the paint. ⚠ SAME-LINE fold, line-neutral.
    let ctx_rsp = build_initial_frame(&mut stack[STACK_GUARD..], user_task_trampoline);
    let id = NEXT_TID.fetch_add(1, Ordering::Relaxed); crate::prof::note_thread(id, name);
    let task = Box::new(Task {
        id,
        name,
        state: AtomicU8::new(STATE_READY),
        ctx_rsp,
        stack,
        entry: user_never, // never called — the trampoline iretq's to ring 3 instead
        arg,               // -> rdi at first entry (the thread ABI; see `user_task_trampoline`)
        cpu: target_cpu as u32,
        priority: PRIO_NORMAL,
        wait_ticks: 0,
        effective_level: 0, // re-based to `priority` by push() on enqueue (just below)
        done_sem: Some(done.clone()),
        user_entry,
        user_rsp,
        user_cr3,
        preemptible: true, // see the section header: a worker must share its core, not own it
        kill: None,
        steal_ok,
        migrations: 0,
        steal_esc: 0,
        migrate_ms: 0,
        // VUGSPREAD (review F16): this core came from ring 3's `place` argument. Attribution only.
        hint_placed: true,
        fpu: fpu::FpuArea::INIT, // FPU (B666): a thread starts from the initial x87/SSE image, never its creator's
        #[cfg(feature = "rtpi")]
        held: [const { AtomicU64::new(0) }; PI_HELD_MAX],
    });
    // WEDGE-4 `<W1>`: the caller may have IF=1; the hold itself is masked (`rq_masked`, SR10310). Same idiom as every
    // other enqueue site (`spawn_inner` / `spawn_user_inner` / `make_ready`) — no new lock ORDER is
    // introduced here, only one more instance of the existing one.
    #[cfg(feature = "wedge2")]
    let w4cpu = percpu::this_cpu().cpu_index as usize;
    #[cfg(feature = "wedge2")]
    wedge4::enter(w4cpu);
    rq_masked(target_cpu, |q| q.push(task));
    #[cfg(feature = "wedge2")]
    wedge4::leave(w4cpu);
    poke_for(target_cpu, PRIO_NORMAL);
    JoinHandle { done, id }
}

/// WINX-7: pick a core for a thread whose caller asked for a SIBLING (`place == 1`) — an online core
/// that is not `caller`, or `caller` itself when this machine is scheduling only one core. The
/// aarch64 twin is `sched::other_online_cpu`.
///
/// "Online" here means DISPATCHING, and that distinction is the WINX-2 `bg_place_cpu` lesson written
/// down: `meter_cpu_count()` reports how many cores the meter knows about, which is not the same as
/// how many were released into `run()`. A thread placed on a core that never dispatches is spawned,
/// never run, and never joined — a silent hang at the parent's frame barrier. So the probe is a core
/// that has actually PUBLISHED a scheduler context (`scheduler_rsp != 0`, written by the first
/// `switch_context` that core's `run()` performed); a core still sitting in `wait_and_run` has not.
/// VUGSPREAD — IT WAS "A SIBLING", AND IT MEANT "THE SAME SIBLING, EVERY TIME".
///
/// The scan above returned the FIRST core matching the probe, in index order, with no reference to
/// what that core was already doing. On an eight-core machine every `place=1` thread in the system
/// therefore landed on the same low-numbered core, and a second vug's worker joined the first vug's
/// worker there while the high-numbered cores stayed empty. Boot AS shows the shape from the other
/// end: the CPU-pulse census reads c0 and c5 pegged, c3 and c4 at exactly `busy/idle=0/250`.
///
/// "A sibling" was always a policy, not a constraint — the caller asked for "not my core", nothing
/// more — so the choice among the eligible cores is free, and it uses the SAME key chain
/// [`pick_cpu`] uses: lowest `max(ready-queue depth, in-flight placement credit)` first, lowest
/// rolling busy percent as the tie-break (a ~250 ms lagging window), then the rotating cursor —
/// taken modulo the ELIGIBLE set since SPREADSETTLE — so full ties fill round-robin rather than
/// collapsing onto whichever core follows an excluded one. Sharing the cursor AND the credit with
/// `pick_cpu` is deliberate: a process and the threads it spawns are placed against one rotation and
/// one accounting, not two that can synchronise or each believe the other's core is free.
///
/// The ELIGIBILITY probe is unchanged on purpose — still `scheduler_rsp != 0`, still the WINX-2
/// `bg_place_cpu` lesson (a thread placed on a core that never dispatches is spawned, never run, and
/// never joined: a silent hang at the parent's frame barrier). This arc changes WHICH eligible core
/// is chosen, and nothing about which cores are eligible.
///
/// The SERVICE core is DEPRIORITISED, not excluded — preferred away from first, accepted if it is
/// all that is dispatching. Excluding it outright would reintroduce the hang this function's probe
/// exists to prevent, on a machine small enough that it is the only sibling.
///
/// NO-RESERVATION (Peter, 2026-08-19: "THERE IS NO RESERVING CORES"). The RENDER core used to share
/// that first-rung skip. It does not any more: it is scored on the same key chain as every other
/// dispatching sibling and taken when it wins. The bench reading that ended the carve-out is in
/// [`try_steal`]'s note — c1 at 0–5 % across a six-vug sitting while the rest of the machine ran
/// 64–82 %. Review F21's "the two ladders differ" observation is therefore moot in the direction it
/// pointed: both ladders are now TWO tiers, `{service}` then nothing, and they agree by construction.
///
/// LOCKING: `run_queue_len`'s WEDGE-4 `<W1>` shape. The caller is `sys_thread_spawn`, i.e. syscall
/// context at IF possibly 1, so the whole scan is taken inside `without_interrupts` for the identical
/// reason `pick_cpu` and `emit_load_witness` do — at most `MAX_CPUS` iterations, one run-queue lock
/// at a time, never nested, no allocation and no UART inside.
pub fn sibling_online_cpu(caller: usize) -> usize { sibling_online_cpu_skip(caller, usize::MAX, usize::MAX) } pub fn sibling_online_cpu_skip(caller: usize, skip: usize, skip_b: usize) -> usize { // F39HIDPLACESVC (B1109) HID-PLACE-SVC: the ladder above with one more core to skip (`usize::MAX` = none: every old caller); `sessionwedge::pick_live_skip` passes the hid pump's core. F39HIDPLACERENDER (B1118) HID-PLACE-RENDER: and a second, `skip_b` (`pick_live_skip` passes the render core). LINE-NEUTRAL, in place
    let service = crate::arch::smp::service_cpu();
    let rot = AUTO_ROTATE.fetch_add(1, Ordering::Relaxed);
    // SPREADSETTLE: the same two repairs `pick_cpu` takes, and they belong here for a stronger
    // reason than symmetry — this is the function a MULTI-THREADED vug spawns through, so it is the
    // one that sees bursts by construction. The key chain is now
    // `max(queue depth, in-flight credit)`, then the lagging percent, then a cursor rotated over the
    // ELIGIBLE set rather than over `MAX_CPUS`. See [`PLACE_BURST`] and [`AUTO_ROTATE`] for the
    // boot-4 reading behind each: during a 47 ms six-spawn burst the depth reads 0 on every core
    // (the placed task is already running) and the ~250 ms percent has not moved, so both measured
    // keys tie and the tie-break decided all six placements by itself.
    let now_ms = crate::arch::ms();
    let mut best: Option<(usize, usize, u32)> = None; // (cpu, load, pct)
    x86_64::instructions::interrupts::without_interrupts(|| {
        for tier in 0..2u8 {
            let mut elig = [(0usize, 0usize, 0u32); MAX_CPUS]; // (cpu, load, pct)
            let mut n = 0usize;
            for c in 0..MAX_CPUS {
                if c == caller || c == skip || c == skip_b || is_dead_core(c) || SCHED[c].scheduler_rsp.load(Ordering::Acquire) == 0 { // GATESTEAL (B657): a core the steal declared dead is no sibling (same-line fold); F39HIDPLACESVC (B1109): nor the caller's `skip`; F39HIDPLACERENDER (B1118): nor its `skip_b`
                    continue;
                }
                if tier < 1 && service == Some(c) {
                    continue;
                }
                let depth = RUN_QUEUES[c].lock().len();
                // Cross-core read: `busy_pct`'s own contract says pass 0 for `live` here, because
                // `live_span_cyc` would subtract another core's `rdtsc` anchor from ours.
                let pct = ACCT[c].busy_pct(0);
                elig[n] = (c, depth.max(place_credit(c, now_ms) as usize), pct);
                n += 1;
            }
            if n == 0 {
                continue;
            }
            for j in 0..n {
                let (c, load, pct) = elig[(rot + j) % n];
                let better = match best {
                    None => true,
                    Some((_, bl, bp)) => load < bl || (load == bl && pct < bp),
                };
                if better {
                    best = Some((c, load, pct));
                }
            }
            return;
        }
    });
    // The ELIGIBILITY probe is unchanged, and so is the fallback: with nothing eligible at either
    // tier the caller's own core is returned, which is definitionally dispatching. Charge the credit
    // only when a real sibling was chosen — charging the fallback would penalise a core for a
    // placement that was never a placement decision.
    match best {
        Some((c, _, _)) => {
            place_charge(c, now_ms);
            c
        }
        None => caller,
    }
}

/// Turn scheduling on (idempotent): release the APs from their post-online wait loop into `run()`
/// and enable timer preemption. `start_demo` does the same, but only under the `sched_demo`
/// feature; the default build's U1a ring-3 demo needs scheduling live too, so it calls this. Safe
/// to call in addition to `start_demo` — both merely set these two release flags.
pub fn enable() {
    SCHED_ACTIVE.store(true, Ordering::Release);
    SCHED_GO.store(true, Ordering::Release);
}

/// Like `spawn`, but returns a `JoinHandle` a scheduled task can `join()` to block until this task
/// finishes. Allocates an `Arc<Semaphore>` (0 permits) shared between the new task and the handle;
/// the task's trampoline posts it on completion. Costs one heap alloc + a reserved waiter list, so
/// only pay it when you actually need to join.
pub fn spawn_joinable(
    name: &'static str,
    entry: fn(usize),
    arg: usize,
    target_cpu: usize,
    priority: u8,
) -> JoinHandle {
    let done = Arc::new(Semaphore::new(0));
    done.init(); // reserve the waiter list BEFORE the task can run + post (alloc-free park)
    let id = spawn_inner(name, entry, arg, target_cpu, priority, TASK_STACK_SIZE, Some(done.clone()), None);
    JoinHandle { done, id }
}

/// Outcome of `JoinHandle::join_timeout`: the joined task finished within the deadline, or the
/// deadline elapsed first (the joiner gave up; the task may still be running).
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
#[must_use]
pub enum JoinResult {
    /// The joined task's trampoline posted its completion permit before the deadline.
    Completed,
    /// The deadline elapsed with the task still unfinished. The handle is consumed either way, but
    /// the joined task keeps running (and will free normally when it eventually returns).
    TimedOut,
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

    /// Block the current task until the joined task finishes. MUST be called from a scheduled task
    /// (it blocks); the `assert` rejects a call off the scheduler — e.g. a boot-path caller that is
    /// not itself a task, or a core still parked in `wait_and_run` — loudly rather than silently
    /// returning as if the task had finished.
    ///
    /// No timeout: a joined task that PANICS or never returns leaves the joiner blocked forever (the
    /// completion permit is posted only on a normal `entry` return; this no-`std` kernel has no
    /// unwinding and no backstop). This matches the kernel's panic-halts policy.
    ///
    /// `self` (the Arc clone) deliberately stays bound for the whole body: it is the refcount anchor
    /// that keeps the completion semaphore alive while this task is parked in its waiter list. Do not
    /// destructure or move the Arc out before `wait()` returns.
    #[track_caller] pub fn join(self) {
        assert!(
            self.done.wait(),
            "JoinHandle::join() must be called from a scheduled task"
        );
    }

    /// Bounded join: block the current task until the joined task finishes OR `timeout_ticks` of this
    /// CPU's local-APIC timer elapse, whichever comes first. Unlike `join`, a hung or never-returning
    /// task can NOT trap the joiner forever — the deadline always releases it (`TimedOut`).
    ///
    /// Implementation: poll the completion `Semaphore` with `try_wait` between short `sleep_ticks`
    /// naps, rather than parking on the semaphore's waiter list. This is what lets it be time-bounded
    /// at all — a `wait()`-parked joiner has no deadline — and it deliberately reuses ONLY the
    /// existing, invariant-preserving sleeper machinery (each nap is an ordinary `sleep_ticks`), so
    /// it introduces no new park kind, no dual-deadline, and no lock-handoff. The trade is a wake
    /// every `JOIN_POLL_TICKS` ticks while waiting; joins are rare and the timeout paths short, so the
    /// cost is negligible. Poll granularity (and thus worst-case overshoot past a just-missed
    /// completion) is one `JOIN_POLL_TICKS` window.
    ///
    /// MUST be called from a scheduled task, like `join`: it relies on `sleep_ticks` actually
    /// blocking to advance the deadline. The assert rejects a call off the scheduler (a boot-path
    /// caller that is not a task) loudly — there `sleep_ticks` is a no-op, which would busy-spin the
    /// poll.
    ///
    /// `self` stays bound for the whole body: its `Arc` clone is what keeps the completion semaphore
    /// alive while we poll it, exactly as `join` keeps it alive across the park. On `TimedOut` the
    /// handle is dropped while the task may still hold its own `done_sem` clone — the semaphore stays
    /// live until the task finishes and drops it, so a later `post()` into an empty waiter list is
    /// sound (it just bumps the count on a soon-to-be-freed semaphore); no dangle, no leak.
    #[must_use]
    #[track_caller] pub fn join_timeout(self, timeout_ticks: u64) -> JoinResult {
        /// Poll cadence: how many ticks the joiner sleeps between completion checks.
        const JOIN_POLL_TICKS: u64 = 2;

        let cpu = percpu::this_cpu().cpu_index as usize;
        assert!(
            SCHED[cpu].current.load(Ordering::Acquire) != 0,
            "JoinHandle::join_timeout() must be called from a scheduled task"
        );

        let mut remaining = timeout_ticks;
        loop {
            if self.done.try_wait() {
                return JoinResult::Completed;
            }
            if remaining == 0 {
                return JoinResult::TimedOut; // final check above already ran, so this is authoritative
            }
            let nap = JOIN_POLL_TICKS.min(remaining);
            sleep_ticks(nap);
            remaining -= nap;
        }
    }
}

// Compile-time guard for the `Task` <-> `Arc<Semaphore>` Send cycle introduced by `done_sem`. We do
// NOT add an `unsafe impl Send for Semaphore` (that would be a second unsafe to audit, and could
// mask a future `!Send` field): `Semaphore`'s Send auto-derives so long as every field is `Send`,
// and the cycle resolves co-inductively to Send while no leaf is `!Send`. This probe locks that in —
// if a future field breaks it, fix that field rather than papering over it with `unsafe impl`.
const _: () = {
    const fn assert_send<T: Send>() {}
    assert_send::<Task>();
    assert_send::<Arc<Semaphore>>();
    assert_send::<JoinHandle>();
    // Smoke-test that `RwLock<T>: Sync` holds for a `Send + Sync` T (i.e. the unsafe impl exists and
    // compiles with the intended bound). The correctness of REQUIRING `T: Sync` — not Mutex's weaker
    // `T: Send` — is upheld by the explicit `where T: Send + Sync` on the impl + its SAFETY comment;
    // stable Rust can't mechanically negative-assert that `RwLock<NotSync>` is `!Sync`.
    const fn assert_sync<T: Sync>() {}
    assert_sync::<RwLock<u64>>();
};

/// Send the wake-only reschedule IPI (vector `IPI_VECTOR`) to `target` so an idle CPU breaks its
/// `hlt` and re-checks its run queue. Skips a self-poke (no point interrupting ourselves). The IPI
/// never context-switches; the target's scheduler loop picks the work up.
fn poke_cpu(target: usize) {
    let this = percpu::this_cpu().cpu_index as usize;
    if target != this {
        if let Some(c) = percpu::cpu(target) {
            let icr_low = 0x0000_4000 | crate::arch::interrupts::IPI_VECTOR as u32; // fixed, assert
            apic::send_ipi(c.apic_id, icr_low);
        }
    }
}

/// After enqueuing a newly-ready task of `prio` on `target`, decide whether to disturb that CPU:
/// wake it if idle, or ask it to reschedule (so it preempts a strictly-lower-priority running task
/// at its next tick). If the new task ranks at or below what's running, it simply waits its turn.
/// Best-effort: the read of `current_prio` may be momentarily stale, but the free-running periodic
/// timer always re-evaluates the run queue, so no work is lost — only the preemption latency varies.
fn poke_for(target: usize, prio: u8) {
    let running = SCHED[target].current_prio.load(Ordering::Acquire);
    if running == PRIO_IDLE {
        poke_cpu(target); // idle core: wake it to pick up the task (self-poke is a no-op)
    } else if prio > running {
        SCHED[target].need_resched.store(true, Ordering::Release);
        poke_cpu(target); // running a lower-priority task: preempt it at the next tick
    }
}

// ── SMPBAL-X86: PLACEMENT (`CPU_AUTO`) ──────────────────────────────────────────────────────────
//
// Until this arc every x86 spawn site named a core and that decision was final: `make_ready`
// enqueued on `task.cpu` unconditionally, nothing re-placed at wake, and `run()`'s empty-queue arm
// went straight to `enable_and_hlt`. The measured consequence on the bench rMBP was six ring-3 vugs
// on ONE core with five cores at 0 %, because every `bg`/`run` launch inherits the shell's core and
// the shell is the render task.
//
// `CPU_AUTO` is the opt-in half of the fix (the corrective half is `try_steal`). A caller that names
// a core still gets exactly that core — the PIN CONTRACT, checked first in `pick_cpu` — so every
// pre-existing spawn site is unchanged. A caller that passes `CPU_AUTO` is placed on the least-loaded
// DISPATCHING core and is marked `steal_ok`, which is what makes it correctable later.
//
// x86 deliberately does NOT get the aarch64 SPREAD-4…15 apparatus: no re-place at wake, no margin,
// no freshness gate, no co-placement or recruit lanes. That layer exists on aarch64 solely because
// EL0 tasks there cannot be stolen, and its own file records that three successive arcs of it were
// "correct on a saturated board and wrong on an idle one". Here, placement is a one-shot hint and
// `try_steal` is the correction; if placement guesses wrong an idle core fixes it within one idle
// pass, which is a far shorter feedback loop than any tuning constant.

/// SMPBAL-X86: sentinel `target_cpu` meaning "don't pin me — place me on the least-loaded dispatching
/// core, and let an idle core steal me later". The aarch64 twin is `aarch64::sched::CPU_AUTO`.
pub const CPU_AUTO: usize = usize::MAX;

/// SMPBAL-X86: cores that have entered `run()` and are therefore actually DISPATCHING — the candidate
/// set for `CPU_AUTO` placement and the victim/thief set for stealing.
///
/// "Online" must mean dispatching, not merely brought up. That is the WINX-2 `bg_place_cpu` lesson
/// written into a data structure: `meter_cpu_count()` reports how many cores the METER knows about,
/// and a task placed on a core that is online but still sitting in `wait_and_run` is spawned, never
/// dispatched, never joined — a silent hang with no witness. `sibling_online_cpu` probes
/// `scheduler_rsp != 0` for the same reason; this flag is the explicit version, set at the top of
/// `run()` (which is the one function every core — APs via `wait_and_run`, the BSP via `run_bsp` —
/// must pass through), so it is true strictly before that core can pop its first task.
static ONLINE_MASK: [AtomicBool; MAX_CPUS] = [const { AtomicBool::new(false) }; MAX_CPUS];

/// SMPBAL-X86: rotating cursor for `pick_cpu`'s and `sibling_online_cpu`'s tie-break, so fully-tied
/// cores fill round-robin instead of every tie landing on the lowest index. Introspection-grade
/// ordering (`Relaxed`) — a racing read at worst re-uses a position, which costs nothing but a tie
/// broken the same way twice.
///
/// SPREADSETTLE: it is now applied MODULO THE ELIGIBLE SET, not modulo `MAX_CPUS`. It used to pick
/// the scan's start index and let the first eligible core encountered win, which quietly collapsed
/// the rotation onto whichever core followed an ineligible one: with the service core excluded on
/// tier 0, two of eight cursor values land on the same winner, and with a cooperative-ring-3 spawn
/// excluding core 0 as well, three of eight do. The cursor promised round-robin and delivered a
/// weighted draw. Rotating over the eligible set restores what the name says.
static AUTO_ROTATE: AtomicUsize = AtomicUsize::new(0);

/// SPREADSETTLE: window over which a placement still counts toward [`place_credit`]. Pinned to
/// [`LOAD_WINDOW_MS`] on purpose, and that identity is the whole argument: the credit exists to
/// cover exactly the interval in which `busy_pct` is structurally blind to a task it just handed a
/// core, so the two must be the same number and must move together if either is ever re-tuned.
///
/// TUNING NOTE (trunk sync): bench-priced against the 8-core rMBP; to be re-priced against the pi
/// track's spreadtune baseline at the next merge to `main`.
const PLACE_BURST_MS: u64 = LOAD_WINDOW_MS;

/// SPREADSETTLE: how many `CPU_AUTO` placements each core has been handed inside the current burst,
/// and when its last one landed. Together they are the term that makes a spawn BURST self-aware.
///
/// The boot-4 defect this repairs: `pick_cpu`'s key chain is (queue depth, rolling busy percent),
/// and during a six-vug launch spanning 47 ms BOTH terms are blind. Depth is blind because a placed
/// task is popped and running before the next spawn reads the queue, so the core reads 0 again; the
/// percent is blind because it is a ~250 ms lagging window and 47 ms of new work barely moves it.
/// With both keys reading the same on every core, one core won all six draws and four vugs landed on
/// it (the `SCHEDPLACE-X86` lines in that capture, every one printing `load=0%`).
///
/// The credit is the one number that is neither instantaneous nor lagging: it is what THIS FUNCTION
/// has already decided, which no measurement of the machine can report yet. It is combined as
/// `depth.max(credit)` rather than `depth + credit` so a task that IS still queued is never counted
/// twice — the core's load is at least what it holds and at least what it has been handed, and those
/// are the same task when both are true.
///
/// Relaxed throughout, and deliberately not made atomic as a pair: two spawns racing at the exact
/// same instant can both read the pre-increment credit and both place on the same core, which is a
/// tie broken twice — the pre-existing worst case of the cursor, not a new failure. The burst
/// self-clears (a placement more than `PLACE_BURST_MS` after the last one restarts the count at 1),
/// so no state survives a launch and nothing needs to be reset at teardown.
static PLACE_BURST: [AtomicU32; MAX_CPUS] = [const { AtomicU32::new(0) }; MAX_CPUS];
static PLACE_LAST_MS: [AtomicU64; MAX_CPUS] = [const { AtomicU64::new(0) }; MAX_CPUS];

/// SPREADSETTLE: in-flight placement credit for `cpu` — placements it has been handed within
/// [`PLACE_BURST_MS`], or 0 once the burst has aged out. See [`PLACE_BURST`].
#[inline]
fn place_credit(cpu: usize, now_ms: u64) -> u32 {
    let last = PLACE_LAST_MS[cpu].load(Ordering::Relaxed);
    if last != 0 && now_ms.saturating_sub(last) < PLACE_BURST_MS {
        PLACE_BURST[cpu].load(Ordering::Relaxed)
    } else {
        0
    }
}

/// SPREADSETTLE: record that a `CPU_AUTO` placement chose `cpu`, extending its burst or starting a
/// new one. Called from `pick_cpu` and `sibling_online_cpu` AFTER the winner is known — both share
/// the same credit, for the same reason they share the cursor: a process and the threads it spawns
/// must be placed against one accounting, not two that can each think the other's core is free.
#[inline]
fn place_charge(cpu: usize, now_ms: u64) {
    let last = PLACE_LAST_MS[cpu].load(Ordering::Relaxed);
    let n = if last != 0 && now_ms.saturating_sub(last) < PLACE_BURST_MS {
        PLACE_BURST[cpu].load(Ordering::Relaxed).saturating_add(1)
    } else {
        1
    };
    PLACE_BURST[cpu].store(n, Ordering::Relaxed);
    PLACE_LAST_MS[cpu].store(now_ms.max(1), Ordering::Relaxed);
}

/// SMPBAL-X86: register `cpu` as dispatching. Called from `run()` before its first pop.
fn mark_online(cpu: usize) {
    if cpu < MAX_CPUS {
        ONLINE_MASK[cpu].store(true, Ordering::Release);
    }
}

/// SMPBAL-X86: is `cpu` dispatching? Introspection + the placement/steal candidate test.
#[inline]
fn cpu_dispatching(cpu: usize) -> bool {
    cpu < MAX_CPUS && ONLINE_MASK[cpu].load(Ordering::Acquire)
}

/// RASTPORT — how many cores are registered online + dispatching. Signature-matched twin of
/// `arch::aarch64::sched::online_cpu_count`, placed here beside the mask it reads rather than
/// derived by a caller, so both arches answer the same question from the same state.
///
/// The bridging direction is the reverse of SCHEDPAR's (which grew aarch64 twins for x86
/// accessors); the rule it set — match the signature exactly, do not "improve" it on the way
/// across — is followed here.
///
/// **WHAT IT COUNTS, AND THE ONE ASYMMETRY A CALLER MUST KNOW.** [`ONLINE_MASK`] is set at the
/// top of `run()`, which *every* core passes through — APs via `wait_and_run`, **and the BSP via
/// `run_bsp`**. On aarch64 the boot core is NOT in its mask (`run_capstone_boot_core` never calls
/// `mark_online`), so there `online_cpu_count()` reads as "secondaries". On x86 that difference is
/// carried by the BUILD, not by the accessor: a build that reaches `run_bsp` counts core 0, and a
/// build that does not, does not. In particular the `rast` build — the one caller today — compiles
/// the SCHED-X86 handoff out entirely (`main.rs`'s `not(feature = "rast")` gate), leaves the BSP
/// inline, and so never marks core 0. A caller that wants "secondaries" specifically must either
/// know it is on such a build or subtract the boot core itself; this function reports the honest
/// mask and does not guess which the caller meant.
pub fn online_cpu_count() -> usize {
    (0..MAX_CPUS).filter(|&c| ONLINE_MASK[c].load(Ordering::Acquire)).count()
}

/// RASTPORT — how many CPU slots the scheduler's per-CPU arrays are sized for, as a
/// platform-neutral name. The arch-neutral answer to "what is the largest core index a pinned
/// `spawn` may name without indexing a run queue out of range": here that bound is
/// [`MAX_CPUS`] ([`RUN_QUEUES`], [`ONLINE_MASK`], `SCHED` are all sized by it); the aarch64 twin
/// answers `percpu::NUM_CPUS` for the same reason.
///
/// Exists so shared code can size a per-CPU array without either spelling — the brief's "prefer a
/// neutral accessor over renaming either". `const fn`, so it still serves as an array length.
pub const fn sched_cpu_slots() -> usize {
    MAX_CPUS
}

/// SMPBAL-X86: rate limit for the one-shot `SCHEDPLACE-X86` witness — the first `PLACE_LOG_MAX`
/// auto-placements are named on the wire, then it goes quiet. Enough to cover a six-vug launch at the
/// bench without a busy desktop flooding the log.
const PLACE_LOG_MAX: u32 = 24;
static PLACE_LOG_COUNT: AtomicU32 = AtomicU32::new(0);

/// SMPBAL-X86: choose the core a `CPU_AUTO` spawn lands on. Returns `requested` unchanged for every
/// other value — the PIN CONTRACT, and it is checked FIRST so a named core can never be second-guessed.
///
/// TWO exclusions, and they are not the same kind of rule.
///
///   1. **Core 0 for a COOPERATIVE ring-3 task** (`cooperative_user`, i.e.
///      `Task::is_cooperative_user`). HARD — it is a correctness rule, never relaxed at any tier: a
///      ring-3 task with IF=0 on core 0 masks the timer for its lifetime and freezes the global
///      ms-clock, because `timer_interrupt_handler`'s `cpu_index == 0` arm is the sole advancer of
///      `APIC_TICKS`.
///   2. **The SERVICE core** (`smp::service_cpu`). This is the `xhci_worker_cpu` rule. It was a
///      DEADLOCK rule before WEDGE-8; today it is a SERIALISATION/LATENCY rule (review-corrected):
///      WEDGE-8 made `XHCI_CONTROLLER` a masked O(1) loan — `claim()` and `Drop` take the mutex
///      only under `IrqMask`, so no holder can be preempted mid-hold and the preempt-the-holder
///      deadlock is structurally impossible. What remains true: a ring-3 program placed there
///      contends the service core's storage latency, and `xhci_worker_cpu` still DECLINES to
///      co-locate. The tier-1 relaxation needs a 2-dispatching-core machine to fire — unreachable
///      on the 8-core bench — and is safe when it does, merely slower.
/// TWO exclusions since 2026-08-19, not three. A third rung used to deprioritise **the RENDER core**
/// on the theory that it owned the panel and needed the headroom. Peter's ruling ends it — "THERE IS
/// NO RESERVING CORES" — on bench evidence: the carve-out left c1 at 0–5 % through an entire six-vug
/// sitting while the rest of the machine ran 64–82 %, for a latency budget that is never spent there
/// (composite runs on the presenting task's core). A `CPU_AUTO` spawn now scores the render core on
/// the same key chain as any other, and wins it whenever it is genuinely the shallowest.
///
/// Rule 2 RELAXES in tiers (service excluded, then nothing) so a machine with too few dispatching
/// cores still places somewhere real instead of failing; rule 1 never relaxes.
///
/// Key chain, best first: (1) the core's LOAD — `max(ready-queue depth, in-flight placement
/// credit)`, (2) lowest rolling busy percent from the SCHEDLOAD-X86 feed (an UNTRACKED core scores
/// 0 — it has folded no span, and a core that just entered `run()` genuinely has no load), (3) the
/// rotating cursor, modulo the eligible set. Load leads because depth is an exact instantaneous
/// count while the percent is a ~250 ms lagging window; the percent breaks ties between equally-
/// loaded cores, which is the common case on an idle desktop.
///
/// SPREADSETTLE widened key 1 from the raw depth to that `max`, and the reason is that on an IDLE
/// machine keys 1 and 2 go blind AT THE SAME TIME and for opposite reasons. During the boot-4
/// six-vug launch — six `CPU_AUTO` spawns inside 47 ms — each placed task was popped and running
/// before the next spawn read the queue, so depth read 0 on every core; and 47 ms of new work does
/// not move a 250 ms window, so the percent read 0 too. Every core scored identically, the whole
/// decision fell to key 3, and key 3's rotation was itself collapsing onto one core (see
/// [`AUTO_ROTATE`]) — four of six vugs landed together. The credit ([`PLACE_BURST`]) is the term
/// that is neither instantaneous nor lagging: it is what this function has already decided and no
/// measurement of the machine can report yet.
///
/// LOCKING. This takes run-queue locks itself, and it runs from
/// the spawn paths at IF possibly 1 — the WEDGE-4 `<W1>` shape. The whole scan is therefore taken
/// inside `without_interrupts`, exactly as `emit_load_witness` does and for the same reason: preempt
/// a task while it holds `RUN_QUEUES[c]` and that core's `run()` then spins on it at IF=0 forever.
/// The section is bounded — at most `MAX_CPUS` iterations of one lock acquisition held across
/// `len()`, taken and released one at a time, never nested, no allocation and no UART inside.
fn pick_cpu(requested: usize, cooperative_user: bool, name: &'static str) -> usize {
    if requested != CPU_AUTO {
        return requested;
    }
    let here = percpu::this_cpu().cpu_index as usize;
    let service = crate::arch::smp::service_cpu();
    let rot = AUTO_ROTATE.fetch_add(1, Ordering::Relaxed);

    // SPREADSETTLE: read the clock ONCE, outside the masked section, and thread it through both the
    // credit reads and the charge, so every core in this decision is judged against one instant.
    let now_ms = crate::arch::ms();

    // Tier ladder: exclude {service}, then nothing. Rule 1 (core 0 for a cooperative ring-3 task) is
    // outside the ladder — it never relaxes. The render core has NO rung: no-reservation ruling.
    let mut best: Option<(usize, usize, u32)> = None; // (cpu, load, pct)
    x86_64::instructions::interrupts::without_interrupts(|| {
        for tier in 0..2u8 {
            // SPREADSETTLE — GATHER, then CHOOSE. The scan used to start at `rot` and let the first
            // eligible core encountered win a tie, which makes the cursor's rotation modulo
            // `MAX_CPUS` while the choice is over the ELIGIBLE cores; every cursor value that lands
            // on an excluded core hands its turn to the same successor. Collecting the eligible set
            // first makes the rotation modulo `n`, which is what round-robin means and what the
            // cursor was always documented to provide.
            //
            // The array is `MAX_CPUS` (8) triples on the stack of a function that already runs a
            // masked scan of `MAX_CPUS` run-queue locks; no allocation, and the lock discipline is
            // unchanged — still one at a time, taken across `len()` and released, never nested.
            let mut elig = [(0usize, 0usize, 0u32); MAX_CPUS]; // (cpu, load, pct)
            let mut n = 0usize;
            for c in 0..MAX_CPUS {
                if !cpu_dispatching(c) || is_dead_core(c) { // GATESTEAL (B657): a core the steal declared dead takes no placement — PARKED BY NAME (same-line fold)
                    continue;
                }
                if cooperative_user && c == 0 {
                    continue; // hard rule: never a cooperative ring-3 task on the clock core
                }
                if tier < 1 && service == Some(c) {
                    continue;
                }
                let depth = RUN_QUEUES[c].lock().len();
                // `live = 0`: this is a CROSS-core read, and `live_span_cyc` would subtract another
                // core's `rdtsc` anchor from ours. `busy_pct`'s own contract says pass 0 here. A core
                // that has never folded a span scores 0, which is the truth for a core that just
                // entered `run()`.
                let pct = ACCT[c].busy_pct(0);
                // SPREADSETTLE — the primary key is no longer the queue depth alone but the depth
                // OR the in-flight placement credit, whichever is larger: what this core holds, or
                // what this function has already handed it and no instrument can see yet. See
                // `PLACE_BURST` for the boot-4 reading that made both measured keys blind at once.
                elig[n] = (c, depth.max(place_credit(c, now_ms) as usize), pct);
                n += 1;
            }
            if n == 0 {
                continue; // nothing eligible at this tier — relax and try the next
            }
            for j in 0..n {
                let (c, load, pct) = elig[(rot + j) % n];
                let better = match best {
                    None => true,
                    Some((_, bl, bp)) => load < bl || (load == bl && pct < bp),
                };
                if better {
                    best = Some((c, load, pct));
                }
            }
            return;
        }
    });

    let Some((cpu, load, pct)) = best else {
        // Nothing is dispatching yet (pre-`enable()` spawn). Fall back to the caller's core, which is
        // the pre-arc behaviour and definitionally reachable — the caller is executing on it.
        // Review C1: the fallback must not silently relax rule 1 (cooperative ring-3 on the clock
        // core freezes the ms-clock). Latent today — both CPU_AUTO producers spawn preemptible —
        // but the guard is one spawn site away from live, so it is asserted, not assumed.
        debug_assert!(
            !(cooperative_user && here == 0),
            "pick_cpu fallback would place a cooperative ring-3 task on the clock core"
        );
        return here;
    };
    // SPREADSETTLE — charge the winner BEFORE the witness prints, so the credit the NEXT spawn in a
    // burst reads already includes this decision even if the log has gone quiet past `PLACE_LOG_MAX`.
    place_charge(cpu, now_ms);
    if PLACE_LOG_COUNT.fetch_add(1, Ordering::Relaxed) < PLACE_LOG_MAX {
        // The field that used to read `q=` is now `ld=`, and the rename is the honest one: the
        // primary key is `max(queue depth, in-flight credit)`, so a line still labelled `q=` would
        // print a queue depth the queue does not have. `cred=` is the winning core's credit AS THE
        // DECISION SAW IT (before the charge above), on the wire because it is the only key a reader
        // cannot reconstruct from the machine — `ld=` and `load=` are observable, the in-flight count
        // is not. A burst that distributes reads as distinct cores with `cred=` stepping up; the
        // boot-4 defect reads as `ld=0 cred=0 load=0%` repeated onto one core.
        serial_println!(
            ":: SCHEDPLACE-X86: '{}' -> c{} (ld={} cred={} load={}% from c{}) ::",
            name,
            cpu,
            load,
            place_credit(cpu, now_ms).saturating_sub(1),
            pct,
            here
        );
    }
    cpu
}

/// Mark a parked/just-woken task READY, push it onto its CURRENT HOME CPU's run queue, and poke that
/// CPU (waking it or preempting a lower-priority task). Used by the sleeper drain (same CPU) and
/// `Semaphore::post` (cross-CPU wake). Caller runs with IF=0.
///
/// SMPBAL-X86 — this doc used to read "the task always returns to `task.cpu`, so its GS base stays
/// correct on resume (tasks don't migrate)". The MECHANISM is unchanged and still correct; the reason
/// given for it was wrong twice over. Tasks now migrate (`try_steal`), and `task.cpu` is simply the
/// task's CURRENT home — re-homed by the stealer before the push, so a later wake delivers the task
/// to where it now lives. And GS base was never a per-task property: it is pure per-core state
/// programmed in `percpu::init_cpu`, so a migrated task reading the NEW core's per-CPU block is the
/// correct behaviour, not a hazard. What actually had to be repaired for migration is the TLB — see
/// `AS_GEN` in `memory.rs`.
///
/// x86 deliberately has no `rewake_place` twin: re-placing on every wake is what drove aarch64's
/// SPREAD-4/5/6 churn (`rewake=3256 and climbing` on a six-vug fleet). Correction happens on the idle
/// side instead, where it costs an idle core's spare cycles rather than a waking task's latency.
fn make_ready(task: Box<Task>) {
    let target = task.cpu as usize;
    // R1 / rtpi: poke at the EFFECTIVE priority so a woken boosted holder preempts a mid-priority
    // task on its target core. Knob-off arm is the pre-arc `task.priority` verbatim — byte-identical.
    #[cfg(feature = "rtpi")]
    let prio = sched_prio(&task);
    #[cfg(not(feature = "rtpi"))]
    let prio = task.priority;
    debug_assert!(target < MAX_CPUS, "make_ready: cpu out of range");
    task.state.store(STATE_READY, Ordering::Release);
    // WEDGE-4 `<W1>`: the caller may have IF=1; the hold itself is masked (`rq_masked`, SR10310).
    #[cfg(feature = "wedge2")]
    let w4cpu = percpu::this_cpu().cpu_index as usize;
    #[cfg(feature = "wedge2")]
    wedge4::enter(w4cpu);
    rq_masked(target, |q| q.push(task));
    #[cfg(feature = "wedge2")]
    wedge4::leave(w4cpu);
    poke_for(target, prio);
}

/// Cooperatively give up the CPU. The current task is marked ready and rotated to the back of its
/// run queue (by the scheduler), and another runnable task runs. Returns when this task is later
/// rescheduled. No-op if called outside a scheduled task (e.g. on the BSP main loop).
#[track_caller] pub fn yield_now() {
    // Critical section with IF=0: nothing may preempt us between marking ready and switching.
    // Save the caller's IF and restore exactly that on exit (don't blindly re-enable — a caller
    // could be in its own interrupts-off region).
    let was_enabled = x86_64::instructions::interrupts::are_enabled();
    x86_64::instructions::interrupts::disable(); yieldsite::note(); // PREEMPTOFFARMSLEEPCHECKYIELDSITE (zenbook-ledger Z107): the caller's Location into this core's YIELD_AT, masked, before the switch. LINE-NEUTRAL
    let cpu = percpu::this_cpu().cpu_index as usize;
    let raw = SCHED[cpu].current.load(Ordering::Acquire) as *mut Task;
    if !raw.is_null() {
        unsafe {
            debug_assert_eq!((*raw).cpu as usize, cpu, "task ran on the wrong CPU");
            (*raw).state.store(STATE_READY, Ordering::Release);
            // Switch back to the scheduler; it requeues us and runs the next task. We resume here
            // (IF=0, carried by popfq) when rescheduled. `was_enabled` lives on our stack and
            // survives the switch.
            switch_context(
                &raw mut (*raw).ctx_rsp,
                SCHED[cpu].scheduler_rsp.load(Ordering::Acquire),
            );
        }
    }
    if was_enabled {
        x86_64::instructions::interrupts::enable();
    }
}

/// Terminate the current task. Marks it finished and switches to the scheduler, which frees its
/// stack. Never returns. Called automatically when a task's entry function returns.
pub fn exit() -> ! {
    // IF=0 first (M11): no timer/IPI may observe this half-dead task between the state flip and
    // the switch.
    x86_64::instructions::interrupts::disable();
    let cpu = percpu::this_cpu().cpu_index as usize;
    let raw = SCHED[cpu].current.load(Ordering::Acquire) as *mut Task;
    assert!(!raw.is_null(), "exit: no current task"); crate::callout::task_gone(unsafe { (*raw).id } as u64); // MEMROOM: a task that ends while it is the SYS_KDF waiter leaves the waiter word (condition 2). SAME-LINE fold
    unsafe {
        // WINX-7: signal completion to any joiner FIRST — before the address space is torn down and
        // before the state flip. This is the single terminus every task reaches (a kernel thread via
        // `task_trampoline`, a ring-3 process via `SYS_EXIT`, a ring-3 thread via `SYS_THREAD_EXIT`, a
        // faulting ring-3 task via `ring3_fault_kill`), which is exactly why the post belongs here
        // and not in the trampoline. The task's OWN `done_sem` Arc clone is the liveness anchor for
        // this `post()` — it MUST remain in the Box until `run()` drops it on the Finished path, so
        // we BORROW it (never take/move the Arc out). `post()` may `make_ready` a joiner parked on
        // another core; we are IF=0 and hold no lock, so that is the ordinary cross-CPU wake.
        if let Some(sem) = &(*raw).done_sem {
            sem.post();
        }
        // U3: if this task owned a private address space, tear it down HERE — restore the shared
        // kernel CR3 (that `mov cr3` full-flush retires this process's user TLB entries), THEN free
        // the slot. Order matters: free-after-restore, so no core is left on the dead root. We run on
        // this task's own kernel stack + scheduler code, both Global in the kernel half (shared into
        // every process root), so restoring the kernel CR3 doesn't pull the stack out from under us.
        //
        // WINX-7: the free is now REFCOUNTED (`user_space_release`) because an address space can hold
        // several tasks — a process plus its `SYS_THREAD_SPAWN`ed ring-3 threads. The pre-WINX-7 code
        // freed unconditionally, which for a threaded program meant the FIRST thread to finish pulled
        // the slot (and its window surfaces, and its handle row) out from under its still-running
        // siblings. `user_space_release` frees only on the LAST holder's exit; every earlier exit
        // still restores the kernel CR3, which is both harmless (the next dispatch installs whatever
        // the incoming task needs) and necessary (this core must not sit on a root it no longer has
        // a task for). Single-task programs are unchanged: their refcount is 0, so the first release
        // IS the last one.
        let user_cr3 = (*raw).user_cr3;
        if user_cr3 != 0 {
            crate::arch::memory::restore_kernel_cr3();
            // VUGSPREAD: keep the `cr3_live` shadow honest across a teardown restore — see `SchedCpu::cr3_live`.
            SCHED[cpu].cr3_live.store(crate::arch::memory::kernel_cr3(), Ordering::Relaxed);
            user_space_release(user_cr3, (*raw).id);
        }
        // DRAINRESCUE — release any window-manager drain barrier this task raised and can no longer
        // lower. `exit()` is this arch's single voluntary terminus (kernel trampoline return,
        // `SYS_EXIT`, `SYS_THREAD_EXIT`, `ring3_fault_kill`) AND the target `kill_check_current`'s
        // yield ultimately funnels through, and it diverges by switching off the task's own stack with
        // `panic-strategy: abort` in force — so no drop glue runs on the abandoned frames and the
        // `DrainBarrier` RAII guard cannot lower what it raised. Placed at the very end because the
        // address-space release above routes through `clear_handle_row` -> `wm::close_owner`, which
        // raises and lowers a barrier of its own under this same id. Costs one eight-entry scan of
        // relaxed loads per death and finds nothing on almost all of them.
        crate::video::wm::drain_release_dead((*raw).id);
        (*raw).state.store(STATE_FINISHED, Ordering::Release);
        // Switch away for good. `old_rsp` is a throwaway slot on the dying stack (the scheduler
        // never reads it back, and never switches into a Finished task).
        let mut discard: u64 = 0;
        switch_context(&raw mut discard, SCHED[cpu].scheduler_rsp.load(Ordering::Acquire));
    }
    unreachable!("scheduler resumed a finished task")
}

/// Block the current task for `ticks` of THIS CPU's local-APIC timer, then become runnable again.
/// Timer-driven (no waker), so it cannot lose a wakeup: the scheduler drains due sleepers at its
/// loop top, and the timer re-enters that loop every tick, or at this deadline under `tickless` (B765)
/// (granularity and worst-case wake latency are one tick). `ticks == 0` wakes on the next loop pass (~0–1 tick).
/// No-op outside a scheduled task (a boot-path caller that is not itself a task), like `yield_now`.
#[track_caller] pub fn sleep_ticks(ticks: u64) {
    let was_enabled = x86_64::instructions::interrupts::are_enabled();
    x86_64::instructions::interrupts::disable(); yieldsite::note(); // PREEMPTOFFARMSLEEPCHECKYIELDSITE (zenbook-ledger Z107): the caller's Location into this core's YIELD_AT, masked, before the switch. LINE-NEUTRAL
    let cpu = percpu::this_cpu().cpu_index as usize;
    let raw = SCHED[cpu].current.load(Ordering::Acquire) as *mut Task;
    if !raw.is_null() {
        let deadline = percpu::this_cpu().ticks.load(Ordering::Relaxed) + ticks;
        unsafe {
            debug_assert_eq!((*raw).cpu as usize, cpu, "task ran on the wrong CPU");
            (*raw).state.store(STATE_BLOCKED, Ordering::Release);
            // Tell the scheduler to park us on this CPU's sleeper list with this deadline.
            SCHED[cpu].park_deadline.store(deadline, Ordering::Relaxed);
            SCHED[cpu].park_kind.store(PARK_SLEEP, Ordering::Relaxed);
            switch_context(
                &raw mut (*raw).ctx_rsp,
                SCHED[cpu].scheduler_rsp.load(Ordering::Acquire),
            );
        }
        // Resumed (IF=0, carried) once the deadline passed and the scheduler re-dispatched us.
    }
    if was_enabled {
        x86_64::instructions::interrupts::enable();
    }
}

/// Block the current task for approximately `ms` milliseconds — `sleep_ticks` expressed in real time
/// via the calibrated timebase. The local-APIC heartbeat is armed at `apic::TICK_HZ` (1 kHz once
/// `apic::calibrate` has run), so `arch::ms_to_ticks` maps ms to ticks and the wake lands within one
/// tick of the requested wall-clock delay on any machine. Before calibration the tick is ~0.8 ms
/// under QEMU, so the sleep runs proportionally short (documented degradation, not a bug). Like
/// `sleep_ticks`, a no-op outside a scheduled task.
#[track_caller] pub fn sleep_ms(ms: u64) {
    sleep_ticks(crate::arch::ms_to_ticks(ms));
}

// ---------------------------------------------------------------------------------------------
// Semaphore — the inter-thread blocking primitive (counting; FIFO waiters)
// ---------------------------------------------------------------------------------------------

/// A counting semaphore for kernel threads. `wait()` blocks when the count is zero; `post()` wakes
/// one waiter (or bumps the count). Waking is cross-CPU aware: a task blocked on CPU B is woken
/// from CPU A by moving it to B's run queue and sending the reschedule IPI.
///
/// MUST outlive every task that can block on it, because `wait()` hands raw pointers to
/// `waiters`/`locked` to the scheduler to be dereferenced after the context switch. Two ways to
/// guarantee that: (1) be `'static` (e.g. a `static SEM`); or (2) be kept alive behind an `Arc`
/// whose clones are held by every party across the park/post window — a blocked waiter holds one on
/// its parked stack, and the poster holds one until it is done posting (this is how `JoinHandle` /
/// `Task::done_sem` use a non-`'static` completion semaphore soundly). Dropping one with parked
/// waiters would leak those tasks and dangle.
///
/// Soundness of the `UnsafeCell<VecDeque>` + `unsafe impl Sync`: EVERY access to `waiters` (and the
/// count) is gated by the `locked` spinlock, and the park-side push is performed by the scheduler
/// while the blocker's lock is still held — before the scheduler releases it — which establishes
/// happens-before with the next `post()` that acquires the lock. The lock-handoff (hold `locked`
/// across the switch into the scheduler; the scheduler pushes the Box then releases it) is what
/// makes the wakeup lost-proof: a `post()` on another CPU spins on `locked` and so cannot observe
/// the waiter list until the blocked Box is in it.
pub struct Semaphore {
    /// Raw spinlock guarding `count` and `waiters`. Acquire on lock, Release on unlock.
    locked: AtomicBool,
    /// Permit count; touched only under `locked` (Relaxed — the lock provides ordering). Always >= 0.
    count: AtomicI64,
    /// FIFO waiter list; touched only under `locked`. Pre-reserved to `WAIT_CAPACITY` by `init()`.
    waiters: UnsafeCell<VecDeque<Box<Task>>>,
}

// SAFETY: every access to the interior `waiters` is serialized by the `locked` spinlock; see the
// type's doc comment for the full happens-before argument.
unsafe impl Sync for Semaphore {}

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
        while self.locked.swap(true, Ordering::Acquire) {
            core::hint::spin_loop();
        }
    }

    #[inline]
    fn unlock_raw(&self) {
        self.locked.store(false, Ordering::Release);
    }

    /// Acquire a permit, blocking the current task until one is available. Returns `true` once a
    /// permit is held. Returns `false` WITHOUT acquiring if called off a scheduled task (a boot-path
    /// caller / the scheduler's own idle context) — there is no `current` to block, so it cannot
    /// wait. A
    /// caller that issues a resource on success (e.g. `Mutex::lock`) MUST check the return value:
    /// a `false` means NO permit was taken, so no resource may be handed out.
    #[must_use]
    #[track_caller] pub fn wait(&self) -> bool {
        let was_enabled = x86_64::instructions::interrupts::are_enabled();
        x86_64::instructions::interrupts::disable(); yieldsite::note(); // IF=0 for the whole critical section
        self.lock_raw();

        if self.count.load(Ordering::Relaxed) > 0 {
            self.count.fetch_sub(1, Ordering::Relaxed);
            self.unlock_raw();
            if was_enabled {
                x86_64::instructions::interrupts::enable();
            }
            return true; // acquired a permit on the fast path
        }

        // No permit: block. Only a scheduled task can park; on the BSP/idle context just bail (the
        // lock-handoff requires a real `current` to switch away from) — and crucially WITHOUT
        // acquiring, so the count stays consistent (no permit was taken).
        let cpu = percpu::this_cpu().cpu_index as usize;
        let raw = SCHED[cpu].current.load(Ordering::Acquire) as *mut Task;
        if raw.is_null() {
            self.unlock_raw();
            if was_enabled {
                x86_64::instructions::interrupts::enable();
            }
            return false; // off a scheduled task: did NOT acquire
        }

        // Capacity guard: the lock is held continuously until the scheduler pushes, so the length
        // cannot change before then; asserting it here proves the park-side push won't reallocate.
        assert!(
            unsafe { (*self.waiters.get()).len() } < WAIT_CAPACITY,
            "Semaphore waiter overflow (raise WAIT_CAPACITY)"
        );

        unsafe {
            (*raw).state.store(STATE_BLOCKED, Ordering::Release);
            // Tell the scheduler to push us into THIS semaphore's waiter list and release THIS
            // semaphore's lock after the push (the lock-handoff). We keep `locked` held across the
            // switch; the scheduler releases it.
            SCHED[cpu].park_waiters.store(self.waiters.get() as u64, Ordering::Relaxed);
            SCHED[cpu].park_lock.store(&self.locked as *const AtomicBool as u64, Ordering::Relaxed);
            SCHED[cpu].park_kind.store(PARK_WAITQ, Ordering::Relaxed);
            switch_context(
                &raw mut (*raw).ctx_rsp,
                SCHED[cpu].scheduler_rsp.load(Ordering::Acquire),
            );
        }
        // Resumed (IF=0, carried) once `post()` moved us back to our run queue. The lock was
        // already released by the scheduler that parked us — we must not touch it here. We were
        // woken by a `post()` that handed us the permit (it did NOT increment the count), so we
        // now hold one.
        if was_enabled {
            x86_64::instructions::interrupts::enable();
        }
        true
    }

    /// Non-blocking permit acquire: take a permit and return `true` if one is available RIGHT NOW,
    /// else return `false` without blocking. This is exactly `wait()`'s fast path with the park
    /// removed, so it is safe from ANY context (scheduled task, BSP, idle) — it never switches. Used
    /// by `JoinHandle::join_timeout` to poll a completion semaphore between timed sleeps.
    #[must_use]
    pub fn try_wait(&self) -> bool {
        let was_enabled = x86_64::instructions::interrupts::are_enabled();
        x86_64::instructions::interrupts::disable();
        self.lock_raw();
        let got = if self.count.load(Ordering::Relaxed) > 0 {
            self.count.fetch_sub(1, Ordering::Relaxed);
            true
        } else {
            false
        };
        self.unlock_raw();
        if was_enabled {
            x86_64::instructions::interrupts::enable();
        }
        got
    }

    /// Release a permit: wake one FIFO waiter if any, else increment the count. Wakes across CPUs.
    pub fn post(&self) {
        let was_enabled = x86_64::instructions::interrupts::are_enabled();
        x86_64::instructions::interrupts::disable();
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
        if was_enabled {
            x86_64::instructions::interrupts::enable();
        }
    }
}

// ---------------------------------------------------------------------------------------------
// WINX-7: FUTEX — a keyed ring-3 wait/wake primitive (backs SYS_FUTEX(26))
// ---------------------------------------------------------------------------------------------
//
// A futex lets ring 3 build a userspace mutex/condvar out of one shared u32: block on that word iff it
// still holds an expected value, and wake N blocked waiters. It is what makes a ring-3 thread pool
// possible at all — `user-vug`'s per-frame barrier is exactly "the parent blocks until both workers
// have bumped `done`", and without a real park that is a spin that burns a core per waiting thread.
//
// THE KEY IS `(slot, uaddr)`, NOT A PHYSICAL ADDRESS — the one deliberate divergence from the
// aarch64 twin, and it is a simplification rather than a weakening. aarch64 keys on the word's PA
// because a PA is globally unique across address spaces. On x86 the same uniqueness comes free from
// the pair: two threads share a key iff they are in the same slot AND naming the same VA, which is
// precisely "the same word", because threads of one process share one page-table root and distinct
// processes share no user memory at all. Deriving a PA would mean a page-table walk from the
// scheduler (a `memory` API this layer has no business reaching for) to re-establish a property the
// slot index already carries. The cost is honest and stated: if x86 ever grows genuine cross-process
// shared memory, a futex on it will need the PA key back.
//
// Everything else is the aarch64 shape verbatim, because the shape is the correctness argument: the
// compare-and-block happens UNDER the bucket lock that any `futex_wake` on the same key must also
// take, so a wake can never slip between the compare and the park being enqueued (the classic
// race-free compare-and-block). The park itself reuses the `Semaphore` PARK_WAITQ lock-handoff
// unchanged — the blocking task holds the bucket lock across the switch and the SCHEDULER pushes its
// Box and releases the lock — so the lost-wakeup proof is the one already written for `Semaphore`.
//
// LOCK ORDER: a bucket lock is a WAIT-QUEUE lock and sits exactly where `Semaphore::locked` sits —
// `futex_wake` pops a waiter under the bucket lock but calls `make_ready` only AFTER releasing it, so
// the run-queue lock is never nested under a bucket lock and the existing acyclic order holds.

/// Distinct futex keys the kernel can have waiters parked on at once (the same fixed discipline as
/// `USER_SLOTS` / the process table).
///
/// HEADROOM — raised 16 -> 64, catching up to the identical raise aarch64 made at VUGPAUSE-2 and
/// which x86 never took. The doc line that used to sit here ("`user-vug` uses ONE key per process")
/// is why the audit had to reach this constant at all, and it is the pre-VUGPAUSE-2 claim: a vug
/// holds THREE live keys while idle — its `DONE` barrier word, the `PHASE` release word BOTH workers
/// park on, and its input ring.
///
/// THE ARITHMETIC THIS HAD TO SATISFY. At 3 keys per program and `MAX_PROCS` = 10, a full fleet
/// wants 30 buckets; 16 could not seat even six. And the overflow does not fail loudly — that is the
/// whole danger. `futex_wait` returns `TableFull`, `sys_futex` degrades it to `-EAGAIN` and
/// `SYS_INPUT_WAIT` degrades it to a yield, so the programs that lost the race quietly stop parking
/// and start SPINNING: a fleet of identical programs running at two different speeds with nothing in
/// any program to explain it, which is precisely the symptom HEADROOM exists to remove. It would
/// have replaced the `NTHREAD` cliff with a futex cliff and looked the same from the panel.
///
/// 64 rather than a tighter fit, for the reason aarch64 states: a full `USER_SLOTS` fleet must not
/// be able to reach it, and a bucket is a lock, a key and a `VecDeque` header. Matching aarch64's
/// width also means the two arches' vug frame loops now pay the SAME bucket-scan cost, which is the
/// one real price here (`futex_wait`'s selection is a linear scan under each bucket's raw lock, on
/// the barrier hot path) — and it is a price aarch64 has been paying, measured, since VUGPAUSE-2.
const NFUTEX: usize = 64;

/// One futex wait bucket: a keyed FIFO wait queue with a `Semaphore`-style raw lock handed to the
/// scheduler at park time.
struct FutexBucket {
    /// Raw spinlock guarding `key` + `waiters` (Acquire on lock, Release on unlock; the PARK_WAITQ
    /// lock-handoff releases it AFTER the scheduler has pushed the blocking Box).
    locked: AtomicBool,
    /// The key this bucket serves, or 0 = free. Claimed by the first waiter for a key, released back
    /// to 0 when its last waiter leaves.
    key: AtomicU64,
    /// FIFO waiter list; touched only under `locked`, pre-reserved by `futex_init`.
    waiters: UnsafeCell<VecDeque<Box<Task>>>,
}

// SAFETY: every access to `key`/`waiters` is serialised by `locked` — identical argument to
// `Semaphore`'s, including the park-side push performed by the scheduler while the lock is still
// held, which establishes happens-before with the next `futex_wake` that acquires it.
unsafe impl Sync for FutexBucket {}

impl FutexBucket {
    const fn new() -> Self {
        FutexBucket {
            locked: AtomicBool::new(false),
            key: AtomicU64::new(0),
            waiters: UnsafeCell::new(VecDeque::new()),
        }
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
    #[inline]
    fn waiters_empty(&self) -> bool {
        unsafe { (*self.waiters.get()).is_empty() }
    }
}

static FUTEX: [FutexBucket; NFUTEX] = [const { FutexBucket::new() }; NFUTEX];

/// Reserve every futex bucket's waiter capacity on the BSP before any task can park on one, so the
/// scheduler's park-side `push_back` never reallocates (and so never takes the heap lock) under the
/// handed-off bucket lock. Called from [`init`].
pub fn futex_init() {
    for b in FUTEX.iter() {
        b.lock_raw();
        unsafe { (*b.waiters.get()).reserve(WAIT_CAPACITY) };
        b.unlock_raw();
    }
}

/// Outcome of [`futex_wait`].
pub enum FutexWait {
    /// Was blocked, then woken by a `futex_wake` on the same key.
    Woken,
    /// `*uaddr != expected` at the compare — the caller must re-check and loop (no sleep happened).
    Mismatch,
    /// Every bucket is busy with a DIFFERENT live key — the fixed futex pool is exhausted.
    TableFull,
    /// Called off a scheduled task (no `current` to park) — cannot block.
    NoTask,
    /// TEARDOWN-1: the caller has an ARMED kill and so was refused the park. No sleep happened; the
    /// caller must not loop, because it is about to be retired at the syscall boundary on the way out.
    Killed,
}

/// Build the futex key for `uaddr` in address-space `slot`. Non-zero by construction (the slot index
/// is biased by 1, and the top byte of a user VA is 0 — `USER_BASE` is 1 TiB and the window is
/// 16 KiB + the FB region, so bits [63:56] are provably clear and cannot collide with the tag).
pub fn futex_key(slot: usize, uaddr: u64) -> u64 {
    debug_assert!(uaddr >> 56 == 0, "futex_key: user VA overlaps the slot tag");
    (((slot as u64) + 1) << 56) | (uaddr & 0x00FF_FFFF_FFFF_FFFF)
}

/// FUTEX_WAIT: block the current task on `key` iff the u32 at `uaddr` still equals `expected`.
///
/// `uaddr` must ALREADY be validated by the syscall layer as a 4-aligned, writable address inside the
/// CALLER's own ring-3 window, and `key` must be `futex_key(caller_slot, uaddr)`; this function
/// dereferences `uaddr` at CPL 0 under the caller's still-live CR3 (a syscall runs in the caller's
/// address space) and performs no validation of its own.
#[track_caller] pub fn futex_wait(key: u64, uaddr: u64, expected: u32) -> FutexWait {
    debug_assert!(key != 0, "futex key must be non-zero");
    let was_enabled = x86_64::instructions::interrupts::are_enabled();
    x86_64::instructions::interrupts::disable(); yieldsite::note(); // IF=0 for the whole critical section

    // Select the bucket: an existing one serving this key, else claim a free one. Left LOCKED on
    // success — the compare and the park both happen under that same hold.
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
                // FUTEX-DUP — the claim pass JOINS a bucket another waiter keyed to `key` between our
                // find scan above and this pass. The find scan holds each bucket lock only while it
                // inspects that bucket, so it is not atomic across the table, and IF=0 buys nothing
                // here: this is SMP with a scheduler per CPU. Two waiters entering together on a key
                // with no standing bucket could therefore both finish the find scan empty, and a
                // claim pass testing `== 0` ALONE would mint a SECOND bucket for the same key.
                //
                // ONE BUCKET PER KEY IS NO LONGER ASSUMED. This check closes the wide window; the
                // full scan in `futex_wake` is what makes duplicates harmless rather than merely
                // rare, and is the correctness argument (a bucket freed by a concurrent drain and
                // reclaimed for `key` mid-scan is a sliver no claim-side test can close).
                let k = b.key.load(Ordering::Relaxed);
                if k == key {
                    FUTEX_DUP.fetch_add(1, Ordering::Relaxed);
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
                    if was_enabled {
                        x86_64::instructions::interrupts::enable();
                    }
                    return FutexWait::TableFull;
                }
            }
        }
    };

    // `b` is locked and serves `key`. Compare-and-block under that lock.
    let cur = unsafe { core::ptr::read_volatile(uaddr as *const u32) };
    if cur != expected {
        if b.waiters_empty() {
            b.key.store(0, Ordering::Relaxed); // release a bucket we claimed but will not park on
        }
        b.unlock_raw();
        if was_enabled {
            x86_64::instructions::interrupts::enable();
        }
        return FutexWait::Mismatch;
    }
    let cpu = percpu::this_cpu().cpu_index as usize;
    let raw = SCHED[cpu].current.load(Ordering::Acquire) as *mut Task;
    if raw.is_null() {
        if b.waiters_empty() {
            b.key.store(0, Ordering::Relaxed);
        }
        b.unlock_raw();
        if was_enabled {
            x86_64::instructions::interrupts::enable();
        }
        return FutexWait::NoTask;
    }
    // TEARDOWN-1: the "arm, THEN park" half of the futex leg. `b` has been locked continuously since it
    // was found/claimed and stays locked until the SCHEDULER pushes our Box and releases it, so this
    // test and the publish are inside one hold of the very lock `kill_wake_parked`'s sweep takes — the
    // same losslessness argument the PARK_SLEEP arm of `park_blocked` states. Refuse to park: a task
    // owed its death must not enter a wait nobody may be left to signal. The bucket we may have just
    // claimed is released here on the same terms as the `Mismatch` path above, so a refused park never
    // strands a bucket on a key with no waiters.
    if unsafe { task_kill_armed(&*raw) } {
        if b.waiters_empty() {
            b.key.store(0, Ordering::Relaxed);
        }
        b.unlock_raw();
        if was_enabled {
            x86_64::instructions::interrupts::enable();
        }
        return FutexWait::Killed;
    }
    // Capacity guard: the lock is held continuously until the scheduler pushes, so the length cannot
    // change before then — asserting here proves the park-side push will not reallocate.
    assert!(
        unsafe { (*b.waiters.get()).len() } < WAIT_CAPACITY,
        "futex waiter overflow (raise WAIT_CAPACITY)"
    );
    unsafe {
        debug_assert_eq!((*raw).cpu as usize, cpu, "futex_wait: task on the wrong CPU");
        (*raw).state.store(STATE_BLOCKED, Ordering::Release);
        // Hand the scheduler this bucket's waiter list + lock (the PARK_WAITQ lock-handoff — see
        // `Semaphore::wait` for the full lost-wakeup argument).
        SCHED[cpu].park_waiters.store(b.waiters.get() as u64, Ordering::Relaxed);
        SCHED[cpu].park_lock.store(&b.locked as *const AtomicBool as u64, Ordering::Relaxed);
        SCHED[cpu].park_kind.store(PARK_WAITQ, Ordering::Relaxed);
        switch_context(&raw mut (*raw).ctx_rsp, SCHED[cpu].scheduler_rsp.load(Ordering::Acquire));
    }
    // Resumed (IF=0, carried) once a `futex_wake` moved us back to our run queue; it released the
    // bucket lock, so we must not touch it here.
    if was_enabled {
        x86_64::instructions::interrupts::enable();
    }
    FutexWait::Woken
}

/// FUTEX-DUP — times either side OBSERVED a second bucket serving one key: the claim pass finding the
/// key already claimed since its own find scan, or a wake finding waiters in more than one bucket for
/// its key. Expected to read 0 on a healthy boot; nonzero is the double-claim race observed AND
/// absorbed (before this arc the wake side's `break`-after-first-match made the second bucket's waiter
/// a permanent strand — a parked ring-3 worker nothing would ever name again).
static FUTEX_DUP: AtomicU64 = AtomicU64::new(0);
/// FUTEX-DUP — per-event line budget, on the same terms as every other rate-limited witness here: the
/// first few occurrences name themselves on the wire, [`futex_dup_witness`] carries the steady state.
/// A wake/claim path must never print unconditionally — `user-vug` reaches both once per frame.
static FUTEX_DUP_LOG: AtomicU32 = AtomicU32::new(0);
const FUTEX_DUP_LOG_MAX: u32 = 8;

/// FUTEX-DUP — read the absorbed-race count (0 on a healthy boot).
pub fn futex_dup_count() -> u64 {
    FUTEX_DUP.load(Ordering::Relaxed)
}

/// FUTEX-DUP — the rollup line, emitted once from the WINX-7 futex verdict rather than from any futex
/// path, so the count is on the wire in every headless boot without a hot path ever printing.
pub fn futex_dup_witness() {
    serial_println!(
        "[futexdup] observed={} (duplicate same-key buckets absorbed; 0 = the race never happened)",
        FUTEX_DUP.load(Ordering::Relaxed)
    );
}

/// FUTEX_WAKE: wake up to `n` waiters parked on `key`; returns how many were actually woken. Releases
/// the bucket back to free once its last waiter leaves. Waiters are re-readied OUTSIDE the bucket
/// lock (the run-queue lock must never nest under a wait-queue lock — the `Semaphore::post` rule).
///
/// FUTEX-DUP — the scan visits EVERY bucket serving `key`, and exits early only once `n` waiters have
/// been woken. One bucket per key is an invariant `futex_wait`'s claim pass now defends but cannot
/// guarantee, so THIS is where correctness lives: a wake that stopped at the first match would leave
/// a duplicate bucket's waiters parked on a key no later wake would ever reach. The added cost on the
/// ordinary single-bucket wake is one pass over the remaining bucket keys — a lock, a load, an unlock
/// each, with no waiter traffic.
pub fn futex_wake(key: u64, n: usize) -> usize {
    debug_assert!(key != 0, "futex key must be non-zero");
    let was_enabled = x86_64::instructions::interrupts::are_enabled();
    x86_64::instructions::interrupts::disable();
    let mut woken = 0usize;
    // Buckets that held at least one waiter for `key` — more than one IS the race, seen.
    let mut buckets_served = 0u32;
    for b in FUTEX.iter() {
        b.lock_raw();
        if b.key.load(Ordering::Relaxed) != key {
            b.unlock_raw();
            continue;
        }
        if !b.waiters_empty() {
            buckets_served += 1;
        }
        while woken < n {
            let next = unsafe { (*b.waiters.get()).pop_front() };
            match next {
                Some(task) => {
                    b.unlock_raw();
                    make_ready(task);
                    woken += 1;
                    b.lock_raw();
                    // A concurrent drain may have freed and reclaimed this bucket for another key
                    // while we were outside the lock; stop rather than pop a stranger's waiter.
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
            // The wake's budget is spent; semantics are unchanged from the first-match scan. KNOWN
            // BLIND SPOT (cross-seat, 2026-07-29): exiting here means an n==1 wake that finds its
            // waiter in the FIRST bucket serving the key never scans further — a duplicate bucket
            // beyond it is neither counted by [futexdup] nor drained. Only n>=2 wakes can witness a
            // duplicate. The trigger pattern in the tree (vug's PHASE barrier) wakes 2, so it is
            // covered; a future n==1 caller inherits detection-by-luck, not by construction.
            break;
        }
    }
    if buckets_served > 1 {
        // Seen and absorbed. Worth a line while the count is small, because this exact shape used to
        // be a silent permanent strand rather than an event.
        FUTEX_DUP.fetch_add(1, Ordering::Relaxed);
        if FUTEX_DUP_LOG.fetch_add(1, Ordering::Relaxed) < FUTEX_DUP_LOG_MAX {
            serial_println!(
                "[futexdup] wake key={:#x} buckets={} woken={} n={} (double-claim absorbed)",
                key,
                buckets_served,
                woken,
                n
            );
        }
    }
    if was_enabled {
        x86_64::instructions::interrupts::enable();
    }
    woken
}

/// WINX-7 introspection: how many tasks are parked across every futex bucket RIGHT NOW.
///
/// A point-in-time sample, and that is the whole caveat: it answers "is anything parked at this
/// instant", not "did anything park". The WINX-7 witness originally gated on this and was flaky for
/// exactly that reason — a park that begins and ends between two samples is invisible — so the
/// verdict now uses `syscall::futex_park_count()`, a monotonic count of `FUTEX_WAIT`s that blocked
/// and were woken. This function survives as the DEBUGGING view (`is the system parked on a futex
/// right now?`), which the counter cannot answer.
pub fn futex_parked_total() -> usize {
    let was_enabled = x86_64::instructions::interrupts::are_enabled();
    x86_64::instructions::interrupts::disable();
    let mut n = 0usize;
    for b in FUTEX.iter() {
        b.lock_raw();
        n += unsafe { (*b.waiters.get()).len() };
        b.unlock_raw();
    }
    if was_enabled {
        x86_64::instructions::interrupts::enable();
    }
    n
}

/// WINX7-GO introspection: how many tasks are parked on ONE futex key right now.
///
/// The keyed twin of [`futex_parked_total`], and the difference is the whole reason it exists. The
/// global gauge answers "is ANYTHING parked", which makes any handshake built on it depend on
/// nothing else in the system happening to park at the same moment — a coupling that is invisible
/// in the source and that a placement change elsewhere can break silently. This one answers "is the
/// task I am waiting for parked on the word I am about to write", which is the question a launcher
/// actually has, and it cannot be satisfied by a stranger.
///
/// The same point-in-time caveat applies and the same escape from it: as EVIDENCE that a park
/// happened this is useless (`syscall::futex_park_count()` is the monotonic counter for that), but
/// as a HANDSHAKE it is exact whenever the parked task cannot leave until the caller releases it —
/// the state is level-triggered, so there is no window for the sample to miss.
///
/// FUTEX-DUP: every bucket serving `key` is counted, not just the first, for the same reason
/// `futex_wake` scans them all — one bucket per key is an invariant the claim pass defends but
/// cannot guarantee, and a handshake that undercounted would release its gate early.
pub fn futex_waiters_on(key: u64) -> usize {
    debug_assert!(key != 0, "futex key must be non-zero");
    let was_enabled = x86_64::instructions::interrupts::are_enabled();
    x86_64::instructions::interrupts::disable();
    let mut n = 0usize;
    for b in FUTEX.iter() {
        b.lock_raw();
        if b.key.load(Ordering::Relaxed) == key {
            n += unsafe { (*b.waiters.get()).len() };
        }
        b.unlock_raw();
    }
    if was_enabled {
        x86_64::instructions::interrupts::enable();
    }
    n
}

// ---------------------------------------------------------------------------------------------
// R1 / rtpi — PRIORITY INHERITANCE on the sleeping Mutex (RECLAMATION-SAFE)
// ---------------------------------------------------------------------------------------------
//
// THE INVERSION x86 HAD. The scheduler runs strict priority + round-robin + anti-starvation aging,
// but NO priority inheritance (`scheduler.md` §5). So a LOW-priority task holding a sleeping `Mutex`
// a HIGH-priority task needs can be preempted by ANY number of MID-priority tasks: the high task then
// waits for the low holder PLUS every mid task in front of it — UNBOUNDED priority inversion.
// `[rtwit]` (R0) measures exactly that lock-hold tail; this rung bounds it.
//
// WHY THE DONATION LIVES ON THE LOCK, NOT THE TASK (the review BLOCKER fix). A first cut wrote the
// boost onto the HOLDER's `Task` and had the donor deref a raw `*mut Task` read from the lock's owner
// field. That is a cross-CPU USE-AFTER-FREE: `owner != 0` proves the holder is alive only
// INSTANTANEOUSLY at the load, not across the load->deref window. Interleaving — donor T on CPU A
// loads `owner = H`; A is preempted (IF=1, a full quantum); H on CPU B drops its guard, `exit()`s,
// and `run()` does `Box::from_raw; drop` — H's Task box is FREED (nothing keeps it alive); A resumes
// and derefs freed memory. A second, free-less manifestation: H merely runs its release
// (`owner=0`, revert) in that window, and the donor's `fetch_max` RESURRECTS a boost on a task that
// no longer holds anything — a permanent leak.
//
// The fix is to make the donation target the LONG-LIVED lock. A blockable `Mutex` is `'static`
// (its own contract), so its embedded [`PiCtl`] never dangles. The donor touches ONLY `PiCtl`s
// (`boost`/`owner`/`owner_waits`), never a `Task`. The holder's `owner` field is used purely as an
// IDENTITY TOKEN — compared for equality (never dereferenced) to find the running core / run-queue
// slot — so a stale-or-reused value is a benign wrong-target boost that self-corrects, never UB.
//
// THE PROTOCOL (minimal, soft-RT — the BEOS-SMP-FLOW R3 shape). Only the sleeping `Mutex`
// participates (the counting `Semaphore`/futex have no single owner; the IRQ-masked `crate::sync::Mutex`es
// in `video/wm.rs` cannot be preempted mid-hold — both out of scope):
//
//   1. ACQUIRE-TIME DONATION (`pi_donate`, from a blocker in `Mutex::lock`). A task blocking on a
//      held lock raises the lock's `PiCtl::boost` to its own effective priority, then ACCELERATES
//      the current holder (found by identity: bump its core's `current_prio` if running, relocate it
//      up if ready) so it out-ranks the mid tasks NOW. If the holder is itself blocked on another PI
//      lock, the boost PROPAGATES down that chain via `PiCtl::owner_waits` (TRANSITIVE), bounded by
//      `PI_CHAIN_MAX`. The holder's own `sched_prio` folds in `boost` whenever it (re)enters a queue.
//   2. HANDOFF INHERITANCE. `boost` stays on the lock across a FIFO handoff, so whoever holds is
//      boosted by whoever waits — a handoff to a lower waiter over a higher one cannot reopen the
//      inversion. `PiCtl::nwait` counts blocked waiters; when it falls to 0 the boost resets.
//   3. REVERT is STRUCTURAL: releasing a lock removes its `PiCtl` from the holder's `held` set, so
//      the holder's `sched_prio` stops folding in that boost — no `Task` field to leak, no
//      resurrection possible. `boost` itself is cleared when the last waiter leaves (`nwait == 0`).
//
// EFFECT ON THE SCHEDULER. `sched_prio` = max(base, max over held locks of `boost`). A boosted holder
// is enqueued/decayed at the inherited level (`push`/`requeue`), dispatched publishing it
// (`current_prio`), relocated up in place if READY (`pi_relocate_scan`), and shielded from a mid wake
// if RUNNING (`pi_bump_running`) — all under the existing best-effort `current_prio` contract.
//
// KNOB-OFF: the entire block is `#[cfg(feature = "rtpi")]`; the `Task`/`Mutex` PI fields do not exist
// and `Mutex::lock` takes its original single-`wait()` path, so an unarmed build is byte-identical.

/// R1 / rtpi — cap on transitive-inheritance chain length, so a (buggy) lock cycle terminates rather
/// than spinning. A real holder chain is a handful deep; the sleeping `Mutex` backs a few kernel
/// structures (`Channel`, `RwLock`), so this is comfortably over any legitimate depth.
#[cfg(feature = "rtpi")]
const PI_CHAIN_MAX: u32 = 8;

/// R1 / rtpi — how many PI locks one task can hold at once with full PI semantics. An overflowed
/// lock (dropped from `held`) still receives direct donations, but the holder stops folding its
/// `boost` into `sched_prio` AND stops publishing its `owner_waits` uplink (`pi_held_set_waits`
/// iterates only `held`), so transitive propagation THROUGH the overflowed lock is severed too — a
/// documented cap, not merely lost self-aggregation. Sleeping mutexes nest shallowly here, so 4 is
/// comfortably over the real maximum.
#[cfg(feature = "rtpi")]
const PI_HELD_MAX: usize = 4;

/// R1 / rtpi — the per-lock PRIORITY-INHERITANCE control block embedded in every sleeping `Mutex`.
/// NON-GENERIC so a donor can walk a chain of it across different `Mutex<T>` types, and — the whole
/// point — LONG-LIVED: it lives inside a `'static` lock, so a donor holding a `*const PiCtl` never
/// dangles, unlike a `*mut Task` (which `run()` frees on exit). This is what makes the walk
/// reclamation-safe.
#[cfg(feature = "rtpi")]
pub(crate) struct PiCtl {
    /// Current holder's `Task` pointer as an IDENTITY TOKEN only (0 = free). NEVER dereferenced by a
    /// donor — only compared for equality (`pi_bump_running` / `pi_relocate_scan`). Comparing a stale
    /// or reused value is a `u64` compare, so a freed holder is at worst a benign wrong-target boost
    /// that decays one level per requeue (not a one-step snap-back), never a use-after-free.
    owner: AtomicU64,
    /// Max effective priority of tasks currently blocked on this lock, or 0 for none. The DONATION
    /// lives here, on the long-lived lock. A holder's `sched_prio` folds in the `boost` of every lock
    /// it holds. Reset to 0 when the last waiter leaves (`nwait == 0`).
    boost: AtomicU8,
    /// If the current owner is itself blocked on another PI lock, that lock's `PiCtl` address (the
    /// TRANSITIVE uplink); else 0. Maintained by the owner on its own CPU (set on block, cleared on
    /// wake/release) across every lock it holds.
    owner_waits: AtomicU64,
    /// Count of tasks currently blocked on this lock. Incremented before a waiter parks, decremented
    /// when it wakes with the permit; when it reaches 0 the boost is reset (so a stale-high boost
    /// cannot outlive the contention that raised it — the leak witness `active` returns to 0).
    nwait: AtomicU32,
}

#[cfg(feature = "rtpi")]
impl PiCtl {
    const fn new() -> Self {
        PiCtl {
            owner: AtomicU64::new(0),
            boost: AtomicU8::new(0),
            owner_waits: AtomicU64::new(0),
            nwait: AtomicU32::new(0),
        }
    }
    #[inline]
    fn addr(&self) -> u64 {
        self as *const PiCtl as u64
    }
}

/// R1 / rtpi — the current task on this CPU as a raw pointer, or null off a scheduled context (the
/// BSP/idle path). MUST be called with IF=0 (review B1): only under a masked section is
/// `cpu_index` + `SCHED[cpu].current` guaranteed to name the CALLER — at IF=1 a timer preempt plus a
/// cross-CPU steal between the two reads makes a task identify as a DIFFERENT task (freed-Task deref
/// via `sched_prio`, wrong-task `held` writes, asymmetric `nwait` accounting). Mirrors the invariant
/// `Semaphore::wait` relies on (it too reads `current` only after `interrupts::disable()`). Every
/// caller wraps its whole per-task PI bookkeeping in `without_interrupts`, capturing `me` inside.
#[cfg(feature = "rtpi")]
#[inline]
fn pi_current() -> *mut Task {
    debug_assert!(!x86_64::instructions::interrupts::are_enabled());
    let cpu = percpu::this_cpu().cpu_index as usize;
    SCHED[cpu].current.load(Ordering::Acquire) as *mut Task
}

/// R1 / rtpi — add `ctl` to a task's held-lock set (first empty slot). Overflow is dropped: the lock
/// is still boosted globally, this task just under-aggregates it (the `PI_HELD_MAX` cap). Own-CPU.
#[cfg(feature = "rtpi")]
#[inline]
fn pi_held_add(me: *mut Task, ctl: u64) {
    let held = unsafe { &(*me).held };
    for slot in held.iter() {
        if slot
            .compare_exchange(0, ctl, Ordering::AcqRel, Ordering::Relaxed)
            .is_ok()
        {
            return;
        }
    }
}

/// R1 / rtpi — remove `ctl` from a task's held-lock set (structural revert of the inheritance: the
/// task's `sched_prio` stops folding in that lock's boost). Own-CPU.
#[cfg(feature = "rtpi")]
#[inline]
fn pi_held_remove(me: *mut Task, ctl: u64) {
    let held = unsafe { &(*me).held };
    for slot in held.iter() {
        if slot
            .compare_exchange(ctl, 0, Ordering::AcqRel, Ordering::Relaxed)
            .is_ok()
        {
            return;
        }
    }
}

/// R1 / rtpi — publish (or clear) the TRANSITIVE uplink on every lock this task holds: while the task
/// is blocked on `wait_ctl`, each lock it holds records "my owner waits on `wait_ctl`", so a donor
/// walking one of those locks follows the chain onward. `wait_ctl == 0` clears it on wake. Own-CPU.
#[cfg(feature = "rtpi")]
#[inline]
fn pi_held_set_waits(me: *mut Task, wait_ctl: u64) {
    let held = unsafe { &(*me).held };
    for slot in held.iter() {
        let ctl = slot.load(Ordering::Relaxed);
        if ctl != 0 {
            // SAFETY: `ctl` is a `PiCtl` in a `'static` lock this task holds — live for this write.
            unsafe { (*(ctl as *const PiCtl)).owner_waits.store(wait_ctl, Ordering::Release) };
        }
    }
}

/// R1 / rtpi — reset a lock's boost to 0 once no task is blocked on it (`nwait == 0`), keeping the
/// `active` leak gauge honest: a lock carries `boost > 0` only while it actually has blocked waiters.
#[cfg(feature = "rtpi")]
#[inline]
fn pi_boost_reset(ctl: &PiCtl) {
    if ctl.boost.swap(0, Ordering::AcqRel) > 0 {
        crate::rtpi::note_boost_end();
    }
}

/// R1 / rtpi — DONATE `prio` down a chain of lock control blocks, starting at `ctl_addr` (a
/// `*const PiCtl`). Raises each lock's `boost` to at least `prio`, ACCELERATES that lock's current
/// holder by IDENTITY (bump-if-running / relocate-if-ready — never dereferencing the holder), and —
/// if the holder is itself blocked on another PI lock — follows `owner_waits` and repeats
/// (transitive), bounded by `PI_CHAIN_MAX`. A no-op once a lock already carries `>= prio` (the boost
/// already propagated).
///
/// RECLAMATION SAFETY: every pointer dereferenced here is a `PiCtl` inside a `'static` lock, never a
/// `Task`. The holder is reached only as an identity token (`owner`, compared for equality by the two
/// helpers, never dereferenced). So no load->use window can straddle a `Task` free: the exact
/// interleaving that was UB before (donor loads holder, holder exits+frees, donor derefs) cannot
/// occur because the donor never holds or derefs a `Task` pointer. The caller's IF may be 1, so the
/// run-queue-lock scan masks interrupts (the WEDGE-4 `<W1>` hazard, as `pick_cpu` does).
#[cfg(feature = "rtpi")]
fn pi_donate(mut ctl_addr: u64, prio: u8, mut depth: u32) {
    while ctl_addr != 0 && depth <= PI_CHAIN_MAX {
        // SAFETY: `ctl_addr` is a `PiCtl` inside a `'static` lock — always live.
        let ctl = unsafe { &*(ctl_addr as *const PiCtl) };
        let old = ctl.boost.fetch_max(prio, Ordering::AcqRel);
        if prio <= old {
            return; // this lock already carries a boost >= prio — the chain past here is done.
        }
        if old == 0 {
            crate::rtpi::note_boost_begin(); // 0 -> boosted: the `active` gauge counts this lock.
        }
        crate::rtpi::note_inherit(old, prio, depth);

        // Accelerate the CURRENT holder (identity only — never a `Task` deref). Both helpers no-op if
        // the holder isn't in the state they handle, so calling both is safe and needs no state read.
        let owner = ctl.owner.load(Ordering::Acquire);
        if owner != 0 {
            pi_bump_running(owner, prio);
            pi_relocate_scan(owner, prio);
        }

        // Transitive: if the holder is itself blocked on another PI lock, follow the uplink. Reading
        // `owner_waits` is a `PiCtl` load (safe); it names another `'static` lock's `PiCtl`.
        let next = ctl.owner_waits.load(Ordering::Acquire);
        if next == 0 {
            return;
        }
        ctl_addr = next;
        depth += 1;
    }
}

/// R1 / rtpi — if `owner` (an identity token) is the task currently RUNNING on some core, raise that
/// core's published `current_prio` to `prio` so a remote mid-priority wake declines to preempt the
/// boosted holder. Found by IDENTITY (`SCHED[c].current == owner`) — `owner` is COMPARED, never
/// dereferenced, so a stale/reused value at worst matches nothing (no-op) or a wrong task (a benign
/// one-shot bump that its next dispatch corrects). Pure atomic ops; no lock, no mask.
#[cfg(feature = "rtpi")]
#[inline]
fn pi_bump_running(owner: u64, prio: u8) {
    for c in 0..MAX_CPUS {
        if SCHED[c].current.load(Ordering::Acquire) == owner {
            SCHED[c].current_prio.fetch_max(prio, Ordering::AcqRel);
            return;
        }
    }
}

/// R1 / rtpi — find `owner` (an identity token) in whatever run queue it sits in and relocate it UP
/// to `prio`'s level. Scans by IDENTITY under each queue's own lock, one at a time, inside
/// `without_interrupts` (the caller's IF may be 1; holding a run-queue lock while preempted would
/// wedge that core's `run()` at IF=0 — the WEDGE-4 `<W1>` hazard). The match derefs the QUEUE's own
/// live `Box`, never `owner` (compared by address); a stale/reused `owner` at worst relocates a wrong
/// ready task one level, which its next requeue (`sched_prio` from ITS own held set) corrects — never
/// a use-after-free, never a persistent boost. Not-found = the task raced out of the queue; its held
/// locks' boosts re-level it on its next enqueue.
#[cfg(feature = "rtpi")]
#[inline]
fn pi_relocate_scan(owner: u64, prio: u8) {
    x86_64::instructions::interrupts::without_interrupts(|| {
        for c in 0..MAX_CPUS {
            if RUN_QUEUES[c].lock().pi_relocate(owner, prio as usize) {
                return;
            }
        }
    });
}

// ---------------------------------------------------------------------------------------------
// Mutex<T> — a sleeping mutual-exclusion lock (a binary semaphore guarding owned data)
// ---------------------------------------------------------------------------------------------

/// A sleeping mutex: `lock()` BLOCKS the calling task (it does not spin) until the lock is free,
/// then hands back exclusive access to the protected data through an RAII guard that unlocks on
/// drop. Built on `Semaphore` with a single permit, so it inherits the lost-wakeup-safe, cross-CPU
/// block/wake — and, unlike a spinlock, a task may safely hold it across preemption and yields.
///
/// Like `Semaphore`, a Mutex that tasks block on must be `'static` (the underlying semaphore hands
/// raw pointers to its internals across the context switch). Call `init()` once before use.
///
/// NOT re-entrant: a task that locks the same Mutex twice deadlocks (it blocks waiting on itself).
pub struct Mutex<T> {
    sem: Semaphore,
    data: UnsafeCell<T>,
    /// R1 / rtpi: the per-lock priority-inheritance control block (owner identity, inherited `boost`,
    /// transitive uplink, blocked-waiter count). Lives inside this `'static` lock, so a donor holding
    /// its address never dangles — the whole reason the walk is reclamation-safe. See [`PiCtl`].
    #[cfg(feature = "rtpi")]
    pi: PiCtl,
}

// SAFETY: the single semaphore permit guarantees at most one task holds the guard — hence at most
// one live `&mut T` — at a time, across all CPUs. `T: Send` because the data is accessed from
// whichever CPU currently holds the lock (which varies over time).
unsafe impl<T: Send> Sync for Mutex<T> {}
unsafe impl<T: Send> Send for Mutex<T> {}

impl<T> Mutex<T> {
    /// Construct an unlocked mutex (one permit). `const` so it can initialise a `static`.
    pub const fn new(value: T) -> Self {
        Mutex {
            sem: Semaphore::new(1),
            data: UnsafeCell::new(value),
            #[cfg(feature = "rtpi")]
            pi: PiCtl::new(),
        }
    }

    /// Reserve the underlying semaphore's waiter capacity. Call once on the BSP before use.
    pub fn init(&self) {
        self.sem.init();
    }

    /// Acquire the lock, blocking the current task until it is free. Returns a guard that unlocks
    /// on drop.
    ///
    /// MUST be called from a scheduled task. A guard may be issued ONLY when a real permit was
    /// taken — otherwise two callers could hold guards at once (aliased `&mut T` = UB). Off a
    /// scheduled task `wait()` cannot block and so does not acquire, so we panic rather than hand
    /// out an unbacked guard. (A sleeping mutex is meaningless off a scheduler context anyway — a
    /// boot-path caller that is not a task must not block.)
    #[cfg(not(feature = "rtpi"))]
    #[track_caller] pub fn lock(&self) -> MutexGuard<'_, T> {
        assert!(
            self.sem.wait(),
            "Mutex::lock() called off a scheduled task (a sleeping mutex needs a scheduler context)"
        );
        MutexGuard { mutex: self, _not_send: PhantomData }
    }

    /// R1 / rtpi — the priority-inheritance-aware acquire. Same contract and same guard as the
    /// knob-off `lock` above; the difference is entirely in what happens on CONTENTION:
    ///   * uncontested (`try_wait` takes the permit): record ownership, add this lock to our held set.
    ///   * contested (about to block): raise THIS lock's `boost` and donate down the holder chain
    ///     (`pi_donate`), publish the transitive uplink on the locks we hold, count ourselves in
    ///     `nwait`, then park in `sem.wait()`.
    ///   * on waking with the permit: uncount `nwait` (resetting `boost` if we were the last waiter),
    ///     clear the uplink, take ownership, and add this lock to our held set — from which our
    ///     `sched_prio` inherits whatever `boost` the remaining waiters still impose (handoff).
    /// The `sem.wait()`/permit semantics are IDENTICAL to the knob-off path; only the surrounding
    /// bookkeeping differs, so lost-wakeup safety is exactly as before.
    #[cfg(feature = "rtpi")]
    #[track_caller] pub fn lock(&self) -> MutexGuard<'_, T> {
        if self.sem.try_wait() {
            // Uncontested: took the permit without blocking. Record ownership; no inversion here.
            self.pi_acquire_uncontended();
            return MutexGuard { mutex: self, _not_send: PhantomData };
        }
        // Contested: we are going to block. Raise this lock's boost + donate down the holder chain
        // BEFORE parking so the holder out-ranks the mid-priority tasks and runs the section out.
        // `me` is captured under IF=0 inside `pi_on_block` and handed to `pi_acquire_after_block`,
        // so both sides of the park account the SAME task (review B1: symmetric `nwait`).
        let me = self.pi_on_block();
        assert!(
            self.sem.wait(),
            "Mutex::lock() called off a scheduled task (a sleeping mutex needs a scheduler context)"
        );
        // Woken with the permit: we are the new holder. Still the same task `me` — a park does not
        // change the caller's identity, only where/when it runs.
        self.pi_acquire_after_block(me);
        MutexGuard { mutex: self, _not_send: PhantomData }
    }

    /// R1 / rtpi — record ownership after an UNCONTESTED acquire (the `try_wait` fast path). Null
    /// `me` (an off-task boot-path caller taking a free permit — permitted, as in the knob-off path)
    /// just records the owner identity. The whole body runs masked (review B1): under IF=0 the
    /// `current` read names the caller, and the `held` write cannot hit a wrong task.
    ///
    /// The stale-`boost` reset is GATED on `nwait == 0` (review M2): a third task can snatch the
    /// permit here between a holder's `post` and a waiter's park — that waiter's donation is LIVE
    /// (it counted itself in `nwait` before donating), and unconditionally resetting would destroy
    /// it and reopen the inversion. Only a truly waiterless lock gets its residue cleared.
    #[cfg(feature = "rtpi")]
    #[inline]
    fn pi_acquire_uncontended(&self) {
        x86_64::instructions::interrupts::without_interrupts(|| {
            let me = pi_current();
            if self.pi.nwait.load(Ordering::Acquire) == 0 {
                // No waiters ⇒ no inherited floor. The load and the swap are not one atom
                // (verify-round M2 residual): a waiter can land in the gap — its fetch_add is
                // program-order before its donation, but nothing orders OUR load→swap window
                // against it. So take the swap's answer, then re-check: if a waiter appeared,
                // re-donate what the swap took. fetch_max re-pairs the gauge exactly as a fresh
                // donation would (begin only on 0→boost), so the begin/end ledger stays exact.
                let old = self.pi.boost.swap(0, Ordering::AcqRel);
                if old > 0 {
                    crate::rtpi::note_boost_end();
                    if self.pi.nwait.load(Ordering::Acquire) > 0
                        && self.pi.boost.fetch_max(old, Ordering::AcqRel) == 0
                    {
                        crate::rtpi::note_boost_begin();
                    }
                }
            }
            self.pi.owner.store(me as u64, Ordering::Release);
            if !me.is_null() {
                pi_held_add(me, self.pi.addr());
            }
        });
    }

    /// R1 / rtpi — before parking on a contended lock: count ourselves in `nwait`, publish the
    /// transitive uplink on the locks WE hold (so a donor to us walks onward), then raise this lock's
    /// `boost` to our effective priority and donate down the holder chain. Returns the captured `me`
    /// (null for an off-task caller, which cannot block anyway — the `sem.wait()` assert catches it,
    /// and `pi_acquire_after_block` skips the same bookkeeping on the same null).
    ///
    /// The bookkeeping runs masked (review B1): `me` is captured at IF=0 (so it IS the caller) and
    /// the `nwait`/uplink writes happen as that task. The donated priority is computed AFTER
    /// `pi_held_set_waits` publishes the uplink (review M3): a donor that arrives in the
    /// snapshot→publish window stops its walk at us without seeing the uplink, so re-reading
    /// `sched_prio` after publication folds that donor's boost into what WE forward down the chain —
    /// the transitive donation is never lost.
    #[cfg(feature = "rtpi")]
    #[inline]
    fn pi_on_block(&self) -> *mut Task {
        let (me, p) = x86_64::instructions::interrupts::without_interrupts(|| {
            let me = pi_current();
            if me.is_null() {
                return (me, 0u8);
            }
            // Publish "I (a holder of these locks) am now blocked on `self.pi`" so a transitive
            // donor to one of the locks I hold follows the chain to the lock I wait on.
            pi_held_set_waits(me, self.pi.addr());
            // AFTER the publish, and BEFORE the sched_prio read below (verify-round M3): the
            // locked RMW is a full fence, so the uplink stores above cannot sit in the store
            // buffer past the boost loads below — the SB interleaving where a donor misses the
            // uplink AND we miss its donation is closed. M2's ordering need (nwait visible
            // before our fetch_max donation in pi_donate) still holds: the donate is later.
            self.pi.nwait.fetch_add(1, Ordering::AcqRel);
            // Recompute AFTER the uplink is visible (review M3), so a donation that landed on our
            // held locks before publication is folded into the priority we donate onward.
            (me, sched_prio(unsafe { &*me }))
        });
        if !me.is_null() {
            // Boost THIS lock and its holder chain. Outside the mask: `pi_donate` touches only
            // `'static` `PiCtl`s (never `me`) and masks its own run-queue scans.
            pi_donate(self.pi.addr(), p, 1);
        }
        me
    }

    /// R1 / rtpi — after waking with the permit: uncount `nwait` (resetting `boost` to 0 if we were
    /// the last blocked waiter, so a stale boost never outlives its contention), clear our transitive
    /// uplink, take ownership, and add this lock to our held set. Handoff inheritance is then
    /// AUTOMATIC: `sched_prio` folds in whatever `boost` the still-blocked waiters keep on this lock.
    ///
    /// `me` is the SAME pointer `pi_on_block` captured (review B1): the null check runs BEFORE the
    /// `nwait.fetch_sub`, so a caller that never incremented (null `me`) never decrements — no `u32`
    /// wrap, last-waiter detection stays exact. The per-task writes and the `current_prio` publish
    /// run masked with a FRESH `cpu_index` read, so the store hits the CPU we are actually on.
    #[cfg(feature = "rtpi")]
    #[inline]
    fn pi_acquire_after_block(&self, me: *mut Task) {
        if me.is_null() {
            // Never counted in `nwait` (pi_on_block skipped it on the same null) — do not decrement.
            self.pi.owner.store(0, Ordering::Release);
            return;
        }
        x86_64::instructions::interrupts::without_interrupts(|| {
            // We are no longer a blocked waiter. If we were the last, drop the lock's boost.
            if self.pi.nwait.fetch_sub(1, Ordering::AcqRel) <= 1 {
                pi_boost_reset(&self.pi);
            }
            unsafe {
                pi_held_set_waits(me, 0); // we no longer wait on anything — clear our uplink
                self.pi.owner.store(me as u64, Ordering::Release);
                pi_held_add(me, self.pi.addr());
                // Publish our (possibly inherited) effective priority so a mid wake declines to
                // preempt us. IF=0 ⇒ `cpu` is the core running `me` right now.
                let cpu = percpu::this_cpu().cpu_index as usize;
                if cpu < MAX_CPUS {
                    SCHED[cpu].current_prio.store(sched_prio(&*me), Ordering::Release);
                }
            }
        });
    }

    /// R1 / rtpi — the release-side bookkeeping, run just BEFORE the permit is posted (from the guard
    /// `Drop`, and from `Condvar::wait`, which `forget`s the guard and posts raw). Clears ownership
    /// and removes this lock from the holder's held set — a STRUCTURAL revert: the holder's
    /// `sched_prio` simply stops folding in this lock's `boost`, so there is no `Task` field to leak
    /// and no resurrection is possible.
    /// The whole body runs masked (review B1): `me` is captured at IF=0 so the `held` removal hits
    /// the RELEASING task (a preempt+steal between an unmasked `cpu_index` read and the `current`
    /// read would strip a held slot from — and republish the priority of — a different task), and the
    /// fresh `cpu_index` read inside the mask makes the `current_prio` store same-CPU by construction.
    #[cfg(feature = "rtpi")]
    #[inline]
    fn pi_release(&self) {
        x86_64::instructions::interrupts::without_interrupts(|| {
            let me = pi_current();
            self.pi.owner.store(0, Ordering::Release);
            if me.is_null() {
                return;
            }
            unsafe {
                pi_held_remove(me, self.pi.addr());
                // Republish our now-current effective priority (this lock's boost no longer counts).
                // IF=0 ⇒ `cpu` is the core running `me` right now, so this is a same-CPU write.
                let cpu = percpu::this_cpu().cpu_index as usize;
                if cpu < MAX_CPUS {
                    SCHED[cpu].current_prio.store(sched_prio(&*me), Ordering::Release);
                }
            }
        });
    }
}

/// RAII guard returned by `Mutex::lock`: dereferences to the protected data and releases the lock
/// (`sem.post()`) when dropped.
pub struct MutexGuard<'a, T> {
    mutex: &'a Mutex<T>,
    /// Make the guard `!Send`: the lock is owned by the task that took it, so a held guard must not
    /// be moved to another task/CPU (which would unlock from the wrong context).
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
        // R1 / rtpi: revert any inherited priority (and clear ownership) BEFORE handing off the
        // permit, so the woken next holder observes a consistent lock. `#[cfg]`-gated (not a shim
        // call) so a knob-off build carries none of the PI symbols and stays bit-identical.
        #[cfg(feature = "rtpi")]
        self.mutex.pi_release();
        self.mutex.sem.post();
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
/// no deadline, so a `notify` is its SOLE wake source and a missed notify is a permanent hang, not
/// a one-tick latency blip. That raises the stakes on the lost-wakeup proof below; it is the same
/// lock-handoff that makes `Semaphore` safe.
///
/// MUST be `'static` (e.g. a `static CV`): like `Semaphore`, `wait()` hands raw pointers to
/// `waiters`/`locked` to the scheduler to be dereferenced after the context switch, so the Condvar
/// must outlive every task that can block on it. Call `init()` once on the BSP before use.
///
/// Lost-wakeup safety (Mesa semantics). A correct notifier changes the predicate under the mutex,
/// then notifies. `wait()` acquires the condvar's `locked` BEFORE releasing the mutex, and keeps it
/// held — handed off to the scheduler, released only after the blocked Box is enqueued — across the
/// switch. A notifier must take `locked` to pop a waiter, so it cannot run a notify between the
/// mutex-release and the enqueue; it always observes the waiter. This is exactly `Semaphore`'s
/// lock-handoff with the protected resource (the mutex) released explicitly inside the handoff.
pub struct Condvar {
    /// Raw spinlock guarding `waiters`. Acquire on lock, Release on unlock. Same role as
    /// `Semaphore::locked`; there is no count (notifications are not stored).
    locked: AtomicBool,
    /// FIFO waiter list; touched only under `locked`. Pre-reserved to `capacity` by `init()` /
    /// `init_with_capacity()` so the scheduler's park-side `push_back` never reallocates under the
    /// held lock.
    waiters: UnsafeCell<VecDeque<Box<Task>>>,
    /// Per-instance waiter-list reservation (the number `wait()` asserts the queue never reaches).
    /// Defaults to `WAIT_CAPACITY`; `init_with_capacity(n)` raises it so a `>WAIT_CAPACITY`-reader
    /// `RwLock` is possible (see `RwLock::init_with_reader_capacity`). Set ONCE at init before any
    /// task can block, then only read — `Relaxed` suffices.
    capacity: AtomicUsize,
}

// SAFETY: every access to `waiters` is serialized by `locked`; the park-side push happens while the
// blocker's lock is still held (released by the scheduler after the push), establishing
// happens-before with the next notify — identical to `Semaphore`.
unsafe impl Sync for Condvar {}

impl Condvar {
    /// Construct an empty condition variable with the default `WAIT_CAPACITY` waiter reservation.
    /// `const` so it can initialise a `static`. Behaviour is unchanged from before the capacity
    /// parameter existed — `new()` + `init()` still reserves exactly `WAIT_CAPACITY`.
    pub const fn new() -> Self {
        Condvar {
            locked: AtomicBool::new(false),
            waiters: UnsafeCell::new(VecDeque::new()),
            capacity: AtomicUsize::new(WAIT_CAPACITY),
        }
    }

    /// Reserve the default `WAIT_CAPACITY` waiter slots so the scheduler's park-side push never
    /// reallocates under the held lock. Call once on the BSP before any task can block on this condvar.
    pub fn init(&self) {
        self.init_with_capacity(WAIT_CAPACITY);
    }

    /// Reserve `capacity` waiter slots (in place of the default `WAIT_CAPACITY`) and record that
    /// reservation so `wait()`'s alloc-free-park assert tracks THIS instance's real ceiling. Lifts the
    /// 32-waiter cap for a condvar that must hold more blocked tasks — e.g. the reader queue of a
    /// `>WAIT_CAPACITY`-reader `RwLock`. Call once on the BSP before any task can block. `capacity`
    /// MUST be `>= WAIT_CAPACITY` is NOT required, but it must be `>= 1` and large enough for the peak
    /// simultaneous blocked population, or `wait()` will assert.
    pub fn init_with_capacity(&self, capacity: usize) {
        debug_assert!(capacity >= 1, "Condvar capacity must be >= 1");
        self.capacity.store(capacity, Ordering::Relaxed);
        self.lock_raw();
        unsafe { (*self.waiters.get()).reserve(capacity) };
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
    /// notified, re-acquire the mutex and return a fresh guard. MUST be called from a scheduled
    /// task holding `guard`. Spurious wakeups are allowed — the caller must re-test its predicate.
    ///
    /// The lettered step order below is load-bearing for lost-wakeup safety and the lock-ordering
    /// invariant; do not reorder it (see the type doc and the module header).
    #[track_caller] pub fn wait<'a, T>(&self, guard: MutexGuard<'a, T>) -> MutexGuard<'a, T> {
        // (a) Mask interrupts for the whole critical section; remember the caller's IF to restore.
        let was_enabled = x86_64::instructions::interrupts::are_enabled();
        x86_64::instructions::interrupts::disable(); yieldsite::note(); // PREEMPTOFFARMSLEEPCHECKYIELDSITE (zenbook-ledger Z107): the caller's Location into this core's YIELD_AT, masked, before the switch. LINE-NEUTRAL

        // (b) Must be on a scheduled task. Assert BEFORE consuming the guard: were we to forget the
        //     guard first and then panic, the mutex would be permanently locked — the explicit
        //     release in (h) never runs, and the guard's Drop is already gone.
        let cpu = percpu::this_cpu().cpu_index as usize;
        let raw = SCHED[cpu].current.load(Ordering::Acquire) as *mut Task;
        assert!(
            !raw.is_null(),
            "Condvar::wait() called off a scheduled task (needs a scheduler context)"
        );

        // (c) Extract the mutex and DISARM the guard's Drop. `forget` is the deliberate dual of the
        //     explicit `mutex.sem.post()` in (h): exactly one release per acquire, mirroring the
        //     mutex's single-permit invariant.
        let mutex = guard.mutex;
        core::mem::forget(guard);

        // (d) Acquire the condvar lock BEFORE releasing the mutex — closing the lost-wakeup window.
        //     A notifier that flips the predicate after our release still cannot notify an empty
        //     queue, because notify needs this lock, which we now hold across the switch.
        self.lock_raw();

        // (e) Prove the park-side push stays allocation-free: the lock is held continuously through
        //     the switch, so this length cannot change before park_blocked pushes.
        assert!(
            unsafe { (*self.waiters.get()).len() } < self.capacity.load(Ordering::Relaxed),
            "Condvar waiter overflow (raise this condvar's init_with_capacity)"
        );

        unsafe {
            // (f) Block, and (g) install the PARK_WAITQ hand-off onto THIS condvar's queue + lock.
            (*raw).state.store(STATE_BLOCKED, Ordering::Release);
            SCHED[cpu].park_waiters.store(self.waiters.get() as u64, Ordering::Relaxed);
            SCHED[cpu].park_lock.store(&self.locked as *const AtomicBool as u64, Ordering::Relaxed);
            SCHED[cpu].park_kind.store(PARK_WAITQ, Ordering::Relaxed);

            // (h) Release the user mutex while still holding the condvar lock. This RAW
            //     `Semaphore::post`, called with IF=0, sees `was_enabled == false` and does NOT
            //     re-enable interrupts — preserving "every switch-away is IF=0" into (j). It is the
            //     one sanctioned post-under-another-primitive-lock (cv.locked -> mutex.sem.locked);
            //     see the module header.
            // R1 / rtpi: this `forget`+raw-post is the ONE mutex release that bypasses the guard
            // `Drop`, so the PI revert must run here too or the boost/ownership would leak across a
            // condvar wait. Atomics only (no UART), safe under the condvar lock. `#[cfg]`-gated so a
            // knob-off build stays bit-identical.
            #[cfg(feature = "rtpi")]
            mutex.pi_release();
            mutex.sem.post();
            debug_assert!(
                !x86_64::instructions::interrupts::are_enabled(),
                "Condvar::wait must switch with interrupts disabled"
            );

            // (j) Switch to the scheduler; park_blocked(PARK_WAITQ) pushes our Box into
            //     self.waiters and releases self.locked LAST (the lock-handoff).
            switch_context(
                &raw mut (*raw).ctx_rsp,
                SCHED[cpu].scheduler_rsp.load(Ordering::Acquire),
            );
        }

        // Resumed (IF=0, carried) by a notify that moved us back to our pinned run queue; the
        // condvar lock was already released by the scheduler that parked us. Restore the caller's
        // IF, then re-acquire the mutex and return a fresh guard. We restore IF ourselves rather
        // than leaning on the inner `lock()`: its `Semaphore::wait` snapshots the CURRENT IF — the
        // carried 0, not the caller's original — so it alone would strand the task interrupts-off.
        // The re-acquire may legitimately block again on a contended mutex via the mutex's own
        // disjoint PARK_WAITQ handoff; the task stays CPU-pinned throughout, so rebuilding the
        // `!Send` guard on the same CPU upholds its unlock-from-owner-context intent.
        if was_enabled {
            x86_64::instructions::interrupts::enable();
        }
        mutex.lock()
    }

    /// Wake one waiter if any; a no-op if none are waiting (the notification is NOT stored — the
    /// defining difference from `Semaphore::post`). May be called from any context (a task, an
    /// interrupt handler, or the boot path). `make_ready` is called only AFTER releasing the condvar
    /// lock, so the lock
    /// is never nested over a run-queue lock.
    pub fn notify_one(&self) {
        let was_enabled = x86_64::instructions::interrupts::are_enabled();
        x86_64::instructions::interrupts::disable();
        self.lock_raw();
        let waiter = unsafe { (*self.waiters.get()).pop_front() };
        self.unlock_raw();
        if let Some(task) = waiter {
            make_ready(task);
        }
        if was_enabled {
            x86_64::instructions::interrupts::enable();
        }
    }

    /// Wake EVERY currently-queued waiter. Drains one waiter per lock acquisition and calls
    /// `make_ready` outside the lock (the `Semaphore::post` discipline), so the condvar lock is
    /// never held across a run-queue lock. May be called from any context. A waiter that arrives
    /// mid-drain may also be woken — harmless under Mesa semantics (the caller re-tests its
    /// predicate); a correct notifier holds the mutex across the notify, so in practice no new
    /// waiter arrives during the drain, and each iteration removes exactly one Box (no livelock).
    pub fn notify_all(&self) {
        let was_enabled = x86_64::instructions::interrupts::are_enabled();
        x86_64::instructions::interrupts::disable();
        loop {
            self.lock_raw();
            let waiter = unsafe { (*self.waiters.get()).pop_front() };
            self.unlock_raw();
            match waiter {
                Some(task) => make_ready(task),
                None => break,
            }
        }
        if was_enabled {
            x86_64::instructions::interrupts::enable();
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Channel<T> — a bounded blocking channel, composed from a Mutex + two Semaphores
// ---------------------------------------------------------------------------------------------

/// A fixed-capacity blocking channel (the classic slots/items bounded buffer). `send` blocks while
/// full, `recv` blocks while empty; both can cross-CPU-wake the other side. Multiple producers and
/// multiple consumers are safe — the semaphores and the buffer mutex serialise all of them — though
/// the demo only drives one of each. Demonstrates that the scheduler's `Mutex` and `Semaphore`
/// compose into higher-level concurrency without new unsafe:
/// `slots` counts free slots (send waits on it), `items` counts buffered values (recv waits on it),
/// and a `Mutex` serialises the buffer itself. Each `wait()` corresponds to a real produced/consumed
/// item, so the buffer push/pop is never starved or raced (standard bounded-buffer invariant).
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

    /// Reserve the underlying primitives' waiter capacity. Call once on the BSP, from the boot path,
    /// BEFORE any task can block on the channel — which since SCHED-X86 means before the BSP itself
    /// enters `run_bsp`. (Does not lock the buffer: `Mutex::lock` requires a scheduler context, and
    /// the boot path is not one.)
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

    /// Non-blocking `recv`: take a buffered value if one is already there, else `None`.
    ///
    /// SCHED-X86 DRAIN: this exists so a consumer can empty a burst before doing expensive
    /// per-batch work. The x86 render task presents ONE frame per drained burst, which is the
    /// semantic the dismantled BSP loop had — it drained every queued event and then presented
    /// once. Presenting per event instead is the exact regression main.rs documents as having
    /// bitten before ("at native resolution that flush is slow, so processing a single event per
    /// loop made input lag badly — the cursor never caught up; typed text appeared seconds late").
    /// A 2880x1800 present is ~50 ms; a fast typist or one trackpad sweep queues dozens of events.
    ///
    /// Unlike `recv` this never parks, so it is safe to call where blocking would be wrong — but it
    /// still takes the buffer mutex, so it must run on a scheduled task like the rest of the type.
    /// `try_wait` takes a permit only when it succeeds, so the `items`/`slots` accounting is
    /// identical to `recv`'s on the `Some` path and untouched on the `None` path.
    pub fn try_recv(&self) -> Option<T> {
        if !self.items.try_wait() {
            return None;
        }
        // Same invariant as `recv`: an `items` permit means a value was pushed before its `post`.
        let value = self.buffer.lock().pop_front().expect("channel buffer empty after items.try_wait");
        self.slots.post();
        Some(value)
    }

    /// Non-blocking `send`: take a free slot if one is available RIGHT NOW, else hand the value back.
    ///
    /// INPUT-UNGATE: this exists because `send`'s block is not backpressure when the consumer can
    /// DIE. `GUI_CHANNEL_X86` has exactly one consumer — the x86 render task — and boot 16 proved a
    /// consumer can be lost outright: core 1 parked inside a non-returning MMIO store at 83.8 s, the
    /// render task went with it, and nothing was ever going to drain the channel again. The producer,
    /// `x86_input_service`, filled all 64 slots and then parked in `send` FOREVER. It therefore
    /// stopped draining `pal::EVENT_QUEUE` too, and the machine's whole input path died behind a
    /// compositor it has no business depending on — `[deadman] hq=25` pinned, unmoving, for the last
    /// 497 seconds of the boot.
    ///
    /// A producer that must keep serving something else (here: the event ring, whose drain is what
    /// keeps the USB pump's decode from backing up) cannot afford an unbounded park on a peer it does
    /// not control the liveness of. So it asks instead of committing, and decides what to do with the
    /// refusal itself — which is a decision only the caller can make correctly, because it is a
    /// question about the VALUE (a coalescable delta, a keystroke that must survive, a heartbeat that
    /// may be dropped) and not about the channel.
    ///
    /// `Err(value)` hands the value straight back rather than dropping it: a `try_send` that consumed
    /// its argument on failure would make silent loss the DEFAULT and force every caller to opt out
    /// of it. The refusal is lossless by type.
    ///
    /// Like `try_recv` this never parks, so it is safe where blocking would be wrong — but it still
    /// takes the buffer mutex, so it must run on a scheduled task like the rest of the type.
    /// `try_wait` takes a permit only when it succeeds, so the `slots`/`items` accounting is
    /// identical to `send`'s on the `Ok` path and untouched on the `Err` path.
    pub fn try_send(&self, value: T) -> Result<(), T> {
        if !self.slots.try_wait() {
            return Err(value);
        }
        self.buffer.lock().push_back(value); // mutex held only across the push (never across a wait)
        self.items.post();
        Ok(())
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
/// starved by readers. This is NOT strict per-writer FIFO, though — a writer woken from `writer_ok`
/// can be leapfrogged by another writer that barges in (takes the just-freed lock before the woken
/// one re-acquires `inner`, sending it back to the queue tail), so an individual writer's progress
/// is guaranteed only against a FINITE writer population, not an unbounded barging stream. On the
/// reader side the cost is heavier: **reader starvation is UNBOUNDED** under sustained write load —
/// a reader blocked on the condvar is `STATE_BLOCKED`, off every run queue, so it accrues NO
/// priority-aging credit (the `AGE_TICKS` anti-starvation mechanism bounds only run-queue waiting,
/// not condvar blocking). Do not use this lock where readers must make progress against a continuous
/// writer stream.
///
/// MUST be `'static` (or Arc-kept-alive) like its parts; call `init()` once on the BSP before use.
///
/// PRECONDITION (load-bearing): at most a condvar's reserved capacity of tasks may be simultaneously
/// blocked on the reader condvar — or on the writer condvar — of a single `RwLock`. The underlying
/// `Condvar` asserts its waiter list never reaches that reservation and PANICS otherwise. Unlike the
/// other primitives (whose waiter counts are naturally bounded by producer/consumer/holder count), an
/// `RwLock`'s reader queue is unbounded BY DESIGN, so a caller MUST bound its concurrent-reader
/// population. With `init()` both queues reserve the default `WAIT_CAPACITY` (32); a lock needing >32
/// simultaneously-blocked readers is constructed by reserving the reader queue for more via
/// `init_with_reader_capacity(n)` (the writer queue stays at the default).
///
/// NOT REENTRANT. A task must hold AT MOST ONE guard (read or write) on a given `RwLock` at a time,
/// and must never call `read()`/`write()` while already holding a guard on it. All four re-entries
/// DEADLOCK PERMANENTLY (the condvars have no timer backstop — a never-coming notify sleeps forever):
///   * read-then-read — the 2nd `read()` yields to a queued writer that waits for `readers == 0`,
///     which the 1st guard prevents. DANGEROUS: this deadlocks ONLY when a writer also happens to be
///     waiting, so it passes tests and then hangs in production.
///   * read-then-write — `write()` waits for `readers == 0`, but the caller is that reader.
///   * write-then-read — `read()` blocks on `writer == true`, which the caller holds.
///   * write-then-write — the 2nd `write()` blocks on `writer == true`.
pub struct RwLock<T> {
    inner: Mutex<RwState>,
    /// Parks readers waiting out a writer; woken (all at once) when the lock clears with no writer
    /// queued.
    readers_ok: Condvar,
    /// Parks writers waiting out readers/a writer; woken one-at-a-time on each release (FIFO within
    /// the condvar queue, though a barging writer may still grab the freed lock first).
    writer_ok: Condvar,
    data: UnsafeCell<T>,
}

// SAFETY: `&T` is handed to MULTIPLE readers on different CPUs at once, so `T: Sync` is REQUIRED
// (this is the key difference from `Mutex<T>`, which needs only `T: Send` because it hands out one
// `&mut T`); a writer's `&mut T` is the data's sole accessor but migrates across CPUs over time, so
// `T: Send`. The `(readers > 0) XOR writer` invariant under `inner` guarantees no `&mut T` aliases.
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

    /// Reserve all three sub-primitives' waiter capacity at the default `WAIT_CAPACITY` (32). Call
    /// once on the BSP before use. Behaviour is unchanged from before the capacity parameter existed.
    pub fn init(&self) {
        self.inner.init();
        self.readers_ok.init();
        self.writer_ok.init();
    }

    /// Like `init`, but reserve the READER condvar for up to `readers` simultaneously-blocked readers
    /// instead of the default 32 — the way to build a `>WAIT_CAPACITY`-reader `RwLock` (the reader
    /// queue is unbounded by design; the writer queue stays at the default, bounded by the writer
    /// population). Call once on the BSP before use. The inner mutex keeps the default reservation:
    /// tasks pass through it only transiently (they end up blocked on a condvar, not the mutex), and
    /// CPU-pinning serialises per-core contenders, so at most ~one-per-CPU ever parks on it at once.
    pub fn init_with_reader_capacity(&self, readers: usize) {
        self.inner.init();
        self.readers_ok.init_with_capacity(readers);
        self.writer_ok.init();
    }

    /// Acquire a shared read lock, blocking until no writer holds OR is waiting (writer-preference).
    /// Returns an RAII guard giving `&T`; releases on drop. MUST be called from a scheduled task (it
    /// may block). NOT reentrant (see the type docs).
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

/// Shared-read RAII guard from `RwLock::read`. `Deref`s to `&T`; on drop, decrements the reader
/// count and (when it reaches zero) hands the lock to a waiting writer.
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
        // is momentarily contended — sound because the dropping task is a normal scheduled task; but
        // it means a guard must be dropped only from a scheduled task (interrupts on, no spinlock
        // held), the same contexts where `read()`/`write()` may be called.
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
/// the writer flag and wakes the next writer (FIFO) or, if none waits, all parked readers.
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
            self.lock.writer_ok.notify_one(); // FIFO hand-off to the next writer (writer-preference)
        } else {
            self.lock.readers_ok.notify_all(); // no writer waiting: release every parked reader
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Preemption hook (called from the timer interrupt) — the single involuntary switch site
// ---------------------------------------------------------------------------------------------

/// Called from the local-APIC timer handler on EVERY tick, on every CPU, AFTER the EOI. Decrements
/// the running task's quantum and, when it expires (or a reschedule was requested), preempts: the
/// task is marked ready and control switches to this CPU's scheduler. Runs in interrupt context
/// with IF=0; the task's own `iretq` (much later, when it is rescheduled) restores its IF=1.
///
/// No-op unless scheduling is active AND a task is actually running on this CPU — so it does nothing
/// during the pre-scheduler smoke test, nothing on a core still parked in `wait_and_run`, and nothing
/// on the BSP before it reaches `run_bsp` (after which core 0 is preempted like any other core).
pub fn timer_preempt() {
    if !SCHED_ACTIVE.load(Ordering::Acquire) {
        return;
    }
    let cpu = percpu::this_cpu().cpu_index as usize;
    let raw = SCHED[cpu].current.load(Ordering::Acquire) as *mut Task;
    if raw.is_null() {
        crate::hidstall::wait_tick_idle(cpu); return; // scheduler/idle context, or a CPU that is not dispatching yet. F39HIDWHONOTICK (B1180): the hid pump core's idle tick while its pass is overdue reads `who=?idle` (hidstall.rs tail). LINE-NEUTRAL fold, code first
    }

    // Tick down the quantum; arm the reschedule signal when it runs out.
    hid_wait_tick(cpu, raw); let remaining = SCHED[cpu].quantum.load(Ordering::Relaxed); // F39HIDPLACESVC (B1109) HID-WAIT-WHO: the hid pump core's own tick votes the task it interrupted (body at the file tail). LINE-NEUTRAL fold, code first
    if remaining > 0 {
        SCHED[cpu].quantum.store(remaining - 1, Ordering::Relaxed);
    }
    if remaining <= 1 {
        SCHED[cpu].need_resched.store(true, Ordering::Relaxed);
    }
    if !SCHED[cpu].need_resched.load(Ordering::Relaxed) || preemptoff::defer(cpu) { // NVMEPREEMPTOFF (zenbook-ledger Z52): a preempt that is DUE while this CPU holds the preempt-off count is deferred (need_resched stays set; the first tick after enable switches). LINE-NEUTRAL fold, code first
        return;
    }

    // Preempt. We are already IF=0 (interrupt gate) and hold no lock — but the task we are about
    // to switch AWAY from may hold one. WEDGE-4 `<W1>`: if it is inside an unmasked run-queue
    // critical section, this switch is the wedge candidate's trigger, named on the wire.
    #[cfg(feature = "wedge2")]
    wedge4::note_preempt_in_rq(cpu);
    unsafe {
        (*raw).state.store(STATE_READY, Ordering::Release);
        switch_context(&raw mut (*raw).ctx_rsp, SCHED[cpu].scheduler_rsp.load(Ordering::Acquire));
    }
    // Resumed (IF=0, carried). Falls back into the timer handler, which `iretq`s the task.
}

// ---------------------------------------------------------------------------------------------
// Per-CPU scheduler loop
// ---------------------------------------------------------------------------------------------

/// AP entry into scheduling. Waits until the BSP turns scheduling on (after SMP verification),
/// then runs the per-CPU scheduler loop forever. Called from `ap_entry` in place of the old idle
/// `hlt_loop`. Interrupts are already enabled by the caller, so the periodic timer wakes the
/// `hlt` below to re-check the release flag.
pub fn wait_and_run() -> ! {
    while !SCHED_GO.load(Ordering::Acquire) {
        x86_64::instructions::hlt();
    }
    run()
}

/// SCHED-X86 — the BSP's entry into the scheduler, after it finishes its one-time boot duties
/// (framebuffer bring-up, PCI/xHCI publish, service-task spawn). Mirrors the APs'
/// `wait_and_run`→`run`, minus the `SCHED_GO` wait: the BSP is the core that SET `SCHED_GO` in
/// `enable()`, so scheduling is already live by the time it calls this. Never returns; it replaces
/// the inline GUI/shell loop the x86 BSP used to fall into at the end of `kernel_main`.
///
/// `cpu` is the caller's own logical index, taken as a parameter for signature parity with the
/// aarch64 twin and CHECKED against the per-CPU block rather than used — x86's `run()` derives the
/// index itself from `percpu::this_cpu()`, so a mismatch would mean the caller's model of which core
/// it is on is wrong, which is worth failing loudly on.
///
/// Why this is safe — the "the BSP is never scheduled" invariants, re-audited against the x86
/// evidence rather than inherited from the aarch64 doc:
///
///   * **GDT / TSS / IST / IDT / percpu / SYSCALL MSRs.** The BSP goes through the SAME `init_cpu`
///     an AP does: `arch::init()` calls `gdt::init()` (which is exactly `init_cpu(0)` — a full
///     per-CPU TSS with its four IST stacks), `interrupts::init_idt()`, `percpu::init_cpu(0, ..)`
///     and `syscall::init()`, all long before `kernel_main` reaches its GUI handoff. So the two
///     things `run()` writes per dispatch — `gdt::set_privilege_stack0(cpu, ktop)` and
///     `percpu::set_syscall_kernel_rsp(ktop)` — address a real TSS and a real per-CPU block on core
///     0, not the null state an unbrought-up core would have.
///
///   * **APIC routing.** There is nothing to re-route. x86 has no interrupt distributor to
///     reconfigure and no routed input line: keyboard/pointer arrive as USB HID through the xHCI
///     MSI-X path, not a per-core SPI. All local-APIC setup is per-core and already done (`apic::init`
///     on the BSP, and on each AP in `ap_entry`); the only globally-scoped acts are `apic::calibrate`
///     and `report_tick_rate`, both BSP-only and both complete before this call. The BSP running
///     scheduled tasks adds no interrupt-controller state at all.
///
///   * **The global ms-clock keeps advancing.** This is the one that would bite silently, so it was
///     checked by reading the handler rather than by analogy. `interrupts::timer_interrupt_handler`
///     runs, in this order: `percpu::note_tick()` (the per-core tick), then the `cpu_index == 0`
///     arm that does `APIC_TICKS.fetch_add(1, ..)` — core 0 is the SOLE advancer of the counter
///     behind `arch::ticks()` / `arch::ms()` — then `apic::eoi()`, and only THEN
///     `sched::timer_preempt()`. Both clocks are banked and the EOI is issued BEFORE any preemption
///     can switch core 0 away, so the system's wall clock advances whether or not a task is running
///     here. The residual hazard is NOT this function's: a COOPERATIVE ring-3 task (`spawn_user`,
///     whose `INITIAL_RFLAGS` carries IF=0) placed on core 0 would mask the timer for its lifetime
///     and freeze the global clock. Kernel tasks are safe (`task_trampoline` enables interrupts on
///     entry) and the live shell paths are safe (`run_user_image` / `spawn_user_image_bg` both use
///     `spawn_user_preemptible`, IF=1). The rule, written down: never place a COOPERATIVE ring-3
///     task on core 0.
///
///   * **Placement (SMPBAL-X86 — this bullet is the one the arc rewrote).** It used to read
///     "placement can never surprise us, because x86 tasks do not migrate": there was no `CPU_AUTO`
///     and no steal predicate, `make_ready` enqueued on `task.cpu` unconditionally, and core 0 ran
///     only what was explicitly pinned to it — which is to say it idled, and no imbalance anywhere
///     could ever heal. Both halves now exist. `run()` calls `mark_online(cpu)` before its first pop
///     (the x86 twin of the `mark_online` aarch64 does here), so from this call on core 0 is a
///     `CPU_AUTO` placement candidate and a steal thief/victim like any other.
///
///     The residual hazard named two bullets up is unchanged and is now ENCODED rather than merely
///     documented: a COOPERATIVE (IF=0) ring-3 task must never reach core 0, because it would mask
///     the timer for its lifetime and freeze the global ms-clock. `pick_cpu` excludes core 0 for that
///     task class at placement and `RunQueue::steal_one` excludes it again at migration — two sites,
///     because a steal is a placement decision `pick_cpu` never sees. Kernel tasks are safe
///     (`task_trampoline` enables interrupts on entry) and the live shell paths are safe
///     (`run_user_image` / `spawn_user_image_bg` both use `spawn_user_preemptible`, IF=1).
///
///   * **The `c0:0/0` meter reading heals, and that is a display change, not load moving.**
///     `CPU_BUSY[0]`/`CPU_IDLE[0]` are frozen at (0,0) today because core 0 never enters this loop;
///     from here it folds a busy or idle span every pass, so `meter_cpu_ticks(0)` starts reporting.
///     Do not read the meter coming alive as evidence that work was rebalanced onto core 0.
///
///   * **`sibling_online_cpu` changes behaviour, by design.** It probes `SCHED[c].scheduler_rsp != 0`
///     as "is this core dispatching". Core 0 publishes that word on its first `switch_context` from
///     this loop, so WINX-7 `SYS_THREAD_SPAWN` sibling placement may now answer 0. That is correct —
///     core 0 really is dispatching now — and it is the whole point: the same predicate is what
///     `bg_place_cpu` relies on being true of the caller.
pub fn run_bsp(cpu: usize) -> ! {
    let this = percpu::this_cpu().cpu_index as usize;
    assert_eq!(cpu, this, "run_bsp: caller named cpu {} but is running on cpu {}", cpu, this);
    // SCHED-X86 witness — the falsifiable moment. On the metal capture this line is what separates
    // "the BSP reached the handoff" from "the BSP is dispatching": everything after it is scheduler
    // work, and its absence with the spawn line present means the handoff block ran but `run()` was
    // never entered.
    crate::bootlog_println!(":: SCHED-X86: BSP entered run loop cpu={} ::", cpu);
    // SCHEDLOAD-X86 ANTI-WITNESS, and the only instant on the whole boot at which it can be taken.
    // Core 0 has not yet folded a single span — it is one statement away from `run()` — while the APs
    // have been dispatching since the scheduler was enabled. So this line MUST read `c0=--` with at
    // least one other core carrying a percent. If it reads `c0=0%` the accounting is fabricating a
    // measurement for a core it has never measured, and every "idle core" this arc reports downstream
    // is worthless; if it reads `c0=--` and so does everything else, the APs are not being accounted
    // either. Cheap enough to be unconditional (one line, once per boot) and it is the assertion the
    // survey's Arc-0 anti-witness names.
    super::stackguard::boot_line(); emit_load_witness("-prejoin"); // SMALLFIX M6: `[stack] guards armed tasks=<n> page=4096`, once
    run()
}

/// The per-CPU scheduler/idle loop. Runs on the CPU's original stack, which becomes its
/// "scheduler context". Never returns. Pops a task, switches into it, and — when it switches back
/// (yield / preempt / exit) — requeues or frees it, then repeats; idles in an atomic `sti; hlt`
/// when the queue is empty.
/// VUGPAUSE-2/x86: milliseconds between two runs of the input-wait backstop. The global timebase is
/// 1 kHz (`apic::ticks()` is ms), so 256 is ~4 wake/poll/re-park cycles per second for an idle app.
/// Far below what a load meter can resolve, and far inside any liveness bound measured in polls: the
/// app keeps its old "I am still polling" contract with the watchdogs while costing effectively nothing.
const INPUT_WAIT_BACKSTOP_MS: u64 = 256;

/// VUGPAUSE-2/x86: the ms at which the next backstop pass is due. GLOBAL rather than per-CPU, and
/// claimed by CAS, so the cadence is ONE pass per period across the whole machine and not one per core
/// — six cores each waking every parked app would be six times the work for exactly the same effect.
static INPUT_WAIT_BACKSTOP_DUE: AtomicU64 = AtomicU64::new(0);

/// VUGPAUSE-2/x86: run the input-wait backstop if its period has elapsed. Called from the scheduler
/// loop top. A loser of the CAS simply skips; it does not spin or retry.
///
/// `apic::ticks()` advances from the BSP's timer IRQ, so this is a load of an atomic that barely moves
/// before the APIC heartbeat is armed. Nothing is lost there — nothing can be parked in
/// `SYS_INPUT_WAIT` before ring 3 exists.
#[inline]
fn input_wait_backstop() {
    let now = apic::ticks();
    let due = INPUT_WAIT_BACKSTOP_DUE.load(Ordering::Relaxed);
    if now < due {
        return;
    }
    if INPUT_WAIT_BACKSTOP_DUE
        .compare_exchange(
            due,
            now.wrapping_add(INPUT_WAIT_BACKSTOP_MS),
            Ordering::AcqRel,
            Ordering::Relaxed,
        )
        .is_err()
    {
        return;
    }
    crate::arch::x86_64::syscall::user_input_wake_backstop();
}

// ── SMPBAL-X86: WORK STEALING ───────────────────────────────────────────────────────────────────
//
// Placement (`CPU_AUTO`) is a one-shot guess made at spawn; this is the correction. An idle core —
// one whose own ready queue came up empty — pulls ONE steal-eligible task off the most-loaded
// dispatching core instead of going straight to `hlt`, so backlog drains onto idle silicon rather
// than queueing behind a saturated core.
//
// Protocol, race-free against the existing per-core run-queue spinlocks:
//   1. VICTIM SELECT (advisory peek): scan dispatching cores != self for the deepest queue at or
//      above `STEAL_MIN_DEPTH`, taking and releasing each core's lock one at a time.
//   2. STEAL, under the VICTIM's lock ONLY: re-read the depth (it may have drained since the peek)
//      and, if still at the floor, `steal_one()`. The lock is released before this core's own queue
//      is touched, so exactly ONE run-queue lock is held at a time — no lock ordering, no deadlock.
//   3. RE-HOME (we exclusively own the popped Box): `task.cpu = cpu`, then push locally. A later wake
//      through `make_ready` now delivers the task to its new home.
//
// WHY THIS IS SOUND ON x86, stated because it is the arch-specific half:
//   * There is no per-task hardware state to strand. VUGSPREAD/review F3 corrects the reason given
//     for the FP half, which was false as written ("no FPU/XSAVE context exists anywhere in this
//     kernel"): x87/MMX is ring-3-REACHABLE on this machine — CR0.EM/TS are 0 out of INIT and the
//     U2.5 first-entry scrub twenty lines into `user_task_trampoline` exists precisely because a
//     ring-3 program can leave live mantissa bits in the FP file. The correct statement is narrower
//     and survives that: **x87 is not per-TASK state in this scheduler at all.** Nothing here saves,
//     restores, or attributes the FP file to a task, migrated or not — a ring-3 task that dirties it
//     already loses that state to the next task on its OWN core, and a migration is not a new
//     hazard, only the same one on a different core. What makes the omission tolerable rather than a
//     latent bug is a CONVENTION, not an enforcement: the userspace targets are built `+soft-float`,
//     so no program in the tree keeps a value there across a preemption. **A future ring-3 program
//     compiled with hardware FP would need per-task save/restore — and would need it with or without
//     stealing.** The kernel's own `+soft-float` is what makes the scrub safe at CPL 0; it is not
//     what makes ring 3 safe. There is no FS base, and GS
//     base is pure per-core state — a migrated task reading the new core's per-CPU block is correct.
//   * Everything else per-task is re-derived at the single dispatch site: CR3, TSS.RSP0 and the
//     SYSCALL kernel rsp are all installed there from the incoming `Task`, covering first entry and
//     resume alike.
//   * The four `debug_assert!((*raw).cpu as usize == cpu)` invariants are PRESERVED, not exempted,
//     because step 3 re-homes before the push.
//   * `SLEEPERS` is NOT touched, deliberately. A sleep deadline is in the parking core's local APIC
//     tick domain and is not portable; a sleeping task is not in a run queue, so it is not reachable
//     from here. Do not "helpfully" migrate sleepers.
//   * The TLB obligation migration creates — x86 has no shootdown IPI and `slot_cr3(s)` is a fixed
//     address reused by every tenant of a slot — is discharged by the address-space generation, see
//     `AS_GEN` in `memory.rs` and the dispatch site below. That fix is not separable from this one.

/// SMPBAL-X86: minimum victim queue depth to steal from. `2` leaves the last ready task at its home
/// core (a core with one task is not "loaded"), which is what stops two idle cores ping-ponging a
/// lone task between them.
///
/// PARITY §6.6c LIFTED THE VALUE, not the meaning: it now re-exports `sched_spread::STEAL_MIN_DEPTH`
/// so the Pi's `try_steal` and this one cannot drift. Nothing about x86's behaviour changes here.
const STEAL_MIN_DEPTH: usize = crate::sched_spread::STEAL_MIN_DEPTH;

// ── VUGSPREAD: THE FLOOR WAS COUNTING THE WRONG POPULATION ──────────────────────────────────────
//
// `STEAL_MIN_DEPTH`'s justification above — "a core with one task is not loaded" — is a true
// sentence attached to the wrong quantity. A run queue holds only READY tasks; the task a core is
// EXECUTING lives in `SCHED[cpu].current`, not in `levels`. So a floor of 2 ON THE QUEUE means a
// core needs THREE runnable tasks before an idle core will judge it loaded, and the packing this arc
// was opened on — a vug's parent and one of its workers time-sharing one core with two cores at 0 %
// — sits at queue depth ONE. It was not missed by the corrector; it was BELOW the corrector's floor
// by construction, which is why Boot AS reads `steal=1/4574483`: one migration in four and a half
// million idle passes, over ten minutes, on a visibly lopsided machine.
//
// The floor is therefore asked of the VICTIM rather than read off a constant:
//   * a victim that is RUNNING something carries that task PLUS its queue, so depth 1 already means
//     two runnable tasks and an idle core should take one;
//   * a victim at `PRIO_IDLE` is between tasks and is about to dispatch the very task we would take.
//     Stealing its only ready task is exactly how two idle cores start ping-ponging one task — the
//     hazard the constant was reaching for — so that case keeps the floor of 2, unchanged.
//
// This does not widen the steal in the direction that hurt aarch64. The rate is still bounded by the
// idle-pass rate at one task per pass, the thief still must have nothing of its own, and the pin
// contract is untouched. What changes is only WHICH victims are visible: cores that are genuinely
// running one task while another waits behind it.

/// VUGSPREAD: the ready-queue depth at which an idle core may take one of `victim`'s tasks. See the
/// block above.
///
/// Best-effort by design: `current_prio` may be a tick stale. Being wrong costs at most one extra
/// migration — the thief re-homes the Box it exclusively owns and the task runs there — and can
/// never lose or duplicate a task, because the decision is re-taken under the victim's own lock.
///
/// Called from the LOCK site. `try_steal`'s peek loop INLINES this rule rather than calling it, so
/// that the `current_prio` load it needs for the floor is the same one review F15's `PACK_SEEN`
/// observation reads — one load answering both questions instead of two loads that could disagree
/// with each other within a single iteration. Keep the two in step if either changes.
///
/// PARITY §6.6c: the RULE now lives in `sched_spread::steal_floor` and is shared with aarch64; what
/// stays here is the arch-bound half — reading whether THIS arch's victim is running something.
#[inline]
fn steal_floor(victim: usize) -> usize {
    let running = SCHED[victim].current_prio.load(Ordering::Acquire) != PRIO_IDLE;
    crate::sched_spread::steal_floor(running)
}

// ── VUGSPREAD: WHY A STEAL DID NOT HAPPEN ───────────────────────────────────────────────────────
//
// `steal=M/P` says how often the corrector ran and how rarely it moved anything. It does NOT say
// why, and on Boot AS the two readings that matter — "there was nothing to take" and "there was
// something to take and the rules forbade it" — are indistinguishable in it. They are opposite
// diagnoses: the first refutes the placement hypothesis outright, the second convicts a specific
// rule. So every declined attempt now names its reason, and the reasons are DISJOINT:
//
// | counter | meaning | which mechanism it fingerprints |
// | --- | --- | --- |
// | `t` [`STEAL_D_THIEF`] | the thief is the SERVICE core (the deadlock rule; the render core was dropped from this exclusion by the 2026-08-19 no-reservation ruling) | neither — an expected refusal |
// | `e` [`STEAL_D_EMPTY`] | no other dispatching core held ANY ready task | the machine really was unpacked |
// | `f` [`STEAL_D_FLOOR`] | ready tasks existed, none reached its victim's floor | the floor (fixed above) |
// | `p` [`STEAL_D_PINNED`] | a victim qualified, every ready task on it was pinned, cooperative-excluded, or COOLING | the pin contract / VUGSPREAD-COOL |
// | `d` [`STEAL_D_DRAIN`] | the victim drained between the peek and the lock | benign raciness |
// | `i` [`STEAL_D_IDLEFLOOR`] | the victim held work but had gone IDLE, raising its own floor | the idle-floor ping-pong guard (Review F10) |
//
// VUGSPREAD-COOL folds into `p` on purpose: a task passed over only because it migrated within
// `STEAL_COOLDOWN_MS` leaves `steal_one` empty-handed exactly as a pinned one does, so the pass-level
// tally cannot separate them and the conservation law stays intact. The per-task SKIP is counted
// separately by [`STEAL_COOL_SKIP`] (`cool=` on `[spread]`), which is the reading that DOES distinguish
// "refused a re-steal" from "nothing was stealable" — and the term whose rise, against a flat `remig`,
// is this brake working.
//
// The arithmetic is checkable ON THE WIRE, which is what stops the set from quietly losing a case:
// `e + f + p + d + i + moves == passes` (`i` = `STEAL_D_IDLEFLOOR`, the Review-F10 idle-floor path,
// emitted as `i:` on the `decl=` line — see below), and `t` sits outside `passes` because
// `STEAL_PASSES` is bumped after the thief exclusion. A capture where those do not add up means a
// path was added without a counter, and the witness is lying rather than merely incomplete.
/// Review F10 — `d` was ONE counter covering two different events, which contradicted the
/// disjointness the table claims. A victim whose queue is EMPTY when the lock is taken drained under
/// a race (benign, and says nothing about policy); a victim holding `0 < len < floor` did NOT drain
/// — it went IDLE between the peek and the lock, raising its own floor from 1 to 2. The second is
/// **the new idle-floor guard firing**, i.e. this arc's own ping-pong brake doing its job, and
/// reading it as a race would hide exactly the mechanism a reviewer would want to audit.
static STEAL_D_THIEF: AtomicU64 = AtomicU64::new(0);
static STEAL_D_EMPTY: AtomicU64 = AtomicU64::new(0);
static STEAL_D_FLOOR: AtomicU64 = AtomicU64::new(0);
static STEAL_D_PINNED: AtomicU64 = AtomicU64::new(0);
/// The victim's queue was EMPTY under the lock — a true drain, a benign race.
static STEAL_D_DRAIN: AtomicU64 = AtomicU64::new(0);
/// The victim still held work but had gone IDLE, raising its floor to `STEAL_MIN_DEPTH`. The guard.
static STEAL_D_IDLEFLOOR: AtomicU64 = AtomicU64::new(0);

// ── VUGSPREAD: WHICH REPAIR DID THE WORK ────────────────────────────────────────────────────────
//
// Review F16. Three repairs landed together, and "the fleet spread out" attributes to none of them.
// Two of the three are separable by a counter, and both counters are read at the moment of a move —
// the only instant at which the question has an answer:
//
//   * `STEAL_M_DEPTH1` — moves taken from a victim whose ready queue held exactly ONE task. That is
//     precisely the population the old constant floor of 2 excluded, so this counts moves that could
//     not have happened before `steal_floor`.
//   * `STEAL_M_HINT` — moves of a task whose core came from a ring-3 placement hint
//     ([`Task::hint_placed`]). That is precisely the population the old pin contract froze, so this
//     counts moves that could not have happened before the `spawn_user_thread` change.
//
// They are independent, not exclusive: a vug worker packed behind its parent scores BOTH, which is
// the honest answer — that move needed both repairs and neither alone would have produced it. The
// third repair (`sibling_online_cpu`) is a PLACEMENT change and leaves no trace in the steal path at
// all; it is read off `[spread] rqp=` at launch (workers landing on distinct low-load cores) and off
// `SCHEDPLACE-X86`, never off these.
static STEAL_M_DEPTH1: AtomicU64 = AtomicU64::new(0);
static STEAL_M_HINT: AtomicU64 = AtomicU64::new(0);

/// VUGSPREAD (review F15) — idle passes on which at least one OTHER dispatching core was PACKED
/// (running a task with at least one more ready behind it).
///
/// The `[spread]` census samples every ~5 s from the render service. Packing that forms and clears
/// between two samples is invisible to it, so a refutation read off `pack=0` alone would be reading
/// a sampling artefact as a fact. This is the high-rate companion: it is evaluated on every steal
/// pass — millions per capture — inside the peek loop that already holds the depth, so it costs one
/// comparison and no extra lock. `packseen/passes` is a duty cycle, and a `pack=0` census standing
/// beside a `packseen` near zero is a REAL refutation, where `pack=0` alone is only a quiet sample.
static PACK_SEEN: AtomicU64 = AtomicU64::new(0);

/// VUGSPREAD (review F7) — dispatches that took `switch_cr3_if_needed`'s reload, i.e. installed a
/// DIFFERENT address space than the one this core was standing on. Distinct from [`CR3_RELOADS`],
/// which counts only the generation-behind revalidation arm.
///
/// This is the price tag on a migration, and it exists so the revert criterion in `scheduler.md` can
/// be a number instead of an adjective: on this hardware nothing kernel-mapped carries `PTE_GLOBAL`
/// and firmware leaves CR4.PGE clear, so every one of these is a WHOLE-TLB flush. Note it is NOT a
/// migration counter — an ordinary two-program alternation on one core takes this arm constantly —
/// so read its DELTA against the `steal=` delta over the same interval, never its absolute value.
static CR3_SWITCHES: AtomicU64 = AtomicU64::new(0);

/// VUGSPREAD: steals whose task had ALREADY migrated at least once (`Task::migrations > 0`). The
/// churn term. A balancing fleet drives `STEAL_MOVES` up a handful of times and leaves this at or
/// near zero; a thrashing one drives the two up together. Without it, "moves went up" is not
/// evidence of anything.
static STEAL_REMIGS: AtomicU64 = AtomicU64::new(0);

// ── VUGSPREAD-COOL: THE RUNNING-VICTIM PING-PONG BRAKE ──────────────────────────────────────────
//
// `steal_floor` lowered the RUNNING victim's floor to 1 so an idle core takes one task off a core
// that is running one and queueing another. That is the correct one-shot on an UNDER-loaded board
// (a vug parent time-sharing with idle cores). On a SATURATED board it is a churn engine, and Boot C
// measured exactly that: `remig=750397/750418` — 99.997% of steals were RE-migrations of the same
// handful of vugs — driving `cr3sw=14073209` whole-TLB flushes, while six cores already sat at 99%.
// Stealing cannot improve an all-busy board; every one of those moves was work thrown away, and it
// smeared each vug's compose across a rotating set of cores (the uneven `[wcpar]`/pulse reading).
//
// The mechanism the VUGSPREAD idle-floor guard does NOT reach: a vug BLOCKS briefly inside
// `SYS_WIN_PRESENT`, its home core's queue empties, that core steals a neighbour, the vug unblocks
// and re-queues home — now home is over-subscribed and a third idle core steals it back. The guard
// covers an IDLE victim; here the victim is RUNNING (floor 1) and the churn is driven by THIEVES
// going transiently idle. The brake is therefore per-TASK recency, not per-victim depth: a task
// stolen less than `STEAL_COOLDOWN_MS` ago is left where it is, so it runs at least a few quanta on
// its new home before another core may take it. The FIRST steal of any task is never delayed
// (`migrate_ms == 0`), so genuine spreading is untouched; only the immediate re-steal is refused,
// which is the ping-pong and nothing else. A settled fleet reaches one-vug-per-core and STAYS there,
// so a later vug CLOSE frees exactly one core with nothing left to steal — the survivors keep their
// homes instead of being re-grabbed, which is the close-spike's scheduler half.
//
// GR27 Boot B (gr27-bootA/ttyUSB0.log, six-vug storm) measured the FLAT 16 ms window failing the
// settlement promise above: `remig=92162` of `moves=92184` (99.98% re-migrations, ~540/s sustained),
// `cool=` climbing LINEARLY 25 920 → 631 339 (~3.3k refused re-steals per second), while `[spread]`
// held `pack=4-5` WITH `spare=1-2` for ~170 s — the exact machine-wide defect the census doc names.
// A flat window cannot settle this ping-pong; it only stretches its period. Every task exits the
// window with its history erased — as stealable as a never-moved one — so the fleet replays the same
// re-steal cycle at a 16 ms cadence forever, and "cool climbing while remig stays flat" (the old
// health reading) turns out to be satisfiable by a brake that refuses six re-steals and then serves
// the seventh, endlessly.
//
// The brake therefore ESCALATES PER TASK: the window is
// `STEAL_COOLDOWN_MS << min(Task::steal_esc, STEAL_COOLDOWN_ESC_CAP)` — 32, 64, 128, 256, 256… ms
// for the 1st, 2nd, 3rd, 4th, 5th+ re-steal ([`steal_cooldown_ms`]). A task that keeps getting
// re-stolen earns an exponentially longer residency on each new home until, at 256 ms (~256 quanta),
// the wake/block cadence that drives the ping-pong can no longer outrun the window and the task
// simply stays. The FIRST steal is still free (`migrate_ms == 0` clears the test before the window
// is even computed), so genuine spreading is untouched, exactly as before.
//
// ── SPREADSETTLE (2026-08-19 boot-4 capture): THE ESCALATION SATURATED AND NEVER LET GO ──────────
//
// The paragraph that used to stand here decided the decay question the other way — "`migrations` is
// deliberately NEVER reset, because the gate is RECENCY-based and `migrate_ms` older than the capped
// 256 ms window clears it no matter how large the count". That argument is sound about STRANDING and
// wrong about COST, and boot-4 measured the difference. Because `migrations` is a LIFETIME tally
// that only climbs, every task that survives four re-steals is parked at the terminal window
// FOREVER, so the corrector must re-pay a quarter-second refusal storm for every single move it
// makes. Measured over 350 s: `remig/moves = 100 %`, `cool` climbing 6 600–11 500/s, `pack >= 1`
// WITH `spare >= 1` in every sample, and ~184 k whole-TLB flushes per 5 s bought with it. The
// window did not terminate the cycle; it set the cycle's period, and then had no gear left.
//
// TWO changes, and they answer two different halves of that.
//
//   1. THE LADDER DECAYS. Policy moves off `Task::migrations` (which keeps counting, for the
//      witness) and onto `Task::steal_esc`, which goes up one per migration and DOWN one per full
//      cooldown window served sitting still ([`decayed_esc`]). This is not a retreat from the
//      never-reset argument — it is the same argument applied to the right quantity. What must not
//      be erased is evidence of RECENT churn, and a task that ping-pongs is by construction
//      re-stolen INSIDE its window, so it serves no window and decays not at all. What is erased is
//      history a task has demonstrably stopped exhibiting: half a second sitting still walks a
//      level-4 task back to level 0. The old wake-side-reset objection still holds and is still
//      honoured — block → wake → push is not a served window and decays nothing, because decay is
//      keyed on `migrate_ms` residency, not on queue events.
//
//   2. A SUSTAINED-IDLE THIEF IS NOT A PING-PONG THIEF. Decay alone cannot collapse `cool`: in a
//      limit cycle whose period IS the window, one level decayed and one level earned cancel, and
//      the ladder sits at its equilibrium — which is the correct behaviour for the ladder and the
//      wrong outcome for the machine, because the refusals in between are the 11 500/s. The term
//      that ends them is the one this file's own `[spread]` reading table already prescribed:
//      "let a depth-1 steal through when the thief has been idle for more than one pass". A thief
//      that has been CONTINUOUSLY empty for at least `STEAL_COOL_BYPASS_MS` bypasses the cooldown
//      against a victim that is genuinely packed (running, with ready work behind it). The brake's
//      premise is a thief that went idle for a few hundred microseconds while a vug sat in
//      `SYS_WIN_PRESENT`; a core that has held nothing for a whole base window is not that thief,
//      and the imbalance it is looking at is real. See [`SchedCpu::idle_since_ms`] and
//      [`STEAL_COOL_BYPASS_MS`]. Rate-bounded by construction: a bypass steal makes the thief
//      non-idle, so it must re-earn the whole window before it may bypass again — at most one
//      cooldown-overriding move per idle core per 16 ms, against the ~540/s boot-4 measured.
//
// The base stays bench-tuned to a handful of scheduling quanta (the calibrated tick is 1 kHz): long
// enough to break the ~0.5 ms re-steal cadence Boot C measured, short enough that a one-time
// post-close rebalance is delayed imperceptibly. It is deliberately NOT a rate cap on the renderer —
// the vug still presents unbounded; only the SCHEDULER's re-placement of its task is damped.
/// PARITY §6.6c: value and escalation both LIFTED to `sched_spread`, which is where the Pi reads
/// them from. The Boot B/C evidence for the shape stays written up here, where it was measured.
const STEAL_COOLDOWN_MS: u64 = crate::sched_spread::STEAL_COOLDOWN_MS;

/// VUGSPREAD-COOL: escalation cap for [`steal_cooldown_ms`] — `16 << 4 = 256` ms is the terminal
/// window. Chosen so the worst case stays imperceptible (a quarter-second residency floor, paid only
/// by a task already re-stolen four times) while being far beyond the wake/block cadence that drives
/// the ping-pong (~0.5–16 ms), so escalation terminates the cycle rather than stretching it.
#[allow(dead_code)] // the arithmetic moved to `sched_spread`; kept as the documented name of the cap
const STEAL_COOLDOWN_ESC_CAP: u32 = crate::sched_spread::STEAL_COOLDOWN_ESC_CAP;

/// SPREADSETTLE: how long a thief core must have been CONTINUOUSLY empty before it may take a task
/// that is still inside its cooldown window. One BASE window — the shortest residency the brake ever
/// demands of any task — so the threshold is not a new number, it is the existing one read from the
/// thief's side. A core that has out-waited the smallest promise the brake makes is definitionally
/// not the sub-millisecond `SYS_WIN_PRESENT` blip the brake was built to refuse.
///
/// TUNING NOTE (trunk sync): this and [`STEAL_COOLDOWN_MS`] are bench-priced against the 8-core rMBP.
/// The pi track's spreadtune leg carries its own numbers; both are to be re-priced together at the
/// next merge to `main` rather than assumed portable.
const STEAL_COOL_BYPASS_MS: u64 = STEAL_COOLDOWN_MS;

/// VUGSPREAD-COOL: the per-task ESCALATING cooldown window — how long a task at escalation level
/// `esc` ([`Task::steal_esc`]) must sit on its current home before `steal_one` may take it again.
/// See the doc block on [`STEAL_COOLDOWN_MS`] for the Boot B evidence that a flat window merely
/// stretches the ping-pong, and for the SPREADSETTLE evidence that an undecaying one merely
/// saturates.
///
/// SYNC-FOLD: the x86 caller passes the DECAYING [`Task::steal_esc`] (see `steal_esc_decay`), the
/// aarch64 caller passes a never-decaying `migrations` count. The shared `sched_spread` arithmetic
/// is `min(arg, CAP)` either way, so the ladder is identical; only the argument's provenance differs.
///
/// PARITY §6.6c: delegates to `sched_spread::steal_cooldown_ms` — one definition, both arches.
#[inline]
fn steal_cooldown_ms(esc: u32) -> u64 {
    crate::sched_spread::steal_cooldown_ms(esc)
}

/// SPREADSETTLE: the escalation level a task at `esc` has DECAYED to after sitting still on one home
/// for `resident_ms` — one level shed per full window served, walking the ladder down and consuming
/// the residency as it goes (256 ms buys the step off level 4, a further 128 ms the step off 3, …).
/// A level-4 task is back at 0 after 496 ms of stillness, and back at 4 after four fresh re-steals.
///
/// Read this as "how much of the escalation has this task PAID OFF", not as a timer: the ladder is
/// the same ladder in both directions, so the level a task holds always means the same thing —
/// roughly, the cadence at which it has recently been moved.
///
/// TWO properties worth stating because both are load-bearing.
///
/// It CANNOT change the cooldown test's answer, which is why the test does not call it. The walk's
/// first step requires `resident_ms >= steal_cooldown_ms(esc)` — the exact negation of the test — so
/// a task the test finds COOLING has decayed nothing by definition, and a task that has decayed at
/// all was already stealable. Decay is therefore purely an input to the NEXT window this task earns,
/// evaluated once, on the steal path, where the thief already owns the Box.
///
/// It TERMINATES in at most `STEAL_COOLDOWN_ESC_CAP` iterations, because `Task::steal_esc` is
/// clamped to the cap on write and every iteration sheds exactly one level. That bound is why this
/// walk is affordable at all — the same computation over the unclamped lifetime `migrations` tally
/// would have been O(resident_ms / 16), thousands of iterations on a long-lived task.
#[inline]
fn decayed_esc(esc: u32, resident_ms: u64) -> u32 {
    let mut lvl = esc.min(STEAL_COOLDOWN_ESC_CAP);
    let mut left = resident_ms;
    while lvl > 0 {
        let w = steal_cooldown_ms(lvl);
        if left < w {
            break;
        }
        left -= w;
        lvl -= 1;
    }
    lvl
}

/// SPREADSETTLE: escalation LEVELS shed by [`decayed_esc`] across all migrations, machine-wide
/// (`dcy=` on `[spread]`). The falsifier for the decay half: a capture whose `dcy` stays at 0 while
/// `remig` climbs is a fleet whose tasks are re-stolen strictly inside their windows — the ladder is
/// at equilibrium and the decay is doing nothing, so any improvement measured came from the bypass
/// alone. `dcy` climbing with `remig` flat is the settle this arc is for.
static STEAL_ESC_DECAYED: AtomicU64 = AtomicU64::new(0);

/// SPREADSETTLE: steals that took a task INSIDE its cooldown window because the thief had been
/// continuously idle for at least [`STEAL_COOL_BYPASS_MS`] and the victim was genuinely packed
/// (`byp=` on `[spread]`). Counts moves, not attempts.
///
/// Judge it against `cool=`, not on its own. The intended reading post-fix is `byp` small and
/// FLAT after the settle transient with `cool` flat beside it — the bypass fired a handful of times,
/// cleared the packing, and then had nothing to correct. `byp` climbing steadily is the bypass
/// itself becoming the ping-pong, and the revert criterion: it means 16 ms of continuous idleness is
/// not separating a correcting thief from a blip on this hardware, and the threshold, not the
/// mechanism, is what to raise.
static STEAL_COOL_BYPASS: AtomicU64 = AtomicU64::new(0);

/// VUGSPREAD-COOL: per-task steal candidates SKIPPED because they migrated within their ESCALATED
/// window (`steal_cooldown_ms`, GR27 — 16ms doubling per re-steal to a 256ms cap). Boot B proved the
/// old health reading backwards: a flat brake reads cool= CLIMBING (3.3k/s) while remig ALSO climbs
/// (~540/s) — refusing and serving the same ping-pong. A healthy post-escalation capture reads
/// cool= NEAR-FLAT after the settle transient, with remig/moves collapsed toward zero.
///
/// SPREADSETTLE: boot-4 then showed that reading is still not sufficient ALONE — escalation-with-
/// saturation reads cool= climbing at 6.6–11.5k/s, which is the same shape as a brake doing its job
/// and a brake stuck refusing the same corrective move forever. This counter is therefore no longer
/// read on its own: score it against [`STEAL_COOL_BYPASS`] (`byp`) and [`STEAL_ESC_DECAYED`]
/// (`dcy`), which say whether the refusals were ever overridden and whether any task ever paid its
/// escalation off. See [`emit_spread_witness`]'s reading table.
/// A side counter like `STEAL_REMIGS`, outside the `e+f+p+d+i+moves == passes` invariant (a cooled
/// task that leaves `steal_one` empty-handed still lands on `p`/[`STEAL_D_PINNED`], whose doc now names
/// this case); this counts the per-task SKIPS inside the walk, which that pass-level tally cannot see.
static STEAL_COOL_SKIP: AtomicU64 = AtomicU64::new(0);

/// SMPBAL-X86: rate limit for the per-steal witness — the first `STEAL_LOG_MAX` migrations are named
/// on the wire, then it goes quiet. The cumulative `steal=` field on the `[schedx86] load` line keeps
/// counting after that, so the log stays bounded without the measurement stopping.
const STEAL_LOG_MAX: u32 = 24;
static STEAL_LOG_COUNT: AtomicU32 = AtomicU32::new(0);

/// SMPBAL-X86: total tasks MOVED by stealing, machine-wide.
static STEAL_MOVES: AtomicU64 = AtomicU64::new(0);

/// SMPBAL-X86: total idle passes that RAN the steal attempt, machine-wide. Reported alongside
/// `STEAL_MOVES` because the ratio is the falsifier: a steal count climbing at DISPATCH rate rather
/// than at idle-pass rate is churn, not balance (aarch64's own lesson, paid for over three arcs). A
/// fleet in balance shows moves ≪ passes and moves going flat while passes keep climbing.
static STEAL_PASSES: AtomicU64 = AtomicU64::new(0);

/// SMPBAL-X86: cumulative `(moves, passes)` for the load witness. Introspection only.
fn steal_counters() -> (u64, u64) {
    (STEAL_MOVES.load(Ordering::Relaxed), STEAL_PASSES.load(Ordering::Relaxed))
}

/// SMPBAL-X86: dispatches that took the UNCONDITIONAL CR3 reload arm — i.e. this core's `cr3_gen` was
/// behind `memory::as_gen()` and its TLB had to be re-validated. Bumped on the RARE arm only, so the
/// common no-mutation dispatch pays one relaxed load and nothing else.
///
/// This exists because the CR3-generation fix is otherwise INVISIBLE. It has no failure mode a
/// witness could catch after the fact — a stale-TLB cross-tenant read is silent by construction —
/// so the only falsifiable thing about it is whether it FIRES. Reported against the live generation:
/// `asgen=<gen>/<reloads>`. A generation climbing with window activity while reloads stays at 0 means
/// the dispatch site is not consulting it and the whole mechanism is dead.
static CR3_RELOADS: AtomicU64 = AtomicU64::new(0);

/// SMPBAL-X86: an idle `cpu` (its own ready queue came up empty) tries to steal ONE eligible task
/// from the most-loaded dispatching core. Returns `true` if a task landed on this core's queue — the
/// caller then loops back to the top of `run()` and dispatches it rather than halting.
///
/// Called from `run()`'s empty-queue arm with IF ALREADY 0 (the loop top masked), which is the
/// run-queue lock contract; no extra masking is needed and none is taken. At most one run-queue lock
/// is held at any instant.
///
/// ONE core does not steal: the SERVICE core. That is a DEADLOCK rule (`x86_usb_pump` holds the raw
/// `XHCI_CONTROLLER` spinlock there; a co-located preemptible task that also takes it can preempt the
/// holder and spin forever — the rule `smp::xhci_worker_cpu` DECLINES rather than break). It is still
/// a valid VICTIM: anything steal-eligible sitting on it is precisely what should be drained away.
/// The tier relaxation `pick_cpu` does has no analogue here and needs none — refusing to steal always
/// leaves the task where it already runs correctly.
///
/// NO-RESERVATION (Peter, 2026-08-19: "THERE IS NO RESERVING CORES"). The render core USED to be
/// excluded here too, as "the panel's latency budget". The bench refuted it: across a six-vug sitting
/// c1 sat at 0–5 % while every other core ran 64–82 %, and the composite work the budget was meant to
/// cover actually runs on the presenting task's core. The machine was holding 12.5 % of itself idle
/// for a budget that was never spent, so the render core is now an ordinary member of the dispatch
/// pool — it steals, it is placed onto, it is stolen from. The render SERVICE task is untouched: it
/// blocks in `GUI_CHANNEL` recv and costs the core nothing while it does.
fn try_steal(cpu: usize) -> bool {
    // DEADLOCK RULE, NOT A RESERVATION — this exclusion survives the no-reservation ruling because it
    // prevents the `XHCI_CONTROLLER` preempt-the-holder wedge above, not because it holds capacity in
    // reserve for anyone. It must never be cited as precedent for reserving a core.
    if crate::arch::smp::service_cpu() == Some(cpu) {
        STEAL_D_THIEF.fetch_add(1, Ordering::Relaxed);
        return false;
    }
    STEAL_PASSES.fetch_add(1, Ordering::Relaxed);

    // 1. PEEK for the deepest OTHER dispatching queue at or above the floor. Each depth read takes
    //    that core's lock and releases it immediately — one at a time, never two at once, and the
    //    result is treated as advisory (step 2 re-checks under the lock it actually steals from).
    //    Say "peek", not "lock-free": these ARE acquisitions, and they go through the same bounded
    //    wrapper as everything else so the wedge probe can see them.
    //    VUGSPREAD: the floor is now per-victim (`steal_floor`), and `any_ready` remembers whether
    //    ANY other core held a ready task at all — that is what separates "nothing to take" from
    //    "something to take, below the floor", the two readings `steal=M/P` alone conflates.
    let mut victim: Option<usize> = None;
    let mut best_depth = 0usize;
    let mut any_ready = false;
    let mut saw_pack = false;
    for c in 0..MAX_CPUS {
        if c == cpu || !cpu_dispatching(c) {
            continue;
        }
        #[cfg(feature = "wedge2")]
        let depth = wedge4::lock_or_squawk(&RUN_QUEUES[c]).len();
        #[cfg(not(feature = "wedge2"))]
        let depth = RUN_QUEUES[c].lock().len();
        if depth == 0 {
            continue;
        }
        any_ready = true;
        // The two questions the floor asks, asked once: is this core RUNNING something (so its
        // queue depth understates its runnable count by one), and does its depth clear the floor
        // that answer implies. `running` doubles as review F15's high-rate packing observation —
        // running + at least one ready IS a packed core, seen here millions of times per capture
        // rather than at the census's ~5 s sample.
        let running = SCHED[c].current_prio.load(Ordering::Acquire) != PRIO_IDLE;
        if running {
            saw_pack = true;
        }
        let floor = if running { 1 } else { STEAL_MIN_DEPTH };
        if depth >= floor && depth > best_depth {
            best_depth = depth;
            victim = Some(c);
        }
    }
    if saw_pack {
        PACK_SEEN.fetch_add(1, Ordering::Relaxed);
    }
    let Some(v) = victim else {
        if any_ready { &STEAL_D_FLOOR } else { &STEAL_D_EMPTY }.fetch_add(1, Ordering::Relaxed);
        return false;
    };

    // 2. Steal under the victim's lock ONLY, re-checking the depth (it may have drained since the
    //    peek). The guard is scoped so it is dropped before this core's own queue is touched.
    //    VUGSPREAD: the floor is re-ASKED here, not carried from the peek — the victim may have gone
    //    idle in between, in which case the stricter idle floor is the one that should apply.
    //
    // Review F10: the short-read is a THREE-way answer, not a flag — `Some(true)` the queue was empty (a
    // true race), `Some(false)` it still held work but the victim had gone idle and raised its own
    // floor (this arc's ping-pong guard firing), `None` the queue cleared the floor and `steal_one`
    // itself declined. Collapsing the first two would file the guard's every firing as a race.
    let mut short: Option<bool> = None;
    // The victim's depth AS MEASURED UNDER ITS OWN LOCK — the peek's `best_depth` is advisory and
    // must not be the number attribution is scored on (review F16 wants moves the OLD floor would
    // have refused, and only the locked read can say whether this was one).
    let victim_depth: usize;
    // VUGSPREAD-COOL — one coherent `ms()` reading for both the cooldown test inside `steal_one` and
    // the migration stamp at step 3, so the task this steal takes is judged and stamped at one instant.
    let now_ms = crate::arch::ms();
    // SPREADSETTLE — may this thief override the cooldown? Two conditions, and both are required.
    //
    //   * THIS CORE has been continuously empty for at least `STEAL_COOL_BYPASS_MS`. That is the
    //     term that separates a thief CORRECTING an imbalance from the transiently-idle thief the
    //     brake exists to refuse — a vug parked in `SYS_WIN_PRESENT` empties its neighbour for a few
    //     hundred microseconds, not for a whole base window. Read from this core's own slot, written
    //     by this core in `run()`; no cross-core read and no ordering implied.
    //   * THE VICTIM is genuinely packed — running something AND holding ready work. `saw_pack`
    //     answers that machine-wide but not for `v` specifically, so it is re-asked here of the
    //     chosen victim; `v` was selected with `depth >= 1`, so `running` is the only open half.
    //     Without it a long-idle thief could override the cooldown against a victim that is merely
    //     between tasks, which is the one case where leaving the task alone is right (see the
    //     `steal_floor` note on a `PRIO_IDLE` victim about to dispatch what we would take).
    //
    // Rate bound, by construction rather than by a counter: a bypass steal gives this core work, so
    // `idle_since_ms` is cleared at the next dispatch and the whole window must be re-earned before
    // it may bypass again. At most one cooldown-overriding move per idle core per 16 ms.
    let idle_since = SCHED[cpu].idle_since_ms.load(Ordering::Relaxed);
    let cool_bypass = idle_since != 0
        && now_ms.saturating_sub(idle_since) >= STEAL_COOL_BYPASS_MS
        && SCHED[v].current_prio.load(Ordering::Acquire) != PRIO_IDLE;
    let stolen = {
        // WEDGE-4: this is a REMOTE run-queue acquisition, new on this arch, so it goes through the
        // same bounded-spin wrapper as the dispatcher's own — otherwise it would be the one
        // acquisition the wedge probe cannot see.
        #[cfg(feature = "wedge2")]
        let mut vq = wedge4::lock_or_squawk(&RUN_QUEUES[v]);
        #[cfg(not(feature = "wedge2"))]
        let mut vq = RUN_QUEUES[v].lock();
        let len = vq.len();
        victim_depth = len;
        if len < steal_floor(v) {
            short = Some(len == 0);
            None
        } else {
            vq.steal_one(cpu, now_ms, cool_bypass)
        }
    };
    let Some(mut task) = stolen else {
        match short {
            Some(true) => &STEAL_D_DRAIN,
            Some(false) => &STEAL_D_IDLEFLOOR,
            None => &STEAL_D_PINNED,
        }
        .fetch_add(1, Ordering::Relaxed);
        return false;
    };

    // 3. Re-home and enqueue locally. We exclusively own the Box here, so this write races nothing.
    //    `name` is copied out BEFORE the push — the Box moves.
    let name = task.name;
    task.cpu = cpu as u32;
    // VUGSPREAD: the per-task migration count, bumped where the Box is exclusively owned. `m=1` on
    // every line is a fleet settling; the same name coming back with `m=2,3,4…` is churn, and that
    // is the reading the constant-floor change above has to be judged against.
    task.migrations = task.migrations.saturating_add(1);
    let mig = task.migrations;
    if mig > 1 {
        STEAL_REMIGS.fetch_add(1, Ordering::Relaxed);
    }
    // SPREADSETTLE — the POLICY level, which is a different quantity from the tally above and moves
    // in both directions. Shed whatever this task paid off by sitting still on the home it is being
    // taken from (`decayed_esc`), then charge one level for this move. A task in a genuine ping-pong
    // sheds nothing — it never served a window — and climbs to the terminal 256 ms exactly as GR27
    // intended; a task that held one home for half a second arrives here at level 0 and starts the
    // ladder over, instead of being charged the terminal window for churn it stopped exhibiting a
    // third of a second ago. `migrate_ms == 0` (never migrated) yields a residency of `now_ms`,
    // which decays a level-0 task to level 0 — the correct no-op for a first steal.
    let resident_ms = now_ms.saturating_sub(task.migrate_ms);
    let esc_was = task.steal_esc.min(STEAL_COOLDOWN_ESC_CAP);
    let decayed = decayed_esc(esc_was, resident_ms);
    // `decayed <= esc_was` by construction (the walk only sheds), so this never underflows.
    STEAL_ESC_DECAYED.fetch_add(u64::from(esc_was - decayed), Ordering::Relaxed);
    task.steal_esc = decayed.saturating_add(1).min(STEAL_COOLDOWN_ESC_CAP);
    // VUGSPREAD-COOL — stamp the migration so the next idle core's `steal_one` leaves this task on its
    // new home for its escalating cooldown window (`steal_cooldown_ms`, now scaled by the `migrations`
    // bump just above). Same `now_ms` the cooldown test above read, under the pop's own lock where the
    // Box is exclusively owned (the `migrations` discipline).
    task.migrate_ms = now_ms;
    // Review F16 — attribute the move to the repair(s) that made it possible. Both, or neither, or
    // one: a vug worker packed behind its parent scores both, and that is the honest answer.
    if victim_depth == 1 {
        STEAL_M_DEPTH1.fetch_add(1, Ordering::Relaxed); // the old constant floor would have refused
    }
    if task.hint_placed {
        STEAL_M_HINT.fetch_add(1, Ordering::Relaxed); // the old pin contract would have frozen it
    }
    #[cfg(feature = "wedge2")]
    wedge4::lock_or_squawk(&RUN_QUEUES[cpu]).push(task);
    #[cfg(not(feature = "wedge2"))]
    RUN_QUEUES[cpu].lock().push(task);
    STEAL_MOVES.fetch_add(1, Ordering::Relaxed);
    if STEAL_LOG_COUNT.fetch_add(1, Ordering::Relaxed) < STEAL_LOG_MAX {
        serial_println!(":: [smpbal] steal '{}' c{}->c{} (m={}) ::", name, v, cpu, mig);
    }
    true
}

fn run() -> ! {
    let cpu = percpu::this_cpu().cpu_index as usize;
    // SMPBAL-X86: register as DISPATCHING before the first pop, so `pick_cpu` and `try_steal` may use
    // this core — and, just as important, so neither can use a core that has not reached here.
    mark_online(cpu);
    // Aging sweep cadence, kept as a stack local (run() is `-> !`, entered once per CPU, so this
    // survives the CPU's whole lifetime — no SchedCpu field needed). Seed from the LIVE tick count:
    // by now the AP burned ticks in `wait_and_run`'s hlt loop / the BSP during verify_smp, so a 0
    // seed would make the first `elapsed` huge and promote everything on the first sweep.
    let mut last_age = percpu::this_cpu().ticks.load(Ordering::Relaxed);
    loop {
        // From here through the switch we keep IF=0 so no handler can re-enter the scheduler on
        // its own stack or be caught mid-requeue holding the run-queue lock.
        x86_64::instructions::interrupts::disable();
        // ABI-clean DF regardless of what the last switch inherited.
        unsafe { core::arch::asm!("cld", options(nomem, nostack, preserves_flags)) };

        // Wake any sleepers whose deadline has passed. The wake source is the periodic LVT tick, or
        // under `tickless` (B765) the one-shot `tickless::idle_arm` set for the earliest sleeper (its
        // `idle_exit` credits the skipped ticks first), so an idle CPU with only a pending sleeper makes
        // progress within one tick. Same CPU, no IPI — `make_ready` pushes onto this CPU's own run queue.
        drain_due_sleepers(cpu);

        // VUGPAUSE-2/x86: release every task parked in `SYS_INPUT_WAIT`, on a coarse cadence. Here for
        // the same structural reason as the sleeper drain above — it is a periodic re-ready pass, it
        // needs `make_ready`, and this is the one place in the kernel that runs forever on every core
        // with IRQs masked and no lock held.
        input_wait_backstop();

        // Age then pick, under ONE run-queue lock acquisition: run the anti-starvation sweep (gated
        // to ~every AGING_INTERVAL ticks) AFTER the sleeper drain (so freshly-woken sleepers, pushed
        // at base with a fresh clock, are visible to it) and BEFORE the pop, so a task cannot be
        // dispatched before it is aged in the same pass.
        let next = {
            // WEDGE-4 `<W2>`: this is THE acquisition the candidate mechanism wedges — IRQ-masked,
            // spinning on a lock whose holder this dispatcher itself preempted. Bounded, so the
            // wire names the stall instead of the core dying silently.
            #[cfg(feature = "wedge2")]
            let mut q = wedge4::lock_or_squawk(&RUN_QUEUES[cpu]);
            #[cfg(not(feature = "wedge2"))]
            let mut q = RUN_QUEUES[cpu].lock();
            let now = percpu::this_cpu().ticks.load(Ordering::Relaxed);
            let elapsed = now.wrapping_sub(last_age);
            if elapsed >= AGING_INTERVAL {
                // Saturate the cast so even an absurd (>2^32-tick) inter-sweep gap loses no aging
                // credit (`age` carries surplus past AGE_TICKS forward). In steady state `elapsed`
                // ~= AGING_INTERVAL, so this min is a no-op.
                q.age(elapsed.min(u32::MAX as u64) as u32);
                last_age = now;
            }
            q.pop_highest() // highest-priority ready task; lock dropped here
        };
        match next {
            Some(task) => {
                CPU_BUSY[cpu].fetch_add(1, Ordering::Relaxed); // M3b CPU-pulse meter (introspection)
                // SCHEDLOAD-X86: the busy-TIME feed's dispatch-side bookkeeping, taken here — the same
                // site and the same instant as the event counter above, so the two instruments can
                // never disagree about WHETHER a dispatch happened while disagreeing (as they must)
                // about what it cost. `name`/`id` are read while `task` is still a `Box`, before it is
                // handed to `into_raw`.
                ACCT[cpu].ctx_switches.fetch_add(1, Ordering::Relaxed);
                ACCT[cpu].note_last(task.id, task.name);
                task.state.store(STATE_RUNNING, Ordering::Release);
                // Fresh quantum + clear the reschedule signal, and publish the running priority so a
                // remote waker/spawner can tell whether a newly-ready task should preempt us.
                SCHED[cpu].quantum.store(QUANTUM_TICKS, Ordering::Relaxed); #[cfg(feature = "tickless")] tickless::on_dispatch(cpu); preemptoff::on_dispatch(cpu, task.id); // NVMEPREEMPTOFF (Z52): a count left by the task that left this CPU is reset and named once. TICKLESS (B765): a core leaving a tickless idle gets its 1 kHz tick back (the quantum counts ticks). LINE-NEUTRAL fold, code first
                SCHED[cpu].need_resched.store(false, Ordering::Relaxed);
                // R1 / rtpi: publish the EFFECTIVE priority so a remote waker cannot preempt a running
                // boosted holder with a mid-priority task. Knob-off arm is the pre-arc verbatim.
                #[cfg(feature = "rtpi")]
                SCHED[cpu].current_prio.store(sched_prio(&task), Ordering::Release);
                #[cfg(not(feature = "rtpi"))]
                SCHED[cpu].current_prio.store(task.priority, Ordering::Release);
                // SCHEDUAF: publish the running task's ID beside its priority, from the core that
                // owns it, so a cross-core reader never has to touch `current`. See
                // [`SchedCpu::current_tid`]. (The rtpi mid-run re-publishes above touch only the
                // priority; the tid never changes while a task runs, so this single site suffices.)
                SCHED[cpu].current_tid.store(task.id, Ordering::Relaxed);
                // SPREADSETTLE: this core has work, so its continuous-idle clock stops. Cleared here
                // — the single dispatch site — rather than in the empty-queue arm's success path, so
                // a task arriving by ANY route (own pop, wake, spawn, or a steal that fell through
                // to the loop top) resets it, and there is exactly one place that can. One relaxed
                // store per dispatch, beside four the site already makes.
                SCHED[cpu].idle_since_ms.store(0, Ordering::Relaxed);

                let raw = Box::into_raw(task);
                let entry_rsp = unsafe { (*raw).ctx_rsp };
                // Publish `current` (Release) strictly before switching in (the trampoline /
                // handlers read it Acquire).
                SCHED[cpu].current.store(raw as u64, Ordering::Release);

                // U3.5: install the incoming task's ADDRESS SPACE (CR3) here — the single dispatch
                // site that covers BOTH a first entry (was the trampoline's job) AND a resume after
                // preemption (which never re-enters the trampoline). A user task runs under its
                // private `user_cr3`; a kernel task and the cooperative shared-window fixtures
                // (`user_cr3 == 0`) run under the kernel CR3 — so a kernel task never inherits a
                // just-preempted user task's CR3 (which could be freed on that task's teardown). We
                // are IF=0 here (loop top), and "only if different" skips the redundant full-flush
                // `mov cr3` on the common no-switch case.
                //
                // SMPBAL-X86: and this is where the CR3 install stops being a pure optimization
                // question. `switch_cr3_if_needed` skips the reload when this core's LIVE CR3 already
                // equals the target, inferring "then my TLB is already correct for it". That
                // inference held only because tasks did not migrate: every core that ever installed a
                // given user CR3 was a core on which a task holding it would later exit and restore
                // the kernel CR3. Stealing falsifies it, and because `slot_cr3(s)` is a FIXED physical
                // address shared by every tenant of that slot over the SAME backing frames, the
                // failure is silent and cross-tenant — a new program dispatched on a core still
                // standing on the recycled root would run under the previous tenant's cached leaves
                // (stale W bits against the new ELF's W^X layout, plus reach into window-surface pages
                // that `clear_slot_fb` unmapped with a core-local `invlpg` only).
                //
                // So the skip is now conditional on this core having validated its TLB at the CURRENT
                // address-space generation. `AS_GEN` (`memory.rs`) is bumped by every user-leaf
                // mutation anywhere; a core whose stamp is behind reloads unconditionally — a full
                // non-global flush on this hardware, since nothing the kernel maps carries
                // `PTE_GLOBAL` and firmware leaves CR4.PGE clear — and restamps. One relaxed load per
                // dispatch in the steady state; at most one extra `mov cr3` per core per mutation.
                //
                // Note the ordering: `as_gen()` is read BEFORE the reload, so a mutation that lands
                // between the read and the reload leaves this core stamped one generation short and
                // it reloads again next dispatch. Erring stale-low is the safe direction; erring
                // stale-high would be the bug.
                let target_cr3 = {
                    let uc = unsafe { (*raw).user_cr3 };
                    { #[cfg(feature = "linuxabi")] if uc != 0 { crate::arch::linuxabi::on_dispatch(uc); } /* LINUXABI2: re-assert this process's FS_BASE per switch-in */ if uc != 0 { uc } else { crate::arch::memory::kernel_cr3() } }
                };
                fpu::dispatch(cpu, raw); // FPU (B666): every ring-3 task gets CR4.OSFXSR + its FXSAVE image (a UnaOS task its `Task::fpu`, a Linux task its LINUXABI3 slot); kernel tasks change nothing.
                //
                // VUGSPREAD adds one counter and no branch. `CR3_RELOADS` already counted the RARE
                // arm — the generation-behind revalidation — but the arm that a MIGRATION actually
                // pays was uncounted: a task arriving on a thief core is, by construction, arriving
                // on a core standing on some other root, so `switch_cr3_if_needed` takes its reload
                // and this machine flushes the entire TLB (nothing the kernel maps is `PTE_GLOBAL`
                // and firmware leaves CR4.PGE clear). Widening the steal without a price tag on the
                // move would leave the revert criterion unfalsifiable, so the switch is counted here
                // against `cr3_live`. The hardware compare inside `switch_cr3_if_needed` is still the
                // thing that DECIDES; this only decides whether a number goes up.
                let as_gen = crate::arch::memory::as_gen();
                if SCHED[cpu].cr3_gen.load(Ordering::Relaxed) == as_gen {
                    if SCHED[cpu].cr3_live.load(Ordering::Relaxed) != target_cr3 {
                        CR3_SWITCHES.fetch_add(1, Ordering::Relaxed);
                    }
                    unsafe { crate::arch::memory::switch_cr3_if_needed(target_cr3) };
                } else {
                    unsafe { crate::arch::memory::load_cr3(target_cr3) };
                    SCHED[cpu].cr3_gen.store(as_gen, Ordering::Relaxed);
                    CR3_RELOADS.fetch_add(1, Ordering::Relaxed); // rare arm only — see `CR3_RELOADS`
                }
                SCHED[cpu].cr3_live.store(target_cr3, Ordering::Relaxed);

                // U4x: install the incoming task's KERNEL-STACK anchors here too — the M7-twin of the
                // CR3-at-dispatch above. TSS.RSP0 is the stack the CPU switches to on a ring-3
                // fault/IRQ; `syscall_kernel_rsp` is the stack the SYSCALL stub switches to (SYSCALL
                // does not switch stacks itself). Both must name the INCOMING task's own kernel stack.
                // Doing it HERE — the single dispatch site — covers first entry AND resume-after-
                // block/preempt (which never re-enters the trampoline), which is what makes a SECOND
                // concurrent user task per core safe: a syscall/fault from a resumed task lands on its
                // OWN kernel stack, never a just-freed sibling's (the U4x parent/children hazard the
                // trampoline-only install could not cover). We are IF=0 here. Set unconditionally: for
                // a kernel task both anchors are simply never consulted (it never enters from ring 3).
                //
                // U4y: note there is NO user-rsp twin to install here, by construction. The SYSCALL
                // stub pushes the user rsp onto the task's own kernel stack rather than leaving it in
                // `PerCpuData`, so it rides `ctx_rsp` through the switch with everything else on that
                // stack and needs no re-install. It could not be re-installed from here in any case:
                // this site never sees the incoming task's ring-3 rsp. Do not "restore symmetry" by
                // adding a per-CPU user-rsp write — that shared slot is exactly the bug U4y removed.
                let ktop = {
                    let s = unsafe { &(*raw).stack };
                    ((s.as_ptr() as usize + s.len()) & !0xF) as u64
                };
                crate::arch::gdt::set_privilege_stack0(cpu, ktop);
                percpu::set_syscall_kernel_rsp(ktop);

                // SCHEDLOAD-X86: anchor the EXECUTION span. Taken as late as possible — the last
                // statement before the switch — so the CR3 / TSS.RSP0 / syscall-rsp installs above are
                // scheduler overhead and are charged to neither busy nor idle, which is the same
                // accounting boundary the aarch64 twin draws. One `rdtsc`, no memory traffic.
                //
                // R1/M3: the same reading is also PUBLISHED (`run_t0`), which is what lets this core
                // read its own in-flight span before the switch back closes it. Cleared by the fold
                // below, so while it is set the span it anchors is provably not yet banked.
                let busy_t0 = crate::arch::now_cycles();
                ACCT[cpu].run_t0.store(busy_t0, Ordering::Relaxed);
                unsafe {
                    switch_context(SCHED[cpu].scheduler_rsp.as_ptr(), entry_rsp);
                }
                // SCHEDLOAD-X86: ...and close it here, the first statement after the switch returns.
                // Both readings are taken on THIS core, so the subtraction is a sound elapsed time
                // even though `rdtsc` is per-core. `wrapping_sub` because the TSC is a free-running
                // 64-bit counter.
                //
                // The span INCLUDES any interrupt handler that fired while the task was running: that
                // time is the core being busy on this task's behalf. R1/M2 — but read that narrowly,
                // because it is only true WHILE A TASK IS RUNNING. The idle arm below charges the
                // waking handler to IDLE, so a core with an empty run queue that is saturated
                // servicing device IRQs reads 0%, not busy. That is a real blind spot in what this
                // instrument can see, not an arithmetic bug, and it is not hypothetical: core 0 is the
                // sole advancer of `APIC_TICKS`, so it carries a strictly larger ISR share than any AP
                // while having nothing pinned to it, and will report 0% on every line regardless.
                // Anything that balances against these numbers must know that ISR load is invisible
                // here. Documented in `scheduler.md` under the SCHEDLOAD-X86 limits.
                ACCT[cpu].account(crate::arch::now_cycles().wrapping_sub(busy_t0), 0);

                // RENDSTACK — read the guard span of the task that JUST RAN, here and not at the
                // next dispatch. This is the tightest moment the check can be taken: the dip that
                // matters is transient (a deep call chain that returns before the task parks leaves
                // `ctx_rsp` back in range, which is precisely the blind spot the aarch64 SPIN-6
                // bounds test has), and the poison the dip destroyed stays destroyed, so reading it
                // on the scheduler's OWN stack immediately after the switch returns catches the
                // overflow one pass after it happened instead of one dispatch later or never. Two
                // volatile byte reads per switch; `raw` is still live (the `Box::from_raw` that may
                // free it is below).
                stack_guard_check(cpu, raw);

                fpu::switch_out(cpu); // FPU (B666): save the ring-3 task's x87/XMM file (its own `Task::fpu`, or a Linux task's slot) and scrub it before anything else runs on this core. LINUXABI3's hook rides inside.
                // --- The task switched back to us (yield / preempt / block / exit). IF=0. ---
                SCHED[cpu].current.store(0, Ordering::Release);
                SCHED[cpu].current_prio.store(PRIO_IDLE, Ordering::Release);
                // SCHEDUAF: clear the published ID in the same breath, and BEFORE the
                // `Box::from_raw` below whose drop may free the Task — so no cross-core reader can
                // name a task this core is about to free. See [`SchedCpu::current_tid`].
                SCHED[cpu].current_tid.store(0, Ordering::Relaxed);
                // Consume the park action exactly once: read it and immediately reset to NONE, so a
                // stale action can never leak into the next task's switch-back. Only a task that
                // switched back BLOCKED has a meaningful action.
                let park = SCHED[cpu].park_kind.swap(PARK_NONE, Ordering::Relaxed);
                let task = unsafe { Box::from_raw(raw) }; preemptoff::sleep_check(cpu, task.id, task.state.load(Ordering::Acquire), park); // PREEMPTOFFX86SLEEPCHECK (rmbp-ledger B1071): every voluntary switch-out lands here (timer_preempt returns at a held count before switching), so a held count whose holder is the outgoing task is a yield or park inside its span — counted and its span site latched, IF=0, no print (a PARK_WAITQ lock is still handed off here). LINE-NEUTRAL fold, code first
                match task.state.load(Ordering::Acquire) {
                    // Frees the stack; for a joinable task this also drops its `done_sem` Arc clone
                    // (possibly the last, freeing the join-sem) — sound: the trampoline already
                    // posted it, no lock is held here, and the heap lock is innermost.
                    STATE_FINISHED => drop(task),
                    STATE_BLOCKED => park_blocked(cpu, park, task),
                    _ => {
                        // READY (yielded or preempted). U3.5: a preemptible never-yielding task whose
                        // KillSwitch has been requested is REAPED here instead of requeued — the only
                        // way to stop a task that never calls `sys_exit`. Teardown MIRRORS `exit`:
                        // restore the kernel CR3 (this task ran under its own CR3, still live here;
                        // that mov-cr3 full-flush retires the slot's user TLB entries) BEFORE freeing
                        // the slot, so no core is left on a dead/reused root. We are IF=0.
                        debug_assert_eq!(park, PARK_NONE, "non-blocked task carried a park action");
                        let reap = task_kill_armed(&task) && !crate::drivers::block::park_keeps(task.id); // LNXZEROPAGE (SR10336): not while it waits for the disk with its process's lock held
                        if reap {
                            reap_killed(task);
                        } else {
                            // Rotate to the back of its (decayed) effective level: `requeue` steps the
                            // transient promotion down by one toward base rather than re-basing, so a
                            // task dispatched mid-climb re-climbs at most one level (the aging refinement).
                            task.state.store(STATE_READY, Ordering::Release);
                            // WEDGE-4 `<W2>`: same masked-context acquisition as the loop top.
                            #[cfg(feature = "wedge2")]
                            wedge4::lock_or_squawk(&RUN_QUEUES[cpu]).requeue(task);
                            #[cfg(not(feature = "wedge2"))]
                            RUN_QUEUES[cpu].lock().requeue(task);
                        }
                    }
                } preemptoff::sleep_report(cpu); // PREEMPTOFFX86SLEEPCHECK (rmbp-ledger B1071): the sleep-in-span once-line, said after park_blocked released any handed-off wait-queue lock. LINE-NEUTRAL
            }
            None => {
                // SMPBAL-X86: before halting, try to pull one task off the most-loaded core. This is
                // the exact slot the aarch64 twin uses, and the placement is deliberate: it runs only
                // when this core has genuinely nothing of its own, so the steal rate is bounded by the
                // idle-pass rate and one steal is taken per pass at most. A success falls through to
                // the loop top (which re-pops under the lock) rather than dispatching inline, so the
                // stolen task goes through the ordinary aging + pick path with no second code path.
                // IF is 0 here — masked at the loop top and not yet re-enabled by the `hlt` below.
                //
                // SPREADSETTLE: start this core's continuous-idle clock, if it is not already
                // running. Set BEFORE `try_steal` so the very first empty pass anchors the span the
                // cooldown bypass measures, and set ONLY when unset so a core that stays empty
                // accumulates one span rather than restarting it every pass — restarting it is the
                // bug that would make the bypass unreachable. `arch::ms()` is therefore read at most
                // once per idle TRANSITION, not once per idle pass, which is why this costs a
                // relaxed load and a predictable branch in the steady state. Forced to at least 1:
                // `0` is the "dispatching" sentinel and a core can go idle before the first tick.
                if SCHED[cpu].idle_since_ms.load(Ordering::Relaxed) == 0 {
                    SCHED[cpu].idle_since_ms.store(crate::arch::ms().max(1), Ordering::Relaxed);
                }
                if try_steal(cpu) {
                    continue;
                }
                // Nothing to run: sleep until an interrupt (timer or a `spawn`/wake IPI). The `sti;
                // hlt` pair is atomic — an interrupt latched before the `sti` still fires and
                // returns past the `hlt`, so a wake that arrived in the empty-check window is not
                // lost. On wake we loop back to the top (which `cli`s) and re-check the queue +
                // sleepers.
                CPU_IDLE[cpu].fetch_add(1, Ordering::Relaxed); // M3b CPU-pulse meter (introspection)
                // SCHEDLOAD-X86: the IDLE span, measured the same way and on the same core. It runs
                // from just before the `sti; hlt` to just after the waking interrupt returns past it,
                // so it counts the handler that woke us as idle time. That is a deliberate and bounded
                // over-count of idleness — one interrupt's worth per idle pass, microseconds against a
                // ~1 ms tick — and it errs in the safe direction: this instrument can under-report a
                // core's load, never invent load that is not there.
                let idle_t0 = crate::arch::now_cycles(); #[cfg(feature = "tickless")] let tl = tickless::idle_arm(cpu); // TICKLESS (B765): one-shot to the nearest deadline. LINE-NEUTRAL fold, code first
                x86_64::instructions::interrupts::enable_and_hlt(); #[cfg(feature = "tickless")] tickless::idle_exit(cpu, tl); // TICKLESS (B765): credit the skipped ticks BEFORE the loop top's sleeper drain; count the wake. LINE-NEUTRAL fold, code first
                ACCT[cpu].account(0, crate::arch::now_cycles().wrapping_sub(idle_t0));
            }
        }
    }
}

/// U3.5/TEARDOWN-1: RETIRE a task whose `KillSwitch` is armed, from the scheduler's own context.
///
/// Owns `task` and drops it, so the task never executes again. Extracted from `run()`'s READY arm
/// because TEARDOWN-1 gives it a second caller — the PARK_SLEEP arm of `park_blocked`, where a task
/// that would otherwise commit itself to a sleeper list is retired instead. Both callers are the
/// scheduler context with IF=0, holding no scheduler, wait-queue or heap lock, which is what makes the
/// teardown below (a `mov cr3`, a slot free, a heap drop) legal here.
///
/// Teardown MIRRORS `exit`: restore the kernel CR3 first (this task ran under its own CR3, which is
/// still live on this core; that `mov cr3` full-flush retires the slot's user TLB entries) BEFORE the
/// slot is freed, so no core is left standing on a dead or reused root.
fn reap_killed(task: Box<Task>) { let tid = task.id; crate::callout::task_gone(tid as u64); // APSTACK (SR10238): `tid` is named on the `[stack] ap-room` line at the tail. MEMROOM: a killed SYS_KDF waiter leaves the one waiter word (condition 2). LINE-NEUTRAL fold, code first
    // WINX-7: post the completion here too. A REAPED task never runs `exit()` — the scheduler drops
    // it where it stands — so without this a joiner parked on a killed thread would wait forever,
    // which is the one way a `kill` could leave a process MORE stuck than before it was killed.
    if let Some(sem) = &task.done_sem {
        sem.post();
    }
    // WINX-7: refcounted, for the reason `exit()` documents — a killed THREAD must not tear the
    // address space out from under its siblings. (A killed PROCESS is the common case and still frees
    // here: its refcount is 0 unless it spawned threads.)
    if task.user_cr3 != 0 {
        // TEARDOWN-1: DOOM the address space before dropping our hold on it, so every sibling ring-3 thread
        // follows this task out at its own next kill boundary and the refcount can actually reach zero.
        // Armed here rather than at the requester — a `bg_kill` names a pid, and the set of tasks that
        // pid's program owns is knowable only from the slot. Idempotent, so a sibling reaping after us
        // simply re-arms the same flag; the flag is cleared on the slot's real free edge.
        doom_address_space(task.user_cr3); term_stash(task.user_cr3, 0, Cause::Kill); if let Some(s) = cr3_slot(task.user_cr3) { crate::waitpid::note((s, crate::arch::syscall::slot_gen(s)), una_abi::WAIT_KILLED, 0); } /* WAITPID: a no-op when the program already said how it ends */ // APPFAULT (B700): a reaped task ends as `cause=kill` unless a fault/OOM already named the slot (first cause wins)
        crate::arch::memory::restore_kernel_cr3();
        // VUGSPREAD: keep the `cr3_live` shadow honest across a teardown restore — see `SchedCpu::cr3_live`.
        SCHED[percpu::this_cpu().cpu_index as usize]
            .cr3_live
            .store(crate::arch::memory::kernel_cr3(), Ordering::Relaxed);
        user_space_release(task.user_cr3, task.id);
    }
    if let Some(k) = &task.kill {
        k.mark_reaped(); // through the Arc — the requester's clone keeps it live
    }
    // DRAINRESCUE — release any window-manager drain barrier this task raised and can no longer
    // lower, taken BEFORE the Box is dropped because the id is read out of it.
    //
    // ⚠ **THIS ARM IS NOT DEAD CODE ON x86, and the DRAGFIX M2 ledger's asymmetry claim is narrower
    // than it reads.** That ledger observes, correctly, that x86's `yield_now` has no kill boundary
    // where aarch64's does — so a drain that yields here always comes back to its own frame. What it
    // does not say is that x86 retires killed tasks from the SCHEDULER side instead: `run()`'s READY
    // arm tests `task_kill_armed` on every task that switches back preempted-or-yielded and calls
    // this function rather than requeueing it (and `park_blocked`'s PARK_SLEEP arm does the same). The
    // interactive drain is unmasked by construction — that is `drain_can_yield`'s own precondition —
    // so a `sys_win_move` drain preempted by the local-APIC timer with a `KillSwitch` armed is
    // retired HERE and never returns to the frame holding its `DRAIN_PENDING` raise. The hazard is
    // therefore live on BOTH lanes; only the delivery point differs (a boundary the task walks into
    // on aarch64, a verdict the scheduler reaches on x86). The leak's consequence is identical: every
    // `composite_inner` takes its barrier early-return for the rest of the boot.
    //
    // Placed after the address-space release above, which routes through `clear_handle_row` ->
    // `wm::close_owner` and raises a barrier of its own under this same id.
    crate::video::wm::drain_release_dead(task.id);
    // BLKBUSY (SR10274): a reaped parker's FAT volume slot and park-scope slot go back, silently (counted, never printed).
    let vol_freed = crate::fs::fat::replace::release_dead_quiet(task.id);
    crate::drivers::block::park_release_dead(task.id, vol_freed); #[cfg(feature = "smolnet")] { crate::smolnet::release_dead(task.id); crate::net_tick::scope_release_dead(task.id); } // READSIDE13 (SR10256): its kernel-owned sockets and its open network scope
    crate::fs::task_dead(task.id); // READSIDE13: its turn at the Trash
    drop(task); // frees the kstack; the interrupt frame on it is abandoned
    // TEARDOWN-1: reach the siblings the doom above just named. A worker parked on the frame barrier its
    // now-dead parent will never release is the whole point: it is woken here, through the futex's own
    // wake path, and retires at its next syscall return. Called AFTER the drop so no Box and no lock is
    // held; legal in this context for the same reason `park_blocked`/`drain_due_sleepers` are — the
    // scheduler context takes the sleeper/bucket locks and re-readies outside them, in that order.
    let _ = kill_wake_parked(); super::stackguard::ap_reap_room(tid); // APSTACK (SR10238): this AP's high mark after the reap, said once per new peak past the old 16 KiB. LINE-NEUTRAL fold, code first
}

/// TEARDOWN-1: is the task running on THIS core carrying an ARMED kill? Two atomic loads on the fast
/// path (the `current` pointer and the flag), and nothing at all for a task with no kill switch — cheap
/// enough for the syscall return path, which is where [`kill_check_current`] calls it.
fn current_kill_requested() -> bool {
    let cpu = percpu::this_cpu().cpu_index as usize;
    let raw = SCHED[cpu].current.load(Ordering::Acquire) as *const Task;
    if raw.is_null() {
        return false;
    }
    // SAFETY: `current` is owned by `run()` on this CPU and we are on that CPU with IF=0 (every caller
    // is a syscall/interrupt-masked context), so the Box cannot be reclaimed under us. We only read.
    unsafe { task_kill_armed(&*raw) }
}

/// BLKBUSY (SR10274): the kill probe a park site runs before every sleep — [`current_kill_requested`], public. IF=0 at every
/// park site (a ring-3 syscall body, or the fixture's masked contender).
pub fn current_kill_armed() -> bool {
    crate::arch::without_interrupts(current_kill_requested)
}

/// TEARDOWN-1: the SYSCALL kill boundary. If the task running on this core has been killed, retire it
/// here — this call does not return in that case.
///
/// Retirement is expressed as `yield_now()`, deliberately, rather than as a second copy of the teardown:
/// the task switches back to the scheduler in STATE_READY, and the scheduler's existing reap arm — the
/// one U3.5 wrote and WINX-7 fixed — sees the armed switch and runs [`reap_killed`]. So the completion
/// post, the refcounted address-space release, the `mark_reaped` handshake and the kernel-stack free all
/// stay in exactly ONE place, and a killed task's teardown is byte-identical whether it was delivered at
/// a preemption or at a syscall.
///
/// Callers must be at a point where switching away FOR GOOD is safe: on the task's own kernel stack,
/// holding no lock, with every guard dropped. The syscall dispatcher's tail qualifies — it already
/// documents that a blocking/exiting syscall may `switch_context` from there.
pub fn kill_check_current() {
    if !current_kill_requested() {
        return;
    }
    yield_now(); // -> scheduler -> reap_killed; never comes back
}

/// TEARDOWN-1: sweep the kernel waits a ring-3 task can be parked in and EVICT the ones an armed kill
/// names. Called from [`KillSwitch::request`] once the arming store is published, so the predicate
/// below (the task's own `kill` flag) already matches. Returns how many tasks were evicted.
///
/// THE SET IS ENUMERABLE, and that is the whole reason this is a finite function rather than a hope.
/// Every park on this arch routes through one of the three `PARK_*` actions, and only two of them can
/// hold a ring-3 task indefinitely:
///   * PARK_SLEEP — the per-CPU `SLEEPERS` lists (`SYS_SLEEP_MS`). Swept here.
///   * PARK_WAITQ on a futex bucket (`SYS_FUTEX`). Swept here. This is the one that could park
///     FOREVER — a barrier whose other side is gone is woken by nobody — and so the one that made a
///     kill unconfirmable rather than merely late.
///   * PARK_WAITQ on a `Semaphore` the syscall layer owns (`SYS_THREAD_JOIN`'s join handle,
///     `SYS_WAIT`'s `Proc::done`). NOT swept: those tables live in `syscall`, not here, and there is no
///     registry of live semaphores to walk. The honest bound this leaves is stated at the bottom of
///     this doc rather than papered over.
///
/// Each half evicts through the park kind's OWN wake path — `make_ready`, called outside the wait
/// structure's lock, which is precisely what `drain_due_sleepers` and `futex_wake` do. So the lock order
/// is unchanged (the run-queue lock is never nested under a sleeper or bucket lock), the woken task
/// resumes inside its own `sleep_ticks`/`futex_wait` exactly as a legitimate wake would leave it, and
/// nothing reaches around a park to mutate scheduler state behind its back. A futex waiter evicted this
/// way returns `FutexWait::Woken` and its `SYS_FUTEX` returns 0 — a spurious wake, which is a legal
/// futex outcome the ring-3 loop must already tolerate, and it does not matter here anyway: the task
/// retires at the syscall boundary on the way out.
///
/// THE REMAINING BOUND, stated: a killed task already parked on a kernel `Semaphore` is not evicted. It
/// retires at the syscall boundary when that semaphore is posted, so it is LATE, not immortal — and both
/// ring-3 semaphore parks wait on something that is itself killable (a thread, a child process), so the
/// post is reachable. Closing it properly needs a `kill_wake_parked_semaphores` hook in `syscall` (the
/// shape aarch64 uses); that is a separate arc, not a silent gap.
fn kill_wake_parked() -> u32 {
    let was_enabled = x86_64::instructions::interrupts::are_enabled();
    x86_64::instructions::interrupts::disable();
    let mut evicted = crate::waitpid::wake_killed(); // WAITPID: the sleepers of SYS_WAIT_PID, whose queues have a registry

    // (a) PARK_SLEEP — the per-CPU sleeper lists. Same lock-then-release-then-`make_ready` shape as
    // `drain_due_sleepers`, one victim per pass so the lock is never held across the re-ready.
    for cpu in 0..MAX_CPUS {
        loop {
            let doomed = {
                let mut sleepers = SLEEPERS[cpu].lock();
                match sleepers
                    .iter()
                    .position(|s| task_kill_armed(&s.task))
                {
                    Some(i) => sleepers.remove(i).map(|s| s.task),
                    None => None,
                }
            }; // sleeper lock dropped here
            match doomed {
                Some(task) => {
                    make_ready(task);
                    evicted += 1;
                }
                None => break,
            }
        }
    }

    // (b) PARK_WAITQ on a futex bucket. The bucket lock is the SAME lock `futex_wake` takes, held
    // across the removal only; the key is released when the removal drains the bucket, exactly as a
    // wake would — otherwise a bucket emptied here would stay claimed for a key with no waiters.
    for b in FUTEX.iter() {
        loop {
            b.lock_raw();
            let doomed = unsafe {
                let w = &mut *b.waiters.get();
                match w.iter().position(|t| task_kill_armed(t)) {
                    Some(i) => w.remove(i),
                    None => None,
                }
            };
            if doomed.is_some() && b.waiters_empty() {
                b.key.store(0, Ordering::Relaxed);
            }
            b.unlock_raw();
            match doomed {
                Some(task) => {
                    make_ready(task);
                    evicted += 1;
                }
                None => break,
            }
        }
    }

    if was_enabled {
        x86_64::instructions::interrupts::enable();
    }
    evicted
}

/// Park a task that switched back in the BLOCKED state, per the action it set before switching.
/// Runs in the scheduler context with IF=0 (so it cannot be preempted) and owns `task`.
fn park_blocked(cpu: usize, park: u8, task: Box<Task>) {
    match park {
        PARK_WAITQ => {
            // Lock-handoff: the blocking task acquired the wait queue's lock and held it across the
            // switch; WE push its Box into the waiter list and then release that lock — strictly in
            // that order. Releasing only AFTER the push is what makes the wakeup lost-proof: a
            // `post()` on another CPU spins on the lock and so cannot observe the queue until the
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
            // TEARDOWN-1: the "arm, THEN park" half of the sleep leg, closed at the PUBLISH point and
            // UNDER the publish lock. The test and the `push_back` share one continuous hold of
            // `SLEEPERS[cpu]`, which is the same lock `kill_wake_parked`'s sweep takes — so either the
            // sweep runs before this hold (and its arming store, which precedes it, is what this test
            // reads) or after the push (and it finds the sleeper). There is no third ordering, which is
            // why this is lossless rather than merely narrow. The lock is dropped before `reap_killed`,
            // which frees a slot and touches the heap.
            let mut sleepers = SLEEPERS[cpu].lock();
            if task_kill_armed(&task) && !crate::drivers::block::park_keeps(task.id) { // LNXZEROPAGE (SR10336): that wait ends itself at its next tick
                drop(sleepers);
                reap_killed(task);
                return;
            }
            sleepers.push_back(Sleeper { deadline, task });
        }
        _ => {
            // A BLOCKED task with no valid park action is a bug; don't leak it — drop it.
            debug_assert!(false, "BLOCKED task with no park action");
            drop(task);
        }
    }
}

/// Move every sleeper on this CPU whose deadline has passed back onto the run queue. Called at the
/// scheduler loop top with IF=0. The sleeper lock is released before `make_ready` so we never nest
/// it under the run-queue lock.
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

// ---------------------------------------------------------------------------------------------
// Bring-up + introspection
// ---------------------------------------------------------------------------------------------

/// Touch the run queues so the lazy_static is initialised on the BSP (each level already
/// pre-reserved by `RunQueue::with_capacity`) before any AP can reach them. Call once on the BSP
/// after the heap is up and after SMP verification.
pub fn init() {
    for c in 0..RUN_QUEUES.len() {
        let _ = rq_masked(c, |q| q.len());
    }
    // WINX-7: reserve every futex bucket's waiter capacity here, on the BSP, before any AP can reach
    // `run()` and therefore before any task can park on one. Doing it at the first `futex_wait`
    // instead would put a `VecDeque` growth (and the heap lock) inside the handed-off bucket lock,
    // which is exactly the allocation the park-side push is proven not to perform.
    futex_init();
}

/// Number of tasks currently queued on a CPU (best-effort snapshot; for the `sched` shell command).
pub fn run_queue_len(cpu: usize) -> usize {
    if cpu >= MAX_CPUS {
        return 0;
    }
    // WEDGE-4 `<W1>` window: the shell's status readout and the sched selftest call this from task
    // context (IF possibly 1) — the same class as the spawn paths, found by the pi seat's seven-site
    // sweep (their two extras were also fixture/witness acquisitions). Masked by `rq_masked` since RQMASK.
    #[cfg(feature = "wedge2")]
    let w4cpu = percpu::this_cpu().cpu_index as usize;
    #[cfg(feature = "wedge2")]
    wedge4::enter(w4cpu);
    let n = rq_masked(cpu, |q| q.len());
    #[cfg(feature = "wedge2")]
    wedge4::leave(w4cpu);
    n
}

/// VUG-1 M3b: number of CPUs the "CPU pulse" meter should show (online cores, capped at MAX_CPUS).
pub fn meter_cpu_count() -> usize {
    core::cmp::min(crate::arch::acpi::cpu_count().max(1), MAX_CPUS)
}

/// VUG-1 M3b: cumulative `(busy, idle)` dispatch/idle counts for `cpu` (see `CPU_BUSY`/`CPU_IDLE`).
/// The demo diffs these across a frame window to derive a per-core load fraction. Introspection only.
pub fn meter_cpu_ticks(cpu: usize) -> (u64, u64) {
    if cpu >= MAX_CPUS {
        return (0, 0);
    }
    (CPU_BUSY[cpu].load(Ordering::Relaxed), CPU_IDLE[cpu].load(Ordering::Relaxed))
}

/// VUG-HONESTY: linear index of the calling core (the vug/pulse "demo core"). Arch-neutral mirror of
/// the aarch64 accessor, same `gs:[0]` self-lookup shape as `current_name`. The shared `vug` CPU-pulse
/// display credits its render load only to this core; other frozen-counter cores read parked, never a
/// fabricated bar. Introspection only — no scheduling-path effect.
pub fn meter_current_cpu() -> usize {
    percpu::this_cpu().cpu_index as usize
}

/// Name of the task currently running on THIS CPU, or `None` if the CPU is idle. `name` is a
/// `&'static str`, so it stays valid even after the Box is reclaimed. Used by the U1b ring-3
/// fault-kill log (`interrupts::ring3_fault_kill`), which runs on this CPU with GS already
/// restored to `PerCpuData` — the same lookup shape as `current_task_id`, keyed to the current CPU.
pub fn current_name() -> Option<&'static str> {
    let cpu = percpu::this_cpu().cpu_index as usize;
    let raw = SCHED[cpu].current.load(Ordering::Acquire) as *const Task;
    if raw.is_null() {
        None
    } else {
        Some(unsafe { (*raw).name })
    }
}

/// The CURRENT task's user CR3 (`0` for a kernel task), or `None` if no task is current on this CPU
/// (the scheduler-reaper context — `current` is `0` there — or a core not yet dispatching). STOR-1 S4c uses
/// this in the teardown path to tell a SELF-teardown (`exit`/reap of the current ring-3 task, which
/// runs IF=0 mid-death and MUST NOT block on the storage service task) from a launcher tearing down
/// ANOTHER slot (a live scheduled task that MAY block): a launcher is a kernel task, so its
/// `user_cr3` is `0` and never equals the slot's CR3 it is freeing, whereas `exit`'s current task IS
/// that slot. Keyed to the current CPU (GS already restored in every teardown caller).
pub fn current_user_cr3() -> Option<u64> {
    let cpu = percpu::this_cpu().cpu_index as usize;
    let raw = SCHED[cpu].current.load(Ordering::Acquire) as *const Task;
    if raw.is_null() {
        None
    } else {
        Some(unsafe { (*raw).user_cr3 })
    }
}

/// Id of the task currently running on a CPU, if any (best-effort; for introspection only).
///
/// SCHEDUAF (2026-08-27) — THIS FUNCTION WAS A USE-AFTER-FREE READ. It loaded `SCHED[cpu].current`
/// and dereferenced `.id` — but `cpu` is caller-named, so this ran as a cross-core dereference of a
/// raw `*mut Task` whose Box the owning core's `run()` reclaims on switch-back, with nothing
/// synchronizing the foreign reader against that free. The `sched`/`ps` shell caller runs
/// preemptible, so a timer preempt between the load and the deref stretched the window from two
/// instructions to milliseconds. Found by the 2026-08-27 adversarial landing panel; the aarch64
/// twin (`arch::aarch64::sched::current_task_id`) had the identical defect and carries the same
/// fix, authored by the orin seat.
///
/// Now reads [`SchedCpu::current_tid`], the word the owning core publishes at dispatch and clears
/// before the free — **zero pointer chase, zero `unsafe`**. Unlike [`current_name`] and
/// [`current_user_cr3`], which stay on the deref because they are keyed to the CALLING cpu (a
/// same-core read cannot race its own scheduler's IF=0 reclaim), this function's whole purpose is
/// the foreign read, so it must go through the published word.
///
/// STILL RACY, AND THAT IS FINE — bounded, not eliminated: a reader can catch a core between
/// dispatch and clear and get an id that has just stopped running, a stale tid in one operator
/// table. `Relaxed` is the right strength for exactly that reason — there is no publication to
/// order against any more, only a word to sample. 0 means "no task" and is never a live id
/// (`NEXT_TID` starts at 1), so the `None` contract is unchanged.
pub fn current_task_id(cpu: usize) -> Option<u64> {
    if cpu >= MAX_CPUS {
        return None;
    }
    match SCHED[cpu].current_tid.load(Ordering::Relaxed) {
        0 => None,
        id => Some(id),
    }
}

/// DRAINRESCUE — the id of the task currently dispatched on THIS core, or `None` outside a scheduled
/// task. The x86 twin of aarch64's `current_id`, added so `video::wm`'s drain-owner registry can name
/// its owner through ONE arch-neutral spelling rather than branching on `target_arch`. A thin wrapper
/// over [`current_task_id`] keyed to this CPU, exactly as [`current_name`] is.
pub fn current_id() -> Option<u64> {
    current_task_id(percpu::this_cpu().cpu_index as usize)
}

// ---------------------------------------------------------------------------------------------
// Demo workload (proves the scheduler end to end; spawned by the BSP after verification)
// ---------------------------------------------------------------------------------------------

/// Count of demo tasks that have run to completion (so a test can confirm exit/free works).
static DEMO_DONE: AtomicUsize = AtomicUsize::new(0);

// RwLock demo state. A writer bumps a shared (u64,u64) NON-atomically (store .0, gap, store .1)
// while readers across APs read-share it and assert the two halves match — a torn (.0 != .1) read
// would prove the lock let a reader in during a write. Writer-preference; RW_READERS is small so at
// most 4 readers ever block on the reader condvar (<< WAIT_CAPACITY=32).
/// Shared data with the invariant .0 == .1, mutated only under the write lock.
static RWL: RwLock<(u64, u64)> = RwLock::new((0, 0));
/// Set true if any reader ever observed a torn (.0 != .1) value — the lock failing to exclude a writer.
static RW_TORN: AtomicBool = AtomicBool::new(false);
/// Readers currently inside the read section (used to witness that reads actually OVERLAP = sharing).
static RW_CUR_READERS: AtomicUsize = AtomicUsize::new(0);
/// High-water mark of `RW_CUR_READERS` (a soft witness that read-sharing happened).
static RW_MAX_READERS: AtomicUsize = AtomicUsize::new(0);
/// Count of reader + writer tasks that have finished (the verifier waits for all of them).
static RW_DONE: AtomicUsize = AtomicUsize::new(0);
/// Number of reader tasks. Kept small so blocked readers stay well under `WAIT_CAPACITY`.
const RW_READERS: usize = 4;
/// Read iterations per reader; write iterations by the single writer.
const RW_READS: u32 = 8;
const RW_WRITES: u64 = 8;

/// Turn scheduling on and spawn the demo workload across the online APs: equal-priority round-robin
/// + timer preemption (the busy pair on the first AP), and the RWLOCK showcase — a writer mutates a
/// shared value under the write lock while readers across other APs read-share it and check for torn
/// reads, with a verifier bounding it. Called once on the BSP after `smp::start_aps` (hence after
/// `verify_smp`). No-op with no APs; the rwlock showcase needs >=2 APs (else SKIPPED).
pub fn start_demo(online_aps: &[usize]) {
    if online_aps.is_empty() {
        serial_println!("SCHED: no application processors online; scheduler idle.");
        return;
    }

    SCHED_ACTIVE.store(true, Ordering::Release);
    SCHED_GO.store(true, Ordering::Release);

    serial_println!(
        "SCHED: scheduling enabled on {} AP(s) {:?}; spawning demo threads...",
        online_aps.len(),
        online_aps
    );

    // Equal-priority round-robin + preemption regression: two non-yielding NORMAL threads on the
    // first AP must INTERLEAVE (without preemption the first would monopolise the core until exit).
    let cpu_busy = online_aps[0];
    spawn("busy-A", demo_busy, encode(cpu_busy, b'A'), cpu_busy, PRIO_NORMAL);
    spawn("busy-B", demo_busy, encode(cpu_busy, b'B'), cpu_busy, PRIO_NORMAL);

    // KERNEL-CLOCK witnesses (M2 sleep_ms, M3 join_timeout). Both are sleep-driven and self-checking,
    // so they run on ANY topology (even a single AP — unlike the RwLock showcase). Pinned to the LAST
    // AP to keep them off the busy pair on AP[0], so the busy tasks don't perturb the ms measurement;
    // with one AP they share it, which the 2x tolerance absorbs.
    let cpu_clock = online_aps[online_aps.len() - 1];
    spawn("sleep-ms", demo_sleep_ms, 0, cpu_clock, PRIO_NORMAL);
    spawn("join-tmo", demo_join_timeout, 0, cpu_clock, PRIO_NORMAL);

    // RwLock (writer-preferring, composed from Mutex + 2 Condvars): a writer bumps a shared (u64,u64)
    // non-atomically while RW_READERS readers read-share it and assert the two halves match. A torn
    // read would prove the lock let a reader in during a write. Each reader holds the read section
    // across a short sleep, so co-located OR cross-AP readers get admitted concurrently (reader
    // overlap, max>1, is the soft sharing witness; readers spread across the non-busy APs when >=3
    // exist). PASS = all done AND no torn read. A verifier on the last AP polls with a
    // timeout, so a self-deadlock / lost wakeup is a printed FAIL, never a silent hang. Readers stay
    // OFF the busy AP and are few (<=4 ever blocked << WAIT_CAPACITY=32). Needs >=2 APs.
    if online_aps.len() >= 2 {
        RWL.init(); // reserve the inner mutex + both condvars' waiter lists before anyone can block
        let cpu_w = online_aps[1];
        spawn("rw-writer", demo_rw_writer, cpu_w, cpu_w, PRIO_NORMAL);
        let n = online_aps.len();
        for i in 0..RW_READERS {
            let cpu_r = online_aps[1 + (i % (n - 1))]; // spread readers across the non-busy APs
            spawn("rw-reader", demo_rw_reader, i, cpu_r, PRIO_NORMAL);
        }
        let cpu_verify = online_aps[n - 1];
        spawn("rw-verify", demo_rw_verifier, cpu_verify, cpu_verify, PRIO_NORMAL);
    } else {
        serial_println!("RWLOCK: SKIPPED (needs >=2 APs; have {})", online_aps.len());
    }

    // AGEREF (M1): witness that the `effective_level` refinement tightens the aging bound. One LOW
    // victim runs the SAME work twice under continuous HIGH-priority load on one AP: phase CTL blocks
    // between iterations (wake re-enqueues at BASE — the old reset-on-dispatch behavior), phase REF
    // yields between iterations (re-enqueue DECAYS one level — the refinement). The refined phase must
    // be measurably faster (re-climbs one level, not from base). Self-calibrating (both phases share
    // the same load/jitter), so it is robust to QEMU timing; a verifier bounds it (watchdog). Pinned
    // to a NON-clock AP so it never perturbs the SLEEPMS/JOINTMO wall-clock witnesses: the middle AP
    // when >=3 exist (only the blocked-heavy RwLock tasks live there — delaying them is watchdog-safe),
    // else the busy AP (its round-robin regression has no timing assert).
    let ageref_ap = if online_aps.len() >= 3 { online_aps[1] } else { online_aps[0] };
    let ageref_verify_ap = online_aps[online_aps.len() - 1];
    for i in 0..AGEREF_LOAD {
        spawn("ageref-load", demo_ageref_load, i, ageref_ap, PRIO_HIGH);
    }
    spawn("ageref-victim", demo_ageref_victim, 0, ageref_ap, PRIO_LOW);
    spawn("ageref-verify", demo_ageref_verifier, ageref_verify_ap, ageref_verify_ap, PRIO_NORMAL);

    // CVCAP (M2): witness a >WAIT_CAPACITY (32) reader RwLock. A writer holds the write lock while
    // CV_READERS (40) readers all pile up blocked on the reader condvar — only possible because the
    // lock reserved its reader queue past 32 via `init_with_reader_capacity`. When the writer releases,
    // notify_all wakes them all; PASS = all finish, no torn read, and the high-water blocked-reader
    // count exceeded 32 (proving the raised capacity was genuinely exercised). Needs >=2 APs.
    if online_aps.len() >= 2 {
        RWL2.init_with_reader_capacity(CV_READER_CAP);
        let n = online_aps.len();
        let cpu_cv = online_aps[n - 1];
        spawn("cv-writer", demo_cvcap_writer, 0, cpu_cv, PRIO_NORMAL);
        for i in 0..CV_READERS {
            let cpu_r = online_aps[i % n]; // spread the 40 readers across every AP
            spawn("cv-reader", demo_cvcap_reader, i, cpu_r, PRIO_NORMAL);
        }
        spawn("cv-verify", demo_cvcap_verifier, cpu_cv, cpu_cv, PRIO_NORMAL);
    } else {
        serial_println!("CVCAP: SKIPPED (needs >=2 APs; have {})", online_aps.len());
    }
}

/// Pack a (cpu, tag-letter) pair into the single `usize` arg the task entry receives.
fn encode(cpu: usize, tag: u8) -> usize {
    (cpu << 8) | tag as usize
}
fn decode(arg: usize) -> (usize, char) {
    ((arg >> 8) & 0xFF, (arg & 0xFF) as u8 as char)
}

/// CPU-bound thread that never yields. It is preempted by the timer; the interleaving of two of
/// these on one CPU is the visible proof that preemption works.
fn demo_busy(arg: usize) {
    let (cpu, tag) = decode(arg);
    for round in 0..6u32 {
        serial_println!("SCHED: [cpu{cpu} busy-{tag}] round {round}");
        // Burn enough cycles to span several quanta so a preemption lands mid-thread.
        let mut acc: u64 = 0;
        for i in 0..40_000_000u64 {
            acc = acc.wrapping_add(i ^ round as u64);
        }
        core::hint::black_box(acc);
    }
    serial_println!("SCHED: [cpu{cpu} busy-{tag}] done");
    DEMO_DONE.fetch_add(1, Ordering::Relaxed);
}

/// RwLock writer: take the exclusive write lock and bump the shared (u64,u64) to an incrementing
/// value NON-atomically — store .0, sleep one tick, then store .1 — so a reader admitted mid-write
/// (a broken lock) would observe a torn .0 != .1. Holding the write lock across the sleep keeps it
/// exclusive throughout, so a correct lock lets NO reader see the torn state.
fn demo_rw_writer(_arg: usize) {
    let cpu = percpu::this_cpu().cpu_index as usize;
    for v in 1..=RW_WRITES {
        {
            let mut g = RWL.write();
            g.0 = v;
            sleep_ticks(1); // straddle the two stores, still holding the exclusive write lock
            g.1 = v;
        } // write guard dropped -> wakes the next writer, or all parked readers
        sleep_ticks(1); // give readers a turn between writes
    }
    serial_println!("SCHED: [cpu{} rw-writer] {} writes done", cpu, RW_WRITES);
    RW_DONE.fetch_add(1, Ordering::Release);
}

/// RwLock reader: repeatedly take a shared read lock, witness reader overlap (CUR/MAX), hold the read
/// section across a short sleep so a co-located reader is admitted concurrently, and assert the two
/// halves match (a torn read => the lock failed to exclude the writer). Read-sharing lets many of
/// these be in their section at once.
fn demo_rw_reader(idx: usize) {
    let cpu = percpu::this_cpu().cpu_index as usize;
    for _ in 0..RW_READS {
        {
            let g = RWL.read();
            let cur = RW_CUR_READERS.fetch_add(1, Ordering::AcqRel) + 1;
            RW_MAX_READERS.fetch_max(cur, Ordering::AcqRel);
            sleep_ticks(2); // hold the read section so another reader overlaps (the sharing witness)
            if g.0 != g.1 {
                RW_TORN.store(true, Ordering::Release); // torn read: the lock admitted us mid-write
            }
            RW_CUR_READERS.fetch_sub(1, Ordering::AcqRel);
        } // read guard dropped
        sleep_ticks(1);
    }
    serial_println!("SCHED: [cpu{} rw-reader {}] {} reads done", cpu, idx, RW_READS);
    RW_DONE.fetch_add(1, Ordering::Release);
}

/// RwLock verifier on the last AP: poll until all readers + the writer finish (or a generous timeout
/// = the watchdog), then print one self-checking line. PASS = all done AND no torn read ever seen; a
/// timeout (self-deadlock / lost wakeup) => FAIL. Reader overlap (max>1) is a soft witness that
/// read-sharing happened — its absence is reported as INCONCLUSIVE, not a FAIL, since CPU-pinned
/// scheduling can serialise readers without the lock being wrong.
fn demo_rw_verifier(cpu: usize) {
    let total = RW_READERS + 1; // RW_READERS readers + the one writer
    let mut waited = 0u64;
    while RW_DONE.load(Ordering::Acquire) < total && waited < 8_000 {
        sleep_ticks(8);
        waited += 8;
    }
    let done = RW_DONE.load(Ordering::Acquire);
    let torn = RW_TORN.load(Ordering::Acquire);
    let maxr = RW_MAX_READERS.load(Ordering::Acquire);
    let pass = done == total && !torn;
    let witness = if pass && maxr <= 1 {
        " (INCONCLUSIVE overlap: readers did not visibly overlap)"
    } else {
        ""
    };
    serial_println!(
        "RWLOCK: [cpu{}] done {}/{}, torn={}, max_concurrent_readers={} => {}{}",
        cpu,
        done,
        total,
        torn,
        maxr,
        if pass { "PASS" } else { "FAIL" },
        witness
    );
    DEMO_DONE.fetch_add(1, Ordering::Relaxed);
}

// ---------------------------------------------------------------------------------------------
// AGEREF demo witness (M1: the `effective_level` aging refinement)
// ---------------------------------------------------------------------------------------------

/// Number of continuous HIGH-priority load tasks that starve the LOW victim on the AGEREF AP.
const AGEREF_LOAD: usize = 2;
/// Iterations the victim runs per phase. Each iteration it gives up the CPU (block in CTL, yield in
/// REF) and must age back up to be redispatched — so this many aging climbs are timed per phase.
const AGEREF_ITERS: u32 = 12;
/// Safety cap (local ticks) on the load spinners, in case the victim ever wedged — they self-stop so
/// the AP is never held forever even if `AGEREF_STOP` were somehow never set.
const AGEREF_LOAD_MAX_TICKS: u64 = 20_000;
/// PASS threshold: the refined (yield/decay) phase must be at most this percent of the control
/// (block/reset) phase. Well below 100 (the refinement roughly halves the re-climb), yet clear of the
/// few-tick block-vs-yield overhead that would make CTL trivially slower even with no refinement.
const AGEREF_MAX_PCT: u64 = 75;

/// Set by the victim when both phases are measured; the load spinners exit and the verifier proceeds.
static AGEREF_STOP: AtomicBool = AtomicBool::new(false);
/// Ticks the CONTROL phase took (block-between-iters → wake re-enqueues at BASE = the old behavior).
static AGEREF_CTL_ELAPSED: AtomicU64 = AtomicU64::new(0);
/// Ticks the REFINED phase took (yield-between-iters → re-enqueue DECAYS one level = the refinement).
static AGEREF_REF_ELAPSED: AtomicU64 = AtomicU64::new(0);
/// Set once the victim has recorded both elapsed measurements (distinguishes "done" from a timeout).
static AGEREF_DONE: AtomicBool = AtomicBool::new(false);

/// Continuous HIGH-priority load: spin so the LOW victim only ever runs by aging up to parity. Never
/// sleeps/yields (that would relieve the starvation pressure); the timer preempts it and `requeue`
/// keeps it at its base HIGH level. Exits when the victim signals `AGEREF_STOP` (or a safety cap).
fn demo_ageref_load(_idx: usize) {
    let start = percpu::this_cpu().ticks.load(Ordering::Relaxed);
    let mut acc: u64 = 0;
    while !AGEREF_STOP.load(Ordering::Acquire) {
        for i in 0..200_000u64 {
            acc = acc.wrapping_add(i);
        }
        core::hint::black_box(acc);
        if percpu::this_cpu().ticks.load(Ordering::Relaxed).wrapping_sub(start) > AGEREF_LOAD_MAX_TICKS {
            break; // safety: never hold the AP forever
        }
    }
    DEMO_DONE.fetch_add(1, Ordering::Relaxed);
}

/// AGEREF victim (PRIO_LOW). Runs the same tiny workload twice under the HIGH load, differing only in
/// how it yields the CPU between iterations — which selects the re-enqueue path being compared:
///   * CONTROL: `sleep_ticks(0)` → the task BLOCKS and is woken via `make_ready`/`push` → re-enqueued
///     at BASE (level 0). Each iteration it must re-climb the FULL distance to parity (the old
///     reset-on-dispatch behavior).
///   * REFINED: `yield_now()` → the task re-enqueues via `requeue` → its effective level DECAYS by one
///     rather than resetting, so it re-climbs at most one level (the refinement).
/// Both phases run back-to-back under identical load, so absolute QEMU timing jitter cancels in the
/// ratio; the refined phase should be markedly faster. Local ticks (this task is CPU-pinned) time each
/// phase. Aging guarantees progress, so it cannot hang — but the verifier still watchdogs it in case a
/// regression broke aging entirely (then it would starve and never set `AGEREF_DONE`).
fn demo_ageref_victim(_arg: usize) {
    let cpu = percpu::this_cpu().cpu_index as usize;

    // CONTROL phase: block between iterations (re-base to base on each wake).
    let t0 = percpu::this_cpu().ticks.load(Ordering::Relaxed);
    for _ in 0..AGEREF_ITERS {
        core::hint::black_box(cpu);
        sleep_ticks(0); // block + immediate wake → push() re-bases to level 0
    }
    let ctl = percpu::this_cpu().ticks.load(Ordering::Relaxed).wrapping_sub(t0);

    // REFINED phase: yield between iterations (decay one level per dispatch).
    let t1 = percpu::this_cpu().ticks.load(Ordering::Relaxed);
    for _ in 0..AGEREF_ITERS {
        core::hint::black_box(cpu);
        yield_now(); // re-enqueue via requeue() → effective_level decays by one
    }
    let refined = percpu::this_cpu().ticks.load(Ordering::Relaxed).wrapping_sub(t1);

    AGEREF_CTL_ELAPSED.store(ctl, Ordering::Release);
    AGEREF_REF_ELAPSED.store(refined, Ordering::Release);
    AGEREF_DONE.store(true, Ordering::Release);
    AGEREF_STOP.store(true, Ordering::Release); // release the load spinners
    DEMO_DONE.fetch_add(1, Ordering::Relaxed);
}

/// AGEREF verifier: poll until the victim finishes both phases (or a generous timeout = the watchdog),
/// then print one self-checking line. PASS = the victim finished AND the refined phase was <=
/// `AGEREF_MAX_PCT`% of the control phase (the refinement measurably tightened the re-climb). A
/// timeout (aging broke → the LOW victim starved forever) => FAIL.
fn demo_ageref_verifier(cpu: usize) {
    let mut waited = 0u64;
    while !AGEREF_DONE.load(Ordering::Acquire) && waited < 12_000 {
        sleep_ticks(16);
        waited += 16;
    }
    let done = AGEREF_DONE.load(Ordering::Acquire);
    let ctl = AGEREF_CTL_ELAPSED.load(Ordering::Acquire);
    let refined = AGEREF_REF_ELAPSED.load(Ordering::Acquire);
    // Refined must be at most AGEREF_MAX_PCT% of control (guard against ctl==0 divide/degenerate).
    let pass = done && ctl > 0 && refined > 0 && refined * 100 <= ctl * AGEREF_MAX_PCT;
    serial_println!(
        "AGEREF: [cpu{}] refined={} ctl={} ticks (refined<={}% ctl), done={} => {}",
        cpu,
        refined,
        ctl,
        AGEREF_MAX_PCT,
        done,
        if pass { "PASS" } else { "FAIL" }
    );
    DEMO_DONE.fetch_add(1, Ordering::Relaxed);
}

// ---------------------------------------------------------------------------------------------
// CVCAP demo witness (M2: Condvar::init_with_capacity → a >32-reader RwLock)
// ---------------------------------------------------------------------------------------------

/// Reader tasks that pile up blocked on ONE RwLock's reader condvar simultaneously — chosen > the
/// default `WAIT_CAPACITY` (32) so the run REQUIRES the raised reservation (else `Condvar::wait`
/// asserts). The whole point of `init_with_capacity`.
const CV_READERS: usize = 40;
/// Reader-condvar reservation for `RWL2` (> `CV_READERS`, since `wait()` asserts `len < capacity`).
const CV_READER_CAP: usize = 48;

/// A second RwLock, reserved past 32 readers via `init_with_reader_capacity`. Same torn-read invariant
/// as `RWL`: `.0 == .1` under the write lock.
static RWL2: RwLock<(u64, u64)> = RwLock::new((0, 0));
/// Set true if any reader saw a torn (.0 != .1) value.
static CV_TORN: AtomicBool = AtomicBool::new(false);
/// Readers that have begun their `read()` attempt (the writer waits for all of them before releasing).
static CV_STARTED: AtomicUsize = AtomicUsize::new(0);
/// Readers currently INSIDE `read()` (i.e. blocked on the reader condvar while the writer holds it).
static CV_WAITING: AtomicUsize = AtomicUsize::new(0);
/// High-water mark of `CV_WAITING` — the witness that >32 readers were simultaneously blocked.
static CV_MAX_WAITING: AtomicUsize = AtomicUsize::new(0);
/// Readers that have finished (the verifier waits for all of them).
static CV_DONE: AtomicUsize = AtomicUsize::new(0);
/// Set by the writer once it HOLDS the write lock — readers wait for this so they are guaranteed to
/// block (rather than racing in before the writer and never contributing to the blocked high-water).
static CV_WRITER_READY: AtomicBool = AtomicBool::new(false);

/// CVCAP writer: take the write lock, publish `CV_WRITER_READY`, then HOLD it (sleeping, so it never
/// hogs a core) until every reader has piled up blocked on the reader condvar — at which point >32 are
/// parked on one condvar, which only the raised reservation permits. Releasing wakes them all at once.
fn demo_cvcap_writer(_arg: usize) {
    let cpu = percpu::this_cpu().cpu_index as usize;
    let mut g = RWL2.write();
    g.0 = 1;
    g.1 = 1; // a consistent value; any torn read a reader sees would mean the lock failed
    CV_WRITER_READY.store(true, Ordering::Release);
    // Hold until all readers have entered read() (bounded, so a lost reader can't hang the writer).
    let mut waited = 0u64;
    while CV_STARTED.load(Ordering::Acquire) < CV_READERS && waited < 8_000 {
        sleep_ticks(4);
        waited += 4;
    }
    sleep_ticks(24); // settle: let the last few readers actually park on the condvar
    drop(g); // release the write lock → notify_all wakes every parked reader
    serial_println!("SCHED: [cpu{} cv-writer] released; {} readers started", cpu, CV_STARTED.load(Ordering::Acquire));
    DEMO_DONE.fetch_add(1, Ordering::Relaxed);
}

/// CVCAP reader: wait for the writer to hold the lock, then take a read lock — which BLOCKS on the
/// reader condvar until the writer releases. `CV_WAITING` tracks how many are blocked at once (its
/// high-water is the >32 witness). On wake, check the value is not torn, then finish.
fn demo_cvcap_reader(_idx: usize) {
    // Wait until the writer holds the lock so we are guaranteed to block (bounded).
    let mut waited = 0u64;
    while !CV_WRITER_READY.load(Ordering::Acquire) && waited < 8_000 {
        sleep_ticks(2);
        waited += 2;
    }
    CV_STARTED.fetch_add(1, Ordering::AcqRel);
    let cur = CV_WAITING.fetch_add(1, Ordering::AcqRel) + 1;
    CV_MAX_WAITING.fetch_max(cur, Ordering::AcqRel);
    let g = RWL2.read(); // blocks on the reader condvar until the writer releases
    CV_WAITING.fetch_sub(1, Ordering::AcqRel);
    if g.0 != g.1 {
        CV_TORN.store(true, Ordering::Release);
    }
    drop(g);
    CV_DONE.fetch_add(1, Ordering::Release);
}

/// CVCAP verifier: poll until all readers finish (or a generous timeout = the watchdog), then print
/// one self-checking line. PASS = all readers finished AND no torn read AND the blocked high-water
/// exceeded 32 (proving the >WAIT_CAPACITY reservation was actually exercised). A timeout => FAIL.
fn demo_cvcap_verifier(cpu: usize) {
    let mut waited = 0u64;
    while CV_DONE.load(Ordering::Acquire) < CV_READERS && waited < 12_000 {
        sleep_ticks(16);
        waited += 16;
    }
    let done = CV_DONE.load(Ordering::Acquire);
    let torn = CV_TORN.load(Ordering::Acquire);
    let maxw = CV_MAX_WAITING.load(Ordering::Acquire);
    let pass = done == CV_READERS && !torn && maxw > WAIT_CAPACITY;
    serial_println!(
        "CVCAP: [cpu{}] done {}/{}, torn={}, max_blocked_readers={} (cap {}, need >{}) => {}",
        cpu,
        done,
        CV_READERS,
        torn,
        maxw,
        CV_READER_CAP,
        WAIT_CAPACITY,
        if pass { "PASS" } else { "FAIL" }
    );
    DEMO_DONE.fetch_add(1, Ordering::Relaxed);
}

// ---------------------------------------------------------------------------------------------
// KERNEL-CLOCK demo witnesses (M2 sleep_ms, M3 join_timeout)
// ---------------------------------------------------------------------------------------------

/// M2 target: sleep this many ms and measure the actual delay against the invariant TSC.
const SLEEP_MS_TARGET: u64 = 100;

/// M2 self-test: sleep a known wall-clock interval via `sleep_ms`, measure the ACTUAL elapsed time
/// against an INDEPENDENT reference (the invariant TSC, read with `now_cycles`, which advances
/// regardless of interrupt delivery), and print a self-checking `=> PASS/FAIL`. The TSC is the right
/// reference precisely because it does NOT derive from the APIC-timer ISR the sleep depends on, so a
/// broken calibration (wrong tick rate) or a lost wake shows up as a wildly wrong measured duration.
///
/// Tolerance is a generous 2x band: under QEMU/TCG the timer-delivery cadence is loose, but a gross
/// miss (uncalibrated tick ~0.8 ms, or a hang) falls well outside it. Cannot hang — the `sleep_ms`
/// bounds it — so no watchdog is needed. If the TSC never calibrated (no PM timer), there is no wall
/// reference, so it reports SKIPPED rather than a meaningless verdict.
fn demo_sleep_ms(_arg: usize) {
    let cpu = percpu::this_cpu().cpu_index as usize;
    let hz = apic::tsc_hz();
    if hz == 0 {
        serial_println!("SLEEPMS: [cpu{}] SKIPPED (TSC uncalibrated; no wall-clock reference)", cpu);
        DEMO_DONE.fetch_add(1, Ordering::Relaxed);
        return;
    }
    let t0 = crate::arch::now_cycles();
    sleep_ms(SLEEP_MS_TARGET);
    let elapsed_ms = (crate::arch::now_cycles().wrapping_sub(t0) as u128 * 1000 / hz as u128) as u64;
    let (lo, hi) = (SLEEP_MS_TARGET / 2, SLEEP_MS_TARGET * 2);
    let pass = (lo..=hi).contains(&elapsed_ms);
    serial_println!(
        "SLEEPMS: [cpu{}] slept {} ms (target {}, tol [{},{}], TSC ref) => {}",
        cpu,
        elapsed_ms,
        SLEEP_MS_TARGET,
        lo,
        hi,
        if pass { "PASS" } else { "FAIL" }
    );
    DEMO_DONE.fetch_add(1, Ordering::Relaxed);
}

// M3 (join_timeout) demo tuning. A "hung" stand-in sleeps far past the joiner's short timeout (so the
// joiner must give up => TimedOut); a "quick" task finishes well within a long timeout (=> Completed).
const JT_TIMEOUT_MS: u64 = 40; // joiner's patience for the hung task
const JT_HANG_MS: u64 = 400; // hung task's lifetime (>> JT_TIMEOUT_MS, so the joiner times out)
const JT_WAIT_MS: u64 = 400; // joiner's patience for the quick task (>> JT_QUICK_MS)
const JT_QUICK_MS: u64 = 15; // quick task's lifetime (<< JT_WAIT_MS, so the joiner sees Completed)

/// A stand-in for a hung / never-returning task: it simply outlives the joiner's timeout. (It does
/// eventually return so it frees within the test window rather than truly leaking — the join side has
/// already observed `TimedOut` long before.)
fn demo_jt_hung(_arg: usize) {
    sleep_ms(JT_HANG_MS);
}

/// A task that finishes promptly, so a join with a generous timeout observes `Completed`.
fn demo_jt_quick(_arg: usize) {
    sleep_ms(JT_QUICK_MS);
}

/// M3 self-test: exercise BOTH `join_timeout` outcomes from one coordinator task. (a) join a hung
/// task with a short timeout — must return `TimedOut` (the whole point: a hung task can't trap the
/// joiner). (b) join a quick task with a generous timeout — must return `Completed`. Both joined
/// tasks are pinned to this CPU, so the coordinator's timed sleeps yield the core to them and the
/// scheduler interleaves all three. PASS = TimedOut AND Completed, exactly. Bounded by both timeouts,
/// so it cannot hang — no watchdog needed.
fn demo_join_timeout(_arg: usize) {
    let cpu = percpu::this_cpu().cpu_index as usize;

    let hung = spawn_joinable("jt-hung", demo_jt_hung, 0, cpu, PRIO_NORMAL);
    let r_hung = hung.join_timeout(crate::arch::ms_to_ticks(JT_TIMEOUT_MS));

    let quick = spawn_joinable("jt-quick", demo_jt_quick, 0, cpu, PRIO_NORMAL);
    let r_quick = quick.join_timeout(crate::arch::ms_to_ticks(JT_WAIT_MS));

    let pass = r_hung == JoinResult::TimedOut && r_quick == JoinResult::Completed;
    serial_println!(
        "JOINTMO: [cpu{}] hung(t/o {}ms)=>{:?}, quick(t/o {}ms)=>{:?} => {}",
        cpu,
        JT_TIMEOUT_MS,
        r_hung,
        JT_WAIT_MS,
        r_quick,
        if pass { "PASS" } else { "FAIL" }
    );
    DEMO_DONE.fetch_add(1, Ordering::Relaxed);
}

/// How many demo tasks have finished (for headless verification).
pub fn demo_done() -> usize {
    DEMO_DONE.load(Ordering::Relaxed)
}

// =================================================================================================
// RENDSTACK — the x86 kernel-stack GUARD and HIGH-WATER instrument (tail block).
// =================================================================================================
//
// WHAT WAS MISSING. Before this arc x86 had no stack instrument of any kind: no guard, no canary,
// no paint, no high-water probe. `spawn_inner` allocated `alloc::vec![0u8; TASK_STACK_SIZE]`, and
// a 16 KiB overflow walked straight out of the bottom of the slab into whatever heap block the
// allocator had placed below it — most often another task's parked frame. Nothing on the wire said
// so. aarch64 has had the paint, the `[u7stk]` probe and the `STACK_REDZONE`/`STACK_HIGHGUARD`
// absorber since U7STK/SHELLUP; this is that method, mirrored.
//
// WHAT CONVICTED THE RENDER TASK. QUARRYX86-2 put `quarry::service()` -> `quarry::open()` — a panel
// read, two VFS `read_dir`s and a surface alloc — on the x86 click-router arm
// (`arch/x86_64/syscall.rs`, the QUARRYX86-2 statement). The two routers that reach it on this arch
// are `kernel_main` (the BOOT stack, which is not a `Task` at all) and `x86_render_service`, which
// was spawned with the blanket 16 KiB. The Pi cured this exact shape on dsktp boot 11 by
// right-sizing to 32 KiB (`PUMP_PATH_STACK_SIZE`, `main.rs`) after `usb-pump` banked a ~176-byte
// preemption frame 256 B BELOW its own low bound and took a core with it.
//
// WHY A POISONED SPAN AND NOT AN UNMAPPED PAGE. The three measured reasons are at [`STACK_GUARD`].
// The short form: these stacks are heap blocks on the firmware's identity map, and
// `linked_list_allocator` writes its free-list node into the start of a freed block — the guard
// would be the first thing `dealloc` touched.
//
// WHAT THE PAIR COSTS. The guard is two volatile byte reads per context switch and 4 KiB of heap
// per task, unconditional, in every x86 image. The high-water paint and probe are `witness`-gated:
// one fill per spawn and one byte scan per ~5 s service dump, so `./arroyo esp-x86` media carries
// neither symbol.

/// RENDSTACK — lay the guard span, and (under `witness`) the high-water paint, on a fresh slab.
/// Called from all three x86 spawn paths before `build_initial_frame`, which is handed the usable
/// span only. The slab arrives zeroed from `alloc::vec![0u8; ..]`, so the non-witness build's
/// usable span keeps exactly the contents it always had.
fn paint_stack(stack: &mut [u8]) {
    stack[..STACK_GUARD].fill(GUARD_FILL);
    #[cfg(feature = "witness")]
    stack[STACK_GUARD..].fill(STACK_POISON);
}

/// RENDSTACK — the guard verdict, `arch/aarch64/sched.rs`'s `guard_state` shape verbatim and for
/// its reason: the whole span is never scanned on a hot path, only its two ends.
///   * bit 0 — the span's TOP byte is no longer [`GUARD_FILL`]: a stack pointer crossed the usable
///     floor and ENTERED the guard. The guard absorbed it; no neighbour was reached.
///   * bit 1 — its BOTTOM byte is gone too: TRAVERSED. The guard is exhausted and the heap block
///     below this stack may already hold a smashed parked frame.
/// Volatile so the pair cannot be hoisted or folded across a switch.
#[inline]
fn guard_state(g: &[u8]) -> u32 {
    let p = g.as_ptr();
    let n = g.len();
    unsafe {
        (if core::ptr::read_volatile(p.add(n - 1)) != GUARD_FILL { 1 } else { 0 })
            | (if core::ptr::read_volatile(p) != GUARD_FILL { 2 } else { 0 })
    }
}

/// RENDSTACK — the `entered` report budget and the id of the last task reported. Both exist because
/// the aarch64 REDZONE arc paid for the lesson on its first armed run and wrote it down
/// (`scheduler.md` §2.y): a breached guard is PERSISTENT STATE, not an event — nothing re-paints it
/// — so one undersized task re-reports on every switch and burns the whole cap on identical lines.
/// Runs of the same task collapse to one line; a DIFFERENT task still reports immediately. The
/// TRAVERSED arm is never rate-limited: it fires once and panics.
static GUARD_REPORTS: AtomicU32 = AtomicU32::new(0);
static GUARD_LAST: AtomicU64 = AtomicU64::new(u64::MAX);

/// RENDSTACK — read the LOW guard of the task that just switched back, and act on it.
///
/// WHERE, and why this site and not the dispatch. The low guard is SINGLE-WRITER: only its owner's
/// SP can reach it, because a neighbour overruns DOWNWARD into the TOP of the slab below and never
/// into a low guard. So switch-in and switch-out sample the same fact and switch-out samples it
/// FIRST — it names the overflower at the hop it offended. It is also the only sample that can see
/// a TRANSIENT dip: a deep chain that returns before the task parks leaves `ctx_rsp` back in range,
/// which is exactly what the aarch64 SPIN-6 bounds test is structurally blind to. This is the
/// aarch64 twin's site (`scheduler.md` §2.y, "Switch-out — the outgoing task's LOW redzone"), for
/// its reasons.
///
/// WHAT IT DOES, graduated, because the two ends of the span mean different things:
///   * ENTERED (bit 0) — the task dipped below its declared floor and the absorber caught it. One
///     rate-limited `:: STACK: … overflow guard hit …` line, and THE TASK CONTINUES. This is a
///     SIZING alarm, not a corruption proof: its parked frame is intact and no neighbour was
///     reached, so killing a healthy task here would trade availability for nothing. It is how the
///     Pi found a fourth mis-sized task (`shell-run`) without losing a boot.
///   * TRAVERSED (bit 1) — the absorber is EXHAUSTED. The heap block below this stack may already
///     hold a smashed parked frame, and resuming its owner means `switch_context` restoring
///     corrupted callee-saved registers and returning into them: on the Pi that was `ELR=0x1228`,
///     a dead core and a wedged panel; on x86 it is a fault taken on a stack the handler cannot
///     itself use — a TRIPLE FAULT and a silent reset with nothing on the wire. So this arm PANICS,
///     NAMED, and that is the outcome this arc exists to make impossible: a named panic is strictly
///     more information than a silent reset, and the capture says WHICH task outgrew WHICH size.
#[inline]
fn stack_guard_check(cpu: usize, raw: *mut Task) {
    // SAFETY: `raw` is this core's just-switched-back task; the `Box::from_raw` that may free it is
    // below this call in `run()`. Fields are read, never written.
    let task = unsafe { &*raw }; stackhigh_near(task); // UNLOCKSTACK (B1092): the 1 KiB line, one byte (witness; no-op otherwise; file tail)
    let st = guard_state(&task.stack[super::stackguard::absorber_lo(task.stack.as_ptr() as u64)..STACK_GUARD]); // SMALLFIX M6: only the ABSORBER above the unmapped page is read (its bytes are mapped).
    crate::stacks::switched_out(task.name, task.id, &task.stack[STACK_GUARD..], st, task.state.load(Ordering::Acquire) == STATE_FINISHED); // STACKFIX (SR10277): the `:: STACKS:` verdict, said before the panic below
    if st == 0 {
        return;
    }
    let usable = task.stack.len() - STACK_GUARD;
    let low = task.stack.as_ptr() as u64 + STACK_GUARD as u64;
    let traversed = st & 2 != 0;
    if traversed
        || (GUARD_LAST.swap(task.id, Ordering::Relaxed) != task.id
            && GUARD_REPORTS.fetch_add(1, Ordering::Relaxed) < 16)
    {
        serial_println!(
            ":: STACK: task={} overflow guard hit sp={:#x} cpu={} id={} low={:#x} size={} guard={} {} ::",
            task.name,
            task.ctx_rsp,
            cpu,
            task.id,
            low,
            usable,
            STACK_GUARD,
            if traversed { "TRAVERSED" } else { "entered" },
        );
    }
    if traversed {
        panic!(
            "STACK: task={} TRAVERSED its {} B guard below a {} B kernel stack — the slab below may \
             already hold a smashed parked frame. Give this task a MEASURED spawn_stack size; never \
             raise TASK_STACK_SIZE",
            task.name, STACK_GUARD, usable,
        );
    }
}

/// RENDSTACK — lifetime high-water of a task's usable stack span, in bytes: the distance from the
/// TOP down to the deepest byte the task ever touched. Found as the length of the UNTOUCHED run of
/// [`STACK_POISON`] starting at the usable base.
///
/// SATURATING, exactly like the aarch64 `stk_probe`: the scan starts AT the usable base, so
/// `high == size` is a LOWER BOUND, never a depth — at that point the guard reading is the one that
/// says how far past the floor it went. A plain byte scan (the aarch64 twin scans words first)
/// because an x86 kernel stack is a `Box<[u8]>` with alignment 1: the allocator is free to hand
/// back a base this side cannot assume is 8-aligned, and an unaligned `read_volatile::<u64>` is UB.
/// The cost is bounded by one pass over the usable span, once per ~5 s service dump.
#[cfg(feature = "witness")]
fn stack_high_water(task: &Task) -> usize {
    let len = task.stack.len() - STACK_GUARD;
    let mut untouched = 0usize;
    unsafe {
        let p = task.stack.as_ptr().add(STACK_GUARD);
        while untouched < len && core::ptr::read_volatile(p.add(untouched)) == STACK_POISON {
            untouched += 1;
        }
    }
    len - untouched
}

/// RENDSTACK — the high-water WITNESS, one line per service dump:
///
/// ```text
/// :: STACK: render high=6208 of 32768 ::
/// ```
///
/// Emitted from the tail of [`emit_load_witness`]. That instrument's PERIODIC caller is the ~5 s
/// gate inside `x86_render_service`, so the current task on that cadence is the render service
/// itself and the line needs no plumbing through `main.rs`; its other two callers (`storm_census`,
/// and the `-prejoin` call on the BSP before it joins the scheduler) are one-shot and are why the
/// line carries the task NAME rather than assuming one. A no-op outside a scheduled task (no
/// `current`, which is exactly the `-prejoin` case), which is what makes it safe to hang off a
/// shared instrument.
#[cfg(feature = "witness")]
fn emit_stack_witness() {
    stackhigh_here(); let cpu = percpu::this_cpu().cpu_index as usize; if !crate::census::on(crate::census::STACK) { return; } // QUIETBOOT (R80): a census, OFF until `census start`.
    let raw = SCHED[cpu].current.load(Ordering::Acquire) as *const Task;
    if raw.is_null() {
        return;
    }
    // SAFETY: the task running on THIS core; nothing can free its Box underneath us.
    let task = unsafe { &*raw };
    serial_println!(
        ":: STACK: {} high={} of {} ::",
        task.name,
        stack_high_water(task),
        task.stack.len() - STACK_GUARD
    );
}

// ── SMPLOAD (rmbp-ledger B227; flight 15 §2: "smp is still weird though. seems like it should spread the
// load better") ────────────────────────────────────────────────────────────────────────────────────
// The per-core numbers have been on the wire for weeks (`[schedx86] load`, every ~5 s) and nothing
// judged them: no spec pinned the line and the line carries no verdict, so Peter's glass and the wire
// could not be compared. This line is the VERDICT over the same counters, once per ~10 s: the busy
// percent per tracked core, the run-queue depth per core, the migrations since the previous sample,
// and FAIL when the skew Peter named — one core above 80% while another sits below 20% — holds for two
// consecutive samples (one sample is a burst; two is the scheduler declining to spread it). It rides the
// depth line's gate in `main.rs` beside `emit_load_witness` and adds no snapshot of its own beyond the
// one `core_load` already takes. Prep: docs/dev/evidence/rmbp-0924/prep/SMPLOAD.md.
static SMPLOAD_LAST_MS: AtomicU64 = AtomicU64::new(0);
static SMPLOAD_LAST_MOVES: AtomicU64 = AtomicU64::new(0);
static SMPLOAD_SKEW_STREAK: AtomicU32 = AtomicU32::new(0);
const SMPLOAD_PERIOD_MS: u64 = 10_000;
const SMPLOAD_HI: u32 = 80;
const SMPLOAD_LO: u32 = 20;

/// The pure verdict, unit-tested by `smpload_selftest`: `(skewed_now, streak_after)` for one sample.
/// SKEW is not "one core busy while another idles" — a single render task legitimately pegs one core
/// (the first QEMU run: `busy=[0,1,100,100,0,99]` with every run queue empty, the compositor, nothing
/// to spread). Skew is WORK WAITING behind a pegged core while another core idles with nothing queued:
/// a core above `SMPLOAD_HI` with a STEALABLE waiter (`waitq >= 1`; a pinned waiter is a pin contract, not
/// a spreading failure) and a core below `SMPLOAD_LO` with an empty queue.
pub fn smpload_judge(busy: &[Option<u32>], waitq: &[usize], streak_before: u32) -> (bool, u32) {
    let mut hot_waiting = false;
    let mut idle_empty = false;
    for (c, p) in busy.iter().enumerate() {
        let Some(p) = p else { continue };
        let q = waitq.get(c).copied().unwrap_or(0);
        if *p > SMPLOAD_HI && q >= 1 { hot_waiting = true; }
        if *p < SMPLOAD_LO && q == 0 { idle_empty = true; }
    }
    let skewed = hot_waiting && idle_empty;
    (skewed, if skewed { streak_before + 1 } else { 0 })
}

/// `:: SMPLOAD: t=<s> cpus=N busy=[p0,p1,…] runq=[…] stealable=[…] migr=<n> streak=<k> skewed=<0|1> -> PASS|FAIL ::`
pub fn emit_smpload_witness() {
    use core::fmt::Write;
    let now = crate::arch::ms();
    if now.saturating_sub(SMPLOAD_LAST_MS.load(Ordering::Relaxed)) < SMPLOAD_PERIOD_MS { return; }
    SMPLOAD_LAST_MS.store(now, Ordering::Relaxed); if !crate::census::on(crate::census::SMPLOAD) { return; } // QUIETBOOT (R80): a census, OFF until `census start`.
    let n = meter_cpu_count();
    let mut busy: [Option<u32>; MAX_CPUS] = [None; MAX_CPUS];
    let mut runq = [0usize; MAX_CPUS];
    let mut waitq = [0usize; MAX_CPUS];
    x86_64::instructions::interrupts::without_interrupts(|| {
        for c in 0..n {
            let ld = core_load(c);
            busy[c] = if ld.tracked { Some(ld.busy_pct_recent) } else { None };
            runq[c] = run_queue_len(c);
            waitq[c] = run_queue_stealable(c);
        }
    });
    let (moves, _) = steal_counters();
    let migr = moves.saturating_sub(SMPLOAD_LAST_MOVES.swap(moves, Ordering::Relaxed));
    let (skewed, streak) = smpload_judge(&busy[..n], &waitq[..n], SMPLOAD_SKEW_STREAK.load(Ordering::Relaxed));
    SMPLOAD_SKEW_STREAK.store(streak, Ordering::Relaxed);
    let mut w = LineBuf::new();
    let _ = write!(w, ":: SMPLOAD: t={} cpus={} busy=[", now / 1000, n);
    for c in 0..n {
        let _ = write!(w, "{}", if c == 0 { "" } else { "," });
        match busy[c] { Some(p) => { let _ = write!(w, "{}", p); } None => { let _ = write!(w, "--"); } }
    }
    let _ = write!(w, "] runq=[");
    for c in 0..n { let _ = write!(w, "{}{}", if c == 0 { "" } else { "," }, runq[c]); }
    let _ = write!(w, "] stealable=[");
    for c in 0..n { let _ = write!(w, "{}{}", if c == 0 { "" } else { "," }, waitq[c]); }
    let _ = write!(w, "] migr={} streak={} skewed={} -> {} ::", migr, streak, skewed as u8, if streak >= 2 { "FAIL" } else { "PASS" });
    serial_println!("{}", w.as_str());
}

/// SMPLOAD fixture (witness): the pure verdict on five shapes — flat, one pegged core with empty queues
/// (PASS: a single task cannot be spread), work waiting behind a hot core once (streak 1) and twice (FAIL),
/// an untracked core ignored. Go-red: `smpload_judge` returning `streak_before`
/// unchanged on a skewed sample never reaches 2.
#[cfg(feature = "witness")]
pub fn smpload_selftest() {
    static DONE: AtomicBool = AtomicBool::new(false); if crate::tests::defer("smpload", smpload_selftest) { return; } // QUIETBOOT (R80): a boot witness — `tests smpload` fires it.
    if DONE.swap(true, Ordering::Relaxed) { return; }
    let flat = smpload_judge(&[Some(40), Some(35), Some(50), Some(45)], &[0, 0, 0, 0], 0);          // spread: PASS
    let pegged = smpload_judge(&[Some(95), Some(10), Some(30), Some(30)], &[0, 0, 0, 0], 0);        // one task, nothing queued: PASS (the compositor's shape)
    let burst = smpload_judge(&[Some(95), Some(10), Some(30), Some(30)], &[1, 0, 0, 0], 0);         // work waiting behind the hot core, one sample: streak 1
    let twice = smpload_judge(&[Some(95), Some(10), Some(30), Some(30)], &[2, 0, 0, 0], 1);         // second sample: FAIL at 2
    let untracked = smpload_judge(&[Some(95), None, Some(30), Some(30)], &[1, 0, 0, 0], 0);         // the idle core is untracked: not judged
    let ok = flat == (false, 0) && pegged == (false, 0) && burst == (true, 1) && twice == (true, 2) && untracked == (false, 0);
    serial_println!(
        ":: SMPLOAD-JUDGE: flat={}/{} pegged={}/{} burst={}/{} twice={}/{} untracked={}/{} fail_at=2 -> {} ::",
        flat.0 as u8, flat.1, pegged.0 as u8, pegged.1, burst.0 as u8, burst.1, twice.0 as u8, twice.1, untracked.0 as u8, untracked.1, if ok { "PASS" } else { "FAIL" }
    );
}

/// SMPLOAD: READY tasks on `cpu`'s queue that an idle core is ALLOWED to take (`steal_ok`) — `census`'s
/// `ready - pinned`. A pinned waiter behind a pegged core is a pin contract, not a spreading failure,
/// and the first QEMU runs read exactly that during the fixture battery (`runq=1` behind a 100% core
/// while two cores idled: the pinned self-test spinner). Witness-rate only, like `census`.
pub fn run_queue_stealable(cpu: usize) -> usize {
    if cpu >= MAX_CPUS { return 0; }
    let (ready, pinned) = rq_masked(cpu, |q| q.census());
    ready.saturating_sub(pinned)
}

/// ACTIVITY (R75) — the cumulative count of tasks the work-stealer has moved between cores since boot
/// (the SMPLOAD witness's `migr=` is the per-window delta of this). One relaxed load.
pub fn migrations_total() -> u64 {
    STEAL_MOVES.load(Ordering::Relaxed)
}

/// PROFILE2 (rmbp-ledger B340, M1): `[low, top)` of the stack of the task dispatched on THIS core, or
/// `None` outside a scheduled task. The sampler's frame walk bounds every frame pointer by it before a
/// single dereference. Called from the timer ISR (IF=0), so the same-core read of `current` cannot race
/// its own scheduler's reclaim (the `current_name` shape). `low` is past the guard.
pub fn current_stack_bounds() -> Option<(u64, u64)> {
    let cpu = percpu::this_cpu().cpu_index as usize;
    if cpu >= MAX_CPUS {
        return None;
    }
    let raw = SCHED[cpu].current.load(Ordering::Acquire) as *const Task;
    if raw.is_null() {
        return None;
    }
    // SAFETY: this core's own current task, read with interrupts masked; fields are only read.
    let st = unsafe { &(*raw).stack };
    let base = st.as_ptr() as u64;
    Some((base + STACK_GUARD as u64, base + st.len() as u64))
}

/// PROFILE2 (B340): a dispatching core other than this one (lowest index), or [`CPU_AUTO`] on a
/// single-core machine — `tests prof2` places its load task off the shell's core, which a busy-waiting
/// shell would otherwise starve.
pub fn other_dispatching_cpu() -> usize {
    let here = percpu::this_cpu().cpu_index as usize; if let Some(w) = (0..MAX_CPUS).map_while(super::smp::worker_cpu).find(|&c| c != here && cpu_dispatching(c)) { return w; } // CLOCKCORE (B397): a worker-pool core first — never the BSP/render core when a worker exists
    (0..MAX_CPUS).find(|&c| c != here && cpu_dispatching(c)).unwrap_or(CPU_AUTO)
}

// ── SMALLFIX M6 — STACKGUARD (B380): the scheduler's half of the unmapped guard page (`stackguard.rs`) ──────

impl Drop for Task {
    /// The guard page is made PRESENT again before the slab goes back to the heap: the allocator writes its
    /// free-list node at the block's start, which may be inside the guard page.
    fn drop(&mut self) {
        stackhigh_drop(self); super::stackguard::disarm(self.stack.as_ptr() as u64); // UNLOCKSTACK (B1092): STACKHIGH reads the ending task's high first (file tail)
    }
}

/// `(slab base, slab len)` of the task current on `cpu` (the caller's own core, IF=0: the fault path).
pub fn current_slab(cpu: usize) -> Option<(u64, usize)> {
    current_named_slab(cpu).map(|(_, b, l)| (b, l))
}

/// `(name, slab base, slab len)` of the task current on `cpu`.
pub fn current_named_slab(cpu: usize) -> Option<(&'static str, u64, usize)> {
    if cpu >= MAX_CPUS {
        return None;
    }
    let raw = SCHED[cpu].current.load(Ordering::Acquire) as *const Task;
    if raw.is_null() {
        return None;
    }
    // SAFETY: this core's own current task; nothing frees it while it is current.
    let t = unsafe { &*raw };
    Some((t.name, t.stack.as_ptr() as u64, t.stack.len()))
}

/// Re-lay [`GUARD_FILL`] over the current task's absorber (the overflow path, before `exit`).
pub fn stack_repaint_absorber(cpu: usize) {
    stackhigh_overflow(cpu); if let Some((_, base, len)) = current_named_slab(cpu) { // UNLOCKSTACK (B1092): the overflow row before the absorber is re-laid (file tail)
        let lo = super::stackguard::absorber_lo(base);
        if lo < STACK_GUARD && STACK_GUARD <= len {
            // SAFETY: the absorber is mapped and belongs to the task being abandoned (we run at its slab's top).
            unsafe { core::ptr::write_bytes((base as *mut u8).add(lo), GUARD_FILL, STACK_GUARD - lo) };
        }
    }
}

/// High mark of a slab's usable span (the `witness` paint), or `None` in a build without it.
pub fn slab_high(base: u64, len: usize) -> Option<usize> {
    #[cfg(feature = "witness")]
    {
        let usable = len.saturating_sub(STACK_GUARD);
        let mut untouched = 0usize;
        // SAFETY: the caller holds the guard registry lock, so the slab cannot be freed under the scan.
        unsafe {
            let p = (base as *const u8).add(STACK_GUARD);
            while untouched < usable && core::ptr::read_volatile(p.add(untouched)) == STACK_POISON {
                untouched += 1;
            }
        }
        Some(usable - untouched)
    }
    #[cfg(not(feature = "witness"))]
    {
        let _ = (base, len);
        None
    }
}

/// WINDOWCAP3 (rmbp-ledger B399): allocate this file's per-slot rows for slot `s` at its claim (process
/// context), so the dispatcher's later reads never allocate.
pub fn slot_tables_warm(s: usize) {
    USER_SPACE_REFS.warm(s);
    SLOT_DOOMED.warm(s);
}

// ── SHELLTASK2 (rmbp-ledger B474) ─────────────────────────────────────────────────────────────────────
/// [`spawn_stack`] carrying a TEARDOWN-1 [`KillSwitch`]: a KERNEL task the kernel may retire. `kill.request()`
/// retires it at its next preemption, yield or sleep park (`run()`'s READY arm, `park_blocked`'s PARK_SLEEP arm —
/// the same `reap_killed` a ring-3 task gets); `kill.is_reaped()` confirms. The reap runs no `Drop` on the task's
/// frames: the caller frees what it held (`sync::release_task`, STACKGUARD3 B832's one release). Returns the task id.
pub fn spawn_stack_killable(
    name: &'static str,
    entry: fn(usize),
    arg: usize,
    target_cpu: usize,
    priority: u8,
    stack_bytes: usize,
    kill: Arc<KillSwitch>,
) -> u64 {
    spawn_inner(name, entry, arg, target_cpu, priority, stack_bytes, None, Some(kill))
}

// ── KVMLAT (rmbp-ledger B574, arc row B614) — what a core with NO current task is doing, by name. FILE-TAIL append. ─────
// QEMUIMAGE26's HIDSTALL read `holders=3 hold_worst_ms=11 hold_worst=?` and the census `[hid] stall census holder=? n=13
// worst_ms=11`: the pump core's late tick (`sync::pump_core_hold`) found `current_name()` = None, i.e. `run()`'s own
// context — between two tasks (IF=0: the switch-back, the free, the requeue, `try_steal`) or idle in `enable_and_hlt`
// (IF=1). The two are different facts: a masked switch is this kernel's hold; a late tick while HALTED with IF=1 is
// no hold of this kernel at all (on metal it cannot happen; under KVM it is a vCPU the host did not run). `idle_since_ms`
// is set before the idle arm's `try_steal` and cleared at the next dispatch (`run()`), so it splits them.

/// The name a holder census gives `cpu`'s scheduler context when no task is current: `sched:idle` (the idle arm:
/// `try_steal`, then `hlt`) or `sched:switch` (between tasks). Atomics only (the tick ISR calls it).
pub fn between_word(cpu: usize) -> &'static str {
    match SCHED.get(cpu) {
        Some(s) if s.idle_since_ms.load(Ordering::Relaxed) != 0 => "sched:idle",
        _ => "sched:switch",
    }
}

// ─────────────────────────────────────────────────────────────────────────────────────────────
// GATESTEAL (rmbp-ledger B657) — RE-HOME A DEAD CORE'S PINNED TASKS, FROM A LIVE CORE.
// ─────────────────────────────────────────────────────────────────────────────────────────────
//
// Flight 35 (f35-boot1.log 21:32:42, f35-boot3.log 22:04:01): WCSER-STEAL declared the SERVICE core
// (c7) dead and published it to the `COMP_DEAD_CORE` mailbox; the mailbox's only consumer
// (`render_rehome_service`) runs ON the usb-pump, on c7, so the death was published to a corpse and
// every task pinned to c7 — `usb-pump`, `xhci-poll`, `ehci-hid`, `smc-batt` — stayed on a core the
// steal had named dead: USB input and the serial door ride them, and the glass died while the wire
// lived. The pump WATCH (`sessionwedge::look`, a sibling core) now reads the steal's gauges and calls
// [`rehome_dead_core`] from a live core.
//
// THE MECHANISM IS THE STEAL'S OWN. `try_steal` re-homes a task by rewriting `task.cpu`, `migrations`
// and `migrate_ms` and pushing the Box it exclusively owns on the thief's queue (step 3 above,
// `RunQueue::push` + `poke_for`, the `make_ready` shape). [`rehome_dead_core`] does exactly that for
// EVERY task in `RUN_QUEUES[dead]` and `SLEEPERS[dead]`: the pin contract (`Task::steal_ok`) is a
// placement promise, and a core the steal declared dead cannot keep it — a pinned task on a dead core is
// a dead task, so the pin is void there and nowhere else (`steal_one`'s filter is untouched; an idle
// thief still never takes a pinned task). A SLEEPER's deadline is in the parking core's local tick
// domain (the SMPBAL note above: "do not helpfully migrate sleepers" — from a LIVE victim), so it is
// re-based: `live_ticks + (deadline - dead_ticks)`, and the live core's `drain_due_sleepers` wakes it
// on its own tick. One lock at a time, each released before the next is taken, IF masked for the
// run-queue lock contract.
//
// WHAT CANNOT BE MOVED, said rather than hidden: the task CURRENT on the dead core is in no queue
// (`SCHED[dead].current` owns it) and no other core may touch a running task's Box; `Rehomed::current`
// names it and the caller retries while that is the task it wants (a pump that sleeps between its
// passes is caught in `SLEEPERS` on the next look; one parked for good is named on the wire). A
// cooperative ring-3 task is never moved onto core 0 (the clock-core rule `pick_cpu` and `steal_one`
// share); it is left on the dead queue and counted in `left`.
//
// The SERVICE-core deadlock rule (`try_steal`'s one exclusion) FOLLOWS the pump: the caller
// re-publishes the split (`smp::publish_sched_split(render, live)`) so `try_steal` never steals from
// the pump's new home and `xhci_worker_cpu` never co-locates a preemptible XHCI_CONTROLLER taker with
// it. The dead core is PARKED BY NAME: [`note_dead_core`] latches it and `pick_cpu` /
// `sibling_online_cpu` skip it (folds above), so nothing is ever placed on it again this boot; it is
// never removed from `ONLINE_MASK` (a core that is in fact alive — QEMU's fixture — keeps dispatching
// what it already holds and takes nothing new).

/// GATESTEAL — cores the compositor steal declared dead and the watch has parked by name. Latched for
/// the boot; a bitmask so the placement folds cost one load.
static DEAD_CORES: AtomicU64 = AtomicU64::new(0);

/// GATESTEAL — park `cpu` by name: no placement, no sibling choice lands on it again this boot.
pub fn note_dead_core(cpu: usize) {
    if cpu < 64 {
        DEAD_CORES.fetch_or(1u64 << cpu, Ordering::Relaxed);
    }
}

/// GATESTEAL — is `cpu` parked by name?
pub fn is_dead_core(cpu: usize) -> bool {
    cpu < 64 && DEAD_CORES.load(Ordering::Relaxed) & (1u64 << cpu) != 0
}

/// GATESTEAL — what one [`rehome_dead_core`] moved: ready tasks, sleeping tasks, the tasks it had to
/// leave (cooperative ring-3 onto core 0), and the id of the task that was CURRENT on the dead core
/// (in no queue; nobody can move it).
pub struct Rehomed {
    pub ready: u32,
    pub sleeping: u32,
    pub left: u32,
    pub current: Option<u64>,
    /// GATESTEAL2 (B667): the registered SINGLETON lived on the dead core in no queue (its CURRENT task, or parked on a
    /// wait queue) and was restarted at its loop head on `live` ([`singleton_restart`]); `current` then names the
    /// superseded tid and `restarted` the fresh one.
    pub moved_current: bool,
    pub restarted: Option<u64>,
}

/// GATESTEAL — the thief's step 3 for a task leaving a dead core: home, migration count, residency clock.
fn rehome_fields(task: &mut Task, live: usize, now_ms: u64) {
    task.cpu = live as u32;
    task.migrations = task.migrations.saturating_add(1);
    task.migrate_ms = now_ms;
}

/// GATESTEAL — move every ready and sleeping task on `dead` to `live` (see the block above). Returns
/// what moved and what could not. A no-op (all zeros, `current: None`) when `dead`/`live` are out of
/// range, equal, or `live` does not dispatch — the caller chose badly and nothing is touched.
pub fn rehome_dead_core(dead: usize, live: usize) -> Rehomed {
    let mut r = Rehomed { ready: 0, sleeping: 0, left: 0, current: None, moved_current: false, restarted: None };
    let sgl = SGL_TID.load(Ordering::Acquire);
    let mut sgl_moved = false;
    if dead >= MAX_CPUS || live >= MAX_CPUS || dead == live || !cpu_dispatching(live) {
        return r;
    }
    let now_ms = crate::arch::ms(); let hid = hid_rehome_cpu(dead, live); let mut hid_to: Option<usize> = None; // GATESTEALWORKERCORE (B1029): the `hid-pump` leaves a dead core apart from the worker core (body at the file tail; asked before the masked section: `xhci_worker_cpu` allocates)
    let dead_ticks = percpu::cpu(dead).map_or(0, |p| p.ticks.load(Ordering::Relaxed));
    let live_ticks = percpu::cpu(live).map_or(0, |p| p.ticks.load(Ordering::Relaxed));
    x86_64::instructions::interrupts::without_interrupts(|| {
        // READY tasks: highest level first, one lock held at a time; a cooperative ring-3 task may not
        // land on the clock core, so it goes back on the dead queue and is counted as left.
        let mut keep: alloc::vec::Vec<Box<Task>> = alloc::vec::Vec::new();
        loop {
            let took = RUN_QUEUES[dead].lock().pop_highest();
            let Some(mut task) = took else { break };
            if live == 0 && task.is_cooperative_user() {
                keep.push(task);
                continue;
            }
            let dst = hid_dst(task.name, hid, live, &mut hid_to); rehome_fields(&mut task, dst, now_ms); // GATESTEALWORKERCORE (B1029): `dst` is `live` for every task but the hid pump
            sgl_moved |= task.id == sgl;
            let prio = task.priority;
            RUN_QUEUES[dst].lock().push(task);
            poke_for(dst, prio);
            r.ready += 1;
        }
        for task in keep.drain(..) {
            r.left += 1;
            RUN_QUEUES[dead].lock().push(task);
        }
        // SLEEPERS: the deadline is re-based from the dead core's tick domain to the live core's.
        let mut keep_s: alloc::vec::Vec<Sleeper> = alloc::vec::Vec::new();
        loop {
            let took = SLEEPERS[dead].lock().pop_front();
            let Some(Sleeper { deadline, mut task }) = took else { break };
            if live == 0 && task.is_cooperative_user() {
                keep_s.push(Sleeper { deadline, task });
                continue;
            }
            let dst = hid_dst(task.name, hid, live, &mut hid_to); rehome_fields(&mut task, dst, now_ms); // GATESTEALWORKERCORE (B1029): as the READY loop
            sgl_moved |= task.id == sgl;
            let left = deadline.saturating_sub(dead_ticks);
            let dst_ticks = if dst == live { live_ticks } else { percpu::cpu(dst).map_or(live_ticks, |p| p.ticks.load(Ordering::Relaxed)) }; SLEEPERS[dst].lock().push_back(Sleeper { deadline: dst_ticks.saturating_add(left), task }); // GATESTEALWORKERCORE (B1029): re-based on the destination core's tick domain
            r.sleeping += 1;
        }
        for s in keep_s.drain(..) {
            r.left += 1;
            SLEEPERS[dead].lock().push_back(s);
        }
    });
    let cur = SCHED[dead].current_tid.load(Ordering::Relaxed); #[cfg(feature = "tickless")] { poke_cpu(live); if let Some(h) = hid_to { poke_cpu(h); } } // TICKLESS (B765): the moved sleepers' deadlines may be nearer than the live core's armed one-shot; the IPI makes it re-arm. LINE-NEUTRAL fold, code first
    if cur != 0 {
        r.current = Some(cur);
    }
    // GATESTEAL2 (B667) M1: the registered singleton (the usb-pump) on the dead core and in no queue it could be moved
    // from — its CURRENT task, or PARKED on a wait queue (flight 36 boot 1: `current=-1`, the pump in neither queue) —
    // is restarted at its loop head on `live`. Never a frame move: see the block at [`singleton_restart`].
    let was = if cur != 0 && cur == sgl { "running" } else { "parked" };
    if sgl != 0 && !sgl_moved && SGL_HOME.load(Ordering::Acquire) == dead {
        if let Some((old, new)) = singleton_restart(dead, live) {
            r.current = Some(old);
            r.moved_current = true;
            r.restarted = Some(new); if cur == old { singleton_dead_note(dead, old); } // PUMPPARK (B839) M3: only an instance CURRENT on the core the steal declared dead is noted; a parked one (a wait queue may post it) is a revenant. LINE-NEUTRAL fold, code first
        }
    }
    serial_println!(
        ":: [smpbal] rehome dead=c{} live=c{} ready={} sleeping={} left={} current={} moved_current={} was={} new={} pump={} (GATESTEAL B657: the pin contract is void on a core the steal declared dead; GATESTEAL2 B667: the singleton in no queue restarts at its loop head) ::",
        dead,
        live,
        r.ready,
        r.sleeping,
        r.left,
        r.current.map_or(-1i64, |t| t as i64),
        r.moved_current as u8,
        if r.moved_current { was } else { "-" },
        r.restarted.map_or(-1i64, |t| t as i64),
        HidPumpWord(hid_to, live)
    );
    r
}

// ── FPU (rmbp-ledger B666): the x87/SSE context of every ring-3 task — ONE mechanism for both kinds ──────────
//
// The kernel target (`unaos/x86_64-unaos.json`) is soft-float with MMX/SSE off, so no kernel code touches the x87/XMM
// file or MXCSR: what a ring-3 task left there is still there when the scheduler runs. EAGER: `dispatch` (the one
// dispatch site in `run`, IF=0, before the switch in) sets CR4.OSFXSR and `fxrstor64`s the incoming ring-3 task's
// image; `switch_out` (the first statement after any task returns to the scheduler: yield, preempt, block, exit; IF=0;
// the Task box still live) `fxsave64`s it and loads the initial image, so no x87/XMM residue reaches the next task.
// Lazy CR0.TS/#NM is not used: there is no #NM handler (interrupts.rs wires #MF/#XM only), and the U2.5 first-entry
// `fninit` scrub in `user_task_trampoline` runs at CPL 0, where TS would itself trap. The SYSCALL stub
// (`unaos_syscall_entry`, syscall.rs) moves GPRs only and calls soft-float Rust: a syscall that does not block leaves
// XMM/MXCSR/x87 untouched; one that blocks or yields goes through `switch_out`. FXSAVE, not XSAVE: CR4.OSXSAVE and
// XCR0 stay clear, so AVX/VEX is a clean #UD and the ring-3 target enables sse,sse2 only.
// A UnaOS ring-3 task (and SYS_THREAD_SPAWN thread) keeps its image in `Task::fpu`; a Linux-ABI task keeps the
// LINUXABI3 slot keyed by PML4/thread (fork copies it before the child task exists) — `linuxabi::fpu` calls these
// primitives and owns only its table.
pub mod fpu {
    use super::Task;
    use crate::arch::gdt::MAX_CPUS;
    use core::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};

    const CR0_MP: u64 = 1 << 1;
    const CR0_EM: u64 = 1 << 2;
    const CR0_TS: u64 = 1 << 3;
    const CR0_NE: u64 = 1 << 5;
    const CR4_OSFXSR: u64 = 1 << 9;
    const CR4_OSXMMEXCPT: u64 = 1 << 10;
    /// Initial MXCSR: every SSE exception masked, round-to-nearest, no flags (Linux's too).
    pub const MXCSR_INIT: u32 = 0x1F80;
    /// The context size every ring-3 task owns.
    pub const CTX_BYTES: usize = core::mem::size_of::<FpuArea>();

    /// One FXSAVE image (Intel SDM Vol. 1 §10.5.1): 512 bytes, 16-aligned.
    #[repr(C, align(16))]
    pub struct FpuArea(pub [u8; 512]);
    const _: () = assert!(core::mem::size_of::<FpuArea>() == 512 && core::mem::align_of::<FpuArea>() == 16);

    impl FpuArea {
        /// The initial FP state as an FXSAVE image: FCW 0x37F (all x87 exceptions masked, 64-bit precision), empty
        /// tags, MXCSR 0x1F80, every register zero.
        pub const INIT: FpuArea = {
            let mut a = [0u8; 512];
            a[0] = 0x7F;
            a[1] = 0x03;
            a[24] = (MXCSR_INIT & 0xFF) as u8;
            a[25] = (MXCSR_INIT >> 8) as u8;
            FpuArea(a)
        };
    }
    /// The scrub image `switch_out` loads (an address for `fxrstor64`).
    pub static INIT: FpuArea = FpuArea::INIT;

    /// Per core: the `Task::fpu` whose state is LIVE in this core's registers (0 = none — a kernel task, or a Linux
    /// task whose live state the LINUXABI3 table tracks).
    static LIVE: [AtomicU64; MAX_CPUS] = [const { AtomicU64::new(0) }; MAX_CPUS];
    /// Per core: shadow of CR4.OSFXSR as last written here (exact once `core_init` ran); one-time CR0/CR4 init done.
    static CR4_ON: [AtomicBool; MAX_CPUS] = [const { AtomicBool::new(false) }; MAX_CPUS];
    static CORE_INIT: [AtomicBool; MAX_CPUS] = [const { AtomicBool::new(false) }; MAX_CPUS];

    /// UnaOS ring-3 images saved / restored (the Linux box counts its own in `linuxabi::fpu`).
    pub static SAVES: AtomicU64 = AtomicU64::new(0);
    pub static RESTORES: AtomicU64 = AtomicU64::new(0);
    /// CR4.OSFXSR writes after a core's init (only a slotless Linux task clears it now).
    pub static CR4_FLIPS: AtomicU64 = AtomicU64::new(0);

    /// FXSR + SSE + SSE2 (CPUID.1:EDX bits 24/25/26) — every x86_64 part has them; checked anyway, fail closed.
    pub fn supported() -> bool {
        // 0 = not probed, 1 = yes, 2 = no. Cached: CPUID is serialising (and a VM exit under a hypervisor).
        static PROBE: AtomicU8 = AtomicU8::new(0);
        match PROBE.load(Ordering::Relaxed) {
            1 => true,
            2 => false,
            _ => {
                let ok = core::arch::x86_64::__cpuid(1).edx & (7 << 24) == 7 << 24;
                PROBE.store(if ok { 1 } else { 2 }, Ordering::Relaxed);
                ok
            }
        }
    }

    #[inline(always)]
    pub unsafe fn fxsave(a: *mut FpuArea) {
        unsafe { core::arch::asm!("fxsave64 [{}]", in(reg) a, options(nostack, preserves_flags)) };
    }

    #[inline(always)]
    pub unsafe fn fxrstor(a: *const FpuArea) {
        unsafe { core::arch::asm!("fxrstor64 [{}]", in(reg) a, options(nostack, preserves_flags, readonly)) };
    }

    /// Once per core, before the first ring-3 FP image is loaded there: CR0.MP|NE set, EM|TS clear (native x87 errors,
    /// no #NM), CR4.OSXMMEXCPT|OSFXSR set (SSE on, unmasked SSE exceptions as #XM). The AP trampoline leaves CR4 = PAE
    /// only and the BSP keeps firmware's, so the shadow is made exact here rather than assumed.
    pub fn core_init(cpu: usize) {
        if cpu >= MAX_CPUS || CORE_INIT[cpu].load(Ordering::Relaxed) || !supported() {
            return;
        }
        use x86_64::registers::control::{Cr0, Cr4};
        unsafe {
            let cr0 = Cr0::read_raw() as u64;
            Cr0::write_raw(((cr0 | CR0_MP | CR0_NE) & !(CR0_EM | CR0_TS)) as _);
            Cr4::write_raw((Cr4::read_raw() as u64 | CR4_OSXMMEXCPT | CR4_OSFXSR) as _);
        }
        CR4_ON[cpu].store(true, Ordering::Relaxed);
        CORE_INIT[cpu].store(true, Ordering::Relaxed);
    }

    /// Set or clear CR4.OSFXSR on this core (one write per change, shadowed).
    pub fn set_osfxsr(cpu: usize, on: bool) {
        if cpu >= MAX_CPUS || CR4_ON[cpu].load(Ordering::Relaxed) == on || (on && !supported()) {
            return;
        }
        use x86_64::registers::control::Cr4;
        unsafe {
            let cr4 = Cr4::read_raw() as u64;
            Cr4::write_raw((if on { cr4 | CR4_OSFXSR } else { cr4 & !CR4_OSFXSR }) as _);
        }
        CR4_ON[cpu].store(on, Ordering::Relaxed);
        CR4_FLIPS.fetch_add(1, Ordering::Relaxed);
    }

    /// Cores whose CR4.OSFXSR is set (by the shadow) — the `tests fpu` detail line.
    pub fn osfxsr_cores() -> usize {
        CR4_ON.iter().filter(|b| b.load(Ordering::Relaxed)).count()
    }

    /// `user_task_trampoline`'s entry pad: 8 for a UnaOS program (enter as if called), 0 for a Linux-ABI task.
    pub fn entry_pad(name: &str) -> u64 {
        #[cfg(feature = "linuxabi")]
        if name == crate::arch::linuxabi::TASK_NAME {
            return 0;
        }
        let _ = name;
        8
    }

    /// The scheduler's dispatch hook (IF=0, `current` published, before the switch into `t`).
    pub(super) fn dispatch(cpu: usize, t: *mut Task) {
        if cpu >= MAX_CPUS {
            return;
        }
        let (ring3, cr3, name) = unsafe { ((*t).user_entry != 0, (*t).user_cr3, (*t).name) };
        #[cfg(feature = "linuxabi")]
        if crate::arch::linuxabi::fpu::dispatch(cpu, cr3, name) {
            return; // a Linux task: its slot restored, or OSFXSR cleared (no slot — fail closed)
        }
        let _ = (cr3, name);
        if !ring3 || !supported() {
            return; // a kernel task touches no FP state; without FXSR a ring-3 SSE instruction stays #UD
        }
        core_init(cpu);
        set_osfxsr(cpu, true);
        let a = unsafe { core::ptr::addr_of_mut!((*t).fpu) };
        unsafe { fxrstor(a) };
        LIVE[cpu].store(a as u64, Ordering::Relaxed);
        RESTORES.fetch_add(1, Ordering::Relaxed);
    }

    /// The scheduler's switch-back hook (IF=0, the task just returned to the scheduler, its Box not yet requeued,
    /// parked or freed). One relaxed load when no ring-3 FP state is live.
    pub(super) fn switch_out(cpu: usize) {
        if cpu < MAX_CPUS {
            let p = LIVE[cpu].load(Ordering::Relaxed);
            if p != 0 {
                LIVE[cpu].store(0, Ordering::Relaxed);
                unsafe {
                    fxsave(p as *mut FpuArea);
                    fxrstor(&INIT); // the scrub: no ring-3 x87/XMM residue reaches the next task
                }
                SAVES.fetch_add(1, Ordering::Relaxed);
            }
        }
        #[cfg(feature = "linuxabi")]
        crate::arch::linuxabi::fpu::switch_out(cpu);
    }

    /// `tests fpu` (M3): BIG.ELF's `fpu` verb — two ring-3 tasks of one process (the program and one SYS_THREAD_SPAWN
    /// worker on its core) each load xmm0..xmm15 and their own MXCSR, yield, and read them back, 64 rounds; then one
    /// hardware-float computation held in registers across yields, checked bit-exactly. Exit status: low byte = pass
    /// bits (0x80 the verb ran, 0x01 program xmm, 0x02 worker xmm, 0x04 both MXCSRs, 0x08 float math, 0x10 worker
    /// joined), bits 8..23 = rounds in which the OTHER task moved across the yield (the observed interleave).
    /// `:: FPU: osfxsr=<0|1> ctx_bytes=512 tasks=<n> switches=<n> xmm_survived=<ok|bad> mode=eager -> PASS|FAIL|SKIP ::`
    pub fn selftest() {
        use crate::arch::syscall::RunOutcome;
        const PATH: &str = "/apps/BIG.ELF";
        const ALL: u32 = 0x9F;
        let mt = crate::shell::vfs_mount_table();
        let full = crate::shell::vfs_path(PATH);
        let Ok(st) = mt.stat(&full) else {
            serial_println!(":: FPU: osfxsr=- ctx_bytes={} tasks=0 switches=0 xmm_survived=- mode=eager -> SKIP reason=no-big-bin ::", CTX_BYTES);
            return;
        };
        let bytes = match mt.read(&full, 0, st.size as usize) {
            Ok(b) if b.len() as u64 == st.size => b,
            _ => {
                serial_println!(":: FPU: osfxsr=- ctx_bytes={} tasks=0 switches=0 xmm_survived=- mode=eager -> FAIL reason=read ::", CTX_BYTES);
                return;
            }
        };
        let (s0, r0) = (SAVES.load(Ordering::Relaxed), RESTORES.load(Ordering::Relaxed));
        let res = crate::arch::syscall::run_user_image_argv("fpu", &bytes, 10_000, &["big", "fpu"]);
        let (saves, restores) = (SAVES.load(Ordering::Relaxed).wrapping_sub(s0), RESTORES.load(Ordering::Relaxed).wrapping_sub(r0));
        let (outcome, status) = match res {
            Ok((RunOutcome::Exited(s), _)) => ("exited", Some(s as u32)),
            Ok((RunOutcome::Faulted, _)) => ("faulted", None),
            Ok((RunOutcome::Timeout, _)) => ("timeout", None),
            Err(e) => (e, None),
        };
        let bits = status.map(|s| s & 0xFF).unwrap_or(0);
        let switches = status.map(|s| (s >> 8) & 0xFFFF).unwrap_or(0);
        let tasks = if bits & 0x80 != 0 { 1 + (bits & 0x10 != 0) as u32 } else { 0 };
        // The program's own SSE instructions ran without #UD: that is CR4.OSFXSR=1 on the cores it ran on.
        let osfxsr = bits & 0x80 != 0;
        let xmm_ok = bits & 0x07 == 0x07;
        // Every yield of either task is one save and one restore here; 2 x 64 rounds is the floor.
        let pass = bits == ALL && tasks == 2 && switches >= 1 && saves >= 128 && restores >= 128 && CTX_BYTES == 512;
        serial_println!(
            "[fpu] outcome={} status={:?} bits={:#x} saves={} restores={} osfxsr_cores={} cr4_flips={}",
            outcome, status, bits, saves, restores, osfxsr_cores(), CR4_FLIPS.load(Ordering::Relaxed)
        );
        serial_println!(
            ":: FPU: osfxsr={} ctx_bytes={} tasks={} switches={} xmm_survived={} mode=eager -> {} ::",
            osfxsr as u8, CTX_BYTES, tasks, switches, if xmm_ok { "ok" } else { "bad" }, if pass { "PASS" } else { "FAIL" }
        );
    }
}
// ─────────────────────────────────────────────────────────────────────────────────────────────
// GATESTEAL2 (rmbp-ledger B667) — A SINGLETON THE RE-HOME CANNOT MOVE RESTARTS AT ITS LOOP HEAD.
// ─────────────────────────────────────────────────────────────────────────────────────────────
//
// Flight 36 boot 1 (f36-boot1.log 00:11:49): `[pump] REHOME: c7 is dead and carried the usb-pump (tid 9): moved
// ready=0 sleeping=4 left=0 current=-1`. `current=-1` is `SCHED[c7].current_tid == 0` — cleared at every switch-back
// and set only at dispatch (the dispatch loop above) — so c7 ran NO task at that look, and the pump was in neither of
// the two queues [`rehome_dead_core`] drains: it was PARKED on a wait queue (`park_blocked`'s PARK_WAITQ arm — a
// Semaphore/Mutex/channel waiter list owns its Box), holding COMP_GATE across the park. It woke ON c7 one pass later
// (`[pump] wedge cleared`, then PUMPWEDGE `pump=9@cpu7` again): c7 dispatches. Boot 2 (00:16:28) is the same pump,
// parked in its net-hda step, with no gate and no steal at all.
//
// THE CHOICE: a fresh start at the loop head, never a frame move. A task CURRENT on a dead core has its registers live
// on that CPU and a `ctx_rsp` stale since its last switch; the W5 NMI (`interrupts.rs` `nmi_handler`) records rip/cs and
// returns to the same instruction, so there is no stopped frame to copy, and copying a stack another CPU may still be
// executing is a second runner on one stack. A PARKED task's Box belongs to a wait queue another core may `post()` at
// any moment, so no third core may take it. The usb-pump's loop allows the restart: its body (main.rs `usb_pump`) is a
// stateless poll — every step a one-shot latch or an idempotent service, the prologue's two task starts latched
// (`xhci::poll_task_start` swaps POLL_TASK) — and its only per-instance state is the `cpu` arg.
//
// So the pump REGISTERS itself ([`singleton_register`], its prologue) and [`singleton_restart`] spawns a fresh instance
// with the same name, entry and priority pinned to the live core (arg = that core) and publishes its tid. The old
// instance is FENCED, not killed: [`singleton_superseded`] (one load + `current_id`, at the pump's loop top and at the end
// of each long step) returns `true` to it, and it returns from `usb_pump` — an ordinary task exit — the first time it gets
// there. Until then it may finish the step it was parked in; the fence points sit at the end of every long step, so a
// woken revenant runs at most the remainder of that one step beside the fresh instance. Callers: [`rehome_dead_core`]
// (the singleton on the dead core in no queue) and the pump watch on a stealless wedge (sessionwedge.rs, owed — see the
// arc's report). `tests gatesteal2` below.

static SGL_TID: AtomicU64 = AtomicU64::new(0);
static SGL_ENTRY: AtomicUsize = AtomicUsize::new(0);
static SGL_NAME_PTR: AtomicUsize = AtomicUsize::new(0);
static SGL_NAME_LEN: AtomicUsize = AtomicUsize::new(0);
static SGL_PRIO: AtomicU8 = AtomicU8::new(PRIO_NORMAL);
/// The core the singleton lives on; `usize::MAX` = none registered. The restart CASes it, so one death restarts once.
static SGL_HOME: AtomicUsize = AtomicUsize::new(usize::MAX);
static SGL_STAMPS: AtomicU64 = AtomicU64::new(0);
static SGL_LAST_MS: AtomicU64 = AtomicU64::new(0);
static SGL_LAST_CPU: AtomicUsize = AtomicUsize::new(usize::MAX);
static SGL_RESTARTS: AtomicU32 = AtomicU32::new(0);
static SGL_RESTART_OLD: AtomicU64 = AtomicU64::new(0);
/// The fresh instance's first stamp (`arch::ms`), 0 until it stamps.
static SGL_FRESH_MS: AtomicU64 = AtomicU64::new(0);
static SGL_REVENANTS: AtomicU32 = AtomicU32::new(0);

fn sgl_name() -> &'static str {
    let p = SGL_NAME_PTR.load(Ordering::Acquire);
    let n = SGL_NAME_LEN.load(Ordering::Acquire);
    if p == 0 {
        return "singleton";
    }
    // SAFETY: `p`/`n` were taken from a `&'static str` in `singleton_register`.
    unsafe { core::str::from_utf8_unchecked(core::slice::from_raw_parts(p as *const u8, n)) }
}

/// GATESTEAL2 — register the CALLING task as the restartable singleton (the usb-pump's prologue). A no-op off a
/// scheduled task.
pub fn singleton_register(name: &'static str, entry: fn(usize), prio: u8) {
    let Some(tid) = current_id() else { return };
    SGL_NAME_PTR.store(name.as_ptr() as usize, Ordering::Release);
    SGL_NAME_LEN.store(name.len(), Ordering::Release);
    SGL_ENTRY.store(entry as usize, Ordering::Release);
    SGL_PRIO.store(prio, Ordering::Relaxed);
    SGL_HOME.store(meter_current_cpu(), Ordering::Release);
    SGL_TID.store(tid, Ordering::Release); singleton_spare_arm(name); // RESTARTALLOC (B1022): the restart's SPARE slab + Task box, built here while the heap is free (the fresh instance re-runs this prologue: the re-arm). LINE-NEUTRAL fold, code first
}

/// GATESTEAL2 — the revenant fence and the singleton's liveness stamp. `true` = the calling task was superseded by a
/// restart and must return from its entry now (it says so once); `false` stamps ms, core and count.
pub fn singleton_superseded() -> bool {
    let Some(me) = current_id() else { return false };
    let reg = SGL_TID.load(Ordering::Acquire);
    if reg != 0 && reg != me {
        SGL_REVENANTS.fetch_add(1, Ordering::Release);
        serial_println!(
            "[sched] singleton revenant tid={} exits at its loop head on c{} (superseded by tid={}) (GATESTEAL2 B667)",
            me,
            meter_current_cpu(),
            reg
        );
        return true;
    }
    let now = crate::arch::ms().max(1); if SGL_SPARE_WANT.load(Ordering::Relaxed) { singleton_spare_arm(sgl_name()); } // RESTARTALLOC (B1022): the deferred re-arm retries at the loop top while the heap stayed busy (one load when a spare is held). LINE-NEUTRAL fold, code first
    SGL_LAST_MS.store(now, Ordering::Relaxed);
    SGL_LAST_CPU.store(meter_current_cpu(), Ordering::Relaxed);
    SGL_STAMPS.fetch_add(1, Ordering::Relaxed); singleton_dead_check(now); // PUMPPARK (B839) M3: the fresh instance confirms a noted dead instance (one load when none). LINE-NEUTRAL fold, code first
    if SGL_FRESH_MS.load(Ordering::Relaxed) == 0 && SGL_RESTARTS.load(Ordering::Relaxed) != 0 {
        let _ = SGL_FRESH_MS.compare_exchange(0, now, Ordering::AcqRel, Ordering::Relaxed);
    }
    false
}

/// GATESTEAL2 — restart the registered singleton on `live` when it lives on `from`: a fresh instance at its loop head
/// (see the block above). Returns `(superseded tid, fresh tid)`, or `None` when nothing is registered, it does not live
/// on `from`, `live` does not dispatch or is parked by name, or another caller already restarted it for this death.
pub fn singleton_restart(from: usize, live: usize) -> Option<(u64, u64)> {
    let old = SGL_TID.load(Ordering::Acquire);
    let entry = SGL_ENTRY.load(Ordering::Acquire);
    if old == 0 || entry == 0 || from >= MAX_CPUS || live >= MAX_CPUS || from == live || !cpu_dispatching(live) || is_dead_core(live) {
        return None;
    }
    if SGL_HOME.compare_exchange(from, live, Ordering::AcqRel, Ordering::Acquire).is_err() {
        return None;
    }
    singleton_death_step(crate::video::lag::pump_step_now(), crate::arch::ms()); // HDARING (B811) M3: every death (steal or wedge) passes here; the step it died in is counted
    // SAFETY: `entry` was stored from a `fn(usize)` in `singleton_register`; fn pointers round-trip through usize.
    let f: fn(usize) = unsafe { core::mem::transmute::<usize, fn(usize)>(entry) };
    let name = sgl_name();
    let new = singleton_spawn(name, f, live, SGL_PRIO.load(Ordering::Relaxed)); // RESTARTALLOC (B1022): the SPARE when one is held (no allocation on the sick path), else `spawn_inner` as before. PUMPSTACK (B1006): the one registered singleton is the usb-pump (main.rs `usb_pump` prologue), so its fresh instance takes the pump's MEASURED 32 KiB, never the blanket 16 KiB (flight 38: deaths=3; the RENDSTACK precedent sized `render-rehomed` too). LINE-NEUTRAL, in place
    SGL_TID.store(new, Ordering::Release);
    SGL_FRESH_MS.store(0, Ordering::Release);
    SGL_RESTART_OLD.store(old, Ordering::Relaxed);
    SGL_RESTARTS.fetch_add(1, Ordering::AcqRel);
    serial_println!(
        ":: [sched] RESTART: {} tid={} on c{} in no queue the re-home could drain -> tid={} on c{} at its loop head holds={} spare={} (GATESTEAL2 B667: a fresh start, never a frame move; the old instance exits at its next fence) ::",
        name,
        old,
        from,
        new,
        live, crate::sync::task_holds(old), if SGL_SPARE_LAST.load(Ordering::Relaxed) == 1 { "used" } else { "none" } // POISON2 (B846): the superseded instance's holds NAMED (never released: a restart is not a death). RESTARTALLOC (B1022): spare=<used|none>
    );
    Some((old, new))
}

// ── HDARING (rmbp-ledger B811) M3 — a step that keeps killing the singleton is PARKED ─────────────────────────────
// Flight 37 boot 3: 32 restarts, every one `last_step=net-hda` — the restart re-ran the step that killed it, forever.
// [`singleton_restart`] (the one place every death passes, steal or wedge) records the step in flight
// (`video::lag::pump_step_now`); STEP_PARK_DEATHS deaths in the same step within STEP_PARK_WINDOW_MS park that step
// for STEP_PARK_MS — when the step's owner registered it parkable ([`singleton_step_parkable`]; today net-hda's HDA
// half, `hda::ring::parked`, which honours the park and unparks it when its ring answers a probe verb).

const STEP_PARK_DEATHS: u32 = 3;
const STEP_PARK_WINDOW_MS: u64 = 30_000;
const STEP_PARK_MS: u64 = 10_000;
/// PUMPPARK (B839): the steps that never park — xhci (the xHCI input poll and the storage loan), ehci-hid (the internal
/// keyboard and trackpad), typematic-smc (key repeat, and `render_rehome_service`: the dead-core re-home itself).
const STEP_NEVER_PARK: u32 = (1u32 << crate::video::lag::P_XHCI) | (1u32 << crate::video::lag::P_HID) | (1u32 << crate::video::lag::P_TYPEMATIC);
/// Bit `step` set = the pump loop honours a park of that step (PUMPPARK B839: every step but the never-park set).
static SGL_PARKABLE: AtomicU32 = AtomicU32::new(!STEP_NEVER_PARK & !1);
static SGL_DEATH_STEP: AtomicU8 = AtomicU8::new(0);
static SGL_DEATH_RUN: AtomicU32 = AtomicU32::new(0);
static SGL_DEATH_T0: AtomicU64 = AtomicU64::new(0);
/// PUMPPARK (B839): per step, the ms its probe may run again (0 = not parked) and the ms the park began.
static SGL_PARK_UNTIL: [AtomicU64; 32] = [const { AtomicU64::new(0) }; 32];
static SGL_PARK_AT: [AtomicU64; 32] = [const { AtomicU64::new(0) }; 32];

/// HDARING — count a death in `step` (0 = no step known); park it at the bound.
fn singleton_death_step(step: u8, now: u64) {
    let same = step != 0 && SGL_DEATH_STEP.load(Ordering::Relaxed) == step && now.saturating_sub(SGL_DEATH_T0.load(Ordering::Relaxed)) <= STEP_PARK_WINDOW_MS;
    let run = if same {
        SGL_DEATH_RUN.fetch_add(1, Ordering::AcqRel) + 1
    } else {
        SGL_DEATH_STEP.store(step, Ordering::Relaxed);
        SGL_DEATH_T0.store(now, Ordering::Relaxed);
        SGL_DEATH_RUN.store(1, Ordering::Release);
        1
    };
    if run >= STEP_PARK_DEATHS && step < 32 && SGL_PARKABLE.load(Ordering::Acquire) & (1 << step) != 0 && SGL_PARK_UNTIL[step as usize].load(Ordering::Acquire) == 0 {
        step_park(step, now, STEP_PARK_MS);
        serial_println!(
            "[pump] step={} parked deaths={} until={} (HDARING B811: {} deaths in {} within {} ms — the step is off the pump until its owner's probe answers)",
            crate::video::lag::qs_step_name(step), run, now + STEP_PARK_MS, run, crate::video::lag::qs_step_name(step), STEP_PARK_WINDOW_MS
        );
    }
}

/// HDARING — the owner of pump step `step` honours a park of it (call once).
pub fn singleton_step_parkable(step: u8) {
    if step < 32 {
        SGL_PARKABLE.fetch_or((1u32 << step) & !STEP_NEVER_PARK, Ordering::AcqRel);
    }
}

/// HDARING — `Some(until_ms)` while `step` is parked.
pub fn singleton_step_parked(step: u8) -> Option<u64> {
    if step == 0 || step >= 32 {
        return None;
    }
    match SGL_PARK_UNTIL[step as usize].load(Ordering::Acquire) {
        0 => None,
        until => Some(until),
    }
}

/// HDARING — the step's probe answered: the step runs again, its death count starts over.
pub fn singleton_step_unpark(step: u8) {
    step_unpark(step, "answered");
}

/// PUMPPARK (B839) — unpark `step` (`why` = answered | timer | fixture); one line, the death count starts over.
fn step_unpark(step: u8, why: &str) {
    if step == 0 || step >= 32 {
        return;
    }
    let until = SGL_PARK_UNTIL[step as usize].load(Ordering::Acquire);
    if until == 0 || SGL_PARK_UNTIL[step as usize].compare_exchange(until, 0, Ordering::AcqRel, Ordering::Acquire).is_err() {
        return;
    }
    SGL_DEATH_RUN.store(0, Ordering::Release);
    SGL_DEATH_STEP.store(0, Ordering::Relaxed);
    serial_println!(
        "[pump] step={} unparked probe={} parked_ms={} skipped={} (HDARING B811, PUMPPARK B839)",
        crate::video::lag::qs_step_name(step),
        why,
        crate::arch::ms().saturating_sub(SGL_PARK_AT[step as usize].load(Ordering::Relaxed)),
        SGL_SKIPS[step as usize].load(Ordering::Relaxed)
    );
}

/// HDARING — the owner's probe was silent: parked another STEP_PARK_MS.
pub fn singleton_step_repark(step: u8, now: u64) {
    if singleton_step_parked(step).is_none() {
        return;
    }
    SGL_PARK_UNTIL[step as usize].store(now + STEP_PARK_MS, Ordering::Release); SGL_SKIP_SAID.fetch_and(!(1u32 << step), Ordering::AcqRel); // PUMPPARK (B839): the re-park's first skip is said again
    serial_println!(
        "[pump] step={} parked deaths={} until={} probe=silent (HDARING B811)",
        crate::video::lag::qs_step_name(step),
        SGL_DEATH_RUN.load(Ordering::Relaxed),
        now + STEP_PARK_MS
    );
}

// ── `tests gatesteal2` — a synthetic W5 death of the pump's core with the pump parked mid-step ─────────────────────

static HOLD2_SEM: Semaphore = Semaphore::new(0);
static HOLD2_ARMED: AtomicBool = AtomicBool::new(false);
/// 0 = not held, 1 = parked on the fixture's semaphore, 2 = released.
static HOLD2_STATE: AtomicU8 = AtomicU8::new(0);
/// HDARING (B811): the pump step the armed park waits for — 0 = store-services (`singleton_hold_maybe`, main.rs),
/// else a `video::lag` pump step id (`singleton_hold_in`, e.g. net-hda's park point in `hda::ring::leg_maybe`).
static HOLD2_AT: AtomicU8 = AtomicU8::new(0);

/// GATESTEAL2 — is the fixture's park armed for the CALLING task (the registered singleton)? One relaxed load when not.
pub fn singleton_hold_armed() -> bool {
    HOLD2_ARMED.load(Ordering::Relaxed) && current_id() == Some(SGL_TID.load(Ordering::Acquire))
}

/// GATESTEAL2 — the fixture's mid-step park: the singleton blocks on a semaphore (PARK_WAITQ: in no run queue, in no
/// sleeper list, not current — flight 36's shape) until `tests gatesteal2` posts it.
pub fn singleton_hold_maybe() {
    singleton_hold_in(0);
}

/// HDARING (B811) — the same park at pump step `step` (0 = store-services): parks only when the armed park names it.
pub fn singleton_hold_in(step: u8) {
    if !singleton_hold_armed() || HOLD2_AT.load(Ordering::Acquire) != step || !HOLD2_ARMED.swap(false, Ordering::AcqRel) {
        return;
    }
    HOLD2_STATE.store(1, Ordering::Release);
    let _ = HOLD2_SEM.wait();
    HOLD2_STATE.store(2, Ordering::Release);
}

#[cfg(feature = "wc")]
fn hold2_wait(ms: u64, mut f: impl FnMut() -> bool) -> bool {
    let t0 = crate::arch::ms();
    loop {
        if f() {
            return true;
        }
        if crate::arch::ms().saturating_sub(t0) >= ms {
            return false;
        }
        sleep_ms(10);
    }
}

/// GATESTEAL2 — register `tests gatesteal2` once (from `tests::ensure_*`, never run at boot, R80).
#[cfg(feature = "wc")]
pub fn gatesteal2_ensure_tests() {
    static DONE: AtomicBool = AtomicBool::new(false);
    if !DONE.swap(true, Ordering::AcqRel) {
        crate::tests::register("gatesteal2", gatesteal2_selftest); crate::tests::register("restartalloc", restartalloc_selftest); // RESTARTALLOC (B1022): `tests restartalloc` beside it, same cfg. LINE-NEUTRAL fold, code first
    }
}

/// `:: GATESTEAL2: death=c<n> current=<tid> moved_current=<0|1> rehome=<steal|watch|none> pump_alive_ms=<n>
/// gate_released_steps=<n> -> PASS|FAIL|SKIP :: new_tid= live=c<n> was=parked door=<alive|stale> revenant=<exited|stuck>
/// wedge_rehome=<wedge|none|unparked> wedge_current=<tid> wedge_from=c<n> wedge_live=c<n> wedge_restart_ms=<n>
/// wedge_revenant=<exited|stuck> deaths=<n>`. LEG 2 (M2) parks the fresh pump again and lets the watch's PUMPWEDGE edge
/// restart it with no death published (`rehome=wedge`); `wedge_restart_ms` runs from the park, so it carries the 2 s
/// wedge bound. The pump parks at the end of its store-services step after one
/// composite (declined by the pump-lane rule: `gate=released`); the fixture publishes a death of the pump's core through
/// the steal's own gauges (`wm::comp_death_publish_fixture`) and drives the watch (`sessionwedge::look`), which re-homes
/// through [`rehome_dead_core`] -> [`singleton_restart`]. PASS iff the restart superseded the parked tid, the fresh
/// instance stamped on a live core within 500 ms of the death, it kept stamping (and `xhci-poll` is armed) — the door's
/// cadence — the revenant exited at its fence once released, and at least one long step released the gate. Go-red by
/// mutation: `sgl_moved = true` in `rehome_dead_core` -> `moved_current=0 rehome=none -> FAIL`.
#[cfg(feature = "wc")]
fn gatesteal2_selftest() {
    let old = SGL_TID.load(Ordering::Acquire);
    let dead = SGL_HOME.load(Ordering::Acquire);
    if old == 0 || dead >= MAX_CPUS {
        serial_println!(":: GATESTEAL2: death=- current=- moved_current=0 rehome=none pump_alive_ms=- gate_released_steps=- -> SKIP :: reason=no-singleton");
        return;
    }
    if sibling_online_cpu(dead) == dead {
        serial_println!(":: GATESTEAL2: death=c{} current={} moved_current=0 rehome=none pump_alive_ms=- gate_released_steps=- -> SKIP :: reason=no-sibling-core", dead, old);
        return;
    }
    HOLD2_SEM.init();
    let restarts0 = SGL_RESTARTS.load(Ordering::Acquire); let rd0 = SGL_DEAD_RELEASED.load(Ordering::Acquire); // PUMPPARK (B839): no dead release may fire across the revenant legs. LINE-NEUTRAL fold, code first
    let rev0 = SGL_REVENANTS.load(Ordering::Acquire);
    HOLD2_STATE.store(0, Ordering::Release);
    HOLD2_ARMED.store(true, Ordering::Release);
    let held = hold2_wait(3_000, || HOLD2_STATE.load(Ordering::Acquire) == 1);
    if !held {
        HOLD2_ARMED.store(false, Ordering::Release);
        serial_println!(":: GATESTEAL2: death=c{} current={} moved_current=0 rehome=none pump_alive_ms=- gate_released_steps={} -> FAIL :: hold=none reason=the-pump-never-reached-its-store-services-fence", dead, old, crate::video::wm::pump_gate_released_steps());
        return;
    }
    // The park's switch-back clears the core's published tid: wait for it, so the death finds the pump parked.
    let _ = hold2_wait(50, || current_task_id(dead) != Some(old));
    let t_death = crate::arch::ms(); let hid0 = crate::hidstall::pump_cpu(); HID_REHOME.store(usize::MAX, Ordering::Release); // GATESTEALWORKERCORE (B1029): the hid pump's core before the death, and the drain's record cleared
    crate::video::wm::comp_death_publish_fixture(dead);
    let restarted = hold2_wait(1_500, || {
        crate::sessionwedge::look(crate::arch::ms());
        SGL_RESTARTS.load(Ordering::Acquire) != restarts0 && SGL_FRESH_MS.load(Ordering::Acquire) != 0
    });
    let moved_current = restarted && SGL_RESTART_OLD.load(Ordering::Relaxed) == old;
    let alive_ms = if restarted { SGL_FRESH_MS.load(Ordering::Acquire).saturating_sub(t_death) } else { 0 };
    let new = SGL_TID.load(Ordering::Acquire);
    let live = SGL_HOME.load(Ordering::Acquire);
    let live_ok = restarted && live != dead && SGL_LAST_CPU.load(Ordering::Relaxed) == live;
    let s1 = SGL_STAMPS.load(Ordering::Relaxed);
    sleep_ms(1_000);
    let door = SGL_STAMPS.load(Ordering::Relaxed) > s1 && crate::drivers::xhci::poll_task_armed(); let apart = pump_apart(hid0, dead); // GATESTEALWORKERCORE (B1029): after leg 1's second the hid pump has re-stamped its core
    HOLD2_SEM.post();
    let revenant = hold2_wait(1_500, || SGL_REVENANTS.load(Ordering::Acquire) != rev0);
    let by1 = crate::sessionwedge::gatesteal2_rehome().0;
    // LEG 2 — M2, the wedge with NO steal (flight 36 boot 2): park the fresh pump again and let the watch's PUMPWEDGE
    // edge (2 s of silence, `sessionwedge::look`) restart it — no death is published. The leg's wedge reads
    // `-> SEEN :: fixture=1`.
    crate::sessionwedge::gatesteal2_wedge_leg(true);
    let restarts1 = SGL_RESTARTS.load(Ordering::Acquire);
    let rev1 = SGL_REVENANTS.load(Ordering::Acquire);
    let old2 = SGL_TID.load(Ordering::Acquire);
    let from2 = SGL_HOME.load(Ordering::Acquire);
    HOLD2_STATE.store(0, Ordering::Release);
    HOLD2_ARMED.store(true, Ordering::Release);
    let held2 = hold2_wait(3_000, || HOLD2_STATE.load(Ordering::Acquire) == 1);
    HOLD2_ARMED.store(false, Ordering::Release);
    let t_park2 = crate::arch::ms();
    let wedged = held2
        && hold2_wait(4_000, || {
            crate::sessionwedge::look(crate::arch::ms());
            SGL_RESTARTS.load(Ordering::Acquire) != restarts1 && SGL_FRESH_MS.load(Ordering::Acquire) != 0
        });
    let (by2, deaths) = crate::sessionwedge::gatesteal2_rehome();
    let wedge_ok = wedged && by2 == 2 && SGL_RESTART_OLD.load(Ordering::Relaxed) == old2 && SGL_HOME.load(Ordering::Acquire) != from2;
    let wedge_ms = if wedged { SGL_FRESH_MS.load(Ordering::Acquire).saturating_sub(t_park2) } else { 0 };
    if held2 {
        HOLD2_SEM.post();
    }
    let revenant2 = held2 && hold2_wait(1_500, || SGL_REVENANTS.load(Ordering::Acquire) != rev1);
    // LEG 3 — HDARING (B811): the pump killed with an HDA verb IN FLIGHT inside net-hda (flight 37 boot 3's shape). The
    // pump posts a verb and lets the device's pair go without its answer, parks at its net-hda park point, the watch's
    // PUMPWEDGE edge restarts it (as leg 2), and the FRESH pump must re-attach to the live pair (drain the orphan) and
    // read VENDOR_ID right; one death in net-hda must not park the step.
    #[cfg(feature = "hda")]
    let hdaring = gatesteal2_hdaring_leg();
    #[cfg(not(feature = "hda"))]
    let hdaring = (None::<bool>, alloc::string::String::from("hdaring=skip(not-built) reattach=skip drained=0 parked=0"));
    crate::sessionwedge::gatesteal2_wedge_leg(false);
    let steps = crate::video::wm::pump_gate_released_steps(); let park = pumppark_leg(rd0); // PUMPPARK (B839) LEG 4: a parked step skipped twice, then unparked on its timer. LINE-NEUTRAL fold, code first
    let ok = moved_current && live_ok && alive_ms <= 500 && door && revenant && steps >= 1 && wedge_ok && revenant2 && hdaring.0 != Some(false) && park.0 && apart.0;
    serial_println!(
        ":: GATESTEAL2: death=c{} current={} moved_current={} rehome={} pump_alive_ms={} gate_released_steps={} -> {} :: new_tid={} live=c{} was=parked door={} pump_apart={} revenant={} wedge_rehome={} wedge_current={} wedge_from=c{} wedge_live=c{} wedge_restart_ms={} wedge_revenant={} deaths={} {} parked_steps={} released_dead={} {}",
        dead,
        old,
        moved_current as u8,
        if restarted { if by1 == 1 { "steal" } else { "watch" } } else { "none" },
        alive_ms,
        steps,
        if ok { "PASS" } else { "FAIL" },
        if restarted { new as i64 } else { -1 },
        if restarted { live as i64 } else { -1 },
        if door { "alive" } else { "stale" },
        apart.1,
        if revenant { "exited" } else { "stuck" },
        if wedge_ok { "wedge" } else if held2 { "none" } else { "unparked" },
        old2,
        from2 as i64,
        if wedge_ok { SGL_HOME.load(Ordering::Acquire) as i64 } else { -1 },
        wedge_ms,
        if revenant2 { "exited" } else { "stuck" },
        deaths,
        hdaring.1, SGL_PARKS.load(Ordering::Relaxed), SGL_DEAD_RELEASED.load(Ordering::Relaxed), park.1
    );
}

/// HDARING (B811) — `tests gatesteal2` LEG 3: `(Some(pass) | None = skip, "hdaring=<ok|fail|skip(<why>)> reattach=<ok|fail|skip>
/// drained=<n> parked=<0|1> hda_step=<own|step> net_parked=<0|1> vendor=<hex>")` (NETSPLIT B852: the step is `hda`). Runs inside leg 2's wedge window (`gatesteal2_wedge_leg(true)`). Go-red by
/// mutation: `hda::ring::attach` without the WP/RP re-read -> the VENDOR_ID verb reads the orphan -> `reattach=fail`.
#[cfg(all(feature = "wc", feature = "hda"))]
fn gatesteal2_hdaring_leg() -> (Option<bool>, alloc::string::String) {
    use crate::drivers::hda::ring;
    let p_hda = crate::video::lag::P_HDA; // NETSPLIT (B852): HDA's park point is its own step now (was P_NET, the shared net-hda step)
    if !ring::leg_ready() {
        return (None, alloc::string::String::from("hdaring=skip(no-codec) reattach=skip drained=0 parked=0"));
    }
    let restarts0 = SGL_RESTARTS.load(Ordering::Acquire);
    let rev0 = SGL_REVENANTS.load(Ordering::Acquire);
    HOLD2_AT.store(p_hda, Ordering::Release);
    HOLD2_STATE.store(0, Ordering::Release);
    ring::leg_arm();
    HOLD2_ARMED.store(true, Ordering::Release);
    let held = hold2_wait(3_000, || HOLD2_STATE.load(Ordering::Acquire) == 1);
    HOLD2_ARMED.store(false, Ordering::Release);
    let restarted = held
        && hold2_wait(4_000, || {
            crate::sessionwedge::look(crate::arch::ms());
            SGL_RESTARTS.load(Ordering::Acquire) != restarts0 && SGL_FRESH_MS.load(Ordering::Acquire) != 0
        });
    if restarted {
        ring::leg_check_arm();
    }
    let checked = restarted && hold2_wait(2_000, || ring::leg_result().0);
    ring::leg_off();
    if held {
        HOLD2_SEM.post();
    }
    let revenant = held && hold2_wait(1_500, || SGL_REVENANTS.load(Ordering::Acquire) != rev0);
    HOLD2_AT.store(0, Ordering::Release);
    let (_, reattach, drained, vendor) = ring::leg_result(); let dstep = SGL_DEATH_STEP.load(Ordering::Acquire); let net_parked = singleton_step_parked(crate::video::lag::P_NET).is_some(); // NETSPLIT (B852): the death counted in `hda`, and `net` never parked for it
    let parked = singleton_step_parked(p_hda).is_some();
    let ok = held && restarted && checked && reattach && revenant && !parked && dstep == p_hda && !net_parked;
    let why = if !held { "unparked" } else if !restarted { "no-restart" } else if !checked { "no-answer" } else if !revenant { "revenant-stuck" } else if dstep != p_hda { "death-not-in-hda" } else if net_parked { "net-parked" } else { "" };
    (
        Some(ok),
        alloc::format!(
            "hdaring={}{}{} reattach={} drained={} parked={} hda_step={} net_parked={} vendor={:#010x}",
            if ok { "ok" } else { "fail" },
            if why.is_empty() { "" } else { "/" },
            why,
            if reattach { "ok" } else { "fail" },
            drained,
            parked as u8, if dstep == p_hda { "own" } else { crate::video::lag::qs_step_name(dstep) }, net_parked as u8,
            vendor
        ),
    )
}

// =================================================================================================
// APPFAULT (rmbp-ledger B700, BP-ring3-15, BP-bar-24; research A §3 "one app must never take the desktop
// down") — ONE TEARDOWN PATH FOR A RING-3 PROGRAM. TAIL-APPENDED: no line above moves.
//
// Every way a ring-3 program ends now names itself through ONE seam, [`terminate`], and every end reaches ONE
// edge, [`term_release_edge`] — the 1->0 free of its address-space slot inside `user_space_release`:
//   * a CPL-3 fault: `interrupts::ring3_fault_kill` -> `terminate(id, Cause::Fault{..})`;
//   * an OOM: `memory::sys_sbrk` past the slot's heap ceiling (or the kernel heap refusing a frame) ->
//     `terminate(id, Cause::Oom{kb})` — the ASKER is the one terminated, never the desktop;
//   * the task's own exit: `SYS_EXIT` -> `exit()` reaches the same edge with the default cause `exit`;
//   * a kill (`bg_kill`, a `run` deadline, the close box): `reap_killed` stashes `Cause::Kill`.
// The edge reads what the slot holds (its wm rows, its ELF-window frames, its armed name), frees it — windows
// closed, handles cleared, heap frames returned, slot claimable (`memory::free_user_space_by_cr3`, unchanged) —
// and prints ONE line, `[task] terminate id=<n> name=<s> cause=<c> freed_kb=<n> windows=<n>`, then posts ONE
// toast `<name> stopped: <cause>` for a fault or an OOM (`video::notify`, queue only). The edge allocates
// nothing (an OOM end must not ask the heap that just said no): the cause is printed through `CauseFmt`, the
// toast is written into a stack buffer.
//
// Fault and OOM DOOM the address space (TEARDOWN-1's flag) and wake its parked siblings, so a threaded program
// dies whole and the slot actually reaches its free edge. The per-slot words are `[_; SLOT_ID_MAX]` atomics —
// the slot TYPE bound (`procslot::SLOT_ID_MAX`), never a pool width — so a fault ISR never allocates.
// =================================================================================================

/// APPFAULT: why a ring-3 program ended — the `cause=` word of `[task] terminate`.
#[derive(Clone, Copy)]
pub enum Cause {
    /// The program called `SYS_EXIT` (the default when nothing else named the slot).
    Exit,
    /// A CPL-3 exception: vector, error code, faulting rip, CR2 (#PF only).
    Fault { vec: u8, err: u64, rip: u64, cr2: u64 },
    /// The program's heap crossed its ceiling (or the kernel heap refused it) at `kb` KiB.
    Oom { kb: u64 },
    /// Retired by a kill request (`bg_kill`, a `run` deadline, the close box).
    Kill,
}

/// APPFAULT: the vector `record_ring3_kill` is handed for an OOM — 0xFF is no x86 exception vector.
pub const VEC_OOM: u8 = 0xFF;

const TERM_EXIT: u64 = 1;
const TERM_FAULT: u64 = 2;
const TERM_OOM: u64 = 3;
const TERM_KILL: u64 = 4;
const TERM_LOW: u64 = 0xFFFF_FFFF_FFFF;

impl Cause {
    /// Packed: kind in bits 56..64, vector in 48..56, rip / KiB in 0..48 (a ring-3 rip is a lower-half VA).
    fn word(self) -> u64 {
        match self {
            Cause::Exit => TERM_EXIT << 56,
            Cause::Fault { vec, rip, .. } => (TERM_FAULT << 56) | ((vec as u64) << 48) | (rip & TERM_LOW),
            Cause::Oom { kb } => (TERM_OOM << 56) | (kb & TERM_LOW),
            Cause::Kill => TERM_KILL << 56,
        }
    }
}

/// APPFAULT: the `cause=` text of a packed word, written without the heap.
pub struct CauseFmt(pub u64);

impl core::fmt::Display for CauseFmt {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let w = self.0;
        match w >> 56 {
            TERM_FAULT => write!(f, "fault:{}:{:#x}", (w >> 48) & 0xFF, w & TERM_LOW),
            TERM_OOM => write!(f, "oom:{}", w & TERM_LOW),
            TERM_KILL => f.write_str("kill"),
            _ => f.write_str("exit"),
        }
    }
}

/// APPFAULT: the kind word of a packed cause, by name (`tests appfault` judges on it).
pub fn term_kind(w: u64) -> &'static str {
    match w >> 56 {
        TERM_FAULT => "fault",
        TERM_OOM => "oom",
        TERM_KILL => "kill",
        _ => "exit",
    }
}

/// APPFAULT: the fault vector of a packed `fault` cause (meaningless for the other kinds).
pub fn term_vec(w: u64) -> u8 {
    ((w >> 48) & 0xFF) as u8
}

const TERM_SLOTS: usize = crate::procslot::SLOT_ID_MAX;
/// The cause a slot's program named (0 = none yet; the free edge then says `exit`). First cause wins.
static TERM_CAUSE: [AtomicU64; TERM_SLOTS] = [const { AtomicU64::new(0) }; TERM_SLOTS];
/// The task id that named it (the line's `id=`; the releasing task's id when nothing named it).
static TERM_ID: [AtomicU64; TERM_SLOTS] = [const { AtomicU64::new(0) }; TERM_SLOTS];
/// The last free edge of each slot, for `tests appfault`: its sequence number, cause, KiB freed, windows closed.
static END_AT: [AtomicU64; TERM_SLOTS] = [const { AtomicU64::new(0) }; TERM_SLOTS];
static END_CAUSE: [AtomicU64; TERM_SLOTS] = [const { AtomicU64::new(0) }; TERM_SLOTS];
static END_KB: [AtomicU64; TERM_SLOTS] = [const { AtomicU64::new(0) }; TERM_SLOTS];
static END_WIN: [AtomicU64; TERM_SLOTS] = [const { AtomicU64::new(0) }; TERM_SLOTS];
static END_SEQ: AtomicU64 = AtomicU64::new(0);

/// APPFAULT: name the cause of the program in the slot rooted at `cr3` (no-op for a slotless task). First wins.
fn term_stash(cr3: u64, id: u64, cause: Cause) {
    if cr3 == 0 {
        return;
    }
    if let Some(s) = cr3_slot(cr3).filter(|&s| s < TERM_SLOTS) {
        if TERM_CAUSE[s].compare_exchange(0, cause.word(), Ordering::AcqRel, Ordering::Acquire).is_ok() && id != 0 {
            TERM_ID[s].store(id, Ordering::Release);
        }
    }
}

/// MEMROOM (SR10268): name the CURRENT program's end "closed by memory" (`usermem::on_exit` said so): the free edge prints
/// `cause=oom:<kb>` and posts `usermem::closed_card`. First cause wins, so it is called before any other.
pub fn note_oom(kb: u64) {
    term_stash(current_user_cr3().unwrap_or(0), current_id().unwrap_or(0), Cause::Oom { kb });
}

/// APPFAULT M1 — THE ONE WAY A RING-3 PROGRAM IS ENDED BY THE KERNEL. `id` is the dying task — the CURRENT
/// task: every caller (the CPL-3 fault net, `SYS_SBRK`'s OOM) runs on the dying task's own kernel stack, the
/// context `sys_exit` runs in. Records the kill on the program's Proc row (`record_ring3_kill`, so `run`'s
/// wait and `jobs` settle), names the cause on its slot, dooms the address space for a fault or an OOM (every
/// sibling thread follows out at its next kill boundary; parked ones are woken), then [`exit`]: the slot's
/// last holder reaches [`term_release_edge`]. Never returns.
pub fn terminate(id: u64, cause: Cause) -> ! {
    let name = current_name().unwrap_or("-");
    match cause { // WAITPID: an OOM end has no exception vector
        Cause::Fault { vec, .. } => { crate::arch::syscall::program_faults(vec as u64); }
        Cause::Oom { .. } => { crate::arch::syscall::program_faults(0); }
        Cause::Exit | Cause::Kill => {}
    }
    match cause {
        Cause::Fault { vec, err, cr2, .. } => crate::arch::syscall::record_ring3_kill(name, vec, err, cr2),
        Cause::Oom { kb } => crate::arch::syscall::record_ring3_kill(name, VEC_OOM, 0, kb),
        Cause::Exit | Cause::Kill => {}
    }
    let cr3 = current_user_cr3().unwrap_or(0);
    term_stash(cr3, id, cause);
    if cr3 != 0 && matches!(cause, Cause::Fault { .. } | Cause::Oom { .. }) {
        doom_address_space(cr3);
        let _ = kill_wake_parked();
    }
    match cause { Cause::Fault { .. } => { crate::sync::release_task(id, "fault"); } Cause::Oom { .. } => { crate::sync::release_task(id, "oom"); } Cause::Exit | Cause::Kill => {} } exit() // STACKGUARD3 (B832): a fault/OOM end runs no Drop on the dying frames — its locks go back through the ONE release, poisoned (LINE-NEUTRAL fold, code first)
}

/// A fixed buffer `core::fmt::Write` fills (cut at the end, never refused) — the toast's text without the heap.
struct TermBuf<'a> {
    b: &'a mut [u8],
    n: usize,
}

impl core::fmt::Write for TermBuf<'_> {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        for &c in s.as_bytes() {
            if self.n < self.b.len() {
                self.b[self.n] = c;
                self.n += 1;
            }
        }
        Ok(())
    }
}

/// APPFAULT — THE FREE EDGE: slot `s` (rooted at `cr3`) has lost its last holder, task `id`. Reads what the
/// program holds BEFORE the free (its wm rows, its ELF-window frames, its armed name — the free forgets all
/// three), frees it, prints the one `[task] terminate` line and, for a fault or an OOM, posts the one toast.
/// Runs where `user_space_release` runs (the dying task's `exit`, IF=0, or the scheduler's reap); takes the wm
/// table and name locks the free itself takes, in the same order; allocates nothing.
fn term_release_edge(s: usize, cr3: u64, id: u64) {
    let owner = s as u64 + 1; #[cfg(feature = "uac")] crate::audio::slot_gone(s); // `wm::owner_of_launch(s)` on x86: a slot's windows are owned by `slot + 1`. MICRING3 (B736): the program's microphone source closes at its end (one call, atomics only); LINE-NEUTRAL fold, code before this line's first `//`.
    let windows = crate::video::wm::owner_rows(owner);
    let freed_kb = crate::arch::memory::xwin_slot_pages(s) * 4;
    let mut nm = [0u8; crate::video::wm::MAX_TITLE];
    let n = crate::video::wm::app_name_of(owner, &mut nm);
    let who = (s, crate::arch::syscall::slot_gen(s)); crate::arch::memory::free_user_space_by_cr3(cr3); crate::waitpid::ended(who); // WAITPID: the program is gone and its slot is free; the generation is read before the free moves it
    if s >= TERM_SLOTS {
        return;
    }
    let w = match TERM_CAUSE[s].swap(0, Ordering::AcqRel) {
        0 => Cause::Exit.word(),
        w => w,
    };
    let tid = match TERM_ID[s].swap(0, Ordering::AcqRel) {
        0 => id,
        t => t,
    };
    let name = if n > 0 { core::str::from_utf8(&nm[..n]).unwrap_or("-") } else { current_name().unwrap_or("-") };
    serial_println!("[task] terminate id={} name={} cause={} freed_kb={} windows={}", tid, name, CauseFmt(w), freed_kb, windows);
    END_CAUSE[s].store(w, Ordering::Relaxed);
    END_KB[s].store(freed_kb, Ordering::Relaxed);
    END_WIN[s].store(windows as u64, Ordering::Relaxed);
    END_AT[s].store(END_SEQ.fetch_add(1, Ordering::AcqRel) + 1, Ordering::Release);
    if w >> 56 == TERM_OOM {
        crate::usermem::closed_card(name); // MEMROOM: the ONE "ran out of memory and closed" card
    } else if w >> 56 == TERM_FAULT {
        let mut b = [0u8; 96];
        let mut t = TermBuf { b: &mut b, n: 0 };
        let _ = core::fmt::Write::write_fmt(&mut t, format_args!("{} stopped: {}", name, CauseFmt(w)));
        let len = t.n;
        let _ = crate::callout::post(b"", &b[..len], b"", b"", 0, b""); // M3: the one toast (queue only)
    }
}

/// APPFAULT: the free-edge sequence number now (`tests appfault` reads it before a launch).
pub fn term_seq() -> u64 {
    END_SEQ.load(Ordering::Acquire)
}

/// APPFAULT: slot `s`'s last free edge: `(seq, cause word, freed_kb, windows)`, or `None` before its first.
pub fn term_end(s: usize) -> Option<(u64, u64, u64, u64)> {
    if s >= TERM_SLOTS {
        return None;
    }
    match END_AT[s].load(Ordering::Acquire) {
        0 => None,
        q => Some((q, END_CAUSE[s].load(Ordering::Relaxed), END_KB[s].load(Ordering::Relaxed), END_WIN[s].load(Ordering::Relaxed))),
    }
}

// ── TICKLESS (rmbp-ledger B765, blueprint cores.md BP-cores-18, power.md BP-power-7) ────────────────────────────────
//
// FILE-TAIL module under the `tickless` knob; its three calls are LINE-NEUTRAL folds in `run()` (the dispatch site and
// the idle `hlt`) and one in `rehome_dead_core`, so a knob-off build carries none of it and nothing above moves.
#[cfg(feature = "tickless")]
pub mod tickless {
    //! CHARTER: Kernel — kernel-by-ruling (seat: wave36 arc TICKLESS, rmbp-ledger B765): the idle core's LAPIC timer.
    //!
    //! NO_HZ_IDLE shape. A core that RUNS a task keeps the periodic 1 kHz tick: its nearest deadline is the quantum,
    //! which `timer_preempt` counts in ticks, and the 1 ms tick-gap instruments (HIDSTALL2's `pump_core_hold`, U3.5's
    //! IRQ window, aging) keep their meaning. A core whose run queue came up empty (`run()`'s idle arm, IF=0) arms the
    //! timer ONE-SHOT to its nearest deadline — the earliest of its `SLEEPERS` (ticks are ms), on core 0 the
    //! input-wait backstop, and the `IDLE_BEAT_MS` beat that keeps the ISR-hosted sibling watches alive on an all-idle
    //! machine — and halts. On the wake, the ticks the timer did not deliver are CREDITED to `percpu.ticks` before
    //! the loop top drains sleepers, so every tick-domain reader sees milliseconds as before. On dispatch the
    //! periodic tick comes back. Periodic always: core 0 while the ms clock IS its tick (BP-cores-5, a non-invariant
    //! TSC), and the HID pump core (HIDSTALL2 reads its tick gap as a masked hold; its pump naps 1 tick anyway).
    //!
    //! Data: every array here is written only by its own core in scheduler context (IF=0) and read cross-core relaxed
    //! by `census`. `SLEEPERS[cpu]` is read under its own lock, alone, exactly as `drain_due_sleepers` takes it.
    use super::{apic, percpu, INPUT_WAIT_BACKSTOP_DUE, MAX_CPUS, SCHED_ACTIVE, SLEEPERS};
    use core::sync::atomic::{AtomicBool, AtomicU64, Ordering::*};

    /// The longest an idle core sleeps with nothing due: the beat. 5 wakes/s, inside M2's 10 (one per 100 ms).
    pub const IDLE_BEAT_MS: u64 = 200;
    /// Added to every one-shot so a calibration error between the APIC rate and the clock cannot fire it before the
    /// deadline's millisecond (an early wake finds nothing due and re-arms: one more wake). A calibration GUESS: the
    /// fixture prints the measured arm-vs-wake error (`arm_err_us late= early=`) so the bench can size it.
    pub const SLACK_US: u64 = 50;

    static ONESHOT: [AtomicBool; MAX_CPUS] = [const { AtomicBool::new(false) }; MAX_CPUS];
    /// Idle `hlt` exits on this core (both modes): the M2 per-core wake counter.
    static WAKES: [AtomicU64; MAX_CPUS] = [const { AtomicU64::new(0) }; MAX_CPUS];
    /// The last one-shot armed on this core, in us (0 = periodic).
    static ARM_US: [AtomicU64; MAX_CPUS] = [const { AtomicU64::new(0) }; MAX_CPUS];
    /// Largest measured timer-wake error against the armed interval, late and early (us), any core.
    static ERR_LATE_US: AtomicU64 = AtomicU64::new(0);
    static ERR_EARLY_US: AtomicU64 = AtomicU64::new(0);

    /// What `idle_arm` hands `idle_exit`: the clock, the tick count and the TSC at the halt, and the armed interval
    /// (0 = this halt was periodic).
    pub struct Idle {
        t0_ms: u64,
        tick0: u64,
        t0_cyc: u64,
        armed_us: u64,
    }

    /// May core `cpu` go tickless? Scheduling live, the LAPIC timer calibrated, not core 0 while the ms clock is its
    /// tick (BP-cores-5), not the HID pump core.
    pub fn eligible(cpu: usize) -> bool {
        SCHED_ACTIVE.load(Acquire)
            && apic::apic_timer_hz() != 0
            && !(cpu == 0 && !crate::arch::clockcore::tsc_clock())
            && cpu != crate::hidstall::pump_cpu()
    }

    /// The idle arm, IF=0, just before `sti; hlt`: arm the one-shot to the nearest deadline, or keep (restore) the
    /// periodic tick on an ineligible core.
    pub(super) fn idle_arm(cpu: usize) -> Idle {
        let tick0 = percpu::this_cpu().ticks.load(Relaxed);
        let t0_ms = crate::arch::ms();
        let t0_cyc = crate::arch::now_cycles();
        if cpu >= MAX_CPUS || !eligible(cpu) {
            if cpu < MAX_CPUS && ONESHOT[cpu].swap(false, Relaxed) {
                apic::timer_periodic();
                ARM_US[cpu].store(0, Relaxed);
            }
            return Idle { t0_ms, tick0, t0_cyc, armed_us: 0 };
        }
        let us = nearest_ms(cpu, tick0, t0_ms) * 1000 + SLACK_US;
        apic::timer_oneshot_us(us);
        ONESHOT[cpu].store(true, Relaxed);
        ARM_US[cpu].store(us, Relaxed);
        Idle { t0_ms, tick0, t0_cyc, armed_us: us }
    }

    /// Milliseconds to this core's nearest deadline: its earliest sleeper (deadlines are in its tick domain, 1 tick =
    /// 1 ms), the input-wait backstop on core 0 (one core runs it for the machine), capped by the beat; at least 1.
    fn nearest_ms(cpu: usize, tick0: u64, now_ms: u64) -> u64 {
        let mut d = IDLE_BEAT_MS;
        for s in SLEEPERS[cpu].lock().iter() {
            d = d.min(s.deadline.saturating_sub(tick0));
        }
        if cpu == 0 {
            d = d.min(INPUT_WAIT_BACKSTOP_DUE.load(Relaxed).saturating_sub(now_ms));
        }
        d.max(1)
    }

    /// Right after the `hlt` returns, IF=0: count the wake, credit the ticks the one-shot did not deliver (elapsed
    /// ms minus ticks taken, never negative), and on a timer wake note its error against the armed interval.
    pub(super) fn idle_exit(cpu: usize, t: Idle) {
        if cpu >= MAX_CPUS {
            return;
        }
        WAKES[cpu].fetch_add(1, Relaxed);
        if t.armed_us == 0 {
            return;
        }
        let p = percpu::this_cpu();
        let taken = p.ticks.load(Relaxed).wrapping_sub(t.tick0);
        let elapsed = crate::arch::ms().saturating_sub(t.t0_ms);
        if elapsed > taken {
            p.ticks.fetch_add(elapsed - taken, Relaxed);
        }
        if taken == 1 {
            note_err(t.t0_cyc, t.armed_us); // the timer ISR ticked once: the one-shot fired (an IPI does not tick)
        }
    }

    /// The measured arm-vs-wake error of one timer wake (TSC us against the armed interval).
    fn note_err(t0_cyc: u64, armed_us: u64) {
        let hz = apic::tsc_hz();
        if hz == 0 {
            return;
        }
        let el_us = (crate::arch::now_cycles().wrapping_sub(t0_cyc) as u128 * 1_000_000 / hz as u128) as u64;
        if el_us * 2 < armed_us {
            return; // a tick latched before the arm, not this one-shot
        }
        if el_us >= armed_us {
            ERR_LATE_US.fetch_max(el_us - armed_us, Relaxed);
        } else {
            ERR_EARLY_US.fetch_max(armed_us - el_us, Relaxed);
        }
    }

    /// The dispatch site (a task is about to run here): give a core leaving a tickless idle its periodic tick back.
    #[inline]
    pub(super) fn on_dispatch(cpu: usize) {
        if cpu < MAX_CPUS && ONESHOT[cpu].load(Relaxed) {
            ONESHOT[cpu].store(false, Relaxed);
            ARM_US[cpu].store(0, Relaxed);
            apic::timer_periodic();
        }
    }

    /// `(wakes, last armed us, one-shot now)` for core `cpu` — the `tests tickless` census.
    pub fn census(cpu: usize) -> (u64, u64, bool) {
        if cpu >= MAX_CPUS {
            return (0, 0, false);
        }
        (WAKES[cpu].load(Relaxed), ARM_US[cpu].load(Relaxed), ONESHOT[cpu].load(Relaxed))
    }

    /// The largest measured timer-wake error, `(late_us, early_us)`.
    pub fn arm_err_us() -> (u64, u64) {
        (ERR_LATE_US.load(Relaxed), ERR_EARLY_US.load(Relaxed))
    }
}

// ── PUMPPARK (rmbp-ledger B839) — the pump loop parks ANY broken step; a truly dead instance's locks go back ─────────
// HDARING (B811) parked a step that kept killing the singleton, but only net-hda's HDA half honoured it. Now the pump
// loop (main.rs `usb_pump`) asks [`singleton_step_go`] before every parkable step (each step's statements sit inside
// `if singleton_step_go(P_X) { … }`, closed before the step's `pump_seg` mark, so the lag order still advances); the
// park table is per step (`SGL_PARK_UNTIL`), so two parked steps never un-park each other; every step is parkable but
// `STEP_NEVER_PARK` (the input pumps and the re-home carrier). At a park's `until` the step's OWN probe
// ([`singleton_step_probe`]; HDA's VENDOR_ID verb first) decides: answered -> unparked, silent -> parked again; a step
// with no probe unparks on the timer. M3: a superseded instance that was CURRENT on the core the steal declared dead
// ([`rehome_dead_core`]) is noted; the fresh instance, >= DEAD_CONFIRM_MS later, releases its locks POISONED through
// `sync::release_task(tid, "pump-dead")` ONLY IF that core still publishes the tid as current and its tick count has
// not moved (no timer IRQ: halted, or masked for good). A parked instance and the wedge path never release (BP-cores-11:
// a superseded instance is a revenant that may run). Blueprint: cores.md BP-cores-21, BP-cores-14.

/// PUMPPARK — per step, the skips the pump loop made while it was parked (`tests gatesteal2` LEG 4 reads them).
static SGL_SKIPS: [AtomicU32; 32] = [const { AtomicU32::new(0) }; 32];
/// PUMPPARK — bit `step` set = this park's first skip has been said.
static SGL_SKIP_SAID: AtomicU32 = AtomicU32::new(0);
/// PUMPPARK — parks this boot (deaths and the fixture): `parked_steps=`.
static SGL_PARKS: AtomicU32 = AtomicU32::new(0);
/// PUMPPARK — per step, its unpark probe (a `fn() -> bool` as usize; 0 = none: the timer unparks).
static SGL_PROBE: [AtomicUsize; 32] = [const { AtomicUsize::new(0) }; 32];
/// PUMPPARK — the noted dead instance (0 = none), its core, that core's tick count and the ms at the note.
static SGL_DEAD_TID: AtomicU64 = AtomicU64::new(0);
static SGL_DEAD_CPU: AtomicUsize = AtomicUsize::new(usize::MAX);
static SGL_DEAD_TICKS: AtomicU64 = AtomicU64::new(0);
static SGL_DEAD_AT: AtomicU64 = AtomicU64::new(0);
/// PUMPPARK — dead instances whose locks were released: `released_dead=`.
static SGL_DEAD_RELEASED: AtomicU32 = AtomicU32::new(0);
/// PUMPPARK — a noted instance is confirmed dead no sooner than this after its note (on top of the 1.5 s steal bound).
const DEAD_CONFIRM_MS: u64 = 1_000;

/// PUMPPARK — park `step` for `ms` from `now` (the death path and the fixture share it).
fn step_park(step: u8, now: u64, ms: u64) {
    if step == 0 || step >= 32 {
        return;
    }
    SGL_PARK_AT[step as usize].store(now.max(1), Ordering::Relaxed);
    SGL_SKIP_SAID.fetch_and(!(1u32 << step), Ordering::AcqRel);
    SGL_PARK_UNTIL[step as usize].store((now + ms).max(1), Ordering::Release);
    SGL_PARKS.fetch_add(1, Ordering::AcqRel);
}

/// PUMPPARK — register `probe` as `step`'s unpark probe (`true` = the step's owner answers; runs on the pump at the
/// park's `until`, so it must be bounded).
pub fn singleton_step_probe(step: u8, probe: fn() -> bool) {
    if step != 0 && step < 32 {
        SGL_PROBE[step as usize].store(probe as usize, Ordering::Release);
    }
}

/// PUMPPARK — the pump loop's question before step `step`: `true` = run it. Parked and before `until`: the skip is
/// counted (said once per park) and `false`. At `until`: the step's probe answers -> unparked, `true`; silent -> parked
/// again, `false`; no probe -> unparked on the timer, `true`.
pub fn singleton_step_go(step: u8) -> bool {
    let Some(until) = singleton_step_parked(step) else { return true };
    let now = crate::arch::ms();
    if now >= until {
        let p = SGL_PROBE[step as usize].load(Ordering::Acquire);
        if p == 0 {
            step_unpark(step, "timer");
            return true;
        }
        // SAFETY: `p` was stored from a `fn() -> bool` in `singleton_step_probe`; fn pointers round-trip through usize.
        let probe: fn() -> bool = unsafe { core::mem::transmute::<usize, fn() -> bool>(p) };
        if probe() {
            step_unpark(step, "answered");
            return true;
        }
        singleton_step_repark(step, now);
    }
    let n = SGL_SKIPS[step as usize].fetch_add(1, Ordering::AcqRel) + 1;
    if SGL_SKIP_SAID.fetch_or(1u32 << step, Ordering::AcqRel) & (1u32 << step) == 0 {
        serial_println!(
            "[pump] step={} skipped parked_ms={} until={} skips={} (PUMPPARK B839: the step is off the pump until its probe answers or its timer runs out)",
            crate::video::lag::qs_step_name(step),
            now.saturating_sub(SGL_PARK_AT[step as usize].load(Ordering::Relaxed)),
            SGL_PARK_UNTIL[step as usize].load(Ordering::Relaxed),
            n
        );
    }
    false
}

/// PUMPPARK M3 — note the superseded instance `tid` that was CURRENT on `dead` when the steal's re-home restarted it
/// (one pending; a second note while one is pending is dropped — the fresh pump is confirming the first).
fn singleton_dead_note(dead: usize, tid: u64) {
    if tid == 0 || dead >= MAX_CPUS || SGL_DEAD_TID.load(Ordering::Acquire) != 0 {
        return;
    }
    SGL_DEAD_CPU.store(dead, Ordering::Relaxed);
    SGL_DEAD_TICKS.store(percpu::cpu(dead).map_or(0, |p| p.ticks.load(Ordering::Relaxed)), Ordering::Relaxed);
    SGL_DEAD_AT.store(crate::arch::ms().max(1), Ordering::Relaxed);
    SGL_DEAD_TID.store(tid, Ordering::Release);
}

/// PUMPPARK M3 — on the fresh instance's stamp: confirm a noted dead instance after DEAD_CONFIRM_MS. Still current on
/// its core with that core's ticks frozen -> its locks back POISONED through the ONE release; else a revenant, nothing.
fn singleton_dead_check(now: u64) {
    let tid = SGL_DEAD_TID.load(Ordering::Acquire);
    if tid == 0 || now.saturating_sub(SGL_DEAD_AT.load(Ordering::Relaxed)) < DEAD_CONFIRM_MS {
        return;
    }
    if SGL_DEAD_TID.compare_exchange(tid, 0, Ordering::AcqRel, Ordering::Relaxed).is_err() {
        return;
    }
    let cpu = SGL_DEAD_CPU.load(Ordering::Relaxed);
    let t0 = SGL_DEAD_TICKS.load(Ordering::Relaxed);
    let t1 = percpu::cpu(cpu).map_or(t0.wrapping_add(1), |p| p.ticks.load(Ordering::Relaxed));
    let still = current_task_id(cpu) == Some(tid);
    let after = now.saturating_sub(SGL_DEAD_AT.load(Ordering::Relaxed));
    if still && t1 == t0 {
        let n = crate::sync::release_task(tid, "pump-dead");
        SGL_DEAD_RELEASED.fetch_add(1, Ordering::AcqRel);
        serial_println!(
            "[pump] dead tid={} c{} halted ticks={} after_ms={} -> released={} (PUMPPARK B839: current on the core the steal declared dead, no timer tick since the note)",
            tid, cpu, t1, after, n
        );
    } else {
        serial_println!(
            "[pump] dead tid={} c{} revenant current={} ticks_moved={} after_ms={} -> nothing released (PUMPPARK B839)",
            tid, cpu, still as u8, t1.wrapping_sub(t0), after
        );
    }
}

/// PUMPPARK — `tests gatesteal2` LEG 4's park length (the step is unparked by its timer).
#[cfg(feature = "wc")]
const PUMPPARK_LEG_MS: u64 = 500;

/// PUMPPARK — `tests gatesteal2` LEG 4: `(pass, "pumppark=<ok|fail/<why>> skipped=<n> unparked=<timer|none>")`. Parks
/// usb-summary (its two calls are one-shot latched, a skip costs nothing) through [`step_park`] for PUMPPARK_LEG_MS;
/// PASS iff the pump loop skipped it at least twice, it unparked on its timer, and no dead release fired across the
/// test (`rd0`: legs 1-3 supersede revenants). Go-red by mutation: `singleton_step_go` returning `true` while parked ->
/// `skipped=0 -> pumppark=fail/no-skip`.
#[cfg(feature = "wc")]
fn pumppark_leg(rd0: u32) -> (bool, alloc::string::String) {
    let s = crate::video::lag::P_SUMMARY;
    let k0 = SGL_SKIPS[s as usize].load(Ordering::Acquire);
    let now = crate::arch::ms();
    step_park(s, now, PUMPPARK_LEG_MS);
    serial_println!(
        "[pump] step={} parked deaths=0 until={} (PUMPPARK B839: fixture)",
        crate::video::lag::qs_step_name(s),
        now + PUMPPARK_LEG_MS
    );
    let skipped = hold2_wait(PUMPPARK_LEG_MS, || SGL_SKIPS[s as usize].load(Ordering::Acquire) >= k0 + 2);
    let unparked = hold2_wait(PUMPPARK_LEG_MS + 2_000, || singleton_step_parked(s).is_none());
    if !unparked {
        step_unpark(s, "fixture");
    }
    let skips = SGL_SKIPS[s as usize].load(Ordering::Acquire).saturating_sub(k0);
    let released = SGL_DEAD_RELEASED.load(Ordering::Acquire).saturating_sub(rd0);
    let ok = skipped && unparked && released == 0;
    let why = if !skipped { "/no-skip" } else if !unparked { "/still-parked" } else if released != 0 { "/released-a-revenant" } else { "" };
    (
        ok,
        alloc::format!(
            "pumppark={}{} skipped={} unparked={}",
            if ok { "ok" } else { "fail" },
            why,
            skips,
            if unparked { "timer" } else { "none" }
        ),
    )
}

// ── HEAPREGION (rmbp-ledger B854) BINDSTACK: a SIZED JOINABLE spawn — `spawn_stack`'s caller-sized stack with
// `spawn_joinable`'s completion handle. The one caller is the UnaFS bind (`fs::unafs::bind_sized`): a caller whose own
// stack is 16 KiB parks in the join while the bind runs on `stack_bytes`. At the tail: no line above moves. ──

/// `spawn_joinable` with the USABLE stack span named (`STACK_GUARD` added below it by `spawn_inner`, as for every task).
/// A size passed here MUST come with its reason at the call site (`spawn_stack`'s rule).
pub fn spawn_joinable_stack(
    name: &'static str,
    entry: fn(usize),
    arg: usize,
    target_cpu: usize,
    stack_bytes: usize,
) -> JoinHandle {
    let done = Arc::new(Semaphore::new(0));
    done.init(); // reserve the waiter list BEFORE the task can run + post (alloc-free park)
    let id = spawn_inner(name, entry, arg, target_cpu, PRIO_NORMAL, stack_bytes, Some(done.clone()), None);
    JoinHandle { done, id }
}

// ── PUMPSTACK (rmbp-ledger B1006) — THE x86 usb-pump ON A MEASURED STACK, and the per-fixture high-water reading. ──
// Flight 38 boot 1 (narino, `docs/dev/evidence/rmbp-0915/flight38/FLIGHT38.md` on hw-rmbp, f38-boot1.log:3850-3856):
// `[stack] guard hit task=usb-pump size=16384 high=17712 holding=2`, the pump in its prtscr step right after
// `:: SHOTZIP: … -> PASS ::` (the PNG encode, then the shot's UnaFS write under the ticket: the two locks it held were
// `unafs` and `unafs-ticket`). The 16 KiB was the SOURCE, not a lost request: main.rs spawned the x86 pump through
// [`spawn`] (TASK_STACK_SIZE); the Pi's `PUMP_PATH_STACK_SIZE` (main.rs tail) is aarch64-only and never reached x86.
// The cure is RENDSTACK's: [`spawn_stack`] with a measured size, at the primary spawn (main.rs, renamed in place) AND
// at the singleton restart ([`singleton_restart`], in place), whose one registrant is the pump — sizing only the first
// would put every re-homed pump (f38: `deaths=3`) back on 16 KiB. 32 KiB: `high=17712` is a FLOOR (the guard stopped
// the descent), 32768 is 1.85x it, and RENDSTACK read 15536-15600 B on render's comparable pass at 32 KiB. A future
// reading near the size is answered by a bigger number and the guard's verdict, never a raised TASK_STACK_SIZE.
// Owed (B1006): PUMP-FIXTURE-AUDIT (every pump step's high-water on metal, prtscr's encode+save first), STACK-POOL-ONE
// (one size table for both arches). At the tail: no line above moves.

/// PUMPSTACK — the x86 usb-pump's USABLE stack span (the x86 twin of main.rs's aarch64 `PUMP_PATH_STACK_SIZE`).
/// X86STACKPAPER (SR10335): 48 KiB; its deepest road by calls is 33,416 B (a notice's click that opens the file browser).
pub const PUMP_PATH_STACK_SIZE: usize = STORE_STACK_SIZE;

/// PUMPSTACK — `(name, lifetime high-water, usable size)` of the task CURRENT on this core: RENDSTACK's
/// [`stack_high_water`] reading, one more caller (`tests::run`'s per-fixture `[tests] fixture=` line). Read with
/// interrupts masked so the caller cannot migrate between the core lookup and the scan; `None` off a scheduled task.
#[cfg(feature = "witness")]
pub fn current_stack_high() -> Option<(&'static str, usize, usize)> {
    x86_64::instructions::interrupts::without_interrupts(|| {
        let cpu = percpu::this_cpu().cpu_index as usize;
        if cpu >= MAX_CPUS {
            return None;
        }
        let raw = SCHED[cpu].current.load(Ordering::Acquire) as *const Task;
        if raw.is_null() {
            return None;
        }
        // SAFETY: the task running on THIS core with IF=0; nothing can free its Box underneath us.
        let task = unsafe { &*raw };
        Some((task.name, stack_high_water(task), task.stack.len() - STACK_GUARD))
    })
}

// ══ NVMEPREEMPTOFF (zenbook-ledger Z52) — the per-CPU preempt-off count ══
// A task that must not be switched out while it runs with interrupts ON (nvme's `cq_wait`: the `CTRL` holder asleep in
// `sti; hlt`) brackets that span with `preemptoff::disable()` / `enable()`. Only `timer_preempt` (the one involuntary
// switch site) reads the count: a preempt that falls DUE while it is held is deferred — the quantum runs out as usual,
// `need_resched` stays set — and fires on the first tick after `enable` through the existing switch (no re-arm, no IPI).
// The count is per CPU (an array beside `SCHED`, not a `SchedCpu` field: at the tail, no line above moves), written only
// by its own CPU with IF=0. A count still held when the CPU dispatches is a leak (a voluntary switch or a death inside
// the span): `on_dispatch` resets it and says so once. x86 only; owed: PREEMPTOFF-ARM (the aarch64 twin), PREEMPTOFF-AUDIT
// (which `without_interrupts` spans become preempt-off), PREEMPTOFF-SLEEPCHECK (name a yield inside the span at its site).
pub mod preemptoff {
    use super::{percpu, ACCT, MAX_CPUS, QUANTUM_TICKS, SCHED};
    use core::panic::Location;
    use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, AtomicU64, Ordering};

    /// The preempt-off count per CPU (0 = preemptible). Written only by its own CPU with interrupts masked.
    static OFF: [AtomicU32; MAX_CPUS] = [const { AtomicU32::new(0) }; MAX_CPUS];
    /// A preempt fell due while the count was held and is waiting for the first tick after `enable`.
    static PENDING: [AtomicBool; MAX_CPUS] = [const { AtomicBool::new(false) }; MAX_CPUS];
    /// Spans that deferred a due preempt (`deferred=` on the nvme test line, summed), and deferred preempts that fired.
    static DEFERRED: [AtomicU32; MAX_CPUS] = [const { AtomicU32::new(0) }; MAX_CPUS];
    static FIRED: [AtomicU32; MAX_CPUS] = [const { AtomicU32::new(0) }; MAX_CPUS];
    static ENABLE_ZERO_SAID: AtomicBool = AtomicBool::new(false);
    static LEAK_SAID: AtomicBool = AtomicBool::new(false);
    /// PREEMPTOFFX86STALEDROP (rmbp-ledger B1069), Z89's holder record on x86: this CPU's holder — the task (0 = no task)
    /// and the site of the outermost take — written by its own CPU with IF=0 at the 0 -> 1 take; read by `on_dispatch`.
    static HOLD_TID: [AtomicU64; MAX_CPUS] = [const { AtomicU64::new(0) }; MAX_CPUS];
    static HOLD_SITE: [AtomicPtr<Location<'static>>; MAX_CPUS] = [const { AtomicPtr::new(core::ptr::null_mut()) }; MAX_CPUS];
    /// B1069, Z91's epoch on x86: bumped by its own CPU at the 0 -> 1 take (`note_holder`) and at the dispatch-time reset
    /// (`on_dispatch`); a `Held` keeps the value it took under. The holder whose count this CPU last reset (the KAT's witness).
    static HOLD_EPOCH: [AtomicU32; MAX_CPUS] = [const { AtomicU32::new(0) }; MAX_CPUS];
    static LAST_RESET_TID: [AtomicU64; MAX_CPUS] = [const { AtomicU64::new(0) }; MAX_CPUS];
    /// B1069: holds given back with a stale epoch this boot (the KAT's own given back): `stale_drop=`; the once-line's latch.
    static STALE_DROPS: AtomicU32 = AtomicU32::new(0);
    static STALE_SAID: AtomicBool = AtomicBool::new(false);

    #[inline]
    fn this_cpu() -> usize {
        percpu::this_cpu().cpu_index as usize
    }

    /// Hold this CPU's preempt-off count (nests; saturates at `u32::MAX`). Masked around the read so the caller cannot
    /// migrate between reading its CPU and writing that CPU's count. B1069: the bare take records its holder too (a
    /// fixture's pair; every non-fixture pair carries a [`Held`] from [`hold`]).
    #[track_caller]
    pub fn disable() {
        let _ = take_at(Location::caller());
    }

    /// PREEMPTOFFX86STALEDROP (rmbp-ledger B1069): one hold of this CPU's count — the CPU it was taken on and that CPU's
    /// epoch at the take. Given back only by [`put`], which releases nothing when the count was reset under it.
    #[must_use = "a preempt-off hold is given back by preemptoff::put"]
    pub struct Held {
        cpu: u32,
        epoch: u32,
    }

    impl Held {
        /// One word for a static holder (the block loan's `LOAN_HELD`): `(cpu + 1) << 32 | epoch`, never 0.
        pub fn into_word(self) -> u64 {
            ((self.cpu as u64 + 1) << 32) | self.epoch as u64
        }
        /// The hold back from [`Held::into_word`]'s word; `None` for 0 (no hold).
        pub fn from_word(w: u64) -> Option<Held> {
            if w == 0 {
                return None;
            }
            Some(Held { cpu: ((w >> 32) - 1) as u32, epoch: w as u32 })
        }
    }

    /// B1069: take this CPU's count, carrying the epoch to the matching [`put`] (the pair shape: nvme `cq_wait`, the
    /// block loan). The outermost take records this task and the caller's site as the holder.
    #[track_caller]
    pub fn hold() -> Held {
        take_at(Location::caller())
    }

    /// B1069: give a [`hold`] back — through [`release`], on the CPU it was taken on.
    pub fn put(h: Held) {
        release(h.cpu as usize, h.epoch);
    }

    /// B1069: the one take (masked): the count +1 (saturating, RMW so a cross-CPU `put` cannot lose it); 0 -> 1 records
    /// the holder and bumps the epoch (`note_holder`), a nested take keeps the current epoch.
    fn take_at(site: &'static Location<'static>) -> Held {
        x86_64::instructions::interrupts::without_interrupts(|| {
            let cpu = this_cpu();
            if cpu >= MAX_CPUS {
                return Held { cpu: MAX_CPUS as u32, epoch: 0 };
            }
            let epoch = match OFF[cpu].fetch_update(Ordering::AcqRel, Ordering::Relaxed, |n| Some(n.saturating_add(1))) {
                Ok(0) => note_holder(cpu, site),
                _ => HOLD_EPOCH[cpu].load(Ordering::Relaxed),
            };
            Held { cpu: cpu as u32, epoch }
        })
    }

    /// B1069 (Z89's `note_holder`): record `cpu`'s holder at its outermost take and bump its epoch, returning the new one.
    fn note_holder(cpu: usize, site: &'static Location<'static>) -> u32 {
        HOLD_TID[cpu].store(SCHED[cpu].current_tid.load(Ordering::Relaxed), Ordering::Relaxed);
        HOLD_SITE[cpu].store(site as *const Location<'static> as *mut Location<'static>, Ordering::Relaxed);
        HOLD_EPOCH[cpu].fetch_add(1, Ordering::Relaxed).wrapping_add(1)
    }

    /// B1069 (Z91's `release`): masked, so on its own CPU the compare and the decrement cannot straddle a dispatch. Epoch
    /// still `cpu`'s: one decrement (at 0: the unpaired-enable refusal). Stale (the count was reset under this hold and may
    /// now be a later hold's): nothing released, counted, said once. A CROSS-CPU put (a holder migrated out of a held
    /// span) compares and decrements another CPU's slot in two atomics: a reset + retake between them is not closed
    /// (PREEMPTOFF-ARM-STALEXCORE, owed, both arches).
    fn release(cpu: usize, epoch: u32) {
        if cpu >= MAX_CPUS {
            return;
        }
        // 0 = released, 1 = stale, 2 = the count was already 0.
        let (code, now, tid) = x86_64::instructions::interrupts::without_interrupts(|| {
            let now = HOLD_EPOCH[cpu].load(Ordering::Relaxed);
            let me = this_cpu();
            let tid = if me < MAX_CPUS { SCHED[me].current_tid.load(Ordering::Relaxed) } else { 0 };
            if now != epoch {
                STALE_DROPS.fetch_add(1, Ordering::Relaxed);
                return (1u8, now, tid);
            }
            match OFF[cpu].fetch_update(Ordering::AcqRel, Ordering::Relaxed, |n| n.checked_sub(1)) {
                Ok(_) => (0u8, now, tid),
                Err(_) => (2u8, now, tid),
            }
        });
        if code == 1 && !STALE_SAID.swap(true, Ordering::AcqRel) {
            serial_println!(
                "[sched] preempt-off stale drop cpu={} holder={} epoch={}/{} -> not released (PREEMPTOFFX86STALEDROP B1069)",
                cpu, tid, epoch, now
            );
        }
        if code == 2 && !ENABLE_ZERO_SAID.swap(true, Ordering::AcqRel) {
            serial_println!("[sched] preempt_enable refused cpu={} — count already 0 (unpaired enable)", cpu);
        }
    }

    /// B1069: holds given back with a stale epoch this boot (the KAT's own given back): `stale_drop=`.
    pub fn stale_drops() -> u32 {
        STALE_DROPS.load(Ordering::Relaxed)
    }

    /// Release one hold. An enable with the count already 0 is refused by name (once a boot) and changes nothing.
    pub fn enable() {
        let refused = x86_64::instructions::interrupts::without_interrupts(|| {
            let cpu = this_cpu();
            if cpu >= MAX_CPUS {
                return None;
            }
            match OFF[cpu].fetch_update(Ordering::AcqRel, Ordering::Relaxed, |n| n.checked_sub(1)) {
                Ok(_) => None,
                Err(_) => Some(cpu),
            }
        });
        if let Some(cpu) = refused {
            if !ENABLE_ZERO_SAID.swap(true, Ordering::AcqRel) {
                serial_println!("[sched] preempt_enable refused cpu={} — count already 0 (unpaired enable)", cpu);
            }
        }
    }

    /// `timer_preempt`'s fold (IF=0, reached only when a preempt is DUE): true = defer it (the count is held), false =
    /// switch. The first due tick after `enable` finds `PENDING` and counts the deferred preempt as fired.
    pub(super) fn defer(cpu: usize) -> bool {
        if cpu >= MAX_CPUS {
            return false;
        }
        if OFF[cpu].load(Ordering::Relaxed) > 0 {
            if !PENDING[cpu].swap(true, Ordering::Relaxed) {
                DEFERRED[cpu].fetch_add(1, Ordering::Relaxed);
            }
            return true;
        }
        if PENDING[cpu].swap(false, Ordering::Relaxed) {
            FIRED[cpu].fetch_add(1, Ordering::Relaxed);
        }
        false
    }

    /// The dispatch fold (IF=0, `run()`): a count the departed task left behind is reset and named once. B1069 (Z89's
    /// rule): the recorded holder itself re-dispatched keeps its count; any other incoming task resets it, bumps the
    /// epoch (every hold taken before the reset is stale) and the line names the holder and its site.
    pub(super) fn on_dispatch(cpu: usize, incoming: u64) {
        if cpu >= MAX_CPUS {
            return;
        }
        if OFF[cpu].load(Ordering::Relaxed) == 0 {
            return;
        }
        let holder = HOLD_TID[cpu].load(Ordering::Relaxed);
        if holder == incoming {
            return;
        }
        let n = OFF[cpu].swap(0, Ordering::AcqRel);
        PENDING[cpu].store(false, Ordering::Relaxed);
        HOLD_EPOCH[cpu].fetch_add(1, Ordering::Relaxed);
        LAST_RESET_TID[cpu].store(holder, Ordering::Relaxed);
        if n != 0 && !LEAK_SAID.swap(true, Ordering::AcqRel) {
            let site = HOLD_SITE[cpu].load(Ordering::Relaxed) as *const Location<'static>;
            // SAFETY: only ever stored from a `&'static Location<'static>` (`note_holder`); null until the first take.
            let (file, line) = match unsafe { site.as_ref() } {
                Some(l) => (l.file(), l.line()),
                None => ("?", 0),
            };
            serial_println!(
                "[sched] preempt-off leaked cpu={} count={} holder={} site={}:{} -> reset at dispatch (NVMEPREEMPTOFF Z52)",
                cpu, n, holder, file, line
            );
        }
    }

    /// Spans that deferred a due preempt this boot, over every CPU.
    pub fn deferred_total() -> u32 {
        DEFERRED.iter().fold(0u32, |a, d| a.wrapping_add(d.load(Ordering::Relaxed)))
    }

    /// `tests preemptoff`: hold the count over more than two quanta with interrupts ON, check nothing switched this
    /// task out, then release it and check the deferred preempt fired on a following tick.
    pub fn selftest() {
        if crate::arch::irqs_masked() {
            serial_println!(":: PREEMPTOFF: -> SKIP(masked) ::");
            return;
        }
        const BOUND_MS: u64 = 200;
        let ticks = || percpu::this_cpu().ticks.load(Ordering::Relaxed);
        let want = 2 * QUANTUM_TICKS as u64 + 1;
        disable();
        let cpu = this_cpu();
        if cpu >= MAX_CPUS {
            enable();
            serial_println!(":: PREEMPTOFF: -> SKIP(no-cpu) ::");
            return;
        }
        let tid0 = SCHED[cpu].current_tid.load(Ordering::Relaxed);
        let sw0 = ACCT[cpu].ctx_switches.load(Ordering::Relaxed);
        let f0 = FIRED[cpu].load(Ordering::Relaxed);
        let t0 = ticks();
        let m0 = crate::arch::ms();
        while ticks().wrapping_sub(t0) < want
            && crate::arch::ms().wrapping_sub(m0) < BOUND_MS
        {
            core::hint::spin_loop();
        }
        let held_ticks = ticks().wrapping_sub(t0);
        let switched = (this_cpu() != cpu) as u64
            + ACCT[cpu].ctx_switches.load(Ordering::Relaxed).wrapping_sub(sw0)
            + (SCHED[cpu].current_tid.load(Ordering::Relaxed) != tid0) as u64;
        let pending = PENDING[cpu].load(Ordering::Relaxed);
        enable();
        // The deferred switch comes with this CPU's next tick: the wait counts ticks, for a busy host may hold them back.
        let (m1, t1) = (crate::arch::ms(), ticks());
        while FIRED[cpu].load(Ordering::Relaxed) == f0
            && ticks().wrapping_sub(t1) < want
            && crate::arch::ms().wrapping_sub(m1) < 25 * BOUND_MS
        {
            core::hint::spin_loop();
        }
        let deferred = FIRED[cpu].load(Ordering::Relaxed).wrapping_sub(f0);
        let reason = if held_ticks < 2 * QUANTUM_TICKS as u64 {
            Some("few-ticks")
        } else if switched != 0 {
            Some("switched")
        } else if !pending {
            Some("not-held")
        } else if deferred != 1 {
            Some("not-fired")
        } else {
            None
        };
        match reason {
            None => serial_println!(":: PREEMPTOFF: held_ticks={} switched=0 deferred=1 -> PASS ::", held_ticks),
            Some(r) => serial_println!(
                ":: PREEMPTOFF: held_ticks={} switched={} deferred={} -> FAIL reason={} ::",
                held_ticks, switched, deferred, r
            ),
        }
    }

    // ══════════ PREEMPTOFFAUDIT (zenbook-ledger Z57) — the scoped hold and the census KAT ══════════

    /// PREEMPTOFFAUDIT: the `without_interrupts`-shaped preempt-off span — this CPU's count held around `f`, interrupts
    /// as the caller had them. The guard's Drop releases the count, so an unwinding `f` still enables.
    #[track_caller]
    pub fn scoped<R>(f: impl FnOnce() -> R) -> R {
        struct Off(Option<Held>);
        impl Drop for Off {
            fn drop(&mut self) {
                if let Some(h) = self.0.take() {
                    put(h); // B1069: the span's own hold, epoch carried
                }
            }
        }
        let _off = Off(Some(take_at(Location::caller())));
        f()
    }

    /// This CPU's number and its count of switches in one word: the same twice = nothing switched the caller out between.
    pub fn switches() -> u64 {
        let c = this_cpu();
        ACCT.get(c).map_or(u64::MAX, |a| a.ctx_switches.load(Ordering::Relaxed) + ((c as u64) << 48))
    }

    /// PREEMPTOFFSDHC (zenbook-ledger Z61): `(this CPU's preempt-off count is held, the current task id or u64::MAX)`,
    /// read masked so the CPU cannot change between the two words — the sdhc CARD span's witness.
    pub fn witness() -> (bool, u64) {
        x86_64::instructions::interrupts::without_interrupts(|| {
            let cpu = this_cpu();
            if cpu >= MAX_CPUS {
                return (false, u64::MAX);
            }
            let held = OFF[cpu].load(Ordering::Relaxed) > 0;
            let tid = match SCHED[cpu].current_tid.load(Ordering::Relaxed) {
                0 => u64::MAX,
                id => id,
            };
            (held, tid)
        })
    }

    /// PREEMPTOFFAUDIT M1: the census of the x86 kernel's `without_interrupts` call sites (cores.md §4, the Z57 row): 178
    /// sites at 611cf90b9, corrected by PREEMPTOFFFAT Z65: fat.rs:1027/:1133 are aarch64-only, so 176 — 13 I (ISR or CPU
    /// state), 136 II (holder non-preemption only), 27 III (both); ONE converted to preempt-off (`block::hold::with`); B1035: the MOUNT site READS only.
    pub const AUDIT_SITES: u32 = 176;
    pub const AUDIT_ISR: u32 = 13;
    pub const AUDIT_HOLDER: u32 = 136;
    pub const AUDIT_BOTH: u32 = 27;
    pub const AUDIT_CONVERTED: u32 = 1; pub const AUDIT_CONVERTED_UNAFS: u32 = cfg!(feature = "wc") as u32; // UNAFSREADUNMASKED (rmbp-ledger B1035): the MOUNT hold (`fs/unafs.rs` `attempt_span`, was :793) runs preempt-off for READS on a card/AHCI/NVMe medium (`with_unafs_read`); it still masks writes, so the site stays in the census and in II (sites=/holder= unchanged, Z65's rule)

    /// `tests preemptaudit`: take the block hold from a task with interrupts ON; inside it interrupts must still be on,
    /// a timer tick must arrive on this CPU, and nothing may switch this task out (Z52's reading).
    #[cfg(any(feature = "ahci", feature = "nvme"))]
    pub fn audit_selftest() {
        if crate::arch::irqs_masked() {
            serial_println!(":: PREEMPTAUDIT: -> SKIP(masked) ::");
            return;
        }
        let (on, ticks, switched) = crate::drivers::block::hold::with(
            50,
            false,
            || Some(()),
            |_| (false, 0u64, u64::MAX),
            |()| {
                let on = !crate::arch::irqs_masked();
                let cpu = this_cpu();
                if cpu >= MAX_CPUS {
                    return (on, 0u64, u64::MAX);
                }
                let tid0 = SCHED[cpu].current_tid.load(Ordering::Relaxed);
                let sw0 = ACCT[cpu].ctx_switches.load(Ordering::Relaxed);
                let t0 = percpu::this_cpu().ticks.load(Ordering::Relaxed);
                let c0 = crate::arch::now_cycles();
                let bound = crate::drivers::block::wait::cycles_ms(20);
                while percpu::this_cpu().ticks.load(Ordering::Relaxed).wrapping_sub(t0) < 2
                    && crate::arch::now_cycles().wrapping_sub(c0) < bound
                {
                    core::hint::spin_loop();
                }
                let ticks = percpu::this_cpu().ticks.load(Ordering::Relaxed).wrapping_sub(t0);
                let switched = (this_cpu() != cpu) as u64
                    + ACCT[cpu].ctx_switches.load(Ordering::Relaxed).wrapping_sub(sw0)
                    + (SCHED[cpu].current_tid.load(Ordering::Relaxed) != tid0) as u64;
                (on, ticks, switched)
            },
        );
        // PREEMPTOFFSDHC (zenbook-ledger Z61): the sdhc leg, after the hold — `sdhc_audit_leg` below.
        #[cfg(feature = "sdhcblk")]
        let (sdhc_word, sdhc_sw): (&'static str, u64) = sdhc_audit_leg();
        #[cfg(not(feature = "sdhcblk"))]
        let (sdhc_word, sdhc_sw): (&'static str, u64) = ("skip(no-sdhcblk)", 0);
        let converted_sdhc = cfg!(feature = "sdhcblk") as u32;
        let switched = switched.saturating_add(sdhc_sw);
        let (lw, lw_us) = crate::drivers::block::xhci_loan_wait_kat(); #[cfg(feature = "uvc")] let (pp, py): (&'static str, &'static str) = crate::drivers::xhci::ptp::loan_path_kat(); #[cfg(not(feature = "uvc"))] let (pp, py): (&'static str, &'static str) = ("skip(no-uvc)", "skip(no-uvc)"); let ls = crate::drivers::block::xhci_loan_shed_count(); let lk = crate::drivers::block::xhci_loan_shed_kat(); #[cfg(feature = "unafs")] let ul: &'static str = crate::fs::unafs::unafs_leg(); #[cfg(not(feature = "unafs"))] let ul: &'static str = "skip(no-unafs)"; let pk = crate::drivers::xhci::poll_cap_kat(); let hk = crate::drivers::xhci::pump_holder_kat(); let sk = stale_kat(); let sl = sleep_kat(); let reason = if !on { // PREEMPTOFFXHCILOAN (Z62) leg: the masked claimant on a running block-loan holder (`loan_wait=`)
            Some("masked")
        } else if ticks == 0 {
            Some("no-tick")
        } else if switched != 0 {
            Some("switched")
        } else if sdhc_word == "masked" {
            Some("sdhc-masked")
        } else if sdhc_word == "not-held" {
            Some("sdhc-not-held")
        } else if sdhc_word == "err" {
            Some("sdhc-read")
        } else if !(lw == "ok" || lw.starts_with("skip")) { Some("loan-wait") } else if !(pp == "ok" || pp.starts_with("skip")) { Some("ptp-path") } else if !(py == "ok" || py.starts_with("skip")) { Some("ptp-yield") } else if !(lk == "ok" || lk.starts_with("skip")) { Some("shed-kat") } else if !(ul == "ok" || ul.starts_with("skip")) { Some("unafs-leg") } else if !(pk == "ok" || pk.starts_with("skip")) { Some("poll-cap-kat") } else if !(hk == "ok" || hk.starts_with("skip")) { Some("pump-kat") } else if sk != "ok" { Some("stale-kat") } else if sl != "ok" { Some("sleep-kat") } else {
            None
        };
        match reason {
            None => serial_println!(
                ":: PREEMPTAUDIT: sites={} isr={} holder={} both={} converted={} converted_sdhc={} converted_unafs={} unafs_leg={} sdhc_irq_on={} hold_irq_on=ok tick_in_hold=ok switched=0 loan_wait={} loan_wait_us={} ptp_path={} ptp_yield={} ptp_yield_windows={} loan_shed={} loan_shed_kat={} loan_shed_us={} poll_cap={} poll_cap_kat={} pump_kat={} stale_drop={} stale_kat={} sleep_in_span={} sleep_kat={} -> PASS ::",
                AUDIT_SITES, AUDIT_ISR, AUDIT_HOLDER, AUDIT_BOTH, AUDIT_CONVERTED, converted_sdhc, AUDIT_CONVERTED_UNAFS, ul, sdhc_word, lw, lw_us, pp, py, { #[cfg(feature = "uvc")] let w = crate::drivers::xhci::ptp::loan_yield_kat_windows(); #[cfg(not(feature = "uvc"))] let w = 0u32; w }, ls, lk, crate::drivers::block::xhci_loan_shed_control_us(), crate::drivers::xhci::poll_cap_count(), pk, hk, stale_drops(), sk, sleep_in_spans(), sl // PREEMPTOFFX86SLEEPCHECK (rmbp-ledger B1071): `sleep_in_span=` / `sleep_kat=`; PREEMPTOFFX86STALEDROP (rmbp-ledger B1069): `stale_drop=` / `stale_kat=`; XHCILOANPUMPHOLDERKAT (zenbook-ledger Z81): `pump_kat=` the pump-gate KAT; XHCILOANPOLLCAP (zenbook-ledger Z74): `poll_cap=` capped poll passes, a count; XHCILOANPOLLCAPKAT (zenbook-ledger Z77): `poll_cap_kat=` the capped-pass KAT; XHCILOANSHEDKATCONTROLUS (zenbook-ledger Z80): `loan_shed_us=` the control's masked wait µs; XHCILOANPTPYIELDKATRULE (zenbook-ledger Z88): `ptp_yield_windows=` the windows the KAT offered
            ),
            Some(r) => serial_println!(
                ":: PREEMPTAUDIT: sites={} isr={} holder={} both={} converted={} converted_sdhc={} converted_unafs={} unafs_leg={} sdhc_irq_on={} hold_irq_on={} tick_in_hold={} switched={} loan_wait={} loan_wait_us={} ptp_path={} ptp_yield={} ptp_yield_windows={} loan_shed={} loan_shed_kat={} loan_shed_us={} poll_cap={} poll_cap_kat={} pump_kat={} stale_drop={} stale_kat={} sleep_in_span={} sleep_kat={} -> FAIL reason={} ::",
                AUDIT_SITES, AUDIT_ISR, AUDIT_HOLDER, AUDIT_BOTH, AUDIT_CONVERTED, converted_sdhc, AUDIT_CONVERTED_UNAFS, ul, sdhc_word,
                if on { "ok" } else { "masked" }, if ticks > 0 { "ok" } else { "none" }, switched, lw, lw_us, pp, py, { #[cfg(feature = "uvc")] let w = crate::drivers::xhci::ptp::loan_yield_kat_windows(); #[cfg(not(feature = "uvc"))] let w = 0u32; w }, ls, lk, crate::drivers::block::xhci_loan_shed_control_us(), crate::drivers::xhci::poll_cap_count(), pk, hk, stale_drops(), sk, sleep_in_spans(), sl, r // PREEMPTOFFX86SLEEPCHECK (rmbp-ledger B1071): `sleep_in_span=` / `sleep_kat=`; PREEMPTOFFX86STALEDROP (rmbp-ledger B1069): `stale_drop=` / `stale_kat=`; XHCILOANPUMPHOLDERKAT (zenbook-ledger Z81): `pump_kat=`; XHCILOANSHEDKATCONTROLUS (zenbook-ledger Z80): `loan_shed_us=`; XHCILOANPTPYIELDKATRULE (zenbook-ledger Z88): `ptp_yield_windows=` the windows the KAT offered
            ),
        }
    }

    /// PREEMPTOFFSDHC (zenbook-ledger Z61) — `tests preemptaudit`'s SDHC LEG (named: other arcs add their own legs to
    /// this block): a 64 KiB card read (`sdhc::read_blocks_512`, 128 sectors from LBA 0) from this unmasked task. Inside
    /// the CARD span interrupts must be on and the preempt-off count held (the span's own record, `sdhc::audit_take`),
    /// and nothing may switch this task out across the read. `(sdhc_irq_on word, switches)`: ok | masked | not-held |
    /// err (the read failed) | skip(no-card) (no card bound, or under 128 sectors: QEMU without an sdhci card).
    #[cfg(all(feature = "sdhcblk", any(feature = "ahci", feature = "nvme")))]
    fn sdhc_audit_leg() -> (&'static str, u64) {
        if crate::drivers::sdhc::card_num_blocks().unwrap_or(0) < 128 {
            return ("skip(no-card)", 0);
        }
        let mut buf = alloc::vec![0u8; 128 * 512];
        let (_, tid) = witness();
        let cpu = this_cpu();
        if cpu >= MAX_CPUS || tid == u64::MAX {
            return ("err", 0);
        }
        crate::drivers::sdhc::audit_arm(tid);
        let r = crate::drivers::sdhc::read_blocks_512(0, 128, &mut buf[..]);
        let (irq, held, switched) = crate::drivers::sdhc::audit_take();
        let word = if r.is_err() {
            "err"
        } else if irq == 2 {
            "masked"
        } else if irq != 1 || !held {
            "not-held"
        } else {
            "ok"
        };
        (word, switched)
    }

    // ══════════ PREEMPTOFFX86STALEDROP (rmbp-ledger B1069) — the stale-drop KAT (Z91's, on x86) ══════════

    /// B1069 KAT state: the follower ran; the holder's verdict code (0 = the holder never stored one).
    #[cfg(any(feature = "ahci", feature = "nvme"))]
    static STALE_KAT_AFTER_RAN: AtomicBool = AtomicBool::new(false);
    #[cfg(any(feature = "ahci", feature = "nvme"))]
    static STALE_KAT_CODE: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);

    /// The stale KAT's follower: a task whose dispatch on the holder's CPU, while the holder is yielded inside its span,
    /// resets the holder's count (`on_dispatch`: not the holder).
    #[cfg(any(feature = "ahci", feature = "nvme"))]
    fn stale_kat_after(_: usize) {
        super::yieldsite::kat_lock_follow(|| STALE_KAT_AFTER_RAN.store(true, Ordering::Release)); // PREEMPTOFFSLEEPCHECKYIELDSITEWRAPPERSKAT (zenbook-ledger Z115): the follower takes the KAT's lock before its store and holds it until the holder asks (the holder's contended park). LINE-NEUTRAL
    }

    /// The stale KAT's holder, pinned to CPU `c`: its verdict code into `STALE_KAT_CODE`.
    #[cfg(any(feature = "ahci", feature = "nvme"))]
    fn stale_kat_holder(c: usize) {
        let code = stale_kat_run(c);
        STALE_KAT_CODE.store(code, Ordering::Release);
    }

    /// Take g1, yield through the real `yield_now` until the follower ran on this CPU (the reset), take g2 (a LATER
    /// hold), put g1: it must be counted stale and leave g2's count held; put g2: free. Codes: 1 no-yield, 2 not-reset,
    /// 3 not-counted, 4 stolen, 5 not-released, 6 ok.
    #[cfg(any(feature = "ahci", feature = "nvme"))]
    fn stale_kat_run(c: usize) -> u8 {
        let g1 = hold();
        let me = SCHED[c].current_tid.load(Ordering::Relaxed); SLEEP_KAT_TID.store(me, Ordering::Relaxed); // PREEMPTOFFX86SLEEPCHECK (rmbp-ledger B1071): the test flag — this holder's in-span yield below is counted apart as the sleep KAT's hit (`sleep_kat=`), never in `sleep_in_span=` or the site latch. LINE-NEUTRAL
        let follower = super::spawn_joinable("preemptoff-stale-after", stale_kat_after, 0, c, super::PRIO_NORMAL);
        let m0 = crate::arch::ms();
        while !STALE_KAT_AFTER_RAN.load(Ordering::Acquire) && crate::arch::ms().wrapping_sub(m0) < 1000 {
            super::yieldsite::kat_mark(line!()); super::yield_now(); // PREEMPTOFFARMSLEEPCHECKYIELDSITE (zenbook-ledger Z107): this line is the yield the sleep KAT must name (`kat_verdict`). LINE-NEUTRAL
        }
        let code = if !STALE_KAT_AFTER_RAN.load(Ordering::Acquire) {
            put(g1);
            1
        } else if LAST_RESET_TID[c].load(Ordering::Relaxed) != me {
            put(g1);
            2
        } else {
            let g2 = hold();
            let s0 = STALE_DROPS.load(Ordering::Relaxed);
            put(g1);
            let counted = STALE_DROPS.load(Ordering::Relaxed) == s0.wrapping_add(1);
            let held = OFF[c].load(Ordering::Relaxed) > 0;
            put(g2);
            let free = OFF[c].load(Ordering::Relaxed) == 0;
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
        let own = if code == 6 { super::yieldsite::kat_lock_park() } else { super::yieldsite::kat_lock_skip() }; STALE_DROPS.fetch_sub(own, Ordering::Relaxed); follower.join(); // PREEMPTOFFSLEEPCHECKYIELDSITEWRAPPERSKAT (zenbook-ledger Z115): the second in-span park, through a CONTENDED `Mutex::lock` in a fresh span (ok path only); its own reset and stale drop given back. LINE-NEUTRAL
        code
    }

    /// B1069 KAT (`stale_kat=`): the forced-yield holder above, pinned to this CPU and joined. `ok` gives back the KAT's
    /// own stale drop, so `stale_drop=` counts real events only.
    #[cfg(any(feature = "ahci", feature = "nvme"))]
    fn stale_kat() -> &'static str {
        let c = this_cpu();
        if c >= MAX_CPUS {
            return "not-run";
        }
        super::yieldsite::kat_lock_arm(); STALE_KAT_AFTER_RAN.store(false, Ordering::Release); // PREEMPTOFFSLEEPCHECKYIELDSITEWRAPPERSKAT (zenbook-ledger Z115): the KAT lock's `init` (before any task can block on it) and its words cleared. LINE-NEUTRAL
        STALE_KAT_CODE.store(0, Ordering::Release);
        super::spawn_joinable("preemptoff-stale", stale_kat_holder, c, c, super::PRIO_NORMAL).join();
        match STALE_KAT_CODE.load(Ordering::Acquire) {
            6 => {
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

    // ══════════ PREEMPTOFFX86SLEEPCHECK (rmbp-ledger B1071) — a voluntary switch-out inside a held span, named at its span site ══════════
    // Z95's aarch64 shape on x86. Every voluntary switch-out (`yield_now`, `sleep_ticks`, `Semaphore::wait`, the futex
    // wait, `Condvar::wait`; `exit` is the leak `on_dispatch` names) calls `switch_context` to the scheduler and comes back
    // through ONE place: `run()`'s switch-back. The one involuntary path, `timer_preempt`, returns at `defer` (count held)
    // before any switch, so a switch-back with this CPU's count held and the outgoing task its recorded holder (B1069's
    // `HOLD_TID`) is a yield or park inside the span. `sleep_check` runs there, IF=0, and only counts and latches (a
    // PARK_WAITQ lock is still handed off at that point); `sleep_report`, after the switch-back's match, says the line once
    // per span site (the first 8 sites; the rest counted). `on_dispatch` still resets the count at the next dispatch of
    // another task; this names WHICH span slept.

    /// B1071: real held switch-outs this boot (`sleep_in_span=`); the KAT's own are counted apart (`SLEEP_KAT_HITS`).
    static SLEEP_IN_SPAN: AtomicU32 = AtomicU32::new(0);
    /// B1071: span sites already said — the per-site once-latch (CAS into the first null slot).
    static SLEEP_SITES: [AtomicPtr<Location<'static>>; 8] = [const { AtomicPtr::new(core::ptr::null_mut()) }; 8];
    /// B1071: this CPU's pending once-line (site null = none). Written and read only by its own CPU, IF=0.
    static SLEEP_PEND_SITE: [AtomicPtr<Location<'static>>; MAX_CPUS] = [const { AtomicPtr::new(core::ptr::null_mut()) }; MAX_CPUS];
    static SLEEP_PEND_TID: [AtomicU64; MAX_CPUS] = [const { AtomicU64::new(0) }; MAX_CPUS];
    static SLEEP_PEND_VIA: [core::sync::atomic::AtomicU8; MAX_CPUS] = [const { core::sync::atomic::AtomicU8::new(0) }; MAX_CPUS];
    /// B1071 test flag: the stale KAT's holder (0 = none). Its in-span yield counts here, never in `SLEEP_IN_SPAN` or the latch.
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

    /// B1071: the switch-back check (`run()`, IF=0, this CPU, before `park_blocked` / the requeue). Held count, outgoing
    /// task == recorded holder, and READY (a yield) or BLOCKED (a sleep or a wait-queue park): counted, its span site
    /// claimed in the latch; a newly claimed site is stashed for `sleep_report`. No print here.
    pub(super) fn sleep_check(cpu: usize, outgoing: u64, state: u8, park: u8) {
        if cpu >= MAX_CPUS || OFF[cpu].load(Ordering::Relaxed) == 0 || HOLD_TID[cpu].load(Ordering::Relaxed) != outgoing {
            return;
        }
        let via = if state == super::STATE_READY {
            VIA_YIELD
        } else if state == super::STATE_BLOCKED && park == super::PARK_SLEEP {
            VIA_SLEEP
        } else if state == super::STATE_BLOCKED && park == super::PARK_WAITQ {
            VIA_WAITQ
        } else {
            return; // FINISHED: a death inside the span is the leak `on_dispatch` names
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

    /// B1071: say this CPU's pending sleep-in-span line, once (after the switch-back's match in `run()`, IF=0, no lock held).
    pub(super) fn sleep_report(cpu: usize) {
        if cpu >= MAX_CPUS {
            return;
        }
        let site = SLEEP_PEND_SITE[cpu].swap(core::ptr::null_mut(), Ordering::Relaxed) as *const Location<'static>;
        // SAFETY: only ever stored from `HOLD_SITE`, itself only from a `&'static Location<'static>` (`note_holder`).
        let Some(l) = (unsafe { site.as_ref() }) else {
            return;
        };
        serial_println!(
            "[sched] preempt-off sleep in span cpu={} holder={} site={}:{} via={} yield={} -> switched out holding the count (PREEMPTOFFX86SLEEPCHECK B1071)",
            cpu,
            SLEEP_PEND_TID[cpu].load(Ordering::Relaxed),
            l.file(),
            l.line(),
            via_word(SLEEP_PEND_VIA[cpu].load(Ordering::Relaxed)), super::yieldsite::Site(cpu)
        );
    }

    /// B1071: real held switch-outs this boot (`sleep_in_span=`).
    pub fn sleep_in_spans() -> u32 {
        SLEEP_IN_SPAN.load(Ordering::Relaxed)
    }

    /// B1071 KAT (`sleep_kat=`): read after `stale_kat`, whose holder (flagged in `stale_kat_run`) yields inside its span
    /// through the real `yield_now`. `ok` when the switch-back counted that yield (via=yield), `wrong-via`, else
    /// `not-named`. Clears the flag and the hits.
    #[cfg(any(feature = "ahci", feature = "nvme"))]
    fn sleep_kat() -> &'static str {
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
}

// ─────────────────────────────────────────────────────────────────────────────────────────────
// RESTARTALLOC (rmbp-ledger B1022) — THE SINGLETON RESTART ALLOCATES NOTHING.
// ─────────────────────────────────────────────────────────────────────────────────────────────
//
// PUMPDEATHREHOME (B1016, flight 38): after the pump's death `wedge_rehome -> singleton_restart -> spawn_inner` blocked
// on the heap lock the dead pump still held — the new Task's box and its 32 KiB slab (PUMPSTACK) are heap allocations,
// and `stackguard::arm` takes two more heap pages (`memory::stack_guard_frame`) — so no RESTART line ever printed and
// the glass froze. A path that must run when the system is sick cannot allocate.
//
// So the shared spawn path is split at its allocations: [`spawn_inner_with`] (in place, the body unchanged but for
// `Box::write` on the caller's box) takes an ALLOCATED slab (painted and armed) and an uninit Task box; [`spawn_inner`]
// below allocates both for every ordinary caller. The singleton holds ONE SPARE pair, built by [`singleton_spare_arm`]
// from `singleton_register` (the pump's prologue, a healthy boot; the fresh instance re-runs it after every restart: the
// re-arm) and consumed by [`singleton_spawn`] at the restart with no allocation. The spare's guard is armed ONCE when it
// is built: `stackguard::arm` is not idempotent (two heap pages and a REG row per call) and the slab is never freed while
// spare, so its guard stays live. A heap that is busy at the re-arm is refused by name and retried at the loop top
// (`singleton_superseded`). Owed: RESTARTALLOC-ARM, SPARE-RECLAIM, RESTARTALLOC-RUNQ (cores.md §5).

/// RESTARTALLOC — the shared spawn path's allocating half: the slab ([`spawn_slab`]) and the Task's box, then
/// [`spawn_inner_with`]. Every caller but the singleton restart's spare path comes through here, as before the split.
fn spawn_inner(
    name: &'static str,
    entry: fn(usize),
    arg: usize,
    target_cpu: usize,
    priority: u8,
    stack_bytes: usize,
    done_sem: Option<Arc<Semaphore>>, kill: Option<Arc<KillSwitch>>,
) -> u64 {
    let stack = spawn_slab(stack_bytes, name);
    spawn_inner_with(name, entry, arg, target_cpu, priority, stack, Box::<Task>::new_uninit(), done_sem, kill)
}

/// RESTARTALLOC — a task slab: `stack_bytes` USABLE plus the guard span below it (RENDSTACK), painted, then its guard
/// page armed NOT-PRESENT. Moved verbatim from `spawn_inner`'s two lines.
fn spawn_slab(stack_bytes: usize, name: &'static str) -> Box<[u8]> {
    let mut stack: Box<[u8]> = alloc::vec![0u8; stack_bytes + STACK_GUARD].into_boxed_slice();
    paint_stack(&mut stack); super::stackguard::arm(stack.as_ptr() as u64, stack.len(), name); // SMALLFIX M6 (STACKGUARD): the guard page goes NOT-PRESENT after the paint.
    stack
}

/// The spare's Task box (`*mut MaybeUninit<Task>`), 0 = none. Written LAST on arm (Release): the commit word.
static SGL_SPARE_TASK: AtomicUsize = AtomicUsize::new(0);
/// The spare slab's base and length; written only while `SGL_SPARE_TASK` is 0, read only while it is not.
static SGL_SPARE_STACK: AtomicUsize = AtomicUsize::new(0);
static SGL_SPARE_LEN: AtomicUsize = AtomicUsize::new(0);
/// One arm at a time (the pump's prologue and its loop-top retry may overlap across two fresh instances).
static SGL_SPARE_ARMING: AtomicBool = AtomicBool::new(false);
/// A spare is owed (taken by a restart, or refused): the loop-top retry's one load.
static SGL_SPARE_WANT: AtomicBool = AtomicBool::new(false);
/// The last restart's spawn: 1 = the spare, 0 = `spawn_inner` (none held). The RESTART line's `spare=`.
static SGL_SPARE_LAST: AtomicU8 = AtomicU8::new(0);
/// The heap-dead refusal is said once per restart.
static SGL_SPARE_SAID: AtomicBool = AtomicBool::new(false);

/// RESTARTALLOC — build the singleton's spare (a `PUMP_PATH_STACK_SIZE` slab, painted and armed once, plus an uninit
/// Task box) when none is held. Refused by name while the heap lock is held (`allocator::heap_busy`): the restart that
/// follows allocates as before, and the loop top retries. Silent at the boot arm; a re-arm after a restart says so.
fn singleton_spare_arm(name: &'static str) {
    if SGL_SPARE_TASK.load(Ordering::Acquire) != 0 {
        SGL_SPARE_WANT.store(false, Ordering::Relaxed);
        return;
    }
    if SGL_SPARE_ARMING.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire).is_err() {
        return;
    }
    if crate::allocator::heap_busy() {
        SGL_SPARE_WANT.store(true, Ordering::Relaxed);
        SGL_SPARE_ARMING.store(false, Ordering::Release);
        if !SGL_SPARE_SAID.swap(true, Ordering::AcqRel) {
            serial_println!(
                "[sched] singleton spare -> REFUSED why=heap-dead (RESTARTALLOC B1022: the heap lock is held; the next restart allocates, the loop top retries) restarts={}",
                SGL_RESTARTS.load(Ordering::Relaxed)
            );
        }
        return;
    }
    let stack = spawn_slab(PUMP_PATH_STACK_SIZE, name);
    let slot = Box::<Task>::new_uninit();
    let n = stack.len();
    SGL_SPARE_STACK.store(Box::into_raw(stack) as *mut u8 as usize, Ordering::Relaxed);
    SGL_SPARE_LEN.store(n, Ordering::Relaxed);
    SGL_SPARE_TASK.store(Box::into_raw(slot) as usize, Ordering::Release);
    SGL_SPARE_WANT.store(false, Ordering::Relaxed);
    SGL_SPARE_ARMING.store(false, Ordering::Release);
    let restarts = SGL_RESTARTS.load(Ordering::Relaxed);
    if restarts != 0 {
        serial_println!(
            "[sched] singleton spare -> ARMED size={} restarts={} (RESTARTALLOC B1022: the next restart allocates nothing)",
            PUMP_PATH_STACK_SIZE,
            restarts
        );
    }
}

/// RESTARTALLOC — take the spare, or `None`. The slab and length are read while the task word still holds the spare
/// (nothing writes them then), and the CAS claims it.
fn singleton_spare_take() -> Option<(Box<[u8]>, Box<core::mem::MaybeUninit<Task>>)> {
    let t = SGL_SPARE_TASK.load(Ordering::Acquire);
    if t == 0 {
        return None;
    }
    let p = SGL_SPARE_STACK.load(Ordering::Relaxed);
    let n = SGL_SPARE_LEN.load(Ordering::Relaxed);
    if SGL_SPARE_TASK.compare_exchange(t, 0, Ordering::AcqRel, Ordering::Acquire).is_err() {
        return None;
    }
    // SAFETY: `p`/`n` and `t` came from `Box::into_raw` in `singleton_spare_arm`, published before the task word, and the
    // CAS above made this the one owner.
    let stack = unsafe { Box::from_raw(core::ptr::slice_from_raw_parts_mut(p as *mut u8, n)) };
    let slot = unsafe { Box::from_raw(t as *mut core::mem::MaybeUninit<Task>) };
    Some((stack, slot))
}

/// RESTARTALLOC — the restart's spawn: the SPARE when one is held (no allocation: the sick path), else `spawn_inner` at
/// the pump's measured 32 KiB (PUMPSTACK) as before. Either way a new spare is owed.
fn singleton_spawn(name: &'static str, f: fn(usize), live: usize, prio: u8) -> u64 {
    SGL_SPARE_SAID.store(false, Ordering::Relaxed);
    SGL_SPARE_WANT.store(true, Ordering::Release);
    match singleton_spare_take() {
        Some((stack, slot)) => {
            SGL_SPARE_LAST.store(1, Ordering::Relaxed);
            spawn_inner_with(name, f, live, live, prio, stack, slot, None, None)
        }
        None => {
            SGL_SPARE_LAST.store(0, Ordering::Relaxed);
            spawn_inner(name, f, live, live, prio, PUMP_PATH_STACK_SIZE, None, None)
        }
    }
}

/// `tests restartalloc` — `:: RESTARTALLOC: spare=<used|none> restart_ms=<n> heap_held=<0|1> -> PASS|FAIL|SKIP :: old=
/// new= from=c<n> live=c<n> rearmed=<0|1> holder=c<n>`. A `heappoison::hold_task` holder takes the heap lock (masked, on a
/// worker core that is neither this one, the restart's live core nor core 0); with it HELD this task restarts the
/// singleton through [`singleton_restart`] and times it, allocating nothing until it claims and ends the hold. PASS iff
/// the restart completed on the spare within 100 ms with the heap still held, and the fresh instance re-armed a spare
/// once the heap was free. Go-red by mutation: `singleton_spawn` always takes `spawn_inner` -> the restart blocks on the
/// heap until the holder's 500 ms self-release -> `spare=none heap_held=0 -> FAIL` (bounded: no wedge).
#[cfg(feature = "wc")]
fn restartalloc_selftest() {
    use crate::allocator::heappoison as hp;
    let old = SGL_TID.load(Ordering::Acquire);
    let home = SGL_HOME.load(Ordering::Acquire);
    if old == 0 || home >= MAX_CPUS {
        serial_println!(":: RESTARTALLOC: spare=none restart_ms=- heap_held=0 -> SKIP :: reason=no-singleton");
        return;
    }
    let live = sibling_online_cpu(home);
    if live == home || live >= MAX_CPUS {
        serial_println!(":: RESTARTALLOC: spare=none restart_ms=- heap_held=0 -> SKIP :: reason=no-sibling-core from=c{}", home);
        return;
    }
    let me = percpu::this_cpu().cpu_index as usize;
    let Some(hc) = (0..MAX_CPUS).map_while(crate::arch::smp::worker_cpu).find(|&c| c != me && c != live && c != 0) else {
        serial_println!(":: RESTARTALLOC: spare=none restart_ms=- heap_held=0 -> SKIP :: reason=no-holder-core from=c{} live=c{}", home, live);
        return;
    };
    if SGL_SPARE_TASK.load(Ordering::Acquire) == 0 {
        serial_println!(":: RESTARTALLOC: spare=none restart_ms=- heap_held=0 -> FAIL :: reason=no-spare old={} from=c{} live=c{}", old, home, live);
        return;
    }
    hp::arm();
    spawn("restartalloc-heap", hp::hold_task, 0, hc, PRIO_NORMAL);
    // Spin (never sleep): from `held()` on, nothing here may touch the heap.
    let tw = crate::arch::ms();
    while !hp::held() {
        if crate::arch::ms().saturating_sub(tw) >= 1_000 {
            serial_println!(":: RESTARTALLOC: spare=none restart_ms=- heap_held=0 -> SKIP :: reason=no-heap-task holder=c{}", hc);
            return;
        }
        core::hint::spin_loop();
    }
    let busy0 = crate::allocator::heap_busy();
    let t0 = crate::arch::ms();
    let r = singleton_restart(home, live);
    let restart_ms = crate::arch::ms().saturating_sub(t0);
    let used = r.is_some() && SGL_SPARE_LAST.load(Ordering::Relaxed) == 1;
    let held = busy0 && hp::held() && crate::allocator::heap_busy();
    if hp::claim() {
        hp::unlock_claimed();
    }
    // The heap is free again: the fresh instance's prologue (`singleton_register`) re-arms the spare.
    let rearmed = r.is_some() && hold2_wait(1_500, || SGL_SPARE_TASK.load(Ordering::Acquire) != 0);
    let ok = r.is_some() && used && held && restart_ms <= 100 && rearmed;
    let (o, n) = r.unwrap_or((old, 0));
    serial_println!(
        ":: RESTARTALLOC: spare={} restart_ms={} heap_held={} -> {} :: old={} new={} from=c{} live=c{} rearmed={} holder=c{}{}",
        if used { "used" } else { "none" },
        restart_ms,
        held as u8,
        if ok { "PASS" } else { "FAIL" },
        o,
        n,
        home,
        live,
        rearmed as u8,
        hc,
        if r.is_none() { " reason=no-restart" } else { "" }
    );
}

// ── GATESTEALWORKERCORE (rmbp-ledger B1029) — the hid pump leaves a dead core APART from the worker core. FILE-TAIL append. ──
// Flight 38 / `tests gatesteal2`: the watch's `sessionwedge::pick_live` answers `smp::xhci_worker_cpu(0)` (c2) and
// [`rehome_dead_core`] drained EVERY sleeper of the dead service core onto it — the `hid-pump` (spawned on the service core
// beside the usb-pump, `drivers::ehci::hid_task_start`) among them — the core where bootlog / geodew / dock / flightrec had
// placed their workers "apart from the hid pump" while it still sat on c7. The drain runs BEFORE the caller re-publishes the
// split, so at drain time `xhci_worker_cpu(0)` is the pre-steal worker core (= live) and `xhci_worker_cpu(1)` is the one the
// pool hands out first once the service role follows to live. ONE placement rule: the hid pump (by its spawn name: it
// publishes no tid and runs at PRIO_NORMAL like every worker) lands on a dispatching, unparked core that is none of 0, the
// dead core, live, the render core and those two worker cores, the least loaded by `pick_cpu`'s key pair; with none such it
// shares live as before. Every other task moves exactly as before. `pick_live` (the service role) is unchanged.

/// GATESTEALWORKERCORE (B1029): the `hid-pump` task's spawn name (`drivers::ehci::hid_task_start`) — its identity in the drain.
const HID_PUMP_TASK: &str = "hid-pump";

/// GATESTEALWORKERCORE (B1029): where the last [`rehome_dead_core`] drain put the hid pump — `usize::MAX` = no drain saw it,
/// [`HID_REHOME_SHARED`] = onto `live` (no apart core), else that core. Written by the drain only; read by `tests gatesteal2`.
static HID_REHOME: AtomicUsize = AtomicUsize::new(usize::MAX);
const HID_REHOME_SHARED: usize = usize::MAX - 1;

/// GATESTEALWORKERCORE (B1029): the hid pump's destination when it lived on `dead` — `None` when it did not, or when no core
/// is apart from 0 / dead / live / render / `xhci_worker_cpu(0)` / `xhci_worker_cpu(1)` (asked by name, BP-cores-1). The
/// scan is `pick_cpu`'s: masked, one run-queue lock at a time across `len()`, keys `max(depth, place_credit)` then
/// `busy_pct`. Called before the drain's masked section (`xhci_worker_cpu` allocates).
fn hid_rehome_cpu(dead: usize, live: usize) -> Option<usize> {
    if crate::hidstall::pump_cpu() != dead {
        return None;
    }
    let render = crate::arch::smp::render_cpu();
    let w0 = crate::arch::smp::xhci_worker_cpu(0);
    let w1 = crate::arch::smp::xhci_worker_cpu(1);
    let now_ms = crate::arch::ms();
    let mut best: Option<(usize, usize, u32)> = None; // (cpu, load, pct)
    x86_64::instructions::interrupts::without_interrupts(|| {
        for c in 1..MAX_CPUS {
            if c == dead || c == live || Some(c) == render || Some(c) == w0 || Some(c) == w1 || !cpu_dispatching(c) || is_dead_core(c) {
                continue;
            }
            let load = RUN_QUEUES[c].lock().len().max(place_credit(c, now_ms) as usize);
            let pct = ACCT[c].busy_pct(0);
            let better = match best {
                None => true,
                Some((_, bl, bp)) => load < bl || (load == bl && pct < bp),
            };
            if better {
                best = Some((c, load, pct));
            }
        }
    });
    best.map(|(c, _, _)| c)
}

/// GATESTEALWORKERCORE (B1029): the drain's destination for one task — `live` for every task but the hid pump, which takes
/// `hid` (or `live` with none) and is recorded in `hid_to` and [`HID_REHOME`].
fn hid_dst(name: &'static str, hid: Option<usize>, live: usize, hid_to: &mut Option<usize>) -> usize {
    if name != HID_PUMP_TASK {
        return live;
    }
    let d = hid.unwrap_or(live);
    *hid_to = Some(d);
    HID_REHOME.store(if d == live { HID_REHOME_SHARED } else { d }, Ordering::Release);
    d
}

/// GATESTEALWORKERCORE (B1029): the `[smpbal] rehome` line's `pump=` word — `c<n>` (moved apart), `c<live>(shared)` (no apart
/// core), `-` (the hid pump was not in this drain).
struct HidPumpWord(Option<usize>, usize);

impl core::fmt::Display for HidPumpWord {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self.0 {
            None => f.write_str("-"),
            Some(c) if c == self.1 => write!(f, "c{}(shared)", c),
            Some(c) => write!(f, "c{}", c),
        }
    }
}

/// GATESTEALWORKERCORE (B1029): `tests gatesteal2`'s `pump_apart=` — `(not failing, word)`. `skip(elsewhere)` when the hid
/// pump was not on the dead core, `skip(no-core)` when the drain had no apart core (a small box), `fail(not-drained)` when no
/// drain saw it, else `ok` iff the hid pump now stamps from the drain's pick and that core is neither the new service core
/// (`SGL_HOME`), nor the re-published `xhci_worker_cpu(0)`, nor 0; `fail(c<n>)` otherwise.
#[cfg(feature = "wc")]
fn pump_apart(hid0: usize, dead: usize) -> (bool, alloc::string::String) {
    if hid0 != dead {
        return (true, alloc::string::String::from("skip(elsewhere)"));
    }
    let to = HID_REHOME.load(Ordering::Acquire);
    if to == usize::MAX {
        return (false, alloc::string::String::from("fail(not-drained)"));
    }
    if to == HID_REHOME_SHARED {
        return (true, alloc::string::String::from("skip(no-core)"));
    }
    let p = crate::hidstall::pump_cpu();
    let ok = p == to && p != SGL_HOME.load(Ordering::Acquire) && Some(p) != crate::arch::smp::xhci_worker_cpu(0) && p != 0;
    if ok { (true, alloc::string::String::from("ok")) } else { (false, alloc::format!("fail(c{})", p as i64)) }
}

// ══ PREEMPTOFFARMSLEEPCHECKYIELDSITE (zenbook-ledger Z107) — the sleep-in-span line names the YIELD CALL too ══
// CHARTER: kernel-by-ruling (the scheduler's own preempt-off sleep check, x86_64). The five voluntary switch-out
// entries (`yield_now`, `sleep_ticks`, `Semaphore::wait`, `futex_wait`, `Condvar::wait`, and the `sleep_ms` wrapper) are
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
    #[cfg(any(feature = "ahci", feature = "nvme"))]
    use core::sync::atomic::AtomicBool;

    /// Z107: this core's last wait-entry caller (null = none yet). Written and read only by its own core, IRQ masked.
    static YIELD_AT: [AtomicPtr<Location<'static>>; super::MAX_CPUS] = [const { AtomicPtr::new(core::ptr::null_mut()) }; super::MAX_CPUS];
    /// Z107 KAT: the yield site the sleep KAT's hit was named for, and the line `stale_kat_run` yields on.
    static KAT_AT: AtomicPtr<Location<'static>> = AtomicPtr::new(core::ptr::null_mut());
    static KAT_LINE: AtomicU32 = AtomicU32::new(0);
    /// Z115 KAT: the lock site the sleep KAT's lock-phase hit was named for, and the line `kat_lock_park` locks on
    /// (0 = the lock phase not armed: a hit is the yield phase's).
    static KAT_LOCK_AT: AtomicPtr<Location<'static>> = AtomicPtr::new(core::ptr::null_mut());
    static KAT_LOCK_LINE: AtomicU32 = AtomicU32::new(0);
    /// Z115 KAT: the one contended lock (the follower holds it across the holder's park) and the holder's ask.
    #[cfg(any(feature = "ahci", feature = "nvme"))]
    static KAT_LOCK: super::Mutex<()> = super::Mutex::new(());
    #[cfg(any(feature = "ahci", feature = "nvme"))]
    static KAT_LOCK_ASKED: AtomicBool = AtomicBool::new(false);

    /// Z107: called from a `#[track_caller]` wait entry after its IRQ mask; the track_caller chain makes
    /// `Location::caller()` the ENTRY's caller.
    #[track_caller]
    #[inline(always)]
    pub(super) fn note() {
        let cpu = crate::arch::percpu::this_cpu().cpu_index as usize;
        if cpu < super::MAX_CPUS {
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
    #[allow(dead_code)]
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
    #[cfg(any(feature = "ahci", feature = "nvme"))]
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
    #[cfg(any(feature = "ahci", feature = "nvme"))]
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
    #[cfg(any(feature = "ahci", feature = "nvme"))]
    pub(super) fn kat_lock_skip() -> u32 {
        KAT_LOCK_ASKED.store(true, Ordering::Release);
        0
    }

    /// Z115 KAT: the holder's second in-span park. A FRESH hold (the follower's dispatch reset the first one), the ask,
    /// then the contended `Mutex::lock` on the marked line: the switch-back's `sleep_check` names it (the lock phase) and
    /// the follower, dispatched on this core, resets the hold and gives the lock back. Returns 1 when the hold came back
    /// stale (that reset and this stale drop are the KAT's own; the caller gives both back), else 0.
    #[cfg(any(feature = "ahci", feature = "nvme"))]
    pub(super) fn kat_lock_park() -> u32 {
        let s0 = super::preemptoff::stale_drops();
        let g3 = super::preemptoff::hold();
        KAT_LOCK_ASKED.store(true, Ordering::Release);
        kat_mark_lock(line!()); let g = KAT_LOCK.lock(); // Z115: this line is the lock park the sleep KAT must name (`kat_verdict`)
        drop(g);
        super::preemptoff::put(g3);
        (super::preemptoff::stale_drops() == s0.wrapping_add(1)) as u32
    }

    /// Z115 KAT: `kat_lock_park` records the line its contended lock sits on (`line!()` on that same line); arms the
    /// lock phase for `kat_note`.
    #[cfg(any(feature = "ahci", feature = "nvme"))]
    fn kat_mark_lock(line: u32) {
        KAT_LOCK_LINE.store(line, Ordering::Relaxed);
    }

    /// Z107 KAT verdict (`sleep_kat=`'s last arm): `ok` when the named yield is this file's `stale_kat_run` yield line,
    /// else `wrong-site`; Z115: then the lock-phase hit must be `kat_lock_park`'s lock line (else `wrong-lock-site`).
    /// Clears all four words.
    #[allow(dead_code)]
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

// ── PUMPHDA (rmbp-ledger B1091) — two singleton accessors — TAIL-APPENDED ────────────────────────────────────────────
// `hda::start_off_pump` posts a stream start off the pump only when the CALLER is the pump (a fixture's or the shell's
// `service` keeps its inline start), and `tests pumphda` reads the restarts across its forced-slow start. The identity is
// the one `singleton_superseded` reads (SGL_TID against `current_id`); the RESTART road itself is unchanged.

/// PUMPHDA — the calling task is the registered singleton's current instance (the usb-pump).
pub fn singleton_is_current() -> bool {
    let t = SGL_TID.load(Ordering::Acquire);
    t != 0 && current_id() == Some(t)
}

/// PUMPHDA — the singleton's restarts since boot (`singleton_restart`'s count).
pub fn singleton_restarts() -> u32 {
    SGL_RESTARTS.load(Ordering::Acquire)
}

// ── UNLOCKSTACK (rmbp-ledger B1092) — two tasks off the BLANKET, and STACKHIGH. ─────────────────────────────────────────
// Flight 39 boots 2-3 (docs/dev/evidence/rmbp-0915/flight39/f39-boot2.log), the keyed root locked at the unlock form:
// `[stack] guard hit task=dock-trash size=16384 high=21576`, `task=render size=32768 high=36904`, `task=flightrec
// size=16384 high=22040`, all via=df. One mechanism: `fs/bootdisk.rs::survey` cached nothing while locked, so every
// mount-table ask re-walked the disks and re-bound UnaFS on the asking task's stack (cured there: KEYHELD, and
// `fs/unafs.rs` BIND_SMALL 32 KiB on x86 sends render's and the pump's bind to the 64 KiB bind task). The two 16 KiB
// tasks still carry one walk per lock state, and died IN the walk (no bind line before either death; the faults are 1096
// and 1560 B into the guard page): they take named sizes through [`spawn_stack`], RENDSTACK's road. 32 KiB = 1.52x
// dock-trash's 21576 and 1.49x flightrec's 22040 — both FLOORS (the guard stopped the descent) — and still <=
// BIND_SMALL, so the bind stays off them. flightrec was already marginal unkeyed (boot 1 21:30:14, `entered`).
// TASK_STACK_SIZE is untouched. STACKHIGH (below) is the reading that confirms or re-sizes them. Owed: STACK-POOL-ONE
// (one size table both arches; these two join it), PUMP-FIXTURE-AUDIT. At the tail: no line above moves.

/// UNLOCKSTACK — the Dock's one-shot Trash read (`video/dock.rs` `trash_read_off_pump`); numbers in the block above.
pub const DOCK_TRASH_STACK_SIZE: usize = 32 * 1024;
/// UNLOCKSTACK — the flight-recorder worker (`flight_recorder.rs` `worker::spawn_worker`); numbers in the block above.
pub const FLIGHTREC_STACK_SIZE: usize = STORE_STACK_SIZE; // X86STACKPAPER (SR10335): 28,792 B by direct calls

// STACKHIGH (witness): `:: STACKHIGH: task=<name> size=<n> high=<n> margin=<n> -> ok|FAIL ::` on `tests stackhigh`, for
// render / dock-trash / flightrec always (`unseen` when never sampled), `unafs-bind` (BINDSTACKHIGH's reading), and
// every task that came within 1 KiB of its floor or overflowed. Fed by: a task's end ([`Task`]'s drop), the overflow
// path ([`stack_repaint_absorber`]), the switch-out 1 KiB line ([`stack_guard_check`], one byte), render's ~5 s dump
// ([`emit_stack_witness`]) and the flightrec loop ([`stackhigh_here`]). The table is try-locked with IF=0 on every feed
// (a contended feed counts `missed=`), max-merged by name; nothing here is held across anything else.

/// The margin a row must keep, and the line the switch-out probe reads.
#[cfg(feature = "witness")]
const SH_LINE: usize = 1024;
/// The tasks the arc names: a row always.
#[cfg(feature = "witness")]
const SH_WATCH: [&str; 3] = ["render", "dock-trash", "flightrec"];

#[cfg(feature = "witness")]
const SH_CAP: usize = 24;

#[cfg(feature = "witness")]
#[derive(Clone, Copy)]
struct ShRow {
    name: &'static str,
    size: usize,
    high: usize,
    over: bool,
}

#[cfg(feature = "witness")]
static SH_ROWS: SpinMutex<[Option<ShRow>; SH_CAP]> = SpinMutex::new([None; SH_CAP]);
#[cfg(feature = "witness")]
static SH_DROPPED: AtomicU32 = AtomicU32::new(0);
#[cfg(feature = "witness")]
static SH_MISSED: AtomicU32 = AtomicU32::new(0);
/// Task ids (+1) the switch-out probe has already noted, so a task past the line pays its scan once.
#[cfg(feature = "witness")]
static SH_NOTED: [AtomicU64; 16] = [const { AtomicU64::new(0) }; 16];
#[cfg(feature = "witness")]
static SH_NOTED_FULL: AtomicBool = AtomicBool::new(false);

/// Merge one reading into the table (IF=0, try-lock).
#[cfg(feature = "witness")]
fn sh_note(name: &'static str, size: usize, high: usize, over: bool) {
    x86_64::instructions::interrupts::without_interrupts(|| {
        let Some(mut g) = SH_ROWS.try_lock() else {
            SH_MISSED.fetch_add(1, Ordering::Relaxed);
            return;
        };
        if let Some(r) = g.iter_mut().flatten().find(|r| r.name == name) {
            r.high = r.high.max(high);
            r.size = r.size.max(size);
            r.over |= over;
            return;
        }
        match g.iter_mut().find(|e| e.is_none()) {
            Some(e) => *e = Some(ShRow { name, size, high, over }),
            None => {
                SH_DROPPED.fetch_add(1, Ordering::Relaxed);
            }
        }
    });
}

/// A row worth keeping: a watched name, the bind task, or within the line.
#[cfg(feature = "witness")]
fn sh_wanted(name: &str, size: usize, high: usize) -> bool {
    SH_WATCH.iter().any(|w| *w == name) || name == "unafs-bind" || high + SH_LINE >= size
}

/// The task CURRENT on this core, sampled (render's dump, the flightrec loop).
pub fn stackhigh_here() {
    #[cfg(feature = "witness")]
    {
        if let Some((name, high, size)) = current_stack_high() {
            if sh_wanted(name, size, high) {
                sh_note(name, size, high, false);
            }
        }
    }
}

/// A task's end (its slab is still live here): its lifetime high.
#[cfg(feature = "witness")]
fn stackhigh_drop(task: &Task) {
    if task.stack.len() <= STACK_GUARD {
        return;
    }
    let size = task.stack.len().saturating_sub(STACK_GUARD);
    let high = stack_high_water(task);
    if sh_wanted(task.name, size, high) {
        sh_note(task.name, size, high, false);
    }
}
#[cfg(not(feature = "witness"))]
#[inline(always)]
fn stackhigh_drop(_task: &Task) {}

/// The overflow path, on the dead task's own core: the row is FAIL, its high at least the usable span plus the absorber.
#[cfg(feature = "witness")]
fn stackhigh_overflow(cpu: usize) {
    if let Some((name, base, len)) = current_named_slab(cpu) {
        let size = len.saturating_sub(STACK_GUARD);
        let lo = super::stackguard::absorber_lo(base).min(STACK_GUARD);
        sh_note(name, size, size + (STACK_GUARD - lo), true);
    }
}
#[cfg(not(feature = "witness"))]
#[inline(always)]
fn stackhigh_overflow(_cpu: usize) {}

/// Switch-out: ONE byte at the 1 KiB line above the usable floor. Touched = this task came within 1 KiB of its guard;
/// the first crossing per task scans its high once and notes it.
#[cfg(feature = "witness")]
#[inline]
fn stackhigh_near(task: &Task) {
    let size = task.stack.len().saturating_sub(STACK_GUARD);
    if size <= SH_LINE {
        return;
    }
    // SAFETY: inside this task's usable span (mapped), read only.
    let b = unsafe { core::ptr::read_volatile(task.stack.as_ptr().add(STACK_GUARD + SH_LINE - 1)) };
    if b == STACK_POISON {
        return;
    }
    let key = task.id.wrapping_add(1);
    if SH_NOTED.iter().any(|s| s.load(Ordering::Relaxed) == key) {
        return;
    }
    if !SH_NOTED.iter().any(|s| s.compare_exchange(0, key, Ordering::AcqRel, Ordering::Relaxed).is_ok()) {
        if !SH_NOTED_FULL.swap(true, Ordering::Relaxed) {
            SH_DROPPED.fetch_add(1, Ordering::Relaxed);
        }
        return;
    }
    sh_note(task.name, size, stack_high_water(task), false);
}
#[cfg(not(feature = "witness"))]
#[inline(always)]
fn stackhigh_near(_task: &Task) {}

/// `tests stackhigh` — the rows, then `:: STACKHIGH: rows= fail= dropped= missed= -> PASS|FAIL ::`.
#[cfg(feature = "witness")]
pub fn stackhigh_selftest() {
    let rows = x86_64::instructions::interrupts::without_interrupts(|| *SH_ROWS.lock());
    for w in SH_WATCH {
        if !rows.iter().flatten().any(|r| r.name == w) {
            serial_println!(":: STACKHIGH: task={} unseen ::", w);
        }
    }
    let (mut n, mut fail) = (0u32, 0u32);
    for r in rows.iter().flatten() {
        if !(r.over || sh_wanted(r.name, r.size, r.high)) {
            continue;
        }
        let margin = r.size as i64 - r.high as i64;
        let ok = !r.over && margin > SH_LINE as i64;
        n += 1;
        if !ok {
            fail += 1;
        }
        serial_println!(":: STACKHIGH: task={} size={} high={} margin={} -> {} ::", r.name, r.size, r.high, margin, if ok { "ok" } else { "FAIL" });
    }
    serial_println!(
        ":: STACKHIGH: rows={} fail={} dropped={} missed={} -> {} ::",
        n,
        fail,
        SH_DROPPED.load(Ordering::Relaxed),
        SH_MISSED.load(Ordering::Relaxed),
        if fail == 0 { "PASS" } else { "FAIL" }
    );
}

// ── F39HIDPLACESVC (rmbp-ledger B1109) — HID-WAIT-WHO: the hid pump core's tick names who ran while the pass was overdue. ──
// `timer_preempt` (every core's tick, IF=0) hands this core's own non-null `current` here; only the hid pump's core
// (`hidstall::pump_cpu`) samples, and `hidstall::wait_who_tick` keeps the overdue ticks' majority task for the gap split's
// `who=`. A same-core read (the `current_name` contract): `run()` reclaims the task only on this core after switch-back.
// FILE-TAIL append.

/// F39HIDPLACESVC (B1109): the pump core's tick sample — one `PUMP_CPU` load and compare on every other core.
/// F39HIDPLACERENDER (B1118): the gate is `hidstall::wait_tick`'s (shared with aarch64's tick); this keeps the `Task` read.
#[inline]
fn hid_wait_tick(cpu: usize, raw: *const Task) {
    crate::hidstall::wait_tick(cpu, || {
        // SAFETY: this core's own current task (non-null at the caller, `timer_preempt` :5490), read in its timer ISR
        // (IF=0), and only on the pump core (the closure runs past `wait_tick`'s gate): nothing frees it while it is
        // current, and only this core's scheduler reclaims it.
        let t = unsafe { &*raw };
        (t.name, t.id)
    });
}

// ── X86STACKPAPER (LEDGER SR10335): the tasks whose deepest road by direct calls does not fit 16 KiB. FILE-TAIL append. ──
// Read off the test-zenbook ELF (docs/dev/evidence/wave36-local/maskedbind/frames.txt). Each keeps 6,144 B below that road and one
// interrupt (520 B). The figures are LOWER bounds: calls through a pointer are not followed, `MountTable`'s to its backends excepted.

/// For a task that can reach the preferences store or the disks from deep inside a window or shell call.
pub const STORE_STACK_SIZE: usize = 48 * 1024;

/// The tasks spawned through plain [`spawn`] that need more than [`TASK_STACK_SIZE`]: name, stack, deepest road read.
const DEEP_TASKS: &[(&str, usize, usize)] = &[
    ("xhci-poll", STORE_STACK_SIZE, 30_744),
    ("dock-launch", STORE_STACK_SIZE, 30_720),
    ("net-tick", STORE_STACK_SIZE, 28_904),
    ("queuesleep", STORE_STACK_SIZE, 28_840),
    ("u4x-launch", STORE_STACK_SIZE, 28_672),
    ("pointerfeel", STORE_STACK_SIZE, 28_664),
    ("setterwedge-replay", STORE_STACK_SIZE, 28_624),
    ("appquit", STORE_STACK_SIZE, 27_096),
    ("winmem-flush", STORE_STACK_SIZE, 26_328),
    ("fatverb-witness", STORE_STACK_SIZE, 26_232),
    ("jobs-read", 32 * 1024, 25_000),
    ("jobs-scan", 32 * 1024, 24_752),
    ("geode", 32 * 1024, 24_440),
    ("bootlog-flush", 32 * 1024, 24_296),
    ("unafslock-read", 32 * 1024, 23_952),
    ("selfhost-witness", 32 * 1024, 19_120),
    ("perfhud", 32 * 1024, 20_432),
    ("vugres-park", 32 * 1024, 20_528),
    ("vugres-park2", 32 * 1024, 20_528),
    ("paygo-take", 32 * 1024, 20_256),
    ("gatesteal-drive", 32 * 1024, 20_112),
    ("render-watch", 32 * 1024, 14_376),
    ("pump-watch", 32 * 1024, 14_056),
    ("tests-watch", 32 * 1024, 13_400),
    ("bootwatch", 32 * 1024, 13_272),
    ("console-watch", 32 * 1024, 12_984),
];
const _: () = {
    let mut i = 0;
    while i < DEEP_TASKS.len() {
        assert!(DEEP_TASKS[i].1 >= DEEP_TASKS[i].2 + 520 + 6_144);
        i += 1;
    }
};

/// The stack [`spawn`] gives the task `name`.
fn spawn_stack_size(name: &str) -> usize {
    DEEP_TASKS.iter().find(|t| t.0 == name).map_or(TASK_STACK_SIZE, |t| t.1)
}

// ── PIXELSIZE (LEDGER SR10623): the one processor's own road ──

/// On a machine of ONE processor the desktop is the boot loop itself: no scheduler runs beside it, so a task spawned there
/// never would. `aside` is one job with a stack of its own that such a loop [`turn`](aside::turn)s: it runs until it
/// [`pause`](aside::pause)s, where it holds no lock, and goes on from there at the next turn. `current` stays null while it
/// runs, so nothing preempts it, and what waits by yielding polls as it does in the loop.
pub mod aside {
    use super::{build_initial_frame, percpu, switch_context, AtomicBool, AtomicU32, AtomicU64, Ordering, RENDER_PATH_STACK_SIZE, SCHED};

    /// A job is on its way; it is running now; its stack pointer while it is not, and the loop's while it is.
    static BUSY: AtomicBool = AtomicBool::new(false);
    static ON: AtomicBool = AtomicBool::new(false);
    static AT: AtomicU64 = AtomicU64::new(0);
    static BACK: AtomicU64 = AtomicU64::new(0);
    /// The turns of this job; when this one began.
    static TURNS: AtomicU32 = AtomicU32::new(0);
    static SINCE: AtomicU64 = AtomicU64::new(0);
    static JOB: crate::sync::Mutex<Option<(&'static str, fn(usize))>> = crate::sync::Mutex::new(None);
    /// Made for the first job and kept. Its lowest bytes are [`MARK`]s.
    static STACK: crate::sync::Mutex<Option<&'static mut [u8]>> = crate::sync::Mutex::new(None);
    const MARK: u8 = 0xA5;

    /// Is this a machine whose one processor runs no scheduler?
    fn alone() -> bool {
        crate::arch::smp::online_aps().is_empty() && SCHED[percpu::this_cpu().cpu_index as usize].current.load(Ordering::Acquire) == 0
    }

    /// Begin `f(0)` at the next turn. `None`: not on this machine; `false`: another job is on its way, or there is no memory.
    pub fn start(name: &'static str, f: fn(usize)) -> Option<bool> {
        if !alone() {
            return None;
        }
        if BUSY.load(Ordering::Acquire) {
            return Some(false);
        }
        let mut g = STACK.lock();
        if g.is_none() {
            let mut v: alloc::vec::Vec<u8> = alloc::vec::Vec::new();
            if v.try_reserve_exact(RENDER_PATH_STACK_SIZE).is_err() {
                return Some(false);
            }
            v.resize(RENDER_PATH_STACK_SIZE, 0);
            v[..64].fill(MARK);
            *g = Some(v.leak());
        }
        let Some(stack) = g.as_mut() else { return Some(false) };
        *JOB.lock() = Some((name, f));
        AT.store(build_initial_frame(stack, body), Ordering::Release);
        BUSY.store(true, Ordering::Release);
        Some(true)
    }

    /// Let the job run until it pauses or ends, when it is one `of` wants turned here. Called by the loop where it holds no
    /// lock such a job takes.
    pub fn turn(of: fn(&str) -> bool) {
        if !BUSY.load(Ordering::Acquire) || !alone() || !JOB.lock().is_some_and(|(n, _)| of(n)) || ON.swap(true, Ordering::AcqRel) {
            return;
        }
        SINCE.store(crate::arch::ms(), Ordering::Release);
        TURNS.fetch_add(1, Ordering::AcqRel);
        change(&BACK, AT.load(Ordering::Acquire));
        ON.store(false, Ordering::Release);
        assert!(STACK.lock().as_ref().is_some_and(|s| s[..64].iter().all(|b| *b == MARK)), "aside: the job overran its stack");
    }

    /// How long this turn has lasted (ms); 0 outside the job.
    pub fn ran() -> u64 {
        if on() { crate::arch::ms().saturating_sub(SINCE.load(Ordering::Acquire)) } else { 0 }
    }

    /// Is this the job?
    pub fn on() -> bool {
        ON.load(Ordering::Acquire) && alone()
    }

    /// The job gives the loop its turn.
    pub fn pause() {
        if on() {
            change(&AT, BACK.load(Ordering::Acquire));
        }
    }

    /// To the context saved as `to`, this one saved in `from`.
    fn change(from: &AtomicU64, to: u64) {
        let was = x86_64::instructions::interrupts::are_enabled();
        x86_64::instructions::interrupts::disable();
        // SAFETY: `to` was saved by the other side's `change`, or built by `start` on a stack that is never freed, and is
        // used once: `ON` lets one side run at a time, on the one processor there is.
        unsafe { switch_context(from.as_ptr(), to) };
        if was {
            x86_64::instructions::interrupts::enable();
        }
    }

    extern "C" fn body() -> ! {
        // SAFETY: as `task_trampoline`: the direction flag clear for string operations.
        unsafe { core::arch::asm!("cld", options(nomem, nostack, preserves_flags)) };
        x86_64::instructions::interrupts::enable();
        let job = *JOB.lock();
        if let Some((name, f)) = job {
            f(0);
            let n = TURNS.swap(0, Ordering::AcqRel);
            if n > 1 {
                serial_println!("[aside] {} turns={}", name, n);
            }
        }
        BUSY.store(false, Ordering::Release);
        static OVER: AtomicU64 = AtomicU64::new(0);
        change(&OVER, BACK.load(Ordering::Acquire));
        unreachable!("aside: an ended job was turned");
    }
}

/// PIXELSIZE (SR10623): does `cpu` run tasks (the boot core does once it has joined)?
pub fn dispatches(cpu: usize) -> bool {
    SCHED.get(cpu).is_some_and(|c| c.scheduler_rsp.load(Ordering::Acquire) != 0)
}

// ══ WAITPID — a wait queue out of a `Semaphore`: its lock, its list and the scheduler's lock-handoff park, no permits. ══
// SYS_WAIT_PID's sleepers (`crate::waitpid`) all look again when a child ends, so the wake is for all of them and hands
// nothing over; what they wait for is looked at under the queue's lock, which the wake takes.

/// WAITPID: what [`Semaphore::park_unless`] did.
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

impl Semaphore {
    /// WAITPID: sleep in this queue until [`Self::wake_all`], unless `ready` says there is no need. `ready` runs under
    /// the queue's lock with interrupts masked: it takes no lock a waker of this queue holds.
    #[track_caller]
    pub fn park_unless(&self, ready: impl FnOnce() -> bool) -> Park {
        let was_enabled = x86_64::instructions::interrupts::are_enabled();
        x86_64::instructions::interrupts::disable(); yieldsite::note();
        self.lock_raw();
        let cpu = percpu::this_cpu().cpu_index as usize;
        let raw = SCHED[cpu].current.load(Ordering::Acquire) as *mut Task;
        let awake = if ready() {
            Some(Park::Ready)
        } else if raw.is_null() {
            Some(Park::NoTask)
        } else if unsafe { task_kill_armed(&*raw) } {
            Some(Park::Killed) // tested under the lock the kill's sweep takes, so an armed kill is never slept through
        } else {
            None
        };
        if let Some(why) = awake {
            self.unlock_raw();
            if was_enabled {
                x86_64::instructions::interrupts::enable();
            }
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
            switch_context(&raw mut (*raw).ctx_rsp, SCHED[cpu].scheduler_rsp.load(Ordering::Acquire));
        }
        if was_enabled {
            x86_64::instructions::interrupts::enable();
        }
        Park::Woken
    }

    /// WAITPID: ready every task asleep here now. One that sleeps again meanwhile is left alone.
    pub fn wake_all(&self) {
        let was_enabled = x86_64::instructions::interrupts::are_enabled();
        x86_64::instructions::interrupts::disable();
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
        if was_enabled {
            x86_64::instructions::interrupts::enable();
        }
    }

    /// WAITPID: ready every task asleep here that an armed kill names (TEARDOWN-1's sweep, as over a futex bucket).
    pub fn wake_killed(&self) -> u32 {
        let was_enabled = x86_64::instructions::interrupts::are_enabled();
        x86_64::instructions::interrupts::disable();
        let mut evicted = 0;
        loop {
            self.lock_raw();
            let doomed = unsafe {
                let w = &mut *self.waiters.get();
                w.iter().position(|t| task_kill_armed(t)).and_then(|i| w.remove(i))
            };
            self.unlock_raw();
            let Some(task) = doomed else { break };
            make_ready(task);
            evicted += 1;
        }
        if was_enabled {
            x86_64::instructions::interrupts::enable();
        }
        evicted
    }
}

/// WAITPID: SYS_EXIT ends the PROGRAM, as on aarch64 (SPINHUNT): the calling task's sibling threads follow it out at their
/// next kill boundary, parked ones are woken to reach it. Nothing to do for a program with one thread.
pub fn end_siblings() {
    let cr3 = current_user_cr3().unwrap_or(0);
    let Some(s) = cr3_slot(cr3) else { return };
    if USER_SPACE_REFS[s].load(Ordering::Acquire) == 0 {
        return;
    }
    term_stash(cr3, current_id().unwrap_or(0), Cause::Exit);
    doom_address_space(cr3);
    let _ = kill_wake_parked();
}
