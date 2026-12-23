// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Vug (CODEX §2, 3D) — shared-core: HEAT THAT CHANGES WITH TIME (FEA-WARMING, LEDGER SR1800): a part at one temperature all over
//! (0, the one it was made at), its heats put on at once and kept: how warm each place is after a time, or how long the slowest takes.
//!
//! * C dT/dt + K T = f, crate::heat's own K, f and held faces; C_ij = ∫ rho c N_i N_j dV, the consistent mass's rule (crate::kinds).
//! * THE STEP is the two-stage method with gamma = 1 − 1 / sqrt 2 (SDIRK2, Alexander 1977, recalled): second order, and what a step is
//!   too long for dies away instead of ringing. Both stages have the one matrix C + gamma h K.
//! * THE STEPS GROW: [`BLOCKS`] stretches, each as long as all before it, [`STEPS`] steps in each, for a part cooled at once changes fastest
//!   at first. ALL OF IT IS DONE TWICE, the second time with every step halved: the finer is the answer, and how far the two are apart at
//!   any saved time is said ([`Warming::halved`]).
//! * THE CHECK: what the heats put in over the whole time is what the part keeps, `HeatUnbalanced` past the study's tolerance.
//!
//! Not modelled: heats that change, radiation, conductivity or specific heat that change with temperature.

use super::*;

/// The stretches the time is cut in, and the longer steps in each.
pub const BLOCKS: usize = 10;
pub const STEPS: usize = 4;
/// The most stretches a time is looked for in.
const MOST_BLOCKS: usize = 60;

/// What is asked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Until {
    /// After this many seconds.
    Time(f64),
    /// When every place has passed this temperature (K from the one the part was made at; under nought: has cooled past it).
    Reach(f64),
}

/// The part from its first moment to `end`.
#[derive(Clone, Debug, PartialEq)]
pub struct Warming {
    pub asked: Until,
    /// The time answered (s).
    pub end: f64,
    /// The temperatures at each saved time, the last at `end` ([`Temperatures::when`]).
    pub seen: Vec<Temperatures>,
    /// The same times with steps twice as long, per node (a bonded study's: the whole's numbering).
    pub(crate) rough: Vec<Vec<f64>>,
    /// The most any place at any saved time differs between the two (K), and the reached time's own difference (s).
    pub halved: f64,
    pub halved_end: Option<f64>,
    /// The steps taken, the shortest and the longest (s).
    pub steps: usize,
    pub step: [f64; 2],
    /// The heat put in over the time, and what the part keeps of it (J).
    pub given: f64,
    pub kept: f64,
    /// How far any place read past the coldest and the hottest thing near it (K): the mesh's own doing. None where watts are put in.
    pub outside: Option<f64>,
    /// Each body's nodes in the whole's numbering; empty for one body.
    places: Vec<Vec<u32>>,
}

/// A time in s, min or h to four figures.
pub fn time_words(t: f64) -> String {
    match t {
        t if t < 120.0 => format!("{} s", sig4(t)),
        t if t < 7200.0 => format!("{} s ({} min)", sig4(t), sig4(t / 60.0)),
        t => format!("{} s ({} h)", sig4(t), sig4(t / 3600.0)),
    }
}

impl Warming {
    /// The temperatures at saved time `i`, with steps twice as long.
    pub fn rough(&self, i: usize) -> Temperatures {
        let mut t = self.seen[i].clone();
        t.at.clone_from(&self.rough[i]);
        t.bodies = self.places.iter().map(|p| p.iter().map(|&g| self.rough[i][g as usize]).collect()).collect();
        t
    }

    /// The answer of glued or touching bodies on each body's own nodes.
    pub(crate) fn on_bodies(&mut self, places: Vec<Vec<u32>>, glued: bool) {
        for t in &mut self.seen {
            t.bodies = places.iter().map(|p| p.iter().map(|&g| t.at[g as usize]).collect()).collect();
            t.glued = glued;
        }
        self.places = places;
    }

    /// Each saved time (s).
    pub fn times(&self) -> Vec<f64> {
        self.seen.iter().map(|t| t.when.unwrap_or(0.0)).collect()
    }

