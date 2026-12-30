// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CODECSIZE (LEDGER SR10631, SR10635): H.264's own numbers for [`crate::budget`].

use crate::budget::Budget;

/// The largest real use assumed: a film at the most level 6.2 holds (139,264 macroblocks a picture, 8,192 by 4,352; five
/// references, the picture being decoded and one going out: 633 MB; an access unit of 10 MB: 2.8 x 10^9 of work). No level is
/// asked: a picture past 6.2 opens where the caller's budget has the room. The host hands over an access unit a call; one
/// that hands over a whole film at once counts it whole.
pub const DEFAULT: Budget = Budget { max_pixels: 1 << 28, max_bytes: 3 << 30, max_work: 1 << 34, live: None };

/// The macroblocks a side may have: past it a picture's numbers are refused as invalid (16,384 samples).
pub(crate) const MAX_SIDE_MBS: u32 = 1024;

// Measured optimised (SR10635): the film in the tree 8,000 ns a macroblock (of 2 bytes), h264enc_core's noise 24,000 to 50,000
// (of 33 to 200 bytes).
/// A macroblock read, predicted and put together, skipped or not.
pub(crate) const MB: u64 = 7_000;
/// A macroblock of a picture's end: the deblocking filter, the marks, a frame going out.
pub(crate) const END: u64 = 2_000;
/// A slice's lists and contexts.
pub(crate) const SLICE: u64 = 20_000;
/// A frame inferred by a gap in frame_num, its samples shared.
pub(crate) const GAP: u64 = 1_000;
/// A byte of the compressed data.
pub(crate) const IN: u64 = 150;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::picture::{PicState, Picture};

    /// Four times a film at the top of level 6.2 fits the default: its samples, its bytes, the work of an access unit of 10 MB.
    #[test]
    fn the_default_is_four_times_the_largest_real_use() {
        let mbs = 139_264u64;
        assert!(4 * mbs * 256 <= DEFAULT.max_pixels);
        let held = mbs * (6 * Picture::MB + PicState::MB + 384) as u64;
        assert!(4 * held <= DEFAULT.max_bytes, "{held}");
        assert!(4 * (mbs * (MB + END + Picture::MB as u64 / 8 + 60) + (10 << 20) * IN) <= DEFAULT.max_work);
    }
}
