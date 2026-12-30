// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Stria — shared-core. NOCUES-VISITED (LEDGER SR1534): a cue-less Matroska opened by its head
//! (`OpenOptions::cueless_lazy`) records the Clusters it has WALKED: a prefix, contiguous from the head's first Cluster,
//! each Cluster read once and its video pictures kept (pts in ns, and each keyframe's sample). A stretch of the film is
//! answered EXACTLY from that record when the walk has covered it, else "not yet" with where the walk stands: never a
//! partial answer. [`Demuxer::walk`] extends it by a bounded number of Clusters per call (resumable: the record is the
//! state; cancellable: the caller stops calling, nothing is held between calls). Every other open answers [`Walked::Whole`]
//! (its table, its pages or its index already say the whole film).
//!
//! THE COVER RULE (what "covered" means, from the data, not from a margin): a CLEAN keyframe is a video keyframe whose pts
//! is above every pts decoded before it. Every picture presented before a clean keyframe K is decoded before the next
//! clean keyframe K' (a picture decoded after K' and presented before K would be presented before K' while decoded after
//! it with K' above everything earlier: a reorder no codec makes across a clean key). So once K' is walked, every picture
//! with pts below K's is in the record: the prefix covers `..pts(K)` for the SECOND-TO-LAST clean keyframe walked (per
//! video track, the minimum over them), and everything once the walk reaches the Segment's end. A picture that reorders
//! across a Cluster boundary is inside that bound by construction (tests/spans_walk.rs pins it on such a fixture).

use alloc::vec::Vec;

use crate::{at, mkv, Demuxer, Error, Sample, SpanReader, TrackKind};

/// SR1534: what a stretch of the film answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Walked {
    /// The record (or the open's own table) holds every picture of the stretch.
    Whole,
    /// Not yet walked: the record answers exactly only below `at_ns` (`i64::MIN`: nothing yet).
    NotYet { at_ns: i64 },
}

/// SR1534: a cue-less open's walked prefix.
#[derive(Clone, Default)]
pub(crate) struct Record {
    /// Each walked Cluster's `(pos, end)`, in file order, contiguous from the head's first Cluster.
    clusters: Vec<(u64, u64)>,
    /// Per track (video tracks only; others stay empty): every picture's pts (ns), in decode order.
    pics: Vec<Vec<i64>>,
    /// Per track: every keyframe's sample (its bytes' place, for a reader of in-band sets), in decode order.
    keys: Vec<Vec<Sample>>,
    /// Per track: the highest pts walked (ns), and the pts of the clean keyframes walked (see the cover rule).
    max: Vec<Option<i64>>,
    clean: Vec<Vec<i64>>,
    /// DEMUXSIZE (SR10603): the latest Timestamp of the Clusters before `ts_to`.
    last_ts: u64,
    ts_to: u64,
    /// DEMUXSIZE (SR10608): what the walk may still take, one room over all of it.
    room: Option<crate::Room>,
    /// The walk reached the Segment's end.
    done: bool,
    /// A Cluster that would not validate (or a Timestamp that went back) stopped the walk: every later call answers it.
    stop: Option<Error>,
}

impl Record {
    /// The time below which the record holds every picture of every video track (ns); `i64::MAX` once done.
    fn covered(&self, video: &[usize]) -> i64 {
        if self.done {
            return i64::MAX;
        }
        video.iter().map(|&ti| self.clean.get(ti).and_then(|c| c.len().checked_sub(2).map(|k| c[k])).unwrap_or(i64::MIN)).min().unwrap_or(i64::MAX)
    }
    /// SR1534: the heap this record holds (its vectors' capacities), for the memory figure.
    fn held(&self) -> usize {
        use core::mem::size_of;
        self.clusters.capacity() * size_of::<(u64, u64)>()
            + self.pics.iter().map(|v| v.capacity() * size_of::<i64>()).sum::<usize>()
            + self.keys.iter().map(|v| v.capacity() * size_of::<Sample>()).sum::<usize>()
            + self.clean.iter().map(|v| v.capacity() * size_of::<i64>()).sum::<usize>()
    }
}

impl Demuxer {
    fn video_tracks(&self) -> Vec<usize> {
        (0..self.tracks.len()).filter(|&i| self.tracks[i].kind == TrackKind::Video).collect()
    }

    /// SR1534: true for a cue-less open by its head (the only open with a walk).
    pub fn cueless(&self) -> bool {
        self.walked_lazy().is_some()
    }
    /// The state of that open; `None` for every other one (one held by Cluster that has Cues too: SR10603).
    fn walked_lazy(&self) -> Option<&crate::Lazy> {
        self.lazy.as_ref().filter(|lz| !lz.visits.is_empty() && self.index.is_empty())
    }

