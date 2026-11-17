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
        let ph = self.playhead; if let Some(r) = self.fill_gap_verb(v) { return Some(r); } if let Some(r) = self.opacity_key_verb(v) { return Some(r); } if let Some(r) = self.opacity_verb(v) { return Some(r); } if let Some(r) = self.size_verb(v) { return Some(r); } if let Some(r) = self.look_verb(v) { return Some(r); } // STRIAOPACITYKEYS (SR9048): `opacity-key` / `opacity-unkey` (file tail); STRIAOPACITY (SR868): `opacity <pct>` (file tail); NLETRANSITIONFACE (SR691): `kind` / `ease` (file tail); NLESIZEPOLICYUI (SR402): the `size` words (file tail)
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

// ---- STRIAOPACITY (LEDGER SR868): the selection's opacity from the editor through the one commit (named tail block) ----
// `opacity <pct>` (percent 0..=100) rides THE verb dispatch both faces call: every selected clip set through
// `Timeline::set_opacity` as ONE commit (one undo step; `edl::write` keeps it as `* UNA ALPHA`). Refused by name: no
// selection `EditError::NoClip`; a bare `opacity`, a word that is not 0..=100, or an audio clip `EditError::Opacity`.
impl EditorState {
    /// Every selected clip at opacity `pct` (percent), one commit; nothing commits when each already has it.
    pub fn set_opacity(&mut self, pct: u8) -> Result<(), EditError> {
        if self.set.is_empty() {
            return Err(EditError::NoClip);
        }
        let picks = self.set.clone();
        let tl = self.timeline.set_opacity(&picks, pct)?;
        if tl != self.timeline {
            self.commit(tl);
        }
        Ok(())
    }
    /// The `opacity` word of [`EditorState::verb`]; `None` when `v` is not an `opacity` verb.
    fn opacity_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        if let Some(d) = opacity_step(v) { return Some(self.step_opacity_each(d)); } let mut w = v.split_ascii_whitespace(); // STRIAOPACITYFACE (SR898): the `opacity-` / `opacity+` step words (file tail); STRIAOPACITYMORE (SR958): each clip of the set from its own value (file tail)
        if w.next() != Some("opacity") {
            return None;
        }
        Some(match (w.next().and_then(|p| p.parse::<u8>().ok()).filter(|&p| p <= crate::OPAQUE), w.next()) {
            (Some(p), None) => self.set_opacity(p),
            _ => Err(EditError::Opacity),
        })
    }
}

// ---- STRIAOPACITYFACE (LEDGER SR898): the opacity step words (named tail block) ----
// `opacity-` / `opacity+` (the face's buttons) step the primary selected clip's opacity by [`OPACITY_STEP`] percent,
// clamped to 0..=[`crate::OPAQUE`], and set the whole selection to it through SR868's `EditorState::set_opacity` (ONE
// commit; at a bound nothing commits). Refused by name: no selection `EditError::NoClip`; an audio clip `EditError::Opacity`.

/// STRIAOPACITYFACE: one opacity step (percent).
pub const OPACITY_STEP: i16 = 10;

/// STRIAOPACITYFACE: the step of an opacity step word; `None` for every other word.
fn opacity_step(v: &str) -> Option<i16> {
    match v {
        "opacity-" => Some(-OPACITY_STEP),
        "opacity+" => Some(OPACITY_STEP),
        _ => None,
    }
}

impl EditorState {
    /// STRIAOPACITYFACE: the selection at the primary selected clip's opacity + `d` (percent, clamped), one commit.
    pub fn step_opacity(&mut self, d: i16) -> Result<(), EditError> {
        let base = self.selected().ok_or(EditError::NoClip)?.opacity;
        let pct = (base as i16 + d).clamp(0, crate::OPAQUE as i16) as u8;
        self.set_opacity(pct)
    }
}

// ---- STRIAOPACITYMORE (LEDGER SR958): each clip of a set stepped from its own opacity (named tail block) ----
// `opacity-` / `opacity+` step EVERY selected clip from its OWN percent by `d` (clamped to 0..=[`crate::OPAQUE`]), folding
// SR868's `Timeline::set_opacity` over the set into ONE timeline and ONE commit (nothing commits when no clip moves).
// Refused by name: no selection `EditError::NoClip`; an audio clip stepped below opaque `EditError::Opacity` (validate).
impl EditorState {
    /// STRIAOPACITYMORE: every selected clip at its own opacity + `d` (percent, clamped), one commit.
    pub fn step_opacity_each(&mut self, d: i16) -> Result<(), EditError> {
        if self.set.is_empty() {
            return Err(EditError::NoClip);
        }
        let mut tl = self.timeline.clone();
        for &(track, idx) in &self.set {
            let own = tl.tracks.get(track).and_then(|t| t.clips.get(idx)).ok_or(EditError::NoClip)?.opacity;
            let pct = (own as i16 + d).clamp(0, crate::OPAQUE as i16) as u8;
            tl = match key_step(&tl, (track, idx), self.playhead, d) { Some(r) => r?, None => tl.set_opacity(&[(track, idx)], pct)? }; // STRIAOPACITYKEYSFACE (SR9085): a keyed clip writes its point at the playhead (file tail)
        }
        if tl != self.timeline {
            self.commit(tl);
        }
        Ok(())
    }
}

