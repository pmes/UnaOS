// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// STRIACUT (LEDGER SR10301): what the program's two threads share is behind this (ahead.rs, desk.rs).

use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, Ordering};

use crate::sys::{self, sleep_ms};

/// A value one thread at a time holds. The holder may sleep in a read, so a waiter does not spin for long.
pub struct Lock<T> {
    held: AtomicBool,
    v: UnsafeCell<T>,
}
// SAFETY: `v` is reached only through `with`, by the thread that set `held`.
unsafe impl<T: Send> Sync for Lock<T> {}

impl<T> Lock<T> {
    pub fn new(v: T) -> Lock<T> {
        Lock { held: AtomicBool::new(false), v: UnsafeCell::new(v) }
    }
    pub fn with<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        let mut n = 0u32;
        while self.held.swap(true, Ordering::Acquire) {
            n += 1;
            if n < 64 {
                core::hint::spin_loop();
            } else {
                sys::leave_if_ended(); // the holder died with it
                sleep_ms(1);
            }
        }
        let r = f(unsafe { &mut *self.v.get() });
        self.held.store(false, Ordering::Release);
        r
    }
}
