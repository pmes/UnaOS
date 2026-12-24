// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-BOLT (LEDGER SR1843) on the study screen: a bolt among the loads (`preload=`), the step a load goes on in, and what a result says of a
//! joint put together in steps: each bolt, what is left of each clamp, whether it opened or slid, and what is never in it.

use super::*;
use doc_core::SolvedJoint;
use fea_core::peak::percent;

/// The chooser's word.
pub(super) const NAME: &str = "a bolt tightened to a force (pick its round face)";
/// The entry's last figure in a study that tightens a bolt.
pub(super) const ORDER: &str = "the step it goes on in, from 1 (nothing typed: a bolt first, all else after the last bolt)";

/// Said of every joint: what no figure here has in it.
pub const NOT_IN_IT: &str = "not in it: the thread is not drawn, so its notch, where bolts break, is not counted; the nut is one piece with the bolt; the twist of tightening and what the parts settle afterwards are left out, and both take some of the pull away";
/// Said of a bolt's life.
pub const SHANK_ONLY: &str = "this is for the bolt's plain shank: the thread, where bolts break, is not in it and no factor was put in for it";

impl Draft {
    /// The steps of this draft: its kind's, and where the study tightens a bolt the step it goes on in; where it has heat, when that is read.
    pub fn steps(&self) -> Vec<Step> {
        steps(&self.what).into_iter().chain(self.ordered.then_some(Step::Number(ORDER, ""))).chain(self.times()).collect()
    }

    /// Whether this one is asked for its step: a load, or a support that moves, of a study `of` that tightens a bolt, or one that has a step.
    pub(super) fn in_order(mut self, doc: &Doc, of: &str) -> Draft {
        let goes = match &self.what {
            What::Load(k) => !matches!(k, LoadKind::Temperature(_)),
            What::Support(k) => k.moves(),
            _ => false,
        };
        let was = self.replaces.and_then(|i| doc.stmts.get(i)).and_then(|s| match s.plain() {
            Stmt::Load { step, .. } | Stmt::Support { step, .. } => *step,
            _ => None,
        });
        let bolts = doc.stmts.iter().enumerate().any(|(i, s)| Some(i) != self.replaces && matches!(s.plain(), Stmt::Load { study, kind: LoadKind::Preload(_), .. } if study == of));
        self.order = was.filter(|_| goes);
        self.ordered = goes && (bolts || was.is_some());
        self
    }

    /// The step typed taken; Err says what is wrong.
    pub(super) fn take_order(&mut self) -> Result<(), String> {
        let t = self.text.trim();
        self.order = match t.parse::<u32>() {
            _ if t.is_empty() => None,
            Ok(n) if n > 0 => Some(n),
            _ => return Err("the step: a whole number from 1, or nothing".into()),
        };
        Ok(())
    }
}

/// The tail of a row whose statement says its step.
pub(super) fn step_words(step: Option<u32>) -> String {
    step.map(|n| format!(", in step {n}")).unwrap_or_default()
}

fn newtons(x: f64) -> String {
    format!("{} N", num(x))
}

/// THE LINES of a joint in steps, before what is said of each contact and each body.
pub(super) fn lines(s: &Solved, j: &SolvedJoint) -> Vec<String> {
    let last = j.steps.len();
    let mut out = Vec::new();
    let order: Vec<String> = j.order.iter().enumerate().map(|(i, x)| format!("{} {}", i + 1, x.join(" and "))).collect();
    out.push(format!("put on in {last} step{}: {}; within a step all goes on together", if last == 1 { "" } else { "s" }, order.join(", then ")));
    for b in &j.bolts {
        let a = &b.answer;
        let (id, of, reached) = (&b.id, &b.of, a.forces[a.step - 1]);
        out.push(format!("bolt {of} ({id}): tightened to {}, {} asked for", newtons(reached), newtons(a.asked)));
        let now = a.forces[last - 1];
        let by = now - reached;
        let change = match libm::fabs(by) <= 1e-6 * a.asked {
            true => "as much as it was tightened to".to_string(),
            false => format!("{} {} than it was tightened to", newtons(libm::fabs(by)), if by > 0.0 { "more" } else { "less" }),
        };
        if last > a.step {
            let each: Vec<String> = a.forces.iter().enumerate().skip(a.step).map(|(i, f)| format!("{} after step {}", newtons(*f), i + 1)).collect();
            out.push(format!("bolt {of} pulls with {}: {change}", each.join(", ")));
        }
        if a.across[last - 1] > 1e-3 * a.asked {
            out.push(format!("bolt {of} is pushed sideways too, with {}: it bends to carry that, which is not to be counted on in a real joint", newtons(a.across[last - 1])));
        }
    }
    let tight = j.bolts.iter().map(|b| b.answer.step).max().unwrap_or(1);
    for (i, c) in s.contacts.iter().enumerate() {
        out.extend(clamp(c, &j.steps[tight - 1][i], &j.steps[last - 1][i], tight, last));
    }
    if j.rounds > 0 {
let parts = if j.parts > 1 { format!("; places lift and land on the way, so it was gone through in {} steps each time, and half as many change nothing here by more than {}", j.parts, percent(fea_core::contact::PARTS_TELL, false)) } else { String::new() };
        out.push(format!("the figures here are of the joint bedded in: step {last} was put on and taken back {} times before nothing in it slid on any more and its forces came back within {}{parts}", j.rounds, percent(fea_core::contact::REPEATS, false)));
    }
    for c in j.let_go.iter().filter_map(|&i| s.contacts.get(i)) {
        out.push(format!("contact {} lets go altogether each time the load comes: nothing holds {} and {} together for that moment, and whether the joint creeps along from one time to the next is not worked out; tighten it more", c.id, c.of[0], c.of[1]));
    }
    if !j.bolts.is_empty() {
        out.push(NOT_IN_IT.to_string());
    }
    out
}

