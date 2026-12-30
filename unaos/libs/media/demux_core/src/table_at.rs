// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Stria — shared-core. DEMUX-READ-TABLE (LEDGER SR1476 / SR1477): a progressive MP4's sample table read where
//! it lies in the file, never expanded whole.
//!
//! A 2-hour progressive film at 25 fps with AAC has 517,500 samples. The whole table is 56 B a sample (29 MB) and its
//! open reads the whole `moov` (6.2 MB). With [`crate::OpenOptions::paged_table`] (opt-in; the default is the whole
//! table, exactly as before) an `_at` open of a progressive MP4 holds per track a [`TableAt`]:
//!
//! - in memory, as on disk: the `stts` runs, the `stsc` runs, the `stss` list (and each keyframe's pts, found at open);
//! - checkpoints every [`CHECK`] samples, computed at open from the runs alone (dts, the `stts` run, the chunk and the
//!   first sample of that chunk), and a `ctts` checkpoint every [`CTTS_CHECK`] samples (an entry index cannot come from
//!   the runs);
//! - for `stsz` / `stz2` (or one constant size), `stco` / `co64`, `sdtp` and a `ctts` above [`CTTS_WHOLE`]: only where
//!   the entries lie and how many there are. Entries are read on demand as [`PAGE`] (32 KiB) pages through the face's
//!   [`ReadAt`], a few pages kept per list per track ([`crate::OpenOptions::page_cache`]).
//!
//! The open reads the `moov` box by box ([`skeleton`]): every header, the bodies of the small boxes, and only the headers
//! of the big lists, each count checked against its box's size. The tables are shared by [`crate::Demuxer::share`]
//! through an `Arc`, never copied.
//!
//! Playback is a k-way merge with [`crate::Demuxer`]'s own comparator (the decode time in ns, ties to the lower track
//! index) over the tracks' next samples: the comparator needs only the decode times, which are in memory, so the order is
//! never materialised and only the sample picked is expanded through its pages.
//!
//! A table that lies is refused by SR1422's rules: at open, counts not backed by their boxes, an `stsc` whose
//! first_chunk does not increase, `stsc` + `stco` describing fewer samples than `stsz`, checked arithmetic; at use, a
//! chunk or a sample past the end of the file is [`PAST`] by name and [`crate::Demuxer::index_trusted`] turns false.

use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

use crate::at::{Fetch, ReadAt, read_exact};
use crate::build::table::{Blocks, Runs};
use crate::mp4::{self, BoxHeader};
use crate::frags::{Frags, Held, Place};
use crate::runs::RunList;
use crate::{Error, Packet, Sample, Timebase};

/// One page of a list: one ring-3 `SYS_PATH_READ`.
pub const PAGE: usize = 32 * 1024;
/// Samples between two checkpoints.
pub const CHECK: u64 = 8192;
/// Samples between two `ctts` checkpoints (the entries from one to a sample fit one or two pages).
pub const CTTS_CHECK: u64 = 1024;
/// A `ctts` box up to this size is held whole.
pub const CTTS_WHOLE: u64 = 64 * 1024;
/// The default pages kept per list per track between two reads (measured: tests/spans_table.rs, the cache table).
pub const PAGE_CACHE: u32 = 1;
/// The refusal of a table that names bytes past the end of the file (a chunk, or a sample's end).
pub const PAST: &str = "the sample table names bytes past the end of the file";
const FEWER: &str = "stsc/stco describe fewer samples than stsz";
const STSC_ORDER: &str = "stsc first_chunk does not increase";
const NONE: usize = usize::MAX;

// ---- a list read in pages ----

/// Where a list's entries lie: the file offset of the first, how many, how wide (4, 8, 16, 32 or 64 bits).
#[derive(Clone, Copy, Debug, Default)]
struct List {
    at: u64,
    n: u64,
    bits: u32,
}

impl List {
    fn bytes(&self) -> u64 {
        (self.n * self.bits as u64).div_ceil(8)
    }
}

/// The pages of one list a reader keeps, most recent first.
#[derive(Default)]
pub(crate) struct Cache {
    pages: Vec<(u64, Vec<u8>)>,
    /// DEMUXSIZE (SR10602): the block of a fragmented track read last (`frags.rs`).
    held: Held,
}

impl Cache {
    fn page(&mut self, src: &dyn ReadAt, l: &List, pi: u64) -> Result<&[u8], Error> {
        if let Some(i) = self.pages.iter().position(|p| p.0 == pi) {
            if i != 0 {
                let p = self.pages.remove(i);
                self.pages.insert(0, p);
            }
            return Ok(&self.pages[0].1);
        }
        let start = pi * PAGE as u64;
        let n = l.bytes().saturating_sub(start).min(PAGE as u64) as usize;
        let mut v = alloc::vec![0u8; n];
        read_exact(src, l.at.checked_add(start).ok_or(Error::Truncated)?, &mut v)?; // the try_ form: a fault keeps nothing
        self.pages.insert(0, (pi, v));
        Ok(&self.pages[0].1)
    }
    fn trim(&mut self, cap: usize) {
        self.pages.truncate(cap);
    }
}

/// Entry `i` of `l`.
fn entry(src: &dyn ReadAt, l: &List, c: &mut Cache, i: u64) -> Result<u64, Error> {
    if i >= l.n {
        return Err(Error::Truncated);
    }
    let byte = i * l.bits as u64 / 8;
    let o = (byte % PAGE as u64) as usize;
    let p = c.page(src, l, byte / PAGE as u64)?;
    let w = (l.bits / 8).max(1) as usize;
    let b = p.get(o..o + w).ok_or(Error::Truncated)?;
    Ok(match l.bits {
        4 if i % 2 == 0 => (b[0] >> 4) as u64,
        4 => (b[0] & 0xF) as u64,
        _ => b.iter().fold(0u64, |a, &x| a << 8 | x as u64),
    })
}

/// The four paged lists of a track, in this order of a reader's caches.
const SIZES: usize = 0;
const CHUNKS: usize = 1;
const CTTS: usize = 2;
const SDTP: usize = 3;
pub(crate) type Caches = [Cache; 4];

fn trim(c: &mut Caches, cap: usize) {
    for x in c.iter_mut() {
        x.trim(cap);
    }
}

// ---- one track's table ----

enum Sizes {
    Fixed(u32),
    Paged(List),
}

enum Ctts {
    No,
    Whole(Runs<i64>),
    /// The entries' list (64-bit: count then offset) and whether the offsets are signed (version 1).
    Paged(List, bool),
}

/// A checkpoint: at sample `m * CHECK`, its dts, its `stts` position, its chunk and that chunk's first sample.
#[derive(Clone, Copy)]
struct Check {
    dts: i64,
    sr: usize,
    su: u32,
    c: u64,
    f: u64,
    j: usize,
}

/// A walk's position at sample `k`: its dts and `stts` run, its chunk (`c`, first sample `f`, `stsc` entry `j`), the
/// sample's file offset once known, and its `ctts` entry.
#[derive(Clone, Copy)]
struct Walk {
    k: u64,
    dts: i64,
    sr: usize,
    su: u32,
    c: u64,
    f: u64,
    j: usize,
    off: Option<u64>,
    e: u64,
    eu: u32,
}

/// DEMUX-READ-TABLE (SR1476): one track's sample table, read where it lies (see the module).
pub(crate) struct TableAt {
    pub(crate) n: u64,
    /// DEMUXSIZE (SR10602): a fragmented track's samples; then no other list is used.
    runs: Option<RunList>,
    /// The same of a long one, read a fragment at a time.
    frags: Option<Frags>,
    shift: i64,
    stts: Runs<u32>,
    last_dur: u32,
    /// (first_chunk, samples_per_chunk), first_chunk strictly increasing.
    stsc: Runs<u32>,
    chunks: List,
    sizes: Sizes,
    ctts: Ctts,
    sdtp: Option<List>,
    /// The sync samples, 0-based, sorted; `None`: every sample is one.
    keys: Option<Vec<u32>>,
    /// Each sync sample's pts (ticks), found at open.
    key_pts: Vec<i64>,
    /// Samples between two `checks`, and between two `cchecks` ([`stride`]).
    every: u64,
    cevery: u64,
    checks: Vec<Check>,
    cchecks: Vec<(u64, u32)>,
    /// min(pts) and max(pts + duration), found at open ([`crate::Track::duration_ns`]).
    pub(crate) min_pts: i64,
    pub(crate) max_end: i64,
    /// pts never goes back in decode order.
    monotone: bool,
    /// Some pts != dts or pts goes back ([`crate::survey::StreamSurvey::reordered`]).
    pub(crate) reordered: bool,
    /// [`crate::Demuxer::track_bytes`], once read (+1; 0 = not yet).
    bytes: AtomicU64,
}

