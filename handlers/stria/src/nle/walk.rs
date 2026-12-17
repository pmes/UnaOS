// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Stria — face (the calls into the shared core demux_core::walk). NOCUES-PLAYER (LEDGER SR1535) and NOCUES-EDITOR
//! (SR1536): a cue-less Matroska reel opened by its head (`OpenOptions::cueless_lazy`) is WALKED Cluster by Cluster
//! (`Demuxer::walk`, the core's bounded, resumable walk); a stretch is answered from the core's record exactly when the walk
//! has covered it (`Demuxer::walked`), else "not yet": never the grid as if it were the reel's pictures. The walking demuxer
//! is a share of the reel's own, behind a lock (the Sources are shared by `Arc` with a running export), so the Player, the
//! editor's tick and an export walk through the same calls. Which reel walks, when and how far is the face's: the Player's
//! tick gate (media/walkgate.rs), the editor's tick ([`Sources::walk_tick`]), an export's start.

use super::*;
use gneiss_pal::dsp::demux::walk::Walked;
use gneiss_pal::dsp::demux::Error as DemuxError;

/// SR1535: a cue-less reel's walk: a share of its demuxer that walks (locked for one call), and the furthest time
/// (stream ns) a schedule asked pictures for that the walk had not covered (`i64::MIN`: none since last taken): THE NOTE
/// that a schedule built past the walk took the grid there, so its owner rebuilds it once walked.
pub(super) struct Walker {
    d: std::sync::Mutex<Demuxer>,
    asked: std::sync::atomic::AtomicI64,
}

/// SR1535: a reel's walker when the open is a cue-less one (the only open with a walk).
pub(super) fn walker(demux: &Demuxer) -> Option<Walker> {
    demux.cueless().then(|| Walker { d: std::sync::Mutex::new(demux.share()), asked: std::sync::atomic::AtomicI64::new(i64::MIN) })
}

/// SR1535: `picture_times`' arm for a cue-less reel (`from..to` on the stream's clock): `Some(answer)`, the core's record
/// when walked, else `None` noted on the log ("not walked"); `None` for every other reel (its own arm answers).
pub(super) fn picture_times(m: &Media, track: usize, from: i64, to: i64) -> Option<Option<Vec<i64>>> {
    let w = m.walk.as_ref()?;
    let Ok(g) = w.d.lock() else { return Some(None) };
    let got = g.walked_times(track, from, to);
    if got.is_none() {
        w.asked.fetch_max(to, std::sync::atomic::Ordering::Relaxed);
        log::info!("[STRIA] :: picture times {from}..{to} ns: not walked yet ({:?})", g.walked(from, to));
    }
    Some(got)
}

/// SR1535: a run of a cue-less reel opens only where the walk has covered its key (never a run over pictures the
/// schedule could not know): refused by name otherwise. Every other reel: Ok.
pub(super) fn refuse_unwalked(m: &Media, at: i64) -> Result<(), RenderError> {
    let Some(w) = m.walk.as_ref() else { return Ok(()) };
    let g = w.d.lock().map_err(|_| RenderError::Demux("the reel's walk: its lock was poisoned".into()))?;
    if let Some(e) = g.walk_stopped() {
        return Err(RenderError::Demux(e.to_string()));
    }
    match g.walked(at, at) {
        Walked::Whole => Ok(()),
        Walked::NotYet { at_ns } => Err(RenderError::Demux(format!("waiting: the reel is walked to {at_ns} ns, the run starts at {at} ns"))),
    }
}

