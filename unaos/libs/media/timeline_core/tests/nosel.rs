// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! STRIANOSEL (LEDGER SR1338, R136): what every editor word does with NOTHING selected, through THE dispatch both faces call
//! (`EditorState::verb`). The table is the per-word table measured at 3644fd3ee (the evidence copy names each row's kind and
//! gloss): SR1312's fixture (V1 and A1 hold A[0,20)@0 and B[0,10)@30, V2 holds B[0,10)@30), playhead 5, nothing selected.

use timeline_core::editor::{nosel_kind, refusal_note, Acted, CutForm, EditorState, NoSel, NOSEL};
use timeline_core::face::notes::{acted_tail, clip_words, needs_selection_note, nothing_to_cut_note};
use timeline_core::face::{self, Event, Input, KeyIn, Keymap, Road, Route, Surfaces, KEYS};
use timeline_core::keys;
use timeline_core::{Clip, EditError, Kind, Timeline};

/// (word, the answer after this arc, the timeline changed, the clip / tracks it acted on: `V1 clip 1` or `V1 A1`).
const TABLE: &[(&str, &str, bool, &str)] = &[
    ("mark-in", "Ok", true, "V1 A1"),
    ("mark-out", "Ok", true, "V1 A1"),
    ("zoom+", "Ok", false, ""),
    ("zoom-", "Ok", false, ""),
    ("redo", "Ok", false, ""),
    ("delete", "Err(NoClip)", false, ""),
    ("home", "Ok", false, ""),
    ("end", "Ok", false, ""),
    ("undo", "Ok", false, ""),
    ("prev", "Ok", false, ""),
    ("next", "Ok", false, ""),
    ("prev 10", "Ok", false, ""),
    ("next 10", "Ok", false, ""),
    ("nudge-", "Err(NoClip)", false, ""),
    ("nudge+", "Err(NoClip)", false, ""),
    ("nudge-10", "Err(NoClip)", false, ""), // STRIAHOSTROADS E (SR1354): the step words joined THE dispatch, kind 2 (the seat's Q2)
    ("nudge+10", "Err(NoClip)", false, ""),
    ("[", "Err(NoClip)", false, ""),
    ("]", "Err(NoClip)", false, ""),
    ("mark in", "Ok", true, ""),
    ("mark out", "Ok", true, ""),
    ("mark clear", "Ok", false, ""),
    ("slip-", "Err(NoClip)", false, ""),
    ("slip+", "Err(NoClip)", false, ""),
    ("slide-", "Err(NoClip)", false, ""),
    ("slide+", "Err(NoClip)", false, ""),
    ("slip-10", "Err(NoClip)", false, ""),
    ("slip+10", "Err(NoClip)", false, ""),
    ("slide-10", "Err(NoClip)", false, ""),
    ("slide+10", "Err(NoClip)", false, ""),
    ("mark", "Ok", true, ""),
    ("roll-", "Err(NoClip)", false, ""),
    ("roll+", "Err(NoClip)", false, ""),
    ("roll-10", "Err(NoClip)", false, ""), // STRIAHOSTROADS E (SR1354)
    ("roll+10", "Err(NoClip)", false, ""),
    // STRIAHOSTROADS T (SR1356): NOSEL-VERBS, the seat's ruling A (measured on this fixture through EditorState::verb)
    ("speed", "Ok", true, "V1 clip 1"), // kind 3 either: the clip the picture shows at the playhead, 2x
    ("rspeed", "Ok", true, "V1 clip 1"),
    ("title", "Ok", true, ""), // Same: a 5 s card at the playhead, as before
    ("swap-prev-sync", "Err(NoClip)", false, ""), // a spelling: its form `swap-prev sync`, Need
    ("swap-next-sync", "Err(NoClip)", false, ""),
    ("duration-ripple", "Err(NoClip)", false, ""), // a spelling of `duration- ripple`
    ("duration+ripple", "Err(NoClip)", false, ""),
    ("close-sync", "Ok", true, ""), // a spelling of `close-gaps sync`
    ("close-all", "Ok", true, ""), // a spelling of `close-gaps all`
    ("copy", "Err(NoClip)", false, ""),
    ("cut", "Err(NoClip)", false, ""),
    ("paste", "Err(NoClip)", false, ""),
    ("paste-insert", "Err(NoClip)", false, ""),
    ("track-up", "Err(NoClip)", false, ""),
    ("track-down", "Err(NoClip)", false, ""),
    ("cut-", "Ok", false, ""),
    ("cut+", "Ok", false, ""),
    ("marker-", "Ok", false, ""),
    ("marker+", "Ok", false, ""),
    ("insert", "Err(NoClip)", false, ""),
    ("overwrite", "Err(NoClip)", false, ""),
    ("insert-marked", "Err(NoMarks(Both))", false, ""),
    ("overwrite-marked", "Err(NoMarks(Both))", false, ""),
    ("xfade", "Err(NoClip)", false, ""),
    ("xfade-curve", "Err(NoClip)", false, ""),
    ("gain-", "Ok", true, "A1 clip 1"),
    ("gain+", "Ok", true, "A1 clip 1"),
    ("track-gain-", "Ok", true, "A1 clip 1"),
    ("track-gain+", "Ok", true, "A1 clip 1"),
    ("mute", "Ok", true, "V1 clip 1"),
    ("solo", "Ok", true, "V1 clip 1"),
    ("bright-", "Ok", true, "V1 clip 1"),
    ("bright+", "Ok", true, "V1 clip 1"),
    ("contrast-", "Ok", true, "V1 clip 1"),
    ("contrast+", "Ok", true, "V1 clip 1"),
    ("sat-", "Ok", true, "V1 clip 1"),
    ("sat+", "Ok", true, "V1 clip 1"),
    ("opacity-", "Ok", true, "V1 clip 1"),
    ("opacity+", "Ok", false, "V1 clip 1"),
    ("clip-off", "Ok", true, "V1 clip 1"),
    ("select-fwd", "Ok", false, ""),
    ("select-back", "Err(Select)", false, ""),
    ("select-track", "Err(NoClip)", false, ""),
    ("select-invert", "Ok", false, ""),
    ("select-under", "Ok", false, ""),
    ("select-same", "Err(NoClip)", false, ""),
    ("pan-", "Ok", true, "A1 clip 1"),
    ("pan", "Ok", false, "A1 clip 1"),
    ("pan+", "Ok", true, "A1 clip 1"),
    ("unmark all", "Err(Marker)", false, ""),
    ("crop-l+", "Ok", true, "V1 clip 1"),
    ("crop-l-", "Ok", false, "V1 clip 1"),
    ("crop-t+", "Ok", true, "V1 clip 1"),
    ("crop-t-", "Ok", false, "V1 clip 1"),
    ("crop-r+", "Ok", true, "V1 clip 1"),
    ("crop-r-", "Ok", false, "V1 clip 1"),
    ("crop-b+", "Ok", true, "V1 clip 1"),
    ("crop-b-", "Ok", false, "V1 clip 1"),
    ("link-av", "Ok", true, ""),
    ("unlink", "Err(NoClip)", false, ""),
    ("link", "Err(NoClip)", false, ""),
    ("unlink-all", "Ok", false, ""),
    ("pip key", "Ok", true, "V1 clip 1"),
    ("pip unkey", "Err(XKey)", false, "V1 clip 1"),
    ("source", "Err(NoClip)", false, ""),
    ("unload", "Ok", false, ""),
    ("src-prev", "Err(NoSource)", false, ""),
    ("src-next", "Err(NoSource)", false, ""),
    ("src-in", "Err(NoSource)", false, ""),
    ("src-out", "Err(NoSource)", false, ""),
    ("match", "Ok", false, ""),
    ("match-back", "Err(NoSource)", false, ""),
    ("dur-", "Err(Transition)", false, ""),
    ("dur+", "Err(Transition)", false, ""),
    ("env", "Ok", true, "A1 clip 1"),
    ("env-del", "Err(Gain)", false, "A1 clip 1"),
    ("env-", "Ok", true, "A1 clip 1"),
    ("env+", "Ok", true, "A1 clip 1"),
    ("reverse", "Ok", true, "V1 clip 1"),
    ("opacity-key", "Ok", true, "V1 clip 1"),
    ("opacity-unkey", "Err(OpacityKey)", false, "V1 clip 1"),
    ("point prev", "Err(NoPoint)", false, "V1 clip 1"),
    ("point next", "Err(NoPoint)", false, "V1 clip 1"),
    ("target", "Ok", false, ""),
    ("pan-key", "Ok", true, "A1 clip 1"),
    ("pan-unkey", "Err(PanKey)", false, "A1 clip 1"),
    ("track-lock", "Ok", true, "V1 clip 1"),
    ("split-all", "Ok", true, ""),
    ("label", "Ok", true, "V1 clip 1"),
    ("top", "Ok", true, "V1 A1"),
    ("tail", "Ok", true, "V1 A1"),
    ("top-ripple", "Ok", true, "V1 A1"),
    ("tail-ripple", "Ok", true, "V1 A1"),
    ("extend-in", "Err(NoClip)", false, ""),
    ("extend-out", "Err(NoClip)", false, ""),
    ("dup", "Err(NoClip)", false, ""),
    ("dup-ripple", "Err(NoClip)", false, ""),
    ("split-marks", "Err(NoMarks(Both))", false, ""),
    ("swap-prev", "Err(NoClip)", false, ""),
    ("swap-next", "Err(NoClip)", false, ""),
    ("fade-both", "Ok", false, "A1 clip 1"),
    ("extend-in-ripple", "Err(NoClip)", false, ""),
    ("extend-out-ripple", "Err(NoClip)", false, ""),
    ("reverse-order", "Err(NoClip)", false, ""),
    ("select-marks", "Err(NoMarks(Both))", false, ""),
    ("snapshot", "Ok", false, ""),
    ("snapshot-restore", "Err(Snapshot)", false, ""),
    ("trim-marks", "Err(NoMarks(Both))", false, ""),
    ("crop-marks", "Err(NoMarks(Both))", false, ""),
    ("lift-marks", "Err(NoMarks(Both))", false, ""),
    ("extract-marks", "Err(NoMarks(Both))", false, ""),
    ("replace", "Err(NoClip)", false, ""),
    ("heal", "Err(Heal)", false, ""),
    ("swap-prev sync", "Err(NoClip)", false, ""),
    ("swap-next sync", "Err(NoClip)", false, ""),
    ("gap-next", "Err(Gap)", false, ""),
    ("gap-prev", "Ok", false, ""),
    ("gap-close", "Ok", true, ""),
    ("transition-next", "Err(NoTransition)", false, ""),
    ("transition-prev", "Err(NoTransition)", false, ""),
    ("transition-first", "Err(NoTransition)", false, ""),
    ("transition-last", "Err(NoTransition)", false, ""),
    ("clips-up", "Err(NoClip)", false, ""),
    ("clips-down", "Err(NoClip)", false, ""),
    ("marker-left", "Err(Marker)", false, ""),
    ("marker-right", "Err(Marker)", false, ""),
    ("align-start", "Err(Align)", false, ""),
    ("align-end", "Err(Align)", false, ""),
    ("align-here", "Err(AlignNone)", false, ""),
    ("align-end-here", "Err(AlignNone)", false, ""),
    ("purge-unused", "Err(NothingUnused)", false, ""),
    ("in-", "Err(MarkUnset)", false, ""),
    ("in+", "Err(MarkUnset)", false, ""),
    ("out-", "Err(MarkUnset)", false, ""),
    ("out+", "Err(MarkUnset)", false, ""),
    ("marks-here", "Err(MarkUnset)", false, ""),
    ("marks-all", "Ok", true, ""),
    ("goto-edit", "Err(NoUndo)", false, ""),
    ("goto-redo", "Err(NoRedo)", false, ""),
    ("clip-center", "Err(Center)", false, ""),
    ("mark-selection", "Err(NoClip)", false, ""),
    ("mark-clip", "Ok", true, ""),
    ("mark-track", "Ok", true, ""),
    ("select-linked", "Err(NoClip)", false, ""),
    ("alone", "Err(NoClip)", false, ""),
    ("undo-all", "Ok", false, ""),
    ("redo-all", "Ok", false, ""),
    ("marker-first", "Ok", false, ""),
    ("marker-last", "Ok", false, ""),
    ("copy-here", "Err(NoClip)", false, ""),
    ("attrs-copy", "Err(Attrs)", false, ""),
    ("attrs-paste", "Err(Attrs)", false, ""),
    ("mark-markers", "Err(Marker)", false, ""),
    ("gap-close-all", "Ok", true, ""),
    ("gap-close-tracks", "Ok", true, ""),
    ("gap-close-sync", "Ok", true, ""),
    ("fill-gap", "Err(NoClip)", false, ""),
    ("fill-gap-before", "Err(NoClip)", false, ""),
    ("butt", "Err(AlignNone)", false, ""),
    ("track-dup", "Err(TrackDup)", false, ""),
    ("goto-in", "Err(MarkUnset)", false, ""),
    ("goto-out", "Err(MarkUnset)", false, ""),
    ("clip-center-marks", "Err(CenterMarks)", false, ""),
    ("marker-clips", "Ok", true, ""),
    ("marker-selection", "Err(NoClip)", false, ""),
    ("split", "Ok", true, "V1 A1"),
    ("{", "Err(NoClip)", false, ""),
    ("}", "Err(NoClip)", false, ""),
    ("zoom0", "Ok", false, ""),
    ("size", "Ok", true, "V1 clip 1"),
    ("unmark", "Err(Marker)", false, ""),
    ("gap", "Err(NoClip)", false, ""),
    ("close-gaps sync", "Ok", true, ""),
    ("track+ video", "Ok", true, ""),
    ("track-", "Err(NoTrack)", false, ""),
    ("freeze", "Ok", true, ""),
    // NOSEL-VERBS-ALL NV1 (SR1389): measured at 58b35539e (nosel-verbs-all.md); no behaviour moves
    ("paste-over", "Err(NoClip)", false, ""),
    ("insert-all", "Err(NoClip)", false, ""),
    ("insert-marked-all", "Err(NoMarks(Both))", false, ""),
    ("gap-select", "Ok", true, ""),
    ("in--", "Err(MarkUnset)", false, ""),
    ("in++", "Err(MarkUnset)", false, ""),
    ("out--", "Err(MarkUnset)", false, ""),
    ("out++", "Err(MarkUnset)", false, ""),
    ("marker colour", "Err(Marker)", false, ""),
    ("marker range", "Err(Marker)", false, ""),
    ("marker marks", "Err(Marker)", false, ""),
    ("marker-at-marks", "Err(Marks)", false, ""),
    ("marker-clear-marks", "Err(NoMarks(Both))", false, ""),
    ("marker-every", "Err(Marker)", false, ""),
    ("marker-keep-marks", "Err(NoMarks(Both))", false, ""),
    ("marker-snap", "Err(Marker)", false, ""),
    ("marker-renumber", "Err(Marker)", false, ""),
    ("marker-trim-marks", "Err(NoMarks(Both))", false, ""),
    ("through", "Ok", false, ""),
    ("select-here", "Ok", false, ""),
    ("select-video", "Ok", false, ""),
    ("select-audio", "Ok", false, ""),
    ("select-short", "Err(ShortLength)", false, ""),
    ("select-gaps-short", "Err(ShortLength)", false, ""),
    ("track+ audio", "Ok", true, ""),
    ("freeze-all", "Ok", true, ""),
    ("snapshots", "Ok", false, ""),
    ("snapshot-drop", "Err(Snapshot)", false, ""),
    ("playhead-snap", "Ok", false, ""),
    ("match-attrs", "Err(Match)", false, ""),
    ("track-clear", "Err(TrackClear)", false, ""),
    ("track-clear-after", "Err(TrackClear)", false, ""),
    ("track-clear-before", "Err(TrackClear)", false, ""),
    ("track-clear-marks", "Err(NoMarks(Both))", false, ""),
    ("track-cut-marks", "Err(NoMarks(Both))", false, ""),
    ("rtrim", "None", false, ""),
    ("slip", "None", false, ""),
    ("slide", "None", false, ""),
    ("nudge", "None", false, ""),
    // NOSEL-VERBS-ALL NV2 (SR1390): measured; the refusal is as before but for select-same-attrs (Q4: was Err(Attrs))
    ("lift", "Err(NoClip)", false, ""),
    ("split-sel", "Err(NoClip)", false, ""),
    ("goto-sel", "Err(NoClip)", false, ""),
    ("move-here", "Err(NoClip)", false, ""),
    ("duration-", "Err(NoClip)", false, ""),
    ("duration+", "Err(NoClip)", false, ""),
    ("select-label", "Err(NoClip)", false, ""),
    ("transition-all", "Err(NoClip)", false, ""),
    ("transition-none", "Err(NoClip)", false, ""),
    ("clips-to", "Err(NoTrack)", false, ""),
    ("select-same-attrs", "Err(NoClip)", false, ""),
    // NOSEL-VERBS-ALL NV3 (SR1391): measured; a refusal is the word's own on the lent clip (at playhead 5: V1 / A1 clip 1, no title, full frame)
    ("gain", "Ok", false, "A1 clip 1"),
    ("fade-in", "Ok", true, "A1 clip 1"),
    ("fade-out", "Ok", true, "A1 clip 1"),
    ("env-curve", "Err(Gain)", false, ""),
    ("pip", "Ok", true, "V1 clip 1"),
    ("pip left", "Err(Xform)", false, ""),
    ("pip right", "Err(Xform)", false, ""),
    ("pip up", "Err(Xform)", false, ""),
    ("pip down", "Err(Xform)", false, ""),
    ("crop", "Ok", false, "V1 clip 1"),
    ("scale-", "Ok", true, "V1 clip 1"),
    ("scale+", "Err(Xform)", false, ""),
    ("title-size-", "Err(NoSource)", false, ""),
    ("title-size+", "Err(NoSource)", false, ""),
    ("title-align", "Err(NoSource)", false, ""),
    ("title-ink", "Err(NoSource)", false, ""),
    ("title-style", "Err(NoSource)", false, ""),
    ("opacity-ease", "Err(OpacityKey)", false, ""),
    ("pitch", "Ok", true, "V1 clip 1"),
    ("reset-attrs", "Ok", false, "V1 clip 1"),
    ("attrs", "Ok", false, "V1 clip 1"),
    ("track-gain", "Ok", false, "A1 clip 1"),
    ("close-gaps", "Ok", true, "V1 clip 1"),
    ("close-gaps keep", "Ok", true, "V1 clip 1"),
    ("fill-gaps", "Ok", true, "V1 clip 1"),
    ("fill-gaps-before", "Err(Negative)", false, ""),
    ("close-gaps all", "Ok", true, ""), // NV3: the whole-timeline forms under the close-gaps head keep acting on every track, no clip lent
    ("close-gaps keep all", "Ok", true, ""),
    ("close-gaps keep sync", "Ok", true, ""),
    ("kind", "Err(Transition)", false, ""), // NOSEL-VERBS-ALL NV4 (SR1392): the fixture has no transition in reach: as before
    ("ease", "Err(Transition)", false, ""),
];

