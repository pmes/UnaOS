// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Stria — face (a part of `nle_face`). STRIA-FACE-FILE-CAP (LEDGER SR1549): nle_face.rs lines 16075-17122,
//! the blocks STRIAGAPSNOTELEN to STRIASELECTKIND, moved whole.

use super::*;

// ---- STRIAGAPSNOTELEN (LEDGER SR9454): gaps all lengths and gaps longest (named tail block) ----
// `gaps all` writes each track's summed gap length after its count, `gaps: V1 2 gaps <length>, A1 1 gap <length>; 1
// common, <length>`, summed off the spans of the parent's one `track_gaps` call per track. `gaps longest` (taken by the
// parent `gaps_arg_word`) notes the longest gap on the gap words' track, `gaps: longest on V1 is <length> at <time>`
// (the gap's start; a tie takes the earlier; no gap: `gaps: none on V1`; no track: `gaps: <EditError>` as the bare word
// refuses). Lengths through `gaps_len`, points in time through `gaps_at` (the rule `gap_word` uses too). A view word: no
// commit, no undo step, not dirty, the playhead untouched.



impl Face {
}
// ---- STRIAMARKERMARKS (LEDGER SR9458): the marker-at-marks word's note and refusals (named tail block) ----
// `marker-at-marks` (the Mark In/Out button) is timeline_core's `EditorState::verb` word (ONE commit); the face words the
// result: a success is the face `note` (`marker-at-marks: 1 marker added` / `marker-at-marks: <n> markers added`), a
// refusal is `last_error` (`marker-at-marks: no in or out mark is set`, `marker-at-marks: every set mark already has a
// marker`, `marker-at-marks: <e>`).

impl Face {
    /// The `marker-at-marks` word through the one dispatch, with its note or refusal; `None` for any other word.
    pub(super) fn marker_at_marks_verb(&mut self, v: &str) -> Option<bool> {
        if !timeline_core::editor::marker_at_marks_word(v) {
            return None;
        }
        let before = self.state.timeline.markers.len();
        match self.state.verb(v).unwrap_or(Err(EditError::Marker)) {
            Ok(()) => {
                let n = self.state.timeline.markers.len().saturating_sub(before);
                self.notes.set(Some(if n == 1 { String::from("marker-at-marks: 1 marker added") } else { format!("marker-at-marks: {n} markers added") }));
            }
            Err(EditError::Marks) => self.notes.error = Some(String::from("marker-at-marks: no in or out mark is set")),
            Err(EditError::Marker) => self.notes.error = Some(String::from("marker-at-marks: every set mark already has a marker")),
            Err(e) => self.notes.error = Some(format!("marker-at-marks: {e}")),
        }
        Some(true)
    }
}

// ---- STRIATRANSITIONINFOMORE (LEDGER SR9460): from / to black and the joined clips (named tail block) ----
// The `transition-info` note says a fade from / to black after the kind (`D from black on V1 ..`, `D to black on V1 ..`;
// the model's two flags) and, for a plain transition, names the clips it joins after the ease (`, <outgoing reel> to
// <incoming reel>`), found by THE lookup `Track::transition_clips`.


// ---- STRIAMARKERCLEARMARKS (LEDGER SR9457): the marker-clear-marks word's note and refusals (named tail block) ----
// `marker-clear-marks` (the Clear Markers In Marks button) is timeline_core's `EditorState::verb` word (ONE commit); the
// face words the result: a success is the face `note` (`marker-clear-marks: 1 marker removed` / `marker-clear-marks: <n>
// markers removed`), a refusal is `last_error` (`marker-clear-marks: no in or out mark is set`, `marker-clear-marks: no
// marker between the marks`, `marker-clear-marks: <e>`).

impl Face {
    /// The `marker-clear-marks` word through the one dispatch, with its note or refusal; `None` for any other word.
    pub(super) fn marker_clear_marks_verb(&mut self, v: &str) -> Option<bool> {
        if !timeline_core::editor::marker_clear_marks_word(v) {
            return None;
        }
        let before = self.state.timeline.markers.len();
        match self.state.verb(v).unwrap_or(Err(EditError::Marker)) {
            Ok(()) => {
                let n = before.saturating_sub(self.state.timeline.markers.len());
                self.notes.set(Some((if n == 1 { String::from("marker-clear-marks: 1 marker removed") } else { format!("marker-clear-marks: {n} markers removed") }) + &straddle_note(self.state.marker_straddles()))); // STRIAMARKERMARKSRANGES (SR9495): the straddlers kept (file tail)
            }
            Err(e @ EditError::NoMarks(_)) => self.notes.error = Some(format!("marker-clear-marks: {e}")), // SR10230: the refusal names the missing mark
            Err(EditError::Marker) => self.notes.error = Some(String::from("marker-clear-marks: no marker between the marks") + &straddle_refusal(self.state.marker_straddles())), // STRIAMARKERMARKSRANGES (SR9495): the straddlers named (file tail)
            Err(e) => self.notes.error = Some(format!("marker-clear-marks: {e}")),
        }
        Some(true)
    }
}

// ---- STRIASELECTMARKERCLIPS (LEDGER SR9463): the select-at-markers view word's note and refusals (named tail block) ----
// `select-at-markers` (the Select At Markers button) selects every clip starting on a marker through timeline_core's
// `EditorState::select_at_markers` (no commit: no undo step, not dirty). A success clears a stale error and notes
// `select-at-markers: 1 clip selected` / `select-at-markers: <n> clips selected`; a refusal is `last_error`, the selection
// kept: `select-at-markers: no marker` (marker-info's words), `select-at-markers: no clip starts on a marker`.

impl Face {
}

// ---- STRIASELECTHERE (LEDGER SR9461): the select-here note (named tail block) ----
// `select-here` runs through timeline_core's ONE verb dispatch (`EditorState::select_here`); a success is the face note
// `select-here: 1 clip selected` / `select-here: <n> clips selected` (n the whole set, link mates included); no clip under
// the playhead reads `select-here: no clip under the playhead` in `last_error`, the selection kept. A view word: no undo
// step, not dirty.

impl Face {
    /// STRIASELECTHERE: the `select-here` word, the selection it leaves on the note; `None` for any other word.
    pub(super) fn select_here_word(&mut self, v: &str) -> Option<bool> {
        if v != "select-here" {
            return None;
        }
        match self.state.verb(v).unwrap_or(Err(EditError::NoClip)) {
            Ok(()) => {
                self.notes.error = None;
                let n = self.state.set.len();
                self.notes.set(Some(format!("select-here: {n} clip{} selected", if n == 1 { "" } else { "s" })));
            }
            Err(EditError::NoClip) => self.notes.error = Some(String::from("select-here: no clip under the playhead")),
            Err(e) => self.notes.error = Some(timeline_core::editor::refusal_note(v, &e)), // NOSEL-VERBS-ALL NV2 (SR1390): the one refusal text (was format!)
        }
        Some(true)
    }
}

// ---- STRIAMARKERLIST (LEDGER SR9468): the marker-list view word's note; the one nearest-marker search (named tail block) ----
// `marker-list` (the Markers ? button) is a face view word like `marker-info`: no `EditorState::verb` call, no commit (no
// undo step, not dirty), the playhead, the selection and the marks untouched. It notes at most five markers around the
// marker under the playhead or the nearest one (`marker_near`, SR9440's search lifted here so both words read ONE search),
// that one in square brackets: `marker-list: [.. ]M1 <tc>, [M2 <tc>], M3 <tc>[ ..][; <n> markers]`, `.. ` when earlier
// markers are left out, ` ..` when later ones are, the count when more than five exist; `marker-list: no marker`. Times
// through `marker_tc` (THE `editor::jump_tc` rule).

impl Face {
}
// ---- STRIAPLAYAROUNDTC (LEDGER SR9465): play-around takes a timecode (named tail block) ----
// `play-around 00:00:01:12` / `play-around 00:00:00:05 2` / `play-around 0 00:00:00:08`: the parent `around_len`'s one
// closure reads an argument holding `:` through THE one timecode parser `timeline_core::edl::parse_tc` (made `pub`) into
// ticks, marked as frames so the parent `around_ticks` passes them through (a tick is a frame on `Timeline::new(fps)`); the
// limit is the same 30 seconds (00:00:00:01 to 00:00:30:00; 00:00:00:00 allowed in the pair, not both 0). A drop-frame,
// short or out-of-range timecode takes the widened refusal. A time base with no whole frame rate has no timecode: the word
// refuses by name and starts nothing. Owed: NLE-PLAY-AROUND-FRAC-HUNDREDTHS (hundredths), NLE-PLAY-AROUND-FRAC-NTSC.

