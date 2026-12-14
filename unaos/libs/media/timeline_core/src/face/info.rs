// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The info lines (FACECORE 4c-iv, STRIAFACENOTES, LEDGER SR1319): what the editor says about the clip, the track, the
//! transition, the marks, the view, the history, the sources and the document when a face asks for it.
//!
//! CHARTER: Stria — shared-core. Moved from `stria::nle_face` (the host keeps its word roads' matches and writes and
//! re-exports the public names). Every fn is pure text over [`EditorState`] / [`Timeline`] and the view; a platform fact
//! is asked through [`NoteFacts`] under its omission rule. THE ONE BEHAVIOUR: the host's wording, pinned by the host
//! tests named on each fn; the kernel Player prints none of these lines today (ABSENT there).

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::ops::Range;

use super::notes::{NoteFacts, Said};
use crate::editor::{self, EditorState};
use crate::view::{Hit, Layout};
use crate::{edl, Clip, EditError, Kind, Source, Timeline, Track, Transition};

/// STRIATIMELINEINFO: the reels the `stats` line names before `+<n>`, and the places `stats <reel>` names before `+<n> more`.
pub const INFO_CAP: usize = 8;

/// STRIATRACKINFOHOVERBTN (SR9950): the `Track ?` button's form of `track-info`: it reads no pointer.
pub const TRACK_INFO_BUTTON: &str = "track-info button";

/// STRIATIMELINEINFO: tick `t` as the line writes it (the timeline's timecode, or `<t> ticks` without a frame rate).
pub fn info_time(tl: &Timeline, t: i64) -> String {
    match tl.fps() {
        Some(fps) => edl::timecode(t, fps),
        None => format!("{t} ticks"),
    }
}

/// STRIATIMELINEINFO: THE `stats` line of the whole document (host test `striatimelineinfo_*`).
pub fn info_line(tl: &Timeline) -> String {
    let i = tl.info();
    let unused: Vec<&str> = tl.sources.iter().zip(&i.uses).filter(|(_, n)| **n == 0).map(|(s, _)| s.reel.as_str()).collect();
    let mut s = format!("stats: {} tracks ({} V, {} A), {} clips, {}, {} transitions", i.video + i.audio, i.video, i.audio, i.clips, info_time(tl, i.end), i.transitions);
    if i.xfades > 0 {
        s.push_str(&format!(", {} crossfades", i.xfades));
    }
    s.push_str(&format!(", reels {} used {} unused", tl.sources.len() - unused.len(), unused.len()));
    if !unused.is_empty() {
        let more = unused.len().saturating_sub(INFO_CAP);
        s.push_str(&format!(" ({}{})", unused[..unused.len().min(INFO_CAP)].join(", "), if more > 0 { format!(", +{more}") } else { String::new() }));
    }
    s
}

/// STRIATIMELINEINFO: THE `stats <reel>` line: every place `src` is used, grouped by track.
pub fn reel_places_line(tl: &Timeline, src: &Source) -> String {
    let places = tl.reel_places(src.id);
    if places.is_empty() {
        return format!("stats: {} unused", src.reel);
    }
    let mut s = format!("stats: {} on ", src.reel);
    let mut cur: Option<usize> = None;
    for &(t, at) in places.iter().take(INFO_CAP) {
        if cur != Some(t) {
            if cur.is_some() {
                s.push_str("; ");
            }
            let k = if tl.tracks[t].kind == Kind::Video { 'V' } else { 'A' };
            s.push_str(&format!("{k}{} at ", tl.track_number(t).unwrap_or(t + 1)));
            cur = Some(t);
        } else {
            s.push_str(", ");
        }
        s.push_str(&info_time(tl, at));
    }
    if places.len() > INFO_CAP {
        s.push_str(&format!(", +{} more", places.len() - INFO_CAP));
    }
    s
}

/// STRIATIMELINEINFO: `stats` / `stats <reel>`; `None` for any other word.
pub fn stats_said(tl: &Timeline, v: &str) -> Option<Said> {
    let mut w = v.split_ascii_whitespace();
    if w.next()? != "stats" {
        return None;
    }
    Some(match (w.next(), w.next()) {
        (None, _) => Said::Note(info_line(tl)),
        (Some(reel), None) => tl.source_by_reel(reel).map_or_else(|| Said::Error(format!("stats: {reel}: no such reel")), |s| Said::Note(reel_places_line(tl, s))),
        _ => Said::Error("stats: usage: stats [<reel>]".to_string()),
    })
}

/// STRIAGRADEFACE (SR899): what the reel line appends for a clip graded `g`: `"  bright <b> contrast <c> sat <s>"`; empty
/// at identity.
pub fn grade_note(g: crate::Grade) -> String {
    if g == crate::Grade::IDENTITY {
        return String::new();
    }
    format!("  bright {} contrast {} sat {}", g.brightness, g.contrast, g.saturation)
}

/// STRIACLIPLABELMORE (SR9227): a labelled clip's ` [<label>]`; empty without a label.
pub fn label_tag(c: &Clip) -> String {
    if c.label == 0 { String::new() } else { format!(" [{}]", crate::clip_label_name(c.label)) }
}

/// STRIACLIPNAME (SR9221): a named clip reads `<name> (<reel>)`, else the reel.
pub fn reel_named(c: &Clip, reel: String) -> String {
    if c.name.is_empty() { reel } else { format!("{} ({reel})", c.name.as_str()) }
}

/// STRIAINFOREEL (SR743): the reel line from its parts: `<name>: <summary><note>`, `<name>: <note>` with no summary, `None`
/// with neither.
pub fn reel_words(name: String, summary: Option<String>, note: String) -> Option<String> {
    match summary {
        Some(s) => Some(format!("{name}: {s}{note}")),
        None if !note.is_empty() => Some(format!("{name}: {}", note.trim_start())),
        None => None,
    }
}

