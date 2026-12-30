// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! Images (ISO 32000-1 §8.9): image XObjects and inline images (§8.9.7, the abbreviations rebuilt as a stream so
//! `filters::decode` is the one decoder) to a premultiplied svg_core `Pixmap`. DCTDecode goes through
//! `pixel_core::jpeg`; raw samples at 1/2/4/8/16 bits per component with /Decode through the colour space; /ImageMask
//! stencils (painted later in the fill colour); /SMask as alpha. CCITTFax and JBIG2 decode to 1-bit rows through
//! `filters::bilevel_rows` and take the stencil or bpc-1 sample path (PDFFAX SR331; a feature their decoders refuse is
//! refused by its name). JPXDecode goes through `filters::jpx` (PDFJPX SR335) to 8-bit samples mapped here by `raw`
//! (§8.9.5: /ColorSpace wins, else the codestream's ICC profile or space; /Decode ignored; /SMaskInData's channel as alpha). Explicit and
//! colour-key /Mask and /Matte are owed (PDF-IMGMASK): the picture is drawn without, and named.
//!
//! DOCSIZE (SR10658): a picture is never held whole beside its pixels: its rows pass through [`Reduce`] into them. One whose
//! pixels are too many for the room there is keeps the mean of every k x k of its samples, k the least that fits and no less
//! than what the page shows of it; a JPEG and a JPEG 2000 picture are decoded at a lower scale of their own. Going over
//! its samples is work of its own ([`crate::Budget::pictures`]). What cannot be decoded, or is not come through when the room or
//! the work ends, is [`Img::Refused`], a grey box. Of one whose data ends early the rows that
//! came are shown, the others grey, and it is named: a part of a picture is never shown as the picture.

use alloc::rc::Rc;
use alloc::vec;
use alloc::vec::Vec;

use svg_core::raster::Pixmap;

use super::colour::ColourSpace;
use super::shading::REFUSED_GREY;
use super::state::refuse;
use crate::budget::{Kept, Meter, cost};
use crate::doc::Document;
use crate::filters;
use svg_core::budget::cost as paint;
use crate::object::{Dict, Object, Stream};

/// A decoded image. `size`: how many of `pix`'s pixels the picture's width and height are (the last column and row of a
/// reduced one may stand for less than a whole pixel).
pub enum Img {
    /// Colour samples (premultiplied), drawn as they are; `smooth` = /Interpolate, or the picture was reduced.
    Pix { pix: Kept<Pixmap>, size: (f64, f64), smooth: bool },
    /// A stencil: only the alpha channel matters; painted in the fill colour.
    Stencil { pix: Kept<Pixmap>, size: (f64, f64), smooth: bool },
    /// An image this core does not decode, by its filter name or what was wrong.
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

/// An inline image: its dictionary (abbreviated keys) and its data. `shown`: how many pixels of the page it covers, across and
/// down.
pub fn inline(d: Dict, data: Vec<u8>, res: &Dict, doc: &Document, m: &Rc<Meter>, shown: (f64, f64), named: &mut Vec<&'static str>) -> Img {
    let dict = Dict::from_pairs(d.0.into_iter().map(|(k, v)| (full_key(&k).to_vec(), v)).collect());
    xobject(&Stream::new(dict, data), res, doc, m, shown, named)
}

/// An image XObject. What is not shown of it as it should be is added to `named`.
pub fn xobject(s: &Stream, res: &Dict, doc: &Document, m: &Rc<Meter>, shown: (f64, f64), named: &mut Vec<&'static str>) -> Img {
    // Work is left to paint what came of it, and for the rest of the page.
    let paint = (shown.0 * shown.1).min(m.budget.pixels as f64) as u64 * (paint::IMAGE + 2 * paint::COVER);
    let share = (m.left() / 16 * 15).saturating_sub(paint).max(m.left() / 2);
    m.within(share, || decode(s, res, doc, m, shown, 0, named)).unwrap_or_else(Img::Refused)
}

/// `n` samples through a table or a colour space, `each` units apiece.
fn pay(m: &Meter, w: usize, h: usize, each: u64) -> Option<()> {
    m.spend_n(w.saturating_mul(h), each).then_some(())
}

/// A picture drawn without the mask it has, whose pixels it may hide are seen.
const MASK: &str = "picture mask";
/// Rows of a picture are missing.
const PART: &str = "picture incomplete";

fn is_none(o: Option<Object>) -> bool {
    matches!(o, None | Some(Object::Null))
}

/// A picture there is no room or no work for, at any scale.
const TOO_LARGE: &str = "image too large";

fn refusal(e: crate::Error) -> &'static str {
    match e {
        crate::Error::Unsupported(why) => why,
        crate::Error::TooLarge => TOO_LARGE,
        _ => "image data",
    }
}

