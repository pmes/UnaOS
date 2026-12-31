// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Stria — face (a part of `nle_face`). STRIA-FACE-FILE-CAP (LEDGER SR1549): nle_face.rs lines 13904-14989,
//! the blocks STRIATRACKLOCKALL to STRIAGAPCLOSEALL, moved whole.

use super::*;

// ---- STRIATRACKLOCKALL (LEDGER SR9226): every lock word names the locked tracks on the note (named tail block) ----
// `track-lock [<label> | all | none | others]` (the Lock button, the Ctrl / Cmd+Shift+L chord, a typed word) goes through
// timeline_core's ONE verb dispatch; a success is the face note `track-lock: V1 A1 locked` (each locked track by its kind
// and number, in track order) or `track-lock: no track locked`; a refusal reads `track-lock: <EditError>` in `last_error`.

impl Face {
    /// STRIATRACKLOCKALL: a `track-lock` word through the one dispatch, the locked tracks on the note; `None` for any other word.
    pub(super) fn track_lock_word(&mut self, v: &str) -> Option<bool> {
        if v.split_ascii_whitespace().next()? != "track-lock" {
            return None;
        }
        match self.state.verb(v).unwrap_or(Err(EditError::NoTrack)) {
            Ok(()) => {
                self.notes.error = None;
                self.notes.set(Some(self.state.timeline.locked_line())); // STRIATRACKLOCKKERNEL (SR9241): the ONE wording is timeline_core's
            }
            Err(e) => self.notes.error = Some(format!("track-lock: {e}")),
        }
        Some(true)
    }
}
// ---- STRIAFINDNEXT (LEDGER SR9225): `find-next` / `find-prev` step the last find-clip text (named tail block) ----
// NLE-CLIP-FIND-KEY. A `find-clip <text>` that matched keeps its text in `Face.find_text`; the two VERBS words (the
// transport's `Find <` / `Find >` buttons) walk the same matches through the ONE walk, timeline_core's
// `EditorState::find(text, back)`, and the note names the position: `find-clip: 2 of 3 clips of B`. Before any matched
// find-clip (or after Escape cleared the text) the word is refused by name; when no clip of the text is left (an edit
// removed them) it is refused as find-clip's no match, the text kept. View-only: no undo step, the document not dirtied.

impl Face {
}
// ---- STRIACLIPLABELMORE (LEDGER SR9227): the label words' note and the reel line's label tag (named tail block) ----
// `label [<w>]` / `select-label [<w>]` go through timeline_core's ONE verb dispatch; a success is the face note
// timeline_core's `EditorState::label_note` writes (`label: red on 2 clips`, `select-label: 3 clips of red`), a refusal
// `<word>: <EditError>` in `last_error`. The reel line names a labelled clip's label (` [red]`; nothing when unlabelled).

impl Face {
    /// STRIACLIPLABELMORE: a label word through the one dispatch, its note on the message line; `None` for any other word.
    pub(super) fn label_word(&mut self, v: &str) -> Option<bool> {
        let word = v.split_ascii_whitespace().next()?;
        if !matches!(word, "label" | "select-label") {
            return None;
        }
        match self.state.verb(v).unwrap_or(Err(EditError::Label)) {
            Ok(()) => {
                self.notes.error = None;
                self.notes.set(self.state.label_note(v));
            }
            Err(e) => self.notes.error = Some(timeline_core::editor::refusal_note(v, &e)),
        }
        Some(true)
    }
}

// ---- STRIASELECTMORE (LEDGER SR9231): the select words name what they selected (named tail block) ----
// NLE-SELECT-FWD-NOTE. The six `select-...` words (SR9216's three and SR9231's three) go through timeline_core's ONE verb
// dispatch (view words: no commit, the document not dirtied); a success is the face note
// `EditorState::select_note` writes (`select-fwd: 2 clips on V1`), a refusal `<word>: <EditError>` in `last_error`.

impl Face {
    /// STRIASELECTMORE: a select word through the one dispatch, its count on the note; `None` for any other word.
    pub(super) fn select_word(&mut self, v: &str) -> Option<bool> {
        if !v.starts_with("select-") {
            return None;
        }
        match self.state.verb(v)? {
            Ok(()) => {
                self.notes.error = None;
                self.notes.set(Some(self.state.select_note(v)));
            }
            Err(e) => self.notes.error = Some(timeline_core::editor::refusal_note(v, &e)), // NOSEL-VERBS-ALL NV2 (SR1390): the one refusal text (was format!)
        }
        Some(true)
    }
}
// ---- STRIATOPTAILKEYS (LEDGER SR9232): the KEYS actions that are the editor's top / tail / extend words (named tail block) ----
// The Alt chords' actions are typed words, not VERBS (no button): `Face::key` hands them to `Face::verb`, whose fallthrough is
// timeline_core's ONE dispatch (`EditorState::verb`: `top_tail` / `extend`), so a refusal reads `<word>: <EditError>`.

// STRIAFACECORE (LEDGER SR1304): `toptail_key` lives in timeline_core::face, read by its `route` (the key road)
// ---- STRIACLIPNAME (LEDGER SR9221): the reel line names a named clip (named tail block) ----
// ---- STRIATIMELINEINFO (LEDGER SR9228): the `stats` word, the document's facts on the note (named tail block) ----
// NLE-TIMELINE-INFO. `stats` (VERBS, the `Stats` button) words timeline_core's ONE count (`Timeline::info`) on the face note
// (SR993's success road): `stats: 3 tracks (2 V, 1 A), 12 clips, 00:00:41:10, 2 transitions, reels 4 used 1 unused (C)`;
// `stats <reel>` words `Timeline::reel_places`: `stats: B on V1 at 00:00:00:10, 00:00:12:00; A1 at 00:00:00:10`, or
// `stats: C unused`. Timecodes through `edl::timecode` (ticks when the time base is no `1/fps`); lists capped at
// [`INFO_CAP`] then `+N`. Refusals in `last_error` by name: `stats: <reel>: no such reel`, `stats: usage: stats [<reel>]`.
// Reads only: no undo step, the document not dirtied, nothing painted.





impl Face {
}

// ---- STRIAMATCHKEYS (LEDGER SR9235): Alt+f / Alt+Shift+F fire match / match-back (named tail block) ----
// SR9201 owed NLE-MATCH-FRAME-KEY, SR9224 owed NLE-MATCH-BACK-KEY. Two KEYS rows on the source words' Alt line name the
// VERBS words `match` / `match-back`, so `Face::key` sends them down the one `verb` road (no new fn); two HELP phrases
// on the `src-out` line give the keys help its rows (between the source rows and `?`).

#[cfg(test)]
mod striamatchkeys_tests {
    use super::*;

    fn plain() -> Face {
        let (tl, src) = synth_fixture();
        Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false)
    }

    /// `Alt+f` at 15 loads B at its tick 5 (matched); `Alt+Shift+F` from 0 seeks back to 15 with B 0..10 at 10 selected;
    /// both view words (no undo step, not dirty); a bare `f` / `F` text is not the chord.
    #[test]
    fn striamatchkeys_chords_fire_match_and_match_back() {
        let mut f = plain();
        f.state.seek(15);
        assert!(f.on(&SMessage::BrowserKey("Alt+f".into())));
        assert_eq!(f.notes.error, None);
        assert_eq!(f.state.source.as_ref().map(|m| (m.src, m.matched)), Some((timeline_core::SourceId(1), Some(5))));
        f.state.seek(0);
        assert!(f.on(&SMessage::BrowserKey("Alt+Shift+F".into())));
        assert_eq!(f.notes.error, None);
        assert_eq!(f.state.playhead, 15);
        assert_eq!(f.state.selected().map(|c| (c.src_in, c.src_out, c.at)), Some((0, 10, 10)));
        assert_eq!((f.state.undo_depth(), f.dirty()), (0, false));
        assert!(f.verb("unload"));
        assert_eq!(KEYS.iter().find(|k| k.0 == "f").map(|k| k.1), Some("size"), "the text f is the size key (SR1312; was asserted no key), not match"); // no input sent
        assert_eq!(KEYS.iter().find(|k| k.0 == "F").map(|k| k.1), Some("track-lock"), "the text F is SR9241's track lock, not match-back"); // SR10223: F was bound after SR9235 (the old assert called it no key)
        assert_eq!(f.state.source, None, "a bare text key does not match");
    }

    /// Refusals land on the message line by name: nothing loaded `match-back: no such source`; a gap `match: no such clip`.
    #[test]
    fn striamatchkeys_refusal_lands_by_name() {
        let mut f = plain();
        assert!(f.on(&SMessage::BrowserKey("Alt+Shift+F".into())));
        assert_eq!(f.notes.error.as_deref(), Some("match-back: no such source"));
        let mut g = plain();
        g.state.seek(22);
        assert!(g.on(&SMessage::BrowserKey("Alt+f".into())));
        assert_eq!(g.notes.error.as_deref(), Some("match: no such clip"));
        assert_eq!(g.state.source, None);
    }

    /// The keys help names both chords with their phrases (not the bare words); `?` stays the last KEYS row.
    #[test]
    fn striamatchkeys_help_rows_name_the_chords() {
        let rows = help_rows();
        for (k, w) in [("Alt+f", "match"), ("Alt+Shift+F", "match-back")] {
            assert!(KEYS.contains(&(k, w)), "{k}");
            let row = rows.iter().find(|r| r.0.split(" / ").any(|x| x == k)).expect("a help row");
            assert_eq!(row.1, help_phrase(w));
            assert_ne!(row.1, w, "{w}: a phrase, not the word");
        }
        // was: assert_eq!(KEYS.last(), Some(&("?", "help")));
        assert_eq!(KEYS.iter().position(|r| *r == ("?", "help")), Some(KEYS.len() - 7)); // SR9837 (b): SR932 / SR9042 / SR9142 / SR9166 lay six export queue rows after ? on the fold
    }
}

