// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! A material: its id and its model (isotropic, or transversely isotropic about the build axis z), each field an
//! optional [`Sourced`] — absent when no source is named — and the checks every entry passes before it is used.

use alloc::borrow::Cow;
use alloc::string::{String, ToString};

use crate::MaterialError;
use crate::field::{Field, Sourced};
use crate::unit::Kind;

/// An isotropic material (metals, and a filament's bulk datasheet). The shear modulus is derived, E / (2 (1 + nu)).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Isotropic {
    pub density: Option<Sourced>,
    pub young: Option<Sourced>,
    pub poisson: Option<Sourced>,
    pub yield_strength: Option<Sourced>,
    pub ultimate: Option<Sourced>,
    pub expansion: Option<Sourced>,
    pub endurance: Option<Endurance>,
    pub conductivity: Option<Sourced>,
    pub specific_heat: Option<Sourced>,
    /// MATERIAL-BOLTS (SR1912): what its strengths are of, where a person would not guess it (a bolt, a rod to some width).
    pub of: Option<&'static str>,
    /// A bolt steel's strengths in a bolt wider than some.
    pub wide: Option<Wide>,
    /// MATERIAL-HOT (SR1913): what is left of its strength when warm; and that it is warm ([`Material::at`]).
    pub hot: Option<&'static crate::hot::Hot>,
    pub warmed: Option<crate::hot::Warmed>,
}

/// MATERIAL-BOLTS (SR1912): the strengths of a bolt wider than `over` (mm).
#[derive(Clone, Debug, PartialEq)]
pub struct Wide {
    pub over: f64,
    pub yield_strength: Sourced,
    pub ultimate: Sourced,
    pub endurance: Endurance,
}

/// FEA-FATIGUE (SR1730): what a material bears swung equally both ways, on a smooth polished specimen.
#[derive(Clone, Debug, PartialEq)]
pub struct Endurance {
    pub strength: Sourced,
    /// The cycles the figure is for.
    pub cycles: f64,
    /// The curve is flat past them (steels); false: it goes on falling, there is no endurance limit (aluminium).
    pub limit: bool,
}

/// How the coupons behind a transversely isotropic entry were printed (descriptive data, carried with the entry).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PrintBasis {
    pub layer_mm: f64,
    pub nozzle_mm: f64,
    pub perimeters: u32,
    pub infill: f64,
    pub orientation: Cow<'static, str>,
}

/// A transversely isotropic material: a printed part, isotropic in the layer plane (x, y), different across the
/// layers (z). Five independent elastic constants (E_xy, E_z, nu_xy, nu_xz, G_xz); the in-plane shear modulus is
/// derived, E_xy / (2 (1 + nu_xy)), and nu_zx = nu_xz E_z / E_xy is the reciprocal relation. No yield: printed
/// polymers are rated by strength (plan §3.1).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Transverse {
    pub density: Option<Sourced>,
    pub young_xy: Option<Sourced>,
    pub young_z: Option<Sourced>,
    pub poisson_xy: Option<Sourced>,
    pub poisson_xz: Option<Sourced>,
    pub shear_xz: Option<Sourced>,
    pub ultimate_xy: Option<Sourced>,
    pub ultimate_z: Option<Sourced>,
    pub expansion_xy: Option<Sourced>,
    pub expansion_z: Option<Sourced>,
    pub print: PrintBasis,
    /// MATERIAL-HOT (SR1913): it is warm ([`Material::at`]).
    pub warmed: Option<crate::hot::Warmed>,
}

/// The constitutive model of an entry.
#[derive(Clone, Debug, PartialEq)]
pub enum Model {
    Isotropic(Isotropic),
    Transverse(Transverse),
}

impl Model {
    /// The fields of this model, in display order.
    pub fn fields(&self) -> &'static [Field] {
        match self {
            Model::Isotropic(_) => &Field::ISOTROPIC,
            Model::Transverse(_) => &Field::TRANSVERSE,
        }
    }
}

/// A library entry.
#[derive(Clone, Debug, PartialEq)]
pub struct Material {
    pub id: Cow<'static, str>,
    pub model: Model,
}

impl Material {
    /// The slot of `field` in this entry's model: `Ok(None)` when absent, `FieldNotInModel` when the field belongs to
    /// the other model.
    fn slot(&self, field: Field) -> Result<Option<&Sourced>, MaterialError> {
        let s = match (&self.model, field) {
            (Model::Isotropic(m), Field::Density) => &m.density,
            (Model::Isotropic(m), Field::Young) => &m.young,
            (Model::Isotropic(m), Field::Poisson) => &m.poisson,
            (Model::Isotropic(m), Field::Yield) => &m.yield_strength,
            (Model::Isotropic(m), Field::Ultimate) => &m.ultimate,
            (Model::Isotropic(m), Field::Expansion) => &m.expansion,
            (Model::Isotropic(m), Field::Conductivity) => &m.conductivity,
            (Model::Isotropic(m), Field::SpecificHeat) => &m.specific_heat,
            (Model::Isotropic(m), Field::Endurance) => return Ok(m.endurance.as_ref().map(|e| &e.strength)),
            (Model::Transverse(m), Field::Density) => &m.density,
            (Model::Transverse(m), Field::YoungXy) => &m.young_xy,
            (Model::Transverse(m), Field::YoungZ) => &m.young_z,
            (Model::Transverse(m), Field::PoissonXy) => &m.poisson_xy,
            (Model::Transverse(m), Field::PoissonXz) => &m.poisson_xz,
            (Model::Transverse(m), Field::ShearXz) => &m.shear_xz,
            (Model::Transverse(m), Field::UltimateXy) => &m.ultimate_xy,
            (Model::Transverse(m), Field::UltimateZ) => &m.ultimate_z,
            (Model::Transverse(m), Field::ExpansionXy) => &m.expansion_xy,
            (Model::Transverse(m), Field::ExpansionZ) => &m.expansion_z,
            _ => return Err(MaterialError::FieldNotInModel { id: self.id.to_string(), field }),
        };
        Ok(s.as_ref())
    }

