// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! STRIAWORDROAD (LEDGER SR1345): THE word table (`timeline_core::face::WORDS`) proven from the HOST side. The core's tests
//! hold the Editor rows to `EditorState::verb`; this file types every row into the host face through its real `Face::verb`.
//! The host's own definition of "not a face word" is `Face::verb(line) == false` (the entry line's accept writes
//! `<line>: not a face word` on exactly that, nle_face.rs `entry_input`); a word that needs an argument is answered TRUE
//! with `<word>: usage: <row>` on the error line (`usage_refusal`), so it is told apart from a non-word by the return value.
//! A face with no document path: `export`, `save`, `frame` and the other file words refuse by name and write nothing.

use stria::nle_face::{synth_fixture, Face, PixelOrder};
use timeline_core::editor::EditorState;
use timeline_core::face::{class_of, Class, WORDS};

fn face() -> Face {
    let (tl, src) = synth_fixture();
    Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false)
}

/// Every row of the table, typed into a fresh host face, is a face word there: an Editor, Core, Platform or HostRoad word
/// is never the not-a-word answer. A row classed HostRoad that no host arm answers, or a Platform word with no host
/// performer, fails here by name.
#[test]
fn wordroad_every_row_is_a_host_word() {
    let mut not_words = Vec::new();
    for (w, c) in WORDS {
        if !face().verb(w) {
            not_words.push(format!("{w} ({c:?})"));
        }
    }
    assert!(not_words.is_empty(), "{} rows the host face answers as not a face word: {not_words:?}", not_words.len());
}

/// Non-words: no row, and the host answers them as not a face word (false); the table and the face agree.
#[test]
fn wordroad_non_words_are_refused_on_both_sides() {
    for w in ["qz", "splitt", "zoom-fitt", "help-me", "snapp", "stopp", "cancel-all", "enterr", "rows++"] {
        assert_eq!(class_of(w), None, "{w}: no row");
        assert!(!face().verb(w), "{w}: the host answers it as not a face word");
    }
    // `shuttle` alone reaches the `shuttle-` row by the lookup's family rule (`nudge` for `nudge-`), and the road answers
    // a transport row only at its exact word (core test `words_through_dispatch`): the host refuses it too.
    assert_eq!(class_of("shuttle").map(|r| r.0), Some("shuttle-"));
    assert!(!face().verb("shuttle"));
}

/// The words that were key-only before SR1345 act when typed, as the key does: `stop` stops at 1x, `shuttle+` plays at the
/// next rate, `cancel` with nothing live ends nothing, is still taken (true: no `not a face word`) and notes `cancel: nothing to cancel`, `enter` opens the
/// entry line.
#[test]
fn wordroad_typed_transport_and_entry_words_act() {
    let mut f = face();
    assert!(f.verb("shuttle+"));
    assert!(f.playing, "a typed shuttle+ plays");
    assert!(f.verb("stop"));
    assert!(!f.playing, "a typed stop stops");
    assert!(f.verb("stop"), "stop with nothing playing is taken and changes nothing");
    assert!(!f.playing);
    assert!(f.verb("cancel"), "cancel with nothing live is taken");
    assert_eq!(f.notes.note.as_deref(), Some("cancel: nothing to cancel"), "and says so (STRIACANCELDECLINES SR1352; was: says nothing new)");
    assert!(f.verb("enter goto"));
    assert_eq!(f.entry(), Some("goto "));
    assert_eq!(class_of("enter goto").map(|r| r.1), Some(Class::Core(timeline_core::face::Own::Entry)));
}
