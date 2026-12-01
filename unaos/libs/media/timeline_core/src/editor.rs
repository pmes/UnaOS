// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The editor's state (NLE2 LEDGER SR201's model, moved here by NLE6 LEDGER SR207).
//!
//! CHARTER: Stria — shared-core. ONE editor state both faces drive (BP-handlers-4/-14): the host face
//! (`stria::nle_face`, which re-exports this module) and the on-UnaOS face (the kernel Player's EDL mode).
//!
//! [`EditorState`]: the timeline, the selected clip, the playhead, the zoom (px per tick) and the undo / redo stacks.
//! Every edit is ONE of this crate's pure ops (`split`, `trim_in`, `trim_out`, `ripple_delete`) and goes through ONE
//! `commit`: the op's returned `Timeline` replaces the current one, which goes on the undo stack (undo is the stack of
//! returned values; there are no inverse ops). A refused edit leaves the state unchanged. No painter lives here.

use alloc::vec::Vec;

use crate::{Clip, EditError, Timeline, Transition, edl};

/// Undo depth kept.
pub const UNDO_MAX: usize = 256;
pub const ZOOM_MIN: u32 = 1;
pub const ZOOM_MAX: u32 = 64;
/// The zoom a fresh state opens at (px per tick).
pub const ZOOM_DEFAULT: u32 = 8;

/// Which edge of the selected clip a trim moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    In,
    Out,
}

/// The editor's state (see the module docs).
#[derive(Debug, Clone, PartialEq)]
pub struct EditorState {
    pub timeline: Timeline,
    /// `(track, clip index)`.
    pub selection: Option<(usize, usize)>,
    /// NLE2c (SR217): every selected `(track, clip index)`, sorted and deduped; empty exactly when `selection` (the
    /// primary) is `None`, and holding it otherwise.
    pub set: Vec<(usize, usize)>,
    pub playhead: i64,
    /// Pixels per tick, `ZOOM_MIN..=ZOOM_MAX`.
    pub zoom: u32,
    undo: Vec<Timeline>,
    redo: Vec<Timeline>,
    /// NLE3d (SR302): the selected transition, `(track, index into tracks[track].transitions)`; the face's widget.
    pub transition: Option<(usize, usize)>,
}

impl EditorState {
    pub fn new(timeline: Timeline) -> EditorState {
        EditorState { timeline, selection: None, set: Vec::new(), playhead: 0, zoom: ZOOM_DEFAULT, undo: Vec::new(), redo: Vec::new(), transition: None }
    }
    /// Open a CMX 3600 EDL (`fps` when it carries no `* UNA FPS` line).
    pub fn open(text: &str, fps: u32) -> Result<EditorState, edl::EdlError> {
        Ok(EditorState::new(edl::parse(text, fps)?))
    }
    pub fn undo_depth(&self) -> usize {
        self.undo.len()
    }
    pub fn redo_depth(&self) -> usize {
        self.redo.len()
    }
    /// The selected clip.
    pub fn selected(&self) -> Option<Clip> {
        let (t, i) = self.selection?;
        self.timeline.tracks.get(t)?.clips.get(i).copied()
    }
    pub fn select(&mut self, track: usize, idx: usize) -> Result<(), EditError> {
        let tr = self.timeline.tracks.get(track).ok_or(EditError::NoTrack)?;
        if idx >= tr.clips.len() {
            return Err(EditError::NoClip);
        }
        self.selection = Some((track, idx));
        self.set.clear();
        self.set.push((track, idx));
        Ok(())
    }
    /// Select the clip on `track` showing tick `t`.
    pub fn select_at(&mut self, track: usize, t: i64) -> Result<(), EditError> {
        if track >= self.timeline.tracks.len() {
            return Err(EditError::NoTrack);
        }
        let idx = self.timeline.clip_at(track, t).ok_or(EditError::NoClip)?;
        self.select(track, idx)
    }
    pub fn deselect(&mut self) {
        self.selection = None;
        self.set.clear();
    }
    /// Move the playhead to `t`, clamped to `0..=timeline.end()`.
    pub fn seek(&mut self, t: i64) {
        self.playhead = t.clamp(0, self.timeline.end().max(0));
    }
    pub fn nudge(&mut self, dt: i64) {
        self.seek(self.playhead.saturating_add(dt));
    }
    /// Cut the selected track's clip at the playhead (`Timeline::split`); the right half is selected.
    pub fn split_at_playhead(&mut self) -> Result<(), EditError> {
        let (track, _) = self.selection.ok_or(EditError::NoClip)?;
        let tl = self.timeline.split(track, self.playhead)?;
        self.commit(tl);
        self.select_at(track, self.playhead).unwrap_or_else(|_| self.deselect());
        Ok(())
    }
    /// Move the selected clip's in (`Timeline::trim_in`) or out (`Timeline::trim_out`) point by `delta` source ticks.
    pub fn trim(&mut self, edge: Edge, delta: i64) -> Result<(), EditError> {
        let (track, idx) = self.selection.ok_or(EditError::NoClip)?;
        let c = self.selected().ok_or(EditError::NoClip)?;
        let tl = match edge {
            Edge::In => self.timeline.trim_in(track, idx, c.src_in + delta)?,
            Edge::Out => self.timeline.trim_out(track, idx, c.src_out + delta)?,
        };
        self.commit(tl);
        Ok(())
    }
    /// Move the selected clip to `to_at` on `to_track` (`Timeline::move_clip`); the selection follows the clip.
    /// (NLE2B SR208's op, carried with the move.)
    pub fn move_selected(&mut self, to_track: usize, to_at: i64) -> Result<(), EditError> {
        let (track, idx) = self.selection.ok_or(EditError::NoClip)?;
        let tl = self.timeline.move_clip(track, idx, to_track, to_at)?;
        self.commit(tl);
        self.select_at(to_track, to_at).unwrap_or_else(|_| self.deselect());
        Ok(())
    }
    /// Remove the selected clips and close the holes (NLE2c: `Timeline::ripple_delete_many` over the set, ONE edit; a set
    /// of one is `Timeline::ripple_delete`).
    pub fn ripple_delete(&mut self) -> Result<(), EditError> {
        self.selection.ok_or(EditError::NoClip)?;
        let tl = self.timeline.ripple_delete_many(&self.set)?;
        self.commit(tl);
        self.deselect();
        Ok(())
    }
    /// Step back one edit; false when there is none.
    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo.pop() else { return false };
        let cur = core::mem::replace(&mut self.timeline, prev);
        self.redo.push(cur);
        self.settle();
        true
    }
    /// Re-apply the last undone edit; false when there is none.
    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo.pop() else { return false };
        let cur = core::mem::replace(&mut self.timeline, next);
        self.undo.push(cur);
        self.settle();
        true
    }
    /// Double (`step > 0`) or halve (`step < 0`) the zoom, `|step|` times, within `ZOOM_MIN..=ZOOM_MAX`.
    pub fn zoom_by(&mut self, step: i32) {
        let mut z = self.zoom;
        for _ in 0..step.unsigned_abs().min(8) {
            z = if step > 0 { z.saturating_mul(2) } else { z / 2 };
        }
        self.zoom = z.clamp(ZOOM_MIN, ZOOM_MAX);
    }
    /// THE one edit path: the op's value replaces the timeline, the old one goes on the undo stack.
    fn commit(&mut self, tl: Timeline) {
        let old = core::mem::replace(&mut self.timeline, tl);
        self.undo.push(old);
        if self.undo.len() > UNDO_MAX {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.settle();
    }
    /// Keep the selection and the playhead valid for the current timeline.
    fn settle(&mut self) {
        let tl = &self.timeline;
        self.set.retain(|&(t, i)| tl.tracks.get(t).is_some_and(|tr| i < tr.clips.len()));
        self.transition = self.transition.filter(|&(t, i)| tl.tracks.get(t).is_some_and(|tr| i < tr.transitions.len()));
        if self.selected().is_none() {
            self.selection = self.set.first().copied();
        }
        if let Some(p) = self.selection.filter(|p| !self.set.contains(p)) {
            self.set.push(p);
            self.set.sort_unstable();
        }
        self.seek(self.playhead);
    }
}

/// NLE2c (LEDGER SR217): the selection as a SET (`set`, with `selection` its primary) and the edits over it, each ONE
/// `commit` of one of timeline_core's set ops. no_std-clean (it moves with `EditorState` into `timeline_core::editor`).
impl EditorState {
    /// Add a clip to the set (a shift-press); it becomes the primary.
    pub fn select_add(&mut self, track: usize, idx: usize) -> Result<(), EditError> {
        let tr = self.timeline.tracks.get(track).ok_or(EditError::NoTrack)?;
        if idx >= tr.clips.len() {
            return Err(EditError::NoClip);
        }
        self.selection = Some((track, idx));
        if !self.set.contains(&(track, idx)) {
            self.set.push((track, idx));
            self.set.sort_unstable();
        }
        Ok(())
    }
    /// Select `picks` (a marquee): added to the set when `additive`, else replacing it (none -> nothing selected). The
    /// primary is the first pick unless `additive` keeps one.
    pub fn select_many(&mut self, picks: &[(usize, usize)], additive: bool) {
        if !additive {
            self.deselect();
        }
        let keep = self.selection;
        for &(t, i) in picks {
            let _ = self.select_add(t, i);
        }
        if keep.is_some() {
            self.selection = keep;
        } else {
            self.selection = self.set.first().copied();
        }
    }
    /// Select every clip on every track (Cmd / Ctrl+A).
    pub fn select_all(&mut self) {
        let mut all = Vec::new();
        for (t, tr) in self.timeline.tracks.iter().enumerate() {
            for i in 0..tr.clips.len() {
                all.push((t, i));
            }
        }
        self.select_many(&all, false);
    }
    /// Remove the selected clips and leave the holes (`Timeline::lift_many`, ONE edit).
    pub fn lift_selected(&mut self) -> Result<(), EditError> {
        self.selection.ok_or(EditError::NoClip)?;
        let tl = self.timeline.lift_many(&self.set)?;
        self.commit(tl);
        self.deselect();
        Ok(())
    }
    /// Move every selected clip by `delta` ticks on its own track (`Timeline::move_many`, ONE edit; refused whole if any
    /// would overlap). The set and the primary follow their clips.
    pub fn move_set(&mut self, delta: i64) -> Result<(), EditError> {
        let primary = self.selection.ok_or(EditError::NoClip)?;
        let tl = match self.pair_pick() { Some((t, i)) => self.timeline.move_pair(t, i, delta)?, None => self.timeline.move_many(&self.set, delta)? };
        let at = |st: &EditorState, (t, i): (usize, usize)| st.timeline.tracks[t].clips[i].at + delta;
        let landed: Vec<(usize, i64)> = self.set.iter().map(|&p| (p.0, at(self, p))).collect();
        let p_at = (primary.0, at(self, primary));
        self.commit(tl);
        self.set.clear();
        for &(t, a) in &landed {
            if let Some(i) = self.timeline.clip_at(t, a) {
                self.set.push((t, i));
            }
        }
        self.set.sort_unstable();
        self.selection = self.timeline.clip_at(p_at.0, p_at.1).map(|i| (p_at.0, i));
        self.settle();
        Ok(())
    }
}

/// NLE3d (LEDGER SR302): the transition selection (the face's widget on a cut) and its edits, each ONE `commit` of one of
/// timeline_core's transition ops: `remove_transition`, and a length change as `add_transition` /
/// `add_transition_from_black` at the same `at` (the op replaces the transition there and keeps its index).
impl EditorState {
    /// Select the transition `idx` of `track` (the clips are deselected).
    pub fn select_transition(&mut self, track: usize, idx: usize) -> Result<(), EditError> {
        let tr = self.timeline.tracks.get(track).ok_or(EditError::NoTrack)?;
        if idx >= tr.transitions.len() {
            return Err(EditError::Transition);
        }
        self.deselect();
        self.transition = Some((track, idx));
        Ok(())
    }
    /// The selected transition.
    pub fn selected_transition(&self) -> Option<Transition> {
        let (t, i) = self.transition?;
        self.timeline.tracks.get(t)?.transitions.get(i).copied()
    }
    /// Take the selected transition off its cut (`Timeline::remove_transition`); the selection goes.
    pub fn remove_selected_transition(&mut self) -> Result<(), EditError> {
        let (track, _) = self.transition.ok_or(EditError::Transition)?;
        let x = self.selected_transition().ok_or(EditError::Transition)?;
        let tl = self.timeline.remove_transition(track, x.at)?;
        self.commit(tl);
        self.transition = None;
        Ok(())
    }
    /// Give the selected transition `dur` ticks (the add op of its kind at the same `at`; `validate` refuses `dur < 1`
    /// and a handle too short). The selection stays on it.
    pub fn set_transition_dur(&mut self, dur: i64) -> Result<(), EditError> {
        let (track, idx) = self.transition.ok_or(EditError::Transition)?;
        let x = self.selected_transition().ok_or(EditError::Transition)?;
        let tl = if x.to_black { self.timeline.add_transition_to_black(track, x.at, x.kind, dur)? } else if x.from_black {
            self.timeline.add_transition_from_black(track, x.at, x.kind, dur)?
        } else {
            self.timeline.add_transition(track, x.at, x.kind, dur)?
        };
        self.commit(tl);
        self.transition = Some((track, idx));
        Ok(())
    }
}

/// NLE6KEYS (rmbp-ledger B961): THE verb dispatch both faces call — the host face's buttons and keys (`stria::nle_face`
/// `Face::verb` / `Face::key`) and the kernel Player's editing keys (`video/vplay.rs` `edit_key`). Each face keeps its own
/// key BINDINGS (the host's `KEYS` names, the kernel's byte table) and maps them onto these words; the arms are the host
/// face's, moved here unchanged. `None`: not an editor verb (the face's own transport, e.g. `play`, stays the face's).
/// NLE6KEYSLABELS (rmbp-ledger B968): `zoom0` puts the zoom back to [`ZOOM_DEFAULT`] (the kernel's `0` key).
impl EditorState {
    pub fn verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let ph = self.playhead; if let Some(r) = self.size_verb(v) { return Some(r); } if let Some(r) = self.look_verb(v) { return Some(r); } if let Some(r) = self.marker_verb(v) { return Some(r); } if let Some(r) = self.jump_verb(v) { return Some(r); } if let Some(r) = self.marker_style_verb(v) { return Some(r); } if let Some(r) = self.marker_clips_verb(v) { return Some(r); } if let Some(r) = self.marker_selection_verb(v) { return Some(r); } if let Some(r) = self.marker_at_marks_verb(v) { return Some(r); } if let Some(r) = self.marker_snap_verb(v) { return Some(r); } if let Some(r) = self.playhead_snap_verb(v) { return Some(r); } // STRIAPLAYHEADSNAP (SR9500): `playhead-snap` (file tail); STRIAMARKERSNAP (SR9477): `marker-snap` (file tail); STRIAMARKERMARKS (SR9458): `marker-at-marks` (file tail); STRIAMARKERSELECTION (SR9418): `marker-selection` (file tail); STRIAMARKERCLIPS (SR9396): `marker-clips` (file tail); STRIAMARKERJUMPKEYSNEXT (SR984): `marker colour` / `marker range` (file tail); NLETRANSITIONFACE (SR691): `kind` / `ease` (file tail); NLESIZEPOLICYUI (SR402): the `size` words (file tail)
        Some(match v {
            "prev" => {
                self.nudge(-1);
                Ok(())
            }
            "next" => {
                self.nudge(1);
                Ok(())
            }
            "split" => self.split_at_playhead(),
            "delete" => self.ripple_delete(),
            "undo" => {
                self.undo();
                Ok(())
            }
            "redo" => {
                self.redo();
                Ok(())
            }
            "zoom-" => {
                self.zoom_by(-1);
                Ok(())
            }
            "zoom+" => {
                self.zoom_by(1);
                Ok(())
            }
            "zoom0" => {
                self.zoom = ZOOM_DEFAULT;
                Ok(())
            }
            "[" => self.trim(Edge::In, -1),
            "]" => self.trim(Edge::In, 1),
            "{" => self.trim(Edge::Out, -1),
            "}" => self.trim(Edge::Out, 1),
            "lift" => self.lift_selected(),
            "mark-in" => match self.selected() {
                Some(c) => self.trim(Edge::In, ph - c.at),
                None => Err(EditError::NoClip),
            },
            "mark-out" => match self.selected() {
                Some(c) => self.trim(Edge::Out, ph - c.end()),
                None => Err(EditError::NoClip),
            },
            "home" => {
                self.seek(0);
                Ok(())
            }
            "end" => {
                let e = self.timeline.end();
                self.seek(e);
                Ok(())
            }
            "nudge-" => self.move_set(-1),
            "nudge+" => self.move_set(1),
            _ if rtrim_words(v).is_some() => self.rtrim_verb(v),
            _ if slipslide_words(v).is_some() => self.slipslide_verb(v),
            _ if mark_words(v).is_some() => self.marks_verb(v),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod verb_tests {
    use super::*;
    use crate::Kind;

    /// stria::nle_face's `synth_fixture` cut list (A 13..23 at 0, B 0..10 at 10, A 23..33 at 25), video only.
    fn state() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 13, 23, 0), Clip::new(b, 0, 10, 10), Clip::new(a, 23, 33, 25)];
        EditorState::new(tl)
    }

    /// NLE6KEYS: each verb is the op the host face ran by hand; a face word that is not an editor verb is `None`.
    #[test]
    fn verb_is_the_host_dispatch() {
        let mut st = state();
        let tl0 = st.timeline.clone();
        st.select(0, 1).unwrap();
        st.seek(13);
        assert_eq!(st.verb("mark-in"), Some(Ok(())));
        let want1 = tl0.trim_in(0, 1, 3).unwrap();
        assert_eq!(st.timeline, want1);
        assert_eq!(st.verb("["), Some(Ok(())));
        assert_eq!(st.timeline, want1.trim_in(0, 1, 2).unwrap());
        assert_eq!(st.verb("undo"), Some(Ok(())));
        assert_eq!(st.timeline, want1);
        st.seek(16);
        assert_eq!(st.verb("split"), Some(Ok(())));
        assert_eq!(st.timeline, want1.split(0, 16).unwrap());
        assert_eq!(st.verb("end"), Some(Ok(())));
        assert_eq!(st.playhead, st.timeline.end());
        assert_eq!(st.verb("play"), None);
        st.deselect();
        assert_eq!(st.verb("]"), Some(Err(EditError::NoClip)));
    }
}

// ── NLESIZEPOLICYUI (LEDGER SR402): the reel's size policy from the editor (handlers.md §5 NLEPROBE-HDR's NLE-SIZE-POLICY-UI) ──
// The `size` words ride THE verb dispatch ([`EditorState::verb`]) both faces call: `size <reel> <policy>` sets a reel's
// [`crate::SizePolicy`] through `Timeline::set_size_policy` and the ONE `commit` (undo-able; the EDL's `* UNA SIZE` line is
// written by `edl::write` wherever a face saves), bare `size` cycles the selected clip's reel through `SizePolicy::next`
// (the host face's Size button). Refused by name: an unknown reel `EditError::NoSource`, an unknown policy word (or the
// wrong number of words) `EditError::Policy`, a bare `size` with no clip selected `EditError::NoClip`.
impl EditorState {
    /// Reel `reel`'s size policy set to `p` (one commit; the same policy again commits nothing).
    pub fn set_size_policy(&mut self, reel: &str, p: crate::SizePolicy) -> Result<(), EditError> {
        let src = self.timeline.source_by_reel(reel).ok_or(EditError::NoSource)?;
        if src.size_policy == p {
            return Ok(());
        }
        let tl = self.timeline.set_size_policy(src.id, p)?;
        self.commit(tl);
        Ok(())
    }
    /// The selected clip's reel steps to its next size policy (Letterbox -> Fill -> Stretch -> Adopt -> Letterbox).
    pub fn cycle_size(&mut self) -> Result<(), EditError> {
        let c = self.selected().ok_or(EditError::NoClip)?;
        let src = self.timeline.source(c.src).ok_or(EditError::NoSource)?;
        let tl = self.timeline.set_size_policy(src.id, src.size_policy.next())?;
        self.commit(tl);
        Ok(())
    }
    /// The `size` words of [`EditorState::verb`]; `None` when `v` is not a `size` verb.
    fn size_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let mut w = v.split_ascii_whitespace();
        if w.next() != Some("size") {
            return None;
        }
        Some(match (w.next(), w.next(), w.next()) {
            (None, _, _) => self.cycle_size(),
            (Some(reel), Some(word), None) => match crate::SizePolicy::from_name(word) {
                Some(p) => self.set_size_policy(reel, p),
                None if self.timeline.source_by_reel(reel).is_none() => Err(EditError::NoSource),
                None => Err(EditError::Policy),
            },
            (Some(reel), None, _) if self.timeline.source_by_reel(reel).is_none() => Err(EditError::NoSource),
            _ => Err(EditError::Policy),
        })
    }
}

