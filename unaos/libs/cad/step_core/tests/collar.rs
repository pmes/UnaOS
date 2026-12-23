// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! COLLAR-OVER-CUT (LEDGER SR1726): a pipe with a side hole and a collar over it, or half over it, out as STEP and back.

use brep_core::primitives::cylinder;
use brep_core::{Brep, Quat, Tol, Transform, Vec3, area, difference, union, validate, volume};
use step_core::{Header, read, write};

const T: Tol = Tol::DEFAULT;

fn rod(r: f64, z0: f64, z1: f64) -> Brep {
    cylinder(r, z1 - z0, T).unwrap().transformed(&Transform::from_translation(Vec3::new(0.0, 0.0, z0))).unwrap()
}

#[test]
fn out_and_back() {
    let less = |a: &Brep, b: &Brep| difference(a, b, T).unwrap();
    let across = Transform::new(Quat::from_axis_angle(Vec3::X, -core::f64::consts::FRAC_PI_2).unwrap(), 1.0, Vec3::new(0.0, 0.0, 22.0)).unwrap();
    let pipe = less(&less(&rod(17.0, 0.0, 60.0), &rod(14.0, -1.0, 61.0)), &cylinder(3.0, 40.0, T).unwrap().transformed(&across).unwrap());
    for (z0, z1) in [(15.0, 29.0), (15.0, 22.0)] {
        let b = union(&pipe, &less(&rod(32.0, z0, z1), &rod(17.0, z0 - 1.0, z1 + 1.0)), T).unwrap();
        let hdr = Header { name: "part", timestamp: "2026-12-22T00:00:00", author: "Vug", organization: "UnaOS", originating_system: "step_core tests", description: "" };
        let back = read(&write(core::slice::from_ref(&b), &hdr, T).unwrap(), T).unwrap().remove(0);
        validate(&back, T).unwrap();
        assert_eq!((back.faces.len(), back.edges.len()), (b.faces.len(), b.edges.len()));
        for (x, y) in [(volume(&back).unwrap(), volume(&b).unwrap()), (area(&back).unwrap(), area(&b).unwrap())] {
            assert!((x - y).abs() <= 1e-14 * y, "{z0} to {z1}: {x} {y}");
        }
    }
}
