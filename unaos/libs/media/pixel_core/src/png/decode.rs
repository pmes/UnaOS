// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! PNG decoder — ISO/IEC 15948:2004 / W3C PNG Specification (Third Edition).
//!
//! Covered: the signature (§5.2); chunk layout with CRC-32 (§5.3) — a bad CRC on a CRITICAL chunk is
//! refused, a bad CRC on an ancillary chunk drops that chunk (§13.2's "ancillary chunk errors may be
//! ignored"); IHDR (§11.2.2) with every legal colour-type/bit-depth pair of Table 11.1 — greyscale
//! 1/2/4/8/16, truecolour 8/16, indexed 1/2/4/8, greyscale+alpha 8/16, truecolour+alpha 8/16; PLTE
//! (§11.2.3); IDAT concatenation + zlib (§10, RFC 1950/1951, through [`crate::inflate`]); all five
//! filter types with the Paeth predictor (§9); Adam7 interlacing (§8.2); tRNS for all three colour
//! types that allow it (§11.3.2.1).
//!
//! Sample scaling to 8 bits (§13.12): sub-8-bit samples are scaled up exactly (`v * 255 / (2^d - 1)`,
//! i.e. bit replication); 16-bit samples are reduced by `(v * 255 + 32895) >> 16`, the correctly
//! rounded `v / 257`.
//!
//! NOT applied: gAMA, cHRM, sRGB, iCCP (colour management, §12) — the samples are returned as stored; iCCP is surfaced as `Image::icc`.
//! A browser that colour-manages will show a file carrying gAMA != 1/2.2 differently; the oracle
//! compares with those chunks stripped. sBIT is ignored (it is advisory).
//!
//! APNG (ANIMWEBP, the APNG specification — PNG 3rd edition §11.3.6 / the Mozilla APNG 1.0 text):
//! `acTL` (frame count, plays), `fcTL` (sequence number, frame rectangle, delay fraction, dispose_op,
//! blend_op), `fdAT` (sequence number + frame data, possibly split across chunks). The default image
//! is frame 0 when an `fcTL` precedes the first `IDAT`, else it is not shown and the animation is the
//! `fdAT` frames alone (Blink shows the first of those). Every frame is decoded with the IHDR's colour
//! type, depth, interlace, PLTE and tRNS at its own size, then composited onto a transparent canvas:
//! `APNG_BLEND_OP_SOURCE` copies the rectangle, `APNG_BLEND_OP_OVER` blends it with
//! [`crate::blend_nonpremult`] (a transparent destination takes the source as is, as Blink's
//! `BlendRGBARaw` does); dispose `NONE` keeps, `BACKGROUND` clears the rectangle to transparent black,
//! `PREVIOUS` restores the canvas as it was before the frame (on frame 0: `BACKGROUND`, per the spec).
//! Delays are `round(1000 * num / den)` ms with `den = 0` read as 100. A sequence-number break, a
//! frame outside the canvas, or a frame that fails to decode ends the animation at the frames before
//! it (a broken FIRST frame falls back to the default image).

use alloc::string::String;
use alloc::vec::Vec;

use crate::budget::{Limit, Over};
use crate::inflate::{ByteSource, InflateError, Sink};
use crate::reduce::{Reduced, Reducer, Scatter, Small, each_denom};
use crate::{Budget, Error, Frame, Image, be32, cost, crc};

const SIG: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

/// Adam7 passes: (x start, y start, x step, y step) — §8.2, Table 8.1.
const ADAM7: [(usize, usize, usize, usize); 7] = [
    (0, 0, 8, 8),
    (4, 0, 8, 8),
    (0, 4, 4, 8),
    (2, 0, 4, 4),
    (0, 2, 2, 4),
    (1, 0, 2, 2),
    (0, 1, 1, 2),
];

#[derive(Clone)]
struct Header {
    width: usize,
    height: usize,
    depth: u8,
    ctype: u8,
    interlace: bool,
}

impl Header {
    /// Samples per pixel (Table 11.1).
    fn channels(&self) -> usize {
        match self.ctype {
            0 | 3 => 1,
            2 => 3,
            4 => 2,
            _ => 4,
        }
    }
    fn bits_per_pixel(&self) -> usize {
        self.channels() * self.depth as usize
    }
    /// Bytes in one filtered scanline of `w` pixels, excluding the filter-type byte.
    fn row_bytes(&self, w: usize) -> usize {
        (w * self.bits_per_pixel()).div_ceil(8)
    }
    /// The filter's `bpp` (§9.2): bytes per complete pixel, at least 1.
    fn filter_bpp(&self) -> usize {
        self.bits_per_pixel().div_ceil(8).max(1)
    }
}

/// Transparency as tRNS states it, in the image's own sample space.
enum Trns {
    None,
    Gray(u16),
    Rgb(u16, u16, u16),
}

/// Decode a PNG file to straight RGBA8 (an APNG: every composited frame too, through
/// [`ApngStepper`] — the compositor [`crate::Animation`] streams one frame at a time).
/// PIXELSIZE (SR10620): every canvas the listed frames will need is held to `budget` before the first.
pub fn decode(bytes: &[u8], budget: &Budget) -> Result<Image, Error> {
    let mut p = parse(bytes, budget)?;
    // An APNG: composite its frames; a still (or an APNG whose animation is unusable) is the IDAT.
    if let Some(mut st) = ApngStepper::new(&p, budget)? {
        let n = p.afr.len();
        budget.canvas(p.width(), p.height(), n)?;
        // Every frame, and the first again as the still.
        budget.fits((n as u64 + 1) * st.canvas.len() as u64)?;
        let mut frames: Vec<Frame> = budget.empty(n)?;
        while let Some(r) = st.step(&p, bytes, budget) {
            let delay_ms = r?;
            budget.work(&[(st.canvas.len() as u64 / 4, cost::PLAIN)])?;
            frames.push(Frame { delay_ms, rgba: budget.copied(&st.canvas)? });
        }
        if let Some(first) = frames.first() {
            let rgba = budget.copied(&first.rgba)?;
            let mut img = Image::still(p.h.width as u32, p.h.height as u32, rgba).with_icc(p.icc.take()).with_text(core::mem::take(&mut p.text)); // VUGPHOTOCROPMETA (SR582)
            if frames.len() > 1 {
                img.frames = Some(frames);
                img.loop_count = st.loop_count();
            }
            return Ok(img);
        }
        budget.free(st.canvas);
    }
    p.still(bytes, budget)
}

