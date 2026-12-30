// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! MATERIAL-HOT (LEDGER SR1913): what is left of a metal's strength when it is warm. Tables of shares of the figure at room temperature, straight
//! between their points, the whole of it up to their first, and NOTHING PAST THEIR LAST: a strength nobody gives is not guessed.
//!
//! * A carbon steel's is of its PROPORTIONAL LIMIT, where it stops being elastic, for an elastic study asks when yielding starts. The same table's
//!   "effective yield" keeps its whole figure to 400 C, but at 2 % of strain. The others are of the 0.2 % proof strength.
//! * The ultimate and the endurance are taken to lose the same share; and no endurance is given over [`SWINGS_TO`].
//! * A metal without a table keeps its figures to [`NEAR`] K over [`MADE`]. One colder than made keeps them: what cold does is not here.
//! * The stiffness is said, not used ([`Hot::stiffness`]).

use alloc::string::ToString;

use crate::field::Field;
use crate::material::{Material, Model};

/// The temperature a part is taken to be made at, and the library's figures to be of (C).
pub const MADE: f64 = 20.0;
/// How much warmer than made (K) a metal without a table is still read by its figures at room temperature.
pub const NEAR: f64 = 80.0;
/// The hottest (C) at which a figure for a swinging load is given.
pub const SWINGS_TO: f64 = 100.0;

/// A metal's table.
#[derive(Debug, PartialEq)]
pub struct Hot {
    /// (C, the share of the strength left).
    pub strength: &'static [(f64, f64)],
    /// (C, the share of Young's modulus left).
    pub young: &'static [(f64, f64)],
    /// Which strength it is, in words after the figure, and where the figures are from.
    pub what: &'static str,
    pub source: &'static str,
}

fn read(table: &[(f64, f64)], at: f64) -> Option<f64> {
    let (first, last) = (table.first()?, table.last()?);
    if at <= first.0 {
        return Some(first.1);
    }
    if at > last.0 {
        return None;
    }
    let k = table.iter().position(|p| at <= p.0)?;
    let (a, b) = (table[k - 1], table[k]);
    Some(a.1 + (b.1 - a.1) * (at - a.0) / (b.0 - a.0))
}

impl Hot {
    /// The share of the strength left at `at` (C); None past the table's end.
    pub fn share(&self, at: f64) -> Option<f64> {
        read(self.strength, at)
    }
    /// The share of the stiffness left at `at` (C).
    pub fn stiffness(&self, at: f64) -> Option<f64> {
        read(self.young, at)
    }
    /// The table's end (C).
    pub fn end(&self) -> f64 {
        self.strength.last().map_or(MADE, |p| p.0)
    }
}

/// EN 1993-1-2 Table 3.1, carbon steel: the proportional limit; the modulus.
pub(crate) static CARBON: Hot = Hot {
    strength: &[(20.0, 1.0), (100.0, 1.0), (200.0, 0.807), (300.0, 0.613), (400.0, 0.420), (500.0, 0.360), (600.0, 0.180)],
    young: &[(20.0, 1.0), (100.0, 1.0), (200.0, 0.9), (300.0, 0.8), (400.0, 0.7), (500.0, 0.6), (600.0, 0.31)],
    what: "counted at its proportional limit, where it stops being elastic",
    source: "EN 1993-1-2 Table 3.1",
};

/// EN 1993-1-2 Annex D, bolts; the modulus a carbon steel's.
pub(crate) static BOLTS: Hot = Hot {
    strength: &[(20.0, 1.0), (100.0, 0.968), (150.0, 0.952), (200.0, 0.935), (300.0, 0.903), (400.0, 0.775), (500.0, 0.550), (600.0, 0.220)],
    young: CARBON.young,
    what: "as a bolt's",
    source: "EN 1993-1-2 Annex D",
};

/// EN 1993-1-2 Annex C, 1.4301 (304): the 0.2 % proof strength; the modulus.
pub(crate) static STAINLESS: Hot = Hot {
    strength: &[(20.0, 1.0), (100.0, 0.82), (200.0, 0.68), (300.0, 0.64), (400.0, 0.60), (500.0, 0.54)],
    young: &[(20.0, 1.0), (100.0, 0.96), (200.0, 0.92), (300.0, 0.88), (400.0, 0.84), (500.0, 0.80)],
    what: "counted at 0.2 % of strain",
    source: "EN 1993-1-2 Annex C, 1.4301",
};

/// EN 1999-1-2 Table 1a, EN AW-6061 T6: the 0.2 % proof strength; the modulus.
pub(crate) static AL_6061: Hot = Hot {
    strength: &[(20.0, 1.0), (100.0, 0.95), (150.0, 0.91), (200.0, 0.79), (250.0, 0.55), (300.0, 0.31)],
    young: &[(20.0, 1.0), (100.0, 0.97), (150.0, 0.93), (200.0, 0.86), (250.0, 0.78), (300.0, 0.68)],
    what: "counted at 0.2 % of strain, after up to 2 hours there, and less after longer",
    source: "EN 1999-1-2 Table 1a",
};

/// How warm a [`Material::at`] is, and what is left of its strengths there: None where nothing is known.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Warmed {
    pub at: f64,
    pub share: Option<f64>,
}

impl Material {
    /// Its table; None: it has none.
    pub fn hot(&self) -> Option<&'static Hot> {
        match &self.model {
            Model::Isotropic(i) => i.hot,
            _ => None,
        }
    }

    /// How warm it was made by [`Material::at`]; None: it is as at room temperature.
    pub fn warmed(&self) -> Option<Warmed> {
        match &self.model {
            Model::Isotropic(i) => i.warmed,
            Model::Transverse(t) => t.warmed,
        }
    }

    /// This metal as strong as it is at `at` (C): its strengths by the share left, or absent (and refused by [`crate::MaterialError::Hot`]) where nobody
    /// says. Its stiffness, expansion and the rest are as they were.
    pub fn at(&self, at: f64) -> Material {
        let mut m = self.clone();
        let share = match self.hot() {
            Some(h) => h.share(at),
            None => (at <= MADE + NEAR + 1e-9).then_some(1.0),
        };
        let swings = at <= SWINGS_TO + 1e-9;
        if share == Some(1.0) && swings || !at.is_finite() {
            return m;
        }
        let warmed = Some(Warmed { at, share });
        match &mut m.model {
            Model::Isotropic(i) => {
                let of = |x: Option<crate::Sourced>| x.zip(share).map(|(x, k)| x.times(k));
                i.yield_strength = of(i.yield_strength.take());
                i.ultimate = of(i.ultimate.take());
                i.endurance = i.endurance.take().zip(share).filter(|_| swings).map(|(mut e, k)| {
                    e.strength = e.strength.times(k);
                    e
                });
                i.warmed = warmed;
            }
            Model::Transverse(t) => {
                if share.is_none() {
                    (t.ultimate_xy, t.ultimate_z) = (None, None);
                }
                t.warmed = warmed;
            }
        }
        m
    }

    /// Why `field` is absent, where warmth took it away.
    pub(crate) fn gone(&self, field: Field) -> Option<crate::MaterialError> {
        let w = self.warmed()?;
        let strength = matches!(field, Field::Yield | Field::Ultimate | Field::UltimateXy | Field::UltimateZ);
        let to = match field {
            Field::Endurance => Some(SWINGS_TO),
            _ => self.hot().map(|h| h.end()),
        };
        (strength && w.share.is_none() || field == Field::Endurance && w.at > SWINGS_TO + 1e-9).then(|| crate::MaterialError::Hot { id: self.id.to_string(), field, at: w.at, to })
    }
}
