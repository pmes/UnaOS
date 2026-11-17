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
    pub attrs: Option<crate::ClipAttrs>, // STRIAATTRSCLIP (SR9358): the attrs clipboard slot (`attrs-copy` / `attrs-paste`); not the document: no undo step, not dirty
}

impl EditorState {
    pub fn new(timeline: Timeline) -> EditorState {
        EditorState { timeline, selection: None, set: Vec::new(), playhead: 0, zoom: ZOOM_DEFAULT, undo: Vec::new(), redo: Vec::new(), transition: None, attrs: None }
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
        if let Some(r) = self.attrs_clip_verb(v) { return Some(r); } if let Some(r) = self.reset_attrs_verb(v) { return Some(r); } if let Some(r) = self.match_attrs_verb(v) { return Some(r); } let ph = self.playhead; if let Some(r) = self.opacity_key_verb(v) { return Some(r); } if let Some(r) = self.opacity_verb(v) { return Some(r); } if let Some(r) = self.size_verb(v) { return Some(r); } if let Some(r) = self.look_verb(v) { return Some(r); } // STRIAOPACITYKEYS (SR9048): `opacity-key` / `opacity-unkey` (file tail); STRIAOPACITY (SR868): `opacity <pct>` (file tail); NLETRANSITIONFACE (SR691): `kind` / `ease` (file tail); NLESIZEPOLICYUI (SR402): the `size` words (file tail); STRIAMATCHATTRS (SR9295): `match-attrs [gain|fades|opacity]` (file tail)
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

// ---- STRIAMATCHATTRS (LEDGER SR9295): the match-attrs word through the one commit (named tail block) ----
// `match-attrs` copies the primary selected clip's gain, fades and opacity (with its points) onto every other selected
// clip through `Timeline::match_attrs` as ONE commit (nothing commits when nothing changes); `match-attrs gain` /
// `fades` / `opacity` copy one family. Refused by name: fewer than two selected, an unknown or extra word, or `opacity`
// with only audio targets `EditError::Match`; a fade longer than a target `EditError::Fade`; and the like.
impl EditorState {
    /// STRIAMATCHATTRS: the families `f` of the primary selected clip onto the rest of the set, one commit.
    pub fn match_attrs(&mut self, f: crate::MatchAttrs) -> Result<(), EditError> {
        let from = self.selection.filter(|_| self.set.len() >= 2).ok_or(EditError::Match)?;
        let tl = self.timeline.match_attrs(from, &self.set, f)?;
        if tl != self.timeline {
            self.commit(tl);
        }
        Ok(())
    }
    /// STRIAMATCHATTRS: the `match-attrs` word of [`EditorState::verb`]; `None` for any other word.
    fn match_attrs_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let mut w = v.split_ascii_whitespace();
        if w.next() != Some("match-attrs") {
            return None;
        }
        let f = crate::MatchAttrs::word(w.next(), w.next()); // STRIAMATCHATTRSNOTE (SR9314): THE one family-word parse (lib.rs tail)
        Some(match f {
            Some(f) => self.match_attrs(f),
            None => Err(EditError::Match),
        })
    }
}

// ---- STRIAMATCHATTRSNOTE (LEDGER SR9314): reset-attrs through the one commit, and the match note (named tail block) ----
// `reset-attrs` puts every selected clip back to the defaults (unity gain, no fades, opaque, no points) through
// `Timeline::reset_attrs` as ONE commit (nothing commits when nothing changes); `reset-attrs gain` / `fades` / `opacity`
// resets one family. Refused by name: nothing selected, an unknown or extra word, or `opacity` with only audio clips
// `EditError::Reset`. [`EditorState::match_attrs_note`] hands the face the text `Timeline::match_attrs_note` writes.
impl EditorState {
    /// STRIAMATCHATTRSNOTE: the families `f` of every selected clip back to the defaults, one commit.
    pub fn reset_attrs(&mut self, f: crate::MatchAttrs) -> Result<(), EditError> {
        if self.set.is_empty() {
            return Err(EditError::Reset);
        }
        let tl = self.timeline.reset_attrs(&self.set, f)?;
        if tl != self.timeline {
            self.commit(tl);
        }
        Ok(())
    }
    /// STRIAMATCHATTRSNOTE: the `reset-attrs` word of [`EditorState::verb`]; `None` for any other word.
    fn reset_attrs_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let mut w = v.split_ascii_whitespace();
        if w.next() != Some("reset-attrs") {
            return None;
        }
        Some(match crate::MatchAttrs::word(w.next(), w.next()) {
            Some(f) => self.reset_attrs(f),
            None => Err(EditError::Reset),
        })
    }
    /// STRIAMATCHATTRSNOTE: the success note of the `match-attrs` word `v` over the current selection (the primary and
    /// the set); `None` for any other word, a bad family word, or fewer than two selected.
    pub fn match_attrs_note(&self, v: &str) -> Option<alloc::string::String> {
        let mut w = v.split_ascii_whitespace();
        if w.next() != Some("match-attrs") {
            return None;
        }
        let f = crate::MatchAttrs::word(w.next(), w.next())?;
        let from = self.selection.filter(|_| self.set.len() >= 2)?;
        Some(self.timeline.match_attrs_note(from, &self.set, f))
    }
}

