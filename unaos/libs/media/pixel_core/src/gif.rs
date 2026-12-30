// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! GIF decoder — "Graphics Interchange Format, Version 89a" (CompuServe, 1990); 87a files decode too.
//!
//! Covered: Header + Logical Screen Descriptor (§17–18); Global and Local Color Tables (§19, §21);
//! Image Descriptor (§20) with interlaced row order (Appendix E); Table-Based Image Data — variable-
//! length-code LZW with Clear and End-of-Information codes, code size growth to 12 bits and the
//! deferred clear at a full table (§22, Appendix F); Graphic Control Extension (§23): disposal methods
//! 0–3, transparency index, delay time; the NETSCAPE2.0 / ANIMEXTS1.0 Application Extension loop count;
//! Comment / Plain Text / unknown extensions skipped (Plain Text is not rendered, as no browser does).
//!
//! Composition follows the browsers, not the 1990 text where they differ: the canvas starts fully
//! TRANSPARENT (the Background Color Index is ignored, as Chromium and Firefox ignore it), and
//! disposal 2 restores the frame rectangle to transparent. Each [`crate::Frame`] is the whole canvas
//! as it looks while that frame is displayed. A frame whose LZW data ends early keeps the pixels it
//! did deliver (browsers show partial frames); a file with no image at all is refused.

use alloc::vec::Vec;

use crate::reduce::{Reduced, Reducer, each_denom};
use crate::{Budget, Error, Frame, Image, cost, le16};

/// Decode a GIF to RGBA8 (first frame) plus every composited frame when animated. Built on
/// [`Stepper`]: the very compositor [`crate::Animation`] streams one frame at a time.
/// PIXELSIZE (SR10620): the frames are counted, and every canvas they will need is held to `budget`, before the first.
pub fn decode(b: &[u8], budget: &Budget) -> Result<Image, Error> {
    let (n, _, area, first) = survey(b);
    let mut s = Stepper::new(b, budget)?;
    // A zero logical screen takes the first frame's extent.
    let (w, h) = if s.cw == 0 || s.ch == 0 { first } else { (s.cw, s.ch) };
    let canvas = budget.canvas(w.max(1), h.max(1), n)? as u64;
    // Every frame, and the first again as the still. (Each frame's own area is charged as it is drawn.)
    budget.makes(area)?;
    budget.fits(canvas * (n as u64 + 1))?;
    let mut frames: Vec<Frame> = budget.empty(n)?;
    while let Some(r) = s.step(b, budget) {
        let delay_ms = r?;
        budget.work(&[(canvas / 4, cost::PLAIN)])?;
        frames.push(Frame { delay_ms, rgba: budget.copied(&s.canvas)? });
    }
    let Some(first) = frames.first() else {
        return Err(Error::Malformed("gif without an image"));
    };
    let rgba = budget.copied(&first.rgba)?;
    let mut img = Image::still(s.cw, s.ch, rgba);
    if frames.len() > 1 {
        img.frames = Some(frames);
        img.loop_count = s.loop_count;
    }
    Ok(img)
}