// ---- NLE3ETRIMSTRETCH (LEDGER SR692): the ripple trim and the transitioned pair's move from the editor (named tail block) ----
// `rtrim <in|out> <delta>` rides THE verb dispatch both faces call: the selected clip's edge moves by `delta` source ticks
// through `Timeline::ripple_trim_in` / `ripple_trim_out` (later clips of its track follow; ONE commit). `move_set` moves a
// set that is exactly a transitioned pair (two butted clips of one track with a two-clip transition on their cut) through
// `Timeline::move_pair`, so the transition goes with them; any other set is `move_many` as before.
impl EditorState {
    /// The ripple twin of [`EditorState::trim`]: the selected clip's in or out point by `delta` source ticks, keeping its
    /// start; the rest of its track follows.
    pub fn ripple_trim(&mut self, edge: Edge, delta: i64) -> Result<(), EditError> {
        let (track, idx) = self.selection.ok_or(EditError::NoClip)?;
        let c = self.selected().ok_or(EditError::NoClip)?;
        let tl = match edge {
            Edge::In => self.timeline.ripple_trim_in(track, idx, c.src_in + delta)?,
            Edge::Out => self.timeline.ripple_trim_out(track, idx, c.src_out + delta)?,
        };
        self.commit(tl);
        Ok(())
    }
    /// The set as a transitioned pair: `(track, outgoing index)` when it is exactly clips `i` and `i + 1` of one track,
    /// butted, with a two-clip (not BL) transition on their cut.
    fn pair_pick(&self) -> Option<(usize, usize)> {
        let [(t, i), (u, j)] = self.set[..] else { return None };
        let tr = self.timeline.tracks.get(t)?;
        let (o, n) = (tr.clips.get(i)?, tr.clips.get(j)?);
        let cut = o.end();
        let ok = t == u && j == i + 1 && n.at == cut && tr.transitions.iter().any(|x| x.at == cut && !x.from_black && !x.to_black);
        ok.then_some((t, i))
    }
    /// The `rtrim` words of [`EditorState::verb`].
    fn rtrim_verb(&mut self, v: &str) -> Result<(), EditError> {
        match rtrim_words(v) {
            Some((edge, delta)) => self.ripple_trim(edge, delta),
            None => Err(EditError::NoClip),
        }
    }
}

/// `rtrim in <delta>` / `rtrim out <delta>` (delta in source ticks, signed); any other shape is not this verb.
fn rtrim_words(v: &str) -> Option<(Edge, i64)> {
    let mut w = v.split_ascii_whitespace();
    if w.next() != Some("rtrim") {
        return None;
    }
    let edge = match w.next()? {
        "in" => Edge::In,
        "out" => Edge::Out,
        _ => return None,
    };
    let delta = w.next()?.parse::<i64>().ok()?;
    w.next().is_none().then_some((edge, delta))
}

// ---- NLE3ESLIP (LEDGER SR704): slip and slide from the editor (named tail block) ----
// `slip <delta>` / `slide <delta>` ride THE verb dispatch both faces call (and the `--do` tokens): the selected clip slips
// its source window (`Timeline::slip`) or slides along its track with its neighbours' edges following (`Timeline::slide`),
// ONE commit each (undo restores the whole pre-op timeline); a refusal leaves the state and names its `EditError`.
impl EditorState {
    /// Slip the selected clip by `delta` source ticks (`Timeline::slip`).
    pub fn slip_selected(&mut self, delta: i64) -> Result<(), EditError> {
        let (track, idx) = self.selection.ok_or(EditError::NoClip)?;
        let tl = self.timeline.slip(track, idx, delta)?;
        self.commit(tl);
        Ok(())
    }
    /// Slide the selected clip by `delta` timeline ticks (`Timeline::slide`); the selection stays on it.
    pub fn slide_selected(&mut self, delta: i64) -> Result<(), EditError> {
        let (track, idx) = self.selection.ok_or(EditError::NoClip)?;
        let tl = self.timeline.slide(track, idx, delta)?;
        self.commit(tl);
        Ok(())
    }
    /// The `slip` / `slide` words of [`EditorState::verb`].
    fn slipslide_verb(&mut self, v: &str) -> Result<(), EditError> {
        match slipslide_words(v) {
            Some((true, delta)) => self.slip_selected(delta),
            Some((false, delta)) => self.slide_selected(delta),
            None => Err(EditError::NoClip),
        }
    }
}

/// `slip <delta>` -> `(true, delta)`, `slide <delta>` -> `(false, delta)` (signed ticks); any other shape is not this verb.
fn slipslide_words(v: &str) -> Option<(bool, i64)> {
    let mut w = v.split_ascii_whitespace();
    let slip = match w.next()? {
        "slip" => true,
        "slide" => false,
        _ => return None,
    };
    let delta = w.next()?.parse::<i64>().ok()?;
    w.next().is_none().then_some((slip, delta))
}

// ---- NLE5DRANGESAVE (LEDGER SR723): the export range's marks from the editor through the one commit (named tail block) ----
// The marks live on the `Timeline` (`Timeline::marks`), so setting one is ONE commit (undo-able, it dirties the document,
// `edl::write` saves it as `* UNA MARK`). `mark in` / `mark out` set that mark at the playhead keeping the other, `mark
// clear` clears both; they ride THE verb dispatch both faces call. The host face's `in` / `out` toggles (SR717) call
// `set_marks` too. Refused by name through `Timeline::set_marks`: `EditError::Marks`, `EditError::Negative`.
impl EditorState {
    /// The export marks set to `m` (one commit; the same marks again commit nothing).
    pub fn set_marks(&mut self, m: (Option<i64>, Option<i64>)) -> Result<(), EditError> {
        if self.timeline.marks == m {
            return Ok(());
        }
        let tl = self.timeline.set_marks(m)?;
        self.commit(tl);
        Ok(())
    }
    /// The `mark` words of [`EditorState::verb`].
    fn marks_verb(&mut self, v: &str) -> Result<(), EditError> {
        let (ph, (a, b)) = (self.playhead, self.timeline.marks);
        match mark_words(v) {
            Some(Some(Edge::In)) => self.set_marks((Some(ph), b)),
            Some(Some(Edge::Out)) => self.set_marks((a, Some(ph))),
            Some(None) => self.set_marks((None, None)),
            None => Err(EditError::Marks),
        }
    }
}

/// `mark in` -> `Some(Some(Edge::In))`, `mark out` -> `Some(Some(Edge::Out))`, `mark clear` -> `Some(None)`; any other
/// shape is not this verb.
fn mark_words(v: &str) -> Option<Option<Edge>> {
    let mut w = v.split_ascii_whitespace();
    if w.next() != Some("mark") {
        return None;
    }
    let m = match w.next()? {
        "in" => Some(Edge::In),
        "out" => Some(Edge::Out),
        "clear" => None,
        _ => return None,
    };
    w.next().is_none().then_some(m)
}

// ---- NLETRANSITIONFACE (LEDGER SR691): the transition's kind and ease verbs (named tail block) ----
// The `kind` and `ease` words ride THE verb dispatch ([`EditorState::verb`]) both faces call, so the host face's buttons,
// `stria-view --do` and the kernel Player's keys all reach them. `kind <code>` reads its code through the EDL's ONE parser
// (`edl::transition_kind`: `D` or a `W<nnn>` [`crate::WipeDir::from_code`] builds) and re-puts the selected transition with
// that kind (`Timeline::put_transition`, which keeps its `dur`, its black flags and its ease); bare `kind` steps Dissolve ->
// every built wipe in ascending SMPTE code order -> Dissolve. `ease <word>` ([`crate::Ease::from_name`]) takes the transition
// off its cut and puts it back with the new ease (two pure ops, ONE commit: put_transition alone keeps the old ease); bare
// `ease` steps [`crate::Ease::ALL`]. Each change is ONE `commit` (undo-able); the same value again commits nothing. Refused
// as `EditError::Transition`: no transition selected, a `C` / unknown / refused code, an unknown ease word, extra words.
impl EditorState {
    /// The selected transition given `kind` (one commit; the same kind again commits nothing).
    pub fn set_transition_kind(&mut self, kind: crate::TransitionKind) -> Result<(), EditError> {
        let (track, idx) = self.transition.ok_or(EditError::Transition)?;
        let x = self.selected_transition().ok_or(EditError::Transition)?;
        if x.kind == kind {
            return Ok(());
        }
        let tl = self.timeline.put_transition(track, Transition { kind, ..x })?;
        self.commit(tl);
        self.transition = Some((track, idx));
        Ok(())
    }
    /// The selected transition's next kind: Dissolve -> the built wipes in ascending SMPTE code -> Dissolve.
    pub fn cycle_transition_kind(&mut self) -> Result<(), EditError> {
        let x = self.selected_transition().ok_or(EditError::Transition)?;
        let from = match x.kind {
            crate::TransitionKind::Dissolve => 0,
            crate::TransitionKind::Wipe(d) => d.code(),
        };
        let next = (from.saturating_add(1)..=999).find_map(crate::WipeDir::from_code);
        self.set_transition_kind(next.map_or(crate::TransitionKind::Dissolve, crate::TransitionKind::Wipe))
    }
    /// The selected transition given `ease` (one commit of `remove_transition` + `put_transition`; the same ease again
    /// commits nothing).
    pub fn set_transition_ease(&mut self, ease: crate::Ease) -> Result<(), EditError> {
        let (track, idx) = self.transition.ok_or(EditError::Transition)?;
        let x = self.selected_transition().ok_or(EditError::Transition)?;
        if x.ease == ease {
            return Ok(());
        }
        let tl = self.timeline.remove_transition(track, x.at)?.put_transition(track, Transition { ease, ..x })?;
        self.commit(tl);
        self.transition = Some((track, idx));
        Ok(())
    }
    /// The selected transition's next ease in [`crate::Ease::ALL`] (InOut wraps to Linear).
    pub fn cycle_transition_ease(&mut self) -> Result<(), EditError> {
        let x = self.selected_transition().ok_or(EditError::Transition)?;
        let all = crate::Ease::ALL;
        let i = all.iter().position(|&e| e == x.ease).unwrap_or(0);
        self.set_transition_ease(all[(i + 1) % all.len()])
    }
    /// The `kind` / `ease` words of [`EditorState::verb`]; `None` when `v` is neither.
    fn look_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let mut w = v.split_ascii_whitespace();
        let word = w.next().filter(|&w| w == "kind" || w == "ease")?;
        Some(match (word, w.next(), w.next()) {
            ("kind", None, _) => self.cycle_transition_kind(),
            ("kind", Some(code), None) => match edl::transition_kind(code) {
                Some(Some(k)) => self.set_transition_kind(k),
                _ => Err(EditError::Transition),
            },
            ("ease", None, _) => self.cycle_transition_ease(),
            ("ease", Some(name), None) => match crate::Ease::from_name(name) {
                Some(e) => self.set_transition_ease(e),
                None => Err(EditError::Transition),
            },
            _ => Err(EditError::Transition),
        })
    }
}

// ---- STRIATITLECLIP (LEDGER SR828): a title card laid at the playhead as ONE commit (named tail block) ----
impl EditorState {
    /// A new generated title source (reel the first free `T<n>`, its text `text`, `dur` ticks) inserted at the playhead on
    /// the first video track through `Timeline::place` (`Mode::Insert`): ONE commit, so undo removes the source and the clip;
    /// the new clip is selected. Refused by name: no video track `EditError::NoTrack`; `dur < 1` `EditError::Empty`.
    pub fn add_title(&mut self, text: &str, dur: i64) -> Result<(), EditError> {
        let track = self.timeline.tracks.iter().position(|t| t.kind == crate::Kind::Video).ok_or(EditError::NoTrack)?;
        let reel = (1u32..).map(|n| alloc::format!("T{n}")).find(|r| self.timeline.source_by_reel(r).is_none()).expect("a free T<n> reel");
        let mut tl = self.timeline.clone();
        let id = tl.add_source(&reel, dur.max(0));
        if let Some(s) = tl.sources.last_mut() {
            s.title = Some(alloc::string::String::from(text));
        }
        let at = self.playhead;
        let tl = tl.place(track, crate::Clip::new(id, 0, dur, at), crate::Mode::Insert)?;
        self.commit(tl);
        let _ = self.select_at(track, at);
        Ok(())
    }
}

// ---- STRIAMARKERS (LEDGER SR835): drop / remove a named marker at the playhead through the one commit (named tail block) ----
// `mark [<name>]` drops a marker at the playhead (default name `Timeline::marker_name`, the first free `M<n>`), `unmark`
// removes the one at the playhead; each is ONE `commit` (undo-able, it dirties the document, `edl::write` keeps it as
// `* UNA MARKER`), riding THE verb dispatch both faces call. SR723's export words `mark in` / `mark out` / `mark clear` keep
// their meaning (`mark_words` takes them first), so a marker cannot be named exactly `in`, `out` or `clear`. Refused by
// name: a taken tick or nothing to remove `EditError::Marker`.

/// STRIAMARKERS (SR835): a marker word of [`EditorState::verb`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkerWord<'a> {
    /// `mark` (`None`: the default name) or `mark <name>`.
    Mark(Option<&'a str>),
    /// `unmark`.
    Unmark,
}

/// STRIAMARKERS (SR835): `unmark`, `mark`, `mark <name>` (the rest trimmed); `None` for any other word, SR723's export
/// words included.
pub fn marker_word(v: &str) -> Option<MarkerWord<'_>> {
    let v = v.trim();
    match v {
        "unmark" => return Some(MarkerWord::Unmark),
        "mark" => return Some(MarkerWord::Mark(None)),
        _ => {}
    }
    let rest = v.strip_prefix("mark")?;
    if !rest.starts_with(char::is_whitespace) || mark_words(v).is_some() {
        return None;
    }
    Some(MarkerWord::Mark(Some(rest.trim())))
}

impl EditorState {
    /// A marker at the playhead named `name` (`None`: [`Timeline::marker_name`]): ONE commit. Refused: a marker already
    /// there (`EditError::Marker`).
    pub fn mark(&mut self, name: Option<&str>) -> Result<(), EditError> {
        let name = name.map_or_else(|| self.timeline.marker_name(), alloc::string::String::from);
        let tl = self.timeline.mark(self.playhead, &name)?;
        self.commit(tl);
        Ok(())
    }
    /// The marker at the playhead removed: ONE commit. Refused: none there (`EditError::Marker`).
    pub fn unmark(&mut self) -> Result<(), EditError> {
        let tl = self.timeline.unmark(self.playhead).ok_or(EditError::Marker)?;
        self.commit(tl);
        Ok(())
    }
    /// The marker words of [`EditorState::verb`]; `None` for any other word.
    fn marker_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        Some(match marker_word(v)? {
            MarkerWord::Mark(name) => self.mark(name),
            MarkerWord::Unmark => self.unmark(),
        })
    }
}

// ---- STRIAMARKERJUMP (LEDGER SR894): marker- / marker+ / cut- / cut+ jump the playhead (named tail block) ----
// View words (no commit: no undo step, the document is not dirtied): `marker-` / `marker+` move the playhead to the
// previous / next named marker (`Timeline.markers`, already sorted), `cut-` / `cut+` to the previous / next clip edge on any
// track (`view::snap_targets`, THE clip-edge walk, called unchanged). The move is `seek` (THE clamped playhead road); a
// target past `timeline.end()` is skipped; with nowhere to go the playhead stays (like `next` at the end).

/// STRIAMARKERJUMP (SR894): what a jump word steps to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Jump {
    /// The named markers.
    Marker,
    /// Every clip's `at` and `end` on any track.
    Cut,
}

/// STRIAMARKERJUMP (SR894): `marker-` / `marker+` / `cut-` / `cut+` (trimmed) as `(what, forward)`; `None` for any other word.
pub fn jump_word(v: &str) -> Option<(Jump, bool)> {
    match v.trim() {
        "marker-" => Some((Jump::Marker, false)),
        "marker+" => Some((Jump::Marker, true)),
        "cut-" => Some((Jump::Cut, false)),
        "cut+" => Some((Jump::Cut, true)),
        _ => None,
    }
}

impl EditorState {
    /// The ticks a `j` jump may land on, sorted ascending: the markers' ticks, or the clip edges of
    /// [`crate::view::snap_targets`] (no exclusion, no playhead).
    pub fn jump_targets(&self, j: Jump) -> Vec<i64> {
        match j {
            Jump::Cut => crate::view::snap_targets(self, &[], false),
            Jump::Marker => self.timeline.markers.iter().map(|m| m.at).collect(),
        }
    }
    /// The playhead to the first target after it (`forward`, at most `timeline.end()`) or the last target before it,
    /// through `seek`. False when there is none (the playhead stays).
    pub fn jump(&mut self, j: Jump, forward: bool) -> bool {
        let (ph, end) = (self.playhead, self.timeline.end().max(0));
        let t = self.jump_targets(j);
        let to = if forward { t.iter().copied().find(|&x| x > ph && x <= end) } else { t.iter().rev().copied().find(|&x| x < ph) };
        match to {
            Some(x) => {
                self.seek(x);
                true
            }
            None => false,
        }
    }
    /// The jump words of [`EditorState::verb`] (always `Ok`: a view word); `None` for any other word.
    fn jump_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        if let Some(last) = marker_edge_word(v) { self.marker_edge(last); return Some(Ok(())); } let (j, forward) = jump_word(v)?; // STRIAMARKEREDGE (SR9354): `marker-first` / `marker-last` seek the first / last marker (file tail)
        self.jump(j, forward);
        Some(Ok(()))
    }
}

#[cfg(test)]
mod striamarkerjump_tests {
    use super::*;
    use crate::Kind;

