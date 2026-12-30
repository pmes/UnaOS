// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! BMP decoder — the Windows DIB family as Microsoft documents it (BITMAPFILEHEADER; BITMAPCOREHEADER,
//! BITMAPINFOHEADER, BITMAPV2/V3INFOHEADER, BITMAPV4HEADER, BITMAPV5HEADER; OS/2 2.x 64-byte header).
//!
//! Covered: 1/4/8-bit palettes (RGBTRIPLE for core headers, RGBQUAD otherwise; `biClrUsed` honoured),
//! 16-bit (BI_RGB = X1R5G5B5; BI_BITFIELDS any masks), 24-bit BGR, 32-bit (BI_RGB = BGRX, opaque;
//! BI_BITFIELDS / BI_ALPHABITFIELDS with an alpha mask from a V3+ header or the mask block), bottom-up
//! (positive height) and top-down (negative height) row order, 4-byte row padding, BI_RLE8 and BI_RLE4
//! (pixels skipped by delta / end-of-line / end-of-bitmap are transparent, as browsers draw them), and
//! BI_PNG / BI_JPEG (the embedded stream is handed to this crate's own PNG / JPEG decoder).
//! Mask channels narrower than 8 bits are widened by `round(v·255 / (2^n − 1))`.
//!
//! NOT decoded: 2-bit and 64-bit DIBs, OS/2 Huffman 1D and RLE24, embedded ICC profiles (V5).

use alloc::vec::Vec;

use crate::reduce::{Reduced, Reducer, each_denom};
use crate::source::{Feed, Source};
use crate::{Budget, Error, Image, cost, le16, le32};

/// Decode a BMP file to RGBA8.
pub fn decode(b: &[u8], budget: &Budget) -> Result<Image, Error> {
    let (d, pix) = match headers(b, b.len())? {
        Kind::Png(at) => return crate::png::decode(&b[at..], budget),
        Kind::Jpeg(at) => return crate::jpeg::decode_within(&b[at..], budget),
        Kind::Rows(d, at) => (d, &b[at..]),
    };
    let mut out = budget.zeroed(budget.canvas(d.w as u32, d.h as u32, 1)?)?;
    budget.work(&[((d.w * d.h) as u64, cost::PLAIN), (b.len() as u64, cost::PLAIN)])?;
    if d.rle {
        rle(&mut Feed::new(&pix, budget)?, d.w, d.h, d.bpp, |x, r, i| {
            let o = ((if d.top_down { r } else { d.h - 1 - r }) * d.w + x) * 4;
            out[o..o + 4].copy_from_slice(&d.pal[i as usize]);
        });
    } else {
        out.chunks_exact_mut(d.w * 4).enumerate().for_each(|(y, line)| {
            let row = pix.get(d.at(y)..).unwrap_or(&[]);
            d.row(&row[..d.stride().min(row.len())], line)
        });
    }
    Ok(Image::still(d.w as u32, d.h as u32, out))
}

/// The most of a file its headers, masks and palette take, of any this decoder reads.
const HEAD: usize = 4096;

