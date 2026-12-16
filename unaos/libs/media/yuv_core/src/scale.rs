// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// CHARTER: Stria (CODEX §2 A/V), seam shared-core — the ONE nearest resampler (letterbox geometry + per-row 4:4:4 gather) user-stria and the kernel Player sample with.
//! `yuv_core::scale` — the ONE nearest resampler (KERNELSCALEONE, rmbp-ledger B965) and its area twin [`area_rows`] (KERNELSCALEONEARM B980).
//!
//! USERSTRIACOLOURONE (SR363) wrote it in user-stria's `media.rs` as `fit` / `fits` / `nearest_row`; the kernel Player's
//! `video/vplay.rs` `blit_fit` carried the same letterbox and the same indices inline. Both moved here, the arithmetic
//! unchanged: [`fit`] is the letterbox (aspect kept, centred), [`nearest_rows`] hands each output row as a 1-high 4:4:4
//! [`Picture`] (each output pixel's sample and the chroma sample covering it: what `Chroma::Nearest` reads at that luma
//! position), so scale-then-[`crate::to_rgba`] is bit for bit full-size `to_rgba` (Nearest) then nearest-sampled. A packed
//! RGBA frame samples through it as a mono `Picture<u32>`. No alloc: the caller owns the three `dw`-sample scratch rows.

use crate::Picture;

/// A `w x h` rect at `(x, y)` inside its box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub w: usize,
    pub h: usize,
    pub x: usize,
    pub y: usize,
}

/// The letterbox: the rect of a `sw x sh` picture inside a `dw x dh` box, aspect kept, centred. All four are > 0.
pub fn fit(sw: usize, sh: usize, dw: usize, dh: usize) -> Rect {
    let (w, h) = if dw * sh <= dh * sw { (dw, (sh * dw / sw).clamp(1, dh)) } else { ((sw * dh / sh).clamp(1, dw), dh) };
    Rect { w, h, x: (dw - w) / 2, y: (dh - h) / 2 }
}

/// Every sample [`nearest_rows`] can read lies inside the planes (`p.w`, `p.h` > 0).
pub fn fits<T>(p: &Picture<'_, T>) -> bool {
    let (cw, ch) = ((p.w + p.ss.0 as usize) >> p.ss.0, (p.h + p.ss.1 as usize) >> p.ss.1);
    p.y.len() >= (p.h - 1) * p.y_stride + p.w && (p.mono || p.u.len().min(p.v.len()) >= (ch - 1) * p.uv_stride + cw)
}