// ---- STRIARESETATTRSNOTE (LEDGER SR9331): the reset-attrs note over the selection (named tail block) ----
// [`EditorState::reset_attrs_note`] hands the face the text `Timeline::reset_attrs_note` writes for the selected set.
impl EditorState {
    /// STRIARESETATTRSNOTE: the success note of the `reset-attrs` word `v` over the selected set; `None` for any other
    /// word, a bad family word, or nothing selected.
    pub fn reset_attrs_note(&self, v: &str) -> Option<alloc::string::String> {
        let mut w = v.split_ascii_whitespace();
        if w.next() != Some("reset-attrs") {
            return None;
        }
        let f = crate::MatchAttrs::word(w.next(), w.next())?;
        if self.set.is_empty() {
            return None;
        }
        Some(self.timeline.reset_attrs_note(&self.set, f))
    }
}

// ---- STRIAATTRSCLIP (LEDGER SR9358): attrs-copy / attrs-paste through the one slot and the one commit (named tail block) ----
// `attrs-copy` keeps the primary selected clip's attribute values in [`EditorState::attrs`] (no commit: not the document,
// survives selection changes); `attrs-paste [gain|fades|opacity]` writes them onto every selected clip through
// `Timeline::paste_attrs` as ONE commit (none when nothing changes). Refused by name `EditError::Attrs`: nothing
// selected, an empty slot, an unknown or extra word, or `opacity` with only audio targets.
impl EditorState {
    /// STRIAATTRSCLIP: the primary selected clip's values into the slot; no undo step.
    pub fn attrs_copy(&mut self) -> Result<(), EditError> {
        let c = self.selected().ok_or(EditError::Attrs)?;
        self.attrs = Some(c.attrs());
        Ok(())
    }
    /// STRIAATTRSCLIP: the families `f` of the slot onto every selected clip, one commit.
    pub fn attrs_paste(&mut self, f: crate::MatchAttrs) -> Result<(), EditError> {
        let v = self.attrs.filter(|_| !self.set.is_empty()).ok_or(EditError::Attrs)?;
        let tl = self.timeline.paste_attrs(&self.set, &v, f)?;
        if tl != self.timeline {
            self.commit(tl);
        }
        Ok(())
    }
    /// STRIAATTRSCLIP: the `attrs-copy` / `attrs-paste` words of [`EditorState::verb`]; `None` for any other word.
    fn attrs_clip_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let mut w = v.split_ascii_whitespace();
        match w.next() {
            Some("attrs-copy") => Some(if w.next().is_none() { self.attrs_copy() } else { Err(EditError::Attrs) }),
            Some("attrs") => Some(if w.next().is_none() { self.attrs_show() } else { Err(EditError::Attrs) }), // STRIAATTRSSHOW (SR9403): the values note, no edit (file tail)
            Some("select-same-attrs") => Some(if w.next().is_none() { self.select_same_attrs() } else { Err(EditError::Attrs) }), // STRIASELECTSAMEATTRS (SR9480): the primary and every clip with its values, no edit (file tail)
            Some("select-same-length") if v.split_ascii_whitespace().nth(1).is_none() => Some(self.select_same_length(core::cmp::Ordering::Equal)), // STRIASELECTLENGTHCMP (SR9531): the bare word passes Equal; STRIASELECTSAMELENGTH (SR9504): the primary and every clip as long as it, no edit; an extra word is not this word (file tail)
            Some(word @ ("select-longer" | "select-shorter")) if v.split_ascii_whitespace().nth(1).is_none() => Some(self.select_same_length(if word == "select-longer" { core::cmp::Ordering::Greater } else { core::cmp::Ordering::Less })), // STRIASELECTLENGTHCMP (SR9531): the primary and every clip longer (shorter) than it, no edit; an extra word is not this word (file tail)
            Some(word @ ("select-longest" | "select-shortest")) if longest_kind(v).is_some() => Some(self.select_longest(if word == "select-longest" { core::cmp::Ordering::Greater } else { core::cmp::Ordering::Less }, longest_kind(v).flatten())), // STRIASELECTLONGESTKIND (SR9569): an optional `video` / `audio` argument (file tail); any other argument is not this word; STRIASELECTLONGEST (SR9551): every clip of the longest (shortest) length, the earliest the primary; no selection needed, no edit; an extra word is not this word (file tail)
            Some("attrs-paste") => Some(match crate::MatchAttrs::word(w.next(), w.next()) {
                Some(f) => self.attrs_paste(f),
                None => Err(EditError::Attrs),
            }),
            _ => None,
        }
    }
    /// STRIAATTRSCLIP: the success note of the `attrs-copy` / `attrs-paste` word `v`; `None` for any other word, a bad
    /// family word, an empty slot (paste) or nothing selected.
    pub fn attrs_clip_note(&self, v: &str) -> Option<alloc::string::String> {
        let mut w = v.split_ascii_whitespace();
        match w.next() {
            Some("attrs-copy") => Some(self.timeline.attrs_copy_note(self.selection?)),
            Some("attrs") => self.attrs_show_note(), // STRIAATTRSSHOW (SR9403): the primary's values and the slot's (file tail)
            Some("attrs-paste") => {
                let f = crate::MatchAttrs::word(w.next(), w.next())?;
                if self.attrs.is_none() || self.set.is_empty() {
                    return None;
                }
                Some(self.timeline.attrs_paste_note(&self.set, f))
            }
            _ => None,
        }
    }
}

