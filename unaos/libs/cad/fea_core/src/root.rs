// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Vug (CODEX §2, 3D) — shared-core: WHERE BOLTS BREAK (FEA-THREAD, LEDGER SR1902): the root of a bolt's thread and the fillet under its head,
//! which no drawing here has, judged by what the drawn shank carries.
//!
//! * WHAT IT CARRIES ([`Section`]): the pull, the push across and the bending at a height of the shank, as sums over the elements a cut there goes
//!   through: exact on the mesh, and no stress is read from it.
//! * THE STRESS: the pull and the bending on a round section, the push across as an even shear, as one von Mises stress. In the thread the section
//!   is the circle of d − 0.9382 P (ISO 898-1's tensile stress area); under the head it is the shank's own.
//! * HOW LONG IT LASTS: Goodman's line, 1 / n = Kf a / Se + m / Su: the notch counts for what swings and not for what stands (Shigley's rule for metals
//!   that yield before they break). Kf ([`Made::notch`]) is the TABLE's of threaded parts, not the notch's elastic figure: it has the
//!   metal's own dullness to notches and the thread's surface in it.
//! * AGAINST YIELD the highest stress on the section is read, no notch in it.
//!
//! EVERY FIGURE HERE IS RECALLED ([`SOURCE`], [`AREA_SOURCE`]): to be read against the print. Left out: the load the first turns of the thread take more
//! than their share of (it is in the table's Kf as those bolts had it), a bolt rolled before it was hardened, corrosion, the twist of tightening.

use geom_core::Vec3;
use material_core::{Field, Material};

use crate::FeaError;
use crate::fatigue::{Cycle, Fatigue, at};

/// Where [`Made::notch`] is from.
pub const SOURCE: &str = "Shigley's Mechanical Engineering Design, the table of fatigue stress-concentration factors for threaded elements; recalled";
/// Where the thread's section is from.
pub const AREA_SOURCE: &str = "ISO 898-1, recalled";
/// The share of the pitch the thread's section is narrower than the shank by.
pub const DEEP: f64 = 0.9382;
/// The ultimate (MPa) from which the table's harder bolts are taken: class 6.6 and up, softer ones to 5.8.
pub const HARDER: f64 = 600.0;

/// How a bolt's thread was made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Made {
    Cut,
    Rolled,
}

impl Made {
    pub fn word(&self) -> &'static str {
        match self {
            Made::Cut => "cut",
            Made::Rolled => "rolled",
        }
    }

    /// The fatigue factors of its root, and of the fillet under the head, for a bolt of a metal with the ultimate `su` (MPa).
    pub fn notch(&self, su: f64) -> [f64; 2] {
        match (self, su >= HARDER) {
            (Made::Rolled, false) => [2.2, 2.1],
            (Made::Cut, false) => [2.8, 2.1],
            (Made::Rolled, true) => [3.0, 2.3],
            (Made::Cut, true) => [3.8, 2.3],
        }
    }
}

/// What a shank carries across a cut of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Section {
    /// The cut's place on the axis.
    pub at: Vec3,
    /// The pull along the axis (N; a minus: pushed), the push across it (N), and the bending about its place (N mm).
    pub pull: f64,
    pub across: Vec3,
    pub bend: Vec3,
}

/// One notch of a bolt, judged.
#[derive(Clone, Debug, PartialEq)]
pub struct Notch {
    /// The round section's diameter and area (mm, mm²), and the factor on what swings.
    pub d: f64,
    pub area: f64,
    pub kf: f64,
    /// The highest stress on the section, no notch in it (MPa), where on the axis; and yield over it.
    pub highest: f64,
    pub at: Vec3,
    pub against_yield: Option<f64>,
    /// Under a swinging load: the amplitude and mean in it with no notch, and Goodman's answer with it on the amplitude.
    pub amplitude: f64,
    pub mean: f64,
    pub fatigue: Option<Result<Fatigue, FeaError>>,
}

/// The highest von Mises stress on a round section `d` wide that carries this.
fn stress(d: f64, pull: f64, across: Vec3, bend: Vec3) -> f64 {
    let area = core::f64::consts::PI / 4.0 * d * d;
    let along = libm::fabs(pull) / area + bend.mag() * 8.0 / (area * d);
    let shear = across.mag() / area;
    libm::sqrt(along * along + 3.0 * shear * shear)
}

/// A notch where the section is `d` wide and what swings counts `kf` times, at the worst of the heights `on`, `off` the same at the swing's other end.
pub fn notch(m: &Material, d: f64, kf: f64, on: &[Section], swing: Option<(Cycle, &[Section])>) -> Option<Notch> {
    let yields = m.field(Field::Yield).ok().map(|y| y.value());
    let area = core::f64::consts::PI / 4.0 * d * d;
    let whole = |s: &Section| stress(d, s.pull, s.across, s.bend);
    let mut worst: Option<(f64, Notch)> = None;
    for (i, s) in on.iter().enumerate() {
        let other = swing.and_then(|(c, off)| Some((c, off.get(i)?)));
        let highest = whole(s).max(other.map_or(0.0, |o| whole(o.1)));
        let (mut amplitude, mut mean, mut fatigue) = (0.0, highest, None);
        if let Some((c, o)) = other {
            amplitude = stress(d, 0.5 * (s.pull - o.pull), (s.across - o.across) * 0.5, (s.bend - o.bend) * 0.5);
            mean = stress(d, 0.5 * (s.pull + o.pull), (s.across + o.across) * 0.5, (s.bend + o.bend) * 0.5);
            fatigue = Some(at(m, c, highest, kf * amplitude, mean));
        }
        let used = match &fatigue {
            Some(Ok(f)) => f.factor.map_or(0.0, |n| 1.0 / n),
            _ => highest,
        };
        if worst.as_ref().is_none_or(|w| used > w.0) {
            let against_yield = yields.filter(|_| highest > 0.0).map(|y| y / highest);
            worst = Some((used, Notch { d, area, kf, highest, at: s.at, against_yield, amplitude, mean, fatigue }));
        }
    }
    let mut n = worst?.1;
    // The place that swings the most need not be the one that is stressed the most.
    let most = on.iter().map(whole).chain(swing.iter().flat_map(|x| x.1.iter().map(whole))).fold(0.0, f64::max);
    (n.highest, n.against_yield) = (most, yields.filter(|_| most > 0.0).map(|y| y / most));
    Some(n)
}