impl TableAt {
    fn empty(shift: i64) -> TableAt {
        TableAt {
            n: 0,
            runs: None,
            frags: None,
            shift,
            stts: Blocks::new(),
            last_dur: 0,
            stsc: Blocks::new(),
            chunks: List::default(),
            sizes: Sizes::Fixed(0),
            ctts: Ctts::No,
            sdtp: None,
            keys: None,
            key_pts: Vec::new(),
            every: CHECK,
            cevery: CTTS_CHECK,
            checks: Vec::new(),
            cchecks: Vec::new(),
            min_pts: 0,
            max_end: 0,
            monotone: true,
            reordered: false,
            bytes: AtomicU64::new(0),
        }
    }

    /// DEMUXSIZE (SR10602): a fragmented track's table.
    pub(crate) fn of_runs(l: RunList) -> TableAt {
        let mut t = TableAt::empty(0);
        t.n = l.n;
        if l.n > 0 {
            (t.min_pts, t.max_end, t.reordered) = l.span();
        }
        t.runs = Some(l);
        t
    }
    /// DEMUXSIZE (SR10602): a long fragmented track's table.
    pub(crate) fn of_frags(l: Frags) -> TableAt {
        let mut t = TableAt::empty(0);
        t.n = l.n();
        if t.n > 0 {
            (t.min_pts, t.max_end, t.reordered) = l.span;
        }
        t.frags = Some(l);
        t
    }
    /// A fragmented track's first sample.
    pub(crate) fn first(&self) -> Option<Sample> {
        self.runs.as_ref()?.runs.first().map(|r| r.s)
    }
    /// Sample `k` of a fragmented track; `None` for a progressive table.
    fn run_at(&self, src: &dyn ReadAt, c: &mut Cache, k: u64) -> Option<Result<(Sample, u64), Error>> {
        if let Some(l) = &self.frags {
            return Some(l.at(src, &mut c.held, k));
        }
        self.runs.as_ref().map(|l| l.at(k).ok_or(Error::Truncated))
    }
    /// It is a fragmented track's: runs in hand, or read by block.
    fn fragmented(&self) -> bool {
        self.runs.is_some() || self.frags.is_some()
    }

    // ---- stts ----

    fn delta(&self, sr: usize) -> u32 {
        self.stts.get(sr).map_or(self.last_dur, |r| r.1)
    }
    fn stts_norm(&self, mut sr: usize, mut su: u32) -> (usize, u32) {
        while let Some((cnt, _)) = self.stts.get(sr) {
            if su < cnt {
                break;
            }
            sr += 1;
            su = 0;
        }
        (sr, su)
    }
    /// `m` samples on from (`sr`, `su`, `dts`).
    fn stts_skip(&self, mut sr: usize, mut su: u32, mut dts: i64, mut m: u64) -> Result<(usize, u32, i64), Error> {
        let over = Error::Invalid(mp4::OVER_TIME);
        while m > 0 {
            match self.stts.get(sr) {
                Some((cnt, d)) => {
                    let take = ((cnt - su) as u64).min(m);
                    dts = (take as i64).checked_mul(d as i64).and_then(|x| dts.checked_add(x)).ok_or(over.clone())?;
                    m -= take;
                    (sr, su) = self.stts_norm(sr, su + take as u32);
                }
                None => {
                    dts = (m as i64).checked_mul(self.last_dur as i64).and_then(|x| dts.checked_add(x)).ok_or(over.clone())?;
                    m = 0;
                }
            }
        }
        Ok((sr, su, dts))
    }

    // ---- stsc ----

    fn per(&self, j: usize) -> u64 {
        if j == NONE { 0 } else { self.stsc.get(j).map_or(0, |e| e.1 as u64) }
    }
    fn next_j(j: usize) -> usize {
        if j == NONE { 0 } else { j + 1 }
    }
    /// The entry chunk `c` (0-based) takes: the last with first_chunk <= c + 1.
    fn at_chunk(&self, mut j: usize, c: u64) -> usize {
        while let Some((first, _)) = self.stsc.get(TableAt::next_j(j)) {
            if first as u64 > c + 1 {
                break;
            }
            j = TableAt::next_j(j);
        }
        j
    }
    /// The first chunk (0-based) past entry `j`'s.
    fn seg_end(&self, j: usize) -> u64 {
        self.stsc.get(TableAt::next_j(j)).map_or(self.chunks.n, |(first, _)| (first as u64).saturating_sub(1)).min(self.chunks.n)
    }
    /// The first chunk at or after `c` that holds samples: (entry, chunk, its first sample); `None` past the last chunk.
    fn first_live(&self, mut j: usize, mut c: u64, f: u64) -> Option<(usize, u64, u64)> {
        loop {
            if c >= self.chunks.n {
                return None;
            }
            j = self.at_chunk(j, c);
            if self.per(j) > 0 {
                return Some((j, c, f));
            }
            c = self.seg_end(j).max(c + 1);
        }
    }
    /// From a chunk (`j`, `c`, `f`) to the one holding sample `k`.
    fn stsc_skip(&self, mut j: usize, mut c: u64, mut f: u64, k: u64) -> Result<(usize, u64, u64), Error> {
        loop {
            let p = self.per(j);
            let end = self.seg_end(j).max(c + 1);
            if p > 0 {
                let span = (end - c).saturating_mul(p);
                if k < f.saturating_add(span) {
                    let m = (k - f) / p;
                    return Ok((j, c + m, f + m * p));
                }
                f = f.saturating_add(span);
            }
            c = end;
            if c >= self.chunks.n {
                return Err(Error::Invalid(FEWER));
            }
            j = self.at_chunk(j, c);
        }
    }

    // ---- ctts ----

    fn ctts_len(&self) -> u64 {
        match &self.ctts {
            Ctts::No => 0,
            Ctts::Whole(r) => r.len() as u64,
            Ctts::Paged(l, _) => l.n,
        }
    }
    fn ctts_entry(&self, src: &dyn ReadAt, c: &mut Cache, e: u64) -> Result<(u32, i64), Error> {
        match &self.ctts {
            Ctts::No => Ok((0, 0)),
            Ctts::Whole(r) => r.get(e as usize).ok_or(Error::Truncated),
            Ctts::Paged(l, v1) => {
                let x = entry(src, l, c, e)?;
                let raw = x as u32;
                Ok(((x >> 32) as u32, if *v1 { raw as i32 as i64 } else { raw as i64 }))
            }
        }
    }
    /// The entry holding the sample at (`e`, `eu`): zero-count entries and a used-up entry passed.
    fn ctts_norm(&self, src: &dyn ReadAt, c: &mut Cache, mut e: u64, mut eu: u32) -> Result<(u64, u32), Error> {
        let n = self.ctts_len();
        while e < n {
            if eu < self.ctts_entry(src, c, e)?.0 {
                break;
            }
            e += 1;
            eu = 0;
        }
        Ok((e, eu))
    }
    /// The `ctts` position of sample `k`, from its checkpoint.
    fn ctts_at(&self, src: &dyn ReadAt, c: &mut Cache, k: u64) -> Result<(u64, u32), Error> {
        let Some(&(mut e, mut eu)) = self.cchecks.get((k / self.cevery) as usize) else { return Ok((0, 0)) };
        let mut m = k % self.cevery;
        let n = self.ctts_len();
        loop {
            (e, eu) = self.ctts_norm(src, c, e, eu)?;
            if m == 0 || e >= n {
                return Ok((e, eu));
            }
            let take = ((self.ctts_entry(src, c, e)?.0 - eu) as u64).min(m);
            eu += take as u32;
            m -= take;
        }
    }
    fn cto(&self, src: &dyn ReadAt, c: &mut Cache, e: u64) -> Result<i64, Error> {
        Ok(if e < self.ctts_len() { self.ctts_entry(src, c, e)?.1 } else { 0 })
    }

    // ---- positions ----

    /// The dts of sample `k` and its `stts` position, from memory (a fragmented track's: its block).
    fn dts_at(&self, src: &dyn ReadAt, c: &mut Cache, k: u64) -> Result<(i64, usize, u32), Error> {
        if let Some(l) = &self.frags {
            return Ok((l.dts_at(src, &mut c.held, k)?, 0, 0));
        }
        if let Some(s) = self.run_at(src, c, k) {
            return Ok((s?.0.dts, 0, 0));
        }
        let cp = self.checks.get((k / self.every) as usize).ok_or(Error::Truncated)?;
        let (sr, su, dts) = self.stts_skip(cp.sr, cp.su, cp.dts, k % self.every)?;
        Ok((dts, sr, su))
    }