/// SR1535: a cue-less reel's set index over its WALKED keyframes (the core's record): kept in the reel's cache only once the
/// walk is whole; before that built from the keys walked so far (every key at or before a covered time is there).
pub(super) fn set_index(m: &Media, track: &Track) -> Option<Result<Arc<crate::decode_swap::SetIndex>, RenderError>> {
    let w = m.walk.as_ref()?;
    let ti = m.demux.track_index(track.id)?;
    let (keys, whole) = {
        let Ok(g) = w.d.lock() else { return Some(Err(RenderError::Demux("the reel's walk: its lock was poisoned".into()))) };
        match g.walked(i64::MIN, i64::MAX) {
            Walked::Whole => (g.walked_keys(ti, i64::MIN, i64::MAX).unwrap_or_default(), true),
            Walked::NotYet { at_ns } if at_ns == i64::MIN => (Vec::new(), false),
            Walked::NotYet { at_ns } => (g.walked_keys(ti, i64::MIN, at_ns).unwrap_or_default(), false),
        }
    };
    let i = match busy_again(|| crate::decode_swap::SetIndex::of_keys(track, &m.demux, &keys)) {
        Ok(i) => Arc::new(i),
        Err(e) => return Some(Err(RenderError::Demux(e.to_string()))),
    };
    Some(Ok(if whole { m.sets.get_or_init(|| i).clone() } else { i }))
}

impl Sources {
    /// SR1535: walk source `id` (a cue-less reel) toward `to_ns` (ns after the reel's origin; `i64::MAX`: its end) by at most
    /// `loads` Clusters (`Demuxer::walk`); a Busy read asked again (`busy_again`, within `file_at::BUSY_RETRIES`). Returns
    /// where the walk stands for `..to_ns` and the Clusters this call walked. Every other reel: `Whole`, none walked. An
    /// error is the walk's named stop (every later call repeats it) or a read fault (Gone, Busy past its retries).
    pub fn walk_source(&self, id: SourceId, to_ns: i64, loads: usize) -> Result<(Walked, usize), DemuxError> {
        self.walk_source_bytes(id, to_ns, loads, u64::MAX).map(|(w, n, _)| (w, n))
    }

    /// WALK-LOADS-BY-BYTES (LEDGER SR1550): [`Sources::walk_source`] bounded by bytes as well (`Demuxer::walk_bytes`: it
    /// stops after the Cluster that reaches `max_bytes`); returns the Clusters and the bytes this call walked too.
    pub fn walk_source_bytes(&self, id: SourceId, to_ns: i64, loads: usize, max_bytes: u64) -> Result<(Walked, usize, u64), DemuxError> {
        let Ok(m) = self.get(id) else { return Ok((Walked::Whole, 0, 0)) };
        let Some(w) = m.walk.as_ref() else { return Ok((Walked::Whole, 0, 0)) };
        let origin = m.stream(Kind::Video).or(m.stream(Kind::Audio)).map_or(0, |s| s.1);
        let mut g = w.d.lock().map_err(|_| DemuxError::Invalid("the reel's walk: its lock was poisoned"))?;
        let (n0, b0) = (g.walk_held().0, g.walked_bytes());
        let r = busy_again(|| {
            let left = max_bytes.saturating_sub(g.walked_bytes() - b0); // a Busy asked again spends only what is left
            g.walk_bytes(origin.saturating_add(to_ns), loads, left)
        })?;
        Ok((r, g.walk_held().0 - n0, g.walked_bytes() - b0))
    }

    /// SR1535: source `id`'s walked pictures (stream ns) from `from` up to the walk's covered time, and that time (stream
    /// ns; `i64::MAX` once whole). `None`: not a cue-less reel with a picture.
    pub(crate) fn walked_pictures(&self, id: SourceId, from: i64) -> Option<(Vec<i64>, i64)> {
        let m = self.get(id).ok()?;
        let (w, vi) = (m.walk.as_ref()?, m.video?);
        let g = w.d.lock().ok()?;
        let at = match g.walked(i64::MIN, i64::MAX) {
            Walked::Whole => i64::MAX,
            Walked::NotYet { at_ns } => at_ns,
        };
        if at == i64::MIN || from >= at {
            return Some((Vec::new(), at));
        }
        Some((g.walked_times(vi, from, at)?, at))
    }

