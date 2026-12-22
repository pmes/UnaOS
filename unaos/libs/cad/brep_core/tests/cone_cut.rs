// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CUT-CONE (LEDGER SR1627): a flat cut across a cone, each case against its closed form to 1e-12 of the body, valid and watertight at
//! three chords: flats along the axis (hyperbolas, down to a thousandth of the radius from it), oblique ones right across (ellipses),
//! ones parallel to a ruling (parabolas) and the same from both sides of parallel; a bolt head's crown, a keyway through a chamfered
//! bore, a countersink over a plate's edge, one cut on another; the curve itself; and what is refused.
//!
//! THE CLOSED FORM. A cone from its tip over any flat region is a third of height times area. So what a flat cuts off a cone of
//! height h and base radius r, the flat meeting the base in the chord x = c, is h / 3 segment(r, c) - e / 3 A: e the tip's distance
//! from the flat, A the area the section covers on it. For a flat along the axis that is `cap`, with the cone's own terms in it.

use brep_core::boolean::CONE_NEAR;
use brep_core::conic::{ConeFlat, NEAR_TIP};
use brep_core::trim::ON_TIP;
use brep_core::{Brep, Curve, Frame, Intersection, Op, Refusal, Surface, Tol, Vec2, Vec3, combine, difference, extrude, fillet, intersect, intersection, revolve, shell, tessellate, union, validate, volume};
use sketch_core::{Edge, EntityId, Loop, Profile};
use std::f64::consts::{PI, TAU};

const T: Tol = Tol::DEFAULT;

fn poly(q: &[(f64, f64)]) -> Profile {
    let n = q.len();
    let area = (0..n).map(|i| (q[i].0 * q[(i + 1) % n].1 - q[(i + 1) % n].0 * q[i].1) / 2.0).sum();
    let edges = (0..n).map(|i| Edge::Line { from: Vec2::new(q[i].0, q[i].1), to: Vec2::new(q[(i + 1) % n].0, q[(i + 1) % n].1), src: EntityId(i as u32) }).collect();
    Profile { outer: Loop { edges, area }, holes: vec![] }
}

/// The outline (radius, z) turned about z, its seam at `seam`.
fn turned(q: &[(f64, f64)], seam: f64) -> Brep {
    let e = Vec3::new(seam.cos(), seam.sin(), 0.0);
    revolve(&poly(q), &Frame::new(Vec3::ZERO, e.cross(Vec3::Z), e).unwrap(), Vec2::new(0.0, 0.0), Vec2::new(0.0, 1.0), TAU, T).unwrap()
}

/// The outline (x, z) drawn in y = 0, turned by `az` about z, thick from y -`w` to `w`.
fn slab(q: &[(f64, f64)], w: f64, az: f64) -> Brep {
    let x = Vec3::new(az.cos(), az.sin(), 0.0);
    let back = x.cross(Vec3::Z);
    extrude(&poly(q), &Frame::new(back * w, back, x).unwrap(), -back, 2.0 * w, T).unwrap()
}

/// The outline (x, y) from z0 to z1.
fn block(q: &[(f64, f64)], z0: f64, z1: f64) -> Brep {
    extrude(&poly(q), &Frame::new(Vec3::Z * z0, Vec3::Z, Vec3::X).unwrap(), Vec3::Z, z1 - z0, T).unwrap()
}

fn conics(b: &Brep) -> Vec<ConeFlat> {
    b.edges.iter().filter_map(|e| if let Curve::Conic(c) = &e.curve { Some(**c) } else { None }).collect()
}

fn check(what: &str, b: &Brep, want: f64) {
    validate(b, T).unwrap_or_else(|e| panic!("{what}: {e:?}"));
    let got = volume(b).unwrap();
    println!("{what}: {got} want {want}, apart by {:.1e} of it", ((got - want) / want).abs());
    assert!(((got - want) / want).abs() <= 1e-12, "{what}: {got} vs {want}");
    for chord in [0.3, 0.1, 0.03] {
        let m = tessellate(b, chord, T).unwrap_or_else(|e| panic!("{what} at {chord}: {e:?}")).mesh;
        assert_eq!(m.boundary_loops().unwrap().len(), 0, "{what}: watertight at {chord}");
        assert!((m.volume(T).unwrap() - want).abs() <= brep_core::area(b).unwrap() * chord, "{what}: the mesh is the body at {chord}");
        assert!(m.triangles.len() < 20_000, "{what}: {} triangles at {chord}", m.triangles.len());
    }
}

