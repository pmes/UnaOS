// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGFEAELEMENT (LEDGER SR1330): the strain convention PROVEN, not commented. B's rows are material_core's Voigt
//! order [xx, yy, zz, yz, zx, xy] with ENGINEERING shear strain γ = ∂u_i/∂x_j + ∂u_j/∂x_i (twice the tensor
//! component), the convention material_core's D is written for (material_core `matrix.rs`). Reference: Timoshenko &
//! Goodier, Theory of Elasticity (3rd ed., 1970) §3 (strain components, γ_xy = ∂u/∂y + ∂v/∂x) and §6 (τ = G γ,
//! G = E / (2 (1 + ν))).

mod common;

use common::{d_times, linear, s235, strain_of};
use fea_core::{Order, T10_EDGES, constitutive, gauss_stress};
use geom_core::{Tol, Vec3};
use material_core::Field;

/// A distorted T4 (not a reference tetrahedron), and the T10 on it: straight, and with its mid-nodes moved (curved).
fn elements() -> Vec<(Order, Vec<Vec3>)> {
    let x = vec![Vec3::new(0.1, 0.0, -0.05), Vec3::new(1.2, 0.1, 0.0), Vec3::new(0.2, 0.9, 0.1), Vec3::new(0.05, 0.15, 1.1)];
    let mut straight = x.clone();
    for &(a, b) in T10_EDGES.iter() {
        straight.push((x[a] + x[b]) * 0.5);
    }
    let mut curved = straight.clone();
    curved[4] += Vec3::new(0.0, -0.06, 0.03);
    curved[8] += Vec3::new(0.04, 0.0, 0.05);
    curved[9] += Vec3::new(-0.05, 0.03, 0.0);
    vec![(Order::T4, x), (Order::T10, straight), (Order::T10, curved)]
}

fn field(coords: &[Vec3], g: &[[f64; 3]; 3]) -> Vec<f64> {
    coords.iter().flat_map(|&p| {
        let u = linear(Vec3::new(2e-4, -1e-4, 3e-4), g, p);
        [u.x, u.y, u.z]
    }).collect()
}

#[test]
fn pure_shear_gives_the_engineering_strain_and_g_gamma() {
    let m = s235();
    let d = constitutive(&m, None).unwrap().value;
    let e = m.field(Field::Young).unwrap().value();
    let nu = m.field(Field::Poisson).unwrap().value();
    let shear = e / (2.0 * (1.0 + nu));
    let gamma = 1e-3;
    let mut worst = 0.0f64;
    // u = γ y e_x gives γ_xy = γ; u = γ z e_y gives γ_yz = γ; u = γ x e_z gives γ_zx = γ.
    let cases: [([[f64; 3]; 3], usize); 3] = [
        ([[0.0, gamma, 0.0], [0.0; 3], [0.0; 3]], 5),
        ([[0.0; 3], [0.0, 0.0, gamma], [0.0; 3]], 3),
        ([[0.0; 3], [0.0; 3], [gamma, 0.0, 0.0]], 4),
    ];
    for (order, coords) in elements() {
        for (g, slot) in cases {
            let u = field(&coords, &g);
            for gs in gauss_stress(order, &coords, &d, &u, 0, Tol::DEFAULT).unwrap() {
                for r in 0..6 {
                    let want = if r == slot { gamma } else { 0.0 };
                    worst = worst.max((gs.strain[r] - want).abs() / gamma);
                    let want_s = if r == slot { shear * gamma } else { 0.0 };
                    worst = worst.max((gs.stress[r] - want_s).abs() / (shear * gamma));
                }
            }
        }
    }
    println!("pure shear: worst relative error {:.2e} (G = {} MPa)", worst, shear);
    // Measured 1.8e-15; pinned.
    assert!(worst <= 2e-14);
}

#[test]
fn a_general_linear_field_gives_its_engineering_strain_everywhere() {
    let m = s235();
    let d = constitutive(&m, None).unwrap().value;
    let g = [[1.0e-3, 2.0e-4, -3.0e-4], [4.0e-4, -5.0e-4, 1.0e-4], [-2.0e-4, 3.0e-4, 7.0e-4]];
    let eps = strain_of(&g);
    let sig = d_times(&d, &eps);
    let mut worst = 0.0f64;
    for (order, coords) in elements() {
        let u = field(&coords, &g);
        for gs in gauss_stress(order, &coords, &d, &u, 0, Tol::DEFAULT).unwrap() {
            worst = worst.max(common::rel_vec(&gs.strain, &eps));
            worst = worst.max(common::rel_vec(&gs.stress, &sig));
        }
    }
    println!("general linear field: worst relative error {:.2e}", worst);
    // Measured 9.3e-16; pinned.
    assert!(worst <= 1e-14);
}