/// PIXELSIZE (SR10620): a still at `1/k` ([`crate::reduce`]). (Of an animation, the picture a viewer without animations shows.)
pub(crate) fn decode_reduced(bytes: &[u8], show: (u32, u32), budget: &Budget) -> Result<Reduced, Error> {
    let p = parse_any(bytes, budget)?;
    let (w, h) = (p.h.width, p.h.height);
    let made = each_denom(w as u32, h as u32, show, budget, |k| small(&p.h, &p.palette, &p.trns, p.idat(bytes), p.idat_len, k, budget).map(Some))?;
    Ok(Reduced::of(made, (w as u32, h as u32), p.icc, 1))
}

/// The picture at `1/k`: every pixel of it is in a mean, those of an interlaced one in the order they come.
fn small(h: &Header, pal: &[[u8; 4]], trns: &Trns, src: impl ByteSource, len: usize, k: usize, budget: &Budget) -> Result<Small, Error> {
    if !h.interlace {
        let mut out = Reducer::new(h.width, h.height, 1, k, budget)?;
        rows(h, pal, trns, src, len, budget, |_, _, line| out.row(line))?;
        return Ok(out.done(budget));
    }
    let mut out = Scatter::new(h.width, h.height, k, budget)?;
    rows(h, pal, trns, src, len, budget, |pass, py, line| {
        let (x0, y0, dx, dy) = ADAM7[pass];
        out.row(y0 + py * dy, (x0, dx), line);
    })?;
    Ok(out.done(budget))
}

/// PIXELSIZE (SR10623): an interlaced picture whose chunks the caller has walked, at `1/k`, for a program that reads the file
/// by ranges: IHDR's `(width, height, depth, colour type)`, PLTE's bytes, and the `len` bytes of IDAT data, which `open`
/// begins again for each scale tried.
pub fn interlaced<S: ByteSource>((width, height, depth, ctype): (u32, u32, u8, u8), plte: &[u8], len: u64, mut open: impl FnMut() -> S, show: (u32, u32), budget: &Budget) -> Result<Reduced, Error> {
    crate::sides(width, height)?;
    if !matches!((ctype, depth), (0, 1 | 2 | 4 | 8 | 16) | (2, 8 | 16) | (3, 1 | 2 | 4 | 8) | (4, 8 | 16) | (6, 8 | 16)) {
        return Err(Error::Malformed("IHDR colour type / bit depth"));
    }
    let h = Header { width: width as usize, height: height as usize, depth, ctype, interlace: true };
    let mut pal = budget.empty(256)?;
    pal.extend(plte.chunks_exact(3).take(256).map(|c| [c[0], c[1], c[2], 255]));
    let len = usize::try_from(len).unwrap_or(usize::MAX);
    let made = each_denom(width, height, show, budget, |k| small(&h, &pal, &Trns::None, open(), len, k, budget).map(Some))?;
    budget.free(pal);
    Ok(Reduced::of(made, (width, height), None, 1))
}

/// The first frame of an animation is the picture its IDAT holds.
pub(crate) fn first_is_default(bytes: &[u8], budget: &Budget) -> Result<bool, Error> {
    let held = budget.held();
    let yes = parse_any(bytes, budget)?.default_is_frame;
    budget.give_to(held);
    Ok(yes)
}

/// An APNG of more than one frame.
pub(crate) fn is_animated(bytes: &[u8]) -> bool {
    crate::facts_of(bytes).is_some_and(|f| f.animated)
}

/// A parsed PNG: the IHDR, PLTE/tRNS, where the IDAT stream is and the APNG frame table, nothing decoded. The file's bytes
/// are passed to every call.
pub struct Parsed {
    h: Header,
    palette: Vec<[u8; 4]>,
    trns: Trns,
    /// The file from its first IDAT chunk to the end of its last, and the bytes of stream in them.
    idat: core::ops::Range<usize>,
    idat_len: usize,
    actl: Option<u32>,
    default_is_frame: bool,
    afr: Vec<ApngFrame>, icc: Option<Vec<u8>>,
    text: Vec<(String, String)>, // VUGPHOTOCROPMETA (SR582)
}

impl Parsed {
    /// The IDAT image (a still, or an APNG shown without its animation).
    pub fn still(self, bytes: &[u8], budget: &Budget) -> Result<Image, Error> {
        budget.canvas(self.width(), self.height(), 1)?;
        let rgba = self.pixels(&self.h, self.idat(bytes), self.idat_len, budget)?;
        Ok(Image::still(self.h.width as u32, self.h.height as u32, rgba).with_icc(self.icc).with_text(self.text)) // VUGPHOTOCROPMETA (SR582): the tEXt pairs
    }
    fn idat<'a>(&self, bytes: &'a [u8]) -> Idat<'a> {
        Idat { rest: bytes.get(self.idat.clone()).unwrap_or(&[]), chunk: &[] }
    }
    pub fn width(&self) -> u32 {
        self.h.width as u32
    }
    pub fn height(&self) -> u32 {
        self.h.height as u32
    }
    /// KERNEL-ANIM-ICC (B974): the embedded profile (iCCP inflated; None under a cICP), for `crate::Animation::icc`.
    pub(crate) fn take_icc(&mut self) -> Option<Vec<u8>> {
        self.icc.take()
    }

    /// One image (the IDAT, or an APNG frame's data) at the size `h` states, to straight RGBA8.
    fn pixels(&self, h: &Header, src: impl ByteSource, len: usize, budget: &Budget) -> Result<Vec<u8>, Error> {
        // PIXELSIZE (SR10621): a stream that cannot hold the picture is not worth a buffer of the picture's size.
        holds(h, len)?;
        let w = h.width;
        let mut rgba = budget.zeroed(w * h.height * 4)?;
        rows(h, &self.palette, &self.trns, src, len, budget, |pass, py, line| {
            if !h.interlace {
                rgba[py * w * 4..(py + 1) * w * 4].copy_from_slice(line);
                return;
            }
            let (x0, y0, dx, dy) = ADAM7[pass];
            for (px, c) in line.chunks_exact(4).enumerate() {
                let d = ((y0 + py * dy) * w + x0 + px * dx) * 4;
                rgba[d..d + 4].copy_from_slice(c);
            }
        })?;
        Ok(rgba)
    }
}

/// The IDAT chunks' data, one after the other, out of the file itself.
struct Idat<'a> {
    rest: &'a [u8],
    chunk: &'a [u8],
}

