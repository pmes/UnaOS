// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CODECSIZE (LEDGER SR10632): what one decoder may hold. A frame is held to the highest level first ([`MAX_FRAME_AREA`]:
//! past it the header is invalid), then to its caller's [`Budget`], before a buffer is taken; every buffer whose size a
//! stream states is taken fallibly ([`filled`]).

use alloc::vec::Vec;

use crate::cdf::CdfContext;
use crate::decode::{count_units_in_frame, round2, Plane};
use crate::image::{Filters, Planes};
use crate::obu::{FrameHeader, SequenceHeader};
use crate::refs::{RefFrame, RefStore};
use crate::{Error, Result};

/// MaxPicSize of levels 6.0 to 6.2, the highest (Annex A.3): UpscaledWidth * FrameHeight of one frame.
pub const MAX_FRAME_AREA: u64 = 35_651_584;

/// [`Error::Unsupported`]'s words for a frame past the caller's [`Budget`]: [`Error::over_budget`].
pub const OVER_BUDGET: &str = "over the decode budget";
/// [`Error::Unsupported`]'s words for a buffer the heap would not give.
pub const NO_MEMORY: &str = "out of memory";

/// What a frame takes whatever its size: the tile's and the saved CDFs, the block scratch, the masks and the grain's own
/// templates.
const FIXED: u64 = 2 << 20;
/// What a returned picture takes beside its samples (its two headers and their lists), so that small ones count too.
const PICTURE: u64 = 8 << 10;

/// The most one decoder may hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    /// Luma samples of one frame at its upscaled width.
    pub max_pixels: u64,
    /// Bytes held at one moment by everything the decoder keeps: the reference frames with their motion fields, segment
    /// maps and CDFs, the frame being decoded with its block records and filter copies, its film grain, and the pictures of
    /// the same call not yet returned. The compressed data is not counted.
    pub max_bytes: u64,
}

impl Budget {
    /// The largest frame of level 6.2 and 2 GiB: eight references of that size at 4:2:0 and the frame over them.
    pub const DEFAULT: Budget = Budget { max_pixels: MAX_FRAME_AREA, max_bytes: 2 << 30 };

    /// `bytes` in all; a frame cannot have more samples than that.
    pub const fn of_bytes(bytes: u64) -> Budget {
        Budget { max_pixels: bytes, max_bytes: bytes }
    }

    pub(crate) fn pixels(&self, n: u64) -> Result<()> {
        if n > self.max_pixels { Err(Error::Unsupported(OVER_BUDGET)) } else { Ok(()) }
    }

    pub(crate) fn bytes(&self, n: u64) -> Result<()> {
        if n > self.max_bytes { Err(Error::Unsupported(OVER_BUDGET)) } else { Ok(()) }
    }
}

