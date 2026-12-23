// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! One element: the Jacobian, the strain-displacement matrix B, the stiffness Ke = Σ_q w_q Bᵀ D B det J / 6, the
//! volume and the Gauss-point strain and stress.
//!
//! B's rows are material_core's Voigt order [xx, yy, zz, yz, zx, xy] with ENGINEERING shear strain (material_core
//! `matrix.rs`): row 3 = ∂v/∂z + ∂w/∂y, row 4 = ∂w/∂x + ∂u/∂z, row 5 = ∂u/∂y + ∂v/∂x; its columns are node-major
//! (u_k, v_k, w_k) = 3k, 3k + 1, 3k + 2. tests/convention.rs proves the convention against material_core's D.

use alloc::vec;
use alloc::vec::Vec;

use geom_core::{Mat3, Tol, Vec3};
use material_core::Voigt6;

use crate::FeaError;
use crate::quad::{Rule, TET1, TET4, TET11};
use crate::shape::{Order, T10_EDGES, shape};
use crate::thermal::Warm;

/// J with columns ∂x/∂ξ_j = Σ_k x_k ∂N_k/∂ξ_j (geom_core's column-major `Mat3`).
pub fn jacobian(coords: &[Vec3], dn: &[[f64; 3]]) -> Mat3 {
    let mut c = [Vec3::ZERO; 3];
    for (x, d) in coords.iter().zip(dn) {
        for j in 0..3 {
            c[j] += *x * d[j];
        }
    }
    Mat3::from_cols(c[0], c[1], c[2])
}

/// True when the element is straight-sided: always for T4; for T10 every mid-edge node within `tol.lin` of its edge
/// midpoint (the one geometric comparison in the core, BP-vug-2). A coordinate slice of the wrong length is not straight.
pub fn is_straight(coords: &[Vec3], tol: Tol) -> bool {
    match coords.len() {
        4 => true,
        10 => T10_EDGES.iter().enumerate().all(|(k, &(a, b))| {
            let m = (coords[a] + coords[b]) * 0.5;
            coords[4 + k].dist(m) <= tol.lin
        }),
        _ => false,
    }
}

/// The stiffness (and volume, stress) rule for an element: T4 -> TET1; straight T10 -> TET4; curved T10 -> TET11.
pub(crate) fn stiffness_rule(order: Order, coords: &[Vec3], tol: Tol) -> &'static Rule {
    match order {
        Order::T4 => &TET1,
        Order::T10 if is_straight(coords, tol) => &TET4,
        Order::T10 => &TET11,
    }
}

/// Validate an element's coordinates: their count and finiteness.
pub(crate) fn check_coords(order: Order, coords: &[Vec3]) -> Result<(), FeaError> {
    if coords.len() != order.nodes() {
        return Err(FeaError::Dimension { what: "nodes", expected: order.nodes(), got: coords.len() });
    }
    match coords.iter().position(|x| !x.is_finite()) {
        Some(i) => Err(FeaError::NonFinite { what: "node", index: i }),
        None => Ok(()),
    }
}

/// B at one point (6 rows, `cols` = 3 x nodes used) and det J there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BMatrix {
    pub b: [[f64; 30]; 6],
    pub cols: usize,
    pub det_j: f64,
}

/// B and det J at natural coordinates `xi`; det J not positive or not finite refuses `ElementInverted { element, point
/// }` (the indices are the caller's, carried into the refusal). The coordinates are validated first.
pub fn b_matrix(order: Order, coords: &[Vec3], xi: [f64; 3], element: usize, point: usize) -> Result<BMatrix, FeaError> {
    check_coords(order, coords)?;
    Ok(b_at(order, coords, xi, element, point)?.0)
}

/// B, det J and the shape values at `xi` (coordinates already validated).
pub(crate) fn b_at(
    order: Order,
    coords: &[Vec3],
    xi: [f64; 3],
    element: usize,
    point: usize,
) -> Result<(BMatrix, [f64; 10]), FeaError> {
    let s = shape(order, xi);
    let j = jacobian(coords, &s.dn[..s.count]);
    let det_j = j.determinant();
    if !(det_j > 0.0) || !det_j.is_finite() {
        return Err(FeaError::ElementInverted { element, point, det_j });
    }
    let jit = j.inverse().map_err(|_| FeaError::ElementInverted { element, point, det_j })?.transpose();
    let mut b = [[0.0; 30]; 6];
    for k in 0..s.count {
        let d = s.dn[k];
        let g = jit.mul_vec3(Vec3::new(d[0], d[1], d[2]));
        let (u, v, w) = (3 * k, 3 * k + 1, 3 * k + 2);
        b[0][u] = g.x;
        b[1][v] = g.y;
        b[2][w] = g.z;
        b[3][v] = g.z;
        b[3][w] = g.y;
        b[4][w] = g.x;
        b[4][u] = g.z;
        b[5][u] = g.y;
        b[5][v] = g.x;
    }
    Ok((BMatrix { b, cols: 3 * s.count, det_j }, s.n))
}

/// An element matrix: order `n` (3 x nodes), row-major, and the rule that integrated it.
#[derive(Clone, Debug, PartialEq)]
pub struct ElementMatrix {
    pub n: usize,
    pub k: Vec<f64>,
    pub rule: &'static Rule,
}

