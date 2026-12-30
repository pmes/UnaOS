// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! Shapes of the later modelling arcs written as STEP and read back: valid, the same faces and edges, the volume to 1e-14 of itself.

use brep_core::{Brep, Curve, Frame, Tol, Vec2, Vec3, chamfer, difference, extrude, fillet, revolve, union, validate, volume};
use brep_core::sketch_core::{Edge, EntityId, Loop, Profile};

const T: Tol = Tol::DEFAULT;

fn trip(what: &str, b: &Brep) -> String {
    let h = step_core::Header { name: "m", timestamp: "t", author: "a", organization: "o", originating_system: "s", description: "d" };
    let s = step_core::write(core::slice::from_ref(b), &h, T).unwrap_or_else(|e| panic!("{what}: {e:?}"));
    let r = step_core::read(&s, T, &step_core::Budget::for_host()).unwrap_or_else(|e| panic!("{what}: {e:?}"));
    assert_eq!(r.len(), 1, "{what}");
    validate(&r[0], T).unwrap_or_else(|e| panic!("{what}: {e:?}"));
    assert_eq!((r[0].faces.len(), r[0].edges.len()), (b.faces.len(), b.edges.len()), "{what}");
    let (v, w) = (volume(b).unwrap(), volume(&r[0]).unwrap());
    println!("{what}: {v} {w}");
    assert!(((v - w) / v).abs() <= 1e-14, "{what}: {v} back as {w}");
    s
}

fn poly(q: &[(f64, f64)]) -> Profile {
    let n = q.len();
    let area = (0..n).map(|i| (q[i].0 * q[(i + 1) % n].1 - q[(i + 1) % n].0 * q[i].1) / 2.0).sum();
    let edges = (0..n).map(|i| Edge::Line { from: Vec2::new(q[i].0, q[i].1), to: Vec2::new(q[(i + 1) % n].0, q[(i + 1) % n].1), src: EntityId(i as u32) }).collect();
    Profile { outer: Loop { edges, area }, holes: vec![] }
}

/// The straight edge whose middle is `at`.
fn edge_at(b: &Brep, at: Vec3) -> brep_core::Id {
    b.edges.iter().find(|e| matches!(e.curve, Curve::Line { .. }) && e.curve.point((e.t0 + e.t1) * 0.5).dist(at) < 1e-9).expect("an edge there").id
}

/// CORNER-RIB (SR1666).
#[test]
fn a_gusset_in_a_rounded_corner() {
    let slab = |q: &[(f64, f64)], y0: f64, w: f64| extrude(&poly(q), &Frame::new(Vec3::Y * y0, -Vec3::Y, Vec3::X).unwrap(), Vec3::Y, w, T).unwrap();
    let l = slab(&[(0.0, 0.0), (60.0, 0.0), (60.0, 6.0), (6.0, 6.0), (6.0, 60.0), (0.0, 60.0)], 0.0, 40.0);
    let l = fillet(&l, &[edge_at(&l, Vec3::new(6.0, 20.0, 6.0))], 5.0, T).unwrap();
    for y0 in [0.0, 17.0] {
        trip("gusset", &union(&l, &slab(&[(6.0, 6.0), (46.0, 6.0), (6.0, 46.0)], y0, 6.0), T).unwrap());
    }
}

/// A meridian (radius, height) turned about the upright axis at (x, y).
fn turned(q: &[(f64, f64)], x: f64, y: f64) -> Brep {
    revolve(&poly(q), &Frame::new(Vec3::new(x, y, 0.0), -Vec3::Y, Vec3::X).unwrap(), Vec2::new(0.0, 0.0), Vec2::new(0.0, 1.0), std::f64::consts::TAU, T).unwrap()
}

