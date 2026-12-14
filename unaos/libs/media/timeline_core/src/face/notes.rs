// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The message row's text and its storage (FACECORE 4c-iv .. 4c-vi, STRIAFACENOTES, LEDGER SR1319 .. SR1322).
//!
//! CHARTER: Stria — shared-core. A note is what the editor SAYS about what just happened; both Stria faces say it through
//! this module (the host face `stria::nle_face`, the kernel Player's EDL band). THE ONE SHAPE: a fn takes the outcome or
//! the word, the states it reads and the face's facts ([`NoteFacts`]), and answers the text; the outcomes themselves
//! carry no text. A word road's text is a [`Said`]; which stored line the face writes it to is the face's road.

use alloc::string::String;

use crate::editor::{self, EditorState};
use crate::view::TcUnit;
use crate::{Clip, Timeline};

/// What a word road says: a success line (the face's note) or a refusal (the face's error line).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Said {
    Note(String),
    Error(String),
}

/// The platform facts a note may name, asked of the face that paints it. Every method has a default: a face that knows
/// nothing of the platform (the kernel Player's band today) implements none of them ([`NoFacts`]).
///
/// THE OMISSION RULE (the one rule every note fn follows when a fact is absent): a clause that names a fact the face
/// lacks is DROPPED from the sentence and the rest is said as it would be; where the whole answer IS the fact, the face's
/// absent-fact wording answers (`info: <reel>: no media summary`, `doc-info: untitled, no path`, `untitled` /
/// `never saved` for a document with no path). A note fn never answers an empty string where the host says something,
/// and never panics for a missing fact.
pub trait NoteFacts {
    /// Clip `c`'s media summary as the reel line words it after `<reel>: ` (the host: `nle::Sources::summary`, a sequence
    /// reel's `summary_in`, then its hole counts); `None`: nothing to say about the media.
    fn reel_summary(&self, _ed: &EditorState, _c: &Clip) -> Option<String> {
        None
    }
    /// The document's path, as the face writes it; `None`: never saved.
    fn doc_path(&self) -> Option<String> {
        None
    }
    /// The document's name (the path's last component); `None`: no path.
    fn doc_name(&self) -> Option<String> {
        None
    }
    /// The timeline as last saved (the face's clean state); `None`: the face keeps no saved state.
    fn saved(&self) -> Option<&Timeline> {
        None
    }
    /// The face's timecode unit for note ticks (`view::tc_readout`); `None`: the plain tick rule.
    fn tc(&self) -> Option<TcUnit> {
        None
    }
    /// STRIAHOSTROADS N (SR1353): `line` fitted to the face's message row (the host: its font's elide over the row's width,
    /// STRIAWORDSSYNTAX's `words_fit`); a face with no font measure leaves the line whole.
    fn fit(&self, line: String) -> String {
        line
    }
    /// STRIAHOSTROADS P (SR1355): the face's canvas, `(role, width, height)`, its tracks are laid on (`face::picks::lay`),
    /// so a word that moves the view reads the face's layout back exactly; `None`: the face's given layout re-anchored.
    fn canvas(&self) -> Option<(crate::view::Role, u32, u32)> {
        None
    }
}

/// The face with no platform facts (the kernel Player's band today): every [`NoteFacts`] default.
pub struct NoFacts;

impl NoteFacts for NoFacts {}

/// STRIAFACENOTES (LEDGER SR1320): the message row's stored lines, held BESIDE [`super::State`] (which is `Copy`), as
/// [`super::HelpState`] / [`super::EntryState`] are: `error` (a refusal; it stands until an answer replaces or clears it),
/// `note` (a success line: what the editor says about what just happened; the ACTING inputs clear it, [`NoteState::clear_on`]),
/// and the two standing lines every input that reaches the face's rest road clears, `xform` (the placement words') and
/// `preset` (the export presets'). A face reads them in its own order (the host: `message_text`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NoteState {
    pub error: Option<String>,
    pub note: Option<String>,
    pub xform: Option<String>,
    pub preset: Option<String>,
}

impl NoteState {
    /// THE writer of the note (STRIANOTEONE SR9243's one setter, now the core's).
    pub fn set(&mut self, line: Option<String>) {
        self.note = line;
    }
    /// THE clear of the note (the history pick's `Clear`, a release whose live line goes).
    pub fn clear(&mut self) {
        self.note = None;
    }
    /// THE RULE of which input clears what (STRIANOTEONE SR9243 + STRIAPROXYTHREE SR9026 + STRIADRAGNOTE SR9466 as one rule),
    /// run once for every input that reaches the face's rest road (`super::Road::Rest`): `xform` and `preset` go on every
    /// such input; the note goes on an ACTING input ([`acting`]) unless it is a click while the surface sends buttons (the
    /// release's twin); the drag note's spare flag ([`super::State::drag_noted`]) is reset. `None`: an input the face does
    /// not map (it clears the standing lines only).
    ///
    /// The host's two rules it replaces, in their order: `laid_clear` (a word, a button press, a click while no buttons,
    /// a BOUND named key, a BOUND one-char text) then `clear_note` (`drag_note_spared`: a click right after a drag note
    /// keeps it and every call resets the flag; a click while buttons keeps it; else an acting input clears). Every
    /// laid_clear input is acting; a click with no buttons is cleared by laid_clear first, so the spare only ever met a
    /// click while buttons, which both kept: the union is this rule (held by `facenotes_clear_on_table` against a reference
    /// transcribed from the three host fns).
    pub fn clear_on(&mut self, input: Option<&super::Input>, st: &mut super::State) {
        self.xform = None;
        self.preset = None;
        st.drag_noted = false;
        if let Some(i) = input {
            if acting(i) && !(matches!(i, super::Input::Click { .. }) && st.buttons) {
                self.note = None;
            }
        }
    }
}

/// STRIAPROXYTHREE (SR9026): an ACTING input: a word, a button press, a click, select-all, a named key (more than one
/// char, not text) or a one-char text; a UnaOS ring key byte is a key the person pressed (acting). A pointer move, a
/// release, the wheel and a resize are not.
pub fn acting(input: &super::Input) -> bool {
    use super::{Input, KeyIn};
    match input {
        Input::Word(_) | Input::Press { .. } | Input::Click { .. } | Input::SelectAll => true,
        Input::Key(KeyIn::Host { name, text: false }) => name.chars().count() > 1,
        Input::Key(KeyIn::Host { name, text: true }) => name.chars().count() == 1,
        Input::Key(KeyIn::Ring(..)) => true,
        Input::Move { .. } | Input::Release { .. } | Input::Scroll { .. } | Input::Resize { .. } => false,
    }
}

// ---- 4c-v-a (SR1320): the outcome notes: a drag live and at its commit, a track move, a grade, an envelope point ----

use crate::view::{Drag, DragKind};
use crate::EditError;
use alloc::format;
use alloc::string::ToString;

/// STRIADRAGNOTESTCHOST (SR9969): a note's tick in the face's tc unit ([`NoteFacts::tc`], `view::tc_readout`), else the
/// plain tick rule (`view::note_ticks`).
pub fn note_tick(tl: &Timeline, t: i64, tc: Option<TcUnit>) -> String {
    match tc {
        Some(u) => crate::view::tc_readout(tl, t, u),
        None => crate::view::note_ticks(t),
    }
}

/// STRIADRAGNOTE (SR9466): the drag note's length rule on `|t|` (`HH:MM:SS:FF`, the tick count when the rate is not an
/// integer fps), `+` / `-` first when `signed`.
pub fn drag_note_len(tl: &Timeline, t: i64, signed: bool) -> String {
    let sign = if !signed { "" } else if t < 0 { "-" } else { "+" };
    let a = t.saturating_abs();
    let len = tl.fps().map_or_else(|| a.to_string(), |f| crate::edl::timecode(a, f));
    format!("{sign}{len}")
}

/// SR10228: the length of the transition a transition edge drag `d` holds, read from `st`; `None` for any other drag.
pub fn drag_transition_len(st: &EditorState, d: &Drag) -> Option<i64> {
    if !matches!(d.kind, DragKind::TransitionIn | DragKind::TransitionOut) {
        return None;
    }
    Some(st.timeline.tracks.get(d.track)?.transitions.get(d.idx)?.dur)
}

/// STRIAMOVENOTE: track `t`'s label (`Timeline::track_label`); `None` with no such track.
pub fn move_note_label(tl: &Timeline, t: usize) -> Option<String> {
    tl.tracks.get(t).map(|_| tl.track_label(t))
}

/// STRIAMOVENOTE: `<word>: 1 clip to <track>` / `<n> clips to <track>` when the set sits on one track, else `<n> clips moved`.
pub fn move_note(word: &str, tl: &Timeline, set: &[(usize, usize)]) -> String {
    let n = set.len();
    let one = set.first().map(|p| p.0).filter(|&t| set.iter().all(|p| p.0 == t));
    match one.and_then(|t| move_note_label(tl, t)) {
        Some(l) if n == 1 => format!("{word}: 1 clip to {l}"),
        Some(l) => format!("{word}: {n} clips to {l}"),
        None => format!("{word}: {n} clips moved"),
    }
}

/// STRIATRACKGAINSTEP (SR901): a gain in centi-dB as the note writes it, `<dB> dB` (`view::db_text`).
pub fn db_words(cdb: i32) -> String {
    format!("{} dB", crate::view::db_text(cdb))
}

