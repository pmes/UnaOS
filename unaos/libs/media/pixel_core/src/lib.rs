// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! `pixel_core` — the still-image decoders UnaOS owns (PIXELCORE, ledger SR25).
//!
//! One API over six formats, every one written from its specification with no third-party decoder
//! underneath (Peter, 2026-10-04: "true cutting edge, not chicken wire"):
//!
//! | format | spec | module |
//! |---|---|---|
//! | PNG  | ISO/IEC 15948 (W3C PNG 3rd ed.) + RFC 1950/1951 | [`png`], [`inflate`] |
//! | JPEG | ITU-T T.81 (baseline + progressive Huffman), JFIF 1.02, EXIF 2.3 orientation | [`jpeg`] |
//! | GIF  | GIF89a (W3C/CompuServe 1990) | [`gif`] |
//! | BMP  | Windows BITMAPINFOHEADER family | [`bmp`] |
//! | QOI  | qoiformat.org specification 1.0 | [`qoi`] |
//! | WebP | RFC 9649 — the VP8L lossless bitstream; lossy VP8 + ALPH through `vp8_core` (RFC 6386) | [`webp`] |
//!
//! Output is always straight (non-premultiplied) 8-bit RGBA, row-major, top-down. Animated formats
//! (GIF, animated WebP, APNG) additionally carry every fully composited canvas in [`Image::frames`].
//!
//! `#![no_std]` + `alloc`, `#![forbid(unsafe_code)]`, no dependencies: the kernel links this crate by
//! path (its `video/png.rs` and `selfhost/inflate.rs` are re-exports of [`png::encode`] and [`inflate`]),
//! and the host (Aether, `tools/pixel-check`) links the very same code.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(test)]
extern crate std;

use alloc::string::String;
use alloc::vec::Vec;

pub mod anim;
pub mod bmp;
pub mod budget;
pub use budget::{Budget, Heap, Limit, Over};
pub mod cost;
pub use cost::{play_on, show_on, still_of, still_on};
pub mod crc;
pub mod deflate { pub use crate::png::encode::zlib_compress as compress; } // PDFWRITE (SR325): the one compressor, SHOTZIP's
pub mod facts;
pub use facts::{facts_of, ImageFacts};
pub mod gif;
pub mod inflate;
pub mod jpeg;
pub mod png;
pub mod qoi;
pub mod raw;
mod rect;
pub mod reduce;
pub use reduce::{Reduced, decode_reduced_from, decode_reduced_within};
pub mod source;
pub use source::Source;
mod steps;
#[cfg(feature = "svg")]
pub mod svg;
pub mod tiff;
pub mod webp;

pub use anim::{Animation, FrameInfo, decode_first_frame_within};

/// One composited animation frame: the whole canvas as it looks while this frame is displayed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    /// How long the frame stays up, in milliseconds (GIF stores centiseconds; 0 is kept as 0 and
    /// left to the player to clamp, the way browsers clamp it to 100 ms).
    pub delay_ms: u32,
    /// `width * height * 4` straight RGBA bytes.
    pub rgba: Vec<u8>,
}

/// A decoded image.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    /// `width * height * 4` straight RGBA bytes (for an animation: the FIRST composited frame).
    pub rgba: Vec<u8>,
    /// Every composited frame of an animation (GIF, animated WebP or APNG with more than one frame),
    /// else `None`.
    pub frames: Option<Vec<Frame>>,
    /// Animation loop count: `Some(0)` = loop forever (NETSCAPE2.0 with count 0), `Some(n)` = play
    /// `n` extra times, `None` = no loop extension (play once). Always `None` for stills.
    pub loop_count: Option<u16>,
    /// EXIF orientation tag (1..=8) found in the file, 1 when absent. It is REPORTED, not applied:
    /// call [`Image::apply_orientation`] to rotate/flip the pixels (a browser applies it by default,
    /// CSS `image-orientation: from-image`).
    pub orientation: u8, pub icc: Option<Vec<u8>>, pub text: Vec<(String, String)>, // VUGPHOTOCROPMETA (SR582): `text` is the PNG tEXt pairs (keyword, value) in file order, Latin-1 read as chars (VUGPHOTOCROPMETAITXT SR614: and the zTXt pairs inflated, the iTXt pairs with their UTF-8 text, the JPEG COM `key NUL value` segments, one budget), empty (no allocation) when the file has none. PDFICC (SR358): `icc` is the embedded ICC profile as stored (PNG iCCP inflated, JPEG APP2 chunks joined in order, WebP ICCP), else None; REPORTED, not applied — `icc_core::apply_icc_to_srgb` converts
}

