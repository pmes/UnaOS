// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! STRIAWORDROAD C (LEDGER SR1347): the selection set's clips are ONE core fn, `EditorState::set_clips`, both faces read.
//! Held against a transcription of the host face's former `Face::set_clips` (stria nle_face.rs at 6c5b1b124) on a table of
//! selections; and the two key rows this commit makes Both (the opener Ctrl+Return 0x8E, Escape 0x1B) through the ONE input
//! walk on the ring side and the host side.

use timeline_core::editor::EditorState;
use timeline_core::face::{dispatch, route, word, Event, Input, KeyIn, Keymap, Road, Route, Surfaces, KEYS};
use timeline_core::{Clip, Kind, Timeline};

/// The host face's `set_clips` at 6c5b1b124, transcribed (`self.state.set` -> each `(t, i)`'s clip, in set order).
fn host_set_clips(st: &EditorState) -> Vec<Clip> {
    st.set.iter().filter_map(|&(t, i)| st.timeline.tracks.get(t).and_then(|tr| tr.clips.get(i)).copied()).collect()
}

/// V1: A 0..10, B 10..20, A 25..35; A1: A 0..10 (linked to V1's first), B 10..20; A2 (locked): A 40..50.
fn fixture() -> EditorState {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 60);
    let b = tl.add_source("B", 60);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    tl.add_track(Kind::Audio);
    tl.tracks[0].clips = vec![Clip { group: 7, ..Clip::new(a, 0, 10, 0) }, Clip::new(b, 0, 10, 10), Clip::new(a, 10, 20, 25)];
    tl.tracks[1].clips = vec![Clip { group: 7, ..Clip::new(a, 0, 10, 0) }, Clip::new(b, 0, 10, 10)];
    tl.tracks[2].clips = vec![Clip::new(a, 40, 50, 40)];
    tl.tracks[2].locked = true;
    EditorState::new(tl)
}

/// The table: nothing, a single clip, a set of two on one track, a linked pair (the click's rule brings the mate), a set
/// across tracks, a set holding a locked track's clip (listed, as the host listed it), a stale index (skipped).
#[test]
fn setclips_is_the_host_list() {
    let cases: Vec<(&str, Vec<(usize, usize)>)> = vec![
        ("nothing", vec![]),
        ("single", vec![(0, 1)]),
        ("set on one track", vec![(0, 1), (0, 2)]),
        ("across tracks", vec![(0, 2), (1, 1)]),
        ("with a locked track", vec![(0, 1), (2, 0)]),
        ("a stale index", vec![(0, 1), (0, 9), (5, 0)]),
    ];
    for (name, set) in cases {
        let mut st = fixture();
        st.selection = set.first().copied();
        st.set = set.clone();
        assert_eq!(st.set_clips(), host_set_clips(&st), "{name}");
        assert_eq!(st.set_clips().len(), set.iter().filter(|&&(t, i)| t < 3 && i < st.timeline.tracks[t].clips.len()).count(), "{name}");
    }
    let mut linked = fixture();
    linked.select(0, 0).unwrap();
    assert_eq!(linked.set.len(), 2, "the click's rule: the linked mate joins the set");
    assert_eq!(linked.set_clips(), host_set_clips(&linked), "linked pair");
    assert!(linked.set_clips().iter().all(|c| c.group == 7));
}

/// The Escape and the opener rows are Both: the ring bytes 0x1B and 0x8E fire `cancel` and `enter` through the ring door,
/// the host spellings the same words; through `face::dispatch` the key reaches the band, whose `route` opens the entry line
/// (`enter`) and, with the help shown, dismisses it (`cancel`), else cancels.
#[test]
fn rows_opener_and_escape_on_both_sides() {
    let ring = |b: u8| word(&Input::Key(KeyIn::Ring(b)), &Keymap::default(), KEYS);
    let host = |n: &'static str| word(&Input::Key(KeyIn::Host { name: n, text: false }), &Keymap::default(), KEYS);
    assert_eq!(ring(0x8E), Some("enter"));
    assert_eq!(host("Ctrl+Return"), Some("enter"));
    assert_eq!(ring(0x1B), Some("cancel"));
    assert_eq!(host("Escape"), Some("cancel"));
    assert_eq!(ring(0x07), None, "Ctrl+g (enter goto) stays host-only: the goto word is a host road");
    for input in [Input::Key(KeyIn::Ring(0x8E)), Input::Key(KeyIn::Host { name: "Ctrl+Return", text: false }), Input::Key(KeyIn::Ring(0x1B)), Input::Key(KeyIn::Host { name: "Escape", text: false })] {
        for shown in [false, true] {
            let ev = Event { input: Some(input), from: Surfaces::default() };
            let mut got = None;
            let taken = dispatch(&ev, |road| match road {
                Road::Band => {
                    got = word(&input, &Keymap::default(), KEYS).and_then(|w| route(w, shown));
                    Some(got.is_some())
                }
                _ => None,
            });
            assert!(taken, "{input:?} shown={shown}");
            let want = match (shown, word(&input, &Keymap::default(), KEYS)) {
                (true, _) => Route::Dismiss,
                (false, Some("enter")) => Route::Entry(String::new()),
                (false, _) => Route::Cancel,
            };
            assert_eq!(got, Some(want), "{input:?} shown={shown}");
        }
    }
}
