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
        let ph = self.playhead; if let Some(r) = self.marker_join_here_verb(v) { return Some(r); } if let Some(r) = self.marker_split_here_verb(v) { return Some(r); } if let Some(r) = self.marker_trim_here_verb(v) { return Some(r); } if let Some(r) = self.size_verb(v) { return Some(r); } if let Some(r) = self.look_verb(v) { return Some(r); } if let Some(r) = self.marker_verb(v) { return Some(r); } if let Some(r) = self.jump_verb(v) { return Some(r); } if let Some(r) = self.marker_style_verb(v) { return Some(r); } if let Some(r) = self.marker_clips_verb(v) { return Some(r); } if let Some(r) = self.marker_selection_verb(v) { return Some(r); } if let Some(r) = self.marker_clear_marks_verb(v) { return Some(r); } if let Some(r) = self.marker_keep_marks_verb(v) { return Some(r); } if let Some(r) = self.marker_trim_marks_verb(v) { return Some(r); } // STRIAMARKERJOINHERE (SR9587): `marker-join-here` (file tail); STRIAMARKERSPLITHERE (SR9568): `marker-split-here` (file tail); STRIAMARKERTRIMMARKS (SR9512): `marker-trim-marks` (file tail); STRIAMARKERKEEPMARKS (SR9479): `marker-keep-marks` (file tail); STRIAMARKERCLEARMARKS (SR9457): `marker-clear-marks` (file tail); STRIAMARKERSELECTION (SR9418): `marker-selection` (file tail); STRIAMARKERCLIPS (SR9396): `marker-clips` (file tail); STRIAMARKERJUMPKEYSNEXT (SR984): `marker colour` / `marker range` (file tail); NLETRANSITIONFACE (SR691): `kind` / `ease` (file tail); NLESIZEPOLICYUI (SR402): the `size` words (file tail)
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
        let mut v: Vec<i64> = self.set.iter().filter_map(|&(t, i)| self.timeline.tracks.get(t).and_then(|tr| tr.clips.get(i)).map(|c| c.at)).collect();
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

// ---- STRIAMARKERCLEARMARKS (LEDGER SR9457): marker-clear-marks removes every marker inside the export marks (named tail block) ----
// `marker-clear-marks` removes every marker whose tick lies inside the export marks (in inclusive, out exclusive: the
// export range `in..out`), each through THE one marker delete op `Timeline::unmark`, on ONE working value, with ONE
// `commit` (the loop shape of SR9418's `mark_starts`). Refused by name, neither commits: the in or the out mark unset
// `EditError::NoMarks`; no marker inside the marks `EditError::Marker`.

/// STRIAMARKERCLEARMARKS (SR9457): `marker-clear-marks` (trimmed).
pub fn marker_clear_marks_word(v: &str) -> bool {
    v.trim() == "marker-clear-marks"
}

impl EditorState {
    /// STRIAMARKERCLEARMARKS (SR9457): every marker inside the marks (`in <= at < out`; STRIAMARKERKEEPMARKS (SR9479): or outside them, `inside` false) removed through [`Timeline::unmark`] on one
    /// working value, then ONE commit; the count removed. Refused: a mark unset (`NoMarks`); none on that side (`Marker`).
    pub fn marker_remove_marks(&mut self, inside: bool) -> Result<usize, EditError> { // STRIAMARKERKEEPMARKS (SR9479): the side to remove
        let (Some(a), Some(b)) = self.timeline.marks else {
            return Err(EditError::NoMarks);
        };
        let ats: Vec<i64> = self.timeline.markers.iter().filter(|m| marker_side(m, a, b) == Some(inside)).map(|m| m.at).collect(); // STRIAMARKERKEEPMARKS (SR9479): inside or outside; STRIAMARKERMARKSRANGES (SR9495): a range marker by its whole span, a straddler on neither side (file tail)
        if ats.is_empty() {
            return Err(EditError::Marker);
        }
        let mut tl = self.timeline.clone();
        for &at in &ats {
            tl = tl.unmark(at).ok_or(EditError::Marker)?;
        }
        self.commit(tl);
        Ok(ats.len())
    }
    /// STRIAMARKERCLEARMARKS (SR9457): the word of [`EditorState::verb`]; `None` for any other word.
    fn marker_clear_marks_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        if !marker_clear_marks_word(v) {
            return None;
        }
        Some(self.marker_clear_marks().map(|_| ()))
    }
}

#[cfg(test)]
mod striamarkerclearmarks_tests {
    use super::*;
    use crate::{Kind, Timeline};

    fn st() -> EditorState {
        let mut tl = Timeline::new(25);
        tl.add_track(Kind::Video);
        for (at, name) in [(0, "A"), (10, "B"), (20, "C"), (30, "D")] {
            tl = tl.mark(at, name).unwrap();
        }
        EditorState::new(tl)
    }

    /// STRIAMARKERCLEARMARKS M3: marks (10, 30) remove the markers at 10 and 20 (in inclusive, out exclusive) in ONE
    /// undo step; 0 and 30 stay; again refuses `Marker` with no commit; undo brings both back.
    #[test]
    fn striamarkerclearmarks_removes_inside_once() {
        let mut s = st();
        s.set_marks((Some(10), Some(30))).unwrap();
        let depth = s.undo_depth();
        assert_eq!(s.verb("marker-clear-marks"), Some(Ok(())));
        let got: Vec<i64> = s.timeline.markers.iter().map(|m| m.at).collect();
        assert_eq!(got, alloc::vec![0, 30]);
        assert_eq!(s.undo_depth(), depth + 1);
        assert_eq!(s.verb("marker-clear-marks"), Some(Err(EditError::Marker)));
        assert_eq!(s.undo_depth(), depth + 1, "a refusal commits nothing");
        s.undo();
        assert_eq!(s.timeline.markers.len(), 4);
    }

    /// STRIAMARKERCLEARMARKS M3: no marks, or one mark, refuses `NoMarks` with no commit; one marker inside counts 1;
    /// the word trims.
    #[test]
    fn striamarkerclearmarks_refusals_and_word() {
        let mut s = st();
        assert_eq!(s.marker_clear_marks(), Err(EditError::NoMarks));
        s.set_marks((Some(5), None)).unwrap();
        let depth = s.undo_depth();
        assert_eq!(s.marker_clear_marks(), Err(EditError::NoMarks));
        assert_eq!(s.undo_depth(), depth);
        s.set_marks((Some(5), Some(15))).unwrap();
        assert_eq!(s.marker_clear_marks(), Ok(1));
        assert!(s.timeline.marker_at(10).is_none() && s.timeline.marker_at(0).is_some());
        assert!(!marker_clear_marks_word("marker-clear") && marker_clear_marks_word(" marker-clear-marks "));
    }
}

// ---- STRIAMARKERKEEPMARKS (LEDGER SR9479): marker-keep-marks removes every marker outside the export marks (named tail block) ----
// `marker-keep-marks` removes every marker whose tick lies OUTSIDE the export marks (before the in mark, or at or after the
// out mark) and keeps the ones inside, through the parent's ONE removal walk `EditorState::marker_remove_marks` with
// `inside` false: one working value, `Timeline::unmark` per tick, ONE `commit`. Refused by name, neither commits: a mark
// unset `EditError::NoMarks`; no marker outside the marks `EditError::Marker`. `marker_clear_marks` keeps its name as the
// walk with `inside` true.

impl EditorState {
    /// STRIAMARKERCLEARMARKS (SR9457) under its old name: [`EditorState::marker_remove_marks`] with `inside` true.
    pub fn marker_clear_marks(&mut self) -> Result<usize, EditError> {
        self.marker_remove_marks(true)
    }
}

/// STRIAMARKERKEEPMARKS (SR9479): `marker-keep-marks` (trimmed).
pub fn marker_keep_marks_word(v: &str) -> bool {
    v.trim() == "marker-keep-marks"
}

impl EditorState {
    /// STRIAMARKERKEEPMARKS (SR9479): every marker outside the marks (`at < in` or `at >= out`) removed through the one
    /// walk [`EditorState::marker_remove_marks`] (one commit); the count removed. Refused: `NoMarks`; none outside `Marker`.
    pub fn marker_keep_marks(&mut self) -> Result<usize, EditError> {
        self.marker_remove_marks(false)
    }
    /// STRIAMARKERKEEPMARKS (SR9479): the word of [`EditorState::verb`]; `None` for any other word.
    fn marker_keep_marks_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        if !marker_keep_marks_word(v) {
            return None;
        }
        Some(self.marker_keep_marks().map(|_| ()))
    }
}

#[cfg(test)]
mod striamarkerkeepmarks_tests {
    use super::*;
    use crate::{Kind, Timeline};

    fn st() -> EditorState {
        let mut tl = Timeline::new(25);
        tl.add_track(Kind::Video);
        for (at, name) in [(0, "A"), (10, "B"), (20, "C"), (30, "D")] {
            tl = tl.mark(at, name).unwrap();
        }
        EditorState::new(tl)
    }

    /// STRIAMARKERKEEPMARKS M3: marks (10, 30) remove the markers at 0 and 30 (out exclusive: 30 is outside) in ONE undo
    /// step; 10 and 20 stay; again refuses `Marker` with no commit; undo brings both back.
    #[test]
    fn striamarkerkeepmarks_removes_outside_once() {
        let mut s = st();
        s.set_marks((Some(10), Some(30))).unwrap();
        let depth = s.undo_depth();
        assert_eq!(s.verb("marker-keep-marks"), Some(Ok(())));
        let got: Vec<i64> = s.timeline.markers.iter().map(|m| m.at).collect();
        assert_eq!(got, alloc::vec![10, 20]);
        assert_eq!(s.undo_depth(), depth + 1);
        assert_eq!(s.verb("marker-keep-marks"), Some(Err(EditError::Marker)));
        assert_eq!(s.undo_depth(), depth + 1, "a refusal commits nothing");
        s.undo();
        assert_eq!(s.timeline.markers.len(), 4);
    }

    /// STRIAMARKERKEEPMARKS M3: a mark unset refuses `NoMarks` with no commit; one marker outside counts 1; the word trims;
    /// the old name still removes the markers inside through the same walk.
    #[test]
    fn striamarkerkeepmarks_refusals_word_and_clear_wrapper() {
        let mut s = st();
        assert_eq!(s.marker_keep_marks(), Err(EditError::NoMarks));
        s.set_marks((None, Some(15))).unwrap();
        let depth = s.undo_depth();
        assert_eq!(s.marker_keep_marks(), Err(EditError::NoMarks));
        assert_eq!(s.undo_depth(), depth);
        s.set_marks((Some(0), Some(30))).unwrap();
        assert_eq!(s.marker_keep_marks(), Ok(1));
        assert!(s.timeline.marker_at(30).is_none() && s.timeline.marker_at(0).is_some());
        assert_eq!(s.marker_clear_marks(), Ok(3));
        assert!(s.timeline.markers.is_empty());
        assert!(!marker_keep_marks_word("marker-keep") && marker_keep_marks_word(" marker-keep-marks "));
    }
}

