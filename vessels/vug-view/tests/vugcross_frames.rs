// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGCROSS (SR1816 on): the frames of this arc, painted by the face core's `raster::render` and written to
//! docs/dev/evidence/wave36-seat/vugcross/frames/ (the shape of tests/vugedge_frames.rs). `#[ignore]`: run in release.

#[path = "../../../unaos/libs/cad/vugface_core/tests/study_common/mod.rs"]
mod study_common;

use study_common::*;
use vugface_core::view::{Button, Input};

fn evidence() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/dev/evidence/wave36-seat/vugcross")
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

/// EQUAL-ROUNDS (SR1816): a pipe tee and a manifold block, their rounds of one width.
#[test]
#[ignore = "writes frames"]
fn frames_the_tee_and_the_manifold() {
    picture("01-pipe-tee", (560.0, 330.0));
    picture("03-manifold-block", (430.0, 300.0));
}

/// HALF-ROUND-FOOT (SR1815): a shaft end rounded by half its radius, a flat milled to the foot of the rounding.
#[test]
#[ignore = "writes frames"]
fn frames_the_half_round_flat() {
    picture("half-round-flat", (380.0, 300.0));
}

/// SLANTED-ROUND (SR1813): an oil hole drilled at a slant across a shaft's rounded end edge.
#[test]
#[ignore = "writes frames"]
fn frames_the_oil_hole_across_a_round() {
    picture("oil-hole-rounded", (535.0, 290.0));
}

/// A fourth ten parts (SR1872): the eight that stand.
#[test]
#[ignore = "writes frames"]
fn frames_the_fourth_ten() {
    for (name, to) in [("11-joint-cross", (560.0, 300.0)), ("12-lifting-eye", (520.0, 330.0)), ("13-hose-barb", (520.0, 400.0)), ("15-piston", (560.0, 560.0)),
        ("16-connecting-rod", (520.0, 260.0)), ("17-spindle-nose", (560.0, 425.0)), ("18-belt-pulley", (530.0, 380.0)), ("19-banjo-bolt", (520.0, 330.0))] {
        picture(name, to);
    }
}
