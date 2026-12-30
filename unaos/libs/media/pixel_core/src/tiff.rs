// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! PIXELSIZE (LEDGER SR10620): a plain TIFF (6.0, baseline) shown: rows of whole samples, not compressed, 8 or 16 bits, grey,
//! RGB or RGBA, in strips, read a window at a time. Any other (compressed, tiled, in planes, a palette) is refused by name. The
//! first directory of a camera's raw file is a thumbnail and says so: that file is `raw_core`'s.

use crate::reduce::{Reduced, Reducer, each_denom};
use crate::source::{Feed, Source};
use crate::{Budget, Error, cost};

/// The refusals that a camera's raw file is met with.
pub(crate) const A_CAMERAS: [&str; 2] = ["TIFF whose first picture is a thumbnail", "TIFF with pictures inside"];
const CUT: Error = Error::Truncated;

struct Bytes<'f, 'a> {
    f: &'f mut Feed<'a>,
    big: bool,
}
impl Bytes<'_, '_> {
    /// A number of `n` bytes, at most four.
    fn num(&mut self, at: u64, n: usize) -> Result<u32, Error> {
        let mut b = [0u8; 4];
        if self.f.copy(usize::try_from(at).map_err(|_| CUT)?, &mut b[..n]) < n {
            return Err(CUT);
        }
        let v = if self.big { u32::from_be_bytes(b) >> (32 - 8 * n) } else { u32::from_le_bytes(b) };
        Ok(v)
    }
}

/// The numbers of a tag: how many, of how many bytes each, and where.
#[derive(Clone, Copy, Default)]
struct List {
    n: u32,
    size: usize,
    at: u64,
}
impl List {
    fn get(&self, b: &mut Bytes, i: u32) -> Result<u32, Error> {
        if i < self.n { b.num(self.at + i as u64 * self.size as u64, self.size) } else { Err(Error::Malformed("TIFF tag")) }
    }
}

pub fn decode_reduced(src: &dyn Source, show: (u32, u32), budget: &Budget) -> Result<Reduced, Error> {
    let mut feed = Feed::new(src, budget)?;
    let big = feed.get(0) == Some(b'M');
    let mut b = Bytes { f: &mut feed, big };
    let dir = b.num(4, 4)? as u64;
    let (mut w, mut h, mut comp, mut kind, mut planes, mut per, mut spp, mut orient) = (0, 0, 1, u32::MAX, 1, u32::MAX, 1, 1);
    let (mut bits, mut strips, mut extra) = (List::default(), List::default(), List::default());
    let tags = b.num(dir, 2)? as u64;
    if tags > 256 {
        return Err(Error::Malformed("TIFF tags")); // each may turn the window twice
    }
    for i in 0..tags {
        let e = dir + 2 + 12 * i;
        let (tag, form, n) = (b.num(e, 2)?, b.num(e + 2, 2)?, b.num(e + 4, 4)?);
        let size = match form { 1 => 1, 3 => 2, 4 => 4, _ => continue };
        let at = if n as u64 * size as u64 <= 4 { e + 8 } else { b.num(e + 8, 4)? as u64 };
        let l = List { n, size, at };
        match tag {
            254 if l.get(&mut b, 0)? & 1 != 0 => return Err(Error::Unsupported(A_CAMERAS[0])),
            330 => return Err(Error::Unsupported(A_CAMERAS[1])),
            322 | 324 => return Err(Error::Unsupported("tiled TIFF")),
            256 => w = l.get(&mut b, 0)?,
            257 => h = l.get(&mut b, 0)?,
            258 => bits = l,
            259 => comp = l.get(&mut b, 0)?,
            262 => kind = l.get(&mut b, 0)?,
            273 => strips = l,
            274 => orient = l.get(&mut b, 0)?,
            277 => spp = l.get(&mut b, 0)?,
            278 => per = l.get(&mut b, 0)?,
            284 => planes = l.get(&mut b, 0)?,
            338 => extra = l,
            _ => {}
        }
    }
    crate::sides(w, h)?;
    let colours = match kind { 0 | 1 => 1, 2 => 3, _ => return Err(Error::Unsupported("TIFF colours")) };
    if comp != 1 {
        return Err(Error::Unsupported("compressed TIFF"));
    }
    if planes != 1 && spp > 1 {
        return Err(Error::Unsupported("TIFF in planes"));
    }
    if per == 0 || spp < colours || spp > 8 {
        return Err(Error::Malformed("TIFF samples"));
    }
    let deep = bits.get(&mut b, 0)?;
    for i in 1..spp {
        if bits.get(&mut b, i)? != deep {
            return Err(Error::Unsupported("TIFF samples"));
        }
    }
    if deep != 8 && deep != 16 {
        return Err(Error::Unsupported("TIFF samples"));
    }
    // 1: the colours are multiplied by it already; 2: not. Anything else is not how clear a pixel is.
    let alpha = if spp > colours && extra.n > 0 { extra.get(&mut b, 0)? } else { 0 };
    let (wide, step) = (w as usize, (spp * deep / 8) as usize);
    let (one, high) = (deep as usize / 8, if deep == 16 && !big { 1 } else { 0 });
    let colours = colours as usize;
    let line = wide * step;
    let mut rows = Feed::new(src, budget)?; // its own window: the strips' places are elsewhere
    let made = each_denom(w, h, show, budget, |k| {
        let mut out = Reducer::new(wide, h as usize, 1, k, budget)?;
        let (mut row, mut px) = (budget.zeroed(line)?, budget.zeroed(wide * 4)?);
        let mut strip = 0u64;
        for y in 0..h {
            if out.full() {
                break;
            }
            budget.go_on()?;
            budget.work(&[(wide as u64, 2 * cost::PLAIN)])?;
            if y % per == 0 {
                strip = strips.get(&mut b, y / per)? as u64;
            }
            let at = strip + (y % per) as u64 * line as u64;
            if rows.copy(usize::try_from(at).map_err(|_| CUT)?, &mut row) < line {
                return Err(CUT);
            }
            for (p, s) in px.chunks_exact_mut(4).zip(row.chunks_exact(step)) {
                let v = |i: usize| s[i * one + high];
                let a = if alpha == 1 || alpha == 2 { v(colours) } else { 255 };
                for i in 0..3 {
                    let c = v(i.min(colours - 1));
                    let c = if kind == 0 { 255 - c } else { c };
                    p[i] = if alpha == 1 && a > 0 { (c as u32 * 255 / a as u32).min(255) as u8 } else { c };
                }
                p[3] = a;
            }
            out.row(&px);
        }
        budget.free(row);
        budget.free(px);
        Ok(Some(out.done(budget)))
    })?;
    rows.close(budget);
    feed.close(budget);
    Ok(Reduced::of(made, (w, h), None, if (1..=8).contains(&orient) { orient as u8 } else { 1 }))
}
