// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGFEAELEMENT (LEDGER SR1330): von Mises and the principal stresses. References: the principal stresses are the
//! eigenvalues of the stress tensor (Timoshenko & Goodier §77); von Mises 1913, σ_vm = sqrt(((s1 − s2)² + (s2 − s3)² +
//! (s3 − s1)²) / 2) (plan §3.2), which is |σ| uniaxial, √3 τ in pure shear and 0 under hydrostatic stress.

use fea_core::{principal, von_mises};
use geom_core::linalg::SplitMix64;
use geom_core::{Quat, Vec3};

/// Q diag(s) Qᵀ in Voigt order.
fn tensor(s: [f64; 3], q: &geom_core::Mat3) -> [f64; 6] {
    let mut t = [[0.0; 3]; 3];
    let c = |i: usize, k: usize| [q.cols[k].x, q.cols[k].y, q.cols[k].z][i];
    for i in 0..3 {
        for j in 0..3 {
            t[i][j] = (0..3).map(|k| c(i, k) * s[k] * c(j, k)).sum();
        }
    }
    [t[0][0], t[1][1], t[2][2], t[1][2], t[2][0], t[0][1]]
}

#[test]
fn principal_recovers_the_eigenpairs_and_von_mises_its_forms() {
    let q = Quat::from_axis_angle(Vec3::new(0.3, -0.5, 0.8), 0.7).unwrap().to_mat3();
    let s = [120.0, -15.0, -60.0];
    let p = principal(&tensor(s, &q));
    let mut worst = 0.0f64;
    for k in 0..3 {
        worst = worst.max((p.values[k] - s[k]).abs() / 120.0);
        worst = worst.max(1.0 - p.directions[k].dot(q.cols[k]).abs());
    }
    assert!(p.values[0] >= p.values[1] && p.values[1] >= p.values[2]);
    let sigma = 250.0;
    let tau = 80.0;
    worst = worst.max((von_mises(&[sigma, 0.0, 0.0, 0.0, 0.0, 0.0]) - sigma).abs() / sigma);
    worst = worst.max((von_mises(&[0.0, -sigma, 0.0, 0.0, 0.0, 0.0]) - sigma).abs() / sigma);
    worst = worst.max((von_mises(&[0.0, 0.0, 0.0, 0.0, 0.0, tau]) - 3f64.sqrt() * tau).abs() / tau);
    worst = worst.max(von_mises(&[-40.0, -40.0, -40.0, 0.0, 0.0, 0.0]) / 40.0);
    let mut r = SplitMix64::new(11);
    for _ in 0..200 {
        let t: [f64; 6] = core::array::from_fn(|_| 200.0 * r.next_f64() - 100.0);
        let v = principal(&t).values;
        let pf = (((v[0] - v[1]).powi(2) + (v[1] - v[2]).powi(2) + (v[2] - v[0]).powi(2)) / 2.0).sqrt();
        worst = worst.max((von_mises(&t) - pf).abs() / pf);
    }
    println!("principal / von Mises: worst relative error {:.2e}", worst);
    // Measured 1.2e-15; pinned.
    assert!(worst <= 1e-14);
}
