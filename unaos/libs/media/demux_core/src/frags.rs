// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! DEMUXSIZE (LEDGER SR10602): a long fragmented track read a block at a time. The open reads every `moof` once, through its window
//! ([`crate::moof_at`]), and keeps one small entry a block: where it begins and ends, its first sample's index, its decode times,
//! its keyframes' range. A block is a fragment, or a few short ones, or a part of a very long one; a track with a sample here and
//! there has a block for each. So every block is a bounded read, and a seek reads one or two a track. A reader holds the samples of
//! the block it is in, one block a track ([`crate::table_at`]'s `Cache`).

use alloc::sync::Arc;
use alloc::vec::Vec;

use crate::at::Fetch;
use crate::moof_at::{self, Point, Row, Walk};
use crate::mp4::{BoxHeader, Spans, head_at};
use crate::runs::{Run, RunList};
use crate::{Error, OpenOptions, ReadAt, Sample, Timebase};

/// The least samples a block of whole fragments has, but where the fragments are too many: a live recording of one frame a fragment
/// has no entry a frame.
const BLOCK: u64 = 64;
/// The most fragments one block spans, and the most in a row with no sample of the track inside it.
const SPAN: u64 = 128;
const GAP: u64 = 4;
/// The most entries of one block (72 bytes each): a longer fragment is several blocks.
const PART: usize = 4096;

struct Block {
    /// The file offsets of its first `moof`, and past its last.
    at: u64,
    to: u64,
    /// The index and the decode time of its first sample; the last one's decode time.
    k: u64,
    dts: i64,
    last: i64,
    /// The least and the greatest pts of its keyframes (`lo > hi`: it has none).
    lo: i64,
    hi: i64,
}

/// One track of the file, by block.
pub(crate) struct Frags {
    blocks: Vec<Block>,
    /// The blocks that begin elsewhere than at their `moof`'s first row of the track, by their first sample.
    points: Vec<(u64, Point)>,
    /// The blocks where the decode times go back (recordings joined end to end).
    falls: Vec<usize>,
    n: u64,
    ti: usize,
    sp: Arc<Spans>,
    opts: OpenOptions,
    /// Some `traf` of it begins where the one before it ends.
    chained: bool,
    /// The one size of every sample, when they have one; their bytes together.
    pub(crate) one: Option<u32>,
    pub(crate) bytes: u64,
    /// The most runs one block has; the open's last block, the number of its first `moof`, and of the last one seen.
    most: usize,
    cur: RunList,
    first: u64,
    seen: u64,
    /// min pts, max pts + duration, whether pts and dts ever part or pts goes back; the last sample's pts.
    pub(crate) span: (i64, i64, bool),
    prev: i64,
}

/// The block a reader holds: its number and its samples.
pub(crate) type Held = Option<(usize, RunList)>;

/// Where a sample lies among the recordings of a file whose decode times go back: how often they have by then, how often in all,
/// and its block's place in the file.
pub(crate) type Place = (usize, usize, u64);

