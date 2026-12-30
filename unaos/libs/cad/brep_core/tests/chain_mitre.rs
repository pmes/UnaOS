// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHAIN-MITRE (LEDGER SR1690): rounds and chamfers of sides that meet at a sharp corner, some of a loop or all of it. Closed form: at height h the
//! round stands x(h) out from the walls, so the slice it adds (or takes) is x times the sides' length and x^2 times what each corner
//! does: half its turn where the ball rolls round it, minus the tangent of half its turn where two rounds meet in it. Integrated up
//! the round: S1 = (1 - pi/4) r^2, S2 = (5/3 - pi/2) r^3. A chamfer's: d1 d2 / 2 and d1^2 d2 / 3.

mod common;
use brep_core::{Brep, Curve, Frame, Id, Refusal, Tol, Vec2, Vec3, chamfer, difference, extrude, fillet, tessellate, union, validate, volume};
use sketch_core::{Edge, EntityId, Loop, Profile};
use std::f64::consts::{FRAC_PI_2, PI};

const T: Tol = Tol::DEFAULT;

fn poly(q: &[(f64, f64)]) -> Loop {
    let n = q.len();
    let area = (0..n).map(|i| (q[i].0 * q[(i + 1) % n].1 - q[(i + 1) % n].0 * q[i].1) / 2.0).sum();
    let edges = (0..n).map(|i| Edge::Line { from: Vec2::new(q[i].0, q[i].1), to: Vec2::new(q[(i + 1) % n].0, q[(i + 1) % n].1), src: EntityId(i as u32) }).collect();
    Loop { edges, area }
}

fn prism(q: &[(f64, f64)], z0: f64, z1: f64) -> Brep {
    extrude(&Profile { outer: poly(q), holes: vec![] }, &Frame::new(Vec3::Z * z0, Vec3::Z, Vec3::X).unwrap(), Vec3::Z, z1 - z0, T).unwrap()
}

/// The edge at height z from q[i] to q[i + 1], each i in `which`.
fn sides(b: &Brep, q: &[(f64, f64)], z: f64, which: &[usize]) -> Vec<Id> {
    which
        .iter()
        .map(|&i| {
            let (a, c) = (q[i], q[(i + 1) % q.len()]);
            let m = Vec3::new((a.0 + c.0) / 2.0, (a.1 + c.1) / 2.0, z);
            b.edges.iter().find(|e| matches!(e.curve, Curve::Line { .. }) && e.curve.point((e.t0 + e.t1) * 0.5).dist(m) < 1e-9).unwrap_or_else(|| panic!("side {i}")).id
        })
        .collect()
}

/// The turn at vertex i of the counter-clockwise outline (positive: a corner that sticks out).
fn turn(q: &[(f64, f64)], i: usize) -> f64 {
    let n = q.len();
    let (a, b, c) = (q[(i + n - 1) % n], q[i], q[(i + 1) % n]);
    let (d, e) = ((b.0 - a.0, b.1 - a.1), (c.0 - b.0, c.1 - b.1));
    (d.0 * e.1 - d.1 * e.0).atan2(d.0 * e.0 + d.1 * e.1)
}

#[derive(Clone, Copy)]
enum K {
    R(f64),
    C(f64, f64),
}

/// What the listed sides of outline `q` add or take. `inside`: the flat is the outline's inside (a top, a floor), else the ground round
/// it (a foot, a mouth). `up`: the walls stand up from it, and the ball rolls round a corner the flat goes round the outside of.
fn band(q: &[(f64, f64)], which: &[usize], k: K, inside: bool, up: bool) -> f64 {
    let n = q.len();
    let (s1, s2) = match k {
        K::R(r) => ((1.0 - PI / 4.0) * r * r, (5.0 / 3.0 - FRAC_PI_2) * r * r * r),
        K::C(a, b) => (a * b / 2.0, a * a * b / 3.0),
    };
    let mut v = 0.0;
    for &i in which {
        let (a, b) = (q[i], q[(i + 1) % n]);
        v += s1 * (a.0 - b.0).hypot(a.1 - b.1);
        if which.contains(&((i + 1) % n)) {
            let t = turn(q, (i + 1) % n) * if inside { 1.0 } else { -1.0 };
            v += s2 * if t < 0.0 && up { -t / 2.0 } else { -(t / 2.0).tan() };
        }
    }
    v
}

