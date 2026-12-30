// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! PIXELSIZE (LEDGER SR10620): a picture made as a viewer shows it: in the viewer's words, four bytes a pixel and never held
//! twice, and SMALLER, not refused, when it is too large for the window or for the memory.
//!
//! [`decode_reduced_within`] takes the box the caller will show the picture in. The answer is the picture at `1/k`,
//! `k` the least whole number at which it fits the box (the viewer's own rule), each pixel the mean of the `k x k` it stands
//! for, made row by row while the file is read. When even that is over the budget `k` grows until it is not. At `k = 1` the
//! pixels are [`crate::decode_first_frame_within`]'s, to the bit.
//!
//! JPEG, PNG, lossless WebP, BMP, QOI and camera raws are never held whole, and all of these but PNG and raws are read by ranges
//! ([`decode_reduced_from`]). Of a GIF one byte a pixel is held; of a lossy WebP the planes are (a block is predicted from
//! its neighbours), and of an animated WebP the first frame is; an SVG is drawn at the size asked, and held.

use alloc::vec::Vec;

use crate::budget::Limit;
use crate::source::{Feed, Source};
use crate::{Budget, Error, Format, Image, cost};

/// A picture at `1/denom` of its size.
#[derive(Clone, Debug, PartialEq)]
pub struct Reduced {
    pub width: u32,
    pub height: u32,
    /// `width * height` words, 0xAARRGGBB, not premultiplied.
    pub px: Vec<u32>,
    pub denom: u32,
    /// The size the file has.
    pub full: (u32, u32),
    /// As [`Image`]'s: reported, not applied.
    pub icc: Option<Vec<u8>>,
    pub orientation: u8,
}

impl Reduced {
    pub(crate) fn of((s, k): (Small, usize), full: (u32, u32), icc: Option<Vec<u8>>, orientation: u8) -> Reduced {
        Reduced { width: s.w as u32, height: s.h as u32, px: s.px, denom: k as u32, full, icc, orientation }
    }
    /// The same pixels as [`Image`]'s bytes, a copy.
    pub fn rgba(&self) -> Vec<u8> {
        self.px.iter().flat_map(|&p| [(p >> 16) as u8, (p >> 8) as u8, p as u8, (p >> 24) as u8]).collect()
    }
}

/// What a [`Reducer`] made.
pub(crate) struct Small {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u32>,
}

#[inline]
pub(crate) fn word(p: &[u8]) -> u32 {
    u32::from_be_bytes([p[3], p[0], p[1], p[2]])
}

/// The least whole number by which a `w x h` picture is divided to fit `show`.
pub fn denom_for(w: u32, h: u32, show: (u32, u32)) -> usize {
    w.div_ceil(show.0.max(1)).max(h.div_ceil(show.1.max(1))).max(1) as usize
}

/// `make` at each denominator from [`denom_for`]'s on, until one is within the budget. `None`: not a denominator it makes.
pub(crate) fn each_denom(w: u32, h: u32, show: (u32, u32), budget: &Budget, mut make: impl FnMut(usize) -> Result<Option<Small>, Error>) -> Result<(Small, usize), Error> {
    let (mut k, held) = (denom_for(w, h, show), budget.held());
    let mut last = Error::OverBudget(Limit::Bytes);
    loop {
        // (A decoder that saw an end of the file where a read was refused has made something too.)
        match make(k).and_then(|i| budget.go_on().map(|()| i).map_err(Error::from)) {
            Ok(Some(i)) => return Ok((i, k)),
            Ok(None) => {}
            Err(e) if smaller_may_do(&e) => last = e,
            Err(e) => return Err(e),
        }
        budget.give_to(held);
        budget.lap(budget.left());
        if k >= w.max(h) as usize {
            return Err(last);
        }
        k = if k < 8 { k + 1 } else if k % 8 != 0 { k.next_multiple_of(8) } else { k * 2 };
    }
}

/// A refusal another way of making the picture may not meet.
pub(crate) fn smaller_may_do(e: &Error) -> bool {
    matches!(e, Error::OverBudget(Limit::Pixels | Limit::Bytes | Limit::Work | Limit::Memory) | Error::OutOfMemory)
}

/// `w x h` at `1/k`.
pub(crate) fn size(w: usize, h: usize, k: usize) -> (usize, usize) {
    ((w / k).max(1), (h / k).max(1))
}

/// The mean of a pixel's sums (the colours times their alpha, and the alpha) over `n`.
#[inline]
fn mean(s: [u64; 4], n: u64) -> u32 {
    let c = |v: u64| ((v + s[3] / 2).checked_div(s[3]).unwrap_or(0) as u8) as u32;
    (((s[3] + n / 2) / n) as u32) << 24 | c(s[0]) << 16 | c(s[1]) << 8 | c(s[2])
}

/// Averages rows, given in order from the top, into a smaller picture.
pub(crate) struct Reducer {
    /// Rows and columns to a pixel, of the rows given.
    k: usize,
    w: usize,
    ow: usize,
    oh: usize,
    y: usize,
    /// Of each pixel of the row being made: the red, green and blue times their alpha, and the alpha.
    sums: Vec<[u64; 4]>,
    out: Vec<u32>,
}

