// libm 0.2.16, src/math/generic/sqrt.rs (see LICENSE-libm.txt), written out for f32 and f64: its integer steps alone. The
// last step there adds a tiny value to raise the inexact flag; that never changes a result rounded to nearest, and goes.
/* SPDX-License-Identifier: MIT */
/* origin: musl src/math/sqrt.c. Ported to generic Rust algorithm in 2025, TG. */

//! Generic square root algorithm.
//!
//! This routine operates around `m_u2`, a U.2 (fixed point with two integral bits) mantissa
//! within the range [1, 4). A table lookup provides an initial estimate, then goldschmidt
//! iterations at various widths are used to approach the real values.
//!
//! For the iterations, `r` is a U0 number that approaches `1/sqrt(m_u2)`, and `s` is a U2 number
//! that approaches `sqrt(m_u2)`. Recall that m_u2 ∈ [1, 4).
//!
//! With Newton-Raphson iterations, this would be:
//!
//! - `w = r * r           w ~ 1 / m`
//! - `u = 3 - m * w       u ~ 3 - m * w = 3 - m / m = 2`
//! - `r = r * u / 2       r ~ r`
//!
//! (Note that the righthand column does not show anything analytically meaningful (i.e. r ~ r),
//! since the value of performing one iteration is in reducing the error representable by `~`).
//!
//! Instead of Newton-Raphson iterations, Goldschmidt iterations are used to calculate
//! `s = m * r`:
//!
//! - `s = m * r           s ~ m / sqrt(m)`
//! - `u = 3 - s * r       u ~ 3 - (m / sqrt(m)) * (1 / sqrt(m)) = 3 - m / m = 2`
//! - `r = r * u / 2       r ~ r`
//! - `s = s * u / 2       s ~ s`
//!
//! The above is precise because it uses the original value `m`. There is also a faster version
//! that performs fewer steps but does not use `m`:
//!
//! - `u = 3 - s * r       u ~ 3 - 1`
//! - `r = r * u / 2       r ~ r`
//! - `s = s * u / 2       s ~ s`
//!
//! Rounding errors accumulate faster with the second version, so it is only used for subsequent
//! iterations within the same width integer. The first version is always used for the first
//! iteration at a new width in order to avoid this accumulation.
//!
//! Goldschmidt has the advantage over Newton-Raphson that `sqrt(x)` and `1/sqrt(x)` are
//! computed at the same time, i.e. there is no need to calculate `1/sqrt(x)` and invert it.

const fn mulh32(a: u32, b: u32) -> u32 {
    ((a as u64 * b as u64) >> 32) as u32
}
const fn mulh64(a: u64, b: u64) -> u64 {
    ((a as u128 * b as u128) >> 64) as u64
}

/// The square root, correctly rounded. A negative number and a NaN give NaN.
pub fn sqrt(x: f64) -> f64 {
    let mut ix = x.to_bits();
    let mut top = (ix >> 52) as u32;
    if top.wrapping_sub(1) >= 0x7ff - 1 {
        // +-0 and +inf are their own roots.
        if ix << 1 == 0 || ix == 0x7ff0_0000_0000_0000 {
            return x;
        }
        if ix > 0x7ff0_0000_0000_0000 {
            return f64::NAN;
        }
        // A subnormal: scale it by 2^52.
        ix = (x * f64::from_bits((52 + 1023) << 52)).to_bits();
        top = ((ix >> 52) as u32 & 0x7ff).wrapping_sub(52);
    }

    // x = 4^e * m, m in [1, 4) as U2.62.
    let mut m_u2 = (ix | 1 << 52) << 11;
    if top & 1 != 0 {
        m_u2 >>= 1;
    }
    let e = top.wrapping_add(0x7ff >> 1) >> 1;

    // Two steps at 32 bits from the table's guess at 1 / sqrt(m) ...
    let i = (ix >> 46) as usize & 0b111_1111;
    let (mut r, mut s) = ((RSQRT_TAB[i] as u32) << 16, (m_u2 >> 32) as u32);
    let mut u = r;
    let mut n = 0;
    while n < 2 {
        s = mulh32(s, u);
        if n > 0 {
            s <<= 1;
        }
        u = (3u32 << 30).wrapping_sub(mulh32(s, r));
        r = mulh32(r, u) << 1;
        n += 1;
    }
    // ... and two at 64, of which only the root is kept.
    let r = (r as u64) << 32;
    let s = mulh64(m_u2, r);
    let u = (3u64 << 62).wrapping_sub(mulh64(s, r));
    let s = mulh64(s, u);

    // s < sqrt(m) < s + a little over an ulp: compare squares to choose.
    let mut m = s >> 9;
    let d0 = (m_u2 << 42).wrapping_sub(m.wrapping_mul(m));
    let d1 = m.wrapping_sub(d0);
    m += d1 >> 63;
    f64::from_bits(m & 0x000f_ffff_ffff_ffff | (e as u64) << 52)
}

