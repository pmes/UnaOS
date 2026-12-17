// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Stria — face (a part of `nle_face`). STRIA-FACE-FILE-CAP (LEDGER SR1549): nle_face.rs lines 18173-19262,
//! the blocks STRIASEQFACEDIALOGSCAN to STRIAPROXYWATCHLENGTH, moved whole.

use super::*;

// ---- STRIASEQFACEDIALOGSCAN (LEDGER SR10014): the Seq File press offers the folder's numbered runs (named tail block) ----
// SR9961's row owed offering the folder's numbered runs (NLE-SEQ-FACE-DIALOG-SCAN, BUILT here). With a document folder the
// press opens the entry line holding `seq <reel> <folder>/<stem>%0<w>d<suffix>` (`%d` at width 0) for the folder's first
// run (timeline_core `seq::dir_runs`: byte order of the stem, then the suffix; the largest run is not first), so Return
// imports it as is through SR9122's unchanged `seq`. A press again while the line holds run i's offer offers run i + 1,
// wrapping. No run, or no document: the line is SR9961's, byte for byte. A view word still: nothing is committed.
// While a run is offered the open entry line wins the message row; the run's place, the counts and the press-again cycle
// show on the dim entry hint after it (NLE-SEQ-FACE-DIALOG-SCAN-COUNT, BUILT by STRIASEQFACEDIALOGSCANCOUNT SR10032).
// The folder reader is nle's `dir_names`, the walk add_sequence reads too (NLE-SEQ-DIR-NAMES-LIFT, BUILT by STRIASEQDIRNAMES SR10171). No lock: face-thread fields.

/// STRIASEQFACEDIALOGSCAN (SR10014): a run's pattern as the `seq` word reads it: `<stem>%0<width>d<suffix>`, `%d` at width 0.
fn seq_run_pattern(stem: &str, width: usize, suffix: &str) -> String {
    if width == 0 {
        format!("{stem}%d{suffix}")
    } else {
        format!("{stem}%0{width}d{suffix}")
    }
}

impl Face {
    /// STRIASEQFACEDIALOGSCAN (SR10014): the pattern the Seq File press offers for `dir`: the run after the one the open
    /// entry line holds as `seq <reel> <dir>/<pattern>` (wrapping), else the first run; `None` when `dir` holds no run. With the run's index, the run count and the run's file count (STRIASEQFACEDIALOGSCANCOUNT SR10032).
    pub(super) fn seq_scan_offer(&self, dir: &std::path::Path, reel: &str) -> Option<(String, usize, usize, u64)> {
        let names: Vec<String> = crate::nle::dir_names(dir).map(|n| n.collect()).unwrap_or_default(); // STRIASEQDIRNAMES (SR10171): nle's one walk; an unreadable folder offers nothing
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        let pats: Vec<(String, u64)> = timeline_core::seq::dir_runs(&refs).iter().map(|r| (seq_run_pattern(&r.0, r.1, &r.2), r.3)).collect(); // STRIASEQFACEDIALOGSCANCOUNT (SR10032): each pattern with its file count
        if pats.is_empty() {
            return None;
        }
        let base = format!("seq {reel} {}/", dir.display());
        let shown = self.entry.text.as_deref().and_then(|e| e.strip_prefix(base.as_str())).and_then(|p| pats.iter().position(|q| q.0 == p)); // STRIASEQFACEDIALOGSCANCOUNT (SR10032): the pattern of the pair
        let i = shown.map_or(0, |k| (k + 1) % pats.len());
        Some((pats[i].0.clone(), i, pats.len(), pats[i].1)) // STRIASEQFACEDIALOGSCANCOUNT (SR10032): the index, run count and file count for the hint
    }
}

#[cfg(test)]
mod striaseqfacedialogscan_tests {
    use super::*;

    /// A run's pattern is spelt as the `seq` word reads it: `%0<w>d` padded, `%d` at width 0, the stem may be empty.
    #[test]
    fn striaseqfacedialogscan_pattern_spelling() {
        assert_eq!(seq_run_pattern("frame_", 4, ".png"), "frame_%04d.png");
        assert_eq!(seq_run_pattern("shot", 0, ".jpg"), "shot%d.jpg");
        assert_eq!(seq_run_pattern("", 4, ".PNG"), "%04d.PNG");
    }
}

// ---- STRIASEQFACEDIALOGSCANCOUNT (LEDGER SR10032): the offered run's count on the entry hint (named tail block) ----
// SR10014's row owed showing the run count and the press-again cycle while a run is offered (NLE-SEQ-FACE-DIALOG-SCAN-COUNT,
// BUILT here). The open entry line wins the message row, and for the offered `seq` line STRIAENTRYHINT's dim hint was empty,
// so the note paints there, after the typed line on the same row: `run <i> of <n> runs, <f> files; Seq File again: the next`
// (`1 run, <f> files` for a single run, where a press again re-offers it). The press keeps (the line it opened, the run's
// index, the run count, the run's file count) in `EntryEd.seq_offer`; the note stands only while the entry holds exactly that
// line, so a typed char, BackSpace, Tab or a recall falls back to SR9193's hint, and nothing paints with the entry closed:
// every picture with the entry closed is byte-identical. A view note: no undo step, the document clean, last_error untouched.
// On a narrow row a long folder path pushes the hint to an ellipsis or off the row, so the count can still be hidden (kept
// owed NLE-ENTRY-HINT-ELIDE). No lock: face-thread fields.



impl Face {
    /// STRIASEQFACEDIALOGSCANCOUNT (SR10032): keep the offer the Seq File press just opened (the entry line as it stands, with
    /// `at` = (index, run count, file count)); `None` clears it.
    pub(super) fn seq_offer_keep(&mut self, at: Option<(usize, usize, u64)>) {
        let line = self.entry.text.clone().unwrap_or_default();
        self.seq_offer = at.map(|(i, n, f)| (line, i, n, f));
    }
}

#[cfg(test)]
mod striaseqfacedialogscancount_tests {
    use super::*;

    /// The note names the run's place, both counts (pluralised) and the button; one run has no cycle phrase.
    #[test]
    fn striaseqfacedialogscancount_text() {
        assert_eq!(seq_offer_text(0, 2, 3), "run 1 of 2 runs, 3 files; Seq File again: the next");
        assert_eq!(seq_offer_text(1, 3, 1), "run 2 of 3 runs, 1 file; Seq File again: the next");
        assert_eq!(seq_offer_text(0, 1, 3), "1 run, 3 files");
        assert!(seq_offer_text(0, 2, 2).ends_with(SEQ_OFFER_AGAIN));
    }

    /// The hint shows the note only while the entry holds the kept line: a typed char falls back (None for a seq line),
    /// closed is None; nothing commits.
    #[test]
    fn striaseqfacedialogscancount_hint_only_on_the_offered_line() {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        f.entry.text = Some(String::from("seq SEQ1 /d/frame_%04d.png"));
        f.seq_offer_keep(Some((0, 2, 3)));
        assert_eq!(f.entry_hint().as_deref(), Some("run 1 of 2 runs, 3 files; Seq File again: the next"));
        f.entry.text = Some(String::from("seq SEQ1 /d/frame_%04d.pngx"));
        assert_eq!(f.entry_hint(), None);
        f.entry.text = None;
        assert_eq!(f.entry_hint(), None);
        f.entry.text = Some(String::from("seq SEQ1 /d/frame_%04d.png"));
        f.seq_offer_keep(None);
        assert_eq!(f.entry_hint(), None);
        assert_eq!(f.state.undo_depth(), 0);
    }
}

// ---- STRIAGRADESLIDER (LEDGER SR9986): the armed grade slider (named tail block) ----
// NLE-GRADE-SLIDER: `grade-slider` (a VERBS word, its `Grade Slider` button) arms the face's grade slider on one grade
// value: bare it cycles off -> bright -> contrast -> sat -> off; `grade-slider bright|contrast|sat|off` sets it. It is
// view-only (no commit, no undo step, the document stays clean); the note says `grade-slider: <value>`. While armed, a
// press (no Shift / Ctrl / Super) on the SELECTED VIDEO clip's body between its trim handles begins timeline_core's
// `view::GradeDrag` instead of a move: while the tool is armed a body press on the selected video clip no longer moves
// it. The pointer's x steps that value (clamped to the grade range); the preview shows the clip at the reached grade
// (`paint_role`'s `shown` chain); the note reads `grade-slider: bright <b> contrast <c> sat <s> ..` while held and
// without ` ..` after the release's ONE commit (`GradeDrag::finish`: one undo step; a set moves each video member by the
// primary's delta). A release that moved nothing is the click it always was. A refusal is `drag: <EditError>` in
// `last_error`. The arm stays on until `grade-slider off`. Every other press is unchanged.