/// STRIAPLAYAROUNDTC (SR9465): the refusal for a timecode argument when the time base is not an integer fps.
pub(super) fn around_no_tc(v: &str) -> String {
    let arg = v.split_whitespace().skip(1).collect::<Vec<_>>().join(" ");
    format!("play-around: {arg} is a timecode and the time base is not an integer fps")
}
// ---- STRIATRACKINFOHOVER (LEDGER SR9467): the track row under the pointer (named tail block) ----
// With nothing selected `track-info` describes the row under the pointer, head `track-info (hover)`: THE layout hit
// (`Layout::hit` through `Face::layout` at `Face::pointer`, the call `hovered_clip` makes) on a clip or an empty spot of a
// track. The ruler, off the band, no pointer or a live drag: no row, the parent's fallback. A selection wins.
// NLE-TRACK-INFO-HOVER-BUTTON built by SR9950 (`TRACK_INFO_BUTTON`: the Track ? button's form reads no pointer).

// ---- STRIATRACKINFOPAIRED (LEDGER SR9474): the paired crossfades in the track note (named tail block) ----
// An audio track's crossfade count is its explicit `Timeline::audio_xfades` records plus the crossfades a video transition
// implies on its cuts (`Timeline::audio_crossfade`, THE pairing rule, called per cut). A cut carrying both is ONE
// crossfade, the explicit one (`Timeline::crossfade_at` takes the record first; the record overrides the implied one).
// Read-only. NLE-TRACK-INFO-BLACK BUILT by SR9483 (`track_info_fades`: the fades from / to silence a BL transition implies).


// ---- STRIATRACKINFOBLACK (LEDGER SR9483): the BL fades in the track note (named tail block) ----
// An audio track's fades from / to silence a video transition from / to black implies, read through the model's OWN
// accessors the schedule reads: `Timeline::crossfade_at` at each clip's head (a fade, never a crossfade, when its partner
// is `Partner::Silence`: that only sits where no clip butts the head) and `Timeline::fade_to_silence` at each clip's tail.
// Printed `, <f> fade(s)` after the crossfade part, left out at zero. Read-only.


// ---- STRIAVIEWINFOMORE (LEDGER SR9472): the playhead and coverage clauses (named tail block) ----
// NLE-VIEW-INFO-PLAYHEAD. The `view-info` note (STRIAVIEWINFO above) gains, after its rows, how much of the timeline
// the shown span covers (`, <p>% of the timeline`: the shown ticks `first..=last` inside `0..end` over `end`, integer,
// 100 at most; left out when `Timeline::end` is 0) and, last, where the playhead stands against that span
// (`, playhead in view` / `, playhead <length> left of view` / `, playhead <length> right of view`). The edges are the
// parent's two `Layout::tick_at` ticks and the length goes through the parent's one time rule [`view_info_time`].


#[cfg(test)]
mod striaviewinfomore_tests {
    use super::*;

    /// A wheel zoom about x 319 keeps tick 39 there at zoom 16: the view is ticks 20..39 while the playhead stays at 0,
    /// 20 ticks left of it; 15 of the timeline's 35 ticks are shown. View only: no undo step, not dirty.
    #[test]
    fn striaviewinfomore_playhead_left() {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(f.zoom_at(1, 319.0));
        assert!(f.verb("view-info"));
        assert_eq!(f.notes.note.as_deref(), Some("view-info: 00:00:00:20 .. 00:00:01:14, all rows, 42% of the timeline, playhead 00:00:00:20 left of view"));
        assert_eq!((f.state.playhead, f.state.undo_depth(), f.dirty(), f.notes.error.take()), (0, 0, false, None));
        println!("striaviewinfomore: {:?}", f.notes.note);
    }

    /// The playhead at the end (35), then a wheel zoom about x 0: the view is ticks 0..19, the playhead 16 ticks right
    /// of it; 20 of 35 ticks are shown.
    #[test]
    fn striaviewinfomore_playhead_right() {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        f.state.seek(35);
        assert!(f.zoom_at(1, 0.0));
        assert!(f.verb("view-info"));
        assert_eq!(f.notes.note.as_deref(), Some("view-info: 00:00:00:00 .. 00:00:00:19, all rows, 57% of the timeline, playhead 00:00:00:16 right of view"));
        assert_eq!((f.state.playhead, f.state.undo_depth(), f.dirty()), (35, 0, false));
        println!("striaviewinfomore: {:?}", f.notes.note);
    }

    /// An empty timeline (every clip cleared) has no coverage clause; the playhead at 0 is in view.
    #[test]
    fn striaviewinfomore_empty_timeline() {
        let (mut tl, src) = synth_fixture();
        for t in &mut tl.tracks {
            t.clips.clear();
        }
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(f.verb("view-info"));
        let note = f.notes.note.clone().unwrap_or_default();
        assert!(note.starts_with("view-info: ") && note.ends_with(", playhead in view") && !note.contains("% of the timeline"), "{note}");
        println!("striaviewinfomore: {note:?}");
    }

    /// The clauses alone: a span wider than the timeline caps at 100 %; a span past the end shows 0 %.
    #[test]
    fn striaviewinfomore_more_unit() {
        let (tl, _src) = synth_fixture();
        assert_eq!(view_info_more(&tl, 0, 0, 79), ", 100% of the timeline, playhead in view");
        assert_eq!(view_info_more(&tl, 0, 40, 79), ", 0% of the timeline, playhead 00:00:01:15 left of view");
        assert_eq!(view_info_more(&tl, 35, 0, 19), ", 57% of the timeline, playhead 00:00:00:16 right of view");
    }
}

// ---- STRIAWORDS (LEDGER SR9471): the words word lists the VERBS words a text names (named tail block) ----
// `words <text>` (the Words ? button sends the bare word) is a view word: it touches no state, so no undo step and the
// document is not dirty. It walks the ONE word list ([`VERBS`], in its order) for the words containing the text (ASCII
// case-insensitive) and names each word's first key through the parent's ONE lookup [`keys_for_in`] over [`Face::keys`]: a success is the face
// `note` (`words zoom: zoom- (-), zoom+ (+)`, at most [`WORDS_SHOWN`] then `; <n> words`; a bare `words` notes the
// count), a refusal `last_error` (`words: nothing matches '<text>'`).
// Owed: NLE-WORDS-KERNEL (the kernel Player's words), NLE-WORDS-ARGS (KEYS-only actions and argument words).


impl Face {
}
// ---- STRIAMARKEREVERY (LEDGER SR9459): the marker-every word's note and refusals (named tail block) ----
// `marker-every <step>` (seconds `10`, frames `12f` or a timecode `00:00:02:12`: STRIAMARKEREVERYTC SR9489; the Mark /10s
// button sends `marker-every 10`) is timeline_core's `EditorState::verb` word (ONE commit through SR9418's `mark_starts`);
// the face words the result: the plan's refusals first, from `EditorState::marker_every_ticks` (no verb call):
// `<w>: <MARKER_EVERY_FORMS>` (all three forms), `<w>: the timeline has no whole-number frame rate, so a step does not map
// to frames`, `<w>: the timeline is empty and no range is marked`, `<w>: <k> markers in one go is more than 500`; then a
// success is the face `note` (`marker-every <step>: 1 marker added` / `marker-every <step>: <k> markers added`) and nothing
// to add is `<w>: every <n>-second tick is marked` (frames / timecode: `every 12f tick is marked`).

impl Face {
    /// The `marker-every` word through the one dispatch, with its note or refusal; `None` for any other word.
    pub(super) fn marker_every_verb(&mut self, v: &str) -> Option<bool> {
        use timeline_core::editor::{MARKER_EVERY_FORMS, MARKER_EVERY_MAX, MarkerEvery};
        let step = timeline_core::editor::marker_every_word(v)?;
        let w = v.trim();
        if let Err(why) = self.state.marker_every_ticks(step) {
            self.notes.error = Some(match why {
                MarkerEvery::Step => format!("{w}: {MARKER_EVERY_FORMS}"),
                MarkerEvery::NoRate => format!("{w}: the timeline has no whole-number frame rate, so a step does not map to frames"),
                MarkerEvery::Empty => format!("{w}: the timeline is empty and no range is marked"),
                MarkerEvery::TooMany(k) => format!("{w}: {k} markers in one go is more than {MARKER_EVERY_MAX}"),
            });
            return Some(true);
        }
        let (n, unit) = step.map_or((String::new(), String::new()), |s| (s.to_string(), s.unit_label()));
        let before = self.state.timeline.markers.len();
        match self.state.verb(v).unwrap_or(Err(EditError::Marker)) {
            Ok(()) => {
                let k = self.state.timeline.markers.len().saturating_sub(before);
                self.notes.set(Some(if k == 1 { format!("marker-every {n}: 1 marker added") } else { format!("marker-every {n}: {k} markers added") }));
            }
            Err(EditError::Marker) => self.notes.error = Some(format!("{w}: every {unit} tick is marked")),
            Err(e) => self.notes.error = Some(timeline_core::editor::refusal_note(w, &e)), // NOSEL-VERBS-ALL NV2 (SR1390): the one refusal text (was format!)
        }
        Some(true)
    }
}

