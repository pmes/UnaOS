// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! FEA-BOLT (SR1842, SR1843), THE WORKED PART: a bracket held down by one bolt, pulled along by a steady load and lifted by one that comes and
//! goes. THE FRAMES, painted by the face core's own `raster::render` and written with their words to
//! docs/dev/evidence/wave36-seat/feabolt/frames/; `#[ignore]`. Each figure is held against the joint diagram worked out by hand here.

#[path = "../../../unaos/libs/cad/vugface_core/tests/study_common/mod.rs"]
mod study_common;

use study_common::*;
use vugface_core::study;

fn evidence() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/dev/evidence/wave36-seat/feabolt")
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

/// The bracket, with each `(from, to)` of its text changed.
fn studied(change: &[(&str, &str)]) -> F {
    let mut text = std::fs::read_to_string(evidence().join("parts/hold-down-bracket.vug")).expect("the part");
    for (a, b) in change {
        assert!(text.contains(a), "{a}");
        text = text.replace(a, b);
    }
    let mut f = open_at(&text, (1280, 800));
    f.v.study.limits = vug_view::study::STUDY_LIMITS;
    f.keys(&["x", "r"]);
    f.run_here();
    f
}

fn bolt(f: &F) -> (Vec<f64>, Option<f64>) {
    let s = &f.v.study.shown.as_ref().unwrap_or_else(|| panic!("{:?}", f.status())).solved;
    let b = &s.joint.as_ref().unwrap().bolts[0].answer;
    (b.forces.clone(), b.other)
}

/// The swing of the stress where the bolt lasts least, MPa.
fn stress_swing(f: &F) -> f64 {
    let s = &f.v.study.shown.as_ref().unwrap().solved;
    let i = s.bodies.iter().position(|b| b.of == "stud").unwrap();
    let w = &s.swing[i];
    w.read(w.only.unwrap()).as_ref().unwrap().as_ref().unwrap().fatigue.amplitude
}

const HALF: &str = "force=[0 0 1500]";
const PART: &str = "parts/hold-down-bracket.vug (a steel bracket under one 6 mm bolt tightened to 4000 N, pulled along by 300 N, then lifted by 3000 N, friction 0.2)";

#[test]
#[ignore = "about a minute: a bolted bracket tightened, pulled along, lifted, and lifted until it opens"]
fn frames_a_bracket_held_down() {
    let f = studied(&[]);
    let w = shot(&f, "01-tightened-pulled-lifted", &format!("x, r on {PART}"));
    println!("{w}");
    let (n, _) = bolt(&f);
    let less = bolt(&studied(&[(HALF, "force=[0 0 750]")])).0;
    // The joint diagram: while shut the bolt takes the same share of any lift, and the rest comes off the clamp under the bracket.
    let share = [(less[2] - less[1]) / 1500.0, (n[2] - n[1]) / 3000.0];
    println!("share {share:?}, opens at {:.0} N", n[1] / (1.0 - share[1]));
    assert!((share[0] / share[1] - 1.0).abs() < 0.05 && share[1] < 0.1);
    // Lifted past that: open, the bolt carries the whole lift.
    let f = studied(&[(HALF, "force=[0 0 2500]")]);
    let w = shot(&f, "02-lifted-until-it-opens", "the same lifted by 5000 N");
    println!("{w}");
    assert!(w.contains("OPENED AT ONE OF THE TWO ENDS") || w.contains("OPENED at one of the two ends"));
    let open = bolt(&f).0[2];
    assert!((open - 5000.0).abs() < 1e-3 && 5000.0 > n[1] / (1.0 - share[1]));
}

