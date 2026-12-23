// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! FEA-COULOMB (SR1795), HEAT-REST, HEAT-JOINT (SR1797, SR1798), FEA-WARMING (SR1800): THE FRAMES. Painted by the face core's own `raster::render`, written with their words to
//! docs/dev/evidence/wave36-seat/feacoulomb/frames/ (the shape of tests/feaheat_frames.rs); release and `#[ignore]`. The documents are
//! kept beside them in parts/.

#[path = "../../../unaos/libs/cad/vugface_core/tests/study_common/mod.rs"]
mod study_common;

use study_common::*;
use vugface_core::study;

fn evidence() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/dev/evidence/wave36-seat/feacoulomb")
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
#[ignore = "release: a hub pressed on a shaft, held by friction, and twisted past it"]
fn frames_a_joint_held_by_friction() {
    let f = studied("shrink-fit-mu.vug");
    let w = shot(&f, "01-held-by-friction", "x, r on parts/shrink-fit-mu.vug (an aluminium hub shrunk on a steel shaft, 15 N m on the shaft, a friction coefficient of 0.15)");
    println!("{w}");
    assert!(w.contains("contact c1 by friction, coefficient 0.1500: it holds, with ") && w.contains("the loads are put on once and all together"));
    let text = std::fs::read_to_string(evidence().join("parts/shrink-fit-mu.vug")).unwrap().replace("moment=[0 0 15000]", "moment=[0 0 25000]");
    let mut f = open_at(&text, (1280, 800));
    f.v.study.limits = vug_view::study::STUDY_LIMITS;
    f.keys(&["x", "r"]);
    f.run_here();
    let w = shot(&f, "02-slips", "the same with 25 N m: refused, and why");
    println!("{w}");
    assert!(w.contains("DOES NOT HOLD SHAFT AND HUB TOGETHER") && w.contains("PRESS THEM"));
}

/// THE WORKED PART: a chip under a heat sink clamped to it: how hot, how long, what that does to it, and whether the clamp holds.
#[test]
#[ignore = "release: a heat sink on a chip's plate through a joint, settled and warming"]
fn frames_a_heat_sink_on_its_plate() {
    let f = studied("chip-and-sink.vug");
    let w = shot(&f, "03-through-a-joint", "x, r on parts/chip-and-sink.vug (25 W into a copper-like brass plate under an aluminium heat sink, 3000 W/(m2 K) between them, air on the rest)");
    println!("{w}");
    assert!(w.contains("contact c1 lets ") && w.contains("faces no other heat names"));
    let text = std::fs::read_to_string(evidence().join("parts/chip-and-sink.vug")).unwrap();
    let mut f = open_at(&text.replace("study t1 of=[plate sink] h=4", "study t1 of=[plate sink] h=4 reach=40"), (1280, 800));
    f.v.study.limits = vug_view::study::STUDY_LIMITS;
    f.keys(&["x", "r"]);
    f.run_here();
    let w = shot(&f, "04-how-long", "the same with reach=40: how long until every place is 40 K warmer than it was");
    println!("{w}");
    assert!(w.contains("every place has passed 40.00 K after "));
}

#[test]
#[ignore = "release: a brake disc braked hard, the stress on the way"]
fn frames_a_brake_disc() {
    let f = studied("brake-disc.vug");
    let w = shot(&f, "05-brake-disc", "x, r on parts/brake-disc.vug (a steel disc, 6 kW into each face for 8 s, its bore kept cool)");
    println!("{w}");
    assert!(w.contains("the stress is still rising at the end, 8.000 s") && w.contains("with every step of the time twice as long"));
}

#[test]
#[ignore = "release: a hot ring dropped in water, the stress on the way"]
fn frames_a_ring_in_water() {
    let f = studied("ring-in-water.vug");
    let w = shot(&f, "06-ring-in-water", "x, r on parts/ring-in-water.vug (a steel ring 150 K hotter than the water it is dropped in, for 60 s)");
    println!("{w}");
    assert!(w.contains("the highest stress on the way is ") && w.contains("the true highest is between those two"));
}