/// STRIAGAINSLINE (SR9267): one clip's line, the same line `on <n> clips` when the set agrees, else the range line.
pub fn set_words(line: String, differ: &str, n: usize, same: bool) -> String {
    if n <= 1 {
        line
    } else if same {
        format!("{line} on {n} clips")
    } else {
        format!("{differ} on {n} clips")
    }
}

/// STRIAGAINRANGE (SR9284): the set's `lo..hi` of `key` as `show` words it (one value when they agree); empty for no clip.
pub fn range_words<T: Ord + Copy>(set: &[Clip], key: impl Fn(&Clip) -> T, show: impl Fn(T) -> String) -> String {
    match (set.iter().map(&key).min(), set.iter().map(&key).max()) {
        (Some(lo), Some(hi)) => {
            let (a, b) = (show(lo), show(hi));
            if a == b { a } else { format!("{a}..{b}") }
        }
        _ => String::new(),
    }
}

/// STRIAFADESLINE (SR9254): `fade-in <n>, fade-out <n>` of clip `c` over the selection's clips.
pub fn fades_words(c: &Clip, set: &[Clip]) -> String {
    set_words(format!("fade-in {}, fade-out {}", c.fade_in, c.fade_out), &format!("fade-in {}, fade-out {}", range_words(set, |k| k.fade_in, |v| v.to_string()), range_words(set, |k| k.fade_out, |v| v.to_string())), set.len(), set.iter().all(|k| (k.fade_in, k.fade_out) == (c.fade_in, c.fade_out)))
}

/// STRIACLIPGAINMSG (SR9893): a clip gain / fade word's line: `gain <dB>` (over the set: the range) or the fades line.
pub fn audio_line(word: &str, c: &Clip, set: &[Clip]) -> String {
    if word.starts_with("gain") { set_words(format!("gain {}", db_words(c.gain_cdb)), &format!("gain {} dB", range_words(set, |k| k.gain_cdb, |v| db_words(v).replace(" dB", ""))), set.len(), set.iter().all(|k| k.gain_cdb == c.gain_cdb)) } else { fades_words(c, set) }
}

/// STRIADRAGNOTE / STRIADRAGLIVE (SR9491): THE wording of drag `d` read from `st`, the state AFTER that drag's commit (the
/// committed state for the finished note, `Drag::shown`'s scratch commit for the live line); `None`: no note. `t0`: a
/// transition edge drag's length before the drag ([`drag_transition_len`] on the uncommitted state).
pub fn drag_note_text(st: &EditorState, d: &Drag, t0: Option<i64>) -> Option<String> {
    let tl = &st.timeline;
    if d.kind == DragKind::Move && d.to_track != d.track {
        return Some(move_note("move", tl, &st.set));
    }
    let sel = st.selected();
    let reel = sel.map(|c| tl.source(c.src).map_or_else(|| c.src.0.to_string(), |x| x.reel.clone()));
    let by = drag_note_len(tl, d.delta, true);
    Some(match (d.kind, sel, reel) {
        (DragKind::Move, c, _) => {
            let n = st.set.len().max(1);
            let at = c.filter(|_| n == 1).map_or_else(String::new, |c| format!(", at {}", drag_note_len(tl, c.at, false)));
            format!("move: {n} clip{} by {by}{at}", if n == 1 { "" } else { "s" })
        }
        (DragKind::TrimIn, Some(c), Some(r)) => format!("trim: {r} in by {by}, duration {}", drag_note_len(tl, c.len(), false)),
        (DragKind::TrimOut, Some(c), Some(r)) => format!("trim: {r} out by {by}, duration {}", drag_note_len(tl, c.len(), false)),
        (DragKind::Slip, Some(c), Some(r)) => format!("slip: {r} by {by}, source in {}", drag_note_len(tl, c.src_in, false)),
        (DragKind::Slide, Some(c), Some(r)) => format!("slide: {r} by {by}, at {}", drag_note_len(tl, c.at, false)),
        (DragKind::TransitionIn | DragKind::TransitionOut, _, _) => {
            let len = drag_transition_len(st, d)?;
            let edge = if d.kind == DragKind::TransitionIn { "in" } else { "out" };
            let moved = t0.map_or(d.delta, |was| if d.kind == DragKind::TransitionIn { was - len } else { len - was });
            format!("transition: {edge} by {}, duration {}", drag_note_len(tl, moved, true), drag_note_len(tl, len, false))
        }
        (DragKind::TrackGain, _, _) => d.track_gain_note(tl)?,
        (DragKind::GainEnv, _, _) if d.at.1 != d.origin.1 && st.selected().is_some_and(|c| c.gain_env.is_empty()) => audio_line("gain", &st.selected()?, &[]),
        _ => return None,
    })
}

/// STRIADRAGLIVE (SR9491): the live line of the drag `d` in `st` (uncommitted): what its release would say, then ` ..`;
/// `None` when the release would say nothing.
pub fn drag_live(st: &EditorState, d: &Drag) -> Option<String> {
    let t0 = drag_transition_len(st, d);
    d.shown(st).and_then(|s| drag_note_text(&s, d, t0)).map(|n| format!("{n} .."))
}

/// STRIATRACKORDERDRAG (SR9988): the header drag's word.
pub const TRACK_DRAG: &str = "track drag";

/// STRIATRACKORDERDRAG (SR9988): `track drag: <a> above|below <b>`.
pub fn track_drag_words(from: usize, to: usize, a: &str, b: &str) -> String {
    let rel = if to < from { "above" } else { "below" };
    format!("{TRACK_DRAG}: {a} {rel} {b}")
}

/// STRIATRACKORDERDRAGPAINT (SR10021): the held header's drop over track `to`, named as the tracks are now.
pub fn track_drag_text(tl: &Timeline, from: usize, to: usize) -> String {
    track_drag_words(from, to, &tl.track_name(from).unwrap_or_default(), &tl.track_name(to).unwrap_or_default())
}

/// STRIATRACKORDERDRAG (SR9988): a header release's line: the move named as the tracks were before it (`names`), or
/// `track drag: <EditError>`. (The host face stands it on its ERROR line, as it did before the core held it.)
pub fn track_moved_note(from: usize, to: usize, names: &(String, String), r: &Result<(), EditError>) -> String {
    match r {
        Ok(()) => track_drag_words(from, to, &names.0, &names.1),
        Err(e) => format!("{TRACK_DRAG}: {e}"),
    }
}

/// STRIAGRADESLIDER (SR9986): `grade-slider: bright <b> contrast <c> sat <s>`.
pub fn grade_slider_line(g: crate::Grade) -> String {
    format!("grade-slider: bright {} contrast {} sat {}", g.brightness, g.contrast, g.saturation)
}

/// STRIAGAINENVDRAG (SR9082): a committed envelope point's note: `env: <dB> at <key>, <n> points` (`land` the point's
/// source tick and level, read before the commit; `c` the selected clip after it).
pub fn gain_env_drag_note(land: (i64, i32), c: &Clip) -> String {
    format!("env: {} at {}, {} points", db_words(land.1), c.key_at(land.0), c.gain_env.points().len())
}

/// STRIAGAINENVDEL (SR9110): a Shift-click removed an envelope point: `env: removed at <key>, <n> points`; refused `drag:
/// <EditError>`.
pub fn gain_env_del_said(c: &Clip, s: i64, points: usize, r: &Result<(), EditError>) -> Said {
    match r {
        Ok(()) => Said::Note(format!("env: removed at {}, {} points", c.key_at(s), points)),
        Err(e) => Said::Error(format!("drag: {e}")),
    }
}

/// STRIAOPACITYDRAGDEL (SR9138): a Shift-click removed an opacity point: `opacity key cleared at <key>`; refused `drag:
/// <EditError>`.
pub fn opacity_key_del_said(c: &Clip, s: i64, r: &Result<(), EditError>) -> Said {
    match r {
        Ok(()) => Said::Note(format!("opacity key cleared at {}", c.key_at(s))),
        Err(e) => Said::Error(format!("drag: {e}")),
    }
}

/// STRIATRACKORDERDRAGPAINT (SR10021): the held header's live line over its drop target `now` (`<from>`, `<to>`): the drop
/// named, then ` ..`; `None` off any target.
pub fn track_drop_live(tl: &Timeline, now: Option<(usize, usize)>) -> Option<String> {
    now.map(|(from, to)| format!("{} ..", track_drag_text(tl, from, to)))
}

/// STRIAGRADESLIDER (SR9986): the live grade slider's line, then ` ..`.
pub fn grade_slider_live(g: crate::Grade) -> String {
    format!("{} ..", grade_slider_line(g))
}

// ---- 4c-v-b (SR1321): the edit and word notes, the refusals and the readings ----

use alloc::vec::Vec;