/// Every picture is paid for again each time it is drawn.
fn decode(
    s: &Stream,
    res: &Dict,
    doc: &Document,
    m: &Rc<Meter>,
    shown: (f64, f64),
    depth: usize,
    named: &mut Vec<&'static str>,
) -> Result<Img, &'static str> {
    let before = m.spare();
    let d = &s.dict;
    let get = |k: &[u8]| d.get(k).map(|o| doc.get(o));
    let int = |k: &[u8]| get(k).and_then(|o| o.as_int());
    let (w, h) = (int(b"Width").unwrap_or(0), int(b"Height").unwrap_or(0));
    if w <= 0 || h <= 0 || (w as u64).checked_mul(h as u64).is_none_or(|n| n > crate::MAX_DECODED as u64) {
        return Err("image size");
    }
    let (w, h) = (w as usize, h as usize);
    let mut smooth = matches!(get(b"Interpolate"), Some(Object::Bool(true)));
    let stencil = matches!(get(b"ImageMask"), Some(Object::Bool(true)));
    // An image codec stops the chain before anything is handed on; else the rows go straight to the pixels below.
    let coded = filters::image_codec(s, &|o| doc.get(o));
    let mut masks = depth == 0 && matches!(get(b"SMask"), Some(Object::Stream(_)));
    if depth == 0 && !stencil && !is_none(get(b"Mask")) && !masks {
        refuse(named, MASK);
    }
    // Its coded bytes come out of the file, and out of its cipher, before anything is made of them.
    let coming = match &s.far {
        Some(f) => (f.len as u64).saturating_mul(cost::READ + if f.key.is_some() { crate::crypt::BYTE_WORK } else { 0 }),
        None => 0,
    };
    let bytes = || m.lend(coming, || filters::decode_in(s, &|o| doc.get(o), doc.budget().stream, m));
    let mut size = None;
    let mut pix = match coded {
        Some(name @ (b"DCTDecode" | b"JPXDecode")) => {
            let dec = bytes().map_err(refusal)?;
            // The coded bytes live beside the pixels made of them.
            let _held = m.keep((), dec.data.len()).ok_or(TOO_LARGE)?;
            if name == b"DCTDecode" {
                // The JPEG's own size wins over /Width /Height (the dictionary is sometimes stale).
                jpeg_pix(&dec.data, (w, h), shown, masks, m, &mut size)?
            } else {
                jpx_pix(&dec.data, d, res, doc, m, shown, &mut size, named)?
            }
        }
        _ => {
            let kind = if stencil {
                let decode = nums(doc, get(b"Decode")).unwrap_or_else(|| vec![0.0, 1.0]);
                masks = false;
                Kind::Stencil { on: decode.first().copied().unwrap_or(0.0) <= 0.5 }
            } else {
                let bpc = if coded.is_some() { 1 } else { int(b"BitsPerComponent").unwrap_or(8) };
                if !matches!(bpc, 1 | 2 | 4 | 8 | 16) {
                    return Err("image bits per component");
                }
                let cs = get(b"ColorSpace").and_then(|o| ColourSpace::parse(&o, res, doc)).ok_or("image colour space")?;
                Kind::of(bpc as u32, cs, nums(doc, get(b"Decode")), m)?
            };
            let row = kind.row_bytes(w).ok_or("image size")?;
            // Made when the first row is there: a JBIG2 page has been put together by then, and what that took is free again.
            let (mut kind, mut to) = (Some(kind), None);
            let mut start = || Reduce::new(w, h, kind.take().ok_or(TOO_LARGE)?, shown, masks, before, m);
            let mut take = |r: &[u8]| to.get_or_insert_with(&mut start).as_mut().is_ok_and(|to| to.row(r));
            let ended = if coded.is_some() {
                bytes()
                    .and_then(|dec| {
                        let _held = m.keep((), dec.data.len()).ok_or(crate::Error::TooLarge)?;
                        filters::bilevel_rows(&dec, &|o| doc.get(o), w, h, m, &mut take)
                    })
            } else {
                // The work of going over its samples, by the size it says it has.
                let whole = (row as u64).saturating_mul(h as u64).saturating_mul(cost::STREAMED).saturating_add(coming);
                m.lend(whole, || filters::rows_in(s, &|o| doc.get(o), doc.budget().stream, row, m, &mut take)).map(|short| (!short).then_some(0))
            };
            let to = match to {
                Some(to) => to?,
                None => start()?,
            };
            smooth |= to.k > 1;
            size = Some(to.size());
            to.end(ended.map_err(refusal)?, coded.is_some(), named)?
        }
    };
    if stencil && coded.is_none_or(|n| n != b"DCTDecode" && n != b"JPXDecode") {
        let size = size.unwrap_or((w as f64, h as f64));
        return Ok(Img::Stencil { pix, size, smooth });
    }
    // /SMask: a DeviceGray image whose samples are this image's alpha, resampled (nearest) to its size.
    if masks {
        if let Some(Object::Stream(mut sm)) = get(b"SMask") {
            sm.dict.insert(b"ColorSpace".to_vec(), Object::Name(b"DeviceGray".to_vec()));
            if sm.dict.contains(b"Matte") {
                refuse(named, MASK);
            }
            match decode(&sm, res, doc, m, shown, depth + 1, named) {
                Ok(Img::Pix { pix: mask, .. }) => {
                    pay(m, pix.w, pix.h, cost::SAMPLE / 2).ok_or(TOO_LARGE)?;
                    apply_alpha(&mut pix, &mask);
                }
                // What it was to hide is not shown.
                Err(TOO_LARGE) => return Err(TOO_LARGE),
                _ => refuse(named, MASK),
            }
        }
    }
    let size = size.unwrap_or((pix.w as f64, pix.h as f64));
    Ok(Img::Pix { pix, size, smooth })
}