/// The square root, correctly rounded. A negative number and a NaN give NaN.
pub fn sqrtf(x: f32) -> f32 {
    let mut ix = x.to_bits();
    if ix.wrapping_sub(1 << 23) >= 0x7f80_0000 - (1 << 23) {
        if ix << 1 == 0 || ix == 0x7f80_0000 {
            return x;
        }
        if ix > 0x7f80_0000 {
            return f32::NAN;
        }
        // A subnormal: scale it by 2^23.
        ix = (x * f32::from_bits((23 + 127) << 23)).to_bits().wrapping_sub(23 << 23);
    }

    let even = ix & 1 << 23 != 0;
    let e = (ix >> 1).wrapping_add((0x7f80_0000 ^ 0x4000_0000) >> 1) & 0x7f80_0000;
    let m_u2 = if even { ix << 7 & !(1 << 31) } else { ix << 8 | 1 << 31 };

    let i = (ix >> 17) as usize & 0b111_1111;
    let (mut r, mut s) = ((RSQRT_TAB[i] as u32) << 16, m_u2);
    let mut u = r;
    let mut n = 0;
    while n < 3 {
        s = mulh32(s, u);
        if n == 1 {
            s <<= 1;
        }
        u = (3u32 << 30).wrapping_sub(mulh32(s, r));
        r = mulh32(r, u) << 1;
        n += 1;
    }

    let mut m = s >> 6;
    let d0 = (m_u2 << 16).wrapping_sub(m.wrapping_mul(m));
    let d1 = m.wrapping_sub(d0);
    m += d1 >> 31;
    f32::from_bits(m & 0x007f_ffff | e)
}

/// `1 / sqrt(x)` as U0.16, by the exponent's lowest bit and the six highest of the significand.
#[rustfmt::skip]
static RSQRT_TAB: [u16; 128] = [
    0xb451, 0xb2f0, 0xb196, 0xb044, 0xaef9, 0xadb6, 0xac79, 0xab43,
    0xaa14, 0xa8eb, 0xa7c8, 0xa6aa, 0xa592, 0xa480, 0xa373, 0xa26b,
    0xa168, 0xa06a, 0x9f70, 0x9e7b, 0x9d8a, 0x9c9d, 0x9bb5, 0x9ad1,
    0x99f0, 0x9913, 0x983a, 0x9765, 0x9693, 0x95c4, 0x94f8, 0x9430,
    0x936b, 0x92a9, 0x91ea, 0x912e, 0x9075, 0x8fbe, 0x8f0a, 0x8e59,
    0x8daa, 0x8cfe, 0x8c54, 0x8bac, 0x8b07, 0x8a64, 0x89c4, 0x8925,
    0x8889, 0x87ee, 0x8756, 0x86c0, 0x862b, 0x8599, 0x8508, 0x8479,
    0x83ec, 0x8361, 0x82d8, 0x8250, 0x81c9, 0x8145, 0x80c2, 0x8040,
    0xff02, 0xfd0e, 0xfb25, 0xf947, 0xf773, 0xf5aa, 0xf3ea, 0xf234,
    0xf087, 0xeee3, 0xed47, 0xebb3, 0xea27, 0xe8a3, 0xe727, 0xe5b2,
    0xe443, 0xe2dc, 0xe17a, 0xe020, 0xdecb, 0xdd7d, 0xdc34, 0xdaf1,
    0xd9b3, 0xd87b, 0xd748, 0xd61a, 0xd4f1, 0xd3cd, 0xd2ad, 0xd192,
    0xd07b, 0xcf69, 0xce5b, 0xcd51, 0xcc4a, 0xcb48, 0xca4a, 0xc94f,
    0xc858, 0xc764, 0xc674, 0xc587, 0xc49d, 0xc3b7, 0xc2d4, 0xc1f4,
    0xc116, 0xc03c, 0xbf65, 0xbe90, 0xbdbe, 0xbcef, 0xbc23, 0xbb59,
    0xba91, 0xb9cc, 0xb90a, 0xb84a, 0xb78c, 0xb6d0, 0xb617, 0xb560,
];
