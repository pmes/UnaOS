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
        self.set.push((track, idx)); self.add_mates(); // STRIACLIPLINK (SR863): a linked clip brings its group into the set (file tail)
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
        let tl = self.timeline.split_linked(track, self.playhead)?; // STRIACLIPLINK (SR863): the linked split, `split` for group 0 (lib.rs tail)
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
        let tl = tl.linked(track, idx, |t, k, i, m| match edge { Edge::In => t.trim_in(k, i, m.src_in + delta), Edge::Out => t.trim_out(k, i, m.src_out + delta) })?; self.commit(tl); // STRIALINKTRIM (SR910): every link mate trims by the same source delta, all-or-nothing (lib.rs tail)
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
            self.set.push((track, idx)); self.add_mates(); // STRIACLIPLINK (SR863): a linked clip brings its group into the set (file tail)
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
        let ph = self.playhead; if let Some(r) = self.select_at_verb(v) { return Some(r); } if let Some(r) = self.deselect_here_kind_verb(v) { return Some(r); } if let Some(r) = self.deselect_here_verb(v) { return Some(r); } if let Some(r) = self.select_here_kind_verb(v) { return Some(r); } if let Some(r) = self.select_here_verb(v) { return Some(r); } if let Some(r) = self.link_verb(v) { return Some(r); } if let Some(r) = self.alone_verb(v) { return Some(r); } if let Some(r) = self.select_linked_verb(v) { return Some(r); } if let Some(r) = self.size_verb(v) { return Some(r); } if let Some(r) = self.look_verb(v) { return Some(r); } // STRIASELECTHERE (SR9461): `select-here` (file tail); STRIACLIPLINK (SR863): `link` / `unlink` (file tail); STRIALINKMORE (SR967): `alone` (file tail); STRIALINKSELECT (SR9355): `select-linked` (file tail); NLETRANSITIONFACE (SR691): `kind` / `ease` (file tail); NLESIZEPOLICYUI (SR402): the `size` words (file tail); STRIASELECTHEREKIND (SR9496): `select-here video|audio` (file tail); STRIADESELECTHERE (SR9513): `deselect-here` (file tail); STRIADESELECTHEREKIND (SR9532): `deselect-here video|audio` (file tail); STRIASELECTAT (SR9586): `select-at <time>` (file tail)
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
        let tl = tl.linked(track, idx, |t, k, i, m| match edge { Edge::In => t.ripple_trim_in(k, i, m.src_in + delta), Edge::Out => t.ripple_trim_out(k, i, m.src_out + delta) })?; self.commit(tl); // STRIALINKTRIM (SR910): every link mate ripple-trims by the same source delta, all-or-nothing (lib.rs tail)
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
        let tl = tl.linked(track, idx, |t, k, i, _| t.slip(k, i, delta))?; self.commit(tl); // STRIALINKTRIM (SR910): every link mate slips by the same source delta, all-or-nothing (lib.rs tail)
        Ok(())
    }
    /// Slide the selected clip by `delta` timeline ticks (`Timeline::slide`); the selection stays on it.
    pub fn slide_selected(&mut self, delta: i64) -> Result<(), EditError> {
        let (track, idx) = self.selection.ok_or(EditError::NoClip)?;
        let tl = self.timeline.slide(track, idx, delta)?;
        let tl = tl.linked(track, idx, |t, k, i, _| t.slide(k, i, delta))?; self.commit(tl); // STRIALINKSLIDE (SR927): every link mate slides by the same timeline delta, all-or-nothing (lib.rs SR910 tail)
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

// ---- STRIACLIPLINK (LEDGER SR863): link selection and the `link` / `unlink` words (named tail block) ----
// Selecting a clip selects its whole link group (`Timeline::mates`), so the set ops already carry it: a move is ONE
// `move_many`, `delete` / `lift` take every member, `split` cuts them all (`Timeline::split_linked`); trims, slip and
// slide: trims and slip carry every mate by the same source delta (STRIALINKTRIM SR910), slide carries every mate by the same timeline delta (STRIALINKSLIDE SR927). `link` gives the set (two or more clips) ONE fresh group, `unlink` gives it 0; ONE commit
// each through THE verb dispatch both faces call. Refused `EditError::NoClip`: nothing selected, `link` of one clip.
impl EditorState {
    /// The set grown by every pick's link mates (sorted, deduped).
    fn add_mates(&mut self) {
        let more: Vec<(usize, usize)> = self.set.iter().flat_map(|&(t, i)| self.timeline.mates(t, i)).collect();
        self.set.extend(more);
        self.set.sort_unstable();
        self.set.dedup();
    }
    /// Link the selected clips into one fresh group (one commit).
    pub fn link_selected(&mut self) -> Result<(), EditError> {
        self.selection.ok_or(EditError::NoClip)?;
        if self.set.len() < 2 {
            return Err(EditError::NoClip);
        }
        let tl = self.timeline.set_group(&self.set, self.timeline.next_group())?;
        self.commit(tl);
        Ok(())
    }
    /// Unlink the selected clips (one commit; none linked commits nothing).
    pub fn unlink_selected(&mut self) -> Result<(), EditError> {
        self.selection.ok_or(EditError::NoClip)?;
        let tl = &self.timeline;
        if !self.set.iter().any(|&(t, i)| tl.tracks.get(t).and_then(|tr| tr.clips.get(i)).is_some_and(|c| c.group != 0)) {
            return Ok(());
        }
        let tl = self.timeline.set_group(&self.set, 0)?;
        self.commit(tl);
        Ok(())
    }
    /// The `link` / `unlink` words of [`EditorState::verb`]; `None` for any other word.
    fn link_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        match v {
            "link" => Some(self.link_selected()),
            "unlink" => Some(self.unlink_selected()),
            _ => None,
        }
    }
}

