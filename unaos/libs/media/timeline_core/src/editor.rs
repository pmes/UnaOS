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
use alloc::{format, string::{String, ToString}};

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
    pub squeeze: u32, // STRIAZOOMFITTHREE (SR9040): ticks per `zoom` px, 1 except below ZOOM_MIN (file tail)
    undo: Vec<Timeline>,
    redo: Vec<Timeline>, hist: UndoNames, // STRIAUNDOHISTORY (SR876): each undo / redo entry's word, moved with the stacks (file tail)
    /// NLE3d (SR302): the selected transition, `(track, index into tracks[track].transitions)`; the face's widget.
    pub transition: Option<(usize, usize)>, edits: u64, // STRIACLIPOFFKERNEL (SR9245): the settled edits (file tail `edits`)
    pub clipboard: Vec<(usize, crate::Kind, Clip)>, clip_from: Vec<(usize, Option<usize>)>, // STRIACOPYPASTE (SR854): the copied clips as (track, its kind, clip), replaced whole by `copy` / `cut` (file tail); STRIACLIPBOARDSTALETRACK (SR9831): `clip_from` each entry's (recorded track, that track now) (file tail)
    clip_joins: Vec<(usize, usize, Option<Transition>, Option<crate::AudioXfade>)>, // STRIACOPYPASTETRANS (SR10147): the joins between copied neighbours as (outgoing entry, incoming entry, the cut's transition, its explicit audio crossfade), recorded by `copy`, cleared by `clip_from_reset`, laid by `paste_as` (file tail)
    commits: usize, // STRIAAUTOSAVECAP (SR913): every timeline change (commit, undo, redo), monotonic past UNDO_MAX; read by `commits()` (file tail)
    track_maps: (Vec<Option<TrackMap>>, Vec<Option<TrackMap>>), // STRIATRACKSMORE (SR955): the undo / redo entries' track maps, in lock-step with `undo` / `redo` (file tail)
    pub target: Option<usize>, // STRIAINSERTMARKSKEYSNEXT (SR985): the insert words' target track, session state like `selection` (file tail)
    pub source: Option<SourceMon>, // STRIASOURCEVIEWER (SR9045): the loaded source monitor, session state (file tail)
    snapshots: Vec<(alloc::string::String, Timeline)>, // STRIASNAPSHOT (SR9239): the named versions kept this session, oldest first (file tail)
    pub attrs: Option<crate::ClipAttrs>, pub magnets: Vec<(usize, usize, i64)>, acted: Option<Acted>, // STRIANOSEL (SR1338): what the last nothing-selected word acted on (file tail `Acted`); STRIASNAPMAGNETAUDIO (SR9989): `magnets` is session data, never in undo, never dirty: each audio onset as (track, clip index, timeline tick), set by a snapping press (view.rs `magnets_of`), read by `view::snap_targets`; STRIAATTRSCLIP (SR9358): the attrs clipboard slot (`attrs-copy` / `attrs-paste`); not the document: no undo step, not dirty
}

impl EditorState {
    pub fn new(timeline: Timeline) -> EditorState {
        EditorState { timeline, selection: None, set: Vec::new(), playhead: 0, zoom: ZOOM_DEFAULT, squeeze: 1, undo: Vec::new(), redo: Vec::new(), transition: None, clipboard: Vec::new(), hist: UndoNames::default(), commits: 0, track_maps: (Vec::new(), Vec::new()), target: None, source: None, snapshots: Vec::new(), edits: 0, attrs: None, magnets: Vec::new(), clip_from: Vec::new(), clip_joins: Vec::new(), acted: None } // STRIASOURCEVIEWER (SR9045): no source loaded; STRIASNAPMAGNETAUDIO (SR9989): no onsets; STRIACLIPBOARDSTALETRACK (SR9831): no clipboard tracks followed; STRIACOPYPASTETRANS (SR10147): no joins recorded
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
    /// STRIAWORDROAD C (LEDGER SR1347): every clip of the selection's set, in set order (an index no longer in the timeline
    /// is skipped). Both faces read it (the host face's gain / fade line names the set; it composed this itself before).
    pub fn set_clips(&self) -> Vec<Clip> {
        self.set.iter().filter_map(|&(t, i)| self.timeline.tracks.get(t).and_then(|tr| tr.clips.get(i)).copied()).collect()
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
        self.commit(tl)?;
        self.select_at(track, self.playhead).unwrap_or_else(|_| self.deselect());
        Ok(())
    }
    /// Move the selected clip's in (`Timeline::trim_in`) or out (`Timeline::trim_out`) point by `delta` source ticks.
    pub fn trim(&mut self, edge: Edge, delta: i64) -> Result<(), EditError> {
        let (track, idx) = self.selection.ok_or(EditError::NoClip)?; let (edge, delta) = timeline_edge(self.selected(), edge, delta); // STRIAREVERSEEDIT (SR9094): on a reversed clip the edge names the TIMELINE edge (file tail; SR9067's refusal lifted)
        let c = self.selected().ok_or(EditError::NoClip)?;
        let tl = match edge {
            Edge::In => self.timeline.trim_in(track, idx, c.src_in + delta)?,
            Edge::Out => self.timeline.trim_out(track, idx, c.src_out + delta)?,
        };
        let tl = tl.linked(track, idx, |t, k, i, m| {
            let (edge, delta) = link_rate_edge(&c, t, track, idx, &m, edge, delta)?; // STRIALINKRATE (SR9866): a mate of another rate or direction moves by the primary's timeline ticks (file tail)
            match edge { Edge::In => t.trim_in(k, i, m.src_in + delta), Edge::Out => t.trim_out(k, i, m.src_out + delta) } })?; self.commit(tl)?; // STRIALINKTRIM (SR910): every link mate trims by the same source delta, all-or-nothing (lib.rs tail)
        Ok(())
    }
    /// Move the selected clip to `to_at` on `to_track` (`Timeline::move_clip`); the selection follows the clip.
    /// (NLE2B SR208's op, carried with the move.)
    pub fn move_selected(&mut self, to_track: usize, to_at: i64) -> Result<(), EditError> {
        let (track, idx) = self.selection.ok_or(EditError::NoClip)?;
        let tl = self.timeline.move_clip(track, idx, to_track, to_at)?;
        self.commit(tl)?;
        self.select_at(to_track, to_at).unwrap_or_else(|_| self.deselect());
        Ok(())
    }
    /// Remove the selected clips and close the holes (NLE2c: `Timeline::ripple_delete_many` over the set, ONE edit; a set
    /// of one is `Timeline::ripple_delete`).
    pub fn ripple_delete(&mut self) -> Result<(), EditError> {
        self.selection.ok_or(EditError::NoClip)?;
        let groups = self.set_groups(); // STRIALINKLONEMATE (SR10179): the link groups the set's clips hold (file tail)
        let tl = self.timeline.ripple_delete_many(&self.set)?;
        let tl = tl.unlink_lone(&groups)?; // STRIALINKLONEMATE (SR10179): a mate left alone in its group unlinked (lib.rs SR10138 tail)
        self.commit(tl)?;
        self.deselect();
        Ok(())
    }
    /// Step back one edit; false when there is none.
    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo.pop() else { return false };
        let cur = core::mem::replace(&mut self.timeline, prev); self.carry_source_marks(&cur); // STRIASOURCEMARKSDOC (SR9180): a source mark is no undo step (file tail)
        self.redo.push(cur); self.hist.undone(); self.commits = self.commits.wrapping_add(1); self.map_step(true); // STRIATRACKSMORE (SR955): the entry's track map, inverted, before settle (file tail)
        self.settle();
        true
    }
    /// Re-apply the last undone edit; false when there is none.
    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo.pop() else { return false };
        let cur = core::mem::replace(&mut self.timeline, next); self.carry_source_marks(&cur); // STRIASOURCEMARKSDOC (SR9180): a source mark is no undo step (file tail)
        self.undo.push(cur); self.hist.redone(); self.commits = self.commits.wrapping_add(1); self.map_step(false); // STRIATRACKSMORE (SR955): the entry's track map, forward, before settle (file tail)
        self.settle();
        true
    }
    /// Double (`step > 0`) or halve (`step < 0`) the zoom, `|step|` times, within `ZOOM_MIN..=ZOOM_MAX`.
    pub fn zoom_by(&mut self, step: i32) {
        if self.squeeze_by(step) { return; } let mut z = self.zoom; // STRIAZOOMFITTHREE (SR9040): below the floor the squeeze steps (file tail)
        for _ in 0..step.unsigned_abs().min(8) {
            z = if step > 0 { z.saturating_mul(2) } else { z / 2 };
        }
        self.zoom = z.clamp(ZOOM_MIN, ZOOM_MAX);
    }
    /// THE one edit path: the op's value replaces the timeline, the old one goes on the undo stack.
    #[must_use] fn commit(&mut self, tl: Timeline) -> Result<(), EditError> { // STRIATRACKLOCK (SR9200): a Result, refused by the lock guard (EVERY sibling `self.commit(tl);` BECOMES `self.commit(tl)?;`)
        self.commit_mapped(tl, None) // STRIALOCKGUARDINDEX (SR9835): the body, with the identity track map (file tail)
    }
    /// Keep the selection and the playhead valid for the current timeline.
    fn settle(&mut self) { self.edits = self.edits.wrapping_add(1); // STRIACLIPOFFKERNEL (SR9245): every undo-road change settles here (file tail `edits`)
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
        let groups = self.set_groups(); // STRIALINKLONEMATE (SR10179): the link groups the set's clips hold (file tail)
        let tl = self.timeline.lift_many(&self.set)?;
        let tl = tl.unlink_lone(&groups)?; // STRIALINKLONEMATE (SR10179): a mate left alone in its group unlinked (lib.rs SR10138 tail)
        self.commit(tl)?;
        self.deselect();
        Ok(())
    }
    /// Move every selected clip by `delta` ticks on its own track (`Timeline::move_riding`, ONE edit; refused whole if any
    /// would overlap). The set and the primary follow their clips.
    pub fn move_set(&mut self, delta: i64) -> Result<(), EditError> {
        let primary = self.selection.ok_or(EditError::NoClip)?;
        let tl = self.timeline.move_riding(&self.set, delta)?; // STRIAMOVESETCARRY (SR9301): every set rides the joins between its own clips
        self.commit_moved(primary, tl, |st, (t, i)| (t, st.timeline.tracks[t].clips[i].at + delta))?; // STRIAMOVERESELECTONE (SR9819): the one rebuild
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
        self.commit(tl)?;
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
        self.commit(tl)?;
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
    fn verb_unnamed(&mut self, v: &str) -> Option<Result<(), EditError>> {
        if let Some(r) = self.speed_title_verb(v) { return Some(r); } // STRIAHOSTROADS E (SR1354): `speed`, bare `rspeed`, `title`, first as the host face's arms were (file tail)
        if let Some(r) = self.select_here_kind_alone_verb(v) { return Some(r); } if let Some(r) = self.title_step_verb(v) { return Some(r); } if let Some(r) = self.title_style_verb(v) { return Some(r); } if let Some(r) = self.retitle_verb(v) { return Some(r); } if let Some(r) = self.freeze_verb(v) { return Some(r); } if let Some(r) = self.crop_face_verb(v) { return Some(r); } if let Some(r) = self.extend_verb(v) { return Some(r); } if let Some(r) = self.top_tail_verb(v) { return Some(r); } if let Some(r) = self.marks_edit_verb(v) { return Some(r); } if let Some(r) = self.attrs_clip_verb(v) { return Some(r); } if let Some(r) = self.reset_attrs_verb(v) { return Some(r); } if let Some(r) = self.match_attrs_verb(v) { return Some(r); } let ph = self.playhead; if let Some(r) = self.select_kind_verb(v) { return Some(r); } if let Some(r) = self.select_here_kind_verb(v) { return Some(r); } if let Some(r) = self.select_here_verb(v) { return Some(r); } if let Some(r) = self.clips_to_verb(v) { return Some(r); } if let Some(r) = self.goto_redo_verb(v) { return Some(r); } if let Some(r) = self.move_tracks_verb(v) { return Some(r); } if let Some(r) = self.transition_edge_verb(v) { return Some(r); } if let Some(r) = self.duration_step_verb(v) { return Some(r); } if let Some(r) = self.replace_linked_verb(v) { return Some(r); } if let Some(r) = self.replace_verb(v) { return Some(r); } if let Some(r) = self.match_verb(v) { return Some(r); } if let Some(r) = self.clip_off_verb(v) { return Some(r); } if let Some(r) = self.reverse_verb(v) { return Some(r); } if let Some(r) = self.swap_verb(v) { return Some(r); } if let Some(r) = self.razor_verb(v) { return Some(r); } if let Some(r) = self.track_lock_verb(v) { return Some(r); } if let Some(r) = self.label_verb(v) { return Some(r); } if let Some(r) = self.select_fwd_verb(v) { return Some(r); } if let Some(r) = self.transition_all_verb(v) { return Some(r); } if let Some(r) = self.clip_name_verb(v) { return Some(r); } if let Some(r) = self.snapshot_verb(v) { return Some(r); } if v == "crop-marks" { return Some(self.crop_to_marks()); } if v == "trim-marks" { return Some(self.trim_to_marks()); } if let Some(r) = self.split_count_verb(v) { return Some(r); } if let Some(r) = self.split_every_verb(v) { return Some(r); } if v == "through" { self.select_through(); return Some(Ok(())); } if v == "heal" { return Some(self.heal_selected()); } if let Some(r) = self.mark_span_verb(v) { return Some(r); } if let Some(r) = self.goto_sel_verb(v) { return Some(r); } if let Some(r) = self.move_here_verb(v) { return Some(r); } if let Some(r) = self.duration_verb(v) { return Some(r); } if let Some(r) = self.gap_word_verb(v) { return Some(r); } if let Some(r) = self.transition_seek_verb(v) { return Some(r); } if let Some(r) = self.short_verb(v) { return Some(r); } if let Some(r) = self.align_verb(v) { return Some(r); } if let Some(r) = self.goto_edit_verb(v) { return Some(r); } if let Some(r) = self.marks_step_verb(v) { return Some(r); } if let Some(r) = self.center_verb(v) { return Some(r); } if let Some(r) = self.undo_all_verb(v) { return Some(r); } if let Some(r) = self.track_dup_verb(v) { return Some(r); } if let Some(r) = self.track_clear_verb(v) { return Some(r); } if let Some(r) = self.purge_verb(v) { return Some(r); } if let Some(r) = self.fill_gap_verb(v) { return Some(r); } if let Some(r) = self.opacity_key_verb(v) { return Some(r); } if let Some(r) = self.crop_verb(v) { return Some(r); } if let Some(r) = self.opacity_verb(v) { return Some(r); } if let Some(r) = self.xform_verb(v) { return Some(r); } if let Some(r) = self.link_verb(v) { return Some(r); } if let Some(r) = self.grade_step_verb(v) { return Some(r); } if let Some(r) = self.grade_verb(v) { return Some(r); } if let Some(r) = self.alone_verb(v) { return Some(r); } if let Some(r) = self.target_verb(v) { return Some(r); } if let Some(r) = self.source_verb(v) { return Some(r); } if let Some(r) = self.env_curve_verb(v) { return Some(r); } if let Some(r) = self.env_verb(v) { return Some(r); } if let Some(r) = self.point_nav_verb(v) { return Some(r); } if let Some(r) = self.select_linked_verb(v) { return Some(r); } if let Some(r) = self.mark_markers_verb(v) { return Some(r); } if let Some(r) = self.size_verb(v) { return Some(r); } if let Some(r) = self.look_verb(v) { return Some(r); } if let Some(r) = self.gain_verb(v) { return Some(r); } if let Some(r) = self.track_verb(v) { return Some(r); } if let Some(r) = self.marker_verb(v) { return Some(r); } if let Some(r) = self.roll_verb(v) { return Some(r); } if let Some(r) = self.insert_verb(v) { return Some(r); } if let Some(r) = self.transition_dur_verb(v) { return Some(r); } if let Some(r) = self.xfade_verb(v) { return Some(r); } if let Some(r) = self.clipboard_verb(v) { return Some(r); } if let Some(r) = self.gap_verb(v) { return Some(r); } if let Some(r) = self.tracks_verb(v) { return Some(r); } if let Some(r) = self.track_ch_verb(v) { return Some(r); } if let Some(r) = self.track_gain_ch_verb(v) { return Some(r); } if let Some(r) = self.track_gain_verb(v) { return Some(r); } if let Some(r) = self.pan_verb(v) { return Some(r); } if let Some(r) = self.track_order_verb(v) { return Some(r); } if let Some(r) = self.paste_mode_verb(v) { return Some(r); } if let Some(r) = self.jump_verb(v) { return Some(r); } if let Some(r) = self.track_gain_step_verb(v) { return Some(r); } if let Some(r) = self.xfade_cycle_verb(v) { return Some(r); } if let Some(r) = self.rspeed_verb(v) { return Some(r); } if let Some(r) = self.rtrim_all_verb(v) { return Some(r); } if let Some(w) = slipslide_word(v) { return if slipslide_words(&w).is_some() { Some(self.slipslide_verb(&w)) } else { self.verb_unnamed(&w) }; } if let Some(r) = self.marker_style_verb(v) { return Some(r); } if let Some(r) = self.marker_marks_verb(v) { return Some(r); } if let Some(r) = self.pankey_verb(v) { return Some(r); } if let Some(r) = self.transition_step_verb(v) { return Some(r); } if let Some(r) = self.reverse_order_verb(v) { return Some(r); } if let Some(r) = self.dup_verb(v) { return Some(r); } if let Some(r) = self.copy_here_verb(v) { return Some(r); } if let Some(r) = self.marker_step_verb(v) { return Some(r); } if let Some(r) = self.copy_here_track_verb(v) { return Some(r); } if let Some(r) = self.marker_clips_verb(v) { return Some(r); } if let Some(r) = self.marker_selection_verb(v) { return Some(r); } if let Some(r) = self.marker_at_marks_verb(v) { return Some(r); } if let Some(r) = self.marker_clear_marks_verb(v) { return Some(r); } if let Some(r) = self.marker_every_verb(v) { return Some(r); } if let Some(r) = self.marker_keep_marks_verb(v) { return Some(r); } if let Some(r) = self.marker_snap_verb(v) { return Some(r); } if let Some(r) = self.marker_renumber_verb(v) { return Some(r); } if let Some(r) = self.playhead_snap_verb(v) { return Some(r); } if let Some(r) = self.marker_trim_marks_verb(v) { return Some(r); } // STRIACLIPGAINFACE (SR838): the gain / fade words (file tail); STRIATRANSITIONLENGTH (SR870): `dur <n>` (file tail); STRIAOPACITY (SR868): `opacity <pct>` (file tail); STRIACLIPLINK (SR863): `link` / `unlink` (file tail); STRIAGRADEFACE (SR899): the six grade step words (file tail); STRIACOLORLIFT (SR869): `color` (file tail); STRIAPAN (SR861): `pan <x>` (file tail); STRIATRACKREORDER (SR877): `track-up` / `track-down` (file tail); STRIAPOSITIONSCALE (SR879): `pip` / `scale` (file tail); NLETRANSITIONFACE (SR691): `kind` / `ease` (file tail); NLESIZEPOLICYUI (SR402): the `size` words (file tail); STRIATRACKMUTESOLO (SR837): `mute` / `solo` (file tail); STRIAROLLEDIT (SR851): the `roll` words (file tail); STRIAINSERTOVERWRITE (SR852): insert / overwrite (file tail); STRIACOPYPASTE (SR854): copy / cut / paste (file tail); STRIAGAPCLOSE (SR857): `close-gaps` / `gap <n>` (file tail); STRIATRACKADDREMOVE (SR856): `track+` / `track-` (file tail); STRIATRACKGAIN (SR864): `track-gain` (file tail); STRIAPASTEINSERT (SR896): paste-insert / paste-over (file tail); STRIAFREEZEFRAME (SR880): `freeze` (file tail); STRIATRACKGAINSTEP (SR901): `track-gain-` / `track-gain+` (file tail); STRIACLIPSPEEDMORE (SR951): `rspeed <q>` (file tail); STRIARIPPLEMORE (SR953): `rtrim-all` (file tail); STRIAFREEZEMORE (SR970): `retitle` (file tail); STRIACLIPLINK (SR863): `link` / `unlink` (file tail); STRIALINKMORE (SR967): `alone` (file tail); NLETRANSITIONFACE (SR691): `kind` / `ease` (file tail); NLESIZEPOLICYUI (SR402): the `size` words (file tail); STRIATRACKGAINKEYSNEXT (SR983): `mute <ch>` / `solo <ch>` (file tail); STRIAINSERTMARKSKEYSNEXT (SR985): `target` (file tail); STRIAKSLIP (SR9002): the faces' slip / slide step words `slip-` .. `slide+10` (file tail); STRIAMARKERJUMPKEYSNEXT (SR984): `marker colour` / `marker range` (file tail); STRIATRACKGAINTHREE (SR9024): `track-gain <ch> [<dB>]` / `track-gain- <ch>` / `track-gain+ <ch>` (file tail); STRIAFREEZETHREE (SR9029): `title-style` (file tail); STRIAMARKERRANGES (SR9052): `marker marks` (file tail); STRIAOPACITYKEYS (SR9048): `opacity-key` / `opacity-unkey` (file tail); STRIASOURCEVIEWER (SR9045): the source monitor's words (file tail); STRIAPANAUTOMATION (SR9050): `pan-key [<x>]` / `pan-unkey` (file tail); STRIAGAINENVELOPE (SR9047): the `env` words (file tail); STRIATITLESTYLEFACE (SR9077): the title step words (file tail); STRIASPEEDREVERSE (SR9067): `reverse` (file tail); STRIAGAINENVCURVE (SR9083): `env-curve` (file tail); STRIAPANSEEKPT (SR9131): `pan prev|next` / `point prev|next` (file tail); STRIACLIPDISABLE (SR9199): `clip-off` (file tail); STRIACLIPSWAP (SR9204): `swap-prev` / `swap-next` (file tail); STRIARAZORALL (SR9205): `split-all` / `split-sel` (file tail); STRIAMATCHFRAME (SR9201): match (file tail); STRIATRACKLOCK (SR9200): `track-lock [<label>]` (file tail); STRIACLIPLABEL (SR9203): `label` / `select-label` (file tail); STRIACLIPDUP (SR9202): dup / dup-ripple (file tail); STRIASELECTFWD (SR9216): `select-fwd` / `select-back` / `select-track` (file tail); STRIATOPTAIL (SR9213): `top` / `tail` / `top-ripple` / `tail-ripple` (file tail); STRIATRANSITIONALL (SR9217): `transition-all` / `transition-none` (file tail); STRIATOPTAILKEYS (SR9232): `extend-in` / `extend-out` (file tail); STRIACLIPNAME (SR9221): `clip-name [<text>]` (file tail); STRIASNAPSHOT (SR9239): `snapshot <name>` / `snapshot-restore <name>` / `snapshots` (file tail); STRIATRIMMARKS (SR9256): `trim-marks` (file tail); STRIAREVERSEORDER (SR9260): `reverse-order` (file tail); STRIASPLITEVERY (SR9259): `split-every <ticks|HH:MM:SS:FF>` (file tail); STRIAEXTRACTMARKS (SR9263): `lift-marks` / `extract-marks` (file tail); STRIACLIPHEAL (SR9261): `heal` (file tail); STRIACLIPREPLACE (SR9257): `replace` (file tail); STRIASPLITCOUNT (SR9277): `split-count <n>` (file tail); STRIAMARKSELECTION (SR9272): `mark-selection` / `mark-clip` (file tail); STRIACROPMARKS (SR9275): `crop-marks` (file tail); STRIACLIPHEALMORE (SR9281): `through` selects every clip on a through edit (file tail); STRIAGOTOSELECTION (SR9288): goto-sel (file tail); STRIAMOVETOPLAYHEAD (SR9287): `move-here` / `move-here end` (file tail); STRIACLIPDURATION (SR9286): `duration <n> [ripple]` (file tail); STRIAGAPWORDS (SR9289): `gap-select` / `gap-close` / `gap-next` / `gap-prev` (file tail); STRIAREPLACELINKED (SR9298): `replace all` (file tail); STRIASELECTSHORT (SR9296): `select-short` / `select-gaps-short` (file tail); STRIAMATCHATTRS (SR9295): `match-attrs [gain|fades|opacity]` (file tail); STRIADURATIONFACE (SR9302): `duration-` / `duration+` (file tail); //; STRIAALIGNCLIPS (SR9306): `align-start` / `align-end` (file tail); STRIAGOTOEDIT (SR9305): goto-edit (file tail); STRIAMARKSNUDGE (SR9312): `in-` / `in+` / `out-` / `out+` / `marks-here` (file tail); STRIAMOVETRACKS (SR9317): `clips-up` / `clips-down` (file tail); STRIAPASTEHERE (SR9318): copy-here / copy-here insert (file tail); STRIAGOTOREDO (SR9326): goto-redo (file tail); STRIACLIPCENTER (SR9323): `clip-center` (file tail); STRIAUNDOALL (SR9330): `undo-all` / `redo-all` walk the stack through the undo / redo arms (file tail); STRIATRACKDUP (SR9320): `track-dup` (file tail); STRIATRACKCLEAR (SR9321): `track-clear [<row>]` (file tail); STRIAMARKERSTEP (SR9343): `marker-left` / `marker-right` (file tail); STRIACLIPLINK (SR863): `link` / `unlink` (file tail); STRIALINKMORE (SR967): `alone` (file tail); STRIALINKSELECT (SR9355): `select-linked` (file tail); NLETRANSITIONFACE (SR691): `kind` / `ease` (file tail); NLESIZEPOLICYUI (SR402): the `size` words (file tail); STRIACOPYHERETRACK (SR9340): copy-here track [<label>] [insert] (file tail); STRIAMARKBETWEENMARKERS (SR9376): `mark-markers` (file tail); STRIACLIPSTOTRACK (SR9381): `clips-to <label>` (file tail); STRIAMARKERCLIPS (SR9396): `marker-clips` (file tail); STRIAMARKERSELECTION (SR9418): `marker-selection` (file tail); STRIAMARKERMARKS (SR9458): `marker-at-marks` (file tail); STRIAMARKERCLEARMARKS (SR9457): `marker-clear-marks` (file tail); STRIASELECTHERE (SR9461): `select-here` (file tail); STRIAMARKEREVERY (SR9459): `marker-every <seconds>` (file tail); STRIAMARKERKEEPMARKS (SR9479): `marker-keep-marks` (file tail); STRIAMARKERSNAP (SR9477): `marker-snap` (file tail); STRIASELECTHEREKIND (SR9496): `select-here video|audio` (file tail); STRIAMARKERRENUMBER (SR9494): `marker-renumber` (file tail); STRIAPLAYHEADSNAP (SR9500): `playhead-snap` (file tail); STRIAMARKERTRIMMARKS (SR9512): `marker-trim-marks` (file tail); STRIASELECTKIND (SR9505): `select-video` / `select-audio` (file tail)
        if let Some(r) = self.pitch_verb(v) { return Some(r); } // STRIASPEEDPITCHPRESERVE (SR9921): `pitch` (file tail)
        Some(match v {
            "prev" => {
                self.nudge(-1);
                Ok(())
            }
            "next" => {
                self.nudge(1);
                Ok(())
            }
            _ if step_words(v).is_some() => {
                self.nudge(step_words(v).unwrap_or(0)); // STRIAKEYRULINGS (SR1305, R134): `prev <n>` / `next <n>` step the playhead n frames (file tail)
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
                self.zoom = ZOOM_DEFAULT; self.squeeze = 1; // STRIAZOOMFITTHREE (SR9040): the default has no squeeze
                Ok(())
            }
            "[" => self.key_trim(Edge::In, -1), // STRIACLIPSPEEDTHREE (SR9031): one timeline tick on a fast clip (file tail)
            "]" => self.key_trim(Edge::In, 1), // STRIACLIPSPEEDTHREE (SR9031): one timeline tick on a fast clip (file tail)
            "{" => self.key_trim(Edge::Out, -1), // STRIACLIPSPEEDTHREE (SR9031): one timeline tick on a fast clip (file tail)
            "}" => self.key_trim(Edge::Out, 1), // STRIACLIPSPEEDTHREE (SR9031): one timeline tick on a fast clip (file tail)
            "lift" => self.lift_selected(),
            "mark-in" => match self.selected() {
                Some(c) => self.trim(Edge::In, edge_delta(&c, Edge::In, ph)), // STRIACLIPSPEED (SR829): the playhead's source tick (1x: ph - at); STRIAREVERSEEDIT (SR9094): either direction (file tail)
                None => Err(EditError::NoClip),
            },
            "mark-out" => match self.selected() {
                Some(c) => self.trim(Edge::Out, edge_delta(&c, Edge::Out, ph)), // STRIACLIPSPEED (SR829): the playhead's source tick (1x: ph - end); STRIAREVERSEEDIT (SR9094): either direction (file tail)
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
            _ if nudge_words(v).is_some() => self.move_set(nudge_words(v).unwrap_or(0)), // STRIANUDGE (SR855): `nudge <d>` moves the set d ticks (file tail)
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
        self.commit(tl)?;
        Ok(())
    }
    /// The selected clip's reel steps to its next size policy (Letterbox -> Fill -> Stretch -> Adopt -> Letterbox).
    pub fn cycle_size(&mut self) -> Result<(), EditError> {
        let c = self.selected().ok_or(EditError::NoClip)?;
        let src = self.timeline.source(c.src).ok_or(EditError::NoSource)?;
        let w = alloc::format!("size {} {}", src.reel, src.size_policy.next().name()); let tl = self.timeline.set_size_policy(src.id, src.size_policy.next())?; // STRIAHISTORYNAMES (SR9106): the cycle names its result (file tail)
        let armed = self.arm_word(&w); self.commit(tl)?; self.disarm_word(armed);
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
// through `Timeline::ripple_trim_in` / `ripple_trim_out` (later clips of its track follow; ONE commit). `move_set` moves
// every set through `Timeline::move_riding` (STRIAMOVESETCARRY SR9301), so a transitioned pair's transition goes with them.
impl EditorState {
    /// The ripple twin of [`EditorState::trim`]: the selected clip's in or out point by `delta` source ticks, keeping its
    /// start; the rest of its track follows.
    pub fn ripple_trim(&mut self, edge: Edge, delta: i64) -> Result<(), EditError> {
        let (track, idx) = self.selection.ok_or(EditError::NoClip)?; let (edge, delta) = timeline_edge(self.selected(), edge, delta); // STRIAREVERSEEDIT (SR9094): on a reversed clip the edge names the TIMELINE edge (file tail; SR9067's refusal lifted)
        let c = self.selected().ok_or(EditError::NoClip)?;
        let tl = match edge {
            Edge::In => self.timeline.ripple_trim_in(track, idx, c.src_in + delta)?,
            Edge::Out => self.timeline.ripple_trim_out(track, idx, c.src_out + delta)?,
        };
        let tl = tl.linked(track, idx, |t, k, i, m| {
            let (edge, delta) = link_rate_edge(&c, t, track, idx, &m, edge, delta)?; // STRIALINKRATE (SR9866): a mate of another rate or direction moves by the primary's timeline ticks (file tail)
            match edge { Edge::In => t.ripple_trim_in(k, i, m.src_in + delta), Edge::Out => t.ripple_trim_out(k, i, m.src_out + delta) } })?; self.commit(tl)?; // STRIALINKTRIM (SR910): every link mate ripple-trims by the same source delta, all-or-nothing (lib.rs tail)
        Ok(())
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
        EDGE_IN => Edge::In, // STRIAENTRYWORDS (SR9169): the one edge words (file tail)
        EDGE_OUT => Edge::Out, // STRIAENTRYWORDS (SR9169)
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
        let tl = tl.linked(track, idx, |t, k, i, m| t.slip(k, i, link_slip_delta(t, track, idx, &m, delta)?))?; self.commit(tl)?; // STRIALINKTRIM (SR910): every link mate slips by the same source delta, all-or-nothing (lib.rs tail); STRIALINKRATESLIP (SR10016): a mate of another rate or direction slips the primary's timeline span (file tail)
        Ok(())
    }
    /// Slide the selected clip by `delta` timeline ticks (`Timeline::slide`); the selection stays on it.
    pub fn slide_selected(&mut self, delta: i64) -> Result<(), EditError> {
        let (track, idx) = self.selection.ok_or(EditError::NoClip)?;
        let tl = self.timeline.slide(track, idx, delta)?;
        let tl = tl.linked(track, idx, |t, k, i, _| t.slide(k, i, delta))?; self.commit(tl)?; // STRIALINKSLIDE (SR927): every link mate slides by the same timeline delta, all-or-nothing (lib.rs SR910 tail)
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
        self.commit(tl)?;
        Ok(())
    }
    /// The `mark` words of [`EditorState::verb`].
    fn marks_verb(&mut self, v: &str) -> Result<(), EditError> {
        if let Some(r) = self.mark_toggle_word(v) { return r; } if let Some(r) = self.source_marks_verb(v) { return r; } let (ph, (a, b)) = (self.playhead, self.timeline.marks); // STRIASOURCEMEMORY (SR9129): with a source loaded the mark words mark the source (file tail); STRIAMARKWORDTOGGLE (SR9807): at its mark the word clears it through the one toggle (file tail)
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
        EDGE_IN => Some(Edge::In), // STRIAENTRYWORDS (SR9169): the one mark words (file tail)
        EDGE_OUT => Some(Edge::Out), // STRIAENTRYWORDS (SR9169)
        MARK_CLEAR => None, // STRIAENTRYWORDS (SR9169)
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
        self.commit(tl)?;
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
        let k = next.map_or(crate::TransitionKind::Dissolve, crate::TransitionKind::Wipe); self.with_word(&alloc::format!("kind {}", edl::kind_code(k)), |s| s.set_transition_kind(k)) // STRIAHISTORYNAMES (SR9106): the cycle names its result (file tail)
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
        self.commit(tl)?;
        self.transition = Some((track, idx));
        Ok(())
    }
    /// The selected transition's next ease in [`crate::Ease::ALL`] (InOut wraps to Linear).
    pub fn cycle_transition_ease(&mut self) -> Result<(), EditError> {
        let x = self.selected_transition().ok_or(EditError::Transition)?;
        let all = crate::Ease::ALL;
        let i = all.iter().position(|&e| e == x.ease).unwrap_or(0);
        let e = all[(i + 1) % all.len()]; self.with_word(&alloc::format!("ease {}", e.name()), |s| s.set_transition_ease(e)) // STRIAHISTORYNAMES (SR9106): the cycle names its result (file tail)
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
        let reel = (1u32..).map(|n| alloc::format!("T{n}")).find(|r| self.timeline.source_by_reel(r).is_none()).expect("a free T<n> reel");
        self.add_reel(&reel, dur, Some(text), None).map(|_| ()) // STRIASEQIMPORT (SR9122): ONE fn places a new source at the playhead (file tail)
    }
}

// ---- STRIACLIPGAINFACE (LEDGER SR838): the selected clip's gain and fades from the editor through the one commit (named tail block) ----
// The NLE4 model and EDL already hold a clip's gain and fades; these words ride THE verb dispatch both faces call:
// `gain-` / `gain+` step the selected clip's gain by [`GAIN_STEP_CDB`], bare `gain` puts it back to unity, `gain <dB>`
// sets it; `fade-in <frames|tc>` / `fade-out <frames|tc>` set one fade keeping the other (`0` clears), bare `fade-in` /
// `fade-out` run the fade to the playhead. Each is ONE commit through `Timeline::set_gain` / `Timeline::set_fades` (their
// `validate`): a refusal (`EditError::Gain` out of range, `EditError::Fade` longer than the clip) leaves the state.
/// STRIACLIPGAINFACE (SR838): one press of `gain-` / `gain+`, centi-dB (1 dB).
pub const GAIN_STEP_CDB: i32 = 100;

impl EditorState {
    /// The selected clip's gain set to `cdb` centi-dB (`Timeline::set_gain`, ONE commit; the same gain commits nothing).
    pub fn set_selected_gain(&mut self, cdb: i32) -> Result<(), EditError> {
        let (track, idx) = self.selection.ok_or(EditError::NoClip)?;
        let c = self.selected().ok_or(EditError::NoClip)?;
        if c.gain_cdb == cdb {
            return Ok(());
        }
        let tl = self.timeline.set_gain(track, idx, cdb)?;
        self.commit(tl)?;
        Ok(())
    }
    /// The selected clip's fades set to `fade_in` / `fade_out` ticks (`Timeline::set_fades`, ONE commit; the same fades
    /// commit nothing).
    pub fn set_selected_fades(&mut self, fade_in: i64, fade_out: i64) -> Result<(), EditError> {
        let (track, idx) = self.selection.ok_or(EditError::NoClip)?;
        let c = self.selected().ok_or(EditError::NoClip)?;
        if (c.fade_in, c.fade_out) == (fade_in, fade_out) {
            return Ok(());
        }
        let tl = self.timeline.set_fades(track, idx, fade_in, fade_out)?;
        self.commit(tl)?;
        Ok(())
    }
    /// The `gain` / `fade` words of [`EditorState::verb`]; `None` when `v` is none of them.
    fn gain_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let mut w = v.split_ascii_whitespace();
        let word = w.next().filter(|w| matches!(*w, "gain-" | "gain+" | "gain" | "fade-in" | "fade-out" | "fade-both"))?; // STRIAFADEBOTH (SR9233): `fade-both` rides the same word fn (file tail)
        let (arg, extra) = (w.next(), w.next());
        Some(self.gain_word(word, arg, extra.is_some()))
    }
    fn gain_word(&mut self, word: &str, arg: Option<&str>, extra: bool) -> Result<(), EditError> {
        self.selected().ok_or(EditError::NoClip)?; // STRIAFADESET (SR906): the NoClip check stays; every word now reads the set's own clips (file tail)
        let refused = if word.starts_with("gain") { EditError::Gain } else { EditError::Fade };
        if extra {
            return Err(refused);
        }
        let ph = self.playhead;
        match (word, arg) {
            ("gain-", None) => self.gain_set(|g| g.saturating_sub(GAIN_STEP_CDB)), // STRIAMULTISELECT (SR853): every clip of the selection steps by its own gain (file tail)
            ("gain+", None) => self.gain_set(|g| g.saturating_add(GAIN_STEP_CDB)), // STRIAMULTISELECT (SR853): the whole selection (file tail)
            ("gain", None) => self.gain_set(|_| 0), // STRIAMULTISELECT (SR853): the whole selection (file tail)
            ("gain", Some(db)) => match cdb_of(db) {
                Some(cdb) => self.gain_set(|_| cdb), // STRIAMULTISELECT (SR853): the whole selection (file tail)
                None => Err(refused),
            },
            ("fade-in", None) => self.fades_set(|k| (k.at..=k.end()).contains(&ph).then(|| (ph - k.at, k.fade_out))), // STRIAFADESET (SR906): every clip of the set the playhead is on; one off it is skipped, none on refused (file tail)
            ("fade-out", None) => self.fades_set(|k| (k.at..=k.end()).contains(&ph).then(|| (k.fade_in, k.end() - ph))), // STRIAFADESET (SR906): the set, as fade-in (file tail)
            ("fade-in", Some(n)) => match ticks_of(n, &self.timeline) { // STRIATCENTRYFADE (SR9904): the typed reader knows the base (file tail)
                Some(n) => self.fades_set(|k| Some((n, k.fade_out))), // STRIAFADESET (SR906): the whole selection, all-or-nothing (file tail)
                None => Err(refused),
            },
            ("fade-out", Some(n)) => match ticks_of(n, &self.timeline) { // STRIATCENTRYFADE (SR9904): as fade-in (file tail)
                Some(n) => self.fades_set(|k| Some((k.fade_in, n))), // STRIAFADESET (SR906): the whole selection, all-or-nothing (file tail)
                None => Err(refused),
            },
            _ => self.fade_both(word, arg).unwrap_or(Err(refused)), // STRIATCENTRYFADE (SR9904): no fps parameter; STRIAFADEBOTH (SR9233): `fade-both [<n>]` sets both fades of the selection (file tail)
        } // STRIAPANFACE (SR897): and the face's `pan` / `pan-` / `pan+` (file tail)
    }
}

/// A gain word in dB (`-3`, `2.5`) as centi-dB, rounded half away from zero; `None` for a word that is not a finite
/// number. The cast saturates, so an absurd value is refused by `validate`'s `EditError::Gain`.
pub fn cdb_of(s: &str) -> Option<i32> {
    let db = s.parse::<f64>().ok().filter(|x| x.is_finite())?;
    let v = db * 100.0;
    Some((if v < 0.0 { v - 0.5 } else { v + 0.5 }) as i32)
}

/// A fade length: a timecode (through `edl::tc_entry`, THE typed reader: `HH:MM:SS:FF` at the base's rate, drop-frame on a
/// 29.97 / 59.94 base; STRIATCENTRYFADE SR9904) or a whole number of frames. Its refusal text is dropped here (`EditError::Fade`).
fn ticks_of(s: &str, tl: &Timeline) -> Option<i64> {
    if s.contains(':') { edl::tc_entry(s, tl).ok() } else { s.parse::<i64>().ok() }
}

#[cfg(test)]
mod striaclipgainface_tests {
    use super::*;
    use crate::Kind;

    /// One audio track: A 0..20 at 0 (a 20-tick clip), selected.
    fn state() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        let mut st = EditorState::new(tl);
        st.select(0, 0).unwrap();
        st
    }

    #[test]
    fn gain_words_step_set_and_refuse_through_one_commit() {
        let mut st = state();
        assert_eq!(st.verb("gain+"), Some(Ok(())));
        assert_eq!(st.verb("gain+"), Some(Ok(())));
        assert_eq!(st.selected().unwrap().gain_cdb, 200);
        assert_eq!(st.verb("gain-"), Some(Ok(())));
        assert_eq!(st.selected().unwrap().gain_cdb, 100);
        assert_eq!(st.verb("gain -3.5"), Some(Ok(())));
        assert_eq!(st.selected().unwrap().gain_cdb, -350);
        assert_eq!(st.undo_depth(), 4);
        assert_eq!(st.verb("gain -200"), Some(Err(EditError::Gain)));
        assert_eq!(st.verb("gain loud"), Some(Err(EditError::Gain)));
        assert_eq!(st.verb("gain+ 3"), Some(Err(EditError::Gain)));
        assert_eq!((st.selected().unwrap().gain_cdb, st.undo_depth()), (-350, 4));
        assert_eq!(st.verb("gain"), Some(Ok(())));
        assert_eq!(st.selected().unwrap().gain_cdb, 0);
        assert_eq!(st.verb("gain"), Some(Ok(())));
        assert_eq!(st.undo_depth(), 5, "the same gain commits nothing");
        assert!(st.undo());
        assert_eq!(st.selected().unwrap().gain_cdb, -350);
        assert_eq!(st.verb("gainx"), None);
        st.deselect();
        assert_eq!(st.verb("gain+"), Some(Ok(())), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); assert!(st.undo());
    }

    #[test]
    fn fade_words_frames_timecode_playhead_and_refusal() {
        let mut st = state();
        assert_eq!(st.verb("fade-in 10"), Some(Ok(())));
        assert_eq!(st.verb("fade-out 15"), Some(Err(EditError::Fade)));
        assert_eq!((st.selected().unwrap().fade_in, st.selected().unwrap().fade_out), (10, 0));
        assert_eq!(st.verb("fade-out 00:00:00:05"), Some(Ok(())));
        assert_eq!((st.selected().unwrap().fade_in, st.selected().unwrap().fade_out), (10, 5));
        assert_eq!(st.verb("fade-in 0"), Some(Ok(())));
        assert_eq!(st.selected().unwrap().fade_in, 0);
        st.seek(4);
        assert_eq!(st.verb("fade-in"), Some(Ok(())));
        assert_eq!(st.selected().unwrap().fade_in, 4);
        st.seek(12);
        assert_eq!(st.verb("fade-out"), Some(Ok(())));
        assert_eq!(st.selected().unwrap().fade_out, 8);
        assert_eq!(st.verb("fade-in -1"), Some(Err(EditError::Fade)));
        assert_eq!(st.verb("fade-in soon"), Some(Err(EditError::Fade)));
        assert_eq!(st.verb("fade-in 1 2"), Some(Err(EditError::Fade)));
        assert_eq!((st.selected().unwrap().fade_in, st.selected().unwrap().fade_out), (4, 8));
    }
}

// ---- STRIATRACKMUTESOLO (LEDGER SR837): `mute` / `solo` on the selected clip's track through the one commit (named tail block) ----
// The words ride THE verb dispatch both faces call. RULE: the word toggles the flag of the SELECTED clip's track (the
// primary of the set); with nothing selected it is refused `EditError::NoTrack`. Each toggle is ONE `commit` (undo-able; it
// dirties the document, and `edl::write` saves it as `* UNA MUTE` / `* UNA SOLO`); the selection stays.
impl EditorState {
    /// Toggle the selected clip's track's mute flag (one commit).
    pub fn toggle_mute(&mut self) -> Result<(), EditError> {
        let (track, _) = self.selection.ok_or(EditError::NoTrack)?;
        let t = self.timeline.tracks.get(track).ok_or(EditError::NoTrack)?;
        let tl = self.timeline.set_track_flags(track, !t.muted, t.solo)?;
        self.commit(tl)?;
        Ok(())
    }
    /// Toggle the selected clip's track's solo flag (one commit).
    pub fn toggle_solo(&mut self) -> Result<(), EditError> {
        let (track, _) = self.selection.ok_or(EditError::NoTrack)?;
        let t = self.timeline.tracks.get(track).ok_or(EditError::NoTrack)?;
        let tl = self.timeline.set_track_flags(track, t.muted, !t.solo)?;
        self.commit(tl)?;
        Ok(())
    }
    /// The `mute` / `solo` words of [`EditorState::verb`]; `None` for any other word.
    fn track_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        match v {
            "mute" => Some(self.toggle_mute()), "link-av" => Some(self.link_av_all()), // STRIALINKAUTOFUZZ (SR928): link_av over the whole timeline, one commit (file tail)
            "solo" => Some(self.toggle_solo()), "unlink-all" => Some(self.unlink_all()), // STRIALINKAUTO (SR911): every link in the timeline parted, one commit (file tail)
            _ => None,
        }
    }
}

// ---- STRIACLIPSPEED (LEDGER SR829): the selected clip's speed as ONE commit (named tail block) ----
impl EditorState {
    /// The selected clip at speed `rate_q16` (Q16.16) through `Timeline::set_rate`: ONE commit, so undo restores the whole
    /// pre-op timeline; a refusal (`Rate`, `Overlap`, `Transition`, `NoClip`, `SpeedLink` for a link mate whose length change differs) leaves the state.
    pub fn set_speed(&mut self, rate_q16: u32) -> Result<(), EditError> {
        let (track, idx) = self.selection.ok_or(EditError::NoClip)?;
        let tl = self.timeline.set_rate(track, idx, rate_q16)?;
        let tl = speed_linked_by(&self.timeline, tl, track, idx, rate_q16, |t, k, i, q| t.set_rate(k, i, q))?; // STRIASPEEDLINKED (SR9997): every link mate re-rates too, no ripple (file tail)
        self.commit(tl)?;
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
    UnmarkAll, // STRIAMARKERRENAME (SR895): `unmark all` removes every marker in ONE commit (file tail)
}

/// STRIAMARKERS (SR835): `unmark`, `mark`, `mark <name>` (the rest trimmed); `None` for any other word, SR723's export
/// words included.
pub fn marker_word(v: &str) -> Option<MarkerWord<'_>> {
    let v = v.trim();
    match v {
        "unmark" => return Some(MarkerWord::Unmark), "unmark all" => return Some(MarkerWord::UnmarkAll), // STRIAMARKERRENAME (SR895): exactly `unmark all` after the trim (file tail)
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
        self.commit(tl)?;
        Ok(())
    }
    /// The marker at the playhead removed: ONE commit. Refused: none there (`EditError::Marker`).
    pub fn unmark(&mut self) -> Result<(), EditError> {
        let tl = self.timeline.unmark(self.playhead).ok_or(EditError::Marker)?;
        self.commit(tl)?;
        Ok(())
    }
    /// The marker words of [`EditorState::verb`]; `None` for any other word.
    fn marker_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        Some(match marker_word(v)? {
            MarkerWord::Mark(Some(n)) if self.timeline.marker_at(self.playhead).is_some() => self.rename_marker(n), MarkerWord::Mark(name) => self.mark(name), // STRIAMARKERRENAME (SR895): a named mark on a taken tick renames that marker (file tail)
            MarkerWord::Unmark => self.unmark(), MarkerWord::UnmarkAll => self.unmark_all(), // STRIAMARKERRENAME (SR895): (file tail)
        })
    }
}

// ---- STRIAROLLEDIT (LEDGER SR851): the roll edit from the editor (named tail block) ----
// `roll-` / `roll+` (one frame = one tick) and `roll <d>` (signed ticks) ride THE verb dispatch both faces call, so the
// host face's buttons, `stria-view --do` and a future kernel EDIT_KEYS binding reach the same words. The rule: the roll
// moves the cut at the SELECTED clip's OUT edge (`Timeline::roll` on the selected clip and its butted next clip), ONE
// commit per word (undo restores the whole pre-op timeline); the selection stays on the selected clip. Refused by name:
// nothing selected or no butted next clip `EditError::NoClip`, and whatever `Timeline::roll` refuses.
impl EditorState {
    /// Roll the cut at the selected clip's out edge by `d` ticks (`Timeline::roll`).
    pub fn roll_selected(&mut self, d: i64) -> Result<(), EditError> {
        let (track, idx) = self.selection.ok_or(EditError::NoClip)?;
        let tl = self.timeline.roll(track, idx, d)?;
        self.commit(tl)?;
        Ok(())
    }
    /// The `roll` words of [`EditorState::verb`]; `None` when `v` is not a roll word.
    fn roll_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let d = roll_words(v)?;
        Some(self.roll_selected(d))
    }
}

/// `roll-` -> -1, `roll+` -> 1, `roll <d>` -> d (signed ticks); any other shape is not this verb.
fn roll_words(v: &str) -> Option<i64> {
    match v {
        "roll-" => return Some(-1),
        "roll+" => return Some(1),
        _ => {}
    }
    let mut w = v.split_ascii_whitespace();
    if w.next() != Some("roll") {
        return None;
    }
    let d = w.next()?.parse::<i64>().ok()?;
    w.next().is_none().then_some(d)
}

// ---- STRIAINSERTOVERWRITE (LEDGER SR852): insert / overwrite a source range at the playhead through place (named tail block) ----
// `insert` / `overwrite` ride THE verb dispatch both faces call and lay a source range at the PLAYHEAD through
// `Timeline::place` (`Mode::Insert` splits what spans the playhead and ripples THAT track only; `Mode::Overwrite` carves
// the hole) and the ONE `commit` (undo restores the whole pre-op timeline). Three-point editing without a source viewer:
// bare, the range is the SELECTED clip's `(src, src_in, src_out)` on its track (nothing selected: `EditError::NoClip`);
// `insert <reel> <in> <out>` names it (frames or a non-drop `HH:MM:SS:FF` through `edl::parse_tc`) on the FIRST track
// holding a clip of that reel (none: `EditError::NoTrack`; an unknown reel `EditError::NoSource`). The laid clip is a fresh
// `Clip::new` (unity gain, no fades). The timeline's marks are the export range and are not consulted. After the edit
// the laid clip is selected and the playhead sits at its end, so a repeat appends. A malformed shape is not this verb.
impl EditorState {
    /// Lay source `src` ticks `src_in..src_out` at the playhead on `track` (`Timeline::place` in `mode`, ONE commit); the
    /// laid clip is selected and the playhead moves to its end.
    pub fn place_at_playhead(&mut self, track: usize, src: crate::SourceId, src_in: i64, src_out: i64, mode: crate::Mode) -> Result<(), EditError> {
        self.place_tracks_at_playhead(&[track], src, src_in, src_out, mode) // STRIABINMORE (SR976): the one-track case of the several-track lay (file tail)
    }
    /// The selected clip's source range laid at the playhead on its own track.
    pub fn insert_selected(&mut self, mode: crate::Mode) -> Result<(), EditError> {
        let (track, _) = self.selection.ok_or(EditError::NoClip)?; let track = self.aim(track)?; // STRIAINSERTMARKSKEYSNEXT (SR985): the target track when set (file tail)
        let c = self.selected().ok_or(EditError::NoClip)?;
        self.place_at_playhead(track, c.src, c.src_in, c.src_out, mode)
    }
    /// Reel `reel`'s ticks `src_in..src_out` laid at the playhead on the first track holding a clip of that reel.
    pub fn insert_reel(&mut self, reel: &str, src_in: i64, src_out: i64, mode: crate::Mode) -> Result<(), EditError> {
        let src = self.timeline.source_by_reel(reel).ok_or(EditError::NoSource)?.id;
        let track = self.timeline.tracks.iter().position(|t| t.clips.iter().any(|c| c.src == src)).ok_or(EditError::NoTrack)?; let track = self.aim(track)?; // STRIAINSERTMARKSKEYSNEXT (SR985): the target track when set (file tail)
        self.place_at_playhead(track, src, src_in, src_out, mode)
    }
    /// The `insert` / `overwrite` words of [`EditorState::verb`]; `None` when `v` is neither (or malformed).
    fn insert_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let Some((mode, range)) = insert_words(v, self.timeline.fps()) else { return self.marked_verb(v); }; // STRIAINSERTMARKS (SR905): else the marked words, a malformed insert shape refused by name (file tail)
        Some(match range {
            None => self.insert_source(mode).unwrap_or_else(|| self.insert_selected(mode)), // STRIASOURCEVIEWER (SR9045): a loaded source's marked range first (file tail)
            Some((reel, a, b)) => self.insert_reel(reel, a, b, mode),
        })
    }
}

/// `insert` / `overwrite` bare -> `(mode, None)`; `insert <reel> <in> <out>` -> `(mode, Some((reel, in, out)))`; any other
/// shape is not this verb.
fn insert_words(v: &str, fps: Option<u32>) -> Option<(crate::Mode, Option<(&str, i64, i64)>)> {
    let mut w = v.split_ascii_whitespace();
    let mode = match w.next()? {
        "insert" => crate::Mode::Insert,
        "overwrite" => crate::Mode::Overwrite,
        "insert-all" => crate::Mode::InsertAll, // STRIAINSERTMARKSKEYSNEXT (SR985): at the playhead, every track rippled
        _ => return None,
    };
    let Some(reel) = w.next() else { return Some((mode, None)) };
    let a = insert_tick(w.next()?, fps)?;
    let b = insert_tick(w.next()?, fps)?;
    w.next().is_none().then_some((mode, Some((reel, a, b))))
}

/// A source tick: an integer frame count, else a non-drop `HH:MM:SS:FF` at `fps` through the EDL's one parser.
fn insert_tick(s: &str, fps: Option<u32>) -> Option<i64> {
    s.parse::<i64>().ok().or_else(|| edl::parse_tc(s, fps?, 0).ok())
}

#[cfg(test)]
mod striainsertoverwrite_tests {
    use super::*;
    use crate::{Kind, Mode, SourceId};

    /// `verb_tests`' cut list (A 13..23 at 0, B 0..10 at 10, A 23..33 at 25) on V1 and on A1.
    fn state() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.add_source("C", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        for t in 0..2 {
            tl.tracks[t].clips = alloc::vec![Clip::new(a, 13, 23, 0), Clip::new(b, 0, 10, 10), Clip::new(a, 23, 33, 25)];
        }
        EditorState::new(tl)
    }

    #[test]
    fn striainsertoverwrite_insert_splits_ripples_the_track_and_undoes_once() {
        let mut st = state();
        let tl0 = st.timeline.clone();
        st.select(0, 1).unwrap();
        st.seek(15);
        assert_eq!(st.verb("insert"), Some(Ok(())));
        let want = tl0.place(0, Clip::new(SourceId(1), 0, 10, 15), Mode::Insert).unwrap();
        assert_eq!(st.timeline, want);
        let v1 = &st.timeline.tracks[0].clips;
        assert_eq!(v1[1], Clip::new(SourceId(1), 0, 5, 10), "the spanned clip split at the playhead");
        assert_eq!(v1[2], Clip::new(SourceId(1), 0, 10, 15), "the laid clip at the playhead");
        assert_eq!(v1[3], Clip::new(SourceId(1), 5, 10, 25), "its tail moved later by the range's length");
        assert_eq!(v1[4], Clip::new(SourceId(0), 23, 33, 35));
        assert_eq!(st.timeline.tracks[1], tl0.tracks[1], "insert ripples only the target track");
        assert_eq!((st.selection, st.playhead), (Some((0, 2)), 25), "laid clip selected, playhead at its end");
        assert_eq!(st.undo_depth(), 1);
        assert_eq!(st.verb("undo"), Some(Ok(())));
        assert_eq!(st.timeline, tl0, "ONE undo restores");
    }

    #[test]
    fn striainsertoverwrite_overwrite_cuts_the_hole_and_keeps_the_end() {
        let mut st = state();
        let tl0 = st.timeline.clone();
        st.select(0, 1).unwrap();
        st.seek(12);
        assert_eq!(st.verb("overwrite"), Some(Ok(())));
        assert_eq!(st.timeline, tl0.place(0, Clip::new(SourceId(1), 0, 10, 12), Mode::Overwrite).unwrap());
        assert_eq!(st.timeline.end(), tl0.end(), "the range fits: the end is unchanged");
        assert_eq!(st.timeline.tracks[0].clips[1], Clip::new(SourceId(1), 0, 2, 10));
        assert_eq!(st.timeline.tracks[0].clips[2], Clip::new(SourceId(1), 0, 10, 12));
        assert_eq!(st.playhead, 22);
    }

    #[test]
    fn striainsertoverwrite_argument_form_by_frames_and_timecode() {
        let mut st = state();
        let tl0 = st.timeline.clone();
        st.seek(10);
        assert_eq!(st.verb("insert A 40 45"), Some(Ok(())));
        assert_eq!(st.timeline, tl0.place(0, Clip::new(SourceId(0), 40, 45, 10), Mode::Insert).unwrap(), "reel A's first track is V1");
        let mut tc = state();
        tc.seek(10);
        assert_eq!(tc.verb("insert A 00:00:01:15 00:00:01:20"), Some(Ok(())));
        assert_eq!(tc.timeline, st.timeline, "the timecode form is the frame form");
        let mut ow = state();
        ow.seek(10);
        assert_eq!(ow.verb("overwrite B 00:00:00:00 5"), Some(Ok(())));
        assert_eq!(ow.timeline, tl0.place(0, Clip::new(SourceId(1), 0, 5, 10), Mode::Overwrite).unwrap());
    }

    #[test]
    fn striainsertoverwrite_refusals_by_name_leave_the_state() {
        let mut st = state();
        let tl0 = st.timeline.clone();
        st.seek(10);
        assert_eq!(st.verb("insert"), Some(Err(EditError::NoClip)));
        assert_eq!(st.verb("overwrite"), Some(Err(EditError::NoClip)));
        assert_eq!(st.verb("insert Z 0 5"), Some(Err(EditError::NoSource)));
        assert_eq!(st.verb("insert A 5 5"), Some(Err(EditError::Empty)));
        assert_eq!(st.verb("insert A 9 3"), Some(Err(EditError::Empty)));
        assert_eq!(st.verb("insert A 45 51"), Some(Err(EditError::OutOfSource)));
        assert_eq!(st.verb("insert A -1 5"), Some(Err(EditError::Negative)));
        assert_eq!(st.verb("insert C 0 5"), Some(Err(EditError::NoTrack)), "a reel on no track");
        assert_eq!((st.timeline.clone(), st.undo_depth(), st.playhead), (tl0, 0, 10));
        for v in ["insert A", "insert A 1", "insert A 1 x", "insert A 1 2 3", "inserts", "overwrite A 00:00:00:25 30"] {
            assert_eq!(st.verb(v), if v == "inserts" { None } else { Some(Err(EditError::InsertForm)) }, "{v}: not this verb, or refused by name"); // STRIAINSERTMARKS (SR905)
        }
    }

    #[test]
    fn striainsertoverwrite_repeat_appends_and_edl_round_trips() {
        let mut st = state();
        st.select(0, 1).unwrap();
        st.seek(35);
        assert_eq!(st.verb("insert"), Some(Ok(())));
        assert_eq!(st.verb("insert"), Some(Ok(())));
        let v1 = &st.timeline.tracks[0].clips;
        assert_eq!((v1[3], v1[4]), (Clip::new(SourceId(1), 0, 10, 35), Clip::new(SourceId(1), 0, 10, 45)));
        assert_eq!(st.playhead, 55);
        let text = edl::write(&st.timeline, "INSERT").unwrap();
        assert_eq!(edl::parse(&text, 25).unwrap(), st.timeline);
    }
}

// ---- STRIAZOOMTOFIT (LEDGER SR859): the fit zoom (named tail block) ----
// A view change, not an edit: no `commit`, no undo step, the timeline untouched. The range is `0..end` (the whole
// timeline) or `min at .. max end` over the selection SET; the zoom is the largest integer px-per-tick that puts the
// range inside `w` px, within `ZOOM_MIN..=ZOOM_MAX`; a range wider than `w` ticks gets ZOOM_MIN and a squeeze (SR9040).
// The origin (the range's start) is the caller's to anchor: the host face writes it into `Face.view`; the kernel
// Player's fit is owed (NLE-ZOOMFIT-KERNEL). Nothing to fit (an empty timeline, an empty set): `EditError::NoClip`.
impl EditorState {
    /// Fit the whole timeline (`sel` false) or the selection set (`sel` true) into `w` px: sets the zoom, returns the
    /// origin tick (the range's start).
    pub fn fit(&mut self, w: u32, sel: bool) -> Result<i64, EditError> {
        let (start, end) = self.fit_range(sel).ok_or(EditError::NoClip)?;
        let span = end - start;
        if span < 1 {
            return Err(EditError::NoClip);
        }
        self.zoom = (w as i64 / span).clamp(ZOOM_MIN as i64, ZOOM_MAX as i64) as u32; self.squeeze = squeeze_of(w, span); // STRIAZOOMFITTHREE (SR9040): the ticks per px a range wider than `w` needs (file tail)
        Ok(start)
    }
    /// The ticks a fit covers: `0..end`, or the selection set's `min at .. max end`.
    fn fit_range(&self, sel: bool) -> Option<(i64, i64)> {
        if !sel {
            return Some((0, self.timeline.end()));
        }
        let clips = self.set.iter().filter_map(|&(t, i)| self.timeline.tracks.get(t)?.clips.get(i));
        clips.fold(None, |r, c| Some(r.map_or((c.at, c.end()), |(a, b): (i64, i64)| (a.min(c.at), b.max(c.end())))))
    }
}

// ---- STRIAMULTISELECT (LEDGER SR853): gain over the whole selection (named tail block) ----
// NLE2c's set already carries shift-click (`select_add`), the marquee (`select_many` over `view::Layout::crossing`), move
// (`move_set`) and delete (`ripple_delete` / `lift_selected` over the set ops). Gain joins them: [`EditorState::gain_set`]
// folds the existing per-clip `Timeline::set_gain` (its own `validate`) over every clip of `set` and lands as ONE `commit`;
// any clip refused (`EditError::Gain`) refuses the whole edit and leaves the state, and a map that changes no clip commits
// nothing. The set and its primary stay (no clip moves). SR838's `gain-` / `gain+` / `gain [<dB>]` words call it.
impl EditorState {
    /// Every selected clip's gain set to `gain(its own gain_cdb)` (ONE commit; refused whole; no change commits nothing).
    pub fn gain_set(&mut self, gain: impl Fn(i32) -> i32) -> Result<(), EditError> {
        self.selection.ok_or(EditError::NoClip)?;
        let mut tl = self.timeline.clone();
        let mut changed = false;
        for &(t, i) in &self.set {
            let c = tl.tracks.get(t).and_then(|tr| tr.clips.get(i)).copied().ok_or(EditError::NoClip)?;
            let g = gain(c.gain_cdb);
            if g != c.gain_cdb {
                tl = tl.set_gain(t, i, g)?;
                changed = true;
            }
        }
        if changed {
            self.commit(tl)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod striamultiselect_tests {
    use super::*;
    use crate::Kind;

    /// V1: A 0..10 at 0, B 0..10 at 10; A1: A 0..20 at 0 at -3 dB. The set: V1's B (primary) and A1's clip.
    fn state() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 10, 10).gained(200)];
        tl.tracks[1].clips = alloc::vec![Clip::new(a, 0, 20, 0).gained(-300)];
        let mut st = EditorState::new(tl);
        st.select(1, 0).unwrap();
        st.select_add(0, 1).unwrap();
        st
    }
    fn gains(st: &EditorState) -> [i32; 3] {
        let g = |t: usize, i: usize| st.timeline.tracks[t].clips[i].gain_cdb;
        [g(0, 0), g(0, 1), g(1, 0)]
    }

    #[test]
    fn striamultiselect_gain_steps_every_clip_of_the_set() {
        let mut st = state();
        let tl0 = st.timeline.clone();
        assert_eq!(st.verb("gain+"), Some(Ok(())));
        assert_eq!(gains(&st), [0, 300, -200], "each selected clip by its own gain; the unselected clip stays");
        assert_eq!(st.undo_depth(), 1, "ONE commit for the whole set");
        assert_eq!((st.selection, st.set.clone()), (Some((0, 1)), alloc::vec![(0, 1), (1, 0)]));
        assert_eq!(edl::parse(&edl::write(&st.timeline, "T").unwrap(), 25).unwrap(), st.timeline, "the EDL carries every gain");
        assert_eq!(st.verb("gain -6"), Some(Ok(())));
        assert_eq!(gains(&st), [0, -600, -600]);
        assert_eq!(st.verb("gain"), Some(Ok(())));
        assert_eq!(gains(&st), [0, 0, 0]);
        assert_eq!(st.undo_depth(), 3);
        assert!(st.undo() && st.undo() && st.undo());
        assert_eq!(st.timeline, tl0, "one undo per word");
    }

    #[test]
    fn striamultiselect_gain_refused_whole() {
        let mut st = state();
        let tl0 = st.timeline.clone();
        assert_eq!(st.gain_set(|g| g + crate::GAIN_MAX_CDB - 100), Err(EditError::Gain), "B lands over the max");
        assert_eq!((&st.timeline, st.undo_depth()), (&tl0, 0), "nothing of the set changed");
        assert_eq!(st.gain_set(|g| g), Ok(()));
        assert_eq!(st.undo_depth(), 0, "no change commits nothing");
        st.deselect();
        assert_eq!(st.gain_set(|_| 0), Err(EditError::NoClip));
        assert_eq!(st.verb("gain+"), Some(Ok(())), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); assert!(st.undo());
    }
}

// ---- STRIATRANSITIONLENGTH (LEDGER SR870): the `dur <n>` word (named tail block) ----
// The edge drag (SR691's `Drag::begin_transition_edge`) and the host face's `[` / `]` change a transition's length by the
// pointer or by one tick; `dur <n>` gives the selected transition exactly `n` ticks through THE length op
// `set_transition_dur` (one commit; kind, ease and black kept; the ask fresh). The same length again commits nothing.
// Refused as `EditError::Transition`: no transition selected, a bare `dur`, a count that is not an integer, extra words;
// `validate` refuses `n < 1` (`Transition`) and a length past a handle (`Handle`).
impl EditorState {
    /// The `dur <n>` word of [`EditorState::verb`]; `None` when the first word is not `dur`.
    fn transition_dur_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let mut w = v.split_ascii_whitespace();
        w.next().filter(|&w| w == "dur")?;
        Some(match (self.selected_transition(), w.next().map(|s| dur_count(s, self.timeline.fps())), w.next()) {
            (Some(x), Some(Ok(n)), None) if n == x.dur => Ok(()),
            (Some(_), Some(Ok(n)), None) => self.set_transition_dur(n),
            _ => Err(EditError::Transition),
        })
    }
}

// ---- STRIAAUDIOCROSSFADE (LEDGER SR860): the audio crossfade word (named tail block) ----
// NLEXFADEPOWER (SR678) built the explicit audio crossfade in the model (`Timeline::audio_xfades`, put / taken by
// `Timeline::add_audio_xfade` / `remove_audio_xfade`), the EDL (`* UNA XFADE EQUAL`) and the schedule (THE curve,
// `schedule::xfade_weight`, read into the runs both mixes play); no face reached it. `xfade [<ticks>]` rides THE verb
// dispatch both faces call: the cut is the HEAD of the selected clip on its track. Bare `xfade` takes the explicit record
// off that cut when one is there, else puts an equal-power one: the derived crossfade's length when a video transition
// implies one there, else half a second clamped to the incoming clip and the outgoing source's handle (at least 1).
// `xfade <n>` puts (replaces) an equal-power one of `n` ticks. Each change is ONE `commit`; refused by name: no selection
// (`NoClip`), the clip not on an audio track or no clip of its track ending at its start (`Transition`), a non-number or
// a third word (`Transition`), and the op's own `validate` (`n < 1`: `Transition`, past a handle: `Handle`).
/// The bare word's default length: one second over this (half a second), clamped to the cut's handles.
pub const XFADE_DEFAULT_S_DIV: u32 = 2;

impl EditorState {
    /// Put (`dur`: `Some(n)`) or toggle (`None`) the explicit audio crossfade on the selected clip's head cut; `curve` `None`: equal-power and the toggle, `Some(c)`: put `c`, never take off (STRIAXFADECURVE SR904).
    pub fn toggle_audio_xfade(&mut self, dur: Option<i64>, curve: Option<crate::Curve>) -> Result<(), EditError> {
        let (track, ci) = self.selection.ok_or(EditError::NoClip)?;
        let tl = &self.timeline;
        let t = tl.tracks.get(track).ok_or(EditError::NoTrack)?;
        let i = *t.clips.get(ci).ok_or(EditError::NoClip)?;
        if t.kind != crate::Kind::Audio {
            return Err(EditError::Transition);
        }
        let o = *t.clips.iter().find(|c| c.end() == i.at).ok_or(EditError::Transition)?;
        let next = match dur {
            Some(n) => tl.add_audio_xfade(track, i.at, n, curve.unwrap_or(crate::Curve::EqualPower))?,
            None if curve.is_none() && tl.audio_xfades.iter().any(|x| x.track == track && x.at == i.at) => tl.remove_audio_xfade(track, i.at)?,
            None => {
                let handle = tl.source(o.src).ok_or(EditError::NoSource)?.duration - o.src_out;
                let half = (tl.fps().unwrap_or(25) / XFADE_DEFAULT_S_DIV) as i64;
                let n = tl.crossfade_at(track, ci).map_or(half.min(i.len()).min(handle), |x| x.dur).max(1);
                tl.add_audio_xfade(track, i.at, n, curve.unwrap_or(crate::Curve::EqualPower))?
            }
        };
        self.commit(next)?;
        Ok(())
    }
    /// The `xfade` words of [`EditorState::verb`]; `None` when `v` is not one.
    fn xfade_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let mut w = v.split_ascii_whitespace();
        w.next().filter(|&w| w == "xfade")?;
        Some(match (w.next(), w.next()) {
            (None, _) => self.toggle_audio_xfade(None, None),
            (Some(n), None) => match n.parse::<i64>() {
                Ok(n) => self.toggle_audio_xfade(Some(n), None),
                Err(_) => self.xfade_curve_word(None, n, None),
            },
            (Some(n), Some(c)) => self.xfade_curve_word(Some(n), c, w.next()),
        })
    }
}

// ---- STRIACOPYPASTE (LEDGER SR854): copy / cut / paste of the selection at the playhead (named tail block) ----
// `copy` / `cut` / `paste` ride THE verb dispatch both faces call. The clipboard is a value on the state beside the
// selection, outside the Timeline: not undone, not in the EDL, not dirtying the document, replaced WHOLE by each `copy` /
// `cut` (so it holds at most the set's clips; `view::Drag::shown` builds its scratch state through `EditorState::new`,
// so the clipboard never rides a drag preview). `copy` takes the set's clips (no commit); `cut` takes them then lifts them
// through `lift_kept` (ONE commit, the holes stay; no unlink, SR10179). `paste` keeps the copied layout, its lowest track on the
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
        self.clipboard = self.copied()?; self.clip_from_reset(); // STRIACLIPBOARDSTALETRACK (SR9831): the copied tracks followed from here (file tail)
        self.clip_joins = self.set_joins(&self.set); // STRIACOPYPASTETRANS (SR10147): the joins between the copied neighbours, after the reset cleared the old ones (file tail)
        Ok(())
    }
    /// The selected clips onto the clipboard, then lifted (`lift_kept`, ONE commit; a mate left alone keeps its group, so a
    /// paste re-pairs it); the clipboard changes only when the lift lands.
    pub fn cut_selected(&mut self) -> Result<(), EditError> {
        let c = self.copied()?;
        self.lift_kept()?; // STRIALINKLONEMATE (SR10179): cut lifts without the unlink, so a paste re-pairs (file tail)
        self.clipboard = c; self.clip_from_reset(); // STRIACLIPBOARDSTALETRACK (SR9831): the copied tracks followed from here (file tail)
        Ok(())
    }
    /// The clipboard laid at the playhead on the selected track (see the block comment; ONE commit). STRIAPASTEINSERT (SR896): `mode` as `Timeline::paste_as` (None never overwrites, Insert ripples, Overwrite carves).
    pub fn paste_as(&mut self, mode: Option<crate::Mode>) -> Result<(), EditError> {
        let now = self.paste_tracks()?; // STRIACLIPBOARDSTALEPASTE (SR9846): each copied clip's track as it stands now, a gone one refuses (file tail)
        let t0 = now.iter().copied().min().ok_or(EditError::NoClip)?; // STRIACLIPBOARDSTALEPASTE (SR9846): the lowest copied track as it stands now (file tail)
        let a0 = self.clipboard.iter().map(|e| e.2.at).min().ok_or(EditError::NoClip)?;
        let base = self.selection.map_or(t0, |p| p.0);
        let items: Vec<(usize, crate::Kind, Clip)> = self.clipboard.iter().zip(&now).map(|(&(_, k, c), &t)| (t - t0 + base, k, Clip { at: c.at - a0 + self.playhead, ..c })).collect(); // STRIACLIPBOARDSTALEPASTE (SR9846): each item's track read from `now` (file tail)
        let tl = self.timeline.paste_as(&items, mode)?;
        let tl = if mode == Some(crate::Mode::Insert) { self.paste_retarget(tl, &items)? } else { tl }; // STRIAPASTEINSERTRETARGET (SR10183): the originals' transitions and crossfades back on the originals' cuts, never on a pasted one (file tail)
        let tl = self.paste_joins(tl, &items)?; // STRIACOPYPASTETRANS (SR10147): the recorded joins laid on the pasted cuts before the one commit (file tail)
        self.commit_landed(tl, &items.iter().map(|&(t, _, c)| (t, c.at)).collect::<Vec<_>>(), Some((items[0].0, items[0].2.at)), false)?; // STRIARESELECTMORE (SR9839): the one rebuild over the pasted items (file tail)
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

// ---- STRIAGAPCLOSE (LEDGER SR857): close-gaps / gap <n> from the editor through the one commit (named tail block) ----
// `close-gaps` closes every gap on the selected clip's track (`Timeline::close_gaps`, the leading gap included); `gap <n>`
// opens `n` ticks of gap at the playhead on that track (`Timeline::insert_gap`). They ride THE verb dispatch both faces call;
// each is ONE `commit` (one undo step), an equal value commits nothing, nothing selected is `EditError::NoClip`. After a
// `gap` that split a clip, the selected indices past it on that track step by one, so the selection follows its clip.
impl EditorState {
    /// Close every gap on the selected clip's track (one commit; no gap commits nothing).
    pub fn close_gaps(&mut self) -> Result<(), EditError> {
        let (track, _) = self.selection.ok_or(EditError::NoClip)?;
        let tl = self.timeline.close_gaps(track)?;
        if tl != self.timeline {
            self.commit(tl)?;
        }
        Ok(())
    }
    /// Open `n` ticks of gap at the playhead on the selected clip's track (one commit).
    pub fn insert_gap(&mut self, n: i64) -> Result<(), EditError> {
        let (track, _) = self.selection.ok_or(EditError::NoClip)?;
        let ph = self.playhead;
        let split = self.timeline.tracks.get(track).and_then(|t| t.clips.iter().position(|c| c.at < ph && ph < c.end()));
        let tl = self.timeline.insert_gap(track, ph, n)?;
        self.commit(tl)?;
        if let Some(s) = split {
            for p in self.set.iter_mut().chain(self.selection.iter_mut()).filter(|p| p.0 == track && p.1 > s) {
                p.1 += 1;
            }
        }
        Ok(())
    }
    /// The `close-gaps` / `gap <n>` words of [`EditorState::verb`]; `None` when `v` is neither.
    fn gap_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        if let Some(r) = self.gaps_keep_all_verb(v) { return Some(r); } if v.split_ascii_whitespace().eq(["close-gaps", "keep"]) { return Some(self.close_gaps_keep()); } if v.split_ascii_whitespace().eq(["close-gaps", "sync"]) { return Some(self.close_gaps_sync()); } if v.split_ascii_whitespace().eq(["close-gaps", "all"]) { return Some(self.close_gaps_all()); } if v.trim() == "gap" { let s = self.timeline.tb.from_ns(1_000_000_000).max(1); return Some(self.insert_gap(s)); } Some(match gap_words(v)? { // STRIAGAPSBLACK (SR909): a bare `gap` opens one second; STRIAGAPSALLTRACKS (SR929): `close-gaps all` (file tail); STRIAGAPSMORE (SR969): `close-gaps sync` (file tail); STRIAGAPSTHREE (SR9028): `close-gaps keep` (file tail); STRIAGAPSKEEPALL (SR9829): `close-gaps keep all` / `close-gaps keep sync` (file tail)
            None => self.close_gaps(),
            Some(n) => self.insert_gap(n),
        })
    }
}

/// `close-gaps` -> `Some(None)`, `gap <n>` (n an unsigned 32-bit count) -> `Some(Some(n))`; any other shape is not this verb.
fn gap_words(v: &str) -> Option<Option<i64>> {
    let mut w = v.split_ascii_whitespace();
    let n = match w.next()? {
        "close-gaps" => None,
        "gap" => Some(i64::from(w.next()?.parse::<u32>().ok()?)),
        _ => return None,
    };
    w.next().is_none().then_some(n)
}

// ---- STRIANUDGE (LEDGER SR855): the nudge by a count (named tail block) ----
// `nudge <d>` rides THE verb dispatch both faces call: the selection set moves `d` ticks (one tick is one frame) through
// [`EditorState::move_set`], the same op and ONE commit `nudge-` / `nudge+` take; a refusal leaves the state unchanged.

/// `nudge <d>` (signed, nonzero ticks) -> `d`; any other shape (`nudge 0`, `nudge x`, `nudge 1 2`) is not this verb.
pub fn nudge_words(v: &str) -> Option<i64> {
    let mut w = v.split_ascii_whitespace();
    if w.next() != Some("nudge") {
        return None;
    }
    let d = w.next()?.parse::<i64>().ok().filter(|&d| d != 0)?;
    w.next().is_none().then_some(d)
}

// ---- STRIATRACKADDREMOVE (LEDGER SR856): `track+` / `track-` through the one commit, the selection remapped (named tail block) ----
// The words ride THE verb dispatch both faces call. `track+ video` / `track+ audio` add an empty track at its canonical
// slot (`Timeline::insert_track`); `track- <ch>` removes the track its channel word names (`V`, `V2`..`V9`, `A`, `A1`..`A9`,
// the EDL's one channel parser), bare `track-` the primary selection's track, with its clips (`Timeline::remove_track`).
// Each is ONE `commit` (undo restores the whole timeline). The selection, the set and the selected transition carry a track
// index: they are remapped to the new layout BEFORE the commit (a removed track's entries are dropped), so `settle` checks
// the new layout. Refused by name: a tenth track of a kind `EditError::Tracks`; bare `track-` with nothing selected, or a
// channel word naming no track, `EditError::NoTrack`. Any other `track+` shape is not this verb.
impl EditorState {
    /// Add an empty track of `kind` at its canonical slot (one commit); later selected indices move up one track.
    pub fn add_track(&mut self, kind: crate::Kind) -> Result<(), EditError> {
        let slot = self.timeline.track_slot(kind);
        let tl = self.timeline.insert_track(kind)?;
        self.commit_track_map(tl, TrackMap::Insert(slot))?; // STRIATRACKOPMAP (SR9853): hold, remap, commit, tag on one road (file tail); STRIATRACKOPLOCKPICKS (SR9847): a refusal puts the picks back (file tail); STRIALOCKGUARDINDEX (SR9835): the guard pairs tracks through the insert (file tail); STRIATRACKSMORE (SR955): undo / redo remap the selection (file tail)
        Ok(())
    }
    /// Remove track `track` with its clips (one commit); its selected entries go, later ones move down one track.
    pub fn remove_track(&mut self, track: usize) -> Result<(), EditError> {
        let tl = self.timeline.remove_track(track)?;
        self.commit_track_map(tl, TrackMap::Remove(track))?; // STRIATRACKOPMAP (SR9853): hold, remap, commit, tag on one road (file tail); STRIATRACKOPLOCKPICKS (SR9847): a refusal puts the picks back (file tail); STRIALOCKGUARDINDEX (SR9835): a removed locked track is refused (file tail); STRIATRACKSMORE (SR955): undo / redo remap the selection (file tail)
        Ok(())
    }
    /// The track `track-` words name: `Some(Ok(index))`, `Some(Err(NoTrack))` for none, `None` when `v` is no `track-` word.
    /// A face reads it before the verb to name what went (the message line).
    pub fn track_minus_target(&self, v: &str) -> Option<Result<usize, EditError>> {
        let mut w = v.split_ascii_whitespace();
        if w.next() != Some("track-") {
            return None;
        }
        Some(match (w.next(), w.next()) {
            (None, _) => self.selection.map(|p| p.0).filter(|&t| t < self.timeline.tracks.len()).ok_or(EditError::NoTrack),
            (Some(ch), None) => edl::channel(ch).and_then(|(k, n)| self.timeline.track_of(k, n)).ok_or(EditError::NoTrack),
            _ => Err(EditError::NoTrack),
        })
    }
    /// Every held track index through `f` (`None`: dropped): the set, the primary, the selected transition.
    fn retrack(&mut self, f: impl Fn(usize) -> Option<usize>) {
        self.set = self.set.iter().filter_map(|&(t, i)| f(t).map(|t| (t, i))).collect();
        self.set.sort_unstable();
        self.selection = self.selection.and_then(|(t, i)| f(t).map(|t| (t, i)));
        self.transition = self.transition.and_then(|(t, i)| f(t).map(|t| (t, i))); self.target = self.target.and_then(&f); self.clip_from.iter_mut().for_each(|e| e.1 = e.1.and_then(&f)); // STRIATARGETHEADER (SR9215): the insert target moves with its track, gone with it (file tail); STRIACLIPBOARDSTALETRACK (SR9831): the clipboard's tracks move with them, gone with them (file tail)
    }
    /// The `track+` / `track-` words of [`EditorState::verb`]; `None` for any other word.
    fn tracks_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        if let Some(target) = self.track_minus_target(v) {
            return Some(target.and_then(|t| self.remove_track(t)));
        }
        match v {
            "track+ video" => Some(self.add_track(crate::Kind::Video)),
            "track+ audio" => Some(self.add_track(crate::Kind::Audio)),
            _ => None,
        }
    }
}

// ---- STRIATRACKGAIN (LEDGER SR864): `track-gain` on the selected clip's track through the one commit (named tail block) ----
// The word rides THE verb dispatch both faces call. RULE (SR837's): it acts on the SELECTED clip's track; with nothing
// selected it is refused `EditError::NoTrack`. `track-gain <dB>` sets the track's gain (SR838's `cdb_of`: decimal dB,
// rounded half away from zero), bare `track-gain` puts it back to unity (the stria-view button). A word that is not a
// number, an extra word, or a gain outside the clip range is refused `EditError::Gain`; the state stays. Each change is ONE
// `commit` (undo-able; it dirties the document, and `edl::write` saves it as `* UNA TGAIN`); the same gain commits nothing.
impl EditorState {
    /// The selected clip's track's gain set to `cdb` centi-dB (`Timeline::set_track_gain`, ONE commit; the same gain
    /// commits nothing).
    pub fn set_selected_track_gain(&mut self, cdb: i32) -> Result<(), EditError> {
        let (track, _) = self.selection.ok_or(EditError::NoTrack)?;
        self.set_track_gain_at(track, cdb) // STRIATRACKGAINTHREE (SR9024): the one mechanism (file tail)
    }
    /// The `track-gain` word of [`EditorState::verb`]; `None` for any other word.
    fn track_gain_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let mut w = v.split_ascii_whitespace();
        if w.next() != Some("track-gain") {
            return None;
        }
        if self.selection.is_none() {
            return Some(Err(EditError::NoTrack));
        }
        Some(match (w.next(), w.next()) {
            (None, _) => self.set_selected_track_gain(0),
            (Some(db), None) => cdb_of(db).map_or(Err(EditError::Gain), |cdb| self.set_selected_track_gain(cdb)),
            _ => Err(EditError::Gain),
        })
    }
}

#[cfg(test)]
mod striatrackgain_tests {
    use super::*;
    use crate::Kind;

    /// A1: A 0..20 at 0, A2: A 0..20 at 0; the clip on A2 selected.
    fn state() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        for _ in 0..2 {
            let t = tl.add_track(Kind::Audio);
            tl.tracks[t].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        }
        let mut st = EditorState::new(tl);
        st.select(1, 0).unwrap();
        st
    }

    /// M3: `track-gain -6` sets the selected clip's track (not the other, not the clip) in ONE undo step; the same value
    /// again pushes none; bare `track-gain` is unity; undo / redo walk it.
    #[test]
    fn striatrackgain_verb_sets_through_one_commit() {
        let mut st = state();
        let tl0 = st.timeline.clone();
        assert_eq!(st.verb("track-gain -6"), Some(Ok(())));
        assert_eq!((st.timeline.tracks[1].gain_cdb, st.timeline.tracks[0].gain_cdb, st.timeline.tracks[1].clips[0].gain_cdb), (-600, 0, 0));
        assert_eq!(st.undo_depth(), 1);
        assert_eq!(st.verb("track-gain -6.0"), Some(Ok(())));
        assert_eq!(st.undo_depth(), 1, "the same gain commits nothing");
        assert_eq!(st.verb("track-gain 2.5"), Some(Ok(())));
        assert_eq!((st.timeline.tracks[1].gain_cdb, st.undo_depth()), (250, 2));
        assert_eq!(st.verb("track-gain"), Some(Ok(())));
        assert_eq!((st.timeline.tracks[1].gain_cdb, st.undo_depth()), (0, 3));
        st.undo();
        assert_eq!(st.timeline.tracks[1].gain_cdb, 250);
        st.undo();
        st.undo();
        assert_eq!(st.timeline, tl0);
        st.redo();
        assert_eq!(st.timeline.tracks[1].gain_cdb, -600);
    }

    /// M3: each refusal by name, the state and the undo depth untouched.
    #[test]
    fn striatrackgain_verb_refusals() {
        let mut none = state();
        none.selection = None;
        let tl0 = none.timeline.clone();
        assert_eq!(none.verb("track-gain -6"), Some(Ok(())), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); assert!(none.undo());
        assert_eq!(none.verb("track-gain"), Some(Ok(())), "R136 (STRIANOSEL SR1338): bare track-gain takes the track of the clip under the playhead"); while none.undo() {}
        let mut st = state();
        for bad in ["track-gain x", "track-gain 1 2", "track-gain 30", "track-gain -145", "track-gain inf"] {
            assert_eq!(st.verb(bad), Some(Err(EditError::Gain)), "{bad}");
        }
        assert_eq!((&st.timeline, st.undo_depth(), &none.timeline), (&tl0, 0, &tl0));
        assert_eq!(st.verb("track-gainx"), None, "not this word");
    }
}

// ---- STRIACROP (LEDGER SR867): the selected clip's crop through the one commit (named tail block) ----
// `crop <l> <t> <r> <b>` (four integers, 1/1000 of the frame per side; `crop 0 0 0 0` clears) rides THE verb dispatch
// ([`EditorState::verb`]), so the host face, `stria-view --do crop:l:t:r:b` and the kernel Player's keys reach it. ONE
// `commit` of `Timeline::set_crop` (undo-able); the same crop again commits nothing. Refused: no clip selected
// `EditError::NoClip`; an audio clip `EditError::Kind`; bare `crop`, a wrong word count, a non-number or a crop keeping no
// picture `EditError::Crop`.
impl EditorState {
    /// The selected clip cropped by `crop` (one commit; the same crop again commits nothing).
    pub fn set_crop(&mut self, crop: crate::Crop) -> Result<(), EditError> {
        if self.set.len() > 1 { return self.crop_set(|_| crop); } let (track, idx) = self.selection.ok_or(EditError::NoClip)?; // STRIACROPFACE (SR900): a set of more than one clip crops through `crop_set` (file tail)
        let tl = self.timeline.set_crop(track, idx, crop)?;
        if tl == self.timeline {
            return Ok(());
        }
        self.commit(tl)?;
        Ok(())
    }
    /// The `crop` words of [`EditorState::verb`]; `None` when `v` is not a `crop` word.
    fn crop_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let mut w = v.split_ascii_whitespace();
        if w.next() != Some("crop") {
            return None;
        }
        let n: Vec<Option<u16>> = w.map(|x| x.parse().ok()).collect();
        Some(match n.as_slice() {
            [Some(l), Some(t), Some(r), Some(b)] => self.set_crop(crate::Crop { l: *l, t: *t, r: *r, b: *b }),
            _ => Err(EditError::Crop),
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
            self.commit(tl)?;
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
        self.commit(tl)?;
        Ok(())
    }
    /// Unlink the selected clips (one commit; none linked commits nothing).
    pub fn unlink_selected(&mut self) -> Result<(), EditError> {
        self.selection.ok_or(EditError::NoClip)?;
        if self.linked_count() == 0 { // STRIALINKNOTECOUNTUNLINK (SR9884): the one linked rule, SR9394's linked_count
            return Ok(());
        }
        let tl = self.timeline.set_group(&self.set, 0)?;
        self.commit(tl)?;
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

// ---- STRIACOLORLIFT (LEDGER SR869): the `color` word through the one commit (named tail block) ----
// `color <b> <c> <s>` (three integers in 1/1000, each -1000..=1000) grades the selected clip ([`crate::Grade`]) through
// `Timeline::set_grade` and the ONE `commit` (undo-able; `edl::write` saves it as `* UNA COLOR`); bare `color` clears it.
// It rides THE verb dispatch both faces call. Refused by name: no clip selected `EditError::NoClip`; a misshapen word or a
// value out of range `EditError::Grade`; a graded audio clip `EditError::Kind`. The same grade again commits nothing.
impl EditorState {
    /// The selected clip graded `g` (one commit; the same grade again commits nothing).
    pub fn set_grade(&mut self, g: crate::Grade) -> Result<(), EditError> {
        if self.set.len() > 1 { return self.grade_set(|_| g); } // STRIAGRADENEXT (SR992): `color` grades every video member of the set (file tail)
        let (track, idx) = self.selection.ok_or(EditError::NoClip)?;
        let c = self.selected().ok_or(EditError::NoClip)?;
        if c.grade == g {
            return Ok(());
        }
        let tl = self.timeline.set_grade(track, idx, g)?;
        self.commit(tl)?;
        Ok(())
    }
    /// The `color` words of [`EditorState::verb`]; `None` when `v` is not one.
    fn grade_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let mut w = v.split_ascii_whitespace();
        if w.next() != Some("color") {
            return None;
        }
        let n: Vec<&str> = w.collect();
        let vals: Option<Vec<i16>> = n.iter().map(|x| x.parse::<i16>().ok()).collect();
        Some(match (n.len(), vals) {
            (0, _) => self.set_grade(crate::Grade::IDENTITY),
            (3, Some(x)) => self.set_grade(crate::Grade { brightness: x[0], contrast: x[1], saturation: x[2] }),
            _ => Err(EditError::Grade),
        })
    }
}

// ---- STRIAPAN (LEDGER SR861): the clip's pan from the editor (named tail block) ----
// `pan <x>` (x a decimal in -1..=1, `round(x * 127)` as `Clip::pan_cq8`) rides THE verb dispatch both faces call: it sets the
// selected clip's pan through `Timeline::set_pan` and the ONE `commit` (one undo step; the same pan again commits nothing).
// Refused by name: no clip selected `EditError::NoClip`. A malformed word (`pan`, `pan 2`, `pan x`, extra words) is not this
// verb (`None`), the `slip` / `mark` parsers' rule.
impl EditorState {
    /// The selected clip's pan set to `pan_cq8` (one commit; the same pan again commits nothing).
    pub fn set_selected_pan(&mut self, pan_cq8: i8) -> Result<(), EditError> {
        if self.set.len() > 1 { return self.pan_whole_set(pan_cq8); } if let Some(r) = self.pankey_write(pan_cq8) { return r; } let (track, idx) = self.selection.ok_or(EditError::NoClip)?; // STRIAPANAUTOWRITE (SR9084): a keyed clip's pan writes the point at the playhead (file tail); STRIAPANMORE (SR959): a set of more than one pans its audio clips (file tail)
        let c = self.selected().ok_or(EditError::NoClip)?;
        if c.pan_cq8 == pan_cq8 {
            return Ok(());
        }
        let tl = self.timeline.set_pan(track, idx, pan_cq8)?;
        self.commit(tl)?;
        Ok(())
    }
    /// The `pan <x>` word of [`EditorState::verb`]; `None` when `v` is not that shape.
    fn pan_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        pan_words(v).or_else(|| self.pan_step(v)).map(|p| self.set_selected_pan(p)) // STRIAPANFACE (SR897): and the face's `pan` / `pan-` / `pan+` (file tail)
    }
}

/// `pan <x>` with `x` a finite decimal in -1..=1 -> `round(x * 127)`; any other shape is not this verb.
fn pan_words(v: &str) -> Option<i8> {
    if let Some(p) = pan_side_words(v) { return Some(p); } let mut w = v.split_ascii_whitespace(); // STRIAPANSET (SR9158): `C`, `L [<p>]`, `R [<p>]`, `<n>%` (file tail)
    if w.next() != Some("pan") {
        return None;
    }
    let x = w.next()?.parse::<f64>().ok().filter(|x| (-1.0..=1.0).contains(x))?;
    w.next().is_none().then_some(math_core::round(x * 127.0) as i8)
}

// ---- STRIATRACKREORDER (LEDGER SR877): track-up / track-down through the one commit (named tail block) ----
// `track-up` / `track-down` ride THE verb dispatch both faces call: the selected clip's track swaps with its nearest
// same-kind neighbour (`Timeline::swap_track`; up = toward row 0 on screen = down in the video composite) as ONE `commit`
// (undo-able, it dirties the document). The selection, the set and the selected transition carry track indices that
// `settle` only bounds-checks, so `retrack_swap` remaps them BEFORE the commit: the selection follows its clip. FOLD NOTE:
// SR856's `EditorState::retrack` remaps the same indices; ONE fn since STRIATRACKOPMAP (SR9853): `retrack_swap` is gone.
// Refused by name: no clip selected `EditError::NoClip`, no same-kind track that way `EditError::NoTrack`.
impl EditorState {
    /// The selected clip's track swapped with its same-kind neighbour above (`up`) or below (one commit).
    pub fn move_track(&mut self, up: bool) -> Result<(), EditError> {
        let (track, _) = self.selection.ok_or(EditError::NoClip)?;
        let j = self.timeline.track_neighbour(track, up)?;
        let tl = self.timeline.swap_track(track, up)?;
        self.commit_track_map(tl, TrackMap::Swap(track, j))?; // STRIATRACKOPMAP (SR9853): hold, remap, commit, tag on one road (file tail); STRIATRACKOPLOCKPICKS (SR9847): a refusal puts the picks back; STRIALOCKGUARDINDEX (SR9835): the guard pairs tracks through the swap (file tail)
        Ok(())
    }
    /// The `track-up` / `track-down` words of [`EditorState::verb`]; `None` for any other word.
    fn track_order_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        match v {
            "track-up" => Some(self.move_track(true)),
            "track-down" => Some(self.move_track(false)),
            _ => None,
        }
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

// ---- STRIAMARKERRENAME (LEDGER SR895): rename the playhead's marker / remove every marker through the one commit (named tail block) ----
// `mark <name>` on a tick that already holds a marker RENAMES it (SR835 refused it); bare `mark` there is still refused (a
// default `M<n>` would erase a chosen name). `unmark all` removes every marker. Each is ONE `commit` (one undo step; the
// document dirty; `edl::write` keeps the new name in its `* UNA MARKER` line). Refused by name, no commit:
// `EditError::Marker` for a rename to the name it already carries (or no marker there) and for `unmark all` with none.

impl EditorState {
    /// The marker at the playhead renamed `name`: ONE commit. Refused: no marker there, or it is already `name`
    /// (`EditError::Marker`).
    pub fn rename_marker(&mut self, name: &str) -> Result<(), EditError> {
        let tl = self.timeline.rename_marker(self.playhead, name).ok_or(EditError::Marker)?;
        self.commit(tl)?;
        Ok(())
    }
    /// Every marker removed: ONE commit. Refused: no marker (`EditError::Marker`).
    pub fn unmark_all(&mut self) -> Result<(), EditError> {
        let tl = self.timeline.unmark_all().ok_or(EditError::Marker)?;
        self.commit(tl)?;
        Ok(())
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

// ---- STRIAGRADEFACE (LEDGER SR899): the grade step words (named tail block) ----
// `bright-` / `bright+`, `contrast-` / `contrast+`, `sat-` / `sat+` step the selected clip's brightness / contrast /
// saturation by [`GRADE_STEP`] (1/1000) through SR869's `EditorState::set_grade` (ONE commit per press). Refused by name:
// nothing selected `EditError::NoClip`; a step past -1000..=1000 `EditError::Grade` (validate; not clamped); an audio
// clip `EditError::Kind`. The face's buttons fire these words (stria `nle_face::VERBS`).

/// The step of one grade word, in 1/1000.
pub const GRADE_STEP: i16 = 50;

impl EditorState {
    /// The grade step words of [`EditorState::verb`]; `None` when `v` is not one.
    fn grade_step_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let (field, d) = match v {
            "bright-" => (0, -GRADE_STEP),
            "bright+" => (0, GRADE_STEP),
            "contrast-" => (1, -GRADE_STEP),
            "contrast+" => (1, GRADE_STEP),
            "sat-" => (2, -GRADE_STEP),
            "sat+" => (2, GRADE_STEP),
            _ => return None,
        };
        let Some(c) = self.selected() else { return Some(Err(EditError::NoClip)) };
        let mut g = c.grade;
        let f = match field {
            0 => &mut g.brightness,
            1 => &mut g.contrast,
            _ => &mut g.saturation,
        };
        *f = f.saturating_add(d);
        Some(self.grade_step_to(g)) // STRIAGRADENEXT (SR992): a set steps every video member by the same delta (file tail)
    }
}

// ---- STRIAGRADENEXT (LEDGER SR992): the grade over the selection set (named tail block) ----
// NLE-GRADE-SET: with more than one clip selected (NLE2c's `set`), `color b c s` grades every VIDEO member to that grade
// and a step word moves every video member by the primary's step (the same delta, relative), each through SR869's
// `Timeline::set_grade` on one clone and ONE `commit` (one undo step). Audio members are skipped (none left:
// `EditError::Kind`); a member stepped past -1000..=1000 refuses the whole edit (`EditError::Grade`, not clamped); nothing
// changed commits nothing. A set of one keeps SR869 / SR899's primary road unchanged.
impl EditorState {
    /// Every video member of the set graded `f(its grade)`, ONE commit (see the block head).
    fn grade_set(&mut self, f: impl Fn(crate::Grade) -> crate::Grade) -> Result<(), EditError> {
        self.selection.ok_or(EditError::NoClip)?;
        let tl = &self.timeline;
        let picks: Vec<(usize, usize, crate::Grade)> = self
            .set
            .iter()
            .filter(|&&(t, i)| tl.tracks.get(t).is_some_and(|tr| tr.kind == crate::Kind::Video && i < tr.clips.len()))
            .map(|&(t, i)| (t, i, f(tl.tracks[t].clips[i].grade)))
            .collect();
        if picks.is_empty() {
            return Err(EditError::Kind);
        }
        if picks.iter().all(|&(t, i, g)| tl.tracks[t].clips[i].grade == g) {
            return Ok(());
        }
        let mut next = self.timeline.clone();
        for &(t, i, g) in &picks {
            next = next.set_grade(t, i, g)?;
        }
        self.commit(next)?;
        Ok(())
    }
    /// A step word's grade `g` (the primary's stepped): one clip through `set_grade`, a set through [`grade_shift`].
    pub(crate) fn grade_step_to(&mut self, g: crate::Grade) -> Result<(), EditError> { // STRIAGRADESLIDER (SR9986): view.rs `GradeDrag::finish` commits through it too
        if self.set.len() <= 1 {
            return self.set_grade(g);
        }
        let was = self.selected().map_or(g, |c| c.grade);
        self.grade_set(|o| grade_shift(o, was, g))
    }
}

/// `o` moved by `to - was`, field by field (saturating; the range is `validate`'s to refuse).
fn grade_shift(o: crate::Grade, was: crate::Grade, to: crate::Grade) -> crate::Grade {
    crate::Grade {
        brightness: o.brightness.saturating_add(to.brightness.saturating_sub(was.brightness)),
        contrast: o.contrast.saturating_add(to.contrast.saturating_sub(was.contrast)),
        saturation: o.saturation.saturating_add(to.saturation.saturating_sub(was.saturation)),
    }
}

// ---- STRIAAUTOSAVE (LEDGER SR883): a whole timeline restored through the one commit (named tail block) ----
// The host face's `recover` word applies the document's autosave (`<stem>.autosave.edl`, parsed by `edl::parse`) as ONE
// edit: the current timeline goes on the undo stack, so `undo` returns to the document as opened.

impl EditorState {
    /// Replace the timeline with `tl` through [`EditorState::commit`] (one undo step); false, and nothing pushed, when
    /// `tl` is the current timeline or the lock refuses it.
    pub fn restore(&mut self, tl: Timeline) -> bool {
        self.restore_result(tl) == Ok(true) // STRIARESTORELOCK (SR9836): false on the lock refusal too; the face reads `restore_result` (file tail)
    }
}

// ---- STRIAUNDOHISTORY (LEDGER SR876): op names on the undo entries and the history line (named tail block) ----
// The undo stack holds whole-timeline snapshots and no op name; [`UndoNames`] is its parallel stack of words, moved at the
// stack's three mutation sites (`commit` pushes, `undo` / `redo` move the top entry across), so it stays in lockstep through
// the UNDO_MAX cap and through every commit road. The word is known in ONE place, a verb call: the public
// [`EditorState::verb`] arms it, runs the dispatch (`verb_unnamed`), disarms; `commit` takes the armed word (a second
// commit in one call is unnamed). The OUTERMOST armed word wins (a face word that calls this dispatch keeps its own word).
// A commit outside any verb (a drag's `Drag::finish`, a direct method call) is an unnamed step. Bounded: at most UNDO_MAX
// entries across both stacks, each word clipped to [`WORD_MAX`] bytes on a char boundary.

/// How many entries the history line lists (newest first).
pub const HISTORY_N: usize = 10;
/// The longest word kept on an undo entry (bytes; clipped on a char boundary).
pub const WORD_MAX: usize = 32; // STRIAHISTORYNAMES (SR9106): a counted word with its amount reads whole (`drag move -1000 (3 clips)`)

/// The words of the undo and redo entries (`None`: an unnamed step), and the word armed by the running verb call.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct UndoNames {
    undo: Vec<Option<alloc::string::String>>,
    redo: Vec<Option<alloc::string::String>>,
    word: Option<alloc::string::String>,
}

impl UndoNames {
    /// `commit` pushed a snapshot: the armed word (taken) names it; the same cap; the redo words go with the redo stack.
    fn pushed(&mut self) {
        let w = self.word.take();
        self.undo.push(w);
        if self.undo.len() > UNDO_MAX {
            self.undo.remove(0);
        }
        self.redo.clear();
    }
    /// `undo` moved the top snapshot to the redo stack.
    fn undone(&mut self) {
        let w = self.undo.pop().flatten();
        self.redo.push(w);
    }
    /// `redo` moved the top snapshot back to the undo stack.
    fn redone(&mut self) {
        let w = self.redo.pop().flatten();
        self.undo.push(w);
    }
}

/// `v` clipped to [`WORD_MAX`] bytes on a char boundary.
fn clip_word(v: &str) -> alloc::string::String {
    let mut n = v.len().min(WORD_MAX);
    while !v.is_char_boundary(n) {
        n -= 1;
    }
    alloc::string::String::from(&v[..n])
}

impl EditorState {
    /// THE verb dispatch both faces call (see `verb_unnamed`), with `v` armed as the name of any undo step it commits.
    pub fn verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let v = spelled(v); // STRIAHOSTROADS E (SR1354): a one-token spelling is its form, named and refused as it (file tail)
        let armed = self.arm_word(v);
        let r = self.nosel(v); // STRIANOSEL (SR1338, R136): the nothing-selected rule, else the arm as before (file tail)
        self.disarm_word(armed);
        r
    }
    /// Arm `v` as the next commit's name; false (nothing armed) when a word is already armed (the outer word wins).
    pub fn arm_word(&mut self, v: &str) -> bool {
        self.acted = None; // STRIANOSEL (SR1338): a new word has acted on nothing yet
        if self.hist.word.is_some() {
            return false;
        }
        let Some(w) = self.nosel_armed(v) else { return false }; self.hist.word = Some(clip_word(&w)); // STRIANOSEL (SR1338): `entry_word` + `counted_word` read with the clip a nothing-selected word will act on lent, its name appended (file tail `nosel_armed`); // STRIAHISTORYRIPPLE (SR9072): a set edit's word carries its clip count (file tail); STRIAHISTORYNAMES (SR9106): the word names what it commits, a bare cycle arms nothing (file tail)
        true
    }
    /// Drop the armed word when this caller armed it ([`EditorState::arm_word`]'s result).
    pub fn disarm_word(&mut self, armed: bool) {
        if armed {
            self.hist.word = None;
        }
    }
    /// The top `n` undo entries, newest first: `(stack position, oldest kept = 1; its word, None when unnamed)`.
    pub fn history(&self, n: usize) -> Vec<(usize, Option<&str>)> {
        let depth = self.undo.len();
        let names = &self.hist.undo;
        (0..n.min(depth))
            .map(|k| (depth - k, names.len().checked_sub(k + 1).and_then(|j| names[j].as_deref())))
            .collect()
    }
    /// The message line: `history: 3 split | 2 (unnamed) | 1 mark in` (the top `n`, newest first), or
    /// `history: nothing to undo`.
    pub fn history_line(&self, n: usize) -> alloc::string::String {
        let h = self.history(n);
        if h.is_empty() {
            return alloc::string::String::from("history: nothing to undo");
        }
        let items: Vec<alloc::string::String> = h.iter().map(|&(i, w)| alloc::format!("{i} {}", w.unwrap_or("(unnamed)"))).collect();
        alloc::format!("history: {}", items.join(" | "))
    }
}

// ---- STRIAFREEZEFRAME (LEDGER SR880): `freeze` holds the playhead's frame for FREEZE_SECS as ONE commit (named tail block) ----
impl EditorState {
    /// Hold the frame the preview shows at the playhead for `ticks` ticks through `Timeline::freeze` (a rated one-tick clip
    /// laid by `place` Insert; STRIAFREEZELEN (SR916): `all` lays it through `Timeline::freeze_all`, every other track
    /// rippled by the same length): ONE commit, so undo restores the whole pre-op timeline; the hold is selected. The op's
    /// refusals (`Empty`, `NoClip`, `Rate`, `Hold`, `Transition`, ...) leave the state.
    pub fn freeze(&mut self, ticks: i64, all: bool) -> Result<(), EditError> {
        let ph = self.playhead;
        let (tl, track) = if all { self.timeline.freeze_all(ph, ticks)? } else { self.timeline.freeze(ph, ticks)? };
        self.commit(tl)?;
        let _ = self.select_at(track, ph);
        Ok(())
    }
    /// STRIAFREEZEFRAME: the `freeze` word (`None` for any other word); STRIAFREEZELEN (SR916): and `freeze-all`, each with an
    /// optional length ([`freeze_words`]).
    fn freeze_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        freeze_words(v, self.timeline.fps()).map(|w| w.and_then(|(n, all)| self.freeze(n, all)))
    }
}

// ---- STRIAPANFACE (LEDGER SR897): the face's pan words — centre and a step of 1/8 on the eighth grid (named tail block) ----
// `pan` centres the selected clip; `pan-` / `pan+` step it one eighth of the swing left / right on the grid
// `round(k * 127 / 8)`, k in -8..=8 (0, 16, 32, 48, 64, 79, 95, 111, 127: the values `pan 0.125` ... `pan 1` give). An
// off-grid pan steps from its nearest grid point. At a hard end the step repeats the value (Ok, no commit). All ride
// SR861's `set_selected_pan` and its ONE `commit`; with nothing selected it refuses `EditError::NoClip`.
impl EditorState {
    /// The pan the word `v` sets (`pan`, `pan-`, `pan+`); `None` for any other word.
    fn pan_step(&self, v: &str) -> Option<i8> {
        let d: i32 = match v {
            "pan" => return Some(0),
            "pan-" => -1,
            "pan+" => 1,
            _ => return None,
        };
        let cur = self.selected().map_or(0, |c| c.pan_at(self.playhead)) as i32; // STRIAPANAUTOWRITE (SR9084): step from the pan shown at the playhead
        let m = cur * 8;
        let k = ((m + m.signum() * 63) / 127 + d).clamp(-8, 8);
        let n = k * 127;
        Some(((n + n.signum() * 4) / 8) as i8)
    }
}

// ---- STRIACROPFACE (LEDGER SR900): the crop words and the crop over the whole selection set (named tail block) ----
// SR867's crop reaches the face: bare `crop` clears it, `crop-l+` / `crop-l-` (and `t`, `r`, `b`) step one side by
// [`CROP_STEP`] (1/1000 of the frame; a minus stops at 0). Every crop word, and `crop <l> <t> <r> <b>` on a set of more than
// one clip (through [`EditorState::set_crop`]), acts on the whole selection SET by [`EditorState::crop_set`], the shape of
// SR853's `gain_set`: `Timeline::set_crop` (its own refusals) folded over every VIDEO clip of `set` into ONE `commit`; the
// set's audio clips are skipped (a crop has no audio meaning), a set with no video clip is `EditError::Kind`, any clip
// refused refuses the whole edit and leaves the state, and an edit changing no clip commits nothing.
/// STRIACROPFACE (SR900): one press of a `crop-<side>±` word, 1/1000 of the frame.
pub const CROP_STEP: u16 = 10;

impl EditorState {
    /// Every selected video clip's crop set to `crop(its own crop)` (ONE commit; refused whole; no change commits nothing;
    /// audio clips of the set skipped; no video clip in the set `EditError::Kind`).
    pub fn crop_set(&mut self, crop: impl Fn(crate::Crop) -> crate::Crop) -> Result<(), EditError> {
        self.selection.ok_or(EditError::NoClip)?;
        let mut tl = self.timeline.clone();
        let (mut video, mut changed) = (false, false);
        for &(t, i) in &self.set {
            if tl.tracks.get(t).ok_or(EditError::NoTrack)?.kind != crate::Kind::Video {
                continue;
            }
            video = true;
            let c = tl.tracks[t].clips.get(i).copied().ok_or(EditError::NoClip)?;
            let k = crop(c.crop);
            if k != c.crop {
                tl = tl.set_crop(t, i, k)?;
                changed = true;
            }
        }
        if !video {
            return Err(EditError::Kind);
        }
        if changed {
            self.commit(tl)?;
        }
        Ok(())
    }
    /// The face's crop words of [`EditorState::verb`] (bare `crop`, `crop-[ltrb][+-]`); `None` when `v` is none of them.
    fn crop_face_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        if v == "crop" {
            return Some(self.crop_set(|_| crate::Crop::NONE));
        }
        let (side, plus) = match v.strip_prefix("crop-")?.as_bytes() {
            [s @ (b'l' | b't' | b'r' | b'b'), g @ (b'+' | b'-')] => (*s, *g == b'+'),
            _ => return None,
        };
        Some(self.crop_set(|c| crop_step(c, side, plus)))
    }
}

/// STRIACROPFACE: `c` with side `side` (`b'l'`, `b't'`, `b'r'`, `b'b'`) one [`CROP_STEP`] wider (`plus`) or narrower (stops
/// at 0); a step keeping no picture is refused by `Timeline::set_crop`.
fn crop_step(c: crate::Crop, side: u8, plus: bool) -> crate::Crop {
    let f = |x: u16| if plus { x.saturating_add(CROP_STEP) } else { x.saturating_sub(CROP_STEP) };
    let mut c = c;
    match side {
        b'l' => c.l = f(c.l),
        b't' => c.t = f(c.t),
        b'r' => c.r = f(c.r),
        _ => c.b = f(c.b),
    }
    c
}

#[cfg(test)]
mod striacropface_tests {
    use super::*;
    use crate::{Crop, Kind};

    /// V1: A 0..10 at 0, B 0..10 at 10, C 0..10 at 20; A1: A 0..20 at 0. The set: V1's A, V1's C and A1's clip (primary: the last `select_add`).
    fn state() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 10, 10), Clip::new(a, 10, 20, 20)];
        tl.tracks[1].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        let mut st = EditorState::new(tl);
        st.select(0, 0).unwrap();
        st.select_add(0, 2).unwrap();
        st.select_add(1, 0).unwrap();
        st
    }
    fn crops(st: &EditorState) -> [Crop; 3] {
        let c = |i: usize| st.timeline.tracks[0].clips[i].crop;
        [c(0), c(1), c(2)]
    }

    #[test]
    fn striacropface_steps_and_clear_over_the_set_one_commit() {
        let mut st = state();
        let l = Crop { l: CROP_STEP, t: 0, r: 0, b: 0 };
        assert_eq!(st.verb("crop-l+"), Some(Ok(())));
        assert_eq!(crops(&st), [l, Crop::NONE, l], "every selected video clip; the unselected B stays");
        assert_eq!(st.timeline.tracks[1].clips[0].crop, Crop::NONE, "the audio clip skipped");
        assert_eq!(st.undo_depth(), 1, "ONE commit for the whole set");
        assert_eq!((st.selection, st.set.clone()), (Some((1, 0)), alloc::vec![(0, 0), (0, 2), (1, 0)])); // SR9837 round seven (d1): `select_add` makes the added clip the primary (L203, every era), so the fixture's primary is A1's clip (1, 0); the assert still says the crop moves neither the primary nor the set
        assert_eq!(st.verb("crop-l-"), Some(Ok(())));
        assert_eq!(st.verb("crop-l-"), Some(Ok(())));
        assert_eq!((crops(&st)[0], st.undo_depth()), (Crop::NONE, 2), "a minus stops at 0 and commits nothing more");
        assert_eq!(st.verb("crop-b+"), Some(Ok(())));
        assert_eq!(crops(&st)[2], Crop { l: 0, t: 0, r: 0, b: CROP_STEP });
        assert_eq!(st.verb("crop"), Some(Ok(())));
        assert_eq!((crops(&st), st.undo_depth()), ([Crop::NONE; 3], 4));
        assert_eq!(st.verb("crop"), Some(Ok(())));
        assert_eq!(st.undo_depth(), 4, "already clear: no step");
        assert!(st.undo());
        assert_eq!(crops(&st)[0], Crop { l: 0, t: 0, r: 0, b: CROP_STEP });
        assert_eq!(st.verb("crop-x+"), None);
        assert_eq!(st.verb("crop-l"), None);
        st.deselect();
        let ph = st.playhead; st.playhead = st.timeline.end() + 10; // NOSEL-VERBS-ALL NV3 (SR1391): measured where nothing is under the playhead (at the old playhead the word now acts on the clip there)
        assert_eq!(st.verb("crop"), Some(Err(EditError::NothingUnder)));
        st.playhead = ph;
        assert_eq!(st.verb("crop-t+"), Some(Ok(())), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); assert!(st.undo());
    }

    #[test]
    fn striacropface_set_crop_refusals_refuse_the_whole_set() {
        let mut st = state();
        assert_eq!(st.verb("crop 250 0 250 0"), Some(Ok(())));
        let c = Crop { l: 250, t: 0, r: 250, b: 0 };
        assert_eq!((crops(&st), st.undo_depth()), ([c, Crop::NONE, c], 1), "`crop l t r b` over the set");
        assert_eq!(st.verb("crop 600 0 400 0"), Some(Err(EditError::Crop)));
        let before = st.timeline.clone();
        st.timeline = st.timeline.set_crop(0, 2, Crop { l: 250, t: 0, r: 745, b: 0 }).unwrap();
        let before2 = st.timeline.clone();
        assert_eq!(st.verb("crop-r+"), Some(Err(EditError::Crop)), "C would keep no picture");
        assert_eq!(st.timeline, before2, "refused whole: A did not step either");
        st.timeline = before;
        st.select(1, 0).unwrap();
        assert_eq!(st.verb("crop"), Some(Err(EditError::Kind)), "an audio-only set");
        assert_eq!(st.undo_depth(), 1);
    }
}

// ---- STRIAPOSITIONSCALE (LEDGER SR879): the selected clip's position / scale through the one commit (named tail block) ----
// `pip` (the bottom-right quarter, [`crate::Xform::PIP`]), `pip off` (the whole frame), `pip <x> <y>` (the top-left, the
// scale kept) and `scale <s>` (the scale, the top-left kept), each in 1/1000 of the frame, ride THE verb dispatch
// ([`EditorState::verb`]), so the host face, `stria-view --do pip:x:y` / `scale:s` and the kernel Player's keys reach
// them. ONE `commit` of `Timeline::set_xform` (undo-able); the same placement again commits nothing. Refused: no clip
// selected `EditError::NoClip`; an audio clip `EditError::Kind`; a malformed word or a rect off the frame `EditError::Xform`.
impl EditorState {
    /// The selected clip placed by `xf` (one commit; the same placement again commits nothing).
    pub fn set_xform(&mut self, xf: crate::Xform) -> Result<(), EditError> {
        if let Some(r) = self.xkey_set(xf) { return r; } let (track, idx) = self.selection.ok_or(EditError::NoClip)?; // STRIAXFORMKEYS (SR9049): a keyed clip's placement word edits the point at the playhead (file tail)
        let tl = self.timeline.set_xform(track, idx, xf)?;
        if tl == self.timeline {
            return Ok(());
        }
        self.commit(tl)?;
        Ok(())
    }
    /// The `pip` / `scale` words of [`EditorState::verb`]; `None` when `v` is neither.
    fn xform_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        if let Some(r) = self.xform_preset_verb(v) { return Some(r); } let w: Vec<&str> = v.split_ascii_whitespace().collect(); // STRIAXFORMPRESETS (SR938): `pip tl|tr|bl|br`, `scale-` / `scale+` (file tail)
        let (Some(&word), args) = (w.first(), w.get(1..).unwrap_or(&[])) else { return None };
        if word != "pip" && word != "scale" {
            return None;
        }
        let Some(cur) = self.selected().map(|c| c.xform_at(self.playhead)) else { return Some(Err(EditError::NoClip)) };
        let n: Vec<Option<u16>> = args.iter().map(|x| x.parse().ok()).collect();
        let xf = match (word, args, n.as_slice()) {
            ("pip", [], _) => crate::Xform::PIP,
            ("pip", ["off"], _) => crate::Xform::NONE,
            ("pip", _, [Some(x), Some(y)]) => crate::Xform { x: *x, y: *y, ..cur },
            ("scale", _, [Some(s)]) => crate::Xform { s: *s, ..cur },
            _ => return Some(Err(EditError::Xform)),
        };
        Some(self.set_xform(xf))
    }
}

// ---- STRIAFADESET (LEDGER SR906): fades over the whole selection (named tail block) ----
// SR838's `fade-in` / `fade-out` words act on every clip of NLE2c's `set`, in the shape of SR853's `gain_set`:
// [`EditorState::fades_set`] folds the existing per-clip `Timeline::set_fades` (its own `validate`) over the set and lands
// ONE `commit`; any clip refused (`EditError::Fade`) refuses the whole edit. The bare forms are playhead-relative PER CLIP:
// a clip the playhead is on (`at <= playhead <= end`) fades to it, a clip the playhead is not on is SKIPPED, and a word
// with the playhead on NO clip of the set is refused `EditError::Fade` (so a one-clip set behaves as SR838's did).
impl EditorState {
    /// Every selected clip's fades set to `fades(the clip)` (`None` skips that clip). ONE commit; refused whole; no clip
    /// taken refuses `EditError::Fade`; no change commits nothing.
    pub fn fades_set(&mut self, fades: impl Fn(Clip) -> Option<(i64, i64)>) -> Result<(), EditError> {
        self.selection.ok_or(EditError::NoClip)?;
        let mut tl = self.timeline.clone();
        let (mut any, mut changed) = (false, false);
        for &(t, i) in &self.set {
            let c = tl.tracks.get(t).and_then(|tr| tr.clips.get(i)).copied().ok_or(EditError::NoClip)?;
            let Some((fi, fo)) = fades(c) else { continue };
            any = true;
            if (fi, fo) != (c.fade_in, c.fade_out) {
                tl = tl.set_fades(t, i, fi, fo)?;
                changed = true;
            }
        }
        if !any {
            return Err(EditError::Fade);
        }
        if changed {
            self.commit(tl)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod striafadeset_tests {
    use super::*;
    use crate::Kind;

    /// V1: A 0..10 at 0, B 0..10 at 10; A1: A 0..20 at 0. The set: V1's B (primary, 10 ticks at 10) and A1's clip (20 at 0).
    fn state() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 10, 10)];
        tl.tracks[1].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        let mut st = EditorState::new(tl);
        st.select(1, 0).unwrap();
        st.select_add(0, 1).unwrap();
        st
    }
    fn fades(st: &EditorState) -> [(i64, i64); 3] {
        let f = |t: usize, i: usize| (st.timeline.tracks[t].clips[i].fade_in, st.timeline.tracks[t].clips[i].fade_out);
        [f(0, 0), f(0, 1), f(1, 0)]
    }

    #[test]
    fn striafadeset_numeric_fades_every_clip_of_the_set_one_commit() {
        let mut st = state();
        let tl0 = st.timeline.clone();
        assert_eq!(st.verb("fade-in 4"), Some(Ok(())));
        assert_eq!(fades(&st), [(0, 0), (4, 0), (4, 0)], "both selected clips; the unselected clip stays");
        assert_eq!(st.undo_depth(), 1, "ONE commit for the whole set");
        assert_eq!(st.verb("fade-out 3"), Some(Ok(())));
        assert_eq!(fades(&st), [(0, 0), (4, 3), (4, 3)], "each keeps its own fade-in");
        assert_eq!(st.undo_depth(), 2);
        assert_eq!(st.verb("fade-out 3"), Some(Ok(())));
        assert_eq!(st.undo_depth(), 2, "the same fades commit nothing");
        assert_eq!((st.selection, st.set.clone()), (Some((0, 1)), alloc::vec![(0, 1), (1, 0)]));
        assert_eq!(edl::parse(&edl::write(&st.timeline, "T").unwrap(), 25).unwrap(), st.timeline, "the EDL carries every fade");
        assert!(st.undo() && st.undo());
        assert_eq!(st.timeline, tl0, "one undo per word");
    }

    #[test]
    fn striafadeset_numeric_fade_refused_whole() {
        let mut st = state();
        let tl0 = st.timeline.clone();
        assert_eq!(st.verb("fade-in 15"), Some(Err(EditError::Fade)), "longer than B (10 ticks), not than A1's clip (20)");
        assert_eq!((&st.timeline, st.undo_depth()), (&tl0, 0), "nothing of the set changed");
    }

    #[test]
    fn striafadeset_bare_fade_skips_clips_off_the_playhead() {
        let mut st = state();
        st.seek(15); // on B [10,20] and on A1's clip [0,20]
        assert_eq!(st.verb("fade-in"), Some(Ok(())));
        assert_eq!(fades(&st), [(0, 0), (5, 0), (15, 0)], "each clip fades to the playhead from its own start");
        assert_eq!(st.undo_depth(), 1);
        st.seek(5); // on A1's clip only: B is skipped
        assert_eq!(st.verb("fade-out"), Some(Err(EditError::Fade)), "A1's clip would be 15 + 15 > 20: refused whole");
        assert_eq!((fades(&st), st.undo_depth()), ([(0, 0), (5, 0), (15, 0)], 1));
        assert_eq!(st.verb("fade-in 0"), Some(Ok(())));
        assert_eq!(st.verb("fade-out"), Some(Ok(())));
        assert_eq!(fades(&st), [(0, 0), (0, 0), (0, 15)], "B, off the playhead, skipped");
        assert_eq!(st.undo_depth(), 3);
        st.select(0, 0).unwrap(); // the set is V1's A [0,10] alone
        st.seek(15); // on no clip of the set
        assert_eq!(st.verb("fade-in"), Some(Err(EditError::Fade)), "a one-clip set off the playhead: refused, as SR838's");
        assert_eq!(st.undo_depth(), 3, "refused: no commit");
        st.deselect();
        let ph = st.playhead; st.playhead = st.timeline.end() + 10; // NOSEL-VERBS-ALL NV3 (SR1391): measured where nothing is under the playhead (at the old playhead the word now acts on the clip there)
        assert_eq!(st.verb("fade-in"), Some(Err(EditError::NothingUnder)));
        st.playhead = ph;
        assert_eq!(st.fades_set(|k| Some((k.fade_in, k.fade_out))), Err(EditError::NoClip));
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
            Jump::Marker => self.marker_jump_targets(), // STRIAMARKERRANGES (SR9052): a range end is a target too (file tail)
        }
    }
    /// The playhead to the first target after it (`forward`, at most `timeline.end()`) or the last target before it,
    /// through `seek`. False when there is none (the playhead stays).
    pub fn jump(&mut self, j: Jump, forward: bool) -> bool {
        let (ph, end) = (self.playhead, self.jump_end()); // STRIAMARKERPICK (SR9511): the jump's ONE landing limit (file tail)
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

// ---- STRIAINSERTMARKS (LEDGER SR905): three-point editing into the marked record range; the malformed insert shapes refused by name (named tail block) ----
// `insert-marked` / `overwrite-marked` lay the SELECTED clip's source into the timeline's in / out marks (the export
// range, `Timeline::marks`): the record range's length wins, the source range is taken from the selected clip's in point
// for that length, laid on its track at the in mark through SR852's `place_at_playhead` (`Timeline::place`, the ONE
// `commit`). Refused by name: a mark unset `EditError::NoMarks`, nothing selected `EditError::NoClip`, a source shorter
// than the range `EditError::OutOfSource` (`Timeline::validate`); a refusal leaves the state (playhead included)
// unchanged. The marks are kept. Any other shape after `insert` / `overwrite` (or words after a marked word) is
// `EditError::InsertForm`, so the face names it instead of reading an unknown word.
impl EditorState {
    /// The selected clip's source from its in point, for the marked length, laid at the in mark on its track (`mode`).
    pub fn place_marked(&mut self, mode: crate::Mode) -> Result<(), EditError> {
        let (Some(a), Some(b)) = self.timeline.marks else { return Err(EditError::no_marks(self.timeline.marks)) };
        let (track, _) = self.selection.ok_or(EditError::NoClip)?; let track = self.aim(track)?; // STRIAINSERTMARKSKEYSNEXT (SR985): the target track when set (file tail)
        let c = self.selected().ok_or(EditError::NoClip)?;
        let ph = core::mem::replace(&mut self.playhead, a);
        let r = self.place_at_playhead(track, c.src, c.src_in, c.src_in.saturating_add(b - a), mode);
        if r.is_err() {
            self.playhead = ph;
        }
        r
    }
    /// The marked words, and the refusal of a malformed `insert` / `overwrite` shape; `None` for any other word.
    fn marked_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let mut w = v.split_ascii_whitespace();
        let mode = match w.next()? {
            "insert-marked" => crate::Mode::Insert,
            "overwrite-marked" => crate::Mode::Overwrite,
            "insert-marked-all" => crate::Mode::InsertAll, // STRIAINSERTMARKSKEYSNEXT (SR985): into the marks, every track rippled
            "insert" | "overwrite" | "insert-all" => return Some(Err(EditError::InsertForm)),
            _ => return None,
        };
        Some(if w.next().is_none() { self.place_marked(mode) } else { Err(EditError::InsertForm) })
    }
}

#[cfg(test)]
mod striainsertmarks_tests {
    use alloc::string::ToString;
    use super::*;
    use crate::{Kind, Mode, SourceId};

    /// SR852's cut list (A 13..23 at 0, B 0..10 at 10, A 23..33 at 25) on V1 and A1, with the export marks `m`.
    fn state(m: (Option<i64>, Option<i64>)) -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        for t in 0..2 {
            tl.tracks[t].clips = alloc::vec![Clip::new(a, 13, 23, 0), Clip::new(b, 0, 10, 10), Clip::new(a, 23, 33, 25)];
        }
        EditorState::new(tl.set_marks(m).unwrap())
    }

    #[test]
    fn striainsertmarks_insert_fills_the_marked_range_from_the_clip_in() {
        let mut st = state((Some(5), Some(9)));
        let tl0 = st.timeline.clone();
        st.select(0, 1).unwrap();
        st.seek(30);
        assert_eq!(st.verb("insert-marked"), Some(Ok(())));
        assert_eq!(st.timeline, tl0.place(0, Clip::new(SourceId(1), 0, 4, 5), Mode::Insert).unwrap(), "B 0..4 at the in mark");
        assert_eq!(st.timeline.tracks[1], tl0.tracks[1], "insert ripples only the target track");
        assert_eq!(st.selected(), Some(Clip::new(SourceId(1), 0, 4, 5)));
        assert_eq!((st.playhead, st.undo_depth(), st.timeline.marks), (9, 1, (Some(5), Some(9))), "playhead at the out mark, marks kept");
        assert_eq!(st.verb("undo"), Some(Ok(())));
        assert_eq!(st.timeline, tl0, "ONE undo restores");
    }

    #[test]
    fn striainsertmarks_overwrite_fills_the_marked_range_and_keeps_the_end() {
        let mut st = state((Some(12), Some(20)));
        let tl0 = st.timeline.clone();
        st.select(0, 0).unwrap();
        assert_eq!(st.verb("overwrite-marked"), Some(Ok(())));
        assert_eq!(st.timeline, tl0.place(0, Clip::new(SourceId(0), 13, 21, 12), Mode::Overwrite).unwrap());
        assert_eq!(st.timeline.end(), tl0.end());
        assert_eq!((st.selected(), st.playhead), (Some(Clip::new(SourceId(0), 13, 21, 12)), 20));
    }

    #[test]
    fn striainsertmarks_refusals_by_name_leave_the_state() {
        let mut st = state((Some(0), Some(30)));
        let tl0 = st.timeline.clone();
        st.select(0, 2).unwrap();
        st.seek(7);
        assert_eq!(st.verb("insert-marked"), Some(Err(EditError::OutOfSource)), "A from 23 for 30 runs past 50");
        assert_eq!((st.timeline.clone(), st.playhead, st.undo_depth()), (tl0, 7, 0));
        for (m, u) in [((None, None), crate::Unmarked::Both), ((Some(5), None), crate::Unmarked::Out), ((None, Some(9)), crate::Unmarked::In)] {
            let mut s = state(m);
            s.select(0, 1).unwrap();
            assert_eq!(s.verb("insert-marked"), Some(Err(EditError::NoMarks(u))), "{m:?}");
            assert_eq!(s.verb("overwrite-marked"), Some(Err(EditError::NoMarks(u))), "{m:?}");
        }
        let mut s = state((Some(5), Some(9)));
        assert_eq!(s.verb("insert-marked"), Some(Err(EditError::NoClip)));
        s.select(0, 1).unwrap();
        for v in ["insert A", "insert A 1", "insert A 1 x", "insert A 1 2 3", "overwrite A 00:00:00:25 30", "insert-marked now", "overwrite-marked 1"] {
            assert_eq!(s.verb(v), Some(Err(EditError::InsertForm)), "{v}");
        }
        for v in ["inserts", "insert-mark", "marked"] {
            assert_eq!(s.verb(v), None, "{v}: not this verb");
        }
        assert_eq!(s.undo_depth(), 0);
        assert_eq!(EditError::no_marks((None, None)).to_string(), "no in or out mark is set");
        assert_eq!(EditError::no_marks((None, Some(9))).to_string(), "no in mark is set"); // SR10230: the missing one by name
        assert_eq!(EditError::no_marks((Some(5), None)).to_string(), "no out mark is set");
    }
}

// ---- STRIAXFADECURVE (LEDGER SR904): the crossfade curve words and the audio refusal text (named tail block) ----
// SR860's `xfade` put only the equal-power curve and its refusals read `EditError`'s video-transition text. `xfade
// linear|equal` and `xfade <n> linear|equal` ride the same `toggle_audio_xfade` (its `curve` parameter): a curve word
// puts that curve, keeping an existing record's length (else the parent's default length), and never takes one off.
// `xfade_refusal` words an `xfade` refusal from the UNCHANGED state (a refusal commits nothing); the host face's one
// error line reads it first, no new `EditError` variant.
impl EditorState {
    /// `xfade [<n>] <curve>`: `n` the optional tick count word, `c` the curve word, `extra` a third word (refused).
    fn xfade_curve_word(&mut self, n: Option<&str>, c: &str, extra: Option<&str>) -> Result<(), EditError> {
        if extra.is_some() {
            return Err(EditError::Transition);
        }
        let curve = match c {
            "linear" => crate::Curve::Linear,
            "equal" => crate::Curve::EqualPower,
            _ => return Err(EditError::Transition),
        };
        let dur = match n {
            Some(n) => Some(n.parse::<i64>().map_err(|_| EditError::Transition)?),
            None => None,
        };
        self.toggle_audio_xfade(dur, Some(curve))
    }
    /// The honest text of a refused `xfade` word `v` (`e` its error), read against the state the refusal left alone;
    /// `None` when `v` is not an `xfade` word or `e` has no audio wording (the caller shows `e`'s own text).
    pub fn xfade_refusal(&self, v: &str, e: EditError) -> Option<&'static str> {
        if v.split_ascii_whitespace().next() != Some("xfade") {
            return None;
        }
        match e {
            EditError::NoClip if self.selection.is_none() => Some("no clip selected (select the incoming audio clip)"),
            EditError::Transition => {
                let (track, ci) = self.selection?;
                let t = self.timeline.tracks.get(track)?;
                let i = t.clips.get(ci)?;
                Some(if t.kind != crate::Kind::Audio {
                    "the selected clip is not on an audio track"
                } else if !t.clips.iter().any(|c| c.end() == i.at) {
                    "no clip ends where the selected clip starts"
                } else {
                    "usage: xfade [<ticks>] [linear|equal], ticks at least 1"
                })
            }
            EditError::Handle => Some("the crossfade is longer than the incoming clip or the outgoing clip's handle"),
            _ => None,
        }
    }
}

// ---- STRIATRACKGAINSTEP (LEDGER SR901): `track-gain-` / `track-gain+` step the selected clip's track by one dB (named tail block) ----
// The step words ride THE verb dispatch: each is SR864's `set_selected_track_gain` of the track's gain one
// [`GAIN_STEP_CDB`] down / up (SR838's step), so it is ONE commit, NoTrack with nothing selected, and a step past the
// clip range is refused by `validate`'s `EditError::Gain` with the state kept. An extra word is refused `EditError::Gain`.
impl EditorState {
    /// The `track-gain-` / `track-gain+` words of [`EditorState::verb`]; `None` for any other word.
    fn track_gain_step_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let mut w = v.split_ascii_whitespace();
        let up = match w.next()? {
            "track-gain-" => false,
            "track-gain+" => true,
            _ => return None,
        };
        let Some(g) = self.selection.and_then(|(t, _)| self.timeline.tracks.get(t)).map(|t| t.gain_cdb) else {
            return Some(Err(EditError::NoTrack));
        };
        if w.next().is_some() {
            return Some(Err(EditError::Gain));
        }
        Some(self.set_selected_track_gain(if up { g.saturating_add(GAIN_STEP_CDB) } else { g.saturating_sub(GAIN_STEP_CDB) }))
    }
}

#[cfg(test)]
mod striatrackgainstep_tests {
    use super::*;
    use crate::Kind;

    /// A1: A 0..20 at 0, A2: A 0..20 at 0; the clip on A2 selected.
    fn state() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        for _ in 0..2 {
            let t = tl.add_track(Kind::Audio);
            tl.tracks[t].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        }
        let mut st = EditorState::new(tl);
        st.select(1, 0).unwrap();
        st
    }

    /// M3: each step moves the selected clip's track one dB in ONE undo step (not the other track, not the clip); undo
    /// walks them back.
    #[test]
    fn striatrackgainstep_steps_one_db_each() {
        let mut st = state();
        let tl0 = st.timeline.clone();
        assert_eq!(st.verb("track-gain-"), Some(Ok(())));
        assert_eq!(st.verb("track-gain-"), Some(Ok(())));
        assert_eq!((st.timeline.tracks[1].gain_cdb, st.timeline.tracks[0].gain_cdb, st.timeline.tracks[1].clips[0].gain_cdb, st.undo_depth()), (-200, 0, 0, 2));
        assert_eq!(st.verb("track-gain+"), Some(Ok(())));
        assert_eq!((st.timeline.tracks[1].gain_cdb, st.undo_depth()), (-100, 3));
        st.undo();
        st.undo();
        st.undo();
        assert_eq!(st.timeline, tl0);
    }

    /// M3: each refusal by name, the state and the undo depth untouched; a step past the clip range is `Gain`.
    #[test]
    fn striatrackgainstep_refusals() {
        let mut none = state();
        none.selection = None;
        let tl0 = none.timeline.clone();
        assert_eq!(none.verb("track-gain-"), Some(Ok(())), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); assert!(none.undo());
        assert_eq!(none.verb("track-gain+"), Some(Ok(())), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); assert!(none.undo());
        let mut st = state();
        assert_eq!(st.verb("track-gain+ 3"), Some(Err(EditError::Gain)));
        assert_eq!((&st.timeline, st.undo_depth(), &none.timeline), (&tl0, 0, &tl0));
        assert_eq!(st.verb("track-gain 24"), Some(Ok(())));
        let top = st.timeline.clone();
        assert_eq!(st.verb("track-gain+"), Some(Err(EditError::Gain)));
        assert_eq!((&st.timeline, st.undo_depth()), (&top, 1));
        assert_eq!(st.verb("track-gain-x"), None, "not this word");
    }
}

// ---- STRIALINKAUTO (LEDGER SR911): the `unlink-all` word (named tail block) ----
// Every linked clip of the timeline gets group 0 through SR863's `Timeline::set_group`, ONE commit through THE verb
// dispatch (`link_verb`'s `unlink-all` arm); no linked clip commits nothing; no selection is needed and none moves.
impl EditorState {
    /// Unlink every clip in the timeline (one commit; none linked commits nothing).
    pub fn unlink_all(&mut self) -> Result<(), EditError> {
        let linked: Vec<(usize, usize)> = self.timeline.tracks.iter().enumerate().flat_map(|(t, tr)| tr.clips.iter().enumerate().filter(|(_, c)| c.group != 0).map(move |(i, _)| (t, i))).collect();
        if linked.is_empty() {
            return Ok(());
        }
        let tl = self.timeline.set_group(&linked, 0)?;
        self.commit(tl)?;
        Ok(())
    }
}

// ---- STRIAAUTOSAVECAP (LEDGER SR913): a monotonic count of timeline changes (named tail block) ----
// `undo_depth()` stops moving at UNDO_MAX (each commit pushes one and drops the oldest), so a reader counting edits by it
// goes blind there. `commits` moves by one at every `commit`, `undo` and `redo` (the three roads that change the timeline)
// and never falls back; a reader keeps a mark and takes `commits().wrapping_sub(mark)`.

impl EditorState {
    /// Timeline changes since this state was built (`commit`, `undo`, `redo`; refused edits count nothing).
    pub fn commits(&self) -> usize {
        self.commits
    }
}

// ---- STRIATRACKORDERKEYS (LEDGER SR922): the message row's line for a track move (named tail block) ----
// Read from the state AFTER `track-up` / `track-down` committed: the moved track is the selection's (the selection follows
// its clip), and the track it passed is its nearest same-kind neighbour the other way (nothing of their kind lies between
// them, so that is the moved track's old slot). The line names both as they were BEFORE the move: `track-up: V2 above V1`,
// `track-down: V1 below V2`. A pure read; no state, no undo step.
impl EditorState {
    /// STRIATRACKORDERKEYS: `track-up: V2 above V1` / `track-down: V1 below V2` after a move (`None`: nothing selected).
    pub fn track_move_line(&self, up: bool) -> Option<alloc::string::String> {
        let (n, _) = self.selection?;
        let m = self.timeline.track_neighbour(n, !up).ok()?;
        let (word, rel) = if up { ("track-up", "above") } else { ("track-down", "below") };
        Some(alloc::format!("{word}: {} {rel} {}", self.timeline.track_name(m)?, self.timeline.track_name(n)?))
    }
}

// ---- STRIAFREEZELEN (LEDGER SR916): the `freeze` / `freeze-all` words and their length (named tail block) ----
/// STRIAFREEZELEN: a `freeze [<len>]` or `freeze-all [<len>]` word read at `fps` (the timeline's `Timeline::fps`) as `(ticks,
/// all)`; `None`: not this word. No length is `FREEZE_SECS`; `<len>` is read by [`hold_ticks`]. Refused by name: a time base
/// that is not `1/fps` `FreezeBase` (STRIAFREEZETBTEXT SR9864); more words, or a length neither reader reads, `Hold`. A 0-tick length is left to the op (`Empty`).
pub fn freeze_words(v: &str, fps: Option<u32>) -> Option<Result<(i64, bool), EditError>> {
    let mut w = v.split_ascii_whitespace();
    let all = match w.next()? {
        "freeze" => false,
        "freeze-all" => true,
        _ => return None,
    };
    let Some(fps) = fps else { return Some(Err(EditError::FreezeBase)) }; // STRIAFREEZETBTEXT (SR9864): the time base, not a clip speed
    let len = w.next();
    if w.next().is_some() {
        return Some(Err(EditError::Hold));
    }
    Some(match len {
        None => Ok((crate::FREEZE_SECS * fps as i64, all)),
        Some(s) => hold_ticks(s, fps).map(|n| (n, all)).ok_or(EditError::Hold),
    })
}

/// STRIAFREEZELEN: a hold length in ticks at `fps`: with a `:` the EDL's timecode `HH:MM:SS:FF` (`edl::parse_tc`), else decimal
/// seconds (THE decimal reader `speed_q16` with `per` = 1) rounded half up to a whole tick. `None`: neither reads it.
pub fn hold_ticks(s: &str, fps: u32) -> Option<i64> {
    if s.contains(':') {
        return edl::parse_tc(s, fps, 0).ok();
    }
    let q = crate::speed_q16(s, 1)?;
    Some(((q as i128 * fps as i128 + 0x8000) >> 16) as i64)
}

// ---- STRIAXFADECURVEBUTTON (LEDGER SR925): the crossfade curve cycle word and the xfade reading (named tail block) ----
// `xfade-curve` (the face's `C` key and `Curve` button) swaps the curve of the crossfade on the selected clip's head cut
// (explicit or derived, `crossfade_at` with a clip partner): equal-power -> linear, linear -> equal, at the same length,
// through SR904's `xfade_curve_word` (ONE commit). No crossfade there: `Transition`, worded by `xfade_curve_refusal`
// (every other refusal reads SR904's `xfade_refusal` text). `xfade_reading` is what the face's message row shows after
// any xfade word succeeds: `<ticks> <linear|equal>` of the head cut's explicit record, `off` when it has none.
impl EditorState {
    /// The `xfade-curve` word of [`EditorState::verb`]; `None` when `v` is not it.
    fn xfade_cycle_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        if v != "xfade-curve" {
            return None;
        }
        let Some((track, ci)) = self.selection else { return Some(Err(EditError::NoClip)) };
        Some(match self.timeline.crossfade_at(track, ci) {
            Some(x) if x.partner == crate::Partner::Clip => {
                let next = if x.curve == crate::Curve::EqualPower { "linear" } else { "equal" };
                self.xfade_curve_word(None, next, None)
            }
            _ => Err(EditError::Transition),
        })
    }
    /// The honest text of a refused `xfade-curve` (`e` its error), read against the unchanged state: no crossfade on a
    /// cut that has one to take, else SR904's [`EditorState::xfade_refusal`] text; `None` for any other word.
    pub fn xfade_curve_refusal(&self, v: &str, e: EditError) -> Option<&'static str> {
        if v != "xfade-curve" {
            return None;
        }
        if e == EditError::Transition {
            if let Some((track, ci)) = self.selection {
                let t = self.timeline.tracks.get(track)?;
                let i = t.clips.get(ci)?;
                if t.kind == crate::Kind::Audio && t.clips.iter().any(|c| c.end() == i.at) {
                    return Some("no crossfade on the selected clip's head cut (xfade puts one)");
                }
            }
        }
        self.xfade_refusal("xfade", e)
    }
    /// After an xfade word `v` (`xfade ...` or `xfade-curve`): the selected clip's head cut's explicit crossfade as
    /// `<ticks> <linear|equal>`, `off` when it has none; `None` for any other word or no selected clip.
    pub fn xfade_reading(&self, v: &str) -> Option<alloc::string::String> {
        if v.split_ascii_whitespace().next() != Some("xfade") && v != "xfade-curve" {
            return None;
        }
        let (track, ci) = self.selection?;
        let i = self.timeline.tracks.get(track)?.clips.get(ci)?;
        Some(match self.timeline.audio_xfades.iter().find(|x| x.track == track && x.at == i.at) {
            Some(x) => alloc::format!("{} {}", x.dur, x.curve.word()), // STRIAXFADEMORE (SR980): the curve's one word (file tail)
            None => alloc::string::String::from("off"),
        })
    }
}

// ---- STRIALINKAUTOFUZZ (LEDGER SR928): the `link-av` word (named tail block) ----
// `Timeline::link_av` (exact pairs, then the near pass) over the current timeline as ONE commit through THE verb
// dispatch (`link_verb`'s `link-av` arm): a document opened from an EDL has no auto-link. Nothing newly linked commits
// nothing; no selection is needed; a selected clip that just got linked brings its mate into the set (as `select`).
impl EditorState {
    /// Link every V1 / A1 pair `Timeline::link_av` finds (one commit; none found commits nothing).
    pub fn link_av_all(&mut self) -> Result<(), EditError> {
        let tl = self.timeline.link_av();
        if tl == self.timeline {
            return Ok(());
        }
        self.commit(tl)?;
        self.add_mates();
        Ok(())
    }
}

// ---- STRIAGAPSALLTRACKS (LEDGER SR929): `close-gaps all` through the one commit (named tail block) ----
// Every track's gaps close as ONE commit (one undo step) through `Timeline::close_gaps_all`; no selection is needed, a
// refusal by any track refuses the whole word and commits nothing, and no gap anywhere commits nothing.
impl EditorState {
    /// Close every gap on every track (one commit; no gap commits nothing).
    pub fn close_gaps_all(&mut self) -> Result<(), EditError> {
        let tl = self.timeline.close_gaps_all().map_err(|(_, e)| e)?;
        if tl != self.timeline {
            self.commit(tl)?;
        }
        Ok(())
    }
}

// ---- STRIAXFORMPRESETS (LEDGER SR938): the placement's corner presets and scale steps through the one commit (named tail block) ----
// `pip tl|tr|bl|br` ([`crate::Xform::corner`]) and `scale-` / `scale+` ([`crate::Xform::stepped`] by
// [`crate::Xform::SCALE_STEP`] about the rect's centre) on the selected clip, each ONE commit of SR879's
// [`EditorState::set_xform`]. Refused: no clip selected `EditError::NoClip`; an audio clip `EditError::Kind`; a step that
// would take the rect off the frame `EditError::Xform`. Any other word falls through to SR879's `pip` / `scale` arms.
impl EditorState {
    /// The preset / step words of [`EditorState::verb`]; `None` when `v` is none of them.
    fn xform_preset_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        if let Some(r) = self.xform_nudge_verb(v) { return Some(r); } let w: Vec<&str> = v.split_ascii_whitespace().collect(); // STRIAXFORMMORE (SR975): `pip left|right|up|down` (file tail)
        let d = crate::Xform::SCALE_STEP as i32;
        let xf = match w.as_slice() {
            ["pip", c] => crate::Xform::corner(c)?,
            [step @ ("scale-" | "scale+")] => {
                let Some(cur) = self.selected().map(|c| c.xform_at(self.playhead)) else { return Some(Err(EditError::NoClip)) };
                match cur.fit_step(if *step == "scale+" { d } else { -d }) { // STRIAXFORMMORE (SR975): a step at an edge clamps (file tail)
                    Some(xf) => xf,
                    None => return Some(Err(EditError::Xform)),
                }
            }
            _ => return None,
        };
        Some(self.set_xform(xf))
    }
}

// ---- STRIATRANSITIONMORE (LEDGER SR956): `dur` reads a timecode count too (named tail block) ----
// `dur <n>` takes an integer tick count, or an EDL timecode `HH:MM:SS:FF` at the timeline's fps through THE one parser
// `edl::parse_tc` (drop-frame `;`, malformed fields and FF >= fps refused). A timeline with no integer fps takes ticks only.
/// The count of the `dur` word: ticks, else a timecode at `fps`; `Err` refuses it (`EditError::Transition` at the caller).
fn dur_count(s: &str, fps: Option<u32>) -> Result<i64, ()> {
    if let Ok(n) = s.parse::<i64>() {
        return Ok(n);
    }
    fps.and_then(|f| edl::parse_tc(&dur_tc_full(s), f, 0).ok()).ok_or(())
}

// ---- STRIATRANSITIONNEXT (LEDGER SR991): `dur` short timecode forms (named tail block) ----
// `dur SS:FF` and `dur MM:SS:FF` (every field exactly two ASCII digits) are padded with `00:` fields to the four-field
// form, which THE one parser `edl::parse_tc` then reads with its own limits (SS / MM < 60, FF < fps). Any other text
// passes through unchanged, so the full `HH:MM:SS:FF` form and the refusals are parse_tc's as before.
/// `s` padded to `HH:MM:SS:FF` when it is a two- or three-field short form of two-digit fields; else `s` itself.
fn dur_tc_full(s: &str) -> String {
    let p: Vec<&str> = s.split(':').collect();
    if (2..=3).contains(&p.len()) && p.iter().all(|x| x.len() == 2 && x.bytes().all(|b| b.is_ascii_digit())) {
        return format!("{}{s}", "00:".repeat(4 - p.len()));
    }
    s.to_string()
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
            self.commit(tl)?;
        }
        Ok(())
    }
}

// ---- STRIAPANMORE (LEDGER SR959): the pan on the whole selection set (named tail block) ----
// A set of more than one clip (`EditorState::set`: shift-press, marquee) takes the pan on every clip of it on an AUDIO track,
// through SR861's `Timeline::set_pan` and ONE `commit` (one undo step; nothing commits when every such clip already holds
// the pan). A clip on a video track is left alone; a set with no audio clip is refused `EditError::NoClip` (no pan-kind
// error exists: SR861's single-clip road does not refuse a video clip). SR897's `pan-` / `pan+` step from the primary's
// pan and the whole set takes that value; `set_selected_pan` stays THE one road every pan word takes.
impl EditorState {
    /// Every audio clip of the set panned to `pan_cq8` (one commit); `NoClip` when the set holds no audio clip.
    fn pan_whole_set(&mut self, pan_cq8: i8) -> Result<(), EditError> {
        let mut tl = self.timeline.clone();
        let (mut audio, mut changed) = (false, false);
        for &(t, i) in &self.set {
            let tr = self.timeline.tracks.get(t).ok_or(EditError::NoTrack)?;
            if !matches!(tr.kind, crate::Kind::Audio) {
                continue;
            }
            audio = true;
            if let Some(k) = self.set_pankey_piece(&tl, t, i, pan_cq8)? { if let Some(n) = k { tl = n; changed = true; } continue; } if tr.clips.get(i).ok_or(EditError::NoClip)?.pan_cq8 != pan_cq8 { // STRIAPANDRAGPT (SR9112): a keyed clip of the set takes the point at the playhead (file tail)
                tl = tl.set_pan(t, i, pan_cq8)?;
                changed = true;
            }
        }
        if !audio {
            return Err(EditError::NoClip);
        }
        if changed {
            self.commit(tl)?;
        }
        Ok(())
    }
}
// ---- STRIAMULTISELECTMORE (LEDGER SR950): set toggle and the set's track move (named tail block) ----
// `select_remove` is `select_add`'s inverse (view.rs `Drag::release_still` calls it for a shift-press released still on a
// set member): view-only, no commit; a removed primary hands off to the set's first member (none left: nothing
// selected). `move_set_track` is `move_set` with a track offset: ONE commit of `Timeline::move_many_track`, the set and
// its primary re-found on the tracks they landed on.
impl EditorState {
    /// Take `(track, idx)` out of the set; `false` (nothing changes) when it is not in it.
    pub fn select_remove(&mut self, track: usize, idx: usize) -> bool {
        let Some(k) = self.set.iter().position(|&p| p == (track, idx)) else { return false };
        self.set.remove(k);
        if self.selection == Some((track, idx)) {
            self.selection = self.set.first().copied();
        }
        true
    }
    /// Move every selected clip by `delta` ticks and `dtrack` tracks (ONE commit; refused whole). `dtrack == 0` is
    /// [`EditorState::move_set`].
    pub fn move_set_track(&mut self, dtrack: isize, delta: i64) -> Result<(), EditError> {
        if dtrack == 0 {
            return self.move_set(delta);
        }
        let primary = self.selection.ok_or(EditError::NoClip)?;
        let tl = self.timeline.move_many_track(&self.set, dtrack, delta)?;
        let to = |st: &EditorState, (t, i): (usize, usize)| (t.wrapping_add_signed(dtrack), st.timeline.tracks[t].clips[i].at + delta);
        self.commit_moved(primary, tl, to)?; self.add_mates(); // STRIARESELECTMORE (SR9839): the one rebuild, then the link mates `select_many` added (file tail)
        Ok(())
    }
}

#[cfg(test)]
mod striamultiselectmore_tests {
    use super::*;
    use crate::Kind;

    /// V1: A 0..10 at 0, B 0..10 at 10; A1: A 0..20 at 0; V2 (track 2) empty. The set: both V1 clips, primary V1's B.
    fn state() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 10, 10)];
        tl.tracks[1].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        let mut st = EditorState::new(tl);
        st.select(0, 0).unwrap();
        st.select_add(0, 1).unwrap();
        st
    }

    #[test]
    fn striamultiselectmore_toggle_removes_member_and_primary_moves() {
        let mut st = state();
        assert_eq!((st.selection, st.set.clone()), (Some((0, 1)), alloc::vec![(0, 0), (0, 1)]));
        assert!(!st.select_remove(1, 0), "a non-member");
        assert_eq!((st.selection, st.set.clone()), (Some((0, 1)), alloc::vec![(0, 0), (0, 1)]));
        assert!(st.select_remove(0, 1), "the primary");
        assert_eq!((st.selection, st.set.clone()), (Some((0, 0)), alloc::vec![(0, 0)]));
        assert!(st.select_remove(0, 0), "the last member");
        assert_eq!((st.selection, st.set.len()), (None, 0));
        assert_eq!(st.undo_depth(), 0, "view-only: no commit");
    }

    #[test]
    fn striamultiselectmore_set_moves_down_a_track_one_commit() {
        let mut st = state();
        let tl0 = st.timeline.clone();
        assert_eq!(st.move_set_track(1, 5), Err(EditError::Kind), "A1 is audio");
        assert_eq!(st.move_set_track(3, 5), Err(EditError::NoTrack));
        assert_eq!(st.move_set_track(-1, 5), Err(EditError::NoTrack));
        assert_eq!((&st.timeline, st.undo_depth()), (&tl0, 0), "refused whole");
        assert_eq!(st.move_set_track(2, 5), Ok(()));
        assert_eq!(st.timeline, tl0.move_many_track(&[(0, 0), (0, 1)], 2, 5).unwrap());
        assert!(st.timeline.tracks[0].clips.is_empty());
        let ats: Vec<i64> = st.timeline.tracks[2].clips.iter().map(|c| c.at).collect();
        assert_eq!(ats, alloc::vec![5, 15]);
        assert_eq!((st.selection, st.set.clone()), (Some((2, 1)), alloc::vec![(2, 0), (2, 1)]), "the set and primary follow");
        assert_eq!(st.undo_depth(), 1, "ONE commit");
        assert!(st.undo());
        assert_eq!(st.timeline, tl0);
        let mut same = state();
        let mut plain = state();
        assert_eq!(same.move_set_track(0, 5), plain.move_set(5));
        assert_eq!(same, plain, "dtrack 0 is move_set");
    }
}
// ---- STRIATRACKSMORE (LEDGER SR955): the track map an undo entry carries, so undo / redo remap the selection (named tail block) ----
// A track op (`add_track`, `remove_track`; SR877's `move_track` tags `Swap` at the fold) moves track indices, and the
// selection, the set and the selected transition hold them. The op remaps them before its commit; its undo / redo used to
// restore only the timeline, and `settle` only bounds-checks, so a held `(track, clip)` then named ANOTHER track's clip.
// Each undo entry now carries an `Option<TrackMap>` in `track_maps` (`.0` beside `undo`, `.1` beside `redo`), kept in
// lock-step: `commit` pushes `None` (trimmed with UNDO_MAX, the redo side cleared), the op tags its own entry, undo applies
// the map's INVERSE through `retrack`, redo the map FORWARD, both before `settle`. A selection on a removed track was dropped
// at the removal and stays gone after its undo. Every other op's entry is `None`: undo behaves as before.

/// STRIATRACKSMORE: how one edit moved the track indices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrackMap {
    /// A track inserted at this index (later ones moved up one).
    Insert(usize),
    /// This track removed (later ones moved down one).
    Remove(usize),
    /// Two tracks swapped (SR877's `move_track`, tagged at the fold).
    Swap(usize, usize),
    /// STRIATRACKORDERDRAGUNDOMAP (SR10036): track `.0` moved to track `.1`'s slot over the slots of its kind (`.2`, bit i = slot i).
    Move(usize, usize, u64),
}

impl TrackMap {
    /// Where the edit took track `t` (`None`: it went).
    pub fn fwd(self, t: usize) -> Option<usize> {
        match self {
            TrackMap::Insert(s) => Some(if t >= s { t + 1 } else { t }),
            TrackMap::Remove(r) if t == r => None,
            TrackMap::Remove(r) => Some(if t > r { t - 1 } else { t }),
            TrackMap::Swap(a, b) => Some(if t == a { b } else if t == b { a } else { t }),
            TrackMap::Move(f, to, same) => Some(move_slot(t, f, to, same)), // STRIATRACKORDERDRAGUNDOMAP (SR10036): the rotation over the kind's slots (file tail)
        }
    }
    /// Where undoing the edit takes track `t` (`None`: the inserted track goes).
    pub fn inv(self, t: usize) -> Option<usize> {
        match self {
            TrackMap::Insert(s) if t == s => None,
            TrackMap::Insert(s) => Some(if t > s { t - 1 } else { t }),
            TrackMap::Remove(r) => Some(if t >= r { t + 1 } else { t }),
            TrackMap::Swap(..) => self.fwd(t),
            TrackMap::Move(f, to, same) => Some(move_slot(t, to, f, same)), // STRIATRACKORDERDRAGUNDOMAP (SR10036): the move back (file tail)
        }
    }
}

impl EditorState {
    /// Tag the entry the last `commit` pushed with the track map of its edit.
    fn tag_map(&mut self, m: TrackMap) {
        if let Some(last) = self.track_maps.0.last_mut() {
            *last = Some(m);
        }
    }
    /// `commit`'s side: a `None` map beside the new undo entry, trimmed with it; the redo side cleared with `redo`.
    fn map_commit(&mut self) {
        self.track_maps.0.push(None);
        if self.track_maps.0.len() > UNDO_MAX {
            self.track_maps.0.remove(0);
        }
        self.track_maps.1.clear();
    }
    /// `undo`'s side (`undo`: true) or `redo`'s: the entry's map moves to the other stack and remaps the held indices.
    fn map_step(&mut self, undo: bool) {
        let m = (if undo { self.track_maps.0.pop() } else { self.track_maps.1.pop() }).flatten();
        if let Some(m) = m {
            if undo { self.retrack(|t| m.inv(t)) } else { self.retrack(|t| m.fwd(t)) }
        }
        if undo { self.track_maps.1.push(m) } else { self.track_maps.0.push(m) }
    }
}
// ---- STRIACLIPSPEEDMORE (LEDGER SR951): the drag's timeline delta through src_at, the rippling speed word (named tail block) ----
// A drag moves a trim edge by TIMELINE ticks while `trim` takes SOURCE ticks; `trim_by_ticks` converts through THE
// `Clip::src_at` (the source point that puts the edge at the moved tick; exactly `dt` at 1x) and calls THE `trim`, so the
// edge lands under the pointer at any rate (NLE-SPEED-DRAG; the keys keep source ticks, NLE-SPEED-KEYS owed). `rspeed <q>`
// (q a decimal read by `speed_q16`) sets the selected clip's speed through `Timeline::ripple_set_rate`: ONE commit.
impl EditorState {
    /// Move the selected clip's in or out edge by `dt` TIMELINE ticks through [`EditorState::trim`]: the source delta is
    /// `src_at(edge + dt)` minus the source edge. A rated conversion that rounds to no source change (a 0.5x hold) commits
    /// nothing.
    pub fn trim_by_ticks(&mut self, edge: Edge, dt: i64) -> Result<(), EditError> {
        let c = self.selected().ok_or(EditError::NoClip)?;
        let delta = match edge {
            Edge::In => edge_delta(&c, Edge::In, c.at + dt), // STRIAREVERSEEDIT (SR9094): either direction (file tail)
            Edge::Out => edge_delta(&c, Edge::Out, c.end() + dt), // STRIAREVERSEEDIT (SR9094): either direction (file tail)
        };
        if delta == 0 && dt != 0 {
            return Ok(());
        }
        self.trim(edge, delta)
    }
    /// The selected clip at speed `rate_q16` (Q16.16) with the rest of its track following (`Timeline::ripple_set_rate`):
    /// ONE commit; a refusal (`Rate`, `NoClip`, ...) leaves the state.
    pub fn ripple_speed(&mut self, rate_q16: u32) -> Result<(), EditError> {
        let (track, idx) = self.selection.ok_or(EditError::NoClip)?;
        let tl = self.timeline.ripple_set_rate(track, idx, rate_q16)?;
        let tl = speed_linked(&self.timeline, tl, track, idx, rate_q16)?; // STRIASPEEDRIPPLELINKED (SR9975): every link mate re-rates and ripples too (file tail)
        self.commit(tl)?;
        Ok(())
    }
    /// The `rspeed <q>` word of [`EditorState::verb`]; `None`: not this word (an unreadable `q` included).
    fn rspeed_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let q = crate::speed_q16(v.strip_prefix("rspeed ")?.trim(), 1)?;
        Some(self.ripple_speed(q))
    }
}
// ---- STRIARIPPLEMORE (LEDGER SR953): the ripple across every track from the editor (named tail block) ----
// `rtrim-all <in|out> <delta>` rides THE verb dispatch both faces call (the host face's `Face::verb` falls through to it;
// no VERBS button, no key: the word carries a delta): the selected clip's edge moves by `delta` source ticks through
// `Timeline::ripple_all_in` / `ripple_all_out` (every track's twin trims the same, every track's later material follows;
// ONE commit, one undo step). A refusal leaves the state and names its `EditError`.
impl EditorState {
    /// The all-tracks twin of [`EditorState::ripple_trim`].
    pub fn ripple_trim_all(&mut self, edge: Edge, delta: i64) -> Result<(), EditError> {
        let (track, idx) = self.selection.ok_or(EditError::NoClip)?;
        let c = self.selected().ok_or(EditError::NoClip)?;
        let tl = match edge {
            Edge::In => self.timeline.ripple_all_in(track, idx, c.src_in + delta)?,
            Edge::Out => self.timeline.ripple_all_out(track, idx, c.src_out + delta)?,
        };
        self.commit(tl)?;
        Ok(())
    }
    /// The `rtrim-all` words of [`EditorState::verb`]; `None`: not this verb.
    fn rtrim_all_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let (edge, delta) = rtrim_all_words(v)?;
        Some(self.ripple_trim_all(edge, delta))
    }
}

/// `rtrim-all in <delta>` / `rtrim-all out <delta>`: the `rtrim` shape ([`rtrim_words`]) under its own first word.
fn rtrim_all_words(v: &str) -> Option<(Edge, i64)> {
    let rest = v.strip_prefix("rtrim-all")?.strip_prefix(' ')?;
    rtrim_words(&alloc::format!("rtrim {rest}"))
}
// ---- STRIAFREEZEMORE (LEDGER SR970): the retitle word as ONE commit (named tail block) ----
impl EditorState {
    /// STRIAFREEZEMORE: the selected clip's title source retyped to `text` through `Timeline::set_title`: ONE commit, so undo
    /// restores the old text; every clip of that `T<n>` reel shows the new text. The same text is Ok with no commit (no undo
    /// step). Refused by name: no selection `NoClip`; the selected clip's source is a media reel `NoSource`.
    pub fn retitle(&mut self, text: &str) -> Result<(), EditError> {
        let c = self.selected().ok_or(EditError::NoClip)?;
        if self.timeline.source(c.src).and_then(|s| s.title.as_deref()) == Some(text) {
            return Ok(());
        }
        let tl = self.timeline.set_title(c.src, text)?;
        self.commit(tl)?;
        Ok(())
    }
    /// STRIAFREEZEMORE: the `retitle [<text...>]` word (`None` for any other word): the words after `retitle`, trimmed; bare
    /// or empty is "Title" (stria's `title_text` default).
    fn retitle_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let t = if v == "retitle" { "" } else { v.strip_prefix("retitle ")?.trim() };
        Some(self.retitle(&title_lines(if t.is_empty() { "Title" } else { t }))) // STRIAFREEZETHREE (SR9029): a typed `\n` is a line break
    }
}

#[cfg(test)]
mod striafreezemore_tests {
    use super::*;
    use crate::Kind;

    /// V1 = A[0,10)@0 then a 25-tick title "Hello" laid at 10 (selected).
    fn titled() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0)];
        let mut st = EditorState::new(tl);
        st.seek(10);
        assert_eq!(st.add_title("Hello", 25), Ok(()));
        st
    }

    fn text(st: &EditorState) -> Option<&str> {
        st.timeline.source_by_reel("T1").and_then(|s| s.title.as_deref())
    }

    /// `retitle Bye` retypes T1 in one undo step; one undo restores "Hello"; the same text pushes no step; bare is "Title".
    #[test]
    fn striafreezemore_retitle_one_undo_step() {
        let mut st = titled();
        let d = st.undo_depth();
        assert_eq!(st.verb("retitle  Bye "), Some(Ok(())));
        assert_eq!((text(&st), st.undo_depth()), (Some("Bye"), d + 1));
        assert_eq!(st.verb("retitle Bye"), Some(Ok(())));
        assert_eq!(st.undo_depth(), d + 1, "the same text pushes no undo step");
        assert!(st.undo());
        assert_eq!(text(&st), Some("Hello"), "one undo restores the old text");
        assert_eq!(st.verb("retitle"), Some(Ok(())));
        assert_eq!(text(&st), Some("Title"));
        assert_eq!(st.verb("retitled"), None, "not this word");
    }

    /// A media clip selected is `NoSource`; nothing selected is `NoClip`; neither pushes an undo step.
    #[test]
    fn striafreezemore_retitle_refuses_media_and_no_selection() {
        let mut st = titled();
        let d = st.undo_depth();
        st.select(0, 0).unwrap();
        assert_eq!(st.verb("retitle X"), Some(Err(EditError::NoSource)));
        st.deselect();
        assert_eq!(st.verb("retitle X"), Some(Err(EditError::NoClip)));
        assert_eq!((text(&st), st.undo_depth()), (Some("Hello"), d));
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
// ---- STRIAGAPSMORE (LEDGER SR969): `close-gaps sync` through the one commit (named tail block) ----
// Only the spans empty on every track close, every track moving alike (`Timeline::close_gaps_sync`), as ONE commit (one
// undo step); no selection is needed, and no such span commits nothing.
impl EditorState {
    /// Close every span empty on every track (one commit; none commits nothing).
    pub fn close_gaps_sync(&mut self) -> Result<(), EditError> {
        let tl = self.timeline.close_gaps_sync()?;
        if tl != self.timeline {
            self.commit(tl)?;
        }
        Ok(())
    }
}
// ---- STRIAXFORMMORE (LEDGER SR975): the placement's nudge words through the one commit (named tail block) ----
// `pip left|right|up|down` move the selected clip's rect by [`crate::Xform::NUDGE_STEP`], stopped at the frame's edges
// ([`crate::Xform::nudged`]), each ONE commit of SR879's [`EditorState::set_xform`]. Refused: no clip selected
// `EditError::NoClip`; an audio clip `EditError::Kind`; a rect that cannot move that way (at the edge, or the whole
// frame) `EditError::Xform`, committing nothing. Any other word falls through to SR938's presets / steps.
impl EditorState {
    /// The nudge words of [`EditorState::verb`]; `None` when `v` is none of them.
    fn xform_nudge_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        if let Some(r) = self.xkey_verb(v) { return Some(r); } let n = crate::Xform::NUDGE_STEP as i32; // STRIAXFORMKEYS (SR9049): `pip key|unkey`, `pip unkey all` (file tail)
        let (dx, dy) = match v.split_ascii_whitespace().collect::<Vec<&str>>().as_slice() {
            ["pip", "left"] => (-n, 0),
            ["pip", "right"] => (n, 0),
            ["pip", "up"] => (0, -n),
            ["pip", "down"] => (0, n),
            _ => return None,
        };
        let Some(cur) = self.selected().map(|c| c.xform_at(self.playhead)) else { return Some(Err(EditError::NoClip)) };
        Some(match cur.nudged(dx, dy) {
            Some(xf) => self.set_xform(xf),
            None => self.set_xform(cur).and(Err(EditError::Xform)),
        })
    }
}
// ---- STRIABINMORE (LEDGER SR976): one source range laid on several tracks in ONE commit (named tail block) ----
// THE placing road: `Timeline::place` on each named track in turn (each track's own Insert ripple / Overwrite hole, the
// same clip on every one, so the tracks stay in sync) and the ONE `commit`, so one undo restores all of them; any refusal
// commits nothing. SR852's `place_at_playhead` is its one-track case; the bin's unused AV reel lays its video and audio.
impl EditorState {
    /// Lay source `src` ticks `src_in..src_out` at the playhead on every track of `tracks` (`Timeline::place`, the first in `mode`, an InsertAll's later lays by Overwrite into its room, one
    /// on each, ONE commit); the clip on the first track is selected and the playhead moves to its end. No track:
    /// `EditError::NoTrack`.
    pub fn place_tracks_at_playhead(&mut self, tracks: &[usize], src: crate::SourceId, src_in: i64, src_out: i64, mode: crate::Mode) -> Result<(), EditError> {
        let (&first, rest) = tracks.split_first().ok_or(EditError::NoTrack)?;
        let clip = Clip::new(src, src_in, src_out, self.playhead);
        let mut tl = self.timeline.place(first, clip, mode)?;
        for &t in rest {
            tl = tl.place(t, clip, if mode == crate::Mode::InsertAll { crate::Mode::Overwrite } else { mode })?; // STRIAINSERTALLAV (SR9826): InsertAll's room is made once by the first lay; the rest drop into it (file tail)
        }
        self.commit(tl.link_laid(tracks, clip))?; // STRIALINKAUTOINSERT (SR9811): an AV lay's V / A pair linked, same commit (lib.rs tail)
        self.select_at(first, clip.at).unwrap_or_else(|_| self.deselect());
        self.seek(clip.end());
        Ok(())
    }
}

#[cfg(test)]
mod striabinmore_tests {
    use super::*;
    use crate::{Kind, Mode, SourceId};

    /// A 13..23 at 0 on V1 and A1; C (50 ticks) on no track.
    fn state() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_source("B", 50);
        tl.add_source("C", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        for t in 0..2 {
            tl.tracks[t].clips = alloc::vec![Clip::new(a, 13, 23, 0)];
        }
        EditorState::new(tl)
    }

    #[test]
    fn striabinmore_two_tracks_one_commit_one_undo() {
        let mut st = state();
        let tl0 = st.timeline.clone();
        st.seek(5);
        let c = Clip::new(SourceId(2), 0, 50, 5);
        assert_eq!(st.place_tracks_at_playhead(&[0, 1], SourceId(2), 0, 50, Mode::Insert), Ok(()));
        let want = tl0.place(0, c, Mode::Insert).unwrap().place(1, c, Mode::Insert).unwrap().link_laid(&[0, 1], c); // STRIALINKAUTOINSERT (SR9811): the AV lay links its pair
        assert_eq!(st.timeline, want);
        assert_eq!(st.timeline.tracks[0].clips, st.timeline.tracks[1].clips, "both tracks carry the same cut");
        assert_eq!((st.selection, st.selected(), st.playhead, st.undo_depth()), (Some((0, 1)), Some(Clip { group: 1, ..c }), 55, 1)); // STRIALINKAUTOINSERT (SR9811): the laid clip carries its link
        assert!(st.undo());
        assert_eq!(st.timeline, tl0, "ONE undo restores both tracks");
    }

    #[test]
    fn striabinmore_one_track_is_place_at_playhead() {
        let mut a = state();
        let mut b = state();
        a.seek(5);
        b.seek(5);
        assert_eq!(a.place_at_playhead(1, SourceId(1), 0, 10, Mode::Overwrite), Ok(()));
        assert_eq!(b.place_tracks_at_playhead(&[1], SourceId(1), 0, 10, Mode::Overwrite), Ok(()));
        assert_eq!((a.timeline.clone(), a.selection, a.playhead), (b.timeline.clone(), b.selection, b.playhead));
    }

    #[test]
    fn striabinmore_refusals_commit_nothing() {
        let mut st = state();
        let tl0 = st.timeline.clone();
        st.seek(5);
        assert_eq!(st.place_tracks_at_playhead(&[], SourceId(2), 0, 50, Mode::Insert), Err(EditError::NoTrack));
        assert_eq!(st.place_tracks_at_playhead(&[0, 7], SourceId(2), 0, 50, Mode::Insert), Err(EditError::NoTrack), "a missing second track");
        assert_eq!(st.place_tracks_at_playhead(&[0, 1], SourceId(2), 0, 51, Mode::Insert), Err(EditError::OutOfSource));
        assert_eq!((st.timeline.clone(), st.undo_depth(), st.playhead), (tl0, 0, 5));
    }
}
// ---- STRIATRACKGAINKEYSNEXT (LEDGER SR983): `mute <ch>` / `solo <ch>` on the NAMED track through the one commit (named tail block) ----
// SR837's words with a channel word (`mute A2`, `solo V1`; [`Timeline::track_named`], uppercase only): they toggle that
// track's flag with no selection needed (the selection stays), ONE `commit` each through `Timeline::set_track_flags` like
// SR837's toggles. A word naming no track, or an extra word, is refused `EditError::NoTrack` with the state kept. Bare
// `mute` / `solo` stay SR837's (`track_verb`, the selected clip's track).
impl EditorState {
    /// Toggle track `track`'s solo flag (`solo`) or mute flag (ONE commit; the selection untouched).
    pub fn toggle_track_flag(&mut self, track: usize, solo: bool) -> Result<(), EditError> {
        let t = self.timeline.tracks.get(track).ok_or(EditError::NoTrack)?;
        let (m, s) = if solo { (t.muted, !t.solo) } else { (!t.muted, t.solo) };
        let tl = self.timeline.set_track_flags(track, m, s)?;
        self.commit(tl)?;
        Ok(())
    }
    /// The `mute <ch>` / `solo <ch>` words of [`EditorState::verb`]; `None` for any other word.
    fn track_ch_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let mut w = v.split_ascii_whitespace();
        let solo = match w.next()? {
            "mute" => false,
            "solo" => true,
            _ => return None,
        };
        let ch = w.next()?;
        Some(match (self.timeline.track_named(ch), w.next()) {
            (Some(t), None) => self.toggle_track_flag(t, solo),
            _ => Err(EditError::NoTrack),
        })
    }
}

#[cfg(test)]
mod striatrackgainkeysnext_tests {
    use super::*;
    use crate::Kind;

    /// V1: A 0..20, A1: A 0..20, A2: A 0..20; nothing selected.
    fn state() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        for k in [Kind::Video, Kind::Audio, Kind::Audio] {
            let t = tl.add_track(k);
            tl.tracks[t].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        }
        EditorState::new(tl)
    }

    /// M3: `mute A2` / `solo V1` toggle the named track with no selection, ONE undo step each; the selection stays; undo
    /// restores; `mute V` names V1.
    #[test]
    fn striatrackgainkeysnext_mute_by_channel() {
        let mut st = state();
        let tl0 = st.timeline.clone();
        assert_eq!(st.verb("mute A2"), Some(Ok(())));
        assert_eq!((st.timeline.tracks[2].muted, st.timeline.tracks[1].muted, st.undo_depth()), (true, false, 1));
        assert_eq!(st.verb("solo V1"), Some(Ok(())));
        assert_eq!((st.timeline.tracks[0].solo, st.timeline.tracks[0].muted, st.undo_depth()), (true, false, 2));
        assert_eq!(st.selection, None);
        assert_eq!(st.verb("mute A2"), Some(Ok(())));
        assert!(!st.timeline.tracks[2].muted, "a toggle");
        st.undo();
        st.undo();
        st.undo();
        assert_eq!(st.timeline, tl0);
        st.select(1, 0).unwrap();
        assert_eq!(st.verb("mute V"), Some(Ok(())));
        assert_eq!((st.timeline.tracks[0].muted, st.timeline.tracks[1].muted, st.selection), (true, false, Some((1, 0))));
    }

    /// M3: each refusal is `NoTrack`, the state and the undo depth untouched; other words are not this one.
    #[test]
    fn striatrackgainkeysnext_channel_refusals() {
        let mut st = state();
        let tl0 = st.timeline.clone();
        for bad in ["mute A3", "solo V2", "mute a2", "mute X", "mute A2 A1", "solo V1 x"] {
            assert_eq!(st.verb(bad), Some(Err(EditError::NoTrack)), "{bad}");
        }
        assert_eq!((&st.timeline, st.undo_depth()), (&tl0, 0));
        assert_eq!(st.verb("mute"), Some(Ok(())), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); assert!(st.undo());
        assert_eq!(st.verb("muteA2"), None, "not this word");
    }
}
// ---- STRIAXFADEMORE (LEDGER SR980): the curve's word (named tail block) ----
// The one name of a crossfade curve, as the `xfade` words spell it (`xfade linear|equal`): the face's reading and the
// bracket's label (view.rs `paint_xfade_name`) both read it.
impl crate::Curve {
    /// `linear` or `equal`.
    pub fn word(self) -> &'static str {
        match self {
            crate::Curve::Linear => "linear",
            crate::Curve::EqualPower => "equal",
        }
    }
}
// ---- STRIAINSERTMARKSKEYSNEXT (LEDGER SR985): the all-tracks insert words and the insert target track (named tail block) ----
// `insert-all` (bare, or SR852's `<reel> <in> <out>`) and `insert-marked-all` are SR852's / SR905's roads in
// `Mode::InsertAll`: THE one `Timeline::place` ripples every track, the ONE `commit` makes it one undo step. `target`
// sets the insert words' target track: session state like `selection` (not in the Timeline, not in the EDL, no undo step,
// the document stays clean). `target` alone cycles off -> track 0 -> ... -> the last -> off; `target V2` / `target A1` name
// a track by its `Timeline::track_number` label; `target off` clears it; an unknown label (or more words) is
// `EditError::NoTrack`. Every insert road (`insert_selected`, `insert_reel`, `place_marked`: all six insert words) lays on
// the target when one is set; a target of another kind than the road's own track is `EditError::Kind` (`move_clip`'s rule).
// NLE-INSERT-TARGET-PAINT: view.rs `paint_target` marks the target row on both faces (STRIATARGETPAINT SR9197; the header click BUILT by SR9215, `retrack` moves the target). NLE-INSERT-KERNEL: the Player's `A` steps the target (STRIAKTARGET SR9182).
impl EditorState {
    /// The track an insert road lays on: the target when one is set (another kind than `track`'s: `Kind`; gone:
    /// `NoTrack`), else `track`.
    fn aim(&self, track: usize) -> Result<usize, EditError> {
        let Some(t) = self.target else { return Ok(track) };
        let to = self.timeline.tracks.get(t).ok_or(EditError::NoTrack)?.kind;
        let from = self.timeline.tracks.get(track).ok_or(EditError::NoTrack)?.kind;
        if to != from {
            return Err(EditError::Kind);
        }
        Ok(t)
    }
    /// Set (or clear) the insert words' target track; no such track: `NoTrack`. No undo step.
    pub fn set_target(&mut self, target: Option<usize>) -> Result<(), EditError> {
        if target.is_some_and(|t| t >= self.timeline.tracks.len()) {
            return Err(EditError::NoTrack);
        }
        self.target = target;
        Ok(())
    }
    /// The target track's label (`V2`, `A1`); `None` with no target.
    pub fn target_label(&self) -> Option<alloc::string::String> {
        let t = self.target?;
        let k = self.timeline.tracks.get(t)?.kind;
        let n = self.timeline.track_number(t)?;
        Some(alloc::format!("{}{n}", if k == crate::Kind::Video { 'V' } else { 'A' }))
    }
    /// The `target` words of [`EditorState::verb`]; `None` for any other word.
    fn target_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let mut w = v.split_ascii_whitespace();
        if w.next()? != "target" {
            return None;
        }
        let arg = w.next();
        if w.next().is_some() {
            return Some(Err(EditError::NoTrack));
        }
        let n = self.timeline.tracks.len();
        let to = match arg {
            None => match self.target {
                None if n > 0 => Some(0),
                Some(t) if t + 1 < n => Some(t + 1),
                _ => None,
            },
            Some("off") => None,
            Some(l) => match track_by_label(&self.timeline, l) {
                Some(t) => Some(t),
                None => return Some(Err(EditError::NoTrack)),
            },
        };
        Some(self.set_target(to))
    }
}

/// `V2` / `a1` -> the index of the second video / first audio track; `None` for any other word or a missing track.
fn track_by_label(tl: &Timeline, l: &str) -> Option<usize> {
    let k = match l.as_bytes().first()? {
        b'V' | b'v' => crate::Kind::Video,
        b'A' | b'a' => crate::Kind::Audio,
        _ => return None,
    };
    let n = l.get(1..)?.parse::<usize>().ok()?.checked_sub(1)?;
    tl.tracks.iter().enumerate().filter(|(_, t)| t.kind == k).nth(n).map(|(i, _)| i)
}

#[cfg(test)]
mod striainsertmarkskeysnext_tests {
    use super::*;
    use crate::{Kind, Mode, SourceId};

    /// SR852's cut list (A 13..23 at 0, B 0..10 at 10, A 23..33 at 25) on V1 and A1, and an empty V2 (index 2).
    fn state() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.add_track(Kind::Video);
        for t in 0..2 {
            tl.tracks[t].clips = alloc::vec![Clip::new(a, 13, 23, 0), Clip::new(b, 0, 10, 10), Clip::new(a, 23, 33, 25)];
        }
        EditorState::new(tl)
    }

    /// `insert-all` at 15 with B selected: V1 is place's Insert, A1 is split at 15 and rippled by 10; ONE undo restores.
    #[test]
    fn striainsertmarkskeysnext_insert_all_ripples_every_track_and_undoes_once() {
        let mut st = state();
        let tl0 = st.timeline.clone();
        st.select(0, 1).unwrap();
        st.seek(15);
        assert_eq!(st.verb("insert-all"), Some(Ok(())));
        let want = tl0.place(0, Clip::new(SourceId(1), 0, 10, 15), Mode::InsertAll).unwrap();
        assert_eq!(st.timeline, want);
        assert_eq!(st.timeline.tracks[0], tl0.place(0, Clip::new(SourceId(1), 0, 10, 15), Mode::Insert).unwrap().tracks[0]);
        let a1 = &st.timeline.tracks[1].clips;
        assert_eq!(a1[..], [Clip::new(SourceId(0), 13, 23, 0), Clip::new(SourceId(1), 0, 5, 10), Clip::new(SourceId(1), 5, 10, 25), Clip::new(SourceId(0), 23, 33, 35)]);
        assert!(st.timeline.tracks[2].clips.is_empty());
        assert_eq!((st.selection, st.playhead, st.undo_depth()), (Some((0, 2)), 25, 1));
        assert_eq!(st.verb("undo"), Some(Ok(())));
        assert_eq!(st.timeline, tl0, "ONE undo restores");
    }

    /// `insert-marked-all` into 5..9 ripples A1 by 4 from 5; `insert-all A 13 23` names the range; malformed shapes are
    /// `InsertForm`.
    #[test]
    fn striainsertmarkskeysnext_marked_and_reel_shapes() {
        let mut st = state();
        st.timeline = st.timeline.set_marks((Some(5), Some(9))).unwrap();
        let tl0 = st.timeline.clone();
        st.select(0, 1).unwrap();
        assert_eq!(st.verb("insert-marked-all"), Some(Ok(())));
        assert_eq!(st.timeline, tl0.place(0, Clip::new(SourceId(1), 0, 4, 5), Mode::InsertAll).unwrap());
        assert_eq!(st.timeline.tracks[1].clips[1], Clip::new(SourceId(0), 18, 23, 9), "A1's head split at 5, its tail at 9");
        assert_eq!(st.timeline.marks, (Some(5), Some(9)), "marks kept");
        let mut s = state();
        s.seek(10);
        assert_eq!(s.verb("insert-all A 0 5"), Some(Ok(())));
        assert_eq!(s.timeline.tracks[1].clips[1], Clip::new(SourceId(1), 0, 10, 15), "A1's clip at 10 moved by 5");
        for v in ["insert-all A", "insert-all A 1 2 3", "insert-marked-all now"] {
            assert_eq!(s.verb(v), Some(Err(EditError::InsertForm)), "{v}");
        }
    }

    /// `target V2` steers `insert` onto V2 (V1 untouched); a target of the other kind is `Kind`; the target words take no
    /// undo step and leave the timeline; `target` alone cycles and wraps to off; unknown labels are `NoTrack`.
    #[test]
    fn striainsertmarkskeysnext_target_steers_the_insert_roads() {
        let mut st = state();
        let tl0 = st.timeline.clone();
        assert_eq!(st.verb("target V2"), Some(Ok(())));
        assert_eq!((st.target, st.target_label().as_deref(), st.undo_depth()), (Some(2), Some("V2"), 0));
        assert_eq!(st.timeline, tl0, "the target is not the document");
        st.select(0, 1).unwrap();
        st.seek(5);
        assert_eq!(st.verb("insert"), Some(Ok(())));
        assert_eq!(st.timeline, tl0.place(2, Clip::new(SourceId(1), 0, 10, 5), Mode::Insert).unwrap());
        assert_eq!(st.timeline.tracks[0], tl0.tracks[0], "V1 untouched");
        assert_eq!(st.selection, Some((2, 0)), "the laid clip on V2 selected");
        assert_eq!(st.verb("target a1"), Some(Ok(())));
        st.select(0, 0).unwrap();
        let before = st.timeline.clone();
        assert_eq!(st.verb("insert"), Some(Err(EditError::Kind)));
        assert_eq!(st.verb("insert A 0 5"), Some(Err(EditError::Kind)), "the reel's first track is V1");
        assert_eq!(st.timeline, before);
        assert_eq!(st.verb("target off"), Some(Ok(())));
        assert_eq!(st.target, None);
        for want in [Some(0), Some(1), Some(2), None] {
            assert_eq!(st.verb("target"), Some(Ok(())));
            assert_eq!(st.target, want);
        }
        for v in ["target V3", "target A0", "target X1", "target V1 now"] {
            assert_eq!(st.verb(v), Some(Err(EditError::NoTrack)), "{v}");
        }
        assert_eq!(st.verb("targets"), None);
    }
}
// ---- STRIAKSLIP (LEDGER SR9002): the face's slip / slide step words in THE dispatch (named tail block) ----
// Lifted from stria's nle_face.rs (SR737 / SR752): a key or a button carries no number, so `slip-` / `slip+` / `slide-` /
// `slide+` are SR704's `slip <d>` / `slide <d>` at one frame (the time base is `1/fps`: one frame is one tick), and
// `slip-10` ... the same at [`SLIP_STEP`]. `EditorState::verb` takes them, so the host face and the kernel Player (its
// `,` / `.` keys) reach ONE rule through ONE dispatch, one commit each.

/// NLE3ESLIPSTEP (SR752): the coarse slip / slide step (frames = ticks), the Ctrl / Cmd chords' count.
pub const SLIP_STEP: i64 = 10;

/// `slip-` -> `slip -1`, `slip+` -> `slip 1`, `slide-` -> `slide -1`, `slide+` -> `slide 1` (one frame, in ticks);
/// `slip-10` -> `slip -10` ... (the count exactly [`SLIP_STEP`]); the same for `nudge` and `roll` (STRIAHOSTROADS E, SR1354:
/// the host face's prefixes over the one step rule, so `nudge-10` / `roll+10` are THE dispatch's words on both faces); None
/// for any other word.
pub fn slipslide_word(v: &str) -> Option<alloc::string::String> {
    let (word, rest) = if let Some(r) = v.strip_prefix("slip") {
        ("slip", r)
    } else if let Some(r) = v.strip_prefix("slide") {
        ("slide", r)
    } else if let Some(r) = v.strip_prefix("nudge") {
        ("nudge", r) // STRIANUDGE (SR855) / STRIAHOSTROADS E (SR1354): `nudge±` / `nudge±10` -> `nudge <d>`, the host face's rewrite moved here
    } else {
        ("roll", v.strip_prefix("roll")?) // STRIAROLLKEYS (SR893) / SR1354: `roll±10` -> `roll <d>` (SR851's `roll <d>`)
    };
    let (sign, count) = match rest.as_bytes().first().copied()? {
        b'-' => (-1i64, &rest[1..]),
        b'+' => (1, &rest[1..]),
        _ => return None,
    };
    let step = match count {
        "" => 1,
        c if c.bytes().all(|b| b.is_ascii_digit()) && c.parse::<i64>() == Ok(SLIP_STEP) => SLIP_STEP,
        _ => return None,
    };
    Some(alloc::format!("{word} {}", sign * step))
}
// ---- STRIAKUNDOHIST (LEDGER SR9004): the count jump `undo <n>` / `redo <n>`, lifted from the host face (named tail block) ----
// SR934's rule, moved here unchanged from `stria::nle_face` `Face::undo_jump_verb` so both faces run ONE copy (the host
// face's word and the kernel Player's digit after `H`): `undo <n>` / `redo <n>` step the ONE `undo` / `redo` n times (n in
// 1..=the stack's depth), so every step stays its own entry and `redo <n>` returns exactly. The line names where it landed
// through SR876's names: the oldest of the n entries undone (`history(n)` read BEFORE stepping), or the newest entry after
// a redo (`history(1)`); an unnamed step reads `(unnamed)`. Any other count is refused by name and nothing moves.
impl EditorState {
    /// `undo <n>` / `redo <n>`: the steps and the landing line, or the refusal line; `None` for any other word.
    pub fn undo_jump_word(&mut self, v: &str) -> Option<alloc::string::String> {
        let (back, arg) = match (v.strip_prefix("undo "), v.strip_prefix("redo ")) {
            (Some(a), _) => (true, a.trim()),
            (_, Some(a)) => (false, a.trim()),
            _ => return None,
        };
        let (word, depth) = if back { ("undo", self.undo_depth()) } else { ("redo", self.redo_depth()) };
        let n = match arg.parse::<usize>() {
            Ok(n) if depth > 0 && (1..=depth).contains(&n) => n,
            _ if depth == 0 => return Some(alloc::format!("{word}: nothing to {word}")),
            _ => return Some(alloc::format!("{word}: {arg:?} is not a count 1..={depth}")),
        };
        let name = |w: Option<&str>| w.map_or_else(|| alloc::string::String::from("(unnamed)"), |w| alloc::format!("{w:?}"));
        Some(if back {
            let at = name(self.history(n).last().and_then(|&(_, w)| w));
            for _ in 0..n {
                self.undo();
            }
            alloc::format!("undo {n}: back to before {at}")
        } else {
            for _ in 0..n {
                self.redo();
            }
            let at = name(self.history(1).first().and_then(|&(_, w)| w));
            alloc::format!("redo {n}: forward to after {at}")
        })
    }
}

// ---- STRIAMULTISELECTNEXT (LEDGER SR998): a set's transitioned cuts follow it across tracks (named tail block) ----
// Tests only: the carry lives in lib.rs `Timeline::carry_cuts`, read by `move_many_track`'s one `retarget_transitions`.
#[cfg(test)]
mod striamultiselectnext_tests {
    use super::*;
    use crate::{Curve, Kind, TransitionKind};

    /// V1: A 0..10 at 0, B 0..10 at 10, a 4-tick dissolve on the cut at 10; A1 empty; V2 (track 2) empty.
    fn state() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 10, 10)];
        let tl = tl.add_transition(0, 10, TransitionKind::Dissolve, 4).unwrap();
        let mut st = EditorState::new(tl);
        st.select(0, 0).unwrap();
        st.select_add(0, 1).unwrap();
        st
    }

    #[test]
    fn striamultiselectnext_set_carries_its_dissolve_down_a_track() {
        let mut st = state();
        let tl0 = st.timeline.clone();
        assert_eq!(st.move_set_track(2, 5), Ok(()));
        assert!(st.timeline.tracks[0].clips.is_empty() && st.timeline.tracks[0].transitions.is_empty());
        let ats: Vec<i64> = st.timeline.tracks[2].clips.iter().map(|c| c.at).collect();
        assert_eq!(ats, alloc::vec![5, 15]);
        let xs: Vec<(i64, i64)> = st.timeline.tracks[2].transitions.iter().map(|x| (x.at, x.dur)).collect();
        assert_eq!(xs, alloc::vec![(15, 4)], "the dissolve rides with its two clips");
        assert_eq!(st.undo_depth(), 1, "ONE commit");
        assert!(st.undo());
        assert_eq!(st.timeline, tl0);
    }

    #[test]
    fn striamultiselectnext_half_picked_cut_still_refused() {
        let st = state();
        assert_eq!(st.timeline.move_many_track(&[(0, 1)], 2, 5), Err(EditError::Transition), "the outgoing stays behind");
        assert_eq!(st.timeline.move_many_track(&[(0, 0)], 2, 5), Err(EditError::Transition), "the incoming stays behind");
    }

    #[test]
    fn striamultiselectnext_audio_xfade_follows_the_set() {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.add_track(Kind::Audio);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 10, 10)];
        let tl = tl.add_audio_xfade(0, 10, 4, Curve::EqualPower).unwrap();
        let moved = tl.move_many_track(&[(0, 0), (0, 1)], 2, 3).unwrap();
        let xs: Vec<(usize, i64, i64)> = moved.audio_xfades.iter().map(|x| (x.track, x.at, x.dur)).collect();
        assert_eq!(xs, alloc::vec![(2, 13, 4)]);
        assert!(moved.tracks[0].clips.is_empty());
        assert_eq!(tl.move_many_track(&[(0, 1)], 2, 3), Err(EditError::Transition), "half picked: refused");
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
        self.commit(tl)?;
        Ok(())
    }
    /// The last marker at or before the playhead spanning to the playhead: ONE commit. Refused: no such marker, or it
    /// already ends there (`EditError::Marker`).
    pub fn range_marker(&mut self) -> Result<(), EditError> {
        let at = self.timeline.marker_before(self.playhead).ok_or(EditError::Marker)?.at;
        let tl = self.timeline.range_marker(at, self.playhead - at).ok_or(EditError::Marker)?;
        self.commit(tl)?;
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

// ---- STRIATRACKGAINTHREE (LEDGER SR9024): `track-gain <ch> [<dB>]` / `track-gain- <ch>` / `track-gain+ <ch>` on the NAMED track (named tail block) ----
// SR864 / SR901's words with a channel word (`track-gain A2 -6`, `track-gain- V1`; [`Timeline::track_named`], uppercase
// only): they act on that track with no selection needed (the selection stays), through ONE mechanism,
// [`EditorState::set_track_gain_at`] (SR864's `set_selected_track_gain` is that call on the selection's track): ONE `commit`,
// the same gain commits nothing. `track-gain <ch>` is unity. A second word that is not a channel (`-6`) is not this
// word (SR864 / SR901 read it); a channel naming no track is `EditError::NoTrack`; a bad number, an extra word or a gain
// past the clip range is `EditError::Gain`; the state stays.
impl EditorState {
    /// Track `track`'s gain set to `cdb` centi-dB (`Timeline::set_track_gain`, ONE commit; the same gain commits
    /// nothing; `NoTrack` for no such track).
    pub fn set_track_gain_at(&mut self, track: usize, cdb: i32) -> Result<(), EditError> {
        let t = self.timeline.tracks.get(track).ok_or(EditError::NoTrack)?;
        if t.gain_cdb == cdb {
            return Ok(());
        }
        let tl = self.timeline.set_track_gain(track, cdb)?;
        self.commit(tl)?;
        Ok(())
    }
    /// The channel forms of the track gain words of [`EditorState::verb`]; `None` for any other word.
    fn track_gain_ch_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let mut w = v.split_ascii_whitespace();
        let step = match w.next()? {
            "track-gain" => 0,
            "track-gain-" => -GAIN_STEP_CDB,
            "track-gain+" => GAIN_STEP_CDB,
            _ => return None,
        };
        let ch = w.next()?;
        edl::channel(ch)?;
        let Some(t) = self.timeline.track_named(ch) else { return Some(Err(EditError::NoTrack)) };
        let g = self.timeline.tracks[t].gain_cdb;
        Some(match (step, w.next(), w.next()) {
            (0, None, _) => self.set_track_gain_at(t, 0),
            (0, Some(db), None) => cdb_of(db).map_or(Err(EditError::Gain), |cdb| self.set_track_gain_at(t, cdb)),
            (s, None, _) if s != 0 => self.set_track_gain_at(t, g.saturating_add(s)),
            _ => Err(EditError::Gain),
        })
    }
}

#[cfg(test)]
mod striatrackgainthree_tests {
    use super::*;
    use crate::Kind;

    /// V1: A 0..20, A1: A 0..20, A2: A 0..20; the clip on V1 selected.
    fn state() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        for k in [Kind::Video, Kind::Audio, Kind::Audio] {
            let t = tl.add_track(k);
            tl.tracks[t].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        }
        let mut st = EditorState::new(tl);
        st.select(0, 0).unwrap();
        st
    }

    /// M3: the channel forms set / step the NAMED track (not the selection's), ONE undo step each, the same gain none;
    /// `track-gain <ch>` is unity; undo restores; the bare forms stay SR864 / SR901's (the selection's track).
    #[test]
    fn striatrackgainthree_track_gain_by_channel() {
        let mut st = state();
        let tl0 = st.timeline.clone();
        assert_eq!(st.verb("track-gain A2 -6"), Some(Ok(())));
        assert_eq!((st.timeline.tracks[2].gain_cdb, st.timeline.tracks[0].gain_cdb, st.undo_depth()), (-600, 0, 1));
        assert_eq!(st.verb("track-gain A2 -6.0"), Some(Ok(())));
        assert_eq!(st.undo_depth(), 1, "the same gain commits nothing");
        assert_eq!(st.verb("track-gain- A2"), Some(Ok(())));
        assert_eq!(st.verb("track-gain+ A"), Some(Ok(())));
        assert_eq!((st.timeline.tracks[2].gain_cdb, st.timeline.tracks[1].gain_cdb, st.undo_depth()), (-700, 100, 3));
        assert_eq!(st.verb("track-gain A2"), Some(Ok(())));
        assert_eq!((st.timeline.tracks[2].gain_cdb, st.undo_depth(), st.selection), (0, 4, Some((0, 0))));
        assert_eq!(st.verb("track-gain -3"), Some(Ok(())));
        assert_eq!(st.timeline.tracks[0].gain_cdb, -300, "bare: the selection's track");
        for _ in 0..5 {
            st.undo();
        }
        assert_eq!(st.timeline, tl0);
        st.selection = None;
        assert_eq!(st.verb("track-gain V1 2.5"), Some(Ok(())));
        assert_eq!(st.timeline.tracks[0].gain_cdb, 250, "no selection needed");
    }

    /// M3: each refusal by name, the state and the undo depth untouched; other words are not this one.
    #[test]
    fn striatrackgainthree_track_gain_channel_refusals() {
        let mut st = state();
        let tl0 = st.timeline.clone();
        for bad in ["track-gain A3 -6", "track-gain V2", "track-gain- A9", "track-gain+ V2"] {
            assert_eq!(st.verb(bad), Some(Err(EditError::NoTrack)), "{bad}");
        }
        for bad in ["track-gain A2 x", "track-gain A2 -6 1", "track-gain A2 30", "track-gain- A2 1", "track-gain+ V1 x"] {
            assert_eq!(st.verb(bad), Some(Err(EditError::Gain)), "{bad}");
        }
        assert_eq!((&st.timeline, st.undo_depth()), (&tl0, 0));
        assert_eq!(st.verb("track-gain a2"), Some(Err(EditError::Gain)), "lowercase: not a channel, SR864's number refusal");
        assert_eq!(st.verb("track-gainA2"), None, "not this word");
    }
}
// ---- STRIAUNDOTHREE (LEDGER SR9027): the redo entries' words (named tail block) ----
// SR876's [`UndoNames`] keeps the redo entries' words in lockstep with the redo stack but only the undo side had a reader;
// [`EditorState::redo_history`] is the ONE reader of the redo side (the host face's history note lists them).

impl EditorState {
    /// The top `n` redo entries, next first: `(the redo count that reaches it, 1 = the next redo; its word, None when
    /// unnamed)`.
    pub fn redo_history(&self, n: usize) -> Vec<(usize, Option<&str>)> {
        let depth = self.redo.len();
        let names = &self.hist.redo;
        (0..n.min(depth)).map(|k| (k + 1, names.len().checked_sub(k + 1).and_then(|j| names[j].as_deref()))).collect()
    }
}

// ---- STRIAGAPSTHREE (LEDGER SR9028): `close-gaps keep` through the one commit (named tail block) ----
// The selected clip's track closes its gaps but leaves open an inner gap carrying a black fade (`Timeline::close_gaps_keep`),
// as ONE commit (one undo step); nothing selected is `EditError::NoClip`, and nothing to close commits nothing.
impl EditorState {
    /// Close the selected clip's track's gaps, keeping each faded gap open (one commit; nothing to close commits nothing).
    pub fn close_gaps_keep(&mut self) -> Result<(), EditError> {
        let (track, _) = self.selection.ok_or(EditError::NoClip)?;
        let tl = self.timeline.close_gaps_keep(track)?;
        if tl != self.timeline {
            self.commit(tl)?;
        }
        Ok(())
    }
}

// ---- STRIACLIPSPEEDTHREE (LEDGER SR9031): the trim keys step one timeline tick on a fast clip (named tail block) ----
// `[ ] { }` moved the edge one SOURCE tick, which on a clip faster than 1x can leave the drawn edge where it was (2x: half a
// tick). On such a clip a key goes through THE `trim_by_ticks` (one TIMELINE tick through `src_at`, never 0 source ticks
// above 1x); at 1x the two are the same and below 1x one source tick stays the step (a timeline tick can round to a hold).
// `rtrim` keeps its documented source ticks.
impl EditorState {
    /// A trim key on the selected clip's `edge` by `d`: timeline ticks ([`EditorState::trim_by_ticks`]) on a clip faster
    /// than 1x, else source ticks ([`EditorState::trim`]; nothing selected is its `NoClip`).
    pub fn key_trim(&mut self, edge: Edge, d: i64) -> Result<(), EditError> {
        match self.selected() {
            Some(c) if c.rate_q16 > 0x1_0000 => self.trim_by_ticks(edge, d),
            _ => self.trim(edge, d),
        }
    }
}
// ---- STRIAZOOMFITTHREE (LEDGER SR9040): the squeeze, a zoom below one px per tick (named tail block) ----
// `EditorState.squeeze` is ticks per `zoom` px: 1 at every zoom from ZOOM_MIN up (every geometry then equals the old one),
// above 1 only at ZOOM_MIN. A fit of a range wider than `w` ticks sets the smallest squeeze that puts it inside `w` px;
// `zoom-` at ZOOM_MIN doubles it (to [`SQUEEZE_MAX`]), `zoom+` while squeezed halves it, `zoom0` resets it. View state,
// like the zoom: no undo step, not in the EDL. The Layout copies it (view.rs `Layout.squeeze`).

/// The widest squeeze (ticks per px).
pub const SQUEEZE_MAX: u32 = 1 << 20;

/// The squeeze a fit of `span` ticks into `w` px needs: 1 when it fits at one px per tick, else ceil(span / w).
fn squeeze_of(w: u32, span: i64) -> u32 {
    let w = w.max(1) as i64;
    if span <= w {
        return 1;
    }
    ((span + w - 1) / w).min(SQUEEZE_MAX as i64) as u32
}

impl EditorState {
    /// The zoom step below the floor: true when it moved (or held) the squeeze, false for the old zoom rule.
    fn squeeze_by(&mut self, step: i32) -> bool {
        let n = step.unsigned_abs().min(8);
        if step < 0 && self.zoom <= ZOOM_MIN {
            self.zoom = ZOOM_MIN;
            self.squeeze = (self.squeeze.max(1) as u64 * (1u64 << n)).min(SQUEEZE_MAX as u64) as u32;
            return true;
        }
        if step > 0 && self.squeeze > 1 {
            self.squeeze = (self.squeeze >> n).max(1);
            return true;
        }
        false
    }
    /// The view scale `(zoom, squeeze)`: `zoom` px per `squeeze` ticks (what a "zoom changed" test compares).
    pub fn scale(&self) -> (u32, u32) {
        (self.zoom, self.squeeze)
    }
}

// ---- STRIAFREEZETHREE (LEDGER SR9029): the typed line break and the title-style word as ONE commit (named tail block) ----
// A face word is one line of text, so the `title` / `retitle` words read the two characters `\n` as a line break
// (`title_lines`); the EDL's own quoting is unchanged. `title-style` sets the selected clip's title source's
// [`crate::TitleStyle`] through `Timeline::set_title_style` in ONE commit: bare `title-style` is the default style,
// `title-style size=N align=left|centre|right ink=RRGGBB` (any subset) changes those over the current style.

/// STRIAFREEZETHREE: a typed title text with each two-character `\n` read as a line break (LF).
pub fn title_lines(text: &str) -> alloc::string::String {
    text.replace("\\n", "\n")
}

impl EditorState {
    /// STRIAFREEZETHREE: the selected clip's title source styled `style`: ONE commit, so undo restores the old style; the same
    /// style is Ok with no commit. Refused by name: no selection `NoClip`; a media reel `NoSource`.
    pub fn title_style(&mut self, style: crate::TitleStyle) -> Result<(), EditError> {
        let c = self.selected().ok_or(EditError::NoClip)?;
        if self.clip_title_style(c) == Some(style) { // STRIATITLESTYLEHOVER (SR9910): the one per-clip title lookup (file tail)
            return Ok(());
        }
        let tl = self.timeline.set_title_style(c.src, style)?;
        self.commit(tl)?;
        Ok(())
    }
    /// STRIAFREEZETHREE: the `title-style [<key=value...>]` word (`None` for any other word); unreadable pairs `Style`.
    fn title_style_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let words = if v == "title-style" { "" } else { v.strip_prefix("title-style ")?.trim() };
        if words.is_empty() {
            return Some(self.title_style(crate::TitleStyle::DEFAULT));
        }
        let now = match self.selected_title_style() { Ok(s) => s, Err(e) => return Some(Err(e)) }; // STRIATITLESTYLEFACE (SR9077): the one selected-title lookup (file tail)
        Some(now.with_words(words).ok_or(EditError::Style).and_then(|s| self.title_style(s)))
    }
}

#[cfg(test)]
mod striafreezethree_tests {
    use super::*;
    use crate::{Kind, TitleAlign, TitleStyle};

    /// V1 = A[0,10)@0 then a 25-tick title "Hello" laid at 10 (selected).
    fn titled() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0)];
        let mut st = EditorState::new(tl);
        st.seek(10);
        assert_eq!(st.add_title("Hello", 25), Ok(()));
        st
    }

    fn style(st: &EditorState) -> Option<TitleStyle> {
        st.timeline.source_by_reel("T1").map(|s| s.title_style)
    }

    /// `title-style` pairs commit one undo step; the same style none; bare resets; bad pairs `Style`.
    #[test]
    fn striafreezethree_title_style_one_undo_step() {
        let mut st = titled();
        let d = st.undo_depth();
        assert_eq!(st.verb("title-style size=15 align=left ink=FFCC00"), Some(Ok(())));
        let s = TitleStyle { size: 15, align: TitleAlign::Left, ink: [0xFF, 0xCC, 0x00] };
        assert_eq!((style(&st), st.undo_depth()), (Some(s), d + 1));
        assert_eq!(st.verb("title-style align=left"), Some(Ok(())), "the same style");
        assert_eq!(st.undo_depth(), d + 1, "no step for the same style");
        assert_eq!(st.verb("title-style align=right"), Some(Ok(())));
        assert_eq!(style(&st), Some(TitleStyle { align: TitleAlign::Right, ..s }), "a subset keeps the rest");
        assert!(st.undo());
        assert_eq!(style(&st), Some(s), "one undo restores");
        assert_eq!(st.verb("title-style"), Some(Ok(())));
        assert_eq!(style(&st), Some(TitleStyle::DEFAULT), "bare resets");
        let d = st.undo_depth();
        assert_eq!(st.verb("title-style size=99"), Some(Err(EditError::Style)));
        assert_eq!(st.verb("title-style font=sans"), Some(Err(EditError::Style)));
        assert_eq!(st.undo_depth(), d, "a refusal commits nothing");
        assert_eq!(st.verb("title-styles"), None, "not this word");
    }

    /// A media reel is `NoSource`, no selection `NoClip`.
    #[test]
    fn striafreezethree_title_style_refusals() {
        let mut st = titled();
        assert_eq!(st.select_at(0, 3), Ok(()));
        assert_eq!(st.verb("title-style size=20"), Some(Err(EditError::NoSource)));
        assert_eq!(st.verb("title-style"), Some(Err(EditError::NoSource)));
        st.deselect();
        let ph = st.playhead; st.playhead = st.timeline.end() + 10; // NOSEL-VERBS-ALL NV3 (SR1391): measured where nothing is under the playhead (at the old playhead the word now acts on the clip there)
        assert_eq!(st.verb("title-style size=20"), Some(Err(EditError::NoClip)));
        assert_eq!(st.verb("title-style"), Some(Err(EditError::NothingUnder))); // NOSEL-VERBS-ALL NV3 (SR1391): was Some(Err(EditError::NoClip))
        st.playhead = ph;
    }

    /// `retitle` reads a typed `\n` as a line break; a text with none is unchanged.
    #[test]
    fn striafreezethree_typed_line_break() {
        assert_eq!(title_lines("Top\\nBottom"), "Top\nBottom");
        assert_eq!(title_lines("Hello"), "Hello");
        let mut st = titled();
        assert_eq!(st.verb("retitle One\\nTwo"), Some(Ok(())));
        assert_eq!(st.timeline.source_by_reel("T1").and_then(|s| s.title.as_deref()), Some("One\nTwo"));
    }
}
// ---- STRIAMARKERRANGES (LEDGER SR9052): range ends as marker jump targets; marks to a marker's range (named tail block) ----
// A ranged marker (`Marker.len > 0`, SR984) has two jump targets for SR894's `marker-` / `marker+`: its `at` and its end
// `at + len` (`marker_jump_targets`, the `Jump::Marker` list `jump` walks, sorted, one entry per tick). `marker marks` sets
// the export marks (`Timeline::marks`) to the range of the last marker at or before the playhead through SR723's
// `set_marks` (ONE commit, or none when the marks already equal it). Refused as `EditError::Marker` with no commit: no
// marker at or before the playhead, or that marker is a point (`len == 0`).

/// STRIAMARKERRANGES (SR9052): exactly the two words `marker marks` (whitespace trimmed).
pub fn marker_marks_word(v: &str) -> bool {
    let mut w = v.split_ascii_whitespace();
    w.next() == Some("marker") && w.next() == Some("marks") && w.next().is_none()
}

impl EditorState {
    /// The marker jump targets: every marker's `at` and every ranged marker's end `at + len`, sorted ascending, deduped.
    pub fn marker_jump_targets(&self) -> Vec<i64> {
        let mut t: Vec<i64> = self.timeline.markers.iter().flat_map(|m| core::iter::once(m.at).chain((m.len > 0).then_some(m.at + m.len))).collect();
        t.sort_unstable();
        t.dedup();
        t
    }
    /// The export marks set to the range of the last marker at or before the playhead (SR723's `set_marks`: one commit,
    /// or none when the marks already equal it). Refused: no such marker, or it is a point marker (`EditError::Marker`).
    pub fn marks_to_marker(&mut self) -> Result<(), EditError> {
        let m = self.timeline.marker_before(self.playhead).ok_or(EditError::Marker)?;
        if m.len <= 0 {
            return Err(EditError::Marker);
        }
        let (a, b) = (m.at, m.at + m.len);
        self.set_marks((Some(a), Some(b)))
    }
    /// The `marker marks` word of [`EditorState::verb`]; `None` for any other word.
    fn marker_marks_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        marker_marks_word(v).then(|| self.marks_to_marker())
    }
}

#[cfg(test)]
mod striamarkerranges_tests {
    use super::*;
    use crate::Kind;

    /// One 35-tick clip; marker A at 5 spanning 4 (end 9), marker B at 12 (a point).
    fn state() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 35, 0)];
        let tl = tl.mark(5, "A").unwrap().mark(12, "B").unwrap().range_marker(5, 4).unwrap();
        EditorState::new(tl)
    }

    /// STRIAMARKERRANGES M3: a range end is a `marker+` / `marker-` stop between the markers; an end on the next marker's
    /// tick is one target; a jump is not an undo step.
    #[test]
    fn striamarkerranges_range_end_is_a_jump_target() {
        let mut st = state();
        assert_eq!(st.jump_targets(Jump::Marker), alloc::vec![5, 9, 12]);
        for want in [5, 9, 12, 12] {
            assert_eq!(st.verb("marker+"), Some(Ok(())));
            assert_eq!(st.playhead, want);
        }
        for want in [9, 5, 5] {
            assert_eq!(st.verb("marker-"), Some(Ok(())));
            assert_eq!(st.playhead, want);
        }
        assert_eq!(st.undo_depth(), 0, "a jump is not an undo step");
        st.timeline = st.timeline.range_marker(5, 7).unwrap();
        assert_eq!(st.jump_targets(Jump::Marker), alloc::vec![5, 12], "A's end on B's tick: one target");
    }

    /// STRIAMARKERRANGES M3: `marker marks` sets the export marks to the range of the marker at or before the playhead in
    /// ONE undo step; again, nothing; at a point marker or before every marker, `Marker` and no step.
    #[test]
    fn striamarkerranges_marks_to_marker_is_one_commit() {
        let mut st = state();
        assert_eq!(st.verb("marker marks"), Some(Err(EditError::Marker)), "no marker at or before 0");
        st.seek(7);
        assert_eq!(st.verb("marker marks"), Some(Ok(())));
        assert_eq!((st.timeline.marks, st.undo_depth()), ((Some(5), Some(9)), 1));
        assert_eq!(st.verb("marker marks"), Some(Ok(())));
        assert_eq!(st.undo_depth(), 1, "the same marks commit nothing");
        st.seek(20);
        assert_eq!(st.verb("marker marks"), Some(Err(EditError::Marker)), "B is a point marker");
        assert_eq!(st.undo_depth(), 1);
        assert!(st.undo());
        assert_eq!(st.timeline.marks, (None, None));
    }

    /// STRIAMARKERRANGES M3: the word parses exactly; no other parser takes it.
    #[test]
    fn striamarkerranges_word() {
        assert!(marker_marks_word(" marker  marks "));
        for v in ["marker marks x", "marks", "marker", "marker mark"] {
            assert!(!marker_marks_word(v), "{v}");
        }
        assert_eq!(marker_word("marker marks"), None);
        assert_eq!(marker_style_word("marker marks"), None);
        assert_eq!(jump_word("marker marks"), None);
        assert_eq!(mark_words("marker marks"), None);
    }
}

// ---- STRIAXFORMKEYS (LEDGER SR9049): the placement keyframe words through the one commit (named tail block) ----
// `pip key` adds (or replaces) a point at the playhead holding the placement shown there; `pip unkey` removes the point
// at the playhead; `pip unkey all` clears every point. On a keyed clip every placement word (SR879 / SR938 / SR975) edits
// the point at the playhead through [`EditorState::set_xform`]'s fold ([`EditorState::xkey_set`]); the placement shown
// there unchanged commits nothing. Each ONE `commit` (undo-able). Refused: no clip selected `EditError::NoClip`; an audio
// clip `EditError::Kind`; the playhead off the selected clip, a ninth point, no point to remove `EditError::XKey`.
impl EditorState {
    /// The selected clip with the points `keys` (one commit; the same points again commit nothing).
    pub fn set_xkeys(&mut self, keys: crate::XKeys) -> Result<(), EditError> {
        let (track, idx) = self.selection.ok_or(EditError::NoClip)?;
        let tl = self.timeline.set_xkeys(track, idx, keys)?;
        if tl == self.timeline {
            return Ok(());
        }
        self.commit(tl)?;
        Ok(())
    }
    /// A placement on a KEYED selected clip: the point at the playhead set to `xf`; `None` when the selected clip has no
    /// points (SR879's static placement, as before).
    fn xkey_set(&mut self, xf: crate::Xform) -> Option<Result<(), EditError>> {
        let c = self.selected().filter(|c| !c.xkeys.is_empty())?;
        if !c.covers(self.playhead) {
            return Some(Err(EditError::XKey));
        }
        if !xf.ok() {
            return Some(Err(EditError::Xform));
        }
        if c.xform_at(self.playhead) == xf {
            return Some(Ok(()));
        }
        Some(match c.xkeys.with(c.key_tick(self.playhead), xf) { // STRIAXKEYSRATE (SR10018): the source tick the playhead shows (tests/ops.rs tail)
            Some(k) => self.set_xkeys(k),
            None => Err(EditError::XKey),
        })
    }
    /// The key words of [`EditorState::verb`]; `None` when `v` is none of them.
    fn xkey_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        if let Some(r) = self.xkey_nav_verb(v) { return Some(r); } if let Some(r) = self.xease_verb(v) { return Some(r); } let w: Vec<&str> = v.split_ascii_whitespace().collect(); // STRIAXFORMKEYSNAV (SR9069): `pip prev|next` (file tail); STRIAXFORMKEYSEASE (SR9070): `pip ease`, `pip ease <name>` (file tail)
        if !matches!(w.as_slice(), ["pip", "key"] | ["pip", "unkey"] | ["pip", "unkey", "all"]) {
            return None;
        }
        let Some(c) = self.selected() else { return Some(Err(EditError::NoClip)) };
        if self.selection.is_some_and(|(t, _)| self.timeline.tracks.get(t).is_some_and(|tr| tr.kind != crate::Kind::Video)) {
            return Some(Err(EditError::Kind));
        }
        let ph = self.playhead;
        let keys = match w.as_slice() {
            ["pip", "unkey", "all"] if !c.xkeys.is_empty() => Some(crate::XKeys::NONE),
            ["pip", "unkey", "all"] => None,
            _ if !c.covers(ph) => None,
            ["pip", "key"] => c.xkeys.with(c.key_tick(ph), c.xform_at(ph)), // STRIAXKEYSRATE (SR10018): the source tick shown (tests/ops.rs tail)
            _ => c.xkeys.without(c.key_tick(ph)), // STRIAXKEYSRATE (SR10018): the source tick shown (tests/ops.rs tail)
        };
        Some(match keys {
            Some(k) => self.set_xkeys(k),
            None => Err(EditError::XKey),
        })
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
            self.commit(tl)?;
        }
        Ok(())
    }
    /// STRIAOPACITYKEYS: the opacity point at the playhead removed from each selected clip under it.
    pub fn clear_opacity_key(&mut self) -> Result<(), EditError> {
        if self.set.is_empty() {
            return Err(EditError::NoClip);
        }
        let tl = self.timeline.clear_opacity_key(&self.set, self.playhead)?;
        self.commit(tl)?;
        Ok(())
    }
    /// STRIAOPACITYKEYS: the `opacity-key` / `opacity-unkey` words of [`EditorState::verb`]; `None` for any other word.
    fn opacity_key_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        if let Some(r) = self.opacity_ease_verb(v) { return Some(r); } let mut w = v.split_ascii_whitespace(); // STRIAOPACITYEASE (SR9192): `opacity-ease <leave>` (file tail)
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

// ---- STRIASOURCEVIEWER (LEDGER SR9045): the source monitor, session state, and the three-point edit from it (named tail block) ----
// A source is LOADED into [`EditorState::source`] ([`SourceMon`]: the reel, its own source playhead and its own in / out
// marks, out exclusive like the timeline's): SESSION state, never the document's (no commit, no undo step, no dirty, no
// EDL line; `Timeline::marks` stays the export range). The words ride THE dispatch both faces call: `source <reel>` (at 0),
// bare `source` (the selected clip's reel at the source tick under the playhead: match frame), `unload`, `src-prev` /
// `src-next` (one tick, clamped to the reel), `src-in` / `src-out` (at the source playhead, keeping the other; in not before
// out: `EditError::Marks`; nothing loaded: `EditError::NoSource`). With a source loaded, bare `insert` / `overwrite` lay its
// marked range (in or 0 .. out or the duration) at the TIMELINE playhead through SR976's `place_tracks_at_playhead` (ONE
// commit): on each of its kinds' first track holding the reel, else that kind's first track. The source stays loaded.
// The host face previews it through its one frame road over [`EditorState::source_view`] (a one-clip timeline).

/// A loaded source: the reel, the source playhead (`0..duration`), its own in / out marks and the track kinds an insert
/// lays it on.
#[derive(Debug, Clone, PartialEq)]
pub struct SourceMon {
    pub src: crate::SourceId,
    pub at: i64,
    pub marks: (Option<i64>, Option<i64>),
    pub kinds: Vec<crate::Kind>,
    pub matched: Option<i64>, // STRIAMATCHFRAME (SR9201): the source tick `match` loaded at (None: loaded any other way) (file tail)
}

impl EditorState {
    /// Load source `src` at its tick 0, no marks. `kinds`: the kinds an insert lays it on (empty: the kinds of the tracks
    /// its clips sit on). Unknown `src`: `EditError::NoSource`. Pushes nothing.
    pub fn load_source(&mut self, src: crate::SourceId, kinds: &[crate::Kind]) -> Result<(), EditError> {
        self.load_source_at(src, 0, kinds)
    }
    /// [`EditorState::load_source`] at source tick `at` (clamped to the reel).
    fn load_source_at(&mut self, src: crate::SourceId, at: i64, kinds: &[crate::Kind]) -> Result<(), EditError> {
        let dur = self.timeline.source(src).ok_or(EditError::NoSource)?.duration;
        let kinds: Vec<crate::Kind> = if kinds.is_empty() {
            [crate::Kind::Video, crate::Kind::Audio].into_iter().filter(|k| self.timeline.tracks.iter().any(|t| t.kind == *k && t.clips.iter().any(|c| c.src == src))).collect()
        } else {
            kinds.to_vec()
        };
        self.source = Some(SourceMon { src, at: at.clamp(0, (dur - 1).max(0)), marks: self.timeline.source(src).map_or((None, None), |s| s.marks), kinds, matched: None }); // STRIASOURCEMARKSDOC (SR9180): the reel's kept marks (file tail); STRIAMATCHFRAME (SR9201): no match recorded (file tail)
        Ok(())
    }
    /// The tracks a loaded source's insert lays on: for each of its kinds, the first track of that kind holding a clip of
    /// the reel, else the first track of that kind (deduped, in kind order). Empty when nothing is loaded.
    pub fn source_tracks(&self) -> Vec<usize> {
        let Some(m) = self.source.as_ref() else { return Vec::new() };
        let tracks = &self.timeline.tracks;
        let mut out = Vec::new();
        for k in &m.kinds {
            let holding = tracks.iter().position(|t| t.kind == *k && t.clips.iter().any(|c| c.src == m.src));
            if let Some(t) = holding.or_else(|| tracks.iter().position(|t| t.kind == *k)) {
                if !out.contains(&t) {
                    out.push(t);
                }
            }
        }
        out
    }
    /// The loaded source's marked range laid at the playhead (ONE commit through `place_tracks_at_playhead`); `None` when
    /// nothing is loaded (SR852's selected-clip road decides). No track for its kinds: `EditError::NoTrack`.
    pub fn insert_source(&mut self, mode: crate::Mode) -> Option<Result<(), EditError>> {
        let m = self.source.clone()?;
        let Some(dur) = self.timeline.source(m.src).map(|s| s.duration) else { return Some(Err(EditError::NoSource)) };
        let (a, b) = source_marked(&m, dur); // STRIASOURCEDRAG (SR9081): the one marked-range rule, shared with the drop (file tail)
        let tracks = self.source_tracks();
        Some(self.place_tracks_at_playhead(&tracks, m.src, a, b, mode))
    }
    /// The loaded source as a one-clip timeline: one video track showing source tick `at` at tick 0 (the face's frame road
    /// renders its tick 0). `None` when nothing is loaded or the reel is gone.
    pub fn source_view(&self) -> Option<Timeline> {
        let m = self.source.as_ref()?;
        self.timeline.source(m.src)?;
        let mut v = self.timeline.clone();
        v.tracks.clear();
        v.audio_xfades.clear();
        v.marks = (None, None);
        let t = v.add_track(crate::Kind::Video);
        v.tracks[t].clips.push(Clip::new(m.src, m.at, m.at + 1, 0));
        Some(v)
    }
    /// The face's standing line while a source is loaded: `source A 00:00:00:12  in 00:00:00:05  out --` (ticks when the
    /// timebase is not a whole fps).
    pub fn source_line(&self) -> Option<alloc::string::String> {
        let m = self.source.as_ref()?;
        let reel = self.timeline.source(m.src).map_or_else(|| alloc::format!("{}", m.src.0), |s| s.reel.clone());
        let fps = self.timeline.fps();
        let tc = |t: Option<i64>| -> alloc::string::String {
            match (t, fps) {
                (None, _) => alloc::string::String::from("--"),
                (Some(t), _) => self.source_tc(t), // STRIASOURCESCRUB (SR9114): the one tick text (file tail)
            }
        };
        Some(alloc::format!("source {reel} {}  in {}  out {}", tc(Some(m.at)), tc(m.marks.0), tc(m.marks.1)))
    }
    /// The selected clip's reel loaded at the source tick under the playhead (clamped into the clip).
    fn load_selected(&mut self) -> Result<(), EditError> {
        let c = self.selected().ok_or(EditError::NoClip)?;
        let at = clip_src_tick(c, self.playhead); // STRIAMATCHFRAME (SR9201): the one clamped clip source tick (file tail)
        self.load_source_at(c.src, at, &[])
    }
    /// The source playhead stepped `dt` ticks, clamped to the reel.
    fn source_step(&mut self, dt: i64) -> Result<(), EditError> {
        let src = self.source.as_ref().ok_or(EditError::NoSource)?.src;
        let dur = self.timeline.source(src).ok_or(EditError::NoSource)?.duration;
        let m = self.source.as_mut().ok_or(EditError::NoSource)?;
        m.at = (m.at + dt).clamp(0, (dur - 1).max(0));
        Ok(())
    }
    /// The source's `edge` mark set at the source playhead, keeping the other; in not before out: `EditError::Marks`.
    fn source_mark(&mut self, edge: Edge) -> Result<(), EditError> {
        let m = self.source.as_mut().ok_or(EditError::NoSource)?;
        let marks = match edge {
            Edge::In => (Some(m.at), m.marks.1),
            Edge::Out => (m.marks.0, Some(m.at)),
        };
        if let (Some(a), Some(b)) = marks {
            if a >= b {
                return Err(EditError::Marks);
            }
        }
        self.keep_source_marks(marks); // STRIASOURCEMARKSDOC (SR9180): the monitor and its reel's document marks (file tail)
        Ok(())
    }
    /// The source monitor's words of [`EditorState::verb`]; `None` for any other word or shape.
    fn source_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        Some(match source_words(v)? {
            ("source", Some(reel)) => match self.timeline.source_by_reel(reel).map(|s| s.id) {
                Some(id) => self.load_source(id, &[]),
                None => Err(EditError::NoSource),
            },
            ("source", None) => self.load_selected(),
            ("unload", None) => {
                self.source = None;
                Ok(())
            }
            ("src-prev", None) => self.source_step(-1),
            ("src-next", None) => self.source_step(1),
            ("src-in", None) => self.source_mark(Edge::In),
            ("src-out", None) => self.source_mark(Edge::Out),
            _ => return None,
        })
    }
}

/// `source [<reel>]`, `unload`, `src-prev`, `src-next`, `src-in`, `src-out` -> `(word, argument)`; any other word, or more
/// than one argument, is not this verb.
fn source_words(v: &str) -> Option<(&str, Option<&str>)> {
    let mut w = v.split_ascii_whitespace();
    let head = w.next()?;
    let arg = w.next();
    if w.next().is_some() || !matches!(head, "source" | "unload" | "src-prev" | "src-next" | "src-in" | "src-out") {
        return None;
    }
    Some((head, arg))
}

#[cfg(test)]
mod striasourceviewer_tests {
    use super::*;
    use crate::{Kind, Mode, SourceId};

    /// A 13..23 at 0 on V1 and A1; B and C (50 ticks each) on no track.
    fn state() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_source("B", 50);
        tl.add_source("C", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        for t in 0..2 {
            tl.tracks[t].clips = alloc::vec![Clip::new(a, 13, 23, 0)];
        }
        EditorState::new(tl)
    }

    fn words(st: &mut EditorState, vs: &[&str]) {
        for v in vs {
            assert_eq!(st.verb(v), Some(Ok(())), "{v}");
        }
    }

    /// Loading, stepping and marking push nothing: the timeline, undo, redo and playhead stay; the step clamps to the reel.
    #[test]
    fn striasourceviewer_load_step_mark_push_nothing() {
        let mut st = state();
        let tl0 = st.timeline.clone();
        assert_eq!(st.verb("source A"), Some(Ok(())));
        assert_eq!(st.source, Some(SourceMon { src: SourceId(0), at: 0, marks: (None, None), kinds: alloc::vec![Kind::Video, Kind::Audio], matched: None }));
        words(&mut st, &["src-next", "src-next", "src-in", "src-next", "src-next", "src-next", "src-out", "src-prev"]);
        assert_eq!(st.source.as_ref().map(|m| (m.at, m.marks)), Some((4, (Some(2), Some(5)))));
        assert_eq!((st.timeline.clone(), st.undo_depth(), st.redo_depth(), st.playhead), (tl0.set_source_marks(SourceId(0), (Some(2), Some(5))).unwrap(), 0, 0, 0)); // STRIASOURCEMARKSDOC (SR9180): A keeps its marks on the document
        words(&mut st, &["source C", "src-prev"]);
        assert_eq!(st.source.as_ref().map(|m| (m.src, m.at, m.marks, m.kinds.len())), Some((SourceId(2), 0, (None, None), 0)), "C on no track: no kinds");
        for _ in 0..60 {
            words(&mut st, &["src-next"]);
        }
        assert_eq!(st.source.as_ref().map(|m| m.at), Some(49), "clamped to the reel's last tick");
        words(&mut st, &["unload", "unload"]);
        assert_eq!(st.source, None);
    }

    /// With a source loaded, bare insert / overwrite lay its marked range at the timeline playhead on V1 and A1 in ONE
    /// commit; the source stays loaded with its marks; one undo restores.
    #[test]
    fn striasourceviewer_insert_lays_the_marked_range() {
        let mut st = state();
        let tl0 = st.timeline.clone();
        assert_eq!(st.load_source(SourceId(2), &[Kind::Video, Kind::Audio]), Ok(()));
        for _ in 0..10 {
            words(&mut st, &["src-next"]);
        }
        words(&mut st, &["src-in"]);
        for _ in 0..10 {
            words(&mut st, &["src-next"]);
        }
        words(&mut st, &["src-out"]);
        st.seek(5);
        assert_eq!(st.verb("insert"), Some(Ok(())));
        let c = Clip::new(SourceId(2), 10, 20, 5);
        assert_eq!(st.timeline, tl0.set_source_marks(SourceId(2), (Some(10), Some(20))).unwrap().place(0, c, Mode::Insert).unwrap().place(1, c, Mode::Insert).unwrap().link_laid(&[0, 1], c)); // STRIASOURCEMARKSDOC (SR9180): C keeps its marks on the document
        assert_eq!((st.undo_depth(), st.playhead, st.selected()), (1, 15, Some(Clip { group: 1, ..c }))); // STRIALINKAUTOINSERT (SR9811): the laid clip carries its link
        assert_eq!(st.source.as_ref().map(|m| m.marks), Some((Some(10), Some(20))), "the source stays loaded, marks kept");
        assert!(st.undo());
        assert_eq!(st.timeline, tl0.set_source_marks(SourceId(2), (Some(10), Some(20))).unwrap()); // STRIASOURCEMARKSDOC (SR9180): undo keeps C's marks
        let mut o = state();
        assert_eq!(o.load_source(SourceId(1), &[Kind::Video]), Ok(()));
        o.seek(2);
        assert_eq!(o.verb("overwrite"), Some(Ok(())));
        assert_eq!(o.timeline, state().timeline.place(0, Clip::new(SourceId(1), 0, 50, 2), Mode::Overwrite).unwrap(), "no marks: the whole reel, V1 only");
    }

    /// Refusals by name, each changing nothing; a malformed shape is not this verb.
    #[test]
    fn striasourceviewer_refusals() {
        let mut st = state();
        for v in ["src-in", "src-out", "src-prev", "src-next"] {
            assert_eq!(st.verb(v), Some(Err(EditError::NoSource)), "{v}");
        }
        assert_eq!(st.verb("source Z"), Some(Err(EditError::NoSource)));
        assert_eq!(st.verb("source A B"), None);
        words(&mut st, &["source A", "src-next", "src-next", "src-next", "src-next", "src-next", "src-out", "src-next", "src-next", "src-next"]);
        assert_eq!(st.verb("src-in"), Some(Err(EditError::Marks)));
        assert_eq!(st.source.as_ref().map(|m| m.marks), Some((None, Some(5))));
        words(&mut st, &["source B"]);
        let tl0 = st.timeline.clone();
        assert_eq!(st.verb("insert"), Some(Err(EditError::NoTrack)), "B sits on no track and names no kind");
        assert_eq!((st.timeline.clone(), st.undo_depth()), (tl0, 0));
    }

    /// Bare `source` is match frame: the selected clip's reel at the source tick under the playhead; none selected: NoClip.
    #[test]
    fn striasourceviewer_bare_source_matches_the_frame() {
        let mut st = state();
        assert_eq!(st.verb("source"), Some(Err(EditError::NoClip)));
        assert_eq!(st.select(0, 0), Ok(()));
        st.seek(4);
        assert_eq!(st.verb("source"), Some(Ok(())));
        assert_eq!(st.source.as_ref().map(|m| (m.src, m.at)), Some((SourceId(0), 17)));
    }

    /// The one-clip view and the standing line follow the source; nothing loaded: neither.
    #[test]
    fn striasourceviewer_view_and_line() {
        let mut st = state();
        assert_eq!((st.source_view(), st.source_line()), (None, None));
        words(&mut st, &["source A", "src-next", "src-next", "src-next"]);
        let mut want = st.timeline.clone();
        want.tracks.clear();
        want.audio_xfades.clear();
        want.marks = (None, None);
        want.add_track(Kind::Video);
        want.tracks[0].clips = alloc::vec![Clip::new(SourceId(0), 3, 4, 0)];
        assert_eq!(st.source_view(), Some(want));
        assert_eq!(st.source_line().as_deref(), Some("source A 00:00:00:03  in --  out --"));
        words(&mut st, &["src-in"]);
        assert_eq!(st.source_line().as_deref(), Some("source A 00:00:00:03  in 00:00:00:03  out --"));
    }
}

// ---- STRIAPANAUTOMATION (LEDGER SR9050): the pan points at the playhead (named tail block) ----
// `pan-key` sets a pan point on the selected clip at the playhead holding the clip's pan there (`Clip::pan_at`), `pan-key <x>`
// sets it to `round(x * 127)` (SR861's `pan_words` parses the decimal, so there is one rule), `pan-unkey` clears the point
// at the playhead. The point's tick is the SOURCE tick under the playhead. Each rides THE one `commit` (one undo step; a
// point already holding the value commits nothing). Refused by name: no clip selected, or the playhead outside the selected
// clip's `[at, end)`, `EditError::NoClip`; the points full, or no point to clear, `EditError::PanKey`. A malformed word is
// not this verb (`None`).
impl EditorState {
    /// The `pan-key [<x>]` / `pan-unkey` words of [`EditorState::verb`]; `None` for any other word.
    fn pankey_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let set = pankey_words(v)?;
        Some(self.pan_key_at_playhead(set))
    }
    /// The pan point at the playhead on the selected clip: `Some(None)` sets it to the clip's pan there, `Some(Some(p))` to
    /// `p`, `None` clears it (one commit).
    pub fn pan_key_at_playhead(&mut self, set: Option<Option<i8>>) -> Result<(), EditError> {
        let (track, idx) = self.selection.ok_or(EditError::NoClip)?;
        let c = self.selected().ok_or(EditError::NoClip)?;
        if self.playhead < c.at || self.playhead >= c.end() {
            return Err(EditError::NoClip);
        }
        let s = c.key_tick(self.playhead); // STRIAPANRATE (SR10008): the source tick the playhead plays (tests/mix.rs tail)
        let tl = match set {
            Some(p) => {
                let p = p.unwrap_or(c.pan_at(self.playhead));
                if c.pan_keys.points().iter().any(|&q| q == (s, p)) {
                    return Ok(());
                }
                self.timeline.set_pan_key(track, idx, s, p)?
            }
            None => self.timeline.clear_pan_key(track, idx, s)?,
        };
        self.commit(tl)?;
        Ok(())
    }
}

/// `pan-key` -> `Some(Some(None))`, `pan-key <x>` (x as `pan <x>` takes it) -> `Some(Some(Some(p)))`, `pan-unkey` ->
/// `Some(None)`; any other shape is not this verb.
fn pankey_words(v: &str) -> Option<Option<Option<i8>>> {
    if v == "pan-unkey" {
        return Some(None);
    }
    let rest = v.strip_prefix("pan-key")?;
    if rest.is_empty() {
        return Some(Some(None));
    }
    rest.starts_with(' ').then(|| pan_words(&alloc::format!("pan{rest}")))?.map(|p| Some(Some(p)))
}
// ---- STRIAKMARKERJUMP (LEDGER SR9064): the jump keys both faces bind (named tail block) ----
// One character means one word on both faces: `;` / `'` are SR894's `marker-` / `marker+` (view words through
// `EditorState::verb`). Their keys are rows of the ONE table, `crate::keys::ROWS` (STRIAKEYSDEFAULT SR1312 deleted this
// file's byte table JUMP_KEYS and `jump_key`); both faces read the rows (`face::word`).

#[cfg(test)]
mod striakmarkerjump_tests {
    use super::*;
    use crate::Kind;

    /// The word the ONE table's row for ring byte `b` names (was this file's `jump_key`).
    fn jump_key(b: u8) -> Option<&'static str> {
        crate::keys::ring_row(b).map(|r| r.verb).filter(|w| jump_word(w).is_some() || seek_word(w))
    }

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

// ---- STRIAKINSERT (LEDGER SR9062): the laying words, held once for both faces (named tail block) ----
// The six words that LAY a clip (SR852 `insert` / `overwrite`, SR905 `insert-marked` / `overwrite-marked`, SR985
// `insert-all` / `insert-marked-all`): after `Some(Ok(()))` from one of them the editor's playhead sits at the laid clip's
// end (`place_at_playhead`), so a repeat appends. The host face's laid line (stria nle_face `laid_verb`) and the kernel
// Player's restart (vplay.rs `edit_key`, its `w` / `d` / `W` / `D` keys) both read this list; neither keeps a copy.

/// `v`'s first word is a laying word (the six insert / overwrite words), with or without arguments.
pub fn lays(v: &str) -> bool {
    matches!(v.split_ascii_whitespace().next(), Some("insert" | "overwrite" | "insert-marked" | "overwrite-marked" | "insert-all" | "insert-marked-all"))
}

#[cfg(test)]
mod striakinsert_tests {
    use super::*;
    use crate::{Kind, Mode, SourceId};

    /// SR852's cut list (A 13..23 at 0, B 0..10 at 10, A 23..33 at 25) on V1 and A1.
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

    /// The kernel Player's `edit_key` by hand: the playhead at `t`, the shown clip (V1 here) selected, then the word.
    fn key(st: &mut EditorState, t: i64, word: &str) -> Option<Result<(), EditError>> {
        st.seek(t);
        match st.timeline.clip_at(0, t) {
            Some(i) => st.select(0, i).unwrap(),
            None => st.deselect(),
        }
        st.verb(word)
    }

    #[test]
    fn striakinsert_lays_the_six_words() {
        for v in ["insert", "overwrite", "insert-marked", "overwrite-marked", "insert-all", "insert-marked-all", "insert B 0 10", "overwrite-marked x"] {
            assert!(lays(v), "{v}");
        }
        for v in ["split", "target", "target V2", "insertx", "inserts", "", "help"] {
            assert!(!lays(v), "{v}");
        }
    }

    /// `w` at 15 inserts the shown clip's source at 15 and lands at 25 (the restart); a second `w` there lays the clip shown at
    /// 25 at 25: nothing is split, the first laid clip stands.
    #[test]
    fn striakinsert_player_sequence_w_then_w_appends() {
        let mut st = state();
        let tl0 = st.timeline.clone();
        assert_eq!(key(&mut st, 15, "insert"), Some(Ok(())));
        let tl1 = tl0.place(0, Clip::new(SourceId(1), 0, 10, 15), Mode::Insert).unwrap();
        assert_eq!(st.timeline, tl1);
        assert!(lays("insert"));
        assert_eq!(st.playhead, 25, "the Player restarts at the laid end");
        let t = st.playhead;
        assert_eq!(key(&mut st, t, "insert"), Some(Ok(())));
        assert_eq!(st.timeline, tl1.place(0, Clip::new(SourceId(1), 5, 10, 25), Mode::Insert).unwrap());
        assert_eq!(st.timeline.tracks[0].clips.iter().filter(|c| c.src == SourceId(1) && c.src_in == 0 && c.src_out == 10).count(), 1, "the first laid clip is not split");
        assert_eq!(st.playhead, 30);
        assert_eq!(st.undo_depth(), 2);
    }

    /// `W` with marks 5..9 lays the shown clip's source from its in point for 4 ticks at 5 and lands at 9; `D` with a mark
    /// unset is refused by name and leaves the timeline and the playhead.
    #[test]
    fn striakinsert_player_sequence_marked() {
        let mut st = state();
        st.timeline.marks = (Some(5), Some(9));
        let tl0 = st.timeline.clone();
        assert_eq!(key(&mut st, 5, "insert-marked"), Some(Ok(())));
        assert_eq!(st.timeline, tl0.place(0, Clip::new(SourceId(0), 13, 17, 5), Mode::Insert).unwrap());
        assert_eq!(st.playhead, 9);
        let mut st = state();
        st.timeline.marks = (Some(5), None);
        let tl0 = st.timeline.clone();
        assert_eq!(key(&mut st, 12, "overwrite-marked"), Some(Err(EditError::NoMarks(crate::Unmarked::Out))));
        assert_eq!(st.timeline, tl0);
        assert_eq!(st.playhead, 12);
    }
}

// ---- STRIAGAINENVELOPE (LEDGER SR9047): the selected clip's gain envelope points at the playhead through the one commit (named tail block) ----
// The words ride THE verb dispatch both faces call; each acts on the selected clip under the playhead, at the playhead's
// SOURCE tick: `env` puts a point there at the envelope's current offset (the sound unchanged), `env <dB>` sets / adds
// one, `env-` / `env+` step it by [`GAIN_STEP_CDB`] (added at the current offset if absent), `env-del` removes it,
// `env-clear` removes every point (no playhead needed). Each is ONE commit through `Timeline::set_gain_env`; the same
// envelope commits nothing. Refused: no selected clip, or the playhead outside it, `NoClip`; a bad number, an extra word, a
// full envelope, an offset out of range or no point to remove, `Gain`.
impl EditorState {
    /// The selected clip's gain envelope set to `env` (`Timeline::set_gain_env`, ONE commit; the same commits nothing).
    pub fn set_selected_gain_env(&mut self, env: crate::GainEnv) -> Result<(), EditError> {
        let (track, idx) = self.selection.ok_or(EditError::NoClip)?;
        let c = self.selected().ok_or(EditError::NoClip)?;
        if c.gain_env == env {
            return Ok(());
        }
        let tl = self.timeline.set_gain_env(track, idx, env)?;
        self.commit(tl)?;
        Ok(())
    }
    /// The `env` words of [`EditorState::verb`]; `None` when `v` is none of them.
    fn env_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let mut w = v.split_ascii_whitespace();
        let word = w.next().filter(|w| matches!(*w, "env" | "env-" | "env+" | "env-del" | "env-clear"))?;
        let (arg, extra) = (w.next(), w.next());
        Some(self.env_word(word, arg, extra.is_some()))
    }
    fn env_word(&mut self, word: &str, arg: Option<&str>, extra: bool) -> Result<(), EditError> {
        let c = self.selected().ok_or(EditError::NoClip)?;
        if extra || (arg.is_some() && word != "env") {
            return Err(EditError::Gain);
        }
        if word == "env-clear" {
            return self.set_selected_gain_env(crate::GainEnv::EMPTY);
        }
        if !c.covers(self.playhead) {
            return Err(EditError::NoClip);
        }
        let s = c.key_tick(self.playhead); // STRIAGAINENVRATE (SR10009): the source tick played at the playhead
        let (e, cur) = (c.gain_env, c.gain_env.at(s));
        let next = match (word, arg) {
            ("env", None) => e.with(s, cur),
            ("env", Some(db)) => cdb_of(db).ok_or(EditError::Gain).and_then(|cdb| e.with(s, cdb)),
            ("env-", _) => e.with(s, cur.saturating_sub(GAIN_STEP_CDB)),
            ("env+", _) => e.with(s, cur.saturating_add(GAIN_STEP_CDB)),
            _ => e.without(s),
        }?;
        self.set_selected_gain_env(next)
    }
}

#[cfg(test)]
mod striagainenvelope_tests {
    use super::*;
    use crate::Kind;

    /// A1: A 10..30 at tick 5 (source tick = tick + 5), selected, the playhead at 10.
    fn state() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let t = tl.add_track(Kind::Audio);
        tl.tracks[t].clips = alloc::vec![Clip::new(a, 10, 30, 5)];
        let mut st = EditorState::new(tl);
        st.select(0, 0).unwrap();
        st.seek(10);
        st
    }

    fn pts(st: &EditorState) -> Vec<(i64, i32)> {
        st.timeline.tracks[0].clips[0].gain_env.points().to_vec()
    }

    /// M3: each word one undo step at the playhead's SOURCE tick; the same envelope commits nothing; undo restores.
    #[test]
    fn striagainenvelope_words() {
        let mut st = state();
        let tl0 = st.timeline.clone();
        assert_eq!(st.verb("env -6"), Some(Ok(())));
        assert_eq!((pts(&st), st.undo_depth()), (alloc::vec![(15, -600)], 1));
        assert_eq!(st.verb("env -6.0"), Some(Ok(())));
        assert_eq!(st.undo_depth(), 1, "the same envelope commits nothing");
        st.seek(20);
        assert_eq!(st.verb("env"), Some(Ok(())));
        assert_eq!(pts(&st), alloc::vec![(15, -600), (25, -600)], "bare: the current (held) offset");
        assert_eq!(st.verb("env+"), Some(Ok(())));
        assert_eq!(pts(&st), alloc::vec![(15, -600), (25, -500)]);
        assert_eq!(st.verb("env-"), Some(Ok(())));
        assert_eq!(pts(&st), alloc::vec![(15, -600), (25, -600)]);
        assert_eq!(st.verb("env-del"), Some(Ok(())));
        assert_eq!(pts(&st), alloc::vec![(15, -600)]);
        assert_eq!(st.verb("env-clear"), Some(Ok(())));
        assert_eq!((pts(&st), st.undo_depth()), (alloc::vec![], 6));
        assert_eq!(st.verb("env-clear"), Some(Ok(())));
        assert_eq!(st.undo_depth(), 6, "nothing to clear commits nothing");
        for _ in 0..6 {
            st.undo();
        }
        assert_eq!(st.timeline, tl0);
    }

    /// M3: refusals by name leave the state.
    #[test]
    fn striagainenvelope_refusals() {
        let mut st = state();
        let tl0 = st.timeline.clone();
        for (w, e) in [("env x", EditError::Gain), ("env -6 1", EditError::Gain), ("env- 3", EditError::Gain), ("env-del", EditError::Gain), ("env 25", EditError::Gain)] {
            assert_eq!(st.verb(w), Some(Err(e)), "{w}");
        }
        st.seek(30);
        assert_eq!(st.verb("env"), Some(Err(EditError::NoClip)), "the playhead past the clip");
        st.deselect();
        st.seek(10);
        assert_eq!(st.verb("env"), Some(Ok(())), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); assert!(st.undo());
        assert_eq!((&st.timeline, st.undo_depth()), (&tl0, 0));
        assert_eq!(st.verb("envelope"), None);
    }
}
// ---- STRIATRANSITIONKERNEL (LEDGER SR9057): `dur-` / `dur+` the head cut's transition one tick (named tail block) ----
// The kernel Player selects a clip (the shown one), never a transition; `dur-` / `dur+` give it a transition target: the
// transition on the SELECTED CLIP's head cut (its track, `at == clip.at`, not `to_black`), else the selected transition,
// selected by `select_transition` and given `dur - 1` / `dur + 1` through THE length op `set_transition_dur` (one commit).
// Refused as `EditError::Transition` (no target, a length below 1) or `Handle`; a refusal leaves the state exactly as it was.
impl EditorState {
    /// The transition on the selected clip's head cut, `(track, index)`; else the selected transition; `None` without one.
    pub fn head_transition(&self) -> Option<(usize, usize)> {
        let Some((t, i)) = self.selection else { return self.transition };
        let c = self.timeline.tracks.get(t)?.clips.get(i)?;
        let x = self.timeline.tracks[t].transitions.iter().position(|x| x.at == c.at && !x.to_black).or_else(|| self.black_tail(t, c))?; // STRIAKDUR (SR9089): else the clip's fade to black (file tail)
        Some((t, x))
    }
    /// The `dur-` / `dur+` words of [`EditorState::verb`]; `None` for any other word.
    fn transition_step_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let d = match v {
            "dur-" => -1,
            "dur+" => 1,
            _ => return None,
        };
        let Some((t, i)) = self.head_transition() else { return Some(Err(EditError::Transition)) };
        let keep = (self.selection, self.set.clone(), self.transition);
        let r = self.select_transition(t, i).and_then(|()| {
            let x = self.selected_transition().ok_or(EditError::Transition)?;
            self.set_transition_dur(x.dur + d)
        });
        if r.is_err() {
            (self.selection, self.set, self.transition) = keep;
        }
        Some(r)
    }
}
// ---- STRIAKSHUTTLE (LEDGER SR9061): the J / K / L shuttle ladder both faces call (named tail block) ----
// The host face's rule, lifted from `stria::nle_face::Face::key` so the kernel Player's keys take the SAME ladder: the
// face passes its own ceiling (the host 8, the Player 4). Transport only: no timeline change, no undo step.

/// The shuttle rate after `word` (frames per clock tick, negative = backward): `shuttle+` doubles a forward play up to
/// `max`, else (paused, or playing backward) gives 1; `shuttle-` is its mirror down to `-max`, else -1; `stop` and any other
/// word give 1. The caller then plays (`shuttle+` / `shuttle-`) or pauses (`stop`).
pub fn shuttle_rate(word: &str, playing: bool, rate: i64, max: i64) -> i64 {
    match word {
        "shuttle+" => if playing && rate > 0 { rate.saturating_mul(2).min(max) } else { 1 },
        "shuttle-" => if playing && rate < 0 { rate.saturating_mul(2).max(-max) } else { -1 },
        _ => 1,
    }
}

/// STRIAUNITEDK (SR10259): the fastest shuttle (frames per clock tick), the `max` both faces hand [`shuttle_rate`].
pub const SHUTTLE_MAX: i64 = 8;

#[cfg(test)]
mod striakshuttle_tests {
    use super::shuttle_rate;

    /// STRIAKSHUTTLE M3: the Player's ceiling: L from 1x doubles to 2x, 4x and holds at 4x.
    #[test]
    fn striakshuttle_ladder_kernel_ceiling() {
        let mut r = 1;
        let mut seen = alloc::vec::Vec::new();
        for _ in 0..4 {
            r = shuttle_rate("shuttle+", true, r, 4);
            seen.push(r);
        }
        assert_eq!(seen, [2, 4, 4, 4]);
    }

    /// STRIAKSHUTTLE M3: the host's ceiling (SHUTTLE_MAX 8): 2, 4, 8, held at 8; the mirror goes to -8.
    #[test]
    fn striakshuttle_ladder_host_ceiling() {
        let (mut f, mut b) = (1, -1);
        for _ in 0..4 {
            f = shuttle_rate("shuttle+", true, f, 8);
            b = shuttle_rate("shuttle-", true, b, 8);
        }
        assert_eq!((f, b), (8, -8));
    }

    /// STRIAKSHUTTLE M3: from a paused face either word starts at 1x its way, whatever the rate held.
    #[test]
    fn striakshuttle_from_paused_is_one() {
        assert_eq!(shuttle_rate("shuttle+", false, 4, 8), 1);
        assert_eq!(shuttle_rate("shuttle-", false, -4, 8), -1);
        assert_eq!(shuttle_rate("shuttle+", false, 1, 4), 1);
    }

    /// STRIAKSHUTTLE M3: a direction change restarts at 1x the other way.
    #[test]
    fn striakshuttle_direction_change() {
        assert_eq!(shuttle_rate("shuttle-", true, 4, 8), -1);
        assert_eq!(shuttle_rate("shuttle+", true, -8, 8), 1);
    }

    /// STRIAKSHUTTLE M3: `stop` (K) is 1x from any rate.
    #[test]
    fn striakshuttle_stop_is_one() {
        for r in [-8, -1, 1, 2, 4, 8] {
            assert_eq!(shuttle_rate("stop", true, r, 8), 1);
        }
    }
}

// ---- STRIAXFORMKEYSNAV (LEDGER SR9069): the playhead to the selected clip's previous / next placement point (named tail block) ----
// `pip prev` / `pip next` seek the playhead ([`EditorState::seek`]) to the nearest point the selected clip SHOWS
// ([`crate::Clip::point_ticks`]) strictly before / after it, through THE shared [`crate::key_nav`] (SR10152). View-only: no commit, no undo step, the document unchanged.
// Refused: no clip selected `EditError::NoClip`; no shown point that way (unkeyed, audio, past the last) `EditError::NoPoint` (SR10152, as `point prev|next`; was `XKey`).
impl EditorState {
    /// The nav words of [`EditorState::verb`]; `None` when `v` is neither.
    fn xkey_nav_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let next = match v.split_ascii_whitespace().collect::<Vec<&str>>().as_slice() {
            ["pip", "prev"] => false,
            ["pip", "next"] => true,
            _ => return None,
        };
        let Some(c) = self.selected() else { return Some(Err(EditError::NoClip)) };
        let ph = self.playhead;
        let to = crate::key_nav(c.point_ticks(), ph, next); // NLE-PIP-NAV-ONE (SR10152): THE shared nearest-point search (SR9131), as point prev|next
        Some(match to {
            Some(t) => {
                self.seek(t);
                Ok(())
            }
            None => Err(EditError::NoPoint), // NLE-PIP-NAV-ONE (SR10152): no point that way, as point prev|next (was XKey)
        })
    }
}
// ---- STRIAHISTORYRIPPLE (LEDGER SR9072): a set edit's undo entry names its clip count (named tail block) ----
// The words in [`SET_WORDS`] run their op over the whole selected set (`ripple_delete_many`, `lift_many`, `move_many` /
// `move_pair`, a set body drag's `move_set`); every other word acts on the primary only. SR876's ONE name store
// ([`EditorState::arm_word`]) arms such a word as `delete (3 clips)` when the set holds more than one clip, so the history
// line reads what was done; a set of one keeps the bare word. Read at arm time: the set the op is about to run over.

/// The words whose op runs over the whole selected set.
pub const SET_WORDS: [&str; 6] = ["delete", "lift", "nudge-", "nudge+", "drag move", "nudge"]; // STRIAUNDOHISTFACESTEPS (SR9911): a named `nudge -1` / `nudge -10` / `nudge <d>` keeps its count

impl EditorState {
    /// `v` as an undo entry's word: `"<v> (<n> clips)"` when `v` is one of [`SET_WORDS`] and the set holds `n > 1`
    /// clips, else `v` unchanged.
    pub fn counted_word(&self, v: &str) -> alloc::string::String {
        let n = self.set.len();
        if n > 1 && SET_WORDS.iter().any(|w| v == *w || v.strip_prefix(w).is_some_and(|r| r.starts_with(' '))) { // STRIAHISTORYNAMES (SR9106): a set word with its amount (`drag move +5`) keeps its count
            alloc::format!("{v} ({n} clips)")
        } else {
            alloc::string::String::from(v)
        }
    }
}

// ---- STRIAXFORMKEYSEASE (LEDGER SR9070): the placement points' ease words through the one key commit (named tail block) ----
// `pip ease` steps the selected keyed clip's curve through [`crate::Ease::ALL`] (InOut wraps to Linear); `pip ease <name>`
// ([`crate::Ease::from_name`]: linear / in / out / inout) sets it. Each ONE commit of SR9049's [`EditorState::set_xkeys`];
// the same curve again commits nothing. Refused: no clip selected `EditError::NoClip`; an audio clip `EditError::Kind`;
// a clip with no points, an unknown name or extra words `EditError::XKey`.
impl EditorState {
    /// The ease words of [`EditorState::verb`]; `None` when `v` is none of them.
    fn xease_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let w: Vec<&str> = v.split_ascii_whitespace().collect();
        if !matches!(w.as_slice(), ["pip", "ease", ..]) {
            return None;
        }
        let Some(c) = self.selected() else { return Some(Err(EditError::NoClip)) };
        if self.selection.is_some_and(|(t, _)| self.timeline.tracks.get(t).is_some_and(|tr| tr.kind != crate::Kind::Video)) {
            return Some(Err(EditError::Kind));
        }
        let keys = c.xkeys;
        let all = crate::Ease::ALL;
        let e = match w.as_slice() {
            ["pip", "ease"] => Some(all[(all.iter().position(|&e| e == keys.ease()).unwrap_or(0) + 1) % all.len()]),
            ["pip", "ease", name] => crate::Ease::from_name(name),
            _ => None,
        };
        Some(match e.and_then(|e| keys.eased(e)) {
            Some(k) => self.set_xkeys(k),
            None => Err(EditError::XKey),
        })
    }
}

// ---- STRIATITLESTYLEFACE (LEDGER SR9077): the face's title step words through the one title-style commit (named tail block) ----
// Four bare words step the selected title's [`crate::TitleStyle`] through SR9029's `EditorState::title_style` (ONE commit; a
// step that lands on the same style, at a size edge, is Ok with no step): `title-size-` / `title-size+` move the size by
// [`TITLE_SIZE_STEP`] inside 1..=[`crate::TITLE_SIZE_MAX`], `title-align` cycles left -> centre -> right, `title-ink` cycles
// [`TITLE_INKS`] (an ink off the table goes to the first). The face's buttons send exactly these words.

/// STRIATITLESTYLEFACE: what `title-size-` / `title-size+` move the size by (percent of the frame height).
pub const TITLE_SIZE_STEP: u8 = 5;

/// STRIATITLESTYLEFACE: the inks `title-ink` cycles: white, yellow, black, red.
pub const TITLE_INKS: [[u8; 3]; 4] = [[0xFF, 0xFF, 0xFF], [0xFF, 0xCC, 0x00], [0x00, 0x00, 0x00], [0xFF, 0x00, 0x00]];

/// STRIATITLESTYLEFACE: the four step words (the face's buttons).
pub const TITLE_STEP_WORDS: [&str; 4] = ["title-size-", "title-size+", "title-align", "title-ink"];

/// STRIATITLESTYLEFACE: `now` stepped by the word `v` (pure); `None` for any other word.
pub fn title_step(now: crate::TitleStyle, v: &str) -> Option<crate::TitleStyle> {
    use crate::TitleAlign;
    Some(match v {
        "title-size-" => crate::TitleStyle { size: now.size.saturating_sub(TITLE_SIZE_STEP).max(1), ..now },
        "title-size+" => crate::TitleStyle { size: now.size.saturating_add(TITLE_SIZE_STEP).min(crate::TITLE_SIZE_MAX), ..now },
        "title-align" => crate::TitleStyle {
            align: match now.align {
                TitleAlign::Left => TitleAlign::Centre,
                TitleAlign::Centre => TitleAlign::Right,
                TitleAlign::Right => TitleAlign::Left,
            },
            ..now
        },
        "title-ink" => {
            let i = TITLE_INKS.iter().position(|&k| k == now.ink).map_or(0, |i| (i + 1) % TITLE_INKS.len());
            crate::TitleStyle { ink: TITLE_INKS[i], ..now }
        }
        _ => return None,
    })
}

impl EditorState {
    /// STRIATITLESTYLEFACE: the selected clip's title source's style. Refused by name: no selection `NoClip`; a media reel (or a
    /// missing source) `NoSource`.
    pub fn selected_title_style(&self) -> Result<crate::TitleStyle, EditError> {
        let c = self.selected().ok_or(EditError::NoClip)?;
        self.clip_title_style(c).ok_or(EditError::NoSource) // STRIATITLESTYLEHOVER (SR9910): the one per-clip title lookup (file tail)
    }
    /// STRIATITLESTYLEFACE: a [`TITLE_STEP_WORDS`] word through [`EditorState::title_style`] (`None` for any other word).
    fn title_step_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        if !TITLE_STEP_WORDS.contains(&v) {
            return None;
        }
        let now = match self.selected_title_style() { Ok(s) => s, Err(e) => return Some(Err(e)) };
        Some(title_step(now, v).ok_or(EditError::Style).and_then(|s| self.title_style(s)))
    }
}

#[cfg(test)]
mod striatitlestyleface_tests {
    use super::*;
    use crate::{Kind, TitleAlign, TitleStyle};

    /// V1 = A[0,10)@0 then a 25-tick title "Hello" laid at 10 (selected).
    fn titled() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0)];
        let mut st = EditorState::new(tl);
        st.seek(10);
        assert_eq!(st.add_title("Hello", 25), Ok(()));
        st
    }

    /// The pure steps: size clamps at 1 and the maximum, align and ink cycle, an ink off the table goes to white.
    #[test]
    fn striatitlestyleface_title_step_math() {
        let d = TitleStyle::DEFAULT;
        assert_eq!(title_step(d, "title-size+").map(|s| s.size), Some(15));
        assert_eq!(title_step(d, "title-size-").map(|s| s.size), Some(5));
        assert_eq!(title_step(TitleStyle { size: 48, ..d }, "title-size+").map(|s| s.size), Some(crate::TITLE_SIZE_MAX));
        assert_eq!(title_step(TitleStyle { size: 3, ..d }, "title-size-").map(|s| s.size), Some(1));
        assert_eq!(title_step(TitleStyle { size: 1, ..d }, "title-size-").map(|s| s.size), Some(1));
        assert_eq!(title_step(d, "title-align").map(|s| s.align), Some(TitleAlign::Right));
        assert_eq!(title_step(TitleStyle { align: TitleAlign::Right, ..d }, "title-align").map(|s| s.align), Some(TitleAlign::Left));
        assert_eq!(title_step(TitleStyle { align: TitleAlign::Left, ..d }, "title-align").map(|s| s.align), Some(TitleAlign::Centre));
        assert_eq!(title_step(d, "title-ink").map(|s| s.ink), Some(TITLE_INKS[1]));
        assert_eq!(title_step(TitleStyle { ink: TITLE_INKS[3], ..d }, "title-ink").map(|s| s.ink), Some(TITLE_INKS[0]));
        assert_eq!(title_step(TitleStyle { ink: [1, 2, 3], ..d }, "title-ink").map(|s| s.ink), Some(TITLE_INKS[0]));
        assert_eq!(title_step(d, "title-size"), None);
        assert_eq!(title_step(d, "title-style"), None);
    }

    /// Each word is one undo step through `verb`; a step at the edge is Ok with no step; undo restores.
    #[test]
    fn striatitlestyleface_one_step_each() {
        let mut st = titled();
        let style = |st: &EditorState| st.selected_title_style();
        let d = st.undo_depth();
        for (i, w) in TITLE_STEP_WORDS.iter().enumerate() {
            assert_eq!(st.verb(w), Some(Ok(())), "{w}");
            assert_eq!(st.undo_depth(), d + i + 1, "{w} is one step");
        }
        let s = TitleStyle { size: 10, align: TitleAlign::Right, ink: TITLE_INKS[1] };
        assert_eq!(style(&st), Ok(s), "size - then + is back at 10");
        assert!(st.undo());
        assert_eq!(style(&st), Ok(TitleStyle { ink: TITLE_INKS[0], ..s }), "one undo restores the ink");
        assert_eq!(st.verb("title-style size=50"), Some(Ok(())));
        let d = st.undo_depth();
        assert_eq!(st.verb("title-size+"), Some(Ok(())), "at the edge");
        assert_eq!(st.undo_depth(), d, "no step at the edge");
    }

    /// A media reel is `NoSource`, no selection `NoClip`; nothing is committed.
    #[test]
    fn striatitlestyleface_refusals() {
        let mut st = titled();
        assert_eq!(st.select_at(0, 3), Ok(()));
        let d = st.undo_depth();
        for w in TITLE_STEP_WORDS {
            assert_eq!(st.verb(w), Some(Err(EditError::NoSource)), "{w}");
        }
        st.deselect();
        let ph = st.playhead; st.playhead = st.timeline.end() + 10; // NOSEL-VERBS-ALL NV3 (SR1391): measured where nothing is under the playhead (at the old playhead the word now acts on the clip there)
        for w in TITLE_STEP_WORDS {
            assert_eq!(st.verb(w), Some(Err(EditError::NothingUnder)), "{w}");
        }
        st.playhead = ph;
        assert_eq!(st.undo_depth(), d, "a refusal commits nothing");
    }
}
// ---- STRIAKCUTJUMP (LEDGER SR9091): the clip-edge jump keys both faces bind (named tail block) ----
// One key means one word on both faces: Up / Down are SR894's `cut-` / `cut+` (view words through `EditorState::verb`).
// Their keys are rows of the ONE table, `crate::keys::ROWS` (the arrows' ring bytes una_abi `KEY_UP` 0x1F / `KEY_DOWN`
// 0x1E, tied to una_abi in vplay.rs at compile time; STRIAKEYSDEFAULT SR1312 deleted CUT_JUMP_KEYS and `cut_jump_key`).

#[cfg(test)]
mod striakcutjump_tests {
    use super::*;
    use crate::Kind;

    /// The word the ONE table's row for ring byte `b` names when it is a jump (was this file's `jump_key`).
    fn jump_key(b: u8) -> Option<&'static str> {
        crate::keys::ring_row(b).map(|r| r.verb).filter(|w| jump_word(w).is_some() || seek_word(w))
    }
    /// The cut jump word of ring byte `b` (was this file's `cut_jump_key`).
    fn cut_jump_key(b: u8) -> Option<&'static str> {
        jump_key(b).filter(|w| jump_word(w).map(|j| j.0) == Some(Jump::Cut))
    }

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

// ---- STRIASPEEDREVERSE (LEDGER SR9067): the `reverse` word — the selected clip plays backwards, ONE commit (named tail block) ----
// `reverse` toggles the selected clip's `reverse` through `Timeline::set_reverse` (its `at`, window, rate and length stay):
// ONE commit, so undo restores the whole pre-op timeline; a refusal (`NoClip`, `Rate` for a reversed outgoing of a handle)
// leaves the state. `trim` / `ripple_trim` on a reversed selection: STRIAREVERSEEDIT (SR9094) tail block (NLE-REVERSE-EDIT).
impl EditorState {
    /// Toggle the selected clip between forward and backward play (ONE commit).
    pub fn reverse_selected(&mut self) -> Result<(), EditError> {
        let (track, idx) = self.selection.ok_or(EditError::NoClip)?;
        let c = self.selected().ok_or(EditError::NoClip)?;
        let tl = self.timeline.set_reverse(track, idx, !c.reverse)?;
        self.commit(tl)?;
        Ok(())
    }
    /// The `reverse` word of [`EditorState::verb`]; `None`: not this word.
    fn reverse_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        (v == "reverse").then(|| self.reverse_selected())
    }
}
// ---- STRIASOURCEPLAY (LEDGER SR9080): the loaded source as a playable reel, its seek and the tick the preview shows (named tail block) ----
// The face plays a loaded source through its ONE play road over [`EditorState::source_reel`] (the whole reel at tick 0, one
// track per kind, so a reel tick is a timeline tick): a second playhead, never a second play road. The stopped preview
// renders the same reel at the source playhead. [`EditorState::source_seek`] is the source ruler's seek; session state:
// no commit, no undo step, no dirty, no EDL line.

impl EditorState {
    /// The loaded source as a timeline: the document's clone with its tracks, audio crossfades and marks cleared, then one
    /// track per kind of `kinds` (none: one video track) carrying the whole reel `0..duration` at tick 0. `None` when
    /// nothing is loaded or the reel is gone.
    pub fn source_reel(&self) -> Option<Timeline> {
        let m = self.source.as_ref()?;
        let dur = self.timeline.source(m.src)?.duration;
        let mut v = self.timeline.clone();
        v.tracks.clear();
        v.audio_xfades.clear();
        v.marks = (None, None);
        let kinds: Vec<crate::Kind> = if m.kinds.is_empty() { alloc::vec![crate::Kind::Video] } else { m.kinds.clone() };
        for k in kinds {
            let t = v.add_track(k);
            v.tracks[t].clips.push(Clip::new(m.src, 0, dur, 0));
        }
        Some(v)
    }
    /// The source playhead moved to source tick `t`, clamped to the reel; nothing loaded: `EditError::NoSource`. Pushes
    /// nothing.
    pub fn source_seek(&mut self, t: i64) -> Result<(), EditError> {
        let src = self.source.as_ref().ok_or(EditError::NoSource)?.src;
        let dur = self.timeline.source(src).ok_or(EditError::NoSource)?.duration;
        let m = self.source.as_mut().ok_or(EditError::NoSource)?;
        m.at = t.clamp(0, (dur - 1).max(0));
        Ok(())
    }
    /// The tick the preview shows: the source playhead while a source is loaded, else the timeline playhead.
    pub fn shown_tick(&self) -> i64 {
        self.source.as_ref().map_or(self.playhead, |m| m.at)
    }
}

#[cfg(test)]
mod striasourceplay_tests {
    use super::*;
    use crate::{Kind, SourceId};

    /// A 13..23 at 0 on V1 and A1; B (40 ticks) on no track.
    fn state() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_source("B", 40);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        for t in 0..2 {
            tl.tracks[t].clips = alloc::vec![Clip::new(a, 13, 23, 0)];
        }
        tl.marks = (Some(2), Some(9));
        EditorState::new(tl)
    }

    /// The reel: one track per loaded kind carrying the whole reel at 0, marks cleared; no kinds: one video track; nothing
    /// loaded: `None`. The document is untouched.
    #[test]
    fn striasourceplay_reel_is_the_whole_source_per_kind() {
        let mut st = state();
        let tl0 = st.timeline.clone();
        assert_eq!(st.source_reel(), None);
        assert_eq!(st.verb("source A"), Some(Ok(())));
        let r = st.source_reel().unwrap();
        assert_eq!(r.tracks.iter().map(|t| (t.kind, t.clips.clone())).collect::<Vec<_>>(), alloc::vec![(Kind::Video, alloc::vec![Clip::new(SourceId(0), 0, 50, 0)]), (Kind::Audio, alloc::vec![Clip::new(SourceId(0), 0, 50, 0)])]);
        assert_eq!((r.marks, r.end(), r.sources.len()), ((None, None), 50, 2));
        assert_eq!(st.verb("source B"), Some(Ok(())));
        let r = st.source_reel().unwrap();
        assert_eq!(r.tracks.iter().map(|t| (t.kind, t.clips.clone())).collect::<Vec<_>>(), alloc::vec![(Kind::Video, alloc::vec![Clip::new(SourceId(1), 0, 40, 0)])], "B on no track: one video track");
        assert_eq!((st.timeline.clone(), st.undo_depth()), (tl0, 0));
    }

    /// The seek clamps to the reel and pushes nothing; the shown tick is the source playhead while loaded, else the
    /// timeline's; nothing loaded: refused by name.
    #[test]
    fn striasourceplay_seek_clamps_and_shown_tick_follows() {
        let mut st = state();
        st.seek(7);
        assert_eq!(st.source_seek(3), Err(EditError::NoSource));
        assert_eq!(st.shown_tick(), 7);
        assert_eq!(st.verb("source B"), Some(Ok(())));
        assert_eq!(st.shown_tick(), 0);
        assert_eq!(st.source_seek(12), Ok(()));
        assert_eq!((st.shown_tick(), st.playhead), (12, 7));
        assert_eq!(st.source_seek(400), Ok(()));
        assert_eq!(st.shown_tick(), 39);
        assert_eq!(st.source_seek(-5), Ok(()));
        assert_eq!(st.shown_tick(), 0);
        assert_eq!((st.undo_depth(), st.redo_depth()), (0, 0));
        assert_eq!(st.verb("unload"), Some(Ok(())));
        assert_eq!(st.shown_tick(), 7);
    }
}

// ---- STRIAKDUR (LEDGER SR9089): a selected clip's fade to black is a dur- / dur+ target (named tail block) ----
// [`EditorState::head_transition`] falls back to the `to_black` transition at the selected clip's END when the clip has
// no head transition (the head wins). With no clip at the playhead, [`EditorState::gap_select`] (the kernel Player's
// `edit_key` pick) gives `dur-` / `dur+` the transition to black whose span covers the playhead (schedule.rs's ONE
// `black_over` rule: the highest video track); every other word deselects as before.
impl EditorState {
    /// The index of the `to_black` transition at the end of clip `c` on track `t`.
    fn black_tail(&self, t: usize, c: &Clip) -> Option<usize> {
        self.timeline.tracks.get(t)?.transitions.iter().position(|x| x.to_black && x.at == c.end())
    }
    /// The transition to black whose span covers tick `at`, `(track, index)` (the schedule's pick).
    pub fn black_at(&self, at: i64) -> Option<(usize, usize)> {
        let (t, x) = crate::schedule::black_over(&self.timeline, at, None)?;
        Some((t, self.timeline.tracks[t].transitions.iter().position(|y| *y == x)?))
    }
    /// No clip shown at `at`: deselect; for `dur-` / `dur+` the selected transition becomes [`EditorState::black_at`].
    pub fn gap_select(&mut self, verb: &str, at: i64) {
        self.deselect();
        if verb == "dur-" || verb == "dur+" {
            self.transition = self.black_at(at);
        }
    }
}

// ---- STRIAGAINENVCURVE (LEDGER SR9083): the selected clip's envelope curve through the one commit (named tail block) ----
// `env-curve` toggles the selected clip's gain envelope between linear and equal-power; `env-curve linear` / `env-curve
// equal` set it. ONE commit through `set_selected_gain_env`; the same curve commits nothing. Refused: no selected clip
// `NoClip`; an envelope with no point (it is always linear), an unknown or extra word `Gain`. The playhead plays no part.
impl EditorState {
    /// The `env-curve` word of [`EditorState::verb`]; `None` for any other word.
    fn env_curve_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let mut w = v.split_ascii_whitespace();
        w.next().filter(|w| *w == "env-curve")?;
        let (arg, extra) = (w.next(), w.next());
        Some(self.env_curve_word(arg, extra.is_some()))
    }
    fn env_curve_word(&mut self, arg: Option<&str>, extra: bool) -> Result<(), EditError> {
        let e = self.selected().ok_or(EditError::NoClip)?.gain_env;
        if extra || e.is_empty() {
            return Err(EditError::Gain);
        }
        let c = match arg {
            None if e.curve() == crate::Curve::Linear => crate::Curve::EqualPower,
            None => crate::Curve::Linear,
            Some("linear") => crate::Curve::Linear,
            Some("equal") => crate::Curve::EqualPower,
            Some(_) => return Err(EditError::Gain),
        };
        self.set_selected_gain_env(e.curved(c))
    }
}

#[cfg(test)]
mod striagainenvcurve_tests {
    use super::*;
    use crate::{Curve, Kind};

    /// A1: A 10..30 at tick 5, selected, one point at the playhead (source tick 15) and one at source tick 25.
    fn state() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let t = tl.add_track(Kind::Audio);
        tl.tracks[t].clips = alloc::vec![Clip::new(a, 10, 30, 5)];
        let mut st = EditorState::new(tl);
        st.select(0, 0).unwrap();
        st.seek(10);
        assert_eq!(st.verb("env -6"), Some(Ok(())));
        st.seek(20);
        assert_eq!(st.verb("env 0"), Some(Ok(())));
        st
    }

    fn curve(st: &EditorState) -> Curve {
        st.timeline.tracks[0].clips[0].gain_env.curve()
    }

    /// M3: bare toggles, the words set, one undo step each, the same curve commits nothing; undo restores.
    #[test]
    fn striagainenvcurve_words() {
        let mut st = state();
        let (tl0, d0) = (st.timeline.clone(), st.undo_depth());
        assert_eq!(st.verb("env-curve"), Some(Ok(())));
        assert_eq!((curve(&st), st.undo_depth()), (Curve::EqualPower, d0 + 1));
        assert_eq!(st.verb("env-curve equal"), Some(Ok(())));
        assert_eq!(st.undo_depth(), d0 + 1, "the same curve commits nothing");
        assert_eq!(st.verb("env-curve"), Some(Ok(())));
        assert_eq!(curve(&st), Curve::Linear);
        assert_eq!(st.verb("env-curve equal"), Some(Ok(())));
        assert_eq!(st.verb("env-curve linear"), Some(Ok(())));
        assert_eq!((curve(&st), st.undo_depth()), (Curve::Linear, d0 + 4));
        for _ in 0..4 {
            st.undo();
        }
        assert_eq!(st.timeline, tl0);
    }

    /// M3: refusals by name leave the state; other words are not this one.
    #[test]
    fn striagainenvcurve_refusals() {
        let mut st = state();
        let (tl0, d0) = (st.timeline.clone(), st.undo_depth());
        for w in ["env-curve x", "env-curve equal 1"] {
            assert_eq!(st.verb(w), Some(Err(EditError::Gain)), "{w}");
        }
        assert_eq!(st.verb("env-clear"), Some(Ok(())));
        assert_eq!(st.verb("env-curve"), Some(Err(EditError::Gain)), "no point: always linear");
        st.undo();
        st.deselect();
        let ph = st.playhead; st.playhead = st.timeline.end() + 10; // NOSEL-VERBS-ALL NV3 (SR1391): measured where nothing is under the playhead (at the old playhead the word now acts on the clip there)
        assert_eq!(st.verb("env-curve"), Some(Err(EditError::NothingUnder)));
        st.playhead = ph;
        assert_eq!((&st.timeline, st.undo_depth()), (&tl0, d0));
        assert_eq!(st.verb("env-curves"), None);
    }
}
// ---- STRIAKINSERTALL (LEDGER SR9090): the laid line both faces show (named tail block) ----
// After a laying word (`lays`, SR9062) the selected clip is the laid one: [`EditorState::laid_line`] is its one line,
// `<word>: <reel> <length> at <record in>` (timecode at the timeline's rate, frames for a non-integer time base). The host
// face shows it on its message row (stria nle_face.rs SR924 `laid_verb`); the kernel Player paints it in its band's ruler
// row through the band's label hook (vplay.rs `band_note_paint`). Neither face keeps a copy of the format.

impl EditorState {
    /// The selected (laid) clip as `<w>: <reel> <length> at <record in>`; `None` with no clip selected.
    pub fn laid_line(&self, w: &str) -> Option<alloc::string::String> {
        let c = self.acting()?; // STRIANOSEL (SR1338)
        let fps = self.timeline.fps();
        let tc = |t: i64| fps.map_or_else(|| alloc::format!("{t}"), |f| edl::timecode(t, f));
        let name = self.timeline.source(c.src).map_or_else(|| alloc::format!("{}", c.src.0), |x| x.reel.clone());
        Some(alloc::format!("{w}: {name} {} at {}", tc(c.len()), tc(c.at)))
    }
}

#[cfg(test)]
mod striakinsertall_tests {
    use super::*;
    use crate::{Kind, Timebase};

    /// SR852's cut list (A 13..23 at 0, B 0..10 at 10, A 23..33 at 25) on V1 and A1.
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

    /// No selection: no line. B selected, the playhead at 15, `insert` lays B 0..10 at 15: the host's SR924 string.
    #[test]
    fn striakinsertall_laid_line_names_the_laid_clip() {
        let mut st = state();
        assert_eq!(st.laid_line("insert"), None);
        st.select(0, 1).unwrap();
        st.seek(15);
        assert_eq!(st.verb("insert"), Some(Ok(())));
        assert_eq!(st.laid_line("insert").as_deref(), Some("insert: B 00:00:00:10 at 00:00:00:15"));
    }

    /// A non-integer time base (1001/30000) names the length and the record in as frames.
    #[test]
    fn striakinsertall_laid_line_frames_off_integer_rate() {
        let mut st = state();
        st.timeline.tb = Timebase { num: 1001, den: 30000 };
        st.select(0, 1).unwrap();
        st.seek(15);
        assert_eq!(st.verb("overwrite"), Some(Ok(())));
        assert_eq!(st.laid_line("overwrite").as_deref(), Some("overwrite: B 10 at 15"));
    }
}
// ---- STRIASOURCEDRAG (LEDGER SR9081): the loaded source dropped on a track at a tick through the one placing road (named tail block) ----
// THE drag model's `DragKind::Source` (view.rs) finishes here: the loaded source's marked range (`source_marked`, the rule
// `insert_source` reads too) laid at the drop tick through SR976's `place_tracks_at_playhead` (ONE commit, one undo) on
// `source_tracks` with the dropped row in place of its kind's track (an AV reel dropped on V2 lays V2 and A1). The tick
// is reached by `seek` (clamped to the timeline: a drop past the end lays at the end); after the drop the playhead sits at
// the laid clip's end, as after an insert; refused: the playhead restored and nothing committed.

/// A loaded source's marked range: in or 0 .. out or the reel's duration `dur`.
fn source_marked(m: &SourceMon, dur: i64) -> (i64, i64) {
    (m.marks.0.unwrap_or(0), m.marks.1.unwrap_or(dur))
}

impl EditorState {
    /// Lay the loaded source's marked range at tick `at` with `track` as its kind's track (`mode`, ONE commit). Nothing
    /// loaded: `EditError::NoSource`; `track` missing or of a kind the source is not laid on: `EditError::NoTrack`.
    pub fn drop_source(&mut self, track: usize, at: i64, mode: crate::Mode) -> Result<(), EditError> {
        let m = self.source.clone().ok_or(EditError::NoSource)?;
        let dur = self.timeline.source(m.src).ok_or(EditError::NoSource)?.duration;
        let kind = self.timeline.tracks.get(track).ok_or(EditError::NoTrack)?.kind;
        if !m.kinds.contains(&kind) {
            return Err(EditError::NoTrack);
        }
        let tracks: Vec<usize> = self.source_tracks().into_iter().map(|t| if self.timeline.tracks[t].kind == kind { track } else { t }).collect();
        let (a, b) = source_marked(&m, dur);
        let ph = self.playhead;
        self.seek(at);
        let r = self.place_tracks_at_playhead(&tracks, m.src, a, b, mode);
        if r.is_err() {
            self.seek(ph);
        }
        r
    }
}

#[cfg(test)]
mod striasourcedrag_tests {
    use super::*;
    use crate::{Kind, Mode, SourceId};

    /// A 13..23 at 0 on V1, V2 and A1; B (50 ticks) on no track, loaded for video and audio.
    fn state() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        for t in 0..3 {
            tl.tracks[t].clips = alloc::vec![Clip::new(a, 13, 23, 0)];
        }
        let mut st = EditorState::new(tl);
        assert_eq!(st.load_source(SourceId(1), &[Kind::Video, Kind::Audio]), Ok(()));
        st
    }

    /// Dropped on V2 at 4, B's marked range overwrites V2 and A1 (V1 untouched) in ONE undo step; the source stays loaded.
    #[test]
    fn striasourcedrag_drop_on_the_named_row_one_commit() {
        let mut st = state();
        st.source.as_mut().unwrap().marks = (Some(2), None);
        let tl0 = st.timeline.clone();
        assert_eq!(st.drop_source(1, 4, Mode::Overwrite), Ok(()));
        let c = Clip::new(SourceId(1), 2, 50, 4);
        assert_eq!(st.timeline, tl0.place(1, c, Mode::Overwrite).unwrap().place(2, c, Mode::Overwrite).unwrap().link_laid(&[1, 2], c)); // STRIALINKAUTOINSERT (SR9811): the V2 / A1 pair linked
        assert_eq!((st.undo_depth(), st.playhead, st.source.is_some()), (1, 52, true));
        assert!(st.undo());
        assert_eq!(st.timeline, tl0);
    }

    /// Refusals commit nothing and leave the playhead: nothing loaded, no such track, a kind the source is not laid on.
    #[test]
    fn striasourcedrag_drop_refusals() {
        let mut st = state();
        st.seek(7);
        st.source.as_mut().unwrap().kinds = alloc::vec![Kind::Video];
        let tl0 = st.timeline.clone();
        assert_eq!(st.drop_source(2, 3, Mode::Insert), Err(EditError::NoTrack), "A1 with a video-only source");
        assert_eq!(st.drop_source(9, 3, Mode::Insert), Err(EditError::NoTrack));
        st.source = None;
        assert_eq!(st.drop_source(0, 3, Mode::Insert), Err(EditError::NoSource));
        assert_eq!((&st.timeline, st.undo_depth(), st.playhead), (&tl0, 0, 7));
    }
}

// ---- STRIAPANAUTOWRITE (LEDGER SR9084): a keyed clip's pan words write the point at the playhead (named tail block) ----
// On a selected clip WITH pan points every pan word (`pan <x>`, `pan` / `pan-` / `pan+`, the grip drag and its preview, all
// of which end in [`EditorState::set_selected_pan`]) writes the point at the playhead's source tick through SR9050's
// [`EditorState::pan_key_at_playhead`] (its one `commit`; off the clip `EditError::NoClip`, full `EditError::PanKey`). The
// pan shown there unchanged commits nothing. A clip without points keeps SR861's static pan road.
impl EditorState {
    /// A pan on a KEYED selected clip: the point at the playhead set to `pan_cq8`; `None` when the selected clip has no
    /// points (the static pan, as before).
    fn pankey_write(&mut self, pan_cq8: i8) -> Option<Result<(), EditError>> {
        let c = self.selected().filter(|c| c.pan_keys.n > 0)?;
        if c.covers(self.playhead) && c.pan_at(self.playhead) == pan_cq8 {
            return Some(Ok(()));
        }
        Some(self.pan_key_at_playhead(Some(Some(pan_cq8))))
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
// ---- STRIANORMALIZELUFSMORE (LEDGER SR9086): every listed clip's gain in ONE commit (named tail block) ----

impl EditorState {
    /// STRIANORMALIZELUFSMORE (SR9086): each `((track, clip index), gain_cdb)` set through `Timeline::set_gain`'s
    /// validate, ONE commit (one undo step) when any gain moved; none moved commits nothing; a refusal commits nothing.
    pub fn set_gains(&mut self, gains: &[((usize, usize), i32)]) -> Result<(), EditError> {
        let mut tl = self.timeline.clone();
        let mut moved = false;
        for &((t, i), cdb) in gains {
            let c = tl.tracks.get(t).and_then(|tr| tr.clips.get(i)).ok_or(EditError::NoClip)?;
            if c.gain_cdb == cdb {
                continue;
            }
            tl = tl.set_gain(t, i, cdb)?;
            moved = true;
        }
        if moved {
            self.commit(tl)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod strianormalizelufsmore_tests {
    use super::*;
    use crate::Kind;

    #[test]
    fn strianormalizelufsmore_set_gains_one_commit() {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(a, 10, 20, 10)];
        let mut st = EditorState::new(tl);
        let depth = st.undo_depth();
        assert_eq!(st.set_gains(&[((0, 0), -300), ((0, 1), 250)]), Ok(()));
        assert_eq!((st.timeline.tracks[0].clips[0].gain_cdb, st.timeline.tracks[0].clips[1].gain_cdb), (-300, 250));
        assert_eq!(st.undo_depth(), depth + 1, "one undo step");
        assert_eq!(st.set_gains(&[((0, 0), -300), ((0, 1), 250)]), Ok(()));
        assert_eq!(st.undo_depth(), depth + 1, "the same gains commit nothing");
        let before = st.timeline.clone();
        assert_eq!(st.set_gains(&[((0, 0), -600), ((0, 9), 0)]), Err(EditError::NoClip));
        assert_eq!(st.timeline, before, "a refusal commits nothing");
        assert!(st.undo());
        assert_eq!((st.timeline.tracks[0].clips[0].gain_cdb, st.timeline.tracks[0].clips[1].gain_cdb), (0, 0));
    }
}
// ---- STRIAKSHUTTLEHOLD (LEDGER SR9105): the shuttle ceiling's lag rule (named tail block) ----
// The kernel Player's 8x ceiling (vplay.rs `shuttle_top`): a face whose decode keeps up at its base ceiling may climb to
// its top. The measure is the lag of each shown frame behind the clock (summed), not the drop count: at Nx frames are
// passed over by design, and a decode that falls behind drops FEWER (each late frame shows alone) while its lag grows.

/// Frames a face must show at a rate before the lag rule judges it.
pub const SHUTTLE_KEEP_SHOWN: u64 = 12;
/// The mean lag (ms) behind the clock a decode that keeps up stays within.
pub const SHUTTLE_KEEP_LAG_MS: u64 = 100;

/// The shuttle ceiling: `top` when `shown` frames (at least [`SHUTTLE_KEEP_SHOWN`]) lagged the clock by `lag_sum_ms` in
/// all, a mean within [`SHUTTLE_KEEP_LAG_MS`]; else `base`.
pub fn shuttle_ceiling(shown: u64, lag_sum_ms: u64, base: i64, top: i64) -> i64 {
    if shown >= SHUTTLE_KEEP_SHOWN && lag_sum_ms <= SHUTTLE_KEEP_LAG_MS.saturating_mul(shown) { top } else { base }
}

#[cfg(test)]
mod striakshuttlehold_tests {
    use super::{shuttle_ceiling, shuttle_rate};

    /// STRIAKSHUTTLEHOLD M3: twelve frames shown 20 ms behind the clock open the ceiling to 8x.
    #[test]
    fn striakshuttlehold_ceiling_opens() {
        assert_eq!(shuttle_ceiling(12, 12 * 20, 4, 8), 8);
    }

    /// STRIAKSHUTTLEHOLD M3: eleven frames are too few to judge: the ceiling stays 4x.
    #[test]
    fn striakshuttlehold_ceiling_few_frames() {
        assert_eq!(shuttle_ceiling(11, 0, 4, 8), 4);
    }

    /// STRIAKSHUTTLEHOLD M3: a mean lag past 100 ms keeps the ceiling at 4x.
    #[test]
    fn striakshuttlehold_ceiling_lags() {
        assert_eq!(shuttle_ceiling(12, 12 * 101, 4, 8), 4);
        assert_eq!(shuttle_ceiling(12, 12 * 100, 4, 8), 8);
    }

    /// STRIAKSHUTTLEHOLD M3: the ONE ladder takes the ceiling: 4x climbs to 8x when it opens, holds at 4x when not.
    #[test]
    fn striakshuttlehold_ladder_to_eight() {
        assert_eq!(shuttle_rate("shuttle+", true, 4, shuttle_ceiling(12, 0, 4, 8)), 8);
        assert_eq!(shuttle_rate("shuttle+", true, 4, shuttle_ceiling(3, 0, 4, 8)), 4);
        assert_eq!(shuttle_rate("shuttle+", true, 8, 4), 4);
    }
}
// ---- STRIASEQFACE (LEDGER SR9088): a sequence reel's rate and length as ONE commit (named tail block) ----
impl EditorState {
    /// Source `src`'s image-sequence rate `rate` (reduced frames a second, `edl`'s `* UNA SEQRATE`) and its length `dur` in
    /// ticks at that rate (the host knows the file count, so it computes `dur`), set in ONE commit: undo restores both. The same
    /// rate and length again commits nothing. Refused by name: no such source `EditError::NoSource`; a clip past the new
    /// length `EditError::OutOfSource` (`Timeline::validate`), the timeline unchanged.
    pub fn set_seq_rate(&mut self, src: crate::SourceId, rate: (u64, u64), dur: i64) -> Result<(), EditError> {
        let mut tl = self.timeline.clone();
        let s = tl.sources.iter_mut().find(|s| s.id == src).ok_or(EditError::NoSource)?;
        if s.seq_rate == Some(rate) && s.duration == dur {
            return Ok(());
        }
        s.seq_rate = Some(rate);
        s.duration = dur;
        tl.validate()?;
        self.commit(tl)?;
        Ok(())
    }
}
// ---- STRIAKCUTJUMPMORE (LEDGER SR9108): Home / End both faces bind (named tail block) ----
// One key means one word on both faces: Home / End are `verb`'s existing view words `home` / `end` (`seek` to 0 / to
// `timeline.end()`, no commit). Their keys are rows of the ONE table, `crate::keys::ROWS` (the host's `Home` / `End`, AppKit
// U+F729 / U+F72B). The kernel's keyboard fold sends no byte for Home / End (owed NLE-JUMP-ENDS-KERNEL-BYTES, the bench's),
// so they have no ring byte (STRIAKEYSDEFAULT SR1312 deleted the proposed 0x91 / 0x92, END_JUMP_KEYS and `end_jump_key`).
// The kernel Player routes every [`seek_word`] through its seek door (no save, no undo step).

/// STRIAKCUTJUMPMORE (SR9108): a word that only moves the playhead (a [`jump_word`], `home` or `end`): no save, no undo
/// step, no reselect. THE predicate the kernel Player's seek door reads.
pub fn seek_word(v: &str) -> bool {
    jump_word(v).is_some() || matches!(v.trim(), "home" | "end")
}

#[cfg(test)]
mod striakcutjumpmore_tests {
    use super::*;
    use crate::Kind;
    use crate::keys::{host_verb, ring_byte, ring_key, ring_row, Key, Named};

    #[test]
    fn striakcutjumpmore_bytes_name_home_and_end() {
        // STRIAKEYSDEFAULT (SR1312, MEASURE point 1): was `jump_key(0x91 / 0x92) == home / end`; the fold sends no Home / End byte
        assert_eq!((host_verb("Home"), host_verb("End")), (Some("home"), Some("end")));
        assert_eq!((ring_byte(Key::Named(Named::Home), 0), ring_byte(Key::Named(Named::End), 0)), (None, None));
        assert_eq!((ring_key(0x91), ring_key(0x92)), (None, None));
        let end_word = |b: u8| ring_row(b).map(|r| r.verb).filter(|w| matches!(*w, "home" | "end"));
        assert_eq!(end_word(0x1F), None);
        assert_eq!(end_word(0x90), None);
        assert_eq!(ring_row(0x1F).map(|r| r.verb), Some("cut-"), "the cut jumps keep their bytes");
        for w in ["home", "end", " end ", "cut-", "cut+", "marker-", "marker+"] {
            assert!(seek_word(w), "{w}");
        }
        for w in ["split", "mark", "unmark", "zoom+", "delete", ""] {
            assert!(!seek_word(w), "{w}");
        }
    }

    #[test]
    fn striakcutjumpmore_home_end_move_the_playhead_only() {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(a, 10, 30, 10)];
        let mut st = EditorState::new(tl);
        let tl0 = st.timeline.clone();
        let (home, end) = (host_verb("Home").unwrap(), host_verb("End").unwrap()); // STRIAKEYSDEFAULT (SR1312): the rows' words (no ring byte)
        st.seek(12);
        assert_eq!(st.verb(end), Some(Ok(())));
        assert_eq!(st.playhead, st.timeline.end());
        assert_eq!(st.verb(home), Some(Ok(())));
        assert_eq!(st.playhead, 0);
        assert_eq!(st.verb(home), Some(Ok(())));
        assert_eq!(st.playhead, 0);
        assert_eq!(st.timeline, tl0);
        assert!(!st.undo(), "Home / End are not an undo step");
    }
}
// ---- STRIAHISTORYNAMES (LEDGER SR9106): readable undo words with their amount (named tail block) ----
// SR876's ONE name store ([`EditorState::arm_word`]) reads [`EditorState::entry_word`] before SR9072's `counted_word`: the
// glyph trims (`[` `]` `{` `}`) name what they commit (`trim in -1` ... `trim out +1`; the face's `[` / `]` on a selected
// transition `transition -1` / `transition +1`), `mark-in` / `mark-out` the trim they commit with its amount (`trim in +3`),
// and a bare cycle (`kind`, `ease`, `size`) arms nothing so the cycle names its result through [`EditorState::with_word`]
// (`kind W001`, `ease inout`, `size A fill`). A drag's word carries its delta (`Drag::word`: `drag slip -5`).

impl EditorState {
    /// `v` as the word an undo entry is armed with: the commit it names, with its amount; `None` for a bare cycle word.
    pub fn entry_word(&self, v: &str) -> Option<alloc::string::String> {
        let trim = |edge: &str, d: i64| Some(alloc::format!("trim {edge} {d:+}"));
        let on_transition = self.selected_transition().is_some();
        match v {
            "clips-up" | "clips-down" => Some(self.landing_row(1, v == "clips-up").map_or_else(|| String::from(v), |l| format!("{v} to {l}"))), // STRIAUNDOHISTMOVETRACK (SR9943): a move to another track names its row (file tail)
            "kind" | "ease" | "size" => None,
            "[" if on_transition => Some(alloc::string::String::from("transition -1")),
            "]" if on_transition => Some(alloc::string::String::from("transition +1")),
            "[" => trim("in", -1),
            "]" => trim("in", 1),
            "{" => trim("out", -1),
            "}" => trim("out", 1),
            "mark-in" if self.selected().is_some() => trim("in", self.playhead - self.selected().map_or(0, |c| c.at)),
            "mark-out" if self.selected().is_some() => trim("out", self.playhead - self.selected().map_or(0, |c| c.end())),
            _ if v.split_ascii_whitespace().next() == Some("snapshot-restore") => Some(self.snapshot_restore_word(v)), // STRIASNAPSHOTHISTORY (SR10143): a put-back names the version it puts back, read at arm time before the put-back runs (file tail)
            _ => Some(self.sibling_word(v).unwrap_or_else(|| alloc::string::String::from(v))), // STRIAUNDOHISTNAMESSIBLINGS (SR9899): the roll / gain / fade / pan step words name what they commit (file tail)
        }
    }
    /// Run `f` with `w` armed as the name of the commit it makes (an outer armed word wins, as in [`EditorState::verb`]).
    pub fn with_word<R>(&mut self, w: &str, f: impl FnOnce(&mut EditorState) -> R) -> R {
        let armed = self.arm_word(w);
        let r = f(self);
        self.disarm_word(armed);
        r
    }
}

// ---- STRIAREVERSEEDIT (LEDGER SR9094): on a reversed selection the trim's edge names the TIMELINE edge (named tail block) ----
// A reversed clip shows `src_out` at its start and `src_in` at its end, so `trim` / `ripple_trim` map `Edge::In` (the
// start: keys `[` `]`, `mark-in`, the in handle's drag, `rtrim in`) to its `src_out` and `Edge::Out` to its `src_in`, the
// source delta negated (`[` still grows the start by one tick). `edge_delta` is the source delta that puts an edge at a
// tick in that frame (forward: exactly the old `src_at(t) - edge`). One commit per word or drag, as before.

/// STRIAREVERSEEDIT: `(edge, delta)` as the source-edge trim of `c`: unchanged for a forward clip (or none), swapped and
/// negated for a reversed one.
fn timeline_edge(c: Option<Clip>, edge: Edge, delta: i64) -> (Edge, i64) {
    match (c.is_some_and(|c| c.reverse), edge) {
        (false, _) => (edge, delta),
        (true, Edge::In) => (Edge::Out, -delta),
        (true, Edge::Out) => (Edge::In, -delta),
    }
}

/// STRIAREVERSEEDIT: the [`EditorState::trim`] delta that puts `c`'s `edge` at timeline tick `t`:
/// `src_in + floor((t - at) * rate)` minus that edge's source tick (forward: `src_at(t) - edge`; `timeline_edge` maps it).
fn edge_delta(c: &Clip, edge: Edge, t: i64) -> i64 {
    let k = c.src_in + crate::scale_q16(t - c.at, crate::eff_rate(c.rate_q16));
    k - match edge {
        Edge::In => c.src_in,
        Edge::Out => c.src_out,
    }
}

// ---- STRIAPANDRAGPT (LEDGER SR9112): move a pan point; the set road writes keyed points (named tail block) ----
// `move_pan_key` moves the selected clip's pan point at source tick `s0` to `s1` holding `pan`: SR9050's
// `Timeline::clear_pan_key` then `set_pan_key` under ONE `commit` (the view's `DragKind::PanPoint` release is its caller).
// Refused by name: no clip selected `NoClip`; no point at `s0`, or another point already at `s1`, `PanKey`; `s1` outside the
// clip's source window `OutOfSource`. The point unchanged commits nothing. SR959's set road (`pan_whole_set`) asks
// `set_pankey_piece` per audio clip: a KEYED clip takes the point at the playhead's source tick (a keyed clip not under the
// playhead, or already showing that pan there, is left alone), an unkeyed clip keeps the static pan; still one commit.
impl EditorState {
    /// The selected clip's pan point at source tick `s0` moved to `s1` with pan `pan` (one commit).
    pub fn move_pan_key(&mut self, s0: i64, s1: i64, pan: i8) -> Result<(), EditError> {
        let (track, idx) = self.selection.ok_or(EditError::NoClip)?;
        let c = self.selected().ok_or(EditError::NoClip)?;
        let p0 = c.pan_keys.points().iter().find(|q| q.0 == s0).ok_or(EditError::PanKey)?.1;
        if (s1, pan) == (s0, p0) {
            return Ok(());
        }
        if s1 < c.src_in || s1 >= c.src_out {
            return Err(EditError::OutOfSource);
        }
        if s1 != s0 && c.pan_keys.points().iter().any(|q| q.0 == s1) {
            return Err(EditError::PanKey);
        }
        let tl = self.timeline.clear_pan_key(track, idx, s0)?.set_pan_key(track, idx, s1, pan)?;
        self.commit(tl)?;
        Ok(())
    }
    /// SR959's set road, per audio clip `(t, i)` of `tl`: `None` when the clip has no pan points (the static pan, as before);
    /// `Some(None)` when it is keyed but the playhead is off it or it already shows `pan` there; else `Some(Some(_))`, `tl`
    /// with the point at the playhead's source tick set to `pan`.
    fn set_pankey_piece(&self, tl: &Timeline, t: usize, i: usize, pan: i8) -> Result<Option<Option<Timeline>>, EditError> {
        let c = *tl.tracks.get(t).ok_or(EditError::NoTrack)?.clips.get(i).ok_or(EditError::NoClip)?;
        if c.pan_keys.n == 0 {
            return Ok(None);
        }
        if !c.covers(self.playhead) || c.pan_at(self.playhead) == pan {
            return Ok(Some(None));
        }
        Ok(Some(Some(tl.set_pan_key(t, i, c.key_tick(self.playhead), pan)?))) // STRIAPANRATE (SR10008): the source tick the playhead plays (tests/mix.rs tail)
    }
}
// ---- STRIAOPACITYDRAGPT (LEDGER SR9113): the selected clip's opacity points replaced as one commit (named tail block) ----
// The opacity point drag (view.rs `Drag::finish_opacity_key`) moves or adds ONE point; SR9048's playhead words only add or
// remove at one tick, so the drag's commit replaces the PRIMARY selected clip's whole point set through `commit` (one undo
// step; the same points commit nothing). `validate` refuses points on an audio clip or out of order.
impl EditorState {
    /// STRIAOPACITYDRAGPT: the primary selected clip's opacity points become `keys`, as ONE edit.
    pub fn set_selected_opacity_keys(&mut self, keys: crate::OpacityKeys) -> Result<(), EditError> {
        let (track, idx) = self.selection.ok_or(EditError::NoClip)?;
        let mut tl = self.timeline.clone();
        crate::clip_mut(&mut tl, track, idx)?.opacity_keys = keys;
        tl.validate()?;
        if tl != self.timeline {
            self.commit(tl)?;
        }
        Ok(())
    }
}
// ---- STRIASOURCESCRUB (LEDGER SR9114): the source tick's text, for the standing line and the source ruler's labels (named tail block) ----
// [`EditorState::source_tc`] is the ONE text of a source tick: `source_line` and the face's source ruler labels both read it.

impl EditorState {
    /// Source tick `t` as text: the non-drop timecode at the timeline's whole fps (`edl::timecode`), else the tick number.
    pub fn source_tc(&self, t: i64) -> alloc::string::String {
        match self.timeline.fps() {
            Some(f) => edl::timecode(t, f),
            None => alloc::format!("{t}"),
        }
    }
}

#[cfg(test)]
mod striasourcescrub_tests {
    use super::*;

    /// The tick text is the timecode at a whole fps and the standing line reads it for the playhead and each mark.
    #[test]
    fn striasourcescrub_tc_is_the_standing_lines_text() {
        let mut tl = Timeline::new(25);
        tl.add_source("A", 50);
        let mut st = EditorState::new(tl);
        assert_eq!(st.source_tc(37), "00:00:01:12");
        assert_eq!(st.verb("source A"), Some(Ok(())));
        assert_eq!(st.source_seek(37), Ok(()));
        let line = st.source_line().unwrap();
        assert_eq!(line, alloc::format!("source A {}  in --  out --", st.source_tc(37)));
    }
}
// ---- STRIAKHELP (LEDGER SR9128): the keys help's phrases — moved whole to `crate::keys` by ONEKEYS (LEDGER SR1301), beside the key table ----
pub use crate::keys::{HELP, help_phrase};

#[cfg(test)]
mod striakhelp_tests {
    use super::*;

    /// Every phrase is non-empty and no two are the same (the host inverts the lookup; the Player groups rows by phrase).
    #[test]
    fn striakhelp_phrases_non_empty_and_distinct() {
        for (i, &(a, p)) in HELP.iter().enumerate() {
            assert!(!p.is_empty(), "{a}: an empty phrase");
            assert!(HELP[..i].iter().all(|&(b, q)| b != a && q != p), "{a}: a word or phrase twice");
        }
    }

    /// A word with no row is its own phrase; a word with one reads its phrase.
    #[test]
    fn striakhelp_phrase_falls_back_to_the_word() {
        assert_eq!(help_phrase("no-such-word"), "no-such-word");
        assert_eq!(help_phrase("zoom+"), "zoom in");
        assert_eq!(help_phrase("help"), "show / hide this help");
    }

    /// Every verb the kernel Player's EDIT_KEYS names (vplay.rs, listed here) has a row, so none falls back to its word.
    #[test]
    fn striakhelp_player_words_have_phrases() {
        let player = ["split", "delete", "undo", "redo", "[", "]", "{", "}", "mark-in", "mark-out", "zoom+", "zoom-", "zoom0", "size", "insert", "overwrite", "insert-marked", "overwrite-marked", "help"];
        for w in player {
            assert!(HELP.iter().any(|&(a, _)| a == w), "{w}: no phrase");
        }
        assert_eq!(help_phrase("split"), "split the clip at the playhead");
        assert_eq!(help_phrase("zoom0"), "zoom to the default");
    }
}
// ---- STRIASOURCEMEMORY (LEDGER SR9129): the mark words mark the loaded source (named tail block) ----
// While a source is loaded, `mark in` / `mark out` set the SOURCE's mark at the source playhead (`source_mark`: keeps the
// other, in not before out `EditError::Marks`) and `mark clear` clears both source marks: session state, no commit, no undo
// step, no dirty. Nothing loaded (the kernel Player never loads one): the export marks, as before.

impl EditorState {
    /// The `mark` words while a source is loaded; `None` with nothing loaded or for any other word.
    fn source_marks_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        self.source.as_ref()?;
        Some(match mark_words(v)? {
            Some(edge) => self.source_mark(edge),
            None => {
                if let Some(m) = self.source.as_mut() {
                    let _ = m; self.keep_source_marks((None, None)); // STRIASOURCEMARKSDOC (SR9180): the monitor and its reel's document marks (file tail)
                }
                Ok(())
            }
        })
    }
}

#[cfg(test)]
mod striasourcememory_tests {
    use super::*;
    use crate::Kind;

    /// With B loaded the mark words mark B at the source playhead (no commit); unloaded they are the export marks again.
    #[test]
    fn striasourcememory_mark_words_mark_the_loaded_source() {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_source("B", 40);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        let mut st = EditorState::new(tl);
        st.seek(7);
        assert_eq!(st.verb("source B"), Some(Ok(())));
        assert_eq!(st.source_seek(2), Ok(()));
        assert_eq!(st.verb("mark in"), Some(Ok(())));
        assert_eq!(st.source_seek(5), Ok(()));
        assert_eq!(st.verb("mark out"), Some(Ok(())));
        assert_eq!(st.source.as_ref().map(|m| m.marks), Some((Some(2), Some(5))));
        assert_eq!(st.source_seek(6), Ok(()));
        assert_eq!(st.verb("mark in"), Some(Err(EditError::Marks)));
        assert_eq!(st.verb("mark clear"), Some(Ok(())));
        assert_eq!(st.source.as_ref().map(|m| m.marks), Some((None, None)));
        assert_eq!((st.timeline.marks, st.undo_depth()), ((None, None), 0));
        assert_eq!(st.verb("unload"), Some(Ok(())));
        assert_eq!(st.verb("mark in"), Some(Ok(())));
        assert_eq!((st.timeline.marks, st.undo_depth()), ((Some(7), None), 1));
    }
}
// ---- STRIASEQIMPORT (LEDGER SR9122): a new source laid whole at the playhead as ONE commit (named tail block) ----
impl EditorState {
    /// A new source `reel` (`dur` ticks; `title` its title text, `seq_rate` its image-sequence rate, `edl`'s `* UNA TITLE` /
    /// `* UNA SEQRATE`) inserted whole at the playhead on the first video track through `Timeline::place` (`Mode::Insert`):
    /// ONE commit, so undo removes the source and the clip; the new clip is selected. Returns the source's id (its index,
    /// `Timeline::add_source`). The caller names a free reel (the face's `seq` word refuses a taken one; `add_title` picks
    /// `T<n>`). Refused by name: no video track `EditError::NoTrack`; `dur < 1` `EditError::Empty`.
    pub fn add_reel(&mut self, reel: &str, dur: i64, title: Option<&str>, seq_rate: Option<(u64, u64)>) -> Result<crate::SourceId, EditError> {
        let track = self.timeline.tracks.iter().position(|t| t.kind == crate::Kind::Video).ok_or(EditError::NoTrack)?;
        let mut tl = self.timeline.clone();
        let id = tl.add_source(reel, dur.max(0));
        if let Some(s) = tl.sources.last_mut() {
            s.title = title.map(alloc::string::String::from);
            s.seq_rate = seq_rate;
        }
        let at = self.playhead;
        let tl = tl.place(track, Clip::new(id, 0, dur, at), crate::Mode::Insert)?;
        self.commit(tl)?;
        let _ = self.select_at(track, at);
        Ok(id)
    }
}
// ---- STRIAPANSEEKPT (LEDGER SR9131): the playhead to the selected clip's previous / next point (named tail block) ----
// `pan prev` / `pan next` seek the playhead ([`EditorState::seek`]) to the nearest pan point the selected clip SHOWS
// ([`crate::Clip::pan_point_ticks`]) strictly before / after it; `point prev` / `point next` do the same over EVERY point kind
// the clip carries (pan, gain-envelope, opacity and placement points, SR9956 / SR9949 / SR10094; a sibling kind chains its ticks onto the one `ticks` line at the fold), and
// are what the face's `Alt+comma` / `Alt+period` fire. The search is THE shared [`crate::key_nav`]. View-only: no commit,
// no undo step, the document unchanged. Refused: no clip selected `EditError::NoClip`; no point that way `EditError::NoPoint`.
impl EditorState {
    /// The selected clip's previous (`fwd` false) / next point: pan points only (`all` false) or every kind (`all` true).
    pub fn point_nav(&mut self, all: bool, fwd: bool) -> Result<(), EditError> {
        let c = self.selected().ok_or(EditError::NoClip)?;
        let ticks = c.pan_point_ticks().chain(c.opacity_point_ticks().filter(move |_| all)).chain(c.gain_env_point_ticks().filter(move |_| all)) // every point kind the clip carries joins here (`all`); SR9949 opacity, SR9956 gain-envelope points join for point prev|next
            .chain(c.point_ticks().filter(move |_| all)); // STRIAPOINTNAVXKEYS (SR10094): placement points (SR9069's `Clip::point_ticks`, the ticks `pip prev|next` and the key marks read) join for point prev|next
        let to = crate::key_nav(ticks, self.playhead, fwd).ok_or(EditError::NoPoint)?;
        self.seek(to);
        Ok(())
    }
    /// The `pan prev|next` / `point prev|next` words of [`EditorState::verb`]; `None` for any other word.
    fn point_nav_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let (all, fwd) = match v {
            "pan prev" => (false, false),
            "pan next" => (false, true),
            "point prev" => (true, false),
            "point next" => (true, true),
            _ => return None,
        };
        Some(self.point_nav(all, fwd))
    }
}
// ---- STRIAKBANDSAVE (LEDGER SR9140): the committed word's note both faces show (named tail block) ----
// [`edit_note`] is the ONE note text after a successful word: a laying word's laid line ([`EditorState::laid_line`]) and the
// `target` words' `target: <V2|off>`. The host face's message row (stria nle_face.rs `laid_verb` / `target_verb`) and the
// kernel Player's band note (vplay.rs `laid_note`) both call it; every other word has no note on either face.

/// After a successful `verb` on `st`: the note both faces show (the host's message row, the Player's band): a laying word's
/// laid line, `target: <V2|off>` for `target`; `None` for every other word (neither face notes it).
pub fn edit_note(st: &EditorState, verb: &str) -> Option<alloc::string::String> {
    let w = verb.split_ascii_whitespace().next()?;
    if lays(w) {
        return st.laid_line(w);
    }
    if w == "target" {
        return Some(alloc::format!("target: {}", st.target_label().unwrap_or_else(|| "off".into())));
    }
    None
}

#[cfg(test)]
mod striakbandsave_tests {
    use super::*;
    use crate::Kind;

    /// A 25 fps cut list (A 13..23 at 0, B 0..10 at 10) on V1, V2 and A1.
    fn state() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        for t in [0, 2] {
            tl.tracks[t].clips = alloc::vec![Clip::new(a, 13, 23, 0), Clip::new(b, 0, 10, 10)];
        }
        EditorState::new(tl)
    }

    /// A laying word's note is its laid line, the word's first token naming it.
    #[test]
    fn striakbandsave_edit_note_is_the_laid_line() {
        for w in ["insert", "overwrite"] {
            let mut st = state();
            st.select(0, 1).unwrap();
            st.seek(15);
            assert_eq!(st.verb(w), Some(Ok(())), "{w}");
            assert_eq!(edit_note(&st, w), st.laid_line(w), "{w}");
            assert!(edit_note(&st, w).is_some(), "{w}");
        }
    }

    /// `target V2` notes `target: V2`, `target off` notes `target: off`.
    #[test]
    fn striakbandsave_edit_note_names_the_target() {
        let mut st = state();
        assert_eq!(st.verb("target V2"), Some(Ok(())));
        assert_eq!(edit_note(&st, "target V2").as_deref(), Some("target: V2"));
        assert_eq!(st.verb("target off"), Some(Ok(())));
        assert_eq!(edit_note(&st, "target off").as_deref(), Some("target: off"));
    }

    /// A word neither face notes has no note.
    #[test]
    fn striakbandsave_edit_note_none_for_other_words() {
        let mut st = state();
        st.select(0, 0).unwrap();
        st.seek(5);
        for w in ["split", "mark-in", "undo", "delete"] {
            let _ = st.verb(w);
            assert_eq!(edit_note(&st, w), None, "{w}");
        }
    }
}
// ---- STRIASEQHOLES (LEDGER SR9137): a sequence reel's hole policy as ONE commit (named tail block) ----
impl EditorState {
    /// Source `src`'s image-sequence hole policy (`true`: a missing file shows the last present one; `false`: refused by name,
    /// the default; `edl`'s `* UNA SEQHOLES`), set in ONE commit: undo restores it. The same policy again commits nothing.
    /// Refused by name: no such source `EditError::NoSource`.
    pub fn set_seq_holes(&mut self, src: crate::SourceId, hold: bool) -> Result<(), EditError> {
        let mut tl = self.timeline.clone();
        let s = tl.sources.iter_mut().find(|s| s.id == src).ok_or(EditError::NoSource)?;
        if s.seq_holes == hold {
            return Ok(());
        }
        s.seq_holes = hold;
        self.commit(tl)?;
        Ok(())
    }
}
// ---- STRIAKHELPTRANSPORT (LEDGER SR9147): the Player's transport words' phrases (named tail block) ----
// The kernel Player's help (vplay.rs `help_transport`) lists its transport keys first: Space `play` (player.rs `key_route`'s
// play / pause, the host's `play` word) and Left / Right `seek-` / `seek+` (the Player's step seek; the host binds those keys
// to `nudge-` / `nudge+`: owed NLE-KEYS-KERNEL-ARROWS). The seek phrases name no length: the step is the kernel's.

#[cfg(test)]
mod striakhelptransport_tests {
    use super::*;

    /// Every transport word the Player's help lists has a row in the one table, so none falls back to its word.
    #[test]
    fn striakhelptransport_player_transport_words_have_phrases() {
        for w in ["play", "seek-", "seek+"] {
            assert!(HELP.iter().any(|&(a, _)| a == w), "{w}: no phrase");
        }
        assert_eq!(help_phrase("play"), "play / pause");
        assert_eq!(help_phrase("seek-"), "seek back a step");
        assert_eq!(help_phrase("seek+"), "seek forward a step");
    }
}
// ---- STRIAKBANDREFUSAL (LEDGER SR9156): the refused word's note both faces show (named tail block) ----
// [`refusal_note`] is the ONE text of a refused word, `<word>: <EditError>`: the host face's message row (stria nle_face.rs
// `verb`, `key`, `transition_verb`, `mark_verb`, `laid_verb`, `target_verb`) and the kernel Player's band note (vplay.rs
// `edit_refused`; its serial refused line keeps its own shape) both call it.

/// The note both faces show for a refused `verb` (as the face spelled it): `<verb>: <why>`.
pub fn refusal_note(verb: &str, e: &EditError) -> alloc::string::String {
    match (nosel_kind(verb), e) { // STRIANOSEL (SR1338): a kind-2 `NoClip` says what it needs, a kind-1 one that nothing is there to cut
        (Some(NoSel::Need), EditError::NoClip) => crate::face::notes::needs_selection_note(verb),
        (Some(NoSel::Cut(f)), EditError::NoClip) if f != CutForm::AllTracks => crate::face::notes::nothing_to_cut_note(verb),
        _ => alloc::format!("{verb}: {e}"),
    }
}

#[cfg(test)]
mod striakbandrefusal_tests {
    use super::*;
    use crate::Kind;

    /// The note is the word, a colon and the EditError's text; STRIANOSEL (SR1338): a kind-1 word's `NoClip` adds that nothing
    /// is there to cut, a kind-2 word's what it needs.
    #[test]
    fn striakbandrefusal_note_is_word_colon_why() {
        assert_eq!(refusal_note("split", &EditError::NoClip), "split: no such clip; nothing to cut at the playhead (it is on an edit or in a gap)");
        assert_eq!(refusal_note("[", &EditError::NoClip), "[: no such clip; select the clip it acts on");
        assert_eq!(refusal_note("opacity-", &EditError::NoClip), "opacity-: no such clip");
        assert_eq!(refusal_note("size", &EditError::Policy), "size: no such size policy (letterbox, fill, stretch, adopt)");
    }

    /// A word the editor refuses notes `<word>: <its EditError>` (STRIANOSEL SR1338: a kind-2 `NoClip` names what it needs;
    /// `size`, a kind-3 word, now acts on the clip under the playhead with nothing selected).
    #[test]
    fn striakbandrefusal_note_of_a_refused_verb() {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0)];
        let mut st = EditorState::new(tl);
        st.deselect();
        match st.verb("delete") {
            Some(Err(e)) => assert_eq!(refusal_note("delete", &e), "delete: no such clip; select the clip it acts on"),
            other => panic!("delete: {other:?}"),
        }
        assert_eq!(st.verb("size"), Some(Ok(())));
        assert_eq!(st.selection, None);
    }
}
// ---- STRIAPANSET (LEDGER SR9158): the pan value as the face reads it — side words and a percent (named tail block) ----
// SR861's ONE pan value rule (`pan_words`, which `pan-key` re-feeds) also takes the face reading's own text (`pan_line`):
// `C` centre, `L` / `R` hard left / right, `L <p>` / `R <p>` with `p` an integer 0..=100, and `<n>%` with `n` an integer
// -100..=100 (negative = left). The percent maps to `round(p * 127 / 100)`, the exact inverse of the reading's
// `round(|cq8| * 100 / 127)` for every `p`. The side letter is case-insensitive. A bare integer stays the decimal's
// (`pan-key 1` is hard right). So `pan-key L 50` sets the point at the playhead to -64 in ONE commit, and `pan L 50` the
// static pan.

/// `pan C` / `pan L [<p>]` / `pan R [<p>]` / `pan <n>%` -> the pan (`cq8`); any other shape is `None` (the decimal's).
fn pan_side_words(v: &str) -> Option<i8> {
    let mut w = v.split_ascii_whitespace();
    if w.next() != Some("pan") {
        return None;
    }
    let t = w.next()?;
    let pct = |p: i32| (p.abs() * 127 + 50) / 100 * p.signum();
    let p: i32 = if let Some(n) = t.strip_suffix('%') {
        pct(n.parse::<i32>().ok().filter(|n| (-100..=100).contains(n))?)
    } else {
        let side: i32 = match t {
            "C" | "c" | "centre" => 0, // STRIAPANKEYNOTE (SR9177): the reading `pan: centre` types back
            "L" | "l" => -1,
            "R" | "r" => 1,
            _ => return None,
        };
        match w.next() {
            None => side * 127,
            Some(_) if side == 0 => return None,
            Some(n) => side * pct(n.parse::<i32>().ok().filter(|n| (0..=100).contains(n))?),
        }
    };
    w.next().is_none().then_some(p as i8)
}
// ---- STRIAMARKKEYSTOGGLE (LEDGER SR9163): the mark toggle, one pure rule both playheads read (named tail block) ----
// A mark word at the tick its mark already sits on clears that mark; anywhere else it sets it ([`mark_toggle`]). The host
// face's `in` / `out` toggles (timeline and loaded source) call it, and its keys `I` / `O` try
// [`EditorState::mark_toggle_word`] before THE verb dispatch's set road. The `mark in` / `mark out` words of
// [`EditorState::verb`] toggle through it too (STRIAMARKWORDTOGGLE SR9807); the kernel Player binds no mark word.

/// The mark toggle rule: `Some(marks)` with `edge`'s mark cleared when it sits at `at` (the word clears); `None` when the
/// word sets it (the caller's set road, with its in-before-out refusal).
pub fn mark_toggle(marks: (Option<i64>, Option<i64>), edge: Edge, at: i64) -> Option<(Option<i64>, Option<i64>)> {
    match edge {
        Edge::In if marks.0 == Some(at) => Some((None, marks.1)),
        Edge::Out if marks.1 == Some(at) => Some((marks.0, None)),
        _ => None,
    }
}

impl EditorState {
    /// `mark in` / `mark out` at the tick their mark sits on: that mark cleared (the loaded source's: session state, no
    /// commit; else the timeline's: one commit through [`EditorState::set_marks`]). `None` for any other word, or when the
    /// word would set (THE verb dispatch's road).
    pub fn mark_toggle_word(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let edge = mark_words(v)??;
        if let Some(m) = self.source.as_mut() {
            let k = mark_toggle(m.marks, edge, m.at)?; self.keep_source_marks(k); // STRIASOURCEMARKSDOC (SR9180): the monitor and its reel's document marks (file tail)
            return Some(Ok(()));
        }
        let marks = mark_toggle(self.timeline.marks, edge, self.playhead)?;
        Some(self.set_marks(marks))
    }
}

#[cfg(test)]
mod striamarkkeystoggle_tests {
    use super::*;
    use crate::Kind;

    /// The rule clears only the edge whose mark sits at the tick.
    #[test]
    fn striamarkkeystoggle_mark_toggle_clears_only_at_the_mark() {
        let m = (Some(5), Some(9));
        assert_eq!(mark_toggle(m, Edge::In, 5), Some((None, Some(9))));
        assert_eq!(mark_toggle(m, Edge::Out, 9), Some((Some(5), None)));
        assert_eq!(mark_toggle(m, Edge::In, 6), None);
        assert_eq!(mark_toggle(m, Edge::Out, 5), None);
        assert_eq!(mark_toggle((None, None), Edge::In, 0), None);
    }

    /// Unloaded the toggle word clears the timeline's mark in one commit; with B loaded it clears B's mark, no commit.
    #[test]
    fn striamarkkeystoggle_toggle_word_both_playheads() {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_source("B", 40);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        let mut st = EditorState::new(tl);
        st.seek(5);
        assert_eq!(st.verb("mark in"), Some(Ok(())));
        assert_eq!(st.mark_toggle_word("mark in"), Some(Ok(())));
        assert_eq!((st.timeline.marks, st.undo_depth()), ((None, None), 2));
        st.seek(6);
        assert_eq!(st.verb("mark in"), Some(Ok(())));
        st.seek(7);
        assert_eq!(st.mark_toggle_word("mark in"), None, "elsewhere the word sets");
        assert_eq!(st.mark_toggle_word("mark clear"), None);
        assert_eq!(st.mark_toggle_word("mark-in"), None);
        assert_eq!(st.mark_toggle_word("split"), None);
        assert_eq!((st.timeline.marks, st.undo_depth()), ((Some(6), None), 3));
        assert_eq!(st.verb("source B"), Some(Ok(())));
        assert_eq!(st.source_seek(2), Ok(()));
        assert_eq!(st.verb("mark in"), Some(Ok(())));
        assert_eq!(st.source.as_ref().map(|m| m.marks), Some((Some(2), None)));
        assert_eq!(st.mark_toggle_word("mark in"), Some(Ok(())));
        assert_eq!(st.source.as_ref().map(|m| m.marks), Some((None, None)));
        assert_eq!((st.timeline.marks, st.undo_depth()), ((Some(6), None), 3));
    }
}

// ---- STRIAKBANDDRAGREFUSAL (LEDGER SR9171): a refused drag's note, the label beside refusal_note (named tail block) ----
// [`drag_refusal_note`] is the ONE text of a refused drag, `drag: <EditError>` ([`refusal_note`] under the label `drag`,
// held once here): the host face's release (stria nle_face.rs `release`) and the kernel Player's band note (vplay.rs
// `drag_refused`; its serial refused line keeps its own shape) both call it. Answers SR9156's owed
// NLE-KERNEL-BAND-NOTES-DRAGREFUSAL.

/// The note both faces show for a refused drag: `drag: <why>`.
pub fn drag_refusal_note(e: &EditError) -> alloc::string::String {
    refusal_note("drag", e)
}

#[cfg(test)]
mod striakbanddragrefusal_tests {
    use super::*;

    /// The refused drag's note is the label `drag`, a colon and the EditError's text: refusal_note under `drag`.
    #[test]
    fn striakbanddragrefusal_note_is_drag_colon_why() {
        assert_eq!(drag_refusal_note(&EditError::Overlap), "drag: clips overlap");
        assert_eq!(drag_refusal_note(&EditError::OutOfSource), refusal_note("drag", &EditError::OutOfSource));
        assert_eq!(drag_refusal_note(&EditError::OutOfSource), "drag: past the source's end");
    }
}

// ---- STRIAPANKEYNOTE (LEDGER SR9177): the pan note both faces read (named tail block) ----
// The message row's pan reading, lifted from the host face (SR897's `pan_line`, SR9084's `pan_reading`) so every face reads
// it from ONE place: `pan: centre`, `pan: L <p>` or `pan: R <p>` (`p` the percent of the swing, `|cq8| * 100 / 127` rounded,
// at most 100), with ` keys <n>` after it on a keyed clip. The value between `pan: ` and ` keys` types back through the one
// pan value rule (`pan <value>`, `pan-key <value>`: SR9158's side words, `centre` included). [`pan_note_word`] names the
// words that leave the note: SR897's `pan-` / `pan` / `pan+` and SR9050's `pan-key [<x>]` / `pan-unkey`.

/// The pan reading of `pan_cq8`: -64 reads `pan: L 50`, 32 `pan: R 25`, 127 `pan: R 100`, 0 `pan: centre`.
pub fn pan_line(pan_cq8: i8) -> alloc::string::String {
    let p = ((pan_cq8 as i32).abs() * 100 + 63) / 127;
    match pan_cq8 {
        0 => alloc::string::String::from("pan: centre"),
        n if n < 0 => alloc::format!("pan: L {}", p.min(100)),
        _ => alloc::format!("pan: R {}", p.min(100)),
    }
}

/// True for the words whose success leaves the pan note: `pan-`, `pan`, `pan+`, `pan-key [<x>]`, `pan-unkey`.
pub fn pan_note_word(v: &str) -> bool {
    matches!(v, "pan-" | "pan" | "pan+") || pankey_words(v).is_some()
}

impl EditorState {
    /// The pan reading of the selected clip at the playhead ([`pan_line`] of `Clip::pan_at`, ` keys <n>` when keyed;
    /// `pan: centre` with nothing selected).
    pub fn pan_note(&self) -> alloc::string::String {
        let Some(c) = self.acting() else { return pan_line(0) }; // STRIANOSEL (SR1338): the clip a nothing-selected pan word acted on too
        let n = c.pan_keys.n;
        let line = pan_line(c.pan_at(self.playhead));
        if n > 0 { alloc::format!("{line} keys {n}") } else { line }
    }
}
// ---- STRIAENTRYWORDS (LEDGER SR9169): the edge and mark argument words as one const each (named tail block) ----
// `rtrim_words` and `mark_words` match these consts as patterns; the host face's Tab completion (`stria::nle_face`
// `WordList`) reads the arrays built from the same consts, and its `rtrim <tc>` amount word reads `EDGE_WORDS`.

/// STRIAENTRYWORDS (SR9169): the in-edge word of `rtrim` / `mark`.
pub const EDGE_IN: &str = "in";
/// STRIAENTRYWORDS (SR9169): the out-edge word of `rtrim` / `mark`.
pub const EDGE_OUT: &str = "out";
/// STRIAENTRYWORDS (SR9169): `mark clear`'s word.
pub const MARK_CLEAR: &str = "clear";
/// STRIAENTRYWORDS (SR9169): the words `rtrim` takes as its edge.
pub const EDGE_WORDS: [&str; 2] = [EDGE_IN, EDGE_OUT];
/// STRIAENTRYWORDS (SR9169): the words `mark` takes.
pub const MARK_WORDS: [&str; 3] = [EDGE_IN, EDGE_OUT, MARK_CLEAR];

#[cfg(test)]
mod striaentrywords_tests {
    use super::*;

    /// Every const word parses through its parser; the verdicts are the literals' (`mark clear`, `rtrim in 3`, not `mark x`).
    #[test]
    fn striaentrywords_edge_and_mark_words() {
        assert_eq!(MARK_WORDS.map(|w| mark_words(&alloc::format!("mark {w}"))), [Some(Some(Edge::In)), Some(Some(Edge::Out)), Some(None)]);
        assert_eq!(EDGE_WORDS.map(|w| rtrim_words(&alloc::format!("rtrim {w} -2"))), [Some((Edge::In, -2)), Some((Edge::Out, -2))]);
        assert_eq!(mark_words("mark x"), None);
        assert_eq!(rtrim_words("rtrim clear 1"), None);
        assert_eq!(EDGE_WORDS, ["in", "out"]);
    }
}
// ---- STRIASEQRELINK (LEDGER SR9174): a sequence reel's pattern as ONE commit (named tail block) ----
impl EditorState {
    /// Source `src`'s image-sequence pattern (`edl`'s `* UNA SEQPATH`) set to `path` in ONE commit, so undo restores it and
    /// the face reads dirty (the host face's `seq-relink` word; the host reopened the files first). The same pattern again
    /// commits nothing. Refused by name: no such source `EditError::NoSource`.
    pub fn set_seq_path(&mut self, src: crate::SourceId, path: alloc::string::String) -> Result<(), EditError> {
        let mut tl = self.timeline.clone();
        let s = tl.sources.iter_mut().find(|s| s.id == src).ok_or(EditError::NoSource)?;
        if s.seq_path.as_deref() == Some(path.as_str()) {
            return Ok(());
        }
        s.seq_path = Some(path);
        self.commit(tl)?;
        Ok(())
    }
}
// ---- STRIAKTARGET (LEDGER SR9182): the bare `target` step both faces' `A` fires (named tail block) ----
// No code: the bare `target` word ([`EditorState::verb`] -> `target_verb`) IS the step the host KEYS `A` and the kernel
// Player's `A` byte both fire; the note is [`edit_note`]'s. This test pins the step and the insert roads' aim on it.

#[cfg(test)]
mod striaktarget_tests {
    use super::*;
    use crate::Kind;

    /// The bare `target` steps off -> V1 -> V2 -> A1 -> off with no undo step and the timeline untouched, its note naming
    /// each; `insert` with the shown clip on V2 lays on the stepped target V1 (V2 untouched); on A1 a video clip is `Kind`.
    #[test]
    fn striaktarget_bare_target_steps_and_steers() {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        for t in [0, 1] {
            tl.tracks[t].clips = alloc::vec![Clip::new(a, 13, 23, 0), Clip::new(b, 0, 10, 10)];
        }
        let tl0 = tl.clone();
        let mut st = EditorState::new(tl);
        st.select(1, 1).unwrap();
        st.seek(5);
        assert_eq!(st.verb("target"), Some(Ok(())));
        assert_eq!((st.target, st.undo_depth()), (Some(0), 0));
        assert_eq!(st.timeline, tl0, "the target is not the document");
        assert_eq!(edit_note(&st, "target").as_deref(), Some("target: V1"));
        assert_eq!(st.verb("insert"), Some(Ok(())));
        assert_eq!(st.timeline.tracks[1], tl0.tracks[1], "the shown clip's own track is untouched");
        assert_ne!(st.timeline.tracks[0], tl0.tracks[0], "laid on the target V1");
        assert_eq!(st.undo_depth(), 1);
        assert_eq!(st.verb("target"), Some(Ok(())));
        assert_eq!(edit_note(&st, "target").as_deref(), Some("target: V2"));
        assert_eq!(st.verb("target"), Some(Ok(())));
        assert_eq!(edit_note(&st, "target").as_deref(), Some("target: A1"));
        let before = st.timeline.clone();
        assert_eq!(st.verb("insert"), Some(Err(EditError::Kind)));
        assert_eq!(st.timeline, before);
        assert_eq!(st.verb("target"), Some(Ok(())));
        assert_eq!((st.target, edit_note(&st, "target").as_deref()), (None, Some("target: off")));
        assert_eq!(st.undo_depth(), 1, "the steps take no undo step");
    }
}
// ---- STRIASOURCEMARKSDOC (LEDGER SR9180): each reel keeps its own source marks on the document (named tail block) ----
// The loaded monitor's marks ([`SourceMon::marks`]) mirror its reel's document marks (`Source::marks`): every write goes
// through [`EditorState::keep_source_marks`] (both, through `Timeline::set_source_marks`), and a load reads the reel's
// kept marks, so loading reel B then reel A again shows A's. No commit, no undo step; the document is dirty (the face's
// `dirty` reads the timeline) and the EDL keeps them (`* UNA SRCMARK`). Undo / redo swap whole snapshots, so they carry
// the current source marks onto the restored one ([`EditorState::carry_source_marks`]).

impl EditorState {
    /// The loaded source's marks set to `m`, on the monitor and on its reel's document marks; nothing loaded: nothing.
    pub fn keep_source_marks(&mut self, m: (Option<i64>, Option<i64>)) {
        let Some(mon) = self.source.as_mut() else { return };
        mon.marks = m;
        let src = mon.src;
        if let Ok(tl) = self.timeline.set_source_marks(src, m) {
            self.timeline = tl;
        }
    }
    /// Each source's marks copied by id from `from` onto the current timeline (a source `from` lacks keeps its own).
    fn carry_source_marks(&mut self, from: &Timeline) {
        for s in self.timeline.sources.iter_mut() {
            if let Some(f) = from.source(s.id) {
                s.marks = f.marks;
                s.media_path = f.media_path.clone(); // STRIAWATCHRELINKSAVE (SR9931): a relinked reel's file is no undo step either (file tail)
            }
        }
    }
}

#[cfg(test)]
mod striasourcemarksdoc_tests {
    use super::*;
    use crate::{Kind, SourceId};

    /// A 0..20 at 0 on V1; A (50 ticks) and B (40 ticks).
    fn state() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_source("B", 40);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        EditorState::new(tl)
    }

    fn words(st: &mut EditorState, vs: &[&str]) {
        for v in vs {
            assert_eq!(st.verb(v), Some(Ok(())), "{v}");
        }
    }

    /// Loading B then A again shows A's marks; each reel's marks sit on its document Source; no undo step.
    #[test]
    fn striasourcemarksdoc_reload_shows_the_reels_marks() {
        let mut st = state();
        words(&mut st, &["source B", "src-next", "src-in", "source A", "src-next", "src-next", "src-out"]);
        assert_eq!(st.source.as_ref().map(|m| m.marks), Some((None, Some(2))));
        words(&mut st, &["source B"]);
        assert_eq!(st.source.as_ref().map(|m| m.marks), Some((Some(1), None)), "B's marks again");
        words(&mut st, &["unload", "source A"]);
        assert_eq!(st.source.as_ref().map(|m| m.marks), Some((None, Some(2))), "A's marks after an unload");
        assert_eq!(st.timeline.source(SourceId(0)).map(|s| s.marks), Some((None, Some(2))));
        assert_eq!(st.timeline.source(SourceId(1)).map(|s| s.marks), Some((Some(1), None)));
        words(&mut st, &["mark clear"]);
        assert_eq!(st.timeline.source(SourceId(0)).map(|s| s.marks), Some((None, None)), "mark clear clears the reel's");
        assert_eq!((st.undo_depth(), st.timeline.marks), (0, (None, None)));
    }

    /// Undo and redo swap the timeline but keep the source marks set since.
    #[test]
    fn striasourcemarksdoc_undo_keeps_source_marks() {
        let mut st = state();
        st.seek(5);
        words(&mut st, &["mark in", "source B", "src-next", "src-next", "src-out"]);
        assert_eq!(st.undo_depth(), 1);
        assert!(st.undo());
        assert_eq!(st.timeline.marks, (None, None), "the export mark undone");
        assert_eq!(st.timeline.source(SourceId(1)).map(|s| s.marks), Some((None, Some(2))), "B's mark kept");
        assert!(st.redo());
        assert_eq!(st.timeline.marks, (Some(5), None));
        assert_eq!(st.timeline.source(SourceId(1)).map(|s| s.marks), Some((None, Some(2))));
        assert_eq!(st.source.as_ref().map(|m| m.marks), Some((None, Some(2))));
    }

    /// The one validator refuses by name and changes nothing.
    #[test]
    fn striasourcemarksdoc_set_source_marks_refusals() {
        let tl = state().timeline;
        assert_eq!(tl.set_source_marks(SourceId(7), (Some(1), None)), Err(EditError::NoSource));
        assert_eq!(tl.set_source_marks(SourceId(1), (Some(-1), None)), Err(EditError::Negative));
        assert_eq!(tl.set_source_marks(SourceId(1), (Some(40), None)), Err(EditError::Marks));
        assert_eq!(tl.set_source_marks(SourceId(1), (None, Some(41))), Err(EditError::Marks));
        assert_eq!(tl.set_source_marks(SourceId(1), (Some(5), Some(5))), Err(EditError::Marks));
        let ok = tl.set_source_marks(SourceId(1), (Some(0), Some(40))).unwrap();
        assert_eq!(ok.source(SourceId(1)).map(|s| s.marks), Some((Some(0), Some(40))));
        assert_eq!(ok.source(SourceId(0)).map(|s| s.marks), Some((None, None)));
    }
}
// ---- STRIAOPACITYEASE (LEDGER SR9192): the `opacity-ease` word through the one commit (named tail block) ----
// `opacity-ease <linear|hold|in|out|inout>` ([`crate::leave_from_name`]) sets how the curve leaves the opacity point at
// the playhead on every selected clip under it, as ONE commit through `Timeline::set_opacity_ease` (the same leave again
// commits nothing). Refused by name: no selection `EditError::NoClip`; a bare word, an extra word, an unknown name, or no
// point at the playhead `EditError::OpacityKey`.
impl EditorState {
    /// STRIAOPACITYEASE: the opacity point at the playhead on each selected clip under it leaving by `leave` (`None`: hold).
    pub fn set_opacity_ease(&mut self, leave: Option<crate::Ease>) -> Result<(), EditError> {
        if self.set.is_empty() {
            return Err(EditError::NoClip);
        }
        let tl = self.timeline.set_opacity_ease(&self.set, self.playhead, leave)?;
        if tl != self.timeline {
            self.commit(tl)?;
        }
        Ok(())
    }
    /// STRIAOPACITYEASE: the `opacity-ease` word of [`EditorState::verb`]; `None` for any other word.
    fn opacity_ease_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        if v.split_ascii_whitespace().eq(["opacity-ease"]) { return Some(self.cycle_opacity_ease()); } let mut w = v.split_ascii_whitespace(); // STRIAOPACITYEASEFACE (SR9212): the bare word cycles the leave (file tail)
        if w.next() != Some("opacity-ease") {
            return None;
        }
        Some(match (w.next().and_then(crate::leave_from_name), w.next()) {
            (Some(leave), None) => self.set_opacity_ease(leave),
            _ => Err(EditError::OpacityKey),
        })
    }
}
// ---- STRIAEXPORTPRESET (LEDGER SR9198): save / drop a named export preset through the one commit (named tail block) ----
// The face (`stria::nle_face` `export-preset save|drop <name>`) builds the preset from its last ended export and stores or
// drops it here: ONE `commit` each (undo-able, it dirties the document, `edl::write` keeps it as `* UNA EXPORT`). Not a
// word of `EditorState::verb`: saving needs the face's last export, and the kernel Player exports nothing.

impl EditorState {
    /// Store `p` (a same-named preset replaced in place): ONE commit. False when an identical preset is already stored
    /// (no undo step).
    pub fn save_export_preset(&mut self, p: crate::ExportPreset) -> bool {
        let Some(tl) = self.timeline.put_export_preset(p) else { return false };
        self.commit(tl);
        true
    }
    /// Drop the preset named `name`: ONE commit. False when none has that name (no undo step).
    pub fn drop_export_preset(&mut self, name: &str) -> bool {
        let Some(tl) = self.timeline.drop_export_preset(name) else { return false };
        self.commit(tl);
        true
    }
}
// ---- STRIACLIPDISABLE (LEDGER SR9199): the `clip-off` word through the one commit (named tail block) ----
// `clip-off` toggles the selection's switch as ONE commit through `Timeline::set_off`: every selected clip off, or on
// when every one is already off. Refused by name: no selection `EditError::NoClip`.
impl EditorState {
    /// STRIACLIPDISABLE: the selection switched off (on when every selected clip is off), one commit.
    pub fn toggle_off(&mut self) -> Result<(), EditError> {
        if self.set.is_empty() {
            return Err(EditError::NoClip);
        }
        let all_off = self.set.iter().all(|&(t, i)| self.timeline.tracks.get(t).and_then(|tr| tr.clips.get(i)).is_some_and(|c| c.off));
        let tl = self.timeline.set_off(&self.set, !all_off)?;
        self.commit(tl)?;
        Ok(())
    }
    /// STRIACLIPDISABLE: the `clip-off` word of [`EditorState::verb`]; `None` for any other word.
    fn clip_off_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        (v == "clip-off").then(|| self.toggle_off())
    }
}
// ---- STRIACLIPSWAP (LEDGER SR9204): the neighbour swap words through the one commit (named tail block) ----
// `swap-next` / `swap-prev` trade the selected clip with the clip after / before it on its track
// (`Timeline::swap_clips`), ONE `commit`, and the selection follows the moved clip so the word repeats. Refused by name:
// nothing selected `EditError::NoClip`; a set that is not one run on one track, no neighbour, or a transition / fade on
// the run's edges `EditError::Swap` (STRIACLIPSWAPMORE SR9220: a run of selected clips moves as one block).
impl EditorState {
    /// STRIACLIPSWAP: the selected clip trades places with its next (`next`) or previous neighbour.
    pub fn swap_selected(&mut self, next: bool) -> Result<(), EditError> { self.swap_selected_by(next, false) } fn swap_selected_by(&mut self, next: bool, sync: bool) -> Result<(), EditError> { // STRIACLIPSWAPSYNC (SR9279): the body takes `sync` (the `swap-next sync` / `swap-prev sync` words, file tail)
        let (t, i) = self.selection.ok_or(EditError::NoClip)?;
        let (lo, hi) = self.selected_run().or_else(|| self.selected_linked_run()).ok_or(EditError::Swap)?; // STRIACLIPSWAPLINKS (SR9833, re-cut SR10076): or the primary's run with its link mates (file tail); STRIACLIPSWAPMORE (SR9220): the set as one run (file tail)
        let (a, m, b) = if next { (lo, hi + 1, hi + 2) } else { (lo.checked_sub(1).ok_or(EditError::Swap)?, lo, hi + 1) };
        let tl = self.swap_runs_picked(sync, t, a, m, b)?; // STRIACLIPSWAPSYNC (SR9279): `swap_runs`, or `swap_runs_sync` for the sync words (file tail)
        self.timeline.swap_keeps_fades(&tl)?; // STRIACLIPSWAPAUDIOPAIR (SR9873): an implied audio fade on a track the swap does not move is refused `SwapFade`, before the commit (lib.rs file tail)
        self.commit(tl)?;
        let to = |k: usize| if next { k + 1 } else { k - 1 };
        let picks: Vec<(usize, usize)> = (lo..=hi).map(|k| (t, to(k))).collect();
        self.select_many(&picks, false);
        self.selection = Some((t, to(i)));
        Ok(())
    }
    /// The swap words of [`EditorState::verb`]; `None` for any other word.
    fn swap_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        if let Some(next) = swap_sync_word(v) { return Some(self.swap_selected_by(next, true)); } match v { // STRIACLIPSWAPSYNC (SR9279): `swap-next sync` / `swap-prev sync` swap the mirroring tracks too (file tail)
            "swap-next" => Some(self.swap_selected(true)),
            "swap-prev" => Some(self.swap_selected(false)),
            _ => None,
        }
    }
}

// ---- STRIASOURCEKEPT (LEDGER SR9206): the source monitor kept on the document (named tail block) ----
// The loaded monitor (reel and source playhead) rides the document as `Timeline::source_mon` (`* UNA SOURCEMON`, edl.rs
// tail). The HOST face writes it at save ([`EditorState::keep_source_mon`]) and restores it at its own open
// ([`EditorState::open_source_mon`], THE load road, so the reel's kept marks come with it). Loading, stepping or playing
// the monitor does not touch the field, so it does not dirty the document. [`EditorState::open`] restores nothing: the
// kernel Player opens through it and shows no monitor (it keeps the line verbatim through its own save).

impl EditorState {
    /// The document's saved monitor set from the loaded one: `(reel, source playhead)`, or none when nothing is loaded.
    pub fn keep_source_mon(&mut self) {
        let mon = self.source_mon_kept(); // STRIAVIEWSTATEAUTOSAVE (SR9927): the pair read by the one `&self` fn (file tail)
        self.timeline.source_mon = mon;
    }
    /// The document's saved monitor loaded (no saved monitor: nothing, `Ok`). An unknown reel: `EditError::NoSource`; a
    /// tick at or past the reel's end: `EditError::OutOfSource`; on a refusal nothing is loaded. Pushes nothing.
    pub fn open_source_mon(&mut self) -> Result<(), EditError> {
        let Some((reel, t)) = self.timeline.source_mon.clone() else { return Ok(()) };
        let s = self.timeline.source_by_reel(&reel).ok_or(EditError::NoSource)?;
        if t < 0 || t >= s.duration {
            return Err(EditError::OutOfSource);
        }
        let id = s.id;
        self.load_source_at(id, t, &[])
    }
}

#[cfg(test)]
mod striasourcekept_tests {
    use super::*;
    use crate::{Kind, SourceId};

    /// A 0..20 at 0 on V1; A (50 ticks) and B (40 ticks).
    fn state() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_source("B", 40);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        EditorState::new(tl)
    }

    /// The loaded monitor written as (reel, tick); unloaded: none; loading and stepping alone leave the field alone.
    #[test]
    fn striasourcekept_keep_writes_the_loaded_monitor() {
        let mut st = state();
        for v in ["source B", "src-next", "src-next", "src-next"] {
            assert_eq!(st.verb(v), Some(Ok(())), "{v}");
        }
        assert_eq!(st.timeline.source_mon, None, "a monitor change does not touch the document");
        st.keep_source_mon();
        assert_eq!(st.timeline.source_mon, Some((alloc::string::String::from("B"), 3)));
        assert_eq!(st.verb("unload"), Some(Ok(())));
        st.keep_source_mon();
        assert_eq!(st.timeline.source_mon, None);
        assert_eq!(st.undo_depth(), 0);
    }

    /// The saved monitor reopens B at its tick with B's kept marks and pushes nothing; refusals load nothing.
    #[test]
    fn striasourcekept_open_restores_or_refuses() {
        let mut tl = state().timeline.set_source_marks(SourceId(1), (Some(2), None)).unwrap();
        tl.source_mon = Some((alloc::string::String::from("B"), 7));
        let mut st = EditorState::new(tl.clone());
        assert_eq!(st.source, None, "EditorState::new / open restore nothing (the kernel Player's road)");
        assert_eq!(st.open_source_mon(), Ok(()));
        assert_eq!(st.source.as_ref().map(|m| (m.src, m.at, m.marks)), Some((SourceId(1), 7, (Some(2), None))));
        assert_eq!((st.timeline.clone(), st.undo_depth()), (tl.clone(), 0));
        for (mon, e) in [(("Z", 1), EditError::NoSource), (("B", 40), EditError::OutOfSource)] {
            let mut tl = tl.clone();
            tl.source_mon = Some((alloc::string::String::from(mon.0), mon.1));
            let mut st = EditorState::new(tl.clone());
            assert_eq!(st.open_source_mon(), Err(e));
            assert_eq!((st.source.clone(), st.timeline.clone()), (None, tl), "nothing loaded, the document unchanged");
        }
        let mut none = state();
        assert_eq!(none.open_source_mon(), Ok(()));
        assert_eq!(none.source, None);
    }
}
// ---- STRIARAZORALL (LEDGER SR9205): `split-all` / `split-sel` cut several tracks at the playhead in one commit (named tail block) ----
// `split-all` cuts every track whose clip the playhead falls strictly inside; `split-sel` cuts only the tracks of the
// selected clips the playhead falls strictly inside. Both run `Timeline::split_many` (THE one `Timeline::split_linked` per
// track on a running value: any refusal, e.g. a cut inside a transition's span, refuses the whole word with nothing
// changed) through the ONE `commit` (one undo step); the right-hand halves become the selection. Nothing under the
// playhead is `EditError::NoClip`. Owed: NLE-RAZOR-ALL-KERNEL-KEY (the kernel Player's EDIT_KEYS line, a granted byte),
// NLE-RAZOR-ALL-HOST-KEY (a host KEYS row and its help phrase), NLE-RAZOR-ALL-LOCK (skip locked tracks).
impl EditorState {
    /// STRIARAZORALL: the two razor words; `None` for any other word.
    fn razor_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        match v {
            "split-all" => Some(self.split_all()),
            "split-sel" => Some(self.split_selected()),
            "split-marks" => Some(self.split_marks()), // STRIARAZORKEYS (SR9223): cut every track at the marks (file tail)
            _ => None,
        }
    }
    /// The clip on `track` the playhead falls strictly inside (`at < playhead < end`).
    fn razor_under(&self, track: usize) -> Option<usize> {
        self.timeline.spanning(track, self.playhead) // STRIARAZORKEYS (SR9223): the strict test lives in `Timeline::spanning`
    }
    /// Cut every track at the playhead (`split-all`).
    pub fn split_all(&mut self) -> Result<(), EditError> {
        let tracks: Vec<usize> = (0..self.timeline.tracks.len()).filter(|&k| self.razor_under(k).is_some() && !self.timeline.tracks[k].locked).collect(); // STRIARAZORALLLOCK (SR9820): a locked track is skipped (file tail)
        self.split_tracks(&tracks).map_err(|e| self.razor_locked_err(e, "split-all")) // STRIARAZORALLLOCK (SR9820): nothing left but locked tracks refuses `Locked` (file tail)
    }
    /// Cut the selected clips at the playhead (`split-sel`); a selected clip not under the playhead is not cut.
    pub fn split_selected(&mut self) -> Result<(), EditError> {
        self.selection.ok_or(EditError::NoClip)?;
        let tracks: Vec<usize> = self.set.iter().filter(|&&(t, i)| self.razor_under(t) == Some(i) && !self.timeline.tracks[t].locked).map(|&(t, _)| t).collect(); // STRIARAZORALLLOCK (SR9820): a pick on a locked track is skipped (file tail)
        self.split_tracks(&tracks).map_err(|e| self.razor_locked_err(e, "split-sel")) // STRIARAZORALLLOCK (SR9820): nothing left but locked tracks refuses `Locked` (file tail)
    }
    /// ONE commit of `Timeline::split_many` over `tracks`; the right halves of every track the cut changed (a linked mate's
    /// on a track not given too) become the set, the primary the right half on the old primary's track when that track was cut, else the first.
    fn split_tracks(&mut self, tracks: &[usize]) -> Result<(), EditError> {
        let tl = self.timeline.split_many(tracks, self.playhead)?;
        let cut: Vec<usize> = (0..tl.tracks.len()).filter(|&k| self.timeline.spanning(k, self.playhead).is_some() && tl.spanning(k, self.playhead).is_none()).collect(); // STRIASPLITSELLINKSET (SR9892): every track the word cut, a linked mate's too
        let old = self.selection.map(|p| p.0);
        self.commit(tl)?;
        let ph = self.playhead;
        let mut set: Vec<(usize, usize)> = cut.iter().filter_map(|&k| self.timeline.clip_at(k, ph).map(|i| (k, i))).collect(); // STRIASPLITSELLINKSET (SR9892): from what the cut changed, not the tracks given
        set.sort_unstable();
        set.dedup();
        self.selection = old.and_then(|t| set.iter().copied().find(|p| p.0 == t)).or(set.first().copied());
        self.set = set;
        self.settle();
        Ok(())
    }
}
// ---- STRIAMATCHFRAME (LEDGER SR9201): match frame from the timeline playhead (named tail block) ----
// NLE-MATCH-FRAME: the word `match` loads the reel of the clip under the TIMELINE playhead into the source monitor: the
// selected clip when it covers the playhead, else the schedule's ONE winner there (`schedule::top` over the video
// tracks), at the source tick that clip shows at the playhead ([`clip_src_tick`], the one clamped clip source tick bare
// `source` reads too). When the reel has no marks yet (the same reel already loaded with a mark keeps its marks) the
// source in / out take the clip's source range. The monitor records the matched tick (`SourceMon::matched`), the host
// face's source strip scrub snaps to it (SR9184's targets). Session state: no commit, no undo step, no dirty, timeline,
// playhead and selection untouched. A gap at the playhead is refused by name (`EditError::NoClip`), nothing loaded.

/// The source tick clip `c` shows at timeline tick `t`, clamped into the clip (the clip's rate and direction: `Clip::key_tick`).
fn clip_src_tick(c: Clip, t: i64) -> i64 {
    c.key_tick(t.clamp(c.at, (c.end() - 1).max(c.at))) // STRIAMATCHRATE (SR10007): the clip's own clock, clamped into the clip (file tail)
}

impl EditorState {
    /// The clip `match` loads: the selected clip if it covers the playhead, else the top video clip there (the
    /// schedule's winner rule). `None` in a gap.
    pub fn match_clip(&self) -> Option<Clip> {
        if let Some(c) = self.selected().filter(|c| c.covers(self.playhead)) {
            return Some(c);
        }
        let (t, i) = crate::schedule::top(&self.timeline, crate::Kind::Video, self.playhead)?;
        self.timeline.tracks.get(t)?.clips.get(i).copied()
    }
    /// Load [`EditorState::match_clip`]'s reel at the source tick it shows at the playhead; marks: the same reel's kept
    /// marks, else the loaded monitor's own, else the clip's source range; the matched tick recorded. Pushes nothing.
    pub fn match_frame(&mut self) -> Result<(), EditError> {
        let c = self.match_clip().ok_or(EditError::NoClip)?;
        let set = |k: &(Option<i64>, Option<i64>)| k.0.is_some() || k.1.is_some();
        let kept = self.source.as_ref().filter(|m| m.src == c.src && set(&m.marks)).map(|m| m.marks);
        self.load_source_at(c.src, clip_src_tick(c, self.playhead), &[])?;
        let m = self.source.as_mut().ok_or(EditError::NoSource)?;
        let own = Some(m.marks).filter(set);
        m.marks = kept.or(own).unwrap_or((Some(c.src_in), Some(c.src_out)));
        m.matched = Some(m.at);
        Ok(())
    }
    /// The `match` word of [`EditorState::verb`] (no argument); `None` for any other word.
    fn match_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        (v.trim() == "match").then(|| self.match_frame()).or_else(|| self.match_back_verb(v)) // STRIAMATCHREVERSE (SR9224): and `match-back` (file tail)
    }
}

#[cfg(test)]
mod striamatchframe_tests {
    use super::*;
    use crate::{Kind, SourceId};

    /// A (50) and B (50); V1 and A1 each A 13..23 at 0, B 0..10 at 10, A 23..33 at 25 (a gap 20..25).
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

    /// The selected clip covering the playhead is matched: B at 5, the clip's range as marks, the tick recorded; the
    /// timeline, playhead, selection and undo stacks untouched.
    #[test]
    fn striamatchframe_selected_covering_wins() {
        let mut st = state();
        st.select(0, 1).unwrap();
        st.seek(15);
        let tl0 = st.timeline.clone();
        assert_eq!(st.verb("match"), Some(Ok(())));
        assert_eq!(st.source, Some(SourceMon { src: SourceId(1), at: 5, marks: (Some(0), Some(10)), kinds: alloc::vec![Kind::Video, Kind::Audio], matched: Some(5) }));
        assert_eq!((st.timeline.clone(), st.playhead, st.selection, st.undo_depth(), st.redo_depth()), (tl0, 15, Some((0, 1)), 0, 0));
    }

    /// A selection off the playhead gives way to the top video clip there (V2 over V1); a covering selection, even on
    /// an audio track, wins over V2.
    #[test]
    fn striamatchframe_top_video_when_selection_does_not_cover() {
        let mut st = state();
        let v2 = st.timeline.add_track(Kind::Video);
        st.timeline.tracks[v2].clips = alloc::vec![Clip::new(SourceId(0), 40, 45, 12)];
        st.select(1, 0).unwrap();
        st.seek(15);
        assert_eq!(st.match_clip(), Some(Clip::new(SourceId(0), 40, 45, 12)));
        assert_eq!(st.verb("match"), Some(Ok(())));
        let m = st.source.clone().unwrap();
        assert_eq!((m.src, m.at, m.marks, m.matched), (SourceId(0), 43, (Some(40), Some(45)), Some(43)));
        st.select(1, 1).unwrap();
        assert_eq!(st.verb("match"), Some(Ok(())));
        let m = st.source.clone().unwrap();
        assert_eq!((m.src, m.at, m.marks, m.matched), (SourceId(1), 5, (Some(0), Some(10)), Some(5)));
    }

    /// A gap at the playhead is refused by name and leaves the monitor as it was.
    #[test]
    fn striamatchframe_gap_refused_by_name() {
        let mut st = state();
        st.seek(22);
        assert_eq!(st.verb("match"), Some(Err(EditError::NoClip)));
        assert_eq!(st.source, None);
        assert_eq!(st.verb("source A"), Some(Ok(())));
        let before = st.source.clone();
        assert_eq!(st.verb("match"), Some(Err(EditError::NoClip)));
        assert_eq!(st.source, before);
        assert_eq!(st.undo_depth(), 0);
    }

    /// A re-match of the same reel keeps its marks; a fresh load of the reel takes the clip's range again; `unload` and
    /// any other load clear the matched tick.
    #[test]
    fn striamatchframe_same_reel_marks_kept_and_matched_cleared() {
        let mut st = state();
        st.select(0, 1).unwrap();
        st.seek(15);
        assert_eq!(st.verb("match"), Some(Ok(())));
        assert_eq!(st.source_seek(7), Ok(()));
        assert_eq!(st.verb("src-in"), Some(Ok(())));
        st.seek(12);
        assert_eq!(st.verb("match"), Some(Ok(())));
        let m = st.source.clone().unwrap();
        assert_eq!((m.at, m.marks, m.matched), (2, (Some(7), Some(10)), Some(2)));
        assert_eq!(st.verb("unload"), Some(Ok(())));
        assert_eq!(st.source, None);
        assert_eq!(st.verb("match"), Some(Ok(())));
        assert_eq!(st.verb("source A"), Some(Ok(())));
        assert_eq!(st.source.as_ref().map(|m| m.matched), Some(None));
        assert_eq!(st.verb("source B"), Some(Ok(())));
        assert_eq!(st.verb("match"), Some(Ok(())));
        let m = st.source.clone().unwrap();
        assert_eq!((m.at, m.marks, m.matched), (2, (Some(7), Some(10)), Some(2))); // SR9837 (b): SR9201's row: "at the fold with sibling SR9180 striasourcemarksdoc, no marks yet reads the reel's kept marks on the document" (B kept 7..10)
        assert_eq!(st.verb("match B"), None, "an argument is not the word");
    }
}
// ---- STRIACLIPFIND (LEDGER SR9211): select the clips a reel text names and step the playhead through them (named tail block) ----
// View-only (no `commit`: no undo step, the document is not dirtied). [`Timeline::find_reel`] gives the matches in
// `(at, track, idx)` order; they are selected through the ONE selection road (`select_many`, i.e. `deselect` +
// `select_add`), then `select_add` makes the target the primary, and `seek` moves the playhead to its `at`. The target
// is the first match at or after the playhead (wrapping to the first). A REPEAT is stateless: when the matches are
// exactly the current set, the primary is one of them and the playhead stands at its `at`, the target is the match
// after the primary (wrapping). No match: nothing changes and (0, 0) is returned. STRIAFINDNEXT (SR9225): `back` walks the same matches backward (the fresh target the last at or before the playhead, the repeat the one before the primary, wrapping); the answer is (the target's 1-based ordinal, the count).

impl EditorState {
    /// STRIACLIPFIND: select every clip whose reel contains `text` and move to the next one; the match count (0: no
    /// change).
    pub fn find(&mut self, text: &str, back: bool) -> (usize, usize) {
        let hits = self.timeline.find_reel(text);
        if hits.is_empty() {
            return (0, 0);
        }
        let at = |st: &EditorState, (t, i): (usize, usize)| st.timeline.tracks[t].clips[i].at;
        let mut sorted = hits.clone();
        sorted.sort_unstable();
        let ph = self.playhead;
        let cur = self.selection.and_then(|p| hits.iter().position(|&h| h == p));
        let k = match cur {
            Some(k) if self.set == sorted && at(self, hits[k]) == ph => (k + if back { hits.len() - 1 } else { 1 }) % hits.len(),
            _ => if back { hits.iter().rposition(|&h| at(self, h) <= ph).unwrap_or(hits.len() - 1) } else { hits.iter().position(|&h| at(self, h) >= ph).unwrap_or(0) },
        };
        let target = hits[k];
        self.select_many(&hits, false);
        let _ = self.select_add(target.0, target.1);
        let to = at(self, target);
        self.seek(to);
        (k + 1, hits.len())
    }
}
// ---- STRIATRACKLOCK (LEDGER SR9200): `track-lock [<label>]` through the one commit (named tail block) ----
// The word rides THE verb dispatch both faces call. Bare, it toggles the lock of the SELECTED clip's track (the primary);
// with a channel word (`V`, `V2`, `A1` ...: the EDL's) it toggles that track. ONE `commit` (undo-able, it dirties the
// document, `edl::write` keeps it as `* UNA LOCK`); the selection stays. Refused `EditError::NoTrack`: nothing selected on
// a bare word, an unknown channel or no such track, a third word. Every edit that would change a locked track is refused
// in `commit` itself (`Timeline::lock_guard`, lib.rs tail).
impl EditorState {
    /// Toggle the lock of the selected clip's track (`None`) or of the track `label` names (one commit).
    pub fn track_lock(&mut self, label: Option<&str>) -> Result<(), EditError> {
        if let Some(r) = self.track_lock_many(label) { return r; } let track = match label { // STRIATRACKLOCKALL (SR9226): `all` / `none` / `others` (file tail)
            None => self.selection.ok_or(EditError::NoTrack)?.0,
            Some(w) => edl::track_of(&self.timeline, w).ok_or(EditError::NoTrack)?,
        };
        let on = !self.timeline.tracks.get(track).ok_or(EditError::NoTrack)?.locked;
        let tl = self.timeline.set_track_lock(track, on)?;
        self.commit(tl)?;
        Ok(())
    }
    /// The `track-lock` word of [`EditorState::verb`]; `None` for any other word.
    fn track_lock_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let mut w = v.split_ascii_whitespace();
        if w.next() != Some("track-lock") {
            return None;
        }
        Some(match (w.next(), w.next()) {
            (label, None) => self.track_lock(label),
            _ => Err(EditError::NoTrack),
        })
    }
}
// ---- STRIACLIPLABEL (LEDGER SR9203): the label words, the set through the one commit and the select by label (named tail block) ----
// `label <name|0..8|none>` gives every selected clip that label through `Timeline::set_label` as ONE commit (one undo
// step; nothing commits when each already has it); a bare `label` (the face's button) steps the primary's label to the
// next (`none` after the last) and gives it to the whole selection. `select-label <name|0..8|none>` selects every clip
// with that label through `select_many` (view-only: no commit, no undo step, the document stays clean). Refused by name:
// no selection `EditError::NoClip`; no clip with the label `EditError::NoClip` (the selection unchanged); a word that
// names no label, a bare `select-label` or a trailing word `EditError::Label`.
impl EditorState {
    /// STRIACLIPLABEL: every selected clip at label `label`, one commit; nothing commits when each already has it.
    pub fn set_label(&mut self, label: u8) -> Result<(), EditError> {
        if self.set.is_empty() {
            return Err(EditError::NoClip);
        }
        let picks = self.set.clone();
        let tl = self.timeline.set_label(&picks, label)?;
        if tl != self.timeline {
            self.commit(tl)?;
        }
        Ok(())
    }
    /// STRIACLIPLABEL: select every clip carrying `label` (no commit); none carries it -> `EditError::NoClip`.
    pub fn select_label(&mut self, label: u8) -> Result<(), EditError> {
        let mut picks = Vec::new();
        for (t, tr) in self.timeline.tracks.iter().enumerate() {
            for (i, c) in tr.clips.iter().enumerate() {
                if c.label == label {
                    picks.push((t, i));
                }
            }
        }
        if picks.is_empty() {
            return Err(EditError::NoClip);
        }
        self.select_many(&picks, false);
        Ok(())
    }
    /// STRIACLIPLABEL: the `label` / `select-label` words of [`EditorState::verb`]; `None` for every other word.
    fn label_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let mut w = v.split_ascii_whitespace();
        let word = w.next().filter(|&w| w == "label" || w == "select-label")?;
        Some(match (word, w.next().map(crate::clip_label), w.next()) {
            ("label", None, _) => match self.selected() {
                Some(c) => self.set_label((c.label + 1) % (crate::CLIP_LABELS.len() as u8 + 1)),
                None => Err(EditError::NoClip),
            },
            ("label", Some(Some(n)), None) => self.set_label(n),
            ("select-label", Some(Some(n)), None) => self.select_label(n),
            ("select-label", None, _) => self.select_primary_label(), // STRIACLIPLABELMORE (SR9227): bare = the primary's label (file tail)
            _ => Err(EditError::Label),
        })
    }
}

// ---- STRIAOPACITYEASEFACE (LEDGER SR9212): the bare `opacity-ease` cycle and the opacity key note (named tail block) ----
// A bare `opacity-ease` sets the point at the playhead to the leave after its own ([`crate::next_leave`]) through
// `set_opacity_ease` (the parent's one commit and refusals). `opacity_key_note` is the face's note after `opacity-key` /
// `opacity-ease`: `opacity key: <pct> % at <tick>`, plus ` <leave>` when the point there does not leave linear.
impl EditorState {
    /// STRIAOPACITYEASEFACE: the first selected clip covering the playhead, one with a point at the playhead first.
    fn opacity_key_clip(&self) -> Option<Clip> {
        let ph = self.playhead;
        let tl = &self.timeline;
        self.set.iter().filter_map(|&(t, i)| tl.tracks.get(t)?.clips.get(i).copied()).filter(|c| c.covers(ph)).min_by_key(|c| !c.opacity_keys.iter().any(|(k, _)| k == c.key_tick(ph)))
    }
    /// STRIAOPACITYEASEFACE: the point at the playhead leaving by the leave after its own, as ONE commit.
    pub fn cycle_opacity_ease(&mut self) -> Result<(), EditError> {
        let ph = self.playhead;
        let cur = self.opacity_key_clip().map_or(Some(crate::Ease::Linear), |c| c.opacity_keys.leave_of(c.key_tick(ph)));
        self.set_opacity_ease(crate::next_leave(cur))
    }
    /// STRIAOPACITYEASEFACE: the note naming the opacity point at the playhead with its leave (see the block comment).
    pub fn opacity_key_note(&self) -> alloc::string::String {
        let ph = self.playhead;
        let c = self.opacity_key_clip();
        let pct = c.map_or(crate::OPAQUE, |c| c.opacity_at(ph));
        let leave = c.map_or(Some(crate::Ease::Linear), |c| c.opacity_keys.leave_of(c.key_tick(ph)));
        if leave == Some(crate::Ease::Linear) {
            alloc::format!("opacity key: {pct} % at {ph}")
        } else {
            alloc::format!("opacity key: {pct} % at {ph} {}", crate::leave_name(leave))
        }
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
        let base = self.dup_unblack(&picks, &items, mode)?; // STRIACLIPDUPTOBLACKOVER (SR10112): a copy covering a picked clip whole takes its to-black too, outside the insert modes (file tail)
        let base = self.dup_unfade(base, &picks, &items, mode)?; // STRIACLIPDUPFROMBLACKBUTT (SR9959): a copy's tail on a picked clip's from-black head takes the fade where the copy's head stays open (file tail)
        let tl = self.dup_joins(base.paste_as(&items, mode)?, &picks, delta, re)?; // STRIACLIPDUPTOBLACKBUTT (SR9967): the walk starts from `base`, a picked clip's to-black edge taken off where its copy lands on it and the copy's tail stays open (file tail); STRIACLIPDUPMORE (SR9230): the joins between copied neighbours ride along (file tail)
        let tl = self.dup_faded(&base, tl, &picks, delta, re)?; // STRIACLIPDUPFROMBLACKINSIDE (SR10034): a from-black taken off before the walk must be laid again on the copy's head, else refused (file tail)
        let tl = self.dup_kept(&base, tl, &picks, delta, re)?; // STRIACLIPDUPTOBLACKINSERT (SR10025): a to-black taken off before the walk must be laid again on the copy's tail, else refused (file tail)
        let p_at = picks.iter().position(|&p| p == primary).map(|k| (items[k].0, items[k].2.at)); // STRIARESELECTMORE (SR9839): the primary's copy lands here (file tail)
        self.commit_landed(tl, &items.iter().map(|&(t, _, c)| (t, c.at)).collect::<Vec<_>>(), p_at, true)?; // STRIARESELECTMORE (SR9839): the one rebuild over the copies, deduped (file tail)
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
// ---- STRIASELECTFWD (LEDGER SR9216): view words that build a selection from the playhead or the track (named tail block) ----
// `select-fwd` selects every clip that starts at or after the playhead, `select-back` every clip that ends at or before
// it, each on the primary's track when a clip is selected, else on every track; `select-track` every clip on the
// primary's track (nothing selected: `EditError::NoClip`). The picks go to THE one set builder, `select_many(picks,
// false)` (as `select_all` does), so the primary is its first pick. A view word: no `commit`, no undo step, the timeline
// (and so the document's dirty reading) untouched. Nothing matching is refused by name (`EditError::Select`) before
// the selection is touched. A word with an extra argument is not one of these words (`None`).
// A locked or muted track (`Track::locked` / `Track::muted`) is skipped: its clips are no pick, so a primary there leaves no pick and the word is refused `EditError::Select` (STRIASELECTFWDLOCK SR10119); every select word skips it through `select_skips` (STRIASELECTMORELOCK SR10180).
impl EditorState {
    /// STRIASELECTFWD: `select-fwd` / `select-back` / `select-track`; `None` for any other word.
    pub fn select_fwd_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        Some(match self.select_picks(v)? {
            Ok(picks) if picks.is_empty() => Err(EditError::Select),
            Ok(picks) => {
                self.select_many(&picks, false);
                Ok(())
            }
            Err(e) => Err(e),
        })
    }
    /// STRIASELECTFWD: the `(track, clip index)` picks of a select word, in track then clip order (a locked or muted track skipped, `select_skips`).
    fn select_picks(&self, v: &str) -> Option<Result<Vec<(usize, usize)>, EditError>> {
        let ph = self.playhead; if let Some(r) = self.select_more_picks(v) { return Some(r); } // STRIASELECTMORE (SR9231): `select-invert` / `select-under` / `select-same` pick here too (file tail)
        let take: fn(&Clip, i64) -> bool = match v {
            "select-fwd" => |c: &Clip, ph: i64| c.at >= ph,
            "select-back" => |c: &Clip, ph: i64| c.end() <= ph,
            "select-track" => |_: &Clip, _: i64| true,
            _ => return None,
        };
        let only = self.selection.map(|(t, _)| t);
        if v == "select-track" && only.is_none() {
            return Some(Err(EditError::NoClip));
        }
        let mut picks = Vec::new();
        for (t, tr) in self.timeline.tracks.iter().enumerate() {
            if only.is_some_and(|o| o != t) {
                continue;
            }
            if Self::select_skips(tr) { // STRIASELECTFWDLOCK (SR10119): a locked or muted track gives no pick (NLE-SELECT-FWD-LOCK); the one skip fn, STRIASELECTMORELOCK SR10180
                continue;
            }
            for (i, c) in tr.clips.iter().enumerate() {
                if take(c, ph) {
                    picks.push((t, i));
                }
            }
        }
        Some(Ok(picks))
    }
}
// ---- STRIATOPTAIL (LEDGER SR9213): top / tail to the playhead through the trim ops (named tail block) ----
// `top` removes the part of each picked clip BEFORE the playhead, `tail` the part AFTER it; `top-ripple` / `tail-ripple`
// close the gap. The picks: the selected set's clips the playhead falls strictly inside (a selected clip not under it is
// skipped), or, with nothing selected, every such clip of every track. Each pick goes through ONE of the model's four trim
// ops (`Timeline::trim_in` / `trim_out` / `ripple_trim_in` / `ripple_trim_out`) at the source tick the playhead shows
// (`trim_target`: the source edge and tick that put the named TIMELINE edge there, either direction; STRIATOPTAILREVERSE SR10010), on one working value in DESCENDING (track, idx) order (a ripple shifts only clips after
// its pick; no op reorders clips), then ONE `commit`. No pick: `EditError::NoClip`; any op's refusal is returned whole and
// nothing is committed. The selection and the playhead stay.
impl EditorState {
    /// Trim every picked clip's `edge` to the playhead (`ripple`: through the ripple trims), ONE commit.
    pub fn top_tail(&mut self, edge: Edge, ripple: bool) -> Result<(), EditError> {
        let ph = self.playhead;
        let under = |tl: &Timeline, (t, i): (usize, usize)| tl.tracks.get(t).and_then(|tr| tr.clips.get(i)).is_some_and(|c| c.at < ph && ph < c.end());
        let mut picks: Vec<(usize, usize)> = if self.set.is_empty() {
            self.cut_tracks()?.into_iter().filter_map(|t| self.timeline.spanning(t, ph).map(|i| (t, i))).collect() // STRIANOSEL (SR1338): nothing selected, the target tracks (file tail `cut_tracks`)
        } else {
            self.set.clone()
        };
        picks.retain(|&p| under(&self.timeline, p));
        if picks.is_empty() {
            return Err(EditError::NoClip);
        }
        picks.sort_unstable();
        let mut tl = self.timeline.clone();
        for &(t, i) in picks.iter().rev() {
            let (e, k) = trim_target(&tl.tracks[t].clips[i], edge, ph); // STRIATOPTAILREVERSE (SR10010): the source edge and tick of the timeline edge, a reversed clip's swapped (file tail)
            tl = match (e, ripple) {
                (Edge::In, false) => tl.trim_in(t, i, k)?,
                (Edge::Out, false) => tl.trim_out(t, i, k)?,
                (Edge::In, true) => tl.ripple_trim_in(t, i, k)?,
                (Edge::Out, true) => tl.ripple_trim_out(t, i, k)?,
            };
        }
        self.commit(tl)?;
        Ok(())
    }
    /// The top / tail words of [`EditorState::verb`]; `None` for any other word.
    fn top_tail_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let (edge, ripple) = match v {
            "top" => (Edge::In, false),
            "tail" => (Edge::Out, false),
            "top-ripple" => (Edge::In, true),
            "tail-ripple" => (Edge::Out, true),
            _ => return None,
        };
        Some(self.top_tail(edge, ripple))
    }
}
// ---- STRIAENTRYUSAGE (LEDGER SR9210): one usage const per argument word of the verb dispatch (named tail block) ----
// Each word of [`EditorState::verb`] that takes an argument has ONE usage line here. The dispatch itself is unchanged (the
// kernel Player links it and sends fixed words); the host face's usage table (`stria::nle_face` `ENTRY_USAGE`) reads these
// consts for its entry hint and for the refusal of a bare, unparsed or refused argument. `<delta>` is signed ticks (the
// host face also reads a signed timecode there).

/// STRIAENTRYUSAGE (SR9210): `size`'s usage (bare `size` cycles the selected clip's reel; the words are [`crate::SizePolicy::ALL`]'s).
pub const SIZE_USAGE: &str = "size [<reel> letterbox|fill|stretch|adopt]";
/// STRIAENTRYUSAGE (SR9210): `kind`'s usage (bare `kind` steps the selected transition's kind).
pub const KIND_USAGE: &str = "kind [D|W<nnn>]";
/// STRIAENTRYUSAGE (SR9210): `ease`'s usage (bare `ease` steps; the words are [`crate::Ease::ALL`]'s).
pub const EASE_USAGE: &str = "ease [linear|in|out|inout]";
/// STRIAENTRYUSAGE (SR9210): `mark`'s usage (the words are [`MARK_WORDS`]).
pub const MARK_USAGE: &str = "mark in|out|clear";
/// STRIAENTRYUSAGE (SR9210): `rtrim`'s usage (the edge words are [`EDGE_WORDS`]).
pub const RTRIM_USAGE: &str = "rtrim in|out <delta>";
/// STRIAENTRYUSAGE (SR9210): `slip`'s usage.
pub const SLIP_USAGE: &str = "slip <delta>";
/// STRIAENTRYUSAGE (SR9210): `slide`'s usage.
pub const SLIDE_USAGE: &str = "slide <delta>";

#[cfg(test)]
mod striaentryusage_tests {
    use super::*;
    use alloc::string::String;
    use alloc::vec::Vec;

    /// Each usage starts with its word and spells the model's own word lists, joined by `|`.
    #[test]
    fn striaentryusage_usage_names_the_words() {
        let bar = |w: &[&str]| -> String { w.join("|") };
        let sizes: Vec<&str> = crate::SizePolicy::ALL.iter().map(|p| p.name()).collect();
        let eases: Vec<&str> = crate::Ease::ALL.iter().map(|e| e.name()).collect();
        assert!(SIZE_USAGE.contains(&bar(&sizes)), "{SIZE_USAGE}");
        assert!(EASE_USAGE.contains(&bar(&eases)), "{EASE_USAGE}");
        assert_eq!(MARK_USAGE, alloc::format!("mark {}", bar(&MARK_WORDS)));
        assert_eq!(RTRIM_USAGE, alloc::format!("rtrim {} <delta>", bar(&EDGE_WORDS)));
        for (w, u) in [("size", SIZE_USAGE), ("kind", KIND_USAGE), ("ease", EASE_USAGE), ("mark", MARK_USAGE), ("rtrim", RTRIM_USAGE), ("slip", SLIP_USAGE), ("slide", SLIDE_USAGE)] {
            assert!(u.starts_with(&alloc::format!("{w} ")), "{u}");
        }
    }
}
// ---- STRIAMATCHREVERSE (LEDGER SR9224): match back from the source playhead to the timeline (named tail block) ----
// NLE-MATCH-FRAME-REVERSE: the word `match-back` is the way back from `match`: it moves the TIMELINE playhead to where the
// loaded source frame is used. The stops are the clips of the loaded reel, on every track, whose source range holds the
// source playhead tick, each landing on the timeline tick that shows that tick ([`clip_tick_at`], the inverse of
// [`clip_src_tick`]); one stop per landing tick (the lowest track index wins), ordered by landing. The next stop is the
// first at or after the playhead, or after it when the selected clip is already the stop at the playhead (repeated
// presses cycle), wrapping to the first. The stop's clip is selected through `select`, the playhead moved through
// `seek`. Session state: no commit, no undo step, no dirty, the monitor untouched. Refused by name: nothing loaded
// (`EditError::NoSource`), no clip uses that frame (`EditError::NoClip`); a refusal changes nothing.

/// The first timeline tick clip `c` shows source tick `k` at: THE inverse of [`clip_src_tick`], its pair: `Clip::key_at`
/// kept inside the clip: `Clip::key_shown` (STRIAMATCHRATE SR10007, NLE-MATCH-BACK-ONE SR10126).
fn clip_tick_at(c: Clip, k: i64) -> i64 {
    c.key_shown(k) // NLE-MATCH-BACK-ONE (SR10126): THE shown rule `Clip::key_shown` (SR10024), not a second clamp (file tail)
}

impl EditorState {
    /// Select the next clip of the loaded reel that uses the source playhead tick and seek to the timeline tick that
    /// shows it (the rule in the block comment). Pushes nothing.
    pub fn match_back(&mut self) -> Result<(), EditError> {
        let m = self.source.as_ref().ok_or(EditError::NoSource)?;
        let (src, k) = (m.src, m.at);
        let mut stops: Vec<(i64, usize, usize)> = Vec::new();
        for (t, tr) in self.timeline.tracks.iter().enumerate() {
            for (i, c) in tr.clips.iter().enumerate() {
                if c.src == src && c.src_in <= k && k < c.src_out {
                    stops.push((clip_tick_at(*c, k), t, i));
                }
            }
        }
        stops.sort_unstable();
        stops.dedup_by_key(|s| s.0);
        let ph = self.playhead;
        let here = stops.iter().any(|&(l, t, i)| l == ph && self.selection == Some((t, i)));
        let &(l, t, i) = stops.iter().find(|s| if here { s.0 > ph } else { s.0 >= ph }).or(stops.first()).ok_or(EditError::NoClip)?;
        self.select(t, i)?;
        self.seek(l);
        Ok(())
    }
    /// The `match-back` word of [`EditorState::verb`] (no argument); `None` for any other word.
    fn match_back_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        (v.trim() == "match-back").then(|| self.match_back())
    }
}

#[cfg(test)]
mod striamatchreverse_tests {
    use super::*;
    use crate::{Kind, SourceId};

    /// A (50) and B (50); V1 and A1 each A 13..23 at 0, B 0..10 at 10, A 23..33 at 25 (a gap 20..25).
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

    /// `match` at 15 then `match-back` from 0 lands back on 15 with B on V1 selected; the timeline, monitor and undo
    /// stacks untouched; the pair `clip_tick_at` / `clip_src_tick` round-trips.
    #[test]
    fn striamatchreverse_round_trip() {
        let mut st = state();
        st.seek(15);
        assert_eq!(st.verb("match"), Some(Ok(())));
        let (tl0, mon) = (st.timeline.clone(), st.source.clone());
        st.seek(0);
        assert_eq!(st.verb("match-back"), Some(Ok(())));
        assert_eq!((st.playhead, st.selection, st.undo_depth(), st.redo_depth()), (15, Some((0, 1)), 0, 0));
        assert_eq!((st.timeline.clone(), st.source.clone()), (tl0, mon));
        let c = Clip::new(SourceId(1), 0, 10, 10);
        assert_eq!(clip_src_tick(c, clip_tick_at(c, 5)), 5);
    }

    /// Two uses of A 25 (V1 A 23..33 at 25 lands 27, V2 A 20..30 at 40 lands 45): from 30 the next is 45 on V2, a second
    /// press wraps to 27 on V1 (V1 wins over A1 at the same tick), a third goes on to 45.
    #[test]
    fn striamatchreverse_next_and_wrap() {
        let mut st = state();
        let v2 = st.timeline.add_track(Kind::Video);
        st.timeline.tracks[v2].clips = alloc::vec![Clip::new(SourceId(0), 20, 30, 40)];
        assert_eq!(st.verb("source A"), Some(Ok(())));
        assert_eq!(st.source_seek(25), Ok(()));
        st.seek(30);
        assert_eq!(st.verb("match-back"), Some(Ok(())));
        assert_eq!((st.playhead, st.selection), (45, Some((v2, 0))));
        assert_eq!(st.verb("match-back"), Some(Ok(())));
        assert_eq!((st.playhead, st.selection), (27, Some((0, 2))));
        assert_eq!(st.verb("match-back"), Some(Ok(())));
        assert_eq!((st.playhead, st.selection), (45, Some((v2, 0))));
        assert_eq!(st.undo_depth(), 0);
    }

    /// Nothing loaded is `NoSource`; a source tick no clip uses (B 20) is `NoClip`; both leave the playhead, selection and
    /// monitor as they were.
    #[test]
    fn striamatchreverse_refused_by_name() {
        let mut st = state();
        st.seek(7);
        assert_eq!(st.verb("match-back"), Some(Err(EditError::NoSource)));
        assert_eq!(st.verb("source B"), Some(Ok(())));
        assert_eq!(st.source_seek(20), Ok(()));
        st.select(0, 0).unwrap();
        let mon = st.source.clone();
        assert_eq!(st.verb("match-back"), Some(Err(EditError::NoClip)));
        assert_eq!((st.playhead, st.selection, st.source.clone(), st.undo_depth()), (7, Some((0, 0)), mon, 0));
    }

    /// The word takes no argument, and `match` is still its own word.
    #[test]
    fn striamatchreverse_word_shape() {
        let mut st = state();
        assert_eq!(st.verb("match-back B"), None);
        st.seek(15);
        assert_eq!(st.verb(" match-back "), Some(Err(EditError::NoSource)));
        assert_eq!(st.verb("match"), Some(Ok(())));
    }
}
// ---- STRIATRANSITIONALL (LEDGER SR9217): every selected cut's transition, on and off (named tail block) ----
// `transition-all [<kind>] [<ticks>]` rides THE verb dispatch both faces call: every cut between two butted selected
// clips of a VIDEO track gets `Timeline::add_transition` (the one op, which validates each cut), folded over one value
// and ONE commit; a cut already carrying a transition is skipped; the first cut the op refuses makes the whole word
// refuse with nothing changed (`transition_all_fold` names it: the host face's message row). Defaults: Dissolve
// ([`TRANSITION_ALL_KIND`]) for one second of the timebase. `transition-none` folds `Timeline::remove_transition` over
// every selected cut that carries one, ONE commit. Audio tracks' pairs are skipped (their crossfade follows the video
// transition by the pairing rule). Refused by name: no selection `EditError::NoClip`; no butted selected pair on a video
// track, a `C` / unknown kind, a tick count below 1 or not digits, an extra word `EditError::Transition`.

/// STRIATRANSITIONALL: the kind `transition-all` gives a cut when no kind is named (CMX `D`).
pub const TRANSITION_ALL_KIND: crate::TransitionKind = crate::TransitionKind::Dissolve;

impl EditorState {
    /// STRIATRANSITIONALL: the default length of `transition-all`: one second of the timebase, at least one tick.
    pub fn transition_all_dur(&self) -> i64 {
        let tb = self.timeline.tb;
        (tb.den / tb.num.max(1)).max(1) as i64
    }
    /// STRIATRANSITIONALL: every `(video track, cut tick)` between two butted selected clips, in set order.
    pub fn selected_cuts(&self) -> Vec<(usize, i64)> {
        let mut cuts = Vec::new();
        for &(t, i) in &self.set {
            let Some(tr) = self.timeline.tracks.get(t) else { continue };
            if tr.kind != crate::Kind::Video || !self.set.contains(&(t, i + 1)) {
                continue;
            }
            if let (Some(o), Some(n)) = (tr.clips.get(i), tr.clips.get(i + 1)) {
                if o.end() == n.at {
                    cuts.push((t, n.at));
                }
            }
        }
        cuts
    }
    /// STRIATRANSITIONALL: `add_transition(kind, dur)` folded over every selected cut without one; the first refused
    /// cut as `(track, at, why)`.
    pub fn transition_all_fold(&self, kind: crate::TransitionKind, dur: i64) -> Result<Timeline, (usize, i64, EditError)> {
        let mut tl = self.timeline.clone();
        for (t, at) in self.selected_cuts() {
            if tl.tracks[t].transitions.iter().any(|x| x.at == at) {
                continue;
            }
            tl = tl.add_transition(t, at, kind, dur).map_err(|e| (t, at, e))?;
        }
        Ok(tl)
    }
    /// STRIATRANSITIONALL: a transition of `kind` / `dur` on every selected cut without one, ONE commit.
    pub fn transition_all(&mut self, kind: crate::TransitionKind, dur: i64) -> Result<(), EditError> {
        if self.set.is_empty() {
            return Err(EditError::NoClip);
        }
        if self.selected_cuts().is_empty() {
            return Err(EditError::Transition);
        }
        let tl = self.transition_all_fold(kind, dur).map_err(|(_, _, e)| e)?;
        if tl != self.timeline {
            self.commit(tl)?; // STRIACOMMITRESULT (SR9825): the lock refusal returned
            self.transition = None;
        }
        Ok(())
    }
    /// STRIATRANSITIONALL: every transition on a selected cut removed, ONE commit.
    pub fn transition_none(&mut self) -> Result<(), EditError> {
        if self.set.is_empty() {
            return Err(EditError::NoClip);
        }
        let cuts = self.selected_cuts();
        if cuts.is_empty() {
            return Err(EditError::Transition);
        }
        let mut tl = self.timeline.clone();
        for (t, at) in cuts {
            if tl.tracks[t].transitions.iter().any(|x| x.at == at) {
                tl = tl.remove_transition(t, at)?;
            }
        }
        if tl != self.timeline {
            self.commit(tl)?; // STRIACOMMITRESULT (SR9825): the lock refusal returned
            self.transition = None;
        }
        Ok(())
    }
    /// STRIATRANSITIONALL: the `[<kind>] [<ticks>]` of a `transition-all` word (`None`: refused).
    pub fn transition_all_args(&self, v: &str) -> Option<(crate::TransitionKind, i64)> {
        let mut w = v.split_ascii_whitespace();
        if w.next() != Some("transition-all") {
            return None;
        }
        let ticks = |s: &str| s.bytes().all(|b| b.is_ascii_digit()).then(|| s.parse::<i64>().ok()).flatten().filter(|&n| n >= 1);
        let (mut kind, mut dur) = (TRANSITION_ALL_KIND, self.transition_all_dur());
        let mut next = w.next();
        if let Some(code) = next.filter(|s| !s.bytes().all(|b| b.is_ascii_digit())) {
            kind = edl::transition_kind(code).flatten()?;
            next = w.next();
        }
        if let Some(n) = next {
            dur = ticks(n)?;
        }
        w.next().is_none().then_some((kind, dur))
    }
    /// STRIATRANSITIONALL: the `transition-all` / `transition-none` words of [`EditorState::verb`]; `None` otherwise.
    fn transition_all_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let mut w = v.split_ascii_whitespace();
        match w.next() {
            Some("transition-all") => Some(match self.transition_all_args(v) {
                Some((kind, dur)) => self.transition_all(kind, dur),
                None => Err(EditError::Transition),
            }),
            Some("transition-none") => Some(match w.next() {
                None => self.transition_none(),
                Some(_) => Err(EditError::Transition),
            }),
            _ => None,
        }
    }
}
// ---- STRIATRACKLOCKALL (LEDGER SR9226): track-lock all / none / others (named tail block) ----
// The parent's `track_lock` takes three more labels (none of them a channel word): `all` locks every track, `none` unlocks
// every track, `others` locks every track but the selected clip's track and unlocks that one (the sync-lock before a ripple;
// nothing selected: `EditError::NoTrack`). Every changed flag goes through `Timeline::set_track_lock` and ONE `commit` (one
// undo step); when no flag changes there is NO commit (no undo step, nothing dirtied).
impl EditorState {
    /// The `all` / `none` / `others` labels of [`EditorState::track_lock`]; `None` for any other label.
    fn track_lock_many(&mut self, label: Option<&str>) -> Option<Result<(), EditError>> {
        let keep = match label? {
            "all" | "none" => None,
            "others" => match self.selection {
                Some((t, _)) => Some(t),
                None => return Some(Err(EditError::NoTrack)),
            },
            _ => return None,
        };
        let on = label != Some("none");
        let mut tl = self.timeline.clone();
        let mut changed = false;
        for t in 0..self.timeline.tracks.len() {
            let want = if keep == Some(t) { false } else { on };
            if self.timeline.tracks[t].locked != want {
                tl = match tl.set_track_lock(t, want) {
                    Ok(v) => v,
                    Err(e) => return Some(Err(e)),
                };
                changed = true;
            }
        }
        if !changed {
            return Some(Ok(()));
        }
        Some(self.commit(tl))
    }
}

// ---- STRIATARGETHEADER (LEDGER SR9215): the insert target rides `retrack` (named tail block) ----
// `retrack` (SR856) is THE remap road of a track add / remove and of their undo / redo (SR955's `map_step`); its one
// folded line moves `target` with the selection, so the insert words (and the header mark) stay on the same track, and
// a removed target track leaves no target.

#[cfg(test)]
mod striatargetheader_tests {
    use super::*;
    use crate::{Clip, Kind, Timeline};

    /// V1, A1; target A1; `track+ video` puts V2 at 1 so A1 is 2; undo / redo move it back and forth; `track- A` of the
    /// target clears it; none of it touches the target through the document.
    #[test]
    fn striatargetheader_retrack_moves_target() {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("NLEFXA", 40);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        tl.tracks[1].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        let mut st = EditorState::new(tl);
        assert_eq!(st.verb("target A1"), Some(Ok(())));
        assert_eq!(st.target, Some(1));
        assert_eq!(st.verb("track+ video"), Some(Ok(())));
        assert_eq!((st.target, st.target_label().as_deref()), (Some(2), Some("A1")), "A1 moved down a row");
        assert!(st.undo());
        assert_eq!(st.target, Some(1), "undo: back with its track");
        assert!(st.redo());
        assert_eq!(st.target, Some(2), "redo: down again");
        assert_eq!(st.verb("track- A"), Some(Ok(())));
        assert_eq!(st.target, None, "its track went: no target");
    }
}
// ---- STRIARAZORKEYS (LEDGER SR9223): `split-marks` cuts every track at the in and out marks in one commit (named tail block) ----
// `Timeline::split_marks` (THE `split_many` at each set mark on the running value) through the ONE `commit` (one undo
// step); then every clip lying wholly between the marks (the in mark, else 0; the out mark, else the end) is the set, so a
// `lift` or `delete` can follow. Refused by name: neither mark set (`NoMarks`), nothing to cut (`NoClip`), nothing changed.
impl EditorState {
    /// Cut every track at the export marks (`split-marks`) and select the clips between them.
    pub fn split_marks(&mut self) -> Result<(), EditError> {
        let tl = self.timeline.split_marks().map_err(|e| self.razor_locked_err(e, "split-marks"))?; // STRIARAZORALLLOCK (SR9820): nothing left but locked tracks refuses `Locked` (file tail)
        self.commit(tl)?; // STRIARAZORALLLOCK (SR9820): the guard's refusal was dropped here (NLE-COMMIT-RESULT-DROPPED class)
        let (lo, hi) = (self.timeline.marks.0.unwrap_or(0), self.timeline.marks.1.unwrap_or(i64::MAX));
        let mut picks: Vec<(usize, usize)> = Vec::new();
        for (k, tr) in self.timeline.tracks.iter().enumerate() {
            for (i, c) in tr.clips.iter().enumerate() {
                if lo <= c.at && c.end() <= hi {
                    picks.push((k, i));
                }
            }
        }
        self.select_many(&picks, false);
        Ok(())
    }
}
// ---- STRIACLIPSWAPMORE (LEDGER SR9220): the selection as one run (named tail block) ----
// The swap words move the whole selection when it is ONE run: every pick on one track, the indices consecutive.
impl EditorState {
    /// STRIACLIPSWAPMORE: `(first, last)` clip index (inclusive) of the selected run, or `None` (nothing selected, picks
    /// on two tracks, or a hole in the indices).
    fn selected_run(&self) -> Option<(usize, usize)> {
        let &(t, lo) = self.set.first()?;
        let one = self.set.iter().enumerate().all(|(k, &(tt, ii))| tt == t && ii == lo + k);
        one.then_some((lo, lo + self.set.len() - 1))
    }
}
// ---- STRIACLIPLABELMORE (LEDGER SR9227): the bare select-label and the label words' note (named tail block) ----
// A bare `select-label` selects every clip sharing the PRIMARY selected clip's label (no primary `EditError::NoClip`,
// an unlabelled primary `EditError::NoLabel`). `label_note` is THE line a successful label word reads as, for any face:
// `label: <name> on <n> clip(s)` / `select-label: <n> clip(s) of <name>` (the primary's label, the set's size).
impl EditorState {
    /// STRIACLIPLABELMORE: select every clip carrying the primary selected clip's label (no commit).
    fn select_primary_label(&mut self) -> Result<(), EditError> {
        match self.selected() {
            None => Err(EditError::NoClip),
            Some(c) if c.label == 0 => Err(EditError::NoLabel),
            Some(c) => self.select_label(c.label),
        }
    }
    /// STRIACLIPLABELMORE: what the `label` / `select-label` word `v` just did; `None` for any other word.
    pub fn label_note(&self, v: &str) -> Option<alloc::string::String> {
        let word = v.split_ascii_whitespace().next().filter(|&w| w == "label" || w == "select-label")?;
        let name = crate::clip_label_name(self.acting().map_or(0, |c| c.label)); // STRIANOSEL (SR1338): the clip a nothing-selected `label` acted on too
        let n = match (&self.acted, self.set.is_empty()) { (Some(Acted::Clip { mates, .. }), true) => 1 + mates.len(), _ => self.set.len() };
        let clips = if n == 1 { "clip" } else { "clips" };
        Some(if word == "label" { alloc::format!("label: {name} on {n} {clips}") } else { alloc::format!("select-label: {n} {clips} of {name}") })
    }
}
// ---- STRIASELECTMORE (LEDGER SR9231): select-invert / -under / -same and the select note (named tail block) ----
// Three more view words gather their picks for SR9216's one road (`select_fwd_verb`: nothing matching is
// `EditError::Select` before the selection is touched, else `select_many(picks, false)`, no commit): `select-invert` every
// clip in the parent's scope (the primary's track, else every track) not in the set; `select-under` every clip the
// playhead falls inside, on every track; `select-same` every clip, on every track, of the primary's reel (compared by
// reel NAME: `add_source` does not dedup reels; nothing selected is `EditError::NoClip`). `select_note` is THE message
// line for all six select words, read from the set after the word.
// A locked or muted track gives no pick (`select_skips`, STRIASELECTMORELOCK SR10180).
impl EditorState {
    /// STRIASELECTMORE: the picks of `select-invert` / `select-under` / `select-same`; `None` for any other word.
    fn select_more_picks(&self, v: &str) -> Option<Result<Vec<(usize, usize)>, EditError>> {
        let tl = &self.timeline; if let Some(r) = self.select_marks_picks(v) { return Some(r); } // STRIASELECTMARKS (SR9262): `select-marks [touch]` picks inside the in / out marks here too (file tail)
        let (ph, only) = (self.playhead, self.selection.map(|(t, _)| t));
        let reel: Option<&str> = self.selected().and_then(|c| tl.source(c.src)).map(|s| s.reel.as_str());
        match v {
            "select-invert" | "select-under" => {}
            "select-same" if reel.is_none() => return Some(Err(EditError::NoClip)),
            "select-same" => {}
            _ => return None,
        }
        let mut picks = Vec::new();
        for (t, tr) in tl.tracks.iter().enumerate() {
            if Self::select_skips(tr) { // STRIASELECTMORELOCK (SR10180): a locked or muted track gives no pick (NLE-SELECT-MORE-LOCK)
                continue;
            }
            for (i, c) in tr.clips.iter().enumerate() {
                let take = match v {
                    "select-invert" => only.map_or(true, |o| o == t) && !self.set.contains(&(t, i)),
                    "select-under" => c.covers(ph),
                    _ => tl.source(c.src).map(|s| s.reel.as_str()) == reel,
                };
                if take {
                    picks.push((t, i));
                }
            }
        }
        Some(Ok(picks))
    }
    /// STRIASELECTMORE: the message line after select word `v`: `<v>: <n> clip(s) on V1` when the set is on one track,
    /// else `<v>: <n> clips on <k> tracks`.
    pub fn select_note(&self, v: &str) -> alloc::string::String {
        let n = self.set.len();
        let mut tracks: Vec<usize> = self.set.iter().map(|&(t, _)| t).collect();
        tracks.dedup();
        let clips = if n == 1 { "clip" } else { "clips" };
        match tracks.as_slice() {
            [t] => alloc::format!("{v}: {n} {clips} on {}", self.timeline.track_label(*t)), // STRIATRACKLABEL (SR9248): the one track label (lib.rs tail)
            ts => alloc::format!("{v}: {n} {clips} on {} tracks", ts.len()),
        }
    }
}
// ---- STRIATOPTAILKEYS (LEDGER SR9232): extend-in / extend-out to the playhead through the trim ops (named tail block) ----
// The opposite edit of `top` / `tail`: `extend-in` moves each selected clip's in edge back TO the playhead when the playhead
// lies BEFORE the clip, `extend-out` its out edge on TO the playhead when it lies AFTER it, growing the clip into its source
// handle. The source edge and tick are `trim_target`'s (STRIATOPTAILREVERSE SR10010: linear, outside the clip they name the handle tick; a reversed clip's edge swapped), the ops are the
// model's own `Timeline::trim_in` / `trim_out` (a ripple trim keeps `at`, so it cannot put the in edge at the playhead), on
// one working value in DESCENDING (track, idx) order, then ONE `commit`. The picks are the selected set's clips the playhead
// lies outside of on that side (others skipped); none, or nothing selected, is `EditError::NoClip`. A refusal is the op's
// own named error (`Negative`: the source has no more at the head; `OutOfSource`: none past the tail; `Overlap`: a
// neighbour is in the way), returned whole with nothing committed. The selection and the playhead stay.
impl EditorState {
    /// Extend every selected clip's `edge` out to the playhead (when the playhead lies outside it on that side; `ripple`: through the ripple trims, which keep `at` and push the rest of the track), ONE commit.
    pub fn extend(&mut self, edge: Edge, ripple: bool) -> Result<(), EditError> {
        let ph = self.playhead;
        let outside = |tl: &Timeline, (t, i): (usize, usize)| {
            tl.tracks.get(t).and_then(|tr| tr.clips.get(i)).is_some_and(|c| match edge {
                Edge::In => ph < c.at,
                Edge::Out => ph > c.end(),
            })
        };
        let mut picks = self.set.clone();
        picks.retain(|&p| outside(&self.timeline, p));
        if picks.is_empty() {
            return Err(EditError::NoClip);
        }
        picks.sort_unstable();
        let mut tl = self.timeline.clone();
        for &(t, i) in picks.iter().rev() {
            let (e, k) = trim_target(&tl.tracks[t].clips[i], edge, ph); // STRIATOPTAILREVERSE (SR10010): the source edge and tick of the timeline edge, a reversed clip's swapped (file tail)
            tl = match e {
                Edge::In => if ripple { tl.ripple_trim_in(t, i, k)? } else { tl.trim_in(t, i, k)? },
                Edge::Out => if ripple { tl.ripple_trim_out(t, i, k)? } else { tl.trim_out(t, i, k)? },
            };
        }
        self.commit(tl)?; // STRIACOMMITRESULT (SR9825): the lock refusal returned
        Ok(())
    }
    /// The extend words of [`EditorState::verb`]; `None` for any other word.
    fn extend_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let (edge, ripple) = match v {
            "extend-in" => (Edge::In, false),
            "extend-out" => (Edge::Out, false),
            "extend-in-ripple" => (Edge::In, true),
            "extend-out-ripple" => (Edge::Out, true),
            _ => return None,
        };
        Some(self.extend(edge, ripple))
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
        for (ko, _, x, a) in self.set_joins(picks) { // STRIACOPYPASTETRANS (SR10147): the join rule read through the one reader `set_joins` (same picks order, same put order) (file tail)
            let t = picks[ko].0;
            if let Some(x) = x {
                tl = tl.put_transition(dup_lane(t, re), Transition { at: x.at + delta, ..x })?;
            }
            if let Some(a) = a {
                tl = tl.add_audio_xfade(dup_lane(t, re), a.at + delta, a.dur, a.curve)?;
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
// ---- STRIACLIPNAME (LEDGER SR9221): the selected clip's name from the editor through the one commit (named tail block) ----
// `clip-name <text>` (bare `clip-name` clears) rides THE verb dispatch both faces call: every selected clip named (STRIACLIPNAMESET SR9251)
// through `Timeline::set_name` as ONE commit (one undo step; `edl::write` keeps it as `* UNA NAME`). Refused by name: no
// selection `EditError::NoClip`; a name past `crate::CLIP_NAME_MAX` bytes or with a control character `EditError::Name`.
impl EditorState {
    /// STRIACLIPNAME: every selected clip named `name` (STRIACLIPNAMESET SR9251), one commit; nothing commits when each already has it.
    pub fn set_name(&mut self, name: crate::ClipName) -> Result<(), EditError> {
        self.selection.ok_or(EditError::NoClip)?;
        let tl = self.name_set(name)?; // STRIACLIPNAMESET (SR9251): every clip of the set (file tail)
        if tl != self.timeline {
            self.commit(tl)?; // STRIACOMMITRESULT (SR9825): the lock refusal returned
        }
        Ok(())
    }
    /// STRIACLIPNAME: the `clip-name` word of [`EditorState::verb`]; `None` when `v` is not one.
    fn clip_name_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let rest = v.strip_prefix("clip-name")?;
        if !(rest.is_empty() || rest.starts_with(|c: char| c.is_ascii_whitespace())) {
            return None;
        }
        Some(match crate::ClipName::new(rest.trim()) {
            Some(n) => self.set_name(n),
            None => Err(EditError::Name),
        })
    }
}

// ---- STRIAENTRYUSAGEKERNEL (LEDGER SR9238): the dispatch's one usage lookup (named tail block) ----
// THE word -> usage map of [`EditorState::verb`]'s argument words (SR9210's consts): the host face's usage table
// (`stria::nle_face` `entry_usage`) falls back to it, so a core word's row lives here only. The kernel Player's keys send
// bare words (`f` a bare `size`), so no argument refusal reaches its `[nle] edit` line at this cut: owed
// NLE-ENTRY-USAGE-KERNEL-LINE.

/// STRIAENTRYUSAGEKERNEL (SR9238): the usage line of the dispatch word `word` (a first word, already split), `None` for a
/// word that takes no argument or is not the dispatch's.
pub fn usage_of(word: &str) -> Option<&'static str> {
    match word {
        "size" => Some(SIZE_USAGE),
        "kind" => Some(KIND_USAGE),
        "ease" => Some(EASE_USAGE),
        "mark" => Some(MARK_USAGE),
        "rtrim" => Some(RTRIM_USAGE),
        "slip" => Some(SLIP_USAGE),
        "slide" => Some(SLIDE_USAGE),
        "nudge" => Some(NUDGE_USAGE), // STRIATCENTRYNUDGE (SR9902): `nudge`'s row (file tail)
        _ => None,
    }
}

#[cfg(test)]
mod striaentryusagekernel_tests {
    use super::*;

    /// Each argument word reads its const; any other word has no row; every row starts with its word.
    #[test]
    fn striaentryusagekernel_usage_of_reads_the_consts() {
        for (w, u) in [("size", SIZE_USAGE), ("kind", KIND_USAGE), ("ease", EASE_USAGE), ("mark", MARK_USAGE), ("rtrim", RTRIM_USAGE), ("slip", SLIP_USAGE), ("slide", SLIDE_USAGE)] {
            assert_eq!(usage_of(w), Some(u), "{w}");
            assert!(u.starts_with(&alloc::format!("{w} ")), "{u}");
        }
        for w in ["split", "size+", "goto", "in", ""] {
            assert_eq!(usage_of(w), None, "{w}");
        }
    }
}
// ---- STRIAFADEBOTH (LEDGER SR9233): both fades of the selection in one word (named tail block) ----
// `fade-both <frames|tc>` sets BOTH fades of every clip of NLE2c's `set` to the same length through SR906's
// [`EditorState::fades_set`] (ONE commit, refused whole by `Timeline::set_fades`'s `EditError::Fade`); `fade-both 0` and
// the bare `fade-both` clear both (the shape of bare `gain` = unity). Bare `fade-in` / `fade-out` keep their meaning.
impl EditorState {
    /// The `fade-both` arm of `gain_word`: `None` for any other word.
    fn fade_both(&mut self, word: &str, arg: Option<&str>) -> Option<Result<(), EditError>> { // STRIATCENTRYFADE (SR9904): reads the timeline's own base
        if word != "fade-both" {
            return None;
        }
        let n = match arg {
            None => 0,
            Some(a) => match ticks_of(a, &self.timeline) { // STRIATCENTRYFADE (SR9904): through `edl::tc_entry`
                Some(n) => n,
                None => return Some(Err(EditError::Fade)),
            },
        };
        Some(self.fades_set(|_| Some((n, n))))
    }
}

#[cfg(test)]
mod striafadeboth_tests {
    use super::*;
    use crate::Kind;

    /// V1: A 0..10 at 0, B 0..10 at 10; A1: A 0..20 at 0. The set: V1's B (primary, 10 ticks at 10) and A1's clip (20 at 0).
    fn state() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 10, 10)];
        tl.tracks[1].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        let mut st = EditorState::new(tl);
        st.select(1, 0).unwrap();
        st.select_add(0, 1).unwrap();
        st
    }
    fn fades(st: &EditorState) -> [(i64, i64); 3] {
        let f = |t: usize, i: usize| (st.timeline.tracks[t].clips[i].fade_in, st.timeline.tracks[t].clips[i].fade_out);
        [f(0, 0), f(0, 1), f(1, 0)]
    }

    #[test]
    fn striafadeboth_sets_both_fades_of_the_set_one_commit() {
        let mut st = state();
        let tl0 = st.timeline.clone();
        assert_eq!(st.verb("fade-both 3"), Some(Ok(())));
        assert_eq!(fades(&st), [(0, 0), (3, 3), (3, 3)], "both fades of both selected clips; the unselected clip stays");
        assert_eq!(st.undo_depth(), 1, "ONE commit for the whole set");
        assert_eq!(st.verb("fade-both 3"), Some(Ok(())));
        assert_eq!(st.undo_depth(), 1, "the same fades commit nothing");
        assert_eq!(edl::parse(&edl::write(&st.timeline, "T").unwrap(), 25).unwrap(), st.timeline, "the EDL carries every fade");
        assert_eq!(st.verb("fade-both 00:00:00:02"), Some(Ok(())));
        assert_eq!(fades(&st), [(0, 0), (2, 2), (2, 2)], "a timecode length");
        assert_eq!(st.undo_depth(), 2);
        assert!(st.undo() && st.undo());
        assert_eq!(st.timeline, tl0, "one undo per word");
    }

    #[test]
    fn striafadeboth_refused_whole_and_bare_clears() {
        let mut st = state();
        let tl0 = st.timeline.clone();
        assert_eq!(st.verb("fade-both 6"), Some(Err(EditError::Fade)), "6 + 6 > B's 10 ticks (not A1's 20)");
        assert_eq!((&st.timeline, st.undo_depth()), (&tl0, 0), "nothing of the set changed");
        for w in ["fade-both soon", "fade-both -1", "fade-both 1 2"] {
            assert_eq!(st.verb(w), Some(Err(EditError::Fade)), "{w}");
        }
        assert_eq!(st.undo_depth(), 0);
        assert_eq!(st.verb("fade-both 4"), Some(Ok(())));
        assert_eq!(st.verb("fade-both"), Some(Ok(())));
        assert_eq!(fades(&st), [(0, 0), (0, 0), (0, 0)], "bare clears both");
        assert_eq!(st.undo_depth(), 2);
        st.seek(15);
        assert_eq!(st.verb("fade-in"), Some(Ok(())));
        assert_eq!(fades(&st), [(0, 0), (5, 0), (15, 0)], "bare fade-in is still playhead-relative");
        st.deselect();
        assert_eq!(st.verb("fade-both 2"), Some(Ok(())), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); assert!(st.undo());
        assert_eq!(st.verb("fade-both"), Some(Ok(())), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); assert!(st.undo());
    }
}

// ---- STRIATRANSITIONALLMORE (LEDGER SR9236): the transition-all / transition-none count note (named tail block) ----
// The selection survives the commit (`settle` keeps `set` when the clip count is unchanged), so the selected cuts that
// carry a transition, counted before and after the word, give how many gained or lost one. The text is written here so
// the kernel Player can show it too (owed NLE-TRANSITION-ALL-KERNEL).

impl EditorState {
    /// STRIATRANSITIONALLMORE: how many selected cuts ([`EditorState::selected_cuts`]) carry a transition.
    pub fn selected_transitions(&self) -> usize {
        self.selected_cuts().iter().filter(|&&(t, at)| self.timeline.tracks[t].transitions.iter().any(|x| x.at == at)).count()
    }
    /// STRIATRANSITIONALLMORE: the success note of `word` given the [`EditorState::selected_transitions`] count before it:
    /// `transition-all: <n> cut(s) gained a transition` / `transition-none: <n> cut(s) lost a transition`.
    pub fn transition_all_note(&self, word: &str, before: usize) -> alloc::string::String {
        let n = self.selected_transitions().abs_diff(before);
        let cuts = if n == 1 { "cut" } else { "cuts" };
        if word == "transition-none" {
            alloc::format!("transition-none: {n} {cuts} lost a transition")
        } else {
            alloc::format!("transition-all: {n} {cuts} gained a transition")
        }
    }
}
// ---- STRIASNAPSHOT (LEDGER SR9239): named versions of the timeline inside one session (named tail block) ----
// `snapshot <name>` keeps the current timeline under a name: a view word, no commit (undo, redo and the timeline unchanged);
// a second snapshot of one name replaces it and becomes the newest; a full store drops the oldest. `snapshot-restore <name>`
// puts a kept timeline back through the ONE `commit` (one undo step; none when it equals the current timeline); an unknown or
// empty name is refused by name (`EditError::Snapshot`). `snapshots` changes nothing (the face lists the names on its note).
// The store lives on the editor state, so both faces share it; the host face's save writes it after the document (STRIASNAPSHOTEDL, file tail).

/// STRIASNAPSHOT: the most named versions kept; the oldest is dropped past it.
pub const SNAPSHOT_MAX: usize = 16;

impl EditorState {
    /// STRIASNAPSHOT: keep the current timeline under `name` (trimmed; empty refused). No commit.
    pub fn snapshot(&mut self, name: &str) -> Result<(), EditError> {
        let name = name.trim(); if name.contains([':', ',']) { return Err(EditError::SnapshotName); } // STRIASNAPSHOTFACE (SR9258): a name the witness cannot carry is refused by name
        if name.is_empty() {
            return Err(EditError::Snapshot);
        }
        self.snapshots.retain(|(n, _)| n != name);
        if self.snapshots.len() >= SNAPSHOT_MAX {
            self.snapshots.remove(0);
        }
        self.snapshots.push((alloc::string::String::from(name), self.timeline.clone()));
        Ok(())
    }
    /// STRIASNAPSHOT: put the timeline kept under `name` back as ONE commit (none when it equals the current one).
    pub fn snapshot_restore(&mut self, name: &str) -> Result<(), EditError> {
        let name = name.trim();
        let tl = self.snapshots.iter().find(|(n, _)| n == name).map(|(_, t)| t.clone()).ok_or(EditError::Snapshot)?;
        if tl != self.timeline {
            self.commit(tl)?; // STRIACOMMITRESULT (SR9825): the lock refusal returned
        }
        Ok(())
    }
    /// STRIASNAPSHOT: the kept names, oldest first.
    pub fn snapshot_names(&self) -> Vec<&str> {
        self.snapshots.iter().map(|(n, _)| n.as_str()).collect()
    }
    /// STRIASNAPSHOT: the three words; `None` for any other word.
    fn snapshot_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let word = v.split_ascii_whitespace().next()?;
        let rest = v.trim_start()[word.len()..].trim();
        match word {
            "snapshot" => Some(if rest.is_empty() { self.snapshot_pick() } else { self.snapshot(rest) }), // STRIASNAPSHOTPICK (SR9273): a bare `snapshot` keeps under the next `snap-N` (file tail)
            "snapshot-restore" => Some(if rest.is_empty() { self.snapshot_restore_newest() } else { self.snapshot_restore(rest) }), // STRIASNAPSHOTPICK (SR9273): a bare `snapshot-restore` puts back the newest (file tail)
            "snapshot-drop" => Some(self.snapshot_drop(rest)), // STRIASNAPSHOTFACE (SR9258): drop one kept version (file tail)
            "snapshots" if rest.is_empty() => Some(Ok(())),
            _ => None,
        }
    }
}

// ---- STRIAEXTENDRIPPLE (LEDGER SR9249): extend-in-ripple / extend-out-ripple through the ripple trims (named tail block) ----
// The parent's `EditorState::extend` takes `ripple`: the same picks and the same descending loop go through
// `Timeline::ripple_trim_in` / `ripple_trim_out`, which keep the clip's `at` and shift every later clip, transition and audio
// crossfade of its track by the length change, so a growing clip meets no neighbour. `extend-out-ripple` (playhead after the
// clip) puts the out edge ON the playhead and pushes what follows on by `playhead - end`. `extend-in-ripple` (playhead
// before the clip) grows the head by `at - playhead` frames of handle with `at` kept, pushing the clip's tail and what
// follows on by the same amount (the inverse of `top-ripple`; a form that pulls what precedes is owed, NLE-EXTEND-PULL).
// Descending (track, idx) stays valid: a ripple moves only clips after its pick. Refusals are `validate`'s by name
// (`Negative`, `OutOfSource`, `Handle` / `Transition`), returned whole with nothing committed.
// ---- STRIACLIPNAMESET (LEDGER SR9251): the name over the whole selection set (named tail block) ----
// `clip-name` names every clip of the set: SR9221's `Timeline::set_name` per clip on ONE working value, so
// `EditorState::set_name` commits it as one undo step (nothing when unchanged) and any refusal refuses the whole set.
impl EditorState {
    /// STRIACLIPNAMESET: the timeline with every clip of the set named `name`.
    fn name_set(&self, name: crate::ClipName) -> Result<Timeline, EditError> {
        self.set.iter().try_fold(self.timeline.clone(), |tl, &(t, i)| tl.set_name(t, i, name))
    }
}
// ---- STRIACLIPOFFKERNEL (LEDGER SR9245): the timeline's edit count (named tail block) ----
// `settle` ends every change on the one undo road (`commit`, `undo`, `redo`) and counts it; seek, select, zoom, view-only
// words and refused edits leave the count. A face keys a derived view (the playing view) on it instead of comparing
// timelines. A direct write to the pub `timeline` bypasses the count: edit through the road or such a view is stale.
impl EditorState {
    /// STRIACLIPOFFKERNEL: how many changes the undo road has settled (wrapping).
    pub fn edits(&self) -> u64 {
        self.edits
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
                let butted = dup_head_butted(&tl, dup_lane(t, re), head, &[]); // STRIACLIPDUPFROMBLACKBUTT (SR9959): the one open-head test, shared with `dup_unfade` (file tail)
                if !butted {
                    tl = tl.put_transition(dup_lane(t, re), Transition { at: head, ..*x })?;
                }
            }
            if let Some(x) = tr.transitions.iter().find(|x| x.to_black && x.at == c.end()) {
                let butted = dup_tail_butted(&tl, dup_lane(t, re), tail, &[]); // STRIACLIPDUPTOBLACKBUTT (SR9967): the one open-tail test, shared with `dup_unblack` (file tail)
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
// ---- STRIASNAPSHOTFACE (LEDGER SR9258): drop one kept version (named tail block) ----
// `snapshot-drop <name>` removes one kept version from the store: no commit (the timeline, undo and redo unchanged, the
// document not dirtied); an unknown or empty name is refused by the parent's `EditError::Snapshot`.

impl EditorState {
    /// STRIASNAPSHOTFACE: remove the version kept under `name` (trimmed). No commit.
    pub fn snapshot_drop(&mut self, name: &str) -> Result<(), EditError> {
        let name = name.trim();
        let i = self.snapshots.iter().position(|(n, _)| n == name).ok_or(EditError::Snapshot)?;
        self.snapshots.remove(i);
        Ok(())
    }
}
// ---- STRIATRIMMARKS (LEDGER SR9256): `trim-marks` through the one commit (named tail block) ----
// The selected clips (none selected: every clip the marks cut through) trimmed to the export marks by
// `Timeline::trim_to_marks`, ONE commit (one undo step); the selection stays (a shrinking trim keeps clip order).
impl EditorState {
    /// Trim the selection (or every clip) to the export marks; refused whole by the op's named error.
    pub fn trim_to_marks(&mut self) -> Result<(), EditError> {
        let tl = self.timeline.trim_to_marks(&self.set)?;
        self.commit(tl)?; // STRIACOMMITRESULT (SR9825): the lock refusal returned
        Ok(())
    }
}
// ---- STRIASELECTMARKS (LEDGER SR9262): select-marks picks the clips inside the in / out marks (named tail block) ----
// `select-marks` gathers every clip lying wholly inside the export marks (`Timeline::marks`, SR723), `select-marks touch`
// every clip that overlaps the marked span at all, on every track, for SR9216's one road (`select_fwd_verb`: nothing
// matching is `EditError::Select` before the selection is touched, else `select_many(picks, false)`, no commit). One
// mark alone bounds one side (the in mark to the end, or the start to the out mark); no mark set is
// `EditError::NoMarks`. Any other argument is not this word (`None`).
// A locked or muted track gives no pick (`select_skips`, STRIASELECTMORELOCK SR10180).
impl EditorState {
    /// STRIASELECTMARKS: the picks of `select-marks` / `select-marks touch`; `None` for any other word.
    fn select_marks_picks(&self, v: &str) -> Option<Result<Vec<(usize, usize)>, EditError>> {
        if let Some(r) = self.select_marks_track_picks(v) { return Some(r); } let mut w = v.split_ascii_whitespace(); // STRIASELECTMARKSMORE (SR9276): `select-marks track [touch]` scopes this pick to the primary's track (file tail)
        if w.next() != Some("select-marks") {
            return None;
        }
        let touch = match (w.next(), w.next()) {
            (None, _) => false,
            (Some("touch"), None) => true,
            _ => return None,
        };
        let (lo, hi) = match self.timeline.marks {
            (None, None) => return Some(Err(EditError::NoMarks(crate::Unmarked::Both))),
            (a, b) => (a.unwrap_or(0), b.unwrap_or(i64::MAX)),
        };
        let mut picks = Vec::new();
        for (t, tr) in self.timeline.tracks.iter().enumerate() {
            if Self::select_skips(tr) { // STRIASELECTMORELOCK (SR10180): a locked or muted track gives no pick (NLE-SELECT-MORE-LOCK)
                continue;
            }
            for (i, c) in tr.clips.iter().enumerate() {
                let take = if touch { c.end() > lo && c.at < hi } else { c.at >= lo && c.end() <= hi };
                if take {
                    picks.push((t, i));
                }
            }
        }
        Some(Ok(picks))
    }
}
// ---- STRIAREVERSEORDER (LEDGER SR9260): the selected run reverses its order through the one commit (named tail block) ----
// `reverse-order` mirrors the selected run inside its span (`Timeline::reverse_run`), ONE `commit`; the set keeps its
// indices and the primary follows its clip. Refused by name: nothing selected `EditError::NoClip`; fewer than two clips,
// a set that is not one run on one track, a pinned edge or a mirrored cut without its handle `EditError::Swap`; an implied audio fade on a track it does not move `EditError::SwapFade`, a locked track `EditError::Locked` (STRIACLIPREVERSEAUDIOPAIR SR9885). `reverse-order sync` reverses the mirroring tracks too (`Timeline::reverse_run_sync`, STRIACLIPREVERSESYNC SR9898).
impl EditorState {
    /// STRIAREVERSEORDER: the selected run (at least two clips, one track, consecutive) reverses its order.
    pub fn reverse_order_selected(&mut self) -> Result<(), EditError> { self.reverse_order_selected_by(false) } fn reverse_order_selected_by(&mut self, sync: bool) -> Result<(), EditError> { // STRIACLIPREVERSESYNC (SR9898): the body takes `sync` (the `reverse-order sync` word, file tail)
        let (t, i) = self.selection.ok_or(EditError::NoClip)?;
        let (lo, hi) = self.selected_run().ok_or(EditError::Swap)?;
        let tl = self.reverse_run_picked(sync, t, lo, hi + 1)?; // STRIACLIPREVERSESYNC (SR9898): `reverse_run`, or `reverse_run_sync` for the sync word (file tail)
        self.timeline.swap_keeps_fades(&tl)?; // STRIACLIPREVERSEAUDIOPAIR (SR9885): an implied audio fade on a track the word does not move is refused `SwapFade`, before the commit (lib.rs STRIACLIPSWAPAUDIOPAIR tail)
        self.commit(tl)?; // STRIACOMMITRESULT (SR9825): the lock refusal returned
        self.selection = Some((t, if (lo..=hi).contains(&i) { lo + hi - i } else { i }));
        Ok(())
    }
    /// The reverse word of [`EditorState::verb`]; `None` for any other word.
    fn reverse_order_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        (v == "reverse-order").then(|| self.reverse_order_selected()).or_else(|| (v == "reverse-order sync").then(|| self.reverse_order_selected_by(true))) // STRIACLIPREVERSESYNC (SR9898): the sync form
    }
}
// ---- STRIASPLITEVERY (LEDGER SR9259): the split-every word (named tail block) ----
// `split-every <ticks|HH:MM:SS:FF>` rides THE verb dispatch both faces call (and stria-view's `split-every:<ticks>`):
// every selected clip is cut into pieces of that length by `Timeline::split_every` and ONE `commit` (undo restores the
// whole pre-word timeline); the pieces are selected afterwards, the primary on its clip's head piece. Nothing to cut
// (every clip no longer than the length) commits nothing. Refused by name with nothing changed: no selection
// `EditError::NoClip`; a missing / bad / extra argument, a length under 1, a timecode on a non-integer time base or
// more than `SPLIT_EVERY_MAX` pieces `EditError::SplitEvery`; a cut inside a transition the model's `EditError::Handle`.
impl EditorState {
    /// STRIASPLITEVERY: cut every selected clip into `len`-tick pieces (ONE commit); the pieces become the selection.
    pub fn split_every(&mut self, len: i64) -> Result<(), EditError> {
        self.selection.ok_or(EditError::NoClip)?;
        let tl = self.timeline.split_every(&self.set, len)?;
        self.commit_pieces(tl)
    }
    /// STRIASPLITEVERY: the `split-every` word of [`EditorState::verb`]; `None` for any other word.
    fn split_every_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let mut w = v.split_ascii_whitespace();
        if w.next() != Some("split-every") {
            return None;
        }
        let len = match (w.next(), w.next()) {
            (Some(a), None) => a.parse::<i64>().ok().or_else(|| edl::parse_tc(a, self.timeline.fps()?, 0).ok()),
            _ => None,
        };
        Some(match len {
            Some(len) => self.split_every(len),
            None => Err(EditError::SplitEvery),
        })
    }
}
// ---- STRIAEXTRACTMARKS (LEDGER SR9263): `lift-marks` / `extract-marks` over the export marks through the one commit (named tail block) ----
// `lift-marks` removes the material between the in and out marks on every track and leaves the gap
// (`Timeline::lift_range`); `extract-marks` also closes it on every track (`Timeline::extract_range`), keeps the in mark
// and clears the out mark (it no longer bounds anything). Each is ONE commit, then the selection clears (the cuts moved
// the clip indices, `lift_selected`'s rule). Refused by name with nothing changed: a mark unset `EditError::NoMarks`,
// nothing between them `EditError::Range`, a cut that eats a transition's room `Handle`, a decorated edge `Transition`.
impl EditorState {
    /// STRIAEXTRACTMARKS: lift the marked range on every track (ONE commit).
    pub fn lift_marks(&mut self) -> Result<(), EditError> {
        self.marks_edit(false)
    }
    /// STRIAEXTRACTMARKS: extract the marked range on every track, closing the gap (ONE commit).
    pub fn extract_marks(&mut self) -> Result<(), EditError> {
        self.marks_edit(true)
    }
    /// The one body of the two range words.
    fn marks_edit(&mut self, close: bool) -> Result<(), EditError> {
        let (Some(a), Some(b)) = self.timeline.marks else { return Err(EditError::no_marks(self.timeline.marks)) };
        if close && !self.marks_locked("extract-marks").is_empty() { return Err(EditError::Locked); } // STRIAEXTRACTMARKSLOCKS (SR9827): an extract that would change a locked track is refused whole (file tail)
        let tl = if close { self.timeline.extract_range(a, b)?.set_marks((Some(a), None))? } else { self.timeline.lift_range(a, b).map_err(|e| self.marks_locked_err(e))? }; // STRIAEXTRACTMARKSLOCKS (SR9827): a lift that skipped only locked tracks is `Locked` (file tail)
        self.commit(tl)?; // STRIACOMMITRESULT (SR9825): the lock refusal returned
        self.deselect();
        Ok(())
    }
    /// STRIAEXTRACTMARKS: the `lift-marks` / `extract-marks` words of [`EditorState::verb`]; `None` for any other word.
    fn marks_edit_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        match v {
            "lift-marks" => Some(self.lift_marks()),
            "extract-marks" => Some(self.extract_marks()),
            _ => None,
        }
    }
}
// ---- STRIACLIPHEAL (LEDGER SR9261): the heal word over the selection through the one commit (named tail block) ----
// `heal` rides THE verb dispatch both faces call: over the selection from last to first, every pick whose left neighbour
// on its track is also selected heals into it through `Timeline::heal` on the running value (a selected chain heals whole),
// ONE commit (one undo step). The set and the primary are re-found by each pick's old `at`, so the healed clips stay
// selected. Refused by name with nothing changed: no selection `EditError::NoClip`; no selected neighbouring pair, or any
// pair not a through edit or whose cut carries a transition, `EditError::Heal`.
impl EditorState {
    /// STRIACLIPHEAL: every selected neighbouring pair healed (the inverse of split), one commit.
    pub fn heal_selected(&mut self) -> Result<(), EditError> {
        let Some(primary) = self.selection else { return self.heal_all(); }; // STRIACLIPHEALMORE (SR9281): nothing selected heals every through edit (file tail)
        let picks = self.set.clone();
        let mut tl = self.timeline.clone();
        let mut healed = false;
        for &(t, i) in picks.iter().rev() {
            if i > 0 && picks.contains(&(t, i - 1)) {
                tl = tl.heal(t, i - 1)?;
                healed = true;
            }
        }
        if !healed {
            return Err(EditError::Heal);
        }
        let at = |st: &EditorState, (t, i): (usize, usize)| st.timeline.tracks[t].clips[i].at;
        let landed: Vec<(usize, i64)> = picks.iter().map(|&p| (p.0, at(self, p))).collect();
        self.commit_landed(tl, &landed, Some((primary.0, at(self, primary))), true)?; // STRIARESELECTMORE (SR9839): the one rebuild by each pick's old `at`, deduped (file tail)
        Ok(())
    }
}
// ---- STRIACLIPREPLACE (LEDGER SR9257): replace the selected clip's source with the loaded one (named tail block) ----
// `replace` rides THE verb dispatch both faces call: the selected clip's reel becomes the source monitor's
// ([`EditorState::source`], SR9045), read from the monitor's in mark when set, else its source playhead; the clip keeps
// its position, length and every other field (gain, fades, opacity; its opacity points keep their timeline ticks: SR9285, nothing
// owed). ONE commit through `commit` (one undo step). Refused by name, nothing committed: no clip selected
// `EditError::NoClip`; nothing loaded `EditError::NoSource`; the clip's track kind not among the kinds the monitor lays
// (`SourceMon::kinds`, the rule `drop_source` / `source_tracks` read) `EditError::NoTrack`; too little material after the
// start `EditError::OutOfSource` (the model's own `Timeline::validate`). The monitor's out mark is not read: the length
// is the clip's.
impl EditorState {
    /// STRIACLIPREPLACE: the selected clip shows the loaded source from its in mark (else its playhead), ONE commit.
    pub fn replace_clip(&mut self) -> Result<(), EditError> {
        let (track, idx) = self.selection.ok_or(EditError::NoClip)?;
        let c = self.selected().ok_or(EditError::NoClip)?;
        let m = self.source.clone().ok_or(EditError::NoSource)?;
        let kind = self.timeline.tracks.get(track).ok_or(EditError::NoTrack)?.kind;
        if !m.kinds.contains(&kind) {
            return Err(EditError::NoTrack);
        }
        let a = m.marks.0.unwrap_or(m.at);
        let mut tl = self.timeline.clone();
        replace_pick(&mut tl, (track, idx), &c, m.src, a)?; // STRIAREPLACEKEYS (SR9285): the points shifted to keep their timeline ticks (file tail); STRIAREPLACELINKED (SR9298): the one body lifted to replace_pick (file tail)
        tl.validate()?;
        self.commit(tl)?; // STRIACOMMITRESULT (SR9825): the lock refusal returned
        Ok(())
    }
    /// STRIACLIPREPLACE: the bare word `replace`; any other word is not this verb.
    fn replace_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        (v.trim() == "replace").then(|| self.replace_clip())
    }
}

#[cfg(test)]
mod striaclipreplace_tests {
    use super::*;
    use crate::{Kind, SourceId};

    /// V1: A 13..23 at 0, B 0..10 at 10; A1: A 13..23 at 0. A and B 50 ticks, C 50 ticks on no track.
    fn state() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.add_source("C", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 13, 23, 0), Clip::new(b, 0, 10, 10)];
        tl.tracks[1].clips = alloc::vec![Clip::new(a, 13, 23, 0)];
        EditorState::new(tl)
    }

    /// B loaded at source tick 30: the selected A clip on V1 becomes B 30..40 at 0, its gain / fades / opacity kept; ONE
    /// undo step, and undo puts A back.
    #[test]
    fn striaclipreplace_swaps_source_keeps_the_rest() {
        let mut st = state();
        let c0 = Clip::new(SourceId(0), 13, 23, 0).gained(-600).faded(2, 3).with_opacity(60);
        st.timeline.tracks[0].clips[0] = c0;
        let tl0 = st.timeline.clone();
        st.select(0, 0).unwrap();
        assert_eq!(st.verb("source B"), Some(Ok(())));
        st.source_seek(30).unwrap();
        let depth = st.undo_depth();
        assert_eq!(st.verb("replace"), Some(Ok(())));
        let c = st.timeline.tracks[0].clips[0];
        assert_eq!((c.src, c.src_in, c.src_out, c.at), (SourceId(1), 30, 40, 0));
        assert_eq!(c, Clip { src: SourceId(1), src_in: 30, src_out: 40, ..c0 });
        assert_eq!(st.timeline.tracks[0].clips[1], tl0.tracks[0].clips[1], "the neighbour untouched");
        assert_eq!(st.timeline.tracks[1], tl0.tracks[1], "A1 untouched");
        assert_eq!(st.undo_depth(), depth + 1);
        assert!(st.undo());
        assert_eq!(st.timeline.tracks, tl0.tracks);
    }

    /// The monitor's in mark beats its playhead; the out mark is not read (the length is the clip's).
    #[test]
    fn striaclipreplace_in_mark_beats_playhead() {
        let mut st = state();
        st.select(0, 0).unwrap();
        assert_eq!(st.verb("source B"), Some(Ok(())));
        st.source_seek(5).unwrap();
        assert_eq!(st.verb("src-in"), Some(Ok(())));
        st.source_seek(20).unwrap();
        assert_eq!(st.verb("src-out"), Some(Ok(())));
        st.source_seek(40).unwrap();
        assert_eq!(st.verb("replace"), Some(Ok(())));
        let c = st.timeline.tracks[0].clips[0];
        assert_eq!((c.src, c.src_in, c.src_out, c.at), (SourceId(1), 5, 15, 0));
    }

    /// Refused by name, nothing committed: no selection, nothing loaded, an audio clip under a video-only reel, a reel on
    /// no track (no kinds), too little material after the start.
    #[test]
    fn striaclipreplace_refusals_by_name() {
        let mut st = state();
        let tl0 = st.timeline.clone();
        st.deselect();
        assert_eq!(st.verb("source B"), Some(Ok(())));
        assert_eq!(st.verb("replace"), Some(Err(EditError::NoClip)));
        assert_eq!(st.verb("unload"), Some(Ok(())));
        st.select(0, 0).unwrap();
        assert_eq!(st.verb("replace"), Some(Err(EditError::NoSource)));
        assert_eq!(st.verb("source B"), Some(Ok(())));
        st.select(1, 0).unwrap();
        assert_eq!(st.verb("replace"), Some(Err(EditError::NoTrack)), "B lays video only; A1 is audio");
        assert_eq!(st.verb("source C"), Some(Ok(())));
        st.select(0, 0).unwrap();
        assert_eq!(st.verb("replace"), Some(Err(EditError::NoTrack)), "C on no track: no kinds");
        assert_eq!(st.verb("source B"), Some(Ok(())));
        st.source_seek(45).unwrap();
        assert_eq!(st.verb("replace"), Some(Err(EditError::OutOfSource)), "45 + 10 > 50");
        st.source_seek(40).unwrap();
        assert_eq!(st.verb("src-in"), Some(Ok(())));
        assert_eq!(st.verb("replace"), Some(Ok(())), "40 + 10 = 50 fits");
        assert_eq!(st.timeline.tracks[0].clips[0].src_out, 50);
        assert_eq!(st.undo_depth(), 1);
        assert!(st.undo());
        assert_eq!(st.timeline.tracks, tl0.tracks);
    }

    /// `replace` with an argument is not this verb: nothing is replaced.
    #[test]
    fn striaclipreplace_bare_word_only() {
        let mut st = state();
        st.select(0, 0).unwrap();
        assert_eq!(st.verb("source B"), Some(Ok(())));
        let tl0 = st.timeline.clone();
        assert!(!matches!(st.verb("replace B"), Some(Ok(()))));
        assert_eq!(st.timeline, tl0);
    }
}

// ---- STRIASPLITCOUNT (LEDGER SR9277): the split-count word (named tail block) ----
// `split-count <n>` rides THE verb dispatch both faces call (and stria-view's `split-count:<n>`): every selected clip is
// cut into n pieces of equal length by `Timeline::split_count` and ONE `commit`. `commit_pieces` is the one
// commit-and-select road both split words share: the pieces are found from the spans the selected clips had before the
// cut, the primary on its clip's head piece; nothing to cut commits nothing. Refused by name with nothing changed: no
// selection `EditError::NoClip`; a missing / bad / extra argument, n under 2, a clip shorter than n ticks or more than
// `SPLIT_EVERY_MAX` pieces `EditError::SplitCount`; a cut inside a transition the model's `EditError::Handle`.
impl EditorState {
    /// STRIASPLITCOUNT: commit `tl` (the selection cut into pieces) as ONE undo step and select every piece.
    fn commit_pieces(&mut self, tl: Timeline) -> Result<(), EditError> {
        if tl == self.timeline {
            return Ok(());
        }
        let spans: Vec<(usize, i64, i64)> = self
            .set
            .iter()
            .map(|&(t, i)| {
                let c = self.timeline.tracks[t].clips[i];
                (t, c.at, c.end())
            })
            .collect();
        let head = self.selection.map(|(t, i)| (t, self.timeline.tracks[t].clips[i].at));
        self.commit(tl)?; // STRIACOMMITRESULT (SR9825): the lock refusal returned
        self.set.clear();
        for &(t, a, e) in &spans {
            for (i, c) in self.timeline.tracks[t].clips.iter().enumerate() {
                if c.at >= a && c.at < e {
                    self.set.push((t, i));
                }
            }
        }
        self.set.sort_unstable();
        self.set.dedup();
        self.selection = head.and_then(|(t, a)| self.timeline.clip_at(t, a).map(|i| (t, i)));
        self.settle();
        Ok(())
    }
    /// STRIASPLITCOUNT: cut every selected clip into `n` pieces of equal length (ONE commit); the pieces become the selection.
    pub fn split_count(&mut self, n: i64) -> Result<(), EditError> {
        self.selection.ok_or(EditError::NoClip)?;
        let tl = self.timeline.split_count(&self.set, n)?;
        self.commit_pieces(tl)
    }
    /// STRIASPLITCOUNT: the `split-count` word of [`EditorState::verb`]; `None` for any other word.
    fn split_count_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let mut w = v.split_ascii_whitespace();
        if w.next() != Some("split-count") {
            return None;
        }
        Some(match (w.next().and_then(|a| a.parse::<i64>().ok()), w.next()) {
            (Some(n), None) => self.split_count(n),
            _ => Err(EditError::SplitCount),
        })
    }
}

// ---- STRIASELECTMARKSMORE (LEDGER SR9276): select-marks track scopes the marks pick to the primary's track (named tail block) ----
// `select-marks track` / `select-marks track touch` (the words `track` and `touch` each at most once, in either order) take
// SR9262's marks pick (`select_marks_picks`, called with the word without `track`) and keep only the picks on the primary's
// track, the scope SR9216's `select-track` uses; nothing selected is `EditError::NoClip` (before the marks are read), then
// the inner `EditError::NoMarks`, then SR9216's road refuses an empty pick with `EditError::Select`. A form without
// `track` is not this word (`None`), so the inner call never comes back here; a repeated or other word is `None`.
impl EditorState {
    /// STRIASELECTMARKSMORE: the picks of `select-marks track [touch]`; `None` for any other word.
    fn select_marks_track_picks(&self, v: &str) -> Option<Result<Vec<(usize, usize)>, EditError>> {
        let mut w = v.split_ascii_whitespace();
        if w.next() != Some("select-marks") {
            return None;
        }
        let (mut track, mut touch) = (false, false);
        for a in w {
            match a {
                "track" if !track => track = true,
                "touch" if !touch => touch = true,
                _ => return None,
            }
        }
        if !track {
            return None;
        }
        let Some((only, _)) = self.selection else { return Some(Err(EditError::NoClip)) };
        Some(self.select_marks_picks(if touch { "select-marks touch" } else { "select-marks" })?.map(|mut picks| {
            picks.retain(|&(t, _)| t == only);
            picks
        }))
    }
}

// ---- STRIASNAPSHOTPICK (LEDGER SR9273): keep / restore with no name typed (named tail block) ----
// A bare `snapshot` keeps the current timeline under `snap-N`, the lowest N >= 1 not in the store (through the parent's
// `snapshot`: no commit); a bare `snapshot-restore` puts back the newest kept version (through the parent's
// `snapshot_restore`: one commit); an empty store refuses it by the parent's `EditError::Snapshot`.

impl EditorState {
    /// STRIASNAPSHOTPICK: the name a bare `snapshot` keeps under: `snap-N`, the lowest N >= 1 not in the store.
    pub fn snapshot_auto_name(&self) -> alloc::string::String {
        let mut n = 1usize;
        loop {
            let name = alloc::format!("snap-{n}");
            if !self.snapshots.iter().any(|(k, _)| *k == name) {
                return name;
            }
            n += 1;
        }
    }
    /// STRIASNAPSHOTPICK: keep the current timeline under [`EditorState::snapshot_auto_name`]. No commit.
    pub fn snapshot_pick(&mut self) -> Result<(), EditError> {
        let name = self.snapshot_auto_name();
        self.snapshot(&name)
    }
    /// STRIASNAPSHOTPICK: put back the newest kept version (one commit); an empty store is `EditError::Snapshot`.
    pub fn snapshot_restore_newest(&mut self) -> Result<(), EditError> {
        let name = self.snapshot_newest().map(String::from).ok_or(EditError::Snapshot)?; // STRIASNAPSHOTHISTORY (SR10143): the one newest rule (file tail)
        self.snapshot_restore(&name)
    }
}
// ---- STRIAMARKSELECTION (LEDGER SR9272): the export marks set to a clip span through the one marks commit (named tail block) ----
// `mark-selection` sets the in / out marks to the span of the selected clips (the earliest start, the latest end, over the
// whole set, any tracks); `mark-clip` to the span of the clip the picture shows at the playhead (the top video track's,
// `schedule::top_at`), nothing selected needed. Each is ONE [`EditorState::set_marks`] (one undo step; the same marks again
// commit nothing). Refused by name (`EditError::NoClip`): nothing selected, or no video clip under the playhead.
impl EditorState {
    /// The export marks set to the selected clips' span (one commit).
    pub fn mark_selection(&mut self) -> Result<(), EditError> {
        let (a, b) = span(&self.timeline, &self.set).ok_or(EditError::NoClip)?;
        self.set_marks((Some(a), Some(b)))
    }
    /// The export marks set to the span of the clip the picture shows at the playhead (one commit).
    pub fn mark_clip(&mut self) -> Result<(), EditError> {
        let pick = crate::schedule::top_at(&self.timeline, crate::Kind::Video, self.playhead).ok_or(EditError::NoClip)?;
        let (a, b) = span(&self.timeline, &[pick]).ok_or(EditError::NoClip)?;
        self.set_marks((Some(a), Some(b)))
    }
    /// The `mark-selection` / `mark-clip` words of [`EditorState::verb`]; `None` for any other word.
    fn mark_span_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        match v {
            "mark-selection" => Some(self.mark_selection()),
            "mark-clip" => Some(self.mark_clip()),
            "mark-track" => Some(self.mark_track()), // STRIAMARKTRACK (SR9353): the primary's track / the highest video track (file tail)
            _ => None,
        }
    }
}

/// STRIAMARKSELECTION: the earliest start and the latest end over the clips `picks` names on `tl`; `None` when none exists.
fn span(tl: &Timeline, picks: &[(usize, usize)]) -> Option<(i64, i64)> {
    let mut clips = picks.iter().filter_map(|&(t, i)| tl.tracks.get(t)?.clips.get(i));
    let first = clips.next()?;
    Some(clips.fold((first.at, first.end()), |(a, b), c| (a.min(c.at), b.max(c.end()))))
}
// ---- STRIACROPMARKS (LEDGER SR9275): `crop-marks` through the one commit (named tail block) ----
// Every clip cropped to the export marks by `Timeline::crop_to_marks`, ONE commit (one undo step); the selection is
// dropped after it, as `lift_selected`, because a lift shifts the clip indices.
impl EditorState {
    /// Crop the timeline to the export marks (trim every clip, lift those wholly outside); refused whole by the op's
    /// named error.
    pub fn crop_to_marks(&mut self) -> Result<(), EditError> {
        let tl = self.timeline.crop_to_marks()?;
        self.commit(tl)?; // STRIACOMMITRESULT (SR9825): the lock refusal returned
        self.deselect();
        Ok(())
    }
}
// ---- STRIACLIPSWAPSYNC (LEDGER SR9279): the sync swap words through the one commit (named tail block) ----
// `swap-next sync` / `swap-prev sync` are `swap-next` / `swap-prev` whose op is `Timeline::swap_runs_sync`: every other
// track whose clips mirror the selected run and its neighbour swaps in the same op, ONE `commit` (one undo step); the
// span and the selection follow are `swap_selected_by`'s, shared with the bare words.
impl EditorState {
    /// STRIACLIPSWAPSYNC: the swap op the words pick: the bare `swap_runs`, or `swap_runs_sync` when `sync`.
    fn swap_runs_picked(&self, sync: bool, t: usize, a: usize, m: usize, b: usize) -> Result<Timeline, EditError> {
        if self.swap_set_linked() { self.timeline.swap_runs_linked(t, a, m, b) } else if sync { self.timeline.swap_runs_sync(t, a, m, b) } else { self.timeline.swap_runs(t, a, m, b) } // STRIACLIPSWAPLINKS (SR9833, re-cut SR10076): a linked set swaps by its links under either word (file tail)
    }
}

/// STRIACLIPSWAPSYNC: `Some(next)` for `swap-next sync` / `swap-prev sync`, `None` for any other word.
fn swap_sync_word(v: &str) -> Option<bool> {
    match v {
        "swap-next sync" => Some(true),
        "swap-prev sync" => Some(false),
        _ => None,
    }
}
// ---- STRIAREPLACEKEYS (LEDGER SR9285): a replaced clip's opacity points keep their timeline ticks (named tail block) ----
// The points live on SOURCE ticks ([`crate::OpacityKeys`], SR9048), so `replace` moves each by the difference between the
// new source in point and the old (`a - c.src_in`): [`Clip::key_at`] of every point is then the same timeline tick, and
// the curve the clip shows is unchanged. Rebuilt through the model's own op (`OpacityKeys::with`). A point that would
// land before source tick 0 (the one bound the model's `validate` checks) refuses the WHOLE word by
// `EditError::OpacityKey`, nothing committed; a point past the new reel's end is legal, as it is elsewhere.

/// STRIAREPLACEKEYS: clip `c`'s opacity points for the same clip read from source tick `a`; `EditError::OpacityKey`
/// when one would land before source tick 0.
fn replace_keys(c: &Clip, a: i64) -> Result<crate::OpacityKeys, EditError> {
    let d = a - c.src_in;
    c.opacity_keys.iter().try_fold(crate::OpacityKeys::NONE, |k, (t, p)| {
        if t + d < 0 {
            return Err(EditError::OpacityKey);
        }
        k.with(t + d, p).ok_or(EditError::OpacityKey)
    })
}

#[cfg(test)]
mod striareplacekeys_tests {
    use super::*;
    use crate::{Kind, OpacityKeys, SourceId};

    /// V1: A 13..23 at 0 (points at A's source 15:0 and 20:100), B 0..10 at 10. A and B 50 ticks.
    fn state() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        let keys = OpacityKeys::NONE.with(15, 0).unwrap().with(20, 100).unwrap();
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 13, 23, 0).with_opacity_keys(keys), Clip::new(b, 0, 10, 10)];
        EditorState::new(tl)
    }

    /// B from 30: the points become 32:0 / 37:100, each on the same timeline tick, the curve the same at every tick;
    /// ONE undo step.
    #[test]
    fn striareplacekeys_points_keep_their_timeline_ticks() {
        let mut st = state();
        let c0 = st.timeline.tracks[0].clips[0];
        st.select(0, 0).unwrap();
        assert_eq!(st.verb("source B"), Some(Ok(())));
        st.source_seek(30).unwrap();
        let depth = st.undo_depth();
        assert_eq!(st.verb("replace"), Some(Ok(())));
        let c = st.timeline.tracks[0].clips[0];
        assert_eq!((c.src, c.src_in, c.src_out), (SourceId(1), 30, 40));
        assert_eq!(c.opacity_keys.iter().collect::<Vec<_>>(), alloc::vec![(32, 0), (37, 100)]);
        let before: Vec<i64> = c0.opacity_keys.iter().map(|(k, _)| c0.key_at(k)).collect();
        let after: Vec<i64> = c.opacity_keys.iter().map(|(k, _)| c.key_at(k)).collect();
        assert_eq!(before, after);
        for t in 0..10 {
            assert_eq!(c.opacity_at(t), c0.opacity_at(t), "tick {t}");
        }
        assert_eq!(st.undo_depth(), depth + 1);
    }

    /// A point at A's source 5 (before the clip's in 13) read from B's 0 would land at -8: the whole word is refused by
    /// `OpacityKey`, nothing committed. A point past B's end is legal (the model's one bound is `>= 0`).
    #[test]
    fn striareplacekeys_point_before_zero_refuses_the_word() {
        let mut st = state();
        let keys = OpacityKeys::NONE.with(5, 40).unwrap().with(20, 100).unwrap();
        st.timeline.tracks[0].clips[0] = st.timeline.tracks[0].clips[0].with_opacity_keys(keys);
        let tl0 = st.timeline.clone();
        st.select(0, 0).unwrap();
        assert_eq!(st.verb("source B"), Some(Ok(())));
        st.source_seek(0).unwrap();
        let depth = st.undo_depth();
        assert_eq!(st.verb("replace"), Some(Err(EditError::OpacityKey)));
        assert_eq!((st.timeline.tracks.clone(), st.undo_depth()), (tl0.tracks.clone(), depth));
        let far = OpacityKeys::NONE.with(15, 0).unwrap().with(60, 100).unwrap();
        st.timeline.tracks[0].clips[0] = st.timeline.tracks[0].clips[0].with_opacity_keys(far);
        st.source_seek(30).unwrap();
        assert_eq!(st.verb("replace"), Some(Ok(())), "60 + 17 = 77 past B's 50 ticks is legal");
        assert_eq!(st.timeline.tracks[0].clips[0].opacity_keys.iter().collect::<Vec<_>>(), alloc::vec![(32, 0), (77, 100)]);
    }

    /// An unkeyed clip replaces with no points.
    #[test]
    fn striareplacekeys_unkeyed_clip_stays_unkeyed() {
        let mut st = state();
        st.timeline.tracks[0].clips[0] = st.timeline.tracks[0].clips[0].with_opacity_keys(OpacityKeys::NONE);
        st.select(0, 0).unwrap();
        assert_eq!(st.verb("source B"), Some(Ok(())));
        st.source_seek(4).unwrap();
        assert_eq!(st.verb("replace"), Some(Ok(())));
        assert_eq!(st.timeline.tracks[0].clips[0].opacity_keys, OpacityKeys::NONE);
    }
}
// ---- STRIACLIPHEALMORE (LEDGER SR9281): the bare heal and the `through` view word (named tail block) ----
// A `heal` with NOTHING selected heals every through edit on every track: on each track from the last cut to the first, each
// cut `Timeline::through` names heals through `Timeline::heal` on the running value (a chain heals whole), ONE commit (one
// undo step); none found is refused by name, `EditError::Heal`, with nothing changed. The word `through` selects every clip
// that sits on a through edit (what a bare heal would join) through THE selection road (`select_many`, replacing the set;
// none found leaves nothing selected): no commit, no undo step, the timeline untouched.
impl EditorState {
    /// STRIACLIPHEALMORE: every through edit on every track healed, one commit.
    pub fn heal_all(&mut self) -> Result<(), EditError> {
        let mut tl = self.timeline.clone();
        let mut healed = false;
        for t in 0..tl.tracks.len() {
            for i in (0..tl.tracks[t].clips.len().saturating_sub(1)).rev() {
                if tl.through(t, i) {
                    tl = tl.heal(t, i)?;
                    healed = true;
                }
            }
        }
        if !healed {
            return Err(EditError::Heal);
        }
        self.commit(tl)?; // STRIACOMMITRESULT (SR9825): the lock refusal returned
        self.settle();
        Ok(())
    }
    /// STRIACLIPHEALMORE: every clip on a through edit selected (the set replaced); the number selected.
    pub fn select_through(&mut self) -> usize {
        let mut picks: Vec<(usize, usize)> = Vec::new();
        for (t, tr) in self.timeline.tracks.iter().enumerate() {
            for i in 1..tr.clips.len() {
                if self.timeline.through(t, i - 1) {
                    picks.push((t, i - 1));
                    picks.push((t, i));
                }
            }
        }
        self.select_many(&picks, false);
        self.set.len()
    }
}
// ---- STRIAGOTOSELECTION (LEDGER SR9288): the playhead to the selection (named tail block) ----
// `goto-sel` seeks to the earliest start of the selected clips, `goto-sel end` to their latest end, `goto-sel next` /
// `goto-sel prev` step through the selected clips' starts in tick order (wrapping), all through THE one seek
// ([`EditorState::seek`]: no commit, no undo step, the document not dirtied). Refused by name with nothing selected
// (`EditError::NoClip`). A bad or extra word is not an editor word (`None`): the host face names its usage.

/// STRIAGOTOSELECTION: where `goto-sel` puts the playhead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelGoto {
    /// The earliest start of the selected clips (the bare word).
    Start,
    /// The latest end of the selected clips.
    End,
    /// The next selected clip's start after the playhead (wrapping to the first).
    Next,
    /// The previous selected clip's start before the playhead (wrapping to the last).
    Prev,
}

/// STRIAGOTOSELECTION: the `goto-sel` words; `None` when `v` is not `goto-sel`, `Some(None)` for a bad or extra word.
pub fn goto_sel_words(v: &str) -> Option<Option<SelGoto>> {
    let mut w = v.split_ascii_whitespace();
    if w.next() != Some("goto-sel") {
        return None;
    }
    Some(match (w.next(), w.next()) {
        (None, _) => Some(SelGoto::Start),
        (Some("end"), None) => Some(SelGoto::End),
        (Some("next"), None) => Some(SelGoto::Next),
        (Some("prev"), None) => Some(SelGoto::Prev),
        _ => None,
    })
}

impl EditorState {
    /// STRIAGOTOSELECTION: each selected clip's `(at, end)` timeline ticks, in the set's order.
    pub fn selection_ticks(&self) -> Vec<(i64, i64)> {
        self.set.iter().filter_map(|&(t, i)| self.timeline.tracks.get(t)?.clips.get(i)).map(|c| (c.at, c.end())).collect()
    }
    /// STRIAGOTOSELECTION: the playhead to the selection through the one seek; the playhead it lands on.
    pub fn goto_selection(&mut self, how: SelGoto) -> Result<i64, EditError> {
        let ticks = self.selection_ticks();
        if ticks.is_empty() {
            return Err(EditError::NoClip);
        }
        let mut starts: Vec<i64> = ticks.iter().map(|&(a, _)| a).collect();
        starts.sort_unstable();
        starts.dedup();
        let ph = self.playhead;
        let t = match how {
            SelGoto::Start => starts[0],
            SelGoto::End => ticks.iter().map(|&(_, e)| e).max().unwrap_or(starts[0]),
            SelGoto::Next => starts.iter().copied().find(|&s| s > ph).unwrap_or(starts[0]),
            SelGoto::Prev => starts.iter().rev().copied().find(|&s| s < ph).unwrap_or(starts[starts.len() - 1]),
        };
        self.seek(t);
        Ok(self.playhead)
    }
    /// STRIAGOTOSELECTION: the `goto-sel` words of [`EditorState::verb`]; `None` for any other word or a bad sub-word.
    fn goto_sel_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let how = goto_sel_words(v)??;
        Some(self.goto_selection(how).map(drop))
    }
}
// ---- STRIAMOVETOPLAYHEAD (LEDGER SR9287): the selection to the playhead (named tail block) ----
// `move-here` moves the whole selection as one block so its earliest start lands on the playhead, `move-here end` so its
// latest end lands there. The move is the drag's own ([`crate::view::Drag::finish`]'s split): a set of more than one
// through [`EditorState::move_set`] (one `move_riding` transaction, every track), a single clip through
// [`EditorState::move_selected`] (`move_clip`, its transitions retargeted); ONE commit. Refused by the op's own name: an
// overlap `Overlap`, a start below 0 `Negative`, a pinned transition `Transition`, nothing selected `NoClip`. A delta of
// 0 commits nothing. Owed: NLE-MOVE-TO-PLAYHEAD-KEY (a KEYS binding and the kernel Player's `EDIT_KEYS` byte).
impl EditorState {
    /// Move the selection so its earliest start (`end`: its latest end) lands on the playhead; see the block comment.
    pub fn move_here(&mut self, end: bool) -> Result<(), EditError> {
        let primary = self.selection.ok_or(EditError::NoClip)?;
        let clips: Vec<Clip> = self.set_clips(); // STRIAWORDROAD C (SR1347): the ONE reader of the set's clips
        let edge = if end { clips.iter().map(|c| c.end()).max() } else { clips.iter().map(|c| c.at).min() };
        let delta = self.playhead - edge.ok_or(EditError::NoClip)?;
        if delta == 0 {
            return Ok(());
        }
        if self.set.len() > 1 {
            self.move_set(delta)
        } else {
            let at = self.selected().ok_or(EditError::NoClip)?.at;
            self.move_selected(primary.0, at + delta)
        }
    }
    /// STRIAMOVETOPLAYHEAD: the `move-here` / `move-here end` words of [`EditorState::verb`]; `None` for any other shape.
    fn move_here_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let mut w = v.split_ascii_whitespace();
        if w.next() != Some("move-here") {
            return None;
        }
        match (w.next(), w.next()) {
            (None, _) => Some(self.move_here(false)),
            (Some("end"), None) => Some(self.move_here(true)),
            _ => None,
        }
    }
}
// ---- STRIACLIPDURATION (LEDGER SR9286): `duration <n> [ripple]` through the one commit (named tail block) ----
// `duration <n>` sets every selected clip exactly `n` ticks long by its out edge (`Timeline::set_duration`, THE trim-out op
// on one running value); `duration <n> ripple` takes the ripple trim so what follows moves. `n` is a tick count, or an EDL
// timecode `HH:MM:SS:FF` at the timeline's fps through THE one parser `edl::parse_tc`. ONE commit; nothing changed commits
// nothing. Refused by name: no selection `EditError::NoClip`; a missing, bad or extra word, or a length under 1,
// `EditError::Duration`; the trim's own refusals (`Overlap`, `OutOfSource`, `Fade`, `Transition`, `Handle`) as named.
impl EditorState {
    /// STRIACLIPDURATION: every selected clip `len` ticks long by its out edge (`ripple`: the rest of its track follows).
    pub fn set_duration(&mut self, len: i64, ripple: bool) -> Result<(), EditError> {
        if self.set.is_empty() {
            return Err(EditError::NoClip);
        }
        let tl = self.timeline.set_duration(&self.set, len, ripple)?;
        if tl != self.timeline {
            self.commit(tl)?; // STRIACOMMITRESULT (SR9825): the lock refusal returned
        }
        Ok(())
    }
    /// STRIACLIPDURATION: the `duration` word of [`EditorState::verb`]; `None` when `v` is not a `duration` verb.
    fn duration_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let mut w = v.split_ascii_whitespace();
        if w.next() != Some("duration") {
            return None;
        }
        let fps = self.timeline.fps();
        let len = w.next().and_then(|s| duration_count(s, fps));
        Some(match (len, w.next(), w.next()) {
            (Some(n), None, _) => self.set_duration(n, false),
            (Some(n), Some("ripple"), None) => self.set_duration(n, true),
            _ => Err(EditError::Duration),
        })
    }
}

/// STRIACLIPDURATION: a clip length: a whole number of ticks, else an EDL timecode at `fps` (`edl::parse_tc`); `None`
/// refuses it. (One count reader at the fold: NLE-CLIP-DURATION-COUNT.)
fn duration_count(s: &str, fps: Option<u32>) -> Option<i64> {
    if let Ok(n) = s.parse::<i64>() {
        return Some(n);
    }
    edl::parse_tc(s, fps?, 0).ok()
}
// ---- STRIAGAPWORDS (LEDGER SR9289): gap-select / gap-close / gap-next / gap-prev (named tail block) ----
// The words that work on the EMPTY space of a track ([`Timeline::track_gaps`]): the track is the primary selected clip's,
// else the top video track (the highest-index one, the schedule's `top` rule); none: `EditError::NoTrack`.
// `gap-select` puts the gap under the playhead into the export marks `(start, end)` through SR723's `set_marks` (ONE
// commit, as `mark in` commits; the same marks again commit nothing); `gap-close` closes that gap through
// [`Timeline::close_gap`] (ONE commit); `gap-next` / `gap-prev` seek the playhead to the next / previous gap start (view
// words: no commit, no undo step, the document stays clean). No gap there: `EditError::Gap`, refused by name.
impl EditorState {
    /// STRIAGAPWORDS: the track the gap words work on.
    fn gap_track(&self) -> Result<usize, EditError> {
        let tl = &self.timeline;
        self.selection.map(|p| p.0).or_else(|| tl.tracks.iter().rposition(|t| t.kind == crate::Kind::Video)).ok_or(EditError::NoTrack)
    }
    /// STRIAGAPWORDS: the export marks set to the gap under the playhead (one commit).
    pub fn gap_select_marks(&mut self) -> Result<(), EditError> { // fold: STRIAGAPWORDS' gap_select renamed (STRIAKDUR SR9089's gap_select(verb, at) holds the name)
        let (a, b) = self.timeline.gap_at(self.gap_track()?, self.playhead).ok_or(EditError::Gap)?;
        self.set_marks((Some(a), Some(b)))
    }
    /// STRIAGAPWORDS: the gap under the playhead closed (one commit).
    pub fn gap_close(&mut self) -> Result<(), EditError> {
        let tl = self.timeline.close_gap(self.gap_track()?, self.playhead)?;
        self.commit(tl)?; // STRIACOMMITRESULT (SR9825): the lock refusal returned
        Ok(())
    }
    /// STRIAGAPWORDS: the playhead to the first gap start after it (`fwd`) or the last one before it; no commit.
    pub fn gap_seek(&mut self, fwd: bool) -> Result<(), EditError> {
        let (gaps, ph) = (self.timeline.track_gaps(self.gap_track()?), self.playhead);
        let to = if fwd { gaps.iter().map(|g| g.0).find(|&s| s > ph) } else { gaps.iter().map(|g| g.0).filter(|&s| s < ph).last() };
        self.seek(to.ok_or(EditError::Gap)?);
        Ok(())
    }
    /// STRIAGAPWORDS: the four gap words of [`EditorState::verb`]; `None` for any other word.
    fn gap_word_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        Some(match v {
            "gap-select" => self.gap_select_marks(),
            "gap-close" => self.gap_close(),
            "gap-close-all" => self.gap_close_all(),
            "gap-close-tracks" => self.gap_close_tracks(),
            "gap-close-sync" => self.gap_close_sync(),
            "gap-next" => self.gap_seek(true),
            "gap-prev" => self.gap_seek(false),
            _ => return None,
        })
    }
}

// ---- STRIAREPLACELINKED (LEDGER SR9298): `replace all` — the selected clip and its mirrors (named tail block) ----
// `replace all` replaces the selected clip as `replace` does AND, on every other track whose kind the loaded source
// monitor lays (`SourceMon::kinds`), the clip that mirrors it: the same OLD source, the same start and end ticks. Each
// mirror keeps its own offset from the selected clip (read from `a + (o.src_in - c.src_in)`), so the pair stays in
// sync on the new reel. Every clip is built by the ONE body `replace_pick` (the parent's literal, lifted), on one working
// value, ONE `validate`, ONE commit (one undo step); any refusal refuses the whole word, nothing committed. A mirror on a
// kind the source does not lay is left alone. The bare word `replace` is unchanged. A linked clip follows its link instead
// (STRIACLIPREPLACELINK SR10144, `replace_mates`, file tail). Owed: NLE-CLIP-REPLACE-LINKED-KEY (no chord / button).

/// STRIACLIPREPLACE / STRIAREPLACELINKED: the clip `c` at `(track, idx)` in `tl` shows source `src` from source tick `a`,
/// its length and every other field kept, its opacity points shifted to keep their timeline ticks (`replace_keys`).
fn replace_pick(tl: &mut Timeline, (track, idx): (usize, usize), c: &Clip, src: crate::SourceId, a: i64) -> Result<(), EditError> {
    let slot = tl.tracks.get_mut(track).and_then(|t| t.clips.get_mut(idx)).ok_or(EditError::NoClip)?;
    *slot = Clip { src, src_in: a, src_out: a + (c.src_out - c.src_in), opacity_keys: replace_keys(c, a)?, ..*c };
    Ok(())
}

/// STRIAREPLACELINKED: on every track but `track` whose kind is in `kinds`, the clip with `c`'s source, start and end
/// (at most one per track: clips on a track do not overlap), with its pick.
fn replace_mirrors(tl: &Timeline, track: usize, c: &Clip, kinds: &[crate::Kind]) -> Vec<((usize, usize), Clip)> {
    tl.tracks
        .iter()
        .enumerate()
        .filter(|(t, tr)| *t != track && kinds.contains(&tr.kind))
        .filter_map(|(t, tr)| tr.clips.iter().position(|o| o.src == c.src && o.at == c.at && o.end() == c.end()).map(|i| ((t, i), tr.clips[i])))
        .collect()
}

impl EditorState {
    /// STRIAREPLACELINKED: `replace` on the selected clip and on each mirror (a linked clip: each same-reel mate, SR10144) on a track the source lays, ONE commit.
    pub fn replace_linked(&mut self) -> Result<(), EditError> {
        let (track, idx) = self.selection.ok_or(EditError::NoClip)?;
        let c = self.selected().ok_or(EditError::NoClip)?;
        let m = self.source.clone().ok_or(EditError::NoSource)?;
        let kind = self.timeline.tracks.get(track).ok_or(EditError::NoTrack)?.kind;
        if !m.kinds.contains(&kind) {
            return Err(EditError::NoTrack);
        }
        let a = m.marks.0.unwrap_or(m.at);
        let mut tl = self.timeline.clone();
        replace_pick(&mut tl, (track, idx), &c, m.src, a)?;
        for (pick, o) in replace_mates(&self.timeline, (track, idx), &c, &m.kinds) { // STRIACLIPREPLACELINK (SR10144): a linked clip's mates, else the mirrors (file tail)
            replace_pick(&mut tl, pick, &o, m.src, a + (o.src_in - c.src_in))?;
        }
        tl.validate()?;
        self.commit(tl)?; // STRIACOMMITRESULT (SR9825): the lock refusal returned
        Ok(())
    }
    /// STRIAREPLACELINKED: exactly the two words `replace all`; any other word is not this verb.
    fn replace_linked_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let mut w = v.split_whitespace();
        (w.next() == Some("replace") && w.next() == Some("all") && w.next().is_none()).then(|| self.replace_linked())
    }
}

#[cfg(test)]
mod striareplacelinked_tests {
    use super::*;
    use crate::{Kind, SourceId};

    /// V1: A 13..23 at 0, B 0..10 at 10; A1: A 3..13 at 0 (the mirror, its in 10 ticks earlier), B 0..10 at 10; A2: A
    /// 15..25 at 1 (another start: no mirror). A, B, C 50 ticks; C on no track yet.
    fn state() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.add_source("C", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 13, 23, 0).gained(-600).faded(2, 3), Clip::new(b, 0, 10, 10)];
        tl.tracks[1].clips = alloc::vec![Clip::new(a, 3, 13, 0).gained(-300), Clip::new(b, 0, 10, 10)];
        tl.tracks[2].clips = alloc::vec![Clip::new(a, 15, 25, 1)];
        EditorState::new(tl)
    }

    /// B (on V1 and A1: lays video and audio) at 30: V1's clip becomes B 30..40 and its A1 mirror B 20..30 (its own
    /// offset kept), each keeping its gain / fades; A2's clip at another start untouched; ONE undo step, undo restores.
    #[test]
    fn striareplacelinked_replaces_the_clip_and_its_mirror() {
        let mut st = state();
        let tl0 = st.timeline.clone();
        st.select(0, 0).unwrap();
        assert_eq!(st.verb("source B"), Some(Ok(())));
        st.source_seek(30).unwrap();
        let depth = st.undo_depth();
        assert_eq!(st.verb("replace all"), Some(Ok(())));
        assert_eq!(st.timeline.tracks[0].clips[0], Clip { src: SourceId(1), src_in: 30, src_out: 40, ..tl0.tracks[0].clips[0] });
        assert_eq!(st.timeline.tracks[1].clips[0], Clip { src: SourceId(1), src_in: 20, src_out: 30, ..tl0.tracks[1].clips[0] });
        assert_eq!(st.timeline.tracks[0].clips[1], tl0.tracks[0].clips[1]);
        assert_eq!(st.timeline.tracks[1].clips[1], tl0.tracks[1].clips[1]);
        assert_eq!(st.timeline.tracks[2], tl0.tracks[2], "A2: another start, no mirror");
        assert_eq!(st.undo_depth(), depth + 1);
        assert!(st.undo());
        assert_eq!(st.timeline.tracks, tl0.tracks);
    }

    /// C laid on V1 only (kinds [Video]): V1's clip is replaced, the A1 mirror left alone.
    #[test]
    fn striareplacelinked_mirror_on_an_unlaid_kind_is_left_alone() {
        let mut st = state();
        st.timeline.tracks[0].clips.push(Clip::new(SourceId(2), 0, 10, 30));
        let tl0 = st.timeline.clone();
        st.select(0, 0).unwrap();
        assert_eq!(st.verb("source C"), Some(Ok(())));
        st.source_seek(30).unwrap();
        assert_eq!(st.verb("replace all"), Some(Ok(())));
        let c = st.timeline.tracks[0].clips[0];
        assert_eq!((c.src, c.src_in, c.src_out, c.at), (SourceId(2), 30, 40, 0));
        assert_eq!(st.timeline.tracks[1], tl0.tracks[1], "audio: C lays no audio");
    }

    /// B at 5: V1's clip fits (5..15) but the mirror would start at 5 - 10 = -5: the whole word is refused by name,
    /// nothing committed (V1 unchanged too).
    #[test]
    fn striareplacelinked_a_refused_mirror_refuses_the_word() {
        let mut st = state();
        let tl0 = st.timeline.clone();
        st.select(0, 0).unwrap();
        assert_eq!(st.verb("source B"), Some(Ok(())));
        st.source_seek(5).unwrap();
        let depth = st.undo_depth();
        assert_eq!(st.verb("replace all"), Some(Err(EditError::Negative)));
        assert_eq!((st.timeline.tracks.clone(), st.undo_depth()), (tl0.tracks.clone(), depth));
        assert_eq!(st.verb("replace"), Some(Ok(())), "the bare word replaces V1 alone");
    }

    /// The bare word still replaces the selected clip only; `replace all x` is not the word.
    #[test]
    fn striareplacelinked_bare_word_unchanged() {
        let mut st = state();
        let tl0 = st.timeline.clone();
        st.select(0, 0).unwrap();
        assert_eq!(st.verb("source B"), Some(Ok(())));
        st.source_seek(30).unwrap();
        assert!(!matches!(st.verb("replace all x"), Some(Ok(()))));
        assert_eq!(st.timeline, tl0);
        assert_eq!(st.verb("replace"), Some(Ok(())));
        assert_eq!(st.timeline.tracks[0].clips[0].src, SourceId(1));
        assert_eq!(st.timeline.tracks[1], tl0.tracks[1], "the bare word leaves the mirror alone");
    }
}
// ---- STRIASELECTTRANSITIONS (LEDGER SR9291): transition-next / transition-prev step the one transition selection (named tail block) ----
// NLE-TRANSITION-STEP. The words ride THE verb dispatch ([`EditorState::verb`]) both faces call. Every transition is keyed
// `(at, track)`; the anchor is the selected transition's key, else the playhead. `transition-next` takes the first key after
// the anchor (from the playhead: the first `at > playhead`), `transition-prev` the last before it; past either end the step
// wraps. The pick is selected through [`EditorState::select_transition`] (the clips are deselected) and the playhead seeks to
// its cut. No undo step, the timeline unchanged. None on the timeline: `EditError::NoTransition`.
impl EditorState {
    /// Every transition as `(at, track, index)` in `(at, track)` order.
    pub fn transitions_in_order(&self) -> Vec<(i64, usize, usize)> {
        let mut all: Vec<(i64, usize, usize)> = Vec::new();
        for (t, tr) in self.timeline.tracks.iter().enumerate() {
            for (i, x) in tr.transitions.iter().enumerate() {
                all.push((x.at, t, i));
            }
        }
        all.sort_unstable();
        all
    }
    /// Select the next (`fwd`) or previous transition from the selected one (else from the playhead), wrapping at the
    /// ends, and seek the playhead to its cut.
    pub fn step_transition(&mut self, fwd: bool) -> Result<(), EditError> {
        let all = self.transitions_in_order();
        let (first, last) = match (all.first(), all.last()) {
            (Some(&f), Some(&l)) => (f, l),
            _ => return Err(EditError::NoTransition),
        };
        let ph = self.playhead;
        let anchor = match (self.transition, self.selected_transition()) {
            (Some((t, _)), Some(x)) => Some((x.at, t)),
            _ => None,
        };
        let pick = match (anchor, fwd) {
            (Some(k), true) => all.iter().copied().find(|&(a, t, _)| (a, t) > k),
            (Some(k), false) => all.iter().copied().rev().find(|&(a, t, _)| (a, t) < k),
            (None, true) => all.iter().copied().find(|&(a, _, _)| a > ph),
            (None, false) => all.iter().copied().rev().find(|&(a, _, _)| a < ph),
        }
        .unwrap_or(if fwd { first } else { last });
        self.select_transition(pick.1, pick.2)?;
        self.seek(pick.0);
        Ok(())
    }
    /// The `transition-next` / `transition-prev` words of [`EditorState::verb`]; `None` for any other word.
    fn transition_seek_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        match v {
            "transition-next" => Some(self.step_transition(true)),
            "transition-prev" => Some(self.step_transition(false)),
            _ => None,
        }
    }
}
// ---- STRIASELECTSHORT (LEDGER SR9296): the flash-frame view words (named tail block) ----
// `select-short <len>` selects every clip on every track shorter than `len` (`Timeline::clips_shorter`) through THE
// selection road (`select_many`); `select-gaps-short <len>` moves the playhead through THE seek to the first gap shorter
// than `len` between two clips of one track starting strictly after the playhead, wrapping (`Timeline::gap_shorter_from`).
// Both are view words: no commit, no undo step, the document stays clean. `len` is ticks or `HH:MM:SS:FF` at the
// timeline's fps (`edl::parse_tc`), at least 1. Refused by name: a bad, missing or extra length `EditError::ShortLength`;
// nothing found `EditError::NoShort`, the selection and the playhead untouched.
impl EditorState {
    /// STRIASELECTSHORT: a length word as ticks (`>= 1`): an integer, or a timecode at the timeline's fps.
    pub fn short_len(&self, s: &str) -> Result<i64, EditError> {
        let n = match s.parse::<i64>() {
            Ok(n) => n,
            Err(_) => {
                let fps = self.timeline.fps().ok_or(EditError::ShortLength)?;
                edl::parse_tc(s, fps, 0).map_err(|_| EditError::ShortLength)?
            }
        };
        if n >= 1 { Ok(n) } else { Err(EditError::ShortLength) }
    }
    /// STRIASELECTSHORT: select every clip shorter than `n` (replacing the selection); the count selected.
    pub fn select_short(&mut self, n: i64) -> Result<usize, EditError> {
        let picks = self.timeline.clips_shorter(n);
        if picks.is_empty() {
            return Err(EditError::NoShort);
        }
        self.select_many(&picks, false);
        Ok(picks.len())
    }
    /// STRIASELECTSHORT: the playhead to the next gap shorter than `n` (strictly after it, wrapping); `(track, start, len)`.
    pub fn seek_short_gap(&mut self, n: i64) -> Result<(usize, i64, i64), EditError> {
        let g = self.timeline.gap_shorter_from(self.playhead, n).ok_or(EditError::NoShort)?;
        self.seek(g.1);
        Ok(g)
    }
    /// STRIASELECTSHORT: the `select-short` / `select-gaps-short` words of [`EditorState::verb`]; `None` for any other word.
    fn short_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let mut w = v.split_ascii_whitespace();
        let gaps = match w.next()? {
            "select-short" => false,
            "select-gaps-short" => true,
            _ => return None,
        };
        let n = match (w.next(), w.next()) {
            (Some(len), None) => self.short_len(len),
            _ => Err(EditError::ShortLength),
        };
        Some(n.and_then(|n| if gaps { self.seek_short_gap(n).map(|_| ()) } else { self.select_short(n).map(|_| ()) }))
    }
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
            self.commit(tl)?; // STRIACOMMITRESULT (SR9825): the lock refusal returned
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

// ---- STRIADURATIONFACE (LEDGER SR9302): the one-frame duration steps and the length note (named tail block) ----
// `duration-` / `duration+` grow / shrink every selected clip by one frame by its out edge: each pick keeps its OWN length
// plus or minus one through THE parent op `Timeline::set_duration` (one pick at a time on ONE running value; the trim-out
// op never reorders clips, so the picks stay valid), ONE commit; the op's named error refuses the whole set (a 1-tick clip
// shrunk is `EditError::Duration`). `duration_note` is the read-only length line both faces can show: no commit.
impl EditorState {
    /// STRIADURATIONFACE: every selected clip `d` ticks longer (`d < 0`: shorter) by its out edge, as ONE edit; `ripple`: what follows on each clip's track moves with it (STRIACLIPDURSTEPRIPPLE, SR9878).
    pub fn step_duration(&mut self, d: i64, ripple: bool) -> Result<(), EditError> {
        if self.set.is_empty() {
            return Err(EditError::NoClip);
        }
        let mut tl = self.timeline.clone();
        for &(track, idx) in &self.set {
            let c = *tl.tracks.get(track).ok_or(EditError::NoTrack)?.clips.get(idx).ok_or(EditError::NoClip)?;
            tl = tl.set_duration(&[(track, idx)], crate::step_len(&c, d), ripple)?; // STRIACLIPDURATIONSTEPRATE (SR9854): the next reachable length (lib.rs tail)
        }
        if tl != self.timeline {
            self.commit(tl)?; // STRIACOMMITRESULT (SR9825): the lock refusal returned
        }
        Ok(())
    }
    /// STRIADURATIONFACE: the `duration-` / `duration+` words of [`EditorState::verb`]; `None` for any other word.
    fn duration_step_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        match v {
            "duration-" => Some(self.step_duration(-1, false)),
            "duration+" => Some(self.step_duration(1, false)),
            _ => self.duration_step_ripple_verb(v), // STRIACLIPDURSTEPRIPPLE (SR9878): `duration- ripple` / `duration+ ripple` (file tail)
        }
    }
    /// STRIADURATIONFACE: the selection's length line: one clip `duration: <ticks> (<HH:MM:SS:FF>)` (no fps: the ticks
    /// alone); a set `duration: <lo>..<hi> on <n> clips`, or `duration: <len> on <n> clips` when every length is equal;
    /// `None` with nothing selected.
    pub fn duration_note(&self) -> Option<alloc::string::String> {
        let lens: Vec<i64> = self.selection_lens(); // STRIACLIPDURNOTEALL (SR9818): the one walk (file tail)
        let (lo, hi) = (*lens.iter().min()?, *lens.iter().max()?);
        Some(match (lens.len(), self.timeline.fps()) {
            (1, Some(fps)) => alloc::format!("duration: {lo} ({})", edl::timecode(lo, fps)),
            (1, None) => alloc::format!("duration: {lo}"),
            (n, _) if lo == hi => alloc::format!("duration: {lo} on {n} clips"),
            (n, _) => alloc::format!("duration: {lo}..{hi} on {n} clips"),
        })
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
// ---- STRIAALIGNCLIPS (LEDGER SR9306): the align words through the one commit (named tail block) ----
// `align-start` / `align-end` ride THE verb dispatch both faces call: every other selected clip moves so its start
// (end) equals the PRIMARY clip's (`Timeline::align_to`, the one-clip move folded per pick), ONE `commit`, nothing when
// every pick is already in place. The set follows its clips; the primary stays. Refused by name: no primary, fewer than
// two selected, every other pick on the primary's own track, or a word with extra words `EditError::Align`; a move that
// would overlap / go below 0 / break a transition cut the op's own error, the whole align refused.

/// STRIAALIGNCLIPS: the two align words (the face's VERBS and buttons carry them).
pub const ALIGN_WORDS: [&str; 5] = ["align-start", "align-end", "align-here", "align-end-here", "butt"]; // STRIACLIPSBUTT (SR9386): `butt` (file tail); STRIAALIGNENDHERE (SR9348): `align-end-here` (file tail); STRIAALIGNMORE (SR9325): `align-here` (file tail)

impl EditorState {
    /// STRIAALIGNCLIPS: the other selected clips aligned to the primary's start (`end`: its end), one commit.
    pub fn align(&mut self, end: bool) -> Result<(), EditError> {
        let primary = self.selection.ok_or(EditError::Align)?;
        if self.set.len() < 2 {
            return Err(EditError::Align);
        }
        let (tl, landed) = self.timeline.align_ride(&self.set, Some(primary), true, |tl, p| tl.align_to(primary, p, end))?; // STRIAALIGNLINKED (SR9832): linked mates ride their leader (lib.rs tail)
        self.align_land(tl, landed)
    }
    /// STRIAALIGNCLIPS: THE landing of an align (`align` and STRIAALIGNMORE's `align_here` call it): nothing when the
    /// value is unchanged, else ONE `commit`; the set follows its moved clips and the primary follows its clip when its
    /// track moved (else it stays).
    fn align_land(&mut self, tl: crate::Timeline, landed: Vec<(usize, i64)>) -> Result<(), EditError> {
        if tl == self.timeline {
            return Ok(());
        }
        let primary = self.selection;
        let keep: Vec<(usize, usize)> = self.set.iter().copied().filter(|&(t, _)| landed.iter().all(|&(u, _)| u != t)).collect();
        self.commit(tl)?; // STRIACOMMITRESULT (SR9825): the lock refusal returned
        self.set = keep;
        for &(t, a) in &landed {
            if let Some(i) = self.timeline.clip_at(t, a) {
                self.set.push((t, i));
            }
        }
        self.set.sort_unstable();
        self.set.dedup();
        self.selection = primary.map(|p| landed.iter().find(|&&(t, _)| t == p.0).and_then(|&(t, a)| self.timeline.clip_at(t, a).map(|i| (t, i))).unwrap_or(p));
        self.settle();
        Ok(())
    }
    /// STRIAALIGNCLIPS: the align words of [`EditorState::verb`]; `None` for any other word.
    fn align_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let mut w = v.split_whitespace();
        let end = match w.next() {
            Some("align-start") => false,
            Some("align-end") => true,
            Some("align-here") => return Some(match w.next() { None => self.align_here(), Some(_) => Err(EditError::AlignNone) }), // STRIAALIGNMORE (SR9325): the playhead as the anchor (file tail)
            Some("align-end-here") => return Some(match w.next() { None => self.align_end_here(), Some(_) => Err(EditError::AlignNone) }), // STRIAALIGNENDHERE (SR9348): the playhead as the end anchor (file tail)
            Some("butt") => return Some(match w.next() { None => self.butt(), Some(_) => Err(EditError::AlignNone) }), // STRIACLIPSBUTT (SR9386): each track's selected clips butted (file tail)
            _ => return None,
        };
        Some(match w.next() {
            None => self.align(end),
            Some(_) => Err(EditError::Align),
        })
    }
}
// ---- STRIAGOTOEDIT (LEDGER SR9305): the playhead to where the last edit changed the timeline (named tail block) ----
// `goto-edit` seeks to [`crate::Timeline::first_difference`] of the current timeline against the top of the undo stack
// (the timeline before the last edit), through THE one seek ([`EditorState::seek`]: no commit, no undo step, the
// document not dirtied). Refused by name: an empty undo stack (`EditError::NoUndo`), or an undo top equal to the current
// timeline (`EditError::Unchanged`). The undo stack stays private: ONE private accessor reads its top without popping.

impl EditorState {
    /// STRIAGOTOEDIT: the top of the undo stack (the timeline before the last edit), not popped.
    fn undo_top(&self) -> Option<&Timeline> {
        self.undo.last()
    }
    /// STRIAGOTOEDIT: the playhead to the first tick the last edit changed, through the one seek; the playhead it lands on.
    pub fn goto_edit(&mut self) -> Result<i64, EditError> {
        let top = self.undo_top().ok_or(EditError::NoUndo)?;
        let t = self.timeline.first_difference(top).ok_or(EditError::Unchanged)?;
        self.seek(t);
        Ok(self.playhead)
    }
    /// STRIAGOTOEDIT: the `goto-edit` word of [`EditorState::verb`]; `None` for any other word.
    fn goto_edit_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        if v != "goto-edit" {
            return None;
        }
        Some(self.goto_edit().map(drop))
    }
}
// ---- STRIAGAPWORDSKEYS (LEDGER SR9307): the gap under the playhead (named tail block) ----
// The face names the gap a gap word worked on (its note): `gap_here` reads the gap of the gap words' track (SR9289's
// `gap_track`) holding the playhead through [`crate::Timeline::gap_at`]; no commit, nothing changes.
impl EditorState {
    /// STRIAGAPWORDSKEYS: the gap `(start, end)` under the playhead on the gap words' track; `None` when there is none.
    pub fn gap_here(&self) -> Option<(i64, i64)> {
        self.timeline.gap_at(self.gap_track().ok()?, self.playhead)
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
            self.commit(tl)?; // STRIACOMMITRESULT (SR9825): the lock refusal returned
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
// ---- STRIASOURCEUSED (LEDGER SR9316): select the clips that use the primary's source range (named tail block) ----
// View-only (no `commit`: no undo step, the document is not dirtied). [`Timeline::uses_of`] lists the clips of the
// primary's source that overlap its source range (every clip of the source when `all`); more than one is selected
// through the ONE selection road (`select_many`, then `select_add` puts the primary back as the primary). A clip alone in
// its use changes nothing. Nothing selected: `EditError::NoClip`.
impl EditorState {
    /// STRIASOURCEUSED: select the clips using the primary's source range (its whole source when `all`); the count.
    pub fn used(&mut self, all: bool) -> Result<usize, EditError> {
        let (t, i) = self.selection.ok_or(EditError::NoClip)?;
        let hits = self.timeline.uses_of(t, i, all);
        if hits.len() > 1 {
            self.select_many(&hits, false);
            self.select_add(t, i)?;
        }
        Ok(hits.len())
    }
}
// ---- STRIATRANSITIONSTEPMORE (LEDGER SR9310): transition-first / transition-last select the edge of the order (named tail block) ----
// NLE-TRANSITION-STEP-KEYS. A sibling of [`EditorState::step_transition`]: the same order ([`EditorState::transitions_in_order`])
// and the same roads ([`EditorState::select_transition`], then `seek` to the cut), but the pick is the first / last key, not
// a step from an anchor. No undo step, the timeline unchanged. None on the timeline: `EditError::NoTransition`.
impl EditorState {
    /// Select the first (`last == false`) or the last transition in `(at, track)` order and seek the playhead to its cut.
    pub fn edge_transition(&mut self, last: bool) -> Result<(), EditError> {
        let all = self.transitions_in_order();
        let pick = if last { all.last().copied() } else { all.first().copied() };
        let Some((at, t, i)) = pick else { return Err(EditError::NoTransition) };
        self.select_transition(t, i)?;
        self.seek(at);
        Ok(())
    }
    /// The `transition-first` / `transition-last` words of [`EditorState::verb`]; `None` for any other word.
    fn transition_edge_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        match v {
            "transition-first" => Some(self.edge_transition(false)),
            "transition-last" => Some(self.edge_transition(true)),
            _ => None,
        }
    }
}
// ---- STRIAMARKSNUDGE (LEDGER SR9312): the export marks stepped a frame and moved to the playhead (named tail block) ----
// `in-` / `in+` / `out-` / `out+` move that export mark one tick (one frame: the time base is 1/fps), the other kept;
// `marks-here` moves BOTH so the in mark sits at the playhead with the marked length kept. Each goes through
// [`EditorState::set_marks`] (`Timeline::set_marks`, then the one commit: one undo step), so a step that would cross the
// other mark is `EditError::Marks` and one below 0 `EditError::Negative`, set_marks's own rules, nothing changed. Refused
// by name here: a stepped mark that is not set, or `marks-here` without both marks, `EditError::MarkUnset`; `marks-here`
// whose out mark would pass `Timeline::end` (the programme end; equal is kept: the out mark is exclusive),
// `EditError::MarkEnd`, never clamped.
impl EditorState {
    /// STRIAMARKSNUDGE: the `edge` export mark moved by `d` ticks, the other kept (one commit).
    pub fn step_mark(&mut self, edge: Edge, d: i64) -> Result<(), EditError> {
        let (a, b) = self.timeline.marks;
        match edge {
            Edge::In => self.set_marks((Some(a.ok_or(EditError::MarkUnset)?.saturating_add(d)), b)),
            Edge::Out => self.set_marks((a, Some(b.ok_or(EditError::MarkUnset)?.saturating_add(d)))),
        }
    }
    /// STRIAMARKSNUDGE: both export marks moved so the in mark sits at the playhead, the marked length kept (one commit).
    pub fn marks_here(&mut self) -> Result<(), EditError> {
        let (Some(a), Some(b)) = self.timeline.marks else { return Err(EditError::MarkUnset) };
        let ph = self.playhead;
        let out = ph.saturating_add(b - a);
        if out > self.timeline.end() {
            return Err(EditError::MarkEnd);
        }
        self.set_marks((Some(ph), Some(out)))
    }
    /// STRIAMARKSNUDGE: the five words of [`EditorState::verb`]; `None` for any other word.
    fn marks_step_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        Some(match v {
            "in-" => self.step_mark(Edge::In, -1),
            "in+" => self.step_mark(Edge::In, 1),
            "out-" => self.step_mark(Edge::Out, -1),
            "out+" => self.step_mark(Edge::Out, 1),
            "in--" => self.step_mark(Edge::In, -10), "in++" => self.step_mark(Edge::In, 10), "out--" => self.step_mark(Edge::Out, -10), "out++" => self.step_mark(Edge::Out, 10), // STRIAMARKSNUDGETEN (SR9338): a mark stepped ten ticks (ten frames)
            "marks-all" => self.marks_all(), // STRIAMARKSALL (SR9352): both marks set to the whole programme (file tail)
            "goto-in" => self.goto_mark(Edge::In), "goto-out" => self.goto_mark(Edge::Out), // STRIAMARKSGOTO (SR9388): the playhead to an export mark through the one seek (file tail)
            "marks-here" => self.marks_here(),
            _ => return None,
        })
    }
}
// ---- STRIAMOVETRACKS (LEDGER SR9317): the selection one track of its kind up / down (named tail block) ----
// `clips-up` / `clips-down` move every selected clip to the next track of its own kind (up: the higher number, V1 -> V2,
// the schedule's upper layer) keeping its ticks, through `Timeline::move_tracks` and the ONE `commit` (one undo step); the
// joins whose clips all moved go with them. Refused whole by the op's own name: no such track `NoTrack`, a landing spot
// taken `Overlap`, a join split by the move `Transition`, nothing selected `NoClip`. The set and the primary follow their
// clips (the rebuild is `move_set`'s; owed NLE-MOVE-RESELECT-ONE). Owed: NLE-MOVE-TRACKS-KEY (a KEYS binding, the kernel's
// `EDIT_KEYS` byte), NLE-MOVE-TRACKS-DRAG (a set drag across tracks).
impl EditorState {
    /// Move the selection one track of its kind up (`up`) or down; see the block comment.
    pub fn move_tracks(&mut self, up: bool) -> Result<(), EditError> {
        let primary = self.selection.ok_or(EditError::NoClip)?;
        let tl = self.timeline.move_tracks(&self.set, up)?;
        self.commit_moved(primary, tl, |st, (t, i)| (st.timeline.next_track(t, up).unwrap_or(t), st.timeline.tracks[t].clips[i].at))?;
        Ok(())
    }
    /// Commit `tl` (ONE undo step) and rebuild the set and the primary on their clips' landing spots: `to` maps a pick of
    /// the OLD timeline to (its landing track, its landing tick); a landing spot `clip_at` no longer finds drops the pick.
    /// Called by `move_tracks` and STRIAMOVETRACKSDRAG's `move_set_rows` (and `move_set`: NLE-MOVE-RESELECT-ONE BUILT by SR9819;
    /// `commit`'s refusal, e.g. `Locked`, is returned before the set changes).
    /// STRIARESELECTMORE (SR9839): the map front of [`EditorState::commit_landed`] (no dedup); `move_set_track` calls it too.
    fn commit_moved(&mut self, primary: (usize, usize), tl: Timeline, to: impl Fn(&EditorState, (usize, usize)) -> (usize, i64)) -> Result<(), EditError> {
        let landed: Vec<(usize, i64)> = self.set.iter().map(|&p| to(self, p)).collect();
        let p_at = to(self, primary);
        self.commit_landed(tl, &landed, Some(p_at), false)
    }
    /// STRIAMOVETRACKS: the `clips-up` / `clips-down` words of [`EditorState::verb`]; `None` for any other word.
    fn move_tracks_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        match v {
            "clips-up" => Some(self.move_tracks(true)),
            "clips-down" => Some(self.move_tracks(false)),
            _ => None,
        }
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

// ---- STRIAGOTOREDO (LEDGER SR9326): the playhead to where the next redo changes the timeline (named tail block) ----
// `goto-redo` seeks to [`crate::Timeline::first_difference`] of the current timeline against the top of the redo stack
// (the timeline the next `redo` restores), through THE one seek ([`EditorState::seek`]: no commit, no undo step, the
// redo stack untouched, the document not dirtied). Refused by name: an empty redo stack (`EditError::NoRedo`), or a redo
// top equal to the current timeline (`EditError::Unchanged`). The redo stack stays private: ONE private accessor.

impl EditorState {
    /// STRIAGOTOREDO: the top of the redo stack (the timeline the next redo restores), not popped.
    fn redo_top(&self) -> Option<&Timeline> {
        self.redo.last()
    }
    /// STRIAGOTOREDO: the playhead to the first tick the next redo would change, through the one seek; the playhead it lands on.
    pub fn goto_redo(&mut self) -> Result<i64, EditError> {
        let top = self.redo_top().ok_or(EditError::NoRedo)?;
        let t = self.timeline.first_difference(top).ok_or(EditError::Unchanged)?;
        self.seek(t);
        Ok(self.playhead)
    }
    /// STRIAGOTOREDO: the `goto-redo` word of [`EditorState::verb`]; `None` for any other word.
    fn goto_redo_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        if v != "goto-redo" {
            return None;
        }
        Some(self.goto_redo().map(drop))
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
// ---- STRIACLIPCENTER (LEDGER SR9323): the selected clip's middle to the playhead (named tail block) ----
// `clip-center` moves the PRIMARY selected clip on its own track so its middle (`at + len / 2`, floor) sits at the
// playhead, through `EditorState::move_selected` (`Timeline::move_clip`, ONE commit; a transition retargets or refuses
// `EditError::Transition`, an overlap `EditError::Overlap`, a negative `at` `EditError::Negative`, as that op does).
// Already centered: nothing commits. Refused by name: nothing selected `EditError::Center`. A set centers its primary
// and its set by the same delta through move_set (STRIACLIPCENTERMORE SR9346).
impl EditorState {
    /// STRIACLIPCENTER: the primary selected clip moved so its middle sits at `at` (the playhead, or the marks' middle), one commit (none when it
    /// already does).
    pub fn center_selected(&mut self, at: i64) -> Result<(), EditError> {
        let (track, _) = self.selection.ok_or(EditError::Center)?;
        let c = self.selected().ok_or(EditError::Center)?;
        let to = at - c.len() / 2;
        if to == c.at {
            return Ok(());
        }
        if self.set.len() > 1 { self.move_set(to - c.at) } else { self.move_selected(track, to) } // STRIACLIPCENTERMORE (SR9346): a set moves whole by the primary's delta (file tail)
    }
    /// STRIACLIPCENTER: the `clip-center` word of [`EditorState::verb`]; `None` for any other word.
    fn center_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        (v == "clip-center").then(|| self.center_selected(self.playhead)).or_else(|| self.center_marks_verb(v)) // STRIACLIPCENTERMARKS (SR9390): `clip-center-marks` centers on the marks' middle (file tail)
    }
}

// ---- STRIACLIPCENTERMARKS (LEDGER SR9390): the selection centered on the marked range's middle (named tail block) ----
// `clip-center-marks` centers the selection exactly as `clip-center` does, through the ONE `center_selected` (the set
// rule, the one commit, every refusal its own), anchored on `(in + out) / 2` of `Timeline::marks` (set_marks keeps
// in < out, both non-negative) instead of the playhead. A mark unset refuses `EditError::CenterMarks` first; marks set
// with nothing selected refuses the parent's `EditError::Center`.
impl EditorState {
    /// STRIACLIPCENTERMARKS: the `clip-center-marks` word of [`EditorState::verb`]; `None` for any other word.
    fn center_marks_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        (v == "clip-center-marks").then(|| match self.timeline.marks {
            (Some(a), Some(b)) => self.center_selected((a + b) / 2),
            _ => Err(EditError::CenterMarks),
        })
    }
}
// ---- STRIAUNDOALL (LEDGER SR9330): undo-all / redo-all walk the stack through the one dispatch (named tail block) ----
// NLE-UNDO-ALL. `undo-all` / `redo-all` walk the undo / redo stack to its far end, one step per entry, each step through
// THE dispatch's own `"undo"` / `"redo"` arm (`verb`), so `undo` / `redo` and their `settle`, and whatever folds on that
// arm, run per step. Bounded by the depth read before the walk; a step that leaves the depth unchanged ends it. No
// commit: a walk pushes no undo step (the other word walks it back). An empty stack is Ok like the bare arms (the host
// face refuses it by name).

impl EditorState {
    /// STRIAUNDOALL: step `"undo"` or `"redo"` through [`EditorState::verb`] until its stack is empty; the steps taken
    /// (0 for any other word).
    pub fn walk_all(&mut self, step: &str) -> usize {
        self.walk_until(step, None) // STRIAUNDOSAVED (SR9347): the one walk, with no stop
    }
    /// STRIAUNDOSAVED (SR9347): [`EditorState::walk_all`]'s walk, ending early once the timeline equals `stop`.
    pub fn walk_until(&mut self, step: &str, stop: Option<&Timeline>) -> usize {
        let depth = |st: &EditorState| match step {
            "undo" => st.undo_depth(),
            "redo" => st.redo_depth(),
            _ => 0,
        };
        let mut steps = 0;
        let mut d = depth(self);
        while d > 0 && stop.is_none_or(|s| self.timeline != *s) { // STRIAUNDOSAVED (SR9347): the optional stop
            let _ = self.verb(step);
            let after = depth(self);
            if after >= d {
                break;
            }
            steps += 1;
            d = after;
        }
        steps
    }
    /// STRIAUNDOALL: the `undo-all` / `redo-all` words; `None` for any other word.
    fn undo_all_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        match v {
            "undo-all" => self.walk_all("undo"),
            "redo-all" => self.walk_all("redo"),
            _ => return None,
        };
        Some(Ok(()))
    }
}
// ---- STRIAALIGNMORE (LEDGER SR9325): `align-here` through the one commit (named tail block) ----
// `align-here` rides THE verb dispatch both faces call (the parent's `align_verb`): every selected clip, the primary
// included, moves so its start sits at the playhead (`Timeline::align_here`, the parent's per-pick fold), landed by the
// parent's `align_land` (ONE `commit`, nothing when every pick already starts there). Refused by name: nothing selected
// or an extra word `EditError::AlignNone`; two picks on one track or a collision `Overlap`, a transition cut `Transition`.
impl EditorState {
    /// STRIAALIGNMORE: every selected clip's start moved to the playhead, one commit.
    pub fn align_here(&mut self) -> Result<(), EditError> {
        if self.set.is_empty() {
            return Err(EditError::AlignNone);
        }
        let ph = self.playhead; let (tl, landed) = self.timeline.align_ride(&self.set, self.selection, false, |tl, p| tl.align_here(p, ph))?; // STRIAALIGNLINKED (SR9832): linked mates ride their leader (lib.rs tail)
        self.align_land(tl, landed)
    }
}

// ---- STRIAGAPCLOSEALL (LEDGER SR9329): gap-close-all, every gap of the gap words' track in one undo step (named tail block) ----
// `gap-close-all` (an arm of SR9289's `gap_word_verb`) closes every gap of the gap words' track (`gap_track`) through
// [`crate::Timeline::close_gaps`] and ONE commit; a refusal commits nothing. `gap_count` reads how many gaps that track has
// (the face's note), no commit.
impl EditorState {
    /// STRIAGAPCLOSEALL: every gap of the gap words' track closed (one commit).
    pub fn gap_close_all(&mut self) -> Result<(), EditError> {
        let tl = self.timeline.close_all_gaps(self.gap_track()?)?;
        self.commit(tl)?; // STRIACOMMITRESULT (SR9825): the lock refusal returned
        Ok(())
    }
    /// STRIAGAPCLOSEALL: the number of gaps on the gap words' track; 0 when there is no such track.
    pub fn gap_count(&self) -> usize {
        self.gap_track().map_or(0, |t| self.timeline.track_gaps(t).len())
    }
}
// ---- STRIATRACKDUP (LEDGER SR9320): track-dup through the one commit (named tail block) ----
// `track-dup` copies the PRIMARY selected clip's track to a new track right after it (`Timeline::dup_track`) as ONE
// commit (one undo step; a refusal commits nothing). The picks (`selection`, `set`, `transition`) hold track indices
// that `settle` does not shift: every pick past the copied track moves up one, so the selection stays on the ORIGINAL
// clip. Refused by name: no selection, or an extra word, `EditError::TrackDup`; a tenth track of a kind the same.
impl EditorState {
    /// STRIATRACKDUP: the selected clip's track copied right after it, one commit; the picks keep their clips.
    pub fn dup_track(&mut self) -> Result<(), EditError> {
        let (track, _) = self.selection.ok_or(EditError::TrackDup)?;
        let tl = self.timeline.dup_track(track)?;
        self.commit_track_map(tl, TrackMap::Insert(track + 1))?; // STRIATRACKOPMAP (SR9853): hold, remap, commit, tag on one road (file tail); STRIATRACKOPLOCKPICKS (SR9847): a refusal puts the picks back; STRIACOMMITRESULT (SR9825): the lock refusal returned; STRIALOCKGUARDINDEX (SR9835): the copy is an insert after its original (file tail)
        Ok(())
    }
    /// STRIATRACKDUP: the `track-dup` word of [`EditorState::verb`]; `None` for any other word.
    fn track_dup_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let mut w = v.split_ascii_whitespace();
        if w.next() != Some("track-dup") {
            return None;
        }
        Some(match w.next() {
            None => self.dup_track(),
            Some(_) => Err(EditError::TrackDup),
        })
    }
}
// ---- STRIATRACKCLEAR (LEDGER SR9321): one track emptied through the one commit (named tail block) ----
// `track-clear` empties the primary selected clip's track, `track-clear <n>` the track at row `n` (0-based), through
// `Timeline::clear_track` as ONE commit (one undo step; nothing commits when the track is already empty). The selection is
// cleared after a commit (as `lift_selected`), so `settle` cannot hand the primary to a clip on another track and a second
// press cannot clear a different one. Refused by name: no selection and no row, a row word that is not a number, or an
// extra word `EditError::TrackClear`; a row past the tracks `EditError::NoTrack`.
impl EditorState {
    /// STRIATRACKCLEAR: track `track` (or the primary selection's track) emptied, one commit; none when nothing changes.
    pub fn clear_track(&mut self, track: Option<usize>) -> Result<(), EditError> {
        self.clear_track_span(track, i64::MIN, i64::MAX) // STRIATRACKCLEARSIDE (SR9359): the whole tick range (file tail)
    }
    /// STRIATRACKCLEAR: the `track-clear [<row>]` word of [`EditorState::verb`]; `None` for any other word.
    fn track_clear_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        self.track_clear_span_verb(v) // STRIATRACKCLEARSIDE (SR9359): `track-clear` and its two side words (file tail)
    }
}

// ---- STRIATRACKCLEARSIDE (LEDGER SR9359): the track-clear words through one span and the one commit (named tail block) ----
// `track-clear [<row>]` clears the whole track, `track-clear-after [<row>]` every clip on it that STARTS at or after the
// playhead, `track-clear-before [<row>]` every clip that ENDS at or before it (a clip spanning the playhead stays whole),
// all through `Timeline::clear_track_span` as ONE commit (none when nothing goes), then the selection cleared (indices shift).
// The target and the refusals are SR9321's: bare = the primary selection's track (none: `EditError::TrackClear`), `<n>` =
// row n (past the end: `EditError::NoTrack`), a row word that is not a number or an extra word `EditError::TrackClear`.
impl EditorState {
    /// STRIATRACKCLEARSIDE: on track `track` (or the primary selection's track) the clips wholly inside `lo..=hi` cleared,
    /// one commit; none when nothing changes.
    pub fn clear_track_span(&mut self, track: Option<usize>, lo: i64, hi: i64) -> Result<(), EditError> {
        let track = match track {
            Some(t) => t,
            None => self.selection.ok_or(EditError::TrackClear)?.0,
        };
        let tl = self.timeline.clear_track_span(track, lo, hi)?;
        if tl != self.timeline {
            self.commit(tl)?; // STRIACOMMITRESULT (SR9825): the lock refusal returned
            self.deselect();
        }
        Ok(())
    }
    /// STRIATRACKCLEARSIDE: the `track-clear` / `track-clear-after` / `track-clear-before` `[<row>]` words of
    /// [`EditorState::verb`]; `None` for any other word.
    fn track_clear_span_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let mut w = v.split_ascii_whitespace();
        let ph = self.playhead;
        let (lo, hi) = match w.next() {
            Some("track-clear") => (i64::MIN, i64::MAX),
            Some("track-clear-after") => (ph, i64::MAX),
            Some("track-clear-before") => (i64::MIN, ph),
            Some("track-clear-marks") => match self.timeline.marks { (Some(a), Some(b)) => (a, b), m => return Some(Err(EditError::no_marks(m))) }, // STRIATRACKCLEARMARKS (SR9380): the clips wholly between the in and out export marks; a missing mark refused by name
            Some("track-cut-marks") => match self.timeline.marks { (Some(a), Some(b)) => (a, b), m => return Some(Err(EditError::no_marks(m))) }, // STRIATRACKCUTMARKS (SR9407): the marked span removed and closed on the one track (file tail); a missing mark refused by name
            _ => return None,
        };
        let cut_split = split_arg(v); let mut w = w.filter(move |a| !(cut_split && *a == "split")); Some(match (w.next(), w.next()) { // STRIATRACKCUTSPLIT (SR9435): `split` is not a row for `track-cut-marks` (file tail)
            (None, _) => self.track_span_word(v, None, lo, hi), // STRIATRACKCUTMARKS (SR9407): `track-cut-marks` cuts, the rest clear (file tail)
            (Some(n), None) => match n.parse::<usize>() {
                Ok(t) => self.track_span_word(v, Some(t), lo, hi), // STRIATRACKCUTMARKS (SR9407): `track-cut-marks` cuts, the rest clear (file tail)
                Err(_) => Err(EditError::TrackClear),
            },
            _ => Err(EditError::TrackClear),
        })
    }
}

// ---- STRIAMARKERSNOTE (LEDGER SR9342): the markers note (named tail block) ----
// The face word `markers` (a view word: no commit) words the timeline's markers once, here: `markers: <n>, previous <tc>,
// next <tc>` (previous the last marker strictly before the playhead through `Timeline::marker_before`, next the first
// strictly after through SR894's one target list `jump_targets`, past the end included; each part left out when there is
// none), `markers: none`; every tc through `jump_tc`.

impl EditorState {
    /// STRIAMARKERSNOTE (SR9342): the markers' count and the nearest previous / next marker around the playhead.
    pub fn markers_note(&self) -> alloc::string::String {
        let n = self.timeline.markers.len();
        if n == 0 {
            return alloc::string::String::from("markers: none");
        }
        let ph = self.playhead;
        let mut s = alloc::format!("markers: {n}");
        let (p, x) = self.markers_around(ph.saturating_sub(1)); // STRIAMARKBETWEENMARKERS (SR9376): the two reads are ONE fn
        if let Some(p) = p {
            s.push_str(&alloc::format!(", previous {}", jump_tc(&self.timeline, p)));
        }
        if let Some(x) = x {
            s.push_str(&alloc::format!(", next {}", jump_tc(&self.timeline, x)));
        }
        s
    }
    /// STRIAMARKBETWEENMARKERS (SR9376): the tick of the last marker at or before `upto` (the note passes playhead - 1,
    /// `mark-markers` the playhead) and the first marker strictly after the playhead (past the end included).
    fn markers_around(&self, upto: i64) -> (Option<i64>, Option<i64>) {
        let ph = self.playhead;
        (self.timeline.marker_before(upto).map(|m| m.at), self.jump_targets(Jump::Marker).into_iter().find(|&x| x > ph))
    }
}

#[cfg(test)]
mod striamarkersnote_tests {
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
    fn striamarkersnote_note() {
        let mut st = state();
        assert_eq!(st.markers_note(), "markers: none");
        st.timeline = st.timeline.mark(0, "A").unwrap();
        assert_eq!(st.markers_note(), "markers: 1", "a marker at the playhead is neither previous nor next");
        st.timeline = st.timeline.mark(5, "B").unwrap().mark(20, "C").unwrap().mark(50, "Late").unwrap();
        assert_eq!(st.markers_note(), "markers: 4, next 00:00:00:05");
        st.seek(12);
        assert_eq!(st.markers_note(), "markers: 4, previous 00:00:00:05, next 00:00:00:20");
        st.seek(20);
        assert_eq!(st.markers_note(), "markers: 4, previous 00:00:00:05, next 00:00:02:00", "a marker past the end is named as next");
        st.timeline = st.timeline.unmark(50).unwrap();
        assert_eq!(st.markers_note(), "markers: 3, previous 00:00:00:05");
        st.timeline.tb = crate::Timebase { num: 1001, den: 30000 };
        assert_eq!(st.markers_note(), "markers: 3, previous 5");
        assert!(!st.undo(), "a note is not an undo step");
    }
}

// ---- STRIAMOVETRACKSDRAG (LEDGER SR9339): a set drag across tracks (named tail block) ----
// [`crate::view::Drag::finish`] hands a set drag here with the press row `from` and the release row `to` (a row of the
// primary's kind, [`crate::view::Drag::update`]). Same row: [`EditorState::move_set`], unchanged. Else every pick steps
// |track_number(to) - track_number(from)| tracks of its OWN kind (up: the higher number) through the parent's
// `Timeline::move_tracks`, once per row step on one working value, then the tick delta through `move_riding`
// (`Timeline::move_rows`), ONE `commit`; the set and the primary follow (`commit_moved`). The preview
// ([`crate::view::Drag::shown`]) is this same result. Refused whole by the op's name (`NoTrack`, `Overlap`, `Transition`,
// `Negative`); the faces put it on the message row as every drag refusal. NLE-MOVE-TRACKS-HOP built by SR9400: the steps
// and the delta are ONE transaction (`Timeline::move_hop`), so an in-between row or a spot freed by the delta never refuses.
impl EditorState {
    /// Move the set from row `from` to row `to` (tracks of one kind) and by `delta` ticks; see the block comment.
    pub fn move_set_rows(&mut self, from: usize, to: usize, delta: i64) -> Result<(), EditError> {
        if from == to {
            return self.move_set(delta);
        }
        let primary = self.selection.ok_or(EditError::NoClip)?;
        let tl0 = &self.timeline;
        if tl0.tracks.get(from).map(|t| t.kind) != tl0.tracks.get(to).map(|t| t.kind) {
            return Err(EditError::NoTrack);
        }
        let (a, b) = (tl0.track_number(from).ok_or(EditError::NoTrack)?, tl0.track_number(to).ok_or(EditError::NoTrack)?);
        let (up, steps) = (b > a, a.abs_diff(b));
        let tl = self.timeline.move_rows(&self.set, steps, up, delta)?;
        self.commit_moved(primary, tl, |st, (t, i)| (st.timeline.nth_track(t, steps, up).unwrap_or(t), st.timeline.tracks[t].clips[i].at + delta))?;
        Ok(())
    }
}
// ---- STRIAALIGNENDHERE (LEDGER SR9348): `align-end-here` through the one commit (named tail block) ----
// `align-end-here` rides THE verb dispatch both faces call (the parent's `align_verb`): every selected clip, the primary
// included, moves so its END sits at the playhead (`Timeline::align_end_here`, the parent's per-pick fold), landed by
// the parent's `align_land` (ONE `commit`, nothing when every pick already ends there). Refused by name: nothing
// selected or an extra word `EditError::AlignNone`; a start below 0 `Negative`; two picks on one track or a collision
// `Overlap`, a transition cut `Transition`.
impl EditorState {
    /// STRIAALIGNENDHERE: every selected clip's end moved to the playhead, one commit.
    pub fn align_end_here(&mut self) -> Result<(), EditError> {
        if self.set.is_empty() {
            return Err(EditError::AlignNone);
        }
        let ph = self.playhead; let (tl, landed) = self.timeline.align_ride(&self.set, self.selection, false, |tl, p| tl.align_end_here(p, ph))?; // STRIAALIGNLINKED (SR9832): linked mates ride their leader (lib.rs tail)
        self.align_land(tl, landed)
    }
}
// ---- STRIAMARKSALL (LEDGER SR9352): the export marks set to the whole programme (named tail block) ----
// `marks-all` sets the in mark to 0 and the out mark to `Timeline::end` (the programme end; the out mark is exclusive)
// through [`EditorState::set_marks`], the one marks road: one undo step, none when the marks already hold that span. A
// programme with no clips (end 0) is refused by name, `EditError::EmptyProgramme`, before set_marks would answer `Marks`.
impl EditorState {
    /// STRIAMARKSALL: both export marks set to the whole programme, `0 .. Timeline::end` (one commit).
    pub fn marks_all(&mut self) -> Result<(), EditError> {
        let end = self.timeline.end();
        if end <= 0 {
            return Err(EditError::EmptyProgramme);
        }
        self.set_marks((Some(0), Some(end)))
    }
}
// ---- STRIAUNDOSAVED (LEDGER SR9347): whether the undo stack holds a timeline (named tail block) ----
// NLE-UNDO-TO-SAVED. The host face's `undo-saved` asks how far back the saved timeline sits before it walks
// (`walk_until`); the undo stack is private, so this is its one read.

impl EditorState {
    /// STRIAUNDOSAVED: the undo steps back to the nearest undo entry equal to `tl`; `None` when no entry holds it.
    pub fn undo_holds(&self, tl: &Timeline) -> Option<usize> {
        Self::stack_holds(&self.undo, tl) // STRIAUNDOSAVEDREDO (SR9392): the one stack scan, shared with redo_holds (file tail)
    }
}

// ---- STRIAUNDOSAVEDREDO (LEDGER SR9392): whether the redo stack holds a timeline; the one stack scan (named tail block) ----
// NLE-UNDO-SAVED-REDO. The host face's `redo-saved` asks how far forward the saved timeline sits before it walks
// (`walk_until("redo", ..)`); `undo_holds` and `redo_holds` share ONE scan over the stack they name (the top is last).

impl EditorState {
    /// STRIAUNDOSAVEDREDO: the steps from the top of `stack` to its nearest entry equal to `tl`; `None` when none is.
    fn stack_holds(stack: &[Timeline], tl: &Timeline) -> Option<usize> {
        stack.iter().rev().position(|t| t == tl).map(|i| i + 1)
    }
    /// STRIAUNDOSAVEDREDO: the redo steps forward to the nearest redo entry equal to `tl`; `None` when no entry holds it.
    pub fn redo_holds(&self, tl: &Timeline) -> Option<usize> {
        Self::stack_holds(&self.redo, tl)
    }
}
// ---- STRIAMARKERSTEP (LEDGER SR9343): marker-left / marker-right move the playhead's marker one tick (named tail block) ----
// `marker-left` / `marker-right` move the marker AT the playhead one tick earlier / later (`Timeline::move_marker`, lib.rs
// tail: name, colour, length and tick order kept) and the playhead with it (`seek`): ONE commit (one undo step, dirty).
// Refused with no commit: no marker at the playhead, a marker already at the new tick (`EditError::Marker`), below 0
// (`EditError::Negative`), past `timeline.end()` where the playhead cannot follow (`EditError::Marker`). Neither word is
// SR835's `marker_word` (no whitespace after `mark`), SR984's `marker_style_word` (first word not `marker`) or SR894's
// `jump_word`. STRIAMARKERMOVE (SR9385): `marker-move <tick>` moves it to the named tick (a plain non-negative integer;
// anything else `EditError::Marker`), the two step words being the targets `playhead - 1` / `playhead + 1`.

/// STRIAMARKERSTEP (SR9343): the target tick of a marker step word with the playhead at `ph`: `marker-left` `ph - 1`,
/// `marker-right` `ph + 1`; STRIAMARKERMOVE (SR9385): `marker-move <tick>` the tick (ASCII digits), `Some(None)` for a
/// missing / extra / malformed tick; `None` for any other word.
pub fn marker_step_word(v: &str, ph: i64, fps: Option<u32>) -> Option<Option<i64>> {
    let mut w = v.split_ascii_whitespace();
    match (w.next()?, w.next(), w.next()) {
        ("marker-left", None, _) => Some(Some(ph.saturating_sub(1))),
        ("marker-right", None, _) => Some(Some(ph.saturating_add(1))),
        ("marker-move", Some(t), None) => Some(marker_move_tick(t, fps)),
        ("marker-move", _, _) => Some(None),
        _ => None,
    }
}

impl EditorState {
    /// STRIAMARKERSTEP (SR9343): the marker at the playhead moved to tick `to` and the playhead with it: ONE commit.
    /// Refused (no commit): no marker there or one already at the new tick (`Marker`), below 0 (`Negative`), past
    /// `timeline.end()` (`Marker`).
    pub fn step_marker(&mut self, to: i64) -> Result<(), EditError> {
        let tl = self.timeline.move_marker(self.playhead, to)?;
        if to > self.timeline.end().max(0) {
            return Err(EditError::Marker);
        }
        self.commit(tl)?; // STRIACOMMITRESULT (SR9825): the lock refusal returned
        self.seek(to);
        Ok(())
    }
    /// STRIAMARKERSTEP (SR9343): the marker step words of [`EditorState::verb`]; `None` for any other word.
    fn marker_step_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let to = marker_step_word(v, self.playhead, self.timeline.fps())?;
        Some(to.ok_or(EditError::Marker).and_then(|to| self.step_marker(to)))
    }
}

#[cfg(test)]
mod striamarkerstep_tests {
    use super::*;
    use crate::Kind;

    fn state() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 35, 0)];
        EditorState::new(tl.mark(12, "M1").unwrap().mark(14, "M2").unwrap())
    }

    /// STRIAMARKERSTEP M3: the words parse; no other parser takes them.
    #[test]
    fn striamarkerstep_words() {
        assert_eq!((marker_step_word(" marker-left ", 12, Some(25)), marker_step_word("marker-right", 12, Some(25))), (Some(Some(11)), Some(Some(13))));
        for v in ["marker-", "marker+", "marker left", "marker-up", "mark"] {
            assert_eq!(marker_step_word(v, 12, Some(25)), None, "{v}");
        }
        for v in ["marker-left", "marker-right"] {
            assert_eq!(marker_word(v), None, "{v}");
            assert_eq!(marker_style_word(v), None, "{v}");
            assert_eq!(jump_word(v), None, "{v}");
        }
    }

    /// STRIAMARKERSTEP M3: each step is ONE commit, keeps the marker's name / colour / length, and the playhead follows;
    /// one undo puts the marker back.
    #[test]
    fn striamarkerstep_step_is_one_commit_and_the_playhead_follows() {
        let mut st = state();
        st.seek(12);
        assert_eq!(st.verb("marker colour green"), Some(Ok(())));
        let d = st.undo_depth();
        assert_eq!(st.verb("marker-right"), Some(Ok(())));
        assert_eq!((st.playhead, st.undo_depth()), (13, d + 1));
        let m = st.timeline.marker_at(13).expect("M1 at 13");
        assert_eq!((m.name.as_str(), m.colour, m.len), ("M1", 3, 0));
        assert!(st.timeline.marker_at(12).is_none());
        assert_eq!(st.verb("marker-left"), Some(Ok(())));
        assert_eq!(st.verb("marker-left"), Some(Ok(())));
        assert_eq!((st.playhead, st.timeline.markers[0].at), (11, 11));
        assert!(st.undo());
        assert_eq!(st.timeline.markers[0].at, 12, "one undo step per move");
    }

    /// STRIAMARKERSTEP M3: no marker at the playhead, onto another marker, below 0 and past the end refuse by name with
    /// the timeline, the playhead and the undo depth unchanged.
    #[test]
    fn striamarkerstep_refusals_change_nothing() {
        let mut st = state();
        let tl0 = st.timeline.clone();
        st.seek(13);
        assert_eq!(st.verb("marker-right"), Some(Err(EditError::Marker)), "no marker at 13");
        st.seek(12);
        assert_eq!(st.verb("marker-right"), Some(Ok(())));
        assert_eq!(st.verb("marker-right"), Some(Err(EditError::Marker)), "M2 is at 14");
        assert_eq!((st.playhead, st.undo_depth()), (13, 1));
        st.timeline = tl0.mark(0, "Z").unwrap().mark(35, "E").unwrap();
        let (tl1, depth) = (st.timeline.clone(), st.undo_depth());
        st.seek(0);
        assert_eq!(st.verb("marker-left"), Some(Err(EditError::Negative)));
        st.seek(35);
        assert_eq!(st.verb("marker-right"), Some(Err(EditError::Marker)), "past the end (35)");
        assert_eq!((st.timeline.clone(), st.playhead, st.undo_depth()), (tl1, 35, depth));
    }
}
// ---- STRIAMARKTRACK (LEDGER SR9353): the export marks set to one track's span through the one marks commit (named tail block) ----
// `mark-track` sets the in / out marks to the span of every clip on ONE track (the first start, the last end): the primary
// selection's track, or with nothing selected the HIGHEST video track (the precedence `schedule::top` gives the picture).
// ONE [`EditorState::set_marks`] (one undo step; the same marks again commit nothing). Refused by name
// (`EditError::NoClip`, the parent words' error): no video track, or an empty track.
impl EditorState {
    /// The export marks set to the span of the primary selection's track, else the highest video track (one commit).
    pub fn mark_track(&mut self) -> Result<(), EditError> {
        let t = match self.selection {
            Some((t, _)) => t,
            None => self.timeline.tracks.iter().rposition(|tr| tr.kind == crate::Kind::Video).ok_or(EditError::NoClip)?,
        };
        let n = self.timeline.tracks.get(t).map_or(0, |tr| tr.clips.len());
        let picks: Vec<(usize, usize)> = (0..n).map(|i| (t, i)).collect();
        let (a, b) = span(&self.timeline, &picks).ok_or(EditError::NoClip)?;
        self.set_marks((Some(a), Some(b)))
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
// ---- STRIASOURCEPURGE (LEDGER SR9350): `purge-unused` through the one commit (named tail block) ----
// [`crate::Timeline::purge_unused`] drops the sources no clip plays (ids kept) as ONE `commit` (one undo step; no clip
// moves, so the selection is kept). Nothing unused: `EditError::NothingUnused`, nothing committed.
impl EditorState {
    /// STRIASOURCEPURGE: remove the sources no clip plays; the number removed.
    pub fn purge_unused(&mut self) -> Result<usize, EditError> {
        let tl = self.timeline.purge_unused()?;
        let n = self.timeline.sources.len() - tl.sources.len();
        self.commit(tl)?; // STRIACOMMITRESULT (SR9825): the lock refusal returned
        Ok(n)
    }
    /// STRIASOURCEPURGE: the `purge-unused` word of [`EditorState::verb`]; `None` for any other word.
    fn purge_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        if v != "purge-unused" {
            return None;
        }
        Some(self.purge_unused().map(|_| ()))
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
// ---- STRIAGAPCLOSETRACKS (LEDGER SR9351): gap-close-tracks, every gap on every track in one undo step (named tail block) ----
// `gap-close-tracks` (an arm of SR9289's `gap_word_verb`) closes every gap of every track through
// [`crate::Timeline::close_gaps_tracks`] and ONE commit; a refusal (`Gap`, `Transition`, `Pairing`, ...) commits nothing.
// `gap_tally` reads the gaps and the tracks holding one (the face's note), no commit.
impl EditorState {
    /// STRIAGAPCLOSETRACKS: every gap of every track closed (one commit).
    pub fn gap_close_tracks(&mut self) -> Result<(), EditError> {
        let tl = self.timeline.close_gaps_tracks()?;
        self.commit(tl)?; // STRIACOMMITRESULT (SR9825): the lock refusal returned
        Ok(())
    }
    /// STRIAGAPCLOSETRACKS: `(gaps, tracks)`: the number of gaps on all tracks and of tracks with at least one gap.
    pub fn gap_tally(&self) -> (usize, usize) {
        (0..self.timeline.tracks.len()).map(|t| self.timeline.track_gaps(t).len()).filter(|&n| n > 0).fold((0, 0), |(g, m), n| (g + n, m + 1))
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
        self.fill_set(Edge::Out, false) // STRIAFILLGAPPARTIAL (SR9498): the bare word fills whole gaps only
    }
    /// STRIACLIPFILLGAP: the `fill-gap` word of [`EditorState::verb`]; `None` for any other word.
    fn fill_gap_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        if let Some((w, e, true)) = fill_gaps_args(v) { return Some(if w.starts_with("fill-gaps") { self.fill_gaps_with(e, true).map(|_| ()) } else { self.fill_set(e, true) }); } match v { "fill-gap" => Some(self.fill_set(Edge::Out, false)), "fill-gap-before" => Some(self.fill_set(Edge::In, false)), "fill-gaps" => Some(self.fill_gaps().map(|_| ())), "fill-gaps-before" => Some(self.fill_gaps_on(Edge::In).map(|_| ())), _ => None } // STRIAFILLGAPPARTIAL (SR9498): `fill-gap partial` / `fill-gap-before partial` through `fill_set`'s partial mode (file tail); STRIAFILLGAPSPARTIAL (SR9470): `fill-gaps partial` / `fill-gaps-before partial` the clamped walk (file tail); STRIAFILLGAPSBEFORE (SR9446): `fill-gaps-before` the in-edge walk; STRIAFILLGAPSALL (SR9420): `fill-gaps` over the selection's track (file tail)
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
    pub fn fill_set(&mut self, edge: Edge, partial: bool) -> Result<(), EditError> { // STRIAFILLGAPPARTIAL (SR9498): `partial` passed to the ONE `fill_step` (file tail)
        self.selection.ok_or(EditError::NoClip)?;
        let mut tl = self.timeline.clone();
        for pick in crate::picks_desc(&self.timeline, &self.set)? {
            tl = fill_step(&tl, pick, edge, partial)?; // STRIAFILLGAPPARTIAL (SR9498): the single-clip words pass their mode; STRIAFILLGAPSPARTIAL (SR9470)
        }
        self.commit(tl)?; // STRIACOMMITRESULT (SR9825): the lock refusal returned
        Ok(())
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
    let (edge, gap) = fill_src_delta(c, edge, gap)?; // STRIAFILLGAPRATE (SR9845): the timeline gap as the source ticks covering it, the source edge on a reversed clip (file tail)
    match edge {
        Edge::Out => tl.trim_out(t, i, c.src_out + gap),
        Edge::In => tl.trim_in(t, i, c.src_in - gap),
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
            self.commit(tl)?; // STRIACOMMITRESULT (SR9825): the lock refusal returned
        }
        Ok(())
    }
    /// STRIAATTRSCLIP: the `attrs-copy` / `attrs-paste` words of [`EditorState::verb`]; `None` for any other word.
    fn attrs_clip_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let mut w = v.split_ascii_whitespace();
        match w.next() {
            Some("attrs-copy") => Some(if w.next().is_none() { self.attrs_copy() } else { Err(EditError::Attrs) }),
            Some("attrs") => Some(if w.next().is_none() { self.attrs_show() } else { Err(EditError::Attrs) }), // STRIAATTRSSHOW (SR9403): the values note, no edit (file tail)
            Some("select-same-attrs") => Some(match crate::MatchAttrs::word(w.next(), w.next()) { Some(f) => self.select_same_attrs(f), None => Err(EditError::Attrs) }), // STRIASELECTSAMEFAMILY (SR9503): the family through the one word table (file tail); STRIASELECTSAMEATTRS (SR9480): the primary and every clip with its values, no edit (file tail)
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

// ---- STRIAGAPCLOSESYNC (LEDGER SR9375): gap-close-sync, the spans empty on every track in one undo step (named tail block) ----
// `gap-close-sync` (an arm of SR9289's `gap_word_verb`) closes every span empty on every track through
// [`crate::Timeline::close_common_gaps`] and ONE commit; a refusal (`Gap`, `Transition`, `Pairing`, ...) commits nothing.
impl EditorState {
    /// STRIAGAPCLOSESYNC: every span empty on every track closed, sync kept (one commit).
    pub fn gap_close_sync(&mut self) -> Result<(), EditError> {
        let tl = self.timeline.close_common_gaps()?;
        self.commit(tl)?; // STRIACOMMITRESULT (SR9825): the lock refusal returned
        Ok(())
    }
}
// ---- STRIAMARKBETWEENMARKERS (LEDGER SR9376): `mark-markers` sets the export marks to the span between markers (named tail block) ----
// `mark-markers` sets the in / out export marks to the span from the last marker at or before the playhead to the first
// marker after it (SR9342's two reads, through `markers_around`); a missing side falls back to 0 / `timeline.end()`. ONE
// commit through THE marks road `set_marks` (none when unchanged). Refused: no marker at all (`EditError::Marker`), an empty
// span (`set_marks`' own `EditError::Marks`).

impl EditorState {
    /// STRIAMARKBETWEENMARKERS (SR9376): the export marks to the span between the markers around the playhead.
    pub fn mark_markers(&mut self) -> Result<(), EditError> {
        if self.timeline.markers.is_empty() {
            return Err(EditError::Marker);
        }
        let (p, n) = self.markers_around(self.playhead);
        let end = self.timeline.end();
        self.set_marks((Some(p.unwrap_or(0)), Some(n.unwrap_or(end))))
    }
    /// The `mark-markers` word of [`EditorState::verb`]; `None` for any other word.
    fn mark_markers_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        (v.trim() == "mark-markers").then(|| self.mark_markers())
    }
}

#[cfg(test)]
mod striamarkbetweenmarkers_tests {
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
    fn striamarkbetweenmarkers_span() {
        let mut st = state();
        assert_eq!(st.verb("mark-markers"), Some(Err(EditError::Marker)), "no marker at all");
        assert_eq!(st.undo_depth(), 0);
        st.timeline = st.timeline.mark(5, "A").unwrap().mark(20, "B").unwrap();
        st.seek(12);
        assert_eq!(st.verb("mark-markers"), Some(Ok(())));
        assert_eq!(st.timeline.marks, (Some(5), Some(20)));
        assert_eq!(st.undo_depth(), 1);
        assert_eq!(st.verb(" mark-markers "), Some(Ok(())));
        assert_eq!(st.undo_depth(), 1, "unchanged marks commit nothing");
        st.seek(20);
        assert_eq!(st.verb("mark-markers"), Some(Ok(())));
        assert_eq!(st.timeline.marks, (Some(20), Some(35)), "a marker at the playhead opens the span; no next: the end");
        st.seek(3);
        assert_eq!(st.verb("mark-markers"), Some(Ok(())));
        assert_eq!(st.timeline.marks, (Some(0), Some(5)), "no previous: tick 0");
        assert!(st.undo());
        assert_eq!(st.timeline.marks, (Some(20), Some(35)));
        let mut st = state();
        st.timeline = st.timeline.mark(35, "End").unwrap();
        st.seek(35);
        let before = st.timeline.marks;
        assert_eq!(st.verb("mark-markers"), Some(Err(EditError::Marks)), "an empty span");
        assert_eq!(st.timeline.marks, before);
        assert_eq!(st.undo_depth(), 0);
    }
}
// ---- STRIACLIPSTOTRACK (LEDGER SR9381): the selection onto a named track (named tail block) ----
// `clips-to <label>` (`V2`, `A1`: the EDL's own channel grammar, `edl::channel`) moves the selection so the PRIMARY clip
// lands on the named track of its kind, every other selected clip moving the same number of tracks of its OWN kind,
// through STRIAMOVETRACKSDRAG's `move_set_rows` with no tick delta (ONE `commit`). The label is read back through
// `Timeline::track_number`. Refused whole before any change: nothing selected `NoClip`; a bare word, a label the grammar
// refuses or one naming no track `NoTrack`; a label of the other kind `NoTrack` (the parent's check); the primary's own
// track `SameTrack`. Owed: NLE-MOVE-TRACKS-TO-KEY (a key or picker that sends it), NLE-MOVE-TRACKS-TO-KERNEL (a kernel
// `EDIT_KEYS` byte).
impl EditorState {
    /// Move the selection so the primary clip lands on the track named `label`; see the block comment.
    pub fn clips_to(&mut self, label: &str) -> Result<(), EditError> {
        let primary = self.selection.ok_or(EditError::NoClip)?;
        let (k, n) = edl::channel(label).ok_or(EditError::NoTrack)?;
        let tl = &self.timeline;
        let to = (0..tl.tracks.len()).find(|&t| tl.tracks[t].kind == k && tl.track_number(t) == Some(n)).ok_or(EditError::NoTrack)?;
        if to == primary.0 {
            return Err(EditError::SameTrack);
        }
        self.move_set_rows(primary.0, to, 0)
    }
    /// STRIACLIPSTOTRACK: the `clips-to <label>` word of [`EditorState::verb`]; `None` for any other word.
    fn clips_to_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let mut w = v.split_ascii_whitespace();
        if w.next() != Some("clips-to") {
            return None;
        }
        Some(match (w.next(), w.next()) {
            (Some(l), None) => self.clips_to(l),
            _ => Err(EditError::NoTrack),
        })
    }
}
// ---- STRIAMARKERMOVE (LEDGER SR9385): marker-move <tick> (named tail block) ----
// `marker-move <tick>` is a case of SR9343's `marker_step_word` / `step_marker` (above): the tests only.

#[cfg(test)]
mod striamarkermove_tests {
    use super::*;
    use crate::Kind;

    fn state() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 35, 0)];
        EditorState::new(tl.mark(12, "M1").unwrap().mark(14, "M2").unwrap())
    }

    /// STRIAMARKERMOVE M3: the tick parses as plain digits; anything else after the word is taken as malformed; no other
    /// parser takes the word.
    #[test]
    fn striamarkermove_word_parses_the_tick() {
        assert_eq!(marker_step_word(" marker-move 20 ", 12, Some(25)), Some(Some(20)));
        assert_eq!(marker_step_word("marker-move 0", 12, Some(25)), Some(Some(0)));
        for v in ["marker-move", "marker-move x", "marker-move -3", "marker-move 1.5", "marker-move 2 3", "marker-move 99999999999999999999"] {
            assert_eq!(marker_step_word(v, 12, Some(25)), Some(None), "{v}");
        }
        assert_eq!(marker_step_word("marker-left 3", 12, Some(25)), None);
        for v in ["marker-move 20", "marker-move x"] {
            assert_eq!(marker_word(v), None, "{v}");
            assert_eq!(marker_style_word(v), None, "{v}");
            assert_eq!(jump_word(v), None, "{v}");
        }
    }

    /// STRIAMARKERMOVE M3: the move is ONE commit, keeps the marker's fields, the playhead follows; one undo puts it back.
    #[test]
    fn striamarkermove_moves_marker_and_playhead_one_commit() {
        let mut st = state();
        st.seek(12);
        let d = st.undo_depth();
        assert_eq!(st.verb("marker-move 20"), Some(Ok(())));
        assert_eq!((st.playhead, st.undo_depth()), (20, d + 1));
        assert_eq!(st.timeline.marker_at(20).map(|m| m.name.as_str()), Some("M1"));
        assert!(st.timeline.marker_at(12).is_none());
        assert_eq!(st.timeline.markers.iter().map(|m| m.at).collect::<Vec<_>>(), alloc::vec![14, 20]);
        assert!(st.undo());
        assert_eq!(st.timeline.marker_at(12).map(|m| m.name.as_str()), Some("M1"), "one undo step");
    }

    /// STRIAMARKERMOVE M3: a malformed tick, no marker at the playhead, a taken tick, the same tick and past the end refuse
    /// with `Marker`; nothing changes.
    #[test]
    fn striamarkermove_refusals_change_nothing() {
        let mut st = state();
        st.seek(12);
        let (tl, depth) = (st.timeline.clone(), st.undo_depth());
        for v in ["marker-move x", "marker-move", "marker-move 14", "marker-move 12", "marker-move 36"] {
            assert_eq!(st.verb(v), Some(Err(EditError::Marker)), "{v}");
            assert_eq!((st.timeline.clone(), st.playhead, st.undo_depth()), (tl.clone(), 12, depth), "{v}");
        }
        st.seek(13);
        assert_eq!(st.verb("marker-move 20"), Some(Err(EditError::Marker)), "no marker at 13");
        assert_eq!(st.undo_depth(), depth);
    }
}
// ---- STRIASOURCEUSEDNEXT (LEDGER SR9387): step to the next / previous clip of the primary's source (named tail block) ----
// View-only (no `commit`: no undo step, the document is not dirtied). [`crate::Timeline::uses_of`] with `all` lists every
// clip of the primary's source; ordered by start tick then track, the entry after (`forward`) or before the primary is
// selected through the ONE selection road (`select`) and the playhead seeks to its start. No wrap: no such entry is
// `Ok(None)` and nothing changes. Nothing selected: `EditError::NoClip`.
impl EditorState {
    /// STRIASOURCEUSEDNEXT: select the next / previous clip of the primary's source and seek to its start; the clip picked.
    pub fn used_step(&mut self, forward: bool) -> Result<Option<(usize, usize)>, EditError> {
        let (t, i) = self.selection.ok_or(EditError::NoClip)?;
        let mut hits = self.timeline.uses_of(t, i, true);
        hits.sort_by_key(|&(ht, hi)| (self.timeline.tracks[ht].clips[hi].at, ht));
        let k = hits.iter().position(|&h| h == (t, i)).ok_or(EditError::NoClip)?;
        let next = if forward { hits.get(k + 1).copied() } else { k.checked_sub(1).and_then(|j| hits.get(j).copied()) };
        if let Some((nt, ni)) = next {
            self.select(nt, ni)?;
            let at = self.timeline.tracks[nt].clips[ni].at;
            self.seek(at);
        }
        Ok(next)
    }
}
// ---- STRIACLIPSBUTT (LEDGER SR9386): `butt` through the one commit (named tail block) ----
// `butt` rides THE verb dispatch both faces call (the parent's `align_verb`): on every track holding two or more
// selected clips, each later one moves so its start meets the end of the selected clip before it
// (`Timeline::butt`, the parent's per-pick fold), landed by the parent's `align_land` (ONE `commit`, nothing when the
// clips already butt). Refused by name: no track with two selected clips or an extra word `EditError::AlignNone`; an
// unselected clip between two selected ones, or a collision, `Overlap`; a transition cut `Transition`.
impl EditorState {
    /// STRIACLIPSBUTT: each track's selected clips butted against the one before, one commit.
    pub fn butt(&mut self) -> Result<(), EditError> {
        let sel = self.selection; let (tl, landed) = self.timeline.align_ride(&self.set, sel, false, |tl, p| tl.butt(p, sel.map(|(t, i)| (t, self.timeline.tracks.get(t).and_then(|r| r.clips.get(i)).and_then(|c| tl.clip_at(t, c.at)).unwrap_or(i)))))?; // STRIAALIGNLINKED (SR9832): linked mates ride their leader (lib.rs tail); STRIAALIGNLEADAHEAD (SR9886): sel found by position (lib.rs tail)
        self.align_land(tl, landed)
    }
}
// ---- STRIAMARKSGOTO (LEDGER SR9388): the playhead to an export mark (named tail block) ----
// `goto-in` / `goto-out` seek the playhead to the in / out export mark through [`EditorState::seek`], the one seek road: no
// commit, no undo step, the marks untouched, the document not dirtied. An unset mark is refused by name,
// `EditError::MarkUnset`, the playhead kept. `Timeline::set_marks` never clamps, so a mark past the programme end seeks to
// the end, as every seek clamps (the face note says so).
impl EditorState {
    /// STRIAMARKSGOTO: the playhead to the `edge` export mark (clamped to the programme as every seek is); no commit.
    pub fn goto_mark(&mut self, edge: Edge) -> Result<(), EditError> {
        let (a, b) = self.timeline.marks;
        let m = match edge {
            Edge::In => a,
            Edge::Out => b,
        };
        self.seek(m.ok_or(EditError::MarkUnset)?);
        Ok(())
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
// ---- STRIALINKNOTE (LEDGER SR9394): the count of linked clips in the selection (named tail block) ----
// The host face's link note (`<word>: <n> clip(s) selected, <g> linked`) reads g here: the selected clips whose
// `Clip::group` is nonzero, the one field `unlink_selected` reads too (no second link rule, no walk of `mates`).
impl EditorState {
    /// STRIALINKNOTE: how many clips of the set belong to a link group (0 with nothing selected).
    pub fn linked_count(&self) -> usize {
        self.set.iter().filter(|&&(t, i)| self.timeline.tracks.get(t).and_then(|tr| tr.clips.get(i)).is_some_and(|c| c.group != 0)).count()
    }
}

// ---- STRIAMARKERMOVETC (LEDGER SR9401): marker-move takes a timecode (named tail block) ----
// `marker-move <arg>` (SR9385's arm of `marker_step_word`, above) reads its argument here: a plain non-negative tick
// (ASCII digits, the parent's rule moved here), or `HH:MM:SS:FF` through THE one timecode parser `edl::parse_tc` at the
// timeline's integer fps (`Timeline::fps`, passed in by both callers). A non-integral time base has no timecode: the
// timecode form is refused there (`None`, `EditError::Marker`) and the tick form kept.

/// STRIAMARKERMOVETC (SR9401): the tick a `marker-move` argument names: digits -> the tick, `HH:MM:SS:FF` -> its ticks
/// at `fps` (none without an integer fps); `None` for anything else.
pub(crate) fn marker_move_tick(t: &str, fps: Option<u32>) -> Option<i64> {
    if !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit()) {
        t.parse::<i64>().ok()
    } else if t.contains(':') {
        fps.and_then(|f| edl::parse_tc(t, f, 0).ok())
    } else {
        None
    }
}

#[cfg(test)]
mod striamarkermovetc_tests {
    use super::*;
    use crate::Kind;

    fn state(tl: Timeline) -> EditorState {
        let mut tl = tl;
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 35, 0)];
        EditorState::new(tl.mark(12, "M1").unwrap().mark(14, "M2").unwrap())
    }

    /// STRIAMARKERMOVETC M3: a timecode parses at the fps through `edl::parse_tc`; a bad one, drop frame, a short one or
    /// one with no integer fps is malformed (`Some(None)`); the tick form is kept.
    #[test]
    fn striamarkermovetc_word_parses_a_timecode() {
        assert_eq!(marker_step_word("marker-move 00:00:00:20", 12, Some(25)), Some(Some(20)));
        assert_eq!(marker_step_word("marker-move 00:00:01:00", 12, Some(25)), Some(Some(25)));
        for v in ["marker-move 00:00:00:25", "marker-move 00:00:60:00", "marker-move 00;00;00;20", "marker-move 0:0:0", "marker-move 00:00:x:00"] {
            assert_eq!(marker_step_word(v, 12, Some(25)), Some(None), "{v}");
        }
        assert_eq!(marker_step_word("marker-move 00:00:00:20", 12, None), Some(None), "no integer fps, no timecode");
        assert_eq!(marker_step_word("marker-move 20", 12, None), Some(Some(20)), "the tick form needs no fps");
    }

    /// STRIAMARKERMOVETC M3: a timecode move is ONE commit, the playhead follows; one undo puts it back.
    #[test]
    fn striamarkermovetc_timecode_moves_marker_one_commit() {
        let mut st = state(Timeline::new(25));
        st.seek(12);
        let d = st.undo_depth();
        assert_eq!(st.verb("marker-move 00:00:00:20"), Some(Ok(())));
        assert_eq!((st.playhead, st.undo_depth()), (20, d + 1));
        assert_eq!(st.timeline.marker_at(20).map(|m| m.name.as_str()), Some("M1"));
        assert!(st.undo());
        assert_eq!(st.timeline.marker_at(12).map(|m| m.name.as_str()), Some("M1"), "one undo step");
    }

    /// STRIAMARKERMOVETC M3: with a non-integral time base the timecode form refuses with nothing changed; the tick form
    /// still moves.
    #[test]
    fn striamarkermovetc_no_fps_refuses_tc_keeps_tick() {
        let mut tl = Timeline::new(25);
        tl.tb = crate::Timebase { num: 1001, den: 30000 };
        let mut st = state(tl);
        assert_eq!(st.timeline.fps(), None);
        st.seek(12);
        let (tl, depth) = (st.timeline.clone(), st.undo_depth());
        assert_eq!(st.verb("marker-move 00:00:00:20"), Some(Err(EditError::Marker)));
        assert_eq!((st.timeline.clone(), st.playhead, st.undo_depth()), (tl, 12, depth));
        assert_eq!(st.verb("marker-move 20"), Some(Ok(())));
        assert_eq!(st.playhead, 20);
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
        // NOSEL-VERBS-ALL NV3 (LEDGER SR1391): with nothing selected `attrs` read the clip under the playhead (kind 3, lent for
        // the word and given back): the note shows THAT clip's values, read from what the word acted on
        let (track, i) = self.selection.or(match &self.acted { Some(Acted::Clip { at, .. }) => Some(*at), _ => None })?;
        let c = self.timeline.tracks.get(track)?.clips.get(i)?;
        let video = self.timeline.tracks.get(track)?.kind == crate::Kind::Video;
        let mut s = self.attrs_show_set(c.attrs(), video); // STRIAATTRSSHOWSET (SR9430): the set's head when more than one clip is selected (file tail)
        if let Some(v) = self.attrs {
            s.push_str(" · slot: ");
            s.push_str(&v.text(true));
        }
        Some(s)
    }
}
// ---- STRIATRACKCUTMARKS (LEDGER SR9407): track-cut-marks through the one commit (named tail block) ----
// `track-cut-marks [<row>]` removes the clips wholly between the in and out export marks on one track AND closes the span
// (`Timeline::cut_track_span`) as ONE commit (none when nothing changes), then the selection cleared (indices shift). SR9359's
// word fn owns the row form and SR9380's marks arm the `NoMarks` refusal; it routes this word here by its first word. The
// target and the refusals are SR9321's: bare = the primary selection's track (none: `EditError::TrackClear`), `<n>` = row n.
// Other tracks are not moved: sync with them is the user's choice, as the one-track words already are.
impl EditorState {
    /// STRIATRACKCUTMARKS: on track `track` (or the primary selection's track) the clips wholly inside `lo..=hi` removed and
    /// the span closed, one commit; none when nothing changes.
    pub fn cut_track_span(&mut self, track: Option<usize>, lo: i64, hi: i64) -> Result<(), EditError> {
        self.track_span_with(track, |tl, t| tl.cut_track_span(t, lo, hi)) // STRIATRACKCUTSPLIT (SR9435): the one target + commit shape (file tail)
    }
    /// STRIATRACKCUTMARKS: the span op of SR9359's word fn: `track-cut-marks` cuts, every other track-clear word clears.
    fn track_span_word(&mut self, v: &str, track: Option<usize>, lo: i64, hi: i64) -> Result<(), EditError> {
        if v.split_ascii_whitespace().next() == Some("track-cut-marks") {
            if split_arg(v) { self.cut_track_span_split(track, lo, hi) } else { self.cut_track_span(track, lo, hi) } // STRIATRACKCUTSPLIT (SR9435): `split` cuts a straddler at the mark first (file tail)
        } else {
            self.clear_track_span(track, lo, hi)
        }
    }
}

// ---- STRIATRACKCUTSPLIT (LEDGER SR9435): track-cut-marks split through the one commit (named tail block) ----
// `track-cut-marks split [<row>]` (or `<row> split`) cuts a clip straddling the in or out mark at the mark through THE split
// op, then removes and closes the span (`Timeline::cut_track_span_split`), as ONE commit. Without `split` the word is
// SR9407's (Straddle refusal kept). `track_span_with` is THE target + commit + deselect shape both cut words call: bare =
// the primary selection's track (none: `EditError::TrackClear`), `<n>` = row n; no commit when nothing changes.
impl EditorState {
    /// STRIATRACKCUTSPLIT: on track `track` (or the primary selection's track) the straddlers split at `lo` / `hi`, the
    /// clips wholly inside removed and the span closed, one commit; none when nothing changes.
    pub fn cut_track_span_split(&mut self, track: Option<usize>, lo: i64, hi: i64) -> Result<(), EditError> {
        self.track_span_with(track, |tl, t| tl.cut_track_span_split(t, lo, hi))
    }
    /// STRIATRACKCUTSPLIT: the target rule, `op` on the timeline, one `commit` when it changed, then the selection cleared.
    fn track_span_with(&mut self, track: Option<usize>, op: impl FnOnce(&Timeline, usize) -> Result<Timeline, EditError>) -> Result<(), EditError> {
        let track = match track {
            Some(t) => t,
            None => self.selection.ok_or(EditError::TrackClear)?.0,
        };
        let tl = op(&self.timeline, track)?;
        if tl != self.timeline {
            self.commit(tl)?; // STRIACOMMITRESULT (SR9825): the lock refusal returned
            self.deselect();
        }
        Ok(())
    }
}

/// STRIATRACKCUTSPLIT: the first word is `track-cut-marks` and a later word is `split` (before or after the row).
fn split_arg(v: &str) -> bool {
    let mut w = v.split_ascii_whitespace();
    w.next() == Some("track-cut-marks") && w.any(|a| a == "split")
}
// ---- STRIAGAPSNOTE (LEDGER SR9416): the gap words' track, read-only (named tail block) ----
// The face's `gaps` note names the track the gap words work on: `gap_words_track` exposes SR9289's private `gap_track`
// (the primary selected clip's track, else the top video track; none: `EditError::NoTrack`). No commit, nothing changes.
impl EditorState {
    /// STRIAGAPSNOTE: the track the gap words work on (SR9289's `gap_track`), read-only.
    pub fn gap_words_track(&self) -> Result<usize, EditError> {
        self.gap_track()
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
        self.commit(tl)?; // STRIACOMMITRESULT (SR9825): the lock refusal returned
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
        // NOSEL-VERBS-ALL NV3 (LEDGER SR1391): with nothing selected the track of the clip under the playhead (`fill-gaps` is a
        // track word, the seat's Q2), lent HERE too because the host face calls this walk directly for its count note: one rule
        // on both roads (`verb` lends the clip first, so this branch is the host's), the acted clip named as `nosel` names it
        let lent = match self.selection {
            Some(_) => None,
            None => Some(self.acting_clip(NoSel::Track(Aim::Either))?),
        };
        let (t, _) = self.selection.or(lent).ok_or(EditError::NoClip)?;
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
        self.commit(tl)?; // STRIACOMMITRESULT (SR9825): the lock refusal returned
        if let Some(at) = lent {
            self.acted = Some(Acted::Clip { at, mates: Vec::new() }); // NOSEL-VERBS-ALL NV3 (SR1391): the note names the clip it went through
        }
        Ok((filled, parts, skipped)) // STRIAFILLGAPSPARTIAL (SR9470): the part count
    }
}

/// STRIAFILLGAPSALL: the note for a `fill-gaps` that filled `filled` gaps and skipped `skipped`.
pub fn fill_gaps_note(word: &str, filled: usize, skipped: usize) -> alloc::string::String { // STRIAFILLGAPSBEFORE (SR9446): the note names its word
    let skip = if skipped > 0 { alloc::format!(", {skipped} skipped") } else { alloc::string::String::new() };
    alloc::format!("{word}: {filled} gap{} filled{skip}", if filled == 1 { "" } else { "s" })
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
            return Err(EditError::no_marks(self.timeline.marks));
        };
        let ats: Vec<i64> = self.timeline.markers.iter().filter(|m| marker_side(m, a, b) == Some(inside)).map(|m| m.at).collect(); // STRIAMARKERKEEPMARKS (SR9479): inside or outside; STRIAMARKERMARKSRANGES (SR9495): a range marker by its whole span, a straddler on neither side (file tail)
        if ats.is_empty() {
            return Err(EditError::Marker);
        }
        let mut tl = self.timeline.clone();
        for &at in &ats {
            tl = tl.unmark(at).ok_or(EditError::Marker)?;
        }
        self.commit(tl)?; // STRIACOMMITRESULT (SR9825): the lock refusal returned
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
        assert_eq!(s.marker_clear_marks(), Err(EditError::NoMarks(crate::Unmarked::Both)));
        s.set_marks((Some(5), None)).unwrap();
        let depth = s.undo_depth();
        assert_eq!(s.marker_clear_marks(), Err(EditError::NoMarks(crate::Unmarked::Out)));
        assert_eq!(s.undo_depth(), depth);
        s.set_marks((Some(5), Some(15))).unwrap();
        assert_eq!(s.marker_clear_marks(), Ok(1));
        assert!(s.timeline.marker_at(10).is_none() && s.timeline.marker_at(0).is_some());
        assert!(!marker_clear_marks_word("marker-clear") && marker_clear_marks_word(" marker-clear-marks "));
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

// ---- STRIASELECTMARKERCLIPS (LEDGER SR9463): select-at-markers selects every clip starting on a marker (named tail block) ----
// A view word's editor fn (no commit: no undo step, the document not dirtied; NOT an `EditorState::verb` arm, so the kernel
// Player is untouched): every clip, on every track, whose `at` is a marker's tick is selected. The markers come from THE
// one marker list `jump_targets(Jump::Marker)` (ascending, so a binary search), the set from THE one set builder
// `select_many(picks, false)` (as `select_all`; the primary is the first pick, track then clip order). Refused, the
// selection kept: no marker `EditError::Marker`, no clip starting on one `EditError::NoClip` (the host face words both).

impl EditorState {
    /// STRIASELECTMARKERCLIPS (SR9463): select every clip that starts exactly on a marker; the count selected.
    pub fn select_at_markers(&mut self) -> Result<usize, EditError> {
        let t = self.jump_targets(Jump::Marker);
        if t.is_empty() {
            return Err(EditError::Marker);
        }
        let mut picks = Vec::new();
        for (k, tr) in self.timeline.tracks.iter().enumerate() {
            for (i, c) in tr.clips.iter().enumerate() {
                if t.binary_search(&c.at).is_ok() {
                    picks.push((k, i));
                }
            }
        }
        if picks.is_empty() {
            return Err(EditError::NoClip);
        }
        self.select_many(&picks, false);
        Ok(picks.len())
    }
}

#[cfg(test)]
mod striaselectmarkerclips_tests {
    use super::*;
    use crate::Kind;

    /// Two tracks of the synth cut list (A 13..23 at 0, B 0..10 at 10, A 23..33 at 25).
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

    /// The clips starting on a marker, on every track, become the set (the primary the first); nothing is committed.
    #[test]
    fn striaselectmarkerclips_selects_clips_on_markers() {
        let mut st = state();
        st.timeline = st.timeline.mark(10, "M1").unwrap().mark(25, "M2").unwrap();
        let tl = st.timeline.clone();
        assert_eq!(st.select_at_markers(), Ok(4));
        assert_eq!(st.set, alloc::vec![(0, 1), (0, 2), (1, 1), (1, 2)]);
        assert_eq!(st.selection, Some((0, 1)));
        assert_eq!((st.timeline.clone(), st.undo_depth(), st.playhead), (tl, 0, 0));
    }

    /// No marker, or no clip starting on one, refuses by name and keeps the selection.
    #[test]
    fn striaselectmarkerclips_refusals_keep_the_selection() {
        let mut st = state();
        st.select(1, 0).unwrap();
        assert_eq!(st.select_at_markers(), Err(EditError::Marker));
        st.timeline = st.timeline.mark(12, "M1").unwrap();
        assert_eq!(st.select_at_markers(), Err(EditError::NoClip));
        assert_eq!((st.selection, st.set.clone(), st.undo_depth()), (Some((1, 0)), alloc::vec![(1, 0)], 0));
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
    /// A bare word or a bad step (STRIAMARKEREVERYTC SR9489: seconds outside [`MARKER_EVERY_SECS`], a step under 1 tick
    /// or over 600 seconds, a timecode `edl::parse_tc` refuses).
    Step,
    /// The time base is not `1/fps`: no step form maps to whole ticks.
    NoRate,
    /// No range marked and nothing on the timeline.
    Empty,
    /// More than [`MARKER_EVERY_MAX`] markers would be added (the count).
    TooMany(usize),
}

/// STRIAMARKEREVERY (SR9459): `marker-every [<step>]`: `None` for any other word; `Some(Some(step))` for exactly one
/// argument (STRIAMARKEREVERYTC SR9489: [`EveryStep`] — a timecode when it holds `:` or `;`, `<n>f` frames for n >= 1,
/// else whole seconds in [`MARKER_EVERY_SECS`]); `Some(None)` for a bare word or a bad argument.
pub fn marker_every_word(v: &str) -> Option<Option<EveryStep<'_>>> {
    let mut w = v.split_ascii_whitespace();
    if w.next() != Some("marker-every") {
        return None;
    }
    Some(match (w.next(), w.next()) {
        (Some(n), None) if n.contains([':', ';']) => Some(EveryStep::Tc(n)),
        (Some(n), None) if n.ends_with('f') => n[..n.len() - 1].parse::<u32>().ok().filter(|k| *k >= 1).map(EveryStep::Frames),
        (Some(n), None) => n.parse::<u32>().ok().filter(|n| MARKER_EVERY_SECS.contains(n)).map(EveryStep::Secs),
        _ => None,
    })
}

impl EditorState {
    /// STRIAMARKEREVERY (SR9459): the grid of `marker-every <step>`: every step's ticks (STRIAMARKEREVERYTC SR9489:
    /// [`EveryStep::ticks`]) over the export range when both marks are set, else over `0..end`, ascending (ticks already
    /// marked included: [`Self::mark_starts`] skips them). Refused: `None` or a bad step, no whole frame rate, an empty
    /// range, more than [`MARKER_EVERY_MAX`] to add.
    pub fn marker_every_ticks(&self, step: Option<EveryStep>) -> Result<Vec<i64>, MarkerEvery> {
        let step = step.ok_or(MarkerEvery::Step)?;
        let fps = self.timeline.fps().ok_or(MarkerEvery::NoRate)?;
        let step = step.ticks(fps)?;
        let (start, end) = match self.timeline.marks {
            (Some(i), Some(o)) => (i, o),
            _ => (0, self.timeline.end()),
        };
        if end <= start {
            return Err(MarkerEvery::Empty);
        }
        let grid = ((end - start + step - 1) / step) as usize;
        let marked = self.timeline.markers.iter().filter(|m| m.at >= start && m.at < end && (m.at - start) % step == 0).count();
        let add = grid.saturating_sub(marked);
        if add > MARKER_EVERY_MAX {
            return Err(MarkerEvery::TooMany(add));
        }
        Ok((0..grid as i64).map(|k| start + k * step).collect())
    }
    /// STRIAMARKEREVERY (SR9459): a marker every `step` through [`Self::marker_every_ticks`] and THE mark loop
    /// [`Self::mark_starts`]: ONE commit, the count added. A plan refusal or nothing to add is `Marker`, no commit.
    pub fn marker_every(&mut self, step: Option<EveryStep>) -> Result<usize, EditError> {
        let grid = self.marker_every_ticks(step).map_err(|_| EditError::Marker)?;
        self.mark_starts(&grid)
    }
    /// STRIAMARKEREVERY (SR9459): the word of [`EditorState::verb`]; `None` for any other word.
    fn marker_every_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let step = marker_every_word(v)?;
        Some(self.marker_every(step).map(|_| ()))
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
        assert_eq!(s.marker_every_ticks(Some(EveryStep::Secs(1))), Ok(alloc::vec![0, 25]));
        s.timeline = s.timeline.mark(25, "Keep").unwrap();
        assert_eq!(s.verb("marker-every 1"), Some(Ok(())));
        let got: Vec<(i64, &str)> = s.timeline.markers.iter().map(|m| (m.at, m.name.as_str())).collect();
        assert_eq!(got, alloc::vec![(0, "M1"), (25, "Keep")]);
        assert_eq!(s.undo_depth(), 1);
        assert_eq!(s.verb("marker-every 1"), Some(Err(EditError::Marker)));
        assert_eq!(s.undo_depth(), 1, "a refusal commits nothing");
        s.timeline.marks = (Some(5), Some(50));
        assert_eq!(s.marker_every_ticks(Some(EveryStep::Secs(1))), Ok(alloc::vec![5, 30]));
        assert_eq!(s.marker_every(Some(EveryStep::Secs(1))), Ok(2));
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
        assert_eq!(marker_every_word(" marker-every 10 "), Some(Some(EveryStep::Secs(10))));
        assert_eq!(marker_every_word("marker-every 600"), Some(Some(EveryStep::Secs(600))));
        for bad in ["marker-every 0", "marker-every 601", "marker-every x", "marker-every 5 6", "marker-every -1"] {
            assert_eq!(marker_every_word(bad), Some(None), "{bad}");
        }
        assert_eq!(marker_every_word("marker-everyone"), None);
        assert_eq!(marker_every_word("marker-every5"), None);
        let mut s = st(50);
        assert_eq!(s.marker_every_ticks(None), Err(MarkerEvery::Step));
        assert_eq!(s.verb("marker-every"), Some(Err(EditError::Marker)));
        let mut e = EditorState::new(Timeline::new(25));
        assert_eq!(e.marker_every_ticks(Some(EveryStep::Secs(1))), Err(MarkerEvery::Empty));
        assert_eq!(e.marker_every(Some(EveryStep::Secs(1))), Err(EditError::Marker));
        assert_eq!(e.undo_depth(), 0);
        s.timeline.tb = Timebase { num: 1001, den: 30000 };
        assert_eq!(s.marker_every_ticks(Some(EveryStep::Secs(1))), Err(MarkerEvery::NoRate));
        assert_eq!(s.undo_depth(), 0);
        let mut big = st(12550);
        assert_eq!(big.marker_every_ticks(Some(EveryStep::Secs(1))), Err(MarkerEvery::TooMany(502)));
        big.timeline = big.timeline.mark(0, "A").unwrap().mark(25, "B").unwrap();
        assert_eq!(big.marker_every_ticks(Some(EveryStep::Secs(1))).map(|g| g.len()), Ok(502), "500 to add passes the cap");
        assert_eq!(big.marker_every_ticks(Some(EveryStep::Secs(600))), Ok(alloc::vec![0]));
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
        assert_eq!(s.marker_keep_marks(), Err(EditError::NoMarks(crate::Unmarked::Both)));
        s.set_marks((None, Some(15))).unwrap();
        let depth = s.undo_depth();
        assert_eq!(s.marker_keep_marks(), Err(EditError::NoMarks(crate::Unmarked::In)));
        assert_eq!(s.undo_depth(), depth);
        s.set_marks((Some(0), Some(30))).unwrap();
        assert_eq!(s.marker_keep_marks(), Ok(1));
        assert!(s.timeline.marker_at(30).is_none() && s.timeline.marker_at(0).is_some());
        assert_eq!(s.marker_clear_marks(), Ok(3));
        assert!(s.timeline.markers.is_empty());
        assert!(!marker_keep_marks_word("marker-keep") && marker_keep_marks_word(" marker-keep-marks "));
    }
}

// ---- STRIAMARKEREVERYTC (LEDGER SR9489): marker-every takes its step as seconds, frames or a timecode (named tail block) ----
// `marker-every 10` (whole seconds), `marker-every 12f` (frames: ticks on a whole-rate timeline) or `marker-every
// 00:00:02:12` (a timecode through THE core's one parser `edl::parse_tc`): SR9459's word fn returns the [`EveryStep`] and
// its plan fn turns it into ticks by [`EveryStep::ticks`]; a step of 1 tick up to 600 seconds, the 500 cap unchanged; a
// timeline with no whole frame rate refuses every form. The one refusal text names all three forms.

/// STRIAMARKEREVERYTC (SR9489): the refusal for a bare word or a bad step, naming all three forms.
pub const MARKER_EVERY_FORMS: &str = "give a step as whole seconds (10), frames (12f) or a timecode (00:00:02:12), from 1 frame to 600 seconds";

/// STRIAMARKEREVERYTC (SR9489): the step of `marker-every` with its unit, as [`marker_every_word`] reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EveryStep<'a> {
    /// Whole seconds in [`MARKER_EVERY_SECS`].
    Secs(u32),
    /// Frames (>= 1), written `<n>f`.
    Frames(u32),
    /// A timecode `HH:MM:SS:FF`, parsed against the timeline's rate by `edl::parse_tc`.
    Tc(&'a str),
}

impl core::fmt::Display for EveryStep<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            EveryStep::Secs(n) => write!(f, "{n}"),
            EveryStep::Frames(n) => write!(f, "{n}f"),
            EveryStep::Tc(s) => f.write_str(s),
        }
    }
}

impl EveryStep<'_> {
    /// STRIAMARKEREVERYTC (SR9489): the step in ticks at `fps` (frames are ticks); `Step` for a timecode `edl::parse_tc`
    /// refuses or a step outside 1 tick ..= 600 seconds.
    pub fn ticks(&self, fps: u32) -> Result<i64, MarkerEvery> {
        let t = match *self {
            EveryStep::Secs(n) => i64::from(n) * i64::from(fps),
            EveryStep::Frames(n) => i64::from(n),
            EveryStep::Tc(s) => edl::parse_tc(s, fps, 0).map_err(|_| MarkerEvery::Step)?,
        };
        if t < 1 || t > 600 * i64::from(fps) {
            return Err(MarkerEvery::Step);
        }
        Ok(t)
    }
    /// STRIAMARKEREVERYTC (SR9489): the tick wording of the nothing-to-add refusal: `10-second` for seconds, the step as
    /// written for frames and a timecode (`12f`, `00:00:02:12`).
    pub fn unit_label(&self) -> alloc::string::String {
        use alloc::string::ToString;
        match self {
            EveryStep::Secs(n) => alloc::format!("{n}-second"),
            other => other.to_string(),
        }
    }
}

#[cfg(test)]
mod striamarkereverytc_tests {
    use super::*;
    use crate::{Clip, Kind, Timebase, Timeline};

    fn st(len: i64) -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", len + 10);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, len, 0)];
        EditorState::new(tl)
    }

    /// STRIAMARKEREVERYTC M3: the word reads the three forms; `0f` and a bare `f` are bad; a timecode is kept as written.
    #[test]
    fn striamarkereverytc_word_forms() {
        assert_eq!(marker_every_word("marker-every 12f"), Some(Some(EveryStep::Frames(12))));
        assert_eq!(marker_every_word("marker-every 1f"), Some(Some(EveryStep::Frames(1))));
        assert_eq!(marker_every_word("marker-every 00:00:02:12"), Some(Some(EveryStep::Tc("00:00:02:12"))));
        assert_eq!(marker_every_word("marker-every 10"), Some(Some(EveryStep::Secs(10))));
        for bad in ["marker-every 0f", "marker-every f", "marker-every -3f", "marker-every 12F"] {
            assert_eq!(marker_every_word(bad), Some(None), "{bad}");
        }
        assert_eq!(alloc::format!("{}", EveryStep::Frames(12)), "12f");
        assert_eq!(EveryStep::Secs(10).unit_label(), "10-second");
        assert_eq!(EveryStep::Tc("00:00:02:12").unit_label(), "00:00:02:12");
    }

    /// STRIAMARKEREVERYTC M3: each form into ticks at 25 fps, the 1-tick and 600-second limits, a refused timecode, no
    /// rate refuses frames and timecodes, and the word marks in ONE commit.
    #[test]
    fn striamarkereverytc_ticks_and_limits() {
        assert_eq!(EveryStep::Frames(12).ticks(25), Ok(12));
        assert_eq!(EveryStep::Tc("00:00:01:00").ticks(25), EveryStep::Secs(1).ticks(25));
        assert_eq!(EveryStep::Tc("00:00:02:12").ticks(25), Ok(62));
        assert_eq!(EveryStep::Tc("00:10:00:00").ticks(25), Ok(15000));
        for bad in ["00:00:00:00", "00:00:00:25", "00;00;01;00", "00:10:00:01", "1:2"] {
            assert_eq!(EveryStep::Tc(bad).ticks(25), Err(MarkerEvery::Step), "{bad}");
        }
        assert_eq!(EveryStep::Frames(15001).ticks(25), Err(MarkerEvery::Step));
        assert_eq!(EveryStep::Frames(15000).ticks(25), Ok(15000));
        let mut s = st(50);
        assert_eq!(s.marker_every_ticks(Some(EveryStep::Frames(12))), Ok(alloc::vec![0, 12, 24, 36, 48]));
        assert_eq!(s.marker_every_ticks(Some(EveryStep::Tc("00:00:01:00"))), Ok(alloc::vec![0, 25]));
        assert_eq!(s.marker_every_ticks(Some(EveryStep::Tc("00:00:00:25"))), Err(MarkerEvery::Step));
        assert_eq!(s.verb("marker-every 12f"), Some(Ok(())));
        assert_eq!(s.timeline.markers.len(), 5);
        assert_eq!(s.undo_depth(), 1);
        assert_eq!(s.verb("marker-every 00:00:00:10"), Some(Ok(())));
        assert_eq!(s.undo_depth(), 2);
        assert_eq!(s.verb("marker-every 0f"), Some(Err(EditError::Marker)));
        assert_eq!(s.undo_depth(), 2, "a refusal commits nothing");
        s.timeline.tb = Timebase { num: 1001, den: 30000 };
        assert_eq!(s.marker_every_ticks(Some(EveryStep::Frames(12))), Err(MarkerEvery::NoRate));
        assert_eq!(s.marker_every_ticks(Some(EveryStep::Tc("00:00:01:00"))), Err(MarkerEvery::NoRate));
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
    if c.rate_q16 != 0x1_0000 || c.reverse { return fill_room_rated(tl, c, edge, gap); } // STRIAFILLGAPPARTIALRATE (SR9849): a rated or reversed clip's room in timeline ticks on its flipped source edge (file tail)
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
        (w, _, arg) => Some(alloc::format!("{w}: '{arg}' is not partial")),
    }
}

impl EditorState {
    /// STRIAFILLGAPSPARTIAL: the parent's walk without `partial`; `(filled, skipped)` as SR9420 / SR9446 return it.
    pub fn fill_gaps_on(&mut self, edge: Edge) -> Result<(usize, usize), EditError> {
        self.fill_gaps_with(edge, false).map(|(f, _, s)| (f, s))
    }
}

/// STRIAFILLGAPSPARTIAL: [`fill_gaps_note`] with `, <k> part(s) filled` after the whole fills; `parts == 0` reads as it.
pub fn fill_gaps_note_parts(word: &str, filled: usize, parts: usize, skipped: usize) -> alloc::string::String {
    let note = fill_gaps_note(word, filled, skipped);
    if parts == 0 {
        return note;
    }
    let at = note.find(" filled").map_or(note.len(), |i| i + " filled".len());
    alloc::format!("{}, {parts} part{} filled{}", &note[..at], if parts == 1 { "" } else { "s" }, &note[at..])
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
        self.commit(tl)?; // STRIACOMMITRESULT (SR9825): the lock refusal returned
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
// ---- STRIASELECTSAMEATTRS (LEDGER SR9480): select every clip whose values equal the primary's (named tail block) ----
// NLE-SELECT-SAME-ATTRS. `select-same-attrs` (through the parent chain's `attrs_clip_verb`) walks every clip in track then
// index order and keeps those whose values equal the primary selected clip's under [`attrs_differ`], the one field-by-field
// test `attrs_show_which` also calls (gain and fades always, opacity and points only between two video clips). The set
// becomes the primary plus the matches through the one select road (`select`, then `select_many` additive, which keeps the
// primary). No commit: no undo step, not dirty. Refused by name: nothing selected (or an extra word) `EditError::Attrs`; no
// other clip matching `EditError::SameAttrs`, the selection left as it is.
impl EditorState {
    /// STRIASELECTSAMEATTRS: select the primary and every clip whose values equal its values (see the block comment).
    pub fn select_same_attrs(&mut self, f: crate::MatchAttrs) -> Result<(), EditError> { // STRIASELECTSAMEFAMILY (SR9503): the family (bare = `MatchAttrs::ALL`)
        let (pt, pi) = self.selection.ok_or(EditError::NoClip)?; // NOSEL-VERBS-ALL NV2 (SR1390, the seat's Q4): nothing selected is the Need refusal (was `Attrs`, a text about attrs-copy)
        let p = self.selected().ok_or(EditError::Attrs)?.attrs();
        let video = self.timeline.tracks.get(pt).is_some_and(|tr| tr.kind == crate::Kind::Video);
        let mut picks = Vec::new();
        for (t, tr) in self.timeline.tracks.iter().enumerate() {
            let both = video && tr.kind == crate::Kind::Video;
            for (i, c) in tr.clips.iter().enumerate() {
                if (t, i) != (pt, pi) && same_in(f, attrs_differ(p, c.attrs(), both), both) { // STRIASELECTSAMEFAMILY (SR9503): the family's flags (file tail)
                    picks.push((t, i));
                }
            }
        }
        if picks.is_empty() {
            return Err(same_refusal(f)); // STRIASELECTSAMEFAMILY (SR9503): the refusal names the family (file tail)
        }
        self.select(pt, pi)?;
        self.select_many(&picks, true);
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
// ---- STRIASELECTHEREKIND (LEDGER SR9496): select-here video|audio, the walk filtered by track kind (named tail block) ----
// NLE-SELECT-HERE-KIND. `select-here video` / `select-here audio` select only the clips under the playhead on tracks of
// that kind: the picks of THE one walk `Timeline::clips_at` (SR9481) through ONE filter on the track kind, set through
// THE select-set road `select_many` (a linked pick still brings its mates, of either kind: owed
// NLE-SELECT-HERE-KIND-ALONE); the primary is the first pick. `None` is the bare `select-here` (every kind). A selection
// word: no commit, no undo step. Refused `NoClip` with no clip of that kind under the playhead (selection kept),
// `NotKind` for any other argument.
impl EditorState {
    /// STRIASELECTHEREKIND: the clips under the playhead on `kind`'s tracks (every track for `None`) selected.
    pub fn select_here_kind(&mut self, kind: Option<crate::Kind>) -> Result<(), EditError> {
        let tl = &self.timeline;
        let picks: Vec<(usize, usize)> =
            tl.clips_at(self.playhead).into_iter().filter(|&(t, _)| kind.map_or(true, |k| tl.tracks[t].kind == k)).collect();
        let first = *picks.first().ok_or(EditError::NoClip)?;
        self.select_many(&picks, false);
        self.selection = Some(first);
        Ok(())
    }
    /// The `select-here <arg>` words of [`EditorState::verb`]; `None` for any other word (the bare word included).
    fn select_here_kind_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        Some(match v.strip_prefix("select-here ")?.trim() {
            "" => self.select_here_kind(None),
            "video" => self.select_here_kind(Some(crate::Kind::Video)),
            "audio" => self.select_here_kind(Some(crate::Kind::Audio)),
            _ => Err(EditError::NotKind),
        })
    }
}

// ---- STRIAMARKERRENUMBER (LEDGER SR9494): marker-renumber renames the auto-named markers M1, M2, .. in time order (named tail block) ----
// An auto-named marker carries a name of the exact form `M<digits>` (the form THE naming rule `Timeline::marker_name`
// makes; `M0` / `M07` count). `marker-renumber` renames them `M1`, `M2`, .. in tick order, hand-named markers left alone,
// every rename on ONE working value and ONE `commit`. No hand-named marker can carry an `M<n>` name (any such name is
// auto-named by the form), so no number needs skipping and there is no skip filter. `marker_renamed` is SR895's rename op
// `Timeline::rename_marker` (NLE-MARKER-RENUMBER-RENAMEOP, SR9944): the name only, tick, colour and length kept; the plan
// lists only names that change, so the op's same-name `None` never fires here. Refused by
// name: no marker, or no name to change, `EditError::Marker` with no commit (the host face words them). The kernel Player
// binds no key to this word.

/// STRIAMARKERRENUMBER (SR9494): `name` is auto-named (`M` then one or more ASCII digits, nothing else).
pub fn marker_auto(name: &str) -> bool {
    name.strip_prefix('M').is_some_and(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()))
}

/// STRIAMARKERRENUMBER (SR9494): `marker-renumber` (trimmed).
pub fn marker_renumber_word(v: &str) -> bool {
    v.trim() == "marker-renumber"
}

/// STRIAMARKERRENUMBER (SR9494): the timeline with the marker at `at` renamed `name`, its tick, colour and length kept;
/// `None` when no marker stands there or it already carries `name` (THE rename op, SR895; SR9944).
fn marker_renamed(tl: &Timeline, at: i64, name: &str) -> Option<Timeline> {
    tl.rename_marker(at, name)
}

impl EditorState {
    /// STRIAMARKERRENUMBER (SR9494): `(tick, new name)` of every auto-named marker whose name `marker-renumber` changes,
    /// in tick order.
    pub fn marker_renumber_plan(&self) -> Vec<(i64, alloc::string::String)> {
        let mut n = 0u32;
        let mut plan = Vec::new();
        for m in self.timeline.markers.iter().filter(|m| marker_auto(&m.name)) {
            n += 1;
            let want = alloc::format!("M{n}");
            if want != m.name {
                plan.push((m.at, want));
            }
        }
        plan
    }
    /// STRIAMARKERRENUMBER (SR9494): every auto-named marker renamed `M1`, `M2`, .. in tick order: ONE commit, the count
    /// renamed. Refused: no marker, nothing to rename (`Marker`); no commit either way.
    pub fn marker_renumber(&mut self) -> Result<usize, EditError> {
        let plan = self.marker_renumber_plan();
        if self.timeline.markers.is_empty() || plan.is_empty() {
            return Err(EditError::Marker);
        }
        let mut tl = self.timeline.clone();
        for (at, name) in &plan {
            tl = marker_renamed(&tl, *at, name).ok_or(EditError::Marker)?;
        }
        self.commit(tl)?; // STRIACOMMITRESULT (SR9825): the lock refusal returned
        Ok(plan.len())
    }
    /// STRIAMARKERRENUMBER (SR9494): the word of [`EditorState::verb`]; `None` for any other word.
    fn marker_renumber_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        if !marker_renumber_word(v) {
            return None;
        }
        Some(self.marker_renumber().map(|_| ()))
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
        assert_eq!(s.marker_renumber_plan().len(), 3);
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
        assert!(marker_renumber_word("marker-renumber") && marker_renumber_word(" marker-renumber "));
        assert!(!marker_renumber_word("marker-renumber 1") && !marker_renumber_word("marker-renumbers"));
        let mut s = st();
        assert_eq!(s.marker_renumber(), Err(EditError::Marker));
        s.timeline = s.timeline.mark(3, "Intro").unwrap().mark(9, "m2").unwrap();
        assert_eq!(s.marker_renumber(), Err(EditError::Marker));
        assert_eq!(s.undo_depth(), 0);
        s.timeline = s.timeline.mark(12, "M2").unwrap().mark(15, "M5").unwrap();
        assert_eq!(s.marker_renumber_plan(), alloc::vec![(12, alloc::string::String::from("M1")), (15, alloc::string::String::from("M2"))]);
        s.timeline = s.timeline.unmark(15).unwrap().unmark(12).unwrap().mark(12, "M1").unwrap().mark(15, "M9").unwrap();
        assert_eq!(s.marker_renumber(), Ok(1));
        assert_eq!(names(&s), alloc::vec![(3, "Intro"), (9, "m2"), (12, "M1"), (15, "M2")]);
    }
}

// ---- STRIAFILLGAPPARTIAL (LEDGER SR9498): `fill-gap partial` / `fill-gap-before partial` (named tail block) ----
// The single-clip words take SR9470's argument too: `fill_gaps_split` (THE args fn) knows all four fill words, so
// `fill_gaps_args` and `fill_gaps_bad_arg` serve them; the word tells the walk (`fill-gaps*`) from the set (`fill-gap*`).
// `fill-gap partial` runs `fill_set(edge, true)`: every selected clip through the ONE `fill_step` in its partial mode
// (the gap clamped to the source's room), ONE commit. A selected clip with no room at all still refuses the whole word,
// nothing moved (SR9379's set rule; owed NLE-FILL-GAP-PARTIAL-SKIP). Without the argument both words read as before.
// No new fn: the parser, the refusal text, the clamp and the commit are the parents'.
// ---- STRIAPLAYHEADSNAP (LEDGER SR9500): playhead-snap seeks the nearest clip edge or marker (named tail block) ----
// A view word (no commit: no undo step, the document is not dirtied, the selection untouched): `playhead-snap` moves the
// playhead to the NEAREST target of every clip edge and the markers (`jump_targets(Jump::Marker)`; a marker past
// `timeline.end()` is skipped as `jump` skips it; SR10230: never the cut list's drag-only tick 0 or export marks), a tie the
// earlier, through `seek`. The jump words step in one direction from one list; this picks by distance from both. A still
// playhead is worded by the face from `playhead_snap_target`'s Err: already on a target, or no target at all.

/// STRIAPLAYHEADSNAP (SR9500): `playhead-snap` (trimmed).
pub fn playhead_snap_word(v: &str) -> bool {
    v.trim() == "playhead-snap"
}

impl EditorState {
    /// STRIAPLAYHEADSNAP (SR9500): the clip edge or marker (at most `timeline.end()`) nearest the playhead, a tie the
    /// earlier. Err: `already on an edge or a marker`, or `no clip edge or marker to snap to`.
    pub fn playhead_snap_target(&self) -> Result<i64, &'static str> {
        let (ph, end) = (self.playhead, self.timeline.end().max(0));
        // SR10230: the word's own targets, every clip edge and every marker in range; `jump_targets(Jump::Cut)` also holds
        // SR836's drag-only targets (tick 0, the export marks), which are neither, so the playhead is never "already on" one
        // and never moved to one (the fuller form of e76da9298, reverted on exec-rmbp-rednotes).
        let edges = self.timeline.tracks.iter().flat_map(|tr| tr.clips.iter().flat_map(|c| [c.at, c.end()]));
        let t: Vec<i64> = edges.chain(self.jump_targets(Jump::Marker)).filter(|&x| x <= end).collect();
        if t.contains(&ph) {
            return Err("already on an edge or a marker");
        }
        t.into_iter().min_by_key(|&x| ((x - ph).abs(), x)).ok_or("no clip edge or marker to snap to")
    }
    /// STRIAPLAYHEADSNAP (SR9500): the word of [`EditorState::verb`] (always `Ok`: a view word; the playhead stays when
    /// there is no target); `None` for any other word.
    fn playhead_snap_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        if !playhead_snap_word(v) {
            return None;
        }
        if let Ok(x) = self.playhead_snap_target() {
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
            assert_eq!(s.playhead_snap_target(), Ok(to), "{from}");
            assert_eq!(s.verb("playhead-snap"), Some(Ok(())));
            assert_eq!(s.playhead, to, "{from}");
        }
        for on in [10i64, 22] {
            s.seek(on);
            assert_eq!(s.playhead_snap_target(), Err("already on an edge or a marker"));
            assert_eq!(s.verb(" playhead-snap "), Some(Ok(())));
            assert_eq!(s.playhead, on);
        }
        assert_eq!(s.timeline, tl0);
        assert_eq!(s.selection, Some((0, 1)));
        assert_eq!(s.undo_depth(), 0, "a view word is no undo step");
        let mut e = EditorState::new(Timeline::new(25));
        assert_eq!(e.playhead_snap_target(), Err("no clip edge or marker to snap to"));
        assert_eq!(e.verb("playhead-snap"), Some(Ok(())));
        assert_eq!(e.playhead, 0);
        assert!(!playhead_snap_word("playhead snap") && playhead_snap_word(" playhead-snap "));
    }

    /// SR10230: the first clip at 10, no marker at 0: a playhead at tick 0 (a drag snap target, SR836, but no edge) moves
    /// to 10, and a playhead on an export mark at 30 (also only a drag target) moves to the nearest edge, 35.
    #[test]
    fn striaplayheadsnap_tick_zero_and_marks_are_not_edges() {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 25, 10)];
        let mut tl = tl.mark(20, "M").unwrap();
        tl.marks = (Some(30), Some(31));
        let mut s = EditorState::new(tl);
        assert_eq!(s.playhead, 0);
        assert_eq!(s.playhead_snap_target(), Ok(10));
        assert_eq!(s.verb("playhead-snap"), Some(Ok(())));
        assert_eq!(s.playhead, 10);
        s.seek(30);
        assert_eq!(s.playhead_snap_target(), Ok(35));
        s.seek(31);
        assert_eq!(s.playhead_snap_target(), Ok(35));
        s.seek(20);
        assert_eq!(s.playhead_snap_target(), Err("already on an edge or a marker"));
        assert_eq!(s.undo_depth(), 0);
    }
}
// ---- STRIASELECTSAMEFAMILY (LEDGER SR9503): select-same-attrs on one family (named tail block) ----
// NLE-SELECT-SAME-ATTRS-FAMILY. `select-same-attrs gain|fades|opacity` (the family through `MatchAttrs::word`, the one
// word table; the bare word is `MatchAttrs::ALL`, the parent's) reads only that family's flags of the ONE comparison
// [`attrs_differ`]. A clip with no compared family (an audio clip under `opacity`) is not picked, so `opacity` picks only
// video clips against a video primary. No match is refused naming the family: `SameGain`, `SameFades`, `SameOpacity`
// (the bare word keeps `SameAttrs`).

/// STRIASELECTSAMEFAMILY: whether a clip whose [`attrs_differ`] flags are `d` matches the primary on families `f`: at
/// least one family is compared (opacity only when `both` sit on video tracks) and no compared family differs.
fn same_in(f: crate::MatchAttrs, d: [bool; 4], both: bool) -> bool {
    let compared = f.gain || f.fades || (f.opacity && both);
    let differs = (f.gain && d[0]) || (f.fades && d[1]) || (f.opacity && (d[2] || d[3]));
    compared && !differs
}

/// STRIASELECTSAMEFAMILY: the no-match refusal of `select-same-attrs` on families `f`.
fn same_refusal(f: crate::MatchAttrs) -> EditError {
    if f == crate::MatchAttrs::ALL {
        EditError::SameAttrs
    } else if f.gain {
        EditError::SameGain
    } else if f.fades {
        EditError::SameFades
    } else {
        EditError::SameOpacity
    }
}

// ---- STRIADESELECTTRACK (LEDGER SR9506): the deselect-track narrowing (named tail block) ----
// `deselect_track` drops from the set every clip on the primary's track and keeps the rest; the new primary is the first
// remaining pick. It narrows the set IN PLACE, like `select_alone`, and does not rebuild it through `select_many`:
// every select road (`select`, `select_add`, `select_many`) runs `add_mates`, which would hand a kept clip's link mate on
// the dropped track straight back. A selection word: no commit, no undo step, the document untouched. Refused `NoClip`
// with nothing selected, `OneTrack` (the set kept) when every selected clip is on the primary's track.
impl EditorState {
    /// STRIADESELECTTRACK: drop the primary's track from the set; `(dropped, kept)`; refused `NoClip` / `OneTrack`.
    pub fn deselect_track(&mut self) -> Result<(usize, usize), EditError> {
        let (t, _) = self.selection.ok_or(EditError::NoClip)?;
        let n = self.set.len();
        let kept = self.set.iter().filter(|&&(k, _)| k != t).count();
        if kept == 0 {
            return Err(EditError::OneTrack);
        }
        self.set.retain(|&(k, _)| k != t);
        self.selection = self.set.first().copied();
        Ok((n - kept, kept))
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

impl EditorState {
    /// STRIAMARKERTRIMMARKS (SR9512): every straddling range marker shortened to the marks (one commit); `(trimmed,
    /// left)`, `left` counting the markers whose new start is taken. Refused: `NoMarks`; nothing trimmed `Marker`.
    pub fn marker_trim_marks(&mut self) -> Result<(usize, usize), EditError> {
        let (Some(a), Some(b)) = self.timeline.marks else {
            return Err(EditError::no_marks(self.timeline.marks));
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
                tl = tl.unmark(m.at).ok_or(EditError::Marker)?;
                tl = tl.mark(at, &m.name)?;
                if m.colour != 0 {
                    tl = tl.colour_marker(at, m.colour).ok_or(EditError::Marker)?;
                }
                tl = tl.range_marker(at, len).ok_or(EditError::Marker)?;
            }
            trimmed += 1;
        }
        if trimmed == 0 {
            return Err(EditError::Marker);
        }
        self.commit(tl)?; // STRIACOMMITRESULT (SR9825): the lock refusal returned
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
        assert_eq!(s.marker_trim_marks(), Err(EditError::NoMarks(crate::Unmarked::Both)));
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

// ---- STRIAMARKERPICK (LEDGER SR9511): the jump's landing limit, named (named tail block) ----
// `EditorState::jump` lands only on a target at most `jump_end()` (a marker past the end is skipped, never landed clamped
// by `seek`); the host face's `marker-pick <n>` reads the same limit to refuse a marker past the end.

impl EditorState {
    /// STRIAMARKERPICK (SR9511): the last tick a jump lands on, `timeline.end()` (0 for an empty timeline).
    pub fn jump_end(&self) -> i64 {
        self.timeline.end().max(0)
    }
}

#[cfg(test)]
mod striamarkerpick_tests {
    use super::*;
    use crate::Kind;

    /// STRIAMARKERPICK M3: the limit is the timeline's end (0 when empty); a forward marker jump stops at it.
    #[test]
    fn striamarkerpick_jump_end_is_the_jump_limit() {
        let st = EditorState::new(Timeline::new(25));
        assert_eq!(st.jump_end(), 0);
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 35, 0)];
        let mut st = EditorState::new(tl);
        assert_eq!(st.jump_end(), st.timeline.end().max(0));
        assert_eq!(st.jump_end(), 35);
        st.timeline = st.timeline.mark(40, "M1").unwrap();
        assert!(!st.jump(Jump::Marker, true), "a marker past jump_end is not landed");
        assert_eq!(st.playhead, 0);
    }
}

// ---- STRIASELECTKIND (LEDGER SR9505): select every clip of one track kind (named tail block) ----
// `select-video` / `select-audio` select every clip on every video (audio) track through THE select-set road
// (`select_many(picks, false)`); the primary is the first pick in track then time order (`set.first()`). `select_add`
// re-adds each pick's link mates (`add_mates`), which may sit on a track of the OTHER kind: the word names a kind, so
// the set is narrowed back to it (the narrowing `alone` does) and the primary re-read. A selection word: no commit, no
// undo step, the document untouched. No clip of the kind refuses `NoClip` before the selection is touched (the face
// words it `no video clip` / `no audio clip`). Fold swap: SR9216's `select_picks` (striaselectfwd) when it lands.
impl EditorState {
    /// STRIASELECTKIND: every clip on every track of `kind` selected; refused `NoClip` (selection kept) with none.
    pub fn select_kind(&mut self, kind: crate::Kind) -> Result<(), EditError> {
        let picks: Vec<(usize, usize)> = self
            .timeline
            .tracks
            .iter()
            .enumerate()
            .filter(|(_, tr)| tr.kind == kind)
            .flat_map(|(t, tr)| (0..tr.clips.len()).map(move |i| (t, i)))
            .collect();
        if picks.is_empty() {
            return Err(EditError::NoClip);
        }
        self.select_many(&picks, false);
        self.set_keep_kind(kind); // STRIASELECTHEREKINDALONE (SR9828): the one kind retain (file tail)
        self.selection = self.set.first().copied();
        Ok(())
    }
    /// The `select-video` / `select-audio` words of [`EditorState::verb`]; `None` for any other word.
    fn select_kind_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        match v {
            "select-video" => Some(self.select_kind(crate::Kind::Video)),
            "select-audio" => Some(self.select_kind(crate::Kind::Audio)),
            _ => None,
        }
    }
}

// ---- STRIATRACKORDERDRAG (LEDGER SR9988): move a track to a same-kind slot in one commit (named tail block) ----
// NLE-TRACK-ORDER-DRAG: the face's header drag (a header pressed, released on another header) lands here. No second
// reorder op: SR877's `Timeline::swap_track` runs once per same-kind neighbour step from `from` to `to` on ONE Timeline
// value (other-kind tracks skipped, so every slot keeps its kind; each step keeps SR922's implied-fade refusal), then ONE
// `commit` (one undo step). The picks (selection, set, transition, target) follow through `retrack` with the composed
// `track_swapped` permutation; a refused commit (`EditError::Locked`) puts them back. The edit tags `TrackMap::Move`
// (SR10036), so undo / redo remap the picks. Refused by name: no such
// track `EditError::NoTrack`; tracks of different kinds `EditError::Kind`. `from == to` commits nothing.
impl EditorState {
    /// STRIATRACKORDERDRAG: track `from` moved to track `to`'s slot (same kind) by same-kind swaps, one commit.
    pub fn move_track_to(&mut self, from: usize, to: usize) -> Result<(), EditError> {
        let k = self.timeline.tracks.get(from).ok_or(EditError::NoTrack)?.kind;
        if self.timeline.tracks.get(to).ok_or(EditError::NoTrack)?.kind != k {
            return Err(EditError::Kind);
        }
        if from == to {
            return Ok(());
        }
        let up = to < from;
        let mut tl = self.timeline.clone();
        let mut pos: alloc::vec::Vec<usize> = (0..tl.tracks.len()).collect();
        let mut t = from;
        while t != to {
            let j = tl.track_neighbour(t, up)?;
            tl = tl.swap_track(t, up)?;
            for p in pos.iter_mut() {
                *p = crate::track_swapped(*p, t, j);
            }
            t = j;
        }
        let held = (self.selection, self.set.clone(), self.transition, self.target);
        self.retrack(|i| pos.get(i).copied());
        if let Err(e) = self.commit(tl) {
            (self.selection, self.set, self.transition, self.target) = held;
            return Err(e);
        }
        self.tag_move(from, to); // STRIATRACKORDERDRAGUNDOMAP (SR10036): undo / redo remap the picks (file tail)
        Ok(())
    }
}
// ---- STRIATRACKORDERDRAGUNDOMAP (LEDGER SR10036): the header drag's track map (named tail block) ----
// NLE-TRACK-ORDER-DRAG-UNDOMAP: `move_track_to` is a rotation over the same-kind slots from `from` to `to` (other-kind
// slots stay), which no single `Swap` names when it takes more than one step, and an undo entry carries ONE map. So the
// move tags `TrackMap::Move(from, to, mask)`, the mask the slots of the moved kind (slot kinds never change under the
// move, so it is read off the committed timeline); SR955's `map_step` then remaps the selection, set, transition and
// target through `inv` on undo and `fwd` on redo. A move touching a slot at index 64 or above tags nothing (the mask is a
// u64): no user road reaches it, every track road stops at nine per kind (slots 0..17; closed by reading, SR10097).

/// STRIATRACKORDERDRAGUNDOMAP: where slot `t` lands when the track at `from` moves to `to` over the slots in `same`.
fn move_slot(t: usize, from: usize, to: usize, same: u64) -> usize {
    if from == to || t >= 64 || same & (1u64 << t) == 0 {
        return t;
    }
    if t == from {
        return to;
    }
    if from < to && from < t && t <= to {
        return 63 - (same & ((1u64 << t) - 1)).leading_zeros() as usize;
    }
    if to < from && to <= t && t < from {
        return (same & !((2u64 << t) - 1)).trailing_zeros() as usize;
    }
    t
}

impl EditorState {
    /// STRIATRACKORDERDRAGUNDOMAP: tag the move's entry with `TrackMap::Move` (nothing when a slot is 64 or above).
    fn tag_move(&mut self, from: usize, to: usize) {
        if from >= 64 || to >= 64 {
            return;
        }
        let Some(k) = self.timeline.tracks.get(to).map(|tr| tr.kind) else { return };
        let same = self.timeline.tracks.iter().take(64).enumerate().filter(|(_, tr)| tr.kind == k).fold(0u64, |m, (i, _)| m | (1u64 << i));
        self.tag_map(TrackMap::Move(from, to, same));
    }
}
// ---- STRIALINKRATE (LEDGER SR9866): a link mate of another rate trims by timeline ticks (named tail block) ----
// SR910's linked trim handed every mate the primary's SOURCE delta. A mate at another `rate_q16` moved its edge by another
// number of timeline ticks (the pair parted), and a mate of the other direction took the primary's already-swapped edge
// (the wrong one). Every trim door keeps the edge it does not name (`trim_in` / `trim_out`, either direction) or the start
// (`ripple_trim_*`), so ONE number fixes the mate: the primary's LENGTH change. `link_rate_edge` turns it into the mate's own
// source edge and delta; a length the mate's rate cannot lay exactly is refused `LinkRate`, which `Timeline::linked` makes
// the whole edit's refusal. A mate of the primary's own rate and direction keeps SR910's source delta unchanged.

/// STRIALINKRATE: the `(edge, delta)` source trim of link mate `m` when the primary `c0` (pre-edit) became clip `idx` of
/// `track` in `t`, its word naming the source trim `(edge, delta)` (already mapped by `timeline_edge`).
fn link_rate_edge(c0: &Clip, t: &Timeline, track: usize, idx: usize, m: &Clip, edge: Edge, delta: i64) -> Result<(Edge, i64), EditError> {
    if (m.rate_q16, m.reverse) == (c0.rate_q16, c0.reverse) {
        return Ok((edge, delta));
    }
    let c1 = t.tracks.get(track).and_then(|tr| tr.clips.get(idx)).ok_or(EditError::NoClip)?;
    let want = m.len() + (c1.len() - c0.len());
    if want < 1 {
        return Err(EditError::Empty);
    }
    let span = crate::scale_q16(want, crate::eff_rate(m.rate_q16));
    if crate::rated_len(span, m.rate_q16) != want {
        return Err(EditError::LinkRate);
    }
    let grow = span - (m.src_out - m.src_in);
    let named = timeline_edge(Some(*c0), edge, delta).0;
    Ok(match timeline_edge(Some(*m), named, 0).0 {
        Edge::In => (Edge::In, -grow),
        Edge::Out => (Edge::Out, grow),
    })
}
// ---- STRIALINKRATESLIP (LEDGER SR10016): a link mate of another rate or direction slips by the primary's timeline span (named tail block) ----
// SR910's linked slip handed every mate the primary's SOURCE delta, so a mate at another `rate_q16` moved its picture by
// another number of timeline ticks (`slip 2` on a 1x primary moved a 2x mate's picture one tick against two), and a mate
// of the other direction moved its picture the opposite timeline way (a reversed clip slipped +d shows each source tick
// d/r ticks LATER, a forward one d/r EARLIER). `link_slip_delta` gives the mate the source delta whose picture shift
// equals the primary's (`d_m / r_m == d / r_0`), negated across directions; a span the mate's rate cannot lay exactly is
// refused by the parent's `LinkRate`, which `Timeline::linked` makes the whole slip's refusal. A mate of the primary's own
// rate and direction keeps SR910's source delta unchanged.

/// STRIALINKRATESLIP: the source delta that slips link mate `m` by the same timeline span as the primary (clip `idx` of
/// `track` in `t`, already slipped by `delta`; a slip keeps its rate and direction).
fn link_slip_delta(t: &Timeline, track: usize, idx: usize, m: &Clip, delta: i64) -> Result<i64, EditError> {
    let c0 = t.tracks.get(track).and_then(|tr| tr.clips.get(idx)).ok_or(EditError::NoClip)?;
    if (m.rate_q16, m.reverse) == (c0.rate_q16, c0.reverse) {
        return Ok(delta);
    }
    let r0 = crate::eff_rate(c0.rate_q16) as i128;
    let n = delta as i128 * crate::eff_rate(m.rate_q16) as i128;
    if n % r0 != 0 {
        return Err(EditError::LinkRate);
    }
    let d = i64::try_from(n / r0).map_err(|_| EditError::OutOfSource)?;
    Ok(if m.reverse != c0.reverse { -d } else { d })
}
// ---- STRIATCENTRYSRCRATE (LEDGER SR9991): a timeline-tick amount as the selected clip's source ticks (named tail block) ----
// A typed timecode after `slip` / `rtrim in|out` (the stria face's `tc_amount_verb`) measures TIMELINE time while those
// words take SOURCE ticks, so on a re-rated clip the edit moved another span than typed. `tc_src_delta` turns `dt` timeline
// ticks into the selected clip's source ticks: a slip through `scale_q16` at the clip's rate (the magnitude scaled, the sign
// kept, so `+tc` and `-tc` undo each other), an edge through the existing `edge_delta`, the one conversion the drag's
// `trim_by_ticks` already uses (a reversed clip is then mapped by `ripple_trim`'s `timeline_edge`). Exactly `dt` at 1x and
// with nothing selected (the word then refuses `NoClip` as before). A plain integer amount never comes here: still source
// ticks. Owed: NLE-TC-SRCRATE-LINK (link mates take the same source delta, a mate at another rate moves another span).
impl EditorState {
    /// STRIATCENTRYSRCRATE: `dt` timeline ticks as the selected clip's source ticks: `None` the slip of its window,
    /// `Some(edge)` that edge's move through `edge_delta`; `dt` itself with nothing selected.
    pub fn tc_src_delta(&self, edge: Option<Edge>, dt: i64) -> i64 {
        let Some(c) = self.selected() else { return dt };
        match edge {
            None => {
                let s = crate::scale_q16(dt.saturating_abs(), crate::eff_rate(c.rate_q16));
                if dt < 0 { -s } else { s }
            }
            Some(Edge::In) => edge_delta(&c, Edge::In, c.at + dt),
            Some(Edge::Out) => edge_delta(&c, Edge::Out, c.end() + dt),
        }
    }
}

#[cfg(test)]
mod striatcentrysrcrate_tests {
    use super::*;
    use crate::Kind;

    fn one(rate_q16: u32) -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 100);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 10, 30, 0).at_rate(rate_q16)];
        let mut st = EditorState::new(tl);
        st.select_at(0, 0).unwrap();
        st
    }

    /// STRIATCENTRYSRCRATE M3 (hand-worked numbers; written, not run): 1x is the identity; 2x doubles a slip and moves an
    /// edge through `edge_delta` (out -1: 10 + floor(9 * 2) - 30 = -2; in +1: 2); 0.5x halves a slip symmetrically
    /// (±4 -> ±2, ±3 -> ±1); nothing selected keeps `dt`.
    #[test]
    fn striatcentrysrcrate_tc_src_delta_through_the_rate() {
        let st = one(0x1_0000);
        assert_eq!((st.tc_src_delta(None, 3), st.tc_src_delta(None, -3)), (3, -3));
        assert_eq!((st.tc_src_delta(Some(Edge::In), 1), st.tc_src_delta(Some(Edge::Out), -1)), (1, -1));
        let st = one(0x2_0000);
        assert_eq!((st.tc_src_delta(None, 3), st.tc_src_delta(None, -3)), (6, -6));
        assert_eq!((st.tc_src_delta(Some(Edge::In), 1), st.tc_src_delta(Some(Edge::Out), -1)), (2, -2));
        let st = one(0x8000);
        assert_eq!((st.tc_src_delta(None, 4), st.tc_src_delta(None, -4)), (2, -2));
        assert_eq!((st.tc_src_delta(None, 3), st.tc_src_delta(None, -3)), (1, -1));
        let mut st = one(0x2_0000);
        st.deselect();
        assert_eq!(st.tc_src_delta(None, 5), 5);
    }
}
// ---- STRIASPEEDRIPPLELINKED (LEDGER SR9975): rspeed carries the link mates (named tail block) ----
// `EditorState::ripple_speed` re-rated and rippled the selected clip's track alone, so a linked picture and its sound
// parted by the length change. `speed_linked` runs THE mate road `Timeline::linked` (STRIALINKTRIM SR910, the road
// `ripple_trim` takes): every other member of the clip's group takes the same `Timeline::ripple_set_rate`, its own track
// rippling, chained on the edited timeline; one refusal refuses the whole word, success is ONE commit. A mate whose length
// change at the new speed differs from the primary's (another rate or another source span) would part from it: refused
// `EditError::SpeedLink` by name. Group 0 is the primary alone: the timeline comes back unchanged.

/// STRIASPEEDRIPPLELINKED: `tl` (the timeline after clip `idx` of `track` in `before` was re-rated to `rate_q16` by
/// `ripple_set_rate`) with every link mate of that clip re-rated and rippled the same.
fn speed_linked(before: &Timeline, tl: Timeline, track: usize, idx: usize, rate_q16: u32) -> Result<Timeline, EditError> {
    speed_linked_by(before, tl, track, idx, rate_q16, |t, k, i, q| t.ripple_set_rate(k, i, q)) // STRIASPEEDLINKED (SR9997): the one walk, its per-mate op the ripple (file tail)
}
// ---- STRIASPEEDLINKED (LEDGER SR9997): plain speed carries the link mates (named tail block) ----
// `EditorState::set_speed` (the face's `speed` word and Speed button) re-rated the selected clip alone, so a linked
// picture and its sound came apart in length. The parent's mate walk is now `speed_linked_by`, taking the per-mate op:
// `ripple_speed` passes `Timeline::ripple_set_rate` (through `speed_linked`), `set_speed` passes `Timeline::set_rate`
// (each mate re-rated on its own track, its `at` and source window kept, no ripple). One refusal refuses the whole word:
// a mate whose length change differs is `SpeedLink`, a mate that would run into its next clip is that track's `Overlap`.

/// STRIASPEEDLINKED: `tl` (the timeline after clip `idx` of `track` in `before` was re-rated to `rate_q16`) with `op(tl,
/// k, i, rate_q16)` applied to every link mate `(k, i)` of that clip through `Timeline::linked`; a mate whose length change
/// at `rate_q16` differs from the primary's is refused `EditError::SpeedLink`.
fn speed_linked_by(before: &Timeline, tl: Timeline, track: usize, idx: usize, rate_q16: u32, op: impl Fn(&Timeline, usize, usize, u32) -> Result<Timeline, EditError>) -> Result<Timeline, EditError> {
    let was = before.tracks.get(track).and_then(|t| t.clips.get(idx)).ok_or(EditError::NoClip)?.len();
    let now = tl.tracks.get(track).and_then(|t| t.clips.get(idx)).ok_or(EditError::NoClip)?.len();
    let d = now - was;
    tl.linked(track, idx, |t, k, i, m| {
        if m.at_rate(rate_q16).len() - m.len() != d {
            return Err(EditError::SpeedLink);
        }
        op(t, k, i, rate_q16)
    })
}
// ---- STRIAMATCHRATE (LEDGER SR10007): the match pair on the clip's own clock (named tail block) ----
// NLE-MATCH-RATE: `match`, bare `source` and `match-back` read the clip's own clock through [`clip_src_tick`] /
// [`clip_tick_at`], whose bodies are `Clip::key_tick` / `Clip::key_at` (SR9972), both clamped into the clip. On a
// re-rated or reversed clip `match` loads the frame the clip shows at the playhead and `match-back` lands on the first tick
// that shows the loaded frame. A source tick the rate skips at the clip's last step lands on the clip's last tick (the
// nearest frame shown before the asked one), never on its end. At 1x forward every value is the old one.

#[cfg(test)]
mod striamatchrate_tests {
    use super::*;
    use crate::{Kind, SourceId};

    /// A (50) and B (50); V1 A 13..23 at 0, `b` at 10, A 23..33 at 25.
    fn state(b: Clip) -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 13, 23, 0), b, Clip::new(a, 23, 33, 25)];
        EditorState::new(tl)
    }

    fn b() -> Clip {
        Clip::new(SourceId(1), 0, 10, 10)
    }

    /// B at 2x (10..15): `match` at 12 loads 4; `match-back` from 0 lands on 12; source 5 (skipped) lands on 13, which
    /// shows 6. No undo step.
    #[test]
    fn striamatchrate_two_x() {
        let mut st = state(b().at_rate(0x2_0000));
        st.seek(12);
        assert_eq!(st.verb("match"), Some(Ok(())));
        assert_eq!(st.source.as_ref().map(|m| (m.src, m.at, m.matched)), Some((SourceId(1), 4, Some(4))));
        st.seek(0);
        assert_eq!(st.verb("match-back"), Some(Ok(())));
        assert_eq!((st.playhead, st.selection), (12, Some((0, 1))));
        assert_eq!(st.source_seek(5), Ok(()));
        assert_eq!(st.verb("match-back"), Some(Ok(())));
        assert_eq!((st.playhead, st.selection), (13, Some((0, 1))));
        assert_eq!(st.undo_depth(), 0);
    }

    /// B reversed at 1x (10..20): `match` at 12 loads 7; `match-back` from 0 lands on 12; source 9 lands on 10, source 0
    /// on 19.
    #[test]
    fn striamatchrate_reversed() {
        let c = b().reversed(true);
        let mut st = state(c);
        st.seek(12);
        assert_eq!(st.verb("match"), Some(Ok(())));
        assert_eq!(st.source.as_ref().map(|m| m.at), Some(7));
        st.seek(0);
        assert_eq!(st.verb("match-back"), Some(Ok(())));
        assert_eq!((st.playhead, st.selection), (12, Some((0, 1))));
        assert_eq!((clip_tick_at(c, 9), clip_tick_at(c, 0)), (10, 19));
    }

    /// Both fns stay inside the clip: bare `source` past a 2x clip loads its last shown frame 8; at 4x (shows 0, 4, 8 at
    /// 10..13) the skipped source 9 lands on 12, not on the end 13; reversed 4x source 0 lands on 12 too.
    #[test]
    fn striamatchrate_clamps() {
        let mut st = state(b().at_rate(0x2_0000));
        st.select(0, 1).unwrap();
        st.seek(30);
        assert_eq!(st.verb("source"), Some(Ok(())));
        assert_eq!(st.source.as_ref().map(|m| m.at), Some(8));
        let c = b().at_rate(0x4_0000);
        assert_eq!((clip_src_tick(c, 99), clip_tick_at(c, 9), clip_tick_at(c, 8)), (8, 12, 12));
        assert_eq!(clip_tick_at(c.reversed(true), 0), 12);
    }

    /// 2x, 0.5x and reversed 2x: the landing of every shown frame is at or before the tick that shows it and shows the
    /// same frame.
    #[test]
    fn striamatchrate_round_trip() {
        for c in [b().at_rate(0x2_0000), b().at_rate(0x8000), b().at_rate(0x2_0000).reversed(true)] {
            for t in c.at..c.end() {
                let k = clip_src_tick(c, t);
                assert!(clip_tick_at(c, k) <= t, "{c:?} {t}");
                assert_eq!(clip_src_tick(c, clip_tick_at(c, k)), k, "{c:?} {t}");
            }
        }
    }
}
// ---- STRIACLIPDUPTOBLACKBUTT (LEDGER SR9967): a copy that butts its run's to-black edge takes the edge (named tail block) ----
// A dup (or `dup-ripple`, `copy-here`) of a run whose last clip fades to black at the set's end laid its first copy ON
// that black edge, and `place`'s retarget (`black_cut`) found no open end for the fade, so the whole word was refused
// `EditError::Transition`. `dup_unblack` gives `dup_to` the value its ONE paste walk starts from: a picked clip's
// to-black edge is taken off through the model's `remove_transition` when a copy lands exactly on it (same track,
// `at == end`) AND that clip's copy has an open tail (`dup_tail_butted`, the one test SR9250's `dup_edges` also reads),
// so `dup_edges` (unchanged) lays it again on the new run's end: a fade never vanishes. A butted copy tail leaves the
// edge where it is and the paste refuses `Transition` as before. The test reads the value before the paste, so an
// insert that would move a clip off the copy's tail still counts it as butted (a refusal, never a lost fade); a clip an insert or carve moves ONTO it is caught after the walk by `dup_kept` (SR10025, file tail). A copy
// starting INSIDE the black (NLE-CLIP-DUP-TOBLACK-INSIDE) is owed; the from-black mirror is STRIACLIPDUPFROMBLACKBUTT's (SR9959, file tail).

/// Whether a clip of `tl`'s track `lane`, or one of the copies `items` landing on `lane`, starts at `tick`.
fn dup_tail_butted(tl: &Timeline, lane: usize, tick: i64, items: &[(usize, crate::Kind, Clip)]) -> bool {
    let laid = tl.tracks.get(lane).is_some_and(|ct| ct.clips.iter().any(|d| d.at == tick));
    laid || items.iter().any(|&(l, _, d)| l == lane && d.at == tick)
}

impl EditorState {
    /// `self.timeline` with each to-black edge of `picks` taken off where a copy of `items` (zipped with `picks`, on their
    /// landing lanes) lands on it, or (not in an insert `mode`) covers its clip whole (SR10112), and the pick's own copy keeps an open tail.
    fn dup_unblack(&self, picks: &[(usize, usize)], items: &[(usize, crate::Kind, Clip)], mode: Option<crate::Mode>) -> Result<Timeline, EditError> {
        let mut tl = self.timeline.clone();
        for (&(t, i), &(lane, _, d)) in picks.iter().zip(items.iter()) {
            let Some(tr) = self.timeline.tracks.get(t) else { continue };
            let Some(c) = tr.clips.get(i) else { continue };
            let e = c.end();
            let black = tr.transitions.iter().any(|x| x.to_black && x.at == e);
            let landed = items.iter().any(|&(l, _, o)| l == t && o.at == e);
            let over = dup_tail_over(t, *c, items, mode); // STRIACLIPDUPTOBLACKOVER (SR10112): or a copy covering the clip whole (file tail)
            if black && (landed || over) && !dup_tail_butted(&self.timeline, lane, d.end(), items) {
                tl = tl.remove_transition(t, e)?;
            }
        }
        Ok(tl)
    }
}

#[cfg(test)]
mod striaclipduptoblackbutt_tests {
    use super::*;
    use crate::{Kind, SourceId, TransitionKind};

    /// One video track holding `v1` (sources A and B, 50 ticks each), a to-black of 2 ticks on the clip ending at `black`.
    fn state(v1: Vec<Clip>, black: i64) -> EditorState {
        let mut tl = Timeline::new(25);
        let _a = tl.add_source("A", 50);
        let _b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = v1;
        let tl = tl.add_transition_to_black(0, black, TransitionKind::Dissolve, 2).unwrap();
        EditorState::new(tl)
    }

    #[test]
    fn striaclipduptoblackbutt_run_to_black_moves() {
        let (a, b) = (SourceId(0), SourceId(1));
        let mut st = state(alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 10, 10)], 20);
        let tl0 = st.timeline.clone();
        let x = tl0.tracks[0].transitions[0];
        st.select_many(&[(0, 0), (0, 1)], false);
        assert_eq!(st.verb("dup"), Some(Ok(())));
        assert_eq!(
            st.timeline.tracks[0].clips,
            alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 10, 10), Clip::new(a, 0, 10, 20), Clip::new(b, 0, 10, 30)]
        );
        assert_eq!(st.timeline.tracks[0].transitions, alloc::vec![Transition { at: 40, ..x }], "the fade moves to the new run's end, every field carried");
        assert_eq!(st.undo_depth(), 1);
        assert_eq!(st.verb("undo"), Some(Ok(())));
        assert_eq!(st.timeline, tl0, "one undo");
    }

    #[test]
    fn striaclipduptoblackbutt_ripple_to_black_moves() {
        let (a, b) = (SourceId(0), SourceId(1));
        let mut st = state(alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 10, 10), Clip::new(a, 20, 30, 30)], 20);
        let x = st.timeline.tracks[0].transitions[0];
        st.select_many(&[(0, 0), (0, 1)], false);
        assert_eq!(st.verb("dup-ripple"), Some(Ok(())));
        assert_eq!(st.timeline.tracks[0].clips[4], Clip::new(a, 20, 30, 50), "the later clip rippled by the set's length");
        assert_eq!(st.timeline.tracks[0].transitions, alloc::vec![Transition { at: 40, ..x }]);
        assert_eq!(st.undo_depth(), 1);
    }

    /// W starts at 20, the copy's tail: the fade has no open end, so it stays on the original and the word is refused.
    #[test]
    fn striaclipduptoblackbutt_copy_tail_butted_refused() {
        let (a, b) = (SourceId(0), SourceId(1));
        let mut st = state(alloc::vec![Clip::new(b, 0, 10, 0), Clip::new(a, 0, 5, 20)], 10);
        let tl0 = st.timeline.clone();
        st.select(0, 0).unwrap();
        assert_eq!(st.verb("dup"), Some(Err(EditError::Transition)));
        assert_eq!((st.timeline == tl0, st.undo_depth()), (true, 0), "state unchanged, the fade still on the original");
    }

    /// The fade belongs to a clip NOT in the set: copy-here landing on it stays refused, nothing taken off.
    #[test]
    fn striaclipduptoblackbutt_unpicked_black_untouched() {
        let (a, b) = (SourceId(0), SourceId(1));
        let mut st = state(alloc::vec![Clip::new(b, 0, 10, 0), Clip::new(a, 0, 5, 30)], 10);
        let tl0 = st.timeline.clone();
        st.select(0, 1).unwrap();
        st.playhead = 10;
        assert_eq!(st.verb("copy-here"), Some(Err(EditError::Transition)));
        assert_eq!((st.timeline == tl0, st.undo_depth()), (true, 0));
    }
}
// ---- STRIACLIPDUPFROMBLACKBUTT (LEDGER SR9959): a copy whose tail butts a picked clip's from-black head carries the fade to the copy's head (named tail block) ----
// The mirror of STRIACLIPDUPTOBLACKBUTT: `copy-here` of a set whose later clip fades in from black laid an earlier clip's
// copy with its tail ON that from-black head before the later clip's own copy was laid (the walk goes ascending), so
// `place`'s retarget (`moved_cut`) found no open head for the fade and the whole word was refused `EditError::Transition`.
// `dup_unfade` takes such a fade off the value the ONE paste walk starts from, through the model's `remove_transition`,
// when a copy lands with its tail exactly on the head (same track, `end == at`) AND the pick's own copy keeps an open head
// (`dup_head_butted`, the one test SR9250's `dup_edges` also reads), so `dup_edges` lays it again on the copy's head: a
// fade never vanishes silently. A butted copy head (a clip ending at it, or spanning it, which an overwrite carve or an
// insert split would cut there) leaves the fade on the original and the walk refuses `Transition` as before. Insert and
// InsertAll skip the drop and behave as today: the insert shifts the head clip off the copy's tail, so no refusal arises,
// and a drop read at pre-walk ticks could meet a shifted clip on the copy's head and lose the fade. A copy ending INSIDE
// a picked clip's from-black (covering its head) is STRIACLIPDUPFROMBLACKINSIDE's (SR10034, file tail).

/// Whether a clip of `tl`'s track `lane` ends at or spans `tick`, or one of the copies `items` landing on `lane` ends at it.
fn dup_head_butted(tl: &Timeline, lane: usize, tick: i64, items: &[(usize, crate::Kind, Clip)]) -> bool {
    let laid = tl.tracks.get(lane).is_some_and(|ct| ct.clips.iter().any(|d| d.at < tick && tick <= d.end()));
    laid || items.iter().any(|&(l, _, d)| l == lane && d.end() == tick)
}

impl EditorState {
    /// `tl` with each from-black head of `picks` taken off where a copy of `items` (zipped with `picks`, on their landing
    /// lanes) lands with its tail on it or, covering it, inside its fade or past it (SR10042, SR10052), and the pick's own copy keeps an open head; `tl` unchanged for an insert `mode`.
    fn dup_unfade(&self, mut tl: Timeline, picks: &[(usize, usize)], items: &[(usize, crate::Kind, Clip)], mode: Option<crate::Mode>) -> Result<Timeline, EditError> {
        if matches!(mode, Some(crate::Mode::Insert | crate::Mode::InsertAll)) {
            return Ok(tl);
        }
        for (&(t, i), &(lane, _, d)) in picks.iter().zip(items.iter()) {
            let Some(tr) = self.timeline.tracks.get(t) else { continue };
            let Some(c) = tr.clips.get(i) else { continue };
            let h = c.at;
            let fade = tr.transitions.iter().any(|x| x.from_black && x.at == h);
            let landed = dup_tail_on_fade(tr, t, h, items); // STRIACLIPDUPFROMBLACKINSIDE (SR10034): a copy ending at the head, or covering it and ending inside the fade (file tail)
            if fade && landed && !dup_head_butted(&self.timeline, lane, d.at, items) {
                tl = tl.remove_transition(t, h)?;
            }
        }
        Ok(tl)
    }
}

#[cfg(test)]
mod striaclipdupfromblackbutt_tests {
    use super::*;
    use crate::{Kind, SourceId, TransitionKind};

    /// One video track holding `v1` (sources A and B, 50 ticks each), a from-black of 2 ticks on the clip starting at `fade`.
    fn state(v1: Vec<Clip>, fade: i64) -> EditorState {
        let mut tl = Timeline::new(25);
        let _a = tl.add_source("A", 50);
        let _b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = v1;
        let tl = tl.add_transition_from_black(0, fade, TransitionKind::Dissolve, 2).unwrap();
        EditorState::new(tl)
    }

    #[test]
    fn striaclipdupfromblackbutt_copy_here_fade_moves() {
        let (a, b) = (SourceId(0), SourceId(1));
        let mut st = state(alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 5, 20)], 20);
        let tl0 = st.timeline.clone();
        let x = tl0.tracks[0].transitions[0];
        st.select_many(&[(0, 0), (0, 1)], false);
        st.playhead = 10;
        assert_eq!(st.verb("copy-here"), Some(Ok(())));
        assert_eq!(
            st.timeline.tracks[0].clips,
            alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(a, 0, 10, 10), Clip::new(b, 0, 5, 20), Clip::new(b, 0, 5, 30)]
        );
        assert_eq!(st.timeline.tracks[0].transitions, alloc::vec![Transition { at: 30, ..x }], "the fade moves to the copy's head, every field carried");
        assert_eq!(st.undo_depth(), 1);
        assert_eq!(st.verb("undo"), Some(Ok(())));
        assert_eq!(st.timeline, tl0, "one undo");
    }

    /// Z ends at 30, the copy's head: the fade has no open head, so it stays on the original and the word is refused.
    #[test]
    fn striaclipdupfromblackbutt_copy_head_butted_refused() {
        let (a, b) = (SourceId(0), SourceId(1));
        let mut st = state(alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 5, 20), Clip::new(a, 20, 23, 27)], 20);
        let tl0 = st.timeline.clone();
        st.select_many(&[(0, 0), (0, 1)], false);
        st.playhead = 10;
        assert_eq!(st.verb("copy-here"), Some(Err(EditError::Transition)));
        assert_eq!((st.timeline == tl0, st.undo_depth()), (true, 0), "state unchanged, the fade still on the original");
    }

    /// Z spans 30: the copy's carve would leave Z's head ending there, so the copy's head counts as butted.
    #[test]
    fn striaclipdupfromblackbutt_copy_head_inside_refused() {
        let (a, b) = (SourceId(0), SourceId(1));
        let mut st = state(alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 5, 20), Clip::new(a, 20, 24, 28)], 20);
        let tl0 = st.timeline.clone();
        st.select_many(&[(0, 0), (0, 1)], false);
        st.playhead = 10;
        assert_eq!(st.verb("copy-here"), Some(Err(EditError::Transition)));
        assert_eq!((st.timeline == tl0, st.undo_depth()), (true, 0));
    }

    /// `copy-here insert` shifts X off W's copy's tail: no drop, the retarget carries the fade to X's copy as before.
    #[test]
    fn striaclipdupfromblackbutt_insert_untouched() {
        let (a, b) = (SourceId(0), SourceId(1));
        let mut st = state(alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 5, 20)], 20);
        let x = st.timeline.tracks[0].transitions[0];
        st.select_many(&[(0, 0), (0, 1)], false);
        st.playhead = 10;
        assert_eq!(st.verb("copy-here insert"), Some(Ok(())));
        assert_eq!(
            st.timeline.tracks[0].clips,
            alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(a, 0, 10, 10), Clip::new(b, 0, 5, 30), Clip::new(b, 0, 5, 35)]
        );
        assert_eq!(st.timeline.tracks[0].transitions, alloc::vec![Transition { at: 30, ..x }]);
        assert_eq!(st.undo_depth(), 1);
    }

    /// The fade belongs to a clip NOT in the set: copy-here butting it stays refused, nothing taken off.
    #[test]
    fn striaclipdupfromblackbutt_unpicked_fade_untouched() {
        let (a, b) = (SourceId(0), SourceId(1));
        let mut st = state(alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 5, 20)], 20);
        let tl0 = st.timeline.clone();
        st.select(0, 0).unwrap();
        st.playhead = 10;
        assert_eq!(st.verb("copy-here"), Some(Err(EditError::Transition)));
        assert_eq!((st.timeline == tl0, st.undo_depth()), (true, 0));
    }
}
// ---- STRIACLIPDUPFROMBLACKINSIDE (LEDGER SR10034): a copy covering a picked clip's from-black head and ending inside the fade carries it to the copy's head (named tail block) ----
// `copy-here` of a set whose later clip X fades in from black laid an earlier clip's copy over X's head, ending INSIDE
// the fade (`at <= h < end < h + dur`): the overwrite carve cut X's head off before X's own copy was laid, so `place`'s
// retarget (`moved_cut`) found no head with X's source edge and the whole word was refused `EditError::Transition`.
// SR9959's `dup_unfade` now reads `dup_tail_on_fade`: a copy ending AT the head (SR9959, unchanged) or covering it and
// ending inside the fade. The fade comes off X before the ONE walk only where X's copy keeps an open head, and SR9250's
// `dup_edges` lays it WHOLE on the copy's head: the head the person overwrote loses its fade from black and the copy
// gains it, nothing cut or shortened. A copy ending at `h + dur` or later inside X is STRIACLIPDUPFROMBLACKPAST's (SR10042, file tail); one
// starting inside the fade (NLE-CLIP-DUP-FROMBLACK-SPLIT, refused `Handle`: X's head piece is too short) stays refused.
// `dup_faded` is the guard after the walk: every from-black `dup_unfade` took off must be a from-black on its copy's head
// in the pasted value, else the word is refused `Transition`, the state unchanged (the ONE commit has not run). FOLD:
// `dup_faded` and SR10025's `dup_kept` (the to-black side) are two halves of one rule (a fade taken off before the walk
// is laid again after it, or the word refuses), for the fold to join. Worked by hand, no case found where it fires: the
// drop runs only in Overwrite (a None paste refuses `Overlap` on any overlap), Overwrite never moves a clip, a carve
// remnant ends only at a copy's start, and `dup_head_butted` already counts a clip spanning the copy's head and a copy
// ending there; it is kept as the rule that a fade never vanishes.

/// Whether a copy of `items` on track `t` ends at the from-black head `h` of `tr`, or covers `h` and ends inside its fade or past it (SR10042, SR10052).
fn dup_tail_on_fade(tr: &crate::Track, t: usize, h: i64, items: &[(usize, crate::Kind, Clip)]) -> bool {
    let dur = tr.transitions.iter().find(|x| x.from_black && x.at == h).map_or(0, |x| x.dur);
    items.iter().any(|&(l, _, o)| l == t && (o.end() == h || (o.at <= h && h < o.end() && o.end() < h + dur) || dup_past_fade(tr, h, o))) // STRIACLIPDUPFROMBLACKPAST (SR10042): or ending at or past the fade's end (SR10052: past the clip's end too) (file tail)
}

impl EditorState {
    /// `tl` (the pasted value) when every from-black of `picks` that `base` took off is laid again on its copy's head;
    /// `EditError::Transition` otherwise.
    fn dup_faded(&self, base: &Timeline, tl: Timeline, picks: &[(usize, usize)], delta: i64, re: (usize, usize)) -> Result<Timeline, EditError> {
        for &(t, i) in picks {
            let Some(tr) = self.timeline.tracks.get(t) else { continue };
            let Some(c) = tr.clips.get(i) else { continue };
            let h = c.at;
            let fade = tr.transitions.iter().any(|x| x.from_black && x.at == h);
            let kept = base.tracks.get(t).is_some_and(|b| b.transitions.iter().any(|x| x.at == h));
            let laid = tl.tracks.get(dup_lane(t, re)).is_some_and(|d| d.transitions.iter().any(|x| x.from_black && x.at == h + delta));
            if fade && !kept && !laid {
                return Err(EditError::Transition);
            }
        }
        Ok(tl)
    }
}

#[cfg(test)]
mod striaclipdupfromblackinside_tests {
    use super::*;
    use crate::{Kind, Mode, SourceId, TransitionKind};

    /// One video track holding `v1` (sources A and B, 50 ticks each), a from-black of 2 ticks on the clip starting at `fade`.
    fn state(v1: Vec<Clip>, fade: i64) -> EditorState {
        let mut tl = Timeline::new(25);
        let _a = tl.add_source("A", 50);
        let _b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = v1;
        let tl = tl.add_transition_from_black(0, fade, TransitionKind::Dissolve, 2).unwrap();
        EditorState::new(tl)
    }

    /// W's copy lands at 11..21, over X's head and ending inside its fade (20..22): the fade moves whole to X's copy at 31.
    #[test]
    fn striaclipdupfromblackinside_copy_here_fade_moves() {
        let (a, b) = (SourceId(0), SourceId(1));
        let mut st = state(alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 5, 20)], 20);
        let tl0 = st.timeline.clone();
        let x = tl0.tracks[0].transitions[0];
        st.select_many(&[(0, 0), (0, 1)], false);
        st.playhead = 11;
        assert_eq!(st.verb("copy-here"), Some(Ok(())));
        assert_eq!(
            st.timeline.tracks[0].clips,
            alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(a, 0, 10, 11), Clip::new(b, 1, 5, 21), Clip::new(b, 0, 5, 31)]
        );
        assert_eq!(st.timeline.tracks[0].transitions, alloc::vec![Transition { at: 31, ..x }], "the fade moves whole to the copy's head, every field carried");
        assert_eq!(st.undo_depth(), 1);
        assert_eq!(st.verb("undo"), Some(Ok(())));
        assert_eq!(st.timeline, tl0, "one undo");
    }

    /// W's copy ends at 22 = the fade's end edge: since STRIACLIPDUPFROMBLACKPAST (SR10042) the fade moves whole to X's copy at 32.
    #[test]
    fn striaclipdupfromblackinside_fade_end_edge_moves() {
        let (a, b) = (SourceId(0), SourceId(1));
        let mut st = state(alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 5, 20)], 20);
        let tl0 = st.timeline.clone();
        st.select_many(&[(0, 0), (0, 1)], false);
        st.playhead = 12;
        assert_eq!(st.verb("copy-here"), Some(Ok(())));
        assert_eq!((st.timeline.tracks[0].clips.clone(), st.timeline.tracks[0].transitions.clone()), (alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(a, 0, 10, 12), Clip::new(b, 2, 5, 22), Clip::new(b, 0, 5, 32)], alloc::vec![Transition { at: 32, ..tl0.tracks[0].transitions[0] }]));
    }

    /// Z ends at 31, X's copy's head: the fade has no open head, so it stays on the original and the word is refused.
    #[test]
    fn striaclipdupfromblackinside_copy_head_butted_refused() {
        let (a, b) = (SourceId(0), SourceId(1));
        let mut st = state(alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 5, 20), Clip::new(a, 20, 23, 28)], 20);
        let tl0 = st.timeline.clone();
        st.select_many(&[(0, 0), (0, 1)], false);
        st.playhead = 11;
        assert_eq!(st.verb("copy-here"), Some(Err(EditError::Transition)));
        assert_eq!((st.timeline == tl0, st.undo_depth()), (true, 0), "state unchanged, the fade still on the original");
    }

    /// W's copy starts inside the fade too (21..22 in 20..24): X's head piece keeps the fade and is too short
    /// (NLE-CLIP-DUP-FROMBLACK-SPLIT): refused `Handle`, nothing taken off.
    #[test]
    fn striaclipdupfromblackinside_starts_inside_refused() {
        let (a, b) = (SourceId(0), SourceId(1));
        let mut st = state(alloc::vec![Clip::new(a, 0, 1, 0), Clip::new(b, 0, 5, 20)], 20);
        st.timeline = st.timeline.add_transition_from_black(0, 20, TransitionKind::Dissolve, 4).unwrap();
        let tl0 = st.timeline.clone();
        st.select_many(&[(0, 0), (0, 1)], false);
        st.playhead = 21;
        assert_eq!(st.verb("copy-here"), Some(Err(EditError::Handle)));
        assert_eq!((st.timeline == tl0, st.undo_depth()), (true, 0));
    }

    /// The fade belongs to a clip NOT in the set: a copy over its head stays refused, nothing taken off.
    #[test]
    fn striaclipdupfromblackinside_unpicked_fade_untouched() {
        let (a, b) = (SourceId(0), SourceId(1));
        let mut st = state(alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 5, 20)], 20);
        let tl0 = st.timeline.clone();
        st.select(0, 0).unwrap();
        st.playhead = 11;
        assert_eq!(st.verb("copy-here"), Some(Err(EditError::Transition)));
        assert_eq!((st.timeline == tl0, st.undo_depth()), (true, 0));
    }

    /// The guard alone: a from-black taken off the walk's start value and not laid on the copy's head refuses `Transition`;
    /// laid there, the pasted value passes through.
    #[test]
    fn striaclipdupfromblackinside_guard_refuses_lost_fade() {
        let (a, b) = (SourceId(0), SourceId(1));
        let st = state(alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 5, 20)], 20);
        let x = st.timeline.tracks[0].transitions[0];
        let picks = [(0, 0), (0, 1)];
        let items = [(0, Kind::Video, Clip::new(a, 0, 10, 11)), (0, Kind::Video, Clip::new(b, 0, 5, 31))];
        let base = st.timeline.remove_transition(0, 20).unwrap();
        let lost = base.paste_as(&items, Some(Mode::Overwrite)).unwrap();
        assert_eq!(st.dup_faded(&base, lost.clone(), &picks, 11, (0, 0)), Err(EditError::Transition));
        let laid = lost.put_transition(0, Transition { at: 31, ..x }).unwrap();
        assert_eq!(st.dup_faded(&base, laid.clone(), &picks, 11, (0, 0)), Ok(laid));
    }
}
// ---- STRIACLIPDUPFROMBLACKPAST (LEDGER SR10042): a copy covering a picked clip's from-black head and ending at or past the fade's end inside the clip carries it to the copy's head (named tail block) ----
// `copy-here` of a set whose later clip X fades in from black laid an earlier clip's copy over X's head, ending at or past
// the fade's end but still inside X (`at <= h`, `h + dur <= end < X.end()`): the overwrite carve cut X down to its remnant
// before X's own copy was laid, so `place`'s retarget (`moved_cut`) found no head with X's source edge and the whole word
// was refused `EditError::Transition`. SR10034's `dup_tail_on_fade` (the one test `dup_unfade` reads) now also asks
// `dup_past_fade`: the fade comes off X before the ONE walk where X's copy keeps an open head, and SR9250's `dup_edges`
// lays it WHOLE on the copy's head. The overwritten remnant of X starts on a plain cut from the earlier copy; the fade from
// black plays whole on X's copy. `dup_faded` stays the one rule after the walk. A copy covering X whole (ending at or past
// X's end) is STRIACLIPDUPFROMBLACKOVER's (SR10052, file tail).

/// Whether copy `o` covers the from-black head `h` of `tr` and ends at or past the fade's end (inside the clip, SR10042, or past its end, SR10052).
fn dup_past_fade(tr: &crate::Track, h: i64, o: Clip) -> bool {
    let Some(x) = tr.transitions.iter().find(|x| x.from_black && x.at == h) else { return false };
    o.at <= h && h + x.dur <= o.end() // STRIACLIPDUPFROMBLACKOVER (SR10052): past the clip's end too, the clip overwritten whole (file tail)
}

#[cfg(test)]
mod striaclipdupfromblackpast_tests {
    use super::*;
    use crate::{Kind, SourceId, TransitionKind};

    /// One video track holding `v1` (sources A and B, 50 ticks each), a from-black of 2 ticks on the clip starting at `fade`.
    fn state(v1: Vec<Clip>, fade: i64) -> EditorState {
        let mut tl = Timeline::new(25);
        let _a = tl.add_source("A", 50);
        let _b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = v1;
        let tl = tl.add_transition_from_black(0, fade, TransitionKind::Dissolve, 2).unwrap();
        EditorState::new(tl)
    }

    /// W's copy lands at 13..23, over X's head and past its fade (20..22): X's remnant B3..5 starts at 23 on a plain cut,
    /// the fade moves whole to X's copy at 33.
    #[test]
    fn striaclipdupfromblackpast_copy_here_fade_moves() {
        let (a, b) = (SourceId(0), SourceId(1));
        let mut st = state(alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 5, 20)], 20);
        let tl0 = st.timeline.clone();
        let x = tl0.tracks[0].transitions[0];
        st.select_many(&[(0, 0), (0, 1)], false);
        st.playhead = 13;
        assert_eq!(st.verb("copy-here"), Some(Ok(())));
        assert_eq!(
            st.timeline.tracks[0].clips,
            alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(a, 0, 10, 13), Clip::new(b, 3, 5, 23), Clip::new(b, 0, 5, 33)]
        );
        assert_eq!(st.timeline.tracks[0].transitions, alloc::vec![Transition { at: 33, ..x }], "the fade moves whole to the copy's head, every field carried");
        assert_eq!(st.undo_depth(), 1);
        assert_eq!(st.verb("undo"), Some(Ok(())));
        assert_eq!(st.timeline, tl0, "one undo");
    }

    /// W's copy ends at 24, X's last tick: X's remnant is B4..5 at 24, the fade moves whole to X's copy at 34.
    #[test]
    fn striaclipdupfromblackpast_last_tick_fade_moves() {
        let (a, b) = (SourceId(0), SourceId(1));
        let mut st = state(alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 5, 20)], 20);
        let x = st.timeline.tracks[0].transitions[0];
        st.select_many(&[(0, 0), (0, 1)], false);
        st.playhead = 14;
        assert_eq!(st.verb("copy-here"), Some(Ok(())));
        assert_eq!(
            st.timeline.tracks[0].clips,
            alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(a, 0, 10, 14), Clip::new(b, 4, 5, 24), Clip::new(b, 0, 5, 34)]
        );
        assert_eq!(st.timeline.tracks[0].transitions, alloc::vec![Transition { at: 34, ..x }]);
        assert_eq!(st.undo_depth(), 1);
    }

    /// W's copy covers X whole (15..25): since STRIACLIPDUPFROMBLACKOVER (SR10052) the fade moves whole to X's copy at 35.
    #[test]
    fn striaclipdupfromblackpast_whole_cover_moves() {
        let (a, b) = (SourceId(0), SourceId(1));
        let mut st = state(alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 5, 20)], 20);
        let tl0 = st.timeline.clone();
        st.select_many(&[(0, 0), (0, 1)], false);
        st.playhead = 15;
        assert_eq!(st.verb("copy-here"), Some(Ok(())));
        assert_eq!((st.timeline.tracks[0].clips.clone(), st.timeline.tracks[0].transitions.clone()), (alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(a, 0, 10, 15), Clip::new(b, 0, 5, 35)], alloc::vec![Transition { at: 35, ..tl0.tracks[0].transitions[0] }]));
    }

    /// Z ends at 33, X's copy's head: the fade has no open head, so it stays on the original and the word is refused.
    #[test]
    fn striaclipdupfromblackpast_copy_head_butted_refused() {
        let (a, b) = (SourceId(0), SourceId(1));
        let mut st = state(alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 5, 20), Clip::new(a, 20, 23, 30)], 20);
        let tl0 = st.timeline.clone();
        st.select_many(&[(0, 0), (0, 1)], false);
        st.playhead = 13;
        assert_eq!(st.verb("copy-here"), Some(Err(EditError::Transition)));
        assert_eq!((st.timeline == tl0, st.undo_depth()), (true, 0), "state unchanged, the fade still on the original");
    }

    /// The fade belongs to a clip NOT in the set: a copy over its head and past its fade stays refused, nothing taken off.
    #[test]
    fn striaclipdupfromblackpast_unpicked_fade_untouched() {
        let (a, b) = (SourceId(0), SourceId(1));
        let mut st = state(alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 5, 20)], 20);
        let tl0 = st.timeline.clone();
        st.select(0, 0).unwrap();
        st.playhead = 13;
        assert_eq!(st.verb("copy-here"), Some(Err(EditError::Transition)));
        assert_eq!((st.timeline == tl0, st.undo_depth()), (true, 0));
    }

    /// The predicate alone: covering 20 and ending at 22 or 24 (inside X, 20..25) is past the fade, and since SR10052 so is
    /// ending at 25 (X's end); ending at 21 (inside the fade, SR10034's) or starting after the head is not.
    #[test]
    fn striaclipdupfromblackpast_predicate() {
        let (a, b) = (SourceId(0), SourceId(1));
        let st = state(alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 5, 20)], 20);
        let tr = &st.timeline.tracks[0];
        assert!(dup_past_fade(tr, 20, Clip::new(a, 0, 10, 12)));
        assert!(dup_past_fade(tr, 20, Clip::new(a, 0, 10, 14)));
        assert!(!dup_past_fade(tr, 20, Clip::new(a, 0, 10, 11)));
        assert!(dup_past_fade(tr, 20, Clip::new(a, 0, 10, 15)));
        assert!(!dup_past_fade(tr, 20, Clip::new(a, 0, 3, 21)));
    }
}
// ---- STRIACLIPDUPFROMBLACKOVER (LEDGER SR10052): a copy covering a picked clip whole carries its from-black to the clip's copy (named tail block) ----
// `copy-here` of a set whose later clip X fades in from black laid an earlier clip's copy over X WHOLE (`at <= h`, ending at
// or past X's end): the overwrite carve dropped X before X's own copy was laid, so `place`'s retarget (`moved_cut`) found
// no head with X's source edge and the whole word was refused `EditError::Transition`. SR10042's `dup_past_fade` loses its
// one bound (`end < X.end()`): the fade comes off X before the ONE walk where X's copy keeps an open head, and SR9250's
// `dup_edges` lays it WHOLE on the copy's head. X is overwritten whole and the fade from black plays whole on X's copy.
// `dup_tail_on_fade`, `dup_unfade`, `dup_head_butted`, `dup_edges` and `dup_faded` (still the one rule after the walk) are
// unchanged. Worked by hand: a butted copy head keeps the fade and refuses as before; a to-black on X's tail now comes off
// too and is laid on X's copy's tail (STRIACLIPDUPTOBLACKOVER, SR10112, file tail); a
// copy-here at X's own head (delta 0) and a later clip's copy covering X after X's copy is laid (delta below 0) took the
// retarget road and now take the off-then-`dup_edges` road, to the same result, pinned below.

#[cfg(test)]
mod striaclipdupfromblackover_tests {
    use super::*;
    use crate::{Kind, SourceId, TransitionKind};

    /// One video track holding `v1` (sources A and B, 50 ticks each), a from-black of 2 ticks on the clip starting at `fade`.
    fn state(v1: Vec<Clip>, fade: i64) -> EditorState {
        let mut tl = Timeline::new(25);
        let _a = tl.add_source("A", 50);
        let _b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = v1;
        let tl = tl.add_transition_from_black(0, fade, TransitionKind::Dissolve, 2).unwrap();
        EditorState::new(tl)
    }

    /// W's copy lands at 15..25, exactly over X (20..25): X is gone from the lane, the fade moves whole to X's copy at 35.
    #[test]
    fn striaclipdupfromblackover_whole_cover_fade_moves() {
        let (a, b) = (SourceId(0), SourceId(1));
        let mut st = state(alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 5, 20)], 20);
        let tl0 = st.timeline.clone();
        let x = tl0.tracks[0].transitions[0];
        st.select_many(&[(0, 0), (0, 1)], false);
        st.playhead = 15;
        assert_eq!(st.verb("copy-here"), Some(Ok(())));
        assert_eq!(
            st.timeline.tracks[0].clips,
            alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(a, 0, 10, 15), Clip::new(b, 0, 5, 35)]
        );
        assert_eq!(st.timeline.tracks[0].transitions, alloc::vec![Transition { at: 35, ..x }], "the fade moves whole to the copy's head, every field carried");
        assert_eq!(st.undo_depth(), 1);
        assert_eq!(st.verb("undo"), Some(Ok(())));
        assert_eq!(st.timeline, tl0, "one undo");
    }

    /// W's copy at 16..26 runs past X's end into Y (A20..25 at 25, not picked): Y keeps A21..25 at 26, the fade moves to 36.
    #[test]
    fn striaclipdupfromblackover_past_end_fade_moves() {
        let (a, b) = (SourceId(0), SourceId(1));
        let mut st = state(alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 5, 20), Clip::new(a, 20, 25, 25)], 20);
        let x = st.timeline.tracks[0].transitions[0];
        st.select_many(&[(0, 0), (0, 1)], false);
        st.playhead = 16;
        assert_eq!(st.verb("copy-here"), Some(Ok(())));
        assert_eq!(
            st.timeline.tracks[0].clips,
            alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(a, 0, 10, 16), Clip::new(a, 21, 25, 26), Clip::new(b, 0, 5, 36)]
        );
        assert_eq!(st.timeline.tracks[0].transitions, alloc::vec![Transition { at: 36, ..x }]);
        assert_eq!(st.undo_depth(), 1);
    }

    /// Z ends at 35, X's copy's head: the fade has no open head, so it stays on the original and the word is refused.
    #[test]
    fn striaclipdupfromblackover_copy_head_butted_refused() {
        let (a, b) = (SourceId(0), SourceId(1));
        let mut st = state(alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 5, 20), Clip::new(a, 20, 23, 32)], 20);
        let tl0 = st.timeline.clone();
        st.select_many(&[(0, 0), (0, 1)], false);
        st.playhead = 15;
        assert_eq!(st.verb("copy-here"), Some(Err(EditError::Transition)));
        assert_eq!((st.timeline == tl0, st.undo_depth()), (true, 0), "state unchanged, the fade still on the original");
    }

    /// X also fades to black at 25: since STRIACLIPDUPTOBLACKOVER (SR10112) W's copy covering X whole takes the to-black off
    /// too, and both fades are laid on X's copy (from-black at 35, to-black at 40).
    #[test]
    fn striaclipdupfromblackover_to_black_tail_moves() {
        let (a, b) = (SourceId(0), SourceId(1));
        let mut st = state(alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 5, 20)], 20);
        st.timeline = st.timeline.add_transition_to_black(0, 25, TransitionKind::Dissolve, 2).unwrap();
        let (f, k) = (st.timeline.tracks[0].transitions[0], st.timeline.tracks[0].transitions[1]);
        st.select_many(&[(0, 0), (0, 1)], false);
        st.playhead = 15;
        assert_eq!(st.verb("copy-here"), Some(Ok(())));
        assert_eq!(
            st.timeline.tracks[0].clips,
            alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(a, 0, 10, 15), Clip::new(b, 0, 5, 35)]
        );
        assert_eq!(st.timeline.tracks[0].transitions, alloc::vec![Transition { at: 35, ..f }, Transition { at: 40, ..k }], "neither fade lost");
        assert_eq!(st.undo_depth(), 1);
    }

    /// The fade belongs to a clip NOT in the set: a copy over it whole stays refused, nothing taken off.
    #[test]
    fn striaclipdupfromblackover_unpicked_fade_untouched() {
        let (a, b) = (SourceId(0), SourceId(1));
        let mut st = state(alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 5, 20)], 20);
        let tl0 = st.timeline.clone();
        st.select(0, 0).unwrap();
        st.playhead = 15;
        assert_eq!(st.verb("copy-here"), Some(Err(EditError::Transition)));
        assert_eq!((st.timeline == tl0, st.undo_depth()), (true, 0));
    }

    /// Delta 0: X alone, playhead 20, X's copy lands exactly on X. The fade comes off and `dup_edges` lays it back at 20:
    /// the same timeline as before (today's retarget moved it to the copy at 20), one undo step.
    #[test]
    fn striaclipdupfromblackover_delta_zero_same() {
        let (a, b) = (SourceId(0), SourceId(1));
        let mut st = state(alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 5, 20)], 20);
        let tl0 = st.timeline.clone();
        st.select(0, 1).unwrap();
        st.playhead = 20;
        assert_eq!(st.verb("copy-here"), Some(Ok(())));
        assert_eq!(st.timeline, tl0, "X's copy on X, the fade whole at 20");
        assert_eq!(st.undo_depth(), 1);
    }

    /// Delta below 0: X B0..5 at 20 and Y A0..10 at 30 picked, playhead 10: X's copy at 10..15 is laid first, Y's copy at
    /// 20..30 covers X whole. The fade comes off and `dup_edges` lays it at 10 (today's retarget moved it there too).
    #[test]
    fn striaclipdupfromblackover_delta_below_zero_same() {
        let (a, b) = (SourceId(0), SourceId(1));
        let mut st = state(alloc::vec![Clip::new(b, 0, 5, 20), Clip::new(a, 0, 10, 30)], 20);
        let x = st.timeline.tracks[0].transitions[0];
        st.select_many(&[(0, 0), (0, 1)], false);
        st.playhead = 10;
        assert_eq!(st.verb("copy-here"), Some(Ok(())));
        assert_eq!(
            st.timeline.tracks[0].clips,
            alloc::vec![Clip::new(b, 0, 5, 10), Clip::new(a, 0, 10, 20), Clip::new(a, 0, 10, 30)]
        );
        assert_eq!(st.timeline.tracks[0].transitions, alloc::vec![Transition { at: 10, ..x }]);
        assert_eq!(st.undo_depth(), 1);
    }

    /// The predicate alone: covering 20 and ending at 25 (X's end) or 30 (past it) counts; ending at 21 (inside the fade)
    /// or starting at 21 (after the head) does not.
    #[test]
    fn striaclipdupfromblackover_predicate() {
        let (a, b) = (SourceId(0), SourceId(1));
        let st = state(alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 5, 20)], 20);
        let tr = &st.timeline.tracks[0];
        assert!(dup_past_fade(tr, 20, Clip::new(a, 0, 10, 15)));
        assert!(dup_past_fade(tr, 20, Clip::new(a, 0, 10, 20)));
        assert!(!dup_past_fade(tr, 20, Clip::new(a, 0, 10, 11)));
        assert!(!dup_past_fade(tr, 20, Clip::new(a, 0, 3, 21)));
    }
}
// ---- STRIACLIPDUPTOBLACKINSERT (LEDGER SR10025): a to-black taken off before the walk and not laid again refuses the word (named tail block) ----
// SR9967's `dup_unblack` decides on the ticks BEFORE the paste walk, so a clip that an insert shifts (or an overwrite carve
// cuts) ONTO the copy's tail is not seen there; SR9250's `dup_edges` then finds that tail butted and lays the fade nowhere,
// and the word answered Ok with the to-black gone. `dup_kept` reads the value after the walk: every to-black on a picked
// clip's end that `base` no longer carries must be on that clip's copy's tail (`end + delta`, its landing lane), else the
// whole word is refused `EditError::Transition`, the state unchanged (`dup_to`'s ONE commit has not run). Carrying the fade
// to an open end of the shifted layout (NLE-CLIP-DUP-TOBLACK-INSERT-CARRY) is owed.
impl EditorState {
    /// `tl` (the pasted value) when every to-black of `picks` that `base` took off is laid again on its copy's tail;
    /// `EditError::Transition` otherwise.
    fn dup_kept(&self, base: &Timeline, tl: Timeline, picks: &[(usize, usize)], delta: i64, re: (usize, usize)) -> Result<Timeline, EditError> {
        for &(t, i) in picks {
            let Some(tr) = self.timeline.tracks.get(t) else { continue };
            let Some(c) = tr.clips.get(i) else { continue };
            let e = c.end();
            let black = tr.transitions.iter().any(|x| x.to_black && x.at == e);
            let kept = base.tracks.get(t).is_some_and(|b| b.transitions.iter().any(|x| x.at == e));
            let laid = tl.tracks.get(dup_lane(t, re)).is_some_and(|d| d.transitions.iter().any(|x| x.to_black && x.at == e + delta));
            if black && !kept && !laid {
                return Err(EditError::Transition);
            }
        }
        Ok(tl)
    }
}

#[cfg(test)]
mod striaclipduptoblackinsert_tests {
    use super::*;
    use crate::{Kind, SourceId, TransitionKind};

    /// One video track holding `v1` (sources A and B, 50 ticks each), a to-black of 2 ticks on the clip ending at `black`.
    fn state(v1: Vec<Clip>, black: i64) -> EditorState {
        let mut tl = Timeline::new(25);
        let _a = tl.add_source("A", 50);
        let _b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = v1;
        let tl = tl.add_transition_to_black(0, black, TransitionKind::Dissolve, 2).unwrap();
        EditorState::new(tl)
    }

    /// X 0..10, Y 15..20 (to-black at 20), Z 25..30: `dup-ripple` lays X' at 20 (Z to 35), Y' at 35 (Z to 40), so Z
    /// butts Y''s tail at 40 and the fade has nowhere to go: refused, nothing changed.
    #[test]
    fn striaclipduptoblackinsert_insert_shift_onto_tail_refused() {
        let (a, b) = (SourceId(0), SourceId(1));
        let mut st = state(alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 5, 15), Clip::new(a, 20, 25, 25)], 20);
        let tl0 = st.timeline.clone();
        st.select_many(&[(0, 0), (0, 1)], false);
        assert_eq!(st.verb("dup-ripple"), Some(Err(EditError::Transition)));
        assert_eq!((st.timeline == tl0, st.undo_depth()), (true, 0), "state unchanged, the fade still on Y");
    }

    /// Y 0..10 (to-black at 10), W 15..25: `copy-here` at 10 carves 10..20, W's remnant starts at 20, the copy's tail.
    #[test]
    fn striaclipduptoblackinsert_carve_onto_tail_refused() {
        let (a, b) = (SourceId(0), SourceId(1));
        let mut st = state(alloc::vec![Clip::new(b, 0, 10, 0), Clip::new(a, 0, 10, 15)], 10);
        let tl0 = st.timeline.clone();
        st.select(0, 0).unwrap();
        st.playhead = 10;
        assert_eq!(st.verb("copy-here"), Some(Err(EditError::Transition)));
        assert_eq!((st.timeline == tl0, st.undo_depth()), (true, 0), "state unchanged, the fade still on Y");
    }

    /// As the shift case but Z at 30: it lands at 45, the copy's tail at 40 stays open and the fade moves there.
    #[test]
    fn striaclipduptoblackinsert_insert_open_tail_moves() {
        let (a, b) = (SourceId(0), SourceId(1));
        let mut st = state(alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 5, 15), Clip::new(a, 20, 25, 30)], 20);
        let x = st.timeline.tracks[0].transitions[0];
        st.select_many(&[(0, 0), (0, 1)], false);
        assert_eq!(st.verb("dup-ripple"), Some(Ok(())));
        assert_eq!(st.timeline.tracks[0].clips[4], Clip::new(a, 20, 25, 45), "Z rippled by both copies");
        assert_eq!(st.timeline.tracks[0].transitions, alloc::vec![Transition { at: 40, ..x }], "the fade on Y''s copy's tail, every field carried");
        assert_eq!(st.undo_depth(), 1);
    }
}
// ---- STRIATOPTAILREVERSE (LEDGER SR10010): a timeline edge to a tick as the source edge and tick (named tail block) ----
// `top` / `tail` / `extend` (and their ripples) name a TIMELINE edge; the model's trim ops move a SOURCE edge. On a reversed
// clip the two differ (its `src_out` shows at the start), so the words take the source edge and tick from THE pair the `[` /
// `]` words already read: `timeline_edge` (swap + negate on a reversed clip) over `edge_delta` (the source delta putting the
// edge at the tick). Forward the tick is `src_in + floor((t - at) * rate)`, exactly `Clip::key_tick(t)`, so every forward value
// is the old one. Reversed B 0..10 at 10, tick 13 (shows 6): `top` is `trim_out` at 7 (B 0..7 at 13), `tail` `trim_in` at 7.

/// STRIATOPTAILREVERSE (SR10010): the source edge and source tick that put `c`'s timeline `edge` at tick `t`.
fn trim_target(c: &Clip, edge: Edge, t: i64) -> (Edge, i64) {
    let (e, d) = timeline_edge(Some(*c), edge, edge_delta(c, edge, t));
    let base = match e {
        Edge::In => c.src_in,
        Edge::Out => c.src_out,
    };
    (e, base + d)
}

// ---- STRIASPEEDPITCHPRESERVE (LEDGER SR9921): the `pitch` word — the selected clip keeps its pitch at its speed, ONE commit (named tail block) ----
// `pitch` toggles the selected clip's `keep_pitch` through `Timeline::set_keep_pitch` (its `at`, window, rate and length
// stay): ONE commit, so undo restores the whole pre-op timeline; a refusal (`NoClip`, `Pitch` for a reversed clip or one
// outside 0.25x..4x) leaves the state. The render hears a kept clip through audio_core's one time stretch (Stria nle.rs tail).
impl EditorState {
    /// Toggle the selected clip between a kept pitch and tape pitch (ONE commit).
    pub fn keep_pitch_selected(&mut self) -> Result<(), EditError> {
        let (track, idx) = self.selection.ok_or(EditError::NoClip)?;
        let keep = !self.selected().ok_or(EditError::NoClip)?.keep_pitch;
        let tl = self.timeline.set_keep_pitch(track, idx, keep)?;
        self.commit(tl)?;
        Ok(())
    }
    /// The `pitch` word of [`EditorState::verb`]; `None`: not this word.
    fn pitch_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        (v == "pitch").then(|| self.keep_pitch_selected())
    }
}

// ---- STRIAGAPSKEEPALL (LEDGER SR9829): `close-gaps keep all` / `close-gaps keep sync` through the one commit (named tail block) ----
// SR9028's keep rule on the all-tracks close (`Timeline::close_gaps_keep_all`) and the sync close
// (`Timeline::close_gaps_keep_sync`): no selection is needed, each is ONE commit (one undo step), a refusal commits nothing,
// and nothing to close commits nothing. Any other `close-gaps keep <x>` is not these words.
impl EditorState {
    /// Close every gap on every track, keeping each faded gap open (one commit; nothing to close commits nothing).
    pub fn close_gaps_keep_all(&mut self) -> Result<(), EditError> {
        let tl = self.timeline.close_gaps_keep_all().map_err(|(_, e)| e)?;
        if tl != self.timeline {
            self.commit(tl)?;
        }
        Ok(())
    }
    /// Close every span empty on every track, keeping each one whose close would drop a black fade (one commit).
    pub fn close_gaps_keep_sync(&mut self) -> Result<(), EditError> {
        let tl = self.timeline.close_gaps_keep_sync()?;
        if tl != self.timeline {
            self.commit(tl)?;
        }
        Ok(())
    }
    /// The `close-gaps keep all` / `close-gaps keep sync` words of [`EditorState::verb`]; `None` for any other word.
    fn gaps_keep_all_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let w = v.split_ascii_whitespace();
        if w.clone().eq(["close-gaps", "keep", "all"]) {
            return Some(self.close_gaps_keep_all());
        }
        if w.eq(["close-gaps", "keep", "sync"]) {
            return Some(self.close_gaps_keep_sync());
        }
        None
    }
}

// ---- STRIATITLESTYLEHOVER (LEDGER SR9910): a clip's title style and the one style line (named tail block) ----
// NLE-TITLE-STYLE-HOVER: a title clip, selected or dwelt under the pointer, names its style on the face's idle line. The
// per-clip lookup [`EditorState::clip_title_style`] is the one `selected_title_style` and `title_style` read; the text
// [`title_style_line`] is the one SR9077's step note and the face's reel line (`Face::clip_reel_line`) write.

/// STRIATITLESTYLEHOVER: the one style line, `title style: <size> <align> <RRGGBB>` (e.g. `title style: 10 centre FFFFFF`).
pub fn title_style_line(s: crate::TitleStyle) -> String {
    format!("title style: {}", s.words())
}

impl EditorState {
    /// STRIATITLESTYLEHOVER: clip `c`'s title source's style; `None` for a media reel or a missing source.
    pub fn clip_title_style(&self, c: Clip) -> Option<crate::TitleStyle> {
        self.timeline.source(c.src).filter(|s| s.title.is_some()).map(|s| s.title_style)
    }
}

#[cfg(test)]
mod striatitlestylehover_tests {
    use super::*;
    use crate::{Kind, TitleAlign, TitleStyle};

    /// A title clip reads its style, a media clip none; the line is SR9077's note text; the selected lookup rides it.
    #[test]
    fn striatitlestylehover_clip_title_style() {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0)];
        let mut st = EditorState::new(tl);
        st.seek(10);
        assert_eq!(st.add_title("Hello", 25), Ok(()));
        let title = st.selected().expect("the title clip selected");
        let media = st.timeline.tracks[0].clips[0];
        assert_eq!(st.clip_title_style(title), Some(TitleStyle::DEFAULT));
        assert_eq!(st.clip_title_style(media), None, "a media reel has no title style");
        assert_eq!(title_style_line(TitleStyle::DEFAULT), "title style: 10 centre FFFFFF");
        assert_eq!(title_style_line(TitleStyle { size: 15, align: TitleAlign::Left, ink: [0xFF, 0xCC, 0x00] }), "title style: 15 left FFCC00");
        assert_eq!(st.verb("title-ink"), Some(Ok(())));
        assert_eq!(st.selected_title_style().ok(), st.clip_title_style(title));
        let d = st.undo_depth();
        let now = st.clip_title_style(title).unwrap();
        assert_eq!(st.title_style(now), Ok(()), "the same style");
        assert_eq!(st.undo_depth(), d, "no step for the same style");
    }
}

// ---- STRIAVIEWSTATEAUTOSAVE (LEDGER SR9927): the kept source monitor read without writing (named tail block) ----
// The pair [`EditorState::keep_source_mon`] writes onto the document, read through `&self`, so the host face can build the
// timeline AS SAVED as a clone (its autosave text) without touching the live timeline, `dirty` or the undo stack.

impl EditorState {
    /// The loaded monitor as the document keeps it: `(reel, source playhead)`, or none when nothing is loaded.
    pub fn source_mon_kept(&self) -> Option<(alloc::string::String, i64)> {
        self.source.as_ref().and_then(|m| self.timeline.source(m.src).map(|s| (s.reel.clone(), m.at)))
    }
}
// ---- STRIAWATCHRELINKSAVE (LEDGER SR9931): a relinked movie reel's file on the document (named tail block) ----
// The host face's `relink` reopens a movie reel from another file and keeps that file on the document
// ([`crate::Source::media_path`], `edl`'s `* UNA MEDIAPATH`) through [`EditorState::keep_media_path`]: SR9180's road, no
// commit and no undo step (the session shows the new file whatever the undo stack holds), the face reads dirty, and
// undo / redo carry it across their snapshot swaps (`carry_source_marks`).

impl EditorState {
    /// Source `src`'s file set to `path` on the document, with no undo step. Refused by name: no such source
    /// `EditError::NoSource`; a title or an image-sequence reel `EditError::Kind` (neither is a movie file).
    pub fn keep_media_path(&mut self, src: crate::SourceId, path: alloc::string::String) -> Result<(), EditError> {
        let s = self.timeline.sources.iter_mut().find(|s| s.id == src).ok_or(EditError::NoSource)?;
        if s.title.is_some() || s.seq_path.is_some() {
            return Err(EditError::Kind);
        }
        s.media_path = Some(path);
        Ok(())
    }
}

#[cfg(test)]
mod striawatchrelinksave_tests {
    use super::*;
    use crate::{Kind, SourceId};

    /// A's file kept with no undo step; an edit, its undo and its redo keep it; a title or sequence reel and an unknown
    /// source are refused with the timeline untouched.
    #[test]
    fn striawatchrelinksave_keep_media_path_no_undo_step_survives_undo() {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        tl.sources[1].seq_path = Some(alloc::string::String::from("/m/b_%04d.png"));
        let mut st = EditorState::new(tl);
        st.seek(5);
        assert_eq!(st.verb("mark in"), Some(Ok(())));
        assert_eq!(st.undo_depth(), 1);
        assert_eq!(st.keep_media_path(a, "/m/A2.mp4".into()), Ok(()));
        assert_eq!(st.undo_depth(), 1, "no undo step");
        let want = Some(alloc::string::String::from("/m/A2.mp4"));
        assert_eq!(st.timeline.source(a).map(|s| s.media_path.clone()), Some(want.clone()));
        assert!(st.undo());
        assert_eq!(st.timeline.marks, (None, None), "the mark undone");
        assert_eq!(st.timeline.source(a).map(|s| s.media_path.clone()), Some(want.clone()), "the file kept across undo");
        assert!(st.redo());
        assert_eq!(st.timeline.source(a).map(|s| s.media_path.clone()), Some(want), "and across redo");
        let before = st.timeline.clone();
        assert_eq!(st.keep_media_path(b, "/m/B.mp4".into()), Err(EditError::Kind), "a sequence reel");
        assert_eq!(st.keep_media_path(SourceId(9), "/m/Z.mp4".into()), Err(EditError::NoSource));
        assert_eq!(st.timeline, before);
    }
}
// ---- STRIASNAPSHOTEDL (LEDGER SR9918): the store read and installed (named tail block) ----
// The face's save writes the kept versions after the document (`edl::write_kept`, through [`EditorState::snapshots_kept`]);
// its open reads them back (`edl::parse_kept`) and installs them here. Each version is re-keyed onto the live timeline's
// source ids by reel (a reloaded version numbers its reels densely, so after a purge its ids could name another reel: a
// wrong picture), then kept through the parent's [`EditorState::snapshot`] with it swapped in: the one name rule, a same
// name replaced, the oldest dropped past `SNAPSHOT_MAX`. No commit: undo, redo and the timeline are unchanged.

impl EditorState {
    /// STRIASNAPSHOTEDL: the kept versions, oldest first (name, timeline).
    pub fn snapshots_kept(&self) -> &[(String, Timeline)] {
        &self.snapshots
    }
    /// STRIASNAPSHOTEDL: keep each `(name, timeline)` in order through [`EditorState::snapshot`], re-keyed by reel onto the
    /// live timeline; the first refusal is returned (the versions before it stay kept). No commit.
    pub fn keep_snapshots(&mut self, kept: Vec<(String, Timeline)>) -> Result<(), EditError> {
        for (name, t) in kept {
            let t = snapshot_rekey(t, &self.timeline);
            let live = core::mem::replace(&mut self.timeline, t);
            let r = self.snapshot(&name);
            self.timeline = live;
            r?;
        }
        Ok(())
    }
}

/// STRIASNAPSHOTEDL: `t` with every source id (`Source::id`, `Clip::src`) moved to `main`'s id for the same reel; a reel
/// `main` lacks takes a fresh id above both timelines' highest.
fn snapshot_rekey(mut t: Timeline, main: &Timeline) -> Timeline {
    let mut next = main.sources.iter().chain(t.sources.iter()).map(|s| s.id.0 + 1).max().unwrap_or(0);
    let mut map: Vec<(crate::SourceId, crate::SourceId)> = Vec::new();
    for s in &t.sources {
        let to = match main.source_by_reel(&s.reel) {
            Some(m) => m.id,
            None => {
                next += 1;
                crate::SourceId(next - 1)
            }
        };
        map.push((s.id, to));
    }
    let key = |id: crate::SourceId| map.iter().find(|m| m.0 == id).map_or(id, |m| m.1);
    for s in t.sources.iter_mut() {
        s.id = key(s.id);
    }
    for tr in t.tracks.iter_mut() {
        for c in tr.clips.iter_mut() {
            c.src = key(c.src);
        }
    }
    t
}
// ---- STRIAPROXYWATCHLENGTH (LEDGER SR9958): a reel's length set to its file's in ONE commit (named tail block) ----
// The host's watch reloads a reel whose file changed on disk; when the file's length moved, the document's
// `Source.duration` (every trim, handle and `validate` limit) still reads the old one. The host's typed word `reel-length`
// adopts the open file's length through [`EditorState::set_source_lengths`], in STRIASEQFACE `set_seq_rate`'s shape:
// clone, set, `validate`, ONE commit (one undo step, history word `reel-length`).
impl EditorState {
    /// Each `(src, ticks)` sets that source's length in ONE commit. A reel whose new length leaves a clip past its end
    /// (`Timeline::validate`, `EditError::OutOfSource`) keeps its length and answers the error; no such source answers
    /// `NoSource`; a kept or already equal one answers its old length. Nothing changed commits nothing. Refused as a whole
    /// only by `commit` (a locked track's guard).
    pub fn set_source_lengths(&mut self, lens: &[(crate::SourceId, i64)]) -> Result<Vec<(crate::SourceId, Result<i64, EditError>)>, EditError> {
        let mut tl = self.timeline.clone();
        let (mut out, mut changed) = (Vec::new(), false);
        for &(src, dur) in lens {
            let Some(s) = tl.sources.iter_mut().find(|s| s.id == src) else {
                out.push((src, Err(EditError::NoSource)));
                continue;
            };
            let old = core::mem::replace(&mut s.duration, dur);
            if old == dur {
                out.push((src, Ok(old)));
                continue;
            }
            match tl.validate() {
                Ok(()) => {
                    changed = true;
                    out.push((src, Ok(old)));
                }
                Err(e) => {
                    if let Some(s) = tl.sources.iter_mut().find(|s| s.id == src) {
                        s.duration = old;
                    }
                    out.push((src, Err(e)));
                }
            }
        }
        if changed {
            self.hist.word = Some(String::from("reel-length"));
            let r = self.commit(tl);
            if r.is_err() {
                self.hist.word = None;
            }
            r?;
        }
        Ok(out)
    }
}

#[cfg(test)]
mod striaproxywatchlength_tests {
    use super::*;
    use crate::Kind;

    fn state() -> (EditorState, crate::SourceId, crate::SourceId) {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 13, 33, 0), Clip::new(b, 0, 10, 20)];
        (EditorState::new(tl), a, b)
    }

    /// STRIAPROXYWATCHLENGTH M3: A lengthens and B (a clip to 10) shortens to 30 in ONE commit named `reel-length`; undo
    /// restores both.
    #[test]
    fn striaproxywatchlength_lengthen_and_shorten_one_commit() {
        let (mut st, a, b) = state();
        let r = st.set_source_lengths(&[(a, 60), (b, 30)]).unwrap();
        assert_eq!(r, alloc::vec![(a, Ok(50)), (b, Ok(50))]);
        assert_eq!((st.timeline.source(a).unwrap().duration, st.timeline.source(b).unwrap().duration), (60, 30));
        assert_eq!(st.undo_depth(), 1);
        assert_eq!(st.hist.undo.last().cloned().flatten().as_deref(), Some("reel-length"));
        assert!(st.undo());
        assert_eq!((st.timeline.source(a).unwrap().duration, st.timeline.source(b).unwrap().duration), (50, 50));
    }

    /// STRIAPROXYWATCHLENGTH M3: A shortened to 30 leaves its clip [13, 33) past the end: refused `OutOfSource`, A keeps 50,
    /// nothing commits; an equal length and an unknown source commit nothing either.
    #[test]
    fn striaproxywatchlength_past_a_clip_equal_and_unknown_commit_nothing() {
        let (mut st, a, b) = state();
        let r = st.set_source_lengths(&[(a, 30)]).unwrap();
        assert_eq!(r, alloc::vec![(a, Err(EditError::OutOfSource))]);
        assert_eq!((st.timeline.source(a).unwrap().duration, st.undo_depth()), (50, 0));
        let r = st.set_source_lengths(&[(b, 50), (crate::SourceId(99), 10)]).unwrap();
        assert_eq!(r, alloc::vec![(b, Ok(50)), (crate::SourceId(99), Err(EditError::NoSource))]);
        assert_eq!(st.undo_depth(), 0);
    }
}

// ---- STRIALOCKGUARDINDEX (LEDGER SR9835): the one commit's body, the lock guard reading the edit's track map (named tail block) ----
// `commit` is this fn's delegate with `None` (the identity: no track moved). The four track-list ops (`add_track`,
// `remove_track`, `move_track`, `dup_track`) pass their SR955 `TrackMap`, so `Timeline::lock_guard_by` pairs each locked
// track of the value before with its own track after (a removed locked track is refused `Locked`; a locked track that only
// moved index passes). No state is kept: the map is an argument.
impl EditorState {
    /// THE one edit path with the track map of the edit (`None`: the identity): the guard, the undo push, `settle`.
    #[must_use] fn commit_mapped(&mut self, tl: Timeline, map: Option<TrackMap>) -> Result<(), EditError> {
        self.timeline.lock_guard_by(&tl, &|t| map.map_or_else(|| self.timeline.channel_to(&tl, t), |m| m.fwd(t)))?; // STRIALOCKGUARDREPLACE (SR9855): no map (a whole replace too) pairs each locked track by its channel, the identity when the kinds are unchanged (lib.rs tail)
        let old = core::mem::replace(&mut self.timeline, tl);
        self.undo.push(old);
        self.hist.pushed();
        if self.undo.len() > UNDO_MAX {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.commits = self.commits.wrapping_add(1);
        self.map_commit();
        self.settle();
        Ok(())
    }
}
// ---- STRIATRACKOPLOCKPICKS (LEDGER SR9847): a refused track-list commit puts the picks back (named tail block) ----
// The four track-list ops (`add_track`, `remove_track`, `move_track`, `dup_track`) remap the held picks (selection, set,
// selected transition, insert target) BEFORE their commit, because `commit_mapped`'s `settle` must see them in the new
// track order (moved below the commit, `settle` keeps or drops unshifted picks against the wrong tracks). When the commit
// refuses (`lock_guard_by`: a locked track removed is `Locked`), the timeline is unchanged but the picks had already
// moved onto other tracks' clips. Each op now takes `held_picks` before its remap and commits through `commit_held`,
// which puts them back on a refusal; on success it is `commit_mapped` unchanged. FOLD NOTES: exec-rmbp-striatrackpick (a
// held track pick) and SR9831 striaclipboardstaletrack (`clip_from`, remapped by `retrack` / `retrack_swap` / the dup shift)
// each join `HeldPicks` at the fold, or a refused track op leaves that state moved.

/// STRIATRACKOPLOCKPICKS: the held picks a track-list op remaps: (selection, set, transition, target).
type HeldPicks = (Option<(usize, usize)>, Vec<(usize, usize)>, Option<(usize, usize)>, Option<usize>);

impl EditorState {
    /// STRIATRACKOPLOCKPICKS: the picks as they stand, before a track-list op remaps them.
    fn held_picks(&self) -> HeldPicks {
        (self.selection, self.set.clone(), self.transition, self.target)
    }
    /// STRIATRACKOPLOCKPICKS: `commit_mapped`, and on its refusal the picks `held` before the remap go back.
    #[must_use] fn commit_held(&mut self, tl: Timeline, map: Option<TrackMap>, held: HeldPicks) -> Result<(), EditError> {
        let r = self.commit_mapped(tl, map);
        if r.is_err() {
            (self.selection, self.set, self.transition, self.target) = held;
        }
        r
    }
}

#[cfg(test)]
mod striatrackoplockpicks_tests {
    extern crate std;
    use std::{println, vec};
    use super::*;
    use crate::{Clip, Kind};

    /// For each track map, a remap then a refused `commit_held` (A1 locked, its clips changed in the value) leaves the
    /// picks, the timeline and the undo depth as they were.
    #[test]
    fn striatrackoplockpicks_refused_commit_puts_every_pick_back() {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        for t in 0..2 {
            tl.tracks[t].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(a, 10, 20, 10)];
        }
        tl.tracks[1].locked = true;
        for m in [TrackMap::Insert(1), TrackMap::Remove(1), TrackMap::Swap(0, 1), TrackMap::Insert(2)] {
            let mut st = EditorState::new(tl.clone());
            st.selection = Some((1, 0));
            st.set = vec![(0, 0), (1, 0)];
            st.target = Some(1);
            let before = (st.held_picks(), st.timeline.clone(), st.undo_depth());
            let held = st.held_picks();
            st.retrack(|t| m.fwd(t));
            let mut changed = st.timeline.clone();
            changed.tracks[1].clips.pop();
            assert_eq!(st.commit_held(changed, Some(m), held), Err(EditError::Locked), "{m:?} refused");
            assert_eq!((st.held_picks(), st.timeline.clone(), st.undo_depth()), before, "{m:?}: the picks go back");
        }
        println!("striatrackoplockpicks: a refused commit puts the picks back under all four track maps");
    }
}
// ---- STRIATRACKOPMAP (LEDGER SR9853): one remap road for the four track-list ops (named tail block) ----
// NLE-TRACKOP-TARGET and NLE-TRACKOP-UNDO-MAP. `add_track` and `remove_track` remapped the held picks through `retrack`
// (selection, set, transition AND target) and tagged SR955's `TrackMap`; `move_track` (through `retrack_swap`) and
// `dup_track` (a hand shift) left `target` on its index and tagged no map, so the insert target named the neighbour track
// or the copy, and undo / redo of `track-up` / `track-down` / `track-dup` left the picks on another track's clip or out
// of range. Each hand remap equalled its own map's `fwd`. Now all four call `commit_track_map` with the map they already
// handed `commit_mapped` (SR9835): hold the picks (SR9847), remap them through `fwd` (`retrack`; `Remove`'s `None` drops
// the removed track's picks), commit (a refusal puts the picks back), tag the map (so `map_step` remaps on undo / redo).
// `retrack_swap` and the dup shift are gone. FOLD NOTE: SR9831's `clip_from` then needs no hand hunk in swap or dup,
// only its line in `retrack`.
impl EditorState {
    /// STRIATRACKOPMAP: a track-list op's commit: hold the picks, remap them through `m`, commit `tl`, tag the entry.
    fn commit_track_map(&mut self, tl: Timeline, m: TrackMap) -> Result<(), EditError> {
        let held = self.held_picks();
        self.retrack(|t| m.fwd(t));
        self.commit_held(tl, Some(m), held)?;
        self.tag_map(m);
        Ok(())
    }
}

#[cfg(test)]
mod striatrackopmap_tests {
    extern crate std;
    use std::{println, vec};
    use super::*;
    use crate::{Clip, Kind};

    /// Each of `kinds` a track with two clips at 0 and 10.
    fn striatrackopmap_tl(kinds: &[Kind]) -> Timeline {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        for &k in kinds {
            let t = tl.add_track(k);
            tl.tracks[t].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(a, 10, 20, 10)];
        }
        tl
    }

    /// V1 + A1, target A1, a V1 clip selected: `track-dup` puts the copy V2 at 1 and the target stays on A1 (now 2; before
    /// SR9853 it stayed on index 1, the copy). V1, V2, A1, target V1, a V2 clip selected: `track-up` swaps them and the
    /// target follows V1 to 1 (before: it stayed on 0, the old V2).
    #[test]
    fn striatrackopmap_target_follows_track_up_and_dup() {
        let mut st = EditorState::new(striatrackopmap_tl(&[Kind::Video, Kind::Audio]));
        st.select(0, 0).unwrap();
        st.target = Some(1);
        assert_eq!(st.verb("track-dup"), Some(Ok(())));
        assert_eq!((st.timeline.tracks.len(), st.target, st.target_label().as_deref()), (3, Some(2), Some("A1")));
        assert_eq!(st.selection, Some((0, 0)), "the selection stays on the original");
        let mut st = EditorState::new(striatrackopmap_tl(&[Kind::Video, Kind::Video, Kind::Audio]));
        st.select(1, 0).unwrap();
        st.target = Some(0);
        assert_eq!(st.verb("track-up"), Some(Ok(())));
        assert_eq!((st.selection, st.target, st.target_label().as_deref()), (Some((0, 0)), Some(1), Some("V2")));
        println!("striatrackopmap: the target follows its track through track-dup (1 -> 2) and track-up (0 -> 1)");
    }

    /// V1 + A1, set V1 clip 0 and A1 clip 0 (primary V1): `track-dup` moves the A1 pick to 2; undo puts it back on 1
    /// (before SR9853 no map was tagged and `settle` dropped (2, 0)), redo on 2. V1, V2, A1 after `track-up` of a V2 clip
    /// with the target on V1: undo puts the selection back on (1, 0) and the target on 0 (before: (0, 0), V1's clip), redo
    /// on (0, 0) and 1.
    #[test]
    fn striatrackopmap_undo_redo_remap_the_picks_of_up_and_dup() {
        let mut st = EditorState::new(striatrackopmap_tl(&[Kind::Video, Kind::Audio]));
        st.select(0, 0).unwrap();
        st.set = vec![(0, 0), (1, 0)];
        st.target = Some(1);
        assert_eq!(st.verb("track-dup"), Some(Ok(())));
        assert_eq!((st.selection, st.set.clone(), st.target), (Some((0, 0)), vec![(0, 0), (2, 0)], Some(2)));
        assert!(st.undo());
        assert_eq!((st.selection, st.set.clone(), st.target), (Some((0, 0)), vec![(0, 0), (1, 0)], Some(1)), "undo: the A1 pick back on 1");
        assert!(st.redo());
        assert_eq!((st.selection, st.set.clone(), st.target), (Some((0, 0)), vec![(0, 0), (2, 0)], Some(2)), "redo: on 2 again");
        let mut st = EditorState::new(striatrackopmap_tl(&[Kind::Video, Kind::Video, Kind::Audio]));
        st.select(1, 0).unwrap();
        st.target = Some(0);
        assert_eq!(st.verb("track-up"), Some(Ok(())));
        assert_eq!((st.selection, st.set.clone(), st.target), (Some((0, 0)), vec![(0, 0)], Some(1)));
        assert!(st.undo());
        assert_eq!((st.selection, st.set.clone(), st.target), (Some((1, 0)), vec![(1, 0)], Some(0)), "undo: the picks swap back");
        assert!(st.redo());
        assert_eq!((st.selection, st.set.clone(), st.target), (Some((0, 0)), vec![(0, 0)], Some(1)), "redo: swapped again");
        println!("striatrackopmap: undo / redo of track-dup and track-up remap the selection, the set and the target");
    }
}
// ---- STRIARESTORELOCK (LEDGER SR9836): restore returns commit's refusal (named tail block) ----
// NLE-COMMIT-RESULT-DROPPED-B. [`EditorState::restore`] (SR883, the host face's `recover`) replaced the whole timeline
// through `commit` and dropped its Result, so over a locked track it answered `true` with nothing changed. A recover is
// an in-session replace through the ONE commit, so the lock guard refuses it as it refuses `snapshot-restore` (SR9825):
// the body lives here, returning `commit`'s refusal; `restore` is its bool delegate.
impl EditorState {
    /// Replace the timeline with `tl` through [`EditorState::commit`] (one undo step): `Ok(true)`; `Ok(false)`, nothing
    /// pushed, when `tl` is the current timeline; `commit`'s refusal (`EditError::Locked`), nothing changed, otherwise.
    pub fn restore_result(&mut self, tl: Timeline) -> Result<bool, EditError> {
        if tl == self.timeline {
            return Ok(false);
        }
        self.commit(tl)?;
        Ok(true)
    }
}

// ---- STRIACLIPBOARDSTALETRACK (LEDGER SR9831): the clipboard's tracks followed (named tail block) ----
// NLE-CLIPBOARD-INFO-STALE-TRACK. The clipboard records each clip's track INDEX at copy time (SR854), and paste lays by
// it; a track op (`track+` / `track-` through `retrack`, SR955's undo / redo of them through `map_step` -> `retrack`,
// `track-up` / `track-down` through `retrack_swap`, `track-dup` in `dup_track`) moved the selection but never that index,
// so `clipboard-info` (SR9501) named whichever track had slid into it. `clip_from` holds beside each clipboard entry
// (recorded index, where that track is NOW, `None` once removed), reset whole by `copy` / `cut` and remapped by the SAME
// closures as the selection on those three roads. Paste is untouched: it still lays by the recorded index
// (NLE-CLIPBOARD-STALE-PASTE owed). A removed track's entry stays gone after the removal is undone (as the selection does
// under SR955), and undo of a swap or a dup carries no track map, so their entries are not moved back; SR9549's spare
// slot (a sibling) is not followed. FOLD NOTE: every other writer of `clipboard` (SR9519's `clear_clipboard`, SR9549's
// `clipboard-swap`) calls `clip_from_reset` after its write, one line each; until it does, `clipboard_track_now` sees
// the list out of step and answers the recorded index (the old note), never another track's label.
impl EditorState {
    /// STRIACLIPBOARDSTALETRACK: start following the clipboard's recorded tracks (each where it was copied from).
    fn clip_from_reset(&mut self) {
        self.clip_from = self.clipboard.iter().map(|e| (e.0, Some(e.0))).collect();
        self.clip_joins.clear(); // STRIACOPYPASTETRANS (SR10147): a clipboard write holds no join until `copy` records them (file tail)
    }
    /// STRIACLIPBOARDSTALETRACK: the track clipboard entry `i` came from as the timeline stands now (`None`: that track
    /// was removed, or no entry `i`). When the followed list is out of step with the clipboard (another length, or a
    /// recorded index that differs: a writer that did not reset), the recorded index (SR854's, the old answer).
    pub fn clipboard_track_now(&self, i: usize) -> Option<usize> {
        let rec = self.clipboard.get(i).map(|e| e.0);
        let step = self.clip_from.len() == self.clipboard.len() && self.clip_from.iter().zip(&self.clipboard).all(|(f, e)| f.0 == e.0);
        if step { self.clip_from.get(i).and_then(|f| f.1) } else { rec }
    }
}

// ---- STRIACLIPBOARDSTALEPASTE (LEDGER SR9846): paste lays each copied clip by its track as it stands now (named tail block) ----
// NLE-CLIPBOARD-STALE-PASTE. `paste_as` (SR854 / SR896: `paste`, `paste-insert`, `paste-over`) laid each clipboard entry
// on `recorded - lowest recorded + base`, so after a track op the layout named other tracks (copy V1 and A1, `track+
// video`, and the A1 clip landed on V2: `EditError::Kind`, with or without a selection). It now reads each entry's track
// through SR9831's ONE follower `clipboard_track_now` (`paste_tracks`), with the same base / offset rule. A clip whose
// track was removed refuses the WHOLE paste `EditError::NoTrack` before anything is laid: paste is all-or-nothing, and
// dropping those clips would lay half a copied layout (one side of a linked pair) with no word of it; the face's text
// (`paste_gone_note`) names the count. The clipboard itself is never touched by a refused paste. A removed track's entry
// stays gone after the removal is undone (SR9831's rule), so paste stays refused there; a fresh `copy` recovers. With
// SR9831's list out of step (a clipboard written without its reset) the follower answers the recorded index, so paste
// lays exactly as before this block; with no track op since the copy every value is the recorded one (byte-identical).
// The kernel Player's band reads `refusal_note` only, so it shows `paste: no such track` for the gone case.
impl EditorState {
    /// STRIACLIPBOARDSTALEPASTE: each clipboard entry's track as it stands now (`clipboard_track_now`); an empty
    /// clipboard is an empty list; any entry whose track was removed `EditError::NoTrack`.
    fn paste_tracks(&self) -> Result<Vec<usize>, EditError> {
        (0..self.clipboard.len()).map(|i| self.clipboard_track_now(i).ok_or(EditError::NoTrack)).collect()
    }
    /// STRIACLIPBOARDSTALEPASTE: (copied clips whose track was removed, distinct recorded tracks among them).
    pub fn clipboard_gone(&self) -> (usize, usize) {
        let mut gone: Vec<usize> = (0..self.clipboard.len()).filter(|&i| self.clipboard_track_now(i).is_none()).map(|i| self.clipboard[i].0).collect();
        let k = gone.len();
        gone.sort_unstable();
        gone.dedup();
        (k, gone.len())
    }
    /// STRIACLIPBOARDSTALEPASTE: the refusal text of a paste form (`paste`, `paste-insert`, `paste-over`) while copied
    /// clips came from a removed track; `None` for any other word or when no copied track is gone.
    pub fn paste_gone_note(&self, v: &str) -> Option<alloc::string::String> {
        if !matches!(v, "paste" | "paste-insert" | "paste-over") {
            return None;
        }
        let (k, g) = self.clipboard_gone();
        if k == 0 {
            return None;
        }
        let clips = if k == 1 { "clip" } else { "clips" };
        Some(if g > 1 { alloc::format!("{v}: {k} copied {clips} came from {g} tracks that were removed") } else { alloc::format!("{v}: {k} copied {clips} came from a track that was removed") })
    }
}
// ---- STRIARESELECTMORE (LEDGER SR9839): the one rebuild over a landed list (named tail block) ----
// After an edit the set and the primary follow their clips by ONE rule: commit, then every landing `(track, tick)` that
// `clip_at` still finds is a pick (sorted; deduped when `dedup`), the primary is the clip at `p_at` (none: `settle`
// takes the set's first). `commit_moved` is its map front (`move_set`, `move_tracks`, `move_set_rows`, and
// `move_set_track`, which then adds the link mates its old `select_many` added: the same final set. Its one corner, the
// primary's landing not found, took the first of the set AFTER the mates and now takes it BEFORE them; it cannot be
// reached: `Timeline::move_many_track` lays every picked clip at its own landing start and validates, so `clip_at` at
// that start finds it). `paste_as` gives the pasted items (no dedup: items landing two on one clip stay twice, as
// before), `dup_to` the copies (deduped, the primary's copy), `heal_selected` each pick's old `at` (deduped: a healed
// half's old `at` falls in the merged clip). `align_land` stays its own: it KEEPS the picks on tracks with no landing,
// drops an unmoved pick sharing a moved track, and keeps the primary's OLD index unless its track moved and is found
// (`landed` there is per moved clip, not a map of the set); sibling SR9832 on another branch wraps its callers.
// `commit`'s refusal (e.g. `Locked`) is returned before the set changes.
impl EditorState {
    /// Commit `tl` (ONE undo step) and rebuild the set and the primary on `landed` / `p_at`; see the block comment.
    fn commit_landed(&mut self, tl: Timeline, landed: &[(usize, i64)], p_at: Option<(usize, i64)>, dedup: bool) -> Result<(), EditError> {
        self.commit(tl)?;
        self.set.clear();
        for &(t, a) in landed {
            if let Some(i) = self.timeline.clip_at(t, a) {
                self.set.push((t, i));
            }
        }
        self.set.sort_unstable();
        if dedup {
            self.set.dedup();
        }
        self.selection = p_at.and_then(|(t, a)| self.timeline.clip_at(t, a).map(|i| (t, i)));
        self.settle(); Ok(())
    }
}
// ---- STRIARAZORALLLOCK (LEDGER SR9820): the razor words skip locked tracks (named tail block) ----
// NLE-RAZOR-ALL-LOCK. `split-all`, `split-sel` and `split-marks` leave a locked track out of the tracks they hand to
// `Timeline::split_many` (the op's own filter for `split-marks`), so the unlocked tracks are cut in ONE commit and the
// locked ones keep their clips; `commit`'s `Timeline::lock_guard` stays the backstop. [`EditorState::razor_locked`]
// counts the locked tracks a word skipped (the face's note reads it); when the skip leaves nothing to cut the word is
// refused `EditError::Locked` (what the guard gave before), with nothing locked the old `NoClip` is unchanged.
impl EditorState {
    /// STRIARAZORALLLOCK: how many locked tracks `word` skips at the present playhead / selection / marks: `split-all`
    /// the locked tracks with a clip strictly under the playhead, `split-sel` the locked tracks of selected clips under
    /// it, `split-marks` the locked tracks with a clip strictly spanning a set mark (each track once); 0 for any other word.
    pub fn razor_locked(&self, word: &str) -> usize {
        let tl = &self.timeline;
        let locked = |k: usize| tl.tracks[k].locked;
        let mut ks: Vec<usize> = match word {
            "split-all" => (0..tl.tracks.len()).filter(|&k| locked(k) && self.razor_under(k).is_some()).collect(),
            "split-sel" => self.set.iter().filter(|&&(t, i)| t < tl.tracks.len() && locked(t) && self.razor_under(t) == Some(i)).map(|&(t, _)| t).collect(),
            "split-marks" => {
                let marks = [tl.marks.0, tl.marks.1];
                (0..tl.tracks.len()).filter(|&k| locked(k) && marks.iter().flatten().any(|&m| tl.spanning(k, m).is_some())).collect()
            }
            _ => Vec::new(),
        };
        ks.sort_unstable();
        ks.dedup();
        ks.len()
    }
    /// STRIARAZORALLLOCK: `NoClip` from a razor word that skipped a locked track becomes `Locked`; any other `e` is kept.
    fn razor_locked_err(&self, e: EditError, word: &str) -> EditError {
        if e == EditError::NoClip && self.razor_locked(word) > 0 { EditError::Locked } else { e }
    }
}
// ---- STRIAINSERTALLAV (LEDGER SR9826): one room for an all-track insert on several tracks (named tail block) ----
// NLE-INSERT-ALL-AV: `insert-all` with a loaded source of two kinds lays on two tracks through SR976's
// `place_tracks_at_playhead`. It ran `place(.., InsertAll)` once per laid track, and each call ripples every OTHER track,
// so the second lay moved the first laid clip by the clip's length and every later clip moved by twice the length (a hole
// on every track, the picture off the playhead and out of sync with its sound). Now the FIRST lay keeps `mode`: its
// InsertAll makes the room ONCE on every track (Insert on that track, `ripple_others` on every other one, laid or not).
// Each LATER laid track drops the clip into that room by `Mode::Overwrite`, which carves `at..at+len` and pushes the clip.
// Why the carved span is empty: `ripple_others` split every other track at `at` (`split_at`) and moved every clip from
// `at` on later by `len`. A clip that spanned the playhead is cut there: its head ends at `at` and its tail (`cut_halves`
// sets the tail's `at` to `at` exactly) now starts at `at + len`, so nothing starts inside `at..at+len` and nothing
// spans `at + len`; a clip that began at or after `at` now begins at or after `at + len`. Overwrite's `carve` then removes
// nothing, and the result is a plain Insert on that track with no second ripple. A rated or reversed clip spanning the
// playhead is split by the same `cut_halves`; the later lay's `cut_clean(t, at)` check is the one today's second Insert
// made on the same split track, so the same clips are refused `Rate`. Owed: NLE-INSERT-ALL-RATED-ROOM (`ripple_others`
// splits a rated clip without `cut_clean`, so an inexact cut on a track the first lay does not check can leave a head
// that does not end exactly at `at`; pre-existing, SR985's walk). One laid track: `rest` is empty, the path is unchanged.
// Insert / Overwrite on several tracks: unchanged. `insert-marked-all`, `insert-all <reel>` and `insert-all` on the
// selected clip are one-track roads (`place_at_playhead`) and unchanged. Still ONE `commit`, one undo step.
// Fold notes: SR9822's marker ride (lib.rs `place`) now runs once per AV insert-all, so its
// `striainsertallmarkers_av_source_double_ride_follows_the_double_ripple` moves to `Some(80)` / `[2, 62, 80]`. SR9811's
// `link_laid` on the `commit` line just after the edited `place` line finds both laid clips at the playhead only with this fix.

#[cfg(test)]
mod striainsertallav_tests {
    use super::*;
    use crate::{Kind, Mode, SourceId};

    /// Fixture F: V1 and A1 hold A[0,20)@0 and B[0,10)@30, V2 holds B[0,10)@30; A and B are 50 long.
    fn fixture() -> Timeline {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.add_track(Kind::Video);
        for t in 0..2 {
            tl.tracks[t].clips = alloc::vec![Clip::new(a, 0, 20, 0), Clip::new(b, 0, 10, 30)];
        }
        tl.tracks[2].clips = alloc::vec![Clip::new(b, 0, 10, 30)];
        tl
    }

    /// `insert-all` at 7 with B loaded on V1 + A1 (the whole reel, 50 ticks).
    fn av_insert_all() -> (Timeline, EditorState) {
        let tl0 = fixture();
        let mut st = EditorState::new(tl0.clone());
        assert_eq!(st.load_source(SourceId(1), &[Kind::Video, Kind::Audio]), Ok(()));
        st.seek(7);
        assert_eq!(st.verb("insert-all"), Some(Ok(())));
        (tl0, st)
    }

    /// Both laid clips at the playhead, every later clip on every track moved by 50 once, V1's laid clip selected.
    #[test]
    fn striainsertallav_av_source_lays_once() {
        let (tl0, mut st) = av_insert_all();
        let (a, b) = (SourceId(0), SourceId(1));
        let laid = alloc::vec![Clip::new(a, 0, 7, 0), Clip { group: 1, ..Clip::new(b, 0, 50, 7) }, Clip::new(a, 7, 20, 57), Clip::new(b, 0, 10, 80)]; // STRIALINKAUTOINSERT (SR9811): the AV lay links its pair
        assert_eq!(st.timeline.tracks[0].clips, laid, "V1");
        assert_eq!(st.timeline.tracks[1].clips, laid, "A1, in sync with V1");
        assert_eq!(st.timeline.tracks[1].clips[0], Clip::new(a, 0, 7, 0), "A1's A spanning the playhead split there, its tail after the room");
        assert_eq!(st.timeline.tracks[2].clips, alloc::vec![Clip::new(b, 0, 10, 80)], "V2 (not laid) moved by 50 once");
        assert_eq!((st.selection, st.playhead, st.undo_depth()), (Some((0, 1)), 57, 1));
        assert!(st.undo());
        assert_eq!(st.timeline, tl0, "one undo restores every track");
    }

    /// Each laid track equals a plain Insert on that track alone.
    #[test]
    fn striainsertallav_laid_tracks_are_plain_inserts() {
        let (tl0, st) = av_insert_all();
        let c = Clip::new(SourceId(1), 0, 50, 7);
        assert_eq!(st.timeline.tracks[0], tl0.place(0, c, Mode::Insert).unwrap().place(1, c, Mode::Insert).unwrap().link_laid(&[0, 1], c).tracks[0]); // STRIALINKAUTOINSERT (SR9811): the AV lay links its pair
        assert_eq!(st.timeline.tracks[1], tl0.place(0, c, Mode::Insert).unwrap().place(1, c, Mode::Insert).unwrap().link_laid(&[0, 1], c).tracks[1]); // STRIALINKAUTOINSERT (SR9811): the AV lay links its pair
        assert_eq!(st.timeline.tracks[2].clips, alloc::vec![Clip::new(SourceId(1), 0, 10, 80)]);
    }

    /// One laid track: the InsertAll path as before. Plain `insert` of the AV source: two Inserts, as before.
    #[test]
    fn striainsertallav_single_track_unchanged() {
        let tl0 = fixture();
        let c = Clip::new(SourceId(1), 0, 50, 7);
        let mut st = EditorState::new(tl0.clone());
        assert_eq!(st.load_source(SourceId(1), &[Kind::Video]), Ok(()));
        st.seek(7);
        assert_eq!(st.verb("insert-all"), Some(Ok(())));
        assert_eq!(st.timeline, tl0.place(0, c, Mode::InsertAll).unwrap(), "a video-only source: one track, unchanged");
        let mut s = EditorState::new(tl0.clone());
        assert_eq!(s.load_source(SourceId(1), &[Kind::Video, Kind::Audio]), Ok(()));
        s.seek(7);
        assert_eq!(s.verb("insert"), Some(Ok(())));
        assert_eq!(s.timeline, tl0.place(0, c, Mode::Insert).unwrap().place(1, c, Mode::Insert).unwrap().link_laid(&[0, 1], c), "plain insert unchanged"); // STRIALINKAUTOINSERT (SR9811): the AV lay links its pair
    }

    /// `insert-marked-all` lays the selected clip on its own track only; a loaded AV source is not read.
    #[test]
    fn striainsertallav_insert_marked_all_one_track() {
        let tl0 = fixture().set_marks((Some(5), Some(9))).unwrap();
        let mut st = EditorState::new(tl0.clone());
        assert_eq!(st.load_source(SourceId(1), &[Kind::Video, Kind::Audio]), Ok(()));
        st.select(0, 1).unwrap();
        assert_eq!(st.verb("insert-marked-all"), Some(Ok(())));
        assert_eq!(st.timeline, tl0.place(0, Clip::new(SourceId(1), 0, 4, 5), Mode::InsertAll).unwrap());
    }
}
// ---- STRIAINSERTALLRATEDROOM (LEDGER SR9841): an all-track insert's off-grid refusal names the track (named tail block) ----
// lib.rs `ripple_others` refuses `EditError::OffGrid` (SR9848; `Rate` when this arc was written) when an all-track insert would cut a rated clip off its frame grid on any
// track (THE one `cut_clean`, the Insert arm's own check). The face's message names the refusing track(s):
// `insert-all: A1: <why>` (several: `A1, V2: <why>`, in track order; SR985's `close-gaps all: A1: <why>` shape), read on the
// unchanged timeline at the tick the refused place cut (`insert-all`: the playhead; `insert-marked-all`: the in mark; the
// playhead is restored on its refusal). Every other refusal is exactly `refusal_note`. The kernel Player's band still calls
// `refusal_note`, so it shows the same refusal without the track name. The text is SR9848's `OffGrid` line (its fold note).

/// The refusal note of `v`: `<v>: <tracks>: <e>` when `v` is `insert-all` / `insert-marked-all`, `e` is `OffGrid` and some track
/// cannot cut cleanly at that word's tick; otherwise [`refusal_note`].
pub fn insert_all_refusal_note(st: &EditorState, v: &str, e: &EditError) -> String {
    let tick = match v.split_ascii_whitespace().next() {
        Some("insert-all") => Some(st.playhead),
        Some("insert-marked-all") => st.timeline.marks.0,
        _ => None,
    };
    let names: Vec<String> = match tick {
        Some(at) if *e == EditError::OffGrid => (0..st.timeline.tracks.len()).filter(|&k| !crate::cut_clean(&st.timeline.tracks[k], at)).filter_map(|k| st.timeline.track_name(k)).collect(),
        _ => Vec::new(),
    };
    if names.is_empty() {
        return refusal_note(v, e);
    }
    format!("{v}: {}: {e}", names.join(", "))
}

#[cfg(test)]
mod striainsertallratedroom_tests {
    extern crate std;
    use super::*;
    use crate::Kind;

    /// Fixture R: V1 = B[0,10)@20; A1 = A[0,10)@0 at 0.5x (20 ticks, covering 0..20); A and B are 50 long.
    fn fixture() -> Timeline {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![Clip::new(b, 0, 10, 20)];
        tl.tracks[1].clips = alloc::vec![Clip::new(a, 0, 10, 0).at_rate(0x8000)];
        tl
    }

    /// `insert-all B 0 5` at 3 is refused `OffGrid` whole: timeline, undo depth and playhead as before; the note names A1.
    #[test]
    fn striainsertallratedroom_insert_all_refused_whole() {
        let tl0 = fixture();
        let mut st = EditorState::new(tl0.clone());
        st.seek(3);
        assert_eq!(st.verb("insert-all B 0 5"), Some(Err(EditError::OffGrid)));
        assert_eq!((&st.timeline, st.undo_depth(), st.playhead), (&tl0, 0, 3));
        assert_eq!(insert_all_refusal_note(&st, "insert-all B 0 5", &EditError::OffGrid), "insert-all B 0 5: A1: the cut would split a source frame of a speed-changed clip; move it by a frame or change the speed");
        std::println!("striainsertallratedroom: {}", insert_all_refusal_note(&st, "insert-all B 0 5", &EditError::OffGrid));
    }

    /// `insert-marked-all` into the marks (3, 8) with V1's B selected: refused the same, the playhead put back, A1 named.
    #[test]
    fn striainsertallratedroom_insert_marked_all_refused_whole() {
        let mut tl0 = fixture();
        tl0.marks = (Some(3), Some(8));
        let mut st = EditorState::new(tl0.clone());
        st.select(0, 0).unwrap();
        st.seek(0);
        assert_eq!(st.verb("insert-marked-all"), Some(Err(EditError::OffGrid)));
        assert_eq!((&st.timeline, st.undo_depth(), st.playhead), (&tl0, 0, 0));
        assert_eq!(insert_all_refusal_note(&st, "insert-marked-all", &EditError::OffGrid), "insert-marked-all: A1: the cut would split a source frame of a speed-changed clip; move it by a frame or change the speed");
    }

    /// Plain `insert`, a refusal that is not `OffGrid`, and a tick every track cuts cleanly: exactly `refusal_note`.
    #[test]
    fn striainsertallratedroom_other_notes_unchanged() {
        let mut st = EditorState::new(fixture());
        st.seek(3);
        for (v, e) in [("insert B 0 5", EditError::OffGrid), ("insert-all", EditError::NoClip), ("overwrite", EditError::OffGrid)] {
            assert_eq!(insert_all_refusal_note(&st, v, &e), refusal_note(v, &e), "{v}");
        }
        st.seek(4);
        assert_eq!(insert_all_refusal_note(&st, "insert-all", &EditError::OffGrid), refusal_note("insert-all", &EditError::OffGrid), "on the grid");
    }
}

// ---- STRIAEXTRACTMARKSLOCKS (LEDGER SR9827): the range words over locked tracks (named tail block) ----
// NLE-EXTRACT-MARKS-LOCKS. `lift-marks` skips a locked track (`Timeline::lift_range` leaves it out) and lifts the rest in
// ONE commit; when only locked tracks held material between the marks the word is refused `EditError::Locked` (the op's
// `Range` mapped, as SR9820's razor words map `NoClip`). `extract-marks` closes the range on EVERY track, so a skipped
// track would fall out of sync by the range length: an extract that would change a locked track (one with a clip ending
// after the in mark) is refused `EditError::Locked` before any op runs. A locked track wholly before the in mark is
// untouched and does not block. [`EditorState::marks_locked`] names the tracks (the face's note and refusal read it).
// Fold note: `marks_edit`'s `self.commit(tl)?;` line is the identical edit sibling SR9825 makes on another branch (keep one).
impl EditorState {
    /// STRIAEXTRACTMARKSLOCKS: the locked tracks `word` concerns at the present marks, in track order: `lift-marks` those
    /// with a clip overlapping the marked range (skipped), `extract-marks` those with a clip ending after the in mark
    /// (blocking); empty for any other word, an unset mark, or an in mark at or after the out mark.
    pub fn marks_locked(&self, word: &str) -> Vec<usize> {
        let tl = &self.timeline;
        let (Some(a), Some(b)) = tl.marks else { return Vec::new() };
        if a >= b {
            return Vec::new();
        }
        let hit = |at: i64, end: i64| match word {
            "lift-marks" => at < b && end > a,
            "extract-marks" => end > a,
            _ => false,
        };
        (0..tl.tracks.len()).filter(|&k| tl.tracks[k].locked && tl.tracks[k].clips.iter().any(|c| hit(c.at, c.end()))).collect()
    }
    /// STRIAEXTRACTMARKSLOCKS: `Range` from a lift that skipped a locked track becomes `Locked`; any other `e` is kept.
    fn marks_locked_err(&self, e: EditError) -> EditError {
        if e == EditError::Range && !self.marks_locked("lift-marks").is_empty() { EditError::Locked } else { e }
    }
}

// ---- STRIALINKAUTOINSERT (LEDGER SR9811): the AV lay's pair linked, tests (named tail block) ----
#[cfg(test)]
mod strialinkautoinsert_tests {
    use super::*;
    use crate::{Kind, Mode, SourceId};

    /// A 0..10 at 0 on V1 and A1 (an unlinked equal pair `link_av` would link); V2 empty; B (50 ticks) on no track.
    fn state() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        for t in [0, 2] {
            tl.tracks[t].clips = alloc::vec![Clip::new(a, 0, 10, 0)];
        }
        let mut st = EditorState::new(tl);
        st.seek(10);
        st
    }

    fn groups(st: &EditorState, t: usize) -> Vec<u32> {
        st.timeline.tracks[t].clips.iter().map(|c| c.group).collect()
    }

    /// An insert of a loaded AV source lays B on V1 and A1 as ONE linked pair: the set takes both, a move carries both.
    #[test]
    fn strialinkautoinsert_av_insert_links_and_moves_together() {
        let mut st = state();
        assert_eq!(st.load_source(SourceId(1), &[Kind::Video, Kind::Audio]), Ok(()));
        assert_eq!(st.verb("insert"), Some(Ok(())));
        let b = Clip::new(SourceId(1), 0, 50, 10);
        assert_eq!((st.timeline.tracks[0].clips[1], st.timeline.tracks[2].clips[1]), (Clip { group: 1, ..b }, Clip { group: 1, ..b }));
        assert_eq!((groups(&st, 0), groups(&st, 1), groups(&st, 2)), (alloc::vec![0, 1], alloc::vec![], alloc::vec![0, 1]));
        assert_eq!((st.selection, st.set.clone(), st.undo_depth()), (Some((0, 1)), alloc::vec![(0, 1), (2, 1)], 1));
        assert_eq!(st.move_set(3), Ok(()));
        assert_eq!((st.timeline.tracks[0].clips[1].at, st.timeline.tracks[2].clips[1].at), (13, 13), "the pair moves together");
    }

    /// A video-only source lays V1 alone and links nothing.
    #[test]
    fn strialinkautoinsert_video_only_stays_unlinked() {
        let mut st = state();
        let a1 = st.timeline.tracks[2].clone();
        assert_eq!(st.load_source(SourceId(1), &[Kind::Video]), Ok(()));
        assert_eq!(st.verb("insert"), Some(Ok(())));
        assert_eq!(st.timeline.tracks[0].clips[1], Clip::new(SourceId(1), 0, 50, 10));
        assert_eq!(st.timeline.tracks[2], a1, "A1 untouched");
        let mut one = state();
        assert_eq!(one.place_at_playhead(2, SourceId(1), 0, 5, Mode::Insert), Ok(()));
        assert_eq!(groups(&one, 2), alloc::vec![0, 0], "a one-track lay links nothing");
    }

    /// One undo removes the laid clips and their link together.
    #[test]
    fn strialinkautoinsert_undo_removes_clips_and_link() {
        let mut st = state();
        let tl0 = st.timeline.clone();
        assert_eq!(st.load_source(SourceId(1), &[Kind::Video, Kind::Audio]), Ok(()));
        assert_eq!(st.verb("insert"), Some(Ok(())));
        assert!(st.undo());
        assert_eq!((st.timeline.clone(), st.undo_depth()), (tl0, 0));
    }

    /// Only the laid pair links: A's equal V1 / A1 pair (unlinked, or parted by `unlink`) stays unlinked.
    #[test]
    fn strialinkautoinsert_unlinked_pair_stays_unlinked() {
        let mut st = state();
        st.timeline.tracks[0].clips[0].group = 7;
        st.timeline.tracks[2].clips[0].group = 7;
        assert_eq!(st.select(0, 0), Ok(()));
        assert_eq!(st.verb("unlink"), Some(Ok(())));
        assert_eq!((groups(&st, 0), groups(&st, 2)), (alloc::vec![0], alloc::vec![0]));
        assert_eq!(st.load_source(SourceId(1), &[Kind::Video, Kind::Audio]), Ok(()));
        assert_eq!(st.verb("overwrite"), Some(Ok(())));
        assert_eq!((groups(&st, 0), groups(&st, 2)), (alloc::vec![0, 1], alloc::vec![0, 1]), "A stays parted, B links");
    }

    /// A drop on V2 lays V2 and A1 and links that pair (`link_av` reads V1 / A1 only).
    #[test]
    fn strialinkautoinsert_drop_v2_a1_links() {
        let mut st = state();
        assert_eq!(st.load_source(SourceId(1), &[Kind::Video, Kind::Audio]), Ok(()));
        assert_eq!(st.drop_source(1, 10, Mode::Insert), Ok(()));
        assert_eq!((groups(&st, 0), groups(&st, 1), groups(&st, 2)), (alloc::vec![0], alloc::vec![1], alloc::vec![0, 1]));
        assert_eq!(st.timeline.tracks[1].clips[0], Clip { group: 1, ..Clip::new(SourceId(1), 0, 50, 10) });
    }
}

// ---- STRIAFILLGAPRATE (LEDGER SR9845): a fill on a rated or reversed clip covers the gap exactly (named tail block) ----
// SR9379's ONE `fill_step` measures the gap in TIMELINE ticks (`fill_gap_len`) and trims a SOURCE edge. At 1x on a forward
// clip the two are the same and the parent's delta is returned unchanged. At any other rate the source span becomes the
// one whose timeline length (THE `Clip::len` road, `rated_len`) is the clip's length plus the gap: the largest such span,
// `scale_q16(len + gap)`, through THE `rated_span` (SR10170) (for the out edge of a forward clip exactly `edge_delta(&c, Out, c.end() + gap)`, the drag's
// conversion). A slow clip has no span for some lengths (0.5x: an odd one), off its frame grid, refused `EditError::OffGrid` (SR9848)
// as `cut_clean` refuses an off-grid cut. A reversed clip (SR9067) shows its `src_in` side at its timeline end, so the
// source edge is THE flip `timeline_edge` (out -> in, in -> out) and the clip grows on the gap's side. Both fill-gap
// words and both fill-gaps walks (with or without `partial`) read it through `fill_step`.

/// STRIAFILLGAPRATE: the source edge and the source ticks that fill a `gap` of timeline ticks on `c`'s timeline `edge`.
fn fill_src_delta(c: Clip, edge: Edge, gap: i64) -> Result<(Edge, i64), EditError> {
    if c.rate_q16 == 0x1_0000 && !c.reverse {
        return Ok((edge, gap));
    }
    let want = c.len() + gap;
    let n = crate::rated_span(&c, want)?; // NLE-RATED-SPAN-ONE (SR10170): THE span conversion `set_duration` takes (lib.rs, SR9850)
    Ok((timeline_edge(Some(c), edge, 0).0, n - (c.src_out - c.src_in)))
}

// ---- STRIACLIPDURSTEPRIPPLE (LEDGER SR9878): the ripple form of the duration steps (named tail block) ----
// `duration- ripple` / `duration+ ripple` step every selected clip one tick by its out edge through THE one walk
// (`EditorState::step_duration`) with its ripple flag set, so `Timeline::set_duration` takes the ripple trim and what
// follows on each clip's track moves with it; ONE commit. Any other word after the step word is
// `EditError::DurationStep`, which names both forms; the plain words stay in `duration_step_verb`.
impl EditorState {
    /// STRIACLIPDURSTEPRIPPLE: the `duration- ripple` / `duration+ ripple` words of [`EditorState::verb`]; `None` when
    /// `v` does not begin with a step word.
    fn duration_step_ripple_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let mut w = v.split_ascii_whitespace();
        let d = match w.next()? {
            "duration-" => -1,
            "duration+" => 1,
            _ => return None,
        };
        Some(match (w.next(), w.next()) {
            (None, _) => self.step_duration(d, false),
            (Some("ripple"), None) => self.step_duration(d, true),
            _ => Err(EditError::DurationStep),
        })
    }
}

// ---- STRIAFILLGAPPARTIALRATE (LEDGER SR9849): partial fills measure the room in timeline ticks at the clip's rate (named tail block) ----
// NLE-FILL-GAP-PARTIAL-RATE. SR9470's `fill_room` clamped the TIMELINE gap by the SOURCE room on the unflipped source edge:
// a fast clip asked for more source than it had (`OutOfSource`, the walk skipped it), a slow clip under-filled or landed
// off its frame grid (`Rate`), a reversed clip read the other edge's room. A rated or reversed clip now takes its room
// from THE `Clip::handle_room` (timeline ticks past the timeline end; the timeline start's room is the same fn on the
// clip with `reverse` flipped), rounded down so the parent's `fill_src_delta` lands on it and never refuses. 1x forward
// clips keep the parent's body (the guard is `fill_src_delta`'s own test). Both partial forms (`fill-gap[-before]
// partial`, `fill-gaps[-before] partial`) read it through `fill_step`. Derivation (in `fill_room_rated` / `fill_grid`
// docs; the unit test below asserts each step over spans and rates; nothing has been run).

/// STRIAFILLGAPPARTIALRATE: `gap` clamped to the timeline ticks of source room on `c`'s timeline `edge`, on its frame grid.
///
/// Derivation. N is the largest source span the clip can show with its other edge held (its span plus the source room
/// on the flipped source edge); R = `handle_room` on that side, so `len + R = rated_len(N)`. `fill_src_delta` takes the
/// span `scale_q16(T)` for a length T, the LARGEST span with `rated_len == T`:
/// 1. slow (rate < 1x): `scale_q16(rated_len(N)) == N` (one more source tick already costs a new timeline tick), so R
///    stands;
/// 2. fast: `scale_q16(len + R)` can be N + 1 (2x, N 31: T 16 takes 32); then `rated_len(N) = T` gives (T-1)*r < N, so
///    `scale_q16(T - 1) <= N` and R drops by one: the odd source tick (half a timeline tick at 2x) is left unused;
/// 3. the clamped length is put on the grid by [`fill_grid`].
/// No room (R <= 0), or a gap shorter than one grid step of a slow clip, keeps the WHOLE gap (the parent's rule): the
/// road refuses it by its own text (`OutOfSource`, `Negative`, `Rate`) and the walk counts it skipped.
fn fill_room_rated(tl: &Timeline, c: Clip, edge: Edge, gap: i64) -> Result<i64, EditError> {
    let d = tl.source(c.src).ok_or(EditError::NoSource)?.duration;
    let m = match edge {
        Edge::Out => c,
        Edge::In => Clip { reverse: !c.reverse, ..c },
    };
    let most = (c.src_out - c.src_in) + if m.reverse { c.src_in } else { d - c.src_out };
    let mut room = m.handle_room(d);
    if crate::scale_q16(c.len() + room, crate::eff_rate(c.rate_q16)) > most {
        room -= 1;
    }
    if room <= 0 {
        return Ok(gap);
    }
    let got = fill_grid(c.len() + gap.min(room), c.rate_q16) - c.len();
    Ok(if got > 0 { got } else { gap })
}

/// STRIAFILLGAPPARTIALRATE: the largest timeline length not above `t` that `rated_len` produces at `rate_q16`.
///
/// Derivation: `scale_q16(t)` is the largest span n with `rated_len(n) <= t` (`rated_len` is monotone), so its length is
/// the largest producible one not above `t`; that length's largest span is `scale_q16(t)` itself, so `fill_src_delta`
/// finds `rated_len` equal (no `Rate`) and a span no longer than `t` allows.
fn fill_grid(t: i64, rate_q16: u32) -> i64 {
    crate::rated_len(crate::scale_q16(t, crate::eff_rate(rate_q16)), rate_q16)
}

#[cfg(test)]
mod striafillgappartialrate_tests {
    use super::*;
    use crate::Kind;

    const RATES: [u32; 4] = [0x2_0000, 0x8000, 0x1_8000, 0x1_0000];

    /// The derivation's three steps, by number, over spans 1..200 at 2x, 0.5x and 1.5x.
    #[test]
    fn striafillgappartialrate_derivation_steps() {
        for &r in &RATES[..3] {
            for n in 1..200i64 {
                let t = crate::rated_len(n, r);
                if r < 0x1_0000 {
                    assert_eq!(crate::scale_q16(t, r), n, "step 1: slow r={r:#x} n={n}");
                }
                assert!(crate::scale_q16(t - 1, r) <= n, "step 2: r={r:#x} n={n} t={t}");
                let g = fill_grid(n, r);
                assert!(g <= n, "step 3: not above the cap r={r:#x} cap={n}");
                assert_eq!(crate::rated_len(crate::scale_q16(g, r), r), g, "step 3: on the grid r={r:#x} cap={n}");
                assert_eq!(crate::scale_q16(g, r), crate::scale_q16(n, r), "step 3: the same span r={r:#x} cap={n}");
                assert!(crate::rated_len(crate::scale_q16(n, r) + 1, r) > n, "step 3: the largest r={r:#x} cap={n}");
            }
        }
    }

    /// End to end over 2x, 0.5x, 1.5x and 1x, forward and reversed, both edges, source rooms 0..12 and gaps 1..30: a part
    /// (less than the gap) always passes `fill_src_delta` inside the source; only the whole gap may be refused.
    #[test]
    fn striafillgappartialrate_room_never_refused() {
        for &r in &RATES {
            for rev in [false, true] {
                for room in 0..12i64 {
                    let mut tl = Timeline::new(25);
                    let s = tl.add_source("A", 20 + room + 20);
                    tl.add_track(Kind::Video);
                    let c = Clip::new(s, room, room + 20, 1000).at_rate(r).reversed(rev);
                    for edge in [Edge::Out, Edge::In] {
                        for gap in 1..30i64 {
                            if r == 0x1_0000 && !rev {
                                continue;
                            }
                            let g = fill_room_rated(&tl, c, edge, gap).unwrap();
                            assert!(g > 0 && g <= gap, "r={r:#x} rev={rev} room={room} {edge:?} gap={gap} -> {g}");
                            if g == gap {
                                continue;
                            }
                            let (se, k) = fill_src_delta(c, edge, g).unwrap();
                            let (lo, hi) = match se {
                                Edge::Out => (c.src_in, c.src_out + k),
                                Edge::In => (c.src_in - k, c.src_out),
                            };
                            assert!(lo >= 0 && hi <= 20 + room + 20, "r={r:#x} rev={rev} room={room} {edge:?} gap={gap}: {lo}..{hi}");
                        }
                    }
                }
            }
        }
    }
}

// ---- STRIACLIPDURNOTEALL (LEDGER SR9818): the selection's clip lengths, the one walk (named tail block) ----
// The set's clip lengths in set order (a pick that names no clip is skipped): the walk `duration_note` words and the host
// face compares before and after a word (`Face::duration_after`) to know a word changed the selection's lengths.
impl EditorState {
    /// STRIACLIPDURNOTEALL: every selected clip's length, in set order; empty with nothing selected.
    pub fn selection_lens(&self) -> Vec<i64> {
        self.set.iter().filter_map(|&(t, i)| self.timeline.tracks.get(t)?.clips.get(i).map(|c| c.len())).collect()
    }
}

// ---- STRIACLIPREVERSESYNC (LEDGER SR9898): the sync reverse word through the one commit (named tail block) ----
// `reverse-order sync` is `reverse-order` whose op is `Timeline::reverse_run_sync`: every other track whose clips mirror the
// selected run reverses in the same op, ONE `commit` (one undo step); the `swap_keeps_fades` ask, the lock refusal and the
// selection follow are `reverse_order_selected_by`'s, shared with the bare word.
impl EditorState {
    /// STRIACLIPREVERSESYNC: the reverse op the words pick: the bare `reverse_run`, or `reverse_run_sync` when `sync`.
    fn reverse_run_picked(&self, sync: bool, t: usize, lo: usize, hi: usize) -> Result<Timeline, EditError> {
        if sync { self.timeline.reverse_run_sync(t, lo, hi) } else { self.timeline.reverse_run(t, lo, hi) }
    }
}

// ---- STRIASELECTHEREKINDALONE (LEDGER SR9828): select-here video|audio alone, the kind walk with no mate of the other kind (named tail block) ----
// NLE-SELECT-HERE-KIND-ALONE. `select-here video alone` / `select-here audio alone` run SR9496's kind walk
// (`select_here_kind(Some(kind))`, which brings every pick's link mates through THE select-set road) and then narrow the
// set to that kind's tracks through `set_keep_kind`, THE one kind retain (SR9505's `select_kind` calls it too): a mate on
// the other kind is dropped, a mate on the same kind kept; the primary is the first pick, of the kind, so the narrowing
// keeps it. A selection word: no commit, no undo step. Refused `NoClip` with no clip of the kind under the playhead
// (selection kept), `NotKind` for `select-here <w> alone` with any other w and for the bare `select-here alone`.
// The bare `select-here` and `select-here video|audio` are byte-identical (they still pull mates of either kind).
// Fold note: the unfolded siblings parse `select-here add [kind]` (SR9545) and `select-here toggle [kind]`; this parser
// claims ONLY the words `select-here <w> alone` and `select-here alone` (last word `alone`, at most one word before it)
// and returns `None` for anything else, so `add` / `toggle` forms never reach it, and it runs before SR9496's
// `select_here_kind_verb` (which would refuse `video alone` as NotKind).
impl EditorState {
    /// STRIASELECTHEREKINDALONE: the clips under the playhead on `kind`'s tracks selected, no link mate of the other kind.
    pub fn select_here_kind_alone(&mut self, kind: crate::Kind) -> Result<(), EditError> {
        self.select_here_kind(Some(kind))?;
        self.set_keep_kind(kind);
        Ok(())
    }
    /// THE one kind retain: the set narrowed to the clips on `kind`'s tracks (the primary is the caller's).
    fn set_keep_kind(&mut self, kind: crate::Kind) {
        let tl = &self.timeline;
        self.set.retain(|&(t, _)| tl.tracks.get(t).is_some_and(|tr| tr.kind == kind));
    }
    /// The `select-here <w> alone` / `select-here alone` words of [`EditorState::verb`]; `None` for any other word.
    fn select_here_kind_alone_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        let words: Vec<&str> = v.strip_prefix("select-here ")?.split_whitespace().collect();
        match words.as_slice() {
            ["video", "alone"] => Some(self.select_here_kind_alone(crate::Kind::Video)),
            ["audio", "alone"] => Some(self.select_here_kind_alone(crate::Kind::Audio)),
            [_, "alone"] | ["alone"] => Some(Err(EditError::NotKind)),
            _ => None,
        }
    }
}
// ---- STRIACLIPSWAPLINKS (LEDGER SR9833, re-cut SR10076): the selected run with its link mates (named tail block) ----
// Selecting a linked clip takes its whole group (`add_mates`), so the set of a linked run spans tracks and is no one-track
// run. `selected_linked_run` reads it as the primary's run: the picks on the primary's track consecutive and holding the
// primary, and the set EXACTLY those picks with their `Timeline::mates`, at least one pick on another track. The swap
// words then swap through `Timeline::swap_runs_linked` (the partners picked by link, refused `EditError::Swap` by its
// strict rule) in ONE `commit`; the follow-up `select_many` of the moved run brings each mate back by its group. After
// `alone` the set is one track again and the bare swap moves the clip by itself.
impl EditorState {
    /// STRIACLIPSWAPLINKS: `(first, last)` index of the primary's run when the set is that run plus its link mates on
    /// other tracks (see the block); `None` otherwise.
    fn selected_linked_run(&self) -> Option<(usize, usize)> {
        let (t, i) = self.selection?;
        let mut on: Vec<usize> = self.set.iter().filter(|&&(tt, _)| tt == t).map(|&(_, ii)| ii).collect();
        on.sort_unstable();
        on.dedup();
        let (&lo, &hi) = (on.first()?, on.last()?);
        if !on.windows(2).all(|w| w[1] == w[0] + 1) || !(lo..=hi).contains(&i) || !self.swap_set_linked() {
            return None;
        }
        let mut want: Vec<(usize, usize)> = on.iter().flat_map(|&ii| self.timeline.mates(t, ii)).collect();
        want.sort_unstable();
        want.dedup();
        let mut have = self.set.clone();
        have.sort_unstable();
        have.dedup();
        (want == have).then_some((lo, hi))
    }
    /// STRIACLIPSWAPLINKS: the set holds a pick off the primary's track (a linked run's mates).
    fn swap_set_linked(&self) -> bool {
        self.selection.is_some_and(|(t, _)| self.set.iter().any(|&(tt, _)| tt != t))
    }
}

// ---- STRIAUNDOHISTNAMESSIBLINGS (LEDGER SR9899): the roll / gain / fade / pan step words name what they commit (named tail block) ----
// SR9106's [`EditorState::entry_word`] fell back to the bare word, so SR851's roll, SR838's gain / fade and SR861 / SR897's
// pan step words named their undo entry with no amount (`roll-`, `gain+`, `fade-in`, `pan+`). Its fallback asks
// `sibling_word`, which names what each commits from the fns that already compute it: `roll -1` / `roll +10`
// (`slipslide_word`, `roll_words`), `gain step -1.0 dB` / `gain 0.0` (`GAIN_STEP_CDB`, `view::db_text`), `fade-in <ticks>` /
// `fade-out <ticks>` (the primary's length at the playhead; off it the bare word), `fade-both 0`, and the pan reading
// without its colon (`pan_step`, `pan_line`: `pan centre`, `pan R 13`). Typing a pan name back need not set the same
// value: the reading rounds the value to a percent, and SR9158's percent maps back by its own rounding (16 reads R 13,
// `pan R 13` sets 17). Forms that already carry their amount (`roll 5`, `gain -3`, `fade-in 12`, `pan 0.5`) are unchanged.
impl EditorState {
    /// The undo word of a roll / gain / fade / pan / slip / slide / nudge / track gain (bare, or a channel step or unity: `track-gain step -1.0 dB A1`, `track-gain 0.0 A1`) / opacity / grade / crop step word, with its amount; `None` for any other word.
    fn sibling_word(&self, v: &str) -> Option<String> {
        if v.starts_with("roll") && !v.contains(' ') {
            let d = roll_words(&slipslide_word(&format!("slip{}", &v["roll".len()..]))?.replacen("slip", "roll", 1))?; // fold3 r5 (SR9899): the step rule read on the `slip` form, as the host face's rewrite does (`slipslide_word` takes only slip / slide)
            return Some(format!("roll {d:+}"));
        }
        let ph = self.playhead;
        let on = self.selected().filter(|c| (c.at..=c.end()).contains(&ph));
        match v {
            "gain-" => Some(format!("gain step {} dB", crate::view::db_text(-GAIN_STEP_CDB))),
            "gain+" => Some(format!("gain step {} dB", crate::view::db_text(GAIN_STEP_CDB))),
            "gain" => Some(format!("gain {}", crate::view::db_text(0))),
            "fade-in" => on.map(|c| format!("fade-in {}", ph - c.at)),
            "fade-out" => on.map(|c| format!("fade-out {}", c.end() - ph)),
            "fade-both" => Some(String::from("fade-both 0")),
            "pan" | "pan-" | "pan+" => self.pan_step(v).map(|p| pan_line(p).replacen("pan: ", "pan ", 1)),
            _ if v.starts_with("slip") || v.starts_with("slide") => slipslide_word(v).and_then(|w| slipslide_words(&w)).map(|(s, d)| format!("{} {d:+}", if s { "slip" } else { "slide" })), // STRIAUNDOHISTFACESTEPS (SR9911): `slip +1` .. `slide -10`
            _ if v.starts_with("nudge") => slipslide_word(&format!("slip{}", &v["nudge".len()..])).and_then(|w| nudge_words(&w.replacen("slip", "nudge", 1))).map(|d| format!("nudge {d:+}")), // STRIAUNDOHISTFACESTEPS (SR9911): `nudge -1` .. `nudge +10`; fold3 r5: the step rule read on the `slip` form (`slipslide_word` takes only slip / slide)
            "track-gain-" => Some(format!("track-gain step {} dB", crate::view::db_text(-GAIN_STEP_CDB))), // STRIAUNDOHISTFACESTEPS (SR9911)
            "track-gain+" => Some(format!("track-gain step {} dB", crate::view::db_text(GAIN_STEP_CDB))), // STRIAUNDOHISTFACESTEPS (SR9911)
            "track-gain" => Some(format!("track-gain {}", crate::view::db_text(0))), // STRIAUNDOHISTFACESTEPS (SR9911)
            "opacity-" | "opacity+" => opacity_step(v).map(|d| format!("opacity step {d:+} %")), // STRIAUNDOHISTFACESTEPS (SR9911)
            "bright-" | "bright+" | "contrast-" | "contrast+" | "sat-" | "sat+" => Some(format!("{} step {}{GRADE_STEP}", &v[..v.len() - 1], &v[v.len() - 1..])), // STRIAUNDOHISTFACESTEPS (SR9911)
            "crop" => Some(String::from("crop 0 0 0 0")), // STRIAUNDOHISTFACESTEPS (SR9911): bare `crop` clears
            _ if v.len() == 7 && v.starts_with("crop-") && b"ltrb".contains(&v.as_bytes()[5]) && b"+-".contains(&v.as_bytes()[6]) => Some(format!("crop {} step {}{CROP_STEP}", &v[5..6], &v[6..7])), // STRIAUNDOHISTFACESTEPS (SR9911)
            _ if v.starts_with("track-gain- ") || v.starts_with("track-gain+ ") || v.starts_with("track-gain ") => self.timeline.track_named(v[11..].trim()).and_then(|t| { // STRIAUNDOHISTTRACKGAINCH (SR10099): the channel step reads the selection step's name word for word, then its track's label; STRIAUNDOHISTTRACKGAINUNITY (SR10157): the unity form `track-gain <ch>` too (`track-gain 0.0 A1`)
                self.sibling_word(v[..11].trim_end()).map(|w| {
                    format!("{w} {}", self.timeline.track_label(t))
                })
            }),
            _ => None,
        }
    }
}
// ---- STRIAMARKWORDTOGGLE (LEDGER SR9807): the mark words toggle through THE verb dispatch (named tail block) ----
// NLE-MARK-WORD-TOGGLE. `marks_verb` tries SR9163's [`EditorState::mark_toggle_word`] first, so `mark in` / `mark out`
// through [`EditorState::verb`] at the tick their mark sits on clear it, as the keys and the face's `in` / `out` do: the
// timeline's in ONE commit named by the word, the loaded source's as session state (no commit, no dirty). Anywhere else the
// set road is unchanged; `mark clear` and `mark <name>` are untouched. No new fn: one call on the existing line.

#[cfg(test)]
mod striamarkwordtoggle_tests {
    use super::*;
    use crate::Kind;

    fn state() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_source("B", 40);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        EditorState::new(tl)
    }

    /// Unloaded, `mark in` / `mark out` again at their mark clear it in one named commit; elsewhere they set, refusals stay.
    #[test]
    fn striamarkwordtoggle_words_toggle_the_timeline_marks() {
        let mut st = state();
        st.seek(5);
        assert_eq!(st.verb("mark in"), Some(Ok(())));
        assert_eq!(st.verb("mark in"), Some(Ok(())));
        assert_eq!((st.timeline.marks, st.undo_depth()), ((None, None), 2), "mark in again at 5 clears in");
        assert_eq!(st.history(1), alloc::vec![(2, Some("mark in"))]);
        assert_eq!(st.verb("mark in"), Some(Ok(())));
        st.seek(9);
        assert_eq!(st.verb("mark out"), Some(Ok(())));
        assert_eq!(st.verb("mark out"), Some(Ok(())));
        assert_eq!((st.timeline.marks, st.undo_depth()), ((Some(5), None), 5), "mark out again at 9 clears out");
        assert!(st.undo());
        assert_eq!(st.timeline.marks, (Some(5), Some(9)), "undo puts the out mark back");
        st.seek(2);
        assert_eq!(st.verb("mark out"), Some(Err(EditError::Marks)), "out before in is still refused");
        assert_eq!(st.timeline.marks, (Some(5), Some(9)));
        assert_eq!(st.verb("mark clear"), Some(Ok(())));
        assert_eq!(st.timeline.marks, (None, None));
        assert_eq!(st.verb("mark sideways"), Some(Ok(())), "a marker named sideways");
        assert_eq!(st.timeline.marks, (None, None));
    }

    /// With B loaded, `mark in` again at the source tick clears B's mark; the timeline's marks and undo stay.
    #[test]
    fn striamarkwordtoggle_words_toggle_the_loaded_source_marks() {
        let mut st = state();
        assert_eq!(st.verb("source B"), Some(Ok(())));
        assert_eq!(st.source_seek(3), Ok(()));
        assert_eq!(st.verb("mark in"), Some(Ok(())));
        assert_eq!(st.source.as_ref().map(|m| m.marks), Some((Some(3), None)));
        assert_eq!(st.verb("mark in"), Some(Ok(())));
        assert_eq!(st.source.as_ref().map(|m| m.marks), Some((None, None)), "mark in again at 3 clears B's in");
        assert_eq!(st.source_seek(6), Ok(()));
        assert_eq!(st.verb("mark out"), Some(Ok(())));
        assert_eq!(st.verb("mark out"), Some(Ok(())));
        assert_eq!(st.source.as_ref().map(|m| m.marks), Some((None, None)), "mark out again at 6 clears B's out");
        assert_eq!((st.timeline.marks, st.undo_depth()), ((None, None), 0));
    }
}
// ---- STRIAUNDOHISTMOVETRACK (LEDGER SR9943): a move to another track names its row (named tail block) ----
// SR9106's undo words named a move onto another track by its word or its tick delta only (`clips-up`, `drag move +0`).
// ONE row rule, the face move note's (SR9419): a move names its landing track when every pick lands on one track
// (`clips-up to V2`, `drag move +0 to V2 (2 clips)`), and no row when the picks land on several tracks. It reads the
// model's own walk (`Timeline::nth_track`, the step rule `move_tracks` / `move_set_rows` commit) and label
// (`Timeline::track_label`). [`EditorState::entry_word`]'s `clips-up` / `clips-down` arm and `Drag::word_on` (view.rs
// tail) read it; `clips-to <label>` already names its row. Words stay under WORD_MAX: `drag move -1000 to V12 (3 clips)`
// is 32 bytes, a longer one is clipped on a char boundary.
impl EditorState {
    /// The label of the one track every pick of the set lands on when moved `steps` tracks of its own kind (`up`: the
    /// higher numbers); `None` when the picks land on several tracks, the set is empty, or a pick has no such track.
    pub fn landing_row(&self, steps: usize, up: bool) -> Option<String> {
        let mut rows = self.set.iter().map(|&(t, _)| self.timeline.nth_track(t, steps, up));
        let first = rows.next()??;
        rows.all(|r| r == Some(first)).then(|| self.timeline.track_label(first))
    }
    /// The row a move drag pressed on row `from` and released on row `to` lands on: `None` on its own row; a set (more
    /// than one pick, as `Drag::finish` moves it) through [`EditorState::landing_row`]; one clip `to`'s label.
    pub fn rows_word(&self, from: usize, to: usize) -> Option<String> {
        if from == to {
            return None;
        }
        if self.set.len() <= 1 {
            return Some(self.timeline.track_label(to));
        }
        let (a, b) = (self.timeline.track_number(from)?, self.timeline.track_number(to)?);
        self.landing_row(a.abs_diff(b), b > a)
    }
}
// ---- STRIATCENTRYNUDGE (LEDGER SR9902): `nudge`'s usage row (named tail block) ----
// `nudge <d>` ([`nudge_words`]) takes signed nonzero ticks; the host face also reads a signed timecode there (`stria::nle_face`
// `tc_amount_verb`). [`usage_of`] answers `nudge` with this row, so the host face's `nudge 0`, `nudge x` or a zero timecode
// read `nudge: usage: <row>` and a bad timecode's refusal ends `; usage: <row>`, as the sibling amount words do. The dispatch
// itself is unchanged: [`EditorState::verb`] still answers `None` for those shapes.

/// STRIATCENTRYNUDGE (SR9902): `nudge`'s usage (the step words `nudge-` / `nudge+` / `nudge-10` / `nudge+10` take none).
pub const NUDGE_USAGE: &str = "nudge <delta>";

#[cfg(test)]
mod striatcentrynudge_tests {
    use super::*;

    /// `usage_of("nudge")` is the const, which starts with its word; the step words have no row; the dispatch is unchanged.
    #[test]
    fn striatcentrynudge_usage_of_nudge() {
        assert_eq!(usage_of("nudge"), Some(NUDGE_USAGE));
        assert!(NUDGE_USAGE.starts_with("nudge "));
        for w in ["nudge-", "nudge+", "nudge-10", "nudge+10"] {
            assert_eq!(usage_of(w), None, "{w}");
        }
        assert_eq!(nudge_words("nudge 0"), None);
        assert_eq!(nudge_words("nudge x"), None);
    }
}

// ---- STRIAMARKERRENUMBERRENAME (LEDGER SR9944): marker_renamed is the rename op (named tail block) ----
// NLE-MARKER-RENUMBER-RENAMEOP. SR9494's `marker_renamed` now calls SR895's `Timeline::rename_marker` (its body was the
// delete op + the mark op + the two style ops). The one case the two bodies differ is renaming a marker to the name it
// already carries (the old body: Some, unchanged; the op: None); `marker_renumber_plan` lists only names that change,
// so it cannot arise. These tests pin both facts. Written, not run.
#[cfg(test)]
mod striamarkerrenumberrename_tests {
    use super::*;
    use crate::{Clip, Kind, Timeline};

    fn st() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 40, 0)];
        EditorState::new(tl)
    }

    /// SR9944 M3: `marker_renamed` is the rename op: name only, colour and length kept; None on an empty tick and on
    /// the same name.
    #[test]
    fn striamarkerrenumberrename_renamed_is_the_rename_op() {
        let tl = Timeline::new(25).mark(4, "M9").unwrap().colour_marker(4, 2).unwrap().range_marker(4, 6).unwrap();
        let r = marker_renamed(&tl, 4, "M1").expect("the marker at 4");
        assert_eq!(Some(r.clone()), tl.rename_marker(4, "M1"));
        let m = r.marker_at(4).unwrap();
        assert_eq!((m.at, m.name.as_str(), m.colour, m.len), (4, "M1", 2, 6));
        assert_eq!(r.markers.len(), 1);
        assert!(marker_renamed(&tl, 5, "M1").is_none(), "no marker at 5");
        assert!(marker_renamed(&tl, 4, "M9").is_none(), "the same name is the op's None");
    }

    /// SR9944 M3: the plan never holds a same-name entry (so the op's None never fires), and a renumber keeps every
    /// marker's colour and length in one undo step.
    #[test]
    fn striamarkerrenumberrename_renumber_keeps_every_style() {
        let mut s = st();
        let tl = s.timeline.mark(2, "M1").unwrap().mark(8, "M5").unwrap().mark(14, "M7").unwrap();
        s.timeline = tl.colour_marker(8, 1).unwrap().range_marker(8, 3).unwrap().colour_marker(14, 3).unwrap().range_marker(14, 4).unwrap();
        let plan = s.marker_renumber_plan();
        assert_eq!(plan.len(), 2);
        for (at, name) in &plan {
            assert_ne!(&s.timeline.marker_at(*at).unwrap().name, name, "the plan lists only names that change");
        }
        assert_eq!(s.verb("marker-renumber"), Some(Ok(())));
        let got: Vec<(i64, &str, u8, i64)> = s.timeline.markers.iter().map(|m| (m.at, m.name.as_str(), m.colour, m.len)).collect();
        assert_eq!(got, alloc::vec![(2, "M1", 0, 0), (8, "M2", 1, 3), (14, "M3", 3, 4)]);
        assert_eq!(s.undo_depth(), 1);
    }
}

// ---- STRIATRACKDUPMETERS (LEDGER SR10121): the track map of one timeline step, read from what the state holds (named tail block) ----
// NLE-TRACK-DUP-METERS: a face keys per-track state by track index (Stria's meters, their holds and latches). After a
// track-list op (`add_track`, `remove_track`, `move_track`, `dup_track`, the header drag's `move_track_to`) or its plain
// undo / redo, that state must follow SR955's `TrackMap`. No new field: the reader takes the caller's `commits()` mark
// and `undo_depth()` from before the word. Exactly one change since the mark, else `None`. A falling undo depth is an
// `undo` (it always pops one): the undone entry's map sits on top of the redo side, read through `inv`. Otherwise a
// commit or a redo: the newest undo entry's map, read through `fwd` (a commit at UNDO_MAX keeps the depth, a redo raises
// it; both push their map on the undo side). A plain edit's entry holds `None`.
// STRIATRACKDUPMETERSDRAG (SR10181): several steps since the mark (`undo <n>`, `undo-all`, `redo-saved`) are read by
// `track_steps`, the one direction rule; `track_step` is its one-step view. n undos are read when the depth fell by exactly
// n (each undo pops one); n > 1 forward steps only when it rose by exactly n (n redos, or n commits below UNDO_MAX); a mix
// of undo and commit, or several commits at UNDO_MAX, gives `None` (NLE-TRACK-DUP-METERS-MAX owed).
impl EditorState {
    /// STRIATRACKDUPMETERSDRAG: the track maps of the timeline changes since `mark` (`commits()`) and `depth`
    /// (`undo_depth()`), both taken before them, in step order, and their direction (true = forward `fwd`, false = undo
    /// `inv`); a plain edit's step is `None`. `None` when nothing changed or the steps are not all one direction.
    pub fn track_steps(&self, mark: usize, depth: usize) -> Option<(&[Option<TrackMap>], bool)> {
        let n = self.commits.wrapping_sub(mark);
        let undone = depth.checked_sub(n) == Some(self.undo.len());
        let side = if undone { &self.track_maps.1 } else { &self.track_maps.0 };
        if n == 0 || n > side.len() || !(undone || n == 1 || self.undo.len().checked_sub(n) == Some(depth)) {
            return None;
        }
        Some((&side[side.len() - n..], !undone))
    }
    /// STRIATRACKDUPMETERS: `(map, forward)` of the ONE timeline change since `mark` (`commits()`) and `depth`
    /// (`undo_depth()`), both taken before it; `None` when no track moved or the count since `mark` is not one.
    pub fn track_step(&self, mark: usize, depth: usize) -> Option<(TrackMap, bool)> {
        let (s, fwd) = self.track_steps(mark, depth)?;
        match s {
            [Some(m)] => Some((*m, fwd)),
            _ => None,
        }
    }
}

// ---- STRIACLIPDUPTOBLACKOVER (LEDGER SR10112): a copy covering a picked clip whole carries its to-black to the clip's copy (named tail block) ----
// The to-black mirror of STRIACLIPDUPFROMBLACKOVER (SR10052): `copy-here` of a set whose later clip X fades to black laid an
// earlier clip's copy over X WHOLE (starting at or before X's start, ending at or past X's end): the overwrite carve dropped
// X before X's own copy was laid, so `place`'s retarget (`black_cut`) found no clip with X's source out edge and the whole
// word was refused `EditError::Transition`. SR9967's `dup_unblack` now also reads `dup_tail_over`: the fade comes off X
// before the ONE walk where X's copy keeps an open tail (`dup_tail_butted`, unchanged), SR9250's `dup_edges` lays it whole
// on the copy's tail, and SR10025's `dup_kept` stays the one rule after the walk (laid again, or the word refuses). Insert
// and InsertAll skip the clause (SR9959's skip, mirrored): an insert shifts X instead of carving it, so a pre-walk cover
// would take a fade off a clip that keeps it (worked: `copy-here insert` at 18 keeps X's fade at 35 and adds one at 43).
// Worked by hand: a butted copy tail keeps the fade and refuses as before; a fade on a clip not in the set is never
// touched; delta 0 and delta below 0 reach the same timeline as today's retarget. A copy starting inside X before the black
// and ending at or past X's end (NLE-CLIP-DUP-TOBLACK-PAST) is owed; one starting inside the black is NLE-CLIP-DUP-TOBLACK-INSIDE.

/// Whether a copy of `items` on track `t` covers clip `c` whole (starts at or before its start, ends at or past its end);
/// false for an insert `mode`.
fn dup_tail_over(t: usize, c: Clip, items: &[(usize, crate::Kind, Clip)], mode: Option<crate::Mode>) -> bool {
    if matches!(mode, Some(crate::Mode::Insert | crate::Mode::InsertAll)) {
        return false;
    }
    items.iter().any(|&(l, _, o)| l == t && o.at <= c.at && c.end() <= o.end())
}

#[cfg(test)]
mod striaclipduptoblackover_tests {
    use super::*;
    use crate::{Kind, SourceId, TransitionKind};

    /// One video track holding `v1` (sources A and B, 50 ticks each), a to-black of 2 ticks on the clip ending at `black`.
    fn state(v1: Vec<Clip>, black: i64) -> EditorState {
        let mut tl = Timeline::new(25);
        let _a = tl.add_source("A", 50);
        let _b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = v1;
        let tl = tl.add_transition_to_black(0, black, TransitionKind::Dissolve, 2).unwrap();
        EditorState::new(tl)
    }

    /// W's copy lands at 15..25, exactly over X (20..25): X is gone from the lane, the fade moves whole to X's copy's tail at 40.
    #[test]
    fn striaclipduptoblackover_whole_cover_fade_moves() {
        let (a, b) = (SourceId(0), SourceId(1));
        let mut st = state(alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 5, 20)], 25);
        let tl0 = st.timeline.clone();
        let x = tl0.tracks[0].transitions[0];
        st.select_many(&[(0, 0), (0, 1)], false);
        st.playhead = 15;
        assert_eq!(st.verb("copy-here"), Some(Ok(())));
        assert_eq!(
            st.timeline.tracks[0].clips,
            alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(a, 0, 10, 15), Clip::new(b, 0, 5, 35)]
        );
        assert_eq!(st.timeline.tracks[0].transitions, alloc::vec![Transition { at: 40, ..x }], "the fade moves whole to the copy's tail, every field carried");
        assert_eq!(st.undo_depth(), 1);
        assert_eq!(st.verb("undo"), Some(Ok(())));
        assert_eq!(st.timeline, tl0, "one undo");
    }

    /// W's copy at 18..28 runs past X's end into Y (A20..25 at 27, not picked): Y keeps A21..25 at 28, the fade moves to 43.
    #[test]
    fn striaclipduptoblackover_past_end_fade_moves() {
        let (a, b) = (SourceId(0), SourceId(1));
        let mut st = state(alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 5, 20), Clip::new(a, 20, 25, 27)], 25);
        let x = st.timeline.tracks[0].transitions[0];
        st.select_many(&[(0, 0), (0, 1)], false);
        st.playhead = 18;
        assert_eq!(st.verb("copy-here"), Some(Ok(())));
        assert_eq!(
            st.timeline.tracks[0].clips,
            alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(a, 0, 10, 18), Clip::new(a, 21, 25, 28), Clip::new(b, 0, 5, 38)]
        );
        assert_eq!(st.timeline.tracks[0].transitions, alloc::vec![Transition { at: 43, ..x }]);
        assert_eq!(st.undo_depth(), 1);
    }

    /// Z starts at 40, X's copy's tail: the fade has no open tail, so it stays on the original and the word is refused.
    #[test]
    fn striaclipduptoblackover_copy_tail_butted_refused() {
        let (a, b) = (SourceId(0), SourceId(1));
        let mut st = state(alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 5, 20), Clip::new(a, 20, 23, 40)], 25);
        let tl0 = st.timeline.clone();
        st.select_many(&[(0, 0), (0, 1)], false);
        st.playhead = 15;
        assert_eq!(st.verb("copy-here"), Some(Err(EditError::Transition)));
        assert_eq!((st.timeline == tl0, st.undo_depth()), (true, 0), "state unchanged, the fade still on the original");
    }

    /// `copy-here insert` at 18 shifts X to 30..35 (its fade to 35) and lays X's copy at 38: the clause is skipped, X keeps
    /// its fade and `dup_edges` lays one on the copy's tail at 43, as before.
    #[test]
    fn striaclipduptoblackover_insert_untouched() {
        let (a, b) = (SourceId(0), SourceId(1));
        let mut st = state(alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 5, 20)], 25);
        let x = st.timeline.tracks[0].transitions[0];
        st.select_many(&[(0, 0), (0, 1)], false);
        st.playhead = 18;
        assert_eq!(st.verb("copy-here insert"), Some(Ok(())));
        assert_eq!(
            st.timeline.tracks[0].clips,
            alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(a, 0, 10, 18), Clip::new(b, 0, 5, 30), Clip::new(b, 0, 5, 38)]
        );
        assert_eq!(st.timeline.tracks[0].transitions, alloc::vec![Transition { at: 35, ..x }, Transition { at: 43, ..x }]);
        assert_eq!(st.undo_depth(), 1);
    }

    /// The fade belongs to a clip NOT in the set: a copy over it whole stays refused, nothing taken off.
    #[test]
    fn striaclipduptoblackover_unpicked_black_untouched() {
        let (a, b) = (SourceId(0), SourceId(1));
        let mut st = state(alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 5, 20)], 25);
        let tl0 = st.timeline.clone();
        st.select(0, 0).unwrap();
        st.playhead = 15;
        assert_eq!(st.verb("copy-here"), Some(Err(EditError::Transition)));
        assert_eq!((st.timeline == tl0, st.undo_depth()), (true, 0));
    }

    /// Delta 0: X alone, playhead 20, X's copy lands exactly on X. The fade comes off and `dup_edges` lays it back at 25:
    /// the same timeline as before, one undo step.
    #[test]
    fn striaclipduptoblackover_delta_zero_same() {
        let (a, b) = (SourceId(0), SourceId(1));
        let mut st = state(alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 5, 20)], 25);
        let tl0 = st.timeline.clone();
        st.select(0, 1).unwrap();
        st.playhead = 20;
        assert_eq!(st.verb("copy-here"), Some(Ok(())));
        assert_eq!(st.timeline, tl0, "X's copy on X, the fade whole at 25");
        assert_eq!(st.undo_depth(), 1);
    }

    /// Delta below 0: X B0..5 at 20 and Y A0..10 at 30 picked, playhead 10: X's copy at 10..15 is laid first, Y's copy at
    /// 20..30 covers X whole. The fade comes off and `dup_edges` lays it at 15 (today's `black_cut` moved it there too).
    #[test]
    fn striaclipduptoblackover_delta_below_zero_same() {
        let (a, b) = (SourceId(0), SourceId(1));
        let mut st = state(alloc::vec![Clip::new(b, 0, 5, 20), Clip::new(a, 0, 10, 30)], 25);
        let x = st.timeline.tracks[0].transitions[0];
        st.select_many(&[(0, 0), (0, 1)], false);
        st.playhead = 10;
        assert_eq!(st.verb("copy-here"), Some(Ok(())));
        assert_eq!(
            st.timeline.tracks[0].clips,
            alloc::vec![Clip::new(b, 0, 5, 10), Clip::new(a, 0, 10, 20), Clip::new(a, 0, 10, 30)]
        );
        assert_eq!(st.timeline.tracks[0].transitions, alloc::vec![Transition { at: 15, ..x }]);
        assert_eq!(st.undo_depth(), 1);
    }

    /// The predicate alone, X at 20..25: copies 15..25, 20..25 and 18..28 cover it; 21..31 (starts inside), 15..24 (ends
    /// inside), a copy on another lane and any insert mode do not.
    #[test]
    fn striaclipduptoblackover_predicate() {
        let (a, b) = (SourceId(0), SourceId(1));
        let x = Clip::new(b, 0, 5, 20);
        let one = |t: usize, c: Clip| alloc::vec![(t, Kind::Video, c)];
        let ow = Some(crate::Mode::Overwrite);
        assert!(dup_tail_over(0, x, &one(0, Clip::new(a, 0, 10, 15)), ow));
        assert!(dup_tail_over(0, x, &one(0, Clip::new(b, 0, 5, 20)), ow));
        assert!(dup_tail_over(0, x, &one(0, Clip::new(a, 0, 10, 18)), ow));
        assert!(!dup_tail_over(0, x, &one(0, Clip::new(a, 0, 10, 21)), ow));
        assert!(!dup_tail_over(0, x, &one(0, Clip::new(a, 0, 9, 15)), ow));
        assert!(!dup_tail_over(0, x, &one(1, Clip::new(a, 0, 10, 15)), ow));
        assert!(!dup_tail_over(0, x, &one(0, Clip::new(a, 0, 10, 15)), Some(crate::Mode::Insert)));
        assert!(!dup_tail_over(0, x, &one(0, Clip::new(a, 0, 10, 15)), Some(crate::Mode::InsertAll)));
    }
}
// ---- STRIAMATCHBACKONE (LEDGER SR10126): match-back lands by the one shown rule (named tail block) ----
// NLE-MATCH-BACK-ONE: [`clip_tick_at`] is `Clip::key_shown` (SR10024's fold line NLE-POINT-SHOWN-FOLD for the match
// pair): `key_at` kept inside the clip is written once, in lib.rs, so `match-back` lands where a point on the same
// source tick is shown. Values unchanged.
// ---- STRIASNAPSHOTHISTORY (LEDGER SR10143): a put-back's undo entry names the version it puts back (named tail block) ----
// NLE-SNAPSHOT-HISTORY. SR9106's [`EditorState::entry_word`] named a bare `snapshot-restore` (the Restore button, the
// Ctrl/Meta+Shift+R chord) by the bare word, so the history line and `undo <n>` never said which kept version came back.
// Its guarded arm now names `snapshot-restore <name>`: the typed name trimmed, or for the bare word the newest kept version
// ([`EditorState::snapshot_newest`], the ONE newest rule the put-back `snapshot_restore_newest` reads too). The name is
// read at arm time (`arm_word`, before `verb_unnamed` dispatches the word in both `EditorState::verb` and `Face::verb`), and
// nothing on the road from there to the commit (`snapshot_verb` -> `snapshot_restore_newest` / `snapshot_restore` ->
// `commit`) writes the store, so the name is the version put back. An empty store refuses the bare word and commits nothing.
impl EditorState {
    /// STRIASNAPSHOTHISTORY: the newest kept version's name (the store keeps the newest last); `None` when nothing is kept.
    pub fn snapshot_newest(&self) -> Option<&str> {
        self.snapshots.last().map(|(n, _)| n.as_str())
    }
    /// STRIASNAPSHOTHISTORY: the undo word of a `snapshot-restore` word: `snapshot-restore <name>`, the name the put-back
    /// reads (typed, trimmed; bare: the newest); the bare word on an empty store (it refuses; nothing is committed or named).
    fn snapshot_restore_word(&self, v: &str) -> String {
        let rest = v.trim_start()["snapshot-restore".len()..].trim();
        let name = if rest.is_empty() {
            self.snapshot_newest().unwrap_or("")
        } else {
            rest
        };
        if name.is_empty() {
            return String::from("snapshot-restore");
        }
        format!("snapshot-restore {name}")
    }
}
// ---- STRIACLIPREPLACELINK (LEDGER SR10144): `replace all` follows the clip link (named tail block) ----
// NLE-CLIP-REPLACE-LINK-SR863. A selected clip with a nonzero `Clip::group` takes its link mates (`Timeline::mates`, SR863's
// linked-set road) INSTEAD of the mirror rule: an unlinked mirror beside it is left alone. A mate on a track whose kind the
// loaded source does not lay is left alone (SR9298's rule). A mate whose old reel is not the selected clip's old reel is
// left alone too (seat narrowing at the gate; owed NLE-CLIP-REPLACE-LINK-OTHERREEL). Each kept mate is built by the parent's
// one body `replace_pick` from `a + (o.src_in - c.src_in)`, its own length kept; one refusal refuses the whole word. A
// mate on the selected clip's own track is included. Group 0: `replace_mirrors`, unchanged.

/// STRIACLIPREPLACELINK: the clips `replace all` swaps beside the selected clip `c` at `(track, idx)`: for a linked clip its
/// mates on a laid kind from the same old reel, else the mirrors (`replace_mirrors`), each with its pick.
fn replace_mates(tl: &Timeline, (track, idx): (usize, usize), c: &Clip, kinds: &[crate::Kind]) -> Vec<((usize, usize), Clip)> {
    if c.group == 0 {
        return replace_mirrors(tl, track, c, kinds);
    }
    tl.mates(track, idx)
        .into_iter()
        .filter(|&p| p != (track, idx))
        .filter(|&(t, _)| kinds.contains(&tl.tracks[t].kind))
        .map(|(t, i)| ((t, i), tl.tracks[t].clips[i]))
        .filter(|(_, o)| o.src == c.src)
        .collect()
}

// ---- STRIACOPYPASTETRANS (LEDGER SR10147): copy records the joins between copied neighbours, paste lays them (named tail block) ----
// NLE-COPYPASTE-TRANSITIONS. SR854's clipboard held the clips only, so a pasted pair that had a transition or an explicit
// audio crossfade on its cut landed with a hard cut. SR9230's join rule (a transition, not from or to black, or an explicit
// audio crossfade, on the cut BETWEEN two butted set neighbours) is ONE reader, `set_joins`, which `dup_joins` and `copy`
// both read. `copy` records the joins beside the clipboard (`clip_joins`, the copy-time snapshot like the clips:
// session state, never in the Timeline, undo, the EDL or the dirty state; cleared by `clip_from_reset`, which every
// clipboard writer calls after its write). `paste_as` lays each one on the pasted pair's cut through the model's own ops
// (`put_transition`, `add_audio_xfade`) before its ONE commit. A copied butted pair always lands butted again (one delta,
// one track offset); a recorded join whose pair is missing or not butted refuses the whole paste `EditError::Transition`
// (dup's rule for a join the model refuses), which no copy then paste road reaches. `cut` records none: a joined pair
// cannot be lifted (`EditError::Transition`). A join on the set's outer edge is not recorded.
impl EditorState {
    /// STRIACOPYPASTETRANS: each join between two butted neighbours of `picks` (indices into `self.timeline`) as
    /// `(outgoing pick, incoming pick, the cut's transition, its explicit audio crossfade)`, in `picks` order.
    fn set_joins(&self, picks: &[(usize, usize)]) -> Vec<(usize, usize, Option<Transition>, Option<crate::AudioXfade>)> {
        let mut out = Vec::new();
        for (ko, &(t, i)) in picks.iter().enumerate() {
            let Some(ki) = picks.iter().position(|&p| p == (t, i + 1)) else { continue };
            let Some(tr) = self.timeline.tracks.get(t) else { continue };
            let (Some(o), Some(n)) = (tr.clips.get(i), tr.clips.get(i + 1)) else { continue };
            if o.end() != n.at {
                continue;
            }
            let cut = n.at;
            let x = tr.transitions.iter().find(|x| x.at == cut && !x.from_black && !x.to_black).copied();
            let a = self.timeline.audio_xfades.iter().find(|x| x.track == t && x.at == cut).copied();
            if x.is_some() || a.is_some() {
                out.push((ko, ki, x, a));
            }
        }
        out
    }
    /// STRIACOPYPASTETRANS: the pasted value `tl` with each recorded join laid on its pasted pair's cut (`items` in
    /// clipboard order). A pair missing from `items` or not landed butted on one track: `EditError::Transition`.
    fn paste_joins(&self, tl: Timeline, items: &[(usize, crate::Kind, Clip)]) -> Result<Timeline, EditError> {
        let mut tl = tl;
        for &(ko, ki, x, a) in &self.clip_joins {
            let (Some(o), Some(n)) = (items.get(ko), items.get(ki)) else { return Err(EditError::Transition) };
            if o.0 != n.0 || o.2.end() != n.2.at {
                return Err(EditError::Transition);
            }
            if let Some(x) = x {
                tl = tl.put_transition(n.0, Transition { at: n.2.at, ..x })?;
            }
            if let Some(a) = a {
                tl = tl.add_audio_xfade(n.0, n.2.at, a.dur, a.curve)?;
            }
        }
        Ok(tl)
    }
}
// ---- STRIALINKLONEMATE (LEDGER SR10179): a mate left alone by delete or lift unlinked (named tail block) ----
// NLE-LINK-LONE-MATE. After `alone` the set holds one member of a link group, and `delete` (`ripple_delete`) or `lift`
// (`lift_selected`) removed it while its mate kept the group by itself (chain mark, ", linked", a `* UNA GROUP` line of
// one, `link_av` passing it by). Both words now hand the groups the set held to SR10138's `Timeline::unlink_lone` on the
// edited value before the one commit: a mate left as the only member of its group goes to group 0, one undo step; two or
// more survivors stay linked; a mate on a locked track keeps its group. `cut` keeps the plain lift (`lift_kept`), so a
// cut then paste re-pairs as before (owed NLE-LINK-LONE-MATE-CUT); the range lifts are not touched (owed
// NLE-LINK-LONE-MATE-RANGE).
impl EditorState {
    /// STRIALINKLONEMATE: the link group of each clip in the set, in set order (a bad pick skipped: the set op refuses it).
    fn set_groups(&self) -> Vec<u32> {
        self.set.iter().filter_map(|&(t, i)| self.timeline.tracks.get(t)?.clips.get(i)).map(|c| c.group).collect()
    }
    /// STRIALINKLONEMATE: `cut`'s lift, the set lifted (`Timeline::lift_many`, ONE commit) with no unlink, then deselected.
    fn lift_kept(&mut self) -> Result<(), EditError> {
        self.selection.ok_or(EditError::NoClip)?;
        let tl = self.timeline.lift_many(&self.set)?;
        self.commit(tl)?;
        self.deselect();
        Ok(())
    }
}
// ---- STRIASELECTMORELOCK (LEDGER SR10180): the one skip every select word's pick loop reads (named tail block) ----
// SR10119's condition lifted into one fn: a locked or muted track (`Track::locked` / `Track::muted`) gives no pick. Read by
// `select_picks` (select-fwd / -back / -track), `select_more_picks` (select-invert / -under / -same) and `select_marks_picks`
// (select-marks [touch]; `select-marks track` reaches it through that fn). A scoped form whose primary sits on a skipped
// track finds no pick and SR9216's road refuses it `EditError::Select`; an every-track form picks on the other tracks.
impl EditorState {
    /// STRIASELECTMORELOCK: a locked or muted track gives no pick to any select word.
    fn select_skips(tr: &crate::Track) -> bool {
        tr.locked || tr.muted
    }
}

// ---- STRIAPASTEINSERTRETARGET (LEDGER SR10183): paste-insert keeps the originals' joins on the originals (named tail block) ----
// NLE-PASTE-INSERT-RETARGET. A pasted copy carries its original's source edges, and NLE3E's matcher (`moved_cut`, `black_cut`)
// knows a cut by those edges and takes the nearest match. `paste` and `paste-over` move no original, so an original cut sits at
// its old tick and wins. `paste-insert` pushes the originals on: copy V1's A@0 / B@10 with a dissolve at 10, paste-insert at 5,
// and the walk leaves the pasted cut at 15 and the original at 30, both with A's tail; 15 is nearer, so the original's dissolve
// landed on the pasted cut and the cut at 30 was bare (a to-black the same through `black_cut`). After the walk, the
// paste-insert road runs NLE3E's `retarget_transitions` once more, from the pre-paste timeline, over the pasted value without
// the pasted clips, so an original transition or explicit audio crossfade lands only on a cut of clips that were there before;
// SR10147's `paste_joins` then lays the pasted pair's own joins. The rule is the matcher's, unchanged; `moved_cut`,
// `black_cut`, `Timeline::paste_as` and `place` are untouched (dup / dup-ripple do not take this road). A paste-insert INTO a
// transitioned cut whose outgoing is copied (copy A alone, paste-insert at 10) landed the transition on the copy's cut and now
// refuses `EditError::Transition`, NLE3E's written rule (a clip inserted into the cut). Each pasted clip still starts at its
// item's `at` after the Insert walk (ascending items, `place` moves only clips at or after the new one, copied clips never
// overlap), so `at` names it. Cost, as read: one Timeline clone and one retarget per paste-insert.
impl EditorState {
    /// STRIAPASTEINSERTRETARGET: `tl` (the Insert walk's value over `items`) with every transition and explicit audio
    /// crossfade of the pre-paste timeline retargeted onto the clips that were there before (see the block comment).
    fn paste_retarget(&self, tl: Timeline, items: &[(usize, crate::Kind, Clip)]) -> Result<Timeline, EditError> {
        let mut bare = tl.clone();
        for &(t, _, c) in items {
            if let Some(tr) = bare.tracks.get_mut(t) {
                tr.clips.retain(|x| x.at != c.at);
            }
        }
        bare.retarget_transitions(&self.timeline)?;
        let mut tl = tl;
        for (tr, b) in tl.tracks.iter_mut().zip(&bare.tracks) {
            tr.transitions = b.transitions.clone();
        }
        tl.audio_xfades = bare.audio_xfades;
        tl.validate()?;
        Ok(tl)
    }
}
// ---- STRIAKEYRULINGS (LEDGER SR1305, RULINGS R134): the playhead step by a count (named tail block) ----
// `prev` / `next` step the playhead one frame (one tick; Left / Right on both faces, keys.rs). `prev <n>` / `next <n>`
// step it n frames through the same [`EditorState::nudge`] (a seek, clamped to the timeline, no commit): Shift+Left /
// Shift+Right bind `prev 10` / `next 10`. THE verb dispatch both faces call, so the kernel answers the word too.

/// `prev <n>` -> `-n`, `next <n>` -> `n` (n a positive tick count, two words exactly); any other shape is not this verb.
pub fn step_words(v: &str) -> Option<i64> {
    let mut w = v.split_ascii_whitespace();
    let sign = match w.next()? {
        "prev" => -1,
        "next" => 1,
        _ => return None,
    };
    let n = w.next()?.parse::<i64>().ok().filter(|&n| n > 0)?;
    w.next().is_none().then_some(sign * n)
}

// ---- STRIAUNITEDK (LEDGER SR10259): the four gain step words, named once (named tail block) ----
// `gain-` / `gain+` step the selected clip's gain and `track-gain-` / `track-gain+` its track's, one [`GAIN_STEP_CDB`] each,
// through THE verb dispatch. A face that words what a gain step did (the kernel Player's audio line) asks [`gain_step_word`]
// instead of keeping the list.

/// `v` is one of the four gain step words (surrounding spaces ignored, no argument).
pub fn gain_step_word(v: &str) -> bool {
    matches!(v.trim(), "gain-" | "gain+" | "track-gain-" | "track-gain+")
}

#[cfg(test)]
mod striaunitedk_gain_tests {
    use super::*;
    use crate::{Clip, Kind};

    /// Over every face word: `gain_step_word` is true exactly for the words whose verb moves the selected audio clip's gain
    /// or its track's gain by one step.
    #[test]
    fn striaunitedk_gain_step_word_is_the_step_words() {
        for w in crate::face::VERBS {
            let mut tl = Timeline::new(25);
            let a = tl.add_source("A", 100);
            tl.add_track(Kind::Audio);
            tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 40, 0)];
            let mut st = EditorState::new(tl);
            st.select(0, 0).unwrap();
            st.seek(5);
            let (c0, t0) = (st.timeline.tracks[0].clips[0].gain_cdb, st.timeline.tracks[0].gain_cdb);
            let _ = st.verb(w);
            let step = st.timeline.tracks.first().map_or(false, |t| t.clips.first().map_or(false, |c| (c.gain_cdb - c0).abs() == GAIN_STEP_CDB) || (t.gain_cdb - t0).abs() == GAIN_STEP_CDB);
            assert_eq!(gain_step_word(w), step, "{w}");
        }
        assert!(gain_step_word(" gain+ "));
        assert!(!gain_step_word("gain"));
        assert!(!gain_step_word("gain+ 3"));
    }
}
// ---- STRIANOSEL (LEDGER SR1338, R136): what an editor word does with NOTHING selected (named tail block) ----
// Peter (R136): "whatever others do on nothing selected". The seat's reading, built ONCE here behind THE dispatch
// (`EditorState::verb` -> `nosel`): every `Answer::Editor` word of `crate::keys` ROWS has ONE kind in [`NOSEL`].
// KIND 1 (`NoSel::Cut`): with nothing selected the word cuts at the playhead on the TARGET TRACKS ([`EditorState::cut_tracks`]:
// the `target` track when set, else every unlocked track the playhead falls strictly inside; a locked one is left as is and
// named in the note); the selection stays nothing. KIND 2 (`NoSel::Need`): needs a selection; it refuses as before, and a
// `NoClip` refusal says so ([`refusal_note`] -> `face::notes::needs_selection_note`). KIND 3 (`NoSel::Attr`) and the TRACK words
// (`NoSel::Track`): the word acts on THE clip [`EditorState::acting_clip`] picks (the one the schedule shows / plays at the
// playhead on the target tracks, `schedule::top_in`; else the highest target track's clip under the playhead anyway; a track
// word reads the second rule only, so a second `mute` reaches the track the first one muted), lent as the selection through
// `select` (the click's rule: a linked clip brings its mates, as a click does) for that ONE word, then nothing is selected
// again (FCP's rule; the selection never moves). The edit is the arm's ONE commit (one undo step); the history entry and the
// face note name the clip ([`Acted`], `face::notes::acted_tail`). `NoSel::Transition` (xfade, dur) and `NoSel::Same`: as before.
// With a selection every word runs exactly as before (`nosel` is `verb_unnamed`).

/// STRIANOSEL: the form a kind-1 word takes with nothing selected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CutForm {
    Split,
    Top,
    Tail,
    TopRipple,
    TailRipple,
    /// `split-all`: every unlocked track by its name, `target` ignored (unchanged).
    AllTracks,
}

/// STRIANOSEL: which tracks a kind-3 / track word looks on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Aim {
    Video,
    Audio,
    /// The video rule, then the audio rule.
    Either,
}

/// STRIANOSEL: why a word is unchanged by the rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    Navigation,
    View,
    Undo,
    Marks,
    Markers,
    Select,
    Source,
    WholeTimeline,
}

/// STRIANOSEL: a word's kind with nothing selected (R136).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoSel {
    Cut(CutForm),
    Need,
    Attr(Aim),
    Track(Aim),
    /// A transition word: with nothing selected it acts on the edit point at or nearest the playhead on the target tracks
    /// ([`EditorState::acting_cut`], NOSEL-TRANSITION, STRIAHOSTROADS T SR1356).
    Transition,
    Same(Why),
}

/// STRIANOSEL: what the last nothing-selected word acted on (session state, never undo, never in the EDL).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Acted {
    /// The clip the rule picked and the linked mates the word changed with it.
    Clip { at: (usize, usize), mates: Vec<(usize, usize)> },
    /// The tracks a kind-1 word cut and the locked tracks it left as they were.
    Cut { tracks: Vec<usize>, skipped: Vec<usize> },
    /// NOSEL-TRANSITION (STRIAHOSTROADS T, SR1356): the edit point (track, tick) a transition word acted on.
    Edit { track: usize, at: i64 },
}

/// STRIANOSEL: THE word -> kind table, one row per `face::words` Editor word (NOSEL-VERBS-ALL, SR1389-SR1392: every Editor word
/// has its row, tests/nosel.rs `strianosel_every_editor_word_has_a_row`) and the whole-timeline argument forms under a track
/// word's head.
pub const NOSEL: &[(&str, NoSel)] = &[
    ("mark-in", NoSel::Cut(CutForm::Top)),
    ("mark-out", NoSel::Cut(CutForm::Tail)),
    ("zoom+", NoSel::Same(Why::View)),
    ("zoom-", NoSel::Same(Why::View)),
    ("redo", NoSel::Same(Why::Undo)),
    ("delete", NoSel::Need),
    ("home", NoSel::Same(Why::Navigation)),
    ("end", NoSel::Same(Why::Navigation)),
    ("undo", NoSel::Same(Why::Undo)),
    ("prev", NoSel::Same(Why::Navigation)),
    ("next", NoSel::Same(Why::Navigation)),
    ("prev 10", NoSel::Same(Why::Navigation)),
    ("next 10", NoSel::Same(Why::Navigation)),
    ("nudge-", NoSel::Need),
    ("nudge+", NoSel::Need),
    ("nudge-10", NoSel::Need), // STRIAHOSTROADS E (SR1354): the step words joined THE dispatch (the seat's Q2)
    ("nudge+10", NoSel::Need),
    ("[", NoSel::Need),
    ("]", NoSel::Need),
    ("mark in", NoSel::Same(Why::Marks)),
    ("mark out", NoSel::Same(Why::Marks)),
    ("mark clear", NoSel::Same(Why::Marks)),
    ("slip-", NoSel::Need),
    ("slip+", NoSel::Need),
    ("slide-", NoSel::Need),
    ("slide+", NoSel::Need),
    ("slip-10", NoSel::Need),
    ("slip+10", NoSel::Need),
    ("slide-10", NoSel::Need),
    ("slide+10", NoSel::Need),
    ("mark", NoSel::Same(Why::Marks)),
    ("roll-", NoSel::Need),
    ("roll+", NoSel::Need),
    ("roll-10", NoSel::Need), // STRIAHOSTROADS E (SR1354)
    ("roll+10", NoSel::Need),
    // STRIAHOSTROADS T (SR1356): NOSEL-VERBS, the seat's ruling A: the arc's nine edit words that are no keys ROWS word
    ("speed", NoSel::Attr(Aim::Either)),
    ("rspeed", NoSel::Attr(Aim::Either)),
    ("title", NoSel::Same(Why::WholeTimeline)), // lays a new card at the playhead: no selection needed
    ("swap-prev-sync", NoSel::Need), // a spelling: its form's kind (`swap-prev sync`, Need)
    ("swap-next-sync", NoSel::Need),
    ("duration-ripple", NoSel::Need), // a spelling of `duration- ripple`: the selection's lengths
    ("duration+ripple", NoSel::Need),
    ("close-sync", NoSel::Same(Why::WholeTimeline)), // a spelling of `close-gaps sync`
    ("close-all", NoSel::Same(Why::WholeTimeline)), // a spelling of `close-gaps all`
    ("copy", NoSel::Need),
    ("cut", NoSel::Need),
    ("paste", NoSel::Same(Why::Source)),
    ("paste-insert", NoSel::Same(Why::Source)),
    ("track-up", NoSel::Need),
    ("track-down", NoSel::Need),
    ("cut-", NoSel::Same(Why::Navigation)),
    ("cut+", NoSel::Same(Why::Navigation)),
    ("marker-", NoSel::Same(Why::Navigation)),
    ("marker+", NoSel::Same(Why::Navigation)),
    ("insert", NoSel::Same(Why::Source)),
    ("overwrite", NoSel::Same(Why::Source)),
    ("insert-marked", NoSel::Same(Why::Marks)),
    ("overwrite-marked", NoSel::Same(Why::Marks)),
    ("xfade", NoSel::Transition),
    ("xfade-curve", NoSel::Transition),
    ("gain-", NoSel::Attr(Aim::Audio)),
    ("gain+", NoSel::Attr(Aim::Audio)),
    ("track-gain-", NoSel::Track(Aim::Audio)),
    ("track-gain+", NoSel::Track(Aim::Audio)),
    ("mute", NoSel::Track(Aim::Either)),
    ("solo", NoSel::Track(Aim::Either)),
    ("bright-", NoSel::Attr(Aim::Video)),
    ("bright+", NoSel::Attr(Aim::Video)),
    ("contrast-", NoSel::Attr(Aim::Video)),
    ("contrast+", NoSel::Attr(Aim::Video)),
    ("sat-", NoSel::Attr(Aim::Video)),
    ("sat+", NoSel::Attr(Aim::Video)),
    ("opacity-", NoSel::Attr(Aim::Video)),
    ("opacity+", NoSel::Attr(Aim::Video)),
    ("clip-off", NoSel::Attr(Aim::Either)),
    ("select-fwd", NoSel::Same(Why::Select)),
    ("select-back", NoSel::Same(Why::Select)),
    ("select-track", NoSel::Same(Why::Select)),
    ("select-invert", NoSel::Same(Why::Select)),
    ("select-under", NoSel::Same(Why::Select)),
    ("select-same", NoSel::Same(Why::Select)),
    ("pan-", NoSel::Attr(Aim::Audio)),
    ("pan", NoSel::Attr(Aim::Audio)),
    ("pan+", NoSel::Attr(Aim::Audio)),
    ("unmark all", NoSel::Same(Why::Markers)),
    ("crop-l+", NoSel::Attr(Aim::Video)),
    ("crop-l-", NoSel::Attr(Aim::Video)),
    ("crop-t+", NoSel::Attr(Aim::Video)),
    ("crop-t-", NoSel::Attr(Aim::Video)),
    ("crop-r+", NoSel::Attr(Aim::Video)),
    ("crop-r-", NoSel::Attr(Aim::Video)),
    ("crop-b+", NoSel::Attr(Aim::Video)),
    ("crop-b-", NoSel::Attr(Aim::Video)),
    ("link-av", NoSel::Same(Why::WholeTimeline)),
    ("unlink", NoSel::Need),
    ("link", NoSel::Need),
    ("unlink-all", NoSel::Same(Why::WholeTimeline)),
    ("pip key", NoSel::Attr(Aim::Video)),
    ("pip unkey", NoSel::Attr(Aim::Video)),
    ("source", NoSel::Same(Why::Source)),
    ("unload", NoSel::Same(Why::Source)),
    ("src-prev", NoSel::Same(Why::Source)),
    ("src-next", NoSel::Same(Why::Source)),
    ("src-in", NoSel::Same(Why::Source)),
    ("src-out", NoSel::Same(Why::Source)),
    ("match", NoSel::Same(Why::Source)),
    ("match-back", NoSel::Same(Why::Source)),
    ("dur-", NoSel::Transition),
    ("dur+", NoSel::Transition),
    ("env", NoSel::Attr(Aim::Audio)),
    ("env-del", NoSel::Attr(Aim::Audio)),
    ("env-", NoSel::Attr(Aim::Audio)),
    ("env+", NoSel::Attr(Aim::Audio)),
    ("reverse", NoSel::Attr(Aim::Either)),
    ("opacity-key", NoSel::Attr(Aim::Video)),
    ("opacity-unkey", NoSel::Attr(Aim::Video)),
    ("point prev", NoSel::Attr(Aim::Either)),
    ("point next", NoSel::Attr(Aim::Either)),
    ("target", NoSel::Same(Why::View)),
    ("pan-key", NoSel::Attr(Aim::Audio)),
    ("pan-unkey", NoSel::Attr(Aim::Audio)),
    ("track-lock", NoSel::Track(Aim::Either)),
    ("split-all", NoSel::Cut(CutForm::AllTracks)),
    ("label", NoSel::Attr(Aim::Either)),
    ("top", NoSel::Cut(CutForm::Top)),
    ("tail", NoSel::Cut(CutForm::Tail)),
    ("top-ripple", NoSel::Cut(CutForm::TopRipple)),
    ("tail-ripple", NoSel::Cut(CutForm::TailRipple)),
    ("extend-in", NoSel::Need),
    ("extend-out", NoSel::Need),
    ("dup", NoSel::Need),
    ("dup-ripple", NoSel::Need),
    ("split-marks", NoSel::Same(Why::Marks)),
    ("swap-prev", NoSel::Need),
    ("swap-next", NoSel::Need),
    ("fade-both", NoSel::Attr(Aim::Audio)),
    ("extend-in-ripple", NoSel::Need),
    ("extend-out-ripple", NoSel::Need),
    ("reverse-order", NoSel::Need),
    ("select-marks", NoSel::Same(Why::Select)),
    ("snapshot", NoSel::Same(Why::WholeTimeline)),
    ("snapshot-restore", NoSel::Same(Why::WholeTimeline)),
    ("trim-marks", NoSel::Same(Why::Marks)),
    ("crop-marks", NoSel::Same(Why::Marks)),
    ("lift-marks", NoSel::Same(Why::Marks)),
    ("extract-marks", NoSel::Same(Why::Marks)),
    ("replace", NoSel::Need),
    ("heal", NoSel::Same(Why::WholeTimeline)),
    ("swap-prev sync", NoSel::Need),
    ("swap-next sync", NoSel::Need),
    ("gap-next", NoSel::Same(Why::Navigation)),
    ("gap-prev", NoSel::Same(Why::Navigation)),
    ("gap-close", NoSel::Same(Why::WholeTimeline)),
    ("transition-next", NoSel::Same(Why::Navigation)),
    ("transition-prev", NoSel::Same(Why::Navigation)),
    ("transition-first", NoSel::Same(Why::Navigation)),
    ("transition-last", NoSel::Same(Why::Navigation)),
    ("clips-up", NoSel::Need),
    ("clips-down", NoSel::Need),
    ("marker-left", NoSel::Same(Why::Markers)),
    ("marker-right", NoSel::Same(Why::Markers)),
    ("align-start", NoSel::Need),
    ("align-end", NoSel::Need),
    ("align-here", NoSel::Need),
    ("align-end-here", NoSel::Need),
    ("purge-unused", NoSel::Same(Why::WholeTimeline)),
    ("in-", NoSel::Same(Why::Marks)),
    ("in+", NoSel::Same(Why::Marks)),
    ("out-", NoSel::Same(Why::Marks)),
    ("out+", NoSel::Same(Why::Marks)),
    ("marks-here", NoSel::Same(Why::Marks)),
    ("marks-all", NoSel::Same(Why::Marks)),
    ("goto-edit", NoSel::Same(Why::Navigation)),
    ("goto-redo", NoSel::Same(Why::Navigation)),
    ("clip-center", NoSel::Need),
    ("mark-selection", NoSel::Same(Why::Marks)),
    ("mark-clip", NoSel::Same(Why::Marks)),
    ("mark-track", NoSel::Same(Why::Marks)),
    ("select-linked", NoSel::Same(Why::Select)),
    ("alone", NoSel::Same(Why::Select)),
    ("undo-all", NoSel::Same(Why::Undo)),
    ("redo-all", NoSel::Same(Why::Undo)),
    ("marker-first", NoSel::Same(Why::Navigation)),
    ("marker-last", NoSel::Same(Why::Navigation)),
    ("copy-here", NoSel::Need),
    ("attrs-copy", NoSel::Need),
    ("attrs-paste", NoSel::Need),
    ("mark-markers", NoSel::Same(Why::Marks)),
    ("gap-close-all", NoSel::Same(Why::WholeTimeline)),
    ("gap-close-tracks", NoSel::Same(Why::WholeTimeline)),
    ("gap-close-sync", NoSel::Same(Why::WholeTimeline)),
    ("fill-gap", NoSel::Need),
    ("fill-gap-before", NoSel::Need),
    ("butt", NoSel::Need),
    ("track-dup", NoSel::Need),
    ("goto-in", NoSel::Same(Why::Navigation)),
    ("goto-out", NoSel::Same(Why::Navigation)),
    ("clip-center-marks", NoSel::Same(Why::Marks)),
    ("marker-clips", NoSel::Same(Why::Markers)),
    ("marker-selection", NoSel::Same(Why::Markers)),
    ("split", NoSel::Cut(CutForm::Split)),
    ("{", NoSel::Need),
    ("}", NoSel::Need),
    ("zoom0", NoSel::Same(Why::View)),
    ("size", NoSel::Attr(Aim::Video)),
    ("unmark", NoSel::Same(Why::Markers)),
    ("gap", NoSel::Need),
    ("close-gaps sync", NoSel::Same(Why::WholeTimeline)),
    ("track+ video", NoSel::Same(Why::WholeTimeline)),
    ("track-", NoSel::Need),
    ("freeze", NoSel::Same(Why::WholeTimeline)),
    // NOSEL-VERBS-ALL NV1 (LEDGER SR1389): the owed Editor words whose kind moves nothing: Same (no selection involved) and the
    // Need words whose refusal is not `NoClip` (it already says what is missing); MEASURE: PASS, Q1 (the track-clear words: Need)
    ("paste-over", NoSel::Same(Why::Source)),
    ("insert-all", NoSel::Same(Why::Source)),
    ("insert-marked-all", NoSel::Same(Why::Marks)),
    ("gap-select", NoSel::Same(Why::Marks)),
    ("in--", NoSel::Same(Why::Marks)),
    ("in++", NoSel::Same(Why::Marks)),
    ("out--", NoSel::Same(Why::Marks)),
    ("out++", NoSel::Same(Why::Marks)),
    ("marker colour", NoSel::Same(Why::Markers)),
    ("marker range", NoSel::Same(Why::Markers)),
    ("marker marks", NoSel::Same(Why::Markers)),
    ("marker-at-marks", NoSel::Same(Why::Markers)),
    ("marker-clear-marks", NoSel::Same(Why::Markers)),
    ("marker-every", NoSel::Same(Why::Markers)),
    ("marker-keep-marks", NoSel::Same(Why::Markers)),
    ("marker-snap", NoSel::Same(Why::Markers)),
    ("marker-renumber", NoSel::Same(Why::Markers)),
    ("marker-trim-marks", NoSel::Same(Why::Markers)),
    ("through", NoSel::Same(Why::Select)),
    ("select-here", NoSel::Same(Why::Select)),
    ("select-video", NoSel::Same(Why::Select)),
    ("select-audio", NoSel::Same(Why::Select)),
    ("select-short", NoSel::Same(Why::Select)),
    ("select-gaps-short", NoSel::Same(Why::Select)),
    ("track+ audio", NoSel::Same(Why::WholeTimeline)),
    ("freeze-all", NoSel::Same(Why::WholeTimeline)),
    ("snapshots", NoSel::Same(Why::WholeTimeline)),
    ("snapshot-drop", NoSel::Same(Why::WholeTimeline)),
    ("playhead-snap", NoSel::Same(Why::Navigation)),
    ("match-attrs", NoSel::Need),
    ("track-clear", NoSel::Need),
    ("track-clear-after", NoSel::Need),
    ("track-clear-before", NoSel::Need),
    ("track-clear-marks", NoSel::Need),
    ("track-cut-marks", NoSel::Need),
    ("rtrim", NoSel::Need),
    ("slip", NoSel::Need),
    ("slide", NoSel::Need),
    ("nudge", NoSel::Need),
    // NOSEL-VERBS-ALL NV2 (LEDGER SR1390): Need words whose nothing-selected `NoClip` now says what to select (`refusal_note`);
    // `clips-to` (its argument form refuses `NoClip`); `select-same-attrs` (Q4: its refusal is `NoClip` now)
    ("lift", NoSel::Need),
    ("split-sel", NoSel::Need),
    ("goto-sel", NoSel::Need),
    ("move-here", NoSel::Need),
    ("duration-", NoSel::Need),
    ("duration+", NoSel::Need),
    ("select-label", NoSel::Need),
    ("transition-all", NoSel::Need),
    ("transition-none", NoSel::Need),
    ("clips-to", NoSel::Need),
    ("select-same-attrs", NoSel::Need),
    // NOSEL-VERBS-ALL NV3 (LEDGER SR1391): kind 3 (the clip under the playhead) and the track words (its track); MEASURE: PASS,
    // the seat's Q2 (the gap words are track words); the note names the clip it acted on (`face::notes::acted_tail`)
    ("gain", NoSel::Attr(Aim::Audio)),
    ("fade-in", NoSel::Attr(Aim::Audio)),
    ("fade-out", NoSel::Attr(Aim::Audio)),
    ("env-curve", NoSel::Attr(Aim::Audio)),
    ("pip", NoSel::Attr(Aim::Video)),
    ("pip left", NoSel::Attr(Aim::Video)),
    ("pip right", NoSel::Attr(Aim::Video)),
    ("pip up", NoSel::Attr(Aim::Video)),
    ("pip down", NoSel::Attr(Aim::Video)),
    ("crop", NoSel::Attr(Aim::Video)),
    ("scale-", NoSel::Attr(Aim::Video)),
    ("scale+", NoSel::Attr(Aim::Video)),
    ("title-size-", NoSel::Attr(Aim::Video)),
    ("title-size+", NoSel::Attr(Aim::Video)),
    ("title-align", NoSel::Attr(Aim::Video)),
    ("title-ink", NoSel::Attr(Aim::Video)),
    ("title-style", NoSel::Attr(Aim::Video)),
    ("opacity-ease", NoSel::Attr(Aim::Video)),
    ("pitch", NoSel::Attr(Aim::Either)),
    ("reset-attrs", NoSel::Attr(Aim::Either)),
    ("attrs", NoSel::Attr(Aim::Either)),
    ("track-gain", NoSel::Track(Aim::Audio)),
    ("close-gaps", NoSel::Track(Aim::Either)),
    ("close-gaps keep", NoSel::Track(Aim::Either)),
    ("fill-gaps", NoSel::Track(Aim::Either)),
    ("fill-gaps-before", NoSel::Track(Aim::Either)),
    // the WHOLE-TIMELINE argument forms under a track word's head: their own rows, so the head's Track row (`lookup`'s first
    // token) never lends them a clip (`close-all` spells `close-gaps all`; `close-gaps sync` has its row above)
    ("close-gaps all", NoSel::Same(Why::WholeTimeline)),
    ("close-gaps keep all", NoSel::Same(Why::WholeTimeline)),
    ("close-gaps keep sync", NoSel::Same(Why::WholeTimeline)),
    // NOSEL-VERBS-ALL NV4 (LEDGER SR1392): the transition's type and ease with nothing selected: the transition at the edit at or
    // nearest the playhead (SR1356's `acting_cut`, the earlier on a tie), its note naming the cut; none in reach: as before
    ("kind", NoSel::Transition),
    ("ease", NoSel::Transition),
];

/// STRIANOSEL: a word's kind: the exact word, else its first token, else the row whose word less a trailing `-` / `+` it is
/// (`nudge` for `nudge-`, `gain 3` takes `gain-`'s row); `None`: no row (unchanged).
pub fn nosel_kind(word: &str) -> Option<NoSel> {
    lookup(NOSEL, word).map(|r| r.1)
}

/// THE word-table lookup (STRIANOSEL's shape, shared by STRIAWORDROAD SR1345's `face::words::class_of`): the row naming the
/// exact word, else its first token, else the row whose word less a trailing `-` / `+` is that token. Here beside NOSEL
/// because the editor may not read `face` (face.rs's charter); `None`: no row.
pub(crate) fn lookup<T: Copy>(table: &[(&'static str, T)], word: &str) -> Option<(&'static str, T)> {
    let find = |w: &str| table.iter().find(|r| r.0 == w).copied();
    let head = word.split_ascii_whitespace().next()?;
    find(word).or_else(|| find(head)).or_else(|| table.iter().find(|r| r.0 != head && r.0.trim_end_matches(['-', '+']) == head).copied())
}

impl Aim {
    fn kinds(self) -> &'static [crate::Kind] {
        match self {
            Aim::Video => &[crate::Kind::Video],
            Aim::Audio => &[crate::Kind::Audio],
            Aim::Either => &[crate::Kind::Video, crate::Kind::Audio],
        }
    }
}

impl EditorState {
    /// STRIANOSEL: the TARGET TRACKS a kind-1 word cuts with nothing selected: the `target` track when set (no clip strictly
    /// under the playhead there `NoClip`, locked `Locked`), else every unlocked track the playhead falls strictly inside
    /// (none `NoClip`; only locked ones `Locked`). THE one place kind 1 reads its tracks.
    pub fn cut_tracks(&self) -> Result<Vec<usize>, EditError> {
        let (tl, ph) = (&self.timeline, self.playhead);
        if let Some(t) = self.target {
            let tr = tl.tracks.get(t).ok_or(EditError::NoTrack)?;
            if tl.spanning(t, ph).is_none() {
                return Err(EditError::NoClip);
            }
            return if tr.locked { Err(EditError::Locked) } else { Ok(alloc::vec![t]) };
        }
        let under: Vec<usize> = (0..tl.tracks.len()).filter(|&k| tl.spanning(k, ph).is_some()).collect();
        let open: Vec<usize> = under.iter().copied().filter(|&k| !tl.tracks[k].locked).collect();
        match (open.is_empty(), under.is_empty()) {
            (false, _) => Ok(open),
            (true, true) => Err(EditError::NoClip),
            (true, false) => Err(EditError::Locked),
        }
    }
    /// STRIANOSEL: the locked tracks the playhead falls strictly inside that a kind-1 word with no target leaves as they are.
    fn cut_skipped(&self) -> Vec<usize> {
        if self.target.is_some() {
            return Vec::new();
        }
        (0..self.timeline.tracks.len()).filter(|&k| self.timeline.tracks[k].locked && self.timeline.spanning(k, self.playhead).is_some()).collect()
    }
    /// STRIANOSEL: THE clip a kind-3 (`NoSel::Attr`) or track (`NoSel::Track`) word acts on: the selection when there is one;
    /// with nothing selected, on the target tracks (`[target]` when set: a track of another kind than the aim's is
    /// `EditError::Kind`; else every track), for each kind of the aim in turn: the clip the schedule shows / plays at the
    /// playhead (`schedule::top_in`: the highest active track whose clip there is on; a track word skips this), else the
    /// highest target track's clip under the playhead anyway (switched off, or on a muted track). None:
    /// `EditError::NothingUnder` (NOSEL-VERBS-ALL NV2, SR1390, the seat's Q3: was `NoClip`, `NoTrack` for a track word), whose
    /// text says what to select.
    pub fn acting_clip(&self, kind: NoSel) -> Result<(usize, usize), EditError> {
        if let Some(p) = self.selection {
            return Ok(p);
        }
        let (aim, shown) = match kind {
            NoSel::Attr(a) => (a, true),
            NoSel::Track(a) => (a, false),
            _ => return Err(EditError::NoClip),
        };
        let (tl, ph) = (&self.timeline, self.playhead);
        let only = match self.target {
            Some(t) => {
                let k = tl.tracks.get(t).ok_or(EditError::NoTrack)?.kind;
                if !aim.kinds().contains(&k) {
                    return Err(EditError::Kind);
                }
                Some(t)
            }
            None => None,
        };
        let on = |i: usize| only.is_none_or(|t| t == i);
        for &k in aim.kinds() {
            if shown {
                if let Some(p) = crate::schedule::top_in(tl, k, ph, on) {
                    return Ok(p);
                }
            }
            if let Some(p) = (0..tl.tracks.len()).rev().filter(|&i| on(i) && tl.tracks[i].kind == k).find_map(|i| tl.clip_at(i, ph).map(|c| (i, c))) {
                return Ok(p);
            }
        }
        Err(EditError::NothingUnder)
    }
    /// STRIANOSEL: what the last nothing-selected word acted on (`None` after any other word).
    pub fn acted(&self) -> Option<&Acted> {
        self.acted.as_ref()
    }
    /// STRIANOSEL: the clip a word acted on: the selected clip, else the one the last nothing-selected word took.
    pub fn acting(&self) -> Option<Clip> {
        self.selected().or_else(|| match &self.acted {
            Some(Acted::Clip { at: (t, i), .. }) => self.timeline.tracks.get(*t)?.clips.get(*i).copied(),
            _ => None,
        })
    }
    /// STRIANOSEL: the history name of `w` (the armed word of `v`) with the clip a nothing-selected kind-3 / track word will
    /// act on, ` (V1 clip 1)` (`face::notes::clip_words`); `w` unchanged otherwise, and for an argument form (it may name its own target).
    fn nosel_name(&self, v: &str, w: String) -> String {
        if self.selection.is_some() || !NOSEL.iter().any(|r| r.0 == v) { // an argument form may name its own target: no name
            return w;
        }
        match nosel_kind(v) {
            Some(NoSel::Transition) if self.transition.is_none() => match self.acting_cut(v) {
                Ok((t, at, _)) => alloc::format!("{w} ({})", cut_words(&self.timeline, t, at)), // NOSEL-TRANSITION (SR1356): the undo step names the cut
                Err(_) => w,
            },
            Some(k @ (NoSel::Attr(_) | NoSel::Track(_))) => match self.acting_clip(k) {
                Ok(p) => alloc::format!("{w} ({})", crate::face::notes::clip_words(&self.timeline, p)),
                Err(_) => w,
            },
            _ => w,
        }
    }
    /// STRIANOSEL: the armed name of `v` read with the clip a nothing-selected kind-3 / track word will act on lent as the
    /// selection (so the name is the one a click on that clip then the word would give), then nothing selected again.
    fn nosel_armed(&mut self, v: &str) -> Option<String> {
        let lent = match (self.selection, nosel_kind(v)) {
            (None, Some(k @ (NoSel::Attr(_) | NoSel::Track(_)))) if NOSEL.iter().any(|r| r.0 == v) => self.acting_clip(k).ok(),
            _ => None,
        };
        if let Some((t, i)) = lent {
            let _ = self.select(t, i);
        }
        let w = self.entry_word(v).map(|w| self.counted_word(&w));
        if lent.is_some() {
            self.deselect();
        }
        w.map(|w| self.nosel_name(v, w))
    }
    /// STRIANOSEL: THE rule, run by [`EditorState::verb`] in place of `verb_unnamed` (see the block comment).
    fn nosel(&mut self, v: &str) -> Option<Result<(), EditError>> {
        self.acted = None;
        if self.selection.is_some() {
            return self.verb_unnamed(v);
        }
        let exact = NOSEL.iter().any(|r| r.0 == v);
        match nosel_kind(v) {
            Some(NoSel::Cut(f)) if exact && f != CutForm::AllTracks => Some(self.cut_word(f)),
            Some(NoSel::Transition) if exact && self.transition.is_none() && self.acting_cut(v).is_ok() => Some(self.cut_transition_word(v)), // NOSEL-TRANSITION (SR1356, file tail): no edit near: the arm as before, its refusal unchanged
            Some(k @ (NoSel::Attr(_) | NoSel::Track(_))) => {
                let (t, i) = match self.acting_clip(k) {
                    Ok(p) => p,
                    Err(e) if exact => return Some(Err(e)),
                    Err(_) => return self.verb_unnamed(v), // an argument form that names its own target (`size A fill`)
                };
                let before = self.timeline.clone();
                let _ = self.select(t, i);
                let r = self.verb_unnamed(v);
                let set = core::mem::take(&mut self.set);
                self.deselect();
                let changed = |&(mt, mi): &(usize, usize)| before.tracks.get(mt).and_then(|x| x.clips.get(mi)) != self.timeline.tracks.get(mt).and_then(|x| x.clips.get(mi));
                // an exact word always acted on the lent clip; an argument form (`track-gain A2 -6`) only when that clip, or for a
                // track word its track, changed (else it named its own target and the note must not name the lent clip)
                let hit = exact || if matches!(k, NoSel::Track(_)) { before.tracks.get(t) != self.timeline.tracks.get(t) } else { changed(&(t, i)) };
                if matches!(r, Some(Ok(()))) && hit {
                    let mates = set.into_iter().filter(|&m| m != (t, i)).filter(changed).collect();
                    self.acted = Some(Acted::Clip { at: (t, i), mates });
                }
                r
            }
            _ => self.verb_unnamed(v),
        }
    }
    /// STRIANOSEL: a kind-1 word's form with nothing selected over [`EditorState::cut_tracks`]; nothing selected after.
    fn cut_word(&mut self, f: CutForm) -> Result<(), EditError> {
        let tracks = self.cut_tracks()?;
        let skipped = self.cut_skipped();
        let r = match f {
            CutForm::Split => self.split_tracks(&tracks),
            CutForm::Top => self.top_tail(Edge::In, false),
            CutForm::Tail => self.top_tail(Edge::Out, false),
            CutForm::TopRipple => self.top_tail(Edge::In, true),
            CutForm::TailRipple => self.top_tail(Edge::Out, true),
            CutForm::AllTracks => self.split_all(),
        };
        self.deselect();
        if r.is_ok() {
            self.acted = Some(Acted::Cut { tracks, skipped });
        }
        r
    }
}

#[cfg(test)]
mod strianosel_tests {
    use super::*;
    use crate::Kind;

    /// SR1312's fixture: V1 and A1 hold A[0,20)@0 and B[0,10)@30, V2 holds B[0,10)@30; playhead 5.
    fn state() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.add_track(Kind::Video);
        for t in 0..2 {
            tl.tracks[t].clips = alloc::vec![Clip::new(a, 0, 20, 0), Clip::new(b, 0, 10, 30)];
        }
        tl.tracks[2].clips = alloc::vec![Clip::new(b, 0, 10, 30)];
        let mut st = EditorState::new(tl);
        st.seek(5);
        st
    }

    /// WITH a selection every NOSEL word runs exactly the arm (`verb_unnamed`) it ran before the rule: same answer, same
    /// timeline, same selection, on V1 clip 1 and on A1 clip 1.
    #[test]
    fn strianosel_with_a_selection_every_word_is_its_arm() {
        for &(w, _) in NOSEL {
            for p in [(0, 0), (1, 0)] {
                let mut a = state();
                a.select(p.0, p.1).unwrap();
                let mut b = a.clone();
                let ra = a.verb(w);
                let armed = b.arm_word(spelled(w));
                let rb = b.verb_unnamed(spelled(w)); // STRIAHOSTROADS T (SR1356): a spelling row's arm is its form's (`verb` spells first)
                b.disarm_word(armed);
                assert_eq!(ra, rb, "{w} on {p:?}");
                assert_eq!((&a.timeline, a.selection, &a.set), (&b.timeline, b.selection, &b.set), "{w} on {p:?}");
            }
        }
    }

    /// The lookup: exact, first token, the trimmed row; none for a word with no row.
    #[test]
    fn strianosel_kind_lookup() {
        assert_eq!(nosel_kind("split"), Some(NoSel::Cut(CutForm::Split)));
        assert_eq!(nosel_kind("gain 3"), Some(NoSel::Attr(Aim::Audio)));
        assert_eq!(nosel_kind("nudge"), Some(NoSel::Need));
        assert_eq!(nosel_kind("label red"), Some(NoSel::Attr(Aim::Either)));
        assert_eq!(nosel_kind("mark in"), Some(NoSel::Same(Why::Marks)));
        assert_eq!(nosel_kind("split-every 10"), None);
        assert_eq!(nosel_kind(""), None);
    }
}

// ---- STRIAHOSTROADS E (LEDGER SR1354): the edit words that were the host face's own arms (named tail block) ----
// `speed` / `speed <q>` (STRIACLIPSPEED SR829), bare `rspeed` (STRIACLIPSPEEDTHREE SR9031) and `title [<text>]` (STRIATITLECLIP
// SR828) were arms of stria's `Face::verb_unnamed`, checked before THE dispatch; they are the dispatch's first arm now (the
// same precedence), so both faces answer them. The one-token SPELLINGS of words with an argument (the host's button words)
// are resolved at the head of `EditorState::verb`, before the word is named: a spelling IS its form.

/// STRIACLIPSPEED (SR829): the speeds bare `speed` / `rspeed` step through (Q16): 1x, 2x, 4x.
pub const SPEED_CYCLE: [u32; 3] = [0x1_0000, 0x2_0000, 0x4_0000];

/// STRIATITLECLIP (SR828): a title card's length, in seconds.
pub const TITLE_SECS: u64 = 5;

/// `speed` -> `Some(None)` (cycle), `speed <q>` -> `Some(Some(q16))`; any other shape is not the word.
pub fn speed_word(v: &str) -> Option<Option<u32>> {
    if v == "speed" {
        return Some(None);
    }
    crate::speed_q16(v.strip_prefix("speed ")?.trim(), 1).map(Some)
}

/// STRIACLIPSPEEDTHREE (SR9031): THE speed cycle both buttons step: the selected clip's next rate in [`SPEED_CYCLE`] (1x
/// after the last, and after a rate off the cycle).
pub fn next_speed(st: &EditorState) -> Result<u32, EditError> {
    let now = st.selected().ok_or(EditError::NoClip)?.rate_q16;
    let i = SPEED_CYCLE.iter().position(|&r| r == now).map_or(0, |i| (i + 1) % SPEED_CYCLE.len());
    Ok(SPEED_CYCLE[i])
}

/// STRIACLIPSPEED (SR829): `speed` cycles the selected clip 1x / 2x / 4x, `speed <q>` sets it (no ripple).
pub fn speed_verb(st: &mut EditorState, v: &str) -> Result<(), EditError> {
    let q = match speed_word(v) {
        Some(Some(q)) => q,
        Some(None) => next_speed(st)?,
        None => return Err(EditError::NoClip),
    };
    st.set_speed(q)
}

/// STRIACLIPSPEEDTHREE (SR9031): bare `rspeed` cycles the same speeds with a ripple.
pub fn rspeed_cycle(st: &mut EditorState) -> Result<(), EditError> {
    let q = next_speed(st)?;
    st.ripple_speed(q)
}

/// STRIATITLECLIP (SR828): lay a [`TITLE_SECS`] title card holding `text` at the playhead.
pub fn add_title(st: &mut EditorState, text: &str) -> Result<(), EditError> {
    let tb = st.timeline.tb;
    let dur = (TITLE_SECS * tb.den / tb.num.max(1)) as i64;
    st.add_title(text, dur)
}

/// STRIAHOSTROADS E (SR1354): the one-token spellings of words that take an argument (the host face's button words),
/// each with the form it IS: STRIACLIPSWAPSYNCBUTTON (SR9968), STRIACLIPDURSTEPRIPPLEBUTTONS (SR9897), STRIAGAPSTHREE (SR9028).
pub const SPELLINGS: [(&str, &str); 6] = [
    ("swap-prev-sync", "swap-prev sync"),
    ("swap-next-sync", "swap-next sync"),
    ("duration-ripple", "duration- ripple"),
    ("duration+ripple", "duration+ ripple"),
    ("close-sync", "close-gaps sync"),
    ("close-all", "close-gaps all"),
];

/// The form `v` spells ([`SPELLINGS`], `v` trimmed), else `v`. Resolved BEFORE the word is named, so the undo step and a
/// refusal name the form (`swap-next sync`), on every face.
pub fn spelled(v: &str) -> &str {
    let t = v.trim();
    SPELLINGS.iter().find(|s| s.0 == t).map_or(v, |s| s.1)
}

impl EditorState {
    /// `speed` / `speed <q>`, bare `rspeed`, `title [<text>]` (a typed `\n` a line break, STRIAFREEZETHREE SR9029).
    fn speed_title_verb(&mut self, v: &str) -> Option<Result<(), EditError>> {
        if v == "rspeed" {
            return Some(rspeed_cycle(self));
        }
        if speed_word(v).is_some() {
            return Some(speed_verb(self, v));
        }
        let text = crate::face::notes::title_text(v)?;
        Some(add_title(self, &title_lines(text)))
    }
}

// ---- STRIAHOSTROADS T (LEDGER SR1356): NOSEL-TRANSITION, the transition words with nothing selected (named tail block) ----
// R136 ("whatever others do on nothing selected"), the seat's reading for the transition words (recalled, not looked up:
// Premiere, Final Cut and Resolve apply or adjust a transition at the edit point nearest the playhead on the targeted tracks).
// `xfade` / `xfade-curve` act on an AUDIO edit (a clip butting the one before it); `dur-` / `dur+` on a video transition's
// edit. THE REACH: on each target track only the two edits that bound the playhead (the last edit at or before it, the first
// after it): a person means the edit at or beside the playhead, never one clips away, and the reach needs no frame constant.
// THE TIE: equal distance -> the earlier edit; the same tick on two tracks -> the higher track (the one the picture shows /
// the sound plays first). A locked track is passed over as kind 1 does. Nothing found: the word runs its own arm as before
// (`xfade` refuses `NoClip`, `dur-` `Transition`), so a person far from any edit reads the same refusal as today.

/// `V1 cut at 00:00:00:10`: an edit point as the note and the undo step name it.
pub fn cut_words(tl: &crate::Timeline, t: usize, at: i64) -> alloc::string::String {
    alloc::format!("{} cut at {}", tl.track_label(t), jump_tc(tl, at))
}

impl EditorState {
    /// NOSEL-TRANSITION (SR1356): THE edit point a transition word `v` acts on with nothing selected: `(track, tick, index)`,
    /// the index being the transition's on that track (`dur-` / `dur+`) or the incoming clip's (`xfade`, `xfade-curve`). On
    /// the target tracks (`target` when set: a track of the wrong kind for the word is `EditError::Kind`; else every
    /// unlocked track), among the two edits bounding the playhead on each, the nearest (the earlier on a tie, the higher
    /// track on the same tick) that holds what the word needs: a transition at that tick (`dur`), an audio clip starting
    /// there butting the clip before it (`xfade`), with a clip crossfade on it (`xfade-curve`). None: `EditError::Transition`.
    pub fn acting_cut(&self, v: &str) -> Result<(usize, i64, usize), EditError> {
        let audio = matches!(v, "xfade" | "xfade-curve");
        let tl = &self.timeline;
        let ph = self.playhead;
        let tracks: Vec<usize> = match self.target {
            Some(t) => {
                let tr = tl.tracks.get(t).ok_or(EditError::NoTrack)?;
                if audio && tr.kind != crate::Kind::Audio {
                    return Err(EditError::Kind);
                }
                alloc::vec![t]
            }
            None => (0..tl.tracks.len()).filter(|&t| !tl.tracks[t].locked).collect(),
        };
        let mut best: Option<(i64, i64, usize, usize)> = None; // (distance, tick, track, index)
        for &t in tracks.iter().rev() {
            let tr = &tl.tracks[t];
            if audio && tr.kind != crate::Kind::Audio {
                continue;
            }
            let edits = tr.clips.iter().flat_map(|c| [c.at, c.end()]);
            let prev = edits.clone().filter(|&e| e <= ph).max();
            let next = edits.filter(|&e| e > ph).min();
            for e in prev.into_iter().chain(next) {
                let found = if audio {
                    tr.clips.iter().position(|c| c.at == e).filter(|&i| tr.clips.iter().any(|o| o.end() == e) && (v != "xfade-curve" || tl.crossfade_at(t, i).is_some_and(|x| x.partner == crate::Partner::Clip)))
                } else {
                    tr.transitions.iter().position(|x| x.at == e)
                };
                let Some(i) = found else { continue };
                let d = (e - ph).abs();
                if best.is_none_or(|b| d < b.0 || (d == b.0 && e < b.1)) {
                    best = Some((d, e, t, i));
                }
            }
        }
        best.map(|(_, at, t, i)| (t, at, i)).ok_or(EditError::Transition)
    }

    /// NOSEL-TRANSITION (SR1356): a transition word with nothing selected: the edit [`EditorState::acting_cut`] finds is lent
    /// (the transition selected for `dur-` / `dur+`, the incoming clip by the click's rule for `xfade` / `xfade-curve`), the
    /// word's own arm runs (one commit), nothing is selected after and [`Acted::Edit`] names the cut.
    fn cut_transition_word(&mut self, v: &str) -> Result<(), EditError> {
        let (t, at, i) = self.acting_cut(v)?;
        if matches!(v, "xfade" | "xfade-curve") {
            self.select(t, i)?;
        } else {
            self.select_transition(t, i)?;
        }
        let r = self.verb_unnamed(v).unwrap_or(Err(EditError::Transition));
        self.deselect();
        self.transition = None;
        if r.is_ok() {
            self.acted = Some(Acted::Edit { track: t, at });
        }
        r
    }
}