// ---- STRIASELECTVIEW (LEDGER SR9473): select the clips wholly in view (named tail block) ----
// NLE-SELECT-VIEW. `select-view` (VERBS, the `Select View` button before help) selects every clip that lies wholly inside the
// shown span on the shown rows, read by the parent's [`Face::view_shown`] (the tick under the band's left edge to the tick
// under its last pixel column; the rows `Layout::row0` and the fit off `Layout::row0_max`), through the editor's ONE set
// road `EditorState::select_many` (no commit). No clip wholly in view refuses by name and keeps the selection. View state
// only: no `EditorState::verb`, no undo step, not dirty; the playhead, zoom, page and first row untouched (the new primary
// lies on a shown row, so `follow_primary` does not move the band). No editor fn: the span and rows are the face's layout.

impl Face {
}

#[cfg(test)]
mod striaselectview_tests {
    use super::*;

    /// The default 320x160 face shows ticks 0..39 and both rows: all six clips are wholly in view. View only: no undo step,
    /// not dirty, no error; the playhead, zoom and first row unchanged.
    #[test]
    fn striaselectview_selects_all_in_view() {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(f.verb("select-view"));
        assert_eq!(f.notes.note.as_deref(), Some("select-view: 6 clips selected"));
        assert_eq!(f.state.set, vec![(0, 0), (0, 1), (0, 2), (1, 0), (1, 1), (1, 2)]);
        assert_eq!(f.state.selection, Some((0, 0)));
        assert_eq!((f.state.undo_depth(), f.dirty(), f.notes.error.take()), (0, false, None));
        assert_eq!((f.state.playhead, f.state.zoom, f.row0()), (0, timeline_core::editor::ZOOM_DEFAULT, 0));
        println!("striaselectview: {:?}", f.notes.note);
    }

    /// 320x100 at 64 px shows one row: track 0's three clips, then track 1's after `rows-down`; at zoom 16 with the playhead
    /// at 25 the page is ticks 20..39 and only [25,35) on track 1 is wholly in it.
    #[test]
    fn striaselectview_rows_and_page() {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 100), PixelOrder::Rgba, false);
        assert!(f.verb("rows+"));
        assert!(f.verb("select-view"));
        assert_eq!((f.notes.note.as_deref(), f.state.set.clone()), (Some("select-view: 3 clips selected"), vec![(0, 0), (0, 1), (0, 2)]));
        assert!(f.verb("rows-down"));
        assert!(f.verb("select-view"));
        assert_eq!((f.notes.note.as_deref(), f.state.set.clone()), (Some("select-view: 3 clips selected"), vec![(1, 0), (1, 1), (1, 2)]));
        assert!(f.verb("zoom+"));
        f.state.seek(25);
        assert!(f.verb("select-view"));
        assert_eq!((f.notes.note.as_deref(), f.state.set.clone(), f.state.selection), (Some("select-view: 1 clip selected"), vec![(1, 2)], Some((1, 2))));
        assert_eq!((f.state.playhead, f.row0(), f.state.undo_depth(), f.notes.error.take()), (25, 1, 0, None));
        println!("striaselectview: {:?}", f.notes.note);
    }

    /// At 32 px per tick with the playhead at 22 the page is ticks 20..29: no clip lies wholly in it, so the word refuses
    /// by name and the selection stays.
    #[test]
    fn striaselectview_refuses_and_keeps() {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        f.state.select(0, 0).unwrap();
        f.state.zoom = 32;
        f.state.seek(22);
        assert!(f.verb("select-view"));
        assert_eq!(f.notes.error.take(), Some("select-view: no clip lies wholly in view".to_string()));
        assert_eq!((f.state.selection, f.state.undo_depth(), f.dirty()), (Some((0, 0)), 0, false));
        println!("striaselectview: refused at ticks 20..29");
    }

    /// `select-view` is a VERBS word before `help`, and `help` stays last.
    #[test]
    fn striaselectview_verb_before_help() {
        let pos = |w: &str| VERBS.iter().position(|v| *v == w);
        assert!(pos("select-view").is_some_and(|i| Some(i) < pos("help")));
        assert_eq!(VERBS.last(), Some(&"help"));
    }
}
// ---- STRIADRAGNOTE (LEDGER SR9466): every finished drag's note (named tail block) ----
// NLE-DRAG-NOTE. STRIAMOVENOTEDRAG's `drag_move_note` (the ONE hook on `Face::release`'s commit) hands every drag it does
// not word here. SR10228: ONE family, `<word>: <what> by <signed amount>, <where it lands>`, the same while dragging
// (with ` ..`) and after the release, so a person reads which clip or edge, which way, how far and the result:
// a move along its own rows `move: 1 clip by +<length>, at <start>` / `move: <n> clips by -<length>`,
// a trim `trim: <reel> in by +<length>, duration <length>` / `trim: <reel> out by -<length>, duration <length>`,
// a slip `slip: <reel> by +<length>, source in <time>`, a slide `slide: <reel> by +<length>, at <start>`,
// a transition edge `transition: in by -<length>, duration <length>` / `transition: out by +<length>, duration <length>`
// (the edge's own move, so a drag clamped at one tick says how far the edge really went); a marquee leaves none.
// The words `duration` and `transition` are the ones the typed length words leave (SR9818, SR991).
// The sign is the edge's or clip's move, later `+`, earlier `-`; the refusal line `drag: <EditError>` is untouched (a refusal never arrives). A written
// note sets `drag_noted`, so the `BrowserClick` a surface sends after the button-up does not clear it; the next taken
// message resets the flag and an input clears the note as before.


#[cfg(test)]
mod striadragnote_tests {
    use super::*;
    use timeline_core::TransitionKind;

    /// A 4-tick dissolve on V1's cut at 10 (NLE1's fixture; the widget's right edge zone at x 108..112, y 113 at zoom 8):
    /// its right edge dragged +24 px (3 ticks) leaves `transition: out by +00:00:00:03, duration 00:00:00:07` (SR10228); the
    /// trailing click keeps it.
    #[test]
    fn striadragnote_transition_edge_notes_length() {
        let (tl, src) = synth_fixture();
        let tl = tl.add_transition(0, 10, TransitionKind::Dissolve, 4).unwrap();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        face.on(&SMessage::BrowserButton { down: true, x: 110.0, y: 113.0, mods: 0, surface: 0 });
        face.on(&SMessage::BrowserMouseMove(134.0, 113.0, 0));
        face.on(&SMessage::BrowserButton { down: false, x: 134.0, y: 113.0, mods: 0, surface: 0 });
        assert_eq!(face.state.selected_transition().map(|x| x.dur), Some(7));
        assert!(face.notes.error.is_none(), "{:?}", face.notes.error);
        assert_eq!(face.notes.note.as_deref(), Some("transition: out by +00:00:00:03, duration 00:00:00:07"));
        face.on(&SMessage::BrowserClick(134.0, 113.0, 0));
        assert_eq!(face.notes.note.as_deref(), Some("transition: out by +00:00:00:03, duration 00:00:00:07"), "the trailing click keeps it");
    }

