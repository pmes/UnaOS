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

/// FACE-CONTACT-KEY (SR1658): the press fit of 05 made from the screen: the document without its contact, the pointer on the
/// sleeve, `j`, the figure, Enter; then the same pair slid and loosened. The document made is the part's own, byte for byte.
#[test]
#[ignore = "release: writes the frames; 26,526 DOF"]
fn frames_a_contact_made_from_the_screen() {
    let part = std::fs::read_to_string(evidence().join("parts/press-fit.vug")).expect("the part");
    let bare: String = part.lines().filter(|l| !l.starts_with("contact ")).map(|l| format!("{l}\n")).collect();
    assert_ne!(bare, part);
    let mut f = open_at(&bare, (960, 600));
    f.v.study.limits = vug_view::study::STUDY_LIMITS;
    f.key("x");
    let (x, y) = f.pixel_of("[swept extrude sleeveb]");
    f.hover(x, y);
    f.key("j");
    f.typed("0.02");
    let w = shot(&f, "08-press-fit-typed", "x, the pointer on the sleeve, j, 0.02 (parts/press-fit.vug without its contact)");
    assert!(w.contains("GRIP EACH OTHER"), "{w}");
    f.key("Return");
    let written = |t: &str| doc_core::write(&doc_core::read(t).unwrap());
    assert!(f.text().contains("interference=0.02"), "{}", f.text());
    let sorted = |t: String| { let mut l: Vec<String> = t.lines().map(String::from).collect(); l.sort(); l };
    assert_eq!(sorted(f.text()), sorted(written(&part)));
    f.key("r");
    f.run_here();
    let made = study::result_lines(&f.v, f.v.study.shown.as_ref().expect("a result"));
    let mut g = open_at(&part, (960, 600));
    g.v.study.limits = vug_view::study::STUDY_LIMITS;
    g.keys(&["x", "r"]);
    g.run_here();
    let typed = study::result_lines(&g.v, g.v.study.shown.as_ref().expect("a result"));
    // Every line but the last, which says the seconds.
    assert_eq!(made[..made.len() - 1], typed[..typed.len() - 1], "made on the screen or typed: one answer");
    f.keys(&["j", "j"]);
    f.typed("-0.05");
    let w = shot(&f, "09-loose-slide-typed", "..., Enter, r, then j, j, -0.05 (the same pair, sliding and 0.05 mm loose, before Enter)");
    assert!(w.contains("SLIDE ON EACH OTHER"), "{w}");
    f.key("Escape");
    f.key("?");
    shot(&f, "10-keys", "..., Esc, ? (the study screen's keys)");
}
