// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CROSS-MESH (LEDGER SR1604): the general road on an edge where two round faces cross (brep_core `CylCyl`): a hole across a
//! shaft, off centre, tilted, and a keyway with round ends. Every body passes `verify` (each such edge a whole chain of mesh
//! edges, mid nodes and all, on the exact curve; each round face's nodes on it), its volume, the forecast's range and the mending
//! property. The stress on them: doc_core tests/cross.rs.

mod bodies;
mod common;
use bodies::*;
use volmesh_core::{Frame, GeneralOptions, MeshParams, Refusal, SizeField, Vec3, mesh_general, mesh_general_watched};

fn round(o: Vec3, d: Vec3, r: f64, l: f64) -> brep_core::Brep {
    let f = Frame::new(o, d, if d.x.abs() < 0.9 { Vec3::X } else { Vec3::Y }).unwrap();
    brep_core::extrude(&disc(0.0, 0.0, r, 0.3), &f, f.z, l, T).unwrap()
}

/// The shaft r 10, 40 long about x, less a hole of radius `r` through its middle at `deg` to the axis, `off` off centre.
fn drilled(r: f64, off: f64, deg: f64) -> brep_core::Brep {
    let a = deg.to_radians();
    let d = Vec3::new(a.cos(), 0.0, a.sin());
    let hole = round(Vec3::new(20.0, off, 0.0) - d * 30.0, d, r, 60.0);
    brep_core::difference(&round(Vec3::ZERO, Vec3::X, 10.0, 40.0), &hole, T).unwrap()
}

/// The same shaft with a keyway 4 wide, 4 deep, 16 between its round ends' centres.
fn keyed() -> brep_core::Brep {
    let pi = std::f64::consts::PI;
    let arc = |x: f64, start: f64, k: u32| brep_core::sketch_core::Edge::Arc { arc: geom_core::Arc2 { centre: volmesh_core::Vec2::new(x, 0.0), radius: 2.0, start, sweep: pi }, src: volmesh_core::EntityId(k) };
    let line = |a: (f64, f64), b: (f64, f64), k: u32| brep_core::sketch_core::Edge::Line { from: volmesh_core::Vec2::new(a.0, a.1), to: volmesh_core::Vec2::new(b.0, b.1), src: volmesh_core::EntityId(k) };
    let edges = vec![line((12.0, -2.0), (28.0, -2.0), 0), arc(28.0, -0.5 * pi, 1), line((28.0, 2.0), (12.0, 2.0), 2), arc(12.0, 0.5 * pi, 3)];
    let p = volmesh_core::Profile { outer: brep_core::sketch_core::Loop { edges, area: 64.0 + 4.0 * pi }, holes: vec![] };
    let cut = brep_core::extrude(&p, &Frame::WORLD.moved(Vec3::new(0.0, 0.0, 6.0)), Vec3::Z, 6.0, T).unwrap();
    brep_core::difference(&round(Vec3::ZERO, Vec3::X, 10.0, 40.0), &cut, T).unwrap()
}

fn field(q: u32, grade: f64) -> SizeField {
    SizeField { per_quarter_turn: Some(q), faces: vec![], grade }
}

fn hold(name: &str, b: &brep_core::Brep, q: u32, grade: f64) -> u64 {
    let (p, f) = (MeshParams { h: 4.0, max_elements: 400_000 }, field(q, grade));
    let (_, g) = mended(name, b, &p, &f);
    let r = verify(name, b, &g);
    inside_the_range_said(name, b, &p, &f, g.stats.elements);
    println!("{name}: {} rounds, volume rel {:.1e}, curved area rel {:.1e}", g.stats.rounds, r.volume_rel, r.curved_area_worst);
    assert!(r.volume_rel < 2e-5 && r.curved_area_worst < 2e-4, "{name}: {r:?}");
    assert!(g.mesh.folded().is_none(), "{name}: {:?}", g.mesh.folded());
    digest(&g.mesh)
}

#[test]
fn a_cross_drilled_shaft_and_a_round_ended_keyway_mesh_on_the_exact_curve() {
    for (name, b) in [("d / D 0.4", drilled(4.0, 0.0, 90.0)), ("round-ended keyway", keyed())] {
        hold(name, &b, 2, 1.6);
    }
}