impl Face {
    /// STRIAGRADESLIDER (SR9986): a move while a grade slider drag is live (`face::drag_move`'s `Grade`): the note reads the
    /// reached grade with ` ..` when it changed (the repaint).
    pub(super) fn grade_slider_live(&mut self, g: Option<timeline_core::Grade>) -> bool {
        let Some(g) = g else { return false };
        self.notes.set(Some(timeline_core::face::notes::grade_slider_live(g))); // STRIAFACENOTES (SR1320): timeline_core::face's live line
        true
    }
    /// STRIAGRADESLIDER (SR9986): the note of a moved grade slider drag's ONE commit (`face::release`'s `Graded`), or
    /// `drag: <EditError>` (the drag note flag is the core's).
    pub(super) fn grade_slider_note(&mut self, g: timeline_core::Grade, r: Result<(), EditError>) -> bool {
        match r {
            Ok(()) => {
                self.notes.error = None;
                self.notes.set(Some(timeline_core::face::notes::grade_slider_line(g))); // STRIAFACENOTES (SR1320): timeline_core::face's text
            }
            Err(e) => self.notes.error = Some(timeline_core::editor::drag_refusal_note(&e)),
        }
        true
    }
}
// ---- STRIADRAGPREVIEWSOURCE (LEDGER SR10038): a source change during a source drag rebuilds the preview picture (named tail block) ----
// timeline_core editor.rs `load_source_at` (reached by Alt+s `source`, Alt+f `match` and `source <reel>`) writes the loaded
// source without `settle`, so `st.edits()` and SR9282's `drag_key` stayed equal mid source drag and `preview_programme` showed
// the cached picture of the OLD reel's drop while the tracks band replayed (SR10027). `DragKey` now holds the loaded source
// as `Drag::shown` copies it (view's `shown_source`, the one copy rule; `None` for every other drag). Cost, as a fact: a moved
// source playhead during a source drag rebuilds the view once per step. No new fn.
// ---- STRIACROPDRAGHANDLES (LEDGER SR9984): the crop handles on the preview picture (named tail block) ----
// NLE-CROP-DRAG-HANDLES on the face: `paint_role`'s paint line hands [`Face::crop_hover`] to timeline_core's
// `view::paint_crop_hover`: the crop drag a press at THE pointer would begin (`view::CropDrag::hover`, the press rule
// `crop_drag_on` runs, over the painted state, the layout the press reads and the preview still's size), the pointer being
// SR9107's `pointer` on one Surface and SR9126's `xform_at` on the split preview Surface. `Face::hover`'s first line compares
// [`Face::hover_key`] and `xform_split_pointer` compares [`Face::preview_key`] before and after a move (the placement corner
// and the crop grab together), so a bare move repaints only when one changed. Nothing on the tracks Surface, under the
// help, or with a crop or placement drag live (the drag paints itself). A placed clip's picture edge shows crop handles too:
// the press there is the crop drag's (`crop_drag_on` runs before `xform_drag_on`). Read-only: no undo step, no dirty.

impl Face {
    /// STRIACROPDRAGHANDLES (SR9984): the crop grab shown on `role`'s paint of `st` over layout `l` (STRIAFACEBINC, LEDGER
    /// SR1311: timeline_core::face's `crop_hover`).
    pub(super) fn crop_hover(&self, st: &EditorState, l: Layout, role: Role) -> Option<view::CropDrag> {
        timeline_core::face::crop_hover(&self.core, st, l, role, self.help.shown, self.still_size())
    }
    /// STRIACROPDRAGHANDLES (SR9984): what the pointer's Surface lights now: the placement corner and the crop grab
    /// (STRIAFACEBINC, LEDGER SR1311: timeline_core::face's `lit`).
    pub(super) fn hover_key(&self) -> (Option<u8>, u8) {
        let mut none = |_: &EditorState| None;
        timeline_core::face::lit(&self.core, &self.state, &self.preview_at(&mut none), self.pointer_role())
    }
}
// ---- STRIACROPHOVERCURSOR (LEDGER SR9971): the crop grab's cursor on the bus (named tail block) ----
// NLE-CROP-HOVER-CURSOR on the face: [`Face::xform_cursor_now`] names the crop grab in the press order `Face::on` runs
// (`crop_drag_on` before `xform_drag_on`): a live crop drag names its own grab, and before the placement's press rule the
// crop drag a press at the pointer would begin ([`Face::crop_hover`], SR9984's `view::CropDrag::begin` at `pointer` /
// `xform_at`) is named by `view::CropDrag::cursor` (an edge `ew-resize` / `ns-resize`, a corner its diagonal, a cropped
// rect's inside `move`). `cursor_changed` and `serve` fire it unchanged. Nothing is painted, edited or dirtied. A placed
// clip's handle within the crop grab of the picture's edge names the crop's cursor, because the press there crops
// (NLE-CROP-XFORM-ORDER is Peter's question: if the placement goes first, this order moves with it). The kernel Player
// has no crop drag and fires no cursor.
// ---- STRIATRACKGAINDRAG (LEDGER SR9987): the track gain badge drag's note (named tail block) ----
// timeline_core's `DragKind::TrackGain` (begun by `Drag::begin_track_gain` through `press_track_gain`, SR10043, committed by the generic
// `Drag::finish`) words itself through `drag_note_text`'s one arm, `Drag::track_gain_note`: the live line
// `track-gain: A1 -3.0 dB ..` while held, the same line as the note after the release. The face adds no fn.

#[cfg(test)]
mod striatrackgaindrag_tests {
    use super::*;

    /// M3: A1 at -6 dB; a press on its badge, 6 px up and the release set -3 dB in ONE undo step with the note
    /// `track-gain: A1 -3.0 dB` (live with ` ..` before the release); a still click on the badge leaves the gain.
    #[test]
    fn striatrackgaindrag_face_drag_sets_gain_and_note() {
        let (tl, src) = synth_fixture();
        let tl = tl.set_track_gain(1, -600).unwrap();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let (x, y) = (4.0, face.layout().row_y(1) as f64 + 4.0);
        face.on(&SMessage::BrowserButton { down: true, x, y, mods: 0, surface: 0 });
        assert_eq!(face.dragging().map(|d| d.kind), Some(DragKind::TrackGain));
        face.on(&SMessage::BrowserMouseMove(x, y - 6.0, 0));
        assert_eq!(face.notes.note.as_deref(), Some("track-gain: A1 -3.0 dB .."));
        assert_eq!((face.state.timeline.tracks[1].gain_cdb, face.state.undo_depth()), (-600, 0), "nothing committed yet");
        face.on(&SMessage::BrowserButton { down: false, x, y: y - 6.0, mods: 0, surface: 0 });
        assert_eq!((face.state.timeline.tracks[1].gain_cdb, face.state.undo_depth()), (-300, 1));
        assert_eq!(face.notes.note.as_deref(), Some("track-gain: A1 -3.0 dB"));
        face.on(&SMessage::BrowserButton { down: true, x, y, mods: 0, surface: 0 });
        face.on(&SMessage::BrowserButton { down: false, x, y, mods: 0, surface: 0 });
        assert_eq!((face.state.timeline.tracks[1].gain_cdb, face.state.undo_depth()), (-300, 1), "a still click sets nothing");
    }
}
// ---- STRIATRACKGAINDRAGHOSTORDER (LEDGER SR10043): the badge press first on the host (named tail block) ----
// NLE-TRACK-GAIN-DRAG-HOSTORDER. With the header column off the gain badge sits on the lane, so before this a plain press
// on it went to whichever earlier begin of `Face::press` lay under it: the selected audio clip's envelope line, the selected
// video clip's opacity curve, a transition widget at the 24 px row (and a latched meter on a canvas under about 65 px wide),
// while the kernel Player (`edit_begin` -> `Drag::begin_grab`) began the badge drag. `Face::press` now calls SR9987's ONE
// `Drag::begin_track_gain` first, with `press_grab`'s modifier rule (Shift; Ctrl / Cmd the slip modifier), so the badge is
// first on both faces; anywhere off a badge the press is the chain it always was.
// STRIAFACEPRESS (LEDGER SR1306): this block's press fn moved into timeline_core::face (`face::press` / `face::click`, the press and click order).

#[cfg(test)]
mod striatrackgaindraghostorder_tests {
    use super::*;

    /// A1 at -3 dB, its first clip selected with an envelope flat at +12 dB, and the point `(12, gain line)` on both the
    /// badge and the envelope line.
    fn badge_over_envelope() -> (Face, f64, f64) {
        let (tl, src) = synth_fixture();
        let env = timeline_core::GainEnv::EMPTY.with(13, 1200).unwrap().with(22, 1200).unwrap();
        let tl = tl.set_gain_env(1, 0, env).unwrap().set_track_gain(1, -300).unwrap();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        face.state.select(1, 0).unwrap();
        let l = face.layout();
        let (top, bottom) = view::gain_env_rows(&l, 1);
        let (x, y) = (12.0, view::gain_y(1200, top, bottom) as f64);
        let r = view::track_gain_badge_rect(&l, &face.state.timeline, 1).unwrap();
        assert!(x >= r.0 as f64 && x < r.2 as f64 && y >= r.1 as f64 && y < r.3 as f64, "the point is on the badge");
        let clip = face.state.timeline.tracks[1].clips[0];
        assert!(view::env_grab(&l, 1, &clip, x, y).is_some(), "the point is on the envelope line");
        (face, x, y)
    }

    /// M3: the plain press on the shared point begins the badge drag (it began the envelope drag before); 6 px up and the
    /// release set 0 dB in ONE undo step with the envelope untouched; with the badge gone the same press is the envelope's.
    #[test]
    fn striatrackgaindraghostorder_badge_beats_the_envelope() {
        let (mut face, x, y) = badge_over_envelope();
        let env0 = face.state.timeline.tracks[1].clips[0].gain_env;
        face.on(&SMessage::BrowserButton { down: true, x, y, mods: 0, surface: 0 });
        assert_eq!(face.dragging().map(|d| d.kind), Some(DragKind::TrackGain));
        face.on(&SMessage::BrowserMouseMove(x, y - 6.0, 0));
        face.on(&SMessage::BrowserButton { down: false, x, y: y - 6.0, mods: 0, surface: 0 });
        assert_eq!((face.state.timeline.tracks[1].gain_cdb, face.state.undo_depth()), (0, 1));
        assert_eq!(face.state.timeline.tracks[1].clips[0].gain_env, env0, "the envelope untouched");
        face.on(&SMessage::BrowserButton { down: true, x, y, mods: 0, surface: 0 });
        assert_eq!(face.dragging().map(|d| d.kind), Some(DragKind::GainEnv), "a 0 dB track paints no badge");
    }

