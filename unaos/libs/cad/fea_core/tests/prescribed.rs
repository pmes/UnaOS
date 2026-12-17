// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGFEASUPPORTS (LEDGER SR1349): benchmark (c), PRESCRIBED DISPLACEMENT through the same elimination, and the seat's
//! condition 1, SUPERPOSITION.
//!
//! (c1) The bar 10 x 10 x 100 (h 5), nu 0, root (z = 0) Fixed, tip (z = 100) `Moved (0, 0, δ)`, δ 0.1 mm, NO load.
//!   Reference: the uniform bar, σ_zz = E δ / L = 200 MPa (nu 0: a gripped end restrains no lateral contraction, so the
//!   linear field u_z = δ z / L is the exact solution, and T10 represents a linear field exactly: rounding). Reactions
//!   −σ A at the root and +σ A at the tip (A = 100 mm², 20,000 N). The energy identity restated for prescribed motion
//!   (result.rs `Work`): U = ½ uᵀ K u = ½ (fᵀ u + Σ r_i · u_i) = ½ σ A δ = 1000 N mm, all of it the reactions' work.
//! (c2) The cantilever of cantilever_study.rs (E 200 GPa, nu 0.3, root Fixed) with its tip face `Moved (0, −δ, 0)`,
//!   δ 0.1. A Moved face translates RIGIDLY, so the tip cannot rotate: the closed form that matches is the GUIDED
//!   cantilever (MEASURE ruling), δ = P L³ / (12 E I) + P L / (k G A), Timoshenko-corrected with k = 5/6 as SR1333
//!   (Timoshenko & Gere, Mechanics of Materials), I = b h³ / 12, G = E / (2 (1 + nu)). The reaction P is compared at
//!   h 5 and h 10/3 with SR1333's measured band for the same meshes: there the free tip came out 1.08 / 0.88 % stiff
//!   (tip / Timoshenko 0.989187 / 0.991179). Both ends now hold the section, so the guided FE may sit outside that band:
//!   printed, pinned, and a MISS said as one.
//! SUPERPOSITION (condition 1): the prescribed road is linear. On the cantilever h 5 with a force of (0, −500, 0) on the
//!   top face (y = 10):
//!   * A': root Fixed, tip `Moved (0, 0, 0)` (the tip held by the SAME support at zero), the force;
//!   * B : root Fixed, tip `Moved (0, −δ, 0)`, no load;
//!   * C : root Fixed, tip `Moved (0, −δ, 0)`, the force.
//!   Asserted: u_C = u_A' + u_B, each support's reaction R_C = R_A' + R_B, and the energy: u_A'ᵀ K u_B = 0 (u_A' vanishes
//!   where B's reactions act, and f_B = 0), so U_C = U_A' + U_B, and by the same reciprocity (Betti) the force's work on
//!   B's displacement equals minus A's tip reaction's work on δ: f · u_B = −R_A',tip · by. A wrong sign in
//!   f_free −= K_fc ū_c breaks u_C = u_A' + u_B on this mixed study, which neither (c1) nor (c2) alone shows.

mod bench;

use bench::{T, both_roads, face_mean, iso_fixture, iso_nu, mesh, name_where, rect, timed};
use fea_core::{Load, Road, Study, StudyResult, Support, VolMesh};
use geom_core::Vec3;

const L: f64 = 100.0;
const DELTA: f64 = 0.1;

fn rel_u(a: &StudyResult, b: &[Vec3]) -> f64 {
    let um = b.iter().fold(0.0f64, |m, v| m.max(v.mag()));
    a.displacement.iter().zip(b).fold(0.0f64, |m, (x, y)| m.max((*x - *y).mag())) / um
}

