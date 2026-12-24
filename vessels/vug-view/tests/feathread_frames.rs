// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! FEATHREAD (SR1901 and after): feabolt's bracket again, and what became of its figures. THE FRAMES, painted by the face core's own
//! `raster::render` and written with their words to docs/dev/evidence/wave36-seat/feathread/frames/; `#[ignore]`.

#[path = "../../../unaos/libs/cad/vugface_core/tests/study_common/mod.rs"]
mod study_common;

use study_common::*;
use vugface_core::study;

fn evidence() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/dev/evidence/wave36-seat/feathread")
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
    let mut text = std::fs::read_to_string(evidence().join("../feabolt/parts/hold-down-bracket.vug")).expect("the part");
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

/// Goodman's factor in the bolt's thread, under its head and in its plain shank; and its thread's against yield.
fn factors(f: &F) -> [f64; 4] {
    let s = &f.v.study.shown.as_ref().unwrap().solved;
    let i = s.bodies.iter().position(|b| b.of == "stud").unwrap();
    let n = s.joint.as_ref().unwrap().bolts[0].notches.as_ref().unwrap();
    let of = |i: usize| n[i].fatigue.as_ref().unwrap().as_ref().unwrap().factor.unwrap();
    let w = &s.swing[i];
    [of(0), of(1), w.read(w.only.unwrap()).as_ref().unwrap().as_ref().unwrap().fatigue.factor.unwrap(), n[0].against_yield.unwrap()]
}

const PART: &str = "feabolt's hold-down-bracket.vug (a steel bracket under one 6 mm bolt tightened to 4000 N, pulled along by 300 N, then lifted by 3000 N, friction 0.2)";

#[test]
#[ignore = "about two minutes: the bracket's lift coming and going, its bolt tight and loose"]
fn frames_a_bracket_whose_load_swings() {
    let swings = ("study t1 of=[stud bracket] h=12 quarter=3", "study t1 of=[stud bracket] h=12 quarter=3 cycle=zero-to-max");
    let loose = [swings, ("preload=4000", "preload=1500"), ("force=[0 300 0] step=2", "force=[0 0 -0.001] step=2")];
    let quiet = [swings, ("force=[0 300 0] step=2", "force=[0 0 -0.001] step=2")];
    let mut got = Vec::new();
    for (name, change, keys) in [
        ("01-swinging-tight", &loose[..1], "with the lift put on and taken off for ever (cycle=zero-to-max)"),
        ("02-swinging-loose", &loose[..], "the same, the bolt tightened to 1500 N only, and no pull along"),
        ("04-swinging-tight-not-pushed", &quiet[..], "the same as 01 and no pull along"),
    ] {
        let mut f = studied(change);
        println!("{}", shot(&f, name, &format!("x, r on {PART}, {keys}")));
        let (n, off) = bolt(&f);
        got.push((n[2], off.unwrap(), stress_swing(&f), factors(&f)));
        for i in 2..4 {
            f.key("Page_Down");
            shot(&f, &format!("{name}-page-{i}"), "PageDown");
        }
    }
    println!("the bolt from and to, its shank's swing, and its factors in fatigue: thread, head, shank; and its thread against yield: {got:?}");
    // Why bolts are tightened (SR1902): nothing pushing either, the tight thread outlasts the loose one, though its plain shank says the opposite.
    let (loose, tight) = (&got[1].3, &got[2].3);
    assert!(tight[0] > 1.3 * loose[0] && tight[2] < loose[2], "{tight:?} {loose:?}");
    // At 400 N, as feabolt had it, the bracket creeps on over the stud each time the lift comes and goes: no life is given (SR1901).
    let f = studied(&[swings, ("preload=4000", "preload=400"), ("force=[0 300 0] step=2", "force=[0 0 -0.001] step=2")]);
    let w = shot(&f, "03-works-itself-loose", &format!("x, r on {PART}, the lift put on and taken off for ever, the bolt tightened to 400 N only, and no pull along"));
    println!("{w}");
    assert!(f.v.study.shown.is_none() && w.contains("LOOSE: EACH TIME THE LOAD COMES AND GOES"));
}

