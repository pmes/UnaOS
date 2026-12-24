// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! WIDE-BOSS (LEDGER SR1757): a boss exactly as wide as the bar it stands on, part way along the bar: from the bar's top, from under it, right
//! through and out below; the seam at any turn; either body first. Hand sums.

use brep_core::{Arc2, Brep, Frame, Refusal, SurfaceKind, Tol, Vec2, Vec3, Transform, difference, extrude, intersection, tessellate, union, validate, volume};
use sketch_core::{Edge, EntityId, Loop, Profile};
use std::f64::consts::{PI, TAU};

const T: Tol = Tol::DEFAULT;

fn disc(x: f64, r: f64, z0: f64, z1: f64, seam: f64) -> Brep {
    let p = Profile { outer: Loop { edges: vec![Edge::Arc { arc: Arc2 { centre: Vec2::ZERO, radius: r, start: 0.0, sweep: TAU }, src: EntityId(9) }], area: PI * r * r }, holes: vec![] };
    extrude(&p, &Frame::new(Vec3::new(x, 0.0, z0), Vec3::Z, Vec3::new(seam.cos(), seam.sin(), 0.0)).unwrap(), Vec3::Z, z1 - z0, T).unwrap()
}

fn bar(w: f64) -> Brep {
    let q = [(0.0, -w), (60.0, -w), (60.0, w), (0.0, w)].map(|(x, y)| Vec2::new(x, y));
    let edges = (0..4).map(|i| Edge::Line { from: q[i], to: q[(i + 1) % 4], src: EntityId(i as u32) }).collect();
    extrude(&Profile { outer: Loop { edges, area: 120.0 * w }, holes: vec![] }, &Frame::new(Vec3::ZERO, Vec3::Z, Vec3::X).unwrap(), Vec3::Z, 8.0, T).unwrap()
}

fn check(what: &str, b: &Brep, want: f64) {
    validate(b, T).unwrap_or_else(|e| panic!("{what}: {e:?}"));
    let got = volume(b).unwrap();
    assert!(((got - want) / want).abs() <= 1e-12, "{what}: {got} vs {want}");
    assert_eq!(b.solids.len(), 1, "{what}");
    for chord in [0.3, 0.1, 0.03] {
        let m = tessellate(b, chord, T).unwrap_or_else(|e| panic!("{what}: {e:?}")).mesh;
        assert_eq!(m.boundary_loops().unwrap_or_else(|e| panic!("{what} at {chord}: {e:?}")).len(), 0, "{what}: watertight at {chord}");
        assert!((m.volume(T).unwrap() - want).abs() <= brep_core::area(b).unwrap() * chord, "{what}: the mesh is the body at {chord}");
    }
}

#[test]
fn a_boss_as_wide_as_its_bar() {
    let bare = 60.0 * 20.0 * 8.0;
    let mut n = 0;
    for x in [30.0, 14.0] {
        for seam in [0.0, 0.4, PI / 2.0, PI, 4.0] {
            // (from, to, faces): on the top; from the bar's middle; from its bottom; out below as well.
            for (z0, z1, faces) in [(8.0, 12.0, 9), (3.0, 12.0, 9), (0.0, 12.0, 9), (-5.0, 12.0, 12)] {
                let above = PI * 100.0 * ((z1 - 8.0) + (0.0f64 - z0).max(0.0));
                for (b, first) in [(union(&bar(10.0), &disc(x, 10.0, z0, z1, seam), T), "bar"), (union(&disc(x, 10.0, z0, z1, seam), &bar(10.0), T), "boss")] {
                    let what = format!("at {x}, {z0} to {z1}, seam {seam:.2}, {first} first");
                    let b = b.unwrap_or_else(|e| panic!("{what}: {e:?}"));
                    check(&what, &b, bare + above);
                    assert_eq!(b.faces.len(), faces, "{what}: the top falls in two, the sides stay whole");
                    n += 1;
                }
            }
        }
    }
    println!("{n} bosses");
    assert_eq!(n, 80);
}

/// A disc of the bar's width drawn inside the bar, from its bottom to its top, to half way, or from half way: nothing is added.
#[test]
fn a_disc_inside_its_bar() {
    for (z0, z1) in [(0.0, 8.0), (0.0, 5.0), (3.0, 8.0), (2.0, 6.0)] {
        let b = union(&bar(10.0), &disc(30.0, 10.0, z0, z1, 0.4), T).unwrap();
        assert_eq!(b.faces.len(), 6, "{z0} to {z1}: the bar");
        check(&format!("{z0} to {z1}"), &b, 9600.0);
    }
}

