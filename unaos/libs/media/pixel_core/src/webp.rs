// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! WebP decoder — RFC 9649 ("WebP Image Format", 2024): the §2 RIFF container, LOSSY images (a VP8
//! key frame, §2.5 / RFC 6386, decoded by `vp8_core`) with or without an `ALPH` alpha chunk (§2.7:
//! raw or VP8L-compressed alpha, the four filtering methods), and LOSSLESS images (§3–§7, the VP8L
//! bitstream, decoded here).
//!
//! Lossless covers: the VP8L header (§3.2); all four transforms (§4) — predictor (all 14 modes, the
//! border rules, the rightmost-column TR rule), colour (the signed 3.5 fixed-point deltas),
//! subtract-green, colour indexing (palette delta coding and 1/2/4-bit pixel bundling); the colour
//! cache (§5.2.3, hash 0x1e35a7bd); meta prefix codes / the entropy image (§6.2.2); simple and normal
//! prefix codes with the code-length code and `max_symbol` (§6.2.1); LZ77 backward references with
//! the 120-entry distance map and the length/distance prefix coding (§5.2.2).
//!
//! Lossy: the VP8 frame decodes to I420, which converts to RGB the way libwebp presents it (BT.601
//! limited range, "fancy" 9-3-3-1 chroma upsampling; `vp8_core::yuv`). The ALPH chunk's
//! pre-processing (level reduction) bits are informational and need no decoder action.
//!
//! Animation (ANIMWEBP, §2.7.1.1 "Animation"): the `ANIM` chunk (background colour, loop count) and
//! every `ANMF` frame (offset, size, duration, blending method, disposal method; frame data = an
//! optional `ALPH` + `VP8 `, or a `VP8L`; unknown sub-chunks skipped) composited onto the canvas into
//! [`crate::Image::frames`]. Composition follows libwebp's `anim_decode.c` and Blink's
//! `WEBPImageDecoder`, which agree: the canvas starts TRANSPARENT and disposal clears to transparent
//! (the ANIM background colour is a hint the spec lets a decoder ignore, and both ignore it); a KEY
//! frame — the first, a full-canvas frame that is opaque or not blended, or one whose predecessor was
//! disposed and was itself full-canvas or a key frame — starts from a transparent canvas and is
//! copied, not blended; any other frame with the blend bit is alpha-blended over the canvas with the
//! integer non-premultiplied `src-over` both of them use ([`crate::blend_nonpremult`]) — EXCEPT inside
//! the rectangle the previous frame disposed, where both copy (their `FindBlendRangeAtRow`); a pixel
//! with alpha 255 is copied (the blend is skipped for it, which is not the same as blending it: the
//! integer formula would round 255-alpha colours down by one).
//!
//! NOT decoded: no ICC profile is applied (an ICCP chunk is surfaced as `Image::icc`).

use alloc::vec::Vec;

use vp8_core::Yuv420;

use crate::reduce::{Reduced, Reducer, Small, each_denom};
use crate::source::{Feed, Source};
use crate::{Budget, Error, Frame, Image, cost, le32};

/// Decode a WebP file: lossless (VP8L) or lossy (VP8, with optional ALPH alpha).
/// PIXELSIZE (SR10620): within `budget`, an animation's frames all counted before the first.
pub fn decode(b: &[u8], budget: &Budget) -> Result<Image, Error> {
    if b.len() < 20 || &b[0..4] != b"RIFF" || &b[8..12] != b"WEBP" {
        return Err(Error::Malformed("webp RIFF header"));
    }
    let end = (8 + le32(b, 4) as usize).min(b.len());
    let mut p = 12usize;
    let mut canvas: Option<(u32, u32)> = None;
    let mut alph: Option<&[u8]> = None; let mut icc: Option<Vec<u8>> = None;
    while p + 8 <= end {
        let fourcc = &b[p..p + 4];
        let size = le32(b, p + 4) as usize;
        let data = b.get(p + 8..p + 8 + size).ok_or(Error::Truncated)?;
        match fourcc {
            b"VP8L" => return decode_vp8l(data, None, budget).map(|i| with_xmp(i.with_icc(icc), b, p + 8 + size + (size & 1), end, budget)), // VUGPHOTOCROPMETAXMP (SR631): the walk continued past the image chunk for `XMP `
            b"VP8 " => return decode_lossy(data, alph, canvas, budget).map(|i| with_xmp(i.with_icc(icc), b, p + 8 + size + (size & 1), end, budget)), // VUGPHOTOCROPMETAXMP (SR631)
            b"VP8X" => {
                if data.len() < 10 {
                    return Err(Error::Truncated);
                }
                let w = (data[4] as u32 | (data[5] as u32) << 8 | (data[6] as u32) << 16) + 1;
                let h = (data[7] as u32 | (data[8] as u32) << 8 | (data[9] as u32) << 16) + 1;
                canvas = Some((w, h)); if data[0] & 0x20 != 0 { icc = iccp_after(b, p + 8 + size + (size & 1), end, budget)?; }
                // §2.7: the Animation flag (bit 1 of the flags byte) — the rest of the file is ANIM + ANMF.
                if data[0] & 0x02 != 0 {
                    return decode_animated(b, p + 8 + size + (size & 1), end, w, h, budget).map(|i| with_xmp(i.with_icc(icc), b, p + 8 + size + (size & 1), end, budget)); // VUGPHOTOCROPMETAXMP (SR631)
                }
            }
            b"ALPH" => alph = Some(data),
            b"ANIM" | b"ANMF" => return Err(Error::Malformed("webp ANIM/ANMF without the VP8X animation flag")),
            _ => {} // ICCP, EXIF, XMP: keep looking for the image chunk
        }
        p += 8 + size + (size & 1);
    }
    Err(Error::Malformed("webp without an image chunk"))
}

/// One `ANMF` frame's header (§2.7.1.1).
struct AnmfHeader {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
    duration: u32,
    blend: bool,
    dispose_bg: bool,
}

/// Decode an animated WebP: `p` is just past the VP8X chunk, `end` the RIFF payload end, `(cw, ch)`
/// the canvas from VP8X. Built on [`Stepper`], the compositor [`crate::Animation`] streams.
fn decode_animated(b: &[u8], p: usize, end: usize, cw: u32, ch: u32, budget: &Budget) -> Result<Image, Error> {
    let mut s = Stepper::new(b, p, end, cw, ch, budget)?;
    let n = s.list.len();
    let canvas = budget.canvas(cw, ch, n)? as u64;
    budget.fits(canvas * (n as u64 + 1))?; // every frame, and the first again as the still
    let mut frames: Vec<Frame> = budget.empty(n)?;
    while let Some(r) = s.step(b, budget) {
        let delay_ms = r?;
        budget.work(&[(canvas / 4, cost::PLAIN)])?;
        frames.push(Frame { delay_ms, rgba: budget.copied(&s.canvas)? });
    }
    let first = frames.first().ok_or(Error::Malformed("webp animation without an ANMF frame"))?;
    let mut img = Image::still(cw, ch, budget.copied(&first.rgba)?);
    if frames.len() > 1 {
        img.frames = Some(frames);
        img.loop_count = s.loop_count();
    }
    Ok(img)
}