fn nums(doc: &Document, o: Option<Object>) -> Option<Vec<f64>> {
    let o = o?;
    o.as_array()?.iter().map(|x| doc.get(x).as_f64()).collect()
}

/// What a picture's samples are.
enum Kind {
    /// One bit: painted where it is 0 (`on`), or where it is 1.
    Stencil { on: bool },
    /// One component of at most 8 bits: the colour of every value.
    Table { bpc: u32, rgb: Vec<[u8; 3]> },
    /// Any other: `n` components through the colour space.
    Samples { n: usize, bpc: u32, cs: ColourSpace, decode: Vec<f64>, each: u64 },
}

fn byte(rgb: [f32; 3]) -> [u8; 3] {
    rgb.map(|v| (v * 255.0 + 0.5) as u8)
}

/// Component `k` of `decode` at sample `s` of `max`.
fn comp(decode: &[f64], k: usize, s: f64, max: f64) -> f64 {
    decode[2 * k] + s * (decode[2 * k + 1] - decode[2 * k]) / max
}

impl Kind {
    fn of(bpc: u32, cs: ColourSpace, decode: Option<Vec<f64>>, m: &Meter) -> Result<Kind, &'static str> {
        let n = cs.n();
        if n == 0 {
            return Err("image colour space");
        }
        let decode = decode.filter(|d| d.len() >= 2 * n).unwrap_or_else(|| cs.default_decode(bpc));
        let each = cs.weight().1;
        if n == 1 && bpc <= 8 {
            let max = (1u32 << bpc) - 1;
            if !m.spend_n(1 << bpc, each) {
                return Err(TOO_LARGE);
            }
            return Ok(Kind::Table { bpc, rgb: (0..=max).map(|s| byte(cs.to_rgb(&[comp(&decode, 0, s as f64, max as f64)]))).collect() });
        }
        Ok(Kind::Samples { n, bpc, cs, decode, each })
    }

    /// Components, and bits of each.
    fn shape(&self) -> (usize, u32) {
        match self {
            Kind::Stencil { .. } => (1, 1),
            Kind::Table { bpc, .. } => (1, *bpc),
            Kind::Samples { n, bpc, .. } => (*n, *bpc),
        }
    }

    fn row_bytes(&self, w: usize) -> Option<usize> {
        let (n, bpc) = self.shape();
        w.checked_mul(n)?.checked_mul(bpc as usize).map(|b| b.div_ceil(8))
    }

    /// Sums kept a reduced pixel: of ones, of the table's colours, or of each component.
    fn sums(&self) -> usize {
        match self {
            Kind::Table { bpc, .. } if *bpc > 1 => 3,
            k => k.shape().0,
        }
    }
}