// ---- STRIAOPACITYKEYS (LEDGER SR9048): the opacity point words through the one commit (named tail block) ----
// `opacity-key [<pct>]` sets (or replaces) an opacity point at the playhead on every selected clip under it (bare: the
// clip's own `opacity_at(playhead)`, pinning the curve there); `opacity-unkey` removes the point at the playhead. Each is
// ONE commit through `Timeline::set_opacity_key` / `clear_opacity_key` (nothing commits when nothing changes). Refused by
// name: no selection `EditError::NoClip`; no selected clip under the playhead, a full clip, or no point to clear
// `EditError::OpacityKey`; a percent that is not 0..=100, an extra word, or an audio clip `EditError::Opacity`.
impl EditorState {
    /// STRIAOPACITYKEYS: an opacity point at the playhead on each selected clip under it, at `pct` (or its own value).
    pub fn set_opacity_key(&mut self, pct: Option<u8>) -> Result<(), EditError> {
        if self.set.is_empty() {
            return Err(EditError::NoClip);
        }
        let tl = self.timeline.set_opacity_key(&self.set, self.playhead, pct)?;
        if tl != self.timeline {
            self.commit(tl);
        }
        Ok(())
    }
    /// STRIAOPACITYKEYS: the opacity point at the playhead removed from each selected clip under it.
    pub fn clear_opacity_key(&mut self) -> Result<(), EditError> {
        if self.set.is_empty() {
            return Err(EditError::NoClip);
        }
        let tl = self.timeline.clear_opacity_key(&self.set, self.playhead)?;
        self.commit(tl);
        Ok(())
    }
    /// STRIAOPACITYKEYS: the `opacity-key` / `opacity-unkey` words of [`EditorState::verb`]; `None` for any other word.
    fn opacity_key_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let mut w = v.split_ascii_whitespace();
        match w.next() {
            Some("opacity-key") => Some(match (w.next(), w.next()) {
                (None, _) => self.set_opacity_key(None),
                (Some(p), None) => match p.parse::<u8>().ok().filter(|&p| p <= crate::OPAQUE) {
                    Some(p) => self.set_opacity_key(Some(p)),
                    None => Err(EditError::Opacity),
                },
                _ => Err(EditError::Opacity),
            }),
            Some("opacity-unkey") => Some(match w.next() {
                None => self.clear_opacity_key(),
                Some(_) => Err(EditError::Opacity),
            }),
            _ => None,
        }
    }
}

// ---- STRIAOPACITYKEYSFACE (LEDGER SR9085): the opacity step on a keyed clip writes the point at the playhead (named tail block) ----
// `opacity-` / `opacity+` (SR958's `step_opacity_each`) on a clip WITH opacity points step the curve, not the static
// percent the points override: the point at the playhead is set (replaced, or inserted there) to the clip's
// `opacity_at(playhead)` + `d`, clamped to 0..=[`crate::OPAQUE`], through SR9048's `Timeline::set_opacity_key`. A keyed
// clip not under the playhead, or full, is refused by name (`EditError::OpacityKey`); an unkeyed clip keeps SR958's road.

/// STRIAOPACITYKEYSFACE: the step of `pick` on `tl` when it carries opacity points; `None` for an unkeyed clip.
fn key_step(tl: &crate::Timeline, pick: (usize, usize), ph: i64, d: i16) -> Option<Result<crate::Timeline, EditError>> {
    let c = tl.tracks.get(pick.0)?.clips.get(pick.1)?;
    if c.opacity_keys.is_empty() {
        return None;
    }
    let pct = (c.opacity_at(ph) as i16 + d).clamp(0, crate::OPAQUE as i16) as u8;
    Some(tl.set_opacity_key(&[pick], ph, Some(pct)))
}

