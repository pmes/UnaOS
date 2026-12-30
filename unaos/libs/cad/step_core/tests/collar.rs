// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! COLLAR-OVER-CUT (LEDGER SR1726): a pipe with a side hole and a collar over it, or half over it, out as STEP and back.

use brep_core::primitives::{box_, cylinder};
use brep_core::{Brep, Quat, Tol, Transform, Vec3, area, difference, union, validate, volume};
use step_core::{Header, write};

/// The reader in a desktop's room.
fn read(text: &str, tol: brep_core::Tol) -> Result<Vec<brep_core::Brep>, step_core::Refusal> {
    step_core::read(text, tol, &step_core::Budget::for_host())
}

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

/// SLANTED-MOUTH-RIM (LEDGER SR1727): the same over a hole that leans 10, 30 and 60 degrees, a rim of the collar across its mouth.
#[test]
fn across_a_slanted_mouth() {
    let less = |a: &Brep, b: &Brep| difference(a, b, T).unwrap();
    for lean in [10.0f64, 30.0, 60.0] {
        let up = lean.to_radians();
        let out = Transform::new(Quat::from_axis_angle(Vec3::X, up - core::f64::consts::FRAC_PI_2).unwrap(), 1.0, Vec3::new(0.0, 0.0, 20.0)).unwrap();
        let pipe = less(&less(&rod(17.0, 0.0, 80.0), &rod(14.0, -1.0, 81.0)), &cylinder(3.0, 70.0, T).unwrap().transformed(&out).unwrap());
        // The mouth's middle is 17 tan(lean) up from where the drill starts.
        let z1 = 20.0 + 17.0 * up.tan() + 0.7;
        let b = union(&pipe, &less(&rod(32.0, z1 - 10.0, z1), &rod(17.0, z1 - 11.0, z1 + 1.0)), T).unwrap();
        let hdr = Header { name: "part", timestamp: "2026-12-23T00:00:00", author: "Vug", organization: "UnaOS", originating_system: "step_core tests", description: "" };
        let back = read(&write(core::slice::from_ref(&b), &hdr, T).unwrap(), T).unwrap().remove(0);
        validate(&back, T).unwrap();
        assert_eq!((back.faces.len(), back.edges.len()), (b.faces.len(), b.edges.len()));
        for (x, y) in [(volume(&back).unwrap(), volume(&b).unwrap()), (area(&back).unwrap(), area(&b).unwrap())] {
            assert!((x - y).abs() <= 1e-13 * y, "lean {lean}: {x} {y}");
        }
    }
}

/// SLANTED-EDGE (LEDGER SR1811): an oil hole drilled at 45 degrees across a shaft's end edge.
#[test]
fn a_slanted_hole_across_an_end_edge() {
    let across = Transform::new(Quat::from_axis_angle(Vec3::X, -core::f64::consts::FRAC_PI_4).unwrap(), 1.0, Vec3::new(0.0, -28.0, 0.0)).unwrap();
    let b = difference(&rod(12.0, 0.0, 40.0), &cylinder(1.5, 80.0, T).unwrap().transformed(&across).unwrap(), T).unwrap();
    assert!(b.edges.iter().any(|e| matches!(e.curve, brep_core::Curve::CylCyl(_))) && b.edges.iter().any(|e| matches!(e.curve, brep_core::Curve::Ellipse { .. })), "it leaves the round and the end");
    let hdr = Header { name: "part", timestamp: "2026-12-23T00:00:00", author: "Vug", organization: "UnaOS", originating_system: "step_core tests", description: "" };
    let back = read(&write(core::slice::from_ref(&b), &hdr, T).unwrap(), T).unwrap().remove(0);
    validate(&back, T).unwrap();
    assert_eq!((back.faces.len(), back.edges.len()), (b.faces.len(), b.edges.len()));
    for (x, y) in [(volume(&back).unwrap(), volume(&b).unwrap()), (area(&back).unwrap(), area(&b).unwrap())] {
        assert!((x - y).abs() <= 1e-13 * y, "{x} {y}");
    }
}

/// WIDE-BOSS (LEDGER SR1757): a boss exactly as wide as its bar, part way along: the bar's top is two faces that share two points.
#[test]
fn a_boss_as_wide_as_its_bar() {
    let bar = box_(60.0, 20.0, 8.0, T).unwrap().transformed(&Transform::from_translation(Vec3::new(-30.0, -10.0, 0.0))).unwrap();
    let b = union(&bar, &rod(10.0, 8.0, 12.0), T).unwrap();
    let hdr = Header { name: "part", timestamp: "2026-12-23T00:00:00", author: "Vug", organization: "UnaOS", originating_system: "step_core tests", description: "" };
    let back = read(&write(core::slice::from_ref(&b), &hdr, T).unwrap(), T).unwrap().remove(0);
    validate(&back, T).unwrap();
    assert_eq!((back.faces.len(), back.edges.len(), back.vertices.len()), (b.faces.len(), b.edges.len(), b.vertices.len()));
    assert_eq!(back.faces.len(), 9);
    for (x, y) in [(volume(&back).unwrap(), volume(&b).unwrap()), (area(&back).unwrap(), area(&b).unwrap())] {
        assert!((x - y).abs() <= 1e-13 * y, "{x} {y}");
    }
}

/// EQUAL-ROUNDS (LEDGER SR1816): a pipe tee as wide in its branch as in its run, and two bores of one width through a block, one of them stopping past the
/// other's middle, so that a face's edge comes to one point twice.
#[test]
fn a_tee_and_two_bores_of_one_width() {
    let lie = Transform::new(Quat::from_axis_angle(Vec3::Y, core::f64::consts::FRAC_PI_2).unwrap(), 1.0, Vec3::ZERO).unwrap();
    let along = |r: f64, a: f64, b: f64| rod(r, a, b).transformed(&lie).unwrap();
    let less = |a: &Brep, b: &Brep| difference(a, b, T).unwrap();
    let tee = less(&less(&union(&along(17.0, -60.0, 60.0), &rod(17.0, 0.0, 60.0), T).unwrap(), &along(14.0, -61.0, 61.0)), &rod(14.0, 0.0, 61.0));
    let block = box_(40.0, 40.0, 40.0, T).unwrap().transformed(&Transform::from_translation(Vec3::new(-20.0, -20.0, -20.0))).unwrap();
    let past = less(&less(&block, &along(5.0, -21.0, 21.0)), &rod(5.0, -2.0, 21.0));
    for (what, b) in [("the tee", tee), ("the block", past)] {
        let hdr = Header { name: "part", timestamp: "2026-12-24T00:00:00", author: "Vug", organization: "UnaOS", originating_system: "step_core tests", description: "" };
        let back = read(&write(core::slice::from_ref(&b), &hdr, T).unwrap(), T).unwrap().remove(0);
        validate(&back, T).unwrap();
        assert_eq!((back.faces.len(), back.loops.len(), back.edges.len(), back.vertices.len()), (b.faces.len(), b.loops.len(), b.edges.len(), b.vertices.len()), "{what}");
        for (x, y) in [(volume(&back).unwrap(), volume(&b).unwrap()), (area(&back).unwrap(), area(&b).unwrap())] {
            assert!((x - y).abs() <= 1e-13 * y, "{what}: {x} {y}");
        }
    }
}
