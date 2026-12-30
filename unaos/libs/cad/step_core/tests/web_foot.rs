// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! WEB-FOOT (LEDGER SR1989): a web's two feet and its end rounded against a drafted boss, a drafted block and an oblong rounded all round their tops (DRAFT-RIM, SR1988), out as STEP and back.

use brep_core::{Arc2, Brep, Curve, Frame, Id, Tol, Transform, Vec2, Vec3, area, extrude_tapered, fillet, union, validate, volume};
use brep_core::primitives::box_;
use brep_core::sketch_core::{Edge, EntityId, Loop, Profile};
use std::f64::consts::{PI, TAU};
use step_core::{Budget, Header, read, write};

const T: Tol = Tol::DEFAULT;

fn drafted(edges: Vec<Edge>, area: f64, h: f64, lean: f64) -> Brep {
    extrude_tapered(&Profile { outer: Loop { edges, area }, holes: vec![] }, &Frame::new(Vec3::ZERO, Vec3::Z, Vec3::X).unwrap(), Vec3::Z, h, lean, T).unwrap()
}
fn block(x: (f64, f64), y: (f64, f64), h: f64, lean: f64) -> Brep {
    let q = [(x.0, y.0), (x.1, y.0), (x.1, y.1), (x.0, y.1)].map(|(a, b)| Vec2::new(a, b));
    drafted((0..4).map(|i| Edge::Line { from: q[i], to: q[(i + 1) % 4], src: EntityId(i as u32) }).collect(), (x.1 - x.0) * (y.1 - y.0), h, lean)
}
fn at(b: &Brep, on: impl Fn(Vec3) -> bool) -> Vec<Id> {
    b.edges.iter().filter(|e| on(e.curve.point((e.t0 + e.t1) * 0.5))).map(|e| e.id).collect()
}

#[test]
fn out_and_back() {
    let lean = 2f64.to_radians();
    let plate = box_(140.0, 80.0, 12.0, T).unwrap().transformed(&Transform::from_translation(Vec3::new(-50.0, -40.0, -12.0))).unwrap();
    let boss = drafted(vec![Edge::Arc { arc: Arc2 { centre: Vec2::new(0.0, 0.0), radius: 20.0, start: 0.4, sweep: TAU }, src: EntityId(0) }], 400.0 * PI, 33.0, lean);
    let lever = union(&union(&plate, &boss, T).unwrap(), &block((0.0, 45.0), (-4.0, 4.0), 20.0, lean), T).unwrap();
    let feet = at(&lever, |p| p.z.abs() < 1e-9 && ((p.y.abs() - 4.0).abs() < 1e-9 && p.x > 15.0 || p.y.abs() < 4.0 && (p.x - 45.0).abs() < 1e-9));
    assert_eq!(feet.len(), 3);
    let b = block((0.0, 15.0), (0.0, 10.0), 10.0, 0.05);
    let top = at(&b, |p| (p.z - 10.0).abs() < 1e-9);
    // DRAFT-RIM (SR1988): an oblong, its round ends cones.
    let arc = |x: f64, a: f64, k: u32| Edge::Arc { arc: Arc2 { centre: Vec2::new(x, 0.0), radius: 8.0, start: a, sweep: PI }, src: EntityId(k) };
    let o = drafted(vec![arc(16.0, -PI / 2.0, 0), Edge::Line { from: Vec2::new(16.0, 8.0), to: Vec2::new(-16.0, 8.0), src: EntityId(1) }, arc(-16.0, PI / 2.0, 2), Edge::Line { from: Vec2::new(-16.0, -8.0), to: Vec2::new(16.0, -8.0), src: EntityId(3) }], 512.0 + 64.0 * PI, 10.0, lean);
    let ring = at(&o, |p| (p.z - 10.0).abs() < 1e-9);
    assert_eq!(ring.len(), 4);
    let o = fillet(&o, &ring, 2.0, T).unwrap();
    assert!(!o.edges.iter().any(|e| matches!(e.curve, Curve::Ellipse { .. })));
    for (what, g) in [("the oblong", o), ("the lever", fillet(&lever, &feet, 1.5, T).unwrap()), ("the block", fillet(&b, &top, 1.0, T).unwrap())] {
        assert!(what == "the oblong" || g.edges.iter().any(|e| matches!(e.curve, Curve::Ellipse { .. })), "{what}: a mitre");
        let hdr = Header { name: "part", timestamp: "2026-12-29T00:00:00", author: "Vug", organization: "UnaOS", originating_system: "step_core tests", description: "" };
        let back = read(&write(core::slice::from_ref(&g), &hdr, T).unwrap(), T, &Budget::for_host()).unwrap().remove(0);
        validate(&back, T).unwrap();
        assert_eq!((back.edges.len(), back.faces.len()), (g.edges.len(), g.faces.len()), "{what}");
        for (x, y) in [(volume(&back).unwrap(), volume(&g).unwrap()), (area(&back).unwrap(), area(&g).unwrap())] {
            assert!((x / y - 1.0).abs() < 1e-12, "{what}: {x} {y}");
        }
    }
}
