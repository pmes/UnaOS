// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-WARM-SHARE (SR1907): how much of a warm study's energy may be wrong, by the energy of what makes stress and not of what grows freely.
//! * A BAR FREE TO GROW holds no stress: there is no share, no factor, and it says so. With another load on it, it is a loaded bar.
//! * HELD AT BOTH ENDS: E alpha dT, and its energy by hand.
//! * HELD BY A SPRING so soft that its stress is just under and just over the bound.
//! * A BIMETAL STRIP bends as Timoshenko says, a HOT TUBE is stressed as Lame says: the share falls as the mesh gets finer, and on the tube it is
//!   the true one.
//! * ONE FREE BODY AMONG OTHERS leaves the others as they were; a study that does not grow keeps every bit.

mod bench;
mod bonded_common;
use bench::{T, name_where, quarter_annulus, s235};
use bonded_common::*;
use fea_core::bonded::{BondedResult, BondedStudy};
use fea_core::contact::Contact;
use fea_core::estimate::FREE;
use fea_core::settled::{Free, Silent, settle};
use fea_core::{Heat, Load, Study, StudyResult, Support, energy_error, run, temperatures};
use geom_core::Vec3;
use material_core::{Basis, Field, Material, Model, Provenance, Sourced, Unit};

const DT: f64 = 100.0;

fn figure(m: &Material, f: Field) -> f64 {
    m.field(f).unwrap().value()
}

/// A bar 10 x 10 x 40 of n x n x 4n cells.
fn bar(n: usize) -> Pieces {
    let side = steps(0.0, 10.0, n);
    pieces(vec![boxb([0.0; 3], [10.0, 10.0, 40.0])], [&side, &side, &steps(0.0, 40.0, 4 * n)], |_| 0, |x| x)
}

/// Held so that it can go nowhere and grow as it likes.
fn loosely() -> Vec<Support> {
    vec![
        Support::Point { at: Vec3::ZERO, axes: [true, true, true] },
        Support::Point { at: Vec3::new(10.0, 0.0, 0.0), axes: [false, true, true] },
        Support::Point { at: Vec3::new(0.0, 10.0, 0.0), axes: [false, false, true] },
    ]
}

fn squared(s: &Study, r: &StudyResult, f: &dyn Fn(Vec3) -> [f64; 6]) -> f64 {
    energy_error(s, r, f).unwrap().iter().sum()
}

#[test]
fn a_bar_free_to_grow_has_no_share_and_says_so() {
    let mat = s235();
    for n in [1, 2] {
        let p = bar(n);
        let mut s = Study::new(&p.mesh[0], &mat, T);
        s.supports = loosely();
        s.loads = vec![Load::Temperature { delta: DT }];
        let r = run(&s).unwrap();
        let x = settle(&s, &r).unwrap().expect("something to say");
        println!("{n}: {:.2e} MPa, share {:?}, {}", r.worst.von_mises, r.estimate.relative, x.silent_words(&|_| String::new()).unwrap());
        assert!(r.worst.von_mises < 1e-6 && r.estimate.relative.is_none() && r.energy == 0.0 && r.estimate.energy_norm == 0.0);
        assert!(x.silent() == Some(Silent::Free(Free::Warm)) && x.places.is_empty());
        assert!(x.silent_words(&|_| String::new()).unwrap().contains("nothing holds it back"));
        // Pulled by 2 N besides: 0.02 MPa, a loaded bar like any other.
        s.supports = vec![Support::Roller { face: name_where(&p.mesh[0], |x| x.z == 0.0) }, Support::Point { at: Vec3::ZERO, axes: [true, true, false] }, Support::Point { at: Vec3::new(10.0, 0.0, 0.0), axes: [false, true, false] }];
        s.loads.push(Load::Force { face: name_where(&p.mesh[0], |x| x.z == 40.0), total: Vec3::Z * 2.0 });
        let r = run(&s).unwrap();
        let x = settle(&s, &r).unwrap();
        assert!(x.as_ref().is_none_or(|x| x.silent().is_none()));
        let f = x.map_or(r.safety, |x| x.safety).unwrap().factor.unwrap();
        println!("   and pulled: factor {f}, by hand {}; energy {:e}", LEFT / 0.02, r.energy);
        assert!((f / (LEFT / 0.02) - 1.0).abs() < 1e-5 && r.estimate.relative.unwrap() < 1e-5);
        assert!((r.energy / (0.02 * 0.02 * 4000.0 / 2.0 / 210_000.0) - 1.0).abs() < 1e-5);
    }
}