/// STRIAINFOREEL (SR743) / STRIASOURCEINFO (SR875): clip `c`'s reel line, `<reel name>: <summary>`, a title's style line
/// in the summary's place, the grade after it; `None` for a reel with nothing to say. The summary is the face's fact
/// ([`NoteFacts::reel_summary`]): without it the line is the grade alone, or `None` (the omission rule).
pub fn clip_reel_line(ed: &EditorState, c: Clip, facts: &dyn NoteFacts) -> Option<String> {
    let s = facts.reel_summary(ed, &c);
    let name = ed.timeline.source(c.src).map_or_else(|| c.src.0.to_string(), |x| x.reel.clone());
    let name = format!("{}{}", reel_named(&c, name), label_tag(&c));
    let style = ed.clip_title_style(c).map(editor::title_style_line);
    let note = if style.is_some() { grade_note(c.grade).replacen("  ", " ", 1) } else { grade_note(c.grade) };
    reel_words(name, style.or(s), note)
}

/// STRIASOURCEINFO (SR875): the `info` word: `Note("info: <reel line>")` (the face stands it), refused `info: no such
/// clip` with nothing selected, `info: <reel>: no media summary` with no reel line; `None` for any other word.
pub fn info_said(ed: &EditorState, v: &str, facts: &dyn NoteFacts) -> Option<Said> {
    if v != "info" {
        return None;
    }
    let Some(c) = ed.selection.and(ed.selected()) else { return Some(Said::Error(format!("info: {}", EditError::NoClip))) };
    Some(match clip_reel_line(ed, c, facts) {
        Some(line) => Said::Note(format!("info: {line}")),
        None => {
            let name = ed.timeline.source(c.src).map_or_else(|| c.src.0.to_string(), |x| x.reel.clone());
            Said::Error(format!("info: {name}: no media summary"))
        }
    })
}

/// STRIACLIPINFO: the note on clip `c` of track `t` under `head` (`clip-info`, or `clip-info (hover)`): `<head>: <reel> on
/// <V1|A1> at <start>, <length>, source <in> .. <out>[, linked]`.
pub fn clip_info_note(tl: &Timeline, head: &str, t: usize, c: Clip) -> String {
    let reel = clip_info_reel(tl, c);
    let linked = if c.group != 0 { ", linked" } else { "" };
    format!("{head}: {reel} on {} at {}, {}, source {} .. {}{linked}", clip_info_track(tl, t), clip_info_time(tl, c.at), clip_info_len(tl, c.len()), clip_info_time(tl, c.src_in), clip_info_time(tl, c.src_out))
}

/// STRIACLIPINFO: a tick by the face's timecode-or-tick rule (`editor::jump_tc`).
pub fn clip_info_time(tl: &Timeline, t: i64) -> String {
    editor::jump_tc(tl, t)
}

/// STRIACLIPINFO: a length in ticks: timecode at 1/fps, else `1 tick` / `<n> ticks`.
pub fn clip_info_len(tl: &Timeline, n: i64) -> String {
    match tl.fps() {
        Some(fps) => edl::timecode(n, fps),
        None => format!("{n} tick{}", if n == 1 { "" } else { "s" }),
    }
}

/// STRIACLIPINFO: a track's label `V<n>` / `A<n>` through `Timeline::track_number`.
pub fn clip_info_track(tl: &Timeline, t: usize) -> String {
    let k = match tl.tracks.get(t).map(|tr| tr.kind) {
        Some(Kind::Audio) => "A",
        _ => "V",
    };
    format!("{k}{}", tl.track_number(t).unwrap_or(t + 1))
}

/// STRIACLIPLIST: a clip's source name, the one rule both notes use (`?` when the source is gone).
pub fn clip_info_reel(tl: &Timeline, c: Clip) -> &str {
    tl.source(c.src).map_or("?", |s| s.reel.as_str())
}

/// STRIACLIPINFOHOVER (SR9448): the hovered clip's `clip-info (hover)` note; `None` with no clip under the pointer.
pub fn clip_info_hover(ed: &EditorState, hovered: Option<(usize, usize)>) -> Option<String> {
    let (t, i) = hovered?;
    let tl = &ed.timeline;
    let c = *tl.tracks.get(t)?.clips.get(i)?;
    Some(clip_info_note(tl, "clip-info (hover)", t, c))
}

/// STRIACLIPINFO: the `clip-info` word: the primary selected clip; nothing selected, the clip under the pointer
/// (`hovered`, asked only then); refused `clip-info: no clip selected`; `None` for any other word.
pub fn clip_info_said(ed: &EditorState, v: &str, hovered: impl FnOnce() -> Option<(usize, usize)>) -> Option<Said> {
    if v != "clip-info" {
        return None;
    }
    let tl = &ed.timeline;
    let Some((t, c)) = ed.selection.and_then(|(t, i)| Some((t, *tl.tracks.get(t)?.clips.get(i)?))) else {
        return Some(clip_info_hover(ed, hovered()).map_or_else(|| Said::Error("clip-info: no clip selected".into()), Said::Note));
    };
    Some(Said::Note(clip_info_note(tl, "clip-info", t, c)))
}

