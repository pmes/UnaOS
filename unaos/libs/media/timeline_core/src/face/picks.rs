// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The editor face's PICK, SELECT, FIND, GOTO and VIEW-STATE words (STRIAHOSTROADS P, LEDGER SR1355), for both Stria faces.
//!
//! CHARTER: Stria — shared-core. The pick / select / find / goto words and the face's own view words (`tc`, `grade-slider`,
//! `rows-up` / `rows-down`): what each selects, seeks or sets, and its line. A child of [`super`] (the face core both Stria
//! faces run: the host `stria::nle_face` and the UnaOS face, STRIA.ELF; the kernel Player until STRIAHOME lands). Each arm
//! is the host face's (handlers/stria/src/nle_face.rs at 672feab4d), moved with its text and its write order; the state it
//! kept in the host face moved beside [`super::State`]: the timecode readout's unit ([`super::State::tc`]) and the last
//! find text ([`WordState::find`]). The face's ONE layout rule ([`lay`]) lives here too: a word that moves the view reads
//! the face's layout back through it (the face's canvas is a fact, [`super::NoteFacts::canvas`]).

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::info;
use super::notes;
use super::says::{clip_list_track, Line};
use super::words::Faced;
use super::State;
use crate::editor::{jump_tc, EditorState, Jump};
use crate::view::{self, Layout, Role, TcUnit};
use crate::EditError;

/// The word road's own memory beside [`super::State`] (strings, so not in the `Copy` State): the last `find-clip` text
/// `find-next` / `find-prev` step through (STRIAFINDNEXT SR9225; was the host face's `find_text`), cleared by Escape
/// ([`super::cancel_live`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WordState {
    pub find: Option<String>,
}

/// THE face layout rule (the host face's `Face::layout` at 672feab4d, moved): the face's tracks laid at `role` on a `w` x `h`
/// canvas, anchored at the face's view, with the header column, the row height step and the first shown row of `st`.
pub fn lay(role: Role, w: u32, h: u32, ed: &EditorState, st: &State) -> Layout {
    Layout::of_role(role, w, h, ed).anchor(st.view, ed.playhead).with_headers(st.headers, ed).with_rows(role, view::ROW_LADDER[st.row_step.min(view::ROW_LADDER.len() - 1)]).with_row0(st.row0)
}

/// The face's layout after a word moved its view or row: [`lay`] on the face's canvas when it says it
/// ([`super::NoteFacts::canvas`]), else the given layout re-anchored and re-rowed (exact while the header column is off).
fn relaid(f: &Faced) -> Layout {
    match f.facts.canvas() {
        Some((role, w, h)) => lay(role, w, h, f.ed, f.st),
        None => f.layout.anchor(f.st.view, f.ed.playhead).with_row0(f.st.row0),
    }
}

/// STRIAGRADESLIDER (SR9986; moved by SR1355): the slider's channels, in its order.
pub const GRADE_SLIDER_CH: [&str; 3] = ["bright", "contrast", "sat"];
/// STRIAGRADESLIDER (SR9986; moved by SR1355): its usage.
pub const GRADE_SLIDER_USAGE: &str = "grade-slider: grade-slider | grade-slider bright | grade-slider contrast | grade-slider sat | grade-slider off";

/// STRIAENTRYWORDS (SR9169; moved by SR1355): a `tc` unit word: [`super::vocab::TC_OFF`] -> `Some(None)`, a unit's word ->
/// `Some(Some(u))`, else `None`.
pub fn tc_unit_of(w: &str) -> Option<Option<TcUnit>> {
    if w == super::vocab::TC_OFF {
        return Some(None);
    }
    TcUnit::ALL.into_iter().find(|u| u.word() == w).map(Some)
}

/// STRIAGOTOMORE (SR9097; moved by SR1355): `goto`'s target: `+<tc>` / `-<tc>` from the playhead, else a timecode or frames.
pub fn goto_target(a: &str, ph: i64, tl: &crate::Timeline) -> Result<i64, String> {
    if a.starts_with(['+', '-']) {
        crate::edl::tc_delta(a, tl).map(|d| ph.saturating_add(d))
    } else {
        crate::edl::tc_entry(a, tl)
    }
}

