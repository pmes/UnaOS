// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! STRIAHOSTROADS E (LEDGER SR1354): the edit words that were the host face's arms, now the core's: `speed` / bare
//! `rspeed` / `title` and the step words `nudge±10` / `roll±10` in THE dispatch (`EditorState::verb`), the one-token
//! spellings resolved before the word is named (`editor::SPELLINGS`), `in` / `out` and the title fields' entry words
//! performed by the word road (`face::edits`). Expectations transcribed from the host's own tests, named per KAT, on a
//! core-only face (NoFacts, NoVocab: the UnaOS face's shape, STRIA.ELF; the kernel Player until STRIAHOME lands).

use timeline_core::editor::{refusal_note, spelled, EditorState, SPELLINGS};
use timeline_core::face::notes::{needs_selection_note, TITLE_INK_EDIT_REFUSAL};
use timeline_core::face::{dispatch, word_road, Class, EntryState, Event, Faced, HelpState, HelpTable, Input, NoFacts, NoVocab, NoteState, Own, Road, State, Surfaces, WordState, Worded, KEYS, WORDS};
use timeline_core::view::Layout;
use timeline_core::{Clip, EditError, Kind, SourceId, Timebase, Timeline};

/// stria's `synth_fixture` cut list: V1 and A1 hold A[13,23)@0, B[0,10)@10, A[23,33)@25 at 25 fps.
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

struct Face {
    ed: EditorState,
    st: State,
    help: HelpState,
    table: HelpTable,
    entry: EntryState,
    notes: NoteState,
    words: WordState,
}

impl Face {
    fn new(tl: Timeline) -> Face {
        Face { ed: EditorState::new(tl), st: State::default(), help: HelpState::default(), table: HelpTable::host(KEYS), entry: EntryState::default(), notes: NoteState::default(), words: WordState::default() }
    }
    fn word(&mut self, w: &str) -> Worded {
        let layout = Layout::of(320, 160, &self.ed);
        word_road(w, Faced { ed: &mut self.ed, st: &mut self.st, help: &mut self.help, table: &self.table, entry: &mut self.entry, notes: &mut self.notes, layout, facts: &NoFacts, vocab: &NoVocab, words: &mut self.words })
    }
    fn marks(&self) -> (Option<i64>, Option<i64>) {
        self.ed.timeline.marks
    }
}

/// nle5drangesave_a_mark_is_one_undoable_commit (its `in` / `out` half): each mark one undo step named by its word, the
/// plan saves; `undo` takes them back in order.
#[test]
fn edits_in_out_are_one_commit_each() {
    let mut f = Face::new(synth());
    f.ed.seek(5);
    assert!(matches!(f.word("in"), Worded::Done(p) if p.save && p.repaint));
    assert_eq!((f.marks(), f.ed.undo_depth()), ((Some(5), None), 1));
    assert_eq!(f.ed.history(1)[0].1, Some("in"), "the undo step is named by the word");
    f.ed.seek(15);
    assert!(matches!(f.word("out"), Worded::Done(p) if p.save));
    assert_eq!((f.marks(), f.ed.undo_depth()), ((Some(5), Some(15)), 2));
    assert_eq!(f.ed.verb("undo"), Some(Ok(())));
    assert_eq!(f.marks(), (Some(5), None));
    // the same tick again clears (STRIAMARKKEYSTOGGLE SR9163); an in at or after the out refuses by name
    f.ed.seek(5);
    assert!(matches!(f.word("in"), Worded::Done(_)));
    assert_eq!(f.marks(), (None, None));
    f.ed.seek(15);
    assert!(matches!(f.word("out"), Worded::Done(_)));
    f.ed.seek(20);
    assert!(matches!(f.word("in"), Worded::Done(p) if !p.save), "refused: nothing saved");
    assert_eq!(f.notes.error.take().as_deref(), Some("in: tick 20 is not before the out mark 15"));
    f.ed.seek(3);
    assert!(f.ed.verb("mark in").is_some());
    f.ed.seek(2);
    assert!(matches!(f.word("out"), Worded::Done(_)));
    assert_eq!(f.notes.error.take().as_deref(), Some("out: tick 2 is not after the in mark 3"));
}

