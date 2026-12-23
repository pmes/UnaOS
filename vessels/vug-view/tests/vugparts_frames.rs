// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGPARTS (SR1751 on): the frames of this arc, painted by the face core's `raster::render` and written to
//! docs/dev/evidence/wave36-seat/vugparts/frames/ (the shape of tests/vugtorus_frames.rs). `#[ignore]`: run in release.

#[path = "../../../unaos/libs/cad/vugface_core/tests/study_common/mod.rs"]
mod study_common;

use study_common::*;
use vugface_core::view::{Button, Input};

fn evidence() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/dev/evidence/wave36-seat/vugparts")
}

fn shot(f: &F, name: &str) {
    let fr = f.frame();
    let png = pixel_core::png::encode::encode_rgba(fr.width, fr.height, &fr.rgba).expect("png");
    std::fs::write(evidence().join(format!("frames/{name}.png")), png).expect("write png");
}

fn turn(f: &mut F, to: (f64, f64)) {
    f.v.input(&f.m, Input::Press { button: Button::Middle, mods: 0, x: 480.0, y: 320.0 });
    f.v.input(&f.m, Input::Move { x: to.0, y: to.1 });
    f.v.input(&f.m, Input::Release { x: to.0, y: to.1 });
}

/// The parts, as first drawn.
#[test]
#[ignore = "writes frames"]
fn frames_the_parts() {
    for (p, to) in [("02-v-pulley", (560.0, 250.0)), ("04-hinge-leaf", (420.0, 340.0)), ("07-clevis-fork", (440.0, 330.0)), ("11-link", (480.0, 330.0)), ("12-slotted-hub", (400.0, 340.0)), ("10-hand-wheel", (500.0, 250.0)), ("13-cross-drilled-end", (440.0, 330.0)), ("14-bend-with-drain", (560.0, 300.0))] {
        let text = std::fs::read_to_string(evidence().join(format!("parts/{p}.vug"))).expect("the part");
        let mut f = open_at(&text, (960, 640));
        assert!(f.v.design.journal.faults.is_empty(), "{p}");
        turn(&mut f, to);
        shot(&f, p);
    }
}

/// SLOT (SR1754): what is typed, before Enter; and what each leaves.
#[test]
#[ignore = "writes frames"]
fn frames_a_slot_typed() {
    let plate = format!("{HEAD}{}extrude plate sketch=s1 outer=s1l1 dir=[0 0 1] length=10\n", rect("s1", 100.0, 60.0));
    let mut f = open_at(&plate, (960, 640));
    for (at, typed, name) in [([30.0, 30.0, 10.0], "6.6x20", "slot-typed"), ([70.0, 30.0, 10.0], "6.6x20x90", "slot-typed-at-90")] {
        let (x, y) = f.v.project_f64(at).expect("in view");
        f.hover(x, y);
        assert!(f.key("b"));
        f.typed(typed);
        shot(&f, name);
        assert!(f.key("Return"));
        assert!(f.v.hole.is_none());
    }
    shot(&f, "slots-cut");
}
