// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! TIFF 6.0 (STILL-TIFF, LEDGER SR1702): the first full picture of a plain TIFF file: a scan, a fax, an export.
//!
//! Grey, black and white, RGB, a palette and CMYK, of 1 to 16 bits; strips or tiles, the samples together or in planes; an
//! alpha sample, straight or associated; uncompressed, PackBits, LZW, deflate (with the horizontal predictor), CCITT
//! modified Huffman, group 3 and group 4, and JPEG. The orientation and the colour profile are surfaced, as pixel_core's
//! decoders do. The directory is read by raw_core's ONE TIFF reader; deflate and JPEG are pixel_core's, LZW, CCITT and the
//! predictor pdf_core's.
//!
//! Refused by name: a camera RAW (raw_core's), BigTIFF, floating point, Lab, a JPEG of the old kind, YCbCr but in JPEG.

use alloc::vec::Vec;

use pdf_core::filters::{self, ccitt};
use pixel_core::raw::raw_core::{self, Fmt, tiff as dir};
use pixel_core::{Error, Image, MAX_DIM, MAX_PIXELS};

use crate::Budget;

/// A plain TIFF: not a camera's RAW, which has the same first bytes.
pub fn is_tiff(b: &[u8]) -> bool {
    raw_core::is_tiff(b) && raw_core::parse(b).map_or(true, |i| i.fmt == Fmt::Tiff && i.strip.is_none())
}

/// The size of the picture [`decode`] gives, upright or not as it is stored.
pub fn size(b: &[u8]) -> Result<(u32, u32), Error> {
    Plan::of(b).map(|p| (p.w as u32, p.h as u32))
}

/// The most [`decode`] holds beside the file: the picture and, twice, its largest strip or tile undone.
pub fn holds(b: &[u8]) -> Result<u64, Error> {
    Plan::of(b).map(|p| p.w as u64 * p.h as u64 * 4 + p.piece_most() * 2)
}

/// The most a file's directories may be before the picture's own.
const DIRECTORIES: usize = 16;
/// What strips that share their bytes may come to beside the file, four times over: a writer may name one blank strip for many.
const SHARED: u64 = 1 << 20;
/// No coding but a fax's makes more of a byte than this (LZW's longest code, 12 bits for 3,838 bytes).
const MOST_OF_A_BYTE: u64 = 2560;

struct Plan<'a> {
    r: dir::Reader<'a>,
    e: Vec<dir::Entry>,
    w: usize,
    h: usize,
    /// Bits of a sample; samples of a pixel; of them, those that are its colour.
    bits: usize,
    samples: usize,
    colours: usize,
    photometric: u32,
    coding: u32,
    planar: bool,
    /// A strip's or a tile's size, and how many there are across and down.
    tw: usize,
    th: usize,
    across: usize,
    down: usize,
    at: dir::Entry,
    len: dir::Entry,
    /// The bytes of them all as they are stored, one named twice counted twice.
    stored: u64,
    /// What every strip or tile is undone by, read once: a directory may have 65,535 entries, and a picture millions of tiles (LEDGER SR2107).
    predictor: u32,
    fill: u32,
    options: u32,
    /// Where the JPEG tables lie, which are read again for each.
    tables: Option<(usize, usize)>,
}

