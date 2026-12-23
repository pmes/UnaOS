// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! ELLIPSE-MESH (LEDGER SR1712): the general road where two rounds meet at a corner, on an ellipse (CHAIN-MITRE, SR1690), and where a round
//! hole and a cone cross (CONE-CYL, SR1665). Every body passes `verify` (each such edge a whole chain on the exact curve), its volume,
//! the forecast's range and the mending property. And what the change behind it must not hide: two faces that meet in a vertex and no
//! edge are not an opposite wall where they touch, and still are one everywhere else. The stress on them: doc_core tests/conic.rs.

mod bodies;
mod common;
mod cut;
use bodies::*;
use volmesh_core::brep_core::Curve;
use volmesh_core::{BAND_DIHEDRAL_DEG, MeshParams, Refusal, SizeField, mesh_general};

fn field(q: u32) -> SizeField {
    SizeField { per_quarter_turn: Some(q), faces: vec![], grade: 1.6 }
}

const P: MeshParams = MeshParams { h: 5.0, max_elements: 400_000 };

#[test]
fn rounds_that_meet_at_a_corner_mesh_on_their_ellipse() {
    for (name, b, ellipses) in cut::met() {
        assert_eq!(b.edges.iter().filter(|e| matches!(e.curve, Curve::Ellipse { .. })).count(), ellipses, "{name}");
        // The r 1 top at 4 a quarter turn is 63,000 T10: release (doc_core tests/conic.rs).
        for q in if name.ends_with("r 1") { 2..=2 } else { 2..=4 }.step_by(2) {
            let what = format!("{name}, {q} a quarter");
            let (_, g) = mended(&what, &b, &P, &field(q));
            let r = verify(&what, &b, &g);
            inside_the_range_said(&what, &b, &P, &field(q), g.stats.elements);
            println!("  {} T10, {} rounds, least {:.2}, volume rel {:.1e}, curved area rel {:.1e}", g.stats.elements, g.stats.rounds, g.stats.min_dihedral_deg, r.volume_rel, r.curved_area_worst);
            assert!(r.volume_rel < 5e-5 && r.curved_area_worst < 1e-3, "{what}: {r:?}");
            assert!(g.mesh.folded().is_none() && g.stats.min_dihedral_deg >= BAND_DIHEDRAL_DEG, "{what}: {}", g.stats);
            // The near ties taken (`SurfMesh::ties`): without them 2 to 5 rounds.
            assert_eq!(g.stats.rounds, if name.ends_with("floor rounded r 2") && q == 2 { 2 } else { 1 }, "{what}");
        }
    }
}

#[test]
fn a_round_hole_across_a_taper_meshes_on_its_edge() {
    let b = cut::taper_hole(3.0);
    assert!(b.edges.iter().filter(|e| matches!(e.curve, Curve::ConeCyl(_))).count() >= 2);
    let p = MeshParams { h: 4.0, max_elements: 400_000 };
    for q in [2, 4] {
        let what = format!("a hole r 3 across a taper, {q} a quarter");
        let (_, g) = mended(&what, &b, &p, &field(q));
        let r = verify(&what, &b, &g);
        println!("  {} T10, {} rounds, least {:.2}, volume rel {:.1e}, curved area rel {:.1e}", g.stats.elements, g.stats.rounds, g.stats.min_dihedral_deg, r.volume_rel, r.curved_area_worst);
        assert!(r.volume_rel < 5e-5 && g.mesh.folded().is_none() && g.stats.min_dihedral_deg >= BAND_DIHEDRAL_DEG, "{what}");
    }
}

/// THIN WALLS THAT MEET IN A VERTEX. A pyramid's opposite faces share its point and no edge, and are a thin wall near it. Thin, it is refused
/// in words, by its faces' corners at the point; at the sharpest the corners allow the protection check holds it: the mesh passes `verify`.
#[test]
fn opposite_faces_that_meet_in_a_point_are_refused_or_held() {
    let e = mesh_general(&cut::pyramid(30.0), &P, &field(2), T).unwrap_err();
    println!("{e}");
    // The corner of a face of a pyramid 30 degrees across: 2 atan(sin 15).
    let corner = 2.0 * (15.0f64).to_radians().sin().atan().to_degrees();
    assert!(matches!(e, Refusal::SharpFaceCorner { degrees, .. } if (degrees - corner).abs() < 1e-6), "{e}");
    for (deg, h) in [(39.0, 5.0), (39.0, 2.0), (50.0, 5.0)] {
        let b = cut::pyramid(deg);
        let g = mesh_general(&b, &MeshParams { h, ..P }, &field(2), T).unwrap_or_else(|e| panic!("{deg} at {h}: {e}"));
        println!("pyramid {deg}, h {h}: {} T10, {} rounds, least {:.2}, {:?}", g.stats.elements, g.stats.rounds, g.stats.min_dihedral_deg, g.log);
        verify("pyramid", &b, &g);
        assert!(g.stats.min_dihedral_deg >= volmesh_core::MIN_GENERAL_DIHEDRAL_DEG, "{}", g.stats);
    }
}

/// A blade 1.2 thick, its top rounded r 0.5 all round: at its ends each round and the wall beside it share a vertex, and along it the two
/// sides are a thin wall that no triangles of theirs share a node across. The protection check still finds it and asks for smaller, by its
/// nodes and, were they not read, by its triangles.
#[test]
fn a_thin_blade_with_met_rounds_is_still_seen_as_a_wall() {
    let b = cut::blade();
    let g = mesh_general(&b, &P, &field(2), T).unwrap_or_else(|e| panic!("{e}"));
    println!("blade: {} T10, {} rounds, least {:.2}, {:?}", g.stats.elements, g.stats.rounds, g.stats.min_dihedral_deg, g.log);
    verify("blade", &b, &g);
    assert!(g.log.iter().any(|l| l.0.starts_with("protection")), "{:?}", g.log);
    assert!(g.stats.min_dihedral_deg >= BAND_DIHEDRAL_DEG && g.mesh.folded().is_none(), "{}", g.stats);
}
