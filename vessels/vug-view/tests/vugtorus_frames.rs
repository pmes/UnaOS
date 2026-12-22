// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGTORUS (SR1694, SR1670): the frames of this arc, painted by the face core's `raster::render` and written to
//! docs/dev/evidence/wave36-seat/vugtorus/frames/ (the shape of tests/cadjoin_frames.rs). `#[ignore]`: run in release.

#[path = "../../../unaos/libs/cad/vugface_core/tests/study_common/mod.rs"]
mod study_common;

use study_common::*;
use vugface_core::view::{Button, Input};

fn evidence() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/dev/evidence/wave36-seat/vugtorus")
}

fn shot(f: &F, name: &str) {
    let fr = f.frame();
    let png = pixel_core::png::encode::encode_rgba(fr.width, fr.height, &fr.rgba).expect("png");
    std::fs::write(evidence().join(format!("frames/{name}.png")), png).expect("write png");
}

/// EDGE-TOOL-LETTERS (SR1694): the rounding tool off the part, and a round too large on a block's top edge.
#[test]
#[ignore = "writes frames"]
fn frames_the_rounding_tool_s_words() {
    let mut f = open_at(&format!("{HEAD}{}extrude b sketch=s1 outer=s1l1 dir=[0 0 1] length=10\n", rect("s1", 30.0, 20.0)), (960, 640));
    f.hover(4.0, 60.0);
    assert!(f.key("f"));
    shot(&f, "edge-tool-asks");
    f.key("Escape");
    let (x, y) = f.v.project_f64([15.0, 0.0, 10.0]).expect("in view");
    f.hover(x, y + 1.0);
    assert!(f.key("f"));
    f.typed("12");
    f.key("Return");
    assert!(f.v.fillet.as_ref().is_some_and(|t| t.note.is_some()));
    shot(&f, "edge-tool-too-large");
}

/// CUT-TORUS (SR1721): the grip knob as a person first draws it, a keyway run up into a shoulder's round, bolt holes through a boss's foot
/// round.
#[test]
#[ignore = "writes frames"]
fn frames_cuts_across_a_rounding() {
    for (p, from, to) in [("knob-as-first-drawn", (480.0, 320.0), (480.0, 380.0)), ("keyway-into-shoulder", (480.0, 320.0), (330.0, 320.0)), ("holes-in-foot-round", (480.0, 320.0), (440.0, 250.0))] {
        let text = std::fs::read_to_string(evidence().join(format!("parts/{p}.vug"))).expect("the part");
        let mut f = open_at(&text, (960, 640));
        assert!(f.v.design.journal.faults.is_empty(), "{p}");
        f.v.input(&f.m, Input::Press { button: Button::Middle, mods: 0, x: from.0, y: from.1 });
        f.v.input(&f.m, Input::Move { x: to.0, y: to.1 });
        f.v.input(&f.m, Input::Release { x: to.0, y: to.1 });
        shot(&f, p);
    }
}