/// Sample `i` of a row of `bpc`-bit samples, 0 past its end.
#[inline]
fn sample(row: &[u8], i: usize, bpc: u32) -> u32 {
    let at = |i: usize| row.get(i).copied().unwrap_or(0) as u32;
    match bpc {
        16 => at(2 * i) << 8 | at(2 * i + 1),
        8 => at(i),
        _ => {
            let bit = i * bpc as usize;
            (at(bit / 8) >> (8 - bpc as usize - bit % 8)) & ((1 << bpc) - 1)
        }
    }
}

/// How many of the bits `from..to` of a row are 1.
#[inline]
fn ones(row: &[u8], mut from: usize, to: usize) -> u32 {
    let mut n = 0;
    while from < to {
        let take = (to - from).min(24);
        let at = from / 8;
        let v = match row.get(at..at + 4) {
            Some(b) => u32::from_be_bytes([b[0], b[1], b[2], b[3]]),
            None => (0..4).fold(0, |v, i| v << 8 | row.get(at + i).copied().unwrap_or(0) as u32),
        };
        n += ((v << (from % 8)) >> (32 - take)).count_ones();
        from += take;
    }
    n
}

/// A picture's rows, in order, into its pixels: one for one, or the mean of every `k` x `k` samples.
struct Reduce<'m> {
    kind: Kind,
    w: usize,
    h: usize,
    k: usize,
    pix: Kept<Pixmap>,
    /// The sums of the row of boxes coming in ([`Kind::sums`] a box); none when `k` is 1.
    sums: Vec<u32>,
    _held: Kept<()>,
    y: usize,
    m: &'m Meter,
}

/// The widest box: the sum of its samples, 255 each, is a u32.
const MOST: usize = 4096;

impl<'m> Reduce<'m> {
    /// `masked`: a mask of its size will want room too. `before`: the room there was before it was decoded, and is again when it is painted.
    #[allow(clippy::too_many_arguments)]
    fn new(w: usize, h: usize, kind: Kind, shown: (f64, f64), masked: bool, before: usize, m: &'m Rc<Meter>) -> Result<Reduce<'m>, &'static str> {
        let spare = m.spare();
        let small = |k: usize| {
            let (ow, oh) = (w.div_ceil(k), h.div_ceil(k));
            (ow, oh, ow.saturating_mul(oh).saturating_mul(4))
        };
        let whole = small(1).2;
        // Each pixel goes through the colour space once: a costly one is given fewer.
        let each = if let Kind::Samples { n, each, .. } = &kind { each.saturating_add(cost::SAMPLE * 2 * *n as u64) } else { cost::SAMPLE };
        let fits = |n: usize, room: usize| n <= room && n as u64 / 4 <= m.budget.pixels && (n as u64 / 4).saturating_mul(each) <= m.left() / 2;
        let mut k = 1;
        // Most of the room: reduced to what is shown of it, and further until it leaves the rest of the page some.
        if whole > spare / 4 || !fits(whole, spare / (1 + masked as usize)) {
            let part = |n: usize, on: f64| if on >= 1.0 { (n as f64 / on) as usize } else { n };
            k = part(w, shown.0).min(part(h, shown.1)).clamp(1, MOST);
            if k > 1 || !fits(whole, spare / (1 + masked as usize)) {
                // Painting it takes a byte for each pixel it covers; a mask, as much again as the picture.
                let paint = (shown.0 * shown.1) as usize;
                let room = if masked { spare / 2 } else { (spare / 4 * 3).min(before.saturating_sub(paint)).max(spare / 2) };
                while !fits(small(k).2 + if k > 1 { small(k).0 * 4 * kind.sums() } else { 0 }, room) {
                    if k >= w.max(h).min(MOST) {
                        return Err(TOO_LARGE);
                    }
                    k += 1;
                }
            }
        }
        let (ow, oh, _) = small(k);
        let pix = m.layer(ow, oh).ok_or(TOO_LARGE)?;
        let n = if k > 1 { ow * kind.sums() } else { 0 };
        let _held = m.keep((), n * 4).ok_or(TOO_LARGE)?;
        let mut sums = m.list(n).ok_or(TOO_LARGE)?;
        sums.resize(n, 0);
        Ok(Reduce { kind, w, h, k, pix, sums, _held, y: 0, m })
    }

