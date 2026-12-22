// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! DRILL-POINT (LEDGER SR1675): the general road on a cone that comes to its tip, a drill's point at the bottom of a blind hole or a
//! pointed rod: pictured from the tip, its seam a slit, as a sphere's cap is from its pole. Every body passes `verify` (nodes and mid
//! nodes on the cone, the tip a node, the seam and the rim whole chains), its volume, the forecast's range and the mending
//! property. The stress on them: doc_core tests/conic.rs.

mod bodies;
mod common;
mod cut;
use bodies::*;
use volmesh_core::brep_core::Surface;
use volmesh_core::{MeshParams, SizeField};

#[test]
fn a_cone_to_its_tip_meshes_on_its_true_surface() {
    for (name, b) in cut::pointed() {
        let tips = b.faces.iter().filter(|f| matches!((f.surface, f.uv), (Surface::Cone { r0, k, .. }, Some(uv)) if (r0 + k * uv.v0).abs().min((r0 + k * uv.v1).abs()) < 1e-9)).count();
        assert_eq!(tips, 1, "{name}");
        for q in [2, 4] {
            let (p, f) = (MeshParams { h: 4.0, max_elements: 400_000 }, SizeField { per_quarter_turn: Some(q), faces: vec![], grade: 1.6 });
            let what = format!("{name}, {q} a quarter");
            let (_, g) = mended(&what, &b, &p, &f);
            let r = verify(&what, &b, &g);
            println!("  {} T10, {} rounds, least {:.2}, volume rel {:.1e}, curved area rel {:.1e}", g.stats.elements, g.stats.rounds, g.stats.min_dihedral_deg, r.volume_rel, r.curved_area_worst);
            assert!(g.mesh.folded().is_none() && g.mesh.moved.is_empty() && g.stats.min_dihedral_deg >= volmesh_core::BAND_DIHEDRAL_DEG, "{what}");
            // The bare cone is all rim and tip: 3.6e-3 at 2 a quarter turn; with a hole or a rod round it 6.2e-4 at most.
            assert!(r.volume_rel < if name.starts_with("a cone") { 4e-3 } else { 1e-3 }, "{what}: {r:?}");
        }
    }
}
