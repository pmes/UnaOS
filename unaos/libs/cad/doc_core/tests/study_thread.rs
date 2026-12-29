// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-THREAD (SR1902): where bolts break. The yoke of tests/study_joint.rs, its shank an M6 (3 mm in radius), by the sums an engineer does:
//! * the pull from the joint diagram, the thread's section pi / 4 (6 - 0.9382)^2 = 20.12 mm2 (the tables' 20.1);
//! * the bending by statics: with the joint wide open the bolt is a post held at its head, and a push P across its nut bends it by P times how far away it is.

use doc_core::{Limits, PitchFrom, Solved, StudyFault, StudyOut, Tol, What, read, replay, solve_study, write};
use fea_core::root::{DEEP, Made};
use std::f64::consts::PI;

const PARTS: &str = "vug-doc version=1 lin=1e-6 ang=1e-9\n\
sketch hs o=[0 5 0] z=[0 -1 0] x=[1 0 0]\n\
point hp0 sketch=hs x=-14 y=-10\n\
point hp1 sketch=hs x=14 y=-10\n\
point hp2 sketch=hs x=14 y=0\n\
point hp3 sketch=hs x=7 y=0\n\
point hp4 sketch=hs x=7 y=-4\n\
point hp5 sketch=hs x=-7 y=-4\n\
point hp6 sketch=hs x=-7 y=0\n\
point hp7 sketch=hs x=-14 y=0\n\
line hl0 sketch=hs a=hp0 b=hp1\n\
line hl1 sketch=hs a=hp1 b=hp2\n\
line hl2 sketch=hs a=hp2 b=hp3\n\
line hl3 sketch=hs a=hp3 b=hp4\n\
line hl4 sketch=hs a=hp4 b=hp5\n\
line hl5 sketch=hs a=hp5 b=hp6\n\
line hl6 sketch=hs a=hp6 b=hp7\n\
line hl7 sketch=hs a=hp7 b=hp0\n\
extrude head sketch=hs outer=hl0 dir=[0 -1 0] length=10\n\
sketch ns o=[0 5 0] z=[0 -1 0] x=[1 0 0]\n\
point np0 sketch=ns x=-14 y=20\n\
point np1 sketch=ns x=-7 y=20\n\
point np2 sketch=ns x=-7 y=24\n\
point np3 sketch=ns x=7 y=24\n\
point np4 sketch=ns x=7 y=20\n\
point np5 sketch=ns x=14 y=20\n\
point np6 sketch=ns x=14 y=30\n\
point np7 sketch=ns x=-14 y=30\n\
line nl0 sketch=ns a=np0 b=np1\n\
line nl1 sketch=ns a=np1 b=np2\n\
line nl2 sketch=ns a=np2 b=np3\n\
line nl3 sketch=ns a=np3 b=np4\n\
line nl4 sketch=ns a=np4 b=np5\n\
line nl5 sketch=ns a=np5 b=np6\n\
line nl6 sketch=ns a=np6 b=np7\n\
line nl7 sketch=ns a=np7 b=np0\n\
extrude nut sketch=ns outer=nl0 dir=[0 -1 0] length=10\n\
sketch cs o=[0 0 -7.0] z=[0 0 1] x=[1 0 0]\n\
point co sketch=cs x=0 y=0\n\
circle cc sketch=cs centre=co r=3\n\
extrude shank sketch=cs outer=cc dir=[0 0 1] length=34.0\n\
boolean half op=union a=head b=shank\n\
boolean bolt op=union a=half b=nut\n\
sketch lefts o=[0 0 0] z=[0 0 1] x=[1 0 0]\n\
point leftp0 sketch=lefts x=-14 y=-5\n\
point leftp1 sketch=lefts x=-7 y=-5\n\
point leftp2 sketch=lefts x=-7 y=5\n\
point leftp3 sketch=lefts x=-14 y=5\n\
line leftl0 sketch=lefts a=leftp0 b=leftp1\n\
line leftl1 sketch=lefts a=leftp1 b=leftp2\n\
line leftl2 sketch=lefts a=leftp2 b=leftp3\n\
line leftl3 sketch=lefts a=leftp3 b=leftp0\n\
extrude left sketch=lefts outer=leftl0 dir=[0 0 1] length=20\n\
sketch rights o=[0 0 0] z=[0 0 1] x=[1 0 0]\n\
point rightp0 sketch=rights x=7 y=-5\n\
point rightp1 sketch=rights x=14 y=-5\n\
point rightp2 sketch=rights x=14 y=5\n\
point rightp3 sketch=rights x=7 y=5\n\
line rightl0 sketch=rights a=rightp0 b=rightp1\n\
line rightl1 sketch=rights a=rightp1 b=rightp2\n\
line rightl2 sketch=rights a=rightp2 b=rightp3\n\
line rightl3 sketch=rights a=rightp3 b=rightp0\n\
extrude right sketch=rights outer=rightl0 dir=[0 0 1] length=20\n\
material m1 of=bolt lib=steel-s235\n\
material m2 of=left lib=steel-s235\n\
material m3 of=right lib=steel-s235\n\n";

