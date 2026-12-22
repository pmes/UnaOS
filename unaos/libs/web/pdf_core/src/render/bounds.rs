// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Aether — shared-core. THUMB-PDF (LEDGER SR1642): a page rendered within bounds, for the small picture of a
//! file ([`Page::render_within`](crate::Page::render_within)). The full render draws what it can and leaves out what it
//! cannot; a small picture is shown to a person who has not opened the file, so here every thing left out is named
//! ([`Interp::lost`]) and the caller shows no picture at all rather than part of a page.

use pixel_core::jpeg::ScaleLimits;
use svg_core::geom::{Path, Transform};
use svg_core::raster::FLATTEN_TOL;
use svg_core::stroke::StrokeStyle;

use super::Interp;
use super::state::refuse;
use crate::object::{Object, Stream};

/// What an image past its bound is refused as.
pub(super) const IMAGE: &str = "image over its bound";
/// The most dashes one stroke is cut into.
const MAX_DASHES: f64 = 200_000.0;

/// The caller's side of a bounded render.
pub trait Watch {
    /// Asked before every operator: true ends the page there (`refused` then names "stopped").
    fn stop(&mut self) -> bool;
    /// What the image about to be decoded will hold at most, in bytes, beside the document and the page.
    fn hold(&mut self, bytes: u64);
}

/// What a bounded render may take.
pub struct Bounds<'b> {
    pub watch: &'b mut dyn Watch,
    /// The most one image may hold while it is decoded and drawn; one that needs more is refused by name.
    pub max_image: u64,
    /// The most one form's (or Type 3 glyph's) content may be, in bytes.
    pub max_content: usize,
    /// A JPEG image is made at 1/2, 1/4 or 1/8 where that covers it as drawn, within these.
    pub jpeg: ScaleLimits,
}

/// One image's fit: the bounds, and the size it is drawn at.
pub struct Fit<'a> {
    watch: &'a mut dyn Watch,
    max: u64,
    jpeg: ScaleLimits,
    at_least: (u32, u32),
    /// What this image holds already (its colours, while its soft mask is decoded).
    pub(super) beside: u64,
}

impl Fit<'_> {
    /// Say that `bytes` more are about to be held; false when that is over the bound.
    pub(super) fn take(&mut self, bytes: u64) -> bool {
        let all = self.beside.saturating_add(bytes);
        if all > self.max {
            return false;
        }
        self.watch.hold(all);
        true
    }
    /// A JPEG at the size it is drawn, or why not.
    pub(super) fn jpeg(&mut self, data: &[u8]) -> Result<pixel_core::Image, &'static str> {
        let f = pixel_core::facts_of(data).filter(|f| f.width > 0 && f.height > 0).ok_or("image")?;
        let s = pixel_core::jpeg::scale_for(f.width, f.height, self.at_least);
        let out = f.width.div_ceil(s) as u64 * f.height.div_ceil(s) as u64;
        // The stream in the document, decrypted and out of its filters; the coefficients (all of a progressive file's,
        // 4:4:4); the planes and the picture, twice.
        let coef = (f.width as u64 * f.height as u64 * 6).min(self.jpeg.max_coef_bytes);
        if !self.take(3 * data.len() as u64 + coef + out * 12) {
            return Err(IMAGE);
        }
        pixel_core::jpeg::decode_scaled(data, self.at_least, self.jpeg).map(|s| s.image).map_err(|e| if e == pixel_core::Error::TooLarge { IMAGE } else { "image" })
    }
    /// A JPEG 2000: whether its samples and the decoder's coefficients fit.
    pub(super) fn jpx(&mut self, data: &[u8]) -> bool {
        // Per sample its coefficient (4), the working line (4) and the byte made; per pixel two pictures.
        crate::filters::jpx::stated(data).is_none_or(|(w, h, n)| self.take(3 * data.len() as u64 + w as u64 * h as u64 * (9 * n as u64 + 8)))
    }
}

/// What an image of `w x h` holds while it is read out of its filters: its samples at most 8 bytes a pixel, the picture
/// 4; for one in an image codec (sized once its own header is in hand) the stream alone.
pub(super) fn raw_holds(s: &Stream, w: usize, h: usize, get: impl Fn(&Object) -> Object) -> u64 {
    let last = match s.dict.get(b"Filter").map(&get) {
        Some(Object::Name(n)) => Some(n),
        Some(Object::Array(a)) => a.last().map(&get).and_then(|o| o.as_name().map(<[u8]>::to_vec)),
        _ => None,
    };
    let coded = matches!(last.as_deref(), Some(b"DCTDecode" | b"DCT" | b"JPXDecode"));
    3 * s.data.len() as u64 + if coded { 0 } else { w as u64 * h as u64 * 12 }
}

/// How an image drawn under `m` on a canvas `w x h` fits `bounds` (none in the full render): the unit square's sides.
pub(super) fn fit<'a>(bounds: &'a mut Option<Bounds<'_>>, m: &Transform, (w, h): (usize, usize)) -> Option<Fit<'a>> {
    let most = (w.max(h) * 4) as f64;
    let side = |x: f64, y: f64| svg_core::fmath::ceil(svg_core::fmath::sqrt(x * x + y * y)).clamp(1.0, most) as u32;
    let at_least = (side(m.a, m.b), side(m.c, m.d));
    bounds.as_mut().map(|b| Fit { watch: &mut *b.watch, max: b.max_image, jpeg: b.jpeg, at_least, beside: 0 })
}

impl Interp<'_, '_, '_> {
    /// A small picture names what was left out; the full render leaves it out as ever.
    pub(super) fn lost(&mut self, what: &'static str) {
        if self.bounds.is_some() {
            refuse(&mut self.refused, what);
        }
    }

    /// Whether the caller ended the page (once ended it stays so).
    pub(super) fn stopped(&mut self) -> bool {
        const STOPPED: &str = "stopped";
        let Some(b) = &mut self.bounds else { return false };
        if self.refused.contains(&STOPPED) || b.watch.stop() {
            refuse(&mut self.refused, STOPPED);
            return true;
        }
        false
    }

    /// Whether a small picture's stroke would be cut into more dashes than anyone could see.
    pub(super) fn too_many_dashes(&self, path: &Path, st: &StrokeStyle, ts: &Transform) -> bool {
        let (Some(_), Some((d, _))) = (&self.bounds, &st.dash) else { return false };
        let scale = svg_core::fmath::sqrt((ts.a * ts.d - ts.b * ts.c).abs());
        let period = d.iter().sum::<f64>() / d.len().max(1) as f64 * scale;
        let polys = path.transform(ts).flatten(FLATTEN_TOL);
        let long: f64 = polys.iter().map(|p| p.0.windows(2).map(|w| { let (x, y) = (w[1].0 - w[0].0, w[1].1 - w[0].1); svg_core::fmath::sqrt(x * x + y * y) }).sum::<f64>()).sum();
        !(long <= period * MAX_DASHES)
    }
}