/// Where an animated WebP starts: `Some((p, end, cw, ch))` for [`Stepper::new`] when the VP8X chunk
/// carries the Animation flag, `None` for a still (or anything [`decode`] would refuse).
pub(crate) fn animation_start(b: &[u8]) -> Option<(usize, usize, u32, u32)> {
    if b.len() < 20 || &b[0..4] != b"RIFF" || &b[8..12] != b"WEBP" {
        return None;
    }
    let end = (8 + le32(b, 4) as usize).min(b.len());
    let mut p = 12usize;
    while p + 8 <= end {
        let size = le32(b, p + 4) as usize;
        let data = b.get(p + 8..p + 8 + size)?;
        match &b[p..p + 4] {
            b"VP8L" | b"VP8 " | b"ANIM" | b"ANMF" => return None,
            b"VP8X" => {
                if data.len() < 10 || data[0] & 0x02 == 0 {
                    return None;
                }
                let w = (data[4] as u32 | (data[5] as u32) << 8 | (data[6] as u32) << 16) + 1;
                let h = (data[7] as u32 | (data[8] as u32) << 8 | (data[9] as u32) << 16) + 1;
                return Some((p + 8 + size + (size & 1), end, w, h));
            }
            _ => {}
        }
        p += 8 + size + (size & 1);
    }
    None
}

/// The animated-WebP compositor, one frame per [`Stepper::step`]: the demuxed frame list (headers +
/// the byte ranges of their bitstreams — the bytes are passed to every call), ONE canvas, and the previous frame's rectangle / disposal / key-ness.
pub struct Stepper {
    list: Vec<(AnmfHeader, core::ops::Range<usize>)>,
    loop_raw: u16,
    cw: usize,
    ch: usize,
    pub(crate) canvas: Vec<u8>,
    next: usize,
    prev: Option<(usize, bool)>,
    done: bool,
}

impl Stepper {
    pub(crate) fn new(b: &[u8], mut p: usize, end: usize, cw: u32, ch: u32, budget: &Budget) -> Result<Self, Error> {
        let len = budget.canvas(cw, ch, 1)?;
        let (cwu, chu) = (cw as usize, ch as usize);
        // Pass 1, the demuxer (libwebp `demux.c`): the chunk list. A chunk cut off by the end of the
        // file ends the list there (the partial frame is dropped, as an incremental demuxer drops it);
        // a complete frame whose rectangle leaves the canvas refuses the whole file, as libwebp's
        // `IsValidExtendedFormat` does before any frame is decoded.
        let mut loop_raw: Option<u16> = None;
        let mut list: Vec<(AnmfHeader, core::ops::Range<usize>)> = Vec::new();
        while p + 8 <= end {
            let fourcc = &b[p..p + 4];
            let size = le32(b, p + 4) as usize;
            let Some(data) = b.get(p + 8..p + 8 + size) else {
                break;
            };
            let at = p + 8;
            p += 8 + size + (size & 1);
            match fourcc {
                b"ANIM" => {
                    if data.len() < 6 {
                        return Err(Error::Truncated);
                    }
                    // Bytes 0..4: background colour (B, G, R, A) — ignored, as libwebp and Blink do.
                    loop_raw = Some(u16::from_le_bytes([data[4], data[5]]));
                }
                b"ANMF" => {
                    if loop_raw.is_none() {
                        return Err(Error::Malformed("webp ANMF before ANIM"));
                    }
                    if data.len() < 16 {
                        break;
                    }
                    let u24 = |i: usize| data[i] as u32 | (data[i + 1] as u32) << 8 | (data[i + 2] as u32) << 16;
                    let hd = AnmfHeader {
                        x: 2 * u24(0) as usize,
                        y: 2 * u24(3) as usize,
                        w: u24(6) as usize + 1,
                        h: u24(9) as usize + 1,
                        duration: u24(12),
                        blend: data[15] & 0x02 == 0,
                        dispose_bg: data[15] & 0x01 != 0,
                    };
                    if hd.x + hd.w > cwu || hd.y + hd.h > chu {
                        return Err(Error::Malformed("webp ANMF frame outside the canvas"));
                    }
                    budget.push(&mut list, (hd, at + 16..at + size))?;
                }
                _ => {} // ICCP, EXIF, XMP and unknown chunks
            }
        }
        if list.is_empty() {
            return Err(Error::Malformed("webp animation without an ANMF frame"));
        }
        let canvas = budget.zeroed(len)?;
        Ok(Stepper { list, loop_raw: loop_raw.unwrap_or(0), cw: cwu, ch: chu, canvas, next: 0, prev: None, done: false })
    }

    /// Frames the demuxer listed (an upper bound: a frame whose bitstream fails ends the animation).
    pub fn listed(&self) -> usize {
        self.list.len()
    }

    /// [`Image::loop_count`]'s meaning of the ANIM loop count.
    pub fn loop_count(&self) -> Option<u16> {
        crate::loop_from_plays(self.loop_raw as u32)
    }

    /// Back to before frame 0.
    pub fn reset(&mut self) {
        self.canvas.fill(0);
        self.next = 0;
        self.prev = None;
        self.done = false;
    }

    /// Decode and composite the next frame onto the canvas; its duration, or `None` at the end. A
    /// frame whose bitstream fails ends the animation at the frames already composited (Blink fails
    /// that frame and keeps the earlier ones); a failing FIRST frame refuses the file.
    pub fn step(&mut self, b: &[u8], budget: &Budget) -> Option<Result<u32, Error>> {
        if self.done || self.next >= self.list.len() {
            return None;
        }
        let i = self.next;
        let (cwu, chu) = (self.cw, self.ch);
        let (hd, fd) = (&self.list[i].0, &b[self.list[i].1.clone()]);
        let paid = budget.work(&[(self.canvas.len() as u64 / 4, cost::PLAIN)]); // cleared, and drawn on
        let (px, has_alpha) = match paid.map_err(Error::from).and_then(|_| decode_frame_data(fd, (hd.w as u32, hd.h as u32), budget)) {
            Ok(v) => v,
            // PIXELSIZE (SR10620): past the budget the animation is refused, not shown in part.
            Err(e @ (Error::TooLarge | Error::OverBudget(_) | Error::OutOfMemory)) => {
                self.done = true;
                return Some(Err(e));
            }
            Err(e) if i == 0 => {
                self.done = true;
                return Some(Err(e));
            }
            Err(_) => {
                self.done = true;
                return None;
            }
        };
        let full = hd.w == cwu && hd.h == chu;
        let prev = self.prev.map(|(pi, pkey)| (&self.list[pi].0, pkey));
        // Inside the rectangle the previous frame disposed, the starting pixel is transparent
        // and libwebp/Blink do NOT blend there (`FindBlendRangeAtRow`): the frame is copied.
        let disposed = match prev {
            Some((ph, _)) if ph.dispose_bg => Some((ph.x, ph.y, ph.x + ph.w, ph.y + ph.h)),
            _ => None,
        };
        let key = match prev {
            None => true,
            Some((ph, pkey)) => {
                ((!has_alpha || !hd.blend) && full) || (ph.dispose_bg && ((ph.w == cwu && ph.h == chu) || pkey))
            }
        };
        let canvas = &mut self.canvas;
        // Bring the canvas to this frame's starting state: the previous frame's disposal.
        if let Some((ph, _)) = prev {
            if ph.dispose_bg {
                clear_rect(canvas, cwu, ph.x, ph.y, ph.w, ph.h);
            }
        }
        if key {
            canvas.fill(0);
        }
        for row in 0..hd.h {
            for col in 0..hd.w {
                let s = (row * hd.w + col) * 4;
                let d = ((hd.y + row) * cwu + hd.x + col) * 4;
                let src = [px[s], px[s + 1], px[s + 2], px[s + 3]];
                let (cx, cy) = (hd.x + col, hd.y + row);
                let in_disposed = disposed.is_some_and(|(x0, y0, x1, y1)| cx >= x0 && cx < x1 && cy >= y0 && cy < y1);
                let out = if key || !hd.blend || src[3] == 255 || in_disposed {
                    src
                } else {
                    crate::blend_nonpremult(src, [canvas[d], canvas[d + 1], canvas[d + 2], canvas[d + 3]])
                };
                canvas[d..d + 4].copy_from_slice(&out);
            }
        }
        let delay = hd.duration;
        budget.free(px);
        self.prev = Some((i, key));
        self.next += 1;
        Some(Ok(delay))
    }
}

