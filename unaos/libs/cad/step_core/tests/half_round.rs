// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! HALF-ROUND-KEY (LEDGER SR1935): a shaft with the seat of a half-round key out as STEP and back: the two edges on the disc's round are an
//! INTERSECTION_CURVE of the two rounds, and read as the same stretch of it.

use brep_core::primitives::cylinder;
use brep_core::{Brep, Curve, Plane, Quat, Tol, Transform, Vec3, area, difference, intersection, tessellate, validate, volume};
use step_core::{Header, write};

/// The reader in a desktop's room.
fn read(text: &str, tol: brep_core::Tol) -> Result<Vec<brep_core::Brep>, step_core::Refusal> {
    step_core::read(text, tol, &step_core::Budget::for_host())
}

const T: Tol = Tol::DEFAULT;

fn placed(b: &Brep, axis: Vec3, a: f64, o: Vec3) -> Brep {
    let b = b.transformed(&Transform::from_rotation(Quat::from_axis_angle(axis, a).unwrap()).unwrap()).unwrap();
    b.transformed(&Transform::from_translation(o)).unwrap()
}
fn text(b: &Brep) -> String {
    let hdr = Header { name: "part", timestamp: "2026-12-24T00:00:00", author: "Vug", organization: "UnaOS", originating_system: "step_core tests", description: "" };
    write(core::slice::from_ref(b), &hdr, T).unwrap()
}

#[test]
fn out_and_back() {
    for (what, r, big, h, half) in [("as drawn", 10.0, 9.5, 14.0, 2.5), ("a big round", 10.0, 40.0, 45.0, 3.0), ("nearly out to the side", 10.0, 9.5, 14.0, 8.9)] {
        let shaft = placed(&cylinder(r, 80.0, T).unwrap(), Vec3::Z, 0.7, Vec3::new(0.0, 0.0, -40.0));
        let disc = placed(&cylinder(big, 2.0 * half, T).unwrap(), Vec3::Y, core::f64::consts::FRAC_PI_2, Vec3::new(-half, h, 0.0));
        let cut = difference(&shaft, &disc, T).unwrap();
        for (kind, b) in [
            ("cut", cut.clone()),
            ("the piece", intersection(&shaft, &disc, T).unwrap()),
            ("turned", placed(&cut, Vec3::new(1.0, 2.0, -0.5), 2.0, Vec3::new(3.0, 1.0, 2.0))),
            ("mirrored", cut.mirrored(&Plane::from_point_normal(Vec3::ZERO, Vec3::new(0.6, 0.0, 0.8)).unwrap()).unwrap()),
        ] {
            let what = format!("{what}, {kind}");
            let t = text(&b);
            assert!(t.contains("section of two cylinders"), "{what}");
            let back = read(&t, T).unwrap_or_else(|e| panic!("{what}: {e:?}")).remove(0);
            validate(&back, T).unwrap_or_else(|e| panic!("{what}: {e:?}"));
            let open = |b: &Brep| b.edges.iter().filter(|e| matches!(&e.curve, Curve::CylCyl(c) if c.open().is_some())).count();
            assert!(open(&b) >= 2);
            assert_eq!((back.edges.len(), back.faces.len(), open(&back)), (b.edges.len(), b.faces.len(), open(&b)), "{what}");
            let off = [(volume(&back).unwrap(), volume(&b).unwrap()), (area(&back).unwrap(), area(&b).unwrap())].map(|(x, y)| ((x - y) / y).abs());
            println!("{what}: volume {:.1e}, area {:.1e}", off[0], off[1]);
            assert!(off.iter().all(|x| *x <= 1e-12), "{what}: {off:?}");
            assert!(tessellate(&back, 0.1, T).unwrap().mesh.boundary_loops().unwrap().is_empty(), "{what}");
        }
    }
}