/// THE SCALER (nearest): `p` sampled to `dw x dh`, output row `r` from source row `(r * h / dh)`, column `c` from
/// `(c * w / dw)`, each handed to `row(r, &picture)` as a 1-high 4:4:4 picture of `dw` samples (no chroma when `mono`),
/// `p`'s depth, range and mono. `ry` (and, unless `mono`, `ru` / `rv`) hold at least `dw` samples; `fits(p)`.
pub fn nearest_rows<T: Copy>(p: &Picture<'_, T>, dw: usize, dh: usize, ry: &mut [T], ru: &mut [T], rv: &mut [T], mut row: impl FnMut(usize, &Picture<'_, T>)) {
    for r in 0..dh {
        let sy = (r * p.h / dh).min(p.h - 1);
        let (yrow, crow) = (sy * p.y_stride, (sy >> p.ss.1) * p.uv_stride);
        for c in 0..dw {
            let sx = (c * p.w / dw).min(p.w - 1);
            ry[c] = p.y[yrow + sx];
            if !p.mono {
                let ci = crow + (sx >> p.ss.0);
                ru[c] = p.u[ci];
                rv[c] = p.v[ci];
            }
        }
        let (u, v): (&[T], &[T]) = if p.mono { (&[], &[]) } else { (&ru[..dw], &rv[..dw]) };
        let pic = Picture { w: dw, h: 1, y: &ry[..dw], u, v, y_stride: dw, uv_stride: dw, ss: (0, 0), mono: p.mono, bit_depth: p.bit_depth, full: p.full };
        row(r, &pic);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{to_rgba, Chroma, Matrix, KR_KB_601};

    #[test]
    fn scale_fit_geometry() {
        assert_eq!(fit(320, 240, 288, 260), Rect { w: 288, h: 216, x: 0, y: 22 });
        assert_eq!(fit(1920, 1080, 640, 480), Rect { w: 640, h: 360, x: 0, y: 60 });
        assert_eq!(fit(64, 48, 288, 260), Rect { w: 288, h: 216, x: 0, y: 22 });
        assert_eq!(fit(100, 400, 288, 260), Rect { w: 65, h: 260, x: 111, y: 0 });
        // a sliver keeps one pixel (the clamp)
        assert_eq!(fit(1000, 1, 10, 10), Rect { w: 10, h: 1, x: 0, y: 4 });
        assert_eq!(fit(1, 1000, 10, 10), Rect { w: 1, h: 10, x: 4, y: 0 });
    }

    #[test]
    fn scale_nearest_rows_hand() {
        // 4x2 4:2:0: y = 0..8, one chroma row of two samples.
        let (y, u, v) = ([0u8, 1, 2, 3, 4, 5, 6, 7], [100u8, 101], [200u8, 201]);
        let p = Picture { w: 4, h: 2, y: &y, u: &u, v: &v, y_stride: 4, uv_stride: 2, ss: (1, 1), mono: false, bit_depth: 8, full: false };
        assert!(fits(&p));
        let (mut ry, mut ru, mut rv) = ([0u8; 6], [0u8; 6], [0u8; 6]);
        let mut got = [[0u8; 18]; 3];
        let mut n = 0;
        nearest_rows(&p, 2, 1, &mut ry, &mut ru, &mut rv, |r, s| {
            assert_eq!((r, s.w, s.h, s.ss, s.y_stride), (0, 2, 1, (0, 0), 2));
            assert_eq!((s.y, s.u, s.v), (&[0u8, 2][..], &[100u8, 101][..], &[200u8, 201][..]));
            n += 1;
        });
        assert_eq!(n, 1);
        nearest_rows(&p, 6, 3, &mut ry, &mut ru, &mut rv, |r, s| {
            got[r][..6].copy_from_slice(s.y);
            got[r][6..12].copy_from_slice(s.u);
            got[r][12..].copy_from_slice(s.v);
        });
        // columns c * 4 / 6 = 0,0,1,2,2,3; rows r * 2 / 3 = 0,0,1
        assert_eq!(got[0], [0, 0, 1, 2, 2, 3, 100, 100, 100, 101, 101, 101, 200, 200, 200, 201, 201, 201]);
        assert_eq!(got[1], got[0]);
        assert_eq!(got[2], [4, 4, 5, 6, 6, 7, 100, 100, 100, 101, 101, 101, 200, 200, 200, 201, 201, 201]);
        // mono: no chroma read, none handed
        let m = Picture { mono: true, u: &[], v: &[], ..p };
        assert!(fits(&m));
        nearest_rows(&m, 3, 2, &mut ry, &mut [], &mut [], |r, s| {
            assert!(s.mono && s.u.is_empty() && s.v.is_empty());
            assert_eq!(s.y, if r == 0 { &[0u8, 1, 2][..] } else { &[4u8, 5, 6][..] });
        });
    }

    #[test]
    fn scale_nearest_then_convert_matches_convert_then_nearest() {
        // 16x12 4:2:0 LCG picture, BT.601 limited, Chroma::Nearest.
        const W: usize = 16;
        const H: usize = 12;
        let mut s = 0x1234_5678u32;
        let mut next = || {
            s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (s >> 24) as u8
        };
        let mut y = [0u8; W * H];
        let (mut u, mut v) = ([0u8; (W / 2) * (H / 2)], [0u8; (W / 2) * (H / 2)]);
        y.iter_mut().for_each(|b| *b = next());
        u.iter_mut().for_each(|b| *b = next());
        v.iter_mut().for_each(|b| *b = next());
        let p = Picture { w: W, h: H, y: &y, u: &u, v: &v, y_stride: W, uv_stride: W / 2, ss: (1, 1), mono: false, bit_depth: 8, full: false };
        let mut full = [0u8; W * H * 4];
        to_rgba(&p, Matrix::Kr(KR_KB_601), Chroma::Nearest, false, &mut full);
        for (dw, dh) in [(7usize, 5usize), (24, 18)] {
            let (mut ry, mut ru, mut rv) = ([0u8; 24], [0u8; 24], [0u8; 24]);
            let mut rgba = [0u8; 24 * 4];
            let mut rows = 0;
            nearest_rows(&p, dw, dh, &mut ry, &mut ru, &mut rv, |r, s| {
                to_rgba(s, Matrix::Kr(KR_KB_601), Chroma::Nearest, false, &mut rgba);
                let sy = (r * H / dh).min(H - 1);
                for c in 0..dw {
                    let sx = (c * W / dw).min(W - 1);
                    let o = (sy * W + sx) * 4;
                    assert_eq!(rgba[c * 4..c * 4 + 4], full[o..o + 4], "{}x{} row {} col {}", dw, dh, r, c);
                }
                rows += 1;
            });
            assert_eq!(rows, dh);
        }
    }
}

// ── KERNELSCALEONEARM (rmbp-ledger B980): the area resampler (handlers.md §5 NLEPROBE-HDR's SCALE-AREA) ──────────────────────
// [`area_rows`] sits beside [`nearest_rows`] with its contract (caller scratch, each output row a 1-high 4:4:4 `Picture` of `dw`
// samples, `p`'s depth, range and mono) and its index: output column `c` covers source columns `c * w / dw` (nearest's own pick)
// up to `(c + 1) * w / dw` (at least one), rows likewise. Each sample is the rounded integer mean of its plane over that box,
// chroma over the chroma samples covering it, so the caller converts the averaged row through the ONE converter
// ([`crate::to_rgba`]; at 4:4:4 every chroma mode reads the sample as is). Not the same pixels as converting then averaging RGB
// (the matrix and the range clamp are not linear over a box): the KATs pin hand values. At ratio 1 it is `nearest_rows`.

/// THE AREA SCALER: `p` box-averaged to `dw x dh`, each output row handed to `row(r, &picture)` as [`nearest_rows`] hands it.
/// `ry` (and, unless `mono`, `ru` / `rv`) hold at least `dw` samples; `fits(p)`.
pub fn area_rows<T: Copy + Into<u64> + TryFrom<u64>>(p: &Picture<'_, T>, dw: usize, dh: usize, ry: &mut [T], ru: &mut [T], rv: &mut [T], mut row: impl FnMut(usize, &Picture<'_, T>)) {
    // The box of output index `i` of `d` over `n` source samples: nearest's pick, then up to the next one's (at least one sample).
    let span = |i: usize, n: usize, d: usize| -> (usize, usize) {
        let a = (i * n / d).min(n - 1);
        (a, ((i + 1) * n / d).clamp(a + 1, n))
    };
    // The rounded mean; it never exceeds the largest summed sample, so it fits `T` (the fallback is never taken).
    let mean = |sum: u64, n: usize, or: T| -> T { T::try_from((sum + n as u64 / 2) / n as u64).unwrap_or(or) };
    for r in 0..dh {
        let (y0, y1) = span(r, p.h, dh);
        let (cy0, cy1) = (y0 >> p.ss.1, ((y1 - 1) >> p.ss.1) + 1);
        for c in 0..dw {
            let (x0, x1) = span(c, p.w, dw);
            let mut s = 0u64;
            for y in y0..y1 {
                for x in x0..x1 {
                    s += Into::<u64>::into(p.y[y * p.y_stride + x]);
                }
            }
            ry[c] = mean(s, (y1 - y0) * (x1 - x0), p.y[y0 * p.y_stride + x0]);
            if !p.mono {
                let (cx0, cx1) = (x0 >> p.ss.0, ((x1 - 1) >> p.ss.0) + 1);
                let (mut su, mut sv) = (0u64, 0u64);
                for y in cy0..cy1 {
                    for x in cx0..cx1 {
                        su += Into::<u64>::into(p.u[y * p.uv_stride + x]);
                        sv += Into::<u64>::into(p.v[y * p.uv_stride + x]);
                    }
                }
                let (n, first) = ((cy1 - cy0) * (cx1 - cx0), cy0 * p.uv_stride + cx0);
                ru[c] = mean(su, n, p.u[first]);
                rv[c] = mean(sv, n, p.v[first]);
            }
        }
        let (u, v): (&[T], &[T]) = if p.mono { (&[], &[]) } else { (&ru[..dw], &rv[..dw]) };
        let pic = Picture { w: dw, h: 1, y: &ry[..dw], u, v, y_stride: dw, uv_stride: dw, ss: (0, 0), mono: p.mono, bit_depth: p.bit_depth, full: p.full };
        row(r, &pic);
    }
}

