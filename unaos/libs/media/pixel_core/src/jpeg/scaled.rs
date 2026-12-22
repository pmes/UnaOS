// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! JPEG-DCT-SCALE (LEDGER SR1489): a JPEG reconstructed at 1/2, 1/4 or 1/8 of its size, for a picture smaller than the
//! file (a thumbnail): the IDCT makes fewer samples a block instead of making them all and throwing most away.
//!
//! The reduced inverse DCTs are the Independent JPEG Group's (libjpeg 6b `jidctred.c`: `jpeg_idct_4x4`,
//! `jpeg_idct_2x2`, `jpeg_idct_1x1`), as the full decode's islow is theirs: integer, 13-bit constants, 2 extra bits
//! through pass 1, rounding descales, the same +128 and clamp. Measured against the full decode (docs/dev/evidence/
//! wave36-seat/jpegdctscale): each component's plane is within 4 (4x4), 1 (2x2) and 1 (1x1) of the box average of its
//! own full-size plane, and the 1x1 IS the 8x8 block's mean (exactly, clamped).
//!
//! Each component is made at `k` samples a block side so it lands at the OUTPUT's resolution: 4:2:0 at 1/2 makes its
//! chroma with the full 8x8 (no upsampling at all), at 1/4 with the 4x4, at 1/8 with the 2x2; where the axes differ
//! (4:2:2, 4:4:0) the smaller `k` is made and the other axis repeats its samples. No fancy upsampling here: the output
//! is each component's own samples, converted by the full decode's ONE `convert`. Where an axis needs fewer samples
//! than the other (4:2:2, 4:4:0) the IDCT makes the larger and that axis is box-averaged down (exact, not repeated);
//! a block the picture's edge cuts is made by the full islow and averaged over its real samples only.

use alloc::vec::Vec;

use super::{CONST_BITS, Component, Frame, PASS1_BITS, W, convert, descale, idct_islow, w};
use crate::{Error, Image};

const FIX_0_211164243: i32 = 1730;
const FIX_0_509795579: i32 = 4176;
const FIX_0_601344887: i32 = 4926;
const FIX_0_720959822: i32 = 5906;
const FIX_0_765366865: i32 = 6270;
const FIX_0_850430095: i32 = 6967;
const FIX_0_899976223: i32 = 7373;
const FIX_1_061594337: i32 = 8697;
const FIX_1_272758580: i32 = 10426;
const FIX_1_451774981: i32 = 11893;
const FIX_1_847759065: i32 = 15137;
const FIX_2_172734803: i32 = 17799;
const FIX_2_562915447: i32 = 20995;
const FIX_3_624509785: i32 = 29692;

/// The reduced IDCTs' constants by name and value, for the test that derives them from cosines.
#[cfg(test)]
const CONSTANTS: [(f64, i32); 14] = [
    (0.211164243, FIX_0_211164243),
    (0.509795579, FIX_0_509795579),
    (0.601344887, FIX_0_601344887),
    (0.720959822, FIX_0_720959822),
    (0.765366865, FIX_0_765366865),
    (0.850430095, FIX_0_850430095),
    (0.899976223, FIX_0_899976223),
    (1.061594337, FIX_1_061594337),
    (1.272758580, FIX_1_272758580),
    (1.451774981, FIX_1_451774981),
    (1.847759065, FIX_1_847759065),
    (2.172734803, FIX_2_172734803),
    (2.562915447, FIX_2_562915447),
    (3.624509785, FIX_3_624509785),
];

#[inline]
fn clamp(v: i32) -> u8 {
    v.wrapping_add(128).clamp(0, 255) as u8
}

