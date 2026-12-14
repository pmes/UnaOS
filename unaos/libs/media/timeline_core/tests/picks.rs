// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! STRIAHOSTROADS P (LEDGER SR1355): the pick / select / find / goto words and the face's view words (`tc`,
//! `grade-slider`, `rows-up` / `rows-down`) performed by the core's word road (`face::picks`), on a core-only face (NoFacts,
//! NoVocab: the UnaOS face's shape, STRIA.ELF; the kernel Player until STRIAHOME lands). Expectations transcribed from the
//! host's own tests, named per KAT. After this commit no word is the host face's own: `face::Class` has no HostRoad.

use timeline_core::editor::EditorState;
use timeline_core::face::picks::{lay, GRADE_SLIDER_USAGE};
use timeline_core::face::{cancel_live, class_of, dispatch, not_here_note, word_road, Class, EntryState, Event, Faced, HelpState, HelpTable, Input, NoFacts, NoVocab, NoteState, Plat, Road, State, Surfaces, WordState, Worded, KEYS, WORDS};
use timeline_core::view::{Layout, Role, TcUnit};
use timeline_core::{Clip, Kind, Timeline};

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
    /// The face's layout: the host face's rule at its 320 x 160 canvas (`face::picks::lay`).
    fn layout(&self) -> Layout {
        lay(Role::Whole, 320, 160, &self.ed, &self.st)
    }
    fn word(&mut self, w: &str) -> Worded {
        let layout = self.layout();
        word_road(w, Faced { ed: &mut self.ed, st: &mut self.st, help: &mut self.help, table: &self.table, entry: &mut self.entry, notes: &mut self.notes, layout, facts: &NoFacts, vocab: &NoVocab, words: &mut self.words })
    }
    fn say(&mut self, w: &str) -> (Option<String>, Option<String>) {
        assert!(matches!(self.word(w), Worded::Done(p) if !p.save), "{w}: performed by the core, no save");
        (self.notes.error.take(), self.notes.note.take())
    }
}

/// striaclippick_selects_and_notes: `clip-pick 2` selects V1's second clip, clears the selected transition and names it as
/// `clip-info` does; the primary selection's track is the list's track.
#[test]
fn picks_clip_pick_as_the_host() {
    let mut f = Face::new(synth());
    f.ed.seek(5);
    f.ed.transition = Some((0, 0));
    let tl = f.ed.timeline.clone();
    assert_eq!(f.say("clip-pick 2"), (None, Some("clip-pick: B on V1 at 00:00:00:10, 00:00:00:10, source 00:00:00:00 .. 00:00:00:10".to_string())));
    assert_eq!((f.ed.selection, f.ed.transition, &f.ed.timeline, f.ed.playhead), (Some((0, 1)), None, &tl, 5));
    f.ed.select(1, 0).unwrap();
    let (e, n) = f.say("clip-pick 2");
    assert!(e.is_none() && n.as_deref().is_some_and(|n| n.starts_with("clip-pick: B on A1 at 00:00:00:10")), "{n:?}");
    assert_eq!(f.ed.selection, Some((1, 1)));
}

/// striagotomore_goto_relative: `goto +<tc>` / `goto -<n>` from the playhead (the plan seeks), a drop-frame entry refused
/// with the playhead kept, a far negative clamped.
#[test]
fn picks_goto_as_the_host() {
    let mut f = Face::new(synth());
    f.ed.seek(12);
    assert!(matches!(f.word("goto +00:00:00:20"), Worded::Done(p) if p.seek == Some(32)));
    assert_eq!((f.ed.playhead, f.notes.error.take()), (32, None));
    f.word("goto -5");
    assert_eq!(f.ed.playhead, 27);
    f.word("goto +00:00:01;00");
    let e = f.notes.error.take().unwrap_or_default();
    assert!(e.starts_with("goto: 00:00:01;00: `;` is drop-frame timecode"), "{e}");
    assert_eq!(f.ed.playhead, 27);
    f.word("goto -99999");
    assert_eq!((f.ed.playhead, f.ed.undo_depth()), (0, 0));
}

/// striagradeslider_word_cycles_and_refuses: bright -> contrast -> sat -> off -> bright, set by name, usage refusals.
#[test]
fn picks_grade_slider_as_the_host() {
    let mut f = Face::new(synth());
    for want in ["bright", "contrast", "sat", "off", "bright"] {
        assert_eq!(f.say("grade-slider"), (None, Some(format!("grade-slider: {want}"))));
    }
    assert_eq!(f.say("grade-slider sat"), (None, Some("grade-slider: sat".to_string())));
    for bad in ["grade-slider hue", "grade-slider bright sat"] {
        f.notes.note = Some("N0".into());
        assert_eq!(f.say(bad), (Some(GRADE_SLIDER_USAGE.to_string()), None), "{bad}: the note cleared, the usage refused");
    }
    assert_eq!(f.word("grade-sliders"), Worded::NotAWord, "only the word itself");
    assert_eq!(f.ed.undo_depth(), 0);
}

