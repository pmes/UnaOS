// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Stria — face (a part of `nle_face`). STRIA-FACE-FILE-CAP (LEDGER SR1549): nle_face.rs lines 14990-16074,
//! the blocks STRIAMARKSELECTIONNOTE to STRIADOCINFO, moved whole.

use super::*;

// ---- STRIAMARKSELECTIONNOTE (LEDGER SR9333): the mark words' span note (named tail block) ----
// NLE-MARK-SELECTION-NOTE. `mark-selection` / `mark-clip` still run through timeline_core's ONE verb dispatch
// (`EditorState::mark_selection` / `mark_clip`, one `set_marks` commit); a success, also one that left the marks as they
// were, is the face note `<word>: <in> .. <out>` naming the span the marks now hold; a refusal stays `<word>: <EditError>`
// in `last_error`, byte-identical to the fall-through.

impl Face {
    /// STRIAMARKSELECTIONNOTE: a mark span word through the one dispatch, the marks' span on the note; `None` for any
    /// other word.
    pub(super) fn mark_span_note(&mut self, v: &str) -> Option<bool> {
        if !matches!(v, "mark-selection" | "mark-clip" | "mark-track") { // STRIAMARKTRACK (SR9353): and `mark-track`
            return None;
        }
        match self.state.verb(v).unwrap_or(Err(EditError::NoClip)) {
            Ok(()) => {
                self.notes.error = None;
                self.notes.set(Some(timeline_core::face::notes::mark_span_note(&self.state.timeline, v))); // STRIAFACENOTES (SR1321): timeline_core::face's text
            }
            Err(e) => self.notes.error = Some(timeline_core::editor::refusal_note(v, &e)),
        }
        Some(true)
    }
}

// ---- STRIAGOTOSAVED (LEDGER SR9344): the playhead to where the timeline differs from the saved one (named tail block) ----
// `goto-saved` (a VERBS word, the transport's `Go Saved` button) reads the face's saved timeline (the one `dirty` compares
// against: as last opened or saved) through ONE accessor, seeks to the parent's `Timeline::first_difference` against it
// through THE one seek (no undo step, not dirty) and writes the goto note through the parent's `goto_note`; an equal
// timeline refuses `goto-saved: nothing changed since the save` (`EditError::UnchangedSinceSave`).

impl Face {
    /// STRIAGOTOSAVED: the timeline as last opened or saved (the one [`Face::dirty`] compares against).
    fn saved_timeline(&self) -> &Timeline {
        &self.clean
    }
    /// STRIAGOTOSAVED: the `goto-saved` word through the one seek, the tick on the shared goto note; `None` for any other word.
    pub(super) fn goto_saved_word(&mut self, v: &str) -> Option<bool> {
        if v != "goto-saved" {
            return None;
        }
        let r = match self.state.timeline.first_difference(self.saved_timeline()) {
            Some(t) => {
                self.state.seek(t);
                Ok(self.state.playhead)
            }
            None => Err(EditError::UnchangedSinceSave),
        };
        self.goto_note("goto-saved", r)
    }
}
// ---- STRIAMARKERSNOTE (LEDGER SR9342): the `markers` word's note (named tail block) ----
// `markers` (the Markers ? button) is a view word: the face places timeline_core's `EditorState::markers_note` (`markers: 2,
// previous <tc>, next <tc>`, `markers: none`) on the note slot; no dispatch, no commit (no undo step, not dirty).

impl Face {
}
// ---- STRIALOOPMARKSPAINT (LEDGER SR9349): the loop on the message row (named tail block) ----
// While `loop-marks` repeats (the parent's `Around.loop_from` set), the message row's idle text reads `loop: <in tc> .. <out tc>`:
// one link of `message_text`'s ONE chain, after the error, the note and the export line, before the reel line. The start
// note is dropped on the next taken input; this line stays until play, stop, a seek or a rate change ends the loop. `None`
// when not looping, so every message line outside a loop (and every labels-off golden) is byte-identical.
// NLE-PLAY-MARKS-LOOP-RULER (a loop badge on the ruler's marked span) BUILT by STRIAPLAYMARKSLOOPRULER SR9874 (file tail).

impl Face {
    /// STRIALOOPMARKSPAINT: `loop: <in tc> .. <out tc>` while `loop-marks` repeats; `None` otherwise.
    pub fn marks_loop_line(&self) -> Option<String> {
        let (from, to) = self.marks_loop_span()?; // STRIAPLAYMARKSLOOPRULER (SR9874): the one span rule (file tail)
        let fps = self.state.timeline.fps().unwrap_or(25).max(1);
        Some(format!("loop: {} .. {}", timeline_core::edl::timecode(from, fps), timeline_core::edl::timecode(to, fps)))
    }
}
// ---- STRIACLIPCENTERMORE (LEDGER SR9346): the clip-center note (named tail block) ----
// `clip-center` runs through timeline_core's ONE verb dispatch (`EditorState::center_selected`: a set moves whole by the
// primary's delta through `move_set`, a single clip through `move_selected`, one commit); a success is the face note
// `clip-center: <tc>` naming the primary clip's new start (already centered: its unchanged start); a refusal reads
// `clip-center: <EditError>` in `last_error`, byte-identical to the fall-through of `Face::verb`.

impl Face {
    /// STRIACLIPCENTERMORE: the `clip-center` word through the one dispatch, its new start on the note; `None` for any
    /// other word.
    pub(super) fn center_word(&mut self, v: &str) -> Option<bool> {
        if v != "clip-center" && v != "clip-center-marks" { // STRIACLIPCENTERMARKS (SR9390): the marks word notes through this fn too
            return None;
        }
        match self.state.verb(v).unwrap_or(Err(EditError::Center)) {
            Ok(()) => {
                self.notes.error = None;
                if let Some(c) = self.state.selected() {
                    self.notes.set(Some(format!("{v}: {}", center_tc(&self.state.timeline, c.at)))); // STRIACLIPCENTERMARKS (SR9390): the note carries the word pressed
                }
            }
            Err(e) => self.notes.error = Some(timeline_core::editor::refusal_note(v, &e)), // NOSEL-VERBS-ALL NV2 (SR1390): the one refusal text (was format!)
        }
        Some(true)
    }
}

/// STRIACLIPCENTERMORE: tick `t` as the message row words it: `HH:MM:SS:FF`, or the tick when the time base is not an
/// integer fps. The fold swaps this for `timeline_core::editor::jump_tc` (SR9303), the same rule (owed NLE-CLIP-CENTER-TC).
fn center_tc(tl: &Timeline, t: i64) -> String {
    timeline_core::editor::jump_tc(tl, t) // STRIAMARKSELNOTETC (SR9817): the fold swap done, THE tc rule (timeline_core editor.rs)
}
// ---- STRIAUNDOSAVED (LEDGER SR9347): undo-saved walks the undo stack back to the saved timeline (named tail block) ----
// NLE-UNDO-TO-SAVED. The saved timeline is the face's (`clean`, the one `dirty` compares against). A clean document is
// refused (`undo-saved: nothing changed since the save`), so is one whose undo stack does not hold the saved timeline
// (`undo-saved: the saved state is not in the undo history`), both before any step; otherwise timeline_core's ONE walk
// (`EditorState::walk_until`) steps the undo arm back until the timeline is the saved one, and the note is the depth
// note (`undo-saved: <n> back, <m> forward`). No commit: the walk pushes no undo step.

impl Face {
    /// STRIAUNDOSAVED: the `undo-saved` word; `None` for any other word.
    pub(super) fn undo_saved_word(&mut self, v: &str) -> Option<bool> {
        if v != "undo-saved" {
            return None;
        }
        if !self.dirty() {
            self.notes.error = Some("undo-saved: nothing changed since the save".into());
            return Some(true);
        }
        if self.state.undo_holds(&self.clean).is_none() {
            self.notes.error = Some(if self.state.redo_holds(&self.clean).is_some() { "undo-saved: the saved state is ahead: redo-saved" } else { "undo-saved: the saved state is not in the undo history" }.into()); // STRIAUNDOSAVEDREDO (SR9392): a save ahead names the word that reaches it
            return Some(true);
        }
        self.state.walk_until("undo", Some(&self.clean));
        self.notes.error = None;
        self.notes.set(Some(format!("undo-saved: {} back, {} forward", self.state.undo_depth(), self.state.redo_depth())));
        Some(true)
    }
}
// ---- STRIAMARKERSTEP (LEDGER SR9343): the marker step words' note and refusals (named tail block) ----
// `marker-left` / `marker-right` (the Move Marker < / Move Marker > buttons) are timeline_core's `EditorState::verb` words
// (`EditorState::step_marker`, ONE commit); the face words the result: a success is the face `note`
// (`marker-right: M1 at <tc>`, tc the new playhead through `marker_tc`, THE `editor::jump_tc` rule), a refusal is
// `last_error`: `marker-right: no marker at <tc>`, `marker-right: M2 is already at <tc>`, `marker-left: M1 is at the start
// <tc>`, `marker-right: M1 is at the end <tc>`. STRIAMARKERMOVE (SR9385): `marker-move <tick>` (no button; the witness's
// `marker-move:<tick>` token) moves it to the tick: note `marker-move: M1 at <tc>`, refusals as above plus
// `marker-move: 'x' is not a tick` and `marker-move: <tc> is past the end <tc>`.

