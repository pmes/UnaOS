// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Stria — face (a part of `nle_face`). STRIA-FACE-FILE-CAP (LEDGER SR1549): nle_face.rs lines 20339-21239,
//! the blocks STRIAUNDOSTATUSJUMP to STRIAWORDROAD, moved whole.

use super::*;

// ---- STRIAUNDOSTATUSJUMP (LEDGER SR9934): the jump's landing line carries both depths (named tail block) ----
// NLE-UNDO-STATUS-JUMP. `undo <n>` / `redo <n>` run timeline_core's ONE jump rule (`EditorState::undo_jump_word`, its line
// and the kernel Player's line unchanged); when the jump moved the stacks, the face's landing line gains SR9311's depth
// words: `undo 2: back to before "delete" (1 back, 2 forward)`. A refusal moves nothing and reads as before. The depth
// words live in ONE fn, `depths_text`, which SR9311's bare `undo` / `redo` note also reads.

impl Face {
    /// STRIAUNDOSTATUSJUMP: `<u> back, <r> forward`, the two stacks' depths now.
    pub(super) fn depths_text(&self) -> String {
        timeline_core::face::notes::depths_text(&self.state) // STRIAFACENOTES (SR1321): timeline_core::face's
    }

    /// STRIAUNDOSTATUSJUMP: the jump's line from the one core rule, with the depths when it moved; `None` for any other
    /// word.
    pub(super) fn undo_jump_status(&mut self, v: &str) -> Option<String> {
        let was = (self.state.undo_depth(), self.state.redo_depth());
        let line = self.state.undo_jump_word(v)?;
        if (self.state.undo_depth(), self.state.redo_depth()) == was {
            return Some(line);
        }
        Some(format!("{line} ({})", self.depths_text()))
    }
}
// ---- STRIATCENTRYFADE (LEDGER SR9904): fade lengths through the typed timecode reader (named tail block) ----
// `fade-in` / `fade-out` / `fade-both <tc>` ride SR9097's `Face::tc_amount_verb` (called first by SR838's `clip_audio_verb`,
// which the dispatch reaches before `tc_amount_verb`'s own place): the length reads through `timeline_core::edl::tc_entry`
// (unsigned, so `+` / `-` is refused by its own shape text; the owed text said `tc_delta`, but a length has no direction),
// the integer word then goes through the one dispatch (ONE commit) and a fault is named on `last_error`. An integer or a
// text with no `:` / `;` keeps the old road byte for byte. The core road (editor.rs `ticks_of`) reads the same `tc_entry`.
// FOLD NOTE: SR9902 (STRIATCENTRYNUDGE) adds a `nudge` arm to `tc_amount_verb`'s match: the union keeps both new arm lines.

/// STRIATCENTRYFADE (SR9904): the typed reader for `word`'s amount: `tc_entry` (unsigned) for a fade length, else `tc_delta`.
pub(super) fn amount_reader(word: &str) -> fn(&str, &Timeline) -> Result<i64, String> {
    if word.starts_with("fade-") { timeline_core::edl::tc_entry } else { timeline_core::edl::tc_delta }
}

#[cfg(test)]
mod striatcentryfade_tests {
    use super::*;

    /// A fade length reads unsigned through `tc_entry`; the other amount words keep `tc_delta`'s sign.
    #[test]
    fn striatcentryfade_amount_reader_picks_the_unsigned_reader() {
        let tl = Timeline::new(25);
        assert_eq!(amount_reader("fade-in")("00:00:01:00", &tl), Ok(25));
        assert!(amount_reader("fade-both")("-00:00:00:05", &tl).is_err(), "a length takes no sign");
        assert!(amount_reader("fade-out")("+00:00:00:05", &tl).is_err());
        assert_eq!(amount_reader("slip")("-00:00:00:05", &tl), Ok(-5));
        assert_eq!(amount_reader("rtrim in")("+00:00:00:05", &tl), Ok(5));
    }
}
// ---- STRIAMARKSELNOTETC (LEDGER SR9817): the face's private tc copies call THE tc rule (named tail block) ----
// NLE-MARK-SELECTION-NOTE-TC. Every private fn here whose body was the `timeline_core::editor::jump_tc` rule (timecode on
// an integer fps, else the bare tick) is a one-line delegate of it: `span_tc`, `center_tc`, `selection_tc`,
// `clip_info_time`, `track_info_time`, `transition_info_tc`, `playhead_info_time`, `view_info_time`, `clipboard_len`.
// Left alone (a different rule): `info_time` (`<t> ticks`), `tick_words` (`(tick <t>)`), `clip_info_len` / `gaps_len` /
// `sources_len_words` (`tick(s)`), `mark_text` (`unset`, takes fps), `gaps_at` (takes fps), `doc_info_tc` (fps else 25).
// ---- STRIATCENTRYMARKER (LEDGER SR9915): marker-move reads a typed position or a signed amount (named tail block) ----
// NLE-TC-ENTRY-MARKER. `marker-move <tc>` (any argument holding `:` or `;`; `tc_amount_verb`'s one arm) reads through
// `goto_target`, THE position-or-relative fn over `edl::tc_entry` / `edl::tc_delta`: `marker-move 00:00:01:00` absolute
// (the drop-frame label on a 29.97 / 59.94 base), `marker-move +00:00:00:08` / `-00:00:00:05` from the marker at the
// playhead. The tick re-enters `Face::verb` as `marker-move <tick>` (`marker_step_verb` -> `EditorState::step_marker`,
// ONE commit, its note and refusals). A bad timecode is refused by the reader's own text; a relative move below 0 by
// `MARKER_TC_BEFORE`. An integer or a text with no `:` / `;` keeps the old road.

/// STRIATCENTRYMARKER (SR9915): the refusal tail of a relative `marker-move` that lands below tick 0.
const MARKER_TC_BEFORE: &str = "lands before the start";

impl Face {
    /// STRIATCENTRYMARKER (SR9915): `marker-move <x>` with a timecode `x`: the tick through [`goto_target`], then
    /// `marker-move <tick>` through [`Face::verb`]; a refusal is `last_error`. Always taken.
    pub(super) fn marker_tc_verb(&mut self, x: &str) -> bool {
        match goto_target(x, self.state.playhead, &self.state.timeline) {
            Ok(t) if t >= 0 => self.verb(&format!("marker-move {t}")),
            Ok(_) => {
                self.notes.error = Some(format!("marker-move: {x} {MARKER_TC_BEFORE}{}", usage_tail("marker-move")));
                true
            }
            Err(m) => {
                self.notes.error = Some(format!("marker-move: {m}{}", usage_tail("marker-move")));
                true
            }
        }
    }
}
// ---- STRIATRANSSTEPNOTEFOLD (LEDGER SR9901): one transition length phrase (named tail block) ----
// SR991's length note (`Face::transition_note`) and SR9291's step note (`Face::transition_seek_line`) both word a
// transition's length; this fn is the one phrase they share: `HH:MM:SS:FF (<n> ticks)` (`edl::timecode` at the
// timeline's integer fps), `<n> ticks` off a 1/fps time base. Every existing text is byte-identical.


#[cfg(test)]
mod striatransstepnotefold_tests {
    use super::*;

    /// At 25 fps 5 ticks read `00:00:00:05 (5 ticks)`; off a 1/fps time base (1001/30000) they read `5 ticks`.
    #[test]
    fn striatransstepnotefold_phrase_both_forms() {
        let mut tl = Timeline::new(25);
        assert_eq!(transition_len_phrase(&tl, 5), "00:00:00:05 (5 ticks)");
        tl.tb = timeline_core::Timebase { num: 1001, den: 30000 };
        assert_eq!(tl.fps(), None);
        assert_eq!(transition_len_phrase(&tl, 5), "5 ticks");
    }
}
// ---- STRIACLIPFINDMARKER (LEDGER SR9805): find-clip @<text> usage and refusals (named tail block) ----
// NLE-CLIP-FIND-MARKER. `find-clip @<marker text>` rides the parent's road: timeline_core's `Timeline::find_reel` reads an
// `@`-led text as the clips at every marker whose name holds the rest, so `EditorState::find`, the note
// (`find-clip: 2 clips of @intro`) and find-next / find-prev are the parent's. This block holds the ONE usage text (the bare
// word and a bare `@`) and the `@` form's refusals, each a true text: no marker at all, no name holding the text, no clip
// at the markers that hold it. A refusal leaves the selection and the playhead; nothing is committed.


