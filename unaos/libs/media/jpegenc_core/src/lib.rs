// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! THE JPEG WRITER (JPEG-WRITE, LEDGER SR1641): straight RGBA to a baseline JFIF file (ITU-T T.81 SOF0, 8 bits, YCbCr
//! BT.601 full range), for a stored thumbnail, a photo's export and a screenshot. CHARTER: Facet — shared-core.
//!
//! - **Colour** is yuv_core's ONE R'G'B' -> Y'CbCr ([`yuv_core::from_rgba`] for 4:2:0, its [`yuv_core::rgb_coeffs`] for
//!   4:4:4). JPEG has no alpha: a picture with some is laid over [`Options::under`] first.
//! - **The forward DCT** is the Independent JPEG Group's islow (libjpeg 6b `jfdctint.c`), the counterpart of the inverse
//!   pixel_core decodes with: integer, 13-bit constants, so the bytes are the same on every machine.
//! - **Quantisation** is Annex K's Tables K.1 and K.2 scaled by the IJG quality rule (50 is the printed tables).
//! - **Huffman tables are the picture's own** (Annex K.2, Figures K.1-K.4), never the typical ones of K.3: on a small
//!   picture the typical tables alone are 420 bytes. The picture is walked twice, once to count and once to write, so
//!   nothing is held but one row of blocks and the file.
//! - **The same picture is the same file** on every machine: no floating point anywhere.
//! - **Restart intervals** are optional: a damaged file loses one interval, and a reader may start at any of them.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::vec;
use alloc::vec::Vec;

mod dct;
mod huff;

use huff::{Freq, Table};

/// How the two colour planes are kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chroma {
    /// 4:2:0: one colour sample for four pixels (photographs).
    Half,
    /// 4:4:4: one for each (text and drawings, whose coloured edges 4:2:0 smears).
    Full,
}

/// How a picture is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    /// 1..=100 by the IJG rule; out of range is taken to the nearest.
    pub quality: u8,
    pub chroma: Chroma,
    /// MCUs between restart markers; 0 writes none.
    pub restart: u16,
    /// What shows through where the picture is not opaque.
    pub under: [u8; 3],
}

impl Options {
    pub fn new(quality: u8, chroma: Chroma) -> Options {
        Options { quality, chroma, restart: 0, under: [255; 3] }
    }
}

/// Why nothing was written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// A side is 0, or over the 65,535 a JPEG can state.
    Size,
    /// The pixels are not `w * h * 4` bytes.
    Pixels,
}

/// Zig-zag index to natural (row-major) position: T.81 A.3.6, Figure A.6.
pub const ZIGZAG: [u8; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20, 13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51,
    58, 59, 52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

/// T.81 Table K.1, the luminance quantisation table, row by row as printed.
pub const LUMINANCE: [u8; 64] = [
    16, 11, 10, 16, 24, 40, 51, 61, //
    12, 12, 14, 19, 26, 58, 60, 55, //
    14, 13, 16, 24, 40, 57, 69, 56, //
    14, 17, 22, 29, 51, 87, 80, 62, //
    18, 22, 37, 56, 68, 109, 103, 77, //
    24, 35, 55, 64, 81, 104, 113, 92, //
    49, 64, 78, 87, 103, 121, 120, 101, //
    72, 92, 95, 98, 112, 100, 103, 99,
];

/// T.81 Table K.2, the chrominance quantisation table, row by row as printed.
pub const CHROMINANCE: [u8; 64] = [
    17, 18, 24, 47, 99, 99, 99, 99, //
    18, 21, 26, 66, 99, 99, 99, 99, //
    24, 26, 56, 99, 99, 99, 99, 99, //
    47, 66, 99, 99, 99, 99, 99, 99, //
    99, 99, 99, 99, 99, 99, 99, 99, //
    99, 99, 99, 99, 99, 99, 99, 99, //
    99, 99, 99, 99, 99, 99, 99, 99, //
    99, 99, 99, 99, 99, 99, 99, 99,
];

/// `table` at `quality`, by the IJG rule: 50 is the table itself, 100 is all ones.
pub fn scaled(table: &[u8; 64], quality: u8) -> [u8; 64] {
    let q = quality.clamp(1, 100) as u32;
    let s = if q < 50 { 5000 / q } else { 200 - 2 * q };
    table.map(|v| ((v as u32 * s + 50) / 100).clamp(1, 255) as u8)
}

/// Where a walk's symbols go: counted first, written second.
trait Sink {
    fn symbol(&mut self, chroma: bool, ac: bool, sym: u8, extra: u32, bits: u32);
    fn restart(&mut self, n: u32);
}

struct Count([Freq; 4]);
impl Sink for Count {
    fn symbol(&mut self, chroma: bool, ac: bool, sym: u8, _: u32, _: u32) {
        self.0[chroma as usize * 2 + ac as usize][sym as usize] += 1;
    }
    fn restart(&mut self, _: u32) {}
}

struct Write<'a> {
    tables: &'a [Table; 4],
    out: Vec<u8>,
    acc: u64,
    n: u32,
}
impl Write<'_> {
    fn put(&mut self, v: u32, bits: u32) {
        self.acc = self.acc << bits | v as u64;
        self.n += bits;
        while self.n >= 8 {
            self.n -= 8;
            let b = (self.acc >> self.n) as u8;
            self.out.push(b);
            if b == 0xFF {
                self.out.push(0); // B.1.1.5: a stuffed zero, so data never reads as a marker
            }
        }
    }
    /// F.1.2.3: the last byte is filled with ones.
    fn align(&mut self) {
        let fill = (8 - self.n % 8) % 8;
        self.put((1 << fill) - 1, fill);
    }
}
impl Sink for Write<'_> {
    fn symbol(&mut self, chroma: bool, ac: bool, sym: u8, extra: u32, bits: u32) {
        let (code, len) = self.tables[chroma as usize * 2 + ac as usize].codes[sym as usize];
        self.put((code as u32) << bits | extra, len as u32 + bits);
    }
    fn restart(&mut self, n: u32) {
        self.align();
        self.out.extend_from_slice(&[0xFF, 0xD0 + (n % 8) as u8]);
    }
}

