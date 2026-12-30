// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CUT-TORUS (LEDGER SR1722): parts with a cut across a rounded edge out as STEP and back: the edge an INTERSECTION_CURVE beside its torus
//! and its flat or cylinder, a spline with its distance in the name; read back it is the two surfaces' own section again.

use brep_core::primitives::{box_, cylinder};
use brep_core::{Brep, Curve, Quat, Tol, Transform, Vec3, area, difference, fillet, union, validate, volume};
use step_core::{Header, Refusal, write};

/// The reader in a desktop's room.
fn read(text: &str, tol: brep_core::Tol) -> Result<Vec<brep_core::Brep>, step_core::Refusal> {
    step_core::read(text, tol, &step_core::Budget::for_host())
}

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

/// SLANTED-ROUND (LEDGER SR1813): holes drilled at a slant across a rounded edge, one narrower than the rounding and one wider: each edge an
/// INTERSECTION_CURVE beside its cylinder and its ring, a spline with its distance in the name; read back it is the two surfaces' own section again.
#[test]
fn slanted_across_a_rounded_edge() {
    let up = core::f64::consts::FRAC_PI_4;
    let across = Transform::new(Quat::from_axis_angle(Vec3::X, -up).unwrap(), 1.0, Vec3::new(0.0, -28.0, 0.0)).unwrap();
    for (m, r) in [(3.0, 1.5), (1.0, 2.5)] {
        let shaft = rounded(&cylinder(12.0, 40.0, T).unwrap(), 12.0, 40.0, m);
        let b = difference(&shaft, &cylinder(r, 80.0, T).unwrap().transformed(&across).unwrap(), T).unwrap();
        let n = |b: &Brep| b.edges.iter().filter(|e| matches!(e.curve, Curve::Lean(_))).count();
        assert!(n(&b) > 0, "round {m}, hole {r}");
        let t = text(&b);
        let said: Vec<f64> = t.match_indices("section of a torus; the spline is within ").map(|(i, w)| t[i + w.len()..].split(' ').next().unwrap().parse().unwrap()).collect();
        assert_eq!(said.len(), n(&b));
        assert!(said.iter().all(|x| *x <= 1e-7), "{said:?}");
        println!("round {m}, hole {r}: splines within {said:?} mm");
        let back = read(&t, T).unwrap_or_else(|e| panic!("round {m}, hole {r}: {e:?}")).remove(0);
        validate(&back, T).unwrap();
        assert_eq!((back.vertices.len(), back.edges.len(), back.faces.len(), n(&back)), (b.vertices.len(), b.edges.len(), b.faces.len(), n(&b)));
        for (x, y) in [(volume(&back).unwrap(), volume(&b).unwrap()), (area(&back).unwrap(), area(&b).unwrap())] {
            assert!((x - y).abs() <= 1e-13 * y, "round {m}, hole {r}: {x} {y}");
        }
        assert!(brep_core::tessellate(&back, 0.1, T).unwrap().mesh.boundary_loops().unwrap().is_empty());
        // The two surfaces are the mark: the edge names a cylinder, a torus and a cubic spline, and a spline that is not on their section is refused.
        let edge = t.lines().find(|l| l.contains("INTERSECTION_CURVE('section of a torus; the spline is within ")).unwrap();
        let ids: Vec<&str> = edge.split('#').skip(2).map(|x| x.split(|c: char| !c.is_ascii_digit()).next().unwrap()).collect();
        let named = |id: &str| t.lines().find(|l| l.starts_with(&format!("#{id}="))).unwrap();
        assert!(named(ids[0]).contains("B_SPLINE_CURVE") && named(ids[1]).contains("CYLINDRICAL_SURFACE") && named(ids[2]).contains("TOROIDAL_SURFACE"), "{edge}");
        let torus = named(ids[2]);
        let lie = torus.replace(&format!(",{m:?});"), &format!(",{:?});", m + 0.1));
        assert_ne!(lie, torus);
        assert!(read(&t.replace(torus, &lie), T).is_err(), "a ring a tenth of a millimetre thicker than the spline says");
    }
}
