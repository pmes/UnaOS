// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! FEA-BALANCE-SELFEQ (LEDGER SR1335): a self-equilibrated load set is balanced, not refused.
//!
//! The bar 10 x 10 x 100 along z in steel-s235 hangs by a uniform traction on its top face (z = 100) equal to its weight,
//! gravity along −z: the applied loads sum to zero. Three point supports (3-2-1: (0, 0, 100) all axes, (10, 0, 100) y and z,
//! (0, 10, 100) z) remove the six rigid motions and nothing more, so their reactions are zero. These are the boundary
//! conditions of the closed form (Timoshenko & Goodier, Theory of Elasticity, 3rd ed. §97: a prismatic bar under its own
//! weight carried by a uniform traction at the top): sigma_zz = rho g z, the other stresses zero, the displacement a
//! quadratic polynomial, which the T10 element holds exactly.
//!
//! Before SR1335 the balance divided |F + R| by |Σ f| = 1e-13 (a rounding residue) and refused the study `Unbalanced`
//! (force_rel 6.2 at h 10, 89.7 at h 5, measured in the arc's design); the scale is now Σ |f_i|.

mod bench;

use bench::{G, T, mean, mesh, name_where, rect, s235, timed};
use fea_core::{Load, Study, Support};
use geom_core::Vec3;

const L: f64 = 100.0;

#[test]
fn a_bar_hung_by_a_traction_equal_to_its_weight_is_balanced() {
    let mat = s235();
    let rho = mat.density().unwrap().value;
    let weight = rho * G * 100.0 * L;
    println!("traction-hung bar: weight {:e} N, sigma_zz(50) {:e} MPa", weight, rho * G * 50.0);
    println!("| h | force_rel | moment_rel | max |reaction| / weight | mid-height sigma_zz / (rho g 50) - 1 |");
    for h in [10.0, 5.0] {
        let m = mesh(&rect(10.0, 10.0), L, h);
        let top = name_where(&m, |x| x.z == L);
        let mut s = Study::new(&m, &mat, T);
        s.supports = vec![
            Support::Point { at: Vec3::new(0.0, 0.0, L), axes: [true, true, true] },
            Support::Point { at: Vec3::new(10.0, 0.0, L), axes: [false, true, true] },
            Support::Point { at: Vec3::new(0.0, 10.0, L), axes: [false, false, true] },
        ];
        s.loads = vec![Load::Gravity { g: Vec3::new(0.0, 0.0, -G) }, Load::Force { face: top.clone(), total: Vec3::new(0.0, 0.0, weight) }];
        let (r, _) = timed(&format!("traction-hung h {}", h), &s);
        let rmax = r.reactions.iter().map(|x| x.force.mag()).fold(0.0f64, f64::max) / weight;
        let mids: Vec<usize> = (0..r.displacement.len()).filter(|&k| m.nodes[k].z == 50.0).collect();
        let szz = mean(&mids, |k| r.nodal_stress[k][2]) / (rho * G * 50.0) - 1.0;
        println!("| {} | {:.2e} | {:.2e} | {:.2e} | {:+.2e} |", h, r.balance.force_rel, r.balance.moment_rel, rmax, szz);
        assert!(r.balance.force_rel <= fea_core::BALANCE_REL && r.balance.moment_rel <= fea_core::BALANCE_REL);
        assert!(rmax <= PIN_REACTION, "the 3-2-1 supports carry nothing: {}", rmax);
        assert!(szz.abs() <= PIN_SZZ, "sigma_zz = rho g z exactly: {}", szz);
    }
}

/// Measured (printed above); pinned with margin.
const PIN_REACTION: f64 = 1e-9;
const PIN_SZZ: f64 = 1e-8;
