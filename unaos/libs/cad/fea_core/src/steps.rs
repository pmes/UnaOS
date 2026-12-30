// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Vug (CODEX §2, 3D) — shared-core: LOADS IN AN ORDER (FEA-BOLT, LEDGER SR1840): what is on at each step's end of a study of bodies
//! in contact, bolts tightened among them, given to crate::contact's walk; and the same study swinging, its last step put on and taken off.
//!
//! A study with no bolt and all in step 1 never comes here: it is [`super::run_watched`]'s, bit for bit.

use super::*;
use crate::contact::{Bolt, History, Put, Stand, Walk};
use crate::fatigue::Cycle;
use crate::study::{loads, resolved};

impl BondedStudy<'_> {
    /// Some of it is put on in an order.
    pub fn stepped(&self) -> bool {
        self.reduced || !self.bolts.is_empty() || self.load_steps.iter().chain(&self.support_steps).any(|&k| k != 1) || self.warms().is_some_and(|k| k != 1)
    }

    fn load_step(&self, i: usize) -> usize {
        self.load_steps.get(i).copied().unwrap_or(1)
    }

    fn support_step(&self, i: usize) -> usize {
        self.support_steps.get(i).copied().unwrap_or(1)
    }

    /// FEA-BOLT-HEAT (SR1905): the step the parts' own temperatures go on in.
    fn warms(&self) -> Option<usize> {
        self.heat_step.or(self.heat.map(|_| 1))
    }

    /// The last step's number.
    pub fn last_step(&self) -> usize {
        let loads = (0..self.loads.len()).map(|i| self.load_step(i));
        let moves = (0..self.supports.len()).filter(|&i| self.supports[i].1.moves()).map(|i| self.support_step(i));
        loads.chain(moves).chain(self.bolts.iter().map(|b| b.step)).chain(self.warms()).max().unwrap_or(1)
    }

    fn checked(&self) -> Result<(), FeaError> {
        if self.contacts.is_empty() {
            return Err(FeaError::StepsWithoutContact);
        }
        for (i, b) in self.bolts.iter().enumerate() {
            let refuse = |what| Err(FeaError::Bolt { body: b.body, what });
            if b.body >= self.bodies.len() {
                return Err(FeaError::BondNodes { body: self.bodies.len(), what: "a bolt is a body past the list" });
            }
            if !(b.force > 0.0 && b.force.is_finite()) {
                return refuse("a bolt is tightened to a force over nought");
            }
            if self.bolts[..i].iter().any(|o| o.body == b.body) {
                return refuse("it is tightened twice; give it one preload, the force it is left with");
            }
        }
        let last = self.last_step();
        if (0..self.loads.len()).any(|i| self.load_step(i) == 0) || (0..self.supports.len()).any(|i| self.support_step(i) == 0) || self.bolts.iter().any(|b| b.step == 0) || self.warms() == Some(0) {
            return Err(FeaError::StepEmpty { step: 0, last });
        }
        for k in 1..=last {
            let loads = (0..self.loads.len()).any(|i| self.load_step(i) == k);
            let moves = (0..self.supports.len()).any(|i| self.supports[i].1.moves() && self.support_step(i) == k);
            // An interference is there from the start.
            if !(loads || moves || self.warms() == Some(k) || self.bolts.iter().any(|b| b.step == k) || k == 1 && self.contacts.iter().any(|c| c.over != 0.0 || c.crown.is_some())) {
                return Err(FeaError::StepEmpty { step: k, last });
            }
        }
        Ok(())
    }

    /// The study with what is on at the end of step `k`: `last` times what the last step puts on (nought: it is off again).
    fn at_step(&self, k: usize, last: f64) -> Self {
        let mut x = self.clone();
        let end = self.last_step();
        let share = |step: usize| if step > k { 0.0 } else if step == end { last } else { 1.0 };
        x.loads = self.loads.iter().enumerate().filter_map(|(i, l)| Some(share(self.load_step(i))).filter(|&w| w != 0.0).map(|w| (l.0, if w == 1.0 { l.1.clone() } else { times(&l.1, w) }))).collect();
        for (i, p) in x.supports.iter_mut().enumerate() {
            let w = share(self.support_step(i));
            if let (Support::Moved { by, .. } | Support::CylinderMoved { by, .. } | Support::PointMoved { by, .. }, true) = (&mut p.1, w != 1.0) {
                *by = if w == 0.0 { Vec3::ZERO } else { *by * w };
            }
        }
        x.heat = self.heat.filter(|_| self.warms().is_some_and(|w| w <= k));
        x
    }
}

/// `l`, `w` times as much.
fn times(l: &Load, w: f64) -> Load {
    let mut l = l.clone();
    match &mut l {
        Load::Force { total, .. } | Load::Bearing { total, .. } => *total = *total * w,
        Load::Pressure { p, .. } => *p *= w,
        Load::Gravity { g } => *g = *g * w,
        Load::Remote { force, .. } => *force = *force * w,
        Load::Moment { moment, .. } => *moment = *moment * w,
        Load::Temperature { delta } => *delta *= w,
    }
    l
}

/// The study whose last step swings (SR1842): its answer with that step on, and at the swing's other end, after as many rounds as it takes to
/// repeat ([`History::rounds`]). Turned round, or taken off, as `cycle` says.
pub fn run_swung(s: &BondedStudy, cycle: Cycle, watch: &mut dyn FnMut(Progress) -> bool) -> Result<(BondedResult, BondedResult), FeaError> {
    let k = s.last_step();
    let swings = (0..s.loads.len()).any(|i| s.load_step(i) == k) || (0..s.supports.len()).any(|i| s.supports[i].1.moves() && s.support_step(i) == k);
    if !swings || k == 1 || s.bolts.iter().any(|b| b.step == k) {
        return Err(FeaError::NothingSwings);
    }
    if s.heat.is_some() && s.warms() == Some(k) || (0..s.loads.len()).any(|i| s.load_step(i) == k && matches!(s.loads[i].1, Load::Temperature { .. })) {
        return Err(FeaError::HeatSwings);
    }
    let (on, off) = go(s, Some(if cycle == Cycle::Reversed { -1.0 } else { 0.0 }), watch)?;
    Ok((on, off.ok_or(FeaError::NothingSwings)?))
}

