// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! FEAROUNDHOLE (LEDGER SR1408): the general road's interior octree splits a leaf on the size field AT ITS CENTRE.
//!
//! SR1341's rule split on the field's Lipschitz lower bound over the leaf, h(c) − (grade − 1) 0.866 side, which near a
//! small hole put interior points at 0.35 to 0.69 of the field's own size (measured at SR1408's design: within 4..8 mm
//! of the hole axis the mean edge was 0.88 mm where the field asks 1.4..2.6). Both rules are reachable
//! (`GeneralOptions::octree`); every default road takes `Octree::Centre`.
//!
//! * The cantilever 10 x 10 x 100 with a round hole r 2 through it along y at z 50 (h 5, 4 per quarter turn, grade 1.3):
//!   the centre rule meshes it in FEWER tetrahedra, both counts pinned (measured).
//! * A uniform field (no source): both rules give the same mesh, node for node (the bound is clamped to h).
//! * A watch that always continues gives the mesh `mesh_general` gives, node for node.

mod common;
use common::*;
use volmesh_core::brep_core::{self, Brep};
use volmesh_core::{Frame, GeneralOptions, MeshParams, Octree, Profile, SizeField, Vec3, mesh_general, mesh_general_watched};

/// The bar with the round hole (the doc_core proof's body, built here from brep_core).
pub fn holed_bar() -> Brep {
    let bar = Profile { outer: lines(&rect(0.0, 0.0, 10.0, 10.0)), holes: vec![] };
    let b = brep_core::extrude(&bar, &Frame::WORLD, Vec3::Z, 100.0, T).unwrap();
    // A circle on the plane y = 11 (its sketch x the world x, its sketch y the world z), cut down 12 along -y.
    let f = Frame { o: Vec3::new(0.0, 11.0, 0.0), x: Vec3::X, y: Vec3::Z, z: Vec3::new(0.0, -1.0, 0.0) };
    let disc = Profile { outer: circle(5.0, 50.0, 2.0, 2.0 * std::f64::consts::PI, 9), holes: vec![] };
    let cutter = brep_core::extrude(&disc, &f, Vec3::new(0.0, -1.0, 0.0), 12.0, T).unwrap();
    brep_core::difference(&b, &cutter, T).unwrap()
}

fn field(q: Option<u32>) -> SizeField {
    SizeField { per_quarter_turn: q, faces: vec![], grade: volmesh_core::DEFAULT_GRADE }
}

const P: MeshParams = MeshParams { h: 5.0, max_elements: 10_000_000 };
/// Measured at SR1408 (the same counts the design's release probes gave for the document's body).
const PIN_CENTRE: usize = 20_851;
const PIN_LOWER: usize = 27_312;

#[test]
fn the_centre_rule_meshes_a_round_hole_in_fewer_elements() {
    let b = holed_bar();
    let opts = |octree| GeneralOptions { octree, ..GeneralOptions::default() };
    let centre = mesh_general_watched(&b, &P, &field(Some(4)), opts(Octree::Centre), T, &mut |_| true).unwrap();
    let lower = mesh_general_watched(&b, &P, &field(Some(4)), opts(Octree::LowerBound), T, &mut |_| true).unwrap();
    println!("round hole h 5 q 4: centre {} tets ({}), lower bound {} tets ({})", centre.mesh.tets.len(), centre.stats, lower.mesh.tets.len(), lower.stats);
    assert_eq!((centre.mesh.tets.len(), lower.mesh.tets.len()), (PIN_CENTRE, PIN_LOWER));
    // The default road is the centre rule, bit for bit.
    let default = mesh_general(&b, &P, &field(Some(4)), T).unwrap();
    assert_eq!(default.mesh.nodes, centre.mesh.nodes);
    assert_eq!(default.mesh.tets, centre.mesh.tets);
}

#[test]
fn a_uniform_field_meshes_the_same_under_both_rules() {
    let bar = Profile { outer: lines(&rect(0.0, 0.0, 10.0, 10.0)), holes: vec![] };
    let b = brep_core::extrude(&bar, &Frame::WORLD, Vec3::Z, 100.0, T).unwrap();
    let opts = |octree| GeneralOptions { octree, ..GeneralOptions::default() };
    let a = mesh_general_watched(&b, &P, &field(None), opts(Octree::Centre), T, &mut |_| true).unwrap();
    let c = mesh_general_watched(&b, &P, &field(None), opts(Octree::LowerBound), T, &mut |_| true).unwrap();
    println!("plain bar h 5: {} tets under both", a.mesh.tets.len());
    assert_eq!(a.mesh.nodes, c.mesh.nodes);
    assert_eq!(a.mesh.tets, c.mesh.tets);
}
