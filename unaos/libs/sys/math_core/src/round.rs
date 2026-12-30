// libm 0.2.16, src/math/generic/{floor,ceil,trunc,round}.rs (see LICENSE-libm.txt), written out for f32 and f64.
/* SPDX-License-Identifier: MIT
 * origin: musl src/math/floor.c, ceilf.c, trunc.c */

macro_rules! roundings {
    ($f:ty, $sig:expr, $bias:expr, $sat:expr, $floor:ident, $ceil:ident, $trunc:ident, $round:ident) => {
        /// The greatest integer not above `x`.
        pub fn $floor(x: $f) -> $f {
            let mut ix = x.to_bits();
            let e = (ix >> $sig) as i32 & $sat;
            let e = e - $bias;
            // No fractional part (an infinity and a NaN too).
            if e >= $sig {
                return x;
            }
            if e >= 0 {
                let m = ((1 << $sig) - 1) >> e;
                if ix & m == 0 {
                    return x;
                }
                if x.is_sign_negative() {
                    ix += m;
                }
                <$f>::from_bits(ix & !m)
            } else if x.is_sign_positive() {
                0.0
            } else if ix << 1 != 0 {
                -1.0
            } else {
                x
            }
        }

        /// The least integer not below `x`.
        pub fn $ceil(x: $f) -> $f {
            let mut ix = x.to_bits();
            let e = (ix >> $sig) as i32 & $sat;
            let e = e - $bias;
            if e >= $sig {
                return x;
            }
            if e >= 0 {
                let m = ((1 << $sig) - 1) >> e;
                if ix & m == 0 {
                    return x;
                }
                if x.is_sign_positive() {
                    ix += m;
                }
                <$f>::from_bits(ix & !m)
            } else if x.is_sign_negative() {
                -0.0
            } else if ix << 1 != 0 {
                1.0
            } else {
                x
            }
        }

        /// `x` without its fraction, its sign kept.
        pub fn $trunc(x: $f) -> $f {
            let ix = x.to_bits();
            let e = (ix >> $sig) as i32 & $sat;
            let e = e - $bias;
            if e >= $sig {
                return x;
            }
            // Below 1 the sign alone stays, else the bits above the point.
            let mask = if e < 0 { <$f>::to_bits(-0.0) } else { !(((1 << $sig) - 1) >> e) };
            <$f>::from_bits(ix & mask)
        }

        /// The nearest integer, a half away from zero.
        pub fn $round(x: $f) -> $f {
            // 0.5 less a quarter ulp of 1: the sum of the largest value below a half and this stays below 1.
            $trunc(x + (0.5 - 0.25 * <$f>::EPSILON).copysign(x))
        }
    };
}

roundings!(f64, 52, 1023, 0x7ff, floor, ceil, trunc, round);
roundings!(f32, 23, 127, 0xff, floorf, ceilf, truncf, roundf);