    /// SR1534: does the record answer `from_ns..to_ns` (ns on the tracks' clock) exactly? `Whole` on every open but a
    /// cue-less one; there `Whole` when `to_ns` is at or below the covered time (the cover rule), else `NotYet` with it.
    pub fn walked(&self, _from_ns: i64, to_ns: i64) -> Walked {
        let Some(lz) = self.walked_lazy() else { return Walked::Whole };
        let at_ns = lz.walk.covered(&self.video_tracks());
        if to_ns <= at_ns { Walked::Whole } else { Walked::NotYet { at_ns } }
    }

    /// SR1534: what stopped the walk (a Cluster that would not validate, a Timestamp that went back): the walk answers it
    /// on every later call; `None` while it can go on.
    pub fn walk_stopped(&self) -> Option<&Error> {
        self.lazy.as_ref().and_then(|lz| lz.walk.stop.as_ref())
    }

    /// SR1534: extend the walk toward `to_ns` (`i64::MAX`: the film's end) by at most `loads` Clusters, each read once
    /// (`mkv::next_visit`, then `mkv::load_cluster`: the open's own readers) and recorded. The window and the cursor are
    /// untouched. Returns where the walk stands for `..to_ns`. A read fault is the answer (that Cluster is not recorded: the
    /// next call reads it again); a Cluster that will not validate, or one whose Timestamp goes back, stops the walk by
    /// name (`index_trusted()` false) and every later call answers that refusal. Every other open: `Whole` at once.
    pub fn walk(&mut self, to_ns: i64, loads: usize) -> Result<Walked, Error> {
        self.walk_bytes(to_ns, loads, u64::MAX)
    }

    /// WALK-LOADS-BY-BYTES (LEDGER SR1550): [`Demuxer::walk`] that also stops after the Cluster that brings this call's
    /// bytes to `max_bytes` (a Cluster's span, header to end). A Cluster is read whole, so a call passes the budget by at
    /// most that one Cluster; `u64::MAX` is no limit (`walk`). The core stays clockless: the face turns its time share into
    /// bytes.
    pub fn walk_bytes(&mut self, to_ns: i64, loads: usize, max_bytes: u64) -> Result<Walked, Error> {
        if !self.cueless() {
            return Ok(Walked::Whole);
        }
        if let Some(e) = self.walk_stopped() {
            return Err(e.clone());
        }
        let video = self.video_tracks();
        let b0 = self.walked_bytes();
        for _ in 0..loads {
            if self.walked(i64::MIN, to_ns) == Walked::Whole || self.walked_bytes() - b0 >= max_bytes {
                break;
            }
            match self.walk_one(&video) {
                Ok(()) => {}
                Err(e @ Error::Read(_)) => return Err(e),
                Err(e) => {
                    self.note_span_error(&e);
                    self.index_ok = false;
                    if let Some(lz) = self.lazy.as_mut() {
                        lz.walk.stop = Some(e.clone());
                    }
                    return Err(e);
                }
            }
        }
        Ok(self.walked(i64::MIN, to_ns))
    }

