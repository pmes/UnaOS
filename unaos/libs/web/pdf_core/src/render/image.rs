// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! Images (ISO 32000-1 §8.9): image XObjects and inline images (§8.9.7, the abbreviations rebuilt as a stream so
//! `filters::decode` is the one decoder) to a premultiplied svg_core `Pixmap`. DCTDecode goes through
//! `pixel_core::jpeg`; raw samples at 1/2/4/8/16 bits per component with /Decode through the colour space; /ImageMask
//! stencils (painted later in the fill colour); /SMask as alpha. CCITTFax and JBIG2 decode to 1-bit rows through
//! `filters::bilevel` and take the stencil or bpc-1 sample path (PDFFAX SR331; a feature their decoders refuse is
//! refused by its name). JPXDecode goes through `filters::jpx` (PDFJPX SR335) to 8-bit samples mapped here by `raw`
//! (§8.9.5: /ColorSpace wins, else the codestream's ICC profile or space; /Decode ignored; /SMaskInData's channel as alpha). Explicit and
//! colour-key /Mask and /Matte are owed (PDF-IMGMASK).

use alloc::rc::Rc;
use alloc::vec;
use alloc::vec::Vec;

use svg_core::raster::Pixmap;

use super::colour::ColourSpace;
use crate::budget::{Kept, Meter, cost};
use crate::doc::Document;
use crate::filters::{self, Decoded};
use crate::object::{Dict, Object, Stream};

