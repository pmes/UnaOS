// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGFEAELEMENT (LEDGER SR1330): the T4 / T10 shape functions against their defining properties (Zienkiewicz,
//! Taylor & Zhu, The Finite Element Method: Its Basis and Fundamentals, 6th ed., §6.5): partition of unity, the
//! Kronecker property at the nodes, linear completeness, and the derivatives against a central difference.

use fea_core::{Order, T10_EDGES, face_shape, shape};
use geom_core::Vec3;
use geom_core::linalg::SplitMix64;

/// The natural coordinates of each node: corners at the reference vertices, mid-nodes at the midpoints of T10_EDGES.
fn node_xi(order: Order) -> Vec<[f64; 3]> {
    let c = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let mut v: Vec<[f64; 3]> = c.to_vec();
    if order == Order::T10 {
        for &(a, b) in T10_EDGES.iter() {
            v.push([(c[a][0] + c[b][0]) / 2.0, (c[a][1] + c[b][1]) / 2.0, (c[a][2] + c[b][2]) / 2.0]);
        }
    }
    v
}

fn random_xi(r: &mut SplitMix64) -> [f64; 3] {
    loop {
        let x = [r.next_f64(), r.next_f64(), r.next_f64()];
        if x[0] + x[1] + x[2] <= 1.0 {
            return x;
        }
    }
}

#[test]
fn partition_of_unity_and_kronecker() {
    let mut r = SplitMix64::new(0x5eed);
    let mut worst = 0.0f64;
    for order in [Order::T4, Order::T10] {
        for _ in 0..200 {
            let s = shape(order, random_xi(&mut r));
            worst = worst.max((s.n[..s.count].iter().sum::<f64>() - 1.0).abs());
            for j in 0..3 {
                worst = worst.max(s.dn[..s.count].iter().map(|d| d[j]).sum::<f64>().abs());
            }
        }
        for (j, xi) in node_xi(order).iter().enumerate() {
            let s = shape(order, *xi);
            for k in 0..s.count {
                let want = if k == j { 1.0 } else { 0.0 };
                assert_eq!(s.n[k], want, "{:?} N_{} at node {}", order, k, j);
            }
        }
    }
    println!("partition of unity / derivative sum worst {:.2e}", worst);
    // Measured 2.2e-16; pinned.
    assert!(worst <= 2e-15);
}

#[test]
fn linear_completeness_and_derivatives() {
    let mut r = SplitMix64::new(7);
    let x = [Vec3::new(0.3, -0.1, 0.2), Vec3::new(2.1, 0.4, -0.3), Vec3::new(0.5, 1.8, 0.1), Vec3::new(0.2, 0.3, 1.6)];
    let mut nodes: Vec<Vec3> = x.to_vec();
    for &(a, b) in T10_EDGES.iter() {
        nodes.push((x[a] + x[b]) * 0.5);
    }
    let (mut worst_lin, mut worst_fd) = (0.0f64, 0.0f64);
    for order in [Order::T4, Order::T10] {
        for _ in 0..100 {
            let xi = random_xi(&mut r);
            let s = shape(order, xi);
            // The affine map of the reference tetrahedron onto x.
            let want = x[0] + (x[1] - x[0]) * xi[0] + (x[2] - x[0]) * xi[1] + (x[3] - x[0]) * xi[2];
            let mut got = Vec3::ZERO;
            for k in 0..s.count {
                got += nodes[k] * s.n[k];
            }
            worst_lin = worst_lin.max(got.dist(want));
            let h = 1e-6;
            for j in 0..3 {
                let (mut p, mut m) = (xi, xi);
                p[j] += h;
                m[j] -= h;
                let (sp, sm) = (shape(order, p), shape(order, m));
                for k in 0..s.count {
                    worst_fd = worst_fd.max(((sp.n[k] - sm.n[k]) / (2.0 * h) - s.dn[k][j]).abs());
                }
            }
        }
    }
    for quadratic in [false, true] {
        let (n, dn) = face_shape(quadratic, [0.2, 0.3]);
        let m = if quadratic { 6 } else { 3 };
        assert!((n[..m].iter().sum::<f64>() - 1.0).abs() <= 4e-16);
        assert!(dn[..m].iter().map(|d| d[0]).sum::<f64>().abs() <= 4e-16);
    }
    println!("linear completeness {:.2e} mm, central difference {:.2e}", worst_lin, worst_fd);
    // Measured: completeness 4.6e-16 mm, the central difference 2.0e-10 (its own truncation and rounding at h = 1e-6).
    assert!(worst_lin <= 4e-15);
    assert!(worst_fd <= 1e-8);
}
