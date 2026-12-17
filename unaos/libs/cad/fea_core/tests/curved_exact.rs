// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! MESH-QUADRIC (LEDGER SR1522): the solver on curved elements whose faces are a TORUS (volmesh_core's general road,
//! every surface node and mid node on the true surface), against a closed form it must meet to rounding: a uniform
//! temperature change on a body held only so as not to move (steel-s235, dT +100 K) expands it freely, u = alpha dT (p - A)
//! about the held node A, with no stress. The 3-2-1 set is exactly compatible: A held in x, y, z; B moved in y and z by
//! that field's own value there; C moved in z by its own. An isoparametric 10-node element reproduces a linear field
//! exactly however curved, so every node's displacement and every stress is that field to rounding (a mid node placed
//! off the field's map, or a curved element integrated wrongly, would not be).

mod bench;
use bench::{T, s235};
use fea_core::{Load, Study, Support, run};
use geom_core::Vec3;
use material_core::Field;
use std::f64::consts::{PI, TAU};
use volmesh_core::brep_core::sketch_core::{Edge as PEdge, Loop as PLoop};
use volmesh_core::{EntityId, MeshParams, Profile, SizeField, Vec2, mesh_general};

const DT: f64 = 100.0;

#[test]
fn a_heated_free_ring_torus_expands_without_stress() {
    // The disc r 2 at rho 10 revolved a full turn about z: one torus face.
    let arc = geom_core::Arc2 { centre: Vec2::new(10.0, 0.0), radius: 2.0, start: 0.0, sweep: TAU };
    let p = Profile { outer: PLoop { edges: vec![PEdge::Arc { arc, src: EntityId(0) }], area: 4.0 * PI }, holes: vec![] };
    let frame = volmesh_core::brep_core::Frame::new(Vec3::ZERO, -Vec3::Y, Vec3::X).unwrap();
    let body = volmesh_core::brep_core::revolve(&p, &frame, Vec2::new(0.0, 0.0), Vec2::new(0.0, 1.0), TAU, T).unwrap();
    let field = SizeField { per_quarter_turn: Some(2), faces: vec![], grade: 1.3 };
    let g = mesh_general(&body, &MeshParams { h: 4.0, max_elements: 200_000 }, &field, T).unwrap();
    let m = g.mesh;
    let alpha = s235().field(Field::Expansion).unwrap().value();
    let k = alpha * DT;
    // A, B, C: the nodes farthest along +x, -x and +y.
    let pick = |d: Vec3| *m.nodes.iter().max_by(|a, b| a.dot(d).total_cmp(&b.dot(d))).unwrap();
    let (a, b, c) = (pick(Vec3::X), pick(-Vec3::X), pick(Vec3::Y));
    let mat = s235();
    let mut s = Study::new(&m, &mat, T);
    s.supports = vec![
        Support::Point { at: a, axes: [true, true, true] },
        Support::PointMoved { at: b, axes: [false, true, true], by: Vec3::new(0.0, (b.y - a.y) * k, (b.z - a.z) * k) },
        Support::PointMoved { at: c, axes: [false, false, true], by: Vec3::new(0.0, 0.0, (c.z - a.z) * k) },
    ];
    s.loads = vec![Load::Temperature { delta: DT }];
    let r = run(&s).unwrap();
    let worst_u = m.nodes.iter().zip(&r.displacement).map(|(p, u)| (*u - (*p - a) * k).mag()).fold(0.0, f64::max);
    let peak = r.nodal_von_mises.iter().cloned().fold(0.0, f64::max);
    let scale = k * 12.0;
    println!(
        "ring torus: {} T10, {} nodes; worst |u - alpha dT (p - A)| {worst_u:.2e} mm against {scale:.3e} mm across; peak von Mises {peak:.2e} MPa",
        m.tets.len(),
        m.nodes.len()
    );
    // Measured: 4.1e-11 mm (3e-9 of the expansion) and 1.5e-4 MPa (6e-7 of E alpha dT 252 MPa; the straight bar of
    // tests/thermal.rs reads 1.4e-8 MPa: a curved element's B = J^-1 grad N carries rounding up by its Jacobian's
    // condition, the elements here down to 10 degrees dihedral). A misplaced mid node misses by the field itself.
    let e = mat.field(Field::Young).unwrap().value();
    assert!(worst_u < 1e-7 * scale, "displacement off the free expansion by {worst_u:e} mm");
    assert!(peak < 1e-5 * e * k, "stress {peak:e} MPa where none is");
}