#[test]
fn a_bar_held_at_both_ends_has_the_energy_of_its_stress() {
    let mat = s235();
    let sigma = -210_000.0 * figure(&mat, Field::Expansion) * DT;
    for n in [1, 2] {
        let p = bar(n);
        let m = &p.mesh[0];
        let mut s = Study::new(m, &mat, T);
        s.supports = vec![
            Support::Roller { face: name_where(m, |x| x.z == 0.0) },
            Support::Roller { face: name_where(m, |x| x.z == 40.0) },
            Support::Point { at: Vec3::ZERO, axes: [true, true, false] },
            Support::Point { at: Vec3::new(10.0, 0.0, 0.0), axes: [false, true, false] },
        ];
        s.loads = vec![Load::Temperature { delta: DT }];
        let r = run(&s).unwrap();
        let hand = sigma * sigma * 4000.0 / 2.0 / 210_000.0;
        println!("{n}: {} MPa of {sigma}, energy {} of {hand}, share {:?}", r.worst.von_mises, r.energy, r.estimate.relative);
        assert!((r.worst.von_mises / sigma.abs() - 1.0).abs() < 1e-9 && (r.energy / hand - 1.0).abs() < 1e-9);
        assert!(r.estimate.relative.unwrap() < 1e-8, "an even stress: nothing is wrong");
        assert!((r.safety.unwrap().factor.unwrap() / (LEFT / sigma.abs()) - 1.0).abs() < 1e-9);
    }
}

/// Made up: E, no ratio, `grows` in 1e-6/K.
fn made(young: f64, grows: f64) -> Material {
    let mut m = lib("steel-s235");
    let of = |x: f64, u: Unit| Sourced::new(x, u, Basis::Typical, "made up for a test", Provenance::Recalled).ok();
    let Model::Isotropic(i) = &mut m.model else { panic!() };
    (i.young, i.poisson, i.expansion) = (of(young, Unit::MPa), of(0.0, Unit::One), of(grows, Unit::MicroPerK));
    m
}

/// MATERIAL-HOT (SR1913): the yield left to s235 100 K over 20 C, by EN 1993-1-2's proportional limit: 0.807 at 200 C, whole at 100.
const LEFT: f64 = 235.0 * (1.0 - 0.2 * (1.0 - 0.807));

const SLIDES: Contact = Contact { bodies: [0, 1], slides: true, mu: None, over: 0.0, crown: None, conductance: None };