/// STRIATRACKINFO: the `track-info` word (or [`TRACK_INFO_BUTTON`], which reads no pointer): the selection's track, else
/// the row under the pointer (`hover_row`, asked only then: `track-info (hover)`), else the highest video track; refused
/// `track-info: <EditError::NoTrack>`; `None` for any other word.
pub fn track_info_said(ed: &EditorState, v: &str, hover_row: impl FnOnce() -> Option<usize>) -> Option<Said> {
    let button = v == TRACK_INFO_BUTTON;
    let v = if button { "track-info" } else { v };
    if v != "track-info" {
        return None;
    }
    let hover = if ed.selection.is_none() && !button { hover_row() } else { None };
    let tl = &ed.timeline;
    let t = match ed.selection {
        Some((t, _)) => Some(t),
        None => hover.or_else(|| tl.tracks.iter().rposition(|tr| tr.kind == Kind::Video)),
    };
    let head = if hover.is_some() { format!("{v} (hover)") } else { v.to_string() };
    Some(t.and_then(|t| track_info_line(tl, &ed.set, t, &head)).map_or_else(|| Said::Error(format!("{v}: {}", EditError::NoTrack)), Said::Note))
}

/// STRIATRACKINFOHOVER (SR9467): the track row under the pointer `at` in layout `l` (a clip or an empty spot); `None` while
/// a drag is live (`dragging`), with no pointer, or over the ruler or off the track band.
pub fn track_info_hover_row(tl: &Timeline, l: &Layout, at: Option<(f64, f64)>, dragging: bool) -> Option<usize> {
    if dragging {
        return None;
    }
    let (x, y) = at?;
    match l.hit(tl, x, y) {
        Hit::Clip(t, _, _) | Hit::Track(t, _) => Some(t),
        _ => None,
    }
}

/// STRIATRACKINFO: track `t`'s note body under the head `v`; `None` with no such track.
pub fn track_info_line(tl: &Timeline, set: &[(usize, usize)], t: usize, v: &str) -> Option<String> {
    tl.tracks.get(t).map(|tr| {
        let label = track_info_label(tl, t);
        match (tr.clips.first(), tr.clips.last()) {
            (Some(a), Some(z)) => {
                let k = tr.transitions.len();
                let xs = if k == 0 { String::new() } else { format!(", {}", track_info_count(k, "transition")) };
                format!("{v}: {label}, {}, {} .. {}{xs}{}", track_info_count(tr.clips.len(), "clip"), track_info_time(tl, a.at), track_info_time(tl, z.end()), track_info_more(tl, set, t, tr))
            }
            _ => format!("{v}: {label}, empty"),
        }
    })
}

/// STRIATRACKINFO: a track's label, `V<n>` / `A<n>` through [`Timeline::track_number`].
pub fn track_info_label(tl: &Timeline, t: usize) -> String {
    let k = match tl.tracks.get(t).map(|tr| tr.kind) {
        Some(Kind::Audio) => 'A',
        _ => 'V',
    };
    format!("{k}{}", tl.track_number(t).unwrap_or(1))
}

/// STRIATRACKINFO: a tick as the face shows it (`editor::jump_tc`).
pub fn track_info_time(tl: &Timeline, t: i64) -> String {
    editor::jump_tc(tl, t)
}

/// STRIATRACKINFO: a counted noun, pluralised (`1 clip`, `3 clips`).
pub fn track_info_count(n: usize, noun: &str) -> String {
    format!("{n} {noun}{}", if n == 1 { "" } else { "s" })
}

/// STRIATRACKINFOMORE: the crossfades, gaps and selected parts of track `t`'s note (empty when all are zero).
pub fn track_info_more(tl: &Timeline, set: &[(usize, usize)], t: usize, tr: &Track) -> String {
    let mut s = String::new();
    let (k, p, f) = track_info_paired(tl, t, tr);
    if k > 0 {
        s.push_str(&format!(", {}{}", track_info_count(k, "crossfade"), if p > 0 { format!(", {p} paired") } else { String::new() }));
    }
    if f > 0 {
        s.push_str(&format!(", {}", track_info_count(f, "fade")));
    }
    let g = track_info_gaps(tr);
    if g > 0 {
        s.push_str(&format!(", {}", track_info_count(g, "gap")));
    }
    let n = set.iter().filter(|m| m.0 == t).count();
    if n > 0 {
        s.push_str(&format!(", {n} selected"));
    }
    s
}

/// STRIATRACKINFOMORE: the gaps BETWEEN a track's clips (a clip starting after the previous one ends).
pub fn track_info_gaps(tr: &Track) -> usize {
    tr.clips.windows(2).filter(|w| w[1].at > w[0].end()).count()
}

/// STRIATRACKINFOPAIRED: `(total, paired, fades)` of track `t`: the explicit records plus the implied crossfades on cuts
/// with no record, those implied ones alone, and the BL fades; `(0, 0, 0)` on a video track.
pub fn track_info_paired(tl: &Timeline, t: usize, tr: &Track) -> (usize, usize, usize) {
    if tr.kind != Kind::Audio {
        return (0, 0, 0);
    }
    let e = tl.audio_xfades.iter().filter(|x| x.track == t).count();
    let p = (1..tr.clips.len()).filter(|&ci| tl.audio_crossfade(t, ci).is_some() && !tl.audio_xfades.iter().any(|x| x.track == t && x.at == tr.clips[ci].at)).count();
    (e + p, p, track_info_fades(tl, t, tr))
}

/// STRIATRACKINFOBLACK: the fades from / to silence on track `t` (0 on a video track).
pub fn track_info_fades(tl: &Timeline, t: usize, tr: &Track) -> usize {
    (0..tr.clips.len()).map(|ci| usize::from(tl.crossfade_at(t, ci).is_some_and(|x| x.partner == crate::Partner::Silence)) + usize::from(tl.fade_to_silence(t, ci).is_some())).sum()
}

/// STRIAMARKS: a mark's text: timecode at 1/fps, the bare tick otherwise, `unset` with no mark.
pub fn mark_text(m: Option<i64>, fps: Option<u32>) -> String {
    match (m, fps) {
        (Some(t), Some(f)) => edl::timecode(t, f),
        (Some(t), None) => t.to_string(),
        (None, _) => String::from("unset"),
    }
}

