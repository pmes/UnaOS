use unaos_abi::{self as abi, ENOSYS, ETIMEDOUT, FUTEX_FOREVER};

use crate::sync::atomic::Atomic;
use crate::time::Duration;

/// An atomic for use as a futex that is at least 32-bits but may be larger
pub type Futex = Atomic<Primitive>;
/// Must be the underlying type of Futex
pub type Primitive = u32;

/// An atomic for use as a futex that is at least 8-bits but may be larger.
pub type SmallFutex = Atomic<SmallPrimitive>;
/// Must be the underlying type of SmallFutex
pub type SmallPrimitive = u32;

/// Waits for a `futex_wake` operation to wake us.
///
/// Returns directly if the futex doesn't hold the expected value.
///
/// Returns false on timeout, and true in all other cases.
pub fn futex_wait(futex: &Atomic<u32>, expected: u32, timeout: Option<Duration>) -> bool {
    // A time too long for the kernel's number is as good as none.
    let ns = timeout.and_then(|t| u64::try_from(t.as_nanos()).ok()).unwrap_or(FUTEX_FOREVER);
    // SAFETY: the word is there for as long as `futex` is borrowed.
    match unsafe { abi::futex_wait(futex.as_ptr(), expected, ns) } {
        ETIMEDOUT => false,
        // A kernel without the call starts no threads for std either, so nobody can wake this one.
        // Sleep, so that a timeout is still one and a wait without does not take all the time there
        // is.
        ENOSYS => {
            let ms = ns.div_ceil(1_000_000);
            abi::sleep_ms(ms.min(100));
            ms > 100
        }
        _ => true,
    }
}

/// Wakes up one thread that's blocked on `futex_wait` on this futex.
///
/// Returns true if this actually woke up such a thread,
/// or false if no thread was waiting on this futex.
pub fn futex_wake(futex: &Atomic<u32>) -> bool {
    abi::futex_wake(futex.as_ptr(), 1) > 0
}

/// Wakes up all threads that are waiting on `futex_wait` on this futex.
pub fn futex_wake_all(futex: &Atomic<u32>) {
    abi::futex_wake(futex.as_ptr(), u64::MAX);
}
