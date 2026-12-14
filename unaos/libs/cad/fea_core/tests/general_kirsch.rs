// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGVOLGENERAL (LEDGER SR1341): the plate with a hole on BOTH volmesh_core roads, the same geometry and the same size
//! field: the swept graded mesh of the quarter-plate profile, and the general mesh of the SAME quarter plate made by
//! BOOLEANS (the 200 x 200 plate minus a cutter r 10 whose seam is at 45 degrees, intersected with the first quadrant:
//! a seam on a clip plane refuses "vertex on face" in brep_core at this base).
//!
//! Thickness 5 (a mid-plane roller: a 10 mm plate), not SR1336's 2: an isotropic tetrahedral mesh needs elements no
//! thicker than the wall, and the general road's 2 mm plate is 15,005 T10 (about 85,000 DOF, results.md), past what a
//! test may solve in the dev profile within the seat's 120 s. Set-up otherwise kirsch_graded.rs's: rollers on x = 0, y
//! = 0, z = 0, a total force sigma x 100 x t along +x on x = 100, sigma = 100 MPa; Kt = the mean sigma_xx over the nodes
//! on the hole's edge at (0, 10), every z (the through-thickness mean: the generalized plane stress value). References:
//! Kirsch (1898) Kt = 3; Heywood's finite-width fit, gross 3.0322 at d / W 0.1 (Pilkey & Pilkey, Peterson's Stress
//! Concentration Factors, 3rd ed. 2008, ch. 4). The physical band is SR1333 / SR1336's: within 3 % of Heywood.

mod bench;

use std::f64::consts::FRAC_PI_4;

use bench::{T, iso_fixture, mean, name_where, quarter_plate, timed};
use fea_core::{Load, Road, Study, Support, VolMesh};
use geom_core::{Vec2, Vec3};
use volmesh_core::brep_core;
use volmesh_core::{MeshParams, SizeField, Sweep, mesh_general, mesh_sweep_sized};

const SIGMA: f64 = 100.0;
const TH: f64 = 5.0;

fn boxb(x0: f64, y0: f64, z0: f64, x1: f64, y1: f64, z1: f64) -> brep_core::Brep {
    let p = bench::rect(x1 - x0, y1 - y0);
    brep_core::extrude(&p, &volmesh_core::Frame::WORLD.moved(Vec3::new(x0, y0, z0)), Vec3::Z, z1 - z0, T).unwrap()
}

/// brep_core names a face by its place in its own operation (`Side(loop, edge)`, `CapStart`, ...) and a boolean keeps
/// the operands' Names, so two boxes extruded from one rectangle give two faces each Name (measured at this base: the
/// x = 40 end of one box and the x = 10 side of the other are both `Extrude Side(0, 1)`). A study addresses a face by
/// Name, so each operand's face Names are tagged `a += 100 k` before the boolean (operand k), making the faces the
/// study loads and holds one face each.
fn tagged(mut b: brep_core::Brep, k: u32) -> brep_core::Brep {
    for f in &mut b.faces {
        f.name.a += 100 * k;
    }
    b
}

fn kirsch_body() -> brep_core::Brep {
    let arc = geom_core::Arc2 { centre: Vec2::new(0.0, 0.0), radius: 10.0, start: FRAC_PI_4, sweep: std::f64::consts::TAU };
    let disc = sketch_core::Profile {
        outer: sketch_core::Loop { edges: vec![sketch_core::Edge::Arc { arc, src: sketch_core::EntityId(0) }], area: 100.0 * std::f64::consts::PI },
        holes: vec![],
    };
    let cutter = tagged(brep_core::extrude(&disc, &volmesh_core::Frame::WORLD.moved(Vec3::new(0.0, 0.0, -1.0)), Vec3::Z, TH + 2.0, T).unwrap(), 1);
    let holed = brep_core::difference(&boxb(-100.0, -100.0, 0.0, 100.0, 100.0, TH), &cutter, T).unwrap();
    brep_core::intersection(&holed, &tagged(boxb(0.0, 0.0, -1.0, 150.0, 150.0, TH + 1.0), 2), T).unwrap()
}