// ---- STRIAMARKERMARKSRANGES (LEDGER SR9495): range markers judged by their whole span (named tail block) ----
// `marker-clear-marks` / `marker-keep-marks` judge a range marker (`len > 0`, span `at..at+len`, end exclusive) by its
// whole span against the export marks `in..out` (out exclusive): wholly inside is inside, wholly outside is outside, and
// one that straddles a mark is on NEITHER side, so neither word removes it. A point marker (`len == 0`) is judged by its
// tick as before. [`marker_side`] is the ONE rule; the parent's walk `EditorState::marker_remove_marks` filters on it and
// [`EditorState::marker_straddles`] counts the straddlers for the face's note and refusal.

/// STRIAMARKERMARKSRANGES (SR9495): the side of the marks `a..b` that marker `m` lies on: `Some(true)` inside,
/// `Some(false)` outside, `None` when a range marker straddles a mark. A point marker: `Some(a <= at && at < b)`.
pub fn marker_side(m: &crate::Marker, a: i64, b: i64) -> Option<bool> {
    if m.len <= 0 {
        return Some(a <= m.at && m.at < b);
    }
    let end = m.at + m.len;
    if a <= m.at && end <= b {
        Some(true)
    } else if end <= a || m.at >= b {
        Some(false)
    } else {
        None
    }
}

impl EditorState {
    /// STRIAMARKERMARKSRANGES (SR9495): how many markers straddle a mark ([`marker_side`] `None`); 0 when a mark is
    /// unset. Read-only.
    pub fn marker_straddles(&self) -> usize {
        let (Some(a), Some(b)) = self.timeline.marks else {
            return 0;
        };
        self.timeline.markers.iter().filter(|m| marker_side(m, a, b).is_none()).count()
    }
}

#[cfg(test)]
mod striamarkermarksranges_tests {
    use super::*;
    use crate::{Kind, Marker, Timeline};

    fn m(at: i64, len: i64) -> Marker {
        Marker { at, name: "M".into(), colour: 0, len }
    }

    /// STRIAMARKERMARKSRANGES M3: a point marker keeps the tick rule; a range marker is inside only wholly inside,
    /// outside only wholly outside (touching a mark from outside counts outside), else it straddles.
    #[test]
    fn striamarkermarksranges_side_rule() {
        let (a, b) = (10, 30);
        assert_eq!((marker_side(&m(10, 0), a, b), marker_side(&m(29, 0), a, b), marker_side(&m(30, 0), a, b), marker_side(&m(9, 0), a, b)), (Some(true), Some(true), Some(false), Some(false)));
        assert_eq!(marker_side(&m(10, 20), a, b), Some(true), "exactly the marks is inside");
        assert_eq!(marker_side(&m(12, 5), a, b), Some(true));
        assert_eq!(marker_side(&m(0, 10), a, b), Some(false), "ends at in: outside");
        assert_eq!(marker_side(&m(30, 5), a, b), Some(false), "starts at out: outside");
        assert_eq!(marker_side(&m(5, 6), a, b), None, "crosses in");
        assert_eq!(marker_side(&m(25, 6), a, b), None, "crosses out");
        assert_eq!(marker_side(&m(0, 40), a, b), None, "covers both marks");
    }

    /// STRIAMARKERMARKSRANGES M3: neither word removes a straddler; each removes its own side in ONE commit; the
    /// straddler count reads 0 without marks; a refusal when only straddlers remain commits nothing.
    #[test]
    fn striamarkermarksranges_walk_skips_straddlers() {
        let mut tl = Timeline::new(25);
        tl.add_track(Kind::Video);
        for (at, name) in [(0, "A"), (5, "B"), (12, "C"), (40, "D")] {
            tl = tl.mark(at, name).unwrap();
        }
        let tl = tl.range_marker(5, 10).unwrap().range_marker(12, 4).unwrap();
        let mut s = EditorState::new(tl);
        assert_eq!(s.marker_straddles(), 0, "no marks, no straddler");
        s.set_marks((Some(10), Some(30))).unwrap();
        assert_eq!(s.marker_straddles(), 1, "B 5..15 crosses in");
        let depth = s.undo_depth();
        assert_eq!(s.marker_clear_marks(), Ok(1), "C 12..16 is inside");
        assert_eq!(s.marker_keep_marks(), Ok(2), "A and D are outside");
        let got: alloc::vec::Vec<i64> = s.timeline.markers.iter().map(|m| m.at).collect();
        assert_eq!(got, alloc::vec![5], "the straddler stays");
        assert_eq!(s.undo_depth(), depth + 2);
        assert_eq!(s.marker_clear_marks(), Err(EditError::Marker));
        assert_eq!(s.marker_keep_marks(), Err(EditError::Marker));
        assert_eq!((s.undo_depth(), s.marker_straddles()), (depth + 2, 1));
    }
}

// ---- STRIAMARKERTRIMMARKS (LEDGER SR9512): marker-trim-marks shortens the straddling range markers to the marks (named tail block) ----
// `marker-trim-marks` shortens every range marker that straddles an export mark (the parent's ONE rule [`marker_side`]
// `None`) so it lies inside the marks `in..out`: a marker starting before `in` is moved to start at `in` with its length
// cut by the same amount, one reaching past `out` has its length cut to end at `out` (one straddling both gets both).
// Only the existing marker ops change it: `Timeline::range_marker` where the start does not move; `Timeline::unmark`,
// `Timeline::mark` (name kept), `Timeline::colour_marker` (colour kept, called only when not 0) and
// `Timeline::range_marker` where it moves; all on one working value, then ONE `commit`. A moved marker whose new start
// already holds a marker (on the working value, tick order) is left alone and counted apart. Refused by name, neither
// commits: a mark unset `EditError::NoMarks`; no straddler, or every straddler left, `EditError::Marker`.

/// STRIAMARKERTRIMMARKS (SR9512): `marker-trim-marks` (trimmed).
pub fn marker_trim_marks_word(v: &str) -> bool {
    v.trim() == "marker-trim-marks"
}

/// STRIAMARKERTRIMHERESTART (SR9547): THE marker start move, lifted from `marker_trim_marks` (both it and
/// `EditorState::marker_trim_here` call it): `m` taken off its tick and set at `at` (name kept, colour kept when not 0)
/// with length `len`, through `Timeline::unmark` / `mark` / `colour_marker` / `range_marker` on `tl`. The caller checks
/// `at` is free.
fn marker_move(tl: &Timeline, m: &crate::Marker, at: i64, len: i64) -> Result<Timeline, EditError> {
    marker_place(&tl.unmark(m.at).ok_or(EditError::Marker)?, at, &m.name, m.colour, len) // STRIAMARKERSPLITHERE (SR9568): the placing lines lifted into `marker_place`
}

/// STRIAMARKERSPLITHERE (SR9568): THE marker placing, lifted from `marker_move` (both it and
/// `EditorState::marker_split_here` call it): a marker `name` set at the free tick `at`, coloured `colour` when not 0,
/// spanning `len`, through `Timeline::mark` / `colour_marker` / `range_marker` on `tl`. The caller checks `at` is free.
fn marker_place(tl: &Timeline, at: i64, name: &str, colour: u8, len: i64) -> Result<Timeline, EditError> {
    let tl = tl.mark(at, name)?;
    let tl = if colour != 0 { tl.colour_marker(at, colour).ok_or(EditError::Marker)? } else { tl };
    tl.range_marker(at, len).ok_or(EditError::Marker)
}

impl EditorState {
    /// STRIAMARKERTRIMMARKS (SR9512): every straddling range marker shortened to the marks (one commit); `(trimmed,
    /// left)`, `left` counting the markers whose new start is taken. Refused: `NoMarks`; nothing trimmed `Marker`.
    pub fn marker_trim_marks(&mut self) -> Result<(usize, usize), EditError> {
        let (Some(a), Some(b)) = self.timeline.marks else {
            return Err(EditError::NoMarks);
        };
        let straddlers: Vec<crate::Marker> = self.timeline.markers.iter().filter(|m| marker_side(m, a, b).is_none()).cloned().collect();
        if straddlers.is_empty() {
            return Err(EditError::Marker);
        }
        let mut tl = self.timeline.clone();
        let (mut trimmed, mut left) = (0usize, 0usize);
        for m in &straddlers {
            let at = m.at.max(a);
            let len = (m.at + m.len).min(b) - at;
            if at == m.at {
                tl = tl.range_marker(at, len).ok_or(EditError::Marker)?;
            } else {
                if tl.marker_at(at).is_some() {
                    left += 1;
                    continue;
                }
                tl = marker_move(&tl, m, at, len)?; // STRIAMARKERTRIMHERESTART (SR9547): the move lifted into `marker_move`
            }
            trimmed += 1;
        }
        if trimmed == 0 {
            return Err(EditError::Marker);
        }
        self.commit(tl);
        Ok((trimmed, left))
    }
    /// STRIAMARKERTRIMMARKS (SR9512): the word of [`EditorState::verb`]; `None` for any other word.
    fn marker_trim_marks_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        if !marker_trim_marks_word(v) {
            return None;
        }
        Some(self.marker_trim_marks().map(|_| ()))
    }
}

#[cfg(test)]
mod striamarkertrimmarks_tests {
    use super::*;
    use crate::{Kind, Timeline};

    fn spans(s: &EditorState) -> Vec<(i64, i64)> {
        s.timeline.markers.iter().map(|m| (m.at, m.len)).collect()
    }

    /// STRIAMARKERTRIMMARKS M3: marks 10..30: B 5..15 crosses in -> 10..15, D 25..35 crosses out -> 25..30, E 2..40
    /// (moved below) crosses both -> 10..30 only when 10 is free; name and colour kept; ONE undo step; undo restores.
    #[test]
    fn striamarkertrimmarks_trims_both_sides_once() {
        let mut tl = Timeline::new(25);
        tl.add_track(Kind::Video);
        for (at, name) in [(0, "A"), (5, "B"), (12, "C"), (25, "D")] {
            tl = tl.mark(at, name).unwrap();
        }
        let tl = tl.range_marker(5, 10).unwrap().colour_marker(5, 3).unwrap().range_marker(12, 4).unwrap().range_marker(25, 10).unwrap();
        let mut s = EditorState::new(tl);
        s.set_marks((Some(10), Some(30))).unwrap();
        let tl0 = s.timeline.clone();
        let depth = s.undo_depth();
        assert_eq!(s.marker_trim_marks(), Ok((2, 0)));
        assert_eq!(spans(&s), alloc::vec![(0, 0), (10, 5), (12, 4), (25, 5)]);
        let b = s.timeline.marker_at(10).unwrap();
        assert_eq!((b.name.as_str(), b.colour), ("B", 3), "name and colour kept");
        assert_eq!(s.undo_depth(), depth + 1);
        assert_eq!(s.marker_straddles(), 0);
        s.undo();
        assert_eq!(s.timeline, tl0);
        let mut tl = Timeline::new(25);
        tl.add_track(Kind::Video);
        let tl = tl.mark(2, "E").unwrap().range_marker(2, 38).unwrap();
        let mut s = EditorState::new(tl);
        s.set_marks((Some(10), Some(30))).unwrap();
        assert_eq!(s.verb("marker-trim-marks"), Some(Ok(())));
        assert_eq!(spans(&s), alloc::vec![(10, 20)], "both sides cut");
    }

