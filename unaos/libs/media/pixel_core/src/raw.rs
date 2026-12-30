// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! RAWCORE (rmbp-ledger B444) — camera raw as a pixel_core route, through `raw_core` (no second decoder).
//!
//! * FAST — [`decode_preview`]: the embedded JPEG every ARW carries, decoded by pixel_core's own JPEG decoder
//!   (Quick Look, thumbnails, the wallpaper). Milliseconds, and the camera's own colour rendering.
//! * FULL — [`develop`]: the raw strip through raw_core's row decoder and bilinear demosaic to the RGBA8 surface
//!   (Facet's open). No white balance or colour matrix yet: a flat, greenish image (owed after a real file).
//!
//! [`decode`] is FULL when a raw strip is present, else the preview (a plain TIFF this core reads only so far).

use crate::reduce::{Reduced, Small, denom_for, each_denom, held, smaller_may_do, word};
use crate::source::Feed;
use crate::{Budget, Error, Image, cost};

pub use raw_core;

/// A TIFF container (`II*\0` / `MM\0*`).
pub fn is_raw(b: &[u8]) -> bool {
    raw_core::is_tiff(b)
}

/// `image/x-sony-arw` or `image/tiff` (`raw_core::mime_of`).
pub fn mime_of(b: &[u8]) -> Option<&'static str> {
    raw_core::mime_of(b)
}

/// The EXIF facts (camera, lens, exposure, ISO, focal length, taken, size) from a head of the file.
pub fn facts(head: &[u8]) -> Option<raw_core::Facts> {
    raw_core::parse(head).ok().map(|i| i.facts)
}

pub fn map_err(e: raw_core::Error) -> Error {
    match e {
        raw_core::Error::Truncated => Error::Truncated,
        raw_core::Error::NotTiff => Error::UnknownFormat,
        raw_core::Error::Malformed(s) => Error::Malformed(s),
        raw_core::Error::Unsupported(s) => Error::Unsupported(s),
        raw_core::Error::NoRaw => Error::Unsupported("TIFF without a raw strip"),
        raw_core::Error::NoPreview => Error::Unsupported("TIFF without an embedded preview"),
        raw_core::Error::TooLarge => Error::TooLarge,
        raw_core::Error::OutOfMemory => Error::OutOfMemory,
    }
}

/// The embedded JPEG preview of a whole file, decoded. Its EXIF orientation is reported; when the JPEG names
/// none the TIFF's IFD0 Orientation is.
pub fn decode_preview(bytes: &[u8], budget: &Budget) -> Result<Image, Error> {
    let info = raw_core::parse(bytes).map_err(map_err)?;
    preview_of(&info, bytes, budget)
}

fn preview_of(info: &raw_core::RawInfo, bytes: &[u8], budget: &Budget) -> Result<Image, Error> {
    let (o, l) = info.preview_in(bytes.len() as u64).ok_or(map_err(raw_core::Error::NoPreview))?;
    let mut img = crate::jpeg::decode_within(&bytes[o as usize..(o + l) as usize], budget)?;
    if img.orientation == 1 {
        img.orientation = info.orientation;
    }
    Ok(img)
}

/// The raw strip of a whole file, developed at full size (bilinear) to RGBA8 sRGB.
pub fn develop(bytes: &[u8], budget: &Budget) -> Result<Image, Error> {
    let info = raw_core::parse(bytes).map_err(map_err)?;
    develop_of(&info, bytes, budget)
}

/// The strip and its decoder. (A CR2's size is its JPEG's: `d`'s, never the directory's. PIXELSIZE SR2067.)
fn strip_of<'a>(info: &'a raw_core::RawInfo, bytes: &'a [u8]) -> Result<(&'a raw_core::Strip, &'a [u8], raw_core::RowDecoder), Error> {
    let s = info.strip.as_ref().ok_or(map_err(raw_core::Error::NoRaw))?;
    let end = s.offset.checked_add(s.len).filter(|&e| e <= bytes.len() as u64).ok_or(Error::Truncated)?;
    let strip = &bytes[s.offset as usize..end as usize];
    let d = raw_core::RowDecoder::open(s, &mut raw_core::SliceSource(strip)).map_err(map_err)?;
    crate::sides(d.width as u32, d.height as u32)?;
    Ok((s, strip, d))
}