impl Face {
    /// The marker step words (`timeline_core::editor::marker_step_word`) through the one dispatch, with their note or
    /// refusal; `None` for any other word.
    pub(super) fn marker_step_verb(&mut self, v: &str) -> Option<bool> {
        let ph = self.state.playhead;
        let to = timeline_core::editor::marker_step_word(v, ph, self.state.timeline.fps())?;
        let w = v.split_ascii_whitespace().next().unwrap_or("");
        let Some(to) = to else {
            let _ = self.state.verb(v);
            let rest = v.trim().strip_prefix(w).unwrap_or("").trim();
            self.notes.error = Some(marker_move_refusal(&self.state.timeline, w, rest));
            return Some(true);
        };
        let before = self.state.timeline.marker_at(ph).map(|m| m.name.clone());
        let r = self.state.verb(v).unwrap_or(Err(EditError::Marker));
        let other = self.state.timeline.marker_at(to).map(|m| m.name.clone());
        match (r, before) {
            (Ok(()), Some(name)) => self.notes.set(Some(format!("{w}: {name} at {}", self.marker_tc(self.state.playhead)))),
            (Err(EditError::Marker), None) => self.notes.error = Some(format!("{w}: no marker at {}", self.marker_tc(ph))),
            (Err(EditError::Negative), Some(name)) => self.notes.error = Some(format!("{w}: {name} is at the start {}", self.marker_tc(ph))),
            (Err(EditError::Marker), Some(_)) if w == "marker-move" && other.is_none() && to > self.state.timeline.end().max(0) => self.notes.error = Some(format!("{w}: {} is past the end {}", self.marker_tc(to), self.marker_tc(self.state.timeline.end().max(0)))),
            (Err(EditError::Marker), Some(_)) if other.is_some() => self.notes.error = Some(format!("{w}: {} is already at {}", other.unwrap_or_default(), self.marker_tc(to))),
            (Err(EditError::Marker), Some(name)) => self.notes.error = Some(format!("{w}: {name} is at the end {}", self.marker_tc(ph))),
            (r, _) => self.notes.error = Some(format!("{w}: {}", r.err().map_or_else(String::new, |e| e.to_string()))),
        }
        Some(true)
    }
}
// ---- STRIASOURCEPURGE (LEDGER SR9350): `purge-unused`, the reels no clip plays removed (named tail block) ----
// An editing word through timeline_core's ONE verb dispatch (`EditorState::purge_unused`, one commit, one undo step; the
// document reads dirty, the selection is kept). A success is the face note `purge-unused: 1 reel removed` /
// `purge-unused: <n> reels removed`; nothing unused is `last_error` `purge-unused: every reel is used`; any
// `purge-unused <x>` is the usage line.
impl Face {
    /// STRIASOURCEPURGE: the `purge-unused` word; `None` for any other word.
    pub(super) fn purge_word(&mut self, v: &str) -> Option<bool> {
        let rest = v.strip_prefix("purge-unused")?;
        if !(rest.is_empty() || rest.starts_with(char::is_whitespace)) {
            return None;
        }
        if !rest.trim().is_empty() {
            self.notes.error = Some("purge-unused: usage: purge-unused".into());
            return Some(true);
        }
        let before = self.state.timeline.sources.len();
        match self.state.verb("purge-unused").unwrap_or(Err(EditError::NothingUnused)) {
            Ok(()) => {
                let n = before - self.state.timeline.sources.len();
                self.notes.error = None;
                self.notes.set(Some(if n == 1 { "purge-unused: 1 reel removed".to_string() } else { format!("purge-unused: {n} reels removed") }));
            }
            Err(e) => self.notes.error = Some(format!("purge-unused: {e}")),
        }
        Some(true)
    }
}

// ---- STRIAGAPCLOSETRACKS (LEDGER SR9351): gap-close-tracks on the transport (named tail block) ----
// `gap-close-tracks` (VERBS, the transport's `Close All Gaps` button; `Ctrl+Alt+8` on GTK, STRIAGAPCLOSEKEYS SR9391) goes through the
// parent `gap_word` (one word list, the one dispatch): every gap on every track closed in ONE undo step, the note
// `gap-close-tracks: <n> gaps closed on <m> tracks` (`1 gap`, `1 track`), the tally read before the close; a refusal reads
// `gap-close-tracks: <EditError>` in `last_error` (a paired audio fade that would come apart: `EditError::Pairing`). No new fn.

// ---- STRIACHANGEDNOTE (LEDGER SR9360): how the timeline differs from the saved one, as a note (named tail block) ----
// `changed` (a VERBS word, the transport's `Changed ?` button) reads the saved timeline through the parent's ONE accessor
// `saved_timeline` and notes `changed: <labels> differ, first at <tick words>` (`V1 differs`, `the marks differ`
// when only a field off the tracks differs: STRIACHANGEDDETAIL `changed_what`) or `changed: nothing since the save`; the tick
// through the lifted `tick_words`. A view word: no seek, no undo step, not dirty.

impl Face {
    /// STRIACHANGEDNOTE: the `changed` word's note; `None` for any other word.
    pub(super) fn changed_word(&mut self, v: &str) -> Option<bool> {
        if v != "changed" {
            return None;
        }
        let saved = self.saved_timeline();
        let first = self.state.timeline.first_difference(saved);
        let tracks = changed_what(&self.state.timeline, saved);
        self.notes.error = None;
        self.notes.set(Some(match first {
            None => "changed: nothing since the save".to_string(),
            Some(t) => {
                format!("changed: {tracks}, first at {}", tick_words(&self.state.timeline, t))
            }
        }));
        Some(true)
    }
}
// ---- STRIATRACKHEIGHTSCROLL (LEDGER SR9356): the tracks band's first shown row (named tail block) ----
// `rows-up` / `rows-down` (VERBS, two transport buttons before help) step `Face.row0` through timeline_core view's `row0_step`
// on the face's own layout, refused by name at either end (the message row names it). View state only: no `EditorState::verb`,
// no commit, not dirty. `Face::layout` applies it through `Layout::with_row0` (clamped), so every click, press, hover, drag and
// paint reads the same first row; at 0 (the default) the layout and every golden are unchanged.

impl Face {
    /// STRIATRACKHEIGHTSCROLL: the first track row this face shows (its layout's, clamped).
    pub fn row0(&self) -> usize {
        self.layout().row0
    }
}

#[cfg(test)]
mod striatrackheightscroll_tests {
    use super::*;

    /// A 320x100 face: two rows fit at 40 px (`rows-down` refused); at 64 px one shows, `rows-down` reaches the second and a
    /// click there selects on track 1; each end refuses by name; no undo step, not dirty.
    #[test]
    fn striatrackheightscroll_words_scroll_and_refuse() {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 100), PixelOrder::Rgba, false);
        assert!(f.verb("rows-down"));
        assert_eq!((f.row0(), f.notes.error.take()), (0, Some("rows-down: the last track row is in view".to_string())));
        assert!(f.verb("rows+"));
        assert!(f.verb("rows-down"));
        assert_eq!((f.row0(), f.notes.error.take()), (1, None));
        let l = f.layout();
        assert_eq!(l.row_y(1), l.tracks_y as i64);
        let (x, y) = l.point(1, 12);
        assert!(f.on(&SMessage::BrowserClick(x, y, 0)));
        assert_eq!(f.state.selection, Some((1, 1)));
        assert!(f.verb("rows-down"));
        assert_eq!((f.row0(), f.notes.error.take()), (1, Some("rows-down: the last track row is in view".to_string())));
        assert!(f.verb("rows-up"));
        assert_eq!((f.row0(), f.notes.error.take()), (0, None));
        assert!(f.verb("rows-up"));
        assert_eq!((f.row0(), f.notes.error.take()), (0, Some("rows-up: the first track row is at the top".to_string())));
        assert_eq!((f.state.undo_depth(), f.dirty()), (0, false));
        println!("striatrackheightscroll: rows+ rows-down -> row0 1, both ends refused");
    }

    /// The two words are VERBS immediately before `help` (the last).
    #[test]
    fn striatrackheightscroll_verbs_before_help() {
        let n = VERBS.len();
        assert_eq!(VERBS.iter().position(|v| *v == "rows-up").map(|k| &VERBS[k..k + 2]), Some(&["rows-up", "rows-down"][..])); assert_eq!(VERBS[n - 1], "help"); // STRIAVIEWINFO (SR9449): found by position (view-info now sits before help)
    }
}
// ---- STRIAGAPCLOSESYNC (LEDGER SR9375): gap-close-sync on the transport (named tail block) ----
// `gap-close-sync` (VERBS, the transport's `Close Sync Gaps` button; `Ctrl+Alt+9` on GTK, STRIAGAPCLOSEKEYS SR9391) goes through the
// parent `gap_word` (one word list, the one dispatch): every span empty on every track closed in ONE undo step, every later
// clip on every track moving by the same amount, the note `gap-close-sync: <n> spans closed, <t> ticks` (`1 span`), the
// spans read before the close; a refusal reads `gap-close-sync: <EditError>` in `last_error`. No new fn.