    /// STRIAMARKERTRIMMARKS M3: no marks `NoMarks`; no straddler `Marker`; a moved marker whose new start is taken is
    /// left and counted; every straddler left refuses `Marker`; no refusal commits; the word trims.
    #[test]
    fn striamarkertrimmarks_taken_start_and_refusals() {
        let mut tl = Timeline::new(25);
        tl.add_track(Kind::Video);
        for (at, name) in [(4, "A"), (6, "B"), (10, "C"), (25, "D")] {
            tl = tl.mark(at, name).unwrap();
        }
        let tl = tl.range_marker(4, 10).unwrap().range_marker(6, 10).unwrap();
        let mut s = EditorState::new(tl);
        assert_eq!(s.marker_trim_marks(), Err(EditError::NoMarks));
        s.set_marks((Some(20), Some(40))).unwrap();
        let depth = s.undo_depth();
        assert_eq!(s.marker_trim_marks(), Err(EditError::Marker), "no straddler");
        assert_eq!(s.undo_depth(), depth);
        s.set_marks((Some(10), Some(40))).unwrap();
        let depth = s.undo_depth();
        assert_eq!(s.marker_trim_marks(), Err(EditError::Marker), "10 holds C: both straddlers left");
        assert_eq!((s.undo_depth(), s.marker_straddles()), (depth, 2));
        s.set_marks((Some(8), Some(40))).unwrap();
        let depth = s.undo_depth();
        assert_eq!(s.marker_trim_marks(), Ok((1, 1)), "A 4..14 -> 8..14; B 6..16 wants 8, now taken");
        assert_eq!(spans(&s), alloc::vec![(6, 10), (8, 6), (10, 0), (25, 0)]);
        assert_eq!((s.undo_depth(), s.marker_straddles()), (depth + 1, 1));
        assert!(!marker_trim_marks_word("marker-trim") && marker_trim_marks_word(" marker-trim-marks "));
    }
}

// ---- STRIAMARKERTRIMHERE (LEDGER SR9529): marker-trim-here ends the covering range marker at the playhead (named tail block) ----
// `marker-trim-here` ends the range marker that covers the playhead AT the playhead: covering is `len > 0 && at <= ph
// && ph < at + len` (the span end exclusive, the parent chain's [`marker_side`] rule). Of several covering markers the
// one that starts latest is chosen ([`EditorState::marker_covering`], THE one selection rule the face's note reads too).
// Only `Timeline::range_marker(at, ph - at)` changes it (start, name and colour kept), then ONE `commit`. Refused by
// `EditError::Marker`, neither commits: no range marker covers the playhead; the chosen marker starts AT the playhead (a
// zero-length result would turn it into a point marker).

/// STRIAMARKERTRIMHERE (SR9529): `marker-trim-here` (trimmed). STRIAMARKERTRIMHERESTART (SR9547): the side it names:
/// `Some(false)` bare or `end` (end at the playhead), `Some(true)` `start` (begin at the playhead), `None` otherwise.
pub fn marker_trim_here_word(v: &str) -> Option<bool> {
    let mut w = v.split_ascii_whitespace();
    match (w.next(), w.next(), w.next()) { (Some("marker-trim-here"), None | Some("end"), None) => Some(false), (Some("marker-trim-here"), Some("start"), None) => Some(true), _ => None }
}

impl EditorState {
    /// STRIAMARKERTRIMHERE (SR9529): the range marker covering the playhead that starts latest (cloned) and how many
    /// range markers cover the playhead; `None` when none does. Read-only.
    pub fn marker_covering(&self) -> Option<(crate::Marker, usize)> {
        let ph = self.playhead;
        let (last, n) = self.timeline.markers.iter().filter(|m| m.len > 0 && m.at <= ph && ph < m.at + m.len).fold((None, 0usize), |(_, n), m| (Some(m), n + 1));
        last.map(|m: &crate::Marker| (m.clone(), n))
    }
    /// STRIAMARKERTRIMHERE (SR9529): the covering range marker ([`EditorState::marker_covering`]) ended at the playhead
    /// (ONE commit). Refused `EditError::Marker`: none covers, or it starts at the playhead.
    /// STRIAMARKERTRIMHERESTART (SR9547): `start` begins it at the playhead instead (end, name, colour kept) through
    /// [`marker_move`]; also refused when another marker already sits at the playhead.
    pub fn marker_trim_here(&mut self, start: bool) -> Result<(), EditError> {
        let (m, _) = self.marker_covering().ok_or(EditError::Marker)?;
        let ph = self.playhead;
        if m.at == ph {
            return Err(EditError::Marker);
        }
        let tl = if start { if self.timeline.marker_at(ph).is_some() { return Err(EditError::Marker); } marker_move(&self.timeline, &m, ph, m.at + m.len - ph)? } else { self.timeline.range_marker(m.at, ph - m.at).ok_or(EditError::Marker)? }; // STRIAMARKERTRIMHERESTART (SR9547): the side
        self.commit(tl);
        Ok(())
    }
    /// STRIAMARKERTRIMHERE (SR9529): the word of [`EditorState::verb`]; `None` for any other word.
    fn marker_trim_here_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let start = marker_trim_here_word(v)?; // STRIAMARKERTRIMHERESTART (SR9547): the side
        Some(self.marker_trim_here(start))
    }
}

#[cfg(test)]
mod striamarkertrimhere_tests {
    use super::*;
    use crate::{Kind, Timeline};

    fn spans(s: &EditorState) -> alloc::vec::Vec<(i64, i64)> {
        s.timeline.markers.iter().map(|m| (m.at, m.len)).collect()
    }

    /// STRIAMARKERTRIMHERE M3: B 5..15 coloured, playhead 8 -> B 5..8, name and colour kept, ONE undo step, undo
    /// restores; with B 5..15 and C 7..17 both covering 9, C (the latest start) is trimmed to 7..9 and B is kept.
    #[test]
    fn striamarkertrimhere_ends_at_playhead_once() {
        let mut tl = Timeline::new(25);
        tl.add_track(Kind::Video);
        let tl = tl.mark(0, "A").unwrap().mark(5, "B").unwrap().range_marker(5, 10).unwrap().colour_marker(5, 3).unwrap();
        let mut s = EditorState::new(tl);
        s.playhead = 8;
        let tl0 = s.timeline.clone();
        let depth = s.undo_depth();
        assert_eq!(s.marker_covering().map(|(m, n)| (m.at, n)), Some((5, 1)));
        assert_eq!(s.verb("marker-trim-here"), Some(Ok(())));
        assert_eq!(spans(&s), alloc::vec![(0, 0), (5, 3)]);
        let b = s.timeline.marker_at(5).unwrap();
        assert_eq!((b.name.as_str(), b.colour), ("B", 3), "name and colour kept");
        assert_eq!(s.undo_depth(), depth + 1);
        assert!(s.undo());
        assert_eq!(s.timeline, tl0);
        let mut tl = Timeline::new(25);
        tl.add_track(Kind::Video);
        let tl = tl.mark(5, "B").unwrap().mark(7, "C").unwrap().range_marker(5, 10).unwrap().range_marker(7, 10).unwrap();
        let mut s = EditorState::new(tl);
        s.playhead = 9;
        assert_eq!(s.marker_covering().map(|(m, n)| (m.name, n)), Some((alloc::string::String::from("C"), 2)));
        assert_eq!(s.marker_trim_here(false), Ok(()));
        assert_eq!(spans(&s), alloc::vec![(5, 10), (7, 2)], "the latest start trimmed");
    }

    /// STRIAMARKERTRIMHERE M3: a point marker only, a playhead at a range marker's end (exclusive), past it, and ON its
    /// start all refuse `Marker`; no refusal commits; the word is trimmed and exact.
    #[test]
    fn striamarkertrimhere_refusals() {
        let mut tl = Timeline::new(25);
        tl.add_track(Kind::Video);
        let tl = tl.mark(2, "P").unwrap().mark(5, "B").unwrap().range_marker(5, 10).unwrap();
        let mut s = EditorState::new(tl);
        let depth = s.undo_depth();
        for ph in [2, 15, 20, 0] {
            s.playhead = ph;
            assert_eq!(s.marker_covering(), None, "{ph}");
            assert_eq!(s.marker_trim_here(false), Err(EditError::Marker), "{ph}");
        }
        s.playhead = 5;
        assert_eq!(s.marker_covering().map(|(m, n)| (m.at, n)), Some((5, 1)));
        assert_eq!(s.verb("marker-trim-here"), Some(Err(EditError::Marker)), "on the start");
        assert_eq!(s.undo_depth(), depth, "no refusal commits");
        assert_eq!(spans(&s), alloc::vec![(2, 0), (5, 10)]);
        assert!(marker_trim_here_word("marker-trim").is_none() && marker_trim_here_word(" marker-trim-here ") == Some(false));
    }
}

// ---- STRIAMARKERTRIMHERESTART (LEDGER SR9547): marker-trim-here start begins the covering range marker at the playhead (named tail block) ----
// `marker-trim-here start` is the parent's ONE fn `EditorState::marker_trim_here(true)`: the marker `marker_covering`
// picks moves to start at the playhead (end, name, colour kept) through SR9512's lifted `marker_move`, ONE commit.

#[cfg(test)]
mod striamarkertrimherestart_tests {
    use super::*;
    use crate::{Kind, Timeline};

    fn spans(s: &EditorState) -> Vec<(i64, i64)> {
        s.timeline.markers.iter().map(|m| (m.at, m.len)).collect()
    }

