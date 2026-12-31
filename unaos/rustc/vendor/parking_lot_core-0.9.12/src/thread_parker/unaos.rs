// Copyright 2016 Amanieu d'Antras
//
// Licensed under the Apache License, Version 2.0, <LICENSE-APACHE or
// http://apache.org/licenses/LICENSE-2.0> or the MIT license <LICENSE-MIT or
// http://opensource.org/licenses/MIT>, at your option. This file may not be
// copied, modified, or distributed except according to those terms.

use core::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::Instant;
use unaos_abi::{EAGAIN, ETIMEDOUT, FUTEX_FOREVER};

const UNPARKED: u32 = 0;
const PARKED: u32 = 1;

// Helper type for putting a thread to sleep until some other thread wakes it up
pub struct ThreadParker {
    futex: AtomicU32,
}

impl super::ThreadParkerT for ThreadParker {
    type UnparkHandle = UnparkHandle;

    const IS_CHEAP_TO_CONSTRUCT: bool = true;

    #[inline]
    fn new() -> ThreadParker {
        ThreadParker {
            futex: AtomicU32::new(UNPARKED),
        }
    }

    #[inline]
    unsafe fn prepare_park(&self) {
        self.futex.store(PARKED, Ordering::Relaxed);
    }

    #[inline]
    unsafe fn timed_out(&self) -> bool {
        self.futex.load(Ordering::Relaxed) != UNPARKED
    }

    #[inline]
    unsafe fn park(&self) {
        while self.futex.load(Ordering::Acquire) != UNPARKED {
            self.futex_wait(FUTEX_FOREVER);
        }
    }

    #[inline]
    unsafe fn park_until(&self, timeout: Instant) -> bool {
        while self.futex.load(Ordering::Acquire) != UNPARKED {
            let now = Instant::now();
            if timeout <= now {
                return false;
            }
            // A time that is too long for the call is forever.
            let ns = u64::try_from((timeout - now).as_nanos()).unwrap_or(FUTEX_FOREVER);
            self.futex_wait(ns);
        }
        true
    }

    #[inline]
    unsafe fn unpark_lock(&self) -> UnparkHandle {
        // We don't need to lock anything, just clear the state
        self.futex.store(UNPARKED, Ordering::Release);

        UnparkHandle {
            futex: self.futex.as_ptr(),
        }
    }
}

impl ThreadParker {
    #[inline]
    fn futex_wait(&self, ns: u64) {
        // SAFETY: the word is this parker's and outlives the call.
        let r = unsafe { unaos_abi::futex_wait(self.futex.as_ptr(), PARKED, ns) };
        debug_assert!(r >= 0 || r == EAGAIN || r == ETIMEDOUT);
    }
}

pub struct UnparkHandle {
    futex: *mut u32,
}

impl super::UnparkHandleT for UnparkHandle {
    #[inline]
    unsafe fn unpark(self) {
        // The thread data may have been freed at this point, but it doesn't
        // matter: the kernel does not read the word here, it only looks for
        // threads that wait at this address.
        let r = unaos_abi::futex_wake(self.futex, 1);
        debug_assert!(r == 0 || r == 1);
    }
}

#[inline]
pub fn thread_yield() {
    thread::yield_now();
}
