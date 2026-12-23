// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! EASE (LEDGER SR1714): an element too flat or folded whose free vertices each stand at the best place their neighbours leave: the
//! neighbours make room first, then its own vertices climb, one by one and in pairs. Held here: such an element is raised; the surface keeps
//! every bit and the counts stay; the enclosure of tests/thin_fillet.rs passes 9 degrees. The answers: doc_core tests/conic.rs.

mod bodies;
mod common;
mod cut;
use bodies::*;
use volmesh_core::brep_core::Brep;
use volmesh_core::{BAND_DIHEDRAL_DEG, GeneralMesh, MIN_SCALED_JACOBIAN, MeshParams, SizeField, VolMesh, mesh_general};

/// The mesh of the last test as the road made it before `ease` was.
const WITHOUT: u64 = 0x2b56_b009_2631_8ed7;

fn cone(deg: f64) -> Brep {
    cut::turned(&[(0.0, 0.0), (5.0, 0.0), (0.0, 5.0 * deg.to_radians().tan())])
}

fn made(b: &Brep, h: f64, q: u32, grade: f64) -> GeneralMesh {
    mesh_general(b, &MeshParams { h, max_elements: 400_000 }, &SizeField { per_quarter_turn: Some(q), faces: vec![], grade }, T).unwrap()
}

/// The boundary triangles' six node positions as one digest, whatever their order: what a study's supports, loads and drawing read.
fn skin(m: &VolMesh) -> u64 {
    let one = |t: &volmesh_core::BoundaryTri| {
        let mut n: Vec<[u64; 3]> = t.nodes.iter().map(|&k| m.nodes[k as usize]).map(|p| [p.x.to_bits(), p.y.to_bits(), p.z.to_bits()]).collect();
        n.sort();
        n.iter().flatten().fold(0xcbf2_9ce4_8422_2325u64, |h, x| x.to_le_bytes().iter().fold(h, |h, b| (h ^ *b as u64).wrapping_mul(0x100_0000_01b3)))
    };
    m.boundary.iter().map(one).fold(0, |a, x| a.wrapping_add(x))
}

/// Meshes that kept such an element without it (SR1713's surveys): (name, body, h, pieces a quarter turn, grade, elements, skin, what was
/// least before: angle, scaled Jacobian; the angle now). The second cone's element had been made valid by moving a mid node off the face and
/// no further: with its corners better placed that move is finished, so there alone the skin changes.
#[test]
fn an_element_its_neighbours_held_is_raised() {
    for (name, b, h, q, grade, elements, was_skin, was, angle) in [
        ("a hole half its shaft", cut::cross_drilled(4.999), 4.0, 2, 1.3, 6670, Some(0xccc1_1a34_07ac_83fe), (9.00, 0.0483), BAND_DIHEDRAL_DEG),
        ("a cone, grade 1.6", cone(60.0), 4.0, 4, 1.6, 922, Some(0x3491_9051_5231_da91), (10.08, 0.0194), BAND_DIHEDRAL_DEG),
        ("a cone, grade 1.3", cone(60.0), 4.0, 4, 1.3, 2464, None, (5.02, 0.0072), 8.8),
    ] {
        let g = made(&b, h, q, grade);
        let now = least(&g.mesh);
        println!("{name}: {} T10, skin {:#018x}, least {was:?} -> {now:?}, {} moves", g.stats.elements, skin(&g.mesh), g.stats.mended);
        verify(name, &b, &g);
        assert_eq!(g.stats.elements, elements, "{name}");
        assert_eq!(skin(&g.mesh), was_skin.unwrap_or(skin(&g.mesh)), "{name}: only points inside move");
        assert!(now.0 >= angle && now.1 >= MIN_SCALED_JACOBIAN && g.mesh.folded().is_none(), "{name}: {now:?}");
    }
}

/// One element right across a cone just under its tip, all four corners on the surface, has nothing inside to move: the round is asked again
/// at half the size there. (Kept folded to 0.0203, 0.0105 and 0.0995 before.)
#[test]
fn an_element_with_no_free_corner_is_meshed_again_smaller() {
    for (deg, h, q, grade) in [(65.0, 3.0, 3, 1.6), (65.0, 3.0, 4, 1.6), (69.0, 4.0, 3, 1.3)] {
        let b = cone(deg);
        let g = made(&b, h, q, grade);
        println!("cone {deg}: {}, {:?}", g.stats, g.log);
        verify("cone", &b, &g);
        assert!(g.mesh.folded().is_none() && g.stats.min_dihedral_deg >= BAND_DIHEDRAL_DEG && g.stats.rounds <= 4, "{}", g.stats);
        assert_eq!(g.log.iter().filter(|x| x.0 == "folded").count(), 1, "{:?}", g.log);
    }
}

/// ALL OR NOTHING: a cone of 65 degrees at 2 a quarter turn keeps an element at 5.17 degrees, over the road's floor. Four points round it move to make
/// room, it is no better, and all four go back to where they stood: the mesh is the one there was, to the bit.
#[test]
fn a_try_that_raises_nothing_leaves_no_trace() {
    let g = made(&cone(65.0), 4.0, 2, 1.3);
    println!("{}, digest {:#018x}", g.stats, digest(&g.mesh));
    assert!((g.stats.min_dihedral_deg - 5.171_654).abs() < 1e-5 && g.mesh.folded().is_none(), "{}", g.stats);
    assert_eq!(digest(&g.mesh), WITHOUT);
}
