// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VOLMESH-THIN (LEDGER SR1539): thin walls studied on the general road, against their closed forms, with the error of
//! the element stated.
//!
//! The element is the 10-node (quadratic) tetrahedron, T10, the one every study uses. A linear tetrahedron locks in thin
//! bending (its strain is constant, so a wall one element thick cannot bend); a T10's strain is linear, so a wall one T10
//! thick carries a linear bending strain exactly. Measured here: at one element size per thickness the strip's tip is
//! within half a percent of plate theory.
//!
//! 1. THE THIN STRIP (plate theory): a cantilever 40 x 8 x 2 (L / t 20), x = 0 Fixed, Rollers on y = 0 and y = 8 (plane
//!    strain: a strip of a wide plate), 10 N down on x = 40. Cylindrical bending of a plate: w = P L^3 / (3 D b) with
//!    D = E t^3 / 12 (1 - nu^2), plus Timoshenko's shear P L / (k G b t), k = 5/6; the root's clamp is not a beam's, so the
//!    reference itself carries an error of order (t / L)^2. The mid-span bending stress sigma_xx = 6 M / (b t^2) on the
//!    top face, M = P L / 2.
//! 2. THE ROUND TUBE in torsion: r_o 20, r_i 18 (t 2, r / t 10), L 20, z = 0 Fixed, a couple T about z on z = 20 (the
//!    least-squares traction is Saint-Venant's own, linear in r). Exact (Saint-Venant): twist T L / (G J), J = pi / 2
//!    (r_o^4 - r_i^4); tau = T r / J, von Mises sqrt 3 tau. Bredt's thin-wall form beside it: tau = T / (2 A_m t),
//!    A_m = pi r_m^2, twist T L (2 pi r_m / t) / (4 A_m^2 G): 4.7 % under the exact OUTER tau (Bredt's is the
//!    wall's mean), 0.28 % over the twist. Measured: the study's twist and outer tau within 0.01 % of Saint-Venant.

mod bench;

use bench::{T, iso_fixture, name_where};
use fea_core::{Load, Study, StudyResult, Support, VolMesh, run};
use geom_core::{Arc2, Vec2, Vec3};
use sketch_core::{Edge, EntityId, Loop, Profile};
use std::f64::consts::{PI, TAU};
use std::time::Instant;
use volmesh_core::brep_core;
use volmesh_core::{Frame, MeshParams, SizeField, mesh_general};

/// The study's grade on the general road (doc_core `STUDY_GENERAL_GRADE`).
const STUDY_GRADE: f64 = 1.6;
const E: f64 = 200_000.0;
const NU: f64 = 0.3;

fn boxb(x0: f64, y0: f64, z0: f64, x1: f64, y1: f64, z1: f64) -> brep_core::Brep {
    let p = bench::rect(x1 - x0, y1 - y0);
    brep_core::extrude(&p, &Frame::WORLD.moved(Vec3::new(x0, y0, z0)), Vec3::Z, z1 - z0, T).unwrap()
}

fn cyl(r: f64, z0: f64, z1: f64) -> brep_core::Brep {
    let arc = Arc2 { centre: Vec2::new(0.0, 0.0), radius: r, start: 0.0, sweep: TAU };
    let p = Profile { outer: Loop { edges: vec![Edge::Arc { arc, src: EntityId(0) }], area: PI * r * r }, holes: vec![] };
    brep_core::extrude(&p, &Frame::WORLD.moved(Vec3::new(0.0, 0.0, z0)), Vec3::Z, z1 - z0, T).unwrap()
}

/// The nodes (corners and mid) of the boundary triangles all of whose corners satisfy `on`.
fn nodes_on(m: &VolMesh, on: impl Fn(Vec3) -> bool) -> Vec<usize> {
    let mut v: Vec<usize> =
        m.boundary.iter().filter(|b| b.nodes[..3].iter().all(|&i| on(m.nodes[i as usize]))).flat_map(|b| b.nodes.iter().map(|&i| i as usize)).collect();
    v.sort_unstable();
    v.dedup();
    v
}

/// The strip at element size `h`: (T10, tip, the closed-form tip, mid-span sigma_xx, its closed form).
fn strip(h: f64) -> (usize, f64, f64, f64, f64) {
    let (l, b, t, p) = (40.0, 8.0, 2.0, 10.0);
    let g = mesh_general(&boxb(0.0, 0.0, 0.0, l, b, t), &MeshParams { h, max_elements: 400_000 }, &SizeField { per_quarter_turn: None, faces: vec![], grade: STUDY_GRADE }, T).unwrap();
    let m = &g.mesh;
    let mat = iso_fixture();
    let mut s = Study::new(m, &mat, T);
    s.supports = vec![
        Support::Fixed { face: name_where(m, |x| x.x == 0.0) },
        Support::Roller { face: name_where(m, |x| x.y == 0.0) },
        Support::Roller { face: name_where(m, |x| x.y == b) },
    ];
    s.loads = vec![Load::Force { face: name_where(m, |x| x.x == l), total: Vec3::new(0.0, 0.0, -p) }];
    let r: StudyResult = run(&s).unwrap();
    let tip_nodes = nodes_on(m, |x| x.x == l);
    let tip = -tip_nodes.iter().map(|&i| r.displacement[i].z).sum::<f64>() / tip_nodes.len() as f64;
    let d = E * t * t * t / (12.0 * (1.0 - NU * NU));
    let g_mod = E / (2.0 * (1.0 + NU));
    let w = p * l * l * l / (3.0 * d * b) + p * l / (5.0 / 6.0 * g_mod * b * t);
    // sigma_xx on the top face within h / 2 of mid-span (linear in x: the band's mean is its value at x = 20).
    let mid: Vec<usize> = nodes_on(m, |x| x.z == t).into_iter().filter(|&i| (m.nodes[i].x - 0.5 * l).abs() <= 0.5 * h).collect();
    let sxx = mid.iter().map(|&i| r.nodal_stress[i][0]).sum::<f64>() / mid.len() as f64;
    let sigma = 6.0 * (p * 0.5 * l) / (b * t * t);
    (m.tets.len(), tip, w, sxx, sigma)
}