// ---- STRIAATTRSSHOW (LEDGER SR9403): the `attrs` word, a view of the primary clip's values and the slot's (named tail block) ----
// `attrs` (through the parent's `attrs_clip_verb`) commits nothing and leaves the document untouched; it is refused by
// name `EditError::Attrs` when nothing is selected. [`EditorState::attrs_show_note`] hands the face the text:
// `attrs: <primary values>` through `Clip::attrs` and `ClipAttrs::text` (opacity parts only on a video track), and
// ` · slot: <slot values>` when the attrs clipboard slot holds values (the slot carries no track kind: opacity shown).
impl EditorState {
    /// STRIAATTRSSHOW: `Ok` when a clip is selected (nothing changes), else `EditError::Attrs`.
    pub fn attrs_show(&self) -> Result<(), EditError> {
        self.selected().map(|_| ()).ok_or(EditError::Attrs)
    }
    /// STRIAATTRSSHOW: the `attrs` note over the primary selected clip and the slot; `None` when nothing is selected.
    pub fn attrs_show_note(&self) -> Option<alloc::string::String> {
        let (track, _) = self.selection?;
        let c = self.selected()?;
        let video = self.timeline.tracks.get(track)?.kind == crate::Kind::Video;
        let mut s = self.attrs_show_set(c.attrs(), video); // STRIAATTRSSHOWSET (SR9430): the set's head when more than one clip is selected (file tail)
        if let Some(v) = self.attrs {
            s.push_str(" · slot: ");
            s.push_str(&v.text(true));
        }
        Some(s)
    }
}

