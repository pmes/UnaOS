// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Vug (CODEX §2, 3D) — shared-core: FATIGUE (LEDGER SR1731): how a part lasts when a static study's loads swing, from
//! the stress that study has read. No solve of its own, but where some loads stand ([`beside`]).
//!
//! * THE SWING ([`Cycle`]): ALL the loads together, equally both ways, or on and off. The answer being linear in the loads, a place's von Mises stress s swings by an amplitude a about a mean m:
//!   both ways a = s, m = 0; on and off a = m = s / 2. Von Mises has no sign: a place pressed counts as one pulled.
//! * GOODMAN'S LINE (Goodman 1899; the conservative textbook rule): 1 / n = a / Se + m / Su, Se the endurance figure, Su the
//!   ultimate. Both terms rise with s, so the place of the highest stress is also this one's.
//! * UNDER 1, A LIFE: Basquin's straight line on logarithmic scales from [`AT_1000`] of the ultimate at 1,000 cycles to Se at the
//!   figure's own cycles, read at the stress swung both ways that Goodman's line makes equal, a / (1 − m / Su).
//! * SOME LOADS STAND (SR1761, [`beside`]): the study solved for all its loads and again for the swinging ones alone
//!   ([`swinging`]); what stands is the difference, tensor by tensor at each node. Both ways: amplitude the swing, mean what stands.
//!   On and off: amplitude half the swing, mean what stands and half the swing. Goodman's line on the von Mises stress of each, the
//!   worst node its own place. The yield is judged at both ends of the swing ([`End`]).
//! * No life past the figure's own cycles is ever given, whether or not the material has a limit there.
//!
//! IT IS AN ESTIMATE AND ERRS BOTH WAYS. Se is a smooth polished specimen's: surface, size, welds and corrosion all shorten a real part's life and none is here. A sharp notch counts for less in fatigue than its full
//! stress, which is what is read here: that errs the other way.

use alloc::vec::Vec;

use geom_core::Vec3;
use material_core::{Field, Material, MaterialError, Model};

use crate::bonded::BondedStudy;
use crate::result::StudyResult;
use crate::stress::von_mises;
use crate::study::{Study, Support};
use crate::{FeaError, Settled};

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
    let (amplitude, mean) = match cycle {
        Cycle::Reversed => (stress, 0.0),
        Cycle::ZeroToMax => (0.5 * stress, 0.5 * stress),
    };
    at(m, cycle, stress, amplitude, mean)
}

/// The answer at a place whose stress swings by `amplitude` about `mean`, and is `stress` at the most (MPa).
pub(crate) fn at(m: &Material, cycle: Cycle, stress: f64, amplitude: f64, mean: f64) -> Result<Fatigue, FeaError> {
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

/// Which end of the swing the highest stress is at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    /// All the loads as written.
    Loaded,
    /// The other one: the swinging loads turned round (both ways), or gone (on and off).
    Other,
}

/// The answer of a study some of whose loads stand (SR1761).
#[derive(Clone, Debug, PartialEq)]
pub struct Beside {
    /// At the place Goodman's line is lowest; `stress` in it is that place's own highest.
    pub fatigue: Fatigue,
    pub node: usize,
    pub at: Vec3,
    /// The highest von Mises stress of the whole swing (MPa), where, and at which end; and the factor against yield there.
    pub highest: f64,
    pub highest_at: Vec3,
    pub end: End,
    pub against_yield: Option<f64>,
}

/// `s` with the loads that swing alone (`stands` in the order of its loads): no heat, for heat is steady. A moved support swings, or
/// (MOVED-STANDS, SR1799: `held` in the order of its supports) stands: it is then where it is through the whole swing, moved by nothing.
/// Refuses `NothingSwings`.
pub fn swinging<'a>(s: &Study<'a>, stands: &[bool], held: &[bool]) -> Result<Study<'a>, FeaError> {
    let mut x = s.clone();
    x.heat = None;
    x.loads = kept(&s.loads, stands);
    let moves = still(x.supports.iter_mut(), held);
    if x.loads.is_empty() && !moves { Err(FeaError::NothingSwings) } else { Ok(x) }
}

