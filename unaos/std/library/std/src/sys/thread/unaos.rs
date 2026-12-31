//! UnaOS: this std starts no thread yet (`unsupported.rs` answers for that); sleeping and yielding
//! are the kernel's.
use unaos_abi::SYS_YIELD;

use crate::sys::pal::{call, sleep_ms};
use crate::sys::pipe::Link;
use crate::time::{Duration, Instant};

pub fn yield_now() {
    Link::pay_ends();
    // SAFETY: no pointers.
    unsafe { call(SYS_YIELD, 0, 0, 0, 0) };
}

/// Never shorter than `dur`: the clock is asked after each sleep. The sleeps are short while a
/// child has still to be told that its input ended.
pub fn sleep(dur: Duration) {
    let start = Instant::now();
    while let Some(left) = dur.checked_sub(start.elapsed()).filter(|d| !d.is_zero()) {
        let most = if Link::pay_ends() { u32::MAX as u128 } else { 2 };
        sleep_ms(left.as_nanos().div_ceil(1_000_000).min(most) as u64);
    }
}
