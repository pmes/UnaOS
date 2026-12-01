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
        let ph = self.playhead; if let Some((l, m)) = marker_span_seek_word(v) { return Some(if m { self.marker_span_marks(l) } else { self.marker_span_seek(l); Ok(()) }); } if let Some(r) = self.size_verb(v) { return Some(r); } if let Some(r) = self.look_verb(v) { return Some(r); } if let Some(r) = self.marker_verb(v) { return Some(r); } if let Some(r) = self.jump_verb(v) { return Some(r); } if let Some(r) = self.marker_style_verb(v) { return Some(r); } if let Some(r) = self.marker_clips_verb(v) { return Some(r); } if let Some(r) = self.marker_selection_verb(v) { return Some(r); } if let Some(r) = self.marker_every_verb(v) { return Some(r); } if let Some(r) = self.marker_renumber_verb(v) { return Some(r); } // STRIAMARKERSPANMARKS (SR9628): `marker-span-longest marks` / `marker-span-shortest marks` set the marks through `set_marks`, one commit (file tail); STRIAMARKERSPANSEEK (SR9596): `marker-span-longest` / `marker-span-shortest` seek, no commit (file tail); STRIAMARKERRENUMBER (SR9494): `marker-renumber` (file tail); STRIAMARKEREVERY (SR9459): `marker-every <seconds>` (file tail); STRIAMARKERSELECTION (SR9418): `marker-selection` (file tail); STRIAMARKERCLIPS (SR9396): `marker-clips` (file tail); STRIAMARKERJUMPKEYSNEXT (SR984): `marker colour` / `marker range` (file tail); NLETRANSITIONFACE (SR691): `kind` / `ease` (file tail); NLESIZEPOLICYUI (SR402): the `size` words (file tail)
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

// ---- STRIAMARKEREVERY (LEDGER SR9459): marker-every drops a marker every N seconds (named tail block) ----
// `marker-every <seconds>` (whole seconds, 1 to 600) plans a grid of ticks every `seconds * fps` from the in mark to the
// out mark when both are set, else from tick 0 to the timeline's end (the first at the start tick, none at or past the
// end tick), and hands the WHOLE grid to SR9418's ONE mark loop `EditorState::mark_starts` (it skips marked ticks, names
// `M<n>` by THE naming rule, ONE commit, nothing to add `EditError::Marker`). The plan refuses by name (`MarkerEvery`):
// a bare word or a bad number, no whole frame rate, an empty timeline with no range, more than `MARKER_EVERY_MAX`
// markers to add; through `EditorState::verb` each plan refusal is `EditError::Marker` with no commit (the host face words
// them from `marker_every_ticks` first). The kernel Player binds no byte to this word.

/// STRIAMARKEREVERY (SR9459): the most markers one `marker-every` adds.
pub const MARKER_EVERY_MAX: usize = 500;
/// STRIAMARKEREVERY (SR9459): the whole seconds `marker-every` takes.
pub const MARKER_EVERY_SECS: core::ops::RangeInclusive<u32> = 1..=600;

/// STRIAMARKEREVERY (SR9459): why [`EditorState::marker_every_ticks`] plans no grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkerEvery {
    /// A bare word or a number outside [`MARKER_EVERY_SECS`].
    Seconds,
    /// The time base is not `1/fps`: seconds do not map to whole ticks.
    NoRate,
    /// No range marked and nothing on the timeline.
    Empty,
    /// More than [`MARKER_EVERY_MAX`] markers would be added (the count).
    TooMany(usize),
}

/// STRIAMARKEREVERY (SR9459): `marker-every [<seconds>]`: `None` for any other word; `Some(Some(n))` for exactly one
/// argument in [`MARKER_EVERY_SECS`]; `Some(None)` for a bare word or a bad argument.
pub fn marker_every_word(v: &str) -> Option<Option<u32>> {
    let mut w = v.split_ascii_whitespace();
    if w.next() != Some("marker-every") {
        return None;
    }
    Some(match (w.next(), w.next()) {
        (Some(n), None) => n.parse::<u32>().ok().filter(|n| MARKER_EVERY_SECS.contains(n)),
        _ => None,
    })
}

impl EditorState {
    /// STRIAMARKEREVERY (SR9459): the grid of `marker-every <secs>`: every `secs * fps` ticks over the export range when
    /// both marks are set, else over `0..end`, ascending (ticks already marked included: [`Self::mark_starts`] skips
    /// them). Refused: `None` seconds, no whole frame rate, an empty range, more than [`MARKER_EVERY_MAX`] to add.
    pub fn marker_every_ticks(&self, secs: Option<u32>) -> Result<Vec<i64>, MarkerEvery> {
        let secs = secs.ok_or(MarkerEvery::Seconds)?;
        let fps = self.timeline.fps().ok_or(MarkerEvery::NoRate)?;
        let (start, end) = match self.timeline.marks {
            (Some(i), Some(o)) => (i, o),
            _ => (0, self.timeline.end()),
        };
        if end <= start {
            return Err(MarkerEvery::Empty);
        }
        let step = i64::from(secs) * i64::from(fps);
        let grid = ((end - start + step - 1) / step) as usize;
        let marked = self.timeline.markers.iter().filter(|m| m.at >= start && m.at < end && (m.at - start) % step == 0).count();
        let add = grid.saturating_sub(marked);
        if add > MARKER_EVERY_MAX {
            return Err(MarkerEvery::TooMany(add));
        }
        Ok((0..grid as i64).map(|k| start + k * step).collect())
    }
    /// STRIAMARKEREVERY (SR9459): a marker every `secs` seconds through [`Self::marker_every_ticks`] and THE mark loop
    /// [`Self::mark_starts`]: ONE commit, the count added. A plan refusal or nothing to add is `Marker`, no commit.
    pub fn marker_every(&mut self, secs: Option<u32>) -> Result<usize, EditError> {
        let grid = self.marker_every_ticks(secs).map_err(|_| EditError::Marker)?;
        self.mark_starts(&grid)
    }
    /// STRIAMARKEREVERY (SR9459): the word of [`EditorState::verb`]; `None` for any other word.
    fn marker_every_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let secs = marker_every_word(v)?;
        Some(self.marker_every(secs).map(|_| ()))
    }
}

#[cfg(test)]
mod striamarkerevery_tests {
    use super::*;
    use crate::{Clip, Kind, Timebase, Timeline};

    fn st(len: i64) -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", len + 10);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, len, 0)];
        EditorState::new(tl)
    }

    /// STRIAMARKEREVERY M3: over the whole timeline (end 50) the 1 s grid is 0 and 25 (none at the end tick); a marked
    /// tick is skipped and the rest named by the one rule in one undo step; again refuses with no commit; over the
    /// marks 5..50 the grid is 5 and 30; undo takes the last go away.
    #[test]
    fn striamarkerevery_grid_whole_and_range_once() {
        let mut s = st(50);
        assert_eq!(s.marker_every_ticks(Some(1)), Ok(alloc::vec![0, 25]));
        s.timeline = s.timeline.mark(25, "Keep").unwrap();
        assert_eq!(s.verb("marker-every 1"), Some(Ok(())));
        let got: Vec<(i64, &str)> = s.timeline.markers.iter().map(|m| (m.at, m.name.as_str())).collect();
        assert_eq!(got, alloc::vec![(0, "M1"), (25, "Keep")]);
        assert_eq!(s.undo_depth(), 1);
        assert_eq!(s.verb("marker-every 1"), Some(Err(EditError::Marker)));
        assert_eq!(s.undo_depth(), 1, "a refusal commits nothing");
        s.timeline.marks = (Some(5), Some(50));
        assert_eq!(s.marker_every_ticks(Some(1)), Ok(alloc::vec![5, 30]));
        assert_eq!(s.marker_every(Some(1)), Ok(2));
        let got: Vec<(i64, &str)> = s.timeline.markers.iter().map(|m| (m.at, m.name.as_str())).collect();
        assert_eq!(got, alloc::vec![(0, "M1"), (5, "M2"), (25, "Keep"), (30, "M3")]);
        assert_eq!(s.undo_depth(), 2);
        s.undo();
        assert_eq!(s.timeline.markers.len(), 2);
    }

    /// STRIAMARKEREVERY M3: the word table; each plan refusal by name, none commits; the cap counts what would be added.
    #[test]
    fn striamarkerevery_refusals_and_word() {
        assert_eq!(marker_every_word("marker-every"), Some(None));
        assert_eq!(marker_every_word(" marker-every 10 "), Some(Some(10)));
        assert_eq!(marker_every_word("marker-every 600"), Some(Some(600)));
        for bad in ["marker-every 0", "marker-every 601", "marker-every x", "marker-every 5 6", "marker-every -1"] {
            assert_eq!(marker_every_word(bad), Some(None), "{bad}");
        }
        assert_eq!(marker_every_word("marker-everyone"), None);
        assert_eq!(marker_every_word("marker-every5"), None);
        let mut s = st(50);
        assert_eq!(s.marker_every_ticks(None), Err(MarkerEvery::Seconds));
        assert_eq!(s.verb("marker-every"), Some(Err(EditError::Marker)));
        let mut e = EditorState::new(Timeline::new(25));
        assert_eq!(e.marker_every_ticks(Some(1)), Err(MarkerEvery::Empty));
        assert_eq!(e.marker_every(Some(1)), Err(EditError::Marker));
        assert_eq!(e.undo_depth(), 0);
        s.timeline.tb = Timebase { num: 1001, den: 30000 };
        assert_eq!(s.marker_every_ticks(Some(1)), Err(MarkerEvery::NoRate));
        assert_eq!(s.undo_depth(), 0);
        let mut big = st(12550);
        assert_eq!(big.marker_every_ticks(Some(1)), Err(MarkerEvery::TooMany(502)));
        big.timeline = big.timeline.mark(0, "A").unwrap().mark(25, "B").unwrap();
        assert_eq!(big.marker_every_ticks(Some(1)).map(|g| g.len()), Ok(502), "500 to add passes the cap");
        assert_eq!(big.marker_every_ticks(Some(600)), Ok(alloc::vec![0]));
    }
}

