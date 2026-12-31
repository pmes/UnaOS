// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel (witness builds only) (LEDGER SR10885)
//!
//! What keeps a core from its other tasks while one task writes: `tests writeyield` turns it on for the length of its write. Four kinds of
//! span, each with the source line that began it:
//! * `slice`: one task on the core without a break, from the switch to it until the switch away. This is what another ready task waits for.
//!   Its line is the one where the task last gave the core up.
//! * `preempt-off`: from the outermost take of the core's preempt-off count until it is given back; its line is the take.
//! * `irq-off`: the part of a Linux system call that runs with interrupts masked, from its entry, its switch-in or its last window.
//! * `disk`: one command of the native volume, with its waits.
//! `[spans]` prints the three longest of each kind and, for the longest slice, how much of it was disk commands. It also prints what the
//! program's save was at ([`phase`]): for each part its time in the longest slice, and the longest it had in any one slice.

use core::panic::Location;
use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicU64, AtomicUsize, Ordering::*};

pub const SLICE: usize = 1;
pub const PREEMPT: usize = 2;
pub const IRQ: usize = 3;
pub const DISK: usize = 4;
const NAMES: [&str; 5] = ["", "slice", "preempt-off", "irq-off", "disk"];
const CPUS: usize = 64;
const ROWS: usize = 96;

type At = AtomicPtr<Location<'static>>;
const NOWHERE: At = AtomicPtr::new(core::ptr::null_mut());

struct Row {
    at: At,
    kind: AtomicUsize,
    n: AtomicU64,
    sum: AtomicU64,
    max: AtomicU64,
}

static ROW: [Row; ROWS] = [const { Row { at: NOWHERE, kind: AtomicUsize::new(0), n: AtomicU64::new(0), sum: AtomicU64::new(0), max: AtomicU64::new(0) } }; ROWS];
static ON: AtomicBool = AtomicBool::new(false);
static LOST: AtomicU64 = AtomicU64::new(0);

struct Core {
    /// The slice: since when (0 = not measured), whose.
    since: AtomicU64,
    tid: AtomicU64,
    irq: AtomicU64,
    irq_at: At,
    pre: AtomicU64,
    /// Disk commands in this slice: how many, their time, and the longest.
    cmds: AtomicU64,
    cmd_us: AtomicU64,
    cmd_max: AtomicU64,
    /// The slice's time in each part of a save, and since when the part it is in now.
    part: [AtomicU64; 5],
    part_t: AtomicU64,
}
static CORE: [Core; CPUS] = [const {
    Core {
        since: AtomicU64::new(0),
        tid: AtomicU64::new(0),
        irq: AtomicU64::new(0),
        irq_at: NOWHERE,
        pre: AtomicU64::new(0),
        cmds: AtomicU64::new(0),
        cmd_us: AtomicU64::new(0),
        cmd_max: AtomicU64::new(0),
        part: [const { AtomicU64::new(0) }; 5],
        part_t: AtomicU64::new(0),
    }
}; CPUS];
/// The Linux task that is inside a system call, and where it last gave its core up.
static CALLER: AtomicU64 = AtomicU64::new(0);
static LEFT_AT: At = NOWHERE;
/// The longest slice of a Linux system call: its time, its disk commands, their time, and the longest of them.
static WORST: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
const PARTS: [&str; 5] = ["no-save", "op", "stage", "write", "flip"];
/// The part the program's save is at; each part's time in the longest slice; its longest in any slice.
static PART: AtomicUsize = AtomicUsize::new(0);
static PART_WORST: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];
static PART_MAX: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];

fn now() -> u64 {
    crate::hidstall::now_us().max(1)
}

#[inline(always)]
pub fn on() -> bool {
    ON.load(Relaxed)
}

fn core() -> &'static Core {
    &CORE[(crate::arch::percpu::this_cpu().cpu_index as usize).min(CPUS - 1)]
}

fn put(a: &At, l: &'static Location<'static>) {
    a.store(l as *const _ as *mut _, Relaxed);
}

/// SAFETY of the read: only ever stored from a `&'static Location<'static>`.
fn get(a: &At) -> Option<&'static Location<'static>> {
    unsafe { a.load(Acquire).as_ref() }
}

fn note(kind: usize, at: &'static Location<'static>, us: u64) {
    let p = at as *const _ as *mut Location<'static>;
    for r in &ROW {
        let k = r.kind.load(Acquire);
        if k == 0 {
            if r.kind.compare_exchange(0, kind, AcqRel, Relaxed).is_err() {
                continue; // another core took this row now: a second row for one line is only a second line of the report
            }
            r.at.store(p, Release);
        } else if k != kind || r.at.load(Acquire) != p {
            continue;
        }
        r.n.fetch_add(1, Relaxed);
        r.sum.fetch_add(us, Relaxed);
        r.max.fetch_max(us, Relaxed);
        return;
    }
    LOST.fetch_add(1, Relaxed);
}

/// The time since the last mark goes to the part the save was at.
fn part_end(c: &Core) {
    let t = now();
    let t0 = c.part_t.swap(t, Relaxed);
    if t0 != 0 {
        c.part[PART.load(Relaxed)].fetch_add(t.saturating_sub(t0), Relaxed);
    }
}

/// The task's save is at part `n` of `PARTS` now. Another task's save is not measured.
pub fn phase(n: usize) {
    if on() && crate::arch::sched::current_id() == Some(CALLER.load(Relaxed)) {
        part_end(core());
        PART.store(n, Relaxed);
    }
}