// ---- STRIACLIPFILLGAP (LEDGER SR9361): `fill-gap` puts the selected clip's out edge on the next clip's start (named tail block) ----
// `fill-gap` rides THE verb dispatch both faces call: every selected clip's out point moves by exactly the gap to the
// next clip on its track, through [`EditorState::fill_set`] (`Timeline::trim_out` and the ONE commit: one undo step). Every
// refusal past the gap check is trim_out's own (a source too short for the whole gap `OutOfSource`, a to-black at the out
// edge, a handle): nothing is filled partway. Refused by name: no selection `EditError::NoClip`; no next clip, or a next
// clip butted to the selected one, `EditError::NoGap`. Every selected clip (SR9379); at 1x a gap of g timeline
// ticks is g source ticks (owed NLE-FILL-GAP-RATE at the speed chain's fold).
impl EditorState {
    /// STRIACLIPFILLGAP: every selected clip's out edge on the next clip's start (SR9379 `fill_set`), one commit.
    pub fn fill_gap(&mut self) -> Result<(), EditError> {
        self.fill_set(Edge::Out, false, false).map(|_| ()) // STRIAFILLGAPSKIP (SR9514): the counts dropped; STRIAFILLGAPPARTIAL (SR9498): the bare word fills whole gaps only
    }
    /// STRIACLIPFILLGAP: the `fill-gap` word of [`EditorState::verb`]; `None` for any other word.
    fn fill_gap_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        if let Some((_, e, partial, true)) = fill_gap_args(v) { return Some(self.fill_set(e, partial, true).map(|_| ())); } if let Some((w, e, true)) = fill_gaps_args(v) { return Some(if w.starts_with("fill-gaps") { self.fill_gaps_with(e, true).map(|_| ()) } else { self.fill_set(e, true, false).map(|_| ()) }); } match v { "fill-gap" => Some(self.fill_set(Edge::Out, false, false).map(|_| ())), "fill-gap-before" => Some(self.fill_set(Edge::In, false, false).map(|_| ())), "fill-gaps" => Some(self.fill_gaps().map(|_| ())), "fill-gaps-before" => Some(self.fill_gaps_on(Edge::In).map(|_| ())), _ => None } // STRIAFILLGAPSKIP (SR9514): `fill-gap [partial] skip` passes over a clip with no source room (file tail); STRIAFILLGAPPARTIAL (SR9498): `fill-gap partial` / `fill-gap-before partial` through `fill_set`'s partial mode (file tail); STRIAFILLGAPSPARTIAL (SR9470): `fill-gaps partial` / `fill-gaps-before partial` the clamped walk (file tail); STRIAFILLGAPSBEFORE (SR9446): `fill-gaps-before` the in-edge walk; STRIAFILLGAPSALL (SR9420): `fill-gaps` over the selection's track (file tail)
    }
}

// ---- STRIACLIPFILLGAPMORE (LEDGER SR9379): fill-gap-before and both fill words over the selection set (named tail block) ----
// `fill-gap` (out edge on the next clip's start) and `fill-gap-before` (in edge back on the previous clip's end, or on tick
// 0 for the first clip of its track) act on EVERY selected clip: one working value, the picks last first (`picks_desc`, as
// `Timeline::ripple_delete_many` walks them), each fill through the model trim ops `Timeline::trim_out` / `trim_in` (they
// take a pick and own every refusal: a source too short for the whole gap refuses `OutOfSource` / `Negative`, a
// transition, a handle), then ONE `commit` (one undo step). The first refusal refuses the whole word and nothing moves; a
// selected clip with no gap on its side refuses `EditError::NoGap`; no selection `EditError::NoClip`. A trim never reorders
// clips, so the later picks' indices hold across the loop and the selection needs no re-pick.
impl EditorState {
    /// STRIACLIPFILLGAPMORE: fill the gap on `edge`'s side of every selected clip, last clip first, one commit.
    pub fn fill_set(&mut self, edge: Edge, partial: bool, skip: bool) -> Result<(usize, [usize; 4]), EditError> { // STRIAFILLGAPSKIPWHY (SR9544): a skipped count per reason, `FILL_WHY`'s order (file tail); STRIAFILLGAPSKIP (SR9514): `skip` and `(filled, skipped)` (file tail); STRIAFILLGAPPARTIAL (SR9498): `partial` passed to the ONE `fill_step` (file tail)
        self.selection.ok_or(EditError::NoClip)?;
        let (mut tl, mut filled, mut skipped, mut first) = (self.timeline.clone(), 0usize, [0usize; 4], None); // STRIAFILLGAPSKIPWHY (SR9544): the counts by reason; STRIAFILLGAPSKIP (SR9514): the counts and the first skipped refusal
        for pick in crate::picks_desc(&self.timeline, &self.set)? {
            match fill_step(&tl, pick, edge, partial) { Ok(next) => { tl = next; filled += 1 } Err(e) => match fill_why(e, 1).filter(|_| skip) { Some((k, _)) => { skipped[k] += 1; first.get_or_insert(e); } None => return Err(e) } } // STRIAFILLGAPSKIPWHY (SR9544): every per-clip refusal passed over under `skip`, counted by reason (file tail); STRIAFILLGAPSKIP (SR9514): a clip with no source room passed over under `skip`; STRIAFILLGAPPARTIAL (SR9498): the single-clip words pass their mode; STRIAFILLGAPSPARTIAL (SR9470)
        }
        if let (0, Some(e)) = (filled, first) { return Err(e); } self.commit(tl); // STRIAFILLGAPSKIP (SR9514): none filled refuses with the first refusal, nothing committed
        Ok((filled, skipped)) // STRIAFILLGAPSKIP (SR9514): the counts
    }
}

