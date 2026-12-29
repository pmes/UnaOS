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

use crate::budget::cost;
use crate::{Budget, Error, Frame, Image, be32, crc};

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
    if let Some(mut st) = ApngStepper::new(&p)? {
        let n = p.afr.len();
        budget.canvas(p.width(), p.height(), n)?;
        // Every frame, and the first again as the still, on top of what a step holds.
        budget.bytes(p.step_bytes(p.h.width, p.h.height, true) + (n as u64 + 1) * st.canvas.len() as u64 + (n * core::mem::size_of::<Frame>()) as u64)?;
        let area = p.afr.iter().fold(0u64, |s, f| s.saturating_add(raw_len(&Header { width: f.w, height: f.h, ..p.h.clone() }) as u64 + (f.w * f.h) as u64));
        budget.work(&[(bytes.len() as u64, cost::DEFLATE_IN), (area, cost::PNG_PIXEL), (n as u64 * st.canvas.len() as u64 / 4, cost::PLAIN)])?;
        let mut frames: Vec<Frame> = budget.empty(n)?;
        while let Some(r) = st.step(&p) {
            let delay_ms = r?;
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
    }
    p.still()
}

/// A parsed PNG: the IHDR, PLTE/tRNS, the IDAT stream and the APNG frame table, nothing decoded.
pub struct Parsed {
    h: Header,
    palette: Vec<[u8; 4]>,
    trns: Trns,
    idat: Vec<u8>,
    actl: Option<u32>,
    default_is_frame: bool,
    afr: Vec<ApngFrame>, icc: Option<Vec<u8>>,
    text: Vec<(String, String)>, // VUGPHOTOCROPMETA (SR582)
    /// PIXELSIZE (SR10620): the caller's budget, and what this parse holds at most (the IDAT, the frames and their data).
    budget: Budget,
    held: u64,
}

impl Parsed {
    /// The IDAT image (a still, or an APNG shown without its animation).
    pub fn still(self) -> Result<Image, Error> {
        self.budget.bytes(self.held + pixel_bytes(&self.h))?;
        let rgba = decode_pixels(&self.h, &self.palette, &self.trns, &self.idat, &self.budget)?;
        Ok(Image::still(self.h.width as u32, self.h.height as u32, rgba).with_icc(self.icc).with_text(self.text)) // VUGPHOTOCROPMETA (SR582): the tEXt pairs
    }
    /// What compositing one `w x h` frame holds: the parse, its pixels, the canvas and (when `saves`) the one before it.
    fn step_bytes(&self, w: usize, h: usize, saves: bool) -> u64 {
        let canvas = (self.h.width * self.h.height * 4) as u64;
        self.held + pixel_bytes(&Header { width: w, height: h, ..self.h.clone() }) + canvas * (1 + saves as u64)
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
}

/// Walk the chunks: everything [`decode`] needs, nothing inflated.
pub fn parse(bytes: &[u8], budget: &Budget) -> Result<Parsed, Error> {
    if bytes.len() < 8 || bytes[..8] != SIG {
        return Err(Error::Malformed("png signature"));
    }
    let mut pos = 8usize;
    let mut hdr: Option<Header> = None;
    let mut palette: Vec<[u8; 4]> = Vec::new();
    let mut trns = Trns::None;
    let mut idat: Vec<u8> = Vec::new();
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
    let (mut held, mut spare) = (0u64, SPARE); // PIXELSIZE (SR10620): the bytes kept so far; (SR10621) what the metadata may still inflate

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
                budget.canvas(width, height, 1)?;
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
                palette = data.chunks_exact(3).map(|c| [c[0], c[1], c[2], 255]).collect();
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
                    // The rest of the file holds every IDAT there will be: one allocation, never moved.
                    let rest = bytes.len() - (pos - 4 - len);
                    held += rest as u64;
                    budget.bytes(held)?;
                    idat = budget.empty(rest)?;
                }
                seen_idat = true;
                idat.extend_from_slice(data);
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
                        held += 3 * core::mem::size_of::<ApngFrame>() as u64;
                        budget.bytes(held)?;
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
                        held += 3 * len as u64;
                        budget.bytes(held)?;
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
            b"iCCP" | b"cICP" => icc_chunk(&mut icc, &mut cicp, kind, data, &mut spare),
            b"tEXt" => text_chunk(&mut text, data), b"zTXt" => ztxt_chunk(&mut text, data, &mut spare), b"iTXt" => itxt_chunk(&mut text, data, &mut spare), // VUGPHOTOCROPMETA (SR582); VUGPHOTOCROPMETAITXT (SR614): zTXt / iTXt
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