impl Face {
}

// ---- STRIAPLAYMARKSLOOPRULER (LEDGER SR9874): the looped span on the ruler (named tail block) ----
// While `loop-marks` repeats (SR9328's `Around.loop_from` set), the ruler carries a LOOP_BAND_H px band in view's GUIDE (the
// mark columns' and the export band's token) over the looped span, at rows `tracks_y - 5 .. tracks_y - 3`: above the short
// ticks and SR694's export band, below the labels and the marker triangles. It rides the face's ONE ruler overlay chain
// (`Face::paint`, after the cached band), inside `paint_marks` so the mark columns stay on top. The span is ONE rule,
// `marks_loop_span`, which SR9349's `marks_loop_line` reads too. The band always covers the columns `x_of(from)` through
// `x_of(to)` inclusive, so a span narrower than one pixel paints the one column its two ends share; a span partly off the
// canvas is clipped by `Canvas::rect`, one wholly off paints nothing. Not looping paints nothing: every golden is unchanged.
// View only: no undo step, the document not dirtied. The kernel Player has no loop-marks (NLE-PLAY-MARKS-LOOP-KERNEL).

/// STRIAPLAYMARKSLOOPRULER: the loop band's height (px) on the ruler.
pub const LOOP_BAND_H: u32 = 2;

impl Face {
    /// STRIAPLAYMARKSLOOPRULER: `(from, to)` of the looped span while `loop-marks` repeats (to never past the programme
    /// end); `None` otherwise.
    pub fn marks_loop_span(&self) -> Option<(i64, i64)> {
        let a = self.around?;
        let from = a.loop_from?;
        Some((from, a.stop_at.min(self.state.timeline.end())))
    }
}

/// STRIAPLAYMARKSLOOPRULER: the loop band over a painted canvas: rows `tracks_y - EXPORT_BAND_H - LOOP_BAND_H - 1 ..
/// tracks_y - EXPORT_BAND_H - 1`, columns `x_of(from) ..= x_of(to)` (clipped to the canvas), in view's `GUIDE`. `None`
/// paints nothing.
pub fn paint_loop_band(px: Vec<u8>, l: Layout, order: PixelOrder, span: Option<(i64, i64)>) -> Vec<u8> {
    let Some((from, to)) = span else { return px };
    let mut c = Canvas { w: l.w, h: l.h, order: vo(order), px };
    let y1 = l.tracks_y as i64 - EXPORT_BAND_H as i64 - 1;
    c.rect(l.x_of(from), y1 - LOOP_BAND_H as i64, l.x_of(to) + 1, y1, view::GUIDE);
    c.px
}