/// STRIAVIEWSELECTION: the span `view-selection` shows: the selection's row and its clips' extent, else the selected
/// transition's.
pub fn view_selection_span(ed: &EditorState) -> Option<(usize, i64, i64)> {
    if let Some((row, _)) = ed.selection {
        let tl = &ed.timeline;
        let (s, e) = ed.set.iter().filter_map(|&(t, i)| tl.tracks.get(t)?.clips.get(i)).fold((i64::MAX, i64::MIN), |(s, e), c| (s.min(c.at), e.max(c.end())));
        return Some((row, s, e));
    }
    let (track, _) = ed.transition?;
    let x = ed.selected_transition()?;
    Some((track, x.at, x.at + x.dur))
}

/// THE dispatch of this module's words (`row`: the word's row in `face::WORDS`). `None`: not this word's form.
pub fn perform(row: &str, w: &str, f: &mut Faced) -> Option<()> {
    let line = match row {
        "clip-pick" => clip_pick(w, f.ed)?,
        "source-select" => source_select(w, f.ed)?,
        "transition-pick" => transition_pick(w, f.ed)?,
        "marker-pick" => marker_pick(w, f.ed)?,
        "deselect-track" => (w == "deselect-track").then(|| deselect_track(w, f.ed))?,
        "select-at-markers" => (w.trim() == "select-at-markers").then(|| select_at_markers(f.ed))?,
        "select-view" => (w == "select-view").then(|| select_view(f.ed, &f.layout))?,
        "view-selection" => {
            if w != "view-selection" {
                return None;
            }
            view_selection(f)
        }
        "goto" => match goto(w, f) {
            Some(Some(l)) => l,
            Some(None) => return Some(()),
            None => return None,
        },
        "tc" => match tc(w, f.st) {
            Some(Some(l)) => l,
            Some(None) => return Some(()),
            None => return None,
        },
        "find-clip" => find_clip(w, f)?,
        "find-next" | "find-prev" => find_step(w, f)?,
        "grade-slider" => return grade_slider(w, f),
        _ => return None,
    };
    line.write(f.notes);
    Some(())
}

/// STRIACLIPPICK (SR9509): `clip-pick <n>`: select the n-th clip (1 = first) of the clip-list track, named as `clip-info`.
fn clip_pick(w: &str, ed: &mut EditorState) -> Option<Line> {
    let mut words = w.split_ascii_whitespace();
    if words.next() != Some("clip-pick") {
        return None;
    }
    let arg: Vec<&str> = words.collect();
    let Some(t) = clip_list_track(ed) else { return Some(Line::Error("clip-pick: no such track".into())) };
    let tl = &ed.timeline;
    let n = tl.tracks[t].clips.len();
    let label = info::clip_info_track(tl, t);
    let count = format!("{n} clip{} on {label}", if n == 1 { "" } else { "s" });
    let range = if n == 1 { "1".to_string() } else { format!("1 to {n}") };
    let pick = match arg.as_slice() {
        _ if n == 0 => Err(format!("clip-pick: no clip on {label} (0 clips)")),
        [] => Err(format!("clip-pick: needs a clip number, {range} ({count})")),
        [w] => match w.parse::<usize>() {
            Ok(k) if (1..=n).contains(&k) => Ok(k - 1),
            _ => Err(format!("clip-pick: {w} is not {range} ({count})")),
        },
        _ => Err(format!("clip-pick: {} is not {range} ({count})", arg.join(" "))),
    };
    let i = match pick {
        Ok(i) => i,
        Err(e) => return Some(Line::Error(e)),
    };
    ed.transition = None;
    if let Err(e) = ed.select(t, i) {
        return Some(Line::Error(format!("clip-pick: {e}")));
    }
    let tl = &ed.timeline;
    Some(Line::Info(info::clip_info_note(tl, "clip-pick", t, tl.tracks[t].clips[i])))
}