/// Whether contact `i` has opened: what rounding leaves on it is no clamp.
pub(super) fn opened(j: &SolvedJoint, i: usize) -> bool {
    let (last, most) = (j.steps.len() - 1, j.steps.iter().map(|s| s[i].force).fold(0.0, f64::max));
    j.steps[last][i].force <= 1e-6 * most
}

/// One contact: what is left of its clamp and where the least, whether it opened, whether it slid.
fn clamp(c: &doc_core::SolvedContact, was: &fea_core::contact::StepContact, now: &fea_core::contact::StepContact, tight: usize, last: usize) -> Vec<String> {
    let (id, [a, b], area) = (&c.id, &c.of, c.answer.area);
    // Two ends of one part, between a bolt's head and its nut for one: each carries the clamp.
    let nil = 1e-6 * was.force;
    let ends = |x: &fea_core::contact::StepContact| if was.back > nil { format!("{} and {}", newtons(x.force - x.back), newtons(x.back)) } else { newtons(x.force) };
    // What rounding leaves on a face that has opened is no clamp.
    if now.force <= nil {
        return vec![format!("contact {id}: the joint has OPENED between {a} and {b}: {} pressed it after step {tight}, nothing does now", ends(was))];
    }
    let at = if was.back > nil { " at its two ends" } else { "" };
    let mut out = Vec::new();
    let least = c.answer.lowest().map(|(p, at)| format!(", the least of it {} MPa at ({}, {}, {}) mm", num(p), num(at.x), num(at.y), num(at.z))).unwrap_or_default();
    out.push(match last > tight {
        true => format!("contact {id}: {} of clamp left between {a} and {b}{at}, of the {} after step {tight}{least}", ends(now), ends(was)),
        false => format!("contact {id}: {} of clamp between {a} and {b}{at}{least}", ends(now)),
    });
    if was.back > nil && now.back.min(now.force - now.back) <= nil {
        out.push(format!("contact {id}: the joint has OPENED at one of the two ends: nothing presses there now, and the bolt carries the whole load"));
    }
    let (open, before) = (1.0 - now.pressed / area, 1.0 - was.pressed / area);
    out.push(match (open > 1e-9, open > before + 1e-9) {
        (false, _) => format!("contact {id} has not opened: it is pressed all over"),
        (true, true) if last > tight => format!("contact {id} has opened over {} of its face, where {} was open after step {tight}", percent(open, false), percent(before, false)),
        _ => format!("contact {id} has not opened further: {} of its face is not pressed, as after step {tight}", percent(open, false)),
    });
    if let Some(mu) = c.answer.rub.map(|r| r.mu) {
        let (used, most) = (now.side.mag(), mu * now.force);
        let friction = match used <= 1e-6 * most {
            true => format!("nothing pushes it along, and friction could carry {} (its coefficient {} times the clamp)", newtons(most), num(mu)),
            false => format!("friction carries {} along it, of the {} it can (its coefficient {} times the clamp)", newtons(used), newtons(most), num(mu)),
        };
        // Every place gives all it has, and most of it one way: only the bolts, or the parts' own shape, stop it now. (Tightening alone makes a
        // ring creep outward all round, which pushes nowhere.)
        let all = c.answer.rub.is_some_and(|r| r.used >= r.most * (1.0 - 1e-6)) && used > 0.5 * most;
        out.push(match (all, now.far > 1e-9) {
            (true, _) => format!("contact {id} has SLID, all of it, by up to {} mm in step {last}: {friction}. Count on friction alone, and tighten more or load less", num(now.far)),
            (false, true) => format!("contact {id} has not slid as a whole: places creep, by {} mm at most in step {last}; {friction}", num(now.far)),
            (false, false) => format!("contact {id} has not slid: {friction}"),
        });
    }
    out
}

/// What the study took.
pub(super) fn cost(j: &SolvedJoint, dofs: usize, secs: f64) -> String {
    let sweeps: Vec<String> = j.sweeps.iter().map(|n| n.to_string()).collect();
    format!("{dofs} degrees of freedom, solved directly once and reduced to the {} corners of the contact faces; the steps settled in {} sweeps of them; {} s in all", j.corners, sweeps.join(" and "), num(secs))
}

/// The words of what swings in a study in steps, and what stands.
pub(super) fn who_swings(j: &SolvedJoint, c: fea_core::Cycle) -> String {
    let (last, before) = match j.order.split_last() {
        Some((l, b)) => (l.join(" and "), b.concat().join(" and ")),
        None => return String::new(),
    };
    let how = if c == fea_core::Cycle::Reversed { "swinging equally both ways" } else { "put on and taken off" };
    format!("{last} {how}, {before} standing")
}

/// What is said of a bolt's life besides: how much of the swing it feels.
pub(super) fn bolt_life(j: &SolvedJoint, of: &str) -> Vec<String> {
    let Some(b) = j.bolts.iter().find(|b| b.of == of) else { return Vec::new() };
    let mut out = Vec::new();
    if let Some(off) = b.answer.other {
        let on = b.answer.forces[j.steps.len() - 1];
        out.push(format!("bolt {of} feels a swing of {} in its pull, from {} to {}", newtons(libm::fabs(on - off)), newtons(on.min(off)), newtons(on.max(off))));
    }
    out.push(SHANK_ONLY.to_string());
    out
}