fn fixture() -> EditorState {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    let b = tl.add_source("B", 50);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    tl.add_track(Kind::Video);
    for t in 0..2 {
        tl.tracks[t].clips = vec![Clip::new(a, 0, 20, 0), Clip::new(b, 0, 10, 30)];
    }
    tl.tracks[2].clips = vec![Clip::new(b, 0, 10, 30)];
    let mut st = EditorState::new(tl);
    st.seek(5);
    st
}

/// Two video and two audio tracks, each holding A[0,20)@0; playhead 5. The tracks' labels name them (no index assumed).
fn stacked() -> EditorState {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    for k in [Kind::Video, Kind::Video, Kind::Audio, Kind::Audio] {
        tl.add_track(k);
    }
    for t in 0..4 {
        tl.tracks[t].clips = vec![Clip::new(a, 0, 20, 0)];
    }
    let mut st = EditorState::new(tl);
    st.seek(5);
    st
}

/// V1 and A1 hold A[0,10)@0, B[0,10)@10 (butted) and A[10,20)@25 (a gap 20..25).
fn butted() -> EditorState {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    let b = tl.add_source("B", 50);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    for t in 0..2 {
        tl.tracks[t].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 10, 10), Clip::new(a, 10, 20, 25)];
    }
    EditorState::new(tl)
}

