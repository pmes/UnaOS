// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! JPEG decoder — ITU-T T.81 (ISO/IEC 10918-1), JFIF 1.02, EXIF 2.3 orientation.
//!
//! Covered: the marker syntax (B.1); DQT 8- and 16-bit tables (B.2.4.1); DHT (B.2.4.2) with the
//! canonical code generation of Annex C; SOF0 baseline, SOF1 extended-sequential Huffman (8-bit
//! precision) and SOF2 progressive Huffman (B.2.2); SOS (B.2.3) interleaved and non-interleaved, with
//! the MCU / block ordering of A.2; DRI + RSTn restart intervals (B.2.4.4, F.1.2.3); sequential
//! Huffman decoding of DC/AC (F.2.2); progressive spectral selection AND successive approximation —
//! DC first/refine, AC first/refine with EOB runs (G.1.2); any sampling factors 1..4 (A.1.1).
//!
//! Reconstruction follows the IJG reference so a browser built on libjpeg-turbo is matched closely:
//!   * IDCT: the IJG "islow" integer algorithm (Loeffler–Ligtenberg–Moschytz, 13-bit constants, 2 extra
//!     bits through pass 1, final descale by 18 bits with rounding, clamp to 0..255). Its precision is
//!     that of IEEE 1180-1990's accuracy test, which islow passes; it is bit-exact with libjpeg-turbo's
//!     C and SIMD islow paths.
//!   * Chroma upsampling: libjpeg's "fancy" triangle filters for h2v1, h2v2 and h1v2 are yuv_core's ONE `fancy` kernel
//!     with libjpeg's bias (YUVFANCY SR369); other ratios are replicated (box). Edge samples replicate (libjpeg's context rows).
//!   * Colour (JFIF §7 / T.871): YCbCr → RGB (and YCCK's YCC) is yuv_core's ONE `to_rgba` loop over the
//!     upsampled planes with libjpeg's 16-bit table `JFIF` (JPEGCOLOURONE SR348). 1 component =
//!     greyscale. 3 components with an Adobe APP14 transform=0, or ids 'R','G','B' = RGB untouched.
//!     4 components = Adobe CMYK (transform 0) or YCCK (transform 2), stored inverted as Photoshop
//!     writes it, converted naively `R = C·K/255` (no ICC).
//!   * A scaled decode (JPEG-DCT-SCALE SR1489, [`decode_scaled`]): the IJG's reduced-size IDCTs (libjpeg 6b
//!     `jidctred.c`: 4x4, 2x2, 1x1) in `jpeg/scaled.rs`, each component made at the output's resolution.
//!   * EXIF orientation (APP1 "Exif", TIFF IFD0 tag 0x0112) is READ into `Image::orientation`; it is
//!     applied only when the caller asks ([`crate::Image::apply_orientation`]).
//!
//! NOT decoded (refused by name): arithmetic coding (SOF9..11, SOF13..15), lossless (SOF3, SOF7, SOF11,
//! SOF15), hierarchical (SOF5..7, DHP/EXP), 12-bit precision, DNL-defined height. An ICC profile (APP2 ICC_PROFILE) is surfaced as `Image::icc`, never
//! applied. A truncated scan is refused rather than shown partially.

use alloc::vec::Vec;

use crate::budget::Limit;
use crate::source::Feed;
use crate::reduce::Small;
use crate::{Budget, Error, Image, cost};

/// JPEG-DCT-SCALE (SR1489): the reduced IDCTs and the scaled reconstruction.
mod scaled;
/// PIXELSIZE (SR10620): a picture made smaller while it is read.
pub(crate) mod reduced;

/// Zig-zag index → natural (row-major) position (Figure A.6).
const ZIGZAG: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20, 13, 6, 7, 14, 21,
    28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59, 52, 45, 38, 31, 39, 46, 53, 60, 61,
    54, 47, 55, 62, 63,
];

const LOOKUP_BITS: u32 = 9;

// Annex K.3 typical Huffman tables — installed in slots 0 (luminance) and 1 (chrominance) before any
// DHT, as the IJG library does, so a Motion-JPEG frame (which omits DHT, AVI1) decodes.
const K3_DC_LUM_BITS: [u8; 16] = [0, 1, 5, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0];
const K3_DC_CHR_BITS: [u8; 16] = [0, 3, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0];
const K3_DC_VALS: [u8; 12] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11];
const K3_AC_LUM_BITS: [u8; 16] = [0, 2, 1, 3, 3, 2, 4, 3, 5, 5, 4, 4, 0, 0, 1, 0x7d];
const K3_AC_LUM_VALS: [u8; 162] = [
    0x01, 0x02, 0x03, 0x00, 0x04, 0x11, 0x05, 0x12, 0x21, 0x31, 0x41, 0x06, 0x13, 0x51, 0x61, 0x07, 0x22, 0x71,
    0x14, 0x32, 0x81, 0x91, 0xa1, 0x08, 0x23, 0x42, 0xb1, 0xc1, 0x15, 0x52, 0xd1, 0xf0, 0x24, 0x33, 0x62, 0x72,
    0x82, 0x09, 0x0a, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x34, 0x35, 0x36, 0x37,
    0x38, 0x39, 0x3a, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4a, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59,
    0x5a, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69, 0x6a, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7a, 0x83,
    0x84, 0x85, 0x86, 0x87, 0x88, 0x89, 0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a, 0xa2, 0xa3,
    0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba, 0xc2, 0xc3,
    0xc4, 0xc5, 0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe1, 0xe2,
    0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea, 0xf1, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8, 0xf9, 0xfa,
];
const K3_AC_CHR_BITS: [u8; 16] = [0, 2, 1, 2, 4, 4, 3, 4, 7, 5, 4, 4, 0, 1, 2, 0x77];
const K3_AC_CHR_VALS: [u8; 162] = [
    0x00, 0x01, 0x02, 0x03, 0x11, 0x04, 0x05, 0x21, 0x31, 0x06, 0x12, 0x41, 0x51, 0x07, 0x61, 0x71, 0x13, 0x22,
    0x32, 0x81, 0x08, 0x14, 0x42, 0x91, 0xa1, 0xb1, 0xc1, 0x09, 0x23, 0x33, 0x52, 0xf0, 0x15, 0x62, 0x72, 0xd1,
    0x0a, 0x16, 0x24, 0x34, 0xe1, 0x25, 0xf1, 0x17, 0x18, 0x19, 0x1a, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x35, 0x36,
    0x37, 0x38, 0x39, 0x3a, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4a, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58,
    0x59, 0x5a, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69, 0x6a, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7a,
    0x82, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89, 0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a,
    0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba,
    0xc2, 0xc3, 0xc4, 0xc5, 0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda,
    0xe2, 0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8, 0xf9, 0xfa,
];

/// A Huffman table in decoding form (Annex C + F.2.2.3), with a `LOOKUP_BITS` fast table.
struct Huffman {
    /// `(code length, value)` for every `LOOKUP_BITS`-bit prefix; length 0 = take the slow path.
    fast: Vec<(u8, u8)>,
    maxcode: [i32; 18],
    valptr: [i32; 17],
    mincode: [i32; 17],
    vals: Vec<u8>,
}

impl Huffman {
    fn new(bits: &[u8; 16], vals: &[u8], budget: &Budget) -> Result<Self, Error> {
        budget.spend(cost::JPEG_TABLE)?;
        let mut fast = budget.filled(1 << LOOKUP_BITS, (0u8, 0u8))?;
        let mut maxcode = [-1i32; 18];
        let mut valptr = [0i32; 17];
        let mut mincode = [0i32; 17];
        let mut code = 0i32;
        let mut k = 0usize;
        for l in 1..=16usize {
            let n = bits[l - 1] as usize;
            if n > 0 {
                valptr[l] = k as i32;
                mincode[l] = code;
                for _ in 0..n {
                    if l as u32 <= LOOKUP_BITS {
                        let shift = LOOKUP_BITS - l as u32;
                        let base = (code as usize) << shift;
                        for j in 0..(1usize << shift) {
                            if let Some(e) = fast.get_mut(base + j) {
                                *e = (l as u8, *vals.get(k).ok_or(Error::Malformed("DHT"))?);
                            }
                        }
                    }
                    code += 1;
                    k += 1;
                }
                maxcode[l] = code - 1;
                if code > (1 << l) {
                    return Err(Error::Malformed("DHT over-subscribed"));
                }
            }
            code <<= 1;
        }
        maxcode[17] = i32::MAX;
        if k > vals.len() {
            return Err(Error::Malformed("DHT"));
        }
        Ok(Huffman { fast, maxcode, valptr, mincode, vals: budget.copied(&vals[..k])? })
    }

    /// `t` in `slot`, and what was there given back.
    fn put(slot: &mut Option<Huffman>, t: Huffman, budget: &Budget) {
        if let Some(old) = slot.replace(t) {
            budget.free(old.fast);
            budget.free(old.vals);
        }
    }
}

/// The entropy-coded-segment bit reader: removes 0xFF00 stuffing, stops at a marker and then feeds
/// zero bits (F.2.2.5's behaviour at a marker).
struct Bits<'f, 'a> {
    d: &'f mut Feed<'a>,
    pos: usize,
    buf: u64,
    n: u32,
    at_marker: bool,
    /// PIXELSIZE (SR10622): how many of the `n` bits are the zeros fed at a marker, all after the file's own.
    pad: u32,
}

