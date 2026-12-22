// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! FOOT-ALL-ROUND (LEDGER SR1667): the foot of a post with sharp upright corners, every side rounded or chamfered at once. Closed form by
//! Pappus: the spandrel A = (1 - pi / 4) r^2, its centroid d from the wall, sweeps each side's length and turns about each upright edge
//! by the corner's own turn, the turns adding to a full one: A (sum L + 2 pi d). A chamfer's triangle d1 d2 / 2 the same, d = d1 / 3.

use brep_core::{Arc2, Brep, Curve, Frame, Id, Refusal, Surface, Tol, Vec2, Vec3, chamfer, difference, extrude, fillet, tessellate, union, validate, volume};
use sketch_core::{Edge, EntityId, Loop, Profile};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

const T: Tol = Tol::DEFAULT;

fn poly(q: &[(f64, f64)]) -> Loop {
    let n = q.len();
    let area = (0..n).map(|i| (q[i].0 * q[(i + 1) % n].1 - q[(i + 1) % n].0 * q[i].1) / 2.0).sum();
    let edges = (0..n).map(|i| Edge::Line { from: Vec2::new(q[i].0, q[i].1), to: Vec2::new(q[(i + 1) % n].0, q[(i + 1) % n].1), src: EntityId(i as u32) }).collect();
    Loop { edges, area }
}

fn prism(l: Loop, z0: f64, z1: f64) -> Brep {
    extrude(&Profile { outer: l, holes: vec![] }, &Frame::new(Vec3::Z * z0, Vec3::Z, Vec3::X).unwrap(), Vec3::Z, z1 - z0, T).unwrap()
}

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Loop {
    poly(&[(x0, y0), (x1, y0), (x1, y1), (x0, y1)])
}

/// The plate 60 x 40, z 0 to 10, with the post standing on it to z 20.
fn post(l: Loop) -> Brep {
    union(&prism(rect(0.0, 0.0, 60.0, 40.0), 0.0, 10.0), &prism(l, 10.0, 20.0), T).unwrap()
}

/// Every edge at height z whose middle lies inside the plate's own outline: the post's foot.
fn foot(b: &Brep, z: f64) -> Vec<Id> {
    b.edges
        .iter()
        .filter(|e| {
            let m = e.curve.point((e.t0 + e.t1) * 0.5);
            let q = e.curve.point(e.t0);
            (m.z - z).abs() < 1e-9 && (q.z - z).abs() < 1e-9 && m.x > 1e-9 && m.x < 60.0 - 1e-9 && m.y > 1e-9 && m.y < 40.0 - 1e-9
        })
        .map(|e| e.id)
        .collect()
}

fn check(what: &str, b: &Brep, want: f64) {
    validate(b, T).unwrap_or_else(|e| panic!("{what}: {e:?}"));
    let got = volume(b).unwrap();
    assert!(((got - want) / want).abs() <= 1e-12, "{what}: {got} vs {want}");
    for chord in [0.3, 0.1, 0.03] {
        let m = tessellate(b, chord, T).unwrap().mesh;
        assert_eq!(m.boundary_loops().unwrap().len(), 0, "{what}: watertight at {chord}");
        assert!((m.volume(T).unwrap() - want).abs() <= brep_core::area(b).unwrap() * chord, "{what}: the mesh is the body at {chord}");
    }
}

/// (area, centroid's distance from the wall)
fn spandrel(r: f64) -> (f64, f64) {
    ((1.0 - PI / 4.0) * r * r, r * (10.0 - 3.0 * PI) / (3.0 * (4.0 - PI)))
}