fn segment(r: f64, c: f64) -> f64 {
    if c >= r { 0.0 } else { r * r * (c / r).acos() - c * (r * r - c * c).sqrt() }
}

/// What the flat x = c cuts off the frustum of radii r1 and r2 (either may be under c), `h` high: the segment's area over the height.
fn cap(r1: f64, r2: f64, h: f64, c: f64) -> f64 {
    let f = |r: f64| {
        if r <= c {
            return 0.0;
        }
        let s = (r * r - c * c).sqrt();
        r * r * r / 3.0 * (c / r).acos() - 2.0 / 3.0 * c * r * s + c * c * c / 3.0 * ((r + s) / c).ln()
    };
    (f(r1) - f(r2)) / (r1 - r2) * h
}

fn frustum(r1: f64, r2: f64, h: f64) -> f64 {
    PI * h * (r1 * r1 + r1 * r2 + r2 * r2) / 3.0
}

const SEAMS: [f64; 4] = [0.0, 0.7, 2.0, PI];

#[test]
fn the_curve_is_on_both_surfaces_and_every_conic_is_one_formula() {
    // A cone narrowing up (r 10 at z 0, tip at z 16) in a turned frame, and its flats from square to upright through a ruling.
    let f = Frame::new(Vec3::new(3.0, -2.0, 5.0), Vec3::new(0.3, 0.5, 1.0), Vec3::X).unwrap();
    for (r0, k) in [(10.0, -0.625), (4.0, 0.8)] {
        let cone = Surface::Cone { f, r0, k };
        // The flat's angle to the axis at which it lies along a ruling.
        let par = f64::atan(f64::abs(k));
        for (name, tilt) in [("ellipse", par * 0.4), ("parabola", par), ("hyperbola", par + 0.6), ("hyperbola", PI / 2.0)] {
            // The normal leans from the axis by pi / 2 - (angle between flat and axis).
            let lean = if name == "parabola" { PI / 2.0 - par } else if name == "ellipse" { tilt } else { PI / 2.0 - par + (tilt - par) * (par / (PI / 2.0 - par)).min(1.0) };
            let n = f.z * lean.cos() + (f.x * 0.6 + f.y * 0.8) * lean.sin();
            let p = Frame::new(f.at(1.2, 1.6, 2.0), n, f.y).unwrap();
            let Ok(Intersection::Curves(cs)) = intersect(&Surface::Plane { f: p }, &cone, T) else { panic!("{name} {k}") };
            let Curve::Conic(c) = &cs[0] else { panic!("{cs:?}") };
            assert!(cs.len() == 1 && c.closed() == (name == "ellipse"), "{name} {k}");
            // Along the arc within four radii of the axis.
            let (lo, hi) = c.within(4.0 * r0).unwrap();
            let (lo, hi) = (lo + (hi - lo) * 1e-3, hi - (hi - lo) * 1e-3);
            for i in 0..=40 {
                let t = lo + (hi - lo) * i as f64 / 40.0;
                let (q, d, d2) = c.eval(t);
                assert!(cone.distance(q) < 1e-13 * r0 * 10.0 && (q - p.o).dot(p.z).abs() < 1e-12, "{name} {k} at {t}");
                let s = 1e-5;
                let slope = (c.point(t + s) - c.point(t - s)) / (2.0 * s);
                let curve = (c.tangent(t + s) - c.tangent(t - s)) / (2.0 * s);
                assert!((slope - d).mag() < 1e-5 * d.mag().max(1.0) && (curve - d2).mag() < 1e-5 * d2.mag().max(1.0), "{name} {k} at {t}");
                assert!((libm::remainder(c.param(q) - t, TAU)).abs() < 1e-11);
                // A point 0.01 off the curve, square to it, is 0.01 from it.
                let off = d.cross(p.z).normalize().unwrap() * 0.01;
                assert!((c.dist(q + off) - 0.01).abs() < 1e-7, "{name} {k} at {t}: {}", c.dist(q + off));
                assert!(c.speed(t, t) >= d.mag() * (1.0 - 1e-12));
                // Turned over, the same point at the angle the other way.
                assert!(c.turned().point(-t).dist(q) < 1e-12);
            }
            assert!(c.bend(lo, hi) >= c.eval(hi).2.mag() * (1.0 - 1e-12));
        }
    }
}

