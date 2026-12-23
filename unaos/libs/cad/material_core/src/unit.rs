// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! Units of the quantities a material carries, and their exact conversion into the internal mm-N-s-tonne system.
//!
//! Internal units (plan §3.1): stress MPa (= N/mm²), density t/mm³ (1 N = 1 t·mm/s²), expansion 1/K, conductivity N/(s K), specific heat mm²/(s² K),
//! ratios 1.
//! Lengths are geom_core's millimetres and are not a unit here. Every factor is written as the product of exact
//! definitions (NIST SP 811 (2008) App. B; the pound and the inch by the 1959 international agreement, the
//! pound-force by the standard gravity 9.80665 m/s²), never as a rounded constant.

/// The kind of quantity a unit measures; a field accepts only units of its own kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Stress,
    Density,
    Expansion,
    /// FEA-CONDUCTION (SR1736)
    Conductivity,
    /// FEA-WARMING (SR1800): the heat a kilogram takes up a kelvin.
    SpecificHeat,
    Ratio,
}

/// A unit a published figure may be given in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    /// N/mm² — internal.
    MPa,
    GPa,
    Pa,
    /// pound-force per square inch.
    Psi,
    /// 1000 psi.
    Ksi,
    /// 10^6 psi.
    Msi,
    /// tonne per cubic millimetre — internal.
    TonnePerMm3,
    KgPerM3,
    GPerCm3,
    LbPerIn3,
    LbPerFt3,
    /// per kelvin — internal.
    PerK,
    /// per degree Fahrenheit (an interval: 1 °F = 5/9 K).
    PerDegF,
    /// 10^-6 per kelvin (µm/m·K).
    MicroPerK,
    /// W/(m K), the same number in the internal N/(s K).
    WPerMK,
    /// J/(kg K).
    JPerKgK,
    /// a dimensionless ratio — internal.
    One,
}

/// 1 lb in tonnes (0.45359237 kg exactly).
const LB_T: f64 = 0.45359237e-3;
/// 1 lbf in newtons: 1 lb x 9.80665 m/s² (= 4.4482216152605 N).
const LBF_N: f64 = 0.45359237 * 9.80665;
/// 1 in in millimetres.
const IN_MM: f64 = 25.4;
/// 1 ft in millimetres.
const FT_MM: f64 = 12.0 * 25.4;

impl Unit {
    /// Every unit, for tables and tests.
    pub const ALL: [Unit; 17] = [
        Unit::MPa,
        Unit::GPa,
        Unit::Pa,
        Unit::Psi,
        Unit::Ksi,
        Unit::Msi,
        Unit::TonnePerMm3,
        Unit::KgPerM3,
        Unit::GPerCm3,
        Unit::LbPerIn3,
        Unit::LbPerFt3,
        Unit::PerK,
        Unit::PerDegF,
        Unit::MicroPerK,
        Unit::WPerMK,
        Unit::JPerKgK,
        Unit::One,
    ];

    /// What the unit measures.
    pub fn kind(self) -> Kind {
        match self {
            Unit::MPa | Unit::GPa | Unit::Pa | Unit::Psi | Unit::Ksi | Unit::Msi => Kind::Stress,
            Unit::TonnePerMm3 | Unit::KgPerM3 | Unit::GPerCm3 | Unit::LbPerIn3 | Unit::LbPerFt3 => Kind::Density,
            Unit::PerK | Unit::PerDegF | Unit::MicroPerK => Kind::Expansion,
            Unit::WPerMK => Kind::Conductivity,
            Unit::JPerKgK => Kind::SpecificHeat,
            Unit::One => Kind::Ratio,
        }
    }

    /// The symbol a face prints.
    pub fn symbol(self) -> &'static str {
        match self {
            Unit::MPa => "MPa",
            Unit::GPa => "GPa",
            Unit::Pa => "Pa",
            Unit::Psi => "psi",
            Unit::Ksi => "ksi",
            Unit::Msi => "Msi",
            Unit::TonnePerMm3 => "t/mm^3",
            Unit::KgPerM3 => "kg/m^3",
            Unit::GPerCm3 => "g/cm^3",
            Unit::LbPerIn3 => "lb/in^3",
            Unit::LbPerFt3 => "lb/ft^3",
            Unit::PerK => "1/K",
            Unit::PerDegF => "1/degF",
            Unit::MicroPerK => "1e-6/K",
            Unit::WPerMK => "W/(m K)",
            Unit::JPerKgK => "J/(kg K)",
            Unit::One => "1",
        }
    }

    /// One of this unit in the internal unit of its kind.
    pub fn factor(self) -> f64 {
        match self {
            Unit::MPa => 1.0,
            Unit::GPa => 1.0e3,
            Unit::Pa => 1.0e-6,
            Unit::Psi => LBF_N / (IN_MM * IN_MM),
            Unit::Ksi => 1.0e3 * LBF_N / (IN_MM * IN_MM),
            Unit::Msi => 1.0e6 * LBF_N / (IN_MM * IN_MM),
            Unit::TonnePerMm3 => 1.0,
            // 1 kg / 1e9 mm³ = 1e-3 t / 1e9 mm³.
            Unit::KgPerM3 => 1.0e-12,
            // 1 g / 1e3 mm³ = 1e-6 t / 1e3 mm³.
            Unit::GPerCm3 => 1.0e-9,
            Unit::LbPerIn3 => LB_T / (IN_MM * IN_MM * IN_MM),
            Unit::LbPerFt3 => LB_T / (FT_MM * FT_MM * FT_MM),
            Unit::PerK => 1.0,
            // A strain per °F is 9/5 of the strain per K (one °F interval is 5/9 K).
            Unit::PerDegF => 1.8,
            Unit::MicroPerK => 1.0e-6,
            // 1 W = 1e3 N mm/s and 1 m = 1e3 mm.
            Unit::WPerMK => 1.0,
            // 1 J/(kg K) = 1 m²/(s² K).
            Unit::JPerKgK => 1.0e6,
            Unit::One => 1.0,
        }
    }

    /// A figure in this unit, in the internal unit.
    pub fn to_internal(self, v: f64) -> f64 {
        v * self.factor()
    }

    /// An internal value, in this unit.
    pub fn from_internal(self, v: f64) -> f64 {
        v / self.factor()
    }
}
