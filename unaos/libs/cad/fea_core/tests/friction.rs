// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-COULOMB (SR1795): friction with a coefficient, against closed forms.
//! * A BLOCK ON A SLOPE holds while tan < mu and is refused past it, within 0.1 % either side.
//! * A SHAFT PULLED OUT of its sleeve: mu p A, p from the solve (twisted, mu p A r: doc_core's tests/study_friction.rs, the whole round).
//! * CATTANEO AND MINDLIN: Hertz's line contact pushed sideways by Q < mu P is stuck to a sqrt(1 - Q / mu P) and slips outside.
//! * A PIN IN A HOLE settles, and to one state from every corner stuck and from every one sliding.
//! What is said of every answer is read on it: no corner holds with more than mu N, and one that slides holds with all of it against its slip.

mod bench;
mod bonded_common;
use bench::{name_where, quarter_annulus};
use bonded_common::*;
use fea_core::bonded::{BondedResult, BondedStudy, run};
use fea_core::contact::Contact;
use fea_core::{FeaError, Load, Road, Support};
use geom_core::Vec3;
use material_core::{Field, Material};

fn rubbing(mu: f64, over: f64) -> Vec<Contact> {
    vec![Contact { bodies: [0, 1], slides: false, mu: Some(mu), over, crown: None, conductance: None }]
}

/// Coulomb's law on the answer itself, corner by corner.
fn lawful(r: &BondedResult, mu: f64) {
    let c = &r.contacts[0];
    let big = c.corners.iter().filter_map(|k| Some(k.pressure? * k.area)).fold(0.0, f64::max);
    let mut slid = 0;
    for k in c.corners.iter().filter(|k| k.closed && k.pressure.is_some()) {
        let (most, t) = (mu * k.pressure.unwrap() * k.area, k.side.unwrap());
        let to = |b: usize| r.bodies[b].result.displacement[k.nodes[b] as usize];
        let d = to(1) - to(0);
        assert!(t.mag() <= most + 3e-6 * big, "{} over {most} at {:?}", t.mag(), k.at);
        if most > 1e-3 * big && t.mag() > most - 3e-6 * big {
            slid += 1;
            assert!(t.dot(d) <= 0.0, "friction pushes along the slip at {:?}", k.at);
        }
    }
    let x = c.rub.unwrap();
    println!("  {} passes; {slid} corners give all they have; {:.4} of {:.4} N, {:.2} of {:.2} mm2 slides by up to {:.2e} mm", c.passes, x.used, x.most, x.sliding, c.pressed, x.far);
    assert!(x.used <= x.most * (1.0 + 1e-5) && x.mu == mu && x.sliding <= c.pressed + 1e-9);
}

/// A block of steel 10 x 10 x 4 on one of 10 x 10 x 10, the lower one's foot held.
fn slabs() -> Pieces {
    let g = steps(0.0, 10.0, 3);
    let zs: Vec<f64> = steps(0.0, 10.0, 2).into_iter().chain([14.0]).collect();
    pieces(vec![boxb([0.0; 3], [10.0, 10.0, 10.0]), boxb([0.0, 0.0, 10.0], [10.0, 10.0, 14.0])], [&g, &g, &zs], |c| (c.z > 10.0) as usize, |x| x)
}

fn stood<'a>(p: &'a Pieces, m: &'a Material, mu: f64, loads: Vec<Load>) -> BondedStudy<'a> {
    let mut s = p.study(&[m, m]);
    s.supports.push((0, Support::Fixed { face: name_where(&p.mesh[0], |x| x.z == 0.0) }));
    s.loads = loads.into_iter().map(|l| (1, l)).collect();
    s.contacts = rubbing(mu, 0.0);
    s
}

