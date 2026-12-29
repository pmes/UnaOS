// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-THERMAL (SR1518): a temperature change as a load. The free thermal strain eps_th (Voigt, engineering
//! shear) is the material's expansion times the change: an isotropic material's `Expansion` in every direction; a
//! transversely isotropic one's `ExpansionXy` across its build axis and `ExpansionZ` along it, carried into the part
//! frame with the study's build orientation (eps = a_xy I + (a_z − a_xy) n nᵀ, n the build axis in the part), never
//! the one figure applied in every direction. A material without the figure refuses `MaterialField` by name. The load
//! is f_th = Σ_e ∫ Bᵀ D eps_th dV on the stiffness rule; every stress is D (eps − eps_th) through
//! [`crate::element::stress_of`], the one place a stress is made from a strain.
//!
//! FEA-CONDUCTION (SR1736): a temperature that differs from place to place ([`crate::heat`]) is read AT AN ELEMENT'S FOUR
//! CORNERS, straight between them. A T10's strain is linear, so the temperature's own curve inside an element would put a stress
//! into a part that should hold none; what the straight line leaves out gets less as the mesh gets finer.
//!
//! MATERIAL-HOT (SR1913): a body is judged by what is left of its strength at its warmest place ([`judged`], material_core `hot`), and by its strength at
//! room temperature where that is all there is; what cold does is not modelled, and said. A frequency or
//! buckling study with a temperature is refused (`TemperatureInKind`).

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

/// MATERIAL-HOT (SR1913): the coldest and the warmest place of the study's body, in K over what it was made at.
pub fn warmth(s: &Study) -> [f64; 2] {
    let even = delta(s).unwrap_or(0.0);
    match &s.heat {
        Some(h) => h.at.iter().fold([f64::INFINITY, f64::NEG_INFINITY], |x, &t| [x[0].min(t + even), x[1].max(t + even)]),
        None => [even, even],
    }
}

/// MATERIAL-HOT (SR1913): the material of the study's body as strong as it is where it is warmest: THE one every factor of safety is read against.
pub fn judged(s: &Study) -> Material {
    s.material.at(material_core::hot::MADE + warmth(s)[1])
}

/// Whether anything warms the study.
pub(crate) fn warmed(s: &Study) -> bool {
    delta(s).is_some() || s.heat.is_some()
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
enum At<'t> {
    /// Nothing changes its temperature.
    Made,
    /// One change all over: its strain, worked out once.
    Uniform([f64; 6]),
    /// Each node's own (K), read at the corners of the elements.
    Corners { at: &'t [f64], tets: &'t [[u32; 10]] },
}

/// FEA-CONDUCTION (SR1736): THE reader of the free thermal strain of ONE body. Its load, its stress (at the Gauss points and at
/// the nodes), its error estimate, the energy near a corner and whether a bond joins unlike bodies all ask here
/// (tests/thermal.rs scans the sources for any other).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Warm<'t> {
    /// The strain of one kelvin (not read, and zero, where nothing warms the body).
    per_k: [f64; 6],
    recalled: bool,
    at: At<'t>,
    /// FEA-BOLT (SR1840): a further even strain, a tightened bolt's; nought in every other body.
    pull: [f64; 6],
}

impl<'t> Warm<'t> {
    /// A body at the temperature it was made at: a strain of zero, exactly.
    pub const MADE: Warm<'static> = Warm { per_k: [0.0; 6], recalled: false, at: At::Made, pull: [0.0; 6] };

    /// The body of `s`.
    pub fn of(s: &Study<'t>) -> Result<Warm<'t>, FeaError> {
        Warm::of_body(s, s.material, s.build.as_ref())
    }

    /// FEA-MULTIMATERIAL (SR1586): each body of `s` in its order, by its own figure.
    pub fn each(s: &Study<'t>) -> Result<Vec<Warm<'t>>, FeaError> {
        s.materials().iter().map(|(m, b)| Warm::of_body(s, m, b.as_ref())).collect()
    }

    fn of_body(s: &Study<'t>, m: &Material, build: Option<&Mat3>) -> Result<Warm<'t>, FeaError> {
        let dt = delta(s);
        if let Some(h) = &s.heat {
            if dt.is_some() {
                return Err(FeaError::HeatAndTemperature);
            }
            if h.at.len() < s.mesh.nodes.len() && h.at.len() != s.mesh.corners as usize {
                return Err(FeaError::Dimension { what: "temperatures", expected: s.mesh.nodes.len(), got: h.at.len() });
            }
            let (per_k, recalled) = free(m, build, 1.0)?;
            return Ok(Warm { per_k, recalled: recalled || h.recalled, at: At::Corners { at: h.at, tets: &s.mesh.tets }, pull: [0.0; 6] });
        }
        let Some(dt) = dt else { return Ok(Warm::MADE) };
        if !dt.is_finite() {
            return Err(FeaError::NonFinite { what: "temperature", index: 0 });
        }
        let ((per_k, recalled), (strain, _)) = (free(m, build, 1.0)?, free(m, build, dt)?);
        Ok(Warm { per_k, recalled, at: At::Uniform(strain), pull: [0.0; 6] })
    }

    /// The body with the even strain `pull` besides.
    pub(crate) fn pulled(mut self, pull: [f64; 6]) -> Warm<'t> {
        self.pull = pull;
        self
    }

    /// The free strain at `xi` of the body's element `e`: the thermal one, and a tightened bolt's.
    pub fn strain(&self, e: usize, xi: [f64; 3]) -> [f64; 6] {
        let warm = self.warm(e, xi);
        if self.pull == [0.0; 6] { warm } else { core::array::from_fn(|k| warm[k] + self.pull[k]) }
    }

    fn warm(&self, e: usize, xi: [f64; 3]) -> [f64; 6] {
        match self.at {
            At::Made => [0.0; 6],
            At::Uniform(strain) => strain,
            At::Corners { at, tets } => {
                let t = |k: usize| at[tets[e][k] as usize];
                let k = (1.0 - xi[0] - xi[1] - xi[2]) * t(0) + xi[0] * t(1) + xi[1] * t(2) + xi[2] * t(3);
                self.per_k.map(|x| x * k)
            }
        }
    }

    /// FEA-WARM-SHARE (SR1907): whether the body has a free strain at all: warmed (evenly by other than nought, or by heat from place to
    /// place), or a tightened bolt.
    pub fn grows(&self) -> bool {
        self.tightened() || !matches!(self.at, At::Made) && self.at != At::Uniform([0.0; 6])
    }

    /// A tightened bolt's body.
    pub(crate) fn tightened(&self) -> bool {
        self.pull != [0.0; 6]
    }

    /// Whether an expansion, or a conductivity behind its temperatures, is recalled.
    pub fn recalled(&self) -> bool {
        self.recalled
    }

    /// Whether two glued bodies grow by different amounts where they meet.
    pub fn unlike(&self, other: &Warm) -> bool {
        let warmed = |w: &Warm| !matches!(w.at, At::Made) && w.at != At::Uniform([0.0; 6]);
        (warmed(self) || warmed(other)) && self.per_k != other.per_k || self.pull != other.pull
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