/// The plural `s` of a count (`1 clip`, `2 clips`).
fn s(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

/// STRIAGAPSNOTE: track `t`'s label `V<n>` / `A<n>` (the number within its kind; 1 when unknown).
pub fn gaps_note_label(tl: &Timeline, track: usize) -> String {
    let k = if tl.tracks.get(track).is_some_and(|t| t.kind == crate::Kind::Video) { "V" } else { "A" };
    format!("{k}{}", tl.track_number(track).unwrap_or(1))
}

/// STRIAGAPSTHREE (SR9028): a close-gaps word's success line when it removed fades: `<word>: closed <g> gap(s), removed <f>
/// fade(s)`; `None` when it removed none (the word says nothing then).
pub fn close_gaps_note(word: &str, gaps: usize, gone: usize) -> Option<String> {
    (gone > 0).then(|| format!("{word}: closed {gaps} gap{}, removed {gone} fade{}", s(gaps), s(gone)))
}

/// STRIAGAPSALLTRACKS (SR929): `close-gaps all`'s refusal, naming the refusing track (`V<n>: ` / `A<n>: `) when the
/// all-track close names one.
pub fn close_gaps_all_refusal(tl: &Timeline, e: &EditError) -> String {
    let name = match tl.close_gaps_all() {
        Err((t, _)) => {
            let kind = tl.tracks[t].kind;
            let n = tl.tracks[..=t].iter().filter(|k| k.kind == kind).count();
            format!("{}{n}: ", if kind == crate::Kind::Video { 'V' } else { 'A' })
        }
        Ok(_) => String::new(),
    };
    format!("close-gaps all: {name}{e}")
}

/// STRIAGAPSTHREE: `close-gaps keep`'s line while gaps were kept: `close-gaps keep: closed <c> gap(s), kept <k>`.
pub fn close_gaps_keep_note(closed: usize, kept: usize) -> Option<String> {
    (kept > 0).then(|| format!("close-gaps keep: closed {closed} gap{}, kept {kept}", s(closed)))
}

/// STRIAGAPSKEEPALL: the forms `close-gaps keep` takes.
pub const GAPS_KEEP_FORMS: &str = "close-gaps keep, close-gaps keep all or close-gaps keep sync";

/// STRIAGAPSKEEPALL: `close-gaps keep <other>`'s refusal.
pub fn close_gaps_keep_forms_refusal() -> String {
    format!("close-gaps keep: say {GAPS_KEEP_FORMS}")
}

/// STRIAGAPSKEEPALL: `close-gaps keep all|sync`'s line while gaps were kept: `<word>: closed <c> gap(s), kept <k> gap(s)`.
pub fn close_gaps_keep_all_note(word: &str, closed: usize, kept: usize) -> Option<String> {
    (kept > 0).then(|| format!("{word}: closed {closed} gap{}, kept {kept} gap{}", s(closed), s(kept)))
}

/// STRIAGAPSKEEPALL: `close-gaps keep all|sync`'s refusal (`keep all` names the refusing track).
pub fn close_gaps_keep_all_refusal(tl: &Timeline, sync: bool, word: &str, e: &EditError) -> String {
    let name = match (sync, tl.close_gaps_keep_all()) {
        (false, Err((t, _))) => tl.track_name(t).map_or(String::new(), |n| format!("{n}: ")),
        _ => String::new(),
    };
    format!("{word}: {name}{e}")
}

/// STRIAMARKSGOTO (SR9388): `marks: <in> .. <out>` (`unset` for a missing mark).
pub fn marks_note(marks: (Option<i64>, Option<i64>), fps: Option<u32>) -> String {
    let one = |m: Option<i64>| super::info::mark_text(m, fps);
    format!("marks: {} .. {}", one(marks.0), one(marks.1))
}

/// STRIAEXPORTMARKER: an export line named for its marker: `export: <marker>: <rest>`.
pub fn marker_line(line: String, marker: Option<&str>) -> String {
    let named = marker.and_then(|m| line.strip_prefix("export: ").map(|rest| format!("export: {m}: {rest}")));
    named.unwrap_or(line)
}

/// STRIAMARKSELECTIONNOTE (SR9333): a mark word's span `<word>: <in> .. <out>` (the marks it set; an unset side empty).
pub fn mark_span_note(tl: &Timeline, v: &str) -> String {
    let (a, b) = tl.marks;
    let (a, b) = (a.map_or_else(String::new, |t| editor::jump_tc(tl, t)), b.map_or_else(String::new, |t| editor::jump_tc(tl, t)));
    format!("{v}: {a} .. {b}")
}

/// STRIASYNCMARKERS: the markers a sync word moved: `, 1 marker moved` / `, <k> markers moved`, nothing for none.
pub fn sync_markers_note(mk: &Result<usize, (crate::Marker, crate::Marker, i64)>) -> String {
    match mk {
        Ok(0) | Err(_) => String::new(),
        Ok(1) => ", 1 marker moved".to_string(),
        Ok(k) => format!(", {k} markers moved"),
    }
}

/// STRIASELECTIONNOTELABEL (SR9843): a track's label (`Timeline::track_label`).
pub fn selection_label(tl: &Timeline, track: usize) -> String {
    tl.track_label(track)
}

/// STRIACHANGEDNOTE: a track's label `V<n>` / `A<n>`, `?` for no such track.
pub fn changed_label(tl: &Timeline, i: usize) -> String {
    match (tl.tracks.get(i), tl.track_number(i)) {
        (Some(t), Some(n)) => format!("{}{n}", if t.kind == crate::Kind::Video { "V" } else { "A" }),
        _ => "?".to_string(),
    }
}

/// STRIAGAPSLINKSPLIT: a close-gaps word refused because it would split a linked pair: `<word>: <track> clip <n>: <e>; use
/// gap-close-sync`; `None` for any other refusal.
pub fn link_split_text(tl: &Timeline, v: &str, e: EditError) -> Option<String> {
    if e != EditError::LinkSplit {
        return None;
    }
    let (t, i) = tl.close_gaps_tracks_split()?;
    Some(format!("{v}: {} clip {}: {e}; use gap-close-sync", tl.track_label(t), i + 1))
}

/// STRIASELECTSAMEFAMILY (SR9503): `select-same-attrs ...`'s line, `<the words>: <n> clips selected` (a success holds the
/// primary and at least one match, so the count is never 1); `None` for any other word.
pub fn select_same_note(st: &EditorState, v: &str) -> Option<String> {
    if v.split_ascii_whitespace().next() != Some("select-same-attrs") {
        return None;
    }
    Some(format!("{}: {} clips selected", v.split_ascii_whitespace().collect::<Vec<_>>().join(" "), st.set.len()))
}

/// STRIASELECTIONNOTE (SR9421): the `selection` word's note: `selection: 1 clip on <track>, <a> .. <b>`, `selection: <n>
/// clips on <k> track(s), <a> .. <b>`, then `, <g> linked`; `selection: none`.
pub fn selection_note(st: &EditorState) -> String {
    let tl = &st.timeline;
    let clips: Vec<(usize, Clip)> = st.set.iter().filter_map(|&(t, i)| tl.tracks.get(t)?.clips.get(i).map(|c| (t, *c))).collect();
    match (clips.iter().map(|(_, c)| c.at).min(), clips.iter().map(|(_, c)| c.end()).max()) {
        (Some(a), Some(b)) => {
            let span = format!("{} .. {}", editor::jump_tc(tl, a), editor::jump_tc(tl, b));
            let mut tracks: Vec<usize> = clips.iter().map(|&(t, _)| t).collect();
            tracks.dedup();
            let head = if clips.len() == 1 {
                format!("selection: 1 clip on {}, {span}", selection_label(tl, clips[0].0))
            } else {
                let k = tracks.len();
                format!("selection: {} clips on {k} track{}, {span}", clips.len(), s(k))
            };
            match st.linked_count() {
                0 => head,
                g => format!("{head}, {g} linked"),
            }
        }
        _ => String::from("selection: none"),
    }
}

/// STRIALINKNOTE (SR9394): a link word's note: `<word>: <n> clip(s) selected, <k> linked` (`unlink`: `<before> unlinked`,
/// `before` read before the word).
pub fn link_note(st: &EditorState, v: &str, before: usize) -> String {
    let n = st.set.len();
    format!("{v}: {n} clip{} selected, {}", s(n), if before > 0 { format!("{before} unlinked") } else { format!("{} linked", st.linked_count()) })
}

/// STRIACLIPBOARDNOTE (SR9501): a clipboard entry's track as it stands now: `V<n>` / `A<n>`, `?` once it is gone or of
/// another kind.
pub fn clipboard_track(tl: &Timeline, track: usize, kind: crate::Kind) -> String {
    match (tl.tracks.get(track), tl.track_number(track)) {
        (Some(tr), Some(n)) if tr.kind == kind => format!("{}{n}", if kind == crate::Kind::Video { "V" } else { "A" }),
        _ => String::from("?"),
    }
}

/// STRIACLIPBOARDNOTE (SR9501): `clipboard-info: <n> clip(s) from <tracks>, <length>`, `clipboard-info: empty`.
pub fn clipboard_note(st: &EditorState) -> String {
    let tl = &st.timeline;
    let clip = &st.clipboard;
    match (clip.iter().map(|e| e.2.at).min(), clip.iter().map(|e| e.2.end()).max()) {
        (Some(a), Some(b)) => {
            let mut idx: Vec<(usize, crate::Kind)> = clip.iter().enumerate().map(|(i, e)| (st.clipboard_track_now(i).unwrap_or(usize::MAX), e.1)).collect();
            idx.sort_by_key(|e| e.0);
            idx.dedup_by_key(|e| e.0);
            let labels: Vec<String> = idx.iter().map(|&(t, k)| clipboard_track(tl, t, k)).collect();
            let tracks = match labels.split_last() {
                Some((last, [])) => last.clone(),
                Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
                None => String::new(),
            };
            let n = clip.len();
            format!("clipboard-info: {n} {} from {tracks}, {}", if n == 1 { "clip" } else { "clips" }, editor::jump_tc(tl, b - a))
        }
        _ => String::from("clipboard-info: empty"),
    }
}

/// STRIATRANSSTEPNOTEFOLD (SR9901): a transition length `<tc> (<n> ticks)`, `<n> ticks` without a frame rate.
pub fn transition_len_phrase(tl: &Timeline, n: i64) -> String {
    match tl.fps() {
        Some(f) => format!("{} ({n} ticks)", crate::edl::timecode(n, f)),
        None => format!("{n} ticks"),
    }
}

/// STRIATRANSITIONSTEP: the selected transition's length after a `dur-` / `dur+` step, `transition: <length>`.
pub fn transition_note(st: &EditorState) -> Option<String> {
    let n = st.selected_transition()?.dur;
    Some(format!("transition: {}", transition_len_phrase(&st.timeline, n)))
}

/// STRIATRANSKINDWORDSWAP (SR9883): a transition kind's code (`edl::kind_code`).
pub fn transition_kind_label(k: crate::TransitionKind) -> String {
    crate::edl::kind_code(k)
}

/// STRIATRANSITIONLIST: the track `transition-list` reads: the selected transition's, the selection's, the highest video.
pub fn transition_list_track(st: &EditorState) -> Result<usize, EditError> {
    let last_video = st.timeline.tracks.iter().rposition(|tr| tr.kind == crate::Kind::Video);
    st.transition.map(|(t, _)| t).or(st.selection.map(|(t, _)| t)).or(last_video).ok_or(EditError::NoTrack)
}

/// STRIATRANSITIONLIST (SR9478): `transition-list: <track>: <items>` (five around the selected one, `[..]` marking it, `..`
/// where more lie, `; <n> transitions` past five), or `transition-list: no transition on <track>`.
pub fn transition_list_line(st: &EditorState) -> Result<String, EditError> {
    use super::info::{transition_info_label, transition_info_more, transition_info_tc};
    let tl = &st.timeline;
    let t = transition_list_track(st)?;
    let tr = tl.tracks.get(t).ok_or(EditError::NoTrack)?;
    let label = transition_info_label(tl, t);
    let n = tr.transitions.len();
    if n == 0 {
        return Ok(format!("transition-list: no transition on {label}"));
    }
    let sel = st.transition.filter(|&(st_t, i)| st_t == t && i < n).map(|(_, i)| i);
    let start = sel.map_or(0, |x| x.saturating_sub(2).min(n.saturating_sub(5)));
    let end = (start + 5).min(n);
    let items: Vec<String> = (start..end)
        .map(|i| {
            let x = &tr.transitions[i];
            let item = format!("{}{} {}", crate::edl::kind_code(x.kind), transition_info_more(tl, t, x).0, transition_info_tc(tl, x.at));
            if sel == Some(i) { format!("[{item}]") } else { item }
        })
        .collect();
    let (pre, post) = (if start > 0 { ".. " } else { "" }, if end < n { " .." } else { "" });
    let count = if n > 5 { format!("; {n} transition{}", s(n)) } else { String::new() };
    Ok(format!("transition-list: {label}: {pre}{}{post}{count}", items.join(", ")))
}

/// STRIATRANSITIONS: `transitions: <n> (<k> <kind>, ...)` by kind in code order, `transitions: none`.
pub fn transitions_line(st: &EditorState) -> String {
    let tl = &st.timeline;
    let all = st.transitions_in_order();
    if all.is_empty() {
        return String::from("transitions: none");
    }
    let mut kinds: Vec<(u32, String, usize)> = Vec::new();
    for &(_, t, i) in &all {
        let Some(x) = tl.tracks.get(t).and_then(|tr| tr.transitions.get(i)) else { continue };
        let key = match x.kind {
            crate::TransitionKind::Dissolve => 0u32,
            crate::TransitionKind::Wipe(d) => 1 + d.code() as u32,
        };
        match kinds.iter_mut().find(|k| k.0 == key) {
            Some(k) => k.2 += 1,
            None => kinds.push((key, transition_kind_label(x.kind), 1)),
        }
    }
    kinds.sort_by_key(|k| k.0);
    let parts: Vec<String> = kinds.iter().map(|(_, l, n)| format!("{n} {l}")).collect();
    format!("transitions: {} ({})", all.len(), parts.join(", "))
}

/// STRIATRANSITIONSTEPMORE (SR9310): the selected transition's line after a seek onto it: `transition: <kind>[ from|to
/// black] <length> on <track>`.
pub fn transition_seek_line(st: &EditorState) -> Option<String> {
    let (t, _) = st.transition?;
    let x = st.selected_transition()?;
    let tl = &st.timeline;
    let kind = transition_kind_label(x.kind);
    let black = if x.from_black { " from black" } else if x.to_black { " to black" } else { "" };
    let len = transition_len_phrase(tl, x.dur);
    let ch = if tl.tracks.get(t)?.kind == crate::Kind::Video { "V" } else { "A" };
    Some(format!("transition: {kind}{black} {len} on {ch}{}", tl.track_number(t)?))
}

/// STRIARAZORALLLOCK (SR9820): `, <k> locked track(s) skipped`, nothing at 0.
pub fn razor_skip_note(k: usize) -> String {
    if k == 0 { String::new() } else { format!(", {k} locked track{} skipped", s(k)) }
}

/// STRIARAZORALLLOCK (SR9820): a razor word refused: every track to cut locked names the count and the place, else
/// `<word>: <e>`.
pub fn razor_locked_text(v: &str, e: EditError, k: usize) -> String {
    if e != EditError::Locked || k == 0 {
        return format!("{v}: {e}");
    }
    let place = if v == "split-marks" { "the in or out mark" } else { "the playhead" };
    format!("{v}: {k} locked track{} under {place}, nothing else to cut", s(k))
}

/// STRIARAZORNOTE (SR9469): a razor word's success line, `<word>: <n> clip(s) split[, <k> locked track(s) skipped]`.
pub fn razor_note(v: &str, n: usize, k: usize) -> String {
    format!("{v}: {n} clip{} split{}", s(n), razor_skip_note(k))
}

/// STRIASPLITMARKSNOTE (SR9493): a razor word with no clip to cut.
pub fn razor_no_clip(v: &str) -> String {
    match v {
        "split-all" => "split-all: no clip under the playhead",
        "split-sel" => "split-sel: no selected clip under the playhead",
        _ => "split-marks: no clip under the in or out mark",
    }
    .to_string()
}

/// STRIASTRADDLE: `, <n> straddling kept`, nothing at 0.
pub fn straddle_note(n: usize) -> String {
    if n == 0 { String::new() } else { format!(", {n} straddling kept") }
}

/// STRIATITLE: the text a `title [<text>]` word lays (`Title` when blank); `None` for any other word.
pub fn title_text(v: &str) -> Option<&str> {
    if v == "title" {
        return Some("Title");
    }
    let t = v.strip_prefix("title ")?.trim();
    Some(if t.is_empty() { "Title" } else { t })
}

/// STRIATITLEINKFIELD: the entry line's seed for a title's ink, `title-style ink=<ink>`.
pub fn title_ink_line(st: crate::TitleStyle) -> String {
    format!("title-style ink={}", st.words().rsplit(' ').next().unwrap_or(""))
}

/// STRIATITLESIZEFIELD: the entry line's seed for a title's size and alignment.
pub fn title_size_line(st: crate::TitleStyle) -> String {
    let words = st.words();
    let mut w = words.split(' ');
    let (size, align) = (w.next().unwrap_or(""), w.next().unwrap_or(""));
    format!("title-style size={size} align={align}")
}

/// STRIAXFORMPRESETS (SR938): a clip's placement `pip: x <x> y <y> scale <s>`.
pub fn placement_note(c: &Clip) -> String {
    format!("pip: x {} y {} scale {}", c.xform.x, c.xform.y, c.xform.s)
}

/// STRIANUDGE: the nudged clip's start, `nudge: at <tick> (<tc>)` / `nudge: <n> clips, at <tick> (<tc>)`.
pub fn nudge_line(st: &EditorState) -> Option<String> {
    let c = st.selected()?;
    let tc = crate::edl::timecode(c.at, st.timeline.fps().unwrap_or(25));
    Some(match st.set.len() {
        n if n > 1 => format!("nudge: {n} clips, at {} ({tc})", c.at),
        _ => format!("nudge: at {} ({tc})", c.at),
    })
}

/// STRIATRACKLIST (SR9487): the track list, video top-down then audio, eight at most: `<label> <n> clip(s)` / `<label>
/// empty`, `[..]` around `sel`, ` ..; <n> tracks` past eight; `no track`.
pub fn track_list_line(tl: &Timeline, sel: Option<usize>) -> String {
    use super::info::{track_info_count, track_info_label};
    let n = tl.tracks.len();
    if n == 0 {
        return "no track".to_string();
    }
    let video = (0..n).rev().filter(|&t| tl.tracks[t].kind == crate::Kind::Video);
    let audio = (0..n).filter(|&t| tl.tracks[t].kind != crate::Kind::Video);
    let items: Vec<String> = video
        .chain(audio)
        .take(8)
        .map(|t| {
            let label = track_info_label(tl, t);
            let label = if sel == Some(t) { format!("[{label}]") } else { label };
            match tl.tracks[t].clips.len() {
                0 => format!("{label} empty"),
                c => format!("{label} {}", track_info_count(c, "clip")),
            }
        })
        .collect();
    let more = if n > 8 { format!(" ..; {}", track_info_count(n, "track")) } else { String::new() };
    format!("{}{more}", items.join(", "))
}

/// Every track's label, in track order.
pub fn track_labels(tl: &Timeline) -> Vec<String> {
    (0..tl.tracks.len()).map(|t| tl.track_label(t)).collect()
}

/// STRIAUNDOCOUNT: `<n> back, <m> forward`.
pub fn depths_text(st: &EditorState) -> String {
    format!("{} back, {} forward", st.undo_depth(), st.redo_depth())
}

/// STRIARETITLE: the entry line's seed to retitle, `retitle <text>` (a newline as `\n`).
pub fn retitle_line(text: &str) -> String {
    format!("retitle {}", text.replace('\n', "\\n"))
}

/// STRIAGOTO: a tick as the goto notes word it, `<tc> (tick <t>)`, `tick <t>` without a frame rate.
pub fn tick_words(tl: &Timeline, t: i64) -> String {
    match tl.fps() {
        Some(fps) => format!("{} (tick {t})", crate::edl::timecode(t, fps)),
        None => format!("tick {t}"),
    }
}

/// STRIAGOTO: a goto word's answer: `Note("<word>: <tick words>")`, refused `<word>: <e>`.
pub fn goto_said(tl: &Timeline, word: &str, r: Result<i64, EditError>) -> Said {
    match r {
        Ok(t) => Said::Note(format!("{word}: {}", tick_words(tl, t))),
        Err(e) => Said::Error(format!("{word}: {e}")),
    }
}

/// STRIAMARKSGOTO (SR9388): `goto-in` / `goto-out`'s line at the playhead `ph`, naming a mark past the programme's end.
pub fn goto_mark_note(v: &str, marks: (Option<i64>, Option<i64>), ph: i64, fps: Option<u32>) -> String {
    use super::info::mark_text;
    let m = if v == "goto-in" { marks.0 } else { marks.1 };
    match m {
        Some(t) if t != ph => format!("{v}: {} (the mark {} is past the programme end)", mark_text(Some(ph), fps), mark_text(m, fps)),
        _ => format!("{v}: {}", mark_text(Some(ph), fps)),
    }
}

/// STRIASEQFACEDIALOG: the Seq File offer's run line (the run count and file count are the face's scan).
pub const SEQ_OFFER_AGAIN: &str = "Seq File again: the next";

/// STRIASEQFACEDIALOG: `1 run, <n> file(s)` / `run <i> of <n> runs, <f> file(s); Seq File again: the next`.
pub fn seq_offer_text(i: usize, n: usize, files: u64) -> String {
    let f = format!("{files} file{}", if files == 1 { "" } else { "s" });
    if n <= 1 {
        format!("1 run, {f}")
    } else {
        format!("run {} of {n} runs, {f}; {SEQ_OFFER_AGAIN}", i + 1)
    }
}

/// STRIAROLLMORE (SR954): the roll tool's standing line.
pub const ROLL_TOOL_NOTE: &str = "roll tool: drag a clip edge to roll its cut";
/// STRIARIPPLETHREE (SR9034): the ripple-all tool's standing line.
pub const RIPPLE_ALL_NOTE: &str = "ripple all: a shift-drag on a clip edge ripples every track";

/// The standing tool line while the roll tool is on.
pub fn roll_tool_note(st: &super::State) -> Option<String> {
    st.roll_tool.then(|| ROLL_TOOL_NOTE.to_string())
}

/// The standing tool line while ripple-all is on.
pub fn ripple_all_note(st: &super::State) -> Option<String> {
    st.ripple_all.then(|| RIPPLE_ALL_NOTE.to_string())
}

/// STRIAPLAYNOPICTURE: `play: <reel> has no picture` (`the source` when the reel is gone).
pub fn no_picture_note(tl: &Timeline, src: crate::SourceId) -> String {
    let reel = tl.source(src).map_or_else(|| String::from("the source"), |s| s.reel.clone());
    format!("play: {reel} has no picture")
}

/// STRIASAVENOTE (SR9508): the save's line: `save: <name><holds>` after a change, `save: <name>, nothing changed`, then
/// `; <the note the save wrote>`.
pub fn save_note(name: &str, holds: &str, changed: bool, keep: Option<String>) -> String {
    let line = if changed { format!("save: {name}{holds}") } else { format!("save: {name}, nothing changed") };
    match keep {
        Some(k) => format!("{line}; {k}"),
        None => line,
    }
}

/// STRIAAUTOSAVEKEEP: the kept older autosave, `autosave: kept the older autosave as <name>` (the file name is the face's).
pub fn autosave_kept_note(name: &str) -> String {
    format!("autosave: kept the older autosave as {name}")
}

/// STRIAXFORMKEYS (SR9049) / STRIAXFORMKEYSEASE (SR9070): the selected clip's placement at the playhead, `pip: x <x> y <y>
/// scale <s>`, then ` keys <n>` when keyed and ` ease <ease>` when not linear.
pub fn xform_line(st: &EditorState) -> Option<String> {
    st.selected().map(|c| (c.xform_at(st.playhead), c.xkeys.len(), c.xkeys.ease())).map(|(xf, n, e)| format!("pip: x {} y {} scale {}{}{}", xf.x, xf.y, xf.s, if n > 0 { format!(" keys {n}") } else { String::new() }, if e != crate::Ease::Linear { format!(" ease {}", e.name()) } else { String::new() }))
}

// ---- 4c-vi (SR1322): the export lines and the usage / refusal helpers ----

/// STRIAEXPORTPROGRESS: the export line, `export: starting` before the total is known, else `export: <done> / <total>[
/// <eta>]` (the progress and the ETA words are the face's platform facts).
pub fn export_line(done: u64, total: u64, eta: Option<String>) -> String {
    if total == 0 {
        return "export: starting".to_string();
    }
    match eta {
        Some(e) => format!("export: {done} / {total} {e}"),
        None => format!("export: {done} / {total}"),
    }
}

/// STRIAEXPORTTWOPASS: the pass `done` falls in, `(k, n)` of `passes` equal passes over `total`.
pub fn pass_of(done: u64, total: u64, passes: u8) -> (u64, u64) {
    let n = u64::from(passes).max(1);
    let f = total / n;
    ((done.saturating_sub(1) / f.max(1) + 1).min(n), n)
}

/// STRIAEXPORTTWOPASS: a multi-pass export's line, the pass's own progress then `(pass <k>/<n>)` before the ETA.
pub fn export_line_passes(done: u64, total: u64, passes: u8, eta: Option<String>) -> String {
    let n = u64::from(passes);
    if n <= 1 || total == 0 {
        return export_line(done, total, eta);
    }
    let f = total / n;
    let (k, _) = pass_of(done, total, passes);
    let pass = format!("(pass {k}/{n})");
    export_line(done - (k - 1) * f, f, Some(eta.map_or(pass.clone(), |e| format!("{pass} {e}"))))
}

/// STRIAEXPORTPRESETS: `export-presets: none saved` / `export-presets: <n> saved: <names>`.
pub fn export_presets_line(tl: &Timeline) -> String {
    let p = &tl.export_presets;
    if p.is_empty() {
        return "export-presets: none saved".to_string();
    }
    let names: Vec<&str> = p.iter().map(|q| q.name.as_str()).collect();
    format!("export-presets: {} saved: {}", p.len(), names.join(", "))
}

/// STRIAEXPORTQUEUEMORE (SR971): the waiting count after the running line, ` (<n> waiting)`; nothing for none.
pub fn waiting_note(n: usize) -> String {
    match n {
        0 => String::new(),
        n => format!(" ({n} waiting)"),
    }
}

/// STRIAEXPORTRANGEBAND (SR9099): the running entry's name, ` -> <name>`; nothing without one.
pub fn running_note(name: Option<&str>) -> String {
    name.map(|n| format!(" -> {n}")).unwrap_or_default()
}

/// STRIAEXPORTPRESETSNEXT (SR989): the picked preset's standing line, `export preset <name>`.
pub fn picked_line(name: Option<&str>) -> Option<String> {
    name.map(|n| format!("export preset {n}"))
}

/// A clause appended to the error line already standing (`<line>; <clause>`), or the clause alone.
pub fn error_clause(line: Option<String>, clause: String) -> String {
    match line {
        Some(l) => format!("{l}; {clause}"),
        None => clause,
    }
}

/// STRIAEXPORTAGAINSTALE: why a replayed export reads differently.
pub const AGAIN_AS_EXPORTED_STALE: &str = "reloaded or relinked since that export (the replay renders the current media)";

/// STRIAEXPORTAGAINSTALE: the clause naming the reels changed since the replayed export, `<reels> reloaded or relinked ...`.
pub fn again_stale_clause(stale: &[String]) -> String {
    format!("{} {AGAIN_AS_EXPORTED_STALE}", stale.join(", "))
}

/// STRIAEXPORTPRESETEDLCOLON (SR9970): why a preset with `:` or `,` in its name cannot be reached by a `--do` token.
pub const PRESET_UNREACHABLE_NOTE: &str = "a --do token cannot reach a preset name holding ':' or ','; the typed words export-preset run|drop <name> still take it";

/// STRIAEXPORTPRESETEDLCOLON (SR9970): the clause naming the document's unreachable presets; `None` with none.
pub fn unreachable_presets_clause(tl: &Timeline) -> Option<String> {
    let names: Vec<String> = tl.export_presets.iter().filter(|p| crate::preset_name_unreachable(&p.name)).map(|p| format!("\"{}\"", p.name)).collect();
    (!names.is_empty()).then(|| format!("export-presets: {}: {PRESET_UNREACHABLE_NOTE}", names.join(", ")))
}

/// STRIAEXPORTPRESETEDLCOLON (SR9970): `export-preset save`'s refusal of a name a `--do` token cannot reach.
pub fn preset_name_refusal(name: &str) -> Option<String> {
    crate::preset_name_unreachable(name).then(|| format!("export-preset save: a preset name may not hold ':' or ',' ({name}): the witness's --do splits on them"))
}

/// STRIAGOTO: the goto word's usage line.
pub const GOTO_USAGE: &str = "goto: usage: goto <timecode|frames>";

/// STRIAENTRYUSAGE: the goto usage without its head.
pub fn goto_usage() -> String {
    GOTO_USAGE.split_once("usage: ").map_or(GOTO_USAGE, |(_, u)| u).to_string()
}

/// STRIATIMECODEDISPLAY: the `tc` word's usage over the face's unit words (`units`: the face's list).
pub fn tc_usage(units: &str) -> String {
    format!("tc [{units}]")
}

/// STRIAENTRYUSAGE (SR9210): a refusal's usage tail, `; usage: <usage>`; nothing without one.
pub fn usage_tail(usage: Option<&str>) -> String {
    usage.map_or(String::new(), |u| format!("; usage: {u}"))
}

/// STRIAENTRYUSAGE: a bare word's refusal with its usage, `<word>: usage: <usage>`.
pub fn usage_line(word: &str, usage: &str) -> String {
    format!("{word}: usage: {usage}")
}

/// STRIAENTRYUSAGE (SR9210): which refused words name their usage (an argument the word refuses as its own: `size`'s
/// policy or source, `kind` / `ease` on a selected transition), answering the tail; `usage` is the face's usage table.
pub fn refusal_usage(st: &EditorState, v: &str, e: &EditError, usage: impl Fn(&str) -> Option<String>) -> String {
    let mut w = v.split_whitespace();
    let (Some(word), true) = (w.next(), w.next().is_some()) else { return String::new() };
    let mine = match word {
        "size" => matches!(e, EditError::Policy | EditError::NoSource),
        "kind" | "ease" => matches!(e, EditError::Transition) && st.selected_transition().is_some(),
        _ => false,
    };
    if mine { usage_tail(usage(word).as_deref()) } else { String::new() }
}

/// STRIACLIPFIND: the find word's usage line.
pub const FIND_CLIP_USAGE: &str = "find-clip: usage: find-clip <text> or @<marker text>";

/// STRIACLIPFINDMARKER: `find-clip @<m>`'s refusal (no text, no marker, no marker holding it, no clip at one); `None`:
/// the word takes it.
pub fn find_marker_refusal(tl: &Timeline, m: &str) -> Option<String> {
    let m = m.trim();
    if m.is_empty() {
        Some(FIND_CLIP_USAGE.into())
    } else if tl.markers.is_empty() {
        Some("find-clip: no marker".into())
    } else if tl.find_markers(m).is_empty() {
        Some(format!("find-clip: no marker name holds '{m}'"))
    } else if tl.find_reel(&format!("@{m}")).is_empty() {
        Some(format!("find-clip: no clip at a marker holding '{m}'"))
    } else {
        None
    }
}

/// STRIAMARKERMOVE: a marker move's argument refused: a timecode on a non-integer time base, else not a tick or timecode.
pub fn marker_move_refusal(tl: &Timeline, w: &str, rest: &str) -> String {
    if rest.contains(':') && tl.fps().is_none() {
        format!("{w}: '{rest}' is a timecode and the time base is not an integer fps (use a tick)")
    } else {
        format!("{w}: '{rest}' is not a tick or a timecode HH:MM:SS:FF")
    }
}

/// STRIARECOVERLOCK: a recovery refused by locked tracks names them (`<V1> is locked; unlock it first`, `<V1, A1> are
/// locked; unlock them first`), else the EditError's text.
pub fn recover_refusal(cur: &Timeline, after: &Timeline, e: EditError) -> String {
    if e != EditError::Locked {
        return e.to_string();
    }
    let refused = |i: usize| {
        let mut probe = cur.clone();
        for (j, t) in probe.tracks.iter_mut().enumerate() {
            t.locked = j == i;
        }
        probe.lock_guard_replace(after).is_err()
    };
    let labels: Vec<String> = (0..cur.tracks.len()).filter(|&i| cur.tracks[i].locked && refused(i)).map(|i| cur.track_label(i)).collect();
    match labels.len() {
        0 => e.to_string(),
        1 => format!("{} is locked; unlock it first", labels[0]),
        _ => format!("{} are locked; unlock them first", labels.join(", ")),
    }
}

/// STRIASTRADDLE: `, 1 straddles a mark` / `, <n> straddle a mark`, nothing for none.
pub fn straddle_refusal(n: usize) -> String {
    match n {
        0 => String::new(),
        1 => String::from(", 1 straddles a mark"),
        _ => format!(", {n} straddle a mark"),
    }
}

#[cfg(test)]
mod facenotes_clear_tests {
    use super::*;
    use crate::face::{Input, KeyIn, Mods, State};

    /// The host's messages, as `stria::nle_face` received them (bandy `SMessage`), named for the reference below.
    #[derive(Clone, Copy, Debug)]
    enum Msg {
        Word,
        OtherInput,
        Down,
        Up,
        Click,
        Move,
        Scroll,
        Resize,
        Key(&'static str),
        Text(&'static str),
        SelectAll,
        Zoom,
        Console,
    }

    /// THE REFERENCE, transcribed from the host's three fns at ebd115433 (handlers/stria/src/nle_face.rs) before SR1320
    /// deleted them: `laid_clear` (:6250), then `clear_note` (:8703) whose head is `drag_note_spared` (:18092), with
    /// `acting` (:8692). Answers (note kept, drag_noted after).
    fn host_ref(m: Msg, buttons: bool, drag_noted: bool, bound: &dyn Fn(&str) -> bool, note: bool) -> (bool, bool) {
        let mut note = note;
        let mut noted = drag_noted;
        // laid_clear
        let taken = match m {
            Msg::Word | Msg::OtherInput | Msg::Down => true,
            Msg::Click => !buttons,
            Msg::Key(k) => k.chars().count() != 1 && bound(k),
            Msg::Text(t) => t.chars().count() == 1 && bound(t),
            _ => false,
        };
        if taken {
            note = false;
        }
        // clear_note: drag_note_spared first
        let spare = noted && matches!(m, Msg::Click);
        noted = false;
        if spare {
            return (note, noted);
        }
        if matches!(m, Msg::Click) && buttons {
            return (note, noted);
        }
        let acting = match m {
            Msg::Word | Msg::OtherInput | Msg::Click | Msg::Down | Msg::SelectAll => true,
            Msg::Key(k) => k.chars().count() > 1,
            Msg::Text(t) => t.chars().count() == 1,
            _ => false,
        };
        if acting {
            note = false;
        }
        (note, noted)
    }

    /// The host's input mapping (`Face::event`, plus every `Input` message as a word for the note rule).
    fn input(m: Msg) -> Option<Input<'static>> {
        Some(match m {
            Msg::Word | Msg::OtherInput => Input::Word("w"),
            Msg::Down => Input::Press { x: 1.0, y: 1.0, mods: Mods::Known(0) },
            Msg::Up => Input::Release { x: 1.0, y: 1.0, mods: Mods::Known(0) },
            Msg::Click => Input::Click { x: 1.0, y: 1.0 },
            Msg::Move => Input::Move { x: 1.0, y: 1.0 },
            Msg::Scroll => Input::Scroll { dy: 1.0 },
            Msg::Resize => Input::Resize { w: 10, h: 10 },
            Msg::Key(k) => Input::Key(KeyIn::Host { name: k, text: false }),
            Msg::Text(t) => Input::Key(KeyIn::Host { name: t, text: true }),
            Msg::SelectAll => Input::SelectAll,
            Msg::Zoom | Msg::Console => return None,
        })
    }

    /// THE CLEAR RULE TABLE (condition (b) of the seat's MEASURE): every host message x buttons x drag_noted x a bound /
    /// unbound key table x note / none: `NoteState::clear_on` equals the reference transcribed from the three host fns;
    /// the placement and preset lines go on every input.
    #[test]
    fn facenotes_clear_on_table() {
        let msgs = [
            Msg::Word, Msg::OtherInput, Msg::Down, Msg::Up, Msg::Click, Msg::Move, Msg::Scroll, Msg::Resize, Msg::Key("Escape"), Msg::Key("F13"), Msg::Key("a"),
            Msg::Key(""), Msg::Text("x"), Msg::Text("y"), Msg::Text("ab"), Msg::Text(""), Msg::SelectAll, Msg::Zoom, Msg::Console,
        ];
        let tables: [&dyn Fn(&str) -> bool; 2] = [&|k: &str| matches!(k, "Escape" | "x" | "a" | "ab"), &|_: &str| false];
        let mut rows = 0;
        for m in msgs {
            for buttons in [false, true] {
                for noted in [false, true] {
                    for bound in tables {
                        for had in [false, true] {
                            let want = host_ref(m, buttons, noted, bound, had);
                            let mut st = State { buttons, drag_noted: noted, ..State::default() };
                            let mut ns = NoteState { error: Some("e".into()), note: had.then(|| "n".into()), xform: Some("x".into()), preset: Some("p".into()) };
                            ns.clear_on(input(m).as_ref(), &mut st);
                            assert_eq!((ns.note.is_some(), st.drag_noted), want, "{m:?} buttons={buttons} noted={noted} had={had}");
                            assert_eq!((ns.xform.as_deref(), ns.preset.as_deref(), ns.error.as_deref()), (None, None, Some("e")), "{m:?}");
                            rows += 1;
                        }
                    }
                }
            }
        }
        assert_eq!(rows, 19 * 16);
        // a ring key byte is acting (the UnaOS face's keys)
        let mut ns = NoteState { note: Some("n".into()), ..NoteState::default() };
        ns.clear_on(Some(&Input::Key(KeyIn::Ring(b'x'))), &mut State::default());
        assert_eq!(ns.note, None);
    }

    /// One writer, one clear: `set` writes the note only; `clear` clears the note only.
    #[test]
    fn facenotes_set_and_clear() {
        let mut ns = NoteState { error: Some("e".into()), ..NoteState::default() };
        ns.set(Some("n".into()));
        assert_eq!((ns.error.as_deref(), ns.note.as_deref()), (Some("e"), Some("n")));
        ns.clear();
        assert_eq!((ns.error.as_deref(), ns.note), (Some("e"), None));
    }
}

#[cfg(test)]
mod facenotes_outcome_tests {
    use super::*;
    use crate::Kind;

    fn tl_va() -> (Timeline, crate::SourceId) {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.add_track(Kind::Audio);
        (tl, a)
    }

    /// HOST ORACLE TABLE (commit 2): the outcome notes' strings as the host suite asserts them, each row named by its host
    /// test (tests/nle.rs). The drag notes (trim, move, transition edge) are held through the whole road by
    /// `perform::perform_commit_tests`.
    #[test]
    fn facenotes_outcome_host_table() {
        let (tl, a) = tl_va();
        let mut c = Clip::new(a, 0, 10, 0);
        c.gain_cdb = -100;
        let rows: [(&str, String, &str); 9] = [
            ("striaclipgainface_gain_steps_read_on_the_message_line_and_undo", db_words(-350), "-3.5 dB"),
            ("striaclipgainface_gain_steps_read_on_the_message_line_and_undo", audio_line("gain", &c, &[c]), "gain -1.0 dB"),
            ("striaclipgainface_fades_longer_than_the_clip_refused_and_cleared", audio_line("fade-in", &Clip { fade_in: 10, ..c }, &[]), "fade-in 10, fade-out 0"),
            ("striafadeset_shift_click_two_clips_fade_in_both_one_undo", audio_line("fade-in", &Clip { fade_in: 2, ..c }, &[Clip { fade_in: 2, ..c }, Clip { fade_in: 2, at: 20, ..c }]), "fade-in 2, fade-out 0 on 2 clips"),
            ("striaopacitykeys_face_note", match opacity_key_del_said(&c, 12, &Ok(())) { Said::Note(n) => n, Said::Error(e) => e }, "opacity key cleared at 12"),
            ("striatrackorderdrag_*", track_moved_note(2, 3, &(String::from("A1"), String::from("A2")), &Ok(())), "track drag: A1 below A2"),
            ("striatrackorderdragpaint_*", track_drop_live(&tl, Some((2, 3))).unwrap(), "track drag: A1 below A2 .."),
            ("striamovenotedrag_drag_across_rows_notes", move_note("move", &tl, &[(1, 0)]), "move: 1 clip to V2"),
            ("striamovenotedrag_drag_across_rows_notes", move_note("move", &tl, &[(1, 0), (3, 0)]), "move: 2 clips moved"),
        ];
        for (name, got, want) in rows {
            assert_eq!(got, want, "{name}");
        }
        assert_eq!(gain_env_del_said(&c, 5, 1, &Err(EditError::Gain)), Said::Error(format!("drag: {}", EditError::Gain)));
        assert_eq!(track_moved_note(0, 1, &(String::new(), String::new()), &Err(EditError::NoTrack)), format!("track drag: {}", EditError::NoTrack));
        assert_eq!(grade_slider_live(crate::Grade::IDENTITY), format!("{} ..", grade_slider_line(crate::Grade::IDENTITY)));
    }

    /// THE NO-FACTS FACE (commit 2): the outcome notes ask one fact, the tc unit; without it a note's tick is the plain
    /// tick rule (`view::note_ticks`), never empty.
    #[test]
    fn facenotes_outcome_no_facts() {
        let (tl, _) = tl_va();
        for t in [0, 1, 25, 1234] {
            let s = note_tick(&tl, t, NoFacts.tc());
            assert!(!s.is_empty());
            assert_eq!(s, crate::view::note_ticks(t));
        }
    }
}

#[cfg(test)]
mod facenotes_edit_tests {
    use super::*;
    use crate::{Kind, TransitionKind};
    use alloc::vec;

    /// The host's `synth_fixture` timeline (stria::nle_face).
    fn synth() -> Timeline {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        for t in 0..2 {
            tl.tracks[t].clips = vec![Clip::new(a, 13, 23, 0), Clip::new(b, 0, 10, 10), Clip::new(a, 23, 33, 25)];
        }
        tl
    }

    /// HOST ORACLE TABLE (commit 3): the edit and word notes' strings as the host suite asserts them, rows named by host
    /// test (tests/nle.rs), scenes rebuilt on a Timeline / EditorState with the host's numbers.
    #[test]
    fn facenotes_edit_host_table() {
        let mut rows: Vec<(&str, String, &str)> = Vec::new();
        rows.push(("striagapsblack_face_names_the_removed_fades", close_gaps_note("close-gaps", 1, 1).unwrap(), "close-gaps: closed 1 gap, removed 1 fade"));
        rows.push(("striagapsalltracks_face_closes_every_track", close_gaps_note("close-gaps all", 2, 1).unwrap(), "close-gaps all: closed 2 gaps, removed 1 fade"));
        rows.push(("striagapsmore_face_close_all_and_sync", close_gaps_note("close-gaps sync", 1, 2).unwrap(), "close-gaps sync: closed 1 gap, removed 2 fades"));
        rows.push(("striagapsthree_note_keep_and_close_sync", close_gaps_keep_note(0, 1).unwrap(), "close-gaps keep: closed 0 gaps, kept 1"));
        rows.push(("striaautosavecap_declined_autosave_kept_on_first_write", autosave_kept_note("cut.autosave.1.edl"), "autosave: kept the older autosave as cut.autosave.1.edl"));
        let holds = super::super::info::doc_info_holds(&{
            let mut t = synth();
            t.tracks[0].clips.push(Clip::new(t.sources[0].id, 0, 1, 34));
            t.tracks[0].clips.truncate(4);
            t
        });
        rows.push(("striaautosavecap_declined_autosave_kept_on_save", save_note("cut.edl", &holds, true, Some(autosave_kept_note("cut.autosave.1.edl"))), "save: cut.edl, 7 clips on 2 tracks, ends at 00:00:01:10; autosave: kept the older autosave as cut.autosave.1.edl"));
        let mut st = EditorState::new(synth().add_transition(0, 10, TransitionKind::Dissolve, 6).unwrap());
        st.transition = Some((0, 0));
        rows.push(("striatransitionnext_length_note_on_message_row", transition_note(&st).unwrap(), "transition: 00:00:00:06 (6 ticks)"));
        let mut st5 = EditorState::new(synth().add_transition(0, 10, TransitionKind::Dissolve, 5).unwrap());
        st5.transition = Some((0, 0));
        rows.push(("striaselecttransitions_note_names_kind_length_track", transition_seek_line(&st5).unwrap(), "transition: D 00:00:00:05 (5 ticks) on V1"));
        rows.push(("striagotoedit_face_note_and_refusal", match goto_said(&synth(), "goto-edit", Ok(16)) { Said::Note(n) => n, Said::Error(e) => e }, "goto-edit: 00:00:00:16 (tick 16)"));
        rows.push(("striamarksnudge_words_note_timecode", marks_note((Some(6), Some(15)), Some(25)), "marks: 00:00:00:06 .. 00:00:00:15"));
        rows.push(("striamarksgoto_words_note", goto_mark_note("goto-in", (Some(5), None), 5, Some(25)), "goto-in: 00:00:00:05"));
        let mut two = EditorState::new(synth());
        two.select(0, 0).unwrap();
        two.select_add(1, 0).unwrap();
        rows.push(("strialinknote_face_notes", link_note(&two, "unlink", 2), "unlink: 2 clips selected, 2 unlinked"));
        rows.push(("striaselectionnote_face_note", selection_note(&EditorState::new(synth())), "selection: none"));
        let mut vv = synth();
        vv.add_track(Kind::Video);
        rows.push(("striamovehopnote_notes_name_the_landing_track", move_note("clips-up", &vv, &[(2, 0)]), "clips-up: 1 clip to V2"));
        rows.push(("striarazornote_face_notes", razor_no_clip("split-all"), "split-all: no clip under the playhead"));
        rows.push(("striatransitionlist_face_lists", transition_list_line(&EditorState::new(synth())).unwrap(), "transition-list: no transition on V1"));
        let mut five = EditorState::new(synth());
        five.set = vec![(0, 0), (0, 1), (0, 2), (1, 0), (1, 1)];
        rows.push(("striaselectsameattrs_face_word", select_same_note(&five, "select-same-attrs").unwrap(), "select-same-attrs: 5 clips selected"));
        rows.push(("striatracklist_face_word", format!("track-list: {}", track_list_line(&synth(), None)), "track-list: V1 3 clips, A1 3 clips"));
        let mut nu = synth();
        nu.tracks[0].clips[2].at = 35;
        let mut stn = EditorState::new(nu);
        stn.select(0, 2).unwrap();
        rows.push(("strianudge_shift_arrows_step_ten_through_one_commit", nudge_line(&stn).unwrap(), "nudge: at 35 (00:00:01:10)"));
        let mut c = synth().tracks[0].clips[0];
        c.xform = crate::Xform { x: 725, y: 25, s: 250 };
        rows.push(("striaxformpresets_face_presets_and_placement_line", placement_note(&c), "pip: x 725 y 25 scale 250"));
        for (name, got, want) in &rows {
            assert_eq!(got, want, "{name}");
        }
        assert_eq!(rows.len(), 20);
    }

    /// THE NO-FACTS FACE (commit 3): these notes ask no platform fact (a file name is handed in as text); on an EMPTY
    /// editor each answers a whole sentence, never empty, never a panic (a line with nothing to say answers `None`, as the
    /// host's did).
    #[test]
    fn facenotes_edit_no_facts() {
        let st = EditorState::new(Timeline::new(25));
        let lines = [
            selection_note(&st),
            clipboard_note(&st),
            transitions_line(&st),
            transition_list_line(&st).map_or_else(|e| crate::editor::refusal_note("transition-list", &e), |l| l),
            format!("track-list: {}", track_list_line(&st.timeline, None)),
            marks_note(st.timeline.marks, st.timeline.fps()),
            depths_text(&st),
            mark_span_note(&st.timeline, "mark-clip"),
        ];
        let want = [
            "selection: none",
            "clipboard-info: empty",
            "transitions: none",
            "transition-list: no such track",
            "track-list: no track",
            "marks: unset .. unset",
            "0 back, 0 forward",
            "mark-clip:  .. ",
        ];
        for (got, want) in lines.iter().zip(want) {
            assert!(!got.is_empty());
            assert_eq!(got, want);
        }
        assert_eq!((nudge_line(&st), transition_note(&st), transition_seek_line(&st)), (None, None, None));
    }
}

#[cfg(test)]
mod facenotes_export_tests {
    use super::*;
    use crate::Kind;
    use alloc::vec;

    /// HOST ORACLE TABLE (commit 4): the export lines and the usage / refusal helpers as the host suite asserts them, rows
    /// named by host test (tests/nle.rs).
    #[test]
    fn facenotes_export_host_table() {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 0)];
        let rows: [(&str, String, &str); 8] = [
            ("nle5dexportmessageetatotal_face_reads_the_total_before_frame_one", export_line(0, 0, None), "export: starting"),
            ("striaexportqueuemore_running_line_counts_the_waiting", export_line(3, 35, None), "export: 3 / 35"),
            ("striaexportqueuemore_running_line_counts_the_waiting", waiting_note(1), " (1 waiting)"),
            ("striaexportpresetsnext_pick_is_the_message_rows_last_fallback", picked_line(Some("proxy")).unwrap(), "export preset proxy"),
            ("striaexportpreset_save_needs_a_finish", export_presets_line(&tl), "export-presets: none saved"),
            ("striaclipfind_face_note", find_marker_refusal(&tl, "x").unwrap(), "find-clip: no marker"),
            ("striamarkermarksranges_face_notes_straddlers", straddle_refusal(1), ", 1 straddles a mark"),
            ("striamarkermarksranges_face_notes_straddlers", straddle_note(1), ", 1 straddling kept"),
        ];
        for (name, got, want) in rows {
            assert_eq!(got, want, "{name}");
        }
        assert_eq!(export_line_passes(15, 40, 2, None), "export: 15 / 20 (pass 1/2)");
        assert_eq!(export_line_passes(25, 40, 2, Some("~1 s".into())), "export: 5 / 20 (pass 2/2) ~1 s");
        assert_eq!(usage_line("goto", &goto_usage()), "goto: usage: goto <timecode|frames>");
        assert_eq!(usage_tail(None), "");
        assert_eq!(error_clause(Some("a".into()), "b".into()), "a; b");
    }

    /// THE NO-FACTS FACE (commit 4): the export lines take the job's numbers and names as facts; with none (a face with no
    /// export job) each answers its stated empty form, never a panic: no total -> `export: starting`; no waiting, no running
    /// name, no usage -> the clause dropped (empty).
    #[test]
    fn facenotes_export_no_facts() {
        assert_eq!(export_line(0, 0, None), "export: starting");
        assert_eq!(export_line_passes(0, 0, 2, None), "export: starting");
        assert_eq!((waiting_note(0), running_note(None), usage_tail(None), picked_line(None)), (String::new(), String::new(), String::new(), None));
        assert_eq!(export_presets_line(&Timeline::new(25)), "export-presets: none saved");
        assert_eq!(find_marker_refusal(&Timeline::new(25), ""), Some(String::from(FIND_CLIP_USAGE)));
    }
}