impl Default for Budget {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// `n` times `v`, reserved fallibly.
pub(crate) fn filled<T: Clone>(n: usize, v: T) -> Result<Vec<T>> {
    let mut o = Vec::new();
    o.try_reserve_exact(n).map_err(|_| Error::Unsupported(NO_MEMORY))?;
    o.resize(n, v);
    Ok(o)
}

/// The samples per row and the rows of plane `p` of a frame of `mi_cols` by `mi_rows`, padded by a whole 128 superblock so
/// transform blocks can overhang the coded area.
pub(crate) fn padded(mi_cols: usize, mi_rows: usize, ss: (usize, usize), p: usize) -> (usize, usize) {
    let (w, h) = (mi_cols * 4 + 160, mi_rows * 4 + 160);
    if p == 0 { (w, h) } else { ((w >> ss.0) + 8, (h >> ss.1) + 8) }
}

/// The samples per row of plane `p` after super-resolution.
pub(crate) fn upscaled(width: u32, ss_x: usize, p: usize) -> usize {
    let s = if p == 0 { 0 } else { ss_x };
    ((width as usize + s) >> s) + 160
}

fn plane_bytes(p: &Plane) -> u64 {
    p.data.len() as u64 * 2
}

/// The bytes a reference frame holds.
fn reference(f: &RefFrame) -> u64 {
    f.planes.iter().map(plane_bytes).sum::<u64>()
        + f.mf_ref_frames.len() as u64
        + f.mf_mvs.len() as u64 * 8
        + f.segment_ids.len() as u64
        + (size_of::<CdfContext>() + size_of::<RefFrame>()) as u64
}

/// The bytes of the reference store, a frame in several slots counted once.
pub(crate) fn references(refs: &RefStore) -> u64 {
    let each = refs.frames.iter().enumerate().filter_map(|(i, f)| Some((i, f.as_ref()?)));
    each.filter(|(i, f)| !refs.frames[..*i].iter().flatten().any(|g| alloc::sync::Arc::ptr_eq(g, f))).map(|(_, f)| reference(f)).sum()
}

/// The bytes a returned picture holds.
pub(crate) fn picture(p: &Planes) -> u64 {
    (p.y.len() + p.u.len() + p.v.len()) as u64 * 2 + PICTURE
}

/// The most bytes [`crate::image`]'s output process holds for a picture of `hdr`'s size: the picture, and its noise stripes
/// and noise image when it has film grain.
pub(crate) fn output(seq: &SequenceHeader, hdr: &FrameHeader, filters: Filters) -> u64 {
    let cc = &seq.color_config;
    let (sx, sy) = (cc.subsampling_x, cc.subsampling_y);
    let (w, h) = (hdr.upscaled_width as u64, hdr.frame_height as u64);
    let chroma = ((w + sx as u64) >> sx) * ((h + sy as u64) >> sy);
    let samples = w * h + if cc.mono_chrome { 0 } else { 2 * chroma };
    let grain = if seq.film_grain_params_present && hdr.film_grain.apply_grain && filters.film_grain {
        let stripe = 34 * (w + 64) + 2 * (34 >> sy) * ((w >> sx) + 64);
        4 * (samples + stripe * ((h + 1) / 2 / 16 + 2))
    } else {
        0
    };
    samples * 2 + PICTURE + grain
}

/// The most bytes the decoding of one frame holds beside the references, whichever of its stages is the largest.
pub(crate) fn frame(seq: &SequenceHeader, hdr: &FrameHeader, filters: Filters) -> u64 {
    let cc = &seq.color_config;
    let ss = (cc.subsampling_x as usize, cc.subsampling_y as usize);
    let (mc, mr) = (hdr.mi_cols as usize, hdr.mi_rows as usize);
    let n = (mc * mr) as u64;
    let (mut coded, mut wide) = (0u64, 0u64);
    for p in 0..3 {
        let (w, h) = padded(mc, mr, ss, p);
        coded += (w * h * 2) as u64;
        wide += (upscaled(hdr.upscaled_width, ss.0, p) * h * 2) as u64;
    }
    // The records a block, the projected motion (7 references, 8 bytes, a quarter of the blocks), the tile's contexts.
    let mut kept = FIXED + n * 75 + mc as u64 * 32 + if hdr.use_ref_frame_mvs { n * 14 } else { 0 } + 7 * (mc + mr + 128) as u64;
    for p in 0..cc.num_planes {
        if hdr.frame_restoration_type[p] != 0 {
            let s = if p == 0 { (0, 0) } else { (ss.0 as u32, ss.1 as u32) };
            let units = |v: u32, s: u32| count_units_in_frame(hdr.loop_restoration_size[p], round2(v as i64, s) as u32) as u64;
            kept += 12 * units(hdr.frame_height, s.1) * units(hdr.upscaled_width, s.0);
        }
    }
    let filter = match (hdr.use_superres, hdr.uses_lr) {
        (false, false) => 2 * coded,
        (false, true) => 3 * coded,
        (true, false) => 2 * coded + wide,
        (true, true) => 2 * coded + 3 * wide,
    };
    let last = if hdr.use_superres { wide } else { coded };
    let end = last + 9 * n + size_of::<RefFrame>() as u64 + if hdr.show_frame { output(seq, hdr, filters) } else { 0 };
    kept + filter.max(end)
}