    /// SR10228: the left edge dragged +48 px (6 ticks) past the 4-tick dissolve's far side lands the one-tick floor, and
    /// the note says how far the edge really went (+3), not how far the pointer went.
    #[test]
    fn striadragnote_transition_edge_clamped_names_the_real_move() {
        let (tl, src) = synth_fixture();
        let tl = tl.add_transition(0, 10, TransitionKind::Dissolve, 4).unwrap();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        face.on(&SMessage::BrowserButton { down: true, x: 82.0, y: 113.0, mods: 0, surface: 0 });
        face.on(&SMessage::BrowserMouseMove(130.0, 113.0, 0));
        face.on(&SMessage::BrowserButton { down: false, x: 130.0, y: 113.0, mods: 0, surface: 0 });
        assert!(face.notes.error.is_none(), "{:?}", face.notes.error);
        assert_eq!(face.state.selected_transition().map(|x| x.dur), Some(1));
        assert_eq!(face.notes.note.as_deref(), Some("transition: in by +00:00:00:03, duration 00:00:00:01"));
    }
}
// ---- STRIARAZORNOTE (LEDGER SR9469): split-all / split-sel name what they cut on the face note (named tail block) ----
// NLE-SPLIT-ALL-NOTE. The two razor words go through timeline_core's ONE verb dispatch (one commit). After an accepted
// cut the editor's set holds exactly one pick per cut track (the right halves, `split_tracks`), so its length is the count:
// the note reads `<word>: 1 clip split` / `<word>: <n> clips split`. Nothing to cut (`NoClip`) reads true on the message
// line: `split-all: no clip under the playhead` / `split-sel: no selected clip under the playhead`; any other refusal
// (a cut inside a transition) reads `<word>: <EditError>` as every verb's does.
// STRIASPLITMARKSNOTE (SR9493, NLE-SPLIT-MARKS-NOTE): `split-marks` too; its set is the clips BETWEEN the marks, so its count is the
// cuts, read as the growth of the clip total around the one verb call (each split makes one clip two; a refusal commits nothing).
impl Face {
    /// STRIARAZORNOTE: `split-all` / `split-sel` through the one dispatch, the count on the note; `None` for any other word.
    pub(super) fn razor_note_word(&mut self, v: &str) -> Option<bool> {
        if !matches!(v, "split-all" | "split-sel" | "split-marks") {
            return None;
        }
        let n0: usize = self.state.timeline.tracks.iter().map(|t| t.clips.len()).sum(); let k = self.state.razor_locked(v); // STRIASPLITMARKSNOTE (SR9493): the clip total before the word; STRIARAZORALLLOCK (SR9820): the locked tracks the word skips (file tail)
        match self.state.verb(v).unwrap_or(Err(EditError::NoClip)) {
            Ok(()) => {
                let n = if v == "split-marks" { self.state.timeline.tracks.iter().map(|t| t.clips.len()).sum::<usize>() - n0 } else { self.state.set.len() }; // STRIASPLITMARKSNOTE (SR9493): split-marks counts its cuts
                self.notes.error = None;
                self.notes.set(Some(timeline_core::face::notes::razor_note(v, n, k))); // STRIAFACENOTES (SR1321): timeline_core::face's text
            }
            Err(EditError::NoClip) => self.notes.error = Some(timeline_core::face::notes::razor_no_clip(v)),
            Err(e) => self.notes.error = Some(timeline_core::face::notes::razor_locked_text(v, e, k)),
        }
        Some(true)
    }
}
// ---- STRIADOCINFOPATH (LEDGER SR9475): doc-info path and what the document holds (named tail block) ----
// NLE-DOC-INFO-PATH. `doc-info path` notes the document's whole path (lossy, as the name is written) or
// `doc-info: untitled, no path`; any other argument refuses `doc-info: '<arg>' is not path`. The bare note gains
// `, <n> clips on <k> tracks, ends at <time>` (`, empty` for a timeline with no clip). A view word: no walk, no commit.

impl Face {
    /// STRIADOCINFOPATH: `, <n> clip(s) on <k> track(s), ends at <time>`, or `, empty` with no clip on any track.
    fn doc_info_holds(&self) -> String {
        timeline_core::face::info::doc_info_holds(&self.state.timeline) // STRIAFACENOTES (SR1319): timeline_core::face's
    }
}

// ---- STRIAMARKERKEEPMARKS (LEDGER SR9479): the marker-keep-marks word's note and refusals (named tail block) ----
// `marker-keep-marks` (the Keep Markers In Marks button) is timeline_core's `EditorState::verb` word (ONE commit through the
// parent's one removal walk); the face words the result: a success is the face `note` (`marker-keep-marks: 1 marker
// removed` / `marker-keep-marks: <n> markers removed`), a refusal is `last_error` (`marker-keep-marks: no in or out mark is
// set`, `marker-keep-marks: no marker outside the marks`, `marker-keep-marks: <e>`).

impl Face {
    /// The `marker-keep-marks` word through the one dispatch, with its note or refusal; `None` for any other word.
    pub(super) fn marker_keep_marks_verb(&mut self, v: &str) -> Option<bool> {
        if !timeline_core::editor::marker_keep_marks_word(v) {
            return None;
        }
        let before = self.state.timeline.markers.len();
        match self.state.verb(v).unwrap_or(Err(EditError::Marker)) {
            Ok(()) => {
                let n = before.saturating_sub(self.state.timeline.markers.len());
                self.notes.set(Some((if n == 1 { String::from("marker-keep-marks: 1 marker removed") } else { format!("marker-keep-marks: {n} markers removed") }) + &straddle_note(self.state.marker_straddles()))); // STRIAMARKERMARKSRANGES (SR9495): the straddlers kept (file tail)
            }
            Err(e @ EditError::NoMarks(_)) => self.notes.error = Some(format!("marker-keep-marks: {e}")), // SR10230: the refusal names the missing mark
            Err(EditError::Marker) => self.notes.error = Some(String::from("marker-keep-marks: no marker outside the marks") + &straddle_refusal(self.state.marker_straddles())), // STRIAMARKERMARKSRANGES (SR9495): the straddlers named (file tail)
            Err(e) => self.notes.error = Some(format!("marker-keep-marks: {e}")),
        }
        Some(true)
    }
}
// ---- STRIATRANSITIONLIST (LEDGER SR9478): a track's transitions on the note (named tail block) ----
// `transition-list` is a VIEW word: it writes the face note and nothing else, no undo step, not dirty, the playhead, the
// selection and the marks untouched. The track is the selected transition's, else the selected clip's, else the last
// video track (schedule `top`'s ranking): `transition-list: V1: D <time>, [W001 <time>], D to black <time>`, at most
// five items centred on the selected transition (in square brackets) or else from the first, `.. ` / ` ..` where others
// are left out, then `; <n> transitions` when more than five exist. Each item through the parent's fns (`edl::kind_code`,
// `transition_info_more`'s black words, `transition_info_tc`, `transition_info_label`). A track with none: `transition-list:
// no transition on <label>`; no track: `transition-list: no such track` in `last_error`. Owed NLE-TRANSITION-LIST-KERNEL
// (the Player has no note line), NLE-TRANSITION-LIST-KEY (no key or chord).

impl Face {
}

// ---- STRIAGAPLONGEST (LEDGER SR9476): gap-longest, the playhead to the longest gap (named tail block) ----
// `gap-longest` (VERBS, the transport's `Longest Gap` button; taken by the parent `gap_word`, the gap words' one
// dispatch) moves the playhead to the start of the longest gap of the gap words' track (`EditorState::gap_words_track`),
// the gap found by `gaps_extreme` (the search `gaps longest` notes; a tie takes the earlier), landing through
// `EditorState::seek`, the fn `gap-next` / `gap-prev` land through. The note is the gap words' `gap-longest: gap <start>
// - <end>`. No gap: `gap-longest: no gap on <label>`; no track: `gap-longest: <EditError>`; a refusal leaves the note.
// A view word: no commit, no undo step, not dirty, the selection untouched. Owed: NLE-GAP-LONGEST-KEY,
// NLE-GAP-LONGEST-KERNEL.

impl Face {
}
// ---- STRIAMARKERSNAP (LEDGER SR9477): the marker-snap word's note and refusals (named tail block) ----
// `marker-snap` (the Snap Markers button) is timeline_core's `EditorState::verb` word (ONE commit); the face words the
// result: a success is the face `note` (`marker-snap: 1 marker moved` / `marker-snap: <n> markers moved`), a refusal is
// `last_error` (`marker-snap: no marker`, `marker-snap: no marker within one second of a free clip edge`,
// `marker-snap: <e>`).

impl Face {
    /// The `marker-snap` word through the one dispatch, with its note or refusal; `None` for any other word.
    pub(super) fn marker_snap_verb(&mut self, v: &str) -> Option<bool> {
        if !timeline_core::editor::marker_snap_word(v) {
            return None;
        }
        let before: Vec<i64> = self.state.timeline.markers.iter().map(|m| m.at).collect();
        match self.state.verb(v).unwrap_or(Err(EditError::Marker)) {
            Ok(()) => {
                // A landing tick held no marker before (a marker on an edge never moves), so this counts the moves.
                let n = self.state.timeline.markers.iter().filter(|m| before.binary_search(&m.at).is_err()).count();
                self.notes.set(Some(if n == 1 { String::from("marker-snap: 1 marker moved") } else { format!("marker-snap: {n} markers moved") }));
            }
            Err(EditError::Marker) if before.is_empty() => self.notes.error = Some(String::from("marker-snap: no marker")),
            Err(EditError::Marker) => self.notes.error = Some(String::from("marker-snap: no marker within one second of a free clip edge")),
            Err(e) => self.notes.error = Some(format!("marker-snap: {e}")),
        }
        Some(true)
    }
}
// ---- STRIAWORDSARGS (LEDGER SR9484): words lists the KEYS-only actions too (named tail block) ----
// `words <text>` walks the KEYS actions that are not VERBS words after the words (one walk, one filter, one lookup
// [`keys_for`], one cap [`WORDS_SHOWN`]): each reads `<action> (<first key>)`. The actions come from the parent's ONE
// table accessor [`key_table`], deduped, in table order. The count suffix says `words and actions` when an action is
// among the hits; the bare note counts both kinds. NLE-WORDS-SYNTAX BUILT by SR9937 (STRIAWORDSSYNTAX tail block).