/// A steel bar 40 long against a spring 10 long, between two rollers, sliding on each other: s (40 / E + 10 / Es) = 40 alpha dT.
#[test]
fn a_bar_held_by_a_soft_spring_is_free_under_the_bound_and_judged_over_it() {
    let (e, grown) = (210_000.0, 12e-6 * DT);
    // What the bound is of a stress one way, where what could not move would be pressed three ways (no ratio: 3 E eps^2).
    let bound = (3.0 * FREE).sqrt() * e * grown;
    let side = steps(0.0, 10.0, 2);
    let p = pieces(vec![boxb([0.0; 3], [10.0, 10.0, 40.0]), boxb([0.0, 0.0, 40.0], [10.0, 10.0, 50.0])], [&side, &side, &steps(0.0, 50.0, 5)], |c| (c.z > 40.0) as usize, |x| x);
    for share in [0.9, 1.1, 100.0] {
        let sigma = share * bound;
        let (steel, spring) = (made(e, 12.0), made(10.0 / (40.0 * (grown / sigma - 1.0 / e)), 1e-9));
        let mut s = p.study(&[&steel, &spring]);
        s.contacts = vec![SLIDES];
        for b in 0..2 {
            let z = 50.0 * b as f64;
            s.supports.push((b, Support::Roller { face: name_where(&p.mesh[b], |x| x.z == z) }));
            s.supports.push((b, Support::Point { at: Vec3::Z * z, axes: [true, true, false] }));
            s.supports.push((b, Support::Point { at: Vec3::new(10.0, 0.0, z), axes: [false, true, false] }));
        }
        s.loads = vec![(0, Load::Temperature { delta: DT })];
        let r = fea_core::bonded::run(&s).unwrap();
        let b = &r.bodies[0];
        println!("{share} of the bound, {sigma:.4e} MPa: {:.4e}, share {:?}, factor {:?} of {:.5e}", b.result.worst.von_mises, b.result.estimate.relative, b.factor(), LEFT / sigma);
        assert!((b.result.worst.von_mises / sigma - 1.0).abs() < 1e-3);
        if share < 1.0 {
            assert!(b.settled.as_ref().unwrap().silent() == Some(Silent::Free(Free::Warm)) && b.factor().is_none());
        } else {
            assert!((b.factor().unwrap() * sigma / LEFT - 1.0).abs() < 1e-3 && b.settled.as_ref().is_none_or(|x| x.free.is_none()));
        }
    }
}

/// Aluminium on steel, 1 mm each, 16 long, and as wide as you like: held between two walls across.
fn strip(n: usize) -> Pieces {
    let zs = [steps(0.0, 1.0, n), steps(1.0, 2.0, n)[1..].to_vec()].concat();
    let y = 1.0 / n as f64;
    pieces(vec![boxb([0.0; 3], [16.0, y, 1.0]), boxb([0.0, 0.0, 1.0], [16.0, y, 2.0])], [&steps(0.0, 16.0, 8 * n), &[0.0, y], &zs], |c| (c.z > 1.0) as usize, |x| x)
}

fn bend(p: &Pieces, r: &BondedResult) -> f64 {
    let z = |x: f64| {
        let i = p.mesh[0].nodes.iter().position(|q| (*q - Vec3::new(x, 0.0, 1.0)).mag() < 1e-9).unwrap();
        r.bodies[0].result.displacement[i].z
    };
    -(z(4.0) - 2.0 * z(8.0) + z(12.0)) / 16.0
}

#[test]
fn a_bimetal_strip_bends_as_by_hand_and_its_share_falls() {
    let (st, al) = (lib("steel-s235"), lib("al-6061-t6"));
    // Timoshenko 1925, between walls: each metal's E / (1 - nu^2), growing by (1 + nu) alpha dT.
    let stiff = |m: &Material| figure(m, Field::Young) / (1.0 - figure(m, Field::Poisson).powi(2));
    let grown = |m: &Material| (1.0 + figure(m, Field::Poisson)) * figure(m, Field::Expansion) * DT;
    let q = stiff(&st) / stiff(&al);
    let k = 24.0 * (grown(&al) - grown(&st)) / (2.0 * (12.0 + (1.0 + q) * (1.0 + 1.0 / q)));
    let mut was = f64::INFINITY;
    for n in [1, 2, 4] {
        let p = strip(n);
        let mut s = p.study(&[&st, &al]);
        for b in 0..2 {
            for y in [0.0, 1.0 / n as f64] {
                s.supports.push((b, Support::Roller { face: name_where(&p.mesh[b], |x| x.y == y) }));
            }
        }
        s.supports.push((0, Support::Point { at: Vec3::ZERO, axes: [true, false, true] }));
        s.supports.push((0, Support::Point { at: Vec3::X * 16.0, axes: [false, false, true] }));
        s.loads = vec![(0, Load::Temperature { delta: DT })];
        let r = fea_core::bonded::run(&s).unwrap();
        let (got, share) = (bend(&p, &r), r.relative.unwrap());
        println!("{n}: bends {got:.6e} of {k:.6e}, {:+.3} %; share {:.2} %", 100.0 * (got / k - 1.0), 100.0 * share);
        assert!((got / k - 1.0).abs() < 0.005);
        assert!(share < 0.85 * was, "{share} after {was}");
        was = share;
        let parts: f64 = r.bodies.iter().map(|b| b.result.energy).sum();
        assert!((parts / r.energy - 1.0).abs() < 1e-12);
    }
}

