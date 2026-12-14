// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! STRIAHOSTROADS N (LEDGER SR1353): the list and info words, performed by the core's word road (`face::says`), on a
//! core-only face (NoFacts, NoVocab: the UnaOS face's shape, STRIA.ELF; the kernel Player until STRIAHOME lands). The
//! expectations are transcribed from the host's own tests (stria tests/nle.rs), named per KAT; the host suite still types
//! every one of these words into the real `Face::verb` (now through this road), unchanged.

use timeline_core::editor::EditorState;
use timeline_core::face::{dispatch, word_road, Class, EntryState, Event, Faced, HelpState, HelpTable, Input, NoFacts, NoVocab, NoteState, Own, Road, State, Surfaces, WordState, Worded, KEYS, VERBS, WORDS};
use timeline_core::view::Layout;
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
    fn word(&mut self, w: &str) -> Worded {
        let layout = Layout::of(320, 160, &self.ed);
        word_road(w, Faced { ed: &mut self.ed, st: &mut self.st, help: &mut self.help, table: &self.table, entry: &mut self.entry, notes: &mut self.notes, layout, facts: &NoFacts, vocab: &NoVocab, words: &mut self.words })
    }
    /// (error, note) after `w`, both taken.
    fn say(&mut self, w: &str) -> (Option<String>, Option<String>) {
        assert!(matches!(self.word(w), Worded::Done(_)), "{w}: performed by the core");
        (self.notes.error.take(), self.notes.note.take())
    }
}

fn note(s: &str) -> (Option<String>, Option<String>) {
    (None, Some(s.to_string()))
}

fn error(s: &str) -> (Option<String>, Option<String>) {
    (Some(s.to_string()), None)
}

/// striakeyfor_names_the_keys_of_a_word, striakeyof_names_the_action_of_a_key, striawords_lists_the_matching_words (the
/// seat's order: the words that tell a person what exists).
#[test]
fn says_key_for_key_of_words_as_the_host() {
    let mut f = Face::new(synth());
    assert_eq!(f.say("key-for"), error("key-for: name a word (key-for <word>)"));
    for (w, want) in [
        ("key-for marker-clips", "key-for marker-clips: Ctrl+Alt+Shift+I"),
        ("key-for zoom+", "key-for zoom+: +, ="),
        ("key-for play", "key-for play: Space"),
        ("key-for delete", "key-for delete: Delete, KP_Delete, BackSpace, x"),
        ("key-for shuttle-", "key-for shuttle-: j"),
        ("key-for export", "key-for export: no key"),
        ("key-for marker   colour", "key-for marker colour: no key"),
    ] {
        assert_eq!(f.say(w), note(want), "{w}");
    }
    assert_eq!(f.say("key-for explode"), error("key-for: 'explode' is not a word"));
    assert_eq!(f.say("key-of"), error("key-of: name a key (key-of <key name>)"));
    for (w, want) in [
        ("key-of Ctrl+Alt+Shift+I", "key-of Ctrl+Alt+Shift+I: marker-clips (drop a marker at every clip start)"),
        ("key-of Space", "key-of Space: play (play / pause)"),
        ("key-of ?", "key-of ?: help (show / hide this help)"),
        ("key-of j", "key-of j: shuttle- (play backward (again: faster))"),
        ("key-of k", "key-of k: stop"),
        ("key-of Z", "key-of Z: redo"),
        ("key-of F5", "key-of F5: no action"),
        ("key-of ctrl+z", "key-of ctrl+z: no action"),
    ] {
        assert_eq!(f.say(w), note(want), "{w}");
    }
    let actions = timeline_core::face::says::key_actions().len();
    assert_eq!(f.say("words"), note(&format!("words: {} words, {actions} key actions, try words <text>", VERBS.len())));
    for (w, want) in [
        ("words ZOOM", "words ZOOM: zoom- (-), zoom+ (+), zoom-fit (\\), zoom-sel (|), zoom0 (0)"),
        ("words key", "words key: pan-key (^), pan-unkey (&), pip key (p), pip unkey (P), opacity-key (Alt+k), opacity-unkey (Alt+Shift+K), key-for, key-of"),
        ("words marker   colour", "words marker colour: marker colour"),
    ] {
        assert_eq!(f.say(w), note(want), "{w}");
    }
    let (_, n) = f.say("words mark");
    assert!(n.as_deref().is_some_and(|n| n.starts_with("words mark: mark in|out|clear (m), unmark (M), marker- (;), marker+ (')")), "{n:?}");
    assert_eq!(f.say("words qqqq"), error("words: nothing matches 'qqqq'"));
}

/// The UnaOS face's own key table: the ring's labels (HelpTable::ring), the same words.
#[test]
fn says_key_words_read_the_ring_table() {
    let mut f = Face::new(synth());
    f.table = HelpTable::ring(&|_| true);
    assert_eq!(f.say("key-for play"), note("key-for play: Space"));
    assert_eq!(f.say("key-of Space"), note("key-of Space: play (play / pause)"));
    assert_eq!(f.say("key-for marker-clips"), note("key-for marker-clips: no key"), "a chord the ring sends no byte for");
}