// ---- STRIAENTRYUSAGEKERNEL (LEDGER SR9238): the core words' usage rows are timeline_core's one lookup (named tail block) ----
// `ENTRY_USAGE` holds ONLY the face's own words (goto, export, tc, in, out); a word of timeline_core's dispatch (size, kind,
// ease, mark, rtrim, slip, slide, nudge (STRIATCENTRYNUDGE SR9902)) has its row in ONE place, `timeline_core::editor::usage_of`, which `entry_usage` falls back
// to, so the hint, `usage_tail` and `usage_refusal` read it through the one host lookup. The strings are SR9210's consts,
// unchanged. Owed: NLE-ENTRY-USAGE-KERNEL-LINE (no argument word reaches the kernel Player's keys at this cut).

#[cfg(test)]
mod striaentryusagekernel_tests {
    use super::*;
    use timeline_core::editor::usage_of;

    /// No word has a row in both tables; the core words answer through `usage_of`, the face words through `ENTRY_USAGE`;
    /// the refusals read the same rows as before; nothing commits.
    #[test]
    fn striaentryusagekernel_one_table() {
        assert!(ENTRY_USAGE.iter().all(|(v, _)| usage_of(v).is_none()));
        for w in ["size", "kind", "ease", "mark", "rtrim", "slip", "slide"] {
            assert!(usage_of(w).is_some(), "{w}");
            assert_eq!(face_usage(w).as_deref(), usage_of(w), "{w}");
        }
        for w in ["goto", "export", "tc", "in", "out"] {
            assert!(face_usage(w).is_some_and(|u| u.starts_with(w)), "{w}");
        }
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(f.verb("size Z fill"));
        assert_eq!(f.notes.error.take(), Some(format!("size Z fill: {}; usage: {}", EditError::NoSource, timeline_core::editor::SIZE_USAGE)));
        assert!(f.verb("rtrim")); // SR10226: bare `mark` is SR835's marker word (LEDGER SR835); `rtrim` is a core word with no bare form
        assert_eq!(f.notes.error.take(), Some(format!("rtrim: usage: {}", timeline_core::editor::RTRIM_USAGE)));
        assert_eq!(f.state.undo_depth(), 0);
    }
}

// ---- STRIAWITNESSWAITMORE (LEDGER SR9237): the served face's threads, one fn (named tail block) ----
// `serve` made a face served with two statements no fn held (SR997's decode worker, SR9035's threaded scans), so the
// stria-view witness could not run its face as `serve` does. `serve_threads` is that pair; `serve` and the witness's
// `--served` both call it. No lock: face-thread fields and the existing worker.

impl Face {
    /// STRIAWITNESSWAITMORE (SR9237): run this face as `serve` does: heads and peak tables decode on the `Bg` worker
    /// ([`Face::decode_off_thread`]) and normalize scans run on their own thread (`scan.thread`).
    pub fn serve_threads(&mut self) {
        self.decode_off_thread();
        self.scan.thread = true;
    }
}
// ---- STRIAEXPORTPRESETWITNESS (LEDGER SR9234): a preset name the witness can carry (named tail block) ----
// ---- STRIANOTEONE (LEDGER SR9243): one success line, one setter, one clear rule (named tail block) ----
// The face's success line is ONE field, `note` (the laid insert / target lines of SR924 / SR985 and `track-`'s removed line
// of SR856 / SR955): every writer goes through `set_note`, `laid_clear` (the next taken input: a word, a click, a press, a
// bound key; a click twin of a buttons surface's release is not one) is its one clear rule, and `message_text` shows it after
// `last_error`, over a running export's line. The text is still timeline_core's `edit_note` / the `track-` format.
// ---- STRIATRANSITIONALLMORE (LEDGER SR9236): the transition-all / transition-none count note (named tail block) ----
// Both words (now VERBS words, the transport's `All Trans` / `No Trans` buttons) count the selected cuts carrying a
// transition before the word; a success is the face note timeline_core writes (`EditorState::transition_all_note`:
// `transition-all: <n> cuts gained a transition` / `transition-none: <n> cuts lost a transition`); a refusal keeps its
// road (`transition_all_word`'s cut naming; `transition-none: <EditError>`) in `last_error`.

impl Face {
    /// STRIATRANSITIONALLMORE: `transition-all` / `transition-none` and their count note; `None` for any other word.
    pub(super) fn transition_all_note_word(&mut self, v: &str) -> Option<bool> {
        let word = v.split_ascii_whitespace().next()?;
        if !matches!(word, "transition-all" | "transition-none") {
            return None;
        }
        let before = self.state.selected_transitions();
        self.notes.error = None;
        if word == "transition-all" {
            self.transition_all_word(v);
        } else if let Err(e) = self.state.verb(v).unwrap_or(Err(EditError::Transition)) {
            self.notes.error = Some(timeline_core::editor::refusal_note(v, &e));
        }
        if self.notes.error.is_none() {
            self.notes.set(Some(self.state.transition_all_note(word, before)));
        }
        Some(true)
    }
}
// ---- STRIASNAPSHOT (LEDGER SR9239): the snapshot words and their note (named tail block) ----
// `snapshot <name>` / `snapshot-restore <name>` / `snapshots` (typed words) go through timeline_core's ONE verb dispatch
// (`EditorState::snapshot` keeps, no commit; `snapshot_restore` puts back, one commit); a success is the face note
// `snapshot kept: <name>`, `snapshot restored: <name>` or `snapshots: <a, b, ...>` (`snapshots: none`); a refusal reads
// `<the typed word>: <EditError>` in `last_error` (`snapshot-restore nope: no such snapshot`).

impl Face {
    /// STRIASNAPSHOT: a snapshot word through the one dispatch, its result on the note; `None` for any other word.
    pub(super) fn snapshot_word(&mut self, v: &str) -> Option<bool> {
        let word = v.split_ascii_whitespace().next()?;
        if !matches!(word, "snapshot" | "snapshot-restore" | "snapshots" | "snapshot-drop") { // STRIASNAPSHOTFACE (SR9258): `snapshot-drop <name>`
            return None;
        }
        let name = v.trim_start()[word.len()..].trim().to_string();
        match self.state.verb(v).unwrap_or(Err(EditError::Snapshot)) {
            Ok(()) => {
                self.notes.error = None;
                self.notes.set(Some(match word {
                    "snapshot" => format!("snapshot kept: {}", self.snapshot_shown(&name)), // STRIASNAPSHOTPICK (SR9273): a bare keep names its snap-N
                    "snapshot-restore" => format!("snapshot restored: {}", self.snapshot_shown(&name)), // STRIASNAPSHOTPICK (SR9273): a bare restore names the newest
                    "snapshot-drop" => format!("snapshot dropped: {name}"), // STRIASNAPSHOTFACE (SR9258): the drop's note
                    _ if self.state.snapshot_names().is_empty() => "snapshots: none".to_string(),
                    _ => format!("snapshots: {}", self.state.snapshot_names().join(", ")),
                }));
            }
            Err(e) => self.notes.error = Some(format!("{}: {e}", v.trim())),
        }
        Some(true)
    }
}

// ---- STRIABINSORTMORE (LEDGER SR9240): a click on the bin's header cycles its order (named tail block) ----
// The header is painted only on a FREE slot (timeline_core view's `bin_top`), so it steals no source row; a click there is
// the Sort button's word, bare `bin-sort`, through [`Face::verb`]: the next order, ascending, no undo step, not dirty.

// STRIAFACEBINB (LEDGER SR1310): this block's fns moved to timeline_core::face (face/bin.rs); `Face::bin_input` hands it the face's facts and `Face::binned` performs its answer.
// ---- STRIACLIPOFFKERNEL (LEDGER SR9245): one playing view per edit for the play step and the meters (named tail block) ----
// While a clip is off, the play step and the meters render `Timeline::playing` (THE one playing view) from a copy the
// face keeps, rebuilt only when the editor's settled-edit count (`EditorState::edits`) moves; with no clip off they
// render the timeline itself (no copy). `render`'s own `playing()` then borrows (the cached view has no clip off).

/// STRIACLIPOFFKERNEL: the timeline the play step and the meters render (see the block head); `views` counts rebuilds.
pub(super) fn programme<'a>(cache: &'a mut Option<(u64, Timeline)>, views: &mut u64, st: &'a EditorState) -> &'a Timeline {
    if !st.timeline.tracks.iter().any(|t| t.clips.iter().any(|c| c.off)) {
        return &st.timeline;
    }
    if cache.as_ref().map(|c| c.0) != Some(st.edits()) {
        *cache = Some((st.edits(), st.timeline.playing().into_owned()));
        *views += 1;
    }
    match cache {
        Some((_, tl)) => tl,
        None => &st.timeline,
    }
}

