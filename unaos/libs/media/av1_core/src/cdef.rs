//! §7.15 CDEF: per-8x8 direction search, variance-adjusted primary strength, and the constrained
//! directional filter. Reads CurrFrame (deblocked), writes CdefFrame.

use crate::bits::floor_log2;
use crate::decode::{FrameState, Plane, CDEF_NONE};
use crate::obu::FrameHeader;
use crate::tables::*;

pub fn cdef_frame(fs: &FrameState, h: &FrameHeader) -> [Plane; 3] {
    let mut out = [fs.planes[0].clone(), fs.planes[1].clone(), fs.planes[2].clone()];
    let step4 = NUM_4X4_BLOCKS_WIDE[BLOCK_8X8] as usize;
    let cdef_size4 = NUM_4X4_BLOCKS_WIDE[BLOCK_64X64] as usize;
    let cdef_mask4 = !(cdef_size4 - 1);
    let mut r = 0;
    while r < fs.mi_rows {
        let mut c = 0;
        while c < fs.mi_cols {
            let base_r = r & cdef_mask4;
            let base_c = c & cdef_mask4;
            let idx = fs.cdef_idx[fs.mi(base_r, base_c)];
            cdef_block(fs, h, &mut out, r, c, idx);
            c += step4;
        }
        r += step4;
    }
    out
}

fn cdef_block(fs: &FrameState, h: &FrameHeader, out: &mut [Plane; 3], r: usize, c: usize, idx: i8) {
    // (the copy into CdefFrame happened wholesale in cdef_frame)
    if idx == CDEF_NONE {
        return;
    }
    let idx = idx as usize;
    let coeff_shift = fs.bit_depth - 8;
    let skip = fs.skips[fs.mi(r, c)] != 0 && fs.skips[fs.mi(r + 1, c)] != 0 && fs.skips[fs.mi(r, c + 1)] != 0 && fs.skips[fs.mi(r + 1, c + 1)] != 0;
    if skip {
        return;
    }
    let (y_dir, var) = cdef_direction(fs, r, c);
    let mut pri_str = (h.cdef_y_pri_strength[idx] << coeff_shift) as i32;
    let mut sec_str = (h.cdef_y_sec_strength[idx] << coeff_shift) as i32;
    let mut dir = if pri_str == 0 { 0 } else { y_dir };
    let var_str = if (var >> 6) != 0 { floor_log2((var >> 6) as u32).min(12) as i32 } else { 0 };
    pri_str = if var != 0 { (pri_str * (4 + var_str) + 8) >> 4 } else { 0 };
    let mut damping = h.cdef_damping as i32 + coeff_shift as i32;
    cdef_filter(fs, out, 0, r, c, pri_str, sec_str, damping, dir);
    if fs.num_planes == 1 {
        return;
    }
    pri_str = (h.cdef_uv_pri_strength[idx] << coeff_shift) as i32;
    sec_str = (h.cdef_uv_sec_strength[idx] << coeff_shift) as i32;
    dir = if pri_str == 0 { 0 } else { CDEF_UV_DIR[fs.ss_x][fs.ss_y][y_dir] as usize };
    damping = h.cdef_damping as i32 + coeff_shift as i32 - 1;
    cdef_filter(fs, out, 1, r, c, pri_str, sec_str, damping, dir);
    cdef_filter(fs, out, 2, r, c, pri_str, sec_str, damping, dir);
}

fn cdef_direction(fs: &FrameState, r: usize, c: usize) -> (usize, i64) {
    let mut cost = [0i64; 8];
    let mut partial = [[0i64; 15]; 8];
    let x0 = c << MI_SIZE_LOG2;
    let y0 = r << MI_SIZE_LOG2;
    let p = &fs.planes[0];
    for i in 0..8 {
        for j in 0..8 {
            let x = ((p.get(x0 + j, y0 + i) as i64) >> (fs.bit_depth - 8)) - 128;
            partial[0][i + j] += x;
            partial[1][i + j / 2] += x;
            partial[2][i] += x;
            partial[3][3 + i - j / 2] += x;
            partial[4][7 + i - j] += x;
            partial[5][3 - i / 2 + j] += x;
            partial[6][j] += x;
            partial[7][i / 2 + j] += x;
        }
    }
    let dt = |i: usize| DIV_TABLE[i] as i64;
    for i in 0..8 {
        cost[2] += partial[2][i] * partial[2][i];
        cost[6] += partial[6][i] * partial[6][i];
    }
    cost[2] *= dt(8);
    cost[6] *= dt(8);
    for i in 0..7 {
        cost[0] += (partial[0][i] * partial[0][i] + partial[0][14 - i] * partial[0][14 - i]) * dt(i + 1);
        cost[4] += (partial[4][i] * partial[4][i] + partial[4][14 - i] * partial[4][14 - i]) * dt(i + 1);
    }
    cost[0] += partial[0][7] * partial[0][7] * dt(8);
    cost[4] += partial[4][7] * partial[4][7] * dt(8);
    let mut i = 1;
    while i < 8 {
        for j in 0..5 {
            cost[i] += partial[i][3 + j] * partial[i][3 + j];
        }
        cost[i] *= dt(8);
        for j in 0..3 {
            cost[i] += (partial[i][j] * partial[i][j] + partial[i][10 - j] * partial[i][10 - j]) * dt(2 * j + 2);
        }
        i += 2;
    }
    let mut best_cost = 0;
    let mut y_dir = 0;
    for i in 0..8 {
        if cost[i] > best_cost {
            best_cost = cost[i];
            y_dir = i;
        }
    }
    let var = (best_cost - cost[(y_dir + 4) & 7]) >> 10;
    (y_dir, var)
}

