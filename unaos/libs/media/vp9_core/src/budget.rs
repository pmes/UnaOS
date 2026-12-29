// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CODECSIZE (LEDGER SR10633): what one decoder may hold. A frame is held to the highest level first ([`MAX_FRAME_AREA`]:
//! past it the header is invalid), then to its caller's [`Budget`], before a buffer is taken; every buffer whose size a
//! stream states is taken fallibly ([`filled`]).

use crate::frame::{FrameBuf, MvRef};
use crate::loopfilter::LfCell;
use crate::modeinfo::ModeInfo;
use crate::{Error, Result};
use alloc::vec::Vec;

/// The luma picture size of levels 6 to 6.2, the highest.
pub const MAX_FRAME_AREA: u64 = 35_651_584;

/// [`Error::Unsupported`]'s words for a frame past the caller's [`Budget`]: [`Error::over_budget`].
pub const OVER_BUDGET: &str = "over the decode budget";
/// [`Error::Unsupported`]'s words for a buffer the heap would not give.
pub const NO_MEMORY: &str = "out of memory";

/// What a decoder takes whatever the frame's size: the contexts, the counts, the scratch of one block.
const FIXED: u64 = 256 << 10;

/// The most one decoder may hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    /// Luma samples of one frame.
    pub max_pixels: u64,
    /// Bytes held at one moment by everything the decoder keeps: the reference frames with their motion vectors, the frame
    /// being decoded with its block records and segment maps, and the picture given out. The compressed data is not counted.
    pub max_bytes: u64,
}

impl Budget {
    /// The largest frame of level 6.2 and 1.5 GiB: eight references of that size, the frame before, the frame over them and
    /// its picture.
    pub const DEFAULT: Budget = Budget { max_pixels: MAX_FRAME_AREA, max_bytes: 3 << 29 };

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
    let mut o = with_room(n)?;
    o.resize(n, v);
    Ok(o)
}

/// An empty list with room for `n`, reserved fallibly.
pub(crate) fn with_room<T>(n: usize) -> Result<Vec<T>> {
    let mut o = Vec::new();
    o.try_reserve_exact(n).map_err(|_| Error::Unsupported(NO_MEMORY))?;
    Ok(o)
}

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