/// CONE-CYL (SR1665): the cylinder's section of a cone is an intersection curve of the two; two countersinks' meeting is the flat's.
#[test]
fn a_countersink_into_a_hole_and_a_hole_across_a_taper() {
    let plate = extrude(&poly(&[(0.0, 0.0), (40.0, 0.0), (40.0, 30.0), (0.0, 30.0)]), &Frame::new(Vec3::Z * -10.0, Vec3::Z, Vec3::X).unwrap(), Vec3::Z, 10.0, T).unwrap();
    let sunk = |x: f64, big: f64| turned(&[(0.0, -10.0), (2.0, -10.0), (2.0, 2.0 - big), (big, 0.0), (0.0, 0.0)], x, 15.0);
    let hole = turned(&[(0.0, -10.0), (3.0, -10.0), (3.0, 0.0), (0.0, 0.0)], 13.0, 15.0);
    let s = trip("into a hole", &difference(&difference(&plate, &hole, T).unwrap(), &sunk(20.0, 5.0), T).unwrap());
    assert!(s.contains("section of a cylinder and a cone; the spline is within"));
    // The same file with the section's own cylinder written upside down: its angle then runs against the edge's spline.
    let id = |text: &str, i: usize| text.split('#').nth(i).unwrap().split(|c: char| !c.is_ascii_digit()).next().unwrap().to_string();
    let line = |n: &str| s.lines().find(|l| l.starts_with(&format!("#{n}="))).unwrap().to_string();
    let mut over = s.clone();
    for (i, cut) in s.lines().filter(|l| l.contains("INTERSECTION_CURVE")).enumerate() {
        let cyl = line(&id(cut, 3));
        assert!(cyl.contains("CYLINDRICAL_SURFACE"), "{cyl}");
        let at = line(&id(&cyl, 2));
        let z = line(&id(&at, 3));
        let flip = z.replace("1.", "-1.").replace("--", "");
        let (a, b, c) = (900_000 + 3 * i, 900_001 + 3 * i, 900_002 + 3 * i);
        let new = |l: &str, n: usize| format!("#{n}={}\n", l.split_once('=').unwrap().1);
        let add = new(&flip, a) + &new(&at.replace(&format!(",#{},", id(&at, 3)), &format!(",#{a},")), b) + &new(&cyl.replace(&format!("#{},", id(&cyl, 2)), &format!("#{b},")), c);
        over = over.replace(cut, &format!("{add}{}", cut.replace(&format!("(#{},", id(cut, 3)), &format!("(#{c},"))));
    }
    assert_ne!(over, s);
    let r = step_core::read(&over, T, &step_core::Budget::for_host()).unwrap_or_else(|e| panic!("{e:?}"));
    validate(&r[0], T).unwrap();
    assert!((volume(&r[0]).unwrap() - volume(&step_core::read(&s, T, &step_core::Budget::for_host()).unwrap()[0]).unwrap()).abs() <= 1e-9);
    trip("round a hole", &difference(&difference(&plate, &sunk(14.5, 5.0), T).unwrap(), &hole, T).unwrap());
    for (b, d) in [(5.0, 8.0), (3.5, 7.0)] {
        let s = trip("into each other", &difference(&difference(&plate, &sunk(14.0, 5.0), T).unwrap(), &sunk(14.0 + d, b), T).unwrap());
        assert!(s.contains("section of a plane and a cone"));
    }
    let bar = turned(&[(0.0, 0.0), (12.0, 0.0), (10.0, 40.0), (0.0, 40.0)], 0.0, 0.0);
    for lean in [0.0f64, 0.3] {
        let z = Vec3::new(0.0, lean.cos(), lean.sin());
        let f = Frame::new(Vec3::new(1.0, 0.0, 20.0) - z * 30.0, z, Vec3::X).unwrap();
        let c = Profile { outer: Loop { edges: vec![Edge::Arc { arc: brep_core::Arc2 { centre: Vec2::new(0.0, 0.0), radius: 2.5, start: 0.0, sweep: std::f64::consts::TAU }, src: EntityId(0) }], area: std::f64::consts::PI * 6.25 }, holes: vec![] };
        trip("across a taper", &difference(&bar, &extrude(&c, &f, z, 60.0, T).unwrap(), T).unwrap());
    }
}

/// FOOT-ALL-ROUND (SR1667): the corner patches close to a point on the upright edge, a torus's and a cone's.
#[test]
fn a_post_rounded_all_round_its_foot() {
    let block = |x: (f64, f64), y: (f64, f64), z: (f64, f64)| extrude(&poly(&[(x.0, y.0), (x.1, y.0), (x.1, y.1), (x.0, y.1)]), &Frame::new(Vec3::Z * z.0, Vec3::Z, Vec3::X).unwrap(), Vec3::Z, z.1 - z.0, T).unwrap();
    let b = union(&block((0.0, 60.0), (0.0, 40.0), (0.0, 10.0)), &block((20.0, 35.0), (12.0, 22.0), (10.0, 20.0)), T).unwrap();
    let es = [(27.5, 12.0), (35.0, 17.0), (27.5, 22.0), (20.0, 17.0)].map(|p| edge_at(&b, Vec3::new(p.0, p.1, 10.0)));
    trip("rounded", &fillet(&b, &es, 2.0, T).unwrap());
    trip("chamfered", &chamfer(&b, &es, 2.0, 3.0, T).unwrap());
}

