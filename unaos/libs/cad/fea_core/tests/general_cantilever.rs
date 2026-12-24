// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGVOLGENERAL (LEDGER SR1341): the cantilever (SR1333's benchmark (a)) on BOTH volmesh_core roads, the same body and
//! the same h, side by side: the swept prism-split mesh and the general Delaunay mesh of the 10 x 10 x 100 box.
//!
//! Set-up and references are cantilever_study.rs's: E 200 GPa, nu 0.3, the root face z = 0 Fixed, 100 N along -y on the
//! tip face z = 100. Timoshenko tip deflection P L^3 / (3 E I) + P L / (k G A), k = 5/6 (Timoshenko & Gere, Mechanics of
//! Materials): 0.20156 mm; mid-span bending stress P (L - 50) c / I = 30 MPa on the outer fibre y = 10. The physical
//! bands are SR1333's: the T10 tip within 1 % of Timoshenko at the finest level, the mid-span stress within 2 %.

mod bench;

use bench::{T, face_mean, iso_fixture, mean, name_where, rect, timed};
use fea_core::{Load, Road, Study, Support, VolMesh};
use geom_core::Vec3;
use volmesh_core::{MeshParams, SizeField, Sweep, mesh_general, mesh_sweep};

const L: f64 = 100.0;
const H: f64 = 10.0;
const P: f64 = 100.0;

fn study_on(label: &str, m: &VolMesh, timo: f64, sigma: f64) -> (f64, f64, usize, usize, f64, f64) {
    let mat = iso_fixture();
    let root = name_where(m, |x| x.z == 0.0);
    let tip = name_where(m, |x| x.z == L);
    let mut s = Study::new(m, &mat, T);
    s.road = Road::Pcg;
    s.supports = vec![Support::Fixed { face: root.clone() }];
    s.loads = vec![Load::Force { face: tip.clone(), total: Vec3::new(0.0, -P, 0.0) }];
    let (r, ms) = timed(label, &s);
    let w = -face_mean(m, &tip, &r).y;
    let mids: Vec<usize> = (0..r.displacement.len()).filter(|&k| m.nodes[k].z == 50.0 && m.nodes[k].y == H).collect();
    assert!(!mids.is_empty(), "{label}: a node at z = 50 on y = 10");
    let szz = mean(&mids, |k| r.nodal_stress[k][2]);
    assert!(r.balance.force_rel <= fea_core::BALANCE_REL && r.balance.moment_rel <= fea_core::BALANCE_REL);
    println!(
        "| {label} | {} | {} | {:+.4} % | {:+.4} % | {:.4} | {:.0} |",
        r.cost.dofs, r.cost.bytes, 100.0 * (w / timo - 1.0), 100.0 * (szz / sigma - 1.0), r.estimate.relative.unwrap(), ms
    );
    (w / timo - 1.0, szz / sigma - 1.0, r.cost.dofs, r.cost.bytes, r.estimate.relative.unwrap(), ms)
}

#[test]
fn cantilever_on_both_roads_meets_timoshenko() {
    let (e, nu) = (200000.0, 0.3);
    let i = H * H * H * H / 12.0;
    let g = e / (2.0 * (1.0 + nu));
    let timo = P * L * L * L / (3.0 * e * i) + P * L / (5.0 / 6.0 * g * H * H);
    let sigma = P * (L - 50.0) * (H / 2.0) / i;
    let p = rect(H, H);
    let sw = Sweep::Extrude { profile: &p, frame: volmesh_core::Frame::WORLD, dir: Vec3::Z, length: L };
    let body = volmesh_core::brep_core::extrude(&p, &volmesh_core::Frame::WORLD, Vec3::Z, L, T).unwrap();
    println!("cantilever: Timoshenko {timo:.5} mm, mid-span sigma_zz {sigma:.3} MPa");
    println!("| mesh | DOF | bytes | tip / Timoshenko - 1 | mid-span / 30 - 1 | ZZ relative eta | ms |");
    let mut rows = Vec::new();
    for h in [5.0, 10.0 / 3.0] {
        let params = MeshParams { h, max_elements: 2_000_000 };
        let ms = mesh_sweep(&sw, &params, T).unwrap();
        let mg = mesh_general(&body, &params, &SizeField::new(), T).unwrap();
        println!("  h {h:.3}: swept dihedral {:.2} .. {:.2}; general dihedral {:.2} .. {:.2}", ms.stats().min_dihedral_deg, ms.stats().max_dihedral_deg, mg.stats.min_dihedral_deg, mg.stats.max_dihedral_deg);
        let a = study_on(&format!("swept h {h:.3}"), &ms.mesh, timo, sigma);
        let b = study_on(&format!("general h {h:.3}"), &mg.mesh, timo, sigma);
        rows.push((a, b));
    }
    let (sw_fine, gen_fine) = (rows[1].0, rows[1].1);
    for (label, x) in [("swept", sw_fine), ("general", gen_fine)] {
        let (tip, mid) = (x.0, x.1);
        println!("TARGET {label} finest: tip within 1 % {}, mid-span within 2 % {}", if tip.abs() <= 0.01 { "MET" } else { "MISS" }, if mid.abs() <= 0.02 { "MET" } else { "MISS" });
    }
    assert!(gen_fine.0.abs() <= 0.01 && gen_fine.1.abs() <= 0.02, "general road outside SR1333's bands: {:?}", gen_fine);
    for (k, &(_, b)) in rows.iter().enumerate() {
        assert!((b.0 - PIN_GENERAL[k].0).abs() <= 5e-4 && (b.1 - PIN_GENERAL[k].1).abs() <= 5e-4, "general h level {k}: {:?}", b);
    }
}

/// Measured (results.md): the general road's (tip / Timoshenko - 1, mid-span / 30 - 1) at h 5 and 10/3, pinned +/- 5e-4.
const PIN_GENERAL: [(f64, f64); 2] = [(-0.008560, 0.001297), (-0.007586, 0.001302)];
