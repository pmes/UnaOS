// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! PIXELSIZE (LEDGER SR10620): a JPEG made at `1/k` while it is read, for a viewer whose window is smaller than the picture, or
//! whose memory is. A baseline file of one scan is read one row of MCUs at a time and nothing of the picture is held but what
//! is shown. Any other file's coefficients come a few bits at a time until its last scan ([`store`]): all are held when they
//! fit; else the file is read up to [`PASSES`] times, each time for the coefficients of a part of its rows; else the four
//! lowest of each block are held, which are the picture at 1/4 to within a few levels; else each block's mean alone, which IS
//! the picture at 1/8 (its colour coarser where that is sampled at half).
//!
//! The IDCT makes the picture at 1/s, `s` the largest of 8, 4, 2, 1 that divides `k` (`scaled.rs`), and
//! [`Reducer`] averages the rest. At `s = 1` the samples and the chroma's upsampling are the full decode's own.

use alloc::vec::Vec;

use super::{Bits, Component, Frame, Parsed, Tables, Want, allocate, block, colour, parse, scaled};
use crate::reduce::{Reduced, Reducer, Small, denom_for, each_denom, smaller_may_do};
use crate::source::Feed;
use crate::{Budget, Error, cost};

/// The most times a file is read for the coefficients that do not fit.
const PASSES: usize = 4;
/// The four lowest coefficients, by their natural index.
const LOWEST: [u8; 4] = [0, 1, 8, 9];

/// `data` at `1/k` of its size ([`denom_for`] `show`, or more when `budget` bears no more).
pub(crate) fn decode(mut data: Feed, show: (u32, u32), budget: &Budget) -> Result<Reduced, Error> {
    let before = budget.held();
    let mut p = parse(&mut data, Want::Reduced { show, bands: true }, budget)?;
    if p.frame.band > 0 {
        let rows = p.frame.band;
        drop(p);
        budget.give_to(before);
        match banded(&mut data, show, rows, budget) {
            Err(e) if smaller_may_do(&e) => budget.give_to(before),
            r => {
                data.close(budget);
                return r;
            }
        }
        p = parse(&mut data, Want::Reduced { show, bands: false }, budget)?;
    }
    data.close(budget);
    let made = match p.made.take() {
        Some(m) => m,
        None if p.frame.comps[0].coefs.is_empty() => return Err(Error::Malformed("no SOS")),
        None => {
            let made = held(&p, show)?;
            p.frame.comps.iter_mut().for_each(|c| forget(c, budget));
            made
        }
    };
    finish(p, made)
}

fn finish(p: Parsed, made: (Small, usize)) -> Result<Reduced, Error> {
    let icc = super::icc_join(p.icc, p.frame.budget)?;
    Ok(Reduced::of(made, (p.frame.width as u32, p.frame.height as u32), icc, p.orientation))
}

/// What a component stored, given back.
fn forget(c: &mut Component, budget: &Budget) {
    budget.free(core::mem::take(&mut c.coefs));
    budget.free(core::mem::take(&mut c.edge));
    budget.free(core::mem::take(&mut c.seen));
}

/// The scan at `seg` is the whole of a baseline picture.
pub(super) fn streams(f: &Frame, seg: &[u8]) -> bool {
    !f.progressive && f.comps[0].coefs.is_empty() && seg.first() == Some(&(f.comps.len() as u8))
}

/// A scan of no block's mean, in a picture kept as its means.
pub(super) fn passed_over(f: &Frame, seg: &[u8]) -> bool {
    f.progressive && f.comps[0].keep.len() == 1 && seg.first().and_then(|&n| seg.get(1 + 2 * n as usize)).is_some_and(|&ss| ss > 0)
}

/// Before the first scan of a picture that is held: what is stored of it, the first that fits with the picture to be shown of
/// the module's four. The second sets [`Frame::band`] and stores nothing.
pub(super) fn store(f: &mut Frame, show: (u32, u32), bands: bool) -> Result<(), Error> {
    let k = denom_for(f.width as u32, f.height as u32, show);
    let (all, blocks) = (2 * super::samples(&f.comps), super::samples(&f.comps) / 64);
    let seen = if f.progressive { blocks * 8 } else { 0 };
    if tried(f, all + needs(f, k), &[], false)? {
        return Ok(());
    }
    let row = all / f.mcuy as u64;
    let rows = f.budget.room().saturating_sub(needs(f, k) + seen + (8 << 10)) / row;
    if bands && rows > 0 && f.mcuy.div_ceil(rows as usize) <= PASSES {
        f.band = rows as usize;
        return Ok(());
    }
    if tried(f, blocks * 8 + seen + needs(f, k.next_multiple_of(4)), &LOWEST, f.progressive)? {
        return Ok(());
    }
    if tried(f, 0, &LOWEST[..1], false)? { Ok(()) } else { Err(crate::budget::Over(crate::Limit::Bytes).into()) }
}

