// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! Rules of the boolean for a body that touches what it rises from, each tried away from any rounding: a cove, the strip of a skirting board, whose hollow runs out
//! onto the floor without an angle.
//! TIE-ON-ROUND (LEDGER SR1995): where two edges leave a corner of a round face along one line and one of them ends there, they are told apart by how they bend.

mod common;

use brep_core::primitives::{box_, cylinder};
use brep_core::{Brep, Frame, Quat, Refusal, Surface, Tol, Transform, Vec2, Vec3, area, difference, extrude, tessellate, union, validate, volume};
use common::{manifold_chi, mesh_volume};
use sketch_core::{Edge, EntityId, Loop, Profile};
use std::f64::consts::{FRAC_PI_2, PI};

const T: Tol = Tol::DEFAULT;

fn at(b: Brep, x: f64, y: f64, z: f64) -> Brep {
    b.transformed(&Transform::from_translation(Vec3::new(x, y, z))).unwrap()
}
fn spun(b: Brep, axis: Vec3, a: f64) -> Brep {
    b.transformed(&Transform::from_rotation(Quat::from_axis_angle(axis, a).unwrap()).unwrap()).unwrap()
}
fn line(a: Vec2, b: Vec2, k: u32) -> Edge {
    Edge::Line { from: a, to: b, src: EntityId(k) }
}

/// The cove's section, from its foot at the origin: along the floor (x), up a wall that stands `phi` from it, hollowed by a ball of r that touches both.
fn section(r: f64, phi: f64) -> Profile {
    let s = r / (phi / 2.0).tan();
    let (p, q) = (Vec2::new(s, 0.0), Vec2::new(s * phi.cos(), s * phi.sin()));
    let arc = Edge::Arc { arc: brep_core::Arc2 { centre: Vec2::new(s, r), radius: r, start: -FRAC_PI_2, sweep: phi - PI }, src: EntityId(1) };
    Profile { outer: Loop { edges: vec![line(Vec2::new(0.0, 0.0), p, 0), arc, line(q, Vec2::new(0.0, 0.0), 2)], area: 1.0 }, holes: vec![] }
}

/// A cove on the floor z = 0 whose wall stands in y = 4, its hollow toward +y, from x = `from` to `to`.
fn cove(r: f64, phi: f64, from: f64, to: f64) -> Brep {
    extrude(&section(r, phi), &Frame::new(Vec3::new(from, 4.0, 0.0), Vec3::X, Vec3::Y).unwrap(), Vec3::X, to - from, T).unwrap()
}

/// Between a and b, by tanh-sinh steps.
fn sum(a: f64, b: f64, f: &dyn Fn(f64) -> f64) -> f64 {
    let (h, m, w) = (1.0 / 32.0, (a + b) / 2.0, (b - a) / 2.0);
    (-130..=130).map(|i| {
        let u = FRAC_PI_2 * (i as f64 * h).sinh();
        f(m + w * u.tanh()) * w * FRAC_PI_2 * (i as f64 * h).cosh() / u.cosh().powi(2) * h
    }).sum()
}

/// An upright cove's volume where it is `long(d)` long at d out from its wall.
fn hollow(r: f64, long: impl Fn(f64) -> f64) -> f64 {
    sum(0.0, r, &|d| (r - (r * r - (r - d) * (r - d)).max(0.0).sqrt()) * long(d))
}

fn check(what: &str, b: &Brep, want: f64) {
    validate(b, T).unwrap_or_else(|e| panic!("{what}: {e:?}"));
    let got = volume(b).unwrap();
    println!("{what}: {got:.12} for {want:.12}, {:.1e}", (got / want - 1.0).abs());
    assert!((got / want - 1.0).abs() < 1e-12, "{what}: {got} for {want}");
    for chord in [0.3, 0.05] {
        let m = tessellate(b, chord, T).unwrap_or_else(|e| panic!("{what} at {chord}: {e:?}")).mesh;
        manifold_chi(&m).unwrap_or_else(|e| panic!("{what} at {chord}: {e}"));
        assert!((mesh_volume(&m) - want).abs() < area(b).unwrap() * chord, "{what} at {chord}");
    }
}

/// A floor 140 by 80 by 12, its top at z = 0, and a post of 20 on it, 33 high, the seam of its wall at `seam`.
fn post(seam: f64) -> Brep {
    union(&at(box_(140.0, 80.0, 12.0, T).unwrap(), -50.0, -40.0, -12.0), &spun(cylinder(20.0, 33.0, T).unwrap(), Vec3::Z, seam), T).unwrap()
}
const FLOOR: f64 = 140.0 * 80.0 * 12.0 + 400.0 * PI * 33.0;