impl<'a> Plan<'a> {
    fn of(b: &'a [u8]) -> Result<Plan<'a>, Error> {
        if !raw_core::is_tiff(b) {
            return Err(Error::UnknownFormat);
        }
        let r = dir::Reader { b, le: b[0] == b'I' };
        let mut next = r.u32(4).ok_or(Error::Truncated)?;
        let mut e = Vec::new();
        // The first directory that is not a smaller copy of another's picture.
        for _ in 0..DIRECTORIES {
            if next == 0 {
                break;
            }
            let (list, after) = r.ifd(next as usize).map_err(raw)?;
            let small = one(&r, &list, 254).is_some_and(|v| v & 1 != 0);
            if e.is_empty() || !small {
                e = list;
            }
            if !small {
                break;
            }
            next = after;
        }
        let get = |t: u16| one(&r, &e, t);
        let (w, h) = (get(256).unwrap_or(0) as usize, get(257).unwrap_or(0) as usize);
        if w == 0 || h == 0 {
            return Err(Error::Malformed("tiff size"));
        }
        if w > MAX_DIM as usize || h > MAX_DIM as usize || w as u64 * h as u64 > MAX_PIXELS {
            return Err(Error::TooLarge);
        }
        let (samples, coding) = (get(277).unwrap_or(1) as usize, get(259).unwrap_or(1));
        let photometric = get(262).unwrap_or(0);
        let bits = get(258).unwrap_or(1) as usize;
        let same = find(&e, 258).is_none_or(|x| (0..x.count.min(8)).all(|i| r.uint(x, i) == Some(bits as u32)));
        if !same || !matches!(bits, 1 | 2 | 4 | 8 | 16) || get(339).unwrap_or(1) != 1 {
            return Err(Error::Unsupported("tiff sample format"));
        }
        let colours = match (photometric, coding) {
            (0 | 1, _) => 1,
            (2, _) => 3,
            (3, 1 | 5 | 8 | 32773 | 32946) if bits <= 8 => 1,
            (5, 1 | 5 | 8 | 32773 | 32946) => 4,
            (6, 7) => 3,
            _ => return Err(Error::Unsupported("tiff colour space")),
        };
        if samples < colours || samples > 8 {
            return Err(Error::Malformed("tiff samples"));
        }
        let planar = get(284) == Some(2) && samples > 1;
        match coding {
            1 | 5 | 8 | 32773 | 32946 => {}
            2..=4 if bits == 1 && samples == 1 => {}
            7 if bits == 8 && !planar && matches!(samples, 1 | 3) => {}
            6 => return Err(Error::Unsupported("tiff JPEG of the old kind")),
            _ => return Err(Error::Unsupported("tiff compression")),
        }
        let tiled = find(&e, 324).is_some();
        let (tw, th) = if tiled { (get(322).unwrap_or(0) as usize, get(323).unwrap_or(0) as usize) } else { (w, (get(278).unwrap_or(u32::MAX) as usize).min(h)) };
        if tw == 0 || th == 0 || tw > MAX_DIM as usize || th > MAX_DIM as usize || (tw * th) as u64 > MAX_PIXELS {
            return Err(Error::Malformed("tiff tile size"));
        }
        let entry = |t: u16| find(&e, t).copied().ok_or(Error::Malformed("tiff strips"));
        let (at, len) = if tiled { (entry(324)?, entry(325)?) } else { (entry(273)?, entry(279)?) };
        let (across, down) = (w.div_ceil(tw), h.div_ceil(th));
        let n = across * down * if planar { samples } else { 1 };
        if (at.count as usize) < n || (len.count as usize) < n || r.value_span(&at).is_none() || r.value_span(&len).is_none() {
            return Err(Error::Truncated);
        }
        let stored = (0..n as u32).map(|i| r.uint(&len, i).unwrap_or(0) as u64).map(|v| v.min(b.len() as u64)).sum::<u64>(); // one past the end is Truncated when it is read
        // Strips may name the same bytes, a blank one for many; not the whole file each.
        if stored > (b.len() as u64).saturating_mul(4).saturating_add(SHARED) {
            return Err(Error::Malformed("tiff strips over one another"));
        }
        let (predictor, fill, options) = (get(317).unwrap_or(1), get(266).unwrap_or(1), get(292).unwrap_or(0));
        let tables = find(&e, 347).filter(|_| coding == 7).and_then(|x| r.value_span(x));
        let p = Plan { predictor, fill, options, tables, r, e, w, h, bits, samples, colours, photometric, coding, planar, tw, th, across, down, at, len, stored };
        // The picture's memory is taken for a file that can hold it. A fax's blank page is a bit a line: its size alone bounds it.
        let held = p.stored.min(b.len() as u64);
        if !matches!(p.coding, 2..=4) && (p.w * p.h * p.samples * p.bits / 8) as u64 > held.saturating_mul(MOST_OF_A_BYTE) {
            return Err(Error::Truncated);
        }
        Ok(p)
    }

    /// The rows of a strip or a tile that the picture shows, at most: a tile's others are padding, and are not undone (LEDGER SR2084).
    fn rows(&self) -> usize {
        if self.coding == 7 { self.th } else { self.th.min(self.h) } // a JPEG is decoded whole
    }
    /// The most bytes one strip or tile is undone to.
    fn piece_most(&self) -> u64 {
        let together = if self.planar { 1 } else { self.samples };
        ((self.tw * together * self.bits).div_ceil(8) * self.rows()) as u64
    }
    /// The bytes gone over to undo them all: each as it is stored, and as it is undone; the JPEG tables once for each.
    fn work(&self) -> u64 {
        let n = self.across * self.down * if self.planar { self.samples } else { 1 };
        self.stored.saturating_add((self.piece_most() + self.tables.map_or(0, |t| t.1 as u64)).saturating_mul(n as u64))
    }

    /// The bytes of strip or tile `i`.
    fn piece(&self, i: usize) -> Result<&'a [u8], Error> {
        let of = |e| self.r.uint(e, i as u32).map(|v| v as usize).ok_or(Error::Truncated);
        let (at, len) = (of(&self.at)?, of(&self.len)?);
        self.r.b.get(at..at.checked_add(len).ok_or(Error::Truncated)?).ok_or(Error::Truncated)
    }

