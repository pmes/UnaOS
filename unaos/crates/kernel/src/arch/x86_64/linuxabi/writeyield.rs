// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — driver (a `tests` probe: the personality's own self-test)
//!
//! `tests writeyield` (LEDGER SR10885): no kernel task stands still behind a program's long write. `MEMHOG.LNX write` puts 64 MiB into a
//! file with one `writev`; a task on the same core asks to sleep 1 ms again and again, and its longest absence is the answer. `whole_ms` is the
//! same with the core kept between the pieces of a write, as it was; it is shown and not judged. `call_ms` is the longest single `write` of
//! 1 MiB: for so long the descriptor's lock was held before, and it is not held at all now.
//!
//! `:: WRITEYIELD: mib=64 ms= away_ms= bound=50 idle_away_ms= call_ms= whole_ms= whole_call_ms= -> PASS|FAIL ::`

use super::{run_path, sys};
use alloc::string::String;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering::{AcqRel, Acquire, Relaxed, Release}};

const HOG: &str = "/apps/MEMHOG.LNX";
const BOUND_MS: u64 = 50;
static ON: AtomicBool = AtomicBool::new(false);
static GONE: AtomicBool = AtomicBool::new(true);
static AWAY_US: AtomicU64 = AtomicU64::new(0);
/// The call the program was in at the longest absence, and the pieces written meanwhile.
static AWAY_IN: crate::sync::Mutex<String> = crate::sync::Mutex::new(String::new());

fn watch(_: usize) {
    let (mut last, mut pieces) = (crate::hidstall::now_us(), sys::PIECES.load(Relaxed));
    while ON.load(Acquire) {
        crate::arch::sched::sleep_ms(1);
        let now = crate::hidstall::now_us();
        let (gone, n) = (now.saturating_sub(last), sys::PIECES.load(Relaxed));
        if AWAY_US.fetch_max(gone, Relaxed) < gone {
            let mut s = alloc::format!(" us={} pieces={}", gone, n - pieces);
            super::proc::snapshot().iter().filter(|i| i.is_live()).for_each(|i| i.call.say(&mut s));
            *super::fd::lk(&AWAY_IN) = s;
        }
        (last, pieces) = (crate::hidstall::now_us(), n);
    }
    GONE.store(true, Release);
}

/// The watcher's longest absence, in ms, over 3 s in which no program writes: what the core's other tasks cost by themselves.
fn idle() -> u64 {
    AWAY_US.store(0, Relaxed);
    ON.store(true, Release);
    GONE.store(false, Release);
    let cpu = crate::arch::percpu::this_cpu().cpu_index as usize;
    crate::arch::sched::spawn("write-watch", watch, 0, cpu, crate::arch::sched::PRIO_NORMAL);
    crate::arch::sched::sleep_ms(3000);
    ON.store(false, Release);
    while !GONE.load(Acquire) {
        crate::arch::sched::sleep_ms(1);
    }
    AWAY_US.swap(0, AcqRel).div_ceil(1000)
}

/// One run: did it end well, its ms, the watcher's longest absence and the longest write, in ms.
fn run(file: &str, whole: bool) -> (bool, u64, u64, u64) {
    sys::WRITE_WHOLE.store(whole, Release);
    sys::WRITE_MAX_US.store(0, Relaxed);
    AWAY_US.store(0, Relaxed);
    ON.store(true, Release);
    GONE.store(false, Release);
    let cpu = crate::arch::percpu::this_cpu().cpu_index as usize;
    crate::arch::sched::spawn("write-watch", watch, 0, cpu, crate::arch::sched::PRIO_NORMAL);
    let mut cap = String::new();
    #[cfg(feature = "witness")]
    super::spans::start();
    let t0 = crate::arch::ms();
    let r = run_path(HOG, &[HOG, "write", file], 300_000, false, &mut |l| cap.push_str(l));
    let ms = crate::arch::ms() - t0;
    #[cfg(feature = "witness")]
    super::spans::stop(if whole { "kept" } else { "given" });
    let (high, of) = super::cost::stack();
    serial_println!("[writeyield] whole={} kernel_stack_high={} of={} left={}", whole, high, of, of.saturating_sub(high));
    ON.store(false, Release);
    while !GONE.load(Acquire) {
        crate::arch::sched::sleep_ms(1);
    }
    sys::WRITE_WHOLE.store(false, Release);
    serial_println!("[writeyield] whole={} {} ms={} longest_piece_us={}", whole, cap.trim_end(), ms, sys::PIECE_MAX_US.swap(0, AcqRel));
    serial_println!("[writeyield] whole={} longest absence:{}", whole, core::mem::take(&mut *super::fd::lk(&AWAY_IN)));
    let ok = matches!(r, Ok(rep) if rep.pass && rep.exit == "0") && cap.starts_with("memhog ok write");
    (ok, ms, AWAY_US.swap(0, AcqRel).div_ceil(1000), sys::WRITE_MAX_US.load(Relaxed).div_ceil(1000))
}

pub fn selftest() {
    if sys::vfs(|mt| mt.stat(HOG)).is_err() {
        serial_println!(":: WRITEYIELD: -> SKIP reason=no-memhog ::");
        return;
    }
    if let Err(why) = super::selfbuild::fx_begin("WRITEYLD") {
        serial_println!(":: WRITEYIELD: -> SKIP reason={} ::", why);
        return;
    }
    let file = alloc::format!("{}big", super::selfbuild::fx_prefix());
    let before = idle();
    let now = run(&file, false);
    let was = run(&file, true);
    let idle_ms = before.max(idle());
    super::selfbuild::fx_end();
    let pass = now.0 && was.0 && now.2 <= BOUND_MS;
    serial_println!(
        ":: WRITEYIELD: mib=64 ms={} away_ms={} bound={} idle_away_ms={} call_ms={} whole_ms={} whole_call_ms={} -> {} ::",
        now.1, now.2, BOUND_MS, idle_ms, now.3, was.2, was.3, if pass { "PASS" } else { "FAIL" }
    );
}