// ---- STRIALINKMORE (LEDGER SR967): the `alone` word, one link mate selected without its group (named tail block) ----
// `select` / `select_add` grow the set by the primary's link mates, and the set ops (`move_set`, `ripple_delete`,
// `lift_selected`, the body drag) read the set; a press on a clip already in the set adds no mates. So `alone` narrows
// the set to the primary and those ops then edit that clip by itself; a fresh `select` brings the mates back. A selection
// word: no commit, no undo step, the document untouched. Trims, slip, slide and split stay group-wide (`Timeline::linked`,
// `split_linked`; owed NLE-LINK-ALT-TRIM). The Alt-click is owed (NLE-LINK-ALT-GESTURE: every press modifier is spent).
impl EditorState {
    /// STRIALINKMORE: the set becomes the primary alone; refused `NoClip` with nothing selected.
    pub fn select_alone(&mut self) -> Result<(), EditError> {
        let p = self.selection.ok_or(EditError::NoClip)?;
        self.set.clear();
        self.set.push(p);
        Ok(())
    }
    /// The `alone` word of [`EditorState::verb`]; `None` for any other word.
    fn alone_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        (v == "alone").then(|| self.select_alone())
    }
}

// ---- STRIALINKSELECT (LEDGER SR9355): the select-linked word, the selection grown by its link mates (named tail block) ----
// The inverse of `alone`: the set gains every mate of every clip in it through ONE call of `add_mates` (the road `select`
// and `select_add` take), so after `alone` the group comes back without a fresh select. A selection word: no commit, no
// undo step, the document untouched; the primary stays primary. Refused `NoClip` with nothing selected, `NoLink` when the
// set gains nothing (no clip in it linked, or its groups already whole). No key (owed NLE-SELECT-LINKED-KEY).
impl EditorState {
    /// STRIALINKSELECT: the set grown by every member's link mates; refused `NoClip` / `NoLink`.
    pub fn select_linked(&mut self) -> Result<(), EditError> {
        self.selection.ok_or(EditError::NoClip)?;
        let n = self.set.len();
        self.add_mates();
        if self.set.len() == n {
            return Err(EditError::NoLink);
        }
        Ok(())
    }
    /// The `select-linked` word of [`EditorState::verb`]; `None` for any other word.
    fn select_linked_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        (v == "select-linked").then(|| self.select_linked())
    }
}