    /// Strip or tile `d` of `h` rows, `row` bytes each, with 16-bit samples the high byte first.
    fn undo(&self, d: &[u8], h: usize, row: usize) -> Result<Vec<u8>, Error> {
        let most = row * h;
        let mut v = match self.coding {
            1 => d.get(..most).ok_or(Error::Truncated)?.to_vec(),
            5 if d.starts_with(&[0, 1]) => return Err(Error::Unsupported("tiff LZW of the old kind")),
            5 => filters::lzw_within(d, true, most + 4096).map_err(pdf)?,
            8 | 32946 => pixel_core::zlib_decompress(d, most)?,
            32773 => packbits(d, most),
            _ => {
                let turned: Vec<u8>;
                let d = if self.fill == 2 {
                    turned = d.iter().map(|b| b.reverse_bits()).collect();
                    &turned
                } else {
                    d
                };
                let two = self.options & 1;
                let k = match self.coding {
                    4 => -1,
                    3 => two as i64,
                    _ => 0,
                };
                // White is 0 in a fax and black 1; `photometric` below says which of them the picture means.
                let p = ccitt::Params { k, columns: self.tw, rows: h, black_is_1: true, byte_align: self.coding == 2, ..Default::default() };
                let mut v = ccitt::decode(d, &p).map_err(pdf)?;
                v.resize(most, 0); // rows after a bad code are left white, as libtiff leaves them
                v
            }
        };
        if v.len() < most {
            return Err(Error::Truncated);
        }
        v.truncate(most);
        if self.bits == 16 && self.r.le {
            v.as_chunks_mut::<2>().0.iter_mut().for_each(|p| p.swap(0, 1));
        }
        match self.predictor {
            2 if matches!(self.coding, 5 | 8 | 32946) => filters::predict(&v, 2, if self.planar { 1 } else { self.samples }, self.bits, self.tw).map_err(pdf),
            3 => Err(Error::Unsupported("tiff predictor")),
            _ => Ok(v),
        }
    }