#[test]
fn a_bar_stretched_by_a_moved_face_is_uniform_and_its_reactions_do_the_work() {
    let mat = iso_nu(200000.0, 0.0);
    let m = mesh(&rect(10.0, 10.0), L, 5.0);
    let root = name_where(&m, |x| x.z == 0.0);
    let tip = name_where(&m, |x| x.z == L);
    let mut s = Study::new(&m, &mat, T);
    s.supports = vec![Support::Fixed { face: root.clone() }, Support::Moved { face: tip.clone(), by: Vec3::new(0.0, 0.0, DELTA) }];
    let (r, rp, x) = both_roads("bar moved 0.1", &s);
    let sigma = 200000.0 * DELTA / L;
    let szz = r.nodal_stress.iter().fold(0.0f64, |m, st| m.max((st[2] / sigma - 1.0).abs()));
    let other = r.nodal_stress.iter().fold(0.0f64, |m, st| m.max(st[0].abs()).max(st[1].abs()).max(st[3].abs()).max(st[4].abs()).max(st[5].abs()));
    let ra = r.reactions[0].force;
    let rb = r.reactions[1].force;
    let u_closed = 0.5 * sigma * 100.0 * DELTA;
    let ident = (r.energy - 0.5 * (r.work.loads + r.work.supports)).abs() / r.energy;
    println!(
        "bar: sigma_zz {} MPa: max |sigma_zz / sigma - 1| {:.2e}, max other stress {:.2e} MPa; reactions root {:?} tip {:?}; energy {:.9} (closed {}), work loads {:.3e} supports {:.9}, identity {:.2e}; roads {:.2e}; residual {:.2e}",
        sigma, szz, other, ra, rb, r.energy, u_closed, r.work.loads, r.work.supports, ident, x, r.cost.residual
    );
    assert!(szz <= PIN_UNIFORM && other <= PIN_UNIFORM * sigma, "uniform");
    assert!((ra.z + sigma * 100.0).abs() <= PIN_UNIFORM * sigma * 100.0 && (rb.z - sigma * 100.0).abs() <= PIN_UNIFORM * sigma * 100.0);
    assert!((r.energy / u_closed - 1.0).abs() <= PIN_UNIFORM && ident <= PIN_UNIFORM);
    assert_eq!(r.work.loads, 0.0, "no load: no load work");
    assert!(x <= PIN_ROADS && rp.work.supports > 0.0);
    // The tip nodes sit exactly at the prescribed displacement.
    let tip_id = bench::id_of(&m, &tip);
    for b in m.boundary.iter().filter(|b| b.face == tip_id) {
        for &n in &b.nodes {
            assert_eq!(r.displacement[n as usize], Vec3::new(0.0, 0.0, DELTA), "node {n}");
        }
    }
}

