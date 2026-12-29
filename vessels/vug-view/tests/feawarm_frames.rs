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

/// MATERIAL-BOLTS (SR1912): the bracket's stud of class 8.8, beside the soft steel's: the same stresses to the digit, for a bolt steel is no stiffer, and
/// its own strengths by the sums an engineer does.
#[test]
#[ignore = "about two minutes: the bracket's lift coming and going, under two studs"]
fn frames_a_bracket_under_an_8_8_stud() {
    let swings = [("study t1 of=[stud bracket] h=12 quarter=3", "study t1 of=[stud bracket] h=12 quarter=3 cycle=zero-to-max"), ("force=[0 300 0] step=2", "force=[0 0 -0.001] step=2")];
    let hard = [&swings[..], &[("material m1 of=stud lib=steel-s235", "material m1 of=stud lib=bolt-8-8")]].concat();
    // Of the thread and of the fillet under the head: the highest stress, its swing and mean, the factors in fatigue and against yield.
    let notches = |f: &F| -> Vec<[f64; 5]> {
        let s = &f.v.study.shown.as_ref().unwrap_or_else(|| panic!("{:?}", f.status())).solved;
        let n = s.joint.as_ref().unwrap().bolts[0].notches.as_ref().unwrap();
        n.iter().map(|n| [n.highest, n.amplitude, n.mean, n.fatigue.as_ref().unwrap().as_ref().unwrap().factor.unwrap(), n.against_yield.unwrap()]).collect()
    };
    let soft = notches(&bracket(&swings));
    let mut f = bracket(&hard);
    let w = shot(&f, "05-an-8.8-stud", "x, r on feabolt's hold-down-bracket.vug, nothing pulling it along, its lift coming and going, its stud a bolt of class 8.8");
    println!("{w}");
    for ((what, kf), (s, h)) in [("thread", 3.8), ("head", 2.3)].into_iter().zip(soft.iter().zip(notches(&f))) {
        assert!((0..3).all(|i| (s[i] - h[i]).abs() < 1e-9 * s[0]), "{what}: {s:?} {h:?}");
        let hand = 1.0 / (kf * h[1] / 400.0 + h[2] / 800.0);
        println!("{what}: {:.3} MPa at the most, {:.3} about {:.3}: factor {:.4} in fatigue, {hand:.4} by hand (soft steel {:.4}), {:.4} against yield (soft steel {:.4})", h[0], h[1], h[2], h[3], s[3], h[4], s[4]);
        assert!((h[3] / hand - 1.0).abs() < 1e-9 && (h[4] / (640.0 / h[0]) - 1.0).abs() < 1e-9);
    }
    assert!(w.contains("against 400.0 MPa borne for 1e6 cycles (bolt-8-8") && w.contains("stud: what it bears swinging is taken as half its ultimate: a rule of thumb for polished steel bars"), "{w}");
    for i in 2..5 {
        f.key("Page_Down");
        shot(&f, &format!("05-an-8.8-stud-page-{i}"), "PageDown");
    }
}