    /// THE SENTENCES of how it got there.
    pub fn lines(&self) -> Vec<String> {
        let mut out = Vec::new();
        let last = &self.seen[self.seen.len() - 1];
        if let Until::Reach(to) = self.asked {
            let (place, how) = if to < 0.0 { (&last.hottest, "cooled past") } else { (&last.coldest, "passed") };
            let apart = self.halved_end.map(|d| format!(" (with steps twice as long, {} s apart)", small(d))).unwrap_or_default();
            out.push(format!("every place has {how} {} K after {}{apart}, the last at ({:.3}, {:.3}, {:.3}) mm", sig4(to), time_words(self.end), place.point.x, place.point.y, place.point.z));
        }
        out.push(format!(
            "worked out in {} steps, {} s long at first and {} s at the end; with every step twice as long no place is ever more than {} K different",
            self.steps, sig4(self.step[0]), sig4(self.step[1]), small(self.halved)
        ));
        out.push(format!("the part has {} {} J by then, what went in less what came out", if self.given < 0.0 { "given up" } else { "taken up" }, sig4(libm::fabs(self.given))));
        let span = last.hottest.value - last.coldest.value;
        if let Some(x) = self.outside.filter(|x| *x > 0.01 * libm::fabs(span).max(1e-9)) {
            out.push(format!("the mesh lets a place read up to {} K past the coldest or the hottest thing there is, right at the start; a finer mesh there lessens it", small(x)));
        }
        out
    }
}

/// `m`'s density times its specific heat, N/(mm² K), and whether one is recalled.
fn capacity(m: &Material) -> Result<(f64, bool), FeaError> {
    let (rho, c) = (m.field(Field::Density)?, m.field(Field::SpecificHeat)?);
    Ok((rho.value() * c.value(), rho.is_recalled() || c.is_recalled()))
}

/// The two matrices, and M = C + gamma h K factored for the last h.
struct Stepper<'a> {
    s: &'a Study<'a>,
    sys: &'a Sys,
    /// All of C, and the free part of both.
    c: SymCsr,
    cff: SymCsr,
    room: usize,
    made: Option<(f64, SymCsr, Option<EnvelopeFactor>)>,
}

/// One step's end: the temperatures and their rate, and the heat each item put in over it (J).
struct Stepped {
    at: Vec<f64>,
    rate: Vec<f64>,
    given: Vec<f64>,
}

const GAMMA: f64 = 1.0 - core::f64::consts::FRAC_1_SQRT_2;

