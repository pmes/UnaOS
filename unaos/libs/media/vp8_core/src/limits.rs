// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CODECSIZE (LEDGER SR10630, SR10635): VP8's own numbers for [`crate::budget`].

/// The largest real use assumed: a film of 7,680 by 4,320 (five frame buffers and the records: 262 MB; a frame of
/// 2 MB: 4 x 10^8 of work) and a WebP of 64 Mpx (one buffer). VP8 has no levels, so nothing else bounds a frame.
///
/// The work of one `w` by `h` picture with every tool on, of one bit a pixel: what a caller multiplies for a picture's share.
pub const fn picture_work(w: u32, h: u32) -> u64 {
    (w.div_ceil(16) as u64 * h.div_ceil(16) as u64) * (MB + FILTER) + w as u64 * h as u64 / 8 * IN
}

// Counts of basic steps (budget_core's unit), the dearest tools assumed; fixed, whatever a build does in a second.
/// A macroblock's record cleared.
pub(crate) const CLEAR: u64 = 16;
/// A macroblock of modes, residual and prediction (384 samples, some five steps each).
pub(crate) const MB: u64 = 2_000;
/// A macroblock of loop filter (two steps a sample).
pub(crate) const FILTER: u64 = 800;
/// A byte of the compressed frame.
pub(crate) const IN: u64 = 16;
/// A pixel painted to RGBA.
pub(crate) const PAINT: u64 = 6;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::budget::Budget;

    /// The host's, with memory to spare.
    const HOST: Budget = Budget::for_host_of(u64::MAX);

    /// Four times 8K fits a host's budget: its samples, the bytes of five buffers, the work of a frame of 2 MB.
    #[test]
    fn a_host_has_four_times_the_largest_real_use() {
        let (cols, rows) = (480, 270);
        assert!(4 * (cols * rows * 256) as u64 <= HOST.max_pixels && 4 << 26 <= HOST.max_pixels);
        assert!(4 * crate::Decoder::need(cols, rows, 5) <= HOST.max_bytes, "{}", crate::Decoder::need(cols, rows, 5));
        assert!(4 * ((cols * rows) as u64 * (MB + FILTER) + (2 << 20) * IN) <= HOST.max_work);
    }
}
