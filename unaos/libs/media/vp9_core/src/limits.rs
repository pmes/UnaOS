// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CODECSIZE (LEDGER SR10633, SR10635): VP9's own numbers for [`crate::budget`]: its largest real use, its costs, and what a frame and
//! a picture hold.

use crate::frame::{FrameBuf, MvRef};
use crate::loopfilter::LfCell;
use crate::modeinfo::ModeInfo;

/// The largest real use assumed: a film at the most level 6.2 holds (35,651,584 samples, 8,192 by 4,352), 4:2:0 and as many
/// bytes at 8 bits as at 12: eight references, the frame before, the frame over them and its picture, 1.23 GB; a superframe of
/// 10 MB that codes two such frames: 4.1 x 10^9 of work. No level is asked: the caller's budget is what refuses.
///
/// The work of one `w` by `h` picture with every tool on, of one bit a pixel: what a caller multiplies for a picture's share.
pub const fn picture_work(w: u32, h: u32) -> u64 {
    HEADER + (w.div_ceil(8) as u64 * h.div_ceil(8) as u64) * (MI + CELL + FILTER) + w as u64 * h as u64 * 3 * SHOW + w as u64 * h as u64 / 8 * IN
}

// Counts of basic steps (budget_core's unit), the dearest tools assumed; fixed, whatever a build does in a second.
/// A frame's headers, its probabilities copied and adapted, its counts.
pub(crate) const HEADER: u64 = 100_000;
/// An 8x8 block of the tile decode: modes, tokens, and for each of 96 samples a prediction of eight taps both ways and a transform.
pub(crate) const MI: u64 = 2_000;
/// Its cell for the loop filter.
pub(crate) const CELL: u64 = 10;
/// An 8x8 block of the loop filter (96 samples, seven steps each).
pub(crate) const FILTER: u64 = 700;
/// A sample of the picture given out.
pub(crate) const SHOW: u64 = 1;
/// A sample predicted from a second reference, or from one of another scale, beside what a block costs anyway.
pub(crate) const PREDICT: u64 = 10;
/// A byte of the compressed data: as many as 8 symbols, each some twelve steps.
pub(crate) const IN: u64 = 100;

/// What a decoder takes whatever the frame's size: the contexts, the counts, the scratch of one block.
const FIXED: u64 = 256 << 10;

/// The bytes a frame buffer holds.
pub(crate) fn buffer(f: &FrameBuf) -> u64 {
    f.planes.iter().map(|p| p.data.len() as u64 * 2).sum::<u64>() + (f.mvs.len() * size_of::<MvRef>() + size_of::<FrameBuf>()) as u64
}

/// The bytes of a `w` by `h` picture given out.
pub(crate) fn picture(w: u32, h: u32, ss_x: u8, ss_y: u8) -> u64 {
    let (w, h) = (w as u64, h as u64);
    2 * (w * h + 2 * ((w + ss_x as u64) >> ss_x) * ((h + ss_y as u64) >> ss_y))
}

/// The most bytes the decoding of a `w` by `h` frame holds beside what the decoder held before it.
pub(crate) fn frame(w: u32, h: u32, ss_x: u8, ss_y: u8, shown: bool) -> u64 {
    let (mc, mr) = (w.div_ceil(8) as u64, h.div_ceil(8) as u64);
    let luma = mc.div_ceil(8) * mr.div_ceil(8) * 4096;
    let made = 2 * (luma + 2 * (luma >> (ss_x + ss_y))) + mc * mr * size_of::<MvRef>() as u64;
    // A record, its place in the grid and the filter's cell for each 8x8 unit; the contexts above.
    let records = mc * mr * (size_of::<ModeInfo>() + 4 + size_of::<LfCell>()) as u64 + 8 * mc + 256;
    // Both segment maps.
    FIXED + made + 2 * mc * mr + records.max(if shown { picture(w, h, ss_x, ss_y) } else { 0 })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::budget::Budget;

    /// The host's, with memory to spare.
    const HOST: Budget = Budget::for_host_of(u64::MAX);

    /// Four times a film at the top of level 6.2 fits a host's budget: its samples, a full store of references with the frame over
    /// them, the work of a superframe of two frames and 10 MB.
    #[test]
    fn a_host_has_four_times_the_largest_real_use() {
        let (w, h) = (8192u32, 4352u32);
        let mis = (w / 8 * h / 8) as u64;
        let kept = (w * h) as u64 * 3 + mis * size_of::<MvRef>() as u64;
        let held = 9 * kept + mis + frame(w, h, 1, 1, true);
        assert!(4 * (w * h) as u64 <= HOST.max_output && 4 * held <= HOST.max_bytes, "{held}");
        let work = 2 * mis * (MI + FILTER) + (w * h) as u64 * SHOW + (10 << 20) * IN;
        assert!(4 * work <= HOST.max_work, "{work}");
    }
}
