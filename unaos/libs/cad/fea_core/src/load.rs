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
use crate::cylinder::Cylinder;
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

// ---- VUGFEASUPPORTS (LEDGER SR1349): loads carried by a face as a traction FIELD ----

/// Visit the face's quadrature points on TRI6 (degree 4) with the point x = Σ N_k x_k (isoparametric), the unit outward
/// normal, the weight w dA (= w |x_s × x_t| / 2) and the shape values. ONE rule for the field loads AND for every
/// resultant they are built against, so the nodal loads reproduce those resultants to rounding: Σ_i f_i = Σ_q w dA t_q
/// (Σ N_i = 1) and Σ_i x_i × f_i = Σ_q w dA x_q × t_q (x_q = Σ N_i x_i), an algebraic identity of the rule, whatever
/// the mesh. A degenerate point (|x_s × x_t| = 0) carries no area and is skipped.
pub(crate) fn face_quadrature(coords: &[Vec3], visit: &mut dyn FnMut(Vec3, Vec3, f64, &[f64; 6])) -> Result<(), FeaError> {
    let quadratic = check_face(coords)?;
    for (p, w) in TRI6.points {
        let (xs, xt, n) = tangents(quadratic, coords, p);
        let nv = xs.cross(xt);
        let da = nv.mag();
        if !(da > 0.0) {
            continue;
        }
        let mut x = Vec3::ZERO;
        for (k, c) in coords.iter().enumerate() {
            x += *c * n[k];
        }
        visit(x, nv * (1.0 / da), w * da * 0.5, &n);
    }
    Ok(())
}

/// The load of a traction FIELD `t(x, n)` (MPa; x the point, n the unit outward normal) on a 3- or 6-node face:
/// f_i = ∫ N_i t dA on TRI6 ([`face_quadrature`]). A non-finite traction refuses `NonFinite { "load" }`.
pub fn face_traction_field(coords: &[Vec3], t: &dyn Fn(Vec3, Vec3) -> Vec3) -> Result<Vec<f64>, FeaError> {
    let m = coords.len();
    let mut f = vec![0.0f64; 3 * m];
    let mut bad = false;
    face_quadrature(coords, &mut |x, n, wda, sh| {
        let tv = t(x, n);
        if !tv.is_finite() {
            bad = true;
            return;
        }
        for i in 0..m {
            f[3 * i] += wda * sh[i] * tv.x;
            f[3 * i + 1] += wda * sh[i] * tv.y;
            f[3 * i + 2] += wda * sh[i] * tv.z;
        }
    })?;
    if bad {
        return Err(FeaError::NonFinite { what: "load", index: 0 });
    }
    Ok(f)
}

/// The unit normal pointing INTO the body at x on the fitted cylinder `c`: the radial direction, signed against the
/// face's own outward normal n (a hole's wall faces the axis, a shaft's faces away: both work).
fn inward(c: &Cylinder, x: Vec3, n: Vec3) -> Vec3 {
    let e = c.radial(x);
    if e.dot(n) > 0.0 { -e } else { e }
}

/// THE BEARING TRACTION at x: t = q m, m the inward unit normal, q = (m · F̂)₊ (p0 + p1 m · Ĝ), Ĝ = a × F̂.
///
/// The standard cosine (sinusoidal) bearing distribution: a pin pressing with the force F loads the half of the wall
/// facing F with p(θ) = p0 cos θ, θ measured from F's direction, |θ| < 90 degrees (RECALLED, not checked against the
/// document: Crews, Hong & Ramamurthy, NASA TP-1862, 1981, p = (4 P / (π d t)) cos θ, and the bolted-joint literature that
/// uses it). (m · F̂)₊ = cos θ on the contact half and 0 on the other. The traction is RADIAL everywhere, so its moment
/// about the fitted axis is zero pointwise: (x − o) × m has no component along the axis. p1 m · Ĝ = p1 sin θ is the
/// one extra term that makes the resultant EXACTLY F on a mesh that is not symmetric about F (zero by symmetry).
pub(crate) fn bearing_traction(c: &Cylinder, total: Vec3, p0: f64, p1: f64, x: Vec3, n: Vec3) -> Vec3 {
    let fm = total.mag();
    if !(fm > 0.0) {
        return Vec3::ZERO;
    }
    let fh = total * (1.0 / fm);
    let g = c.axis.cross(fh);
    let m = inward(c, x, n);
    let cf = m.dot(fh).max(0.0);
    m * (cf * (p0 + p1 * m.dot(g)))
}

/// (p0, p1) of [`bearing_traction`] on the face's triangles (each its 3 or 6 node coordinates): the 2 x 2 system
/// "∫ t dA = F" in the plane normal to the axis on [`face_quadrature`]'s rule, [R0·F̂ R1·F̂; R0·Ĝ R1·Ĝ] (p0, p1) =
/// (|F|, 0), R0 = ∫ (m·F̂)₊ m dA, R1 = ∫ (m·F̂)₊ (m·Ĝ) m dA. None when the system is singular (|det| at most `Tol.ang`
/// times the squared face area: no area of the face faces the force). A zero force gives (0, 0).
pub(crate) fn bearing_coefficients(tris: &[Vec<Vec3>], c: &Cylinder, total: Vec3, tol: geom_core::Tol) -> Option<(f64, f64)> {
    let fm = total.mag();
    if !(fm > 0.0) {
        return Some((0.0, 0.0));
    }
    let fh = total * (1.0 / fm);
    let g = c.axis.cross(fh);
    let (mut r0, mut r1, mut area) = (Vec3::ZERO, Vec3::ZERO, 0.0f64);
    for t in tris {
        face_quadrature(t, &mut |x, n, wda, _| {
            let m = inward(c, x, n);
            let cf = m.dot(fh).max(0.0);
            r0 += m * (wda * cf);
            r1 += m * (wda * cf * m.dot(g));
            area += wda;
        })
        .ok()?;
    }
    let (a11, a12, a21, a22) = (r0.dot(fh), r1.dot(fh), r0.dot(g), r1.dot(g));
    let det = a11 * a22 - a12 * a21;
    if !(det.abs() > tol.ang * area * area) {
        return None;
    }
    Some((fm * a22 / det, -fm * a21 / det))
}