#[test]
fn another_flat_meets_the_curve_where_it_says() {
    let f = Frame::WORLD;
    let c = ConeFlat { f, r0: 10.0, k: -0.5, p: Frame::new(Vec3::X * 3.0, Vec3::X, Vec3::Y).unwrap() };
    // x = 3 on the cone: y = +- sqrt((10 - z / 2)^2 - 9).
    let at = |o: Vec3, n: Vec3| c.meets(&Frame::new(o, n, Vec3::new(0.3, 0.2, 0.1)).unwrap(), T);
    let hits = at(Vec3::Z * 4.0, Vec3::Z).unwrap();
    assert_eq!(hits.len(), 2);
    for (t, touch) in hits {
        let q = c.point(t);
        assert!(!touch && (q.z - 4.0).abs() < 1e-13 && (q.y.abs() - 55f64.sqrt()).abs() < 1e-13, "{q:?}");
    }
    // The top of the hyperbola, z = 14: touched, just missed, just crossed.
    assert!(matches!(at(Vec3::Z * 14.0, Vec3::Z).unwrap()[..], [(_, true)]));
    assert!(at(Vec3::Z * 14.001, Vec3::Z).unwrap().is_empty());
    assert_eq!(at(Vec3::Z * 13.999, Vec3::Z).unwrap().len(), 2);
    // Past the tip (z = 20) the flat meets the other nappe only.
    assert!(at(Vec3::Z * 30.0, Vec3::Z).unwrap().is_empty());
    assert!(at(Vec3::X * 3.0, -Vec3::X).is_none(), "its own flat holds it");
    assert!(at(Vec3::X * 4.0, Vec3::X).unwrap().is_empty());
}

#[test]
fn a_flat_along_the_axis_cuts_the_cap_off() {
    // Steep and shallow cones, both ways up; the flat from near the side to a thousandth of the radius from the axis.
    for (i, (r1, r2, h)) in [(10.0, 6.0, 8.0), (6.0, 10.0, 3.0), (10.0, 9.5, 20.0)].into_iter().enumerate() {
        for (j, c) in [9.0, 7.0, 5.0, 1.0, 0.1, 0.01].into_iter().enumerate() {
            let az = 0.9 * j as f64;
            let b = turned(&[(0.0, 0.0), (r1, 0.0), (r2, h), (0.0, h)], SEAMS[(i + j) % 4]);
            let cut = difference(&b, &slab(&[(c, -1.0), (12.0, -1.0), (12.0, h + 1.0), (c, h + 1.0)], 12.0, az), T).unwrap();
            check(&format!("r {r1} to {r2}, flat at {c}"), &cut, frustum(r1, r2, h) - cap(r1, r2, h, c));
            assert!(conics(&cut).iter().all(|k| !k.closed()) && !conics(&cut).is_empty());
            let off = intersection(&b, &slab(&[(c, -1.0), (12.0, -1.0), (12.0, h + 1.0), (c, h + 1.0)], 12.0, az), T).unwrap();
            check(&format!("r {r1} to {r2}, the cap at {c}"), &off, cap(r1, r2, h, c));
        }
    }
    // The flat's edge turning back beside the axis, a thousandth of the base radius from it: the same to rounding.
    for (j, c) in [5.0, 1.0, 0.1, 0.01].into_iter().enumerate() {
        let b = turned(&[(0.0, 0.0), (10.0, 0.0), (0.005, 12.0), (0.0, 12.0)], SEAMS[j]);
        let cut = difference(&b, &slab(&[(c, -1.0), (12.0, -1.0), (12.0, 13.0), (c, 13.0)], 12.0, 0.4), T).unwrap();
        check(&format!("r 10 to a point's blunting, flat at {c}"), &cut, frustum(10.0, 0.005, 12.0) - cap(10.0, 0.005, 12.0, c));
        let m = brep_core::area(&cut).unwrap();
        // The areas: the ends, the flat (a hyperbola's segment), the cone's face (its flat shadow's area times the slant over k).
        let (k, s) = (9.995f64 / 12.0, (100.0 - c * c).sqrt());
        let flat = (10.0 * s - c * c * ((10.0 + s) / c).ln()) / k;
        let ends = PI * 100.0 - segment(10.0, c) + PI * 0.005 * 0.005;
        let side = (PI * (100.0 - 0.005 * 0.005) - segment(10.0, c)) * (1.0 + k * k).sqrt() / k;
        assert!((m / (flat + ends + side) - 1.0).abs() <= 1e-12, "area at {c}: {m} want {}", flat + ends + side);
    }
    // Through the axis itself: two rulings, and half the cone is left.
    let b = turned(&[(0.0, 0.0), (10.0, 0.0), (6.0, 8.0), (0.0, 8.0)], 0.7);
    let half = difference(&b, &slab(&[(0.0, -1.0), (12.0, -1.0), (12.0, 9.0), (0.0, 9.0)], 12.0, 0.4), T).unwrap();
    check("half", &half, frustum(10.0, 6.0, 8.0) / 2.0);
    assert!(conics(&half).is_empty());
}