    /// M3: a Shift press on the badge is not the badge's (`press_grab`'s modifier rule): it falls through the chain.
    #[test]
    fn striatrackgaindraghostorder_shift_falls_through() {
        let (mut face, x, y) = badge_over_envelope();
        face.on(&SMessage::BrowserButton { down: true, x, y, mods: bandy::MOD_SHIFT, surface: 0 });
        assert_ne!(face.dragging().map(|d| d.kind), Some(DragKind::TrackGain));
    }
}
// ---- STRIATCENTRYSRCRATE (LEDGER SR9991): slip / rtrim timecode amounts through the selected clip's rate (named tail block) ----
// SR9097's `tc_amount_verb` reads a typed timecode as TIMELINE ticks and rewrote it to `slip <d>` / `rtrim in|out <d>`,
// whose `d` is SOURCE ticks, so on a re-rated clip the edit moved another span than typed. Its `Ok(d)` arm now passes `d`
// through `src_rate_amount`: `slip` and `rtrim` go through timeline_core's `EditorState::tc_src_delta` (the slip scaled
// at the clip's rate, an edge through the existing `edge_delta`), every other word (`slide`, and the siblings' fade /
// nudge / marker-move arms) keeps `d`. At 1x nothing changes; a plain integer amount never reaches here (source ticks).
// FOLD NOTE: the SR9097 tail's "Owed:" comment line is edited in place by SR9902 (STRIATCENTRYNUDGE), SR9915
// (STRIATCENTRYMARKER) and this arc: the fold keeps the union of the three edits on that one line. SR9904 (fade) and
// SR9915 edit `tc_amount_verb`'s doc line and add arms; SR9904 edits the `match` line; none touches the `Ok(d)` line.
impl Face {
    /// STRIATCENTRYSRCRATE (SR9991): the integer a timecode amount `d` (timeline ticks) becomes for the word `w`:
    /// the selected clip's source ticks for `slip` / `rtrim in|out`, `d` for any other word.
    pub(super) fn src_rate_amount(&self, w: &[&str], d: i64) -> i64 {
        match w {
            ["slip", _] => self.state.tc_src_delta(None, d),
            ["rtrim", e, _] => self.state.tc_src_delta(Some(if *e == timeline_core::editor::EDGE_IN { Edge::In } else { Edge::Out }), d),
            _ => d,
        }
    }
}
// ---- STRIACLIPSWAPSYNCBUTTON (LEDGER SR9968): the sync swap buttons' words (named tail block) ----
// The stria-view buttons `Swap < Sync` / `Swap > Sync` send the VERBS words `swap-prev-sync` / `swap-next-sync`, read on
// `Face::verb`'s first line as `swap-prev sync` / `swap-next sync` (SR930's `proxy_alias` way): timeline_core's one dispatch
// (`EditorState::verb`, `swap_sync_word`, `swap_selected_by`), one commit, the undo entry and any refusal naming the sync
// form as the SR9297 chords do. The alias sits on the face, not in a word fn: the swap word fn is timeline_core's.

// ---- STRIAEXPORTPRESETEDLCOLON (LEDGER SR9970): presets a --do token cannot reach, named at open (named tail block) ----
// SR9234 owed NLE-EXPORT-PRESET-EDLCOLON: the save word refuses a `:` / `,` name, but an EDL may still carry one (the
// `* UNA EXPORT` grammar takes any non-empty name, so the document opens on the host and in the kernel Player alike). The
// open road (`Face::with_doc`) adds ONE clause to its message row (`last_error`, after the autosave offers) naming each
// preset whose name timeline_core's ONE rule `preset_name_unreachable` flags. Measured: the typed words split their name
// on whitespace only (`export_preset_verb` takes the trimmed rest), so `export-preset run|drop <name>` still reach it; no
// rename word exists, and the save word refuses the name. No commit, no undo step, no dirty document.


impl Face {
    /// The open road's clause: `export-presets: "<name>", ...: <PRESET_UNREACHABLE_NOTE>` joined after any message already
    /// on the row; nothing when every preset name can be carried.
    pub(super) fn note_unreachable_presets(&mut self) {
        let Some(clause) = timeline_core::face::notes::unreachable_presets_clause(&self.state.timeline) else { return }; // STRIAFACENOTES (SR1322): timeline_core::face's text
        self.notes.error = Some(timeline_core::face::notes::error_clause(self.notes.error.take(), clause));
    }
}

// ---- STRIAGAPSKEEPALL (LEDGER SR9829): the `close-gaps keep all` / `close-gaps keep sync` message row (named tail block) ----
// Both words ride timeline_core's ONE verb dispatch (one commit). SR9028's note rule: `close-gaps keep all: closed 1 gap,
// kept 1 gap` stands on the face note only when a faded gap stayed open (gaps counted by `gap_count_all`, the sync form by
// `sync_gaps`). A refusal is on last_error: `close-gaps keep all: A1: <why>` names the refusing track (`track_name`, the op
// asked again), `close-gaps keep sync: <why>`. Any other `close-gaps keep <x>` refuses naming every form (`GAPS_KEEP_FORMS`).
impl Face {
    /// The `close-gaps keep all` / `close-gaps keep sync` words with their notes, and the usage refusal for any other
    /// `close-gaps keep <x>`; `None` for any other word (bare `close-gaps keep` is SR9028's).
    pub(super) fn gaps_keep_all_note_verb(&mut self, v: &str) -> Option<bool> {
        let w: Vec<&str> = v.split_ascii_whitespace().collect();
        let sync = match w.as_slice() {
            ["close-gaps", "keep", "all"] => false,
            ["close-gaps", "keep", "sync"] => true,
            ["close-gaps", "keep", _, ..] => {
                self.notes.error = Some(timeline_core::face::notes::close_gaps_keep_forms_refusal());
                return Some(true);
            }
            _ => return None,
        };
        let word = if sync { "close-gaps keep sync" } else { "close-gaps keep all" };
        let gaps = |tl: &Timeline| if sync { tl.sync_gaps().len() } else { tl.gap_count_all() };
        let before = gaps(&self.state.timeline);
        match self.state.verb(word) {
            Some(Err(e)) => self.notes.error = Some(timeline_core::face::notes::close_gaps_keep_all_refusal(&self.state.timeline, sync, word, &e)), // STRIAFACENOTES (SR1321): timeline_core::face's text
            Some(Ok(())) => {
                let kept = gaps(&self.state.timeline);
                if let Some(n) = timeline_core::face::notes::close_gaps_keep_all_note(word, before.saturating_sub(kept), kept) {
                    self.notes.set(Some(n)); // STRIAFACENOTES (SR1321): timeline_core::face's text
                }
            }
            None => return Some(false),
        }
        Some(true)
    }
}

// ---- STRIAGAPTRACKSLINK (LEDGER SR9813): a gap-close-tracks that would part a linked clip names it (named tail block) ----
// The parent `gap_word`'s refusal line asks `link_split_text` first: on `EditError::LinkSplit` it names the first linked
// clip the close would part, by track label and 1-based index, read through timeline_core's
// `Timeline::close_gaps_tracks_split` on the untouched timeline, around the ONE Display text:
// `<word>: <label> clip <n>: <EditError>; use gap-close-sync`. Any other refusal (or no clip found): `None`, so the
// parent's `<word>: <EditError>` stands.
impl Face {
    /// STRIAGAPTRACKSLINK: the named refusal text for a `LinkSplit`; `None` for any other error.
    pub(super) fn link_split_text(&self, v: &str, e: EditError) -> Option<String> {
        timeline_core::face::notes::link_split_text(&self.state.timeline, v, e) // STRIAFACENOTES (SR1321): timeline_core::face's
    }
}

// ---- STRIABINSORTPERSIST (LEDGER SR9868): the bin's order kept in Principia's stria.binsort (named tail block) ----
// The bin's order and direction (SR9214's sort, SR9240's `desc`) are a preference: Principia's `stria.binsort` row,
// `<order>[ desc]`. The face reads no store (the SR884 / SR917 road): stria-view hands it the stored row and a write sink
// at a window's open ([`Face::with_binsort`]); the one sort word fn `binsort_verb` is wrapped by `binsort_kept_verb`, which
// hands the sink the row only when the order or the direction changed. The open itself never calls the sink. The filter
// text is not kept: a kept filter would hide reels on the next launch with nothing on screen saying why. The witness never
// reads the person's store. The row's schema declaration is owed (NLE-BIN-SORT-SCHEMA; an undeclared key passes the check).

/// STRIABINSORTPERSIST (SR9868): Principia's namespace for the bin's order row.
pub const BINSORT_NS: &str = "stria";
/// STRIABINSORTPERSIST (SR9868): Principia's key for the bin's order row (`stria.binsort`).
pub const BINSORT_KEY: &str = "binsort";