/// STRIAMARKSINFO: `marks-info: <in> .. <out>, <length>[, <n> clip(s) inside]` with both marks; `marks-info: in <in>, no
/// out` / `out <out>, no in` with one; `marks-info: none` with neither; then where the playhead stands.
pub fn marks_info_note(tl: &Timeline, ph: i64) -> String {
    let fps = tl.fps();
    let s = match tl.marks {
        (Some(a), Some(b)) => {
            let n = tl.tracks.iter().flat_map(|t| t.clips.iter()).filter(|c| c.at >= a && c.end() <= b).count();
            let inside = if n == 0 { String::new() } else { format!(", {n} clip{} inside", if n == 1 { "" } else { "s" }) };
            format!("marks-info: {} .. {}, {}{inside}", mark_text(Some(a), fps), mark_text(Some(b), fps), mark_text(Some(b - a), fps))
        }
        (Some(a), None) => format!("marks-info: in {}, no out", mark_text(Some(a), fps)),
        (None, Some(b)) => format!("marks-info: out {}, no in", mark_text(Some(b), fps)),
        (None, None) => String::from("marks-info: none"),
    };
    s + &marks_playhead_text(tl.marks, ph, fps)
}

/// STRIAMARKSINFOMORE (SR9453): where the playhead stands against the marks (empty with none).
pub fn marks_playhead_text(marks: (Option<i64>, Option<i64>), ph: i64, fps: Option<u32>) -> String {
    let len = |d: i64| mark_text(Some(d), fps);
    match marks {
        (Some(a), Some(b)) => {
            if ph < a {
                format!(", playhead {} before the in mark", len(a - ph))
            } else if ph < b {
                String::from(", playhead inside")
            } else if ph == b {
                String::from(", playhead at the out mark")
            } else {
                format!(", playhead {} after the out mark", len(ph - b))
            }
        }
        (Some(m), None) | (None, Some(m)) => {
            if ph < m {
                format!(", playhead {} before it", len(m - ph))
            } else if ph == m {
                String::from(", playhead on it")
            } else {
                format!(", playhead {} after it", len(ph - m))
            }
        }
        (None, None) => String::new(),
    }
}

/// STRIAUNDOINFO: `undo-info: <n> step(s) back, <m> forward` and where the save stands in the history (the saved state is
/// the face's fact, [`NoteFacts::saved`]: without it that clause is dropped).
pub fn undo_info_note(ed: &EditorState, saved: Option<&Timeline>) -> String {
    let s = |k: usize| if k == 1 { "step" } else { "steps" };
    let save = match saved {
        None => String::new(),
        Some(clean) if ed.timeline == *clean => ", saved".to_string(),
        Some(clean) => {
            if let Some(k) = ed.undo_holds(clean) {
                format!(", the save is {k} {} back", s(k))
            } else if let Some(k) = ed.redo_holds(clean) {
                format!(", the save is {k} {} forward", s(k))
            } else {
                ", the save is not in the history".to_string()
            }
        }
    };
    let (n, m) = (ed.undo_depth(), ed.redo_depth());
    format!("undo-info: {n} {} back, {m} forward{save}", s(n))
}

/// STRIATRANSITIONINFO: the note for the selected transition, or the count of transitions when none is selected.
pub fn transition_info_line(st: &EditorState) -> String {
    let tl = &st.timeline;
    if let (Some((t, _)), Some(x)) = (st.transition, st.selected_transition()) {
        let kind = edl::kind_code(x.kind);
        let (black, names) = transition_info_more(tl, t, &x);
        let (label, at, len) = (transition_info_label(tl, t), transition_info_tc(tl, x.at), transition_info_tc(tl, x.dur));
        return format!("transition-info: {kind}{black} on {label} at {at}, {len}, {}{names}", x.ease.name());
    }
    match tl.tracks.iter().map(|tr| tr.transitions.len()).sum::<usize>() {
        0 => "transition-info: no transition".to_string(),
        n => format!("transition-info: none selected, {n} transition{}", if n == 1 { "" } else { "s" }),
    }
}

/// STRIATRANSITIONINFO: tick `t` as the message row words it (`editor::jump_tc`).
pub fn transition_info_tc(tl: &Timeline, t: i64) -> String {
    editor::jump_tc(tl, t)
}

/// STRIATRANSITIONINFO: track `t`'s label `V<n>` / `A<n>`.
pub fn transition_info_label(tl: &Timeline, t: usize) -> String {
    let k = if tl.tracks.get(t).is_some_and(|tr| tr.kind == Kind::Video) { "V" } else { "A" };
    format!("{k}{}", tl.track_number(t).unwrap_or(0))
}

/// STRIATRANSITIONINFOMORE: the note's black words and its clip names for transition `x` on track `t`.
pub fn transition_info_more(tl: &Timeline, t: usize, x: &Transition) -> (&'static str, String) {
    if x.from_black {
        return (" from black", String::new());
    }
    if x.to_black {
        return (" to black", String::new());
    }
    let (out, inc) = tl.tracks.get(t).map_or((None, None), |tr| tr.transition_clips(x.at));
    ("", format!(", {} to {}", transition_info_reel(tl, out), transition_info_reel(tl, inc)))
}

/// STRIATRANSITIONINFOMORE: a clip's source name (the source id when the source is missing; `?` with no clip).
pub fn transition_info_reel(tl: &Timeline, c: Option<&Clip>) -> String {
    c.map_or_else(|| "?".to_string(), |c| tl.source(c.src).map_or_else(|| c.src.0.to_string(), |s| s.reel.clone()))
}