/// Why a decode failed. Every variant names a distinct falsifiable claim about the input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// The input ended before the format said it would.
    Truncated,
    /// No decoder recognised the leading bytes.
    UnknownFormat,
    /// A legal file using a feature this crate does not decode (named).
    Unsupported(&'static str),
    /// The bytes break the specification (named).
    Malformed(&'static str),
    /// The DEFLATE/zlib layer refused the stream.
    Inflate(inflate::InflateError),
    /// A checksum in the container disagrees with the bytes it covers.
    Checksum(&'static str),
    /// The claimed dimensions exceed [`MAX_DIM`] / [`MAX_PIXELS`] — refused before allocating.
    TooLarge,
    /// PIXELSIZE (SR10620): the decode is over its [`Budget`], at this limit (memory the machine had not is `OutOfMemory`).
    OverBudget(Limit),
    /// The allocator declined an image-sized buffer. Every image-sized allocation goes through
    /// `try_reserve` so a kernel heap (48 MiB) answers with this instead of an allocation panic.
    OutOfMemory,
}

impl From<Over> for Error {
    fn from(o: Over) -> Error {
        if o.0 == Limit::Memory { Error::OutOfMemory } else { Error::OverBudget(o.0) }
    }
}

impl Error {
    /// The picture is too large, for this crate or for the caller's budget, and may be a good one.
    pub fn is_too_large(&self) -> bool {
        matches!(self, Error::TooLarge | Error::OverBudget(_) | Error::OutOfMemory)
    }
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Error::Truncated => f.write_str("truncated"),
            Error::UnknownFormat => f.write_str("unknown format"),
            Error::Unsupported(s) => write!(f, "unsupported: {s}"),
            Error::Malformed(s) => write!(f, "malformed: {s}"),
            Error::Inflate(e) => write!(f, "inflate: {}", inflate::inflate_reason(*e)),
            Error::Checksum(s) => write!(f, "checksum mismatch: {s}"),
            Error::TooLarge => f.write_str("dimensions too large"),
            Error::OverBudget(l) => Over(*l).fmt(f),
            Error::OutOfMemory => f.write_str("out of memory"),
        }
    }
}

/// Largest width or height any decoder accepts.
pub const MAX_DIM: u32 = 1 << 16;
/// Largest pixel count any decoder accepts (256 MiB of RGBA). Every claimed size is multiplied out
/// and checked against this BEFORE a buffer is reserved — the dimensions are attacker-shaped input.
pub const MAX_PIXELS: u64 = 1 << 26;

/// The formats [`sniff`] recognises.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Png,
    Jpeg,
    Gif,
    Bmp,
    Qoi,
    WebP,
    /// SVG markup, rendered by svg_core (feature `svg`).
    #[cfg(feature = "svg")]
    Svg,
}

/// Identify a format by its magic bytes.
pub fn sniff(bytes: &[u8]) -> Option<Format> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        Some(Format::Png)
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(Format::Jpeg)
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some(Format::Gif)
    } else if bytes.starts_with(b"BM") && bytes.len() >= 26 {
        Some(Format::Bmp)
    } else if bytes.starts_with(b"qoif") {
        Some(Format::Qoi)
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some(Format::WebP)
    } else {
        #[cfg(feature = "svg")]
        if svg_core::sniff_svg(bytes) {
            return Some(Format::Svg);
        }
        None
    }
}

/// [`decode_within`] in a host's room ([`Budget::for_host`]). Every caller states its room; this name and [`jpeg::decode`] stay
/// only until the last two that do not (svg_core's tests, pdf_core's render/image.rs) do, and behind the feature `host`.
#[cfg(any(test, feature = "host"))]
pub fn decode(bytes: &[u8]) -> Result<Image, Error> {
    decode_within(bytes, &Budget::for_host())
}

