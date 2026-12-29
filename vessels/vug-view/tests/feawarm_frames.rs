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

/// MATERIAL-HOT (SR1913): an aluminium block on a steel plate kept hot: each judged by what is left of its strength at its own warmest place; hotter than
/// its table goes, by nothing.
#[test]
#[ignore = "seconds: writes two frames"]
fn frames_a_hot_plate_under_an_aluminium_block() {
    let sq = |s: &str, z: f64| {
        format!(
            "sketch {s} o=[0 0 {z}] z=[0 0 1] x=[1 0 0]\npoint {s}a sketch={s} x=0 y=0\npoint {s}b sketch={s} x=20 y=0\npoint {s}c sketch={s} x=20 y=10\n\
             point {s}d sketch={s} x=0 y=10\nline {s}1 sketch={s} a={s}a b={s}b\nline {s}2 sketch={s} a={s}b b={s}c\nline {s}3 sketch={s} a={s}c b={s}d\nline {s}4 sketch={s} a={s}d b={s}a\n"
        )
    };
    let text = |hot: f64| {
        format!(
            "vug-doc version=1 lin=1e-6 ang=1e-9\n{}{}extrude plate sketch=p outer=p1 dir=[0 0 1] length=6\nextrude block sketch=q outer=q1 dir=[0 0 1] length=14\n\
             material m1 of=plate lib=steel-s235\nmaterial m2 of=block lib=al-6061-t6\nstudy t1 of=[plate block] h=3\nsupport foot study=t1 kind=roller face=[extrude cap_start 0 0] body=plate\n\
             support a study=t1 kind=point at=[0 0 0] axes=[x y]\nsupport b study=t1 kind=point at=[20 0 0] axes=[y]\nsupport c study=t1 kind=point at=[0 0 20] axes=[x y]\nsupport d study=t1 kind=point at=[20 0 20] axes=[y]\n\
             contact c1 study=t1 of=[plate block] kind=slide conductance=20000\nload down study=t1 face=[extrude cap_end 0 0] force=[0 0 -9000] body=block\nheat hot study=t1 face=[extrude cap_start 0 0] held={hot} body=plate\n\
             heat cool study=t1 face=[extrude cap_end 0 0] film=2000 air=0 body=block\n",
            sq("p", 0.0),
            sq("q", 6.0)
        )
    };
    for (name, hot, wants) in [
        ("06-a-hot-plate", 230.0, ["plate is 250.0 C at its warmest", "71.0 % of the strength of steel-s235 is left there, 166.8 MPa"]),
        ("07-hotter-than-its-table", 400.0, ["block: no factor of safety is given: how strong al-6061-t6 is at ", "is not known here, only to 300 C"]),
    ] {
        let mut f = studied(&text(hot));
        let w = shot(&f, name, &format!("x, r on a steel plate kept {hot} K warm under an aluminium block pressed on it by 9000 N, free to slide, and cooled at its top"));
        println!("{w}");
        assert!(wants.iter().all(|x| w.contains(x)), "{wants:?}");
        f.key("Page_Down");
        shot(&f, &format!("{name}-page-2"), "PageDown");
    }
}

/// What an engineer reads of the warm bracket.
struct Warm {
    /// The stud's pull after each step, and with the lift off again; its bending where that is most (N mm).
    pulls: Vec<f64>,
    other: f64,
    bend: f64,
    /// Of the thread and under the head: the highest stress, its swing, its mean, the factors in fatigue and against yield.
    notches: Vec<[f64; 5]>,
    /// The grip's two ends (N); how far out from the stud's axis it is pressed, on average (mm); the highest pressure.
    ends: [f64; 2],
    out: f64,
    hardest: f64,
    /// The mean warmth of the shank and of the pads (K), the warmest of the stud, the heat that goes through (W).
    shank: f64,
    pads: f64,
    warmest: f64,
    watts: [f64; 2],
}