/// A decoded image.
pub enum Img {
    /// Colour samples (premultiplied), drawn as they are; `smooth` = /Interpolate.
    Pix { pix: Kept<Pixmap>, smooth: bool },
    /// A stencil: only the alpha channel matters; painted in the fill colour.
    Stencil { pix: Kept<Pixmap>, smooth: bool },
    /// An image codec this core does not decode, by its filter name.
    Refused(&'static str),
}

/// The inline-image abbreviations (§8.9.7, Table 93) as their full keys.
fn full_key(k: &[u8]) -> &[u8] {
    match k {
        b"BPC" => b"BitsPerComponent",
        b"CS" => b"ColorSpace",
        b"D" => b"Decode",
        b"DP" => b"DecodeParms",
        b"F" => b"Filter",
        b"H" => b"Height",
        b"IM" => b"ImageMask",
        b"I" => b"Interpolate",
        b"W" => b"Width",
        k => k,
    }
}

/// An inline image: its dictionary (abbreviated keys) and its data.
pub fn inline(d: Dict, data: Vec<u8>, res: &Dict, doc: &Document, m: &Rc<Meter>) -> Option<Img> {
    let dict = Dict::from_pairs(d.0.into_iter().map(|(k, v)| (full_key(&k).to_vec(), v)).collect());
    decode(&Stream { dict, data }, res, doc, m, 0)
}

/// An image XObject.
pub fn xobject(s: &Stream, res: &Dict, doc: &Document, m: &Rc<Meter>) -> Option<Img> {
    decode(s, res, doc, m, 0)
}

/// `n` samples through a table or a colour space, `each` units apiece.
fn pay(m: &Meter, w: usize, h: usize, each: u64) -> Option<()> {
    m.spend_n(w.saturating_mul(h), each).then_some(())
}

/// Every picture is paid for again each time it is drawn: the pixels it says it has, before they are made.
fn decode(s: &Stream, res: &Dict, doc: &Document, m: &Rc<Meter>, depth: usize) -> Option<Img> {
    let d = &s.dict;
    let get = |k: &[u8]| d.get(k).map(|o| doc.get(o));
    let int = |k: &[u8]| get(k).and_then(|o| o.as_int());
    let w = int(b"Width")?;
    let h = int(b"Height")?;
    if w <= 0 || h <= 0 || (w as u64).checked_mul(h as u64).is_none_or(|n| n > crate::MAX_DECODED as u64 / 4) {
        return None;
    }
    let (w, h) = (w as usize, h as usize);
    let smooth = matches!(get(b"Interpolate"), Some(Object::Bool(true)));
    let stencil = matches!(get(b"ImageMask"), Some(Object::Bool(true)));
    let mut dec = doc.decode(s).ok()?;
    // The decoded samples live beside the pixels made of them.
    let held = m.keep((), dec.data.len())?;
    let (now, bits1) = match bilevel_of(dec, doc, m, w, h) { Ok(v) => v, Err(why) => return Some(Img::Refused(why)) };
    dec = now;
    let mut pix = if let Some(f) = &dec.image_filter {
        match f.as_slice() {
            b"DCTDecode" => {
                // The JPEG's own size wins over /Width /Height (the dictionary is sometimes stale).
                jpeg_pix(&dec.data, w, h, m)?
            }
            // CCITTFax and JBIG2 became 1-bit rows above; JPX decodes through filters::jpx (PDFJPX SR335).
            b"JPXDecode" => match jpx_pix(&dec.data, d, res, doc, m) {
                Ok(p) => p,
                Err(why) => return Some(Img::Refused(why)),
            },
            _ => return Some(Img::Refused("image codec")),
        }
    } else if stencil {
        let decode = nums(doc, get(b"Decode")).unwrap_or_else(|| vec![0.0, 1.0]);
        let paint_on = if decode.first().copied().unwrap_or(0.0) > 0.5 { 1 } else { 0 };
        let row = w.div_ceil(8);
        pay(m, w, h, cost::SAMPLE / 4)?;
        let mut p = m.layer(w, h)?;
        for y in 0..h {
            for x in 0..w {
                let byte = dec.data.get(y * row + x / 8).copied().unwrap_or(0);
                let bit = (byte >> (7 - x % 8)) & 1;
                if bit == paint_on {
                    p.data[(y * w + x) * 4 + 3] = 255;
                }
            }
        }
        return Some(Img::Stencil { pix: p, smooth });
    } else {
        let bpc = if bits1 { 1 } else { int(b"BitsPerComponent").unwrap_or(8) as u32 };
        if !matches!(bpc, 1 | 2 | 4 | 8 | 16) {
            return None;
        }
        let cs = ColourSpace::parse(&get(b"ColorSpace")?, res, doc)?;
        raw(&dec.data, w, h, bpc, &cs, nums(doc, get(b"Decode")), m)?
    };
    drop(dec);
    drop(held);
    // /SMask: a DeviceGray image whose samples are this image's alpha, resampled (nearest) to its size.
    if depth == 0 {
        if let Some(Object::Stream(mut sm)) = get(b"SMask") {
            sm.dict.insert(b"ColorSpace".to_vec(), Object::Name(b"DeviceGray".to_vec()));
            if let Some(Img::Pix { pix: mask, .. }) = decode(&sm, res, doc, m, depth + 1) {
                pay(m, pix.w, pix.h, cost::SAMPLE / 2)?;
                apply_alpha(&mut pix, &mask);
            }
        }
    }
    Some(Img::Pix { pix, smooth })
}

fn nums(doc: &Document, o: Option<Object>) -> Option<Vec<f64>> {
    let o = o?;
    o.as_array()?.iter().map(|x| doc.get(x).as_f64()).collect()
}

/// Raw samples to an opaque pixmap.
fn raw(data: &[u8], w: usize, h: usize, bpc: u32, cs: &ColourSpace, decode: Option<Vec<f64>>, m: &Rc<Meter>) -> Option<Kept<Pixmap>> {
    let n = cs.n();
    if n == 0 {
        return None;
    }
    let decode = decode.filter(|d| d.len() >= 2 * n).unwrap_or_else(|| cs.default_decode(bpc));
    let maxv = ((1u32 << bpc) - 1) as f64;
    let row = (w * n * bpc as usize).div_ceil(8);
    let sample = |y: usize, i: usize| -> u32 {
        let bit = i * bpc as usize;
        let at = y * row + bit / 8;
        match bpc {
            16 => (data.get(at).copied().unwrap_or(0) as u32) << 8 | data.get(at + 1).copied().unwrap_or(0) as u32,
            8 => data.get(at).copied().unwrap_or(0) as u32,
            _ => (data.get(at).copied().unwrap_or(0) as u32 >> (8 - bpc as usize - bit % 8)) & ((1 << bpc) - 1),
        }
    };
    let comp = |k: usize, s: u32| decode[2 * k] + s as f64 * (decode[2 * k + 1] - decode[2 * k]) / maxv;
    let one = cs.weight().1;
    if n == 1 && bpc <= 8 {
        pay(m, w, h, cost::SAMPLE / 2)?;
        m.spend_n(1 << bpc, one).then_some(())?;
    } else {
        pay(m, w, h, one.saturating_add(cost::SAMPLE + cost::SAMPLE / 2 * n as u64))?;
    }
    let mut p = m.layer(w, h)?;
    // One component at up to 8 bits: a lookup table of every sample value.
    let lut: Option<Vec<[f32; 3]>> = (n == 1 && bpc <= 8).then(|| (0..=maxv as u32).map(|s| cs.to_rgb(&[comp(0, s)])).collect());
    let mut comps = vec![0.0; n];
    for y in 0..h {
        for x in 0..w {
            let rgb = match &lut {
                Some(t) => t[sample(y, x) as usize],
                None => {
                    for (k, c) in comps.iter_mut().enumerate() {
                        *c = comp(k, sample(y, x * n + k));
                    }
                    cs.to_rgb(&comps)
                }
            };
            let o = (y * w + x) * 4;
            p.data[o] = (rgb[0] * 255.0 + 0.5) as u8;
            p.data[o + 1] = (rgb[1] * 255.0 + 0.5) as u8;
            p.data[o + 2] = (rgb[2] * 255.0 + 0.5) as u8;
            p.data[o + 3] = 255;
        }
    }
    Some(p)
}

/// Multiply an opaque pixmap by a grey mask (its red channel), nearest-resampled; the result stays premultiplied.
fn apply_alpha(pix: &mut Pixmap, m: &Pixmap) {
    for y in 0..pix.h {
        let my = (y * m.h / pix.h).min(m.h - 1);
        for x in 0..pix.w {
            let mx = (x * m.w / pix.w).min(m.w - 1);
            let a = m.data[(my * m.w + mx) * 4] as u32;
            let o = (y * pix.w + x) * 4;
            for c in &mut pix.data[o..o + 4] {
                *c = svg_core::raster::div255(*c as u32 * a) as u8;
            }
        }
    }
}

/// CCITTFaxDecode / JBIG2Decode (PDFFAX SR331): their rows through `filters::bilevel`, flagged as 1 bit per sample;
/// any other stream passes through. A refusal carries the decoder's feature name, else the filter's.
fn bilevel_of(dec: Decoded, doc: &Document, m: &Meter, w: usize, h: usize) -> Result<(Decoded, bool), &'static str> {
    let name = match dec.image_filter.as_deref() {
        Some(b"CCITTFaxDecode") => "CCITTFaxDecode",
        Some(b"JBIG2Decode") => "JBIG2Decode",
        _ => return Ok((dec, false)),
    };
    match filters::bilevel_in(&dec, &|o| doc.get(o), w, h, m) {
        Ok(data) => Ok((Decoded { data, image_filter: None, image_parms: None }, true)),
        Err(crate::Error::Unsupported(why)) => Err(why),
        Err(_) => Err(name),
    }
}