// ---- STRIALINKNOTE (LEDGER SR9394): the count of linked clips in the selection (named tail block) ----
// The host face's link note (`<word>: <n> clip(s) selected, <g> linked`) reads g here: the selected clips whose
// `Clip::group` is nonzero, the one field `unlink_selected` reads too (no second link rule, no walk of `mates`).
impl EditorState {
    /// STRIALINKNOTE: how many clips of the set belong to a link group (0 with nothing selected).
    pub fn linked_count(&self) -> usize {
        self.set.iter().filter(|&&(t, i)| self.timeline.tracks.get(t).and_then(|tr| tr.clips.get(i)).is_some_and(|c| c.group != 0)).count()
    }
}

// ---- STRIASELECTHERE (LEDGER SR9461): the select-here word, every clip under the playhead selected (named tail block) ----
// NLE-SELECT-HERE. `select-here` selects the clip under the playhead on every track: ONE `Timeline::clip_at` per track,
// video tracks from the top down then audio from A1 (through `Timeline::clips_at` (SR9481), the one walk the host
// face's `playhead_info_line` also calls), set through THE select-set road `select_many` (which brings each
// pick's link mates); the primary is the top video track's clip, else the first found. A selection word: no commit, no
// undo step, the document untouched. Refused `NoClip` with no clip under the playhead, the selection kept.
impl EditorState {
    /// STRIASELECTHERE: every clip under the playhead selected; refused `NoClip` (selection kept) when there is none.
    pub fn select_here(&mut self) -> Result<(), EditError> {
        self.select_here_kind(None) // STRIASELECTHEREKIND (SR9496): the walk, kind-filtered (file tail)
    }
    /// The `select-here` word of [`EditorState::verb`]; `None` for any other word.
    fn select_here_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        (v == "select-here").then(|| self.select_here())
    }
}

// ---- STRIASELECTHEREKIND (LEDGER SR9496): select-here video|audio, the walk filtered by track kind (named tail block) ----
// NLE-SELECT-HERE-KIND. `select-here video` / `select-here audio` select only the clips under the playhead on tracks of
// that kind: the picks of THE one walk `Timeline::clips_at` (SR9481) through ONE filter on the track kind, set through
// THE select-set road `select_many` (a linked pick still brings its mates, of either kind: owed
// NLE-SELECT-HERE-KIND-ALONE); the primary is the first pick. `None` is the bare `select-here` (every kind). A selection
// word: no commit, no undo step. Refused `NoClip` with no clip of that kind under the playhead (selection kept),
// `NotKind` for any other argument.
impl EditorState {
    /// STRIASELECTHEREKIND: the clips under the playhead on `kind`'s tracks (every track for `None`) selected.
    pub fn select_here_kind_add(&mut self, kind: Option<crate::Kind>, additive: bool) -> Result<(), EditError> { // STRIASELECTHEREADD (SR9545): the additive flag taken (file tail)
        let picks: Vec<(usize, usize)> = self.clips_here_of(kind); // STRIADESELECTHEREKIND (SR9532): the one kind filter (file tail)
        let first = *picks.first().ok_or(EditError::NoClip)?; self.select_here_all_in(&picks, additive)?; let keep = self.selection.filter(|_| additive); // STRIASELECTHEREADD (SR9545): nothing new refused, the old primary kept (file tail)
        self.select_many(&picks, additive); // STRIASELECTHEREADD (SR9545): the one select-set road, additive (file tail)
        self.selection = keep.or(Some(first)); // STRIASELECTHEREADD (SR9545): the old primary, else the first pick (file tail)
        Ok(())
    }
    /// The `select-here <arg>` words of [`EditorState::verb`]; `None` for any other word (the bare word included).
    fn select_here_kind_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let (arg, mode) = Self::select_here_add_arg(v.strip_prefix("select-here ")?); Some(match arg { // STRIASELECTHEREADD (SR9545): `add` beside the kind (file tail); STRIASELECTHERETOGGLE (SR9566): the three-way mode (file tail)
            "" => self.select_here_mode(None, mode),
            "video" => self.select_here_mode(Some(crate::Kind::Video), mode),
            "audio" => self.select_here_mode(Some(crate::Kind::Audio), mode),
            _ => Err(EditError::NotKind),
        })
    }
}