impl Frags {
    pub(crate) fn new(ti: usize, sp: Arc<Spans>, opts: OpenOptions) -> Frags {
        Frags { blocks: Vec::new(), points: Vec::new(), falls: Vec::new(), n: 0, ti, sp, opts, chained: false, one: None, bytes: 0, most: 0, cur: RunList::default(), first: 0, seen: u64::MAX, span: (i64::MAX, i64::MIN, false), prev: i64::MIN }
    }
    pub(crate) fn n(&self) -> u64 {
        self.n
    }
    /// A row of the track in the file's `no`th `moof`, `m`: the open's one look at it.
    pub(crate) fn take(&mut self, r: &Row, m: &BoxHeader, no: u64) -> Result<(), Error> {
        let run = Run { s: r.s, n: r.n, k: 0 };
        let end = run.nth(r.n - 1);
        let afresh = self.seen != no;
        let falls = self.blocks.last().is_some_and(|b| r.s.dts < b.last);
        let far = afresh && !self.blocks.is_empty() && (self.cur.n >= BLOCK || no - self.first >= SPAN || no - self.seen > GAP);
        if self.blocks.is_empty() || falls || far || self.cur.runs.len() >= PART {
            if falls {
                crate::put(&mut self.falls, self.blocks.len())?;
            }
            if !afresh || r.chained {
                crate::put(&mut self.points, (self.n, r.at))?;
            }
            crate::put(&mut self.blocks, Block { at: m.start as u64, to: 0, k: self.n, dts: r.s.dts, last: 0, lo: i64::MAX, hi: i64::MIN })?;
            self.cur.back((0, 0));
            self.first = no;
        }
        self.cur.push(r.s, r.n)?;
        self.most = self.most.max(self.cur.runs.len());
        if let Some(b) = self.blocks.last_mut() {
            (b.to, b.last) = (m.end as u64, end.dts);
            if r.s.keyframe {
                b.lo = b.lo.min(r.s.pts);
                b.hi = b.hi.max(end.pts);
            }
        }
        self.one = if self.n == 0 { Some(r.s.size) } else { self.one.filter(|&s| s == r.s.size) };
        self.bytes = self.bytes.saturating_add(r.n.saturating_mul(r.s.size as u64));
        self.span = (self.span.0.min(r.s.pts), self.span.1.max(run.nth(r.n).pts), self.span.2 || r.s.pts != r.s.dts || r.s.pts < self.prev);
        self.prev = end.pts;
        self.chained |= r.chained;
        self.seen = no;
        self.n = self.n.saturating_add(r.n);
        Ok(())
    }
    /// The open is done: what only it needed goes.
    pub(crate) fn taken(&mut self) {
        self.cur = RunList::default();
        self.blocks.shrink_to_fit();
        self.points.shrink_to_fit();
    }
    /// The bytes of samples one reader holds of this track at most (a list grows by doubling).
    pub(crate) fn held_max(&self) -> u64 {
        (self.most as u64).saturating_mul(2 * core::mem::size_of::<Run>() as u64)
    }
    pub(crate) fn first_dts(&self) -> i64 {
        self.blocks.first().map_or(0, |b| b.dts)
    }
    /// The index past block `i`'s last sample.
    fn past(&self, i: usize) -> u64 {
        self.blocks.get(i + 1).map_or(self.n, |x| x.k)
    }
    /// Block `i`, read when `held` is another one; a fault leaves `held` as it was.
    fn block<'a>(&self, src: &dyn ReadAt, held: &'a mut Held, i: usize) -> Result<&'a RunList, Error> {
        if held.as_ref().is_none_or(|h| h.0 != i) {
            let b = self.blocks.get(i).ok_or(Error::Truncated)?;
            let n = self.past(i) - b.k;
            let mut f = Fetch::source(src, &self.opts)?;
            let mut w = Walk { only: Some(self.ti), sums: self.chained, next: alloc::vec![b.dts; self.sp.tracks.len()], room: crate::Room::new(&f, false) };
            let mut from = self.points.binary_search_by_key(&b.k, |p| p.0).ok().map(|j| self.points[j].1);
            let (mut l, mut p, len) = (RunList::default(), b.at as usize, f.len());
            while l.n < n && (p as u64) < b.to {
                let m = head_at(&mut f, p, len)?;
                if &m.kind == b"moof" {
                    moof_at::rows(&mut f, &m, &self.sp, &mut w, from.take(), &mut |_, r| {
                        l.push(r.s, r.n.min(n - l.n))?;
                        Ok(l.n < n)
                    })?;
                }
                p = m.end;
            }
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
    /// The decode time of sample `k`: a block's first and last are in memory.
    pub(crate) fn dts_at(&self, src: &dyn ReadAt, held: &mut Held, k: u64) -> Result<i64, Error> {
        let i = self.block_of(k)?;
        let b = &self.blocks[i];
        if b.k == k {
            Ok(b.dts)
        } else if k + 1 == self.past(i) {
            Ok(b.last)
        } else {
            Ok(self.at(src, held, k)?.0.dts)
        }
    }
    /// Sample `k`'s place among the file's recordings.
    pub(crate) fn place(&self, k: u64) -> Option<Place> {
        let i = self.block_of(k).ok()?;
        Some((self.falls.partition_point(|&x| x <= i), self.falls.len(), self.blocks[i].at))
    }
    /// How many samples decode before `ns` (`le`: at or before): at most one block read. The decode times rise but where one
    /// recording ends and the next begins; `near`: the count is of the recording that place is in (by its number when both tracks
    /// have as many, else by the file's order), all before it included.
    pub(crate) fn count_dts(&self, src: &dyn ReadAt, held: &mut Held, tb: Timebase, ns: i64, le: bool, near: Option<Place>) -> Result<u64, Error> {
        let before = |dts: i64| { let d = tb.to_ns(dts); d < ns || le && d == ns };
        let (from, to) = match near {
            Some((no, of, at)) if !self.falls.is_empty() => {
                let no = if of == self.falls.len() { no } else { self.falls.partition_point(|&i| self.blocks[i].at <= at) };
                (no.checked_sub(1).map_or(0, |j| self.falls[j]), self.falls.get(no).copied().unwrap_or(self.blocks.len()))
            }
            _ => (0, self.blocks.len()),
        };
        let Some(i) = self.blocks[from..to].partition_point(|b| before(b.dts)).checked_sub(1).map(|i| from + i) else {
            return Ok(self.blocks.get(from).map_or(self.n, |b| b.k));
        };
        if before(self.blocks[i].last) {
            return Ok(self.past(i));
        }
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