/// Bore 10 at 100 K, outside 20 at nought, plane strain: Lame's stresses.
#[test]
fn a_hot_tubes_share_is_the_true_one() {
    let mat = s235();
    let (a, b) = (10.0f64, 20.0f64);
    let ln = (b / a).ln();
    let r = |x: Vec3| x.x.hypot(x.y);
    let (e, nu, al) = (figure(&mat, Field::Young), figure(&mat, Field::Poisson), figure(&mat, Field::Expansion));
    let (c, q) = (al * e * DT / (2.0 * (1.0 - nu) * ln), a * a / (b * b - a * a) * ln);
    let hand = |x: Vec3| {
        let r = r(x);
        let (sr, st) = (c * (-(b / r).ln() - q * (1.0 - b * b / r / r)), c * (1.0 - (b / r).ln() - q * (1.0 + b * b / r / r)));
        let (n, m) = (x.x / r, x.y / r);
        [sr * n * n + st * m * m, sr * m * m + st * n * n, nu * (sr + st) - e * al * DT * (b / r).ln() / ln, 0.0, 0.0, (sr - st) * n * m]
    };
    let mut was: Option<[f64; 2]> = None;
    for n in [2usize, 4, 8] {
        let turn = |x: Vec3| Vec3::new(x.x * x.y.cos(), if x.y == 0.0 { 0.0 } else { x.x * x.y.sin() }, x.z);
        let right = |x: Vec3| if x.y == std::f64::consts::FRAC_PI_2 { Vec3::new(0.0, x.x, x.z) } else { turn(x) };
        let len = 8.0 / n as f64;
        let p = pieces(vec![body(&quarter_annulus(a, b), 0.0, len)], [&steps(a, b, n), &steps(0.0, std::f64::consts::FRAC_PI_2, 2 * n), &steps(0.0, len, 1)], |_| 0, right);
        let m = &p.mesh[0];
        let mut s = Study::new(m, &mat, T);
        let kept = |at: f64, to: f64| Heat::Held { face: name_where(m, |x| (r(x) - to).abs() < 1e-9), at };
        let t = temperatures(&s, &[kept(DT, a), kept(0.0, b)], &mut |_| true).unwrap();
        for on in [&(|x: Vec3| x.x == 0.0) as &dyn Fn(Vec3) -> bool, &|x| x.y == 0.0, &|x| x.z == 0.0, &|x| x.z == len] {
            s.supports.push(Support::Roller { face: name_where(m, on) });
        }
        s.heat = Some(t.whole());
        let z = run(&s).unwrap();
        let (own, wrong) = (squared(&s, &z, &|_| [0.0; 6]), squared(&s, &z, &hand));
        let (share, truth) = (z.estimate.relative.unwrap(), (wrong / (own + wrong)).sqrt());
        println!("{n}: {} DOF; share {:.3} %, true {:.3} %; energy {:.6}, of the stress {:.6}", z.cost.dofs, 100.0 * share, 100.0 * truth, z.energy, 0.5 * own);
        assert!((2.0 * z.energy / own - 1.0).abs() < 1e-12);
        assert!((0.8..1.25).contains(&(share / truth)), "{share} for {truth}");
        if let Some(w) = was {
            println!("   fell {:.2} times, the true one {:.2}", w[0] / share, w[1] / truth);
            assert!(w[0] / share > 3.0 && w[1] / truth > 3.0);
        }
        was = Some([share, truth]);
    }
}

