// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGCUT (SR1571, SR1560): the frames of a cut shaft studied through its document, of the hole tool and of a plate with a
//! hole studied, and (SR1562) of a cross-drilled shaft, painted by the face core's own
//! `raster::render` and written with their words to docs/dev/evidence/wave36-seat/vugcut/frames/ (the shape of
//! tests/study_frames.rs). The two studies are release and
//! `#[ignore]` (past the dev sizes); figures in sr1571.md and sr1560.md.

#[path = "../../../unaos/libs/cad/vugface_core/tests/study_common/mod.rs"]
mod study_common;

use study_common::*;
use vugface_core::study;

fn evidence() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/dev/evidence/wave36-seat/vugcut")
}

/// The committed frames (written by the `#[ignore]` tests only).
fn committed() -> std::path::PathBuf {
    evidence().join("frames")
}

/// A plain test's frame: written under the target's own directory and held to the committed one, byte for byte.
fn same(f: &F, name: &str, keys: &str) {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("vugcut-frames");
    std::fs::create_dir_all(&dir).expect("a directory of the target's");
    shot(f, &dir, name, keys);
    for ext in ["png", "txt"] {
        let file = format!("{name}.{ext}");
        assert_eq!(std::fs::read(dir.join(&file)).unwrap(), std::fs::read(committed().join(&file)).unwrap(), "{file} (new one in {})", dir.display());
    }
}

fn shot(f: &F, dir: &std::path::Path, name: &str, keys: &str) -> String {
    let fr = f.frame();
    let png = pixel_core::png::encode::encode_rgba(fr.width, fr.height, &fr.rgba).expect("png");
    std::fs::write(dir.join(format!("{name}.png")), png).expect("write png");
    let l = study::layout(&f.v);
    let mut words = format!("{name}: {}x{}\nkeys: {keys}\n\n", fr.width, fr.height);
    let mut runs = l.runs.clone();
    runs.sort_by(|a, b| (a.x >= study::panel_x0(fr.width)).cmp(&(b.x >= study::panel_x0(fr.width))).then(a.y.total_cmp(&b.y)));
    for r in &runs {
        words.push_str(&format!("{}{}\n", if r.x >= study::panel_x0(fr.width) { "[panel] " } else { "" }, r.text));
    }
    std::fs::write(dir.join(format!("{name}.txt")), &words).expect("write words");
    words
}

fn host(mut f: F) -> F {
    f.v.study.limits = vug_view::study::STUDY_LIMITS;
    f
}

/// SR1571: the SR1520 shaft, dressed and keyed (parts/keyed-shaft-study.vug: h 4, quarter 2, 500 N down at the end).
#[test]
#[ignore = "release: 30,060 T10"]
fn frames_the_keyed_shaft_studied() {
    let text = std::fs::read_to_string(evidence().join("parts/keyed-shaft-study.vug")).expect("the part");
    let mut f = host(open_at(&text, (960, 600)));
    f.key("x");
    f.key("r");
    f.run_here();
    assert!(study::is_current(&f.v), "{:?}", f.v.study.status);
    println!("{}", shot(&f, &committed(), "keyed-shaft-study", "x, r on parts/keyed-shaft-study.vug (h 4, quarter 2, 500 N down at the end)"));
}

/// SR1560: the hole tool on the plate: a thread typed (its size said to be recalled), a refusal's sentence, and
/// parts/plate-three-holes.vug, a plain, a counterbored and a countersunk hole.
#[test]
fn frames_the_hole_tool() {
    let text = std::fs::read_to_string(evidence().join("parts/plate-three-holes.vug")).expect("the part");
    let plain: String = text.lines().filter(|l| !l.starts_with("hole ")).map(|l| format!("{l}\n")).collect();
    let mut f = host(open_at(&plain, (640, 480)));
    let (x, y) = f.v.project_f64([30.0, 30.0, 10.0]).expect("in view");
    f.hover(x, y);
    f.key("b");
    f.typed("M6");
    same(&f, "hole-typed", "b on the plate's top, M6 typed");
    f.typed("70");
    f.key("Return");
    let said = f.v.hole.as_ref().and_then(|t| t.note.clone()).expect("a refusal");
    assert!(said.starts_with("the hole cuts the body into 3 pieces"), "{said}");
    same(&f, "hole-refused", &format!("... 70 typed, Enter: {said}"));
    let mut f = host(open_at(&text, (640, 480)));
    f.key("t");
    same(&f, "plate-three-holes", "parts/plate-three-holes.vug, t (the feature tree)");
}