/// The scheduler, interrupts off: `tid` gets the core.
pub fn switch_in(tid: u64) {
    if on() {
        let c = core();
        let t = now();
        c.tid.store(tid, Relaxed);
        for a in [&c.cmds, &c.cmd_us, &c.cmd_max].into_iter().chain(&c.part) {
            a.store(0, Relaxed);
        }
        c.part_t.store(t, Relaxed);
        let inside = CALLER.load(Relaxed) == tid;
        if let (true, Some(l)) = (inside, get(&LEFT_AT)) {
            put(&c.irq_at, l);
        }
        c.irq.store(if inside { t } else { 0 }, Relaxed);
        c.since.store(t, Relaxed);
    }
}

/// The scheduler again: the task that had it is off the core, and gave it up at `at`.
pub fn switch_out(at: Option<&'static Location<'static>>) {
    let c = core();
    let t0 = c.since.swap(0, Relaxed);
    if t0 == 0 || !on() {
        return;
    }
    let us = now().saturating_sub(t0);
    let at = at.unwrap_or(Location::caller());
    irq_end();
    c.pre.store(0, Relaxed);
    if CALLER.load(Relaxed) == c.tid.load(Relaxed) {
        note(SLICE, get(&LEFT_AT).unwrap_or(at), us);
        put(&LEFT_AT, at);
        part_end(c);
        for (m, v) in PART_MAX.iter().zip(&c.part) {
            m.fetch_max(v.load(Relaxed), Relaxed);
        }
        if us > WORST[0].load(Relaxed) {
            for (w, v) in WORST.iter().zip([us, c.cmds.load(Relaxed), c.cmd_us.load(Relaxed), c.cmd_max.load(Relaxed)]) {
                w.store(v, Relaxed);
            }
            for (w, v) in PART_WORST.iter().zip(&c.part) {
                w.store(v.load(Relaxed), Relaxed);
            }
        }
    }
}

/// A Linux system call begins (`true`) or ends; its interrupts are off in between.
#[track_caller]
pub fn call(begins: bool) {
    if on() {
        let me = crate::arch::sched::current_id().unwrap_or(0);
        if begins {
            put(&LEFT_AT, Location::caller());
            CALLER.store(me, Relaxed);
            irq_begin();
        } else {
            irq_end();
            CALLER.store(0, Relaxed);
        }
    }
}

/// Interrupts go off here.
#[track_caller]
pub fn irq_begin() {
    if on() {
        let c = core();
        put(&c.irq_at, Location::caller());
        c.irq.store(now(), Relaxed);
    }
}

/// And on again.
pub fn irq_end() {
    let c = core();
    let t0 = c.irq.swap(0, Relaxed);
    if let (true, true, Some(at)) = (t0 != 0, on(), get(&c.irq_at)) {
        note(IRQ, at, now().saturating_sub(t0));
    }
}

/// The core's preempt-off count is taken (0 to 1).
pub fn pre_begin() {
    if on() {
        core().pre.store(now(), Relaxed);
    }
}

/// It is 0 again; `at` is where it was taken.
pub fn pre_end(at: Option<&'static Location<'static>>) {
    let t0 = core().pre.swap(0, Relaxed);
    if let (true, true, Some(at)) = (t0 != 0, on(), at) {
        note(PREEMPT, at, now().saturating_sub(t0));
    }
}

/// `f` is one command of the native volume.
#[track_caller]
pub fn disk<R>(f: impl FnOnce() -> R) -> R {
    if !on() {
        return f();
    }
    let (at, t0) = (Location::caller(), now());
    let r = f();
    let us = now().saturating_sub(t0);
    note(DISK, at, us);
    let c = core();
    c.cmds.fetch_add(1, Relaxed);
    c.cmd_us.fetch_add(us, Relaxed);
    c.cmd_max.fetch_max(us, Relaxed);
    r
}

pub fn start() {
    for r in &ROW {
        for a in [&r.n, &r.sum, &r.max] {
            a.store(0, Relaxed);
        }
        r.at.store(core::ptr::null_mut(), Relaxed);
        r.kind.store(0, Release);
    }
    for c in &CORE {
        for a in [&c.since, &c.irq, &c.pre, &c.part_t] {
            a.store(0, Relaxed);
        }
    }
    PART.store(0, Relaxed);
    WORST.iter().chain([&LOST, &CALLER]).chain(&PART_WORST).chain(&PART_MAX).for_each(|w| w.store(0, Relaxed));
    ON.store(true, Release);
}

/// Stop, and print the three longest of each kind.
pub fn stop(what: &str) {
    ON.store(false, Release);
    let w = WORST.each_ref().map(|w| w.load(Relaxed));
    serial_println!("[spans] {} longest slice of the program us={}: disk commands={} us={} longest_us={} lost_notes={}", what, w[0], w[1], w[2], w[3], LOST.load(Relaxed));
    for (k, p) in PARTS.iter().enumerate() {
        serial_println!("[spans] {} part={} in_longest_slice_us={} most_in_a_slice_us={}", what, p, PART_WORST[k].load(Relaxed), PART_MAX[k].load(Relaxed));
    }
    for kind in SLICE..=DISK {
        let mut rows: alloc::vec::Vec<&Row> = ROW.iter().filter(|r| r.kind.load(Relaxed) == kind).collect();
        rows.sort_by_key(|r| core::cmp::Reverse(r.max.load(Relaxed)));
        for r in rows.iter().take(3) {
            let Some(l) = get(&r.at) else { continue };
            let (n, sum) = (r.n.load(Relaxed), r.sum.load(Relaxed));
            serial_println!("[spans] {} {} max_us={} n={} mean_us={} at={}:{}", what, NAMES[kind], r.max.load(Relaxed), n, sum / n.max(1), l.file(), l.line());
        }
    }
}