/// Zero (transparent black) the `w x h` rectangle at `(x, y)` of a `cw`-wide RGBA canvas.
pub(crate) fn clear_rect(canvas: &mut [u8], cw: usize, x: usize, y: usize, w: usize, h: usize) {
    for row in y..y + h {
        canvas[(row * cw + x) * 4..(row * cw + x + w) * 4].fill(0);
    }
}

/// One ANMF frame's Frame Data: `ALPH`? + `VP8 `, or `VP8L`, unknown sub-chunks skipped. Returns the
/// frame's straight RGBA (its bitstream's size held to `size`, the ANMF header's, before it is decoded) and whether it carries alpha (an ALPH chunk, or the VP8L header's
/// `alpha_is_used` bit — the `has_alpha` libwebp's demuxer reports and the key-frame rule reads).
fn decode_frame_data(d: &[u8], size: (u32, u32), budget: &Budget) -> Result<(Vec<u8>, bool), Error> {
    let frame = Some(size);
    let mut p = 0usize;
    let mut alph: Option<&[u8]> = None;
    while p + 8 <= d.len() {
        let fourcc = &d[p..p + 4];
        let size = le32(d, p + 4) as usize;
        let data = d.get(p + 8..p + 8 + size).ok_or(Error::Truncated)?;
        match fourcc {
            b"VP8L" => {
                let has_alpha = data.len() >= 5 && (le32(data, 1) >> 28) & 1 == 1;
                return Ok((decode_vp8l(data, frame, budget)?.rgba, has_alpha));
            }
            b"VP8 " => {
                return Ok((decode_lossy(data, alph, frame, budget)?.rgba, alph.is_some()));
            }
            b"ALPH" => alph = Some(data),
            _ => {}
        }
        p += 8 + size + (size & 1);
    }
    Err(Error::Malformed("webp ANMF without an image bitstream"))
}

/// A lossy image: the VP8 key frame, plus the ALPH plane when the extended header carried one.
fn decode_lossy(vp8: &[u8], alph: Option<&[u8]>, canvas: Option<(u32, u32)>, budget: &Budget) -> Result<Image, Error> {
    let (w, h) = lossy_size(vp8, canvas)?;
    let len = budget.canvas(w, h, 1)?;
    let yuv = planes(vp8, budget)?;
    lossy_work(&yuv, alph, budget)?;
    let mut rgba = budget.zeroed(len)?;
    paint(&yuv, 0, h as usize, &mut rgba);
    unplane(yuv, budget);
    if let Some(a) = alph {
        alpha_rows(a, w as usize, h as usize, budget, |y, row| {
            rgba[y * w as usize * 4..].chunks_exact_mut(4).zip(row).for_each(|(px, &a)| px[3] = a);
        })?;
    }
    Ok(Image::still(w, h, rgba))
}

/// The frame's size, which must be its container's.
fn lossy_size(vp8: &[u8], canvas: Option<(u32, u32)>) -> Result<(u32, u32), Error> {
    let tag = vp8_core::parse_tag(vp8).map_err(vp8_err)?;
    if !tag.key_frame {
        return Err(Error::Malformed("webp VP8 chunk is not a key frame"));
    }
    let size = (tag.width as u32, tag.height as u32);
    if canvas.is_some_and(|c| c != size) {
        return Err(Error::Malformed("webp VP8 frame size differs from its container's"));
    }
    Ok(size)
}

/// PIXELSIZE (SR10620): the ONE call of vp8_core's decoder: the frame's I420 planes, counted by `budget` until [`unplane`].
/// It is given what this job has left: the bytes, the heap itself (asked at each of its buffers, `keep` left free) and the stop.
/// Its work was paid for here, in this crate's units; in its own it may do twice what a picture and a file of this size take.
fn planes(vp8: &[u8], budget: &Budget) -> Result<Yuv420, Error> {
    let tag = vp8_core::parse_tag(vp8).map_err(vp8_err)?;
    let (w, h) = (tag.width as u64, tag.height as u64);
    let pad = w.next_multiple_of(16) * h.next_multiple_of(16);
    budget.work(&[(pad, cost::WEBP_PIXEL), (vp8.len() as u64, cost::WEBP_IN)])?;
    let work = 2 * (vp8_core::picture_work(w as u32, h as u32) + vp8.len() as u64 * 16);
    let room = vp8_core::Budget {
        live: budget.heap().map(|h| vp8_core::budget::Live { free: h.free, keep: h.keep, account: None }),
        stop: budget.stop(),
        ..vp8_core::Budget::new(pad, budget.room(), work)
    };
    let yuv = vp8_core::decode_key_frame_within(vp8, &room).map_err(vp8_err)?;
    budget.take(held(&yuv))?;
    Ok(yuv)
}

fn held(p: &Yuv420) -> u64 {
    (p.y.capacity() + p.u.capacity() + p.v.capacity()) as u64
}

fn unplane(p: Yuv420, budget: &Budget) {
    budget.give(held(&p));
}

/// The work of making the planes, and the alpha beside them, a picture.
fn lossy_work(p: &Yuv420, alph: Option<&[u8]>, budget: &Budget) -> Result<(), Error> {
    let n = p.width as u64 * p.height as u64;
    Ok(budget.work(&[(n, 2 * cost::PLAIN), (alph.map_or(0, |a| a.len() as u64), cost::WEBP_IN), (alph.map_or(0, |_| n), cost::PLAIN)])?)
}

/// Rows `from..to` of the planes, `from` even, as [`vp8_core::yuv::to_rgba_within`] makes them (its one loop, over a buffer of ours).
fn paint(p: &Yuv420, from: usize, to: usize, out: &mut [u8]) {
    let (w, cw) = (p.width as usize, p.chroma_width() as usize);
    let c = from / 2 * cw;
    let pic = yuv_core::Picture { w, h: to - from, y: &p.y[from * w..], u: &p.u[c..], v: &p.v[c..], y_stride: w, uv_stride: cw, ss: (1, 1), mono: false, bit_depth: 8, full: false };
    yuv_core::to_rgba(&pic, yuv_core::Matrix::MultHi(vp8_core::yuv::WEBP), yuv_core::Chroma::Fancy, false, out);
}

