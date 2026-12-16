// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! DEMUX-STREAM-TABLE (LEDGER SR1396 / SR1397): ONE sample table, the per-sample facts an MP4 `moov` needs and nothing
//! else, read by the ONE moov writer ([`super::moov`]) on both roads (the one-shot [`super::mp4_with`] builds it from its
//! tracks; [`super::Mp4Stream`] keeps it). Per sample:
//! - `stsz`: the size, a u32 (4 B);
//! - `stco` / `co64`: the chunk's offset as a u32 delta from the track's previous chunk (4 B); a delta of 2^32 or more is
//!   stored as 0 with its (chunk index, u64 delta) on a side list (`far`), empty below 4 GiB of other tracks' bytes;
//! - `stts`: the durations as runs (count, duration): one run while it is constant;
//! - `ctts`: pts - dts as runs (count, offset): one run without B pictures; written only when some sample's pts != dts;
//! - `stss`: nothing while every sample is a keyframe; from the first that is not, the keyframes' 1-based indices;
//! - the track's duration: one running max of pts + duration.
//!
//! Storage is [`Blocks`]: fixed blocks, each allocated once at its exact size, so growing never copies and the peak is the
//! final size plus less than one open block per list: [`BLOCK`] entries for the per-sample lists (sizes, chunk deltas,
//! keyframe indices: 32 KiB a block), [`RUN_BLOCK`] for the runs (4 KiB a block: most tracks hold one run).

use alloc::vec::Vec;

/// Entries per block of a per-sample list.
pub const BLOCK: usize = 8192;
/// Entries per block of a run list.
pub const RUN_BLOCK: usize = 512;

/// A list in fixed blocks of `N` entries, each `Vec::with_capacity(N)` (an exact allocation, never grown).
pub(crate) struct Blocks<T, const N: usize = BLOCK> {
    blocks: Vec<Vec<T>>,
    len: usize,
}

impl<T: Copy, const N: usize> Blocks<T, N> {
    pub(crate) const fn new() -> Self {
        Blocks { blocks: Vec::new(), len: 0 }
    }

    pub(crate) fn push(&mut self, x: T) {
        if self.len % N == 0 {
            self.blocks.push(Vec::with_capacity(N));
        }
        if let Some(b) = self.blocks.last_mut() {
            b.push(x);
        }
        self.len += 1;
    }

    pub(crate) fn len(&self) -> usize {
        self.len
    }

    pub(crate) fn last_mut(&mut self) -> Option<&mut T> {
        self.blocks.last_mut().and_then(|b| b.last_mut())
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = T> + '_ {
        self.blocks.iter().flat_map(|b| b.iter().copied())
    }

    /// DEMUX-READ-TABLE (SR1476): entry `i` (the reader's random access into its runs and keys).
    pub(crate) fn get(&self, i: usize) -> Option<T> {
        self.blocks.get(i / N)?.get(i % N).copied()
    }
}

/// DEMUX-READ-TABLE (SR1476): THE run list, `(count, value)` entries in [`RUN_BLOCK`] blocks: the writer pushes one sample
/// at a time ([`Runs::run`]); the reader (`crate::table_at`) pushes the file's own `stts` / `ctts` / `stsc` entries as they
/// are on disk and reads them by index.
pub(crate) type Runs<V> = Blocks<(u32, V), RUN_BLOCK>;

impl<V: Copy + PartialEq> Blocks<(u32, V), RUN_BLOCK> {
    /// Run-length push: `x` extends the last run when equal, else opens a run.
    pub(crate) fn run(&mut self, x: V) {
        match self.last_mut() {
            Some((n, v)) if *v == x => *n += 1,
            _ => self.push((1, x)),
        }
    }
}

/// One track's sample table (see the module).
pub(crate) struct Table {
    sizes: Blocks<u32>,
    chunks: Blocks<u32>,
    far: Vec<(u32, u64)>,
    last: u64,
    stts: Runs<u32>,
    ctts: Runs<i32>,
    any_ctts: bool,
    lead_keys: u32,
    mixed: bool,
    keys: Blocks<u32>,
    dur: u64,
}

impl Table {
    pub(crate) const fn new() -> Self {
        Table {
            sizes: Blocks::new(),
            chunks: Blocks::new(),
            far: Vec::new(),
            last: 0,
            stts: Blocks::new(),
            ctts: Blocks::new(),
            any_ctts: false,
            lead_keys: 0,
            mixed: false,
            keys: Blocks::new(),
            dur: 0,
        }
    }

    /// One sample's facts, in decode order.
    pub(crate) fn sample(&mut self, size: u32, duration: u32, dts: i64, pts: i64, keyframe: bool) {
        let index = self.sizes.len() as u32;
        self.sizes.push(size);
        self.stts.run(duration);
        self.ctts.run((pts - dts) as i32);
        self.any_ctts |= pts != dts;
        if !self.mixed {
            if keyframe {
                self.lead_keys += 1;
            } else {
                self.mixed = true;
            }
        } else if keyframe {
            self.keys.push(index + 1);
        }
        self.dur = self.dur.max((pts + duration as i64).max(0) as u64);
    }

