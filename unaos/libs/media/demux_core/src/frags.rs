// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! DEMUXSIZE (LEDGER SR10602): a long fragmented track read a fragment at a time. The open reads every `moof` once and keeps one
//! small entry a block (a fragment, or as many short ones on end as make [`BLOCK`] samples): where it begins, its first sample's
//! index and decode time, its keyframes' range. A reader holds the samples of the block it is in, one block a track
//! ([`crate::table_at`]'s `Cache`), so what is held is a fragment, whatever the film's length.

use alloc::sync::Arc;
use alloc::vec::Vec;

use crate::at::Fetch;
use crate::mp4::Spans;
use crate::runs::{Run, RunList};
use crate::{Error, OpenOptions, ReadAt, Sample, Timebase, mp4};

/// The least samples a block has, but for a track's last: a live recording of one frame a fragment has no entry a frame.
const BLOCK: u64 = 64;

struct Block {
    /// The file offset of its first `moof`.
    at: u64,
    /// The index and the decode time of its first sample.
    k: u64,
    dts: i64,
    /// The least and the greatest pts of its keyframes (`lo > hi`: it has none).
    lo: i64,
    hi: i64,
}

/// One track of the file, by block.
pub(crate) struct Frags {
    blocks: Vec<Block>,
    n: u64,
    /// The file offset past the last `moof` taken.
    end: u64,
    ti: usize,
    sp: Arc<Spans>,
    opts: OpenOptions,
    /// The one size of every sample, when they have one; their bytes together.
    pub(crate) one: Option<u32>,
    pub(crate) bytes: u64,
    /// The most runs one block has, and the last block's.
    most: usize,
    last: usize,
    /// min pts, max pts + duration, whether pts and dts ever part or pts goes back; the last sample's pts.
    pub(crate) span: (i64, i64, bool),
    prev: i64,
}

/// The block a reader holds: its number and its samples.
pub(crate) type Held = Option<(usize, RunList)>;

