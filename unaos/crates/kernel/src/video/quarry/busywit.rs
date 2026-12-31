// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel (tests). `tests quarrybusy` (LEDGER SR10885, review H1): a folder window is open, a file is made in its folder, and then the disk
//! is held for 3 s as a slow commit holds it. The drawing task must go on: its longest stay in the window's own pass is measured, the rows stay
//! as they were meanwhile, and the new file is there after. The longest time from one pass to the next is printed beside it: that is the
//! whole desktop's, with whatever else reads a disk while it draws, and not judged here.
//!
//! `:: QUARRYBUSY: stay_max_ms=<n> bound=50 kept=1 new=1 between_max_ms=<n> passes=<n> -> PASS|FAIL|NOT RUN|SKIP ::`

use core::sync::atomic::{AtomicU64, Ordering::{Relaxed, SeqCst}};

static STAY: AtomicU64 = AtomicU64::new(0);
static BETWEEN: AtomicU64 = AtomicU64::new(0);
static PASS_AT: AtomicU64 = AtomicU64::new(0);
static PASSES: AtomicU64 = AtomicU64::new(0);

/// One pass of the drawing task through the window's service.
pub(super) struct Pass(Option<u64>);

impl Pass {
    pub(super) fn new() -> Pass {
        if !crate::arch::sched::current_name().is_some_and(|n| n.starts_with("render")) {
            return Pass(None);
        }
        let now = crate::arch::ms();
        let last = PASS_AT.swap(now, Relaxed);
        if last != 0 {
            BETWEEN.fetch_max(now.saturating_sub(last), Relaxed);
        }
        PASSES.fetch_add(1, Relaxed);
        Pass(Some(now))
    }
}

impl Drop for Pass {
    fn drop(&mut self) {
        if let Some(t) = self.0 {
            STAY.fetch_max(crate::arch::ms().saturating_sub(t), Relaxed);
        }
    }
}

#[cfg(all(feature = "wc", feature = "unafs", target_arch = "x86_64"))]
pub(super) fn selftest() {
    use super::*;
    use crate::fs::vfs::KERNEL_PRINCIPAL as P;
    const BOUND: u64 = 50;
    let t = crate::shell::vfs_mount_table();
    let base = ops::home_dir();
    if !t.volume_name(&base).is_ok_and(|v| v == "native") {
        serial_println!(":: QUARRYBUSY: base={} -> SKIP reason=home-not-on-the-native-volume ::", base);
        return;
    }
    let mut fx = match crate::fs::fixture::Fx::open(&t, &base, "QBUSYTMP") {
        Ok(f) => f,
        Err(why) => {
            serial_println!(":: QUARRYBUSY: base={} -> SKIP reason={} ::", base, why);
            return;
        }
    };
    let dir = join(&base, "QBUSYTMP");
    let make = |fx: &mut crate::fs::fixture::Fx, n: &str| {
        let f = join(&dir, n);
        let ok = t.create(&f, NodeKind::File, P).is_ok();
        fx.own(&f, false);
        ok
    };
    let made = make(&mut fx, "OLD.TXT");
    let was_open = is_open();
    let opened = made && open_at(&dir);
    let shows = |n: &str| MODEL.lock().as_ref().is_some_and(|m| m.cwd == dir && m.list.iter().any(|e| e.name == n));
    let until = |ms: u64, f: &dyn Fn() -> bool| {
        let t0 = crate::arch::ms();
        while !f() && crate::arch::ms().saturating_sub(t0) < ms {
            crate::arch::sched::sleep_ms(5);
        }
        f()
    };
    let ready = opened && until(5000, &|| shows("OLD.TXT") && SEEN.load(SeqCst) == volume_gen());
    let mut kept = true;
    let mut held = false;
    let mut new = false;
    if ready && make(&mut fx, "NEW.TXT") {
        PASS_AT.store(0, SeqCst);
        STAY.store(0, SeqCst);
        BETWEEN.store(0, SeqCst);
        PASSES.store(0, SeqCst);
        held = crate::fs::unafs::splitwrite::hold_as_a_commit(3000);
        while crate::fs::unafs::splitwrite::held_as_a_commit() {
            kept &= shows("OLD.TXT");
            crate::arch::sched::sleep_ms(20);
        }
        new = until(15_000, &|| shows("NEW.TXT"));
    }
    let (stay, between, passes) = (STAY.load(SeqCst), BETWEEN.load(SeqCst), PASSES.load(SeqCst));
    fx.own_tree(&t);
    let _ = fx.close(&t);
    if was_open {
        let _ = open_at(&base);
    } else {
        close();
    }
    if !ready || !held {
        serial_println!(":: QUARRYBUSY: opened={} ready={} held={} passes={} -> NOT RUN ::", opened as u8, ready as u8, held as u8, passes);
        return;
    }
    // No pass in the whole hold is no missing measure: the drawing task stood still somewhere before this window's part.
    let pass = passes != 0 && stay <= BOUND && kept && new;
    serial_println!(
        ":: QUARRYBUSY: stay_max_ms={} bound={} kept={} new={} between_max_ms={} passes={} -> {} ::",
        stay, BOUND, kept as u8, new as u8, between, passes, if pass { "PASS" } else { "FAIL" }
    );
}