    /// The picture's size in the pixels it now has.
    fn size(&self) -> (f64, f64) {
        (self.w as f64 / self.k as f64, self.h as f64 / self.k as f64)
    }

    /// The next row; `false`: no more are wanted, or none can be paid for.
    fn row(&mut self, r: &[u8]) -> bool {
        if self.y >= self.h {
            return false;
        }
        let ok = if self.k == 1 { self.exact(r) } else { self.add(r) };
        if ok {
            self.y += 1;
        }
        ok && self.y < self.h
    }

    fn exact(&mut self, r: &[u8]) -> bool {
        let (w, y) = (self.w, self.y);
        let each = match &self.kind {
            Kind::Stencil { .. } => cost::SAMPLE / 4,
            Kind::Table { .. } => cost::SAMPLE / 2,
            Kind::Samples { n, each, .. } => each.saturating_add(cost::SAMPLE + cost::SAMPLE / 2 * *n as u64),
        };
        if !self.m.spend_n(w, each) {
            return false;
        }
        let out = self.pix.data[y * w * 4..(y + 1) * w * 4].chunks_exact_mut(4);
        match &self.kind {
            Kind::Stencil { on } => {
                for (x, o) in out.enumerate() {
                    if (sample(r, x, 1) == 0) == *on {
                        o[3] = 255;
                    }
                }
            }
            Kind::Table { bpc, rgb } => {
                for (x, o) in out.enumerate() {
                    o[..3].copy_from_slice(&rgb[sample(r, x, *bpc) as usize]);
                    o[3] = 255;
                }
            }
            Kind::Samples { n, bpc, cs, decode, .. } => {
                let max = ((1u32 << bpc) - 1) as f64;
                let mut comps = vec![0.0; *n];
                for (x, o) in out.enumerate() {
                    for (k, c) in comps.iter_mut().enumerate() {
                        *c = comp(decode, k, sample(r, x * n + k, *bpc) as f64, max);
                    }
                    o[..3].copy_from_slice(&byte(cs.to_rgb(&comps)));
                    o[3] = 255;
                }
            }
        }
        true
    }

