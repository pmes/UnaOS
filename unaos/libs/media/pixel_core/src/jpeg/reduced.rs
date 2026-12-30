// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! PIXELSIZE (LEDGER SR10620): a JPEG made `k` times smaller while it is read, for a viewer whose window is smaller than
//! the picture, or whose memory is. A baseline file of one scan is read one row of MCUs at a time and nothing of the
//! picture is held but what is shown. Any other file must be held whole until its last scan: all its coefficients when
//! they fit, or each block's mean alone (which IS the picture at 1/8, its colour coarser where that is sampled at half).
//!
//! The IDCT makes the picture at 1/s, `s` the largest of 8, 4, 2, 1 that divides `k` (`scaled.rs`), and
//! [`Reducer`] averages the rest.

use alloc::vec::Vec;

use super::{Bits, Component, Frame, Parsed, Tables, Want, allocate, block, colour, parse, scaled};
use crate::reduce::{Reducer, denom_for, each_denom};
use crate::{Budget, Error, Image, cost};

/// `data` at `1/k` of its size ([`denom_for`] `show`, or more when `budget` bears no more), and `k`; its size.
pub(crate) fn decode(data: &[u8], show: (u32, u32), budget: &Budget) -> Result<(Image, usize, (u32, u32)), Error> {
    let Parsed { frame: f, qt, adobe, jfif, orientation, icc, text, made } = parse(data, Want::Reduced { show }, budget)?;
    let (mut img, k) = match made {
        Some(m) => m,
        None if f.comps[0].coefs.is_empty() => return Err(Error::Malformed("no SOS")),
        None => held(&f, &qt, (adobe, jfif), show)?,
    };
    img.orientation = orientation;
    img.icc = super::icc_join(icc, budget)?;
    img.text = text;
    Ok((img, k, (f.width as u32, f.height as u32)))
}

/// The scan at `seg` is the whole of a baseline picture.
pub(super) fn streams(f: &Frame, seg: &[u8]) -> bool {
    !f.progressive && f.comps[0].coefs.is_empty() && seg.first() == Some(&(f.comps.len() as u8))
}

/// A scan of no block's mean, in a picture kept as its means.
pub(super) fn passed_over(f: &Frame, seg: &[u8]) -> bool {
    f.progressive && f.comps[0].keep.len() == 1 && seg.first().and_then(|&n| seg.get(1 + 2 * n as usize)).is_some_and(|&ss| ss > 0)
}

/// Before the first scan of a picture that is held: every coefficient when they and the picture to be shown fit, else
/// the means.
pub(super) fn store(f: &mut Frame, show: (u32, u32)) -> Result<(), Error> {
    let k = denom_for(f.width as u32, f.height as u32, show);
    let all = 2 * super::samples(&f.comps);
    if f.budget.fits(all + needs(f, k)).is_ok() {
        let held = f.budget.held();
        if allocate(&mut f.comps, f.budget).is_ok() {
            return Ok(());
        }
        f.comps.iter_mut().for_each(|c| c.coefs = Vec::new());
        f.budget.give_to(held);
    }
    for c in f.comps.iter_mut() {
        c.keep = f.budget.filled(1, 0u8)?;
    }
    allocate(&mut f.comps, f.budget)
}

/// The DCT's part of `k`.
fn dct_part(k: usize) -> usize {
    [8, 4, 2].into_iter().find(|s| k % s == 0).unwrap_or(1)
}

/// `f`'s components each at 1/s.
fn scale(f: &mut Frame, s: usize) {
    let (hmax, vmax) = (f.hmax, f.vmax);
    f.scale = s;
    for c in f.comps.iter_mut() {
        c.kxy = scaled::samples_per_block(c.h, c.v, hmax, vmax, s);
        c.k = c.kxy.0.max(c.kxy.1);
    }
}

/// What making the picture at `1/k` out of coefficients holds: a row of MCUs in samples, in planes and in RGBA; the
/// smaller picture.
fn needs(f: &Frame, k: usize) -> u64 {
    let s = dct_part(k);
    let rows = 8 * f.vmax / s;
    let strips: usize = f.comps.iter().map(|c| {
        let (kx, ky) = scaled::samples_per_block(c.h, c.v, f.hmax, f.vmax, s);
        c.pbw * kx * c.v * ky
    }).sum();
    let w = f.width.div_ceil(s);
    (strips + w * rows * (f.comps.len() + 4) + w * 8) as u64 + Reducer::needs(f.width, f.height, k)
}