impl<'f, 'a> Bits<'f, 'a> {
    fn new(d: &'f mut Feed<'a>, pos: usize) -> Self {
        Bits { d, pos, buf: 0, n: 0, at_marker: false, pad: 0 }
    }

    #[inline]
    fn fill(&mut self) {
        while self.n <= 56 {
            let mut b = 0u8;
            if !self.at_marker {
                match self.d.get(self.pos) {
                    None => self.at_marker = true,
                    Some(0xFF) => {
                        if self.d.get(self.pos + 1) == Some(0) {
                            b = 0xFF;
                            self.pos += 2;
                        } else {
                            self.at_marker = true;
                        }
                    }
                    Some(x) => {
                        b = x;
                        self.pos += 1;
                    }
                }
            }
            self.buf |= (b as u64) << (56 - self.n);
            self.n += 8;
            self.pad += if self.at_marker { 8 } else { 0 };
        }
    }

    /// PIXELSIZE (SR10622): the segment's own bits are all used, and a marker (or the file's end) stands where more would be.
    #[inline]
    fn dry(&mut self) -> bool {
        if self.n <= self.pad && !self.at_marker {
            self.fill();
        }
        self.at_marker && self.n <= self.pad
    }

    #[inline]
    fn bits(&mut self, k: u32) -> u32 {
        if k == 0 {
            return 0;
        }
        if self.n < k {
            self.fill();
        }
        let v = (self.buf >> (64 - k)) as u32;
        self.buf <<= k;
        self.n -= k;
        v
    }

    #[inline]
    fn bit(&mut self) -> u32 {
        self.bits(1)
    }

    /// Receive `s` bits and sign-extend them (F.2.2.1 EXTEND).
    #[inline]
    fn receive_extend(&mut self, s: u32) -> i32 {
        if s == 0 {
            return 0;
        }
        let v = self.bits(s) as i32;
        if v < (1 << (s - 1)) { v - (1 << s) + 1 } else { v }
    }

    #[inline]
    fn decode(&mut self, h: &Huffman) -> Result<u8, Error> {
        if self.n < 16 {
            self.fill();
        }
        let peek = (self.buf >> (64 - LOOKUP_BITS)) as usize;
        let (l, v) = h.fast[peek];
        if l != 0 {
            self.buf <<= l;
            self.n -= l as u32;
            return Ok(v);
        }
        let p16 = (self.buf >> 48) as i32;
        for l in (LOOKUP_BITS as usize + 1)..=16 {
            let code = p16 >> (16 - l);
            if code <= h.maxcode[l] {
                self.buf <<= l;
                self.n -= l as u32;
                let i = h.valptr[l] + code - h.mincode[l];
                return h.vals.get(i as usize).copied().ok_or(Error::Malformed("huffman code"));
            }
        }
        Err(Error::Malformed("huffman code"))
    }

    /// F.1.2.3: byte-align and consume RSTn. False (PIXELSIZE SR10622) when no interval starts here: the scan is over, and
    /// what it did not send stays as it was.
    fn restart(&mut self) -> bool {
        self.reset();
        let mut p = self.pos;
        let mut more = false;
        while let Some((a, b)) = pair(self.d, p) {
            more = a == 0xFF && (0xD0..=0xD7).contains(&b);
            if more || a == 0xFF && b != 0 && b != 0xFF {
                break; // RSTn, or some other marker: the stream is short.
            }
            p += 1;
        }
        self.pos = if more { p + 2 } else if p + 1 < self.d.len() { p } else { self.d.len() };
        self.at_marker = !more;
        more
    }

    /// The scan is read: the position of the marker that ends it, or an error when the file ended inside it.
    fn end(&mut self) -> Result<usize, Error> {
        let p = next_marker(self.d, self.pos);
        if p + 1 >= self.d.len() && self.at_marker && self.pos >= self.d.len() { Err(Error::Truncated) } else { Ok(p) }
    }

    /// Byte position of the first byte not yet handed to the bit buffer — at a marker, the 0xFF.
    fn reset(&mut self) {
        self.buf = 0;
        self.n = 0;
        self.pad = 0;
        self.at_marker = false;
    }
}

#[derive(Clone, Default)]
struct Component {
    id: u8,
    h: usize,
    v: usize,
    tq: usize,
    /// Blocks per line / column covering the component (A.2.2's non-interleaved count).
    bw: usize,
    bh: usize,
    /// Blocks per line / column padded to whole MCUs (storage).
    pbw: usize,
    pbh: usize,
    /// Downsampled dimensions in samples (A.1.1).
    cw: usize,
    ch: usize,
    coefs: Vec<i16>,
    dc_pred: i32,
    td: usize,
    ta: usize,
    /// JPEG-DCT-SCALE (SR1489): a scaled baseline decode stores only the coefficients its reduced IDCT reads (their
    /// natural indices, in order); empty: all 64 (the full decode, and every progressive decode).
    keep: Vec<u8>,
    /// Samples per block side this component's IDCT makes (8: the full IDCT), and the samples per block side each
    /// axis needs (kx, ky <= k: an axis that needs fewer is box-averaged down after the IDCT).
    k: usize,
    kxy: (usize, usize),
    /// With a compact store: every coefficient of the blocks the picture's edge cuts (the last block column, then the
    /// last block row), so the edge is made by the full IDCT (scaled.rs).
    edge: Vec<i16>,
    /// PIXELSIZE (SR10620): the rows of blocks `coefs` holds, `from..to`. What is not held of a progressive file is
    /// remembered here as one bit a coefficient, "not zero", which is all its refinement scans ask of it.
    from: usize,
    to: usize,
    seen: Vec<u64>,
}

impl Component {
    /// This one without what it stores.
    fn shape(&self) -> Component {
        Component { coefs: Vec::new(), keep: Vec::new(), edge: Vec::new(), seen: Vec::new(), ..*self }
    }

    /// Where block (bx, by) sits in `edge`, if the picture's edge cuts it.
    fn edge_slot(&self, bx: usize, by: usize) -> Option<usize> {
        if self.cw % 8 != 0 && bx + 1 == self.bw && by < self.bh {
            Some(by)
        } else if self.ch % 8 != 0 && by + 1 == self.bh && bx < self.bw {
            Some(self.bh + bx)
        } else {
            None
        }
    }
}

struct Frame<'b> {
    width: usize,
    height: usize,
    progressive: bool,
    comps: Vec<Component>,
    hmax: usize,
    vmax: usize,
    mcux: usize,
    mcuy: usize,
    /// JPEG-DCT-SCALE (SR1489): the decode is at 1/scale (1: the full decode).
    scale: usize,
    /// PIXELSIZE (SR10620): not 0: the file is to be read again for every so many rows of MCUs ([`Want::Band`]).
    band: usize,
    budget: &'b Budget,
}

/// What a parse is for: the full decode, a scaled one within its limits, or one made smaller as it is read (`reduced.rs`).
#[derive(Clone, Copy)]
enum Want {
    Full,
    Scaled { at_least: (u32, u32), limits: ScaleLimits },
    Reduced { show: (u32, u32), bands: bool },
    /// PIXELSIZE (SR10620): the coefficients of these rows of MCUs.
    Band { from: usize, to: usize },
}

/// JPEG-DCT-SCALE (SR1489): what a scaled decode may hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScaleLimits {
    /// The coefficient buffers' bytes at most (refused as `TooLarge` before they are allocated).
    pub max_coef_bytes: u64,
    /// The output's pixels at most.
    pub max_out_pixels: u64,
}

/// A scaled decode: the picture at 1/`denom` of the file's size.
#[derive(Clone, Debug, PartialEq)]
pub struct Scaled {
    pub image: Image,
    pub denom: u32,
}

/// THE scale choice: the largest of 8, 4, 2, 1 whose ceil-divided size still covers `at_least` in both axes (1 when
/// none does).
pub fn scale_for(width: u32, height: u32, at_least: (u32, u32)) -> u32 {
    for s in [8u32, 4, 2] {
        if width.div_ceil(s) >= at_least.0 && height.div_ceil(s) >= at_least.1 {
            return s;
        }
    }
    1
}

fn be16(b: &[u8], i: usize) -> Result<usize, Error> {
    if i + 2 > b.len() {
        return Err(Error::Truncated);
    }
    Ok(((b[i] as usize) << 8) | b[i + 1] as usize)
}

/// [`decode_within`] in a host's room: see [`crate::decode`].
#[cfg(any(test, feature = "host"))]
pub fn decode(data: &[u8]) -> Result<Image, Error> {
    decode_within(data, &Budget::for_host())
}

/// Decode a JPEG file to RGBA8, within `budget` (PIXELSIZE SR10620).
pub fn decode_within(data: &[u8], budget: &Budget) -> Result<Image, Error> {
    let mut p = parse(&mut Feed::new(&data, budget)?, Want::Full, budget)?;
    let mut img = reconstruct(&mut p.frame, &p.qt, p.adobe, p.jfif)?;
    img.orientation = p.orientation; img.icc = icc_join(p.icc, budget)?; img.text = p.text; // VUGPHOTOCROPMETAITXT (SR614)
    Ok(img)
}