#[cfg(test)]
mod area_kats {
    extern crate std;
    use super::*;
    use crate::{to_rgba, to_rgba_cols, Chroma, Matrix, KR_KB_601, KR_KB_709};

    const W: usize = 7;
    const H: usize = 5;
    const CW: usize = (W + 1) / 2;
    const CH: usize = (H + 1) / 2;

    #[test]
    fn one_arm_cols_are_the_gathered_rows() {
        // KERNELSCALEONEARM (B980): the kernel Player's VP8 arm (8-bit 4:2:0, Nearest) now converts each distinct sampled source
        // row over the distinct sampled columns (to_rgba_cols on the whole picture) where it gathered a 4:4:4 row and converted it
        // (nearest_rows + to_rgba): the same bytes, and the converted count is distinct rows x distinct columns.
        let mut s = 0x2545_f491u32;
        let mut next = || {
            s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (s >> 24) as u8
        };
        let (mut y, mut u, mut v) = ([0u8; W * H], [0u8; CW * CH], [0u8; CW * CH]);
        y.iter_mut().for_each(|b| *b = next());
        u.iter_mut().for_each(|b| *b = next());
        v.iter_mut().for_each(|b| *b = next());
        for full in [false, true] {
            let p = Picture { w: W, h: H, y: &y, u: &u, v: &v, y_stride: W, uv_stride: CW, ss: (1, 1), mono: false, bit_depth: 8, full };
            assert!(fits(&p));
            for m in [Matrix::Kr(KR_KB_601), Matrix::Kr(KR_KB_709)] {
                for (dw, dh) in [(3usize, 2usize), (5, 4), (11, 9), (14, 10)] {
                    let (mut cols, mut at, mut n) = ([0usize; 14], [0usize; 14], 0usize);
                    for c in 0..dw {
                        let sx = (c * W / dw).min(W - 1);
                        if n == 0 || cols[n - 1] != sx {
                            cols[n] = sx;
                            n += 1;
                        }
                        at[c] = n - 1;
                    }
                    let (mut ry, mut ru, mut rv) = ([0u8; 14], [0u8; 14], [0u8; 14]);
                    let (mut gathered, mut line) = ([0u8; 14 * 4], [0u8; W * 4]);
                    let (mut converted, mut last) = (0usize, usize::MAX);
                    nearest_rows(&p, dw, dh, &mut ry, &mut ru, &mut rv, |r, g| {
                        to_rgba(g, m, Chroma::Nearest, false, &mut gathered);
                        let sy = (r * H / dh).min(H - 1);
                        if last != sy {
                            to_rgba_cols(&p, sy, sy + 1, cols[..n].iter().copied(), m, Chroma::Nearest, false, &mut line);
                            converted += n;
                            last = sy;
                        }
                        for c in 0..dw {
                            assert_eq!(line[at[c] * 4..at[c] * 4 + 4], gathered[c * 4..c * 4 + 4], "{full} {m:?} {dw}x{dh} row {r} col {c}");
                        }
                    });
                    assert_eq!(n, dw.min(W), "{dw}x{dh}");
                    assert_eq!(converted, dh.min(H) * n, "{dw}x{dh}");
                }
            }
        }
    }