/// The cove's edge on the post's wall ends on the post's foot, along it: either body first, and taken out of a block the same shape as the two.
#[test]
fn a_cove_that_runs_into_a_post() {
    for seam in [0.0, 0.2, 0.3, 2.0, PI] {
        let b = post(seam);
        for r in [0.5, 2.0, 6.0] {
            let c = cove(r, FRAC_PI_2, 10.0, 45.0);
            let want = FLOOR + hollow(r, |d| 45.0 - (400.0 - (4.0 + d) * (4.0 + d)).sqrt());
            check(&format!("r {r}, seam {seam}"), &union(&b, &c, T).unwrap(), want);
            check(&format!("r {r}, seam {seam}, the cove first"), &union(&c, &b, T).unwrap(), want);
            // Its imprint: the room round the post, the cove taken from it, the same line on the wall from the other side.
            let room = difference(&at(box_(100.0, 60.0, 20.0, T).unwrap(), -40.0, -30.0, 0.0), &spun(cylinder(20.0, 33.0, T).unwrap(), Vec3::Z, seam), T).unwrap();
            check(&format!("r {r}, seam {seam}, out of the room"), &difference(&room, &c, T).unwrap(), 100.0 * 60.0 * 20.0 - 8000.0 * PI - (want - FLOOR));
        }
    }
}

/// Cut off at a slope, the hollow's end is an ellipse that leaves the floor's line along it.
#[test]
fn a_cove_cut_off_at_a_slope() {
    for lean in [0.2f64, 0.7, -0.5] {
        for r in [0.5, 3.0] {
            // The flat through (45, 4, 0), turned about the upright by `lean`: at d out the cove ends d tan(lean) sooner.
            let saw = at(spun(at(box_(60.0, 120.0, 40.0, T).unwrap(), 0.0, -60.0, -20.0), Vec3::Z, lean), 45.0, 4.0, 0.0);
            check(&format!("sloped {lean}, r {r}"), &difference(&cove(r, FRAC_PI_2, 10.0, 80.0), &saw, T).unwrap(), hollow(r, |d| 35.0 - d * lean.tan()));
        }
    }
}

/// Where both edges go on past the corner they only touch, and that stays refused: a drill whose mouth touches the end of its shaft, on the shaft's wall; the same
/// mouth in a flat. (The rule's first form let them through; slanted_edge.rs `one_that_only_touches_the_edge` and slanted_mouth.rs `a_rim_that_only_touches` hold it too.)
#[test]
fn two_that_only_touch_stay_refused() {
    let shaft = cylinder(15.0, 30.0, T).unwrap();
    let up = 30f64.to_radians();
    let drill = |off: f64| {
        let (d, n) = (Vec3::new(up.cos(), 0.0, up.sin()), Vec3::new(15.0, 0.0, 30.0 + off - 2.0 / up.cos()));
        let c = spun(cylinder(2.0, 180.0, T).unwrap(), Vec3::Y, FRAC_PI_2 - up);
        at(c, n.x - 90.0 * d.x, 0.0, n.z - 90.0 * d.z)
    };
    for (what, r) in [("cut", difference(&shaft, &drill(0.0), T)), ("joined", union(&shaft, &drill(0.0), T))] {
        assert!(matches!(r, Err(Refusal::Contact { .. } | Refusal::Unsupported(_))), "{what}: {:?}", r.map(|b| volume(&b)));
    }
    for off in [-1e-2, 1e-2] {
        validate(&difference(&shaft, &drill(off), T).unwrap(), T).unwrap();
    }
    // A slanted hole through a plate, its oval mouth just touching the plate's side.
    let plate = box_(60.0, 40.0, 10.0, T).unwrap();
    let lean = 0.4f64;
    let hole = |off: f64| at(spun(cylinder(3.0, 80.0, T).unwrap(), Vec3::Y, lean), 3.0 / lean.cos() - 40.0 * lean.sin() + off, 20.0, -40.0 * lean.cos());
    let r = difference(&plate, &hole(0.0), T);
    assert!(r.is_err(), "{:?}", r.map(|b| volume(&b)));
    assert!(plate.faces.iter().all(|f| matches!(f.surface, Surface::Plane { .. })));
}