/// Decode any supported format, chosen by [`sniff`], within the caller's `budget` (every frame of an animation is kept, and counted).
pub fn decode_within(bytes: &[u8], budget: &Budget) -> Result<Image, Error> {
    let Some(format) = sniff(bytes) else {
        // RAWCORE (B444): a TIFF container — a camera raw developed by raw_core, or a plain TIFF's preview.
        return if raw::is_raw(bytes) { raw::decode_within(bytes, budget) } else { Err(Error::UnknownFormat) };
    };
    match format {
        Format::Png => png::decode(bytes, budget),
        Format::Jpeg => jpeg::decode_within(bytes, budget),
        Format::Gif => gif::decode(bytes, budget),
        Format::Bmp => bmp::decode(bytes, budget),
        Format::Qoi => qoi::decode(bytes, budget),
        Format::WebP => webp::decode(bytes, budget),
        #[cfg(feature = "svg")]
        Format::Svg => svg::decode_within(bytes, budget),
    }
}

/// PIXELSIZE (SR10620): a PNG or a JPEG within `budget`.
pub fn decode_png_within(bytes: &[u8], budget: &Budget) -> Result<Image, Error> {
    png::decode(bytes, budget)
}
pub fn decode_jpeg_within(bytes: &[u8], budget: &Budget) -> Result<Image, Error> {
    jpeg::decode_within(bytes, budget)
}
/// A camera's frame, on `heap` ([`still_on`]): `drivers/xhci/uvc.rs` may name this crate no more often than it did.
pub fn decode_jpeg_on(bytes: &[u8], heap: impl Into<Heap>) -> Result<Image, Error> {
    jpeg::decode_within(bytes, &still_on(heap.into()))
}
/// JPEG-DCT-SCALE (SR1489): a JPEG at 1/2, 1/4 or 1/8 of its size, the smallest that still covers `at_least`
/// ([`jpeg::decode_scaled`]); [`decode_jpeg_within`] is unchanged.
#[cfg(any(test, feature = "host"))]
pub fn decode_jpeg_scaled(bytes: &[u8], at_least: (u32, u32), limits: jpeg::ScaleLimits) -> Result<jpeg::Scaled, Error> {
    jpeg::decode_scaled(bytes, at_least, limits)
}

impl Image {
    /// A still image.
    pub(crate) fn still(width: u32, height: u32, rgba: Vec<u8>) -> Self {
        Image { width, height, rgba, frames: None, loop_count: None, orientation: 1, icc: None, text: Vec::new() }
    }

    /// Rotate/flip the pixels (and every frame) so the image displays upright per its EXIF
    /// orientation tag (EXIF 2.3 §4.6.4 A, tag 0x0112), then reset `orientation` to 1.
    /// Orientations 5..=8 swap width and height. When the allocator has no room for the turned copy the picture stays as
    /// stored and `orientation` still says so (PIXELSIZE SR10620).
    pub fn apply_orientation(&mut self) {
        let o = self.orientation;
        if !(2..=8).contains(&o) {
            self.orientation = 1;
            return;
        }
        let (w, h) = (self.width, self.height);
        // Every turned copy first, so a refusal part way leaves no frame turned and another not.
        let Ok((ow, oh, rgba)) = try_orient_rgba(w, h, &self.rgba, o) else { return };
        if let Some(frames) = self.frames.as_mut() {
            let mut turned = Vec::new();
            if turned.try_reserve_exact(frames.len()).is_err() {
                return;
            }
            for f in frames.iter() {
                let Ok(t) = try_orient_rgba(w, h, &f.rgba, o) else { return };
                turned.push(t.2);
            }
            for (f, t) in frames.iter_mut().zip(turned) {
                f.rgba = t;
            }
        }
        self.rgba = rgba;
        self.width = ow;
        self.height = oh;
        self.orientation = 1;
    }
}

/// THE EXIF orientation mapping (EXIF 2.3 §4.6.4 A, tag 0x0112; CSS `image-orientation: from-image`): a stored
/// `w x h` straight-RGBA picture displayed upright. 5..=8 swap the sides; anything outside 2..=8 is the identity.
/// THUMB-ORIENTATION (SR1496): the ONE place pixels are turned: [`Image::apply_orientation`], Facet's
/// `Raster::oriented` and thumb_core's small pictures all call it (R104).
/// Its copy is taken infallibly: for a picture the caller has already made small; [`try_orient_rgba`] for any other.
pub fn orient_rgba(w: u32, h: u32, rgba: &[u8], o: u8) -> (u32, u32, Vec<u8>) {
    try_orient_rgba(w, h, rgba, o).expect("room for a turned picture of the caller's own size")
}