/// STRIACLIPFILLGAPMORE: one clip's gap filled on `tl` by its `edge` through `Timeline::trim_out` / `trim_in`.
fn fill_step(tl: &Timeline, (t, i): (usize, usize), edge: Edge, partial: bool) -> Result<Timeline, EditError> { // STRIAFILLGAPSPARTIAL (SR9470): `partial` clamps the gap to the source's room (file tail)
    let clips = &tl.tracks.get(t).ok_or(EditError::NoTrack)?.clips;
    let c = *clips.get(i).ok_or(EditError::NoClip)?;
    let gap = fill_gap_len(clips, i, c, edge)?; // STRIAFILLGAPSPARTIAL (SR9470): the gap rule lifted into ONE fn (file tail)
    let gap = if partial { fill_room(tl, c, edge, gap)? } else { gap }; if gap <= 0 { // STRIAFILLGAPSPARTIAL (SR9470): a short source fills as far as it allows (file tail)
        return Err(EditError::NoGap);
    }
    match edge {
        Edge::Out => tl.trim_out(t, i, c.src_out + gap),
        Edge::In => tl.trim_in(t, i, c.src_in - gap),
    }
}

// ---- STRIAFILLGAPSALL (LEDGER SR9420): `fill-gaps` fills every gap on the selection's track (named tail block) ----
// `fill-gaps` extends the END of every clip on the primary selection's track out to the next clip, each through the
// parent's one gap rule and trim (`fill_step` with `Edge::Out`: `Timeline::trim_out` owns every refusal), on one working
// value, last clip first, then ONE `commit` (one undo step). A clip with no gap after it is passed over uncounted; a clip
// whose fill refuses (a source too short for the whole gap `OutOfSource`, a transition, a handle) is SKIPPED and counted
// (the parent fills nothing partway). No gap on the track refuses `EditError::NoGap`; every gap skipped refuses with the
// first refusal and nothing moves; no selection `EditError::NoClip`. A trim_out moves no other clip's start, so the walk's
// indices hold and each gap is measured against the next clip's unchanged start.
impl EditorState {
    /// STRIAFILLGAPSALL: fill every gap on the primary selection's track, one commit; `(filled, skipped)`.
    pub fn fill_gaps_with(&mut self, edge: Edge, partial: bool) -> Result<(usize, usize, usize), EditError> { // STRIAFILLGAPSPARTIAL (SR9470): `partial` and `(filled, parts, skipped)`, `fill_gaps_on` wraps it (file tail); STRIAFILLGAPSBEFORE (SR9446): the edge is a parameter, `fill_gaps` wraps it (file tail)
        let (t, _) = self.selection.ok_or(EditError::NoClip)?;
        let n = self.timeline.tracks.get(t).ok_or(EditError::NoTrack)?.clips.len();
        let mut tl = self.timeline.clone();
        let (mut filled, mut parts, mut skipped, mut first) = (0usize, 0usize, 0usize, None); // STRIAFILLGAPSPARTIAL (SR9470): part fills counted apart
        for i in (0..n).rev() { // STRIAFILLGAPSBEFORE (SR9446): every clip; the out edge's last clip is NoGap in `fill_step`
            match fill_step(&tl, (t, i), edge, partial) { // STRIAFILLGAPSPARTIAL (SR9470): the walk passes the mode
                Ok(next) => {
                    tl = next;
                    if partial && fill_gap_left(&tl, (t, i), edge) > 0 { parts += 1 } else { filled += 1 } // STRIAFILLGAPSPARTIAL (SR9470): a gap left after the fill is a part
                }
                Err(EditError::NoGap) => {}
                Err(e) => {
                    skipped += 1;
                    first = Some(e);
                }
            }
        }
        if filled + parts == 0 { // STRIAFILLGAPSPARTIAL (SR9470): a part fill alone commits
            return Err(first.unwrap_or(EditError::NoGap));
        }
        self.commit(tl);
        Ok((filled, parts, skipped)) // STRIAFILLGAPSPARTIAL (SR9470): the part count
    }
}

/// STRIAFILLGAPSALL: the note for a `fill-gaps` that filled `filled` gaps and skipped `skipped`.
pub fn fill_gaps_note(word: &str, filled: usize, skipped: usize, done: &str, passed: &str) -> alloc::string::String { // STRIAFILLGAPSINFO (SR9590): the two verb phrases are parameters (`filled` / `skipped`, `would fill` / `would be skipped`); STRIAFILLGAPSBEFORE (SR9446): the note names its word
    let skip = if skipped > 0 { alloc::format!(", {skipped} {passed}") } else { alloc::string::String::new() }; // STRIAFILLGAPSINFO (SR9590): the phrase in place of the literal
    alloc::format!("{word}: {filled} gap{} {done}{skip}", if filled == 1 { "" } else { "s" }) // STRIAFILLGAPSINFO (SR9590): the phrase in place of the literal
}

