// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! The forward DCT and the quantiser. The transform is the Independent JPEG Group's islow (libjpeg 6b `jfdctint.c`,
//! `jpeg_fdct_islow`): 13-bit constants, 2 extra bits kept through the first pass, rounding descales; its output is 8
//! times the DCT of T.81 A.3.3, which the divisors carry.

const CONST_BITS: u32 = 13;
const PASS1_BITS: u32 = 2;
const FIX_0_298631336: i32 = 2446;
const FIX_0_390180644: i32 = 3196;
const FIX_0_541196100: i32 = 4433;
const FIX_0_765366865: i32 = 6270;
const FIX_0_899976223: i32 = 7373;
const FIX_1_175875602: i32 = 9633;
const FIX_1_501321110: i32 = 12299;
const FIX_1_847759065: i32 = 15137;
const FIX_1_961570560: i32 = 16069;
const FIX_2_053119869: i32 = 16819;
const FIX_2_562915447: i32 = 20995;
const FIX_3_072711026: i32 = 25172;

#[inline(always)]
fn descale(x: i32, n: u32) -> i32 {
    (x + (1 << (n - 1))) >> n
}

/// One line of eight. `first`: the row pass, whose results keep PASS1_BITS more.
#[inline(always)]
fn line(d: [i32; 8], first: bool) -> [i32; 8] {
    let (s0, s7, s1, s6) = (d[0] + d[7], d[0] - d[7], d[1] + d[6], d[1] - d[6]);
    let (s2, s5, s3, s4) = (d[2] + d[5], d[2] - d[5], d[3] + d[4], d[3] - d[4]);
    let (e0, e3, e1, e2) = (s0 + s3, s0 - s3, s1 + s2, s1 - s2);
    let n = if first { CONST_BITS - PASS1_BITS } else { CONST_BITS + PASS1_BITS };
    let dc = |v: i32| if first { v << PASS1_BITS } else { descale(v, PASS1_BITS) };
    let z = (e2 + e3) * FIX_0_541196100;
    let z5 = (s4 + s6 + s5 + s7) * FIX_1_175875602;
    let z1 = (s4 + s7) * -FIX_0_899976223;
    let z2 = (s5 + s6) * -FIX_2_562915447;
    let z3 = (s4 + s6) * -FIX_1_961570560 + z5;
    let z4 = (s5 + s7) * -FIX_0_390180644 + z5;
    [
        dc(e0 + e1),
        descale(s7 * FIX_1_501321110 + z1 + z4, n),
        descale(z + e3 * FIX_0_765366865, n),
        descale(s6 * FIX_3_072711026 + z2 + z3, n),
        dc(e0 - e1),
        descale(s5 * FIX_2_053119869 + z2 + z4, n),
        descale(z - e2 * FIX_1_847759065, n),
        descale(s4 * FIX_0_298631336 + z1 + z3, n),
    ]
}

/// What each coefficient is divided by, in zig-zag order: 8 times its quantiser.
pub(crate) type Divisors = [i32; 64];

pub(crate) fn divisors(q: &[u8; 64]) -> Divisors {
    core::array::from_fn(|z| q[crate::ZIGZAG[z] as usize] as i32 * 8)
}

/// A block of samples (level-shifted) to its quantised coefficients in zig-zag order, each rounded to the nearest.
pub(crate) fn forward(mut b: [i32; 64], q: &Divisors) -> [i16; 64] {
    for r in b.as_chunks_mut::<8>().0 {
        *r = line(*r, true);
    }
    for c in 0..8 {
        let col = line(core::array::from_fn(|r| b[r * 8 + c]), false);
        for (r, v) in col.into_iter().enumerate() {
            b[r * 8 + c] = v;
        }
    }
    core::array::from_fn(|z| {
        let (v, d) = (b[crate::ZIGZAG[z] as usize], q[z]);
        let m = (v.abs() + d / 2) / d;
        (if v < 0 { -m } else { m }) as i16
    })
}