/// SR1560: a plate with a hole in tension (parts/plate-hole-tension.vug: h 8, quarter 8, 1.6 kN).
#[test]
#[ignore = "release: 53,727 DOF"]
fn frames_the_plate_with_a_hole_studied() {
    let text = std::fs::read_to_string(evidence().join("parts/plate-hole-tension.vug")).expect("the part");
    let mut f = host(open_at(&text, (960, 600)));
    f.key("x");
    f.key("r");
    f.run_here();
    assert!(study::is_current(&f.v), "{:?}", f.v.study.status);
    println!("{}", shot(&f, &committed(), "plate-hole-tension", "x, r on parts/plate-hole-tension.vug (h 8, quarter 8, 1.6 kN along the plate)"));
}

/// SR1562, SR1601, SR1603: a shaft with a round-ended keyway and its root radius, a counterbored cross hole and a pointed one
/// (parts/shaft-cross-keyway.vug), as modelled: such a part is not studied yet (SR1604).
#[test]
#[ignore = "writes the committed frame"]
fn frames_the_cross_drilled_shaft() {
    let text = std::fs::read_to_string(evidence().join("parts/shaft-cross-keyway.vug")).expect("the part");
    let f = host(open_at(&text, (960, 600)));
    assert!(f.v.design.body.is_some());
    println!("{}", shot(&f, &committed(), "shaft-cross-keyway", "parts/shaft-cross-keyway.vug"));
}

/// SR1627, SR1650, SR1651: the parts that build in full since CUT-CONE (vugcone/parts), as modelled.
#[test]
#[ignore = "writes the committed frames"]
fn frames_the_parts_in_full() {
    let cone = evidence().join("../vugcone");
    for part in ["03-pulley-rounded", "04-bolt-blank-full", "06-mitred-elbow", "10-snap-clip-full"] {
        let text = std::fs::read_to_string(cone.join(format!("parts/{part}.vug"))).expect("the part");
        let f = host(open_at(&text, (960, 640)));
        assert!(f.v.design.body.is_some(), "{part}");
        std::fs::create_dir_all(cone.join("frames")).unwrap();
        println!("{}", shot(&f, &cone.join("frames"), part, &format!("vugcone/parts/{part}.vug")));
    }
}

/// SR1671: a hex bolt with its thread noted, and a plate with a tapped hole, the tool open on it.
#[test]
#[ignore = "writes the committed frames"]
fn frames_the_threads() {
    let dir = evidence().join("../vugthread");
    let text = std::fs::read_to_string(dir.join("parts/04-hex-bolt.vug")).expect("the part");
    println!("{}", shot(&host(open_at(&text, (960, 640))), &dir.join("frames"), "04-hex-bolt", "vugthread/parts/04-hex-bolt.vug"));
    let plate = std::fs::read_to_string(evidence().join("parts/plate-three-holes.vug")).expect("the part");
    let plate: String = plate.lines().filter(|l| !l.starts_with("hole ")).map(|l| format!("{l}\n")).collect::<String>() + "hole h1 on=plate face=[extrude cap_end 0 0] at=[30 30] d=17.5 depth=thru\n";
    let mut f = host(open_at(&plate, (960, 640)));
    let (x, y) = f.pixel_of("[operand 1 [swept revolve h1.bore]]");
    f.hover(x, y);
    f.key("m");
    shot(&f, &dir.join("frames"), "tool-open", "m on the hole's wall");
    f.key("Return");
    shot(&f, &dir.join("frames"), "tapped-hole", "... Enter");
}

/// SR1666 to SR1671: the ten ordinary parts that were drawn another way round until then, as first drawn (vugten/parts).
#[test]
#[ignore = "writes the committed frames"]
fn frames_the_ten_parts_as_first_drawn() {
    let dir = evidence().join("../vugten");
    for part in ["02-bracket", "06-mitred-elbow", "09-round-handle", "09-tapered-handle", "10-snap-clip"] {
        let text = std::fs::read_to_string(dir.join(format!("parts/{part}.vug"))).expect("the part");
        let f = host(open_at(&text, (960, 640)));
        assert!(f.v.design.body.is_some() && f.v.design.journal.faults.is_empty(), "{part}");
        println!("{}", shot(&f, &dir.join("frames"), part, &format!("vugten/parts/{part}.vug")));
    }
}