/// striasourceused_face_note, striasourceunused_face_note, striasourceusednext_face_note (its first four steps),
/// striacliplist_face_note (its first two).
#[test]
fn says_reel_and_list_words_as_the_host() {
    let mut f = Face::new(synth());
    f.ed.select(0, 0).unwrap();
    assert_eq!(f.say("used"), note("used: 2 clips of A overlap 13..23"));
    assert_eq!((f.ed.selection, f.ed.set.clone()), (Some((0, 0)), vec![(0, 0), (1, 0)]));
    assert_eq!(f.say("used all"), note("used all: 4 clips of A"));
    assert_eq!(f.say("used twice"), error("used: usage: used [all]"));
    f.ed.deselect();
    assert_eq!(f.say("used"), error("used: no clip selected"));

    let mut f = Face::new(synth());
    assert_eq!(f.say("unused"), note("unused: every reel is used"));
    assert_eq!(f.say("unused now"), error("unused: usage: unused"));
    let mut tl = synth();
    for r in ["C", "D", "E", "F", "G"] {
        tl.add_source(r, 50);
    }
    let mut f = Face::new(tl);
    assert_eq!(f.say("unused"), note("unused: 5 reels: C, D, E, F, .."));

    let mut f = Face::new(synth());
    f.ed.select(0, 0).unwrap();
    f.ed.select_add(1, 0).unwrap();
    f.ed.select_add(0, 0).unwrap();
    assert_eq!(f.say("used-next"), note("used-next: A at 0"));
    assert_eq!((f.ed.selection, f.ed.playhead), (Some((1, 0)), 0));
    assert!(matches!(f.word("used-next"), Worded::Done(p) if p.seek == Some(25) && !p.save), "a step that moves the playhead seeks");
    assert_eq!(f.notes.note.take().as_deref(), Some("used-next: A at 25"));

    let mut f = Face::new(synth());
    assert_eq!(f.say("clip-list"), note("clip-list: V1: [A 00:00:00:00], B 00:00:00:10, A 00:00:01:00"));
    f.ed.seek(22);
    assert_eq!(f.say("clip-list"), note("clip-list: V1: A 00:00:00:00, B 00:00:00:10, A 00:00:01:00"));
}

/// THE WRITE ORDER, per word (the reference the host's arms wrote at 672feab4d): `I` clears the error then stands the note
/// (the host's `info_say` / `error = None; set`), `N` stands the note and leaves the error, `E` stands a refusal and leaves the
/// note. Each word is run on the synth cut list with V1 clip 1 selected, a note and an error already standing.
const WRITE_ORDER: [(&str, char); 32] = [
    ("words", 'N'), ("key-for play", 'N'), ("key-of Space", 'N'), ("stats", 'I'), ("clip-info", 'I'), ("track-info", 'I'),
    ("sources-info", 'I'), ("doc-info", 'I'), ("view-info", 'N'), ("playhead-info", 'I'), ("undo-info", 'I'), ("marks-info", 'I'),
    ("transition-info", 'I'), ("marker-info", 'N'), ("used", 'I'), ("unused", 'I'), ("transitions", 'I'), ("markers", 'N'),
    ("gaps", 'I'), ("selection", 'I'), ("marker-list", 'N'), ("transition-list", 'I'), ("track-list", 'I'), ("selection-list", 'I'),
    ("source-list", 'I'), ("clip-list", 'I'), ("clipboard-info", 'I'), ("used-prev", 'E'), ("used-next", 'I'), ("gap-longest", 'I'),
    ("gap-shortest", 'I'), ("gaps longest", 'I'),
];

#[test]
fn says_write_order_per_word() {
    for (w, want) in WRITE_ORDER {
        let mut f = Face::new(synth());
        f.ed.select(0, 0).unwrap();
        f.notes.error = Some("E0".into());
        f.notes.note = Some("N0".into());
        assert!(matches!(f.word(w), Worded::Done(_)), "{w}");
        let got = match (f.notes.error.as_deref(), f.notes.note.as_deref()) {
            (None, Some(n)) if n != "N0" => 'I',
            (Some("E0"), Some(n)) if n != "N0" => 'N',
            (Some(e), Some("N0")) if e != "E0" => 'E',
            other => panic!("{w}: {other:?}"),
        };
        assert_eq!(got, want, "{w}: {:?} / {:?}", f.notes.error, f.notes.note);
    }
    // every row `face::says` performs has a write-order row (the Note rows and its four Pick steps; the other Pick rows are
    // `face::picks`', SR1355)
    for (w, c) in WORDS {
        if matches!(c, Class::Core(Own::Note)) || matches!(*w, "used-prev" | "used-next" | "gap-longest" | "gap-shortest") {
            assert!(WRITE_ORDER.iter().any(|(x, _)| x.split_ascii_whitespace().next() == Some(*w)), "{w}: a write-order row");
        }
    }
}

/// Through THE input order on a core-only face with no facts: a typed `used` reaches the band and the core performs it.
#[test]
fn says_through_dispatch_on_a_core_only_face() {
    let mut f = Face::new(synth());
    f.ed.select(0, 0).unwrap();
    let ev = Event { input: Some(Input::Word("used")), from: Surfaces::default() };
    let mut got = None;
    assert!(dispatch(&ev, |road| match road {
        Road::Band => {
            got = Some(f.word("used"));
            Some(true)
        }
        _ => None,
    }));
    assert!(matches!(got, Some(Worded::Done(_))));
    assert_eq!(f.notes.note.as_deref(), Some("used: 2 clips of A overlap 13..23"));
    assert_eq!(f.say("doc-info"), note("doc-info: untitled, never saved, 6 clips on 2 tracks, ends at 00:00:01:10"), "NoFacts: the never-saved wording");
    assert!(matches!(f.word("info"), Worded::Platform(timeline_core::face::Plat::InfoLine)), "info: the face's standing line");
}
