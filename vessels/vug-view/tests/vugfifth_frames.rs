// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGFIFTH (SR1986 on): the frames of this arc, painted by the face core's `raster::render` and written to
//! docs/dev/evidence/wave36-seat/vugfifth/frames/ (the shape of tests/vugball_frames.rs). `#[ignore]`: run in release.

#[path = "../../../unaos/libs/cad/vugface_core/tests/study_common/mod.rs"]
mod study_common;

use study_common::*;
use vugface_core::view::{Button, Input};

fn evidence() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/dev/evidence/wave36-seat/vugfifth")
}

fn picture(name: &str, to: (f64, f64)) {
    let text = std::fs::read_to_string(evidence().join(format!("parts/{name}.vug"))).expect("the part");
    let mut f = open_at(&text, (960, 640));
    assert!(f.v.design.journal.faults.is_empty(), "{name}");
    f.v.input(&f.m, Input::Press { button: Button::Middle, mods: 0, x: 480.0, y: 320.0 });
    f.v.input(&f.m, Input::Move { x: to.0, y: to.1 });
    f.v.input(&f.m, Input::Release { x: to.0, y: to.1 });
    let fr = f.frame();
    let png = pixel_core::png::encode::encode_rgba(fr.width, fr.height, &fr.rgba).expect("png");
    std::fs::write(evidence().join(format!("frames/{name}.png")), png).expect("write png");
}

/// THE FIFTH TEN (SR1986), as they stand in parts/.
#[test]
#[ignore = "writes frames"]
fn frames_the_fifth_ten() {
    for (name, to) in [
        ("01-threaded-adapter", (560.0, 330.0)),
        ("02-tray-clip", (560.0, 300.0)),
        ("03-cast-lever-bracket", (560.0, 330.0)),
        ("04-spring-clip", (560.0, 300.0)),
        ("05-stepped-cam", (560.0, 330.0)),
        ("06-motor-shaft", (900.0, 300.0)),
        ("07-dovetail-slide", (560.0, 330.0)),
        ("08-pump-impeller", (560.0, 330.0)),
        ("09-lateral-wye", (560.0, 300.0)),
        ("10-rod-end", (560.0, 330.0)),
    ] {
        picture(name, to);
    }
}

/// WEB-FOOT (SR1989): the lever's web and the impeller's vanes with their feet rounded.
#[test]
#[ignore = "writes frames"]
fn frames_the_feet() {
    picture("03-cast-lever-web-feet", (560.0, 330.0));
    picture("08-pump-impeller-vane-feet", (560.0, 330.0));
}

/// DRAFT-RIM (SR1988): the lever with its drafted plate's rim rounded.
#[test]
#[ignore = "writes frames"]
fn frames_the_drafted_rim() {
    picture("03-cast-lever-rim-and-root", (560.0, 330.0));
    picture("03-cast-lever-rim-and-web", (560.0, 330.0));
}

/// DRILL-POINT (SR1987): the adapter as drawn.
#[test]
#[ignore = "writes frames"]
fn frames_the_adapter() {
    picture("01-threaded-adapter-as-drawn", (560.0, 420.0));
}