    /// JPEG strip or tile `d` as RGBA, at least `w x h` of it.
    fn jpeg(&self, d: &[u8], w: usize, h: usize) -> Result<Image, Error> {
        let (Some([0xFF, 0xD8]), rest) = (d.get(..2), d.get(2..).unwrap_or(&[])) else { return Err(Error::Malformed("tiff jpeg")) };
        let mut f = [0xFF, 0xD8].to_vec();
        if self.photometric == 2 {
            // Its samples are R, G and B as they are: what Adobe's marker says with transform 0.
            f.extend(*b"\xFF\xEE\0\x0EAdobe\0\x64\0\0\0\0\0");
        }
        if let Some((s, n)) = self.tables {
            let t = &self.r.b[s..s + n];
            f.extend(t.strip_prefix(&[0xFF, 0xD8]).map(|t| t.strip_suffix(&[0xFF, 0xD9]).unwrap_or(t)).unwrap_or(&[]));
        }
        f.extend(rest);
        let says = pixel_core::facts_of(&f).ok_or(Error::Malformed("tiff jpeg"))?;
        if (says.width as usize) < w || (says.height as usize) < h || says.width as usize > self.tw + 16 || says.height as usize > self.th + 16 {
            return Err(Error::Malformed("tiff jpeg size"));
        }
        pixel_core::decode_jpeg(&f)
    }
}

fn find(e: &[dir::Entry], tag: u16) -> Option<&dir::Entry> {
    e.iter().find(|e| e.tag == tag)
}
fn one(r: &dir::Reader, e: &[dir::Entry], tag: u16) -> Option<u32> {
    r.uint(find(e, tag)?, 0)
}

fn raw(e: raw_core::Error) -> Error {
    match e {
        raw_core::Error::OutOfMemory => Error::OutOfMemory,
        _ => Error::Truncated,
    }
}
fn pdf(e: pdf_core::Error) -> Error {
    match e {
        pdf_core::Error::TooLarge => Error::TooLarge,
        pdf_core::Error::Unsupported(s) => Error::Unsupported(s),
        _ => Error::Malformed("tiff strip"),
    }
}

/// TIFF 6.0 section 9; pdf_core's run lengths end at the byte that does nothing here.
fn packbits(d: &[u8], most: usize) -> Vec<u8> {
    let (mut v, mut i) = (Vec::new(), 0);
    while let Some(&n) = d.get(i).filter(|_| v.len() < most) {
        i += 1;
        match n {
            0..=127 => {
                let end = (i + n as usize + 1).min(d.len());
                v.extend_from_slice(&d[i..end]);
                i = end;
            }
            128 => {}
            _ => {
                let Some(&b) = d.get(i) else { break };
                v.extend(core::iter::repeat_n(b, 257 - n as usize));
                i += 1;
            }
        }
    }
    v
}

/// A desktop's room for a TIFF (SR2084): every picture of pixel_core's own limit (67,108,864 pixels). Of eight 16-bit samples, the most that is read, in
/// one uncompressed strip, that holds 2.4 GB and goes over 2.1: only padding and shared strips reach these. (A 600 dpi scan of an A3 page in 16-bit
/// colour, the largest a person has, is 70 million pixels and past the first already; one of A4 holds 0.6 GB.)
pub const fn desktop_room() -> Budget {
    Budget::new(pixel_core::MAX_PIXELS, 4 << 30, 1 << 32)
}

