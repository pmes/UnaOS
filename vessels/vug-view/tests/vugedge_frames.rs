// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGEDGE (SR1758, SR1810 on): the frames of this arc, painted by the face core's `raster::render` and written to
//! docs/dev/evidence/wave36-seat/vugedge/frames/ (the shape of tests/vugparts_frames.rs). `#[ignore]`: run in release.

#[path = "../../../unaos/libs/cad/vugface_core/tests/study_common/mod.rs"]
mod study_common;

use study_common::*;
use vugface_core::view::{Button, Input};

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

fn turn(f: &mut F, to: (f64, f64)) {
    f.v.input(&f.m, Input::Press { button: Button::Middle, mods: 0, x: 480.0, y: 320.0 });
    f.v.input(&f.m, Input::Move { x: to.0, y: to.1 });
    f.v.input(&f.m, Input::Release { x: to.0, y: to.1 });
}

/// DEBUG-NAMES (SR1758): a cut pulled through the plate that would leave it in two: the sentence beside the pull, whole.
#[test]
#[ignore = "writes frames"]
fn frames_a_refusal_at_the_pull() {
    let plate = format!("{HEAD}{}extrude plate sketch=s1 outer=s1l1 dir=[0 0 1] length=10\n{}", rect("s1", 100.0, 60.0), slot_sketch());
    let mut f = open_at(&plate, (960, 640));
    let (x, y) = f.v.project_f64([50.0, 30.0, 10.0]).expect("in view");
    f.hover(x, y);
    assert!(f.key("e"));
    let (x, y) = f.v.project_f64([50.0, 30.0, -5.0]).expect("in view");
    f.hover(x, y);
    for b in [Input::Press { button: Button::Left, mods: 0, x, y }, Input::Release { x, y }] {
        f.v.input(&f.m, b);
    }
    let said = f.v.design.combine.as_ref().and_then(|c| c.refused.clone()).expect("a refusal");
    assert!(said.contains("the body would be in 2 pieces, and a body is one piece"), "{said}");
    shot(&f, "refused-at-the-pull");
}

/// A sketch on the plate's top, open: a strip right across it.
fn slot_sketch() -> String {
    let p = [(45.0, -5.0), (55.0, -5.0), (55.0, 65.0), (45.0, 65.0)];
    let mut t = String::from("sketch s2 o=[0 0 10] z=[0 0 1] x=[1 0 0]\n");
    for (i, (x, y)) in p.iter().enumerate() {
        t += &format!("point s2p{i} sketch=s2 x={x} y={y}\n");
    }
    for i in 0..4 {
        t += &format!("line s2l{i} sketch=s2 a=s2p{i} b=s2p{}\n", (i + 1) % 4);
    }
    t
}

/// SLANTED-EDGE (SR1811): a shaft with an oil hole drilled at a slant across its end edge.
#[test]
#[ignore = "writes frames"]
fn frames_the_oil_hole() {
    let text = std::fs::read_to_string(evidence().join("parts/shaft-oil-hole.vug")).expect("the part");
    let mut f = open_at(&text, (960, 640));
    assert!(f.v.design.journal.faults.is_empty());
    turn(&mut f, (535.0, 290.0));
    shot(&f, "shaft-oil-hole");
}

/// ROUND-SPECKS (SR1759): the cross-drilled end of the second ten parts, its rounding's mesh made anew.
#[test]
#[ignore = "writes frames"]
fn frames_the_cross_drilled_end() {
    let text = std::fs::read_to_string(evidence().join("../vugparts/parts/13-cross-drilled-end.vug")).expect("the part");
    let mut f = open_at(&text, (960, 640));
    turn(&mut f, (440.0, 330.0));
    shot(&f, "cross-drilled-end");
}

/// WIDE-BOSS (SR1757): a boss exactly as wide as the bar it stands on.
#[test]
#[ignore = "writes frames"]
fn frames_the_wide_boss() {
    let text = std::fs::read_to_string(evidence().join("parts/wide-boss.vug")).expect("the part");
    let mut f = open_at(&text, (960, 640));
    assert!(f.v.design.journal.faults.is_empty());
    shot(&f, "wide-boss");
}

/// The four of the third ten parts that build as first drawn.
#[test]
#[ignore = "writes frames"]
fn frames_the_third_ten() {
    for (name, to) in [("05-bearing-cap", (430.0, 300.0)), ("07-cam", (480.0, 320.0)), ("09-crank-throw", (520.0, 290.0)), ("10-spur-gear", (480.0, 340.0))] {
        let text = std::fs::read_to_string(evidence().join(format!("parts/{name}.vug"))).expect("the part");
        let mut f = open_at(&text, (960, 640));
        assert!(f.v.design.journal.faults.is_empty(), "{name}");
        turn(&mut f, to);
        shot(&f, name);
    }
}
