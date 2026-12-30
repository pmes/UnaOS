// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! DRILL-POINT (LEDGER SR1987): a drill through the pointed bottom of a drilled hole, and what else takes a ring off a cone that comes to its point: nine
//! pairs of seams, both orders, four lengths, against rings and frusta to 1e-12; solid cones; leaning and mirrored; the bands by the point.

mod common;

use brep_core::trim::ON_TIP;
use brep_core::{Brep, Frame, Refusal, Surface, Tol, Transform, Vec2, Vec3, area, difference, extrude, intersection, revolve, tessellate, union, validate, volume};
use common::{manifold_chi, mesh_volume};
use sketch_core::{Edge, EntityId, Loop, Profile};
use std::f64::consts::{PI, TAU};

const T: Tol = Tol::DEFAULT;
const SEAMS: [f64; 3] = [0.0, 0.4, PI];

fn poly(q: &[(f64, f64)]) -> Profile {
    let n = q.len();
    let area = (0..n).map(|i| (q[i].0 * q[(i + 1) % n].1 - q[(i + 1) % n].0 * q[i].1) / 2.0).sum();
    Profile { outer: Loop { edges: (0..n).map(|i| Edge::Line { from: Vec2::new(q[i].0, q[i].1), to: Vec2::new(q[(i + 1) % n].0, q[(i + 1) % n].1), src: EntityId(i as u32) }).collect(), area }, holes: vec![] }
}

/// The outline (radius, z) turned about z, its seam at `seam`.
fn turned(q: &[(f64, f64)], seam: f64) -> Brep {
    let e = Vec3::new(seam.cos(), seam.sin(), 0.0);
    revolve(&poly(q), &Frame::new(Vec3::ZERO, e.cross(Vec3::Z), e).unwrap(), Vec2::new(0.0, 0.0), Vec2::new(0.0, 1.0), TAU, T).unwrap()
}

fn rod(r: f64, z0: f64, z1: f64, seam: f64) -> Brep {
    turned(&[(0.0, z0), (r, z0), (r, z1), (0.0, z1)], seam)
}

fn frustum(a: f64, b: f64, h: f64) -> f64 {
    PI * h * (a * a + a * b + b * b) / 3.0
}

/// Sound, its volume `want` to 1e-12, its mesh closed and no triangle without area at two chords.
fn check(what: &str, b: &Brep, want: f64) {
    validate(b, T).unwrap_or_else(|e| panic!("{what}: {e:?}"));
    let got = volume(b).unwrap();
    assert!((got / want - 1.0).abs() < 1e-12, "{what}: {got} for {want}, {:.1e}", (got / want - 1.0).abs());
    for chord in [0.3, 0.05] {
        let m = tessellate(b, chord, T).unwrap_or_else(|e| panic!("{what} at {chord}: {e:?}")).mesh;
        manifold_chi(&m).unwrap_or_else(|e| panic!("{what} at {chord}: {e}"));
        assert!((mesh_volume(&m) - want).abs() < area(b).unwrap() * chord, "{what} at {chord}");
        for t in &m.triangles {
            let [p, q, r] = t.map(|i| m.positions[i as usize]);
            assert!((q - p).cross(r - p).mag() > 0.0, "{what} at {chord}: a triangle of no area");
        }
    }
}

/// The drill's point: 118 degrees, so `r / tan 59` high.
fn point(r: f64) -> f64 {
    r / 59f64.to_radians().tan()
}

fn drill(r: f64, to: f64, seam: f64) -> Brep {
    turned(&[(0.0, -1.0), (r, -1.0), (r, to), (0.0, to + point(r))], seam)
}