// ---- STRIATRACKDUPMETERS (LEDGER SR10121): the meters follow a track-list word through its track map (named tail block) ----
// NLE-TRACK-DUP-METERS: the meters (`MixMeters`), their holds and latches (`MeterHold`) are keyed by track index and reset
// only at a seek / restart, so `track-dup` (or `track+` / `track-` / `track-up` / `track-down`, or a plain `undo` / `redo` of
// one) while playing left a reading on its old index: painted in another track's row, its own track restarted from silence.
// `Face::verb` takes `(commits(), undo_depth())` before the word; after it, timeline_core's `EditorState::track_step` names
// the ONE step's SR955 `TrackMap` and its direction (no field: read from the undo / redo maps), and both remap through
// it. A word that made no step or a plain edit moves nothing. STRIATRACKDUPMETERSDRAG (SR10181): the steps are read by
// `EditorState::track_steps` and composed by applying each step's existing `fwd` / `inv` in step order, so a multi-step
// word (`undo <n>` / `redo <n>` through `undo_jump_verb`; `undo-all`, `redo-all`, `undo-saved`, `redo-saved` through this
// hook) moves them too; the header drag's release (`release_track_header`, a click road) calls this fn as well. Steps
// that are not all one direction (a mix of undo and commit) or several commits at UNDO_MAX read `None`: the meters stay
// as before (NLE-TRACK-DUP-METERS-MAX owed).
impl Face {
    /// STRIATRACKDUPMETERS: the meters, holds and latches through the track maps of the steps since `mark`.
    pub(super) fn meters_follow(&mut self, mark: (usize, usize)) {
        let Some((s, fwd)) = self.state.track_steps(mark.0, mark.1) else {
            return;
        };
        let maps: Vec<timeline_core::editor::TrackMap> = s.iter().flatten().copied().collect();
        if maps.is_empty() {
            return;
        }
        let f = |t: usize| maps.iter().try_fold(t, |t, m| if fwd { m.fwd(t) } else { m.inv(t) });
        self.meters.retrack(&f);
        self.meter_hold.retrack(&f);
    }
}
#[cfg(test)]
mod striatrackdupmeters_tests {
    use super::*;
    /// The meter keys of the face, in order.
    fn keys(face: &Face) -> Vec<Option<usize>> {
        face.meters().levels().iter().map(|l| l.track).collect()
    }
    /// synth_fixture (V1 = 0, A1 = 1), V1's first clip selected, playing one tick: A1's meter is key 1. `track-dup` puts
    /// the copy V1' at 1 (`TrackMap::Insert(1)`: fwd(1) = 2, hand-worked), so A1's meter is key 2 with the SAME reading
    /// and the hold moved with it (no key 1 left to paint in V1''s row); `undo` brings it back to key 1 (inv(2) = 1).
    #[test]
    fn striatrackdupmeters_meters_follow_dup_and_undo() {
        let (tl, src) = synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let _ = face.state.select(0, 0);
        face.verb("play");
        assert!(face.tick());
        face.meter_hold_tick();
        assert_eq!(keys(&face), vec![Some(1), None]);
        let a1 = face.meters().levels()[0];
        assert!(face.verb("track-dup"));
        assert!(face.notes.error.is_none(), "{:?}", face.notes.error);
        assert_eq!(face.state.timeline.tracks.len(), 3);
        assert_eq!(keys(&face), vec![Some(2), None], "A1's meter follows A1 to index 2");
        let moved = face.meters().levels()[0];
        assert_eq!((moved.peak_db, moved.rms_db), (a1.peak_db, a1.rms_db), "the same meter, not one from silence");
        assert!(face.meter_hold.held().iter().all(|h| h.0 != Some(1)), "no hold left on V1''s row");
        assert!(face.meter_hold.held().iter().any(|h| h.0 == Some(2)), "A1's hold moved with it");
        assert!(face.verb("undo"));
        assert_eq!(face.state.timeline.tracks.len(), 2);
        assert_eq!(keys(&face), vec![Some(1), None], "undo takes A1's meter back to index 1");
        assert!(face.meter_hold.held().iter().all(|h| h.0 != Some(2)), "no hold past the last track");
        println!("striatrackdupmeters: A1's meter 1 -> 2 at track-dup, 2 -> 1 at undo, reading and hold kept");
    }
    /// A plain edit (`split`) while playing moves no meter key.
    #[test]
    fn striatrackdupmeters_plain_edit_moves_nothing() {
        let (tl, src) = synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        face.verb("play");
        assert!(face.tick());
        let before = keys(&face);
        let _ = face.state.select(0, 1);
        face.state.seek(15);
        face.verb("split");
        assert_eq!(keys(&face), before);
    }
    // ---- STRIATRACKDUPMETERSDRAG (LEDGER SR10181): the header drag and the undo jump move the meters too (tests) ----
    /// The (peak, rms) reading on key `k`, if a meter stands there.
    fn reading(face: &Face, k: usize) -> Option<(f64, f64)> {
        face.meters().levels().iter().find(|l| l.track == Some(k)).map(|l| (l.peak_db, l.rms_db))
    }
    /// The held value on key `k`, if a hold stands there.
    fn hold(face: &Face, k: usize) -> Option<f64> {
        face.meter_hold.held().iter().find(|h| h.0 == Some(k)).map(|h| h.1)
    }
    /// synth_fixture, `headers`, `track+ audio` (A2 empty at 2), A1's first clip selected, playing one tick: A1's meter on
    /// key 1. A1's header pressed and released on A2's: `move_track_to(1, 2)` tags Move(1, 2, 0b110), move_slot takes 1 to
    /// 2 (hand-worked), so A1's reading and hold are on key 2 after the release; a plain `undo` takes them back to key 1.
    /// Written, not run.
    #[test]
    fn striatrackdupmetersdrag_header_drag_moves_meters() {
        let (tl, src) = synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let input = |w: &str| SMessage::Input { target: SURFACE.into(), text: w.into() };
        let button = |down: bool, x: f64, y: f64| SMessage::BrowserButton { down, x, y, mods: 0, surface: 0 };
        assert!(face.on(&input("headers")));
        assert!(face.on(&input("track+ audio")));
        face.state.select(1, 0).unwrap();
        face.verb("play");
        assert!(face.tick());
        face.meter_hold_tick();
        let a1 = reading(&face, 1).expect("A1 metered on key 1");
        let h1 = hold(&face, 1).expect("A1 held on key 1");
        let l = face.layout();
        let mid = |row: usize| l.row_y(row) as f64 + 1.0;
        face.on(&button(true, 5.0, mid(1)));
        assert!(face.on(&button(false, 5.0, mid(2))));
        assert_eq!(face.notes.error.take().as_deref(), Some("track drag: A1 below A2"));
        assert_eq!(reading(&face, 2), Some(a1), "A1's meter follows A1 to index 2");
        assert_eq!(hold(&face, 2), Some(h1), "A1's hold moved with it");
        assert!(face.verb("undo"));
        assert_eq!(reading(&face, 1), Some(a1), "undo takes A1's meter back to index 1");
        assert_eq!(hold(&face, 1), Some(h1));
        println!("striatrackdupmetersdrag: header drag A1 -> A2's slot moves A1's meter 1 -> 2, undo 2 -> 1");
    }
    /// synth_fixture, V1's first clip selected, playing one tick (A1 on key 1). `track-dup` (Insert(1)) moves it to 2;
    /// `track+ audio` (Insert(3)) leaves it at 2. `undo 2`: inv(3) keeps 2, then inv(1) takes it to 1 (hand-worked), and
    /// no meter is left past A1; `redo 2`: fwd(1) = 2, fwd(3) keeps 2. Written, not run.
    #[test]
    fn striatrackdupmetersdrag_undo_jump_composes() {
        let (tl, src) = synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let _ = face.state.select(0, 0);
        face.verb("play");
        assert!(face.tick());
        let a1 = reading(&face, 1).expect("A1 metered on key 1");
        assert!(face.verb("track-dup"));
        assert!(face.verb("track+ audio"));
        assert_eq!(face.state.timeline.tracks.len(), 4);
        assert_eq!(reading(&face, 2), Some(a1));
        assert!(face.verb("undo 2"));
        assert_eq!(face.state.timeline.tracks.len(), 2);
        assert_eq!(reading(&face, 1), Some(a1), "the jump takes A1's meter back to index 1");
        assert!(keys(&face).iter().all(|k| k.is_none_or(|k| k < 2)), "no meter past the last track");
        assert!(face.verb("redo 2"));
        assert_eq!(reading(&face, 2), Some(a1), "the jump forward takes it to index 2 again");
        println!("striatrackdupmetersdrag: undo 2 composes inv(3), inv(1): A1's meter 2 -> 1; redo 2: 1 -> 2");
    }
}
// ---- STRIASNAPSHOTEDLAUTOSAVE (LEDGER SR10090): the autosave carries the kept versions; recover installs them (named tail block) ----
// The autosave text (`doc_text`) is `edl::write_kept` over the timeline as saved and the store's versions as `save` writes
// them (STRIASEQAUTOSAVE SR10161: `snapshot_doc`, `seq_rated` / `seq_doc_rel` per version; no longer raw). `recover` (and
// `recover 1`), after its one commit succeeded, reads the same file's `* UNA SNAPSHOT` lines through the one installer the
// open uses: `edl::parse_kept`, then `EditorState::keep_snapshots` (the parent's keep rule, re-keyed by reel, no commit).
// The store is MERGED: a same name is replaced by the autosave's, every other version stays, so a version dropped in the
// lost session comes back when the document still holds it. A refused recover (lock, parse, "matches the timeline")
// installs nothing. A keep or drop alone writes no autosave (the counts are commits): owed NLE-SNAPSHOT-EDL-AUTOSAVE-KEEP.

impl Face {
    /// STRIASNAPSHOTEDLAUTOSAVE: the kept versions in `text` (read from `path`) installed on the store; a refusal reads
    /// `snapshots: <path>: <why>` on the message row unless an error already stands there (the versions before it kept).
    pub(super) fn install_snapshots(&mut self, text: &str, path: &std::path::Path) {
        let fps = self.state.timeline.fps().unwrap_or(25);
        let r = timeline_core::edl::parse_kept(text, fps).map_err(|e| e.to_string()).and_then(|kept| self.state.keep_snapshots(kept).map_err(|e| e.to_string()));
        if let Err(e) = r {
            if self.notes.error.is_none() {
                self.notes.error = Some(format!("{SNAPSHOT_LOAD}: {}: {e}", path.display()));
            }
        }
    }
}

// ---- STRIABINLOSTRANGEMOVE (LEDGER SR10110): a move on a lost sequence row asks no repaint (named tail block) ----
// No fn of its own: SR9025's `Face::bin_move` narrows its `changed` by `Face::bin_bar` (SR10150), the one bar rule SR10030's
// `bin_range_paint` asks, so a range move on a lost row (whose bar never paints) stores its x and returns false.

// ---- STRIAPROXYSAVEFRAME (LEDGER SR10142): a saved frame reads the original, never the proxy (named tail block) ----
// SR882's rule: only the preview decodes a source's attached proxy (`RenderSink::proxy`), so an export reads the original.
// A saved frame (`frame`, `nle frame`: SR830's "export frame") is an export: `save_frame` asks `preview_as` with the proxy
// off, while `preview` and the paint's `preview_in` ask with it on. ONE projection (`preview_as`), ONE render-a-tick body
// (`frame_in`, the `OneFrame` sink carrying the flag): the bytes without a proxy attached are the same either way.

/// STRIAPROXYSAVEFRAME (SR10142): the frame tick `t` shows over the timeline's video projection (the playing view, its one
/// copy), an attached proxy decoding when `proxy` (the preview) and never otherwise (a saved frame).
pub fn preview_as(tl: &Timeline, sources: &Sources, t: i64, proxy: bool) -> Result<Option<Still>, RenderError> {
    preview_told(tl, sources, t, proxy).map(|(still, _)| still)
}

/// [`preview_as`], and whether the frame stands for a lost picture of the film (SR10962).
pub(super) fn preview_told(tl: &Timeline, sources: &Sources, t: i64, proxy: bool) -> Result<(Option<Still>, bool), RenderError> {
    let video = video_of(&tl.playing()); // STRIAPERFMORE (SR974): the one video projection the still depends on (file tail); STRIACLIPOFFMORE (SR9219): the preview's one copy is the playing view (timeline_core `Timeline::playing`)
    frame_told(&video, sources, t, proxy) // STRIACLIPONKERNEL (SR9264): the one render-a-tick body
}