/// Bits of what a study answers, the share by its own sum.
fn digest<'a>(all: impl IntoIterator<Item = &'a StudyResult>) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mut put = |x: f64| (h, _) = ((h ^ x.to_bits()).wrapping_mul(0x100_0000_01b3).rotate_left(23), ());
    for r in all {
        r.displacement.iter().for_each(|d| [d.x, d.y, d.z].into_iter().for_each(&mut put));
        r.nodal_stress.iter().flatten().for_each(|x| put(*x));
        r.estimate.eta_e.iter().for_each(|x| put(*x));
        [r.energy, r.estimate.eta, r.estimate.energy_norm, r.safety.as_ref().unwrap().factor.unwrap_or(0.0)].into_iter().for_each(&mut put);
    }
    h
}

/// Two bars side by side, sliding on each other, held apart from the face between them.
fn side_by_side(p: &Pieces) -> BondedStudy<'_> {
    let (st, al) = (Box::leak(Box::new(lib("steel-s235"))), Box::leak(Box::new(lib("al-6061-t6"))));
    let mut s = p.study(&[&*st, &*al]);
    s.contacts = vec![SLIDES];
    let at = |x, y, z| Vec3::new(x, y, z);
    // Body 0 stands between two rollers; body 1 is held at three corners of the face between them.
    s.supports = [0.0, 40.0].iter().map(|z| (0, Support::Roller { face: name_where(&p.mesh[0], |x| x.z == *z) })).collect();
    s.supports.push((0, Support::Point { at: at(10.0, 0.0, 0.0), axes: [true, true, false] }));
    s.supports.push((0, Support::Point { at: at(10.0, 10.0, 0.0), axes: [true, false, false] }));
    s.supports.push((1, Support::Point { at: at(10.0, 0.0, 0.0), axes: [true, true, true] }));
    s.supports.push((1, Support::Point { at: at(10.0, 10.0, 0.0), axes: [true, false, true] }));
    s.supports.push((1, Support::Point { at: at(10.0, 0.0, 40.0), axes: [true, true, false] }));
    s
}

fn pair() -> Pieces {
    pieces(vec![boxb([0.0; 3], [10.0, 10.0, 40.0]), boxb([10.0, 0.0, 0.0], [20.0, 10.0, 40.0])], [&steps(0.0, 20.0, 4), &steps(0.0, 10.0, 2), &steps(0.0, 40.0, 4)], |c| (c.x > 10.0) as usize, |x| x)
}

#[test]
fn one_free_body_among_others_leaves_the_others_as_they_were() {
    let p = pair();
    let mut s = side_by_side(&p);
    s.loads = vec![(0, Load::Temperature { delta: DT })];
    let r = fea_core::bonded::run(&s).unwrap();
    let hand = 210_000.0 * 12e-6 * DT;
    let [a, b] = [&r.bodies[0], &r.bodies[1]];
    println!("held: {:.6} MPa of {hand}, factor {:?}; free: {:.2e} MPa; lowest {:?}; share {:?}", a.result.worst.von_mises, a.factor(), b.result.worst.von_mises, r.lowest(), r.relative);
    assert!((a.factor().unwrap() / (LEFT / hand) - 1.0).abs() < 1e-9 && a.settled.as_ref().is_none_or(|x| x.free.is_none()));
    assert!(b.settled.as_ref().unwrap().silent() == Some(Silent::Free(Free::Warm)) && b.factor().is_none());
    assert_eq!(r.lowest().map(|x| x.0), Some(0));
    assert!((r.energy / (hand * hand * 4000.0 / 2.0 / 210_000.0) - 1.0).abs() < 1e-9 && r.relative.unwrap() < 1e-6);
    // What it is stressed by, bit for bit as on 5eeba917.
    // (Its factor as it was then, against the strength at room temperature.)
    let factor = 235.0 / a.result.nodal_von_mises[a.settled.as_ref().map_or(&a.result.safety, |x| &x.safety).as_ref().unwrap().node];
    let bits = a.result.nodal_stress.iter().flatten().chain([&factor]).fold(0u64, |h, x| (h ^ x.to_bits()).wrapping_mul(0x100_0000_01b3).rotate_left(23));
    println!("DIGEST held beside a free one {bits:#018x}");
    assert_eq!(bits, HELD);
}