pub(crate) fn xi_of(p: &[f64; 4]) -> [f64; 3] {
    [p[1], p[2], p[3]]
}

/// The element stiffness Ke = Σ_q w_q Bᵀ D B det J / 6 on the rule [`crate::quad`] argues for: each entry (i <= j)
/// summed once over the points, then mirrored, so Ke is bitwise symmetric. `element` names the element in a refusal.
pub fn stiffness(order: Order, coords: &[Vec3], d: &Voigt6, element: usize, tol: Tol) -> Result<ElementMatrix, FeaError> {
    check_coords(order, coords)?;
    let rule = stiffness_rule(order, coords, tol);
    let n = 3 * order.nodes();
    let mut k = vec![0.0f64; n * n];
    for (q, (p, w)) in rule.points.iter().enumerate() {
        let (bm, _) = b_at(order, coords, xi_of(p), element, q)?;
        let b = &bm.b;
        let f = w * bm.det_j / 6.0;
        // DB = D B (6 x n).
        let mut db = [[0.0f64; 30]; 6];
        for r in 0..6 {
            for c in 0..n {
                let mut s = 0.0;
                for m in 0..6 {
                    s += d[r][m] * b[m][c];
                }
                db[r][c] = s;
            }
        }
        for i in 0..n {
            for j in i..n {
                let mut s = 0.0;
                for r in 0..6 {
                    s += b[r][i] * db[r][j];
                }
                k[i * n + j] += f * s;
            }
        }
    }
    for i in 0..n {
        for j in 0..i {
            k[i * n + j] = k[j * n + i];
        }
    }
    Ok(ElementMatrix { n, k, rule })
}

/// The element volume Σ_q w_q det J / 6 on the stiffness rule (exact: det J has degree 0 straight, 3 curved).
pub fn volume(order: Order, coords: &[Vec3], element: usize, tol: Tol) -> Result<f64, FeaError> {
    check_coords(order, coords)?;
    let rule = stiffness_rule(order, coords, tol);
    let mut v = 0.0;
    for (q, (p, w)) in rule.points.iter().enumerate() {
        let (bm, _) = b_at(order, coords, xi_of(p), element, q)?;
        v += w * bm.det_j / 6.0;
    }
    Ok(v)
}

/// The strain (engineering shear) and stress at one Gauss point, and where it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GaussStress {
    pub point: Vec3,
    pub strain: [f64; 6],
    pub stress: [f64; 6],
}

/// FEA-THERMAL (SR1518): THE stress of a strain, D (strain − thermal), `thermal` the free thermal strain (all zero
/// without a temperature, and then the product is bit for bit D strain). Every stress fea_core makes from a strain is
/// made here (tests/thermal.rs scans the sources for any other).
pub fn stress_of(d: &Voigt6, strain: &[f64; 6], thermal: &[f64; 6]) -> [f64; 6] {
    let mut stress = [0.0; 6];
    for r in 0..6 {
        let mut s = 0.0;
        for m in 0..6 {
            s += d[r][m] * (strain[m] - thermal[m]);
        }
        stress[r] = s;
    }
    stress
}

/// Strain = B u and stress = D strain at the stiffness rule's points; `u` is the element's 3 x nodes displacements,
/// node-major. Refuses `Dimension { "displacement" }` and `NonFinite { "displacement" }` by name.
pub fn gauss_stress(
    order: Order,
    coords: &[Vec3],
    d: &Voigt6,
    u: &[f64],
    element: usize,
    tol: Tol,
) -> Result<Vec<GaussStress>, FeaError> {
    gauss_stress_th(order, coords, d, u, &Warm::MADE, element, tol)
}

/// [`gauss_stress`] with the free thermal strain (FEA-THERMAL SR1518): stress = D (B u − thermal), `element` the body's own.
pub fn gauss_stress_th(
    order: Order,
    coords: &[Vec3],
    d: &Voigt6,
    u: &[f64],
    warm: &Warm,
    element: usize,
    tol: Tol,
) -> Result<Vec<GaussStress>, FeaError> {
    check_coords(order, coords)?;
    let n = 3 * order.nodes();
    if u.len() != n {
        return Err(FeaError::Dimension { what: "displacement", expected: n, got: u.len() });
    }
    if let Some(i) = u.iter().position(|v| !v.is_finite()) {
        return Err(FeaError::NonFinite { what: "displacement", index: i });
    }
    let rule = stiffness_rule(order, coords, tol);
    let mut out = Vec::with_capacity(rule.points.len());
    for (q, (p, _)) in rule.points.iter().enumerate() {
        let (bm, nv) = b_at(order, coords, xi_of(p), element, q)?;
        let mut strain = [0.0; 6];
        for r in 0..6 {
            let mut s = 0.0;
            for c in 0..n {
                s += bm.b[r][c] * u[c];
            }
            strain[r] = s;
        }
        let stress = stress_of(d, &strain, &warm.strain(element, xi_of(p)));
        let mut point = Vec3::ZERO;
        for (x, nk) in coords.iter().zip(nv.iter()) {
            point += *x * *nk;
        }
        out.push(GaussStress { point, strain, stress });
    }
    Ok(out)
}
