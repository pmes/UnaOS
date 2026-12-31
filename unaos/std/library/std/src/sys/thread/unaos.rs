// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! UnaOS: this std starts no thread yet (`unsupported.rs` answers for that); sleeping and yielding
//! are the kernel's.
use unaos_abi::SYS_YIELD;

use crate::sys::pal::{call, sleep_ms};
use crate::time::{Duration, Instant};

pub fn yield_now() {
    // SAFETY: no pointers.
    unsafe { call(SYS_YIELD, 0, 0, 0, 0) };
}

/// Never shorter than `dur`: the clock is asked after each sleep.
pub fn sleep(dur: Duration) {
    let start = Instant::now();
    while let Some(left) = dur.checked_sub(start.elapsed()).filter(|d| !d.is_zero()) {
        sleep_ms(left.as_nanos().div_ceil(1_000_000).min(u32::MAX as u128) as u64);
    }
}