    /// stria::nle_face's `synth_fixture` cut list on two tracks: edges 0, 10, 20, 25, 35.
    fn state() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        for t in 0..2 {
            tl.tracks[t].clips = alloc::vec![Clip::new(a, 13, 23, 0), Clip::new(b, 0, 10, 10), Clip::new(a, 23, 33, 25)];
        }
        EditorState::new(tl)
    }

    #[test]
    fn striamarkerjump_cut_steps_every_clip_edge_and_stops_at_the_ends() {
        let mut st = state();
        let tl0 = st.timeline.clone();
        assert_eq!(st.jump_targets(Jump::Cut), alloc::vec![0, 10, 20, 25, 35]);
        for want in [10, 20, 25, 35, 35] {
            assert_eq!(st.verb("cut+"), Some(Ok(())));
            assert_eq!(st.playhead, want);
        }
        for want in [25, 20, 10, 0, 0] {
            assert_eq!(st.verb("cut-"), Some(Ok(())));
            assert_eq!(st.playhead, want);
        }
        st.seek(12);
        assert_eq!(st.verb("cut-"), Some(Ok(())));
        assert_eq!(st.playhead, 10);
        assert_eq!(st.timeline, tl0);
        assert!(!st.undo(), "a jump is not an undo step");
    }

    #[test]
    fn striamarkerjump_marker_steps_the_markers_and_skips_past_the_end() {
        let mut st = state();
        assert!(!st.jump(Jump::Marker, true), "no markers: nowhere to go");
        assert_eq!(st.playhead, 0);
        st.timeline = st.timeline.mark(5, "A").unwrap().mark(30, "B").unwrap().mark(99, "C").unwrap();
        let tl0 = st.timeline.clone();
        for want in [5, 30, 30] {
            assert_eq!(st.verb("marker+"), Some(Ok(())));
            assert_eq!(st.playhead, want);
        }
        assert_eq!(st.verb("marker-"), Some(Ok(())));
        assert_eq!(st.playhead, 5);
        assert!(!st.jump(Jump::Marker, false));
        assert_eq!(st.playhead, 5);
        assert_eq!(st.timeline, tl0);
        assert!(!st.undo(), "a jump is not an undo step");
    }

    #[test]
    fn striamarkerjump_words() {
        assert_eq!(jump_word(" cut+ "), Some((Jump::Cut, true)));
        assert_eq!(jump_word("marker-"), Some((Jump::Marker, false)));
        for v in ["marker", "cut", "mark -", "markers+", "cut +"] {
            assert_eq!(jump_word(v), None, "{v}");
        }
        assert_eq!(marker_word("marker+"), None, "SR835's mark road never takes a jump word");
    }
}

// ---- STRIAMARKERJUMPKEYSNEXT (LEDGER SR984): `marker colour` / `marker range` through the one commit (named tail block) ----
// `marker colour` cycles the colour of the marker AT the playhead to the next of `MARKER_COLOURS`, `marker colour <name>`
// sets it (an unknown name is not a word); `marker range` gives the last marker at or before the playhead the length
// playhead - at (on the marker's own tick: 0, a point marker again). Each is ONE commit (undo step, dirty); nothing to
// change (no marker, the same colour / length) is `EditError::Marker` with no commit. Neither word starts `mark `, so
// SR835's `marker_word` never takes it as a marker name, and neither is SR894's jump word.

/// STRIAMARKERJUMPKEYSNEXT (SR984): a marker style word of [`EditorState::verb`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkerStyle {
    /// `marker colour` (`None`: the next colour) or `marker colour <name>`.
    Colour(Option<u8>),
    /// `marker range`.
    Range,
}

/// STRIAMARKERJUMPKEYSNEXT (SR984): `marker colour`, `marker colour <name>`, `marker range` (trimmed); `None` for any
/// other word, an unknown colour name included.
pub fn marker_style_word(v: &str) -> Option<MarkerStyle> {
    let mut w = v.split_ascii_whitespace();
    if w.next() != Some("marker") {
        return None;
    }
    let s = match (w.next()?, w.next()) {
        ("range", None) => MarkerStyle::Range,
        ("colour", None) => MarkerStyle::Colour(None),
        ("colour", Some(name)) => MarkerStyle::Colour(Some(crate::marker_colour(name)?)),
        _ => return None,
    };
    if w.next().is_some() {
        return None;
    }
    Some(s)
}

impl EditorState {
    /// The marker at the playhead coloured `colour` (`None`: the next colour of the table, wrapping): ONE commit.
    /// Refused: no marker there, or it already has the colour (`EditError::Marker`).
    pub fn colour_marker(&mut self, colour: Option<u8>) -> Result<(), EditError> {
        let m = self.timeline.marker_at(self.playhead).ok_or(EditError::Marker)?;
        let c = colour.unwrap_or(((usize::from(m.colour) + 1) % crate::MARKER_COLOURS.len()) as u8);
        let tl = self.timeline.colour_marker(self.playhead, c).ok_or(EditError::Marker)?;
        self.commit(tl);
        Ok(())
    }
    /// The last marker at or before the playhead spanning to the playhead: ONE commit. Refused: no such marker, or it
    /// already ends there (`EditError::Marker`).
    pub fn range_marker(&mut self) -> Result<(), EditError> {
        let at = self.timeline.marker_before(self.playhead).ok_or(EditError::Marker)?.at;
        let tl = self.timeline.range_marker(at, self.playhead - at).ok_or(EditError::Marker)?;
        self.commit(tl);
        Ok(())
    }
    /// The marker style words of [`EditorState::verb`]; `None` for any other word.
    fn marker_style_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        Some(match marker_style_word(v)? {
            MarkerStyle::Colour(c) => self.colour_marker(c),
            MarkerStyle::Range => self.range_marker(),
        })
    }
}

#[cfg(test)]
mod striamarkerjumpkeysnext_tests {
    use super::*;
    use crate::Kind;

    fn state() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 35, 0)];
        EditorState::new(tl.mark(12, "M1").unwrap())
    }

    /// STRIAMARKERJUMPKEYSNEXT M3: the words parse; no other word (a marker name, a jump word) is taken.
    #[test]
    fn striamarkerjumpkeysnext_words() {
        assert_eq!(marker_style_word(" marker colour "), Some(MarkerStyle::Colour(None)));
        assert_eq!(marker_style_word("marker colour green"), Some(MarkerStyle::Colour(Some(3))));
        assert_eq!(marker_style_word("marker range"), Some(MarkerStyle::Range));
        for v in ["marker colour mauve", "marker range 3", "marker", "marker+", "mark colour", "marker colour red x"] {
            assert_eq!(marker_style_word(v), None, "{v}");
        }
        assert_eq!(marker_word("marker colour"), None, "SR835's mark road never takes a style word");
        assert_eq!(jump_word("marker range"), None);
    }

    /// STRIAMARKERJUMPKEYSNEXT M3: `marker colour` cycles and `marker colour <name>` sets the playhead's marker, one undo
    /// step each; with no marker there, or the same colour, nothing is committed.
    #[test]
    fn striamarkerjumpkeysnext_colour_is_one_commit() {
        let mut st = state();
        assert_eq!(st.verb("marker colour"), Some(Err(EditError::Marker)), "no marker at 0");
        assert_eq!(st.undo_depth(), 0);
        st.seek(12);
        assert_eq!(st.verb("marker colour"), Some(Ok(())));
        assert_eq!((st.timeline.markers[0].colour, st.undo_depth()), (1, 1));
        assert_eq!(st.verb("marker colour green"), Some(Ok(())));
        assert_eq!((st.timeline.markers[0].colour, st.undo_depth()), (3, 2));
        assert_eq!(st.verb("marker colour green"), Some(Err(EditError::Marker)), "already green");
        assert_eq!(st.undo_depth(), 2);
        assert_eq!(st.verb("marker colour pink"), Some(Ok(())));
        assert_eq!(st.verb("marker colour"), Some(Ok(())));
        assert_eq!(st.timeline.markers[0].colour, 0, "the cycle wraps to orange");
        assert!(st.undo());
        assert_eq!(st.timeline.markers[0].colour, 7);
    }

    /// STRIAMARKERJUMPKEYSNEXT M3: `marker range` spans the last marker at or before the playhead to the playhead; on
    /// its own tick it clears; before every marker, or unchanged, nothing is committed.
    #[test]
    fn striamarkerjumpkeysnext_range_is_one_commit() {
        let mut st = state();
        st.seek(5);
        assert_eq!(st.verb("marker range"), Some(Err(EditError::Marker)), "no marker at or before 5");
        st.seek(20);
        assert_eq!(st.verb("marker range"), Some(Ok(())));
        assert_eq!((st.timeline.markers[0].len, st.undo_depth()), (8, 1));
        assert_eq!(st.verb("marker range"), Some(Err(EditError::Marker)), "already ends at 20");
        assert_eq!(st.undo_depth(), 1);
        st.seek(12);
        assert_eq!(st.verb("marker range"), Some(Ok(())));
        assert_eq!((st.timeline.markers[0].len, st.undo_depth()), (0, 2));
        assert_eq!(st.timeline.validate(), Ok(()));
    }
}

// ---- STRIAKMARKERJUMP (LEDGER SR9064): the jump keys both faces bind (named tail block) ----
// One character means one word on both faces: `;` / `'` are SR894's `marker-` / `marker+` (view words through
// `EditorState::verb`). The kernel Player's key door reads this table (vplay.rs `edit_verb`); the host face's KEYS rows
// are a literal slice and a test (stria tests/nle.rs) ties them to it.

/// STRIAKMARKERJUMP (SR9064): the key bytes of the marker jump words.
pub const JUMP_KEYS: [(u8, &str); 2] = [(b';', "marker-"), (b'\'', "marker+")];

/// STRIAKMARKERJUMP (SR9064): the jump word a key byte names ([`JUMP_KEYS`]); `None` for any other byte.
pub fn jump_key(b: u8) -> Option<&'static str> {
    JUMP_KEYS.iter().find(|k| k.0 == b).map(|k| k.1).or_else(|| cut_jump_key(b)) // STRIAKCUTJUMP (LEDGER SR9091): Up / Down the cut jumps (file tail)
}

#[cfg(test)]
mod striakmarkerjump_tests {
    use super::*;
    use crate::Kind;

    #[test]
    fn striakmarkerjump_keys_name_the_marker_jump_words() {
        assert_eq!(jump_key(b';').and_then(jump_word), Some((Jump::Marker, false)));
        assert_eq!(jump_key(b'\'').and_then(jump_word), Some((Jump::Marker, true)));
        for b in [b'm', b':', b'"', b',', b'.', b' ', 0u8] {
            assert_eq!(jump_key(b), None, "{b}");
        }
    }

    #[test]
    fn striakmarkerjump_key_word_jumps_through_the_one_dispatch() {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 40, 0)];
        let mut st = EditorState::new(tl);
        st.timeline = st.timeline.mark(5, "A").unwrap().mark(30, "B").unwrap();
        let tl0 = st.timeline.clone();
        let (back, fwd) = (jump_key(b';').unwrap(), jump_key(b'\'').unwrap());
        for want in [5, 30, 30] {
            assert_eq!(st.verb(fwd), Some(Ok(())));
            assert_eq!(st.playhead, want);
        }
        for want in [5, 5] {
            assert_eq!(st.verb(back), Some(Ok(())));
            assert_eq!(st.playhead, want);
        }
        assert_eq!(st.timeline, tl0);
        assert!(!st.undo(), "a jump key is not an undo step");
    }
}

// ---- STRIAKCUTJUMP (LEDGER SR9091): the clip-edge jump keys both faces bind (named tail block) ----
// One key means one word on both faces: Up / Down are SR894's `cut-` / `cut+` (view words through `EditorState::verb`).
// The kernel Player gets the arrows as single bytes (una_abi `KEY_UP` 0x1F / `KEY_DOWN` 0x1E; player.rs `key_route`
// hands every byte but Space / Left / Right to `edit_post`) and reads them through [`jump_key`]; the host face gets the
// named keys (`Up` / `Down`) through its KEYS slice, which a test (stria tests/nle.rs) ties to this table. timeline_core
// does not link una_abi: vplay.rs asserts the bytes at compile time.

/// STRIAKCUTJUMP (SR9091): `(Player byte, host key name, word)` of the clip-edge jump words.
pub const CUT_JUMP_KEYS: [(u8, &str, &str); 2] = [(0x1F, "Up", "cut-"), (0x1E, "Down", "cut+")];

/// STRIAKCUTJUMP (SR9091): the cut jump word a Player byte names ([`CUT_JUMP_KEYS`]); `None` for any other byte.
pub fn cut_jump_key(b: u8) -> Option<&'static str> {
    CUT_JUMP_KEYS.iter().find(|k| k.0 == b).map(|k| k.2)
}

#[cfg(test)]
mod striakcutjump_tests {
    use super::*;
    use crate::Kind;

    #[test]
    fn striakcutjump_arrow_bytes_name_the_cut_words() {
        assert_eq!(jump_key(0x1F).and_then(jump_word), Some((Jump::Cut, false)));
        assert_eq!(jump_key(0x1E).and_then(jump_word), Some((Jump::Cut, true)));
        assert_eq!(jump_key(b';').and_then(jump_word), Some((Jump::Marker, false)));
        assert_eq!(jump_key(b'\'').and_then(jump_word), Some((Jump::Marker, true)));
        for b in [0x1Cu8, 0x1D, 0x1B, b'm', 0u8] {
            assert_eq!(cut_jump_key(b), None, "{b}");
            assert_eq!(jump_key(b), None, "{b}");
        }
    }

    #[test]
    fn striakcutjump_arrow_key_jumps_through_the_one_dispatch() {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(a, 10, 30, 10)];
        let mut st = EditorState::new(tl);
        let tl0 = st.timeline.clone();
        let (back, fwd) = (jump_key(0x1F).unwrap(), jump_key(0x1E).unwrap());
        for want in [10, 30, 30] {
            assert_eq!(st.verb(fwd), Some(Ok(())));
            assert_eq!(st.playhead, want);
        }
        for want in [10, 0, 0] {
            assert_eq!(st.verb(back), Some(Ok(())));
            assert_eq!(st.playhead, want);
        }
        assert_eq!(st.timeline, tl0);
        assert!(!st.undo(), "a jump key is not an undo step");
    }
}

// ---- STRIAJUMPREFUSE (LEDGER SR9303): the jump words' refusal text (named tail block) ----
// A jump word with nowhere to go (`EditorState::jump` false, the playhead stays) is worded HERE once, for the host face's
// message row (`Face::jump_verb`) and the kernel Player's `[nle] edit <verb> at=<tick> unchanged: <text>` line alike:
// `cut+: no clip edge after <tc>`, `cut-: no clip edge before <tc>`, `marker+: no marker after <tc>`, `marker-: no marker
// before <tc>`. The text is worded from the jump word alone and is read only after a still jump (no second target walk).

/// STRIAJUMPREFUSE (SR9303): tick `t` as the message rows word it: `HH:MM:SS:FF`, or the tick when the time base is not
/// an integer fps.
pub fn jump_tc(tl: &Timeline, t: i64) -> alloc::string::String {
    use alloc::string::ToString;
    tl.fps().map_or_else(|| t.to_string(), |f| edl::timecode(t, f))
}

impl EditorState {
    /// STRIAJUMPREFUSE (SR9303): why the jump word `v` left the playhead where it is (read after a still jump); `None`
    /// for any other word.
    pub fn jump_refusal(&self, v: &str) -> Option<alloc::string::String> {
        if let Some(s) = self.marker_edge_refusal(v) { return Some(s); } let (j, forward) = jump_word(v)?; // STRIAMARKEREDGE (SR9354): a still edge word says why (file tail)
        let what = match j {
            Jump::Cut => "clip edge",
            Jump::Marker => "marker",
        };
        Some(self.jump_past_end(v).unwrap_or_else(|| alloc::format!("{}: no {} {} {}", v.trim(), what, if forward { "after" } else { "before" }, jump_tc(&self.timeline, self.playhead)))) // STRIAJUMPTCONE (SR9319): a forward marker jump past the end says so (file tail)
    }
}

#[cfg(test)]
mod striajumprefuse_tests {
    use super::*;
    use crate::Kind;

    fn state() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(a, 10, 35, 10)];
        EditorState::new(tl)
    }

    #[test]
    fn striajumprefuse_still_jumps_word_why() {
        let mut st = state();
        let tl0 = st.timeline.clone();
        assert_eq!(st.verb("cut-"), Some(Ok(())));
        assert_eq!(st.playhead, 0);
        assert_eq!(st.jump_refusal("cut-").as_deref(), Some("cut-: no clip edge before 00:00:00:00"));
        assert_eq!(st.jump_refusal(" marker+ ").as_deref(), Some("marker+: no marker after 00:00:00:00"));
        st.seek(35);
        assert_eq!(st.verb("cut+"), Some(Ok(())));
        assert_eq!(st.playhead, 35);
        assert_eq!(st.jump_refusal("cut+").as_deref(), Some("cut+: no clip edge after 00:00:01:10"));
        assert_eq!(st.jump_refusal("marker-").as_deref(), Some("marker-: no marker before 00:00:01:10"));
        for v in ["mark", "cut", "marker", "next"] {
            assert_eq!(st.jump_refusal(v), None, "{v}");
        }
        assert_eq!(st.timeline, tl0);
        assert!(!st.undo(), "a refusal is not an undo step");
    }

    #[test]
    fn striajumprefuse_non_integer_rate_words_the_tick() {
        let mut st = state();
        st.timeline.tb = crate::Timebase { num: 1001, den: 30000 };
        assert_eq!(st.timeline.fps(), None);
        st.seek(7);
        assert_eq!(st.jump_refusal("marker+").as_deref(), Some("marker+: no marker after 7"));
    }
}

// ---- STRIAJUMPTCONE (LEDGER SR9319): a forward marker jump with markers only past the end (named tail block) ----
// After a still forward marker jump (`EditorState::jump` false), any marker after the playhead lies past `timeline.end()`
// (the jump takes the first one at most `end`); `jump_refusal` then words `marker+: marker past the end at <tc>` (tc the
// first such marker) instead of `no marker after`, read from SR894's one target list `jump_targets` (no end predicate here).

impl EditorState {
    /// STRIAJUMPTCONE (SR9319): `marker+: marker past the end at <tc>` for a forward marker word with a marker after the
    /// playhead (read after a still jump, so it is past the end); `None` otherwise.
    fn jump_past_end(&self, v: &str) -> Option<alloc::string::String> {
        let (j, forward) = jump_word(v)?;
        if j != Jump::Marker || !forward {
            return None;
        }
        let x = self.jump_targets(j).into_iter().find(|&x| x > self.playhead)?;
        Some(alloc::format!("{}: marker past the end at {}", v.trim(), jump_tc(&self.timeline, x)))
    }
}

#[cfg(test)]
mod striajumptcone_tests {
    use super::*;
    use crate::Kind;
    use alloc::string::ToString;

    fn state() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(a, 10, 35, 10)];
        EditorState::new(tl)
    }

    #[test]
    fn striajumptcone_jump_tc_is_the_face_rule() {
        let mut st = state();
        for t in [0i64, 35, 1234] {
            let inline = st.timeline.fps().map_or_else(|| t.to_string(), |f| edl::timecode(t, f));
            assert_eq!(jump_tc(&st.timeline, t), inline, "{t}");
        }
        assert_eq!(jump_tc(&st.timeline, 35), "00:00:01:10");
        st.timeline.tb = crate::Timebase { num: 1001, den: 30000 };
        for t in [0i64, 35, 1234] {
            assert_eq!(jump_tc(&st.timeline, t), t.to_string(), "{t}");
        }
    }

    #[test]
    fn striajumptcone_marker_past_the_end_says_so() {
        let mut st = state();
        st.timeline = st.timeline.mark(50, "Late").unwrap();
        let tl0 = st.timeline.clone();
        assert_eq!(st.verb("marker+"), Some(Ok(())));
        assert_eq!(st.playhead, 0, "the only marker lies past the end (35)");
        assert_eq!(st.jump_refusal("marker+").as_deref(), Some("marker+: marker past the end at 00:00:02:00"));
        st.timeline = st.timeline.mark(20, "Mid").unwrap();
        assert_eq!(st.verb("marker+"), Some(Ok(())));
        assert_eq!(st.playhead, 20);
        assert_eq!(st.verb("marker+"), Some(Ok(())));
        assert_eq!(st.playhead, 20);
        assert_eq!(st.jump_refusal("marker+").as_deref(), Some("marker+: marker past the end at 00:00:02:00"));
        assert_eq!(st.verb("marker-"), Some(Ok(())));
        assert_eq!(st.playhead, 20);
        assert_eq!(st.jump_refusal("marker-").as_deref(), Some("marker-: no marker before 00:00:00:20"));
        st.seek(35);
        assert_eq!(st.verb("cut+"), Some(Ok(())));
        assert_eq!(st.jump_refusal("cut+").as_deref(), Some("cut+: no clip edge after 00:00:01:10"));
        st.timeline = tl0.clone();
        st.seek(0);
        st.timeline.tb = crate::Timebase { num: 1001, den: 30000 };
        assert_eq!(st.jump_refusal("marker+").as_deref(), Some("marker+: marker past the end at 50"));
        assert!(!st.undo(), "a refusal is not an undo step");
    }
}

