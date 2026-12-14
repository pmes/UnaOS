// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGFEASUPPORTS (LEDGER SR1349): benchmark (b), a shaft in TORSION by a `Load::Moment` on its end face.
//!
//! Set-up: a solid round bar r 5, L 50 (a circle extruded along z, 4 element edges per quarter turn), E 200 GPa,
//! nu 0.3; the root face z = 0 Fixed; on the tip face z = 50 `Moment { (0, 0, T) }`, T 10,000 N mm.
//!
//! Reference: Saint-Venant torsion of a circular shaft (Timoshenko & Goodier, Theory of Elasticity, 3rd ed. §101):
//! twist φ = T L / (G J), J = π r⁴ / 2, G = E / (2 (1 + nu)); shear stress τ(ρ) = T ρ / J, τ_max = T r / J at the
//! surface. The exact displacement u = (φ / L) z (−y, x, 0) is zero at z = 0 (the Fixed root agrees with it: the
//! section does not warp and does not contract), and the exact end traction τ = (T / J) ẑ × r is EXACTLY the linear field
//! `Moment` applies (load.rs `remote_traction`: t = b × (x − c), b = J_c⁻¹ M), so the only error is the boundary's
//! quadratic approximation of the circle. Sampled: the twist of the tip face as the least-squares rotation of its nodes
//! about z (Σ (x × u)_z / Σ ρ²), and τ at mid-length (z = 25) as the mean over the surface nodes of sqrt(σ_xz² + σ_yz²)
//! of the recovered nodal stress.
//! Targets: twist and τ within 1 % at the finer level. The tip load's resultants, summed from the assembled nodal
//! forces through a load-only study's reactions, are force 0 and moment T to 1e-12 relative (rounding).

mod bench;

use std::f64::consts::PI;

use bench::{T, both_roads, circle, extrude_sized, hole_at, iso_fixture, name_where, timed};
use fea_core::{Load, Order, Road, Study, Support};
use geom_core::Vec3;
use sketch_core::Profile;

const R: f64 = 5.0;
const L: f64 = 50.0;
const TQ: f64 = 10000.0;
const E: f64 = 200000.0;
const NU: f64 = 0.3;

#[test]
fn a_round_bar_twisted_by_a_moment_on_its_end_face_is_saint_venant() {
    let g = E / (2.0 * (1.0 + NU));
    let j = PI * R.powi(4) / 2.0;
    let phi = TQ * L / (g * j);
    let tau = TQ * R / j;
    println!("torsion: J {:.4} mm^4, G {:.3} MPa, twist T L / (G J) {:.6e} rad, tau T r / J {:.4} MPa", j, g, phi, tau);
    let mat = iso_fixture();
    let bar = Profile { outer: circle(0.0, 0.0, R, 2.0 * PI, 0), holes: vec![] };
    println!("| h | DOF | twist / closed - 1 | tau / closed - 1 | resultant force / T | resultant moment / T - 1 |");
    let mut out = Vec::new();
    for (k, h) in [5.0, 2.5].into_iter().enumerate() {
        let m = extrude_sized(&bar, L, h, Some(4));
        let root = name_where(&m, |x| x.z == 0.0);
        let tip = name_where(&m, |x| x.z == L);
        let mut s = Study::new(&m, &mat, T);
        s.supports = vec![Support::Fixed { face: root.clone() }];
        s.loads = vec![Load::Moment { face: tip.clone(), moment: Vec3::new(0.0, 0.0, TQ) }];
        let r = if k == 0 {
            let (re, _, x) = both_roads("torsion h 5", &s);
            assert!(x <= PIN_ROADS, "roads {x}");
            re
        } else {
            let mut p = s.clone();
            p.road = Road::Pcg;
            timed("torsion h 2.5", &p).0
        };
        // The twist: least-squares rotation of the tip face's nodes about z.
        let tipn = bench::face_nodes(&m, &tip, Order::T10);
        let (num, den) = tipn.iter().fold((0.0, 0.0), |(a, b), &i| {
            let x = m.nodes[i];
            let u = r.displacement[i];
            (a + x.x * u.y - x.y * u.x, b + x.x * x.x + x.y * x.y)
        });
        let tw = num / den;
        // tau at mid-length on the surface.
        let side = hole_at(&m, 0.0, 0.0, R);
        let mids: Vec<usize> = bench::face_nodes(&m, &side, Order::T10).into_iter().filter(|&i| (m.nodes[i].z - 25.0).abs() <= 1e-9).collect();
        assert!(!mids.is_empty());
        let tm = mids.iter().map(|&i| (r.nodal_stress[i][3].powi(2) + r.nodal_stress[i][4].powi(2)).sqrt()).sum::<f64>() / mids.len() as f64;
        // The applied resultants: the balance's applied force and moment about its centre (the load alone).
        let fres = r.balance.applied_force.mag() / TQ;
        let mres = r.balance.applied_moment.z / TQ - 1.0;
        let off = (r.balance.applied_moment.x.abs() + r.balance.applied_moment.y.abs()) / TQ;
        println!(
            "| {} | {} | {:+.4} % | {:+.4} % | {:.2e} | {:.2e} (off-axis {:.2e}) |",
            h,
            r.cost.dofs,
            100.0 * (tw / phi - 1.0),
            100.0 * (tm / tau - 1.0),
            fres,
            mres,
            off
        );
        assert!(fres <= 1e-12 && mres.abs() <= 1e-12 && off <= 1e-12, "the Moment's resultants");
        out.push([tw / phi - 1.0, tm / tau - 1.0]);
    }
    for k in 0..2 {
        for q in 0..2 {
            assert!((out[k][q] - PIN_TORSION[k][q]).abs() <= 5e-5, "level {k} quantity {q}: {} vs {}", out[k][q], PIN_TORSION[k][q]);
        }
    }
    assert!(out[1].iter().all(|e| e.abs() <= 0.01), "the finer level meets 1 %: {:?}", out[1]);
}

/// Measured (twist, tau) relative errors per level (printed), pinned +/- 5e-5: twist −0.0650 / −0.0093 %, tau +0.0065 /
/// +0.1618 % (h 5 / h 2.5). Target 1 % at the finer level: MET (tau's nodal average sits on the surface, where the
/// averaged field is least accurate, measured SR1335).
const PIN_TORSION: [[f64; 2]; 2] = [[-0.000650, 0.000065], [-0.000093, 0.001618]];
/// Roads measured 2.31e-11 (h 5), pinned as SR1342 pins its benchmarks.
const PIN_ROADS: f64 = 1e-9;