/// STRIABINSORTPERSIST (SR9868): the stored row of a bin view: the order's word, then ` desc` when reversed. Pure; the
/// filter is not in it. `BinView::sort_word` from a default view reads it back.
pub fn binsort_row(bv: &view::BinView) -> String {
    format!("{}{}", bv.sort.name(), if bv.desc { " desc" } else { "" })
}

impl Face {
    /// STRIABINSORTPERSIST: the bin's order from the stored row (`None` or empty: document order) and the sink each later
    /// change of the order is handed to. A row no order names keeps document order and says why on the message row,
    /// naming every form. The sink is not called here.
    pub fn with_binsort(mut self, stored: Option<&str>, sink: impl FnMut(&str) + Send + 'static) -> Face {
        let row = stored.unwrap_or("").trim();
        if !row.is_empty() {
            match view::BinView::default().sort_word(row) {
                Some((s, d)) => {
                    self.bin_view.sort = s;
                    self.bin_view.desc = d;
                }
                None => self.notes.error = Some(format!("bin-sort: stored stria.binsort {row} unknown ({} [desc])", view::BinSort::NAMES.join("|"))),
            }
        }
        self.binsort_sink = Some(Box::new(sink));
        self
    }
    /// STRIABINSORTPERSIST: `binsort_verb`, then the row to the sink when the order or its direction changed (a filter, a
    /// refusal or an unchanged order writes nothing); `None` for any other word.
    pub(super) fn binsort_kept_verb(&mut self, v: &str) -> Option<bool> {
        let was = (self.bin_view.sort, self.bin_view.desc);
        let r = self.binsort_verb(v)?;
        if was != (self.bin_view.sort, self.bin_view.desc) {
            let row = binsort_row(&self.bin_view);
            if let Some(sink) = self.binsort_sink.as_mut() {
                sink(&row);
            }
        }
        Some(r)
    }
}

// ---- STRIARECENTOPEN (LEDGER SR9816): open-recent <n> opens the n-th recent document (named tail block) ----
// A face's document was fixed at `Face::new` (SR884's NLE-RECENT-OPEN). `open-recent <n>` (1-based, in the order
// `--do recent` prints Principia's `stria.recent`; entry 1 is the window's own document) opens that file IN this face: the
// EDL read and parsed once (`edl::parse`), its reels found by THE reel walk stria-view's `load` calls too
// ([`add_doc_reels`]: this session's reel paths by reel name, then the document's `* UNA MEDIAPATH`, else its `* UNA SEQPATH`), then a FRESH face built
// through `Face::new` and its own builders (`with_doc`, `with_reel_paths`, `with_audio`, `serve_threads`) takes the person's
// session state across ([`Face::carry_session`]) and replaces this one. Everything the document owns (undo, marks, caches,
// peaks, autosave, watch) starts as a launch on that file would. No undo step; the face is clean after.
// Refused by name, the face untouched, in this order: no recent document; the usage (bare, not a number, out of range);
// the document already open; unsaved changes; background work running (each of BUSY_KINDS: its result would be lost);
// the file's read / parse error; another timebase (serve's clock is fixed at launch); a reel this session has no path for
// and the document carries no media path nor sequence pattern for (an EDL names no movie file). What the face cannot reach is owed: the
// window title stays the launch file's (NLE-RECENT-OPEN-TITLE); the store is not rewritten by an in-session open, so the
// face's refolded list and Principia's row can differ until the next launch (NLE-RECENT-OPEN-REMEMBER).

/// STRIARECENTOPEN (SR9816): THE reel walk (lifted from stria-view's `load`): each non-title source of `tl` added to
/// `sources` from `paths` by reel name, then the document's `* UNA MEDIAPATH` files (nle.rs `media_doc_paths`, read against `doc`'s folder; a `paths` entry wins; a `%0Nd` path a PNG sequence, else the file's bytes), else from the document's
/// `* UNA SEQPATH` (read against `doc`'s folder; a failure there is `Sources::seq_lost`'s named refusal, the document
/// still loads), else refused: `no --src for reel <reel>`; a read or decode error is `<path>: <error>`. `peak`: `Some(dir)`
/// notes each file and the per-user peak dir for the opt-in peak cache.
pub fn add_doc_reels(sources: &mut Sources, tl: &Timeline, doc: &std::path::Path, paths: &[(String, std::path::PathBuf)], peak: Option<Option<std::path::PathBuf>>) -> Result<(), String> {
    let paths: Vec<(String, std::path::PathBuf)> = paths.iter().cloned().chain(crate::nle::media_doc_paths(tl, doc).into_iter().map(|(r, p)| (r, p.into()))).collect(); // STRIARECENTMEDIAPATH (SR10081): the document's `* UNA MEDIAPATH` files after `paths`, so `load` and `open-recent` read them alike (nle.rs `media_doc_paths`)
    for s in tl.sources.iter().filter(|s| s.title.is_none()) {
        let Some((_, path)) = paths.iter().find(|(r, _)| *r == s.reel) else {
            if sources.add_doc_sequence(&crate::nle::seq_doc_resolve(s, doc)).is_some() {
                continue;
            }
            return Err(format!("no --src for reel {}", s.reel));
        };
        let p = path.to_string_lossy();
        if crate::nle::seq_pattern(&p).is_some() {
            sources.add_sequence(s.id, &p).map_err(|e| format!("{p}: {e}"))?;
            continue;
        }
        sources.add_file(s.id, path).map_err(|e| format!("{p}: {e}"))?; // DEMUX-READ-SPANS (SR1427): the reel read through its file
        if let Some(dir) = &peak {
            sources.note_path(s.id, path);
            sources.note_peak_dir(dir.clone());
        }
    }
    Ok(())
}

/// STRIARECENTOPEN (SR9816): a timebase as the refusal names it (`25 fps`, else `<num>/<den> s ticks`).
fn tb_words(tl: &Timeline) -> String {
    tl.fps().map(|f| format!("{f} fps")).unwrap_or_else(|| format!("{}/{} s ticks", tl.tb.num, tl.tb.den))
}

impl Face {
    /// STRIARECENTOPEN (SR9816): the recent documents, newest first, as [`recent_docs`] reads Principia's row (stria-view's
    /// window hands them in at the open; the witness never reads the person's store).
    pub fn with_recent(mut self, recent: Vec<String>) -> Face {
        self.recent = recent;
        self
    }
    /// STRIARECENTOPEN (SR9816): the face's recent documents, newest first.
    pub fn recent(&self) -> &[String] {
        &self.recent
    }
    /// STRIARECENTOPEN (SR9816): the `open-recent <n>` word; every refusal is `open-recent: <why>` on the message row.
    pub(super) fn open_recent_verb(&mut self, v: &str) -> Option<bool> {
        let rest = v.trim().strip_prefix("open-recent")?;
        if !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
            return None;
        }
        let k = self.recent.len();
        if k == 0 {
            self.notes.error = Some("open-recent: no recent document".to_string());
            return Some(true);
        }
        let n = match rest.trim().parse::<usize>() {
            Ok(n) if (1..=k).contains(&n) => n,
            _ => {
                self.notes.error = Some(format!("open-recent: usage: open-recent <n>, 1 to {k}, {k} recent document{}", if k == 1 { "" } else { "s" }));
                return Some(true);
            }
        };
        let path = std::path::PathBuf::from(&self.recent[n - 1]);
        match self.open_doc(&path) {
            Ok(()) => {
                let clips: usize = self.state.timeline.tracks.iter().map(|t| t.clips.len()).sum();
                let name = path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| path.display().to_string());
                self.notes.set(Some(format!("open-recent: {name} opened, {clips} clip{}", if clips == 1 { "" } else { "s" })));
            }
            Err(e) => self.notes.error = Some(format!("open-recent: {e}")),
        }
        Some(true)
    }
    /// STRIARECENTOPEN (SR9816): open the EDL at `path` in this face (the refusals in the block comment, each leaving the
    /// face untouched); the list is refolded with `path` first.
    pub fn open_doc(&mut self, path: &std::path::Path) -> Result<(), String> {
        let canon = |p: &std::path::Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        if self.doc_path.as_deref().is_some_and(|d| canon(d) == canon(path)) {
            return Err(format!("{} is already open", path.display()));
        }
        if self.dirty() {
            return Err("unsaved changes; save first".to_string());
        }
        if let Some(kind) = BUSY_KINDS.iter().find(|k| self.busy(k)) {
            return Err(format!("{kind} running; open after it ends"));
        }
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let tl = timeline_core::edl::parse(&text, self.state.timeline.fps().unwrap_or(25)).map_err(|e| format!("{}: {e}", path.display()))?;
        if tl.tb != self.state.timeline.tb {
            return Err(format!("{}: {}, this window's clock runs {}", path.display(), tb_words(&tl), tb_words(&self.state.timeline)));
        }
        let mut sources = Sources::new(&tl);
        add_doc_reels(&mut sources, &tl, path, &self.reel_paths, None).map_err(|e| format!("{}: {e}", path.display()))?;
        self.reopen(path, tl, sources);
        Ok(())
    }
    /// STRIARECENTOPEN (SR9816): replace this face by a fresh one on (`path`, `tl`, `sources`) through `Face::new` and its
    /// builders; the device, the session state ([`Face::carry_session`]) and the served threads come across.
    pub(super) fn reopen(&mut self, path: &std::path::Path, tl: Timeline, sources: Sources) {
        let mut fresh = Face::new(EditorState::new(tl), sources, self.canvas, self.order, self.labels.is_some()).with_doc(Some(path)).with_reel_paths(self.reel_paths.clone());
        if let Some(out) = self.play.out.take() {
            fresh = fresh.with_audio(out, self.play.rate);
        }
        fresh.carry_session(self);
        if self.scan.thread {
            fresh.serve_threads();
        }
        if let Some(row) = remember_doc(path, Some(&fresh.recent.join("\n"))) { // the carried list
            fresh.recent = recent_docs(Some(&row));
        }
        *self = fresh;
    }
    /// STRIARECENTOPEN (SR9816): THE person-level state a document open keeps (the surfaces, the keys, the view's tools and
    /// toggles, the readout, the entry line's history, the picked export preset, the recent list, the bin order's store sink, the preset table). A NEW field that belongs
    /// to the person, not the document, must be added HERE (and to `striarecentopen_carry_session_keeps_every_field`);
    /// a field left out starts fresh with the opened document.
    fn carry_session(&mut self, old: &mut Face) {
        self.surface = old.surface;
        self.split = old.split;
        self.keymap = std::mem::take(&mut old.keymap);
        self.keys = std::mem::take(&mut old.keys);
        self.help_table = std::mem::take(&mut old.help_table); // STRIAKEYSDEFAULT (SR1312): the help rows of the carried keys
        self.core.headers = old.core.headers;
        self.bin_view = std::mem::take(&mut old.bin_view);
        self.binsort_sink = old.binsort_sink.take(); // STRIARECENTCARRYSINKS (SR10080): the bin order's store sink (SR9868) follows the order it writes
        self.core.snap_off = old.core.snap_off;
        self.core.roll_tool = old.core.roll_tool;
        self.core.ripple_all = old.core.ripple_all;
        self.core.row_step = old.core.row_step;
        self.through_marks = old.through_marks;
        self.core.tc = old.core.tc;
        self.entry = timeline_core::face::EntryState { text: None, ..std::mem::take(&mut old.entry) }; // STRIAFACEENTRY (SR1317): the caret / fired lines / cycle carry, the open text does not (as EntryEd did)
        self.seq_offer = std::mem::take(&mut old.seq_offer);
        self.export_preset = old.export_preset;
        self.presets = old.presets; // STRIARECENTCARRYSINKS (SR10080): the operator's preset table (SR9891) the carried pick may name
        self.recent = std::mem::take(&mut old.recent);
    }
}