fn track(st: &EditorState, label: &str) -> usize {
    (0..st.timeline.tracks.len()).find(|&t| st.timeline.track_label(t) == label).unwrap()
}

fn res(r: Option<Result<(), EditError>>) -> String {
    match r {
        None => "None".into(),
        Some(Ok(())) => "Ok".into(),
        Some(Err(e)) => format!("Err({e:?})"),
    }
}

/// The acted clip's words, or the cut tracks' labels.
fn acted_on(st: &EditorState) -> String {
    match st.acted() {
        Some(Acted::Clip { at, .. }) => clip_words(&st.timeline, *at),
        Some(Acted::Cut { tracks, .. }) => tracks.iter().map(|&t| st.timeline.track_label(t)).collect::<Vec<_>>().join(" "),
        Some(Acted::Edit { track, at }) => timeline_core::editor::cut_words(&st.timeline, *track, *at), // STRIAHOSTROADS T (SR1356)
        None => String::new(),
    }
}

fn kind(w: &str) -> NoSel {
    NOSEL.iter().find(|r| r.0 == w).unwrap().1
}

/// The per-word table: every row's answer, change and target; nothing selected after a kind-1 / 2 / 3 / track word; a kind-2
/// `NoClip` says what it needs; a kind-1 `NoClip` that nothing is there to cut.
#[test]
fn strianosel_per_word_table() {
    assert_eq!(TABLE.len(), 292); // NOSEL-VERBS-ALL NV1 (SR1389): + 39; NV2 (SR1390): + 11; NV3 (SR1391): + 26 and the 3 whole-timeline forms (NOSEL_FORMS); NV4 (SR1392): + kind, ease; STRIAHOSTROADS E (SR1354): 198 + nudge-10, nudge+10, roll-10, roll+10; T (SR1356): + the nine NOSEL-VERBS rows
    assert_eq!(TABLE.len(), NOSEL.len());
    for &(w, want, changed, on) in TABLE {
        let mut st = fixture();
        let tl0 = st.timeline.clone();
        let r = st.verb(w);
        assert_eq!(res(r), want, "{w}");
        assert_eq!(st.timeline != tl0, changed, "{w}");
        let k = kind(w);
        if !matches!(k, NoSel::Same(_) | NoSel::Cut(CutForm::AllTracks)) {
            assert_eq!((st.selection, st.set.len()), (None, 0), "{w}: nothing selected after");
        }
        if r == Some(Ok(())) {
            assert_eq!(acted_on(&st), on, "{w}");
        } else {
            assert_eq!(st.acted(), None, "{w}");
        }
        if let Some(Err(e)) = r {
            let note = refusal_note(w, &e);
            match (k, e) {
                (NoSel::Need, EditError::NoClip) => assert_eq!(note, needs_selection_note(w), "{w}"),
                _ => assert_eq!(note, format!("{w}: {e}"), "{w}"),
            }
        }
    }
}

