// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-COULOMB (SR1795) through the document: `mu=` on a contact.
//! * WORDS: read, written, replayed, by an expression, and each refusal.
//! * A SHRINK FIT, the whole round, TWISTED and PULLED: it holds to mu p A r and mu p A, p what presses in the answer, and is refused past it.

use doc_core::{Limits, Solved, StudyFault, StudyOut, Tol, What, read, replay, solve_study, solve_study_watched, write};

fn ring(id: &str, a: f64, b: f64, l: f64) -> String {
    format!(
        "sketch {id}s o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint {id}o sketch={id}s x=0.0 y=0.0\ncircle {id}b sketch={id}s centre={id}o r={b:?}\n\
         circle {id}i sketch={id}s centre={id}o r={a:?}\nextrude {id} sketch={id}s outer={id}b dir=[0 0 1] length={l:?}\n"
    )
}

fn fit(l: f64, quarter: u32, rest: &str) -> String {
    format!(
        "vug-doc version=1 lin=1e-6 ang=1e-9\n{}{}material m1 of=shaft lib=steel-s235\nmaterial m2 of=sleeve lib=al-6061-t6\nstudy t1 of=[shaft sleeve] h=4 quarter={quarter}\n{rest}",
        ring("shaft", 4.0, 8.0, l),
        ring("sleeve", 8.0, 12.0, l)
    )
}

/// The sleeve's outside held; the shaft free but for the fit.
const HELD: &str = "support out study=t1 kind=cylinder face=[swept extrude sleeveb] radial=no axial=yes tangential=yes\nsupport c study=t1 kind=point at=[12 0 0] axes=[x y]\n\
                    support d study=t1 kind=point at=[-12 0 0] axes=[y]\n";

fn study(text: &str) -> StudyOut {
    let d = read(text).unwrap_or_else(|e| panic!("{e}"));
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    r.studies[0].clone()
}

const LIMITS: Limits = Limits { check_dofs: 0, ..Limits::new(60_000, 1 << 30) };

#[test]
fn mu_reads_writes_and_replays() {
    let rest = format!("{HELD}contact c1 study=t1 of=[shaft sleeve] mu=0.15 interference=0.02\n");
    let d = read(&fit(6.0, 2, &rest)).unwrap();
    let text = write(&d);
    assert!(text.ends_with("contact c1 study=t1 of=[shaft sleeve] mu=0.15 interference=0.02\n"), "{text}");
    assert_eq!(read(&text).unwrap(), d);
    let c = study(&text).contacts[0].1;
    assert_eq!((c.slides, c.mu, c.over), (false, Some(0.15), 0.01));
    let by = read(&fit(6.0, 2, "param f value=0.1\ncontact c1 study=t1 of=[shaft sleeve] mu=(f * 2)\n")).unwrap();
    assert!(write(&by).contains("contact c1 study=t1 of=[shaft sleeve] mu=(f*2)\n"), "{}", write(&by));
    assert_eq!(study(&write(&by)).contacts[0].1.mu, Some(0.2));
    // Without it nothing is written of it, and none is read.
    let plain = read(&fit(6.0, 2, "contact c1 study=t1 of=[shaft sleeve]\n")).unwrap();
    assert!(write(&plain).ends_with("contact c1 study=t1 of=[shaft sleeve]\n") && study(&write(&plain)).contacts[0].1.mu.is_none());
}

#[test]
fn what_mu_refuses() {
    let refused = |rest: &str| {
        let e = read(&fit(6.0, 2, rest)).unwrap_err();
        println!("{e}");
        e
    };
    for bad in ["0", "-0.1"] {
        assert!(matches!(refused(&format!("contact c1 study=t1 of=[shaft sleeve] mu={bad}\n")).what, What::BadValue { .. }));
    }
    let e = refused("contact c1 study=t1 of=[shaft sleeve] kind=slide mu=0.1\n");
    assert!(matches!(e.what, What::SlidesWithFriction { .. }) && e.to_string().contains("kind=slide, which is without friction"));
    // A swing: how far a place slides would differ from one half of it to the next.
    let e = read(&fit(6.0, 2, "contact c1 study=t1 of=[shaft sleeve] mu=0.1\n").replace("quarter=2", "quarter=2 cycle=reversed")).unwrap_err();
    println!("{e}");
    assert!(matches!(e.what, What::ContactOnCycle { .. }));
    // A load that stands beside no swing is refused as ever.
    let e = refused("contact c1 study=t1 of=[shaft sleeve] mu=0.1\nload f study=t1 face=[extrude cap_end 0 0] body=shaft pressure=1 swing=no\n");
    assert!(matches!(e.what, What::SwingOnStill { .. }));
}

