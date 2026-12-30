// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The library: the starting set (plain data, each figure as its source publishes it) and the entries a person adds.
//!
//! EVERY builtin figure is [`Provenance::Recalled`] (or derived from one that is): entered from memory of the named document and NOT yet read
//! against it (MEASURE condition (a), SR1323). A figure becomes `Checked { by, date }` by a data edit once a person
//! reads it against the document. A figure that could not be recalled to its printed precision is ABSENT and reading
//! it refuses `MaterialField` by name; the absent fields are listed per entry below.

use alloc::borrow::Cow;
use alloc::string::ToString;
use alloc::vec;
use alloc::vec::Vec;

use crate::MaterialError;
use crate::field::{Basis, Provenance, Sourced};
use crate::material::{Endurance, Isotropic, Material, Model, Wide};
use crate::unit::Unit;

/// A recalled figure; the starting set's literals are finite with non-empty sources, so `ok()` never drops one (the
/// library tests assert every expected field is present).
fn r(published: f64, unit: Unit, basis: Basis, source: &'static str) -> Option<Sourced> {
    Sourced::new(published, unit, basis, source, Provenance::Recalled).ok()
}

/// FEA-FATIGUE (SR1730): a steel's endurance as half its ultimate at a million cycles, the textbook rule for steels up to
/// 1400 MPa (the rule recalled, as the ultimate is). It scatters widely: a mean of smooth polished specimens.
fn half_ultimate(ultimate: f64, unit: Unit) -> Option<Endurance> {
    let rule = Provenance::Derived { rule: Cow::Borrowed("half the recalled ultimate") };
    let strength = Sourced::new(0.5 * ultimate, unit, Basis::Typical, SHIGLEY, rule).ok()?;
    Some(Endurance { strength, cycles: 1e6, limit: true })
}

fn iso(id: &'static str, m: Isotropic) -> Material {
    Material { id: Cow::Borrowed(id), model: Model::Isotropic(m) }
}

/// MATERIAL-BOLTS (SR1912): the steel of a bolt of a property class, by the least yield and ultimate (MPa) its standard asks; the rest as EN 1993 has every
/// carbon steel. Half its ultimate as its endurance is the same rule of thumb as for the other steels, for a polished bar: what a thread does
/// to it is fea_core's root.rs.
fn bolt(id: &'static str, yields: f64, ultimate: f64, source: &'static str, of: &'static str, wide: Option<Wide>) -> Material {
    use Basis::{Minimum as Min, Typical as Typ};
    iso(
        id,
        Isotropic {
            density: r(7850.0, Unit::KgPerM3, Typ, "EN 1991-1-1 Table A.4 (steel)"),
            young: r(210000.0, Unit::MPa, Typ, EN1993),
            poisson: r(0.3, Unit::One, Typ, EN1993),
            yield_strength: r(yields, Unit::MPa, Min, source),
            ultimate: r(ultimate, Unit::MPa, Min, source),
            expansion: r(12.0, Unit::MicroPerK, Typ, EN1993),
            endurance: half_ultimate(ultimate, Unit::MPa),
            conductivity: r(53.3, Unit::WPerMK, Typ, EN1993_CONDUCTS),
            specific_heat: r(439.8, Unit::JPerKgK, Typ, EN1993_HEAT),
            of: Some(of),
            wide,
            hot: Some(&crate::hot::BOLTS),
            warmed: None,
        },
    )
}

/// Class 8.8 over M16.
fn over_m16() -> Option<Wide> {
    let of = |v| r(v, Unit::MPa, Basis::Minimum, "ISO 898-1 (class 8.8, the least, bolts over M16)");
    Some(Wide { over: 16.0, yield_strength: of(660.0)?, ultimate: of(830.0)?, endurance: half_ultimate(830.0, Unit::MPa)? })
}

const EN1993_CONDUCTS: &str = "EN 1993-1-2 (carbon steel: 54 - 0.0333 T, at 20 C)";
const EN1993_HEAT: &str = "EN 1993-1-2 (carbon steel, 425 + 0.773 T and its two smaller terms, at 20 C)";
const C360_ROD: &str = "ASTM B16 (C36000 rod, half hard H02, the least, 12 to 25 mm wide)";
const EN1993: &str = "EN 1993-1-1 §3.2.6 (design values of material coefficients)";
const EN1993_T31: &str = "EN 1993-1-1 Table 3.1 (S235, t <= 40 mm)";
const SHIGLEY: &str = "Shigley's Mechanical Engineering Design (steels: 0.5 of the ultimate)";
const ASM_6061: &str = "ASM Handbook Vol. 2 (typical properties, 6061-T6)";
const A240: &str = "ASTM A240/A240M (304, annealed)";
const SS_HB: &str = "ASM Specialty Handbook: Stainless Steels (304, annealed)";

