// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGEDGE (SR1758, SR1810 on): the frames of this arc, painted by the face core's `raster::render` and written to
//! docs/dev/evidence/wave36-seat/vugedge/frames/ (the shape of tests/vugparts_frames.rs). `#[ignore]`: run in release.

#[path = "../../../unaos/libs/cad/vugface_core/tests/study_common/mod.rs"]
mod study_common;

use study_common::*;

fn evidence() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/dev/evidence/wave36-seat/vugedge")
}

fn shot(f: &F, name: &str) {
    let fr = f.frame();
    let png = pixel_core::png::encode::encode_rgba(fr.width, fr.height, &fr.rgba).expect("png");
    std::fs::write(evidence().join(format!("frames/{name}.png")), png).expect("write png");
}

/// DEBUG-NAMES (SR1758): a row of the design edited to something that does not read: the sentence under the rows, whole.
#[test]
#[ignore = "writes frames"]
fn frames_a_refusal_in_the_panel() {
    let plate = format!("{HEAD}{}extrude plate sketch=s1 outer=s1l1 dir=[0 0 1] length=10\n", rect("s1", 100.0, 60.0));
    let mut f = open_at(&plate, (960, 640));
    assert!(f.key("t"));
    let at = f.v.design.journal.rows().iter().position(|r| r.starts_with("EXTRUDE PLATE")).expect("the row");
    while f.v.design.journal.cursor != at {
        let k = if f.v.design.journal.cursor > at { "Up" } else { "Down" };
        assert!(f.key(k));
    }
    assert!(f.key("Return"));
    f.typed("(t+2)");
    assert!(f.key("Return"));
    let note = f.v.design.journal.note.clone().expect("a refusal");
    assert!(note.contains("there is no t on an earlier line; check the name, or move its line above this one"), "{note}");
    shot(&f, "note-in-rows");
}