/// PIXELSIZE (SR10620): at `1/k` ([`crate::reduce`]), the file read a window at a time and one row held; of a run-length one
/// a byte a pixel is held, and a bit.
pub(crate) fn decode_reduced(src: &dyn Source, show: (u32, u32), budget: &Budget) -> Result<Reduced, Error> {
    let len = usize::try_from(src.len()).map_err(|_| Error::TooLarge)?;
    let mut head = budget.zeroed(len.min(HEAD))?;
    if !src.read(0, &mut head) {
        return Err(Error::Truncated);
    }
    let (d, off) = match headers(&head, len)? {
        Kind::Rows(d, off) => (d, off),
        Kind::Png(off) | Kind::Jpeg(off) => {
            // (Never a BMP in a BMP in a BMP.)
            let part = Part { src, at: off as u64 };
            let mut magic = [0u8; 32];
            let n = part.len().min(32) as usize;
            if !part.read(0, &mut magic[..n]) || !matches!(crate::sniff(&magic[..n]), Some(crate::Format::Png | crate::Format::Jpeg)) {
                return Err(Error::Malformed("bmp of a picture that is neither PNG nor JPEG"));
            }
            return crate::reduce::decode_reduced_from(&part, show, budget);
        }
    };
    budget.free(head);
    let mut feed = Feed::part(src, off as u64, (len - off) as u64, budget)?;
    let (w, h) = (d.w, d.h);
    let mut line = budget.zeroed(w * 4)?;
    // A run-length one: its indices, and which pixels it draws.
    let (mut idx, mut drawn) = (Vec::new(), Vec::new());
    if d.rle {
        budget.work(&[((w * h) as u64, cost::PLAIN), (feed.len() as u64, cost::PLAIN)])?;
        idx = budget.zeroed(w * h)?;
        drawn = budget.zeroed((w * h).div_ceil(8))?;
        rle(&mut feed, w, h, d.bpp, |x, r, i| {
            let o = (if d.top_down { r } else { h - 1 - r }) * w + x;
            idx[o] = i;
            drawn[o / 8] |= 1 << (o % 8);
        });
    }
    let mut row = budget.zeroed(if d.rle { 0 } else { d.stride() })?;
    let made = each_denom(w as u32, h as u32, show, budget, |k| {
        let mut out = Reducer::new(w, h, 1, k, budget)?;
        budget.work(&[(w as u64 * h as u64, 2 * cost::PLAIN)])?;
        for y in 0..h {
            budget.go_on()?;
            line.fill(0);
            if d.rle {
                for (x, o) in line.chunks_exact_mut(4).enumerate() {
                    let at = y * w + x;
                    if drawn[at / 8] >> (at % 8) & 1 != 0 {
                        o.copy_from_slice(&d.pal[idx[at] as usize]);
                    }
                }
            } else {
                let n = feed.copy(d.at(y), &mut row);
                d.row(&row[..n], &mut line);
            }
            out.row(&line);
        }
        Ok(Some(out.done(budget)))
    })?;
    [line, row, idx, drawn].into_iter().for_each(|v| budget.free(v));
    feed.close(budget);
    Ok(Reduced::of(made, (w as u32, h as u32), None, 1))
}

/// A source from a place of it on: the picture a BMP is a wrapper of.
struct Part<'a> {
    src: &'a dyn Source,
    at: u64,
}

impl Source for Part<'_> {
    fn len(&self) -> u64 {
        self.src.len() - self.at
    }
    fn read(&self, at: u64, out: &mut [u8]) -> bool {
        self.src.read(self.at + at, out)
    }
    fn whole(&self) -> Option<&[u8]> {
        self.src.whole().map(|w| &w[self.at as usize..])
    }
}

/// What the headers say the pixel array is, and where it begins.
enum Kind {
    Png(usize),
    Jpeg(usize),
    Rows(Dib, usize),
}

struct Dib {
    w: usize,
    h: usize,
    bpp: u16,
    rle: bool,
    top_down: bool,
    masks: [u32; 4],
    pal: [[u8; 4]; 256],
}