// ---- STRIANOSEL (LEDGER SR1338, R136): the nothing-selected rule's words (named tail block) ----
// ONE clip phrase ([`clip_words`], `<track> clip <n>`, the phrase `link_split_text` already writes), read by the history name
// (`EditorState::verb`'s armed word) and by the note tail a face adds after a word that acted with nothing selected
// ([`acted_tail`]); the kind-2 refusal ([`needs_selection_note`]) and the kind-1 one ([`nothing_to_cut_note`]), both
// composed by `editor::refusal_note`, the refusal text both faces show.

/// STRIANOSEL: what a kind-2 word refused `NoClip` needs (true with or without a selection).
pub const SELECT_THE_CLIP: &str = "select the clip it acts on";

/// STRIANOSEL: a clip as the notes name it, `V1 clip 1` (`?` parts for no such clip are the track label's `-`).
pub fn clip_words(tl: &Timeline, (t, i): (usize, usize)) -> String {
    format!("{} clip {}", tl.track_label(t), i + 1)
}

/// STRIANOSEL: a kind-2 word's `NoClip` refusal, `<word>: no such clip; select the clip it acts on`.
pub fn needs_selection_note(word: &str) -> String {
    format!("{word}: {}; {SELECT_THE_CLIP}", EditError::NoClip)
}