/// The picture of a plain TIFF, within `budget` ([`desktop_room`] on a desktop): its pixels; the bytes held at once beside the file ([`holds`]); as its
/// work, the bytes gone over: every strip's or tile's as stored, and as undone. One that asks more is [`Error::TooLarge`]. The other parts of a
/// [`Budget`] (a live heap, a stop) are not asked.
pub fn decode(b: &[u8], budget: &Budget) -> Result<Image, Error> {
    if raw_core::is_tiff(b) && !is_tiff(b) {
        return Err(Error::Unsupported("a camera's RAW"));
    }
    let p = Plan::of(b)?;
    if p.w as u64 * p.h as u64 > budget.max_output || holds(b)? > budget.max_bytes || p.work() > budget.max_work {
        return Err(Error::TooLarge);
    }
    let mut rgba: Vec<u8> = Vec::new();
    rgba.try_reserve_exact(p.w * p.h * 4).map_err(|_| Error::OutOfMemory)?;
    rgba.resize(p.w * p.h * 4, 255);
    let together = if p.planar { 1 } else { p.samples };
    // What stands after the colour: 1 an alpha the colour is multiplied by, 2 one it is not, anything else not shown.
    let alpha = if p.samples > p.colours { one(&p.r, &p.e, 338).filter(|a| matches!(a, 1 | 2)) } else { None };
    let palette = match p.photometric {
        3 => Some(find(&p.e, 320).filter(|e| e.typ == 3 && e.count as usize >= 3 << p.bits).and_then(|e| p.r.value_span(e)).ok_or(Error::Malformed("tiff palette"))?),
        _ => None,
    };
    let max = (1u32 << p.bits) - 1;
    for i in 0..p.across * p.down * p.samples.div_ceil(together) {
        let (plane, cell) = (i / (p.across * p.down), i % (p.across * p.down));
        let (x0, y0) = (cell % p.across * p.tw, cell / p.across * p.th);
        let (w, h) = (p.tw.min(p.w - x0), p.th.min(p.h - y0));
        let d = p.piece(i)?;
        if p.coding == 7 {
            let j = p.jpeg(d, w, h)?;
            for y in 0..h {
                rgba[((y0 + y) * p.w + x0) * 4..][..w * 4].copy_from_slice(&j.rgba[y * j.width as usize * 4..][..w * 4]);
            }
            continue;
        }
        // A row of a tile is whole at the picture's edge; its rows past the picture are not undone.
        let row = (p.tw * together * p.bits).div_ceil(8);
        let v = p.undo(d, h, row)?;
        for y in 0..h {
            let line = &v[y * row..][..row];
            let out = &mut rgba[((y0 + y) * p.w + x0) * 4..][..w * 4];
            for (x, out) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                for s in 0..together {
                    let at = x * together + s;
                    let v = match p.bits {
                        8 => line[at] as u32,
                        16 => u16::from_be_bytes([line[at * 2], line[at * 2 + 1]]) as u32,
                        n => line[at * n / 8] as u32 >> (8 - n - at * n % 8) & max,
                    };
                    // Until all are in: the colour's samples, four at most, in the pixel's own places; the alpha in none.
                    let s = plane + s;
                    let eight = ((v * 255 + max / 2) / max) as u8;
                    if s < p.colours {
                        out[s] = if palette.is_some() { v as u8 } else { eight };
                    } else if s == p.colours && alpha.is_some() && p.colours < 4 {
                        out[3] = eight;
                    }
                }
            }
        }
    }
    for q in rgba.as_chunks_mut::<4>().0 {
        *q = match (p.photometric, p.coding) {
            (_, 7) => *q,
            (0, _) => [255 - q[0], 255 - q[0], 255 - q[0], q[3]],
            (1, _) => [q[0], q[0], q[0], q[3]],
            (3, _) => {
                let (s, _) = palette.unwrap_or_default();
                let at = |c: usize| p.r.u16(s + ((c << p.bits) + q[0] as usize) * 2).map_or(0, |v| (v >> 8) as u8);
                [at(0), at(1), at(2), q[3]]
            }
            (5, _) => {
                let ink = |c: u8| ((255 - c as u32) * (255 - q[3] as u32) + 127) / 255;
                [ink(q[0]) as u8, ink(q[1]) as u8, ink(q[2]) as u8, 255]
            }
            _ => *q,
        };
        if alpha == Some(1) && p.photometric != 5 && q[3] != 0 {
            let a = q[3] as u32;
            (0..3).for_each(|k| q[k] = ((q[k] as u32 * 255 + a / 2) / a).min(255) as u8);
        }
    }
    // A CMYK profile speaks of samples that are gone.
    let icc = find(&p.e, 34675).filter(|_| p.photometric != 5).and_then(|e| p.r.value_span(e)).map(|(s, n)| b[s..s + n].to_vec());
    let orientation = one(&p.r, &p.e, 274).filter(|o| (1..=8).contains(o)).unwrap_or(1) as u8;
    Ok(Image { width: p.w as u32, height: p.h as u32, rgba, frames: None, loop_count: None, orientation, icc, text: Vec::new() })
}