// ---- STRIAFILLGAPSBEFORE (LEDGER SR9446): `fill-gaps-before`, the in-edge twin of `fill-gaps` (named tail block) ----
// `fill-gaps-before` extends the START of every clip on the primary selection's track back to the previous clip's end
// (the first clip back to tick 0, as SR9379's `fill-gap-before`), each through `fill_step` with `Edge::In`
// (`Timeline::trim_in` owns every refusal), in SR9420's ONE walk (`fill_gaps_on`, now taking the edge) and ONE commit.
// A trim_in moves no clip's end, so last clip first every gap is measured against an unchanged end. `fill_gaps` keeps
// its name for the out edge.
impl EditorState {
    /// STRIAFILLGAPSBEFORE: SR9420's `fill-gaps` (the out edge) over [`EditorState::fill_gaps_on`]; `(filled, skipped)`.
    pub fn fill_gaps(&mut self) -> Result<(usize, usize), EditError> {
        self.fill_gaps_on(Edge::Out)
    }
}

// ---- STRIAFILLGAPSPARTIAL (LEDGER SR9470): `fill-gaps partial` fills a short source's gap as far as it allows (named tail block) ----
// The argument `partial` on `fill-gaps` / `fill-gaps-before` puts SR9379's ONE `fill_step` in its partial mode: the gap a
// clip is trimmed by is clamped to its source's room on that edge (out: the source's `duration - src_out`; in: `src_in`),
// the very bound `Timeline::validate` judges, so the trim lands on the source's end and never retries. A source with no
// room at all keeps the whole gap, so the trim refuses as before and the walk counts it skipped. The walk
// (`fill_gaps_with`, SR9420/SR9446's one walk) counts a fill that leaves a gap a PART, apart from the whole fills, in the
// same ONE commit; the note reads `fill-gaps: 2 gaps filled, 1 part filled`. Without the argument both words read as the
// parent (`fill_gaps_on` wraps the walk with `partial` off). Any other argument is refused by name on the face's row
// (`fill_gaps_bad_arg`). At 1x a source tick is a timeline tick (owed NLE-FILL-GAPS-PARTIAL-RATE).

/// STRIAFILLGAPSPARTIAL: THE gap rule: the gap on `edge`'s side of clip `i` (`c`); no next clip on the out edge `NoGap`.
fn fill_gap_len(clips: &[Clip], i: usize, c: Clip, edge: Edge) -> Result<i64, EditError> {
    Ok(match edge {
        Edge::Out => clips.get(i + 1).ok_or(EditError::NoGap)?.at - c.end(),
        Edge::In => c.at - if i == 0 { 0 } else { clips[i - 1].end() },
    })
}

/// STRIAFILLGAPSPARTIAL: `gap` clamped to `c`'s source room on `edge`; a source with no room keeps the whole gap.
fn fill_room(tl: &Timeline, c: Clip, edge: Edge, gap: i64) -> Result<i64, EditError> {
    let room = match edge {
        Edge::Out => tl.source(c.src).ok_or(EditError::NoSource)?.duration - c.src_out,
        Edge::In => c.src_in,
    };
    Ok(if room > 0 { gap.min(room) } else { gap })
}

/// STRIAFILLGAPSPARTIAL: the gap still on `edge`'s side of clip `(t, i)` of `tl` (0 when none).
fn fill_gap_left(tl: &Timeline, (t, i): (usize, usize), edge: Edge) -> i64 {
    let Some(clips) = tl.tracks.get(t).map(|tr| &tr.clips) else { return 0 };
    clips.get(i).map_or(0, |&c| fill_gap_len(clips, i, c, edge).unwrap_or(0).max(0))
}

/// STRIAFILLGAPSPARTIAL: `fill-gaps` / `fill-gaps-before` and the rest of the word, trimmed; `None` for any other word.
fn fill_gaps_split(v: &str) -> Option<(&str, Edge, &str)> {
    let (word, rest) = v.split_once(' ').unwrap_or((v, ""));
    let edge = match word {
        "fill-gaps" | "fill-gap" => Edge::Out, // STRIAFILLGAPPARTIAL (SR9498): the single-clip word too
        "fill-gaps-before" | "fill-gap-before" => Edge::In, // STRIAFILLGAPPARTIAL (SR9498): the single-clip word too
        _ => return None,
    };
    Some((word, edge, rest.trim()))
}