#[test]
fn an_oblique_flat_leaves_the_big_cone_less_the_oblique_one() {
    // Base radius 10, tip at `h`; a flat z = 5 + m x' right across it, below the frustum's top. What it takes away with the tip is
    // a cone over an ellipse: pi a b e / 3.
    let h = 20.0f64;
    let k = 10.0 / h;
    for (i, deg) in [2.0f64, 15.0, 25.0].into_iter().enumerate() {
        let m = deg.to_radians().tan();
        for (j, seam) in SEAMS.into_iter().enumerate() {
            let b = turned(&[(0.0, 0.0), (10.0, 0.0), (1.0, 18.0), (0.0, 18.0)], seam);
            let cut = slab(&[(-14.0, 5.0 - 14.0 * m), (14.0, 5.0 + 14.0 * m), (14.0, 40.0), (-14.0, 40.0)], 14.0, j as f64 + 0.3 * i as f64);
            let got = difference(&b, &cut, T).unwrap();
            // Its extremes along x': radius k (h - z) = +-x; the half-axes from them and from the depth across at the centre.
            let (xa, xb) = (k * (h - 5.0) / (1.0 + k * m), -k * (h - 5.0) / (1.0 - k * m));
            let a = (xa - xb) / 2.0 * (1.0 + m * m).sqrt();
            let mid = (xa + xb) / 2.0;
            let b2 = (k * (h - 5.0 - m * mid)).powi(2) - mid * mid;
            let e = (h - 5.0) / (1.0 + m * m).sqrt();
            check(&format!("oblique {deg}, seam {seam}"), &got, PI * 100.0 * h / 3.0 - PI * a * b2.sqrt() * e / 3.0);
            assert!(conics(&got).iter().all(|c| c.closed()));
        }
    }
}

/// The body left of a cone (base r at z 0, tip at h, blunted at 0.95 h) by the flat through the chord x = c of its base, leaning from the
/// upright by `lean` toward the axis.
fn leaned(r: f64, h: f64, c: f64, lean: f64, seam: f64) -> Brep {
    let b = turned(&[(0.0, 0.0), (r, 0.0), (0.05 * r, 0.95 * h), (0.0, 0.95 * h)], seam);
    let far = 3.0 * h;
    let up = |x: f64| (x - c) / lean.tan();
    // Beyond the flat: x more than c + z tan(lean).
    let tool = slab(&[(c - lean.tan() * h, up(c - lean.tan() * h)), (4.0 * r, up(c - lean.tan() * h)), (4.0 * r, far), (c + far * lean.tan(), far)], 2.0 * r, 0.3);
    difference(&b, &tool, T).unwrap()
}