    #[test]
    fn area_rows_hand() {
        // 4x2 4:2:0 (the nearest KAT's picture) to 2x1: luma boxes {0,1,4,5} and {2,3,6,7}, means (10 + 2) / 4 = 3 and
        // (18 + 2) / 4 = 5; each box's chroma is one sample.
        let (y, u, v) = ([0u8, 1, 2, 3, 4, 5, 6, 7], [100u8, 101], [200u8, 201]);
        let p = Picture { w: 4, h: 2, y: &y, u: &u, v: &v, y_stride: 4, uv_stride: 2, ss: (1, 1), mono: false, bit_depth: 8, full: false };
        let (mut ry, mut ru, mut rv) = ([0u8; 6], [0u8; 6], [0u8; 6]);
        let mut n = 0;
        area_rows(&p, 2, 1, &mut ry, &mut ru, &mut rv, |r, s| {
            assert_eq!((r, s.w, s.h, s.ss, s.y_stride, s.mono), (0, 2, 1, (0, 0), 2, false));
            assert_eq!((s.y, s.u, s.v), (&[3u8, 5][..], &[100u8, 101][..], &[200u8, 201][..]));
            n += 1;
        });
        assert_eq!(n, 1);
        // ratio 1: the source itself, nearest_rows' rows
        let (mut ny, mut nu, mut nv) = ([0u8; 6], [0u8; 6], [0u8; 6]);
        let mut want = [[0u8; 12]; 2];
        nearest_rows(&p, 4, 2, &mut ny, &mut nu, &mut nv, |r, s| {
            want[r][..4].copy_from_slice(s.y);
            want[r][4..8].copy_from_slice(s.u);
            want[r][8..].copy_from_slice(s.v);
        });
        area_rows(&p, 4, 2, &mut ry, &mut ru, &mut rv, |r, s| {
            assert_eq!((s.y, s.u, s.v), (&want[r][..4], &want[r][4..8], &want[r][8..]), "row {r}");
        });
        // 6x4 4:2:0 (y = 0..24, chroma 3x2 = 10..60) to 3x2: 2x2 luma boxes, one chroma sample each.
        let mut y6 = [0u16; 24];
        y6.iter_mut().enumerate().for_each(|(i, b)| *b = i as u16);
        let (u6, v6) = ([10u16, 20, 30, 40, 50, 60], [61u16, 62, 63, 64, 65, 66]);
        let p6 = Picture { w: 6, h: 4, y: &y6, u: &u6, v: &v6, y_stride: 6, uv_stride: 3, ss: (1, 1), mono: false, bit_depth: 10, full: false };
        let (mut qy, mut qu, mut qv) = ([0u16; 3], [0u16; 3], [0u16; 3]);
        let mut got = [[0u16; 9]; 2];
        area_rows(&p6, 3, 2, &mut qy, &mut qu, &mut qv, |r, s| {
            got[r][..3].copy_from_slice(s.y);
            got[r][3..6].copy_from_slice(s.u);
            got[r][6..].copy_from_slice(s.v);
        });
        // (0+1+6+7+2)/4 = 4, (2+3+8+9+2)/4 = 6, (4+5+10+11+2)/4 = 8; the second row's boxes are 48 more: 16, 18, 20
        assert_eq!(got[0], [4, 6, 8, 10, 20, 30, 61, 62, 63]);
        assert_eq!(got[1], [16, 18, 20, 40, 50, 60, 64, 65, 66]);
        // a non-integer ratio, mono: 5 to 2 columns, boxes [0, 2) and [2, 5): (30 + 1) / 2 = 15, (120 + 1) / 3 = 40; no chroma
        let m5 = [10u8, 20, 30, 40, 50];
        let pm = Picture { w: 5, h: 1, y: &m5, u: &[], v: &[], y_stride: 5, uv_stride: 0, ss: (0, 0), mono: true, bit_depth: 8, full: true };
        assert!(fits(&pm));
        area_rows(&pm, 2, 1, &mut ry, &mut [], &mut [], |_, s| {
            assert!(s.mono && s.u.is_empty() && s.v.is_empty());
            assert_eq!(s.y, &[15u8, 40][..]);
        });
    }

    #[test]
    fn area_cost_line() {
        // The host cost of the two present paths on a 1080p 8-bit 4:2:0 picture in a 640x360 fit (scale + the ONE converter):
        // printed for the record, never asserted (KERNELSCALEONEARM B980; SCALE-AREA-DEFAULT waits for the metal number).
        const SW: usize = 1920;
        const SH: usize = 1080;
        let y: std::vec::Vec<u8> = (0..SW * SH).map(|i| (i * 7 % 251) as u8).collect();
        let (u, v) = (std::vec![128u8; SW / 2 * SH / 2], std::vec![120u8; SW / 2 * SH / 2]);
        let p = Picture { w: SW, h: SH, y: &y, u: &u, v: &v, y_stride: SW, uv_stride: SW / 2, ss: (1, 1), mono: false, bit_depth: 8, full: false };
        let (dw, dh) = (640usize, 360usize);
        let (mut ry, mut ru, mut rv, mut rgba) = (std::vec![0u8; dw], std::vec![0u8; dw], std::vec![0u8; dw], std::vec![0u8; dw * 4]);
        let mut sink = 0u64;
        let t = std::time::Instant::now();
        nearest_rows(&p, dw, dh, &mut ry, &mut ru, &mut rv, |_, s| {
            to_rgba(s, Matrix::Kr(KR_KB_709), Chroma::Nearest, false, &mut rgba);
            sink += rgba[0] as u64;
        });
        let nearest_us = t.elapsed().as_micros();
        let t = std::time::Instant::now();
        area_rows(&p, dw, dh, &mut ry, &mut ru, &mut rv, |_, s| {
            to_rgba(s, Matrix::Kr(KR_KB_709), Chroma::Nearest, false, &mut rgba);
            sink += rgba[0] as u64;
        });
        let area_us = t.elapsed().as_micros();
        std::println!("[yuv] scale cost {}x{} -> {}x{} nearest_us={} area_us={} (sink {})", SW, SH, dw, dh, nearest_us, area_us, sink);
    }
}