#[cfg(test)]
mod striarecentopen_tests {
    use super::*;

    /// Every carried field set away from its default survives `reopen`; the document's own state starts fresh.
    #[test]
    fn striarecentopen_carry_session_keeps_every_field() {
        let (tl, src) = synth_fixture();
        let one = std::path::PathBuf::from("striarecentopen-no-such-dir/one.edl"); // never read or written: reopen is handed the timeline
        let mut f = Face::new(EditorState::new(tl.clone()), src, (320, 160), PixelOrder::Rgba, false).with_doc(Some(&one)).with_recent(vec!["/a.edl".into(), "/b.edl".into()]);
        let kept = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let sink = kept.clone();
        f = f.with_binsort(None, move |row: &str| sink.lock().unwrap().push(row.to_string()));
        f = f.with_export_presets("tiny: h264 + aac:48 crf=40 scale=1/4");
        f.surface = Some(7);
        f.split = Some(Split { preview: 3, tracks: 7, preview_canvas: (320, 90), bin: None });
        f.keymap = Keymap::from_pairs(vec![("q".to_string(), Some("play"))]);
        f.keys = vec![("x".to_string(), "play")];
        f.core.headers = true;
        f.bin_view.filter = "B".to_string();
        f.core.snap_off = true;
        f.core.roll_tool = true;
        f.core.ripple_all = true;
        f.core.row_step = view::ROW_DEFAULT + 1;
        f.through_marks = true;
        f.core.tc = Some(TcUnit::Frames);
        f.entry.hist.push("goto 10".to_string());
        f.export_preset = crate::nle_export::preset_named("web");
        f.state.seek(17);
        let two = std::path::PathBuf::from("striarecentopen-no-such-dir/two.edl");
        let (tl2, src2) = synth_fixture();
        f.reopen(&two, tl2, src2);
        assert_eq!(f.doc_path(), Some(two.as_path()));
        assert_eq!((f.surface, f.split.map(|s| s.preview)), (Some(7), Some(3)));
        assert_eq!(f.keymap, Keymap::from_pairs(vec![("q".to_string(), Some("play"))]));
        assert_eq!(f.keys, vec![("x".to_string(), "play")]);
        assert!(f.core.headers && f.core.snap_off && f.core.roll_tool && f.core.ripple_all && f.through_marks);
        assert_eq!(f.bin_view.filter, "B");
        assert_eq!(f.core.row_step, view::ROW_DEFAULT + 1);
        assert_eq!(f.core.tc, Some(TcUnit::Frames));
        assert_eq!(f.entry.hist, vec!["goto 10".to_string()]);
        assert_eq!(f.export_preset.map(|p| p.name), Some("web"));
        assert_eq!(f.recent()[0], two.to_string_lossy(), "the list refolded, the opened document first");
        assert_eq!(f.recent()[1..], ["/a.edl".to_string(), "/b.edl".to_string()]);
        assert_eq!((f.state.playhead, f.state.undo_depth(), f.dirty()), (0, 0, false), "the document's state starts fresh");
        assert!(kept.lock().unwrap().is_empty(), "the open never calls the carried sink");
        assert!(f.verb("bin-sort name"));
        assert_eq!(kept.lock().unwrap().clone(), ["name"], "a sort change after the open is still kept (SR9868's sink carried)");
        assert_eq!(f.preset_table().iter().map(|p| p.name).collect::<Vec<_>>(), ["web", "archive", "proxy", "tiny"], "the operator's rows carried (SR9891)");
        assert!(f.verb("preset tiny"));
        assert_eq!(f.export_preset().map(|p| p.name), Some("tiny"), "THE lookup over the carried table");
    }
}

// ---- STRIATITLEEDITBUTTON (LEDGER SR9881): the Retitle button opens the entry line on the selected title's text (named tail block) ----
// SR970's `retitle <text>` needed a text field to have a button; SR9097's entry line is that field. The word `retitle-edit`
// (VERBS before `help`, stria-view's Retitle button) opens the entry line through `Face::entry_open` holding `retitle <text> `,
// the selected title's current text with each line break written back as the two typed characters `\n` (`retitle_line`, the
// inverse of SR9029's `title_lines`); the person edits it there and Return fires it through `Face::verb`, so SR970's ONE
// `EditorState::retitle` commit is the edit (one undo step; an unchanged line no step). The title lookup and its refusals are
// SR9077's `selected_title_style`. A view word: no commit, the document not dirtied. Round-trip loss, named: a title text
// holding a backslash followed by `n` as two characters (reachable only from an EDL or `Timeline::set_title`, since a typed
// `\n` is already a break) refires as a line break. Owed: NLE-TITLE-EDIT-BUTTON-STATE (a Tetra Button carries no state, so the
// button is not greyed off a title: the refusal on the message row stands in).



impl Face {
}

#[cfg(test)]
mod striatitleeditbutton_tests {
    use super::*;

    /// `retitle_line` writes a break as `\n`, and `title_lines` reads it back; the named loss: a literal backslash-n
    /// (two characters) comes back as a break.
    #[test]
    fn striatitleeditbutton_retitle_line_round_trip() {
        let back = |t: &str| timeline_core::editor::title_lines(retitle_line(t).strip_prefix("retitle ").unwrap_or(""));
        assert_eq!(retitle_line("Hello"), "retitle Hello");
        assert_eq!(retitle_line("Top\nBottom"), "retitle Top\\nBottom");
        assert_eq!(back("Top\nBottom"), "Top\nBottom");
        assert_eq!(back("Hello"), "Hello");
        assert_eq!(back("a\\nb"), "a\nb", "the named loss: a literal backslash-n refires as a break");
    }

    /// The word sits before `help` (help last); on a fresh face (nothing selected) it is the refusal, the entry closed,
    /// no undo step.
    #[test]
    fn striatitleeditbutton_word_before_help_refuses_without_a_title() {
        let at = VERBS.iter().position(|v| *v == "retitle-edit").expect("a VERBS word");
        assert!(at < VERBS.len() - 1 && VERBS.last() == Some(&"help"));
        let (tl, src) = synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(face.verb("retitle-edit"));
        assert_eq!(face.notes.error.as_deref(), Some(RETITLE_EDIT_REFUSAL));
        assert_eq!((face.entry(), face.state.undo_depth(), face.dirty()), (None, 0, false));
    }
}

// ---- STRIAWATCHRELINKBUTTON (LEDGER SR9941): the Relink Reel button opens the entry line on a reel's relink (named tail block) ----
// SR9181's `relink <reel> <path>` owed its button because a button carries no path (NLE-WATCH-RELINK-BUTTON, BUILT here).
// The face word `relink-edit` (VERBS, stria-view's Relink Reel button) opens SR9097's entry line through `entry_open`
// holding `relink <reel> <its file> `: the reel is the FIRST lost reel (`watch_lost`), else the selected (primary) clip's
// reel when `reel_paths` holds a file for it; the file is that reel's `reel_paths` entry, so the user edits the old path.
// Return fires SR9181's unchanged `relink` (it takes the rest of the line as the path, so a path holding a space rides).
// Nothing to relink: `RELINK_EDIT_REFUSAL` on the message row, the entry line untouched. A view word: no commit, the
// document untouched. Facts: with several lost reels the button opens the first, and a second press opens the same one;
// the button is never greyed (a Tetra Button carries no state), the refusal says it instead. No lock: face-thread fields.

