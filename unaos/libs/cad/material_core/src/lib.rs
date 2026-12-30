// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! `material_core` — the materials library and the constitutive matrices a Vug study runs on (VUGMATERIALS, LEDGER
//! SR1323; plan arc A1).
//!
//! CHARTER: Vug — shared-core. Vug (`handlers/vug`, CODEX §2 3D, "CAD viewing, editing, and CAM/Slicing") owns CAD and
//! its materials analysis; this crate is the part both faces link through the face core (BP-handlers-4, BP-vug-4):
//! pure, f64 (BP-vug-1), no geometric comparison and therefore no `Tol` and no epsilon of its own (BP-vug-2): every
//! run-time check is a strict inequality or an exact (bitwise) equality.
//!
//! * Data, never invented numbers: every field is a [`Sourced`] value — the PUBLISHED figure, its [`Unit`], its
//!   [`Basis`] (typical / minimum / measured), the named source, and its [`Provenance`] (`Recalled` until a person
//!   checks it against the document, then `Checked { by, date }`; `Derived { rule }` from such a figure). A field without a source is ABSENT and reading it
//!   refuses [`MaterialError::MaterialField`] by name. Every result built from a recalled figure says so
//!   ([`Derived::recalled`], [`Strength::recalled`]).
//! * Units: the consistent mm-N-s-tonne system inside (stress MPa = N/mm², density t/mm³, expansion 1/K); conversion
//!   factors are the exact defining products of NIST SP 811 App. B (1 lb = 0.45359237 kg, 1 lbf = 1 lb x 9.80665
//!   m/s², 1 in = 25.4 mm, a degree Fahrenheit interval = 5/9 K).
//! * [`Material::compliance`] / [`Material::stiffness`]: isotropic and transversely isotropic (build axis z), Voigt
//!   order [xx, yy, zz, yz, zx, xy] with engineering shear strain, both in closed form and symmetric by construction;
//!   [`Material::check`] refuses by name a figure out of its physical range, a non-positive-definite compliance (its
//!   smallest eigenvalue by `geom_core::linalg::jacobi_sym`) and a non-reciprocal (asymmetric) matrix.
//! * [`rotate_stiffness`]: the Bond transformation into the part frame for a build orientation.
//! * [`Material::design_strength`]: the strength a factor of safety divides — for a printed part the weakest known
//!   strength, with the `printed:` line saying what was assumed; infill below solid refused by name.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod field;
pub mod hot; // MATERIAL-HOT (SR1913)
pub mod library;
pub mod material;
pub mod matrix;
pub mod strength;
pub mod unit;

use alloc::string::String;
use core::fmt;

pub use field::{Basis, Field, Provenance, Sourced};
pub use geom_core::Mat3;
pub use library::{Library, builtin_materials};
pub use material::{Endurance, Isotropic, Material, Model, PrintBasis, Transverse, Wide};
pub use matrix::{Derived, Voigt6, rotate_stiffness};
pub use strength::{Process, Strength, StrengthNote};
pub use unit::{Kind, Unit};

