// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! FEA-CONDUCTION (SR1736): THE FRAMES. Painted by the face core's own `raster::render`, written with their words to
//! docs/dev/evidence/wave36-seat/feaheat/frames/ (the shape of tests/feakinds_frames.rs); release and `#[ignore]`. The documents are
//! kept beside them in parts/.

#[path = "../../../unaos/libs/cad/vugface_core/tests/study_common/mod.rs"]
mod study_common;

use study_common::*;
use vugface_core::study;

fn evidence() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/dev/evidence/wave36-seat/feaheat")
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
    words.push_str("\nevery line of the result:\n");
    let lines = match (&f.v.study.kind, &f.v.study.shown) {
        (Some(k), _) => study::kind_lines(&f.v, k),
        (_, Some(s)) => study::result_lines(&f.v, s),
        _ => Vec::new(),
    };
    lines.iter().for_each(|x| words.push_str(&format!("{x}\n")));
    std::fs::write(evidence().join(format!("frames/{name}.txt")), &words).expect("write words");
    words
}

fn studied(part: &str) -> F {
    let text = std::fs::read_to_string(evidence().join("parts").join(part)).expect("the part");
    let mut f = open_at(&text, (1280, 800));
    f.v.study.limits = vug_view::study::STUDY_LIMITS;
    f.keys(&["x", "r"]);
    f.run_here();
    f
}

#[test]
#[ignore = "release: a heat sink under a chip, and a hot bore"]
fn frames_heat_through_a_part() {
    let f = studied("heat-sink.vug");
    let w = shot(&f, "01-heat-sink", "x, r on parts/heat-sink.vug (25 W into the foot of an aluminium heat sink, its fins in air)");
    println!("{w}");
    assert!(w.contains("heat chip puts 25.00 W into the part") && w.contains("TEMPERATURE (K"));
    let mut f = studied("hot-bore.vug");
    let w = shot(&f, "02-hot-bore", "x, r on parts/hot-bore.vug (a steel block 80 K warmer in its bore than at its sides: the stress that makes)");
    println!("{w}");
    assert!(w.contains("the stress is of the temperature at each element's corners") && w.contains("on the coarser mesh"));
    f.row_to("+ load");
    f.key("Return");
    shot(&f, "03-heat-in-the-list", "Enter on + load: heat is at the end of the list");
}

/// SR1761: a plate with a hole pulled all the time and shaken across.
#[test]
#[ignore = "release: a plate with a hole, one load standing and one swinging"]
fn frames_a_steady_load_beside_a_swinging_one() {
    let f = studied("plate-steady-pull.vug");
    let w = shot(&f, "04-steady-beside-swinging", "x, r on parts/plate-steady-pull.vug (a plate with a hole, pulled all the time and shaken across)");
    println!("{w}");
    assert!(w.contains("fatigue, shake swinging equally both ways, pull standing: factor ") && w.contains("the stress there swings by "));
}