// ---- STRIAMARKBETWEENMARKERS (LEDGER SR9376): the `mark-markers` word's note and refusal (named tail block) ----
// `mark-markers` (the Mark Markers button) is timeline_core's `EditorState::verb` word (ONE commit through `set_marks`); the
// face words the result: the note `mark-markers: <in> .. <out>` (each through THE tc rule `jump_tc`), the refusal
// `mark-markers: no marker on the timeline`, any other refusal `mark-markers: <e>`.

impl Face {
    /// The `mark-markers` word through the one dispatch, with its note or refusal; `None` for any other word.
    pub(super) fn mark_markers_verb(&mut self, v: &str) -> Option<bool> {
        if v.trim() != "mark-markers" {
            return None;
        }
        match self.state.verb(v).unwrap_or(Err(EditError::Marker)) {
            Ok(()) => {
                let (a, b) = self.state.timeline.marks;
                self.notes.set(Some(format!("mark-markers: {} .. {}", self.marker_tc(a.unwrap_or(0)), self.marker_tc(b.unwrap_or(0)))));
            }
            Err(_) if self.state.timeline.markers.is_empty() => self.notes.error = Some(String::from("mark-markers: no marker on the timeline")),
            Err(e) => self.notes.error = Some(format!("mark-markers: {e}")),
        }
        Some(true)
    }
}
// ---- STRIATRACKSCROLLFOLLOW (LEDGER SR9382): the band follows the primary selection (named tail block) ----
// NLE-TRACK-HEIGHT-SCROLL-FOLLOW. `Face::on` keeps the primary selection from before the input and, after the input,
// calls [`Face::follow_primary`] once: when the primary moved to a row that is not wholly in the tracks band, `Face.row0`
// becomes the nearest first row that shows it (timeline_core view's `Layout::row0_showing`, clamped by the parent's
// `row0_max`). Nothing moves while a drag is live, when the primary is unchanged or gone, or when its row is shown; with the
// rows fitting `row0_showing` is the identity, so `on` returns what it returned and every golden is unchanged. View state
// only: no undo step, not dirty, no message.

impl Face {
    /// STRIATRACKSCROLLFOLLOW: after a taken input, bring a moved primary's row into view (true: the band moved).
    /// STRIASCROLLFOLLOWMORE (SR9404): `before` is `(primary, transition)`; the row followed is the primary clip's when the
    /// primary changed to Some, else the selected transition's when it changed to Some (the primary wins).
    pub(super) fn follow_primary(&mut self, before: (Option<(usize, usize)>, Option<(usize, usize)>)) -> bool {
        if self.core.drag.is_some() {
            return false;
        }
        let clip = self.state.selection.filter(|_| self.state.selection != before.0);
        let trans = self.state.transition.filter(|_| self.state.transition != before.1);
        let Some((row, _)) = clip.or(trans) else { return false };
        self.show_row(row) // STRIASCROLLFOLLOWAT (SR9415): the one band move (file tail)
    }
}

#[cfg(test)]
mod striatrackscrollfollow_tests {
    use super::*;

    fn word(f: &mut Face, w: &str) -> bool {
        f.on(&SMessage::Input { target: SURFACE.into(), text: w.into() })
    }

    /// 320x100 at 64 px shows one row: scrolled to row 1, select-all puts the primary on row 0 and the band follows it;
    /// `rows-down` then scrolls away again with no snap back (the primary did not change); a click on the shown row 1
    /// moves the primary without moving the band; no undo step, not dirty.
    #[test]
    fn striatrackscrollfollow_select_all_brings_row_in() {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 100), PixelOrder::Rgba, false);
        assert!(word(&mut f, "rows+"));
        assert!(word(&mut f, "rows-down"));
        assert_eq!(f.row0(), 1);
        assert!(f.on(&SMessage::BrowserSelectAll));
        assert_eq!((f.state.selection, f.row0()), (Some((0, 0)), 0));
        assert!(word(&mut f, "rows-down"));
        assert_eq!((f.row0(), f.notes.error.take()), (1, None));
        let (x, y) = f.layout().point(1, 12);
        assert!(f.on(&SMessage::BrowserClick(x, y, 0)));
        assert_eq!((f.state.selection, f.row0()), (Some((1, 1)), 1));
        assert_eq!((f.state.undo_depth(), f.dirty()), (0, false));
        println!("striatrackscrollfollow: select-all at row0 1 -> row0 0; rows-down holds; a shown click keeps row0 1");
    }

    /// With the rows fitting (the default face) a moved primary leaves the first row 0 and the paint equals a face whose
    /// selection was set by hand.
    #[test]
    fn striatrackscrollfollow_fitting_rows_are_identity() {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 240), PixelOrder::Rgba, false);
        let (tl2, src2) = synth_fixture();
        let mut hand = Face::new(EditorState::new(tl2), src2, (320, 240), PixelOrder::Rgba, false);
        assert_eq!(f.layout().row0_max(), 0);
        assert!(f.on(&SMessage::BrowserSelectAll));
        hand.state.select_all();
        assert_eq!(f.row0(), 0);
        assert_eq!(f.paint(), hand.paint());
        let (x, y) = f.layout().point(1, 12);
        assert!(f.on(&SMessage::BrowserClick(x, y, 0)));
        hand.state.seek(12);
        hand.state.select(1, 1).unwrap();
        assert_eq!((f.state.selection, f.row0()), (Some((1, 1)), 0));
        assert_eq!(f.paint(), hand.paint());
    }

    /// While a drag is live the band does not follow: a press on row 1's clip at row0 1, then select-all, keeps row0 1.
    #[test]
    fn striatrackscrollfollow_not_while_dragging() {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 100), PixelOrder::Rgba, false);
        assert!(word(&mut f, "rows+"));
        assert!(word(&mut f, "rows-down"));
        let (x, y) = f.layout().point(1, 14);
        f.on(&SMessage::BrowserButton { down: true, x, y, mods: 0, surface: 0 });
        assert!(f.dragging().is_some());
        f.on(&SMessage::BrowserSelectAll);
        assert_eq!((f.state.selection, f.row0()), (Some((0, 0)), 1));
    }
}
// ---- STRIASOURCEUSEDNEXT (LEDGER SR9387): `used-next` / `used-prev`, step to the next / previous clip of the source (named tail block) ----
// A view word (no undo step, not dirty): timeline_core's `EditorState::used_step` selects the next / previous clip that
// plays the primary's source (start tick, then track; no wrap) and seeks the playhead to its start. A success is the face
// note `<word>: <reel> at <tick>`; no clip that way is `last_error` `used-next: no later clip of <reel>` / `used-prev: no
// earlier clip of <reel>`; nothing selected is `<word>: no clip selected`; any `<word> <x>` is the usage line.
// The note carries the BARE tick: no face timecode rule is on this cut; `timeline_core::editor::jump_tc` is the fold swap.
impl Face {
}
// ---- STRIAUNDOSAVEDREDO (LEDGER SR9392): redo-saved walks the redo stack forward to the saved timeline (named tail block) ----
// NLE-UNDO-SAVED-REDO. The mirror of `undo-saved` for a save that lies AHEAD (undone past): a clean document is refused
// (`redo-saved: nothing changed since the save`), so is one whose redo stack does not hold the saved timeline
// (`redo-saved: the saved state is not in the redo history`), both before any step; otherwise timeline_core's ONE walk
// (`EditorState::walk_until`) steps the redo arm forward until the timeline is the saved one, and the note is the depth
// note (`redo-saved: <n> back, <m> forward`). No commit: the walk pushes no undo step.

impl Face {
    /// STRIAUNDOSAVEDREDO: the `redo-saved` word; `None` for any other word.
    pub(super) fn redo_saved_word(&mut self, v: &str) -> Option<bool> {
        if v != "redo-saved" {
            return None;
        }
        if !self.dirty() {
            self.notes.error = Some("redo-saved: nothing changed since the save".into());
            return Some(true);
        }
        if self.state.redo_holds(&self.clean).is_none() {
            self.notes.error = Some("redo-saved: the saved state is not in the redo history".into());
            return Some(true);
        }
        self.state.walk_until("redo", Some(&self.clean));
        self.notes.error = None;
        self.notes.set(Some(format!("redo-saved: {} back, {} forward", self.state.undo_depth(), self.state.redo_depth())));
        Some(true)
    }
}
// ---- STRIAPLAYAROUNDLEN (LEDGER SR9395): play-around <seconds> (named tail block) ----
// `play-around <seconds>` plays that many seconds either side of the playhead (1 to AROUND_MAX_SECS, a plain integer) on the
// parent's ONE bound and ONE start: the parent `around_word` reads the length here; the bare word keeps `AROUND_SECS`. Any
// other argument refuses by name on the message row (`play-around: <arg> is not 1 to 30 seconds`) and starts (and stops)
// nothing. The witness token `play-around:<n>` carries the form. STRIAPLAYAROUNDASYM (SR9414): `play-around <pre> <post>`. Owed: NLE-PLAY-AROUND-LEN-KEY, NLE-PLAY-AROUND-LEN-FRAC,
// NLE-PLAY-AROUND-LEN-ASYM.

