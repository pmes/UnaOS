// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! DEMUXSIZE (LEDGER SR10602): a fragmented track's samples held as runs. Samples that lie end to end, of one size, one
//! duration and one set of flags, are one entry however many there are: hours of PCM, or of empty text samples, cost what the
//! file spends on stating them. [`crate::table_at::TableAt`] answers from them as it does from a progressive table.

use alloc::vec::Vec;

use crate::{Error, Sample, Timebase, mp4};

/// `n` samples from `s` on (`n >= 1`); `k`: the first one's index in the track.
#[derive(Clone, Copy)]
pub(crate) struct Run {
    pub(crate) s: Sample,
    pub(crate) n: u64,
    pub(crate) k: u64,
}

impl Run {
    /// Sample `i` of the run (`i <= n`: [`RunList::push`] saw that one past the last still fits).
    pub(crate) fn nth(&self, i: u64) -> Sample {
        let t = i.wrapping_mul(self.s.duration) as i64;
        Sample { offset: self.s.offset.wrapping_add(i.wrapping_mul(self.s.size as u64)), pts: self.s.pts.wrapping_add(t), dts: self.s.dts.wrapping_add(t), ..self.s }
    }
}

/// `n` samples from `s` on: every offset and time of theirs, and the one past the last, fits.
fn fits(s: &Sample, n: u64) -> Result<(), Error> {
    n.checked_mul(s.size as u64).and_then(|b| s.offset.checked_add(b)).ok_or(Error::Invalid("chunk offset overflows"))?;
    let t = n.checked_mul(s.duration).and_then(|t| i64::try_from(t).ok());
    t.and_then(|t| s.dts.checked_add(t).and(s.pts.checked_add(t))).ok_or(Error::Invalid(mp4::OVER_TIME)).map(|_| ())
}

#[derive(Clone, Default)]
pub(crate) struct RunList {
    pub(crate) runs: Vec<Run>,
    pub(crate) n: u64,
}

impl RunList {
    pub(crate) fn push(&mut self, s: Sample, n: u64) -> Result<(), Error> {
        if n == 0 {
            return Ok(());
        }
        match self.runs.last_mut() {
            Some(l) if l.nth(l.n) == s => {
                fits(&l.s, l.n.saturating_add(n))?;
                l.n += n;
            }
            _ => {
                fits(&s, n)?;
                crate::put(&mut self.runs, Run { s, n, k: self.n })?;
            }
        }
        self.n = self.n.saturating_add(n);
        Ok(())
    }
    /// Sample `k`, and how many of its run there are from it on.
    pub(crate) fn at(&self, k: u64) -> Option<(Sample, u64)> {
        let r = self.runs.get(self.runs.partition_point(|r| r.k <= k).checked_sub(1)?)?;
        let i = k - r.k;
        (i < r.n).then(|| (r.nth(i), r.n - i))
    }
    /// The list as it stands, for [`RunList::back`].
    pub(crate) fn mark(&self) -> (usize, u64) {
        (self.runs.len(), self.n)
    }
    /// Everything pushed since `m` taken back.
    pub(crate) fn back(&mut self, m: (usize, u64)) {
        self.runs.truncate(m.0);
        self.n = m.1;
        if let Some(l) = self.runs.last_mut() {
            l.n = m.1 - l.k;
        }
    }
    /// Some sample pushed since `m` ends past byte `len`.
    pub(crate) fn past(&self, m: (usize, u64), len: u64) -> bool {
        self.n > m.1 && self.runs[m.0.saturating_sub(1)..].iter().any(|r| r.nth(r.n).offset > len)
    }
    /// Only the samples that end inside `len` bytes (a file cut short).
    pub(crate) fn inside(&mut self, len: u64) {
        let mut n = 0;
        self.runs.retain_mut(|r| {
            let left = len.checked_sub(r.s.offset);
            r.n = left.map_or(0, |b| if r.s.size == 0 { r.n } else { r.n.min(b / r.s.size as u64) });
            r.k = n;
            n += r.n;
            r.n > 0
        });
        self.n = n;
    }
    /// (min pts, max pts + duration, whether pts and dts ever part or pts goes back).
    pub(crate) fn span(&self) -> (i64, i64, bool) {
        let (mut lo, mut hi, mut re, mut prev) = (i64::MAX, i64::MIN, false, i64::MIN);
        for r in &self.runs {
            lo = lo.min(r.s.pts);
            hi = hi.max(r.nth(r.n).pts);
            re |= r.s.pts != r.s.dts || r.s.pts < prev;
            prev = r.nth(r.n - 1).pts;
        }
        (lo, hi, re)
    }
    /// THE keyframe search over the runs (every sample of a run is one, or none is).
    pub(crate) fn key_at(&self, tb: Timebase, target_ns: i64) -> Option<(u64, i64)> {
        let (mut best, mut first) = (None, None);
        for r in self.runs.iter().filter(|r| r.s.keyframe) {
            first = first.or(Some((r.k, tb.to_ns(r.s.pts))));
            let (mut lo, mut hi) = (0, r.n);
            while lo < hi {
                let mid = lo + (hi - lo) / 2;
                if tb.to_ns(r.nth(mid).pts) <= target_ns { lo = mid + 1 } else { hi = mid }
            }
            if lo > 0 {
                let p = tb.to_ns(r.nth(lo - 1).pts);
                if best.is_none_or(|(_, bp)| p >= bp) {
                    best = Some((r.k + lo - 1, p));
                }
            }
        }
        best.or(first)
    }
}