// ---- STRIAMARKERRENUMBER (LEDGER SR9494): marker-renumber renames the auto-named markers M1, M2, .. in time order (named tail block) ----
// An auto-named marker carries a name of the exact form `M<digits>` (the form THE naming rule `Timeline::marker_name`
// makes; `M0` / `M07` count). `marker-renumber` renames them `M1`, `M2`, .. in tick order, hand-named markers left alone,
// every rename on ONE working value and ONE `commit`. No hand-named marker can carry an `M<n>` name (any such name is
// auto-named by the form), so no number needs skipping and there is no skip filter. The cut has no marker rename op, so
// `marker_renamed` is the delete op + the mark op (it refuses a taken tick) + the two style ops restoring colour and length;
// owed NLE-MARKER-RENUMBER-RENAMEOP swaps its body to SR895's `Timeline::rename_marker` once both are folded. Refused by
// name: no marker, or no name to change, `EditError::Marker` with no commit (the host face words them). The kernel Player
// binds no key to this word.
// STRIAMARKERRENUMBERFROM (SR9517): `marker-renumber <n>` (n a whole number, ASCII digits only, 0 and up) numbers them
// from `M<n>` through the SAME plan fn (it takes the start; the bare word is 1). A rename whose new name a marker later in
// the walk still carries cannot collide: the walk renames in tick order, each marker at its own tick, and the mark op
// refuses only a taken TICK, never a taken name, so `marker-renumber 2` on M1 M2 M3 holds two `M2` for one step of the
// working value and ends M2 M3 M4 (no temporary name, no swap). An argument that is not a whole number is `Some(Err(arg))`
// from the word fn and `EditError::Marker` with no commit from the verb (the face words it `'<arg>' is not a number`).

/// STRIAMARKERRENUMBER (SR9494): `name` is auto-named (`M` then one or more ASCII digits, nothing else).
pub fn marker_auto(name: &str) -> bool {
    name.strip_prefix('M').is_some_and(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()))
}

/// STRIAMARKERRENUMBER (SR9494): `marker-renumber` (trimmed). STRIAMARKERRENUMBERFROM (SR9517): `marker-renumber [<n>]`:
/// `None` for any other word; `Some(Ok(1))` bare; `Some(Ok(n))` for one argument of ASCII digits that fits a `u32`;
/// `Some(Err(rest))` otherwise, `rest` the trimmed text after the word. STRIAMARKERRENUMBERSTEP (SR9539):
/// `marker-renumber [<n> [<step>]]` is `Some(Ok((n, step)))` (bare `(1, 1)`, step absent 1); three or more numbers
/// `TooMany` (counted first); a start that is not a whole `u32` `Start(arg)`; a step that is not a whole `u32` of 1
/// and up `Step(arg)`.
pub fn marker_renumber_word(v: &str) -> Option<Result<(u32, u32), MarkerRenumberArg<'_>>> {
    let rest = v.trim().strip_prefix("marker-renumber")?;
    if !rest.is_empty() && !rest.starts_with(|c: char| c.is_ascii_whitespace()) {
        return None;
    }
    let args: Vec<&str> = rest.split_ascii_whitespace().collect();
    let whole = |a: &str| if a.bytes().all(|b| b.is_ascii_digit()) { a.parse::<u32>().ok() } else { None };
    Some(match args.as_slice() {
        [] => Ok((1, 1)),
        [_, _, _, ..] => Err(MarkerRenumberArg::TooMany),
        [a, rest @ ..] => match (whole(*a), rest.first().copied()) {
            (None, _) => Err(MarkerRenumberArg::Start(*a)),
            (Some(n), None) => Ok((n, 1)),
            (Some(n), Some(s)) => match whole(s) {
                Some(step) if step >= 1 => Ok((n, step)),
                _ => Err(MarkerRenumberArg::Step(s)),
            },
        },
    })
}

/// STRIAMARKERRENUMBER (SR9494): the timeline with the marker at `at` renamed `name`, its tick, colour and length kept;
/// `None` when no marker stands there.
fn marker_renamed(tl: &Timeline, at: i64, name: &str) -> Option<Timeline> {
    let m = tl.marker_at(at)?.clone();
    let mut t = tl.unmark(at)?.mark(at, name).ok()?;
    if m.colour != 0 {
        t = t.colour_marker(at, m.colour)?;
    }
    if m.len != 0 {
        t = t.range_marker(at, m.len)?;
    }
    Some(t)
}

impl EditorState {
    /// STRIAMARKERRENUMBER (SR9494): `(tick, new name)` of every auto-named marker whose name `marker-renumber` changes,
    /// in tick order. STRIAMARKERRENUMBERFROM (SR9517): numbered from `from` (the bare word's 1).
    /// STRIAMARKERRENUMBERSTEP (SR9539): by `step` (the bare word's 1).
    pub fn marker_renumber_plan(&self, from: u32, step: u32) -> Vec<(i64, alloc::string::String)> {
        let mut n = u64::from(from);
        let mut plan = Vec::new();
        for m in self.timeline.markers.iter().filter(|m| marker_auto(&m.name)) {
            let want = alloc::format!("M{n}");
            n = n.saturating_add(u64::from(step));
            if want != m.name {
                plan.push((m.at, want));
            }
        }
        plan
    }
    /// STRIAMARKERRENUMBER (SR9494): every auto-named marker renamed `M1`, `M2`, .. in tick order: ONE commit, the count
    /// renamed. Refused: no marker, nothing to rename (`Marker`); no commit either way.
    /// STRIAMARKERRENUMBERFROM (SR9517): numbered from `from`. STRIAMARKERRENUMBERSTEP (SR9539): by `step`; 0 refused.
    pub fn marker_renumber(&mut self, from: u32, step: u32) -> Result<usize, EditError> {
        let plan = self.marker_renumber_plan(from, step);
        if step == 0 || self.timeline.markers.is_empty() || plan.is_empty() {
            return Err(EditError::Marker);
        }
        let mut tl = self.timeline.clone();
        for (at, name) in &plan {
            tl = marker_renamed(&tl, *at, name).ok_or(EditError::Marker)?;
        }
        self.commit(tl);
        Ok(plan.len())
    }
    /// STRIAMARKERRENUMBER (SR9494): the word of [`EditorState::verb`]; `None` for any other word.
    fn marker_renumber_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        Some(match marker_renumber_word(v)? {
            Ok((from, step)) => self.marker_renumber(from, step).map(|_| ()),
            Err(_) => Err(EditError::Marker),
        })
    }
}

#[cfg(test)]
mod striamarkerrenumber_tests {
    use super::*;
    use crate::{Clip, Kind, Timeline};

    fn st() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 40, 0)];
        EditorState::new(tl)
    }

    fn names(s: &EditorState) -> Vec<(i64, &str)> {
        s.timeline.markers.iter().map(|m| (m.at, m.name.as_str())).collect()
    }

    /// STRIAMARKERRENUMBER M3: auto-named markers renamed M1, M2, M3 in tick order, the hand-named one left alone, the
    /// first's colour and length kept; one undo step; again refuses with no commit; undo restores the names.
    #[test]
    fn striamarkerrenumber_renames_auto_in_time_order_once() {
        let mut s = st();
        let tl = s.timeline.mark(0, "M3").unwrap().mark(5, "Intro").unwrap().mark(10, "M7").unwrap().mark(20, "M1").unwrap();
        s.timeline = tl.colour_marker(0, 1).unwrap().range_marker(0, 5).unwrap();
        let tl0 = s.timeline.clone();
        assert_eq!(s.marker_renumber_plan(1, 1).len(), 3);
        assert_eq!(s.verb("marker-renumber"), Some(Ok(())));
        assert_eq!(names(&s), alloc::vec![(0, "M1"), (5, "Intro"), (10, "M2"), (20, "M3")]);
        assert_eq!((s.timeline.markers[0].colour, s.timeline.markers[0].len), (1, 5));
        assert_eq!(s.undo_depth(), 1);
        assert_eq!(s.verb(" marker-renumber "), Some(Err(EditError::Marker)));
        assert_eq!(s.undo_depth(), 1, "a refusal commits nothing");
        s.undo();
        assert_eq!(s.timeline, tl0);
    }

    /// STRIAMARKERRENUMBER M3: the auto-named rule; no marker and only hand-named markers refuse with no commit; one
    /// changed name counts one; the word table.
    #[test]
    fn striamarkerrenumber_rule_refusals_and_word() {
        for yes in ["M1", "M0", "M07", "M123"] {
            assert!(marker_auto(yes), "{yes}");
        }
        for no in ["M", "m2", "M2a", "Intro", " M1", "M-1", ""] {
            assert!(!marker_auto(no), "{no}");
        }
        assert_eq!((marker_renumber_word("marker-renumber"), marker_renumber_word(" marker-renumber ")), (Some(Ok((1, 1))), Some(Ok((1, 1)))));
        assert_eq!((marker_renumber_word("marker-renumber 1"), marker_renumber_word("marker-renumbers")), (Some(Ok((1, 1))), None));
        let mut s = st();
        assert_eq!(s.marker_renumber(1, 1), Err(EditError::Marker));
        s.timeline = s.timeline.mark(3, "Intro").unwrap().mark(9, "m2").unwrap();
        assert_eq!(s.marker_renumber(1, 1), Err(EditError::Marker));
        assert_eq!(s.undo_depth(), 0);
        s.timeline = s.timeline.mark(12, "M2").unwrap().mark(15, "M5").unwrap();
        assert_eq!(s.marker_renumber_plan(1, 1), alloc::vec![(12, alloc::string::String::from("M1")), (15, alloc::string::String::from("M2"))]);
        s.timeline = s.timeline.unmark(15).unwrap().unmark(12).unwrap().mark(12, "M1").unwrap().mark(15, "M9").unwrap();
        assert_eq!(s.marker_renumber(1, 1), Ok(1));
        assert_eq!(names(&s), alloc::vec![(3, "Intro"), (9, "m2"), (12, "M1"), (15, "M2")]);
    }
}