fn cut(b: &Brep, es: &[Id], k: K) -> Result<Brep, Refusal> {
    match k {
        K::R(r) => fillet(b, es, r, T),
        K::C(d1, d2) => chamfer(b, es, d1, d2, T),
    }
}

fn check(what: &str, b: &Brep, want: f64) -> f64 {
    validate(b, T).unwrap_or_else(|e| panic!("{what}: {e:?}"));
    let got = volume(b).unwrap();
    let rel = ((got - want) / want).abs();
    assert!(rel <= 1e-12, "{what}: {got} vs {want} {rel:e}");
    for chord in [0.3, 0.1, 0.03] {
        let m = tessellate(b, chord, T).unwrap().mesh;
        assert_eq!(common::manifold_chi(&m).map(|_| ()), Ok(()), "{what}: watertight at {chord}");
        assert!((m.volume(T).unwrap() - want).abs() <= brep_core::area(b).unwrap() * chord, "{what}: the mesh is the body at {chord}");
    }
    rel
}

const PLATE: [(f64, f64); 4] = [(0.0, 0.0), (60.0, 0.0), (60.0, 40.0), (0.0, 40.0)];

fn area(q: &[(f64, f64)]) -> f64 {
    poly(q).area
}

/// The plate 60 x 40, z 0 to 10, with the post standing on it to z 20.
fn post(q: &[(f64, f64)]) -> (Brep, f64) {
    (union(&prism(&PLATE, 0.0, 10.0), &prism(q, 10.0, 20.0), T).unwrap(), 24000.0 + 10.0 * area(q))
}

const SQUARE: [(f64, f64); 4] = [(20.0, 12.0), (35.0, 12.0), (35.0, 22.0), (20.0, 22.0)];
const EL: [(f64, f64); 6] = [(20.0, 10.0), (40.0, 10.0), (40.0, 18.0), (28.0, 18.0), (28.0, 28.0), (20.0, 28.0)];
const LEAN: [(f64, f64); 5] = [(20.0, 12.0), (38.0, 14.0), (33.0, 27.0), (27.0, 20.0), (18.0, 24.0)];
const KINDS: [K; 5] = [K::R(0.5), K::R(2.0), K::R(3.0), K::C(1.0, 1.0), K::C(1.5, 4.0)];

/// Some sides of a post's foot, all of them, and an inside corner.
#[test]
fn sides_of_a_foot_that_meet_at_a_corner() {
    let mut worst = 0.0f64;
    for (w, q, sets) in [
        ("square", &SQUARE[..], vec![vec![0, 1], vec![0, 1, 2], vec![2, 3, 0], vec![0, 1, 2, 3]]),
        ("L", &EL[..], vec![vec![2, 3], vec![0, 1, 2, 3, 4, 5], vec![1, 2, 3, 4], vec![5, 0]]),
        ("leaning", &LEAN[..], vec![vec![0, 1, 2, 3, 4]]),
    ] {
        let (b, v) = post(q);
        for set in sets {
            for k in KINDS {
                let es = sides(&b, q, 10.0, &set);
                let got = cut(&b, &es, k).unwrap_or_else(|e| panic!("{w} {set:?}: {e:?}"));
                worst = worst.max(check(&format!("{w} {set:?}"), &got, v + band(q, &set, k, false, true)));
            }
        }
    }
    println!("foot: worst {worst:e}");
}