impl Frags {
    pub(crate) fn new(ti: usize, sp: Arc<Spans>, opts: OpenOptions) -> Frags {
        Frags { blocks: Vec::new(), n: 0, end: 0, ti, sp, opts, one: None, bytes: 0, most: 0, last: 0, span: (i64::MAX, i64::MIN, false), prev: i64::MIN }
    }
    pub(crate) fn n(&self) -> u64 {
        self.n
    }
    /// The samples the `moof` at `at` (to `end`) has of this track: the open's one look at them.
    pub(crate) fn take(&mut self, l: &RunList, at: u64, end: u64) -> Result<(), Error> {
        let Some(first) = l.runs.first() else { return Ok(()) };
        if self.blocks.last().is_none_or(|b| self.n - b.k >= BLOCK) {
            crate::put(&mut self.blocks, Block { at, k: self.n, dts: first.s.dts, lo: i64::MAX, hi: i64::MIN })?;
            self.last = 0;
        }
        if self.n == 0 {
            self.one = Some(first.s.size);
        }
        if let Some(b) = self.blocks.last_mut() {
            for r in &l.runs {
                if r.s.keyframe {
                    b.lo = b.lo.min(r.s.pts);
                    b.hi = b.hi.max(r.nth(r.n - 1).pts);
                }
                self.one = self.one.filter(|&s| s == r.s.size);
                self.bytes = self.bytes.saturating_add(r.n.saturating_mul(r.s.size as u64));
            }
        }
        let (lo, hi, re) = l.span();
        self.span = (self.span.0.min(lo), self.span.1.max(hi), self.span.2 || re || first.s.pts < self.prev);
        self.prev = l.runs.last().map_or(self.prev, |r| r.nth(r.n - 1).pts);
        self.last += l.runs.len();
        self.most = self.most.max(self.last);
        self.n = self.n.saturating_add(l.n);
        self.end = end;
        Ok(())
    }
    /// The bytes of samples one reader holds of this track at most (a list grows by doubling).
    pub(crate) fn held_max(&self) -> u64 {
        (self.most as u64).saturating_mul(2 * core::mem::size_of::<Run>() as u64)
    }
    pub(crate) fn first_dts(&self) -> i64 {
        self.blocks.first().map_or(0, |b| b.dts)
    }
    /// Block `i`, read when `held` is another one; a fault leaves `held` as it was.
    fn block<'a>(&self, src: &dyn ReadAt, held: &'a mut Held, i: usize) -> Result<&'a RunList, Error> {
        if held.as_ref().is_none_or(|h| h.0 != i) {
            let b = self.blocks.get(i).ok_or(Error::Truncated)?;
            let (to, n) = self.blocks.get(i + 1).map_or((self.end, self.n - b.k), |x| (x.at, x.k - b.k));
            let l = mp4::load_block(&mut Fetch::source(src, &self.opts)?, &self.sp, self.ti, b.at as usize, to as usize, b.dts)?;
            if l.n != n {
                return Err(Error::Invalid("a fragment is not what it was at the open"));
            }
            *held = Some((i, l));
        }
        held.as_ref().map(|h| &h.1).ok_or(Error::Truncated)
    }
    fn block_of(&self, k: u64) -> Result<usize, Error> {
        self.blocks.partition_point(|b| b.k <= k).checked_sub(1).ok_or(Error::Truncated)
    }
    /// Sample `k`, and how many of its run there are from it on.
    pub(crate) fn at(&self, src: &dyn ReadAt, held: &mut Held, k: u64) -> Result<(Sample, u64), Error> {
        let i = self.block_of(k)?;
        self.block(src, held, i)?.at(k - self.blocks[i].k).ok_or(Error::Truncated)
    }
    /// The decode time of sample `k`: a block's first is in memory.
    pub(crate) fn dts_at(&self, src: &dyn ReadAt, held: &mut Held, k: u64) -> Result<i64, Error> {
        let i = self.block_of(k)?;
        if self.blocks[i].k == k { Ok(self.blocks[i].dts) } else { Ok(self.at(src, held, k)?.0.dts) }
    }
    /// How many samples decode before `ns` (`le`: at or before): one block read.
    pub(crate) fn count_dts(&self, src: &dyn ReadAt, held: &mut Held, tb: Timebase, ns: i64, le: bool) -> Result<u64, Error> {
        let before = |dts: i64| { let d = tb.to_ns(dts); d < ns || le && d == ns };
        let Some(i) = self.blocks.partition_point(|b| before(b.dts)).checked_sub(1) else { return Ok(0) };
        let l = self.block(src, held, i)?;
        let (mut lo, mut hi) = (0, l.n);
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if before(l.at(mid).ok_or(Error::Truncated)?.0.dts) { lo = mid + 1 } else { hi = mid }
        }
        Ok(self.blocks[i].k + lo)
    }
    /// THE keyframe search: from the entries, then in the block they name (a block that straddles the target is read for it).
    pub(crate) fn key_at(&self, src: &dyn ReadAt, held: &mut Held, tb: Timebase, target_ns: i64) -> Result<Option<(u64, i64)>, Error> {
        let mut best: Option<(i64, usize)> = None;
        for (i, b) in self.blocks.iter().enumerate().filter(|(_, b)| b.lo <= b.hi) {
            let p = if tb.to_ns(b.hi) <= target_ns {
                tb.to_ns(b.hi)
            } else if tb.to_ns(b.lo) <= target_ns {
                self.block(src, held, i)?.key_at(tb, target_ns).map_or(i64::MIN, |x| x.1)
            } else {
                continue;
            };
            if best.is_none_or(|(bp, _)| p >= bp) {
                best = Some((p, i));
            }
        }
        // none that early: the first keyframe there is
        let Some(i) = best.map(|b| b.1).or(self.blocks.iter().position(|b| b.lo <= b.hi)) else { return Ok(None) };
        Ok(self.block(src, held, i)?.key_at(tb, target_ns).map(|(k, p)| (self.blocks[i].k + k, p)))
    }
}

/// The most samples one `moof` of an MP4 lists (its `trun`s' counts together; a `trun` with no field of a sample's own is one run,
/// counted as 2), from the box headers alone: what a reader of a long film will hold, asked before the open makes any of it. 0 for a
/// file without fragments. A box that is none ends the walk: the open says what is wrong with it.
pub fn most_listed(src: &dyn ReadAt) -> Result<u64, Error> {
    let mut f = Fetch::source(src, &OpenOptions::default())?;
    let be = |b: &[u8]| b.iter().fold(0u64, |a, &x| a << 8 | x as u64);
    let len = f.len();
    let (mut most, mut n, mut at) = (0, 0u64, 0usize);
    let mut ends: Vec<usize> = Vec::new();
    while len - at >= 8 {
        while ends.last().is_some_and(|&e| at >= e) {
            ends.pop();
        }
        let h = f.get(at, 8)?;
        let (mut size, kind, mut head) = (be(&h[..4]), [h[4], h[5], h[6], h[7]], 8);
        if size == 1 && len - at >= 16 {
            (size, head) = (be(f.get(at + 8, 8)?), 16);
        }
        let Some(end) = usize::try_from(size).ok().filter(|&s| s >= head).and_then(|s| at.checked_add(s)) else { break };
        if (&kind == b"moof" || &kind == b"traf") && ends.len() < 4 {
            if &kind == b"moof" {
                n = 0;
            }
            ends.push(end);
            at += head;
            continue;
        }
        if &kind == b"trun" && !ends.is_empty() && len - at >= head + 8 {
            let c = f.get(at + head, 8)?;
            n = n.saturating_add(if c[2] & 0x0F != 0 { be(&c[4..]) } else { 2 });
            most = most.max(n);
        }
        at = end.min(len);
    }
    Ok(most)
}
