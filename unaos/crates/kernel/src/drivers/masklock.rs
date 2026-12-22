// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Kernel — driver (the block and volume registries' lock)
//!
//! AHCIREGLOCK (LEDGER SR10337) — a lock whose holder cannot be switched out.
//!
//! The defect: a task took the SATA disk registry with interrupts on and was preempted inside the hold; another task on
//! the SAME core held the native volume with preemption off and spun for that registry, so the first never ran again. The
//! disk, then the desktop, stopped until power-off. The run queues had the same shape (RQMASK, SR10310, `rq_masked`); its
//! rule is this type's: interrupts are masked BEFORE the lock is taken and restored after it is released. The rule sits in
//! the type and not at the call sites, so a new caller cannot forget it.
//!
//! For SHORT holds that never wait: a copy of a small record, a swap. Never across a disk command.

use crate::arch::IrqMask;
use crate::sync::{Deref, DerefMut, Mutex, MutexGuard};

/// A [`Mutex`] held only with this core's interrupts masked.
pub struct MaskedMutex<T>(Mutex<T>);

/// The hold. Field order is the release order: the lock first, then the mask.
pub struct MaskedGuard<'a, T> {
    lock: MutexGuard<'a, T>,
    _mask: IrqMask,
}

impl<T> MaskedMutex<T> {
    /// The lock's name in the registry is the caller's line, as `Mutex::new`'s is.
    #[track_caller]
    pub const fn new(v: T) -> Self {
        MaskedMutex(Mutex::new(v))
    }

    /// Mask, then take. A spin here is bounded: every holder is masked too, so it is running on another core.
    #[track_caller]
    pub fn lock(&self) -> MaskedGuard<'_, T> {
        let mask = IrqMask::new();
        MaskedGuard { lock: self.0.lock(), _mask: mask }
    }

    /// Mask, then try.
    #[track_caller]
    pub fn try_lock(&self) -> Option<MaskedGuard<'_, T>> {
        let mask = IrqMask::new();
        self.0.try_lock().map(|lock| MaskedGuard { lock, _mask: mask })
    }
}

impl<T> Deref for MaskedGuard<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.lock
    }
}

impl<T> DerefMut for MaskedGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.lock
    }
}

/// `tests masklock` (x86): the hang itself, with two locks, on the real disk registry. A holder task keeps
/// [`BLOCK_DEVICE`](crate::drivers::block::BLOCK_DEVICE) for longer than a time slice, eight times. A second task on the
/// same core does what `with_unafs` did: with preemption off it takes the volume's lock (a lock of this fixture's stands
/// for it) and then asks for the registry. If the holder was switched out inside its hold, it can never answer: the second
/// task holds the core. The real spinner waited for ever; this one gives up after [`GIVE_UP_MS`] and counts `stuck`.
/// `:: MASKLOCK: holds=8 two_lock=<n> stuck=0 switched_out=0 if_in_hold=0 -> PASS ::`.
#[cfg(all(target_arch = "x86_64", feature = "witness"))]
pub mod wit {
    use core::sync::atomic::{AtomicU32, AtomicUsize, Ordering::*};

    const HOLDS: u32 = 8;
    const NONE: usize = usize::MAX;
    /// The core of the live hold; `NONE` between holds.
    static AT: AtomicUsize = AtomicUsize::new(NONE);
    static DONE: AtomicU32 = AtomicU32::new(0);
    static POLLS: AtomicU32 = AtomicU32::new(0);
    static STUCK: AtomicU32 = AtomicU32::new(0);
    /// Stands for the volume (`fs::unafs::MOUNT`): a plain lock, held with preemption off across the registry's.
    static VOLUME: crate::sync::Mutex<()> = crate::sync::Mutex::new(());
    /// Eight times a time slice's order: a holder that can run at all has let go by then.
    const GIVE_UP_MS: u64 = 200;
    static OUT: AtomicU32 = AtomicU32::new(0);
    static IF_ON: AtomicU32 = AtomicU32::new(0);
    static HOME: AtomicUsize = AtomicUsize::new(NONE);

    fn cpu() -> usize {
        crate::arch::percpu::this_cpu().cpu_index as usize
    }

    fn holder(_: usize) {
        for _ in 0..HOLDS {
            {
                let _g = crate::drivers::block::BLOCK_DEVICE.lock();
                IF_ON.fetch_add(!crate::arch::irqs_masked() as u32, Relaxed);
                HOME.store(cpu(), Relaxed);
                AT.store(cpu(), Release);
                let end = crate::arch::ms() + 25;
                while crate::arch::ms() < end {
                    core::hint::spin_loop();
                }
                AT.store(NONE, Release);
            }
            crate::arch::sched::sleep_ticks(2);
        }
        DONE.fetch_add(1, Release);
    }

    fn poller(_: usize) {
        while DONE.load(Acquire) == 0 {
            crate::arch::sched::preemptoff::scoped(|| {
                let me = cpu();
                if me == AT.load(Acquire) {
                    OUT.fetch_add(1, Relaxed);
                }
                let _vol = VOLUME.lock();
                let t0 = crate::arch::ms();
                while crate::drivers::block::BLOCK_DEVICE.try_lock().is_none() {
                    if crate::arch::ms().saturating_sub(t0) >= GIVE_UP_MS {
                        STUCK.fetch_add(1, Relaxed);
                        break;
                    }
                    core::hint::spin_loop();
                }
                if me == HOME.load(Relaxed) {
                    POLLS.fetch_add(1, Relaxed);
                }
            });
            crate::arch::sched::yield_now();
        }
        DONE.fetch_add(1, Release);
    }

    pub fn selftest() {
        for a in [&DONE, &POLLS, &STUCK, &OUT, &IF_ON] {
            a.store(0, Release);
        }
        let on = crate::arch::smp::worker_cpu(0).unwrap_or_else(cpu);
        crate::arch::sched::spawn("masklock-poll", poller, 0, on, crate::arch::sched::PRIO_NORMAL);
        crate::arch::sched::spawn("masklock-hold", holder, 0, on, crate::arch::sched::PRIO_NORMAL);
        let t0 = crate::arch::ms();
        while DONE.load(Acquire) < 2 && crate::arch::ms().saturating_sub(t0) < 10_000 {
            crate::arch::sched::sleep_ticks(5);
        }
        let (done, polls, stuck) = (DONE.load(Acquire) == 2, POLLS.load(Relaxed), STUCK.load(Relaxed));
        let (out, on) = (OUT.load(Relaxed), IF_ON.load(Relaxed));
        let ok = done && polls > 0 && stuck == 0 && out == 0 && on == 0;
        serial_println!(":: MASKLOCK: holds={} two_lock={} stuck={} switched_out={} if_in_hold={} -> {} ::", if done { HOLDS } else { 0 }, polls, stuck, out, on, if ok { "PASS" } else { "FAIL" });
    }
}