// ---- STRIAMARKEREDGE (LEDGER SR9354): marker-first / marker-last seek the first / last marker (named tail block) ----
// View words (no commit: no undo step, the document is not dirtied), dispatched from SR894's `jump_verb`: the playhead to
// the first / last marker inside the programme, read from SR894's ONE target list `jump_targets(Jump::Marker)` with the
// same skip `jump` applies (a marker past `timeline.end()` is not a target), through `seek`. `jump_refusal` words a still
// edge word here: `<word>: <name> at <tc>` (the playhead is already on it), `<word>: no marker on the timeline`, or
// `<word>: marker past the end at <tc>` (every marker past the end: the first for -first, the last for -last).

/// STRIAMARKEREDGE (SR9354): `marker-first` (false) / `marker-last` (true), trimmed; `None` for any other word.
pub fn marker_edge_word(v: &str) -> Option<bool> {
    match v.trim() {
        "marker-first" => Some(false),
        "marker-last" => Some(true),
        _ => None,
    }
}

impl EditorState {
    /// STRIAMARKEREDGE (SR9354): the first (`last` false) or last marker tick at most `timeline.end()`; `None` when there
    /// is none.
    pub fn marker_edge_target(&self, last: bool) -> Option<i64> {
        let end = self.timeline.end().max(0);
        let mut t = self.jump_targets(Jump::Marker).into_iter().filter(|&x| x <= end);
        if last { t.last() } else { t.next() }
    }
    /// STRIAMARKEREDGE (SR9354): the playhead to [`EditorState::marker_edge_target`] through `seek`; false when there is
    /// none (the playhead stays).
    pub fn marker_edge(&mut self, last: bool) -> bool {
        match self.marker_edge_target(last) {
            Some(x) => {
                self.seek(x);
                true
            }
            None => false,
        }
    }
    /// STRIAMARKEREDGE (SR9354): why the edge word `v` left the playhead where it is (read after a still edge word);
    /// `None` for any other word.
    fn marker_edge_refusal(&self, v: &str) -> Option<alloc::string::String> {
        let last = marker_edge_word(v)?;
        if let Some(x) = self.marker_edge_target(last) {
            let name = self.timeline.marker_at(x).map(|m| m.name.clone()).unwrap_or_default();
            return Some(alloc::format!("{}: {} at {}", v.trim(), name, jump_tc(&self.timeline, x)));
        }
        let t = self.jump_targets(Jump::Marker);
        let past = if last { t.last() } else { t.first() };
        Some(match past {
            Some(&x) => alloc::format!("{}: marker past the end at {}", v.trim(), jump_tc(&self.timeline, x)),
            None => alloc::format!("{}: no marker on the timeline", v.trim()),
        })
    }
}

#[cfg(test)]
mod striamarkeredge_tests {
    use super::*;
    use crate::Kind;

    /// Edges 0..35 on one video track.
    fn state() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(a, 10, 35, 10)];
        EditorState::new(tl)
    }

    #[test]
    fn striamarkeredge_words_seek_the_first_and_last_marker() {
        let mut st = state();
        st.timeline = st.timeline.mark(12, "A").unwrap().mark(20, "B").unwrap().mark(50, "Late").unwrap();
        let tl0 = st.timeline.clone();
        assert_eq!(marker_edge_word(" marker-first "), Some(false));
        assert_eq!(marker_edge_word("marker-last"), Some(true));
        assert_eq!(marker_edge_word("marker+"), None);
        assert_eq!(jump_word("marker-first"), None, "SR894's jump words stay four");
        assert!(marker_word("marker-first").is_none() && marker_style_word("marker-last").is_none(), "no other word parser takes them");
        st.seek(30);
        assert_eq!(st.verb("marker-first"), Some(Ok(())));
        assert_eq!(st.playhead, 12);
        assert_eq!(st.verb("marker-last"), Some(Ok(())));
        assert_eq!(st.playhead, 20, "Late at 50 lies past the end (35)");
        assert_eq!(st.jump_refusal("marker-last").as_deref(), Some("marker-last: B at 00:00:00:20"));
        assert_eq!(st.timeline, tl0);
        assert!(!st.undo(), "a seek word is not an undo step");
    }

    #[test]
    fn striamarkeredge_refusals_word_why() {
        let mut st = state();
        st.seek(5);
        assert_eq!(st.verb("marker-first"), Some(Ok(())));
        assert_eq!(st.playhead, 5);
        assert_eq!(st.jump_refusal("marker-first").as_deref(), Some("marker-first: no marker on the timeline"));
        assert_eq!(st.jump_refusal("marker-last").as_deref(), Some("marker-last: no marker on the timeline"));
        st.timeline = st.timeline.mark(40, "X").unwrap().mark(50, "Y").unwrap();
        assert!(!st.marker_edge(false));
        assert_eq!(st.playhead, 5);
        assert_eq!(st.jump_refusal("marker-first").as_deref(), Some("marker-first: marker past the end at 00:00:01:15"));
        assert_eq!(st.jump_refusal("marker-last").as_deref(), Some("marker-last: marker past the end at 00:00:02:00"));
        assert_eq!(st.jump_refusal("marker+").as_deref(), Some("marker+: marker past the end at 00:00:01:15"), "SR9319 unchanged");
    }
}

// ---- STRIAMARKERCLIPS (LEDGER SR9396): marker-clips drops a marker at every clip start (named tail block) ----
// `marker-clips` drops a marker at the start of every clip on the target track (the primary selection's track; with no
// selection the highest video track, the last video index, as schedule.rs `top` reads them) that has no marker on that
// tick yet. Each goes through THE mark op (`Timeline::mark`) with THE naming rule (`Timeline::marker_name`), on ONE
// working value, then ONE `commit` (one undo step, dirty). Refused by name: no target track `EditError::NoTrack`; no clip
// on the track, or every start already marked, `EditError::Marker` with no commit.

/// STRIAMARKERCLIPS (SR9396): `marker-clips` (trimmed).
pub fn marker_clips_word(v: &str) -> bool {
    v.trim() == "marker-clips"
}

impl EditorState {
    /// STRIAMARKERCLIPS (SR9396): the track `marker-clips` marks: the primary selection's track, else the highest video
    /// track; `None` when there is neither.
    pub fn marker_clips_track(&self) -> Option<usize> {
        self.selection.map(|(t, _)| t).or_else(|| self.timeline.tracks.iter().rposition(|t| t.kind == crate::Kind::Video))
    }
    /// STRIAMARKERCLIPS (SR9396): a marker at every unmarked clip start on [`Self::marker_clips_track`]: ONE commit, the
    /// count added. Refused: no track (`NoTrack`); nothing to add (`Marker`), with no commit.
    pub fn marker_clips(&mut self) -> Result<usize, EditError> {
        let track = self.marker_clips_track().ok_or(EditError::NoTrack)?;
        let starts: Vec<i64> = self.timeline.tracks.get(track).ok_or(EditError::NoTrack)?.clips.iter().map(|c| c.at).collect();
        self.mark_starts(&starts) // STRIAMARKERSELECTION (SR9418): the one mark loop, lifted (file tail)
    }
    /// STRIAMARKERCLIPS (SR9396): the word of [`EditorState::verb`]; `None` for any other word.
    fn marker_clips_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        if !marker_clips_word(v) {
            return None;
        }
        Some(self.marker_clips().map(|_| ()))
    }
}

#[cfg(test)]
mod striamarkerclips_tests {
    use super::*;
    use crate::{Clip, Kind, Timeline};

    fn st() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 5, 0)];
        tl.tracks[1].clips = alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(a, 10, 20, 10), Clip::new(a, 20, 30, 25)];
        EditorState::new(tl)
    }

    /// STRIAMARKERCLIPS M3: no selection marks the highest video track's starts through the one naming rule, one undo
    /// step; again refuses with no commit; undo takes all three away.
    #[test]
    fn striamarkerclips_marks_highest_video_track_once() {
        let mut s = st();
        assert_eq!(s.marker_clips_track(), Some(1));
        s.timeline = s.timeline.mark(10, "Keep").unwrap();
        assert_eq!(s.verb("marker-clips"), Some(Ok(())));
        let got: Vec<(i64, &str)> = s.timeline.markers.iter().map(|m| (m.at, m.name.as_str())).collect();
        assert_eq!(got, alloc::vec![(0, "M1"), (10, "Keep"), (25, "M2")]);
        assert_eq!(s.undo_depth(), 1);
        assert_eq!(s.verb("marker-clips"), Some(Err(EditError::Marker)));
        assert_eq!(s.undo_depth(), 1, "a refusal commits nothing");
        s.undo();
        assert_eq!(s.timeline.markers.len(), 1);
    }

    /// STRIAMARKERCLIPS M3: the selection's track wins; an empty track and no track refuse by name.
    #[test]
    fn striamarkerclips_selection_track_and_refusals() {
        let mut s = st();
        s.select(0, 0).unwrap();
        assert_eq!(s.marker_clips(), Ok(1));
        s.deselect();
        s.timeline.tracks[1].clips.clear();
        assert_eq!(s.marker_clips(), Err(EditError::Marker));
        let mut e = EditorState::new(Timeline::new(25));
        assert_eq!(e.marker_clips(), Err(EditError::NoTrack));
        assert!(!marker_clips_word("marker-clip") && marker_clips_word(" marker-clips "));
    }
}

// ---- STRIAMARKERSELECTION (LEDGER SR9418): marker-selection marks every selected clip start (named tail block) ----
// `marker-selection` drops a marker at the start of every SELECTED clip (every pick of the set, all tracks) that has no
// marker on that tick yet, through THE one mark loop `EditorState::mark_starts` (lifted unchanged from SR9396's
// `marker_clips`, which now calls it): THE mark op `Timeline::mark`, THE naming rule `Timeline::marker_name`, ONE working
// value, ONE `commit`. Refused by name: nothing selected `EditError::NoClip`; every selected start marked `EditError::Marker`;
// neither commits.

/// STRIAMARKERSELECTION (SR9418): `marker-selection` (trimmed).
pub fn marker_selection_word(v: &str) -> bool {
    v.trim() == "marker-selection"
}

impl EditorState {
    /// STRIAMARKERSELECTION (SR9418): THE mark loop (lifted from SR9396's `marker_clips`): a marker (THE `M<n>` name) at
    /// every tick of `starts` with none yet, on ONE working value, then ONE commit; the count added. Nothing to add
    /// refuses `Marker` with no commit.
    pub fn mark_starts(&mut self, starts: &[i64]) -> Result<usize, EditError> {
        let mut tl = self.timeline.clone();
        let mut n = 0usize;
        for &at in starts {
            if tl.marker_at(at).is_some() {
                continue;
            }
            let name = tl.marker_name();
            tl = tl.mark(at, &name)?;
            n += 1;
        }
        if n == 0 {
            return Err(EditError::Marker);
        }
        self.commit(tl);
        Ok(n)
    }
    /// STRIAMARKERSELECTION (SR9418): the start tick of every selected clip (picks that no longer resolve skipped),
    /// ascending and deduped.
    pub fn marker_selection_starts(&self) -> Vec<i64> {
        let mut v: Vec<i64> = self.selected_clips().map(|c| c.at).collect();
        v.sort_unstable();
        v.dedup();
        v
    }
    /// STRIAMARKERSELECTION (SR9418): a marker at every unmarked selected clip start through [`Self::mark_starts`].
    /// Refused: nothing selected (`NoClip`); nothing to add (`Marker`); no commit either way.
    pub fn marker_selection(&mut self) -> Result<usize, EditError> {
        let starts = self.marker_selection_starts();
        if starts.is_empty() {
            return Err(EditError::NoClip);
        }
        self.mark_starts(&starts)
    }
    /// STRIAMARKERSELECTION (SR9418): the word of [`EditorState::verb`]; `None` for any other word.
    fn marker_selection_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        if !marker_selection_word(v) {
            return None;
        }
        Some(self.marker_selection().map(|_| ()))
    }
}

#[cfg(test)]
mod striamarkerselection_tests {
    use super::*;
    use crate::{Clip, Kind, Timeline};

    fn st() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 5, 0), Clip::new(a, 0, 5, 30)];
        tl.tracks[1].clips = alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(a, 10, 20, 10), Clip::new(a, 20, 30, 25)];
        tl.tracks[2].clips = alloc::vec![Clip::new(a, 0, 10, 40)];
        EditorState::new(tl)
    }

    /// STRIAMARKERSELECTION M3: the set spans three tracks with a shared tick (0) and one start already marked (10):
    /// the other distinct starts get ascending `M<n>` names in one undo step; again refuses with no commit; undo
    /// takes them all away.
    #[test]
    fn striamarkerselection_marks_set_across_tracks_once() {
        let mut s = st();
        s.select_many(&[(0, 0), (1, 0), (1, 1), (0, 1), (2, 0)], false);
        assert_eq!(s.marker_selection_starts(), alloc::vec![0, 10, 30, 40]);
        s.timeline = s.timeline.mark(10, "Keep").unwrap();
        assert_eq!(s.verb("marker-selection"), Some(Ok(())));
        let got: Vec<(i64, &str)> = s.timeline.markers.iter().map(|m| (m.at, m.name.as_str())).collect();
        assert_eq!(got, alloc::vec![(0, "M1"), (10, "Keep"), (30, "M2"), (40, "M3")]);
        assert_eq!(s.undo_depth(), 1);
        assert_eq!(s.verb("marker-selection"), Some(Err(EditError::Marker)));
        assert_eq!(s.undo_depth(), 1, "a refusal commits nothing");
        s.undo();
        assert_eq!(s.timeline.markers.len(), 1);
    }

    /// STRIAMARKERSELECTION M3: nothing selected refuses `NoClip` with no commit; one pick marks one; the word trims;
    /// SR9396's `marker_clips` still marks through the lifted loop.
    #[test]
    fn striamarkerselection_refusals_and_word() {
        let mut s = st();
        assert_eq!(s.marker_selection(), Err(EditError::NoClip));
        assert_eq!(s.undo_depth(), 0);
        s.select(1, 2).unwrap();
        assert_eq!(s.marker_selection(), Ok(1));
        assert_eq!(s.timeline.marker_at(25).map(|m| m.name.as_str()), Some("M1"));
        assert_eq!(s.marker_clips(), Ok(2), "marker-clips marks the rest of the selection's track through mark_starts");
        assert_eq!(s.undo_depth(), 2);
        assert!(!marker_selection_word("marker-select") && marker_selection_word(" marker-selection "));
    }
}

// ---- STRIAMARKERMARKS (LEDGER SR9458): marker-at-marks drops a marker at the in / out marks (named tail block) ----
// `marker-at-marks` drops a marker at the export in mark and at the export out mark (`Timeline::marks`) where none stands
// yet, through THE one mark loop `EditorState::mark_starts` (SR9418): THE mark op, THE naming rule, ONE working value,
// ONE `commit`. An unset mark is skipped when the other is set. Refused by name: neither mark set `EditError::Marks`
// (`mark_starts` never yields it, so the face words it true); every set mark already marked `EditError::Marker`; neither
// commits. Not to be confused with fold2's SR9052 `marker marks` (the export marks FROM a marker).

/// STRIAMARKERMARKS (SR9458): `marker-at-marks` (trimmed).
pub fn marker_at_marks_word(v: &str) -> bool {
    v.trim() == "marker-at-marks"
}

impl EditorState {
    /// STRIAMARKERMARKS (SR9458): a marker at each set export mark with none yet through [`Self::mark_starts`]; the
    /// count added. Refused: neither mark set (`Marks`); nothing to add (`Marker`); no commit either way.
    pub fn marker_at_marks(&mut self) -> Result<usize, EditError> {
        let (a, b) = self.timeline.marks;
        let starts: Vec<i64> = [a, b].into_iter().flatten().collect();
        if starts.is_empty() {
            return Err(EditError::Marks);
        }
        self.mark_starts(&starts)
    }
    /// STRIAMARKERMARKS (SR9458): the word of [`EditorState::verb`]; `None` for any other word.
    fn marker_at_marks_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        if !marker_at_marks_word(v) {
            return None;
        }
        Some(self.marker_at_marks().map(|_| ()))
    }
}

#[cfg(test)]
mod striamarkermarks_tests {
    use super::*;
    use crate::{Clip, Kind, Timeline};

    fn st() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 40, 0)];
        EditorState::new(tl)
    }

    /// STRIAMARKERMARKS M3: both marks set: `M1` at in, `M2` at out, one undo step; again refuses with no commit; undo
    /// takes both away.
    #[test]
    fn striamarkermarks_marks_in_and_out_once() {
        let mut s = st();
        s.set_marks((Some(5), Some(20))).unwrap();
        let d = s.undo_depth();
        assert_eq!(s.verb("marker-at-marks"), Some(Ok(())));
        let got: Vec<(i64, &str)> = s.timeline.markers.iter().map(|m| (m.at, m.name.as_str())).collect();
        assert_eq!(got, alloc::vec![(5, "M1"), (20, "M2")]);
        assert_eq!(s.undo_depth(), d + 1);
        assert_eq!(s.verb("marker-at-marks"), Some(Err(EditError::Marker)));
        assert_eq!(s.undo_depth(), d + 1, "a refusal commits nothing");
        s.undo();
        assert!(s.timeline.markers.is_empty());
    }

    /// STRIAMARKERMARKS M3: neither mark set refuses `Marks` with no commit; one mark marks one; a mark already marked
    /// is skipped; the word trims and `marker marks` is not it.
    #[test]
    fn striamarkermarks_one_mark_and_refusals() {
        let mut s = st();
        assert_eq!(s.marker_at_marks(), Err(EditError::Marks));
        assert_eq!(s.undo_depth(), 0);
        s.set_marks((None, Some(20))).unwrap();
        assert_eq!(s.marker_at_marks(), Ok(1));
        assert_eq!(s.timeline.marker_at(20).map(|m| m.name.as_str()), Some("M1"));
        s.set_marks((Some(5), Some(20))).unwrap();
        assert_eq!(s.marker_at_marks(), Ok(1), "the out mark already has its marker");
        assert_eq!(s.timeline.marker_at(5).map(|m| m.name.as_str()), Some("M2"));
        assert_eq!(s.undo_depth(), 4);
        assert!(!marker_at_marks_word("marker marks") && !marker_at_marks_word("marker-marks") && marker_at_marks_word(" marker-at-marks "));
    }
}

// ---- STRIAMARKERSNAP (LEDGER SR9477): marker-snap moves markers onto the nearest clip edge (named tail block) ----
// `marker-snap` moves every marker within one second (inclusive; `Timeline::fps`, 25 ticks when the rate is not an
// integer, as the ruler and the face's clock read it) of a clip edge (THE edge walk `jump_targets(Jump::Cut)`, every
// clip's at / end on any track) onto the nearest edge (a tie: the earlier, as `view::snap_to`). The cut has no marker move
// op, so each move is THE delete op `Timeline::unmark` then THE mark op `Timeline::mark` (keeping the name), the style
// put back through `colour_marker` / `range_marker` when it is not the default; all on ONE working value, ONE `commit`.
// A marker on an edge stays; an edge already holding a marker (one on it, or an earlier one that landed) leaves the
// later marker where it is. Nothing moved (no marker, or none can move) refuses `EditError::Marker` with no commit.