// ---- STRIAATTRSSHOWSET (LEDGER SR9430): the attrs note over the selected set (named tail block) ----
// NLE-ATTRS-SHOW-SET. With more than one clip in `set` the parent's `attrs_show_note` head covers the set:
// `attrs: <n> clips, <primary text>` when every member gives the primary's text, else `attrs: <n> clips, 1 differs from
// the primary: <primary text>` / `<k> differ from the primary: ...`. A member compares with the primary on the parts both
// have, through the one writer `ClipAttrs::text`: `text(true)` when both sit on video tracks, `text(false)` when either
// is audio (so a mixed set with matching gain and fades does not differ); a member that names no clip differs. One clip
// selected reads exactly as the parent's note.
impl EditorState {
    /// STRIAATTRSSHOWSET: the head of the `attrs` note for primary values `p` (`video`: the primary sits on a video track).
    fn attrs_show_set(&self, p: crate::ClipAttrs, video: bool) -> alloc::string::String {
        let head = p.text(video);
        let n = self.set.len();
        if n < 2 {
            return alloc::format!("attrs: {head}");
        }
        let (k, fam, who) = self.attrs_show_which(p, video); let fam = alloc::format!("{fam}{}", self.attrs_show_who(&who)); // STRIAATTRSSHOWWHICH (SR9447): values field by field; STRIAATTRSSHOWWHO (SR9464): the members named (file tail)
        match k {
            0 => alloc::format!("attrs: {n} clips, {head}"),
            1 => alloc::format!("attrs: {n} clips, 1 differs from the primary{fam}: {head}"),
            _ => alloc::format!("attrs: {n} clips, {k} differ from the primary{fam}: {head}"),
        }
    }
}

// ---- STRIAATTRSSHOWWHICH (LEDGER SR9447): which families differ in the attrs note (named tail block) ----
// NLE-ATTRS-SHOW-SET-WHICH. The parent's `attrs_show_set` counts the members that differ from the primary through
// [`EditorState::attrs_show_which`]: each member's VALUES (through the one reader `Clip::attrs`) compared field by field
// with the primary's, gain and fades always, opacity and points only when both sit on video tracks. The families named
// in the fixed order gain, fades, opacity, points (`x`, `x and y`, `x, y and z`) follow `the primary` as ` in <list>`; a
// member that names no clip counts and names no family; nothing named leaves the ` in ...` out.
impl EditorState {
    /// STRIAATTRSSHOWWHICH: (the members differing from primary values `p`, ` in <families>` or "").
    fn attrs_show_which(&self, p: crate::ClipAttrs, video: bool) -> (usize, alloc::string::String, Vec<(usize, usize)>) {
        let (mut k, mut who) = (0, Vec::new());
        let mut fam = [false; 4];
        for &(t, i) in self.set.iter().filter(|&&q| Some(q) != self.selection) {
            let Some(tr) = self.timeline.tracks.get(t) else {
                k += 1;
                continue;
            };
            let Some(c) = tr.clips.get(i) else {
                k += 1;
                continue;
            };
            let a = c.attrs();
            let both = video && tr.kind == crate::Kind::Video;
            let d = attrs_differ(p, a, both); // STRIASELECTSAMEATTRS (SR9480): the one field-by-field test (file tail)
            if d.iter().any(|&x| x) {
                k += 1; who.push((t, i));
            }
            for (f, x) in fam.iter_mut().zip(d) {
                *f |= x;
            }
        }
        let names: alloc::vec::Vec<&str> = ["gain", "fades", "opacity", "points"].into_iter().zip(fam).filter(|&(_, x)| x).map(|(n, _)| n).collect();
        let list = match names.len() {
            0 => return (k, alloc::string::String::new(), who),
            1 => alloc::string::String::from(names[0]),
            m => alloc::format!("{} and {}", names[..m - 1].join(", "), names[m - 1]),
        };
        (k, alloc::format!(" in {list}"), who)
    }
}

