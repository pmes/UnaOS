// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-CONTACT (SR1634): bodies that touch without being glued, against closed forms.
//! * PRESS FIT: a steel ring in an aluminium one, 0.02 mm of interference on the diameter: Lame's compound cylinder, plane
//!   strain, both materials' E and nu: the pressure and both hoop stresses.
//! * TWO BLOCKS pressed together: P / A everywhere, to rounding.
//! * HERTZ, a line contact as Hertz posed it (two flats, one falling away as x^2 / 2R): the peak pressure and the half width.
//! * A PIN IN A HOLE, loose and tight, pushed sideways: the same answer from every contact open and from every one closed.
//! Each settled state is checked, not assumed: no closed corner pulls, no open one crosses.

mod bench;
mod bonded_common;
use bench::{name_where, quarter_annulus};
use bonded_common::*;
use fea_core::bonded::{BondedResult, BondedStudy, run};
use fea_core::contact::{Contact, Reuse};
use fea_core::{FeaError, Load, Precond, Road, Support};
use geom_core::Vec3;
use material_core::{Field, Material};

fn eg(m: &Material) -> (f64, f64) {
    (m.field(Field::Young).unwrap().value(), m.field(Field::Poisson).unwrap().value())
}

/// Two rings, quarter turn, a the bore, c the face between, b the outside; `nr` cells each.
fn rings(r: [f64; 3], nr: usize, nt: usize, h: f64) -> Pieces {
    let q = std::f64::consts::FRAC_PI_2;
    let rs: Vec<f64> = steps(r[0], r[1], nr).into_iter().chain(steps(r[1], r[2], nr).into_iter().skip(1)).collect();
    let (ri, ro) = (quarter_annulus(r[0], r[1]), quarter_annulus(r[1], r[2]));
    pieces(vec![body(&ri, 0.0, h), body(&ro, 0.0, h)], [&rs, &steps(0.0, q, nt), &steps(0.0, h, 1)], move |x| (x.x > r[1]) as usize, move |x| {
        let (c, s) = if x.y == 0.0 { (1.0, 0.0) } else if x.y == q { (0.0, 1.0) } else { (x.y.cos(), x.y.sin()) };
        Vec3::new(x.x * c, x.x * s, x.z)
    })
}

/// The two cut planes and the bottom (`top` too: plane strain) of both bodies on rollers.
fn quarter(p: &Pieces, s: &mut BondedStudy, h: f64, top: bool) {
    for b in 0..2 {
        for (k, on) in [(|x: Vec3, _| x.x == 0.0) as fn(Vec3, f64) -> bool, |x, _| x.y == 0.0, |x, _| x.z == 0.0, |x, h| x.z == h].into_iter().enumerate() {
            if k < 3 || top {
                s.supports.push((b, Support::Roller { face: name_where(&p.mesh[b], |x| on(x, h)) }));
            }
        }
    }
}

fn checked(r: &BondedResult) {
    for c in &r.contacts {
        println!("  contact {:?}: {} of {} mm2 pressed, {:.4} N, {} passes; strongest pull {:.1e} of the largest force, deepest crossing {:.1e} mm", c.bodies, c.pressed, c.area, c.force, c.passes, c.pull, c.cross);
        assert!(c.pull <= fea_core::contact::PULL_REL && c.cross <= 1e-9, "the settled state");
    }
    println!("  road {:?} {:?}, {} iterations, fell back {}, balance {:.1e}", r.cost.road, r.cost.precond, r.cost.iterations, r.cost.fell_back, r.balance.force_rel);
}

#[test]
fn a_press_fit_answers_lame() {
    let (st, al) = (lib("steel-s235"), lib("al-6061-t6"));
    let (a, c, b, over) = (10.0f64, 15.0f64, 20.0f64, 0.01f64);
    let ((e1, n1), (e2, n2)) = (eg(&st), eg(&al));
    let (e1, n1, e2, n2) = (e1 / (1.0 - n1 * n1), n1 / (1.0 - n1), e2 / (1.0 - n2 * n2), n2 / (1.0 - n2));
    let q = over / (c / e2 * ((b * b + c * c) / (b * b - c * c) + n2) + c / e1 * ((c * c + a * a) / (c * c - a * a) - n1));
    let hoop = |r: f64, inner: bool| if inner { -q * c * c / (c * c - a * a) * (1.0 + a * a / r / r) } else { q * c * c / (b * b - c * c) * (1.0 + b * b / r / r) };
    for slides in [false, true] {
        let p = rings([a, c, b], 5, 8, 3.0);
        let mut s = p.study(&[&st, &al]);
        quarter(&p, &mut s, 3.0, true);
        s.contacts = vec![Contact { bodies: [0, 1], slides, mu: None, over, crown: None, conductance: None }];
        let r = run(&s).unwrap();
        checked(&r);
        let k = &r.contacts[0];
        let (lo, hi) = (k.lowest().unwrap().0, k.highest().unwrap().0);
        println!("slides {slides}: pressure {lo:.4} to {hi:.4} MPa, mean {:.4}, Lame {q:.4}", k.mean());
        assert!((lo / q - 1.0).abs() < 2e-3 && (hi / q - 1.0).abs() < 2e-3);
        assert_eq!(k.pressed, k.area);
        let mut worst = [0.0f64; 2];
        for i in 0..2 {
            for (n, x) in p.mesh[i].nodes.iter().enumerate().filter(|x| x.1.y == 0.0) {
                worst[i] = worst[i].max((r.bodies[i].result.nodal_stress[n][1] - hoop(x.x, i == 0)).abs());
            }
        }
        println!("hoop: shaft {:.3} at the bore, sleeve {:.3} at the fit; worst misses {:.3} and {:.3} MPa", hoop(a, true), hoop(c, false), worst[0], worst[1]);
        assert!(worst[0] < 0.02 * hoop(a, true).abs() && worst[1] < 0.02 * hoop(c, false));
        // The rim of the contact is named in both bodies; no figure is given without it.
        for b in &r.bodies {
            let x = b.settled.as_ref().expect("the rim is a place");
            let said = x.away_words("the factor", &|id| format!("face {}", id.0));
            println!("{said}");
            assert!(x.places.iter().any(|p| p.kind == fea_core::settled::Kind::Contact) && said.contains("the rim of the contact on face"), "{said}");
        }
        // The second body first is the same fit.
        let mut t = s.clone();
        t.contacts[0].bodies = [1, 0];
        let m = run(&t).unwrap().contacts[0].mean();
        assert!((m / k.mean() - 1.0).abs() < 1e-9, "{m}");
    }
}

