// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Kernel — fs-core
//!
//! `tests fontcalm` (FONTLOCKCALM SR10998): the font lock is held for a second while every core draws a word now and then.
//! The windows are painted again a handful of times, not at every pass; they are painted once more when the lock is free;
//! and a task on each core keeps its turn. Test images only.

use crate::video::text::{self, Face};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

const HOLD_MS: u64 = 1_000;
const CORES: usize = 16;
static GO: AtomicBool = AtomicBool::new(false);
static LIVE: AtomicU32 = AtomicU32::new(0);
static TURNS: [AtomicU32; CORES] = [const { AtomicU32::new(0) }; CORES];

/// One core's task: a word every 10 ms, which finds the lock busy.
fn drawer(core: usize) {
    while GO.load(Ordering::Acquire) {
        let _ = text::advance(b"calm", false, Face::Ui);
        TURNS[core].fetch_add(1, Ordering::Relaxed);
        crate::arch::sched::sleep_ms(10);
    }
    LIVE.fetch_sub(1, Ordering::AcqRel);
}

/// `:: FONTCALM: held_ms= words= repaints= after= turns_min= -> PASS|FAIL ::`.
pub fn selftest() {
    if text::epoch() == 0 {
        serial_println!(":: FONTCALM: faces=none -> NOT RUN ::");
        return;
    }
    let painted = || crate::video::quarry::live::REPAINTS.load(Ordering::Relaxed);
    let mut cores = crate::arch::smp::online_aps();
    cores.push(0);
    cores.retain(|&c| c < CORES);
    GO.store(true, Ordering::Release);
    for &c in cores.iter() {
        TURNS[c].store(0, Ordering::Relaxed);
        LIVE.fetch_add(1, Ordering::AcqRel);
        crate::arch::sched::spawn("fontcalm", drawer, c, c, crate::arch::sched::PRIO_NORMAL);
    }
    let (mut held, mut words, mut during) = (0, 0, 0);
    // The first pixel's call comes with the lock held; a call that found it busy itself draws without it, and is asked again.
    for _ in 0..5 {
        let (w0, p0) = (text::contended(), painted());
        let t0 = crate::arch::ms();
        let mut first = true;
        let _ = text::draw_with(b"M", false, Face::Ui, 0, 0, 64, 0, &mut |_, _, _| {
            if core::mem::take(&mut first) {
                while crate::arch::ms() - t0 < HOLD_MS {
                    crate::arch::sched::yield_now();
                }
            }
        });
        (held, words, during) = (crate::arch::ms() - t0, text::contended() - w0, painted() - p0);
        if words >= 20 {
            break;
        }
    }
    GO.store(false, Ordering::Release);
    let (p1, t1) = (painted(), crate::arch::ms());
    while (painted() == p1 || LIVE.load(Ordering::Acquire) != 0) && crate::arch::ms() - t1 < 3_000 {
        crate::arch::sched::yield_now();
    }
    let after = painted() - p1;
    let turns = cores.iter().map(|&c| TURNS[c].load(Ordering::Relaxed)).min().unwrap_or(0);
    let ok = held >= HOLD_MS && words >= 20 && during <= 4 && after >= 1 && turns >= 10;
    serial_println!(
        ":: FONTCALM: held_ms={} words={} repaints={} after={} turns_min={} cores={} -> {} ::",
        held, words, during, after, turns, cores.len(), if ok { "PASS" } else { "FAIL" }
    );
}
