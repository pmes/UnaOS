// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CODECSIZE (LEDGER SR10632, SR10635): AV1's own numbers for [`crate::budget`]: its largest real use, its costs, and what a frame,
//! a reference and a picture hold.

use crate::cdf::CdfContext;
use crate::decode::{count_units_in_frame, round2, Plane};
use crate::image::{Filters, Planes};
use crate::obu::{FrameHeader, SequenceHeader};
use crate::refs::{RefFrame, RefStore};

/// The largest real use assumed. A film at the most level 6.2 holds (35,651,584 samples, 8,192 by 4,352) in 10 bits, 4:2:0:
/// eight references and the frame over them with every filter on and its grain: 1.95 GB; a temporal unit that codes a whole
/// pyramid and shows one frame of it: 3.5 x 10^10 of work. And a still of 64 Mpx, 4:4:4, of 20 MB: 2.9 GB, 2.2 x 10^10. No level is asked:
/// level 31 (no limit) has stills past 6.2, and the caller's budget is what refuses.
///
/// The work of one `w` by `h` picture with every tool on, of one bit a pixel: what a caller multiplies for a picture's share.
pub const fn picture_work(w: u32, h: u32) -> u64 {
    let (mi, n) = (w.div_ceil(4) as u64 * h.div_ceil(4) as u64, w as u64 * h as u64);
    HEADER + GRAIN_TEMPLATES + mi * (MI + 4 * MOTION + 6 * DEBLOCK + CDEF + RESTORE) + n * (6 * SUPERRES + 3 * SHOW + GRAIN) + n / 8 * IN
}

/// The 4x4 blocks along a row that CDEF and restoration do between two asks.
pub(crate) const RUN: usize = 64;

// Counts of basic steps (budget_core's unit), the dearest tools assumed; fixed, whatever a build does in a second.
/// A unit's headers, and the copies of the probabilities a frame makes.
pub(crate) const HEADER: u64 = 100_000;
/// A tile's own copy of the probabilities.
pub(crate) const TILE: u64 = 40_000;
/// A 4x4 block of the tile decode: modes, coefficients, and for each of 24 to 48 samples a prediction of eight taps both ways and
/// a transform.
pub(crate) const MI: u64 = 1_000;
/// The motion field: a 4x4 block stored; an 8x8 block of one reference projected to seven.
pub(crate) const MOTION: u64 = 30;
pub(crate) const PROJECT: u64 = 60;
/// Four samples along an edge, one way, of one plane.
pub(crate) const DEBLOCK: u64 = 100;
/// A 4x4 block, every plane: CDEF's direction and its twelve taps; restoration's seven taps both ways, a margin of rows with each.
pub(crate) const CDEF: u64 = 1_000;
pub(crate) const RESTORE: u64 = 1_500;
/// A sample made by a super-resolution pass: eight taps.
pub(crate) const SUPERRES: u64 = 8;
/// A sample of the output, cropped.
pub(crate) const SHOW: u64 = 1;
/// Film grain: its templates (73 by 82, 24 taps, three planes); a pixel of a noise stripe; a sample of the noise image; one of
/// chroma blended, both planes; one of luma. And all of them for a pixel in 4:4:4.
pub(crate) const GRAIN_TEMPLATES: u64 = 450_000;
pub(crate) const GRAIN_STRIPE: u64 = 7;
pub(crate) const GRAIN_IMAGE: u64 = 2;
pub(crate) const GRAIN_CHROMA: u64 = 14;
pub(crate) const GRAIN_LUMA: u64 = 7;
pub(crate) const GRAIN: u64 = GRAIN_STRIPE + 3 * GRAIN_IMAGE + GRAIN_CHROMA + GRAIN_LUMA;
/// A pixel painted to RGBA.
pub(crate) const PAINT: u64 = 6;
/// A sample predicted from a second reference, or from one of another scale, beside what a block costs anyway.
pub(crate) const PREDICT: u64 = 20;
/// A byte of the compressed data: as many as 8 symbols, each some 25 steps.
pub(crate) const IN: u64 = 200;

/// What a frame takes whatever its size: the tile's and the saved CDFs, the block scratch, the masks and the grain's own
/// templates.
const FIXED: u64 = 2 << 20;
/// What a returned picture takes beside its samples (its two headers and their lists), so that small ones count too.
const PICTURE: u64 = 8 << 10;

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::budget::Budget;

    /// The host's, with memory to spare.
    const HOST: Budget = Budget::for_host_of(u64::MAX);

    /// Four times the largest real use fits a host's budget: the bytes of a full reference store at the top of level 6.2 in 10
    /// bits with every filter and grain, the work of a unit of 10 MB that codes two such frames; and a still of 64 Mpx, 4:4:4,
    /// of 20 MB.
    #[test]
    fn a_host_has_four_times_the_largest_real_use() {
        let of = |w: u32, h: u32, ss: u32| {
            let mut s = SequenceHeader { film_grain_params_present: true, ..Default::default() };
            (s.color_config.num_planes, s.color_config.bit_depth) = (3, 10);
            (s.color_config.subsampling_x, s.color_config.subsampling_y) = (ss, ss);
            let mut f = FrameHeader { frame_width: w, upscaled_width: w, frame_height: h, show_frame: true, uses_lr: true, use_ref_frame_mvs: true, ..Default::default() };
            (f.mi_cols, f.mi_rows) = (w.div_ceil(8) * 2, h.div_ceil(8) * 2);
            f.film_grain.apply_grain = true;
            let kept = f.mi_cols as u64 * f.mi_rows as u64 * 9 + (0..3).map(|p| padded(f.mi_cols as usize, f.mi_rows as usize, (ss as usize, ss as usize), p)).map(|(w, h)| (w * h * 2) as u64).sum::<u64>();
            (frame(&s, &f, Filters::default()), kept)
        };
        let work = |samples: u64, frames: u64, bytes: u64| {
            frames * samples / 16 * (MI + 4 * MOTION + 6 * DEBLOCK + CDEF + RESTORE) + samples * (3 * SHOW + GRAIN) + bytes * IN
        };
        let (film, kept) = of(8192, 4352, 1);
        assert!(4 * (8 * kept + film) <= HOST.max_bytes, "{}", 8 * kept + film);
        assert!(4 * work(8192 * 4352, 2, 10 << 20) <= HOST.max_work, "{}", work(8192 * 4352, 2, 10 << 20));
        assert!(4 * 8192 * 8192 <= HOST.max_pixels && 4 * of(8192, 8192, 0).0 <= HOST.max_bytes);
        assert!(4 * work(8192 * 8192, 1, 20 << 20) <= HOST.max_work, "{}", work(8192 * 8192, 1, 20 << 20));
    }
}
