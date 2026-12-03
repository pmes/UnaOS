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

use crate::editor::EditorState;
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
