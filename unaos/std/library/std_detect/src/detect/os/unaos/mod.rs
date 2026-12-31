//! Run-time feature detection for Aarch64 on UnaOS.
//!
//! The kernel gives Linux's two words of hardware capabilities, so Linux's table reads them.

mod auxvec;

#[path = "../linux/aarch64.rs"]
mod aarch64;
pub(crate) use self::aarch64::detect_features;