/// JPEG-DCT-SCALE (SR1489): decode at 1/2, 1/4 or 1/8 of the file's size, the smallest that still covers `at_least`
/// ([`scale_for`]), through the reduced IDCTs (`scaled.rs`): the same parse, guards and refusals as [`decode`], the
/// same orientation, ICC and text facts. At 1/1 it IS [`decode`]. A baseline file keeps only the coefficients the
/// reduced IDCT reads; a progressive one keeps them all (its refinement scans read their history).
#[cfg(any(test, feature = "host"))]
pub fn decode_scaled(data: &[u8], at_least: (u32, u32), limits: ScaleLimits) -> Result<Scaled, Error> {
    decode_scaled_within(data, at_least, limits, &Budget::for_host())
}

/// [`decode_scaled`] within `budget` too.
pub fn decode_scaled_within(data: &[u8], at_least: (u32, u32), limits: ScaleLimits, budget: &Budget) -> Result<Scaled, Error> {
    let mut p = parse(&mut Feed::new(&data, budget)?, Want::Scaled { at_least, limits }, budget)?;
    let mut img = if p.frame.scale == 1 { reconstruct(&mut p.frame, &p.qt, p.adobe, p.jfif)? } else { scaled::reconstruct(&p.frame, &p.qt, p.adobe, p.jfif)? };
    img.orientation = p.orientation; img.icc = icc_join(p.icc, budget)?; img.text = p.text;
    Ok(Scaled { image: img, denom: p.frame.scale as u32 })
}

/// A parsed file: its frame with every scan's coefficients, its tables and its facts.
struct Parsed<'a> {
    frame: Frame<'a>,
    qt: [[u16; 64]; 4],
    adobe: Option<u8>,
    jfif: bool,
    orientation: u8,
    icc: Vec<(u8, Vec<u8>)>,
    text: Vec<(alloc::string::String, alloc::string::String)>,
    /// [`Want::Reduced`]'s picture and how many times smaller it is.
    made: Option<(Small, usize)>,
}

/// The marker walk both entries share.
fn parse<'a>(data: &mut Feed, want: Want, budget: &'a Budget) -> Result<Parsed<'a>, Error> {
    if data.len() < 4 || pair(data, 0) != Some((0xFF, 0xD8)) {
        return Err(Error::Malformed("jpeg SOI"));
    }
    budget.work(&[(data.len() as u64, cost::JPEG_IN)])?; // every byte is read once, whichever scan it is in
    let mut qt = [[0u16; 64]; 4];
    let mut dc_tabs: [Option<Huffman>; 4] = [
        Some(Huffman::new(&K3_DC_LUM_BITS, &K3_DC_VALS, budget)?),
        Some(Huffman::new(&K3_DC_CHR_BITS, &K3_DC_VALS, budget)?),
        None,
        None,
    ];
    let mut ac_tabs: [Option<Huffman>; 4] = [
        Some(Huffman::new(&K3_AC_LUM_BITS, &K3_AC_LUM_VALS, budget)?),
        Some(Huffman::new(&K3_AC_CHR_BITS, &K3_AC_CHR_VALS, budget)?),
        None,
        None,
    ];
    let mut frame: Option<Frame> = None;
    let mut restart = 0usize;
    let mut adobe: Option<u8> = None;
    let mut jfif = false;
    let mut orientation = 1u8; let mut icc: Vec<(u8, Vec<u8>)> = Vec::new(); let mut text = Vec::new(); // VUGPHOTOCROPMETAITXT (SR614): the COM `key NUL value` pairs
    let mut pos = 2usize;
    let mut eoi = false;
    let mut made = None;
    let mut seg: Vec<u8> = Vec::new();
    let mut work = 0u64; // PIXELSIZE (SR10622): the coefficients every refinement scan has looked at

    loop {
        // Find the next marker (fill bytes 0xFF are legal padding, B.1.1.2).
        while data.get(pos).is_some_and(|b| b != 0xFF) {
            pos += 1;
        }
        while data.get(pos) == Some(0xFF) {
            pos += 1;
        }
        let Some(m) = data.get(pos) else { break };
        pos += 1;
        match m {
            0xD8 | 0x01 | 0xD0..=0xD7 => continue,
            0xD9 => {
                eoi = true;
                break;
            }
            _ => {}
        }
        let len = pair(data, pos).map(|(a, b)| (a as usize) << 8 | b as usize).ok_or(Error::Truncated)?;
        if len < 2 || pos + len > data.len() {
            return Err(Error::Truncated);
        }
        if seg.capacity() < len {
            budget.free(core::mem::take(&mut seg));
            seg = budget.empty(len)?;
        }
        seg.resize(len - 2, 0);
        if data.copy(pos + 2, &mut seg) < len - 2 {
            return Err(Error::Truncated);
        }
        let seg = &seg[..];
        pos += len;
        match m {
            0xDB => {
                let mut i = 0;
                while i < seg.len() {
                    let pq = seg[i] >> 4;
                    let tq = (seg[i] & 15) as usize;
                    if tq > 3 {
                        return Err(Error::Malformed("DQT id"));
                    }
                    i += 1;
                    for k in 0..64 {
                        let v = if pq == 0 {
                            *seg.get(i + k).ok_or(Error::Truncated)? as u16
                        } else {
                            be16(seg, i + 2 * k)? as u16
                        };
                        qt[tq][ZIGZAG[k]] = v;
                    }
                    i += if pq == 0 { 64 } else { 128 };
                }
            }
            0xC4 => {
                let mut i = 0;
                while i < seg.len() {
                    if i + 17 > seg.len() {
                        return Err(Error::Truncated);
                    }
                    let tc = seg[i] >> 4;
                    let th = (seg[i] & 15) as usize;
                    if th > 3 || tc > 1 {
                        return Err(Error::Malformed("DHT id"));
                    }
                    let mut bits = [0u8; 16];
                    bits.copy_from_slice(&seg[i + 1..i + 17]);
                    let n: usize = bits.iter().map(|&b| b as usize).sum();
                    if i + 17 + n > seg.len() {
                        return Err(Error::Truncated);
                    }
                    let t = Huffman::new(&bits, &seg[i + 17..i + 17 + n], budget)?;
                    if tc == 0 {
                        Huffman::put(&mut dc_tabs[th], t, budget);
                    } else {
                        Huffman::put(&mut ac_tabs[th], t, budget);
                    }
                    i += 17 + n;
                }
            }
            0xDD => restart = be16(seg, 0)?,
            0xE0 => {
                if seg.starts_with(b"JFIF\0") {
                    jfif = true;
                }
            }
            0xE1 => { crate::png::xmp_packet(&mut text, seg, true, budget); // VUGPHOTOCROPMETAXMP (SR631): an XMP APP1 (`http://ns.adobe.com/xap/1.0/` NUL packet) read as ("XML:com.adobe.xmp", packet) into the one budget; an Exif APP1 below
                if seg.starts_with(b"Exif\0\0") {
                    if let Some(o) = exif_orientation(&seg[6..]) {
                        orientation = o;
                    }
                }
            }
            0xEE => {
                if seg.len() >= 12 && seg.starts_with(b"Adobe") {
                    adobe = Some(seg[11]);
                }
            }
            0xC0 | 0xC1 | 0xC2 => {
                if frame.is_some() {
                    return Err(Error::Malformed("second SOF"));
                }
                frame = Some(parse_sof(seg, m == 0xC2, want, budget)?);
            }
            0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF => {
                return Err(Error::Unsupported(match m {
                    0xC3 | 0xC7 | 0xCB | 0xCF => "jpeg lossless",
                    0xC9..=0xCB | 0xCD..=0xCF => "jpeg arithmetic coding",
                    _ => "jpeg hierarchical",
                }));
            }
            0xDA => {
                let f = frame.as_mut().ok_or(Error::Malformed("SOS before SOF"))?;
                if let Want::Reduced { show, bands } = want {
                    if reduced::streams(f, seg) {
                        let tabs = Tables { dc: &dc_tabs, ac: &ac_tabs, restart };
                        made = Some(reduced::stream(data, pos, seg, f, &tabs, &qt, (adobe, jfif), show)?);
                        break;
                    }
                    if f.comps[0].coefs.is_empty() {
                        reduced::store(f, show, bands)?;
                        if f.band > 0 {
                            break;
                        }
                    }
                    if reduced::passed_over(f, seg) {
                        pos = next_marker(data, pos);
                        continue;
                    }
                }
                if let Want::Band { from, to } = want && f.comps[0].coefs.is_empty() {
                    reduced::store_band(f, from, to)?;
                }
                pos = match want {
                    Want::Full => decode_scan::<false>(data, pos, seg, f, &dc_tabs, &ac_tabs, restart, &mut work)?,
                    _ => decode_scan::<true>(data, pos, seg, f, &dc_tabs, &ac_tabs, restart, &mut work)?,
                };
            }
            0xDC => return Err(Error::Unsupported("jpeg DNL")),
            0xE2 => icc_part(&mut icc, seg, budget)?, 0xFE => crate::png::text_chunk(&mut text, seg, budget), _ => {} // APPn, JPGn: skipped; VUGPHOTOCROPMETAITXT (SR614): a COM read by the tEXt rule (keyword NUL value), a plain comment dropped.
        }
    }
    budget.free(seg);
    let _ = eoi; // a missing EOI is tolerated once every scan has been read.
    let frame = frame.ok_or(Error::Malformed("no SOF"))?;
    for t in dc_tabs.into_iter().chain(ac_tabs).flatten() {
        budget.free(t.fast);
        budget.free(t.vals);
    }
    Ok(Parsed { frame, qt, adobe, jfif, orientation, icc, text, made })
}

