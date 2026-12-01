//! The float rounding `core` does not give a `no_std` crate (floor/ceil/round/trunc), bit-exact with std's:
//! the host's layout numbers must not move when its engine moves into this crate. Methods carry std's names, so
//! the ported code reads unchanged; where std is in the crate graph its inherent methods take precedence and
//! compute the same values.

/// `copysign` on bits.
#[inline]
fn copysign(mag: f32, sign: f32) -> f32 {
    f32::from_bits((mag.to_bits() & 0x7fff_ffff) | (sign.to_bits() & 0x8000_0000))
}

/// Toward zero; |x| >= 2^23 (and NaN/inf) is already integral.
#[inline]
pub fn trunc(x: f32) -> f32 {
    if x.is_nan() || x.abs() >= 8_388_608.0 {
        return x;
    }
    copysign(x as i32 as f32, x)
}

#[inline]
pub fn floor(x: f32) -> f32 {
    let t = trunc(x);
    if t > x { t - 1.0 } else { t }
}

#[inline]
pub fn ceil(x: f32) -> f32 {
    let t = trunc(x);
    if t < x { t + 1.0 } else { t }
}

/// Half away from zero (std's `round`). `x - trunc(x)` is exact below 2^23.
#[inline]
pub fn round(x: f32) -> f32 {
    let t = trunc(x);
    if x.is_nan() || x.abs() >= 8_388_608.0 {
        return x;
    }
    let d = x - t;
    if d >= 0.5 {
        t + 1.0
    } else if d <= -0.5 {
        t - 1.0
    } else {
        t
    }
}

/// std's method names over the helpers above.
pub trait FloatExt {
    fn floor(self) -> f32;
    fn ceil(self) -> f32;
    fn round(self) -> f32;
    fn trunc(self) -> f32;
}

impl FloatExt for f32 {
    #[inline]
    fn floor(self) -> f32 {
        floor(self)
    }
    #[inline]
    fn ceil(self) -> f32 {
        ceil(self)
    }
    #[inline]
    fn round(self) -> f32 {
        round(self)
    }
    #[inline]
    fn trunc(self) -> f32 {
        trunc(self)
    }
}

// ---- KERNELRADIUSTWIN (LEDGER SR9679): sqrt with std's value (named tail block) ----
/// The correctly rounded square root (std's `f32::sqrt`, IEEE 754), for the box painter both rings share: a seed from
/// the exponent, Newton in f64, then the f32 neighbour test against exact squares of the rounding midpoints (an f32
/// midpoint has 25 significant bits, so its square is exact in f64, and no midpoint squares to an f32, so there is
/// no tie). NaN and negative inputs give NaN, +0 / -0 and +inf return themselves. `paint::sqrt` (Newton from a fixed
/// seed, 40 steps) is not this: it leaves the f32 result off below about 2^-80 and above about 2^80.
pub fn sqrt(x: f32) -> f32 {
    if x.is_nan() || x < 0.0 {
        return f32::NAN;
    }
    if x == 0.0 || x == f32::INFINITY {
        return x;
    }
    let xd = x as f64;
    let mut g = f64::from_bits((xd.to_bits() >> 1) + (0x3ff0_0000_0000_0000u64 >> 1));
    for _ in 0..6 {
        g = 0.5 * (g + xd / g);
    }
    let mut r = g as f32;
    let next = |v: f32, up: bool| f32::from_bits(if up { v.to_bits() + 1 } else { v.to_bits() - 1 });
    for _ in 0..2 {
        let lo = (r as f64 + next(r, false) as f64) * 0.5;
        let hi = (r as f64 + next(r, true) as f64) * 0.5;
        if xd < lo * lo {
            r = next(r, false);
        } else if xd > hi * hi {
            r = next(r, true);
        } else {
            break;
        }
    }
    r
}