#[test]
fn a_block_on_a_slope_slips_at_its_angle() {
    let st = lib("steel-s235");
    let p = slabs();
    let at = |mu: f64, share: f64| {
        let (t, c) = (mu * share, 1.0 / (1.0 + (mu * share).powi(2)).sqrt());
        run(&stood(&p, &st, mu, vec![Load::Gravity { g: Vec3::new(t * c, 0.0, -c) * 9810.0 * 1e4 }]))
    };
    for mu in [0.1, 0.3] {
        for share in [0.5, 0.99, 0.999] {
            let r = at(mu, share).unwrap_or_else(|e| panic!("tan {share} of mu {mu}: {e}"));
            println!("mu {mu}, tan {share} of it: held");
            lawful(&r, mu);
        }
        for share in [1.001, 1.01, 1.5] {
            let e = at(mu, share).unwrap_err();
            println!("{share}: {e}");
            assert!(matches!(e, FeaError::ContactSlips { bodies: [0, 1], mu: m, .. } if m == mu), "{e}");
            assert!(e.to_string().contains("does not hold body 1 and body 2 together") && e.to_string().contains("press them harder"));
        }
    }
    // Nearer than that it goes on sliding for longer than it is let: refused, never a figure.
    let e = at(0.3, 0.99999).unwrap_err();
    println!("{e}");
    assert!(matches!(e, FeaError::FrictionNotSettled { passes: fea_core::contact::MOST_PASSES, .. }) && e.to_string().contains("load them a little less"));
}

/// What a gripping face is said to need (crate::grip, SR1735) is what friction then turns out to need.
#[test]
fn the_friction_said_to_be_needed_is_the_friction_that_holds() {
    let st = lib("steel-s235");
    let p = slabs();
    let face = |z: f64| name_where(&p.mesh[1], move |x| x.z == z);
    for (what, extra) in [("pushed", Load::Force { face: face(14.0), total: Vec3::new(60.0, 25.0, 0.0) }), ("twisted", Load::Moment { face: face(14.0), moment: Vec3::Z * 300.0 })] {
        let loads = vec![Load::Pressure { face: face(14.0), p: 7.0 }, extra];
        let mut grip = stood(&p, &st, 1.0, loads.clone());
        grip.contacts[0].mu = None;
        let need = run(&grip).unwrap().contacts[0].need.unwrap();
        println!("{what}: needs {need:.6}");
        let r = run(&stood(&p, &st, 1.01 * need, loads.clone())).unwrap_or_else(|e| panic!("{what}: {e}"));
        lawful(&r, 1.01 * need);
        let e = run(&stood(&p, &st, 0.99 * need, loads)).unwrap_err();
        println!("{e}");
        assert!(matches!(e, FeaError::ContactSlips { .. }), "{what}: {e}");
    }
}

/// Two quarter rings 12 long, the sleeve's foot held; what presses them is the interference.
#[test]
fn a_shaft_is_pulled_out_at_mu_p_a() {
    let (st, al) = (lib("steel-s235"), lib("al-6061-t6"));
    let (q, h, mu) = (std::f64::consts::FRAC_PI_2, 12.0, 0.15);
    let rs: Vec<f64> = steps(10.0, 15.0, 2).into_iter().chain(steps(15.0, 20.0, 2).into_iter().skip(1)).collect();
    let p = pieces(vec![body(&quarter_annulus(10.0, 15.0), 0.0, h), body(&quarter_annulus(15.0, 20.0), 0.0, h)], [&rs, &steps(0.0, q, 5), &steps(0.0, h, 4)], |x| (x.x > 15.0) as usize, |x| {
        let (c, s) = if x.y == 0.0 { (1.0, 0.0) } else if x.y == q { (0.0, 1.0) } else { (x.y.cos(), x.y.sin()) };
        Vec3::new(x.x * c, x.x * s, x.z)
    });
    let pull = |f: f64| {
        let mut s = p.study(&[&st, &al]);
        for b in 0..2 {
            for on in [(|x: Vec3| x.x == 0.0) as fn(Vec3) -> bool, |x| x.y == 0.0] {
                s.supports.push((b, Support::Roller { face: name_where(&p.mesh[b], on) }));
            }
        }
        s.supports.push((1, Support::Roller { face: name_where(&p.mesh[1], |x| x.z == 0.0) }));
        s.loads.push((0, Load::Force { face: name_where(&p.mesh[0], |x| x.z == 12.0), total: Vec3::Z * f }));
        s.contacts = rubbing(mu, 0.01);
        run(&s)
    };
    // What presses gets a little less as it is pulled: the holding force is read where it is nearly used up.
    let mut most = mu * pull(200.0).unwrap().contacts[0].force;
    most = mu * pull(0.97 * most).unwrap().contacts[0].force;
    let r = pull(0.985 * most).unwrap();
    println!("mu p A = {most:.2} N");
    lawful(&r, mu);
    let e = pull(1.01 * most).unwrap_err();
    println!("{e}");
    assert!(matches!(e, FeaError::ContactSlips { .. }), "{e}");
}

