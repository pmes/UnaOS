// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! PIXELSIZE (LEDGER SR10620): what one decode may make, hold and cost. A picture's file is attacker-shaped, so no number
//! read from it sizes a buffer or a loop before it is held to a [`Budget`]: past it the answer is [`Error::TooLarge`],
//! which a caller shows as a missing picture. Every buffer a file sizes is taken through the budget and fallibly, so a heap
//! with less room answers [`Error::OutOfMemory`], never an abort.

use alloc::vec::Vec;

use crate::Error;

const MIB: u64 = 1 << 20;

/// The most one decode may make, hold and cost.
#[derive(Clone, Copy, Debug)]
pub struct Budget {
    /// Pixels of output: width x height x the frames kept (one, for a still or a streamed animation).
    pub max_pixels: u64,
    /// Bytes held at one moment, output included and the file itself not. Fixed tables (under 256 KiB) come on top.
    pub max_bytes: u64,
    /// Units of work, a unit being about a nanosecond of the x86_64 kernel's soft-float build ([`cost`]): for a whole
    /// decode, and for each step of an [`crate::Animation`].
    pub max_work: u64,
    /// The heap itself, asked again at each allocation.
    pub live: Option<Live>,
}

/// A heap others take from too: `free` says what it has now, and `keep` bytes stay free whatever the decode was promised.
#[derive(Clone, Copy, Debug)]
pub struct Live {
    pub free: fn() -> usize,
    pub keep: u64,
}

/// The work of a unit of each decoder (measured: the ledger row).
pub(crate) mod cost {
    /// A byte of DEFLATE, a byte it makes, a pixel made of those.
    pub const DEFLATE_IN: u64 = 24;
    pub const DEFLATE_OUT: u64 = 5;
    pub const PNG_PIXEL: u64 = 12;
    /// One APNG pixel blended in single precision, which a soft-float build calls a function for at every step.
    pub const BLEND_F32: u64 = 400;
    /// One coefficient or upsampled sample of a JPEG, a byte of its scans, one coefficient a refinement looks at.
    pub const JPEG_SAMPLE: u64 = 10;
    pub const JPEG_IN: u64 = 24;
    pub const JPEG_WALK: u64 = 2;
    pub const GIF_IN: u64 = 12;
    pub const GIF_PIXEL: u64 = 12;
    pub const WEBP_IN: u64 = 16;
    pub const WEBP_PIXEL: u64 = 24;
    pub const RAW_PIXEL: u64 = 60;
    /// A pixel of a BMP or a QOI, or of a canvas cleared or copied.
    pub const PLAIN: u64 = 5;
}

/// What a machine keeps free and the most one decode takes: a heap of 256 MiB, or (aarch64) of 48.
const KEEP: u64 = if cfg!(target_arch = "aarch64") { 16 * MIB } else { 64 * MIB };
const CAP: u64 = if cfg!(target_arch = "aarch64") { 16 * MIB } else { 128 * MIB };

impl Budget {
    /// The host's: two of the largest picture a decoder takes ([`crate::MAX_PIXELS`]), 1.5 GiB and a minute. The plain
    /// `decode`s use it. Only a caller that asks for every frame at once meets the pixels with frames in them: an
    /// [`crate::Animation`] holds one, however long it plays.
    pub const DEFAULT: Budget = Budget { max_pixels: 1 << 27, max_bytes: 3 << 29, max_work: 1 << 36, live: None };

    /// The work of a kernel's still, and of one step of its animation (within the desktop's own pass).
    pub const STILL_WORK: u64 = 3 << 29;
    pub const STEP_WORK: u64 = 1 << 27;
    /// The pixels of an animation a kernel plays: 1920 x 1088 and a little.
    pub const STEP_PIXELS: u64 = 1 << 21;

    /// `n` bytes, all of which may be the output, and a kernel's still's work.
    pub const fn of_bytes(n: u64) -> Budget {
        Budget { max_pixels: n / 4, max_bytes: n, max_work: Self::STILL_WORK, live: None }
    }

    /// Of `free` bytes: half, or what is over `keep`, or `cap`, the least of them.
    pub const fn of_free(free: u64, keep: u64, cap: u64) -> Budget {
        let mut n = free / 2;
        if free.saturating_sub(keep) < n {
            n = free.saturating_sub(keep);
        }
        Self::of_bytes(if n > cap { cap } else { n })
    }

