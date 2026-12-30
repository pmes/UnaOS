// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CODECSIZE (LEDGER SR10630, SR10635): VP8's own numbers for [`crate::budget`].

use crate::budget::Budget;

/// The largest real use assumed: a film of 7,680 by 4,320 (five frame buffers and the records: 262 MB; a frame of
/// 2 MB: 4 x 10^8 of work) and a WebP of 64 Mpx (one buffer). VP8 has no levels, so nothing else bounds a frame.
pub const DEFAULT: Budget = Budget { max_pixels: 1 << 28, max_bytes: 1 << 30, max_work: 1 << 32, live: None };

// Measured on the WebM in the tree at 48f9cd707 + SR10635, optimised: 2,000 to 2,300 ns a macroblock, filter and all.
/// A macroblock of modes, residual and prediction.
pub(crate) const MB: u64 = 2_000;
/// A macroblock of loop filter.
pub(crate) const FILTER: u64 = 800;
/// A byte of the compressed frame.
pub(crate) const IN: u64 = 16;
/// A pixel painted to RGBA.
pub(crate) const PAINT: u64 = 6;

#[cfg(test)]
mod tests {
    use super::*;

    /// Four times 8K fits the default: its samples, the bytes of five buffers, the work of a frame of 2 MB.
    #[test]
    fn the_default_is_four_times_the_largest_real_use() {
        let (cols, rows) = (480, 270);
        assert!(4 * (cols * rows * 256) as u64 <= DEFAULT.max_pixels && 4 << 26 <= DEFAULT.max_pixels);
        assert!(4 * crate::Decoder::need(cols, rows, 5) <= DEFAULT.max_bytes, "{}", crate::Decoder::need(cols, rows, 5));
        assert!(4 * ((cols * rows) as u64 * (MB + FILTER) + (2 << 20) * IN) <= DEFAULT.max_work);
    }
}