/// DCTDecode through `pixel_core::jpeg`, held to what is left of the budget: a picture whose full size does not fit is
/// read at a half, a quarter or an eighth of it, and one that does not fit then is missing. pixel_core's own work count
/// is not in this tree yet, so the scans are counted here: each may go over every block again for a dozen bytes.
fn jpeg_pix(data: &[u8], w: usize, h: usize, m: &Rc<Meter>) -> Option<Kept<Pixmap>> {
    use pixel_core::jpeg::{ScaleLimits, decode_scaled};
    m.spend_n(data.len(), JPEG_BYTE).then_some(())?;
    let scans = data.windows(2).filter(|b| *b == [0xFF, 0xDA]).count() as u64;
    let each = JPEG_PIXEL + scans * JPEG_SCAN;
    // A pixel of three full components is six bytes of coefficients, three of planes and four of colour; of a photograph's,
    // half of the first two.
    let spare = m.spare() as u64;
    let limits = ScaleLimits { max_coef_bytes: spare * 6 / 13, max_out_pixels: (spare / 9).min(m.left() / each) };
    for part in [0, 2, 4, 8] {
        let at_least = if part == 0 { (u32::MAX, u32::MAX) } else { ((w as u32).div_ceil(part), (h as u32).div_ceil(part)) };
        match decode_scaled(data, at_least, limits) {
            Ok(s) => {
                let (w, h) = (s.image.width as usize, s.image.height as usize);
                // The coefficients went by the file's size, not the scaled one's.
                pay(m, w, h, JPEG_PIXEL)?;
                m.spend((w * h) as u64 * (s.denom as u64).pow(2) * scans * JPEG_SCAN).then_some(())?;
                let bytes = s.image.rgba.len();
                return m.keep(Pixmap { w, h, data: s.image.rgba }, bytes);
            }
            Err(pixel_core::Error::TooLarge) => {}
            Err(_) => return None,
        }
    }
    // Noted as the budget's: a picture is missing.
    m.room(usize::MAX);
    None
}