/// PIXELSIZE (SR10620): [`orient_rgba`], or [`Error::OutOfMemory`]; pixels short of `w x h` are [`Error::Truncated`].
pub fn try_orient_rgba(w: u32, h: u32, rgba: &[u8], o: u8) -> Result<(u32, u32, Vec<u8>), Error> {
    let budget = Budget::new(0, u64::MAX, 0); // as large as the picture the caller holds
    if !(2..=8).contains(&o) {
        return Ok((w, h, budget.copied(rgba)?));
    }
    if (w as u64 * h as u64).checked_mul(4).is_none_or(|n| n > rgba.len() as u64) {
        return Err(Error::Truncated);
    }
    let (w, h) = (w as usize, h as usize);
    let mut out = budget.zeroed(rgba.len())?;
    let ow = if o >= 5 { h } else { w };
    for y in 0..h {
        for x in 0..w {
            // (x, y) in the stored image goes to (dx, dy) in the displayed one.
            let (dx, dy) = match o {
                2 => (w - 1 - x, y),
                3 => (w - 1 - x, h - 1 - y),
                4 => (x, h - 1 - y),
                5 => (y, x),
                6 => (h - 1 - y, x),
                7 => (h - 1 - y, w - 1 - x),
                _ => (y, w - 1 - x), // 8
            };
            let s = (y * w + x) * 4;
            let d = (dy * ow + dx) * 4;
            out[d..d + 4].copy_from_slice(&rgba[s..s + 4]);
        }
    }
    Ok(if o >= 5 { (h as u32, w as u32, out) } else { (w as u32, h as u32, out) })
}

/// Integer non-premultiplied `src-over` of one straight-RGBA pixel onto another — libwebp
/// `anim_decode.c` `BlendPixelNonPremult` and Blink `ImageFrame::BlendSrcOverDstRaw`, bit for bit:
/// `dst_factor = dst_a * (256 - src_a) >> 8`, `out_a = src_a + dst_factor`, each colour channel
/// `(src * src_a + dst * dst_factor) * floor(2^24 / out_a) >> 24`. A fully transparent source leaves
/// the destination as it is. Shared by animated WebP (`ANMF` blend) and APNG (`APNG_BLEND_OP_OVER`).
pub fn blend_nonpremult(src: [u8; 4], dst: [u8; 4]) -> [u8; 4] {
    let sa = src[3] as u32;
    if sa == 0 {
        return dst;
    }
    let dfa = (dst[3] as u32 * (256 - sa)) >> 8;
    let ba = sa + dfa;
    let scale = (1u32 << 24) / ba;
    let ch = |s: u8, d: u8| (((s as u32 * sa + d as u32 * dfa) as u64 * scale as u64) >> 24) as u8;
    [ch(src[0], dst[0]), ch(src[1], dst[1]), ch(src[2], dst[2]), ba as u8]
}

/// Float `src-over` of one straight-RGBA pixel onto another, the way Chromium's PNG path (Skia's
/// `SkPngRustCodec`, blending through `SkRasterPipeline` in single precision) composites
/// `APNG_BLEND_OP_OVER`, operation for operation: bytes load as `c * (1/255)`, both pixels are
/// premultiplied, `out = src + dst * (1 - src_a)`, unpremultiplied by multiplying with `1 / out_a`,
/// and each channel stores as `v * 255` rounded half-to-even (`_mm_cvtps_epi32`). It is NOT Blink's
/// WebP integer blend ([`blend_nonpremult`]): the oracle tells the two apart (APNG frames blended over
/// translucent pixels differ by up to 26 between them), and the rounding details were fixed against
/// 14 452 distinct (source, destination) pairs Chromium blended in the APNG corpus, all equal.
pub fn blend_srcover_f32(src: [u8; 4], dst: [u8; 4]) -> [u8; 4] {
    const R255: f32 = 1.0 / 255.0;
    let ld = |c: u8| c as f32 * R255;
    let (sa, da) = (ld(src[3]), ld(dst[3]));
    let inv = 1.0 - sa;
    let oa = sa + da * inv;
    if oa <= 0.0 {
        return [0, 0, 0, 0];
    }
    let scale = 1.0 / oa;
    // Round half to even in f32: adding 2^23 leaves no fraction bits (valid for 0 <= v <= 255).
    let to8 = |v: f32| ((v.clamp(0.0, 1.0) * 255.0 + 8_388_608.0) - 8_388_608.0) as u8;
    let ch = |s: u8, d: u8| to8((ld(s) * sa + ld(d) * da * inv) * scale);
    [ch(src[0], dst[0]), ch(src[1], dst[1]), ch(src[2], dst[2]), to8(oa)]
}