/// PIXELSIZE (SR10620): the first frame at `1/k` ([`crate::reduce`]), a byte a pixel of the frame held and no canvas.
pub(crate) fn decode_reduced(b: &[u8], show: (u32, u32), budget: &Budget) -> Result<Reduced, Error> {
    let (mut w, mut h, gct, mut p) = header(b)?;
    let mut transparent = None;
    let (fx, fy, fw, fh, ip, lct, min_code, data) = loop {
        match next_event(b, &mut p)? {
            Event::End => return Err(Error::Malformed("gif without an image")),
            Event::Loop(_) => {}
            Event::Gce(_, t, _) => transparent = t,
            Event::Image { fx, fy, fw, fh, ip, lct, min_code, data } => break (fx, fy, fw, fh, ip, lct, min_code, data),
        }
    };
    if w == 0 || h == 0 {
        (w, h) = ((fx + fw) as u32, (fy + fh) as u32);
    }
    crate::sides(w, h)?;
    if !(1..=11).contains(&min_code) {
        return Err(Error::Malformed("gif LZW minimum code size"));
    }
    let interlaced = ip & 0x40 != 0;
    let held = skip_sub_blocks(b, data) - data;
    let n = (fw * shown_rows(fh, interlaced, (h as usize).saturating_sub(fy))).min(lzw_most(held, min_code as u32));
    budget.work(&[(held as u64, cost::GIF_IN), (n as u64, cost::GIF_PIXEL)])?;
    let mut table = budget.filled(4096, Entry::default())?;
    let mut code = budget.empty(held)?;
    sub_blocks(b, data, &mut code)?;
    let mut idx = budget.zeroed(n)?;
    let got = lzw(&code, min_code as u32, &mut idx, &mut table);
    budget.free(code);
    budget.free(table);
    // Which stored row each row of the frame is, where the rows are not in order.
    let mut from = budget.filled(if interlaced { fh } else { 0 }, 0u32)?;
    if interlaced {
        (0..fh).for_each(|i| from[stored_row(fh, true, i)] = i as u32);
    }
    let mut line = budget.zeroed(w as usize * 4)?;
    let made = each_denom(w, h, show, budget, |k| {
        budget.work(&[(w as u64 * h as u64, 2 * cost::PLAIN)])?;
        let mut out = Reducer::new(w as usize, h as usize, 1, k, budget)?;
        for y in 0..h as usize {
            budget.go_on()?;
            line.fill(0);
            if y >= fy && y < fy + fh {
                let i = from.get(y - fy).map_or(y - fy, |&i| i as usize);
                let row = idx[..got].get(i * fw..).unwrap_or(&[]);
                for (o, &ci) in line.chunks_exact_mut(4).skip(fx).zip(row.iter().take(fw)) {
                    if Some(ci) != transparent {
                        let c = colour(b, lct, &gct, ci as usize);
                        o.copy_from_slice(&[c[0], c[1], c[2], 255]);
                    }
                }
            }
            out.row(&line);
        }
        Ok(Some(out.done(budget)))
    })?;
    budget.free(idx);
    budget.free(line);
    budget.free(from);
    Ok(Reduced::of(made, (w, h), None, 1))
}

/// Colour `i` of an image's own table, or of the file's; black past the end.
fn colour(b: &[u8], lct: Option<(usize, usize)>, gct: &[[u8; 3]], i: usize) -> [u8; 3] {
    match lct {
        Some((at, n)) if i < n => [b[at + 3 * i], b[at + 3 * i + 1], b[at + 3 * i + 2]],
        Some(_) => [0, 0, 0],
        None => gct.get(i).copied().unwrap_or([0, 0, 0]),
    }
}

/// The block walk both the compositor and [`scan`] use: one event per Extension or Image Descriptor.
enum Event {
    /// Graphic Control Extension: (disposal, transparent index, delay in ms).
    Gce(u8, Option<u8>, u32),
    /// NETSCAPE2.0 / ANIMEXTS1.0 loop count.
    Loop(u16),
    /// An Image Descriptor: rectangle, packed byte, local colour table position (start, entries),
    /// LZW minimum code size, and the position of its first data sub-block.
    Image { fx: usize, fy: usize, fw: usize, fh: usize, ip: u8, lct: Option<(usize, usize)>, min_code: u8, data: usize },
    /// Trailer, garbage after the last frame, or the end of the bytes.
    End,
}

/// Header + Logical Screen Descriptor + Global Color Table: (width, height, gct, first block position).
fn header(b: &[u8]) -> Result<(u32, u32, Vec<[u8; 3]>, usize), Error> {
    if b.len() < 13 || !(b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a")) {
        return Err(Error::Malformed("gif header"));
    }
    let (w, h) = (le16(b, 6) as u32, le16(b, 8) as u32);
    let packed = b[10];
    let mut p = 13usize;
    let mut gct: Vec<[u8; 3]> = Vec::new();
    if packed & 0x80 != 0 {
        let n = 2usize << (packed & 7);
        if p + 3 * n > b.len() {
            return Err(Error::Truncated);
        }
        gct = b[p..p + 3 * n].chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
        p += 3 * n;
    }
    Ok((w, h, gct, p))
}