impl Face {
    /// STRIACLIPOFFKERNEL: how many times the play step / meters rebuilt their cached playing view.
    pub fn playing_views(&self) -> u64 {
        self.play.views
    }
}
// ---- STRIAPLAYLOOP (LEDGER SR9253): the play loop word and its wrap (named tail block) ----
// `loop` (VERBS, the transport's Loop button) toggles [`Face::looping`]: a view word, no undo step, not dirty, the note
// `loop: on` / `loop: off`. While on, a forward play (`play_tick`, rate > 0) renders up to the out mark (min the end; the
// end when unset) and its ONE stop line wraps to the in mark (or 0) instead of stopping; the re-entered tick finds the
// playhead off where the last render ended and takes the seek-while-playing road (meters reset, ring flush, the same
// device), never a second feed. Rule: a playhead at or past the out mark when play starts wraps at once to the in mark.
// A range with start >= stop (an in mark at or past the end) does not loop: play stops as before. Reverse play never
// loops. Owed: NLE-PLAY-LOOP-KERNEL, -REVERSE, -KEY, -PAINT, -GAPLESS.

impl Face {
    /// STRIAPLAYLOOP: the `loop` word toggles the loop and names it on the note; `None` for any other word.
    pub(super) fn loop_word(&mut self, v: &str) -> Option<bool> {
        if v != "loop" {
            return None;
        }
        self.looping = !self.looping;
        self.notes.error = None;
        self.notes.set(Some(if self.looping { "loop: on" } else { "loop: off" }.to_string()));
        Some(true)
    }
    /// STRIAPLAYLOOP: the loop is on.
    pub fn looping(&self) -> bool {
        self.looping
    }
    /// STRIAPLAYLOOP: the loop range `(start, stop)`: the in mark (or 0) and the out mark (min the end; the end when unset),
    /// each mark read alone.
    pub(super) fn loop_range(&self) -> (i64, i64) {
        let end = self.state.timeline.end();
        let (a, b) = self.state.timeline.marks;
        (a.unwrap_or(0).max(0), b.map_or(end, |b| b.min(end)))
    }
    /// STRIAPLAYLOOP: where a forward played render stops: the loop's stop while looping, else the timeline's end.
    pub(super) fn play_stop(&self) -> i64 {
        if self.rate <= 0 { return if self.looping && self.loop_range().0 < self.loop_range().1 { self.loop_range().0.min(self.state.playhead) } else { 0 }; } // STRIAPLAYLOOPMORE (SR9266): the reverse clamp: the loop start (min the playhead) while looping over a non-empty range, else 0
        if self.looping { self.loop_range().1 } else { self.state.timeline.end() }
    }
    /// STRIAPLAYLOOP: at the play stop line: when looping over a non-empty range, seek to its start and say so (the caller
    /// re-enters `play_tick` there); false otherwise (play stops as before).
    pub(super) fn loop_wrap(&mut self) -> bool {
        if !self.looping {
            return false;
        }
        let (start, stop) = self.loop_range();
        if start >= stop {
            return false;
        }
        self.state.seek(if self.rate > 0 { start } else { stop - 1 }); // STRIAPLAYLOOPMORE (SR9266): reverse wraps to the loop's last frame
        true
    }
}

// ---- STRIACLIPONKERNEL (LEDGER SR9264): the paint's preview reads the one playing view (named tail block) ----
// The paint (no live drag) previews from a video-only copy of `programme` (THE cached playing view), rebuilt only when
// `EditorState::edits` moves, instead of copying the whole timeline on every paint; a live drag's state is a fresh
// `EditorState` whose count collides with the face's, so it keeps `preview`. Same bytes: `programme` is `playing()` of the
// timeline in both of its branches, then the same video retain and the same render. A direct write to the pub
// `timeline` after a paint shows a stale preview until the next edit (edit through the undo road, as `programme`).

/// STRIACLIPONKERNEL: the frame tick `t` shows over `video`, a timeline holding only video tracks and no clip off (the
/// paint's road after its cached copy; SR10142: `frame_in` with the proxy on, as `preview`). `None` when it has no track or nothing sizes a frame there.
pub fn preview_in(video: &Timeline, sources: &Sources, t: i64) -> Result<Option<Still>, RenderError> {
    frame_told(video, sources, t, true).map(|(still, _)| still) // STRIAPROXYSAVEFRAME (SR10142): the one render-a-tick body (file tail), the preview's proxy on
}

/// STRIACLIPONKERNEL: the video-only playing view the paint previews (see the block head); `video_views` counts rebuilds.
/// STRIADRAGPREVIEWCOST (SR9282): `drag` is the live drag and its shown state; the key is `st`'s edits plus the drag's
/// [`drag_key`], so a drag rebuilds the view once per change of the drag, not per paint.
pub(super) fn preview_programme<'a>(cache: &mut Option<(u64, Timeline)>, views: &mut u64, video: &'a mut Option<(u64, Option<DragKey>, Timeline)>, video_views: &mut u64, st: &EditorState, drag: Option<(&Drag, &EditorState)>) -> &'a Timeline {
    let key = (st.edits(), drag.map(|(d, _)| drag_key(d, st)));
    if video.as_ref().map(|c| (c.0, &c.1)) != Some((key.0, &key.1)) {
        let mut v = match drag {
            Some((_, shown)) => shown.timeline.playing().into_owned(),
            None => programme(cache, views, st).clone(),
        };
        v.tracks.retain(|tr| tr.kind == Kind::Video);
        *video = Some((key.0, key.1, v));
        *video_views += 1;
    }
    &video.as_ref().expect("set above").2
}

impl Face {
    /// STRIACLIPONKERNEL: how many times the paint rebuilt its cached video-only playing view.
    pub fn preview_views(&self) -> u64 {
        self.play.video_views
    }
}

// ---- STRIAEXTENDKEYS (LEDGER SR9270): the Ctrl+Alt chords of the ripple extend words (named tail block) ----
// `Ctrl+Alt+y` fires `extend-in-ripple`, `Ctrl+Alt+Shift+Y` `extend-out-ripple` (the GTK surface's BrowserKey spelling:
// Ctrl+ Alt+ Shift+ Meta+ then the keyval name). `toptail_key` names both words, so `Face::key` hands them to `Face::verb`
// and on to timeline_core's ONE dispatch (`EditorState::verb` -> `extend_verb` -> `extend(edge, true)`): one commit, a
// refusal reads `<word>: <EditError>`. AppKit sends these chords as plain text (owed: NLE-EXTEND-RIPPLE-KEYS-MAC).
// ---- STRIAPLAYLOOPMORE (LEDGER SR9266): the loop chord and the reverse wrap (named tail block) ----
// `Alt+p` (a KEYS row, its HELP phrase "loop play between the marks on / off") fires the VERBS word `loop` through
// `Face::verb` (the parent's `loop_word`). A reverse / shuttle-back play (rate <= 0) never enters `play_tick`: `tick` asks
// the parent's `loop_wrap` before the reverse stop line, which for rate <= 0 seeks to the loop's last frame (the out mark
// - 1; the out mark is exclusive, a forward loop never shows it); the reverse nudge is clamped by the parent's `play_stop`
// (its reverse branch: the loop start, min the playhead) so a shuttle-back lands ON the in mark, never below it. Reverse is
// silent (`sync_audio` keeps the device paused unless rate == 1), so its seek road is `EditorState::seek` alone. Rule: a
// reverse play started at or below the in mark wraps at once to the out mark - 1; one started past the out mark plays back
// into the range. Loop off or an empty range: every reverse line behaves as before. No new fn: both are branches of the
// parent's fns. Owed: NLE-PLAY-LOOP-KERNEL, -PAINT, -GAPLESS, NLE-PLAY-LOOP-KEY-MAC (whether AppKit sends `Alt+p` as a key).
// ---- STRIASNAPSHOTPICK (LEDGER SR9273): the note names the version a bare keep / restore chose (named tail block) ----

impl Face {
    /// STRIASNAPSHOTPICK: the typed name, else the newest kept name (a bare keep pushes its `snap-N` last; a restore keeps
    /// the store's order, so the newest is the one it put back).
    fn snapshot_shown(&self, name: &str) -> String {
        if !name.is_empty() {
            return name.to_string();
        }
        self.state.snapshot_newest().map(|n| n.to_string()).unwrap_or_default() // STRIASNAPSHOTNEWESTONE (SR10166): the one newest rule (SR10143's snapshot_newest)
    }
}
// ---- STRIADRAGPREVIEWCOST (LEDGER SR9282): the drag's preview reads the one cached view (named tail block) ----
// A live drag's shown state is a fresh `EditorState` (its edit count collides with the face's), so the one cached
// video-only view (`preview_programme`) is keyed on the drag itself too: the `Drag` with its pixel-only fields
// normalised plus the selection and set `Drag::shown` copies and `Drag::finish` reads, and for a Source drag the loaded source (view's `shown_source`, SR10038). One view per change of the drag.

/// STRIADRAGPREVIEWCOST: the drag's part of the preview key (None in the key: no shown drag).
pub(super) type DragKey = (Drag, Option<(usize, usize)>, Vec<(usize, usize)>, Option<timeline_core::editor::SourceMon>); // STRIADRAGPREVIEWSOURCE (SR10038): the loaded source as `shown` copies it (file tail)