    /// STRIAMARKERTRIMHERESTART M3: B 5..15 colour 3, playhead 8: `start` -> B 8..15, name and colour kept, ONE undo
    /// step, undo restores; `end` does what the bare word does (B 5..8).
    #[test]
    fn striamarkertrimherestart_moves_start_once() {
        let mut tl = Timeline::new(25);
        tl.add_track(Kind::Video);
        let tl = tl.mark(0, "A").unwrap().mark(5, "B").unwrap().range_marker(5, 10).unwrap().colour_marker(5, 3).unwrap();
        let mut s = EditorState::new(tl);
        s.playhead = 8;
        let tl0 = s.timeline.clone();
        let depth = s.undo_depth();
        assert_eq!(s.verb("marker-trim-here start"), Some(Ok(())));
        assert_eq!(spans(&s), alloc::vec![(0, 0), (8, 7)]);
        let b = s.timeline.marker_at(8).unwrap();
        assert_eq!((b.name.as_str(), b.colour), ("B", 3), "name and colour kept");
        assert_eq!(s.undo_depth(), depth + 1);
        assert!(s.undo());
        assert_eq!(s.timeline, tl0);
        assert_eq!(s.verb("marker-trim-here end"), Some(Ok(())));
        assert_eq!(spans(&s), alloc::vec![(0, 0), (5, 3)], "end is the bare word");
    }

    /// STRIAMARKERTRIMHERESTART M3: on the start and with a point marker at the playhead inside B both refuse
    /// `Marker` and commit nothing; the word parse takes bare / end / start only.
    #[test]
    fn striamarkertrimherestart_refusals() {
        let mut tl = Timeline::new(25);
        tl.add_track(Kind::Video);
        let tl = tl.mark(5, "B").unwrap().range_marker(5, 10).unwrap().mark(8, "P").unwrap();
        let mut s = EditorState::new(tl);
        let depth = s.undo_depth();
        s.playhead = 5;
        assert_eq!(s.marker_trim_here(true), Err(EditError::Marker), "on the start");
        s.playhead = 8;
        assert_eq!(s.verb("marker-trim-here start"), Some(Err(EditError::Marker)), "taken tick");
        assert_eq!(s.undo_depth(), depth, "no refusal commits");
        assert_eq!(spans(&s), alloc::vec![(5, 10), (8, 0)]);
        assert_eq!(marker_trim_here_word("marker-trim-here"), Some(false));
        assert_eq!(marker_trim_here_word(" marker-trim-here  end "), Some(false));
        assert_eq!(marker_trim_here_word(" marker-trim-here  start "), Some(true));
        assert_eq!(marker_trim_here_word("marker-trim-here sideways"), None);
        assert_eq!(marker_trim_here_word("marker-trim-here start x"), None);
        assert_eq!(s.verb("marker-trim-here sideways"), None, "not taken by the editor");
    }

    /// STRIAMARKERTRIMHERESTART M3: `marker-trim-marks` after the lift: E 2..40 coloured 5, marks 10..30 -> E 10..30,
    /// name and colour kept.
    #[test]
    fn striamarkertrimherestart_trim_marks_unchanged_by_lift() {
        let mut tl = Timeline::new(25);
        tl.add_track(Kind::Video);
        let mut tl = tl.mark(2, "E").unwrap().range_marker(2, 38).unwrap().colour_marker(2, 5).unwrap();
        tl.marks = (Some(10), Some(30));
        let mut s = EditorState::new(tl);
        assert_eq!(s.marker_trim_marks(), Ok((1, 0)));
        assert_eq!(spans(&s), alloc::vec![(10, 20)]);
        let e = s.timeline.marker_at(10).unwrap();
        assert_eq!((e.name.as_str(), e.colour), ("E", 5));
    }
}

// ---- STRIAMARKERSPLITHERE (LEDGER SR9568): marker-split-here cuts the covering range marker in two at the playhead (named tail block) ----
// `marker-split-here` cuts the range marker that covers the playhead (THE read fn `EditorState::marker_covering`) into
// two at the playhead: the first keeps its start, name and colour and ends at the playhead (THE range op
// `Timeline::range_marker`); the second begins at the playhead, runs to the old end, keeps the colour and is named by THE
// auto-name rule `Timeline::marker_name` (read on the working value), placed through SR9547's lifted `marker_place`;
// all on one working value, then ONE `commit`. Refused `EditError::Marker`, nothing committed: none covers, the playhead
// on the marker's start, another marker already at the playhead.

/// STRIAMARKERSPLITHERE (SR9568): `marker-split-here` (trimmed).
pub fn marker_split_here_word(v: &str) -> Option<Option<Result<i64, core::num::ParseIntError>>> { // STRIAMARKERSPLITEVEN (SR9603): None not the word, Some(None) bare, Some(Some(count)) `marker-split-here <n>`
    let t = v.trim(); if t == "marker-split-here" { return Some(None); } let rest = t.strip_prefix("marker-split-here")?; rest.starts_with(char::is_whitespace).then(|| Some(rest.trim().parse::<i64>())) // STRIAMARKERSPLITEVEN (SR9603): the word fn parses the count
}

impl EditorState {
    /// STRIAMARKERSPLITHERE (SR9568): the covering range marker cut in two at the playhead (ONE commit). Refused
    /// `EditError::Marker`: none covers, it starts at the playhead, or a marker already sits at the playhead.
    pub fn marker_split_here(&mut self, n: Option<i64>) -> Result<(), EditError> { // STRIAMARKERSPLITEVEN (SR9603): `Some(n)` cuts into n equal parts (file tail)
        let (m, _) = self.marker_covering().ok_or(EditError::Marker)?;
        let ph = self.playhead; if let Some(n) = n { let tl = marker_split_even(&self.timeline, &m, marker_split_ticks(&m, m.len / n.max(1), n))?; self.commit(tl); return Ok(()); } // STRIAMARKERSPLITEVEN (SR9603): the even cut (file tail); STRIAMARKERSPLITLEN (SR9629): the count form computes its part; STRIAMARKERSPLITMARKS (SR9651): the tick fn's list
        if m.at == ph || self.timeline.marker_at(ph).is_some() {
            return Err(EditError::Marker);
        }
        let tl = self.timeline.range_marker(m.at, ph - m.at).ok_or(EditError::Marker)?;
        let name = tl.marker_name();
        let tl = marker_place(&tl, ph, &name, m.colour, m.at + m.len - ph)?;
        self.commit(tl);
        Ok(())
    }
    /// STRIAMARKERSPLITHERE (SR9568): the word of [`EditorState::verb`]; `None` for any other word.
    fn marker_split_here_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        if let Some(all) = marker_split_marks_word(v) { return Some(if all { self.marker_split_marks_all() } else { self.marker_split_marks() }); } if let Some(l) = marker_split_every_word(v) { return Some(l.map_or(Err(EditError::Marker), |l| self.marker_split_every(l))); } if marker_split_here_word(v).is_none() { // STRIAMARKERSPLITMARKS (SR9651): `marker-split-here marks`, first (file tail); STRIAMARKERSPLITMARKSALL (SR9670): `marks all` (file tail); STRIAMARKERSPLITLEN (SR9629): `marker-split-here every <len>` (file tail); STRIAMARKERSPLITEVEN (SR9603): the Option word
            return None;
        }
        Some(match marker_split_here_word(v)? { None => self.marker_split_here(None), Some(Ok(n)) => self.marker_split_here(Some(n)), Some(Err(_)) => Err(EditError::Marker) }) // STRIAMARKERSPLITEVEN (SR9603): the count, a non-number refused
    }
}

#[cfg(test)]
mod striamarkersplithere_tests {
    use super::*;
    use crate::{Kind, Timeline};

    fn cells(s: &EditorState) -> Vec<(i64, i64, alloc::string::String, u8)> {
        s.timeline.markers.iter().map(|m| (m.at, m.len, m.name.clone(), m.colour)).collect()
    }

    /// STRIAMARKERSPLITHERE M3: A at 0, B 5..15 colour 3, playhead 8 -> B 5..8 and M1 8..15, both colour 3, ONE undo
    /// step, undo restores; with a marker named M1 already, the new half is M2 (THE naming rule).
    #[test]
    fn striamarkersplithere_splits_once() {
        let mut tl = Timeline::new(25);
        tl.add_track(Kind::Video);
        let tl = tl.mark(0, "A").unwrap().mark(5, "B").unwrap().range_marker(5, 10).unwrap().colour_marker(5, 3).unwrap();
        let mut s = EditorState::new(tl);
        s.playhead = 8;
        let tl0 = s.timeline.clone();
        let depth = s.undo_depth();
        assert_eq!(s.verb("marker-split-here"), Some(Ok(())));
        assert_eq!(cells(&s), alloc::vec![(0, 0, alloc::string::String::from("A"), 0), (5, 3, alloc::string::String::from("B"), 3), (8, 7, alloc::string::String::from("M1"), 3)]);
        assert_eq!(s.undo_depth(), depth + 1);
        assert!(s.undo());
        assert_eq!(s.timeline, tl0);
        let mut tl = Timeline::new(25);
        tl.add_track(Kind::Video);
        let tl = tl.mark(0, "M1").unwrap().mark(5, "B").unwrap().range_marker(5, 10).unwrap();
        let mut s = EditorState::new(tl);
        s.playhead = 12;
        assert_eq!(s.marker_split_here(None), Ok(()));
        assert_eq!(cells(&s), alloc::vec![(0, 0, alloc::string::String::from("M1"), 0), (5, 7, alloc::string::String::from("B"), 0), (12, 3, alloc::string::String::from("M2"), 0)]);
    }

    /// STRIAMARKERSPLITHERE M3: no cover (point marker, the exclusive end, past it), on the start, and a point marker at
    /// the playhead inside B all refuse `Marker` and commit nothing; the word is exact and trimmed; the lifted
    /// `marker_place` leaves `marker-trim-here start` and `marker_trim_marks` as they were.
    #[test]
    fn striamarkersplithere_refusals() {
        let mut tl = Timeline::new(25);
        tl.add_track(Kind::Video);
        let tl = tl.mark(2, "P").unwrap().mark(5, "B").unwrap().range_marker(5, 10).unwrap().mark(9, "Q").unwrap();
        let mut s = EditorState::new(tl);
        let depth = s.undo_depth();
        for ph in [2, 15, 20, 5, 9] {
            s.playhead = ph;
            assert_eq!(s.marker_split_here(None), Err(EditError::Marker), "{ph}");
        }
        assert_eq!(s.verb("marker-split-here"), Some(Err(EditError::Marker)));
        assert_eq!(s.undo_depth(), depth, "no refusal commits");
        assert!(marker_split_here_word(" marker-split-here ") == Some(None) && matches!(marker_split_here_word("marker-split-here x"), Some(Some(Err(_)))) && marker_split_here_word("marker-split").is_none()); // STRIAMARKERSPLITEVEN (SR9603): the Option word
        assert_eq!(s.verb("marker-split"), None, "not an editor word");
        s.playhead = 7;
        assert_eq!(s.verb("marker-trim-here start"), Some(Ok(())));
        assert_eq!(s.timeline.marker_at(7).map(|m| (m.name.as_str(), m.len)), Some(("B", 8)), "the move after the lift");
        let mut tl = Timeline::new(25);
        tl.add_track(Kind::Video);
        let mut tl = tl.mark(2, "E").unwrap().range_marker(2, 38).unwrap().colour_marker(2, 5).unwrap();
        tl.marks = (Some(10), Some(30));
        let mut s = EditorState::new(tl);
        assert_eq!(s.marker_trim_marks(), Ok((1, 0)));
        assert_eq!(cells(&s), alloc::vec![(10, 20, alloc::string::String::from("E"), 5)]);
    }
}

