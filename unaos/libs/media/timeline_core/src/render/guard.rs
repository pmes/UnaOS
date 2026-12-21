// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! RENDERGUARD (LEDGER SR1400): THE size and count guard of the ONE renderer, so no face guards separately. A source
//! states sizes and counts (its facts, each picture, a title card, a sequence file, its planes, an audio read); a crafted
//! file states anything. Two limits:
//!
//! * [`MAX_SOURCE_SIDE`] (65536): the largest side any decoder in the tree can state (av1_core / vp9_core by 16-bit syntax,
//!   pixel_core and raw_core by their `MAX_DIM`); a side above it is a lie or a corrupt header, refused by name.
//! * [`MAX_RASTER_SIDE`] (16384): what the RENDERER makes (the programme raster, `Options::raster`, a title card, a fit's
//!   output; h264enc_core writes no larger). A source picture between the two is admitted; its conversion's cost goes
//!   through the caller's [`Budget`] (`Error::Room` names what it needs) and then the allocator's `try_reserve` (a named
//!   `Error::Room`, never an abort).
//!
//! THE BOUND, stated once: a source picture's RGBA is at most 65536^2 x 4 = 2^34 bytes, held in a `u64` ([`Dims::len`];
//! 2^34 < 2^64: never overflows) and converted to `usize` CHECKED (a 32-bit target refuses it by name); a raster's is at
//! most 16384^2 x 4 = 2^30 < 2^32, so `w * h * 4` of the programme raster fits every `usize` this crate builds for (the
//! assertion below), which `Cx::raster`, the black frames and the mixes rely on.

use alloc::vec::Vec;

use super::{Budget, Error};
use crate::SourceId;

/// RENDERGUARD (SR1400): the largest side a source may state (larger: refused by name, [`Error::Size`]).
pub const MAX_SOURCE_SIDE: u32 = 65536;
/// RENDERGUARD (SR1400): the largest side the renderer makes (the programme raster, a caller's raster, a title card, a
/// fit's output).
pub const MAX_RASTER_SIDE: u32 = 16384;

const _: () = assert!(usize::BITS >= 32, "a raster's RGBA (2^30 bytes at most) must fit a usize");
const _: () = assert!((MAX_RASTER_SIDE as u64) * (MAX_RASTER_SIDE as u64) * 4 <= u32::MAX as u64);

/// A picture's checked size: both sides in `1..=max` of the limit it was built under. The ONE carrier of an RGBA length.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Dims {
    pub w: u32,
    pub h: u32,
}

impl Dims {
    /// A size a source states: each side in `1..=MAX_SOURCE_SIDE`, else `Error::Size` naming `src`.
    pub(crate) fn source(src: Option<SourceId>, w: u32, h: u32) -> Result<Dims, Error> {
        side(src, w, h, MAX_SOURCE_SIDE)
    }
    /// A size the renderer makes: each side in `1..=MAX_RASTER_SIDE`.
    pub(crate) fn raster(src: Option<SourceId>, w: u32, h: u32) -> Result<Dims, Error> {
        side(src, w, h, MAX_RASTER_SIDE)
    }
    /// Its RGBA bytes (at most 2^34: the bound above).
    pub(crate) fn len(self) -> u64 {
        self.w as u64 * self.h as u64 * 4
    }
    /// Its RGBA bytes as a buffer length, `usize::MAX` when no `usize` holds it (a count a refusal names).
    pub(crate) fn len_usize(self) -> usize {
        usize::try_from(self.len()).unwrap_or(usize::MAX)
    }
}

fn side(src: Option<SourceId>, w: u32, h: u32, max: u32) -> Result<Dims, Error> {
    if w == 0 || h == 0 || w > max || h > max {
        return Err(Error::Size { src, w, h, max });
    }
    Ok(Dims { w, h })
}

/// A zeroed RGBA buffer for `d`: its length checked into a `usize`, asked of `budget` beside `held` (`Error::Room` naming
/// `what`), then reserved with `try_reserve_exact` (the allocator refusing is `Error::Room` with `free` 0): never an abort.
/// Zero-filled before the source writes it, so a short `Picture::rgba_into` leaves zeros, never stale bytes.
pub(crate) fn rgba_buf(d: Dims, what: &'static str, budget: &Budget, held: usize) -> Result<Vec<u8>, Error> {
    let mut v = reserved(d, what, budget, held)?;
    v.resize(d.len_usize(), 0); // `reserved` checked it fits a usize
    Ok(v)
}