    /// One Cluster: the next after the prefix (the head's first, then by the Segment's sizes), read and recorded.
    fn walk_one(&mut self, video: &[usize]) -> Result<(), Error> {
        let kept = self.lazy.as_mut().and_then(|lz| lz.walk.room.take());
        let mut room = kept.unwrap_or_else(|| self.fresh_room());
        let read = {
            let src = self.store.src();
            let opts = &self.opts;
            let lz = self.lazy.as_ref().ok_or(Error::Invalid("not an indexed open"))?;
            let SpanReader::Mkv(sp) = &lz.reader else { return Err(Error::Invalid("not a cue-less open")) };
            let next = match lz.walk.clusters.last() {
                None => Some(lz.visits[0]),
                Some(&(_, end)) => mkv::next_visit(&mut at::Fetch::source(src, opts)?, sp, end as usize, None)?,
            };
            match next {
                None => None,
                Some(v) => {
                    // DEMUXSIZE (SR10603): the Clusters since the last one walked, over the latest Timestamp before them
                    let (from, to) = (lz.visits.partition_point(|x| x.pos < lz.walk.ts_to), lz.visits.partition_point(|x| x.pos < v.pos));
                    let last_ts = lz.visits.get(from..to).into_iter().flatten().map(|x| x.ts).fold(lz.walk.last_ts, u64::max);
                    if v.ts < last_ts {
                        return Err(Error::Invalid(mkv::CLUSTERS_OUT_OF_ORDER));
                    }
                    Some((v, last_ts, mkv::load_cluster(&mut at::Fetch::source(src, opts)?, sp, v.pos as usize, &mut room, None)?))
                }
            }
        };
        let Some((v, last_ts, (per, end, _))) = read else {
            if let Some(lz) = self.lazy.as_mut() {
                let w = &mut lz.walk;
                w.done = true;
                // walked whole: the record keeps its content, not its growth headroom
                w.clusters.shrink_to_fit();
                w.pics.iter_mut().for_each(|v| v.shrink_to_fit());
                w.keys.iter_mut().for_each(|v| v.shrink_to_fit());
                w.clean.iter_mut().for_each(|v| v.shrink_to_fit());
            }
            return Ok(());
        };
        if let Some(lz) = self.lazy.as_mut() {
            lz.walk.room = Some(room);
        }
        let tbs: Vec<_> = self.tracks.iter().map(|t| t.timebase).collect();
        self.add_visit(mkv::Visit { end: Some(end), ..v });
        let n = self.tracks.len();
        let lz = self.lazy.as_mut().ok_or(Error::Invalid("not an indexed open"))?;
        let w = &mut lz.walk;
        if w.pics.len() < n {
            w.pics.resize(n, Vec::new());
            w.keys.resize(n, Vec::new());
            w.max.resize(n, None);
            w.clean.resize(n, Vec::new());
        }
        for &ti in video {
            for s in per.get(ti).into_iter().flatten() {
                let p = tbs[ti].to_ns(s.pts);
                if s.keyframe {
                    if w.max[ti].is_none_or(|m| p > m) {
                        w.clean[ti].push(p);
                    }
                    w.keys[ti].push(*s);
                }
                w.pics[ti].push(p);
                w.max[ti] = Some(w.max[ti].map_or(p, |m| m.max(p)));
            }
        }
        w.clusters.push((v.pos, end));
        (w.ts_to, w.last_ts) = (v.pos, last_ts);
        Ok(())
    }

    /// SR1534: track `track`'s picture times (ns) in `from_ns..to_ns`, sorted: from the record when the stretch is walked,
    /// `None` when it is not yet (never a partial list). Not a cue-less open: `None` (its own table answers).
    pub fn walked_times(&self, track: usize, from_ns: i64, to_ns: i64) -> Option<Vec<i64>> {
        let lz = self.walked_lazy()?;
        (self.walked(from_ns, to_ns) == Walked::Whole).then_some(())?;
        let mut v: Vec<i64> = lz.walk.pics.get(track).into_iter().flatten().copied().filter(|&p| p >= from_ns && p < to_ns).collect();
        v.sort_unstable();
        Some(v)
    }

    /// SR1534: track `track`'s keyframe samples whose pts (ns) lie in `from_ns..to_ns`, in decode order: from the record
    /// when the stretch is walked, `None` when it is not yet. Not a cue-less open: `None`.
    pub fn walked_keys(&self, track: usize, from_ns: i64, to_ns: i64) -> Option<Vec<Sample>> {
        let lz = self.walked_lazy()?;
        (self.walked(from_ns, to_ns) == Walked::Whole).then_some(())?;
        let tb = self.tracks.get(track)?.timebase;
        Some(lz.walk.keys.get(track).into_iter().flatten().copied().filter(|s| (from_ns..to_ns).contains(&tb.to_ns(s.pts))).collect())
    }

    /// SR1534: the Clusters walked and the heap the record holds (bytes).
    pub fn walk_held(&self) -> (usize, usize) {
        self.lazy.as_ref().map_or((0, 0), |lz| (lz.walk.clusters.len(), lz.walk.held()))
    }

    /// CHAPTERS-AT-SCAN (LEDGER SR1546): where the Clusters end, once the walk reached the Segment's end (the last walked
    /// Cluster's end): `crate::facts::chapters_at` reads the top level after the Clusters from there. `None` until then
    /// and on every open but a cue-less one.
    pub fn walked_past(&self) -> Option<u64> {
        let w = &self.walked_lazy()?.walk;
        if w.done { w.clusters.last().map(|c| c.1) } else { None }
    }

    /// WALK-LOADS-BY-BYTES (LEDGER SR1550): the bytes the walk has covered (the record is a contiguous prefix of Clusters:
    /// its first Cluster's start to its last's end); 0 before any Cluster and on every open but a cue-less one.
    pub fn walked_bytes(&self) -> u64 {
        self.lazy.as_ref().map_or(0, |lz| match (lz.walk.clusters.first(), lz.walk.clusters.last()) {
            (Some(a), Some(b)) => b.1 - a.0,
            _ => 0,
        })
    }
}