/// STRIAMARKERLIST (SR9468): the marker targets and the index of the one nearest the playhead (a marker on it wins; a tie
/// goes earlier); `None` with no marker.
pub fn marker_near(ed: &EditorState) -> (Vec<i64>, Option<usize>) {
    let ph = ed.playhead;
    let t = ed.jump_targets(editor::Jump::Marker);
    let i = t.partition_point(|&x| x < ph);
    let k = match (i.checked_sub(1).map(|j| t[j]), t.get(i).copied()) {
        _ if t.is_empty() => None,
        (_, Some(a)) if a == ph => Some(i),
        (Some(b), Some(a)) => Some(if a - ph < ph - b { i } else { i - 1 }),
        (Some(_), None) => Some(i - 1),
        (None, _) => Some(i),
    };
    (t, k)
}

/// STRIAMARKERINFO (SR9440): `marker-info: <name> at <tc>, <k> of <n>[, <d> before|after the playhead]`, or `marker-info:
/// no marker`.
pub fn marker_info_note(ed: &EditorState) -> String {
    let ph = ed.playhead;
    let (t, k) = marker_near(ed);
    let Some(k) = k else { return "marker-info: no marker".to_string() };
    let tl = &ed.timeline;
    let at = t[k];
    let name = tl.marker_at(at).map(|m| m.name.clone()).unwrap_or_default();
    let mut line = format!("marker-info: {name} at {}, {} of {}", editor::jump_tc(tl, at), k + 1, t.len());
    if at != ph {
        let d = (at - ph).abs();
        let len = if tl.fps().is_some() { editor::jump_tc(tl, d) } else { format!("{d} tick{}", if d == 1 { "" } else { "s" }) };
        line.push_str(&format!(", {len} {} the playhead", if at < ph { "before" } else { "after" }));
    }
    line
}

/// STRIASOURCESINFO: a length of the sources: timecode at 1/fps, else `1 tick` / `<n> ticks`.
pub fn sources_len(tl: &Timeline, t: i64) -> String {
    match tl.fps() {
        Some(fps) => edl::timecode(t, fps),
        None if t == 1 => "1 tick".to_string(),
        None => format!("{t} ticks"),
    }
}

/// STRIASOURCESINFO: `sources-info`: `sources-info: <n> source(s)[, <u> unused], <total length>`, `sources-info: no
/// source`; refused `sources-info: usage: sources-info` with an argument; `None` for any other word.
pub fn sources_info_said(tl: &Timeline, v: &str) -> Option<Said> {
    let rest = v.strip_prefix("sources-info")?;
    if !(rest.is_empty() || rest.starts_with(char::is_whitespace)) {
        return None;
    }
    if !rest.trim().is_empty() {
        return Some(Said::Error("sources-info: usage: sources-info".into()));
    }
    let n = tl.sources.len();
    if n == 0 {
        return Some(Said::Note("sources-info: no source".to_string()));
    }
    let u = tl.unused_sources().len();
    let total: i64 = tl.sources.iter().map(|s| s.duration).sum();
    let count = if n == 1 { "1 source".to_string() } else { format!("{n} sources") };
    let unused = if u == 0 { String::new() } else { format!(", {u} unused") };
    Some(Said::Note(format!("sources-info: {count}{unused}, {}", sources_len(tl, total))))
}

/// STRIASELECTVIEW (SR9473): the span `(first, last)` layout `l` shows and the rows that fit, read once.
pub fn view_shown(l: &Layout) -> (i64, i64, Range<usize>) {
    let fit = l.rows - l.row0_max();
    (l.tick_at(0.0), l.tick_at(l.w.saturating_sub(1) as f64), l.row0..l.row0 + fit)
}

/// STRIAVIEWINFO: `view-info: <first> .. <last>, <rows>[, <n>% of the timeline], playhead ...` for layout `l`.
pub fn view_info_note(ed: &EditorState, l: &Layout) -> String {
    let (first, last, shown) = view_shown(l);
    let tl = &ed.timeline;
    let rows = match (shown.len(), l.rows) {
        (_, 0) => "no rows".to_string(),
        (1, 1) => "the one row".to_string(),
        (s, n) if s == n => "all rows".to_string(),
        (1, n) => format!("row {} of {n}", shown.start + 1),
        (_, n) => format!("rows {} to {} of {n}", shown.start + 1, shown.end),
    };
    format!("view-info: {} .. {}, {rows}{}", view_info_time(tl, first), view_info_time(tl, last), view_info_more(tl, ed.playhead, first, last))
}

/// STRIAVIEWINFO: a tick by the face's timecode-or-tick rule (`editor::jump_tc`).
pub fn view_info_time(tl: &Timeline, t: i64) -> String {
    editor::jump_tc(tl, t)
}

/// STRIAVIEWINFOMORE: the coverage and playhead clauses of the `view-info` note for the shown span `first..=last`.
pub fn view_info_more(tl: &Timeline, ph: i64, first: i64, last: i64) -> String {
    let end = tl.end();
    let mut out = String::new();
    if end > 0 {
        let shown = ((last + 1).min(end) - first.max(0)).max(0);
        out.push_str(&format!(", {}% of the timeline", (shown * 100 / end).min(100)));
    }
    if ph < first {
        out.push_str(&format!(", playhead {} left of view", view_info_time(tl, first - ph)));
    } else if ph > last {
        out.push_str(&format!(", playhead {} right of view", view_info_time(tl, ph - last)));
    } else {
        out.push_str(", playhead in view");
    }
    out
}