/// STRIAMARKERSNAP (SR9477): `marker-snap` (trimmed).
pub fn marker_snap_word(v: &str) -> bool {
    v.trim() == "marker-snap"
}

impl EditorState {
    /// STRIAMARKERSNAP (SR9477): every marker within one second of a clip edge onto the nearest free one: ONE commit,
    /// the count moved. Refused: nothing to move (`Marker`), with no commit.
    pub fn marker_snap(&mut self) -> Result<usize, EditError> {
        let edges = self.jump_targets(Jump::Cut);
        let reach = i64::from(self.timeline.fps().unwrap_or(25).max(1));
        let mut tl = self.timeline.clone();
        let mut n = 0usize;
        for m in &self.timeline.markers {
            let Some(to) = edges.iter().copied().filter(|&e| (e - m.at).abs() <= reach).min_by_key(|&e| (e - m.at).abs()) else {
                continue;
            };
            if to == m.at || tl.marker_at(to).is_some() {
                continue;
            }
            tl = tl.unmark(m.at).ok_or(EditError::Marker)?.mark(to, &m.name)?;
            if m.colour != 0 {
                tl = tl.colour_marker(to, m.colour).ok_or(EditError::Marker)?;
            }
            if m.len != 0 {
                tl = tl.range_marker(to, m.len).ok_or(EditError::Marker)?;
            }
            n += 1;
        }
        if n == 0 {
            return Err(EditError::Marker);
        }
        self.commit(tl);
        Ok(n)
    }
    /// STRIAMARKERSNAP (SR9477): the word of [`EditorState::verb`]; `None` for any other word.
    fn marker_snap_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        if !marker_snap_word(v) {
            return None;
        }
        Some(self.marker_snap().map(|_| ()))
    }
}

#[cfg(test)]
mod striamarkersnap_tests {
    use super::*;
    use crate::{Clip, Kind, Timeline};

    fn st() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 100);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 40, 0)];
        tl.tracks[1].clips = alloc::vec![Clip::new(a, 0, 10, 50)];
        EditorState::new(tl)
    }

    fn ticks(s: &EditorState) -> Vec<i64> {
        s.timeline.markers.iter().map(|m| m.at).collect()
    }

    /// STRIAMARKERSNAP M3: edges 0 / 40 / 50 / 60 at 25 fps: A@4 (red, 3 long) lands on 0 keeping name and style, B@40
    /// stays, C@57 lands on 60, D@100 (40 ticks off) stays; one undo step; again refuses with no commit; undo restores.
    #[test]
    fn striamarkersnap_moves_within_a_second_keeping_style() {
        let mut s = st();
        s.timeline = s.timeline.mark(4, "A").unwrap().colour_marker(4, 1).unwrap().range_marker(4, 3).unwrap();
        s.timeline = s.timeline.mark(40, "B").unwrap().mark(57, "C").unwrap().mark(100, "D").unwrap();
        let tl0 = s.timeline.clone();
        assert_eq!(s.verb("marker-snap"), Some(Ok(())));
        assert_eq!(ticks(&s), alloc::vec![0, 40, 60, 100]);
        let a = s.timeline.marker_at(0).expect("A on 0");
        assert_eq!((a.name.as_str(), a.colour, a.len), ("A", 1, 3));
        assert_eq!(s.timeline.marker_at(60).map(|m| m.name.as_str()), Some("C"));
        assert_eq!(s.timeline.validate(), Ok(()));
        assert_eq!(s.undo_depth(), 1);
        assert_eq!(s.verb("marker-snap"), Some(Err(EditError::Marker)));
        assert_eq!(s.undo_depth(), 1, "a refusal commits nothing");
        s.undo();
        assert_eq!(s.timeline, tl0);
    }

    /// STRIAMARKERSNAP M3: 36 and 44 both reach 40: the earlier wins, the later stays; 45 between 40 and 50 takes the
    /// earlier edge; no marker refuses; a non-integer rate reaches 25 ticks (65 lands on 40, 66 alone does not).
    #[test]
    fn striamarkersnap_collision_tie_and_refusals() {
        let mut s = st();
        assert_eq!(s.marker_snap(), Err(EditError::Marker));
        assert_eq!(s.undo_depth(), 0);
        s.timeline = s.timeline.mark(36, "E").unwrap().mark(44, "L").unwrap();
        assert_eq!(s.marker_snap(), Ok(1));
        assert_eq!(ticks(&s), alloc::vec![40, 44]);
        assert_eq!(s.timeline.marker_at(40).map(|m| m.name.as_str()), Some("E"));
        let mut t = st();
        t.timeline = t.timeline.mark(45, "T").unwrap();
        assert_eq!(t.marker_snap(), Ok(1));
        assert_eq!(ticks(&t), alloc::vec![40]);
        let mut r = st();
        r.timeline.tracks[1].clips.clear();
        r.timeline.tb = crate::Timebase { num: 1001, den: 30000 };
        r.timeline = r.timeline.mark(66, "F").unwrap();
        assert_eq!(r.marker_snap(), Err(EditError::Marker), "26 ticks off");
        r.timeline = r.timeline.mark(65, "N").unwrap();
        assert_eq!(r.marker_snap(), Ok(1));
        assert_eq!(ticks(&r), alloc::vec![40, 66]);
        assert!(!marker_snap_word("marker snap") && marker_snap_word(" marker-snap "));
    }
}

// ---- STRIAPLAYHEADSNAP (LEDGER SR9500): playhead-snap seeks the nearest clip edge or marker (named tail block) ----
// A view word (no commit: no undo step, the document is not dirtied, the selection untouched): `playhead-snap` moves the
// playhead to the NEAREST target of SR894's two jump lists merged (`jump_targets(Jump::Cut)`, every clip edge, and
// `jump_targets(Jump::Marker)`, the markers; a marker past `timeline.end()` is skipped as `jump` skips it), a tie the
// earlier, through `seek`. The jump words step in one direction from one list; this picks by distance from both. A still
// playhead is worded by the face from `playhead_snap_target`'s Err: already on a target, or no target at all.

/// STRIAPLAYHEADSNAP (SR9500): `playhead-snap` (trimmed); STRIAPLAYHEADSNAPKIND (SR9516): its optional kind, `edge` (the
/// clip edges, `Snap::Edge`) or `marker` (`Snap::Marker`), STRIAPLAYHEADSNAPMARKS (SR9542) `marks` (`Snap::Marks`), bare `Ok(None)` (every list); any other argument `Err(<it>)`. STRIAPLAYHEADSNAPWAY (SR9579): the pair (kind, way), the way `earlier` (`Less`) / `later` (`Greater`) in either order; a second kind / way or an unknown word `Err(<the whole argument>)`.
/// `None` for any other word.
pub fn playhead_snap_word(v: &str) -> Option<Result<(Option<Snap>, Option<core::cmp::Ordering>), &str>> {
    playhead_snap_parts(v).map(|r| r.map(|(kind, way, _, _)| (kind, way))) // STRIAPLAYHEADSNAPSKIP (SR9658): the count dropped too; STRIAPLAYHEADSNAPINFO (SR9599): the parser is `playhead_snap_parts`, the triple with the where flag (file tail)
}

impl EditorState {
    /// STRIAPLAYHEADSNAP (SR9500): the clip edge or marker (at most `timeline.end()`) nearest the playhead, a tie the
    /// earlier. Err: `already on an edge or a marker`, or `no clip edge or marker to snap to`. STRIAPLAYHEADSNAPKIND
    /// (SR9516): `kind` `Some(j)` takes only the one list `jump_targets(j)`, its refusals named by it (`already on an
    /// edge` / `no clip edge to snap to`, `already on a marker` / `no marker to snap to`); `None` every list. STRIAPLAYHEADSNAPMARKS (SR9542): the kind is [`Snap`], the list `playhead_snap_list`, the texts `playhead_snap_texts` (file tail).
    pub fn playhead_snap_target(&self, kind: Option<Snap>) -> Result<i64, &'static str> {
        self.playhead_snap_toward(kind, None) // STRIAPLAYHEADSNAPWAY (SR9579): the one body takes the way (file tail)
    }
    /// STRIAPLAYHEADSNAP (SR9500): the word of [`EditorState::verb`] (always `Ok`: a view word; the playhead stays when
    /// there is no target, or the argument is no kind: the face words it); `None` for any other word.
    fn playhead_snap_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let Some(Ok((kind, way, info, n, end))) = playhead_snap_ends_parts(v) else { return if playhead_snap_ends_parts(v).is_some() { Some(Ok(())) } else { None } }; // STRIAPLAYHEADSNAPENDS (SR9688): the five parts, the end last (file tail); STRIAPLAYHEADSNAPINFO (SR9599): the triple (file tail)
        if let (Ok(x), None) = (self.playhead_snap_ends_go(kind, way, n, end), info) { // STRIAPLAYHEADSNAPENDS (SR9688): an end goes to the first / last target (file tail); STRIAPLAYHEADSNAPSKIP (SR9658): the tick is `playhead_snap_go`, the n-th with a count (file tail); STRIAPLAYHEADSNAPINFO (SR9599): `where` names the target, no seek; STRIAPLAYHEADSNAPCOUNT (SR9624): neither look seeks
            self.seek(x);
        }
        Some(Ok(()))
    }
}

#[cfg(test)]
mod striaplayheadsnap_tests {
    use super::*;
    use crate::{Clip, Kind, Timeline};

    /// STRIAPLAYHEADSNAP M3: edges 0 / 10 / 35, marker 22, marker 50 past the end (35): 4 -> 0, 16 -> 10 (a tie with 22:
    /// the earlier), 20 -> 22, 34 -> 35 (not 50); on 10 or 22 refuses; an empty timeline refuses; no commit, the
    /// selection kept.
    #[test]
    fn striaplayheadsnap_nearest_tie_earlier_and_refusals() {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(a, 10, 35, 10)];
        let tl = tl.mark(22, "M").unwrap().mark(50, "Late").unwrap();
        let mut s = EditorState::new(tl);
        s.select(0, 1).unwrap();
        let tl0 = s.timeline.clone();
        for (from, to) in [(4i64, 0i64), (16, 10), (20, 22), (34, 35)] {
            s.seek(from);
            assert_eq!(s.playhead_snap_target(None), Ok(to), "{from}");
            assert_eq!(s.verb("playhead-snap"), Some(Ok(())));
            assert_eq!(s.playhead, to, "{from}");
        }
        for on in [10i64, 22] {
            s.seek(on);
            assert_eq!(s.playhead_snap_target(None), Err("already on an edge, a marker or a mark"));
            assert_eq!(s.verb(" playhead-snap "), Some(Ok(())));
            assert_eq!(s.playhead, on);
        }
        assert_eq!(s.timeline, tl0);
        assert_eq!(s.selection, Some((0, 1)));
        assert_eq!(s.undo_depth(), 0, "a view word is no undo step");
        let mut e = EditorState::new(Timeline::new(25));
        assert_eq!(e.playhead_snap_target(None), Err("no clip edge, marker or mark to snap to"));
        assert_eq!(e.verb("playhead-snap"), Some(Ok(())));
        assert_eq!(e.playhead, 0);
        assert!(playhead_snap_word("playhead snap").is_none() && playhead_snap_word(" playhead-snap ") == Some(Ok((None, None))));
    }
}

// ---- STRIAPLAYHEADSNAPKIND (LEDGER SR9516): playhead-snap edge / marker snaps to one list (named tail block) ----

#[cfg(test)]
mod striaplayheadsnapkind_tests {
    use super::*;
    use crate::{Clip, Kind, Timeline};

    /// STRIAPLAYHEADSNAPKIND M3: the parent's fixture (edges 0 / 10 / 35, marker 22, marker 50 past the end): each kind
    /// picks from its one list and words its refusals by kind; the bare word keeps both; a bad argument moves nothing.
    #[test]
    fn striaplayheadsnapkind_kind_filters_and_refusals() {
        let (e, m) = (Some(Snap::Edge), Some(Snap::Marker));
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(a, 10, 35, 10)];
        let bare = tl.clone();
        let tl = tl.mark(22, "M").unwrap().mark(50, "Late").unwrap();
        let mut s = EditorState::new(tl);
        s.select(0, 1).unwrap();
        let tl0 = s.timeline.clone();
        s.seek(16);
        assert_eq!((s.playhead_snap_target(e), s.playhead_snap_target(m)), (Ok(10), Ok(22)));
        s.seek(20);
        assert_eq!((s.playhead_snap_target(e), s.playhead_snap_target(None)), (Ok(10), Ok(22)));
        assert_eq!(s.verb("playhead-snap edge"), Some(Ok(())));
        assert_eq!(s.playhead, 10);
        assert_eq!(s.playhead_snap_target(e), Err("already on an edge"));
        assert_eq!(s.playhead_snap_target(m), Ok(22), "not the marker past the end");
        assert_eq!(s.verb(" playhead-snap  marker "), Some(Ok(())));
        assert_eq!(s.playhead, 22);
        assert_eq!(s.playhead_snap_target(m), Err("already on a marker"));
        assert_eq!(s.playhead_snap_target(e), Ok(10));
        assert_eq!(s.verb("playhead-snap sideways"), Some(Ok(())));
        assert_eq!(s.playhead, 22, "a bad argument moves nothing");
        assert_eq!(s.timeline, tl0);
        assert_eq!(s.selection, Some((0, 1)));
        assert_eq!(s.undo_depth(), 0, "a view word is no undo step");
        let empty = EditorState::new(Timeline::new(25));
        assert_eq!(empty.playhead_snap_target(e), Err("no clip edge to snap to"));
        assert_eq!(empty.playhead_snap_target(m), Err("no marker to snap to"));
        assert_eq!(empty.playhead_snap_target(None), Err("no clip edge, marker or mark to snap to"));
        let mut clips = EditorState::new(bare);
        clips.seek(4);
        assert_eq!(clips.playhead_snap_target(m), Err("no marker to snap to"));
        assert_eq!(clips.playhead_snap_target(e), Ok(0));
        assert_eq!(playhead_snap_word("playhead-snap"), Some(Ok((None, None))));
        assert_eq!(playhead_snap_word("playhead-snap edge"), Some(Ok((e, None))));
        assert_eq!(playhead_snap_word("playhead-snap marker"), Some(Ok((m, None))));
        assert_eq!(playhead_snap_word("playhead-snap sideways"), Some(Err("sideways")));
        assert_eq!(playhead_snap_word("playhead-snapper edge"), None);
    }
}

// ---- STRIAPLAYHEADSNAPMARKS (LEDGER SR9542): playhead-snap marks snaps to the in / out marks (named tail block) ----
// `playhead-snap marks` moves the playhead to the nearer of the export in / out marks (`Timeline::marks`) through the
// parent's ONE target fn `playhead_snap_target` (its past-end filter and its tie-the-earlier key: `set_marks` keeps in
// before out, so a tie takes the in mark). `Jump` stays the jump words' enum; the snap kinds are [`Snap`]. The bare word
// now counts the set marks among its targets too (`already on an edge, a marker or a mark`, `no clip edge, marker or
// mark to snap to`). The marks kind refuses `already on a mark`, `no in or out mark is set` (neither set) or `no in or out
// mark within the timeline` (a mark set, every set one past `timeline.end()`).

/// STRIAPLAYHEADSNAPMARKS (SR9542): what `playhead-snap` snaps to: the clip edges, the markers, or the in / out marks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Snap {
    /// Every clip edge (`jump_targets(Jump::Cut)`).
    Edge,
    /// The named markers (`jump_targets(Jump::Marker)`).
    Marker,
    /// The export in / out marks that are set (`Timeline::marks`).
    Marks,
    /// STRIAPLAYHEADSNAPSEL (SR9560): the start and end of every selected clip (`EditorState::selected_clips`).
    Selection,
}

impl EditorState {
    /// STRIAPLAYHEADSNAPMARKS (SR9542): the ticks `playhead-snap` may land on for `kind` (unfiltered; the target fn drops
    /// those past the end): one list, or every list for `None`.
    pub fn playhead_snap_list(&self, kind: Option<Snap>) -> Vec<i64> {
        let (a, b) = self.timeline.marks;
        let marks = [a, b].into_iter().flatten();
        match kind {
            Some(Snap::Edge) => self.jump_targets(Jump::Cut),
            Some(Snap::Marker) => self.jump_targets(Jump::Marker),
            Some(Snap::Marks) => marks.collect(),
            Some(Snap::Selection) => self.selected_clips().flat_map(|c| [c.at, c.end()]).collect(),
            None => self.jump_targets(Jump::Cut).into_iter().chain(self.jump_targets(Jump::Marker)).chain(marks).collect(),
        }
    }
    /// STRIAPLAYHEADSNAPMARKS (SR9542): `kind`'s refusals `(already on one, none to snap to)`; the marks kind tells
    /// neither mark set from set marks all past the end.
    fn playhead_snap_texts(&self, kind: Option<Snap>, way: Option<core::cmp::Ordering>) -> (&'static str, &'static str) {
        let (on, none) = match kind {
            None => ("already on an edge, a marker or a mark", "no clip edge, marker or mark to snap to"),
            Some(Snap::Edge) => ("already on an edge", "no clip edge to snap to"),
            Some(Snap::Marker) => ("already on a marker", "no marker to snap to"),
            Some(Snap::Selection) => ("already on a selected clip's edge", "no clip is selected"),
            Some(Snap::Marks) if self.timeline.marks == (None, None) => ("already on a mark", "no in or out mark is set"),
            Some(Snap::Marks) => ("already on a mark", "no in or out mark within the timeline"),
        };
        (on, way.and_then(|w| self.playhead_snap_way_none(kind, w)).unwrap_or(none))
    }
}

#[cfg(test)]
mod striaplayheadsnapmarks_tests {
    use super::*;
    use crate::{Clip, Kind, Timeline};

    /// STRIAPLAYHEADSNAPMARKS M3: edges 0 / 10 / 35, marker 22, marks (14, 18): the marks kind takes the nearer mark, a
    /// tie the in mark; the bare word counts the marks; a mark past the end is skipped; the three marks refusals; a view
    /// word (no undo step, the timeline unchanged).
    #[test]
    fn striaplayheadsnapmarks_marks_kind_tie_end_and_refusals() {
        let k = Some(Snap::Marks);
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(a, 10, 35, 10)];
        let tl = tl.mark(22, "M").unwrap();
        let mut s = EditorState::new(tl.set_marks((Some(14), Some(18))).unwrap());
        let tl0 = s.timeline.clone();
        assert_eq!(s.playhead_snap_list(k), alloc::vec![14, 18]);
        s.seek(16);
        assert_eq!(s.playhead_snap_target(k), Ok(14), "a tie takes the in mark");
        assert_eq!(s.verb("playhead-snap marks"), Some(Ok(())));
        assert_eq!(s.playhead, 14);
        assert_eq!(s.playhead_snap_target(k), Err("already on a mark"));
        assert_eq!(s.playhead_snap_target(None), Err("already on an edge, a marker or a mark"));
        s.seek(13);
        assert_eq!(s.playhead_snap_target(None), Ok(14), "the bare word counts the marks");
        assert_eq!(s.verb(" playhead-snap "), Some(Ok(())));
        assert_eq!(s.playhead, 14);
        s.seek(17);
        assert_eq!(s.verb("playhead-snap  marks "), Some(Ok(())));
        assert_eq!(s.playhead, 18);
        assert_eq!(s.timeline, tl0);
        assert_eq!(s.undo_depth(), 0, "a view word is no undo step");
        let mut late = EditorState::new(tl.set_marks((Some(20), Some(40))).unwrap());
        late.seek(34);
        assert_eq!(late.playhead_snap_target(k), Ok(20), "not the out mark past the end");
        let past = EditorState::new(tl.set_marks((Some(40), None)).unwrap());
        assert_eq!(past.playhead_snap_target(k), Err("no in or out mark within the timeline"));
        let mut unset = EditorState::new(tl.clone());
        unset.seek(4);
        assert_eq!(unset.playhead_snap_target(k), Err("no in or out mark is set"));
        assert_eq!(unset.playhead_snap_target(None), Ok(0));
        assert_eq!(playhead_snap_word("playhead-snap marks"), Some(Ok((k, None))));
        assert_eq!(playhead_snap_word("playhead-snap mark"), Some(Err("mark")));
    }
}

