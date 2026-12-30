// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! ROOT-ON-ROUND (LEDGER SR1938): a web's roots on an eye and the lips of a slot, rounded, out as STEP and back: planes and cylinders, nothing new to write.

use brep_core::primitives::{box_, cylinder};
use brep_core::{Brep, Curve, Tol, Transform, Vec3, area, difference, fillet, union, validate, volume};
use step_core::{Header, write};

/// The reader in a desktop's room.
fn read(text: &str, tol: brep_core::Tol) -> Result<Vec<brep_core::Brep>, step_core::Refusal> {
    step_core::read(text, tol, &step_core::Budget::for_host())
}

const T: Tol = Tol::DEFAULT;

#[test]
fn out_and_back() {
    let at = |b: Brep, x: f64, y: f64, z: f64| b.transformed(&Transform::from_translation(Vec3::new(x, y, z))).unwrap();
    let eye = at(cylinder(22.0, 20.0, T).unwrap(), 0.0, 0.0, -10.0);
    let rod = union(&eye, &at(box_(100.0, 24.0, 12.0, T).unwrap(), 0.0, -12.0, -6.0), T).unwrap();
    let slot = difference(&eye, &at(box_(20.0, 8.0, 30.0, T).unwrap(), 12.0, -4.0, -15.0), T).unwrap();
    for (what, b, h, r) in [("roots", rod, 12.0, 6.0), ("lips", slot, 4.0, 0.5)] {
        let es: Vec<_> = b.edges.iter().filter(|e| {
            let p = e.curve.point((e.t0 + e.t1) * 0.5);
            matches!(e.curve, Curve::Line { dir, .. } if dir.z.abs() > 0.5) && (p.x.hypot(p.y) - 22.0).abs() < 1e-9 && (p.y.abs() - h).abs() < 1e-9
        }).map(|e| e.id).collect();
        assert_eq!(es.len(), 2, "{what}");
        let g = fillet(&b, &es, r, T).unwrap();
        let hdr = Header { name: "part", timestamp: "2026-12-24T00:00:00", author: "Vug", organization: "UnaOS", originating_system: "step_core tests", description: "" };
        let back = read(&write(core::slice::from_ref(&g), &hdr, T).unwrap(), T).unwrap().remove(0);
        validate(&back, T).unwrap();
        assert_eq!((back.edges.len(), back.faces.len()), (g.edges.len(), g.faces.len()), "{what}");
        for (x, y) in [(volume(&back).unwrap(), volume(&g).unwrap()), (area(&back).unwrap(), area(&g).unwrap())] {
            assert!((x / y - 1.0).abs() < 1e-12, "{what}: {x} {y}");
        }
    }
}