/// The next event at `*p`, advancing `*p` past it (an image's data sub-blocks included).
fn next_event(b: &[u8], p: &mut usize) -> Result<Event, Error> {
    while *p < b.len() {
        match b[*p] {
            0x3B => return Ok(Event::End),
            0x21 => {
                let label = *b.get(*p + 1).ok_or(Error::Truncated)?;
                *p += 2;
                let (blocks, len) = ext_head(b, *p);
                let blocks = &blocks[..len];
                *p = skip_sub_blocks(b, *p);
                match label {
                    0xF9 if blocks.len() >= 4 => {
                        let transparent = if blocks[0] & 1 != 0 { Some(blocks[3]) } else { None };
                        return Ok(Event::Gce((blocks[0] >> 2) & 7, transparent, le16(blocks, 1) as u32 * 10));
                    }
                    0xFF => {
                        // Application identifier (8) + auth code (3), then the first data sub-block.
                        if blocks.len() >= 14
                            && (blocks.starts_with(b"NETSCAPE2.0") || blocks.starts_with(b"ANIMEXTS1.0"))
                            && blocks[11] == 1
                        {
                            return Ok(Event::Loop(le16(blocks, 12)));
                        }
                    }
                    _ => {}
                }
            }
            0x2C => {
                if *p + 10 > b.len() {
                    return Err(Error::Truncated);
                }
                let (fx, fy) = (le16(b, *p + 1) as usize, le16(b, *p + 3) as usize);
                let (fw, fh) = (le16(b, *p + 5) as usize, le16(b, *p + 7) as usize);
                let ip = b[*p + 9];
                *p += 10;
                let mut lct = None;
                if ip & 0x80 != 0 {
                    let n = 2usize << (ip & 7);
                    if *p + 3 * n > b.len() {
                        return Err(Error::Truncated);
                    }
                    lct = Some((*p, n));
                    *p += 3 * n;
                }
                let min_code = *b.get(*p).ok_or(Error::Truncated)?;
                *p += 1;
                let data = *p;
                *p = skip_sub_blocks(b, *p);
                return Ok(Event::Image { fx, fy, fw, fh, ip, lct, min_code, data });
            }
            0x00 => *p += 1, // stray block terminator; tolerated
            _ => return Ok(Event::End), // garbage after the last frame: stop as browsers do
        }
    }
    Ok(Event::End)
}

/// Count the frames and read the loop count without decoding a pixel (FACETANIM: the viewer's
/// `frame i/n` and its loop policy before the first frame is shown). A structural error ends the
/// count at the frames before it (the compositor then reports the error at that frame).
pub fn scan(b: &[u8]) -> (usize, Option<u16>) {
    let (n, lp, ..) = survey(b);
    (n, lp)
}

/// [`scan`], the pixels its image descriptors claim in all, and the first one's right and bottom edges.
fn survey(b: &[u8]) -> (usize, Option<u16>, u64, (u32, u32)) {
    let Ok((_, _, _, mut p)) = header(b) else { return (0, None, 0, (0, 0)) };
    let (mut n, mut lp, mut area, mut first) = (0usize, None, 0u64, (0, 0));
    loop {
        match next_event(b, &mut p) {
            Ok(Event::Image { fx, fy, fw, fh, .. }) => {
                if n == 0 {
                    first = ((fx + fw) as u32, (fy + fh) as u32);
                }
                n += 1;
                area = area.saturating_add(fw as u64 * fh as u64);
            }
            Ok(Event::Loop(c)) => lp = Some(c),
            Ok(Event::Gce(..)) => {}
            Ok(Event::End) | Err(_) => return (n, lp, area, first),
        }
    }
}