/// RENDER-PASSTHROUGH (LEDGER SR1465): the room [`rgba_buf`] asks for (the budget, then the allocator), answered and
/// given back: a host's own conversion (`Picture::rgba_owned`) is made only after both said yes. Returns the length.
pub(crate) fn rgba_room(d: Dims, what: &'static str, budget: &Budget, held: usize) -> Result<usize, Error> {
    reserved(d, what, budget, held).map(|_| d.len_usize())
}

/// An empty buffer with room for `d`'s RGBA exactly, the budget asked first; else `Error::Room` by name.
fn reserved(d: Dims, what: &'static str, budget: &Budget, held: usize) -> Result<Vec<u8>, Error> {
    let Ok(need) = usize::try_from(d.len()) else { return Err(Error::Room { what, need: usize::MAX, free: budget.free(held) }) };
    budget.fits(held, need).map_err(|(need, free)| Error::Room { what, need, free })?;
    let mut v = Vec::new();
    if refused_by_test(need) || v.try_reserve_exact(need).is_err() {
        return Err(Error::Room { what, need, free: 0 });
    }
    Ok(v)
}

#[cfg(test)]
extern crate std;

#[cfg(test)]
std::thread_local! {
    /// Test only: the largest buffer [`rgba_buf`] reserves before it answers as an allocator that refused (a 16 GiB
    /// picture faked for nothing; `usize::MAX`: the allocator alone decides).
    pub(crate) static ALLOC_CAP: core::cell::Cell<usize> = const { core::cell::Cell::new(usize::MAX) };
}

#[cfg(test)]
fn refused_by_test(need: usize) -> bool {
    ALLOC_CAP.with(|c| need > c.get())
}

#[cfg(not(test))]
fn refused_by_test(_: usize) -> bool {
    false
}

/// A programme raster taken from a reel's own size (not the caller's), fitted into `MAX_RASTER_SIDE` a side keeping its
/// aspect (a panorama opens; its pictures are fitted into it by their policy). In `u64`: no product overflows.
pub(crate) fn raster_of_reel(w: u32, h: u32) -> (u32, u32) {
    let m = MAX_RASTER_SIDE as u64;
    let (w64, h64) = (w as u64, h as u64);
    if w64 <= m && h64 <= m {
        return (w, h);
    }
    if w64 >= h64 {
        (MAX_RASTER_SIDE, (h64 * m / w64).max(1) as u32)
    } else {
        ((w64 * m / h64).max(1) as u32, MAX_RASTER_SIDE)
    }
}

/// `planes` cover their stated size: `w x h` is the picture's own, strides at least a row, every row inside its plane
/// (4:2:0 chroma at `ceil(w / 2) x ceil(h / 2)`); else `Error::Count` naming the first short plane. In `u64`.
pub(crate) fn planes_cover(src: SourceId, d: Dims, p: &super::Planes) -> Result<(), Error> {
    let short = |said: usize, room: u64| Error::Count { src, what: "planes", said, room: usize::try_from(room).unwrap_or(usize::MAX) };
    if (p.w, p.h) != (d.w, d.h) {
        return Err(short(p.w as usize, d.w as u64));
    }
    let (cw, ch) = ((d.w as u64).div_ceil(2), (d.h as u64).div_ceil(2));
    // a stride is the source's own usize: saturating (a lying stride needs more than any plane holds)
    let need_y = (p.y_stride as u64).saturating_mul(d.h as u64 - 1).saturating_add(d.w as u64);
    let need_c = (p.uv_stride as u64).saturating_mul(ch - 1).saturating_add(cw);
    if (p.y_stride as u64) < d.w as u64 || (p.y.len() as u64) < need_y {
        return Err(short(p.y.len(), need_y.max(d.w as u64)));
    }
    if (p.uv_stride as u64) < cw || (p.u.len() as u64) < need_c || (p.v.len() as u64) < need_c {
        return Err(short(p.u.len().min(p.v.len()), need_c.max(cw)));
    }
    Ok(())
}
