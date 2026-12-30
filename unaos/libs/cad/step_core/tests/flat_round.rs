// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! FLAT-INTO-ROUND (LEDGER SR1751): a bar with a thicker disc of its own width on its end, out as STEP and back.

use brep_core::primitives::{box_, cylinder};
use brep_core::{Tol, Transform, Vec3, area, union, validate, volume};
use step_core::{Header, write};

/// The reader in a desktop's room.
fn read(text: &str, tol: brep_core::Tol) -> Result<Vec<brep_core::Brep>, step_core::Refusal> {
    step_core::read(text, tol, &step_core::Budget::for_host())
}

const T: Tol = Tol::DEFAULT;

#[test]
fn out_and_back() {
    let bar = box_(60.0, 20.0, 8.0, T).unwrap();
    // The bar's corner stands at the origin or its middle does: the disc goes to the middle of its x = 0 end either way.
    let (lo, hi) = bar.vertices.iter().fold((Vec3::new(1e9, 1e9, 1e9), Vec3::new(-1e9, -1e9, -1e9)), |m, v| (Vec3::new(m.0.x.min(v.p.x), m.0.y.min(v.p.y), m.0.z.min(v.p.z)), Vec3::new(m.1.x.max(v.p.x), m.1.y.max(v.p.y), m.1.z.max(v.p.z))));
    let disc = cylinder(10.0, 12.0, T).unwrap().transformed(&Transform::from_translation(Vec3::new(lo.x, (lo.y + hi.y) * 0.5, lo.z))).unwrap();
    let b = union(&bar, &disc, T).unwrap();
    let pi = std::f64::consts::PI;
    assert!((volume(&b).unwrap() - (9600.0 + 50.0 * pi * 16.0)).abs() <= 1e-9, "the bar, half the disc, and what stands above the bar");
    let hdr = Header { name: "part", timestamp: "2026-12-23T00:00:00", author: "Vug", organization: "UnaOS", originating_system: "step_core tests", description: "" };
    let back = read(&write(core::slice::from_ref(&b), &hdr, T).unwrap(), T).unwrap().remove(0);
    validate(&back, T).unwrap();
    assert_eq!((back.faces.len(), back.edges.len()), (b.faces.len(), b.edges.len()));
    for (x, y) in [(volume(&back).unwrap(), volume(&b).unwrap()), (area(&back).unwrap(), area(&b).unwrap())] {
        assert!((x - y).abs() <= 1e-14 * y, "{x} {y}");
    }
}