fn parse_sof<'b>(seg: &[u8], progressive: bool, want: Want, budget: &'b Budget) -> Result<Frame<'b>, Error> {
    if seg.len() < 6 {
        return Err(Error::Truncated);
    }
    if seg[0] != 8 {
        return Err(Error::Unsupported("jpeg sample precision other than 8"));
    }
    let height = be16(seg, 1)?;
    let width = be16(seg, 3)?;
    let nc = seg[5] as usize;
    if height == 0 {
        return Err(Error::Unsupported("jpeg DNL height"));
    }
    if !(nc == 1 || nc == 3 || nc == 4) || seg.len() < 6 + 3 * nc {
        return Err(Error::Malformed("SOF components"));
    }
    let scale = match want {
        // Its output is counted when its size is chosen.
        Want::Reduced { .. } | Want::Band { .. } if width > 0 => 1,
        Want::Reduced { .. } | Want::Band { .. } => return Err(Error::Malformed("zero dimension")),
        Want::Full => {
            budget.canvas(width as u32, height as u32, 1)?;
            1
        }
        Want::Scaled { at_least, limits } => {
            // JPEG-DCT-SCALE (SR1489): the guard is on what is made: the scaled output (MAX_DIM, MAX_PIXELS, the
            // face's cap), then the coefficients below, before anything is allocated.
            let s = scale_for(width as u32, height as u32, at_least) as usize;
            let (ow, oh) = (width.div_ceil(s) as u32, height.div_ceil(s) as u32);
            crate::rgba_len(ow, oh)?;
            if ow as u64 * oh as u64 > limits.max_out_pixels {
                return Err(Error::TooLarge);
            }
            s
        }
    };
    let mut comps = Vec::new();
    for i in 0..nc {
        let b = &seg[6 + 3 * i..9 + 3 * i];
        let (h, v) = ((b[1] >> 4) as usize, (b[1] & 15) as usize);
        if !(1..=4).contains(&h) || !(1..=4).contains(&v) || b[2] > 3 {
            return Err(Error::Malformed("SOF sampling/table"));
        }
        comps.push(Component { id: b[0], h, v, tq: b[2] as usize, ..Default::default() });
    }
    let hmax = comps.iter().map(|c| c.h).max().unwrap();
    let vmax = comps.iter().map(|c| c.v).max().unwrap();
    let mcux = width.div_ceil(8 * hmax);
    let mcuy = height.div_ceil(8 * vmax);
    let mut coef_bytes = 0u64;
    for c in comps.iter_mut() {
        c.cw = (width * c.h).div_ceil(hmax);
        c.ch = (height * c.v).div_ceil(vmax);
        c.bw = c.cw.div_ceil(8);
        c.bh = c.ch.div_ceil(8);
        c.pbw = mcux * c.h;
        c.pbh = mcuy * c.v;
        c.to = c.pbh;
        c.k = 8;
        c.kxy = (8, 8);
        if scale > 1 {
            c.kxy = scaled::samples_per_block(c.h, c.v, hmax, vmax, scale);
            c.k = c.kxy.0.max(c.kxy.1);
            if !progressive {
                c.keep = scaled::kept(c.k);
            }
        }
        let per = if c.keep.is_empty() { 64 } else { c.keep.len() };
        coef_bytes += (c.pbw * c.pbh * per) as u64 * 2;
        if !c.keep.is_empty() && (c.cw % 8 != 0 || c.ch % 8 != 0) {
            coef_bytes += ((c.bw + c.bh) * 64) as u64 * 2;
        }
    }
    // JPEG-DCT-SCALE (SR1489): every component's coefficients sized, then refused whole before any is allocated.
    if let Want::Scaled { limits, .. } = want {
        if coef_bytes > limits.max_coef_bytes {
            return Err(Error::TooLarge);
        }
    }
    if let Want::Reduced { .. } | Want::Band { .. } = want {
        return Ok(Frame { width, height, progressive, comps, hmax, vmax, mcux, mcuy, scale, band: 0, budget });
    }
    if scale == 1 {
        budget.fits(peak(&comps, (width * height) as u64))?;
        budget.work(&[(samples(&comps) + (width * height * nc) as u64, cost::JPEG_SAMPLE)])?;
    }
    allocate(&mut comps, budget)?;
    Ok(Frame { width, height, progressive, comps, hmax, vmax, mcux, mcuy, scale, band: 0, budget })
}

/// The coefficient store of each component, by what it keeps.
fn allocate(comps: &mut [Component], budget: &Budget) -> Result<(), Error> {
    for c in comps.iter_mut() {
        let per = if c.keep.is_empty() { 64 } else { c.keep.len() };
        let n = c.pbw * (c.to - c.from) * per;
        if !c.keep.is_empty() && (c.cw % 8 != 0 || c.ch % 8 != 0) {
            let e = (c.bw + c.bh) * 64;
            c.edge = budget.filled(e, 0i16)?;
        }
        c.coefs = budget.filled(n, 0i16)?;
    }
    Ok(())
}

/// PIXELSIZE (SR10620): the most a full decode of `n` pixels holds at one moment, as [`reconstruct`] goes: the coefficients
/// not yet used (2 bytes each), the component's padded samples, the full-size planes made so far; at the end the RGBA
/// beside every plane.
fn peak(comps: &[Component], n: u64) -> u64 {
    let samples = |c: &Component| (c.pbw * c.pbh * 64) as u64;
    let mut coefs: u64 = comps.iter().map(|c| 2 * samples(c)).sum();
    let mut most = n * (comps.len() as u64 + 4);
    for (i, c) in comps.iter().enumerate() {
        most = most.max(coefs + samples(c) + n * i as u64);
        coefs -= 2 * samples(c);
        most = most.max(coefs + samples(c) + n * (i as u64 + 1));
    }
    most
}

/// PIXELSIZE (SR10622): what the refinement scans of one file may look at: every coefficient of every block 16 times over
/// (the finest progression refines each 13 times), and 64 for each byte of the file. An EOB run lets three bytes send a
/// scan over 32,767 blocks, so the bytes alone do not bound it.
/// (Each is charged to the budget's work beside.)
fn work_cap(f: &Frame, bytes: usize) -> u64 {
    samples(&f.comps) * 16 + bytes as u64 * 64
}

/// The coefficients (and samples) of whole blocks.
fn samples(comps: &[Component]) -> u64 {
    comps.iter().map(|c| (c.pbw * c.pbh * 64) as u64).sum()
}

