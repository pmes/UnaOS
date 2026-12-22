// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CADJOIN (SR1690 to SR1692): the frames of the joined line's own additions, painted by the face core's `raster::render` and written with
//! their words to docs/dev/evidence/wave36-seat/cadjoin/frames/ (the shape of tests/vugcut_frames.rs). `#[ignore]`: run in release.

#[path = "../../../unaos/libs/cad/vugface_core/tests/study_common/mod.rs"]
mod study_common;

use study_common::*;
use vugface_core::study;
use vugface_core::view::{Button, Input};

fn evidence() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/dev/evidence/wave36-seat/cadjoin")
}

fn shot(f: &F, name: &str, keys: &str) -> String {
    let fr = f.frame();
    let png = pixel_core::png::encode::encode_rgba(fr.width, fr.height, &fr.rgba).expect("png");
    std::fs::write(evidence().join(format!("frames/{name}.png")), png).expect("write png");
    let x0 = study::panel_x0(fr.width);
    let mut runs = study::layout(&f.v).runs;
    runs.sort_by(|a, b| (a.x >= x0).cmp(&(b.x >= x0)).then(a.y.total_cmp(&b.y)));
    let mut words = format!("{name}: {}x{}\nkeys: {keys}\n\n", fr.width, fr.height);
    for r in runs.iter().filter(|_| f.v.study.open) {
        words.push_str(&format!("{}{}\n", if r.x >= x0 { "[panel] " } else { "" }, r.text));
    }
    std::fs::write(evidence().join(format!("frames/{name}.txt")), &words).expect("write words");
    words
}

fn part(name: &str) -> String {
    std::fs::read_to_string(evidence().join(format!("parts/{name}.vug"))).expect("the part")
}

/// CHAIN-MITRE (SR1690): a block's top rounded all round, an L-shaped post's foot, and what a study of the block says.
#[test]
#[ignore = "writes frames"]
fn frames_the_rounds_that_meet() {
    for p in ["block-top", "l-post"] {
        println!("{}", shot(&open_at(&part(p), (960, 640)), p, &format!("parts/{p}.vug")));
    }
    let study = "material m of=b lib=steel-s235\nstudy t1 of=b h=5\nsupport a study=t1 kind=fixed face=[extrude cap_start 0 0]\nload w study=t1 gravity=[0 0 -9810]\n";
    let mut f = open_at(&(part("block-top") + study), (960, 640));
    f.key("x");
    f.key("r");
    f.run_here();
    let said = f.status().join(" ");
    assert!(said.contains("two rounded edges meet in a corner there") && said.contains("leave that rounding out"), "{said}");
    println!("{}", shot(&f, "block-top-not-studied", "parts/block-top.vug with a study; x, r"));
}

/// RIM-AFTER-CUT (SR1691): the ten parts' round handle, its butt rounded after the lanyard hole, seen from the butt.
#[test]
#[ignore = "writes frames"]
fn frames_the_rim_after_the_hole() {
    let mut f = open_at(&part("handle-butt-last"), (960, 640));
    assert!(f.v.design.journal.faults.is_empty());
    // Turned and then moved up with the middle button, until the end that was rounded last shows.
    for (mods, y) in [(0, 420.0), (vugface_core::keys::SHIFT, 170.0)] {
        f.v.input(&f.m, Input::Press { button: Button::Middle, mods, x: 480.0, y: 320.0 });
        f.v.input(&f.m, Input::Move { x: 480.0, y });
        f.v.input(&f.m, Input::Release { x: 480.0, y });
    }
    println!("{}", shot(&f, "handle-butt-last", "parts/handle-butt-last.vug, turned and moved with the middle button"));
}

/// THREADS-FINE (SR1692): a pitch the size does not have, refused in the tool (the bolt's own frame, its class drawn, is
/// tests/vugcut_frames.rs').
#[test]
#[ignore = "writes frames"]
fn frames_a_pitch_refused() {
    let bolt = std::fs::read_to_string(evidence().join("../vugthread/parts/04-hex-bolt.vug")).expect("the part");
    let bare: String = bolt.lines().filter(|l| !l.starts_with("thread ")).map(|l| format!("{l}\n")).collect();
    let mut f = open_at(&bare, (960, 640));
    let (x, y) = f.v.project_f64([5.0, 0.0, 30.0]).expect("in view");
    f.hover(x, y);
    f.key("m");
    f.typed("M10x1.1");
    f.key("Return");
    assert!(f.v.thread.as_ref().and_then(|t| t.note.as_deref()).is_some_and(|n| n.starts_with("M10 has no pitch of 1.1 mm")));
    shot(&f, "pitch-refused", "m on the shank, M10x1.1, Enter");
}