// ---- STRIAMARKERRENUMBERFROM (LEDGER SR9517): marker-renumber <n> numbers the auto-named markers from M<n> (named tail block) ----

#[cfg(test)]
mod striamarkerrenumberfrom_tests {
    use super::*;
    use crate::{Clip, Kind, Timeline};

    fn st() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 40, 0)];
        EditorState::new(tl)
    }

    fn names(s: &EditorState) -> Vec<(i64, &str)> {
        s.timeline.markers.iter().map(|m| (m.at, m.name.as_str())).collect()
    }

    /// STRIAMARKERRENUMBERFROM M3: `marker-renumber 2` on M1 M2 M3 renames all three (M2 M3 M4) with no collision on the
    /// working value, the hand-named one left alone, ONE undo step, undo restores; `0` starts at M0; a run already from
    /// the start refuses with no commit.
    #[test]
    fn striamarkerrenumberfrom_from_start_no_collision() {
        let mut s = st();
        s.timeline = s.timeline.mark(0, "M1").unwrap().mark(5, "Intro").unwrap().mark(10, "M2").unwrap().mark(20, "M3").unwrap();
        let tl0 = s.timeline.clone();
        assert_eq!(s.marker_renumber_plan(2, 1).len(), 3);
        assert_eq!(s.verb("marker-renumber 2"), Some(Ok(())));
        assert_eq!(names(&s), alloc::vec![(0, "M2"), (5, "Intro"), (10, "M3"), (20, "M4")]);
        assert_eq!(s.undo_depth(), 1);
        s.undo();
        assert_eq!(s.timeline, tl0);
        assert_eq!(s.verb("marker-renumber 0"), Some(Ok(())));
        assert_eq!(names(&s), alloc::vec![(0, "M0"), (5, "Intro"), (10, "M1"), (20, "M2")]);
        let mut r = st();
        r.timeline = r.timeline.mark(0, "M5").unwrap().mark(10, "M6").unwrap().mark(20, "M7").unwrap();
        assert!(r.marker_renumber_plan(5, 1).is_empty());
        assert_eq!(r.verb("marker-renumber 5"), Some(Err(EditError::Marker)));
        assert_eq!(r.undo_depth(), 0, "already from the start: no commit");
        assert_eq!(r.marker_renumber(1, 1), Ok(3));
        assert_eq!(names(&r), alloc::vec![(0, "M1"), (10, "M2"), (20, "M3")]);
    }

    /// STRIAMARKERRENUMBERFROM M3: the word table: whole numbers parse, anything else is the argument text; a word that
    /// only starts with `marker-renumber` is no match; a not-a-number verb commits nothing.
    #[test]
    fn striamarkerrenumberfrom_word_table() {
        for (w, n) in [("marker-renumber", 1), ("marker-renumber 7", 7), ("marker-renumber 0", 0), (" marker-renumber  3 ", 3)] {
            assert_eq!(marker_renumber_word(w), Some(Ok((n, 1))), "{w}");
        }
        for (w, rest) in [("marker-renumber x", "x"), ("marker-renumber -1", "-1"), ("marker-renumber +2", "+2"), ("marker-renumber 1.5", "1.5"), ("marker-renumber 99999999999", "99999999999")] {
            assert_eq!(marker_renumber_word(w), Some(Err(MarkerRenumberArg::Start(rest))), "{w}");
        }
        assert_eq!(marker_renumber_word("marker-renumbers 2"), None);
        assert_eq!(marker_renumber_word("marker-every 2"), None);
        let mut s = st();
        s.timeline = s.timeline.mark(0, "M4").unwrap();
        assert_eq!(s.verb("marker-renumber abc"), Some(Err(EditError::Marker)));
        assert_eq!(s.undo_depth(), 0);
        assert_eq!(names(&s), alloc::vec![(0, "M4")]);
    }
}

// ---- STRIAMARKERRENUMBERSTEP (LEDGER SR9539): marker-renumber <n> <step> numbers M<n>, M<n+step>, .. (named tail block) ----
// `marker-renumber <n> <step>` (step a whole number, 1 and up) numbers the auto-named markers M<n>, M<n+step>,
// M<n+2*step> in tick order through the SAME word / plan / apply fns (the step is their second argument; one argument
// keeps step 1, the bare word is M1 by 1). The word fn's refusal reason is this enum; the host face words it.

/// STRIAMARKERRENUMBERSTEP (SR9539): why [`marker_renumber_word`] refused its arguments.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkerRenumberArg<'a> {
    /// The start is not a whole number that fits a `u32`.
    Start(&'a str),
    /// The step is not a whole number of 1 and up that fits a `u32`.
    Step(&'a str),
    /// Three or more numbers.
    TooMany,
}

#[cfg(test)]
mod striamarkerrenumberstep_tests {
    use super::*;
    use crate::{Clip, Kind, Timeline};

    fn st() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 40, 0)];
        EditorState::new(tl)
    }

    fn names(s: &EditorState) -> Vec<(i64, &str)> {
        s.timeline.markers.iter().map(|m| (m.at, m.name.as_str())).collect()
    }

    /// STRIAMARKERRENUMBERSTEP M3: `marker-renumber 10 10` on M1 Intro M2 M3 gives M10 Intro M20 M30 as ONE undo step,
    /// undo restores; again refuses with no commit; a step of 0 through the apply fn refuses with no commit.
    #[test]
    fn striamarkerrenumberstep_by_step() {
        let mut s = st();
        s.timeline = s.timeline.mark(0, "M1").unwrap().mark(5, "Intro").unwrap().mark(10, "M2").unwrap().mark(20, "M3").unwrap();
        let tl0 = s.timeline.clone();
        assert_eq!(s.marker_renumber_plan(10, 10).len(), 3);
        assert_eq!(s.verb("marker-renumber 10 10"), Some(Ok(())));
        assert_eq!(names(&s), alloc::vec![(0, "M10"), (5, "Intro"), (10, "M20"), (20, "M30")]);
        assert_eq!(s.undo_depth(), 1);
        assert!(s.marker_renumber_plan(10, 10).is_empty());
        assert_eq!(s.verb("marker-renumber 10 10"), Some(Err(EditError::Marker)));
        assert_eq!(s.undo_depth(), 1, "already by the step: no commit");
        s.undo();
        assert_eq!(s.timeline, tl0);
        assert_eq!(s.marker_renumber(1, 0), Err(EditError::Marker));
        assert_eq!(s.undo_depth(), 0);
        assert_eq!(s.verb("marker-renumber 0 5"), Some(Ok(())));
        assert_eq!(names(&s), alloc::vec![(0, "M0"), (5, "Intro"), (10, "M5"), (20, "M10")]);
    }

    /// STRIAMARKERRENUMBERSTEP M3: the word table: start and step parse, the step defaults to 1, a bad start / step and a
    /// third number each refuse by reason; a refused verb commits nothing.
    #[test]
    fn striamarkerrenumberstep_word_table() {
        for (w, p) in [("marker-renumber", (1, 1)), ("marker-renumber 7", (7, 1)), ("marker-renumber 10 10", (10, 10)), (" marker-renumber  2   3 ", (2, 3)), ("marker-renumber 0 1", (0, 1))] {
            assert_eq!(marker_renumber_word(w), Some(Ok(p)), "{w}");
        }
        for (w, e) in [
            ("marker-renumber 5 0", MarkerRenumberArg::Step("0")),
            ("marker-renumber 5 x", MarkerRenumberArg::Step("x")),
            ("marker-renumber 5 -2", MarkerRenumberArg::Step("-2")),
            ("marker-renumber 5 99999999999", MarkerRenumberArg::Step("99999999999")),
            ("marker-renumber x 2", MarkerRenumberArg::Start("x")),
            ("marker-renumber 1 2 3", MarkerRenumberArg::TooMany),
            ("marker-renumber x y z", MarkerRenumberArg::TooMany),
        ] {
            assert_eq!(marker_renumber_word(w), Some(Err(e)), "{w}");
        }
        assert_eq!(marker_renumber_word("marker-renumbers 2 3"), None);
        let mut s = st();
        s.timeline = s.timeline.mark(0, "M4").unwrap();
        for w in ["marker-renumber 1 0", "marker-renumber 1 2 3"] {
            assert_eq!(s.verb(w), Some(Err(EditError::Marker)), "{w}");
        }
        assert_eq!(s.undo_depth(), 0);
        assert_eq!(names(&s), alloc::vec![(0, "M4")]);
    }
}

// ---- STRIAMARKERBETWEEN (LEDGER SR9562): marker-between notes where the playhead sits among the markers (named tail block) ----
// `marker-between` (the Between Markers button) is a view word of the host face: it moves nothing, pushes no undo step and
// dirties nothing. The note is worded HERE once from SR894's marker list (`Timeline.markers`, the list `jump_targets(
// Jump::Marker)` maps; sorted strictly ascending by `at`) in ONE pass, each marker named by its `Marker.name`, every
// span through SR9303's `jump_tc`. A range marker counts by its start (`at`); markers past `timeline.end()` count too.

/// STRIAMARKERBETWEEN (SR9562): true for the word `marker-between` (trimmed).
pub fn marker_between_word(v: &str) -> bool {
    v.trim() == "marker-between"
}