/// [`swinging`] of glued bodies.
pub fn swinging_bodies<'a>(s: &BondedStudy<'a>, stands: &[bool], held: &[bool]) -> Result<BondedStudy<'a>, FeaError> {
    let mut x = s.clone();
    x.heat = None;
    x.loads = kept(&s.loads, stands);
    let moves = still(x.supports.iter_mut().map(|p| &mut p.1), held);
    if x.loads.is_empty() && !moves { Err(FeaError::NothingSwings) } else { Ok(x) }
}

/// The supports that stand moved by nothing; whether one still moves.
fn still<'s>(supports: impl Iterator<Item = &'s mut Support>, held: &[bool]) -> bool {
    let mut moves = false;
    for (i, p) in supports.enumerate() {
        match p {
            Support::Moved { by, .. } | Support::CylinderMoved { by, .. } | Support::PointMoved { by, .. } if held.get(i).copied().unwrap_or(false) => *by = Vec3::ZERO,
            p => moves |= p.moves(),
        }
    }
    moves
}

fn kept<T: Clone>(loads: &[T], stands: &[bool]) -> Vec<T> {
    loads.iter().enumerate().filter(|(i, _)| !stands.get(*i).copied().unwrap_or(false)).map(|(_, l)| l.clone()).collect()
}

/// THE RULE of a part some of whose loads stand: `all` its answer under every load, `swing` its answer under the swinging ones
/// ([`swinging`]) on the same mesh, each with the places its stress does not settle ([`crate::settle`]), left out here together.
/// None where every node is left out.
pub fn beside(m: &Material, cycle: Cycle, points: &[Vec3], all: (&StudyResult, Option<&Settled>), swing: (&StudyResult, Option<&Settled>)) -> Result<Option<Beside>, FeaError> {
    let (a, w) = (&all.0.nodal_stress, &swing.0.nodal_stress);
    if a.len() != w.len() || a.len() > points.len() {
        return Err(FeaError::Dimension { what: "stresses", expected: a.len(), got: w.len() });
    }
    let left = |i: usize| [all.1, swing.1].into_iter().flatten().any(|x| x.skip[i]);
    let vm = |f: &dyn Fn(usize) -> f64| von_mises(&core::array::from_fn(f));
    // The figures, and every refusal of a material without them, once.
    let line = fatigue(m, cycle, 0.0)?;
    let mut worst: Option<(usize, f64, [f64; 3])> = None;
    let mut most: Option<(usize, f64, End)> = None;
    for i in (0..a.len()).filter(|&i| !left(i)) {
        let (s, t) = (&a[i], &w[i]);
        let (amplitude, mean, other) = match cycle {
            Cycle::Reversed => (vm(&|k| t[k]), vm(&|k| s[k] - t[k]), vm(&|k| s[k] - 2.0 * t[k])),
            Cycle::ZeroToMax => (0.5 * vm(&|k| t[k]), vm(&|k| s[k] - 0.5 * t[k]), vm(&|k| s[k] - t[k])),
        };
        let loaded = von_mises(s);
        let (high, end) = if other > loaded { (other, End::Other) } else { (loaded, End::Loaded) };
        if most.is_none_or(|x| high > x.1) {
            most = Some((i, high, end));
        }
        let used = amplitude / line.endurance + mean / line.ultimate;
        if worst.is_none_or(|x| used > x.1) {
            worst = Some((i, used, [high, amplitude, mean]));
        }
    }
    let (Some((node, _, [stress, amplitude, mean])), Some((h, highest, end))) = (worst, most) else { return Ok(None) };
    let strength = m.field(Field::Yield).ok().map(|y| y.value());
    let mut fatigue = at(m, cycle, stress, amplitude, mean)?;
    // A part that yields anywhere the first time has no life read here.
    if let Some(y) = strength.filter(|&y| highest >= y) {
        fatigue.life = Life::Yields(y);
    }
    Ok(Some(Beside {
        fatigue,
        node,
        at: points[node],
        highest,
        highest_at: points[h],
        end,
        against_yield: strength.filter(|_| highest > 0.0).map(|y| y / highest),
    }))
}
