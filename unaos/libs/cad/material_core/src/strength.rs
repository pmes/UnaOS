// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The design strength: the strength a factor of safety divides, and what a printed part's result must say about it
//! (plan §3.1). A fused-filament part is weaker across its layers than along them and the filament's datasheet does
//! not say by how much, so: the weakest stored strength is used, the `printed:` line names what was assumed, and an
//! infill below solid is refused by name until a cellular model with its own benchmark exists.

use alloc::format;
use alloc::string::String;

use crate::MaterialError;
use crate::field::{Basis, Field};
use crate::material::{Material, Model};

/// How the part is made.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Process {
    /// Bulk material: machined, cast, wrought.
    Solid,
    /// Fused-filament printed, `infill` the fraction in (0, 1] (make_core's slice density; 1 = solid).
    Printed { infill: f64 },
}

/// What a strength assumes, for the result line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StrengthNote {
    /// Bulk material: nothing to say.
    Bulk,
    /// A printed part whose entry carries an across-layer strength (MPa); the weakest stored strength was used.
    AcrossLayer(f64),
    /// A printed part whose entry carries no across-layer strength: the factor of safety is an upper bound.
    NoInterlayer,
}

impl StrengthNote {
    /// The result line plan §3.1 names, or `None` for bulk material.
    pub fn line(&self) -> Option<String> {
        match self {
            StrengthNote::Bulk => None,
            StrengthNote::AcrossLayer(v) => Some(format!("printed: across-layer strength assumed = {} MPa", v)),
            StrengthNote::NoInterlayer => {
                Some(String::from("printed: no interlayer data, factor of safety is an upper bound"))
            }
        }
    }
}

/// The strength used (MPa), the field it came from, its basis, the note, and whether its figure is still recalled.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Strength {
    pub value: f64,
    pub field: Field,
    pub basis: Basis,
    pub note: StrengthNote,
    pub recalled: bool,
    /// MATERIAL-HOT (SR1913): the temperature (C) it is of; None: room temperature.
    pub at: Option<f64>,
}

impl Material {
    /// The design strength for `process`. Runs [`Material::check`] first. A printed infill below 1 refuses
    /// `InfillBelowSolid { density }`; one outside (0, 1] or not finite refuses `InfillOutOfRange { density }`.
    /// Isotropic: the yield strength when sourced (the ductile criterion), else the ultimate (the brittle criterion),
    /// else `MaterialField { ultimate }`; used printed, the note is `NoInterlayer` (a filament datasheet says nothing
    /// across layers). Transversely isotropic: the weakest of ultimate_xy and ultimate_z that is sourced; with
    /// ultimate_z the note is `AcrossLayer(ultimate_z)`, with only ultimate_xy it is `NoInterlayer`; neither refuses
    /// `MaterialField { ultimate_xy }`.
    pub fn design_strength(&self, process: Process) -> Result<Strength, MaterialError> {
        self.check()?;
        let printed = match process {
            Process::Solid => false,
            Process::Printed { infill } => {
                if !(infill.is_finite() && infill > 0.0 && infill <= 1.0) {
                    return Err(MaterialError::InfillOutOfRange { density: infill });
                }
                if infill < 1.0 {
                    return Err(MaterialError::InfillBelowSolid { density: infill });
                }
                true
            }
        };
        let pick = |f: Field, note: StrengthNote| -> Result<Strength, MaterialError> {
            let s = self.field(f)?;
            Ok(Strength { value: s.value(), field: f, basis: s.basis(), note, recalled: s.is_recalled(), at: self.warmed().map(|w| w.at) })
        };
        match &self.model {
            Model::Isotropic(m) => {
                let note = if printed { StrengthNote::NoInterlayer } else { StrengthNote::Bulk };
                if m.yield_strength.is_some() { pick(Field::Yield, note) } else { pick(Field::Ultimate, note) }
            }
            Model::Transverse(m) => match (&m.ultimate_xy, &m.ultimate_z) {
                (Some(xy), Some(z)) => {
                    let note = StrengthNote::AcrossLayer(z.value());
                    if xy.value() < z.value() { pick(Field::UltimateXy, note) } else { pick(Field::UltimateZ, note) }
                }
                (None, Some(z)) => pick(Field::UltimateZ, StrengthNote::AcrossLayer(z.value())),
                (Some(_), None) => pick(Field::UltimateXy, StrengthNote::NoInterlayer),
                (None, None) => pick(Field::UltimateXy, StrengthNote::NoInterlayer),
            },
        }
    }
}