/// STRIAPROXYSAVEFRAME (SR10142): the render-a-tick body (moved from `preview_in`): `video` holds only video tracks; `None`
/// when it has no track or nothing sizes a frame there. `proxy` is the sink's answer to `RenderSink::proxy`.
pub(super) fn frame_in(video: &Timeline, sources: &Sources, t: i64, proxy: bool) -> Result<Option<Still>, RenderError> {
    frame_told(video, sources, t, proxy).map(|(still, _)| still)
}

/// [`frame_in`], and whether the frame stands for a lost picture of the film (SR10962).
fn frame_told(video: &Timeline, sources: &Sources, t: i64, proxy: bool) -> Result<(Option<Still>, bool), RenderError> {
    if video.tracks.is_empty() {
        return Ok((None, false));
    }
    let mut sink = OneFrame(None, proxy);
    match render(video, t..t + 1, sources, &mut sink) {
        Ok(r) => Ok((sink.0, r.lost_pictures > 0)),
        Err(RenderError::NoSize) => Ok((None, false)),
        Err(e) => Err(e),
    }
}

// ---- STRIABINRANGEMINMOVE (LEDGER SR10150): a range move repaints only when its bar changes (named tail block) ----
// SR9025's range-min rule and SR10019's lost rule, lifted from SR10030's `bin_range_paint` guard into ONE fn, `Face::bin_bar`,
// which the painter and `Face::bin_move` both ask: a move under `view::BIN_RANGE_MIN` (or on a lost row) paints no bar, so it
// returns false. A bar move past the strip ends returns false too: `bin_bar` clamps to `view::bin_strip` (NLE-BIN-RANGE-CLAMP-MOVE BUILT by SR10174).

// STRIAFACEBINB (LEDGER SR1310): this block's fns moved to timeline_core::face (face/bin.rs); `Face::bin_input` hands it the face's facts and `Face::binned` performs its answer.

// ---- STRIASEQAUTOSAVE (LEDGER SR10161): the autosave is save's text, sequence reels and versions included (named tail block) ----
// No fn of its own. `doc_text` writes what `save` writes: the timeline as saved (`doc_timeline`) through nle.rs
// `Sources::seq_rated` (each open sequence reel's rate, pattern and frame size) and `seq_doc_rel` (a pattern or media path
// under the document's folder written relative to it), the kept versions through `snapshot_doc`; `save` writes
// `doc_text`'s bytes, so the two cannot disagree. The path handed to `seq_doc_rel` is the DOCUMENT's (`doc_path`), and the
// autosave sits beside it (`autosave_path`: same folder), so a relative pattern names the same files when `recover` reads
// it back: the model keeps the text, as an open does, and every later reader (the next open's `seq_doc_resolve`,
// `seq_reopen` on undo / redo, `media_doc_paths`) joins it onto that same folder. Before, a reel imported in the lost
// session (`seq`) recovered with no pattern and the next save dropped it. `autosave.written` still holds the live
// timeline (pending / tick compare unchanged). NLE-SEQ-AUTOSAVE-OPEN BUILT by SR10177 (`recover` runs SR9196's
// `seq_follow`, which opens a recovered sequence reel the face's Sources lack: file tail).
// ---- STRIAELIDEFOLD (LEDGER SR10169): the entry hint elides through the core's one rule (named tail block) ----
// NLE-CLIP-NAME-ELIDE-FOLD: `elide_hint` is a one-line call into `view::elide` over the shaper's width and
// `ENTRY_ELLIPSIS` reads `view::ELLIPSIS`; the hint and the `words` note paint the same strings as before.

#[cfg(test)]
mod striaelidefold_tests {
    use super::*;

    /// Hand-worked with one px per char, s = "in [<timecode|frames>]" (22 chars): at 22 it fits whole; at 10 the head
    /// "in [<time" + U+2026 is 10 wide; at 4 the head "in " trims to "in" + U+2026 (3 wide). Written, not run.
    #[test]
    fn striaelidefold_hint_rides_core() {
        assert_eq!(ENTRY_ELLIPSIS, '\u{2026}');
        let s = "in [<timecode|frames>]";
        let f = |x: &str| x.chars().count() as f32;
        assert_eq!(view::elide(s, 22.0, f), s);
        assert_eq!(view::elide(s, 10.0, f), "in [<time\u{2026}");
        assert_eq!(view::elide(s, 4.0, f), "in\u{2026}");
        let st = TextStyle::new(&["sans"], 11.0);
        for w in [f32::MAX, st.width(s) / 2.0] {
            assert_eq!(elide_hint(&st, s, w), view::elide(s, w, |t| st.width(t)), "{w}");
        }
    }
}
// ---- STRIATHUMBSTRIPWANT (LEDGER SR10173): every face's fill marks the keys its paint wants (named tail block) ----
// SR9044's `want` marking was lost at SR9019's fold: `fill`'s `have` closure only read the map, and SR9935's `end_paint`
// marks a served face only, so an unserved face's `wanted` stayed empty and `insert` evicted oldest-first, visible or not.
// `fill`'s one loop now lends `wanted` to `view::thumb_want`'s `have` closure (a RefCell: the closure is `&dyn Fn`), the
// shape of 0644ff7c6 (STRIAREPAIRFACE ruling 11, the seat line): every head / tile key the paint asks about is marked, then
// the same keyed test. `end_paint` is unchanged: a served face marks through both, the same visible set.

#[cfg(test)]
mod striathumbstripwant_tests {
    use super::*;
    use timeline_core::SourceId;

    /// Hand-worked (written, not run): Layout 320x160, one video track (zoom 8, t0 0): clip A (src a, 0..10 at 0) body x
    /// 1..79, clip B (src b, 0..10 at 10) body x 81..159; no media, so each head caches None with no decode.
    #[test]
    fn striathumbstripwant_unserved_paint_spares_a_wanted_head() {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("a", 10);
        let b = tl.add_source("b", 10);
        let v = tl.add_track(Kind::Video);
        tl.tracks[v].clips.push(Clip::new(a, 0, 10, 0));
        tl.tracks[v].clips.push(Clip::new(b, 0, 10, 10));
        let sources = Sources::new(&tl);
        let st = EditorState::new(tl.clone());
        let l = Layout::of(320, 160, &st);
        let mut t = Thumbs::default();
        t.insert((a, 0), None);
        t.fill(&tl, &sources, l);
        let both: std::collections::BTreeSet<(SourceId, i64)> = [(a, 0), (b, 0)].into_iter().collect();
        assert_eq!(t.wanted, both, "paint 1 marked both heads it asked about");
        t.map.remove(&(b, 0));
        let junk = SourceId(9);
        for i in 0..255 {
            t.insert((junk, i), None);
        }
        assert_eq!(t.map.len(), THUMB_CACHE, "A is the oldest of 256");
        t.fill(&tl, &sources, l);
        assert_eq!(t.map.len(), THUMB_CACHE);
        assert!(t.map.contains_key(&(a, 0)), "the head on screen in both paints was spared");
        assert!(t.map.contains_key(&(b, 0)));
        assert!(!t.map.contains_key(&(junk, 0)), "the oldest unwanted key went instead");
        assert_eq!(t.decodes, 0, "no media: no decode");
        println!("striathumbstripwant: map {} with A spared, (9,0) evicted", t.map.len());
    }
}