// ---- STRIAMARKERJOINHERE (LEDGER SR9587): marker-join-here joins the covering range marker with the range marker at its end (named tail block) ----
// `marker-join-here` is the inverse of SR9568's split: the range marker covering the playhead (THE read fn
// `EditorState::marker_covering`) and the range marker that starts exactly where it ends become ONE marker keeping the
// first's start, name and colour and running to the second's end. The second is removed by THE unmark op
// `Timeline::unmark`, the first lengthened by THE range op `Timeline::range_marker`, on one working value, then ONE
// `commit`; the second's name and colour are dropped. Refused `EditError::Marker`, nothing committed: none covers, no
// marker starts at its end, the marker there is a point marker.

/// STRIAMARKERJOINHERE (SR9587): `marker-join-here` (trimmed).
pub fn marker_join_here_word(v: &str) -> bool {
    v.trim() == "marker-join-here"
}

impl EditorState {
    /// STRIAMARKERJOINHERE (SR9587): the covering range marker joined with the range marker starting at its end (ONE
    /// commit). Refused `EditError::Marker`: none covers, no marker starts at its end, or that one is a point marker.
    pub fn marker_join_here(&mut self) -> Result<(), EditError> {
        let (m, _) = self.marker_covering().ok_or(EditError::Marker)?;
        let end = m.at + m.len;
        let next = self.timeline.marker_at(end).cloned().ok_or(EditError::Marker)?;
        if next.len == 0 {
            return Err(EditError::Marker);
        }
        let tl = self.timeline.unmark(end).ok_or(EditError::Marker)?;
        let tl = tl.range_marker(m.at, m.len + next.len).ok_or(EditError::Marker)?;
        self.commit(tl);
        Ok(())
    }
    /// STRIAMARKERJOINHERE (SR9587): the word of [`EditorState::verb`]; `None` for any other word.
    fn marker_join_here_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        if !marker_join_here_word(v) {
            return None;
        }
        Some(self.marker_join_here())
    }
}

#[cfg(test)]
mod striamarkerjoinhere_tests {
    use super::*;
    use crate::{Kind, Timeline};

    fn cells(s: &EditorState) -> Vec<(i64, i64, alloc::string::String, u8)> {
        s.timeline.markers.iter().map(|m| (m.at, m.len, m.name.clone(), m.colour)).collect()
    }

    /// STRIAMARKERJOINHERE M3: B 5..8 colour 3 and C 8..15 colour 4, playhead 6 -> B 5..15 colour 3, C gone, ONE undo
    /// step, undo restores; a split at 8 then a join at 6 gives back the original markers (start, length, name, colour).
    #[test]
    fn striamarkerjoinhere_joins_once() {
        let mut tl = Timeline::new(25);
        tl.add_track(Kind::Video);
        let tl = tl.mark(0, "A").unwrap().mark(5, "B").unwrap().range_marker(5, 3).unwrap().colour_marker(5, 3).unwrap().mark(8, "C").unwrap().range_marker(8, 7).unwrap().colour_marker(8, 4).unwrap();
        let mut s = EditorState::new(tl);
        s.playhead = 6;
        let tl0 = s.timeline.clone();
        let depth = s.undo_depth();
        assert_eq!(s.verb("marker-join-here"), Some(Ok(())));
        assert_eq!(cells(&s), alloc::vec![(0, 0, alloc::string::String::from("A"), 0), (5, 10, alloc::string::String::from("B"), 3)]);
        assert_eq!(s.undo_depth(), depth + 1);
        assert!(s.undo());
        assert_eq!(s.timeline, tl0);
        let mut tl = Timeline::new(25);
        tl.add_track(Kind::Video);
        let tl = tl.mark(0, "A").unwrap().mark(5, "B").unwrap().range_marker(5, 10).unwrap().colour_marker(5, 2).unwrap();
        let mut s = EditorState::new(tl);
        let orig = cells(&s);
        s.playhead = 8;
        assert_eq!(s.marker_split_here(None), Ok(()));
        assert_ne!(cells(&s), orig);
        s.playhead = 6;
        assert_eq!(s.marker_join_here(), Ok(()));
        assert_eq!(cells(&s), orig, "split then join gives back the same markers");
    }

    /// STRIAMARKERJOINHERE M3: no cover, nothing at the covering end (a one-tick gap), and a point marker at the end all
    /// refuse `Marker` and commit nothing; the word is exact and trimmed.
    #[test]
    fn striamarkerjoinhere_refusals() {
        let mut tl = Timeline::new(25);
        tl.add_track(Kind::Video);
        let tl = tl.mark(2, "P").unwrap().mark(5, "B").unwrap().range_marker(5, 5).unwrap().mark(10, "Q").unwrap().mark(20, "D").unwrap().range_marker(20, 5).unwrap().mark(26, "E").unwrap().range_marker(26, 4).unwrap();
        let mut s = EditorState::new(tl);
        let depth = s.undo_depth();
        for ph in [2, 15, 30, 7, 22] {
            s.playhead = ph;
            assert_eq!(s.marker_join_here(), Err(EditError::Marker), "{ph}");
        }
        assert_eq!(s.verb("marker-join-here"), Some(Err(EditError::Marker)));
        assert_eq!(s.undo_depth(), depth, "no refusal commits");
        assert!(marker_join_here_word(" marker-join-here ") && !marker_join_here_word("marker-join-here x") && !marker_join_here_word("marker-join"));
        assert_eq!(s.verb("marker-join"), None, "not an editor word");
    }
}

// ---- STRIAMARKERSPLITEVEN (LEDGER SR9603): marker-split-here <n> cuts the covering range marker into n equal parts (named tail block) ----
// `marker-split-here <n>` (n 2 to 24) cuts the range marker covering the playhead (THE read fn
// `EditorState::marker_covering`; the playhead only picks the marker, it is not a cut point) into n equal parts: the
// first keeps its start, name and colour, shortened by THE range op `Timeline::range_marker`; each later part is placed
// by THE placing fn `marker_place` at its cut tick (THE cut-tick rule [`marker_split_ticks`], read by the face too),
// named by THE auto-name rule `Timeline::marker_name` on the working value, in order, keeping the colour. A length
// that does not divide by n gives the remainder to the LAST part. One working value, ONE `commit` (through SR9568's
// `EditorState::marker_split_here(Some(n))`). Refused `EditError::Marker`, nothing committed: n outside 2 to 24, the
// marker shorter than n ticks, a marker already on a cut tick (`Timeline::mark` refuses it inside `marker_place`).

/// STRIAMARKERSPLITEVEN (SR9603): THE cut ticks of marker `m` cut into `n` parts of `part` ticks: `m.at + k * part` for
/// k in 1..n (the editor and the face both read it).
pub fn marker_split_ticks(m: &crate::Marker, part: i64, n: i64) -> impl Iterator<Item = i64> { // STRIAMARKERSPLITLEN (SR9629): the part length and the count
    let at = m.at; // STRIAMARKERSPLITLEN (SR9629): the part is given
    (1..n).map(move |k| at + k * part)
}

/// STRIAMARKERSPLITEVEN (SR9603): `m` cut into `n` equal parts on `tl` (the remainder to the last part). Refused
/// `EditError::Marker`: n outside 2 to 24, `m.len < n`, or a marker already on a cut tick. STRIAMARKERSPLITMARKS (SR9651): it takes a LIST of cut ticks (1 to 23, ascending, each strictly inside `m`), the parts running from tick to tick.
fn marker_split_even(tl: &Timeline, m: &crate::Marker, ticks: impl IntoIterator<Item = i64>) -> Result<Timeline, EditError> { // STRIAMARKERSPLITMARKS (SR9651): a list of cut ticks; STRIAMARKERSPLITLEN (SR9629): n parts of `part` ticks, the remainder to the last
    let ticks: Vec<i64> = ticks.into_iter().take(24).collect(); if !(1..=23).contains(&ticks.len()) || ticks.windows(2).any(|w| w[0] >= w[1]) || ticks.iter().any(|&t| t <= m.at || t >= m.at + m.len) { // STRIAMARKERSPLITMARKS (SR9651): 2 to 24 parts, ascending cut ticks strictly inside (the count form's `part < 1` lands on or below `m.at`)
        return Err(EditError::Marker);
    }
    let mut tl = tl.range_marker(m.at, ticks[0] - m.at).ok_or(EditError::Marker)?; // STRIAMARKERSPLITMARKS (SR9651): the first part ends at the first cut tick
    for (k, &at) in ticks.iter().enumerate() {
        let len = ticks.get(k + 1).map_or(m.at + m.len, |&next| next) - at;
        let name = tl.marker_name();
        tl = marker_place(&tl, at, &name, m.colour, len)?;
    }
    Ok(tl)
}

#[cfg(test)]
mod striamarkerspliteven_tests {
    use super::*;
    use crate::{Kind, Timeline};

    fn cells(s: &EditorState) -> Vec<(i64, i64, alloc::string::String, u8)> {
        s.timeline.markers.iter().map(|m| (m.at, m.len, m.name.clone(), m.colour)).collect()
    }

    fn cell(at: i64, len: i64, name: &str, colour: u8) -> (i64, i64, alloc::string::String, u8) {
        (at, len, alloc::string::String::from(name), colour)
    }

    /// STRIAMARKERSPLITEVEN M3: B 5..17 colour 3, playhead 9, `marker-split-here 4` -> B 5..8, M1 8..11, M2 11..14,
    /// M3 14..17 all colour 3, ONE undo step, undo restores; len 10 into 3 -> 3, 3, 4 (the remainder last) with the
    /// playhead on the start; an M1 already standing names the parts M2, M3.
    #[test]
    fn striamarkerspliteven_splits_even() {
        let mut tl = Timeline::new(25);
        tl.add_track(Kind::Video);
        let tl = tl.mark(0, "A").unwrap().mark(5, "B").unwrap().range_marker(5, 12).unwrap().colour_marker(5, 3).unwrap();
        let mut s = EditorState::new(tl);
        s.playhead = 9;
        let tl0 = s.timeline.clone();
        let depth = s.undo_depth();
        assert_eq!(s.verb("marker-split-here 4"), Some(Ok(())));
        assert_eq!(cells(&s), alloc::vec![cell(0, 0, "A", 0), cell(5, 3, "B", 3), cell(8, 3, "M1", 3), cell(11, 3, "M2", 3), cell(14, 3, "M3", 3)]);
        assert_eq!(s.undo_depth(), depth + 1);
        assert!(s.undo());
        assert_eq!(s.timeline, tl0);
        let mut tl = Timeline::new(25);
        tl.add_track(Kind::Video);
        let tl = tl.mark(0, "M1").unwrap().mark(10, "C").unwrap().range_marker(10, 10).unwrap();
        let mut s = EditorState::new(tl);
        s.playhead = 10;
        assert_eq!(s.marker_split_here(Some(3)), Ok(()));
        assert_eq!(cells(&s), alloc::vec![cell(0, 0, "M1", 0), cell(10, 3, "C", 0), cell(13, 3, "M2", 0), cell(16, 4, "M3", 0)]);
        assert_eq!(marker_split_ticks(&s.timeline.markers[1], 3, 1).count(), 0); // STRIAMARKERSPLITLEN (SR9629): the part travels
    }