    /// A kernel's, its heap having `free` bytes free (what is open already is thereby counted): [`of_free`](Self::of_free)
    /// with 64 MiB kept and 128 at most, on aarch64 16 and 16.
    pub const fn of_heap(free: usize) -> Budget {
        Self::of_free(free as u64, KEEP, CAP)
    }

    /// [`of_heap`](Self::of_heap) of what `free` answers now, and asked again at each allocation: what is kept stays free
    /// though others take from the heap meanwhile.
    pub fn of_live(free: fn() -> usize) -> Budget {
        Budget { live: Some(Live { free, keep: KEEP }), ..Self::of_heap(free()) }
    }

    /// For an animation the desktop's own pass steps: a screen's pixels, and little work a step.
    pub fn stepped(self) -> Budget {
        Budget { max_pixels: self.max_pixels.min(Self::STEP_PIXELS), max_work: self.max_work.min(Self::STEP_WORK), ..self }
    }

    /// This one with `n` bytes held by something else.
    pub fn less(self, n: u64) -> Budget {
        Budget { max_bytes: self.max_bytes.saturating_sub(n), ..self }
    }

    pub(crate) fn pixels(&self, n: u64) -> Result<(), Error> {
        if n > self.max_pixels { Err(Error::TooLarge) } else { Ok(()) }
    }

    pub(crate) fn bytes(&self, n: u64) -> Result<(), Error> {
        if n > self.max_bytes { Err(Error::TooLarge) } else { Ok(()) }
    }

    /// The sum of `n` things at `c` each, held to the work.
    pub(crate) fn work(&self, parts: &[(u64, u64)]) -> Result<(), Error> {
        let sum = parts.iter().fold(0u64, |s, &(n, c)| s.saturating_add(n.saturating_mul(c)));
        if sum > self.max_work { Err(Error::TooLarge) } else { Ok(()) }
    }

    /// The RGBA bytes of ONE `w x h` canvas, when `frames` of them are within the pixels.
    pub(crate) fn canvas(&self, w: u32, h: u32, frames: usize) -> Result<usize, Error> {
        let len = crate::rgba_len(w, h)?;
        self.pixels((len as u64 / 4).saturating_mul(frames as u64))?;
        Ok(len)
    }

    /// `n` more bytes are about to be taken: the live heap keeps its own. (Under a page is not worth its lock.)
    pub(crate) fn take(&self, n: usize) -> Result<(), Error> {
        match self.live {
            Some(l) if n >= 4096 && ((l.free)() as u64) < (n as u64).saturating_add(l.keep) => Err(Error::OutOfMemory),
            _ => Ok(()),
        }
    }

    /// `n` times `v`.
    pub(crate) fn filled<T: Clone>(&self, n: usize, v: T) -> Result<Vec<T>, Error> {
        let mut o = self.empty(n)?;
        o.resize(n, v);
        Ok(o)
    }

    pub(crate) fn zeroed(&self, n: usize) -> Result<Vec<u8>, Error> {
        self.filled(n, 0)
    }

    pub(crate) fn copied(&self, s: &[u8]) -> Result<Vec<u8>, Error> {
        let mut o = self.empty(s.len())?;
        o.extend_from_slice(s);
        Ok(o)
    }

    /// Room for `n`, and nothing in it.
    pub(crate) fn empty<T>(&self, n: usize) -> Result<Vec<T>, Error> {
        self.take(n.saturating_mul(core::mem::size_of::<T>()))?;
        let mut o = Vec::new();
        o.try_reserve_exact(n).map_err(|_| Error::OutOfMemory)?;
        Ok(o)
    }

    /// `s` appended; the vector grows by doubling (at most three times its length is held while it moves).
    pub(crate) fn append<T: Copy>(&self, v: &mut Vec<T>, s: &[T]) -> Result<(), Error> {
        self.grow(v, s.len())?;
        v.extend_from_slice(s);
        Ok(())
    }

    /// `x` pushed, as [`append`](Self::append).
    pub(crate) fn push<T>(&self, v: &mut Vec<T>, x: T) -> Result<(), Error> {
        self.grow(v, 1)?;
        v.push(x);
        Ok(())
    }

    fn grow<T>(&self, v: &mut Vec<T>, more: usize) -> Result<(), Error> {
        if v.capacity() - v.len() < more {
            self.take((v.len() + more).max(v.capacity() * 2).saturating_mul(core::mem::size_of::<T>()))?;
        }
        v.try_reserve(more).map_err(|_| Error::OutOfMemory)
    }
}

impl Default for Budget {
    fn default() -> Self {
        Self::DEFAULT
    }
}