// ── RESAMPLE-AREA (LEDGER SR1411): the exact box downscale (named tail block) ─────────────────────────────────────────────
// [`box_rows`] sits beside [`nearest_rows`] and [`area_rows`] and changes neither (the kernel Player calls both). Output
// column `c` of `dw` covers source columns [c * sw / dw, (c + 1) * sw / dw) in REAL coordinates: in units of 1 / (sw * dw)
// source pixel x covers [x * dw, (x + 1) * dw) and output c covers [c * sw, (c + 1) * sw), so every overlap is an integer
// (at most dw) and an output's weights sum to EXACTLY sw (rows: sh). The sample is round_half_up(S / D) with S = the sum of
// ox * oy * v over the covered pixels and D = sw * sh: one rounding, no fixed point lost, a constant picture stays exactly
// that colour at every ratio. Bounds (sides <= 65536): a horizontal partial <= 255 * sw < 2^24 (u32), S + D / 2 < 2^40
// (u64), positions <= 2^32 (u64: a 32-bit usize is never assumed). A downscale on both axes only (dw <= sw, dh <= sh): each
// source pixel splits between at most two output columns and each source row between at most two output rows, so every
// source pixel is read once (two accumulator rows). The division by D is one exact reciprocal per call ([`Recip`]).

/// RESAMPLE-AREA (SR1411): division by a fixed `d` (1 <= d <= 2^32) as one u128 multiply and shift, exact for every
/// numerator below 2^`n` (n <= 64). With `l = ceil(log2 d)` and `m = ceil(2^(n + l) / d)`: m = (2^(n + l) + e) / d with
/// 0 <= e < d, so N * m / 2^(n + l) = N / d + N * e / (d * 2^(n + l)), and the second term is < 2^n * d / (d * 2^(n + l)) =
/// 2^-l <= 1 / d; the fraction of N / d is at most (d - 1) / d, so the sum stays below the next integer and the floor is
/// floor(N / d). N * m < 2^n * 2^(n + 1) + 2^n fits u128 for n <= 63.
#[derive(Debug, Clone, Copy)]
pub struct Recip {
    m: u128,
    k: u32,
}

impl Recip {
    /// The reciprocal of `d` for numerators below 2^`n`; `None` outside 1 <= d <= 2^32, 1 <= n <= 63.
    pub fn new(d: u64, n: u32) -> Option<Recip> {
        if d == 0 || d > 1 << 32 || n == 0 || n > 63 {
            return None;
        }
        let l = if d == 1 { 0 } else { 64 - (d - 1).leading_zeros() };
        let k = n + l;
        Some(Recip { m: (1u128 << k).div_ceil(d as u128), k })
    }
    /// floor(num / d), exact for num < 2^n.
    #[inline]
    pub fn div(&self, num: u64) -> u64 {
        ((num as u128 * self.m) >> self.k) as u64
    }
}

/// THE BOX SCALER (exact area average, SR1411): the `s` rect of `src` (rows `stride` samples, `N` channels of u8 a
/// sample) box-averaged to `dw x dh`, each output row handed to `row(r, &out[..dw])` in order. Caller scratch: `h` at least
/// `(dw + 1) * N`, `acc` at least `2 * dw * N`, `out` at least `dw`. Returns false and does NOTHING (no row handed, no
/// scratch read back) outside its precondition: `N >= 1`; `1 <= dw <= s.w <= 65536`; `1 <= dh <= s.h <= 65536`; the rect
/// inside `src` (`s.x + s.w <= stride`, its last row in `src`); the scratch long enough. A caller falls to
/// [`nearest_rows`] on false. At ratio 1 it is a byte copy.
#[allow(clippy::too_many_arguments)]
pub fn box_rows<const N: usize>(src: &[[u8; N]], stride: usize, s: Rect, dw: usize, dh: usize, h: &mut [u32], acc: &mut [u64], out: &mut [[u8; N]], mut row: impl FnMut(usize, &[[u8; N]])) -> bool {
    let (sw, sh) = (s.w, s.h);
    let last = (s.y + sh).checked_sub(1).and_then(|y| y.checked_mul(stride)).and_then(|o| o.checked_add(s.x + sw));
    let ok = N >= 1
        && (1..=65536).contains(&sw)
        && (1..=65536).contains(&sh)
        && (1..=sw).contains(&dw)
        && (1..=sh).contains(&dh)
        && s.x.checked_add(sw).is_some_and(|e| e <= stride)
        && last.is_some_and(|e| e <= src.len())
        && h.len() >= (dw + 1) * N
        && acc.len() >= 2 * dw * N
        && out.len() >= dw;
    if !ok {
        return false;
    }
    let den = sw as u64 * sh as u64;
    let recip = Recip::new(den, 40).expect("1 <= sw * sh <= 2^32"); // S + D / 2 < 255 * 2^32 + 2^31 < 2^40
    let n = dw * N;
    let (cur, nxt) = acc[..2 * n].split_at_mut(n);
    cur.fill(0);
    nxt.fill(0);
    let (mut cur, mut nxt) = (cur, nxt);
    let h = &mut h[..n + N];
    let (dw64, dh64, sw64, sh64) = (dw as u64, dh as u64, sw as u64, sh as u64);
    let mut r = 0usize;
    for y in 0..sh {
        // horizontal: h[c] = sum over the row of ox * v (source pixel x spans [x * dw, (x + 1) * dw))
        h.fill(0);
        let line = &src[(s.y + y) * stride + s.x..(s.y + y) * stride + s.x + sw];
        if sw % dw == 0 {
            // an integer ratio: no source pixel straddles an output edge, every weight is dw (the same S, branch-free)
            for (hc, run) in h.chunks_exact_mut(N).zip(line.chunks_exact(sw / dw)) {
                let mut t = [0u32; N];
                for px in run {
                    for k in 0..N {
                        t[k] += px[k] as u32;
                    }
                }
                for k in 0..N {
                    hc[k] = dw as u32 * t[k];
                }
            }
        } else {
        let (mut c, mut a, mut edge) = (0usize, 0u64, sw64);
        for px in line {
            let b = a + dw64;
            let hc = &mut h[c * N..c * N + 2 * N];
            if b <= edge {
                for k in 0..N {
                    hc[k] += dw as u32 * px[k] as u32;
                }
                if b == edge {
                    c += 1;
                    edge += sw64;
                }
            } else {
                let w0 = (edge - a) as u32;
                let w1 = dw as u32 - w0;
                for k in 0..N {
                    hc[k] += w0 * px[k] as u32;
                    hc[N + k] += w1 * px[k] as u32;
                }
                c += 1;
                edge += sw64;
            }
            a = b;
        }
        }
        // vertical: the row's weight to output row r (and the rest to r + 1)
        let (ya, yb, yedge) = (y as u64 * dh64, (y as u64 + 1) * dh64, (r as u64 + 1) * sh64);
        let w0 = if yb <= yedge { dh64 } else { yedge - ya };
        for (o, &v) in cur.iter_mut().zip(h[..n].iter()) {
            *o += w0 * v as u64;
        }
        if yb > yedge {
            let w1 = dh64 - w0;
            for (o, &v) in nxt.iter_mut().zip(h[..n].iter()) {
                *o += w1 * v as u64;
            }
        }
        if yb >= yedge {
            for (o, a) in out[..dw].iter_mut().zip(cur.chunks_exact(N)) {
                for k in 0..N {
                    o[k] = recip.div(a[k] + den / 2) as u8;
                }
            }
            row(r, &out[..dw]);
            r += 1;
            core::mem::swap(&mut cur, &mut nxt);
            nxt.fill(0);
        }
    }
    true
}