impl EditorState {
    /// STRIAMARKERBETWEEN (SR9562): where the playhead sits among the markers, as the face's note:
    /// `marker-between: M1 .. M2, <tc> apart, playhead <tc> after M1`, `marker-between: on M2, <tc> after M1, <tc> before
    /// M3` (a missing side left out), `marker-between: before M1 by <tc>`, `marker-between: after M3 by <tc>`, or
    /// `marker-between: no marker`. Reads only; a range marker counts by its start.
    pub fn marker_between(&self) -> alloc::string::String {
        let (tl, ph) = (&self.timeline, self.playhead);
        let (mut prev, mut on, mut next) = (None, None, None);
        for m in tl.markers.iter() {
            if m.at < ph {
                prev = Some(m);
            } else if m.at == ph {
                on = Some(m);
            } else {
                next = Some(m);
                break;
            }
        }
        let w = "marker-between";
        if let Some(o) = on {
            let mut s = alloc::format!("{w}: on {}", o.name);
            if let Some(p) = prev {
                s.push_str(&alloc::format!(", {} after {}", jump_tc(tl, ph - p.at), p.name));
            }
            if let Some(n) = next {
                s.push_str(&alloc::format!(", {} before {}", jump_tc(tl, n.at - ph), n.name));
            }
            return s;
        }
        match (prev, next) {
            (Some(p), Some(n)) => alloc::format!("{w}: {} .. {}, {} apart, playhead {} after {}", p.name, n.name, jump_tc(tl, n.at - p.at), jump_tc(tl, ph - p.at), p.name),
            (None, Some(n)) => alloc::format!("{w}: before {} by {}", n.name, jump_tc(tl, n.at - ph)),
            (Some(p), None) => alloc::format!("{w}: after {} by {}", p.name, jump_tc(tl, ph - p.at)),
            (None, None) => alloc::format!("{w}: no marker"),
        }
    }
}

#[cfg(test)]
mod striamarkerbetween_tests {
    use super::*;
    use crate::{Clip, Kind, Timeline};

    fn st() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 500);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 400, 0)];
        EditorState::new(tl)
    }

    /// STRIAMARKERBETWEEN M3: every case of the note; the timeline, playhead and undo depth stay as they were.
    #[test]
    fn striamarkerbetween_notes_every_case() {
        let mut s = st();
        assert_eq!(s.marker_between(), "marker-between: no marker");
        s.timeline = s.timeline.mark(25, "M1").unwrap().mark(150, "M2").unwrap().mark(225, "M3").unwrap();
        let tl0 = s.timeline.clone();
        s.seek(0);
        assert_eq!(s.marker_between(), "marker-between: before M1 by 00:00:01:00");
        s.seek(75);
        assert_eq!(s.marker_between(), "marker-between: M1 .. M2, 00:00:05:00 apart, playhead 00:00:02:00 after M1");
        s.seek(150);
        assert_eq!(s.marker_between(), "marker-between: on M2, 00:00:05:00 after M1, 00:00:03:00 before M3");
        s.seek(25);
        assert_eq!(s.marker_between(), "marker-between: on M1, 00:00:05:00 before M2");
        s.seek(225);
        assert_eq!(s.marker_between(), "marker-between: on M3, 00:00:03:00 after M2");
        s.seek(285);
        assert_eq!(s.marker_between(), "marker-between: after M3 by 00:00:02:10");
        assert_eq!((s.playhead, s.undo_depth()), (285, 0));
        assert_eq!(s.timeline, tl0);
        let mut one = st();
        one.timeline = one.timeline.mark(50, "Only").unwrap();
        one.seek(50);
        assert_eq!(one.marker_between(), "marker-between: on Only");
    }

    /// STRIAMARKERBETWEEN M3: a range marker counts by its start; a non-integer time base words the ticks.
    #[test]
    fn striamarkerbetween_range_by_start_and_ticks() {
        let mut s = st();
        s.timeline = s.timeline.mark(25, "R").unwrap().mark(150, "M2").unwrap();
        s.timeline.markers[0].len = 100;
        s.seek(75);
        assert_eq!(s.marker_between(), "marker-between: R .. M2, 00:00:05:00 apart, playhead 00:00:02:00 after R");
        s.timeline.tb = crate::Timebase { num: 1001, den: 30000 };
        assert_eq!(s.timeline.fps(), None);
        assert_eq!(s.marker_between(), "marker-between: R .. M2, 125 apart, playhead 50 after R");
    }

    /// STRIAMARKERBETWEEN M3: the word, trimmed; near words are not it.
    #[test]
    fn striamarkerbetween_word() {
        assert!(marker_between_word("marker-between") && marker_between_word(" marker-between "));
        for v in ["marker-betwee", "marker between", "markers-between", "mark-markers", ""] {
            assert!(!marker_between_word(v), "{v}");
        }
    }
}

// ---- STRIAMARKERSPANS (LEDGER SR9585): marker-spans notes the time between each marker and the next (named tail block) ----
// `marker-spans` (the Marker Spans button) is a view word of the host face: it moves nothing, pushes no undo step and
// dirties nothing. The note is worded HERE once, beside SR9562's `marker_between`, from the same marker list
// (`Timeline.markers`, sorted strictly ascending by `at`, so every span is above zero) in ONE pass, each marker named by
// its `Marker.name`, every span through SR9303's `jump_tc`. A range marker counts by its start (`at`). The first six
// spans are listed, then `, and <k> more`; three spans or more add the longest and shortest over ALL spans (a tie keeps
// the earlier).

/// STRIAMARKERSPANS (SR9585): true for the word `marker-spans` (trimmed).
pub fn marker_spans_word(v: &str) -> bool {
    v.trim() == "marker-spans"
}

impl EditorState {
    /// STRIAMARKERSPANS (SR9585): the time between each marker and the next, as the face's note:
    /// `marker-spans: 3 spans: M1 .. M2 <tc>, M2 .. M3 <tc>, M3 .. M4 <tc> (longest M3 .. M4, shortest M2 .. M3)`,
    /// `marker-spans: one marker, no span` or `marker-spans: no marker`. Reads only; a range marker counts by its start.
    pub fn marker_spans(&self) -> alloc::string::String {
        let tl = &self.timeline;
        let w = "marker-spans";
        let mut list = alloc::string::String::new();
        let (mut n, mut prev) = (0usize, None::<&crate::Marker>);
        for m in tl.markers.iter() {
            if let Some(p) = prev {
                let d = m.at - p.at;
                if n < 6 {
                    if n > 0 {
                        list.push_str(", ");
                    }
                    list.push_str(&alloc::format!("{} .. {} {}", p.name, m.name, jump_tc(tl, d)));
                }
                n += 1;
            }
            prev = Some(m);
        }
        if n == 0 {
            return if prev.is_some() { alloc::format!("{w}: one marker, no span") } else { alloc::format!("{w}: no marker") };
        }
        let mut s = alloc::format!("{w}: {n} {}: {list}", if n == 1 { "span" } else { "spans" });
        if n > 6 {
            s.push_str(&alloc::format!(", and {} more", n - 6));
        }
        if let (true, Some([(la, lb), (sa, sb)])) = (n >= 3, self.marker_span_pick()) { // STRIAMARKERSPANSEEK (SR9596): the one pick, lifted (marker_span_pick below)
            s.push_str(&alloc::format!(" (longest {} .. {}, shortest {} .. {})", la.name, lb.name, sa.name, sb.name));
        }
        s
    }
}

impl EditorState {
    /// STRIAMARKERSPANSEEK (SR9596): the longest and shortest marker-to-marker spans `[longest, shortest]`, each as its
    /// `(start, end)` markers, off ONE walk of `Timeline.markers` (strictly ascending, so every span is above zero); the
    /// first strictly longer (shorter) span wins, so a tie keeps the earlier. `None` under two markers. The
    /// `marker-spans` note and the `marker-span-longest` / `marker-span-shortest` words both call it.
    fn marker_span_pick(&self) -> Option<[(&crate::Marker, &crate::Marker); 2]> {
        let mut pick: Option<[(&crate::Marker, &crate::Marker); 2]> = None;
        for w in self.timeline.markers.windows(2) {
            let (a, b) = (&w[0], &w[1]);
            let d = b.at - a.at;
            let p = pick.get_or_insert([(a, b), (a, b)]);
            if d > p[0].1.at - p[0].0.at {
                p[0] = (a, b);
            }
            if d < p[1].1.at - p[1].0.at {
                p[1] = (a, b);
            }
        }
        pick
    }
}

#[cfg(test)]
mod striamarkerspans_tests {
    use super::*;
    use crate::{Clip, Kind, Timeline};

    fn st() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 500);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 400, 0)];
        EditorState::new(tl)
    }

    /// STRIAMARKERSPANS M3: every case of the note; the timeline, playhead and undo depth stay as they were.
    #[test]
    fn striamarkerspans_notes_every_case() {
        let mut s = st();
        assert_eq!(s.marker_spans(), "marker-spans: no marker");
        s.timeline = s.timeline.mark(25, "M1").unwrap();
        assert_eq!(s.marker_spans(), "marker-spans: one marker, no span");
        s.timeline = s.timeline.mark(150, "M2").unwrap();
        assert_eq!(s.marker_spans(), "marker-spans: 1 span: M1 .. M2 00:00:05:00");
        s.timeline = s.timeline.mark(212, "M3").unwrap();
        assert_eq!(s.marker_spans(), "marker-spans: 2 spans: M1 .. M2 00:00:05:00, M2 .. M3 00:00:02:12");
        s.timeline = s.timeline.mark(462, "M4").unwrap();
        s.seek(100);
        let tl0 = s.timeline.clone();
        assert_eq!(
            s.marker_spans(),
            "marker-spans: 3 spans: M1 .. M2 00:00:05:00, M2 .. M3 00:00:02:12, M3 .. M4 00:00:10:00 (longest M3 .. M4, shortest M2 .. M3)"
        );
        assert_eq!((s.playhead, s.undo_depth()), (100, 0));
        assert_eq!(s.timeline, tl0);
        // a tie keeps the earlier span
        let mut t = st();
        t.timeline = t.timeline.mark(0, "A").unwrap().mark(25, "B").unwrap().mark(50, "C").unwrap().mark(75, "D").unwrap();
        assert_eq!(
            t.marker_spans(),
            "marker-spans: 3 spans: A .. B 00:00:01:00, B .. C 00:00:01:00, C .. D 00:00:01:00 (longest A .. B, shortest A .. B)"
        );
        // more than six: the first six, then `and <k> more`; longest / shortest over all spans
        let mut e = st();
        for (i, at) in [0i64, 25, 50, 75, 100, 125, 150, 175, 300].iter().enumerate() {
            e.timeline = e.timeline.mark(*at, &alloc::format!("M{}", i + 1)).unwrap();
        }
        let mut want = alloc::string::String::from("marker-spans: 8 spans: ");
        for i in 1..=6 {
            if i > 1 {
                want.push_str(", ");
            }
            want.push_str(&alloc::format!("M{} .. M{} 00:00:01:00", i, i + 1));
        }
        want.push_str(", and 2 more (longest M8 .. M9, shortest M1 .. M2)");
        assert_eq!(e.marker_spans(), want);
    }

    /// STRIAMARKERSPANS M3: a range marker counts by its start; a non-integer time base words the ticks.
    #[test]
    fn striamarkerspans_range_by_start_and_ticks() {
        let mut s = st();
        s.timeline = s.timeline.mark(25, "R").unwrap().mark(150, "M2").unwrap();
        s.timeline.markers[0].len = 100;
        assert_eq!(s.marker_spans(), "marker-spans: 1 span: R .. M2 00:00:05:00");
        s.timeline.tb = crate::Timebase { num: 1001, den: 30000 };
        assert_eq!(s.timeline.fps(), None);
        assert_eq!(s.marker_spans(), "marker-spans: 1 span: R .. M2 125");
    }

    /// STRIAMARKERSPANS M3: the word, trimmed; near words are not it.
    #[test]
    fn striamarkerspans_word() {
        assert!(marker_spans_word("marker-spans") && marker_spans_word(" marker-spans "));
        for v in ["marker-span", "marker spans", "markers-spans", "marker-between", ""] {
            assert!(!marker_spans_word(v), "{v}");
        }
    }
}