/// STRIADRAGPREVIEWCOST: the key of `d`'s preview over `st`: a pointer move that leaves the delta and the row is the same key.
fn drag_key(d: &Drag, st: &EditorState) -> DragKey {
    (Drag { at: d.origin, guide: None, ..*d }, st.selection, st.set.clone(), view::shown_source(d, st)) // STRIADRAGPREVIEWSOURCE (SR10038): a source change mid source drag is a new key (file tail)
}
// ---- STRIAPLAYAROUND (LEDGER SR9278): the bounded play-around and its return (named tail block) ----
// `play-around` (VERBS, the transport's Around button) plays from AROUND_SECS before the playhead to AROUND_SECS after it
// (clamped to 0 and the programme end) on THE play road (`Face::tick` / `play_tick`, whose stop lines read `play_end`), then
// stops with the playhead put back where it was. A view word: no undo step, the document not dirtied. The note reads
// `play-around: <from tc> .. <to tc>` (`edl::timecode`; the `to` tick is the exclusive bound). Pressing play or the stop key
// clears the bound (play pauses where it is); a seek (no common hook: seen at the next tick as a playhead other than the one
// the last bounded tick left) or a rate change drops it and play goes on unbounded. The word again during a run re-centres
// on the same return tick. Owed: NLE-PLAY-AROUND-KERNEL, NLE-PLAY-AROUND-KEY, NLE-PLAY-AROUND-LEN, NLE-PLAY-AROUND-REVERSE.

/// STRIAPLAYAROUND (SR9278): the pre-roll and the post-roll of `play-around`, in seconds.
pub const AROUND_SECS: i64 = 2;

/// STRIAPLAYAROUND (SR9278): a running play-around: the exclusive tick play stops at, the tick the playhead goes back to,
/// and the playhead the last bounded tick left (a different one at the next tick was sought).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Around {
    pub(super) stop_at: i64,
    return_to: i64,
    expect: i64, pub(super) loop_from: Option<i64>, // STRIAPLAYMARKSLOOP (SR9328): Some(the range start) while `loop-marks` repeats; the settle restarts there (file tail)
}

impl Face {
    /// STRIAPLAYAROUND: the `play-around` word; `None` for any other word.
    pub(super) fn around_word(&mut self, v: &str) -> Option<bool> {
        if around_len(v, 1).is_none() { // STRIAPLAYAROUNDFRAMES (SR9445): the gate reads the word only; STRIAPLAYAROUNDLEN (SR9395): the bare word or `play-around <secs>` (file tail)
            return None;
        }
        let fps = self.state.timeline.fps().unwrap_or(25).max(1); if self.state.timeline.fps().is_none() && v.contains(':') { self.notes.error = Some(around_no_tc(v)); return Some(true); } // STRIAPLAYAROUNDTC (SR9465): a timecode needs a whole frame rate (file tail)
        let (pre, post) = match around_len(v, fps) { Some(Ok(s)) => s, Some(Err(e)) => { self.notes.error = Some(e); return Some(true); } None => return None }; let (pre, post) = (around_ticks(pre, fps), around_ticks(post, fps)); if pre + post == 0 { self.notes.error = Some(around_short(v, fps)); return Some(true); } // STRIAPLAYAROUNDFRAC (SR9426): tenths to the nearest tick, a half up; under one frame both sides refuses (file tail); STRIAPLAYAROUNDASYM (SR9414): the pre- and post-roll; STRIAPLAYAROUNDLEN (SR9395): the length from the word; a bad one refuses and starts nothing (file tail)
        let at = self.around.map_or(self.state.playhead, |a| a.return_to);
        let (from, to) = ((at - pre).max(0), (at + post).min(self.state.timeline.end())); // STRIAPLAYAROUNDASYM (SR9414): each side its own length (file tail)
        if from >= to {
            self.notes.error = Some(format!("play-around: nothing to play around tick {at}"));
            return Some(true);
        }
        self.around_start(from, to, at); // STRIAPLAYMARKS (SR9313): the one start of the bound (file tail)
        self.notes.set(Some(format!("play-around: {} .. {}", timeline_core::edl::timecode(from, fps), timeline_core::edl::timecode(to, fps))));
        Some(true)
    }
    /// STRIAPLAYAROUND: at a tick, before the play step: a changed rate or a playhead moved since the last bounded tick drops
    /// the bound (the return is cancelled; play goes on unbounded).
    pub(super) fn around_watch(&mut self) {
        if self.around.is_some_and(|a| self.rate != 1 || self.state.playhead != a.expect) {
            self.around = None;
        }
    }
    /// STRIAPLAYAROUND: after a tick: still playing, the bound remembers the playhead; stopped, the playhead goes back and the
    /// bound is cleared.
    pub(super) fn around_settle(&mut self) {
        let Some(a) = self.around.as_mut() else { return };
        if self.playing {
            a.expect = self.state.playhead;
            return;
        }
        let back = a.return_to; if self.marks_loop_again() { return; } // STRIAPLAYMARKSLOOP (SR9328): a looping bound restarts at its start instead of returning (file tail)
        self.around = None;
        self.state.seek(back);
    }
    /// STRIAPLAYAROUND: the exclusive tick forward play stops at: the bound's (never past the programme end), else the end.
    pub(super) fn play_end(&self) -> i64 {
        let end = self.state.timeline.end();
        self.around.map_or(end, |a| a.stop_at.min(end))
    }
    /// STRIAPLAYAROUND: the running play-around as `(stop_at, return_to)`; `None` when none runs.
    pub fn around(&self) -> Option<(i64, i64)> {
        self.around.map(|a| (a.stop_at, a.return_to))
    }
}
// ---- STRIAGAINRANGE (LEDGER SR9284): a differing set names its range (named tail block) ----
// When the gains (or the fades) of NLE2c's set differ, `set_words`' differ text is computed by its two callers: the gain
// branch of `audio_line` prints `gain <lo>..<hi> dB on <n> clips`, `fades_words` prints `fade-in <lo..hi>, fade-out <lo..hi>
// on <n> clips`. `range_words` prints each span; a side whose values print the same prints once (`fade-out 2`), and two
// gains that round to one tenth print once too (honest at display precision).


#[cfg(test)]
mod striagainrange_tests {
    use super::*;
    use timeline_core::SourceId;

    #[test]
    fn striagainrange_range_words_and_lines() {
        let clip = |g: i32, fi: i64, fo: i64| Clip { gain_cdb: g, fade_in: fi, fade_out: fo, ..Clip::new(SourceId(0), 0, 10, 0) };
        let num = |v: i64| v.to_string();
        let (a, b, c) = (clip(100, 0, 2), clip(-300, 12, 2), clip(-150, 4, 2));
        assert_eq!(range_words(&[], |k: &Clip| k.fade_in, num), "");
        assert_eq!(range_words(&[a, b, c], |k| k.fade_in, num), "0..12");
        assert_eq!(range_words(&[a, b, c], |k| k.fade_out, num), "2", "an equal side prints once");
        assert_eq!(range_words(&[clip(100, 0, 0), clip(104, 0, 0)], |k| k.gain_cdb, |v| db_words(v).replace(" dB", "")), "+1.0", "rounding to one tenth prints once");
        assert_eq!(audio_line("gain-", &a, &[a, b, c]), "gain -3.0..+1.0 dB on 3 clips");
        assert_eq!(audio_line("gain", &b, &[clip(-600, 0, 0), clip(-150, 0, 0)]), "gain -6.0..-1.5 dB on 2 clips", "a negative-only range");
        assert_eq!(audio_line("fade-in", &a, &[a, b, c]), "fade-in 0..12, fade-out 2 on 3 clips");
        assert_eq!(audio_line("fade-out", &a, &[a, a]), "fade-in 0, fade-out 2 on 2 clips", "an equal set is unchanged");
        assert_eq!(audio_line("gain+", &a, &[a]), "gain +1.0 dB", "a one-clip line is unchanged");
    }
}
// ---- STRIAREPLACEKEYS (LEDGER SR9285): Alt+c fires `replace`, with its help row (named tail block) ----
#[cfg(test)]
mod striareplacekeys_tests {
    use super::*;

