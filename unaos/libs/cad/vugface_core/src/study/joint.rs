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
pub const NOT_IN_IT: &str = "not in it: the thread is not drawn, and what is said of it is worked out from what the shank carries; the nut is one piece with the bolt; the twist of tightening and what the parts settle afterwards are left out, and both take some of the pull away";
/// Said of a bolt whose thread no figure can be given for (SR1902).
pub const SHANK_ONLY: &str = "this is for the bolt's plain shank: the thread, where bolts break, is not in it";
/// Said with every figure of a thread that swings.
pub const NOTCHED: &str = "what swings in the thread and under the head is counted as many times as the table of threaded parts in Shigley's Mechanical Engineering Design says, and what stands is not (recalled, not checked against the book); a thread rolled is better than one cut";

impl Draft {
    /// The steps of this draft: its kind's, and where the study tightens a bolt the step it goes on in; where it has heat, when that is read.
    pub fn steps(&self) -> Vec<Step> {
        steps(&self.what).into_iter().chain(self.ordered.then_some(Step::Number(ORDER, ""))).chain(self.times()).collect()
    }

    /// Whether this one is asked for its step: a load, or a support that moves, of a study `of` that tightens a bolt, or one that has a step.
    pub(super) fn in_order(mut self, doc: &Doc, of: &str) -> Draft {
        let goes = match &self.what {
            What::Load(_) | What::Heat(_) => true,
            What::Support(k) => k.moves(),
            _ => false,
        };
        let was = self.replaces.and_then(|i| doc.stmts.get(i)).and_then(|s| match s.plain() {
            Stmt::Load { step, .. } | Stmt::Support { step, .. } | Stmt::Heat { step, .. } => *step,
            _ => None,
        });
        // SR1905: one more heat goes on with the others.
        let with = doc.stmts.iter().filter(|_| matches!(self.what, What::Heat(_)) && self.replaces.is_none()).find_map(|s| match s.plain() {
            Stmt::Heat { study, step, .. } if study == of => *step,
            _ => None,
        });
        let was = was.or(with);
        let bolts = doc.stmts.iter().enumerate().any(|(i, s)| Some(i) != self.replaces && matches!(s.plain(), Stmt::Load { study, kind: LoadKind::Preload { .. }, .. } if study == of));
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

/// FEA-BOLT-HEAT (SR1905): `s` with its heat in `step`, where it is one of `of`'s: what warms the parts goes on in one step.
pub(super) fn heat_in(s: Stmt, of: &str, step: Option<u32>) -> Stmt {
    match s {
        Stmt::Driven { stmt, exprs } => Stmt::Driven { stmt: alloc::boxed::Box::new(heat_in(*stmt, of, step)), exprs },
        Stmt::Bodies { stmt, more } => Stmt::Bodies { stmt: alloc::boxed::Box::new(heat_in(*stmt, of, step)), more },
        Stmt::Heat { id, study, kind, face, .. } if study == of => Stmt::Heat { id, study, kind, face, step },
        s => s,
    }
}

/// The tail of a row whose statement says its step.
pub(super) fn step_words(step: Option<u32>) -> String {
    step.map(|n| format!(", in step {n}")).unwrap_or_default()
}

/// FEA-THREAD (SR1902): the tail of a bolt's row: its thread as the document says it.
pub(super) fn thread_words(k: &LoadKind) -> String {
    let LoadKind::Preload { thread, pitch, .. } = k else { return String::new() };
    let made = match thread {
        None => ", its thread taken as cut (Left / Right: rolled, or none)".to_string(),
        Some(doc_core::BoltThread::None) => ", with no thread".to_string(),
        Some(t) => format!(", its thread {}", t.word()),
    };
    made + &pitch.map(|p| format!(", its pitch {} mm", plain(p))).unwrap_or_default()
}

pub(super) fn is_bolt<X: Face>(view: &View<X>, kind: RowKind) -> bool {
    let RowKind::Load(i) = kind else { return false };
    view.design.journal.doc.stmts.get(i).is_some_and(|s| matches!(s.plain(), Stmt::Load { kind: LoadKind::Preload { .. }, .. }))
}

/// Left / Right on a bolt: as it is taken (cut), cut, rolled, none, and round again.
pub(super) fn next_thread<X: Face>(view: &mut View<X>, kind: RowKind, on: bool) -> bool {
    use doc_core::BoltThread;
    use fea_core::root::Made;
    const ALL: [Option<BoltThread>; 4] = [None, Some(BoltThread::Made(Made::Rolled)), Some(BoltThread::None), Some(BoltThread::Made(Made::Cut))];
    fn turned(s: Stmt, by: usize) -> Stmt {
        match s {
            Stmt::Driven { stmt, exprs } => Stmt::Driven { stmt: alloc::boxed::Box::new(turned(*stmt, by)), exprs },
            Stmt::Bodies { stmt, more } => Stmt::Bodies { stmt: alloc::boxed::Box::new(turned(*stmt, by)), more },
            Stmt::Load { id, study, kind: LoadKind::Preload { force, thread, pitch }, face, stands, step } => {
                let at = ALL.iter().position(|t| *t == thread).unwrap_or(0);
                let thread = ALL[(at + by) % ALL.len()];
                Stmt::Load { id, study, kind: LoadKind::Preload { force, thread, pitch: pitch.filter(|_| thread != Some(BoltThread::None)) }, face, stands, step }
            }
            s => s,
        }
    }
    let RowKind::Load(i) = kind else { return false };
    let mut stmts = view.design.journal.doc.stmts.clone();
    stmts[i] = turned(stmts[i].clone(), if on { 1 } else { ALL.len() - 1 });
    let r = commit(view, stmts);
    after_commit(view, r)
}

/// The lowest factor against yield of a bolt's two notches; None where nothing is read of them.
pub(super) fn notch_yield(b: &doc_core::SolvedBolt) -> Option<f64> {
    b.notches.as_ref()?.iter().filter_map(|n| n.against_yield).reduce(f64::min)
}

/// What is said of a bolt's thread whether or not anything swings.
fn thread_lines(b: &doc_core::SolvedBolt) -> String {
    use doc_core::PitchFrom;
    let (of, t) = (&b.of, &b.thread);
    let Some(made) = t.made else { return format!("bolt {of} is a plain rod (thread=none): nothing is said of a thread") };
    let none = |why: &str| format!("bolt {of}: no figure for its thread, where bolts break: {why}");
    let Some((_, from)) = t.pitch else {
        return none(&format!("its shank, {} mm, is no size of the table (M1.6 to M30); write pitch= on it", plain(t.d)));
    };
    let Some([n, _]) = &b.notches else {
        return none("its shank is not one whole solid round bar: half of one at a plane of symmetry, or a hollow one; draw it whole");
    };
    let pitch = match from {
        PitchFrom::Line => "",
        PitchFrom::Note => ", the pitch as its note says",
        PitchFrom::Coarse => ", the coarse pitch of its size (recalled)",
    };
    let taken = if t.said { "" } else { "; nothing on it says how it was made, so the worse is taken" };
    let y = n.against_yield.map(|y| format!(": factor {} against yield", num(y))).unwrap_or_default();
    format!("bolt {of} in its thread, {}, {}{taken}{pitch}: {} mm² there, and the most it is stressed to by its pull, its push and its bending is {} MPa{y}", t.text(), made.word(), num(n.area), num(n.highest))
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
        out.push(thread_lines(b));
    }
    let tight = j.bolts.iter().map(|b| b.answer.step).max().unwrap_or(1);
    for (i, c) in s.contacts.iter().enumerate() {
        out.extend(clamp(c, &j.steps[tight - 1][i], &j.steps[last - 1][i], tight, last));
    }
    if j.rounds > 0 {
let parts = if j.parts > 1 { format!("; places lift and land on the way, so it was gone through in {} steps each time, and half as many change nothing here by more than {}", j.parts, percent(fea_core::contact::PARTS_TELL, false)) } else { String::new() };
        out.push(format!("the figures here are of the joint bedded in: step {last} was put on and taken back {} times before {} and its forces came back within {}{parts}", j.rounds, if j.creeps.is_some() { "each round was as the one before it" } else { "nothing in it slid on any more" }, percent(fea_core::contact::REPEATS, false)));
    }
    out.extend(creeps(s, j));
    for c in j.let_go.iter().filter_map(|&i| s.contacts.get(i)) {
        out.push(format!("contact {} lets go altogether each time the load comes: nothing holds {} and {} together for that moment, and whether the joint creeps along from one time to the next is not worked out; tighten it more", c.id, c.of[0], c.of[1]));
    }
    if !j.bolts.is_empty() {
        out.push(NOT_IN_IT.to_string());
    }
    out
}

/// FEA-CREEP (SR1910): a contact that may creep by less than the mesh can tell from nought: how much at most, and what that would come to.
fn creeps(s: &Solved, j: &SolvedJoint) -> Option<String> {
    let k = j.creeps?;
    let c = s.contacts.get(k.contact)?;
    let mm = |x: f64| fea_core::kinds::sig4(x);
    Some(format!(
        "contact {}: whether it creeps cannot be told on this mesh: each time the load comes and goes {} goes to and fro over {} by {} mm and is left some {} mm further on, and such a mesh can be out by up to {} mm; after {} rounds that could be its whole stroke. A finer mesh says more; a shoulder or a pin makes sure",
        c.id, c.of[1], c.of[0], mm(k.stroke), mm(k.read), mm(k.most()), plain(k.rounds())
    ))
}

/// What goes with every figure of how long a part of such a joint lasts.
pub(super) fn while_it_holds(j: &SolvedJoint) -> Option<String> {
    j.creeps.map(|k| format!("; and this holds for {} rounds only, unless a finer mesh shows that the joint does not creep (above)", plain(k.rounds())))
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
        (false, _) => match super::bonded::lifting(&c.answer) {
            Some(w) => format!("contact {id} is pressed at every place, but {w}"),
            None => format!("contact {id} has not opened: it is pressed all over"),
        },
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
    out.push(if b.notches.is_some() { NOTCHED } else { SHANK_ONLY }.to_string());
    out
}