    /// The walk positioned at sample `k` (`k < n`).
    fn walk_to(&self, src: &dyn ReadAt, c: &mut Caches, k: u64) -> Result<Walk, Error> {
        if self.fragmented() {
            return Ok(Walk { k, dts: 0, sr: 0, su: 0, c: 0, f: 0, j: 0, off: None, e: 0, eu: 0 });
        }
        let cp = *self.checks.get((k / self.every) as usize).ok_or(Error::Truncated)?;
        let (sr, su, dts) = self.stts_skip(cp.sr, cp.su, cp.dts, k % self.every)?;
        let (j, ch, f) = self.stsc_skip(cp.j, cp.c, cp.f, k)?;
        let (e, eu) = self.ctts_at(src, &mut c[CTTS], k)?;
        Ok(Walk { k, dts, sr, su, c: ch, f, j, off: None, e, eu })
    }

    fn size_at(&self, src: &dyn ReadAt, c: &mut Cache, k: u64) -> Result<u32, Error> {
        match &self.sizes {
            Sizes::Fixed(s) => Ok(*s),
            Sizes::Paged(l) => Ok(entry(src, l, c, k)? as u32),
        }
    }

    /// The sample at `w` (track `ti`), its pages read through `c`; `w` moves to the next sample only when it is whole. A
    /// chunk or a sample past the end of the file is [`PAST`], `past` its offset.
    fn expand(&self, ti: usize, src: &dyn ReadAt, c: &mut Caches, w: &mut Walk, past: &mut Option<u64>) -> Result<Sample, Error> {
        let mut x = *w;
        let len = src.len();
        if let Some(s) = self.run_at(src, &mut c[SIZES], x.k) {
            let s = s?.0;
            if s.offset.checked_add(s.size as u64).is_none_or(|e| e > len) {
                *past = Some(s.offset);
                return Err(Error::Invalid(PAST));
            }
            w.k += 1;
            return Ok(Sample { track_index: ti, ..s });
        }
        (x.e, x.eu) = self.ctts_norm(src, &mut c[CTTS], x.e, x.eu)?;
        let cto = self.cto(src, &mut c[CTTS], x.e)?;
        let size = self.size_at(src, &mut c[SIZES], x.k)?;
        let off = match x.off {
            Some(o) => o,
            None => {
                let base = entry(src, &self.chunks, &mut c[CHUNKS], x.c)?;
                if base >= len {
                    *past = Some(base);
                    return Err(Error::Invalid(PAST));
                }
                if let Sizes::Fixed(s) = self.sizes {
                    (x.k - x.f).checked_mul(s as u64).and_then(|n| base.checked_add(n)).ok_or(Error::Invalid("chunk offset overflows"))?
                } else {
                    let mut o = base;
                    for i in x.f..x.k {
                        o = o.checked_add(self.size_at(src, &mut c[SIZES], i)? as u64).ok_or(Error::Invalid("chunk offset overflows"))?;
                    }
                    o
                }
            }
        };
        let end = off.checked_add(size as u64).ok_or(Error::Invalid("chunk offset overflows"))?;
        if end > len {
            *past = Some(off);
            return Err(Error::Invalid(PAST));
        }
        let depends = match &self.sdtp {
            Some(l) if x.k < l.n => entry(src, l, &mut c[SDTP], x.k)? as u8,
            _ => 0,
        };
        let dur = self.delta(x.sr);
        let s = Sample {
            track_index: ti,
            offset: off,
            size,
            pts: mp4::pts_of(x.dts, cto, self.shift)?,
            dts: x.dts,
            duration: dur as u64,
            keyframe: self.keys.as_ref().is_none_or(|k| k.binary_search(&(x.k as u32)).is_ok()),
            discard_ns: 0,
            depends,
        };
        x.k += 1;
        x.dts = x.dts.checked_add(dur as i64).ok_or(Error::Invalid(mp4::OVER_TIME))?;
        (x.sr, x.su) = self.stts_norm(x.sr, x.su + 1);
        x.off = Some(end);
        x.eu += 1;
        if x.k == x.f + self.per(x.j) {
            x.off = None;
            match self.first_live(x.j, x.c + 1, x.k) {
                Some((j, ch, f)) => (x.j, x.c, x.f) = (j, ch, f),
                None => x.c = self.chunks.n,
            }
        }
        *w = x;
        Ok(s)
    }

    /// (dts, pts, duration) of every sample from `k`, in decode order, reading `ctts` pages only.
    fn times<'a>(&'a self, src: &'a dyn ReadAt, k: u64) -> Times<'a> {
        Times { t: self, src, c: Cache::default(), w: None, k, failed: false }
    }

    /// The pts of sample `k`.
    fn pts_at(&self, src: &dyn ReadAt, c: &mut Cache, k: u64) -> Result<i64, Error> {
        if let Some(s) = self.run_at(src, c, k) {
            return Ok(s?.0.pts);
        }
        let (dts, _, _) = self.dts_at(src, c, k)?;
        let cto = if matches!(self.ctts, Ctts::No) {
            0
        } else {
            let (e, _) = self.ctts_at(src, c, k)?;
            self.cto(src, c, e)?
        };
        mp4::pts_of(dts, cto, self.shift)
    }

    /// THE keyframe search ([`crate::Demuxer`]'s `key_at_or_before` on this table): the last sync sample presented at or
    /// before `target_ns` (the later on a tie), else the first one; (its index in the track, its pts in ns). From memory
    /// when the file has `stss`; else every sample is one, found by bisection when pts never goes back, else by a walk.
    pub(crate) fn key_at(&self, src: &dyn ReadAt, c: &mut Cache, tb: Timebase, target_ns: i64) -> Result<Option<(u64, i64)>, Error> {
        if let Some(l) = &self.runs {
            return Ok(l.key_at(tb, target_ns));
        }
        if let Some(l) = &self.frags {
            return l.key_at(src, &mut c.held, tb, target_ns);
        }
        if let Some(keys) = &self.keys {
            let mut best: Option<(u64, i64)> = None;
            for (&k, &p) in keys.iter().zip(&self.key_pts) {
                let p = tb.to_ns(p);
                if p <= target_ns && best.is_none_or(|(_, bp)| p >= bp) {
                    best = Some((k as u64, p));
                }
            }
            let first = keys.first().zip(self.key_pts.first()).map(|(&k, &p)| (k as u64, tb.to_ns(p)));
            return Ok(best.or(first));
        }
        if self.n == 0 {
            return Ok(None);
        }
        if self.monotone {
            let (mut lo, mut hi) = (0u64, self.n);
            while lo < hi {
                let mid = lo + (hi - lo) / 2;
                if tb.to_ns(self.pts_at(src, c, mid)?) <= target_ns {
                    lo = mid + 1;
                } else {
                    hi = mid;
                }
            }
            let k = lo.saturating_sub(1);
            return Ok(Some((k, tb.to_ns(self.pts_at(src, c, k)?))));
        }
        let mut best: Option<(u64, i64)> = None;
        let mut first: Option<(u64, i64)> = None;
        for (k, t) in self.times(src, 0).enumerate() {
            let p = tb.to_ns(t?.1);
            first = first.or(Some((k as u64, p)));
            if p <= target_ns && best.is_none_or(|(_, bp)| p >= bp) {
                best = Some((k as u64, p));
            }
        }
        Ok(best.or(first))
    }

    /// How many samples decode before `ns` (`le`: at or before), from memory (a fragmented track's: one block).
    fn count_dts(&self, src: &dyn ReadAt, c: &mut Cache, tb: Timebase, ns: i64, le: bool, near: Option<Place>) -> Result<u64, Error> {
        if let Some(l) = &self.frags {
            return l.count_dts(src, &mut c.held, tb, ns, le, near);
        }
        let (mut lo, mut hi) = (0u64, self.n);
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            let d = tb.to_ns(self.dts_at(src, c, mid)?.0);
            if d < ns || le && d == ns {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        Ok(lo)
    }
}

/// [`TableAt::times`].
pub(crate) struct Times<'a> {
    t: &'a TableAt,
    src: &'a dyn ReadAt,
    c: Cache,
    w: Option<(i64, usize, u32, u64, u32)>,
    k: u64,
    failed: bool,
}