// ---- STRIAATTRSSHOWWHO (LEDGER SR9464): which members differ in the attrs note (named tail block) ----
// NLE-ATTRS-SHOW-SET-WHO. The parent's walk `attrs_show_which` also returns the differing picks that name a clip (in
// set order: track then index); [`EditorState::attrs_show_who`] names at most three after the families as
// ` (<reel> on V1 at HH:MM:SS:FF, ..)`, then `, ..` when more differ; a member that names no clip is counted, not listed.
impl EditorState {
    /// STRIAATTRSSHOWWHO: ` (<m1>, <m2>, <m3>[, ..])` for the differing picks `who`, or "" when none names a clip.
    fn attrs_show_who(&self, who: &[(usize, usize)]) -> alloc::string::String {
        if who.is_empty() {
            return alloc::string::String::new();
        }
        let mut names: Vec<alloc::string::String> = Vec::new();
        for &(t, i) in who.iter().take(3) {
            let Some(c) = self.timeline.tracks.get(t).and_then(|tr| tr.clips.get(i)) else { continue };
            let reel = self.timeline.source(c.src).map_or("?", |s| s.reel.as_str());
            names.push(alloc::format!("{reel} on {} at {}", self.attrs_who_label(t), self.attrs_who_tc(c.at)));
        }
        if who.len() > 3 {
            names.push(alloc::string::String::from(".."));
        }
        alloc::format!(" ({})", names.join(", "))
    }
    /// STRIAATTRSSHOWWHO: the track's label `V<n>` / `A<n>` (fold swap: `Timeline::track_label`).
    fn attrs_who_label(&self, track: usize) -> alloc::string::String {
        let k = if self.timeline.tracks.get(track).map(|tr| tr.kind) == Some(crate::Kind::Audio) { 'A' } else { 'V' };
        alloc::format!("{k}{}", self.timeline.track_number(track).unwrap_or(1))
    }
    /// STRIAATTRSSHOWWHO: tick `t` as `HH:MM:SS:FF`, bare ticks off an integer fps (fold swap: `timeline_core::editor::jump_tc`).
    fn attrs_who_tc(&self, t: i64) -> alloc::string::String {
        self.timeline.fps().map_or_else(|| alloc::format!("{t}"), |f| edl::timecode(t, f))
    }
}