    /// SR1535: the furthest time (ns after the reel's origin) a schedule asked source `id`'s pictures for past its walk since
    /// the last call, taken (`None`: none): that schedule holds the grid there and must be rebuilt once walked.
    pub fn take_unwalked(&self, id: SourceId) -> Option<i64> {
        let m = self.get(id).ok()?;
        let at = m.walk.as_ref()?.asked.swap(i64::MIN, std::sync::atomic::Ordering::Relaxed);
        (at != i64::MIN).then(|| at.saturating_sub(m.v0))
    }

    /// SR1535: true when source `id` is a cue-less reel (it walks).
    pub fn walks(&self, id: SourceId) -> bool {
        self.get(id).is_ok_and(|m| m.walk.is_some())
    }
}

// ---- NOCUES-EDITOR (LEDGER SR1536): the editor's reels walk on lay; a batch walks its range first ----

/// SR1536: the Clusters a face tick walks (at SR1534's 0.83 ms a Cluster, about 6.7 ms of a 20 ms tick).
pub const FACE_WALK_LOADS: usize = 8;
/// SR1536: the Clusters a batch (an export, a render that is not the preview) walks between two asks of its stop.
pub const BATCH_WALK_LOADS: usize = 64;
/// SR1536: walked past a laid clip's end (ns of the reel): a windowed schedule asks a window past what it builds.
pub const WALK_REACH_NS: i64 = 3 * PLAYER_WINDOW_NS;

/// SR1536: what a walk tick did.
#[derive(Debug, Clone, PartialEq)]
pub enum Walking {
    /// Every lazy reel laid is walked as far as its clips need.
    Done,
    /// Reel `reel` is walked to `at_ns` of the `of_ns` its clips need (ns after its origin; `of_ns` `i64::MAX`: its end).
    Walking { reel: SourceId, at_ns: i64, of_ns: i64 },
    /// A reel's walk stopped (an invalid Cluster, a read fault): its words.
    Stopped(String),
}

impl Walking {
    /// SR1536: what a person reads: `walking <reel> <t> s of <d> s` (the reel's name on `tl`).
    pub fn words(&self, tl: &Timeline) -> String {
        match self {
            Walking::Done => "walked".into(),
            Walking::Stopped(w) => w.clone(),
            Walking::Walking { reel, at_ns, of_ns } => {
                let name = tl.sources.iter().find(|s| s.id == *reel).map_or("?", |s| s.reel.as_str());
                let secs = |ns: i64| if ns == i64::MAX || ns < 0 { "?".to_string() } else { format!("{:.1}", ns as f64 / 1e9) };
                let of = if *of_ns == i64::MAX { tl.sources.iter().find(|s| s.id == *reel).map_or(i64::MAX, |s| tl.tb.to_ns(s.duration)) } else { *of_ns };
                format!("walking {name} {} s of {} s", secs(*at_ns), secs(of))
            }
        }
    }
}

impl Sources {
    /// SR1536: each lazy reel laid on `tl` (clips starting before `before`) and how far it must be walked: its furthest
    /// laid source end plus [`WALK_REACH_NS`] (ns after its origin), its end (`i64::MAX`) when that passes its duration.
    fn walk_targets(&self, tl: &Timeline, before: i64) -> Vec<(SourceId, i64)> {
        let mut out: Vec<(SourceId, i64)> = Vec::new();
        for c in tl.tracks.iter().flat_map(|t| t.clips.iter()).filter(|c| c.at < before && self.walks(c.src)) {
            let dur = tl.sources.iter().find(|s| s.id == c.src).map_or(i64::MAX, |s| s.duration);
            let end = c.src_out.max(c.src_in);
            let to = if end >= dur { i64::MAX } else { tl.tb.to_ns(end).saturating_add(WALK_REACH_NS) };
            match out.iter_mut().find(|x| x.0 == c.src) {
                Some(x) => x.1 = x.1.max(to),
                None => out.push((c.src, to)),
            }
        }
        out
    }