/// A byte of entropy-coded data, a pixel written out, and one gone over by one scan.
const JPEG_BYTE: u64 = 10;
const JPEG_PIXEL: u64 = 25;
const JPEG_SCAN: u64 = 5;

/// JPXDecode (PDFJPX SR335): `filters::jpx` decodes the samples and `raw` maps them, so this file stays the one place
/// samples become colour. §8.9.5: /ColorSpace wins when present, else the JP2 colr space, else the component count;
/// /BitsPerComponent and /Decode are ignored; /SMaskInData 1 or 2 takes the channel after the colour channels as the
/// alpha unless an /SMask is present. The codestream's own size wins over /Width /Height (the DCT rule). A refusal
/// carries the decoder's feature name, else "JPXDecode".
fn jpx_pix(data: &[u8], d: &Dict, res: &Dict, doc: &Document, m: &Rc<Meter>) -> Result<Kept<Pixmap>, &'static str> {
    use crate::filters::jpx::{self, Space};
    let img = jpx::decode_in(data, m).map_err(|e| match e {
        crate::Error::Unsupported(why) => why,
        _ => "JPXDecode",
    })?;
    let get = |k: &[u8]| d.get(k).map(|o| doc.get(o));
    let cs = match get(b"ColorSpace") {
        Some(o) => ColourSpace::parse(&o, res, doc).ok_or("JPXDecode")?,
        None => img.icc.as_deref().and_then(|p| super::colour::icc_space(p, None, m)).unwrap_or(match (img.space, img.comps) {
            (Space::Gray, _) | (Space::Unknown, 1 | 2) => ColourSpace::Gray,
            (Space::Rgb, _) | (Space::Unknown, 3) => ColourSpace::Rgb,
            _ => ColourSpace::Cmyk,
        }),
    };
    let n = cs.n();
    if n == 0 || img.comps < n {
        return Err("JPX component count");
    }
    // The samples, and the copy of those that are colour.
    let _held = m.keep((), img.data.len() * if img.comps > n { 2 } else { 1 }).ok_or("JPXDecode")?;
    pay(m, img.w, img.h, img.comps as u64 * 2).ok_or("JPXDecode")?;
    let picked: Option<Vec<u8>> = (img.comps > n).then(|| img.data.chunks_exact(img.comps).flat_map(|px| px[..n].iter().copied()).collect());
    let mut pix = raw(picked.as_deref().unwrap_or(&img.data), img.w, img.h, 8, &cs, None, m).ok_or("JPXDecode")?;
    let smask_in_data = get(b"SMaskInData").and_then(|o| o.as_int()).unwrap_or(0);
    if smask_in_data > 0 && get(b"SMask").is_none() && img.comps > n {
        pay(m, img.w, img.h, cost::SAMPLE / 2).ok_or("JPXDecode")?;
        let mut mask = m.layer(img.w, img.h).ok_or("JPXDecode")?;
        for (i, px) in img.data.chunks_exact(img.comps).enumerate() {
            mask.data[i * 4] = px[n];
        }
        apply_alpha(&mut pix, &mask);
    }
    Ok(pix)
}