/// The top of a block, a pocket's mouth and a pocket's floor.
#[test]
fn a_top_a_mouth_and_a_floor() {
    let mut worst = 0.0f64;
    for (w, q) in [("square", &SQUARE[..]), ("L", &EL[..]), ("leaning", &LEAN[..])] {
        let all: Vec<usize> = (0..q.len()).collect();
        let (b, v) = post(q);
        let plate = prism(&PLATE, 0.0, 10.0);
        let p = difference(&plate, &prism(q, 4.0, 11.0), T).unwrap();
        for k in KINDS {
            let top = cut(&b, &sides(&b, q, 20.0, &all), k).unwrap_or_else(|e| panic!("{w} top: {e:?}"));
            worst = worst.max(check(&format!("{w} top"), &top, v - band(q, &all, k, true, false)));
            let mouth = cut(&p, &sides(&p, q, 10.0, &all), k).unwrap_or_else(|e| panic!("{w} mouth: {e:?}"));
            worst = worst.max(check(&format!("{w} mouth"), &mouth, 24000.0 - 6.0 * area(q) - band(q, &all, k, false, false)));
            // The floor.
            let floor = cut(&p, &sides(&p, q, 4.0, &all), k).unwrap_or_else(|e| panic!("{w} floor: {e:?}"));
            worst = worst.max(check(&format!("{w} floor"), &floor, 24000.0 - 6.0 * area(q) + band(q, &all, k, true, true)));
        }
    }
    println!("top, mouth, floor: worst {worst:e}");
}

fn max(r: Result<Brep, Refusal>) -> f64 {
    match r {
        Err(Refusal::RadiusTooLarge { max, .. }) => max,
        r => panic!("{:?}", r.map(|b| b.faces.len())),
    }
}

/// What bounds the radius: a side eaten by its mitres, a hole low in the wall, a hole beside the foot or out from a mitre's corner,
/// sides that face each other, the end face and its edge.
#[test]
fn what_bounds_it() {
    let hole = |b: &Brep, c: (f64, f64, f64), z: Vec3, r: f64| {
        let arc = brep_core::Arc2 { centre: Vec2::new(0.0, 0.0), radius: r, start: 0.0, sweep: 2.0 * PI };
        let x = if z.z.abs() > 0.5 { Vec3::X } else { Vec3::Z };
        let t = extrude(&Profile { outer: Loop { edges: vec![Edge::Arc { arc, src: EntityId(9) }], area: PI * r * r }, holes: vec![] }, &Frame::new(Vec3::new(c.0, c.1, c.2), z, x).unwrap(), z, 100.0, T).unwrap();
        difference(b, &t, T).unwrap()
    };
    let near = |got: f64, want: f64| assert!((got - want).abs() < 1e-9, "{got} {want}");
    let (b, _) = post(&SQUARE);
    let all = [0, 1, 2, 3];
    // The top's 10 mm sides give up r at each end.
    near(max(fillet(&b, &sides(&b, &SQUARE, 20.0, &all), 5.5, T)), 5.0);
    // A 4 mm hole through the post, its lowest point 2 mm up.
    let h = hole(&b, (27.0, -10.0, 14.0), Vec3::Y, 2.0);
    for set in [&all[..], &[0, 1]] {
        near(max(fillet(&h, &sides(&h, &SQUARE, 10.0, set), 2.5, T)), 2.0);
        assert!(fillet(&h, &sides(&h, &SQUARE, 10.0, set), 1.5, T).is_ok());
    }
    // A U's foot, its slot 6 wide.
    let slot = [(10.0, 10.0), (40.0, 10.0), (40.0, 30.0), (30.0, 30.0), (30.0, 18.0), (24.0, 18.0), (24.0, 30.0), (10.0, 30.0)];
    let (c, v) = post(&slot);
    let every: Vec<usize> = (0..8).collect();
    let es = sides(&c, &slot, 10.0, &every);
    near(max(fillet(&c, &es, 3.5, T)), 3.0);
    check("slot", &fillet(&c, &es, 2.9, T).unwrap(), v + band(&slot, &every, K::R(2.9), false, true));
    // A cavity behind a neck 4 wide: the neck's sides face each other with no side between them.
    let neck = [(10.0, 8.0), (46.0, 8.0), (46.0, 34.0), (30.0, 34.0), (30.0, 26.0), (34.0, 26.0), (34.0, 14.0), (20.0, 14.0), (20.0, 26.0), (26.0, 26.0), (26.0, 34.0), (10.0, 34.0)];
    let (c, v) = post(&neck);
    let every: Vec<usize> = (0..12).collect();
    let es = sides(&c, &neck, 10.0, &every);
    near(max(fillet(&c, &es, 2.5, T)), 2.0);
    check("neck", &fillet(&c, &es, 1.9, T).unwrap(), v + band(&neck, &every, K::R(1.9), false, true));
    // A pocket's mouth, a hole out from its corner: 4 sqrt 2 away less its 1 mm, over sqrt 2.
    let p = hole(&difference(&prism(&PLATE, 0.0, 10.0), &prism(&SQUARE, 4.0, 11.0), T).unwrap(), (39.0, 26.0, -1.0), Vec3::Z, 1.0);
    near(max(fillet(&p, &sides(&p, &SQUARE, 10.0, &all), 3.9, T)), 4.0 - 0.5f64.sqrt());
    // Three sides of a rib that ends flush with the plate (its open ends run out along the plate's side), and of one 3 mm short of it.
    for gap in [0.0, 3.0] {
        let q = [(gap, 10.0), (20.0, 10.0), (20.0, 16.0), (gap, 16.0)];
        let (r, v) = post(&q);
        let es = sides(&r, &q, 10.0, &[0, 1, 2]);
        check("rib", &fillet(&r, &es, 2.0, T).unwrap(), v + band(&q, &[0, 1, 2], K::R(2.0), false, true));
        if gap == 0.0 {
            near(max(fillet(&r, &es, 11.0, T)), 10.0);
        } else {
            // It ends square there, so the plate's side 3 mm on is not in its way.
            check("short rib", &fillet(&r, &es, 3.5, T).unwrap(), v + band(&q, &[0, 1, 2], K::R(3.5), false, true));
        }
    }
    // Two sides of a block's top end on its back and its right: a blind hole in the back, 1.5 mm in from the corner both ways, r 0.5. What
    // the round takes off that corner stays inside the triangle r by r, which reaches the hole at 3 - 0.5 sqrt 2.
    let q = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)];
    let k = hole(&prism(&q, 0.0, 10.0), (1.5, 6.0, 8.5), Vec3::Y, 0.5);
    let es = sides(&k, &q, 10.0, &[0, 3]);
    near(max(fillet(&k, &es, 2.4, T)), 3.0 - 0.5f64.sqrt());
    assert!(fillet(&k, &es, 2.0, T).is_ok());
}