/// `keep` of every block (all 64 when it is empty) is stored, if `need` bytes fit and the allocator has them.
fn tried(f: &mut Frame, need: u64, keep: &[u8], seen: bool) -> Result<bool, Error> {
    let held = f.budget.held();
    let r = f.budget.fits(need).map_err(Error::from).and_then(|()| {
        for c in f.comps.iter_mut() {
            c.keep = f.budget.copied(keep)?;
            c.seen = f.budget.filled(if seen { c.pbw * c.pbh } else { 0 }, 0u64)?;
        }
        allocate(&mut f.comps, f.budget)
    });
    match r {
        Ok(()) => return Ok(true),
        Err(e) if !smaller_may_do(&e) => return Err(e),
        Err(_) => {}
    }
    for c in f.comps.iter_mut() {
        *c = c.shape();
    }
    f.budget.give_to(held);
    Ok(false)
}

/// The store of rows `from..to` of MCUs ([`Want::Band`]).
pub(super) fn store_band(f: &mut Frame, from: usize, to: usize) -> Result<(), Error> {
    for c in f.comps.iter_mut() {
        (c.from, c.to) = (from * c.v, (to * c.v).min(c.pbh));
        c.seen = f.budget.filled(if f.progressive { c.pbw * c.pbh } else { 0 }, 0u64)?;
    }
    allocate(&mut f.comps, f.budget)
}

/// The DCT's part of `k`.
fn dct_part(k: usize) -> usize {
    [8, 4, 2].into_iter().find(|s| k % s == 0).unwrap_or(1)
}

/// `f`'s shape, each component at 1/s, `s` the DCT's part of `k`.
fn scaled_for<'b>(f: &Frame<'b>, k: usize) -> Frame<'b> {
    let s = dct_part(k);
    let mut g = Frame { comps: f.comps.iter().map(Component::shape).collect(), scale: s, ..*f };
    for c in g.comps.iter_mut() {
        c.kxy = scaled::samples_per_block(c.h, c.v, f.hmax, f.vmax, s);
        c.k = c.kxy.0.max(c.kxy.1);
    }
    g
}

/// Rows of samples a component's strip has: one row of MCUs; at full size two, and the row above them, for the upsampling.
fn strip_rows(c: &Component, ky: usize, s: usize) -> usize {
    if s == 1 { 1 + 2 * c.v * ky } else { c.v * ky }
}