#[cfg(test)]
mod box_kats {
    extern crate std;
    use super::*;
    use std::vec;
    use std::vec::Vec;

    /// The closed form, two plain loops and one u64 division per sample (the reference the streaming form is held to;
    /// never `box_rows` itself): out(c, r) = round_half_up(sum ox * oy * v / (sw * sh)) with the overlaps by definition.
    fn reference<const N: usize>(src: &[[u8; N]], sw: usize, sh: usize, dw: usize, dh: usize) -> Vec<[u8; N]> {
        let ov = |x: usize, c: usize, s: usize, d: usize| ((x + 1) * d).min((c + 1) * s).saturating_sub((x * d).max(c * s)) as u64;
        let den = (sw * sh) as u64;
        let mut out = vec![[0u8; N]; dw * dh];
        for r in 0..dh {
            for c in 0..dw {
                for k in 0..N {
                    let mut s = 0u64;
                    for y in 0..sh {
                        let oy = ov(y, r, sh, dh);
                        if oy == 0 {
                            continue;
                        }
                        for x in 0..sw {
                            s += oy * ov(x, c, sw, dw) * src[y * sw + x][k] as u64;
                        }
                    }
                    out[r * dw + c][k] = ((s + den / 2) / den) as u8;
                }
            }
        }
        out
    }

    fn run<const N: usize>(src: &[[u8; N]], sw: usize, sh: usize, dw: usize, dh: usize) -> Option<Vec<[u8; N]>> {
        let (mut h, mut acc, mut out) = (vec![0u32; (dw + 1) * N], vec![0u64; 2 * dw * N], vec![[0u8; N]; dw]);
        let mut got = Vec::new();
        let mut rows = Vec::new();
        let ok = box_rows(src, sw, Rect { w: sw, h: sh, x: 0, y: 0 }, dw, dh, &mut h, &mut acc, &mut out, |r, o| {
            rows.push(r);
            got.extend_from_slice(o);
        });
        assert_eq!(rows, (0..if ok { dh } else { 0 }).collect::<Vec<_>>(), "rows in order, each once");
        ok.then_some(got)
    }

    fn lcg(n: usize, seed: u32) -> Vec<[u8; 4]> {
        let mut s = seed;
        (0..n)
            .map(|_| {
                let mut p = [0u8; 4];
                for b in &mut p {
                    s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    *b = (s >> 24) as u8;
                }
                p
            })
            .collect()
    }

    #[test]
    fn resamplearea_recip_is_exact() {
        // exhaustive over a reduced range: every d in 1..=4096, every numerator below 2^12
        for d in 1..=4096u64 {
            let q = Recip::new(d, 12).unwrap();
            for num in 0..1u64 << 12 {
                assert_eq!(q.div(num), num / d, "{num} / {d}");
            }
        }
        // the extremes the scaler uses: d up to 2^32, numerators up to 2^40 - 1
        let big = [1u64, 2, 3, 255, 65_536, 65_535 * 65_536, (1 << 32) - 1, 1 << 32, 1920 * 1080, 3840 * 2160, 1081 * 1079];
        for &d in &big {
            let q = Recip::new(d, 40).unwrap();
            for &num in &[0u64, 1, d - 1, d, d + 1, (1 << 40) - 1, (1 << 40) - d, 255 * d + d / 2, 255 * d + d - 1, 123_456_789_012] {
                if num < 1 << 40 {
                    assert_eq!(q.div(num), num / d, "{num} / {d}");
                }
            }
            for i in 0..100_000u64 {
                let num = (i + 1).wrapping_mul(11_400_714_819_323_198_485) & ((1 << 40) - 1);
                assert_eq!(q.div(num), num / d, "{num} / {d}");
            }
        }
        assert!(Recip::new(0, 40).is_none() && Recip::new((1 << 32) + 1, 40).is_none() && Recip::new(5, 64).is_none());
    }

    #[test]
    fn resamplearea_constant_stays_constant() {
        for (sw, dw) in [(1080usize, 360usize), (1080, 361), (1920, 640), (7, 3), (5, 2), (3, 3), (1, 1), (13, 1)] {
            for v in [0u8, 1, 127, 128, 254, 255] {
                let p = [v, 255 - v, v / 2, 255];
                assert!(run(&vec![p; sw * 3], sw, 3, dw, 2).unwrap().iter().all(|&o| o == p), "{sw}->{dw} {v}");
                assert!(run(&vec![p; 3 * sw], 3, sw, 2, dw).unwrap().iter().all(|&o| o == p), "rows {sw}->{dw} {v}");
            }
        }
    }