/// STRIAPLAYAROUNDLEN (SR9395): the longest pre-roll / post-roll `play-around <seconds>` takes.
pub const AROUND_MAX_SECS: i64 = 30;

/// STRIAPLAYAROUNDLEN: `None` when `v` is not the `play-around` word; the seconds either side (the bare word: `AROUND_SECS`);
/// or the refusal line for a bad length. STRIAPLAYAROUNDASYM (SR9414): the pair (pre, post); `<pre> <post>` each 0 to 30, not both 0. STRIAPLAYAROUNDFRAC (SR9426): in TENTHS of a second. STRIAPLAYAROUNDFRAMES (SR9445): each length with its unit (true: frames).
pub(super) fn around_len(v: &str, fps: u32) -> Option<Result<((i64, bool), (i64, bool)), String>> {
    let mut words = v.split_whitespace();
    if words.next() != Some("play-around") {
        return None;
    }
    let rest: Vec<&str> = words.collect();
    let secs = |n: &str, lo: i64| -> Option<(i64, bool)> { if n.contains(':') { return timeline_core::edl::parse_tc(n, fps, 0).ok().filter(|s| (lo..=AROUND_MAX_SECS * fps as i64).contains(s)).map(|s| (s, true)); } if let Some(d) = n.strip_suffix('f') { if d.is_empty() || d.len() > 9 || !d.bytes().all(|b| b.is_ascii_digit()) { return None; } return d.parse::<i64>().ok().filter(|s| (lo..=AROUND_MAX_SECS * fps as i64).contains(s)).map(|s| (s, true)); } let (i, f) = n.split_once('.').unwrap_or((n, "0")); if i.is_empty() || i.len() > 4 || f.len() != 1 || !i.bytes().chain(f.bytes()).all(|b| b.is_ascii_digit()) { return None; } Some(i.parse::<i64>().ok()? * 10 + f.parse::<i64>().ok()?).filter(|s| (lo..=AROUND_MAX_SECS * 10).contains(s)).map(|s| (s, false)) }; // STRIAPLAYAROUNDTC (SR9465): `HH:MM:SS:FF` through `edl::parse_tc` in ticks (a frame each), 30 s at most; STRIAPLAYAROUNDFRAMES (SR9445): `<digits>f` in frames, 1f to 30 s through the frame rate; STRIAPLAYAROUNDFRAC (SR9426): `<digits>` or `<digits>.<one digit>` in tenths, integer math; STRIAPLAYAROUNDASYM (SR9414): the one digit test, both forms
    let ok = match rest.as_slice() {
        [] => return Some(Ok(((AROUND_SECS * 10, false), (AROUND_SECS * 10, false)))), // STRIAPLAYAROUNDFRAMES (SR9445): tenths, not frames; STRIAPLAYAROUNDFRAC (SR9426): in tenths
        [n] => secs(*n, 1).map(|s| (s, s)),
        [a, b] => secs(*a, 0).zip(secs(*b, 0)).filter(|&((p, _), (q, _))| p + q > 0), // STRIAPLAYAROUNDFRAMES (SR9445): the values, either unit; STRIAPLAYAROUNDASYM (SR9414): `<pre> <post>`
        _ => None,
    };
    Some(ok.ok_or_else(|| format!("play-around: {} is not 0.1 to {AROUND_MAX_SECS} seconds (tenths at most), 1f to {}f or a timecode {} to {} at {fps} fps, or a pre-roll and post-roll of 0 to {AROUND_MAX_SECS} (not both 0)", rest.join(" "), AROUND_MAX_SECS * fps as i64, timeline_core::edl::timecode(1, fps), timeline_core::edl::timecode(AROUND_MAX_SECS * fps as i64, fps)))) // STRIAPLAYAROUNDTC (SR9465): the timecode limit named; STRIAPLAYAROUNDFRAMES (SR9445): the frame limit named
}
// ---- STRIAROWSKEYS (LEDGER SR9399): the first-shown-row chords (named tail block) ----
// GTK's `Alt+Shift+Page_Up` / `Alt+Shift+Page_Down` (KEYS; GDK names the Page keys the same under Shift) send SR9356's
// `rows-up` / `rows-down`: VERBS words, so `Face::key` hands them to `Face::verb` and the parent's `rows_scroll_word` (view
// state only: no undo step, not dirty, refused by name at either end). The help names them (HELP).

#[cfg(test)]
mod striarowskeys_tests {
    use super::*;

    /// A 320x100 face at 64 px rows: Page_Down reaches the second row and is refused at the last, Page_Up comes back and is
    /// refused at the first; as text the chords are not taken; no undo step, not dirty; each chord is in its word's help row.
    #[test]
    fn striarowskeys_chords_scroll_and_refuse() {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 100), PixelOrder::Rgba, false);
        let key = |f: &mut Face, k: &str| f.on(&SMessage::BrowserKey(k.into()));
        assert!(f.verb("rows+"));
        assert!(key(&mut f, "Alt+Shift+Page_Down"));
        assert_eq!((f.row0(), f.notes.error.take()), (1, None));
        assert!(key(&mut f, "Alt+Shift+Page_Down"));
        assert_eq!((f.row0(), f.notes.error.take()), (1, Some("rows-down: the last track row is in view".to_string())));
        assert!(key(&mut f, "Alt+Shift+Page_Up"));
        assert_eq!((f.row0(), f.notes.error.take()), (0, None));
        assert!(key(&mut f, "Alt+Shift+Page_Up"));
        assert_eq!((f.row0(), f.notes.error.take()), (0, Some("rows-up: the first track row is at the top".to_string())));
        assert!(!f.on(&SMessage::BrowserText("Alt+Shift+Page_Up".into())), "a named chord is read from BrowserKey only");
        assert_eq!((f.state.undo_depth(), f.dirty()), (0, false));
        let rows = help_rows();
        for (k, w) in [("Alt+Shift+Page_Up", "rows-up"), ("Alt+Shift+Page_Down", "rows-down")] {
            assert!(KEYS.contains(&(k, w)), "{k}");
            let row = rows.iter().find(|r| r.0.split(" / ").any(|x| x == k)).expect("a help row");
            assert_eq!(row.1, help_phrase(w));
            assert_ne!(row.1, w, "{w}: a phrase, not the word");
        }
        println!("striarowskeys: Page_Down -> row0 1, both ends refused by name, help rows named");
    }
}
// ---- STRIAGAPCLOSEKEYS (LEDGER SR9391): the gap close chords (named tail block) ----
// `Ctrl+Alt+7` / `Ctrl+Alt+8` / `Ctrl+Alt+9` (GTK `BrowserKey` spellings: quartzite's image_view swallows Ctrl only with
// a, c or v and names a digit key by its digit) are KEYS rows sending `gap-close-all` / `gap-close-tracks` /
// `gap-close-sync`. Each is a VERBS word, so `Face::key` hands it to `Face::verb` and the parent `gap_word`: the same
// road, undo step and note as its transport button. Each has a HELP phrase, so the keys help names the chord. No new fn.
// Owed: NLE-GAP-CLOSE-KEYS-MAC (AppKit spellings), NLE-GAP-CLOSE-KEYS-ALTGR (layouts where Ctrl+Alt is AltGr).

// ---- STRIAMARKERCLIPS (LEDGER SR9396): the marker-clips word's note and refusals (named tail block) ----
// `marker-clips` (the Mark Clips button) is timeline_core's `EditorState::verb` word (ONE commit); the face words the
// result: a success is the face `note` (`marker-clips: 1 marker added` / `marker-clips: <n> markers added`), a refusal is
// `last_error` (`marker-clips: no clip on the track`, `marker-clips: every clip start is marked`, `marker-clips: <e>`).

impl Face {
    /// The `marker-clips` word through the one dispatch, with its note or refusal; `None` for any other word.
    pub(super) fn marker_clips_verb(&mut self, v: &str) -> Option<bool> {
        if !timeline_core::editor::marker_clips_word(v) {
            return None;
        }
        let before = self.state.timeline.markers.len();
        let empty = self.state.marker_clips_track().and_then(|t| self.state.timeline.tracks.get(t)).is_some_and(|tr| tr.clips.is_empty());
        match self.state.verb(v).unwrap_or(Err(EditError::Marker)) {
            Ok(()) => {
                let n = self.state.timeline.markers.len().saturating_sub(before);
                self.notes.set(Some(if n == 1 { String::from("marker-clips: 1 marker added") } else { format!("marker-clips: {n} markers added") }));
            }
            Err(EditError::Marker) if empty => self.notes.error = Some(String::from("marker-clips: no clip on the track")),
            Err(EditError::Marker) => self.notes.error = Some(String::from("marker-clips: every clip start is marked")),
            Err(e) => self.notes.error = Some(format!("marker-clips: {e}")),
        }
        Some(true)
    }
}
// ---- STRIALINKNOTE (LEDGER SR9394): the link words' selection note (named tail block) ----
// `link`, `unlink`, `alone` and `select-linked` run through timeline_core's ONE verb dispatch; a success is the face note
// `<word>: <n> clip(s) selected, <g> linked` (`1 clip` / `<n> clips`), g the selected clips in a link group
// (`EditorState::linked_count`; an `unlink` that unlinked g clips ends `, <g> unlinked`, g read before it, SR9884); a refusal reads `<word>: <EditError>` in `last_error`, byte-identical to `Face::verb`'s
// fall-through. Owed NLE-LINK-NOTE-KERNEL (the Player has no note line).

