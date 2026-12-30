// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! MATERIAL-HOT (SR1913) from the document: two bodies of two metals, each judged at its own warmest place; no word of how long a hot one lasts; a stud
//! of class 8.8 tightened and warmed, its thread against what is left of ITS strength there. The solves' stresses are not what is looked at.

use doc_core::{Limits, Solved, Tol, read, replay, solve_study};

const LIMITS: Limits = Limits { check_dofs: 0, ..Limits::new(60_000, 1 << 30) };

fn solved(text: &str) -> Solved {
    let d = read(text).unwrap_or_else(|e| panic!("{e}"));
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    solve_study(&r.studies[0], LIMITS, Tol::DEFAULT).unwrap_or_else(|e| panic!("{e}"))
}

fn slab(s: &str, z: f64) -> String {
    format!(
        "sketch {s} o=[0 0 {z}] z=[0 0 1] x=[1 0 0]\npoint {s}a sketch={s} x=0 y=0\npoint {s}b sketch={s} x=10 y=0\npoint {s}c sketch={s} x=10 y=10\npoint {s}d sketch={s} x=0 y=10\n\
         line {s}1 sketch={s} a={s}a b={s}b\nline {s}2 sketch={s} a={s}b b={s}c\nline {s}3 sketch={s} a={s}c b={s}d\nline {s}4 sketch={s} a={s}d b={s}a\nextrude body{s} sketch={s} outer={s}1 dir=[0 0 1] length=10\n"
    )
}

/// A steel slab `hot` K warm at its foot, glued under an aluminium one kept at `top` K.
fn two(study: &str, hot: f64, top: f64) -> String {
    format!(
        "vug-doc version=1 lin=1e-6 ang=1e-9\n{}{}material m1 of=bodyp lib=steel-s235\nmaterial m2 of=bodyq lib=al-6061-t6\nstudy t1 of=[bodyp bodyq] h=5{study}\n\
         support foot study=t1 kind=fixed face=[extrude cap_start 0 0] body=bodyp\nheat h1 study=t1 face=[extrude cap_start 0 0] held={hot} body=bodyp\n\
         heat h2 study=t1 face=[extrude cap_end 0 0] held={top} body=bodyq\nload up study=t1 face=[extrude cap_end 0 0] force=[0 0 1000] body=bodyq\n",
        slab("p", 0.0),
        slab("q", 10.0)
    )
}

#[test]
fn two_bodies_are_each_judged_at_their_own_warmest_place() {
    let (hot, top) = (280.0, 60.0);
    let s = solved(&two("", hot, top));
    // Two resistances: the glued face's warmth, the steel's coldest and the aluminium's warmest.
    let q = (hot - top) / (10.0 / 53.3 + 10.0 / 167.0);
    let bond = hot - q * 10.0 / 53.3;
    let want = [0.613, 0.95 + (0.91 - 0.95) * (20.0 + bond - 100.0) / 50.0];
    assert!((100.0..150.0).contains(&(20.0 + bond)), "{bond}");
    for (i, (yields, k)) in [235.0, 276.0].into_iter().zip(want).enumerate() {
        let r = &s.bodies[i].answer.result;
        let x = r.safety.as_ref().unwrap();
        println!("{}: warmest {:.3} K, {:.4} of its strength left ({k:.4} by hand)", s.bodies[i].of, s.judged[i].warmth[1], x.strength.value / yields);
        assert!((x.strength.value / (k * yields) - 1.0).abs() < 1e-9 && (x.factor.unwrap() * r.worst.von_mises / (k * yields) - 1.0).abs() < 1e-9);
        let away = s.bodies[i].answer.settled.as_ref().and_then(|a| a.safety.as_ref().ok());
        assert!(away.is_none_or(|a| a.strength.value == x.strength.value), "the figure away from the corners by the same strength");
    }
    let l = s.heat.as_ref().unwrap().stress_lines();
    println!("{l:#?}");
    let has = |w: &[&str]| assert!(l.iter().any(|x| w.iter().all(|w| x.contains(w))), "{w:?}");
    has(&["bodyp is 300.0 C at its warmest, taking it to be made at 20 C", "61.3 % of the strength of steel-s235 is left there, 144.1 MPa, counted at its proportional limit, where it stops being elastic (EN 1993-1-2 Table 3.1, recalled)"]);
    has(&["bodyq is ", "counted at 0.2 % of strain, after up to 2 hours there"]);
    has(&["bodyp is 20.0 % less stiff there too"]);
    has(&["bodyq is 5.66 % less stiff there too"]);
    has(&[doc_core::SAME_SHARE]);
    assert!(!l.iter().any(|x| x.contains(doc_core::COLD_STRENGTH)));
}