/// A square post, a leaning four-sided one, a triangle, a hexagon; one with two corners rounded and two sharp.
fn posts() -> Vec<(&'static str, Loop, f64)> {
    let len = |q: &[(f64, f64)]| (0..q.len()).map(|i| (q[i].0 - q[(i + 1) % q.len()].0).hypot(q[i].1 - q[(i + 1) % q.len()].1)).sum::<f64>();
    let mut out = Vec::new();
    let hex: Vec<(f64, f64)> = (0..6).map(|i| (30.0 + 8.0 * (PI / 3.0 * i as f64 + 0.2).cos(), 20.0 + 8.0 * (PI / 3.0 * i as f64 + 0.2).sin())).collect();
    for (w, q) in [("square", vec![(20.0, 12.0), (35.0, 12.0), (35.0, 22.0), (20.0, 22.0)]), ("leaning", vec![(20.0, 12.0), (38.0, 14.0), (33.0, 25.0), (18.0, 21.0)]), ("triangle", vec![(20.0, 12.0), (38.0, 14.0), (24.0, 28.0)]), ("hexagon", hex)] {
        out.push((w, poly(&q), len(&q)));
    }
    // 15 x 10, the right two corners rounded R 3: the arcs' own sweep is inside sum L + 2 pi d as R pi of length.
    let (x0, y0, x1, y1, r) = (20.0, 12.0, 35.0, 22.0, 3.0);
    let v = Vec2::new;
    let l = |a: (f64, f64), b: (f64, f64), i| Edge::Line { from: v(a.0, a.1), to: v(b.0, b.1), src: EntityId(i) };
    let a = |c: (f64, f64), start, i| Edge::Arc { arc: Arc2 { centre: v(c.0, c.1), radius: r, start, sweep: FRAC_PI_2 }, src: EntityId(i) };
    let edges = vec![l((x0, y0), (x1 - r, y0), 0), a((x1 - r, y0 + r), -FRAC_PI_2, 1), l((x1, y0 + r), (x1, y1 - r), 2), a((x1 - r, y1 - r), 0.0, 3), l((x1 - r, y1), (x0, y1), 4), l((x0, y1), (x0, y0), 5)];
    out.push(("half round", Loop { edges, area: 150.0 - (2.0 - FRAC_PI_2) * r * r }, 12.0 + 4.0 + 12.0 + 10.0 + PI * r));
    out
}

#[test]
fn every_side_of_a_foot_at_once() {
    for (what, l, len) in posts() {
        let area = l.area;
        let n = l.edges.len();
        let b = post(l);
        let base = 24000.0 + 10.0 * area;
        assert!((volume(&b).unwrap() - base).abs() < 1e-9);
        let es = foot(&b, 10.0);
        assert_eq!(es.len(), n, "{what}");
        for r in [0.5, 2.0, 5.0] {
            let (a, d) = spandrel(r);
            let x = fillet(&b, &es, r, T).unwrap_or_else(|e| panic!("{what} r {r}: {e:?}"));
            check(&format!("{what} r {r}"), &x, base + a * (len + TAU * d));
            // One round a side and one a sharp corner.
            let sharp = if what == "half round" { 2 } else { n };
            assert_eq!(x.faces.len(), b.faces.len() + n + sharp, "{what}");
            // The other way about, and in any order.
            let mut back = es.clone();
            back.reverse();
            back.swap(0, 1);
            assert!((volume(&fillet(&b, &back, r, T).unwrap()).unwrap() - volume(&x).unwrap()).abs() < 1e-9);
        }
        for (d1, d2) in [(1.0, 1.0), (2.0, 4.0), (4.0, 1.5)] {
            check(&format!("{what} chamfer {d1} {d2}"), &chamfer(&b, &es, d1, d2, T).unwrap_or_else(|e| panic!("{what}: {e:?}")), base + d1 * d2 / 2.0 * (len + TAU * d1 / 3.0));
        }
    }
}

/// Under the plate and mirrored it is the same foot; a later hole beside it and through it cuts.
#[test]
fn the_foot_moved_and_cut_later() {
    let b = post(rect(20.0, 12.0, 35.0, 22.0));
    let x = fillet(&b, &foot(&b, 10.0), 2.0, T).unwrap();
    let v = volume(&x).unwrap();
    let m = x.mirrored(&geom_core::Plane::from_point_normal(Vec3::ZERO, Vec3::new(1.0, 2.0, -3.0)).unwrap()).unwrap();
    check("mirrored", &m, v);
    let bore = |x: f64, y: f64| extrude(&Profile { outer: Loop { edges: vec![Edge::Arc { arc: Arc2 { centre: Vec2::new(x, y), radius: 2.0, start: 0.0, sweep: TAU }, src: EntityId(0) }], area: 4.0 * PI }, holes: vec![] }, &Frame::new(Vec3::Z * -1.0, Vec3::Z, Vec3::X).unwrap(), Vec3::Z, 30.0, T).unwrap();
    check("a hole beside the foot", &difference(&x, &bore(45.0, 17.0), T).unwrap(), v - 40.0 * PI);
    check("a hole down the post", &difference(&x, &bore(27.0, 17.0), T).unwrap(), v - 80.0 * PI);
}