    /// SR1536: one walk step over `tl`'s lazy reels (clips starting before `before`), at most `loads` Clusters: the first
    /// reel not yet walked as far as its clips need is walked.
    fn walk_step(&self, tl: &Timeline, before: i64, loads: usize) -> Walking {
        for (id, to) in self.walk_targets(tl, before) {
            match self.walk_source(id, to, loads) {
                Err(e) => return Walking::Stopped(format!("demux: walking reel {}: {e}", id.0)),
                Ok((Walked::Whole, _)) => continue,
                Ok((Walked::NotYet { at_ns }, _)) => {
                    let o = self.get(id).ok().map_or(0, |m| m.v0);
                    return Walking::Walking { reel: id, at_ns: if at_ns == i64::MIN { 0 } else { at_ns.saturating_sub(o) }, of_ns: to };
                }
            }
        }
        Walking::Done
    }

    /// SR1536 (NOCUES-EDITOR, the design's `walk_tick`): walk the lazy reels laid on `tl` toward their furthest laid clip
    /// end, at most `loads` Clusters this call.
    pub fn walk_tick(&self, tl: &Timeline, loads: usize) -> Walking {
        self.walk_step(tl, i64::MAX, loads)
    }

    /// SR1536: a batch walks FIRST: every lazy reel the clips starting in `range` lay walked as far as they need, in steps of
    /// [`BATCH_WALK_LOADS`]; `stop` is asked before each step with what is walking (true: stop). Ok(true) walked; Ok(false)
    /// stopped by `stop`; a walk that cannot go on is the refusal by name.
    pub fn walk_range(&self, tl: &Timeline, range: &std::ops::Range<i64>, stop: &mut dyn FnMut(&Walking) -> bool) -> Result<bool, RenderError> {
        // asked BEFORE each step (the first too): an Esc lands before a Cluster is read
        let mut loads = 0;
        loop {
            match self.walk_step(tl, range.end, loads) {
                Walking::Done => return Ok(true),
                Walking::Stopped(w) => return Err(RenderError::Demux(w)),
                w => {
                    if stop(&w) {
                        return Ok(false);
                    }
                }
            }
            loads = BATCH_WALK_LOADS;
        }
    }
}

/// SR1536: the editor face's tick (`Face::tick`'s one line): walk the laid lazy reels ([`FACE_WALK_LOADS`]); while a
/// reel under the playhead is not walked as far as its clip needs there, the message row reads `waiting: walking <reel>
/// <t> s of <d> s` (MediaWaiting's word; no bus event) and true is answered (the playhead holds, the preview keeps its
/// last still); the line goes once walked. A walk that cannot go on is the message row's error, once.
pub fn face_walk_tick(sources: &Sources, tl: &Timeline, playhead: i64, notes: &mut timeline_core::face::NoteState) -> bool {
    let ours = |n: &Option<String>| n.as_deref().is_some_and(|s| s.starts_with("waiting: walking"));
    let step = sources.walk_tick(tl, FACE_WALK_LOADS);
    if let Walking::Stopped(w) = &step {
        if notes.error.as_deref() != Some(w.as_str()) {
            notes.error = Some(w.clone());
        }
        if ours(&notes.note) {
            notes.set(None);
        }
        return false;
    }
    let under = tl.tracks.iter().flat_map(|t| t.clips.iter()).filter(|c| c.at <= playhead && playhead < c.at + c.len() && sources.walks(c.src));
    let mut wait = None;
    for c in under {
        let need = tl.tb.to_ns(c.src_at(playhead)).saturating_add(WALK_REACH_NS);
        if let Ok((Walked::NotYet { at_ns }, _)) = sources.walk_source(c.src, need, 0) {
            let o = sources.get(c.src).ok().map_or(0, |m| m.v0);
            wait = Some(Walking::Walking { reel: c.src, at_ns: if at_ns == i64::MIN { 0 } else { at_ns.saturating_sub(o) }, of_ns: need });
            break;
        }
    }
    match wait {
        Some(w) => {
            notes.set(Some(format!("waiting: {}", w.words(tl))));
            true
        }
        None => {
            if ours(&notes.note) {
                notes.set(None);
            }
            false
        }
    }
}