fn warm_bracket(change: &[(&str, &str)]) -> (F, Warm) {
    let mut text = std::fs::read_to_string(evidence().join("parts/warm-bracket.vug")).expect("the part");
    for (a, b) in change {
        assert!(text.contains(a), "{a}");
        text = text.replace(a, b);
    }
    let f = studied(&text);
    let s = &f.v.study.shown.as_ref().unwrap_or_else(|| panic!("{:?}", f.status())).solved;
    let (j, c, h) = (s.joint.as_ref().unwrap(), &s.contacts[0].answer, s.heat.as_ref().unwrap());
    let b = &j.bolts[0];
    let mean = |body: usize, on: &dyn Fn(f64, f64) -> bool| {
        let (m, first) = (&s.bodies[body].mesh, if body == 0 { 0 } else { s.bodies[0].mesh.nodes.len() });
        let t: Vec<f64> = m.nodes.iter().enumerate().filter(|(_, p)| (0.0..=12.0).contains(&p.z) && on(p.x, p.y)).map(|(i, _)| h.drawn[first + i]).collect();
        t.iter().sum::<f64>() / t.len() as f64
    };
    let sections = b.answer.shank.as_ref().unwrap();
    let last = &j.steps[2][0];
    let press: Vec<(f64, f64)> = c.corners.iter().map(|k| (k.at.x.abs(), k.pressure.unwrap_or(0.0) * k.area)).collect();
    let w = Warm {
        pulls: b.answer.forces.clone(),
        other: b.answer.other.unwrap(),
        bend: sections[0].iter().map(|x| x.bend.mag()).fold(0.0, f64::max),
        notches: b.notches.as_ref().unwrap().iter().map(|n| [n.highest, n.amplitude, n.mean, n.fatigue.as_ref().unwrap().as_ref().unwrap().factor.unwrap(), n.against_yield.unwrap()]).collect(),
        ends: [last.force - last.back, last.back],
        out: press.iter().map(|x| x.0 * x.1).sum::<f64>() / press.iter().map(|x| x.1).sum::<f64>(),
        hardest: c.highest().unwrap().0,
        shank: mean(0, &|x, y| x.hypot(y) < 3.001),
        pads: mean(1, &|x, y| x.abs() > 6.999 && y.abs() < 5.001),
        warmest: s.judged[0].warmth[1],
        watts: [h.temperatures.into[0], h.temperatures.into[1]],
    };
    (f, w)
}