/// Rows painted at a time where the whole is not held; two more on each side carry the chroma their neighbours are made of.
const STRIP: usize = 32;

/// PIXELSIZE (SR10620): a lossy still at `1/k`: its planes are held (a prediction needs them), its RGBA never.
fn lossy_reduced(vp8: &[u8], alph: Option<&[u8]>, canvas: Option<(u32, u32)>, show: (u32, u32), budget: &Budget) -> Result<((Small, usize), (u32, u32)), Error> {
    let size = lossy_size(vp8, canvas)?;
    crate::rgba_len(size.0, size.1)?;
    let (w, h) = (size.0 as usize, size.1 as usize);
    let yuv = planes(vp8, budget)?;
    let made = each_denom(size.0, size.1, show, budget, |k| {
        lossy_work(&yuv, alph, budget)?;
        let mut out = Reducer::new(w, h, 1, k, budget)?;
        let mut buf = budget.zeroed(w * 4 * (STRIP + 4).min(h))?;
        let mut top = 0;
        let mut row = |y: usize, alpha: Option<&[u8]>| {
            if y % STRIP == 0 {
                top = y.saturating_sub(2);
                let to = (y + STRIP + 2).min(h);
                paint(&yuv, top, to, &mut buf[..(to - top) * w * 4]);
            }
            let line = &mut buf[(y - top) * w * 4..][..w * 4];
            if let Some(a) = alpha {
                line.chunks_exact_mut(4).zip(a).for_each(|(px, &a)| px[3] = a);
            }
            out.row(line);
        };
        match alph {
            Some(a) => alpha_rows(a, w, h, budget, |y, a| row(y, Some(a)))?,
            None => (0..h).for_each(|y| row(y, None)),
        }
        budget.free(buf);
        Ok(Some(out.done(budget)))
    })?;
    unplane(yuv, budget);
    Ok((made, size))
}

fn vp8_err(e: vp8_core::Error) -> Error {
    use vp8_core::Refused;
    if let Some(r) = e.refusal() {
        return Error::from(crate::Over(match r {
            Refused::Output => crate::Limit::Pixels,
            Refused::Bytes => crate::Limit::Bytes,
            Refused::Work => crate::Limit::Work,
            Refused::Memory => crate::Limit::Memory,
            Refused::Stopped => crate::Limit::Stopped,
        }));
    }
    match e {
        vp8_core::Error::Truncated => Error::Truncated,
        vp8_core::Error::Malformed(m) => Error::Malformed(m),
    }
}

/// The ALPH chunk (RFC 9649 §2.7): a header byte (reserved:2, pre-processing:2, filtering:2,
/// compression:2), then the `w × h` alpha plane — raw, or a VP8L image-stream with implicit
/// dimensions whose GREEN channel carries alpha — then the inverse of the spatial filter. Its rows go to `out` in order.
fn alpha_rows(d: &[u8], w: usize, h: usize, budget: &Budget, mut out: impl FnMut(usize, &[u8])) -> Result<(), Error> {
    let hdr = *d.first().ok_or(Error::Truncated)?;
    let filtering = (hdr >> 2) & 3;
    let (mut above, mut line, mut y) = (budget.zeroed(w)?, budget.zeroed(w)?, 0usize);
    // Unfiltering (§2.7, "Filtering method"): each value is a delta from its predictor, mod 256.
    // Row 0 predicts from the left (pixel (0,0) from 0); column 0 predicts from above.
    let mut row = |vals: &mut dyn Iterator<Item = u8>| {
        for (x, v) in vals.take(w).enumerate() {
            let p = match (x, y) {
                _ if filtering == 0 => 0,
                (0, 0) => 0,
                (_, 0) => line[x - 1],
                (0, _) => above[0],
                _ => match filtering {
                    1 => line[x - 1],
                    2 => above[x],
                    _ => (line[x - 1] as i32 + above[x] as i32 - above[x - 1] as i32).clamp(0, 255) as u8,
                },
            };
            line[x] = v.wrapping_add(p);
        }
        out(y, &line);
        core::mem::swap(&mut above, &mut line);
        y += 1;
    };
    match hdr & 3 {
        0 => {
            let raw = d.get(1..1 + w * h).ok_or(Error::Truncated)?;
            raw.chunks_exact(w).for_each(|r| row(&mut r.iter().copied()));
        }
        1 => decode_vp8l_stream(&mut Bits::new(Feed::new(&&d[1..], budget)?), w, h, budget, |r| row(&mut r.iter().map(|p| (p >> 8) as u8)))?,
        _ => return Err(Error::Malformed("webp ALPH compression method")),
    }
    budget.free(above);
    budget.free(line);
    Ok(())
}

/// LSB-first bit reader (§3.1).
struct Bits<'a> {
    d: Feed<'a>,
    pos: usize,
    buf: u64,
    n: u32,
    overrun: bool,
}

impl<'a> Bits<'a> {
    fn new(d: Feed<'a>) -> Self {
        Bits { d, pos: 0, buf: 0, n: 0, overrun: false }
    }
    #[inline]
    fn fill(&mut self) {
        while self.n <= 56 {
            let b = match self.d.get(self.pos) {
                Some(b) => b,
                None => {
                    if self.pos >= self.d.len() + 8 {
                        self.overrun = true;
                    }
                    0
                }
            };
            self.pos += 1;
            self.buf |= (b as u64) << self.n;
            self.n += 8;
        }
    }
    #[inline]
    fn read(&mut self, k: u32) -> u32 {
        if k == 0 {
            return 0;
        }
        if self.n < k {
            self.fill();
        }
        let v = (self.buf & ((1u64 << k) - 1)) as u32;
        self.buf >>= k;
        self.n -= k;
        v
    }
}

/// A canonical prefix code (§6.2.1): an 8-bit first-level table plus a count/symbol slow path.
struct Code {
    /// One-symbol code: reading consumes no bits.
    single: Option<u16>,
    fast: Vec<(u8, u16)>,
    counts: [u16; 16],
    symbols: Vec<u16>,
}

const FAST_BITS: u32 = 8;

impl Code {
    fn one(s: usize) -> Code {
        Code { single: Some(s as u16), fast: Vec::new(), counts: [0; 16], symbols: Vec::new() }
    }