/// THE DRIFT GATE: every `Answer::Editor` word of keys ROWS has exactly one NOSEL row, and every row is such a word.
#[test]
fn strianosel_table_covers_keys_rows() {
    let mut words: Vec<&str> = Vec::new();
    for r in keys::ROWS {
        if r.answer == keys::Answer::Editor && !words.contains(&r.verb) {
            words.push(r.verb);
        }
    }
    words.extend(NOSEL_VERBS); // STRIAHOSTROADS T (SR1356): NOSEL-VERBS, the arc's edit words (ruling A)
    words.extend(NOSEL_VERBS_ALL_KINDED); // NOSEL-VERBS-ALL (SR1389 onward)
    words.extend(NOSEL_FORMS); // NOSEL-VERBS-ALL NV3 (SR1391): argument forms with their own row
    for w in &words {
        assert_eq!(NOSEL.iter().filter(|r| r.0 == *w).count(), 1, "{w}: one kind");
    }
    for r in NOSEL {
        assert!(words.contains(&r.0), "{}: not an Answer::Editor word of ROWS", r.0);
    }
    assert_eq!(words.len(), NOSEL.len());
}

/// Kind 3: stacked clips: the video word takes the clip the schedule shows (V2), V1 when V2's clip is off or V2 is muted, V2's
/// off clip when nothing is shown; the audio word the highest heard (A2); the either word the video rule.
#[test]
fn strianosel_kind3_stacked_takes_the_shown_clip() {
    let on = |st: &mut EditorState, w: &str| {
        assert_eq!(st.verb(w), Some(Ok(())), "{w}");
        acted_on(st)
    };
    let mut st = stacked();
    assert_eq!(on(&mut st, "opacity-"), "V2 clip 1");
    assert_eq!(on(&mut st, "gain-"), "A2 clip 1");
    assert_eq!(on(&mut st, "label"), "V2 clip 1");
    let mut st = stacked();
    let v2 = track(&st, "V2");
    st.timeline.tracks[v2].clips[0].off = true;
    assert_eq!(on(&mut st, "opacity-"), "V1 clip 1");
    let mut st = stacked();
    st.timeline.tracks[v2].muted = true;
    assert_eq!(on(&mut st, "bright-"), "V1 clip 1");
    let mut st = stacked();
    let v1 = track(&st, "V1");
    st.timeline.tracks[v1].clips.clear();
    st.timeline.tracks[v2].clips[0].off = true;
    assert_eq!(on(&mut st, "clip-off"), "V2 clip 1");
    assert!(!st.timeline.tracks[v2].clips[0].off, "clip-off switched the off clip back on");
}

