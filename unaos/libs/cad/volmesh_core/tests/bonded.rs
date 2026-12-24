// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! VOLMESH-BONDED (SR1585): bodies glued where they touch, meshed as one: the shared face has one triangulation, every
//! element lies in its own body, each body's elements fill it, each body's boundary is whole under its own face Ids; and
//! what is not a bond is refused by name, in words.

mod bodies;
mod common;
use bodies::*;
use std::collections::{BTreeMap, BTreeSet};
use volmesh_core::brep_core::{Brep, difference, point_in_solid, Where};
use volmesh_core::{BondRefusal, BondedMesh, MeshParams, SizeField, Vec3, bonded_forecast, bonded_touching, mesh_bonded, t10_volume};

fn field(q: Option<u32>) -> SizeField {
    SizeField { per_quarter_turn: q, faces: vec![], grade: 1.6 }
}

fn meshed(name: &str, bodies: &[&Brep], h: f64, q: Option<u32>) -> BondedMesh {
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
fn check(name: &str, bodies: &[&Brep], m: &BondedMesh) {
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

fn volume(m: &BondedMesh, b: usize) -> f64 {
    let x = &m.bodies[b].mesh;
    (0..x.tets.len()).map(|e| t10_volume(&x.element(e))).sum()
}

fn fills(name: &str, m: &BondedMesh, want: &[f64], rel: f64) {
    for (b, &w) in want.iter().enumerate() {
        let v = volume(m, b);
        println!("  {name} body {b}: {v} mm3 against {w}: {:.1e}", (v / w - 1.0).abs());
        assert!((v / w - 1.0).abs() < rel);
    }
}

#[test]
fn flat_faces_glue_and_each_body_is_filled_exactly() {
    let (a, b) = (boxb(0., 0., 0., 10., 10., 25.), boxb(0., 0., 25., 10., 10., 50.));
    for h in [5.0, 4.0, 3.0] {
        fills("bars", &meshed(&format!("bars h {h}"), &[&a, &b], h, None), &[2500.0, 2500.0], 1e-9);
    }
    // Three layers, the middle one glued on both sides; the thin strip.
    let l = [boxb(0., 0., 0., 12., 4., 1.), boxb(0., 0., 1., 12., 4., 2.), boxb(0., 0., 2., 12., 4., 4.)];
    let m = meshed("three layers", &[&l[0], &l[1], &l[2]], 1.0, None);
    fills("layers", &m, &[48.0, 48.0, 96.0], 1e-9);
    assert_eq!(m.bodies[1].glued.iter().map(|g| g.1).collect::<Vec<_>>(), [0, 2]);
    // An insert in a blind pocket: five faces glued, one free.
    let big = boxb(0., 0., 0., 20., 20., 10.);
    let plug = boxb(6., 6., 4., 14., 14., 10.);
    let plate = difference(&big, &plug, T).unwrap();
    let m = meshed("blind insert", &[&plate, &plug], 4.0, None);
    fills("insert", &m, &[4000.0 - 384.0, 384.0], 1e-9);
    assert_eq!(m.bodies[1].glued.len(), 5);
}

#[test]
fn round_faces_glue_and_the_whole_is_filled_exactly() {
    let (plate, pin) = (plate_hole(), cyl(20., 15., 5., 0., 10.));
    for q in [2, 4] {
        let m = meshed(&format!("pin in a plate, {q} a quarter"), &[&plate, &pin], 4.0, Some(q));
        let pi = std::f64::consts::PI;
        // Each body to the quadratic edge's own error on the circle; what one gains the other loses, exactly.
        fills("pin", &m, &[12000.0 - 250.0 * pi, 250.0 * pi], if q == 2 { 2e-2 } else { 1e-3 });
        assert!(((volume(&m, 0) + volume(&m, 1)) / 12000.0 - 1.0).abs() < 1e-9);
    }
    // A mesh where one flat element is handed across the round face.
    let m = meshed("pin, h 3.5", &[&plate, &pin], 3.5, Some(2));
    assert_eq!(m.stats.peeled, 1);
    // A sleeve on a shaft.
    let shaft = cyl(0., 0., 10., 0., 8.);
    let sleeve = difference(&cyl(0., 0., 14., 0., 8.), &cyl(0., 0., 10., -1., 9.), T).unwrap();
    let m = meshed("sleeve on a shaft", &[&shaft, &sleeve], 4.0, Some(4));
    let one = volume(&m, 0) + volume(&m, 1);
    println!("  the two together {one} against {}", 196.0 * 8.0 * std::f64::consts::PI);
    assert!((one / (196.0 * 8.0 * std::f64::consts::PI) - 1.0).abs() < 1e-3);
}

fn refused(bodies: &[&Brep]) -> BondRefusal {
    let e = mesh_bonded(bodies, &MeshParams { h: 4.0, max_elements: 100_000 }, &field(Some(4)), T).unwrap_err();
    println!("{e}");
    e
}

/// MESH-SLOPE (LEDGER SR1849): two bodies that share a sloping face. Three faces meet at its edge, and under 70 degrees none was given the mirrored row
/// (src/mirror.rs): of 30 such meshes eight ran on without end, one at (10, 10) to (14, 20) past 60,000 elements.
#[test]
fn a_sloping_shared_face_settles() {
    for (x0, x1) in [(10.0, 14.0), (10.0, 20.0), (10.0, 17.3), (10.0, 18.0), (10.0, 12.0)] {
        let left = extrude(&poly(&[(0.0, 10.0), (x0, 10.0), (x1, 20.0), (0.0, 20.0)]), 0.0, 10.0);
        let right = extrude(&poly(&[(x0, 10.0), (30.0, 10.0), (30.0, 20.0), (x1, 20.0)]), 0.0, 10.0);
        for h in [5.0, 4.0, 3.0] {
            let name = format!("shared from {x0} to {x1}, h {h}");
            let m = meshed(&name, &[&left, &right], h, None);
            check(&name, &[&left, &right], &m);
            let half = 50.0 * (x0 + x1);
            fills(&name, &m, &[half, 3000.0 - half], 1e-12);
            assert!(m.stats.rounds <= 2 && m.stats.min_dihedral_deg >= volmesh_core::BAND_DIHEDRAL_DEG, "{name}: {}", m.stats);
        }
    }
}

/// MESH-HOLLOW (LEDGER SR1845): two parts that close a hollow between them: a box and its lid, each with a pocket, and a round cup and
/// its cover. Refused `Undecidable` before; the hollow is in neither.
#[test]
fn a_hollow_closed_between_two_bodies_is_left_empty() {
    let low = difference(&boxb(0., 0., 0., 20., 20., 10.), &boxb(5., 5., 5., 15., 15., 11.), T).unwrap();
    let lid = difference(&boxb(0., 0., 10., 20., 20., 14.), &boxb(5., 5., 9., 15., 15., 12.), T).unwrap();
    let m = meshed("a box and its lid", &[&low, &lid], 5.0, None);
    check("a box and its lid", &[&low, &lid], &m);
    fills("a box and its lid", &m, &[3500.0, 1400.0], 1e-12);
    let cup = |z0: f64, z1: f64, a: f64, b: f64| difference(&cyl(0., 0., 10., z0, z1), &cyl(0., 0., 6., a, b), T).unwrap();
    let (cup, cover) = (cup(0., 12., 4., 13.), cup(12., 20., 11., 16.));
    let m = meshed("a round cup and its cover", &[&cup, &cover], 4.0, Some(3));
    check("a round cup and its cover", &[&cup, &cover], &m);
    let pi = std::f64::consts::PI;
    fills("a round cup and its cover", &m, &[(1200.0 - 288.0) * pi, (800.0 - 144.0) * pi], 1e-3);
}

/// RING-TOUCH (LEDGER SR1717): two plain rings fitted into each other are one touch, whatever their radii. Their flat ends share only a
/// circle; an outer ring twice the shared radius was refused as touching on part of them, a triangle's middle falling on that circle.
#[test]
fn rings_fitted_into_each_other_are_one_touch_at_every_ratio() {
    let ring = |inside: f64, outside: f64| difference(&cyl(0.0, 0.0, outside, 0.0, 14.0), &cyl(0.0, 0.0, inside, -1.0, 15.0), T).unwrap();
    for r in [8.0f64, 10.0] {
        let a = ring(0.5 * r, r);
        for k in (0..=60).map(|k| 1.5 + 0.025 * k as f64).chain([1.999, 1.9999999, 2.0000001, 2.001]) {
            let t = bonded_touching(&[&a, &ring(r, r * k)], T).unwrap_or_else(|e| panic!("shared radius {r}, ratio {k}: {e}"));
            assert_eq!(t.len(), 1, "shared radius {r}, ratio {k}: {t:?}");
        }
    }
    // The same rings, the outer one standing on the inner one's end by 1 mm all round: that IS part of a face.
    let on = |z: f64| difference(&cyl(0.0, 0.0, 16.0, z, z + 14.0), &cyl(0.0, 0.0, 7.0, z - 1.0, z + 15.0), T).unwrap();
    assert!(matches!(bonded_touching(&[&ring(4.0, 8.0), &on(14.0)], T), Err(BondRefusal::PartContact { bodies: [0, 1], .. })));
    // Long bars laid across each other near one end: no triangle's middle lies in the 1 mm square they share.
    let (x, y) = (boxb(0.0, 0.0, 0.0, 200.0, 1.0, 1.0), boxb(3.0, -4.0, 1.0, 4.0, 196.0, 2.0));
    assert!(matches!(bonded_touching(&[&x, &y], T), Err(BondRefusal::PartContact { bodies: [0, 1], .. })));
}

#[test]
fn what_is_no_bond_is_refused_in_words() {
    let a = boxb(0., 0., 0., 10., 10., 25.);
    let over = refused(&[&a, &boxb(0., 0., 20., 10., 10., 50.)]);
    assert!(matches!(over, BondRefusal::Overlap { bodies: [0, 1], volume } if (volume - 500.0).abs() < 1e-6), "{over:?}");
    assert!(format!("{over}").contains("500.0000 mm3"));
    // A gap; an edge in common; a corner in common.
    for b in [boxb(0., 0., 30., 10., 10., 50.), boxb(10., 0., 25., 20., 10., 50.), boxb(10., 10., 25., 20., 20., 50.)] {
        assert!(matches!(refused(&[&a, &b]), BondRefusal::Apart { body: 1 }));
    }
    // Part of a face: smaller, shifted, a thin foot far smaller than an element.
    for b in [boxb(2., 2., 25., 8., 8., 50.), boxb(5., 0., 25., 15., 10., 50.), boxb(4.9, 4.9, 25., 5.1, 5.1, 26.)] {
        assert!(matches!(refused(&[&a, &b]), BondRefusal::PartContact { bodies: [0, 1], .. }));
    }
    // A pin longer than its hole; a pin whose circle starts elsewhere.
    let plate = plate_hole();
    assert!(matches!(refused(&[&plate, &cyl(20., 15., 5., 0., 14.)]), BondRefusal::PartContact { .. }));
    let turned = extrude(&disc(20., 15., 5., std::f64::consts::FRAC_PI_4), 0., 10.);
    let e = refused(&[&plate, &turned]);
    assert!(matches!(e, BondRefusal::TurnedSeam { degrees, .. } if (degrees - 45.0).abs() < 1e-6), "{e:?}");
    // A pin smaller than its hole touches nothing.
    assert!(matches!(refused(&[&plate, &cyl(20., 15., 4., 0., 10.)]), BondRefusal::Apart { body: 1 }));
    assert!(matches!(refused(&[&a]), BondRefusal::One));
    let mut f = field(None);
    f.faces.push(volmesh_core::FaceSize { face: a.face_ref(0).unwrap(), h: 1.0 });
    let b = boxb(0., 0., 25., 10., 10., 50.);
    assert!(matches!(mesh_bonded(&[&a, &b], &MeshParams { h: 4.0, max_elements: 10_000 }, &f, T), Err(BondRefusal::Mesh(_))));
}

/// FACE-CONTACT-KEY (SR1658): which faces two bodies share, before any mesh: by both bodies' own Ids, the bodies in the order
/// given whichever way they are given; and `Glue`'s refusal.
#[test]
fn the_shared_face_is_named_on_both_bodies() {
    let (low, top) = (boxb(0.0, 0.0, 0.0, 10.0, 10.0, 25.0), boxb(0.0, 0.0, 25.0, 10.0, 10.0, 50.0));
    let at25 = |b: &Brep| -> volmesh_core::Id {
        let flat: Vec<_> = (0..b.faces.len() as u32)
            .filter(|&k| b.face_loops(k).flat_map(|l| b.loops[l as usize].coedges.iter()).all(|&c| b.edges[b.coedges[c as usize].edge as usize].v.iter().all(|&v| b.vertices[v as usize].p.z == 25.0)))
            .map(|k| b.faces[k as usize].id)
            .collect();
        assert_eq!(flat.len(), 1);
        flat[0]
    };
    let (a, b) = (at25(&low), at25(&top));
    assert_ne!(a, b, "its two Ids differ, so the order is seen");
    assert_eq!(bonded_touching(&[&low, &top], T).unwrap(), [([0, 1], [a, b])]);
    assert_eq!(bonded_touching(&[&top, &low], T).unwrap(), [([0, 1], [b, a])]);
    let into = boxb(0.0, 0.0, 20.0, 10.0, 10.0, 50.0);
    let e = bonded_touching(&[&low, &into], T).unwrap_err();
    assert!(matches!(e, BondRefusal::Overlap { bodies: [0, 1], volume } if (volume - 500.0).abs() < 1e-6), "{e:?}");
}