// ---- STRIAMARKERSPANSEEK (LEDGER SR9596): marker-span-longest / -shortest seek the extreme span's starting marker (named tail block) ----
// View words (no commit: no undo step, the document is not dirtied, the selection untouched), taken on
// `EditorState::verb`'s first line: the playhead to the marker that STARTS the longest (shortest) marker-to-marker span,
// the span found by SR9585's lifted pick `marker_span_pick` (one walk; a tie keeps the earlier), through `seek` (THE
// clamped playhead road). A starting marker past the jump limit (`timeline.end().max(0)`, as `jump` and
// `marker_edge_target` write it) is not landed on. `marker_span_seek_say` words the result after the word, every tick
// through SR9303's `jump_tc`: `marker-span-longest: A .. B <length>, at <tc>`; refusals `marker-span-longest: no span`
// (no marker or one) and the chain's `marker-span-longest: marker past the end at <tc>` (SR9319 / SR9354's text).
// Owed: NLE-MARKER-SPAN-SEEK-KEYS, NLE-MARKER-SPAN-SEEK-KERNEL.

/// STRIAMARKERSPANSEEK (SR9596): `marker-span-longest` (true) / `marker-span-shortest` (false), trimmed; `None` for any
/// other word.
pub fn marker_span_seek_word(v: &str) -> Option<(SpanPick, bool)> {
    let (v, marks) = v.trim().strip_suffix(" marks").map_or((v.trim(), false), |w| (w.trim_end(), true)); match v { // STRIAMARKERSPANMARKS (SR9628): the `marks` form (file tail)
        "marker-span-longest" => Some((SpanPick::Longest, marks)),
        "marker-span-shortest" => Some((SpanPick::Shortest, marks)), "marker-span-here" => Some((SpanPick::Here, marks)), "marker-span-next" => Some((SpanPick::Next, marks)), "marker-span-prev" => Some((SpanPick::Prev, marks)), // STRIAMARKERSPANSTEP (SR9692): the next / prev picks (file tail); STRIAMARKERSPANHERE (SR9645): the here pick (file tail)
        _ => None,
    }
}

impl EditorState {
    /// STRIAMARKERSPANSEEK (SR9596): the longest (`longest`) or shortest marker-to-marker span as its `(start, end)`
    /// markers, off SR9585's lifted pick `marker_span_pick`; `None` under two markers.
    pub fn marker_span_seek_target(&self, pick: impl Into<SpanPick>) -> Option<(&crate::Marker, &crate::Marker)> {
        match Into::<SpanPick>::into(pick) { SpanPick::Here => self.marker_span_around(self.playhead), s @ (SpanPick::Next | SpanPick::Prev) => self.marker_span_step(self.playhead, s == SpanPick::Next), p => self.marker_span_pick().map(|s| if p == SpanPick::Longest { s[0] } else { s[1] }) } // STRIAMARKERSPANSTEP (SR9692): the span after / before the playhead's (file tail); STRIAMARKERSPANHERE (SR9645): the span around the playhead (file tail)
    }
    /// STRIAMARKERSPANSEEK (SR9596): the playhead to the starting marker of the longest (shortest) span through `seek`;
    /// false when there is no span or the starting marker lies past `timeline.end()` (the playhead stays). No commit.
    pub fn marker_span_seek(&mut self, longest: impl Into<SpanPick>) -> bool {
        let end = self.timeline.end().max(0);
        match self.marker_span_seek_target(longest).map(|(a, _)| a.at) {
            Some(x) if x <= end => {
                self.seek(x);
                true
            }
            _ => false,
        }
    }
    /// STRIAMARKERSPANSEEK (SR9596): what the span word `v` did, read after it: `Ok` the note
    /// `marker-span-longest: A .. B <length>, at <tc>`, `Err` the refusal `marker-span-longest: no span` or
    /// `marker-span-longest: marker past the end at <tc>`; `None` for any other word.
    pub fn marker_span_seek_say(&self, v: &str) -> Option<Result<alloc::string::String, alloc::string::String>> {
        let (longest, marks) = marker_span_seek_word(v)?; if marks { return Some(self.marker_span_marks_say(longest)); } // STRIAMARKERSPANMARKS (SR9628): the `marks` form's words (file tail)
        let (w, tl) = (v.trim(), &self.timeline);
        Some(match self.marker_span_seek_target(longest) {
            None => Err(self.marker_span_none(w, longest)),
            Some((a, _)) if a.at > tl.end().max(0) => Err(alloc::format!("{w}: marker past the end at {}", jump_tc(tl, a.at))),
            Some((a, b)) => Ok(alloc::format!("{w}: {} .. {} {}, at {}", a.name, b.name, jump_tc(tl, b.at - a.at), jump_tc(tl, a.at))),
        })
    }
}

#[cfg(test)]
mod striamarkerspanseek_tests {
    use super::*;
    use crate::{Clip, Kind, Timeline};

    /// One video clip 0..400 at 25 fps, the first clip selected.
    fn st() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 500);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 400, 0)];
        let mut s = EditorState::new(tl);
        s.select(0, 0).unwrap();
        s
    }

    /// STRIAMARKERSPANSEEK M3: both words seek through the dispatch to the extreme span's start and word it; no undo
    /// step, the timeline and selection unchanged; the note's longest / shortest still come from the same pick.
    #[test]
    fn striamarkerspanseek_seeks_both_extremes() {
        let mut s = st();
        s.timeline = s.timeline.mark(25, "M1").unwrap().mark(150, "M2").unwrap().mark(212, "M3").unwrap().mark(375, "M4").unwrap();
        s.seek(10);
        let (tl0, sel0) = (s.timeline.clone(), s.selection);
        assert_eq!(s.verb("marker-span-longest"), Some(Ok(())));
        assert_eq!(s.playhead, 212, "M3 .. M4 is 163 ticks");
        assert_eq!(s.marker_span_seek_say("marker-span-longest"), Some(Ok("marker-span-longest: M3 .. M4 00:00:06:13, at 00:00:08:12".into())));
        assert_eq!(s.verb(" marker-span-shortest "), Some(Ok(())));
        assert_eq!(s.playhead, 150, "M2 .. M3 is 62 ticks");
        assert_eq!(s.marker_span_seek_say("marker-span-shortest"), Some(Ok("marker-span-shortest: M2 .. M3 00:00:02:12, at 00:00:06:00".into())));
        assert_eq!((s.undo_depth(), s.selection), (0, sel0));
        assert!(!s.undo(), "a seek is not an undo step");
        assert_eq!(s.timeline, tl0);
        assert!(s.marker_spans().ends_with("(longest M3 .. M4, shortest M2 .. M3)"), "the note reads the same pick");
    }

    /// STRIAMARKERSPANSEEK M3: a tie keeps the earlier span for both words.
    #[test]
    fn striamarkerspanseek_tie_keeps_the_earlier() {
        let mut s = st();
        s.timeline = s.timeline.mark(0, "A").unwrap().mark(25, "B").unwrap().mark(50, "C").unwrap().mark(75, "D").unwrap();
        s.seek(60);
        assert!(s.marker_span_seek(true));
        assert_eq!(s.playhead, 0);
        s.seek(60);
        assert!(s.marker_span_seek(false));
        assert_eq!(s.playhead, 0);
        assert_eq!(s.marker_span_seek_target(true).map(|(a, b)| (a.name.as_str(), b.name.as_str())), Some(("A", "B")));
    }

    /// STRIAMARKERSPANSEEK M3: no marker and one marker refuse `no span`; a starting marker past the end refuses with the
    /// chain's text and the playhead stays.
    #[test]
    fn striamarkerspanseek_refusals() {
        let mut s = st();
        s.seek(30);
        assert_eq!(s.verb("marker-span-longest"), Some(Ok(())));
        assert_eq!(s.playhead, 30);
        assert_eq!(s.marker_span_seek_say("marker-span-longest"), Some(Err("marker-span-longest: no span".into())));
        s.timeline = s.timeline.mark(100, "M1").unwrap();
        assert!(!s.marker_span_seek(false));
        assert_eq!(s.marker_span_seek_say("marker-span-shortest"), Some(Err("marker-span-shortest: no span".into())));
        // 100 .. 425 is the longest span, 425 .. 450 the shortest: only the shortest starts past the end (400)
        s.timeline = s.timeline.mark(425, "M2").unwrap().mark(450, "M3").unwrap();
        assert!(!s.marker_span_seek(false));
        assert_eq!(s.playhead, 30, "the playhead stays");
        assert_eq!(s.marker_span_seek_say("marker-span-shortest"), Some(Err("marker-span-shortest: marker past the end at 00:00:17:00".into())));
        assert!(s.marker_span_seek(true));
        assert_eq!(s.playhead, 100);
        assert_eq!(s.undo_depth(), 0);
    }

    /// STRIAMARKERSPANSEEK M3: a non-integer time base words the ticks; the word parser, trimmed; other words are `None`.
    #[test]
    fn striamarkerspanseek_ticks_and_word() {
        let mut s = st();
        s.timeline = s.timeline.mark(25, "R").unwrap().mark(150, "M2").unwrap();
        s.timeline.tb = crate::Timebase { num: 1001, den: 30000 };
        assert_eq!(s.timeline.fps(), None);
        assert!(s.marker_span_seek(true));
        assert_eq!(s.marker_span_seek_say("marker-span-longest"), Some(Ok("marker-span-longest: R .. M2 125, at 25".into())));
        assert_eq!(marker_span_seek_word(" marker-span-longest "), Some((SpanPick::Longest, false)));
        assert_eq!(marker_span_seek_word("marker-span-shortest"), Some((SpanPick::Shortest, false)));
        for v in ["marker-spans", "marker-span", "marker-span-long", "gap-longest", ""] {
            assert_eq!(marker_span_seek_word(v), None, "{v}");
            assert_eq!(s.marker_span_seek_say(v), None, "{v}");
        }
    }
}

