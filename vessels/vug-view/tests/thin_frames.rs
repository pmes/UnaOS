// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VOLMESH-THIN / VOLMESH-FORECAST (LEDGER SR1539, SR1542): THE ENCLOSURE'S FRAMES. The SR1520 enclosure (2 mm walls, a
//! 1 mm lip, aluminium 6061-T6, its base fixed, 50 N on the lip), which the mesher refused after 32 rounds, studied end to
//! end; what the screen says before its mesh starts; and the floor-filleted enclosure, whose cost the screen says first and
//! which a document cap refuses before any round, naming its thinnest wall.
//!
//! Each frame is the study screen painted by the face core's own `raster::render`, written with its words file to
//! docs/dev/evidence/wave36-seat/vugthin/frames/. The enclosure's study is about 350,000 degrees of freedom: release only
//! (`cargo test --release -p vug-view --test thin_frames -- --ignored`).

#[path = "../../../unaos/libs/cad/vugface_core/tests/study_common/mod.rs"]
mod study_common;

use study_common::*;
use vugface_core::study;

const ENCLOSURE: &str = include_str!("../../../docs/dev/evidence/wave36-seat/vugnext/sr1520-measure/encl-study.vug");
const FILLETED: &str = include_str!("../../../docs/dev/evidence/wave36-seat/vugnext/sr1524/encl-chain-study.vug");

fn dir() -> std::path::PathBuf {
    let d = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/dev/evidence/wave36-seat/vugthin/frames");
    std::fs::create_dir_all(&d).expect("the frames folder");
    d
}

/// Write the frame and its words: `keys` how the person got there, then every text run the screen drew.
fn shot(f: &F, name: &str, keys: &str) -> String {
    let fr = f.frame();
    let png = pixel_core::png::encode::encode_rgba(fr.width, fr.height, &fr.rgba).expect("png");
    std::fs::write(dir().join(format!("{name}.png")), png).expect("write png");
    let l = study::layout(&f.v);
    let mut words = format!("{name}: {}x{}\nkeys: {keys}\n\n", fr.width, fr.height);
    let mut runs = l.runs.clone();
    runs.sort_by(|a, b| (a.x >= study::panel_x0(fr.width)).cmp(&(b.x >= study::panel_x0(fr.width))).then(a.y.total_cmp(&b.y)));
    for r in &runs {
        words.push_str(&format!("{}{}\n", if r.x >= study::panel_x0(fr.width) { "[panel] " } else { "" }, r.text));
    }
    std::fs::write(dir().join(format!("{name}.txt")), &words).expect("write words");
    // The screen paints in capitals and wraps: the words as one line for the checks.
    words.replace("[panel] ", "").replace('\n', " ").to_uppercase()
}

fn host(mut f: F) -> F {
    f.v.study.limits = vug_view::study::STUDY_LIMITS;
    f
}

/// The screen as the forecast reaches it: the job taken, the study road's first words handed to the screen exactly as
/// doc_core says them, nothing meshed.
fn forecast_frame(text: &str, name: &str, keys: &str) -> String {
    let mut f = host(open(text));
    f.key("x");
    f.key("r");
    let job = f.v.study.take_job().expect("the study's job");
    let fc = doc_core::forecast_study(&job.study, job.tol).expect("the general road").expect("a forecast");
    let words = doc_core::forecast_words(&fc);
    f.v.study.progress(&doc_core::Progress { stage: doc_core::StudyStage::Meshing, fraction: 0.0, words });
    shot(&f, name, keys)
}

#[test]
#[ignore = "release: the enclosure's study is about 350,000 degrees of freedom"]
fn frames_the_thin_walled_enclosure() {
    let said = forecast_frame(ENCLOSURE, "01-enclosure-forecast", "x, r (the screen's first words: what the mesh will cost, before it starts)");
    assert!(said.contains("MESHING: ABOUT ") && said.contains("MINUTES; THE THINNEST WALL 0.993 MM"), "{said}");
    let mut f = host(open(ENCLOSURE));
    f.key("x");
    f.key("r");
    f.run_here();
    assert!(study::is_current(&f.v), "{:?}", f.v.study.status);
    let words = shot(&f, "02-enclosure-studied", "x, r (the 2 mm-walled enclosure with its 1 mm lip, studied end to end)");
    // Old -> new: peak 50.26 MPa, patch gap 77.1 % -> 20.57 MPa, 5.18 %. VOLMESH-THIN-FILLET (SR1555, 89545a104) moved it: it
    // peels one element its own curved mid nodes had folded, the rounds after it differ, and the old mesh's peak spot is gone
    // (with that cure off this tree still reads 50.260 and 77.10: docs/dev/evidence/wave36-seat/vugmesh/stale-frame.md).
    assert!(words.contains("PEAK 20.57 MPA") && words.contains("WITHIN 5.18 %"), "{words}");
}

#[test]
#[ignore = "release: the filleted enclosure's forecast reads a surface of about 100,000 triangles"]
fn frames_the_filleted_enclosure_said_and_refused() {
    let said = forecast_frame(FILLETED, "03-filleted-enclosure-forecast", "x, r (the floor-filleted enclosure at h 4, quarter 2: its cost said first)");
    assert!(said.contains("ABOUT 67097 TO 268390") && said.contains("MINUTES;"), "{said}"); // SR1617: 534139 to 2136558 was said, 132,610 are made
    let capped = FILLETED.replace("study t1 of=box h=4 quarter=2", "study t1 of=box h=4 quarter=2 elements=100000");
    assert_ne!(capped, FILLETED);
    let mut f = host(open(&capped));
    f.key("x");
    f.key("r");
    f.run_here();
    let words = shot(&f, "04-filleted-enclosure-refused", "x, r (the same study with elements=100000: refused before any round, naming its thinnest wall)");
    assert!(words.contains("THINWALL"), "{words}");
}
