// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CODECSIZE (LEDGER SR10637): HEVC's own numbers for [`crate::budget`]: its costs, and what a picture holds. The buffers
//! themselves are still taken infallibly, after the whole of a picture was asked for.

use crate::budget::{Budget, Meter, Refused};
use crate::picture::{Picture, PuMotion, SaoParams};
use crate::ps::Sps;
use crate::{ChromaFormat, Frame};

/// The work of one `w` by `h` picture in 4:4:4 with every tool on, of one bit a pixel: what a caller multiplies for a
/// picture's share.
pub const fn picture_work(w: u32, h: u32) -> u64 {
    // whole coding tree blocks of 64
    let n = w.div_ceil(64) as u64 * h.div_ceil(64) as u64 * 4096;
    SLICE + 3 * n * (SAMPLE + DEBLOCK + SAO + SHOW + MADE) + n / 8 * IN
}

// Counts of basic steps (budget_core's unit), the dearest tools assumed; fixed, whatever a build does in a second.
/// A sample of any plane read, predicted (two references of eight taps both ways) and put together.
pub(crate) const SAMPLE: u64 = 30;
/// A sample's share of the deblocking filter, both ways, and of SAO.
pub(crate) const DEBLOCK: u64 = 6;
pub(crate) const SAO: u64 = 5;
/// A sample of a frame that goes out: cropped and narrowed.
pub(crate) const SHOW: u64 = 2;
/// A sample of a picture made, its records with it: a slice that ends at its first block has made one all the same (SR10753).
pub(crate) const MADE: u64 = 2;
/// A sample hashed, when the stream carries a hash.
pub(crate) const HASH: u64 = 20;
/// A slice's header, lists and contexts.
pub(crate) const SLICE: u64 = 20_000;
/// A parameter set: the 48 tables of its scaling lists (22 KB), its reference sets, and the ones it takes the place of (SR10757).
pub(crate) const SET: u64 = 60_000;
/// A byte of a packet, for the lengths before its units, gone through twice.
pub(crate) const PREFIX: u64 = 1;
/// The facts of one slice kept with its picture: its weights, and its lists in the log.
pub(crate) const SLICE_BYTES: u64 = 2048;
/// A byte of the compressed data: as many as 8 symbols, each some twenty steps.
pub(crate) const IN: u64 = 150;

// ---- HEVCJOIN (SR10770): the bounds of the other hevc_core (SR2080) ----
/// The luma samples of the largest picture any level has (7.2).
pub(crate) const MAX_PICTURE: u64 = 142_606_336;
/// The film's work is counted in luma samples gone over, a picture decoded and filtered once being 4 a sample: this many for each byte of it. The
/// least a coder can say of a still 8K picture is about 120 bytes (8,640 blocks of 64 by 64, a tenth of a bit each, and the header), 1.2 million
/// samples gone over a byte; this is over three times that.
const FILM_BYTE: u64 = 1 << 22;
/// And this many beyond what its bytes allow: fifteen 8K pictures. Less where the budget's work is less: a sample gone over is some 16 units of it.
const FILM: u64 = 1 << 31;
const FILM_UNITS: u64 = 16;
/// Reading a unit, whatever its length; the passes over a picture beside its slices: made, filtered, written out.
pub(crate) const UNIT_SAMPLES: u64 = 4096;
pub(crate) const PASSES: u64 = 3;

/// The work of a whole film, from the decoder's making to its end, whatever budgets its calls are given: one count (SR2080). The budget's own is
/// a call's.
#[derive(Clone, Copy, Debug)]
pub(crate) struct FilmWork {
    left: u64,
    /// It ran out once: the film is over. Were the next bytes to buy more, a hostile film would be decoded to its end.
    over: bool,
}

impl FilmWork {
    pub fn new(b: &Budget) -> FilmWork {
        FilmWork { left: (b.max_work / FILM_UNITS).min(FILM), over: false }
    }

