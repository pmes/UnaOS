// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! FEA-CONTACT (SR1637): THE FRAMES of bodies that touch without being glued: a sleeve pressed on a shaft; a lug pulled on a
//! pin that is a little loose in its hole; the same lug with nothing to stop it turning, refused. Painted by the face core's
//! own `raster::render`, written with their words to docs/dev/evidence/wave36-seat/feamulti/frames/ (the shape of
//! tests/bonded_frames.rs); release and `#[ignore]`. The documents are kept beside them in parts/.

#[path = "../../../unaos/libs/cad/vugface_core/tests/study_common/mod.rs"]
mod study_common;

use study_common::*;
use vugface_core::study;

fn evidence() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/dev/evidence/wave36-seat/feamulti")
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
    if let Some(s) = &f.v.study.shown {
        words.push_str("\nevery line of the result:\n");
        study::result_lines(&f.v, s).iter().for_each(|x| words.push_str(&format!("{x}\n")));
    }
    std::fs::write(evidence().join(format!("frames/{name}.txt")), &words).expect("write words");
    words
}

fn studied(part: &str, name: &str, keys: &str) -> String {
    let text = std::fs::read_to_string(evidence().join("parts").join(part)).expect("the part");
    let mut f = open_at(&text, (960, 600));
    f.v.study.limits = vug_view::study::STUDY_LIMITS;
    f.keys(&["x", "r"]);
    f.run_here();
    for p in f.status() {
        println!("{p}");
    }
    shot(&f, name, keys)
}

#[test]
#[ignore = "release: a press fit and a pin joint, up to about 60,000 DOF"]
fn frames_the_contacts() {
    let w = studied("press-fit.vug", "05-press-fit", "x, r on parts/press-fit.vug (0.02 mm of interference on the diameter)");
    println!("{w}");
    assert!(w.contains("Lame's figure"));
    let w = studied("pin-joint.vug", "06-pin-joint", "x, r on parts/pin-joint.vug (a lug pulled with 2 kN on a pin 0.05 mm loose, the pin's two ends held)");
    println!("{w}");
    assert!(w.contains("the rest has opened"));
    let w = studied("pin-joint-loose.vug", "07-loose-refused", "x, r on parts/pin-joint-loose.vug (nothing stops the lug turning on the pin)");
    assert!(w.contains("CONTACTLOOSE: LUG IS NOT"), "{w}");
}