/// What a face shows for a bearing on a picked hole or shaft: the fitted cylinder and the pressure's peak p0 (MPa,
/// at θ = 0) and asymmetry term p1 (MPa).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BearingPressure {
    pub cylinder: Cylinder,
    pub p0: f64,
    pub p1: f64,
}

/// The bearing pressure a force `total` puts on the face `face` of `mesh` (six-node boundary triangles): the same fit,
/// the same refusals (`NoSuchFace`, `NotCylindrical`, `BearingAlongAxis`, `FaceSingular`, `NonFinite`) and the same
/// (p0, p1) a study's `Load::Bearing` assembles. Refusals name load 0.
pub fn bearing_pressure(mesh: &volmesh_core::VolMesh, face: &volmesh_core::Ref, total: Vec3, tol: geom_core::Tol) -> Result<BearingPressure, FeaError> {
    if !total.is_finite() {
        return Err(FeaError::NonFinite { what: "load", index: 0 });
    }
    let c = crate::cylinder::cylinder(mesh, face, tol).map_err(|e| match e {
        FeaError::NotCylindrical { face, deviation, .. } => FeaError::NotCylindrical { face, item: "load", index: 0, deviation },
        FeaError::NoSuchFace { face, why, .. } => FeaError::NoSuchFace { face, item: "load", index: 0, why },
        FeaError::AmbiguousFace { face, count, .. } => FeaError::AmbiguousFace { face, item: "load", index: 0, count },
        e => e,
    })?;
    let axial = total.dot(c.axis);
    if !(axial.abs() <= tol.ang * total.mag()) {
        return Err(FeaError::BearingAlongAxis { load: 0, face: face.clone(), axial });
    }
    let id = crate::support::face_id(mesh, face, "load", 0)?;
    let tris: Vec<Vec<Vec3>> =
        mesh.boundary.iter().filter(|b| b.face == id).map(|b| b.nodes.iter().map(|&i| mesh.nodes[i as usize]).collect()).collect();
    let (p0, p1) = bearing_coefficients(&tris, &c, total, tol).ok_or(FeaError::FaceSingular { load: 0, face: face.clone() })?;
    Ok(BearingPressure { cylinder: c, p0, p1 })
}

/// THE REMOTE TRACTION t(x) = a + b × (x − c) on a face (its triangles' 3 or 6 node coordinates), c the face's area
/// centroid, carrying the resultant force `force` and, about c, the moment M_c: (at − c) × force for a force acting at
/// `at` (`couple` = Err(at)), or the couple M itself (`couple` = Ok(M), with `force` zero). Returns (a, b, c); None when
/// the area second-moment tensor is not positive definite (a face of no area).
///
/// Why this field (the least-squares one): among all tractions with ∫ t dA = F and ∫ (x − c) × t dA = M_c, minimise
/// ∫ |t|² dA. Both constraints are linear functionals of t, ∫ t · e_i dA and ∫ t · (e_i × (x − c)) dA (since
/// (r × t) · e_i = t · (e_i × r)), so the minimiser lies in their span: t = λ + μ × (x − c) (Lagrange; the Riesz
/// representers of the constraints). With r = x − c and ∫ r dA = 0 (the centroid): ∫ t dA = λ A, so a = F / A; and
/// ∫ r × (μ × r) dA = ∫ (|r|² I − r rᵀ) dA μ = J_c μ, so b = J_c⁻¹ M_c, J_c the face area's polar second-moment
/// tensor (positive definite for any face of area: on a plane its eigenvalues are ∫ |r|², ∫ r_1², ∫ r_2²). A, c and J_c
/// are summed on [`face_quadrature`]'s points, so the assembled nodal loads carry F and M_c to rounding (its identity).
/// For a uniform section loaded by a remote force this is the beam theory end load: uniform shear plus the linear
/// bending and torsion stresses (a circular section's torsion: τ = T r / J, the exact Saint-Venant end traction).
pub(crate) fn remote_traction(tris: &[Vec<Vec3>], force: Vec3, couple: Result<Vec3, Vec3>) -> Option<(Vec3, Vec3, Vec3)> {
    let (mut area, mut first) = (0.0f64, Vec3::ZERO);
    for t in tris {
        face_quadrature(t, &mut |x, _, wda, _| {
            area += wda;
            first += x * wda;
        })
        .ok()?;
    }
    if !(area > 0.0) {
        return None;
    }
    let c = first * (1.0 / area);
    let mut j = [0.0f64; 9];
    for t in tris {
        face_quadrature(t, &mut |x, _, wda, _| {
            let r = x - c;
            let rr = [r.x, r.y, r.z];
            let r2 = r.dot(r);
            for p in 0..3 {
                for q in 0..3 {
                    j[3 * p + q] += wda * (if p == q { r2 } else { 0.0 } - rr[p] * rr[q]);
                }
            }
        })
        .ok()?;
    }
    let mc = match couple {
        Ok(m) => m,
        Err(at) => (at - c).cross(force),
    };
    let mut b = [mc.x, mc.y, mc.z];
    if !geom_core::linalg::cholesky_solve(&mut j, 3, &mut b) {
        return None;
    }
    Some((force * (1.0 / area), Vec3::new(b[0], b[1], b[2]), c))
}