impl Face {
    /// STRIALINKNOTE: a link word through the one dispatch, the selection it leaves on the note; `None` for any other word.
    pub(super) fn link_note_word(&mut self, v: &str) -> Option<bool> {
        if !matches!(v, "link" | "unlink" | "alone" | "select-linked") {
            return None;
        }
        let before = if v == "unlink" { self.state.linked_count() } else { 0 }; // STRIALINKNOTECOUNTUNLINK (SR9884): the clips `unlink` will unlink, read before the dispatch
        match self.state.verb(v).unwrap_or(Err(EditError::NoClip)) {
            Ok(()) => {
                self.notes.error = None;
                self.notes.set(Some(timeline_core::face::notes::link_note(&self.state, v, before))); // STRIAFACENOTES (SR1321): timeline_core::face's text
            }
            Err(e) => self.notes.error = Some(timeline_core::editor::refusal_note(v, &e)),
        }
        Some(true)
    }
}
// ---- STRIAMARKERMOVETC (LEDGER SR9401): marker-move's malformed-argument refusal names both forms (named tail block) ----
// `marker-move` takes a tick or `HH:MM:SS:FF` (timeline_core `editor::marker_move_tick`, through `edl::parse_tc`); a
// malformed argument is refused on `last_error` naming both forms, and a timecode under a non-integral time base (no
// timecode there) is refused by name, the tick form kept.
// STRIATCENTRYMARKER (SR9915): a lone timecode argument now meets `edl::tc_entry` first (`tc_amount_verb`), so the face reaches the non-integer-fps branch only for a `:` argument of more than one word (`marker-move 00:00 x`).

impl Face {
}

// ---- STRIASCROLLFOLLOWMORE (LEDGER SR9404): the band follows a selected transition (named tail block) ----
// NLE-TRACK-HEIGHT-SCROLL-FOLLOW-TRANSITION. SR9382's `Face::follow_primary` (above, generalised in place) follows ONE
// optional row: the primary clip's when it changed to Some, else a newly selected transition's. A transition on a row out
// of view is selected by a pointer past the canvas bottom (what stria-view's `transition:T:I` token sends). Tests only here.

#[cfg(test)]
mod striascrollfollowmore_tests {
    use super::*;

    fn word(f: &mut Face, w: &str) -> bool {
        f.on(&SMessage::Input { target: SURFACE.into(), text: w.into() })
    }

    /// `synth_fixture` with track 1 made Video and a 4-tick dissolve on its cut at 10.
    fn face(size: (u32, u32)) -> Face {
        let (mut tl, src) = synth_fixture();
        tl.tracks[1].kind = Kind::Video;
        let tl = tl.add_transition(1, 10, TransitionKind::Dissolve, 4).unwrap();
        Face::new(EditorState::new(tl), src, size, PixelOrder::Rgba, false)
    }

    /// A click at row `row`'s transition `i` widget centre (the witness token's point).
    fn click_transition(f: &mut Face, row: usize, i: usize) -> bool {
        let x = f.state.timeline.tracks[row].transitions[i];
        let (x0, y0, x1, y1) = f.layout().transition_rect(row, &x);
        f.on(&SMessage::BrowserClick((x0 + x1) as f64 / 2.0, (y0 + y1) as f64 / 2.0, 0))
    }

    /// 320x100 at the taller row shows one row: a transition selected on row 1 (out of view) brings row 1 in; view state
    /// only (no undo step, not dirty).
    #[test]
    fn striascrollfollowmore_transition_brings_row_in() {
        let mut f = face((320, 138)); // STRIASCROLLFOLLOWHIT (SR9429): row 1 shown in part, its widget on the canvas
        assert!(word(&mut f, "rows+"));
        assert!(f.layout().row0_max() >= 1);
        assert_eq!(f.row0(), 0);
        assert!(click_transition(&mut f, 1, 0));
        assert_eq!((f.state.transition, f.state.selection, f.row0()), (Some((1, 0)), None, 1));
        assert_eq!((f.state.undo_depth(), f.dirty()), (0, false));
        println!("striascrollfollowmore: transition (1, 0) selected at row0 0 -> row0 1");
    }

    /// With the transition unchanged nothing follows: `rows-up` scrolls away and `]` (same tuple) does not snap back.
    #[test]
    fn striascrollfollowmore_unchanged_transition_holds() {
        let mut f = face((320, 138)); // STRIASCROLLFOLLOWHIT (SR9429): row 1 shown in part, its widget on the canvas
        assert!(word(&mut f, "rows+"));
        assert!(click_transition(&mut f, 1, 0));
        assert_eq!(f.row0(), 1);
        assert!(word(&mut f, "rows-up"));
        assert_eq!(f.row0(), 0);
        assert!(word(&mut f, "]"));
        assert_eq!((f.state.transition, f.state.undo_depth(), f.row0()), (Some((1, 0)), 1, 0));
    }

    /// With every row fitting the click selects the transition, the first row stays 0 and the paint equals a face given
    /// the selection by hand.
    #[test]
    fn striascrollfollowmore_fitting_rows_are_identity() {
        let mut f = face((320, 160));
        let mut hand = face((320, 160));
        assert_eq!(f.layout().row0_max(), 0);
        assert!(click_transition(&mut f, 1, 0));
        hand.state.select_transition(1, 0).unwrap();
        assert_eq!((f.state.transition, f.row0()), (Some((1, 0)), 0));
        assert_eq!(f.paint(), hand.paint());
    }
}

// ---- STRIAPLAYAROUNDASYM (LEDGER SR9414): play-around <pre> <post> (named tail block) ----
// `play-around <pre> <post>` plays <pre> seconds before the playhead and <post> after it (each 0 to AROUND_MAX_SECS, plain
// integers, not both 0) on the parent's ONE bound and ONE start: the parent `around_len` returns the pair and `around_word`
// reads both; the one-number form and the bare word are unchanged; the note is the parent note. Anything else refuses as
// `play-around: <arg> is not 1 to 30 seconds, or a pre-roll and post-roll of 0 to 30 (not both 0)` and starts nothing. The
// witness spells it `play-around:<pre> <post>` (a space inside the arg). Owed: NLE-PLAY-AROUND-ASYM-TOKEN.

// ---- STRIASCROLLFOLLOWAT (LEDGER SR9415): show a track row on request (named tail block) ----
// NLE-TRACK-HEIGHT-SCROLL-FOLLOW-AT. [`Face::show_row`] is the face's one band move: `Face.row0` becomes the nearest first
// row that shows `row` wholly (timeline_core view's `Layout::row0_showing`, the one fit rule). It does nothing for a row
// past the last, when the rows fit, or when the row is already shown, so a caller on a fitting face sees no change. The
// parent's `follow_primary` calls it; the stria-view witness's `at:<tick>:<track>` asks it before its click. View state
// only: no undo step, not dirty, no message.

impl Face {
    /// STRIASCROLLFOLLOWAT: bring track row `row` wholly into the tracks band (true: the band moved).
    pub fn show_row(&mut self, row: usize) -> bool {
        let l = self.layout();
        if row >= l.rows {
            return false;
        }
        let r = l.row0_showing(row);
        if r == l.row0 {
            return false;
        }
        self.core.row0 = r;
        true
    }
}

#[cfg(test)]
mod striascrollfollowat_tests {
    use super::*;

    fn word(f: &mut Face, w: &str) -> bool {
        f.on(&SMessage::Input { target: SURFACE.into(), text: w.into() })
    }

    /// 320x100 at 64 px shows one row: scrolled to row 1, `show_row(1)` holds, `show_row(0)` moves the band to 0, and a
    /// row past the last moves nothing; no undo step, not dirty.
    #[test]
    fn striascrollfollowat_show_row_moves_and_holds() {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 100), PixelOrder::Rgba, false);
        assert!(word(&mut f, "rows+"));
        assert!(word(&mut f, "rows-down"));
        assert_eq!(f.row0(), 1);
        assert!(!f.show_row(1));
        assert_eq!(f.row0(), 1);
        assert!(f.show_row(0));
        assert_eq!(f.row0(), 0);
        assert!(!f.show_row(9));
        assert_eq!(f.row0(), 0);
        assert_eq!((f.state.undo_depth(), f.dirty(), f.notes.error.take()), (0, false, None));
        println!("striascrollfollowat: row0 1 -> show_row(0) -> 0; show_row(9) refused");
    }

    /// With the rows fitting (the default face) `show_row` moves nothing and the paint equals an untouched face's.
    #[test]
    fn striascrollfollowat_show_row_fitting_is_noop() {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 240), PixelOrder::Rgba, false);
        let (tl2, src2) = synth_fixture();
        let mut hand = Face::new(EditorState::new(tl2), src2, (320, 240), PixelOrder::Rgba, false);
        assert!(!f.show_row(0));
        assert!(!f.show_row(1));
        assert_eq!(f.row0(), 0);
        assert_eq!(f.paint(), hand.paint());
    }
}
// ---- STRIACHANGEDDETAIL (LEDGER SR9402): the changed note names the tracks or the field (named tail block) ----
// `changed_what` words the parent `changed` note's middle: the tracks `Timeline::differing_tracks` lists, each labelled
// by kind and `Timeline::track_number` on the side that has it (at most 4, then `, ..`), `V1 differs` / `V1, A1 differ`,
// then every field `Timeline::off_track_differences` names (STRIACHANGEDALL SR9432: `V1, A1 and the marks differ`,
// `the sources and the marks differ`); with nothing named, the parent's `no track differs`.


