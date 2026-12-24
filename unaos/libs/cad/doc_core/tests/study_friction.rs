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

/// The shaft with a shoulder on its sleeve's end, and `rest`.
fn shouldered(rest: &str) -> String {
    format!(
        "vug-doc version=1 lin=1e-6 ang=1e-9\n{}{}sketch heads o=[0 0 6] z=[0 0 1] x=[1 0 0]\npoint heado sketch=heads x=0.0 y=0.0\ncircle headb sketch=heads centre=heado r=12.0\ncircle headi sketch=heads centre=heado r=4.0\n\
         extrude head sketch=heads outer=headb dir=[0 0 1] length=3.0 as=join into=shaft\n\
         material m1 of=shaft lib=steel-s235\nmaterial m2 of=sleeve lib=al-6061-t6\nstudy t1 of=[shaft sleeve] h=6 quarter=2\n{rest}",
        ring("shaft", 4.0, 8.0, 6.0),
        ring("sleeve", 8.0, 12.0, 6.0)
    )
}

/// FEA-COULOMB-EDGE (SR1796): a shaft with a shoulder, shrunk in its sleeve and TWISTED: both faces hold, each place by mu times what presses it
/// and its radius; and before it is solved what a load too great would cost.
#[test]
fn a_shaft_with_a_shoulder_is_twisted() {
    let turned = |moment: f64| {
        let mut said = String::new();
        let rest = format!("support b study=t1 kind=fixed face=[extrude cap_start 0 0] body=sleeve\nload f study=t1 face=[extrude cap_start 0 0] body=shaft moment=[0 0 {moment:?}]\ncontact c1 study=t1 of=[shaft sleeve] mu=0.15 interference=0.02\n");
        let r = solve_study_watched(&study(&shouldered(&rest)), LIMITS, Tol::DEFAULT, &mut |p| {
            if p.words.starts_with("meshed") {
                said = p.words.clone();
            }
            true
        });
        (r, said)
    };
    let hand = |s: &Solved| 0.15 * s.contacts[0].answer.corners.iter().map(|c| c.pressure.unwrap() * c.area * c.at.x.hypot(c.at.y)).sum::<f64>();
    let (s, said) = turned(4000.0);
    println!("{said}");
    assert!(said.contains(" corners on the contact faces, worked out by themselves for the edge where two of them meet; a load past what friction holds is refused after 20000 sweeps of them at most, about "));
    let s = s.unwrap_or_else(|e| panic!("{e}"));
    assert!(s.joint.is_none(), "there is no order to tell");
    let near = turned(0.95 * hand(&s)).0.unwrap_or_else(|e| panic!("{e}"));
    let most = hand(&near);
    let last = turned(0.98 * most).0.unwrap_or_else(|e| panic!("{e}"));
    println!("{} DOF: {:.1} N mm is held, {:.4} of what both faces hold by hand", last.result.cost.dofs, 0.98 * most, 0.98 * most / hand(&last));
    assert!((0.98 * most / hand(&last) - 0.98).abs() < 0.01);
    let e = turned(1.02 * hand(&last)).0.unwrap_err();
    println!("{e}");
    assert!(matches!(&e, StudyFault::Fea { id, said, .. } if id == "c1" && said.contains("does not hold shaft and sleeve together: these loads ask about ") && said.contains(" % more of it than it has")), "{e}");
}

/// Two bodies cut to fit, friction 0.2 between them, held and loaded by `rest`.
fn seated(bodies: &str, rest: &str) -> Result<Solved, StudyFault> {
    solve_study(&study(&format!("vug-doc version=1 lin=1e-6 ang=1e-9\n{bodies}material m1 of=seat lib=steel-s235\nmaterial m2 of=block lib=steel-s235\nstudy t1 of=[seat block] h=8 quarter=2\n{rest}contact c1 study=t1 of=[seat block] mu=0.2\n")), LIMITS, Tol::DEFAULT)
}

fn slab(id: &str, pts: &[(f64, f64)], z: f64, l: f64) -> String {
    let mut s = format!("sketch {id}s o=[0 0 {z}] z=[0 0 1] x=[1 0 0]\n");
    pts.iter().enumerate().for_each(|(i, (x, y))| s += &format!("point {id}p{i} sketch={id}s x={x} y={y}\n"));
    (0..pts.len()).for_each(|i| s += &format!("line {id}l{i} sketch={id}s a={id}p{i} b={id}p{}\n", (i + 1) % pts.len()));
    s + &format!("extrude {id} sketch={id}s outer={id}l0 dir=[0 0 1] length={l}\n")
}