// ---- STRIASELECTSAMEATTRS (LEDGER SR9480): the select-same-attrs note on the face's note road (named tail block) ----
// `select-same-attrs` goes through timeline_core's ONE verb dispatch (`EditorState::select_same_attrs`, no commit); a
// success puts `select-same-attrs: <n> clips selected` (the primary counted) on [`Face::note`]; a refusal reads
// `<word>: <EditError>` in `last_error` through the parent's `match_attrs_word`.
impl Face {
    /// STRIASELECTSAMEATTRS: the success note of `select-same-attrs` over the selected set; `None` for any other word.
    pub(super) fn select_same_note(&self, v: &str) -> Option<String> {
        timeline_core::face::notes::select_same_note(&self.state, v) // STRIAFACENOTES (SR1321): timeline_core::face's
    }
}
// ---- STRIATRACKLIST (LEDGER SR9487): the track-list view word's note (named tail block) ----
// `track-list` lists every track on the face note: the video tracks from the top (the largest video index) down, then the
// audio tracks from A1, each `<label> <n> clip(s)` or `<label> empty` through SR9423's label and count fns, the primary
// selection's track label in brackets, at most eight then ` ..; <n> tracks`; no track: `track-list: no track`. A view
// word: read-only calls only, no undo step, the timeline, playhead, selection and marks untouched. Owed
// NLE-TRACK-LIST-KEY, NLE-TRACK-LIST-KERNEL.

impl Face {
}

// ---- STRIASELECTIONLIST (LEDGER SR9488): the selection-list word's note (named tail block) ----
// NLE-SELECTION-LIST. `selection-list` is a view word: it writes the face note listing the selected clips in set order
// (track, then index) and changes nothing (no `commit`, no undo step, the document stays clean, playhead, selection and
// marks untouched). Each entry is `<reel> on <V1> at <time>` through the parent's `selection_label` / `selection_tc`, the
// primary's in square brackets. At most five entries, then ` ..; <n> clips`; when the primary falls past the fifth, the
// first four, then ` .., ` and the primary, then the count. Nothing selected: `selection-list: none`. Owed
// NLE-SELECTION-LIST-KERNEL (the Player has no note line), NLE-SELECTION-LIST-KEY (no key or chord).

impl Face {
}
// ---- STRIASOURCELIST (LEDGER SR9486): `source-list`, each source's clip count in bin order (named tail block) ----
// A view word (no undo step, not dirty, the playhead, the selection and the marks untouched): the face note
// `source-list: A 3 clips, B 1 clip, C unused` (each source's reel and its clip count over every track, in bin order; a
// zero count reads `unused`), at most six then ` ..; <n> sources`; no source is `source-list: no source`; any
// `source-list <x>` is the usage line. The counts come from ONE private pass (`source_clip_counts`): timeline_core's
// `Timeline::unused_sources` lists only the unused ids and gives no count, so it is not called (a zero count IS unused).
impl Face {
}
// ---- STRIAVIEWSELECTION (LEDGER SR9490): bring the selection into view (named tail block) ----
// NLE-VIEW-SELECTION. `view-selection` (VERBS, the `View Selection` button before help) brings the selection into view
// without changing it: the primary's row through the face's one band move [`Face::show_row`], and, when the selection's
// span `[s, e)` (the set's first `at` to its last `end`) is not wholly inside the parent's shown ticks ([`Face::view_shown`]),
// the page starts at `s` through the face's one page road besides the playhead: the wheel anchor `Face.view` (written by
// `Face::zoom_at`), anchored at the unmoved playhead so `Face::layout` keeps it until the playhead leaves the shown page.
// Nothing selected refuses by name; a selection wholly in view (span and primary row) notes so and moves nothing. View
// state only: no `EditorState::verb`, no undo step, not dirty; the playhead, zoom and selection untouched.
impl Face {
}
#[cfg(test)]
mod striaviewselection_tests {
    use super::*;
    /// Nothing selected: the word refuses by name and moves nothing.
    #[test]
    fn striaviewselection_refuses_nothing_selected() {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(f.verb("view-selection"));
        assert_eq!(f.notes.error.take(), Some("view-selection: nothing is selected".to_string()));
        assert_eq!((f.layout().t0, f.row0(), f.state.playhead, f.state.undo_depth(), f.dirty()), (0, 0, 0, 0, false));
        println!("striaviewselection: refused with nothing selected");
    }
    /// The default 320x160 face shows ticks 0..39 and both rows: clip (0,0) [0,10) is already in view.
    #[test]
    fn striaviewselection_already_in_view() {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        f.state.select(0, 0).unwrap();
        assert!(f.verb("view-selection"));
        assert_eq!(f.notes.note.as_deref(), Some("view-selection: the selection is already in view"));
        assert_eq!((f.layout().t0, f.row0(), f.state.undo_depth(), f.dirty(), f.notes.error.take()), (0, 0, 0, false, None));
        println!("striaviewselection: {:?}", f.notes.note);
    }
    /// At 32 px per tick the page is 10 ticks: selecting (1,2) [25,35) moves the page to start at 25 with the playhead
    /// left at 0; a set (0,1) [10,20) + (1,2) from page 0 starts the page at 10 and names the primary's row 1.
    #[test]
    fn striaviewselection_moves_page_not_playhead() {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl.clone()), src, (320, 160), PixelOrder::Rgba, false);
        f.state.zoom = 32;
        f.state.select(1, 2).unwrap();
        assert!(f.verb("view-selection"));
        assert_eq!(f.notes.note.as_deref(), Some("view-selection: showing 00:00:01:00 .. 00:00:01:09, row 2"));
        assert_eq!((f.layout().t0, f.state.playhead, f.state.zoom, f.state.selection), (25, 0, 32, Some((1, 2))));
        assert_eq!((f.state.undo_depth(), f.dirty(), f.notes.error.take()), (0, false, None));
        let (_, src) = synth_fixture();
        let mut g = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        g.state.zoom = 32;
        g.state.select_many(&[(0, 1), (1, 2)], false);
        assert!(g.verb("view-selection"));
        assert_eq!(g.notes.note.as_deref(), Some("view-selection: showing 00:00:00:10 .. 00:00:00:19, row 1"));
        assert_eq!((g.layout().t0, g.state.playhead, g.state.set.clone()), (10, 0, vec![(0, 1), (1, 2)]));
        println!("striaviewselection: {:?} / {:?}", f.notes.note, g.notes.note);
    }
    /// 320x100 at 64 px shows one row: selecting (1,0) [0,10) moves the band to row 1 and leaves the page at 0.
    #[test]
    fn striaviewselection_moves_band() {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 100), PixelOrder::Rgba, false);
        assert!(f.verb("rows+"));
        f.state.select(1, 0).unwrap();
        assert_eq!(f.row0(), 0);
        assert!(f.verb("view-selection"));
        assert_eq!(f.notes.note.as_deref(), Some("view-selection: showing 00:00:00:00 .. 00:00:01:14, row 2"));
        assert_eq!((f.row0(), f.layout().t0, f.state.playhead, f.state.undo_depth(), f.notes.error.take()), (1, 0, 0, 0, None));
        println!("striaviewselection: {:?}", f.notes.note);
    }
    /// `view-selection` is a VERBS word before `help`, and `help` stays last.
    #[test]
    fn striaviewselection_verb_before_help() {
        let pos = |w: &str| VERBS.iter().position(|v| *v == w);
        assert!(pos("view-selection").is_some_and(|i| Some(i) < pos("help")));
        assert_eq!(VERBS.last(), Some(&"help"));
    }
}
// ---- STRIACLIPLIST (LEDGER SR9485): the clip-list word lists the clips around the playhead (named tail block) ----
// `clip-list` is a view word: on the primary selection's track (nothing selected: the highest video track) it notes at
// most five clips around the playhead, `clip-list: V1: A <time>, [B <time>], A <time>`, centred on the clip under the
// playhead (in square brackets) or else the first clip after it (else the last clip), `.. ` / ` ..` where others are left
// out, then `; <n> clips` when more than five exist. A track with no clip notes `clip-list: no clip on <label>`; no track
// refuses `clip-list: no such track`. Labels and times through the parent's `clip_info_track` / `clip_info_time` (fold
// swaps `Timeline::track_label` / `timeline_core::editor::jump_tc`), the reel through `clip_info_reel`. No commit: undo,
// dirty, playhead, selection and marks untouched. Owed NLE-CLIP-LIST-KEY, NLE-CLIP-LIST-KERNEL.


impl Face {
}