    /// B loaded at 3 by Alt+s (match frame on V1's B clip), then V1's A clip selected: Alt+c makes it B 3..13 at 0, ONE
    /// undo step, no message; the help row for `replace` lists Alt+c.
    #[test]
    fn striareplacekeys_alt_c_fires_replace() {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(f.state.select(0, 1).is_ok());
        f.state.seek(13);
        assert!(f.on(&SMessage::BrowserKey("Alt+s".into())));
        assert_eq!(f.state.source.as_ref().map(|m| (m.src, m.at)), Some((timeline_core::SourceId(1), 3)));
        assert!(f.state.select(0, 0).is_ok());
        let depth = f.state.undo_depth();
        assert!(f.on(&SMessage::BrowserKey("Alt+c".into())));
        assert!(f.notes.error.is_none(), "{:?}", f.notes.error);
        let c = f.state.timeline.tracks[0].clips[0];
        assert_eq!((c.src, c.src_in, c.src_out, c.at), (timeline_core::SourceId(1), 3, 13, 0));
        assert_eq!(f.state.undo_depth(), depth + 1);
        let rows = help_rows();
        assert!(rows.iter().any(|(keys, p)| *p == help_phrase("replace") && keys.split(" / ").any(|x| x == "Alt+c")));
        assert_ne!(help_phrase("replace"), "replace", "a phrase, not the word");
    }
}
// ---- STRIACLIPHEALMORE (LEDGER SR9281): the `through` view word and its count note (named tail block) ----
// `through` rides timeline_core's one dispatch (`EditorState::verb` -> `select_through`: every clip on a through edit selected
// through the one selection road, no commit, the document not dirtied); the face names the count on the note road
// (`through edits: <n> clips`, 0 when none, the selection then empty).
impl Face {
    /// STRIACLIPHEALMORE: the `through` word, its count on the note; `None` for any other word.
    pub(super) fn through_word(&mut self, v: &str) -> Option<bool> {
        if v != "through" {
            return None;
        }
        match self.state.verb(v).unwrap_or(Err(EditError::NoClip)) {
            Ok(()) => {
                self.notes.error = None;
                self.notes.set(Some(format!("through edits: {} clips", self.state.set.len())));
            }
            Err(e) => self.notes.error = Some(timeline_core::editor::refusal_note(v, &e)), // NOSEL-VERBS-ALL NV2 (SR1390): the one refusal text (was format!)
        }
        Some(true)
    }
}
// ---- STRIAGOTOSELECTION (LEDGER SR9288): the playhead to the selection and its note (named tail block) ----
// `goto-sel [end|next|prev]` (the bare word is a VERBS word, the transport's `Go Sel` button) goes through timeline_core's
// ONE verb dispatch (`EditorState::goto_selection`, THE one seek: no undo step, not dirty); a success is the face note
// `goto-sel: <HH:MM:SS:FF> (tick <t>)`, a refusal `goto-sel: <EditError>` in `last_error`, a bad word [`GOTO_SEL_USAGE`].

/// STRIAGOTOSELECTION (SR9288): the message of a `goto-sel` with a bad or extra word.
pub const GOTO_SEL_USAGE: &str = "goto-sel: usage: goto-sel [end|next|prev]";

impl Face {
    /// STRIAGOTOSELECTION: a `goto-sel` word through the one seek, the tick as timecode on the note; `None` for any other word.
    pub(super) fn goto_sel_word(&mut self, v: &str) -> Option<bool> {
        let Some(how) = timeline_core::editor::goto_sel_words(v)? else {
            self.notes.error = Some(String::from(GOTO_SEL_USAGE));
            return Some(true);
        };
        match self.state.goto_selection(how) {
            Ok(t) => {
                self.notes.error = None;
                self.notes.set(Some(match self.state.timeline.fps() {
                    Some(fps) => format!("goto-sel: {} (tick {t})", timeline_core::edl::timecode(t, fps)),
                    None => format!("goto-sel: tick {t}"),
                }));
            }
            Err(e) => self.notes.error = Some(format!("goto-sel: {e}")),
        }
        Some(true)
    }
}

// ---- STRIADRAGSHOWNCOST (LEDGER SR9293): the drag's shown state built once per change (named tail block) ----
// `Drag::shown` clones the whole timeline and re-runs the drag's commit; the paint road called it on every paint of a
// live drag (twice per split repaint). The face keeps the state it built in ONE slot beside the drag, keyed on the edit
// count, SR9282's `drag_key` and, for a marquee only, its pointer (its commit reads the rectangle `drag_key` normalises).
// Playhead and zoom are only copied (then clamped by `settle`'s seek) by `shown`, so each read refreshes them the same
// way. The slot is dropped at the first paint with no drag. timeline_core `Drag::shown` is unchanged.

// fold: DRAG-SHOWN-TWO (seat ruling owed): SR936 STRIAPERFDRAGSHOWN already keeps the drag's shown state in ONE
// slot (timeline_core view `DragShown`, which also carries the crop and placement drags); this branch's second slot
// (its DragShown, drag_shown, shown_builds) is not folded in, and paint_role keeps SR936's read.
// SR10228: SR936's slot now skips the rebuild on a seek or a same-delta pointer move for the drags whose preview reads
// neither (timeline_core view.rs `Drag::shown_playhead_free`), so this block's test holds on that one slot.

impl Face {
    /// STRIADRAGSHOWNCOST: how many times the paint built the live drag's shown state (fold: SR936's slot's `replays`).
    pub fn shown_builds(&self) -> u64 {
        self.drag_shown.replays
    }
}

// ---- STRIAPLAYAROUNDMORE (LEDGER SR9294): play-around's optional length and its key (named tail block) ----
// `play-around <seconds>` (a whole number 1 to AROUND_MAX_SECS) plays that many seconds each side of the playhead instead
// of AROUND_SECS, through the one word fn (`Face::around_word`); the bare word is unchanged. Any other length (0, past the
// cap, a sign, not digits, a second argument) is refused by name on the message row and leaves a running play-around and
// the playhead as they are. KEYS `Alt+a` (GTK's name: Alt held fires no text) fires the bare word through `Face::key`'s
// VERBS road; HELP carries its phrase. Owed: NLE-PLAY-AROUND-KEY-APPKIT (AppKit sends no Option chord to the face).

// fold: AROUND_MAX_SECS / around_len are STRIAPLAYAROUNDLEN's (SR9395, the later copy of the same rule; its refusal
// text), kept ONCE.
// ---- STRIATRACKHEIGHT (LEDGER SR9290): the row height view words (named tail block) ----
// `rows-` / `rows+` / `rows0` (VERBS, three transport buttons before help) step the face's `row_step` on timeline_core view's
// `ROW_LADDER` (24 / 40 / 64 px; clamped at the ends, no error). View state only: no `EditorState::verb`, no commit, the
// timeline untouched (not dirty). `Face::layout` applies it through `Layout::with_rows`, so every click, press, hover, drag
// and paint reads the same row height; at the default the layout and every golden are unchanged.

impl Face {
    /// STRIATRACKHEIGHT: the row height this face shows (px).
    pub fn row_h(&self) -> u32 {
        view::ROW_LADDER[self.core.row_step.min(view::ROW_LADDER.len() - 1)]
    }
}

#[cfg(test)]
mod striatrackheight_tests {
    use super::*;

    fn face() -> Face {
        let (tl, src) = synth_fixture();
        Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false)
    }

    /// The three words step 40 -> 64 (clamped) -> 24 (clamped) -> 40 with no undo step, no dirt and no error; a click reads
    /// the tall layout; the default paint is byte-identical after a round trip.
    #[test]
    fn striatrackheight_words_are_view_only() {
        let mut f = face();
        let before = f.paint();
        assert_eq!(f.row_h(), ROW_H);
        assert!(f.verb("rows+"));
        assert!(f.verb("rows+"));
        assert_eq!(f.row_h(), 64);
        assert_eq!((f.layout().row_h, f.layout().tracks_y), (64, 32));
        let (x, y) = f.layout().point(0, 12);
        assert_eq!(Layout::of(320, 160, &f.state).hit(&f.state.timeline, x, y), Hit::Ruler(12), "the default layout has the ruler there");
        assert!(f.on(&SMessage::BrowserClick(x, y, 0)));
        assert_eq!((f.state.selection, f.state.playhead), (Some((0, 1)), 12));
        for _ in 0..3 {
            assert!(f.verb("rows-"));
        }
        assert_eq!(f.row_h(), 24);
        assert!(f.verb("rows0"));
        assert_eq!(f.row_h(), ROW_H);
        assert_eq!((f.state.undo_depth(), f.dirty(), f.notes.error.take()), (0, false, None));
        f.state.deselect();
        f.state.seek(0);
        assert_eq!(f.paint(), before, "the default paint is unchanged");
        println!("striatrackheight: rows+ x2 -> 64, rows- x3 -> 24, rows0 -> {}", f.row_h());
    }

    /// The three words are VERBS, in order, immediately before `help` (the last).
    #[test]
    fn striatrackheight_verbs_before_help() {
        let n = VERBS.len();
        assert_eq!(VERBS.iter().position(|v| *v == "rows-").map(|k| &VERBS[k..k + 3]), Some(&["rows-", "rows+", "rows0"][..])); assert_eq!(VERBS[n - 1], "help"); // STRIATRACKHEIGHTSCROLL (SR9356): found by position (the scroll words now sit before help)
    }
}
// ---- STRIASELECTTRANSITIONS (LEDGER SR9291): the transition step words and their note (named tail block) ----
// `transition-next` / `transition-prev` (VERBS, two transport buttons) go through timeline_core's ONE verb dispatch
// (`EditorState::step_transition`: the one transition selection, the playhead at its cut, no undo step, not dirty); a
// success is the face note `transition: <D|Wnnn>[ from black| to black] <timecode> (<n> ticks) on <V|A><n>`, a refusal
// `<word>: <EditError>` in `last_error` (none on the timeline: `no transition on the timeline`).