impl ByteSource for Idat<'_> {
    #[inline]
    fn next(&mut self) -> Option<u8> {
        loop {
            if let Some((&b, more)) = self.chunk.split_first() {
                self.chunk = more;
                return Some(b);
            }
            // [`parse`] held every length here to the file.
            if self.rest.len() < 12 {
                return None;
            }
            let end = 8 + be32(self.rest, 0) as usize;
            if &self.rest[4..8] == b"IDAT" {
                self.chunk = self.rest.get(8..end)?;
            }
            self.rest = self.rest.get(end + 4..)?;
        }
    }
}

/// Walk the chunks: everything [`decode`] needs, nothing inflated.
pub fn parse(bytes: &[u8], budget: &Budget) -> Result<Parsed, Error> {
    let p = parse_any(bytes, budget)?;
    budget.canvas(p.width(), p.height(), 1)?;
    Ok(p)
}

/// [`parse`] of a picture of any size a side of which is within [`crate::MAX_DIM`].
fn parse_any(bytes: &[u8], budget: &Budget) -> Result<Parsed, Error> {
    budget.work(&[(bytes.len() as u64, cost::PLAIN)])?; // each chunk's checksum
    if bytes.len() < 8 || bytes[..8] != SIG {
        return Err(Error::Malformed("png signature"));
    }
    let mut pos = 8usize;
    let mut hdr: Option<Header> = None;
    let mut palette: Vec<[u8; 4]> = Vec::new();
    let mut trns = Trns::None;
    let (mut idat, mut idat_len) = (0..0usize, 0usize);
    let mut seen_idat = false;
    let mut idat_done = false;
    let mut seen_iend = false;
    // APNG state: acTL (frames, plays), the fcTL frames with their fdAT data, the next sequence number.
    let mut actl: Option<u32> = None;
    let mut afr: Vec<ApngFrame> = Vec::new();
    let mut default_is_frame = false;
    let mut next_seq = 0u32;
    let mut anim_broken = false; let (mut icc, mut cicp) = (None, false);
    let mut text: Vec<(String, String)> = Vec::new(); // VUGPHOTOCROPMETA (SR582): the tEXt pairs, empty (no allocation) when none
    let mut spare = SPARE; // PIXELSIZE (SR10621): what the metadata may still inflate

    while pos + 12 <= bytes.len() {
        let len = be32(bytes, pos) as usize;
        if len > 0x7FFF_FFFF || pos + 12 + len > bytes.len() {
            return Err(Error::Truncated);
        }
        let kind = &bytes[pos + 4..pos + 8];
        let data = &bytes[pos + 8..pos + 8 + len];
        let want = be32(bytes, pos + 8 + len);
        let got = crc::crc32(&bytes[pos + 4..pos + 8 + len]);
        let critical = kind[0] & 0x20 == 0;
        pos += 12 + len;
        if got != want {
            if critical {
                return Err(Error::Checksum("png chunk crc"));
            }
            continue;
        }
        if seen_idat && kind != b"IDAT" {
            idat_done = true;
        }
        match kind {
            b"IHDR" => {
                if hdr.is_some() || len != 13 {
                    return Err(Error::Malformed("IHDR"));
                }
                let width = be32(data, 0);
                let height = be32(data, 4);
                let (depth, ctype) = (data[8], data[9]);
                let ok = matches!(
                    (ctype, depth),
                    (0, 1 | 2 | 4 | 8 | 16) | (2, 8 | 16) | (3, 1 | 2 | 4 | 8) | (4, 8 | 16) | (6, 8 | 16)
                );
                if !ok {
                    return Err(Error::Malformed("IHDR colour type / bit depth"));
                }
                if data[10] != 0 || data[11] != 0 {
                    return Err(Error::Malformed("IHDR compression/filter method"));
                }
                if data[12] > 1 {
                    return Err(Error::Malformed("IHDR interlace method"));
                }
                if width > 0x7FFF_FFFF || height > 0x7FFF_FFFF {
                    return Err(Error::Malformed("IHDR dimension above 2^31-1"));
                }
                crate::sides(width, height)?;
                hdr = Some(Header {
                    width: width as usize,
                    height: height as usize,
                    depth,
                    ctype,
                    interlace: data[12] == 1,
                });
            }
            b"PLTE" => {
                if hdr.is_none() || len % 3 != 0 || len == 0 || len > 768 || seen_idat {
                    return Err(Error::Malformed("PLTE"));
                }
                palette = budget.empty(256)?;
                palette.extend(data.chunks_exact(3).map(|c| [c[0], c[1], c[2], 255]));
            }
            b"tRNS" => {
                let h = hdr.as_ref().ok_or(Error::Malformed("tRNS before IHDR"))?;
                match h.ctype {
                    3 => {
                        // Entries beyond the palette are an error per §11.3.2.1; be lenient and
                        // apply only the ones that land on a palette slot.
                        for (i, &a) in data.iter().enumerate() {
                            if let Some(p) = palette.get_mut(i) {
                                p[3] = a;
                            }
                        }
                    }
                    0 if len >= 2 => trns = Trns::Gray(u16::from_be_bytes([data[0], data[1]])),
                    2 if len >= 6 => {
                        trns = Trns::Rgb(
                            u16::from_be_bytes([data[0], data[1]]),
                            u16::from_be_bytes([data[2], data[3]]),
                            u16::from_be_bytes([data[4], data[5]]),
                        )
                    }
                    _ => {} // tRNS is prohibited for types 4 and 6: ignored as ancillary.
                }
            }
            b"IDAT" => {
                if hdr.is_none() {
                    return Err(Error::Malformed("IDAT before IHDR"));
                }
                if idat_done {
                    return Err(Error::Malformed("IDAT chunks not consecutive"));
                }
                if !seen_idat {
                    idat.start = pos - 12 - len;
                }
                seen_idat = true;
                idat.end = pos;
                idat_len += len;
            }
            b"acTL" => {
                if len == 8 && actl.is_none() && !seen_idat && be32(data, 0) > 0 {
                    actl = Some(be32(data, 4));
                }
            }
            b"fcTL" => {
                let Some(h) = hdr.as_ref() else { continue };
                if anim_broken {
                    continue;
                }
                match parse_fctl(data, h, next_seq, !seen_idat && afr.is_empty()) {
                    Some(fr) => {
                        if !seen_idat {
                            default_is_frame = true;
                        }
                        budget.push(&mut afr, fr)?;
                        next_seq += 1;
                    }
                    None => anim_broken = true,
                }
            }
            b"fdAT" => {
                if anim_broken || len < 4 {
                    continue;
                }
                // fdAT belongs to the last fcTL, which must be a frame after the IDAT.
                let ok = be32(data, 0) == next_seq && seen_idat && !(default_is_frame && afr.len() == 1);
                match afr.last_mut() {
                    Some(fr) if ok => {
                        budget.append(&mut fr.data, &data[4..])?;
                        next_seq += 1;
                    }
                    _ => anim_broken = true,
                }
            }
            b"IEND" => {
                seen_iend = true;
                break;
            }
            b"iCCP" | b"cICP" => icc_chunk(&mut icc, &mut cicp, kind, data, &mut spare, budget)?,
            b"tEXt" => text_chunk(&mut text, data, budget), b"zTXt" => ztxt_chunk(&mut text, data, &mut spare, budget), b"iTXt" => itxt_chunk(&mut text, data, &mut spare, budget), // VUGPHOTOCROPMETA (SR582); VUGPHOTOCROPMETAITXT (SR614): zTXt / iTXt
            _ => {
                if critical {
                    return Err(Error::Unsupported("unknown critical png chunk"));
                }
            }
        }
    }
    let h = hdr.ok_or(Error::Malformed("no IHDR"))?;
    if !seen_idat {
        return Err(Error::Malformed("no IDAT"));
    }
    let _ = seen_iend; // a missing IEND is tolerated: every pixel was already delivered.
    if h.ctype == 3 && palette.is_empty() {
        return Err(Error::Malformed("indexed image without PLTE"));
    }

    Ok(Parsed { h, palette, trns, idat, idat_len, actl, default_is_frame, afr, icc: if cicp { None } else { icc }, text })
}

