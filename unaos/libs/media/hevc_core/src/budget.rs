// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Stria (A/V) — seam `shared-core` (what a stream may ask of the decoder).
//!
//! HEVC-BUDGET (LEDGER SR2080): three limits the caller states ([`crate::Decoder::new`]), asked BEFORE the memory or the work,
//! and answered with an ordinary error that names the limit ([`Over`]). A picture's size is a few bits of a stream, and a
//! picture of nothing but skipped blocks takes a hundred bytes, so neither can be held to one picture's length: what is held is
//! the size of one picture, all that is held at once, and the samples gone over in the whole film.
//! TO BE SWAPPED for the house meter (the bench's, one crate) once its sha is given: the three limits, the running count and the kinds
//! of refusal are its own; only [`Budget`] is named outside this crate.

use crate::{Error, Result};
use h264_core::ChromaFormat;

/// What one decoder may use for one film or picture file. There is no default: who opens the file states its room.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    /// The luma samples of one picture.
    pub max_pixels: u64,
    /// The bytes of every picture held at once: references, those that wait to be shown or to be taken, the one being
    /// decoded and its working copies.
    pub max_bytes: u64,
    /// The samples gone over, a picture decoded and filtered once being 4 a luma sample: one count from the decoder's making to its
    /// end. Each byte of the film allows [`WORK_A_BYTE`] more, so a film of any length plays and a small one ends.
    pub max_work: u64,
}

impl Budget {
    /// A desktop's room. The largest a person's own files hold is 8K (8192 x 4320, level 6.2: phones and cameras), 35,389,440
    /// samples: a picture may be four times that (level 7.2's 142,606,336). 8K at 4:2:0 and ten bits is 0.2 GB a picture held;
    /// 4 GiB is five times the three a phone's stream holds, and over twice the seven the level allows. The work is fifteen 8K
    /// pictures beyond what the bytes allow. A kernel or a ring-3 program does not call this: it states what it has free.
    pub const fn for_host() -> Budget {
        Budget { max_pixels: 142_606_336, max_bytes: 4 << 30, max_work: 1 << 31 }
    }
}

/// The work a byte of the film allows. The least a coder can say of a still 8K picture is about 120 bytes (8,640 blocks of 64 by 64, a tenth
/// of a bit each, and the header), 1.2 million samples gone over a byte; this is over three times that.
pub const WORK_A_BYTE: u64 = 1 << 22;
/// The work of reading a NAL unit whatever its length: its parameter set or header, the copies of the active ones.
pub(crate) const NAL_WORK: u64 = 4096;
/// The passes over a picture beside its slices: made, deblocked and offset, written out.
pub(crate) const PASSES: u64 = 3;
/// What a slice leaves behind in its picture at most (its facts, its lists, its weights), in bytes.
pub(crate) const SLICE_BYTES: u64 = 2048;

/// The limit a stream went over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Over {
    Pixels,
    Bytes,
    Work,
}

impl From<Over> for Error {
    fn from(o: Over) -> Error {
        Error::Unsupported(match o {
            Over::Pixels => "a picture larger than the budget's pixels (HEVC-BUDGET)",
            Over::Bytes => "more memory than the budget's bytes (HEVC-BUDGET)",
            Over::Work => "more work than the budget's (HEVC-BUDGET)",
        })
    }
}

/// The budget and the running counts against it, for one film.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Meter {
    budget: Budget,
    /// The work done, and what the bytes fed so far allow beyond the budget's.
    spent: u64,
    earned: u64,
    /// The work ran out once: the film is over. Were the next bytes to buy more, a hostile film would be decoded to its end.
    over: bool,
    /// The bytes of the picture under decoding and its working copies.
    pub current: u64,
    /// The bytes of the frames that wait to be taken.
    pub waiting: u64,
}

impl Meter {
    pub fn new(budget: Budget) -> Meter {
        Meter { budget, spent: 0, earned: 0, over: false, current: 0, waiting: 0 }
    }
    pub fn budget(&self) -> Budget {
        self.budget
    }
    /// `n` more bytes of the film are read.
    pub fn fed(&mut self, n: usize) {
        self.earned = self.earned.saturating_add((n as u64).saturating_mul(WORK_A_BYTE));
    }
    /// The luma samples of slices the budget still buys.
    pub fn left(&self) -> u64 {
        if self.over {
            return 0;
        }
        self.budget.max_work.saturating_add(self.earned).saturating_sub(self.spent)
    }
    /// `n` more samples are about to be gone over.
    pub fn spend(&mut self, n: u64) -> Result<()> {
        if n > self.left() {
            self.over = true;
            return Err(Over::Work.into());
        }
        self.spent += n;
        Ok(())
    }
    /// `more` bytes are about to be asked for beside `stored`, the bytes of the stored pictures.
    pub fn hold(&self, stored: u64, more: u64) -> Result<()> {
        let all = stored.saturating_add(self.current).saturating_add(self.waiting).saturating_add(more);
        if all > self.budget.max_bytes { Err(Over::Bytes.into()) } else { Ok(()) }
    }
    pub fn picture(&self, w: u32, h: u32) -> Result<()> {
        if w as u64 * h as u64 > self.budget.max_pixels { Err(Over::Pixels.into()) } else { Ok(()) }
    }
}

/// The samples of a picture's three planes.
pub(crate) fn samples(w: usize, h: usize, chroma: ChromaFormat) -> u64 {
    let luma = w as u64 * h as u64;
    let (sw, sh) = chroma.sub();
    if chroma == ChromaFormat::Mono { luma } else { luma + 2 * (luma / (sw * sh) as u64) }
}

/// The bytes of the [`crate::Frame`] a picture is shown as, at most: its samples as decoded and narrowed.
pub(crate) fn frame_bytes(w: usize, h: usize, chroma: ChromaFormat) -> u64 {
    3 * samples(w, h, chroma)
}

#[cfg(test)]
#[test]
fn the_count_is_one_for_the_whole_film() {
    let mut m = Meter::new(Budget { max_work: 100, ..Budget::for_host() });
    assert!(m.spend(100).is_ok());
    m.fed(1);
    assert!(m.spend(WORK_A_BYTE).is_ok() && m.spend(1).is_err());
    m.fed(1);
    assert!(m.spend(1).is_err(), "over is over");
}