/// STRIAFILLGAPSPARTIAL: `(word, edge, partial)` for `fill-gaps [partial]` / `fill-gaps-before [partial]`; `None` otherwise.
pub fn fill_gaps_args(v: &str) -> Option<(&str, Edge, bool)> {
    match fill_gaps_split(v)? {
        (w, e, "") => Some((w, e, false)),
        (w, e, "partial") => Some((w, e, true)),
        _ => None,
    }
}

/// STRIAFILLGAPSPARTIAL: the refusal `<word>: '<arg>' is not partial` for a fill-gaps word with another argument.
pub fn fill_gaps_bad_arg(v: &str) -> Option<alloc::string::String> {
    match fill_gaps_split(v)? {
        (_, _, "" | "partial") => None,
        (w, _, arg) => fill_gap_bad(v, w, arg), // STRIAFILLGAPSKIP (SR9514): `skip` accepted on the single words; the refusal names every accepted argument (file tail)
    }
}

impl EditorState {
    /// STRIAFILLGAPSPARTIAL: the parent's walk without `partial`; `(filled, skipped)` as SR9420 / SR9446 return it.
    pub fn fill_gaps_on(&mut self, edge: Edge) -> Result<(usize, usize), EditError> {
        self.fill_gaps_with(edge, false).map(|(f, _, s)| (f, s))
    }
}

/// STRIAFILLGAPSPARTIAL: [`fill_gaps_note`] with `, <k> part(s) filled` after the whole fills; `parts == 0` reads as it.
pub fn fill_gaps_note_parts(word: &str, filled: usize, parts: usize, skipped: usize, done: &str, passed: &str) -> alloc::string::String { // STRIAFILLGAPSINFO (SR9590): the two verb phrases, passed on
    let note = fill_gaps_note(word, filled, skipped, done, passed); // STRIAFILLGAPSINFO (SR9590): the phrases passed on
    if parts == 0 {
        return note;
    }
    let at = { let d = alloc::format!(" {done}"); note.find(d.as_str()).map_or(note.len(), |i| i + d.len()) }; // STRIAFILLGAPSINFO (SR9590): the splice finds the done phrase
    alloc::format!("{}, {parts} part{} {done}{}", &note[..at], if parts == 1 { "" } else { "s" }, &note[at..]) // STRIAFILLGAPSINFO (SR9590): the phrase in place of the literal
}

// ---- STRIAFILLGAPPARTIAL (LEDGER SR9498): `fill-gap partial` / `fill-gap-before partial` (named tail block) ----
// The single-clip words take SR9470's argument too: `fill_gaps_split` (THE args fn) knows all four fill words, so
// `fill_gaps_args` and `fill_gaps_bad_arg` serve them; the word tells the walk (`fill-gaps*`) from the set (`fill-gap*`).
// `fill-gap partial` runs `fill_set(edge, true)`: every selected clip through the ONE `fill_step` in its partial mode
// (the gap clamped to the source's room), ONE commit. A selected clip with no room at all still refuses the whole word,
// nothing moved (SR9379's set rule; owed NLE-FILL-GAP-PARTIAL-SKIP). Without the argument both words read as before.
// No new fn: the parser, the refusal text, the clamp and the commit are the parents'.

// ---- STRIAFILLGAPSKIP (LEDGER SR9514): `skip` on the single-clip fill words (named tail block) ----
// `fill-gap skip` / `fill-gap-before skip` (and `partial skip` in either order) run SR9379's ONE set fn `fill_set` with
// `skip`: a selected clip whose fill refuses for want of source room (`OutOfSource` out, `Negative` in) is passed over and
// counted, the rest are filled through the ONE `fill_step` in ONE commit (one undo step); none filled refuses with the
// first refusal and commits nothing. Any other refusal (NoGap, a transition, a handle) still refuses the whole word
// (built by SR9544: `skip` passes over those too). ONE token reader `fill_gap_args` reads behind THE word match `fill_gaps_split`.

/// STRIAFILLGAPSKIP: `(word, edge, partial, skip)` for a fill word whose arguments are `partial` / `skip`, each at most
/// once, in either order (`skip` on `fill-gap` / `fill-gap-before` only); `None` for anything else.
pub fn fill_gap_args(v: &str) -> Option<(&str, Edge, bool, bool)> {
    let (w, e, rest) = fill_gaps_split(v)?;
    let (mut partial, mut skip) = (false, false);
    for a in rest.split_whitespace() {
        match a {
            "partial" if !partial => partial = true,
            "skip" if !skip && !w.starts_with("fill-gaps") => skip = true,
            _ => return None,
        }
    }
    Some((w, e, partial, skip))
}