/// The filtered stream's bytes `h` implies (at most 65,536 rows of 8 x 65,536 bytes and the filter's).
fn raw_len(h: &Header) -> usize {
    if !h.interlace {
        return h.height * (1 + h.row_bytes(h.width));
    }
    ADAM7.iter().fold(0, |n, &(x0, y0, dx, dy)| {
        let (pw, ph) = pass_dims(h.width, h.height, x0, y0, dx, dy);
        n + if pw > 0 { ph * (1 + h.row_bytes(pw)) } else { 0 }
    })
}

/// [`Error::Truncated`] when `n` bytes cannot inflate to the picture `h` states.
fn holds(h: &Header, n: usize) -> Result<(), Error> {
    if raw_len(h) > crate::inflate::most_from(n) { Err(Error::Truncated) } else { Ok(()) }
}

/// Inflate one image's zlib stream (the IDAT, or one APNG frame's fdAT data: `len` bytes) at the size `h` states and hand
/// each row to `out` as RGBA8, with its pass (0 of a picture not interlaced) and its number in it. PIXELSIZE (SR10620): two rows are held, never the picture.
#[allow(clippy::too_many_arguments)]
fn rows(h: &Header, pal: &[[u8; 4]], trns: &Trns, src: impl ByteSource, len: usize, budget: &Budget, out: impl FnMut(usize, usize, &[u8])) -> Result<(), Error> {
    holds(h, len)?;
    let passes = if h.interlace { 7 } else { 1 };
    // What it comes to is refused before it is begun; it is charged as it is done.
    let sum = (0..passes).fold((len as u64).saturating_mul(cost::DEFLATE_IN), |n, p| {
        let (w, rows) = pass_of(h, p);
        n.saturating_add(rows as u64 * row_cost(h, w))
    });
    if sum > budget.left() {
        return Err(Over(Limit::Work).into());
    }
    let held = budget.held();
    budget.take(crate::inflate::WINDOW as u64)?;
    let mut sink = Lines { h, pal, trns, budget, passes, out, pass: 0, w: 0, left: 0, stride: 0, at: 0, y: 0, buf: budget.zeroed(2 * (1 + h.row_bytes(h.width)))?, line: budget.zeroed(h.width * 4)?, stop: None };
    sink.begin();
    let mut src = crate::Metered::new(src, budget);
    let r = crate::inflate::zlib_inflate(&mut src, &mut sink);
    let (stop, whole) = (sink.stop.take(), sink.pass >= passes);
    drop(sink);
    budget.give_to(held);
    match r {
        _ if stop.is_some() => Err(stop.unwrap_or(Error::Truncated)),
        _ if src.over.is_some() && !whole => Err(src.over.unwrap_or(Over(Limit::Work)).into()),
        Err(InflateError::OutOfMemory) => Err(Error::OutOfMemory),
        // Data past the last row (libpng's "extra compressed data") is not read.
        Ok(_) | Err(InflateError::SinkRejected) => if whole { Ok(()) } else { Err(Error::Truncated) },
        Err(_) if whole && src.over.is_some() => Ok(()),
        Err(e) => Err(Error::Inflate(e)),
    }
}

/// Pass `p`'s size; the picture's own when it is not interlaced.
fn pass_of(h: &Header, p: usize) -> (usize, usize) {
    if !h.interlace {
        return (h.width, h.height);
    }
    let (x0, y0, dx, dy) = ADAM7[p];
    let (w, rows) = pass_dims(h.width, h.height, x0, y0, dx, dy);
    if w == 0 { (0, 0) } else { (w, rows) }
}

/// The work of a row of `w` pixels.
fn row_cost(h: &Header, w: usize) -> u64 {
    (1 + h.row_bytes(w)) as u64 * cost::DEFLATE_OUT + w as u64 * cost::PNG_PIXEL
}

/// The inflater's bytes made rows.
struct Lines<'a, F> {
    h: &'a Header,
    pal: &'a [[u8; 4]],
    trns: &'a Trns,
    budget: &'a Budget,
    passes: usize,
    out: F,
    pass: usize,
    /// Of this pass: its width, the rows still to come, a row's bytes with its filter's, the row's number.
    w: usize,
    left: usize,
    stride: usize,
    y: usize,
    /// How much of the row is here.
    at: usize,
    /// The row before, unfiltered, and this one; this one's pixels.
    buf: Vec<u8>,
    line: Vec<u8>,
    stop: Option<Error>,
}