    /// MATERIAL-BOLTS (SR1912): this steel in a bolt `d` mm wide.
    pub fn in_bolt(&self, d: f64) -> Material {
        let mut m = self.clone();
        if let Model::Isotropic(i) = &mut m.model {
            if let Some(w) = i.wide.clone().filter(|w| d > w.over) {
                (i.yield_strength, i.ultimate, i.endurance) = (Some(w.yield_strength), Some(w.ultimate), Some(w.endurance));
            }
        }
        m
    }

    /// The sourced value of `field`; refuses `MaterialField { id, field }` when the entry carries it absent and
    /// `FieldNotInModel` when the field is not one of this model's.
    pub fn field(&self, field: Field) -> Result<&Sourced, MaterialError> {
        self.slot(field)?.ok_or_else(|| self.gone(field).unwrap_or_else(|| MaterialError::MaterialField { id: self.id.to_string(), field }))
    }

    /// Whether the entry carries a sourced value for `field` (false for another model's field).
    pub fn has(&self, field: Field) -> bool {
        matches!(self.slot(field), Ok(Some(_)))
    }

    pub(crate) fn id_string(&self) -> String {
        self.id.to_string()
    }

    /// The internal value of `field` (refusing as [`Material::field`]).
    pub(crate) fn v(&self, field: Field) -> Result<f64, MaterialError> {
        Ok(self.field(field)?.value())
    }

    /// Every check an entry passes before a library holds it or a result is built from it, each failure a named
    /// refusal; no epsilon: strict inequalities and exact (bitwise) equalities only.
    ///
    /// 1. `UnitKind`: each present field's unit is of the field's kind.
    /// 2. `NonPhysical`: density, moduli, strengths and expansions above zero.
    /// 3. `PoissonBounds`: isotropic -1 < nu < 0.5 (Timoshenko & Goodier, Theory of Elasticity §6: K > 0, G > 0).
    /// 4. `UltimateBelowYield`: S_u >= S_y when both are present.
    ///    FEA-FATIGUE (SR1730): an endurance under the ultimate, for more than 1,000 cycles (`NonPhysical` with the figure).
    /// 5. When every elastic constant is present: `NotPositiveDefinite` (the compliance's smallest eigenvalue by
    ///    `geom_core::linalg::jacobi_sym` above zero) and `NotReciprocal` (compliance and stiffness symmetric, bitwise).
    pub fn check(&self) -> Result<(), MaterialError> {
        let id = self.id_string();
        for &f in self.model.fields() {
            let Some(s) = self.slot(f)? else { continue };
            if s.unit().kind() != f.kind() {
                return Err(MaterialError::UnitKind { id, field: f, unit: s.unit() });
            }
            if f.kind() != Kind::Ratio && !(s.value() > 0.0) {
                return Err(MaterialError::NonPhysical { id, field: f, value: s.value() });
            }
        }
        if let Model::Isotropic(m) = &self.model {
            if let Some(nu) = &m.poisson {
                let v = nu.value();
                if !(v > -1.0 && v < 0.5) {
                    return Err(MaterialError::PoissonBounds { id, field: Field::Poisson, value: v });
                }
            }
            if let (Some(y), Some(u)) = (&m.yield_strength, &m.ultimate) {
                if u.value() < y.value() {
                    return Err(MaterialError::UltimateBelowYield { id, yield_mpa: y.value(), ultimate_mpa: u.value() });
                }
            }
        }
        if let Model::Isotropic(Isotropic { endurance: Some(e), ultimate, .. }) = &self.model {
            let wrong = |value| Err(MaterialError::NonPhysical { id: self.id_string(), field: Field::Endurance, value });
            if !(e.cycles.is_finite() && e.cycles > 1e3) {
                return wrong(e.cycles);
            }
            if ultimate.as_ref().is_some_and(|u| !(e.strength.value() < u.value())) {
                return wrong(e.strength.value());
            }
        }
        if self.elastic_complete() {
            let s = self.compliance_raw()?;
            crate::matrix::reciprocal(&id, &s)?;
            let (vals, _) = geom_core::linalg::jacobi_sym(&crate::matrix::flat(&s), 6);
            let min = vals.first().copied().unwrap_or(f64::NAN);
            if !(min > 0.0) {
                return Err(MaterialError::NotPositiveDefinite { id, min_eigen: min });
            }
            let c = self.stiffness_raw()?;
            crate::matrix::reciprocal(&id, &c)?;
        }
        Ok(())
    }

    /// True when every elastic constant of the model is present.
    pub(crate) fn elastic_complete(&self) -> bool {
        match &self.model {
            Model::Isotropic(m) => m.young.is_some() && m.poisson.is_some(),
            Model::Transverse(m) => {
                m.young_xy.is_some()
                    && m.young_z.is_some()
                    && m.poisson_xy.is_some()
                    && m.poisson_xz.is_some()
                    && m.shear_xz.is_some()
            }
        }
    }
}