// ---- STRIAPLAYHEADSNAPSEL (LEDGER SR9560): playhead-snap selection snaps to a selected clip's edge (named tail block) ----
// `playhead-snap selection` moves the playhead to the nearest start or end of a SELECTED clip (every pick of the set, all
// tracks) through the parent's ONE target fn `playhead_snap_target` (a tie takes the earlier, as the parent). A tick past
// the timeline's end cannot occur for a clip edge (`Timeline::end` is the latest clip end), so the past-end filter never
// drops one. The bare word does NOT add this list: a selected clip's edges are already clip edges. Refusals: `already on a
// selected clip's edge`, `no clip is selected`. The set's picks resolve through ONE fn, `selected_clips`, which
// STRIAMARKERSELECTION's `marker_selection_starts` now reads too.

impl EditorState {
    /// STRIAPLAYHEADSNAPSEL (SR9560): every selected clip (each pick of `set` that resolves), in set order.
    pub fn selected_clips(&self) -> impl Iterator<Item = Clip> + '_ {
        self.set.iter().filter_map(|&(t, i)| self.timeline.tracks.get(t).and_then(|tr| tr.clips.get(i)).copied())
    }
}

#[cfg(test)]
mod striaplayheadsnapsel_tests {
    use super::*;
    use crate::{Clip, Kind, Timeline};

    /// STRIAPLAYHEADSNAPSEL M3: edges 0 / 10 / 35, marker 22: the selection kind takes the nearest edge of a selected
    /// clip (the timeline's end itself kept), a tie the earlier; the bare word ignores the set; the two refusals; a
    /// view word (no undo step, the timeline unchanged).
    #[test]
    fn striaplayheadsnapsel_selection_kind_tie_and_refusals() {
        let k = Some(Snap::Selection);
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(a, 10, 35, 10)];
        let tl = tl.mark(22, "M").unwrap();
        let mut s = EditorState::new(tl.clone());
        assert_eq!(s.playhead_snap_target(k), Err("no clip is selected"));
        s.select(0, 1).unwrap();
        assert_eq!(s.playhead_snap_list(k), alloc::vec![10, 35]);
        s.seek(20);
        assert_eq!(s.verb("playhead-snap selection"), Some(Ok(())));
        assert_eq!(s.playhead, 10);
        assert_eq!(s.playhead_snap_target(k), Err("already on a selected clip's edge"));
        s.seek(30);
        assert_eq!(s.playhead_snap_target(k), Ok(35), "the timeline's end is a selected clip's end");
        s.seek(21);
        assert_eq!(s.playhead_snap_target(None), Ok(22), "the bare word ignores the set");
        s.select(0, 0).unwrap();
        s.select_add(0, 1).unwrap();
        s.seek(5);
        assert_eq!(s.playhead_snap_target(k), Ok(0), "a tie takes the earlier");
        assert_eq!(s.verb(" playhead-snap  selection "), Some(Ok(())));
        assert_eq!(s.playhead, 0);
        assert_eq!(s.timeline, tl);
        assert_eq!(s.undo_depth(), 0, "a view word is no undo step");
        assert_eq!(s.selected_clips().count(), 2);
        assert_eq!(playhead_snap_word("playhead-snap selection"), Some(Ok((k, None))));
        assert_eq!(playhead_snap_word("playhead-snap selected"), Some(Err("selected")));
    }
}

// ---- STRIAPLAYHEADSNAPWAY (LEDGER SR9579): playhead-snap earlier / later snaps to one side (named tail block) ----
// `playhead-snap earlier` / `later` (alone or with a kind, in either order) moves the playhead to the nearest target
// strictly BEFORE / AFTER it: the way is `Option<core::cmp::Ordering>` (`Less` earlier, `Greater` later; the word never
// yields `Equal`) and filters the kind's one list on one line in the ONE body `playhead_snap_toward`
// (`playhead_snap_target(kind)` is its no-way caller). With a way every candidate lies on one side of the playhead, so
// two distinct ticks never share a distance (no tie can arise), and a target AT the playhead is filtered out (no `already
// on` refusal). The refusals with a way say the side: `no <noun> before|after the playhead`; marks with neither set keep
// `no in or out mark is set` and an empty selection keeps `no clip is selected`. The no-way texts are byte-identical.

impl EditorState {
    /// STRIAPLAYHEADSNAPWAY (SR9579): THE snap body: the target of `kind`'s list (at most `timeline.end()`) nearest the
    /// playhead, a tie the earlier; `way` `Some(o)` keeps only the ticks `x` with `x.cmp(&playhead) == o`.
    pub fn playhead_snap_toward(&self, kind: Option<Snap>, way: Option<core::cmp::Ordering>) -> Result<i64, &'static str> {
        let ph = self.playhead; // STRIAPLAYHEADSNAPCOUNT (SR9624): the end test is `playhead_snap_within` (file tail)
        let t: Vec<i64> = self.playhead_snap_within(kind).into_iter().filter(|&x| way.map_or(true, |w| x.cmp(&ph) == w)).collect(); // STRIAPLAYHEADSNAPCOUNT (SR9624): THE past-the-end filter (file tail)
        let (on, none) = self.playhead_snap_texts(kind, way);
        if t.contains(&ph) {
            return Err(on);
        }
        t.into_iter().min_by_key(|&x| ((x - ph).abs(), x)).ok_or(none)
    }
    /// STRIAPLAYHEADSNAPWAY (SR9579): `kind`'s none-to-snap-to text on side `w`; `None` keeps the kind's own text (marks
    /// with neither set, a selection with no clip).
    fn playhead_snap_way_none(&self, kind: Option<Snap>, w: core::cmp::Ordering) -> Option<&'static str> {
        let before = w == core::cmp::Ordering::Less;
        Some(match kind {
            Some(Snap::Marks) if self.timeline.marks == (None, None) => return None,
            Some(Snap::Selection) if self.selected_clips().next().is_none() => return None,
            None if before => "no clip edge, marker or mark before the playhead",
            None => "no clip edge, marker or mark after the playhead",
            Some(Snap::Edge) if before => "no clip edge before the playhead",
            Some(Snap::Edge) => "no clip edge after the playhead",
            Some(Snap::Marker) if before => "no marker before the playhead",
            Some(Snap::Marker) => "no marker after the playhead",
            Some(Snap::Marks) if before => "no in or out mark before the playhead",
            Some(Snap::Marks) => "no in or out mark after the playhead",
            Some(Snap::Selection) if before => "no selected clip edge before the playhead",
            Some(Snap::Selection) => "no selected clip edge after the playhead",
        })
    }
}

#[cfg(test)]
mod striaplayheadsnapway_tests {
    use super::*;
    use crate::{Clip, Kind, Timeline};
    use core::cmp::Ordering::{Greater, Less};

    /// STRIAPLAYHEADSNAPWAY M3: edges 0 / 10 / 35, marker 22, marker 50 past the end: a way keeps one side (no tie, no
    /// `already on`), any kind in either order, the one-sided refusals, the kept marks / selection refusals, the word's
    /// pair and its refusals; a view word (no undo step, the timeline unchanged).
    #[test]
    fn striaplayheadsnapway_way_filters_one_side() {
        let (e, m, k, sel) = (Some(Snap::Edge), Some(Snap::Marker), Some(Snap::Marks), Some(Snap::Selection));
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(a, 10, 35, 10)];
        let tl = tl.mark(22, "M").unwrap().mark(50, "Far").unwrap();
        let mut s = EditorState::new(tl.clone());
        s.seek(16);
        assert_eq!(s.playhead_snap_target(None), Ok(10), "no way: the tie takes the earlier");
        assert_eq!(s.playhead_snap_toward(None, Some(Greater)), Ok(22));
        assert_eq!(s.playhead_snap_toward(None, Some(Less)), Ok(10));
        assert_eq!(s.playhead_snap_toward(e, Some(Greater)), Ok(35));
        assert_eq!(s.playhead_snap_toward(m, Some(Less)), Err("no marker before the playhead"));
        assert_eq!(s.verb("playhead-snap later"), Some(Ok(())));
        assert_eq!(s.playhead, 22);
        s.seek(10);
        assert_eq!(s.verb("playhead-snap edge earlier"), Some(Ok(())));
        assert_eq!(s.playhead, 0, "the target at the playhead is skipped, not refused");
        s.seek(35);
        assert_eq!(s.playhead_snap_toward(None, Some(Greater)), Err("no clip edge, marker or mark after the playhead"), "50 is past the end");
        assert_eq!(s.verb(" playhead-snap  earlier  marker "), Some(Ok(())));
        assert_eq!(s.playhead, 22);
        assert_eq!(s.timeline, tl);
        assert_eq!(s.undo_depth(), 0, "a view word is no undo step");
        let mut mk = EditorState::new(tl.set_marks((Some(14), Some(18))).unwrap());
        mk.seek(16);
        assert_eq!(mk.playhead_snap_toward(k, Some(Greater)), Ok(18));
        mk.seek(12);
        assert_eq!(mk.playhead_snap_toward(k, Some(Less)), Err("no in or out mark before the playhead"));
        assert_eq!(s.playhead_snap_toward(k, Some(Less)), Err("no in or out mark is set"));
        assert_eq!(s.playhead_snap_toward(sel, Some(Greater)), Err("no clip is selected"));
        s.select(0, 1).unwrap();
        s.seek(5);
        assert_eq!(s.playhead_snap_toward(sel, Some(Less)), Err("no selected clip edge before the playhead"));
        assert_eq!(s.playhead_snap_toward(sel, Some(Greater)), Ok(10));
        assert_eq!(playhead_snap_word("playhead-snap marker later"), Some(Ok((m, Some(Greater)))));
        assert_eq!(playhead_snap_word("playhead-snap earlier edge"), Some(Ok((e, Some(Less)))));
        assert_eq!(playhead_snap_word("playhead-snap later"), Some(Ok((None, Some(Greater)))));
        assert_eq!(playhead_snap_word("playhead-snap edge marker"), Some(Err("edge marker")));
        assert_eq!(playhead_snap_word("playhead-snap later earlier"), Some(Err("later earlier")));
        assert_eq!(playhead_snap_word("playhead-snap edge later edge"), Some(Err("edge later edge")));
        assert_eq!(playhead_snap_word("playhead-snap edge sideways"), Some(Err("edge sideways")));
    }
}

// ---- STRIAPLAYHEADSNAPINFO (LEDGER SR9599): playhead-snap where names the target without moving (named tail block) ----
// `playhead-snap where` (with a kind and a way, any order) says where the bare / kinded / one-sided snap would land and
// what it would land on, WITHOUT moving: the parser `playhead_snap_parts` gives the triple (kind, way, where), and
// `playhead_snap_word` is its one-line pair delegate (the parent's callers unchanged). The verb skips its seek on the flag;
// the tick is THE target fn `playhead_snap_toward`'s, its refusals unchanged. `playhead_snap_names` words the kinds at a
// tick by asking THE list fn `playhead_snap_list` per kind whether it holds the tick (a selected clip's edge is a clip
// edge, so the selection kind is not asked); a marker by its name through `Timeline::marker_at`, a mark as `in mark` /
// `out mark`. The face words the note (`playhead-snap where: <tc> (<kinds>), <tc> earlier|later`).

/// STRIAPLAYHEADSNAPINFO (SR9599): THE `playhead-snap` parser: the triple (kind, way, where), each at most once, in any
/// order (`edge` / `marker` / `marks` / `selection`, `earlier` (`Less`) / `later` (`Greater`), `where` -> true); a repeat or
/// an unknown word `Err(<the whole argument>)`; `None` for any other word.
pub fn playhead_snap_parts(v: &str) -> Option<Result<(Option<Snap>, Option<core::cmp::Ordering>, Option<Look>, Option<usize>), &str>> { // STRIAPLAYHEADSNAPSKIP (SR9658): the fourth part is the count (file tail); STRIAPLAYHEADSNAPCOUNT (SR9624): the third part is the look, `where` or `count` (file tail)
    playhead_snap_ends_parts(v).map(|r| r.map(|(kind, way, info, n, _)| (kind, way, info, n))) // STRIAPLAYHEADSNAPENDS (SR9688): the loop moved to `playhead_snap_ends_parts`, the end dropped here (file tail)
}

impl EditorState {
    /// STRIAPLAYHEADSNAPINFO (SR9599): what tick `t` is, in order `clip edge`, `marker <name>`, `in mark`, `out mark` (the
    /// ones present, comma-separated), each asked of THE list fn; empty when none holds it.
    pub fn playhead_snap_names(&self, t: i64) -> alloc::string::String {
        let mut names: Vec<alloc::string::String> = Vec::new();
        if self.playhead_snap_list(Some(Snap::Edge)).contains(&t) {
            names.push("clip edge".into());
        }
        if self.playhead_snap_list(Some(Snap::Marker)).contains(&t) {
            names.push(alloc::format!("marker {}", self.timeline.marker_at(t).map_or("", |m| m.name.as_str())));
        }
        if self.playhead_snap_list(Some(Snap::Marks)).contains(&t) {
            let (a, b) = self.timeline.marks;
            if a == Some(t) {
                names.push("in mark".into());
            }
            if b == Some(t) {
                names.push("out mark".into());
            }
        }
        names.join(", ")
    }
}

#[cfg(test)]
mod striaplayheadsnapinfo_tests {
    use super::*;
    use crate::{Clip, Kind, Timeline};
    use core::cmp::Ordering::{Greater, Less};

    /// STRIAPLAYHEADSNAPINFO M3: edges 0 / 10 / 35, marker `M2` at 10, marks (10, 35): the parser's triple in any order and
    /// its refusals, the pair delegate unchanged, `where` moves nothing (playhead, timeline, undo depth), and the kinds named
    /// at a tick.
    #[test]
    fn striaplayheadsnapinfo_where_names_without_moving() {
        let (e, m) = (Some(Snap::Edge), Some(Snap::Marker));
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(a, 10, 35, 10)];
        let tl = tl.mark(10, "M2").unwrap().set_marks((Some(10), Some(35))).unwrap();
        assert_eq!(playhead_snap_parts("playhead-snap where"), Some(Ok((None, None, Some(Look::Where), None))));
        assert_eq!(playhead_snap_parts("playhead-snap where marker later"), Some(Ok((m, Some(Greater), Some(Look::Where), None))));
        assert_eq!(playhead_snap_parts("playhead-snap later where"), Some(Ok((None, Some(Greater), Some(Look::Where), None))));
        assert_eq!(playhead_snap_parts("playhead-snap edge earlier"), Some(Ok((e, Some(Less), None, None))));
        assert_eq!(playhead_snap_parts("playhead-snap where where"), Some(Err("where where")));
        assert_eq!(playhead_snap_parts("playhead-snapper where"), None);
        assert_eq!(playhead_snap_word("playhead-snap where marker"), Some(Ok((m, None))), "the pair delegate drops the flag");
        let mut s = EditorState::new(tl.clone());
        s.seek(7);
        assert_eq!(s.playhead_snap_target(None), Ok(10));
        assert_eq!(s.verb("playhead-snap where"), Some(Ok(())));
        assert_eq!(s.playhead, 7, "where does not move the playhead");
        assert_eq!(s.verb(" playhead-snap  later  where  edge "), Some(Ok(())));
        assert_eq!(s.playhead, 7);
        assert_eq!(s.verb("playhead-snap later"), Some(Ok(())));
        assert_eq!(s.playhead, 10, "without where the same word moves");
        assert_eq!(s.timeline, tl);
        assert_eq!(s.undo_depth(), 0, "a view word is no undo step");
        assert_eq!(s.playhead_snap_names(10), "clip edge, marker M2, in mark");
        assert_eq!(s.playhead_snap_names(35), "clip edge, out mark");
        assert_eq!(s.playhead_snap_names(0), "clip edge");
        assert_eq!(s.playhead_snap_names(20), "");
    }
}

// ---- STRIAPLAYHEADSNAPCOUNT (LEDGER SR9624): playhead-snap count says how many targets lie each way (named tail block) ----
// `playhead-snap count` (with a kind and a way, any order; `count` and `where` refuse each other by the whole-argument
// text) notes how many DISTINCT target ticks lie before and after the playhead without moving: THE parser
// `playhead_snap_parts` gives the look ([`Look`]), the verb skips its seek on any look, and the ticks are THE list fn
// `playhead_snap_list` through THE past-the-end filter `playhead_snap_within` (lifted out of the target fn
// `playhead_snap_toward`, which calls it too). One fn words it: `playhead-snap count: 3 earlier, 2 later`,
// `playhead-snap count marker: no marker earlier, 1 later`; a target ON the playhead is counted in neither side and said
// as `, on <names>` through `playhead_snap_names`; a way keeps that one side. Never a refusal: zero is said.

/// STRIAPLAYHEADSNAPINFO (SR9599) / STRIAPLAYHEADSNAPCOUNT (SR9624): what a `playhead-snap` word looks at without moving.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// `where`: the target tick and every kind at it.
    Where,
    /// `count`: how many targets lie each way.
    Count,
    List, // STRIAPLAYHEADSNAPLIST (SR9642): `list`: the nearest targets each way (file tail)
}

impl EditorState {
    /// STRIAPLAYHEADSNAPCOUNT (SR9624): THE past-the-end filter: `kind`'s list (`playhead_snap_list`) without the ticks
    /// past `timeline.end()`; the target fn and the count both read it.
    pub fn playhead_snap_within(&self, kind: Option<Snap>) -> Vec<i64> {
        let end = self.timeline.end().max(0);
        self.playhead_snap_list(kind).into_iter().filter(|&x| x <= end).collect()
    }
    /// STRIAPLAYHEADSNAPCOUNT (SR9624): the distinct targets of `kind` (within the timeline) `(before, after, on)` the
    /// playhead; a tick in several lists is one target.
    pub fn playhead_snap_count(&self, kind: Option<Snap>) -> (usize, usize, bool) {
        let ph = self.playhead;
        let t = self.playhead_snap_distinct(kind); // STRIAPLAYHEADSNAPLIST (SR9642): the sort-dedup is `playhead_snap_distinct` (file tail)
        (t.iter().filter(|&&x| x < ph).count(), t.iter().filter(|&&x| x > ph).count(), t.contains(&ph))
    }
    /// STRIAPLAYHEADSNAPCOUNT (SR9624): THE `playhead-snap count` note: `playhead-snap count[ <kind>]: <n>|no <noun>
    /// earlier, <n>|no <noun> later[, on <names>]`, a way keeping its one side.
    pub fn playhead_snap_count_text(&self, kind: Option<Snap>, way: Option<core::cmp::Ordering>) -> alloc::string::String {
        let (word, noun) = Self::playhead_snap_kind_words(kind); // STRIAPLAYHEADSNAPLIST (SR9642): the kind word / noun table (file tail)
        let (before, after, on) = self.playhead_snap_count(kind);
        let side = |n: usize, dir: &str| if n == 0 { alloc::format!("no {noun} {dir}") } else { alloc::format!("{n} {dir}") };
        let mut parts: Vec<alloc::string::String> = Vec::new();
        if way != Some(core::cmp::Ordering::Greater) {
            parts.push(side(before, "earlier"));
        }
        if way != Some(core::cmp::Ordering::Less) {
            parts.push(side(after, "later"));
        }
        if on {
            parts.push(alloc::format!("on {}", self.playhead_snap_names(self.playhead)));
        }
        alloc::format!("playhead-snap count{word}: {}", parts.join(", "))
    }
}