impl<F: FnMut(usize, usize, &[u8])> Lines<'_, F> {
    /// `self.pass`, or the next that has a row.
    fn begin(&mut self) {
        while self.pass < self.passes {
            (self.w, self.left) = pass_of(self.h, self.pass);
            if self.left > 0 {
                self.stride = 1 + self.h.row_bytes(self.w);
                (self.y, self.at) = (0, self.stride);
                return;
            }
            self.pass += 1;
        }
    }

    fn row(&mut self) -> Result<(), Error> {
        self.budget.spend(row_cost(self.h, self.w))?;
        let n = self.stride;
        let from = if self.y == 0 { n } else { 0 };
        unfilter_rows(self.h.filter_bpp(), n, &mut self.buf[from..2 * n])?;
        expand_row(self.h, self.pal, self.trns, &self.buf[n + 1..2 * n], self.w, &mut self.line);
        (self.out)(self.pass, self.y, &self.line[..self.w * 4]);
        self.buf.copy_within(n..2 * n, 0);
        self.buf[0] = 0; // the row before needs no filter undone
        self.y += 1;
        self.at = n;
        self.left -= 1;
        if self.left == 0 {
            self.pass += 1;
            self.begin();
        }
        Ok(())
    }
}

impl<F: FnMut(usize, usize, &[u8])> Sink for Lines<'_, F> {
    /// Its rows end, and each is charged.
    fn most(&self) -> u64 {
        u64::MAX
    }
    #[inline]
    fn push(&mut self, byte: u8) -> Result<(), ()> {
        if self.pass >= self.passes {
            return Err(());
        }
        self.buf[self.at] = byte;
        self.at += 1;
        if self.at == 2 * self.stride {
            if let Err(e) = self.row() {
                self.stop = Some(e);
                return Err(());
            }
        }
        Ok(())
    }
}

/// One APNG frame: its fcTL and (after the IDAT) its concatenated fdAT data.
struct ApngFrame {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
    delay_ms: u32,
    dispose: u8,
    blend_over: bool,
    data: Vec<u8>,
}

/// Parse an fcTL (26 bytes): `None` when the sequence number is out of order or the rectangle is
/// empty, leaves the canvas, or (for a default-image frame) is not the whole canvas at (0, 0).
fn parse_fctl(d: &[u8], h: &Header, seq: u32, is_default: bool) -> Option<ApngFrame> {
    if d.len() < 26 || be32(d, 0) != seq {
        return None;
    }
    let (w, ht, x, y) = (be32(d, 4) as usize, be32(d, 8) as usize, be32(d, 12) as usize, be32(d, 16) as usize);
    if w == 0 || ht == 0 || x.checked_add(w)? > h.width || y.checked_add(ht)? > h.height {
        return None;
    }
    if is_default && (x, y, w, ht) != (0, 0, h.width, h.height) {
        return None;
    }
    let num = u16::from_be_bytes([d[20], d[21]]) as u32;
    let den = match u16::from_be_bytes([d[22], d[23]]) as u32 {
        0 => 100,
        n => n,
    };
    let (dispose, blend) = (d[24], d[25]);
    if dispose > 2 || blend > 1 {
        return None;
    }
    Some(ApngFrame { x, y, w, h: ht, delay_ms: (num * 1000 + den / 2) / den, dispose, blend_over: blend == 1, data: Vec::new() })
}

/// The APNG compositor, one frame per [`ApngStepper::step`] over a [`Parsed`] file: ONE canvas, plus
/// — only while a dispose-PREVIOUS frame is up — what was under it (FACETANIM: at most one
/// extra canvas-sized buffer; PIXELSIZE SR10623: the frame's rectangle, so a dot costs a dot).
pub struct ApngStepper {
    plays: u32,
    pub(crate) canvas: Vec<u8>,
    /// What was under the previous frame's rectangle (for dispose PREVIOUS), and that frame.
    saved: Option<Vec<u8>>,
    prev: Option<(usize, usize, usize, usize, u8)>,
    next: usize,
    done: bool,
}

impl ApngStepper {
    /// `None` for a file without a usable `acTL` (a still).
    pub fn new(p: &Parsed, budget: &Budget) -> Result<Option<Self>, Error> {
        let Some(plays) = p.actl else { return Ok(None) };
        let len = p.h.width * p.h.height * 4;
        let canvas = budget.zeroed(len)?;
        Ok(Some(ApngStepper { plays, canvas, saved: None, prev: None, next: 0, done: false }))
    }

    /// Frames the fcTL table lists (an upper bound: a frame that fails to inflate ends the animation).
    pub fn listed(p: &Parsed) -> usize {
        p.afr.len()
    }

    pub fn loop_count(&self) -> Option<u16> {
        crate::loop_from_plays(self.plays)
    }

    /// A dispose-PREVIOUS frame is up: what was under it is held.
    pub fn holds_saved(&self) -> bool {
        self.saved.is_some()
    }

    /// Back to before frame 0.
    pub fn reset(&mut self, budget: &Budget) {
        self.canvas.fill(0);
        budget.free(self.saved.take().unwrap_or_default());
        self.prev = None;
        self.next = 0;
        self.done = false;
    }

    /// Composite the next frame; its delay, or `None` at the end. `None` on the FIRST call = no usable
    /// frame: show the default image ([`Parsed::still`]).
    pub fn step(&mut self, p: &Parsed, b: &[u8], budget: &Budget) -> Option<Result<u32, Error>> {
        if self.done || self.next >= p.afr.len() {
            return None;
        }
        let r = self.step_inner(p, b, budget);
        if !matches!(r, Some(Ok(_))) {
            self.done = true;
        }
        r
    }