impl Face {
    /// STRIASELECTTRANSITIONS: a transition step word through the one dispatch, the pick on the note; `None` for any other word.
    pub(super) fn transition_seek_word(&mut self, v: &str) -> Option<bool> {
        if !matches!(v, "transition-next" | "transition-prev" | "transition-first" | "transition-last") { // STRIATRANSITIONSTEPMORE (SR9310): the edge words write the same note
            return None;
        }
        match self.state.verb(v).unwrap_or(Err(EditError::NoTransition)) {
            Ok(()) => {
                self.notes.error = None;
                self.notes.set(self.transition_seek_line());
            }
            Err(e) => self.notes.error = Some(timeline_core::editor::refusal_note(v, &e)), // NOSEL-VERBS-ALL NV2 (SR1390): the one refusal text (was format!)
        }
        Some(true)
    }
    /// The selected transition's kind, length and track as the note's text; `None` with none selected.
    fn transition_seek_line(&self) -> Option<String> {
        timeline_core::face::notes::transition_seek_line(&self.state) // STRIAFACENOTES (SR1321): timeline_core::face's
    }
}
// ---- STRIATHROUGHMARK (LEDGER SR9299): the `through-marks` view word and its note (named tail block) ----
// `through-marks` (VERBS, the transport's `Thru Marks` button) toggles the face's flag that `paint_role` hands the painter
// through `Layout::with_through_marks`: on, timeline_core's `paint_in` draws a dashed amber tick on every cut where
// `Timeline::through` holds (what a bare `heal` would join). A view word: no `EditorState` call, so no undo step, and the
// timeline is untouched (`dirty` unchanged). The note reads `through marks: on` / `through marks: off`.

impl Face {
    /// STRIATHROUGHMARK (SR9299): `through-marks` toggles the through edits' marks and notes the new state; `None` for any
    /// other word.
    pub(super) fn through_marks_word(&mut self, v: &str) -> Option<bool> {
        if v != "through-marks" {
            return None;
        }
        self.through_marks = !self.through_marks;
        self.notes.error = None;
        self.notes.set(Some(format!("through marks: {}", if self.through_marks { "on" } else { "off" })));
        Some(true)
    }
}
// ---- STRIASELECTSHORT (LEDGER SR9296): the flash-frame view words and their note (named tail block) ----
// `select-short <len>` / `select-gaps-short <len>` (typed words) go through timeline_core's ONE verb dispatch (view
// words: no undo step, not dirty); a success is the face note `select-short: <n> clip(s) shorter than <len>` or
// `select-gaps-short: <len>-tick gap at <start> on <track>` (the gap at the playhead the word moved to); a refusal reads
// `<word>: <EditError>` in `last_error`.

impl Face {
    /// STRIASELECTSHORT: a flash-frame word through the one dispatch, its result on the note; `None` for any other word.
    pub(super) fn short_word(&mut self, v: &str) -> Option<bool> {
        let mut w = v.split_ascii_whitespace();
        let word = w.next()?;
        if !matches!(word, "select-short" | "select-gaps-short") {
            return None;
        }
        match self.state.verb(v).unwrap_or(Err(EditError::NoShort)) {
            Ok(()) => {
                let n = w.next().and_then(|len| self.state.short_len(len).ok()).unwrap_or(0);
                let tl = &self.state.timeline;
                self.notes.error = None;
                self.notes.set(Some(if word == "select-short" {
                    let k = self.state.set.len();
                    format!("select-short: {k} clip{} shorter than {n}", if k == 1 { "" } else { "s" })
                } else {
                    match tl.gap_shorter_from(self.state.playhead - 1, n) {
                        Some((t, start, len)) => format!("select-gaps-short: {len}-tick gap at {start} on {}", tl.track_label(t)),
                        None => format!("select-gaps-short: at {}", self.state.playhead),
                    }
                }));
            }
            Err(e) => self.notes.error = Some(timeline_core::editor::refusal_note(&word, &e)), // NOSEL-VERBS-ALL NV2 (SR1390): the one refusal text (was format!)
        }
        Some(true)
    }
}
// ---- STRIASWAPSYNCKEYS (LEDGER SR9297): the sync swap chords take the key road to `Face::verb` (named tail block) ----
// STRIAFACECORE (LEDGER SR1304): `swap_sync_key` lives in timeline_core::face, read by its `route` (the key road)
// ---- STRIADURATIONFACE (LEDGER SR9302): the duration words and the length note (named tail block) ----
// Bare `duration` (typed) is a READ: the note reads timeline_core's `EditorState::duration_note` (`duration: <ticks>
// (<timecode>)` for one clip, `duration: <lo>..<hi> on <n> clips` for a set); no dispatch, no commit, no dirty. `duration
// <n> [ripple]` and the transport's `duration-` / `duration+` go through THE one dispatch (`EditorState::verb`, one commit)
// and on success the note names the new length; a refusal reads `<word>: <EditError>` in `last_error`.

impl Face {
    /// STRIADURATIONFACE: a duration word, its length on the note; `None` for any other word.
    pub(super) fn duration_word(&mut self, v: &str) -> Option<bool> {
        let word = v.split_ascii_whitespace().next()?;
        if !matches!(word, "duration" | "duration-" | "duration+") {
            return None;
        }
        let r = if v.trim() == "duration" { Ok(()) } else { self.state.verb(v).unwrap_or(Err(EditError::NoClip)) };
        match r.and_then(|()| self.state.duration_note().ok_or(EditError::NoClip)) {
            Ok(n) => {
                self.notes.error = None;
                self.notes.set(Some(n));
            }
            Err(e) => self.notes.error = Some(timeline_core::editor::refusal_note(&word, &e)), // NOSEL-VERBS-ALL NV2 (SR1390): the one refusal text (was format!)
        }
        Some(true)
    }
}
// ---- STRIAGOTOEDIT (LEDGER SR9305): the playhead to the last edit and its note (named tail block) ----
// `goto-edit` (a VERBS word, the transport's `Go Edit` button) goes through timeline_core's `EditorState::goto_edit`
// (THE one seek: no undo step, not dirty); a success is the face note `goto-edit: <HH:MM:SS:FF> (tick <t>)`
// (`goto-edit: tick <t>` without a frame rate), a refusal `goto-edit: <EditError>` in `last_error`.

impl Face {
    /// STRIAGOTOEDIT: the `goto-edit` word through the one seek, the tick as timecode on the note; `None` for any other word.
    pub(super) fn goto_edit_word(&mut self, v: &str) -> Option<bool> {
        if v != "goto-edit" {
            return None;
        }
        let r = self.state.goto_edit();
        self.goto_note("goto-edit", r)
    }
    /// STRIAGOTOEDIT / STRIAGOTOREDO (SR9326 lift): THE note both goto words write: `<word>: <HH:MM:SS:FF> (tick <t>)`
    /// (`<word>: tick <t>` without a frame rate), a refusal `<word>: <EditError>` in `last_error`.
    pub(super) fn goto_note(&mut self, word: &str, r: Result<i64, EditError>) -> Option<bool> {
        match timeline_core::face::notes::goto_said(&self.state.timeline, word, r) { // STRIAFACENOTES (SR1321): timeline_core::face's text
            Said::Note(n) => {
                self.notes.error = None;
                self.notes.set(Some(n));
            }
            Said::Error(e) => self.notes.error = Some(e),
        }
        Some(true)
    }
}

// ---- STRIAPLAYMARKS (LEDGER SR9313): play the marked range once on the one play-around bound (named tail block) ----
// `play-marks` (VERBS, the transport's Play Marks button) plays from the in mark (or 0) to the out mark (or the programme
// end) on THE play road through the parent's ONE bound (`Around`, `play_end`, `around_watch`, `around_settle`), with
// `return_to` = the stop tick: the play road stops AT `stop_at`, so the settle leaves the playhead at the out mark. A view
// word: no undo step, the document not dirtied. The note reads `play-marks: <from tc> .. <to tc>`, and names the whole
// programme when neither mark is set. Play, the stop key, a seek or a rate change cancel it as they cancel play-around.
// Owed: NLE-PLAY-MARKS-KERNEL, NLE-PLAY-MARKS-KEY, NLE-PLAY-MARKS-LOOP.

impl Face {
    /// STRIAPLAYMARKS: THE start of a bounded play (both `play-around` and `play-marks`): the playhead to `from`, the bound
    /// set to stop at `to` and go back to `back`, play forward at rate 1 with the device following.
    fn around_start(&mut self, from: i64, to: i64, back: i64) {
        self.state.seek(from);
        self.around = Some(Around { stop_at: to, return_to: back, expect: self.state.playhead, loop_from: None });
        self.playing = true;
        self.rate = 1;
        self.play.shown = None;
        self.sync_audio();
    }
    /// STRIAPLAYMARKS: the `play-marks` word; `None` for any other word.
    pub(super) fn marks_play_word(&mut self, v: &str) -> Option<bool> {
        if v != "play-marks" && v != "loop-marks" {
            return None;
        }
        let fps = self.state.timeline.fps().unwrap_or(25).max(1);
        let end = self.state.timeline.end();
        let (a, b) = self.state.timeline.marks;
        let (from, to) = (a.unwrap_or(0), b.unwrap_or(end).min(end));
        let tc = |t: i64| timeline_core::edl::timecode(t, fps);
        if from >= to {
            self.notes.error = Some(format!("{v}: nothing to play in {} .. {}", tc(from), tc(to)));
            return Some(true);
        }
        self.around_start(from, to, to); self.marks_loop_arm(v, from); // STRIAPLAYMARKSLOOP (SR9328): `loop-marks` arms the repeat on the same bound (file tail)
        let whole = if (a, b) == (None, None) { " (no marks: the whole programme)" } else { "" };
        self.notes.set(Some(format!("{v}: {} .. {}{whole}", tc(from), tc(to))));
        Some(true)
    }
}

