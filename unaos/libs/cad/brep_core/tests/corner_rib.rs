// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CORNER-RIB (LEDGER SR1666): a gusset drawn into the corner of an L whose inside edge is already round. Its flat sides run on past the
//! round's tangent lines, so two flats and the round share those lines and two edges leave each corner along one tangent. Closed form:
//! the L, the round's (1 - pi / 4) r^2 along what the gusset leaves bare, the gusset's own prism down to the sharp corner. And the
//! tangents that stay refused.

use brep_core::{Brep, Curve, Frame, Refusal, Tol, Vec2, Vec3, difference, extrude, fillet, intersection, tessellate, union, validate, volume};
use sketch_core::{Edge, EntityId, Loop, Profile};
use std::f64::consts::PI;

const T: Tol = Tol::DEFAULT;

fn poly(q: &[(f64, f64)]) -> Profile {
    let n = q.len();
    let area = (0..n).map(|i| (q[i].0 * q[(i + 1) % n].1 - q[(i + 1) % n].0 * q[i].1) / 2.0).sum();
    let edges = (0..n).map(|i| Edge::Line { from: Vec2::new(q[i].0, q[i].1), to: Vec2::new(q[(i + 1) % n].0, q[(i + 1) % n].1), src: EntityId(i as u32) }).collect();
    Profile { outer: Loop { edges, area }, holes: vec![] }
}

/// The outline drawn in (x, z), from y0 along y for `w`.
fn slab(q: &[(f64, f64)], y0: f64, w: f64) -> Brep {
    extrude(&poly(q), &Frame::new(Vec3::Y * y0, -Vec3::Y, Vec3::X).unwrap(), Vec3::Y, w, T).unwrap()
}

/// The L 60 x 60 x 40, 6 thick, its inside edge rounded r.
fn bracket(r: f64) -> Brep {
    let b = slab(&[(0.0, 0.0), (60.0, 0.0), (60.0, 6.0), (6.0, 6.0), (6.0, 60.0), (0.0, 60.0)], 0.0, 40.0);
    let at = Vec3::new(6.0, 20.0, 6.0);
    let e = b.edges.iter().find(|e| matches!(e.curve, Curve::Line { .. }) && e.curve.point((e.t0 + e.t1) * 0.5).dist(at) < 1e-9).unwrap().id;
    fillet(&b, &[e], r, T).unwrap()
}

fn check(what: &str, b: &Brep, want: f64) {
    validate(b, T).unwrap_or_else(|e| panic!("{what}: {e:?}"));
    let got = volume(b).unwrap();
    assert!(((got - want) / want).abs() <= 1e-12, "{what}: {got} vs {want}");
    for chord in [0.3, 0.1, 0.03] {
        assert_eq!(tessellate(b, chord, T).unwrap().mesh.boundary_loops().unwrap().len(), 0, "{what}: watertight at {chord}");
    }
}

const L: f64 = (60.0 * 6.0 + 54.0 * 6.0) * 40.0;

/// The gusset in the middle, flush with either end, across the whole bracket; three radii; either operand first.
#[test]
fn a_gusset_into_the_rounded_corner() {
    let g = [(6.0, 6.0), (46.0, 6.0), (6.0, 46.0)];
    for r in [1.0, 5.0, 12.0] {
        let bare = (1.0 - PI / 4.0) * r * r;
        for (y0, w) in [(17.0, 6.0), (0.0, 6.0), (34.0, 6.0), (0.0, 40.0)] {
            // The hypotenuse passes over the round: r (2 - sqrt 2) < 40 - ... holds for all three.
            let want = L + bare * (40.0 - w) + 800.0 * w;
            let (b, s) = (bracket(r), slab(&g, y0, w));
            check(&format!("r {r}, from {y0} for {w}"), &union(&b, &s, T).unwrap(), want);
            check("the other way round", &union(&s, &b, T).unwrap(), want);
        }
    }
}

/// A block lower than the round is tall: its top crosses the arc. The corner's own round is what lies above it.
#[test]
fn a_low_block_beside_the_round() {
    let (r, h, w) = (5.0f64, 2.0f64, 6.0);
    let b = union(&bracket(r), &slab(&[(6.0, 6.0), (30.0, 6.0), (30.0, 8.0), (6.0, 8.0)], 17.0, w), T).unwrap();
    // Above h: the area between the wall and the arc (centre r, r from the corner), z from h to r.
    let prim = |z: f64| r * z - 0.5 * ((z - r) * (r * r - (z - r) * (z - r)).sqrt() + r * r * ((z - r) / r).asin());
    check("low block", &b, L + (1.0 - PI / 4.0) * r * r * (40.0 - w) + (24.0 * h + prim(r) - prim(h)) * w);
}

/// What the round and the gusset share, and the gusset less the bracket: the same lines, the other two operations.
#[test]
fn the_other_operations_over_the_same_lines() {
    let (r, w) = (5.0, 6.0);
    let (b, s) = (bracket(r), slab(&[(6.0, 6.0), (46.0, 6.0), (6.0, 46.0)], 17.0, w));
    let shared = (1.0 - PI / 4.0) * r * r * w;
    check("common", &intersection(&b, &s, T).unwrap(), shared);
    check("gusset less bracket", &difference(&s, &b, T).unwrap(), 800.0 * w - shared);
    check("bracket less gusset", &difference(&b, &s, T).unwrap(), L + (1.0 - PI / 4.0) * r * r * (40.0 - w));
}

fn rod(o: Vec3, axis: Vec3, x: Vec3, r: f64, l: f64) -> Brep {
    let c = Profile { outer: Loop { edges: vec![Edge::Arc { arc: geom_core::Arc2 { centre: Vec2::new(0.0, 0.0), radius: r, start: 0.0, sweep: 2.0 * PI }, src: EntityId(0) }], area: PI * r * r }, holes: vec![] };
    extrude(&c, &Frame::new(o, axis, x).unwrap(), axis, l, T).unwrap()
}

/// A rod laid on a plate and a hole that grazes its side touch along a line and share nothing: refused wherever the seam is, on the
/// line too.
#[test]
fn a_round_that_only_grazes_a_flat_is_still_refused() {
    let p = slab(&[(0.0, 0.0), (40.0, 0.0), (40.0, 10.0), (0.0, 10.0)], 0.0, 30.0);
    for x in [-Vec3::Z, Vec3::Z, Vec3::X] {
        let on = rod(Vec3::new(20.0, 5.0, 13.0), Vec3::Y, x, 3.0, 20.0);
        // By the seam's own line when it lies there ("edge tangent to face"), else by the faces.
        assert!(matches!(union(&p, &on, T), Err(Refusal::Contact { .. })), "{:?}", union(&p, &on, T).map(|b| b.solids.len()));
        let graze = rod(Vec3::new(20.0, -1.0, 7.0), Vec3::Y, x, 3.0, 40.0);
        assert!(matches!(difference(&p, &graze, T), Err(Refusal::Contact { .. })), "{:?}", difference(&p, &graze, T).map(|b| b.solids.len()));
    }
}