#[test]
fn a_flat_parallel_to_a_ruling_is_the_parabola_from_both_sides() {
    let (r, h) = (10.0f64, 16.0f64);
    let tip = PI * r * r * h / 3.0 * 0.05f64.powi(3);
    let par = (r / h).atan();
    for (i, q) in [0.5f64, 0.1, 0.01, 0.001, -0.3].into_iter().enumerate() {
        let c = q * r;
        // Chord w, the parabola's height L along the flat, the tip's distance e.
        let (w, len, e) = (2.0 * (r * r - c * c).sqrt(), (r - c) / (2.0 * r) * r.hypot(h), h * (r + c) / r.hypot(h));
        let seg = if c >= 0.0 { segment(r, c) } else { PI * r * r - segment(r, -c) };
        let want = PI * r * r * h / 3.0 - tip - (h / 3.0 * seg - e / 3.0 * (2.0 / 3.0 * w * len));
        let b = leaned(r, h, c, par, SEAMS[i % 4]);
        check(&format!("parabola at {q}"), &b, want);
        // Either side of parallel, an ellipse and a hyperbola a hair apart, the volume moves with the angle and does not jump.
        let v0 = volume(&b).unwrap();
        let mut kinds = [0, 0];
        for p in 2..=13 {
            for (side, s) in [1.0, -1.0].into_iter().enumerate() {
                let d = 10f64.powi(-p);
                let near = leaned(r, h, c, par + s * d, SEAMS[(i + p as usize) % 4]);
                validate(&near, T).unwrap();
                let v = volume(&near).unwrap();
                // The flat turns about a chord: the volume between is at most the angle times half the reach squared times the width.
                assert!((v - v0).abs() <= d * r.hypot(h).powi(2) / 2.0 * 2.0 * r + 1e-12 * v0, "{q}, {:e} past parallel: {v} beside {v0}", s * d);
                let ks = conics(&near);
                kinds[side] += ks.iter().filter(|k| k.closed()).count().min(1);
                assert_eq!(tessellate(&near, 0.1, T).unwrap().mesh.boundary_loops().unwrap().len(), 0);
            }
        }
        assert!((kinds[0] >= 9) != (kinds[1] >= 9) && kinds[0].min(kinds[1]) == 0, "ellipses on one side only: {kinds:?}");
    }
}

#[test]
fn a_bolt_head_s_crown() {
    // A hexagon 13 across flats, 6.4 high; a 30 degree crown leaving a circle of radius 6.175 on its end.
    let (c, h) = (6.5f64, 6.4f64);
    let hex: Vec<(f64, f64)> = (0..6).map(|i| (c / (PI / 6.0).cos() * (PI / 3.0 * i as f64).cos(), c / (PI / 6.0).cos() * (PI / 3.0 * i as f64).sin())).collect();
    let r1 = 0.95 * c;
    let m = 30f64.to_radians().tan();
    let corner = c / (PI / 6.0).cos();
    let drop = (corner - r1) * m;
    // The crown's outline reaches past the corners.
    let crown = turned(&[(0.0, 0.0), (9.0, 0.0), (9.0, h - (9.0 - r1) * m), (r1, h), (0.0, h)], 0.35);
    let head = combine(&block(&hex, 0.0, h), &crown, Op::Intersection, T).unwrap().0;
    let area = 6.0 * c * c * (PI / 6.0).tan();
    check("crown", &head, area * (h - drop) + frustum(corner, r1, drop) - 6.0 * cap(corner, r1, drop, c));
    assert_eq!(conics(&head).len(), 6 + 1, "a hyperbola a flat, one of them cut by the crown's seam");
    // A slot across the crown runs over four of the new edges: the same solid whichever is cut first.
    let slot = slab(&[(-1.0, 4.9), (1.0, 4.9), (1.0, 7.0), (-1.0, 7.0)], 9.0, 0.2);
    let v = volume(&difference(&head, &slot, T).unwrap()).unwrap();
    let x = intersection(&difference(&block(&hex, 0.0, h), &slot, T).unwrap(), &crown, T).unwrap();
    check("slot across the crown", &x, v);
}

#[test]
fn a_keyway_through_a_chamfered_bore() {
    // A hub r 12, 20 long, bored r 5 and chamfered 0.5 at both mouths; a keyway 3 wide to 6.3 from the axis.
    let (r, d, w, x) = (5.0f64, 0.5f64, 1.5f64, 6.3f64);
    let hub = turned(&[(r + d, 0.0), (12.0, 0.0), (12.0, 20.0), (r + d, 20.0), (r, 20.0 - d), (r, d)], 0.7);
    let key = block(&[(0.0, -w), (x, -w), (x, w), (0.0, w)], -1.0, 21.0);
    let keyed = difference(&hub, &key, T).unwrap();
    // The slot's part outside a bore of radius q: w x - w sqrt(q^2 - w^2) / 2 - q^2 asin(w / q) / 2, twice; over a chamfer its integral.
    let a = |q: f64| w * (q * q - w * w).sqrt() + q * q * (w / q).asin();
    let g = |q: f64| {
        let s = (q * q - w * w).sqrt();
        q * q * q / 3.0 * (w / q).asin() + 2.0 / 3.0 * w * q * s - w * w * w / 3.0 * (q + s).ln()
    };
    let slot = (2.0 * w * x - a(r)) * (20.0 - 2.0 * d) + 2.0 * (2.0 * w * x * d - (g(r + d) - g(r)));
    let body = PI * 144.0 * 20.0 - PI * r * r * (20.0 - 2.0 * d) - 2.0 * frustum(r + d, r, d);
    check("keyed hub", &keyed, body - slot);
    assert_eq!(conics(&keyed).len(), 4);
    // The chamfer after the keyway, as a cone cut out of the keyed bore, is the same solid.
    let plain = turned(&[(r, 0.0), (12.0, 0.0), (12.0, 20.0), (r, 20.0)], 0.7);
    let sink = |z: f64, s: f64| turned(&if s > 0.0 { [(0.0, z), (r + d, z), (r - 0.5, z + d + 0.5), (0.0, z + d + 0.5)] } else { [(0.0, z - d - 0.5), (r - 0.5, z - d - 0.5), (r + d, z), (0.0, z)] }, 1.3);
    let late = difference(&difference(&difference(&plain, &key, T).unwrap(), &sink(0.0, 1.0), T).unwrap(), &sink(20.0, -1.0), T).unwrap();
    check("chamfered after", &late, body - slot);
}

