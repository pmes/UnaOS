// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Vug (CODEX §2, 3D) — shared-core: FATIGUE (LEDGER SR1731): how a part lasts when a static study's loads swing, from
//! the stress that study has read. No solve of its own.
//!
//! * THE SWING ([`Cycle`]): ALL the loads together, equally both ways, or on and off. A steady load beside a swinging one is not
//!   modelled. The answer being linear in the loads, a place's von Mises stress s swings by an amplitude a about a mean m:
//!   both ways a = s, m = 0; on and off a = m = s / 2. Von Mises has no sign: a place pressed counts as one pulled.
//! * GOODMAN'S LINE (Goodman 1899; the conservative textbook rule): 1 / n = a / Se + m / Su, Se the endurance figure, Su the
//!   ultimate. Both terms rise with s, so the place of the highest stress is also this one's.
//! * UNDER 1, A LIFE: Basquin's straight line on logarithmic scales from [`AT_1000`] of the ultimate at 1,000 cycles to Se at the
//!   figure's own cycles, read at the stress swung both ways that Goodman's line makes equal, a / (1 − m / Su).
//! * No life past the figure's own cycles is ever given, whether or not the material has a limit there.
//!
//! IT IS AN ESTIMATE AND ERRS BOTH WAYS. Se is a smooth polished specimen's: surface, size, welds, corrosion and a steady load
//! beside the swing all shorten a real part's life and none is here. A sharp notch counts for less in fatigue than its full
//! stress, which is what is read here: that errs the other way.

use material_core::{Field, Material, MaterialError, Model};

use crate::FeaError;

/// The share of the ultimate borne for 1,000 cycles: a textbook figure (Shigley), recalled.
pub const AT_1000: f64 = 0.9;

/// How a study's loads swing, all together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cycle {
    /// Equally both ways.
    Reversed,
    /// From nothing to the loads as written and back.
    ZeroToMax,
}

impl Cycle {
    /// The document's word.
    pub fn word(&self) -> &'static str {
        match self {
            Cycle::Reversed => "reversed",
            Cycle::ZeroToMax => "zero-to-max",
        }
    }
    pub fn of(word: &str) -> Option<Cycle> {
        [Cycle::Reversed, Cycle::ZeroToMax].into_iter().find(|c| c.word() == word)
    }
}

/// What is said of the life.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Life {
    /// Beyond the cycles the endurance figure is for.
    Beyond(f64),
    /// About this many cycles, two digits, rounded down.
    About(f64),
    /// Under 1,000 cycles: the line does not reach there.
    Few,
    /// The stress passes the yield strength (MPa) the first time: the rule is for stresses under it.
    Yields(f64),
}

/// The answer for one place.
#[derive(Clone, Debug, PartialEq)]
pub struct Fatigue {
    pub cycle: Cycle,
    /// The highest von Mises stress in the swing (MPa), its amplitude and its mean.
    pub stress: f64,
    pub amplitude: f64,
    pub mean: f64,
    /// Goodman's factor; None where there is no stress.
    pub factor: Option<f64>,
    pub life: Life,
    /// The endurance figure (MPa), its cycles, whether the material has a limit there, and where the figure comes from
    /// (`Sourced::origin`; None: checked).
    pub endurance: f64,
    pub cycles: f64,
    pub limit: bool,
    pub origin: Option<alloc::string::String>,
    pub ultimate: f64,
    /// The ultimate, or the endurance, is not checked against its document.
    pub recalled: bool,
}

/// `x` rounded down to two digits.
fn two_digits(x: f64) -> f64 {
    let p = libm::pow(10.0, libm::floor(libm::log10(x)) - 1.0);
    libm::floor(x / p * (1.0 + 1e-12)) * p
}

/// The answer at a place whose highest von Mises stress is `stress` (MPa) as the study reads it. Refuses a material whose
/// strength has a direction (`CyclePrinted`) and one with no endurance or no ultimate (`MaterialField`).
pub fn fatigue(m: &Material, cycle: Cycle, stress: f64) -> Result<Fatigue, FeaError> {
    use alloc::string::ToString;
    let Model::Isotropic(i) = &m.model else { return Err(FeaError::CyclePrinted { id: m.id.to_string() }) };
    if !(stress.is_finite() && stress >= 0.0) {
        return Err(FeaError::NonFinite { what: "stress", index: 0 });
    }
    m.check()?;
    let strength = m.field(Field::Endurance)?;
    let Some(e) = &i.endurance else { return Err(MaterialError::MaterialField { id: m.id.to_string(), field: Field::Endurance }.into()) };
    let ultimate = m.field(Field::Ultimate)?;
    let (se, su) = (strength.value(), ultimate.value());
    let (amplitude, mean) = match cycle {
        Cycle::Reversed => (stress, 0.0),
        Cycle::ZeroToMax => (0.5 * stress, 0.5 * stress),
    };
    let used = amplitude / se + mean / su;
    let life = match i.yield_strength.as_ref().map(|y| y.value()).filter(|&y| stress >= y) {
        Some(y) => Life::Yields(y),
        None if used <= 1.0 => Life::Beyond(e.cycles),
        None => {
            let top = AT_1000 * su;
            let both = amplitude / (1.0 - mean / su);
            if !(mean < su && both < top) {
                Life::Few
            } else {
                // From (Ne, Se) back along the line towards (1e3, top).
                let share = libm::log(both / se) / libm::log(top / se);
                Life::About(two_digits(e.cycles * libm::pow(1e3 / e.cycles, share)))
            }
        }
    };
    Ok(Fatigue {
        cycle,
        stress,
        amplitude,
        mean,
        factor: (used > 0.0).then(|| 1.0 / used),
        life,
        endurance: se,
        cycles: e.cycles,
        limit: e.limit,
        origin: strength.origin(),
        ultimate: su,
        recalled: strength.is_recalled() || ultimate.is_recalled(),
    })
}