/// STRIAWATCHRELINKBUTTON (SR9941): `relink-edit` with no lost reel and no selected clip on a reel with a file.
pub const RELINK_EDIT_REFUSAL: &str = "relink-edit: no lost reel, and no selected clip on a reel with a file";

impl Face {
    /// STRIAWATCHRELINKBUTTON (SR9941): the `relink-edit` word (taken, refused or not, as `Some(true)`); `None` for any
    /// other word.
    pub(super) fn relink_edit_word(&mut self, v: &str) -> Option<bool> {
        if v != "relink-edit" {
            return None;
        }
        let selected = self.state.selected().and_then(|c| self.state.timeline.source(c.src).map(|s| s.reel.clone()));
        let reel = self.watch_lost().into_iter().next().or(selected);
        let found = reel.and_then(|r| self.reel_paths.iter().find(|(p, _)| *p == r).map(|(p, f)| (p.clone(), f.clone())));
        match found {
            Some((reel, file)) => {
                self.entry_open(&format!("enter relink {reel} {}", file.display()));
                self.notes.error = None;
            }
            None => self.notes.error = Some(RELINK_EDIT_REFUSAL.into()),
        }
        Some(true)
    }
}

#[cfg(test)]
mod striawatchrelinkbutton_tests {
    use super::*;

    /// `relink-edit` sits immediately before `help`; on a face with no reel files it refuses by the const, the entry line
    /// stays closed and nothing is committed.
    #[test]
    fn striawatchrelinkbutton_word_before_help_and_refuses() {
        let n = VERBS.len();
        assert_eq!(&VERBS[n - 8..n - 6], &["relink-edit", "swap-prev-sync"]); // fold3 round three (SR10077): the first batch's six words (swap-prev-sync .. grade-slider) sit between relink-edit and help; was: assert_eq!(&VERBS[n - 2..], &["relink-edit", "help"]);
        assert_eq!(VERBS.last(), Some(&"help"));
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        f.state.select(0, 0).unwrap();
        let depth = f.state.undo_depth();
        assert!(f.verb("relink-edit"));
        assert_eq!(f.notes.error.as_deref(), Some(RELINK_EDIT_REFUSAL));
        assert_eq!(f.entry(), None);
        assert_eq!(f.state.undo_depth(), depth);
    }
}

// ---- STRIACLIPINFOHOVERLEAVE (LEDGER SR9909): another Surface's pointer message clears the face's pointer (named tail block) ----
// NLE-CLIP-INFO-HOVER-LEAVE: `Face.pointer` is the last position the face's own Surface reported, and `takes` drops every
// other Surface's pointer message, so a pointer gone to the preview, bin or aux Surface left `hovered_clip` (and the
// `clip-info (hover)` road, the reel hover line, `track-info`'s hover, the band cursor, the wheel anchor) on a stale spot.
// `Face::on`'s first call is [`Face::pointer_leave`]: a pointer message (not a resize) stamped with another Surface clears
// `pointer`, unless a drag or a source scrub is live (those write `pointer` from the preview Surface themselves). When a
// dwelt reel hover line goes out it runs `self.on(msg)` once more and asks the repaint. That recursion ends after one step:
// the cleared field makes the second call's `pointer_leave` return `None`, so the message goes on down the usual road.
// Owed: NLE-CLIP-INFO-HOVER-LEAVE-BUS (bandy carries no window-leave message: a pointer that leaves for no Surface keeps
// its last position until bandy sends one).

impl Face {
    /// STRIACLIPINFOHOVERLEAVE: another Surface's pointer message clears the face's pointer (`Some(true)` when a dwelt
    /// hover line went out; the message was handed on once); `None` hands the message on unchanged.
    pub(super) fn pointer_leave(&mut self, msg: &SMessage) -> Option<bool> {
        let (ev, l) = (self.event(msg), self.layout());
        if !timeline_core::face::leave(&ev, &mut self.core, &self.state, &l, self.labels.is_some()) { // STRIAFACEBIN (LEDGER SR1309): timeline_core::face's
            return None;
        }
        let _ = self.on(msg);
        Some(true)
    }
}
// ---- STRIAKEYFORHELP (LEDGER SR9889): key-for, key-of and words read the help's key table (named tail block) ----
// NLE-KEY-FOR-HELP. The help paints [`Face::keys`] (SR9161: the built-in [`KEYS`] or a keys file's), while `key-for`,
// `key-of` and `words` read the built-in table, so with a keys file loaded they named chords the help did not show. The
// one filter and the one find now take a table: `key-for`, `key-of` and `words` pass the face's own, [`keys_for`] and
// [`action_of`] stay one-line delegates over the built-in table. timeline_core's HELP gains `key-for`'s phrase, so a
// keys-file chord bound to it reads a phrase in the help. View words still: no undo step, not dirty.

pub use timeline_core::face::{action_of_in, keys_for_in}; // STRIAHOSTROADS N (SR1353): the key table lookups are timeline_core::face's (beside HelpTable::keys)
pub use timeline_core::face::info::playhead_info_line; // STRIAHOSTROADS N (SR1353): the `playhead-info` line is timeline_core::face::info's
pub use timeline_core::editor::{add_title, next_speed, rspeed_cycle, speed_verb, speed_word, SPEED_CYCLE, TITLE_SECS}; // STRIAHOSTROADS E (SR1354): the speed and title words are THE dispatch's (timeline_core editor.rs tail)
pub use timeline_core::face::notes::{RETITLE_EDIT_REFUSAL, TITLE_INK_EDIT_REFUSAL, TITLE_SIZE_EDIT_REFUSAL}; // STRIAHOSTROADS E (SR1354): the title fields' refusals are timeline_core::face's
#[cfg(test)]
pub(super) use timeline_core::face::edits::mark_arg; // STRIADROPFRAMEFACE's inline KAT reads it (moved to timeline_core::face::edits, SR1354)
pub(super) use timeline_core::face::says::{gaps_at, gaps_len};
pub use timeline_core::face::picks::{goto_target, tc_unit_of, GRADE_SLIDER_USAGE}; // STRIAHOSTROADS P (SR1355): goto's target, the tc unit words and the grade slider's usage are timeline_core::face::picks' // STRIAHOSTROADS N (SR1353): the gap lengths' rules are timeline_core::face::says' (the close-gaps lines read them)

// ---- STRIASOURCESELECTBIN (LEDGER SR9903): a Ctrl / Cmd release on a bin row selects every clip of its source (named tail block) ----
// NLE-SOURCE-SELECT-BIN (SR9510's owed "a click on a bin entry"). A plain release on a bin row inserts its reel (SR885 /
// SR9025) and a Shift release loads it (SR9045), so the select act rides Control or Super (Mac Cmd) on the release, the
// pair `Drag::begin_with` reads; Shift wins (Shift+Ctrl stays the load). The row (`view::bin_hit_from`, the stored
// source order: SR9214's shown order is not threaded there) hands its own SourceId to SR9510's `source_select_pick`
// (STRIASOURCESELECTBINID, SR10137), the pick the `source-select` word makes after its name lookup: the select-set road,
// the note and the unused refusal. No name is looked up, so a duplicated reel's later row selects its own clips, and a
// row with an empty or edge-spaced reel selects too, its note naming the reel as stored (`source-select : 1 clip
// selected` for an empty one). A view act: no undo step, not dirty. A live range drag is dropped, not laid.
// STRIAFACEBINB (LEDGER SR1310): this block's fns moved to timeline_core::face (face/bin.rs); `Face::bin_input` hands it the face's facts and `Face::binned` performs its answer.
// ---- STRIATRACKINFOHOVERBTN (LEDGER SR9950): the Track ? button's word reads no pointer (named tail block) ----
// NLE-TRACK-INFO-HOVER-BUTTON: a button press is `SMessage::Input` with no Surface (bandy's `SMessage::surface` is `None`),
// and the transport row is a Button, not a Surface, so nothing clears or updates `Face.pointer` when it fires: the bare
// `track-info` would describe the row the pointer last crossed on its way to the button. The face cannot tell a press from
// the typed word (both send the same text), so the `Track ?` button fires its own form, [`TRACK_INFO_BUTTON`]:
// `track_info_word` reads it as `track-info` with no hover (the selection's track, else the highest video track; the note
// head `track-info`). The bare word (typed, `--do track-info`) keeps SR9467's hover.

