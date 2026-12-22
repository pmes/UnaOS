// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-THERMAL (SR1518): a UNIFORM temperature change as a load. The free thermal strain eps_th (Voigt, engineering
//! shear) is the material's expansion times the change: an isotropic material's `Expansion` in every direction; a
//! transversely isotropic one's `ExpansionXy` across its build axis and `ExpansionZ` along it, carried into the part
//! frame with the study's build orientation (eps = a_xy I + (a_z − a_xy) n nᵀ, n the build axis in the part), never
//! the one figure applied in every direction. A material without the figure refuses `MaterialField` by name. The load
//! is f_th = Σ_e ∫ Bᵀ D eps_th dV on the stiffness rule; every stress is D (eps − eps_th) through
//! [`crate::element::stress_of`], the one place a stress is made from a strain.
//!
//! Not modelled, and said: a temperature that varies through the part (there is no heat solve), and any strength at
//! temperature (the strengths are the source's, at its room temperature). A frequency or buckling study with a
//! temperature is refused (`TemperatureInKind`).

use alloc::vec;
use alloc::vec::Vec;

use geom_core::{Mat3, Tol, Vec3};
use material_core::{Field, Material, Model, Voigt6};

use crate::element::{b_at, check_coords, stiffness_rule, xi_of};
use crate::shape::Order;
use crate::study::{Load, Study};
use crate::FeaError;

/// The study's total uniform temperature change (K, the sum of its `Temperature` loads), or None when it has none.
pub fn delta(s: &Study) -> Option<f64> {
    let mut any = None;
    for l in &s.loads {
        if let Load::Temperature { delta } = l {
            any = Some(any.unwrap_or(0.0) + delta);
        }
    }
    any
}

/// The free thermal strain of the study in the part frame (all zero, exactly, without a temperature), and whether a
/// figure it used is recalled.
pub fn strain(s: &Study) -> Result<([f64; 6], bool), FeaError> {
    strain_of(s.material, s.build.as_ref(), delta(s))
}

/// FEA-MULTIMATERIAL (SR1586): [`strain`] of one material in its own build orientation under the change `dt`: each body of
/// a bonded study expands by its own figure.
pub fn strain_of(m: &Material, build: Option<&Mat3>, dt: Option<f64>) -> Result<([f64; 6], bool), FeaError> {
    let Some(dt) = dt else { return Ok(([0.0; 6], false)) };
    if !dt.is_finite() {
        return Err(FeaError::NonFinite { what: "temperature", index: 0 });
    }
    match &m.model {
        Model::Isotropic(_) => {
            let a = m.field(Field::Expansion)?;
            let e = a.value() * dt;
            Ok(([e, e, e, 0.0, 0.0, 0.0], a.is_recalled()))
        }
        Model::Transverse(_) => {
            let (axy, az) = (m.field(Field::ExpansionXy)?, m.field(Field::ExpansionZ)?);
            let n = build.map_or(Vec3::Z, |r| r.mul_vec3(Vec3::Z));
            let (p, q) = (axy.value() * dt, (az.value() - axy.value()) * dt);
            let t = |i: f64, j: f64| q * i * j;
            Ok((
                [p + t(n.x, n.x), p + t(n.y, n.y), p + t(n.z, n.z), 2.0 * t(n.y, n.z), 2.0 * t(n.z, n.x), 2.0 * t(n.x, n.y)],
                axy.is_recalled() || az.is_recalled(),
            ))
        }
    }
}

/// One element's thermal load ∫ Bᵀ D eps_th dV (3 x nodes, node-major) on the stiffness rule.
pub fn force(order: Order, coords: &[Vec3], d: &Voigt6, th: &[f64; 6], element: usize, tol: Tol) -> Result<Vec<f64>, FeaError> {
    check_coords(order, coords)?;
    let n = 3 * order.nodes();
    let mut s = [0.0f64; 6];
    for (r, sr) in s.iter_mut().enumerate() {
        *sr = (0..6).map(|c| d[r][c] * th[c]).sum();
    }
    let rule = stiffness_rule(order, coords, tol);
    let mut fe = vec![0.0f64; n];
    for (q, (p, w)) in rule.points.iter().enumerate() {
        let (bm, _) = b_at(order, coords, xi_of(p), element, q)?;
        let f = w * bm.det_j / 6.0;
        for (c, out) in fe.iter_mut().enumerate() {
            *out += f * (0..6).map(|r| bm.b[r][c] * s[r]).sum::<f64>();
        }
    }
    Ok(fe)
}