/// STRIASOURCESELECT: `source-select <name>`: select every clip of a source.
fn source_select(w: &str, ed: &mut EditorState) -> Option<Line> {
    let rest = w.strip_prefix("source-select")?;
    if !(rest.is_empty() || rest.starts_with(char::is_whitespace)) {
        return None;
    }
    let name = rest.trim();
    if name.is_empty() {
        return Some(Line::Error("source-select: usage: source-select <name>".into()));
    }
    let Some(id) = ed.timeline.source_by_reel(name).map(|s| s.id) else { return Some(Line::Error(format!("source-select: no source named {name}"))) };
    Some(source_select_line(name, super::select_source(ed, id)))
}

/// STRIASOURCESELECT / STRIASOURCESELECTBIN (SR9903): the line of a source's selection (`n` its clips selected; `None`:
/// the reel is unused): the `source-select` word's and a bin row's pick.
pub fn source_select_line(name: &str, n: Option<usize>) -> Line {
    match n {
        None => Line::Error(format!("source-select: {name} is unused")),
        Some(1) => Line::Info(format!("source-select {name}: 1 clip selected")),
        Some(n) => Line::Info(format!("source-select {name}: {n} clips selected")),
    }
}

/// STRIATRANSITIONPICK: `transition-pick <n>`: select the n-th transition of the transition-list track.
fn transition_pick(w: &str, ed: &mut EditorState) -> Option<Line> {
    let rest = w.strip_prefix("transition-pick")?;
    if !(rest.is_empty() || rest.starts_with(char::is_whitespace)) {
        return None;
    }
    let rest = rest.trim();
    let t = match notes::transition_list_track(ed) {
        Ok(t) => t,
        Err(e) => return Some(Line::Error(format!("transition-pick: {e}"))),
    };
    let label = info::transition_info_label(&ed.timeline, t);
    let n = ed.timeline.tracks.get(t).map_or(0, |tr| tr.transitions.len());
    let count = format!("{n} transition{}", if n == 1 { "" } else { "s" });
    let k = rest.parse::<usize>().ok().filter(|k| (1..=n).contains(k));
    let refusal = match k {
        _ if n == 0 => Some(format!("transition-pick: no transition on {label}, {count}")),
        None if rest.is_empty() => Some(format!("transition-pick: give a number 1 to {n}, {label} has {count}")),
        None => Some(format!("transition-pick: {rest} is not 1 to {n}, {label} has {count}")),
        Some(_) => None,
    };
    if let Some(r) = refusal {
        return Some(Line::Error(r));
    }
    Some(match ed.select_transition(t, k.unwrap_or(1) - 1) {
        Ok(()) => Line::Info(info::transition_info_line(ed)),
        Err(e) => Line::Error(format!("transition-pick: {e}")),
    })
}

/// STRIAMARKERPICK: `marker-pick <n>`: seek to the n-th marker and say it as `marker-info` does.
fn marker_pick(w: &str, ed: &mut EditorState) -> Option<Line> {
    let v = w.trim();
    let rest = v.strip_prefix("marker-pick")?;
    if !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let rest = rest.trim();
    let t = ed.jump_targets(Jump::Marker);
    let n = t.len();
    if n == 0 {
        return Some(Line::Error("marker-pick: no marker".to_string()));
    }
    let range = format!("1 to {n}, {n} marker{}", if n == 1 { "" } else { "s" });
    let k = match rest.parse::<i64>() {
        Ok(k) if k >= 1 && k <= n as i64 => k as usize,
        Ok(k) => return Some(Line::Error(format!("marker-pick: {k} is not {range}"))),
        Err(_) if rest.is_empty() => return Some(Line::Error(format!("marker-pick: no number, {range}"))),
        Err(_) => return Some(Line::Error(format!("marker-pick: '{rest}' is not {range}"))),
    };
    let x = t[k - 1];
    if x > ed.jump_end() {
        return Some(Line::Error(format!("marker-pick: marker past the end at {}", jump_tc(&ed.timeline, x))));
    }
    ed.seek(x);
    Some(Line::Note(info::marker_info_note(ed)))
}

/// STRIADESELECTTRACK: `deselect-track`: drop the selection's clips on the primary's track, keep the rest.
fn deselect_track(v: &str, ed: &mut EditorState) -> Line {
    let label = ed.selection.map(|(t, _)| info::track_info_label(&ed.timeline, t));
    match (ed.deselect_track(), label) {
        (Ok((n, m)), Some(label)) => Line::Info(format!("{v}: {} on {label} dropped, {m} kept", info::track_info_count(n, "clip"))),
        (Err(EditError::OneTrack), Some(label)) => Line::Error(format!("{v}: every selected clip is on {label}")),
        _ => Line::Error(format!("{v}: nothing selected")),
    }
}