/// striadropframeface_marks_take_drop_frame_entry: `in <timecode>` at 30000/1001 takes drop-frame entry; a dropped number
/// refuses by the timecode's own message; a typed tick sets and never clears.
#[test]
fn edits_in_out_take_a_typed_timecode() {
    let mut tl = synth();
    tl.tb = Timebase { num: 1001, den: 30000 };
    let mut f = Face::new(tl);
    assert!(matches!(f.word("in 00:01:00;02"), Worded::Done(_)));
    assert_eq!((f.marks(), f.ed.undo_depth(), f.notes.error.take()), ((Some(1800), None), 1, None));
    assert!(matches!(f.word("in 00:01:00;00"), Worded::Done(_)));
    let e = f.notes.error.take().unwrap_or_default();
    assert!(e.starts_with("in: 00:01:00;00 is a dropped drop-frame number"), "{e}");
    assert_eq!((f.marks(), f.ed.undo_depth()), ((Some(1800), None), 1));
    assert!(matches!(f.word("in 00:01:00:02"), Worded::Done(_)));
    assert_eq!((f.marks(), f.ed.undo_depth(), f.notes.error.take()), ((Some(1800), None), 1, None), "a typed tick sets, never clears");
    assert!(matches!(f.word("out 2000"), Worded::Done(_)));
    assert_eq!((f.marks(), f.ed.undo_depth()), ((Some(1800), Some(2000)), 2));
}

/// striatitleinkfield_refusals: no selection and a media clip both refuse by name; nothing opens, nothing commits.
#[test]
fn edits_title_fields_refuse_without_a_title() {
    let mut f = Face::new(synth());
    for sel in [false, true] {
        if sel {
            f.ed.select(0, 0).unwrap();
        }
        assert!(matches!(f.word("title-ink-edit"), Worded::Done(p) if !p.save));
        assert_eq!(f.notes.error.take().as_deref(), Some(TITLE_INK_EDIT_REFUSAL));
        assert_eq!((f.entry.text.as_deref(), f.ed.undo_depth()), (None, 0));
    }
}

/// THE SPELLINGS: each is its form for the dispatch, the undo step's name and the refusal (striaclipswapsyncbutton_face_
/// button_words: `swap-next-sync` named `swap-next sync`, `swap-prev-sync` refused naming `swap-prev sync`).
#[test]
fn edits_spellings_are_their_forms() {
    // the host face's three rewrites at 672feab4d, transcribed: swap_sync_button_alias, duration_ripple_alias, and the
    // close-sync / close-all first lines of gaps_three_note_verb / gaps_more_note_verb
    let host = [("swap-prev-sync", "swap-prev sync"), ("swap-next-sync", "swap-next sync"), ("duration-ripple", "duration- ripple"), ("duration+ripple", "duration+ ripple"), ("close-sync", "close-gaps sync"), ("close-all", "close-gaps all")];
    assert_eq!(SPELLINGS.len(), host.len(), "one row per host rewrite");
    for (w, form) in host {
        assert_eq!(spelled(w), form, "{w}");
        assert_eq!(spelled(&format!(" {w} ")), form, "{w}: trimmed");
        assert_eq!(WORDS.iter().find(|r| r.0 == w).map(|r| r.1), Some(Class::Editor), "{w}");
    }
    assert_eq!(spelled("split"), "split");
    let mut st = EditorState::new(synth());
    st.select(0, 1).unwrap();
    assert_eq!(st.verb("swap-next-sync"), Some(Ok(())));
    let b = SourceId(1);
    let want = vec![Clip::new(SourceId(0), 13, 23, 0), Clip::new(SourceId(0), 23, 33, 10), Clip::new(b, 0, 10, 25)];
    assert_eq!((&st.timeline.tracks[0].clips, &st.timeline.tracks[1].clips), (&want, &want));
    assert!(st.history(1)[0].1.is_some_and(|w| w.starts_with("swap-next sync")), "named by the form");
    let mut st = EditorState::new(synth());
    assert_eq!(st.verb("swap-prev-sync"), Some(Err(EditError::NoClip)));
    // the duration and close-gaps spellings answer as their forms do
    let mut a = EditorState::new(synth());
    let mut b = a.clone();
    a.select(0, 1).unwrap();
    b.select(0, 1).unwrap();
    assert_eq!(a.verb("duration+ripple"), b.verb("duration+ ripple"));
    assert_eq!(a.timeline, b.timeline);
    assert_eq!(a.history(1)[0].1, Some("duration+ ripple"), "named by the form (no history pin existed for the button word)");
}

