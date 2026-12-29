// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! A material field: the published figure with its unit, basis, source and provenance ([`Sourced`]), and the field
//! names refusals carry ([`Field`]).

use alloc::borrow::Cow;
use alloc::format;
use alloc::string::String;

use crate::MaterialError;
use crate::unit::{Kind, Unit};

/// What a figure stands for (plan §3.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Basis {
    /// A typical (handbook, datasheet, or a code's nominal design) value.
    Typical,
    /// A specified minimum: a design allowable.
    Minimum,
    /// Measured on coupons, with the report named in the source.
    Measured,
}

impl Basis {
    /// The word a face prints.
    pub fn word(self) -> &'static str {
        match self {
            Basis::Typical => "typical",
            Basis::Minimum => "minimum",
            Basis::Measured => "measured",
        }
    }
}

/// Whether a figure has been checked against the document its source names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Provenance {
    /// Entered from memory of the named document, not yet read against it. Usable; every result built from it says so.
    Recalled,
    /// FEA-FATIGUE (SR1730): worked out by `rule` from another figure of the entry, itself not checked: "half the recalled ultimate".
    Derived { rule: Cow<'static, str> },
    /// Read against the named document by `by` on `date`.
    Checked { by: Cow<'static, str>, date: Cow<'static, str> },
}

/// One field's value: the figure as the source publishes it, its unit, the internal value derived from them, the
/// basis, the source and the provenance. Built only by [`Sourced::new`], so the internal value always IS the
/// published figure converted.
#[derive(Clone, Debug, PartialEq)]
pub struct Sourced {
    value: f64,
    published: f64,
    unit: Unit,
    basis: Basis,
    source: Cow<'static, str>,
    provenance: Provenance,
}

impl Sourced {
    /// A sourced figure. Refuses a published figure (or its conversion) that is not finite, and an empty source or an
    /// empty `Checked` by / date, by name. The unit's KIND is checked against the field it is put in by
    /// [`crate::Material::check`] (`UnitKind`).
    pub fn new(
        published: f64,
        unit: Unit,
        basis: Basis,
        source: impl Into<Cow<'static, str>>,
        provenance: Provenance,
    ) -> Result<Sourced, MaterialError> {
        if !published.is_finite() {
            return Err(MaterialError::NonFinite { value: published });
        }
        let value = unit.to_internal(published);
        if !value.is_finite() {
            return Err(MaterialError::NonFinite { value });
        }
        let source = source.into();
        if source.trim().is_empty() {
            return Err(MaterialError::EmptySource { what: "source" });
        }
        if matches!(&provenance, Provenance::Derived { rule } if rule.trim().is_empty()) {
            return Err(MaterialError::EmptySource { what: "rule" });
        }
        if let Provenance::Checked { by, date } = &provenance {
            if by.trim().is_empty() {
                return Err(MaterialError::EmptySource { what: "checked by" });
            }
            if date.trim().is_empty() {
                return Err(MaterialError::EmptySource { what: "checked date" });
            }
        }
        Ok(Sourced { value, published, unit, basis, source, provenance })
    }

    /// MATERIAL-HOT (SR1913): `k` times the figure, from where it was from.
    pub(crate) fn times(self, k: f64) -> Sourced {
        Sourced { value: k * self.value, published: k * self.published, ..self }
    }

    /// The value in the internal unit of its kind (MPa, t/mm³, 1/K, N/(s K), 1).
    pub fn value(&self) -> f64 {
        self.value
    }
    /// The figure as the source publishes it, in [`Sourced::unit`].
    pub fn published(&self) -> f64 {
        self.published
    }
    pub fn unit(&self) -> Unit {
        self.unit
    }
    pub fn basis(&self) -> Basis {
        self.basis
    }
    pub fn source(&self) -> &str {
        &self.source
    }
    pub fn provenance(&self) -> &Provenance {
        &self.provenance
    }
    /// True until the figure is checked against its document (one derived from an unchecked figure is not checked).
    pub fn is_recalled(&self) -> bool {
        !matches!(self.provenance, Provenance::Checked { .. })
    }

