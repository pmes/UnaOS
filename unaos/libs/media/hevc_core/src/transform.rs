// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! Scaling and transformation (8.6): the scaling process for transform coefficients (8.6.2 / 8.6.3), the
//! two-stage inverse transform (8.6.4.2: the 4x4 DST-VII for intra luma 4x4, the 4/8/16/32-point DCTs of transMatrix,
//! the intermediate clip to 16 bits) and the transform skip and transquant bypass residuals. Coefficient and residual
//! arrays are nTbS x nTbS, indexed [y * nTbS + x] (x the column).

use alloc::vec;
use alloc::vec::Vec;

use crate::tables::{DST_MATRIX, LEVEL_SCALE, TRANS_MATRIX};

/// 8.6.2 / 8.6.3: TransCoeffLevel -> d (in place), for qP (Qp'Y or Qp'C), `factor` the ScalingFactor (None: m = 16).
pub fn scale(coeff: &mut [i32], log2: u32, qp: i32, bit_depth: u32, factor: Option<&[u8]>) {
    scale_range(coeff, log2, qp, bit_depth, factor, 15)
}

/// HEVCREXTTOOLS (SR345): [`scale`] at log2TransformRange `range` (15, or Max(15, BitDepth + 6) with
/// extended_precision_processing_flag): bdShift = BitDepth + Log2(nTbS) + 10 - range, d clipped to CoeffMin..CoeffMax.
pub fn scale_range(coeff: &mut [i32], log2: u32, qp: i32, bit_depth: u32, factor: Option<&[u8]>, range: u32) {
    let bd_shift = bit_depth as i32 + log2 as i32 + 10 - range as i32;
    let (lo, hi) = (-(1i64 << range), (1i64 << range) - 1);
    let ls = (LEVEL_SCALE[(qp % 6) as usize] as i64) << (qp / 6);
    let add = 1i64 << (bd_shift - 1);
    for (i, c) in coeff.iter_mut().enumerate() {
        if *c == 0 {
            continue;
        }
        let m = factor.map_or(16, |f| f[i] as i64);
        let v = ((*c as i64) * m * ls + add) >> bd_shift;
        *c = v.clamp(lo, hi) as i32;
    }
}

/// The basis function k of the nTbS-point inverse transform at sample n.
#[inline]
fn basis(dst: bool, log2: u32, k: usize, n: usize) -> i32 {
    if dst { DST_MATRIX[k][n] } else { TRANS_MATRIX[k << (5 - log2)][n] as i32 }
}

/// 8.6.4.2: the residual of the scaled coefficients `d` (DST when `dst`: intra luma 4x4).
pub fn inverse_transform(d: &[i32], log2: u32, dst: bool, bit_depth: u32) -> Vec<i32> {
    inverse_transform_range(d, log2, dst, bit_depth, 15)
}

/// HEVCREXTTOOLS (SR345): bdShift of 8.6.2 — Max(20 - bitDepth, extended_precision_processing_flag ? 11 : 0); a
/// log2TransformRange above 15 only arises with the flag, and below bit depth 10 the two forms agree.
fn bd_shift(bit_depth: u32, range: u32) -> i64 {
    (20 - bit_depth as i64).max(if range > 15 { 11 } else { 0 })
}

/// HEVCREXTTOOLS (SR345): [`inverse_transform`] at log2TransformRange `range` (the intermediate clip is CoeffMin..CoeffMax).
/// THUMB-HEVC-SPEED (LEDGER SR1684): where every coefficient is 16 bits (always at range 15) in [`narrow`]'s arithmetic, whose
/// residual is [`wide`]'s to the bit: this was three quarters of an intra picture's time.
pub fn inverse_transform_range(d: &[i32], log2: u32, dst: bool, bit_depth: u32, range: u32) -> Vec<i32> {
    if range == 15 && (log2 == 2 || !dst) && d.iter().all(|&c| (-32768..=32767).contains(&c)) {
        let shift = bd_shift(bit_depth, range) as u32;
        match log2 {
            2 => return narrow::<4>(d, dst, shift),
            3 => return narrow::<8>(d, false, shift),
            4 => return narrow::<16>(d, false, shift),
            5 => return narrow::<32>(d, false, shift),
            _ => {}
        }
    }
    wide(d, log2, dst, bit_depth, range)
}

/// A block of `N x N`, its rows (scratch no larger than the block: clearing 32 x 32 for a 4 x 4 one cost more than its sums).
type Block<const N: usize> = [[i32; N]; N];

/// `m` times each of `row` added to `to`.
#[inline(always)]
fn add<const N: usize>(to: &mut [i32; N], row: &[i32; N], m: i32) {
    for (t, &c) in to.iter_mut().zip(row) {
        *t += m * c;
    }
}