/// The headers of a file of `len` bytes, out of its first [`HEAD`] (or all).
fn headers(b: &[u8], len: usize) -> Result<Kind, Error> {
    if b.len() < 26 || &b[0..2] != b"BM" {
        return Err(Error::Malformed("bmp header"));
    }
    let off = le32(b, 10) as usize;
    let hs = le32(b, 14) as usize;
    let h0 = 14 + hs;
    if b.len() < h0 {
        return Err(Error::Truncated);
    }
    let (width, height, bpp, comp, clr_used);
    if hs == 12 {
        width = le16(b, 18) as i32;
        height = le16(b, 20) as i16 as i32;
        bpp = le16(b, 24);
        comp = 0;
        clr_used = 0;
    } else if hs >= 40 {
        width = le32(b, 18) as i32;
        height = le32(b, 22) as i32;
        bpp = le16(b, 28);
        comp = le32(b, 30);
        clr_used = le32(b, 46) as usize;
    } else if hs == 16 || hs == 64 {
        // OS/2 2.x: the first 16 bytes match BITMAPINFOHEADER.
        width = le32(b, 18) as i32;
        height = le32(b, 22) as i32;
        bpp = le16(b, 28);
        comp = if hs >= 20 { le32(b, 30) } else { 0 };
        clr_used = if hs >= 36 { le32(b, 46) as usize } else { 0 };
    } else {
        return Err(Error::Unsupported("bmp header size"));
    }
    if width <= 0 || height == 0 || height == i32::MIN {
        return Err(Error::Malformed("bmp dimensions"));
    }
    let top_down = height < 0;
    let (w, h) = (width as u32, height.unsigned_abs());
    // BI_JPEG / BI_PNG: the pixel array IS a JPEG / PNG stream.
    if comp == 4 || comp == 5 {
        if off > len {
            return Err(Error::Truncated);
        }
        return Ok(if comp == 5 { Kind::Png(off) } else { Kind::Jpeg(off) });
    }
    crate::sides(w, h)?;
    let (w, h) = (w as usize, h as usize);

    // Masks: inside a V2+ header (offset 40), or a 12/16-byte block after a 40-byte header.
    let mut masks = [0u32; 4];
    let bitfields = comp == 3 || comp == 6;
    if bitfields {
        let m = if hs >= 52 { 14 + 40 } else { h0 };
        let n = if hs >= 56 || comp == 6 { 4 } else { 3 };
        if b.len() < m + 4 * n {
            return Err(Error::Truncated);
        }
        for (i, mask) in masks.iter_mut().enumerate().take(n) {
            *mask = le32(b, m + 4 * i);
        }
    } else if bpp == 16 {
        masks = [0x7C00, 0x03E0, 0x001F, 0];
    } else if bpp == 32 {
        masks = [0x00FF_0000, 0x0000_FF00, 0x0000_00FF, 0];
    }
    if bitfields && hs >= 56 && hs != 64 {
        masks[3] = le32(b, 14 + 52);
    }

    // Palette.
    let mut pal: [[u8; 4]; 256] = [[0, 0, 0, 255]; 256];
    if bpp <= 8 {
        let entry = if hs == 12 { 3 } else { 4 };
        let pstart = h0 + if bitfields && hs == 40 { 12 } else { 0 };
        let max = 1usize << bpp;
        let n = if clr_used == 0 || clr_used > max { max } else { clr_used };
        for (i, p) in pal.iter_mut().enumerate().take(n) {
            let q = pstart + i * entry;
            if q + 3 > b.len() {
                break;
            }
            *p = [b[q + 2], b[q + 1], b[q], 255];
        }
    }

    if off > len {
        return Err(Error::Truncated);
    }
    let rle = match (comp, bpp) {
        (1, 8) | (2, 4) => true,
        (3 | 6, 1 | 4 | 8) => return Err(Error::Malformed("bmp bitfields on a palette image")),
        (0 | 3 | 6, 1 | 4 | 8 | 16 | 24 | 32) => false,
        _ => return Err(Error::Unsupported("bmp compression / bit depth")),
    };
    Ok(Kind::Rows(Dib { w, h, bpp, rle, top_down, masks, pal }, off))
}