impl Iterator for Times<'_> {
    type Item = Result<(i64, i64, u32), Error>;
    fn next(&mut self) -> Option<Self::Item> {
        if self.failed || self.k >= self.t.n {
            return None;
        }
        let r = (|| {
            if let Some(s) = self.t.run_at(self.src, &mut self.c, self.k) {
                let s = s?.0;
                return Ok((s.dts, s.pts, s.duration as u32));
            }
            let (dts, sr, su, e, eu) = match self.w {
                Some(w) => w,
                None => {
                    let (dts, sr, su) = self.t.dts_at(self.src, &mut self.c, self.k)?;
                    let (e, eu) = self.t.ctts_at(self.src, &mut self.c, self.k)?;
                    (dts, sr, su, e, eu)
                }
            };
            let (e, eu) = self.t.ctts_norm(self.src, &mut self.c, e, eu)?;
            let pts = mp4::pts_of(dts, self.t.cto(self.src, &mut self.c, e)?, self.t.shift)?;
            let dur = self.t.delta(sr);
            let (sr2, su2) = self.t.stts_norm(sr, su + 1);
            let next = dts.checked_add(dur as i64).ok_or(Error::Invalid(mp4::OVER_TIME))?;
            self.w = Some((next, sr2, su2, e, eu + 1));
            Ok((dts, pts, dur))
        })();
        match r {
            Ok(x) => {
                self.k += 1;
                Some(Ok(x))
            }
            Err(e) => {
                self.failed = true;
                Some(Err(e))
            }
        }
    }
}

// ---- the open ----

/// A big list's box in the skeleton: its body's position there, and where its body lies in the file.
pub(crate) struct Ref {
    at: usize,
    file: u64,
    len: u64,
}

const CONTAINERS: [&[u8; 4]; 7] = [b"moov", b"trak", b"mdia", b"minf", b"stbl", b"edts", b"mvex"];
const LISTS: [&[u8; 4]; 6] = [b"stsz", b"stz2", b"stco", b"co64", b"sdtp", b"ctts"];

/// DEMUX-READ-TABLE (SR1476): the `moov` read box by box: a copy of it in which every container is rebuilt, every small
/// box is whole, and every big list (`stsz`, `stz2`, `stco`, `co64`, `sdtp`, a `ctts` above [`CTTS_WHOLE`]) keeps only its
/// fixed fields, its body's place in the file recorded ([`Ref`]). The same `moov` parse reads it ([`mp4`]'s `parse_moov`);
/// the tables are [`tables`]'. At most `cap` bytes ([`crate::OpenOptions::head_max`]).
pub(crate) fn skeleton(f: &mut Fetch, moov: &BoxHeader, cap: u64) -> Result<(Vec<u8>, Vec<Ref>), Error> {
    let mut out = Vec::new();
    let mut refs = Vec::new();
    shell(f, moov, b"    ", 0, cap, &mut out, &mut refs)?;
    Ok((out, refs))
}

fn shell(f: &mut Fetch, b: &BoxHeader, parent: &[u8; 4], depth: u32, cap: u64, out: &mut Vec<u8>, refs: &mut Vec<Ref>) -> Result<(), Error> {
    let start = out.len();
    let list = parent == b"stbl" && LISTS.contains(&&b.kind) && !(&b.kind == b"ctts" && (b.end - b.start) as u64 <= CTTS_WHOLE);
    if CONTAINERS.contains(&&b.kind) && depth < 8 {
        out.extend_from_slice(&[0, 0, 0, 0]);
        out.extend_from_slice(&b.kind);
        let mut p = b.body;
        while p < b.end && b.end - p >= 8 {
            let k = mp4::box_head(f.get(p, (b.end - p).min(32))?, p, b.end)?;
            shell(f, &k, &b.kind, depth + 1, cap, out, refs)?;
            p = k.end;
        }
        let n = u32::try_from(out.len() - start).map_err(|_| Error::TooBig { what: "moov", asked: out.len() as u64, cap })?;
        out[start..start + 4].copy_from_slice(&n.to_be_bytes());
    } else if list {
        let pre = match &b.kind {
            b"stsz" | b"stz2" => 12,
            b"sdtp" => 4,
            _ => 8,
        };
        let have = (b.end - b.body).min(pre);
        out.extend_from_slice(&(8 + have as u32).to_be_bytes());
        out.extend_from_slice(&b.kind);
        out.extend_from_slice(f.get(b.body, have)?);
        crate::put(refs, Ref { at: start + 8, file: b.body as u64, len: (b.end - b.body) as u64 })?;
    } else {
        let r = f.region(b.start, b.end - b.start, "moov")?;
        crate::grow(out, r.len())?;
        out.extend_from_slice(&r);
    }
    if out.len() as u64 > cap {
        return Err(Error::TooBig { what: "moov", asked: out.len() as u64, cap });
    }
    Ok(())
}

/// DEMUX-READ-TABLE (SR1476): every `trak`'s table from the skeleton (`shifts`: each track's edit shift, `parse_moov`'s).
pub(crate) fn tables(sk: &[u8], moov: &BoxHeader, refs: &[Ref], shifts: &[i64], src: &dyn ReadAt, run_max: u32) -> Result<Vec<TableAt>, Error> {
    let kids = mp4::children(sk, moov)?;
    let mut out = Vec::new();
    for (i, trak) in kids.iter().filter(|b| &b.kind == b"trak").enumerate() {
        let tk = mp4::children(sk, trak)?;
        let mdia = mp4::child(&tk, b"mdia").ok_or(Error::Invalid("trak without mdia"))?;
        let minf = *mp4::child(&mp4::children(sk, mdia)?, b"minf").ok_or(Error::Invalid("mdia without minf"))?;
        let stbl = *mp4::child(&mp4::children(sk, &minf)?, b"stbl").ok_or(Error::Invalid("minf without stbl"))?;
        let st = mp4::children(sk, &stbl)?;
        // DEMUXSIZE (SR10602): each track by itself: a run is held as a run, so tracks over the same bytes cost nothing more
        let mut room = crate::Room::over(usize::try_from(src.len()).unwrap_or(usize::MAX), run_max, false);
        out.push(build(sk, &st, refs, shifts.get(i).copied().unwrap_or(0), src, &mut room)?);
    }
    Ok(out)
}

/// One track's table: the small lists parsed, the big ones' counts checked against their boxes, the first and last chunk
/// inside the file, then ONE walk over the samples' times (the checkpoints, the keyframes' pts, min / max pts; the `ctts`
/// pages streamed once when it is paged).
fn build(sk: &[u8], stbl: &[BoxHeader], refs: &[Ref], shift: i64, src: &dyn ReadAt, room: &mut crate::Room) -> Result<TableAt, Error> {
    let rf = |b: &BoxHeader| refs.binary_search_by_key(&b.body, |r| r.at).map(|i| &refs[i]).map_err(|_| Error::Truncated); // DEMUXSIZE (SR10603): `shell` lists them in order
    let mut t = TableAt::empty(shift);
    // sizes (SR1422: a count the box does not back is refused, every count capped as the whole table's)
    if let Some(b) = mp4::child(stbl, b"stsz") {
        let mut r = mp4::body(sk, b);
        mp4::full(&mut r)?;
        let fixed = r.u32()?;
        t.n = r.u32()? as u64;
        if fixed != 0 {
            room.constant(t.n as usize, fixed)?; // DEMUXSIZE (SR10602): [`Sizes::Fixed`] holds it as a run; what no byte could be is a lie
        }
        t.sizes = if fixed != 0 {
            Sizes::Fixed(fixed)
        } else {
            let x = rf(b)?;
            if x.len < 12 + t.n * 4 {
                crate::table_room(0, t.n as usize)?; // DEMUX-LYING (SR1422): the name such a count always had
                return Err(Error::Truncated);
            }
            Sizes::Paged(List { at: x.file + 12, n: t.n, bits: 32 })
        };
    } else if let Some(b) = mp4::child(stbl, b"stz2") {
        let mut r = mp4::body(sk, b);
        mp4::full(&mut r)?;
        r.skip(3)?;
        let field = r.u8()? as u32;
        t.n = r.u32()? as u64;
        if !matches!(field, 4 | 8 | 16) {
            return Err(Error::Invalid("stz2 field size"));
        }
        let x = rf(b)?;
        if x.len < 12 + (t.n * field as u64).div_ceil(8) {
            return Err(Error::Truncated);
        }
        t.sizes = Sizes::Paged(List { at: x.file + 12, n: t.n, bits: field });
    }
    if t.n == 0 {
        return Ok(t);
    }
    // chunk offsets
    let (b, bits) = match (mp4::child(stbl, b"stco"), mp4::child(stbl, b"co64")) {
        (Some(b), _) => (b, 32u32),
        (None, Some(b)) => (b, 64),
        _ => return Err(Error::Invalid("stbl without stco/co64")),
    };
    let mut r = mp4::body(sk, b);
    mp4::full(&mut r)?;
    let c = r.u32()? as u64;
    let x = rf(b)?;
    if x.len < 8 + c * bits as u64 / 8 {
        return Err(Error::Truncated);
    }
    t.chunks = List { at: x.file + 8, n: c, bits };
    // sample-to-chunk runs, held
    if let Some(b) = mp4::child(stbl, b"stsc") {
        let mut r = mp4::body(sk, b);
        mp4::full(&mut r)?;
        let c = mp4::entries(&mut r, 12)?;
        let mut last: Option<u32> = None;
        for _ in 0..c {
            let first = r.u32()?;
            let per = r.u32()?;
            r.skip(4)?;
            if last.is_some_and(|l| first <= l) {
                return Err(Error::Invalid(STSC_ORDER));
            }
            last = Some(first);
            t.stsc.push((first, per));
        }
    }
    if t.stsc.len() == 0 {
        return Err(Error::Invalid("stbl without stsc entries"));
    }
    // decode-time runs, held
    let b = mp4::child(stbl, b"stts").ok_or(Error::Invalid("stbl without stts"))?;
    let mut r = mp4::body(sk, b);
    mp4::full(&mut r)?;
    for _ in 0..mp4::entries(&mut r, 8)? {
        let (cnt, d) = (r.u32()?, r.u32()?);
        if cnt > 0 {
            t.last_dur = d;
            t.stts.push((cnt, d)); // DEMUXSIZE (SR10603): a run of none is no step of any walk
        }
    }
    // composition offsets: held when small, else paged
    if let Some(b) = mp4::child(stbl, b"ctts") {
        let mut r = mp4::body(sk, b);
        let (v, _) = mp4::full(&mut r)?;
        let c = r.u32()? as u64;
        if let Ok(x) = rf(b) {
            if x.len < 8 + c * 8 {
                return Err(Error::Truncated);
            }
            t.ctts = Ctts::Paged(List { at: x.file + 8, n: c, bits: 64 }, v == 1);
        } else {
            let mut runs: Runs<i64> = Blocks::new();
            for _ in 0..c {
                let cnt = r.u32()?;
                let raw = r.u32()?;
                runs.push((cnt, if v == 1 { raw as i32 as i64 } else { raw as i64 }));
            }
            t.ctts = Ctts::Whole(runs);
        }
    }
    if let Some(b) = mp4::child(stbl, b"sdtp") {
        let mut r = mp4::body(sk, b);
        mp4::full(&mut r)?;
        let x = rf(b)?;
        t.sdtp = Some(List { at: x.file + 4, n: x.len - 4, bits: 8 });
    }
    if let Some(b) = mp4::child(stbl, b"stss") {
        let mut r = mp4::body(sk, b);
        mp4::full(&mut r)?;
        let c = mp4::entries(&mut r, 4)?;
        let mut k = Vec::new();
        for _ in 0..c {
            let x = r.u32()? as u64;
            if x >= 1 && x <= t.n {
                crate::put(&mut k, (x - 1) as u32)?;
            }
        }
        k.sort_unstable();
        k.dedup();
        k.shrink_to_fit();
        t.keys = Some(k);
    }
    // the first and the last chunk inside the file
    let len = src.len();
    let mut cache = Cache::default();
    for i in [0, c.saturating_sub(1)] {
        if c > 0 && entry(src, &t.chunks, &mut cache, i)? >= len {
            return Err(Error::Invalid(PAST));
        }
    }
    walk_once(&mut t, src)?;
    Ok(t)
}