#[test]
fn a_hot_body_has_no_life_and_one_past_its_table_no_factor() {
    let s = solved(&two(" cycle=reversed", 280.0, 60.0));
    for w in &s.swing {
        let e = w.read(fea_core::Cycle::Reversed).as_ref().unwrap_err().to_string();
        assert!(e.contains("no figure for how it lasts under a swinging load is given over 100 C"), "{e}");
    }
    let s = solved(&two("", 590.0, 0.0));
    let e = s.bodies[0].answer.result.safety.as_ref().unwrap_err().to_string();
    assert!(e.contains("how strong steel-s235 is at 610 C is not known here, only to 600 C"), "{e}");
    let l = s.heat.as_ref().unwrap().stress_lines();
    assert!(l.iter().any(|x| x.starts_with("bodyp: no factor of safety is given: how strong steel-s235 is at 610 C")), "{l:#?}");
    // To 100 C a steel is as strong as ever, and today's sentence stands.
    let steel = |hot: f64| solved(&two("", hot, 0.0).replace("lib=al-6061-t6", "lib=steel-s235")).heat.unwrap().stress_lines();
    assert!(steel(80.0).last().unwrap().ends_with(doc_core::COLD_STRENGTH));
    // Over it the hot one is said, and the other is said to be read as ever.
    let l = steel(81.0);
    assert!(l.iter().any(|x| x.starts_with("bodyp is 101.0 C")) && l.last().unwrap() == "bodyq: each factor of safety compares with the strength at room temperature", "{l:#?}");
}

/// The drawing of tests/study_thread.rs: an M6 stud between two blocks, all of steel, so that warmth alone changes nothing in its pull.
#[test]
#[ignore = "release: four solves, 7 minutes in debug"]
fn a_warm_bolt_holds_its_pull_by_what_is_left_in_its_thread() {
    let source = include_str!("study_thread.rs");
    let parts = &source[source.find("vug-doc version").unwrap()..source.find("material m1").unwrap()];
    let parts = parts.replace("\\n\\\n", "\n");
    let go = |warm: &str| {
        solved(&format!(
            "{parts}material m1 of=bolt lib=bolt-8-8\nmaterial m2 of=left lib=steel-s235\nmaterial m3 of=right lib=steel-s235\nstudy t1 of=[bolt left right] h=14 quarter=2\n\
             support floor study=t1 kind=roller face=[operand 0 [operand 0 [swept extrude hl0]]] body=bolt\nsupport a study=t1 kind=point at=[-14 5 -10] axes=[x y]\nsupport b study=t1 kind=point at=[14 5 -10] axes=[y]\n\
             contact c1 study=t1 of=[bolt left] mu=0.2\ncontact c2 study=t1 of=[bolt right] mu=0.2\n\
             load tight study=t1 face=[operand 0 [operand 1 [swept extrude cc]]] preload=8000 body=bolt\n{warm}"
        ))
    };
    let mut got = Vec::new();
    for (warm, k) in [("load w study=t1 temperature=0 step=2\n", 1.0), ("load w study=t1 temperature=80 step=2\n", 0.968), ("load w study=t1 temperature=180 step=2\n", 0.935), ("load w study=t1 temperature=380 step=2\n", 0.775)] {
        let s = solved_bolt(&go(warm));
        println!("{warm:?}: pulls {:.3} N, thread at {:.3} MPa, {:.4} against yield, {:.4} by hand", s[0], s[1], s[2], k * 640.0 / s[1]);
        assert!((s[2] / (k * 640.0 / s[1]) - 1.0).abs() < 1e-9 && (s[0] - 8000.0).abs() < 1e-3);
        // The pull over the thread's section, with what the shank's own bending adds.
        assert!((s[1] / (8000.0 / 20.123) - 1.0).abs() < 0.25);
        got.push(s[1]);
    }
    assert!(got.iter().all(|x| (x / got[0] - 1.0).abs() < 1e-6), "{got:?}");
}

/// The bolt's pull at the end, its thread's highest stress, and the factor against yield there.
fn solved_bolt(s: &Solved) -> [f64; 3] {
    let b = &s.joint.as_ref().unwrap().bolts[0];
    let n = &b.notches.as_ref().unwrap()[0];
    [*b.answer.forces.last().unwrap(), n.highest, n.against_yield.unwrap()]
}