    Ok(Parsed { h, palette, trns, idat, actl, default_is_frame, afr, held: held + icc.as_ref().map_or(0, |i| i.len()) as u64, icc: if cicp { None } else { icc }, text, budget: *budget })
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

/// What [`decode_pixels`] holds at `h`'s size: the filtered stream and the RGBA made from it, and one row.
fn pixel_bytes(h: &Header) -> u64 {
    (raw_len(h) + (h.width * h.height + h.width) * 4) as u64
}

/// Decode one image's zlib stream (the IDAT, or one APNG frame's fdAT data) at the size `h` states,
/// to straight RGBA8.
fn decode_pixels(h: &Header, palette: &[[u8; 4]], trns: &Trns, idat: &[u8], budget: &Budget) -> Result<Vec<u8>, Error> {
    // The exact filtered-stream size the header implies.
    let raw_len = raw_len(h);
    // PIXELSIZE (SR10621): a stream that cannot hold the picture is not worth a buffer of the picture's size.
    if raw_len > crate::inflate::most_from(idat.len()) {
        return Err(Error::Truncated);
    }
    budget.work(&[(idat.len() as u64, cost::DEFLATE_IN), (raw_len as u64, cost::DEFLATE_OUT), ((h.width * h.height) as u64, cost::PNG_PIXEL)])?;
    let mut raw = crate::zlib_within(idat, raw_len, budget)?;
    if raw.len() < raw_len {
        return Err(Error::Truncated);
    }

    let mut rgba = budget.zeroed(h.width * h.height * 4)?;
    if h.interlace {
        let mut off = 0usize;
        let mut line = budget.zeroed(h.width * 4)?;
        for &(x0, y0, dx, dy) in &ADAM7 {
            let (pw, ph) = pass_dims(h.width, h.height, x0, y0, dx, dy);
            if pw == 0 || ph == 0 {
                continue;
            }
            let n = ph * (1 + h.row_bytes(pw));
            let sub = &mut raw[off..off + n];
            off += n;
            unfilter(h, pw, ph, sub)?;
            let rb = 1 + h.row_bytes(pw);
            for py in 0..ph {
                expand_row(h, palette, trns, &sub[py * rb + 1..(py + 1) * rb], pw, &mut line);
                let y = y0 + py * dy;
                for px in 0..pw {
                    let x = x0 + px * dx;
                    let d = (y * h.width + x) * 4;
                    rgba[d..d + 4].copy_from_slice(&line[px * 4..px * 4 + 4]);
                }
            }
        }
    } else {
        unfilter(h, h.width, h.height, &mut raw)?;
        let rb = 1 + h.row_bytes(h.width);
        for y in 0..h.height {
            let out = &mut rgba[y * h.width * 4..(y + 1) * h.width * 4];
            expand_row(h, palette, trns, &raw[y * rb + 1..(y + 1) * rb], h.width, out);
        }
    }
    Ok(rgba)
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
/// — only while a dispose-PREVIOUS frame is up — the canvas from before it (FACETANIM: at most one
/// extra canvas-sized buffer).
pub struct ApngStepper {
    plays: u32,
    pub(crate) canvas: Vec<u8>,
    /// The canvas before the previous frame was drawn (for dispose PREVIOUS), and that frame.
    saved: Option<Vec<u8>>,
    prev: Option<(usize, usize, usize, usize, u8)>,
    next: usize,
    done: bool,
}

impl ApngStepper {
    /// `None` for a file without a usable `acTL` (a still).
    pub fn new(p: &Parsed) -> Result<Option<Self>, Error> {
        let Some(plays) = p.actl else { return Ok(None) };
        let len = p.h.width * p.h.height * 4;
        p.budget.bytes(p.held + len as u64)?;
        let canvas = p.budget.zeroed(len)?;
        Ok(Some(ApngStepper { plays, canvas, saved: None, prev: None, next: 0, done: false }))
    }

    /// Frames the fcTL table lists (an upper bound: a frame that fails to inflate ends the animation).
    pub fn listed(p: &Parsed) -> usize {
        p.afr.len()
    }

    pub fn loop_count(&self) -> Option<u16> {
        crate::loop_from_plays(self.plays)
    }

    /// A dispose-PREVIOUS frame is up: the canvas from before it is held.
    pub fn holds_saved(&self) -> bool {
        self.saved.is_some()
    }

    /// Back to before frame 0.
    pub fn reset(&mut self) {
        self.canvas.fill(0);
        self.saved = None;
        self.prev = None;
        self.next = 0;
        self.done = false;
    }

    /// Composite the next frame; its delay, or `None` at the end. `None` on the FIRST call = no usable
    /// frame: show the default image ([`Parsed::still`]).
    pub fn step(&mut self, p: &Parsed) -> Option<Result<u32, Error>> {
        if self.done || self.next >= p.afr.len() {
            return None;
        }
        let r = self.step_inner(p);
        if !matches!(r, Some(Ok(_))) {
            self.done = true;
        }
        r
    }

    fn step_inner(&mut self, p: &Parsed) -> Option<Result<u32, Error>> {
        let (h, cw) = (&p.h, p.h.width);
        let i = self.next;
        let first = i == 0;
        let fr = &p.afr[i];
        let sub = Header { width: fr.w, height: fr.h, ..h.clone() };
        // PIXELSIZE (SR10620): past the budget the animation is refused, not shown in part.
        if let Err(e) = p.budget.bytes(p.step_bytes(fr.w, fr.h, self.saved.is_some() || fr.dispose == 2)) {
            return Some(Err(e));
        }
        let px = if first && p.default_is_frame {
            match decode_pixels(&sub, &p.palette, &p.trns, &p.idat, &p.budget) {
                Ok(px) => px,
                Err(e) => return Some(Err(e)),
            }
        } else {
            match decode_pixels(&sub, &p.palette, &p.trns, &fr.data, &p.budget) {
                Ok(px) => px,
                Err(e @ (Error::TooLarge | Error::OutOfMemory)) => return Some(Err(e)),
                // A broken first fdAT frame: no usable frame (the default image shows).
                Err(_) => return None,
            }
        };
        // The previous frame's disposal brings the canvas to this frame's starting state.
        if let Some((x, y, w, ht, dispose)) = self.prev {
            match dispose {
                1 => crate::webp::clear_rect(&mut self.canvas, cw, x, y, w, ht),
                2 => {
                    if let Some(s) = self.saved.take() {
                        self.canvas = s;
                    }
                }
                _ => {}
            }
        }
        // Dispose PREVIOUS on the first frame acts as BACKGROUND (the canvas before it is clear).
        let dispose = if first && fr.dispose == 2 { 1 } else { fr.dispose };
        self.saved = if dispose == 2 {
            match p.budget.copied(&self.canvas) {
                Ok(s) => Some(s),
                Err(e) => return Some(Err(e)),
            }
        } else {
            None
        };
        let canvas = &mut self.canvas;
        let mut soft = p.budget.max_work / cost::BLEND_F32; // PIXELSIZE (SR10620): the translucent pixels a step may blend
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
                    if soft == 0 {
                        return Some(Err(Error::TooLarge));
                    }
                    soft -= 1;
                    crate::blend_srcover_f32(src, [canvas[d], canvas[d + 1], canvas[d + 2], canvas[d + 3]])
                };
                canvas[d..d + 4].copy_from_slice(&out);
            }
        }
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

/// Reverse the per-scanline filters in place (§9.2–9.4). `data` is `rows` lines of
/// `1 + row_bytes(w)` bytes, each starting with its filter-type byte; the first line's "previous
/// line" is all zeros.
fn unfilter(h: &Header, w: usize, rows: usize, data: &mut [u8]) -> Result<(), Error> {
    unfilter_rows(h.filter_bpp(), h.row_bytes(w) + 1, &mut data[..rows * (h.row_bytes(w) + 1)])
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
fn icc_chunk(icc: &mut Option<Vec<u8>>, cicp: &mut bool, kind: &[u8], data: &[u8], spare: &mut usize) {
    if kind == b"cICP" {
        *cicp = true;
        return;
    }
    if icc.is_some() {
        return;
    }
    if spend(spare, INFLATER) {
        *icc = iccp_profile(data);
        spend(spare, icc.as_ref().map_or(ICCP_MAX, |i| i.len()));
    }
}

/// KERNEL-PNG-ICC (rmbp-ledger B974): the profile an `iCCP` chunk's DATA carries — profile name (at most 79 bytes),
/// NUL, compression method 0, a zlib stream inflated through the one inflater under `ICCP_MAX` — or None (a broken
/// chunk is dropped). `icc_chunk`'s rule, public so the kernel's streaming PNG path reads iCCP by the same rule.
pub fn iccp_profile(data: &[u8]) -> Option<Vec<u8>> {
    let nul = data.iter().take(80).position(|&b| b == 0)?;
    if data.get(nul + 1) != Some(&0) {
        return None;
    }
    // One more than the cap, so a profile past it is dropped whole and never surfaces cut short (PIXELSIZE SR10621).
    crate::zlib_decompress(&data[nul + 2..], ICCP_MAX + 1).ok().filter(|p| p.len() <= ICCP_MAX)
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

/// VUGPHOTOCROPMETA (SR582): a `tEXt` (PNG §11.3.3.2: a keyword of 1..=79 bytes, NUL, the value, both Latin-1) appended
/// to `text` as (keyword, value) with each byte read as its Latin-1 char; a chunk with no NUL in its first 80 bytes or an
/// empty keyword is dropped, as any ancillary chunk error, and so is one past [`TEXT_MAX_PAIRS`] / [`TEXT_MAX`].
pub(crate) fn text_chunk(text: &mut Vec<(String, String)>, data: &[u8]) {
    let Some(nul) = data.iter().take(80).position(|&b| b == 0) else { return };
    if nul == 0 {
        return;
    }
    let Some(room) = text_room(text) else { return }; // VUGPHOTOCROPMETAITXT (SR614): the one budget, shared by tEXt / zTXt / iTXt / JPEG COM
    if data.len() > room {
        return;
    }
    let latin1 = |b: &[u8]| b.iter().map(|&c| c as char).collect::<String>();
    text.push((latin1(&data[..nul]), latin1(&data[nul + 1..])));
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
fn text_inflate(z: &[u8], room: usize, spare: &mut usize) -> Option<Vec<u8>> {
    if !spend(spare, INFLATER) {
        return None;
    }
    let out = crate::zlib_decompress(z, room + 1).ok();
    spend(spare, out.as_ref().map_or(room, |o| o.len()));
    let out = out?;
    if out.len() > room { None } else { Some(out) }
}

/// VUGPHOTOCROPMETAITXT (SR614): a `zTXt` (PNG §11.3.3.3: a keyword of 1..=79 bytes, NUL, compression method 0, a zlib
/// stream of Latin-1 text) appended to `text` as [`text_chunk`] appends a tEXt; dropped, as any ancillary chunk error,
/// on a missing NUL, an empty keyword, a method other than 0, a broken stream or one past the budget.
fn ztxt_chunk(text: &mut Vec<(String, String)>, data: &[u8], spare: &mut usize) {
    let Some(nul) = data.iter().take(80).position(|&b| b == 0) else { return };
    if nul == 0 || data.get(nul + 1) != Some(&0) {
        return;
    }
    let Some(room) = text_room(text) else { return };
    let Some(v) = text_inflate(&data[nul + 2..], room.saturating_sub(nul), spare) else { return };
    let latin1 = |b: &[u8]| b.iter().map(|&c| c as char).collect::<String>();
    text.push((latin1(&data[..nul]), latin1(&v)));
}

/// VUGPHOTOCROPMETAITXT (SR614): an `iTXt` (PNG §11.3.3.4: a keyword of 1..=79 bytes, NUL, the compression flag 0|1, the
/// compression method 0, a language tag, NUL, a translated keyword, NUL, the UTF-8 text, zlib-compressed when the flag
/// is 1 through the same [`text_inflate`]) appended to `text` as (keyword read as Latin-1, the text); the language tag
/// and the translated keyword are not surfaced. Dropped on any malformed field, a text that is not UTF-8, or one past
/// the budget.
fn itxt_chunk(text: &mut Vec<(String, String)>, data: &[u8], spare: &mut usize) {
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
        match text_inflate(body, room, spare) {
            Some(v) => v,
            None => return,
        }
    } else {
        if body.len() > room {
            return;
        }
        body.to_vec()
    };
    let Ok(v) = String::from_utf8(raw) else { return };
    text.push((data[..nul].iter().map(|&c| c as char).collect::<String>(), v));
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
pub(crate) fn xmp_packet(text: &mut Vec<(String, String)>, data: &[u8], app1: bool) {
    let packet = if app1 {
        match data.strip_prefix(XMP_APP1) {
            Some(p) => p,
            None => return,
        }
    } else {
        data
    };
    let Some(room) = text_room(text) else { return };
    if XMP_KEY.len() + packet.len() > room {
        return;
    }
    let Ok(s) = core::str::from_utf8(packet) else { return };
    text.push((String::from(XMP_KEY), String::from(s)));
}