/// The target: kind 1 cuts only the target track; kind 3 takes the target's clip; a video word with an audio target refuses
/// `Kind`; a locked target refuses `Locked` for both kinds; a track word takes the target track.
#[test]
fn strianosel_target_tracks() {
    let mut st = stacked();
    let (v1, v2, a1) = (track(&st, "V1"), track(&st, "V2"), track(&st, "A1"));
    st.set_target(Some(v1)).unwrap();
    let tl0 = st.timeline.clone();
    assert_eq!(st.verb("split"), Some(Ok(())));
    assert_eq!(st.timeline.tracks[v1].clips.len(), 2);
    for t in [v2, a1] {
        assert_eq!(st.timeline.tracks[t], tl0.tracks[t], "untargeted track untouched");
    }
    assert_eq!(acted_on(&st), "V1");
    let mut st = stacked();
    st.set_target(Some(v1)).unwrap();
    assert_eq!(st.verb("opacity-"), Some(Ok(())));
    assert_eq!(acted_on(&st), "V1 clip 1");
    assert_eq!(st.verb("gain-"), Some(Err(EditError::Kind)));
    assert_eq!(st.verb("mute"), Some(Ok(())));
    assert!(st.timeline.tracks[v1].muted);
    let mut st = stacked();
    st.set_target(Some(a1)).unwrap();
    assert_eq!(st.verb("opacity-"), Some(Err(EditError::Kind)));
    assert_eq!(st.verb("label"), Some(Ok(())));
    assert_eq!(acted_on(&st), "A1 clip 1");
    let mut st = stacked();
    st.set_target(Some(v1)).unwrap();
    st.timeline.tracks[v1].locked = true;
    let tl0 = st.timeline.clone();
    assert_eq!(st.verb("split"), Some(Err(EditError::Locked)));
    assert_eq!(st.verb("top"), Some(Err(EditError::Locked)));
    assert_eq!(st.verb("opacity-"), Some(Err(EditError::Locked)));
    assert_eq!(st.timeline, tl0);
}

/// Kind 1 with no target skips a locked track (as split-all does) and the note names it; every other track is cut.
#[test]
fn strianosel_kind1_skips_a_locked_track() {
    for w in ["split", "top", "tail", "top-ripple", "tail-ripple", "mark-in", "mark-out"] {
        let mut st = stacked();
        let v2 = track(&st, "V2");
        st.timeline.tracks[v2].locked = true;
        let tl0 = st.timeline.clone();
        assert_eq!(st.verb(w), Some(Ok(())), "{w}");
        assert_eq!(st.timeline.tracks[v2], tl0.tracks[v2], "{w}: the locked track left as is");
        assert_eq!(acted_on(&st), "V1 A1 A2", "{w}");
        assert_eq!(acted_tail(&st), "; V2 locked: left as is", "{w}");
        assert_eq!((st.selection, st.set.len()), (None, 0), "{w}");
    }
    let mut st = stacked();
    for t in 0..4 {
        st.timeline.tracks[t].locked = true;
    }
    assert_eq!(st.verb("split"), Some(Err(EditError::Locked)));
}

/// Boundaries (the schedule's half-open rule): on a clip's first frame that clip; on the end of one = the next one's first
/// frame, the next; the timeline's first frame its first clip; in a gap nothing. Kind 1 refuses on an edit and in a gap,
/// and its note says nothing is there to cut. Kind 2 refuses everywhere; kind 3 and a track word in a gap `NothingUnder` (NV2, SR1390).
#[test]
fn strianosel_boundaries() {
    for (ph, clip) in [(0, Some(1)), (9, Some(1)), (10, Some(2)), (19, Some(2)), (20, None), (24, None), (25, Some(3))] {
        for (w, tr) in [("opacity-", "V1"), ("gain-", "A1"), ("label", "V1"), ("mute", "V1")] {
            let mut st = butted();
            st.seek(ph);
            let r = st.verb(w);
            match clip {
                Some(n) => {
                    assert_eq!(r, Some(Ok(())), "{w} at {ph}");
                    assert_eq!(acted_on(&st), format!("{tr} clip {n}"), "{w} at {ph}");
                }
                None => assert_eq!(r, Some(Err(EditError::NothingUnder)), "{w} at {ph}"), // NOSEL-VERBS-ALL NV2 (SR1390, Q3): was Err(if mute NoTrack else NoClip)
            }
        }
        let mut st = butted();
        st.seek(ph);
        let r = st.verb("split");
        if matches!(ph, 0 | 10 | 20 | 24 | 25) {
            assert_eq!(r, Some(Err(EditError::NoClip)), "split at {ph}");
            assert_eq!(refusal_note("split", &EditError::NoClip), nothing_to_cut_note("split"));
        } else {
            assert_eq!(r, Some(Ok(())), "split at {ph}");
        }
        let mut st = butted();
        st.seek(ph);
        assert_eq!(st.verb("delete"), Some(Err(EditError::NoClip)), "delete at {ph}");
    }
}