// ---- STRIAGAPWORDSKEYS (LEDGER SR9307): the gap words' buttons, chords and note (named tail block) ----
// `gap-prev` / `gap-next` / `gap-select` / `gap-close` (VERBS, the transport's four buttons; `Alt+Shift+G` / `Alt+g` /
// `Ctrl+Alt+g` on GTK, KEYS) go through timeline_core's ONE verb dispatch (SR9289's words). A success is the face note
// `<word>: gap <start> - <end>` naming the span (`edl::timecode` when the time base is `1/fps`, else the bare tick): for
// `gap-close` the gap it closed (read before), else the gap under the playhead after (the marked gap, the gap stepped to).
// A refusal reads `<word>: <EditError>` in `last_error`.

impl Face {
    /// STRIAGAPWORDSKEYS: a gap word through the one dispatch, its span on the note; `None` for any other word.
    pub(super) fn gap_word(&mut self, v: &str) -> Option<bool> {
        if !matches!(v, "gap-prev" | "gap-next" | "gap-select" | "gap-close" | "gap-close-all" | "gap-close-tracks" | "gap-close-sync") { // STRIAGAPSHORTEST (SR9499): `gap-shortest` too, the word as the parameter; STRIAGAPLONGEST (SR9476): `gap-longest` through the gap words' one dispatch (file tail)
            return None;
        }
        let before = self.state.gap_here(); let n = self.state.gap_count(); let (gn, gm) = self.state.gap_tally(); let sync = self.state.timeline.common_gaps(); let (sn, st) = (sync.len(), sync.iter().map(|(a, b)| b - a).sum::<i64>()); let mk = if v == "gap-close-sync" { self.state.timeline.common_gaps_markers() } else { Ok(0) }; // STRIAGAPCLOSESYNC (SR9375): the spans and ticks `gap-close-sync` will close (file tail); STRIAGAPCLOSETRACKS (SR9351): the gaps and tracks `gap-close-tracks` will close (file tail); STRIAGAPCLOSEALL (SR9329): the gaps `gap-close-all` will close (file tail); STRIAGAPSYNCMARKERS (SR9812): the markers the close moves, or the two that would share a tick (file tail)
        match self.state.verb(v).unwrap_or(Err(EditError::Gap)) {
            Ok(()) => {
                let span = if v == "gap-close" { before } else { self.state.gap_here() };
                let fps = self.state.timeline.fps();
                let at = |t: i64| gaps_at(fps, t); // STRIAGAPSNOTELEN (SR9454): the point-in-time rule, one fn (file tail)
                self.notes.error = None;
                self.notes.set(if v == "gap-close-sync" { Some(format!("{v}: {sn} span{} closed, {st} ticks{}", if sn == 1 { "" } else { "s" }, sync_markers_note(&mk))) } else if v == "gap-close-tracks" { Some(format!("{v}: {gn} gap{} closed on {gm} track{}", if gn == 1 { "" } else { "s" }, if gm == 1 { "" } else { "s" })) } else if v == "gap-close-all" { Some(format!("{v}: {n} gap{} closed", if n == 1 { "" } else { "s" })) } else { span.map(|(a, b)| format!("{v}: gap {} - {}", at(a), at(b))) }); // STRIAGAPCLOSETRACKS (SR9351): the gaps and tracks closed (file tail); STRIAGAPCLOSEALL (SR9329): the count closed (file tail); STRIAGAPCLOSESYNC (SR9375): the spans and ticks closed (file tail); STRIAGAPSYNCMARKERS (SR9812): `, <k> markers moved` when k > 0 (file tail)
            }
            Err(e) => self.notes.error = Some(self.link_split_text(v, e).unwrap_or_else(|| self.gap_sync_error(v, &e, &mk))), // STRIAGAPTRACKSLINK (SR9813): a LinkSplit refusal names the clip (file tail); STRIAGAPSYNCMARKERS (SR9812): the two markers that would share a tick, else `<word>: <EditError>` (file tail)
        }
        Some(true)
    }
}
// ---- STRIAUNDOCOUNT (LEDGER SR9311): undo / redo say where the history stands (named tail block) ----
// NLE-UNDO-STATUS. A bare `undo` / `redo` (button, typed word or key) whose stack is empty is refused by name on the
// message row (`undo: nothing to undo` / `redo: nothing to redo`, SR934's text) and nothing moves; otherwise it runs
// timeline_core's ONE dispatch and the face note reads `<word>: <n> back, <m> forward` (the two stacks' depths after the
// step). `undo <n>` / `redo <n>` are not taken here. A bare `undo` / `redo` that stepped then runs SR9196's `seq_follow` (fold3 r6).

impl Face {
    /// STRIAUNDOCOUNT: a bare undo / redo word (and SR9330's `undo-all` / `redo-all`), refused by name on an empty stack,
    /// else its depths on the note; a bare `undo` / `redo` that stepped then runs SR9196's `seq_follow` (fold3 r6: the one
    /// road for both rows, `sequndo_verb` is no longer reached); `None` for any other word.
    pub(super) fn undo_count_word(&mut self, v: &str) -> Option<bool> {
        let (word, depth) = match v {
            "undo" | "undo-all" => (v, self.state.undo_depth()), // STRIAUNDOALL (SR9330): and the whole-stack word
            "redo" | "redo-all" => (v, self.state.redo_depth()), // STRIAUNDOALL (SR9330): and the whole-stack word
            _ => return None,
        };
        if depth == 0 {
            self.notes.error = Some(format!("{word}: nothing to {}", &word[..4])); // STRIAUNDOALL (SR9330): the stack's name (`undo-all: nothing to undo`)
            return Some(true);
        }
        let before = (word == "undo" || word == "redo").then(|| self.state.timeline.sources.clone()); // fold3 r6 (SR9311 x SR9196): the reels before the swap, for SR9196's follow; fold3 r7: taken for the two words that follow only, none for `undo-all` / `redo-all`
        if let Some(Err(e)) = self.state.verb(word) {
            self.notes.error = Some(timeline_core::editor::refusal_note(&word, &e)); // NOSEL-VERBS-ALL NV2 (SR1390): the one refusal text (was format!)
            return Some(true);
        }
        self.notes.error = None;
        self.notes.set(Some(format!("{word}: {}", self.depths_text()))); // STRIAUNDOSTATUSJUMP (SR9934): the depth words from ONE fn (file tail)
        if let Some(before) = before { self.seq_follow(&before, word); } // fold3 r6 (SR9311 x SR9196): STRIASEQRELINKUNDO's follow after the one step; its refusal rides `last_error`, the note keeps the depths
        Some(true)
    }
}
// ---- STRIAMATCHATTRSNOTE (LEDGER SR9314): the match-attrs note on the face's note road (named tail block) ----
// `match-attrs [gain|fades|opacity]` goes through timeline_core's ONE verb dispatch (one commit, none when unchanged); a
// success puts the text timeline_core writes (`EditorState::match_attrs_note`: `match-attrs: gain, fades, opacity onto 3
// clips`) on [`Face::note`], also when nothing changed; a refusal reads `<word>: <EditError>` in `last_error`, as before.

impl Face {
    /// STRIAMATCHATTRSNOTE: the `match-attrs` word through the one dispatch, its note on the note road; `None` for any other word.
    pub(super) fn match_attrs_word(&mut self, v: &str) -> Option<bool> {
        if !matches!(v.split_ascii_whitespace().next(), Some("match-attrs" | "reset-attrs" | "attrs-copy" | "attrs-paste" | "attrs" | "select-same-attrs")) { // STRIASELECTSAMEATTRS (SR9480): the select word too; STRIAATTRSSHOW (SR9403): the values view word too; STRIAATTRSCLIP (SR9358): the attrs clipboard words too; STRIARESETATTRSNOTE (SR9331): `reset-attrs` too
            return None;
        }
        match self.state.verb(v).unwrap_or(Err(EditError::Match)) {
            Ok(()) => {
                self.notes.error = None;
                self.notes.set(self.state.match_attrs_note(v).or_else(|| self.state.reset_attrs_note(v)).or_else(|| self.state.attrs_clip_note(v)).or_else(|| self.select_same_note(v))); // STRIASELECTSAMEATTRS (SR9480): the count note (file tail); STRIAATTRSCLIP (SR9358): the copy / paste note (timeline_core tail); STRIARESETATTRSNOTE (SR9331): the reset note (timeline_core tail)
            }
            Err(e) => self.notes.error = Some(timeline_core::editor::refusal_note(v, &e)), // NOSEL-VERBS-ALL NV2 (SR1390): the one refusal text (was format!)
        }
        Some(true)
    }
}
// ---- STRIATRACKHEIGHTMORE (LEDGER SR9308): the row height chords (named tail block) ----
// `Ctrl+Alt+minus` / `Ctrl+Alt+equal` / `Ctrl+Alt+0` (KEYS, GTK's chord names) send SR9290's `rows-` / `rows+` / `rows0`: VERBS
// words, so `Face::key` hands them to `Face::verb` (view state only: no undo step, not dirty). The help names them (HELP).
// The clip label's place on a short row is timeline_core view's `Layout::label_baseline`.
// STRIATRACKHEIGHTFIT (LEDGER SR9332): `Labels::width` hands the view `TextStyle::width`, so a label a widget rises into moves to the columns it leaves.

#[cfg(test)]
mod striatrackheightmore_tests {
    use super::*;