/// STRIATITLEINKFIELD (SR9976; moved from stria nle_face.rs by STRIAHOSTROADS E, SR1354): `title-ink-edit` with no title selected.
pub const TITLE_INK_EDIT_REFUSAL: &str = "title-ink-edit: select a title clip first (the selected clip, if any, is not a title)";
/// STRIATITLESIZEFIELD (SR9940; moved by SR1354): `title-size-edit` with no title selected.
pub const TITLE_SIZE_EDIT_REFUSAL: &str = "title-size-edit: select a title clip first (the selected clip, if any, is not a title)";
/// STRIARETITLEEDIT (moved by SR1354): `retitle-edit` with no title selected.
pub const RETITLE_EDIT_REFUSAL: &str = "retitle-edit: select a title clip first (the selected clip, if any, is not a title)";

/// STRIACANCELDECLINES (LEDGER SR1352): a TYPED `cancel` that ended nothing (no help, no entry line, nothing core-live, no
/// platform job running) says so; the key declines instead (`face::words::cancel_live`).
pub fn nothing_to_cancel_note() -> String {
    String::from("cancel: nothing to cancel")
}

/// STRIANOSEL: a kind-1 word's `NoClip` refusal: nothing strictly under the playhead to cut (on an edit, or in a gap).
pub fn nothing_to_cut_note(word: &str) -> String {
    format!("{word}: {}; nothing to cut at the playhead (it is on an edit or in a gap)", EditError::NoClip)
}