// ---- STRIAKEYSSTORELIVE (LEDGER SR9905): the key map re-taken while open (named tail block) ----
// NLE-KEYS-STORE-LIVE: a changed key map text (Principia's `stria.keys`, SR917) takes effect on an open face through
// [`Face::set_keymap`], THE one road SR886's [`parse_keymap`] match lives on ([`Face::with_keymap`] is its delegate at the
// open). A refused text keeps the overlay in force, whatever it is, and names why on `last_error` by the same
// [`KeymapError`] text; "" is the empty map (the built-in table). View-only: no undo step, nothing dirtied, no paint change.
// The face reads no store. Owed NLE-KEYS-STORE-WATCH, the lane (stria-view hears no Principia broadcast today): on
// `SMessage::Principia(PrincipiaCommand::PrefChanged { ns, key, value, .. }) if ns == nle_face::KEYS_NS && key ==
// nle_face::KEYS_KEY` -> `face.set_keymap(&nle_face::keys_text(c.keymap.as_deref(), || value.and_then(Str text)))`
// (`value: None` = unset -> "" the built-in table; the flag still wins).
impl Face {
    /// STRIAKEYSSTORELIVE (SR9905): the face's key overlay re-taken from `text` ([`parse_keymap`]); a refusal is
    /// `last_error` and the overlay in force is kept.
    pub fn set_keymap(&mut self, text: &str) {
        match parse_keymap(text) {
            Ok(m) => self.keymap = m,
            Err(e) => self.notes.error = Some(e.to_string()),
        }
    }
}
// ---- STRIAWORDSSYNTAX (LEDGER SR9937): words names each listed word's argument form (named tail block) ----
// NLE-WORDS-SYNTAX. `words <text>` lists each word with a usage row as `<word> <args> (<key>)`: the args are the row of
// the ONE word -> usage lookup [`entry_usage`] (the entry hint and the usage refusals read it) after its leading word, so
// `goto <timecode|frames>`, `mark in|out|clear (m)` (`mark`'s row lists no name form); a word without a row is
// byte-identical. The finished note is fitted to the message row through the entry hint's ONE [`elide_hint`] (the row's
// text width; labels off: whole), so `words export` ends in an ellipsis on a narrow glass. A view word still: no undo
// step, not dirty. Owed: NLE-WORDS-KERNEL.


impl Face {
}
// ---- STRIAXFORMHOVERLEAVE (LEDGER SR9929): any Surface but the split preview's clears its hover pointer (named tail block) ----
// NLE-XFORM-HOVER-LEAVE: SR9126's clear-and-unlight branch in [`Face::xform_split_pointer`] ran only for the tracks Surface,
// so a bin Surface pointer message (or any other numbered Surface's) left `xform_at`, the lit handle and the preview grab
// cursor stale. Its test is now "any Surface but the preview" (resize still kept out, the one re-entry still ends after one
// step because the second call sees `xform_at == None`). The later `if got != s.preview { return None; }` is now
// unreachable; it is left untouched so the edit stays one line. Owed: NLE-XFORM-HOVER-LEAVE-BUS (bandy carries no leave
// message), the same bus need as SR9909's NLE-CLIP-INFO-HOVER-LEAVE-BUS.

// ---- STRIACLIPTHROUGHMARKSAVE (LEDGER SR9913): the through-marks flag rides the document (named tail block) ----
// SR9299's `through-marks` flag is the face's own view state. `save` copies it onto the document
// (`Timeline::through_marks`, timeline_core's `* UNA THROUGHMARKS`) just before the one EDL writer, and every face open
// (`Face::new`) reads it back. The toggle word itself still touches no timeline: no undo step, `dirty` unchanged; a
// flag-only change is kept by an explicit save. The ticks are derived from `Timeline::through`, so nothing per cut is kept.
// NLE-CLIP-THROUGH-MARK-SAVE-AUTO BUILT by STRIAVIEWSTATEAUTOSAVE (SR9927): `doc_text` (the autosave text) writes `doc_timeline`, a clone carrying this copy.

impl Face {
    /// STRIACLIPTHROUGHMARKSAVE (SR9913): the document's flag set from the face's (called by `save` before it writes).
    pub(super) fn keep_through_marks(&mut self) {
        self.state.timeline.through_marks = self.through_marks;
    }
    /// STRIACLIPTHROUGHMARKSAVE (SR9913): the face with the document's saved through-marks flag.
    pub(super) fn through_marks_opened(mut self) -> Face {
        self.through_marks = self.state.timeline.through_marks;
        self
    }
}

#[cfg(test)]
mod striaclipthroughmarksave_tests {
    use super::*;

    /// The synth fixture with B split at 15 (one through edit), deselected, the playhead at 0.
    fn split() -> Face {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        f.state.select(0, 1).unwrap();
        f.state.seek(15);
        assert!(f.verb("split"));
        f.state.deselect();
        f.state.seek(0);
        f
    }

    /// On: the toggle alone dirties nothing; the saved text carries the line; a face opened on it has the flag on, is
    /// clean, and paints the saving face's bytes.
    #[test]
    fn striaclipthroughmarksave_on_reopens_on() {
        let mut f = split();
        let (depth, dirty) = (f.state.undo_depth(), f.dirty());
        assert!(f.verb("through-marks"));
        assert_eq!((f.state.undo_depth(), f.dirty(), f.state.timeline.through_marks), (depth, dirty, false), "the toggle is a view word");
        f.keep_through_marks();
        let text = timeline_core::edl::write(&f.state.timeline, "THRU").unwrap();
        assert!(text.contains("* UNA THROUGHMARKS\n"), "{text}");
        let (_, src) = synth_fixture();
        let mut g = Face::new(EditorState::open(&text, 25).unwrap(), src, (320, 160), PixelOrder::Rgba, false);
        assert!(g.through_marks && g.notes.error.is_none(), "{:?}", g.notes.error);
        assert_eq!((g.state.undo_depth(), g.dirty()), (0, false), "opened: clean");
        assert_eq!(g.paint_role(Role::Whole), f.paint_role(Role::Whole), "the same ticks");
    }

    /// Off (the default, or toggled back off): no line is written and the reopened face has the flag off.
    #[test]
    fn striaclipthroughmarksave_off_writes_nothing() {
        let mut f = split();
        assert!(f.verb("through-marks") && f.verb("through-marks"));
        f.keep_through_marks();
        let text = timeline_core::edl::write(&f.state.timeline, "THRU").unwrap();
        assert!(!text.contains("THROUGHMARKS"), "{text}");
        let (_, src) = synth_fixture();
        let g = Face::new(EditorState::open(&text, 25).unwrap(), src, (320, 160), PixelOrder::Rgba, false);
        assert!(!g.through_marks);
    }
}
// ---- STRIAVIEWSTATEAUTOSAVE (LEDGER SR9927): the timeline as saved, one fn for save and the autosave (named tail block) ----
// `doc_timeline` is the document AS SAVED: a clone of the live timeline carrying the face's view state kept on the document
// (SR9913's through-marks flag, SR9206's source monitor). `save` and the autosave text (`doc_text`) both write it, so the two
// roads cannot disagree. In `save` it runs after the two keep lines, which have already copied both onto the live timeline,
// so the clone equals the live timeline there and the saved bytes are unchanged. `doc_text` takes `&self`: the clone moves
// nothing on the face (`dirty` still compares the live timeline with `clean`; no undo step; the autosave counts untouched).
// `recover` applies the recovered flag and monitor to the face, as an open does. A view-only change after the last
// autosave is not rewritten until the next edit (`autosave.written` compares the live timeline).

/// STRIAVIEWSTATEAUTOSAVE (SR9927): the prefix of the refusal when a document's saved source monitor cannot load (open, recover).
pub(super) const SOURCEMON_REFUSED: &str = "sourcemon: ";

impl Face {
    /// STRIAVIEWSTATEAUTOSAVE (SR9927): the timeline as saved (a clone; the live timeline is not touched).
    pub(super) fn doc_timeline(&self) -> Timeline {
        let mut tl = self.state.timeline.clone();
        tl.through_marks = self.through_marks;
        tl.source_mon = self.state.source_mon_kept();
        tl
    }
    /// STRIAVIEWSTATEAUTOSAVE (SR9927): after `recover`, the face's through-marks flag and source monitor from the recovered
    /// timeline; a monitor refusal is `last_error`.
    pub(super) fn view_state_recovered(&mut self) {
        self.through_marks = self.state.timeline.through_marks;
        if let Err(e) = self.state.open_source_mon() {
            self.notes.error = Some(format!("{SOURCEMON_REFUSED}{e}"));
        }
    }
}

#[cfg(test)]
mod striaviewstateautosave_tests {
    use super::*;

    /// The synth fixture with B split at 15, deselected, the playhead at 0.
    fn split() -> Face {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        f.state.select(0, 1).unwrap();
        f.state.seek(15);
        assert!(f.verb("split"));
        f.state.deselect();
        f.state.seek(0);
        f
    }

    /// The autosave text carries the through-marks flag and the loaded monitor; the live face is not moved (no undo step,
    /// dirty unchanged, the live timeline unchanged); a face opened on the text has both, clean.
    #[test]
    fn striaviewstateautosave_autosave_text_keeps_view_state() {
        let mut f = split();
        assert!(f.verb("through-marks"));
        assert!(f.verb("source B") && f.verb("src-next"));
        assert!(f.notes.error.is_none(), "{:?}", f.notes.error);
        let (depth, dirty, live) = (f.state.undo_depth(), f.dirty(), f.state.timeline.clone());
        let text = f.doc_text(std::path::Path::new("cut.edl")).unwrap();
        assert!(text.contains("* UNA THROUGHMARKS\n"), "{text}");
        assert!(text.contains("* UNA SOURCEMON B 1\n"), "{text}");
        assert_eq!(text, timeline_core::edl::write(&f.doc_timeline(), "cut").unwrap());
        assert_eq!((f.state.undo_depth(), f.dirty()), (depth, dirty), "the autosave text is not an edit");
        assert_eq!(f.state.timeline, live, "the live timeline is not touched");
        assert_eq!((f.state.timeline.through_marks, f.state.timeline.source_mon.clone()), (false, None));
        let (_, src) = synth_fixture();
        let g = Face::new(EditorState::open(&text, 25).unwrap(), src, (320, 160), PixelOrder::Rgba, false);
        assert!(g.through_marks && g.notes.error.is_none(), "{:?}", g.notes.error);
        assert_eq!(g.state.source_line().as_deref(), Some("source B 00:00:00:01  in --  out --"));
        assert_eq!((g.state.undo_depth(), g.dirty()), (0, false), "opened: clean");
    }

