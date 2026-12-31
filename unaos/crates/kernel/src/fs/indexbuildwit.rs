// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel (tests). `tests indexbuild` (LEDGER SR11069): the name index is built again beside a desktop that must not feel it. Three
//! legs: nothing built; the build as it was, on the drawing task, 64 inodes at a time (a step there must be over the bound, or the fault is not
//! made); the build as it is: none of its steps on the drawing task (`on_draw=<old>/<now>`), at most one in twenty over 10 ms, and `over=` and the
//! longest are said. The desktop's service pass comes every 250 ms when nothing happens, so `<draw>` is that beat. Each leg says the longest gap between two passes of the input pump, its age at the leg's end counted in, and between two of the
//! desktop's service passes. Building again changes nothing: a fact that is there stays.
//!
//! `:: INDEXBUILD: quiet=<hid>/<draw> old=<hid>/<draw>/<step>x<n> now=<hid>/<draw>/<step>x<n> over=<n> names=<n> on_draw=<old>/<now> bound=50/10 -> PASS|FAIL|NOT RUN|SKIP ::`

use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::SeqCst};

static OLD: AtomicBool = AtomicBool::new(false);
static STEP: AtomicU64 = AtomicU64::new(0);
static STEPS: AtomicU32 = AtomicU32::new(0);
static OVER: AtomicU32 = AtomicU32::new(0);
static ON_DRAW: AtomicU32 = AtomicU32::new(0);

/// The old rule runs: the step is the caller's.
pub(super) fn on_the_caller() -> bool {
    OLD.load(SeqCst)
}

pub(super) fn stepped(ms: u64) {
    STEP.fetch_max(ms, SeqCst);
    STEPS.fetch_add(1, SeqCst);
    OVER.fetch_add((ms > super::STEP_MS) as u32, SeqCst);
    ON_DRAW.fetch_add(crate::arch::sched::current_name().is_some_and(|n| n.starts_with("render")) as u32, SeqCst);
}

struct Leg {
    hid: u64,
    draw: u64,
    step: u64,
    steps: u32,
}

fn leg(build: bool, old: bool, ms: u64) -> Leg {
    for c in [&STEPS, &OVER, &ON_DRAW] {
        c.store(0, SeqCst);
    }
    STEP.store(0, SeqCst);
    super::CHUNK.store(if old { 64 } else { 1 }, SeqCst);
    OLD.store(old, SeqCst);
    crate::video::lag::gaps_begin();
    if build {
        super::NEXT.store(1, SeqCst);
        super::NAMES.store(0, SeqCst);
        super::CHUNKS.store(0, SeqCst);
        super::T0.store(crate::arch::ms(), SeqCst);
        super::STARTED.store(true, SeqCst);
        super::OWED.store(true, SeqCst);
    }
    let end = crate::arch::ms() + ms;
    while crate::arch::ms() < end && (!build || super::OWED.load(SeqCst)) {
        crate::arch::sched::sleep_ms(20);
    }
    super::OWED.store(false, SeqCst);
    let (hid, draw) = crate::video::lag::gaps();
    let stop = crate::arch::ms() + 10_000;
    while super::BUSY.load(SeqCst) && crate::arch::ms() < stop {
        crate::arch::sched::sleep_ms(5);
    }
    super::STARTED.store(false, SeqCst);
    OLD.store(false, SeqCst);
    Leg { hid, draw, step: STEP.load(SeqCst), steps: STEPS.load(SeqCst) }
}

pub(super) fn selftest() {
    let has = || matches!(crate::fs::unafs::with_unafs_read(|fs| fs.name_index_ready()), Ok(Ok(true)));
    let stop = crate::arch::ms() + 40_000; // a short list comes here before the first build of the boot is done
    while super::native_root() == Some(true) && (!has() || super::BUSY.load(SeqCst)) && crate::arch::ms() < stop {
        crate::arch::sched::sleep_ms(100);
    }
    let ready = super::native_root() == Some(true) && has();
    if !ready || super::OWED.load(SeqCst) || super::BUSY.load(SeqCst) {
        serial_println!(":: INDEXBUILD: -> SKIP :: reason=no-finished-index ::");
        return;
    }
    let quiet = leg(false, false, 3_000);
    let old = leg(true, true, 3_000);
    let old_on_draw = ON_DRAW.load(SeqCst);
    let now = leg(true, false, 10_000);
    let names = super::NAMES.load(SeqCst);
    let (over, on_draw) = (OVER.load(SeqCst), ON_DRAW.load(SeqCst));
    super::CHUNK.store(1, SeqCst);
    let marked = matches!(crate::fs::unafs::with_unafs_read(|fs| fs.name_index_ready()), Ok(Ok(true)));
    const GAP: u64 = 50;
    let word = if old.steps == 0 || now.steps < 20 || quiet.hid > GAP {
        "NOT RUN" // nothing was built, or the machine has gaps without us
    } else if old.step > GAP && old_on_draw == old.steps && now.hid <= GAP && over * 20 <= now.steps && on_draw == 0 && marked {
        "PASS"
    } else {
        "FAIL"
    };
    serial_println!(
        ":: INDEXBUILD: quiet={}/{} old={}/{}/{}x{} now={}/{}/{}x{} over={} names={} on_draw={}/{} bound={}/{} marked={} -> {} ::",
        quiet.hid, quiet.draw, old.hid, old.draw, old.step, old.steps, now.hid, now.draw, now.step, now.steps, over, names, old_on_draw, on_draw, GAP, super::STEP_MS, marked as u8, word
    );
}
