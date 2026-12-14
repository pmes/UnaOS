// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The editor face's LIST and INFO words (STRIAHOSTROADS N, LEDGER SR1353): what each says, for both Stria faces.
//!
//! CHARTER: Stria — shared-core. What the list and info words say: the core text and the note each writes. A child of
//! [`super`] (the face core both Stria faces run: the host `stria::nle_face` and the UnaOS face, STRIA.ELF; the kernel
//! Player until STRIAHOME lands). Each word's arm was the host face's own (handlers/stria/src/nle_face.rs at 672feab4d),
//! moved here with its text and its WRITE ORDER, which [`Line`] names: a word either stands a note beside the error line
//! ([`Line::Note`]), clears the error line then stands its note ([`Line::Info`], the host's `info_say`), or stands a
//! refusal on the error line ([`Line::Error`]). The text fns SR1319-SR1322 moved (`face::info`, `face::notes`) are CALLED.
//! A platform fact a line needs (the document's path and saved state, the row's fitting) comes through
//! [`super::NoteFacts`]; the face's usage table through [`super::EntryFacts`].

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::info;
use super::notes;
use super::words::Faced;
use super::{keys_for_in, action_of_in, NoteState, Said, VERBS};
use crate::editor::{jump_tc, EditorState};
use crate::{Kind, Timeline};

/// How a word's line lands on the face's note storage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    /// The note is set; the error line is left as it stands.
    Note(String),
    /// The error line is cleared, then the note set (the host's `info_say` for a `Said::Note`).
    Info(String),
    /// The refusal stands on the error line; the note is left as it stands.
    Error(String),
}

impl Line {
    /// Write the line onto `n` in its order.
    pub fn write(self, n: &mut NoteState) {
        match self {
            Line::Note(s) => n.set(Some(s)),
            Line::Info(s) => {
                n.error = None;
                n.set(Some(s));
            }
            Line::Error(e) => n.error = Some(e),
        }
    }
}

impl From<Said> for Line {
    /// An info text's answer as the host's `info_say` wrote it.
    fn from(s: Said) -> Line {
        match s {
            Said::Note(n) => Line::Info(n),
            Said::Error(e) => Line::Error(e),
        }
    }
}

/// THE list / info word dispatch: `row` is the word's row in `face::WORDS` (what `class_of` found), `w` the word as typed.
/// `None`: not this word's form (the face answers it as not a face word, as the host's arm declined it).
pub fn said(row: &str, w: &str, f: &mut Faced) -> Option<Line> {
    match row {
        "words" => words(w, f),
        "key-for" => key_for(w, f),
        "key-of" => key_of(w, f),
        "stats" => info::stats_said(&f.ed.timeline, w).map(Line::from),
        "clip-info" => {
            let (st, ed, l) = (&*f.st, &*f.ed, f.layout);
            info::clip_info_said(ed, w, || super::hovered_clip(st, ed, &l)).map(Line::from) // STRIACLIPINFOHOVER (SR9448): nothing selected, the clip under the pointer
        }
        "track-info" => {
            let (st, ed, l) = (&*f.st, &*f.ed, f.layout);
            info::track_info_said(ed, w, || info::track_info_hover_row(&ed.timeline, &l, st.pointer, st.drag.is_some())).map(Line::from) // STRIATRACKINFOHOVER (SR9467): the row under the pointer
        }
        "sources-info" => info::sources_info_said(&f.ed.timeline, w).map(Line::from),
        "doc-info" => info::doc_info_said(f.ed, w, f.facts).map(Line::from),
        "view-info" => (w == "view-info").then(|| Line::Note(info::view_info_note(f.ed, &f.layout))),
        "playhead-info" => (w == "playhead-info").then(|| Line::Info(info::playhead_info_line(&f.ed.timeline, f.ed.playhead))),
        "undo-info" => (w == "undo-info").then(|| Line::Info(info::undo_info_note(f.ed, f.facts.saved()))),
        "marks-info" => (w == "marks-info").then(|| Line::Info(info::marks_info_note(&f.ed.timeline, f.ed.playhead))), // STRIAMARKSINFOMORE (SR9453): the playhead too
        "transition-info" => (w == "transition-info").then(|| Line::Info(info::transition_info_line(f.ed))),
        "marker-info" => (w.trim() == "marker-info").then(|| Line::Note(info::marker_info_note(f.ed))),
        "used" => used(w, f.ed),
        "used-prev" | "used-next" => used_step(w, f.ed),
        "unused" => unused(w, &f.ed.timeline),
        "transitions" => (w == "transitions").then(|| Line::Info(notes::transitions_line(f.ed))),
        "markers" => (w.trim() == "markers").then(|| Line::Note(f.ed.markers_note())),
        "gaps" => gaps(w, f.ed),
        "gap-longest" | "gap-shortest" => matches!(w, "gap-longest" | "gap-shortest").then(|| gap_extreme(w, f.ed)), // STRIAGAPLONGEST (SR9476) / STRIAGAPSHORTEST (SR9499)
        "selection" => (w == "selection").then(|| Line::Info(notes::selection_note(f.ed))),
        "marker-list" => (w.trim() == "marker-list").then(|| marker_list(f.ed)),
        "transition-list" => (w == "transition-list").then(|| match notes::transition_list_line(f.ed) {
            Ok(s) => Line::Info(s),
            Err(e) => Line::Error(format!("{w}: {e}")),
        }),
        "track-list" => (w == "track-list").then(|| Line::Info(format!("{w}: {}", notes::track_list_line(&f.ed.timeline, f.ed.selection.map(|(t, _)| t))))),
        "selection-list" => (w == "selection-list").then(|| selection_list(f.ed)),
        "source-list" => source_list(w, &f.ed.timeline),
        "clip-list" => (w == "clip-list").then(|| clip_list(f.ed)),
        "clipboard-info" => (w == "clipboard-info").then(|| Line::Info(notes::clipboard_note(f.ed))), // STRIACLIPBOARDSTALETRACK (SR9831): each entry's track as it stands now
        _ => None,
    }
}