/// The GIF compositor, one frame per [`Stepper::step`]: the canvas plus, only while a frame with
/// disposal 3 is up, what was under it (FACETANIM: at most one extra canvas-sized buffer; PIXELSIZE SR10623: the part of
/// the canvas the frame covers, so a file of dots costs its dots).
/// The file's bytes are passed to every call (the stepper borrows nothing, so an owner can hold both).
pub struct Stepper {
    gct: Vec<[u8; 3]>,
    start: usize,
    p: usize,
    pub(crate) cw: u32,
    pub(crate) ch: u32,
    pub(crate) canvas: Vec<u8>,
    /// The disposal the frame on the canvas asks for: its method, the part of the canvas it covers, what was there.
    pending: Option<(u8, usize, usize, usize, usize, Option<Vec<u8>>)>,
    pub(crate) loop_count: Option<u16>,
    first: bool,
    done: bool,
    /// The LZW string table, 24 KiB: on the heap and kept, not on the caller's stack at every frame (PIXELSIZE SR10620).
    table: Vec<Entry>,
}

impl Stepper {
    pub fn new(b: &[u8], budget: &Budget) -> Result<Self, Error> {
        let (w, h, gct, p) = header(b)?;
        // A zero logical screen is legal-but-useless; browsers size it from the first frame.
        let len = budget.canvas(w.max(1), h.max(1), 1)?;
        let canvas = budget.zeroed(len)?;
        Ok(Stepper { table: budget.filled(4096, Entry::default())?, gct, start: p, p, cw: w, ch: h, canvas, pending: None, loop_count: None, first: true, done: false })
    }

    /// A disposal-3 frame is up: what was under it is held.
    pub fn holds_saved(&self) -> bool {
        matches!(self.pending, Some((_, _, _, _, _, Some(_))))
    }

    /// Back to before frame 0 (the canvas is cleared, nothing is re-read but the bytes).
    pub fn reset(&mut self, budget: &Budget) {
        // A canvas sized from the first frame (zero logical screen) keeps that size.
        self.canvas.fill(0);
        self.p = self.start;
        if let Some((.., Some(s))) = self.pending.take() {
            budget.free(s);
        }
        self.first = true;
        self.done = false;
    }

    /// Composite the next frame onto the canvas and return its delay; `None` at the end.
    pub fn step(&mut self, b: &[u8], budget: &Budget) -> Option<Result<u32, Error>> {
        if self.done {
            return None;
        }
        let r = self.step_inner(b, budget);
        if !matches!(r, Some(Ok(_))) {
            self.done = true;
        }
        r
    }