/// STRIADOCINFOPATH: `, <n> clip(s) on <k> track(s), ends at <time>`, or `, empty` with no clip on any track.
pub fn doc_info_holds(tl: &Timeline) -> String {
    let n: usize = tl.tracks.iter().map(|t| t.clips.len()).sum();
    if n == 0 {
        return ", empty".to_string();
    }
    let k = tl.tracks.len();
    let (cs, ts) = (if n == 1 { "clip" } else { "clips" }, if k == 1 { "track" } else { "tracks" });
    format!(", {n} {cs} on {k} {ts}, ends at {}", doc_info_tc(tl.end(), tl.fps().unwrap_or(25).max(1)))
}

/// STRIADOCINFOPATH: the end's time (the EDL's one timecode writer).
pub fn doc_info_tc(t: i64, fps: u32) -> String {
    edl::timecode(t, fps)
}

/// STRIASAVENOTE: the document's name ([`NoteFacts::doc_name`]), `untitled` without one.
pub fn doc_info_name(facts: &dyn NoteFacts) -> String {
    facts.doc_name().unwrap_or_else(|| "untitled".to_string())
}

/// STRIADOCINFO / STRIADOCINFOPATH: `doc-info` (`doc-info: <name>, <state><holds>`; the state from the face's path and
/// saved state: `never saved` without a path; without a saved state the state clause is dropped) and `doc-info path`
/// (`doc-info: <path>`, `untitled, no path`); refused `doc-info: '<arg>' is not path`; `None` for any other word.
pub fn doc_info_said(ed: &EditorState, v: &str, facts: &dyn NoteFacts) -> Option<Said> {
    let mut words = v.split_whitespace();
    if words.next() != Some("doc-info") {
        return None;
    }
    let arg = words.collect::<Vec<&str>>().join(" ");
    if !arg.is_empty() {
        if arg != "path" {
            return Some(Said::Error(format!("doc-info: '{arg}' is not path")));
        }
        return Some(Said::Note(format!("doc-info: {}", facts.doc_path().unwrap_or_else(|| "untitled, no path".to_string()))));
    }
    if v != "doc-info" {
        return None;
    }
    let s = |k: usize| if k == 1 { "step" } else { "steps" };
    let state = match (facts.doc_path(), facts.saved()) {
        (None, _) => Some("never saved".to_string()),
        (Some(_), None) => None,
        (Some(_), Some(clean)) if ed.timeline == *clean => Some("saved".to_string()),
        (Some(_), Some(clean)) => Some(if let Some(k) = ed.undo_holds(clean) {
            format!("{k} {} since the save", s(k))
        } else if let Some(k) = ed.redo_holds(clean) {
            format!("{k} {} before the save", s(k))
        } else {
            "changed".to_string()
        }),
    };
    let state = state.map_or_else(String::new, |s| format!(", {s}"));
    Some(Said::Note(format!("doc-info: {}{state}{}", doc_info_name(facts), doc_info_holds(&ed.timeline))))
}

/// STRIAPLAYHEADINFO (moved from stria nle_face.rs by STRIAHOSTROADS N, SR1353): the `playhead-info` line: the playhead's
/// time and the clips under it, three named (`playhead-info: 00:00:01:05, 1 clip: A on V1`), or why there are none.
pub fn playhead_info_line(tl: &Timeline, ph: i64) -> String {
    let time = playhead_info_time(tl, ph);
    let end = tl.end();
    if end <= 0 {
        return format!("playhead-info: {time}, empty timeline");
    }
    if ph >= end {
        return format!("playhead-info: {time}, at the end");
    }
    let hits: Vec<String> = tl
        .clips_at(ph)
        .into_iter()
        .map(|(i, ci)| {
            let c = tl.tracks[i].clips[ci];
            format!("{} on {}", tl.source(c.src).map_or("?", |s| s.reel.as_str()), playhead_info_track(tl, i))
        })
        .collect();
    if hits.is_empty() {
        return format!("playhead-info: {time}, no clip");
    }
    let n = hits.len();
    let mut s = format!("playhead-info: {time}, {n} clip{}: {}", if n == 1 { "" } else { "s" }, hits[..n.min(3)].join(", "));
    if n > 3 {
        s.push_str(", ..");
    }
    s
}

/// The playhead's time on the `playhead-info` line: THE tc rule (STRIAMARKSELNOTETC SR9817).
pub fn playhead_info_time(tl: &Timeline, t: i64) -> String {
    crate::editor::jump_tc(tl, t)
}

/// A track's name on the `playhead-info` line: THE label rule (STRIASELECTIONNOTELABEL SR9843).
pub fn playhead_info_track(tl: &Timeline, track: usize) -> String {
    tl.track_label(track)
}

#[cfg(test)]
mod faceinfo_tests {
    use super::*;
    use crate::face::notes::NoFacts;
    use crate::{Clip, Timebase, TransitionKind};
    use alloc::vec;

    /// The host's `synth_fixture` timeline (stria::nle_face): A and B 50 ticks at 25 fps, V1 and A1 each A 13..23 at 0,
    /// B 0..10 at 10, A 23..33 at 25.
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