// ---- STRIAMARKERSPANMARKS (LEDGER SR9628): marker-span-longest / -shortest marks set the export marks to the extreme span and seek (named tail block) ----
// The `marks` form of SR9596's span words (parsed by the widened `marker_span_seek_word`): the export marks set to the
// longest (shortest) marker-to-marker span, in at its starting marker and out at its ending marker, through
// `EditorState::set_marks` (THE marks road: one commit, one undo step, it dirties the document; equal marks commit
// nothing), then the playhead seeks the starting marker as the bare word does. The span is off the same
// `marker_span_seek_target` (SR9585's lifted pick). A span whose END lies past `timeline.end().max(0)` is refused (nothing
// changes), as is no span; `marker_span_marks_say` words the result after the word, naming the form:
// `marker-span-longest marks: A .. B <length>, marks <tc> .. <tc>`, refusals `marker-span-longest marks: no span` and the
// chain's `marker-span-longest marks: marker past the end at <tc>` (tc the ending marker). Owed: NLE-MARKER-SPAN-MARKS-KEYS.

impl EditorState {
    /// STRIAMARKERSPANMARKS (SR9628): the export marks to the longest (`longest`) or shortest span through `set_marks`
    /// (one commit), then the playhead to its starting marker; no span or an end past `timeline.end()`: nothing changes.
    pub fn marker_span_marks(&mut self, longest: impl Into<SpanPick>) -> Result<(), EditError> {
        let end = self.timeline.end().max(0);
        match self.marker_span_seek_target(longest).map(|(a, b)| (a.at, b.at)) {
            Some((a, b)) if b <= end => {
                self.set_marks((Some(a), Some(b)))?;
                self.seek(a);
                Ok(())
            }
            _ => Ok(()),
        }
    }
    /// STRIAMARKERSPANMARKS (SR9628): what `marker-span-longest marks` (`marker-span-shortest marks`) did, read after it:
    /// `Ok` the note `<word> marks: A .. B <length>, marks <tc> .. <tc>`, `Err` `<word> marks: no span` or
    /// `<word> marks: marker past the end at <tc>`.
    pub fn marker_span_marks_say(&self, pick: impl Into<SpanPick>) -> Result<alloc::string::String, alloc::string::String> {
        let (pick, tl) = (Into::<SpanPick>::into(pick), &self.timeline); let w = alloc::format!("{} marks", pick.word()); // STRIAMARKERSPANHERE (SR9645): the word off the pick (file tail)
        match self.marker_span_seek_target(pick) {
            None => Err(self.marker_span_none(&w, pick)),
            Some((_, b)) if b.at > tl.end().max(0) => Err(alloc::format!("{w}: marker past the end at {}", jump_tc(tl, b.at))),
            Some((a, b)) => Ok(alloc::format!("{w}: {} .. {} {}, marks {} .. {}", a.name, b.name, jump_tc(tl, b.at - a.at), jump_tc(tl, a.at), jump_tc(tl, b.at))),
        }
    }
}

#[cfg(test)]
mod striamarkerspanmarks_tests {
    use super::*;
    use crate::{Clip, Kind, Timeline};

    /// One video clip 0..400 at 25 fps, the first clip selected.
    fn st() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 500);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 400, 0)];
        let mut s = EditorState::new(tl);
        s.select(0, 0).unwrap();
        s
    }

    /// STRIAMARKERSPANMARKS M3: both forms set the marks to the extreme span through the one commit and seek its start;
    /// one undo step each, and undo puts the marks back.
    #[test]
    fn striamarkerspanmarks_sets_marks_and_seeks() {
        let mut s = st();
        s.timeline = s.timeline.mark(25, "M1").unwrap().mark(150, "M2").unwrap().mark(212, "M3").unwrap().mark(375, "M4").unwrap();
        s.seek(10);
        assert_eq!(s.verb("marker-span-longest marks"), Some(Ok(())));
        assert_eq!((s.timeline.marks, s.playhead, s.undo_depth()), ((Some(212), Some(375)), 212, 1));
        assert_eq!(
            s.marker_span_seek_say("marker-span-longest marks"),
            Some(Ok("marker-span-longest marks: M3 .. M4 00:00:06:13, marks 00:00:08:12 .. 00:00:15:00".into()))
        );
        assert!(s.undo());
        assert_eq!(s.timeline.marks, (None, None));
        assert_eq!(s.verb(" marker-span-shortest  marks "), Some(Ok(())));
        assert_eq!((s.timeline.marks, s.playhead, s.undo_depth()), ((Some(150), Some(212)), 150, 1));
        assert_eq!(
            s.marker_span_seek_say("marker-span-shortest marks"),
            Some(Ok("marker-span-shortest marks: M2 .. M3 00:00:02:12, marks 00:00:06:00 .. 00:00:08:12".into()))
        );
        assert_eq!(s.marker_span_seek_say("marker-span-shortest"), Some(Ok("marker-span-shortest: M2 .. M3 00:00:02:12, at 00:00:06:00".into())), "the bare word's note unchanged");
    }

    /// STRIAMARKERSPANMARKS M3: the same marks again commit nothing (no second undo step), the seek still lands.
    #[test]
    fn striamarkerspanmarks_same_marks_no_step() {
        let mut s = st();
        s.timeline = s.timeline.mark(25, "M1").unwrap().mark(150, "M2").unwrap();
        assert!(s.marker_span_marks(true).is_ok());
        assert_eq!(s.undo_depth(), 1);
        s.seek(300);
        assert!(s.marker_span_marks(false).is_ok());
        assert_eq!((s.timeline.marks, s.playhead, s.undo_depth()), ((Some(25), Some(150)), 25, 1));
    }

    /// STRIAMARKERSPANMARKS M3: no marker, one marker and a span ending past the end refuse with the form named; the
    /// marks, playhead and undo depth stay.
    #[test]
    fn striamarkerspanmarks_refusals() {
        let mut s = st();
        s.seek(30);
        assert_eq!(s.verb("marker-span-longest marks"), Some(Ok(())));
        assert_eq!(s.marker_span_seek_say("marker-span-longest marks"), Some(Err("marker-span-longest marks: no span".into())));
        s.timeline = s.timeline.mark(100, "M1").unwrap();
        assert_eq!(s.verb("marker-span-shortest marks"), Some(Ok(())));
        assert_eq!(s.marker_span_seek_say("marker-span-shortest marks"), Some(Err("marker-span-shortest marks: no span".into())));
        // 100 .. 425 the longest, 425 .. 450 the shortest: both end past the end (400)
        s.timeline = s.timeline.mark(425, "M2").unwrap().mark(450, "M3").unwrap();
        assert_eq!(s.verb("marker-span-longest marks"), Some(Ok(())));
        assert_eq!(s.marker_span_seek_say("marker-span-longest marks"), Some(Err("marker-span-longest marks: marker past the end at 00:00:17:00".into())));
        assert_eq!(s.verb("marker-span-shortest marks"), Some(Ok(())));
        assert_eq!(s.marker_span_seek_say("marker-span-shortest marks"), Some(Err("marker-span-shortest marks: marker past the end at 00:00:18:00".into())));
        assert_eq!((s.timeline.marks, s.playhead, s.undo_depth()), ((None, None), 30, 0));
        assert!(s.marker_span_seek(true), "the bare word still seeks the start (100 is inside)");
        assert_eq!(s.playhead, 100);
    }

    /// STRIAMARKERSPANMARKS M3: the widened word parser; near shapes are not it.
    #[test]
    fn striamarkerspanmarks_word() {
        assert_eq!(marker_span_seek_word("marker-span-longest marks"), Some((SpanPick::Longest, true)));
        assert_eq!(marker_span_seek_word(" marker-span-shortest marks "), Some((SpanPick::Shortest, true)));
        assert_eq!(marker_span_seek_word("marker-span-longest"), Some((SpanPick::Longest, false)));
        for v in ["marks", " marks", "marker-span-longest marks x", "marker-span-longestmarks", "marker-spans marks", "marker-span-longest mark"] {
            assert_eq!(marker_span_seek_word(v), None, "{v}");
        }
    }
}

// ---- STRIAMARKERSPANHERE (LEDGER SR9645): marker-span-here, the span around the playhead (named tail block) ----
// `marker-span-here` is the third pick of SR9596's span words (parsed by `marker_span_seek_word`, found by
// `marker_span_seek_target`, worded by `marker_span_seek_say` / SR9628's `marker_span_marks_say`): the span the PLAYHEAD
// is in, between the last marker at or before it and the first marker after it (a playhead on a marker is in the span
// that starts there). The bare word seeks its starting marker (no commit); `marker-span-here marks` sets the export marks
// to it through SR9628's `marker_span_marks` (THE marks road `set_marks`: one commit). Before the first marker, at or
// after the last, or under two markers there is no span: `marker-span-here: no span at <tc>` (tc the playhead); the
// marks form refuses an ending marker past `timeline.end()` with the chain's `marker past the end at <tc>`.
// Owed: NLE-MARKER-SPAN-HERE-KEYS.