    fn add(&mut self, r: &[u8]) -> bool {
        let (w, k, n) = (self.w, self.k, self.kind.sums());
        let bits = self.kind.shape().1 == 1 && n == 1;
        let steps = match &self.kind {
            _ if bits => self.pix.w * (1 + k / 24),
            // Three sums, one look.
            Kind::Table { .. } => w + w / 2,
            _ => w * n,
        };
        if !self.m.spend_n(steps, cost::GATHER) {
            return false;
        }
        match &self.kind {
            _ if bits => {
                for (i, s) in self.sums.iter_mut().enumerate() {
                    *s += ones(r, i * k, ((i + 1) * k).min(w));
                }
            }
            Kind::Table { bpc, rgb } => {
                for (b, s) in self.sums.chunks_exact_mut(3).enumerate() {
                    for x in b * k..((b + 1) * k).min(w) {
                        let c = rgb[sample(r, x, *bpc) as usize];
                        (s[0], s[1], s[2]) = (s[0] + c[0] as u32, s[1] + c[1] as u32, s[2] + c[2] as u32);
                    }
                }
            }
            Kind::Samples { bpc: 8, .. } => {
                for (s, px) in self.sums.chunks_exact_mut(n).zip(r.chunks(k * n)) {
                    for px in px.chunks_exact(n) {
                        s.iter_mut().zip(px).for_each(|(s, &v)| *s += v as u32);
                    }
                }
            }
            kind => {
                let bpc = kind.shape().1;
                let drop = bpc.saturating_sub(8);
                for (b, s) in self.sums.chunks_exact_mut(n).enumerate() {
                    for x in b * k..((b + 1) * k).min(w) {
                        for (c, s) in s.iter_mut().enumerate() {
                            *s += sample(r, x * n + c, bpc) >> drop;
                        }
                    }
                }
            }
        }
        if (self.y + 1) % k == 0 || self.y + 1 == self.h { self.settle() } else { true }
    }

    /// The sums of the boxes that end with this row become a row of pixels.
    fn settle(&mut self) -> bool {
        let (w, k, n) = (self.w, self.k, self.kind.sums());
        let rows = self.y % k + 1;
        let (ow, oy) = (self.pix.w, self.y / k);
        let each = match &self.kind {
            Kind::Samples { n, each, .. } => each.saturating_add(cost::SAMPLE * *n as u64),
            _ => cost::SAMPLE,
        };
        if !self.m.spend_n(ow, each) {
            return false;
        }
        let mut comps = vec![0.0; n];
        let out = self.pix.data[oy * ow * 4..(oy + 1) * ow * 4].chunks_exact_mut(4);
        for (x, (o, s)) in out.zip(self.sums.chunks_exact(n)).enumerate() {
            let all = (rows * k.min(w - x * k)) as u32;
            let mean = |s: u32| ((s as u64 + all as u64 / 2) / all as u64) as u8;
            match &self.kind {
                Kind::Stencil { on } => o[3] = mean(if *on { all - s[0] } else { s[0] } * 255),
                Kind::Table { rgb, .. } if n == 1 => {
                    for c in 0..3 {
                        o[c] = mean(rgb[1][c] as u32 * s[0] + rgb[0][c] as u32 * (all - s[0]));
                    }
                    o[3] = 255;
                }
                Kind::Table { .. } => o.copy_from_slice(&[mean(s[0]), mean(s[1]), mean(s[2]), 255]),
                Kind::Samples { bpc, cs, decode, .. } => {
                    let max = ((1u32 << (*bpc).min(8)) - 1) as f64;
                    for (i, c) in comps.iter_mut().enumerate() {
                        *c = comp(decode, i, s[i] as f64 / all as f64, max);
                    }
                    o[..3].copy_from_slice(&byte(cs.to_rgb(&comps)));
                    o[3] = 255;
                }
            }
        }
        self.sums.fill(0);
        true
    }

