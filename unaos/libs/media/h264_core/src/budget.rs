// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CODECSIZE (LEDGER SR10631): what one decoder may hold. A picture is held to the highest level first
//! ([`MAX_FRAME_MBS`]: past it the parameter set is invalid), then to its caller's [`Budget`], before a buffer is taken;
//! every buffer whose size a stream states is taken fallibly ([`filled`]).

use alloc::vec::Vec;

use crate::{Error, Result};

/// MaxFS of level 6.2, the highest (Table A-1): the macroblocks of one frame.
pub const MAX_FRAME_MBS: u32 = 139_264;

/// [`Error::Unsupported`]'s words for a picture past the caller's [`Budget`]: [`Error::over_budget`].
pub const OVER_BUDGET: &str = "over the decode budget";
/// [`Error::Unsupported`]'s words for a buffer the heap would not give.
pub const NO_MEMORY: &str = "out of memory";

/// The most one decoder may hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    /// Luma samples of one frame, whole macroblocks counted.
    pub max_pixels: u64,
    /// Bytes held at one moment by everything the decoder keeps: the decoded picture buffer with its motion, the picture
    /// being decoded and its macroblock records, and the output frames not yet taken. The compressed data is not counted.
    pub max_bytes: u64,
}

impl Budget {
    /// The largest frame of level 6.2 and 1 GiB: eight pictures of that size, or a full buffer of 16 at 4,096 by 2,304.
    pub const DEFAULT: Budget = Budget { max_pixels: MAX_FRAME_MBS as u64 * 256, max_bytes: 1 << 30 };

    /// `bytes` in all; a frame of 4:2:0 cannot have more samples than that.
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
