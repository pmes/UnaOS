// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGCUT (SR1571): the frames of a cut shaft studied through its document, painted by the face core's own
//! `raster::render` and written with their words to docs/dev/evidence/wave36-seat/vugcut/frames/ (the shape of
//! tests/study_frames.rs). Release and `#[ignore]`: the studies are past the dev sizes; figures in sr1571.md.

#[path = "../../../unaos/libs/cad/vugface_core/tests/study_common/mod.rs"]
mod study_common;

use study_common::*;
use vugface_core::study;

fn evidence() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/dev/evidence/wave36-seat/vugcut")
}

fn shot(f: &F, name: &str, keys: &str) -> String {
    let fr = f.frame();
    let png = pixel_core::png::encode::encode_rgba(fr.width, fr.height, &fr.rgba).expect("png");
    std::fs::write(evidence().join(format!("frames/{name}.png")), png).expect("write png");
    let l = study::layout(&f.v);
    let mut words = format!("{name}: {}x{}\nkeys: {keys}\n\n", fr.width, fr.height);
    let mut runs = l.runs.clone();
    runs.sort_by(|a, b| (a.x >= study::panel_x0(fr.width)).cmp(&(b.x >= study::panel_x0(fr.width))).then(a.y.total_cmp(&b.y)));
    for r in &runs {
        words.push_str(&format!("{}{}\n", if r.x >= study::panel_x0(fr.width) { "[panel] " } else { "" }, r.text));
    }
    std::fs::write(evidence().join(format!("frames/{name}.txt")), &words).expect("write words");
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
    println!("{}", shot(&f, "keyed-shaft-study", "x, r on parts/keyed-shaft-study.vug (h 4, quarter 2, 500 N down at the end)"));
}