// ---- STRIAMARKERMARKSRANGES (LEDGER SR9495): the straddling range markers in the two marks words' texts (named tail block) ----
// A range marker that straddles an export mark is removed by neither `marker-clear-marks` nor `marker-keep-marks`
// (timeline_core `marker_side`); the face counts them through `EditorState::marker_straddles` and appends the count to
// the note (`, 1 straddling kept`) and to the nothing-to-remove refusal (`, 1 straddles a mark` / `, <n> straddle a
// mark`). Zero appends nothing, so every text without a range marker is the parents'.


// ---- STRIASELECTHEREKIND (LEDGER SR9496): the select-here video|audio note (named tail block) ----
// `select-here video` / `select-here audio` run through timeline_core's ONE verb dispatch (`EditorState::select_here_kind`,
// the parent walk filtered by the track kind); a success is the note `select-here <kind>: <n> clip(s) selected` (n the
// whole set, link mates included); no clip of that kind under the playhead reads `select-here <kind>: no <kind> clip under
// the playhead` in `last_error`, the selection kept; any other argument `select-here: '<arg>' is not video or audio`. The
// bare word (or the word with blanks alone) stays the parent's `select_here_word`. A view word: no undo step, not dirty.
impl Face {
    /// STRIASELECTHEREKIND: the `select-here <arg>` words and their note (blanks alone: the bare word's arm); `None` for
    /// any other word.
    pub(super) fn select_here_kind_word(&mut self, v: &str) -> Option<bool> {
        let arg = v.strip_prefix("select-here ")?.trim();
        if arg.is_empty() {
            return self.select_here_word("select-here");
        }
        match self.state.verb(v).unwrap_or(Err(EditError::NoClip)) {
            Ok(()) => {
                self.notes.error = None;
                let n = self.state.set.len();
                self.notes.set(Some(format!("select-here {arg}: {n} clip{} selected", if n == 1 { "" } else { "s" })));
            }
            Err(EditError::NoClip) => self.notes.error = Some(format!("select-here {arg}: no {arg} clip under the playhead")),
            Err(EditError::NotKind) => self.notes.error = Some(format!("select-here: '{arg}' is not video or audio")),
            Err(e) => self.notes.error = Some(timeline_core::editor::refusal_note(v, &e)), // NOSEL-VERBS-ALL NV2 (SR1390): the one refusal text (was format!)
        }
        Some(true)
    }
}
// ---- STRIAMARKERRENUMBER (LEDGER SR9494): the marker-renumber word's note and refusals (named tail block) ----
// `marker-renumber` (the Renumber Markers button) is timeline_core's `EditorState::verb` word (ONE commit); the face words
// the result. Refusals first, from the plan (no verb call): `marker-renumber: no marker`, `marker-renumber: no marker has
// an M<n> name`, `marker-renumber: the one auto-named marker already reads M1` / `marker-renumber: the <k> auto-named
// markers already run M1 to M<k> in time order`; a success is the face `note` (`marker-renumber: 1 marker renamed` /
// `marker-renumber: <n> markers renamed`, only names that changed counted).

impl Face {
    /// The `marker-renumber` word through the one dispatch, with its note or refusal; `None` for any other word.
    pub(super) fn marker_renumber_verb(&mut self, v: &str) -> Option<bool> {
        if !timeline_core::editor::marker_renumber_word(v) {
            return None;
        }
        let w = v.trim();
        let auto = self.state.timeline.markers.iter().filter(|m| timeline_core::editor::marker_auto(&m.name)).count();
        let n = self.state.marker_renumber_plan().len();
        let refusal = if self.state.timeline.markers.is_empty() {
            Some(format!("{w}: no marker"))
        } else if auto == 0 {
            Some(format!("{w}: no marker has an M<n> name"))
        } else if n == 0 {
            Some(if auto == 1 { format!("{w}: the one auto-named marker already reads M1") } else { format!("{w}: the {auto} auto-named markers already run M1 to M{auto} in time order") })
        } else {
            None
        };
        if let Some(r) = refusal {
            self.notes.error = Some(r);
            return Some(true);
        }
        match self.state.verb(v).unwrap_or(Err(EditError::Marker)) {
            Ok(()) => self.notes.set(Some(if n == 1 { format!("{w}: 1 marker renamed") } else { format!("{w}: {n} markers renamed") })),
            Err(e) => self.notes.error = Some(timeline_core::editor::refusal_note(w, &e)), // NOSEL-VERBS-ALL NV2 (SR1390): the one refusal text (was format!)
        }
        Some(true)
    }
}

// ---- STRIAGAPSHORTEST (LEDGER SR9499): gaps shortest and gap-shortest (named tail block) ----
// The twin of `gaps longest` / `gap-longest`, with no new fn: the parents' one search `gaps_extreme` takes which end to
// pick (`shortest`; a tie takes the earlier at both ends), `gaps_arg_word` takes `shortest` and hands it to
// `gaps_longest_word` as the note's end word, `gaps: shortest on V1 is <length> at <time>`, and the gap words' one
// dispatch `gap_word` hands the word itself to `gap_longest_word`, which lands `gap-shortest` on the shortest gap's
// start through `EditorState::seek` with the note `gap-shortest: gap <start> - <end>` (no gap: `gap-shortest: no gap
// on <label>`; no track: `gap-shortest: <EditError>`). The refusal names all three: `gaps: '<arg>' is not all, longest
// or shortest`. VERBS `gap-shortest` before `help`; stria-view `Shortest Gap`. A view word: no commit, no undo step,
// not dirty, the selection untouched. Owed: NLE-GAP-SHORTEST-KEY, NLE-GAP-SHORTEST-KERNEL.
// ---- STRIADRAGLIVE (LEDGER SR9491): the live drag line (named tail block) ----
// NLE-DRAG-NOTE-LIVE. While a drag is live the message row says what the release would do, in the finished note's words
// (STRIADRAGNOTE's ONE `drag_note_text`) with ` ..` after them: `Face::hover` calls `drag_live` when the drag changed on
// that move, and it words the drag from `Drag::shown` (the scratch commit the painter previews), so a move onto another
// row reads `move: 2 clips to V2 ..`. A drag that has not moved, would refuse, or is a marquee or a scrub shows nothing. A
// pointer move never clears the note (`clear_note`); Escape / cancel / a press clear it as inputs; the release clears it
// before the commit's note is written, so a refusal leaves only its `drag: <EditError>` line.

impl Face {
    /// STRIADRAGLIVE: the live line for the live drag; see the block comment.
    pub(super) fn drag_live(&mut self) {
        let Some(d) = self.core.drag else { return };
        self.notes.set(timeline_core::face::notes::drag_live(&self.state, &d)); // STRIAFACENOTES (SR1320): timeline_core::face's live line
    }
}

#[cfg(test)]
mod striadraglive_tests {
    use super::*;
    use timeline_core::TransitionKind;

    /// STRIADRAGNOTE's transition fixture: the right edge dragged +24 px (3 ticks) reads `transition: out by +00:00:00:03,
    /// duration 00:00:00:07 ..` while the button is held (nothing committed), and the release leaves the same line without
    /// ` ..` (SR10228).
    #[test]
    fn striadraglive_transition_edge_live_line() {
        let (tl, src) = synth_fixture();
        let tl = tl.add_transition(0, 10, TransitionKind::Dissolve, 4).unwrap();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        face.on(&SMessage::BrowserButton { down: true, x: 110.0, y: 113.0, mods: 0, surface: 0 });
        assert_eq!(face.notes.note, None, "a drag that has not moved shows nothing");
        face.on(&SMessage::BrowserMouseMove(134.0, 113.0, 0));
        assert_eq!(face.notes.note.as_deref(), Some("transition: out by +00:00:00:03, duration 00:00:00:07 .."));
        assert_eq!((face.state.selected_transition().map(|x| x.dur), face.state.undo_depth()), (Some(4), 0), "nothing committed yet");
        face.on(&SMessage::BrowserButton { down: false, x: 134.0, y: 113.0, mods: 0, surface: 0 });
        assert_eq!(face.notes.note.as_deref(), Some("transition: out by +00:00:00:03, duration 00:00:00:07"));
    }
}


// ---- STRIATRANSITIONPICK (LEDGER SR9497): pick the n-th transition of the listed track (named tail block) ----
// `transition-pick <n>` selects the n-th transition (1-based, in time order) of the track `transition-list` lists
// (`transition_list_track`), through THE select-transition road `EditorState::select_transition` (it drops the clip
// selection), and writes `transition_info_line` (THE one info wording) as the note. A VIEW word: no undo step, not dirty,
// the playhead untouched (the step words `transition-next` .. seek; this does not). Refusals in `last_error`, each naming
// the count. Owed NLE-TRANSITION-PICK-KERNEL, NLE-TRANSITION-PICK-KEY, NLE-TRANSITION-PICK-SEEK.