/// STRIAFILLGAPSKIP: the bad-argument refusal naming every argument `w` accepts; `None` when `v` is accepted.
fn fill_gap_bad(v: &str, w: &str, arg: &str) -> Option<alloc::string::String> {
    if fill_gap_args(v).is_some() {
        return None;
    }
    Some(if w.starts_with("fill-gaps") { alloc::format!("{w}: '{arg}' is not partial") } else { alloc::format!("{w}: '{arg}' is not partial or skip") })
}

/// STRIAFILLGAPSKIP: the face note of a `skip` fill: `fill-gap: 1 clip filled, 2 skipped (no source room)`.
/// STRIAFILLGAPSKIPWHY (SR9544): `skipped` is the count per reason in `FILL_WHY`'s order; the reasons are grouped (file tail).
pub fn fill_gap_skip_note(word: &str, filled: usize, skipped: [usize; 4], done: &str, passed: &str) -> alloc::string::String { // STRIAFILLGAPINFO (SR9565): the two verb phrases are parameters (`filled` / `skipped`, `would fill` / `would be skipped`)
    alloc::format!("{word}: {filled} clip{} {done}, {} {passed}{}", if filled == 1 { "" } else { "s" }, skipped.iter().sum::<usize>(), fill_why_groups(skipped)) // STRIAFILLGAPINFO (SR9565): the phrases in place of the literals
}

// ---- STRIAFILLGAPSKIPWHY (LEDGER SR9544): `skip` passes over every per-clip refusal, grouped on the note (named tail block) ----
// Under `skip`, SR9514's ONE set fn `fill_set` passes over every refusal `fill_step` can raise for ONE clip: no source room
// (`OutOfSource` out, `Negative` in), no gap (`NoGap`), a transition (`Transition`) and a handle (`Handle`), each counted
// in its group. The whole word still refuses on the rest: nothing selected or a stale pick (`NoClip` / `NoTrack`, raised
// before the loop), a clip naming a missing source (`NoSource`, a broken document), and the variants a lengthening trim
// of a validated timeline cannot raise. None filled refuses with the first refusal and commits nothing (SR9514's rule).
// The note groups the reasons in `FILL_WHY`'s order: `fill-gap: 2 clips filled, 3 skipped (2 no source room, 1 no gap)`;
// one group keeps the parent's shape `1 skipped (no source room)`; none skipped reads `0 skipped`.

/// STRIAFILLGAPSKIPWHY: the skip groups in note order, one variant standing for each slot of [`fill_why`].
const FILL_WHY: [EditError; 4] = [EditError::OutOfSource, EditError::NoGap, EditError::Transition, EditError::Handle];

/// STRIAFILLGAPSKIPWHY: a per-clip fill refusal's group slot and its phrase for `n` clips; `None` refuses the whole word.
fn fill_why(e: EditError, n: usize) -> Option<(usize, &'static str)> {
    let one = n == 1;
    Some(match e {
        EditError::OutOfSource | EditError::Negative => (0, "no source room"),
        EditError::NoGap => (1, if one { "no gap" } else { "no gaps" }),
        EditError::Transition => (2, if one { "transition" } else { "transitions" }),
        EditError::Handle => (3, if one { "handle" } else { "handles" }),
        _ => return None,
    })
}

/// STRIAFILLGAPSKIPWHY: the note's reasons: `""` none skipped, ` (<phrase>)` one group, ` (2 no source room, 1 no gap)` more.
fn fill_why_groups(skipped: [usize; 4]) -> alloc::string::String {
    let groups: Vec<(usize, &str)> = FILL_WHY.iter().zip(skipped).filter(|&(_, n)| n > 0).filter_map(|(&e, n)| fill_why(e, n).map(|(_, w)| (n, w))).collect();
    match groups.as_slice() {
        [] => alloc::string::String::new(),
        [(_, w)] => alloc::format!(" ({w})"),
        _ => alloc::format!(" ({})", groups.iter().map(|(n, w)| alloc::format!("{n} {w}")).collect::<Vec<_>>().join(", ")),
    }
}

// ---- STRIAFILLGAPINFO (LEDGER SR9565): fill-gap-info, what fill-gap skip would do now (named tail block) ----
// `fill-gap-info` (and `before` / `partial`, each at most once, either order) says what `fill-gap skip` would do NOW to
// the selected clips without doing it: SR9544's ONE set fn `fill_set` with `skip` on runs on a CLONE of the editor state
// (its commit lands on the clone, which is dropped), so the real timeline, selection, undo stack and dirty reading are
// untouched; the counts are worded by SR9544's ONE note fn `fill_gap_skip_note` with the phrases `would fill` /
// `would be skipped`. A refusal of the set fn is a note too (`fill-gap-info: fill-gap would refuse: <e>`): the word
// itself worked. Nothing selected refuses `EditError::NoClip` as the fill words do. `fill_gap_args` knows neither this
// word nor `before`, so ONE small parse reads it. The word is the face's (no core `verb` arm, no key: owed -KEY).