/// A shaft with a shoulder on its sleeve's end: two faces that meet at an edge.
#[test]
fn a_shaft_with_a_shoulder_is_refused_in_the_documents_names() {
    let text = format!(
        "vug-doc version=1 lin=1e-6 ang=1e-9\n{}{}sketch heads o=[0 0 6] z=[0 0 1] x=[1 0 0]\npoint heado sketch=heads x=0.0 y=0.0\ncircle headb sketch=heads centre=heado r=12.0\ncircle headi sketch=heads centre=heado r=4.0\n\
         extrude head sketch=heads outer=headb dir=[0 0 1] length=3.0 as=join into=shaft\n\
         material m1 of=shaft lib=steel-s235\nmaterial m2 of=sleeve lib=al-6061-t6\nstudy t1 of=[shaft sleeve] h=6 quarter=2\nsupport b study=t1 kind=fixed face=[extrude cap_start 0 0] body=sleeve\n\
         load f study=t1 face=[swept head headi] pressure=1\ncontact c1 study=t1 of=[shaft sleeve] mu=0.2\n",
        ring("shaft", 4.0, 8.0, 6.0),
        ring("sleeve", 8.0, 12.0, 6.0)
    );
    let text = text.replace("[swept head headi]", "[swept extrude shafti]");
    let e = solve_study(&study(&text), LIMITS, Tol::DEFAULT).unwrap_err();
    println!("{e}");
    assert!(matches!(&e, StudyFault::Fea { id, said, .. } if id == "c1" && said.contains("between shaft and sleeve: two of the faces they share meet at an edge, a shaft and its shoulder")), "{e}");
}

/// Before anything is meshed: that friction is solved over and over, how many times, and what that does to the time.
#[test]
fn friction_is_forecast() {
    let first = |rest: &str| {
        let mut said = String::new();
        let _ = solve_study_watched(&study(&fit(6.0, 2, rest)), LIMITS, Tol::DEFAULT, &mut |p| {
            if p.words.starts_with("meshing: about ") {
                said = p.words.clone();
                return false;
            }
            true
        });
        println!("{said}");
        said
    };
    let (with, without) = (first("contact c1 study=t1 of=[shaft sleeve] mu=0.1\n"), first("contact c1 study=t1 of=[shaft sleeve]\n"));
    assert!(with.contains(", solved 5 to 25 times over for the friction"), "{with}");
    assert!(!without.contains("friction"));
    assert_eq!(with.replace(", solved 5 to 25 times over for the friction", "").split("MB with").next(), without.split("MB with").next());
}

fn solved(l: f64, quarter: u32, load: &str) -> Result<Solved, StudyFault> {
    solve_study(&study(&fit(l, quarter, &format!("{HELD}contact c1 study=t1 of=[shaft sleeve] mu=0.15 interference=0.02\nload f study=t1 face=[extrude cap_end 0 0] body=shaft {load}\n"))), LIMITS, Tol::DEFAULT)
}

fn slips_at_its_own_force(l: f64, quarter: u32, held: f64) {
    let (r, mu) = (8.0f64, 0.15);
    for (what, arm) in [("moment", r), ("force", 1.0)] {
        let go = |v: f64| solved(l, quarter, &format!("{what}=[0 0 {v:?}]"));
        let most = |s: &Solved| mu * s.contacts[0].answer.force * arm;
        let first = go(0.5 * mu * 25.0 * std::f64::consts::TAU * r * l * arm).unwrap_or_else(|e| panic!("{e}"));
        let near = go(0.95 * most(&first)).unwrap_or_else(|e| panic!("{e}"));
        let v = held * most(&near);
        let s = go(v).unwrap_or_else(|e| panic!("{what}: {e}"));
        let c = &s.contacts[0].answer;
        println!("{what}, {} DOF: {v:.1} is held in {} passes, {:.4} of mu p A{} = {:.1}; needs {:.4}", s.result.cost.dofs, c.passes, v / most(&s), if arm > 1.0 { " r" } else { "" }, most(&s), c.need.unwrap());
        assert!(v / most(&s) > held - 0.003 && v / most(&s) < 1.0 && c.rub.unwrap().used <= c.rub.unwrap().most * 1.00001);
        let e = go(1.01 * most(&s)).unwrap_err();
        println!("{e}");
        assert!(matches!(&e, StudyFault::Fea { id, said, .. } if id == "c1" && said.contains("ContactSlips: a friction coefficient of 0.15 does not hold shaft and sleeve together")), "{e}");
    }
}

/// Twisted alone, on a short one: held at 0.96 of mu p A r, refused past it.
#[test]
fn a_shrink_fit_holds_to_mu_p_a_r() {
    let s = solved(6.0, 3, "moment=[0 0 9000]").unwrap_or_else(|e| panic!("{e}"));
    let c = &s.contacts[0].answer;
    let most = 0.15 * c.force * 8.0;
    println!("{} DOF, {} passes: 9000 N mm held, {:.4} of mu p A r = {most:.1}; needs {:.4}", s.result.cost.dofs, c.passes, 9000.0 / most, c.need.unwrap());
    assert!(9000.0 / most > 0.93 && 9000.0 / most < 1.0);
    let e = solved(6.0, 3, &format!("moment=[0 0 {:?}]", 1.02 * most)).unwrap_err();
    println!("{e}");
    assert!(matches!(&e, StudyFault::Fea { id, said, .. } if id == "c1" && said.contains("ContactSlips: a friction coefficient of 0.15 does not hold shaft and sleeve together")), "{e}");
}

/// MEASURED: 0.9922 of mu p A r held (15 solves), 0.9913 of mu p A (10); refused at 1.01.
#[test]
#[ignore = "release: 14 long, three segments a quarter turn, ten studies of 6 to 15 solves"]
fn a_longer_shrink_fit_holds_to_mu_p_a_r() {
    slips_at_its_own_force(14.0, 3, 0.99);
}