/// STRIACHANGEDDETAIL: what differs between the current and the saved timeline, as the `changed` note words it.
fn changed_what(now: &Timeline, saved: &Timeline) -> String {
    let ix = now.differing_tracks(saved);
    let fields = now.off_track_differences(saved);
    let mut parts: Vec<String> = Vec::new();
    if !ix.is_empty() {
        let mut labels: Vec<String> = ix.iter().take(4).map(|&i| changed_label(if i < now.tracks.len() { now } else { saved }, i)).collect();
        if ix.len() > 4 {
            labels.push("..".to_string());
        }
        parts.push(labels.join(", "));
    }
    parts.extend(fields.iter().map(|w| format!("the {w}")));
    let one = (ix.len() == 1 && fields.is_empty()) || (ix.is_empty() && fields == ["time base"]);
    let what = match parts.split_last() {
        None => return "no track differs".to_string(),
        Some((last, [])) => last.clone(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
    };
    format!("{what} {}", if one { "differs" } else { "differ" })
}

// ---- STRIAGAPSNOTE (LEDGER SR9416): the gaps note (named tail block) ----
// `gaps` (VERBS, the transport's `Gaps ?` button) counts without changing anything: the note
// `gaps: <n> gap(s) on <V<n>|A<n>>, <t> tick(s)` (or `gaps: none on <label>`) for the gap words' track (timeline_core
// `EditorState::gap_words_track`, SR9289's rule) read off the ONE scan `Timeline::track_gaps`, then `; <m> common, <u>
// tick(s)` when `Timeline::common_gaps` holds a span. A view word: no commit, no undo step, not dirty, the playhead and the
// marks untouched. No track: `gaps: <EditError::NoTrack>` in `last_error`, as the gap words refuse. Owed:
// NLE-GAPS-NOTE-KEY, NLE-GAPS-NOTE-TC, NLE-GAPS-NOTE-ALL.


impl Face {
}
// ---- STRIASELECTIONNOTE (LEDGER SR9421): the selection word's note (named tail block) ----
// NLE-SELECTION-NOTE. `selection` is a view word: it writes the face note describing the set and changes nothing (no
// `commit`, no undo step, the document stays clean, playhead and marks untouched). Nothing selected: `selection: none`;
// one clip: `selection: 1 clip on <V1>, <a> .. <b>`; more: `selection: <n> clips on <k> track(s), <a> .. <b>`; either form
// gains `, <g> linked` when the parent's `EditorState::linked_count` is nonzero. The span is the first start .. the last
// end over the set. Owed NLE-SELECTION-NOTE-KERNEL (the Player has no note line).

impl Face {
}


// ---- STRIAMARKERSELECTION (LEDGER SR9418): the marker-selection word's note and refusals (named tail block) ----
// `marker-selection` (the Mark Selected button) is timeline_core's `EditorState::verb` word (ONE commit); the face words
// the result: a success is the face `note` (`marker-selection: 1 marker added` / `marker-selection: <n> markers added`), a
// refusal is `last_error` (`marker-selection: nothing selected`, `marker-selection: every selected clip start is marked`,
// `marker-selection: <e>`).

impl Face {
    /// The `marker-selection` word through the one dispatch, with its note or refusal; `None` for any other word.
    pub(super) fn marker_selection_verb(&mut self, v: &str) -> Option<bool> {
        if !timeline_core::editor::marker_selection_word(v) {
            return None;
        }
        let before = self.state.timeline.markers.len();
        match self.state.verb(v).unwrap_or(Err(EditError::Marker)) {
            Ok(()) => {
                let n = self.state.timeline.markers.len().saturating_sub(before);
                self.notes.set(Some(if n == 1 { String::from("marker-selection: 1 marker added") } else { format!("marker-selection: {n} markers added") }));
            }
            Err(EditError::NoClip) => self.notes.error = Some(String::from("marker-selection: nothing selected")),
            Err(EditError::Marker) => self.notes.error = Some(String::from("marker-selection: every selected clip start is marked")),
            Err(e) => self.notes.error = Some(format!("marker-selection: {e}")),
        }
        Some(true)
    }
}
// ---- STRIAMOVEHOPNOTE (LEDGER SR9419): the move words' note (named tail block) ----
// NLE-MOVE-TRACKS-NOTE. `clips-up`, `clips-down` and `clips-to <label>` go through timeline_core's ONE verb dispatch (one
// commit; the editor rebuilds the set on the landing spots) and a success leaves the face note `<word>: 1 clip to <label>`
// / `<word>: <n> clips to <label>` when every selected clip landed on one track, else `<word>: <n> clips moved`. A refusal
// reads `<word as typed>: <EditError>` in `last_error`, byte-identical to `Face::verb`'s own refusal line.

impl Face {
    /// STRIAMOVEHOPNOTE: a move word through the one dispatch, its result on the note; `None` for any other word.
    pub(super) fn move_note_word(&mut self, v: &str) -> Option<bool> {
        let word = v.split_ascii_whitespace().next()?;
        if !matches!(word, "clips-up" | "clips-down" | "clips-to") {
            return None;
        }
        match self.state.verb(v) {
            None => return Some(false),
            Some(Ok(())) => {
                self.notes.error = None;
                self.notes.set(Some(move_note(word, &self.state.timeline, &self.state.set)));
            }
            Some(Err(e)) => self.notes.error = Some(timeline_core::editor::refusal_note(v, &e)),
        }
        Some(true)
    }
}


// ---- STRIAPLAYAROUNDFRAC (LEDGER SR9426): play-around in tenths of a second (named tail block) ----
// `play-around 0.5` / `play-around 1.5 0`: the parent `around_len` reads `<digits>` or `<digits>.<one digit>` as tenths
// (integer math, no float; 0.1 to 30 for one number, 0 to 30 each for the pair, not both 0) and `around_word`'s scale line
// converts tenths to ticks here: the nearest tick, a half tick rounding up (`(tenths * fps + 5) / 10`). A length that comes
// to no tick on both sides refuses as `play-around: <arg> rounds to no frame either side at <fps> fps` and starts nothing.
// Owed: NLE-PLAY-AROUND-FRAC-HUNDREDTHS, NLE-PLAY-AROUND-FRAC-NTSC.

/// STRIAPLAYAROUNDFRAC (SR9426): tenths of a second to ticks at `fps`, to the nearest tick with a half up. STRIAPLAYAROUNDFRAMES (SR9445): frames pass through (a frame is a tick).
pub(super) fn around_ticks((n, frames): (i64, bool), fps: u32) -> i64 {
    if frames { n } else { (n * fps as i64 + 5) / 10 }
}

/// STRIAPLAYAROUNDFRAC (SR9426): the refusal for a length under one frame on both sides.
pub(super) fn around_short(v: &str, fps: u32) -> String {
    let arg = v.split_whitespace().skip(1).collect::<Vec<_>>().join(" ");
    format!("play-around: {arg} rounds to no frame either side at {fps} fps")
}
// ---- STRIAFILLGAPSALL (LEDGER SR9420): `fill-gaps` and its note (named tail block) ----
// `fill-gaps` calls `EditorState::fill_gaps` directly (its one commit, one undo step) because the note's counts do not
// come back through `verb`'s `Result<(), EditError>`; the core's `verb` arm stays for every other caller. A success is
// the face note `fill-gaps: 1 gap filled` / `<n> gaps filled`, with `, <k> skipped` when any; a refusal is the message
// row's `fill-gaps: <e>` (`NoGap`, `NoClip`, or the first skipped clip's refusal when every gap was skipped).
impl Face {
    /// STRIAFILLGAPSALL: the `fill-gaps` word, its counts on the note; `None` for any other word.
    pub(super) fn fill_gaps_word(&mut self, v: &str) -> Option<bool> {
        let Some((w, edge, partial)) = timeline_core::editor::fill_gaps_args(v) else { // STRIAFILLGAPSPARTIAL (SR9470): the word and `partial` (timeline_core editor.rs tail); STRIAFILLGAPSBEFORE (SR9446): the in-edge twin rides this fn
            return timeline_core::editor::fill_gaps_bad_arg(v).map(|e| { self.notes.error = Some(e); true }); // STRIAFILLGAPSPARTIAL (SR9470): another argument is refused by name, nothing changed
        }; if !w.starts_with("fill-gaps") { return None; } // STRIAFILLGAPPARTIAL (SR9498): `fill-gap[-before] [partial]` rides THE verb dispatch (`state.verb`); STRIAFILLGAPSPARTIAL (SR9470): the let-else
        match self.state.fill_gaps_with(edge, partial) { // STRIAFILLGAPSPARTIAL (SR9470): the walk with its mode
            Ok((filled, parts, skipped)) => { // STRIAFILLGAPSPARTIAL (SR9470): part fills counted apart
                self.notes.error = None;
                self.notes.set(Some(timeline_core::editor::fill_gaps_note_parts(w, filled, parts, skipped))); // STRIAFILLGAPSPARTIAL (SR9470): `, <k> part(s) filled`
            }
            Err(e) => self.notes.error = Some(timeline_core::editor::refusal_note(v, &e)), // NOSEL-VERBS-ALL NV2 (SR1390): the one refusal text (was format!)
        }
        Some(true)
    }
}
// ---- STRIACLIPINFO (LEDGER SR9422): the clip-info word's note on the primary selected clip (named tail block) ----
// `clip-info` is a view word: it reads the primary selected clip through timeline_core's pub reads and leaves the face note
// `clip-info: <reel> on <V1|A1> at <start>, <length>, source <in> .. <out>` (`, linked` when its group is nonzero); times
// are timecode when the time base is 1/fps, bare ticks (a length in `1 tick` / `<n> ticks`) when not. Nothing selected
// refuses on `last_error`. No commit: undo, dirty, playhead, selection and marks untouched. Owed NLE-CLIP-INFO-KEY,
// NLE-CLIP-INFO-KERNEL.

impl Face {
}




// ---- STRIASCROLLFOLLOWHIT (LEDGER SR9429): a widget off the canvas is not picked (named tail block) ----
// NLE-TRACK-HEIGHT-SCROLL-FOLLOW-TRANSITION-HIT. timeline_core's `Layout::transition_at` now reads the clip hit's own
// on-canvas test, so a click past the band bottom no longer picks a hidden row's widget. Tests only here.

#[cfg(test)]
mod striascrollfollowhit_tests {
    use super::*;

    fn word(f: &mut Face, w: &str) -> bool {
        f.on(&SMessage::Input { target: SURFACE.into(), text: w.into() })
    }

    /// 320x100 at the taller row: a click at row 1's widget centre (past the canvas) picks nothing and moves no row.
    #[test]
    fn striascrollfollowhit_hidden_row_click_misses() {
        let (mut tl, src) = synth_fixture();
        tl.tracks[1].kind = Kind::Video;
        let tl = tl.add_transition(1, 10, TransitionKind::Dissolve, 4).unwrap();
        let mut f = Face::new(EditorState::new(tl), src, (320, 100), PixelOrder::Rgba, false);
        assert!(word(&mut f, "rows+"));
        let x = f.state.timeline.tracks[1].transitions[0];
        let (x0, y0, x1, y1) = f.layout().transition_rect(1, &x);
        let (cx, cy) = ((x0 + x1) as f64 / 2.0, (y0 + y1) as f64 / 2.0);
        assert!(cy >= 100.0);
        f.on(&SMessage::BrowserClick(cx, cy, 0));
        assert_eq!((f.state.transition, f.row0()), (None, 0));
        assert_eq!((f.state.undo_depth(), f.dirty()), (0, false));
        println!("striascrollfollowhit: a click past the band at row 1's widget picks nothing");
    }
}

// ---- STRIATRACKINFO (LEDGER SR9423): the track-info view word's track note (named tail block) ----
// `track-info` describes the primary selection's track (nothing selected: the row under the pointer, else the highest video track; the Track ? button's `track-info button`: no hover) on
// the face note (SR9394's slot): `track-info: <label>, <n> clip(s), <first start> .. <last end>[, <k> transition(s)]`, or
// `track-info: <label>, empty` for a track without clips; no track refuses `track-info: no such track` in `last_error`.
// A view word: read-only calls only, no undo step, the timeline, playhead, selection and marks untouched. Owed
// NLE-TRACK-INFO-KEY, NLE-TRACK-INFO-KERNEL, NLE-TRACK-INFO-XFADES (an audio track's crossfade count).

impl Face {
}




// ---- STRIAMARKSINFO (LEDGER SR9425): the export marks described on the note (named tail block) ----
// `marks-info` (VERBS, the `Marks ?` button) is a view word of the face: it never reaches `EditorState::verb`, commits
// nothing, pushes no undo step, leaves the document clean and the playhead, the selection and the marks untouched. The note
// names the marks by the parent's [`mark_text`] (timecode at `fps`, the bare tick when `None`).
impl Face {
}


// ---- STRIAMARKSINFOMORE (LEDGER SR9453): where the playhead stands against the marks (named tail block) ----
// The `marks-info` note ends with the playhead against the export marks, every distance by the parent's [`mark_text`] as a
// length. Both marks (out exclusive): `, playhead inside` / `, playhead <d> before the in mark` / `, playhead at the out mark`
// / `, playhead <d> after the out mark`; one mark: `, playhead <d> before it` / `, playhead on it` / `, playhead <d> after it`;
// no mark: nothing.


// ---- STRIAGAPSNOTEALL (LEDGER SR9437): gaps all and the lengths as timecode (named tail block) ----
// `gaps all` (the parent `gaps_word` takes the argument through one folded call) counts every track that holds a gap in
// one note, `gaps: V1 2 gaps, A1 1 gap; 1 common, <length>`, each count through the ONE scan `Timeline::track_gaps` (one
// call per track), the common part from `Timeline::common_gaps` when a span exists; tracks with no gap are left out; no
// gap anywhere (or no track): `gaps: none`. It does not consult the gap words' track. Any other argument is refused
// `gaps: '<arg>' is not all` in `last_error`. Both notes write their lengths through `gaps_len`: a timecode when the time
// base is `1/fps`, else `<n> tick(s)`. A view word: no commit, no undo step, not dirty. NLE-GAPS-NOTE-ALL-LEN: built by SR9454.


impl Face {
}
// ---- STRIAUNDOINFO (LEDGER SR9434): undo-info names both depths and where the save sits (named tail block) ----
// NLE-UNDO-INFO. A view word: the note reads `undo-info: <n> step(s) back, <m> forward`, then `, saved` when the document
// is clean, else where the saved timeline (`clean`) sits through the parent chain's ONE stack search (`undo_holds` first,
// then `redo_holds`): `, the save is <k> step(s) back` / `forward`, else `, the save is not in the history`. Nothing
// walks, nothing commits: no undo step, the playhead, the selection and the marks untouched.

impl Face {
}
// ---- STRIATRANSITIONINFO (LEDGER SR9439): the selected transition's note (named tail block) ----
// `transition-info` is a VIEW word: it writes the face note (SR955's slot) and nothing else, no undo step, not dirty, the
// playhead, the selection and the marks untouched. Selected: `transition-info: <kind> on <label> at <time>, <length>,
// <ease>` (kind `edl::kind_code`, ease `Ease::name`, the words the `kind` / `ease` parsers and the EDL spell); none
// selected: `transition-info: none selected, <n> transition(s)` (video tracks' transitions), or `transition-info: no
// transition`. Owed NLE-TRANSITION-INFO-KERNEL (the Player has no note line), NLE-TRANSITION-INFO-KEY (no key or chord).

impl Face {
}



// ---- STRIAMARKERINFO (LEDGER SR9440): the marker-info view word's note (named tail block) ----
// `marker-info` (the Marker ? button) is a face view word: no `EditorState::verb` call, no commit (no undo step, not
// dirty), the playhead, the selection and the marks untouched. It notes the marker under the playhead, else the nearest
// one, found by a binary search of SR894's ONE marker list `EditorState::jump_targets(Jump::Marker)` (ascending, the same
// order as `Timeline.markers`); a tie takes the earlier; markers past the end count. The note:
// `marker-info: <name> at <tc>, <k> of <n>[, <d> before|after the playhead]`, tc and d through `marker_tc` (THE
// `editor::jump_tc` rule; the tick form says `<d> tick(s)`), or `marker-info: no marker`.

impl Face {
}
// ---- STRIAPLAYHEADINFO (LEDGER SR9438): the playhead-info note (named tail block) ----
// NLE-PLAYHEAD-INFO. `playhead-info` (VERBS, the `Playhead ?` button) words what lies under the playhead on the face note:
// `playhead-info: <time>, <n> clip(s): <reel> on <label>, ..` (at most three, then `..`), each clip found through
// timeline_core's ONE clip-at-tick lookup `Timeline::clip_at`, one call per track through `Timeline::clips_at` (SR9481: video
// tracks from the top down, then audio from A1); `playhead-info: <time>, no clip` between clips; `, at the end` at the end of a
// timeline that holds clips; `, empty timeline` with no clip at all. A view word: no undo step, the document not
// dirtied, the playhead, the selection and the marks untouched.

impl Face {
}



// ---- STRIASOURCESINFO (LEDGER SR9441): `sources-info`, the source bin's count, unused count and length (named tail block) ----
// A view word (no undo step, not dirty, the playhead, the selection and the marks untouched): the face note
// `sources-info: <n> source(s), <u> unused, <len>` (`, <u> unused` left out when zero; the unused count is timeline_core's
// ONE scan `Timeline::unused_sources`, the length the sum of the sources' `duration`), or `sources-info: no source`; any
// `sources-info <x>` is the usage line.
impl Face {
}
// ---- STRIAMOVENOTEDRAG (LEDGER SR9443): a move drag's note (named tail block) ----
// NLE-MOVE-TRACKS-NOTE-DRAG. `Face::release` hands a committed drag here (a refusal never arrives: its `drag: <EditError>`
// line is unchanged). A move drag released on another row (one clip through `move_selected`, a set through
// `move_set_rows`; both rebuild the selection on the landing spots) leaves STRIAMOVEHOPNOTE's note under the word `move`:
// `move: 1 clip to V2` / `move: <n> clips to V2` / `move: <n> clips moved`, and clears a stale `last_error`. A drag that
// stays on its rows, a trim, slip, slide or marquee leaves no note.

// ---- STRIAPLAYAROUNDFRAMES (LEDGER SR9445): play-around in frames (named tail block) ----
// `play-around 12f` / `play-around 5f 1.5` / `play-around 0f 8f`: the parent `around_len`'s one closure reads `<digits>f` as
// frames and returns which unit it read (true: frames); the parent `around_ticks` passes frames through as ticks (a timeline
// built by `Timeline::new(fps)` has a 1/fps timebase: one tick is one frame). The limit is the same 30 seconds through the
// frame rate (1f to 750f at 25 fps; 0f to 750f each in the pair, not both 0). The refusal widens once to
// `play-around: <arg> is not 0.1 to 30 seconds (tenths at most) or 1f to <30*fps>f at <fps> fps, or a pre-roll and post-roll
// of 0 to 30 (not both 0)`. Owed: NLE-PLAY-AROUND-FRAC-HUNDREDTHS (hundredths / a timecode length), NLE-PLAY-AROUND-FRAC-NTSC.

// ---- STRIACLIPINFOHOVER (LEDGER SR9448): with nothing selected clip-info notes the clip under the pointer (named tail block) ----
// With nothing selected, `clip-info` names the clip under THE pointer (`Face::hovered_clip`: THE `Layout::hit` through
// `Face::layout` at the last reported position, nothing during a live drag) under the head `clip-info (hover)`, through the
// parent's one note fn `clip_info_note`; no clip under it: the parent's refusal stands. No dwell (an explicit word). Owed
// NLE-CLIP-INFO-HOVER-LEAVE built by SR9909 (`Face::pointer_leave`); owed NLE-CLIP-INFO-HOVER-LEAVE-BUS (a window leave has no bandy message).

// ---- STRIAKEYFOR (LEDGER SR9450): the key-for word names a word's keys (named tail block) ----
// `key-for <word>` (the Key ? button sends the bare word) is a view word: it touches no state, so no undo step and the
// document is not dirty. It reads the ONE key table by `help_rows`'s own rule (table order, per action, each key through
// `key_label`: " " reads `Space`, an AppKit private-use key is not shown): a success is the face `note` (`key-for
// marker-clips: Ctrl+Alt+Shift+I`, keys joined ", "; `key-for export: no key` for a word or action with no key), a
// refusal `last_error` (`key-for: name a word (key-for <word>)`, `key-for: '<arg>' is not a word`).
// Owed: NLE-KEY-FOR-KERNEL (the kernel Player names EDIT_KEYS for a word), NLE-KEY-FOR-HELP BUILT by SR9889 (STRIAKEYFORHELP tail block).

/// The built-in key table [`KEYS`]: the delegates [`keys_for`] / [`action_of`], `key_actions` and key-for's is-a-word test
/// read it; `key-for`, `key-of` and `words` read the face's own ([`Face::keys`], STRIAKEYFORHELP SR9889).
pub(super) fn key_table() -> &'static [(&'static str, &'static str)] {
    KEYS
}