impl Reducer {
    pub(crate) fn needs(w: usize, h: usize, k: usize) -> u64 {
        let (ow, oh) = size(w, h, k);
        ow as u64 * 32 + ow as u64 * oh as u64 * 4
    }

    /// Of a `w x h` picture at `1/k`, its rows given at `1/s` of its size already (`s` divides `k`).
    pub(crate) fn new(w: usize, h: usize, s: usize, k: usize, budget: &Budget) -> Result<Self, Error> {
        let (ow, oh) = size(w, h, k);
        budget.makes(ow as u64 * oh as u64)?;
        Ok(Reducer { k: k / s, w: w.div_ceil(s), ow, oh, y: 0, sums: budget.filled(ow, [0u64; 4])?, out: budget.empty(ow * oh)? })
    }

    /// Every row that counts was given.
    pub(crate) fn full(&self) -> bool {
        self.out.len() >= self.ow * self.oh
    }

    pub(crate) fn row(&mut self, rgba: &[u8]) {
        if self.full() {
            return;
        }
        if self.k == 1 {
            self.out.extend(rgba[..self.ow * 4].chunks_exact(4).map(word));
            return;
        }
        for (px, s) in rgba.chunks(self.k * 4).zip(&mut self.sums) {
            for p in px.chunks_exact(4) {
                let a = p[3] as u64;
                s[0] += p[0] as u64 * a;
                s[1] += p[1] as u64 * a;
                s[2] += p[2] as u64 * a;
                s[3] += a;
            }
        }
        self.y += 1;
        if self.y == self.k {
            self.flush();
        }
    }

    /// The row being made is made, out of the `y` rows it was given.
    fn flush(&mut self) {
        for (x, s) in self.sums.iter_mut().enumerate() {
            self.out.push(mean(*s, (self.k.min(self.w - x * self.k) * self.y) as u64));
            *s = [0; 4];
        }
        self.y = 0;
    }

    /// The picture. (Rows that never came, of a picture shorter than `k`, are not in its mean.)
    pub(crate) fn done(mut self, budget: &Budget) -> Small {
        if !self.full() && self.y > 0 {
            self.flush();
        }
        self.out.resize(self.ow * self.oh, 0);
        budget.free(self.sums);
        Small { w: self.ow, h: self.oh, px: self.out }
    }
}

/// Averages pixels given in any order, each once (an interlaced picture's), so every pixel of the picture made has its sums:
/// two words of 16-bit halves up to 1/16, the first of which becomes the picture; above, where the picture is small, four.
/// (A colour is multiplied by its alpha and rounded as it is added: a clear pixel's mean may be one off.)
pub(crate) struct Scatter {
    k: usize,
    w: usize,
    h: usize,
    ow: usize,
    oh: usize,
    sums: [Vec<u32>; 4],
}

impl Scatter {
    pub(crate) fn new(w: usize, h: usize, k: usize, budget: &Budget) -> Result<Self, Error> {
        let (ow, oh) = size(w, h, k);
        budget.makes(ow as u64 * oh as u64)?;
        let n = ow * oh;
        let of = |on: bool| budget.filled(if on { n } else { 0 }, 0u32);
        Ok(Scatter { k, w, h, ow, oh, sums: [of(true)?, of(k > 1)?, of(k > 16)?, of(k > 16)?] })
    }

    /// The pixels of a row at `(x0 + i * dx, y)`.
    pub(crate) fn row(&mut self, y: usize, (x0, dx): (usize, usize), rgba: &[u8]) {
        let (k, oy) = (self.k, y / self.k);
        if oy >= self.oh {
            return;
        }
        let [a, b, c, d] = &mut self.sums;
        let at = |x: usize| Some(oy * self.ow + x / k).filter(|_| x / k < self.ow);
        let of = |p: &[u8], i: usize| (p[i] as u32 * p[3] as u32 + 127) / 255;
        for (i, p) in rgba.chunks_exact(4).enumerate() {
            let Some(o) = at(x0 + i * dx) else { break };
            if k == 1 {
                a[o] = word(p);
            } else if k <= 16 {
                a[o] += of(p, 0) << 16 | of(p, 1);
                b[o] += of(p, 2) << 16 | p[3] as u32;
            } else {
                a[o] = a[o].saturating_add(of(p, 0));
                b[o] = b[o].saturating_add(of(p, 1));
                c[o] = c[o].saturating_add(of(p, 2));
                d[o] = d[o].saturating_add(p[3] as u32);
            }
        }
    }

    pub(crate) fn done(self, budget: &Budget) -> Small {
        let (k, ow, oh) = (self.k, self.ow, self.oh);
        let [mut a, b, c, d] = self.sums;
        if k > 1 {
            for (i, o) in a.iter_mut().enumerate() {
                let s = if k <= 16 { [*o >> 16, *o & 0xFFFF, b[i] >> 16, b[i] & 0xFFFF] } else { [*o, b[i], c[i], d[i]] };
                let n = k.min(self.w - i % ow * k) * k.min(self.h - i / ow * k);
                *o = mean([s[0] as u64 * 255, s[1] as u64 * 255, s[2] as u64 * 255, s[3] as u64], n as u64);
            }
        }
        [b, c, d].into_iter().for_each(|v| budget.free(v));
        Small { w: ow, h: oh, px: a }
    }
}

