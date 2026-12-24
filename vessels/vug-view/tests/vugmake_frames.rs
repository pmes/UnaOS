// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! MAKE-VERIFY (SR1955 on): the frames of the make view, the program over the part, and each program's first and last twenty lines, written
//! to docs/dev/evidence/wave36-seat/vugmake/. `#[ignore]`: run in release.

#[path = "../../../unaos/libs/cad/vugface_core/tests/study_common/mod.rs"]
mod study_common;

use doc_core::make::make_core::gcode::{self, Dialect};
use study_common::*;
use vugface_core::view::{Button, Input};

fn evidence() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/dev/evidence/wave36-seat/vugmake")
}

/// The part `name` with its make view open and its check run, turned by a drag to `to`; its picture and its program's ends.
fn shot(name: &str, to: (f64, f64), d: Dialect) {
    let text = std::fs::read_to_string(evidence().join(format!("parts/{name}.vug"))).expect("the part");
    let mut f = open_at(&text, (1280, 860));
    f.v.input(&f.m, Input::Press { button: Button::Middle, mods: 0, x: 640.0, y: 430.0 });
    f.v.input(&f.m, Input::Move { x: to.0, y: to.1 });
    f.v.input(&f.m, Input::Release { x: to.0, y: to.1 });
    assert!(f.key("q"));
    if let Some(job) = f.v.make.take_job() {
        let out = vugface_core::make::execute(&job, &mut |_| true);
        f.v.make.finish(&job, out);
    }
    println!("== {name}\n{}", vugface_core::make::lines(&f.v).iter().map(|l| l.0.as_str()).collect::<Vec<_>>().join("\n"));
    let clock = std::time::Instant::now();
    let fr = f.frame();
    println!("MEASURED {name}: the frame {:.0} ms", clock.elapsed().as_secs_f64() * 1e3);
    let png = pixel_core::png::encode::encode_rgba(fr.width, fr.height, &fr.rgba).expect("png");
    std::fs::write(evidence().join(format!("frames/{name}.png")), png).expect("write png");
    if let vugface_core::make::Said::Checked(c) = &f.v.make.shown.as_ref().unwrap().said {
        let t = gcode::write(c.program(), d).expect("said");
        let l: Vec<&str> = t.lines().collect();
        let ends = if l.len() <= 40 { l.join("\n") } else { format!("{}\n... {} lines ...\n{}", l[..20].join("\n"), l.len() - 40, l[l.len() - 20..].join("\n")) };
        std::fs::write(evidence().join(format!("programs/{name}.txt")), ends + "\n").expect("write the program");
    }
}

#[test]
#[ignore = "writes frames"]
fn frames_of_item_1() {
    shot("01-plate-cut-out", (700.0, 470.0), Dialect::LinuxCnc);
    shot("01-pocket-too-wide", (700.0, 470.0), Dialect::LinuxCnc);
}

/// One document, its pattern's count and its cut's depth changed and no operation touched.
#[test]
#[ignore = "writes frames"]
fn frames_of_item_2() {
    shot("02-three-holes", (700.0, 470.0), Dialect::LinuxCnc);
    shot("02-five-holes", (700.0, 470.0), Dialect::LinuxCnc);
}

#[test]
#[ignore = "writes frames"]
fn frames_of_item_3() {
    shot("03-shaft-turned", (640.0, 430.0), Dialect::LinuxCnc);
    shot("03-shaft-wrong-way-round", (640.0, 430.0), Dialect::LinuxCnc);
}

#[test]
#[ignore = "writes frames"]
fn frames_of_item_4() {
    shot("04-bracket-printed", (700.0, 470.0), Dialect::Marlin);
    shot("04-cap-in-the-air", (700.0, 470.0), Dialect::Marlin);
    shot("04-cap-printed", (700.0, 470.0), Dialect::Marlin);
}
