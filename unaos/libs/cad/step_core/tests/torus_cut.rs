// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CUT-TORUS (LEDGER SR1722): parts with a cut across a rounded edge out as STEP and back: the edge an INTERSECTION_CURVE beside its torus
//! and its flat or cylinder, a spline with its distance in the name; read back it is the two surfaces' own section again.

use brep_core::primitives::{box_, cylinder};
use brep_core::{Brep, Curve, Quat, Tol, Transform, Vec3, area, difference, fillet, union, validate, volume};
use step_core::{Header, Refusal, read, write};

const T: Tol = Tol::DEFAULT;

fn at(b: &Brep, x: f64, y: f64, z: f64) -> Brep {
    b.transformed(&Transform::from_translation(Vec3::new(x, y, z))).unwrap()
}
fn text(b: &Brep) -> String {
    let hdr = Header { name: "part", timestamp: "2026-12-22T00:00:00", author: "Vug", organization: "UnaOS", originating_system: "step_core tests", description: "" };
    write(core::slice::from_ref(b), &hdr, T).unwrap()
}
fn rounded(b: &Brep, r: f64, z: f64, m: f64) -> Brep {
    let rim = b.edges.iter().find(|e| matches!(&e.curve, Curve::Circle { f, r: q } if (f.o.z - z).abs() < 1e-9 && (q - r).abs() < 1e-9)).unwrap().id;
    fillet(b, &[rim], m, T).unwrap()
}

fn parts() -> Vec<(&'static str, Brep)> {
    let rod = rounded(&cylinder(10.0, 30.0, T).unwrap(), 10.0, 30.0, 3.0);
    let boss = rounded(&union(&at(&box_(60.0, 60.0, 10.0, T).unwrap(), -30.0, -30.0, 0.0), &at(&cylinder(10.0, 25.0, T).unwrap(), 0.0, 0.0, 5.0), T).unwrap(), 10.0, 10.0, 5.0);
    let cut = |b: &Brep, c: &Brep| difference(b, c, T).unwrap();
    let flat = cut(&rod, &at(&box_(20.0, 40.0, 50.0, T).unwrap(), 8.0, -20.0, -10.0));
    let tip = Transform::from_rotation(Quat::from_axis_angle(Vec3::X, -0.6).unwrap()).unwrap();
    vec![
        ("a sloped flat", cut(&rod, &at(&box_(200.0, 200.0, 100.0, T).unwrap(), -100.0, -100.0, 28.0).transformed(&tip).unwrap())),
        ("two flats, turned over", cut(&flat, &at(&box_(40.0, 20.0, 50.0, T).unwrap(), -20.0, 5.0, -10.0)).transformed(&Transform::from_rotation(Quat::from_axis_angle(Vec3::new(1.0, 2.0, -0.5), 2.0).unwrap()).unwrap()).unwrap()),
        ("the same mirrored", flat.mirrored(&brep_core::Plane::from_point_normal(Vec3::ZERO, Vec3::new(0.6, 0.0, 0.8)).unwrap()).unwrap()),
        ("a flat", flat),
        ("a keyway into a shoulder", cut(&boss, &at(&box_(30.0, 5.0, 30.0, T).unwrap(), 6.0, -2.5, 11.0))),
        ("a hole wholly in a foot's round", cut(&boss, &at(&cylinder(1.0, 40.0, T).unwrap(), 0.0, 12.5, -5.0))),
        ("a hole into the boss", cut(&boss, &at(&cylinder(2.0, 40.0, T).unwrap(), -7.8, 7.8, -5.0))),
        ("grooves", cut(&cut(&rod, &at(&cylinder(4.0, 50.0, T).unwrap(), 12.0, 0.0, -5.0)), &at(&cylinder(4.0, 50.0, T).unwrap(), -12.0, 1.0, -5.0))),
    ]
}

/// Old -> new: refused with "a cut across a rounded edge has an edge that cannot be written to STEP yet"; written and read back.
#[test]
fn out_and_back() {
    for (what, b) in parts() {
        let t = text(&b);
        let rings = |b: &Brep| b.edges.iter().filter(|e| matches!(e.curve, Curve::Torus(_))).count();
        assert!(rings(&b) > 0, "{what}");
        assert_eq!(t.matches("INTERSECTION_CURVE('section of a torus; the spline is within ").count(), rings(&b), "{what}");
        let back = read(&t, T).unwrap_or_else(|e| panic!("{what}: {e:?}")).remove(0);
        validate(&back, T).unwrap_or_else(|e| panic!("{what}: {e:?}"));
        assert_eq!((back.vertices.len(), back.edges.len(), back.faces.len(), rings(&back)), (b.vertices.len(), b.edges.len(), b.faces.len(), rings(&b)), "{what}");
        let off = [(volume(&back).unwrap(), volume(&b).unwrap()), (area(&back).unwrap(), area(&b).unwrap())].map(|(x, y)| ((x - y) / y).abs());
        println!("{what}: volume {:.1e}, area {:.1e}", off[0], off[1]);
        assert!(off.iter().all(|x| *x <= 1e-13), "{what}: {off:?}");
        // And meshed, which walks the face again.
        let m = brep_core::tessellate(&back, 0.1, T).unwrap_or_else(|e| panic!("{what}: {e:?}"));
        assert!(m.mesh.boundary_loops().unwrap().is_empty(), "{what}");
    }
}

/// A spline that is not the section of the two surfaces beside it is refused by name.
#[test]
fn a_file_that_lies_is_refused() {
    let (_, b) = parts().remove(3);
    let t = text(&b);
    // The torus beside the first such edge made 0.1 mm thicker.
    let torus = t.lines().position(|l| l.contains("TOROIDAL_SURFACE") && l.ends_with(",3.0);")).unwrap();
    let lies: Vec<String> = t.lines().enumerate().map(|(i, l)| if i == torus { l.replace(",3.0);", ",3.1);") } else { l.into() }).collect();
    match read(&lies.join("\n"), T) {
        Err(Refusal::Unsupported { entity, .. }) => assert!(entity.contains("mm off its torus's section"), "{entity}"),
        x => panic!("{x:?}"),
    }
}

/// HALF-ROUND-FOOT (LEDGER SR1815): a shaft end rounded by exactly half its radius and sawn half away at the height where the rounding begins, out and back.
#[test]
fn sawn_where_half_a_round_begins() {
    let shaft = rounded(&cylinder(12.0, 30.0, T).unwrap(), 12.0, 30.0, 6.0);
    let b = difference(&shaft, &at(&box_(40.0, 40.0, 20.0, T).unwrap(), 0.0, -20.0, 24.0), T).unwrap();
    let back = read(&text(&b), T).unwrap().remove(0);
    validate(&back, T).unwrap();
    assert_eq!((back.vertices.len(), back.edges.len(), back.faces.len()), (b.vertices.len(), b.edges.len(), b.faces.len()));
    for (x, y) in [(volume(&back).unwrap(), volume(&b).unwrap()), (area(&back).unwrap(), area(&b).unwrap())] {
        assert!((x - y).abs() <= 1e-13 * y, "{x} {y}");
    }
}