    #[test]
    fn resamplearea_checker_is_the_exact_mid() {
        // a one-pixel checkerboard at 2:1: (10 + 201) / 2 = 105.5, half up: 106 (nearest gives 10 or 201: the go-red)
        let s: Vec<[u8; 1]> = (0..8 * 8).map(|i| [if (i % 8 + i / 8) % 2 == 0 { 10 } else { 201 }]).collect();
        assert!(run(&s, 8, 8, 4, 4).unwrap().iter().all(|o| o[0] == 106));
        let mut ry = [[0u8; 1]; 4];
        let pic = Picture { w: 8, h: 8, y: &s, u: &[], v: &[], y_stride: 8, uv_stride: 0, ss: (0, 0), mono: true, bit_depth: 8, full: true };
        nearest_rows(&pic, 4, 4, &mut ry, &mut [], &mut [], |_, r| assert!(r.y.iter().all(|o| o[0] == 10 || o[0] == 201)));
    }

    #[test]
    fn resamplearea_energy_is_kept_to_the_rounding_bound() {
        // one bright pixel anywhere in 7 x 5, to 3 x 2: |sum(out) * A - 210| <= dw * dh * A / 2, A = 35 / 6
        for at in 0..35 {
            let mut s = vec![[0u8; 1]; 35];
            s[at] = [210];
            let o = run(&s, 7, 5, 3, 2).unwrap();
            let e = o.iter().map(|p| p[0] as f64).sum::<f64>() * 35.0 / 6.0;
            assert!((e - 210.0).abs() <= 6.0 * 35.0 / 6.0 / 2.0, "at {at}: {e}");
        }
    }

    #[test]
    fn resamplearea_ramp_stays_monotone() {
        for (sw, dw) in [(255usize, 100usize), (256, 3), (1000, 999), (17, 16)] {
            let s: Vec<[u8; 1]> = (0..sw).map(|x| [(x * 255 / (sw - 1)) as u8]).collect();
            let o = run(&s, sw, 1, dw, 1).unwrap();
            assert!(o.windows(2).all(|w| w[0][0] <= w[1][0]), "{sw}->{dw}: {o:?}");
        }
    }

    #[test]
    fn resamplearea_streaming_equals_the_closed_form() {
        for (sw, sh, dw, dh) in [(7usize, 5usize, 3usize, 2usize), (64, 48, 26, 20), (64, 48, 32, 24), (33, 25, 7, 4), (16, 9, 16, 9), (5, 1, 2, 1), (1, 7, 1, 3), (1, 1, 1, 1), (40, 30, 39, 1), (9, 9, 1, 1)] {
            let s = lcg(sw * sh, (sw * 31 + sh) as u32);
            assert_eq!(run(&s, sw, sh, dw, dh).unwrap(), reference(&s, sw, sh, dw, dh), "{sw}x{sh}->{dw}x{dh}");
        }
        // ratio 1: a byte copy
        let s = lcg(12 * 5, 9);
        assert_eq!(run(&s, 12, 5, 12, 5).unwrap(), s);
    }

    #[test]
    fn resamplearea_edges() {
        // 1 x N, N x 1, 1 x 1, and a MAX_RASTER_SIDE row (16384 -> 1: the mean of the row)
        let col: Vec<[u8; 1]> = (0..9).map(|i| [i * 20]).collect();
        assert_eq!(run(&col, 1, 9, 1, 3).unwrap(), reference(&col, 1, 9, 1, 3));
        assert_eq!(run(&col, 9, 1, 2, 1).unwrap(), reference(&col, 9, 1, 2, 1));
        assert_eq!(run(&[[77u8; 1]], 1, 1, 1, 1).unwrap(), vec![[77u8; 1]]);
        let wide: Vec<[u8; 1]> = (0..16384).map(|i| [(i % 2 * 255) as u8]).collect();
        assert_eq!(run(&wide, 16384, 1, 1, 1).unwrap(), vec![[128u8; 1]], "(8192 * 255 + 8192) / 16384 = 128 half up");
        assert_eq!(run(&wide, 16384, 1, 4096, 1).unwrap(), vec![[128u8; 1]; 4096]);
    }

    #[test]
    fn resamplearea_outside_the_precondition_does_nothing() {
        let s = lcg(8 * 4, 3);
        // scratch for any of these shapes: only the precondition refuses
        let (mut h, mut acc, mut out) = (vec![0u32; 256], vec![0u64; 256], vec![[9u8; 4]; 64]);
        let mut rows = 0;
        let mut no = |sw: usize, sh: usize, stride: usize, dw: usize, dh: usize, x: usize| {
            let ok = box_rows(&s, stride, Rect { w: sw, h: sh, x, y: 0 }, dw, dh, &mut h, &mut acc, &mut out, |_, _| rows += 1);
            assert!(!ok, "{sw}x{sh} stride {stride} -> {dw}x{dh} at {x}");
        };
        no(8, 4, 8, 9, 2, 0); // an upscale in x
        no(8, 4, 8, 4, 5, 0); // an upscale in y
        no(8, 4, 8, 0, 2, 0); // an empty output
        no(0, 4, 8, 0, 2, 0); // an empty source
        no(8, 4, 8, 4, 2, 1); // the rect past the stride
        no(8, 5, 8, 4, 2, 0); // the rect past the buffer
        no(8, 4, 7, 4, 2, 0); // a stride shorter than a row
        assert_eq!(rows, 0, "no row handed");
        assert!(out.iter().all(|&o| o == [9u8; 4]), "no output written");
        // scratch too short
        assert!(!box_rows(&s, 8, Rect { w: 8, h: 4, x: 0, y: 0 }, 4, 2, &mut [0u32; 4], &mut acc, &mut out, |_, _| {}));
        assert!(!box_rows(&s, 8, Rect { w: 8, h: 4, x: 0, y: 0 }, 4, 2, &mut h, &mut [0u64; 4], &mut out, |_, _| {}));
        assert!(!box_rows(&s, 8, Rect { w: 8, h: 4, x: 0, y: 0 }, 4, 2, &mut h, &mut acc, &mut [[0u8; 4]; 3], |_, _| {}));
    }