    fn from_lengths(lengths: &[u8], budget: &Budget) -> Result<Code, Error> {
        let used = lengths.iter().filter(|&&l| l != 0).count();
        let Some(one) = lengths.iter().position(|&l| l != 0) else {
            return Err(Error::Malformed("webp empty prefix code"));
        };
        if used == 1 {
            return Ok(Code::one(one));
        }
        let mut counts = [0u16; 16];
        for &l in lengths {
            if l > 15 {
                return Err(Error::Malformed("webp code length"));
            }
            counts[l as usize] += 1;
        }
        counts[0] = 0;
        let mut left = 1i32;
        for c in counts.iter().skip(1) {
            left = (left << 1) - *c as i32;
            if left < 0 {
                return Err(Error::Malformed("webp prefix code over-subscribed"));
            }
        }
        if left != 0 {
            return Err(Error::Malformed("webp prefix code incomplete"));
        }
        let mut offs = [0u16; 16];
        for l in 1..15 {
            offs[l + 1] = offs[l] + counts[l];
        }
        let mut symbols = budget.filled(used, 0u16)?;
        let mut next_code = [0u32; 16];
        {
            let mut code = 0u32;
            for l in 1..16 {
                code = (code + counts[l - 1] as u32) << 1;
                next_code[l] = code;
            }
        }
        let mut fast = budget.filled(1 << FAST_BITS, (0u8, 0u16))?;
        for (sym, &l) in lengths.iter().enumerate() {
            if l == 0 {
                continue;
            }
            symbols[offs[l as usize] as usize] = sym as u16;
            offs[l as usize] += 1;
            let code = next_code[l as usize];
            next_code[l as usize] += 1;
            if l as u32 <= FAST_BITS {
                // Bits arrive code-MSB first in an LSB-first stream: index by the reversed code.
                let rev = (code.reverse_bits() >> (32 - l as u32)) as usize;
                let step = 1usize << l;
                let mut i = rev;
                while i < fast.len() {
                    fast[i] = (l, sym as u16);
                    i += step;
                }
            }
        }
        Ok(Code { single: None, fast, counts, symbols })
    }

