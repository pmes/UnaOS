// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Vug — shared-core: the cylinder a pin support or a bearing load names, fitted from the face's own mesh nodes.
//!
//! VUGFEASUPPORTS (LEDGER SR1349). fea_core never reads the brep: the axis and radius of a cylindrical face are fitted
//! from the face's corner and mid-edge nodes, which volmesh_core places ON the true cylinder (SR1329 / SR1336; measured in
//! the arc's probe: every cylindrical fixture face fits to 3.6e-15 mm or better).
//!
//! 1. PLANAR FIRST: a face whose nodes lie within `Tol.lin` of its first triangle's plane is no cylinder (a plane is a
//!    cylinder's limit: its fit runs off to an infinite radius with zero deviation, measured at radius 1.9e16), refused
//!    with `deviation` = infinity.
//! 2. The axis direction a0: the eigenvector of the smallest eigenvalue of Σ n nᵀ / |n| over the face's flat triangle
//!    normals (geom_core `jacobi_sym`): a cylinder's normals are all perpendicular to its axis.
//! 3. The circle in the plane normal to a0 by the algebraic least-squares fit x² + y² + D x + E y + F = 0 (Kåsa 1976;
//!    3 x 3 normal equations, geom_core `cholesky_solve`).
//! 4. Gauss-Newton on the five parameters (the axis point's two coordinates in the plane, the axis tilt's two, the
//!    radius) minimising Σ (ρ_i − R)², ρ_i the distance of node i from the axis. The Jacobian row of node i is
//!    [−e·u, −e·v, −t e·u, −t e·v, −1] (e the node's radial unit, t = a·(p − o), u and v the plane's basis): moving the
//!    point by δ ⟂ a moves ρ by −e·δ, tilting a by δa ⟂ a moves it by −t e·δa. The loop stops when the step is below
//!    [`GN_STOP`] times the radius, or after [`GN_STEPS`] steps: a NUMERICAL stop of the iteration, not a geometric
//!    tolerance (BP-vug-2: the decision is the residual against `Tol.lin`).
//! 5. `deviation` = max |ρ_i − R| over the face's nodes; past `Tol.lin` the face is refused `NotCylindrical`.
//!
//! The axis is snapped to ±x / ±y / ±z within `Tol.ang` and its sign made canonical (first non-zero component positive);
//! the point is the foot on the axis of the face nodes' mean.

use alloc::vec::Vec;

use geom_core::linalg::{cholesky_solve, jacobi_sym};
use geom_core::{Tol, Vec3};
use volmesh_core::{Id, Ref, VolMesh};

use crate::FeaError;

/// The Gauss-Newton stop: the step (point, radius, and tilt times the radius) below this many radii.
pub const GN_STOP: f64 = 1e-15;
/// The most Gauss-Newton steps (the measured fits take one or two).
pub const GN_STEPS: usize = 50;

/// A cylinder fitted to a face: a point on the axis (the foot of the face nodes' mean), the unit axis (snapped to a
/// coordinate axis within `Tol.ang`, first non-zero component positive), the radius (mm) and the largest distance of a
/// face node from it (mm).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cylinder {
    pub point: Vec3,
    pub axis: Vec3,
    pub radius: f64,
    pub deviation: f64,
}

impl Cylinder {
    /// The unit radial direction at `x` (perpendicular to the axis, away from it); zero on the axis.
    pub fn radial(&self, x: Vec3) -> Vec3 {
        let d = x - self.point;
        let w = d - self.axis * self.axis.dot(d);
        let m = w.mag();
        if m > 0.0 { w * (1.0 / m) } else { Vec3::ZERO }
    }
}

fn snap(v: Vec3, tol: Tol) -> Vec3 {
    for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
        if (v - axis).mag() <= tol.ang {
            return axis;
        }
        if (v + axis).mag() <= tol.ang {
            return -axis;
        }
    }
    v
}