pub(super) fn run(s: &BondedStudy, watch: &mut dyn FnMut(Progress) -> bool) -> Result<BondedResult, FeaError> {
    Ok(go(s, None, watch)?.0)
}

fn go(s: &BondedStudy, off: Option<f64>, watch: &mut dyn FnMut(Progress) -> bool) -> Result<(BondedResult, Option<BondedResult>), FeaError> {
    s.checked()?;
    gripped_apart(s)?;
    let nodes = contact::split(s)?;
    let mut t = s.clone();
    t.bodies.iter_mut().zip(&nodes).for_each(|(b, n)| b.nodes = n);
    let mut c = Contacts::new(&t)?;
    let bolts: Vec<(Bolt, Vec3)> = t.bolts.iter().map(|b| Ok((b.clone(), crate::cylinder::cylinder(t.bodies[b.body].mesh, &b.face, t.tol)?.axis))).collect::<Result<_, FeaError>>()?;
    let (mesh, of) = whole(&t)?;
    let last = t.last_step();
    let states: Vec<BondedStudy> = (1..=last).map(|k| t.at_step(k, 1.0)).chain(off.map(|w| t.at_step(last, w))).collect();
    let mut parts: Vec<Parts> = Vec::new();
    for x in &states {
        let mut p = parts_of(x, &mesh, of.clone());
        p.bytes = p.bytes.saturating_add(c.bytes);
        placed(x, &p)?;
        parts.push(p);
    }
    // The frames hold the same nodes in every state; what they move differs.
    let end = last - 1;
    {
        let w = as_one(&states[end], &mesh, &parts[end]);
        let a = active(&w)?;
        c.place(&a, &crate::support::frames(&w, &a)?, &of, t.tol)?;
    }
    let c = &c;
    let mut puts = Vec::new();
    let mut recalled = false;
    for (x, p) in states.iter().zip(&parts) {
        let mut w = as_one(x, &mesh, p);
        w.contacts = Some(c);
        let (a, fr) = resolved(&w)?;
        let (f, rho) = loads(&w, &a, &fr.faces)?;
        recalled |= rho;
        let moved = fr.moved.is_some().then(|| (0..a.nodes.len()).flat_map(|i| { let v = fr.moved_at(i); [v.x, v.y, v.z] }).collect());
        puts.push(Put { f, moved, warm: Warm::each(&w)? });
    }
    let swing = off.is_some().then(|| puts.remove(last));
    let mut w = as_one(&states[end], &mesh, &parts[end]);
    w.contacts = Some(c);
    let (a, fr) = resolved(&w)?;
    let d = w.mats()?;
    recalled |= d.recalled();
    let vectors = (puts.len() + swing.is_some() as usize).saturating_mul(2 * a.dofs() * core::mem::size_of::<f64>());
    let base = a.bytes().saturating_add(fr.bytes()).saturating_add(vectors).saturating_add(parts[end].bytes);
    if base > t.budget {
        return Err(FeaError::TooLarge { elements: a.elements(), dofs: a.dofs(), bytes: base, budget: t.budget });
    }
    let (k, peak) = crate::solve::assembled(&w, &a, &d, base, watch)?;
    let got = contact::walk(&w, &a, &fr, &d, c, k, &Walk { steps: &puts, bolts: &bolts, off: swing.as_ref(), most: t.most_corners, sweeps: t.most_sweeps }, base, peak, watch)?;
    // FEA-THREAD (SR1902): what each bolt's shank carries, at both ends of the swing.
    let mut history = got.history;
    for (b, (bolt, axis)) in history.bolts.iter_mut().zip(&bolts) {
        // Nothing warm swings: both ends are as warm.
        let warm = puts[end].warm[bolt.body].pulled(contact::shorter(*axis).map(|x| x * b.short));
        let (wide, on) = contact::shank(&w, &a, &d, bolt.body, &bolt.face, &warm, &got.last.u)?;
        let off = got.off.as_ref().map(|x| contact::shank(&w, &a, &d, bolt.body, &bolt.face, &warm, &x.u)).transpose()?.and_then(|x| x.1).unwrap_or_default();
        (b.d, b.shank) = (wide, on.map(|on| [on, off]));
    }
    let mut sv = got.solved;
    let mut read = |at: usize, x: Stand, f: &[f64]| -> Result<BondedResult, FeaError> {
        let mut w = as_one(&states[at], &mesh, &parts[at]);
        w.contacts = Some(c);
        let (a, fr) = resolved(&w)?;
        (sv.u, sv.contact) = (x.u, Some(alloc::boxed::Box::new(x.settled)));
        results(&states[at], &w, &a, &fr, &d, f, &sv, Some(&history), recalled, base, watch)
    };
    let on = read(end, got.last, &puts[end].f)?;
    let off = match (got.off, &swing) {
        (Some(x), Some(p)) => Some(read(last, x, &p.f)?),
        _ => None,
    };
    Ok((on, off))
}

/// What a bolt's shortening strains each body by.
pub(super) fn pulled(h: Option<&History>, th: &mut [Warm]) {
    for b in h.iter().flat_map(|h| &h.bolts) {
        th[b.body] = th[b.body].pulled(contact::shorter(b.axis).map(|x| x * b.short));
    }
}