/// `jpeg_idct_4x4`: an 8x8 block's coefficients (natural order, row 4 and column 4 unused) to 4x4 samples.
pub(super) fn idct_4x4(coef: &[i16; 64], q: &[u16; 64], out: &mut [u8], stride: usize) {
    let mut ws = [0i32; 32];
    let dq = |i: usize| w(coef[i] as i32 * q[i] as i32);
    let odd = |z1: W, z2: W, z3: W, z4: W| -> (W, W) {
        (
            z1 * w(-FIX_0_211164243) + z2 * w(FIX_1_451774981) + z3 * w(-FIX_2_172734803) + z4 * w(FIX_1_061594337),
            z1 * w(-FIX_0_509795579) + z2 * w(-FIX_0_601344887) + z3 * w(FIX_0_899976223) + z4 * w(FIX_2_562915447),
        )
    };
    for col in 0..8 {
        if col == 4 {
            continue;
        }
        if [1, 2, 3, 5, 6, 7].iter().all(|&r| coef[r * 8 + col] == 0) {
            let dc = (dq(col) << PASS1_BITS as usize).0;
            for r in 0..4 {
                ws[r * 8 + col] = dc;
            }
            continue;
        }
        let tmp0 = dq(col) << (CONST_BITS + 1) as usize;
        let tmp2 = dq(2 * 8 + col) * w(FIX_1_847759065) + dq(6 * 8 + col) * w(-FIX_0_765366865);
        let (tmp10, tmp12) = (tmp0 + tmp2, tmp0 - tmp2);
        let (t0, t2) = odd(dq(7 * 8 + col), dq(5 * 8 + col), dq(3 * 8 + col), dq(8 + col));
        let n = CONST_BITS - PASS1_BITS + 1;
        ws[col] = descale((tmp10 + t2).0, n);
        ws[3 * 8 + col] = descale((tmp10 - t2).0, n);
        ws[8 + col] = descale((tmp12 + t0).0, n);
        ws[2 * 8 + col] = descale((tmp12 - t0).0, n);
    }
    for row in 0..4 {
        let wr = &ws[row * 8..row * 8 + 8];
        let o = &mut out[row * stride..row * stride + 4];
        if [1, 2, 3, 5, 6, 7].iter().all(|&i| wr[i] == 0) {
            o.fill(clamp(descale(wr[0], PASS1_BITS + 3)));
            continue;
        }
        let tmp0 = w(wr[0]) << (CONST_BITS + 1) as usize;
        let tmp2 = w(wr[2]) * w(FIX_1_847759065) + w(wr[6]) * w(-FIX_0_765366865);
        let (tmp10, tmp12) = (tmp0 + tmp2, tmp0 - tmp2);
        let (t0, t2) = odd(w(wr[7]), w(wr[5]), w(wr[3]), w(wr[1]));
        let n = CONST_BITS + PASS1_BITS + 3 + 1;
        o[0] = clamp(descale((tmp10 + t2).0, n));
        o[3] = clamp(descale((tmp10 - t2).0, n));
        o[1] = clamp(descale((tmp12 + t0).0, n));
        o[2] = clamp(descale((tmp12 - t0).0, n));
    }
}

/// `jpeg_idct_2x2`: rows and columns 0, 1, 3, 5, 7 to 2x2 samples.
pub(super) fn idct_2x2(coef: &[i16; 64], q: &[u16; 64], out: &mut [u8], stride: usize) {
    let mut ws = [0i32; 16];
    let dq = |i: usize| w(coef[i] as i32 * q[i] as i32);
    let odd = |z7: W, z5: W, z3: W, z1: W| -> W { z7 * w(-FIX_0_720959822) + z5 * w(FIX_0_850430095) + z3 * w(-FIX_1_272758580) + z1 * w(FIX_3_624509785) };
    for col in [0usize, 1, 3, 5, 7] {
        if [1, 3, 5, 7].iter().all(|&r| coef[r * 8 + col] == 0) {
            let dc = (dq(col) << PASS1_BITS as usize).0;
            ws[col] = dc;
            ws[8 + col] = dc;
            continue;
        }
        let tmp10 = dq(col) << (CONST_BITS + 2) as usize;
        let t0 = odd(dq(7 * 8 + col), dq(5 * 8 + col), dq(3 * 8 + col), dq(8 + col));
        let n = CONST_BITS - PASS1_BITS + 2;
        ws[col] = descale((tmp10 + t0).0, n);
        ws[8 + col] = descale((tmp10 - t0).0, n);
    }
    for row in 0..2 {
        let wr = &ws[row * 8..row * 8 + 8];
        let tmp10 = w(wr[0]) << (CONST_BITS + 2) as usize;
        let t0 = odd(w(wr[7]), w(wr[5]), w(wr[3]), w(wr[1]));
        let n = CONST_BITS + PASS1_BITS + 3 + 2;
        out[row * stride] = clamp(descale((tmp10 + t0).0, n));
        out[row * stride + 1] = clamp(descale((tmp10 - t0).0, n));
    }
}

/// `jpeg_idct_1x1`: the block's mean, (DC x q) / 8, rounded.
pub(super) fn idct_1x1(coef: &[i16; 64], q: &[u16; 64], out: &mut [u8], _stride: usize) {
    out[0] = clamp(descale(coef[0] as i32 * q[0] as i32, 3));
}

/// Samples a block side each axis of component `(h, v)` needs so it lands at 1/`scale` of the picture: the largest of
/// 8, 4, 2, 1 not above `8 * (max / own) / scale`. The IDCT makes the larger of the two; the other axis is averaged.
pub(super) fn samples_per_block(h: usize, v: usize, hmax: usize, vmax: usize, scale: usize) -> (usize, usize) {
    let need = |own: usize, max: usize| {
        let n = ((8 * max) / (own * scale).max(1)).max(1);
        [8, 4, 2, 1].into_iter().find(|&k| k <= n).unwrap_or(1)
    };
    (need(h, hmax), need(v, vmax))
}