/// Why a material, a field or a request cannot be answered: the named refusal every fn returns instead of a panic or
/// a wrong number.
#[derive(Clone, Debug, PartialEq)]
pub enum MaterialError {
    /// The field has no sourced value in this entry (the entry carries it ABSENT rather than an invented number).
    MaterialField { id: String, field: Field },
    /// MATERIAL-HOT (SR1913): the metal is at `at` (C) and nobody here says how strong it is there: its figures go to `to`, or it has none for a warm one.
    Hot { id: String, field: Field, at: f64, to: Option<f64> },
    /// The field belongs to the other model (a transversely isotropic field asked of an isotropic entry, or back).
    FieldNotInModel { id: String, field: Field },
    /// A figure outside the range this library models: a density, modulus or strength not above zero, or a thermal
    /// expansion not above zero (materials with negative expansion exist; this library does not model them).
    NonPhysical { id: String, field: Field, value: f64 },
    /// An isotropic Poisson ratio outside -1 < nu < 0.5 (bulk and shear moduli would not both be positive).
    PoissonBounds { id: String, field: Field, value: f64 },
    /// An ultimate strength below the yield strength.
    UltimateBelowYield { id: String, yield_mpa: f64, ultimate_mpa: f64 },
    /// The compliance matrix is not positive definite (its smallest eigenvalue, in 1/MPa, is not above zero).
    NotPositiveDefinite { id: String, min_eigen: f64 },
    /// The compliance or stiffness matrix is not symmetric in slot (i, j) (Maxwell-Betti reciprocity).
    NotReciprocal { id: String, i: usize, j: usize },
    /// A field given in a unit of the wrong kind (a density in MPa).
    UnitKind { id: String, field: Field, unit: Unit },
    /// A source, or a check's `by` / `date`, that is empty: `what` names which.
    EmptySource { what: &'static str },
    /// A published figure that is not finite, or whose conversion into the internal unit is not finite.
    NonFinite { value: f64 },
    /// A printed part whose infill is below solid: strength of a cellular part is not modelled (plan §3.1).
    InfillBelowSolid { density: f64 },
    /// An infill fraction outside (0, 1] or not finite.
    InfillOutOfRange { density: f64 },
    /// `Library::add` of an id the library already holds.
    Duplicate { id: String },
    /// `Library::get` of an id the library does not hold.
    UnknownMaterial { id: String },
}

impl fmt::Display for MaterialError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MaterialError::MaterialField { id, field } => {
                write!(f, "MaterialField: {} has no sourced {}", id, field.name())
            }
            MaterialError::Hot { id, field: Field::Endurance, at, .. } => {
                write!(f, "Hot: {id} is at {at:.0} C, and no figure for how it lasts under a swinging load is given over {:.0} C", hot::SWINGS_TO)
            }
            MaterialError::Hot { id, at, to: Some(to), .. } => write!(f, "Hot: how strong {id} is at {at:.0} C is not known here, only to {to:.0} C"),
            MaterialError::Hot { id, at, to: None, .. } => {
                write!(f, "Hot: how strong {id} is at {at:.0} C is not known here: nothing is held of what warmth takes from it, and that is let be to {:.0} C only", hot::MADE + hot::NEAR)
            }
            MaterialError::FieldNotInModel { id, field } => {
                write!(f, "FieldNotInModel: {} is not a field of {}'s model", field.name(), id)
            }
            MaterialError::NonPhysical { id, field, value } => match field.kind() {
                Kind::Expansion => write!(
                    f,
                    "NonPhysical: {} {} = {} 1/K; this library does not model a thermal expansion at or below zero",
                    id,
                    field.name(),
                    value
                ),
                _ if *field == Field::Endurance && *value > 0.0 => write!(
                    f,
                    "NonPhysical: {id} endurance {value}: it is a stress under the ultimate, for more than 1000 cycles"
                ),
                _ => write!(f, "NonPhysical: {} {} = {} is not above zero", id, field.name(), value),
            },
            MaterialError::PoissonBounds { id, field, value } => {
                write!(f, "PoissonBounds: {} {} = {} is outside -1 < nu < 0.5", id, field.name(), value)
            }
            MaterialError::UltimateBelowYield { id, yield_mpa, ultimate_mpa } => {
                write!(f, "UltimateBelowYield: {} ultimate {} MPa < yield {} MPa", id, ultimate_mpa, yield_mpa)
            }
            MaterialError::NotPositiveDefinite { id, min_eigen } => {
                write!(f, "NotPositiveDefinite: {} compliance smallest eigenvalue {} 1/MPa", id, min_eigen)
            }
            MaterialError::NotReciprocal { id, i, j } => write!(f, "NotReciprocal: {} slot ({}, {})", id, i, j),
            MaterialError::UnitKind { id, field, unit } => {
                write!(f, "UnitKind: {} {} given in {}", id, field.name(), unit.symbol())
            }
            MaterialError::EmptySource { what } => write!(f, "EmptySource: {} is empty", what),
            MaterialError::NonFinite { value } => write!(f, "NonFinite: {}", value),
            MaterialError::InfillBelowSolid { density } => {
                write!(f, "InfillBelowSolid: infill {} is below solid; a cellular part's strength is not modelled", density)
            }
            MaterialError::InfillOutOfRange { density } => write!(f, "InfillOutOfRange: infill {} is outside (0, 1]", density),
            MaterialError::Duplicate { id } => write!(f, "Duplicate: {}", id),
            MaterialError::UnknownMaterial { id } => write!(f, "UnknownMaterial: {}", id),
        }
    }
}
