// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! PIXELSIZE (LEDGER SR10620): what a picture costs, in [`Budget`] units: an output unit is a pixel, a work unit about a
//! nanosecond of the x86_64 kernel's soft-float build (measured: the ledger row).

use crate::budget::{Budget, Heap, Over};

/// The work of a still on a desktop's own machine, of one step of an animation there, and of one whole play of it.
pub const STILL_WORK: u64 = 3 << 29;
pub const STEP_WORK: u64 = 1 << 27;
pub const PLAY_WORK: u64 = 1 << 40;
/// The work of a picture a person asked to see, on a task of its own: a 12,000 x 9,000 PNG of 16 bits is 5.6e9.
pub const SHOW_WORK: u64 = 1 << 33;
/// The pixels of an animation such a desktop plays: a screen of 1920 x 1200.
pub const STEP_PIXELS: u64 = 1920 * 1200;

/// A byte of DEFLATE, a byte it makes, a pixel made of those.
pub(crate) const DEFLATE_IN: u64 = 24;
pub(crate) const DEFLATE_OUT: u64 = 5;
pub(crate) const PNG_PIXEL: u64 = 12;
/// One APNG pixel blended in single precision, which a soft-float build calls a function for at every step.
pub(crate) const BLEND_F32: u64 = 400;
/// One coefficient or upsampled sample of a JPEG, a coefficient only read past, a byte of its scans, one a refinement
/// looks at, one Huffman table.
pub(crate) const JPEG_SAMPLE: u64 = 10;
pub(crate) const JPEG_COEF: u64 = 2;
pub(crate) const JPEG_IN: u64 = 24;
pub(crate) const JPEG_WALK: u64 = 2;
pub(crate) const JPEG_TABLE: u64 = 3000;
pub(crate) const GIF_IN: u64 = 12;
pub(crate) const GIF_PIXEL: u64 = 12;
pub(crate) const WEBP_IN: u64 = 16;
pub(crate) const WEBP_PIXEL: u64 = 24;
/// One prefix code read and its table made.
pub(crate) const WEBP_CODE: u64 = 2000;
/// A mosaic sample decoded, and a pixel developed from its neighbours.
pub(crate) const RAW_SAMPLE: u64 = 20;
pub(crate) const RAW_PIXEL: u64 = 60;
/// A pixel of a BMP or a QOI, or of a canvas cleared or copied, or added to a smaller picture.
pub(crate) const PLAIN: u64 = 5;

/// One read of a file (its path is looked up again), and a byte of it.
pub const READ: u64 = 25_000;
pub(crate) const READ_BYTE: u64 = 1;

/// What a program that streams a picture itself charges: the rows of a PNG, `row` bytes each, inflated and made pixels.
pub const fn png_rows(row: u64, w: u64, h: u64) -> u64 {
    h.saturating_mul(row.saturating_add(1).saturating_mul(DEFLATE_OUT).saturating_add(w.saturating_mul(PNG_PIXEL)))
}
/// The samples of a camera raw read, each pixel developed from its neighbours when `full`.
pub const fn raw_rows(w: u64, h: u64, full: bool) -> u64 {
    w.saturating_mul(h).saturating_mul(2 * RAW_SAMPLE + if full { RAW_PIXEL } else { PLAIN })
}
/// One 16-bit pixel through a colour profile (a matrix one takes 23 ns in the kernel's build; a table one was not measured).
pub const ICC_PIXEL: u64 = 150;

/// A still for a desktop on `heap` (every byte may be output).
pub fn still_on(heap: Heap) -> Budget {
    Budget::on_heap(heap.cap / 4, heap, STILL_WORK)
}
/// A picture a person asked to see, on a task that holds up nothing else ([`crate::reduce`]): it is made once, as the viewer's
/// words, so its pixels are a quarter of the bytes. Of the least cap a desktop has, 16 MiB = 16,777,216 bytes, a screen of
/// 1920 x 1200 takes 9,216,000 and 7,561,216 are left to make it with.
pub fn show_on(heap: impl Into<Heap>) -> Budget {
    let b = Budget::on_heap(0, heap.into(), SHOW_WORK);
    let n = b.room() / 4;
    b.with_output(n)
}
/// An animation for a desktop on `heap`, whose own pass may step it.
pub fn play_on(heap: impl Into<Heap>) -> Budget {
    Budget::on_heap(STEP_PIXELS, heap.into(), PLAY_WORK)
}
/// A still for a program with `n` bytes for it.
pub const fn still_of(n: u64) -> Budget {
    Budget::new(n / 4, n, STILL_WORK)
}

impl Budget {
    /// `n` things at `c` each, charged together.
    pub(crate) fn work(&self, parts: &[(u64, u64)]) -> Result<(), Over> {
        self.spend(parts.iter().fold(0u64, |s, &(n, c)| s.saturating_add(n.saturating_mul(c))))
    }
    /// The RGBA bytes of ONE `w x h` canvas, when `frames` of them are within the output.
    pub(crate) fn canvas(&self, w: u32, h: u32, frames: usize) -> Result<usize, crate::Error> {
        let len = crate::rgba_len(w, h)?;
        self.makes((len as u64 / 4).saturating_mul(frames as u64))?;
        Ok(len)
    }
}
