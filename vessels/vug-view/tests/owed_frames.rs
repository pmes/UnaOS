// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! vugowed (SR1517-SR1519): the new frames, painted by the face core's own `raster::render` and written with their
//! words to docs/dev/evidence/wave36-seat/vugowed/frames/ (the shape of tests/study_frames.rs). Each under 60 s in dev.

#[path = "../../../unaos/libs/cad/vugface_core/tests/study_common/mod.rs"]
mod study_common;

use study_common::*;
use vugface_core::study;

fn dir() -> std::path::PathBuf {
    let d = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/dev/evidence/wave36-seat/vugowed/frames");
    std::fs::create_dir_all(&d).expect("the frames folder");
    d
}

fn shot(f: &F, name: &str, keys: &str) {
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
    std::fs::write(dir().join(format!("{name}.txt")), words).expect("write words");
}

fn host(mut f: F) -> F {
    f.v.study.limits = vug_view::study::STUDY_LIMITS;
    f
}

/// FEA-REACTIONS (SR1517): the lug's reactions on `n`, at 960x600 and 640x480.
#[test]
fn frames_the_lugs_reactions() {
    for (size, name) in [((960, 600), "21a-lug-reactions"), ((640, 480), "21b-lug-reactions-640x480")] {
        let mut f = host(open_at(&lug(5.0, 4), size));
        f.key("x");
        f.key("r");
        f.run_here();
        assert!(study::is_current(&f.v), "{:?}", f.v.study.status);
        f.key("n");
        shot(&f, name, "x, r on the lug (h 5, quarter 4), n (the force each support carries)");
    }
}

/// FEA-CHECK-CAP (SR1519): the direct check stating each factor's cost while it runs (the pulled rod at h 10).
#[test]
fn frames_the_check_states_its_cost() {
    let mut f = host(open(&pulled_rod(10.0)));
    f.key("x");
    f.key("r");
    let job = f.v.study.take_job().unwrap();
    let mut taken = false;
    let out = study::execute(&job, &mut |p| {
        f.v.study.progress(p);
        let all: String = study::layout(&f.v).runs.iter().map(|r| r.text.clone() + " ").collect();
        if !taken && all.contains("FINDING THE BUCKLING MODES") && all.contains("MULTIPLY-ADDS") {
            taken = true;
            shot(&f, "22-pulled-rod-check-cost", "x, r on the pulled rod at h 10 (a real progress of the direct check, as the watch said it)");
        }
        true
    });
    study::finish(&mut f.v, &job, out, 1.0);
    assert!(taken, "a progress line naming the check's multiply-adds was painted");
}

/// FEA-THERMAL (SR1518): the bar between rollers heated 100 K (its result with the temperature line, then n), and a
/// buckling study with a temperature, refused by name.
#[test]
fn frames_the_heated_bar() {
    let rest = "support lo study=t1 kind=roller face=[extrude cap_start 0 0]\nsupport hi study=t1 kind=roller face=[extrude cap_end 0 0]\n\
                support c1 study=t1 kind=point at=[0 0 0] axes=[x y]\nsupport c2 study=t1 kind=point at=[10 0 0] axes=[y]\n\
                load heat study=t1 temperature=100\n";
    let mut f = host(open(&kind_bar(100.0, 5.0, "", rest)));
    f.key("x");
    f.key("r");
    f.run_here();
    assert!(study::is_current(&f.v), "{:?}", f.v.study.status);
    shot(&f, "23a-heated-bar", "x, r on a 10 x 10 x 100 steel-s235 bar between rollers (corners holding the slides), temperature=100");
    f.key("n");
    shot(&f, "23b-heated-bar-reactions", "... n (each roller carries E alpha dT A)");
    let mut b = host(open(&column_buckling(200.0, 5.0).replace("load top", "load heat study=t1 temperature=100\nload top")));
    b.key("x");
    b.key("r");
    b.run_here();
    shot(&b, "23c-buckling-with-a-temperature-refused", "x, r on the fixed-free column with temperature=100 added: refused by name");
}