// ---- STRIADESELECTHERE (LEDGER SR9513): the deselect-here word, the selected clips under the playhead dropped (named tail block) ----
// NLE-DESELECT-HERE. `deselect-here` drops from the set every clip under the playhead (THE one walk `Timeline::clips_at`,
// SR9481) and keeps the rest. The set is narrowed IN PLACE (`retain`), the way `select_alone` (SR967) narrows it, and NOT
// rebuilt through the select-set road `select_many`: that road's `select_add` calls `add_mates`, so a dropped clip linked
// to a kept one would come straight back. The new primary is the set's first; an empty result goes through the one
// `deselect`. A selection word: no commit, no undo step, the document untouched. Refused `NoClip` with no selected clip
// under the playhead, the selection kept.
impl EditorState {
    /// STRIADESELECTHERE: the selected clips under the playhead dropped; refused `NoClip` (selection kept) when none is.
    pub fn deselect_here_kind(&mut self, kind: Option<crate::Kind>) -> Result<(), EditError> { // STRIADESELECTHEREKIND (SR9532): the kind taken (file tail)
        let here = self.clips_here_of(kind); // STRIADESELECTHEREKIND (SR9532): the walk through the one kind filter (file tail)
        if !self.set.iter().any(|p| here.contains(p)) {
            return Err(EditError::NoClip);
        }
        self.set.retain(|p| !here.contains(p));
        if self.set.is_empty() {
            self.deselect();
        } else {
            self.selection = self.set.first().copied();
        }
        Ok(())
    }
    /// The `deselect-here` word of [`EditorState::verb`]; `None` for any other word.
    fn deselect_here_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        (v == "deselect-here").then(|| self.deselect_here())
    }
}

// ---- STRIADESELECTHEREKIND (LEDGER SR9532): deselect-here video|audio, the one kind filter on the one walk (named tail block) ----
// NLE-DESELECT-HERE-KIND. `deselect-here video` / `deselect-here audio` drop only the selected clips under the playhead on
// tracks of that kind; the bare word keeps both. The parent's fn itself takes the kind (`deselect_here_kind`, the set
// narrowed in place as before); `deselect_here` stays the bare name. `clips_here_of` is THE kind filter on THE one walk
// `Timeline::clips_at` (SR9481), called by `select_here_kind` (SR9496) and `deselect_here_kind` alike. A selection word:
// no commit, no undo step. Refused `NoClip` with no selected clip of that kind under the playhead (selection kept),
// `NotKind` for any other argument.
impl EditorState {
    /// STRIADESELECTHEREKIND: the clips under the playhead on `kind`'s tracks (every track for `None`), in the walk order.
    fn clips_here_of(&self, kind: Option<crate::Kind>) -> Vec<(usize, usize)> {
        self.clips_at_of(self.playhead, kind) // STRIASELECTAT (SR9586): the walk takes the tick, the playhead here (file tail)
    }
    /// STRIADESELECTHERE: the selected clips under the playhead dropped (every kind); refused `NoClip` when none is.
    pub fn deselect_here(&mut self) -> Result<(), EditError> {
        self.deselect_here_kind(None)
    }
    /// The `deselect-here <arg>` words of [`EditorState::verb`]; `None` for any other word (the bare word included).
    fn deselect_here_kind_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        Some(match v.strip_prefix("deselect-here ")?.trim() {
            "" => self.deselect_here_kind(None),
            "video" => self.deselect_here_kind(Some(crate::Kind::Video)),
            "audio" => self.deselect_here_kind(Some(crate::Kind::Audio)),
            _ => Err(EditError::NotKind),
        })
    }
}