    #[test]
    fn resamplearea_a_sub_rect_is_the_rect_alone() {
        // the rect (x 3, y 2, 6 x 4) of a 12 x 8 picture equals the same pixels cut out first
        let s = lcg(12 * 8, 5);
        let cut: Vec<[u8; 4]> = (2..6).flat_map(|y| s[y * 12 + 3..y * 12 + 9].iter().copied()).collect();
        let (mut h, mut acc, mut out) = (vec![0u32; 16], vec![0u64; 24], vec![[0u8; 4]; 3]);
        let mut got = Vec::new();
        assert!(box_rows(&s, 12, Rect { w: 6, h: 4, x: 3, y: 2 }, 3, 2, &mut h, &mut acc, &mut out, |_, o| got.extend_from_slice(o)));
        assert_eq!(got, reference(&cut, 6, 4, 3, 2));
    }

    #[test]
    fn resamplearea_one_plane_is_area_rows_at_integer_ratios() {
        // RESAMPLE-AREA-ONE's measurement: box_rows (N = 1) against area_rows (mono) at the integer ratios area_rows' whole
        // boxes are exact: the same bytes (both are round_half_up of the box mean at an integer ratio)
        for (sw, sh, k) in [(12usize, 8usize, 2usize), (12, 9, 3), (16, 16, 4), (30, 20, 5), (21, 14, 7), (64, 48, 8), (9, 9, 9)] {
            let s: Vec<[u8; 1]> = lcg(sw * sh, (sw + 7 * k) as u32).iter().map(|p| [p[1]]).collect();
            let y: Vec<u8> = s.iter().map(|p| p[0]).collect();
            let (dw, dh) = (sw / k, sh / k);
            let pic = Picture { w: sw, h: sh, y: &y, u: &[], v: &[], y_stride: sw, uv_stride: 0, ss: (0, 0), mono: true, bit_depth: 8, full: true };
            let mut ry = vec![0u8; dw];
            let mut want = Vec::new();
            area_rows(&pic, dw, dh, &mut ry, &mut [], &mut [], |_, r| want.extend(r.y.iter().map(|&v| [v])));
            assert_eq!(run(&s, sw, sh, dw, dh).unwrap(), want, "{sw}x{sh} / {k}");
        }
        // a NON-integer ratio differs (area_rows' boxes are whole pixels of unequal width): measured, not asserted equal
        let s: Vec<[u8; 1]> = (0..7).map(|i| [[0u8, 0, 0, 210, 0, 0, 0][i]]).collect();
        let y: Vec<u8> = s.iter().map(|p| p[0]).collect();
        let pic = Picture { w: 7, h: 1, y: &y, u: &[], v: &[], y_stride: 7, uv_stride: 0, ss: (0, 0), mono: true, bit_depth: 8, full: true };
        let mut ry = vec![0u8; 3];
        let mut whole = Vec::new();
        area_rows(&pic, 3, 1, &mut ry, &mut [], &mut [], |_, r| whole.extend_from_slice(r.y));
        assert_eq!(whole, vec![0, 105, 0], "area_rows: boxes [0,2) [2,4) [4,7): the pixel at 3 is half of its 2-wide box");
        assert_eq!(run(&s, 7, 1, 3, 1).unwrap(), vec![[0], [90], [0]], "box_rows: 210 * 3 / 7 = 90 (the pixel wholly inside c = 1's 7/3 span)");
    }

    #[test]
    #[ignore = "a timing: run once, in release"]
    fn resamplearea_cost() {
        use std::time::Instant;
        for (sw, sh, dw, dh) in [(1920usize, 1080usize, 640usize, 360usize), (3840, 2160, 1920, 1080)] {
            let s: Vec<[u8; 4]> = (0..sw * sh).map(|i| [(i * 7 % 251) as u8, (i * 13 % 241) as u8, (i % 256) as u8, 255]).collect();
            let (mut h, mut acc, mut out, mut ry) = (vec![0u32; (dw + 1) * 4], vec![0u64; 2 * dw * 4], vec![[0u8; 4]; dw], vec![[0u8; 4]; dw]);
            let mut sink = 0u64;
            let n = 10u32;
            let t = Instant::now();
            for _ in 0..n {
                box_rows(&s, sw, Rect { w: sw, h: sh, x: 0, y: 0 }, dw, dh, &mut h, &mut acc, &mut out, |_, r| sink += r[0][0] as u64);
            }
            let b = t.elapsed() / n;
            let pic = Picture { w: sw, h: sh, y: &s, u: &[], v: &[], y_stride: sw, uv_stride: 0, ss: (0, 0), mono: true, bit_depth: 8, full: true };
            let t = Instant::now();
            for _ in 0..n {
                nearest_rows(&pic, dw, dh, &mut ry, &mut [], &mut [], |_, r| sink += r.y[0][0] as u64);
            }
            let a = t.elapsed() / n;
            std::println!("[resamplearea] {sw}x{sh} -> {dw}x{dh} RGBA per frame: nearest {a:?}, box_rows {b:?} [{sink}]");
        }
    }
}
