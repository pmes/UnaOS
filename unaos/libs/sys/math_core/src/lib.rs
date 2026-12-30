//! MATHCORE (LEDGER SR2197): the one float math of the `no_std` cores (MATH-ONE, SR362), with nothing behind it.
//!
//! These are the routines of the `libm` crate, version 0.2.16, and give its bits: the same IEEE operations in the same
//! order, under the same names, one file here for each file there. The crate itself has a build script, so every kernel
//! build linked and ran a host program for it; this has none, and no dependency. What was left out, and why no bit can
//! change by it: `force_eval!`, which raises an exception flag nobody reads and gives no value; `select_implementation!`,
//! which picks a processor's own instruction only under libm's `arch` feature, which this tree never asked for;
//! unchecked indexing, here checked. `core::f64::math` has `sqrt` and the roundings only, behind an unstable feature.
//!
//! No operation here is a fused multiply-add: libm's code asks for none in these files, and rustc never makes one of
//! `a * b + c` by itself. So the bits do not depend on the target. A NaN is the exception, there and here: the hardware
//! or the soft-float library picks its sign, and of the two NaNs of `atan2(NaN, NaN)` the compiler picks which is kept
//! (libm's own answer changes with the optimisation level; `pow`, `powf` and `hypot` were measured and do not).
//!
//! `tests/against_libm.rs` compares every function with the crate, bit for bit.
//!
//! LICENCE: libm's MIT text and its notices for musl and FreeBSD are in `LICENSE-libm.txt`; each file keeps its own.
//! CHARTER: Kernel — shared-core

#![no_std]
#![forbid(unsafe_code)]
// libm's sources, kept as they are so that a file can be compared with its original.
#![allow(clippy::all, non_snake_case, unused_parens)]

mod acos;
mod atan;
mod atan2;
mod cbrtf;
mod cos;
mod cosf;
mod exp;
mod exp2;
mod exp2f;
mod expf;
mod hypot;
mod k_cos;
mod k_cosf;
mod k_sin;
mod k_sinf;
mod k_tan;
mod log;
mod log10;
mod log2;
mod log2f;
mod pow;
mod powf;
mod rem_pio2;
mod rem_pio2_large;
mod rem_pio2f;
mod round;
mod scalbn;
mod sin;
mod sincos;
mod sinf;
mod sqrt;
mod tan;

pub use acos::acos;
pub use atan::atan;
pub use atan2::atan2;
pub use cbrtf::cbrtf;
pub use cos::cos;
pub use cosf::cosf;
pub use exp::exp;
pub use exp2::exp2;
pub use exp2f::exp2f;
pub use expf::expf;
pub use hypot::hypot;
pub use log::log;
pub use log2::log2;
pub use log2f::log2f;
pub use log10::log10;
pub use pow::pow;
pub use powf::powf;
pub use round::{ceil, ceilf, floor, floorf, round, roundf, trunc};
pub use sin::sin;
pub use sincos::sincos;
pub use sinf::sinf;
pub use sqrt::{sqrt, sqrtf};
pub use tan::tan;

use k_cos::k_cos;
use k_cosf::k_cosf;
use k_sin::k_sin;
use k_sinf::k_sinf;
use k_tan::k_tan;
use rem_pio2::rem_pio2;
use rem_pio2_large::rem_pio2_large;
use rem_pio2f::rem_pio2f;
use scalbn::{scalbn, scalbnf};

/// |x|: the sign bit cleared, a NaN's too.
#[inline]
pub fn fabs(x: f64) -> f64 {
    x.abs()
}

/// |x|: the sign bit cleared, a NaN's too.
#[inline]
pub fn fabsf(x: f32) -> f32 {
    x.abs()
}

// libm 0.2.16, src/math/mod.rs: the halves of an f64.
#[inline]
fn get_high_word(x: f64) -> u32 {
    (x.to_bits() >> 32) as u32
}
#[inline]
fn with_set_high_word(f: f64, hi: u32) -> f64 {
    f64::from_bits(f.to_bits() & 0x00000000_ffffffff | (hi as u64) << 32)
}
#[inline]
fn with_set_low_word(f: f64, lo: u32) -> f64 {
    f64::from_bits(f.to_bits() & 0xffffffff_00000000 | lo as u64)
}