/// A pin of r 10 in a ring to r 30, the half above y 0; moved along x at its bore, or pushed.
fn pin() -> Pieces {
    let q = std::f64::consts::PI;
    let rs: Vec<f64> = steps(5.0, 10.0, 2).into_iter().chain(steps(10.0, 30.0, 4).into_iter().skip(1)).collect();
    pieces(vec![body(&quarter_annulus(5.0, 10.0), 0.0, 3.0), body(&quarter_annulus(10.0, 30.0), 0.0, 3.0)], [&rs, &steps(0.0, q, 12), &steps(0.0, 3.0, 1)], |x| (x.x > 10.0) as usize, move |x| {
        let (c, s) = if x.y == 0.0 { (1.0, 0.0) } else if x.y == q { (-1.0, 0.0) } else { (x.y.cos(), x.y.sin()) };
        Vec3::new(x.x * c, x.x * s, x.z)
    })
}

fn pinned<'a>(p: &'a Pieces, m: &[&'a Material], over: f64, push: Option<f64>, mu: f64) -> BondedStudy<'a> {
    let mut s = p.study(m);
    for b in 0..2 {
        for on in [(|x: Vec3| x.y == 0.0) as fn(Vec3) -> bool, |x| x.z == 0.0] {
            s.supports.push((b, Support::Roller { face: name_where(&p.mesh[b], on) }));
        }
    }
    let round = |m: &fea_core::VolMesh, r: f64| name_where(m, move |x| (x.x.hypot(x.y) - r).abs() < 1e-9);
    s.supports.push((1, Support::Fixed { face: round(&p.mesh[1], 30.0) }));
    let bore = round(&p.mesh[0], 5.0);
    match push {
        Some(f) => s.loads.push((0, Load::Force { face: bore, total: Vec3::X * f })),
        None => s.supports.push((0, Support::Moved { face: bore, by: Vec3::X * 0.02 })),
    }
    s.contacts = rubbing(mu, over);
    s
}

/// The joint a coefficient of 0.1 never settled on (SR1737), and its neighbours: five to eighteen solves, from either start the same.
#[test]
fn a_pin_settles_to_one_state_from_either_start() {
    let (st, al) = (lib("steel-s235"), lib("al-6061-t6"));
    let p = pin();
    for (over, push) in [(0.0, None), (-0.01, None), (0.002, None), (0.0, Some(500.0)), (-0.01, Some(500.0))] {
        for mu in [0.1, 0.3] {
            let mut s = pinned(&p, &[&st, &al], over, push, mu);
            let one = run(&s).unwrap_or_else(|e| panic!("over {over}, push {push:?}, mu {mu}: {e}"));
            s.start_stuck = true;
            let two = run(&s).unwrap();
            println!("over {over}, push {push:?}, mu {mu}:");
            lawful(&one, mu);
            lawful(&two, mu);
            let miss = one.displacement.iter().zip(&two.displacement).map(|(a, b)| a.dist(*b)).fold(0.0, f64::max) / one.peak_displacement.value;
            let used = [&one, &two].map(|r| r.contacts[0].rub.unwrap().used);
            println!("  the two answers differ by {miss:.1e} of the largest move, the friction by {:.1e}", used[0] / used[1] - 1.0);
            assert!(miss < 1e-5 && (used[0] / used[1] - 1.0).abs() < 1e-5);
            assert!(one.contacts[0].passes <= 12 && two.contacts[0].passes <= 12);
        }
    }
    // With next to no friction it is the study without: half a part in ten thousand of what presses.
    let mut s = pinned(&p, &[&st, &al], 0.0, None, 1e-9);
    let none = run(&s).unwrap().contacts[0].force;
    (s.contacts[0].slides, s.contacts[0].mu) = (true, None);
    let slides = run(&s).unwrap().contacts[0].force;
    println!("mu 1e-9 presses {none:.4} N, without friction {slides:.4} N");
    assert!((none / slides - 1.0).abs() < 1e-4);
    // The iterative road gives the direct one's answer.
    let mut s = pinned(&p, &[&st, &al], 0.0, None, 0.1);
    s.road = Road::Envelope;
    let want = run(&s).unwrap();
    s.road = Road::Pcg;
    let got = run(&s).unwrap();
    let miss = want.displacement.iter().zip(&got.displacement).map(|(a, b)| a.dist(*b)).fold(0.0, f64::max) / want.peak_displacement.value;
    println!("the two roads differ by {miss:.1e}");
    assert!(miss < 1e-5);
}

/// `m` cells to 1 mm, two steel blocks 2 w x h in plane strain, one falling away x^2 / 200, pressed together by `by` and pushed sideways
/// by each of `pushed`, the push then within that share of the closed form's highest.
fn cattaneo(m: usize, (w, h): (f64, f64), grow: f64, by: f64, pushed: &[(f64, f64)]) {
    let st = lib("steel-s235");
    let (e, nu) = (st.field(Field::Young).unwrap().value(), st.field(Field::Poisson).unwrap().value());
    let (es, mu, t) = (e / (2.0 * (1.0 - nu * nu)), 0.3, 1.0 / m as f64);
    let wider = |from: Vec<f64>, end: f64| {
        let (mut v, mut s) = (from, t);
        while *v.last().unwrap() < end {
            s *= grow;
            let x = v.last().unwrap() + s;
            v.push(if x > 0.8 * end { end } else { x });
        }
        v
    };
    let xs = wider(steps(0.0, if m < 8 { 1.0 } else { 1.5 }, if m < 8 { m } else { 3 * m / 2 }), w);
    let xs: Vec<f64> = xs.iter().skip(1).rev().map(|x| -x).chain(xs.iter().copied()).collect();
    let d = wider(vec![0.0, t], h);
    let z: Vec<f64> = d.iter().rev().map(|x| h - x).chain(d.iter().skip(1).map(|x| h + x)).collect();
    let p = pieces(vec![boxb([-w, 0.0, 0.0], [w, t, h]), boxb([-w, 0.0, h], [w, t, 2.0 * h])], [&xs, &[0.0, t], &z], |c| (c.z > h) as usize, |x| x);
    for &(dx, off) in pushed {
        let mut s = p.study(&[&st, &st]);
        for b in 0..2 {
            for y in [0.0, t] {
                s.supports.push((b, Support::Roller { face: name_where(&p.mesh[b], |x| x.y == y) }));
            }
        }
        s.supports.push((0, Support::Fixed { face: name_where(&p.mesh[0], |x| x.z == 0.0) }));
        s.supports.push((1, Support::Moved { face: name_where(&p.mesh[1], |x| x.z == 2.0 * h), by: Vec3::new(dx, 0.0, -by) }));
        s.contacts = rubbing(mu, 0.0);
        s.contacts[0].crown = Some(|x| x.x * x.x / 200.0);
        let r = run(&s).unwrap();
        lawful(&r, mu);
        let on: Vec<_> = r.contacts[0].corners.iter().filter(|k| k.closed).map(|k| (k.at, k.pressure.unwrap() * k.area, -k.side.unwrap().x, k.area)).collect();
        let (n, q) = on.iter().fold((0.0, 0.0), |(n, q), k| (n + k.1 / t, q + k.2 / t));
        let a = (4.0 * n * 100.0 / (std::f64::consts::PI * es)).sqrt();
        let c = a * (1.0 - q / (mu * n)).sqrt();
        let top = mu * 2.0 * n / (std::f64::consts::PI * a);
        let f = |x: f64, c: f64| (1.0 - x * x / c / c).max(0.0).sqrt();
        let stuck = on.iter().filter(|k| k.0.y == 0.0 && k.2 < mu * k.1 * (1.0 - 1e-4)).map(|k| k.0.x.abs()).fold(0.0, f64::max);
        let worst = on.iter().filter(|k| k.0.y == 0.0).map(|k| (k.2 / k.3 - top * (f(k.0.x, a) - c / a * f(k.0.x, c))).abs()).fold(0.0, f64::max) / top;
        let middle = on.iter().filter(|k| k.0 == Vec3::new(0.0, 0.0, h)).map(|k| k.2 / k.3 / (top * (1.0 - c / a)) - 1.0).next().unwrap();
        println!("P {n:.2}, Q {q:.2} N/mm: pressed to {a:.4}, stuck to {stuck:.3}, by hand {c:.4}; the push is off by {:.1} % at worst, {:.1} % in the middle", 100.0 * worst, 100.0 * middle);
        assert!((stuck - c).abs() <= t, "{stuck} against {c}");
        assert!(worst < off && middle.abs() < if m < 8 { 0.06 } else { 0.01 });
    }
}

#[test]
fn hertz_pushed_sideways_sticks_where_mindlin_says() {
    cattaneo(4, (16.0, 16.0), 2.0, 0.0125, &[(0.001, 0.3), (0.002, 0.3)]);
}

/// MEASURED: stuck to 0.875, 0.750 and 0.750 (by hand 0.859, 0.792, 0.720), the push 10.7, 5.5 and 5.6 % off at the outermost corner.
#[test]
#[ignore = "release: 8 cells a millimetre"]
fn hertz_pushed_sideways_on_a_finer_mesh() {
    cattaneo(8, (30.0, 30.0), 1.5, 0.016, &[(0.001, 0.12), (0.002, 0.07), (0.003, 0.07)]);
}

#[test]
fn what_friction_refuses() {
    let st = lib("steel-s235");
    let p = slabs();
    let down = || vec![Load::Pressure { face: name_where(&p.mesh[1], |x| x.z == 14.0), p: 7.0 }];
    for (mu, slides) in [(0.0, false), (-0.1, false), (f64::NAN, false), (0.1, true)] {
        let mut s = stood(&p, &st, mu, down());
        s.contacts[0].slides = slides;
        let e = run(&s).unwrap_err();
        assert!(matches!(e, FeaError::Contact { what, .. } if what.contains("friction coefficient")), "{e}");
    }
    // Pulled off: friction needs something that presses.
    let e = run(&stood(&p, &st, 0.3, vec![Load::Pressure { face: name_where(&p.mesh[1], |x| x.z == 14.0), p: -7.0 }])).unwrap_err();
    println!("{e}");
    assert!(matches!(e, FeaError::ContactLifts { body: 1 }), "{e}");
    // A block in a corner: two faces meet at an edge.
    use sketch_core::Profile;
    let angle = Profile { outer: bench::lines(&[(0.0, 0.0), (20.0, 0.0), (20.0, 10.0), (10.0, 10.0), (10.0, 20.0), (0.0, 20.0), (0.0, 10.0)]), holes: vec![] };
    let g = steps(0.0, 20.0, 4);
    let c = pieces(vec![body(&angle, 0.0, 5.0), boxb([10.0, 10.0, 0.0], [20.0, 20.0, 5.0])], [&g, &g, &[0.0, 5.0]], |c| (c.x > 10.0 && c.y > 10.0) as usize, |x| x);
    let mut s = c.study(&[&st, &st]);
    s.supports.push((0, Support::Fixed { face: name_where(&c.mesh[0], |x| x.y == 0.0) }));
    s.loads = vec![(1, Load::Force { face: name_where(&c.mesh[1], |x| x.y == 20.0), total: Vec3::Y * -300.0 })];
    s.contacts = rubbing(0.3, 0.0);
    let r = run(&s).unwrap();
    println!("a block in a square corner is answered (SR1796): {:?}", r.contacts[0].rub);
    assert!(r.contacts[0].rub.unwrap().edge.is_some() && r.history.is_some(), "worked out on its corners");
    // What stays refused of edges: tests/edge.rs.
    s.contacts[0].mu = None;
    assert!(run(&s).is_ok(), "gripping it is answered as before");
}