// ---- STRIASEQAUTOSAVEOPEN (LEDGER SR10177): recover opens a recovered sequence reel (named tail block) ----
// No fn of its own. `recover_from` keeps the model's reels before its one commit and then runs SR9196's `seq_follow`
// (word `recover`), the one reopen road: `Sources::seq_reopen` -> `add_doc_sequence` -> `add_sequence`, the opener the
// `seq` word uses, the pattern read against the document's folder (SR10161's base). `seq_follow`'s filter now also takes
// an untitled reel absent from `before` that names a pattern and is not open as a sequence, for every caller: an undo or
// redo that brings back such a reel (undo of `purge-unused` over a reel lost at open) tries its pattern again and names a
// refusal `undo: <reel>: <why>`. A refusal on recover reads `recover: <reel>: <why>` and the recover stands; it replaces a
// source-monitor refusal (`view_state_recovered` runs first) and a snapshot refusal yields to it (`install_snapshots`
// writes only when none stands). Busy Sources owe the follow (SR9936). A same-session recover reopens a reel already open
// at that pattern, once per recover. The lock guard (SR9836) is untouched; a refused recover follows nothing.
// Owed: NLE-SEQ-SNAPSHOT-RESTORE-OPEN (`snapshot-restore` of a version holding a sequence reel the Sources lack opens nothing).

// ---- REDREVIEW (LEDGER SR10230): a played tick over a video gap, and a picture-less reel said once (named tail block) ----
// SR10226's blind pass (`PlaySink.blind`) plays a gap tick's sound with no still. These tests hold it to one push, one
// meter feed, no still and no error, forward and reverse; a video clip whose source has no video stream is not a gap
// (schedule refuses it: no stream to seek): the tick plays with it off (`nle::picture_off`) and `Face::note_no_picture`
// says `play: <reel> has no picture` once a run.

#[cfg(test)]
mod redreview_gap_tests {
    use super::playaudio_tests::{face, pushes};
    use super::*;
    use crate::nle::SYNTH_RATE;

    const PER: usize = (SYNTH_RATE / 25) as usize;

    /// The synth fixture with V1's B@10 lifted: a video gap 10..20 over A1's B.
    fn gap_face() -> (Face, std::sync::Arc<std::sync::Mutex<Vec<super::playaudio_tests::Ev>>>) {
        let (mut f, log) = face();
        f.state.timeline.tracks[0].clips.remove(1);
        (f, log)
    }

    /// The meters a full fixture (V1 intact: the audio is the same) holds after ONE feed of `range`.
    fn meters_once(range: std::ops::Range<i64>) -> Vec<crate::nle::MeterLevel> {
        let (tl, src) = synth_fixture();
        let mut m = MixMeters::default();
        m.feed(&tl, range, &src).unwrap();
        m.levels()
    }

    /// Forward over the gap at 12: one push of one tick, the same samples a full fixture pushes there, the meters fed once,
    /// no still, no error.
    #[test]
    fn redreview_gap_tick_forward_once() {
        let (mut full, flog) = face();
        full.state.seek(12);
        full.verb("play");
        assert!(full.tick());
        let ahead = pushes(&flog);
        let (mut f, log) = gap_face();
        f.state.seek(12);
        f.verb("play");
        assert!(f.tick());
        assert_eq!(f.notes.error, None);
        let p = pushes(&log);
        assert_eq!(p.len(), 1, "one push for one tick");
        assert_eq!(p[0].len(), 2 * PER);
        assert_eq!(p, ahead, "the gap tick's sound is the full fixture's");
        assert_eq!(f.played().pushed, PER as u64);
        assert_eq!(f.meters().levels(), meters_once(12..13), "the meters fed once");
        assert_eq!(f.play.pending.as_ref().map(|p| (p.0, p.1.is_none())), Some((12, true)), "no still: the preview's gap");
        println!("redreview: gap tick forward -> 1 push of {} frames, meters once, no still", PER);
    }

    /// Reverse over the gap from 13: one push of one tick (the full fixture's 12..13 frames reversed), the meters fed once,
    /// no still, no error.
    #[test]
    fn redreview_gap_tick_reverse_once() {
        let (mut full, flog) = face();
        full.state.seek(12);
        full.verb("play");
        assert!(full.tick());
        let ahead = pushes(&flog).concat();
        let (mut f, log) = gap_face();
        f.state.seek(13);
        assert!(f.on(&SMessage::BrowserText("j".into())));
        assert_eq!((f.playing, f.rate, f.played().live), (true, -1, true));
        assert!(f.tick());
        assert_eq!(f.notes.error, None);
        let p = pushes(&log);
        assert_eq!(p.len(), 1, "one push for one tick");
        assert_eq!(p[0], reversed_frames(&ahead), "the full fixture's sound, frames reversed");
        assert_eq!(f.meters().levels(), meters_once(12..13), "the meters fed once");
        assert_eq!(f.play.pending.as_ref().map(|p| (p.0, p.1.is_none())), Some((12, true)), "no still: the preview's gap");
        assert_eq!(f.state.playhead, 12);
        println!("redreview: gap tick reverse -> 1 push, meters once, no still");
    }

    /// V1's B@10 replaced by C, a reel with sound and no video stream: the first tick on it says `play: C has no picture`,
    /// the next tick of the run says nothing, its sound plays each tick; a new run says it again.
    #[test]
    fn redreview_pictureless_reel_said_once() {
        let (mut tl, _) = synth_fixture();
        let c = tl.add_source("C", 50);
        tl.tracks[0].clips[1] = Clip::new(c, 0, 10, 10);
        let mut src = Sources::new(&tl);
        let (a, b) = (tl.tracks[0].clips[0].src, tl.tracks[1].clips[1].src);
        src.add(a, crate::nle::synth_source(0, 50, 25)).unwrap();
        src.add(b, crate::nle::synth_source(1000, 50, 25)).unwrap();
        let frames = 50 * PER as u64;
        let mut wav = crate::nle_export::wav_header(SYNTH_RATE, 1, frames).to_vec();
        wav.extend((0..frames).flat_map(|i| ((i % 1000) as i16 * 8).to_le_bytes()));
        src.add(c, wav).unwrap();
        let log = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false).with_audio(Box::new(super::playaudio_tests::RecordingOut(log.clone())), SYNTH_RATE);
        f.state.seek(12);
        f.verb("play");
        assert!(f.tick());
        assert_eq!(f.notes.error.take().as_deref(), Some("play: C has no picture"));
        assert!(f.tick());
        assert_eq!(f.notes.error.take(), None, "said once, not every tick");
        let (mut full, flog) = face();
        full.state.seek(12);
        full.verb("play");
        assert!(full.tick() && full.tick());
        assert_eq!(pushes(&log), pushes(&flog), "A1's sound plays each tick, once");
        assert_eq!(f.play.pending.as_ref().map(|p| (p.0, p.1.is_none())), Some((13, true)), "no picture");
        f.verb("play");
        f.state.seek(15);
        f.verb("play");
        assert!(f.tick());
        assert_eq!(f.notes.error.take().as_deref(), Some("play: C has no picture"), "a new run says it again");
        f.verb("play");
        f.state.seek(18);
        assert!(f.on(&SMessage::BrowserText("j".into())));
        assert!(f.tick());
        assert_eq!((f.state.playhead, f.notes.error.take().as_deref()), (17, Some("play: C has no picture")), "reverse too");
        assert!(f.tick());
        assert_eq!(f.notes.error.take(), None, "once a run in reverse");
        println!("redreview: picture-less reel -> said once a run");
    }
}

// ---- H264ENCTWOPASSQCOMPFACE (LEDGER SR1076): the face's rate and two-pass plan words (named tail block) ----
// The face's export took only positional words, so `nle export`'s rate road and its planned pass's four knobs (SR753 / SR766 /
// SR773, gathered by SR790) had no face. The words parse through the lib's ONE parse (`pass2_cli_of`, last wins by
// `Pass2Cli::over`), land on the ONE table's options (`video_named_with`), and a two-pass export runs the lib's ONE first pass
// (`nle_export::pass1_stats`, moved from tools/nle) on the export thread. Owed: H264ENC-TWOPASS-PLAN-WORDS-WITNESS (stria-view's
// export JSON names no knob), NLE-FACE-EXPORT-COMPLETIONS, H264ENC-TWOPASS-QCOMP-KERNEL, H264ENC-TWOPASS-FACE-PROGRESS (the band
// reads 0 through pass 1), NLE-FACE-EXPORT-QP-WORDS (qp / gop / crf / scenecut / aq / hrd).

