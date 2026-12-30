// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! PIXELSIZE (LEDGER SR10620): a picture too large for its viewer's memory is shown SMALLER, not refused.
//!
//! [`decode_reduced_within`] takes the box the caller will show the picture in. The answer is the picture at `1/k`,
//! `k` the least whole number at which it fits the box (the viewer's own rule), each pixel the mean of the `k x k` it stands
//! for, made row by row while the file is read. When even that is over the budget `k` grows until it is not. A picture
//! that is shown at its full size and fits the budget is [`crate::decode_first_frame_within`]'s, to the bit.
//!
//! JPEG, PNG, lossless WebP, BMP, QOI and camera raws are never held whole. Of a lossy WebP the planes are (a block is
//! predicted from its neighbours), and of an animation the first frame is (a compositor needs its canvas); an SVG is drawn at
//! the size asked.

use alloc::vec::Vec;

use crate::budget::Limit;
use crate::{Budget, Error, Format, Image, cost};

/// A picture at `1/denom` of its size.
#[derive(Clone, Debug, PartialEq)]
pub struct Reduced {
    pub image: Image,
    pub denom: u32,
    /// The size the file has.
    pub full: (u32, u32),
}

/// The least whole number by which a `w x h` picture is divided to fit `show`.
pub fn denom_for(w: u32, h: u32, show: (u32, u32)) -> usize {
    w.div_ceil(show.0.max(1)).max(h.div_ceil(show.1.max(1))).max(1) as usize
}

/// `make` at each denominator from [`denom_for`]'s on, until one is within the budget. `None`: not a denominator it makes.
pub(crate) fn each_denom(w: u32, h: u32, show: (u32, u32), budget: &Budget, mut make: impl FnMut(usize) -> Result<Option<Image>, Error>) -> Result<(Image, usize), Error> {
    let (mut k, held) = (denom_for(w, h, show), budget.held());
    let mut last = Error::OverBudget(Limit::Bytes);
    loop {
        match make(k) {
            Ok(Some(i)) => return Ok((i, k)),
            Ok(None) => {}
            Err(e @ (Error::OverBudget(_) | Error::OutOfMemory)) => last = e,
            Err(e) => return Err(e),
        }
        budget.give_to(held);
        if k >= w.max(h) as usize {
            return Err(last);
        }
        k = if k < 8 { k + 1 } else if k % 8 != 0 { k.next_multiple_of(8) } else { k * 2 };
    }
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
    out: Vec<u8>,
}

impl Reducer {
    fn size(w: usize, h: usize, k: usize) -> (usize, usize) {
        ((w / k).max(1), (h / k).max(1))
    }
    pub(crate) fn needs(w: usize, h: usize, k: usize) -> u64 {
        let (ow, oh) = Self::size(w, h, k);
        ow as u64 * 32 + ow as u64 * oh as u64 * 4
    }

    /// Of a `w x h` picture at `1/k`, its rows given at `1/s` of its size already (`s` divides `k`).
    pub(crate) fn new(w: usize, h: usize, s: usize, k: usize, budget: &Budget) -> Result<Self, Error> {
        let (ow, oh) = Self::size(w, h, k);
        budget.makes(ow as u64 * oh as u64)?;
        Ok(Reducer { k: k / s, w: w.div_ceil(s), ow, oh, y: 0, sums: budget.filled(ow, [0u64; 4])?, out: budget.empty(ow * oh * 4)? })
    }

    /// Every row that counts was given.
    pub(crate) fn full(&self) -> bool {
        self.out.len() >= self.ow * self.oh * 4
    }

    pub(crate) fn row(&mut self, rgba: &[u8]) {
        if self.full() {
            return;
        }
        if self.k == 1 {
            self.out.extend_from_slice(&rgba[..self.ow * 4]);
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
            let n = (self.k.min(self.w - x * self.k) * self.y) as u64;
            let c = |v: u64| (v + s[3] / 2).checked_div(s[3]).unwrap_or(0) as u8;
            self.out.extend_from_slice(&[c(s[0]), c(s[1]), c(s[2]), ((s[3] + n / 2) / n) as u8]);
            *s = [0; 4];
        }
        self.y = 0;
    }

    /// The picture. (Rows that never came, of a picture shorter than `k`, are not in its mean.)
    pub(crate) fn done(mut self, budget: &Budget) -> Image {
        if !self.full() && self.y > 0 {
            self.flush();
        }
        self.out.resize(self.ow * self.oh * 4, 0);
        budget.free(self.sums);
        Image::still(self.ow as u32, self.oh as u32, self.out)
    }
}

/// A picture that is held whole already: only its first denominator is made.
pub(crate) fn held(img: Image, show: (u32, u32), budget: &Budget) -> Result<(Image, usize, (u32, u32)), Error> {
    let full = (img.width, img.height);
    let k = denom_for(full.0, full.1, show);
    Ok((reduced(img, k, budget)?, k, full))
}

/// `img` at `1/k`, and `img` given back.
fn reduced(img: Image, k: usize, budget: &Budget) -> Result<Image, Error> {
    if k == 1 {
        return Ok(img);
    }
    let (w, h) = (img.width as usize, img.height as usize);
    budget.work(&[(w as u64 * h as u64, cost::PLAIN)])?;
    let mut r = Reducer::new(w, h, 1, k, budget)?;
    img.rgba.chunks_exact(w * 4).for_each(|row| r.row(row));
    let small = r.done(budget);
    budget.free(img.rgba);
    Ok(Image { rgba: small.rgba, width: small.width, height: small.height, ..Image { rgba: Vec::new(), ..img } })
}

/// The first picture of `bytes`, no larger than `show`, within `budget`. See the module's words. Its orientation is reported,
/// as [`crate::decode`]'s is, and `show` is the box as the file is stored.
pub fn decode_reduced_within(bytes: &[u8], show: (u32, u32), budget: &Budget) -> Result<Reduced, Error> {
    let before = budget.held();
    // At its full size, the decode every other caller gets, when it fits.
    if let Some((w, h)) = crate::size_of(bytes).filter(|&(w, h)| denom_for(w, h, show) == 1) {
        match crate::decode_first_frame_within(bytes, budget) {
            Err(Error::OverBudget(Limit::Bytes | Limit::Pixels) | Error::OutOfMemory) => budget.give_to(before),
            r => return r.map(|image| Reduced { image, denom: 1, full: (w, h) }),
        }
    }
    let (image, k, full) = match crate::sniff(bytes) {
        Some(Format::Jpeg) => crate::jpeg::reduced::decode(bytes, show, budget)?,
        Some(Format::Png) if !crate::png::is_animated(bytes) => crate::png::decode_reduced(bytes, show, budget)?,
        Some(Format::Bmp) => crate::bmp::decode_reduced(bytes, show, budget)?,
        Some(Format::Qoi) => crate::qoi::decode_reduced(bytes, show, budget)?,
        Some(Format::WebP) if crate::webp::is_still(bytes) => crate::webp::decode_reduced(bytes, show, budget)?,
        #[cfg(feature = "svg")]
        Some(Format::Svg) => crate::svg::decode_reduced(bytes, show, budget)?,
        None if crate::raw::is_raw(bytes) => crate::raw::decode_reduced(bytes, show, budget)?,
        _ => {
            held(crate::decode_first_frame_within(bytes, budget)?, show, budget)?
        }
    };
    Ok(Reduced { image, denom: k as u32, full })
}