#[test]
fn a_drill_through_the_bottom_of_a_drilled_hole() {
    let bar = rod(10.0, 0.0, 30.0, 0.7);
    let whole = PI * 100.0 * 30.0;
    // What the 8 mm drill takes to 16, and of its point down to where the 6 mm one runs.
    let h = point(4.0) * 0.25;
    let through = whole - 256.0 * PI - frustum(4.0, 3.0, h) - 9.0 * PI * (14.0 - h);
    for a in SEAMS {
        let blind = difference(&bar, &drill(4.0, 16.0, a), T).unwrap();
        for b in SEAMS {
            let say = |s: &str| format!("{s}, seams at {a} and {b}");
            for (what, z0) in [("right through", -1.0), ("from the far side into the bore", 10.0), ("from the far side to the bore's end", 16.0)] {
                check(&say(what), &difference(&blind, &rod(3.0, z0, 31.0, b), T).unwrap(), through);
            }
            check(&say("the narrow one first"), &difference(&difference(&bar, &rod(3.0, -1.0, 31.0, b), T).unwrap(), &drill(4.0, 16.0, a), T).unwrap(), through);
            // From the near side, its flat end past the point.
            let z = 16.0 + point(4.0);
            check(&say("on from the point"), &difference(&blind, &rod(3.0, -1.0, z + 5.0, b), T).unwrap(), whole - 256.0 * PI - frustum(4.0, 3.0, h) - 9.0 * PI * (z + 5.0 - 16.0 - h));
            // One pointed drill through another's point, the smaller deeper.
            check(&say("a pointed one through it"), &difference(&blind, &drill(3.0, 24.0, b), T).unwrap(), whole - 256.0 * PI - frustum(4.0, 3.0, h) - 9.0 * PI * (8.0 - h) - 3.0 * PI * point(3.0));
            // A counterbore's flat floor that takes the point away.
            check(&say("the bottom made flat"), &difference(&blind, &rod(4.0, -1.0, 18.5, b), T).unwrap(), whole - 16.0 * 18.5 * PI);
        }
    }
}

#[test]
fn a_solid_cone_that_comes_to_its_point() {
    // A lathe centre 10 across, 60 degrees: drilled, sawn square, its end held in a cup, a pin through it joined on.
    let tall = 5.0 * 3f64.sqrt();
    for a in SEAMS {
        let centre = turned(&[(0.0, 0.0), (5.0, 0.0), (5.0, 12.0), (0.0, 12.0 + tall)], a);
        let v = 25.0 * 12.0 * PI + 25.0 * PI * tall / 3.0;
        check("the centre", &centre, v);
        for b in SEAMS {
            let hole = rod(1.0, -1.0, 30.0, b);
            let long = 12.0 + tall * 0.8;
            let took = PI * long + PI * tall * 0.2 / 3.0;
            check("drilled", &difference(&centre, &hole, T).unwrap(), v - took);
            check("its core", &intersection(&centre, &hole, T).unwrap(), took);
            check("a pin through it", &union(&centre, &rod(1.0, 1.0, 30.0, b), T).unwrap(), v - PI * tall * 0.2 / 3.0 + PI * (30.0 - long));
            let square = extrude(&poly(&[(-9.0, -9.0), (9.0, -9.0), (9.0, 9.0), (-9.0, 9.0)]), &Frame::new(Vec3::Z * (12.0 + tall * 0.5), Vec3::Z, Vec3::X).unwrap(), Vec3::Z, 20.0, T).unwrap();
            check("its point sawn off", &difference(&centre, &square, T).unwrap(), v - 25.0 * PI * tall / 24.0);
            check("the point alone", &intersection(&centre, &square, T).unwrap(), 25.0 * PI * tall / 24.0);
        }
    }
}

#[test]
fn leaning_and_mirrored_and_ring_on_ring() {
    let bar = rod(10.0, 0.0, 30.0, 0.7);
    let made = difference(&difference(&bar, &drill(4.0, 16.0, 0.4), T).unwrap(), &rod(3.0, -1.0, 31.0, 2.0), T).unwrap();
    let want = volume(&made).unwrap();
    let lean = Transform { rot: geom_core::Quat::from_axis_angle(Vec3::new(1.0, 2.0, -0.5), 0.9).unwrap(), trans: Vec3::new(30.0, -7.0, 4.0), scale: 1.0 };
    let at = |b: &Brep| b.transformed(&lean).unwrap();
    check("leaning", &difference(&difference(&at(&bar), &at(&drill(4.0, 16.0, 0.4)), T).unwrap(), &at(&rod(3.0, -1.0, 31.0, 2.0)), T).unwrap(), want);
    let plane = geom_core::Plane::from_point_normal(Vec3::ZERO, Vec3::new(1.0, 0.3, 0.2)).unwrap();
    let to = |b: &Brep| b.mirrored(&plane).unwrap();
    check("mirrored", &difference(&difference(&to(&bar), &to(&drill(4.0, 16.0, 0.4)), T).unwrap(), &to(&rod(3.0, -1.0, 31.0, 2.0)), T).unwrap(), want);
    // Two rings on one point, each in arcs of its own.
    let two = difference(&difference(&bar, &drill(4.0, 16.0, 0.4), T).unwrap(), &turned(&[(0.0, 10.0), (3.0, 10.0), (3.0, 17.0), (2.5, 17.0), (2.5, 31.0), (0.0, 31.0)], 1.3), T).unwrap();
    // The point stands at 16 to 18.4: 3 wide at 16.6, 2.5 wide at 16.9, so the 2.5 one runs under the floor of the 3.
    let h = |r: f64| (4.0 - r) / 59f64.to_radians().tan();
    check("a stepped one", &two, PI * 3000.0 - 256.0 * PI - frustum(4.0, 3.0, h(3.0)) - 9.0 * PI * (1.0 - h(3.0)) - 6.25 * PI * 13.0);
}