    fn step_inner(&mut self, p: &Parsed, b: &[u8], budget: &Budget) -> Option<Result<u32, Error>> {
        let (h, cw) = (&p.h, p.h.width);
        let i = self.next;
        let first = i == 0;
        let fr = &p.afr[i];
        let sub = Header { width: fr.w, height: fr.h, ..h.clone() };
        let default = first && p.default_is_frame;
        let px = if default { p.pixels(&sub, p.idat(b), p.idat_len, budget) } else { p.pixels(&sub, crate::SliceSource::new(&fr.data), fr.data.len(), budget) };
        let px = match px {
            Ok(px) => px,
            // PIXELSIZE (SR10620): past the budget the animation is refused, not shown in part.
            Err(e) if default || matches!(e, Error::TooLarge | Error::OverBudget(_) | Error::OutOfMemory) => return Some(Err(e)),
            // A broken first fdAT frame: no usable frame (the default image shows).
            Err(_) => return None,
        };
        // The previous frame's disposal brings the canvas to this frame's starting state.
        if let Some((x, y, w, ht, dispose)) = self.prev {
            match dispose {
                1 => crate::webp::clear_rect(&mut self.canvas, cw, x, y, w, ht),
                2 => {
                    if let Some(s) = self.saved.take() {
                        crate::rect::put(&mut self.canvas, cw, (x, y, w, ht), &s);
                        budget.free(s);
                    }
                }
                _ => {}
            }
        }
        // Dispose PREVIOUS on the first frame acts as BACKGROUND (the canvas before it is clear).
        let dispose = if first && fr.dispose == 2 { 1 } else { fr.dispose };
        // What the drawing costs: the rectangle, the one disposed before it and the one saved.
        let area = (fr.w * fr.h) as u64 * 2 + self.prev.map_or(0, |p| p.2 * p.3) as u64;
        if let Err(e) = budget.spend(area * cost::PLAIN) {
            return Some(Err(e.into()));
        }
        if dispose == 2 {
            match crate::rect::copy(&self.canvas, cw, (fr.x, fr.y, fr.w, fr.h), budget) {
                Ok(s) => self.saved = Some(s),
                Err(e) => return Some(Err(e)),
            }
        }
        let canvas = &mut self.canvas;
        for row in 0..fr.h {
            for col in 0..fr.w {
                let s = (row * fr.w + col) * 4;
                let d = ((fr.y + row) * cw + fr.x + col) * 4;
                let src = [px[s], px[s + 1], px[s + 2], px[s + 3]];
                let out = if !fr.blend_over || src[3] == 255 || canvas[d + 3] == 0 {
                    src
                } else if src[3] == 0 {
                    [canvas[d], canvas[d + 1], canvas[d + 2], canvas[d + 3]]
                } else {
                    if let Err(e) = budget.spend(cost::BLEND_F32) {
                        return Some(Err(e.into()));
                    }
                    crate::blend_srcover_f32(src, [canvas[d], canvas[d + 1], canvas[d + 2], canvas[d + 3]])
                };
                canvas[d..d + 4].copy_from_slice(&out);
            }
        }
        budget.free(px);
        self.prev = Some((fr.x, fr.y, fr.w, fr.h, dispose));
        self.next += 1;
        Some(Ok(fr.delay_ms))
    }
}

/// Pixel dimensions of one Adam7 pass (§8.2).
fn pass_dims(w: usize, h: usize, x0: usize, y0: usize, dx: usize, dy: usize) -> (usize, usize) {
    let pw = if w > x0 { (w - x0).div_ceil(dx) } else { 0 };
    let ph = if h > y0 { (h - y0).div_ceil(dy) } else { 0 };
    (pw, ph)
}

/// The Paeth predictor (§9.4), exactly as the spec writes it — the tie order is part of the format.
#[inline]
fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let p = a as i16 + b as i16 - c as i16;
    let pa = (p - a as i16).abs();
    let pb = (p - b as i16).abs();
    let pc = (p - c as i16).abs();
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

/// 16 → 8 bits, correctly rounded (`round(v * 255 / 65535)`).
#[inline]
fn s16(v: u16) -> u8 {
    ((v as u32 + 128) / 257) as u8
}

/// Convert one unfiltered scanline of `w` pixels to RGBA8.
fn expand_row(h: &Header, pal: &[[u8; 4]], trns: &Trns, line: &[u8], w: usize, out: &mut [u8]) {
    let d = h.depth as usize;
    // The `i`-th sample of the line at the image's bit depth (packed MSB-first, §7.2).
    let sample = |i: usize| -> u16 {
        match d {
            16 => u16::from_be_bytes([line[i * 2], line[i * 2 + 1]]),
            8 => line[i] as u16,
            _ => {
                let bit = i * d;
                let byte = line[bit / 8];
                let shift = 8 - d - (bit % 8);
                ((byte >> shift) as u16) & ((1u16 << d) - 1)
            }
        }
    };
    let to8 = |v: u16| -> u8 {
        match d {
            16 => s16(v),
            8 => v as u8,
            _ => (v as u32 * 255 / ((1u32 << d) - 1)) as u8,
        }
    };
    for x in 0..w {
        let o = &mut out[x * 4..x * 4 + 4];
        match h.ctype {
            0 => {
                let v = sample(x);
                let g = to8(v);
                let a = match trns {
                    Trns::Gray(t) if *t == v => 0,
                    _ => 255,
                };
                o.copy_from_slice(&[g, g, g, a]);
            }
            2 => {
                let (r, g, b) = (sample(x * 3), sample(x * 3 + 1), sample(x * 3 + 2));
                let a = match trns {
                    Trns::Rgb(tr, tg, tb) if (*tr, *tg, *tb) == (r, g, b) => 0,
                    _ => 255,
                };
                o.copy_from_slice(&[to8(r), to8(g), to8(b), a]);
            }
            3 => {
                let i = sample(x) as usize;
                // An index past the palette is an error per §11.2.3; render it opaque black as
                // libpng's "benign" mode does rather than refusing the whole image.
                o.copy_from_slice(&pal.get(i).copied().unwrap_or([0, 0, 0, 255]));
            }
            4 => {
                let g = to8(sample(x * 2));
                o.copy_from_slice(&[g, g, g, to8(sample(x * 2 + 1))]);
            }
            _ => {
                for c in 0..4 {
                    o[c] = to8(sample(x * 4 + c));
                }
            }
        }
    }
}

/// PIXEL-UNFILTER (LEDGER SR316): reverse the PNG per-scanline filters in place (§9.2–9.4), Header-free.
/// `data` is lines of `stride` bytes (`1 + ` the row's bytes), each starting with its filter-type byte; `bpp` is the
/// filter's bytes per complete pixel (at least 1). The first line's "previous line" is all zeros. The LAST line may be
/// short (a filter byte and fewer bytes: a PDF predictor stream that stops mid-row); its "previous line" is the full
/// line before it. An unknown filter type is `Error::Malformed("png filter type")`. pixel_core's own decoder passes
/// exactly `rows * stride` bytes; pdf_core's PNG predictor (§7.4.4.4, 10-15) runs on this fn.
pub fn unfilter_rows(bpp: usize, stride: usize, data: &mut [u8]) -> Result<(), Error> {
    if stride == 0 {
        return Ok(());
    }
    let mut start = 0usize;
    while start < data.len() {
        let end = (start + stride).min(data.len());
        let (before, rest) = data.split_at_mut(start);
        let prev: &[u8] = if start == 0 { &[] } else { &before[start - stride + 1..] };
        let cur = &mut rest[..end - start];
        let ft = cur[0];
        let line = &mut cur[1..];
        let rb = line.len();
        let up = |i: usize| -> u8 { if prev.is_empty() { 0 } else { prev[i] } };
        match ft {
            0 => {}
            1 => {
                for i in bpp..rb {
                    line[i] = line[i].wrapping_add(line[i - bpp]);
                }
            }
            2 => {
                if !prev.is_empty() {
                    for i in 0..rb {
                        line[i] = line[i].wrapping_add(prev[i]);
                    }
                }
            }
            3 => {
                for i in 0..rb {
                    let a = if i >= bpp { line[i - bpp] as u16 } else { 0 };
                    let b = up(i) as u16;
                    line[i] = line[i].wrapping_add(((a + b) >> 1) as u8);
                }
            }
            4 => {
                for i in 0..rb {
                    let a = if i >= bpp { line[i - bpp] } else { 0 };
                    let b = up(i);
                    let c = if i >= bpp { up(i - bpp) } else { 0 };
                    line[i] = line[i].wrapping_add(paeth(a, b, c));
                }
            }
            _ => return Err(Error::Malformed("png filter type")),
        }
        start = end;
    }
    Ok(())
}

