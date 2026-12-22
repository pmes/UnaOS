// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VOLMESH-SHARP-KEYWAY (LEDGER SR1570): the general road takes an edge down to 60 degrees (was 90). THE CLOSING CASE: a
//! prism whose sweep edge meets at 80.41 degrees (a keyway's 4-wide wall on an r 12 shaft, 90 - asin(2 / 12)), in
//! uniform tension with rollers on three planes: the exact field is sigma_zz = F / A everywhere and the stretch F L / (E A)
//! (a T10 holds a linear displacement exactly: the solve's residual, 2.1e-9, is all that is left). And the keyed shaft itself (r 12, a
//! full-length keyway 4 wide, its floor 3.5 deep): meshed and solved in release, its elements, band and time printed.

mod bench;

use bench::{T, iso_fixture, name_where};
use fea_core::{Load, Study, Support, run};
use geom_core::{Arc2, Vec2, Vec3};
use sketch_core::{Edge, EntityId, Loop, Profile};
use std::f64::consts::{PI, TAU};
use std::time::Instant;
use volmesh_core::brep_core;
use volmesh_core::{Frame, MeshParams, SizeField, mesh_general};

const STUDY_GRADE: f64 = 1.6;
const E: f64 = 200_000.0;
/// The keyway wall's edge on the r 12 shaft: 90 - asin(2 / 12) degrees.
fn keyway_deg() -> f64 {
    90.0 - (2.0f64 / 12.0).asin().to_degrees()
}

fn poly(p: &[(f64, f64)]) -> Profile {
    let n = p.len();
    let edges = (0..n)
        .map(|i| Edge::Line { from: Vec2::new(p[i].0, p[i].1), to: Vec2::new(p[(i + 1) % n].0, p[(i + 1) % n].1), src: EntityId(i as u32) })
        .collect();
    let area = (0..n).map(|i| 0.5 * (p[i].0 * p[(i + 1) % n].1 - p[(i + 1) % n].0 * p[i].1)).sum();
    Profile { outer: Loop { edges, area }, holes: vec![] }
}

#[test]
fn a_prism_with_a_keyway_edge_is_stretched_exactly() {
    let d = keyway_deg().to_radians();
    let (l, f) = (20.0, 1000.0);
    let prof = poly(&[(0.0, 0.0), (40.0, 0.0), (40.0, 20.0), (20.0 / d.tan(), 20.0)]);
    let area = prof.outer.area;
    let b = brep_core::extrude(&prof, &Frame::WORLD, Vec3::Z, l, T).unwrap();
    let g = mesh_general(&b, &MeshParams { h: 5.0, max_elements: 400_000 }, &SizeField { per_quarter_turn: None, faces: vec![], grade: STUDY_GRADE }, T).unwrap();
    let m = &g.mesh;
    println!("keyway edge {:.2} degrees: {} T10, dihedral {:.2} .. {:.2}", keyway_deg(), m.tets.len(), g.stats.min_dihedral_deg, g.stats.max_dihedral_deg);
    assert!(g.stats.min_dihedral_deg >= 9.0, "the 9-degree band: {}", g.stats.min_dihedral_deg);
    let mat = iso_fixture();
    let mut s = Study::new(m, &mat, T);
    s.supports = vec![
        Support::Roller { face: name_where(m, |x| x.z == 0.0) },
        Support::Roller { face: name_where(m, |x| x.y == 0.0) },
        Support::Roller { face: name_where(m, |x| x.x == 40.0) },
    ];
    s.loads = vec![Load::Force { face: name_where(m, |x| x.z == l), total: Vec3::new(0.0, 0.0, f) }];
    let r = run(&s).unwrap();
    let sigma = f / area;
    let stretch = f * l / (E * area);
    let mut worst_s: f64 = 0.0;
    let mut worst_u: f64 = 0.0;
    for (i, p) in m.nodes.iter().enumerate() {
        worst_s = worst_s.max((r.nodal_stress[i][2] - sigma).abs() / sigma);
        worst_u = worst_u.max((r.displacement[i].z - stretch * p.z / l).abs() / stretch);
    }
    println!("sigma_zz F / A {sigma:.6} MPa: worst rel {worst_s:e}; u_z F z / (E A): worst rel {worst_u:e}");
    assert!(worst_s < PIN_EXACT && worst_u < PIN_EXACT, "{worst_s} {worst_u}");
}

/// A linear field held by T10: the solve's residual only (measured: stress 2.1e-9, displacement 5.3e-10 relative).
const PIN_EXACT: f64 = 1e-8;

/// The keyed shaft: r 12, 60 long, a keyway 4 wide (x -2 .. 2) whose floor is 3.5 under the top (y 8.5), full length;
/// one end fixed, 1 kN along the axis on the other. No closed form is claimed: elements, band and time are reported.
#[test]
#[ignore = "release: the keyed shaft at h 2 with 4 pieces per quarter turn"]
fn the_keyed_shaft_meshes_and_solves() {
    let arc = Arc2 { centre: Vec2::new(0.0, 0.0), radius: 12.0, start: 0.0, sweep: TAU };
    let disc = Profile { outer: Loop { edges: vec![Edge::Arc { arc, src: EntityId(0) }], area: PI * 144.0 }, holes: vec![] };
    let shaft = brep_core::extrude(&disc, &Frame::WORLD, Vec3::Z, 60.0, T).unwrap();
    let key = brep_core::extrude(&poly(&[(-2.0, 8.5), (2.0, 8.5), (2.0, 13.0), (-2.0, 13.0)]), &Frame::WORLD.moved(Vec3::new(0.0, 0.0, -1.0)), Vec3::Z, 62.0, T).unwrap();
    let b = brep_core::difference(&shaft, &key, T).unwrap();
    let t0 = Instant::now();
    let g = mesh_general(&b, &MeshParams { h: 2.0, max_elements: 2_000_000 }, &SizeField { per_quarter_turn: Some(4), faces: vec![], grade: STUDY_GRADE }, T).unwrap();
    let tm = t0.elapsed().as_secs_f64();
    let m = &g.mesh;
    let mat = iso_fixture();
    let mut s = Study::new(m, &mat, T);
    s.supports = vec![Support::Fixed { face: name_where(m, |x| x.z == 0.0) }];
    s.loads = vec![Load::Force { face: name_where(m, |x| x.z == 60.0), total: Vec3::new(0.0, 0.0, 1000.0) }];
    let t1 = Instant::now();
    let r = run(&s).unwrap();
    // The disc less the keyway: the integral of sqrt(144 - x^2) - 8.5 over x -2 .. 2.
    let area = 144.0 * PI - (2.0 * ((140.0f64).sqrt() + 72.0 * (1.0f64 / 6.0).asin()) - 34.0);
    let mid: Vec<usize> = (0..m.nodes.len()).filter(|&i| (m.nodes[i].z - 30.0).abs() < 1.0).collect();
    let szz = mid.iter().map(|&i| r.nodal_stress[i][2]).sum::<f64>() / mid.len() as f64;
    println!(
        "keyed shaft: {} T10, {} rounds, dihedral {:.2} .. {:.2}, mesh {tm:.1} s, solve {:.1} s; mean sigma_zz at mid-length {szz:.4} MPa against F / A {:.4} (A from the section)",
        m.tets.len(), g.stats.rounds, g.stats.min_dihedral_deg, g.stats.max_dihedral_deg, t1.elapsed().as_secs_f64(), 1000.0 / area
    );
    assert!(g.stats.min_dihedral_deg >= 9.0, "the 9-degree band: {}", g.stats.min_dihedral_deg);
}
