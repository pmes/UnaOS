// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VOLMESH-PLATE-Q2 (LEDGER SR1567): the meshes whose untangled vertices are lifted to the 9-degree band, solved: the
//! plate 40 x 30 x 10 minus r 5 and the r 5 pocket at 2 elements per quarter turn, the bar 10 x 10 x 30 minus r 2 at 4,
//! the L 80 mm long filleted r 1 inside. Each answer stands against the one the mesh gave before the lift and must move
//! by less than the mesh's own error reading (the patch gap at the peak). Without the lift's Jacobian floor the L 80's peak
//! went to 68.50 MPa (from 47.27; its gap 15.6 %): this test is what saw it. The shafts and the enclosure are the
//! documents' own studies: doc_core tests/lifted.rs.

mod bench;

use bench::{T, name_where};
use fea_core::{Load, Study, Support, run};
use geom_core::{Arc2, Vec2, Vec3};
use sketch_core::{Edge, EntityId, Loop, Profile};
use std::f64::consts::{PI, TAU};
use volmesh_core::brep_core::{self, Brep};
use volmesh_core::{Frame, MeshParams, SizeField, mesh_general};

fn poly(p: &[(f64, f64)]) -> Profile {
    let n = p.len();
    let edges = (0..n).map(|i| Edge::Line { from: Vec2::new(p[i].0, p[i].1), to: Vec2::new(p[(i + 1) % n].0, p[(i + 1) % n].1), src: EntityId(i as u32) }).collect();
    let area = (0..n).map(|i| 0.5 * (p[i].0 * p[(i + 1) % n].1 - p[(i + 1) % n].0 * p[i].1)).sum();
    Profile { outer: Loop { edges, area }, holes: vec![] }
}

fn up(p: &Profile, z0: f64, z1: f64) -> Brep {
    brep_core::extrude(p, &Frame::WORLD.moved(Vec3::new(0.0, 0.0, z0)), Vec3::Z, z1 - z0, T).unwrap()
}

fn cyl(x: f64, y: f64, r: f64, z0: f64, z1: f64) -> Brep {
    let arc = Arc2 { centre: Vec2::new(x, y), radius: r, start: 0.0, sweep: TAU };
    up(&Profile { outer: Loop { edges: vec![Edge::Arc { arc, src: EntityId(0) }], area: PI * r * r }, holes: vec![] }, z0, z1)
}

fn l_fillet() -> Brep {
    let b = up(&poly(&[(0.0, 0.0), (40.0, 0.0), (40.0, 2.0), (2.0, 2.0), (2.0, 20.0), (0.0, 20.0)]), 0.0, 80.0);
    let e = b.edges.iter().find(|e| e.name.role == brep_core::Role::Sweep && (b.vertices[e.v[0] as usize].p - Vec3::new(2.0, 2.0, 0.0)).mag() < 1e-9).unwrap().id;
    brep_core::fillet(&b, &[e], 1.0, T).unwrap()
}

/// (name, body, h, per quarter turn, grade, the held plane, the pulled plane, force, before: T10, energy, peak).
type Case = (&'static str, Brep, f64, u32, f64, fn(Vec3) -> bool, fn(Vec3) -> bool, Vec3, (usize, f64, f64));

fn cases() -> Vec<Case> {
    let block = |x: f64, y: f64, z: f64| up(&poly(&[(0.0, 0.0), (x, 0.0), (x, y), (0.0, y)]), 0.0, z);
    vec![
        ("plate minus r 5, q 2", brep_core::difference(&block(40.0, 30.0, 10.0), &cyl(20.0, 15.0, 5.0, -1.0, 11.0), T).unwrap(), 5.0, 2, 1.3, |x| x.x == 0.0, |x| x.x == 40.0, Vec3::new(30_000.0, 0.0, 0.0), BEFORE[0]),
        ("round pocket r 5, q 2", brep_core::difference(&block(40.0, 30.0, 10.0), &cyl(20.0, 15.0, 5.0, 4.0, 12.0), T).unwrap(), 5.0, 2, 1.3, |x| x.x == 0.0, |x| x.x == 40.0, Vec3::new(30_000.0, 0.0, 0.0), BEFORE[1]),
        ("bar minus r 2, q 4", brep_core::difference(&block(10.0, 10.0, 30.0), &cyl(5.0, 5.0, 2.0, -5.0, 35.0), T).unwrap(), 5.0, 4, 1.3, |x| x.z == 0.0, |x| x.z == 30.0, Vec3::new(1000.0, 0.0, 0.0), BEFORE[2]),
        ("L 80, q 2", l_fillet(), 4.0, 2, 1.6, |x| x.x == 40.0, |x| x.y == 20.0, Vec3::new(-100.0, 0.0, 0.0), BEFORE[3]),
    ]
}

/// Measured before the lift (de3e3961e, release): T10, energy N mm, peak nodal von Mises MPa.
const BEFORE: [(usize, f64, f64); 4] =
    [(2_894, 347.470007, 337.8657), (4_097, 312.727825, 303.4250), (50_923, 28.711064, 268.7197), (29_528, 6.533087, 47.2724)];

/// The most a peak or an energy moved, relative (measured 5.6e-4, the enclosure's peak), far inside every gap.
const PIN_MOVE: f64 = 1e-3;

#[test]
#[ignore = "release: four meshes solved, the largest 50,923 T10"]
fn a_lifted_mesh_gives_the_answer_it_gave() {
    for (name, b, h, q, grade, held, pulled, force, before) in cases() {
        let g = mesh_general(&b, &MeshParams { h, max_elements: 2_000_000 }, &SizeField { per_quarter_turn: Some(q), faces: vec![], grade }, T).unwrap();
        let m = &g.mesh;
        let lib = material_core::Library::builtin();
        let mut s = Study::new(m, lib.get("steel-s235").unwrap(), T);
        s.supports = vec![Support::Fixed { face: name_where(m, held) }];
        s.loads = vec![Load::Force { face: name_where(m, pulled), total: force }];
        let r = run(&s).unwrap();
        let gap = fea_core::peak::patch_gap(&s, &r);
        let (de, dp) = (r.energy / before.1 - 1.0, r.worst.von_mises / before.2 - 1.0);
        println!(
            "{name}: {} T10, least dihedral {:.2}; energy {:.6} N mm ({de:+.1e}), peak {:.4} MPa ({dp:+.1e}), patch gap {:.3} %",
            m.tets.len(), g.stats.min_dihedral_deg, r.energy, r.worst.von_mises, 100.0 * gap
        );
        assert_eq!(m.tets.len(), before.0, "{name}");
        assert!(dp.abs() < PIN_MOVE.min(gap) && de.abs() < PIN_MOVE.min(gap), "{name}: the answer moved past the mesh's own gap: {de} {dp} against {gap}");
    }
}