/// The natural indices a `k`-sample IDCT reads (empty: all 64).
pub(super) fn kept(k: usize) -> Vec<u8> {
    let axis: &[u8] = match k {
        1 => &[0],
        2 => &[0, 1, 3, 5, 7],
        4 => &[0, 1, 2, 3, 5, 6, 7],
        _ => return Vec::new(),
    };
    axis.iter().flat_map(|&r| axis.iter().map(move |&c| r * 8 + c)).collect()
}

/// What `kept(2)` lists, as the constant the inner loops index by (no bounds check, no list to walk).
const KEPT2: [usize; 25] = [0, 1, 3, 5, 7, 8, 9, 11, 13, 15, 24, 25, 27, 29, 31, 40, 41, 43, 45, 47, 56, 57, 59, 61, 63];

/// A block's `kept(2)` coefficients into its place in the store.
#[inline]
pub(super) fn gather(blk: &[i16; 64], out: &mut [i16]) {
    let out: &mut [i16; 25] = out.try_into().expect("25 a block");
    for j in 0..25 {
        out[j] = blk[KEPT2[j]];
    }
}

/// One component's plane at `c.kxy` samples a block (padded to whole blocks). The IDCT makes `c.k` a side; an axis
/// that needs fewer is box-averaged down. A block the picture's edge cuts (its last block row or column) is made by
/// the full islow and each sample is the mean of the REAL samples it covers, so the edge is never averaged with the
/// encoder's padding (the box average of the full decode, exactly).
fn plane(c: &Component, q: &[u16; 64]) -> Result<Vec<u8>, Error> {
    let k = c.k;
    let (kx, ky) = c.kxy;
    let (rx, ry) = (k / kx, k / ky);
    let stride = c.pbw * kx;
    let mut out = crate::zeroed(stride * c.pbh * ky)?;
    let per = if c.keep.is_empty() { 64 } else { c.keep.len() };
    let whole = c.keep.is_empty() || !c.edge.is_empty(); // a draft has only the means
    let (edge_x, edge_y) = (whole && c.cw % 8 != 0, whole && c.ch % 8 != 0);
    let mut blk = [0i16; 64];
    let mut tmp = [0u8; 64];
    for by in 0..c.bh {
        // THUMB-FIRST-SCREEN (SR1616): a row of whole blocks at one sample each is its DCs (`idct_1x1`).
        let mut from = 0;
        if (k, per) == (1, 1) && !(edge_y && by == c.bh - 1) {
            from = c.bw - edge_x as usize;
            let dcs = &c.coefs[by * c.pbw..by * c.pbw + from];
            for (o, &dc) in out[by * stride..by * stride + from].iter_mut().zip(dcs) {
                *o = clamp(descale(dc as i32 * q[0] as i32, 3));
            }
        }
        for bx in from..c.bw {
            let off = (by * c.pbw + bx) * per;
            if c.keep.is_empty() {
                blk.copy_from_slice(&c.coefs[off..off + 64]);
            } else {
                blk = [0; 64];
                if let (2, Ok(kept)) = (k, <&[i16; 25]>::try_from(&c.coefs[off..off + per])) {
                    for j in 0..25 {
                        blk[KEPT2[j]] = kept[j];
                    }
                } else {
                for (j, &n) in c.keep.iter().enumerate() {
                    blk[n as usize] = c.coefs[off + j];
                }
                }
            }
            let o = by * ky * stride + bx * kx;
            let cut = (edge_x && bx == c.bw - 1) || (edge_y && by == c.bh - 1);
            if cut {
                // The full block (a compact store kept it whole in `edge`), then each output sample the mean of the
                // real samples its region holds.
                if let (false, Some(e)) = (c.keep.is_empty(), c.edge_slot(bx, by)) {
                    blk.copy_from_slice(&c.edge[e * 64..e * 64 + 64]);
                }
                idct_islow(&blk, q, &mut tmp, 8);
                let (real_w, real_h) = (c.cw - bx * 8, c.ch - by * 8);
                let (rw, rh) = (8 / kx, 8 / ky);
                for y in 0..ky {
                    for x in 0..kx {
                        let (x0, y0) = (x * rw, y * rh);
                        let (x1, y1) = ((x0 + rw).min(real_w), (y0 + rh).min(real_h));
                        let (x1, y1) = (x1.max(x0 + 1).min(8), y1.max(y0 + 1).min(8));
                        let (x0, y0) = (x0.min(x1 - 1), y0.min(y1 - 1));
                        let (mut a, mut n) = (0u32, 0u32);
                        for yy in y0..y1 {
                            for xx in x0..x1 {
                                a += tmp[yy * 8 + xx] as u32;
                                n += 1;
                            }
                        }
                        out[o + y * stride + x] = ((a + n / 2) / n) as u8;
                    }
                }
                continue;
            }
            if (rx, ry) == (1, 1) && k < 8 {
                // Every sample the IDCT makes is one of the plane's: nothing to average.
                let at = &mut out[o..];
                match k {
                    4 => idct_4x4(&blk, q, at, stride),
                    2 => idct_2x2(&blk, q, at, stride),
                    _ => idct_1x1(&blk, q, at, stride),
                }
                continue;
            }
            let mut made = [0u8; 64];
            match k {
                8 => idct_islow(&blk, q, &mut made, 8),
                4 => idct_4x4(&blk, q, &mut made, 4),
                2 => idct_2x2(&blk, q, &mut made, 2),
                _ => idct_1x1(&blk, q, &mut made, 1),
            }
            for y in 0..ky {
                for x in 0..kx {
                    let (mut a, mut n) = (0u32, 0u32);
                    for yy in y * ry..(y + 1) * ry {
                        for xx in x * rx..(x + 1) * rx {
                            a += made[yy * k + xx] as u32;
                            n += 1;
                        }
                    }
                    out[o + y * stride + x] = ((a + n / 2) / n) as u8;
                }
            }
        }
    }
    Ok(out)
}