/// The work of it.
fn costs(f: &Frame, k: usize) -> u64 {
    let s = dct_part(k);
    let made: usize = f.comps.iter().map(|c| {
        let (kx, ky) = scaled::samples_per_block(c.h, c.v, f.hmax, f.vmax, s);
        c.pbw * c.pbh * kx.max(ky) * kx.max(ky)
    }).sum();
    let out = f.width.div_ceil(s) as u64 * f.height.div_ceil(s) as u64;
    super::samples(&f.comps) * cost::JPEG_COEF + (made as u64 + out * f.comps.len() as u64) * cost::JPEG_SAMPLE + out * cost::PLAIN
}

/// Rows of samples to rows of the picture.
struct Rows<'q> {
    qt: &'q [[u16; 64]; 4],
    look: (Option<u8>, bool),
    /// Each component's samples of one row of MCUs, and its row stride.
    strips: Vec<(Vec<u8>, usize)>,
    /// Each component at the output's resolution, for as many rows as an MCU has; those rows' RGBA.
    planes: Vec<Vec<u8>>,
    rgba: Vec<u8>,
    /// Of each component, the sample each output column shows.
    xs: Vec<Vec<u32>>,
    out: Reducer,
}

impl<'q> Rows<'q> {
    fn new(f: &Frame, k: usize, qt: &'q [[u16; 64]; 4], look: (Option<u8>, bool)) -> Result<Self, Error> {
        let (b, s) = (f.budget, f.scale);
        let (w, rows) = (f.width.div_ceil(s), 8 * f.vmax / s);
        let (mut strips, mut planes, mut xs) = (Vec::new(), Vec::new(), Vec::new());
        for c in &f.comps {
            let (kx, ky) = c.kxy;
            strips.push((b.zeroed(c.pbw * kx * c.v * ky)?, c.pbw * kx));
            planes.push(b.zeroed(w * rows)?);
            let mut x = b.empty(w)?;
            x.extend((0..w).map(|x| (x * s * c.h * kx / (8 * f.hmax)).min(c.bw * kx - 1) as u32));
            xs.push(x);
        }
        Ok(Rows { qt, look, strips, planes, rgba: b.zeroed(w * rows * 4)?, xs, out: Reducer::new(f.width, f.height, s, k, b)? })
    }

    /// Row `m` of MCUs, whose block `(bx, by)` of component `i` is `blk(i, bx, by)`.
    fn row(&mut self, f: &Frame, m: usize, blk: impl Fn(usize, usize, usize, &mut [i16; 64])) {
        let (w, h, rows) = (f.width.div_ceil(f.scale), f.height.div_ceil(f.scale), 8 * f.vmax / f.scale);
        let n = rows.min(h.saturating_sub(m * rows));
        let mut coef = [0i16; 64];
        for (i, c) in f.comps.iter().enumerate() {
            let (kx, ky) = c.kxy;
            let (strip, stride) = &mut self.strips[i];
            let stride = *stride;
            for v in 0..c.v {
                let by = m * c.v + v;
                for bx in 0..if by < c.bh { c.bw } else { 0 } {
                    blk(i, bx, by, &mut coef);
                    scaled::samples(c, &coef, &self.qt[c.tq], (bx, by), &mut strip[v * ky * stride + bx * kx..], stride);
                }
            }
            let last = c.bh * ky - 1 - (m * c.v * ky).min(c.bh * ky - 1);
            for y in 0..n {
                let from = &strip[(y * f.scale * c.v * ky / (8 * f.vmax)).min(last) * stride..];
                for (o, &x) in self.planes[i][y * w..(y + 1) * w].iter_mut().zip(&self.xs[i]) {
                    *o = from[x as usize];
                }
            }
        }
        colour(f, &self.planes, w, rows, self.look.0, self.look.1, &mut self.rgba);
        for r in self.rgba.chunks_exact(w * 4).take(n) {
            self.out.row(r);
        }
    }

    fn done(self, b: &Budget) -> Image {
        for (s, _) in self.strips {
            b.free(s);
        }
        self.planes.into_iter().for_each(|p| b.free(p));
        self.xs.into_iter().for_each(|x| b.free(x));
        b.free(self.rgba);
        self.out.done(b)
    }
}

