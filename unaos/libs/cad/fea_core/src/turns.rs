// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Vug (CODEX §2, 3D) — shared-core: HEAT ACROSS A JOINT THAT FOLLOWS WHAT PRESSES IT (FEA-JOINT-HEAT, LEDGER SR1904).
//!
//! * THE LAW: h = h0 (p / p0)^[`POWER`], h0 the conductance at the pressure p0, both the caller's. The power is of Yovanovich's later correlation, 1.25 (P / Hc)^0.95,
//!   of Cooper, Mikic and Yovanovich's model of rough flat metal faces (their own of 1969 is 1.45 (P / H)^0.985). p is each corner's pressure and straight between them; a
//!   corner too thin to show one takes its triangle's others.
//! * WHERE THE FACES ARE APART p IS NOUGHT AND NOTHING CROSSES. The air in a gap lets a little by; it is left out, and what is behind the gap is
//!   hotter in the answer than it is.
//! * THE TURNS. How warm the parts are changes what presses them, and that changes how warm they are. From the joint as pressed cold: the
//!   temperatures at that pressure, the pressure at those temperatures, and round again until BOTH stand: no temperature moved by more
//!   than [`TURN_REL`] of the range of them all, and no corner's pressure by more than that share of the highest. Not within [`MOST_TURNS`]:
//!   refused (`HeatTurns`), never the last turn's answer: a warm joint can have no state it settles in.

use super::*;

/// The power of the pressure.
pub const POWER: f64 = 0.95;
/// Where it is from.
pub const POWER_SOURCE: &str = "Yovanovich's correlation, recalled";
/// The most turns, and how near two of them must be.
pub const MOST_TURNS: usize = 12;
pub const TURN_REL: f64 = 1e-3;

/// How the temperatures and the pressures came to agree.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Turns {
    pub count: usize,
    /// How far the last turn moved any temperature (of their range) and any corner's pressure (of the highest).
    pub warmth: f64,
    pub press: f64,
}

/// What presses each triangle of a joint's face, at its corners (MPa), by the answer `c`; `own` the first body's nodes in the whole.
pub(super) fn pressed(c: &ContactResult, own: &[u32], mesh: &VolMesh, tris: &[[[usize; 6]; 2]]) -> Vec<[f64; 3]> {
    let mut at: BTreeMap<u32, Vec<(Vec3, Option<f64>)>> = BTreeMap::new();
    for k in &c.corners {
        at.entry(own[k.nodes[0] as usize]).or_default().push((k.normal, k.pressure.filter(|_| k.closed).or(if k.closed { None } else { Some(0.0) })));
    }
    let place: BTreeMap<u32, Vec3> = own.iter().zip(&mesh.nodes).map(|(&g, x)| (g, *x)).collect();
    tris.iter()
        .map(|t| {
            let x: [Vec3; 3] = core::array::from_fn(|k| place[&(t[0][k] as u32)]);
            let n = (x[1] - x[0]).cross(x[2] - x[0]);
            // On an edge a corner has a pressure a face: this one's is the one that looks its way.
            let p: [Option<f64>; 3] = core::array::from_fn(|k| {
                let on = at.get(&(t[0][k] as u32))?;
                on.iter().max_by(|a, b| libm::fabs(a.0.dot(n)).total_cmp(&libm::fabs(b.0.dot(n))))?.1
            });
            let known: Vec<f64> = p.iter().flatten().copied().collect();
            let mean = known.iter().sum::<f64>() / known.len().max(1) as f64;
            p.map(|x| x.unwrap_or(mean).max(0.0))
        })
        .collect()
}

/// The study `s` at the temperatures its `heats` give, where some of its contacts let heat across as they are pressed ([`BondedStudy::follows`]).
pub fn run_warmed(s: &BondedStudy, heats: &[(usize, Heat)], watch: &mut dyn FnMut(Progress) -> bool) -> Result<(BondedResult, Temperatures), FeaError> {
    let mut cold = s.clone();
    cold.heat = None;
    let mut r = run_watched(&cold, watch)?;
    let mut last: Option<(Temperatures, Vec<ContactResult>)> = None;
    let (mut warmth, mut press) = (f64::INFINITY, f64::INFINITY);
    for count in 1..=MOST_TURNS {
        let mut t = temperatures_at(s, heats, Some(&r.contacts), watch)?;
        let mut warm = s.clone();
        warm.heat = Some(&t);
        r = run_watched(&warm, watch)?;
        if let Some((was, on)) = &last {
            let range = t.hottest.value - t.coldest.value;
            let far = t.at.iter().zip(&was.at).map(|(a, b)| libm::fabs(a - b)).fold(0.0, f64::max);
            let (mut moved, mut most) = (0.0f64, 0.0f64);
            for (a, b) in r.contacts.iter().zip(on) {
                for (x, y) in a.corners.iter().zip(&b.corners) {
                    let (p, q) = (x.pressure.unwrap_or(0.0), y.pressure.unwrap_or(0.0));
                    (moved, most) = (moved.max(libm::fabs(p - q)), most.max(p).max(q));
                }
            }
            (warmth, press) = (if range > 0.0 { far / range } else { 0.0 }, if most > 0.0 { moved / most } else { 0.0 });
            if warmth <= TURN_REL && press <= TURN_REL {
                t.turns = Some(Turns { count, warmth, press });
                return Ok((r, t));
            }
        }
        last = Some((t, r.contacts.clone()));
    }
    Err(FeaError::HeatTurns { turns: MOST_TURNS, warmth, press })
}