    fn step_inner(&mut self, b: &[u8], budget: &Budget) -> Option<Result<u32, Error>> {
        // Apply the previous frame's disposal before this one is drawn (§23.c.iv).
        if let Some((disposal, fx, fy, fw, fh, saved)) = self.pending.take() {
            let cw = self.cw as usize;
            match disposal {
                2 => crate::webp::clear_rect(&mut self.canvas, cw, fx, fy, fw, fh),
                3 => {
                    if let Some(s) = saved {
                        crate::rect::put(&mut self.canvas, cw, (fx, fy, fw, fh), &s);
                        budget.free(s);
                    }
                }
                _ => {}
            }
        }
        // Pending Graphic Control Extension state.
        let (mut disposal, mut transparent, mut delay) = (0u8, None, 0u32);
        loop {
            let ev = match next_event(b, &mut self.p) {
                Ok(ev) => ev,
                Err(e) => return Some(Err(e)),
            };
            match ev {
                Event::End => return None,
                Event::Loop(c) => self.loop_count = Some(c),
                Event::Gce(d, t, ms) => (disposal, transparent, delay) = (d, t, ms),
                Event::Image { fx, fy, fw, fh, ip, lct, min_code, data } => {
                    return Some(self.draw(b, fx, fy, fw, fh, ip, lct, min_code, data, disposal, transparent, budget).map(|_| delay));
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw(
        &mut self,
        b: &[u8],
        fx: usize,
        fy: usize,
        fw: usize,
        fh: usize,
        ip: u8,
        lct: Option<(usize, usize)>,
        min_code: u8,
        data_at: usize,
        disposal: u8,
        transparent: Option<u8>,
        budget: &Budget,
    ) -> Result<(), Error> {
        if self.first && (self.cw == 0 || self.ch == 0) {
            self.cw = (fx + fw) as u32;
            self.ch = (fy + fh) as u32;
            let len = budget.canvas(self.cw, self.ch, 1)?;
            budget.free(core::mem::take(&mut self.canvas));
            self.canvas = budget.zeroed(len)?;
        }
        if !(1..=11).contains(&min_code) {
            return Err(Error::Malformed("gif LZW minimum code size"));
        }
        if (fw as u64) * (fh as u64) > crate::MAX_PIXELS {
            return Err(Error::TooLarge);
        }
        // PIXELSIZE (SR10620): only the stored rows up to the last one the canvas shows, and of those only what the data can
        // hold, are decoded: a frame of 15 bytes that claims 65535 x 1024 costs its 15 bytes.
        let (cw, ch) = (self.cw as usize, self.ch as usize);
        let interlaced = ip & 0x40 != 0;
        let shown = shown_rows(fh, interlaced, ch.saturating_sub(fy));
        let held = skip_sub_blocks(b, data_at) - data_at;
        let n = (fw * shown).min(lzw_most(held, min_code as u32));
        // What it covers of the canvas, which its disposal clears or saves and puts back.
        let (ux, uy) = (fx.min(cw), fy.min(ch));
        let (uw, uh) = (fw.min(cw - ux), fh.min(ch - uy));
        budget.work(&[(held as u64, cost::GIF_IN), (n as u64, cost::GIF_PIXEL), ((uw * uh) as u64, if disposal > 1 { 2 * cost::PLAIN } else { 0 })])?;
        let mut data = budget.empty(held)?;
        sub_blocks(b, data_at, &mut data)?;
        let mut idx = budget.zeroed(n)?;
        let got = lzw(&data, min_code as u32, &mut idx, &mut self.table);
        budget.free(data);
        // Disposal 3 needs the canvas as it was before this frame.
        let saved = if disposal == 3 {
            Some(crate::rect::copy(&self.canvas, cw, (ux, uy, uw, uh), budget)?)
        } else {
            None
        };
        // Short LZW data: the rows that came are drawn, the rest of the frame is not.
        for src_row in 0..if fw == 0 { 0 } else { got.div_ceil(fw) } {
            let y = fy + stored_row(fh, interlaced, src_row);
            if y >= ch {
                continue;
            }
            for dx in 0..fw {
                let i = src_row * fw + dx;
                if i >= got {
                    break; // short LZW data: the rest of the frame is not drawn
                }
                let x = fx + dx;
                if x >= cw {
                    continue;
                }
                let ci = idx[i];
                if Some(ci) == transparent {
                    continue;
                }
                let c = colour(b, lct, &self.gct, ci as usize);
                let o = (y * cw + x) * 4;
                self.canvas[o..o + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
            }
        }
        budget.free(idx);
        self.pending = Some((disposal, ux, uy, uw, uh, saved));
        self.first = false;
        Ok(())
    }
}

/// Past a data sub-block chain without copying it (the end of the bytes ends it).
fn skip_sub_blocks(b: &[u8], mut p: usize) -> usize {
    loop {
        let Some(&n) = b.get(p) else { return p };
        p += 1;
        if n == 0 {
            return p;
        }
        p = (p + n as usize).min(b.len());
    }
}

/// Concatenate a data sub-block chain (§15) starting at `p`; returns the position after the
/// terminator. A chain cut off by the end of the file returns what it has.
fn sub_blocks(b: &[u8], mut p: usize, out: &mut Vec<u8>) -> Result<usize, Error> {
    loop {
        let Some(&n) = b.get(p) else { return Ok(p) };
        p += 1;
        if n == 0 {
            return Ok(p);
        }
        let end = (p + n as usize).min(b.len());
        out.extend_from_slice(&b[p..end]); // the caller reserved the chain's length
        p = end;
    }
}

/// The first bytes of an extension's sub-block chain, concatenated (all an extension this decoder reads needs), and how
/// many there are. The chain itself is the file's length at most and is never copied (PIXELSIZE SR10620).
fn ext_head(b: &[u8], mut p: usize) -> ([u8; 16], usize) {
    let (mut head, mut len) = ([0u8; 16], 0usize);
    while let Some(&n) = b.get(p) {
        p += 1;
        let end = (p + n as usize).min(b.len());
        let k = (end - p).min(head.len() - len);
        head[len..len + k].copy_from_slice(&b[p..p + k]);
        len += k;
        p = end;
        if n == 0 || len == head.len() {
            break;
        }
    }
    (head, len)
}

/// Appendix E's passes: (first row, step).
const PASSES: [(usize, usize); 4] = [(0, 8), (4, 8), (2, 4), (1, 2)];

/// Destination row of stored row `i` of `h` (`i < h`).
fn stored_row(h: usize, interlaced: bool, mut i: usize) -> usize {
    if interlaced {
        for (start, step) in PASSES {
            let n = h.saturating_sub(start).div_ceil(step);
            if i < n {
                return start + i * step;
            }
            i -= n;
        }
    }
    i
}

/// How many stored rows of `h` run up to the last whose destination is under `visible`.
fn shown_rows(h: usize, interlaced: bool, visible: usize) -> usize {
    if !interlaced || visible >= h {
        return h.min(visible);
    }
    let (mut before, mut last) = (0, 0);
    for (start, step) in PASSES {
        if visible > start {
            last = before + (visible - start).div_ceil(step);
        }
        before += h.saturating_sub(start).div_ceil(step);
    }
    last
}

/// The most indices `n` bytes of LZW can make: each code is at least `min + 1` bits, and the `k`-th after a Clear is a
/// string of `k` at most, 4096 with the table full.
fn lzw_most(n: usize, min: u32) -> usize {
    let codes = n.saturating_mul(8) / (min as usize + 1);
    codes.saturating_mul(codes.min(4096))
}

/// One LZW string: its prefix's code, its length, its last index and its first.
#[derive(Clone, Copy, Default)]
struct Entry {
    prefix: u16,
    length: u16,
    suffix: u8,
    first: u8,
}

/// Variable-length-code LZW (Appendix F). Writes indices into `out`; returns how many were written. `table` holds 4096;
/// only the entries under `next` are ever read, and those this call wrote.
fn lzw(data: &[u8], min: u32, out: &mut [u8], table: &mut [Entry]) -> usize {
    let clear = 1u32 << min;
    let eoi = clear + 1;
    for (i, e) in table.iter_mut().enumerate().take(clear as usize) {
        *e = Entry { prefix: 0, length: 1, suffix: i as u8, first: i as u8 };
    }
    let mut next = eoi + 1;
    let mut size = min + 1;
    let mut prev: Option<u32> = None;
    let (mut acc, mut nbits, mut pos, mut o) = (0u32, 0u32, 0usize, 0usize);
    while o < out.len() {
        while nbits < size {
            let Some(&byte) = data.get(pos) else { return o };
            acc |= (byte as u32) << nbits;
            nbits += 8;
            pos += 1;
        }
        let code = acc & ((1 << size) - 1);
        acc >>= size;
        nbits -= size;
        if code == clear {
            next = eoi + 1;
            size = min + 1;
            prev = None;
            continue;
        }
        if code == eoi {
            return o;
        }
        let Some(pc) = prev else {
            if code >= clear {
                return o; // the first code after a Clear must be a root
            }
            out[o] = code as u8;
            o += 1;
            prev = Some(code);
            continue;
        };
        // `code == next` is the KwKwK case: the string being defined right now.
        let (src, kwk) = if code < next {
            (code as usize, false)
        } else if code == next {
            (pc as usize, true)
        } else {
            return o; // a code not yet defined: corrupt
        };
        let Entry { first: fc, length: slen, .. } = table[src];
        let slen = slen as usize;
        // Write the string back to front, clipped to the frame.
        let mut c = src;
        let mut k = slen;
        while k > 0 {
            k -= 1;
            if o + k < out.len() {
                out[o + k] = table[c].suffix;
            }
            c = table[c].prefix as usize;
        }
        o = (o + slen).min(out.len());
        if kwk && o < out.len() {
            out[o] = fc;
            o += 1;
        }
        if next < 4096 {
            let Entry { first, length, .. } = table[pc as usize];
            table[next as usize] = Entry { prefix: pc as u16, length: length + 1, suffix: fc, first };
            next += 1;
            if next == (1 << size) && size < 12 {
                size += 1;
            }
        }
        prev = Some(code);
    }
    o
}