/// Measured (dev and release alike): at h = t the tip -0.451 % of the reference, the mid-span stress +0.195 %.
const PIN_TIP_REL: f64 = -0.00451;

#[test]
fn a_thin_strip_bends_as_plate_theory_says() {
    let t0 = Instant::now();
    let (n, tip, w, sxx, sigma) = strip(2.0);
    let (a, bb) = (tip / w - 1.0, sxx / sigma - 1.0);
    println!("strip h = t: {n} T10; tip {tip:.6e} mm vs {w:.6e} ({:+.3} %); mid-span sigma_xx {sxx:.4} MPa vs {sigma:.4} ({:+.3} %); {:.1} s", 100.0 * a, 100.0 * bb, t0.elapsed().as_secs_f64());
    assert!(a.abs() <= 0.01, "the tip within 1 % of plate theory: {a}");
    assert!((a - PIN_TIP_REL).abs() <= 2e-4, "the tip's gap pinned: {a}");
    assert!(bb.abs() <= 0.03, "mid-span stress within 3 %: {bb}");
}

/// Release only (`--ignored`): the strip at h = t / 2 and t / 3, the gap closing (measured -0.24 % and -0.21 %).
#[test]
#[ignore]
fn a_thin_strip_converges_toward_plate_theory() {
    let mut last = f64::INFINITY;
    for k in [1.0, 2.0, 3.0] {
        let (n, tip, w, sxx, sigma) = strip(2.0 / k);
        let a = tip / w - 1.0;
        println!("strip h = t / {k}: {n} T10; tip {:+.3} %; sigma_xx {:+.3} %", 100.0 * a, 100.0 * (sxx / sigma - 1.0));
        assert!(a.abs() < last.abs(), "the gap closes as h falls");
        last = a;
    }
}

#[test]
fn a_thin_round_tube_twists_as_saint_venant_says() {
    let (ro, ri, l, torque) = (20.0, 18.0, 20.0, 1.0e5);
    let body = brep_core::difference(&cyl(ro, 0.0, l), &cyl(ri, -1.0, l + 1.0), T).unwrap();
    let t0 = Instant::now();
    let g = mesh_general(&body, &MeshParams { h: 2.0, max_elements: 400_000 }, &SizeField { per_quarter_turn: Some(4), faces: vec![], grade: STUDY_GRADE }, T).unwrap();
    let m = &g.mesh;
    let mat = iso_fixture();
    let mut s = Study::new(m, &mat, T);
    s.supports = vec![Support::Fixed { face: name_where(m, |x| x.z == 0.0) }];
    s.loads = vec![Load::Moment { face: name_where(m, |x| x.z == l), moment: Vec3::new(0.0, 0.0, torque) }];
    let r = run(&s).unwrap();
    let end = nodes_on(m, |x| x.z == l);
    let twist = end.iter().map(|&i| {
        let (p, u) = (m.nodes[i], r.displacement[i]);
        (p.x * u.y - p.y * u.x) / (p.x * p.x + p.y * p.y)
    }).sum::<f64>() / end.len() as f64;
    let gm = E / (2.0 * (1.0 + NU));
    let j = 0.5 * PI * (ro.powi(4) - ri.powi(4));
    let exact = torque * l / (gm * j);
    let rm = 0.5 * (ro + ri);
    let am = PI * rm * rm;
    let bredt = torque * l * (TAU * rm / (ro - ri)) / (4.0 * am * am * gm);
    // tau on the outer wall at mid-length, from the nodal stress: von Mises / sqrt 3 (pure shear).
    let mid: Vec<usize> = nodes_on(m, |x| (x.x.hypot(x.y) - ro).abs() <= 1e-9).into_iter().filter(|&i| (m.nodes[i].z - 0.5 * l).abs() <= 2.0).collect();
    let tau = mid.iter().map(|&i| r.nodal_von_mises[i]).sum::<f64>() / mid.len() as f64 / 3f64.sqrt();
    let tau_exact = torque * ro / j;
    let tau_bredt = torque / (2.0 * am * (ro - ri));
    println!(
        "tube r {ro}/{ri} L {l}: {} T10 ({} rounds); twist {twist:.6e} rad vs Saint-Venant {exact:.6e} ({:+.3} %), Bredt {bredt:.6e} ({:+.3} %); outer tau {tau:.4} MPa vs {tau_exact:.4} ({:+.3} %), Bredt {tau_bredt:.4} ({:+.3} %); {:.1} s",
        m.tets.len(), g.stats.rounds, 100.0 * (twist / exact - 1.0), 100.0 * (bredt / exact - 1.0), 100.0 * (tau / tau_exact - 1.0), 100.0 * (tau_bredt / tau_exact - 1.0), t0.elapsed().as_secs_f64()
    );
    assert!((twist / exact - 1.0).abs() <= 1e-3, "twist within 0.1 % of Saint-Venant");
    assert!((tau / tau_exact - 1.0).abs() <= 0.01, "outer shear within 1 % of Saint-Venant");
    assert!(tau_bredt < tau, "Bredt's mean shear is under the outer wall's");
}