const HELD: &str = "support floor study=t1 kind=fixed face=[operand 0 [operand 0 [swept extrude hl0]]] body=bolt\n";
const TOUCH: &str = "contact c1 study=t1 of=[bolt left] mu=0.2\ncontact c2 study=t1 of=[bolt right] mu=0.2\n";

fn doc(study: &str, rest: &str) -> String {
    format!("{PARTS}study t1 of=[bolt left right] h=14 quarter=2{study}\n{rest}")
}

fn study(text: &str) -> StudyOut {
    let d = read(text).unwrap_or_else(|e| panic!("{e}"));
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    r.studies[0].clone()
}

const LIMITS: Limits = Limits { check_dofs: 0, ..Limits::new(60_000, 1 << 30) };

fn tight(n: f64, more: &str) -> String {
    format!("load tight study=t1 face=[operand 0 [operand 1 [swept extrude cc]]] preload={n}{more} body=bolt\n")
}

fn up(f: [f64; 3]) -> String {
    format!("load up study=t1 face=[operand 1 [swept extrude nl6]] force=[{} {} {}] body=bolt\n", f[0], f[1], f[2])
}

fn solved(head: &str, rest: &str) -> Solved {
    solve_study(&study(&doc(head, rest)), LIMITS, Tol::DEFAULT).unwrap_or_else(|e| panic!("{e}"))
}

fn near(what: &str, got: f64, hand: f64, off: f64) {
    println!("{what}: {got:.5}, by hand {hand:.5} ({:+.3} %)", 100.0 * (got / hand - 1.0));
    assert!((got / hand - 1.0).abs() < off, "{what}");
}

#[test]
fn a_thread_reads_writes_and_replays() {
    for (words, made, said, pitch) in [
        ("", Some(Made::Cut), false, (1.0, PitchFrom::Coarse)),
        (" thread=cut", Some(Made::Cut), true, (1.0, PitchFrom::Coarse)),
        (" thread=rolled pitch=0.75", Some(Made::Rolled), true, (0.75, PitchFrom::Line)),
        (" thread=none", None, true, (1.0, PitchFrom::Coarse)),
    ] {
        let text = write(&read(&doc("", &format!("{HELD}{TOUCH}{}", tight(5000.0, words)))).unwrap());
        assert!(text.contains(&format!("preload=5000{words} body=bolt\n")), "{text}");
        let t = study(&text).bolt_threads[0];
        assert_eq!((t.made, t.said, t.pitch, t.size), (made, said, Some(pitch), Some("M6")), "{words}");
    }
    // A note on the shank says its pitch; the line itself says it louder.
    let noted = |pitch: &str, more: &str| {
        let note = format!("thread n1 on=bolt face=[operand 0 [operand 1 [swept extrude cc]]] std=M6 pitch={pitch}\n");
        format!("{PARTS}{note}study t1 of=[bolt left right] h=14 quarter=2\n{HELD}{TOUCH}{}", tight(5000.0, more))
    };
    let with = |more: &str| study(&noted("0.75", more)).bolt_threads[0];
    assert_eq!((with("").pitch, with("").text()), (Some((0.75, PitchFrom::Note)), "M6 x 0.75".to_string()));
    assert_eq!(with(" pitch=1").pitch, Some((1.0, PitchFrom::Line)));
    // A pitch the size has not, where this and the thread's own rules meet (old -> new: a note of 0.5 was read here): refused at the note.
    let d = read(&noted("0.5", "")).unwrap();
    let said = replay(&d, d.tol).failures[0].to_string();
    println!("{said}");
    assert!(said.contains("M6 has no pitch of 0.5 mm; it has 1 mm (coarse) and 0.75 mm (fine"), "{said}");
    for bad in [" thread=welded", " thread=none pitch=1", " pitch=0", " thread=2"] {
        let e = read(&doc("", &format!("{HELD}{TOUCH}{}", tight(5000.0, bad)))).unwrap_err();
        println!("{e}");
        assert!(matches!(e.what, What::BadValue { .. }), "{bad}");
    }
}

