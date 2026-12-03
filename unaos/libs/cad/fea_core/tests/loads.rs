// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGFEAELEMENT (LEDGER SR1330): the consistent nodal loads against their closed forms.
//!
//! * Body force: f_i = b ∫ N_i dV. From Eisenberg & Malvern (IJNME 7 (1973) 574-575), ∫ L_i dV = V/4 (T4: V/4 per
//!   node); ∫ L_i (2 L_i − 1) dV = 2 V/10 − V/4 = −V/20 (T10 corner) and ∫ 4 L_a L_b dV = V/5 (T10 mid-edge). The total is
//!   b V; gravity b = ρ g with material_core's S235 density (EN 1991-1-1 Table A.4, 7850 kg/m³ = 7.85e-9 t/mm³) and
//!   g = 9810 mm/s² (plan §3.1 units).
//! * Uniform traction on a flat 6-node face: ∫ L_i (2 L_i − 1) dA = 2 A/6 − A/3 = 0 at the corners, ∫ 4 L_a L_b dA = A/3
//!   at the mid-edges; on a 3-node face A/3 each.
//! * Pressure (positive into the body): Σ f = −p ∫ n dA. On a flat face −p n A; on a curved face its z part is −p times
//!   the area the face projects onto the xy plane (∫ (x_s × x_t)_z ds dt is the area of the projected map); over a
//!   closed surface ∫ n dA = 0 (Gauss), so a uniform pressure on the four faces of an element has zero net force.

mod common;

use common::s235;
use fea_core::{Order, T10_EDGES, T10_FACES, body_force, face_pressure, face_traction, volume};
use geom_core::{Tol, Vec3};

fn t4() -> Vec<Vec3> {
    vec![Vec3::new(0.1, 0.0, -0.05), Vec3::new(1.2, 0.1, 0.0), Vec3::new(0.2, 0.9, 0.1), Vec3::new(0.05, 0.15, 1.1)]
}

fn t10() -> Vec<Vec3> {
    let x = t4();
    let mut v = x.clone();
    for &(a, b) in T10_EDGES.iter() {
        v.push((x[a] + x[b]) * 0.5);
    }
    v
}

fn sum3(f: &[f64]) -> Vec3 {
    let mut s = Vec3::ZERO;
    for c in f.chunks(3) {
        s += Vec3::new(c[0], c[1], c[2]);
    }
    s
}

#[test]
fn body_force_pattern_and_gravity_total() {
    let rho = s235().density().unwrap().value;
    let g = Vec3::new(0.0, 0.0, -9810.0);
    let b = g * rho;
    let tol = Tol::DEFAULT;
    let mut worst = 0.0f64;
    for order in [Order::T4, Order::T10] {
        let x = if order == Order::T4 { t4() } else { t10() };
        let v = volume(order, &x, 0, tol).unwrap();
        let f = body_force(order, &x, b, 0, tol).unwrap();
        let total = sum3(&f);
        worst = worst.max(total.dist(b * v) / (b.mag() * v));
        for i in 0..order.nodes() {
            let share = match (order, i) {
                (Order::T4, _) => 0.25,
                (Order::T10, 0..=3) => -1.0 / 20.0,
                _ => 0.2,
            };
            let want = b * (share * v);
            let got = Vec3::new(f[3 * i], f[3 * i + 1], f[3 * i + 2]);
            worst = worst.max(got.dist(want) / (b.mag() * v));
        }
        println!("{:?}: V = {} mm^3, rho g V = {:?} N", order, v, b * v);
    }
    // Exact volume of the T4 by the triple product.
    let x = t4();
    let v6 = (x[1] - x[0]).dot((x[2] - x[0]).cross(x[3] - x[0]));
    worst = worst.max((volume(Order::T4, &x, 0, tol).unwrap() - v6 / 6.0).abs() / (v6 / 6.0));
    println!("body force: worst relative error {:.2e}", worst);
    // Measured 2.4e-16; pinned.
    assert!(worst <= 2e-15);
}

#[test]
fn face_tractions_distribute_as_the_closed_form() {
    let x0 = Vec3::new(0.0, 0.0, 0.0);
    let x1 = Vec3::new(2.0, 0.5, 0.3);
    let x2 = Vec3::new(0.4, 1.7, -0.2);
    let six = vec![x0, x1, x2, (x0 + x1) * 0.5, (x1 + x2) * 0.5, (x2 + x0) * 0.5];
    let nv = (x1 - x0).cross(x2 - x0);
    let area = nv.mag() * 0.5;
    let t = Vec3::new(1.0, 2.0, -3.0);
    let scale = t.mag() * area;
    let mut worst = 0.0f64;
    let f6 = face_traction(&six, t).unwrap();
    for i in 0..6 {
        let want = if i < 3 { Vec3::ZERO } else { t * (area / 3.0) };
        worst = worst.max(Vec3::new(f6[3 * i], f6[3 * i + 1], f6[3 * i + 2]).dist(want) / scale);
    }
    let f3 = face_traction(&six[..3], t).unwrap();
    for i in 0..3 {
        worst = worst.max(Vec3::new(f3[3 * i], f3[3 * i + 1], f3[3 * i + 2]).dist(t * (area / 3.0)) / scale);
    }
    // Flat pressure: −p n A.
    let p = 2.5;
    let n = nv * (1.0 / nv.mag());
    for face in [&six[..], &six[..3]] {
        let s = sum3(&face_pressure(face, p).unwrap());
        worst = worst.max(s.dist(n * (-p * area)) / (p * area));
    }
    println!("flat face loads: worst relative error {:.2e}", worst);
    // Measured 8.2e-17; pinned.
    assert!(worst <= 1e-15);
}

#[test]
fn follower_pressure_on_curved_faces() {
    let p = 3.0;
    // A curved 6-node face: corners on z = 0, mid-nodes on the edge midpoints in x, y and lifted in z.
    let (a, b, c) = (Vec3::new(0.0, 0.0, 0.0), Vec3::new(2.0, 0.0, 0.0), Vec3::new(0.0, 1.5, 0.0));
    let face = vec![
        a,
        b,
        c,
        (a + b) * 0.5 + Vec3::new(0.0, 0.0, 0.3),
        (b + c) * 0.5 + Vec3::new(0.0, 0.0, -0.2),
        (c + a) * 0.5 + Vec3::new(0.0, 0.0, 0.25),
    ];
    let projected = 0.5 * 2.0 * 1.5;
    let s = sum3(&face_pressure(&face, p).unwrap());
    let ez = (s.z + p * projected).abs() / (p * projected);
    // A curved T10: the four faces close a surface, so a uniform pressure has zero net force.
    let mut x = t10();
    x[4] += Vec3::new(0.0, -0.08, 0.05);
    x[5] += Vec3::new(0.06, 0.05, 0.0);
    x[9] += Vec3::new(-0.04, 0.06, 0.07);
    let mut net = Vec3::ZERO;
    let mut gross = 0.0;
    for f in T10_FACES {
        let coords: Vec<Vec3> = f.iter().map(|&l| x[l]).collect();
        let fs = sum3(&face_pressure(&coords, p).unwrap());
        net += fs;
        gross += fs.mag();
    }
    let closed = net.mag() / gross;
    println!("curved face: z total error {:.2e}; closed curved T10: |net| / sum |face| = {:.2e}", ez, closed);
    // Measured: z total 0 (bit-exact), closed surface 3.4e-17; pinned.
    assert!(ez <= 1e-15);
    assert!(closed <= 1e-15);
}