// ---- the words that tell a person what exists (the seat's order: first) ----

/// STRIAWORDSEARCH: at most this many words listed by `words <text>`, then `; <n> words`.
pub const WORDS_SHOWN: usize = 8;

/// The key actions that are not [`VERBS`] words (the face's `KEYS`, the built-in table), each once, in table order.
pub fn key_actions() -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    for &(_, a) in super::KEYS {
        if !VERBS.contains(&a) && !out.contains(&a) {
            out.push(a);
        }
    }
    out
}

/// `words` or `words and actions`: the count's noun (a key action among the hits makes it the second).
pub fn words_noun(hits: &[&'static str]) -> &'static str {
    if hits.iter().any(|h| !VERBS.contains(h)) { "words and actions" } else { "words" }
}

/// STRIAWORDSSYNTAX (SR9937): a listed word's argument form, from the face's usage table (` <form>` or nothing).
pub fn words_syntax(word: &str, vocab: &dyn super::EntryFacts) -> String {
    let Some(row) = super::vocab::entry_usage(vocab, word) else { return String::new() };
    match row.strip_prefix(word) {
        Some(rest) if rest.starts_with(' ') => format!(" {}", rest.trim_start()),
        _ => format!(" {row}"),
    }
}

/// STRIAWORDSEARCH: `words` (the counts) / `words <text>` (the words and key actions holding `<text>`, each with its argument
/// form and its first key on this face, the line fitted to the face's row).
fn words(w: &str, f: &mut Faced) -> Option<Line> {
    let mut it = w.split_ascii_whitespace();
    if it.next() != Some("words") {
        return None;
    }
    let text = it.collect::<Vec<_>>().join(" ");
    if text.is_empty() {
        return Some(Line::Note(format!("words: {} words, {} key actions, try words <text>", VERBS.len(), key_actions().len())));
    }
    let low = text.to_ascii_lowercase();
    let hits: Vec<&'static str> = VERBS.iter().copied().chain(key_actions()).filter(|x| x.to_ascii_lowercase().contains(low.as_str())).collect();
    if hits.is_empty() {
        return Some(Line::Error(format!("words: nothing matches '{text}'")));
    }
    let shown: Vec<String> = hits
        .iter()
        .take(WORDS_SHOWN)
        .map(|x| match keys_for_in(f.table.keys(), x).first() { // STRIAKEYFORHELP (SR9889): the face's own table, the one the help reads
            Some(k) => format!("{x} ({k})"),
            None => x.to_string(),
        })
        .collect();
    let more = if hits.len() > WORDS_SHOWN { format!("; {} {}", hits.len(), words_noun(&hits)) } else { String::new() };
    let line = format!("words {text}: {}{more}", shown.iter().zip(&hits).map(|(s, x)| format!("{x}{}{}", words_syntax(x, f.vocab), &s[x.len()..])).collect::<Vec<String>>().join(", "));
    Some(Line::Note(f.facts.fit(line)))
}

/// STRIAKEYFOR: `key-for <word>`: the keys that fire it on this face.
fn key_for(w: &str, f: &mut Faced) -> Option<Line> {
    let mut it = w.split_ascii_whitespace();
    if it.next() != Some("key-for") {
        return None;
    }
    let arg = it.collect::<Vec<_>>().join(" ");
    let keys = keys_for_in(f.table.keys(), &arg); // STRIAKEYFORHELP (SR9889): the face's own table, the one the help reads
    Some(if arg.is_empty() {
        Line::Error(String::from("key-for: name a word (key-for <word>)"))
    } else if !keys.is_empty() {
        Line::Note(format!("key-for {arg}: {}", keys.join(", ")))
    } else if VERBS.contains(&arg.as_str()) || super::KEYS.iter().any(|(_, a)| *a == arg) {
        Line::Note(format!("key-for {arg}: no key"))
    } else {
        Line::Error(format!("key-for: '{arg}' is not a word"))
    })
}

/// STRIAKEYOF: `key-of <key name>`: the word a key fires on this face, with its help phrase.
fn key_of(w: &str, f: &mut Faced) -> Option<Line> {
    let mut it = w.split_ascii_whitespace();
    if it.next() != Some("key-of") {
        return None;
    }
    let name = it.collect::<Vec<_>>().join(" ");
    Some(if name.is_empty() {
        Line::Error(String::from("key-of: name a key (key-of <key name>)"))
    } else if let Some(act) = action_of_in(f.table.keys(), &name) { // STRIAKEYFORHELP (SR9889): the face's own table
        let phrase = crate::keys::help_phrase(act);
        let tail = if phrase != act { format!(" ({phrase})") } else { String::new() };
        Line::Note(format!("key-of {name}: {act}{tail}"))
    } else {
        Line::Note(format!("key-of {name}: no action"))
    })
}

// ---- the reel and source words ----

/// STRIAUSED: `used` / `used all`: how many clips play the selected clip's source range (or use its reel at all).
fn used(w: &str, ed: &mut EditorState) -> Option<Line> {
    let rest = w.strip_prefix("used")?;
    if !(rest.is_empty() || rest.starts_with(char::is_whitespace)) {
        return None;
    }
    let all = match rest.trim() {
        "" => false,
        "all" => true,
        _ => return Some(Line::Error("used: usage: used [all]".into())),
    };
    Some(match ed.used(all) {
        Err(_) => Line::Error("used: no clip selected".into()),
        Ok(n) => {
            let c = ed.selected();
            let reel = c.and_then(|c| ed.timeline.source(c.src)).map_or(String::new(), |s| s.reel.clone());
            let (i, o) = c.map_or((0, 0), |c| (c.src_in, c.src_out));
            Line::Info(match (all, n > 1) {
                (false, true) => format!("used: {n} clips of {reel} overlap {i}..{o}"),
                (true, true) => format!("used all: {n} clips of {reel}"),
                (false, false) => format!("used: only this clip plays {reel} {i}..{o}"),
                (true, false) => format!("used all: only this clip uses {reel}"),
            })
        }
    })
}

/// STRIAUSEDSTEP: `used-next` / `used-prev`: the next / previous clip of the selected clip's reel (it seeks there).
fn used_step(w: &str, ed: &mut EditorState) -> Option<Line> {
    let (word, forward) = if w.starts_with("used-next") { ("used-next", true) } else if w.starts_with("used-prev") { ("used-prev", false) } else { return None };
    let rest = &w[word.len()..];
    if !(rest.is_empty() || rest.starts_with(char::is_whitespace)) {
        return None;
    }
    if !rest.trim().is_empty() {
        return Some(Line::Error(format!("{word}: usage: {word}")));
    }
    let reel = ed.selected().and_then(|c| ed.timeline.source(c.src)).map_or(String::new(), |s| s.reel.clone());
    Some(match ed.used_step(forward) {
        Err(_) => Line::Error(format!("{word}: no clip selected")),
        Ok(None) => Line::Error(format!("{word}: no {} clip of {reel}", if forward { "later" } else { "earlier" })),
        Ok(Some(_)) => Line::Info(format!("{word}: {reel} at {}", ed.playhead)),
    })
}

/// STRIAUNUSED: `unused`: the reels no clip uses (four named, then `..`).
fn unused(w: &str, tl: &Timeline) -> Option<Line> {
    let rest = w.strip_prefix("unused")?;
    if !(rest.is_empty() || rest.starts_with(char::is_whitespace)) {
        return None;
    }
    if !rest.trim().is_empty() {
        return Some(Line::Error("unused: usage: unused".into()));
    }
    let names: Vec<String> = tl.unused_sources().into_iter().filter_map(|id| tl.source(id)).map(|s| s.reel.clone()).collect();
    let n = names.len();
    let mut list = names.iter().take(4).cloned().collect::<Vec<_>>().join(", ");
    if n > 4 {
        list.push_str(", ..");
    }
    Some(Line::Info(match n {
        0 => "unused: every reel is used".to_string(),
        1 => format!("unused: 1 reel: {list}"),
        _ => format!("unused: {n} reels: {list}"),
    }))
}

/// The clips of each source, in source order: `(reel, count)`.
pub fn source_clip_counts(tl: &Timeline) -> Vec<(String, usize)> {
    tl.sources.iter().map(|s| (s.reel.clone(), tl.tracks.iter().map(|tr| tr.clips.iter().filter(|c| c.src == s.id).count()).sum::<usize>())).collect()
}

/// STRIASOURCELIST: `source-list`: each source and how many clips use it (six named, then the count).
fn source_list(w: &str, tl: &Timeline) -> Option<Line> {
    let rest = w.strip_prefix("source-list")?;
    if !(rest.is_empty() || rest.starts_with(char::is_whitespace)) {
        return None;
    }
    if !rest.trim().is_empty() {
        return Some(Line::Error("source-list: usage: source-list".into()));
    }
    let counts = source_clip_counts(tl);
    let n = counts.len();
    if n == 0 {
        return Some(Line::Info("source-list: no source".to_string()));
    }
    let mut list = counts
        .iter()
        .take(6)
        .map(|(reel, c)| match c {
            0 => format!("{reel} unused"),
            1 => format!("{reel} 1 clip"),
            _ => format!("{reel} {c} clips"),
        })
        .collect::<Vec<_>>()
        .join(", ");
    if n > 6 {
        list.push_str(&format!(" ..; {n} sources"));
    }
    Some(Line::Info(format!("source-list: {list}")))
}

// ---- the gap words ----

/// A gap length by the timecode-or-tick rule (STRIAGAPSNOTEALL SR9437): `HH:MM:SS:FF` with a frame rate, else `<n> tick(s)`.
pub fn gaps_len(tl: &Timeline, n: i64) -> String {
    match tl.fps() {
        Some(f) => crate::edl::timecode(n, f),
        None => format!("{n} tick{}", if n == 1 { "" } else { "s" }),
    }
}

/// A point in time by the timecode-or-tick rule (STRIAGAPSNOTELEN SR9454).
pub fn gaps_at(fps: Option<u32>, t: i64) -> String {
    fps.map_or_else(|| t.to_string(), |f| crate::edl::timecode(t, f))
}

/// The longest (`shortest` false) or shortest gap of `track`, the first of equals.
pub fn gaps_extreme(tl: &Timeline, track: usize, shortest: bool) -> Option<(i64, i64)> {
    tl.track_gaps(track).into_iter().fold(None, |m: Option<(i64, i64)>, (a, b)| if m.is_some_and(|(x, y)| if shortest { y - x <= b - a } else { y - x >= b - a }) { m } else { Some((a, b)) })
}

/// STRIAGAPLONGEST (SR9476) / STRIAGAPSHORTEST (SR9499): seek to the longest / shortest gap of the gap words' track; `v` is
/// the word.
fn gap_extreme(v: &str, ed: &mut EditorState) -> Line {
    match ed.gap_words_track() {
        Ok(t) => match gaps_extreme(&ed.timeline, t, v == "gap-shortest") {
            Some((a, b)) => {
                ed.seek(a);
                let fps = ed.timeline.fps();
                Line::Info(format!("{v}: gap {} - {}", gaps_at(fps, a), gaps_at(fps, b)))
            }
            None => Line::Error(format!("{v}: no gap on {}", notes::gaps_note_label(&ed.timeline, t))),
        },
        Err(e) => Line::Error(format!("{v}: {e}")),
    }
}

/// STRIAGAPSNOTELEN (SR9454) / STRIAGAPSHORTEST (SR9499): `gaps longest` / `gaps shortest`: the extreme gap of the gap words'
/// track, its length and where it starts (the playhead stays).
fn gaps_longest(end: &str, ed: &EditorState) -> Line {
    match ed.gap_words_track() {
        Ok(t) => {
            let tl = &ed.timeline;
            let label = notes::gaps_note_label(tl, t);
            Line::Info(match gaps_extreme(tl, t, end == "shortest") {
                None => format!("gaps: none on {label}"),
                Some((a, b)) => format!("gaps: {end} on {label} is {} at {}", gaps_len(tl, b - a), gaps_at(tl.fps(), a)),
            })
        }
        Err(e) => Line::Error(format!("gaps: {e}")),
    }
}

/// STRIAGAPSNOTE: `gaps` (the gap words' track and the common gaps) / `gaps all` (every track) / `gaps longest|shortest`.
fn gaps(w: &str, ed: &mut EditorState) -> Option<Line> {
    let mut it = w.split_whitespace();
    if it.next() != Some("gaps") {
        return None;
    }
    let rest: Vec<&str> = it.collect();
    if !rest.is_empty() {
        if rest == ["longest"] || rest == ["shortest"] {
            return Some(gaps_longest(rest[0], ed)); // STRIAGAPSNOTELEN (SR9454) / STRIAGAPSHORTEST (SR9499): says, never seeks
        }
        if rest != ["all"] {
            return Some(Line::Error(format!("gaps: '{}' is not all, longest or shortest", rest.join(" "))));
        }
        let tl = &ed.timeline;
        let s = |n: usize| if n == 1 { "" } else { "s" };
        let parts: Vec<String> = (0..tl.tracks.len())
            .filter_map(|t| {
                let g = tl.track_gaps(t);
                let n = g.len();
                (n > 0).then(|| format!("{} {n} gap{} {}", notes::gaps_note_label(tl, t), s(n), gaps_len(tl, g.iter().map(|(a, b)| b - a).sum::<i64>())))
            })
            .collect();
        let mut note = if parts.is_empty() { String::from("gaps: none") } else { format!("gaps: {}", parts.join(", ")) };
        let common = tl.common_gaps();
        if !common.is_empty() {
            note.push_str(&format!("; {} common, {}", common.len(), gaps_len(tl, common.iter().map(|(a, b)| b - a).sum::<i64>())));
        }
        return Some(Line::Info(note));
    }
    if w != "gaps" {
        return None;
    }
    Some(match ed.gap_words_track() {
        Ok(t) => {
            let tl = &ed.timeline;
            let s = |n: i64| if n == 1 { "" } else { "s" };
            let (gaps, common) = (tl.track_gaps(t), tl.common_gaps());
            let (n, ticks) = (gaps.len() as i64, gaps.iter().map(|(a, b)| b - a).sum::<i64>());
            let (m, u) = (common.len(), common.iter().map(|(a, b)| b - a).sum::<i64>());
            let label = notes::gaps_note_label(tl, t);
            let mut note = if n == 0 { format!("{w}: none on {label}") } else { format!("{w}: {n} gap{} on {label}, {}", s(n), gaps_len(tl, ticks)) };
            if m > 0 {
                note.push_str(&format!("; {m} common, {}", gaps_len(tl, u)));
            }
            Line::Info(note)
        }
        Err(e) => Line::Error(format!("{w}: {e}")),
    })
}

// ---- the list words ----

/// STRIAMARKERLIST: `marker-list`: five markers about the one nearest the playhead (it in brackets), then the count.
fn marker_list(ed: &EditorState) -> Line {
    let (t, k) = info::marker_near(ed);
    let Some(k) = k else { return Line::Note("marker-list: no marker".to_string()) };
    let n = t.len();
    let s = if n <= 5 { 0 } else { k.saturating_sub(2).min(n - 5) };
    let e = (s + 5).min(n);
    let items: Vec<String> = (s..e)
        .map(|j| {
            let name = ed.timeline.marker_at(t[j]).map(|m| m.name.clone()).unwrap_or_default();
            let item = format!("{name} {}", jump_tc(&ed.timeline, t[j]));
            if j == k { format!("[{item}]") } else { item }
        })
        .collect();
    let mut line = format!("marker-list: {}{}{}", if s > 0 { ".. " } else { "" }, items.join(", "), if e < n { " .." } else { "" });
    if n > 5 {
        line.push_str(&format!("; {n} markers"));
    }
    Line::Note(line)
}

/// STRIASELECTIONLIST: `selection-list`: the selected clips (the primary in brackets), five then the count.
fn selection_list(ed: &EditorState) -> Line {
    let tl = &ed.timeline;
    let primary = ed.selection;
    let mut first = None; // the primary's entry index
    let entries: Vec<String> = ed
        .set
        .iter()
        .filter_map(|&(t, i)| {
            let c = tl.tracks.get(t)?.clips.get(i)?;
            let reel = tl.source(c.src).map_or("?", |s| s.reel.as_str());
            Some(((t, i), format!("{reel} on {} at {}", notes::selection_label(tl, t), jump_tc(tl, c.at))))
        })
        .enumerate()
        .map(|(k, (ti, e))| if primary == Some(ti) { first = Some(k); format!("[{e}]") } else { e })
        .collect();
    let n = entries.len();
    Line::Info(if n == 0 {
        String::from("selection-list: none")
    } else if n <= 5 {
        format!("selection-list: {}", entries.join(", "))
    } else {
        match first {
            Some(p) if p >= 5 => format!("selection-list: {} .., {} ..; {n} clips", entries[..4].join(", "), entries[p]),
            _ => format!("selection-list: {} ..; {n} clips", entries[..5].join(", ")),
        }
    })
}

/// STRIACLIPPICK (SR9509): the track `clip-list` and `clip-pick` read: the selected clip's, else the highest video track.
pub fn clip_list_track(ed: &EditorState) -> Option<usize> {
    let tl = &ed.timeline;
    match ed.selection {
        Some((t, _)) if t < tl.tracks.len() => Some(t),
        _ => tl.tracks.iter().rposition(|tr| tr.kind == Kind::Video),
    }
}

/// STRIACLIPLIST: `clip-list`: five clips of the track about the one under the playhead (it in brackets), then the count.
fn clip_list(ed: &EditorState) -> Line {
    let tl = &ed.timeline;
    let Some(t) = clip_list_track(ed) else { return Line::Error("clip-list: no such track".into()) };
    let clips = &tl.tracks[t].clips;
    let label = info::clip_info_track(tl, t);
    let n = clips.len();
    Line::Info(if n == 0 {
        format!("clip-list: no clip on {label}")
    } else {
        let ph = ed.playhead;
        let under = tl.clip_at(t, ph);
        let centre = under.or_else(|| clips.iter().position(|c| c.at > ph)).unwrap_or(n - 1);
        let start = if n > 5 { centre.saturating_sub(2).min(n - 5) } else { 0 };
        let end = (start + 5).min(n);
        let items: Vec<String> = (start..end)
            .map(|i| {
                let e = format!("{} {}", info::clip_info_reel(tl, clips[i]), info::clip_info_time(tl, clips[i].at));
                if under == Some(i) { format!("[{e}]") } else { e }
            })
            .collect();
        let before = if start > 0 { ".. " } else { "" };
        let after = if end < n { " .." } else { "" };
        let count = if n > 5 { format!("; {n} clip{}", if n == 1 { "" } else { "s" }) } else { String::new() };
        format!("clip-list: {label}: {before}{}{after}{count}", items.join(", "))
    })
}