    /// The rows have ended. `rest`: the byte those are made of that the data left out on purpose, as a fax does with white ones
    /// (`mark`: it can say so); else they are missing, and grey.
    fn end(mut self, rest: Option<u8>, mark: bool, named: &mut Vec<&'static str>) -> Result<Kept<Pixmap>, &'static str> {
        if self.y < self.h && !self.m.spent() {
            if let (true, Some(b)) = (mark, rest) {
                let row = self.kind.row_bytes(self.w).filter(|&n| self.m.room(n)).and_then(svg_core::budget::zeroed);
                let mut row = row.ok_or(TOO_LARGE)?;
                row.fill(b);
                while self.row(&row) {}
            } else if self.y == 0 {
                return Err("image data");
            } else {
                // The boxes a row is missing of are grey too.
                let from = self.y / self.k * self.pix.w * 4;
                match self.kind {
                    // Half painted.
                    Kind::Stencil { .. } => self.pix.data[from..].chunks_exact_mut(4).for_each(|o| o[3] = 128),
                    _ => fill_grey(&mut self.pix.data[from..]),
                }
                refuse(named, PART);
                return Ok(self.pix);
            }
        }
        if self.y < self.h {
            return Err(TOO_LARGE);
        }
        if rest.is_none() {
            refuse(named, PART);
        }
        Ok(self.pix)
    }
}

fn fill_grey(px: &mut [u8]) {
    let grey = REFUSED_GREY.map(|v| (v * 255.0 + 0.5) as u8);
    px.chunks_exact_mut(4).for_each(|o| o.copy_from_slice(&grey));
}

/// 8-bit samples held whole (a JPEG 2000 picture's) to an opaque pixmap, and how many of them one of its pixels is across.
fn raw(data: &[u8], w: usize, h: usize, cs: ColourSpace, m: &Rc<Meter>) -> Result<(Kept<Pixmap>, usize), &'static str> {
    let kind = Kind::of(8, cs, None, m)?;
    let n = kind.row_bytes(w).ok_or(TOO_LARGE)?;
    let mut to = Reduce::new(w, h, kind, (w as f64, h as f64), false, m.spare(), m)?;
    let k = to.k;
    data.chunks(n.max(1)).all(|r| to.row(r));
    Ok((to.end(None, false, &mut Vec::new())?, k))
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

/// DCTDecode. The JPEG's own size wins over /Width /Height. `size`: the whole picture's in the pixels it has.
fn jpeg_pix(data: &[u8], said: (usize, usize), shown: (f64, f64), masked: bool, m: &Rc<Meter>, size: &mut Option<(f64, f64)>) -> Result<Kept<Pixmap>, &'static str> {
    let spare = m.spare() as u64 / (1 + masked as u64);
    let (img, denom, full) = jpeg_at(data, said, shown, spare, m)?;
    if denom > 1 {
        *size = Some((full.0 as f64 / denom as f64, full.1 as f64 / denom as f64));
    }
    let bytes = img.data.len();
    m.keep(img, bytes).ok_or(TOO_LARGE)
}

