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
        Walked::NotYet { at_ns } => Err(RenderError::Demux(format!("not walked yet: the reel is walked to {at_ns} ns, the run starts at {at} ns"))),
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
        let Ok(m) = self.get(id) else { return Ok((Walked::Whole, 0)) };
        let Some(w) = m.walk.as_ref() else { return Ok((Walked::Whole, 0)) };
        let origin = m.stream(Kind::Video).or(m.stream(Kind::Audio)).map_or(0, |s| s.1);
        let mut g = w.d.lock().map_err(|_| DemuxError::Invalid("the reel's walk: its lock was poisoned"))?;
        let n0 = g.walk_held().0;
        let r = busy_again(|| g.walk(origin.saturating_add(to_ns), loads))?;
        Ok((r, g.walk_held().0 - n0))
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