impl Stepper<'_> {
    fn factored(&mut self, h: f64, tell: &mut dyn FnMut() -> bool) -> Result<(), FeaError> {
        if self.made.as_ref().is_some_and(|m| m.0 == h) {
            return Ok(());
        }
        self.made = None;
        let (k, c, n) = (&self.sys.kff, &self.cff, self.cff.n());
        let (mut start, mut col, mut val) = (vec![0usize], Vec::with_capacity(k.nnz()), Vec::with_capacity(k.nnz()));
        for i in 0..n {
            let ((kc, kv), (cc, cv)) = (k.row(i), c.row(i));
            let (mut p, mut q) = (0, 0);
            while p < kc.len() || q < cc.len() {
                let j = kc.get(p).copied().unwrap_or(usize::MAX).min(cc.get(q).copied().unwrap_or(usize::MAX));
                let mut v = 0.0;
                if kc.get(p) == Some(&j) {
                    v += GAMMA * h * kv[p];
                    p += 1;
                }
                if cc.get(q) == Some(&j) {
                    v += cv[q];
                    q += 1;
                }
                col.push(j);
                val.push(v);
            }
            start.push(col.len());
        }
        let m = SymCsr::from_parts(n, start, col, val)?;
        let mut fac = None;
        if self.s.road != Road::Pcg {
            match EnvelopeFactor::plan(&m, self.room) {
                Ok(plan) if self.s.road == Road::Envelope || plan.flops <= ENVELOPE_FLOPS && plan.bytes <= self.room => {
                    fac = Some(EnvelopeFactor::factor_watched(&m, plan, self.room, &mut |_| tell()).map_err(refused)?);
                }
                Ok(_) => {}
                Err(SolveRefusal::TooLarge { .. }) if self.s.road == Road::Auto => {}
                Err(e) => return Err(refused(e)),
            }
        }
        self.made = Some((h, m, fac));
        Ok(())
    }

    fn solve(&self, b: &[f64]) -> Result<Vec<f64>, FeaError> {
        let Some((_, m, fac)) = &self.made else { return Err(FeaError::Solve(SolveRefusal::Parameter { name: "step" })) };
        let sol = match fac {
            Some(f) => f.solve(m, b, self.room),
            None => solve_pcg_watched(m, b, &Pcg { precond: Precond::Ic0, rel_tol: self.s.pcg_rel_tol / BALANCE_MARGIN, max_iter: self.s.pcg_max_iter }, &IC0_SHIFTS, self.room, &mut |_| true),
        };
        Ok(sol.map_err(refused)?.x)
    }

    /// C rate + K at − f on every node: nought on a free one, on a held one what it is given.
    fn drawn(&self, at: &[f64], rate: &[f64]) -> Result<Vec<f64>, FeaError> {
        let (mut x, mut y) = (vec![0.0; at.len()], vec![0.0; at.len()]);
        self.sys.k.mul(at, &mut x)?;
        self.c.mul(rate, &mut y)?;
        Ok(x.iter().zip(&y).zip(&self.sys.f).map(|((x, y), f)| x + y - f).collect())
    }

    fn step(&mut self, a: &Active, at: &[f64], h: f64, tell: &mut dyn FnMut() -> bool) -> Result<Stepped, FeaError> {
        self.factored(h, tell)?;
        let free = &self.sys.free;
        let rate = |at: &[f64]| -> Result<Vec<f64>, FeaError> {
            let mut flow = vec![0.0; at.len()];
            self.sys.k.mul(at, &mut flow)?;
            let b: Vec<f64> = free.iter().map(|&i| self.sys.f[i] - flow[i]).collect();
            let mut out = vec![0.0; at.len()];
            free.iter().zip(self.solve(&b)?).for_each(|(&i, x)| out[i] = x);
            Ok(out)
        };
        let on = |t: &[f64], r: &[f64], h: f64| -> Vec<f64> { t.iter().zip(r).map(|(t, r)| t + h * r).collect() };
        let first = rate(at)?;
        let half = on(at, &first, (1.0 - GAMMA) * h);
        let last = rate(&half)?;
        let end = on(&half, &last, GAMMA * h);
        let mut given = vec![0.0; self.sys.heats.len()];
        for (t, r, w) in [(&on(at, &first, GAMMA * h), &first, 1.0 - GAMMA), (&end, &last, GAMMA)] {
            let into = self.sys.gives(a, t, &self.drawn(t, r)?)?;
            given.iter_mut().zip(into).for_each(|(g, x)| *g += w * h * x);
        }
        Ok(Stepped { at: end, rate: last, given })
    }
}

fn refused(e: SolveRefusal) -> FeaError {
    match e {
        SolveRefusal::Stopped { .. } => FeaError::Stopped { stage: Stage::Heating },
        e => FeaError::Solve(e),
    }
}

/// The steps from nought to `end`: each stretch as long as all before it, `n` steps in each.
fn lengths(end: f64, n: usize) -> Vec<f64> {
    let first = end / libm::exp2((BLOCKS - 1) as f64);
    (0..BLOCKS).flat_map(|b| core::iter::repeat_n(if b == 0 { first } else { first * libm::exp2((b - 1) as f64) } / n as f64, n)).collect()
}