    #[inline]
    fn read(&self, br: &mut Bits) -> Result<u16, Error> {
        if let Some(s) = self.single {
            return Ok(s);
        }
        if br.n < 16 {
            br.fill();
        }
        let (l, s) = self.fast[(br.buf & ((1 << FAST_BITS) - 1)) as usize];
        if l != 0 {
            br.buf >>= l;
            br.n -= l as u32;
            return Ok(s);
        }
        // Slow path: canonical decode bit by bit (the "puff" shape).
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for len in 1..16 {
            code |= br.read(1) as i32;
            let count = self.counts[len] as i32;
            if code - count < first {
                return self.symbols.get((index + code - first) as usize).copied().ok_or(Error::Malformed("webp symbol"));
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err(Error::Malformed("webp symbol"))
    }
}

const CODE_LENGTH_ORDER: [usize; 19] = [17, 18, 0, 1, 2, 3, 4, 5, 16, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];

/// Read one prefix code over an alphabet of `size` symbols (§6.2.1).
fn read_code(br: &mut Bits, size: usize, budget: &Budget) -> Result<Code, Error> {
    budget.spend(cost::WEBP_CODE)?;
    // PIXELSIZE (SR10620): the largest alphabet (green with an 11-bit cache), on the stack: a code of 4 bits costs no heap.
    let mut lengths = [0u8; 256 + 24 + 2048];
    let lengths = lengths.get_mut(..size).ok_or(Error::Malformed("webp alphabet"))?;
    if br.read(1) == 1 {
        // Simple code: one or two symbols.
        let n = br.read(1) + 1;
        let first8 = br.read(1);
        let s0 = br.read(1 + 7 * first8) as usize;
        if s0 >= size {
            return Err(Error::Malformed("webp simple code symbol"));
        }
        if n == 1 {
            return Ok(Code::one(s0));
        }
        let s1 = br.read(8) as usize;
        if s1 >= size {
            return Err(Error::Malformed("webp simple code symbol"));
        }
        lengths[s0] = 1;
        lengths[s1] = 1;
        return Code::from_lengths(lengths, budget);
    }
    let ncl = 4 + br.read(4) as usize;
    if ncl > 19 {
        return Err(Error::Malformed("webp code length count"));
    }
    let mut cl = [0u8; 19];
    for &o in CODE_LENGTH_ORDER.iter().take(ncl) {
        cl[o] = br.read(3) as u8;
    }
    let clc = Code::from_lengths(&cl, budget)?;
    let mut max_symbol = if br.read(1) == 1 {
        let nbits = 2 + 2 * br.read(3);
        let m = 2 + br.read(nbits) as usize;
        if m > size {
            return Err(Error::Malformed("webp max_symbol"));
        }
        m
    } else {
        size
    };
    let mut prev = 8u8;
    let mut i = 0usize;
    while i < size {
        if max_symbol == 0 {
            break;
        }
        max_symbol -= 1;
        let c = clc.read(br)?;
        match c {
            0..=15 => {
                lengths[i] = c as u8;
                if c != 0 {
                    prev = c as u8;
                }
                i += 1;
            }
            16 | 17 | 18 => {
                let (extra, base, val) = match c {
                    16 => (2, 3, prev),
                    17 => (3, 3, 0),
                    _ => (7, 11, 0),
                };
                let n = base + br.read(extra) as usize;
                if i + n > size {
                    return Err(Error::Malformed("webp code length repeat"));
                }
                lengths[i..i + n].fill(val);
                i += n;
            }
            _ => return Err(Error::Malformed("webp code length symbol")),
        }
    }
    budget.free(clc.fast);
    budget.free(clc.symbols);
    Code::from_lengths(lengths, budget)
}

/// The five codes of one prefix-code group (§6.2.2).
struct Group {
    green: Code,
    red: Code,
    blue: Code,
    alpha: Code,
    dist: Code,
}

/// §5.2.2 length / distance prefix coding.
fn prefix_value(br: &mut Bits, sym: u32) -> u32 {
    if sym < 4 {
        return sym + 1;
    }
    let extra = (sym - 2) >> 1;
    let offset = (2 + (sym & 1)) << extra;
    offset + br.read(extra) + 1
}

/// The 120-entry distance map (§5.2.2), as (xi, yi).
const DIST_MAP: [(i8, i8); 120] = [
    (0, 1), (1, 0), (1, 1), (-1, 1), (0, 2), (2, 0), (1, 2), (-1, 2), (2, 1), (-2, 1), (2, 2), (-2, 2), (0, 3),
    (3, 0), (1, 3), (-1, 3), (3, 1), (-3, 1), (2, 3), (-2, 3), (3, 2), (-3, 2), (0, 4), (4, 0), (1, 4), (-1, 4),
    (4, 1), (-4, 1), (3, 3), (-3, 3), (2, 4), (-2, 4), (4, 2), (-4, 2), (0, 5), (3, 4), (-3, 4), (4, 3), (-4, 3),
    (5, 0), (1, 5), (-1, 5), (5, 1), (-5, 1), (2, 5), (-2, 5), (5, 2), (-5, 2), (4, 4), (-4, 4), (3, 5), (-3, 5),
    (5, 3), (-5, 3), (0, 6), (6, 0), (1, 6), (-1, 6), (6, 1), (-6, 1), (2, 6), (-2, 6), (6, 2), (-6, 2), (4, 5),
    (-4, 5), (5, 4), (-5, 4), (3, 6), (-3, 6), (6, 3), (-6, 3), (0, 7), (7, 0), (1, 7), (-1, 7), (5, 5), (-5, 5),
    (7, 1), (-7, 1), (4, 6), (-4, 6), (6, 4), (-6, 4), (2, 7), (-2, 7), (7, 2), (-7, 2), (3, 7), (-3, 7), (7, 3),
    (-7, 3), (5, 6), (-5, 6), (6, 5), (-6, 5), (8, 0), (4, 7), (-4, 7), (7, 4), (-7, 4), (8, 1), (8, 2), (6, 6),
    (-6, 6), (8, 3), (5, 7), (-5, 7), (7, 5), (-7, 5), (8, 4), (6, 7), (-6, 7), (7, 6), (-7, 6), (8, 5), (7, 7),
    (-7, 7), (8, 6), (8, 7),
];

/// Decode an entropy-coded image of `w x h` ARGB pixels (§5). `meta` = whether this is the main
/// (spatially coded) image, which may carry meta prefix codes; its rows go to `row` and the answer is empty
/// (PIXELSIZE SR10620: only what a backward reference can reach is held, 4 MiB).
fn decode_image(br: &mut Bits, w: usize, h: usize, budget: &Budget, mut row: Option<&mut dyn FnMut(&[u32])>) -> Result<Vec<u32>, Error> {
    let meta = row.is_some();
    let cache_bits = if br.read(1) == 1 {
        let b = br.read(4);
        if !(1..=11).contains(&b) {
            return Err(Error::Malformed("webp colour cache bits"));
        }
        b
    } else {
        0
    };
    let cache_size = if cache_bits > 0 { 1usize << cache_bits } else { 0 };
    // Meta prefix codes: the entropy image maps each block to a group.
    let (mut prefix_bits, mut ent, mut ent_w) = (0u32, Vec::new(), 1usize);
    let mut ngroups = 1usize;
    if meta && br.read(1) == 1 {
        prefix_bits = br.read(3) + 2;
        ent_w = w.div_ceil(1 << prefix_bits);
        let ent_h = h.div_ceil(1 << prefix_bits);
        ent = decode_image(br, ent_w, ent_h, budget, None)?;
        for px in ent.iter_mut() {
            *px = (*px >> 8) & 0xFFFF;
            ngroups = ngroups.max(*px as usize + 1);
        }
    }
    if ngroups > 4096 {
        return Err(Error::Malformed("webp too many prefix groups"));
    }
    let n = w * h;
    let mut groups = budget.empty(ngroups)?;
    for _ in 0..ngroups {
        groups.push(Group {
            green: read_code(br, 256 + 24 + cache_size, budget)?,
            red: read_code(br, 256, budget)?,
            blue: read_code(br, 256, budget)?,
            alpha: read_code(br, 256, budget)?,
            dist: read_code(br, 40, budget)?,
        });
        if br.overrun {
            return Err(Error::Truncated);
        }
    }
    // `out` holds the pixels from `base` on, and the rows before `given` were handed over.
    let cap = if meta { n.min(REACH + REACH / 4) } else { n };
    let (mut out, mut base, mut given) = (budget.filled(cap, 0u32)?, 0usize, 0usize);
    let mut cache = budget.filled(cache_size, 0u32)?;
    let mut cached = 0usize; // pixels already inserted into the cache
    let hash_shift = 32 - cache_bits;
    let mut pos = 0usize;
    while pos < n {
        if let Some(row) = row.as_mut() {
            while given + w <= pos {
                budget.go_on()?;
                row(&out[given - base..given - base + w]);
                given += w;
            }
        }
        // (A row is 16,384 pixels at most and is reached too.)
        if cap < n && pos - base + LONGEST > cap {
            let from = pos - base - REACH.min(pos - base);
            out.copy_within(from..pos - base, 0);
            base += from;
        }
        let g = if ent.is_empty() {
            &groups[0]
        } else {
            let (x, y) = (pos % w, pos / w);
            &groups[ent[(y >> prefix_bits) * ent_w + (x >> prefix_bits)] as usize]
        };
        let s = g.green.read(br)? as usize;
        if s < 256 {
            let r = g.red.read(br)? as u32;
            let b = g.blue.read(br)? as u32;
            let a = g.alpha.read(br)? as u32;
            out[pos - base] = (a << 24) | (r << 16) | ((s as u32) << 8) | b;
            pos += 1;
        } else if s < 256 + 24 {
            let len = prefix_value(br, (s - 256) as u32) as usize;
            let ds = g.dist.read(br)? as u32;
            let dcode = prefix_value(br, ds) as usize;
            let dist = if dcode > 120 {
                dcode - 120
            } else {
                let (xi, yi) = DIST_MAP[dcode - 1];
                let d = xi as isize + yi as isize * w as isize;
                if d < 1 { 1 } else { d as usize }
            };
            if dist > pos || pos + len > n {
                return Err(Error::Malformed("webp backward reference"));
            }
            let at = pos - base;
            if dist > at || len > LONGEST {
                return Err(Error::Malformed("webp backward reference"));
            }
            for k in at..at + len {
                out[k] = out[k - dist];
            }
            pos += len;
        } else {
            let i = s - 280;
            if i >= cache_size {
                return Err(Error::Malformed("webp colour cache index"));
            }
            // The cache must hold every pixel before this one.
            while cached < pos {
                let px = out[cached - base];
                cache[(0x1e35_a7bd_u32.wrapping_mul(px) >> hash_shift) as usize] = px;
                cached += 1;
            }
            out[pos - base] = cache[i];
            pos += 1;
        }
        if cache_size > 0 {
            while cached < pos {
                let px = out[cached - base];
                cache[(0x1e35_a7bd_u32.wrapping_mul(px) >> hash_shift) as usize] = px;
                cached += 1;
            }
        }
        if br.overrun {
            return Err(Error::Truncated);
        }
    }
    for g in groups.drain(..) {
        for c in [g.green, g.red, g.blue, g.alpha, g.dist] {
            budget.free(c.fast);
            budget.free(c.symbols);
        }
    }
    budget.free(groups);
    budget.free(cache);
    budget.free(ent);
    let Some(row) = row else { return Ok(out) };
    out[given - base..n - base].chunks_exact(w).for_each(row);
    budget.free(out);
    Ok(Vec::new())
}

/// The farthest a backward reference reaches, and the longest it copies: both of prefix symbol 39 or 23 at their largest.
const REACH: usize = 1 << 20;
const LONGEST: usize = 4096;

enum Transform {
    Predictor { bits: u32, img: Vec<u32> },
    Color { bits: u32, img: Vec<u32> },
    SubtractGreen,
    Index { table: Vec<u32>, bits: u32 },
}

/// A VP8L chunk's size, and its bits after the header.
fn vp8l_header(mut d: Feed) -> Result<(usize, usize, Bits), Error> {
    if d.len() < 5 || d.get(0) != Some(0x2F) {
        return Err(Error::Malformed("vp8l signature"));
    }
    let mut br = Bits { pos: 1, ..Bits::new(d) };
    let w = br.read(14) as usize + 1;
    let h = br.read(14) as usize + 1;
    let _alpha_hint = br.read(1);
    if br.read(3) != 0 {
        return Err(Error::Malformed("vp8l version"));
    }
    Ok((w, h, br))
}

fn argb(o: &mut [u8], p: u32) {
    o.copy_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, p as u8, (p >> 24) as u8]);
}