    /// The next chunk's offset (relative to the base the writer adds; absolute on the stream).
    pub(crate) fn chunk(&mut self, offset: u64) {
        let delta = offset.wrapping_sub(self.last);
        match u32::try_from(delta) {
            Ok(d) => self.chunks.push(d),
            Err(_) => {
                self.far.push((self.chunks.len() as u32, delta));
                self.chunks.push(0);
            }
        }
        self.last = offset;
    }

    /// Samples.
    pub(crate) fn len(&self) -> usize {
        self.sizes.len()
    }

    /// Chunks.
    pub(crate) fn chunks(&self) -> usize {
        self.chunks.len()
    }

    /// The track's media duration: max(pts + duration), 0 when empty.
    pub(crate) fn duration(&self) -> u64 {
        self.dur
    }

    pub(crate) fn sizes(&self) -> impl Iterator<Item = u32> + '_ {
        self.sizes.iter()
    }

    pub(crate) fn stts(&self) -> (usize, impl Iterator<Item = (u32, u32)> + '_) {
        (self.stts.len(), self.stts.iter())
    }

    /// The composition runs, None when every sample's pts == dts (no `ctts`).
    pub(crate) fn ctts(&self) -> Option<(usize, impl Iterator<Item = (u32, i32)> + '_)> {
        self.any_ctts.then(|| (self.ctts.len(), self.ctts.iter()))
    }

    /// The keyframes' 1-based indices, None while every sample is one (no `stss`).
    pub(crate) fn stss(&self) -> Option<(usize, impl Iterator<Item = u32> + '_)> {
        self.mixed.then(|| (self.lead_keys as usize + self.keys.len(), (1..=self.lead_keys).chain(self.keys.iter())))
    }

    /// The chunk offsets, rebuilt from the deltas and the side list.
    pub(crate) fn offsets(&self) -> impl Iterator<Item = u64> + '_ {
        let mut far = self.far.iter().peekable();
        let mut at = 0u64;
        self.chunks.iter().enumerate().map(move |(i, d)| {
            let d = match far.peek() {
                Some(&&(j, big)) if j as usize == i => {
                    far.next();
                    big
                }
                _ => d as u64,
            };
            at = at.wrapping_add(d);
            at
        })
    }

    /// The deltas that went to the side list (2^32 or more).
    #[cfg(test)]
    pub(crate) fn far(&self) -> usize {
        self.far.len()
    }
}

#[cfg(test)]
mod kats {
    use super::*;
    use alloc::vec;

    /// DEMUX-STREAM-TABLE (SR1396): a delta of 2^32 - 1 stays inline, 2^32 and 2^32 + 1 go to the side list, and the
    /// offsets read back exactly, across a block edge.
    #[test]
    fn demuxstreamtable_offset_escape_boundary() {
        let mut t = Table::new();
        let mut want = Vec::new();
        let mut at = 48u64;
        for i in 0..(BLOCK as u64 + 5) {
            let step = match i {
                1 => (1u64 << 32) - 1,
                2 => 1u64 << 32,
                3 => (1u64 << 32) + 1,
                n if n == BLOCK as u64 => u64::MAX / 4,
                n => n % 977,
            };
            at = at.wrapping_add(step);
            t.chunk(at);
            want.push(at);
        }
        assert_eq!(t.far(), 3, "2^32, 2^32 + 1 and the block-edge jump escape; 2^32 - 1 does not");
        assert_eq!(t.offsets().collect::<Vec<_>>(), want);
    }

    /// The runs and the keyframe list: constant durations are one run; the leading keyframes cost nothing.
    #[test]
    fn demuxstreamtable_runs_and_keys() {
        let mut t = Table::new();
        for i in 0..100i64 {
            t.sample(10, 1000, i * 1000, i * 1000, true);
        }
        assert_eq!(t.stts().0, 1);
        assert!(t.ctts().is_none() && t.stss().is_none());
        t.sample(10, 1000, 100_000, 101_000, false);
        t.sample(10, 500, 101_000, 101_000, true);
        assert_eq!(t.stts().1.collect::<Vec<_>>(), vec![(101, 1000), (1, 500)]);
        assert_eq!(t.ctts().map(|c| c.1.collect::<Vec<_>>()), Some(vec![(100, 0), (1, 1000), (1, 0)]));
        let (n, k) = t.stss().unwrap();
        let k: Vec<u32> = k.collect();
        assert_eq!((n, k.len(), k[0], k[99], k[100]), (101, 101, 1, 100, 102));
        assert_eq!(t.duration(), 102_000);
    }
}