#[test]
fn a_countersink_over_an_edge_and_over_a_corner() {
    // A plate 60 x 40 x 10; a 90 degree countersink r 6 on a bore r 3.3, 4 from an edge, then 4 from two.
    let plate = block(&[(0.0, 0.0), (60.0, 0.0), (60.0, 40.0), (0.0, 40.0)], 0.0, 10.0);
    let (big, r) = (6.0f64, 3.3f64);
    let sink = |x: f64, y: f64, seam: f64| {
        let e = Vec3::new(seam.cos(), seam.sin(), 0.0);
        let f = Frame::new(Vec3::new(x, y, 10.0), e.cross(-Vec3::Z), e).unwrap();
        revolve(&poly(&[(0.0, 0.0), (big, 0.0), (r, big - r), (r, 12.0), (0.0, 12.0)]), &f, Vec2::new(0.0, 0.0), Vec2::new(0.0, 1.0), TAU, T).unwrap()
    };
    let whole = frustum(big, r, big - r) + PI * r * r * (10.0 - big + r);
    let lost = cap(big, r, big - r, 4.0);
    for seam in SEAMS {
        check(&format!("over the edge, seam {seam}"), &difference(&plate, &sink(4.0, 20.0, seam), T).unwrap(), 24000.0 - whole + lost);
    }
    // Over the corner: the two caps do not overlap (4 sqrt 2 = 5.66 is under 6: they do, by the corner's own piece).
    let b = difference(&plate, &sink(4.0, 4.0, 0.3), T).unwrap();
    // Outside both sides at radius q > 4 sqrt 2: over the quadrant, segment(q, 4) - (the corner square's part): by the strip integral.
    let both = |q: f64| if q * q <= 32.0 { 0.0 } else { q * q / 2.0 * (PI / 2.0 - 2.0 * (4.0 / q).asin()) - 4.0 * (q * q - 16.0).sqrt() + 16.0 };
    let (n, a, z) = (4000, 32f64.sqrt(), big);
    let s = (z - a) / n as f64;
    let double: f64 = (0..=n).map(|i| both(a + s * i as f64) * if i == 0 || i == n { 1.0 } else if i % 2 == 1 { 4.0 } else { 2.0 }).sum::<f64>() * s / 3.0;
    check("over the corner", &b, 24000.0 - whole + 2.0 * lost - double);
}