#[test]
fn what_bounds_it_and_what_is_refused() {
    let max = |r: Result<Brep, Refusal>| match r {
        Err(Refusal::RadiusTooLarge { max, .. }) => max,
        x => panic!("{:?}", x.map(|b| b.faces.len())),
    };
    // The plate's side, 3 mm off along its whole length, both its corners far away; a hole 2 mm off a side; the post's own height.
    let b = post(rect(20.0, 3.0, 35.0, 13.0));
    assert!((max(fillet(&b, &foot(&b, 10.0), 3.5, T)) - 3.0).abs() < 1e-9);
    assert!(fillet(&b, &foot(&b, 10.0), 2.9, T).is_ok());
    let b = post(rect(20.0, 12.0, 35.0, 22.0));
    let bore = extrude(&Profile { outer: Loop { edges: vec![Edge::Arc { arc: Arc2 { centre: Vec2::new(40.0, 17.0), radius: 3.0, start: 0.0, sweep: TAU }, src: EntityId(0) }], area: 9.0 * PI }, holes: vec![] }, &Frame::new(Vec3::Z * -1.0, Vec3::Z, Vec3::X).unwrap(), Vec3::Z, 30.0, T).unwrap();
    let h = difference(&b, &bore, T).unwrap();
    let es: Vec<Id> = foot(&h, 10.0).into_iter().filter(|id| matches!(h.edges.iter().find(|e| e.id == *id).unwrap().curve, Curve::Line { .. })).collect();
    assert!((max(fillet(&h, &es, 2.5, T)) - 2.0).abs() < 1e-9);
    let low = union(&prism(rect(0.0, 0.0, 60.0, 40.0), 0.0, 10.0), &prism(rect(20.0, 12.0, 35.0, 22.0), 10.0, 14.0), T).unwrap();
    assert!((max(fillet(&low, &foot(&low, 10.0), 4.5, T)) - 4.0).abs() < 1e-9);
    // Old -> new (CHAIN-MITRE, SR1690): three sides of four, an L's inside corner, the top of the post and a square pocket's mouth were
    // refused here, "partial"; they are built (tests/chain_mitre.rs has their volumes).
    let b = post(rect(20.0, 12.0, 35.0, 22.0));
    let partial = |r: Result<Brep, Refusal>| assert!(matches!(r, Err(Refusal::CornerNotBlended { reason: "partial", .. })), "{:?}", r.map(|b| b.faces.len()));
    let built = |r: Result<Brep, Refusal>| validate(&r.unwrap(), T).unwrap();
    built(fillet(&b, &foot(&b, 10.0)[..3], 1.0, T));
    let l = post(poly(&[(20.0, 10.0), (40.0, 10.0), (40.0, 18.0), (28.0, 18.0), (28.0, 28.0), (20.0, 28.0)]));
    built(fillet(&l, &foot(&l, 10.0), 1.0, T));
    // The top of the same post is not a foot: its corners are the box's.
    let top: Vec<Id> = foot(&b, 20.0);
    built(fillet(&b, &top, 1.0, T));
    assert!(b.faces.iter().all(|f| matches!(f.surface, Surface::Plane { .. })));
    // Nor is the mouth of a square pocket, which the face goes round the outside of too, but whose walls go down.
    let p = difference(&prism(rect(0.0, 0.0, 60.0, 40.0), 0.0, 10.0), &prism(rect(20.0, 12.0, 35.0, 22.0), 5.0, 11.0), T).unwrap();
    built(fillet(&p, &foot(&p, 10.0), 1.0, T));
    // The top with one upright: a corner with three edges listed beside corners with two.
    let upright = b.edges.iter().find(|e| (e.curve.point((e.t0 + e.t1) * 0.5) - Vec3::new(20.0, 12.0, 15.0)).magnitude() < 1e-9).unwrap().id;
    let mut more = top;
    more.push(upright);
    partial(fillet(&b, &more, 1.0, T));
}
