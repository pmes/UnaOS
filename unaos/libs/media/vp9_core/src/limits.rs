// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CODECSIZE (LEDGER SR10633, SR10635): VP9's own numbers for [`crate::budget`]: its default, its costs, and what a frame and
//! a picture hold.

use crate::budget::Budget;
use crate::frame::{FrameBuf, MvRef};
use crate::loopfilter::LfCell;
use crate::modeinfo::ModeInfo;

/// The largest real use assumed: a film at the most level 6.2 holds (35,651,584 samples, 8,192 by 4,352), 4:2:0 and as many
/// bytes at 8 bits as at 12: eight references, the frame before, the frame over them and its picture, 1.23 GB; a superframe of
/// 10 MB that codes two such frames: 4.1 x 10^9 of work. No level is asked: the caller's budget is what refuses.
pub const DEFAULT: Budget = Budget { max_pixels: 1 << 28, max_bytes: 5 << 30, max_work: 1 << 34, live: None };

// Measured optimised (SR10635) on the two films in the tree, of 0.07 bits a sample: 23 to 26 ns a sample, counted 43 to 50; a
// denser stream costs more.
/// A frame's headers, its probabilities copied and adapted, its counts.
pub(crate) const HEADER: u64 = 100_000;
/// An 8x8 block of the tile decode: modes, tokens, prediction, transforms.
pub(crate) const MI: u64 = 2_000;
/// An 8x8 block of the loop filter.
pub(crate) const FILTER: u64 = 700;
/// A sample of the picture given out.
pub(crate) const SHOW: u64 = 1;
/// A byte of the compressed data.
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

    /// Four times a film at the top of level 6.2 fits the default: its samples, a full store of references with the frame over
    /// them, the work of a superframe of two frames and 10 MB.
    #[test]
    fn the_default_is_four_times_the_largest_real_use() {
        let (w, h) = (8192u32, 4352u32);
        let mis = (w / 8 * h / 8) as u64;
        let kept = (w * h) as u64 * 3 + mis * size_of::<MvRef>() as u64;
        let held = 9 * kept + mis + frame(w, h, 1, 1, true);
        assert!(4 * (w * h) as u64 <= DEFAULT.max_pixels && 4 * held <= DEFAULT.max_bytes, "{held}");
        let work = 2 * mis * (MI + FILTER) + (w * h) as u64 * SHOW + (10 << 20) * IN;
        assert!(4 * work <= DEFAULT.max_work, "{work}");
    }
}
