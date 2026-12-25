// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! SR1907 to SR1910: THE FRAMES of a part free to grow; a joint gripped whatever it takes and warmed, refused; a bolted bracket that may creep by
//! less than its mesh can tell. Painted by the face core's own `raster::render` and written with their words to
//! docs/dev/evidence/wave36-seat/feawarm/frames/; `#[ignore]`.

#[path = "../../../unaos/libs/cad/vugface_core/tests/study_common/mod.rs"]
mod study_common;

use study_common::*;
use vugface_core::study;

fn evidence() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/dev/evidence/wave36-seat/feawarm")
}

fn shot(f: &F, name: &str, keys: &str) -> String {
    let fr = f.frame();
    let png = pixel_core::png::encode::encode_rgba(fr.width, fr.height, &fr.rgba).expect("png");
    std::fs::write(evidence().join(format!("frames/{name}.png")), png).expect("write png");
    let mut words = format!("{name}: {}x{}\nkeys: {keys}\n\n", fr.width, fr.height);
    let x0 = study::panel_x0(fr.width);
    let mut runs = study::layout(&f.v).runs;
    runs.sort_by(|a, b| (a.x >= x0).cmp(&(b.x >= x0)).then(a.y.total_cmp(&b.y)));
    for r in &runs {
        words.push_str(&format!("{}{}\n", if r.x >= x0 { "[panel] " } else { "" }, r.text));
    }
    if let Some(s) = &f.v.study.shown {
        words.push_str("\nevery line of the result:\n");
        study::result_lines(&f.v, s).iter().for_each(|x| words.push_str(&format!("{x}\n")));
    }
    f.status().iter().for_each(|x| words.push_str(&format!("[status] {x}\n")));
    std::fs::write(evidence().join(format!("frames/{name}.txt")), &words).expect("write words");
    words
}

fn studied(text: &str) -> F {
    let mut f = open_at(text, (1280, 800));
    f.v.study.limits = vug_view::study::STUDY_LIMITS;
    f.keys(&["x", "r"]);
    f.run_here();
    f
}

/// feabolt's bracket, with each `(from, to)` of its text changed.
fn bracket(change: &[(&str, &str)]) -> F {
    let mut text = std::fs::read_to_string(evidence().join("../feabolt/parts/hold-down-bracket.vug")).expect("the part");
    for (a, b) in change {
        assert!(text.contains(a), "{a}");
        text = text.replace(a, b);
    }
    studied(&text)
}

#[test]
#[ignore = "seconds: writes a frame"]
fn frame_a_bar_free_to_grow() {
    let text = kind_bar(40.0, 5.0, "", "support c0 study=t1 kind=point at=[0 0 0] axes=[x y z]\nsupport c1 study=t1 kind=point at=[10 0 0] axes=[y z]\nsupport c2 study=t1 kind=point at=[0 10 0] axes=[z]\nload heat study=t1 temperature=100\n");
    let w = shot(&studied(&text), "01-free-to-grow", "x, r on a steel bar 10 x 10 x 40 held at three corners so that it can grow every way, 100 K warmer");
    assert!(w.contains("nothing holds it back, and so it holds no stress to judge") && w.contains("NO STRESS TO SPEAK OF"), "{w}");
}

#[test]
#[ignore = "seconds: writes a frame"]
fn frame_a_warm_fit_gripped_whatever_it_takes() {
    let text = std::fs::read_to_string(evidence().join("../feamulti/parts/press-fit.vug")).expect("the part") + "load warm study=t1 temperature=60\n";
    let w = shot(&studied(&text), "02-gripped-and-warmed", "x, r on feamulti's press-fit.vug (steel in aluminium), 60 K warmer, its contact as it was: nothing written of friction");
    assert!(w.contains("GRIPSUNLIKE") || w.contains("GripsUnlike"), "{w}");
}

#[test]
#[ignore = "about three minutes: the bracket's lift coming and going, its bolt loose"]
fn frames_a_bracket_that_may_creep() {
    let swings = |force: &'static str| [("study t1 of=[stud bracket] h=12 quarter=3", "study t1 of=[stud bracket] h=12 quarter=3 cycle=zero-to-max"), ("force=[0 300 0] step=2", "force=[0 0 -0.001] step=2"), ("preload=4000", force)];
    const PART: &str = "feabolt's hold-down-bracket.vug, nothing pulling it along, its 3000 N lift coming and going";
    let mut f = bracket(&swings("preload=700"));
    let w = shot(&f, "03-may-creep", &format!("x, r on {PART}, its bolt tightened to 700 N"));
    println!("{w}");
    assert!(w.contains("contact c1: whether it creeps cannot be told on this mesh") && w.contains("after 100 rounds that could be its whole stroke"));
    assert!(w.lines().filter(|l| l.contains(": factor ") && l.contains("borne for")).all(|l| l.contains("this holds for 100 rounds only")));
    for i in 2..5 {
        f.key("Page_Down");
        shot(&f, &format!("03-may-creep-page-{i}"), "PageDown");
    }
    let w = shot(&bracket(&swings("preload=400")), "04-works-itself-loose", &format!("x, r on {PART}, its bolt tightened to 400 N"));
    assert!(w.contains("SwingNotSettled") && w.contains("a coarse mesh alone can make so small a part of that"), "{w}");
}