/// 10 x 10 x 10 of steel under the same of aluminium, sides free, corner rollers.
fn blocks() -> Pieces {
    let g = steps(0.0, 10.0, 3);
    let zs: Vec<f64> = steps(0.0, 10.0, 2).into_iter().chain(steps(10.0, 20.0, 2).into_iter().skip(1)).collect();
    pieces(vec![boxb([0.0; 3], [10.0, 10.0, 10.0]), boxb([0.0, 0.0, 10.0], [10.0, 10.0, 20.0])], [&g, &g, &zs], |c| (c.z > 10.0) as usize, |x| x)
}

fn stood<'a>(p: &'a Pieces, m: &[&'a Material]) -> BondedStudy<'a> {
    let mut s = p.study(m);
    for b in 0..2 {
        s.supports.push((b, Support::Roller { face: name_where(&p.mesh[b], |x| x.x == 0.0) }));
        s.supports.push((b, Support::Roller { face: name_where(&p.mesh[b], |x| x.y == 0.0) }));
    }
    s.supports.push((0, Support::Roller { face: name_where(&p.mesh[0], |x| x.z == 0.0) }));
    s.contacts = vec![Contact { bodies: [0, 1], slides: true, mu: None, over: 0.0, crown: None, conductance: None }];
    s
}

#[test]
fn two_blocks_pressed_together_carry_p_over_a() {
    let (st, al) = (lib("steel-s235"), lib("al-6061-t6"));
    let p = blocks();
    for (precond, road) in [(Precond::Sa, Road::Auto), (Precond::Sa, Road::Pcg), (Precond::Ic0, Road::Pcg)] {
        let mut s = stood(&p, &[&st, &al]);
        (s.precond, s.road) = (precond, road);
        s.loads = vec![(1, Load::Pressure { face: name_where(&p.mesh[1], |x| x.z == 20.0), p: 7.0 })];
        let r = run(&s).unwrap();
        checked(&r);
        let k = &r.contacts[0];
        println!("{:.10} to {:.10} MPa; {} N", k.lowest().unwrap().0, k.highest().unwrap().0, k.force);
        assert!((k.lowest().unwrap().0 - 7.0).abs() < 1e-6 && (k.highest().unwrap().0 - 7.0).abs() < 1e-6);
        assert!((k.force - 700.0).abs() < 1e-5);
        assert!((r.peak_displacement.value - 7.0 * 10.0 * (1.0 / eg(&st).0 + 1.0 / eg(&al).0)).abs() < 1e-3 * r.peak_displacement.value + 1e-3);
    }
}

#[test]
fn a_body_that_is_loose_or_pulled_off_is_named() {
    let st = lib("steel-s235");
    let p = blocks();
    let top = name_where(&p.mesh[1], |x| x.z == 20.0);
    // Pulled up: nothing holds the upper block down.
    let mut s = stood(&p, &[&st, &st]);
    s.loads = vec![(1, Load::Pressure { face: top.clone(), p: -7.0 })];
    let e = run(&s).unwrap_err();
    println!("{e}");
    assert!(matches!(e, FeaError::ContactLifts { body: 1 }), "{e}");
    // Pressed instead, one material twice: the rim is still a place (glued, it would be none).
    s.loads = vec![(1, Load::Pressure { face: top.clone(), p: 7.0 })];
    let r = run(&s).unwrap();
    assert!(r.bodies.iter().all(|b| b.settled.as_ref().is_some_and(|x| x.places.iter().any(|p| p.kind == fea_core::settled::Kind::Contact))));
    // A point where the bodies touch holds the body it is on: here the upper one, the lower free to move under it.
    let at = Vec3::new(0.0, 0.0, 10.0);
    s.supports.push((1, Support::Point { at, axes: [false, false, true] }));
    let r = run(&s).unwrap();
    let put = |b: usize| r.bodies[b].result.displacement[p.mesh[b].nodes.iter().position(|x| x.dist(at) < 1e-9).unwrap()].z;
    println!("held at the corner: upper {:.2e}, lower {:.2e}", put(1), put(0));
    assert!(put(1) == 0.0 && put(0) < 0.0);
    // No side support: free to slide on the face.
    let mut s = stood(&p, &[&st, &st]);
    s.supports.retain(|x| x.0 == 0);
    s.loads = vec![(1, Load::Pressure { face: top, p: 7.0 })];
    let e = run(&s).unwrap_err();
    println!("{e}");
    assert!(matches!(&e, FeaError::ContactLoose { body: 1, .. }), "{e}");
    // An interference needs a round face.
    let mut t = stood(&p, &[&st, &st]);
    t.contacts[0].over = 0.01;
    let e = run(&t).unwrap_err();
    println!("{e}");
    assert!(matches!(&e, FeaError::Contact { bodies: [0, 1], .. }), "{e}");
}

/// A pin of r 10 (bored to r 5) in a ring to r 30, the half above y 0; the ring's outside is fixed, the pin's bore pushed
/// along x.
fn pin(nr: usize, nt: usize) -> Pieces {
    let q = std::f64::consts::PI;
    let rs: Vec<f64> = steps(5.0, 10.0, nr).into_iter().chain(steps(10.0, 30.0, 2 * nr).into_iter().skip(1)).collect();
    // The quarter rings' surfaces are the half's: a boundary triangle is named by the surface it lies on.
    pieces(vec![body(&quarter_annulus(5.0, 10.0), 0.0, 3.0), body(&quarter_annulus(10.0, 30.0), 0.0, 3.0)], [&rs, &steps(0.0, q, nt), &steps(0.0, 3.0, 1)], |x| (x.x > 10.0) as usize, move |x| {
        let (c, s) = if x.y == 0.0 { (1.0, 0.0) } else if x.y == q { (-1.0, 0.0) } else { (x.y.cos(), x.y.sin()) };
        Vec3::new(x.x * c, x.x * s, x.z)
    })
}

fn pinned<'a>(p: &'a Pieces, m: &[&'a Material], over: f64, push: Option<f64>) -> BondedStudy<'a> {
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
    s.contacts = vec![Contact { bodies: [0, 1], slides: true, mu: None, over, crown: None, conductance: None }];
    s
}

#[test]
fn a_pin_pushed_sideways_settles_to_one_answer_from_either_start() {
    let (st, al) = (lib("steel-s235"), lib("al-6061-t6"));
    let p = pin(2, 12);
    for (over, push) in [(0.0, None), (-0.01, None), (0.002, None), (0.0, Some(500.0)), (-0.01, Some(500.0))] {
        let mut s = pinned(&p, &[&st, &al], over, push);
        let one = run(&s).unwrap();
        s.start_open = true;
        let two = run(&s).unwrap();
        println!("over {over}, push {push:?}: from closed, then from open");
        checked(&one);
        checked(&two);
        let states = |r: &BondedResult| r.contacts[0].corners.iter().map(|c| c.closed).collect::<Vec<_>>();
        assert_eq!(states(&one), states(&two));
        let most = one.peak_displacement.value;
        let miss = one.displacement.iter().zip(&two.displacement).map(|(a, b)| a.dist(*b)).fold(0.0, f64::max) / most;
        println!("  the two answers differ by {miss:.1e} of the largest move");
        assert!(miss < 1e-6);
        if let Some(f) = push {
            let c = &one.contacts[0];
            // The push comes back through the face: sum of p n over it (the hats' own places) and through the ring's support.
            let back = one.reactions.supports.iter().map(|x| x.force).fold(Vec3::ZERO, |a, b| a + b);
            assert!((back.x + f).abs() < 1e-6 * f);
            assert!(c.pressed < c.area && c.highest().unwrap().1.x > 9.9, "pressed ahead, open behind");
            println!("  highest {:.2} MPa at {:?}", c.highest().unwrap().0, c.highest().unwrap().1);
        }
    }
}

#[test]
fn too_many_passes_and_a_stop_are_refusals() {
    let st = lib("steel-s235");
    let p = pin(1, 6);
    let s = pinned(&p, &[&st, &st], 0.0, None);
    let e = fea_core::bonded::run_watched(&s, &mut |p| p.stage < fea_core::Stage::Factoring).unwrap_err();
    assert!(matches!(e, FeaError::Stopped { .. }), "{e}");
    let mut t = s.clone();
    t.budget = 200_000;
    assert!(matches!(run(&t).unwrap_err(), FeaError::TooLarge { .. }));
    // Two passes are not enough for the pin (it takes three): refused with the count.
    let mut few = s.clone();
    few.most_passes = 2;
    let e = run(&few).unwrap_err();
    println!("{e}");
    assert!(matches!(e, FeaError::ContactNotSettled { passes: 2, flips } if flips > 0), "{e}");
    // An iterative road that cannot answer falls to the direct one, and says so; the answer is the direct road's.
    let mut u = s.clone();
    u.road = Road::Envelope;
    let want = run(&u).unwrap();
    (u.road, u.most_iterations) = (Road::Pcg, Some(2));
    let got = run(&u).unwrap();
    println!("fell back {}, road {:?}", got.cost.fell_back, got.cost.road);
    assert!(got.cost.fell_back && got.cost.road == Road::Envelope && got.displacement == want.displacement);
    // Without a contact the same cap is a named refusal, as it was.
    u.contacts.clear();
    assert!(matches!(run(&u).unwrap_err(), FeaError::Solve(_)));
}

/// Hertz's line contact, `m` cells to the half width of 1: two 40 x 40 blocks in plane strain, one falling away x^2 / 200.
fn hertz(m: usize) -> (Pieces, f64, f64) {
    let (w, h) = (40.0f64, 40.0f64);
    let mut xs = steps(0.0, 2.0, 2 * m);
    let mut s = 1.0 / m as f64;
    while *xs.last().unwrap() < w {
        s *= 1.5;
        let x = xs.last().unwrap() + s;
        xs.push(if x > 0.8 * w { w } else { x });
    }
    let mut d = vec![0.0f64];
    let mut s = 1.0 / m as f64;
    while *d.last().unwrap() < h {
        let x = d.last().unwrap() + s;
        d.push(if x > 0.8 * h { h } else { x });
        s *= 1.5;
    }
    let mut z: Vec<f64> = d.iter().rev().map(|x| h - x).collect();
    z.extend(d.iter().skip(1).map(|x| h + x));
    let t = 1.0 / m as f64;
    let p = pieces(vec![boxb([0.0; 3], [w, t, h]), boxb([0.0, 0.0, h], [w, t, 2.0 * h])], [&xs, &[0.0, t], &z], |c| (c.z > 40.0) as usize, |x| x);
    (p, t, w)
}

fn hertz_at(m: usize, road: Road) {
    hertz_by(m, road, Reuse::Cheaper);
}

fn hertz_by(m: usize, road: Road, reuse: Reuse) -> Vec<Vec3> {
    let (st, al) = (lib("steel-s235"), lib("al-6061-t6"));
    let ((e1, n1), (e2, n2)) = (eg(&st), eg(&al));
    let es = 1.0 / ((1.0 - n1 * n1) / e1 + (1.0 - n2 * n2) / e2);
    let load = std::f64::consts::PI * es / (4.0 * 100.0);
    let want = 2.0 * load / std::f64::consts::PI;
    let (p, t, w) = hertz(m);
    let mut s = p.study(&[&st, &al]);
    for b in 0..2 {
        for on in [(|x: Vec3, _| x.x == 0.0) as fn(Vec3, f64) -> bool, |x, _| x.y == 0.0, |x, t| x.y == t] {
            s.supports.push((b, Support::Roller { face: name_where(&p.mesh[b], |x| on(x, t)) }));
        }
    }
    s.supports.push((0, Support::Roller { face: name_where(&p.mesh[0], |x| x.z == 0.0) }));
    s.loads = vec![(1, Load::Pressure { face: name_where(&p.mesh[1], |x| x.z == 80.0), p: load / 2.0 / w })];
    s.contacts = vec![Contact { bodies: [0, 1], slides: true, mu: None, over: 0.0, crown: Some(|x| x.x * x.x / 200.0), conductance: None }];
    (s.road, s.reuse) = (road, reuse);
    let t0 = std::time::Instant::now();
    let r = run(&s).unwrap();
    println!("{m} cells a half width, {road:?}, reuse {reuse:?}: {:.1} s", t0.elapsed().as_secs_f64());
    checked(&r);
    let c = &r.contacts[0];
    println!("  {} of {} passes from the first one's factor, {:.1e} mm off the whole solve; {} MB", c.reused, c.passes, c.apart, r.cost.bytes >> 20);
    let top = c.highest().unwrap().0;
    let edge = c.corners.iter().filter(|k| k.closed).map(|k| k.at.x).fold(0.0, f64::max);
    println!("  peak {top:.2} against {want:.2} MPa ({:+.2} %), pressed to x {edge:.3} against 1", 100.0 * (top / want - 1.0));
    // MEASURED (sr1634.md): the peak reads low by 3.4 % at 2 cells a half width, 1.5 % at 3, 0.7 % at 6, 0.6 % at 12 (what is
    // left is the blocks' end at 40 half widths). THE TOLERANCE, m cells: 1 % + 10 % / m^2; the width, one cell.
    assert!((top / want - 1.0).abs() < 0.01 + 0.10 / (m * m) as f64 && (edge - 1.0).abs() <= 1.0 / m as f64 + 1e-9);
    assert!((c.force - load / 2.0 * t).abs() < 1e-6 * load);
    r.displacement
}

/// CONTACT-PASS-COST (SR1635): what one factor for all the passes saves, and that it changes no bit.
#[test]
#[ignore = "release: 11,439 to 34,821 DOF on the direct road, twice"]
fn what_one_factor_saves_on_hertz() {
    for m in [3, 6, 12] {
        assert!(hertz_by(m, Road::Envelope, Reuse::Never) == hertz_by(m, Road::Envelope, Reuse::Cheaper), "{m}");
    }
}

#[test]
fn a_hertz_line_reads_its_peak_and_its_width() {
    hertz_at(2, Road::Auto);
}

#[test]
#[ignore = "release: 13,950 to 40,734 DOF, up to 12 passes"]
fn hertz_as_the_mesh_is_refined() {
    for m in [3, 6, 12] {
        for road in [Road::Pcg, Road::Envelope] {
            hertz_at(m, road);
        }
    }
}

/// CONDITION 1 of the arc: what a contact does to smoothed aggregation, beside the SAME mesh and loads glued: stretched
/// (Hertz's) and even (two blocks), and a press fit.
#[test]
#[ignore = "release: up to 98,000 DOF, one size at a time"]
fn smoothed_aggregation_beside_the_same_bodies_glued() {
    let (st, al) = (lib("steel-s235"), lib("al-6061-t6"));
    let show = |what: &str, mut s: BondedStudy| {
        s.road = Road::Pcg;
        for contact in [false, true] {
            let mut t = s.clone();
            if !contact {
                t.contacts.clear();
            }
            let t0 = std::time::Instant::now();
            let r = run(&t).unwrap();
            let passes = r.contacts.first().map_or(1, |c| c.passes);
            println!(
                "{what} {}: {} DOF, {} iterations in the last of {passes} passes, {:?}, fell back {}, {:.1} s, {} MB",
                if contact { "touching" } else { "glued" }, r.cost.dofs, r.cost.iterations, r.cost.precond, r.cost.fell_back, t0.elapsed().as_secs_f64(), r.cost.bytes >> 20
            );
        }
    };
    for m in [3, 6] {
        let (p, t, w) = hertz(m);
        let mut s = p.study(&[&st, &al]);
        for b in 0..2 {
            for on in [(|x: Vec3, _| x.x == 0.0) as fn(Vec3, f64) -> bool, |x, _| x.y == 0.0, |x, t| x.y == t] {
                s.supports.push((b, Support::Roller { face: name_where(&p.mesh[b], |x| on(x, t)) }));
            }
        }
        s.supports.push((0, Support::Roller { face: name_where(&p.mesh[0], |x| x.z == 0.0) }));
        s.loads = vec![(1, Load::Pressure { face: name_where(&p.mesh[1], |x| x.z == 80.0), p: 1.0 / w })];
        s.contacts = vec![Contact { bodies: [0, 1], slides: true, mu: None, over: 0.0, crown: Some(|x| x.x * x.x / 200.0), conductance: None }];
        show(&format!("stretched, {m} cells a half width,"), s);
    }
    for n in [6usize, 9, 14] {
        let g = steps(0.0, 10.0, n);
        let zs: Vec<f64> = steps(0.0, 10.0, n).into_iter().chain(steps(10.0, 20.0, n).into_iter().skip(1)).collect();
        let p = pieces(vec![boxb([0.0; 3], [10.0, 10.0, 10.0]), boxb([0.0, 0.0, 10.0], [10.0, 10.0, 20.0])], [&g, &g, &zs], |c| (c.z > 10.0) as usize, |x| x);
        let mut s = stood(&p, &[&st, &al]);
        s.loads = vec![(1, Load::Pressure { face: name_where(&p.mesh[1], |x| x.z == 20.0), p: 7.0 })];
        show(&format!("even blocks, {n} cells a side,"), s);
    }
    for (nr, nt) in [(5, 8), (10, 16)] {
        let p = rings([10.0, 15.0, 20.0], nr, nt, 3.0);
        for slides in [false, true] {
            let mut s = p.study(&[&st, &al]);
            quarter(&p, &mut s, 3.0, true);
            s.loads = vec![(1, Load::Pressure { face: name_where(&p.mesh[1], |x| (x.x.hypot(x.y) - 20.0).abs() < 1e-9), p: 1.0 })];
            s.contacts = vec![Contact { bodies: [0, 1], slides, mu: None, over: 0.01, crown: None, conductance: None }];
            show(&format!("press fit {nr} x {nt}, slides {slides},"), s);
        }
    }
}

/// What the direct road costs a contact on a SOLID mesh, beside smoothed aggregation: its work and bytes as it states them, and
/// the time up to 41,154 DOF (past that the estimate alone, stopped before the factor).
#[test]
#[ignore = "release: 41,154 DOF on the direct road, the estimate at 146,334"]
fn the_direct_road_on_a_solid_contact() {
    let (st, al) = (lib("steel-s235"), lib("al-6061-t6"));
    for n in [6usize, 9, 14] {
        let g = steps(0.0, 10.0, n);
        let zs: Vec<f64> = steps(0.0, 10.0, n).into_iter().chain(steps(10.0, 20.0, n).into_iter().skip(1)).collect();
        let p = pieces(vec![boxb([0.0; 3], [10.0, 10.0, 10.0]), boxb([0.0, 0.0, 10.0], [10.0, 10.0, 20.0])], [&g, &g, &zs], |c| (c.z > 10.0) as usize, |x| x);
        let mut s = stood(&p, &[&st, &al]);
        s.loads = vec![(1, Load::Pressure { face: name_where(&p.mesh[1], |x| x.z == 20.0), p: 7.0 })];
        for road in [Road::Pcg, Road::Envelope] {
            s.road = road;
            let mut work = None;
            let t0 = std::time::Instant::now();
            let r = fea_core::bonded::run_watched(&s, &mut |p| {
                work = work.or(p.work);
                !(n > 9 && road == Road::Envelope && p.work.is_some())
            });
            let t = t0.elapsed().as_secs_f64();
            println!("{n} a side, {road:?}: work {:.1e}, {t:.1} s, {}", work.unwrap_or(0.0), r.map_or_else(|e| format!("{e}"), |r| format!("{} DOF, {} MB, {} passes", r.cost.dofs, r.cost.bytes >> 20, r.contacts[0].passes)));
        }
    }
}

/// The road a contact study takes on Auto: direct where its bytes and its work fit (past the work a study of glued bodies
/// allows), iterative on a lower budget. Stopped at the first stage of the road: the choice is what is read.
#[test]
fn a_contact_goes_direct_where_it_fits() {
    let (st, al) = (lib("steel-s235"), lib("al-6061-t6"));
    let n = 5;
    let g = steps(0.0, 10.0, n);
    let zs: Vec<f64> = steps(0.0, 10.0, n).into_iter().chain(steps(10.0, 20.0, n).into_iter().skip(1)).collect();
    let p = pieces(vec![boxb([0.0; 3], [10.0, 10.0, 10.0]), boxb([0.0, 0.0, 10.0], [10.0, 10.0, 20.0])], [&g, &g, &zs], |c| (c.z > 10.0) as usize, |x| x);
    let mut s = stood(&p, &[&st, &al]);
    s.loads = vec![(1, Load::Pressure { face: name_where(&p.mesh[1], |x| x.z == 20.0), p: 7.0 })];
    let road = |s: &BondedStudy| {
        let (mut stage, mut work) = (None, None);
        let e = fea_core::bonded::run_watched(s, &mut |p| {
            let at = p.stage == fea_core::Stage::Factoring || p.stage == fea_core::Stage::Iterating;
            if at {
                (stage, work) = (Some(p.stage), p.work);
            }
            !at
        });
        assert!(matches!(e, Err(FeaError::Stopped { .. })));
        (stage.unwrap(), work)
    };
    let (stage, work) = road(&s);
    println!("touching: {stage:?}, work {work:?}");
    assert_eq!(stage, fea_core::Stage::Factoring);
    assert!(work.unwrap() > fea_core::ENVELOPE_FLOPS && work.unwrap() <= fea_core::CONTACT_FLOPS);
    let mut low = s.clone();
    // Megabyte by megabyte down: direct to a budget, iterative under it.
    let turn = (10..64).rev().find(|&mb| {
        low.budget = mb << 20;
        road(&low).0 == fea_core::Stage::Iterating
    });
    println!("touching, iterative from {turn:?} MB down");
    assert!(turn.is_some_and(|mb| mb > 15), "{turn:?}");
    s.contacts.clear();
    println!("glued: {:?}", road(&s));
    assert_eq!(road(&s).0, fea_core::Stage::Iterating, "a glued study keeps its own boundary");
}

/// The work of Hertz's pass at 12 cells a half width, as the direct road states it.
#[test]
#[ignore = "release: 34,821 DOF, stopped before the factor"]
fn the_work_of_a_hertz_pass() {
    let (st, al) = (lib("steel-s235"), lib("al-6061-t6"));
    for m in [3, 6, 12] {
        let (p, t, _) = hertz(m);
        let mut s = p.study(&[&st, &al]);
        for b in 0..2 {
            for on in [(|x: Vec3, _| x.x == 0.0) as fn(Vec3, f64) -> bool, |x, _| x.y == 0.0, |x, t| x.y == t] {
                s.supports.push((b, Support::Roller { face: name_where(&p.mesh[b], |x| on(x, t)) }));
            }
        }
        s.supports.push((0, Support::Roller { face: name_where(&p.mesh[0], |x| x.z == 0.0) }));
        s.loads = vec![(1, Load::Pressure { face: name_where(&p.mesh[1], |x| x.z == 80.0), p: 1.0 })];
        s.contacts = vec![Contact { bodies: [0, 1], slides: true, mu: None, over: 0.0, crown: None, conductance: None }];
        s.road = Road::Envelope;
        let mut work = None;
        let _ = fea_core::bonded::run_watched(&s, &mut |p| {
            work = work.or(p.work);
            p.work.is_none()
        });
        println!("{m} cells: {work:?} multiply-adds");
    }
}

/// An angle piece (a floor and a wall, 10 thick) with a block in its corner; `lean` tilts the wall's face and all above the
/// floor by that much a millimetre.
fn corner(lean: f64) -> Pieces {
    use sketch_core::Profile;
    let at = |x: f64, y: f64| (if y > 10.0 { x + lean * (y - 10.0) } else { x }, y);
    let angle = Profile { outer: bench::lines(&[at(0.0, 0.0), at(20.0, 0.0), at(20.0, 10.0), at(10.0, 10.0), at(10.0, 20.0), at(0.0, 20.0), at(0.0, 10.0)]), holes: vec![] };
    let block = Profile { outer: bench::lines(&[at(10.0, 10.0), at(20.0, 10.0), at(20.0, 20.0), at(10.0, 20.0)]), holes: vec![] };
    let g: Vec<f64> = steps(0.0, 20.0, 4);
    pieces(vec![body(&angle, 0.0, 5.0), body(&block, 0.0, 5.0)], [&g, &g, &[0.0, 5.0]], |c| (c.x > 10.0 && c.y > 10.0) as usize, move |x| {
        let (a, b) = at(x.x, x.y);
        Vec3::new(a, b, x.z)
    })
}

#[test]
fn a_block_in_a_square_corner_presses_both_faces() {
    let (st, al) = (lib("steel-s235"), lib("al-6061-t6"));
    let study = |p: &Pieces| -> Result<BondedResult, FeaError> {
        let mut s = p.study(&[&st, &al]);
        for b in 0..2 {
            for on in [(|x: Vec3| x.z == 0.0) as fn(Vec3) -> bool, |x| x.z == 5.0] {
                s.supports.push((b, Support::Roller { face: name_where(&p.mesh[b], on) }));
            }
        }
        s.supports.push((0, Support::Fixed { face: name_where(&p.mesh[0], |x| x.y == 0.0) }));
        s.supports.push((0, Support::Roller { face: name_where(&p.mesh[0], |x| x.x == 0.0) }));
        let top = name_where(&p.mesh[1], |x| x.y == 20.0);
        s.loads = vec![(1, Load::Force { face: top, total: Vec3::Y * -300.0 }), (1, Load::Gravity { g: Vec3::X * -9810.0 * 1e6 })];
        s.contacts = vec![Contact { bodies: [0, 1], slides: true, mu: None, over: 0.0, crown: None, conductance: None }];
        run(&s)
    };
    let p = corner(0.0);
    let r = study(&p).unwrap();
    checked(&r);
    // On the floor (y 10) the push down, on the wall (x 10) the block's weight sideways: 2.7e-9 t/mm3 of 500 mm3.
    let weight = al.density().unwrap().value * 9810.0 * 1e6 * 500.0;
    println!("{:.3} N against {:.3} down and {weight:.3} sideways", r.contacts[0].force, 300.0);
    assert!((r.contacts[0].force - 300.0 - weight).abs() < 1e-6 * weight);
    // A leaning wall: the two faces meet at an edge that is not square.
    let e = study(&corner(0.5)).unwrap_err();
    println!("{e}");
    assert!(matches!(&e, FeaError::Contact { what, .. } if what.contains("not square")), "{e}");
}

#[test]
fn what_a_contact_refuses() {
    let st = lib("steel-s235");
    let what = |s: &BondedStudy, words: &str| {
        let e = run(s).unwrap_err();
        println!("{e}");
        assert!(matches!(&e, FeaError::Contact { what, .. } if what.contains(words)), "{e}");
    };
    let p = blocks();
    let mut s = stood(&p, &[&st, &st]);
    s.loads = vec![(1, Load::Pressure { face: name_where(&p.mesh[1], |x| x.z == 20.0), p: 7.0 })];
    let c = s.contacts[0];
    s.contacts = vec![Contact { bodies: [1, 1], ..c }];
    what(&s, "two different bodies");
    s.contacts = vec![c, Contact { bodies: [1, 0], ..c }];
    what(&s, "already have a contact");
    // Three slabs: the first and the last share nothing.
    let g = steps(0.0, 10.0, 1);
    let slabs = pieces((0..3).map(|k| boxb([0.0, 0.0, 10.0 * k as f64], [10.0, 10.0, 10.0 * (k + 1) as f64])).collect(), [&g, &g, &steps(0.0, 30.0, 3)], |x| (x.z / 10.0) as usize, |x| x);
    let mut t = slabs.study(&[&st, &st, &st]);
    t.contacts = vec![Contact { bodies: [0, 2], ..c }];
    what(&t, "share no face");
    // Four blocks round one edge, each in contact with its two neighbours.
    let cross = steps(0.0, 20.0, 2);
    let four = [(0.0, 0.0), (10.0, 0.0), (0.0, 10.0), (10.0, 10.0)].map(|(x, y)| boxb([x, y, 0.0], [x + 10.0, y + 10.0, 10.0]));
    let four = pieces(four.into(), [&cross, &cross, &g], |x| (x.x > 10.0) as usize + 2 * (x.y > 10.0) as usize, |x| x);
    let mut t = four.study(&[&st, &st, &st, &st]);
    t.contacts = [[0, 1], [0, 2], [1, 3], [2, 3]].map(|bodies| Contact { bodies, ..c }).into();
    what(&t, "meets another contact");
    // Two rings: a node at 45 degrees held along x on both bodies is held at a slant to a sliding face; held along x on one
    // and y on the other, a gripping one cannot follow either.
    let r = rings([10.0, 15.0, 20.0], 1, 2, 3.0);
    let at = r.mesh[0].nodes.iter().copied().find(|x| (x.x - x.y).abs() < 1e-9 && (x.x.hypot(x.y) - 15.0).abs() < 1e-9 && x.z == 0.0).unwrap();
    let mut t = r.study(&[&st, &st]);
    quarter(&r, &mut t, 3.0, false);
    let plain = t.supports.clone();
    t.contacts = vec![Contact { over: 0.01, ..c }];
    t.supports.extend([0, 1].map(|b| (b, Support::Point { at, axes: [true, false, false] })));
    what(&t, "at a slant");
    t.supports = plain;
    t.contacts[0].slides = false;
    t.supports.extend([(0, Support::Point { at, axes: [true, false, false] }), (1, Support::Point { at, axes: [false, true, false] })]);
    what(&t, "different directions");
    // Pushed 2 mm over a 10 mm face.
    let mut t = stood(&p, &[&st, &st]);
    t.supports.retain(|x| x.0 == 0 || !matches!(&x.1, Support::Roller { face } if *face == name_where(&p.mesh[1], |x| x.x == 0.0)));
    t.supports.push((1, Support::Moved { face: name_where(&p.mesh[1], |x| x.z == 20.0), by: Vec3::new(2.0, 0.0, -0.01) }));
    let e = run(&t).unwrap_err();
    println!("{e}");
    assert!(matches!(e, FeaError::ContactSlid { bodies: [0, 1], .. }), "{e}");
}

/// CONTACT-PASS-COST (SR1635): `s` on the direct road with every pass whole, and with the passes after the first from its factor:
/// the same states, the same answer to the last bit; how many passes were reused and how far the last of them stood from the
/// whole solve of its state (over the largest move).
fn from_one_factor(what: &str, s: &BondedStudy) -> BondedResult {
    let mut t = s.clone();
    (t.road, t.reuse) = (Road::Envelope, Reuse::Never);
    let whole = run(&t).unwrap();
    t.reuse = Reuse::Always;
    let from = run(&t).unwrap();
    let (a, b) = (&whole.contacts[0], &from.contacts[0]);
    let bits = |r: &BondedResult| r.displacement.iter().flat_map(|u| [u.x.to_bits(), u.y.to_bits(), u.z.to_bits()]).collect::<Vec<_>>();
    let apart = b.apart / from.peak_displacement.value;
    let open = b.corners.iter().filter(|c| !c.closed).count();
    println!("{what}: {} passes, {} from one factor; {open} of {} corners end open; the last of them {apart:.1e} off the whole solve; {} KB against {}", a.passes, b.reused, b.corners.len(), from.cost.bytes >> 10, whole.cost.bytes >> 10);
    assert_eq!(bits(&whole), bits(&from), "{what}");
    assert_eq!((a.passes, a.reused, &a.corners), (b.passes, 0, &b.corners), "{what}");
    assert!(b.passes > 1 && b.reused == b.passes - 1 && apart < 1e-9, "{what}: {} of {}, {apart:e}", b.reused, b.passes);
    // No more room than the whole passes took: the same answer, whichever pass then is whole.
    t.budget = whole.cost.bytes;
    let tight = run(&t).unwrap();
    assert!(bits(&tight) == bits(&whole) && tight.contacts[0].passes == a.passes && tight.cost.bytes <= t.budget, "{what}");
    from
}

#[test]
fn the_passes_from_one_factor_give_the_whole_passes_answer() {
    let (st, al) = (lib("steel-s235"), lib("al-6061-t6"));
    let p = pin(2, 12);
    let round = |m: &fea_core::VolMesh, r: f64| name_where(m, move |x| (x.x.hypot(x.y) - r).abs() < 1e-9);
    // Sliding: moved, pushed, tight and loose; the loose one opens more than it keeps, and closes some again.
    for (over, push) in [(0.0, None), (0.002, None), (-0.01, None), (0.0, Some(500.0))] {
        from_one_factor(&format!("a pin, {over}, {push:?}"), &pinned(&p, &[&st, &al], over, push));
    }
    // Gripping: an opened corner is free three ways.
    let mut s = pinned(&p, &[&st, &al], 0.0, Some(500.0));
    s.contacts[0].slides = false;
    from_one_factor("a pin that grips", &s);
    // The ring held round, so its nodes' frames are turned, and free along the axis but at one end.
    let mut s = pinned(&p, &[&st, &al], 0.0, Some(500.0));
    s.supports.retain(|x| !matches!(x.1, Support::Fixed { .. }));
    s.supports.push((1, Support::Cylinder { face: round(&p.mesh[1], 30.0), radial: true, axial: false, tangential: true }));
    from_one_factor("a pin in a ring held round", &s);
}

/// A block in a square corner, tipped off the wall: the nodes of the edge follow both faces, and one of the two opens.
#[test]
fn one_factor_serves_two_faces_that_meet_at_an_edge() {
    let (st, al) = (lib("steel-s235"), lib("al-6061-t6"));
    let p = corner(0.0);
    let mut s = p.study(&[&st, &al]);
    for b in 0..2 {
        for on in [(|x: Vec3| x.z == 0.0) as fn(Vec3) -> bool, |x| x.z == 5.0] {
            s.supports.push((b, Support::Roller { face: name_where(&p.mesh[b], on) }));
        }
    }
    s.supports.push((0, Support::Fixed { face: name_where(&p.mesh[0], |x| x.y == 0.0) }));
    s.supports.push((0, Support::Roller { face: name_where(&p.mesh[0], |x| x.x == 0.0) }));
    s.loads = vec![
        (1, Load::Force { face: name_where(&p.mesh[1], |x| x.y == 20.0), total: Vec3::new(120.0, -300.0, 0.0) }),
        (1, Load::Gravity { g: Vec3::X * -9810.0 * 1e4 }),
    ];
    s.contacts = vec![Contact { bodies: [0, 1], slides: true, mu: None, over: 0.0, crown: None, conductance: None }];
    let r = from_one_factor("a block in a corner", &s);
    let on = |wall: bool, closed: bool| r.contacts[0].corners.iter().filter(|c| c.closed == closed && if wall { c.at.x == 10.0 && c.at.y > 10.0 } else { c.at.y == 10.0 && c.at.x > 10.0 }).count();
    println!("  wall {} open {} pressed, floor {} open {} pressed", on(true, false), on(true, true), on(false, false), on(false, true));
    assert!(on(true, false) > 0 && on(false, true) > 0);
}

/// FEA-COULOMB (SR1795): a contact that gives no coefficient answers to the last bit what it did before there was one. The figures were
/// written by the tree at 83b8dce1a.
#[test]
fn without_a_coefficient_nothing_moves() {
    let (st, al) = (lib("steel-s235"), lib("al-6061-t6"));
    let p = pin(2, 12);
    let bits = |s: &BondedStudy| {
        let r = run(s).unwrap();
        let c = &r.contacts[0];
        let v = r.displacement.iter().flat_map(|u| [u.x, u.y, u.z]).chain(c.corners.iter().flat_map(|k| [k.pressure.unwrap_or(-1.0), k.gap])).chain([c.force, c.need.unwrap_or(-1.0)]);
        v.fold(0xcbf29ce484222325u64, |h, x| x.to_bits().to_le_bytes().iter().fold(h, |h, b| (h ^ *b as u64).wrapping_mul(0x100000001b3)))
    };
    let mut got = Vec::new();
    for (over, push) in [(0.0, None), (0.002, None), (0.0, Some(500.0))] {
        let mut s = pinned(&p, &[&st, &al], over, push);
        got.push(bits(&s));
        s.contacts[0].slides = false;
        got.push(bits(&s));
    }
    println!("{got:#x?}");
    assert_eq!(got, [0xff4195b2030daca8, 0x4180043c2188cdd0, 0x9b367ea9c9013680, 0x8acac1bbd72e1a9, 0xd86688a8d65de282, 0xaa5a33467b900c83]);
}