fn canon(v: Vec3) -> Vec3 {
    let first = if v.x != 0.0 { v.x } else if v.y != 0.0 { v.y } else { v.z };
    if first < 0.0 { -v } else { v }
}

fn basis(a: Vec3) -> (Vec3, Vec3) {
    let mut e = Vec3::X;
    for c in [Vec3::Y, Vec3::Z] {
        if c.dot(a).abs() < e.dot(a).abs() {
            e = c;
        }
    }
    let u = e - a * e.dot(a);
    let u = u * (1.0 / u.mag());
    (u, a.cross(u))
}

/// Fit a cylinder to `points` (the face's distinct nodes) whose flat triangles are `tris` (each listing at least its
/// three corners first, indices into `points`). `Err(deviation)`: planar (infinity), degenerate, or off a cylinder.
pub(crate) fn fit(points: &[Vec3], tris: &[[usize; 3]], tol: Tol) -> Result<Cylinder, f64> {
    if points.len() < 6 || tris.is_empty() {
        return Err(f64::INFINITY);
    }
    // 1. Planar first.
    let t0 = tris[0];
    let nv = (points[t0[1]] - points[t0[0]]).cross(points[t0[2]] - points[t0[0]]);
    if !(nv.mag() > 0.0) {
        return Err(f64::INFINITY);
    }
    let n0 = nv * (1.0 / nv.mag());
    let plane = points.iter().fold(0.0f64, |m, p| m.max((*p - points[t0[0]]).dot(n0).abs()));
    if plane <= tol.lin {
        return Err(f64::INFINITY);
    }
    // 2. The axis direction from the normals.
    let mut mm = [0.0f64; 9];
    for t in tris {
        let v = (points[t[1]] - points[t[0]]).cross(points[t[2]] - points[t[0]]);
        let w = v.mag();
        if w > 0.0 {
            let c = [v.x, v.y, v.z];
            for i in 0..3 {
                for j in 0..3 {
                    mm[3 * i + j] += c[i] * c[j] / w;
                }
            }
        }
    }
    let (_, ve) = jacobi_sym(&mm, 3);
    let a0 = Vec3::new(ve[0], ve[3], ve[6]);
    if !(a0.mag() > 0.0) {
        return Err(f64::INFINITY);
    }
    let mut a = a0 * (1.0 / a0.mag());
    let (mut u, mut v) = basis(a);
    // 3. The algebraic circle in the plane normal to a.
    let mut nm = [0.0f64; 9];
    let mut rhs = [0.0f64; 3];
    let mut along = 0.0;
    for p in points {
        let (x, y) = (p.dot(u), p.dot(v));
        let row = [x, y, 1.0];
        for i in 0..3 {
            for j in 0..3 {
                nm[3 * i + j] += row[i] * row[j];
            }
            rhs[i] -= row[i] * (x * x + y * y);
        }
        along += p.dot(a);
    }
    along /= points.len() as f64;
    if !cholesky_solve(&mut nm, 3, &mut rhs) {
        return Err(f64::INFINITY);
    }
    let (xc, yc) = (-rhs[0] / 2.0, -rhs[1] / 2.0);
    let r2 = xc * xc + yc * yc - rhs[2];
    if !(r2 > 0.0 && r2.is_finite()) {
        return Err(f64::INFINITY);
    }
    let mut r = libm::sqrt(r2);
    let mut o = u * xc + v * yc + a * along;
    // 4. Gauss-Newton.
    for _ in 0..GN_STEPS {
        let mut jtj = [0.0f64; 25];
        let mut jtr = [0.0f64; 5];
        for p in points {
            let d = *p - o;
            let t = a.dot(d);
            let w = d - a * t;
            let rho = w.mag();
            if !(rho > 0.0) {
                return Err(f64::INFINITY);
            }
            let e = w * (1.0 / rho);
            let res = rho - r;
            let row = [-e.dot(u), -e.dot(v), -t * e.dot(u), -t * e.dot(v), -1.0];
            for i in 0..5 {
                for j in 0..5 {
                    jtj[5 * i + j] += row[i] * row[j];
                }
                jtr[i] -= row[i] * res;
            }
        }
        if !cholesky_solve(&mut jtj, 5, &mut jtr) {
            break;
        }
        o = o + u * jtr[0] + v * jtr[1];
        let an = a + u * jtr[2] + v * jtr[3];
        a = an * (1.0 / an.mag());
        r += jtr[4];
        let uu = u - a * u.dot(a);
        u = uu * (1.0 / uu.mag());
        v = a.cross(u);
        let step = jtr[0].abs().max(jtr[1].abs()).max(jtr[4].abs()).max(r.abs() * jtr[2].abs()).max(r.abs() * jtr[3].abs());
        if !(step > GN_STOP * r.abs()) {
            break;
        }
    }
    if !(r > 0.0 && r.is_finite() && o.is_finite() && a.is_finite()) {
        return Err(f64::INFINITY);
    }
    // 5. The residual, on the snapped axis.
    let axis = canon(snap(a, tol));
    let mean = points.iter().fold(Vec3::ZERO, |s, p| s + *p) * (1.0 / points.len() as f64);
    let point = o + axis * axis.dot(mean - o);
    let c = Cylinder { point, axis, radius: r, deviation: 0.0 };
    let deviation = points.iter().fold(0.0f64, |m, p| {
        let d = *p - point;
        let w = d - axis * axis.dot(d);
        m.max((w.mag() - r).abs())
    });
    if !(deviation <= tol.lin) {
        return Err(deviation);
    }
    Ok(Cylinder { deviation, ..c })
}

