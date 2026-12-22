// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! SEAM-FLAP (LEDGER SR1672): an element folded by the round wall it lies on, all its nodes on the surface, on a cylinder's seam or
//! on a face two glued bodies share, has nothing free to move and cannot be peeled. One free point is put under it. Held
//! here: no folded element is left; every boundary triangle, seam edge and shared-face triangle has the same six nodes to
//! the bit with the points and without; the counts rise by exactly what the mesh says it put; and where nothing asks the
//! mesh is the same one. The answers: fea_core tests/lifted.rs, doc_core tests/study_contact.rs.

mod bodies;
mod common;
use bodies::*;
use std::collections::BTreeSet;
use volmesh_core::brep_core::Brep;
use volmesh_core::{GeneralOptions, MeshParams, Profile, SizeField, VolMesh, mesh_bonded_watched, mesh_general_watched};

const LIMIT: u64 = 400_000;

fn opts(points: bool) -> GeneralOptions {
    GeneralOptions { points, ..GeneralOptions::default() }
}

/// The boundary as (face, its six node positions in bits), the surface a study's supports and loads and the drawing read.
fn skin(m: &VolMesh) -> BTreeSet<(String, Vec<[u64; 3]>)> {
    let bits = |n: u32| {
        let p = m.nodes[n as usize];
        [p.x.to_bits(), p.y.to_bits(), p.z.to_bits()]
    };
    m.boundary
        .iter()
        .map(|t| {
            let mut n: Vec<[u64; 3]> = t.nodes.iter().map(|&k| bits(k)).collect();
            n.sort();
            (format!("{:?}", t.face), n)
        })
        .collect()
}

fn field(q: u32, grade: f64) -> SizeField {
    SizeField { per_quarter_turn: Some(q), faces: vec![], grade }
}

#[test]
fn a_flap_on_a_seam_is_raised_and_the_surface_keeps_every_bit() {
    let plain = cyl(0.0, 0.0, 6.0, 0.0, 20.0);
    // (name, body, h, q, grade, the folded element without the point)
    for (name, b, h, q, grade, was) in [("boss r 5", boss(), 5.0, 2, 1.3, 0.0085), ("cylinder r 6", plain, 7.0, 2, 1.6, 0.0117), ("boss r 5, q 4", boss(), 5.0, 4, 1.3, 1.0)] {
        let (p, f) = (MeshParams { h, max_elements: LIMIT }, field(q, grade));
        let run = |points: bool| mesh_general_watched(&b, &p, &f, opts(points), T, &mut |_| true).unwrap();
        let (old, new) = (run(false), run(true));
        println!("{name}: folded {:?} -> {:?}, {} T10 -> {}, {} put, {:016x} -> {:016x}, least {:?}", old.mesh.folded(), new.mesh.folded(), old.stats.elements, new.stats.elements, new.stats.put, digest(&old.mesh), digest(&new.mesh), least(&new.mesh));
        assert_eq!(old.mesh.folded().map_or(1.0, |f| (f.least * 1e4).round() / 1e4), was);
        assert!(new.mesh.folded().is_none(), "{name}");
        assert_eq!(skin(&old.mesh), skin(&new.mesh), "{name}: the surface");
        assert_eq!((new.stats.elements as i32, new.mesh.corners), (old.stats.elements as i32 + new.stats.put_elements, old.mesh.corners + new.stats.put), "{name}: the counts");
        assert_eq!(new.stats.put, u32::from(was < 1.0), "{name}: one point under one flap");
        assert_eq!(digest(&old.mesh) == digest(&new.mesh), was == 1.0, "{name}: only a mesh that asks moves");
        verify(name, &b, &new);
    }
}

/// The press-fit shaft and sleeve of feamulti/parts/press-fit.vug, glued: r 4 / 8 / 12, 10 long.
#[test]
fn a_flap_on_a_shared_face_is_raised_and_both_sides_keep_every_bit() {
    let turn = std::f64::consts::TAU;
    let ring = |a: f64, b: f64| -> Brep { extrude(&Profile { outer: common::circle(0.0, 0.0, b, turn, 0), holes: vec![common::circle(0.0, 0.0, a, -turn, 1)] }, 0.0, 10.0) };
    let (shaft, sleeve) = (ring(4.0, 8.0), ring(8.0, 12.0));
    // (h, pieces a quarter turn, the shaft's folded element without the point): the study's own mesh first.
    for (h, q, was) in [(4.0, 4, 0.0020), (4.0, 2, 1.0)] {
        let (p, f) = (MeshParams { h, max_elements: LIMIT }, field(q, 1.6));
        let run = |points: bool| mesh_bonded_watched(&[&shaft, &sleeve], &p, &f, opts(points), T, &mut |_| true).unwrap();
        let (old, new) = (run(false), run(true));
        let folded = |m: &volmesh_core::BondedMesh| m.bodies.iter().map(|b| b.mesh.folded().map_or((0, 1.0), |f| (f.count, f.least))).collect::<Vec<_>>();
        println!("h {h} q {q}: folded {:?} -> {:?}, {} T10 -> {}, {} put", folded(&old), folded(&new), old.stats.elements, new.stats.elements, new.stats.put);
        for (o, n) in old.bodies.iter().zip(&new.bodies) {
            assert_eq!(skin(&o.mesh), skin(&n.mesh), "both sides of the shared face and the outside");
            assert_eq!(o.glued, n.glued);
        }
        assert_eq!((folded(&old)[0].1 * 1e4).round() / 1e4, was);
        assert!(folded(&new).iter().all(|f| f.0 == 0), "{:?}", folded(&new));
        assert_eq!((new.stats.elements as i32, new.nodes > old.nodes), (old.stats.elements as i32 + new.stats.put_elements, new.stats.put > 0));
    }
}
