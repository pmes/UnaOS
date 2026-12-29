// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CODECSIZE (LEDGER SR10630): what one decoder may hold. VP8 has no levels, so a frame is held to its caller's
//! [`Budget`] alone, before a buffer is taken; every buffer whose size a stream states is taken fallibly ([`filled`]).

use alloc::vec::Vec;

use crate::{Error, Result};

/// [`Error::Malformed`]'s words for a frame past its [`Budget`]: [`Error::over_budget`].
pub const OVER_BUDGET: &str = "vp8: over the decode budget";
/// [`Error::Malformed`]'s words for a buffer the heap would not give.
pub const NO_MEMORY: &str = "vp8: out of memory";

/// The most one decoder may hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    /// Luma samples of one frame, whole macroblocks counted.
    pub max_pixels: u64,
    /// Bytes held at one moment by everything the decoder keeps: the reference frames, the frame being decoded, the
    /// macroblock records and the filter levels. The compressed frame is not counted.
    pub max_bytes: u64,
}

impl Budget {
    /// 64 Mpx and 128 MiB: one key frame of 8,192 by 8,192 (a still), or five references of 3,840 by 2,160 (a film).
    pub const DEFAULT: Budget = Budget { max_pixels: 1 << 26, max_bytes: 128 << 20 };

    /// `bytes` in all; a frame of 4:2:0 cannot have more samples than that.
    pub const fn of_bytes(bytes: u64) -> Budget {
        Budget { max_pixels: bytes, max_bytes: bytes }
    }

    pub(crate) fn pixels(&self, n: u64) -> Result<()> {
        if n > self.max_pixels { Err(Error::Malformed(OVER_BUDGET)) } else { Ok(()) }
    }

    pub(crate) fn bytes(&self, n: u64) -> Result<()> {
        if n > self.max_bytes { Err(Error::Malformed(OVER_BUDGET)) } else { Ok(()) }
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
    o.try_reserve_exact(n).map_err(|_| Error::Malformed(NO_MEMORY))?;
    o.resize(n, v);
    Ok(o)
}