/// A linked pair: the word with nothing selected does EXACTLY what a click on the picked clip then the word does (the click
/// brings the mate); the note names the picked clip and the mate when the word changed it.
#[test]
fn strianosel_linked_pair_is_click_then_word() {
    let linked = || {
        let mut st = fixture();
        st.timeline.tracks[0].clips[0].group = 1;
        st.timeline.tracks[1].clips[0].group = 1;
        st
    };
    for (w, picked) in [("opacity-", (0, 0)), ("gain-", (1, 0)), ("label", (0, 0)), ("reverse", (0, 0)), ("mute", (0, 0))] {
        let mut a = linked();
        let ra = a.verb(w);
        let mut b = linked();
        b.select(picked.0, picked.1).unwrap();
        let before = b.timeline.clone();
        let set = b.set.clone();
        let rb = b.verb(w);
        assert_eq!(ra, rb, "{w}");
        assert_eq!(a.timeline, b.timeline, "{w}: the same edit as click-then-word");
        let mates: Vec<(usize, usize)> = set.into_iter().filter(|&m| m != picked && before.tracks[m.0].clips[m.1] != b.timeline.tracks[m.0].clips[m.1]).collect();
        eprintln!("linked {w}: {ra:?} mates={mates:?}");
        if ra != Some(Ok(())) {
            assert_eq!((a.acted(), acted_tail(&a)), (None, String::new()), "{w}");
            continue;
        }
        assert_eq!(a.acted(), Some(&Acted::Clip { at: picked, mates: mates.clone() }), "{w}");
        let mut tail = format!(" on {}", clip_words(&a.timeline, picked));
        for m in mates {
            tail.push_str(&format!(" and {}", clip_words(&a.timeline, m)));
        }
        assert_eq!(acted_tail(&a), tail, "{w}");
    }
}

/// Every kind-3 and track word, wherever its arm puts the selection, leaves nothing selected; undo leaves nothing selected
/// and restores the timeline, redo re-applies it, one step each.
#[test]
fn strianosel_selection_stays_nothing_and_undo_is_one_step() {
    for &(w, k) in NOSEL {
        if !matches!(k, NoSel::Attr(_) | NoSel::Track(_) | NoSel::Cut(_)) || k == NoSel::Cut(CutForm::AllTracks) {
            continue;
        }
        for st0 in [fixture(), stacked()] {
            let mut st = st0.clone();
            let tl0 = st.timeline.clone();
            let r = st.verb(w);
            assert_eq!((st.selection, st.set.len()), (None, 0), "{w}");
            if r == Some(Ok(())) && st.timeline != tl0 {
                let after = st.timeline.clone();
                assert_eq!(st.undo_depth(), 1, "{w}: one step");
                assert_eq!(st.verb("undo"), Some(Ok(())));
                assert_eq!((&st.timeline, st.selection, st.set.len()), (&tl0, None, 0), "{w}: undo");
                assert_eq!(st.verb("redo"), Some(Ok(())));
                assert_eq!((&st.timeline, st.selection), (&after, None), "{w}: redo");
            }
        }
    }
}

/// The history entry names the clip the word acted on, as the note does.
#[test]
fn strianosel_history_names_the_clip() {
    let mut st = fixture();
    assert_eq!(st.verb("gain-"), Some(Ok(())));
    assert_eq!(st.history_line(1), "history: 1 gain step -1.0 dB (A1 clip 1)");
    assert_eq!(st.verb("opacity-"), Some(Ok(())));
    assert_eq!(st.history_line(1), "history: 2 opacity step -10 % (V1 clip 1)");
    assert_eq!(st.verb("split"), Some(Ok(())));
    assert_eq!(st.history_line(1), "history: 3 split");
}

/// Through the face: a key reaches the rule by the ONE key table (`face::word` -> `face::route` -> `EditorState::verb`), the
/// input order's Band row answering it.
#[test]
fn strianosel_through_the_face() {
    for (name, text, w, want) in [("s", true, "split", Some(Ok(()))), ("Delete", false, "delete", Some(Err(EditError::NoClip))), ("8", true, "opacity-", Some(Ok(()))), ("Q", true, "mute", Some(Ok(())))] {
        let mut st = fixture();
        let input = Input::Key(KeyIn::Host { name, text });
        let ev = Event { input: Some(input), from: Surfaces::default() };
        let mut got = None;
        let mut fired = None;
        let took = face::dispatch(&ev, |road| {
            if road != Road::Band {
                return None;
            }
            let word = face::word(&input, &Keymap::default(), KEYS)?;
            fired = Some(word);
            match face::route(word, false)? {
                Route::Editor(v) | Route::Verb(v) => {
                    got = Some(st.verb(v));
                    Some(true)
                }
                _ => Some(false),
            }
        });
        assert!(took, "{name}");
        assert_eq!(fired, Some(w), "{name}");
        assert_eq!(got, Some(want), "{name}");
        assert_eq!(nosel_kind(w), Some(kind(w)));
        assert_eq!(st.selection, None, "{name}");
    }
}

// ---- STRIAHOSTROADS T (LEDGER SR1356): NOSEL-VERBS and NOSEL-TRANSITION (named tail block) ----

/// NOSEL-VERBS (ruling A): the edit words STRIAHOSTROADS moved into THE dispatch that are no keys ROWS word; NOSEL holds them.
const NOSEL_VERBS: [&str; 9] = ["speed", "rspeed", "title", "swap-prev-sync", "swap-next-sync", "duration-ripple", "duration+ripple", "close-sync", "close-all"];


/// NOSEL-VERBS-ALL NV3 (SR1391): argument forms with their own NOSEL row: the whole-timeline forms under the `close-gaps` head
/// (a Track word since NV3), so the head's row never lends them a clip. Not `face::WORDS` rows; the drift gate reads them here.
const NOSEL_FORMS: [&str; 3] = ["close-gaps all", "close-gaps keep all", "close-gaps keep sync"];