/// A picture whose coefficients are held.
fn held(f: &Frame, qt: &[[u16; 64]; 4], look: (Option<u8>, bool), show: (u32, u32)) -> Result<(Image, usize), Error> {
    let means = f.comps[0].keep.len() == 1;
    each_denom(f.width as u32, f.height as u32, show, f.budget, |k| {
        if means && k % 8 != 0 {
            return Ok(None);
        }
        f.budget.fits(needs(f, k))?;
        let mut g = Frame { comps: f.comps.iter().map(Component::shape).collect(), ..*f };
        scale(&mut g, dct_part(k));
        f.budget.spend(costs(&g, k))?;
        let mut rows = Rows::new(&g, k, qt, look)?;
        for m in 0..f.mcuy {
            rows.row(&g, m, |i, bx, by, blk| {
                let (c, at) = (&f.comps[i], by * f.comps[i].pbw + bx);
                if means {
                    *blk = [0; 64];
                    blk[0] = c.coefs[at];
                } else {
                    blk.copy_from_slice(&c.coefs[at * 64..at * 64 + 64]);
                }
            });
        }
        Ok(Some(rows.done(f.budget)))
    })
}

/// A baseline picture of one scan, whose data starts at `start`.
#[allow(clippy::too_many_arguments)]
pub(super) fn stream(data: &[u8], start: usize, seg: &[u8], f: &Frame, t: &Tables, qt: &[[u16; 64]; 4], look: (Option<u8>, bool), show: (u32, u32)) -> Result<(Image, usize), Error> {
    // The scan's order of components, and each one's tables.
    let n = f.comps.len();
    let mut order = [(0usize, 0usize, 0usize); 4];
    for (i, o) in order.iter_mut().enumerate().take(n) {
        let (id, tt) = (*seg.get(1 + 2 * i).ok_or(Error::Truncated)?, *seg.get(2 + 2 * i).ok_or(Error::Truncated)?);
        let ci = f.comps.iter().position(|c| c.id == id).ok_or(Error::Malformed("SOS component"))?;
        *o = (ci, (tt >> 4) as usize & 3, (tt & 15) as usize & 3);
        if t.dc[o.1].is_none() || t.ac[o.2].is_none() {
            return Err(Error::Malformed("missing huffman table"));
        }
    }
    let line: u64 = f.comps.iter().map(|c| (c.pbw * c.v * 128) as u64).sum();
    each_denom(f.width as u32, f.height as u32, show, f.budget, |k| {
        f.budget.fits(line + needs(f, k))?;
        f.budget.spend(costs(f, k))?;
        let mut g = Frame { comps: f.comps.iter().map(Component::shape).collect(), ..*f };
        scale(&mut g, dct_part(k));
        read(data, start, &g, &order[..n], t, Rows::new(&g, k, qt, look)?).map(Some)
    })
}

fn read(data: &[u8], start: usize, f: &Frame, order: &[(usize, usize, usize)], t: &Tables, mut rows: Rows) -> Result<Image, Error> {
    let mut coefs: Vec<Vec<i16>> = Vec::new();
    for c in &f.comps {
        coefs.push(f.budget.filled(c.pbw * c.v * 64, 0i16)?);
    }
    // One component is read block by block in its own size (A.2.2), whatever its factors say.
    let single = order.len() == 1;
    let (units_x, units_y) = if single { (f.comps[0].bw, f.comps[0].bh) } else { (f.mcux, f.mcuy) };
    let high = if single { f.comps[0].v } else { 1 };
    let (mut br, mut eobrun, mut pred) = (Bits::new(data, start), 0u32, [0i32; 4]);
    let (mut done, mut over) = (0usize, false);
    for m in 0..units_y.div_ceil(high) {
        coefs.iter_mut().for_each(|c| c.fill(0));
        for uy in m * high..((m + 1) * high).min(units_y) {
            for ux in 0..units_x {
                if t.restart > 0 && done > 0 && done % t.restart == 0 && !over {
                    over = !br.restart();
                    pred = [0; 4];
                }
                done += 1;
                crate::steps::tick(1);
                if over || br.dry() {
                    continue;
                }
                for &(ci, dc, ac) in order {
                    let (Some(dc), Some(ac)) = (&t.dc[dc], &t.ac[ac]) else { return Err(Error::Malformed("missing huffman table")) };
                    let c = &f.comps[ci];
                    let (h, v) = if single { (1, 1) } else { (c.h, c.v) };
                    for y in 0..v {
                        for x in 0..h {
                            let row = if single { uy - m * high } else { y };
                            let at = (row * c.pbw + ux * h + x) * 64;
                            block(&mut coefs[ci][at..at + 64], &mut pred[ci], dc, ac, &mut br, &mut eobrun, false, (0, 63, 0, 0))?;
                        }
                    }
                }
            }
        }
        rows.row(f, m, |i, bx, by, blk| {
            let c = &f.comps[i];
            let at = ((by - m * c.v) * c.pbw + bx) * 64;
            blk.copy_from_slice(&coefs[i][at..at + 64]);
        });
    }
    br.end()?;
    coefs.into_iter().for_each(|c| f.budget.free(c));
    Ok(rows.done(f.budget))
}