/// The export's H.264 rate and plan: `opts` the ONE table's options ([`crate::nle_export::video_named_with`]), `two_pass` the
/// planned pass asked for (its first-pass records are made on the export thread). Default = the face's constant-QP export.
#[derive(Debug, Clone)]
pub struct ExportPlan {
    /// `bitrate` and the planned pass's four (`qcomp`, `cplxblur`, `qblur_q8`, `qpstep`); every other field the Default's.
    pub opts: H264Opts,
    /// `two-pass`: the export is planned from a first pass at `opts.bitrate`.
    pub two_pass: bool,
    /// STRIAEXPORTWORDS (SR1419): `mkv` (else MP4) and `crash-safe` (the MP4 written fragmented).
    pub container: Container,
    pub fragmented: bool,
    /// STRIAEXPORTWORDS (SR1419): the choice in words (`Choice::words`) for the result line; empty: the video and audio pair.
    pub said: String,
    /// STRIAEXPORT-FIT (SR1460): `skip-space-check`: start even when the space check refuses.
    pub skip_space: bool,
}

impl Default for ExportPlan {
    fn default() -> Self {
        ExportPlan { opts: H264Opts::default(), two_pass: false, container: Container::Mp4, fragmented: false, said: String::new(), skip_space: false }
    }
}

impl ExportPlan {
    /// STRIAEXPORTWORDS (SR1419): a parsed choice's plan: its H.264 options, its in-process two-pass, its layout and its words.
    pub fn of(c: &export_core::words::Choice) -> Self {
        ExportPlan { opts: c.h264.clone(), two_pass: c.two_pass == TwoPass::InProcess, container: c.container, fragmented: c.fragmented, said: c.words(), skip_space: c.skip_space }
    }
}




/// The export thread's encoder: the ONE table ([`video_named_with`]) with the plan's options; under `two-pass` the lib's first pass
/// ([`pass1_stats`], `<dir>/pass1/` at the table's GOP) runs first and its records plan this pass. A first-pass refusal is the
/// export's (`ExportError::Io`).
pub(super) fn face_video(fmt: &str, tl: &Timeline, span: std::ops::Range<i64>, sources: &Sources, dir: &std::path::Path, plan: ExportPlan, progress: &mut dyn FnMut(u64, u64) -> Result<(), ExportError>) -> Result<Box<dyn VideoEncoder>, ExportError> {
    let ExportPlan { mut opts, two_pass, .. } = plan;
    if two_pass && fmt == "h264" {
        let (num, den) = (tl.tb.num.max(1) as u32, tl.tb.den.max(1) as u32);
        let gop = opts.gop.unwrap_or((den / num).max(1));
        let mut held = None; // H264ENCTWOPASSFACEPROGRESS (SR1093): the closure's own refusal (the face's cancel), handed back unchanged
        let stats = pass1_stats(tl, span, sources, dir, opts.qp, gop, opts.bitrate.unwrap_or_default(), opts.scenecut, opts.aq, Container::Mp4, &mut |n, of| progress(n, 2 * of).map_err(|e| { let s = e.to_string(); held = Some(e); ExportError::Io(std::io::Error::other(s)) }));
        let stats = stats.map_err(|e| held.take().unwrap_or_else(|| ExportError::Io(std::io::Error::other(e))))?;
        opts.two_pass_stats = Some(stats);
    }
    Ok(video_named_with(fmt, tl.tb, opts).expect("a VIDEO_NAMES word"))
}

/// The export verb's rate and plan words as [`ExportPlan`] (the test seam: `export_plan_of("bitrate 400 two-pass qcomp 0.6")`);
/// the positional words are ignored, a refusal is the verb's text after `export: `.
pub fn export_plan_of(words: &str) -> Result<ExportPlan, String> {
    let w: Vec<&str> = words.split_whitespace().collect();
    export_core::words::parse(&w, &crate::nle_export::PRESETS, Road::Face, None).map(|c| ExportPlan::of(&c)).map_err(|e| e.to_string()) // STRIAEXPORTWORDS (SR1419): THE table's parse
}

// ---- NLEFACEEXPORTQPWORDS (LEDGER SR1091): the CLI's rate words on the face's export (named tail block) ----
// SR1076 gave the face's export the two-pass plan words; `nle export`'s rate knobs (`--qp` `--gop` `--crf` `--scenecut [K]`
// `--min-keyint` `--aq [K]` `--hrd`) stayed CLI-only. They are words of `export_plan_words` now, each value through the lib's ONE
// parse (`nle_export::rate_word_into` / `knob_or_default`, moved from tools/nle), onto the ONE table's options. Owed:
// NLE-FACE-EXPORT-COMPLETIONS, H264ENC-TWOPASS-FACE-PROGRESS, NLE-FACE-EXPORT-PRESETS, NLE-FACE-EXPORT-WORDS-ONE-TABLE.
// STRIAEXPORTWORDS (SR1419): this block's parse moved into THE export word table (`export_core::words`); NLE-FACE-EXPORT-WORDS-ONE-TABLE is paid.



// ---- H264ENCTWOPASSFACEPROGRESS (LEDGER SR1093): the hold seam with a plan (named tail block) ----
// SR1076's two-pass export ran its first pass before the job's progress closure existed: the band read 0 and Esc was unread
// for half the export. The first pass now reads the same closure (`nle_export::pass1_stats` through `export_as_with`'s
// `Ticked`), total = 2 x frames under two-pass (pass 1 n, pass 2 frames + n). Owed: NLE-FACE-EXPORT-PASS-WORD (the band has
// no text slot; the message row's `export_line` is the natural one).

impl Face {
    /// [`Face::export_paused_at`] with the export's plan: the job holds after reading `k` (the combined counter: under two-pass
    /// `k <= frames` is a first-pass frame) until it is cancelled.
    pub fn export_paused_plan(&mut self, dir: &std::path::Path, fmt: &str, k: u64, plan: ExportPlan) -> Result<(), String> {
        self.start_export(dir, fmt, Some(k), self.export_range(), AudioOut::Wav, (plan.opts.clone(), 1), plan) // fold3-trunk: the plan's options ride the options tuple (SR871 / SR989), unscaled
    }
}

// ---- NLEFACEEXPORTPASSWORD (LEDGER SR1095): the pass word on the export message row (named tail block) ----
// SR1093 made a two-pass export's reading monotone over passes x frames, so the row read `export: 40 / 70` with no word of
// the pass. `ExportJob.passes` (set once in `start_export`) reaches `job_line` through `export_line_passes`, which composes ON
// `export_line` (its text and pins unchanged): the band, `export_progress` and the cancel line keep the combined reading.
// Owed: NLE-FACE-EXPORT-PASS-JSON (stria-view's `"export"` object gains the pass).


// ---- NLEFACEEXPORTPASSJSON (LEDGER SR1097): the pass on the witness's export object (named tail block) ----
// SR1095 gave the message row the pass word; the witness JSON (stria-view's `export_json`) still carried the combined reading
// only. ONE rule for the pass, `pass_of` (lifted from `export_line_passes`, which reads it), and ONE accessor over it,
// `Face::export_pass`, so the row and the JSON cannot disagree. Owed: NLE-FACE-EXPORT-JSON-SCHEMA (the export object's fields
// listed once for the bench).


impl Face {
    /// The running export's pass `(k, n)` ([`pass_of`] over the job's combined reading), `Some` only while a job with more
    /// than one pass runs (the witness's `"pass"` / `"passes"` fields).
    pub fn export_pass(&self) -> Option<(u8, u8)> {
        let j = self.export.as_ref().filter(|j| j.passes > 1)?;
        let (k, n) = pass_of(j.done.load(Relaxed), j.total.load(Relaxed), j.passes);
        Some((k as u8, n as u8))
    }
}