/// STRIASELECTATMARKERS: `select-at-markers`: select every clip that starts on a marker.
fn select_at_markers(ed: &mut EditorState) -> Line {
    match ed.select_at_markers() {
        Ok(n) => Line::Info(format!("select-at-markers: {n} clip{} selected", if n == 1 { "" } else { "s" })),
        Err(EditError::Marker) => Line::Error("select-at-markers: no marker".to_string()),
        Err(EditError::NoClip) => Line::Error("select-at-markers: no clip starts on a marker".to_string()),
        Err(e) => Line::Error(format!("select-at-markers: {e}")),
    }
}

/// STRIASELECTVIEW: `select-view`: select every clip lying wholly in the shown span and rows.
fn select_view(ed: &mut EditorState, l: &Layout) -> Line {
    let (first, last, shown) = info::view_shown(l);
    let mut picks = Vec::new();
    for (t, tr) in ed.timeline.tracks.iter().enumerate().take(shown.end).skip(shown.start) {
        for (i, c) in tr.clips.iter().enumerate() {
            if c.at >= first && c.end() <= last + 1 {
                picks.push((t, i));
            }
        }
    }
    if picks.is_empty() {
        return Line::Error("select-view: no clip lies wholly in view".to_string());
    }
    ed.select_many(&picks, false);
    let n = picks.len();
    Line::Note(if n == 1 { "select-view: 1 clip selected".to_string() } else { format!("select-view: {n} clips selected") })
}

/// STRIAVIEWSELECTION: `view-selection`: bring the selection's row and span into view (the shown row, then the view's
/// anchor), and say what shows.
fn view_selection(f: &mut Faced) -> Line {
    let Some((row, s, e)) = view_selection_span(f.ed) else { return Line::Error("view-selection: nothing is selected".to_string()) };
    let l = f.layout;
    let (first, last, shown) = info::view_shown(&l);
    let span_in = s >= first && e <= last + 1;
    if span_in && shown.contains(&row) {
        return Line::Note("view-selection: the selection is already in view".to_string());
    }
    if row < l.rows {
        let r = l.row0_showing(row); // the host face's `show_row`
        if r != l.row0 {
            f.st.row0 = r;
        }
    }
    if !span_in {
        f.st.view = Some((s.max(0), f.ed.playhead));
    }
    let (first, last, _) = info::view_shown(&relaid(f));
    let tl = &f.ed.timeline;
    Line::Note(format!("view-selection: showing {} .. {}, row {}", info::view_info_time(tl, first), info::view_info_time(tl, last), row + 1))
}

/// STRIAGOTO / STRIAGOTOMORE (SR9097): `goto <tc>` / `goto +<tc>` / `goto -<tc>` seeks (no line); a bad timecode or a
/// wrong shape refuses. `Some(None)`: performed, nothing to say.
fn goto(w: &str, f: &mut Faced) -> Option<Option<Line>> {
    let mut words = w.split_whitespace();
    if words.next() != Some("goto") {
        return None;
    }
    let args: Vec<&str> = words.collect();
    Some(match args.as_slice() {
        [a] => match goto_target(a, f.ed.playhead, &f.ed.timeline) {
            Ok(t) => {
                f.ed.seek(t);
                None
            }
            Err(m) => Some(Line::Error(format!("goto: {m}{}", notes::usage_tail(super::vocab::entry_usage(f.vocab, "goto").as_deref())))), // STRIAENTRYUSAGE (SR9210): the usage tail
        },
        _ => Some(Line::Error(String::from(notes::GOTO_USAGE))),
    })
}