/// Map a "number of plays" field (APNG `num_plays`, WebP ANIM `Loop Count`: 0 = forever) onto
/// [`Image::loop_count`]'s GIF meaning (extra repetitions, `Some(0)` = forever) the way Blink does:
/// 0 -> forever, 1 -> play once (`None`), n -> `n - 1` repetitions.
pub(crate) fn loop_from_plays(plays: u32) -> Option<u16> {
    match plays {
        0 => Some(0),
        1 => None,
        n => Some((n - 1).min(u16::MAX as u32) as u16),
    }
}

/// Check claimed dimensions and return the RGBA byte length, or refuse.
pub(crate) fn rgba_len(width: u32, height: u32) -> Result<usize, Error> {
    sides(width, height)?;
    if (width as u64) * (height as u64) > MAX_PIXELS {
        return Err(Error::TooLarge);
    }
    Ok(width as usize * height as usize * 4)
}

/// The sides alone, of a picture that is never held whole.
pub(crate) fn sides(width: u32, height: u32) -> Result<(), Error> {
    if width == 0 || height == 0 {
        return Err(Error::Malformed("zero dimension"));
    }
    if width > MAX_DIM || height > MAX_DIM { Err(Error::TooLarge) } else { Ok(()) }
}

/// A whole-slice [`inflate::ByteSource`].
pub(crate) struct SliceSource<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> SliceSource<'a> {
    pub(crate) fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }
}

impl inflate::ByteSource for SliceSource<'_> {
    #[inline]
    fn next(&mut self) -> Option<u8> {
        let b = self.data.get(self.pos).copied();
        self.pos += 1;
        b
    }
}

/// A [`inflate::Sink`] that keeps the first `cap` bytes and refuses the next, which stops the inflater there
/// (PIXELSIZE SR10621: it dropped the excess and went on, to 512 MiB).
struct CappedSink<'b> {
    out: Vec<u8>,
    cap: usize,
    budget: &'b Budget,
    paid: usize,
    over: bool,
}

impl inflate::Sink for CappedSink<'_> {
    #[inline]
    fn push(&mut self, byte: u8) -> Result<(), ()> {
        if self.out.len() >= self.cap {
            return Err(());
        }
        if self.out.len() >= self.paid {
            if self.budget.spend(4096 * cost::DEFLATE_OUT).is_err() {
                self.over = true;
                return Err(());
            }
            self.paid += 4096;
        }
        self.out.push(byte);
        Ok(())
    }
}

/// Inflate one zlib stream (RFC 1950) into at most `cap` bytes, through the ONE inflater
/// ([`inflate::zlib_inflate`]) the kernel also uses. A stream that ends within `cap` has its Adler-32 checked; one with
/// more is stopped at the first byte past it and answers its first `cap` (libpng's "extra compressed data"), so a caller
/// that must tell the two apart passes one more than it wants. What is reserved is held to what `data` can inflate to.
#[cfg(any(test, feature = "host"))]
pub fn zlib_decompress(data: &[u8], cap: usize) -> Result<Vec<u8>, Error> {
    zlib_within(data, cap, &Budget::for_host())
}