/// One 1-D stage over every column at once: `src[k]` holds the columns' k-th coefficients, the answer's row y their samples
/// y, rounded by `shift` and clipped to 16 bits when `CLIP`. Rows of zeros cost nothing. The DCT is built up from two
/// points by the matrix's symmetry (even basis functions are the half-size transform's, odd ones change sign across the
/// middle), so a 32-point column takes 342 products at most for 1024. In i32: 32 products of at most 90 x 2^15 stay
/// below 2^27.
fn stage<const N: usize, const CLIP: bool>(src: &Block<N>, dst: bool, shift: u32) -> Block<N> {
    let live: [bool; N] = core::array::from_fn(|k| src[k].iter().any(|&c| c != 0));
    let mut a = [[0i32; N]; N];
    if dst {
        for k in (0..N).filter(|&k| live[k]) {
            for y in 0..N {
                add(&mut a[y], &src[k], DST_MATRIX[k][y]);
            }
        }
    } else {
        for (y, half) in [(0, 64), (1, -64)] {
            add(&mut a[y], &src[0], 64);
            add(&mut a[y], &src[N / 2], half);
        }
        let mut m = 4;
        while m <= N {
            // The m-point transform's even half is in a[..m / 2]; its odd basis functions are the coefficients N / m, 3 N / m, ...
            let mut odd = [[0i32; N]; N];
            for i in (1..m).step_by(2).filter(|i| live[i * (N / m)]) {
                for j in 0..m / 2 {
                    add(&mut odd[j], &src[i * (N / m)], TRANS_MATRIX[i * (32 / m)][j] as i32);
                }
            }
            for j in 0..m / 2 {
                let e = a[j];
                for x in 0..N {
                    a[j][x] = e[x] + odd[j][x];
                    a[m - 1 - j][x] = e[x] - odd[j][x];
                }
            }
            m *= 2;
        }
    }
    let half = 1 << (shift - 1);
    for v in a.iter_mut().flatten() {
        *v = (*v + half) >> shift;
        if CLIP {
            *v = (*v).clamp(-32768, 32767);
        }
    }
    a
}

fn transposed<const N: usize>(a: &Block<N>) -> Block<N> {
    core::array::from_fn(|y| core::array::from_fn(|x| a[x][y]))
}

/// 8.6.4.2 for 16-bit coefficients: the columns, then the rows laid as columns.
fn narrow<const N: usize>(d: &[i32], dst: bool, shift: u32) -> Vec<i32> {
    let (rows, _) = d.as_chunks::<N>();
    let mut b = [[0i32; N]; N];
    b.copy_from_slice(rows);
    let g = stage::<N, true>(&b, dst, 7);
    transposed(&stage::<N, false>(&transposed(&g), dst, shift)).as_flattened().to_vec()
}

/// 8.6.4.2 as it is written, in i64: any range.
fn wide(d: &[i32], log2: u32, dst: bool, bit_depth: u32, range: u32) -> Vec<i32> {
    let n = 1usize << log2;
    let (lo, hi) = (-(1i64 << range), (1i64 << range) - 1);
    // Stage 1: each column (vertical 1-D transform), then (e + 64) >> 7 clipped to 16 bits.
    let mut g = vec![0i32; n * n];
    for x in 0..n {
        let mut nz = false;
        for k in 0..n {
            if d[k * n + x] != 0 {
                nz = true;
                break;
            }
        }
        if !nz {
            continue;
        }
        for y in 0..n {
            let mut e: i64 = 0;
            for k in 0..n {
                let c = d[k * n + x];
                if c != 0 {
                    e += basis(dst, log2, k, y) as i64 * c as i64;
                }
            }
            g[y * n + x] = ((e + 64) >> 7).clamp(lo, hi) as i32;
        }
    }
    // Stage 2: each row (horizontal 1-D transform), then the bdShift rounding.
    let bd_shift = bd_shift(bit_depth, range);
    let add = 1i64 << (bd_shift - 1);
    let mut r = vec![0i32; n * n];
    for y in 0..n {
        for x in 0..n {
            let mut v: i64 = 0;
            for k in 0..n {
                let c = g[y * n + k];
                if c != 0 {
                    v += basis(dst, log2, k, x) as i64 * c as i64;
                }
            }
            r[y * n + x] = ((v + add) >> bd_shift) as i32;
        }
    }
    r
}

/// 8.6.4.2 with transform_skip_flag: r = d << tsShift (tsShift = 5 + Log2(nTbS)), then the bdShift rounding.
pub fn transform_skip(d: &[i32], log2: u32, bit_depth: u32) -> Vec<i32> {
    transform_skip_range(d, log2, bit_depth, 15)
}

