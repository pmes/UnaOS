// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! STRIACANCELDECLINES (LEDGER SR1352): Escape / `cancel` with NOTHING to cancel is not taken, decided in the core.
//! The rule (the bench's, agreed by Peter 2026-12-14): help up -> dismissed; the entry line open -> closed; a drag in flight
//! (or a bin carry, a held header, the stored find text) -> ended; NONE of those -> the editor DECLINES the key, so the
//! earlier taker in the platform's key chain still gets it. A declined key is `face::dispatch` answering false (no `Route`
//! or `Effect` variant: the band's offer answers `Some(false)`). A face's platform jobs (the host's export, loudness, proxy,
//! normalize) are the face's: the host side of "a job running, nothing core-live" is pinned by stria tests/nle.rs
//! `nlefaceexport_busy_then_esc_cancels_with_the_partial_files_named` (Escape taken, the job stopped; then declined).

use timeline_core::editor::EditorState;
use timeline_core::face::{cancel_live, dispatch, entry_input, route, word, Cancelled, Entered, EntryState, Event, HelpState, Input, KeyIn, Keymap, NoVocab, NoteState, Road, Route, State, Surfaces, KEYS};
use timeline_core::view::{Drag, DragKind, Layout};
use timeline_core::{Clip, Kind, Timeline};

/// Two tracks of the host's synth cut list, the playhead inside the first clip.
fn fixture() -> EditorState {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    let b = tl.add_source("B", 50);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    tl.tracks[0].clips = vec![Clip::new(a, 13, 23, 0), Clip::new(b, 0, 10, 10), Clip::new(a, 23, 33, 25)];
    tl.tracks[1].clips = vec![Clip::new(a, 13, 23, 0), Clip::new(b, 0, 10, 10)];
    let mut st = EditorState::new(tl);
    st.seek(5);
    st
}

/// The first press in the band that begins a drag (as face::words' KAT finds it).
fn live_drag(ed: &EditorState) -> Drag {
    let l = Layout::of(320, 160, ed);
    (0..160).find_map(|y| Drag::begin(&mut ed.clone(), l, 20.0, y as f64)).expect("the fixture's press begins a drag")
}