fn kt(label: &str, m: &VolMesh, heywood: f64) -> (f64, usize, usize, f64, f64) {
    let mat = iso_fixture();
    let mut s = Study::new(m, &mat, T);
    s.road = Road::Pcg;
    s.supports = vec![
        Support::Roller { face: name_where(m, |x| x.x.abs() <= 1e-9) },
        Support::Roller { face: name_where(m, |x| x.y.abs() <= 1e-9) },
        Support::Roller { face: name_where(m, |x| x.z.abs() <= 1e-9) },
    ];
    s.loads = vec![Load::Force { face: name_where(m, |x| (x.x - 100.0).abs() <= 1e-9), total: Vec3::new(SIGMA * 100.0 * TH, 0.0, 0.0) }];
    let (r, ms) = timed(label, &s);
    let edge: Vec<usize> = (0..r.displacement.len()).filter(|&k| m.nodes[k].x.abs() <= 1e-9 && (m.nodes[k].y - 10.0).abs() <= 1e-9).collect();
    assert!(edge.len() >= 3, "{label}: nodes on the hole edge at (0, 10)");
    let k = mean(&edge, |n| r.nodal_stress[n][0]) / SIGMA;
    let w = r.worst.point;
    println!(
        "| {label} | {} | {} | {:.4} | {:+.3} % | {:.4} | ({:.2}, {:.2}, {:.2}) {} | {:.0} |",
        r.cost.dofs, r.cost.bytes, k, 100.0 * (k / heywood - 1.0), r.estimate.relative, w.x, w.y, w.z, r.worst.on_support, ms
    );
    (k, r.cost.dofs, r.cost.bytes, r.estimate.relative, ms)
}

#[test]
fn kirsch_on_both_roads_meets_heywood() {
    let dw: f64 = 0.1;
    let heywood = (2.0 + (1.0 - dw).powi(3)) / (1.0 - dw);
    let p = quarter_plate();
    let sw = Sweep::Extrude { profile: &p, frame: volmesh_core::Frame::WORLD, dir: Vec3::Z, length: TH };
    let body = kirsch_body();
    let v = brep_core::properties(&body, T).unwrap().volume;
    assert!(((v - TH * (1e4 - 25.0 * std::f64::consts::PI)) / v).abs() < 1e-12, "the boolean quarter plate's volume {v}");
    println!("Kirsch 3, Heywood gross {heywood:.4}; thickness {TH} (mid-plane roller)");
    println!("| mesh | DOF | bytes | Kt | Kt / Heywood - 1 | ZZ relative eta | worst point, on_support | ms |");
    let mut rows = Vec::new();
    for n in [4u32, 8] {
        let f = SizeField { per_quarter_turn: Some(n), faces: vec![], grade: 1.3 };
        let params = MeshParams { h: 10.0, max_elements: 2_000_000 };
        let ms = mesh_sweep_sized(&sw, &params, &f, T).unwrap();
        let mg = mesh_general(&body, &params, &f, T).unwrap();
        println!("  n {n}: swept {} T10 dihedral {:.2} .. {:.2}; general {} T10 dihedral {:.2} .. {:.2}", ms.stats().elements, ms.stats().min_dihedral_deg, ms.stats().max_dihedral_deg, mg.stats.elements, mg.stats.min_dihedral_deg, mg.stats.max_dihedral_deg);
        let a = kt(&format!("swept n {n}"), &ms.mesh, heywood);
        let b = kt(&format!("general n {n}"), &mg.mesh, heywood);
        rows.push((n, a, b));
    }
    for (n, a, b) in &rows {
        println!(
            "TARGET n {n}: swept {:+.3} % {}, general {:+.3} % {} (3 % of Heywood); DOF ratio general / swept {:.2}, bytes ratio {:.2}",
            100.0 * (a.0 / heywood - 1.0), if (a.0 / heywood - 1.0).abs() <= 0.03 { "MET" } else { "MISS" },
            100.0 * (b.0 / heywood - 1.0), if (b.0 / heywood - 1.0).abs() <= 0.03 { "MET" } else { "MISS" },
            b.1 as f64 / a.1 as f64, b.2 as f64 / a.2 as f64
        );
    }
    let fine = rows[1].2 .0;
    assert!((fine / heywood - 1.0).abs() <= 0.03, "general road outside the 3 % band: Kt {fine}");
    for (k, (_, _, b)) in rows.iter().enumerate() {
        assert!((b.0 - PIN_KT[k]).abs() <= 1e-3, "general n level {k}: Kt {} vs pinned {}", b.0, PIN_KT[k]);
    }
}

/// Measured (results.md): the general road's Kt at n 4 and 8, pinned +/- 1e-3.
const PIN_KT: [f64; 2] = [3.0741, 3.0874];
