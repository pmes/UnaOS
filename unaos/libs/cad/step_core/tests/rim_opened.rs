// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! RIM-OPENED (LEDGER SR1752): a shaft with a flat milled on it, its end rounded or chamfered after, out as STEP and back.

use brep_core::primitives::{box_, cylinder};
use brep_core::{Curve, Tol, Transform, Vec3, area, chamfer, difference, fillet, validate, volume};
use step_core::{Header, write};

/// The reader in a desktop's room.
fn read(text: &str, tol: brep_core::Tol) -> Result<Vec<brep_core::Brep>, step_core::Refusal> {
    step_core::read(text, tol, &step_core::Budget::for_host())
}

const T: Tol = Tol::DEFAULT;

#[test]
fn out_and_back() {
    let shaft = cylinder(10.0, 50.0, T).unwrap();
    let block = box_(40.0, 40.0, 40.0, T).unwrap();
    let low = block.vertices.iter().fold(Vec3::new(1e9, 1e9, 1e9), |m, v| Vec3::new(m.x.min(v.p.x), m.y.min(v.p.y), m.z.min(v.p.z)));
    let flat = difference(&shaft, &block.transformed(&Transform::from_translation(Vec3::new(8.0, -20.0, 30.0) - low)).unwrap(), T).unwrap();
    let rim = flat.edges.iter().find(|e| matches!(&e.curve, Curve::Circle { f, .. } if (f.o.z - 50.0).abs() < 1e-9)).unwrap().id;
    for (what, b) in [("round", fillet(&flat, &[rim], 2.5, T).unwrap()), ("chamfer", chamfer(&flat, &[rim], 1.0, 3.0, T).unwrap())] {
        let hdr = Header { name: "part", timestamp: "2026-12-23T00:00:00", author: "Vug", organization: "UnaOS", originating_system: "step_core tests", description: "" };
        let back = read(&write(core::slice::from_ref(&b), &hdr, T).unwrap(), T).unwrap().remove(0);
        validate(&back, T).unwrap();
        assert_eq!((back.faces.len(), back.edges.len()), (b.faces.len(), b.edges.len()), "{what}");
        for (x, y) in [(volume(&back).unwrap(), volume(&b).unwrap()), (area(&back).unwrap(), area(&b).unwrap())] {
            assert!((x - y).abs() <= 1e-13 * y, "{what}: {x} {y}");
        }
    }
}