/// The keys bound to the action `act`, in table order, each as the help shows it ([`key_label`]; an unshown key is left
/// out). Empty when no key names the action.
pub fn keys_for(act: &str) -> Vec<&'static str> {
    keys_for_in(key_table(), act) // STRIAKEYFORHELP (SR9889): the one filter, over the built-in table
}

impl Face {
}
// ---- STRIAVIEWINFO (LEDGER SR9449): the shown span and rows note (named tail block) ----
// NLE-VIEW-INFO. `view-info` (VERBS, the `View ?` button before help) reads the face's one layout ([`Face::layout`]) once
// and leaves the note `view-info: <first> .. <last>, rows <a> to <b> of <n>`: the times are timeline_core view's ONE
// x-to-tick map `Layout::tick_at` at the band's left edge and its last pixel column, the rows are `Layout::row0` and the
// fit read off `Layout::row0_max` (the one fit formula, as `row0_showing` reads it). One shown row reads `row <a> of <n>`;
// every row fitting reads `, all rows` (`, the one row` for one track, `, no rows` for none). View state only: no
// `EditorState::verb`, no commit, not dirty; the playhead, the selection, the marks, the zoom and the scroll untouched.

impl Face {
}


#[cfg(test)]
mod striaviewinfo_tests {
    use super::*;