#[cfg(test)]
mod striaplayheadsnapcount_tests {
    use super::*;
    use crate::{Clip, Kind, Timeline};
    use core::cmp::Ordering::{Greater, Less};

    /// STRIAPLAYHEADSNAPCOUNT M3: edges 0 / 10 / 35, marker `M2` at 10, marker `Late` at 50 past the end, marks (10, 35):
    /// the look in the parser and `where` / `count` refusing each other, distinct ticks counted each way (10 is an edge,
    /// a marker and a mark: one target; 50 dropped by the within fn), a way keeps one side, an on-target named, the
    /// target fn unchanged; a view word (no move, no undo step, the timeline unchanged).
    #[test]
    fn striaplayheadsnapcount_counts_each_way() {
        let m = Some(Snap::Marker);
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(a, 10, 35, 10)];
        let tl = tl.mark(10, "M2").unwrap().mark(50, "Late").unwrap().set_marks((Some(10), Some(35))).unwrap();
        assert_eq!(playhead_snap_parts("playhead-snap count"), Some(Ok((None, None, Some(Look::Count), None))));
        assert_eq!(playhead_snap_parts("playhead-snap later count marker"), Some(Ok((m, Some(Greater), Some(Look::Count), None))));
        assert_eq!(playhead_snap_parts("playhead-snap where count"), Some(Err("where count")));
        assert_eq!(playhead_snap_parts("playhead-snap count where"), Some(Err("count where")));
        assert_eq!(playhead_snap_parts("playhead-snap count count"), Some(Err("count count")));
        assert_eq!(playhead_snap_word("playhead-snap count edge"), Some(Ok((Some(Snap::Edge), None))), "the pair delegate drops the look");
        let mut s = EditorState::new(tl.clone());
        s.seek(22);
        assert_eq!(s.playhead_snap_within(None).contains(&50), false, "past the end");
        assert_eq!(s.playhead_snap_count(None), (2, 1, false));
        assert_eq!(s.playhead_snap_count_text(None, None), "playhead-snap count: 2 earlier, 1 later");
        assert_eq!(s.playhead_snap_count_text(m, None), "playhead-snap count marker: 1 earlier, no marker later");
        assert_eq!(s.playhead_snap_count_text(m, Some(Greater)), "playhead-snap count marker: no marker later");
        assert_eq!(s.playhead_snap_count_text(Some(Snap::Selection), None), "playhead-snap count selection: no selected clip edge earlier, no selected clip edge later");
        assert_eq!(s.verb("playhead-snap count"), Some(Ok(())));
        assert_eq!(s.playhead, 22, "count does not move the playhead");
        assert_eq!(s.verb(" playhead-snap  marker  count  later "), Some(Ok(())));
        assert_eq!(s.playhead, 22);
        assert_eq!(s.playhead_snap_target(m), Ok(10), "the target fn reads the within fn: 50 is not a target");
        s.seek(10);
        assert_eq!(s.playhead_snap_count_text(None, None), "playhead-snap count: 1 earlier, 1 later, on clip edge, marker M2, in mark");
        assert_eq!(s.playhead_snap_count_text(Some(Snap::Edge), Some(Less)), "playhead-snap count edge: 1 earlier, on clip edge, marker M2, in mark");
        assert_eq!(s.playhead_snap_count_text(Some(Snap::Marks), None), "playhead-snap count marks: no mark earlier, 1 later, on clip edge, marker M2, in mark");
        assert_eq!(s.playhead, 10);
        assert_eq!(s.timeline, tl);
        assert_eq!(s.undo_depth(), 0, "a view word is no undo step");
    }
}

// ---- STRIAPLAYHEADSNAPLIST (LEDGER SR9642): playhead-snap list notes the nearest targets each way (named tail block) ----
// `playhead-snap list` (with a kind and a way, any order; `list`, `where` and `count` refuse each other by the whole-argument
// text) notes the nearest targets without moving: up to three earlier and three later, nearest first on each side, each as
// `<tc> <names>` (THE tc rule `jump_tc`, the kinds at the tick by `playhead_snap_names`). The ticks are the parent's
// distinct within-list ticks, the sort-dedup lifted out of `playhead_snap_count` into `playhead_snap_distinct` (both read
// it); the kind word / noun table lifted out of `playhead_snap_count_text` into `playhead_snap_kind_words` (both read it).
// A side with none says `no <noun> earlier|later` (the count's wording); more than three says `, and <k> more`; a way keeps
// one side; a target ON the playhead is in neither side and is said `; on <names>`. Never a refusal.

impl EditorState {
    /// STRIAPLAYHEADSNAPLIST (SR9642): THE distinct targets of `kind` within the timeline (`playhead_snap_within`), sorted
    /// ascending, a tick in several lists once; the count and the list both read it.
    pub fn playhead_snap_distinct(&self, kind: Option<Snap>) -> Vec<i64> {
        let mut t = self.playhead_snap_within(kind);
        t.sort_unstable();
        t.dedup();
        t
    }
    /// STRIAPLAYHEADSNAPLIST (SR9642): THE kind word of a `playhead-snap` look note (`""`, `" edge"`, ...) and the noun of its
    /// zero (`target`, `clip edge`, ...); the count and the list both read it.
    pub fn playhead_snap_kind_words(kind: Option<Snap>) -> (&'static str, &'static str) {
        match kind {
            None => ("", "target"),
            Some(Snap::Edge) => (" edge", "clip edge"),
            Some(Snap::Marker) => (" marker", "marker"),
            Some(Snap::Marks) => (" marks", "mark"),
            Some(Snap::Selection) => (" selection", "selected clip edge"),
        }
    }
    /// STRIAPLAYHEADSNAPLIST (SR9642): THE `playhead-snap list` note: `playhead-snap list[ <kind>]: earlier <tc> <names>, ...
    /// [, and <k> more]|no <noun> earlier; later ...|no <noun> later[; on <names>]`, up to three a side, nearest first, a way
    /// keeping its one side.
    pub fn playhead_snap_list_text(&self, kind: Option<Snap>, way: Option<core::cmp::Ordering>) -> alloc::string::String {
        let (word, noun) = Self::playhead_snap_kind_words(kind);
        let ph = self.playhead;
        let t = self.playhead_snap_distinct(kind);
        let earlier: Vec<i64> = t.iter().rev().copied().filter(|&x| x < ph).collect();
        let later: Vec<i64> = t.iter().copied().filter(|&x| x > ph).collect();
        let side = |ticks: &[i64], dir: &str| {
            if ticks.is_empty() {
                return alloc::format!("no {noun} {dir}");
            }
            let shown: Vec<alloc::string::String> = ticks.iter().take(3).map(|&x| self.playhead_snap_list_item(x)).collect(); // STRIAPLAYHEADSNAPENDSCOUNT (SR9717): the item wording is `playhead_snap_list_item` (file tail)
            let more = ticks.len().saturating_sub(3);
            let tail = if more > 0 { alloc::format!(", and {more} more") } else { alloc::string::String::new() };
            alloc::format!("{dir} {}{tail}", shown.join(", "))
        };
        let mut parts: Vec<alloc::string::String> = Vec::new();
        if way != Some(core::cmp::Ordering::Greater) {
            parts.push(side(&earlier, "earlier"));
        }
        if way != Some(core::cmp::Ordering::Less) {
            parts.push(side(&later, "later"));
        }
        if t.contains(&ph) {
            parts.push(alloc::format!("on {}", self.playhead_snap_names(ph)));
        }
        alloc::format!("playhead-snap list{word}: {}", parts.join("; "))
    }
}

#[cfg(test)]
mod striaplayheadsnaplist_tests {
    use super::*;
    use crate::{Clip, Kind, Timeline};
    use core::cmp::Ordering::{Greater, Less};

    /// STRIAPLAYHEADSNAPLIST M3: edges 0 / 10 / 35, marker `M2` at 10, markers `A` 12 / `B` 14 / `C` 16 / `D` 18, marker
    /// `Late` at 50 past the end, marks (10, 35): the look in the parser and `list` / `where` / `count` refusing each other,
    /// the lifted distinct fn and word table, up to three a side nearest first with `and <k> more`, an empty side, a way,
    /// an on-target named; a view word (no move, no undo step, the timeline unchanged).
    #[test]
    fn striaplayheadsnaplist_lists_each_way() {
        let m = Some(Snap::Marker);
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(a, 10, 35, 10)];
        let tl = tl.mark(10, "M2").unwrap().mark(12, "A").unwrap().mark(14, "B").unwrap().mark(16, "C").unwrap().mark(18, "D").unwrap();
        let tl = tl.mark(50, "Late").unwrap().set_marks((Some(10), Some(35))).unwrap();
        assert_eq!(playhead_snap_parts("playhead-snap list"), Some(Ok((None, None, Some(Look::List), None))));
        assert_eq!(playhead_snap_parts("playhead-snap later list marker"), Some(Ok((m, Some(Greater), Some(Look::List), None))));
        assert_eq!(playhead_snap_parts("playhead-snap where list"), Some(Err("where list")));
        assert_eq!(playhead_snap_parts("playhead-snap list count"), Some(Err("list count")));
        assert_eq!(playhead_snap_parts("playhead-snap list list"), Some(Err("list list")));
        assert_eq!(playhead_snap_word("playhead-snap list edge"), Some(Ok((Some(Snap::Edge), None))), "the pair delegate drops the look");
        assert_eq!(EditorState::playhead_snap_kind_words(m), (" marker", "marker"));
        let mut s = EditorState::new(tl.clone());
        assert_eq!(s.playhead_snap_distinct(None), alloc::vec![0, 10, 12, 14, 16, 18, 35], "10 once, 50 past the end");
        s.seek(20);
        assert_eq!(s.playhead_snap_count(None), (6, 1, false), "the count reads the distinct fn");
        assert_eq!(s.playhead_snap_list_text(None, None), "playhead-snap list: earlier 00:00:00:18 marker D, 00:00:00:16 marker C, 00:00:00:14 marker B, and 3 more; later 00:00:01:10 clip edge, out mark");
        assert_eq!(s.playhead_snap_list_text(m, Some(Greater)), "playhead-snap list marker: no marker later");
        assert_eq!(s.playhead_snap_list_text(Some(Snap::Edge), Some(Less)), "playhead-snap list edge: earlier 00:00:00:10 clip edge, marker M2, in mark, 00:00:00:00 clip edge");
        assert_eq!(s.playhead_snap_list_text(Some(Snap::Selection), None), "playhead-snap list selection: no selected clip edge earlier; no selected clip edge later");
        assert_eq!(s.verb("playhead-snap list"), Some(Ok(())));
        assert_eq!(s.playhead, 20, "list does not move the playhead");
        assert_eq!(s.verb(" playhead-snap  marker  list  later "), Some(Ok(())));
        assert_eq!(s.playhead, 20);
        s.seek(10);
        assert_eq!(s.playhead_snap_list_text(Some(Snap::Marks), None), "playhead-snap list marks: no mark earlier; later 00:00:01:10 clip edge, out mark; on clip edge, marker M2, in mark");
        assert_eq!(s.playhead_snap_count_text(Some(Snap::Marks), None), "playhead-snap count marks: no mark earlier, 1 later, on clip edge, marker M2, in mark", "the count's wording unchanged");
        assert_eq!(s.playhead, 10);
        assert_eq!(s.timeline, tl);
        assert_eq!(s.undo_depth(), 0, "a view word is no undo step");
    }
}

// ---- STRIAPLAYHEADSNAPSKIP (LEDGER SR9658): playhead-snap later <n> moves to the n-th target that way (named tail block) ----
// `playhead-snap later 3` / `playhead-snap earlier 2 marker` (a count from 1, ASCII digits, any position among the parts)
// moves the playhead to the N-th distinct target that way through the verb's ONE seek. THE parser `playhead_snap_parts`
// gives the count as its fourth part (a count without a way, or beside `count` / `list`, is the whole-argument refusal);
// `playhead_snap_nth` takes the N-th tick from THE distinct list `playhead_snap_distinct`, nearest first; `playhead_snap_go`
// is the one tick road the verb, the face's `where` look and its still refusal read (`playhead_snap_toward` without a
// count). None that way keeps the target fn's own text; fewer than N says `only <k> <noun>(s) earlier|later`.

/// STRIAPLAYHEADSNAPSKIP (SR9658): a `playhead-snap` count part: non-empty ASCII digits, at least 1; `None` otherwise (`0`,
/// an overflow, any other word).
pub fn playhead_snap_nth_word(p: &str) -> Option<usize> {
    if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    p.parse::<usize>().ok().filter(|&k| k >= 1)
}

impl EditorState {
    /// STRIAPLAYHEADSNAPSKIP (SR9658): the `n`-th distinct target of `kind` strictly on `way`'s side of the playhead,
    /// nearest first (`n` from 1). Err: none that way is `playhead_snap_toward`'s text; fewer than `n` is `only <k>
    /// <noun>(s) earlier|later` (the noun of `playhead_snap_kind_words`).
    pub fn playhead_snap_nth(&self, kind: Option<Snap>, way: core::cmp::Ordering, n: usize) -> Result<i64, alloc::string::String> {
        let ph = self.playhead;
        let t = self.playhead_snap_distinct(kind);
        let side: Vec<i64> = if way == core::cmp::Ordering::Less { t.into_iter().rev().filter(|&x| x < ph).collect() } else { t.into_iter().filter(|&x| x > ph).collect() };
        if side.is_empty() {
            return self.playhead_snap_toward(kind, Some(way)).map_err(Into::into);
        }
        if let Some(&x) = side.get(n.max(1) - 1) {
            return Ok(x);
        }
        let (_, noun) = Self::playhead_snap_kind_words(kind);
        let k = side.len();
        let dir = if way == core::cmp::Ordering::Less { "earlier" } else { "later" };
        Err(alloc::format!("only {k} {noun}{} {dir}", if k == 1 { "" } else { "s" }))
    }
    /// STRIAPLAYHEADSNAPSKIP (SR9658): THE tick a `playhead-snap` word goes to: with a count and a way the `n`-th
    /// (`playhead_snap_nth`), otherwise THE target fn `playhead_snap_toward`.
    pub fn playhead_snap_go(&self, kind: Option<Snap>, way: Option<core::cmp::Ordering>, n: Option<usize>) -> Result<i64, alloc::string::String> {
        match (n, way) {
            (Some(n), Some(w)) => self.playhead_snap_nth(kind, w, n),
            _ => self.playhead_snap_toward(kind, way).map_err(Into::into),
        }
    }
}

#[cfg(test)]
mod striaplayheadsnapskip_tests {
    use super::*;
    use crate::{Clip, Kind, Timeline};
    use core::cmp::Ordering::{Greater, Less};

    /// STRIAPLAYHEADSNAPSKIP M3: edges 0 / 10 / 20 / 35, marker `M2` at 10, marker `B` at 30, marker `Late` at 50 past the
    /// end: the count in the parser (any position, needs a way, refused beside count / list, `0` and overflow refused), the
    /// n-th each way nearest first, `only <k>` singular and plural, none that way the target fn's text, the verb moving
    /// to it, a refusal keeping the playhead, `where` with a count not moving; a view word (no undo step).
    #[test]
    fn striaplayheadsnapskip_moves_to_the_nth() {
        let (e, m) = (Some(Snap::Edge), Some(Snap::Marker));
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(a, 10, 20, 10), Clip::new(a, 20, 35, 20)];
        let tl = tl.mark(10, "M2").unwrap().mark(30, "B").unwrap().mark(50, "Late").unwrap();
        assert_eq!(playhead_snap_parts("playhead-snap later 3"), Some(Ok((None, Some(Greater), None, Some(3)))));
        assert_eq!(playhead_snap_parts("playhead-snap 2 earlier marker"), Some(Ok((m, Some(Less), None, Some(2)))));
        assert_eq!(playhead_snap_parts("playhead-snap where later 2"), Some(Ok((None, Some(Greater), Some(Look::Where), Some(2)))));
        assert_eq!(playhead_snap_parts("playhead-snap later 03"), Some(Ok((None, Some(Greater), None, Some(3)))));
        assert_eq!(playhead_snap_parts("playhead-snap 3"), Some(Err("3")), "a count needs a way");
        assert_eq!(playhead_snap_parts("playhead-snap marker 2"), Some(Err("marker 2")));
        assert_eq!(playhead_snap_parts("playhead-snap later 0"), Some(Err("later 0")));
        assert_eq!(playhead_snap_parts("playhead-snap later 2 3"), Some(Err("later 2 3")));
        assert_eq!(playhead_snap_parts("playhead-snap count later 2"), Some(Err("count later 2")));
        assert_eq!(playhead_snap_parts("playhead-snap list earlier 1"), Some(Err("list earlier 1")));
        assert_eq!(playhead_snap_parts("playhead-snap later 99999999999999999999"), Some(Err("later 99999999999999999999")));
        assert_eq!(playhead_snap_parts("playhead-snap later -2"), Some(Err("later -2")));
        assert_eq!(playhead_snap_word("playhead-snap later 2"), Some(Ok((None, Some(Greater)))), "the pair delegate drops the count");
        assert_eq!(playhead_snap_nth_word("12"), Some(12));
        assert_eq!((playhead_snap_nth_word("0"), playhead_snap_nth_word(""), playhead_snap_nth_word("2x")), (None, None, None));
        let mut s = EditorState::new(tl.clone());
        s.seek(15);
        assert_eq!(s.playhead_snap_nth(None, Greater, 1), Ok(20));
        assert_eq!(s.playhead_snap_nth(None, Greater, 3), Ok(35));
        assert_eq!(s.playhead_snap_nth(None, Less, 2), Ok(0), "nearest first: 10 then 0");
        assert_eq!(s.playhead_snap_nth(None, Greater, 4), Err(alloc::string::String::from("only 3 targets later")));
        assert_eq!(s.playhead_snap_nth(m, Greater, 2), Err(alloc::string::String::from("only 1 marker later")));
        assert_eq!(s.playhead_snap_nth(e, Less, 3), Err(alloc::string::String::from("only 2 clip edges earlier")));
        assert_eq!(s.playhead_snap_go(None, Some(Greater), Some(1)), s.playhead_snap_toward(None, Some(Greater)).map_err(alloc::string::String::from), "1 lands where the bare way lands");
        assert_eq!(s.playhead_snap_go(e, None, None), Ok(10));
        assert_eq!(s.verb("playhead-snap where later 2"), Some(Ok(())));
        assert_eq!(s.playhead, 15, "where does not move");
        assert_eq!(s.verb("playhead-snap later 2"), Some(Ok(())));
        assert_eq!(s.playhead, 30, "the second target later");
        assert_eq!(s.verb("playhead-snap 3 earlier edge"), Some(Ok(())));
        assert_eq!(s.playhead, 0);
        assert_eq!(s.playhead_snap_nth(None, Less, 1), Err(alloc::string::String::from("no clip edge, marker or mark before the playhead")), "none that way: the target fn's text");
        assert_eq!(s.verb("playhead-snap marker later 3"), Some(Ok(())));
        assert_eq!(s.playhead, 0, "only 2 markers later: the playhead kept");
        assert_eq!(s.playhead_snap_go(m, Some(Greater), Some(3)), Err(alloc::string::String::from("only 2 markers later")));
        assert_eq!(s.verb("playhead-snap 3"), Some(Ok(())), "a refused argument is still Ok: the face words it");
        assert_eq!(s.playhead, 0);
        assert_eq!(s.timeline, tl);
        assert_eq!(s.undo_depth(), 0, "a view word is no undo step");
    }
}