/// PDFICC (SR358): an `iCCP` (§11.3.2.4: profile name, NUL, compression method 0, a zlib stream) inflated into `icc`
/// (the first one wins; a broken one is dropped, as any ancillary chunk error), or a `cICP` noted: cICP outranks iCCP
/// (§11.3.2.6's precedence), so a file carrying one surfaces no profile.
fn icc_chunk(icc: &mut Option<Vec<u8>>, cicp: &mut bool, kind: &[u8], data: &[u8], spare: &mut usize, budget: &Budget) -> Result<(), Error> {
    if kind == b"cICP" {
        *cicp = true;
        return Ok(());
    }
    if icc.is_none() && spend(spare, INFLATER) {
        *icc = iccp_within(data, budget)?;
        spend(spare, icc.as_ref().map_or(ICCP_MAX, |i| i.len()));
    }
    Ok(())
}

/// KERNEL-PNG-ICC (rmbp-ledger B974): the profile an `iCCP` chunk's DATA carries — profile name (at most 79 bytes),
/// NUL, compression method 0, a zlib stream inflated through the one inflater under `ICCP_MAX` — or None (a broken
/// chunk is dropped). `icc_chunk`'s rule, public so the kernel's streaming PNG path reads iCCP by the same rule.
pub fn iccp_profile(data: &[u8]) -> Option<Vec<u8>> {
    iccp_within(data, &Budget::new(0, 2 << 20, 1 << 27)).ok().flatten()
}

/// PIXELSIZE (SR10620): [`iccp_profile`], or that `budget` has no room for it.
fn iccp_within(data: &[u8], budget: &Budget) -> Result<Option<Vec<u8>>, Error> {
    let Some(nul) = data.iter().take(80).position(|&b| b == 0) else { return Ok(None) };
    if data.get(nul + 1) != Some(&0) {
        return Ok(None);
    }
    // One more than the cap, so a profile past it is dropped whole and never surfaces cut short (PIXELSIZE SR10621).
    match crate::zlib_within(&data[nul + 2..], ICCP_MAX + 1, budget) {
        Ok(p) if p.len() <= ICCP_MAX => Ok(Some(p)),
        Ok(p) => {
            budget.free(p);
            Ok(None)
        }
        Err(e @ (Error::OverBudget(_) | Error::OutOfMemory)) => Err(e),
        Err(_) => Ok(None),
    }
}

/// The inflated iCCP cap: 1 MiB, not [`crate::ICC_MAX`], since `zlib_decompress` reserves its whole cap up front (an
/// RGB / GRAY display profile is a few KB to a few hundred KB).
const ICCP_MAX: usize = 1 << 20;

/// PIXELSIZE (SR10621): what one file's iCCP, zTXt and iTXt chunks may inflate in all, each counted with the inflater's
/// own window. A chunk that fails or passes its cap leaves the budgets above untouched, so without this every one of a
/// file's thousands would cost its whole cap again. A profile and 64 full text chunks come to half of it.
const SPARE: usize = 6 << 20;
/// The inflater's window: what starting it costs.
const INFLATER: usize = 32 << 10;

/// Take `n` from `spare`; false, and nothing left, when it is not there.
fn spend(spare: &mut usize, n: usize) -> bool {
    let had = *spare >= n;
    *spare = spare.saturating_sub(n);
    had
}

// ---- VUGPHOTOCROPMETA (SR582): the tEXt chunk (named tail block) ----

/// The most tEXt pairs one file surfaces; the rest are dropped (the file is attacker-shaped).
const TEXT_MAX_PAIRS: usize = 64;
/// The most tEXt bytes (keywords and values) one file surfaces in all; a chunk past it is dropped.
const TEXT_MAX: usize = 64 << 10;
/// What a pair takes beside its text: its key (79 characters at most, two bytes each) and its place in the list, which grows
/// by doubling.
const PAIR: u64 = 320;

/// Latin-1 as UTF-8, or `None` when the heap has no room for it.
fn latin1(b: &[u8]) -> Option<String> {
    let mut s = String::new();
    s.try_reserve_exact(b.iter().map(|&c| 1 + (c >> 7) as usize).sum()).ok()?;
    s.extend(b.iter().map(|&c| c as char));
    Some(s)
}

/// A pair of [`PAIR`]'s, unless there is no room for a part of it.
fn put_text(text: &mut Vec<(String, String)>, key: Option<String>, value: Option<String>) {
    if let (Some(k), Some(v), Ok(())) = (key, value, text.try_reserve(1)) {
        text.push((k, v));
    }
}

/// VUGPHOTOCROPMETA (SR582): a `tEXt` (PNG §11.3.3.2: a keyword of 1..=79 bytes, NUL, the value, both Latin-1) appended
/// to `text` as (keyword, value) with each byte read as its Latin-1 char; a chunk with no NUL in its first 80 bytes or an
/// empty keyword is dropped, as any ancillary chunk error, and so is one past [`TEXT_MAX_PAIRS`] / [`TEXT_MAX`].
pub(crate) fn text_chunk(text: &mut Vec<(String, String)>, data: &[u8], budget: &Budget) {
    let Some(nul) = data.iter().take(80).position(|&b| b == 0) else { return };
    if nul == 0 {
        return;
    }
    let Some(room) = text_room(text) else { return }; // VUGPHOTOCROPMETAITXT (SR614): the one budget, shared by tEXt / zTXt / iTXt / JPEG COM
    if data.len() > room || budget.take(PAIR + 2 * data.len() as u64).is_err() {
        return;
    }
    put_text(text, latin1(&data[..nul]), latin1(&data[nul + 1..]));
}