pub(crate) fn zlib_within(data: &[u8], cap: usize, budget: &Budget) -> Result<Vec<u8>, Error> {
    budget.take(inflate::WINDOW as u64)?;
    let mut src = Metered::new(SliceSource::new(data), budget);
    let mut sink = CappedSink { out: budget.empty(cap.min(inflate::most_from(data.len())))?, cap, budget, paid: 0, over: false };
    let r = inflate::zlib_inflate(&mut src, &mut sink);
    budget.give(inflate::WINDOW as u64);
    let e = match r {
        _ if src.over.is_some() || sink.over => src.over.unwrap_or(Over(budget.go_on().err().map_or(Limit::Work, |o| o.0))).into(),
        Err(inflate::InflateError::OutOfMemory) => Error::OutOfMemory,
        // `CappedSink` refuses a byte it can pay for when it is full.
        Ok(_) | Err(inflate::InflateError::SinkRejected) => return Ok(sink.out),
        Err(e) => Error::Inflate(e),
    };
    budget.free(sink.out);
    Err(e)
}

/// Bytes of DEFLATE charged to `budget` before they are read, whatever they make (a block of nothing is ten bits). When it
/// has no more the bytes end, and `over` says so.
pub struct Metered<'b, S> {
    src: S,
    paid: u32,
    budget: &'b Budget,
    pub over: Option<Over>,
}

impl<'b, S> Metered<'b, S> {
    pub fn new(src: S, budget: &'b Budget) -> Self {
        Metered { src, paid: 0, budget, over: None }
    }
}

impl<S: inflate::ByteSource> inflate::ByteSource for Metered<'_, S> {
    #[inline]
    fn next(&mut self) -> Option<u8> {
        if self.paid == 0 {
            if let Err(e) = self.budget.spend(4096 * cost::DEFLATE_IN) {
                self.over = Some(e);
                return None;
            }
            self.paid = 4096;
        }
        self.paid -= 1;
        self.src.next()
    }
}

/// Read a big-endian u32 at `i` (caller has bounds-checked).
#[inline]
pub(crate) fn be32(b: &[u8], i: usize) -> u32 {
    u32::from_be_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}
#[inline]
pub(crate) fn le32(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}
#[inline]
pub(crate) fn le16(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}

/// OPENERS (rmbp-ledger B379) — the MIME type of an image file, from its bytes, for the kernel's type table
/// (`fs/filetype.rs`) and any ring-3 caller: the SAME magic [`sniff`] decodes by, so the type and the decoder
/// cannot disagree. BMP is held to more than its two-byte `BM`: the BITMAPFILEHEADER's two reserved words are zero
/// and the DIB header that follows has a size the format defines (BITMAPCOREHEADER 12, OS/2 2.x 16 and 64,
/// BITMAPINFOHEADER 40, V2 52, V3 56, V4 108, V5 124) — a text file that starts "BM" is not an image. Pure.
pub fn mime_of(bytes: &[u8]) -> Option<&'static str> {
    let Some(format) = sniff(bytes) else {
        return raw::mime_of(bytes); // RAWCORE (B444): image/x-sony-arw or image/tiff
    };
    Some(match format {
        Format::Png => "image/png",
        Format::Jpeg => "image/jpeg",
        Format::Gif => "image/gif",
        Format::Bmp => {
            let dib = bytes.get(14..18).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))?;
            if bytes.get(6..10)? != [0, 0, 0, 0] || !matches!(dib, 12 | 16 | 40 | 52 | 56 | 64 | 108 | 124) {
                return None;
            }
            "image/bmp"
        }
        Format::Qoi => "image/qoi",
        Format::WebP => "image/webp",
        #[cfg(feature = "svg")]
        Format::Svg => "image/svg+xml",
    })
}

/// PDFICC (SR358): the largest embedded ICC profile kept (a 33^4 CMYK lut16 profile is about 1.4 MB).
pub const ICC_MAX: usize = 8 << 20;

impl Image {
    /// PDFICC (SR358): the same image carrying the embedded profile `icc` (see [`Image::icc`]).
    pub(crate) fn with_icc(mut self, icc: Option<Vec<u8>>) -> Self {
        self.icc = icc;
        self
    }
}

// ---- VUGPHOTOCROPMETA (SR582): the PNG text chunks on the decoded image (named block) ----

impl Image {
    /// VUGPHOTOCROPMETA (SR582): the same image carrying the file's tEXt pairs `text` (see [`Image::text`]).
    pub(crate) fn with_text(mut self, text: Vec<(String, String)>) -> Self {
        self.text = text;
        self
    }
}
