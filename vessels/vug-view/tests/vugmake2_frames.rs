// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! HELM-CHECKED (SR1962 on): the frames of the make view, the program over the part, and each program's first and last twenty lines, written
//! to docs/dev/evidence/wave36-seat/vugmake2/. `#[ignore]`: run in release.

#[path = "../../../unaos/libs/cad/vugface_core/tests/study_common/mod.rs"]
mod study_common;

use doc_core::make::make_core::gcode::{self, Dialect};
use study_common::*;
use vugface_core::view::{Button, Input};

fn evidence() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/dev/evidence/wave36-seat/vugmake2")
}

/// The part `name` with its make view open and its check run, turned by a drag to `to`; its picture and its program's ends.
fn shot(name: &str, to: (f64, f64), d: Dialect) {
    drawn(name, name, to, d, true);
}

/// [`shot`], the picture named apart; `run` false: as it stands before the check has begun.
fn drawn(name: &str, picture: &str, to: (f64, f64), d: Dialect, run: bool) {
    let text = std::fs::read_to_string(evidence().join(format!("parts/{name}.vug"))).expect("the part");
    let mut f = open_at(&text, (1280, 860));
    f.v.input(&f.m, Input::Press { button: Button::Middle, mods: 0, x: 640.0, y: 430.0 });
    f.v.input(&f.m, Input::Move { x: to.0, y: to.1 });
    f.v.input(&f.m, Input::Release { x: to.0, y: to.1 });
    assert!(f.key("q"));
    if let Some(job) = f.v.make.take_job().filter(|_| run) {
        let out = vugface_core::make::execute(&job, &mut |_| true);
        f.v.make.finish(&job, out);
    }
    println!("== {name}\n{}", vugface_core::make::lines(&f.v).iter().map(|l| l.0.as_str()).collect::<Vec<_>>().join("\n"));
    let clock = std::time::Instant::now();
    let fr = f.frame();
    println!("MEASURED {name}: the frame {:.0} ms", clock.elapsed().as_secs_f64() * 1e3);
    let png = pixel_core::png::encode::encode_rgba(fr.width, fr.height, &fr.rgba).expect("png");
    std::fs::write(evidence().join(format!("frames/{picture}.png")), png).expect("write png");
    let said = &f.v.make.shown.as_ref().unwrap().said;
    let all: Vec<(String, _)> = match said {
        vugface_core::make::Said::Checked(c) => vec![(name.to_string(), c)],
        vugface_core::make::Said::Sides(s) => s.iter().map(|(n, c)| (format!("{name}-{}", n.replace(' ', "-")), c)).collect(),
        _ => vec![],
    };
    for (name, c) in all {
        // A lathe's program and a mill's are both LinuxCNC's.
        let t = gcode::write(c.program(), d).expect("said");
        let l: Vec<&str> = t.lines().collect();
        let ends = if l.len() <= 40 { l.join("\n") } else { format!("{}\n... {} lines ...\n{}", l[..20].join("\n"), l.len() - 40, l[l.len() - 20..].join("\n")) };
        std::fs::write(evidence().join(format!("programs/{name}.txt")), ends + "\n").expect("write the program");
    }
}

#[test]
#[ignore = "writes frames"]
fn frames_of_item_1() {
    drawn("01-hand-wheel-boss", "01-said-before-it-begins", (700.0, 470.0), Dialect::LinuxCnc, false);
    shot("01-hand-wheel-boss", (700.0, 470.0), Dialect::LinuxCnc);
}

#[test]
#[ignore = "writes frames"]
fn frames_of_item_2() {
    shot("02-holder-checked", (700.0, 470.0), Dialect::LinuxCnc);
    shot("02-holder-meets-the-plate", (700.0, 470.0), Dialect::LinuxCnc);
    shot("02-nose-meets-the-clamp", (700.0, 470.0), Dialect::LinuxCnc);
}

#[test]
#[ignore = "writes frames"]
fn frames_of_item_3() {
    shot("03-flange-two-sides", (700.0, 470.0), Dialect::LinuxCnc);
    shot("03-shaft-and-keyway", (700.0, 470.0), Dialect::LinuxCnc);
}

#[test]
#[ignore = "writes frames"]
fn frames_of_item_4() {
    shot("04-plate-rims", (700.0, 470.0), Dialect::LinuxCnc);
    shot("04-ring-rims", (700.0, 470.0), Dialect::LinuxCnc);
}

#[test]
#[ignore = "writes frames"]
fn frames_of_item_5() {
    shot("05-bushing", (700.0, 470.0), Dialect::LinuxCnc);
    shot("05-cup", (700.0, 470.0), Dialect::LinuxCnc);
    shot("05-bushing-off", (700.0, 470.0), Dialect::LinuxCnc);
    shot("05-stud-off", (700.0, 470.0), Dialect::LinuxCnc);
    shot("05-threaded-stud", (700.0, 470.0), Dialect::LinuxCnc);
}