/// STRIAMARKERSPANHERE (SR9645): which span the span words pick: the longest, the shortest, or the one around the
/// playhead. `true` is `Longest` and `false` `Shortest` (SR9596's bool).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpanPick {
    Longest,
    Shortest,
    Here, Next, Prev, // STRIAMARKERSPANSTEP (SR9692): the span after / before the playhead's (file tail)
}

impl From<bool> for SpanPick {
    fn from(longest: bool) -> Self {
        if longest { SpanPick::Longest } else { SpanPick::Shortest }
    }
}

impl SpanPick {
    /// STRIAMARKERSPANHERE (SR9645): the bare word of this pick.
    pub fn word(self) -> &'static str {
        match self {
            SpanPick::Longest => "marker-span-longest",
            SpanPick::Shortest => "marker-span-shortest",
            SpanPick::Here => "marker-span-here", SpanPick::Next => "marker-span-next", SpanPick::Prev => "marker-span-prev", // STRIAMARKERSPANSTEP (SR9692): the step words (file tail)
        }
    }
}

impl EditorState {
    /// STRIAMARKERSPANHERE (SR9645): the span around tick `t` as its `(start, end)` markers: the last marker at or before
    /// `t` and the first after it; `None` before the first marker or at / after the last (`Timeline.markers` is strictly
    /// ascending).
    pub fn marker_span_around(&self, t: i64) -> Option<(&crate::Marker, &crate::Marker)> {
        let ms = &self.timeline.markers;
        let i = self.marker_span_index(t); // STRIAMARKERSPANSTEP (SR9692): the one index, lifted (file tail)
        if i == 0 {
            return None;
        }
        Some((ms.get(i - 1)?, ms.get(i)?))
    }
    /// STRIAMARKERSPANHERE (SR9645): the no-span refusal after the word `w`: `<w>: no span`, the here pick naming the
    /// playhead `<w>: no span at <tc>`.
    fn marker_span_none(&self, w: &str, pick: SpanPick) -> alloc::string::String {
        match pick {
            SpanPick::Here => alloc::format!("{w}: no span at {}", jump_tc(&self.timeline, self.playhead)), SpanPick::Next => alloc::format!("{w}: no span after {}", jump_tc(&self.timeline, self.playhead)), SpanPick::Prev => alloc::format!("{w}: no span before {}", jump_tc(&self.timeline, self.playhead)), // STRIAMARKERSPANSTEP (SR9692): the step refusals name the playhead (file tail)
            _ => alloc::format!("{w}: no span"),
        }
    }
}

#[cfg(test)]
mod striamarkerspanhere_tests {
    use super::*;
    use crate::{Clip, Kind, Timeline};

    /// One video clip 0..400 at 25 fps, the first clip selected.
    fn st() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 500);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 400, 0)];
        let mut s = EditorState::new(tl);
        s.select(0, 0).unwrap();
        s
    }

    /// STRIAMARKERSPANHERE M3: the bare word seeks the start of the span around the playhead (on a marker: the span
    /// starting there), with no undo step and the timeline untouched.
    #[test]
    fn striamarkerspanhere_seeks_span_start() {
        let mut s = st();
        s.timeline = s.timeline.mark(25, "M1").unwrap().mark(150, "M2").unwrap().mark(212, "M3").unwrap().mark(375, "M4").unwrap();
        let tl0 = s.timeline.clone();
        s.seek(180);
        assert_eq!(s.verb("marker-span-here"), Some(Ok(())));
        assert_eq!((s.playhead, s.undo_depth()), (150, 0));
        assert_eq!(s.marker_span_seek_say("marker-span-here"), Some(Ok("marker-span-here: M2 .. M3 00:00:02:12, at 00:00:06:00".into())));
        s.seek(212);
        assert_eq!(s.verb(" marker-span-here "), Some(Ok(())));
        assert_eq!((s.playhead, s.undo_depth()), (212, 0));
        assert_eq!(s.marker_span_seek_say("marker-span-here"), Some(Ok("marker-span-here: M3 .. M4 00:00:06:13, at 00:00:08:12".into())));
        assert_eq!(s.timeline, tl0);
        assert_eq!(s.marker_span_around(24), None);
        assert_eq!(s.marker_span_around(25).map(|(a, b)| (a.at, b.at)), Some((25, 150)));
        assert_eq!(s.marker_span_around(374).map(|(a, b)| (a.at, b.at)), Some((212, 375)));
        assert_eq!(s.marker_span_around(375), None);
    }

    /// STRIAMARKERSPANHERE M3: no marker, one marker, before the first and on / after the last refuse naming the
    /// playhead, both forms; the playhead, marks and undo depth stay.
    #[test]
    fn striamarkerspanhere_refusals() {
        let mut s = st();
        s.seek(30);
        assert_eq!(s.verb("marker-span-here"), Some(Ok(())));
        assert_eq!(s.marker_span_seek_say("marker-span-here"), Some(Err("marker-span-here: no span at 00:00:01:05".into())));
        s.timeline = s.timeline.mark(100, "M1").unwrap();
        assert_eq!(s.verb("marker-span-here"), Some(Ok(())));
        assert_eq!(s.marker_span_seek_say("marker-span-here"), Some(Err("marker-span-here: no span at 00:00:01:05".into())));
        s.seek(100);
        assert_eq!(s.verb("marker-span-here marks"), Some(Ok(())));
        assert_eq!(s.marker_span_seek_say("marker-span-here marks"), Some(Err("marker-span-here marks: no span at 00:00:04:00".into())));
        s.timeline = s.timeline.mark(200, "M2").unwrap();
        s.seek(50);
        assert_eq!(s.verb("marker-span-here"), Some(Ok(())));
        assert_eq!(s.marker_span_seek_say("marker-span-here"), Some(Err("marker-span-here: no span at 00:00:02:00".into())));
        s.seek(300);
        assert_eq!(s.verb("marker-span-here marks"), Some(Ok(())));
        assert_eq!(s.marker_span_seek_say("marker-span-here marks"), Some(Err("marker-span-here marks: no span at 00:00:12:00".into())));
        assert_eq!((s.timeline.marks, s.playhead, s.undo_depth()), ((None, None), 300, 0));
        assert_eq!(s.marker_span_seek_say("marker-span-longest"), Some(Ok("marker-span-longest: M1 .. M2 00:00:04:00, at 00:00:04:00".into())), "the longest word unchanged");
    }

    /// STRIAMARKERSPANHERE M3: the marks form sets the marks to the span around the playhead through the one commit and
    /// seeks its start; undo puts them back; an ending marker past the end refuses and nothing moves.
    #[test]
    fn striamarkerspanhere_marks() {
        let mut s = st();
        s.timeline = s.timeline.mark(25, "M1").unwrap().mark(150, "M2").unwrap().mark(212, "M3").unwrap().mark(450, "M4").unwrap();
        s.seek(180);
        assert_eq!(s.verb("marker-span-here marks"), Some(Ok(())));
        assert_eq!((s.timeline.marks, s.playhead, s.undo_depth()), ((Some(150), Some(212)), 150, 1));
        assert_eq!(
            s.marker_span_seek_say("marker-span-here marks"),
            Some(Ok("marker-span-here marks: M2 .. M3 00:00:02:12, marks 00:00:06:00 .. 00:00:08:12".into()))
        );
        assert!(s.undo());
        assert_eq!(s.timeline.marks, (None, None));
        s.seek(300);
        assert_eq!(s.verb("marker-span-here marks"), Some(Ok(())));
        assert_eq!(s.marker_span_seek_say("marker-span-here marks"), Some(Err("marker-span-here marks: marker past the end at 00:00:18:00".into())));
        assert_eq!((s.timeline.marks, s.playhead, s.undo_depth()), ((None, None), 300, 0));
        assert!(s.marker_span_seek(SpanPick::Here), "the bare word seeks the start (212 is inside)");
        assert_eq!(s.playhead, 212);
    }

    /// STRIAMARKERSPANHERE M3: the widened parser and the pick's word; near shapes are not it.
    #[test]
    fn striamarkerspanhere_word() {
        assert_eq!(marker_span_seek_word("marker-span-here"), Some((SpanPick::Here, false)));
        assert_eq!(marker_span_seek_word(" marker-span-here marks "), Some((SpanPick::Here, true)));
        assert_eq!((SpanPick::from(true), SpanPick::from(false)), (SpanPick::Longest, SpanPick::Shortest));
        assert_eq!((SpanPick::Longest.word(), SpanPick::Shortest.word(), SpanPick::Here.word()), ("marker-span-longest", "marker-span-shortest", "marker-span-here"));
        for v in ["marker-span-her", "marker-span-here x", "marker-span-heremarks", "span-here", "marker-span-here mark"] {
            assert_eq!(marker_span_seek_word(v), None, "{v}");
        }
    }
}

// ---- STRIAMARKERSPANSTEP (LEDGER SR9692): marker-span-next / -prev, the span after / before the playhead's (named tail block) ----
// `marker-span-next` / `marker-span-prev` are the fourth and fifth picks of SR9596's span words (parsed by
// `marker_span_seek_word`, found by `marker_span_seek_target`, worded by `marker_span_seek_say` / SR9628's
// `marker_span_marks_say`): the span AFTER / BEFORE the one the playhead is in, stepped from SR9645's index (lifted here as
// `marker_span_index`, which `marker_span_around` now reads). Before the first marker `next` is the first span; at or after
// the last marker `prev` is the last span. The bare word seeks the span's starting marker (no commit); the ` marks` form
// sets the export marks to it through SR9628's `marker_span_marks` (THE marks road `set_marks`: one commit). No such span:
// `<word>: no span after <tc>` / `<word>: no span before <tc>` (tc the playhead). How they differ from SR894's
// `marker+` / `marker-`: `marker+` lands on the last marker though no span starts there (`marker-span-next` refuses), and
// `marker-` from inside a span lands on that span's own start (`marker-span-prev` on the previous span's). The face words
// the note BEFORE the verb acts (nle_face.rs `marker_span_seek_verb`): a stepping pick re-read after its seek would step
// twice. Owed: NLE-MARKER-SPAN-STEP-KEYS.

