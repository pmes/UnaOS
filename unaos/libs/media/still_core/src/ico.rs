// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! `.ico` and `.cur`: a directory of pictures, each a PNG or a BMP without its file header (a DIB) followed by a mask of
//! one bit a pixel. The one shown is the largest, the deepest of those, by what the directory says (Chromium's choice);
//! its size is its own.
//!
//! A DIB's height counts its picture and its mask. One of 32 bits whose alpha is not all zero is shown by that alpha and
//! its mask is not looked at; any other is opaque where its mask is 0. A mask the file does not hold hides nothing.

use alloc::vec::Vec;

use pixel_core::{Error, Image, MAX_DIM, MAX_PIXELS};

fn u16_at(b: &[u8], i: usize) -> Option<usize> {
    Some(u16::from_le_bytes(b.get(i..i.checked_add(2)?)?.try_into().ok()?) as usize)
}
fn u32_at(b: &[u8], i: usize) -> Option<usize> {
    Some(u32::from_le_bytes(b.get(i..i.checked_add(4)?)?.try_into().ok()?) as usize)
}

/// How many pictures the directory says it has, when `b` starts as an icon's or a cursor's does and the first of them, if
/// `b` reaches to where that is said, lies behind the directory (a TGA starts with a cursor's four bytes).
fn count(b: &[u8]) -> Option<usize> {
    let n = u16_at(b, 4)?;
    let starts = matches!(b.get(..4)?, [0, 0, 1 | 2, 0]) && n > 0;
    (starts && u32_at(b, 6 + 12).is_none_or(|at| at >= 6 + 16 * n)).then_some(n)
}

/// An icon or a cursor, by its first 22 bytes or as many as there are.
pub fn is_ico(b: &[u8]) -> bool {
    count(b).is_some()
}

/// The picture an icon or a cursor shows.
pub fn decode(b: &[u8]) -> Result<Image, Error> {
    let n = count(b).ok_or(Error::UnknownFormat)?;
    let list = b.get(6..6 + 16 * n).ok_or(Error::Truncated)?;
    let side = |v: u8| if v == 0 { 256usize } else { v as usize };
    // A side of 0 is 256. Where an icon's depth stands a cursor has its hot spot; without one the number of colours tells,
    // 0 of them again being 256. The first of equals.
    let depth = |e: &[u8]| match u16_at(e, 6) {
        Some(d) if d != 0 && b[2] == 1 => d,
        _ => side(e[2]).ilog2() as usize,
    };
    let best = list.chunks_exact(16).rev().max_by_key(|e| (side(e[0]) * side(e[1]), depth(e)));
    let d = data(b, best.ok_or(Error::Truncated)?).ok_or(Error::Truncated)?;
    if pixel_core::sniff(d) == Some(pixel_core::Format::Png) { pixel_core::decode_png(d) } else { dib(d) }
}

/// The bytes of the picture that directory entry `e` names.
fn data<'a>(b: &'a [u8], e: &[u8]) -> Option<&'a [u8]> {
    let (len, at) = (u32_at(e, 8)?, u32_at(e, 12)?);
    b.get(at..at.checked_add(len)?)
}

fn dib(d: &[u8]) -> Result<Image, Error> {
    let head = u32_at(d, 0).ok_or(Error::Truncated)?;
    if !(40..=124).contains(&head) {
        return Err(Error::Unsupported("icon picture's header"));
    }
    let at = |i| u32_at(d, i).ok_or(Error::Truncated);
    let (w, both, depth, coding) = (at(4)?, at(8)? as u32 as i32, u16_at(d, 14).ok_or(Error::Truncated)?, at(16)?);
    let (down, h) = (both < 0, both.unsigned_abs() as usize / 2);
    if w == 0 || h == 0 {
        return Err(Error::Malformed("icon picture's size"));
    }
    if w > MAX_DIM as usize || h > MAX_DIM as usize || (w * h) as u64 > MAX_PIXELS {
        return Err(Error::TooLarge);
    }
    if !matches!(depth, 1 | 4 | 8 | 16 | 24 | 32) || !matches!(coding, 0 | 3) {
        return Err(Error::Unsupported("icon picture's coding")); // a run-length one could name more than it holds
    }
    let colours = if depth <= 8 { Some(at(32)?).filter(|&c| c != 0).unwrap_or(1 << depth).min(256) } else { 0 };
    let from = head + if coding == 3 && head == 40 { 12 } else { 0 } + colours * 4;
    let end = from + (w * depth).div_ceil(32) * 4 * h;
    let px = d.get(from..end).ok_or(Error::Truncated)?; // all of the picture is here: what is taken below is what was given
    let mut img = if depth == 32 && coding == 0 {
        let mut rgba = Vec::new();
        rgba.try_reserve_exact(px.len()).map_err(|_| Error::OutOfMemory)?;
        for y in 0..h {
            let row = if down { y } else { h - 1 - y };
            rgba.extend(px[row * w * 4..][..w * 4].as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0], p[3]]));
        }
        Image { width: w as u32, height: h as u32, rgba, frames: None, loop_count: None, orientation: 1, icc: None, text: Vec::new() }
    } else {
        // As a BMP file: the header one has, and the picture's height alone.
        let mut f = Vec::new();
        f.try_reserve_exact(14 + end).map_err(|_| Error::OutOfMemory)?;
        f.extend(*b"BM");
        for v in [14 + end, 0, 14 + from] {
            f.extend((v as u32).to_le_bytes());
        }
        f.extend(&d[..8]);
        f.extend((if down { -(h as i32) } else { h as i32 }).to_le_bytes());
        f.extend(&d[12..end]);
        pixel_core::decode_bmp(&f)?
    };
    let (out, _) = img.rgba.as_chunks_mut::<4>();
    if depth == 32 && (coding == 0 || head >= 56) && out.iter().any(|p| p[3] != 0) {
        return Ok(img);
    }
    let (mask, line) = (&d[end..], w.div_ceil(32) * 4);
    for (i, p) in out.iter_mut().enumerate() {
        let (x, y) = (i % w, i / w);
        let row = if down { y } else { h - 1 - y };
        let hidden = mask.get(row * line + x / 8).is_some_and(|m| m << (x % 8) & 0x80 != 0);
        *p = if hidden { [0; 4] } else { [p[0], p[1], p[2], 255] };
    }
    Ok(img)
}
