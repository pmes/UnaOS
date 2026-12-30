// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CODECSIZE (LEDGER SR10649; reviews C59, C60, C67): what STRIA.ELF says of an edit or an export that is not whole. The file its
//! sentences stand in (`user-stria/src/budget/words.rs`), itself.

extern crate alloc;

#[path = "../../../unaos/crates/user-stria/src/budget/words.rs"]
#[allow(dead_code)]
mod words;

use timeline_core::edl::{parse, write, EdlError};
use words::{exported, unwritten, LeftOut, Cause, EDIT_DAMAGED, EDIT_LARGE, EDIT_MIXED, EDIT_SKIPPED};

const NONE: LeftOut = LeftOut { n: 0, why: Cause::Damaged, grey: false, cut: false, skipped: false };

#[test]
fn an_export_says_what_is_not_in_it_how_much_and_why() {
    assert_eq!(exported(240, "/a", false, &NONE), "Exported 240 frames to /a.");
    let of = |n, why, grey| exported(1, "/a", false, &LeftOut { n, why, grey, cut: false, skipped: false });
    assert_eq!(of(12, Cause::Damaged, false), "Exported 1 frame to /a. 12 pictures or pieces of sound were left out, because they are damaged.");
    assert_eq!(of(1, Cause::Damaged, false), "Exported 1 frame to /a. 1 picture or piece of sound was left out, because it is damaged.");
    assert_eq!(of(2, Cause::Large, false), "Exported 1 frame to /a. 2 pictures or pieces of sound were left out, because they are too large, or take too much work, for Stria.");
    assert_eq!(of(1, Cause::Large, false), "Exported 1 frame to /a. 1 picture or piece of sound was left out, because it is too large, or takes too much work, for Stria.");
    assert_eq!(of(3, Cause::Mixed, false), "Exported 1 frame to /a. 3 pictures or pieces of sound were left out, because Stria could not read or show them.");
    assert_eq!(of(0, Cause::Damaged, true), "Exported 1 frame to /a. Stria cannot show the picture of one or more clips, so they are grey.");
    assert_eq!(exported(1, "/a", true, &NONE), "Exported 1 frame to /a. Stria cannot play the sound of one or more reels, so they are silent.");
    // C67: nine minutes of silence are not eight pieces
    let cut = LeftOut { n: 25_000, why: Cause::Damaged, grey: false, cut: true, skipped: false };
    assert_eq!(exported(1, "/a", false, &cut), "Exported 1 frame to /a. 25000 pictures or pieces of sound were left out, because they are damaged. The sound of one or more clips stops early, because it is damaged.");
    // C79: damage the demuxers passed over
    let skipped = LeftOut { skipped: true, ..NONE };
    assert_eq!(exported(1, "/a", false, &skipped), "Exported 1 frame to /a. A file this edit uses is damaged in places. Parts of the export may be missing.");
}

#[test]
fn an_edits_end_and_the_wire_name_the_same_cause() {
    let of = |n, why, grey| LeftOut { n, why, grey, cut: false, skipped: false };
    for (l, say, word) in [
        (NONE, None, "none"),
        (of(1, Cause::Damaged, false), Some(EDIT_DAMAGED), "damaged"),
        (of(1, Cause::Large, false), Some(EDIT_LARGE), "large"),
        (of(1, Cause::Mixed, false), Some(EDIT_MIXED), "mixed"),
        (of(0, Cause::Damaged, true), Some(EDIT_MIXED), "mixed"),
        (of(4, Cause::Damaged, true), Some(EDIT_MIXED), "mixed"),
    ] {
        assert_eq!((l.played(), l.word()), (say, word), "{l:?}");
    }
    // DEMUXSIZE (SR10603): damage the demuxers passed over is damage, with no count of its own
    for (l, say, word) in [(NONE, EDIT_SKIPPED, "damaged"), (of(1, Cause::Damaged, false), EDIT_DAMAGED, "damaged"), (of(1, Cause::Large, false), EDIT_MIXED, "mixed"), (of(0, Cause::Damaged, true), EDIT_MIXED, "mixed")] {
        let l = LeftOut { skipped: true, ..l };
        assert_eq!((l.played(), l.word()), (Some(say), word), "{l:?}");
    }
}

/// The writer's own refusals, from edits it refuses.
#[test]
fn an_edit_that_is_not_saved_says_what_to_change() {
    let text = "TITLE: T\nFCM: NON-DROP FRAME\n001  A V C 00:00:00:00 00:00:01:00 00:00:00:00 00:00:01:00\n";
    let tl = parse(text, 25).unwrap();
    let mut long = tl.clone();
    long.sources[0].reel = "NINELETTR".into();
    let e = write(&long, "T").unwrap_err();
    assert_eq!((&e, unwritten(&e)), (&EdlError::Reel, "Not saved: a reel's name must be 1 to 8 letters or digits without spaces, and not BL."));
    let mut black = tl.clone();
    black.sources[0].reel = "BL".into();
    assert_eq!(write(&black, "T").unwrap_err(), EdlError::Reel);
    let mut many = tl.clone();
    many.tracks.extend((0..9).map(|_| tl.tracks[0].clone()));
    let e = write(&many, "T").unwrap_err();
    println!("ten tracks: {e:?}");
    assert_eq!(unwritten(&EdlError::Channel { line: 0 }), "Not saved: an EDL file holds nine tracks of a kind at most.");
    assert_eq!(unwritten(&EdlError::Transition { line: 0 }), "Not saved: a transition is longer than 999 frames.");
}