/// Decode one scan's entropy-coded data. Returns the byte position of the marker that ends it.
#[allow(clippy::too_many_arguments)]
fn decode_scan<const COMPACT: bool>(
    data: &mut Feed,
    start: usize,
    seg: &[u8],
    f: &mut Frame,
    dc_tabs: &[Option<Huffman>; 4],
    ac_tabs: &[Option<Huffman>; 4],
    restart: usize,
    work: &mut u64,
) -> Result<usize, Error> {
    let ns = *seg.first().ok_or(Error::Truncated)? as usize;
    if ns == 0 || ns > 4 || seg.len() < 1 + 2 * ns + 3 {
        return Err(Error::Malformed("SOS"));
    }
    let mut sc: Vec<usize> = Vec::new();
    for i in 0..ns {
        let cid = seg[1 + 2 * i];
        let t = seg[2 + 2 * i];
        let ci = f.comps.iter().position(|c| c.id == cid).ok_or(Error::Malformed("SOS component"))?;
        f.comps[ci].td = (t >> 4) as usize & 3;
        f.comps[ci].ta = (t & 15) as usize & 3;
        sc.push(ci);
    }
    let ss = seg[1 + 2 * ns] as usize;
    let se = seg[2 + 2 * ns] as usize;
    let ah = (seg[3 + 2 * ns] >> 4) as u32;
    let al = (seg[3 + 2 * ns] & 15) as u32;
    if f.progressive {
        if se > 63 || ss > se || (ss == 0 && se != 0) || (ss > 0 && ns != 1) || al > 13 {
            return Err(Error::Malformed("SOS progression"));
        }
    } else if ss != 0 || se != 63 || ah != 0 || al != 0 {
        // Sequential: the parameters are fixed (B.2.3); be lenient about Se as libjpeg is.
    }
    let (ss, se) = if f.progressive { (ss, se) } else { (0, 63) };
    for &ci in &sc {
        let c = &f.comps[ci];
        // PIXELSIZE (SR10622): Ah means nothing in a sequential scan, which reads its DC table whatever Ah says.
        let need_dc = ss == 0 && (ah == 0 || !f.progressive);
        let need_ac = ss > 0 || !f.progressive;
        if need_dc && dc_tabs[c.td].is_none() || need_ac && ac_tabs[c.ta].is_none() {
            return Err(Error::Malformed("missing huffman table"));
        }
    }
    for c in f.comps.iter_mut() {
        c.dc_pred = 0;
    }

    let bytes = data.len();
    let mut br = Bits::new(data, start);
    let mut eobrun = 0u32;
    let single = ns == 1;
    let (units_x, units_y) = if single {
        let c = &f.comps[sc[0]];
        (c.bw, c.bh)
    } else {
        (f.mcux, f.mcuy)
    };
    let total = units_x * units_y;
    let empty = Huffman { fast: Vec::new(), maxcode: [0; 18], valptr: [0; 17], mincode: [0; 17], vals: Vec::new() };

    let progressive = f.progressive;
    let cap = work_cap(f, bytes);
    // What a block of this scan costs beside its own bits: an AC refinement walks its band.
    let refines = progressive && ss > 0 && ah > 0;
    let walk = if refines { (se - ss + if f.comps[sc[0]].seen.is_empty() { 9 } else { 41 }) as u64 } else { 0 };
    let decode_block = |c: &mut Component, br: &mut Bits, eobrun: &mut u32, bx: usize, by: usize| -> Result<(), Error> {
        let dct = dc_tabs[c.td].as_ref().unwrap_or(&empty);
        let act = ac_tabs[c.ta].as_ref().unwrap_or(&empty);
        let held = by >= c.from && by < c.to;
        if COMPACT && !(c.keep.is_empty() && held) {
            // JPEG-DCT-SCALE (SR1489): every coefficient is parsed; only those the reduced IDCT reads are kept.
            // (A progressive file's later scans add to what the scans before them left.)
            let mut blk = [0i16; 64];
            let at = by * c.pbw + bx;
            if refines && let Some(&(mut m)) = c.seen.get(at) {
                while m != 0 {
                    blk[m.trailing_zeros() as usize] = 1 << 14;
                    m &= m - 1;
                }
            }
            let off = at * c.keep.len();
            if progressive {
                for (j, &n) in c.keep.iter().enumerate() {
                    blk[n as usize] = c.coefs[off + j];
                }
            }
            block(&mut blk, &mut c.dc_pred, dct, act, br, eobrun, progressive, (ss, se, ah, al))?;
            for (j, &n) in c.keep.iter().enumerate() {
                c.coefs[off + j] = blk[n as usize];
            }
            if let Some(e) = c.edge_slot(bx, by).filter(|_| !c.edge.is_empty()) {
                c.edge[e * 64..e * 64 + 64].copy_from_slice(&blk);
            }
            if ss > 0 && let Some(m) = c.seen.get_mut(at) {
                ZIGZAG[ss..=se].iter().filter(|&&z| blk[z] != 0).for_each(|z| *m |= 1 << z);
            }
            return Ok(());
        }
        let off = ((by - c.from) * c.pbw + bx) * 64;
        block(&mut c.coefs[off..off + 64], &mut c.dc_pred, dct, act, br, eobrun, progressive, (ss, se, ah, al))
    };

    let mut done = 0usize;
    while done < total {
        if restart > 0 && done > 0 && done % restart == 0 {
            if !br.restart() {
                break;
            }
            eobrun = 0;
            for c in f.comps.iter_mut() {
                c.dc_pred = 0;
            }
        }
        crate::steps::tick(1 + walk);
        // PIXELSIZE (SR10622): a scan costs its data, not the picture. With its bits used up a block has nothing to add
        // (libjpeg leaves it alone too), so the walk goes on at the next restart interval; an EOB run in a first AC scan
        // changes no block, so it is stepped over whole.
        let next = if restart > 0 { (done / restart + 1).saturating_mul(restart).min(total) } else { total };
        if br.dry() {
            done = next;
            continue;
        }
        if eobrun > 0 && ah == 0 {
            let n = (eobrun as usize).min(next - done);
            eobrun -= n as u32;
            done += n;
            continue;
        }
        *work += walk;
        if *work > cap {
            return Err(Error::OverBudget(Limit::Work));
        }
        if walk > 0 {
            f.budget.spend(walk * cost::JPEG_WALK)?;
        }
        let (ux, uy) = (done % units_x, done / units_x);
        if ux == 0 {
            f.budget.go_on()?;
        }
        if single {
            decode_block(&mut f.comps[sc[0]], &mut br, &mut eobrun, ux, uy)?;
        } else {
            for &ci in &sc {
                let (h, v) = (f.comps[ci].h, f.comps[ci].v);
                for y in 0..v {
                    for x in 0..h {
                        decode_block(&mut f.comps[ci], &mut br, &mut eobrun, ux * h + x, uy * v + y)?;
                    }
                }
            }
        }
        done += 1;
    }
    br.end()
}

/// The bytes at `p` and after it.
fn pair(data: &mut Feed, p: usize) -> Option<(u8, u8)> {
    Some((data.get(p)?, data.get(p + 1)?))
}

/// The marker that ends a scan whose data stands at `p` (any RSTn the last interval left behind skipped).
fn next_marker(data: &mut Feed, mut p: usize) -> usize {
    while let Some((a, b)) = pair(data, p) {
        if a == 0xFF && b != 0 && b != 0xFF && !(0xD0..=0xD7).contains(&b) {
            break;
        }
        p += 1;
    }
    p
}

/// What a scan is decoded with.
struct Tables<'a> {
    dc: &'a [Option<Huffman>; 4],
    ac: &'a [Option<Huffman>; 4],
    restart: usize,
}

/// One block of one scan (F.2.2 sequential; G.1.2 progressive DC first/refine, AC first/refine): the body of the
/// scan's per-block decode, a function since JPEG-DCT-SCALE (SR1489) so the compact store calls the SAME code.
#[allow(clippy::too_many_arguments)]
#[inline(always)]
fn block(blk: &mut [i16], dc_pred: &mut i32, dct: &Huffman, act: &Huffman, br: &mut Bits, eobrun: &mut u32, progressive: bool, (ss, se, ah, al): (usize, usize, u32, u32)) -> Result<(), Error> {
    if !progressive {
        // F.2.2.1 / F.2.2.2
        let t = br.decode(dct)? as u32;
        if t > 11 {
            return Err(Error::Malformed("DC magnitude"));
        }
        *dc_pred = dc_pred.wrapping_add(br.receive_extend(t));
        blk[0] = *dc_pred as i16;
        let mut k = 1;
        while k < 64 {
            let rs = br.decode(act)?;
            let (r, s) = ((rs >> 4) as usize, (rs & 15) as u32);
            if s == 0 {
                if r == 15 {
                    k += 16;
                    continue;
                }
                break;
            }
            k += r;
            if k > 63 {
                return Err(Error::Malformed("AC run past 63"));
            }
            blk[ZIGZAG[k]] = br.receive_extend(s) as i16;
            k += 1;
        }
        return Ok(());
    }
    if ss == 0 {
        // G.1.2.1 DC
        if ah == 0 {
            let t = br.decode(dct)? as u32;
            if t > 11 {
                return Err(Error::Malformed("DC magnitude"));
            }
            *dc_pred = dc_pred.wrapping_add(br.receive_extend(t));
            blk[0] = (*dc_pred << al) as i16;
        } else if br.bit() != 0 {
            blk[0] |= (1 << al) as i16;
        }
        return Ok(());
    }
    if ah == 0 {
        // G.1.2.2 AC first
        if *eobrun > 0 {
            *eobrun -= 1;
            return Ok(());
        }
        let mut k = ss;
        while k <= se {
            let rs = br.decode(act)?;
            let (r, s) = ((rs >> 4) as usize, (rs & 15) as u32);
            if s != 0 {
                k += r;
                if k > 63 {
                    return Err(Error::Malformed("AC run past 63"));
                }
                blk[ZIGZAG[k]] = (br.receive_extend(s) * (1 << al)) as i16;
            } else if r == 15 {
                k += 15;
            } else {
                *eobrun = (1u32 << r) - 1;
                if r > 0 {
                    *eobrun += br.bits(r as u32);
                }
                break;
            }
            k += 1;
        }
        return Ok(());
    }
    // G.1.2.3 AC refinement (the IJG procedure).
    let p1: i16 = 1 << al;
    let m1: i16 = -1i16 << al;
    let mut k = ss;
    if *eobrun == 0 {
        while k <= se {
            let rs = br.decode(act)?;
            let mut r = (rs >> 4) as i32;
            let s = (rs & 15) as u32;
            let mut val: i16 = 0;
            if s != 0 {
                if s != 1 {
                    return Err(Error::Malformed("AC refine magnitude"));
                }
                val = if br.bit() != 0 { p1 } else { m1 };
            } else if r != 15 {
                *eobrun = 1u32 << r;
                if r > 0 {
                    *eobrun += br.bits(r as u32);
                }
                break;
            }
            while k <= se {
                let z = ZIGZAG[k];
                if blk[z] != 0 {
                    if br.bit() != 0 && (blk[z] & p1) == 0 {
                        blk[z] = blk[z].wrapping_add(if blk[z] >= 0 { p1 } else { m1 });
                    }
                } else {
                    r -= 1;
                    if r < 0 {
                        break;
                    }
                }
                k += 1;
            }
            if val != 0 && k <= se {
                blk[ZIGZAG[k]] = val;
            }
            k += 1;
        }
    }
    if *eobrun > 0 {
        while k <= se {
            let z = ZIGZAG[k];
            if blk[z] != 0 && br.bit() != 0 && (blk[z] & p1) == 0 {
                blk[z] = blk[z].wrapping_add(if blk[z] >= 0 { p1 } else { m1 });
            }
            k += 1;
        }
        *eobrun -= 1;
    }
    Ok(())
}

// ── Reconstruction ──────────────────────────────────────────────────────────────────────────────

const CONST_BITS: i32 = 13;
const PASS1_BITS: i32 = 2;
const FIX_0_298631336: i32 = 2446;
const FIX_0_390180644: i32 = 3196;
const FIX_0_541196100: i32 = 4433;
const FIX_0_765366865: i32 = 6270;
const FIX_0_899976223: i32 = 7373;
const FIX_1_175875602: i32 = 9633;
const FIX_1_501321110: i32 = 12299;
const FIX_1_847759065: i32 = 15137;
const FIX_1_961570560: i32 = 16069;
const FIX_2_053119869: i32 = 16819;
const FIX_2_562915447: i32 = 20995;
const FIX_3_072711026: i32 = 25172;