/// The samples between two checkpoints of `n` samples over `runs` runs: `least`, or more so that the checkpoints are no more
/// than the runs they shorten the way through (DEMUXSIZE SR10602: a stated count alone holds nothing).
fn stride(n: u64, runs: u64, least: u64) -> u64 {
    n.div_ceil(runs + 1).max(least)
}

/// The open's one walk over the samples' times: checkpoints, the keyframes' pts, min pts and max pts + duration, and that
/// `stsc` + `stco` describe every sample. Memory only, but for a paged `ctts` (its pages read once, in order).
/// DEMUXSIZE (SR10602): from run to run, never from sample to sample: 12 hours of PCM are one step.
fn walk_once(t: &mut TableAt, src: &dyn ReadAt) -> Result<(), Error> {
    let mut c = Cache::default();
    let (mut sr, mut su) = t.stts_norm(0, 0);
    let (mut j, mut ch, mut f) = t.first_live(NONE, 0, 0).ok_or(Error::Invalid(FEWER))?;
    let (mut e, mut eu) = (0u64, 0u32);
    let mut dts = 0i64;
    let (mut lo, mut hi) = (i64::MAX, i64::MIN);
    let mut prev: Option<i64> = None;
    let mut ki = 0usize;
    let paged = matches!(t.ctts, Ctts::Paged(..));
    let none = matches!(t.ctts, Ctts::No);
    t.every = stride(t.n, (t.stts.len() + t.stsc.len()) as u64, CHECK);
    t.cevery = stride(t.n, t.ctts_len(), CTTS_CHECK);
    let mut checks = Vec::new();
    crate::grow(&mut checks, t.n.div_ceil(t.every) as usize)?;
    let mut cchecks = Vec::new();
    crate::grow(&mut cchecks, if none { 0 } else { t.n.div_ceil(t.cevery) as usize })?;
    let mut key_pts = Vec::new();
    crate::grow(&mut key_pts, t.keys.as_ref().map_or(0, |k| k.len()))?;
    let over = Error::Invalid(mp4::OVER_TIME);
    let mut k = 0u64;
    while k < t.n {
        if k % t.every == 0 {
            (j, ch, f) = t.stsc_skip(j, ch, f, k)?;
            checks.push(Check { dts, sr, su, c: ch, f, j });
        }
        // the samples from `k` that share one duration and one offset, up to the next checkpoint
        let mut m = (t.n - k).min(t.every - k % t.every);
        let cto = if none {
            0
        } else {
            (e, eu) = t.ctts_norm(src, &mut c, e, eu)?;
            if k % t.cevery == 0 {
                cchecks.push((e, eu));
            }
            m = m.min(t.cevery - k % t.cevery);
            if e < t.ctts_len() {
                m = m.min((t.ctts_entry(src, &mut c, e)?.0 - eu) as u64);
            }
            if paged {
                c.trim(1);
            }
            t.cto(src, &mut c, e)?
        };
        if let Some((cnt, _)) = t.stts.get(sr) {
            m = m.min((cnt - su) as u64);
        }
        let dur = t.delta(sr) as i64;
        let pts = mp4::pts_of(dts, cto, t.shift)?;
        let last_dts = (m as i64 - 1).checked_mul(dur).and_then(|x| dts.checked_add(x)).ok_or(over.clone())?;
        let last = mp4::pts_of(last_dts, cto, t.shift)?;
        lo = lo.min(pts);
        hi = hi.max(last.saturating_add(dur));
        if prev.is_some_and(|p| pts < p) {
            t.monotone = false;
            t.reordered = true;
        }
        if pts != dts {
            t.reordered = true;
        }
        prev = Some(last);
        if let Some(keys) = &t.keys {
            while let Some(&x) = keys.get(ki).filter(|&&x| (x as u64) < k + m) {
                key_pts.push(pts + (x as u64 - k) as i64 * dur);
                ki += 1;
            }
        }
        dts = last_dts.checked_add(dur).ok_or(over.clone())?;
        // `m` is at most what is left of the run (a run past the last has no end)
        (sr, su) = if t.stts.get(sr).is_some() { t.stts_norm(sr, su + m as u32) } else { (sr, 0) };
        eu = if none || e >= t.ctts_len() { 0 } else { eu + m as u32 };
        k += m;
    }
    t.stsc_skip(j, ch, f, t.n - 1)?;
    t.checks = checks;
    t.cchecks = cchecks;
    t.key_pts = key_pts;
    t.min_pts = lo;
    t.max_end = hi;
    Ok(())
}

// ---- the cursor ----

/// A track's merge position: its next sample, that sample's dts and `stts` run.
#[derive(Clone, Copy)]
struct Pos {
    k: u64,
    dts: i64,
    sr: usize,
    su: u32,
}

/// DEMUX-READ-TABLE (SR1476): a paged open's tables (shared) and this cursor's own state: each track's merge position,
/// its expansion walk and its pages. [`crate::Demuxer::share`] shares the tables and starts its own cursor.
pub(crate) struct Paged {
    pub(crate) tables: Arc<Vec<TableAt>>,
    cur: Vec<Pos>,
    walks: Vec<(Option<Walk>, Caches)>,
    cap: usize,
    /// The last table refusal: (track, sample, the file offset it names).
    refused: Option<(usize, u64, u64)>,
}

/// A second cursor where this one stands (a share of an index open's window: [`crate::Demuxer::share`]).
impl Clone for Paged {
    fn clone(&self) -> Paged {
        Paged { cur: self.cur.clone(), refused: self.refused, ..self.share() }
    }
}