/// Old -> new: sides whose walls lean were refused by the corner ("partial"). Now each corner is a mitre (WEB-FOOT, SR1989; its sum and its faces: tests/web_foot.rs,
/// all_round_the_top_of_a_drafted_block); here, that by height it is a rectangle less one strip all round, by thin slices.
#[test]
fn walls_that_lean_meet_in_mitres() {
    let b = brep_core::extrude_tapered(&Profile { outer: poly(&SQUARE), holes: vec![] }, &Frame::new(Vec3::ZERO, Vec3::Z, Vec3::X).unwrap(), Vec3::Z, 10.0, 0.05, T).unwrap();
    let top: Vec<Id> = b.edges.iter().filter(|e| (e.curve.point(e.t0).z - 10.0).abs() < 1e-9 && (e.curve.point(e.t1).z - 10.0).abs() < 1e-9).map(|e| e.id).collect();
    assert_eq!(top.len(), 4);
    let g = fillet(&b, &top, 1.0, T).unwrap();
    validate(&g, T).unwrap();
    assert_eq!(g.faces.len(), 10);
    let (t, s) = (0.05f64.tan(), 1.0 / ((std::f64::consts::FRAC_PI_2 + 0.05) / 2.0).tan());
    let (deep, n) = (1.0 - 0.05f64.sin(), 100_000);
    let took: f64 = (0..n).map(|i| {
        let u = (i as f64 + 0.5) / n as f64;
        let h = deep * u * u;
        let (p, q, w) = (15.0 - 2.0 * (10.0 - h) * t, 10.0 - 2.0 * (10.0 - h) * t, s + h * t - (2.0 * h - h * h).sqrt());
        (p * q - (p - 2.0 * w) * (q - 2.0 * w)) * 2.0 * deep * u / n as f64
    }).sum();
    let got = volume(&b).unwrap() - volume(&g).unwrap();
    assert!((got / took - 1.0).abs() < 1e-8, "{got} {took}");
}