#[inline]
fn descale(x: i32, n: i32) -> i32 {
    x.wrapping_add(1 << (n - 1)) >> n
}

/// JPEG-DCT-SCALE (SR1489): every IDCT computes in wrapping i32 (`W`), as libjpeg's C does and as a release build
/// always did here: a hostile file's huge coefficients wrap instead of panicking a debug build (or a kernel), and a
/// well-formed file never comes near the edge (its output is the same bytes either way: the digest pin).
type W = core::num::Wrapping<i32>;
#[inline]
fn w(x: i32) -> W {
    core::num::Wrapping(x)
}

/// The IJG islow inverse DCT of one dequantized block, writing 8x8 samples at `out[stride]`.
fn idct_islow(coef: &[i16], q: &[u16; 64], out: &mut [u8], stride: usize) {
    let mut ws = [0i32; 64];
    for col in 0..8 {
        let dq = |r: usize| w(coef[r * 8 + col] as i32 * q[r * 8 + col] as i32);
        if (1..8).all(|r| coef[r * 8 + col] == 0) {
            let dc = (dq(0) << PASS1_BITS as usize).0;
            for r in 0..8 {
                ws[r * 8 + col] = dc;
            }
            continue;
        }
        let (z2, z3) = (dq(2), dq(6));
        let z1 = (z2 + z3) * w(FIX_0_541196100);
        let tmp2 = z1 + z3 * w(-FIX_1_847759065);
        let tmp3 = z1 + z2 * w(FIX_0_765366865);
        let (z2, z3) = (dq(0), dq(4));
        let tmp0 = (z2 + z3) << CONST_BITS as usize;
        let tmp1 = (z2 - z3) << CONST_BITS as usize;
        let (tmp10, tmp13, tmp11, tmp12) = (tmp0 + tmp3, tmp0 - tmp3, tmp1 + tmp2, tmp1 - tmp2);
        let (t0, t1, t2, t3) = odd(dq(7), dq(5), dq(3), dq(1));
        let n = CONST_BITS - PASS1_BITS;
        ws[col] = descale((tmp10 + t3).0, n);
        ws[7 * 8 + col] = descale((tmp10 - t3).0, n);
        ws[8 + col] = descale((tmp11 + t2).0, n);
        ws[6 * 8 + col] = descale((tmp11 - t2).0, n);
        ws[2 * 8 + col] = descale((tmp12 + t1).0, n);
        ws[5 * 8 + col] = descale((tmp12 - t1).0, n);
        ws[3 * 8 + col] = descale((tmp13 + t0).0, n);
        ws[4 * 8 + col] = descale((tmp13 - t0).0, n);
    }
    let clamp = |v: i32| -> u8 { v.wrapping_add(128).clamp(0, 255) as u8 };
    for row in 0..8 {
        let wr = &ws[row * 8..row * 8 + 8];
        let o = &mut out[row * stride..row * stride + 8];
        let n = CONST_BITS + PASS1_BITS + 3;
        if wr[1..].iter().all(|&v| v == 0) {
            let v = clamp(descale(wr[0], PASS1_BITS + 3));
            o.fill(v);
            continue;
        }
        let (z2, z3) = (w(wr[2]), w(wr[6]));
        let z1 = (z2 + z3) * w(FIX_0_541196100);
        let tmp2 = z1 + z3 * w(-FIX_1_847759065);
        let tmp3 = z1 + z2 * w(FIX_0_765366865);
        let tmp0 = (w(wr[0]) + w(wr[4])) << CONST_BITS as usize;
        let tmp1 = (w(wr[0]) - w(wr[4])) << CONST_BITS as usize;
        let (tmp10, tmp13, tmp11, tmp12) = (tmp0 + tmp3, tmp0 - tmp3, tmp1 + tmp2, tmp1 - tmp2);
        let (t0, t1, t2, t3) = odd(w(wr[7]), w(wr[5]), w(wr[3]), w(wr[1]));
        o[0] = clamp(descale((tmp10 + t3).0, n));
        o[7] = clamp(descale((tmp10 - t3).0, n));
        o[1] = clamp(descale((tmp11 + t2).0, n));
        o[6] = clamp(descale((tmp11 - t2).0, n));
        o[2] = clamp(descale((tmp12 + t1).0, n));
        o[5] = clamp(descale((tmp12 - t1).0, n));
        o[3] = clamp(descale((tmp13 + t0).0, n));
        o[4] = clamp(descale((tmp13 - t0).0, n));
    }
}

/// The islow odd part over inputs (x7, x5, x3, x1).
#[inline]
fn odd(t0: W, t1: W, t2: W, t3: W) -> (W, W, W, W) {
    let z1 = t0 + t3;
    let z2 = t1 + t2;
    let z3 = t0 + t2;
    let z4 = t1 + t3;
    let z5 = (z3 + z4) * w(FIX_1_175875602);
    let t0 = t0 * w(FIX_0_298631336);
    let t1 = t1 * w(FIX_2_053119869);
    let t2 = t2 * w(FIX_3_072711026);
    let t3 = t3 * w(FIX_1_501321110);
    let z1 = z1 * w(-FIX_0_899976223);
    let z2 = z2 * w(-FIX_2_562915447);
    let z3 = z3 * w(-FIX_1_961570560) + z5;
    let z4 = z4 * w(-FIX_0_390180644) + z5;
    (t0 + z1 + z3, t1 + z2 + z4, t2 + z2 + z3, t3 + z1 + z4)
}

/// One component's sample plane (padded to whole blocks), after the IDCT.
fn plane(c: &Component, q: &[u16; 64], budget: &Budget) -> Result<Vec<u8>, Error> {
    let stride = c.pbw * 8;
    let mut out = budget.zeroed(stride * c.pbh * 8)?;
    for by in 0..c.bh {
        for bx in 0..c.bw {
            let off = (by * c.pbw + bx) * 64;
            idct_islow(&c.coefs[off..off + 64], q, &mut out[by * 8 * stride + bx * 8..], stride);
        }
    }
    Ok(out)
}

/// Upsample a component plane to full resolution (`width x height`), libjpeg-fancy where it has a
/// fancy filter, replicated otherwise.
fn upsample(p: &[u8], c: &Component, f: &Frame) -> Result<Vec<u8>, Error> {
    let (w, h) = (f.width, f.height);
    let stride = c.pbw * 8;
    let (cw, ch) = (c.cw, c.ch);
    let (fx, fy) = (f.hmax / c.h, f.vmax / c.v);
    let mut out = f.budget.zeroed(w * h)?;
    let at = |x: usize, y: usize| -> i32 { p[y.min(ch - 1) * stride + x.min(cw - 1)] as i32 };
    if f.hmax % c.h != 0 || f.vmax % c.v != 0 {
        // Non-integral ratios (legal but exotic): nearest sample.
        for y in 0..h {
            for x in 0..w {
                out[y * w + x] = at(x * c.h / f.hmax, y * c.v / f.vmax) as u8;
            }
        }
        return Ok(out);
    }
    match (fx, fy) {
        (1, 1) => {
            for y in 0..h {
                out[y * w..y * w + w].copy_from_slice(&p[y * stride..y * stride + w]);
            }
        }
        (2, 1) | (1, 2) | (2, 2) => {
            // YUVFANCY (SR369): libjpeg's h2v1 / h1v2 / h2v2 fancy filters are yuv_core's one 9-3-3-1 (3-1) kernel with
            // libjpeg's bias: (8, 7) by column at h2v2, (1, 2) by column at h2v1 and by row at h1v2.
            let ss = ((fx - 1) as u32, (fy - 1) as u32);
            let bias = if fx == 2 && fy == 2 { (8, 7) } else { (1, 2) };
            for y in 0..h {
                for x in 0..w {
                    out[y * w + x] = yuv_core::fancy(p, stride, (cw, ch), ss, (y, x), bias) as u8;
                }
            }
        }
        _ => {
            for y in 0..h {
                for x in 0..w {
                    out[y * w + x] = at(x / fx, y / fy) as u8;
                }
            }
        }
    }
    Ok(out)
}

/// FIX(x) at libjpeg's 16 SCALEBITS.
const fn fix16(x: f64) -> i32 {
    (x * 65536.0 + 0.5) as i32
}

/// JPEGCOLOURONE (SR348): JFIF's full-range BT.601 YCbCr -> RGB as libjpeg's 16-bit table, handed to yuv_core's one
/// loop as `Matrix::Table`. T.871's G-from-Cb weight is 0.344136 (yuv_core's `coeffs` derives it exactly); libjpeg (and
/// so Chromium) uses the rounded 0.34414, and the pinned digests are libjpeg's, so this table keeps it.
const JFIF: yuv_core::Coeffs = (16, [1 << 16, fix16(1.40200), fix16(0.34414), fix16(0.71414), fix16(1.77200)], 0, 128);

/// The three upsampled full-resolution planes as a yuv_core picture (8-bit, full range, no chroma subsampling left).
fn jfif_picture(planes: &[Vec<u8>], w: usize, h: usize) -> yuv_core::Picture<'_, u8> {
    yuv_core::Picture { w, h, y: &planes[0], u: &planes[1], v: &planes[2], y_stride: w, uv_stride: w, ss: (0, 0), mono: false, bit_depth: 8, full: true }
}

