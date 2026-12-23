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

/// The free thermal strain of `m` in its build orientation under the change `dt` (Voigt, engineering shear), and whether a
/// figure it used is recalled.
fn free(m: &Material, build: Option<&Mat3>, dt: f64) -> Result<([f64; 6], bool), FeaError> {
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

/// How warm a body is.
#[derive(Clone, Copy, Debug, PartialEq)]
enum At {
    /// Nothing changes its temperature.
    Made,
    /// One change all over: its strain, worked out once.
    Uniform([f64; 6]),
}

/// FEA-CONDUCTION (SR1736): THE reader of the free thermal strain of ONE body. Its load, its stress (at the Gauss points and at
/// the nodes), its error estimate, the energy near a corner and whether a bond joins unlike bodies all ask here
/// (tests/thermal.rs scans the sources for any other).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Warm {
    /// The strain of one kelvin (not read, and zero, where nothing warms the body).
    per_k: [f64; 6],
    recalled: bool,
    at: At,
}

impl Warm {
    /// A body at the temperature it was made at: a strain of zero, exactly.
    pub const MADE: Warm = Warm { per_k: [0.0; 6], recalled: false, at: At::Made };

    /// The body of `s`.
    pub fn of(s: &Study) -> Result<Warm, FeaError> {
        Warm::of_body(s.material, s.build.as_ref(), delta(s))
    }

    /// FEA-MULTIMATERIAL (SR1586): each body of `s` in its order, by its own figure.
    pub fn each(s: &Study) -> Result<Vec<Warm>, FeaError> {
        let dt = delta(s);
        s.materials().iter().map(|(m, b)| Warm::of_body(m, b.as_ref(), dt)).collect()
    }

    fn of_body(m: &Material, build: Option<&Mat3>, dt: Option<f64>) -> Result<Warm, FeaError> {
        let Some(dt) = dt else { return Ok(Warm::MADE) };
        if !dt.is_finite() {
            return Err(FeaError::NonFinite { what: "temperature", index: 0 });
        }
        let ((per_k, recalled), (strain, _)) = (free(m, build, 1.0)?, free(m, build, dt)?);
        Ok(Warm { per_k, recalled, at: At::Uniform(strain) })
    }

    /// The free thermal strain at `xi` of the body's element `e`.
    pub fn strain(&self, _e: usize, _xi: [f64; 3]) -> [f64; 6] {
        match self.at {
            At::Made => [0.0; 6],
            At::Uniform(strain) => strain,
        }
    }

    /// Whether an expansion figure it used is recalled.
    pub fn recalled(&self) -> bool {
        self.recalled
    }

    /// Whether two glued bodies grow by different amounts where they meet.
    pub fn unlike(&self, other: &Warm) -> bool {
        let warmed = |w: &Warm| !matches!(w.at, At::Made) && w.at != At::Uniform([0.0; 6]);
        (warmed(self) || warmed(other)) && self.per_k != other.per_k
    }
}

/// One element's thermal load ∫ Bᵀ D eps_th dV (3 x nodes, node-major) on the stiffness rule.
pub fn force(order: Order, coords: &[Vec3], d: &Voigt6, warm: &Warm, element: usize, tol: Tol) -> Result<Vec<f64>, FeaError> {
    check_coords(order, coords)?;
    let n = 3 * order.nodes();
    let rule = stiffness_rule(order, coords, tol);
    let mut fe = vec![0.0f64; n];
    for (q, (p, w)) in rule.points.iter().enumerate() {
        let (bm, _) = b_at(order, coords, xi_of(p), element, q)?;
        let th = warm.strain(element, xi_of(p));
        let s: [f64; 6] = core::array::from_fn(|r| (0..6).map(|c| d[r][c] * th[c]).sum());
        let f = w * bm.det_j / 6.0;
        for (c, out) in fe.iter_mut().enumerate() {
            *out += f * (0..6).map(|r| bm.b[r][c] * s[r]).sum::<f64>();
        }
    }
    Ok(fe)
}