/// `threshold`'s share of `diff` (§7.15.3); `shift` is the damping less the threshold's magnitude.
#[inline(always)]
fn constrain(diff: i32, threshold: i32, shift: u32) -> i32 {
    let a = diff.abs();
    let v = (threshold - (a >> shift)).clamp(0, a);
    if diff < 0 { -v } else { v }
}

/// AVIF-SPEED (SR1703): what a sample beyond the frame reads as in the copy an edge block is filtered from.
const OUT: u16 = u16::MAX;

#[allow(clippy::too_many_arguments)]
fn cdef_filter(fs: &FrameState, out: &mut [Plane; 3], plane: usize, r: usize, c: usize, pri_str: i32, sec_str: i32, damping: i32, dir: usize) {
    if pri_str == 0 && sec_str == 0 {
        return; // every share is 0: the sample itself, which `out` holds
    }
    let coeff_shift = fs.bit_depth - 8;
    let (sub_x, sub_y) = if plane > 0 { (fs.ss_x, fs.ss_y) } else { (0, 0) };
    let x0 = (c * MI_SIZE) >> sub_x;
    let y0 = (r * MI_SIZE) >> sub_y;
    let w = 8 >> sub_x;
    let h = 8 >> sub_y;
    let cur = &fs.planes[plane];
    // is_inside_filter_region, by the sample: no tap lies more than two away.
    let (cols, rows) = ((fs.mi_cols * MI_SIZE) >> sub_x, (fs.mi_rows * MI_SIZE) >> sub_y);
    let inside = x0 >= 2 && y0 >= 2 && x0 + w + 2 <= cols && y0 + h + 2 <= rows;
    let mut edge = [OUT; 12 * 12];
    let (src, stride, at) = if inside {
        (&cur.data[..], cur.stride, y0 * cur.stride + x0)
    } else {
        for y in 0..h + 4 {
            for x in 0..w + 4 {
                if x + x0 >= 2 && y + y0 >= 2 && x + x0 - 2 < cols && y + y0 - 2 < rows {
                    edge[y * 12 + x] = cur.get(x + x0 - 2, y + y0 - 2);
                }
            }
        }
        (&edge[..], 12, 2 * 12 + 2)
    };
    let shift = |t: i32| if t == 0 { 0 } else { (damping - floor_log2(t as u32) as i32).max(0) as u32 };
    let (pri_shift, sec_shift) = (shift(pri_str), shift(sec_str));
    let pt = ((pri_str >> coeff_shift) & 1) as usize;
    // (offset, strength, its shift, weight) of the twelve taps, those of no strength too: they still bound the result.
    let mut taps = [(0isize, 0i32, 0u32, 0i32); 12];
    let mut n = 0;
    for k in 0..2 {
        for (d, strength, by, weight) in [
            (dir, pri_str, pri_shift, CDEF_PRI_TAPS[pt][k]),
            ((dir + 6) & 7, sec_str, sec_shift, CDEF_SEC_TAPS[pt][k]),
            ((dir + 2) & 7, sec_str, sec_shift, CDEF_SEC_TAPS[pt][k]),
        ] {
            let o = CDEF_DIRECTIONS[d][k][0] as isize * stride as isize + CDEF_DIRECTIONS[d][k][1] as isize;
            taps[n] = (o, strength, by, weight as i32);
            taps[n + 1] = (-o, strength, by, weight as i32);
            n += 2;
        }
    }
    for i in 0..h {
        for j in 0..w {
            let here = at + i * stride + j;
            let x = src[here] as i32;
            let (mut sum, mut max, mut min) = (0i32, x, x);
            for &(o, strength, by, weight) in &taps {
                let p = src[here.wrapping_add_signed(o)];
                if !inside && p == OUT {
                    continue;
                }
                let p = p as i32;
                sum += weight * constrain(p - x, strength, by);
                max = max.max(p);
                min = min.min(p);
            }
            let v = x + ((8 + sum - (sum < 0) as i32) >> 4);
            out[plane].set(x0 + j, y0 + i, v.clamp(min, max) as u16);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::obu::{FrameHeader, SequenceHeader};

    /// §7.15.3 as it is written: every tap asked whether it lies in the frame, every strength's shift worked out anew.
    #[allow(clippy::too_many_arguments)]
    fn as_written(fs: &FrameState, plane: usize, r: usize, c: usize, i: usize, j: usize, pri: i32, sec: i32, damping: i32, dir: usize) -> u16 {
        let (sx, sy) = if plane > 0 { (fs.ss_x, fs.ss_y) } else { (0, 0) };
        let (x0, y0) = (((c * 4) >> sx) + j, ((r * 4) >> sy) + i);
        let get = |d: usize, k: usize, sign: isize| {
            let (y, x) = (y0 as isize + sign * CDEF_DIRECTIONS[d][k][0] as isize, x0 as isize + sign * CDEF_DIRECTIONS[d][k][1] as isize);
            let (cr, cc) = ((y << sy) >> 2, (x << sx) >> 2);
            (cc >= 0 && cc < fs.mi_cols as isize && cr >= 0 && cr < fs.mi_rows as isize).then(|| fs.planes[plane].get(x as usize, y as usize) as i32)
        };
        let share = |diff: i32, t: i32| {
            if t == 0 {
                return 0;
            }
            let by = (damping - floor_log2(t as u32) as i32).max(0);
            (if diff < 0 { -1 } else { 1 }) * (t - (diff.abs() >> by)).clamp(0, diff.abs())
        };
        let x = fs.planes[plane].get(x0, y0) as i32;
        let (mut sum, mut max, mut min) = (0, x, x);
        let pt = ((pri >> (fs.bit_depth - 8)) & 1) as usize;
        for k in 0..2 {
            for sign in [-1, 1] {
                for (d, t, w) in [(dir, pri, CDEF_PRI_TAPS[pt][k]), ((dir + 6) & 7, sec, CDEF_SEC_TAPS[pt][k]), ((dir + 2) & 7, sec, CDEF_SEC_TAPS[pt][k])] {
                    if let Some(p) = get(d, k, sign) {
                        sum += w as i32 * share(p - x, t);
                        (max, min) = (max.max(p), min.min(p));
                    }
                }
            }
        }
        (x + ((8 + sum - (sum < 0) as i32) >> 4)).clamp(min, max) as u16
    }

    #[test]
    fn avifspeed_the_filter_as_written() {
        let mut seed = 7u32;
        let mut rnd = |n: u32| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) % n
        };
        for (depth, sub) in [(8u32, (1, 1)), (10, (1, 0)), (12, (0, 0))] {
            let mut s = SequenceHeader::default();
            s.color_config.bit_depth = depth;
            s.color_config.num_planes = 3;
            (s.color_config.subsampling_x, s.color_config.subsampling_y) = sub;
            let h = FrameHeader { mi_cols: 6, mi_rows: 8, frame_width: 24, frame_height: 32, upscaled_width: 24, ..Default::default() };
            for round in 0..300 {
                let mut fs = FrameState::new(&s, &h);
                // Near a middle value or anywhere: small steps are where a share is not nothing.
                let (from, over) = if round % 3 == 0 { (0, 1 << depth) } else { (rnd((1 << depth) - 24), 24) };
                for p in &mut fs.planes {
                    p.data.iter_mut().for_each(|v| *v = (from + rnd(over)) as u16);
                }
                let strength = |v: u32| (v << (depth - 8)) as i32;
                let (pri, sec) = (strength(rnd(16)), strength([0, 1, 2, 4][rnd(4) as usize]));
                let (damping, dir) = (3 + rnd(4) as i32 + depth as i32 - 8, rnd(8) as usize);
                let plane = rnd(3) as usize;
                let (r, c) = (rnd(4) as usize * 2, rnd(3) as usize * 2);
                let mut out = fs.planes.clone();
                cdef_filter(&fs, &mut out, plane, r, c, pri, sec, damping, dir);
                let (sx, sy) = if plane > 0 { (fs.ss_x, fs.ss_y) } else { (0, 0) };
                for i in 0..8 >> sy {
                    for j in 0..8 >> sx {
                        let got = out[plane].get(((c * 4) >> sx) + j, ((r * 4) >> sy) + i);
                        assert_eq!(got, as_written(&fs, plane, r, c, i, j, pri, sec, damping, dir), "{depth} bits, plane {plane}, block {r} {c}, sample {i} {j}, strengths {pri} {sec}");
                    }
                }
            }
        }
    }
}