    /// STRIAMARKERSPLITEVEN M3: n 1 / 25 / 0 / -3, a 3-tick marker into 4, a point marker on a cut tick, no cover and a
    /// non-number all refuse `Marker` and commit nothing; the bare word still cuts at the playhead; the word parses.
    #[test]
    fn striamarkerspliteven_refusals() {
        let mut tl = Timeline::new(25);
        tl.add_track(Kind::Video);
        let tl = tl.mark(2, "P").unwrap().mark(5, "B").unwrap().range_marker(5, 10).unwrap().mark(10, "Q").unwrap().mark(20, "S").unwrap().range_marker(20, 3).unwrap();
        let mut s = EditorState::new(tl);
        let depth = s.undo_depth();
        s.playhead = 6;
        for n in [1, 25, 0, -3, 2] {
            assert_eq!(s.marker_split_here(Some(n)), Err(EditError::Marker), "{n}");
        }
        assert_eq!(s.verb("marker-split-here x"), Some(Err(EditError::Marker)));
        assert_eq!(s.verb("marker-split-here 4 5"), Some(Err(EditError::Marker)));
        s.playhead = 21;
        assert_eq!(s.verb("marker-split-here 4"), Some(Err(EditError::Marker)), "too short");
        s.playhead = 30;
        assert_eq!(s.verb("marker-split-here 2"), Some(Err(EditError::Marker)), "no cover");
        assert_eq!(s.undo_depth(), depth, "no refusal commits");
        assert_eq!(marker_split_here_word("marker-split-here 4"), Some(Some(Ok(4))));
        assert_eq!(marker_split_here_word(" marker-split-here "), Some(None));
        assert!(marker_split_here_word("marker-split-here4").is_none());
        s.playhead = 7;
        assert_eq!(s.verb("marker-split-here 5"), Some(Ok(())), "cut ticks 7 9 11 13 are free");
        assert!(s.undo());
        assert_eq!(s.verb("marker-split-here"), Some(Ok(())));
        assert_eq!(s.timeline.marker_at(7).map(|m| (m.name.as_str(), m.len)), Some(("M1", 8)), "the bare word cuts at the playhead");
    }
}

// ---- STRIAMARKERSPLITLEN (LEDGER SR9629): marker-split-here every <len> cuts the covering range marker into parts of one length (named tail block) ----
// `marker-split-here every <len>` (len in TICKS: this chain has the timecode writer `edl::timecode` and no public
// parser, so a timecode length is owed NLE-MARKER-SPLIT-LEN-TC) cuts the range marker covering the playhead (THE read
// fn `EditorState::marker_covering`) into `m.len / len` parts of `len` ticks, the remainder to the LAST part, through
// SR9603's ONE walk `marker_split_even` and ONE tick fn `marker_split_ticks` (the count form passes its own part),
// ONE `commit`. Refused `EditError::Marker`, nothing committed: a non-number, len under 1, one part, over 24 parts, a
// marker already on a cut tick, no cover.

/// STRIAMARKERSPLITLEN (SR9629): `marker-split-here every <len>` (trimmed); `None` for any other word or form.
pub fn marker_split_every_word(v: &str) -> Option<Result<i64, core::num::ParseIntError>> {
    let rest = v.trim().strip_prefix("marker-split-here")?;
    if !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let rest = rest.trim_start().strip_prefix("every")?;
    if !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
        return None;
    }
    Some(rest.trim().parse::<i64>())
}

impl EditorState {
    /// STRIAMARKERSPLITLEN (SR9629): the covering range marker cut into parts of `len` ticks (the remainder to the
    /// last part, ONE commit). Refused `EditError::Marker`: none covers, len under 1, one part, over 24 parts, or a
    /// marker already on a cut tick.
    pub fn marker_split_every(&mut self, len: i64) -> Result<(), EditError> {
        let (m, _) = self.marker_covering().ok_or(EditError::Marker)?;
        if len < 1 {
            return Err(EditError::Marker);
        }
        let tl = marker_split_even(&self.timeline, &m, marker_split_ticks(&m, len, m.len / len))?; // STRIAMARKERSPLITMARKS (SR9651): the tick fn's list
        self.commit(tl);
        Ok(())
    }
}

#[cfg(test)]
mod striamarkersplitlen_tests {
    use super::*;
    use crate::{Kind, Timeline};

    fn cells(s: &EditorState) -> Vec<(i64, i64, alloc::string::String, u8)> {
        s.timeline.markers.iter().map(|m| (m.at, m.len, m.name.clone(), m.colour)).collect()
    }

    fn cell(at: i64, len: i64, name: &str, colour: u8) -> (i64, i64, alloc::string::String, u8) {
        (at, len, alloc::string::String::from(name), colour)
    }

    fn fixture() -> EditorState {
        let mut tl = Timeline::new(25);
        tl.add_track(Kind::Video);
        let tl = tl.mark(0, "A").unwrap().mark(5, "B").unwrap().range_marker(5, 12).unwrap().colour_marker(5, 3).unwrap();
        EditorState::new(tl)
    }

    /// STRIAMARKERSPLITLEN M3: B 5..17 colour 3, playhead 9: `every 4` -> B 5+4, M1 9+4, M2 13+4, ONE undo step, undo
    /// restores; `every 5` -> 5 and 7 (the remainder last); the tick fn in both forms; the count form unchanged.
    #[test]
    fn striamarkersplitlen_splits_every() {
        let mut s = fixture();
        s.playhead = 9;
        let tl0 = s.timeline.clone();
        let depth = s.undo_depth();
        assert_eq!(s.verb("marker-split-here every 4"), Some(Ok(())));
        assert_eq!(cells(&s), alloc::vec![cell(0, 0, "A", 0), cell(5, 4, "B", 3), cell(9, 4, "M1", 3), cell(13, 4, "M2", 3)]);
        assert_eq!(s.undo_depth(), depth + 1);
        assert!(s.undo());
        assert_eq!(s.timeline, tl0);
        assert_eq!(s.verb(" marker-split-here  every  5 "), Some(Ok(())));
        assert_eq!(cells(&s), alloc::vec![cell(0, 0, "A", 0), cell(5, 5, "B", 3), cell(10, 7, "M1", 3)]);
        assert!(s.undo());
        let m = s.timeline.markers[1].clone();
        assert_eq!(marker_split_ticks(&m, 4, 3).collect::<Vec<i64>>(), alloc::vec![9, 13]);
        assert_eq!(marker_split_ticks(&m, 12 / 4, 4).collect::<Vec<i64>>(), alloc::vec![8, 11, 14]);
        assert_eq!(s.verb("marker-split-here 4"), Some(Ok(())));
        assert_eq!(cells(&s), alloc::vec![cell(0, 0, "A", 0), cell(5, 3, "B", 3), cell(8, 3, "M1", 3), cell(11, 3, "M2", 3), cell(14, 3, "M3", 3)]);
    }

    /// STRIAMARKERSPLITLEN M3: every 0 / -2 / 7 (one part) / x / nothing, every 1 on a 30-tick marker (30 parts), a
    /// point marker on a cut tick and no cover all refuse `Marker` and commit nothing; the word parses its form only.
    #[test]
    fn striamarkersplitlen_refusals() {
        let mut tl = Timeline::new(25);
        tl.add_track(Kind::Video);
        let tl = tl.mark(5, "B").unwrap().range_marker(5, 12).unwrap().mark(11, "Q").unwrap().mark(40, "L").unwrap().range_marker(40, 30).unwrap();
        let mut s = EditorState::new(tl);
        let depth = s.undo_depth();
        s.playhead = 6;
        for len in [0, -2, 7] {
            assert_eq!(s.marker_split_every(len), Err(EditError::Marker), "{len}");
        }
        assert_eq!(s.verb("marker-split-here every x"), Some(Err(EditError::Marker)));
        assert_eq!(s.verb("marker-split-here every"), Some(Err(EditError::Marker)));
        assert_eq!(s.verb("marker-split-here every 3"), Some(Err(EditError::Marker)), "Q sits on cut tick 11");
        s.playhead = 41;
        assert_eq!(s.verb("marker-split-here every 1"), Some(Err(EditError::Marker)), "30 parts");
        s.playhead = 20;
        assert_eq!(s.verb("marker-split-here every 2"), Some(Err(EditError::Marker)), "no cover");
        assert_eq!(s.undo_depth(), depth, "no refusal commits");
        assert_eq!(marker_split_every_word("marker-split-here every 5"), Some(Ok(5)));
        assert!(matches!(marker_split_every_word("marker-split-here every"), Some(Err(_))));
        assert!(marker_split_every_word("marker-split-here 5").is_none());
        assert!(marker_split_every_word("marker-split-here everyx").is_none());
        assert!(marker_split_every_word("marker-split-hereevery 5").is_none());
        assert!(marker_split_every_word("marker-split-here").is_none());
        s.playhead = 41;
        assert_eq!(s.verb("marker-split-here every 2"), Some(Ok(())), "15 parts of 2 ticks");
        assert_eq!(s.timeline.markers.iter().filter(|m| m.at >= 40).count(), 15);
    }
}

// ---- STRIAMARKERSPLITMARKS (LEDGER SR9651): marker-split-here marks cuts the covering range marker at the marks (named tail block) ----
// `marker-split-here marks` cuts the range marker covering the playhead (THE read fn `EditorState::marker_covering`) at
// the in / out marks (`Timeline::marks`) that fall STRICTLY inside it (THE rule [`marker_split_mark_ticks`], read by
// the face too): one or two cuts, two or three parts, through SR9603's ONE walk `marker_split_even` (which now takes a
// list of cut ticks; the count and every forms pass `marker_split_ticks`' list), the first part keeping its start, name
// and colour, each later part auto-named and coloured as the walk does, ONE `commit`. Refused `EditError::Marker`,
// nothing committed: no cover, no mark strictly inside, a marker already on a cut tick.