/// NOSEL-VERBS-ALL (SR1389 onward): the owed words given their kind in this arc, in the order they were given it; the drift
/// gate reads them beside keys ROWS and NOSEL_VERBS.
const NOSEL_VERBS_ALL_KINDED: [&str; 78] = ["paste-over", "insert-all", "insert-marked-all", "gap-select", "in--", "in++", "out--", "out++", "marker colour", "marker range", "marker marks", "marker-at-marks", "marker-clear-marks", "marker-every", "marker-keep-marks", "marker-snap", "marker-renumber", "marker-trim-marks", "through", "select-here", "select-video", "select-audio", "select-short", "select-gaps-short", "track+ audio", "freeze-all", "snapshots", "snapshot-drop", "playhead-snap", "match-attrs", "track-clear", "track-clear-after", "track-clear-before", "track-clear-marks", "track-cut-marks", "rtrim", "slip", "slide", "nudge", "lift", "split-sel", "goto-sel", "move-here", "duration-", "duration+", "select-label", "transition-all", "transition-none", "clips-to", "select-same-attrs", "gain", "fade-in", "fade-out", "env-curve", "pip", "pip left", "pip right", "pip up", "pip down", "crop", "scale-", "scale+", "title-size-", "title-size+", "title-align", "title-ink", "title-style", "opacity-ease", "pitch", "reset-attrs", "attrs", "track-gain", "close-gaps", "close-gaps keep", "fill-gaps", "fill-gaps-before", "kind", "ease"];

/// NOSEL-VERBS-ALL (SR1389-SR1392): every Editor word of the face's word table has its NOSEL row (R136: each word has ONE
/// nothing-selected kind); a new Editor word without one goes red here. (Was `striahostroads_nosel_verbs_all_is_exact`, which
/// held the owed list NOSEL_VERBS_ALL exactly: 78 words at SR1356, empty at SR1392, so the list is gone.)
#[test]
fn strianosel_every_editor_word_has_a_row() {
    let editor: Vec<&str> = face::WORDS.iter().filter(|r| r.1 == face::Class::Editor).map(|r| r.0).collect();
    assert_eq!(editor.len(), 289);
    let no_kind: Vec<&str> = editor.iter().copied().filter(|w| !NOSEL.iter().any(|r| r.0 == *w)).collect();
    assert_eq!(no_kind, Vec::<&str>::new(), "every Editor word has its NOSEL row");
    for w in NOSEL_VERBS {
        assert!(editor.contains(&w) && NOSEL.iter().any(|r| r.0 == w), "{w}: an Editor word with its kind");
    }
}

/// THE REACH, measured: on `butted()` (V1 / A1: A[0,10)@0 | B[0,10)@10 butted, A[10,20)@25), `xfade` with nothing selected and
/// the playhead in B (15) takes the A1 edit at 10 (the last edit at or before it; the next, 20, is a gap's start): one commit,
/// a crossfade at 10, the note and the undo step name the cut, nothing selected after. From 30 (in the third clip) the edits
/// bounding it are 25 (no clip ends there) and 35: no edit in reach, and the word refuses exactly as before (`NoClip`).
#[test]
fn striahostroads_nosel_transition_xfade_reach() {
    let mut st = butted();
    st.seek(15);
    assert_eq!(st.verb("xfade"), Some(Ok(())));
    assert!(st.timeline.audio_xfades.iter().any(|x| x.track == 1 && x.at == 10), "the crossfade on the A1 cut at 10");
    assert_eq!((st.selection, st.set.len(), st.transition, st.undo_depth()), (None, 0, None, 1));
    assert_eq!(acted_tail(&st), " on A1 cut at 00:00:00:10");
    assert_eq!(st.history(1)[0].1, Some("xfade (A1 cut at 00:00:00:10)"));
    assert_eq!(st.verb("xfade-curve"), Some(Ok(())), "the crossfade the cut now holds takes the curve word");
    let mut st = butted();
    st.seek(30);
    let tl0 = st.timeline.clone();
    assert_eq!(st.verb("xfade"), Some(Err(EditError::NoClip)), "no edit in reach: as before");
    assert_eq!(st.timeline, tl0);
}

/// THE TIE: the playhead exactly between two butted audio edits (10 and 20, playhead 15) takes the EARLIER one.
#[test]
fn striahostroads_nosel_transition_tie_is_the_earlier() {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    tl.add_track(Kind::Audio);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(a, 10, 20, 10), Clip::new(a, 20, 30, 20)];
    let mut st = EditorState::new(tl);
    st.seek(15);
    assert_eq!(st.acting_cut("xfade").map(|c| (c.0, c.1)), Ok((0, 10)));
    st.seek(16);
    assert_eq!(st.acting_cut("xfade").map(|c| (c.0, c.1)), Ok((0, 20)), "one frame later the later edit is nearer");
}

/// `dur-` / `dur+` with nothing selected take the transition on the edit nearest the playhead (the kernel Player's `gap_select`
/// half goes with this rule), leave nothing selected, name the cut; a locked track is passed over; a selected transition
/// keeps its own road.
#[test]
fn striahostroads_nosel_transition_dur() {
    let mut st = butted();
    st.timeline = st.timeline.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, 4).unwrap();
    st.seek(12);
    let dur0 = st.timeline.tracks[0].transitions[0].dur;
    assert_eq!(st.verb("dur+"), Some(Ok(())));
    assert_eq!(st.timeline.tracks[0].transitions[0].dur, dur0 + 1);
    assert_eq!((st.selection, st.transition), (None, None), "nothing selected after");
    assert_eq!(acted_tail(&st), " on V1 cut at 00:00:00:10");
    let mut locked = butted();
    locked.timeline = locked.timeline.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, 4).unwrap();
    locked.timeline.tracks[0].locked = true;
    locked.seek(12);
    assert_eq!(locked.verb("dur+"), Some(Err(EditError::Transition)), "the only transition is on a locked track: as before");
}

// ---- NOSEL-VERBS-ALL NV2 (LEDGER SR1390): the refusals with nothing selected say what to select (named tail block) ----

