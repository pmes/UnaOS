// libm 0.2.16, src/math/generic/scalbn.rs (see LICENSE-libm.txt), written out for f32 and f64.

macro_rules! scalbn {
    ($name:ident, $f:ty, $int:ty, $sig:expr, $bias:expr) => {
        /// `x * 2^n`, rounded once.
        pub(crate) fn $name(mut x: $f, mut n: i32) -> $f {
            const SIG_TOTAL: i32 = $sig + 1;
            const EXP_MAX: i32 = $bias;
            const EXP_MIN: i32 = -($bias - 1);
            // 2^e for a biased exponent.
            let pow2 = |biased: i32| <$f>::from_bits((biased as $int) << $sig);

            // Where 2^n is out of range but the result is not, scale in steps.
            if n > EXP_MAX {
                let f_exp_max = pow2($bias << 1);
                x *= f_exp_max;
                n -= EXP_MAX;
                if n > EXP_MAX {
                    x *= f_exp_max;
                    n -= EXP_MAX;
                    if n > EXP_MAX {
                        n = EXP_MAX;
                    }
                }
            } else if n < EXP_MIN {
                let mul = pow2(1) * pow2(SIG_TOTAL + $bias);
                let add = -EXP_MIN - SIG_TOTAL;
                x *= mul;
                n += add;
                if n < EXP_MIN {
                    x *= mul;
                    n += add;
                    if n < EXP_MIN {
                        n = EXP_MIN;
                    }
                }
            }
            x * pow2($bias + n)
        }
    };
}

scalbn!(scalbn, f64, u64, 52, 1023);
scalbn!(scalbnf, f32, u32, 23, 127);