#[test]
#[ignore = "about a minute: the same bracket, its lift coming and going, its bolt tight and loose"]
fn frames_a_bracket_whose_load_swings() {
    let swings = ("study t1 of=[stud bracket] h=12 quarter=3", "study t1 of=[stud bracket] h=12 quarter=3 cycle=zero-to-max");
    let mut f = studied(&[swings]);
    let w = shot(&f, "03-swinging-tight", "the same as 01 with the lift put on and taken off for ever (cycle=zero-to-max)");
    println!("{w}");
    let (n, off) = bolt(&f);
    let tight = (n[2] - off.unwrap(), stress_swing(&f));
    let page = |f: &mut F, name: &str| {
        for i in 0..2 {
            f.key("Page_Down");
            shot(f, &format!("{name}-page-{}", i + 2), "PageDown");
        }
    };
    page(&mut f, "03-swinging-tight");
    let mut f = studied(&[swings, ("preload=4000", "preload=400"), ("force=[0 300 0] step=2", "force=[0 0 -0.001] step=2")]);
    let w = shot(&f, "04-swinging-loose", "the same with the bolt tightened to 400 N only, and no pull along");
    println!("{w}");
    let (n, off) = bolt(&f);
    let loose = (n[2] - off.unwrap(), stress_swing(&f));
    println!("of a lift of 3000 N the bolt feels {tight:?} tight, {loose:?} loose");
    // By hand: loose, it opens, so the bolt carries all 3000 N, down from which it goes back to near what it was tightened to.
    assert!((n[2] - 3000.0).abs() < 0.01 && tight.0 < 0.1 * loose.0 && tight.1 < 0.2 * loose.1);
    page(&mut f, "04-swinging-loose");
}

#[test]
#[ignore = "about half a minute: the bracket pulled along harder than friction holds"]
fn frames_a_bracket_that_slides() {
    let f = studied(&[("preload=4000", "preload=400"), ("force=[0 300 0]", "force=[0 600 0]")]);
    let w = shot(&f, "05-pulled-past-its-friction", "the same as 01 with the bolt tightened to 400 N only and pulled along by 600 N");
    println!("{w}\n{:?}", f.status());
    assert!(f.v.study.shown.is_none());
}

/// FEA-WARMING-ASKED (SR1847): the last question of the study's row, on the heat sink of feacoulomb's parts. Nothing is solved.
#[test]
#[ignore = "writes a frame"]
fn frames_the_time_of_a_heat_study_is_asked() {
    let text = std::fs::read_to_string(evidence().join("../feacoulomb/parts/chip-and-sink.vug")).unwrap();
    let mut f = open_at(&text, (1280, 800));
    f.key("x");
    f.row_to("study");
    f.keys(&["Return", "Return", "Return", "Return", "Return"]);
    f.typed("60");
    let w = shot(&f, "06-the-time-is-asked", "x, Enter on the study's row, Enter past the element size, the segments, the kind and its modes, then 60");
    assert!(w.contains("HOW ITS HEAT STANDS AFTER"), "{w}");
    f.key("Return");
    assert!(f.text().contains(" time=60"));
}

/// FEA-COULOMB-EDGE (SR1796): a shaft with a shoulder, shrunk in a hub and turned: held, and turned too hard.
#[test]
#[ignore = "about two minutes: a shaft with a shoulder, turned until it slips"]
fn frames_a_shouldered_shaft_is_turned() {
    let text = std::fs::read_to_string(evidence().join("parts/shouldered-shaft.vug")).unwrap();
    for (name, moment, keys) in [
        ("07-shoulder-held", "20000", "x, r on parts/shouldered-shaft.vug (a steel shaft with a shoulder, shrunk 0.02 mm into an aluminium hub, friction 0.15, turned by 20 N m)"),
        ("08-shoulder-slips", "30000", "the same turned by 30 N m"),
    ] {
        let mut f = open_at(&text.replace("moment=[0 0 20000]", &format!("moment=[0 0 {moment}]")), (1280, 800));
        f.v.study.limits = vug_view::study::STUDY_LIMITS;
        f.keys(&["x", "r"]);
        f.run_here();
        let w = shot(&f, name, keys);
        println!("{w}");
        match f.v.study.shown.as_ref() {
            Some(s) => {
                let c = &s.solved.contacts[0].answer;
                let hand: f64 = 0.15 * c.corners.iter().map(|c| c.pressure.unwrap() * c.area * c.at.x.hypot(c.at.y)).sum::<f64>();
                println!("by hand both faces hold {hand:.0} N mm where they press now");
                assert!(moment == "20000" && hand > 20000.0);
            }
            None => assert!(moment == "30000" && w.contains("ASK ABOUT")),
        }
    }
}