/// FEA-JOINT-HEAT (SR1904): a hot plate under a block that is tipped: the heat goes through where it presses, and nowhere else.
#[test]
#[ignore = "seconds: writes two frames"]
fn frames_heat_through_a_joint_that_half_opens() {
    let sq = |s: &str, z: f64| {
        format!(
            "sketch {s} o=[0 0 {z}] z=[0 0 1] x=[1 0 0]\npoint {s}a sketch={s} x=0 y=0\npoint {s}b sketch={s} x=20 y=0\npoint {s}c sketch={s} x=20 y=10\n\
             point {s}d sketch={s} x=0 y=10\nline {s}1 sketch={s} a={s}a b={s}b\nline {s}2 sketch={s} a={s}b b={s}c\nline {s}3 sketch={s} a={s}c b={s}d\nline {s}4 sketch={s} a={s}d b={s}a\n"
        )
    };
    let text = |tip: f64| {
        format!(
            "vug-doc version=1 lin=1e-6 ang=1e-9\n{}{}extrude plate sketch=p outer=p1 dir=[0 0 1] length=6\nextrude block sketch=q outer=q1 dir=[0 0 1] length=14\n\
             material m1 of=plate lib=steel-s235\nmaterial m2 of=block lib=al-6061-t6\nstudy t1 of=[plate block] h=3\nsupport foot study=t1 kind=fixed face=[extrude cap_start 0 0] body=plate\n\
             support a study=t1 kind=point at=[0 0 20] axes=[x y]\nsupport b study=t1 kind=point at=[0 10 20] axes=[x]\n\
             load down study=t1 face=[extrude cap_end 0 0] force=[0 0 -2000] body=block\nload tip study=t1 face=[extrude cap_end 0 0] moment=[0 {tip} 0] body=block\n\
             contact c1 study=t1 of=[plate block] kind=slide conductance=5000 at=10\nheat hot study=t1 face=[extrude cap_start 0 0] held=60 body=plate\nheat cool study=t1 face=[extrude cap_end 0 0] film=2000 air=0 body=block\n",
            sq("p", 0.0),
            sq("q", 6.0)
        )
    };
    let mut watts = Vec::new();
    for (name, tip) in [("05-heat-through-a-pressed-joint", 0.0), ("06-heat-through-a-half-open-joint", 13000.0)] {
        let mut f = open_at(&text(tip), (1280, 800));
        f.v.study.limits = vug_view::study::STUDY_LIMITS;
        f.keys(&["x", "r"]);
        f.run_here();
        let w = shot(&f, name, "x, r on a steel plate kept 60 K warm under an aluminium block pressed on it by 2000 N, tipped by 0 or 13 N m");
        println!("{w}");
        let s = &f.v.study.shown.as_ref().unwrap_or_else(|| panic!("{:?}", f.status())).solved;
        let j = &s.heat.as_ref().unwrap().temperatures.joints[0];
        watts.push((j.watts, j.follows.unwrap()));
    }
    println!("{watts:?}");
    assert!(watts[1].0 < watts[0].0 && (12.5..13.39).contains(&watts[0].0) && watts[0].1[2] < 0.1 && watts[1].1[2] > 0.4);
}

/// FEA-BOLT-HEAT (SR1905): feabolt's bracket made of aluminium on its steel bolt, lifted and let down for ever: as it was tightened, and 60 K colder.
#[test]
#[ignore = "about two minutes: the bracket's lift coming and going, twice"]
fn frames_an_aluminium_bracket_in_the_cold() {
    let side = "load side study=t1 face=[operand 0 [operand 0 [operand 1 [swept extrude nearl6]]]] force=[0 300 0] step=2 body=bracket";
    // Free to shrink on its floor: a foot fixed all over holds the cold bolt out of its own size and stresses it.
    let foot = "support floor study=t1 kind=fixed face=[operand 0 [operand 0 [swept extrude hl0]]] body=stud";
    let free = foot.replace("fixed", "roller") + "\nsupport a study=t1 kind=point at=[-14 5 -10] axes=[x y]\nsupport b study=t1 kind=point at=[14 5 -10] axes=[y]";
    let light = [(foot, &free[..]), ("study t1 of=[stud bracket] h=12 quarter=3", "study t1 of=[stud bracket] h=12 quarter=3 cycle=zero-to-max"), ("material m2 of=bracket lib=steel-s235", "material m2 of=bracket lib=al-6061-t6")];
    let mut got = Vec::new();
    for (name, change, keys) in [
        ("07-aluminium-on-a-steel-bolt", [(side, ""), ("step=3", "step=2")], "the bracket of aluminium, no pull along, the lift put on and taken off for ever"),
        ("08-the-same-60-K-colder", [(side, "load cold study=t1 temperature=-60 step=2"), ("step=3", "step=3")], "the same, and everything 60 K colder before the lift comes"),
    ] {
        let mut f = studied(&[&light[..], &change[..]].concat());
        println!("{}", shot(&f, name, &format!("x, r on {PART}, {keys}")));
        let (n, off) = bolt(&f);
        got.push((n, off.unwrap(), factors(&f)));
        for i in 2..4 {
            f.key("Page_Down");
            shot(&f, &format!("{name}-page-{i}"), "PageDown");
        }
    }
    println!("the bolt after each step, with the lift off, and its factors: {got:?}");
    // The cold takes some of the clamp away.
    assert!(got[1].0[1] < 0.95 * got[0].0[0]);
}