/// `frame`: the size it must have, checked before anything is decoded.
fn decode_vp8l(d: &[u8], frame: Option<(u32, u32)>, budget: &Budget) -> Result<Image, Error> {
    let (w, h, mut br) = vp8l_header(Feed::new(&d, budget)?)?;
    if frame.is_some_and(|f| f != (w as u32, h as u32)) {
        return Err(Error::Malformed("webp ANMF frame size differs from its bitstream"));
    }
    let len = budget.canvas(w as u32, h as u32, 1)?;
    budget.work(&[(len as u64 / 4, cost::WEBP_PIXEL), (d.len() as u64, cost::WEBP_IN)])?;
    let mut rgba = budget.zeroed(len)?;
    let mut o = rgba.chunks_exact_mut(4);
    decode_vp8l_stream(&mut br, w, h, budget, |row| row.iter().zip(&mut o).for_each(|(&p, o)| argb(o, p)))?;
    Ok(Image::still(w as u32, h as u32, rgba))
}

/// The file's one picture, when it is a still.
enum Still<'a> {
    Lossless(&'a [u8]),
    Lossy(&'a [u8], Option<&'a [u8]>, Option<(u32, u32)>),
}

fn still(b: &[u8]) -> Option<Still<'_>> {
    let end = (8 + le32(b, 4) as usize).min(b.len());
    let (mut p, mut alph, mut canvas) = (12usize, None, None);
    while p + 8 <= end {
        let size = le32(b, p + 4) as usize;
        let data = b.get(p + 8..(p + 8).checked_add(size)?)?;
        match &b[p..p + 4] {
            b"VP8L" => return Some(Still::Lossless(data)),
            b"VP8 " => return Some(Still::Lossy(data, alph, canvas)),
            b"VP8X" if data.len() >= 10 && data[0] & 0x02 == 0 => {
                let side = |i: usize| (data[i] as u32 | (data[i + 1] as u32) << 8 | (data[i + 2] as u32) << 16) + 1;
                canvas = Some((side(4), side(7)));
            }
            b"ANIM" | b"ANMF" | b"VP8X" => return None,
            b"ALPH" => alph = Some(data),
            _ => {}
        }
        p += 8 + size + (size & 1);
    }
    None
}

pub(crate) fn is_still(b: &[u8]) -> bool {
    still(b).is_some()
}

/// PIXELSIZE (SR10620): a lossless still of a file not in memory, its bits read a window at a time. `None`: it is another kind,
/// or has a profile, and is to be read whole.
pub(crate) fn lossless_from(src: &dyn Source, show: (u32, u32), budget: &Budget) -> Result<Option<Reduced>, Error> {
    let mut p = 12u64;
    for _ in 0..64 {
        let mut head = [0u8; 18];
        let n = src.len().saturating_sub(p).min(18) as usize;
        if n < 8 || !src.read(p, &mut head[..n]) {
            return Ok(None);
        }
        let size = le32(&head, 4) as u64;
        match &head[..4] {
            b"VP8L" => {
                let (made, full) = lossless_reduced(src, (p + 8, size), show, budget)?;
                return Ok(Some(Reduced::of(made, full, None, 1)));
            }
            b"VP8 " | b"ANIM" | b"ANMF" | b"ICCP" => return Ok(None),
            _ => p += 8 + size + (size & 1),
        }
    }
    Ok(None)
}

/// PIXELSIZE (SR10620): a still at `1/k` ([`crate::reduce`]).
pub(crate) fn decode_reduced(b: &[u8], show: (u32, u32), budget: &Budget) -> Result<Reduced, Error> {
    let (made, full) = match still(b).ok_or(Error::Malformed("webp without an image chunk"))? {
        Still::Lossless(d) => lossless_reduced(&d, (0, d.len() as u64), show, budget)?,
        Still::Lossy(d, alph, canvas) => lossy_reduced(d, alph, canvas, show, budget)?,
    };
    let icc = if b.get(12..16) == Some(&b"VP8X"[..]) && b.get(20).is_some_and(|f| f & 0x20 != 0) { iccp_after(b, 30, b.len(), budget)? } else { None };
    Ok(Reduced::of(made, full, icc, 1))
}

/// `at` and `len`: where the VP8L chunk's data is.
fn lossless_reduced(src: &dyn Source, (at, len): (u64, u64), show: (u32, u32), budget: &Budget) -> Result<((Small, usize), (u32, u32)), Error> {
    let (w, h, br) = vp8l_header(Feed::part(src, at, len, budget)?)?;
    br.d.close(budget);
    let made = each_denom(w as u32, h as u32, show, budget, |k| {
        let (_, _, mut br) = vp8l_header(Feed::part(src, at, len, budget)?)?;
        let mut out = Reducer::new(w, h, 1, k, budget)?;
        budget.work(&[((w * h) as u64, cost::WEBP_PIXEL + cost::PLAIN), (len, cost::WEBP_IN)])?;
        let mut line = budget.zeroed(w * 4)?;
        decode_vp8l_stream(&mut br, w, h, budget, |row| {
            line.chunks_exact_mut(4).zip(row).for_each(|(o, &p)| argb(o, p));
            out.row(&line);
        })?;
        budget.free(line);
        br.d.close(budget);
        Ok(Some(out.done(budget)))
    })?;
    Ok((made, (w as u32, h as u32)))
}

/// A VP8L image-stream of known dimensions (§3.2 onward, after the header): transforms, then the
/// entropy-coded image, then the inverse transforms. ARGB words. The ALPH chunk's lossless alpha
/// is exactly this, with implicit dimensions (RFC 9649 §2.7.1.? "ALPH").
/// PIXELSIZE (SR10620): the rows go to `out` in order, transformed one at a time.
fn decode_vp8l_stream(br: &mut Bits, w: usize, h: usize, budget: &Budget, mut out: impl FnMut(&[u32])) -> Result<(), Error> {
    let mut xsize = w;
    let mut transforms: Vec<Transform> = Vec::new();
    let mut seen = [false; 4];
    while br.read(1) == 1 {
        let t = br.read(2) as usize;
        if seen[t] {
            return Err(Error::Malformed("vp8l transform repeated"));
        }
        seen[t] = true;
        match t {
            0 | 1 => {
                let bits = br.read(3) + 2;
                let img = decode_image(br, xsize.div_ceil(1 << bits), h.div_ceil(1 << bits), budget, None)?;
                transforms.push(if t == 0 { Transform::Predictor { bits, img } } else { Transform::Color { bits, img } });
            }
            2 => transforms.push(Transform::SubtractGreen),
            _ => {
                let n = br.read(8) as usize + 1;
                let mut table = decode_image(br, n, 1, budget, None)?;
                for i in 1..n {
                    table[i] = add_pixels(table[i], table[i - 1]);
                }
                let bits = match n {
                    0..=2 => 3,
                    3..=4 => 2,
                    5..=16 => 1,
                    _ => 0,
                };
                xsize = xsize.div_ceil(1 << bits);
                transforms.push(Transform::Index { table, bits });
            }
        }
    }
    // Inverse transforms in reverse order (§4), a row at a time; the predictor's row before, as it left it.
    let mut line = budget.empty::<u32>(w.max(xsize))?;
    let mut above = budget.filled(w.max(xsize), 0u32)?;
    let mut spread = budget.empty::<u32>(w)?;
    let mut y = 0usize;
    decode_image(br, xsize, h, budget, Some(&mut |row: &[u32]| {
        line.clear();
        line.extend_from_slice(row);
        for t in transforms.iter().rev() {
            match t {
                Transform::Predictor { bits, img } => {
                    let w = line.len();
                    predict(&mut line, &above, y, *bits, img);
                    above[..w].copy_from_slice(&line);
                }
                Transform::Color { bits, img } => {
                    let bw = line.len().div_ceil(1 << bits);
                    for (x, p) in line.iter_mut().enumerate() {
                        let e = img[(y >> bits) * bw + (x >> bits)];
                        let (g2r, g2b, r2b) = (e as u8 as i8, (e >> 8) as u8 as i8, (e >> 16) as u8 as i8);
                        let green = (*p >> 8) as u8 as i8;
                        let mut red = (*p >> 16) as u8 as i32;
                        let mut blue = *p as u8 as i32;
                        red += delta(g2r, green);
                        blue += delta(g2b, green);
                        blue += delta(r2b, red as u8 as i8);
                        *p = (*p & 0xFF00_FF00) | (((red as u32) & 0xFF) << 16) | ((blue as u32) & 0xFF);
                    }
                }
                Transform::SubtractGreen => {
                    for p in line.iter_mut() {
                        let g = (*p >> 8) & 0xFF;
                        let r = (((*p >> 16) & 0xFF) + g) & 0xFF;
                        let b = ((*p & 0xFF) + g) & 0xFF;
                        *p = (*p & 0xFF00_FF00) | (r << 16) | b;
                    }
                }
                Transform::Index { table, bits } => {
                    let per = 1usize << bits;
                    let bpp = 8 >> bits;
                    let mask = (1u32 << bpp) - 1;
                    spread.clear();
                    spread.extend((0..w).map(|x| {
                        let packed = (line[x / per] >> 8) & 0xFF;
                        let i = if *bits == 0 { packed } else { (packed >> (bpp * (x % per) as u32)) & mask };
                        table.get(i as usize).copied().unwrap_or(0)
                    }));
                    core::mem::swap(&mut line, &mut spread);
                }
            }
        }
        out(&line);
        y += 1;
    }))?;
    for v in [line, above, spread] {
        budget.free(v);
    }
    for t in transforms {
        if let Transform::Predictor { img: v, .. } | Transform::Color { img: v, .. } | Transform::Index { table: v, .. } = t {
            budget.free(v);
        }
    }
    Ok(())
}