/// STRIANOSEL: the tail a face appends to its note after a word that acted with nothing selected: ` on V1 clip 1` (with
/// ` and A1 clip 1` for each linked mate the word changed too), or `; V2 locked: left as is` for each locked track a cut
/// passed over; empty after any other word.
pub fn acted_tail(st: &EditorState) -> String {
    let tl = &st.timeline;
    match st.acted() {
        Some(editor::Acted::Clip { at, mates }) => {
            let mut s = format!(" on {}", clip_words(tl, *at));
            for &m in mates {
                s.push_str(&format!(" and {}", clip_words(tl, m)));
            }
            s
        }
        Some(editor::Acted::Cut { skipped, .. }) => skipped.iter().map(|&k| format!("; {} locked: left as is", tl.track_label(k))).collect(),
        Some(editor::Acted::Edit { track, at }) => format!(" on {}", editor::cut_words(tl, *track, *at)), // NOSEL-TRANSITION (SR1356): the cut a transition word acted on
        None => String::new(),
    }
}

#[cfg(test)]
mod strianosel_notes_tests {
    use super::*;
    use crate::{Clip, Kind};

    fn state() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.add_track(Kind::Video);
        for t in 0..3 {
            tl.tracks[t].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        }
        let mut st = EditorState::new(tl);
        st.seek(5);
        st
    }

    #[test]
    fn strianosel_note_texts() {
        let st = state();
        assert_eq!(clip_words(&st.timeline, (2, 0)), "V2 clip 1");
        assert_eq!(clip_words(&st.timeline, (1, 0)), "A1 clip 1");
        assert_eq!(needs_selection_note("delete"), "delete: no such clip; select the clip it acts on");
        assert_eq!(nothing_to_cut_note("split"), "split: no such clip; nothing to cut at the playhead (it is on an edit or in a gap)");
        assert_eq!(acted_tail(&st), "");
    }

    #[test]
    fn strianosel_acted_tail() {
        let mut st = state();
        assert_eq!(st.verb("opacity-"), Some(Ok(())));
        assert_eq!(acted_tail(&st), " on V2 clip 1");
        st.timeline.tracks[2].locked = true;
        assert_eq!(st.verb("split"), Some(Ok(())));
        assert_eq!(acted_tail(&st), "; V2 locked: left as is");
        assert_eq!(st.verb("zoom+"), Some(Ok(())));
        assert_eq!(acted_tail(&st), "");
    }
}