    /// A face with every fact: the summary `media`, a path `/d/cut.edl`, a saved state.
    struct Facts<'a> {
        saved: Option<&'a Timeline>,
    }
    impl NoteFacts for Facts<'_> {
        fn reel_summary(&self, _: &EditorState, _: &Clip) -> Option<String> {
            Some("media".into())
        }
        fn doc_path(&self) -> Option<String> {
            Some("/d/cut.edl".into())
        }
        fn doc_name(&self) -> Option<String> {
            Some("cut.edl".into())
        }
        fn saved(&self) -> Option<&Timeline> {
            self.saved
        }
    }

    fn note(s: Option<Said>) -> String {
        match s {
            Some(Said::Note(n)) => n,
            other => panic!("{other:?}"),
        }
    }
    fn error(s: Option<Said>) -> String {
        match s {
            Some(Said::Error(e)) => e,
            other => panic!("{other:?}"),
        }
    }

    /// HOST ORACLE TABLE: the strings the host suite asserts, each row named by its host test (tests/nle.rs), the scene
    /// rebuilt on an EditorState, byte for byte.
    #[test]
    fn faceinfo_host_table() {
        // striaclipinfo_face_note
        let mut st = EditorState::new(synth());
        assert_eq!(error(clip_info_said(&st, "clip-info", || None)), "clip-info: no clip selected", "striaclipinfo_face_note");
        st.select(0, 1).unwrap();
        assert_eq!(note(clip_info_said(&st, "clip-info", || None)), "clip-info: B on V1 at 00:00:00:10, 00:00:00:10, source 00:00:00:00 .. 00:00:00:10", "striaclipinfo_face_note");
        assert_eq!(clip_info_said(&st, "clip-infox", || None), None);
        // striatrackinfo_face_word
        let st = EditorState::new(synth());
        assert_eq!(note(track_info_said(&st, "track-info", || None)), "track-info: V1, 3 clips, 00:00:00:00 .. 00:00:01:10, 1 gap", "striatrackinfo_face_word");
        let mut st1 = EditorState::new(synth());
        st1.select(1, 0).unwrap();
        assert_eq!(note(track_info_said(&st1, "track-info", || None)), "track-info: A1, 3 clips, 00:00:00:00 .. 00:00:01:10, 1 gap, 1 selected", "striatrackinfo_face_word");
        let x = synth().add_transition(0, 10, TransitionKind::Dissolve, 4).unwrap();
        assert_eq!(note(track_info_said(&EditorState::new(x), "track-info", || None)), "track-info: V1, 3 clips, 00:00:00:00 .. 00:00:01:10, 1 transition, 1 gap", "striatrackinfo_face_word");
        let mut tl2 = synth();
        tl2.add_track(Kind::Video);
        assert_eq!(note(track_info_said(&EditorState::new(tl2), "track-info", || None)), "track-info: V2, empty", "striatrackinfo_face_word");
        let mut tl3 = synth();
        tl3.tb = Timebase { num: 1001, den: 30000 };
        assert_eq!(note(track_info_said(&EditorState::new(tl3), "track-info", || None)), "track-info: V1, 3 clips, 0 .. 35, 1 gap", "striatrackinfo_face_word");
        // the hover row (striatrackinfohover_face_hover's head) and the button (striatrackinfohoverbtn_button_reads_no_pointer)
        assert_eq!(note(track_info_said(&st, "track-info", || Some(1))), "track-info (hover): A1, 3 clips, 00:00:00:00 .. 00:00:01:10, 1 gap");
        assert_eq!(note(track_info_said(&st, TRACK_INFO_BUTTON, || panic!("the button reads no pointer"))), "track-info: V1, 3 clips, 00:00:00:00 .. 00:00:01:10, 1 gap");
        // striamarksinfo_word_notes
        let mut tl0 = synth();
        tl0.tracks[1].clips.clear();
        let mut st = EditorState::new(tl0);
        st.seek(12);
        let cases: [((Option<i64>, Option<i64>), &str); 6] = [
            ((Some(5), Some(15)), "marks-info: 00:00:00:05 .. 00:00:00:15, 00:00:00:10, playhead inside"),
            ((Some(0), Some(20)), "marks-info: 00:00:00:00 .. 00:00:00:20, 00:00:00:20, 2 clips inside, playhead inside"),
            ((Some(10), Some(20)), "marks-info: 00:00:00:10 .. 00:00:00:20, 00:00:00:10, 1 clip inside, playhead inside"),
            ((Some(5), None), "marks-info: in 00:00:00:05, no out, playhead 00:00:00:07 after it"),
            ((None, Some(15)), "marks-info: out 00:00:00:15, no in, playhead 00:00:00:03 before it"),
            ((None, None), "marks-info: none"),
        ];
        for (m, want) in cases {
            st.set_marks(m).unwrap();
            assert_eq!(marks_info_note(&st.timeline, st.playhead), want, "striamarksinfo_word_notes {m:?}");
        }
        // striaundoinfo_names_the_save
        let mut st = EditorState::new(synth());
        let clean = st.timeline.clone();
        assert_eq!(undo_info_note(&st, Some(&clean)), "undo-info: 0 steps back, 0 forward, saved", "striaundoinfo_names_the_save");
        st.select(0, 1).unwrap();
        st.seek(15);
        assert_eq!(st.verb("split"), Some(Ok(())));
        let clean = st.timeline.clone();
        for t in [17, 19] {
            st.seek(t);
            assert_eq!(st.verb("split"), Some(Ok(())));
        }
        assert_eq!(undo_info_note(&st, Some(&clean)), "undo-info: 3 steps back, 0 forward, the save is 2 steps back", "striaundoinfo_names_the_save");
        for _ in 0..3 {
            assert_eq!(st.verb("undo"), Some(Ok(())));
        }
        assert_eq!(undo_info_note(&st, Some(&clean)), "undo-info: 0 steps back, 3 forward, the save is 1 step forward", "striaundoinfo_names_the_save");
        // striasourcesinfo_face_note
        assert_eq!(note(sources_info_said(&synth(), "sources-info")), "sources-info: 2 sources, 00:00:04:00", "striasourcesinfo_face_note");
        let mut tl1 = synth();
        tl1.add_source("C", 50);
        assert_eq!(note(sources_info_said(&tl1, "sources-info")), "sources-info: 3 sources, 1 unused, 00:00:06:00", "striasourcesinfo_face_note");
        assert_eq!(error(sources_info_said(&tl1, "sources-info now")), "sources-info: usage: sources-info", "striasourcesinfo_face_note");
        let mut tl2 = Timeline::new(25);
        tl2.add_source("C", 30);
        assert_eq!(note(sources_info_said(&tl2, "sources-info")), "sources-info: 1 source, 1 unused, 00:00:01:05", "striasourcesinfo_face_note");
        tl2.tb = Timebase { num: 2, den: 25 };
        assert_eq!(note(sources_info_said(&tl2, "sources-info")), "sources-info: 1 source, 1 unused, 30 ticks", "striasourcesinfo_face_note");
        assert_eq!(note(sources_info_said(&Timeline::new(25), "sources-info")), "sources-info: no source", "striasourcesinfo_face_note");
        assert_eq!(sources_info_said(&tl2, "sources-infox"), None);
        // striatimelineinfo_stats_refusals_by_name
        assert_eq!(error(stats_said(&synth(), "stats Z")), "stats: Z: no such reel");
        assert_eq!(error(stats_said(&synth(), "stats A B")), "stats: usage: stats [<reel>]");
        assert_eq!(note(stats_said(&synth(), "stats A")), reel_places_line(&synth(), synth().source_by_reel("A").unwrap()));
        assert_eq!(stats_said(&synth(), "statsx"), None);
        // striatransitioninfo_face_notes: no transition, then the count
        assert_eq!(transition_info_line(&EditorState::new(synth())), "transition-info: no transition");
        let x = synth().add_transition(0, 10, TransitionKind::Dissolve, 4).unwrap();
        assert_eq!(transition_info_line(&EditorState::new(x)), "transition-info: none selected, 1 transition");
        // doc-info with every fact (striadocinfo_note's shape, striadocinfopath_path_note)
        let st = EditorState::new(synth());
        let clean = st.timeline.clone();
        let f = Facts { saved: Some(&clean) };
        assert_eq!(note(doc_info_said(&st, "doc-info", &f)), "doc-info: cut.edl, saved, 6 clips on 2 tracks, ends at 00:00:01:10");
        assert_eq!(note(doc_info_said(&st, "doc-info path", &f)), "doc-info: /d/cut.edl");
        assert_eq!(error(doc_info_said(&st, "doc-info size", &f)), "doc-info: 'size' is not path");
        assert_eq!(doc_info_said(&st, "doc-infox", &f), None);
        // info with a summary
        let mut st = EditorState::new(synth());
        assert_eq!(error(info_said(&st, "info", &f)), "info: no such clip");
        st.select(0, 1).unwrap();
        assert_eq!(note(info_said(&st, "info", &f)), "info: B: media");
    }

    /// THE NO-FACTS FACE (the kernel Player's band today): every fn that asks a fact answers a whole sentence by the
    /// omission rule (NoteFacts' doc): never empty where the host says something, never a panic.
    #[test]
    fn faceinfo_no_facts_table() {
        let mut st = EditorState::new(synth());
        st.select(0, 1).unwrap();
        let rows: [(&str, String); 7] = [
            ("info (no summary: the host's absent-fact text)", error(info_said(&st, "info", &NoFacts))),
            ("clip_reel_line (no summary, identity grade: nothing to say)", clip_reel_line(&st, st.selected().unwrap(), &NoFacts).unwrap_or_else(|| "None".into())),
            ("doc-info (no path: untitled, never saved)", note(doc_info_said(&st, "doc-info", &NoFacts))),
            ("doc-info path", note(doc_info_said(&st, "doc-info path", &NoFacts))),
            ("doc_info_name", doc_info_name(&NoFacts)),
            ("undo-info (no saved state: the save clause dropped)", undo_info_note(&st, NoFacts.saved())),
            ("stats", note(stats_said(&st.timeline, "stats"))),
        ];
        let want = [
            "info: B: no media summary",
            "None",
            "doc-info: untitled, never saved, 6 clips on 2 tracks, ends at 00:00:01:10",
            "doc-info: untitled, no path",
            "untitled",
            "undo-info: 0 steps back, 0 forward",
            "stats: 2 tracks (1 V, 1 A), 6 clips, 00:00:01:10, 0 transitions, reels 2 used 0 unused",
        ];
        for ((name, got), want) in rows.iter().zip(want) {
            assert!(!got.is_empty(), "{name}");
            assert_eq!(got, want, "{name}");
        }
        // a graded clip with no summary still says its grade (the summary clause dropped)
        let c = st.selected().unwrap();
        st.timeline.tracks[0].clips[1].grade = crate::Grade { brightness: 100, ..crate::Grade::IDENTITY };
        let _ = c;
        let line = clip_reel_line(&st, st.selected().unwrap(), &NoFacts).unwrap();
        assert!(line.starts_with("B: bright 100"), "{line}");
        // a path but no saved state: the state clause dropped
        struct PathOnly;
        impl NoteFacts for PathOnly {
            fn doc_path(&self) -> Option<String> {
                Some("/d/x.edl".into())
            }
            fn doc_name(&self) -> Option<String> {
                Some("x.edl".into())
            }
        }
        assert_eq!(note(doc_info_said(&st, "doc-info", &PathOnly)), "doc-info: x.edl, 6 clips on 2 tracks, ends at 00:00:01:10");
    }

    /// The `stats` overflow: past INFO_CAP unused reels the line names the rest as `+<n>` (striatimelineinfo_stats_reel_places_and_cap).
    #[test]
    fn faceinfo_stats_cap() {
        let mut tl = synth();
        for i in 0..INFO_CAP + 2 {
            tl.add_source(&format!("U{i}"), 10);
        }
        let s = info_line(&tl);
        assert!(s.ends_with(", +2)"), "{s}");
        assert!(s.contains(&format!("reels 2 used {} unused", INFO_CAP + 2)), "{s}");
    }
}
