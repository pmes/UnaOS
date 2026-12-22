// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VOLMESH-LIP (LEDGER SR1565): a mesh whose surface settled by freezing its chains carries a study's answer. THE HAND
//! VALUE: a prism of any section pulled along its length, rollers on its end, its base and its back: sigma_xx = F / A
//! everywhere and the stretch F L / (E A) (a T10 holds a linear displacement exactly: only the solve's residual is left).
//! The part is an enclosure's lip on a straight wall, A = 10 x 2 + 2 x 8 + 1 x 3 = 39 mm2.

mod bench;

use bench::{T, iso_fixture, name_where};
use fea_core::{Load, Study, Support, run};
use geom_core::{Vec2, Vec3};
use sketch_core::{Edge, EntityId, Loop, Profile};
use volmesh_core::brep_core;
use volmesh_core::{Frame, GeneralOptions, MAX_RECONCILE, MeshParams, SizeField, mesh_general_watched};

const E: f64 = 200_000.0;
const AREA: f64 = 39.0;
/// The solve's residual only (measured: evidence sr1565.md).
const PIN_EXACT: f64 = 1e-7;

fn boxb(x0: f64, y0: f64, z0: f64, x1: f64, y1: f64, z1: f64) -> brep_core::Brep {
    let p = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)];
    let edges = (0..4).map(|i| Edge::Line { from: Vec2::new(p[i].0, p[i].1), to: Vec2::new(p[(i + 1) % 4].0, p[(i + 1) % 4].1), src: EntityId(i as u32) }).collect();
    let prof = Profile { outer: Loop { edges, area: (x1 - x0) * (y1 - y0) }, holes: vec![] };
    brep_core::extrude(&prof, &Frame::WORLD.moved(Vec3::new(0.0, 0.0, z0)), Vec3::Z, z1 - z0, T).unwrap()
}

fn pulled(l: f64, h: f64, cap: u32) {
    let wall = brep_core::union(&boxb(0.0, 0.0, 0.0, l, 10.0, 2.0), &boxb(0.0, 0.0, 2.0, l, 2.0, 10.0), T).unwrap();
    let b = brep_core::union(&wall, &boxb(0.0, 1.0, 10.0, l, 2.0, 13.0), T).unwrap();
    let t0 = std::time::Instant::now();
    let field = SizeField { per_quarter_turn: None, faces: vec![], grade: 1.6 };
    let opts = GeneralOptions { max_reconcile: cap, ..GeneralOptions::default() };
    let g = mesh_general_watched(&b, &MeshParams { h, max_elements: 2_000_000 }, &field, opts, T, &mut |_| true).unwrap();
    let (m, tm) = (&g.mesh, t0.elapsed().as_secs_f64());
    println!("lip wall {l}: {} T10, {} DOF, {} rounds, least dihedral {:.2}, frozen {}, mesh {tm:.1} s", m.tets.len(), 3 * m.nodes.len(), g.stats.rounds, g.stats.min_dihedral_deg, g.stats.frozen);
    // The forced wall's own surface froze; the long wall froze in round 1 only, and its finished round settled by itself.
    assert_eq!(g.stats.frozen > 0, cap < MAX_RECONCILE, "{}", g.stats);
    assert!(g.stats.min_dihedral_deg >= volmesh_core::BAND_DIHEDRAL_DEG);
    let mat = iso_fixture();
    let mut s = Study::new(m, &mat, T);
    s.supports = vec![
        Support::Roller { face: name_where(m, |x| x.x == 0.0) },
        Support::Roller { face: name_where(m, |x| x.z == 0.0) },
        Support::Roller { face: name_where(m, |x| x.y == 0.0) },
    ];
    let f = 1000.0;
    s.loads = vec![Load::Force { face: name_where(m, |x| x.x == l), total: Vec3::new(f, 0.0, 0.0) }];
    let t1 = std::time::Instant::now();
    let r = run(&s).unwrap();
    let (sigma, stretch) = (f / AREA, f * l / (E * AREA));
    let (mut ws, mut wu) = (0.0f64, 0.0f64);
    for (i, p) in m.nodes.iter().enumerate() {
        ws = ws.max((r.nodal_stress[i][0] - sigma).abs() / sigma);
        wu = wu.max((r.displacement[i].x - stretch * p.x / l).abs() / stretch);
    }
    println!("  solve {:.1} s: sigma_xx F / A {sigma:.6} MPa, worst rel {ws:e}; stretch F L / (E A) {stretch:.6} mm, worst rel {wu:e}", t1.elapsed().as_secs_f64());
    assert!(ws < PIN_EXACT && wu < PIN_EXACT, "{ws} {wu}");
}

/// Dev size, forced to freeze after 2 reconciliations.
#[test]
fn a_small_frozen_lip_wall_stretches_exactly() {
    pulled(10.0, 3.0, 2);
}

/// The 320 mm wall at the road's own cap (refused before SR1565).
#[test]
#[ignore = "release: the 320 mm lip wall meshed and solved, about 300k DOF"]
fn the_long_lip_wall_stretches_exactly() {
    pulled(320.0, 4.0, MAX_RECONCILE);
}
