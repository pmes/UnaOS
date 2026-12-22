// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! FEA-FATIGUE (SR1733) and what follows it: THE FRAMES. Painted by the face core's own `raster::render`, written with their words
//! to docs/dev/evidence/wave36-seat/feakinds/frames/ (the shape of tests/contact_frames.rs); release and `#[ignore]`. The documents
//! are kept beside them in parts/.

#[path = "../../../unaos/libs/cad/vugface_core/tests/study_common/mod.rs"]
mod study_common;

use study_common::*;
use vugface_core::study;

fn evidence() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/dev/evidence/wave36-seat/feakinds")
}

fn shot(f: &F, name: &str, keys: &str) -> String {
    let fr = f.frame();
    let png = pixel_core::png::encode::encode_rgba(fr.width, fr.height, &fr.rgba).expect("png");
    std::fs::write(evidence().join(format!("frames/{name}.png")), png).expect("write png");
    let mut words = format!("{name}: {}x{}\nkeys: {keys}\n\n", fr.width, fr.height);
    let l = study::layout(&f.v);
    let x0 = study::panel_x0(fr.width);
    let mut runs = l.runs.clone();
    runs.sort_by(|a, b| (a.x >= x0).cmp(&(b.x >= x0)).then(a.y.total_cmp(&b.y)));
    for r in &runs {
        words.push_str(&format!("{}{}\n", if r.x >= x0 { "[panel] " } else { "" }, r.text));
    }
    if let Some(s) = &f.v.study.shown {
        words.push_str("\nevery line of the result:\n");
        study::result_lines(&f.v, s).iter().for_each(|x| words.push_str(&format!("{x}\n")));
    }
    std::fs::write(evidence().join(format!("frames/{name}.txt")), &words).expect("write words");
    words
}

fn studied(part: &str) -> F {
    let text = std::fs::read_to_string(evidence().join("parts").join(part)).expect("the part");
    let mut f = open_at(&text, (960, 600));
    f.v.study.limits = vug_view::study::STUDY_LIMITS;
    f.keys(&["x", "r"]);
    f.run_here();
    f
}

#[test]
#[ignore = "release: a plate with a hole, its loads swinging"]
fn frames_a_plate_whose_loads_swing() {
    let mut f = studied("plate-swinging.vug");
    let w = shot(&f, "01-plate-swinging", "x, r on parts/plate-swinging.vug (a plate with a hole, pulled and pushed in turn)");
    println!("{w}");
    assert!(w.contains("fatigue, all loads swinging equally both ways: factor "));
    f.key("c");
    let w = shot(&f, "02-plate-on-and-off", "c (the same loads put on and taken off: no new run)");
    assert!(w.contains("fatigue, all loads put on and taken off: factor "));
}

/// FEA-GRIP (SR1735): the press fit of feamulti/parts, its shaft twisted.
#[test]
#[ignore = "release: a sleeve on a shaft, twisted"]
fn frames_a_twisted_press_fit_says_the_friction_it_needs() {
    let f = studied("press-fit-twisted.vug");
    let w = shot(&f, "03-press-fit-twisted", "x, r on parts/press-fit-twisted.vug (a shaft pressed into a held sleeve, twisted with 5 N m)");
    println!("{w}");
    assert!(w.contains("contact c1 grips: under a friction coefficient of ") && w.contains("no place slips over "));
}