/// What making the picture at `1/k` out of coefficients holds: a row of MCUs in samples, in planes and in RGBA; the
/// smaller picture.
fn needs(f: &Frame, k: usize) -> u64 {
    let s = dct_part(k);
    let rows = 8 * f.vmax / s;
    let strips: usize = f.comps.iter().map(|c| {
        let (kx, ky) = scaled::samples_per_block(c.h, c.v, f.hmax, f.vmax, s);
        c.pbw * kx * strip_rows(c, ky, s)
    }).sum();
    let w = f.width.div_ceil(s);
    (strips + w * rows * (f.comps.len() + 4) + w * 4 * f.comps.len()) as u64 + Reducer::needs(f.width, f.height, k)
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

/// How the colours are to be read: Adobe's word on it, and JFIF's.
type Look = (Option<u8>, bool);

/// Rows of samples to rows of the picture.
struct Rows {
    /// Each component's samples ([`strip_rows`]), and its row stride.
    strips: Vec<(Vec<u8>, usize)>,
    /// Each component at the output's resolution, for as many rows as an MCU has; those rows' RGBA.
    planes: Vec<Vec<u8>>,
    rgba: Vec<u8>,
    /// Of each component, the sample each output column shows.
    xs: Vec<Vec<u32>>,
    out: Reducer,
}

impl Rows {
    fn new(f: &Frame, k: usize) -> Result<Self, Error> {
        let (b, s) = (f.budget, f.scale);
        let (w, rows) = (f.width.div_ceil(s), 8 * f.vmax / s);
        let (mut strips, mut planes, mut xs) = (Vec::new(), Vec::new(), Vec::new());
        for c in &f.comps {
            let (kx, ky) = c.kxy;
            strips.push((b.zeroed(c.pbw * kx * strip_rows(c, ky, s))?, c.pbw * kx));
            planes.push(b.zeroed(w * rows)?);
            let mut x = b.empty(w)?;
            x.extend((0..w).map(|x| (x * s * c.h * kx / (8 * f.hmax)).min(c.bw * kx - 1) as u32));
            xs.push(x);
        }
        Ok(Rows { strips, planes, rgba: b.zeroed(w * rows * 4)?, xs, out: Reducer::new(f.width, f.height, s, k, b)? })
    }

    /// Row `m` of MCUs, whose block `(bx, by)` of component `i` is `blk(i, bx, by)`. The rows come in order.
    fn row(&mut self, f: &Frame, m: usize, qt: &[[u16; 64]; 4], look: Look, blk: impl Fn(usize, usize, usize, &mut [i16; 64])) -> Result<(), Error> {
        f.budget.go_on()?;
        let mut coef = [0i16; 64];
        for (i, c) in f.comps.iter().enumerate() {
            let (kx, ky) = c.kxy;
            let (strip, stride) = &mut self.strips[i];
            let stride = *stride;
            let one = c.v * ky * stride;
            let to = if f.scale > 1 {
                0
            } else {
                strip.copy_within(one.., 0); // the row above, and the row of MCUs before this one
                stride + one
            };
            for v in 0..c.v {
                let by = m * c.v + v;
                for bx in 0..if by < c.bh { c.bw } else { 0 } {
                    blk(i, bx, by, &mut coef);
                    scaled::samples(c, &coef, &qt[c.tq], (bx, by), &mut strip[to + v * ky * stride + bx * kx..], stride);
                }
            }
        }
        if f.scale > 1 {
            self.show(f, m, look, Self::nearest);
        } else {
            // A row of MCUs is shown when the one below it is made.
            if m > 0 {
                self.show(f, m - 1, look, |s, f, i, m, n| s.full(f, i, m, n, 1));
            }
            if m + 1 == f.mcuy {
                self.show(f, m, look, |s, f, i, m, n| s.full(f, i, m, n, 1 + 8 * f.comps[i].v));
            }
        }
        Ok(())
    }

    /// The rows of the picture row `m` of MCUs makes, `n` of them, each component put in its plane by `plane`.
    fn show(&mut self, f: &Frame, m: usize, look: Look, plane: impl Fn(&mut Self, &Frame, usize, usize, usize)) {
        let (w, h, rows) = (f.width.div_ceil(f.scale), f.height.div_ceil(f.scale), 8 * f.vmax / f.scale);
        let n = rows.min(h.saturating_sub(m * rows));
        (0..f.comps.len()).for_each(|i| plane(self, f, i, m, n));
        colour(f, &self.planes, w, rows, look.0, look.1, &mut self.rgba);
        self.rgba.chunks_exact(w * 4).take(n).for_each(|r| self.out.row(r));
    }

    /// Each pixel its component's own sample.
    fn nearest(&mut self, f: &Frame, i: usize, m: usize, n: usize) {
        let (c, w, (strip, stride)) = (&f.comps[i], f.width.div_ceil(f.scale), &self.strips[i]);
        let ky = c.kxy.1;
        let last = c.bh * ky - 1 - (m * c.v * ky).min(c.bh * ky - 1);
        for y in 0..n {
            let from = &strip[(y * f.scale * c.v * ky / (8 * f.vmax)).min(last) * stride..];
            for (o, &x) in self.planes[i][y * w..(y + 1) * w].iter_mut().zip(&self.xs[i]) {
                *o = from[x as usize];
            }
        }
    }

    /// As [`super::upsample`] does it, out of the strip, whose row `at` is this row of MCUs' first.
    fn full(&mut self, f: &Frame, i: usize, m: usize, n: usize, at: usize) {
        let (c, w, (strip, stride)) = (&f.comps[i], f.width, &self.strips[i]);
        let stride = *stride;
        // The samples from the row above on, `top` of them above this row of MCUs.
        let top = (m > 0) as usize;
        let p = &strip[(at - top) * stride..];
        let ch = c.ch - (m * 8 * c.v - top);
        let whole = f.hmax % c.h == 0 && f.vmax % c.v == 0;
        let (fx, fy) = (f.hmax / c.h, f.vmax / c.v);
        for y in 0..n {
            let out = &mut self.planes[i][y * w..(y + 1) * w];
            if whole && matches!((fx, fy), (2, 1) | (1, 2) | (2, 2)) {
                let ss = ((fx - 1) as u32, (fy - 1) as u32);
                let bias = if fx == 2 && fy == 2 { (8, 7) } else { (1, 2) };
                for (x, o) in out.iter_mut().enumerate() {
                    *o = yuv_core::fancy(p, stride, (c.cw, ch), ss, (y + top * fy, x), bias) as u8;
                }
            } else {
                let from = &p[(y * c.v / f.vmax + top).min(ch - 1) * stride..];
                for (o, &x) in out.iter_mut().zip(&self.xs[i]) {
                    *o = from[x as usize];
                }
            }
        }
    }

    fn done(self, b: &Budget) -> Small {
        for (s, _) in self.strips {
            b.free(s);
        }
        self.planes.into_iter().for_each(|p| b.free(p));
        self.xs.into_iter().for_each(|x| b.free(x));
        b.free(self.rgba);
        self.out.done(b)
    }
}

/// Block `(bx, by)` as it is stored.
fn stored(c: &Component, bx: usize, by: usize, blk: &mut [i16; 64]) {
    let at = (by - c.from) * c.pbw + bx;
    if c.keep.is_empty() {
        return blk.copy_from_slice(&c.coefs[at * 64..at * 64 + 64]);
    }
    *blk = [0; 64];
    for (&n, &v) in c.keep.iter().zip(&c.coefs[at * c.keep.len()..]) {
        blk[n as usize] = v;
    }
}

/// A picture whose coefficients are held.
fn held(p: &Parsed, show: (u32, u32)) -> Result<(Small, usize), Error> {
    let f = &p.frame;
    // What is kept of a block says at what scales it is the picture.
    let least = match f.comps[0].keep.len() {
        0 => 1,
        1 => 8,
        _ => 4,
    };
    each_denom(f.width as u32, f.height as u32, show, f.budget, |k| {
        if k % least != 0 {
            return Ok(None);
        }
        f.budget.fits(needs(f, k))?;
        f.budget.spend(costs(f, k))?;
        let g = scaled_for(f, k);
        let mut rows = Rows::new(&g, k)?;
        for m in 0..f.mcuy {
            rows.row(&g, m, &p.qt, (p.adobe, p.jfif), |i, bx, by, blk| stored(&f.comps[i], bx, by, blk))?;
        }
        Ok(Some(rows.done(f.budget)))
    })
}

/// A picture read once for every `each` rows of MCUs, whose coefficients alone are held.
fn banded(data: &mut Feed, show: (u32, u32), each: usize, budget: &Budget) -> Result<Reduced, Error> {
    let mut made: Option<(Frame, usize, Rows)> = None;
    let mut from = 0;
    loop {
        let level = budget.held();
        let mut p = parse(data, Want::Band { from, to: from + each }, budget)?;
        let f = &p.frame;
        if f.comps[0].coefs.is_empty() {
            return Err(Error::Malformed("no SOS"));
        }
        let (g, _, rows) = match &mut made {
            Some(m) => m,
            None => {
                let k = denom_for(f.width as u32, f.height as u32, show);
                budget.spend(costs(f, k))?;
                let g = scaled_for(f, k);
                let rows = Rows::new(&g, k)?;
                made.insert((g, k, rows))
            }
        };
        let to = (from + each).min(f.mcuy);
        for m in from..to {
            rows.row(g, m, &p.qt, (p.adobe, p.jfif), |i, bx, by, blk| stored(&f.comps[i], bx, by, blk))?;
        }
        p.frame.comps.iter_mut().for_each(|c| forget(c, budget));
        if to == p.frame.mcuy {
            let Some((_, k, rows)) = made.take() else { return Err(Error::Truncated) };
            return finish(p, (rows.done(budget), k));
        }
        from = to;
        if from > each {
            budget.give_to(level); // (not after the first, which made `rows` too) its profile and text will be read again
        }
    }
}

/// A baseline picture of one scan, whose data starts at `start`.
#[allow(clippy::too_many_arguments)]
pub(super) fn stream(data: &mut Feed, start: usize, seg: &[u8], f: &Frame, t: &Tables, qt: &[[u16; 64]; 4], look: Look, show: (u32, u32)) -> Result<(Small, usize), Error> {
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
        let g = scaled_for(f, k);
        read(data, start, &g, &order[..n], t, qt, look, Rows::new(&g, k)?).map(Some)
    })
}

#[allow(clippy::too_many_arguments)]
fn read(data: &mut Feed, start: usize, f: &Frame, order: &[(usize, usize, usize)], t: &Tables, qt: &[[u16; 64]; 4], look: Look, mut rows: Rows) -> Result<Small, Error> {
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
        rows.row(f, m, qt, look, |i, bx, by, blk| {
            let c = &f.comps[i];
            let at = ((by - m * c.v) * c.pbw + bx) * 64;
            blk.copy_from_slice(&coefs[i][at..at + 64]);
        })?;
    }
    br.end()?;
    coefs.into_iter().for_each(|c| f.budget.free(c));
    Ok(rows.done(f.budget))
}