/// F.1.2.1 / F.1.2.2: a value's size category and its extra bits.
fn category(v: i32) -> (u32, u32) {
    let s = 32 - v.unsigned_abs().leading_zeros();
    (s, (if v < 0 { v - 1 } else { v }) as u32 & ((1 << s) - 1))
}

/// One block's coefficients, zig-zag order, as Annex F's baseline symbols.
fn block(z: &[i16; 64], pred: &mut i32, chroma: bool, out: &mut impl Sink) {
    let dc = z[0] as i32;
    let (s, e) = category(dc - *pred);
    *pred = dc;
    out.symbol(chroma, false, s as u8, e, s);
    let mut run = 0;
    for &v in &z[1..] {
        if v == 0 {
            run += 1;
            continue;
        }
        while run > 15 {
            out.symbol(chroma, true, 0xF0, 0, 0);
            run -= 16;
        }
        let (s, e) = category(v as i32);
        out.symbol(chroma, true, (run << 4 | s) as u8, e, s);
        run = 0;
    }
    if run > 0 {
        out.symbol(chroma, true, 0, 0, 0);
    }
}

/// The picture's planes, one row of MCUs at a time.
struct Rows<'a> {
    rgba: &'a [u8],
    w: usize,
    h: usize,
    opt: Options,
    opaque: bool,
    /// The row over `under`, when the picture is not opaque.
    laid: Vec<u8>,
    planes: [Vec<u8>; 3],
}

impl Rows<'_> {
    fn load(&mut self, y0: usize, rows: usize) {
        let w = self.w;
        let mut src = &self.rgba[y0 * w * 4..(y0 + rows) * w * 4];
        if !self.opaque {
            self.laid.clear();
            for p in src.as_chunks::<4>().0 {
                let a = p[3] as u32;
                let over = |i: usize| ((p[i] as u32 * a + self.opt.under[i] as u32 * (255 - a) + 127) / 255) as u8;
                self.laid.extend_from_slice(&[over(0), over(1), over(2), 255]);
            }
            src = &self.laid;
        }
        let [y, u, v] = &mut self.planes;
        match self.opt.chroma {
            Chroma::Half => {
                yuv_core::from_rgba(src, w, rows, yuv_core::KR_KB_601, true, y, u, v);
            }
            Chroma::Full => {
                let (ky, ku, kv, _) = yuv_core::rgb_coeffs(yuv_core::KR_KB_601, true);
                let at = |k: &[i64; 3], p: &[u8; 4], add: i64| (add + ((k[0] * p[0] as i64 + k[1] * p[1] as i64 + k[2] * p[2] as i64 + 32768) >> 16)).clamp(0, 255) as u8;
                for (i, p) in src.as_chunks::<4>().0.iter().enumerate() {
                    (y[i], u[i], v[i]) = (at(&ky, p, 0), at(&ku, p, 128), at(&kv, p, 128));
                }
            }
        }
    }
}

/// The 8x8 block at (`bx`, `by`) of a plane `w x h`; past its edge the last sample is repeated (A.2.4's advice).
fn fetch(p: &[u8], w: usize, h: usize, bx: usize, by: usize) -> [i32; 64] {
    let mut b = [0i32; 64];
    for (r, row) in b.as_chunks_mut::<8>().0.iter_mut().enumerate() {
        let line = &p[(by * 8 + r).min(h - 1) * w..][..w];
        if let Some(s) = line.get(bx * 8..bx * 8 + 8) {
            for (d, &s) in row.iter_mut().zip(s) {
                *d = s as i32 - 128;
            }
        } else {
            for (c, d) in row.iter_mut().enumerate() {
                *d = line[(bx * 8 + c).min(w - 1)] as i32 - 128;
            }
        }
    }
    b
}