/// The step words in THE dispatch (striarollkeys_chords_roll_ten_frames, strianudge_shift_arrows_step_ten_through_one_commit):
/// `roll+10` is `roll 10` and its refusal is `roll 10`'s error; `nudge+10` moves the selection 10 on as ONE commit named
/// `nudge +10`; with NOTHING selected a step word is kind 2 and says what it needs (the seat's Q2: the one changed text).
#[test]
fn edits_step_words_in_the_dispatch() {
    let mut tl = synth();
    tl.tracks[0].clips.truncate(2);
    tl.tracks[0].clips[1] = Clip::new(SourceId(1), 0, 20, 10);
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("roll+10"), Some(Ok(())));
    assert_eq!(st.timeline, tl.roll(0, 0, 10).unwrap());
    let plain = synth();
    let mut st = EditorState::new(plain.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("roll+10"), Some(Err(plain.roll(0, 0, 10).unwrap_err())));
    let mut st = EditorState::new(synth());
    st.select(0, 2).unwrap();
    assert_eq!(st.verb("nudge+10"), Some(Ok(())));
    assert_eq!((st.timeline.tracks[0].clips[2].at, st.undo_depth()), (35, 1));
    assert_eq!(st.history(1)[0].1, Some("nudge +10"));
    let mut st = EditorState::new(synth());
    assert_eq!(st.verb("nudge+10"), Some(Err(EditError::NoClip)));
    assert_eq!(refusal_note("nudge+10", &EditError::NoClip), needs_selection_note("nudge+10"));
    assert_eq!(refusal_note("roll-10", &EditError::NoClip), needs_selection_note("roll-10"));
}

/// striaclipspeed / striatitleclip through THE dispatch: `speed 2` halves the clip's length, bare `speed` cycles, bare
/// `rspeed` cycles with a ripple, `title Hi` lays a 5 s card at the playhead.
#[test]
fn edits_speed_and_title_in_the_dispatch() {
    let mut st = EditorState::new(synth());
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("speed 2"), Some(Ok(())));
    assert_eq!(st.selected().map(|c| c.rate_q16), Some(0x2_0000));
    assert_eq!(st.verb("speed"), Some(Ok(())));
    assert_eq!(st.selected().map(|c| c.rate_q16), Some(0x4_0000));
    assert_eq!(st.verb("rspeed"), Some(Ok(())));
    assert_eq!(st.selected().map(|c| c.rate_q16), Some(0x1_0000));
    let mut st = EditorState::new(synth());
    let n = st.timeline.sources.len();
    st.seek(40);
    assert_eq!(st.verb("title Hi"), Some(Ok(())));
    assert_eq!(st.timeline.sources.len(), n + 1, "a title reel");
    assert!(st.timeline.sources.last().and_then(|s| s.title.as_deref()).is_some_and(|t| t.contains("Hi")));
    let mut st = EditorState::new(synth());
    st.seek(5);
    assert_eq!(st.verb("speed"), Some(Ok(())), "nothing selected: kind 3 (NOSEL-VERBS, SR1356): the clip the picture shows at the playhead");
    assert_eq!((st.timeline.tracks[0].clips[0].rate_q16, st.selection), (0x2_0000, None));
}

/// One edit word through THE input order on a core-only face: a typed `in` reaches the band; the word table classes them.
#[test]
fn edits_through_dispatch_on_a_core_only_face() {
    let mut f = Face::new(synth());
    f.ed.seek(7);
    let ev = Event { input: Some(Input::Word("in")), from: Surfaces::default() };
    let mut got = None;
    assert!(dispatch(&ev, |road| match road {
        Road::Band => {
            got = Some(f.word("in"));
            Some(true)
        }
        _ => None,
    }));
    assert!(matches!(got, Some(Worded::Done(p)) if p.save));
    assert_eq!(f.marks(), (Some(7), None));
    for (w, c) in [("in", Class::Core(Own::Marks)), ("out", Class::Core(Own::Marks)), ("retitle-edit", Class::Core(Own::EntryEdit)), ("nudge-10", Class::Editor), ("close-all", Class::Editor)] {
        assert_eq!(WORDS.iter().find(|r| r.0 == w).map(|r| r.1), Some(c), "{w}");
    }
}