/// A picture that is held whole already, `at 1/k`; `img` is given back.
pub(crate) fn held(img: Image, show: (u32, u32), budget: &Budget) -> Result<Reduced, Error> {
    let (w, h) = (img.width as usize, img.height as usize);
    let made = each_denom(img.width, img.height, show, budget, |k| {
        budget.work(&[(w as u64 * h as u64, cost::PLAIN)])?;
        let mut r = Reducer::new(w, h, 1, k, budget)?;
        img.rgba.chunks_exact(w * 4).for_each(|row| r.row(row));
        Ok(Some(r.done(budget)))
    })?;
    budget.free(img.rgba);
    Ok(Reduced::of(made, (img.width, img.height), img.icc, img.orientation))
}

/// The first picture of `bytes`, no larger than `show`, within `budget`. See the module's words. Its orientation is reported,
/// as [`Image`]'s is, and `show` is the box as the file is stored.
pub fn decode_reduced_within(bytes: &[u8], show: (u32, u32), budget: &Budget) -> Result<Reduced, Error> {
    match crate::sniff(bytes) {
        Some(Format::Jpeg) => crate::jpeg::reduced::decode(Feed::new(&bytes, budget)?, show, budget),
        Some(Format::Png) if !crate::png::is_animated(bytes) => crate::png::decode_reduced(bytes, show, budget),
        Some(Format::Png) => match crate::png::first_is_default(bytes, budget)? {
            true => crate::png::decode_reduced(bytes, show, budget),
            false => held(crate::decode_first_frame_within(bytes, budget)?, show, budget),
        },
        Some(Format::Gif) => crate::gif::decode_reduced(bytes, show, budget),
        Some(Format::Bmp) => crate::bmp::decode_reduced(&bytes, show, budget),
        Some(Format::Qoi) => crate::qoi::decode_reduced(Feed::new(&bytes, budget)?, show, budget),
        Some(Format::WebP) if crate::webp::is_still(bytes) => crate::webp::decode_reduced(bytes, show, budget),
        #[cfg(feature = "svg")]
        Some(Format::Svg) => crate::svg::decode_reduced(bytes, show, budget),
        None if crate::raw::is_raw(bytes) => {
            let before = budget.held();
            let why = match crate::tiff::decode_reduced(&bytes, show, budget) {
                Err(e @ (Error::Unsupported(_) | Error::Malformed(_) | Error::Truncated)) => e,
                r => return r,
            };
            budget.give_to(before);
            // Of a TIFF that is no camera's, the TIFF reader knows what it is that is not read.
            crate::raw::decode_reduced(bytes, show, budget).map_err(|e| match why {
                Error::Unsupported(s) if !crate::tiff::A_CAMERAS.contains(&s) && !e.is_too_large() => why,
                _ => e,
            })
        }
        _ => held(crate::decode_first_frame_within(bytes, budget)?, show, budget),
    }
}

/// [`decode_reduced_within`] of a file that need not be in memory: a JPEG, a BMP, a QOI, a plain TIFF and a lossless WebP are read a window at a time; any
/// other is read whole, its bytes counted with what is made of them.
pub fn decode_reduced_from(src: &dyn Source, show: (u32, u32), budget: &Budget) -> Result<Reduced, Error> {
    if let Some(b) = src.whole() {
        return decode_reduced_within(b, show, budget);
    }
    let mut head = [0u8; 32];
    let n = src.len().min(32) as usize;
    if !src.read(0, &mut head[..n]) {
        return Err(Error::Truncated);
    }
    match crate::sniff(&head[..n]) {
        Some(Format::Jpeg) => return crate::jpeg::reduced::decode(Feed::new(src, budget)?, show, budget),
        Some(Format::Bmp) => return crate::bmp::decode_reduced(src, show, budget),
        Some(Format::Qoi) => return crate::qoi::decode_reduced(Feed::new(src, budget)?, show, budget),
        Some(Format::WebP) => {
            if let Some(r) = crate::webp::lossless_from(src, show, budget)? {
                return Ok(r);
            }
        }
        None if crate::raw::is_raw(&head[..n]) => {
            let before = budget.held();
            match crate::tiff::decode_reduced(src, show, budget) {
                Err(Error::Unsupported(_) | Error::Malformed(_) | Error::Truncated) => budget.give_to(before),
                r => return r,
            }
        }
        _ => {}
    }
    let mut all = budget.zeroed(usize::try_from(src.len()).map_err(|_| Error::TooLarge)?)?;
    for (i, part) in all.chunks_mut(256 << 10).enumerate() {
        budget.go_on()?;
        if !src.read((i as u64) << 18, part) {
            return Err(Error::Truncated);
        }
    }
    let r = decode_reduced_within(&all, show, budget)?;
    budget.free(all);
    Ok(r)
}