impl EditorState {
    /// STRIAMARKERSPANSTEP (SR9692): how many markers lie at or before tick `t` (`Timeline.markers` is strictly
    /// ascending): the span around `t` is `(i - 1, i)`, the next `(i, i + 1)`, the previous `(i - 2, i - 1)`.
    pub fn marker_span_index(&self, t: i64) -> usize {
        self.timeline.markers.partition_point(|m| m.at <= t)
    }
    /// STRIAMARKERSPANSTEP (SR9692): the span after (`next`) or before the one around tick `t`, as its `(start, end)`
    /// markers; `None` when there is no such span.
    pub fn marker_span_step(&self, t: i64, next: bool) -> Option<(&crate::Marker, &crate::Marker)> {
        let (ms, i) = (&self.timeline.markers, self.marker_span_index(t));
        if next {
            Some((ms.get(i)?, ms.get(i + 1)?))
        } else {
            Some((ms.get(i.checked_sub(2)?)?, ms.get(i - 1)?))
        }
    }
}

#[cfg(test)]
mod striamarkerspanstep_tests {
    use super::*;
    use crate::{Clip, Kind, Timeline};

    /// One video clip 0..400 at 25 fps, the first clip selected, markers M1 25, M2 150, M3 212 and M4 at `last`.
    fn st(last: i64) -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 500);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 400, 0)];
        let mut s = EditorState::new(tl);
        s.select(0, 0).unwrap();
        s.timeline = s.timeline.mark(25, "M1").unwrap().mark(150, "M2").unwrap().mark(212, "M3").unwrap().mark(last, "M4").unwrap();
        s
    }

    /// STRIAMARKERSPANSTEP M3: `marker-span-next` seeks the start of the span after the playhead's (before the first
    /// marker: the first span; on a marker: the span after the one it starts), worded before it acts; no undo step, the
    /// timeline untouched; no span after refuses naming the playhead, where `marker+` still lands on the last marker.
    #[test]
    fn striamarkerspanstep_next() {
        let mut s = st(375);
        let tl0 = s.timeline.clone();
        s.seek(0);
        assert_eq!(s.marker_span_seek_say("marker-span-next"), Some(Ok("marker-span-next: M1 .. M2 00:00:05:00, at 00:00:01:00".into())));
        assert_eq!(s.verb("marker-span-next"), Some(Ok(())));
        assert_eq!((s.playhead, s.undo_depth()), (25, 0));
        s.seek(180);
        assert_eq!(s.marker_span_seek_say(" marker-span-next "), Some(Ok("marker-span-next: M3 .. M4 00:00:06:13, at 00:00:08:12".into())));
        assert_eq!(s.verb(" marker-span-next "), Some(Ok(())));
        assert_eq!((s.playhead, s.undo_depth()), (212, 0));
        s.seek(150);
        assert_eq!(s.verb("marker-span-next"), Some(Ok(())));
        assert_eq!(s.playhead, 212, "on M2: the span after M2 .. M3");
        s.seek(250);
        assert_eq!(s.marker_span_seek_say("marker-span-next"), Some(Err("marker-span-next: no span after 00:00:10:00".into())));
        assert_eq!(s.verb("marker-span-next"), Some(Ok(())));
        assert_eq!((s.playhead, s.undo_depth()), (250, 0));
        assert_eq!(s.timeline, tl0);
        assert_eq!(s.verb("marker+"), Some(Ok(())));
        assert_eq!(s.playhead, 375, "marker+ lands on the last marker; no span starts there");
    }

    /// STRIAMARKERSPANSTEP M3: `marker-span-prev` seeks the start of the span before the playhead's (at or after the
    /// last marker: the last span); in the first span or before it refuses naming the playhead; `marker-` from inside a
    /// span lands on that span's own start instead.
    #[test]
    fn striamarkerspanstep_prev() {
        let mut s = st(375);
        s.seek(180);
        assert_eq!(s.marker_span_seek_say("marker-span-prev"), Some(Ok("marker-span-prev: M1 .. M2 00:00:05:00, at 00:00:01:00".into())));
        assert_eq!(s.verb("marker-span-prev"), Some(Ok(())));
        assert_eq!((s.playhead, s.undo_depth()), (25, 0));
        s.seek(375);
        assert_eq!(s.marker_span_seek_say("marker-span-prev"), Some(Ok("marker-span-prev: M3 .. M4 00:00:06:13, at 00:00:08:12".into())));
        assert_eq!(s.verb("marker-span-prev"), Some(Ok(())));
        assert_eq!(s.playhead, 212);
        s.seek(390);
        assert_eq!(s.verb("marker-span-prev"), Some(Ok(())));
        assert_eq!(s.playhead, 212, "after the last marker: the last span");
        s.seek(100);
        assert_eq!(s.marker_span_seek_say("marker-span-prev"), Some(Err("marker-span-prev: no span before 00:00:04:00".into())));
        assert_eq!(s.verb("marker-span-prev"), Some(Ok(())));
        assert_eq!((s.playhead, s.undo_depth()), (100, 0));
        s.seek(10);
        assert_eq!(s.marker_span_seek_say("marker-span-prev"), Some(Err("marker-span-prev: no span before 00:00:00:10".into())));
        s.seek(180);
        assert_eq!(s.verb("marker-"), Some(Ok(())));
        assert_eq!(s.playhead, 150, "marker- lands on the playhead's own span start");
        s.timeline.markers.clear();
        assert_eq!(s.marker_span_seek_say("marker-span-next"), Some(Err("marker-span-next: no span after 00:00:06:00".into())));
    }

    /// STRIAMARKERSPANSTEP M3: both marks forms set the marks to the stepped span through the one commit and seek its
    /// start; an ending marker past the end and no span refuse, nothing moving.
    #[test]
    fn striamarkerspanstep_marks() {
        let mut s = st(450);
        s.seek(30);
        assert_eq!(
            s.marker_span_seek_say("marker-span-next marks"),
            Some(Ok("marker-span-next marks: M2 .. M3 00:00:02:12, marks 00:00:06:00 .. 00:00:08:12".into()))
        );
        assert_eq!(s.verb("marker-span-next marks"), Some(Ok(())));
        assert_eq!((s.timeline.marks, s.playhead, s.undo_depth()), ((Some(150), Some(212)), 150, 1));
        assert!(s.undo());
        assert_eq!(s.timeline.marks, (None, None));
        s.seek(180);
        assert_eq!(s.marker_span_seek_say("marker-span-next marks"), Some(Err("marker-span-next marks: marker past the end at 00:00:18:00".into())));
        assert_eq!(s.verb("marker-span-next marks"), Some(Ok(())));
        assert_eq!((s.timeline.marks, s.playhead), ((None, None), 180));
        s.seek(300);
        assert_eq!(
            s.marker_span_seek_say("marker-span-prev marks"),
            Some(Ok("marker-span-prev marks: M2 .. M3 00:00:02:12, marks 00:00:06:00 .. 00:00:08:12".into()))
        );
        assert_eq!(s.verb("marker-span-prev marks"), Some(Ok(())));
        assert_eq!((s.timeline.marks, s.playhead), ((Some(150), Some(212)), 150));
        let d = s.undo_depth();
        s.seek(30);
        assert_eq!(s.marker_span_seek_say("marker-span-prev marks"), Some(Err("marker-span-prev marks: no span before 00:00:01:05".into())));
        assert_eq!(s.verb("marker-span-prev marks"), Some(Ok(())));
        assert_eq!((s.timeline.marks, s.playhead, s.undo_depth()), ((Some(150), Some(212)), 30, d));
    }

    /// STRIAMARKERSPANSTEP M3: the widened parser and the picks' words; near shapes are not it; every older word parses
    /// as before.
    #[test]
    fn striamarkerspanstep_word() {
        assert_eq!(marker_span_seek_word("marker-span-next"), Some((SpanPick::Next, false)));
        assert_eq!(marker_span_seek_word(" marker-span-prev marks "), Some((SpanPick::Prev, true)));
        assert_eq!((SpanPick::Next.word(), SpanPick::Prev.word()), ("marker-span-next", "marker-span-prev"));
        assert_eq!(marker_span_seek_word("marker-span-here"), Some((SpanPick::Here, false)));
        assert_eq!(marker_span_seek_word("marker-span-longest marks"), Some((SpanPick::Longest, true)));
        for v in ["marker-span-nex", "marker-span-next x", "marker-span-nextmarks", "span-next", "marker-span-prev mark", "marker-span-previous"] {
            assert_eq!(marker_span_seek_word(v), None, "{v}");
        }
    }

    /// STRIAMARKERSPANSTEP M3: the lifted index; `marker_span_around` reads it unchanged; the step at the edges.
    #[test]
    fn striamarkerspanstep_index() {
        let s = st(375);
        let at = |p: Option<(&crate::Marker, &crate::Marker)>| p.map(|(a, b)| (a.at, b.at));
        assert_eq!([s.marker_span_index(0), s.marker_span_index(25), s.marker_span_index(211), s.marker_span_index(375)], [0, 1, 2, 4]);
        assert_eq!((at(s.marker_span_around(24)), at(s.marker_span_around(25)), at(s.marker_span_around(375))), (None, Some((25, 150)), None));
        assert_eq!((at(s.marker_span_step(0, true)), at(s.marker_span_step(0, false))), (Some((25, 150)), None));
        assert_eq!((at(s.marker_span_step(400, true)), at(s.marker_span_step(400, false))), (None, Some((212, 375))));
        assert_eq!((at(s.marker_span_step(150, true)), at(s.marker_span_step(150, false))), (Some((212, 375)), Some((25, 150))));
    }
}