/// A shank of 5.8 mm is no size of the table.
#[test]
fn a_pitch_nobody_knows_is_refused_where_a_thread_is_asked_for() {
    let odd = |more: &str| study(&doc("", &format!("{HELD}{TOUCH}{}{}", tight(5000.0, more), up([0.0, 0.0, 1000.0]))).replace("centre=co r=3", "centre=co r=2.9"));
    let e = solve_study(&odd(" thread=cut"), LIMITS, Tol::DEFAULT).unwrap_err();
    println!("{e}");
    assert!(matches!(&e, StudyFault::Fea { id, said, .. } if id == "tight" && said.contains("bolt: thread= is written on it and nothing says its pitch: its shank is no size of the table (M1.6 to M30); give pitch= in mm, or thread=none")), "{e}");
    let e = solve_study(&odd(" pitch=4"), LIMITS, Tol::DEFAULT).unwrap_err();
    assert!(matches!(&e, StudyFault::Fea { said, .. } if said.contains("too coarse for so thin a shank")), "{e}");
    // Nothing asked: the study is answered, and gives none for the thread.
    let b = &solve_study(&odd(""), LIMITS, Tol::DEFAULT).unwrap().joint.unwrap().bolts[0];
    assert!(b.notches.is_none() && b.thread.pitch.is_none() && b.answer.shank.is_some());
    assert_eq!(odd(" pitch=0.8").bolt_threads[0].text(), "5.8 mm x 0.8");
}

/// THE PRELOAD ALONE, in the thread and under the head: F over the section. (The head bends a little, so the shank does.)
#[test]
fn a_thread_tightened() {
    let s = solved("", &format!("{HELD}{TOUCH}{}{}", tight(4000.0, ""), "load tap study=t1 face=[operand 1 [swept extrude nl6]] force=[0 0 0.001] body=bolt\n"));
    let b = &s.joint.as_ref().unwrap().bolts[0];
    let [on, off] = b.answer.shank.as_ref().unwrap();
    assert!(off.is_empty() && on.len() == 5 && b.answer.d == 6.0);
    for x in on {
        near("the pull at a height", x.pull, 4000.0, 1e-6);
    }
    let [t, h] = b.notches.as_ref().unwrap();
    near("the thread's section", t.area, PI / 4.0 * (6.0 - DEEP) * (6.0 - DEEP), 1e-12);
    assert!((t.area - 20.1).abs() < 0.05, "the tables' tensile stress area of an M6");
    let bend = on.iter().map(|x| x.bend.mag()).fold(0.0, f64::max);
    println!("bent by {bend:.3} N mm at the most, pushed across by {:.4} N", on[0].across.mag());
    near("in the thread", t.highest, 4000.0 / 20.123 + 32.0 * bend / (PI * 5.0618f64.powi(3)), 1e-4);
    near("under the head", h.highest, 4000.0 / 28.2743 + 32.0 * bend / (PI * 216.0), 1e-4);
    near("against yield", t.against_yield.unwrap(), 235.0 / t.highest, 1e-12);
    assert!(t.fatigue.is_none() && 32.0 * bend / (PI * 216.0) < 0.1 * h.highest);
}

/// OPEN, AND PUSHED ACROSS: nothing but the bolt holds the nut. The push P goes in at the nut's outer face, z = 30, so a cut at z carries P across and
/// P (30 - z) of bending; the pull is the lift.
#[test]
fn a_bolt_that_holds_a_push_by_itself_is_a_post() {
    let (p, lift) = (40.0, 7000.0);
    let s = solved("", &format!("{HELD}{TOUCH}{}{}", tight(200.0, ""), up([p, 0.0, lift])));
    let b = &s.joint.as_ref().unwrap().bolts[0];
    let on = &b.answer.shank.as_ref().unwrap()[0];
    for x in on {
        println!("z {:.3}", x.at.z);
        near("  pull", x.pull, lift, 1e-6);
        near("  across", x.across.x, p, 1e-5);
        near("  bending", x.bend.mag(), p * (30.0 - x.at.z), 1e-5);
    }
}

