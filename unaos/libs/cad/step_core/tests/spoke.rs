// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! SPOKE (LEDGER SR1755): a cross hole through a shaft's rounded end, out as STEP and back.

use brep_core::primitives::cylinder;
use brep_core::{Brep, Curve, Quat, Tol, Transform, Vec3, area, difference, fillet, validate, volume};
use step_core::{Header, write};

/// The reader in a desktop's room.
fn read(text: &str, tol: brep_core::Tol) -> Result<Vec<brep_core::Brep>, step_core::Refusal> {
    step_core::read(text, tol, &step_core::Budget::for_host())
}

const T: Tol = Tol::DEFAULT;

fn hdr() -> Header<'static> {
    Header { name: "part", timestamp: "2026-12-23T00:00:00", author: "Vug", organization: "UnaOS", originating_system: "step_core tests", description: "" }
}
fn shaft() -> Brep {
    let b = cylinder(10.0, 30.0, T).unwrap();
    let e = b.edges.iter().find(|e| matches!(e.curve, Curve::Circle { .. }) && e.curve.point(e.t0).z > 29.0).unwrap().id;
    let b = fillet(&b, &[e], 6.0, T).unwrap();
    let pin = cylinder(1.5, 40.0, T).unwrap().transformed(&Transform::from_rotation(Quat::from_axis_angle(Vec3::X, -std::f64::consts::FRAC_PI_2).unwrap()).unwrap()).unwrap();
    difference(&b, &pin.transformed(&Transform::from_translation(Vec3::new(1.0, -20.0, 27.0))).unwrap(), T).unwrap()
}

#[test]
fn out_and_back() {
    let b = shaft();
    let text = write(core::slice::from_ref(&b), &hdr(), T).unwrap();
    let back = read(&text, T).unwrap().remove(0);
    validate(&back, T).unwrap();
    let spokes = |b: &Brep| b.edges.iter().filter(|e| matches!(e.curve, Curve::Spoke(_))).count();
    assert_eq!((back.faces.len(), back.edges.len(), spokes(&back)), (b.faces.len(), b.edges.len(), spokes(&b)));
    assert!(spokes(&b) >= 2);
    for (x, y) in [(volume(&back).unwrap(), volume(&b).unwrap()), (area(&back).unwrap(), area(&b).unwrap())] {
        assert!((x - y).abs() <= 1e-12 * y, "{x} {y}");
    }
}