/// The starting set, in display order.
///
/// An endurance is present for the carbon steels (derived) and al-6061-t6 (recalled), absent for the rest. A conductivity
/// (SR1736, recalled) and a specific heat (SR1800, recalled) are present for every metal but steel-a36, for which none is recalled: they are
/// not s235's copied.
///
/// | id | absent (refuses `MaterialField`) |
/// |---|---|
/// | steel-s235 | none |
/// | steel-a36 | none |
/// | al-6061-t6 | none |
/// | ss-304 | none |
/// | brass-c360 | none |
/// | bolt-8-8, bolt-10-9 | none |
/// | pla, petg, abs, pa6 | young, poisson, yield, ultimate, expansion |
pub fn builtin_materials() -> Vec<Material> {
    use Basis::{Minimum as Min, Typical as Typ};
    vec![
        iso(
            "steel-s235",
            Isotropic {
                density: r(7850.0, Unit::KgPerM3, Typ, "EN 1991-1-1 Table A.4 (steel)"),
                young: r(210000.0, Unit::MPa, Typ, EN1993),
                poisson: r(0.3, Unit::One, Typ, EN1993),
                yield_strength: r(235.0, Unit::MPa, Min, EN1993_T31),
                ultimate: r(360.0, Unit::MPa, Min, EN1993_T31),
                expansion: r(12.0, Unit::MicroPerK, Typ, EN1993),
                endurance: half_ultimate(360.0, Unit::MPa),
                conductivity: r(53.3, Unit::WPerMK, Typ, EN1993_CONDUCTS),
                specific_heat: r(439.8, Unit::JPerKgK, Typ, EN1993_HEAT),
                hot: Some(&crate::hot::CARBON),
                ..Isotropic::default()
            },
        ),
        iso(
            "steel-a36",
            Isotropic {
                density: r(490.0, Unit::LbPerFt3, Typ, "AISC Steel Construction Manual (weight of steel)"),
                young: r(29000.0, Unit::Ksi, Typ, "AISC 360-16 (E = 29,000 ksi)"),
                poisson: r(0.3, Unit::One, Typ, "AISC 360-16 (Poisson's ratio 0.3)"),
                yield_strength: r(36.0, Unit::Ksi, Min, "ASTM A36/A36M (specified minimum yield)"),
                ultimate: r(58.0, Unit::Ksi, Min, "ASTM A36/A36M (tensile 58-80 ksi, the minimum)"),
                expansion: r(6.5e-6, Unit::PerDegF, Typ, "AISC Steel Construction Manual (coefficient of expansion)"),
                endurance: half_ultimate(58.0, Unit::Ksi),
                hot: Some(&crate::hot::CARBON),
                ..Isotropic::default()
            },
        ),
        iso(
            "al-6061-t6",
            Isotropic {
                density: r(2.70, Unit::GPerCm3, Typ, ASM_6061),
                young: r(68.9, Unit::GPa, Typ, ASM_6061),
                poisson: r(0.33, Unit::One, Typ, ASM_6061),
                yield_strength: r(276.0, Unit::MPa, Typ, ASM_6061),
                ultimate: r(310.0, Unit::MPa, Typ, ASM_6061),
                expansion: r(23.6, Unit::MicroPerK, Typ, "ASM Handbook Vol. 2 (6061-T6, mean 20-100 C)"),
                endurance: r(96.5, Unit::MPa, Typ, "ASM Handbook Vol. 2 (6061-T6, rotating beam, 500 million cycles)")
                    .map(|strength| Endurance { strength, cycles: 5e8, limit: false }),
                conductivity: r(167.0, Unit::WPerMK, Typ, ASM_6061),
                specific_heat: r(896.0, Unit::JPerKgK, Typ, ASM_6061),
                hot: Some(&crate::hot::AL_6061),
                ..Isotropic::default()
            },
        ),
        iso(
            "ss-304",
            Isotropic {
                density: r(8.00, Unit::GPerCm3, Typ, SS_HB),
                young: r(193.0, Unit::GPa, Typ, SS_HB),
                poisson: r(0.29, Unit::One, Typ, SS_HB),
                yield_strength: r(205.0, Unit::MPa, Min, A240),
                ultimate: r(515.0, Unit::MPa, Min, A240),
                expansion: r(17.2, Unit::MicroPerK, Typ, "ASM Specialty Handbook: Stainless Steels (304, mean 0 to 100 C)"),
                conductivity: r(16.2, Unit::WPerMK, Typ, SS_HB),
                specific_heat: r(500.0, Unit::JPerKgK, Typ, SS_HB),
                hot: Some(&crate::hot::STAINLESS),
                ..Isotropic::default()
            },
        ),
        iso(
            "brass-c360",
            Isotropic {
                density: r(0.307, Unit::LbPerIn3, Typ, "Copper Development Association, C36000 data"),
                young: r(14000.0, Unit::Ksi, Typ, "Copper Development Association, C36000 data"),
                // MATERIAL-POISSON (SR1738): 14000 / (2 x 5300) - 1 = 0.3208; the source gives G, no ratio.
                poisson: Sourced::new(
                    0.32,
                    Unit::One,
                    Typ,
                    "Copper Development Association, C36000 data (E 14,000 ksi, G 5,300 ksi)",
                    Provenance::Derived { rule: Cow::Borrowed("from the recalled moduli E and G") },
                )
                .ok(),
                yield_strength: r(170.0, Unit::MPa, Min, C360_ROD),
                ultimate: r(380.0, Unit::MPa, Min, C360_ROD),
                expansion: r(20.5, Unit::MicroPerK, Typ, "Copper Development Association, C36000 data (mean 20 to 300 C)"),
                of: Some("half hard rod to 25 mm wide"),
                conductivity: r(115.0, Unit::WPerMK, Typ, "Copper Development Association, C36000 data"),
                specific_heat: r(380.0, Unit::JPerKgK, Typ, "Copper Development Association, C36000 data"),
                ..Isotropic::default()
            },
        ),
        bolt("bolt-8-8", 640.0, 800.0, "ISO 898-1 (class 8.8, the least, bolts to M16)", "a bolt to 16 mm wide, 660 and 830 MPa in a wider one", over_m16()),
        bolt("bolt-10-9", 940.0, 1040.0, "ISO 898-1 (class 10.9, the least)", "a bolt", None),
        iso(
            "pla",
            Isotropic {
                density: r(1.24, Unit::GPerCm3, Typ, "NatureWorks Ingeo 4043D technical data sheet (specific gravity)"),
                ..Isotropic::default()
            },
        ),
        iso(
            "petg",
            Isotropic {
                density: r(1.27, Unit::GPerCm3, Typ, "Eastman Eastar Copolyester 6763 data sheet (specific gravity)"),
                ..Isotropic::default()
            },
        ),
        iso(
            "abs",
            Isotropic {
                density: r(1.04, Unit::GPerCm3, Typ, "INEOS Styrolution Terluran GP-35 data sheet (ISO 1183)"),
                ..Isotropic::default()
            },
        ),
        iso(
            "pa6",
            Isotropic {
                density: r(1.13, Unit::GPerCm3, Typ, "BASF Ultramid B3S data sheet (ISO 1183)"),
                ..Isotropic::default()
            },
        ),
    ]
}

/// The materials a study can pick from: the starting set and the entries a person adds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Library {
    entries: Vec<Material>,
}

impl Library {
    /// An empty library.
    pub fn new() -> Library {
        Library { entries: Vec::new() }
    }

    /// The starting set ([`builtin_materials`]).
    pub fn builtin() -> Library {
        Library { entries: builtin_materials() }
    }

    /// The entries, in order.
    pub fn iter(&self) -> core::slice::Iter<'_, Material> {
        self.entries.iter()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The entry `id`; refuses `UnknownMaterial { id }`.
    pub fn get(&self, id: &str) -> Result<&Material, MaterialError> {
        self.entries.iter().find(|m| m.id == id).ok_or_else(|| MaterialError::UnknownMaterial { id: id.to_string() })
    }

    /// Add an entry: it passes [`Material::check`] first; an id already held refuses `Duplicate { id }`.
    pub fn add(&mut self, m: Material) -> Result<(), MaterialError> {
        if self.entries.iter().any(|e| e.id == m.id) {
            return Err(MaterialError::Duplicate { id: m.id.to_string() });
        }
        m.check()?;
        self.entries.push(m);
        Ok(())
    }
}