/// STRIAMARKERSPLITMARKS (SR9651): `marker-split-here marks` (trimmed, any whitespace between); STRIAMARKERSPLITMARKSALL
/// (SR9670): `Some(false)` for `marks`, `Some(true)` for `marks all`, `None` for any other word or form.
pub fn marker_split_marks_word(v: &str) -> Option<bool> { // STRIAMARKERSPLITMARKSALL (SR9670): the all flag
    let mut w = v.split_ascii_whitespace();
    match (w.next(), w.next(), w.next(), w.next()) { (Some("marker-split-here"), Some("marks"), None, _) => Some(false), (Some("marker-split-here"), Some("marks"), Some("all"), None) => Some(true), _ => None } // STRIAMARKERSPLITMARKSALL (SR9670): `marks all` (file tail)
}

/// STRIAMARKERSPLITMARKS (SR9651): THE cut ticks of marker `m` at the marks: each set mark strictly inside `m`
/// (`m.at < t < m.at + m.len`), ascending, no tick twice (the editor and the face both read it).
pub fn marker_split_mark_ticks(m: &crate::Marker, marks: (Option<i64>, Option<i64>)) -> Vec<i64> {
    let mut ticks: Vec<i64> = [marks.0, marks.1].into_iter().flatten().filter(|&t| m.at < t && t < m.at + m.len).collect();
    ticks.sort_unstable();
    ticks.dedup();
    ticks
}

impl EditorState {
    /// STRIAMARKERSPLITMARKS (SR9651): the covering range marker cut at the marks strictly inside it (ONE commit).
    /// Refused `EditError::Marker`: none covers, no mark strictly inside, or a marker already on a cut tick.
    pub fn marker_split_marks(&mut self) -> Result<(), EditError> {
        let (m, _) = self.marker_covering().ok_or(EditError::Marker)?;
        let ticks = marker_split_mark_ticks(&m, self.timeline.marks);
        if ticks.is_empty() {
            return Err(EditError::Marker);
        }
        let tl = marker_split_even(&self.timeline, &m, ticks)?;
        self.commit(tl);
        Ok(())
    }
}

#[cfg(test)]
mod striamarkersplitmarks_tests {
    use super::*;
    use crate::{Kind, Timeline};

    fn cells(s: &EditorState) -> Vec<(i64, i64, alloc::string::String, u8)> {
        s.timeline.markers.iter().map(|m| (m.at, m.len, m.name.clone(), m.colour)).collect()
    }

    fn cell(at: i64, len: i64, name: &str, colour: u8) -> (i64, i64, alloc::string::String, u8) {
        (at, len, alloc::string::String::from(name), colour)
    }

    fn fixture(marks: (Option<i64>, Option<i64>)) -> EditorState {
        let mut tl = Timeline::new(25);
        tl.add_track(Kind::Video);
        let mut tl = tl.mark(0, "A").unwrap().mark(5, "B").unwrap().range_marker(5, 12).unwrap().colour_marker(5, 3).unwrap();
        tl.marks = marks;
        EditorState::new(tl)
    }

    /// STRIAMARKERSPLITMARKS M3: B 5..17 colour 3, marks 9 / 14, playhead 6: B 5+4, M1 9+5, M2 14+3, ONE undo step,
    /// undo restores; one mark inside (out at 20) gives two parts; a lone in-mark cuts; the count and every forms are
    /// unchanged through the list walk.
    #[test]
    fn striamarkersplitmarks_splits_at_marks() {
        let mut s = fixture((Some(9), Some(14)));
        s.playhead = 6;
        let tl0 = s.timeline.clone();
        let depth = s.undo_depth();
        assert_eq!(s.verb("marker-split-here marks"), Some(Ok(())));
        assert_eq!(cells(&s), alloc::vec![cell(0, 0, "A", 0), cell(5, 4, "B", 3), cell(9, 5, "M1", 3), cell(14, 3, "M2", 3)]);
        assert_eq!(s.undo_depth(), depth + 1);
        assert!(s.undo());
        assert_eq!(s.timeline, tl0);
        let mut s = fixture((Some(9), Some(20)));
        s.playhead = 16;
        assert_eq!(s.verb("  marker-split-here   marks "), Some(Ok(())));
        assert_eq!(cells(&s), alloc::vec![cell(0, 0, "A", 0), cell(5, 4, "B", 3), cell(9, 8, "M1", 3)]);
        let mut s = fixture((Some(12), None));
        s.playhead = 5;
        assert_eq!(s.marker_split_marks(), Ok(()));
        assert_eq!(cells(&s), alloc::vec![cell(0, 0, "A", 0), cell(5, 7, "B", 3), cell(12, 5, "M1", 3)]);
        let mut s = fixture((Some(9), Some(14)));
        s.playhead = 6;
        assert_eq!(s.verb("marker-split-here 4"), Some(Ok(())));
        assert_eq!(cells(&s), alloc::vec![cell(0, 0, "A", 0), cell(5, 3, "B", 3), cell(8, 3, "M1", 3), cell(11, 3, "M2", 3), cell(14, 3, "M3", 3)]);
        assert!(s.undo());
        assert_eq!(s.verb("marker-split-here every 5"), Some(Ok(())));
        assert_eq!(cells(&s), alloc::vec![cell(0, 0, "A", 0), cell(5, 5, "B", 3), cell(10, 7, "M1", 3)]);
    }

    /// STRIAMARKERSPLITMARKS M3: no cover, no marks, marks outside, marks on the start and on the end, a point marker on
    /// a mark tick all refuse `Marker` and commit nothing; the word parses its form only and the count word is untouched.
    #[test]
    fn striamarkersplitmarks_refusals() {
        let mut s = fixture((Some(9), Some(14)));
        let depth = s.undo_depth();
        s.playhead = 20;
        assert_eq!(s.verb("marker-split-here marks"), Some(Err(EditError::Marker)), "no cover");
        for marks in [(None, None), (Some(1), Some(30)), (Some(5), Some(17)), (Some(17), None)] {
            let mut s = fixture(marks);
            s.playhead = 6;
            let depth = s.undo_depth();
            assert_eq!(s.marker_split_marks(), Err(EditError::Marker), "{marks:?}");
            assert_eq!(s.undo_depth(), depth);
        }
        let mut s2 = fixture((Some(11), None));
        s2.timeline = s2.timeline.mark(11, "Q").unwrap();
        s2.playhead = 6;
        let depth2 = s2.undo_depth();
        assert_eq!(s2.verb("marker-split-here marks"), Some(Err(EditError::Marker)), "Q sits on the cut tick");
        assert_eq!(s2.undo_depth(), depth2);
        assert_eq!(s.undo_depth(), depth, "no refusal commits");
        assert_eq!(marker_split_marks_word(" marker-split-here marks "), Some(false)); // STRIAMARKERSPLITMARKSALL (SR9670): the Option word
        assert!(marker_split_marks_word("marker-split-here marks x").is_none());
        assert!(marker_split_marks_word("marker-split-here marksx").is_none());
        assert!(marker_split_marks_word("marker-split-heremarks").is_none());
        assert!(marker_split_marks_word("marker-split-here").is_none());
        assert_eq!(marker_split_mark_ticks(&s.timeline.markers[1], (Some(14), Some(9))), alloc::vec![9, 14]);
        assert_eq!(marker_split_mark_ticks(&s.timeline.markers[1], (Some(9), Some(9))), alloc::vec![9]);
        assert!(matches!(marker_split_here_word("marker-split-here marks"), Some(Some(Err(_)))), "the count word still reads it as a bad count");
    }
}

// ---- STRIAMARKERSPLITMARKSALL (LEDGER SR9670): marker-split-here marks all cuts every range marker at the marks inside it (named tail block) ----
// `marker-split-here marks all` cuts EVERY range marker that has an in / out mark strictly inside it (THE selection
// [`marker_split_marks_all_cuts`], read by the face too; the playhead is not read), each at SR9651's cut ticks (THE rule
// `marker_split_mark_ticks`) through SR9603's ONE walk `marker_split_even`, folded in marker order (ascending `at`) over
// ONE working value: each part is named by `Timeline::marker_name` on that value, which already holds every earlier
// part, so the new names run M1, M2, ... across all markers and none repeats. ONE `commit`. All-or-nothing: refused
// `EditError::Marker`, nothing committed, when no range marker has a mark inside, or any cut tick is taken (by a
// marker already there before the word; STRIAMARKERSPLITOVERLAP (SR9700): a tick an earlier marker's cut took is skipped).

/// STRIAMARKERSPLITMARKSALL (SR9670): THE range markers of `tl` with a mark strictly inside, in marker order, each with
/// its cut ticks (`marker_split_mark_ticks`); empty when none (the editor and the face both read it).
pub fn marker_split_marks_all_cuts(tl: &Timeline) -> Vec<(crate::Marker, Vec<i64>)> {
    tl.markers.iter().filter(|m| m.len > 0).map(|m| (m.clone(), marker_split_mark_ticks(m, tl.marks))).filter(|(_, t)| !t.is_empty()).collect()
}

impl EditorState {
    /// STRIAMARKERSPLITMARKSALL (SR9670): every range marker cut at the marks strictly inside it (ONE commit, all or
    /// nothing). Refused `EditError::Marker`: no range marker has a mark inside, or a cut tick is taken.
    pub fn marker_split_marks_all(&mut self) -> Result<(), EditError> {
        let (cuts, _) = marker_split_marks_all_plan(&self.timeline); // STRIAMARKERSPLITOVERLAP (SR9700): the plan drops ticks an earlier cut took (file tail)
        if cuts.is_empty() {
            return Err(EditError::Marker);
        }
        let tl = cuts.iter().try_fold(self.timeline.clone(), |tl, (m, t)| marker_split_even(&tl, m, t.iter().copied()))?;
        self.commit(tl);
        Ok(())
    }
}

#[cfg(test)]
mod striamarkersplitmarksall_tests {
    use super::*;
    use crate::{Kind, Timeline};

    fn cells(s: &EditorState) -> Vec<(i64, i64, alloc::string::String, u8)> {
        s.timeline.markers.iter().map(|m| (m.at, m.len, m.name.clone(), m.colour)).collect()
    }

    fn cell(at: i64, len: i64, name: &str, colour: u8) -> (i64, i64, alloc::string::String, u8) {
        (at, len, alloc::string::String::from(name), colour)
    }

    /// A point marker A at 0, B 5..17 colour 3, D 18..28 colour 1, the marks set.
    fn fixture(marks: (Option<i64>, Option<i64>)) -> EditorState {
        let mut tl = Timeline::new(25);
        tl.add_track(Kind::Video);
        let mut tl = tl.mark(0, "A").unwrap().mark(5, "B").unwrap().range_marker(5, 12).unwrap().colour_marker(5, 3).unwrap().mark(18, "D").unwrap().range_marker(18, 10).unwrap().colour_marker(18, 1).unwrap();
        tl.marks = marks;
        EditorState::new(tl)
    }

