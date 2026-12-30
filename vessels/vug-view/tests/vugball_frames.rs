// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGBALL (SR1930 on): the frames of this arc, painted by the face core's `raster::render` and written to
//! docs/dev/evidence/wave36-seat/vugball/frames/ (the shape of tests/vugcross_frames.rs). `#[ignore]`: run in release.

#[path = "../../../unaos/libs/cad/vugface_core/tests/study_common/mod.rs"]
mod study_common;

use study_common::*;
use vugface_core::view::{Button, Input};

fn evidence() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/dev/evidence/wave36-seat/vugball")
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

fn picture(name: &str, to: (f64, f64)) {
    let text = std::fs::read_to_string(evidence().join(format!("parts/{name}.vug"))).expect("the part");
    let mut f = open_at(&text, (960, 640));
    assert!(f.v.design.journal.faults.is_empty(), "{name}");
    turn(&mut f, to);
    shot(&f, name);
}

/// CUT-BALL-FACE (SR1930), ROOT-ON-BALL (SR1932): the valve body of the fourth ten, as drawn.
#[test]
#[ignore = "writes frames"]
fn frames_the_valve_body() {
    picture("10-valve-body", (560.0, 330.0));
}

/// BALL-FACE-POLE (SR1933): the knob of the third ten, as drawn.
#[test]
#[ignore = "writes frames"]
fn frames_the_knob() {
    picture("04-knob-blank", (560.0, 250.0));
}

/// HALF-ROUND-KEY (SR1935): the seat of a half-round key on a straight shaft.
#[test]
#[ignore = "writes frames"]
fn frames_the_seat() {
    picture("04-seat-on-straight", (900.0, 300.0));
    picture("04-half-round-key", (900.0, 300.0)); // SR1936: on the taper, as drawn
}

/// ROOT-ON-ROUND (SR1938): the connecting rod, its web drawn first, its roots of 6 rounded.
#[test]
#[ignore = "writes frames"]
fn frames_the_rod() {
    picture("06-connecting-rod", (560.0, 300.0));
}