    /// Where the figure comes from, in the words a face puts beside it; None once it is checked.
    pub fn origin(&self) -> Option<String> {
        match &self.provenance {
            Provenance::Recalled => Some(String::from("recalled")),
            Provenance::Derived { rule } => Some(format!("derived: {rule}")),
            Provenance::Checked { .. } => None,
        }
    }

    /// The face's source line: `<published> <unit> <basis> — <source> (<provenance>)`.
    pub fn line(&self) -> String {
        let prov = match &self.provenance {
            Provenance::Recalled => String::from("recalled, not yet checked against the document"),
            Provenance::Derived { rule } => format!("derived: {rule}"),
            Provenance::Checked { by, date } => format!("checked against the document by {} on {}", by, date),
        };
        format!("{} {} {} — {} ({})", self.published, self.unit.symbol(), self.basis.word(), self.source, prov)
    }
}

/// A material field, by the name refusals and faces carry. The transversely isotropic fields are for a printed
/// part with build axis z (plan §3.1): `_xy` in the layer plane, `_z` across the layers; `poisson_xz` is the
/// contraction along z per strain along x under a stress along x (`S13 = -nu_xz / E_xy`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Density,
    Young,
    Poisson,
    Yield,
    Ultimate,
    Expansion,
    /// FEA-FATIGUE (SR1730): the fully reversed stress borne for the cycles its [`crate::Endurance`] names.
    Endurance,
    /// FEA-CONDUCTION (SR1736): the heat it lets through, at room temperature.
    Conductivity,
    /// FEA-WARMING (SR1800): the heat a kilogram takes up a kelvin, at room temperature.
    SpecificHeat,
    YoungXy,
    YoungZ,
    PoissonXy,
    PoissonXz,
    ShearXz,
    UltimateXy,
    UltimateZ,
    ExpansionXy,
    ExpansionZ,
}

impl Field {
    /// The isotropic model's fields, in display order.
    pub const ISOTROPIC: [Field; 9] =
        [Field::Density, Field::Young, Field::Poisson, Field::Yield, Field::Ultimate, Field::Expansion, Field::Endurance, Field::Conductivity, Field::SpecificHeat];
    /// The transversely isotropic model's fields, in display order.
    pub const TRANSVERSE: [Field; 10] = [
        Field::Density,
        Field::YoungXy,
        Field::YoungZ,
        Field::PoissonXy,
        Field::PoissonXz,
        Field::ShearXz,
        Field::UltimateXy,
        Field::UltimateZ,
        Field::ExpansionXy,
        Field::ExpansionZ,
    ];

    /// The stable name refusals and faces print.
    pub fn name(self) -> &'static str {
        match self {
            Field::Density => "density",
            Field::Young => "young",
            Field::Poisson => "poisson",
            Field::Yield => "yield",
            Field::Ultimate => "ultimate",
            Field::Expansion => "expansion",
            Field::Endurance => "endurance",
            Field::Conductivity => "conductivity",
            Field::SpecificHeat => "specific heat",
            Field::YoungXy => "young_xy",
            Field::YoungZ => "young_z",
            Field::PoissonXy => "poisson_xy",
            Field::PoissonXz => "poisson_xz",
            Field::ShearXz => "shear_xz",
            Field::UltimateXy => "ultimate_xy",
            Field::UltimateZ => "ultimate_z",
            Field::ExpansionXy => "expansion_xy",
            Field::ExpansionZ => "expansion_z",
        }
    }

    /// The kind of unit the field takes.
    pub fn kind(self) -> Kind {
        match self {
            Field::Density => Kind::Density,
            Field::Poisson | Field::PoissonXy | Field::PoissonXz => Kind::Ratio,
            Field::Expansion | Field::ExpansionXy | Field::ExpansionZ => Kind::Expansion,
            Field::Conductivity => Kind::Conductivity,
            Field::SpecificHeat => Kind::SpecificHeat,
            _ => Kind::Stress,
        }
    }
}