    /// The chords step 40 -> 64 (clamped) -> 24 (clamped) -> 40 with no undo step and no dirt; as text they are not taken;
    /// each chord is in its word's help row with the word's phrase.
    #[test]
    fn striatrackheightmore_chords_step_the_rows() {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let key = |f: &mut Face, k: &str| f.on(&SMessage::BrowserKey(k.into()));
        assert!(key(&mut f, "Ctrl+Alt+equal"));
        assert!(key(&mut f, "Ctrl+Alt+equal"));
        assert_eq!(f.row_h(), 64);
        for _ in 0..3 {
            assert!(key(&mut f, "Ctrl+Alt+minus"));
        }
        assert_eq!(f.row_h(), 24);
        assert!(key(&mut f, "Ctrl+Alt+0"));
        assert_eq!(f.row_h(), ROW_H);
        assert!(!f.on(&SMessage::BrowserText("Ctrl+Alt+0".into())), "a named chord is read from BrowserKey only");
        assert_eq!((f.state.undo_depth(), f.dirty(), f.notes.error.take()), (0, false, None));
        let rows = help_rows();
        for (k, w) in [("Ctrl+Alt+minus", "rows-"), ("Ctrl+Alt+equal", "rows+"), ("Ctrl+Alt+0", "rows0")] {
            assert!(KEYS.contains(&(k, w)), "{k}");
            let row = rows.iter().find(|r| r.0.split(" / ").any(|x| x == k)).expect("a help row");
            assert_eq!(row.1, help_phrase(w));
            assert_ne!(row.1, w, "{w}: a phrase, not the word");
        }
        println!("striatrackheightmore: chords + + - - - 0 -> {} px, help rows named", f.row_h());
    }
}
// ---- STRIASOURCEUSED (LEDGER SR9316): `used [all]`, the clips that play the selection's source range (named tail block) ----
// A view word (no undo step, not dirty): timeline_core's `EditorState::used` selects every clip on every track whose
// source range overlaps the primary's (`used all`: every clip of its source) through the one selection road and keeps the
// primary. A success is the face note `used: <n> clips of <reel> overlap <in>..<out>` / `used all: <n> clips of <reel>`;
// a clip alone in its use says so and keeps the selection; nothing selected is `last_error` `used: no clip selected`;
// any other `used <x>` is the usage line.
impl Face {
}
// ---- STRIATRANSITIONSTEPMORE (LEDGER SR9310): the `transitions` note and the one transition kind label (named tail block) ----
// `transitions` (VERBS, a transport button) is a view word: it reads timeline_core's ONE order
// (`EditorState::transitions_in_order`) and writes the face note `transitions: <n> (<k> D, <k> Wnnn, ...)` (D first, then
// the wipes by code ascending), none: `transitions: none`. No undo step, not dirty. `transition_kind_label` is the
// `D` / `Wnnn` label (the step note's too), read from `timeline_core::edl::kind_code` (SR9883).


impl Face {
    /// The note's text: the total and each kind's count, D first, then the wipes by code ascending.
    pub fn transitions_line(&self) -> String {
        timeline_core::face::notes::transitions_line(&self.state) // STRIAFACENOTES (SR1321): timeline_core::face's
    }
}
// ---- STRIAMARKSNUDGE (LEDGER SR9312): the marks step words and their timecode note (named tail block) ----
// `in-` / `in+` / `out-` / `out+` / `marks-here` (VERBS, five transport buttons) go through timeline_core's ONE verb
// dispatch (`EditorState::step_mark` / `marks_here`, one commit each); a success is the face note `marks: <in> .. <out>`,
// each mark as `HH:MM:SS:FF` when the time base is `1/fps` (`Timeline::fps`), else the bare tick, an unset mark `unset`;
// a refusal reads `<word>: <EditError>` in `last_error`.

impl Face {
    /// STRIAMARKSNUDGE: a marks step word through the one dispatch, the marks on the note; `None` for any other word.
    pub(super) fn marks_step_word(&mut self, v: &str) -> Option<bool> {
        if !matches!(v, "in-" | "in+" | "out-" | "out+" | "marks-here" | "in--" | "in++" | "out--" | "out++" | "marks-all" | "goto-in" | "goto-out") { // STRIAMARKSGOTO (SR9388): the playhead to an export mark; STRIAMARKSALL (SR9352): the whole-programme marks; STRIAMARKSNUDGETEN (SR9338): the ten-frame steps
            return None;
        }
        match self.state.verb(v).unwrap_or(Err(EditError::NoClip)) {
            Ok(()) => {
                self.notes.error = None;
                self.notes.set(Some(marks_note(self.state.timeline.marks, self.state.timeline.fps()))); if v.starts_with("goto-") { self.notes.set(Some(goto_mark_note(v, self.state.timeline.marks, self.state.playhead, self.state.timeline.fps()))); } // STRIAMARKSGOTO (SR9388): the goto words note the tick (file tail)
            }
            Err(e) => self.notes.error = Some(timeline_core::editor::refusal_note(v, &e)), // NOSEL-VERBS-ALL NV2 (SR1390): the one refusal text (was format!)
        }
        Some(true)
    }
}


// ---- STRIAMARKSGOTO (LEDGER SR9388): the goto-mark words' note and the one mark text rule (named tail block) ----
// `goto-in` / `goto-out` (VERBS, the Go In / Go Out buttons) go through the parent's `marks_step_word` and timeline_core's
// `EditorState::goto_mark` (the one seek: no commit, not dirty); a success is the note `<word>: <tc>`, the playhead by
// [`mark_text`] (the rule `marks_note` uses, lifted here); a mark past the programme end seeks to the end and the note adds
// ` (the mark <tc> is past the programme end)`. An unset mark reads `<word>: that mark is not set` in `last_error`.


// ---- STRIAGOTOREDO (LEDGER SR9326): the playhead to where the next redo changes the timeline (named tail block) ----
// `goto-redo` (a VERBS word, the transport's `Go Redo` button) goes through timeline_core's `EditorState::goto_redo`
// (THE one seek: no undo step, not dirty) and writes the goto note through the parent's `goto_note`.

impl Face {
    /// STRIAGOTOREDO: the `goto-redo` word through the one seek, the tick on the shared goto note; `None` for any other word.
    pub(super) fn goto_redo_word(&mut self, v: &str) -> Option<bool> {
        if v != "goto-redo" {
            return None;
        }
        let r = self.state.goto_redo();
        self.goto_note("goto-redo", r)
    }
}
// ---- STRIAPLAYMARKSLOOP (LEDGER SR9328): loop the marked range on the one play-around bound (named tail block) ----
// `loop-marks` (VERBS, the transport's Loop Marks button) is the parent's `marks_play_word` (the same range: the in mark or 0
// to the out mark or the end; the same refusal and note, worded `loop-marks: <tc> .. <tc>`) with ONE field armed on the
// parent's ONE bound: `Around.loop_from`. Every stop of a bounded play passes through `around_settle`; with the field set it
// restarts through the parent's `around_start` instead of the return. Play, the stop key, a seek or a rate change cancel it
// through the parent's lines (`around = None` / `around_watch`); `play-around` and `play-marks` build the bound with the
// field `None`, so they stay one-shot. A view word: no undo step, the document not dirtied.
// Owed: NLE-PLAY-MARKS-LOOP-KEY, NLE-PLAY-MARKS-LOOP-KERNEL, NLE-PLAY-MARKS-LOOP-PAINT.

impl Face {
    /// STRIAPLAYMARKSLOOP: after `marks_play_word` started the bound: the word `loop-marks` arms the repeat from `from`.
    fn marks_loop_arm(&mut self, v: &str, from: i64) {
        if v != "loop-marks" {
            return;
        }
        if let Some(a) = self.around.as_mut() {
            a.loop_from = Some(from);
        }
    }
    /// STRIAPLAYMARKSLOOP: at a stop of the bound (from `around_settle`): a looping bound whose start is still before its stop
    /// restarts there through `around_start` and is re-armed (true); anything else is the parent's return (false).
    fn marks_loop_again(&mut self) -> bool {
        let end = self.state.timeline.end();
        let Some(a) = self.around else { return false };
        let Some(from) = a.loop_from.filter(|&f| f < a.stop_at.min(end)) else { return false };
        self.around_start(from, a.stop_at, a.return_to);
        self.marks_loop_arm("loop-marks", from);
        true
    }
    /// STRIAPLAYMARKSLOOP: true while `loop-marks` repeats the marked range.
    pub fn marks_looping(&self) -> bool {
        self.around.is_some_and(|a| a.loop_from.is_some())
    }
}

// ---- STRIASOURCEUNUSED (LEDGER SR9334): `unused`, the reels no clip plays (named tail block) ----
// A view word (no undo step, not dirty, the selection kept): timeline_core's `Timeline::unused_sources` lists the sources
// no clip plays, in source order. The face note names at most four reels: `unused: 1 reel: <a>` / `unused: <n> reels:
// <a>, <b>, ..` (`, ..` past four), or `unused: every reel is used`; any `unused <x>` is the usage line.
impl Face {
}

// ---- STRIAGAPCLOSEALL (LEDGER SR9329): gap-close-all on the transport (named tail block) ----
// `gap-close-all` (VERBS, the transport's `Close Gaps` button; `Ctrl+Alt+7` on GTK, STRIAGAPCLOSEKEYS SR9391) goes through the parent
// `gap_word` (one word list, the one dispatch): every gap of the gap words' track closed in ONE undo step, the note
// `gap-close-all: <n> gaps closed` (`1 gap closed`), the count read before the close; a refusal reads
// `gap-close-all: <EditError>` in `last_error`. No new fn.