impl Face {
}

// ---- STRIAKEYOF (LEDGER SR9502): the key-of word names the action a key fires (named tail block) ----
// `key-of <key name>` (the Key Of ? button sends the bare word) is a view word: it touches no state, so no undo step
// and the document is not dirty. The name is matched whole, ASCII case-sensitive, against the parent's ONE key table
// [`Face::keys`] (SR9889) as the key road matches it, or against a key's shown name through the ONE [`key_label`] (`Space` finds
// the space key). A success is the face `note` (`key-of Ctrl+Alt+Shift+I: marker-clips (drop a marker at every clip
// start)`, the phrase through the ONE [`help_phrase`] and left out when it is the action itself; `key-of F5: no
// action`), the bare word a refusal `last_error` (`key-of: name a key (key-of <key name>)`).
// Owed: NLE-KEY-OF-KERNEL (the kernel Player names the action of an EDIT_KEYS key).

/// The action the key named `name` fires: the first [`key_table`] entry whose name is `name`, or whose shown name
/// ([`key_label`]) is `name`. `None` when no key of that name fires anything.
pub fn action_of(name: &str) -> Option<&'static str> {
    action_of_in(key_table(), name) // STRIAKEYFORHELP (SR9889): the one find, over the built-in table
}

impl Face {
}

// ---- STRIAPLAYHEADSNAP (LEDGER SR9500): the playhead-snap word's note and refusals (named tail block) ----
// `playhead-snap` (the Snap Playhead button) is timeline_core's `EditorState::verb` view word (no commit); the face words
// the result: a move is the face `note` (`playhead-snap: <tc>, <length> earlier` / `later`, both by THE tc rule
// `timeline_core::editor::jump_tc`, the length on the distance moved), a still playhead is `last_error` from
// `EditorState::playhead_snap_target` (`playhead-snap: already on an edge or a marker`, `playhead-snap: no clip edge or
// marker to snap to`).

impl Face {
    /// The `playhead-snap` word through the one dispatch, with its note or refusal; `None` for any other word.
    pub(super) fn playhead_snap_verb(&mut self, v: &str) -> Option<bool> {
        if !timeline_core::editor::playhead_snap_word(v) {
            return None;
        }
        let ph = self.state.playhead;
        if let Err(e) = self.state.verb(v).unwrap_or(Ok(())) {
            self.notes.error = Some(format!("playhead-snap: {e}"));
            return Some(true);
        }
        let now = self.state.playhead;
        if now != ph {
            let tl = &self.state.timeline;
            let dir = if now < ph { "earlier" } else { "later" };
            self.notes.set(Some(format!("playhead-snap: {}, {} {dir}", timeline_core::editor::jump_tc(tl, now), timeline_core::editor::jump_tc(tl, (now - ph).abs()))));
        } else {
            self.notes.error = self.state.playhead_snap_target().err().map(|e| format!("playhead-snap: {e}"));
        }
        Some(true)
    }
}
// ---- STRIACLIPBOARDNOTE (LEDGER SR9501): the clipboard-info word's note (named tail block) ----
// NLE-CLIPBOARD-INFO. `clipboard-info` (a VERBS word, the `Clipboard ?` button) reads the editor's clipboard (SR854's pub
// `EditorState.clipboard`: each entry the track index and kind recorded at copy time, and the clip) and leaves the face
// note `clipboard-info: <n> clip(s) from <tracks>, <length>` or `clipboard-info: empty`. A view word: no edit, no undo
// step, not dirty; the playhead, the selection and the marks untouched. Owed: NLE-CLIPBOARD-INFO-KEY,
// NLE-CLIPBOARD-INFO-KERNEL, NLE-CLIPBOARD-INFO-STALE-TRACK.

impl Face {
}


// ---- STRIAVIEWTRANSITION (LEDGER SR9507): view-selection shows a selected transition (named tail block) ----
// NLE-VIEW-SELECTION-TRANSITION. The parent's span-and-row choice, lifted into one fn so `view-selection` keeps one road:
// a clip selection gives the primary's row and the set's first `at` to its last `end` (exactly the parent's fold); with
// no clip selected, the selected transition (`EditorState::selected_transition`) gives its track's row and its tick span
// `at .. at + dur`, the span timeline_core view's `Layout::transition_rect` draws; neither selected is `None` (the
// parent's refusal). Everything after (the in-view test, `Face::show_row`, the anchor `Face.view`, the note) is shared.

impl Face {
}

#[cfg(test)]
mod striaviewtransition_tests {
    use super::*;

    /// The fixture with a 4-tick dissolve on V1's cut at 10, that transition selected (no clip).
    fn transition_face(size: (u32, u32)) -> Face {
        let (tl, src) = synth_fixture();
        let mut st = EditorState::new(tl);
        st.timeline = st.timeline.add_transition(0, 10, TransitionKind::Dissolve, 4).unwrap();
        st.select_transition(0, 0).unwrap();
        Face::new(st, src, size, PixelOrder::Rgba, false)
    }

    /// At 32 px per tick the page is 10 ticks (0..9): the transition [10,14) moves the page to start at 10, playhead kept.
    #[test]
    fn striaviewtransition_moves_page() {
        let mut f = transition_face((320, 160));
        f.state.zoom = 32;
        assert!(f.verb("view-selection"));
        assert_eq!(f.notes.note.as_deref(), Some("view-selection: showing 00:00:00:10 .. 00:00:00:19, row 1"));
        assert_eq!((f.layout().t0, f.state.playhead, f.state.zoom, f.state.transition, f.state.selection), (10, 0, 32, Some((0, 0)), None));
        assert_eq!((f.state.undo_depth(), f.dirty(), f.notes.error.take()), (0, false, None));
        println!("striaviewtransition: {:?}", f.notes.note);
    }

    /// At the default zoom the face shows ticks 0..39 and both rows: the transition is already in view.
    #[test]
    fn striaviewtransition_already_in_view() {
        let mut f = transition_face((320, 160));
        assert!(f.verb("view-selection"));
        assert_eq!(f.notes.note.as_deref(), Some("view-selection: the selection is already in view"));
        assert_eq!((f.layout().t0, f.row0(), f.state.undo_depth(), f.dirty(), f.notes.error.take()), (0, 0, 0, false, None));
        println!("striaviewtransition: {:?}", f.notes.note);
    }

    /// A clip selected beside the transition wins: (1,2) [25,35) at 32 px starts the page at 25; the transition stays selected.
    #[test]
    fn striaviewtransition_clip_wins() {
        let mut f = transition_face((320, 160));
        f.state.zoom = 32;
        f.state.select(1, 2).unwrap();
        assert!(f.verb("view-selection"));
        assert_eq!(f.notes.note.as_deref(), Some("view-selection: showing 00:00:01:00 .. 00:00:01:09, row 2"));
        assert_eq!((f.layout().t0, f.state.playhead, f.state.transition), (25, 0, Some((0, 0))));
        println!("striaviewtransition: {:?}", f.notes.note);
    }

    /// 320x100 after `rows+` shows one row: with the band on row 1, the transition on row 0 moves the band back to 0.
    #[test]
    fn striaviewtransition_moves_band() {
        let mut f = transition_face((320, 100));
        assert!(f.verb("rows+"));
        f.show_row(1);
        assert_eq!(f.row0(), 1);
        assert!(f.verb("view-selection"));
        assert_eq!(f.notes.note.as_deref(), Some("view-selection: showing 00:00:00:00 .. 00:00:01:14, row 1"));
        assert_eq!((f.row0(), f.layout().t0, f.state.playhead, f.state.undo_depth(), f.notes.error.take()), (0, 0, 0, 0, None));
        println!("striaviewtransition: {:?}", f.notes.note);
    }
}

// ---- STRIASAVENOTE (LEDGER SR9508): the save leaves a note (named tail block) ----
// NLE-SAVE-NOTE. A successful `save` (the word, Ctrl+s / Meta+s, the button, the witness token) leaves the face note
// `save: <name><holds>` (the name through `doc_info_name`, the holds through the parent's `doc_info_holds`), or
// `save: <name>, nothing changed` when the face was clean before the write; `save` still writes either way and its
// refusals, file, saved state and return value are untouched.

