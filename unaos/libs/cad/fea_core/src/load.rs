// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! Consistent nodal loads f_i = ∫ N_i (load), each returned as the element's or face's 3 x nodes vector, node-major.
//! Units: mm-N-s-t (plan §3.1): a body force in N/mm³ (gravity b = ρ g with ρ in t/mm³ from material_core and g in
//! mm/s²), a traction and a pressure in MPa = N/mm². The rule for each integrand and why it is sufficient: [`crate::quad`].

use alloc::vec;
use alloc::vec::Vec;

use geom_core::{Tol, Vec3};

use crate::FeaError;
use crate::element::{b_at, check_coords, is_straight};
use crate::quad::{Rule, TET4, TET11, TRI3, TRI6};
use crate::shape::{Order, face_shape};

fn check_load(v: Vec3) -> Result<(), FeaError> {
    if v.is_finite() { Ok(()) } else { Err(FeaError::NonFinite { what: "load", index: 0 }) }
}

/// The body-force load ∫ N_i b dV of one element (`b` force per volume, N/mm³): T4 and straight T10 on TET4 (exact),
/// curved T10 on TET11 (its total, b ∫ det J / 6, exact). det J not positive refuses `ElementInverted { element }`.
pub fn body_force(order: Order, coords: &[Vec3], b: Vec3, element: usize, tol: Tol) -> Result<Vec<f64>, FeaError> {
    check_coords(order, coords)?;
    check_load(b)?;
    let rule: &Rule = if order == Order::T4 || is_straight(coords, tol) { &TET4 } else { &TET11 };
    let m = order.nodes();
    let mut f = vec![0.0f64; 3 * m];
    for (q, (p, w)) in rule.points.iter().enumerate() {
        let (bm, n) = b_at(order, coords, [p[1], p[2], p[3]], element, q)?;
        let s = w * bm.det_j / 6.0;
        for i in 0..m {
            f[3 * i] += s * n[i] * b.x;
            f[3 * i + 1] += s * n[i] * b.y;
            f[3 * i + 2] += s * n[i] * b.z;
        }
    }
    Ok(f)
}

/// The face's quadratic flag, after validating its node count and coordinates.
fn check_face(coords: &[Vec3]) -> Result<bool, FeaError> {
    let quadratic = match coords.len() {
        3 => false,
        6 => true,
        n => return Err(FeaError::Dimension { what: "face nodes", expected: 6, got: n }),
    };
    match coords.iter().position(|x| !x.is_finite()) {
        Some(i) => Err(FeaError::NonFinite { what: "node", index: i }),
        None => Ok(quadratic),
    }
}

/// x_s and x_t at area coordinates (s, t), and the shape values there.
fn tangents(quadratic: bool, coords: &[Vec3], p: &[f64; 4]) -> (Vec3, Vec3, [f64; 6]) {
    let (n, dn) = face_shape(quadratic, [p[1], p[2]]);
    let mut xs = Vec3::ZERO;
    let mut xt = Vec3::ZERO;
    for (k, x) in coords.iter().enumerate() {
        xs += *x * dn[k][0];
        xt += *x * dn[k][1];
    }
    (xs, xt, n)
}

/// The load of a fixed-vector traction `t` (MPa) on a 3- or 6-node face: f_i = t ∫ N_i dA, dA = |x_s × x_t| ds dt.
/// 3-node on TRI3 (exact); 6-node on TRI6 (exact on a flat face; on a curved face |x_s × x_t| is not a polynomial and
/// the rule is an approximation).
pub fn face_traction(coords: &[Vec3], t: Vec3) -> Result<Vec<f64>, FeaError> {
    let quadratic = check_face(coords)?;
    check_load(t)?;
    let rule: &Rule = if quadratic { &TRI6 } else { &TRI3 };
    let m = coords.len();
    let mut f = vec![0.0f64; 3 * m];
    for (p, w) in rule.points {
        let (xs, xt, n) = tangents(quadratic, coords, p);
        let s = w * xs.cross(xt).mag() * 0.5;
        for i in 0..m {
            f[3 * i] += s * n[i] * t.x;
            f[3 * i + 1] += s * n[i] * t.y;
            f[3 * i + 2] += s * n[i] * t.z;
        }
    }
    Ok(f)
}

/// The load of a pressure `p` (MPa, positive INTO the body, plan §3.2) on a 3- or 6-node face whose nodes run
/// counter-clockwise seen from outside (the [`crate::shape::T10_FACES`] order): f_i = −p ∫ N_i (x_s × x_t) ds dt, the
/// follower form, so the load follows the curved face normal. TRI6: the integrand has degree <= 4, exact.
pub fn face_pressure(coords: &[Vec3], p: f64) -> Result<Vec<f64>, FeaError> {
    let quadratic = check_face(coords)?;
    if !p.is_finite() {
        return Err(FeaError::NonFinite { what: "load", index: 0 });
    }
    let m = coords.len();
    let mut f = vec![0.0f64; 3 * m];
    for (pt, w) in TRI6.points {
        let (xs, xt, n) = tangents(quadratic, coords, pt);
        let a = xs.cross(xt) * (-p * w * 0.5);
        for i in 0..m {
            f[3 * i] += n[i] * a.x;
            f[3 * i + 1] += n[i] * a.y;
            f[3 * i + 2] += n[i] * a.z;
        }
    }
    Ok(f)
}
