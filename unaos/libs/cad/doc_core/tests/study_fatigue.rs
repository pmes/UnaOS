// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-FATIGUE (SR1732): the document's word for loads that swing, `cycle=reversed` and `cycle=zero-to-max` on a stress study: read,
//! written only when set, replayed, and refused in words with a frequency, a buckling or a contact.

use doc_core::{Doc, What, read, replay, write};
use fea_core::Cycle;

fn two(study: &str, rest: &str) -> String {
    let sq = |s: &str, z: f64| {
        format!(
            "sketch {s} o=[0 0 {z}] z=[0 0 1] x=[1 0 0]\npoint {s}a sketch={s} x=0 y=0\npoint {s}b sketch={s} x=10 y=0\npoint {s}c sketch={s} x=10 y=10\n\
             point {s}d sketch={s} x=0 y=10\nline {s}1 sketch={s} a={s}a b={s}b\nline {s}2 sketch={s} a={s}b b={s}c\nline {s}3 sketch={s} a={s}c b={s}d\n\
             line {s}4 sketch={s} a={s}d b={s}a\n"
        )
    };
    format!(
        "vug-doc version=1 lin=1e-6 ang=1e-9\n{}{}extrude low sketch=p outer=p1 dir=[0 0 1] length=10\nextrude high sketch=q outer=q1 dir=[0 0 1] length=10\n\
         material m1 of=low lib=steel-s235\nmaterial m2 of=high lib=al-6061-t6\nstudy t1 {study}\n{rest}",
        sq("p", 0.0),
        sq("q", 10.0)
    )
}