impl Paged {
    pub(crate) fn new(tables: Vec<TableAt>, cap: u32) -> Paged {
        Paged::over(Arc::new(tables), cap as usize)
    }
    fn over(tables: Arc<Vec<TableAt>>, cap: usize) -> Paged {
        let n = tables.len();
        let start = |t: &TableAt| {
            let (sr, su) = t.stts_norm(0, 0);
            Pos { k: 0, dts: t.frags.as_ref().map_or(t.first().map_or(0, |s| s.dts), |l| l.first_dts()), sr, su }
        };
        let cur = tables.iter().map(start).collect();
        Paged { cur, walks: (0..n).map(|_| (None, Caches::default())).collect(), tables, cap, refused: None }
    }
    /// The same tables (an `Arc`, no copy), a cursor at the start.
    pub(crate) fn share(&self) -> Paged {
        Paged::over(Arc::clone(&self.tables), self.cap)
    }
    fn pos_at(&self, src: &dyn ReadAt, c: &mut Cache, t: usize, k: u64) -> Result<Pos, Error> {
        let tab = &self.tables[t];
        if k >= tab.n {
            return Ok(Pos { k: tab.n, dts: 0, sr: 0, su: 0 }); // done: never picked
        }
        let (dts, sr, su) = tab.dts_at(src, c, k)?;
        Ok(Pos { k, dts, sr, su })
    }
    /// [`crate::Demuxer::seek_track`]'s positions; the keyframe's pts in ns.
    pub(crate) fn seek(&mut self, tracks: &[crate::Track], src: &dyn ReadAt, ref_idx: usize, target_ns: i64) -> Option<i64> {
        let tb = tracks.get(ref_idx)?.timebase;
        let tab = self.tables.get(ref_idx)?;
        let mut c = Cache::default();
        let (k, p) = tab.key_at(src, &mut c, tb, target_ns).ok()??;
        let d = tb.to_ns(tab.dts_at(src, &mut c, k).ok()?.0);
        let tie = k > 0 && tb.to_ns(tab.dts_at(src, &mut c, k - 1).ok()?.0) == d;
        let near = tab.frags.as_ref().and_then(|l| l.place(k));
        let mut next = Vec::with_capacity(self.tables.len());
        let mut held = Vec::with_capacity(self.tables.len());
        for (j, t) in self.tables.iter().enumerate() {
            let mut c = if j == ref_idx { core::mem::take(&mut c) } else { Cache::default() };
            let at = if j == ref_idx { k } else { t.count_dts(src, &mut c, tracks[j].timebase, d, j < ref_idx && tie, near).ok()? };
            next.push(self.pos_at(src, &mut c, j, at).ok()?);
            held.push(c.held);
        }
        self.cur = next;
        // the blocks the search read are the ones the cursor stands in
        self.walks.iter_mut().zip(held).for_each(|(w, h)| w.1[SIZES].held = h);
        Some(p)
    }
    /// The merge's next sample: the track whose next sample decodes first in ns (ties: the lower track index). [`Paged::step`]
    /// moves past it.
    pub(crate) fn pick(&mut self, tracks: &[crate::Track], src: &dyn ReadAt) -> Result<Option<Sample>, Error> {
        let mut pick: Option<(usize, i64)> = None;
        for (t, p) in self.cur.iter().enumerate() {
            if p.k < self.tables[t].n {
                let d = tracks[t].timebase.to_ns(p.dts);
                if pick.is_none_or(|(_, pd)| d < pd) {
                    pick = Some((t, d));
                }
            }
        }
        let Some((t, _)) = pick else { return Ok(None) };
        self.expand(t, self.cur[t].k, src).map(Some)
    }
    /// Track `t`'s position past its next sample.
    pub(crate) fn step(&mut self, t: usize, src: &dyn ReadAt) {
        let tab = &self.tables[t];
        let c = self.cur[t];
        self.cur[t] = if tab.fragmented() {
            // the next sample is of the block in hand, or a block's first, whose time is: nothing is read
            let k = c.k + 1;
            Pos { k, dts: if k < tab.n { tab.dts_at(src, &mut self.walks[t].1[SIZES], k).map_or(0, |x| x.0) } else { 0 }, sr: 0, su: 0 }
        } else {
            let (sr, su) = tab.stts_norm(c.sr, c.su + 1);
            Pos { k: c.k + 1, dts: c.dts.saturating_add(tab.delta(c.sr) as i64), sr, su }
        };
    }
    /// Sample `k` of track `t` through this cursor's walk and pages.
    fn expand(&mut self, t: usize, k: u64, src: &dyn ReadAt) -> Result<Sample, Error> {
        let tab = &self.tables[t];
        let (walk, caches) = &mut self.walks[t];
        let mut w = match *walk {
            Some(w) if w.k == k => w,
            _ => tab.walk_to(src, caches, k)?,
        };
        let mut past = None;
        let r = tab.expand(t, src, caches, &mut w, &mut past);
        trim(caches, self.cap);
        match r {
            Ok(s) => {
                *walk = Some(w);
                Ok(s)
            }
            Err(e) => {
                if let Some(o) = past {
                    self.refused = Some((t, k, o));
                }
                Err(e)
            }
        }
    }
}

impl crate::Demuxer {
    /// DEMUX-READ-TABLE (SR1476): true when this open reads its sample table where it lies
    /// ([`crate::OpenOptions::paged_table`] on a progressive MP4).
    pub fn paged(&self) -> bool {
        self.paged.is_some()
    }

    /// DEMUX-READ-TABLE (SR1476): the last sample a paged table refused ([`PAST`]): its track, its index in the track's
    /// decode order, and the file offset it names. `None` when none was.
    pub fn table_refusal(&self) -> Option<(usize, u64, u64)> {
        self.paged.as_ref().and_then(|p| p.refused)
    }

    /// The k-way merge's next sample: the track whose next sample decodes first in ns (ties: the lower track index),
    /// [`crate::Demuxer`]'s `merge` comparator; expanded through its pages, its payload read; the cursor moves only when
    /// both are whole.
    pub(crate) fn paged_next(&mut self) -> Result<Option<Packet>, Error> {
        let Some(pg) = self.paged.as_mut() else { return Ok(None) };
        let s = match pg.pick(&self.tracks, self.store.src()) {
            Ok(Some(s)) => s,
            Ok(None) => return Ok(None),
            Err(e) => {
                if matches!(e, Error::Invalid(m) if m == PAST) {
                    self.index_ok = false;
                }
                return Err(e);
            }
        };
        let p = self.packet_of(s)?;
        if let Some(pg) = self.paged.as_mut() {
            pg.step(s.track_index, self.store.src());
        }
        Ok(Some(p))
    }

    /// DEMUXSIZE (SR10602): sample `k` of track `ti` on a paged open, and how many samples from it on lie end to end in the file
    /// with its size and its duration (at least 1, at most `max`): sound of constant-size samples is read by it a stretch at a time.
    /// `None` past the track's end, and on an open that is not paged.
    pub fn run_at(&mut self, ti: usize, k: u64, max: u64) -> Result<Option<(Sample, u64)>, Error> {
        let src = self.store.src();
        let Some(pg) = self.paged.as_mut() else { return Ok(None) };
        let tables = Arc::clone(&pg.tables);
        let Some(t) = tables.get(ti).filter(|t| k < t.n) else { return Ok(None) };
        let s = match pg.expand(ti, k, src) {
            Ok(s) => s,
            Err(e) => {
                if matches!(e, Error::Invalid(m) if m == PAST) {
                    self.index_ok = false;
                }
                return Err(e);
            }
        };
        let inside = if s.size == 0 { u64::MAX } else { (src.len() - s.offset) / s.size as u64 };
        let left = match (t.run_at(src, &mut pg.walks[ti].1[SIZES], k), &t.sizes, &t.ctts) {
            (Some(r), ..) => r?.1,
            (None, Sizes::Fixed(_), Ctts::No) => {
                let w = t.walk_to(src, &mut Caches::default(), k)?;
                let one = t.stts.get(w.sr).map_or(u64::MAX, |(n, _)| (n - w.su) as u64);
                one.min(w.f + t.per(w.j) - k).min(t.n - k)
            }
            _ => 1,
        };
        Ok(Some((s, left.min(inside).min(max).max(1))))
    }

    /// DEMUXSIZE (SR10602): the bytes of samples one reader of a paged open ([`crate::Demuxer::share`]) holds at most: of a long
    /// fragmented film the largest fragment of each track; of a progressive one nothing but its pages.
    /// Of an index open, the window and the list of Clusters met so far.
    pub fn window_bytes(&self) -> u64 {
        if let Some(lz) = &self.lazy {
            let window = 2 * (self.opts.window_max as u64).max(self.order.capacity() as u64) * core::mem::size_of::<Sample>() as u64;
            // a by-Cluster open goes on meeting Clusters: as many as it keeps, or as the file can have
            let met = if self.opts.by_cluster { (self.file_len() / 32).min(crate::VISITS_KEPT as u64) as usize * 2 } else { lz.visits.capacity() };
            return window + (met * 64 + self.index.capacity() * core::mem::size_of::<crate::IndexPoint>()) as u64;
        }
        self.paged.iter().flat_map(|p| p.tables.iter()).filter_map(|t| t.frags.as_ref()).fold(0, |a, l| a.saturating_add(l.held_max()))
    }

