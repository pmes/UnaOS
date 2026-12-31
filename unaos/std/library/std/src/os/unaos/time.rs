//! UnaOS-specific additions to the [`std::time`] module.
//!
//! [`std::time`]: crate::time
#![stable(feature = "rust1", since = "1.0.0")]

/// Whether the machine's clock was set since the machine started.
///
/// A machine without a battery for its clock does not know the time until the network or a person
/// tells it. Until then [`SystemTime::now`] begins with 1970 at the machine's start and runs on.
/// When the clock is set, it jumps to the true time, once.
///
/// [`SystemTime::now`]: crate::time::SystemTime::now
#[stable(feature = "rust1", since = "1.0.0")]
pub fn wall_clock_is_set() -> bool {
    crate::sys::time::SystemTime::wall_clock().1
}