/// Q3: a kind-3 and a track word with nothing selected and nothing under the playhead refuse `NothingUnder`, whose note names
/// what to select; Q4: `select-same-attrs` refuses `NoClip`, the Need sentence; a Need word's `NoClip` names what to select.
#[test]
fn nosel_verbs_all_nv2_refusals_say_what_to_select() {
    let mut st = fixture();
    let end = st.timeline.end();
    st.seek(end + 10);
    let tl0 = st.timeline.clone();
    for w in ["opacity-", "gain+", "mute", "track-lock"] {
        assert_eq!(st.verb(w), Some(Err(EditError::NothingUnder)), "{w}");
        assert_eq!(refusal_note(w, &EditError::NothingUnder), format!("{w}: no such clip; nothing under the playhead (select the clip it acts on)"));
    }
    assert_eq!((&st.timeline, st.undo_depth()), (&tl0, 0), "nothing committed");
    let mut st = fixture();
    assert_eq!(st.verb("select-same-attrs"), Some(Err(EditError::NoClip)));
    assert_eq!(refusal_note("select-same-attrs", &EditError::NoClip), "select-same-attrs: no such clip; select the clip it acts on");
    assert_eq!(refusal_note("lift", &EditError::NoClip), "lift: no such clip; select the clip it acts on");
    assert_eq!(refusal_note("clips-to V2", &EditError::NoClip), needs_selection_note("clips-to V2"));
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("select-same-attrs"), Some(Ok(())), "with a selection: as before");
}

// ---- NOSEL-VERBS-ALL NV3 (LEDGER SR1391): kind 3 and the track words with nothing selected, by name (named tail block) ----

/// Kind 3 (audio): `fade-in` with nothing selected runs the fade on THE audio clip under the playhead (A1 clip 1), one undo
/// step, nothing selected after, and the note's tail names the clip; the history entry names it too.
#[test]
fn nosel_verbs_all_nv3_attr_names_the_clip() {
    let mut st = fixture();
    let a1 = track(&st, "A1");
    assert_eq!(st.verb("fade-in"), Some(Ok(())));
    assert_eq!((st.timeline.tracks[a1].clips[0].fade_in, st.undo_depth(), st.selection), (5, 1, None));
    assert_eq!(acted_tail(&st), " on A1 clip 1");
    let mut st = fixture();
    assert_eq!(st.verb("attrs"), Some(Ok(())));
    assert_eq!(st.attrs_show_note().as_deref(), Some("attrs: gain 0.0 dB, fades 0/0, opacity 100%"), "the lent clip's values, nothing selected after");
    assert_eq!((st.selection, st.undo_depth()), (None, 0));
}

/// Kind 3 (video): a title word with nothing selected restyles THE title the picture shows at the playhead.
#[test]
fn nosel_verbs_all_nv3_title_under_the_playhead() {
    let mut st = fixture();
    assert_eq!(st.verb("title"), Some(Ok(())));
    st.deselect();
    let depth = st.undo_depth();
    let tl0 = st.timeline.clone();
    assert_eq!(st.verb("title-size+"), Some(Ok(())), "the title under the playhead");
    let Some(Acted::Clip { at, .. }) = st.acted().cloned() else { panic!("acted on a clip") };
    let title = &st.timeline.tracks[at.0].clips[at.1];
    assert!(st.timeline.source(title.src).is_some_and(|s| s.title.is_some()), "a title clip");
    assert_ne!(st.timeline, tl0);
    assert_eq!((st.undo_depth(), st.selection), (depth + 1, None));
}

/// Track words (the seat's Q2): `close-gaps` with nothing selected closes THE track of the clip under the playhead (V1:
/// B moves to 20; V2 and A1 untouched), one step; `fill-gaps` gives one answer on both roads: THE dispatch (`verb`, the
/// UnaOS face) and the walk the host face calls for its count note (`fill_gaps_with`), the same clip named.
#[test]
fn nosel_verbs_all_nv3_track_words() {
    let mut st = fixture();
    let (v1, v2, a1) = (track(&st, "V1"), track(&st, "V2"), track(&st, "A1"));
    let tl0 = st.timeline.clone();
    assert_eq!(st.verb("close-gaps"), Some(Ok(())));
    assert_eq!(st.timeline.tracks[v1].clips[1].at, 20);
    assert_eq!((&st.timeline.tracks[v2], &st.timeline.tracks[a1]), (&tl0.tracks[v2], &tl0.tracks[a1]));
    assert_eq!((acted_tail(&st), st.undo_depth(), st.selection), (" on V1 clip 1".to_string(), 1, None));
    let (mut by_verb, mut by_walk) = (fixture(), fixture());
    assert_eq!(by_verb.verb("fill-gaps"), Some(Ok(())));
    by_walk.arm_word("fill-gaps");
    assert_eq!(by_walk.fill_gaps_with(timeline_core::editor::Edge::Out, false), Ok((1, 0, 0)));
    assert_eq!(by_verb.timeline, by_walk.timeline, "one rule on both roads");
    assert_eq!((acted_tail(&by_verb), acted_tail(&by_walk)), (" on V1 clip 1".to_string(), " on V1 clip 1".to_string()));
}

// ---- NOSEL-VERBS-ALL NV4 (LEDGER SR1392): kind and ease on the transition at the nearest cut (named tail block) ----

/// `kind` / `ease` with nothing selected change THE transition at the edit nearest the playhead (SR1356's rule: on `butted()`
/// from 12 the V1 cut at 10 carries the dissolve), one undo step each, nothing selected after, the note naming the cut; with no
/// transition in reach they refuse as before.
#[test]
fn nosel_verbs_all_nv4_kind_and_ease() {
    let mut st = butted();
    st.timeline = st.timeline.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, 4).unwrap();
    st.seek(12);
    let x0 = st.timeline.tracks[0].transitions[0];
    assert_eq!(st.verb("kind"), Some(Ok(())));
    let x1 = st.timeline.tracks[0].transitions[0];
    assert_ne!(x1.kind, x0.kind, "the type steps");
    assert_eq!((st.selection, st.transition, st.undo_depth()), (None, None, 1), "nothing selected after, one step");
    assert_eq!(acted_tail(&st), " on V1 cut at 00:00:00:10");
    assert_eq!(st.verb("ease"), Some(Ok(())));
    assert_ne!(st.timeline.tracks[0].transitions[0].ease, x1.ease, "the ease steps");
    assert_eq!((st.selection, st.transition, st.undo_depth()), (None, None, 2));
    assert_eq!(acted_tail(&st), " on V1 cut at 00:00:00:10");
    let mut none = butted();
    none.seek(12);
    assert_eq!((none.verb("kind"), none.verb("ease")), (Some(Err(EditError::Transition)), Some(Err(EditError::Transition))), "no transition in reach: as before");
}