// ---- STRIASELECTHEREADD (LEDGER SR9545): select-here add, the additive flag on the one select-set road (named tail block) ----
// NLE-SELECT-HERE-ADD. `select-here add` ADDS every clip under the playhead to the set and keeps what was selected (the
// primary stays when one was selected, else the first pick of the walk); `select-here add video|audio` (or `video|audio
// add`) adds by kind. The parent chain's fn takes the flag (`select_here_kind_add`) and reaches THE select-set road
// `select_many` with `additive` true: no second walk, no second kind filter. `select_here_kind` stays the name of the
// replacing pick. A selection word: no commit, no undo step. Refused `AllSelected` when every pick is already in the set
// (selection kept), `NoClip` with no clip under the playhead, `NotKind` for any other argument.
impl EditorState {
    /// STRIASELECTHEREKIND: the clips under the playhead on `kind`'s tracks (every track for `None`) selected, replacing
    /// the set.
    pub fn select_here_kind(&mut self, kind: Option<crate::Kind>) -> Result<(), EditError> {
        self.select_here_kind_add(kind, false)
    }
    /// STRIASELECTHEREADD: `AllSelected` when `additive` and every pick is already in the set; `Ok` otherwise.
    fn select_here_all_in(&self, picks: &[(usize, usize)], additive: bool) -> Result<(), EditError> {
        if additive && picks.iter().all(|p| self.set.contains(p)) {
            return Err(EditError::AllSelected);
        }
        Ok(())
    }
    /// STRIASELECTHEREADD: THE parse of `select-here`'s argument: the kind word left and the mode word that stood first or
    /// last (`add`, `add <k>`, `<k> add`; STRIASELECTHERETOGGLE: `toggle`, `toggle <k>`, `<k> toggle`); any other argument
    /// comes back trimmed with [`HereMode::Pick`]. ONE mode word is stripped, so `add toggle` leaves a kind that refuses.
    pub fn select_here_add_arg(arg: &str) -> (&str, HereMode) {
        let arg = arg.trim();
        if arg == "add" {
            return ("", HereMode::Add);
        }
        if let Some(k) = arg.strip_prefix("add ") {
            return (k.trim(), HereMode::Add);
        }
        if let Some(k) = arg.strip_suffix(" add") {
            return (k.trim(), HereMode::Add);
        }
        if arg == "toggle" {
            return ("", HereMode::Toggle);
        }
        if let Some(k) = arg.strip_prefix("toggle ").or_else(|| arg.strip_suffix(" toggle")) {
            return (k.trim(), HereMode::Toggle);
        }
        (arg, HereMode::Pick)
    }
}

// ---- STRIASELECTHERETOGGLE (LEDGER SR9566): select-here toggle, the picks under the playhead flipped (named tail block) ----
// NLE-SELECT-HERE-TOGGLE. `select-here toggle` flips the clips under the playhead: each selected one is dropped, each
// unselected one added, the rest of the set kept; `select-here toggle video|audio` (or `video|audio toggle`) flips by
// kind. The picks are THE one filtered walk `clips_here_of`; the unselected ones are added FIRST through THE select-set
// road `select_many` with `additive` true (their link mates come, as on every select road), THEN the selected ones are
// dropped by `drop_picks` (a drop first would let an added clip's `add_mates` hand a dropped mate straight back). The
// primary is the set's first; an empty set goes through the one `deselect`. A selection word: no commit, no undo step.
// Refused `NoClip` with no clip under the playhead (selection kept), `NotKind` for any other argument.
/// STRIASELECTHERETOGGLE: what `select-here`'s mode word asks for: replace the set (`Pick`, no word), add to it (`add`),
/// or flip the picks (`toggle`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HereMode {
    Pick,
    Add,
    Toggle,
}