    /// The default 320x160 face shows ticks 0..39 (zoom 8) with both rows fitting; the word is view only: no undo step,
    /// not dirty, no error, the playhead, selection, zoom and first row unchanged, the paint byte-identical.
    #[test]
    fn striaviewinfo_note_is_view_only() {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let before = f.paint();
        assert!(f.verb("view-info"));
        assert_eq!(f.notes.note.as_deref(), Some("view-info: 00:00:00:00 .. 00:00:01:14, all rows, 100% of the timeline, playhead in view"));
        assert_eq!((f.state.undo_depth(), f.dirty(), f.notes.error.take()), (0, false, None));
        assert_eq!((f.state.playhead, f.state.selection, f.state.zoom, f.row0()), (0, None, timeline_core::editor::ZOOM_DEFAULT, 0));
        assert_eq!(f.paint(), before, "the paint is unchanged");
        println!("striaviewinfo: {:?}", f.notes.note);
    }

    /// 320x100 at 64 px shows one of two rows: `row 1 of 2`, then `row 2 of 2` after `rows-down`; at zoom 16 with the
    /// playhead at 25 the page is ticks 20..39.
    #[test]
    fn striaviewinfo_rows_and_page() {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 100), PixelOrder::Rgba, false);
        assert!(f.verb("rows+"));
        assert!(f.verb("view-info"));
        assert_eq!(f.notes.note.as_deref(), Some("view-info: 00:00:00:00 .. 00:00:01:14, row 1 of 2, 100% of the timeline, playhead in view"));
        assert!(f.verb("rows-down"));
        assert!(f.verb("view-info"));
        assert_eq!(f.notes.note.as_deref(), Some("view-info: 00:00:00:00 .. 00:00:01:14, row 2 of 2, 100% of the timeline, playhead in view"));
        assert!(f.verb("zoom+"));
        f.state.seek(25);
        assert!(f.verb("view-info"));
        assert_eq!(f.notes.note.as_deref(), Some("view-info: 00:00:00:20 .. 00:00:01:14, row 2 of 2, 42% of the timeline, playhead in view"));
        assert_eq!((f.state.playhead, f.row0(), f.notes.error.take()), (25, 1, None));
        println!("striaviewinfo: {:?}", f.notes.note);
    }

    /// `view-info` is a VERBS word before `help`, and `help` stays last.
    #[test]
    fn striaviewinfo_verb_before_help() {
        let pos = |w: &str| VERBS.iter().position(|v| *v == w);
        assert!(pos("view-info").is_some_and(|i| Some(i) < pos("help")));
        assert_eq!(VERBS.last(), Some(&"help"));
    }
}
// ---- STRIATRACKINFOMORE (LEDGER SR9452): the track note's crossfades, gaps and selected (named tail block) ----
// The `track-info` note's tail after the transitions, in order: `, <k> crossfade(s)` (an audio track's explicit
// `Timeline::audio_xfades` records, each naming its track by index; the paired crossfades a video transition implies are
// counted too by SR9474's `track_info_paired`, `, <p> paired` after), `, <g> gap(s)` (a later clip starting after the previous clip ends; the span before
// the first clip is no gap here), `, <s> selected` (the selected set's members on the track, the primary included); each
// part left out at zero. Read-only. NLE-TRACK-INFO-PAIRED (the implied crossfades) BUILT by SR9474.


// ---- STRIADOCINFO (LEDGER SR9455): doc-info names the document and its saved state (named tail block) ----
// NLE-DOC-INFO. A view word: the note reads `doc-info: <name>, <state>`, the name the document path's last component
// (`untitled` without a path). The state: `never saved` without a path; `saved` when the face is clean; else where the
// saved timeline (`clean`) sits through the parent chain's ONE stack search: `<k> step(s) since the save` (`undo_holds`),
// `<k> step(s) before the save` (`redo_holds`), else `changed`. Nothing walks, nothing commits: no undo step, the
// playhead, the selection and the marks untouched.

impl Face {
}
