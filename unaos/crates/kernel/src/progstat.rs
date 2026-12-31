//! CHARTER: Kernel — kernel-by-ruling (R142: the syscall boundary; B521 RING3EXEC: what a program used, for itself and for the program that started it) SR11302
// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! NATIVETHREADS: the processor time of each program: SYS_QUERY_NUM's QUERY_CPU_NS and SYS_WAIT_PID's WAIT_USAGE. (The most
//! memory it had charged at once is kept where every charge is booked: [`crate::usermem::peak`].)
//!
//! A row is an address space, as in `waitpid.rs`. The scheduler says [`on`] as it switches to a thread and [`off`] as it is
//! back; a thread that ends says [`leave`] before it gives up its hold on the address space, because the row may have the
//! next program a moment later. So a row's time is: closed spans, plus (threads on a core) x now, less the sum of the
//! instants they began. No other core is asked, and no thread has to have ended.
//!
//! What a core does for the thread (its calls, the interrupts that came while it ran) is in it.
//!
//! Lock: a row's is a leaf, taken with interrupts masked.

use crate::arch::run_clock;
use crate::procslot::ROW_ID_MAX;
use crate::sync::Mutex;
use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};

struct Row {
    /// Closed spans, in ticks of [`run_clock`].
    closed: u64,
    /// Threads on a core now, and the sum of the instants they began (wrapping).
    on: u64,
    began: u64,
    /// The most ever answered: the cores' clocks may differ by a little, the answer never goes back.
    said: u64,
}
static ROWS: [Mutex<Row>; ROW_ID_MAX + 1] = [const { Mutex::new(Row { closed: 0, on: 0, began: 0, said: 0 }) }; ROW_ID_MAX + 1];

/// The span open on each core; only that core reads or writes it.
struct Here {
    row: AtomicUsize,
    began: AtomicU64,
}
const NONE: usize = usize::MAX;
static HERE: [Here; crate::arch::CORES_MAX] = [const { Here { row: AtomicUsize::new(NONE), began: AtomicU64::new(0) } }; crate::arch::CORES_MAX];

fn with<R>(row: usize, f: impl FnOnce(&mut Row) -> R) -> Option<R> {
    let r = ROWS.get(row)?;
    Some(crate::arch::without_interrupts(|| f(&mut r.lock())))
}

/// `cpu`, the calling core, is about to run a thread of `row`. Interrupts are masked.
pub fn on(cpu: usize, row: usize) {
    let now = run_clock();
    if with(row, |r| {
        r.on += 1;
        r.began = r.began.wrapping_add(now);
    })
    .is_some()
    {
        HERE[cpu].began.store(now, Relaxed);
        HERE[cpu].row.store(row, Relaxed);
    }
}

/// The thread is off `cpu`, the calling core. Nothing to do when it already said [`leave`], or was no program's.
#[inline]
pub fn off(cpu: usize) {
    let row = HERE[cpu].row.load(Relaxed);
    if row == NONE {
        return;
    }
    HERE[cpu].row.store(NONE, Relaxed);
    let began = HERE[cpu].began.load(Relaxed);
    let now = run_clock();
    with(row, |r| {
        r.on -= 1;
        r.began = r.began.wrapping_sub(began);
        r.closed += now.saturating_sub(began);
    });
}

/// The calling core gives up a hold on `row`. If a thread of it runs here, it is the one that ends: its time stops now.
/// Interrupts are masked.
pub fn leave(cpu: usize, row: usize) {
    if HERE[cpu].row.load(Relaxed) == row {
        off(cpu);
    }
}

/// Nanoseconds of processor time `row`'s program has used up to now.
pub fn cpu_ns(row: usize) -> u64 {
    let ticks = with(row, |r| {
        let open = r.on.wrapping_mul(run_clock()).wrapping_sub(r.began) as i64;
        r.said = r.said.max(r.closed + open.max(0) as u64);
        r.said
    });
    crate::arch::run_ns(ticks.unwrap_or(0))
}

/// `row`'s program is gone: what it used, and the row is as new.
pub fn take(row: usize) -> (u64, u64) {
    let used = (cpu_ns(row), crate::usermem::peak(crate::arch::row_slot(row)));
    with(row, |r| (r.closed, r.said) = (0, 0));
    used
}