    /// STRIAMARKERSPLITMARKSALL M3: marks 9 / 23 with the playhead at 40 (outside every marker): B 5+4, M1 9+8, D 18+5,
    /// M2 23+5, colours kept, ONE undo step, undo restores; marks 9 / 14 cut only B (D has no mark inside); the plain
    /// `marks` form still cuts only the covering marker.
    #[test]
    fn striamarkersplitmarksall_splits_every_marker() {
        let mut s = fixture((Some(9), Some(23)));
        s.playhead = 40;
        let tl0 = s.timeline.clone();
        let depth = s.undo_depth();
        assert_eq!(s.verb("marker-split-here marks all"), Some(Ok(())));
        assert_eq!(cells(&s), alloc::vec![cell(0, 0, "A", 0), cell(5, 4, "B", 3), cell(9, 8, "M1", 3), cell(18, 5, "D", 1), cell(23, 5, "M2", 1)]);
        assert_eq!(s.undo_depth(), depth + 1);
        assert!(s.undo());
        assert_eq!(s.timeline, tl0);
        let mut s = fixture((Some(9), Some(14)));
        assert_eq!(s.verb(" marker-split-here  marks   all "), Some(Ok(())));
        assert_eq!(cells(&s), alloc::vec![cell(0, 0, "A", 0), cell(5, 4, "B", 3), cell(9, 5, "M1", 3), cell(14, 3, "M2", 3), cell(18, 10, "D", 1)]);
        let mut s = fixture((Some(9), Some(23)));
        s.playhead = 20;
        assert_eq!(s.verb("marker-split-here marks"), Some(Ok(())));
        assert_eq!(cells(&s), alloc::vec![cell(0, 0, "A", 0), cell(5, 12, "B", 3), cell(18, 5, "D", 1), cell(23, 5, "M1", 1)]);
    }

    /// STRIAMARKERSPLITMARKSALL M3: no range marker with a mark inside, a taken tick on the SECOND marker (the first
    /// stays uncut), and two overlapping markers sharing a mark tick all refuse `Marker` and commit nothing; the word
    /// parses its form only.
    #[test]
    fn striamarkersplitmarksall_refusals() {
        for marks in [(None, None), (Some(1), Some(30)), (Some(5), Some(18))] {
            let mut s = fixture(marks);
            let depth = s.undo_depth();
            assert_eq!(s.verb("marker-split-here marks all"), Some(Err(EditError::Marker)), "{marks:?}");
            assert_eq!(s.undo_depth(), depth);
        }
        let mut s = fixture((Some(9), Some(23)));
        s.timeline = s.timeline.mark(23, "Q").unwrap();
        let tl0 = s.timeline.clone();
        let depth = s.undo_depth();
        assert_eq!(s.marker_split_marks_all(), Err(EditError::Marker), "Q sits on D's cut tick");
        assert_eq!((s.undo_depth(), &s.timeline), (depth, &tl0), "B is not cut either");
        let mut s = fixture((Some(10), None));
        s.timeline = s.timeline.mark(8, "O").unwrap().range_marker(8, 6).unwrap();
        let depth = s.undo_depth();
        assert_eq!(s.marker_split_marks_all(), Ok(()), "B cuts at 10, O's shared tick skipped, O whole"); // STRIAMARKERSPLITOVERLAP (SR9700): moved in place
        assert_eq!(s.undo_depth(), depth + 1); // STRIAMARKERSPLITOVERLAP (SR9700): moved in place
        assert_eq!(marker_split_marks_word("marker-split-here marks all"), Some(true));
        assert_eq!(marker_split_marks_word(" marker-split-here  marks  all "), Some(true));
        assert!(marker_split_marks_word("marker-split-here marks all x").is_none());
        assert!(marker_split_marks_word("marker-split-here marks allx").is_none());
        assert_eq!(marker_split_marks_all_cuts(&fixture((Some(9), Some(23))).timeline).iter().map(|(m, t)| (m.at, t.clone())).collect::<Vec<_>>(), alloc::vec![(5, alloc::vec![9]), (18, alloc::vec![23])]);
    }
}

// ---- STRIAMARKERSPLITOVERLAP (LEDGER SR9700): marks all skips a cut tick an earlier marker's cut already took (named tail block) ----
// Two overlapping range markers can hold the same mark tick, and the model keeps ONE marker per tick (`Timeline::mark`),
// so both cannot be cut there. `marker-split-here marks all` cuts the FIRST marker (marker order) at a shared tick and
// skips that tick for every later marker; a marker whose every tick is skipped is left whole. A walk only shortens its
// own marker and inserts at its own ticks, so once those ticks are dropped a later walk can collide only with a marker
// that stood before the word, which still refuses as SR9670 does. THE plan [`marker_split_marks_all_plan`] is ONE pass
// over SR9670's selection `marker_split_marks_all_cuts` (kept as it is); the editor and the face both read it.

/// STRIAMARKERSPLITOVERLAP (SR9700): SR9670's selection with every tick an earlier marker's kept cut placed dropped
/// (a marker left with no tick dropped too), and the count of ticks dropped. Empty iff the selection is empty.
pub fn marker_split_marks_all_plan(tl: &Timeline) -> (Vec<(crate::Marker, Vec<i64>)>, usize) {
    let mut placed: Vec<i64> = Vec::new();
    let mut skipped = 0usize;
    let cuts = marker_split_marks_all_cuts(tl)
        .into_iter()
        .filter_map(|(m, t)| {
            let (keep, drop): (Vec<i64>, Vec<i64>) = t.into_iter().partition(|x| !placed.contains(x));
            skipped += drop.len();
            placed.extend_from_slice(&keep);
            (!keep.is_empty()).then_some((m, keep))
        })
        .collect();
    (cuts, skipped)
}

#[cfg(test)]
mod striamarkersplitoverlap_tests {
    use super::*;
    use crate::{Kind, Timeline};

    fn cells(s: &EditorState) -> Vec<(i64, i64, alloc::string::String, u8)> {
        s.timeline.markers.iter().map(|m| (m.at, m.len, m.name.clone(), m.colour)).collect()
    }

    fn cell(at: i64, len: i64, name: &str, colour: u8) -> (i64, i64, alloc::string::String, u8) {
        (at, len, alloc::string::String::from(name), colour)
    }

    fn plan(s: &EditorState) -> (Vec<(i64, Vec<i64>)>, usize) {
        let (cuts, skipped) = marker_split_marks_all_plan(&s.timeline);
        (cuts.iter().map(|(m, t)| (m.at, t.clone())).collect(), skipped)
    }

    /// A point marker A at 0, B 5..17 colour 3, O 8..8+o_len, D 18..28 colour 1, the marks set.
    fn fixture(o_len: i64, marks: (Option<i64>, Option<i64>)) -> EditorState {
        let mut tl = Timeline::new(25);
        tl.add_track(Kind::Video);
        let mut tl = tl.mark(0, "A").unwrap().mark(5, "B").unwrap().range_marker(5, 12).unwrap().colour_marker(5, 3).unwrap().mark(8, "O").unwrap().range_marker(8, o_len).unwrap().mark(18, "D").unwrap().range_marker(18, 10).unwrap().colour_marker(18, 1).unwrap();
        tl.marks = marks;
        EditorState::new(tl)
    }

    /// STRIAMARKERSPLITOVERLAP M3: B and O share mark 10 -> B cut, O's tick skipped, O whole, ONE undo step, undo
    /// restores; B and O share marks 10 / 15 -> both skipped for O; B 5..13 and O 8..18 with marks 10 / 15 -> O keeps 15;
    /// no overlap -> the plan is the selection and nothing is skipped.
    #[test]
    fn striamarkersplitoverlap_skips_shared_ticks() {
        let mut s = fixture(6, (Some(10), None));
        assert_eq!(plan(&s), (alloc::vec![(5, alloc::vec![10])], 1));
        let tl0 = s.timeline.clone();
        let depth = s.undo_depth();
        assert_eq!(s.verb("marker-split-here marks all"), Some(Ok(())));
        assert_eq!(cells(&s), alloc::vec![cell(0, 0, "A", 0), cell(5, 5, "B", 3), cell(8, 6, "O", 0), cell(10, 7, "M1", 3), cell(18, 10, "D", 1)]);
        assert_eq!(s.undo_depth(), depth + 1);
        assert!(s.undo());
        assert_eq!(s.timeline, tl0);
        let mut s = fixture(10, (Some(10), Some(15)));
        assert_eq!(plan(&s), (alloc::vec![(5, alloc::vec![10, 15])], 2));
        assert_eq!(s.verb("marker-split-here marks all"), Some(Ok(())));
        assert_eq!(cells(&s), alloc::vec![cell(0, 0, "A", 0), cell(5, 5, "B", 3), cell(8, 10, "O", 0), cell(10, 5, "M1", 3), cell(15, 2, "M2", 3), cell(18, 10, "D", 1)]);
        let mut tl = Timeline::new(25);
        tl.add_track(Kind::Video);
        let mut tl = tl.mark(5, "B").unwrap().range_marker(5, 8).unwrap().mark(8, "O").unwrap().range_marker(8, 10).unwrap();
        tl.marks = (Some(10), Some(15));
        let mut s = EditorState::new(tl);
        assert_eq!(plan(&s), (alloc::vec![(5, alloc::vec![10]), (8, alloc::vec![15])], 1));
        assert_eq!(s.verb("marker-split-here marks all"), Some(Ok(())));
        assert_eq!(cells(&s), alloc::vec![cell(5, 5, "B", 0), cell(8, 7, "O", 0), cell(10, 3, "M1", 0), cell(15, 3, "M2", 0)]);
        let s = fixture(6, (Some(9), Some(23)));
        let raw: Vec<(i64, Vec<i64>)> = marker_split_marks_all_cuts(&s.timeline).iter().map(|(m, t)| (m.at, t.clone())).collect();
        assert_eq!(plan(&s), (raw, 0));
        assert_eq!(plan(&fixture(6, (None, None))), (alloc::vec![], 0));
    }

    /// STRIAMARKERSPLITOVERLAP M3: a marker that stood on the shared tick before the word still refuses the whole word
    /// `Marker`, nothing committed.
    #[test]
    fn striamarkersplitoverlap_preexisting_still_refuses() {
        let mut s = fixture(6, (Some(10), None));
        s.timeline = s.timeline.mark(10, "Q").unwrap();
        let tl0 = s.timeline.clone();
        let depth = s.undo_depth();
        assert_eq!(s.verb("marker-split-here marks all"), Some(Err(EditError::Marker)));
        assert_eq!((s.undo_depth(), &s.timeline), (depth, &tl0));
    }
}