/// The whole picture's symbols into `out`.
fn walk(rows: &mut Rows, q: &[dct::Divisors; 2], out: &mut impl Sink) {
    let half = rows.opt.chroma == Chroma::Half;
    let side = if half { 16 } else { 8 };
    let across = rows.w.div_ceil(side);
    let mut pred = [0i32; 3];
    let mut mcu = 0u32;
    for y0 in (0..rows.h).step_by(side) {
        let n = side.min(rows.h - y0);
        rows.load(y0, n);
        let c = if half { (rows.w.div_ceil(2), n.div_ceil(2)) } else { (rows.w, n) };
        for mx in 0..across {
            let every = rows.opt.restart as u32;
            if every > 0 && mcu > 0 && mcu % every == 0 {
                out.restart(mcu / every - 1);
                pred = [0; 3];
            }
            mcu += 1;
            let mut one = |k: usize, (w, h): (usize, usize), bx: usize, by: usize| {
                let z = dct::forward(fetch(&rows.planes[k], w, h, bx, by), &q[(k > 0) as usize]);
                block(&z, &mut pred[k], k > 0, out);
            };
            if half {
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    one(0, (rows.w, n), mx * 2 + dx, dy);
                }
            } else {
                one(0, (rows.w, n), mx, 0);
            }
            one(1, c, mx, 0);
            one(2, c, mx, 0);
        }
    }
}

fn segment(out: &mut Vec<u8>, marker: u8, body: &[u8]) {
    out.extend_from_slice(&[0xFF, marker]);
    out.extend_from_slice(&(body.len() as u16 + 2).to_be_bytes());
    out.extend_from_slice(body);
}

/// `rgba` (`w x h`, straight, top row first) as a JPEG file.
pub fn encode(w: u32, h: u32, rgba: &[u8], opt: &Options) -> Result<Vec<u8>, Error> {
    if w == 0 || h == 0 || w > 65_535 || h > 65_535 {
        return Err(Error::Size);
    }
    if rgba.len() as u64 != w as u64 * h as u64 * 4 {
        return Err(Error::Pixels);
    }
    let (wu, hu) = (w as usize, h as usize);
    let half = opt.chroma == Chroma::Half;
    let side = if half { 16 } else { 8 };
    let c = if half { wu.div_ceil(2) * 8 } else { wu * 8 };
    let opaque = rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 255);
    let mut rows = Rows { rgba, w: wu, h: hu, opt: *opt, opaque, laid: Vec::new(), planes: [vec![0; wu * side], vec![0; c], vec![0; c]] };
    let qt = [scaled(&LUMINANCE, opt.quality), scaled(&CHROMINANCE, opt.quality)];
    let q = [dct::divisors(&qt[0]), dct::divisors(&qt[1])];

    let mut count = Count([[0; 257]; 4]);
    walk(&mut rows, &q, &mut count);
    let tables = count.0.map(huff::optimal);

    let mut out = Vec::new();
    out.extend_from_slice(&[0xFF, 0xD8]);
    segment(&mut out, 0xE0, b"JFIF\0\x01\x02\0\0\x01\0\x01\0\0");
    let mut body = Vec::new();
    for (i, t) in qt.iter().enumerate() {
        body.push(i as u8);
        body.extend(ZIGZAG.iter().map(|&n| t[n as usize]));
    }
    segment(&mut out, 0xDB, &body);
    let [h0, h1] = (h as u16).to_be_bytes();
    let [w0, w1] = (w as u16).to_be_bytes();
    segment(&mut out, 0xC0, &[8, h0, h1, w0, w1, 3, 1, if half { 0x22 } else { 0x11 }, 0, 2, 0x11, 1, 3, 0x11, 1]);
    body.clear();
    for (t, id) in tables.iter().zip([0x00, 0x10, 0x01, 0x11]) {
        body.push(id);
        body.extend_from_slice(&t.bits);
        body.extend_from_slice(&t.values);
    }
    segment(&mut out, 0xC4, &body);
    if opt.restart > 0 {
        segment(&mut out, 0xDD, &opt.restart.to_be_bytes());
    }
    segment(&mut out, 0xDA, &[3, 1, 0x00, 2, 0x11, 3, 0x11, 0, 63, 0]);
    let mut wr = Write { tables: &tables, out, acc: 0, n: 0 };
    walk(&mut rows, &q, &mut wr);
    wr.align();
    let mut out = wr.out;
    out.extend_from_slice(&[0xFF, 0xD9]);
    Ok(out)
}