// ---- STRIAPLAYHEADSNAPENDS (LEDGER SR9688): playhead-snap first / last moves to the first / last target (named tail block) ----
// `playhead-snap first` / `playhead-snap last` (alone or with a kind, any order) moves the playhead to the FIRST / LAST
// distinct target of that kind on the whole timeline within the end (THE distinct list `playhead_snap_distinct`, its first
// / last element) through the verb's ONE seek. THE parser's loop lives here in `playhead_snap_ends_parts` (five parts, the
// end last: `first` false, `last` true); `playhead_snap_parts` is its four-part delegate that drops the end, so its callers
// and asserts are unchanged. An end beside a way, a count or a look, or a second end word, is the whole-argument refusal.
// `playhead_snap_ends_go` is the tick road the verb and the face's still refusal read: an end through `playhead_snap_end`,
// otherwise `playhead_snap_go` unchanged. Already there keeps the kind's `already on` text; no target keeps the target
// fn's own text. Unlike `home` / `end` (ticks 0 / end, whatever lies there) and `marker-first` / `marker-last` (markers
// only), this takes any kind: the first edge after a leading gap, the marks, the selection, every kind at once.

/// STRIAPLAYHEADSNAPENDS (SR9688): THE `playhead-snap` parser: (kind, way, look, count, end), each at most once, in any
/// order (`edge` / `marker` / `marks` / `selection`, `earlier` / `later`, `where` / `count` / `list`, a count from 1,
/// `first` (false) / `last` (true)); a count needs a way and is refused beside `count` / `list`; an end is refused beside a
/// way, a number or count; a repeat or an unknown word `Err(<the whole argument>)`; `None` for any other word.
pub fn playhead_snap_ends_parts(v: &str) -> Option<Result<(Option<Snap>, Option<core::cmp::Ordering>, Option<Look>, Option<usize>, Option<bool>), &str>> {
    let (w, arg) = v.trim().split_once(char::is_whitespace).map_or((v.trim(), ""), |(w, a)| (w, a.trim()));
    if w != "playhead-snap" {
        return None;
    }
    let (mut kind, mut way, mut info, mut n, mut end) = (None, None, None, None, None);
    for p in arg.split_whitespace() {
        match p {
            "edge" if kind.is_none() => kind = Some(Snap::Edge),
            "marker" if kind.is_none() => kind = Some(Snap::Marker),
            "marks" if kind.is_none() => kind = Some(Snap::Marks),
            "selection" if kind.is_none() => kind = Some(Snap::Selection),
            "earlier" if way.is_none() => way = Some(core::cmp::Ordering::Less),
            "later" if way.is_none() => way = Some(core::cmp::Ordering::Greater),
            "where" if info.is_none() => info = Some(Look::Where), // STRIAPLAYHEADSNAPCOUNT (SR9624): `where` and `count` refuse each other
            "count" if info.is_none() => info = Some(Look::Count), // STRIAPLAYHEADSNAPCOUNT (SR9624): how many targets lie each way
            "list" if info.is_none() => info = Some(Look::List), // STRIAPLAYHEADSNAPLIST (SR9642): the nearest targets each way
            "first" if end.is_none() => end = Some(false),
            "last" if end.is_none() => end = Some(true),
            p if n.is_none() && playhead_snap_nth_word(p).is_some() => n = playhead_snap_nth_word(p), // STRIAPLAYHEADSNAPSKIP (SR9658): a count from 1
            _ => return Some(Err(arg)),
        }
    }
    if n.is_some() && (way.is_none() || matches!(info, Some(Look::Count | Look::List))) {
        return Some(Err(arg)); // STRIAPLAYHEADSNAPSKIP (SR9658): a count needs a way and is refused beside count / list
    }
    if end.is_some() && (way.is_some() || n.is_some() || matches!(info, Some(Look::Count))) { // STRIAPLAYHEADSNAPENDSCOUNT (SR9717): and list (file tail); STRIAPLAYHEADSNAPENDSWHERE (SR9702): an end rides `where` (file tail)
        return Some(Err(arg));
    }
    Some(Ok((kind, way, info, n, end)))
}

impl EditorState {
    /// STRIAPLAYHEADSNAPENDS (SR9688): the first (`last` false) or last distinct target of `kind` within the timeline
    /// (`playhead_snap_distinct`). Err: none is `playhead_snap_toward(kind, None)`'s text; the playhead already on it is
    /// the kind's `already on` text.
    pub fn playhead_snap_end(&self, kind: Option<Snap>, last: bool) -> Result<i64, alloc::string::String> {
        let t = self.playhead_snap_distinct(kind);
        let pick = if last { t.last().copied() } else { t.first().copied() };
        match pick {
            None => self.playhead_snap_toward(kind, None).map_err(Into::into),
            Some(x) if x == self.playhead => Err(self.playhead_snap_texts(kind, None).0.into()),
            Some(x) => Ok(x),
        }
    }
    /// STRIAPLAYHEADSNAPENDS (SR9688): THE tick a `playhead-snap` word goes to with its end: `Some(last)` the first / last
    /// target (`playhead_snap_end`), `None` the parent's `playhead_snap_go`.
    pub fn playhead_snap_ends_go(&self, kind: Option<Snap>, way: Option<core::cmp::Ordering>, n: Option<usize>, end: Option<bool>) -> Result<i64, alloc::string::String> {
        match end {
            Some(last) => self.playhead_snap_end(kind, last),
            None => self.playhead_snap_go(kind, way, n),
        }
    }
}

#[cfg(test)]
mod striaplayheadsnapends_tests {
    use super::*;
    use crate::{Clip, Kind, Timeline};
    use core::cmp::Ordering::Greater;

    /// STRIAPLAYHEADSNAPENDS M3: edges 0 / 10 / 35, marker `M2` at 22, marker `Late` at 50 past the end: the end in the
    /// five-part parser (any order, refused beside a way / count / look, a second end refused), the four-part delegate
    /// dropping it, the first / last of each kind, a leading gap (the first edge 5, not 0), the marker past the end
    /// skipped, `already on`, the empty selection and unset marks texts, the verb moving, a refusal keeping the playhead;
    /// a view word (no undo step, the timeline unchanged).
    #[test]
    fn striaplayheadsnapends_moves_to_an_end() {
        let (e, m) = (Some(Snap::Edge), Some(Snap::Marker));
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(a, 10, 35, 10)];
        let tl = tl.mark(22, "M2").unwrap().mark(50, "Late").unwrap();
        assert_eq!(playhead_snap_ends_parts("playhead-snap first"), Some(Ok((None, None, None, None, Some(false)))));
        assert_eq!(playhead_snap_ends_parts("playhead-snap last marker"), Some(Ok((m, None, None, None, Some(true)))));
        assert_eq!(playhead_snap_ends_parts("playhead-snap marks first"), Some(Ok((Some(Snap::Marks), None, None, None, Some(false)))));
        assert_eq!(playhead_snap_ends_parts("playhead-snap later 2"), Some(Ok((None, Some(Greater), None, Some(2), None))), "the parent's forms unchanged");
        assert_eq!(playhead_snap_ends_parts("playhead-snap first later"), Some(Err("first later")));
        assert_eq!(playhead_snap_ends_parts("playhead-snap last 2"), Some(Err("last 2")));
        assert_eq!(playhead_snap_ends_parts("playhead-snap where first"), Some(Ok((None, None, Some(Look::Where), None, Some(false))))); // STRIAPLAYHEADSNAPENDSWHERE (SR9702): an end rides `where` (file tail)
        assert_eq!(playhead_snap_ends_parts("playhead-snap first count"), Some(Err("first count")));
        assert_eq!(playhead_snap_ends_parts("playhead-snap first last"), Some(Err("first last")));
        assert_eq!(playhead_snap_ends_parts("playhead-snap last last"), Some(Err("last last")));
        assert_eq!(playhead_snap_ends_parts("playhead-snapper first"), None);
        assert_eq!(playhead_snap_parts("playhead-snap last marker"), Some(Ok((m, None, None, None))), "the delegate drops the end");
        assert_eq!(playhead_snap_parts("playhead-snap first later"), Some(Err("first later")));
        let mut s = EditorState::new(tl.clone());
        s.seek(17);
        assert_eq!(s.playhead_snap_end(None, false), Ok(0));
        assert_eq!(s.playhead_snap_end(None, true), Ok(35));
        assert_eq!(s.playhead_snap_end(m, true), Ok(22), "the marker past the end is skipped");
        assert_eq!(s.playhead_snap_end(e, false), Ok(0));
        assert_eq!(s.playhead_snap_end(Some(Snap::Selection), false), Err(alloc::string::String::from("no clip is selected")));
        assert_eq!(s.playhead_snap_end(Some(Snap::Marks), true), Err(alloc::string::String::from("no in or out mark is set")));
        assert_eq!(s.playhead_snap_ends_go(None, Some(Greater), Some(1), None), s.playhead_snap_go(None, Some(Greater), Some(1)), "no end: the parent's go");
        assert_eq!(s.verb("playhead-snap last marker"), Some(Ok(())));
        assert_eq!(s.playhead, 22);
        assert_eq!(s.playhead_snap_end(m, true), Err(alloc::string::String::from("already on a marker")));
        assert_eq!(s.playhead_snap_end(m, false), Err(alloc::string::String::from("already on a marker")), "one marker: first is last");
        assert_eq!(s.verb("playhead-snap first"), Some(Ok(())));
        assert_eq!(s.playhead, 0);
        assert_eq!(s.verb("playhead-snap first later"), Some(Ok(())), "a refused argument is still Ok: the face words it");
        assert_eq!(s.playhead, 0);
        assert_eq!(s.verb("playhead-snap selection last"), Some(Ok(())));
        assert_eq!(s.playhead, 0, "no clip is selected: the playhead kept");
        s.select(0, 1).unwrap();
        assert_eq!(s.verb("playhead-snap selection first"), Some(Ok(())));
        assert_eq!(s.playhead, 10);
        assert_eq!(s.timeline, tl);
        assert_eq!(s.undo_depth(), 0, "a view word is no undo step");
        let mut gap = Timeline::new(25);
        let b = gap.add_source("B", 50);
        gap.add_track(Kind::Video);
        gap.tracks[0].clips = alloc::vec![Clip::new(b, 0, 10, 5)];
        let g = EditorState::new(gap);
        assert_eq!(g.playhead_snap_end(e, false), Ok(5), "the first edge after a leading gap, not tick 0");
        assert_eq!(g.playhead_snap_end(m, false), Err(alloc::string::String::from("no marker to snap to")));
    }
}

// ---- STRIAPLAYHEADSNAPENDSWHERE (LEDGER SR9702): playhead-snap where first / last names the end target (named tail block) ----
// `playhead-snap where first` / `playhead-snap last marker where` (any order) is the parent's five-part parser
// `playhead_snap_ends_parts` with the look `where` beside the end: its end rule refuses an end beside a way, a number,
// `count` or `list` only. The verb already skips its seek under any look, so nothing moves, no commit, no undo step; the
// face words the target through `playhead_snap_ends_go` (the parent's `playhead_snap_end`). No new fn here.

#[cfg(test)]
mod striaplayheadsnapendswhere_tests {
    use super::*;
    use crate::{Clip, Kind, Timeline};

    /// STRIAPLAYHEADSNAPENDSWHERE M3: edges 0 / 10 / 35, marker `M2` at 22: `where` beside an end in any order (the end
    /// part kept, the four-part delegate dropping it), `count` / `list` / a way / a number beside an end still refused,
    /// the verb leaving the playhead, the timeline and the undo depth alone, and the tick the face reads.
    #[test]
    fn striaplayheadsnapendswhere_names_an_end() {
        let m = Some(Snap::Marker);
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(a, 10, 35, 10)];
        let tl = tl.mark(22, "M2").unwrap();
        assert_eq!(playhead_snap_ends_parts("playhead-snap last marker where"), Some(Ok((m, None, Some(Look::Where), None, Some(true)))));
        assert_eq!(playhead_snap_ends_parts("playhead-snap where first"), Some(Ok((None, None, Some(Look::Where), None, Some(false)))));
        assert_eq!(playhead_snap_parts("playhead-snap where last"), Some(Ok((None, None, Some(Look::Where), None))), "the delegate drops the end");
        assert_eq!(playhead_snap_ends_parts("playhead-snap last list"), Some(Ok((None, None, Some(Look::List), None, Some(true))))); // STRIAPLAYHEADSNAPENDSCOUNT (SR9717): an end rides `list` (file tail)
        assert_eq!(playhead_snap_ends_parts("playhead-snap first count"), Some(Err("first count")));
        assert_eq!(playhead_snap_ends_parts("playhead-snap where first later"), Some(Err("where first later")));
        assert_eq!(playhead_snap_ends_parts("playhead-snap where last 2"), Some(Err("where last 2")));
        assert_eq!(playhead_snap_ends_parts("playhead-snap where first where"), Some(Err("where first where")));
        let mut s = EditorState::new(tl.clone());
        s.seek(17);
        assert_eq!(s.verb("playhead-snap where first"), Some(Ok(())));
        assert_eq!(s.playhead, 17, "where does not move the playhead");
        assert_eq!(s.verb("playhead-snap marker where last"), Some(Ok(())));
        assert_eq!(s.playhead, 17);
        assert_eq!(s.playhead_snap_ends_go(None, None, None, Some(false)), Ok(0));
        assert_eq!(s.playhead_snap_ends_go(m, None, None, Some(true)), Ok(22));
        assert_eq!(s.verb("playhead-snap last marker"), Some(Ok(())));
        assert_eq!(s.playhead, 22, "without where the same word moves");
        assert_eq!(s.playhead_snap_ends_go(m, None, None, Some(true)), Err(alloc::string::String::from("already on a marker")));
        assert_eq!(s.timeline, tl);
        assert_eq!(s.undo_depth(), 0, "a view word is no undo step");
    }
}

// ---- STRIAPLAYHEADSNAPENDSCOUNT (LEDGER SR9717): playhead-snap list first / last words the end target (named tail block) ----
// `playhead-snap list first` / `playhead-snap last marker list` (any order) is the parent's five-part parser
// `playhead_snap_ends_parts` with the look `list` beside the end: its end rule refuses an end beside a way, a number or
// `count` only (a count of one end means nothing; the face's bad-argument text names the forms an end may ride). The verb
// skips its seek under any look, so nothing moves. The note is THE list note's own wording: `playhead_snap_list_item` is
// the item text lifted out of `playhead_snap_list_text` (both read it), and `playhead_snap_list_ends_text` words the ONE
// target at the first / last of THE distinct list `playhead_snap_distinct` on its side (`earlier <item>`, `later <item>`),
// `on <names>` on the playhead, `no <noun>` when the kind has none; never a refusal. Without an end it is the list fn.

impl EditorState {
    /// STRIAPLAYHEADSNAPENDSCOUNT (SR9717): THE item of a `playhead-snap list` note: `<tc> <names>` (`jump_tc`,
    /// `playhead_snap_names`); the list fn and the end form both read it.
    pub fn playhead_snap_list_item(&self, x: i64) -> alloc::string::String {
        alloc::format!("{} {}", jump_tc(&self.timeline, x), self.playhead_snap_names(x))
    }
    /// STRIAPLAYHEADSNAPENDSCOUNT (SR9717): THE `playhead-snap list` note with its end: `None` the parent
    /// `playhead_snap_list_text`; `Some(last)` `playhead-snap list first|last[ <kind>]: earlier <item>|later <item>|on
    /// <names>|no <noun>`, the first / last distinct target of the kind alone.
    pub fn playhead_snap_list_ends_text(&self, kind: Option<Snap>, way: Option<core::cmp::Ordering>, end: Option<bool>) -> alloc::string::String {
        let Some(last) = end else { return self.playhead_snap_list_text(kind, way) };
        let (word, noun) = Self::playhead_snap_kind_words(kind);
        let t = self.playhead_snap_distinct(kind);
        let pick = if last { t.last().copied() } else { t.first().copied() };
        let ph = self.playhead;
        let body = match pick {
            None => alloc::format!("no {noun}"),
            Some(x) if x == ph => alloc::format!("on {}", self.playhead_snap_names(x)),
            Some(x) => alloc::format!("{} {}", if x < ph { "earlier" } else { "later" }, self.playhead_snap_list_item(x)),
        };
        alloc::format!("playhead-snap list {}{word}: {body}", if last { "last" } else { "first" })
    }
}

#[cfg(test)]
mod striaplayheadsnapendscount_tests {
    use super::*;
    use crate::{Clip, Kind, Timeline};

    /// STRIAPLAYHEADSNAPENDSCOUNT M3: edges 0 / 10 / 35, marker `M2` at 22: `list` beside an end in any order (the end
    /// part kept), `count` / a way / a number beside an end still refused, the one end target worded on its side, on the
    /// playhead and for an empty kind, no end the list fn unchanged, and the verb leaving the playhead, the timeline and
    /// the undo depth alone.
    #[test]
    fn striaplayheadsnapendscount_lists_an_end() {
        let m = Some(Snap::Marker);
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(a, 10, 35, 10)];
        let tl = tl.mark(22, "M2").unwrap();
        assert_eq!(playhead_snap_ends_parts("playhead-snap list first"), Some(Ok((None, None, Some(Look::List), None, Some(false)))));
        assert_eq!(playhead_snap_ends_parts("playhead-snap last marker list"), Some(Ok((m, None, Some(Look::List), None, Some(true)))));
        assert_eq!(playhead_snap_ends_parts("playhead-snap first count"), Some(Err("first count")));
        assert_eq!(playhead_snap_ends_parts("playhead-snap count last marker"), Some(Err("count last marker")));
        assert_eq!(playhead_snap_ends_parts("playhead-snap list first later"), Some(Err("list first later")));
        assert_eq!(playhead_snap_ends_parts("playhead-snap list last 2"), Some(Err("list last 2")));
        assert_eq!(playhead_snap_ends_parts("playhead-snap list first list"), Some(Err("list first list")));
        let mut s = EditorState::new(tl.clone());
        s.selection = None;
        s.set.clear();
        s.seek(17);
        assert_eq!(s.playhead_snap_list_item(10), "00:00:00:10 clip edge");
        assert_eq!(s.playhead_snap_list_ends_text(None, None, Some(false)), "playhead-snap list first: earlier 00:00:00:00 clip edge");
        assert_eq!(s.playhead_snap_list_ends_text(m, None, Some(true)), "playhead-snap list last marker: later 00:00:00:22 marker M2");
        assert_eq!(s.playhead_snap_list_ends_text(None, None, Some(true)), "playhead-snap list last: later 00:00:01:10 clip edge");
        assert_eq!(s.playhead_snap_list_ends_text(Some(Snap::Selection), None, Some(false)), "playhead-snap list first selection: no selected clip edge");
        assert_eq!(s.playhead_snap_list_ends_text(m, None, None), s.playhead_snap_list_text(m, None), "no end: the list fn");
        assert_eq!(s.verb("playhead-snap list first"), Some(Ok(())));
        assert_eq!(s.playhead, 17, "list does not move the playhead");
        assert_eq!(s.verb("playhead-snap marker last list"), Some(Ok(())));
        assert_eq!(s.playhead, 17);
        s.seek(22);
        assert_eq!(s.playhead_snap_list_ends_text(m, None, Some(true)), "playhead-snap list last marker: on marker M2");
        assert_eq!(s.timeline, tl);
        assert_eq!(s.undo_depth(), 0, "a view word is no undo step");
    }
}