/// The picture at 1/`f.scale`: `ceil(w / scale) x ceil(h / scale)`, each output pixel its components' own samples.
pub(super) fn reconstruct(f: &Frame, qt: &[[u16; 64]; 4], adobe: Option<u8>, jfif: bool) -> Result<Image, Error> {
    let s = f.scale;
    let (w, h) = (f.width.div_ceil(s), f.height.div_ceil(s));
    let mut planes = Vec::with_capacity(f.comps.len());
    for c in &f.comps {
        let p = plane(c, &qt[c.tq])?;
        let (kx, ky) = c.kxy;
        let (stride, pw, ph) = (c.pbw * kx, c.bw * kx, c.bh * ky);
        let mut o = crate::zeroed(w * h)?;
        // Output pixel x covers this component's samples from x * s * own / max; at kx a block that is index
        // x * s * own * kx / (8 * max) of the plane (exact for every ratio this decoder takes).
        let xs: Vec<usize> = (0..w).map(|x| (x * s * c.h * kx / (8 * f.hmax)).min(pw - 1)).collect();
        let straight = xs.iter().enumerate().all(|(x, &sx)| sx == x);
        for y in 0..h {
            let sy = (y * s * c.v * ky / (8 * f.vmax)).min(ph - 1);
            let row = &p[sy * stride..];
            if straight {
                o[y * w..(y + 1) * w].copy_from_slice(&row[..w]);
                continue;
            }
            for (x, &sx) in xs.iter().enumerate() {
                o[y * w + x] = row[sx];
            }
        }
        planes.push(o);
    }
    convert(f, &planes, w, h, adobe, jfif)
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;

    /// sqrt(2) * the sum of cos((2x + 1) u pi / 16) over the output positions `xs` one reduced sample covers: where
    /// every jidctred constant comes from (4x4: x in 0..2 or 2..4; 2x2: x in 0..4), at 13 fractional bits.
    fn derive(u: u32, xs: core::ops::Range<u32>) -> f64 {
        core::f64::consts::SQRT_2 * xs.map(|x| (((2 * x + 1) * u) as f64 * core::f64::consts::PI / 16.0).cos()).sum::<f64>()
    }

    #[test]
    fn jpegdctscale_constants_derived_from_cosines() {
        let want: [(f64, f64); 14] = [
            (0.211164243, -derive(7, 2..4)),
            (0.509795579, -derive(7, 0..2)),
            (0.601344887, -derive(5, 0..2)),
            (0.720959822, -derive(7, 0..4)),
            (0.765366865, -derive(6, 0..2)),
            (0.850430095, derive(5, 0..4)),
            (0.899976223, derive(3, 0..2)),
            (1.061594337, derive(1, 2..4)),
            (1.272758580, -derive(3, 0..4)),
            (1.451774981, derive(5, 2..4)),
            (1.847759065, derive(2, 0..2)),
            (2.172734803, -derive(3, 2..4)),
            (2.562915447, derive(1, 0..2)),
            (3.624509785, derive(1, 0..4)),
        ];
        for ((named, fix), (n2, derived)) in CONSTANTS.iter().zip(want) {
            assert_eq!(*named, n2);
            assert!((derived - named).abs() < 1e-8, "{named}: derived {derived}");
            assert_eq!(*fix, (derived * 8192.0).round() as i32, "{named}: FIX at 13 bits");
        }
    }
}

#[cfg(test)]
#[path = "scaled_tests.rs"]
mod scaled_tests;