// ---- VUGPHOTOCROPMETAITXT (SR614): zTXt / iTXt (named tail block) ----

/// VUGPHOTOCROPMETAITXT (SR614): the bytes `text` may still take under [`TEXT_MAX`] (saturating: a Latin-1 value can
/// grow past it as UTF-8), or None once it holds [`TEXT_MAX_PAIRS`] pairs. [`text_chunk`] and the zTXt / iTXt readers
/// share it, so one file surfaces at most one budget whatever chunks carry its text.
fn text_room(text: &[(String, String)]) -> Option<usize> {
    if text.len() >= TEXT_MAX_PAIRS {
        return None;
    }
    let held: usize = text.iter().map(|(k, v)| k.len() + v.len()).sum();
    Some(TEXT_MAX.saturating_sub(held))
}

/// VUGPHOTOCROPMETAITXT (SR614): a zlib stream inflated through the one inflater ([`crate::zlib_decompress`]) under
/// `room` bytes, or None. `zlib_decompress` stops at its cap without an error, so the cap is `room + 1`
/// and a stream that fills it is refused: a truncated value never surfaces.
fn text_inflate(z: &[u8], room: usize, spare: &mut usize, budget: &Budget) -> Option<Vec<u8>> {
    if !spend(spare, INFLATER) {
        return None;
    }
    let out = crate::zlib_within(z, room + 1, budget).ok();
    spend(spare, out.as_ref().map_or(room, |o| o.len()));
    // A pair's strings come beside it; it is counted until the file is done.
    out.filter(|o| o.len() <= room && budget.take(PAIR + 2 * o.len() as u64).is_ok())
}

/// VUGPHOTOCROPMETAITXT (SR614): a `zTXt` (PNG §11.3.3.3: a keyword of 1..=79 bytes, NUL, compression method 0, a zlib
/// stream of Latin-1 text) appended to `text` as [`text_chunk`] appends a tEXt; dropped, as any ancillary chunk error,
/// on a missing NUL, an empty keyword, a method other than 0, a broken stream or one past the budget.
fn ztxt_chunk(text: &mut Vec<(String, String)>, data: &[u8], spare: &mut usize, budget: &Budget) {
    let Some(nul) = data.iter().take(80).position(|&b| b == 0) else { return };
    if nul == 0 || data.get(nul + 1) != Some(&0) {
        return;
    }
    let Some(room) = text_room(text) else { return };
    let Some(v) = text_inflate(&data[nul + 2..], room.saturating_sub(nul), spare, budget) else { return };
    put_text(text, latin1(&data[..nul]), latin1(&v));
}

/// VUGPHOTOCROPMETAITXT (SR614): an `iTXt` (PNG §11.3.3.4: a keyword of 1..=79 bytes, NUL, the compression flag 0|1, the
/// compression method 0, a language tag, NUL, a translated keyword, NUL, the UTF-8 text, zlib-compressed when the flag
/// is 1 through the same [`text_inflate`]) appended to `text` as (keyword read as Latin-1, the text); the language tag
/// and the translated keyword are not surfaced. Dropped on any malformed field, a text that is not UTF-8, or one past
/// the budget.
fn itxt_chunk(text: &mut Vec<(String, String)>, data: &[u8], spare: &mut usize, budget: &Budget) {
    let Some(nul) = data.iter().take(80).position(|&b| b == 0) else { return };
    if nul == 0 || data.len() < nul + 3 {
        return;
    }
    let (flag, method) = (data[nul + 1], data[nul + 2]);
    if flag > 1 || method != 0 {
        return;
    }
    let rest = &data[nul + 3..];
    let Some(lang) = rest.iter().position(|&b| b == 0) else { return };
    let rest = &rest[lang + 1..];
    let Some(tkey) = rest.iter().position(|&b| b == 0) else { return };
    let body = &rest[tkey + 1..];
    let Some(room) = text_room(text) else { return };
    let room = room.saturating_sub(nul);
    let raw = if flag == 1 {
        match text_inflate(body, room, spare, budget) {
            Some(v) => v,
            None => return,
        }
    } else {
        if body.len() > room || budget.take(PAIR).is_err() {
            return;
        }
        let Ok(v) = budget.copied(body) else { return };
        v
    };
    put_text(text, latin1(&data[..nul]), String::from_utf8(raw).ok());
}

// ---- VUGPHOTOCROPMETAXMP (SR631): the XMP packet of a JPEG APP1 / WebP `XMP ` chunk (named tail block) ----

/// VUGPHOTOCROPMETAXMP (SR631): the key an XMP packet carries in `Image.text` — PNG's own iTXt keyword for XMP (XMP
/// Part 3 §1.1.4), which [`itxt_chunk`] already surfaces; a JPEG APP1 or WebP `XMP ` packet takes the same key, so one
/// reader (photo_core's) serves the three formats.
pub const XMP_KEY: &str = "XML:com.adobe.xmp";

/// VUGPHOTOCROPMETAXMP (SR631): the JPEG APP1 XMP signature (XMP Part 3 §1.1.3): the namespace URI and a NUL, then the
/// packet. An Exif APP1 or an extended-XMP APP1 (`http://ns.adobe.com/xmp/extension/`) does not carry it.
const XMP_APP1: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";

/// VUGPHOTOCROPMETAXMP (SR631): an XMP packet appended to `text` as ([`XMP_KEY`], the packet's UTF-8) under the one
/// budget ([`text_room`]). `app1`: `data` is a JPEG APP1 segment, read only when it opens with [`XMP_APP1`]; else
/// `data` is the packet itself (WebP's `XMP ` chunk). Dropped, as any ancillary chunk error, when not UTF-8 or past
/// the budget.
pub(crate) fn xmp_packet(text: &mut Vec<(String, String)>, data: &[u8], app1: bool, budget: &Budget) {
    let packet = if app1 {
        match data.strip_prefix(XMP_APP1) {
            Some(p) => p,
            None => return,
        }
    } else {
        data
    };
    let Some(room) = text_room(text) else { return };
    if XMP_KEY.len() + packet.len() > room || budget.take(PAIR + packet.len() as u64).is_err() {
        return;
    }
    let Ok(s) = core::str::from_utf8(packet) else { return };
    let own = |s: &str| {
        let mut o = String::new();
        o.try_reserve_exact(s.len()).ok()?;
        o.push_str(s);
        Some(o)
    };
    put_text(text, own(XMP_KEY), own(s));
}