// ---- STRIASELECTSAMEATTRS (LEDGER SR9480): select every clip whose values equal the primary's (named tail block) ----
// NLE-SELECT-SAME-ATTRS. `select-same-attrs` (through the parent chain's `attrs_clip_verb`) walks every clip in track then
// index order and keeps those whose values equal the primary selected clip's under [`attrs_differ`], the one field-by-field
// test `attrs_show_which` also calls (gain and fades always, opacity and points only between two video clips). The set
// becomes the primary plus the matches through the one select road (`select`, then `select_many` additive, which keeps the
// primary). No commit: no undo step, not dirty. Refused by name: nothing selected (or an extra word) `EditError::Attrs`; no
// other clip matching `EditError::SameAttrs`, the selection left as it is.
impl EditorState {
    /// STRIASELECTSAMEATTRS: select the primary and every clip whose values equal its values (see the block comment).
    pub fn select_same_attrs(&mut self) -> Result<(), EditError> {
        let (pt, pi) = self.selection.ok_or(EditError::Attrs)?;
        let p = self.selected().ok_or(EditError::Attrs)?.attrs();
        let video = self.timeline.tracks.get(pt).is_some_and(|tr| tr.kind == crate::Kind::Video);
        let mut picks = Vec::new();
        for (t, tr) in self.timeline.tracks.iter().enumerate() {
            let both = video && tr.kind == crate::Kind::Video;
            for (i, c) in tr.clips.iter().enumerate() {
                if (t, i) != (pt, pi) && !attrs_differ(p, c.attrs(), both).iter().any(|&x| x) {
                    picks.push((t, i));
                }
            }
        }
        if picks.is_empty() {
            return Err(EditError::SameAttrs);
        }
        self.select_keep((pt, pi), &picks)?; // STRIASELECTSAMELENGTH (SR9504): the one select-and-keep road
        Ok(())
    }
    /// STRIASELECTSAMELENGTH (SR9504): the set becomes `primary` plus `picks` (`select`, then `select_many` additive, which keeps the primary).
    fn select_keep(&mut self, (pt, pi): (usize, usize), picks: &[(usize, usize)]) -> Result<(), EditError> {
        self.select(pt, pi)?;
        self.select_many(picks, true);
        Ok(())
    }
}

/// STRIASELECTSAMEATTRS: which families of values `a` differ from primary values `p`: [gain, fades, opacity, points];
/// opacity and points only when `both` sit on video tracks.
fn attrs_differ(p: crate::ClipAttrs, a: crate::ClipAttrs, both: bool) -> [bool; 4] {
    [
        a.gain_cdb != p.gain_cdb,
        (a.fade_in, a.fade_out) != (p.fade_in, p.fade_out),
        both && a.opacity != p.opacity,
        both && a.keys != p.keys,
    ]
}

// ---- STRIASELECTSAMELENGTH (LEDGER SR9504): select every clip as long as the primary (named tail block) ----
// NLE-SELECT-SAME-LENGTH. `select-same-length` (through the parent chain's `attrs_clip_verb`, the bare word only) walks
// every clip on every track in track then index order and keeps those whose timeline length (`Clip::len`) equals the
// primary selected clip's. The set becomes the primary plus the matches through the parent's `select_keep`. No commit: no
// undo step, not dirty. Refused by name: nothing selected `EditError::NoClip`; no other clip of that length
// `EditError::SameLength`, the selection left as it is (the host face words it with the length).
// STRIASELECTLENGTHCMP (SR9531): the fn takes the comparison `ord` (`Equal` for `select-same-length`, `Greater` for
// `select-longer`, `Less` for `select-shorter`) in the one walk; no clip longer (shorter) refuses `Longer` (`Shorter`).
impl EditorState {
    /// STRIASELECTSAMELENGTH: select the primary and every clip as long as it (see the block comment).
    pub fn select_same_length(&mut self, ord: core::cmp::Ordering) -> Result<(), EditError> { // STRIASELECTLENGTHCMP (SR9531): the comparison against the primary's length
        let (pt, pi) = self.selection.ok_or(EditError::NoClip)?;
        let len = self.selected().ok_or(EditError::NoClip)?.len();
        let mut picks = Vec::new();
        for (t, tr) in self.timeline.tracks.iter().enumerate() {
            for (i, c) in tr.clips.iter().enumerate() {
                if (t, i) != (pt, pi) && c.len().cmp(&len) == ord { // STRIASELECTLENGTHCMP (SR9531): longer / as long / shorter
                    picks.push((t, i));
                }
            }
        }
        if picks.is_empty() {
            return Err(match ord { core::cmp::Ordering::Equal => EditError::SameLength, core::cmp::Ordering::Greater => EditError::Longer, core::cmp::Ordering::Less => EditError::Shorter }); // STRIASELECTLENGTHCMP (SR9531): one refusal per comparison
        }
        self.select_keep((pt, pi), &picks)
    }
}

