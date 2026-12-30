// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CUT-WHOLE-TUBE (LEDGER SR1756): a ring with a spoke, one drilled over its outer edge, one sawn in two, out as STEP and back.

use brep_core::primitives::{box_, cylinder, torus};
use brep_core::{Brep, Quat, Tol, Transform, Vec3, area, difference, union, validate, volume};
use step_core::{Header, write};

/// The reader in a desktop's room.
fn read(text: &str, tol: brep_core::Tol) -> Result<Vec<brep_core::Brep>, step_core::Refusal> {
    step_core::read(text, tol, &step_core::Budget::for_host())
}

const T: Tol = Tol::DEFAULT;

fn moved(b: &Brep, d: Vec3) -> Brep {
    b.transformed(&Transform::from_translation(d)).unwrap()
}

#[test]
fn out_and_back() {
    let ring = torus(20.0, 4.0, T).unwrap();
    let bar = moved(&cylinder(2.0, 20.0, T).unwrap().transformed(&Transform::from_rotation(Quat::from_axis_angle(Vec3::Y, 0.5 * std::f64::consts::PI).unwrap()).unwrap()).unwrap(), Vec3::X * 0.5);
    let block = box_(60.0, 80.0, 40.0, T).unwrap();
    let low = block.vertices.iter().fold(Vec3::new(1e9, 1e9, 1e9), |m, v| Vec3::new(m.x.min(v.p.x), m.y.min(v.p.y), m.z.min(v.p.z)));
    let cases = [
        ("a spoke", union(&ring, &bar, T)),
        ("a hole over its edge", difference(&ring, &moved(&cylinder(2.0, 30.0, T).unwrap(), Vec3::new(0.0, 23.0, -15.0)), T)),
        ("sawn", difference(&ring, &moved(&block, Vec3::new(5.0, -40.0, -20.0) - low), T)),
    ];
    for (what, b) in cases {
        let b = b.unwrap_or_else(|e| panic!("{what}: {}", e.words()));
        let hdr = Header { name: "part", timestamp: "2026-12-23T00:00:00", author: "Vug", organization: "UnaOS", originating_system: "step_core tests", description: "" };
        let back = read(&write(core::slice::from_ref(&b), &hdr, T).unwrap(), T).unwrap_or_else(|e| panic!("{what}: {e:?}")).remove(0);
        validate(&back, T).unwrap();
        assert_eq!((back.faces.len(), back.edges.len()), (b.faces.len(), b.edges.len()), "{what}");
        for (x, y) in [(volume(&back).unwrap(), volume(&b).unwrap()), (area(&back).unwrap(), area(&b).unwrap())] {
            assert!((x - y).abs() <= 1e-12 * y, "{what}: {x} {y}");
        }
    }
}
