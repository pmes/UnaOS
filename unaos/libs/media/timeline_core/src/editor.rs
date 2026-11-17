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
    pub clipboard: Vec<(usize, crate::Kind, Clip)>, // STRIACOPYPASTE (SR854): the copied clips as (track, its kind, clip), replaced whole by `copy` / `cut` (file tail)
    pub clipboard_spare: Vec<(usize, crate::Kind, Clip)>, // STRIACLIPBOARDSWAP (SR9549): one spare slot beside the clipboard, exchanged by `clipboard-swap`; outside the Timeline and outside undo exactly as the clipboard is; `clear_clipboard` leaves it alone (file tail)
}

impl EditorState {
    pub fn new(timeline: Timeline) -> EditorState {
        EditorState { timeline, selection: None, set: Vec::new(), playhead: 0, zoom: ZOOM_DEFAULT, undo: Vec::new(), redo: Vec::new(), transition: None, clipboard: Vec::new(), clipboard_spare: Vec::new() } // STRIACLIPBOARDSWAP (SR9549): the spare starts empty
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
        let ph = self.playhead; if let Some(r) = self.opacity_key_verb(v) { return Some(r); } if let Some(r) = self.opacity_verb(v) { return Some(r); } if let Some(r) = self.size_verb(v) { return Some(r); } if let Some(r) = self.look_verb(v) { return Some(r); } if let Some(r) = self.clipboard_verb(v) { return Some(r); } if let Some(r) = self.paste_mode_verb(v) { return Some(r); } if let Some(r) = self.dup_verb(v) { return Some(r); } if let Some(r) = self.copy_here_verb(v) { return Some(r); } if let Some(r) = self.copy_here_track_verb(v) { return Some(r); } if let Some(r) = self.paste_spare_verb(v) { return Some(r); } if let Some(r) = self.paste_sync_verb(v) { return Some(r); } if let Some(r) = self.paste_span_verb(v) { return Some(r); } // STRIAPASTEINSERTSPAN (SR9635): paste-insert span [sync] (file tail); STRIAPASTEINSERTSYNC (SR9610): paste-insert sync (file tail); STRIAPASTESPARE (SR9588): paste-spare [insert|over] (file tail); STRIAOPACITYKEYS (SR9048): `opacity-key` / `opacity-unkey` (file tail); STRIAOPACITY (SR868): `opacity <pct>` (file tail); NLETRANSITIONFACE (SR691): `kind` / `ease` (file tail); NLESIZEPOLICYUI (SR402): the `size` words (file tail); STRIACOPYPASTE (SR854): copy / cut / paste (file tail); STRIAPASTEINSERT (SR896): paste-insert / paste-over (file tail); STRIACLIPDUP (SR9202): dup / dup-ripple (file tail); STRIAPASTEHERE (SR9318): copy-here / copy-here insert (file tail); STRIACOPYHERETRACK (SR9340): copy-here track [<label>] [insert] (file tail)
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

// ---- STRIACOPYPASTE (LEDGER SR854): copy / cut / paste of the selection at the playhead (named tail block) ----
// `copy` / `cut` / `paste` ride THE verb dispatch both faces call. The clipboard is a value on the state beside the
// selection, outside the Timeline: not undone, not in the EDL, not dirtying the document, replaced WHOLE by each `copy` /
// `cut` (so it holds at most the set's clips; `view::Drag::shown` builds its scratch state through `EditorState::new`,
// so the clipboard never rides a drag preview). `copy` takes the set's clips (no commit); `cut` takes them then lifts them
// through `lift_selected` (ONE commit, the holes stay). `paste` keeps the copied layout, its lowest track on the
// selected clip's track (none selected: where it was copied from) and its earliest clip at the playhead, through
// `Timeline::paste` (THE `place` road, a paste never overwrites: `EditError::Overlap`) and ONE commit; the pasted clips
// become the set and the playhead moves to their end, so a repeat appends. Refused by name: nothing selected / an empty
// clipboard `EditError::NoClip`, `NoTrack`, `Kind`, `Overlap`.
impl EditorState {
    /// The set's clips as clipboard entries `(track, its kind, clip)`, in set order.
    fn copied(&self) -> Result<Vec<(usize, crate::Kind, Clip)>, EditError> {
        self.selection.ok_or(EditError::NoClip)?;
        let tl = &self.timeline;
        self.set.iter().map(|&(t, i)| tl.tracks.get(t).and_then(|tr| Some((t, tr.kind, *tr.clips.get(i)?))).ok_or(EditError::NoClip)).collect()
    }
    /// The selected clips onto the clipboard (no edit).
    pub fn copy_selected(&mut self) -> Result<(), EditError> {
        self.clipboard = self.copied()?;
        Ok(())
    }
    /// The selected clips onto the clipboard, then lifted (`lift_selected`, ONE commit); the clipboard changes only
    /// when the lift lands.
    pub fn cut_selected(&mut self) -> Result<(), EditError> {
        let c = self.copied()?;
        self.lift_selected()?;
        self.clipboard = c;
        Ok(())
    }
    /// The clipboard laid at the playhead on the selected track (see the block comment; ONE commit). STRIAPASTEINSERT (SR896): `mode` as `Timeline::paste_as` (None never overwrites, Insert ripples, Overwrite carves).
    pub fn paste_how(&mut self, mode: Option<crate::Mode>, sync: bool, span: bool) -> Result<(), EditError> { // STRIAPASTEINSERTSPAN (SR9635): `span` lays the set into ONE gap of its span; `paste_with` is its no-span wrapper (file tail); STRIAPASTEINSERTSYNC (SR9610): `sync` opens the same gap on every other track; `paste_as` is its no-sync wrapper (file tail)
        let t0 = self.clipboard.iter().map(|e| e.0).min().ok_or(EditError::NoClip)?;
        let a0 = self.clipboard.iter().map(|e| e.2.at).min().ok_or(EditError::NoClip)?;
        let base = self.selection.map_or(t0, |p| p.0);
        let items: Vec<(usize, crate::Kind, Clip)> = self.clipboard.iter().map(|&(t, k, c)| (t - t0 + base, k, Clip { at: c.at - a0 + self.playhead, ..c })).collect();
        let tl = if span { self.timeline.paste_insert_span(&items, sync)? } else if sync { self.timeline.paste_insert_sync(&items)? } else { self.timeline.paste_as(&items, mode)? }; // STRIAPASTEINSERTSYNC (SR9610): the sync form (timeline_core lib.rs tail)
        self.commit(tl);
        self.set.clear();
        for &(t, _, c) in &items {
            if let Some(i) = self.timeline.clip_at(t, c.at) {
                self.set.push((t, i));
            }
        }
        let first = items.first().and_then(|&(t, _, c)| self.timeline.clip_at(t, c.at).map(|i| (t, i)));
        self.set.sort_unstable();
        self.selection = first;
        self.settle();
        let end = items.iter().map(|e| e.2.end()).max().unwrap_or(self.playhead);
        self.seek(end);
        Ok(())
    }
    /// The `copy` / `cut` / `paste` words of [`EditorState::verb`]; `None` for any other word.
    fn clipboard_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        Some(match v {
            "copy" => self.copy_selected(),
            "cut" => self.cut_selected(),
            "paste" => self.paste(),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod striacopypaste_tests {
    use super::*;
    use crate::{Kind, SourceId};

    /// `verb_tests`' cut list (A 13..23 at 0, B 0..10 at 10, A 23..33 at 25) on V1 and on A1.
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
    fn striacopypaste_copy_paste_at_the_playhead_one_undo() {
        let mut st = state();
        let tl0 = st.timeline.clone();
        st.select(0, 1).unwrap();
        assert_eq!(st.verb("copy"), Some(Ok(())));
        assert_eq!((st.timeline == tl0, st.undo_depth()), (true, 0), "copy is no edit");
        assert_eq!(st.clipboard, alloc::vec![(0, Kind::Video, Clip::new(SourceId(1), 0, 10, 10))]);
        st.seek(35);
        assert_eq!(st.verb("paste"), Some(Ok(())));
        assert_eq!(st.timeline.tracks[0].clips[3], Clip::new(SourceId(1), 0, 10, 35));
        assert_eq!(st.timeline.tracks[1], tl0.tracks[1], "only the selected track");
        assert_eq!((st.selection, st.set.clone(), st.playhead), (Some((0, 3)), alloc::vec![(0, 3)], 45));
        assert_eq!(st.verb("paste"), Some(Ok(())), "a repeat appends");
        assert_eq!(st.timeline.tracks[0].clips[4], Clip::new(SourceId(1), 0, 10, 45));
        assert_eq!(st.undo_depth(), 2);
        assert_eq!(st.verb("undo"), Some(Ok(())));
        assert_eq!(st.verb("undo"), Some(Ok(())));
        assert_eq!(st.timeline, tl0, "one undo per paste");
        assert_eq!(st.clipboard.len(), 1, "the clipboard is not undone");
    }

    #[test]
    fn striacopypaste_cut_lifts_and_paste_puts_it_back() {
        let mut st = state();
        let tl0 = st.timeline.clone();
        st.select(0, 1).unwrap();
        assert_eq!(st.verb("cut"), Some(Ok(())));
        assert_eq!(st.timeline, tl0.lift(0, 1).unwrap(), "the hole stays");
        assert_eq!((st.selection, st.undo_depth()), (None, 1));
        st.seek(10);
        assert_eq!(st.verb("paste"), Some(Ok(())), "no selection: the track it was copied from");
        assert_eq!(st.timeline, tl0);
        assert_eq!(st.undo_depth(), 2);
    }

    #[test]
    fn striacopypaste_set_keeps_its_layout_across_tracks() {
        let mut st = state();
        st.select_many(&[(0, 0), (1, 1)], false);
        assert_eq!(st.verb("copy"), Some(Ok(())));
        st.seek(35);
        st.select(0, 2).unwrap();
        assert_eq!(st.verb("paste"), Some(Ok(())));
        assert_eq!(st.timeline.tracks[0].clips[3], Clip::new(SourceId(0), 13, 23, 35));
        assert_eq!(st.timeline.tracks[1].clips[3], Clip::new(SourceId(1), 0, 10, 45));
        assert_eq!((st.set.clone(), st.playhead), (alloc::vec![(0, 3), (1, 3)], 55));
    }

    #[test]
    fn striacopypaste_refusals_by_name_leave_the_state() {
        let mut st = state();
        assert_eq!(st.verb("copy"), Some(Err(EditError::NoClip)));
        assert_eq!(st.verb("cut"), Some(Err(EditError::NoClip)));
        assert_eq!(st.verb("paste"), Some(Err(EditError::NoClip)), "empty clipboard");
        st.select(0, 1).unwrap();
        st.verb("copy").unwrap().unwrap();
        let tl0 = st.timeline.clone();
        st.seek(12);
        assert_eq!(st.verb("paste"), Some(Err(EditError::Overlap)), "a paste never overwrites");
        st.seek(35);
        st.select(1, 0).unwrap();
        assert_eq!(st.verb("paste"), Some(Err(EditError::Kind)));
        assert_eq!((st.timeline == tl0, st.undo_depth()), (true, 0));
        assert_eq!(st.verb("copyx"), None);
    }
}

// ---- STRIAPASTEINSERT (LEDGER SR896): paste-insert / paste-over through the one paste walk (named tail block) ----
// `paste-insert` lays the clipboard through `Timeline::place(.., Mode::Insert)` (each target track ripples) and `paste-over`
// through `Mode::Overwrite` WITHOUT SR854's overlap refusal (it carves): the same anchor rule as `paste` (lowest copied
// track on the selected clip's track, earliest clip at the playhead), the same walk (`paste_as`), ONE commit each,
// all-or-nothing; the pasted clips become the set and the playhead moves to their end.
impl EditorState {
    /// SR854's paste: the clipboard laid at the playhead, never overwriting (`paste_as(None)`).
    pub fn paste(&mut self) -> Result<(), EditError> {
        self.paste_as(None)
    }
    /// The `paste-insert` / `paste-over` words of [`EditorState::verb`]; `None` for any other word.
    fn paste_mode_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        Some(match v {
            "paste-insert" => self.paste_as(Some(crate::Mode::Insert)),
            "paste-over" => self.paste_as(Some(crate::Mode::Overwrite)),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod striapasteinsert_tests {
    use super::*;
    use crate::{Kind, SourceId};

    /// SR854's fixture: A 13..23 at 0, B 0..10 at 10, A 23..33 at 25 on V1 and on A1.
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
    fn striapasteinsert_paste_insert_ripples_the_track_one_undo() {
        let mut st = state();
        let tl0 = st.timeline.clone();
        let (a, b) = (SourceId(0), SourceId(1));
        st.select(0, 1).unwrap();
        st.verb("copy").unwrap().unwrap();
        st.seek(12);
        assert_eq!(st.verb("paste-insert"), Some(Ok(())));
        assert_eq!(st.timeline.tracks[0].clips, alloc::vec![Clip::new(a, 13, 23, 0), Clip::new(b, 0, 2, 10), Clip::new(b, 0, 10, 12), Clip::new(b, 2, 10, 22), Clip::new(a, 23, 33, 35)]);
        assert_eq!(st.timeline.tracks[1], tl0.tracks[1], "only the selected track ripples");
        assert_eq!((st.selection, st.set.clone(), st.playhead, st.undo_depth()), (Some((0, 2)), alloc::vec![(0, 2)], 22, 1));
        assert_eq!(st.verb("undo"), Some(Ok(())));
        assert_eq!(st.timeline, tl0, "one undo per paste-insert");
    }

    #[test]
    fn striapasteinsert_paste_over_carves_one_undo() {
        let mut st = state();
        let tl0 = st.timeline.clone();
        let (a, b) = (SourceId(0), SourceId(1));
        st.select(0, 1).unwrap();
        st.verb("copy").unwrap().unwrap();
        st.seek(12);
        assert_eq!(st.verb("paste"), Some(Err(EditError::Overlap)), "the plain paste still never overwrites");
        assert_eq!(st.verb("paste-over"), Some(Ok(())));
        assert_eq!(st.timeline.tracks[0].clips, alloc::vec![Clip::new(a, 13, 23, 0), Clip::new(b, 0, 2, 10), Clip::new(b, 0, 10, 12), Clip::new(a, 23, 33, 25)]);
        assert_eq!(st.timeline.tracks[1], tl0.tracks[1]);
        assert_eq!((st.selection, st.playhead, st.undo_depth()), (Some((0, 2)), 22, 1));
        assert_eq!(st.verb("undo"), Some(Ok(())));
        assert_eq!(st.timeline, tl0);
    }

    #[test]
    fn striapasteinsert_contiguous_set_inserts_contiguously() {
        let mut st = state();
        let (a, b) = (SourceId(0), SourceId(1));
        st.select_many(&[(0, 1), (0, 0)], false);
        st.verb("copy").unwrap().unwrap();
        st.seek(25);
        st.select(0, 2).unwrap();
        assert_eq!(st.verb("paste-insert"), Some(Ok(())));
        assert_eq!(st.timeline.tracks[0].clips, alloc::vec![Clip::new(a, 13, 23, 0), Clip::new(b, 0, 10, 10), Clip::new(a, 13, 23, 25), Clip::new(b, 0, 10, 35), Clip::new(a, 23, 33, 45)]);
        assert_eq!((st.set.clone(), st.playhead, st.undo_depth()), (alloc::vec![(0, 2), (0, 3)], 45, 1));
    }

    #[test]
    fn striapasteinsert_refusals_by_name_leave_the_state() {
        let mut st = state();
        assert_eq!(st.verb("paste-insert"), Some(Err(EditError::NoClip)), "empty clipboard");
        assert_eq!(st.verb("paste-over"), Some(Err(EditError::NoClip)));
        st.select(0, 1).unwrap();
        st.verb("copy").unwrap().unwrap();
        let tl0 = st.timeline.clone();
        st.seek(35);
        st.select(1, 0).unwrap();
        assert_eq!(st.verb("paste-insert"), Some(Err(EditError::Kind)));
        assert_eq!(st.verb("paste-over"), Some(Err(EditError::Kind)));
        assert_eq!((st.timeline == tl0, st.undo_depth()), (true, 0));
        assert_eq!(st.verb("paste-under"), None);
    }
}

// ---- STRIACLIPDUP (LEDGER SR9202): dup / dup-ripple lay the set's copies after its last clip (named tail block) ----
// `dup` / `dup-ripple` ride THE verb dispatch both faces call. The set's clips (SR854's `copied`, the one reader of the
// selection as items) move by ONE delta, the set's last end minus its first start, each on its own track, so the copies
// keep the set's layout across tracks (an A/V pair stays in sync) and all land after the last selected clip. Each copy
// is the clip itself with a new `at` (`Clip { at, ..c }`: gain, fades, opacity and its keys, every field carried, none
// listed). They are laid through SR896's ONE walk `Timeline::paste_as` (THE `place` road): `dup` never overwrites
// (`EditError::Overlap` when anything sits there), `dup-ripple` inserts (each target track ripples); ONE commit, all or
// nothing. Outer-edge transitions are not copied (STRIACLIPDUPMORE SR9230 copies the inner joins). The copies become the set, the copy of the primary
// the primary; the playhead and the clipboard do not move. Refused by name, the state unchanged: nothing selected
// `EditError::NoClip`, and whatever the walk refuses.
impl EditorState {
    /// Lay a copy of each selected clip after the set's last clip, `mode` as `Timeline::paste_as` (None never
    /// overwrites, Insert ripples); ONE commit.
    pub fn dup_to(&mut self, mode: Option<crate::Mode>, here: Option<i64>, on: Option<usize>) -> Result<(), EditError> { // STRIACOPYHERETRACK (SR9340): `on` Some(track) lands the set's lowest track there, the rest keeping their offsets (file tail); STRIAPASTEHERE (SR9318): `here` Some(tick) anchors the set's first start there (copy-here); None is dup's after-the-last-clip (file tail)
        let primary = self.selection.ok_or(EditError::NoClip)?;
        let picks = self.set.clone();
        let items = self.copied()?;
        let first = items.iter().map(|e| e.2.at).min().ok_or(EditError::NoClip)?;
        let last = items.iter().map(|e| e.2.end()).max().ok_or(EditError::NoClip)?;
        let delta = here.map_or(last - first, |h| h - first); let re = dup_rebase(&items, on); // STRIACOPYHERETRACK (SR9340): the track rebase (file tail); STRIAPASTEHERE (SR9318): copy-here's delta lands the earliest start on the playhead
        let items: Vec<(usize, crate::Kind, Clip)> = items.iter().map(|&(t, k, c)| (dup_lane(t, re), k, Clip { at: c.at + delta, ..c })).collect();
        let tl = self.dup_joins(self.timeline.paste_as(&items, mode)?, &picks, delta, re)?; // STRIACLIPDUPMORE (SR9230): the joins between copied neighbours ride along (file tail)
        self.commit(tl);
        self.set.clear();
        let mut lead = None;
        for (&(t, _, c), &pick) in items.iter().zip(picks.iter()) {
            if let Some(i) = self.timeline.clip_at(t, c.at) {
                self.set.push((t, i));
                if pick == primary {
                    lead = Some((t, i));
                }
            }
        }
        self.set.sort_unstable();
        self.set.dedup();
        self.selection = lead.or_else(|| self.set.first().copied());
        self.settle();
        Ok(())
    }
    /// The `dup` / `dup-ripple` words of [`EditorState::verb`]; `None` for any other word.
    fn dup_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        Some(match v {
            "dup" => self.dup_as(None),
            "dup-ripple" => self.dup_as(Some(crate::Mode::Insert)),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod striaclipdup_tests {
    use super::*;
    use crate::{Kind, OpacityKeys, SourceId, TransitionKind};

    /// SR854's fixture: A 13..23 at 0, B 0..10 at 10, A 23..33 at 25 on V1 and on A1.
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
    fn striaclipdup_dup_lays_after_the_last_one_undo() {
        let mut st = state();
        {
            let c = &mut st.timeline.tracks[0].clips[2];
            c.gain_cdb = -600;
            c.fade_in = 2;
            c.fade_out = 3;
            c.opacity = 50;
            c.opacity_keys = OpacityKeys::NONE.with(28, 40).unwrap();
        }
        let tl0 = st.timeline.clone();
        st.select(0, 2).unwrap();
        st.seek(5);
        assert_eq!(st.verb("dup"), Some(Ok(())));
        let orig = tl0.tracks[0].clips[2];
        assert_eq!(st.timeline.tracks[0].clips[3], Clip { at: 35, ..orig }, "every field carried");
        assert_eq!(st.timeline.tracks[0].clips[..3], tl0.tracks[0].clips[..], "the originals stay");
        assert_eq!(st.timeline.tracks[1], tl0.tracks[1], "only the set's tracks");
        assert_eq!((st.selection, st.set.clone(), st.playhead, st.undo_depth()), (Some((0, 3)), alloc::vec![(0, 3)], 5, 1));
        assert!(st.clipboard.is_empty(), "the clipboard is not touched");
        assert_eq!(st.verb("dup"), Some(Ok(())), "a repeat appends after the copy");
        assert_eq!(st.timeline.tracks[0].clips[4], Clip { at: 45, ..orig });
        assert_eq!(st.verb("undo"), Some(Ok(())));
        assert_eq!(st.verb("undo"), Some(Ok(())));
        assert_eq!(st.timeline, tl0, "one undo per dup");
    }

    #[test]
    fn striaclipdup_set_keeps_its_layout_across_tracks() {
        let mut st = state();
        let (a, b) = (SourceId(0), SourceId(1));
        st.select_many(&[(0, 1), (1, 2)], false);
        assert_eq!(st.verb("dup"), Some(Ok(())));
        assert_eq!(st.timeline.tracks[0].clips[3], Clip::new(b, 0, 10, 35), "one delta: 35 - 10");
        assert_eq!(st.timeline.tracks[1].clips[3], Clip::new(a, 23, 33, 50));
        assert_eq!((st.selection, st.set.clone(), st.undo_depth()), (Some((0, 3)), alloc::vec![(0, 3), (1, 3)], 1));
    }

    #[test]
    fn striaclipdup_dup_ripple_ripples_and_copies_no_transition() {
        let mut st = state();
        let (a, b) = (SourceId(0), SourceId(1));
        st.timeline = st.timeline.add_transition(0, 10, TransitionKind::Dissolve, 2).unwrap();
        let tl0 = st.timeline.clone();
        st.select_many(&[(0, 0), (0, 1)], false);
        assert_eq!(st.verb("dup"), Some(Err(EditError::Overlap)), "A 23..33 sits at 25");
        assert_eq!(st.verb("dup-ripple"), Some(Ok(())));
        assert_eq!(st.timeline.tracks[0].clips, alloc::vec![Clip::new(a, 13, 23, 0), Clip::new(b, 0, 10, 10), Clip::new(a, 13, 23, 20), Clip::new(b, 0, 10, 30), Clip::new(a, 23, 33, 45)]);
        assert_eq!(st.timeline.tracks[0].transitions, alloc::vec![tl0.tracks[0].transitions[0], Transition { at: 30, ..tl0.tracks[0].transitions[0] }], "the joining transition is copied");
        assert_eq!(st.timeline.tracks[1], tl0.tracks[1], "only the set's track ripples");
        assert_eq!((st.selection, st.set.clone(), st.undo_depth()), (Some((0, 2)), alloc::vec![(0, 2), (0, 3)], 1));
        assert_eq!(st.verb("undo"), Some(Ok(())));
        assert_eq!(st.timeline, tl0);
    }

    #[test]
    fn striaclipdup_refusals_by_name_leave_the_state() {
        let mut st = state();
        assert_eq!(st.verb("dup"), Some(Err(EditError::NoClip)));
        assert_eq!(st.verb("dup-ripple"), Some(Err(EditError::NoClip)));
        let tl0 = st.timeline.clone();
        st.select(0, 0).unwrap();
        assert_eq!(st.verb("dup"), Some(Err(EditError::Overlap)), "B sits right after A");
        assert_eq!((st.timeline == tl0, st.undo_depth(), st.selection), (true, 0, Some((0, 0))));
        assert_eq!(st.verb("dupx"), None);
    }
}

// ---- STRIACLIPDUPMORE (LEDGER SR9230): a dup carries the joins between its copied neighbours (named tail block) ----
// A transition or an explicit audio crossfade on a cut BETWEEN two set neighbours (butted on one track, both in the set)
// is laid again on the copies' cut, `cut + delta` (the copies keep the set's layout, so that cut is a cut again), through
// the model's own add ops on the pasted value before the ONE commit: `put_transition` (THE body of both add ops, every
// field carried: kind, dur, ease, want) and `add_audio_xfade` (track, dur, curve). The implied crossfade (NLE3b's
// pairing) re-derives itself from the copies. A join on the set's outer edge (from / to black, or a cut whose other clip
// is not in the set) is not copied. A join the model refuses on the copy refuses the whole word by name, nothing changed.
impl EditorState {
    /// The pasted value `tl` with each join between two copied neighbours of `picks` (indices into `self.timeline`, the
    /// value before the paste) laid again on the copies' cut, `delta` later.
    fn dup_joins(&self, mut tl: Timeline, picks: &[(usize, usize)], delta: i64, re: (usize, usize)) -> Result<Timeline, EditError> { // STRIACOPYHERETRACK (SR9340): `re` the copies' track rebase (file tail)
        for &(t, i) in picks {
            if !picks.contains(&(t, i + 1)) {
                continue;
            }
            let Some(tr) = self.timeline.tracks.get(t) else { continue };
            let (Some(o), Some(n)) = (tr.clips.get(i), tr.clips.get(i + 1)) else { continue };
            if o.end() != n.at {
                continue;
            }
            let cut = n.at;
            if let Some(x) = tr.transitions.iter().find(|x| x.at == cut && !x.from_black && !x.to_black) {
                tl = tl.put_transition(dup_lane(t, re), Transition { at: cut + delta, ..*x })?;
            }
            if let Some(x) = self.timeline.audio_xfades.iter().find(|x| x.track == t && x.at == cut) {
                tl = tl.add_audio_xfade(dup_lane(t, re), cut + delta, x.dur, x.curve)?;
            }
        }
        self.dup_edges(tl, picks, delta, re) // STRIACLIPDUPKERNEL (SR9250): the run's from / to black edges ride along (file tail)
    }
}

#[cfg(test)]
mod striaclipdupmore_tests {
    use super::*;
    use crate::{Curve, Ease, Kind, SourceId, TransitionKind};

    /// SR854's fixture: A 13..23 at 0, B 0..10 at 10, A 23..33 at 25 on V1 and on A1.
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

    /// The same with each track cut to A 13..23 at 0, B 0..10 at 10 (nothing after the pair).
    fn pair() -> EditorState {
        let mut st = state();
        for t in 0..2 {
            st.timeline.tracks[t].clips.truncate(2);
        }
        st
    }

    #[test]
    fn striaclipdupmore_dup_copies_the_joining_transition() {
        let mut st = pair();
        st.timeline = st.timeline.add_transition(0, 10, TransitionKind::Dissolve, 2).unwrap();
        st.timeline.tracks[0].transitions[0].ease = Ease::In;
        st.timeline.tracks[0].transitions[0].want = Some(4);
        let tl0 = st.timeline.clone();
        let x = tl0.tracks[0].transitions[0];
        st.select_many(&[(0, 0), (0, 1)], false);
        assert_eq!(st.verb("dup"), Some(Ok(())));
        assert_eq!(st.timeline.tracks[0].clips[2..], [Clip::new(SourceId(0), 13, 23, 20), Clip::new(SourceId(1), 0, 10, 30)]);
        assert_eq!(st.timeline.tracks[0].transitions, alloc::vec![x, Transition { at: 30, ..x }], "every field carried");
        assert_eq!(st.undo_depth(), 1);
        assert_eq!(st.verb("undo"), Some(Ok(())));
        assert_eq!(st.timeline, tl0, "one undo");
    }

    #[test]
    fn striaclipdupmore_outer_edge_not_copied() {
        let mut st = pair();
        st.timeline = st.timeline.add_transition(0, 10, TransitionKind::Dissolve, 2).unwrap();
        let tl0 = st.timeline.clone();
        st.select(0, 1).unwrap();
        assert_eq!(st.verb("dup"), Some(Ok(())));
        assert_eq!(st.timeline.tracks[0].clips[2], Clip::new(SourceId(1), 0, 10, 20));
        assert_eq!(st.timeline.tracks[0].transitions, tl0.tracks[0].transitions, "a join to a clip outside the set stays alone");
    }

    #[test]
    fn striaclipdupmore_audio_xfade_copied() {
        let mut st = pair();
        st.timeline = st.timeline.add_audio_xfade(1, 10, 2, Curve::EqualPower).unwrap();
        st.select_many(&[(1, 0), (1, 1)], false);
        assert_eq!(st.verb("dup"), Some(Ok(())));
        let at: Vec<(usize, i64, i64, Curve)> = st.timeline.audio_xfades.iter().map(|x| (x.track, x.at, x.dur, x.curve)).collect();
        assert_eq!(at, alloc::vec![(1, 10, 2, Curve::EqualPower), (1, 30, 2, Curve::EqualPower)]);
        assert_eq!(st.undo_depth(), 1);
    }

    #[test]
    fn striaclipdupmore_dup_ripple_copies_the_join() {
        let mut st = state();
        st.timeline = st.timeline.add_audio_xfade(1, 10, 2, Curve::EqualPower).unwrap();
        let tl0 = st.timeline.clone();
        st.select_many(&[(1, 0), (1, 1)], false);
        assert_eq!(st.verb("dup-ripple"), Some(Ok(())));
        assert_eq!(st.timeline.tracks[1].clips[4], Clip::new(SourceId(0), 23, 33, 45), "the track ripples");
        let at: Vec<(usize, i64)> = st.timeline.audio_xfades.iter().map(|x| (x.track, x.at)).collect();
        assert_eq!(at, alloc::vec![(1, 10), (1, 30)]);
        assert_eq!(st.verb("undo"), Some(Ok(())));
        assert_eq!(st.timeline, tl0);
    }

    /// A1 holds A 39..49 ending at 30 (a handle of 1) and B starting at 30: the copied V1 dissolve at 30 pairs with that
    /// audio cut (NLE3b) and its 2 ticks do not fit the handle, so the model refuses the join and the word with it.
    #[test]
    fn striaclipdupmore_refused_copy_refuses_the_word() {
        let mut st = pair();
        let (a, b) = (SourceId(0), SourceId(1));
        st.timeline.tracks[1].clips = alloc::vec![Clip::new(a, 39, 49, 20), Clip::new(b, 0, 10, 30)];
        st.timeline = st.timeline.add_transition(0, 10, TransitionKind::Dissolve, 2).unwrap();
        let tl0 = st.timeline.clone();
        st.select_many(&[(0, 0), (0, 1)], false);
        assert_eq!(st.verb("dup"), Some(Err(EditError::Handle)));
        assert_eq!((st.timeline == tl0, st.undo_depth()), (true, 0));
    }
}

// ---- STRIACLIPDUPKERNEL (LEDGER SR9250): a dup carries its run's from / to black edges (named tail block) ----
// A from-black transition on a selected clip's head, or a to-black one on its tail, is laid again on the copy's head /
// tail (`delta` later) through THE transition body `put_transition` (every field carried), when that edge of the copy is
// still an outer edge: no clip of the pasted track ends at the copy's head (from black) or starts at its tail (to black).
// A copy keeps its length and handle, so only a clip starting inside the copy's black can refuse it: the model's refusal
// refuses the whole word by name, nothing changed (the parent's ONE commit has not run yet).
impl EditorState {
    /// The pasted value `tl` with each from / to black edge of `picks` (indices into `self.timeline`, the value before
    /// the paste) laid again on its copy, `delta` later, where the copy's edge is still open.
    fn dup_edges(&self, mut tl: Timeline, picks: &[(usize, usize)], delta: i64, re: (usize, usize)) -> Result<Timeline, EditError> { // STRIACOPYHERETRACK (SR9340): `re` the copies' track rebase (file tail)
        for &(t, i) in picks {
            let Some(tr) = self.timeline.tracks.get(t) else { continue };
            let Some(c) = tr.clips.get(i) else { continue };
            let (head, tail) = (c.at + delta, c.end() + delta);
            if let Some(x) = tr.transitions.iter().find(|x| x.from_black && x.at == c.at) {
                let butted = tl.tracks.get(dup_lane(t, re)).is_some_and(|ct| ct.clips.iter().any(|d| d.end() == head));
                if !butted {
                    tl = tl.put_transition(dup_lane(t, re), Transition { at: head, ..*x })?;
                }
            }
            if let Some(x) = tr.transitions.iter().find(|x| x.to_black && x.at == c.end()) {
                let butted = tl.tracks.get(dup_lane(t, re)).is_some_and(|ct| ct.clips.iter().any(|d| d.at == tail));
                if !butted {
                    tl = tl.put_transition(dup_lane(t, re), Transition { at: tail, ..*x })?;
                }
            }
        }
        Ok(tl)
    }
}

#[cfg(test)]
mod striaclipdupkernel_tests {
    use super::*;
    use crate::{Kind, SourceId, TransitionKind};

    /// V1 holds `v1`, A1 holds A 13..28 at `a1_at` (sources A and B, 50 ticks each).
    fn state(v1: Vec<Clip>, a1_at: i64) -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let _b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = v1;
        tl.tracks[1].clips = alloc::vec![Clip::new(a, 13, 28, a1_at)];
        EditorState::new(tl)
    }

    #[test]
    fn striaclipdupkernel_from_black_copied() {
        let (a, b) = (SourceId(0), SourceId(1));
        let mut st = state(alloc::vec![Clip::new(b, 0, 10, 10)], 10);
        st.timeline = st.timeline.add_transition_from_black(0, 10, TransitionKind::Dissolve, 2).unwrap();
        let tl0 = st.timeline.clone();
        let x = tl0.tracks[0].transitions[0];
        st.select_many(&[(0, 0), (1, 0)], false);
        assert_eq!(st.verb("dup"), Some(Ok(())));
        assert_eq!(st.timeline.tracks[0].clips, alloc::vec![Clip::new(b, 0, 10, 10), Clip::new(b, 0, 10, 25)]);
        assert_eq!(st.timeline.tracks[1].clips[1], Clip::new(a, 13, 28, 25));
        assert_eq!(st.timeline.tracks[0].transitions, alloc::vec![x, Transition { at: 25, ..x }], "every field carried");
        assert_eq!(st.undo_depth(), 1);
        assert_eq!(st.verb("undo"), Some(Ok(())));
        assert_eq!(st.timeline, tl0, "one undo");
    }

    #[test]
    fn striaclipdupkernel_from_black_butted_not_copied() {
        let b = SourceId(1);
        let mut st = state(alloc::vec![Clip::new(b, 0, 10, 10)], 40);
        st.timeline = st.timeline.add_transition_from_black(0, 10, TransitionKind::Dissolve, 2).unwrap();
        let tl0 = st.timeline.clone();
        st.select(0, 0).unwrap();
        assert_eq!(st.verb("dup"), Some(Ok(())));
        assert_eq!(st.timeline.tracks[0].clips[1], Clip::new(b, 0, 10, 20), "the copy butts the original");
        assert_eq!(st.timeline.tracks[0].transitions, tl0.tracks[0].transitions, "a butted head is no edge");
    }

    #[test]
    fn striaclipdupkernel_to_black_copied() {
        let b = SourceId(1);
        let mut st = state(alloc::vec![Clip::new(b, 0, 10, 0)], 0);
        st.timeline = st.timeline.add_transition_to_black(0, 10, TransitionKind::Dissolve, 2).unwrap();
        let x = st.timeline.tracks[0].transitions[0];
        st.select_many(&[(0, 0), (1, 0)], false);
        assert_eq!(st.verb("dup"), Some(Ok(())));
        assert_eq!(st.timeline.tracks[0].clips[1], Clip::new(b, 0, 10, 15));
        assert_eq!(st.timeline.tracks[0].transitions, alloc::vec![x, Transition { at: 25, ..x }]);
        assert_eq!(st.undo_depth(), 1);
    }

    #[test]
    fn striaclipdupkernel_to_black_butted_not_copied() {
        let (a, b) = (SourceId(0), SourceId(1));
        let mut st = state(alloc::vec![Clip::new(b, 0, 10, 0), Clip::new(a, 0, 5, 25)], 0);
        st.timeline = st.timeline.add_transition_to_black(0, 10, TransitionKind::Dissolve, 2).unwrap();
        let tl0 = st.timeline.clone();
        st.select_many(&[(0, 0), (1, 0)], false);
        assert_eq!(st.verb("dup"), Some(Ok(())));
        assert_eq!(st.timeline.tracks[0].clips[1], Clip::new(b, 0, 10, 15));
        assert_eq!(st.timeline.tracks[0].transitions, tl0.tracks[0].transitions, "a clip starts at the copy's tail");
    }

    /// V1 A 0..5 starts at 26, inside the copy's black 25..27: the model refuses the edge (`Handle`) and the word with it.
    #[test]
    fn striaclipdupkernel_to_black_refused_refuses_the_word() {
        let (a, b) = (SourceId(0), SourceId(1));
        let mut st = state(alloc::vec![Clip::new(b, 0, 10, 0), Clip::new(a, 0, 5, 26)], 0);
        st.timeline = st.timeline.add_transition_to_black(0, 10, TransitionKind::Dissolve, 2).unwrap();
        let tl0 = st.timeline.clone();
        st.select_many(&[(0, 0), (1, 0)], false);
        assert_eq!(st.verb("dup"), Some(Err(EditError::Handle)));
        assert_eq!((st.timeline == tl0, st.undo_depth()), (true, 0));
    }
}

// ---- STRIAPASTEHERE (LEDGER SR9318): copy-here lays a copy of the selection at the playhead (named tail block) ----
// `copy-here` / `copy-here insert` ride THE verb dispatch both faces call. They are SR9202's dup walk with one anchor:
// `dup_to(mode, Some(playhead))` moves the set's clips by ONE delta, the playhead minus the set's earliest start, each on
// its own track (the rest keep their offsets), and lays them through SR896's ONE walk `Timeline::paste_as` (THE `place`
// road): `copy-here` overwrites (carves what is there), `copy-here insert` inserts (each target track ripples). The
// joins between copied neighbours and the run's black edges ride along (SR9230 / SR9250); ONE commit, all or nothing; the
// copies become the set, the primary's copy the primary; the playhead and the clipboard do not move. Refused by name, the
// state unchanged: nothing selected `EditError::NoClip`; a landing that breaks a transition's cut `EditError::Transition`
// (`place`'s retarget); whatever else the walk refuses. Any other argument is not this verb.
impl EditorState {
    /// SR9202's dup: a copy of each selected clip after the set's last clip (`dup_to(mode, None)`).
    pub fn dup_as(&mut self, mode: Option<crate::Mode>) -> Result<(), EditError> {
        self.dup_to(mode, None, None)
    }
    /// A copy of each selected clip with the set's earliest start on the playhead, `mode` as `Timeline::paste_as`; ONE
    /// commit.
    pub fn copy_here(&mut self, mode: Option<crate::Mode>) -> Result<(), EditError> {
        self.dup_to(mode, Some(self.playhead), None)
    }
    /// The `copy-here` / `copy-here insert` words of [`EditorState::verb`]; `None` for any other word.
    fn copy_here_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let mut w = v.split_ascii_whitespace();
        if w.next() != Some("copy-here") {
            return None;
        }
        Some(match (w.next(), w.next()) {
            (None, None) => self.copy_here(Some(crate::Mode::Overwrite)),
            (Some("insert"), None) => self.copy_here(Some(crate::Mode::Insert)),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod striapastehere_tests {
    use super::*;
    use crate::{Kind, SourceId, TransitionKind};

    /// `verb_tests`' cut list (A 13..23 at 0, B 0..10 at 10, A 23..33 at 25) on V1 and on A1.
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

    fn spans(st: &EditorState, t: usize) -> Vec<(i64, i64, i64)> {
        st.timeline.tracks[t].clips.iter().map(|c| (c.src_in, c.src_out, c.at)).collect()
    }

    #[test]
    fn striapastehere_copy_here_overwrites_at_the_playhead_one_undo() {
        let mut st = state();
        let tl0 = st.timeline.clone();
        st.select(0, 1).unwrap();
        st.seek(30);
        assert_eq!(st.verb("copy-here"), Some(Ok(())));
        assert_eq!(spans(&st, 0), alloc::vec![(13, 23, 0), (0, 10, 10), (23, 28, 25), (0, 10, 30)]);
        assert_eq!(st.timeline.tracks[0].clips[3].src, SourceId(1));
        assert_eq!(st.timeline.tracks[1], tl0.tracks[1], "only the copied clip's own track");
        assert_eq!((st.undo_depth(), st.selection, st.set.clone(), st.playhead), (1, Some((0, 3)), alloc::vec![(0, 3)], 30));
        assert!(st.clipboard.is_empty(), "the clipboard is not touched");
        assert_eq!(st.verb("undo"), Some(Ok(())));
        assert_eq!(st.timeline, tl0);
    }

    #[test]
    fn striapastehere_set_keeps_its_offsets_on_its_own_tracks() {
        let mut st = state();
        st.select_many(&[(0, 0), (1, 1)], false);
        st.seek(35);
        assert_eq!(st.verb("copy-here"), Some(Ok(())));
        assert_eq!(st.timeline.tracks[0].clips[3], Clip::new(SourceId(0), 13, 23, 35));
        assert_eq!(st.timeline.tracks[1].clips[3], Clip::new(SourceId(1), 0, 10, 45));
        assert_eq!((st.set.clone(), st.undo_depth()), (alloc::vec![(0, 3), (1, 3)], 1));
    }

    #[test]
    fn striapastehere_insert_pushes_what_is_there_later() {
        let mut st = state();
        let tl0 = st.timeline.clone();
        st.select(0, 1).unwrap();
        st.seek(30);
        assert_eq!(st.verb("copy-here insert"), Some(Ok(())));
        assert_eq!(spans(&st, 0), alloc::vec![(13, 23, 0), (0, 10, 10), (23, 28, 25), (0, 10, 30), (28, 33, 40)]);
        assert_eq!(st.timeline.tracks[1], tl0.tracks[1]);
        assert_eq!((st.undo_depth(), st.selection, st.playhead), (1, Some((0, 3)), 30));
    }

    #[test]
    fn striapastehere_refusals_by_name_leave_the_state() {
        let mut st = state();
        let tl0 = st.timeline.clone();
        assert_eq!(st.verb("copy-here"), Some(Err(EditError::NoClip)));
        assert_eq!(st.verb("copy-here insert"), Some(Err(EditError::NoClip)));
        st.timeline = st.timeline.add_transition(0, 10, TransitionKind::Dissolve, 2).unwrap();
        let tl1 = st.timeline.clone();
        st.select(0, 2).unwrap();
        st.seek(5);
        assert_eq!(st.verb("copy-here"), Some(Err(EditError::Transition)), "the copy at 5..15 carves the dissolved cut at 10");
        assert_eq!((st.timeline == tl1, st.undo_depth()), (true, 0));
        assert_eq!(st.verb("copy-here sideways"), None);
        assert_eq!(st.verb("copy-heres"), None);
        assert_ne!(tl0, tl1);
    }
}

// ---- STRIACOPYHERETRACK (LEDGER SR9340): copy-here track lands the copy on a named track (named tail block) ----
// `copy-here track [<label>] [insert]` rides THE verb dispatch both faces call. It is SR9318's `copy-here` (SR9202's dup
// walk, the set's earliest start on the playhead) with ONE more anchor of `dup_to`: `on`, the track the set's LOWEST track
// lands on, every other copy keeping its track offset from that one (`t - t0 + on`, the paste road's arithmetic, here
// `dup_rebase` / `dup_lane`); the rebase reaches the joins and black edges (`dup_joins` / `dup_edges`) so they ride onto
// the copies' tracks. The target: `<label>` as the face prints tracks (`V2`, `A1`), read back through
// `Timeline::track_number`; no label: the primary's track (the paste road's base). `insert` ripples each target track,
// else the copy overwrites (carves). ONE commit, all or nothing; the copies become the set, the primary's copy the
// primary; the playhead and the clipboard do not move. Refused by name, the state unchanged: an unknown label
// `EditError::NoTrack`; nothing selected `NoClip`; a copy landing past the last track `NoTrack` or on a track of the
// other kind `Kind` (`Timeline::paste_as`); whatever else the walk refuses. Any other argument is not this verb.

/// The rebase `(t0, on)`: `t0` the items' lowest track, `on` where it lands (none: `t0`, every item on its own track).
fn dup_rebase(items: &[(usize, crate::Kind, Clip)], on: Option<usize>) -> (usize, usize) {
    let t0 = items.iter().map(|e| e.0).min().unwrap_or(0);
    (t0, on.unwrap_or(t0))
}

/// Track `t` (at or above the rebase's `t0`) under the rebase `re`.
fn dup_lane(t: usize, re: (usize, usize)) -> usize {
    t - re.0 + re.1
}

impl EditorState {
    /// The track the face prints as `label` (`V2`, `A1`: the kind's letter and its 1-based number within the kind).
    fn track_labelled(&self, label: &str) -> Option<usize> {
        let (kind, n) = match label.strip_prefix('V') {
            Some(n) => (crate::Kind::Video, n),
            None => (crate::Kind::Audio, label.strip_prefix('A')?),
        };
        let n: usize = n.parse().ok()?;
        let tl = &self.timeline;
        (0..tl.tracks.len()).find(|&t| tl.tracks[t].kind == kind && tl.track_number(t) == Some(n))
    }
    /// A copy of each selected clip with the set's earliest start on the playhead and its lowest track on the track
    /// labelled `label` (none: the primary's track), `mode` as `Timeline::paste_as`; ONE commit.
    pub fn copy_here_track(&mut self, mode: Option<crate::Mode>, label: Option<&str>) -> Result<(), EditError> {
        let on = match label {
            Some(l) => Some(self.track_labelled(l).ok_or(EditError::NoTrack)?),
            None => self.selection.map(|p| p.0),
        };
        self.dup_to(mode, Some(self.playhead), on)
    }
    /// The `copy-here track [<label>] [insert]` words of [`EditorState::verb`]; `None` for any other word.
    fn copy_here_track_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let w: Vec<&str> = v.split_ascii_whitespace().collect();
        let (label, mode) = match w.as_slice() {
            ["copy-here", "track"] => (None, crate::Mode::Overwrite),
            ["copy-here", "track", "insert"] => (None, crate::Mode::Insert),
            ["copy-here", "track", l] => (Some(*l), crate::Mode::Overwrite),
            ["copy-here", "track", l, "insert"] => (Some(*l), crate::Mode::Insert),
            _ => return None,
        };
        Some(self.copy_here_track(Some(mode), label))
    }
}

#[cfg(test)]
mod striacopyheretrack_tests {
    use super::*;
    use crate::{Kind, SourceId, TransitionKind};

    /// V1 (0): A 13..23 at 0, B 0..10 at 10, A 23..33 at 25; V2 (1): B 0..10 at 40; V3 (2): empty; A1 (3): as V1.
    fn state() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 13, 23, 0), Clip::new(b, 0, 10, 10), Clip::new(a, 23, 33, 25)];
        tl.tracks[1].clips = alloc::vec![Clip::new(b, 0, 10, 40)];
        tl.tracks[3].clips = tl.tracks[0].clips.clone();
        EditorState::new(tl)
    }

    #[test]
    fn striacopyheretrack_single_clip_bare_is_copy_here_and_label_names_the_track() {
        let b = SourceId(1);
        let mut st = state();
        let tl0 = st.timeline.clone();
        st.select(0, 1).unwrap();
        st.seek(30);
        let mut twin = st.clone();
        assert_eq!(st.verb("copy-here track"), Some(Ok(())));
        assert_eq!(twin.verb("copy-here"), Some(Ok(())));
        assert_eq!(st.timeline, twin.timeline, "the primary's track is the set's lowest: the bare word is copy-here");
        assert_eq!(st.verb("undo"), Some(Ok(())));
        assert_eq!(st.timeline, tl0);
        st.select(0, 1).unwrap();
        assert_eq!(st.verb("copy-here track V2"), Some(Ok(())));
        assert_eq!(st.timeline.tracks[1].clips, alloc::vec![Clip::new(b, 0, 10, 30), Clip::new(b, 0, 10, 40)]);
        assert_eq!(st.timeline.tracks[0], tl0.tracks[0], "the source track is not touched");
        assert_eq!((st.undo_depth(), st.selection, st.set.clone(), st.playhead), (1, Some((1, 0)), alloc::vec![(1, 0)], 30));
        assert!(st.clipboard.is_empty(), "the clipboard is not touched");
        assert_eq!(st.verb("undo"), Some(Ok(())));
        st.select(0, 1).unwrap();
        st.seek(35);
        assert_eq!(st.verb("copy-here track V2 insert"), Some(Ok(())));
        assert_eq!(st.timeline.tracks[1].clips, alloc::vec![Clip::new(b, 0, 10, 35), Clip::new(b, 0, 10, 50)], "V2 ripples");
        assert_eq!(st.timeline.tracks[0], tl0.tracks[0]);
    }

    #[test]
    fn striacopyheretrack_set_keeps_its_track_offsets() {
        let b = SourceId(1);
        let mut st = state();
        let tl0 = st.timeline.clone();
        st.select(0, 1).unwrap();
        st.select_add(1, 0).unwrap();
        st.seek(50);
        assert_eq!(st.verb("copy-here track"), Some(Ok(())), "the primary sits on V2: the set's lowest track (V1) lands there");
        assert_eq!(st.timeline.tracks[1].clips, alloc::vec![Clip::new(b, 0, 10, 40), Clip::new(b, 0, 10, 50)]);
        assert_eq!(st.timeline.tracks[2].clips, alloc::vec![Clip::new(b, 0, 10, 80)], "V2's clip one track up, 30 later");
        assert_eq!(st.timeline.tracks[0], tl0.tracks[0]);
        assert_eq!((st.undo_depth(), st.selection, st.set.clone()), (1, Some((2, 0)), alloc::vec![(1, 1), (2, 0)]));
        assert_eq!(st.verb("undo"), Some(Ok(())));
        assert_eq!(st.timeline, tl0);
    }

    #[test]
    fn striacopyheretrack_join_rides_onto_the_target_track() {
        let (a, b) = (SourceId(0), SourceId(1));
        let mut st = state();
        st.timeline = st.timeline.add_transition(0, 10, TransitionKind::Dissolve, 2).unwrap();
        let x = st.timeline.tracks[0].transitions[0];
        st.select_many(&[(0, 0), (0, 1)], false);
        st.seek(50);
        assert_eq!(st.verb("copy-here track V2"), Some(Ok(())));
        assert_eq!(st.timeline.tracks[1].clips, alloc::vec![Clip::new(b, 0, 10, 40), Clip::new(a, 13, 23, 50), Clip::new(b, 0, 10, 60)]);
        assert_eq!(st.timeline.tracks[1].transitions, alloc::vec![Transition { at: 60, ..x }], "the join lands on V2, every field carried");
        assert_eq!(st.timeline.tracks[0].transitions, alloc::vec![x]);
        assert_eq!(st.undo_depth(), 1);
    }

    #[test]
    fn striacopyheretrack_refusals_by_name_leave_the_state() {
        let mut st = state();
        let tl0 = st.timeline.clone();
        assert_eq!(st.verb("copy-here track"), Some(Err(EditError::NoClip)));
        assert_eq!(st.verb("copy-here track V2"), Some(Err(EditError::NoClip)));
        st.select(0, 1).unwrap();
        for label in ["V9", "A2", "A0", "sideways"] {
            assert_eq!(st.verb(&alloc::format!("copy-here track {label}")), Some(Err(EditError::NoTrack)), "{label}");
        }
        assert_eq!(st.verb("copy-here track A1"), Some(Err(EditError::Kind)));
        st.select_add(3, 1).unwrap();
        assert_eq!(st.verb("copy-here track"), Some(Err(EditError::Kind)), "the primary on A1: V1's copy would land on A1");
        assert_eq!(st.verb("copy-here track V2"), Some(Err(EditError::NoTrack)), "A1's copy would land past the last track");
        assert_eq!((st.timeline == tl0, st.undo_depth()), (true, 0));
        assert_eq!(st.verb("copy-here tracks"), None);
        assert_eq!(st.verb("copy-here track V2 insert now"), None);
    }
}

// ---- STRIACLIPBOARDCLEAR (LEDGER SR9519): the clipboard emptied (named tail block) ----
// NLE-CLIPBOARD-CLEAR. The host face's `clipboard-clear` word empties SR854's clipboard through this ONE fn, which writes
// the one field: no commit (the clipboard is outside the Timeline and outside undo), the timeline, the selection, the
// playhead and the undo stacks untouched. After it `paste` refuses `EditError::NoClip` exactly as on a fresh document.
impl EditorState {
    /// The clipboard emptied; the number of clips dropped (0 when it was already empty).
    pub fn clear_clipboard(&mut self) -> usize {
        core::mem::take(&mut self.clipboard).len()
    }
}

#[cfg(test)]
mod striaclipboardclear_tests {
    use super::*;
    use crate::{Kind, SourceId};

    /// copy, then the clear drops the one clip, a second clear drops none, and paste refuses as on a fresh document;
    /// no undo step, the timeline untouched.
    #[test]
    fn striaclipboardclear_takes_the_field_and_paste_refuses() {
        let mut tl = Timeline::new(25);
        let b = tl.add_source("B", 50);
        let v = tl.add_track(Kind::Video);
        tl.tracks[v].clips = alloc::vec![Clip::new(b, 0, 10, 10)];
        let mut st = EditorState::new(tl);
        let tl0 = st.timeline.clone();
        st.select(0, 0).unwrap();
        assert_eq!(st.verb("copy"), Some(Ok(())));
        assert_eq!(st.clipboard, alloc::vec![(0, Kind::Video, Clip::new(SourceId(0), 0, 10, 10))]);
        assert_eq!(st.clear_clipboard(), 1);
        assert!(st.clipboard.is_empty());
        assert_eq!(st.clear_clipboard(), 0);
        assert_eq!(st.verb("paste"), Some(Err(EditError::NoClip)), "as on a fresh document");
        assert_eq!((st.timeline == tl0, st.undo_depth(), st.selection), (true, 0, Some((0, 0))));
    }
}

// ---- STRIACLIPBOARDSWAP (LEDGER SR9549): the clipboard and its spare exchanged (named tail block) ----
// NLE-CLIPBOARD-KEEP. The clipboard holds one thing and a copy replaces it; SR9549's `clipboard_spare` is ONE slot beside
// it (the same type). The host face's `clipboard-swap` word exchanges the two through this ONE fn: no commit (both are
// outside the Timeline and outside undo), the timeline, the selection, the playhead and the undo stacks untouched. So a
// copy can be set aside, another made and pasted, and the first brought back. `clear_clipboard` leaves the spare alone.
impl EditorState {
    /// The clipboard and the spare exchanged; `(clipboard clips, spare clips)` after the swap.
    pub fn swap_clipboard(&mut self) -> (usize, usize) {
        core::mem::swap(&mut self.clipboard, &mut self.clipboard_spare);
        (self.clipboard.len(), self.clipboard_spare.len())
    }
}

#[cfg(test)]
mod striaclipboardswap_tests {
    use super::*;
    use crate::Kind;

    /// copy A, set it aside, copy B, swap back: A is on the clipboard and B on the spare; paste lays A; the clear drops
    /// only the clipboard and leaves the spare; undo restores the timeline and touches neither.
    #[test]
    fn striaclipboardswap_exchanges_and_clear_keeps_spare() {
        let mut tl = Timeline::new(25);
        let b = tl.add_source("B", 50);
        let v = tl.add_track(Kind::Video);
        let (ca, cb) = (Clip::new(b, 0, 10, 10), Clip::new(b, 20, 30, 30));
        tl.tracks[v].clips = alloc::vec![ca, cb];
        let mut st = EditorState::new(tl);
        let tl0 = st.timeline.clone();
        assert!(st.clipboard_spare.is_empty());
        st.select(0, 0).unwrap();
        assert_eq!(st.verb("copy"), Some(Ok(())));
        assert_eq!(st.swap_clipboard(), (0, 1));
        st.select(0, 1).unwrap();
        assert_eq!(st.verb("copy"), Some(Ok(())));
        assert_eq!(st.swap_clipboard(), (1, 1));
        assert_eq!((st.clipboard.clone(), st.clipboard_spare.clone()), (alloc::vec![(0, Kind::Video, ca)], alloc::vec![(0, Kind::Video, cb)]));
        assert_eq!((st.timeline == tl0, st.undo_depth()), (true, 0), "the swap is not an edit");
        st.seek(0);
        assert_eq!(st.verb("paste"), Some(Ok(())));
        assert_eq!((st.timeline.tracks[0].clips[0], st.undo_depth()), (Clip::new(b, 0, 10, 0), 1));
        assert_eq!(st.clear_clipboard(), 1);
        assert_eq!(st.clipboard_spare, alloc::vec![(0, Kind::Video, cb)], "the clear leaves the spare alone");
        assert_eq!(st.swap_clipboard(), (1, 0));
        assert!(st.undo());
        assert_eq!((st.timeline == tl0, st.clipboard.clone(), st.clipboard_spare.len()), (true, alloc::vec![(0, Kind::Video, cb)], 0));
    }
}

// ---- STRIACLIPBOARDSPAREINFO (LEDGER SR9567): the spare emptied (named tail block) ----
// NLE-CLIPBOARD-KEEP-INFO. The host face's `clipboard-clear spare` empties SR9549's spare through this ONE fn, the same
// take-and-count shape as `clear_clipboard`: no commit (the spare is outside the Timeline and outside undo), the clipboard,
// the timeline, the selection, the playhead and the undo stacks untouched.
impl EditorState {
    /// The spare emptied; the number of clips dropped (0 when it was already empty).
    pub fn clear_clipboard_spare(&mut self) -> usize {
        core::mem::take(&mut self.clipboard_spare).len()
    }
}

#[cfg(test)]
mod striaclipboardspareinfo_tests {
    use super::*;
    use crate::Kind;

    /// copy A, set it aside, copy B: clearing the spare drops A only (B stays on the clipboard), a second clear counts 0,
    /// and nothing is an edit.
    #[test]
    fn striaclipboardspareinfo_clear_spare_takes_only_the_spare() {
        let mut tl = Timeline::new(25);
        let b = tl.add_source("B", 50);
        let v = tl.add_track(Kind::Video);
        let (ca, cb) = (Clip::new(b, 0, 10, 10), Clip::new(b, 20, 30, 30));
        tl.tracks[v].clips = alloc::vec![ca, cb];
        let mut st = EditorState::new(tl);
        let tl0 = st.timeline.clone();
        assert_eq!(st.clear_clipboard_spare(), 0, "a fresh spare is empty");
        st.select(0, 0).unwrap();
        assert_eq!(st.verb("copy"), Some(Ok(())));
        assert_eq!(st.swap_clipboard(), (0, 1));
        st.select(0, 1).unwrap();
        assert_eq!(st.verb("copy"), Some(Ok(())));
        assert_eq!(st.clear_clipboard_spare(), 1);
        assert!(st.clipboard_spare.is_empty());
        assert_eq!(st.clipboard, alloc::vec![(0, Kind::Video, cb)], "the clipboard is left alone");
        assert_eq!(st.clear_clipboard_spare(), 0);
        assert_eq!((st.timeline == tl0, st.undo_depth()), (true, 0), "the clear is not an edit");
    }
}

// ---- STRIAPASTESPARE (LEDGER SR9588): the spare pasted through the one paste walk (named tail block) ----
// NLE-PASTE-SPARE. `paste-spare [insert|over]` lays SR9549's spare at the playhead exactly as `paste` / `paste-insert` /
// `paste-over` lay the clipboard, through THE one paste walk `paste_as` (not copied): the two slots are exchanged by
// THE one `swap_clipboard`, `paste_as` runs, and they are exchanged back whatever it returned (no `?` and no return
// between the swaps), so both slots end as they began and the edit is the paste's own ONE commit. An empty spare is
// `paste_as`'s NoClip (nothing written). The kernel Player never sends the word (no key maps to it) and never fills a
// spare, so there it would refuse NoClip and change nothing.

/// STRIAPASTESPARE: the `paste-spare` word's mode, THE one parser (the editor's verb and the host face both call it):
/// `None` when `v` is not `paste-spare`; `Ok(None)` bare, `Ok(Some(Insert))` for `insert`, `Ok(Some(Overwrite))` for
/// `over`, `Err(rest)` for any other argument (the whole rest, space-joined).
pub fn paste_spare_mode(v: &str) -> Option<Result<Option<crate::Mode>, alloc::string::String>> {
    let mut words = v.split_whitespace();
    if words.next() != Some("paste-spare") {
        return None;
    }
    let rest: Vec<&str> = words.collect();
    Some(match rest.as_slice() {
        [] => Ok(None),
        ["insert"] => Ok(Some(crate::Mode::Insert)),
        ["over"] => Ok(Some(crate::Mode::Overwrite)),
        ["insert", "sync"] => Ok(Some(crate::Mode::Insert)), // STRIAPASTEINSERTSYNC (SR9610): the sync form; `sync_arg` reads the flag (file tail)
        ["insert", "span"] | ["insert", "span", "sync"] => Ok(Some(crate::Mode::Insert)), // STRIAPASTEINSERTSPAN (SR9635): the span form; `span_arg` reads the flag (file tail)
        _ => Err(rest.join(" ")),
    })
}

impl EditorState {
    /// The spare laid at the playhead through [`EditorState::paste_as`] with `mode`; the clipboard and the spare are
    /// left as they were on Ok AND on Err (the swap-back is unconditional: skipping it would leave the two exchanged).
    pub fn paste_spare_how(&mut self, mode: Option<crate::Mode>, sync: bool, span: bool) -> Result<(), EditError> { // STRIAPASTEINSERTSPAN (SR9635): `paste_spare_with` is its no-span wrapper (file tail); STRIAPASTEINSERTSYNC (SR9610): `paste_spare` is its no-sync wrapper (file tail)
        self.swap_clipboard();
        let r = self.paste_how(mode, sync, span); // STRIAPASTEINSERTSPAN (SR9635): the span flag too; STRIAPASTEINSERTSYNC (SR9610): the sync flag rides THE one paste fn
        self.swap_clipboard();
        r
    }
    /// The `paste-spare [insert|over]` word of [`EditorState::verb`]; `None` for any other word or argument.
    fn paste_spare_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        match paste_spare_mode(v)? {
            Ok(m) => Some(self.paste_spare_how(m, sync_arg(v), span_arg(v))), // STRIAPASTEINSERTSPAN (SR9635): `paste-spare insert span [sync]`; STRIAPASTEINSERTSYNC (SR9610): `paste-spare insert sync` (file tail)
            Err(_) => None,
        }
    }
}

#[cfg(test)]
mod striapastespare_tests {
    use super::*;
    use crate::Kind;

    /// copy A, set it aside, copy B: `paste-spare` lays A at the playhead as ONE undo step and both slots stay; an
    /// overlapping `paste-spare` refuses Overlap with both slots kept; `insert` ripples, `over` carves; an empty spare
    /// refuses NoClip and changes nothing; any other argument is not an editor word.
    #[test]
    fn striapastespare_pastes_spare_keeps_slots() {
        let mut tl = Timeline::new(25);
        let b = tl.add_source("B", 50);
        let v = tl.add_track(Kind::Video);
        let (ca, cb) = (Clip::new(b, 0, 10, 10), Clip::new(b, 20, 30, 30));
        tl.tracks[v].clips = alloc::vec![ca, cb];
        let mut st = EditorState::new(tl);
        let tl0 = st.timeline.clone();
        st.seek(0);
        assert_eq!(st.verb("paste-spare"), Some(Err(EditError::NoClip)), "a fresh spare is empty");
        assert_eq!((st.timeline == tl0, st.undo_depth()), (true, 0));
        assert_eq!(paste_spare_mode("paste-spare x"), Some(Err(alloc::string::String::from("x"))));
        assert_eq!(st.verb("paste-spare x"), None);
        assert_eq!(paste_spare_mode("paste-spares"), None);
        st.select(0, 0).unwrap();
        assert_eq!(st.verb("copy"), Some(Ok(())));
        assert_eq!(st.swap_clipboard(), (0, 1));
        st.select(0, 1).unwrap();
        assert_eq!(st.verb("copy"), Some(Ok(())));
        let slots = (alloc::vec![(0, Kind::Video, cb)], alloc::vec![(0, Kind::Video, ca)]);
        st.seek(15);
        assert_eq!(st.verb("paste-spare"), Some(Err(EditError::Overlap)), "the plain form never overwrites");
        assert_eq!((st.clipboard.clone(), st.clipboard_spare.clone()), slots.clone(), "the swap-back ran on Err");
        assert_eq!((st.timeline == tl0, st.undo_depth()), (true, 0));
        st.seek(40);
        assert_eq!(st.verb("paste-spare"), Some(Ok(())));
        assert_eq!((st.timeline.tracks[0].clips.last().copied(), st.undo_depth()), (Some(Clip::new(b, 0, 10, 40)), 1));
        assert_eq!((st.clipboard.clone(), st.clipboard_spare.clone()), slots.clone(), "the swap-back ran on Ok");
        assert!(st.undo());
        assert_eq!(st.timeline, tl0);
        st.deselect();
        st.seek(0);
        assert_eq!(st.verb("paste-spare insert"), Some(Ok(())));
        assert_eq!((st.timeline.tracks[0].clips[0], st.timeline.tracks[0].clips[1].at), (Clip::new(b, 0, 10, 0), 20), "insert ripples");
        assert_eq!((st.clipboard.clone(), st.clipboard_spare.clone()), slots.clone());
        assert!(st.undo());
        st.deselect();
        st.seek(15);
        assert_eq!(st.verb("paste-spare over"), Some(Ok(())));
        assert_eq!(st.timeline.tracks[0].clips, alloc::vec![Clip::new(b, 0, 5, 10), Clip::new(b, 0, 10, 15), cb], "over carves");
        assert_eq!((st.clipboard.clone(), st.clipboard_spare.clone(), st.undo_depth()), (slots.0, slots.1, 1));
    }
}

// ---- STRIAPASTEINSERTSYNC (LEDGER SR9610): paste-insert sync and paste-spare insert sync (named tail block) ----
// NLE-PASTE-INSERT-SYNC. `paste-insert sync` is `paste-insert` whose model value is `Timeline::paste_insert_sync` (the
// one paste walk in Insert, then the same gap on every track not pasted onto), through THE one paste fn `paste_with`
// (anchor, ONE commit, set, playhead) with `sync` set; `paste-spare insert sync` carries the same flag through
// `paste_spare_with`. `paste_as` / `paste_spare` are the no-sync wrappers, so every caller and the plain words are
// unchanged. `paste-over sync` and `paste sync` are no editor word. The kernel Player sends no paste word.

impl EditorState {
    /// SR854 / SR896's paste: [`EditorState::paste_with`] without the sync gaps.
    pub fn paste_as(&mut self, mode: Option<crate::Mode>) -> Result<(), EditError> {
        self.paste_with(mode, false)
    }
    /// SR9588's paste-spare: [`EditorState::paste_spare_with`] without the sync gaps.
    pub fn paste_spare(&mut self, mode: Option<crate::Mode>) -> Result<(), EditError> {
        self.paste_spare_with(mode, false)
    }
    /// The `paste-insert sync` word of [`EditorState::verb`]; `None` for any other word.
    fn paste_sync_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let w: Vec<&str> = v.split_whitespace().collect();
        (w.as_slice() == ["paste-insert", "sync"]).then(|| self.paste_with(Some(crate::Mode::Insert), true))
    }
}

/// STRIAPASTEINSERTSYNC: whether a paste word's last argument is `sync` (`paste-spare insert sync`).
fn sync_arg(v: &str) -> bool {
    v.split_whitespace().skip(1).last() == Some("sync")
}

#[cfg(test)]
mod striapasteinsertsync_tests {
    use super::*;
    use crate::{Kind, SourceId};

    /// SR854's fixture: A 13..23 at 0, B 0..10 at 10, A 23..33 at 25 on V1 and on A1.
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

    /// B copied off V1 and laid at 12 with `paste-insert sync`: V1 exactly as `paste-insert`, and A1 (not pasted onto)
    /// split at 12 and pushed on by B's 10 ticks; one undo step; the set and the playhead as `paste-insert`.
    #[test]
    fn striapasteinsertsync_paste_insert_sync_ripples_every_track_one_undo() {
        let mut st = state();
        let tl0 = st.timeline.clone();
        let (a, b) = (SourceId(0), SourceId(1));
        st.select(0, 1).unwrap();
        st.verb("copy").unwrap().unwrap();
        st.seek(12);
        assert_eq!(st.verb("paste-insert sync"), Some(Ok(())));
        assert_eq!(st.timeline.tracks[0].clips, alloc::vec![Clip::new(a, 13, 23, 0), Clip::new(b, 0, 2, 10), Clip::new(b, 0, 10, 12), Clip::new(b, 2, 10, 22), Clip::new(a, 23, 33, 35)]);
        assert_eq!(st.timeline.tracks[1].clips, alloc::vec![Clip::new(a, 13, 23, 0), Clip::new(b, 0, 2, 10), Clip::new(b, 2, 10, 22), Clip::new(a, 23, 33, 35)], "the other track opens the same gap");
        assert_eq!((st.selection, st.set.clone(), st.playhead, st.undo_depth()), (Some((0, 2)), alloc::vec![(0, 2)], 22, 1));
        assert_eq!(st.verb("undo"), Some(Ok(())));
        assert_eq!(st.timeline, tl0, "one undo per paste-insert sync");
    }

    /// The spare laid with `paste-spare insert sync` opens the same gaps and keeps both slots; the plain words stay
    /// as they were and the sync form exists only for insert.
    #[test]
    fn striapasteinsertsync_spare_form_and_words() {
        let mut st = state();
        let (a, b) = (SourceId(0), SourceId(1));
        st.select(0, 1).unwrap();
        st.verb("copy").unwrap().unwrap();
        let _ = st.swap_clipboard();
        st.seek(12);
        assert_eq!(paste_spare_mode("paste-spare insert sync"), Some(Ok(Some(crate::Mode::Insert))));
        assert_eq!(st.verb("paste-spare insert sync"), Some(Ok(())));
        assert_eq!(st.timeline.tracks[1].clips, alloc::vec![Clip::new(a, 13, 23, 0), Clip::new(b, 0, 2, 10), Clip::new(b, 2, 10, 22), Clip::new(a, 23, 33, 35)]);
        assert_eq!((st.clipboard.len(), st.clipboard_spare.len(), st.undo_depth()), (0, 1, 1));
        assert!(st.undo());
        assert_eq!(st.verb("paste-spare insert"), Some(Ok(())));
        assert_eq!(st.timeline.tracks[1].clips.len(), 3, "the plain spare insert ripples only the pasted track");
        assert_eq!(st.verb("paste-over sync"), None);
        assert_eq!(st.verb("paste sync"), None);
        assert_eq!(paste_spare_mode("paste-spare over sync"), Some(Err(alloc::string::String::from("over sync"))));
        assert!(!sync_arg("paste-insert") && sync_arg("paste-insert sync") && !sync_arg("sync"));
    }
}

// ---- STRIAPASTEINSERTSPAN (LEDGER SR9635): paste-insert span and paste-spare insert span (named tail block) ----
// NLE-PASTE-INSERT-SPAN. `paste-insert span [sync]` is `paste-insert` whose model value is `Timeline::paste_insert_span`
// (ONE gap of the set's span at the paste's tick, the items laid into it, the set's holes kept; `sync` opens the same
// gap on every track), through THE one paste fn `paste_how` (anchor, ONE commit, set, playhead) with `span` set;
// `paste-spare insert span [sync]` carries the same flag through `paste_spare_how`. `paste_with` / `paste_spare_with`
// are the no-span wrappers, so every caller and every other word is unchanged. `sync span` is no word. The kernel
// Player sends no paste word.

impl EditorState {
    /// SR9610's paste: [`EditorState::paste_how`] without the span gap.
    pub fn paste_with(&mut self, mode: Option<crate::Mode>, sync: bool) -> Result<(), EditError> {
        self.paste_how(mode, sync, false)
    }
    /// SR9610's paste-spare: [`EditorState::paste_spare_how`] without the span gap.
    pub fn paste_spare_with(&mut self, mode: Option<crate::Mode>, sync: bool) -> Result<(), EditError> {
        self.paste_spare_how(mode, sync, false)
    }
    /// The `paste-insert span [sync]` word of [`EditorState::verb`]; `None` for any other word.
    fn paste_span_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let w: Vec<&str> = v.split_whitespace().collect();
        match w.as_slice() {
            ["paste-insert", "span"] => Some(self.paste_how(Some(crate::Mode::Insert), false, true)),
            ["paste-insert", "span", "sync"] => Some(self.paste_how(Some(crate::Mode::Insert), true, true)),
            _ => None,
        }
    }
}

/// STRIAPASTEINSERTSPAN: whether an argument after a paste word is `span` (`paste-spare insert span`).
fn span_arg(v: &str) -> bool {
    v.split_whitespace().skip(1).any(|w| w == "span")
}

#[cfg(test)]
mod striapasteinsertspan_tests {
    use super::*;
    use crate::{Kind, SourceId};

    /// SR854's fixture: A 13..23 at 0, B 0..10 at 10, A 23..33 at 25 on V1 and on A1.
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

    /// B and the last A (a 5-tick hole between them) copied off V1 and laid at 12: plain `paste-insert` fills the hole
    /// with B's rippled 2..7; `paste-insert span` opens ONE 25-tick gap at 12 and keeps the hole; `span sync` opens it
    /// on A1 too; one undo step each; the set and the playhead as `paste-insert`.
    #[test]
    fn striapasteinsertspan_one_gap_keeps_the_hole_one_undo() {
        let mut st = state();
        let tl0 = st.timeline.clone();
        let (a, b) = (SourceId(0), SourceId(1));
        st.select(0, 1).unwrap();
        st.select_add(0, 2).unwrap();
        st.verb("copy").unwrap().unwrap();
        st.seek(12);
        assert_eq!(st.verb("paste-insert"), Some(Ok(())));
        assert_eq!(st.timeline.tracks[0].clips[3], Clip::new(b, 2, 7, 22), "the plain form fills the hole");
        assert!(st.undo());
        st.seek(12);
        assert_eq!(st.verb("paste-insert span"), Some(Ok(())));
        assert_eq!(st.timeline.tracks[0].clips, alloc::vec![Clip::new(a, 13, 23, 0), Clip::new(b, 0, 2, 10), Clip::new(b, 0, 10, 12), Clip::new(a, 23, 33, 27), Clip::new(b, 2, 10, 37), Clip::new(a, 23, 33, 50)]);
        assert_eq!(st.timeline.tracks[1], tl0.tracks[1], "the plain span form ripples only the pasted track");
        assert_eq!((st.selection, st.set.clone(), st.playhead, st.undo_depth()), (Some((0, 2)), alloc::vec![(0, 2), (0, 3)], 37, 1));
        assert_eq!(st.verb("undo"), Some(Ok(())));
        assert_eq!(st.timeline, tl0, "one undo per paste-insert span");
        st.seek(12);
        assert_eq!(st.verb("paste-insert span sync"), Some(Ok(())));
        assert_eq!(st.timeline.tracks[1].clips, alloc::vec![Clip::new(a, 13, 23, 0), Clip::new(b, 0, 2, 10), Clip::new(b, 2, 10, 37), Clip::new(a, 23, 33, 50)], "sync opens the same span gap");
        assert_eq!(st.undo_depth(), 1);
    }

    /// The spare laid with `paste-spare insert span [sync]` keeps the hole and both slots; `sync span` is no word.
    #[test]
    fn striapasteinsertspan_spare_form_and_words() {
        let mut st = state();
        let (a, b) = (SourceId(0), SourceId(1));
        st.select(0, 1).unwrap();
        st.select_add(0, 2).unwrap();
        st.verb("copy").unwrap().unwrap();
        let _ = st.swap_clipboard();
        st.seek(12);
        assert_eq!(paste_spare_mode("paste-spare insert span"), Some(Ok(Some(crate::Mode::Insert))));
        assert_eq!(paste_spare_mode("paste-spare insert span sync"), Some(Ok(Some(crate::Mode::Insert))));
        assert_eq!(st.verb("paste-spare insert span"), Some(Ok(())));
        assert_eq!(st.timeline.tracks[0].clips[3], Clip::new(a, 23, 33, 27));
        assert_eq!(st.timeline.tracks[1].clips.len(), 3);
        assert_eq!((st.clipboard.len(), st.clipboard_spare.len(), st.undo_depth()), (0, 2, 1));
        assert!(st.undo());
        st.seek(12);
        assert_eq!(st.verb("paste-spare insert span sync"), Some(Ok(())));
        assert_eq!(st.timeline.tracks[1].clips[2], Clip::new(b, 2, 10, 37));
        assert_eq!(st.verb("paste-insert sync span"), None);
        assert_eq!(paste_spare_mode("paste-spare over span"), Some(Err(alloc::string::String::from("over span"))));
        assert!(!span_arg("paste-insert") && span_arg("paste-insert span sync") && !span_arg("span"));
        assert!(!sync_arg("paste-spare insert span"));
    }
}
