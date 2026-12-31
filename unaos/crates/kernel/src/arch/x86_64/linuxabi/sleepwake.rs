// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel. `tests sleepwake` (LEDGER SR10885): a task asleep wakes in time beside one that yields with interrupts off, which is how a
//! Linux call waits. Each worker core has its turns. With the scheduler's interrupt window shut on that core (`shut_ms`, the longest wait of any
//! core) a sleeper must be late by half the yielder's run at least, or the fault was not made and the run says nothing. One core is enough: on
//! another a task that runs with interrupts on may take the ticks. With the window open (`open_ms`, the longest wait) every core must be in time.
//!
//! `:: SLEEPWAKE: cores=<n> asked_ms=20 shut_ms=<n> open_ms=<n> bound=60 -> PASS|FAIL|SKIP ::`

use crate::arch::sched;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering::{AcqRel, Acquire, Release}};

const ASK_MS: u64 = 20;
const TURN_MS: u64 = 600;
const BOUND_MS: u64 = 60;
static WOKE: AtomicU64 = AtomicU64::new(0);
static ENDED: AtomicU64 = AtomicU64::new(0);
static BUSY: AtomicBool = AtomicBool::new(false);

fn yielder(until: usize) {
    x86_64::instructions::interrupts::without_interrupts(|| {
        BUSY.store(true, Release);
        while crate::arch::ms() < until as u64 {
            sched::yield_now();
        }
    });
    ENDED.fetch_add(1, AcqRel);
}

fn sleeper(_: usize) {
    while !BUSY.load(Acquire) {
        sched::yield_now();
    }
    let t0 = crate::arch::ms();
    sched::sleep_ms(ASK_MS);
    WOKE.store((crate::arch::ms() - t0).max(1), Release);
    ENDED.fetch_add(1, AcqRel);
}

/// The time the sleeper of `cpu` took, `None` = a task of the turn did not end.
fn turn(cpu: usize, shut: bool) -> Option<u64> {
    WOKE.store(0, Release);
    ENDED.store(0, Release);
    BUSY.store(false, Release);
    sched::SHUT_WINDOW.store(if shut { cpu } else { usize::MAX }, Release);
    let until = crate::arch::ms() + TURN_MS;
    sched::spawn("sleepwake-sleeps", sleeper, 0, cpu, sched::PRIO_NORMAL);
    sched::spawn("sleepwake-yields", yielder, until as usize, cpu, sched::PRIO_NORMAL);
    while crate::arch::ms() < until {
        sched::sleep_ms(20);
    }
    sched::SHUT_WINDOW.store(usize::MAX, Release);
    let end = crate::arch::ms() + 5000;
    while ENDED.load(Acquire) < 2 && crate::arch::ms() < end {
        sched::sleep_ms(20);
    }
    (ENDED.load(Acquire) == 2).then(|| WOKE.load(Acquire))
}

pub fn selftest() {
    let here = crate::arch::percpu::this_cpu().cpu_index as usize;
    let (mut cores, mut late, mut worst, mut lost) = (0, 0, 0, false);
    for cpu in (0..crate::arch::gdt::MAX_CPUS).map_while(crate::arch::smp::worker_cpu).filter(|&c| c != here && c != 0) {
        cores += 1;
        for shut in [true, false] {
            match turn(cpu, shut) {
                Some(ms) if shut => late = late.max(ms),
                Some(ms) => worst = worst.max(ms),
                None => lost = true,
            }
        }
    }
    if cores == 0 {
        serial_println!(":: SLEEPWAKE: cores=0 -> SKIP :: reason=no-worker-core");
        return;
    }
    let made = late >= TURN_MS / 2;
    let pass = !lost && made && worst <= BOUND_MS;
    serial_println!(
        ":: SLEEPWAKE: cores={} asked_ms={} shut_ms={} open_ms={} bound={} -> {} ::{}",
        cores, ASK_MS, late, worst, BOUND_MS, if pass { "PASS" } else { "FAIL" }, if made { "" } else { " reason=fault-not-made" }
    );
}