/// What raw_core holds beside the mosaic and the picture: its tables, its rows, a window of 64 KiB for each slice of a CR2.
const BESIDE: u64 = 3 << 20;

fn develop_of(info: &raw_core::RawInfo, bytes: &[u8], budget: &Budget) -> Result<Image, Error> {
    let (s, strip, d) = strip_of(info, bytes)?;
    // PIXELSIZE (SR10620): the 16-bit mosaic and the RGBA8 made from it, 6 bytes a pixel.
    let len = budget.canvas(d.width as u32, d.height as u32, 1)? as u64;
    budget.fits(len + len / 2 + BESIDE)?;
    budget.work(&[(len / 4, 2 * cost::RAW_SAMPLE + cost::RAW_PIXEL)])?;
    budget.take(BESIDE)?;
    budget.take(len / 2)?;
    let m = d.all(strip).map_err(map_err)?;
    let tone = raw_core::Tone::new(s.black, s.white, d.max_code).map_err(map_err)?;
    budget.take(len)?;
    let rgba = raw_core::bilinear_rgba(&m, d.width, d.height, &s.cfa, &tone).map_err(map_err)?;
    budget.free(m);
    budget.give(BESIDE);
    let mut img = Image::still(d.width as u32, d.height as u32, rgba);
    img.orientation = info.orientation;
    Ok(img)
}

/// PIXELSIZE (SR10620): at `1/k` ([`crate::reduce`]): each pixel the mean of its block's samples of each colour, one row of
/// the mosaic held; of a file without a strip, its preview.
pub(crate) fn decode_reduced(bytes: &[u8], show: (u32, u32), budget: &Budget) -> Result<Reduced, Error> {
    let info = raw_core::parse(bytes).map_err(map_err)?;
    if info.strip.is_none() {
        let (o, l) = info.preview_in(bytes.len() as u64).ok_or(map_err(raw_core::Error::NoPreview))?;
        let mut r = crate::jpeg::reduced::decode(Feed::part(&bytes, o, l, budget)?, show, budget)?;
        if r.orientation == 1 {
            r.orientation = info.orientation;
        }
        return Ok(r);
    }
    let (s, strip, d) = strip_of(&info, bytes)?;
    let (w, h) = (d.width as u32, d.height as u32);
    if denom_for(w, h, show) == 1 {
        let before = budget.held();
        match develop_of(&info, bytes, budget) {
            Err(e) if smaller_may_do(&e) => budget.give_to(before),
            r => return held(r?, show, budget),
        }
    }
    let made = each_denom(w, h, show, budget, |k| {
        if k == 1 {
            return Ok(None); // a sample alone has one colour
        }
        let (ow, oh) = ((d.width / k).max(1), (d.height / k).max(1));
        budget.makes((ow * oh) as u64)?;
        budget.take((ow * oh * 4 + ow * 36) as u64 + BESIDE)?;
        budget.work(&[(w as u64 * h as u64, 2 * cost::RAW_SAMPLE + cost::PLAIN)])?;
        let tone = raw_core::Tone::new(s.black, s.white, d.max_code).map_err(map_err)?;
        let mut bin = raw_core::Binner::new(k, ow, oh, s.cfa).map_err(map_err)?;
        d.stream(&mut raw_core::SliceSource(strip), oh * k, |y, row| bin.row(y, row, &tone)).map_err(map_err)?;
        budget.give((ow * 36) as u64 + BESIDE);
        let mut px = budget.empty(ow * oh)?;
        px.extend(bin.rgba.chunks_exact(4).map(word));
        budget.free(bin.rgba);
        Ok(Some(Small { w: ow, h: oh, px }))
    })?;
    Ok(Reduced::of(made, (w, h), None, info.orientation))
}

/// FULL when the file has a raw strip, else its preview; within `budget`.
pub fn decode_within(bytes: &[u8], budget: &Budget) -> Result<Image, Error> {
    let info = raw_core::parse(bytes).map_err(map_err)?;
    if info.strip.is_some() { develop_of(&info, bytes, budget) } else { preview_of(&info, bytes, budget) }
}