/// Taken on 5eeba917's own code.
const HELD: u64 = 0x9e90_adc3_7d6e_2680;
const COLD: [u64; 5] = [0xc03d_06d9_ada7_0875, 0xc03d_06d9_ada7_0875, 0x282a_69d9_1dd0_74a8, 0xb2d3_b877_59ea_8d08, 0xe2ce_7721_1a82_a8b4];

/// What does not grow: nothing warms it, or by nought, or it is held together by shrinking on (an interference is no free strain).
#[test]
fn a_study_that_does_not_grow_keeps_its_bits() {
    let mat = s235();
    let p = bar(2);
    let mut s = Study::new(&p.mesh[0], &mat, T);
    s.supports = vec![Support::Fixed { face: name_where(&p.mesh[0], |x| x.z == 0.0) }];
    s.loads = vec![Load::Force { face: name_where(&p.mesh[0], |x| x.z == 40.0), total: Vec3::new(100.0, 0.0, 900.0) }];
    let mut got = vec![digest([&run(&s).unwrap()])];
    s.loads.push(Load::Temperature { delta: 0.0 });
    got.push(digest([&run(&s).unwrap()]));
    let whole = |r: BondedResult| {
        let e = r.energy.to_bits();
        digest(r.bodies.iter().map(|b| &b.result)) ^ e.rotate_left(7)
    };
    // Glued, sliding pressed together, and a ring shrunk on another.
    let q = pair();
    let side = |s: &mut BondedStudy| s.loads.push((1, Load::Pressure { face: name_where(&q.mesh[1], |x| x.x == 20.0), p: 5.0 }));
    let mut t = side_by_side(&q);
    t.supports = vec![(0, Support::Fixed { face: name_where(&q.mesh[0], |x| x.x == 0.0) }), (1, Support::Roller { face: name_where(&q.mesh[1], |x| x.y == 0.0) }), (1, Support::Roller { face: name_where(&q.mesh[1], |x| x.z == 0.0) })];
    side(&mut t);
    got.push(whole(fea_core::bonded::run(&t).unwrap()));
    t.contacts.clear();
    got.push(whole(fea_core::bonded::run(&t).unwrap()));
    let ring = |a: f64, b: f64| body(&quarter_annulus(a, b), 0.0, 4.0);
    let half = std::f64::consts::FRAC_PI_2;
    let g = pieces(vec![ring(6.0, 10.0), ring(10.0, 14.0)], [&steps(6.0, 14.0, 4), &steps(0.0, half, 4), &steps(0.0, 4.0, 1)], |c| (c.x > 10.0) as usize, |x| {
        if x.y == 0.0 { Vec3::new(x.x, 0.0, x.z) } else if x.y == half { Vec3::new(0.0, x.x, x.z) } else { Vec3::new(x.x * x.y.cos(), x.x * x.y.sin(), x.z) }
    });
    let mut t = g.study(&[&mat, &mat]);
    for b in 0..2 {
        for on in [(|x: Vec3| x.x == 0.0) as fn(Vec3) -> bool, |x| x.y == 0.0, |x| x.z == 0.0] {
            t.supports.push((b, Support::Roller { face: name_where(&g.mesh[b], on) }));
        }
    }
    t.contacts = vec![Contact { slides: false, over: 0.01, ..SLIDES }];
    got.push(whole(fea_core::bonded::run(&t).unwrap()));
    println!("DIGEST cold {}", got.iter().map(|x| format!("{x:#018x}")).collect::<Vec<_>>().join(", "));
    assert_eq!(got, COLD);
}