#[test]
fn a_flat_almost_through_the_tip_is_refused_and_the_margin_is_measured() {
    // A cone r 10 down to 2 over 16; the flat along the axis at c, its section's rate of radius 10 / c.
    let b = turned(&[(0.0, 0.0), (10.0, 0.0), (2.0, 16.0), (0.0, 16.0)], 0.7);
    let cut = |c: f64| difference(&b, &slab(&[(c, -1.0), (12.0, -1.0), (12.0, 17.0), (c, 17.0)], 12.0, 0.4), T);
    for c in [3e-2, 3e-3, 1.1e-3] {
        let got = volume(&cut(c).unwrap()).unwrap();
        let want = frustum(10.0, 2.0, 16.0) - cap(10.0, 2.0, 16.0, c);
        println!("flat {c} from the axis: {got}, apart by {:.1e}", (got / want - 1.0).abs());
        assert!((got / want - 1.0).abs() <= 1e-12);
    }
    for c in [0.9e-3, 1e-5, 2e-6] {
        assert_eq!(cut(c), Err(Refusal::Unsupported(NEAR_TIP)), "{c}");
    }
    assert!(cut(0.0).is_ok());
    // A pointed cone: the cut that comes to the point is refused, even one that stays clear of the point.
    let sharp = turned(&[(0.0, 0.0), (10.0, 0.0), (0.0, 16.0)], 0.7);
    let r = difference(&sharp, &slab(&[(3.0, -1.0), (12.0, -1.0), (12.0, 17.0), (3.0, 17.0)], 12.0, 0.4), T);
    assert_eq!(r, Err(Refusal::Unsupported(ON_TIP)));
    // A flat that meets only the endless cone, not the face, is no cut of it.
    let base = turned(&[(0.0, 0.0), (10.0, 0.0), (10.0, 5.0), (0.0, 21.0)], 0.7);
    let low = difference(&base, &slab(&[(3.0, -1.0), (12.0, -1.0), (12.0, 2.0), (3.0, 2.0)], 12.0, 0.4), T).unwrap();
    check("a flat milled under a pointed roof", &low, PI * 100.0 * 5.0 + PI * 1600.0 / 3.0 - 2.0 * segment(10.0, 3.0));
    // The same up to the rim itself: the cone's rim is cut where the flat ends.
    let rim = difference(&base, &slab(&[(3.0, -1.0), (12.0, -1.0), (12.0, 5.0), (3.0, 5.0)], 12.0, 0.4), T).unwrap();
    check("a flat milled to a pointed roof's rim", &rim, PI * 100.0 * 5.0 + PI * 1600.0 / 3.0 - 5.0 * segment(10.0, 3.0));
    let blunt = turned(&[(0.0, 0.0), (10.0, 0.0), (10.0, 5.0), (9.0, 6.0), (0.0, 6.0)], 0.7);
    for z in [2.0, 5.0] {
        let milled = difference(&blunt, &slab(&[(3.0, -1.0), (12.0, -1.0), (12.0, z), (3.0, z)], 12.0, 0.4), T).unwrap();
        check("a flat milled under a chamfer", &milled, PI * 500.0 + frustum(10.0, 9.0, 1.0) - z * segment(10.0, 3.0));
    }
    // And under a rounded rim, whose torus takes no node of the flat's.
    let rod = turned(&[(0.0, 0.0), (10.0, 0.0), (10.0, 6.0), (0.0, 6.0)], 0.7);
    let rim = rod.edges.iter().find(|e| matches!(e.curve, Curve::Circle { f, .. } if f.o.z == 6.0)).unwrap().id;
    let round = fillet(&rod, &[rim], 1.0, T).unwrap();
    let milled = difference(&round, &slab(&[(3.0, -1.0), (12.0, -1.0), (12.0, 2.0), (3.0, 2.0)], 12.0, 0.4), T).unwrap();
    check("a flat milled under a rounded rim", &milled, volume(&round).unwrap() - 2.0 * segment(10.0, 3.0));
}