/// Each component's coefficients are given back as soon as its samples are made ([`peak`] counts on it).
fn reconstruct(f: &mut Frame, qt: &[[u16; 64]; 4], adobe: Option<u8>, jfif: bool) -> Result<Image, Error> {
    let mut planes = Vec::new();
    for i in 0..f.comps.len() {
        let c = &mut f.comps[i];
        let p = plane(c, &qt[c.tq], f.budget)?;
        f.budget.free(core::mem::take(&mut c.coefs));
        planes.push(upsample(&p, &f.comps[i], f)?);
        f.budget.free(p);
    }
    let img = convert(f, &planes, f.width, f.height, adobe, jfif)?;
    planes.into_iter().for_each(|p| f.budget.free(p));
    Ok(img)
}

/// The colour of `width x height` planes (one a component, every one at that size): YCbCr / YCCK through yuv_core's
/// ONE conversion, RGB, grey, CMYK as T.871 and Adobe say. The full decode's and the scaled one's (SR1489).
fn convert(f: &Frame, planes: &[Vec<u8>], width: usize, height: usize, adobe: Option<u8>, jfif: bool) -> Result<Image, Error> {
    let mut rgba = f.budget.zeroed(width * height * 4)?;
    colour(f, planes, width, height, adobe, jfif, &mut rgba);
    Ok(Image::still(width as u32, height as u32, rgba))
}

fn colour(f: &Frame, planes: &[Vec<u8>], width: usize, height: usize, adobe: Option<u8>, jfif: bool, rgba: &mut [u8]) {
    let n = width * height;
    let nc = f.comps.len();
    // JFIF/T.871: three components are YCbCr unless an Adobe marker says transform 0 or the ids
    // spell 'R','G','B'.
    let rgb_ids = nc == 3 && f.comps[0].id == b'R' && f.comps[1].id == b'G' && f.comps[2].id == b'B';
    let ycc = nc == 3 && !rgb_ids && (jfif || adobe != Some(0));
    let ycck = nc == 4 && adobe == Some(2);
    if ycc || ycck {
        // The ONE conversion (yuv_core): chroma is already at luma resolution, so `Chroma` has nothing to do.
        let pic = jfif_picture(planes, width, height);
        yuv_core::to_rgba(&pic, yuv_core::Matrix::Table(JFIF), yuv_core::Chroma::Nearest, false, rgba);
        if ycc {
            return;
        }
    }
    for i in 0..n {
        let o = &mut rgba[i * 4..i * 4 + 4];
        match nc {
            1 => {
                let g = planes[0][i];
                o.copy_from_slice(&[g, g, g, 255]);
            }
            3 => o.copy_from_slice(&[planes[0][i], planes[1][i], planes[2][i], 255]),
            _ => {
                let (mut c, mut m, mut y) = (planes[0][i] as i32, planes[1][i] as i32, planes[2][i] as i32);
                let k = planes[3][i] as i32;
                if ycck {
                    // YCCK: the first three are YCbCr of the inverted CMY, converted above by the one call.
                    c = 255 - o[0] as i32;
                    m = 255 - o[1] as i32;
                    y = 255 - o[2] as i32;
                }
                if adobe.is_some() {
                    // Adobe stores CMYK inverted: the sample is 255 - ink. R = iC·iK/255, truncated
                    // as Blink's JPEG decoder does it.
                    o.copy_from_slice(&[
                        (c * k / 255) as u8,
                        (m * k / 255) as u8,
                        (y * k / 255) as u8,
                        255,
                    ]);
                } else {
                    o.copy_from_slice(&[
                        (((255 - c) * (255 - k) + 127) / 255) as u8,
                        (((255 - m) * (255 - k) + 127) / 255) as u8,
                        (((255 - y) * (255 - k) + 127) / 255) as u8,
                        255,
                    ]);
                }
            }
        }
    }
}