// ---- KEEPER FOLD (LEDGER SR10233): a rate or plan word beside a preset is refused by the word typed (named tail block) ----
// SR871's `--preset` and SR948's picked preset set the H.264 options whole; SR1076 / SR1091's rate and plan words set them
// one by one. SR10233 refused a rate or plan word beside a preset in force, naming the word and the preset; keeperfix
// (SR10234) made the picked preset's rule ONE (no `--preset`, at most one word, and that word no format or audio word).
// STRIAEXPORTWORDS (SR1419, F4): a preset is a starting point. A word written after it changes that one value (the last
// word written wins, as the CLI already read SR948's `--bitrate` after a crf preset), and the pre-run and result lines
// name the override once (`preset web, with bitrate 4000 in place of its crf`). SR10234's rule is unchanged and lives in
// the table (`export_core::words::picked_preset_in_force`). The tests below keep their names and pin the new answers.

#[cfg(test)]
mod keeperpresetplan_tests {
    use super::*;

    fn choice(words: &str, picked: Option<&str>) -> Result<export_core::words::Choice, export_core::words::Refusal> {
        let w: Vec<&str> = words.split_whitespace().collect();
        export_core::words::parse(&w, &crate::nle_export::PRESETS, Road::Face, picked.and_then(crate::nle_export::preset_named))
    }

    /// STRIAEXPORTWORDS (SR1419, F4; was SR10233's refusal): a rate or plan word beside a named or a picked preset sets its
    /// one value over the preset's, and the choice's words name it once; a plan word the preset leaves without its bitrate is
    /// refused by the table's own sentence.
    #[test]
    fn keeperpresetplan_refused_by_the_word_typed() {
        let c = choice("--preset web scenecut", None).unwrap();
        assert_eq!((c.preset, c.h264.scenecut), (Some("web"), Some(40)));
        assert_eq!(c.words(), "preset web, with scenecut in place of its scenecut: h264 + aac crf=23 aq=10 scenecut=40");
        let c = choice("out --preset web bitrate 400", None).unwrap();
        assert_eq!((c.h264.bitrate, c.h264.crf), (Some(400), None), "bitrate after a crf preset drops its crf");
        assert_eq!(c.words(), "preset web, with bitrate 400 in place of its crf: h264 + aac bitrate=400 aq=10 scenecut=40");
        assert_eq!(choice("--preset web two-pass", None).unwrap_err().to_string(), "two-pass needs bitrate");
        assert_eq!(choice("--preset web hrd", None).unwrap_err().to_string(), "hrd needs bitrate");
        assert_eq!(choice("aq", Some("web")).unwrap().words(), "preset web, with aq in place of its aq: h264 + aac crf=23 aq=10 scenecut=40", "a bare `export aq`: the pick is in force");
        assert_eq!(choice("two-pass", Some("proxy")).unwrap_err().to_string(), "two-pass needs bitrate");
        assert_eq!(choice("bitrate 400 two-pass", Some("proxy")).unwrap().words(), "h264 + wav bitrate=400 two-pass", "keeperfix SR10234: three words, the pick is not in force");
        assert_eq!(choice("out bitrate 400", Some("web")).unwrap().words(), "h264 + wav bitrate=400", "keeperfix SR10234: the pick is not in force");
        assert_eq!(choice("h264 bitrate 400", Some("web")).unwrap().preset, None, "a format word: the pick is not in force");
        assert_eq!(choice("--preset web", None).unwrap().words(), "preset web: h264 + aac crf=23 aq=10 scenecut=40");
        assert_eq!(choice("--preset", None).unwrap_err().to_string(), "--preset: a value is required");
        assert_eq!(choice("out", Some("web")).unwrap().preset, Some("web"));
    }

    /// keeperfix (SR10234): one rule decides whether the picked preset is in force; THE parse applies the pick exactly where
    /// the rule says (the inputs SR10234 pinned, unchanged).
    #[test]
    fn keeperfix_picked_preset_one_rule() {
        let (tl, src) = synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(face.verb("preset web"));
        let picked = face.export_preset().map(|p| p.name);
        assert_eq!(picked, Some("web"));
        for args in [&[][..], &["out"], &["aq"], &["two-pass"], &["h264"], &["wav"], &["out", "bitrate", "400"], &["bitrate", "400"], &["--preset", "proxy"], &["out", "--preset", "proxy"]] {
            let in_force = export_core::words::picked_preset_in_force(args);
            assert_eq!(in_force, matches!(args, [] | ["out"] | ["aq"] | ["two-pass"]), "{args:?}");
            match choice(&args.join(" "), picked) {
                Ok(c) => assert_eq!(c.preset == Some("web"), in_force, "{args:?}"),
                Err(e) => assert!(in_force && args == ["two-pass"], "{args:?}: {e}"),
            }
        }
    }

    /// STRIAEXPORTWORDS (SR1419, F4; was SR10233's refusal through the verb): `export --preset web scenecut` and a picked
    /// preset with a bare `export aq` are taken; with no document path the next word the verb reads is the directory's.
    #[test]
    fn keeperpresetplan_face_refuses_and_starts_nothing() {
        let (tl, src) = synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(face.verb("export --preset web scenecut"));
        assert_eq!(face.notes.error.take().as_deref(), Some("export: no directory (no document path)"));
        assert!(face.export_progress().is_none());
        assert!(face.verb("preset web"));
        assert!(face.verb("export aq"));
        assert_eq!(face.notes.error.take().as_deref(), Some("export: no directory (no document path)"));
        assert!(face.export_progress().is_none());
    }
}

// ---- STRIAKEYSDEFAULT (LEDGER SR1312): the face's help rows are its cached HelpTable (named tail block) ----
#[cfg(test)]
mod keysdefault_tests {
    use super::*;

    /// The cached table equals a fresh build of the face's key table after construction, a keys file and a reopen (the
    /// keys-load road: stria tests/nle.rs `keysdefault_host_help_after_keys_load`), so the per-paint read never shows stale rows.
    #[test]
    fn keysdefault_host_help_cached() {
        let fresh = |f: &Face| timeline_core::keys::help_rows(f.keys());
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(f.help_rows_shown(), fresh(&f));
        assert_eq!(f.help_rows_shown(), help_rows(), "the built-in table's rows");
        f = f.with_keys("q = play\n? = help\n");
        assert!(f.notes.error.is_none(), "{:?}", f.notes.error);
        assert_eq!(f.help_rows_shown(), fresh(&f));
        assert_ne!(f.help_rows_shown(), help_rows(), "a keys file changes the rows");
        let (tl2, src2) = synth_fixture();
        f.reopen(std::path::Path::new("keysdefault-no-such-dir/two.edl"), tl2, src2); // never read or written: reopen is handed the timeline
        assert_eq!(f.help_rows_shown(), fresh(&f), "the carried keys keep their rows");
        assert!(f.keys().iter().any(|k| *k == ("q".to_string(), "play")), "the keys were carried");
    }
}

// ---- STRIAFACENOTES (LEDGER SR1319): the host face's platform facts and its info writes (named tail block) ----
// The info lines are timeline_core::face::info's (FACECORE 4c-iv). What this face hands them is the platform: the reel's
// media summary (its decoded `Sources`, a sequence reel's scan), the document's path and name, the saved timeline and the
// face's timecode unit, through `NoteFacts`. A word road keeps its match and its writes: a `Said::Note` clears the error
// line and stands on the note, a `Said::Error` stands on the error line.
pub(super) struct HostFacts<'a> {
    sources: &'a Sources,
    pcache: &'a PreviewCache,
    seq_count_cache: &'a SeqHoleCache,
    doc_path: &'a Option<std::path::PathBuf>,
    clean: &'a Timeline,
    tc: Option<view::TcUnit>,
    labels: &'a Option<TextStyle>,
    /// The message row's width for a fitted line (`words`): the face's width less the timecode readout's half and 4 px.
    row_w: f32,
    /// The face's canvas and role (`face::picks::lay`), STRIAHOSTROADS P (SR1355).
    canvas: (Role, u32, u32),
}

