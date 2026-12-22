// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! Shapes of the later modelling arcs written as STEP and read back: valid, the same faces and edges, the volume to 1e-14 of itself.

use brep_core::{Brep, Curve, Frame, Tol, Vec2, Vec3, extrude, fillet, union, validate, volume};
use brep_core::sketch_core::{Edge, EntityId, Loop, Profile};

const T: Tol = Tol::DEFAULT;

fn trip(what: &str, b: &Brep) -> String {
    let h = step_core::Header { name: "m", timestamp: "t", author: "a", organization: "o", originating_system: "s", description: "d" };
    let s = step_core::write(core::slice::from_ref(b), &h, T).unwrap_or_else(|e| panic!("{what}: {e:?}"));
    let r = step_core::read(&s, T).unwrap_or_else(|e| panic!("{what}: {e:?}"));
    assert_eq!(r.len(), 1, "{what}");
    validate(&r[0], T).unwrap_or_else(|e| panic!("{what}: {e:?}"));
    assert_eq!((r[0].faces.len(), r[0].edges.len()), (b.faces.len(), b.edges.len()), "{what}");
    let (v, w) = (volume(b).unwrap(), volume(&r[0]).unwrap());
    println!("{what}: {v} {w}");
    assert!(((v - w) / v).abs() <= 1e-14, "{what}: {v} back as {w}");
    s
}

fn poly(q: &[(f64, f64)]) -> Profile {
    let n = q.len();
    let area = (0..n).map(|i| (q[i].0 * q[(i + 1) % n].1 - q[(i + 1) % n].0 * q[i].1) / 2.0).sum();
    let edges = (0..n).map(|i| Edge::Line { from: Vec2::new(q[i].0, q[i].1), to: Vec2::new(q[(i + 1) % n].0, q[(i + 1) % n].1), src: EntityId(i as u32) }).collect();
    Profile { outer: Loop { edges, area }, holes: vec![] }
}

/// The straight edge whose middle is `at`.
fn edge_at(b: &Brep, at: Vec3) -> brep_core::Id {
    b.edges.iter().find(|e| matches!(e.curve, Curve::Line { .. }) && e.curve.point((e.t0 + e.t1) * 0.5).dist(at) < 1e-9).expect("an edge there").id
}

/// CORNER-RIB (SR1666).
#[test]
fn a_gusset_in_a_rounded_corner() {
    let slab = |q: &[(f64, f64)], y0: f64, w: f64| extrude(&poly(q), &Frame::new(Vec3::Y * y0, -Vec3::Y, Vec3::X).unwrap(), Vec3::Y, w, T).unwrap();
    let l = slab(&[(0.0, 0.0), (60.0, 0.0), (60.0, 6.0), (6.0, 6.0), (6.0, 60.0), (0.0, 60.0)], 0.0, 40.0);
    let l = fillet(&l, &[edge_at(&l, Vec3::new(6.0, 20.0, 6.0))], 5.0, T).unwrap();
    for y0 in [0.0, 17.0] {
        trip("gusset", &union(&l, &slab(&[(6.0, 6.0), (46.0, 6.0), (6.0, 46.0)], y0, 6.0), T).unwrap());
    }
}