/// THE one call of the JPEG decoder: the picture within `spare` bytes and what is left of the work, the 1/`denom` it is made at,
/// and its full size. QUEUE row PDFJPEGWORK has this function's body for the day exec-pixelsize is in the tree.
///
/// Until then a picture whose full size does not fit is read at a half, a quarter or an eighth of it, the scans are counted here
/// (each may go over every block again for a dozen bytes), and a progressive one whose coefficients do not fit is a grey box.
fn jpeg_at(data: &[u8], (w, h): (usize, usize), _shown: (f64, f64), spare: u64, m: &Rc<Meter>) -> Result<(Pixmap, u32, (u32, u32)), &'static str> {
    use pixel_core::jpeg::{ScaleLimits, decode_scaled};
    m.spend_n(data.len(), JPEG_BYTE).then_some(()).ok_or(TOO_LARGE)?;
    let scans = data.windows(2).filter(|b| *b == [0xFF, 0xDA]).count() as u64;
    let each = JPEG_PIXEL + scans * JPEG_SCAN;
    // A pixel of three full components is six bytes of coefficients, three of planes and four of colour; of a photograph's,
    // half of the first two.
    let most = (spare / 9).min(m.left() / each).min(m.budget.pixels);
    for part in [0u32, 2, 4, 8] {
        // At an eighth the coefficients are nearly all there is (a progressive picture's are of its full size).
        let coef = if part == 8 { spare - spare / 8 } else { spare * 6 / 13 };
        let limits = ScaleLimits { max_coef_bytes: coef, max_out_pixels: if part == 8 { most.min(spare / 72) } else { most } };
        let at_least = if part == 0 { (u32::MAX, u32::MAX) } else { ((w as u32).div_ceil(part), (h as u32).div_ceil(part)) };
        match decode_scaled(data, at_least, limits) {
            Ok(s) => {
                let (w, h) = (s.image.width, s.image.height);
                // The coefficients went by the file's size, not the scaled one's.
                pay(m, w as usize, h as usize, JPEG_PIXEL).ok_or(TOO_LARGE)?;
                m.spend(w as u64 * h as u64 * (s.denom as u64).pow(2) * scans * JPEG_SCAN).then_some(()).ok_or(TOO_LARGE)?;
                return Ok((Pixmap { w: w as usize, h: h as usize, data: s.image.rgba }, s.denom, (w * s.denom, h * s.denom)));
            }
            Err(pixel_core::Error::TooLarge) => {}
            Err(_) => return Err("DCTDecode"),
        }
    }
    Err(TOO_LARGE)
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
///
/// One too large for the room, or for the work, is decoded without its highest resolution levels, down to what is shown of it;
/// `size` is then the whole picture's in the pixels it has.
#[allow(clippy::too_many_arguments)]
fn jpx_pix(
    data: &[u8],
    d: &Dict,
    res: &Dict,
    doc: &Document,
    m: &Rc<Meter>,
    shown: (f64, f64),
    size: &mut Option<(f64, f64)>,
    named: &mut Vec<&'static str>,
) -> Result<Kept<Pixmap>, &'static str> {
    use crate::filters::jpx::{self, Space};
    let (w, h, n) = jpx::size(data).unwrap_or((1, 1, 1));
    let pixels = |less: u32| (w as u64).div_ceil(1 << less) * (h as u64).div_ceil(1 << less);
    // Planes, coefficients, the wavelet's two levels, the samples and the pixels; and a dozen coding passes a sample.
    let fits = |less: u32| {
        pixels(less).saturating_mul(17 * n as u64 + 4) <= m.spare() as u64
            && pixels(less) <= m.budget.pixels
            && pixels(less).saturating_mul(n as u64 * (12 * cost::PASS + cost::WAVELET + cost::PLANE)) <= m.left()
    };
    let mut less = (0..32).find(|&l| fits(l)).ok_or(TOO_LARGE)?;
    while less > 0 && (w >> (less + 1)) as f64 >= shown.0 && (h >> (less + 1)) as f64 >= shown.1 {
        less += 1;
    }
    let img = loop {
        // Half of the work, so that there is some to try once more at a smaller size.
        let part = if less == 0 && fits(0) { m.left() / 4 * 3 } else { m.left() / 2 };
        match m.within(part, || jpx::decode_reduced(data, less as usize, m)) {
            Ok(img) => break img,
            Err(crate::Error::TooLarge) if less < 6 && m.left() > 1 << 20 => less += 1,
            Err(crate::Error::Unsupported("JPX resolution level")) => return Err(TOO_LARGE),
            Err(crate::Error::Unsupported(why)) => return Err(why),
            Err(crate::Error::TooLarge) => return Err(TOO_LARGE),
            Err(_) => return Err("JPXDecode"),
        }
    };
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
    // The samples, and the copy of those that are colour. Their pixels are no more than were asked for.
    let _held = m.keep((), img.data.len() * if img.comps > n { 2 } else { 1 }).ok_or("JPXDecode")?;
    pay(m, img.w, img.h, img.comps as u64 * 2).ok_or("JPXDecode")?;
    let picked: Option<Vec<u8>> = (img.comps > n).then(|| img.data.chunks_exact(img.comps).flat_map(|px| px[..n].iter().copied()).collect());
    let (mut pix, k) = raw(picked.as_deref().unwrap_or(&img.data), img.w, img.h, cs, m)?;
    if less > 0 || k > 1 {
        let part = (k as u64 * (1u64 << less)) as f64;
        *size = Some((w as f64 / part, h as f64 / part));
    }
    let smask_in_data = get(b"SMaskInData").and_then(|o| o.as_int()).unwrap_or(0);
    if smask_in_data > 0 && get(b"SMask").is_none() && img.comps > n {
        pay(m, img.w, img.h, cost::SAMPLE / 2).ok_or("JPXDecode")?;
        let mut mask = m.layer(img.w, img.h).ok_or("JPXDecode")?;
        for (i, px) in img.data.chunks_exact(img.comps).enumerate() {
            mask.data[i * 4] = px[n];
        }
        apply_alpha(&mut pix, &mask);
    }
    if img.part {
        // All of it is there, less sharp: a bar along its lower edge says so.
        let from = pix.h.saturating_sub((pix.h / 32).max(1)) * pix.w * 4;
        fill_grey(&mut pix.data[from..]);
        refuse(named, PART);
    }
    Ok(pix)
}