fn env(mut s: Study<'_>) -> Study<'_> {
    s.road = Road::Envelope;
    s
}

fn cantilever<'a>(m: &'a VolMesh, mat: &'a material_core::Material, by: Vec3, force: Option<f64>) -> Study<'a> {
    let mut s = Study::new(m, mat, T);
    s.supports = vec![Support::Fixed { face: name_where(m, |x| x.z == 0.0) }, Support::Moved { face: name_where(m, |x| x.z == L), by }];
    if let Some(p) = force {
        s.loads = vec![Load::Force { face: name_where(m, |x| x.y == 10.0), total: Vec3::new(0.0, -p, 0.0) }];
    }
    s
}

#[test]
fn a_guided_cantilever_tip_moved_by_delta_and_superposition() {
    let (e, nu, b, h) = (200000.0, 0.3, 10.0, 10.0);
    let i = b * h * h * h / 12.0;
    let g = e / (2.0 * (1.0 + nu));
    let flex = L * L * L / (12.0 * e * i) + L / (5.0 / 6.0 * g * b * h);
    let p_closed = DELTA / flex;
    println!("guided cantilever: P = delta / (L^3 / (12 E I) + L / (k G A)) = {:.6} N for delta {}", p_closed, DELTA);
    let mat = iso_fixture();
    println!("| h | reaction P (N) | P / closed - 1 | SR1333 free-tip band (tip / Timoshenko - 1) |");
    let band = [-0.010813, -0.008821];
    let mut out = Vec::new();
    for (k, hh) in [5.0, 10.0 / 3.0].into_iter().enumerate() {
        let m = mesh(&rect(b, h), L, hh);
        let s = cantilever(&m, &mat, Vec3::new(0.0, -DELTA, 0.0), None);
        let r = if k == 0 {
            let (re, _, x) = both_roads("guided h 5", &s);
            assert!(x <= PIN_ROADS, "roads {x}");
            re
        } else {
            let mut p = s.clone();
            p.road = Road::Pcg;
            timed("guided h 3.333", &p).0
        };
        let p = -r.reactions[1].force.y;
        println!("| {:.3} | {:.6} | {:+.4} % | {:+.4} % |", hh, p, 100.0 * (p / p_closed - 1.0), 100.0 * band[k]);
        out.push(p / p_closed - 1.0);
        let ident = (r.energy - 0.5 * (r.work.loads + r.work.supports)).abs() / r.energy;
        assert!(ident <= PIN_IDENTITY, "energy identity {ident}");
    }
    for k in 0..2 {
        assert!((out[k] - PIN_GUIDED[k]).abs() <= 5e-5, "level {k}: {} vs {}", out[k], PIN_GUIDED[k]);
    }

    // Superposition on the cantilever h 5 (envelope road: the comparison is at rounding).
    let m = mesh(&rect(b, h), L, 5.0);
    let by = Vec3::new(0.0, -DELTA, 0.0);
    let a = timed("A' (force, tip held at 0)", &env(cantilever(&m, &mat, Vec3::ZERO, Some(500.0)))).0;
    let bb = timed("B (tip moved, no load)", &env(cantilever(&m, &mat, by, None))).0;
    let c = timed("C (both)", &env(cantilever(&m, &mat, by, Some(500.0)))).0;
    let sum: Vec<Vec3> = a.displacement.iter().zip(&bb.displacement).map(|(x, y)| *x + *y).collect();
    let du = rel_u(&c, &sum);
    let rscale = c.reactions.iter().map(|r| r.force.mag()).fold(0.0f64, f64::max);
    let dr = (0..2).map(|k| (c.reactions[k].force - a.reactions[k].force - bb.reactions[k].force).mag()).fold(0.0f64, f64::max) / rscale;
    let de = (c.energy - a.energy - bb.energy).abs() / c.energy;
    let fub = c.work.loads - a.work.loads;
    let betti = (fub + a.reactions[1].force.dot(by)).abs() / fub.abs().max(1e-300);
    println!(
        "superposition: max |u_C - (u_A' + u_B)| / max |u_C| = {:.2e}; reactions {:.2e}; U_C - U_A' - U_B {:.2e} (relative); Betti f.u_B {:.6} vs -R_A'tip.by {:.6}: {:.2e}",
        du,
        dr,
        de,
        fub,
        -a.reactions[1].force.dot(by),
        betti
    );
    assert!(du <= PIN_SUPER && dr <= PIN_SUPER && de <= PIN_SUPER && betti <= PIN_SUPER);
    // The tip mean of B is the prescribed motion exactly.
    let tip = name_where(&m, |x| x.z == L);
    assert!((face_mean(&m, &tip, &bb) - by).mag() <= 1e-15);
}

/// Uniform bar: measured (printed), pinned with margin.
const PIN_UNIFORM: f64 = 1e-9;
/// Roads (printed); SR1342's cantilever pin was 5e-10. FEA-SCALE SR1470 (a moved pin): PCG is smoothed aggregation by
/// default; it stops at the same true residual (1e-9) in 32-43 iterations, at 7.9e-10, where IC(0)'s last step landed
/// deeper; the roads then agree to 2.95e-9 (the moved bar) and 1.30e-9 (the guided cantilever), measured.
const PIN_ROADS: f64 = 5e-9;
/// The energy identity on the guided cantilever (printed).
const PIN_IDENTITY: f64 = 1e-9;
/// Guided reaction / closed form − 1 per level (printed), pinned +/- 5e-5: +2.163 % at h 5, +1.764 % at h 10/3,
/// converging. Against SR1333's free-tip band for the same meshes (the FE 1.081 / 0.882 % stiff): a MISS by about a
/// factor two, because a moved face is a second clamp: both ends now hold the section against Poisson contraction and
/// rotation, where SR1333's free tip held one.
const PIN_GUIDED: [f64; 2] = [0.021632, 0.017643];
/// Superposition, measured: displacement 4.79e-15, reactions 4.12e-13, energy 1.21e-12, Betti 1.56e-15 (envelope road);
/// pinned with margin.
const PIN_SUPER: f64 = 1e-11;