/// What stays refused, in the document's names: an edge that is not square, and three faces that meet at one point.
#[test]
fn a_slanted_corner_and_a_box_corner_are_refused_in_the_documents_names() {
    let on = "support f study=t1 kind=fixed face=[extrude cap_start 0 0] body=seat\nload p study=t1 face=[extrude cap_end 0 0] body=block pressure=1\n";
    let slant = slab("seat", &[(-10.0, 0.0), (20.0, 0.0), (20.0, 10.0), (10.0, 10.0), (5.0, 15.0), (-10.0, 15.0)], 0.0, 10.0) + &slab("block", &[(10.0, 10.0), (20.0, 10.0), (20.0, 20.0), (5.0, 20.0), (5.0, 15.0)], 0.0, 10.0);
    let e = seated(&slant, on).unwrap_err();
    println!("{e}");
    assert!(matches!(&e, StudyFault::Fea { id, said, .. } if id == "c1" && said.contains("between seat and block: two of the faces they share meet at an edge that is not square")), "{e}");
    let (sq, corner) = ([(0.0, 0.0), (20.0, 0.0), (20.0, 20.0), (0.0, 20.0)], [(10.0, 10.0), (20.0, 10.0), (20.0, 20.0), (10.0, 20.0)]);
    let boxed = slab("whole", &sq, 0.0, 20.0) + &slab("tool", &corner, 10.0, 10.0) + "boolean seat op=difference a=whole b=tool\n" + &slab("block", &corner, 10.0, 10.0);
    let on = "support f study=t1 kind=fixed face=[operand 0 [extrude cap_start 0 0]] body=seat\nload p study=t1 face=[extrude cap_end 0 0] body=block pressure=1\n";
    let e = seated(&boxed, on).unwrap_err();
    println!("{e}");
    assert!(matches!(&e, StudyFault::Fea { id, said, .. } if id == "c1" && said.contains("between seat and block: three of the faces they share meet at one point")), "{e}");
}

/// A groove cut free of the edge, and a fillet both parts follow, into which the faces run on smoothly: there is no edge, and friction goes its
/// old way.
#[test]
fn a_groove_or_a_fillet_between_the_faces_is_no_edge() {
    let shape = |id: &str, pts: &[(f64, f64)], round: usize| {
        let mut s = format!("sketch {id}s o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint {id}c sketch={id}s x=14 y=14\n");
        pts.iter().enumerate().for_each(|(i, (x, y))| s += &format!("point {id}p{i} sketch={id}s x={x} y={y}\n"));
        (0..pts.len()).filter(|&i| i != round).for_each(|i| s += &format!("line {id}l{i} sketch={id}s a={id}p{i} b={id}p{}\n", (i + 1) % pts.len()));
        s + &format!("arc {id}f sketch={id}s centre={id}c r=4 start=3.141592653589793 end=4.71238898038469\nextrude {id} sketch={id}s outer={id}l0 dir=[0 0 1] length=10\n")
    };
    let bodies = shape("seat", &[(0.0, 0.0), (24.0, 0.0), (24.0, 10.0), (14.0, 10.0), (10.0, 14.0), (10.0, 24.0), (0.0, 24.0)], 3) + &shape("block", &[(14.0, 10.0), (24.0, 10.0), (24.0, 24.0), (10.0, 24.0), (10.0, 14.0)], 4);
    let on = "support f study=t1 kind=fixed face=[swept extrude seatl0]\nload p study=t1 face=[swept extrude blockl2] body=block pressure=5\nload q study=t1 face=[swept extrude blockl1] body=block pressure=5\nload z study=t1 face=[extrude cap_end 0 0] body=block force=[0 0 100]\n";
    let s = seated(&bodies, on).unwrap_or_else(|e| panic!("{e}"));
    let c = &s.contacts[0].answer;
    println!("a fillet: {} passes, {:?}", c.passes, c.rub);
    assert!(c.rub.unwrap().edge.is_none() && c.passes > 1);
    let bodies = slab("seat", &[(0.0, 0.0), (24.0, 0.0), (24.0, 10.0), (14.0, 10.0), (14.0, 6.0), (6.0, 6.0), (6.0, 14.0), (10.0, 14.0), (10.0, 24.0), (0.0, 24.0)], 0.0, 10.0) + &slab("block", &[(14.0, 10.0), (24.0, 10.0), (24.0, 24.0), (10.0, 24.0), (10.0, 14.0), (14.0, 14.0)], 0.0, 10.0);
    let s = seated(&bodies, on).unwrap_or_else(|e| panic!("{e}"));
    let c = &s.contacts[0].answer;
    println!("a groove: {} passes, {:?}", c.passes, c.rub);
    assert!(c.rub.unwrap().edge.is_none() && c.passes > 1);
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