/// striafindnext_face_steps_and_escape: find-next with no text refuses; `find-clip b` selects the first B and keeps the
/// text; find-next / find-prev step; Escape (`cancel_live` with the face's find text) clears it.
#[test]
fn picks_find_as_the_host() {
    let mut f = Face::new(synth());
    assert_eq!(f.say("find-next").0.as_deref(), Some("find-next: find-clip <text> first"));
    f.say("find-clip b");
    assert_eq!((f.ed.selection, f.ed.playhead, f.words.find.as_deref()), (Some((0, 1)), 10, Some("b")));
    assert_eq!(f.say("find-next"), (None, Some("find-clip: 2 of 2 clips of b".to_string())));
    assert_eq!((f.ed.selection, f.ed.playhead), (Some((1, 1)), 10));
    assert_eq!(f.say("find-prev").1.as_deref(), Some("find-clip: 1 of 2 clips of b"));
    let l = f.layout();
    let c = cancel_live(&mut f.st, &mut f.ed, &l, Some(&mut f.words.find));
    assert!(c.ended && !c.chain, "Escape ends the find text (and asks the face's jobs, as the host's order does)");
    assert_eq!(f.ed.selection, Some((0, 1)), "the selection as it was");
    assert_eq!(f.say("find-prev").0.as_deref(), Some("find-prev: find-clip <text> first"));
}

/// STRIATCSET (SR908) / STRIATIMECODEDISPLAY (SR872): the readout unit lives in `State.tc`: bare `tc` steps off -> timecode
/// -> frames -> seconds -> off, `tc <unit>` sets, an unknown unit refuses; no line on success.
#[test]
fn picks_tc_steps_the_readout() {
    let mut f = Face::new(synth());
    for want in [Some(TcUnit::Timecode), Some(TcUnit::Frames), Some(TcUnit::Seconds), None] {
        assert_eq!(f.say("tc"), (None, None));
        assert_eq!(f.st.tc, want);
    }
    assert_eq!(f.say("tc frames"), (None, None));
    assert_eq!(f.st.tc, Some(TcUnit::Frames));
    assert!(f.say("tc parsecs").0.is_some_and(|e| e.starts_with("tc: unknown unit parsecs (")));
    assert_eq!(State::default().tc, None, "the readout starts off");
}

/// STRIATRACKHEIGHTSCROLL (SR9356) / STRIAROWSKEYS (SR9399): rows-up at the top and rows-down with every row in view refuse
/// by name; with more rows than fit they step the first shown row.
#[test]
fn picks_rows_scroll() {
    let mut f = Face::new(synth());
    assert_eq!(f.say("rows-up").0.as_deref(), Some("rows-up: the first track row is at the top"));
    assert_eq!(f.say("rows-down").0.as_deref(), Some("rows-down: the last track row is in view"));
    for _ in 0..6 {
        f.ed.timeline.add_track(Kind::Video);
    }
    assert!(f.layout().row0_max() > 0, "more rows than the 160 px band holds");
    assert_eq!(f.say("rows-down"), (None, None));
    assert_eq!(f.st.row0, 1);
    assert_eq!(f.say("rows-up"), (None, None));
    assert_eq!(f.st.row0, 0);
}

/// No word is the host face's own any more: every row is Editor, Core or Platform; the platform rows' note is the one a
/// face lacking the piece shows; `info` and `reel-length` are the two this arc classed Platform.
#[test]
fn picks_no_host_road() {
    assert!(WORDS.iter().all(|r| matches!(r.1, Class::Editor | Class::Core(_) | Class::Platform(_))));
    assert_eq!(class_of("reel-length A").map(|r| r.1), Some(Class::Platform(Plat::Open)));
    assert_eq!(class_of("info").map(|r| r.1), Some(Class::Platform(Plat::InfoLine)));
    assert_eq!(not_here_note("reel-length"), "reel-length: not on this face yet");
    let mut f = Face::new(synth());
    f.ed.select(0, 0).unwrap();
    let ev = Event { input: Some(Input::Word("select-view")), from: Surfaces::default() };
    let mut got = None;
    assert!(dispatch(&ev, |road| match road {
        Road::Band => {
            got = Some(f.word("select-view"));
            Some(true)
        }
        _ => None,
    }));
    assert!(matches!(got, Some(Worded::Done(_))));
    assert!(f.notes.note.as_deref().is_some_and(|n| n.starts_with("select-view: ")), "{:?}", f.notes.note);
}