/// THE road, as [`super::solve`]'s.
pub(crate) fn warm(s: &Study, heats: Vec<(usize, Heat)>, joints: &[Joint], until: Until, watch: &mut dyn FnMut(Progress) -> bool) -> Result<Warming, FeaError> {
    match until {
        Until::Time(t) if t > 0.0 && t.is_finite() => {}
        Until::Reach(k) if k != 0.0 && k.is_finite() => {}
        _ => return Err(FeaError::NonFinite { what: "time", index: 0 }),
    }
    let stop = || FeaError::Stopped { stage: Stage::Heating };
    let mut tell = |x: f64| watch(Progress { stage: Stage::Heating, fraction: Some(x.min(1.0)), work: None });
    let a = active(s)?;
    let sys = Sys::new(s, &a, heats, joints, true, &mut tell)?;
    let caps = s.materials().iter().map(|(m, _)| capacity(m)).collect::<Result<Vec<_>, _>>()?;
    let recalled = sys.recalled || caps.iter().any(|c| c.1);
    let (nn, m) = (a.nodes.len(), a.order.nodes());
    let words = core::mem::size_of::<f64>();
    // C, its free part, M; every saved time twice, and what a step holds.
    let saved = BLOCKS * STEPS;
    let (kb, count) = (SymCsr::csr_bytes(nn, sys.k.nnz()), a.elements().saturating_mul(m * (m + 1) / 2));
    let holding = sys.kept.saturating_add(3 * kb).saturating_add((2 * saved + 12).saturating_mul(nn * words));
    let building = holding.saturating_add(count.saturating_mul(core::mem::size_of::<(usize, usize, f64)>())).saturating_add(SymCsr::assembly_bytes(nn, count));
    if building > s.budget {
        return Err(FeaError::TooLarge { elements: a.elements(), dofs: nn, bytes: building, budget: s.budget });
    }
    let mut t = Vec::with_capacity(count);
    for e in 0..a.elements() {
        let mut ce = [[0.0f64; 10]; 10];
        crate::kinds::mass_element(a.order, &a.coords(e), caps[s.body_of(e)].0, e, &mut ce)?;
        let cell = a.cell(e);
        for i in 0..m {
            t.extend((i..m).map(|j| (cell[i].min(cell[j]), cell[i].max(cell[j]), ce[i][j])));
        }
    }
    let c = SymCsr::from_triplets(nn, &t, usize::MAX)?;
    drop(t);
    let cff = sys.of_free(&c)?;
    let mut st = Stepper { s, sys: &sys, c, cff, room: s.budget - holding, made: None };
    let range = |at: &[f64]| sys.free.iter().map(|&i| at[i]).chain(sys.held.iter().flatten().map(|h| h.0)).fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), x| (l.min(x), h.max(x)));

    // HOW LONG: with either length of step, stretches until the slowest place has passed, then that last step's own length.
    let mut ends = [0.0f64; 2];
    let end = match until {
        Until::Time(t) => t,
        Until::Reach(to) => {
            let past = |at: &[f64]| { let (l, h) = range(at); if to > 0.0 { l - to } else { to - h } };
            if sys.heats.iter().any(|h| !matches!(h.1, Heat::Power { .. })) {
                let settled = super::steady(s, &a, &sys, &mut tell)?;
                if !(past(&settled.at) > 1e-6 * libm::fabs(to)) {
                    let (l, h) = range(&settled.at);
                    return Err(FeaError::NeverReaches { to, settles: if to > 0.0 { l } else { h } });
                }
            }
            // The time heat takes to cross the part, by its slowest metal; a ten thousandth of it to begin with.
            let size = crate::support::centre(&a).1;
            let slowest = caps.iter().zip(&sys.mats).map(|(c, k)| c.0 / k.0).fold(0.0, f64::max) * size * size;
            for (e, n) in [STEPS, 2 * STEPS].into_iter().enumerate() {
                let (mut at, mut now, mut h) = (sys.start.clone(), 0.0, slowest * 1e-4 / n as f64);
                'march: for b in 0..=MOST_BLOCKS {
                    if b == MOST_BLOCKS {
                        return Err(FeaError::NeverReaches { to, settles: { let (l, h) = range(&at); if to > 0.0 { l } else { h } } });
                    }
                    for _ in 0..n {
                        let next = st.step(&a, &at, h, &mut || tell(0.0))?;
                        if !tell(0.0) {
                            return Err(stop());
                        }
                        if past(&next.at) < 0.0 {
                            (at, now) = (next.at, now + h);
                            continue;
                        }
                        // Between nought and one step: the false position, halving where it creeps.
                        let (mut lo, mut hi, mut fl, mut fh) = (0.0, h, past(&at), past(&next.at));
                        for turn in 0..40 {
                            let x = if turn % 3 == 2 { 0.5 * (lo + hi) } else { lo + (hi - lo) * fl / (fl - fh) };
                            let x = if x > lo && x < hi { x } else { 0.5 * (lo + hi) };
                            if fh <= 1e-9 * libm::fabs(to) || hi - lo <= 1e-9 * hi {
                                break;
                            }
                            let f = past(&st.step(&a, &at, x, &mut || tell(0.0))?.at);
                            if f < 0.0 { (lo, fl) = (x, f) } else { (hi, fh) = (x, f) }
                        }
                        ends[e] = now + hi;
                        break 'march;
                    }
                    if b > 0 {
                        h *= 2.0;
                    }
                }
            }
            ends[1]
        }
    };

    // THE TWO RUNS, the shorter steps last.
    let mut runs: [Vec<Vec<f64>>; 2] = Default::default();
    let mut seen: Vec<Temperatures> = Vec::with_capacity(saved);
    let (mut given, mut steps, mut step) = (vec![0.0f64; sys.heats.len()], 0, [f64::INFINITY, 0.0f64]);
    let mut at_end = sys.start.clone();
    for (e, n) in [STEPS, 2 * STEPS].into_iter().enumerate() {
        let (mut at, mut now) = (sys.start.clone(), 0.0);
        let hs = lengths(end, n);
        for (i, &h) in hs.iter().enumerate() {
            if !tell((e as f64 * 0.34 + 0.33 * (1.0 + e as f64) * i as f64 / hs.len() as f64).min(1.0)) {
                return Err(stop());
            }
            let next = st.step(&a, &at, h, &mut || true)?;
            now += h;
            at = next.at;
            if e == 1 {
                given.iter_mut().zip(&next.given).for_each(|(g, x)| *g += x);
                (steps, step) = (steps + 1, [step[0].min(h), step[1].max(h)]);
            }
            if (i + 1) % (n / STEPS) == 0 {
                if e == 1 {
                    let into = sys.gives(&a, &at, &st.drawn(&at, &next.rate)?)?;
                    let mut t = sys.told(&a, at.clone(), into, recalled)?;
                    t.when = Some(if i + 1 == hs.len() { end } else { now });
                    seen.push(t);
                }
                runs[e].push(at.clone());
            }
        }
        at_end = at;
    }
    let [rough, fine] = runs;
    let halved = rough.iter().flatten().zip(fine.iter().flatten()).map(|(a, b)| libm::fabs(a - b)).fold(0.0, f64::max);
    // What the part keeps, the held faces' own first jump left out of both.
    let mut whole = vec![0.0; nn];
    let grown: Vec<f64> = at_end.iter().zip(&sys.start).map(|(a, b)| a - b).collect();
    st.c.mul(&grown, &mut whole)?;
    let kept = whole.iter().sum::<f64>() / WATT;
    let (net, moved) = (given.iter().sum::<f64>(), given.iter().map(|x| libm::fabs(*x)).sum::<f64>() + whole.iter().map(|x| libm::fabs(*x)).sum::<f64>() / WATT);
    let (apart, allowed) = (libm::fabs(net - kept), (s.balance_rel * moved).max(1e-9 * moved));
    if !(apart <= allowed) {
        return Err(FeaError::HeatUnbalanced { into: net, out: kept, apart, allowed });
    }
    let bounds = sys.heats.iter().filter_map(|h| match h.1 { Heat::Held { at, .. } => Some(at), Heat::Film { air, .. } | Heat::Rest { air, .. } => Some(air), Heat::Power { .. } => None });
    let (lo, hi) = bounds.fold((0.0f64, 0.0f64), |(l, h), x| (l.min(x), h.max(x)));
    let watts = sys.heats.iter().any(|h| matches!(h.1, Heat::Power { watts, .. } if watts != 0.0));
    let outside = (!watts).then(|| fine.iter().map(|t| { let (l, h) = range(t); (lo - l).max(h - hi) }).fold(0.0, f64::max));
    let halved_end = matches!(until, Until::Reach(_)).then(|| libm::fabs(ends[0] - ends[1]));
    Ok(Warming { asked: until, end, seen, rough, halved, halved_end, steps, step, given: net, kept, outside, places: Vec::new() })
}