impl Face {
    /// STRIASAVENOTE: [`Face::save`], and on success the save note (see the block comment); the result unchanged.
    /// SR10224: a declined autosave kept during the save (`note_keep`) is joined to the save line, so both are said once;
    /// a message standing on `last_error` is left for the user to read, never wiped by the success. SR10230: except the
    /// save's or autosave's own failure (`save_failed`), which the written document makes moot: the user reads the save line.
    pub(super) fn save_noted(&mut self) -> Result<usize, String> {
        let changed = self.dirty();
        let before = self.notes.note.take();
        let r = self.save();
        let keep = self.notes.note.take();
        if r.is_err() {
            self.notes.set(keep.or(before));
            return r;
        }
        let failed = self.autosave.failed.take();
        if failed.is_some() && self.notes.error == failed {
            self.notes.error = None;
        }
        self.notes.set(Some(timeline_core::face::notes::save_note(&self.doc_info_name(), &self.doc_info_holds(), changed, keep))); // STRIAFACENOTES (SR1321): timeline_core::face's text
        r
    }
    /// SR10230: a save or autosave failure on the message row, remembered as the save path's own so a later successful save
    /// clears it (and only it: a message that replaced it stands).
    pub(super) fn save_failed(&mut self, line: String) {
        self.autosave.failed = Some(line.clone());
        self.notes.error = Some(line);
    }
    /// STRIASAVENOTE: the document's name, the path's last component (lossy), `untitled` without a path; the one name
    /// rule `doc-info` and the save note share (lifted from STRIADOCINFO's `doc_info_word`).
    fn doc_info_name(&self) -> String {
        timeline_core::face::info::doc_info_name(&self.facts()) // STRIAFACENOTES (SR1319): timeline_core::face's
    }
}

// ---- STRIADESELECTTRACK (LEDGER SR9506): the deselect-track view word's note (named tail block) ----
// `deselect-track` drops every clip on the primary's track from the selected set through timeline_core's ONE narrowing
// fn (`EditorState::deselect_track`) and keeps the rest, the first remaining pick the new primary; the note reads
// `deselect-track: <n> clip(s) on <label> dropped, <m> kept`, the label through SR9423's `track_info_label` taken
// before the call. Refusals in `last_error`, the selection kept: `deselect-track: every selected clip is on <label>`,
// `deselect-track: nothing selected`. A view word: no undo step, not dirty. Owed NLE-DESELECT-TRACK-KEY,
// NLE-DESELECT-TRACK-KERNEL.

impl Face {
}

// ---- STRIACLIPPICK (LEDGER SR9509): the clip-pick word selects the n-th clip of clip-list's track (named tail block) ----
// `clip-pick <n>` selects the n-th clip (1-based, in time order) of the track `clip-list` lists (the ONE track rule,
// `Face::clip_list_track`, lifted out of the parent's word) through THE select road `EditorState::select` (the linked
// mates come along), after clearing a selected transition as the face's click does, and notes the clip through the one
// note wording `clip_info_note` under the head `clip-pick`. A bare word, a number that is not 1 to the count, extra
// words, or a track with no clip refuse on `last_error` naming the count; no track refuses `clip-pick: no such track`.
// A view word: no commit, so undo, dirty, timeline, marks and playhead are untouched. Owed NLE-CLIP-PICK-KEY,
// NLE-CLIP-PICK-KERNEL.

impl Face {

}

// ---- STRIASOURCESELECT (LEDGER SR9510): `source-select <name>`, every clip of the named source selected (named tail block) ----
// A view word (no undo step, not dirty, the playhead and the marks untouched). The name is a source's reel as
// `source-list` prints it, matched whole and ASCII case-sensitive through timeline_core's `Timeline::source_by_reel` (two
// sources sharing a reel: the first in bin order). The source's first clip (track then time order) is found and
// `Timeline::uses_of(.., true)` lists every clip of its source; they are selected through the ONE select-set road
// (`EditorState::select_many`, not additive: the primary is the first pick in track then time order). The note is
// `source-select <name>: <n> clips selected` (`1 clip selected`). Refusals keep the selection: the bare word is the usage
// line, an unknown name `source-select: no source named <name>`, a source no clip plays `source-select: <name> is unused`.
// Not `used` / `used all`: those start from the selected clip and keep it as the primary; this starts from a name.
// STRIASOURCESELECTBINID (SR10137): everything after the name lookup is `source_select_pick`, shared with the bin's
// Ctrl / Cmd release, which hands over its row's own SourceId (so a duplicated reel's later row selects its own clips).
impl Face {
}

// ---- STRIAMARKERTRIMMARKS (LEDGER SR9512): the marker-trim-marks word's note and refusals (named tail block) ----
// `marker-trim-marks` (the Trim Markers To Marks button) is timeline_core's `EditorState::verb` word (ONE commit); `verb`
// drops the counts, so the face reads them from `EditorState::marker_straddles` before and after: a trimmed marker no
// longer straddles, a left one (its new start taken) still does. A success is the face `note` (`marker-trim-marks: 1
// marker trimmed` / `<n> markers trimmed`, with `, 1 left (its start is taken)` / `, <k> left (their starts are taken)`
// when any); a refusal is `last_error` (`no in or out mark is set`, `no marker straddles a mark`, `no marker trimmed, <k>
// left (...)`, `<e>`).

impl Face {
    /// The `marker-trim-marks` word through the one dispatch, with its note or refusal; `None` for any other word.
    pub(super) fn marker_trim_marks_verb(&mut self, v: &str) -> Option<bool> {
        if !timeline_core::editor::marker_trim_marks_word(v) {
            return None;
        }
        let before = self.state.marker_straddles();
        match self.state.verb(v).unwrap_or(Err(EditError::Marker)) {
            Ok(()) => {
                let left = self.state.marker_straddles();
                let n = before.saturating_sub(left);
                self.notes.set(Some((if n == 1 { String::from("marker-trim-marks: 1 marker trimmed") } else { format!("marker-trim-marks: {n} markers trimmed") }) + &trim_left(left)));
            }
            Err(e @ EditError::NoMarks(_)) => self.notes.error = Some(format!("marker-trim-marks: {e}")), // SR10230: the refusal names the missing mark
            Err(EditError::Marker) if before == 0 => self.notes.error = Some(String::from("marker-trim-marks: no marker straddles a mark")),
            Err(EditError::Marker) => self.notes.error = Some(String::from("marker-trim-marks: no marker trimmed") + &trim_left(before)),
            Err(e) => self.notes.error = Some(format!("marker-trim-marks: {e}")),
        }
        Some(true)
    }
}

/// STRIAMARKERTRIMMARKS (SR9512): the tail for `k` markers left because their new start is taken; empty at 0.
fn trim_left(k: usize) -> String {
    match k {
        0 => String::new(),
        1 => String::from(", 1 left (its start is taken)"),
        _ => format!(", {k} left (their starts are taken)"),
    }
}

// ---- STRIAMARKERPICK (LEDGER SR9511): the marker-pick view word lands on the n-th marker (named tail block) ----
// `marker-pick <n>` (the Pick Marker button sends `marker-pick 1`) is a face view word: no `EditorState::verb` call, no
// commit (no undo step, not dirty), the selection and the marks untouched. It counts SR894's ONE marker list
// `EditorState::jump_targets(Jump::Marker)` (time order, as `marker-list` / `marker-info` count), refuses a marker past
// `EditorState::jump_end()` (the marker jump's ONE landing limit: the jump skips it), else moves the playhead there through
// THE `EditorState::seek` and leaves the `marker-info` note (`marker_info_verb`, the ONE note road). Refusals on
// `last_error`: `marker-pick: no marker`, `marker-pick: no number, 1 to 3, 3 markers`, `marker-pick: 'x' is not 1 to 3,
// 3 markers`, `marker-pick: 7 is not 1 to 3, 3 markers`, `marker-pick: marker past the end at <tc>`.

impl Face {
}

// ---- STRIASELECTKIND (LEDGER SR9505): the select-video / select-audio words' note (named tail block) ----
// Both words run through timeline_core's ONE verb dispatch (`EditorState::select_kind`); a success is the face note
// `<word>: <n> clip(s) selected on <k> track(s)` (SR9423's `track_info_count` pluralises), k the distinct tracks of the
// sorted set; a timeline with no clip of the kind reads `<word>: no video clip` / `no audio clip` in `last_error`, the
// selection kept. A view word: no undo step, not dirty. Owed NLE-SELECT-KIND-KEY, NLE-SELECT-KIND-KERNEL.

impl Face {
    /// STRIASELECTKIND: a select-kind word through the one dispatch, the count on the note; `None` for any other word.
    pub(super) fn select_kind_word(&mut self, v: &str) -> Option<bool> {
        let kind = match v {
            "select-video" => "video",
            "select-audio" => "audio",
            _ => return None,
        };
        match self.state.verb(v).unwrap_or(Err(EditError::NoClip)) {
            Ok(()) => {
                self.notes.error = None;
                let mut ts: Vec<usize> = self.state.set.iter().map(|p| p.0).collect();
                ts.dedup();
                self.notes.set(Some(format!("{v}: {} selected on {}", track_info_count(self.state.set.len(), "clip"), track_info_count(ts.len(), "track"))));
            }
            Err(_) => self.notes.error = Some(format!("{v}: no {kind} clip")),
        }
        Some(true)
    }
}