/// A THREAD THAT SWINGS, by the sum an engineer does: 1 / n = Kf a / Se + m / Su, a and m the pull's and the bending's over the thread's section, Kf 2.8
/// for a cut thread, 2.2 for a rolled one and 2.1 for the fillet under the head (Shigley, recalled), Se 180 and Su 360 MPa of the steel.
/// WHY BOLTS ARE TIGHTENED: under a load that would open the loose joint the tight thread lasts and the loose one breaks. Under a small one in so soft a
/// steel it is the other way round: what stands in the tight one is the larger part.
#[test]
fn a_thread_that_swings_by_the_sum_on_paper() {
    let go = |n: f64, more: &str, by: f64| solved(" cycle=zero-to-max", &format!("{HELD}{TOUCH}{}{}", tight(n, more), up([0.0, 0.0, by])));
    let mut factors = Vec::new();
    for (n, more, kf, by) in [(5000.0, "", 2.8, 1000.0), (5000.0, " thread=rolled", 2.2, 1000.0), (200.0, "", 2.8, 1000.0), (5000.0, "", 2.8, 4000.0), (200.0, "", 2.8, 4000.0)] {
        let s = go(n, more, by);
        let j = s.joint.as_ref().unwrap();
        let b = &j.bolts[0];
        let [on, off] = b.answer.shank.as_ref().unwrap();
        near("the pull at the swing's ends", on[2].pull - off[2].pull, b.answer.forces[1] - b.answer.other.unwrap(), 1e-6);
        let hand = |d: f64, kf: f64| -> f64 {
            let (a, z) = (PI / 4.0 * d * d, PI / 32.0 * d.powi(3));
            on.iter()
                .zip(off)
                .map(|(x, y)| {
                    let mises = |n: f64, v: f64, m: f64| ((n.abs() / a + m / z).powi(2) + 3.0 * (v / a).powi(2)).sqrt();
                    let swing = mises((x.pull - y.pull) / 2.0, (x.across - y.across).mag() / 2.0, (x.bend - y.bend).mag() / 2.0);
                    let stands = mises((x.pull + y.pull) / 2.0, (x.across + y.across).mag() / 2.0, (x.bend + y.bend).mag() / 2.0);
                    1.0 / (kf * swing / 180.0 + stands / 360.0)
                })
                .fold(f64::INFINITY, f64::min)
        };
        let [t, h] = b.notches.as_ref().unwrap();
        let of = |x: &fea_core::root::Notch| x.fatigue.as_ref().unwrap().as_ref().unwrap().factor.unwrap();
        near("  in the thread", of(t), hand(5.0618, kf), 1e-6);
        near("  under the head", of(h), hand(6.0, 2.1), 1e-6);
        let plain = s.swing[0].read(fea_core::Cycle::ZeroToMax).as_ref().unwrap().as_ref().unwrap().fatigue.factor.unwrap();
        println!("tightened to {n}{more}, {by} N coming and going: {:.3} in the thread, {:.3} under the head, {plain:.3} in the plain shank", of(t), of(h));
        factors.push(of(t));
    }
    assert!(factors[1] > factors[0], "rolled is better than cut: {factors:?}");
    assert!(factors[2] > factors[0] && factors[3] > 1.4 * factors[4] && factors[4] < 1.0, "{factors:?}");
    // By the pull alone: tight 116 of 5115 N swings, loose 418 of 582.
    let alone = |a: f64, m: f64| 1.0 / (2.8 * a / 20.123 / 180.0 + m / 20.123 / 360.0);
    println!("by the pull alone: tight {:.3}, loose {:.3}", alone(116.5, 5114.9), alone(417.6, 582.4));
}

/// MATERIAL-BOLTS (SR1912): a class 8.8 bolt has the strengths its width gives it, and only the bolt: a part of the same steel beside it keeps the first.
#[test]
fn an_8_8_bolt_has_the_strengths_of_its_width() {
    for (r, wide) in [(3.0, false), (8.0, false), (8.5, true), (10.0, true)] {
        let text = format!(
            "vug-doc version=1 lin=1e-6 ang=1e-9\nsketch cs o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint co sketch=cs x=0 y=0\ncircle cc sketch=cs centre=co r={r}\nextrude rod sketch=cs outer=cc dir=[0 0 1] length=40\n\
             sketch ds o=[50 0 0] z=[0 0 1] x=[1 0 0]\npoint do sketch=ds x=0 y=0\ncircle dc sketch=ds centre=do r={r}\nextrude pin sketch=ds outer=dc dir=[0 0 1] length=40\n\
             material m1 of=pin lib=bolt-8-8\nmaterial m2 of=rod lib=bolt-8-8\nstudy t1 of=[pin rod] h=5\nload tight study=t1 face=[swept extrude cc] preload=1000 pitch=1 body=rod\n"
        );
        let s = study(&text);
        let of = |m: &material_core::Material| [material_core::Field::Yield, material_core::Field::Ultimate, material_core::Field::Endurance].map(|f| m.field(f).unwrap().value());
        assert_eq!(of(&s.others[0].material), if wide { [660.0, 830.0, 415.0] } else { [640.0, 800.0, 400.0] }, "r {r}");
        assert_eq!(of(&s.material), [640.0, 800.0, 400.0]);
    }
}

/// Every metal of the library can be written in a document (a name with a dot in it could not).
#[test]
fn every_library_name_can_be_written() {
    for m in material_core::builtin_materials() {
        let text = format!("{PARTS}").replace("material m1 of=bolt lib=steel-s235", &format!("material m1 of=bolt lib={}", m.id));
        assert!(read(&text).is_ok() && text.contains(&format!("lib={}\n", m.id)), "{}", m.id);
    }
}