/// The distinct nodes (corners and mids) of the boundary triangles on the body face `face` and their corner triangles
/// re-indexed.
pub(crate) fn face_points(mesh: &VolMesh, face: Id) -> (Vec<Vec3>, Vec<[usize; 3]>) {
    let mut ids: Vec<u32> = mesh.boundary.iter().filter(|b| b.face == face).flat_map(|b| b.nodes.iter().copied()).collect();
    ids.sort_unstable();
    ids.dedup();
    let at = |n: u32| ids.binary_search(&n).unwrap_or(0);
    let tris = mesh.boundary.iter().filter(|b| b.face == face).map(|b| [at(b.nodes[0]), at(b.nodes[1]), at(b.nodes[2])]).collect();
    let pts = ids.iter().map(|&i| mesh.nodes.get(i as usize).copied().unwrap_or(Vec3::splat(f64::NAN))).collect();
    (pts, tris)
}

/// The cylinder the face `face` of `mesh` lies on (what a face draws when a pin or a bearing is picked), or the refusal:
/// `NoSuchFace` / `AmbiguousFace` (VUGSTUDYNAMES, SR1364: the durable word resolved on the mesh's body; a face with no
/// boundary triangle is `NoSuchFace`), `NonFinite { "node" }`, `NotCylindrical { item: "face" }` with the fit's deviation
/// (infinity for a planar face).
pub fn cylinder(mesh: &VolMesh, face: &Ref, tol: Tol) -> Result<Cylinder, FeaError> {
    let (pts, tris) = face_points(mesh, crate::support::face_id(mesh, face, "face", 0)?);
    if tris.is_empty() {
        return Err(FeaError::NoSuchFace { face: face.clone(), item: "face", index: 0, why: crate::NameRefusal::NoSuch { kind: crate::RefKind::Face } });
    }
    if let Some(i) = pts.iter().position(|p| !p.is_finite()) {
        return Err(FeaError::NonFinite { what: "node", index: i });
    }
    fit(&pts, &tris, tol).map_err(|deviation| FeaError::NotCylindrical { face: face.clone(), item: "face", index: 0, deviation })
}