// ---- STRIASELECTLONGEST (LEDGER SR9551): select the longest / shortest clips on the timeline (named tail block) ----
// `select-longest` (`Greater`) / `select-shortest` (`Less`) replace the selection with every clip of the extreme length
// in ONE walk over every track; a tie selects them all, the earliest (track, then time order: `validate` keeps a track's
// clips in time order) the primary, through the chain's one `select_keep` road. No selection is needed to start from.
// No commit: no undo step, not dirty. A timeline with no clip refuses `EditError::NoClip`, the selection left as it is.
impl EditorState {
    /// STRIASELECTLONGEST: select every clip of the longest (`ord` `Greater`) or shortest (`Less`) length (see the block comment).
    pub fn select_longest(&mut self, ord: core::cmp::Ordering, kind: Option<crate::Kind>) -> Result<(), EditError> { // STRIASELECTLONGESTKIND (SR9569): `kind` Some looks only at tracks of that kind
        let mut best: Option<i64> = None;
        let mut picks: Vec<(usize, usize)> = Vec::new();
        for (t, tr) in self.timeline.tracks.iter().enumerate().filter(|(_, tr)| kind.map_or(true, |k| tr.kind == k)) { // STRIASELECTLONGESTKIND (SR9569): a track of the other kind is skipped (indices kept)
            for (i, c) in tr.clips.iter().enumerate() {
                let len = c.len();
                match best.map(|b| len.cmp(&b)) {
                    Some(core::cmp::Ordering::Equal) => picks.push((t, i)),
                    Some(o) if o != ord => {}
                    _ => {
                        best = Some(len);
                        picks.clear();
                        picks.push((t, i));
                    }
                }
            }
        }
        let (&first, rest) = picks.split_first().ok_or(EditError::NoClip)?;
        self.select_keep(first, rest)
    }
}

// ---- STRIASELECTLONGESTKIND (LEDGER SR9569): the kind argument of select-longest / select-shortest (named tail block) ----
// `select-longest [video|audio]` / `select-shortest [video|audio]`: the bare word keeps every track (`Some(None)`), `video` /
// `audio` only tracks of that kind (`Some(Some(kind))`); any other argument or a third word is not the word (`None`: the
// verb falls through as unknown and the face refuses it by name).
pub fn longest_kind(v: &str) -> Option<Option<crate::Kind>> { // STRIACLIPLENGTHS (SR9589): pub so the face reads `clip-lengths [video|audio]` through THE one kind parser (the first word is never checked)
    let mut w = v.split_ascii_whitespace().skip(1);
    let kind = match w.next() {
        None => None,
        Some("video") => Some(crate::Kind::Video),
        Some("audio") => Some(crate::Kind::Audio),
        Some(_) => return None,
    };
    if w.next().is_some() {
        return None;
    }
    Some(kind)
}

// ---- STRIACLIPLENGTHS (LEDGER SR9589): the clip lengths of the timeline (named tail block) ----
// `clip-lengths [video|audio]`: ONE walk over the tracks of the kind (every track for `None`, the parent's filter shape)
// returns (count, shortest, longest, total) in ticks, or `None` when no clip is on them. The total is the SUM of the
// clips' lengths (`Clip::len`), not the timeline's end: gaps are not counted and overlapping tracks add up. A read: no
// commit, no undo step, not dirty, the selection untouched.
impl EditorState {
    /// STRIACLIPLENGTHS: (count, shortest, longest, total) of the clips on the tracks of `kind` (see the block comment).
    pub fn clip_lengths(&self, kind: Option<crate::Kind>) -> Option<(usize, i64, i64, i64)> {
        let mut out: Option<(usize, i64, i64, i64)> = None;
        for tr in self.timeline.tracks.iter().filter(|tr| kind.map_or(true, |k| tr.kind == k)) {
            for c in tr.clips.iter() {
                let len = c.len();
                out = Some(match out {
                    None => (1, len, len, len),
                    Some((n, s, l, t)) => (n + 1, s.min(len), l.max(len), t + len),
                });
            }
        }
        out
    }
}