fn swing(d: &Doc) -> Option<Cycle> {
    let r = replay(d, d.tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    r.studies[0].cycle
}

#[test]
fn a_swing_reads_writes_and_replays() {
    for (keys, want) in [("", None), (" cycle=reversed", Some(Cycle::Reversed)), (" cycle=zero-to-max", Some(Cycle::ZeroToMax))] {
        for of in ["of=low", "of=[low high]"] {
            let text = two(&format!("{of} h=5{keys}"), "");
            let d = read(&text).unwrap();
            assert_eq!(write(&d), text);
            assert_eq!(swing(&d), want);
        }
    }
    // Beside an expression it stays.
    let d = read(&two("of=low h=(s) cycle=reversed", "").replace("material m1", "param s value=5\nmaterial m1")).unwrap();
    assert!(write(&d).contains("study t1 of=low h=(s) cycle=reversed\n"), "{}", write(&d));
    assert_eq!(swing(&d), Some(Cycle::Reversed));
}

#[test]
fn what_a_swing_does_not_go_with_is_said() {
    let refused = |study: &str, rest: &str| {
        let e = read(&two(study, rest)).unwrap_err();
        println!("{e}");
        (e.what.clone(), e.to_string())
    };
    assert_eq!(refused("of=low h=5 cycle=often", "").0, What::BadValue { key: "cycle".into() });
    for kind in ["modal", "buckling"] {
        let (what, said) = refused(&format!("of=low h=5 kind={kind} cycle=reversed"), "");
        assert_eq!(what, What::CycleOnKind { study: "t1".into(), kind: kind.into() });
        assert!(said.contains("how long a part lasts is read from a stress study"), "{said}");
    }
    let (what, said) = refused("of=[low high] h=5 cycle=zero-to-max", "contact c1 study=t1 of=[low high]\n");
    assert_eq!(what, What::ContactOnCycle { study: "t1".into(), contact: "c1".into() });
    assert!(said.contains("how much of a contact is pressed changes as the load swings"), "{said}");
}

// ---- SR1761: `swing=no`, a load that stands while the others swing ----

const BAR: &str = "support foot study=t1 kind=roller face=[extrude cap_start 0 0]\nsupport a study=t1 kind=point at=[0 0 0] axes=[x y]\nsupport b study=t1 kind=point at=[10 0 0] axes=[y]\n";
const END: &str = "face=[extrude cap_end 0 0]";

#[test]
fn a_load_that_stands_reads_writes_and_is_refused_where_nothing_swings() {
    let rest = format!("load pull study=t1 {END} force=[0 0 10000] swing=no\nload bend study=t1 {END} moment=[10000 0 0]\n");
    let text = two("of=low h=5 cycle=reversed", &rest);
    assert_eq!(write(&read(&text).unwrap()), text);
    let d = read(&text).unwrap();
    let s = replay(&d, d.tol).studies[0].clone();
    assert!(s.stands == [true, false] && s.some_stand());
    // On one body of several.
    let text = two("of=[low high] h=5 cycle=reversed", &format!("load pull study=t1 {END} force=[0 0 1] swing=no body=high\n"));
    assert_eq!(write(&read(&text).unwrap()), text);
    let e = read(&two("of=low h=5", &rest)).unwrap_err();
    println!("{e}");
    assert_eq!(e.what, What::SwingOnStill { study: "t1".into(), load: "pull".into() });
    assert!(e.to_string().contains("none of its loads swing, so take swing=no out"));
    assert_eq!(read(&two("of=low h=5 cycle=reversed", &rest.replace("swing=no", "swing=yes"))).unwrap_err().what, What::BadValue { key: "swing".into() });
}

fn solved(text: &str) -> doc_core::Solved {
    let d = read(text).unwrap_or_else(|e| panic!("{e}"));
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{}", r.failures[0]);
    doc_core::solve_study(&r.studies[0], doc_core::Limits::new(200_000, 1 << 30), d.tol).unwrap_or_else(|e| panic!("{e}"))
}

/// The steady pull and the swinging bending of fea_core's test, through the document: 1.6364 in fatigue and 1.4688 against yield,
/// and the same on the coarser mesh. Glued bodies: each its own.
#[test]
fn a_steady_pull_beside_a_swinging_bending_through_the_document() {
    let loads = |body: &str| format!("{BAR}load pull study=t1 {END} force=[0 0 10000] swing=no{body}\nload bend study=t1 {END} moment=[10000 0 0]{body}\n");
    let s = solved(&two("of=low h=2.5 cycle=reversed", &loads("")));
    assert_eq!(s.swing.len(), 1);
    let b = s.swing[0].read(Cycle::Reversed).as_ref().unwrap().as_ref().unwrap();
    println!("{b:?}; coarser {:?}", s.swing[0].coarse(Cycle::Reversed));
    let hand = 1.0 / (60.0 / 180.0 + 100.0 / 360.0);
    assert!((b.fatigue.factor.unwrap() - hand).abs() < 1e-6 && (b.against_yield.unwrap() - 235.0 / 160.0).abs() < 1e-6);
    assert!((s.swing[0].coarse(Cycle::Reversed).unwrap() - hand).abs() < 1e-6);
    // The same solve answers on and off: 30 about 130.
    let b = s.swing[0].read(Cycle::ZeroToMax).as_ref().unwrap().as_ref().unwrap();
    assert!((b.fatigue.factor.unwrap() - 1.0 / (30.0 / 180.0 + 130.0 / 360.0)).abs() < 1e-6);
    // Without `swing=no` there is no second solve and nothing is said of one.
    assert!(solved(&two("of=low h=5 cycle=reversed", &loads("").replace(" swing=no", ""))).swing.is_empty());
    let both = loads(" body=high").replace("cap_start 0 0]", "cap_start 0 0] body=low").replace("kind=point", "kind=point");
    let text = two("of=[low high] h=2.5 cycle=reversed", &both);
    // What it will cost is said before it runs, the second solve with it.
    let forecast = |text: &str| {
        let d = read(text).unwrap();
        let mut said = Vec::new();
        let _ = doc_core::solve_study_watched(&replay(&d, d.tol).studies[0], doc_core::Limits::new(200_000, 1 << 30), d.tol, &mut |p| {
            said.push(p.words.clone());
            !p.words.starts_with("meshing: about")
        });
        said.pop().unwrap()
    };
    let (one, twice) = (forecast(&text.replace(" swing=no", "")), forecast(&text));
    println!("{one}\n{twice}");
    assert!(twice.contains(", solved a second time for the loads that swing") && !one.contains("second time"));
    let s = solved(&text);
    assert_eq!(s.swing.len(), 2);
    let f = |k: usize| s.swing[k].read(Cycle::Reversed).as_ref().unwrap().as_ref().unwrap().fatigue.clone();
    println!("steel {:?}\naluminium {:?}", f(0), f(1));
    assert!(f(0).endurance == 180.0 && f(1).endurance == 96.5 && f(1).factor < f(0).factor);
}

#[test]
fn a_study_where_every_load_stands_is_refused_at_the_solve() {
    let d = read(&two("of=low h=5 cycle=reversed", &format!("{BAR}load pull study=t1 {END} force=[0 0 1] swing=no\n"))).unwrap();
    let e = doc_core::solve_study(&replay(&d, d.tol).studies[0], doc_core::Limits::new(200_000, 1 << 30), d.tol).unwrap_err();
    println!("{e}");
    assert!(e.to_string().contains("every one of them stands (swing=no): let one swing"));
}

/// MOVED-STANDS (SR1799): `swing=no` on a support that moves.
#[test]
fn a_moved_support_that_stands_reads_writes_and_is_refused_where_nothing_swings() {
    let text = |cycle: &str, support: &str| {
        format!(
            "vug-doc version=1 lin=1e-6 ang=1e-9\nsketch p o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint a sketch=p x=0 y=0\npoint b sketch=p x=10 y=0\npoint c sketch=p x=10 y=10\npoint d sketch=p x=0 y=10\n\
             line p1 sketch=p a=a b=b\nline p2 sketch=p a=b b=c\nline p3 sketch=p a=c b=d\nline p4 sketch=p a=d b=a\nextrude bar sketch=p outer=p1 dir=[0 0 1] length=40\nmaterial m of=bar lib=steel-s235\n\
             study t1 of=bar h=10{cycle}\nsupport foot study=t1 kind=fixed face=[extrude cap_start 0 0]\nsupport head study=t1 kind={support}\nload side study=t1 face=[swept extrude p2] pressure=5\n"
        )
    };
    let moved = "moved face=[extrude cap_end 0 0] by=[0 0 0.02]";
    let plain = text(" cycle=reversed", moved);
    let stands = text(" cycle=reversed", &format!("{moved} swing=no"));
    let study = |t: &str| {
        let d = read(t).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(write(&d), t);
        replay(&d, d.tol).studies[0].clone()
    };
    let (s, w) = (study(&plain), study(&stands));
    assert!(s.support_stands == [false, false] && !s.some_stand() && w.support_stands == [false, true] && w.some_stand());
    let refused = |t: &str| {
        let e = read(t).unwrap_err();
        println!("{e}");
        e.what
    };
    assert!(matches!(refused(&text("", &format!("{moved} swing=no"))), What::SwingOnStillSupport { .. }));
    assert!(matches!(refused(&text(" cycle=reversed", "roller face=[extrude cap_end 0 0] swing=no")), What::SwingOnFixed { .. }));
    assert!(matches!(refused(&text(" cycle=reversed", &format!("{moved} swing=yes"))), What::BadValue { .. }));
}
