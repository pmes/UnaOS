// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CODECSIZE (LEDGER SR10631, SR10635): H.264's own numbers for [`crate::budget`].

/// The largest real use assumed: a film at the most level 6.2 holds (139,264 macroblocks a picture, 8,192 by 4,352; five
/// references, the picture being decoded and one going out: 633 MB; an access unit of 10 MB: 2.8 x 10^9 of work). No level is
/// asked: a picture past 6.2 opens where the caller's budget has the room. The host hands over an access unit a call; one
/// that hands over a whole film at once counts it whole.
///
/// The work of one `w` by `h` picture with every tool on, of one bit a pixel: what a caller multiplies for a picture's share.
pub const fn picture_work(w: u32, h: u32) -> u64 {
    (w.div_ceil(16) as u64 * h.div_ceil(16) as u64) * (MB + END + 200) + w as u64 * h as u64 / 8 * IN
}

/// The macroblocks a side may have: past it a picture's numbers are refused as invalid (16,384 samples).
pub(crate) const MAX_SIDE_MBS: u32 = 1024;

// Counts of basic steps (budget_core's unit), the dearest tools assumed; fixed, whatever a build does in a second.
/// A macroblock read, predicted (each of its 384 samples from two references by six taps both ways) and put together, skipped or not.
pub(crate) const MB: u64 = 7_000;
/// A macroblock of a picture's end: the deblocking filter, the marks, a frame going out.
pub(crate) const END: u64 = 2_000;
/// A slice's lists and contexts.
pub(crate) const SLICE: u64 = 20_000;
/// A frame inferred by a gap in frame_num, its samples shared.
pub(crate) const GAP: u64 = 1_000;
/// A byte of the compressed data: its symbols (as many as 8 of CABAC, each some twenty steps).
pub(crate) const IN: u64 = 150;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::budget::Budget;

    /// The host's, with memory to spare.
    const HOST: Budget = Budget::for_host_of(u64::MAX);
    use crate::picture::{PicState, Picture};

    /// Four times a film at the top of level 6.2 fits a host's budget: its samples, its bytes, the work of an access unit of 10 MB.
    #[test]
    fn a_host_has_four_times_the_largest_real_use() {
        let mbs = 139_264u64;
        assert!(4 * mbs * 256 <= HOST.max_output);
        let held = mbs * (6 * Picture::MB + PicState::MB + 384) as u64;
        assert!(4 * held <= HOST.max_bytes, "{held}");
        assert!(4 * (mbs * (MB + END + Picture::MB as u64 / 8 + 60) + (10 << 20) * IN) <= HOST.max_work);
    }
}