/// STRIAFILLGAPINFO: `Ok((edge, partial))` for `fill-gap-info [before] [partial]`; `Err(<refusal>)` for another
/// argument; `None` for any other word.
pub fn fill_gap_info_args(v: &str) -> Option<Result<(Edge, bool, bool), alloc::string::String>> { // STRIAFILLGAPSINFO (SR9590): `(edge, partial, all)`
    let (word, rest) = v.split_once(' ').unwrap_or((v, ""));
    if word != "fill-gap-info" {
        return None;
    }
    let (mut before, mut partial, mut all) = (false, false, false); // STRIAFILLGAPSINFO (SR9590): `all`
    for a in rest.split_whitespace() {
        match a {
            "all" if !all => all = true, // STRIAFILLGAPSINFO (SR9590): the walk's reading (file tail)
            "before" if !before => before = true,
            "partial" if !partial => partial = true,
            _ => return Some(Err(alloc::format!("fill-gap-info: '{}' is not all, before or partial", rest.trim()))), // STRIAFILLGAPSINFO (SR9590): names all three
        }
    }
    Some(Ok((if before { Edge::In } else { Edge::Out }, partial, all))) // STRIAFILLGAPSINFO (SR9590): `all`
}

impl EditorState {
    /// STRIAFILLGAPINFO: what `fill_set(edge, partial, true)` would return now, run on a clone; `self` is untouched.
    /// The outer `Err(NoClip)` is nothing selected; the inner result is the set fn's own (its refusal included).
    pub fn fill_gap_info(&self, edge: Edge, partial: bool) -> Result<Result<(usize, [usize; 4]), EditError>, EditError> {
        self.selection.ok_or(EditError::NoClip)?;
        Ok(self.clone().fill_set(edge, partial, true))
    }
}

/// STRIAFILLGAPINFO: the note of a `fill-gap-info` reading: `fill-gap-info: 2 clips would fill, 3 would be skipped
/// (2 no source room, 1 no gap)`, or `fill-gap-info: fill-gap would refuse: <e>` (`fill-gap-before` for the in edge).
pub fn fill_gap_info_note(edge: Edge, r: Result<(usize, [usize; 4]), EditError>) -> alloc::string::String {
    match r {
        Ok((filled, skipped)) => fill_gap_skip_note("fill-gap-info", filled, skipped, "would fill", "would be skipped"),
        Err(e) => alloc::format!("fill-gap-info: {} would refuse: {e}", if edge == Edge::In { "fill-gap-before" } else { "fill-gap" }),
    }
}

// ---- STRIAFILLGAPSINFO (LEDGER SR9590): fill-gap-info all, what the fill-gaps walk would do now (named tail block) ----
// `fill-gap-info all` (with `before` / `partial`, each at most once, order free, read by SR9565's ONE args fn) says what
// the `fill-gaps` WALK would do NOW to every gap on the selection's track without doing it: SR9420's ONE walk
// `fill_gaps_with` runs on a CLONE of the editor state (its commit lands on the clone, which is dropped), so the real
// timeline, selection, undo stack and dirty reading are untouched; the counts are worded by the walk's ONE note pair
// (`fill_gaps_note_parts` over `fill_gaps_note`) with the phrases `would fill` / `would be skipped`. A refusal of the walk
// is a note too (`fill-gap-info all: fill-gaps would refuse: <e>`, `fill-gaps-before` for the in edge). Nothing selected
// refuses `EditError::NoClip` on the row, as the parent. No core `verb` arm, no key (owed -KEY).
impl EditorState {
    /// STRIAFILLGAPSINFO: what `fill_gaps_with(edge, partial)` would return now, run on a clone; `self` is untouched.
    /// The outer `Err(NoClip)` is nothing selected; the inner result is the walk's own (its refusal included).
    pub fn fill_gaps_info(&self, edge: Edge, partial: bool) -> Result<Result<(usize, usize, usize), EditError>, EditError> {
        self.selection.ok_or(EditError::NoClip)?;
        Ok(self.clone().fill_gaps_with(edge, partial))
    }
}

/// STRIAFILLGAPSINFO: the note of a `fill-gap-info all` reading: `fill-gap-info all: 2 gaps would fill, 1 part would
/// fill, 1 would be skipped`, or `fill-gap-info all: fill-gaps would refuse: <e>` (`fill-gaps-before` for the in edge).
pub fn fill_gaps_info_note(edge: Edge, r: Result<(usize, usize, usize), EditError>) -> alloc::string::String {
    match r {
        Ok((filled, parts, skipped)) => fill_gaps_note_parts("fill-gap-info all", filled, parts, skipped, "would fill", "would be skipped"),
        Err(e) => alloc::format!("fill-gap-info all: {} would refuse: {e}", if edge == Edge::In { "fill-gaps-before" } else { "fill-gaps" }),
    }
}