impl Dib {
    /// A stored row's bytes, and where row `y` from the top is in the pixel array.
    fn stride(&self) -> usize {
        (self.w * self.bpp as usize).div_ceil(32) * 4
    }
    fn at(&self, y: usize) -> usize {
        (if self.top_down { y } else { self.h - 1 - y }) * self.stride()
    }
    /// A row out of its stored bytes, over what `out` holds: what a short pixel array leaves out stays as it is (transparent).
    fn row(&self, row: &[u8], out: &mut [u8]) {
        let (bpp, masks) = (self.bpp, &self.masks);
        let ch: [(u32, u32); 4] = core::array::from_fn(|i| field(masks[i]));
        for (x, o) in out.chunks_exact_mut(4).enumerate() {
            let px: [u8; 4] = match bpp {
                1 | 4 | 8 => {
                    let bit = x * bpp as usize;
                    let Some(&byte) = row.get(bit / 8) else { break };
                    let i = (byte >> (8 - bpp as usize - bit % 8)) & ((1u16 << bpp) - 1) as u8;
                    self.pal[i as usize]
                }
                24 => {
                    let Some(p) = row.get(x * 3..x * 3 + 3) else { break };
                    [p[2], p[1], p[0], 255]
                }
                _ => {
                    let v = if bpp == 16 {
                        let Some(p) = row.get(x * 2..x * 2 + 2) else { break };
                        u16::from_le_bytes([p[0], p[1]]) as u32
                    } else {
                        let Some(p) = row.get(x * 4..x * 4 + 4) else { break };
                        u32::from_le_bytes([p[0], p[1], p[2], p[3]])
                    };
                    let a = if masks[3] == 0 { 255 } else { widen(v, ch[3]) };
                    [widen(v, ch[0]), widen(v, ch[1]), widen(v, ch[2]), a]
                }
            };
            o.copy_from_slice(&px);
        }
    }
}

/// `(shift, bits)` of a contiguous channel mask.
fn field(mask: u32) -> (u32, u32) {
    if mask == 0 {
        return (0, 0);
    }
    let shift = mask.trailing_zeros();
    let bits = (mask >> shift).trailing_ones().min(32 - shift);
    (shift, bits)
}

/// Extract a mask channel and widen it to 8 bits: `round(v * 255 / (2^bits - 1))` below 8 bits (the
/// table Blink's BMP reader uses), the top 8 bits at 8 or more.
fn widen(v: u32, (shift, bits): (u32, u32)) -> u8 {
    if bits == 0 {
        return 0;
    }
    let x = (v >> shift) & ((1u64 << bits) - 1) as u32;
    if bits >= 8 {
        return (x >> (bits - 8)) as u8;
    }
    let max = (1u32 << bits) - 1;
    ((x * 255 + max / 2) / max) as u8
}

/// BI_RLE8 / BI_RLE4 (the run-length encodings of the DIB spec): `draw(x, stored row, index)`. Unwritten pixels stay
/// transparent.
fn rle(p: &mut Feed, w: usize, h: usize, bpp: u16, mut draw: impl FnMut(usize, usize, u8)) {
    let (mut x, mut r, mut i) = (0usize, 0usize, 0usize);
    let mut put = |x: usize, r: usize, idx: u8| {
        if x < w && r < h {
            draw(x, r, idx);
        }
    };
    while r < h {
        let (Some(n), Some(c)) = (p.get(i), p.get(i + 1)) else { break };
        let n = n as usize;
        i += 2;
        if n > 0 {
            // Encoded run: `n` pixels of `c` (RLE4 alternates its two nibbles).
            // PIXELSIZE (SR10620): of a run past the row's end only its length counts.
            for k in 0..n.min(w.saturating_sub(x)) {
                let idx = if bpp == 8 { c } else if k % 2 == 0 { c >> 4 } else { c & 15 };
                put(x + k, r, idx);
            }
            x += n;
            continue;
        }
        match c {
            0 => {
                x = 0;
                r += 1;
            }
            1 => break,
            2 => {
                let (Some(a), Some(b)) = (p.get(i), p.get(i + 1)) else { break };
                x += a as usize;
                r += b as usize;
                i += 2;
            }
            n => {
                // Absolute mode: `n` literal pixels, padded to a 16-bit boundary.
                let n = n as usize;
                let bytes = if bpp == 8 { n } else { n.div_ceil(2) };
                for k in 0..n {
                    let Some(byte) = p.get(i + if bpp == 8 { k } else { k / 2 }) else { break };
                    let idx = if bpp == 8 { byte } else if k % 2 == 0 { byte >> 4 } else { byte & 15 };
                    put(x, r, idx);
                    x += 1;
                }
                i += bytes + (bytes & 1);
            }
        }
    }
}
