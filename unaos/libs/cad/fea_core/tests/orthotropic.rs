// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGFEAELEMENT (LEDGER SR1330): a transversely isotropic D rotated by a build orientation. Reference (frame
//! invariance of the stiffness; Bond 1943, Ting, Anisotropic Elasticity §2.8): the element rotated by R with the
//! material rotated by R (material_core's `rotate_stiffness`) has Ke' = P Ke Pᵀ, P = diag(R, ..., R) per node.

mod common;

use fea_core::{Order, T10_EDGES, constitutive, stiffness};
use geom_core::{Mat3, Quat, Tol, Vec3};
use material_core::{Basis, Material, Model, Provenance, Sourced, Transverse, Unit, rotate_stiffness};

fn ti() -> Material {
    let s = |v: f64, u: Unit| Sourced::new(v, u, Basis::Measured, "test fixture", Provenance::Recalled).ok();
    Material {
        id: "ti-fixture".into(),
        model: Model::Transverse(Transverse {
            young_xy: s(3000.0, Unit::MPa),
            young_z: s(2000.0, Unit::MPa),
            poisson_xy: s(0.35, Unit::One),
            poisson_xz: s(0.3, Unit::One),
            shear_xz: s(900.0, Unit::MPa),
            ..Transverse::default()
        }),
    }
}

fn elements() -> Vec<(Order, Vec<Vec3>)> {
    let x = vec![Vec3::new(0.1, 0.0, -0.05), Vec3::new(1.2, 0.1, 0.0), Vec3::new(0.2, 0.9, 0.1), Vec3::new(0.05, 0.15, 1.1)];
    let mut q = x.clone();
    for &(a, b) in T10_EDGES.iter() {
        q.push((x[a] + x[b]) * 0.5);
    }
    let mut c = q.clone();
    c[6] += Vec3::new(0.03, -0.04, 0.02);
    vec![(Order::T4, x), (Order::T10, q), (Order::T10, c)]
}

/// (P K Pᵀ) with P = diag(R) per node.
fn rotate_k(k: &[f64], n: usize, r: &Mat3) -> Vec<f64> {
    let rm = |i: usize, j: usize| {
        let c = r.cols[j];
        [c.x, c.y, c.z][i]
    };
    let mut out = vec![0.0; n * n];
    for a in 0..n / 3 {
        for b in 0..n / 3 {
            for i in 0..3 {
                for j in 0..3 {
                    let mut s = 0.0;
                    for p in 0..3 {
                        for q in 0..3 {
                            s += rm(i, p) * k[(3 * a + p) * n + 3 * b + q] * rm(j, q);
                        }
                    }
                    out[(3 * a + i) * n + 3 * b + j] = s;
                }
            }
        }
    }
    out
}

#[test]
fn rotated_material_on_the_rotated_element_is_the_rotated_stiffness() {
    let m = ti();
    let d = constitutive(&m, None).unwrap();
    let mut worst = 0.0f64;
    let axes = [Vec3::X, Vec3::new(1.0, 1.0, 1.0)];
    for axis in axes {
        let r = Quat::from_axis_angle(axis, core::f64::consts::FRAC_PI_2).unwrap().to_mat3();
        let dr = constitutive(&m, Some(&r)).unwrap();
        assert_eq!(dr.value, rotate_stiffness(&d.value, &r));
        assert_eq!(dr.recalled, d.recalled);
        for (order, coords) in elements() {
            let k = stiffness(order, &coords, &d.value, 0, Tol::DEFAULT).unwrap();
            let rc: Vec<Vec3> = coords.iter().map(|&p| r.mul_vec3(p)).collect();
            let kr = stiffness(order, &rc, &dr.value, 0, Tol::DEFAULT).unwrap();
            assert_eq!(k.rule, kr.rule);
            let want = rotate_k(&k.k, k.n, &r);
            worst = worst.max(common::rel_vec(&kr.k, &want));
        }
    }
    println!("quarter turn (x and an oblique axis): |Ke(R x, R D) - P Ke Pt| / |Ke| = {:.2e}", worst);
    // Measured 1.2e-15; pinned.
    assert!(worst <= 1e-14);
}