/// THE WORKED PART (SR1976): feabolt's bracket made of 6061-T6 on a stud of class 8.8: tightened, one end kept 80 K warm and the other cooled, then lifted by
/// 3000 N for ever. Every figure a person leans on held to a sum by hand; the rest is named in docs/dev/evidence/wave36-seat/feawarm/sr1976.md.
#[test]
#[ignore = "release: about 7 minutes, three times the bracket's lift coming and going"]
fn frames_the_warm_bracket_worked_through() {
    let held = |what: &str, got: f64, hand: f64, off: f64| {
        println!("BY HAND {what}: {got:.4}, {hand:.4} by hand ({:+.2} %)", 100.0 * (got / hand - 1.0));
        assert!((got / hand - 1.0).abs() <= off, "{what}");
    };
    let (mut f, w) = warm_bracket(&[]);
    let words = shot(&f, "08-the-warm-bracket", "x, r on parts/warm-bracket.vug: feabolt's bracket of 6061-T6 on an M6 stud of class 8.8 tightened to 4000 N, one end kept 80 K warm, the other cooled (2000 W/(m2 K)), a 3000 N lift coming and going, friction 0.2");
    println!("{words}");
    for i in 2..6 {
        f.key("Page_Down");
        shot(&f, &format!("08-the-warm-bracket-page-{i}"), "PageDown");
    }
    // THE HEAT: through 15 mm of plate, two pads side by side, 15 mm of plate, and off the cold face; a little more is lost where it squeezes into the pads.
    held("what goes in comes out, W", w.watts[0], -w.watts[1], 1e-9);
    let k = 0.167;
    held("the heat, W", w.watts[0], 80.0 / (2.0 * 15.0 / (k * 28.0 * 8.0) + 10.0 / (k * 2.0 * 7.0 * 12.0) + 1.0 / (2000e-6 * 28.0 * 8.0)), 0.08);
    // THE PULL. Tightened; warmed: 12 mm of aluminium grows more than 12 mm of steel, against the give of the shank (20 mm between foot and bar), of the
    // pads, and of the foot and the bar: beams 10 deep, 6 thick across the slot (7 mm either way) and 10 beyond it, pulled at evenly over the shank's 6 mm
    // and held where the pads press. Their give by the energy of the bending and of the shear, summed over a thousandth of half the span at a time.
    held("the stud tightened, N", w.pulls[0], 4000.0, 1e-9);
    let (e, g, area) = (210_000.0, 210_000.0 / 2.6, core::f64::consts::PI * 9.0);
    let grows = 12.0 * (23.6e-6 * w.pads - 12e-6 * w.shank);
    let beam = |out: f64| {
        let step = out / 1000.0;
        (0..1000).map(|i| (i as f64 + 0.5) * step).map(|x| {
            let thick: f64 = if x < 7.0 { 6.0 } else { 10.0 };
            let bends = if x < 3.0 { 0.5 * (out - 3.0) + (9.0 - x * x) / 12.0 } else { 0.5 * (out - x) };
            let shears = if x < 3.0 { x / 6.0 } else { 0.5 };
            2.0 * step * (bends * bends * 12.0 / (e * 10.0 * thick.powi(3)) + 1.2 * shears * shears / (g * 10.0 * thick))
        }).sum::<f64>()
    };
    let by = |out: f64| grows / (20.0 / (e * area) + 12.0 / (68_900.0 * 140.0) + 2.0 * beam(out));
    println!("pads {:.2} K, shank {:.2} K, {:.5} mm more; pressed {:.2} mm out; pressed at the pads' inner edges {:.0} N, at their middles {:.0} N", w.pads, w.shank, grows, w.out, by(7.0), by(10.5));
    let more = w.pulls[1] - w.pulls[0];
    assert!((by(10.5)..by(7.0)).contains(&more), "{more}");
    held("what the warmth adds to its pull, N", more, by(w.out), 0.2);
    // THE LIFT: the two ends of the grip differ by it.
    held("top of the grip less its foot, N", (w.ends[0] - w.ends[1]).abs(), 3000.0, 1e-3);
    // WHAT IS LEFT of 8.8 at its warmest, straight between 1 at 20 C and 0.968 at 100.
    let left = 1.0 - 0.032 * w.warmest / 80.0;
    // THE THREAD: the pull and the bending on 20.12 mm2; Goodman's line with 3.8 times what swings, and 2.3 under the head.
    let d: f64 = 6.0 - 0.9382;
    let at = |d: f64| w.pulls[2] / (core::f64::consts::PI / 4.0 * d * d) + 32.0 * w.bend / (core::f64::consts::PI * d * d * d);
    for (n, (what, d, kf)) in w.notches.iter().zip([("in the thread", d, 3.8), ("under the head", 6.0, 2.3)]) {
        held(&format!("the most {what}, MPa"), n[0], at(d), 1e-3);
        held(&format!("factor against yield {what}"), n[4], left * 640.0 / at(d), 1e-3);
        held(&format!("factor in fatigue {what}"), n[3], left / (kf * n[1] / 400.0 + n[2] / 800.0), 1e-9);
    }
    // The preload once warm, before any lift, against what is left in the thread.
    println!("warmed and not lifted: {:.1} MPa in the thread, {:.3} against yield", w.pulls[1] / 20.123, left * 640.0 / (w.pulls[1] / 20.123));
    // BESIDE ANOTHER RUN: half the lift, the same share of it in the stud.
    let half = warm_bracket(&[("force=[0 0 1500]", "force=[0 0 750]")]).1;
    held("the stud's share of the lift", (w.pulls[2] - w.other) / 3000.0, (half.pulls[2] - half.other) / 1500.0, 0.02);
    // A STUD OF SOFT STEEL, everything else as it is: the same stresses, and its thread yields.
    let (mut f, s) = warm_bracket(&[("lib=bolt-8-8", "lib=steel-s235")]);
    let words = shot(&f, "09-the-same-on-a-soft-stud", "the same, its stud of s235");
    f.key("Page_Down");
    shot(&f, "09-the-same-on-a-soft-stud-page-2", "PageDown");
    held("a soft stud's thread, MPa", s.notches[0][0], w.notches[0][0], 1e-9);
    held("and its factor against yield", s.notches[0][4], 235.0 / w.notches[0][0], 1e-9);
    assert!(s.notches[0][4] < 1.0 && words.contains("0.8561 against yield"), "{words}");
    println!("hardest pressed {:.1} MPa", w.hardest);
}

/// The same with four elements round each quarter of the shank for three: what still moves with the mesh.
#[test]
#[ignore = "release: the warm bracket on a finer mesh"]
fn the_warm_bracket_on_a_finer_mesh() {
    let of = |change: &[(&str, &str)]| {
        let (f, w) = warm_bracket(change);
        let s = &f.v.study.shown.as_ref().unwrap().solved;
        println!("{} degrees of freedom", s.result.cost.dofs);
        let shank = s.bodies[0].answer.settled.as_ref().unwrap().worst.von_mises;
        (w, shank)
    };
    let ((a, x), (b, y)) = (of(&[]), of(&[("quarter=3", "quarter=4")]));
    let rows = [("warmed, N", a.pulls[1], b.pulls[1]), ("lifted, N", a.pulls[2], b.pulls[2]), ("the thread, MPa", a.notches[0][0], b.notches[0][0]), ("its factor in fatigue", a.notches[0][3], b.notches[0][3]), ("the heat, W", a.watts[0], b.watts[0]), ("the shank's highest, MPa", x, y), ("the hardest pressed, MPa", a.hardest, b.hardest)];
    for (what, a, b) in rows {
        println!("BESIDE {what}: {a:.3}, finer {b:.3} ({:+.2} %)", 100.0 * (b / a - 1.0));
    }
    // What the thread is judged by does not hang on the mesh.
    assert!(rows[..5].iter().all(|(_, a, b)| (b / a - 1.0).abs() < 0.03));
}