#[inline]
fn delta(t: i8, c: i8) -> i32 {
    (t as i32 * c as i32) >> 5
}

#[inline]
fn add_pixels(a: u32, b: u32) -> u32 {
    let ag = (a & 0xFF00_FF00).wrapping_add(b & 0xFF00_FF00) & 0xFF00_FF00;
    let rb = (a & 0x00FF_00FF).wrapping_add(b & 0x00FF_00FF) & 0x00FF_00FF;
    ag | rb
}

#[inline]
fn ch(p: u32, s: u32) -> i32 {
    ((p >> s) & 0xFF) as i32
}

#[inline]
fn avg2(a: u32, b: u32) -> u32 {
    (((a ^ b) & 0xFEFE_FEFE) >> 1) + (a & b)
}

fn map4(f: impl Fn(u32) -> i32) -> u32 {
    let mut out = 0u32;
    for s in [0u32, 8, 16, 24] {
        out |= (f(s).clamp(0, 255) as u32) << s;
    }
    out
}

fn select(l: u32, t: u32, tl: u32) -> u32 {
    let mut pl = 0;
    let mut pt = 0;
    for s in [0u32, 8, 16, 24] {
        let p = ch(l, s) + ch(t, s) - ch(tl, s);
        pl += (p - ch(l, s)).abs();
        pt += (p - ch(t, s)).abs();
    }
    if pl < pt { l } else { t }
}

/// The inverse predictor transform (§4.1) of row `y`, in place, left to right; `up` is the row before.
fn predict(px: &mut [u32], up: &[u32], y: usize, bits: u32, img: &[u32]) {
    let w = px.len();
    let bw = w.div_ceil(1 << bits);
    {
        for x in 0..w {
            let pred = if y == 0 {
                if x == 0 { 0xFF00_0000 } else { px[x - 1] }
            } else if x == 0 {
                up[0]
            } else {
                let mode = (img[(y >> bits) * bw + (x >> bits)] >> 8) & 0xF;
                let (l, t, tl) = (px[x - 1], up[x], up[x - 1]);
                let tr = if x + 1 < w { up[x + 1] } else { px[0] }; // rightmost column: the leftmost pixel of this row (§4.1)
                match mode {
                    0 => 0xFF00_0000,
                    1 => l,
                    2 => t,
                    3 => tr,
                    4 => tl,
                    5 => avg2(avg2(l, tr), t),
                    6 => avg2(l, tl),
                    7 => avg2(l, t),
                    8 => avg2(tl, t),
                    9 => avg2(t, tr),
                    10 => avg2(avg2(l, tl), avg2(t, tr)),
                    11 => select(l, t, tl),
                    12 => map4(|s| ch(l, s) + ch(t, s) - ch(tl, s)),
                    13 => {
                        let a = avg2(l, t);
                        map4(|s| ch(a, s) + (ch(a, s) - ch(tl, s)) / 2)
                    }
                    _ => 0xFF00_0000, // 14, 15: undefined; libwebp treats them as mode 0
                }
            };
            px[x] = add_pixels(px[x], pred);
        }
    }
}

/// PDFICC (SR358): the profile of the `ICCP` chunk at `p` — RFC 9649 §2.7 places it directly after VP8X when VP8X's
/// ICC flag (0x20) is set — or None. One chunk header is read, never a second walk.
/// PIXELSIZE (SR10620): within `budget`, held as long as the picture.
pub(crate) fn iccp_after(b: &[u8], p: usize, end: usize, budget: &Budget) -> Result<Option<Vec<u8>>, Error> {
    let Some(icc) = iccp_span(b, p, end) else { return Ok(None) };
    Ok(Some(budget.copied(icc)?))
}

fn iccp_span(b: &[u8], p: usize, end: usize) -> Option<&[u8]> {
    if p + 8 > end || b.get(p..p + 4)? != b"ICCP" {
        return None;
    }
    let size = le32(b, p + 4) as usize;
    if size > crate::ICC_MAX {
        return None;
    }
    b.get(p + 8..(p + 8).checked_add(size)?.min(end))
}

// ---- VUGPHOTOCROPMETAXMP (SR631): the `XMP ` chunk after the image (named tail block) ----

/// VUGPHOTOCROPMETAXMP (SR631): [`decode`]'s chunk walk continued from `p` (just past the chunk it returned at) to
/// `end`: the first `XMP ` chunk (RFC 9649 §2.7 places it after the image data and EXIF) read onto `img.text` through
/// the one XMP reader ([`crate::png::xmp_packet`], the one budget). A chunk cut off by the end of the file ends the
/// walk; the image is returned either way.
fn with_xmp(mut img: Image, b: &[u8], mut p: usize, end: usize, budget: &Budget) -> Image {
    while p + 8 <= end {
        let size = le32(b, p + 4) as usize;
        let Some(stop) = (p + 8).checked_add(size).filter(|&s| s <= end) else { break };
        if &b[p..p + 4] == b"XMP " {
            crate::png::xmp_packet(&mut img.text, &b[p + 8..stop], false, budget);
            break;
        }
        p = stop + (size & 1);
    }
    img
}