/// The angle where a hole breaks through is 90 - asin(d / D), least at its sides; the limit of every edge holds there: 40 degrees, a hole to 0.766
/// of its shaft (SR1715, old -> new: 60, a hole to 0.5). Just under it the refusal comes at once, before any mesh: at 0.8 one mesh took 27 rounds.
#[test]
fn a_hole_too_wide_is_refused_by_its_angle() {
    for (r, q, g) in [(7.8, 2, 1.6), (8.0, 4, 1.3)] {
        let e = mesh_general_watched(&drilled(r, 0.0, 90.0), &MeshParams { h: 3.0, max_elements: 400_000 }, &field(q, g), GeneralOptions::default(), T, &mut |_| panic!("a round began")).unwrap_err();
        println!("{e}");
        assert!(matches!(e, Refusal::SharpEdge { degrees, .. } if (degrees - (90.0 - (r / 10.0f64).asin().to_degrees())).abs() < 0.01));
        assert!(e.to_string().ends_with("the general mesher takes edges of at least 40 degrees"), "{e}");
    }
}

/// Release: the sweep: d / D 0.1 to 0.4 at two curvature rules and two grades, off centre and tilted, all inside the 9-degree
/// band or named; then 0.45 and 0.5, each asked twice for the same answer. CROSS-SHARP (LEDGER SR1713), old -> new: 0.45 settled at two of the
/// three fields and 0.5 at none -> both at all three (every size: tests/mirror.rs).
#[test]
#[ignore = "release: twenty-two meshes, the largest 125,000 T10, each with mending off and on"]
fn the_sweep_of_cross_holes() {
    let fields = [(2, 1.6), (4, 1.6), (4, 1.3)];
    for (name, b) in [
        ("d / D 0.1", drilled(1.0, 0.0, 90.0)),
        ("d / D 0.2", drilled(2.0, 0.0, 90.0)),
        ("d / D 0.3", drilled(3.0, 0.0, 90.0)),
        ("d / D 0.4", drilled(4.0, 0.0, 90.0)),
        ("off centre 2", drilled(2.0, 2.0, 90.0)),
        ("tilt 75", drilled(2.0, 0.0, 75.0)),
    ] {
        for (q, g) in fields {
            hold(&format!("{name}, {q} a quarter, grade {g}"), &b, q, g);
        }
    }
    for r in [4.5, 5.0] {
        for (q, g) in fields {
            let ask = || mesh_general(&drilled(r, 0.0, 90.0), &MeshParams { h: 4.0, max_elements: 400_000 }, &field(q, g), T).map(|m| digest(&m.mesh));
            let (one, two) = (ask(), ask());
            println!("d / D {}, {q} a quarter, grade {g}: {one:x?}", r / 10.0);
            assert_eq!(one, two, "the same input, the same answer");
            assert!(one.is_ok(), "{one:?}");
        }
    }
}

/// PINCH (LEDGER SR1677): a pipe tee as wide in its branch as in its run, 34 outside and 28 inside. The two rounds touch at two points, and the seams of the
/// outer and the inner run, on the x side here, go through one: each face's outline comes to that corner twice. `Undecidable` before, in round 1.
#[test]
fn a_tee_of_two_equal_rounds_meshes() {
    // The circles start on the x axis (`round`'s start 0.3 round it, clear of the points): the seams are the lines through (r, 0, 0).
    let bar = |o: Vec3, d: Vec3, r: f64, l: f64| {
        let f = Frame::new(o, d, Vec3::X).unwrap();
        brep_core::extrude(&disc(0.0, 0.0, r, 0.0), &f, f.z, l, T).unwrap()
    };
    let half = |r: f64, over: f64| (bar(Vec3::new(0.0, 0.0, -60.0 - over), Vec3::Z, r, 120.0 + 2.0 * over), bar(Vec3::ZERO, Vec3::Y, r, 60.0 + over));
    let ((run, branch), (bore, side)) = (half(17.0, 0.0), half(14.0, 1.0));
    let tee = brep_core::union(&run, &branch, T).unwrap();
    let tee = brep_core::difference(&brep_core::difference(&tee, &bore, T).unwrap(), &side, T).unwrap();
    for (h, q) in [(6.0, 2), (4.0, 3)] {
        let g = mesh_general(&tee, &MeshParams { h, max_elements: 400_000 }, &field(q, 1.6), T).unwrap_or_else(|e| panic!("h {h}: {e}"));
        println!("tee, h {h}, {q} a quarter: {}", g.stats);
        verify("tee", &tee, &g);
        assert!(g.stats.min_dihedral_deg >= volmesh_core::BAND_DIHEDRAL_DEG && g.mesh.folded().is_none() && g.stats.rounds <= 4, "{}", g.stats);
    }
}