#[test]
fn a_bore_beside_the_edge_is_shown_clear_or_refused() {
    // A cone with a flat at x = 6; bores square to the flat, r 1, below the hyperbola's top (z = 8 at y = 0, radius 6).
    let b = turned(&[(0.0, 0.0), (10.0, 0.0), (5.0, 10.0), (0.0, 10.0)], 0.7);
    let flat = difference(&b, &slab(&[(6.0, -1.0), (12.0, -1.0), (12.0, 11.0), (6.0, 11.0)], 12.0, 0.0), T).unwrap();
    let bore = |z: f64| {
        let f = Frame::new(Vec3::new(4.0, 0.0, z), Vec3::X, Vec3::Y).unwrap();
        let c = Loop { edges: vec![Edge::Arc { arc: brep_core::Arc2 { centre: Vec2::new(0.0, 0.0), radius: 1.0, start: 0.3, sweep: TAU }, src: EntityId(1) }], area: PI };
        difference(&flat, &extrude(&Profile { outer: c, holes: vec![] }, &f, Vec3::X, 2.0, T).unwrap(), T)
    };
    let v = volume(&flat).unwrap();
    for gap in [1.0, 1e-2, 1e-4] {
        let got = volume(&bore(7.0 - gap).unwrap_or_else(|e| panic!("{gap}: {e:?}"))).unwrap();
        assert!(((v - 2.0 * PI - got) / v).abs() < 1e-12, "{gap}: {got}");
    }
    // Touching the edge at its top, within the tolerance of it, and across it.
    for z in [7.0, 7.0 - 5e-7, 7.5] {
        assert!(bore(z).is_err(), "{z}");
    }
    // A blind bore up from the base, off the axis, its end's rim a gap short of the cone face: only near.rs judges that pair, and only
    // a clear one is built.
    let blind = |gap: f64| {
        let c = Loop { edges: vec![Edge::Arc { arc: brep_core::Arc2 { centre: Vec2::new(-6.0 + gap, 0.0), radius: 1.0, start: 0.3, sweep: TAU }, src: EntityId(1) }], area: PI };
        difference(&flat, &extrude(&Profile { outer: c, holes: vec![] }, &Frame::WORLD, Vec3::Z, 6.0, T).unwrap(), T)
    };
    for gap in [1.0, 1e-3, 1e-5] {
        let got = volume(&blind(gap).unwrap_or_else(|e| panic!("{gap}: {e:?}"))).unwrap();
        assert!(((v - 6.0 * PI - got) / v).abs() < 1e-12, "{gap}: {got}");
    }
    for gap in [0.0, 5e-7, -5e-7] {
        assert!(blind(gap).is_err(), "{gap}");
    }
    // CONE-CYL (SR1665), old -> new: out through the side by a tenth was refused; it is built (its volume: cone_cyl.rs).
    assert!(blind(-0.1).is_ok_and(|b| validate(&b, T).is_ok()));
    // About the cone's own axis a bore meets the edge where its radius is the bore's: closed form, built (reamed out past the flat).
    let keyed = |r: f64| difference(&flat, &turned(&[(0.0, -1.0), (r, -1.0), (r, 11.0), (0.0, 11.0)], 1.9), T);
    for r in [5.5f64, 6.5, 7.0] {
        let got = volume(&keyed(r).unwrap()).unwrap();
        // Of the frustum outside the bore, less the cap outside it. The bore leaves the cone's top at z = 20 - 2 r.
        let (top, end) = if r > 5.0 { (20.0 - 2.0 * r, r) } else { (10.0, 5.0) };
        let lost = cap(10.0, end, top, 6.0) - top * segment(r, 6.0);
        let want = frustum(10.0, end, top) - PI * r * r * top - lost;
        assert!((got / want - 1.0).abs() <= 1e-12, "reamed {r}: {got} vs {want}");
    }
    // Another cone about that axis has no closed form asked of it here: shown clear, or refused.
    let sink = |r: f64| difference(&flat, &turned(&[(0.0, 9.0), (r - 1.0, 9.0), (r + 1.0, 11.0), (0.0, 11.0)], 1.9), T);
    assert!(sink(3.0).is_ok() && sink(5.9).is_err());
    assert!(CONE_NEAR.starts_with("the edge of a flat cut across a cone runs into"));
}

#[test]
fn what_is_still_refused_after_the_cut() {
    let b = turned(&[(0.0, 0.0), (10.0, 0.0), (6.0, 8.0), (0.0, 8.0)], 0.7);
    let cut = difference(&b, &slab(&[(5.0, -1.0), (12.0, -1.0), (12.0, 9.0), (5.0, 9.0)], 12.0, 0.4), T).unwrap();
    let e = cut.edges.iter().find(|e| matches!(e.curve, Curve::Conic(_))).unwrap().id;
    assert!(fillet(&cut, &[e], 0.5, T).is_err());
    let f = cut.faces.iter().find(|f| matches!(f.surface, Surface::Plane { .. })).unwrap().id;
    assert!(shell(&cut, f, 0.5, T).is_err());
    // Mirrored and moved it is the same body, its section carried.
    let v = volume(&cut).unwrap();
    let m = cut.mirrored(&brep_core::Plane::from_point_normal(Vec3::X * 20.0, Vec3::new(1.0, 0.4, 0.2)).unwrap()).unwrap();
    validate(&m, T).unwrap();
    assert!((volume(&m).unwrap() / v - 1.0).abs() < 1e-14 && conics(&m).len() == conics(&cut).len());
    // Joined to a block that covers the flat: the cone face keeps its cut.
    let wide = slab(&[(5.0, -1.0), (12.0, -1.0), (12.0, 9.0), (5.0, 9.0)], 12.0, 0.4);
    assert!((volume(&union(&cut, &wide, T).unwrap()).unwrap() / (v + 7.0 * 24.0 * 10.0) - 1.0).abs() < 1e-13);
}