/// By the point: a flat square to the cone that leaves a ring of radius q there. And a cut that is no ring keeps its refusal, which says what does build.
#[test]
fn by_the_point() {
    let cone = turned(&[(0.0, 0.0), (10.0, 0.0), (0.0, 10.0)], 0.7);
    let saw = |z: f64| extrude(&poly(&[(-20.0, -20.0), (20.0, -20.0), (20.0, 20.0), (-20.0, 20.0)]), &Frame::new(Vec3::Z * z, Vec3::Z, Vec3::X).unwrap(), Vec3::Z, 30.0, T).unwrap();
    let whole = 1000.0 * PI / 3.0;
    for q in [1e-2, 1e-4, 4e-6] {
        let b = difference(&cone, &saw(10.0 - q), T).unwrap();
        validate(&b, T).unwrap();
        assert!(b.faces.len() == 3 && (volume(&b).unwrap() / (whole - PI * q * q * q / 3.0) - 1.0).abs() < 1e-12, "{q}");
    }
    // Nearer, what is left of the point is too small to be told in from out; under twice the tolerance it is a sliver, as anywhere; within it the two only
    // touch.
    for q in [3e-6, 1.9e-6, 1.1e-6, 0.9e-6, 1e-7, 0.0, -1e-7, -0.9e-6] {
        let r = difference(&cone, &saw(10.0 - q), T);
        let said = r.unwrap_err().words();
        println!("{q}: {said}");
        assert!(said.contains(' ') && !said.contains('{'), "{q}: {said}");
    }
    // The ring's own band, on a needle a hundred times as tall as it is wide: its radius 1.1 and 0.9 of the tolerance, a tenth of a micron and more below the point.
    let needle = turned(&[(0.0, 0.0), (1.0, 0.0), (0.0, 100.0)], 0.7);
    for (r, builds) in [(2e-6, true), (1.1e-6, true), (0.9e-6, false), (0.5e-6, false)] {
        let b = difference(&needle, &saw(100.0 - 100.0 * r), T);
        println!("a ring of {r}: {:?}", b.as_ref().map(|b| b.faces.len()));
        assert_eq!(b.is_ok(), builds, "{r}");
    }
    // Clear above it nothing is taken.
    assert_eq!(volume(&difference(&cone, &saw(10.0 + 1.1e-6), T).unwrap()).unwrap(), volume(&cone).unwrap());
    let side = difference(&cone, &extrude(&poly(&[(3.0, -1.0), (12.0, -1.0), (12.0, 11.0), (3.0, 11.0)]), &Frame::new(Vec3::Y * 12.0, -Vec3::Y, Vec3::X).unwrap(), -Vec3::Y, 24.0, T).unwrap(), T);
    assert_eq!(side, Err(Refusal::Unsupported(ON_TIP)));
    // Part of a drill's round, clear of the point, takes no whole ring.
    let part = Profile { outer: Loop { edges: vec![Edge::Arc { arc: geom_core::Arc2 { centre: Vec2::new(0.0, 0.0), radius: 3.0, start: 0.3, sweep: 2.2 }, src: EntityId(0) }, Edge::Line { from: Vec2::new(3.0 * 2.5f64.cos(), 3.0 * 2.5f64.sin()), to: Vec2::new(3.0 * 0.3f64.cos(), 3.0 * 0.3f64.sin()), src: EntityId(1) }], area: 1.0 }, holes: vec![] };
    let part = extrude(&part, &Frame::new(Vec3::Z * -1.0, Vec3::Z, Vec3::X).unwrap(), Vec3::Z, 20.0, T).unwrap();
    assert_eq!(difference(&cone, &part, T), Err(Refusal::Unsupported(ON_TIP)));
    assert!(ON_TIP.contains("a hole or a flat square to the cone's own line builds"));
    assert!(cone.faces.iter().any(|f| matches!(f.surface, Surface::Cone { .. })));
}