    /// DEMUXSIZE (SR10602): the one size every sample of track `ti` has, where a paged table says so without being read.
    pub fn one_size(&self, ti: usize) -> Option<u32> {
        let t = self.table(ti).filter(|t| t.n > 0)?;
        if let Some(l) = &t.frags {
            return l.one;
        }
        match (&t.runs, &t.sizes) {
            (Some(l), _) => l.runs.first().map(|r| r.s.size).filter(|&s| l.runs.iter().all(|r| r.s.size == s)),
            (None, Sizes::Fixed(s)) => Some(*s),
            _ => None,
        }
    }

    /// [`crate::Demuxer::seek_track`] on a paged open: the keyframe from memory (`stss` and its pts), then each track's
    /// position where the whole table's seek would put the cursor: the reference track at its keyframe, the others past
    /// every sample merged before it (a track below the reference keeps the samples it shares the keyframe's decode time
    /// with only when the reference's previous sample shares it too, as the whole table's backward walk does).
    pub(crate) fn paged_seek(&mut self, ref_idx: usize, target_ns: i64) -> Option<i64> {
        self.paged.as_mut()?.seek(&self.tracks, self.store.src(), ref_idx, target_ns)
    }

    /// [`crate::Demuxer::position`] on a paged open: the merged index of the next packet.
    pub(crate) fn paged_position(&self) -> Option<usize> {
        self.paged.as_ref().map(|p| p.cur.iter().map(|c| c.k as usize).sum())
    }

    /// [`crate::Demuxer::set_position`] on a paged open: the cursor at merged index `pos` (from memory: the decode time
    /// whose merged prefix holds it, then the ties by track index).
    pub(crate) fn paged_set_position(&mut self, pos: usize) {
        let Some(pg) = self.paged.as_ref() else { return };
        let tbs: Vec<Timebase> = self.tracks.iter().map(|t| t.timebase).collect();
        let total: u64 = pg.tables.iter().map(|t| t.n).sum();
        let pos = (pos as u64).min(total);
        let src = self.store.src();
        let mut held: Vec<Cache> = tbs.iter().map(|_| Cache::default()).collect();
        let mut before = |ns: i64, le: bool| -> Option<Vec<u64>> { pg.tables.iter().zip(&tbs).zip(&mut held).map(|((t, &tb), c)| t.count_dts(src, c, tb, ns, le, None).ok()).collect() };
        let (mut lo, mut hi) = (i64::MIN, i64::MAX);
        while lo < hi {
            let mid = (lo as i128 + hi as i128 + 1).div_euclid(2) as i64;
            match before(mid, false) {
                Some(v) if v.iter().sum::<u64>() <= pos => lo = mid,
                Some(_) => hi = mid - 1,
                None => return,
            }
        }
        let (Some(lt), Some(le)) = (before(lo, false), before(lo, true)) else { return };
        let mut r = pos - lt.iter().sum::<u64>();
        let mut next = Vec::with_capacity(lt.len());
        for j in 0..lt.len() {
            let take = r.min(le[j] - lt[j]);
            r -= take;
            match pg.pos_at(src, &mut Cache::default(), j, lt[j] + take) {
                Ok(p) => next.push(p),
                Err(_) => return,
            }
        }
        if let Some(pg) = self.paged.as_mut() {
            pg.cur = next;
        }
    }

    /// [`crate::Demuxer::rewind`] on a paged open.
    pub(crate) fn paged_rewind(&mut self) {
        if let Some(pg) = self.paged.as_mut() {
            *pg = Paged::over(Arc::clone(&pg.tables), pg.cap);
        }
    }
}

// ---- DEMUX-READ-TABLE (LEDGER SR1477): the table's fallible accessors (named tail block) ----
// A paged table cannot hand out `&Sample`: these answer every open WHOLLY, or refuse by name. On a whole-table open they
// read `order`; on a paged open the track's table (memory, then its pages); an index open holds a loaded window, never
// the whole table, and is refused ([`WINDOW`]).

/// The refusal of a whole-table accessor on an index open ([`crate::Demuxer::open_indexed`]): it holds a window.
pub const WINDOW: &str = "an index open holds a loaded window, not the whole table";

/// [`crate::Demuxer::try_track_samples`]: one track's samples in decode order, each read whole or the refusal (then none).
pub struct TrackSamples<'a> {
    inner: Inner<'a>,
}

enum Inner<'a> {
    Order(core::slice::Iter<'a, Sample>, usize),
    Paged { t: &'a TableAt, ti: usize, src: &'a dyn ReadAt, c: Caches, w: Option<Walk>, k: u64 },
    Refused(Option<Error>),
}

impl Iterator for TrackSamples<'_> {
    type Item = Result<Sample, Error>;
    fn next(&mut self) -> Option<Self::Item> {
        match &mut self.inner {
            Inner::Order(it, ti) => it.find(|s| s.track_index == *ti).map(|s| Ok(*s)),
            Inner::Refused(e) => e.take().map(Err),
            Inner::Paged { t, ti, src, c, w, k } => {
                if *k >= t.n {
                    return None;
                }
                let r = (|| {
                    let mut x = match *w {
                        Some(x) => x,
                        None => t.walk_to(*src, c, *k)?,
                    };
                    let s = t.expand(*ti, *src, c, &mut x, &mut None)?;
                    *w = Some(x);
                    Ok(s)
                })();
                trim(c, 1);
                match r {
                    Ok(s) => {
                        *k += 1;
                        Some(Ok(s))
                    }
                    Err(e) => {
                        *k = t.n;
                        Some(Err(e))
                    }
                }
            }
        }
    }
}

impl crate::Demuxer {
    fn whole_table(&self) -> Result<(), Error> {
        if self.lazy.is_some() { Err(Error::Unsupported(WINDOW)) } else { Ok(()) }
    }
    fn table(&self, ti: usize) -> Option<&TableAt> {
        self.paged.as_ref().and_then(|p| p.tables.get(ti))
    }