/// The EXIF orientation tag (0x0112) from IFD0 of a TIFF structure (EXIF 2.3 §4.5.2, §4.6.4).
fn exif_orientation(t: &[u8]) -> Option<u8> {
    if t.len() < 8 {
        return None;
    }
    let le = match &t[0..2] {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let u16_at = |i: usize| -> Option<u16> {
        let b = t.get(i..i + 2)?;
        Some(if le { u16::from_le_bytes([b[0], b[1]]) } else { u16::from_be_bytes([b[0], b[1]]) })
    };
    let u32_at = |i: usize| -> Option<u32> {
        let b = t.get(i..i + 4)?;
        Some(if le { u32::from_le_bytes([b[0], b[1], b[2], b[3]]) } else { u32::from_be_bytes([b[0], b[1], b[2], b[3]]) })
    };
    if u16_at(2)? != 42 {
        return None;
    }
    let ifd = u32_at(4)? as usize;
    let n = u16_at(ifd)? as usize;
    for e in 0..n.min(512) {
        let p = ifd + 2 + e * 12;
        if u16_at(p)? == 0x0112 && u16_at(p + 2)? == 3 {
            let v = u16_at(p + 8)?;
            return if (1..=8).contains(&v) { Some(v as u8) } else { None };
        }
    }
    None
}

#[cfg(test)]
mod tests {
    //! JPEGCOLOURONE (SR348) KATs: the JFIF table through yuv_core is libjpeg's converter on every triple; the measured
    //! relation to yuv_core's own BT.601 table; libjpeg's h2v2 fancy upsampling vs yuv_core's 9-3-3-1 bilinear.
    use super::*;
    use alloc::vec;
    use yuv_core::{Chroma, Matrix, Picture};

    /// The retired per-pixel converter (libjpeg's jdcolor.c arithmetic), kept here as the reference.
    fn libjpeg_ycc(y: i32, cb: i32, cr: i32) -> [u8; 3] {
        let (cb, cr, half) = (cb - 128, cr - 128, 1 << 15);
        let r = y + ((fix16(1.40200) * cr + half) >> 16);
        let g = y + ((-fix16(0.34414) * cb - fix16(0.71414) * cr + half) >> 16);
        let b = y + ((fix16(1.77200) * cb + half) >> 16);
        [r.clamp(0, 255) as u8, g.clamp(0, 255) as u8, b.clamp(0, 255) as u8]
    }

    fn one(y: u8, cb: u8, cr: u8, m: Matrix) -> [u8; 3] {
        let (yp, up, vp) = ([y], [cb], [cr]);
        let p = Picture { w: 1, h: 1, y: &yp, u: &up, v: &vp, y_stride: 1, uv_stride: 1, ss: (0, 0), mono: false, bit_depth: 8, full: true };
        let mut out = [0u8; 4];
        yuv_core::to_rgba(&p, m, Chroma::Nearest, false, &mut out);
        [out[0], out[1], out[2]]
    }

    #[test]
    fn jfif_table_through_yuv_core_is_libjpeg_exhaustively() {
        assert_eq!(JFIF, (16, [65536, 91881, 22554, 46802, 116130], 0, 128));
        // All 2^24 (Y, Cb, Cr): one 256x256 picture per Y, Cb = column, Cr = row.
        let u: Vec<u8> = (0..65536u32).map(|i| (i & 255) as u8).collect();
        let v: Vec<u8> = (0..65536u32).map(|i| (i >> 8) as u8).collect();
        let mut out = vec![0u8; 65536 * 4];
        for y in 0..=255u8 {
            let yp = vec![y; 65536];
            let planes = [yp, u.clone(), v.clone()];
            yuv_core::to_rgba(&jfif_picture(&planes, 256, 256), Matrix::Table(JFIF), Chroma::Nearest, false, &mut out);
            for i in 0..65536 {
                let want = libjpeg_ycc(y as i32, (i & 255) as i32, (i >> 8) as i32);
                assert_eq!(out[i * 4..i * 4 + 4], [want[0], want[1], want[2], 255], "Y {y} Cb {} Cr {}", i & 255, i >> 8);
            }
        }
    }

    #[test]
    fn jfif_table_vs_coeffs_601_full_measured_relation() {
        // yuv_core's own BT.601 full-range 8-bit table is shift 8, not libjpeg's 16: it is NOT the JFIF converter.
        // Measured over 2^24 triples it moves 1,412,845 by 1; the first is (0, 0, 0): G 136 where libjpeg says 135.
        let k = yuv_core::coeffs(yuv_core::KR_KB_601, true, 8);
        assert_eq!(k, (8, [256, 359, 88, 183, 454], 0, 128));
        assert_ne!(k, JFIF);
        assert_eq!(one(0, 0, 0, Matrix::Table(JFIF)), [0, 135, 0]);
        assert_eq!(libjpeg_ycc(0, 0, 0), [0, 135, 0]);
        assert_eq!(one(0, 0, 0, Matrix::Kr(yuv_core::KR_KB_601)), [0, 136, 0]);
    }

    #[test]
    fn h2v2_fancy_is_9_3_3_1_but_rounds_first() {
        // A 17x13 4:2:0 gradient. jpeg.rs's libjpeg h2v2 fancy upsampling (3:1 weights, chroma rounded to u8 with
        // biases 8 / 7) then the JFIF table, against yuv_core's Chroma::Bilinear (the same 9-3-3-1 kernel and phase,
        // carried at 4 fractional bits into one rounding): equal kernels, different rounding points, so pixels move
        // by 1 and jpeg.rs upsamples by yuv_core's `fancy` with libjpeg's bias (YUVFANCY SR369), not by Bilinear.
        let (w, h, cw, ch) = (17usize, 13usize, 9usize, 7usize);
        let y: Vec<u8> = (0..w * h).map(|i| (((i % w) * 15 + (i / w) * 7) % 256) as u8).collect();
        let cb: Vec<u8> = (0..cw * ch).map(|i| (((i % cw) * 29 + (i / cw) * 11 + 3) % 256) as u8).collect();
        let cr: Vec<u8> = (0..cw * ch).map(|i| ((255 + 256 * 4 - (i % cw) * 23 - (i / cw) * 17) % 256) as u8).collect();
        let comp = |id: u8, hs: usize| Component {
            id, h: hs, v: hs, tq: 0, bw: 0, bh: 0, pbw: 2, pbh: 1, cw: if hs == 2 { w } else { cw }, ch: if hs == 2 { h } else { ch },
            ..Default::default()
        };
        let f = Frame { width: w, height: h, progressive: false, comps: vec![comp(1, 2), comp(2, 1), comp(3, 1)], hmax: 2, vmax: 2, mcux: 0, mcuy: 0, scale: 1, band: 0, budget: &Budget::for_host() };
        // The chroma plane padded to jpeg.rs's block stride (pbw * 8 = 16).
        let pad = |p: &[u8]| -> Vec<u8> {
            let mut o = vec![0u8; 16 * ch];
            for r in 0..ch {
                o[r * 16..r * 16 + cw].copy_from_slice(&p[r * cw..r * cw + cw]);
            }
            o
        };
        let planes = [y.clone(), upsample(&pad(&cb), &f.comps[1], &f).unwrap(), upsample(&pad(&cr), &f.comps[2], &f).unwrap()];
        let mut fancy = vec![0u8; w * h * 4];
        yuv_core::to_rgba(&jfif_picture(&planes, w, h), Matrix::Table(JFIF), Chroma::Nearest, false, &mut fancy);
        let p = Picture { w, h, y: &y, u: &cb, v: &cr, y_stride: w, uv_stride: cw, ss: (1, 1), mono: false, bit_depth: 8, full: true };
        let mut bil = vec![0u8; w * h * 4];
        yuv_core::to_rgba(&p, Matrix::Table(JFIF), Chroma::Bilinear, false, &mut bil);
        let max = fancy.iter().zip(&bil).map(|(a, b)| (*a as i32 - *b as i32).abs()).max().unwrap();
        let moved = fancy.chunks(4).zip(bil.chunks(4)).filter(|(a, b)| a != b).count();
        assert_eq!((max, moved), (1, 102), "of {} pixels", w * h);
        assert_eq!((&fancy[12..15], &bil[12..15]), (&[182u8, 6, 0][..], &[183u8, 5, 0][..]), "row 0 col 3");
    }

    /// The retired libjpeg rows (jdsample.c's h2v1 / h2v2 as jpeg.rs wrote them until YUVFANCY SR369), kept as references.
    fn ref_h2_row(row: &mut [u8], cw: usize, src: impl Fn(usize) -> i32) {
        if cw == 1 {
            let v = src(0) as u8;
            row[0] = v;
            row[1] = v;
            return;
        }
        let v = src(0);
        row[0] = v as u8;
        row[1] = ((v * 3 + src(1) + 2) >> 2) as u8;
        for i in 1..cw - 1 {
            let v = src(i) * 3;
            row[2 * i] = ((v + src(i - 1) + 1) >> 2) as u8;
            row[2 * i + 1] = ((v + src(i + 1) + 2) >> 2) as u8;
        }
        let i = cw - 1;
        let v = src(i);
        row[2 * i] = ((v * 3 + src(i - 1) + 1) >> 2) as u8;
        row[2 * i + 1] = v as u8;
    }

    fn ref_h2v2_row(row: &mut [u8], s: &[i32]) {
        let cw = s.len();
        if cw == 1 {
            row[0] = ((s[0] * 4 + 8) >> 4) as u8;
            row[1] = ((s[0] * 4 + 7) >> 4) as u8;
            return;
        }
        row[0] = ((s[0] * 4 + 8) >> 4) as u8;
        row[1] = ((s[0] * 3 + s[1] + 7) >> 4) as u8;
        for i in 1..cw - 1 {
            row[2 * i] = ((s[i] * 3 + s[i - 1] + 8) >> 4) as u8;
            row[2 * i + 1] = ((s[i] * 3 + s[i + 1] + 7) >> 4) as u8;
        }
        let i = cw - 1;
        row[2 * i] = ((s[i] * 3 + s[i - 1] + 8) >> 4) as u8;
        row[2 * i + 1] = ((s[i] * 4 + 7) >> 4) as u8;
    }

    /// The retired `upsample` arms for (fx, fy) in (2, 1), (1, 2), (2, 2), over the same padded plane.
    fn ref_upsample(p: &[u8], stride: usize, (cw, ch): (usize, usize), (w, h): (usize, usize), (fx, fy): (usize, usize)) -> Vec<u8> {
        let at = |x: usize, y: usize| -> i32 { p[y.min(ch - 1) * stride + x.min(cw - 1)] as i32 };
        let mut out = vec![0u8; w * h];
        let mut row = vec![0u8; cw * 2];
        for y in 0..h {
            let sy = y / 2;
            let ny = if y % 2 == 0 { sy.saturating_sub(1) } else { (sy + 1).min(ch - 1) };
            match (fx, fy) {
                (2, 1) => {
                    ref_h2_row(&mut row, cw, |x| at(x, y));
                    out[y * w..y * w + w].copy_from_slice(&row[..w]);
                }
                (1, 2) => {
                    let bias = if y % 2 == 0 { 1 } else { 2 };
                    for x in 0..w {
                        out[y * w + x] = ((at(x, sy) * 3 + at(x, ny) + bias) >> 2) as u8;
                    }
                }
                _ => {
                    let sums: Vec<i32> = (0..cw).map(|x| at(x, sy) * 3 + at(x, ny)).collect();
                    ref_h2v2_row(&mut row, &sums);
                    out[y * w..y * w + w].copy_from_slice(&row[..w]);
                }
            }
        }
        out
    }

    #[test]
    fn yuvfancy_upsample_is_libjpegs_exactly() {
        // YUVFANCY (SR369): `upsample` through yuv_core's `fancy` is the retired libjpeg rows byte for byte, at every
        // size 1..=19 x 1..=7 of the three fancy ratios (cw == 1 and odd widths / heights included), pseudo-random planes.
        let mut seed = 0x2545_f491u32;
        let mut cases = 0;
        for (fx, fy) in [(2usize, 1usize), (1, 2), (2, 2)] {
            for w in 1..=19usize {
                for h in 1..=7usize {
                    let (cw, ch) = (w.div_ceil(fx), h.div_ceil(fy));
                    let pbw = cw.div_ceil(8);
                    let stride = pbw * 8;
                    let p: Vec<u8> = (0..stride * ch)
                        .map(|_| {
                            seed ^= seed << 13;
                            seed ^= seed >> 17;
                            seed ^= seed << 5;
                            (seed >> 24) as u8
                        })
                        .collect();
                    let luma = Component { id: 1, h: fx, v: fy, pbw: w.div_ceil(8), cw: w, ch: h, ..Default::default() };
                    let chroma = Component { id: 2, h: 1, v: 1, pbw, cw, ch, ..Default::default() };
                    let f = Frame { width: w, height: h, progressive: false, comps: vec![luma, chroma], hmax: fx, vmax: fy, mcux: 0, mcuy: 0, scale: 1, band: 0, budget: &Budget::for_host() };
                    let got = upsample(&p, &f.comps[1], &f).unwrap();
                    assert_eq!(got, ref_upsample(&p, stride, (cw, ch), (w, h), (fx, fy)), "{fx}x{fy} at {w}x{h}");
                    cases += 1;
                }
            }
        }
        assert_eq!(cases, 3 * 19 * 7);
    }
}

/// PDFICC (SR358): one APP2 `ICC_PROFILE\0` segment (ICC.1 Annex B.4: the tag, a 1-based sequence number, the chunk
/// count, the chunk) kept with its sequence number; any other APP2 is skipped.
/// PIXELSIZE (SR10622): the sequence number is a byte, so past 255 chunks there are no more.
fn icc_part(icc: &mut Vec<(u8, Vec<u8>)>, seg: &[u8], budget: &Budget) -> Result<(), Error> {
    crate::steps::tick(icc.len() as u64 / 16);
    if icc.len() < 255 && seg.len() > 14 && seg.starts_with(b"ICC_PROFILE\0") && icc_len(icc) + seg.len() <= crate::ICC_MAX {
        icc.push((seg[12], budget.copied(&seg[14..])?));
    }
    Ok(())
}

fn icc_len(icc: &[(u8, Vec<u8>)]) -> usize {
    icc.iter().map(|c| c.1.len()).sum()
}

/// PDFICC (SR358): the APP2 chunks joined in sequence-number order (writers emit them in order; a reader must not rely
/// on it), or None when the file carries none.
fn icc_join(mut icc: Vec<(u8, Vec<u8>)>, budget: &Budget) -> Result<Option<Vec<u8>>, Error> {
    if icc.is_empty() {
        return Ok(None);
    }
    icc.sort_by_key(|c| c.0);
    let mut all = budget.empty(icc_len(&icc))?;
    for (_, part) in icc {
        all.extend_from_slice(&part);
        budget.free(part);
    }
    Ok(Some(all))
}