/// HEVCREXTTOOLS (SR345): [`transform_skip`] at log2TransformRange `range`: tsShift = (extended_precision_processing_flag ?
/// Min(5, bdShift - 2) : 5) + Log2(nTbS).
pub fn transform_skip_range(d: &[i32], log2: u32, bit_depth: u32, range: u32) -> Vec<i32> {
    let bd_shift = bd_shift(bit_depth, range);
    let ts_shift = if range > 15 { 5.min(bd_shift as u32 - 2) } else { 5 } + log2;
    let add = 1i64 << (bd_shift - 1);
    d.iter().map(|&c| ((((c as i64) << ts_shift) + add) >> bd_shift) as i32).collect()
}

/// Add a residual to the prediction in `plane` at (x0, y0), clipping to the bit depth (8.6.7 picture construction).
pub fn add_residual(plane: &mut crate::picture::Plane, x0: usize, y0: usize, log2: u32, res: &[i32], bit_depth: u32) {
    let n = 1usize << log2;
    let max = (1i32 << bit_depth) - 1;
    for y in 0..n {
        for x in 0..n {
            let v = plane.at(x0 + x, y0 + y) as i32 + res[y * n + x];
            plane.set(x0 + x, y0 + y, v.clamp(0, max) as u16);
        }
    }
}

/// HEVCREXTSCC (LEDGER SR357) 8.6.8: the residual modification of a transform unit with tu_residual_act_flag — the
/// inverse YCgCo-R lifting of the (Y, Cg, Co) residuals in (rY, rCb, rCr) into the coded colour components:
/// tmp = rY - (rCb >> 1); rY = tmp + rCb; rCb = tmp - (rCr >> 1); rCr = rCb + rCr.
pub fn inverse_ycgco_r(ry: &mut [i32], rcb: &mut [i32], rcr: &mut [i32]) {
    for ((y, cb), cr) in ry.iter_mut().zip(rcb.iter_mut()).zip(rcr.iter_mut()) {
        let tmp = *y - (*cb >> 1);
        *y = tmp + *cb;
        *cb = tmp - (*cr >> 1);
        *cr += *cb;
    }
}

/// SCCIBC (SR10774) 8.6.8 for a coding unit that is not cu_transquant_bypass: the YCgCo transform without lifting.
pub fn inverse_ycgco(ry: &mut [i32], rcb: &mut [i32], rcr: &mut [i32]) {
    for ((y, cb), cr) in ry.iter_mut().zip(rcb.iter_mut()).zip(rcr.iter_mut()) {
        let tmp = *y - *cb;
        *y += *cb;
        *cb = tmp - *cr;
        *cr += tmp;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// THUMB-HEVC-SPEED (SR1684): the two arithmetics agree to the bit: every size, the DST, 8 to 16 bits; dense, sparse and
    /// single coefficients, and all of them at the ends of their range (where the sums are largest).
    #[test]
    fn hevcspeed_the_narrow_transform_is_the_wide_one() {
        let mut seed = 1u32;
        let mut rnd = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            seed >> 8
        };
        for (log2, dst) in [(2, true), (2, false), (3, false), (4, false), (5, false)] {
            let n = 1usize << log2;
            for case in 0..400 {
                let d: Vec<i32> = (0..n * n)
                    .map(|i| match case % 8 {
                        0 => (rnd() % 65536) as i32 - 32768,
                        1 => if rnd() % 2 == 0 { -32768 } else { 32767 },
                        2 => if i == rnd() as usize % (n * n) || i == case { (rnd() % 65536) as i32 - 32768 } else { 0 },
                        3 => if i % n + i / n < 3 { (rnd() % 2000) as i32 - 1000 } else { 0 },
                        4 => if i == case % (n * n) { 32767 } else { 0 },
                        5 => if i / n == case % n { -32768 } else { 0 },
                        // The signs of one basis function both ways: the largest sum there is.
                        6 => basis(dst, log2, i / n, case % n).signum() * basis(dst, log2, i % n, case / 8 % n).signum() * 32767,
                        _ => if rnd() % 5 == 0 { (rnd() % 512) as i32 - 256 } else { 0 },
                    })
                    .collect();
                for bits in [8, 10, 12, 16] {
                    assert_eq!(inverse_transform_range(&d, log2, dst, bits, 15), wide(&d, log2, dst, bits, 15), "{n} {dst} {case} {bits}");
                }
            }
        }
        // Past 16 bits, and at an extended range, it is the wide one that answers.
        let d = [40_000, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, -1];
        assert_eq!(inverse_transform_range(&d, 2, false, 8, 15), wide(&d, 2, false, 8, 15));
        assert_eq!(inverse_transform_range(&d, 2, false, 16, 22), wide(&d, 2, false, 16, 22));
    }
}