/// A little too wide or too narrow, either way: built, a true body, or refused in words; never an edge shorter than the tolerance.
#[test]
fn a_boss_nearly_as_wide() {
    for m in [1e-8, 1e-7, 5e-7, 1e-6, 1.5e-6, 2e-6, 3e-6, 1e-5, 1e-4, 1e-3, 1e-2] {
        for d in [m, -m] {
            for z0 in [8.0, 0.0] {
                let w = 10.0 + d;
                match union(&bar(w), &disc(30.0, 10.0, z0, 12.0, 0.4), T) {
                    Ok(b) => {
                        validate(&b, T).unwrap();
                        // What the disc has outside a narrower bar, below the top: a cap on each side.
                        let x = (100.0 - w * w).max(0.0).sqrt();
                        let caps = if d < 0.0 && z0 < 8.0 { 2.0 * (100.0 * (x / 10.0).asin() - w * x) * 8.0 } else { 0.0 };
                        let want = 120.0 * w * 8.0 + PI * 400.0 + caps;
                        assert!((volume(&b).unwrap() - want).abs() <= 1500.0 * 1e-6, "{d:e} from {z0}: {} vs {want}", volume(&b).unwrap());
                        assert_eq!(tessellate(&b, 0.1, T).unwrap().mesh.boundary_loops().unwrap().len(), 0, "{d:e} from {z0}");
                        for e in &b.edges {
                            assert!((0..16).map(|i| e.curve.point(e.t0 + (e.t1 - e.t0) * i as f64 / 16.0).dist(e.curve.point(e.t0 + (e.t1 - e.t0) * (i + 1) as f64 / 16.0))).sum::<f64>() > T.lin, "{d:e} from {z0}");
                        }
                        println!("{d:e} from {z0}: built, {} faces", b.faces.len());
                    }
                    Err(e) => {
                        println!("{d:e} from {z0}: {}", e.words());
                        assert!((5e-7..=3e-6).contains(&m), "{d:e} from {z0}: {e:?}");
                        assert!(e.words().contains(';') && !e.words().contains("::"), "{}", e.words());
                    }
                }
            }
        }
    }
}

/// Where the boss comes 3 millionths of a millimetre past the bar's side, its wall has a strip 0.015 mm wide down to the bar's foot. The strip is one
/// piece across, with points down its sides: it is zipped between the sides (tess.rs `strip`). Every triangle faces out, and none is flat.
#[test]
fn a_strip_a_hair_wide() {
    let b = union(&bar(10.0 - 3e-6), &disc(30.0, 10.0, 0.0, 12.0, 0.4), T).unwrap();
    for chord in [0.3, 0.1, 0.03] {
        let t = tessellate(&b, chord, T).unwrap_or_else(|e| panic!("at {chord}: {e:?}"));
        assert_eq!(t.mesh.boundary_loops().unwrap().len(), 0, "closed at {chord}");
        let mut low = 0;
        for (tri, id) in t.mesh.triangles.iter().zip(&t.face_of) {
            let f = b.faces.iter().find(|f| f.id == *id).unwrap();
            if f.surface.kind() != SurfaceKind::Cylinder {
                continue;
            }
            let p = tri.map(|i| t.mesh.positions[i as usize]);
            let (n, m) = ((p[1] - p[0]).cross(p[2] - p[0]), (p[0] + p[1] + p[2]) / 3.0);
            assert!(n.dot(Vec3::new(m.x - 30.0, m.y, 0.0)) > 0.0, "out, at {chord}: {p:?}");
            low += (m.z < 8.0) as usize;
        }
        assert!(low >= 4, "two strips, two triangles each at least: {low}");
    }
}

/// The neighbours, each refused as before: a hole or a pocket as wide as the bar leaves it hanging on two lines; what the two share; a disc
/// beside the bar, touching it from outside.
#[test]
fn the_other_touches_stay_refused() {
    let beside = |z0| disc(30.0, 10.0, z0, 12.0, 0.4).transformed(&Transform::from_translation(Vec3::new(0.0, 20.0, 0.0))).unwrap();
    for (what, r, words) in [
        ("a hole as wide as the bar", difference(&bar(10.0), &disc(30.0, 10.0, -1.0, 9.0, 0.4), T), FACE),
        ("a pocket as wide as the bar", difference(&bar(10.0), &disc(30.0, 10.0, 4.0, 9.0, 0.4), T), FACE),
        ("what they share", intersection(&bar(10.0), &disc(30.0, 10.0, 0.0, 12.0, 0.4), T), EDGE),
        ("a disc beside the bar, from its top", union(&bar(10.0), &beside(8.0), T), EDGE),
        ("a disc beside the bar, from its foot", union(&bar(10.0), &beside(0.0), T), EDGE),
    ] {
        match r {
            Err(e) => assert_eq!(e.words(), words, "{what}"),
            Ok(b) => panic!("{what}: built, {} mm3", volume(&b).unwrap()),
        }
    }
}

const FACE: &str = "an edge only touches a round face there and runs on past it; move one of them a little, or change its size a little (edge tangent to face)";
const EDGE: &str = "an edge only touches a round edge there and runs on past it; move one of them a little, or make one narrower (tangent edges)";
