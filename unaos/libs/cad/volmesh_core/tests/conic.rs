// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CONIC-MESH (LEDGER SR1673): the general road on the edge a flat cuts across a round face: an ellipse on a cylinder, and an ellipse,
//! a parabola or a hyperbola on a cone. Every body passes `verify` (each such edge a whole chain of mesh edges, mid nodes and
//! all, on the exact curve; both faces' nodes on them), its volume and areas, the forecast's range and the mending property. The
//! stress on them: doc_core tests/conic.rs.

mod bodies;
mod common;
mod cut;
use bodies::*;
use volmesh_core::brep_core::Curve;
use volmesh_core::{MeshParams, Refusal, SizeField, mesh_general};

fn field(q: u32) -> SizeField {
    SizeField { per_quarter_turn: Some(q), faces: vec![], grade: 1.6 }
}

#[test]
fn a_flat_across_a_round_face_meshes_on_the_exact_curve() {
    let p = MeshParams { h: 4.0, max_elements: 400_000 };
    for (name, b, conics) in cut::all() {
        let n = b.edges.iter().filter(|e| matches!(e.curve, Curve::Ellipse { .. } | Curve::Conic(_))).count();
        println!("{name}: {n} curved edges");
        assert!(n >= conics, "{name}: {n}");
        for q in [2, 4] {
            let what = format!("{name}, {q} a quarter");
            let (_, g) = mended(&what, &b, &p, &field(q));
            let r = verify(&what, &b, &g);
            inside_the_range_said(&what, &b, &p, &field(q), g.stats.elements);
            println!("  {} T10, {} rounds, least {:.2}, volume rel {:.1e}, curved area rel {:.1e}", g.stats.elements, g.stats.rounds, g.stats.min_dihedral_deg, r.volume_rel, r.curved_area_worst);
            assert!(r.volume_rel < 5e-5 && r.curved_area_worst < 2e-4, "{what}: {r:?}");
            assert!(g.mesh.folded().is_none() && g.stats.min_dihedral_deg >= volmesh_core::BAND_DIHEDRAL_DEG && g.stats.rounds <= 4, "{what}");
        }
    }
}

/// A countersink run over an edge leaves a knife edge at its lowest point, half its own angle. SHARP-40 (LEDGER SR1715), old -> new: the usual 90
/// degree one, a 45 degree edge, refused -> meshed (tests/mirror.rs); one of 76 is under the 40 degree limit and refused by it.
#[test]
fn a_76_degree_countersink_over_an_edge_is_a_38_degree_edge() {
    let e = mesh_general(&cut::sunk(76.0), &MeshParams { h: 4.0, max_elements: 400_000 }, &field(2), T).unwrap_err();
    println!("{e}");
    assert!(matches!(e, Refusal::SharpEdge { degrees, .. } if (degrees - 38.0).abs() < 1e-6), "{e}");
}

/// The faces' angle is read along the whole edge: a shaft's end sloped 51 degrees meets its side at 39 at the long tip, 141 at the
/// other and 90 between, and is refused for the 39 (SR1715: 35 degrees and its 55 are taken).
#[test]
fn the_angle_is_the_least_along_the_edge() {
    let e = mesh_general(&cut::sloped(51.0), &MeshParams { h: 4.0, max_elements: 400_000 }, &field(2), T).unwrap_err();
    println!("{e}");
    assert!(matches!(e, Refusal::SharpEdge { degrees, .. } if (degrees - 39.0).abs() < 0.05), "{e}");
}

/// A hyperbola is tight at its tip and open along its arms, so its size is read in pieces: on a long taper's flat, 1.7 mm of bend at
/// the tip.
#[test]
fn the_size_follows_the_bend() {
    let b = cut::long_flat();
    let (p, f) = (MeshParams { h: 4.0, max_elements: 400_000 }, field(4));
    let (_, g) = mended("a long taper's flat", &b, &p, &f);
    verify("a long taper's flat", &b, &g);
    // Measured: 2,926 T10; the tip's size taken for the whole edge, 7,550.
    println!("{} T10, least {:?}", g.stats.elements, least(&g.mesh));
    assert!(g.stats.elements < 4_000, "{}", g.stats.elements);
}
