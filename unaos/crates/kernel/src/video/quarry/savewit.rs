// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel (tests). `tests saveturn` (LEDGER SR11073): the disk is held as a slow commit holds it, the watch of the settings files has
//! the save's turn and waits for that disk, and then "Use as Default" is asked for with six changed values. The task that draws saves them: its
//! longest stay there is measured, `old` as it was (it waits for the turn), `now` as it is. When the disk is free again the six must be in the
//! files, read back from the volume, in both rounds. The values from before are written back at the end.
//!
//! `:: SAVETURN: old=<ms> now=<ms> bound=50 on_disk=<n>/<n> back=<n> after_ms=<ms> -> PASS|FAIL|NOT RUN ::`

use super::super::columns::six;
use core::sync::atomic::{AtomicU64, Ordering::{Relaxed, SeqCst}};

static STAY: AtomicU64 = AtomicU64::new(0);

/// The drawing task's stay in the save.
pub(in super::super) struct Stay(u64);

impl Stay {
    pub(in super::super) fn new() -> Stay {
        Stay(crate::arch::ms())
    }
}

impl Drop for Stay {
    fn drop(&mut self) {
        if crate::arch::sched::current_name().is_some_and(|n| n.starts_with("render")) {
            STAY.fetch_max(crate::arch::ms().saturating_sub(self.0).max(1), Relaxed);
        }
    }
}

fn until(ms: u64, f: impl Fn() -> bool) -> bool {
    let t0 = crate::arch::ms();
    while !f() {
        if crate::arch::ms().saturating_sub(t0) >= ms {
            return false;
        }
        crate::arch::sched::sleep_ms(5);
    }
    true
}

/// The six on the volume, asked again for 20 s; how many, and after how long.
fn on_disk(v: &six::Six) -> (usize, u64) {
    let t0 = crate::arch::ms();
    loop {
        let n = crate::prefs::read_file().and_then(|r| r.ok()).map_or(0, |t| six::found(&t, v));
        let ms = crate::arch::ms().saturating_sub(t0);
        if n == 6 || ms > 20_000 {
            return (n, ms);
        }
        crate::arch::sched::sleep_ms(50);
    }
}

/// `(the drawing task's stay, the six found on the disk, how long after)`; `None`: the disk or the turn was not held.
fn round(v: &six::Six, old: bool) -> Option<(u64, usize, u64)> {
    use crate::prefs::saveturn;
    STAY.store(0, SeqCst);
    if !until(5000, || !saveturn::taken()) || !crate::fs::unafs::splitwrite::hold_as_a_commit(2500) {
        return None;
    }
    saveturn::watch();
    let turn = until(500, saveturn::taken);
    saveturn::OLD.store(old, SeqCst);
    six::put(v);
    let saved = until(10_000, || !six::asked() && STAY.load(SeqCst) != 0);
    saveturn::OLD.store(false, SeqCst);
    let free = until(10_000, || !crate::fs::unafs::splitwrite::held_as_a_commit());
    let (n, ms) = on_disk(v);
    (turn && saved && free).then(|| (STAY.load(SeqCst), n, ms))
}

pub(super) fn selftest() {
    const BOUND: u64 = 50;
    let was = six::now();
    let first = six::other(&was);
    let second = six::other(&first);
    let old = round(&first, true);
    let now = round(&second, false);
    six::put(&was);
    let _ = until(10_000, || !six::asked());
    let back = on_disk(&was).0;
    let (Some(old), Some(now)) = (old, now) else {
        serial_println!(":: SAVETURN: old={:?} now={:?} back={} -> NOT RUN (the turn was not held across the held disk) ::", old, now, back);
        return;
    };
    let word = if now.0 > BOUND || now.1 != 6 || back != 6 {
        "FAIL"
    } else if old.0 <= BOUND {
        "NOT RUN (the old way did not wait)"
    } else {
        "PASS"
    };
    serial_println!(
        ":: SAVETURN: old={} now={} bound={} on_disk={}/{} back={} after_ms={} -> {} ::",
        old.0, now.0, BOUND, old.1, now.1, back, now.2, word
    );
}