    /// The flag off and nothing loaded: the autosave text is the live timeline's bytes (the existing autosave tests' text).
    #[test]
    fn striaviewstateautosave_plain_text_is_the_live_bytes() {
        let f = split();
        let text = f.doc_text(std::path::Path::new("cut.edl")).unwrap();
        assert_eq!(text, timeline_core::edl::write(&f.state.timeline, "cut").unwrap());
    }
}
// ---- STRIAWATCHRELINKSAVE (LEDGER SR9931): a relinked reel's file on the document (named tail block) ----
// `relink` keeps the reel's new file on the document through timeline_core's `EditorState::keep_media_path` (no undo step;
// the face reads dirty; `save` writes `* UNA MEDIAPATH` through nle.rs `seq_doc_rel`), and a face opened on that document
// watches the reel at that file: `with_reel_paths` adds each nle.rs `media_doc_paths` reel its caller did not name (a
// `--src` wins). No lock: face-thread fields.

impl Face {
    /// STRIAWATCHRELINKSAVE: `paths` with each document file (resolved against the document's folder) whose reel it lacks.
    pub(super) fn doc_reel_paths(&self, mut paths: Vec<(String, std::path::PathBuf)>) -> Vec<(String, std::path::PathBuf)> {
        let Some(doc) = self.doc_path.as_deref() else { return paths };
        for (reel, p) in crate::nle::media_doc_paths(&self.state.timeline, doc) {
            if !paths.iter().any(|(r, _)| *r == reel) {
                paths.push((reel, p.into()));
            }
        }
        paths
    }
}

// ---- STRIASNAPSHOTEDL (LEDGER SR9918): the kept versions ride the document (named tail block) ----
// `save` writes each kept version after the document through timeline_core's `edl::write_kept` (each through the same
// `Sources::seq_rated` and `nle::seq_doc_rel` as the main timeline); `with_doc` reads them back (`edl::parse_kept`) and
// installs them through `EditorState::keep_snapshots` (the parent's keep rule, re-keyed by reel). An unreadable document
// adds nothing (its open road reports it); a refusal reads `snapshots: <path>: <why>` on the message row unless an autosave
// offer holds it, and the document still opens with the versions kept before the refusal. A keep or drop still does not
// dirty the document (SR9239), so a version kept after the last save is lost when the face quits unsaved.

/// STRIASNAPSHOTEDL: the message-row prefix of a refused read of the document's kept versions.
pub(super) const SNAPSHOT_LOAD: &str = "snapshots";

impl Face {
    /// STRIASNAPSHOTEDL: the kept versions as `save` writes them for the document at `path`.
    pub(super) fn snapshot_doc(&self, path: &std::path::Path) -> Vec<(String, Timeline)> {
        self.state.snapshots_kept().iter().map(|(n, t)| (n.clone(), crate::nle::seq_doc_rel(self.sources.seq_rated(t), path))).collect()
    }
    /// STRIASNAPSHOTEDL: the document's kept versions installed on the store (see the block comment).
    pub(super) fn load_snapshots(&mut self) {
        let Some(path) = self.doc_path.clone() else { return };
        let Ok(text) = std::fs::read_to_string(&path) else { return };
        self.install_snapshots(&text, &path); // STRIASNAPSHOTEDLAUTOSAVE (SR10090): the one read-and-install rule, shared with `recover` (file tail)
    }
}
// ---- STRIAPROXYWATCHLENGTH (LEDGER SR9958): the watch says a reloaded file's length; `reel-length` adopts it (named tail block) ----
// SR9026's watch reloads a reel whose file changed on disk, but the document's `Source.duration` (every trim, handle and
// `validate` limit) stayed the old length silently. RULES:
// * SAY: on a reload (acting input, idle clock, `watch_wake`, `relink`: all `watch_sources`) where the file's own length
//   moved (`SourceIndex::duration` before and after the reopen differ, both known) and differs from the document's, the
//   reel's note part gains `, <now> ticks (the document reads <old>)`. Nothing is committed: no undo step, the document
//   clean (a reload can come from the idle clock with no user act).
// * ADOPT: the typed word `reel-length <reel>` (reached through `Face::verb`; not in VERBS, no button, no key) sets the
//   document's length to the open file's through timeline_core `EditorState::set_source_lengths`: ONE commit, history word
//   `reel-length`. The note reads `reel-length: A: <now> ticks (was <old>)`, or `reel-length: A: <n> ticks, already the
//   file's length` (nothing committed). Refused on `last_error` as `reel-length: <reel>: <why>`: the usage, no such reel,
//   no media open for the reel, a sequence reel (its length is the `seqrate` word's), and a clip past the file's end
//   naming both lengths. Facts: a sequence reel is not watched (its files are not in `reel_paths`); a reel with no media
//   before the reload (lost at open) says no length clause (no length moved).

/// STRIAPROXYWATCHLENGTH: the `reel-length` word's usage line.
const REEL_LENGTH_USAGE: &str = "reel-length: usage: reel-length <reel>";
/// STRIAPROXYWATCHLENGTH: the refusal for a reel the document does not hold.
const REEL_LENGTH_NO_REEL: &str = "no such reel";
/// STRIAPROXYWATCHLENGTH: the refusal for a reel with no media open (a title, or a file that never opened).
const REEL_LENGTH_NO_MEDIA: &str = "no media open for the reel";
/// STRIAPROXYWATCHLENGTH: the refusal for a sequence reel.
const REEL_LENGTH_SEQ: &str = "a sequence reel: its length is the seqrate word's";
/// STRIAPROXYWATCHLENGTH: the tail of the refusal when a clip runs past the file's end.
const REEL_LENGTH_PAST: &str = "a clip runs past the file's end";
/// STRIAPROXYWATCHLENGTH: the note when the document already reads the file's length.
const REEL_LENGTH_SAME: &str = "already the file's length";
/// STRIAPROXYWATCHLENGTH: the watch clause's words before the document's length.
const WATCH_LENGTH_DOC: &str = "the document reads";

impl Face {
    /// STRIAPROXYWATCHLENGTH: each reloaded reel (reel, ticks before, ticks after) whose file's length moved and differs
    /// from the document's gains the length clause on its `<reel>: reloaded ` part. Reads only; commits nothing.
    pub(super) fn watch_length(&self, lengths: Vec<(String, Option<i64>, Option<i64>)>, parts: &mut [String]) {
        for (reel, was, now) in lengths {
            let (Some(was), Some(now)) = (was, now) else { continue };
            if was == now {
                continue;
            }
            let Some(old) = self.state.timeline.source_by_reel(&reel).map(|s| s.duration) else { continue };
            if old == now {
                continue;
            }
            let head = format!("{reel}: reloaded ");
            if let Some(p) = parts.iter_mut().find(|p| p.starts_with(&head)) {
                p.push_str(&format!(", {now} ticks ({WATCH_LENGTH_DOC} {old})"));
            }
        }
    }
    /// STRIAPROXYWATCHLENGTH: the `reel-length <reel>` word; `None` for any other word.
    pub(super) fn reel_length_verb(&mut self, v: &str) -> Option<bool> {
        let rest = v.strip_prefix("reel-length")?;
        if !rest.is_empty() && !rest.starts_with(' ') {
            return None;
        }
        let mut it = rest.split_ascii_whitespace();
        let (Some(reel), None) = (it.next(), it.next()) else {
            self.notes.error = Some(REEL_LENGTH_USAGE.into());
            return Some(true);
        };
        let reel = reel.to_string();
        match self.reel_length(&reel) {
            Ok(n) => {
                self.notes.error = None;
                self.notes.set(Some(format!("reel-length: {reel}: {n}")));
            }
            Err(e) => self.notes.error = Some(format!("reel-length: {reel}: {e}")),
        }
        Some(true)
    }
    /// STRIAPROXYWATCHLENGTH: the document's length of `reel` set to its open file's in ONE commit; the note's words, or
    /// the refusal's.
    fn reel_length(&mut self, reel: &str) -> Result<String, String> {
        let s = self.state.timeline.source_by_reel(reel).ok_or(REEL_LENGTH_NO_REEL)?;
        let (src, old) = (s.id, s.duration);
        if self.sources.seq_added(src).is_some() {
            return Err(REEL_LENGTH_SEQ.into());
        }
        let now = timeline_core::SourceIndex::duration(&*self.sources, src).ok_or(REEL_LENGTH_NO_MEDIA)?;
        if now == old {
            return Ok(format!("{now} ticks, {REEL_LENGTH_SAME}"));
        }
        let r = self.state.set_source_lengths(&[(src, now)]).map_err(|e| e.to_string())?;
        match r.first().map(|(_, r)| *r) {
            Some(Ok(_)) => Ok(format!("{now} ticks (was {old})")),
            Some(Err(EditError::OutOfSource)) => Err(format!("the file lasts {now} ticks, the document {old}; {REEL_LENGTH_PAST}")),
            Some(Err(e)) => Err(e.to_string()),
            None => Err(REEL_LENGTH_NO_REEL.into()),
        }
    }
}