/// The face's facts over its fields (STRIAHOSTROADS N, SR1353: field borrows, so a word road holding the face's `&mut`
/// states can hold them beside it; `Face::facts` builds the same from a whole-face borrow).
macro_rules! host_facts {
    ($f:expr, $l:expr) => {
        HostFacts { sources: &$f.sources, pcache: &$f.pcache, seq_count_cache: &$f.seq_count_cache, doc_path: &$f.doc_path, clean: &$f.clean, tc: $f.core.tc, labels: &$f.labels, canvas: ($f.pointer_role(), $f.canvas.0, $f.canvas.1), row_w: $l.w as f32 - ((if $f.core.tc.is_some() { $l.w / 2 } else { 0 }) + 4) as f32 }
    };
}

impl Face {
    /// This face's platform facts (`NoteFacts`).
    pub(super) fn facts(&self) -> HostFacts<'_> {
        let l = self.layout();
        host_facts!(self, l)
    }
}

impl timeline_core::face::NoteFacts for HostFacts<'_> {
    fn reel_summary(&self, ed: &EditorState, c: &Clip) -> Option<String> {
        let f = self;
        let s = if f.sources.is_seq(c.src) { f.sources.summary_in(&ed.timeline, c.src) } else { f.pcache.summary(f.sources, c.src) }; // STRIAPERFPREVIEWCACHE (SR918): read once per reel; fold3 r6: a sequence reel's line reads `Sources::summary_in` uncached
        s.map(|s| crate::media::lost_fact(&s, f.sources.lost_pictures(c.src)) + &seq_marks_fact(f.seq_count_cache, &ed.timeline, c.src)) // SR10963: the count grows as the reel is read, so it is not in the kept line; STRIASEQHOLESCOUNTALL (SR9842): SR9194's mark counts on the line
    }
    fn doc_path(&self) -> Option<String> {
        self.doc_path.as_deref().map(|p| p.to_string_lossy().into_owned())
    }
    fn doc_name(&self) -> Option<String> {
        self.doc_path.as_deref().and_then(std::path::Path::file_name).map(|n| n.to_string_lossy().into_owned())
    }
    fn saved(&self) -> Option<&Timeline> {
        Some(self.clean)
    }
    fn tc(&self) -> Option<view::TcUnit> {
        self.tc
    }
    fn canvas(&self) -> Option<(Role, u32, u32)> {
        Some(self.canvas)
    }
    fn fit(&self, line: String) -> String {
        match self.labels.as_ref() { Some(style) => elide_hint(style, &line, self.row_w), None => line } // STRIAWORDSSYNTAX (SR9937): the note fitted to the row (was `words_fit`)
    }
}

impl Face {
    /// STRIAFACENOTES (SR1320): `msg` as the note rule reads it: every `Input` message is a word (whatever its target, as
    /// STRIANOTEONE's rule read it), else the face's input mapping ([`Face::event`]).
    pub(super) fn note_input<'m>(&self, msg: &'m SMessage) -> Option<timeline_core::face::Input<'m>> {
        match msg {
            SMessage::Input { text, .. } => Some(timeline_core::face::Input::Word(text)),
            _ => self.event(msg).input,
        }
    }
    /// STRIAPROXYTHREE (SR9026): an acting input, by timeline_core::face's rule (`notes::acting`).
    pub(super) fn acting(&self, msg: &SMessage) -> bool {
        self.note_input(msg).as_ref().is_some_and(timeline_core::face::notes::acting)
    }
}

// ---- STRIAWORDROAD (LEDGER SR1345): the face word road is timeline_core::face::words' (named tail block) ----
// Every word this face takes (a typed line, a button's, a key's `Route::Verb`) is classed by ONE table, `face::WORDS`, and
// a Core word (help, roll-tool, snap, zoom-fit / zoom-sel, enter, history, headers, ripple-all, rows+ / rows- / rows0) is
// performed by `face::word_road` on this face's states (the former `roll_tool_verb`, `snap_verb`, `fit_verb` / `fit_mark` /
// `refit_on_resize` and the `zoom_fit` field, `headers_verb`, `ripple_all_verb`, `rows_word`'s step, `history_rows_verb`,
// the `help` arm and `help_search_verb`). The transport's typed words `stop`, `shuttle-` / `shuttle+` and `cancel` take the
// key road's ONE performer, `transport` (they were key-only before: typed, they read as not a face word). Every other word
// goes on to this face's own road (an editor word, a platform word, a host-road word: `face::Class`).

impl Face {
    /// THE face word road for word `v`: `Some(repaint)` when the core performed it (a Core word) or it is a typed transport
    /// word; `None`: this face's own road answers it.
    pub(super) fn core_word(&mut self, v: &str) -> Option<bool> {
        use timeline_core::face::{Plat, Worded};
        let layout = self.layout();
        let facts = host_facts!(self, layout); // STRIAHOSTROADS N (SR1353): the face's facts over its fields, beside the `&mut` states
        let vocab = EntryVocab { offer: &self.seq_offer };
        let faced = timeline_core::face::Faced { ed: &mut self.state, st: &mut self.core, help: &mut self.help, table: &self.help_table, entry: &mut self.entry, notes: &mut self.notes, layout, facts: &facts, vocab: &vocab, words: &mut self.words };
        match timeline_core::face::word_road(v, faced) {
            Worded::Done(plan) => Some(plan.repaint),
            Worded::Platform(p @ (Plat::Shuttle(_) | Plat::Stop | Plat::Cancel)) => {
                if !self.transport(p) && p == Plat::Cancel {
                    self.notes.set(Some(timeline_core::face::notes::nothing_to_cancel_note())); // STRIACANCELDECLINES (SR1352): a typed cancel that ended nothing says so (the key declines instead)
                }
                Some(true) // a typed transport word is taken even when it had nothing to do (nothing playing; nothing to cancel, noted)
            }
            Worded::Editor | Worded::Platform(_) | Worded::NotAWord => None,
        }
    }
    /// The transport's performer, for a key (`Face::key`'s Shuttle / Stop / Cancel roads) and a typed word alike: a shuttle
    /// step plays at the next rate; stop stops at 1x; cancel drops the live drag or stops the running job (true when it did).
    pub(super) fn transport(&mut self, p: timeline_core::face::Plat) -> bool {
        match p {
            timeline_core::face::Plat::Shuttle(w) => {
                self.rate = timeline_core::editor::shuttle_rate(w, self.playing, self.rate, SHUTTLE_MAX); // STRIAKSHUTTLE (SR9061): the ONE ladder both faces call (timeline_core editor.rs tail)
                self.playing = true;
                self.sync_audio(); // NLEPLAYAUDIO (SR676): the device follows the transport (`Route::effects`' Sound)
                true
            }
            timeline_core::face::Plat::Stop => {
                self.playing = false;
                self.rate = 1; self.around = None;
                self.sync_audio();
                true
            }
            timeline_core::face::Plat::Cancel => { let l = self.layout(); let c = timeline_core::face::cancel_live(&mut self.core, &mut self.state, &l, Some(&mut self.words.find)); if c.noted { self.notes.set(None); } c.ended | (!c.chain && (self.cancel_export() || self.cancel_loudness() || self.cancel_proxy() || self.cancel_normalize())) } // STRIACANCELDECLINES (SR1352): the core ends its live things in this face's order (bin carry | find | (drag || header)) and says whether any ended; this face's platform jobs follow only when no drag or header did. STRIAPROXYOFF (SR915), NLEFACEEXPORT (SR694), STRIANORMALIZELUFSMORE (SR9086): the running jobs, in that order
            _ => false,
        }
    }
}
