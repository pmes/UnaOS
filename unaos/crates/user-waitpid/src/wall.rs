// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SYS_WALL_TIME: `bg /apps/WAITPID.ELF walltime`, typed before the clock is set, then `date -s` within a minute. One program asks
//! the whole time. A clock that was set already leaves `unset` out, and nobody setting it the rest: then the run is not whole.
//! `:: WALLTIME: refused=<ok|FAIL> unset=<ok|FAIL|was-set> set=<ok|FAIL|nobody-did> runs=<ok|FAIL|-> step_ns=<n> secs=<n> -> PASS|FAIL|NOT WHOLE ::`

use super::{exit, nap, now, sys, Line};
use una_abi::*;

const NS: u64 = 1_000_000_000;

fn ask() -> WallTime {
    let mut t = WallTime { secs: u64::MAX, nanos: u32::MAX, flags: u32::MAX };
    let rc = sys(SYS_WALL_TIME, &raw mut t as u64, WALL_TIME_LEN as u64, 0, 0);
    // SAFETY: `t` is a live local; read as the kernel left it.
    let t = unsafe { core::ptr::read_volatile(&t) };
    if rc == 0 { t } else { WallTime { secs: 0, nanos: u32::MAX, flags: u32::MAX } }
}
fn ns(t: WallTime) -> u64 {
    t.secs.wrapping_mul(NS).wrapping_add(t.nanos as u64)
}
fn sound(t: WallTime, flags: u32) -> bool {
    t.flags == flags && (t.nanos as u64) < NS
}
/// The time since the start, asked just before and just after.
fn is_uptime() -> bool {
    let (a, t, b) = (now(), ask(), now());
    sound(t, WALL_NOT_SET) && (a..=b).contains(&ns(t)) && sys(SYS_TIME, 0, 0, 0, 0) == EAGAIN
}
/// It is SYS_TIME's second, and goes on as the time since the start does.
fn runs() -> bool {
    let (a, u) = (ask(), now());
    nap(1_500);
    let (b, v, old) = (ask(), now(), sys(SYS_TIME, 0, 0, 0, 0));
    let went = ns(b).wrapping_sub(ns(a));
    sound(a, 0) && sound(b, 0) && went.abs_diff(v - u) < 20_000_000 && (b.secs as i64..=b.secs as i64 + 1).contains(&old)
}
/// The smallest step there was between two answers.
fn step() -> u64 {
    let mut least = u64::MAX;
    let mut last = ns(ask());
    for _ in 0..2_000 {
        let t = ns(ask());
        if t > last {
            least = least.min(t - last);
        }
        last = t;
    }
    least
}

pub fn legs() -> ! {
    let mut b = [0u8; 24];
    let p = b.as_mut_ptr() as u64;
    let len = |n| sys(SYS_WALL_TIME, p, n, 0, 0) == EINVAL;
    let refused = len(0) && len(15) && len(17) && len(24) && sys(SYS_WALL_TIME, 8, WALL_TIME_LEN as u64, 0, 0) == EFAULT && b == [0; 24];
    let word = |ok: bool| -> &[u8] { if ok { b"ok" } else { b"FAIL" } };
    let unset: &[u8] = if ask().flags == 0 { b"was-set" } else { word(is_uptime()) };
    if unset != b"was-set" {
        Line::new().put(b"[walltime] the clock is not set: set it within a minute").flush();
        let end = now() + 60 * NS;
        while ask().flags != 0 && now() < end {
            nap(50);
        }
    }
    let t = ask();
    let (set, run): (&[u8], &[u8]) = if t.flags == WALL_NOT_SET { (b"nobody-did", b"-") } else { (word(sound(t, 0)), word(runs())) };
    let parts = [word(refused), unset, set, run];
    let verdict: &[u8] = if parts.contains(&&b"FAIL"[..]) { b"FAIL" } else if parts.iter().all(|&p| p == b"ok") { b"PASS" } else { b"NOT WHOLE" };
    let mut l = Line::new();
    for (name, part) in [&b":: WALLTIME: refused="[..], b" unset=", b" set=", b" runs="].into_iter().zip(parts) {
        l.put(name).put(part);
    }
    l.put(b" step_ns=").dec(step() as i64).put(b" secs=").dec(t.secs as i64).put(b" -> ").put(verdict).put(b" ::").flush();
    exit((verdict != b"PASS") as u64)
}