    /// `n` more bytes of the film are read.
    pub fn fed(&mut self, n: usize) {
        self.left = self.left.saturating_add((n as u64).saturating_mul(FILM_BYTE));
    }

    pub fn left(&self) -> u64 {
        if self.over { 0 } else { self.left }
    }

    /// `n` more samples are about to be gone over.
    pub fn spend(&mut self, n: u64) -> Result<(), Refused> {
        if n > self.left() {
            self.over = true;
            return Err(Refused::Work);
        }
        self.left -= n;
        Ok(())
    }
}

/// A meter that refuses nothing, for the filters over one picture that is there already.
pub(crate) fn one_picture() -> Meter {
    Meter::new(Budget::new(u64::MAX, u64::MAX, u64::MAX))
}

/// The samples of every plane of `n` luma samples.
pub(crate) fn samples(n: u64, c: ChromaFormat) -> u64 {
    let (sw, sh) = c.sub();
    if c == ChromaFormat::Mono { n } else { n + 2 * (n / (sw * sh) as u64) }
}

/// The records of a 4x4 block, with its place in the z-scan and its refine count; of a coding tree block.
const BLOCK: u64 = size_of::<PuMotion>() as u64 + 5 + 4 + 1;
const TREE: u64 = size_of::<SaoParams>() as u64 + 4 + 12;

/// The bytes a stored picture holds.
pub(crate) fn picture(p: &Picture) -> u64 {
    let planes: usize = p.planes.iter().map(|p| p.data.len() * 2).sum();
    planes as u64 + p.motion.len() as u64 * BLOCK + p.sao.len() as u64 * TREE + p.slices.len() as u64 * SLICE_BYTES
}

/// The bytes of the frame `n` samples go out as, at most: a byte each, above 8 bits as decoded beside that, and [`FRAME`].
pub(crate) fn shown(n: u64, deep: bool) -> u64 {
    (if deep { 3 * n } else { n }) + FRAME
}

/// A slot in the list of the frames that wait: the [`Frame`] itself, with the heads of its buffers (SR10787).
pub(crate) const SLOT: u64 = size_of::<Frame>() as u64;
/// What a frame holds beside its samples: its slot, and for each of its six buffers at most 32 bytes of the heap's own (a head and the rounding: glibc's
/// smallest piece is 32 bytes, for one). A picture of one sample was counted as one byte, and held some two hundred.
pub(crate) const FRAME: u64 = SLOT + 6 * 32;

/// What `hold_total` does not ask: that the live heap has `n` bytes now, for buffers that are taken infallibly.
pub(crate) fn live(m: &Meter, n: u64) -> Result<(), Refused> {
    match m.budget().live {
        Some(l) if ((l.free)() as u64) < n.saturating_add(l.keep) => Err(Refused::Memory),
        _ => Ok(()),
    }
}

/// What a picture needs beside itself: SAO's copy, and the frame.
pub(crate) fn beside(n: u64, deep: bool) -> u64 {
    2 * n + shown(n, deep)
}

/// The bytes of a picture to be made, its scans among them, before they are.
pub(crate) fn made(sps: &Sps, c: ChromaFormat) -> u64 {
    let ctbs = sps.size_in_ctbs() as u64;
    samples(sps.width as u64 * sps.height as u64, c) * 2 + (ctbs << (2 * (sps.log2_ctb - 2))) * BLOCK + ctbs * TREE
}

/// The bytes of a frame that waits: what [`shown`] asked for, by its own planes.
pub(crate) fn frame(f: &Frame) -> u64 {
    #[cfg(test)]
    MEASURED.with(|m| m.set(m.get() + 1));
    let wide = f.planes16.as_ref().map_or(0, |p| p.iter().map(|p| p.len() * 2).sum::<usize>());
    (f.planes.iter().map(|p| p.len()).sum::<usize>() + wide) as u64 + FRAME
}

#[cfg(test)]
std::thread_local! {
    /// The frames [`frame`] went over (SR10783).
    pub(crate) static MEASURED: core::cell::Cell<u64> = const { core::cell::Cell::new(0) };
}