    /// DEMUX-READ-TABLE (SR1477): track `ti`'s samples in decode order, WHOLE on every open: from the table in memory, or
    /// read through a paged table's pages (one page kept per list while iterating); a read fault or a lie ends the walk
    /// with its refusal. An index open is refused ([`WINDOW`]). The twin of [`crate::Demuxer::track_samples`].
    pub fn try_track_samples(&self, ti: usize) -> TrackSamples<'_> {
        self.samples_at(ti, 0)
    }

    /// Track `ti`'s samples from its `k`-th (a paged table starts there; it expands nothing before it).
    fn samples_at(&self, ti: usize, k: u64) -> TrackSamples<'_> {
        let inner = match (self.whole_table(), self.table(ti)) {
            (Err(e), _) => Inner::Refused(Some(e)),
            (Ok(()), Some(t)) => Inner::Paged { t, ti, src: self.store.src(), c: Caches::default(), w: None, k },
            (Ok(()), None) if self.paged.is_some() => Inner::Refused(None),
            (Ok(()), None) => {
                let at = self.order.iter().enumerate().filter(|(_, s)| s.track_index == ti).nth(k as usize).map_or(self.order.len(), |(i, _)| i);
                Inner::Order(self.order[at..].iter(), ti)
            }
        };
        TrackSamples { inner }
    }

    /// DEMUX-READ-TABLE (SR1477): sample `k` (decode order) of track `ti`; `None` past the track's end. A paged open reads
    /// its pages (2-3 calls when none is cached); a whole table walks `order`. An index open is refused ([`WINDOW`]).
    pub fn sample(&self, ti: usize, k: u64) -> Result<Option<Sample>, Error> {
        self.whole_table()?;
        let Some(t) = self.table(ti) else {
            return Ok(self.order.iter().filter(|s| s.track_index == ti).nth(k as usize).copied());
        };
        if k >= t.n {
            return Ok(None);
        }
        let mut c = Caches::default();
        let mut w = t.walk_to(self.store.src(), &mut c, k)?;
        t.expand(ti, self.store.src(), &mut c, &mut w, &mut None).map(Some)
    }

    /// DEMUX-READ-TABLE (SR1477): how many of track `ti`'s samples decode before `ns` (the decode time in ns). From memory on
    /// a paged open (its `stts` runs and checkpoints). An index open is refused ([`WINDOW`]).
    pub fn count_before(&self, ti: usize, ns: i64) -> Result<u64, Error> {
        self.whole_table()?;
        let Some(tr) = self.tracks.get(ti) else { return Ok(0) };
        match self.table(ti) {
            Some(t) => t.count_dts(self.store.src(), &mut Cache::default(), tr.timebase, ns, false, None),
            None => Ok(self.order.iter().filter(|s| s.track_index == ti && tr.timebase.to_ns(s.dts) < ns).count() as u64),
        }
    }

    /// DEMUX-READ-TABLE (SR1477): THE keyframe search ([`crate::Demuxer::keyframe_before`]'s rule) answered as (the
    /// keyframe's index in the TRACK's decode order, its pts in ns): from memory on a paged open with `stss` (the keyframes'
    /// pts are found at open); without `stss` every sample is one, found by bisection over pts (reads of a paged `ctts`).
    /// An index open is refused ([`WINDOW`]).
    pub fn keyframe_at_or_before(&self, ti: usize, ns: i64) -> Result<Option<(u64, i64)>, Error> {
        self.whole_table()?;
        let Some(tr) = self.tracks.get(ti) else { return Ok(None) };
        if let Some(t) = self.table(ti) {
            return t.key_at(self.store.src(), &mut Cache::default(), tr.timebase, ns);
        }
        Ok(self.key_at_or_before(ti, ns).map(|(i, p)| (self.order[..i].iter().filter(|s| s.track_index == ti).count() as u64, p)))
    }

    /// DEMUX-READ-TABLE (SR1477): the bytes of every sample of track `ti`. A paged table reads its sizes once (every `stsz`
    /// page: the named cost, about 4 B a sample) and keeps the answer; a constant size costs nothing. An index open is
    /// refused ([`WINDOW`]).
    pub fn track_bytes(&self, ti: usize) -> Result<u64, Error> {
        self.whole_table()?;
        let Some(t) = self.table(ti) else {
            return Ok(self.order.iter().filter(|s| s.track_index == ti).map(|s| s.size as u64).sum());
        };
        let held = t.bytes.load(Ordering::Relaxed);
        if held > 0 {
            return Ok(held - 1);
        }
        let sum = match &t.sizes {
            _ if t.frags.is_some() => t.frags.as_ref().map_or(0, |l| l.bytes),
            _ if t.runs.is_some() => t.runs.iter().flat_map(|l| &l.runs).fold(0u64, |a, r| a.saturating_add(r.n.saturating_mul(r.s.size as u64))),
            Sizes::Fixed(s) => t.n * *s as u64,
            Sizes::Paged(l) => {
                let mut c = Cache::default();
                let mut sum = 0u64;
                for k in 0..t.n {
                    sum += entry(self.store.src(), l, &mut c, k)?;
                    c.trim(1);
                }
                sum
            }
        };
        t.bytes.store(sum.saturating_add(1), Ordering::Relaxed);
        Ok(sum)
    }

    /// DEMUX-READ-TABLE (SR1477): [`crate::Demuxer::samples_from`] WHOLE on every open: track `ti`'s samples from the
    /// keyframe at or before `target_ns` ([`crate::Demuxer::keyframe_at_or_before`]) to the end, `preroll` and LEADSKIP's
    /// `skip` as samples_from marks them; a read fault or a lie ends it with its refusal. An index open is refused.
    pub fn try_samples_from(&self, ti: usize, target_ns: i64) -> impl Iterator<Item = Result<crate::SampleRead, Error>> + '_ {
        let key = self.keyframe_at_or_before(ti, target_ns);
        let tb = self.tracks.get(ti).map_or(Timebase::NANOS, |t| t.timebase);
        let (start, fail) = match key {
            Ok(Some((k, _))) => (Some(k), None),
            Ok(None) => (None, None),
            Err(e) => (None, Some(e)),
        };
        let mut it = self.samples_at(ti, start.unwrap_or(u64::MAX));
        let mut first: Option<Sample> = None;
        let mut past_gop = false;
        let mut fail = fail;
        core::iter::from_fn(move || {
            if let Some(e) = fail.take() {
                return Some(Err(e));
            }
            start?;
            let s = match it.next()? {
                Ok(s) => s,
                Err(e) => return Some(Err(e)),
            };
            let skip = match first {
                None => {
                    first = Some(s);
                    false
                }
                Some(key) => {
                    if s.keyframe {
                        past_gop = true;
                    }
                    !past_gop && self.leading_skip(&key, &s)
                }
            };
            Some(Ok(crate::SampleRead { sample: s, preroll: tb.to_ns(s.pts) < target_ns, skip }))
        })
    }

    /// DEMUX-READ-TABLE (SR1477): [`crate::Demuxer::survey`] that names a read fault: on a paged open every stream WHOLE
    /// (the keyframes' pts from memory; the composition offsets read through the `ctts` pages when it is paged, else from
    /// memory); on any other open exactly [`crate::Demuxer::survey`].
    pub fn try_survey(&self) -> Result<crate::survey::Survey, Error> {
        let Some(pg) = self.paged.as_ref() else { return Ok(self.survey()) };
        let mut streams = Vec::with_capacity(self.tracks.len());
        for (ti, (tr, t)) in self.tracks.iter().zip(pg.tables.iter()).enumerate() {
            let mut offs = Vec::new();
            // DEMUXSIZE (SR10602): one entry a sample is not made for a track of more than a table's worth (hours of PCM):
            // both lists stay empty and `listed` says so
            let listed = t.n <= crate::TABLE_MAX as u64;
            crate::grow(&mut offs, if listed { t.n as usize } else { 0 })?;
            let mut keyframes = Vec::new();
            let mut c = Cache::default();
            for (k, x) in t.times(self.store.src(), if listed { 0 } else { t.n }).enumerate() {
                let (dts, pts, _) = x?;
                offs.push(pts.saturating_sub(dts));
                if t.keys.is_none() && t.run_at(self.store.src(), &mut c, k as u64).is_none_or(|s| s.is_ok_and(|s| s.0.keyframe)) {
                    crate::put(&mut keyframes, pts)?;
                }
            }
            if t.keys.is_some() {
                keyframes = t.key_pts.clone();
            }
            keyframes.sort_unstable();
            streams.push(crate::survey::StreamSurvey {
                track_index: ti,
                id: tr.id,
                kind: tr.kind,
                codec: tr.codec.clone(),
                codec_name: tr.codec_name.clone(),
                timebase: tr.timebase,
                width: tr.width,
                height: tr.height,
                sample_rate: tr.sample_rate,
                channels: tr.channels,
                first_pts: if t.n == 0 { 0 } else { t.min_pts },
                duration_ns: tr.duration_ns,
                frame_count: t.n,
                keyframes,
                composition_offsets: offs,
                listed,
                reordered: t.reordered,
                decode_time: crate::DecodeTime::Stored,
                indexed: false,
                edits: self.edit_list(ti).to_vec(),
                colour: tr.colour,
            });
        }
        Ok(crate::survey::Survey { format: self.format, duration_ns: self.duration_ns(), streams })
    }
}

// ---- TABLE-FIRST-PTS (LEDGER SR1486): a track's presentation range from memory (named tail block) ----

impl crate::Demuxer {
    /// TABLE-FIRST-PTS (SR1486): track `ti`'s presentation range in its ticks, (min pts, max pts + duration), `None` for a
    /// track with no sample. From memory on every whole open: a paged table recorded both in its one walk at open (no read
    /// here, none added at open: the walk already computed them for [`crate::Track::duration_ns`]); a whole table walks
    /// `order`. An index open holds a window and is refused ([`WINDOW`]). The answer to "the min pts over
    /// `track_samples`" that every caller computed by hand.
    pub fn pts_range(&self, ti: usize) -> Result<Option<(i64, i64)>, Error> {
        self.whole_table()?;
        if let Some(t) = self.table(ti) {
            return Ok((t.n > 0).then_some((t.min_pts, t.max_end)));
        }
        let mut r: Option<(i64, i64)> = None;
        for s in self.order.iter().filter(|s| s.track_index == ti) {
            let end = s.pts.saturating_add(s.duration as i64);
            r = Some(r.map_or((s.pts, end), |(lo, hi)| (lo.min(s.pts), hi.max(end))));
        }
        Ok(r)
    }

    /// TABLE-FIRST-PTS (SR1486): track `ti`'s earliest presentation time in its ticks ([`crate::Demuxer::pts_range`]'s low
    /// end); `None` for a track with no sample; an index open is refused ([`WINDOW`]).
    /// DEMUXSIZE (SR10603): on a by-Cluster open the earliest of the first Cluster that has the track.
    pub fn first_pts(&self, ti: usize) -> Result<Option<i64>, Error> {
        if self.by_cluster() {
            return self.first_by_cluster(ti);
        }
        Ok(self.pts_range(ti)?.map(|r| r.0))
    }
}