impl EditorState {
    /// STRIASELECTHERETOGGLE: the `select-here` arms' one dispatch on the parsed mode.
    fn select_here_mode(&mut self, kind: Option<crate::Kind>, mode: HereMode) -> Result<(), EditError> {
        match mode {
            HereMode::Pick => self.select_here_kind_add(kind, false),
            HereMode::Add => self.select_here_kind_add(kind, true),
            HereMode::Toggle => self.select_here_toggle(kind),
        }
    }
    /// STRIASELECTHERETOGGLE: the clips under the playhead on `kind`'s tracks (every track for `None`) flipped in the
    /// set: the unselected ones added (link mates with them), then the selected ones dropped. Refused `NoClip` (selection
    /// kept) when no clip is under the playhead.
    pub fn select_here_toggle(&mut self, kind: Option<crate::Kind>) -> Result<(), EditError> {
        let picks = self.clips_here_of(kind);
        if picks.is_empty() {
            return Err(EditError::NoClip);
        }
        let (drops, adds): (Vec<(usize, usize)>, Vec<(usize, usize)>) = picks.into_iter().partition(|p| self.set.contains(p));
        self.select_many(&adds, true);
        self.drop_picks(&drops);
        if self.set.is_empty() {
            self.deselect();
        } else {
            self.selection = self.set.first().copied();
        }
        Ok(())
    }
    /// STRIASELECTHERETOGGLE: `drops` taken out of the set in place (the primary left to the caller). The fold's one
    /// narrowing fn is `deselect_here_kind` (SR9532); it narrows by its own walk and cannot take a subset, hence this.
    fn drop_picks(&mut self, drops: &[(usize, usize)]) {
        self.set.retain(|p| !drops.contains(p));
    }
}

// ---- STRIASELECTAT (LEDGER SR9586): select-at <time>, every clip under a typed time selected (named tail block) ----
// NLE-SELECT-AT. `select-at <time>` selects every clip under a TYPED time, where `select-here` uses the playhead; the
// playhead does not move. The time is read by ONE reader `at_time`: a whole number of ticks, else a timecode through the
// tree's one parser `edl::parse_tc` (at the timeline's integer fps). The picks are THE one filtered walk, now
// `clips_at_of(tick, kind)` (`clips_here_of` its one-line caller with the playhead), set through THE select-set road
// `select_many` (link mates come); the primary is the walk's first pick, as `select-here`. A selection word: no commit,
// no undo step. Refused `NoClip` with no clip under the time (past the end too; selection kept), `NotTime` for an
// unreadable time. The bare word is not an editor word (the host face refuses it with its usage line).
impl EditorState {
    /// STRIASELECTAT: the clips showing tick `t` on `kind`'s tracks (every track for `None`), in the walk order.
    fn clips_at_of(&self, t: i64, kind: Option<crate::Kind>) -> Vec<(usize, usize)> {
        let tl = &self.timeline;
        tl.clips_at(t).into_iter().filter(|&(i, _)| kind.map_or(true, |k| tl.tracks[i].kind == k)).collect()
    }
    /// STRIASELECTAT: THE read of a typed time: all ASCII digits are ticks, else `HH:MM:SS:FF` at the timeline's fps
    /// (none on a non-integer time base); `None` when unreadable.
    pub fn at_time(&self, arg: &str) -> Option<i64> {
        let arg = arg.trim();
        if !arg.is_empty() && arg.bytes().all(|b| b.is_ascii_digit()) {
            return arg.parse::<i64>().ok();
        }
        edl::parse_tc(arg, self.timeline.fps()?, 0).ok()
    }
    /// STRIASELECTAT: every clip under tick `t` selected, replacing the set (the primary the walk's first pick); refused
    /// `NoClip` (selection kept) when none is.
    pub fn select_at_time(&mut self, t: i64) -> Result<(), EditError> {
        let picks = self.clips_at_of(t, None);
        let first = *picks.first().ok_or(EditError::NoClip)?;
        self.select_many(&picks, false);
        self.selection = Some(first);
        Ok(())
    }
    /// The `select-at <time>` word of [`EditorState::verb`]; `None` for any other word (the bare word included).
    fn select_at_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let arg = v.strip_prefix("select-at ")?;
        Some(match self.at_time(arg) {
            Some(t) => self.select_at_time(t),
            None => Err(EditError::NotTime),
        })
    }
}
