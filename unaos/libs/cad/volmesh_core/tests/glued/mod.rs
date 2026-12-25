//! Every claim of a bonded mesh, checked (moved whole from tests/bonded.rs; NARROW-GAP, SR1678, checks by it too).
#![allow(dead_code)]

use crate::bodies::T;
use std::collections::{BTreeMap, BTreeSet};
use volmesh_core::brep_core::{Brep, Where, point_in_solid};
use volmesh_core::{BondedMesh, MeshParams, SizeField, Vec3, bonded_forecast, mesh_bonded, t10_volume};

pub fn field(q: Option<u32>) -> SizeField {
    SizeField { per_quarter_turn: q, faces: vec![], grade: 1.6 }
}

pub fn meshed(name: &str, bodies: &[&Brep], h: f64, q: Option<u32>) -> BondedMesh {
    let p = MeshParams { h, max_elements: 200_000 };
    let fc = bonded_forecast(bodies, &p, &field(q), T).unwrap_or_else(|e| panic!("{name}: {e}"));
    let m = mesh_bonded(bodies, &p, &field(q), T).unwrap_or_else(|e| panic!("{name}: {e}"));
    let n: usize = m.bodies.iter().map(|b| b.mesh.tets.len()).sum();
    println!(
        "{name}: {:?} elements, forecast {}, {} nodes, {} rounds, dihedral {:.2} .. {:.2}, log {:?}",
        m.bodies.iter().map(|b| b.mesh.tets.len()).collect::<Vec<_>>(), fc.elements, m.nodes, m.stats.rounds, m.stats.min_dihedral_deg, m.stats.max_dihedral_deg, m.log
    );
    assert_eq!(n as u32, m.stats.elements);
    // The range the forecast says, h 3 too (SR1617: the octree's halving there is counted, not guessed).
    assert!((fc.elements / 2..=2 * fc.elements).contains(&(n as u64)), "{name}: {n} made, forecast {}", fc.elements);
    check(name, bodies, &m);
    m
}

/// Every claim of a bonded mesh.
pub fn check(name: &str, bodies: &[&Brep], m: &BondedMesh) {
    // One node, one place, in the whole's numbering.
    let mut at: Vec<Option<Vec3>> = vec![None; m.nodes];
    for b in &m.bodies {
        for (&g, &x) in b.nodes.iter().zip(&b.mesh.nodes) {
            assert_eq!(*at[g as usize].get_or_insert(x), x, "{name}: node {g}");
        }
    }
    assert!(at.iter().all(|x| x.is_some()));
    let glued = |i: usize, j: usize| -> BTreeSet<Vec<u32>> {
        let b = &m.bodies[i];
        let ids: Vec<_> = b.glued.iter().filter(|g| g.1 == j).map(|g| g.0).collect();
        b.mesh.boundary.iter().filter(|t| ids.contains(&t.face)).map(|t| {
            let mut n: Vec<u32> = t.nodes.iter().map(|&k| b.nodes[k as usize]).collect();
            n.sort();
            n
        }).collect()
    };
    for (i, b) in m.bodies.iter().enumerate() {
        // Each element's middle is inside its own body.
        for t in &b.mesh.tets {
            // The curved element's own middle (its shape functions at a quarter each: -1/8 a corner, 1/4 a mid node): a flat
            // element on a chord has its corners' average inside the cylinder though the element is outside it.
            let c = (0..10).fold(Vec3::ZERO, |a, k| a + b.mesh.nodes[t[k] as usize] * if k < 4 { -0.125 } else { 0.25 });
            assert!(matches!(point_in_solid(bodies[i], c, T), Ok(Where::Inside)), "{name}: an element of body {i} at {c:?}");
        }
        // A flat element with two of its faces on ONE shared round face lies between the face and its chords, inside the
        // cylinder: it is the inner body's (general.rs `peel` hands it over).
        let mut two: BTreeMap<(u32, u64), usize> = BTreeMap::new();
        for t in b.mesh.boundary.iter().filter(|t| b.glued.iter().any(|g| g.0 == t.face)) {
            *two.entry((t.element, t.face.0)).or_default() += 1;
        }
        for (&(e, f), _) in two.iter().filter(|(_, n)| **n == 2) {
            let face = b.mesh.body.faces.iter().find(|x| x.id.0 == f).unwrap();
            if matches!(face.surface, volmesh_core::brep_core::Surface::Plane { .. }) {
                continue;
            }
            let c = (0..4).fold(Vec3::ZERO, |a, k| a + b.mesh.nodes[b.mesh.tets[e as usize][k] as usize]) / 4.0;
            assert!(matches!(point_in_solid(bodies[i], c, T), Ok(Where::Inside)), "{name}: a flat element on body {i}'s side of a round face at {c:?}");
        }
        // The body's own boundary is closed: each corner edge on two triangles, once each way.
        let mut e: BTreeMap<(u32, u32), i32> = BTreeMap::new();
        for t in &b.mesh.boundary {
            for k in 0..3 {
                let (p, q) = (t.nodes[k], t.nodes[(k + 1) % 3]);
                *e.entry((p.min(q), p.max(q))).or_default() += if p < q { 1 } else { -1 };
            }
            let tet = &b.mesh.tets[t.element as usize];
            assert!(t.nodes.iter().all(|n| tet.contains(n)), "{name}: a boundary triangle off its element");
            let f = b.mesh.body.faces.iter().find(|f| f.id == t.face).unwrap();
            assert!(t.nodes.iter().all(|&n| f.surface.distance(b.mesh.nodes[n as usize]) < 1e-6), "{name}: a triangle off its face");
        }
        assert!(e.values().all(|&x| x == 0), "{name}: body {i}'s boundary is not closed");
        assert_eq!(b.mesh.boundary.iter().map(|t| t.face).collect::<BTreeSet<_>>().len(), bodies[i].faces.len(), "{name}: every face carries triangles");
        for j in 0..m.bodies.len() {
            assert_eq!(glued(i, j), glued(j, i), "{name}: bodies {i} and {j} do not share one triangulation");
        }
    }
}

pub fn volume(m: &BondedMesh, b: usize) -> f64 {
    let x = &m.bodies[b].mesh;
    (0..x.tets.len()).map(|e| t10_volume(&x.element(e))).sum()
}

pub fn fills(name: &str, m: &BondedMesh, want: &[f64], rel: f64) {
    for (b, &w) in want.iter().enumerate() {
        let v = volume(m, b);
        println!("  {name} body {b}: {v} mm3 against {w}: {:.1e}", (v / w - 1.0).abs());
        assert!((v / w - 1.0).abs() < rel);
    }
}