/// STRIATIMECODEDISPLAY (SR872) / STRIATCSET (SR908): bare `tc` steps the readout off -> timecode -> frames -> seconds -> off;
/// `tc <unit>` sets it (`tc off` too); an unknown unit refuses with the unit list. `Some(None)`: performed, no line.
fn tc(w: &str, st: &mut State) -> Option<Option<Line>> {
    let mut words = w.split_whitespace();
    if words.next() != Some("tc") {
        return None;
    }
    let args: Vec<&str> = words.collect();
    if !args.is_empty() {
        return Some(match (args.len(), tc_unit_of(args[0])) {
            (1, Some(u)) => {
                st.tc = u;
                None
            }
            _ => Some(Line::Error(format!("tc: unknown unit {} ({})", args.join(" "), super::vocab::tc_units()))), // STRIAENTRYHINT (SR9193): the one unit list
        });
    }
    if w != "tc" {
        return None;
    }
    st.tc = match st.tc {
        None => Some(TcUnit::Timecode),
        Some(TcUnit::Timecode) => Some(TcUnit::Frames),
        Some(TcUnit::Frames) => Some(TcUnit::Seconds),
        Some(TcUnit::Seconds) => None,
    };
    Some(None)
}

/// STRIACLIPFIND / STRIACLIPFINDMARKER (SR9805): `find-clip <text>`: select the first clip of a reel or title holding
/// `<text>` (`@<text>`: a marker's), keep the text for find-next / find-prev.
fn find_clip(w: &str, f: &mut Faced) -> Option<Line> {
    let rest = w.strip_prefix("find-clip")?;
    if !(rest.is_empty() || rest.starts_with(char::is_whitespace)) {
        return None;
    }
    let text = rest.trim();
    Some(if text.is_empty() {
        Line::Error(notes::FIND_CLIP_USAGE.into())
    } else if let Some(e) = text.strip_prefix('@').and_then(|m| notes::find_marker_refusal(&f.ed.timeline, m)) {
        Line::Error(e)
    } else {
        match f.ed.find(text, false).1 {
            0 => Line::Error(format!("find-clip: no clip of {text}")),
            n => {
                f.words.find = Some(text.to_string()); // STRIAFINDNEXT (SR9225): the matched text is kept for find-next / find-prev
                Line::Info(format!("find-clip: {n} clip{} of {text}", if n == 1 { "" } else { "s" }))
            }
        }
    })
}

/// STRIAFINDNEXT (SR9225): `find-next` / `find-prev`: the next / previous clip of the last find-clip.
fn find_step(w: &str, f: &mut Faced) -> Option<Line> {
    let back = match w {
        "find-next" => false,
        "find-prev" => true,
        _ => return None,
    };
    let Some(text) = f.words.find.clone() else { return Some(Line::Error(format!("{w}: find-clip <text> first"))) };
    Some(match f.ed.find(&text, back) {
        (_, 0) => Line::Error(format!("{w}: no clip of {text}")),
        (k, n) => Line::Info(format!("find-clip: {k} of {n} clip{} of {text}", if n == 1 { "" } else { "s" })),
    })
}

/// STRIAGRADESLIDER (SR9986): `grade-slider` steps the armed channel bright -> contrast -> sat -> off, `grade-slider
/// <channel>` / `off` sets it; a wrong form clears the note and refuses with the usage.
fn grade_slider(w: &str, f: &mut Faced) -> Option<()> {
    let mut it = w.split_ascii_whitespace();
    if it.next()? != "grade-slider" {
        return None;
    }
    let arg: Vec<&str> = it.collect();
    let ch = match arg.as_slice() {
        [] => match f.st.grade_slider.ch {
            None => Some(0),
            Some(c) if c < 2 => Some(c + 1),
            Some(_) => None,
        },
        ["off"] => None,
        [name] => match GRADE_SLIDER_CH.iter().position(|n| n == name) {
            Some(i) => Some(i as u8),
            None => {
                f.notes.set(None);
                f.notes.error = Some(GRADE_SLIDER_USAGE.into());
                return Some(());
            }
        },
        _ => {
            f.notes.set(None);
            f.notes.error = Some(GRADE_SLIDER_USAGE.into());
            return Some(());
        }
    };
    f.st.grade_slider.ch = ch;
    f.st.grade_slider.drag = None;
    Line::Info(format!("grade-slider: {}", ch.map_or("off", |c| GRADE_SLIDER_CH[c as usize]))).write(f.notes);
    Some(())
}
