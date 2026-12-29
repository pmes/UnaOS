// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! PIXELSIZE (LEDGER SR10620): what one decode may make and hold. A picture's file is attacker-shaped, so no number read
//! from it sizes a buffer or a loop before it is held to a [`Budget`]: past it the answer is [`Error::TooLarge`], which a
//! caller shows as a missing picture. Every buffer a file sizes is taken fallibly ([`filled`], [`copied`], [`append`]),
//! so a heap with less room than the budget says answers [`Error::OutOfMemory`], never an abort.

use alloc::vec::Vec;

use crate::Error;

/// The most one decode may make and hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    /// Pixels of output: width x height x the frames kept (one, for a still or a streamed animation).
    pub max_pixels: u64,
    /// Bytes held at one moment, output included and the file itself not. Fixed tables (under 256 KiB) come on top.
    pub max_bytes: u64,
}

impl Budget {
    /// The host's: two of the largest picture a decoder takes ([`crate::MAX_PIXELS`]), 1.5 GiB. The plain `decode`s use it.
    pub const DEFAULT: Budget = Budget { max_pixels: 1 << 27, max_bytes: 3 << 29 };

    /// Three quarters of a heap of `heap` bytes, all of which may be the output.
    pub const fn of_heap(heap: usize) -> Budget {
        let max_bytes = heap as u64 / 4 * 3;
        Budget { max_pixels: max_bytes / 4, max_bytes }
    }

    pub(crate) fn pixels(&self, n: u64) -> Result<(), Error> {
        if n > self.max_pixels { Err(Error::TooLarge) } else { Ok(()) }
    }

    pub(crate) fn bytes(&self, n: u64) -> Result<(), Error> {
        if n > self.max_bytes { Err(Error::TooLarge) } else { Ok(()) }
    }

    /// The RGBA bytes of ONE `w x h` canvas, when `frames` of them are within the pixels.
    pub(crate) fn canvas(&self, w: u32, h: u32, frames: usize) -> Result<usize, Error> {
        let len = crate::rgba_len(w, h)?;
        self.pixels((len as u64 / 4).saturating_mul(frames as u64))?;
        Ok(len)
    }
}

impl Default for Budget {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// `n` times `v`, reserved fallibly.
pub(crate) fn filled<T: Clone>(n: usize, v: T) -> Result<Vec<T>, Error> {
    let mut o = Vec::new();
    o.try_reserve_exact(n).map_err(|_| Error::OutOfMemory)?;
    o.resize(n, v);
    Ok(o)
}

/// `s` copied, reserved fallibly.
pub(crate) fn copied(s: &[u8]) -> Result<Vec<u8>, Error> {
    let mut o = Vec::new();
    o.try_reserve_exact(s.len()).map_err(|_| Error::OutOfMemory)?;
    o.extend_from_slice(s);
    Ok(o)
}

/// `s` appended; the vector grows by doubling (at most three times its length is held while it moves).
pub(crate) fn append<T: Copy>(v: &mut Vec<T>, s: &[T]) -> Result<(), Error> {
    v.try_reserve(s.len()).map_err(|_| Error::OutOfMemory)?;
    v.extend_from_slice(s);
    Ok(())
}

/// `x` pushed, as [`append`].
pub(crate) fn push<T>(v: &mut Vec<T>, x: T) -> Result<(), Error> {
    v.try_reserve(1).map_err(|_| Error::OutOfMemory)?;
    v.push(x);
    Ok(())
}