/// A core-only face (the kernel Player's shape: no find text, no platform jobs).
struct Face {
    ed: EditorState,
    st: State,
    help: HelpState,
    entry: EntryState,
    notes: NoteState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Live {
    Help,
    Entry,
    Drag,
    Nothing,
}

impl Face {
    fn new(live: Live) -> Face {
        let ed = fixture();
        let mut f = Face { st: State::default(), help: HelpState::default(), entry: EntryState::default(), notes: NoteState::default(), ed };
        match live {
            Live::Help => f.help.toggle(),
            Live::Entry => {
                f.entry.open("enter");
            }
            Live::Drag => f.st.drag = Some(live_drag(&f.ed)),
            Live::Nothing => {}
        }
        f
    }
    /// One key through THE input order: the entry line first, then the key road (help dismiss, the cancel road).
    fn key(&mut self, input: Input<'static>) -> bool {
        let ev = Event { input: Some(input), from: Surfaces::default() };
        let tl = self.ed.timeline.clone();
        let (ed, st, help, entry) = (&mut self.ed, &mut self.st, &mut self.help, &mut self.entry);
        dispatch(&ev, |road| match road {
            Road::Band => {
                if entry.text.is_some() {
                    return entry_input(&ev, entry, &NoVocab, &tl).map(|e| e == Entered::Cancelled || !matches!(e, Entered::Taken(false)));
                }
                let w = word(&input, &Keymap::default(), KEYS)?;
                Some(match route(w, help.shown)? {
                    Route::Dismiss => {
                        help.hide();
                        true
                    }
                    Route::Cancel => {
                        let l = Layout::of(320, 160, ed);
                        cancel_live(st, ed, &l, None).ended // nothing ended: false, the key DECLINED
                    }
                    _ => true,
                })
            }
            _ => None,
        })
    }
}

/// Escape on the ring (0x1B) and on the host ("Escape") in the four states: help up -> dismissed (taken), entry open ->
/// closed (taken), a drag live -> cancelled (taken), nothing -> DECLINED (dispatch false), and nothing changed.
#[test]
fn striacanceldeclines_escape_four_states_both_sides() {
    for input in [Input::Key(KeyIn::Ring(0x1B)), Input::Key(KeyIn::Host { name: "Escape", text: false })] {
        for live in [Live::Help, Live::Entry, Live::Drag, Live::Nothing] {
            let mut f = Face::new(live);
            let (ed0, st0) = (f.ed.clone(), f.st);
            let taken = f.key(input);
            assert_eq!(taken, live != Live::Nothing, "{input:?} {live:?}");
            match live {
                Live::Help => assert!(!f.help.shown, "dismissed"),
                Live::Entry => assert_eq!(f.entry.text, None, "closed"),
                Live::Drag => assert!(f.st.drag.is_none(), "cancelled"),
                Live::Nothing => assert_eq!((&f.ed, f.st), (&ed0, st0), "declined: nothing changed"),
            }
            assert_eq!(f.ed.timeline, ed0.timeline, "{input:?} {live:?}: the document untouched");
        }
    }
}

/// `cancel_live`: each core-live thing alone, then together, in the host face's order: bin carry | find | (drag || header).
#[test]
fn striacanceldeclines_cancel_live_order() {
    let l = |ed: &EditorState| Layout::of(320, 160, ed);
    // nothing
    let mut ed = fixture();
    let mut st = State::default();
    let mut find: Option<String> = None;
    let lay = l(&ed);
    assert_eq!(cancel_live(&mut st, &mut ed, &lay, Some(&mut find)), Cancelled::default());
    // the find text alone: ended, no chain (the face's jobs are still asked, as the host's `|` before its `||`)
    let mut find = Some(String::from("A"));
    let lay = l(&ed);
    let c = cancel_live(&mut st, &mut ed, &lay, Some(&mut find));
    assert_eq!((c, find), (Cancelled { ended: true, chain: false, noted: false }, None));
    // a drag alone: ended and chained (the header and the jobs are not asked)
    st.drag = Some(live_drag(&ed));
    st.track_grab = Some(0);
    let lay = l(&ed);
    let c = cancel_live(&mut st, &mut ed, &lay, None);
    assert_eq!(c, Cancelled { ended: true, chain: true, noted: false });
    assert!(st.drag.is_none());
    assert_eq!(st.track_grab, Some(0), "the drag ended first: the held header is not reached (||)");
    // the held header alone
    let lay = l(&ed);
    let c = cancel_live(&mut st, &mut ed, &lay, None);
    assert_eq!((c.ended, c.chain, st.track_grab), (true, true, None));
    // a bin carry: the carry ends (marks kept) AND its source drag is taken (|, then ||), the find text cleared too
    let mut d = live_drag(&ed);
    d.kind = DragKind::Source;
    st.drag = Some(d);
    st.bin_carried = true;
    let mut find = Some(String::from("B"));
    let lay = l(&ed);
    let c = cancel_live(&mut st, &mut ed, &lay, Some(&mut find));
    assert_eq!(c, Cancelled { ended: true, chain: true, noted: false });
    assert!(!st.bin_carried && st.drag.is_none() && find.is_none());
}

/// A TYPED `cancel` on a core-only face: the road is the platform's (`Plat::Cancel`); with nothing to end the face notes the
/// core's line (the key declines instead).
#[test]
fn striacanceldeclines_typed_cancel_says_so() {
    use timeline_core::face::{not_here_note, notes::nothing_to_cancel_note, word_road, Faced, HelpTable, Plat, Worded};
    let mut f = Face::new(Live::Nothing);
    let table = HelpTable::host(KEYS);
    let layout = Layout::of(320, 160, &f.ed);
    let w = word_road("cancel", Faced { ed: &mut f.ed, st: &mut f.st, help: &mut f.help, table: &table, entry: &mut f.entry, notes: &mut f.notes, layout, facts: &timeline_core::face::NoFacts, vocab: &NoVocab, words: &mut timeline_core::face::WordState::default() });
    assert_eq!(w, Worded::Platform(Plat::Cancel));
    let l = Layout::of(320, 160, &f.ed);
    if !cancel_live(&mut f.st, &mut f.ed, &l, None).ended {
        f.notes.set(Some(nothing_to_cancel_note()));
    }
    assert_eq!(f.notes.note.as_deref(), Some("cancel: nothing to cancel"));
    assert_ne!(nothing_to_cancel_note(), not_here_note("cancel"));
}