/// TAPER-RIM (SR1668): both ends of a spindle rounded, and a leaning boss's foot chamfered.
#[test]
fn a_taper_s_rims() {
    let ring = |b: &Brep, r: f64, z: f64| b.edges.iter().find(|e| matches!(e.curve, Curve::Circle { f, r: q } if (q - r).abs() < 1e-9 && (f.o.z - z).abs() < 1e-9)).unwrap().id;
    let b = turned(&[(0.0, 0.0), (12.0, 0.0), (8.0, 40.0), (0.0, 40.0)], 0.0, 0.0);
    trip("spindle", &fillet(&b, &[ring(&b, 12.0, 0.0), ring(&b, 8.0, 40.0)], 1.5, T).unwrap());
    let b = turned(&[(0.0, 0.0), (30.0, 0.0), (30.0, 5.0), (12.0, 5.0), (9.0, 17.0), (0.0, 17.0)], 0.0, 0.0);
    trip("boss", &chamfer(&b, &[ring(&b, 12.0, 5.0)], 2.0, 1.0, T).unwrap());
}

/// CUT-BAND-FLANGE (SR1655): a flange on a tube whose far end is cut on the slant.
#[test]
fn a_flange_on_a_mitred_leg() {
    let sq = extrude(&poly(&[(-90.0, -90.0), (90.0, -90.0), (90.0, 90.0), (-90.0, 90.0)]), &Frame::new(Vec3::Z * 60.0, Vec3::new(0.6, 0.0, 0.8), Vec3::Y).unwrap(), Vec3::new(0.6, 0.0, 0.8), 120.0, T).unwrap();
    let leg = difference(&turned(&[(14.0, 0.0), (17.0, 0.0), (17.0, 100.0), (14.0, 100.0)], 0.0, 0.0), &sq, T).unwrap();
    for (bore, z) in [(14.0, 0.0), (17.0, 12.0)] {
        trip("flange", &union(&leg, &turned(&[(bore, z), (32.0, z), (32.0, z + 8.0), (bore, z + 8.0)], 0.0, 0.0), T).unwrap());
    }
}

/// CHAIN-MITRE (SR1690): rounds that meet in a corner's halving plane, on an ellipse.
#[test]
fn rounds_that_meet_at_a_corner() {
    let slab = |q: &[(f64, f64)], z0: f64, h: f64| extrude(&poly(q), &Frame::new(Vec3::Z * z0, Vec3::Z, Vec3::X).unwrap(), Vec3::Z, h, T).unwrap();
    let l = [(20.0, 10.0), (40.0, 10.0), (40.0, 18.0), (28.0, 18.0), (28.0, 28.0), (20.0, 28.0)];
    let b = union(&slab(&[(0.0, 0.0), (60.0, 0.0), (60.0, 40.0), (0.0, 40.0)], 0.0, 10.0), &slab(&l, 10.0, 10.0), T).unwrap();
    let side = |z: f64, i: usize| edge_at(&b, Vec3::new((l[i].0 + l[(i + 1) % 6].0) / 2.0, (l[i].1 + l[(i + 1) % 6].1) / 2.0, z));
    for (w, z, n) in [("foot", 10.0, 6), ("top", 20.0, 6), ("two sides", 10.0, 2)] {
        let es: Vec<_> = (6 - n..6).map(|i| side(z, i)).collect();
        let s = trip(w, &fillet(&b, &es, 2.0, T).unwrap());
        assert_eq!(s.contains("ELLIPSE"), n == 6, "{w}");
        trip(w, &chamfer(&b, &es, 2.0, 1.0, T).unwrap());
    }
}

/// RIM-AFTER-CUT (SR1691): a shaft's end rounded after its cross hole.
#[test]
fn a_rim_rounded_after_a_cross_hole() {
    let shaft = turned(&[(0.0, 0.0), (10.0, 0.0), (10.0, 50.0), (0.0, 50.0)], 0.0, 0.0);
    let arc = brep_core::Arc2 { centre: Vec2::new(0.0, 0.0), radius: 3.0, start: 0.0, sweep: std::f64::consts::TAU };
    let hole = extrude(&Profile { outer: Loop { edges: vec![Edge::Arc { arc, src: EntityId(9) }], area: 9.0 * std::f64::consts::PI }, holes: vec![] }, &Frame::new(Vec3::new(-20.0, 0.0, 12.0), Vec3::X, Vec3::Y).unwrap(), Vec3::X, 40.0, T).unwrap();
    let b = difference(&shaft, &hole, T).unwrap();
    let rim = b.edges.iter().find(|e| matches!(&e.curve, Curve::Circle { f, .. } if f.o.z.abs() < 1e-9)).unwrap().id;
    trip("rim", &fillet(&b, &[rim], 2.0, T).unwrap());
    trip("rim", &chamfer(&b, &[rim], 1.0, 2.0, T).unwrap());
}
