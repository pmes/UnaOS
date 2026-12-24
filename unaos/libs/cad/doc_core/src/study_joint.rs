//! A STUDY IN STEPS (FEA-BOLT, LEDGER SR1843): bolts tightened by `preload=`, loads put on by `step=`, as a solved study carries them.

use super::*;
use fea_core::bonded::{BondedResult, BondedStudy, run_swung};
use fea_core::contact::{BoltResult, History, StepContact};

/// One bolt, by its preload's statement.
#[derive(Clone, Debug, PartialEq)]
pub struct SolvedBolt {
    pub id: String,
    pub of: String,
    pub answer: BoltResult,
}

/// How a joint came to where it is.
#[derive(Clone, Debug, PartialEq)]
pub struct SolvedJoint {
    pub bolts: Vec<SolvedBolt>,
    /// What went on in each step, by the statements' ids; and each contact at its end, in the study's order.
    pub order: Vec<Vec<String>>,
    pub steps: Vec<Vec<StepContact>>,
    pub corners: usize,
    pub sweeps: Vec<usize>,
    /// The rounds the last step swung before it repeated (0: it does not swing).
    pub rounds: usize,
    /// FEA-WALK (SR1901): the contacts that let go altogether at one end of the swing, in the study's order.
    pub let_go: Vec<usize>,
    pub parts: usize,
}

impl SolvedJoint {
    pub(super) fn of(s: &StudyOut, h: History) -> SolvedJoint {
        let names = s.bodies();
        let bolts = s.bolts.iter().zip(h.bolts).map(|((i, _), answer)| SolvedBolt { id: i.id.clone(), of: names[answer.body].clone(), answer }).collect();
        let order = (1..=h.steps.len())
            .map(|k| {
                let bolts = s.bolts.iter().filter(|b| b.1.step == k).map(|b| b.0.id.clone());
                let moved = s.supports.iter().zip(&s.support_steps).filter(|x| x.0.1.moves() && *x.1 == k).map(|x| x.0.0.id.clone());
                let loads = s.loads.iter().zip(&s.load_steps).filter(|x| *x.1 == k).map(|x| x.0.0.id.clone());
                bolts.chain(moved).chain(loads).collect()
            })
            .collect();
        SolvedJoint { bolts, order, steps: h.steps, corners: h.corners, sweeps: h.sweeps, rounds: h.rounds, let_go: h.let_go, parts: h.parts }
    }
}

impl StudyOut {
    /// Some of it is put on in an order.
    pub fn stepped(&self) -> bool {
        !self.bolts.is_empty() || self.load_steps.iter().chain(&self.support_steps).any(|&k| k != 1)
    }

    pub fn last_step(&self) -> usize {
        let steps = self.load_steps.iter().chain(&self.support_steps).copied();
        steps.chain(self.bolts.iter().map(|b| b.1.step)).max().unwrap_or(1)
    }

    /// Refused before a mesh is made: an order in a study with nothing in contact, or with heat. (The rest fea_core refuses.)
    pub(super) fn in_order(&self) -> Result<(), StudyFault> {
        let refuse = |error: FeaError| Err(StudyFault::Fea { id: self.id.clone(), line: self.line, said: error.to_string(), error });
        if !self.stepped() {
            return Ok(());
        }
        if self.contacts.is_empty() {
            return refuse(FeaError::StepsWithoutContact);
        }
        if !self.heats.is_empty() || self.loads.iter().any(|l| matches!(l.1, fea_core::Load::Temperature { .. })) {
            return refuse(FeaError::HeatInSteps);
        }
        let last = self.last_step();
        let moves = self.supports.iter().zip(&self.support_steps).filter(|x| x.0.1.moves()).map(|x| *x.1);
        let on: Vec<usize> = self.load_steps.iter().copied().chain(moves).chain(self.bolts.iter().map(|b| b.1.step)).collect();
        let fit = self.contacts.iter().any(|c| c.1.over != 0.0);
        match (1..=last).find(|k| !on.contains(k) && !(*k == 1 && fit)) {
            Some(step) => refuse(FeaError::StepEmpty { step, last }),
            None => Ok(()),
        }
    }
}

/// The last step swinging as `c` says: the answer with it on, and beside it the swinging part of every stress, which fea_core's `beside` reads:
/// what taking it off changes, or half of what turning it round does.
pub(super) fn swung(x: &BondedStudy, c: fea_core::Cycle, w: &mut dyn FnMut(fea_core::Progress) -> bool) -> Result<(BondedResult, BondedResult), FeaError> {
    let (mut on, mut off) = run_swung(x, c, w)?;
    let share = if c == fea_core::Cycle::Reversed { 0.5 } else { 1.0 };
    for (a, b) in on.bodies.iter().zip(&mut off.bodies) {
        let (a, b) = (&a.result, &mut b.result);
        b.nodal_stress.iter_mut().zip(&a.nodal_stress).for_each(|(b, a)| *b = core::array::from_fn(|k| share * (a[k] - b[k])));
        b.nodal_von_mises = b.nodal_stress.iter().map(fea_core::von_mises).collect();
    }
    on.cost.bytes = on.cost.bytes.max(off.cost.bytes);
    Ok((on, off))
}

/// The seconds of all the sweeps a step may take, a corner: MEASURED 0.4 to 1.1 (25 corners), 0.77 (81).
const SWEEP_SECONDS: f64 = 0.8;
/// SR1901: the sweeps of one part of a swing's stroke, about.
const SWING_SWEEPS: usize = 8;

/// Whether friction reaches an edge where two of the faces a contact is on meet (fea_core works such a study out on its corners).
fn edged(c: &fea_core::contact::Contact, m: &volmesh_core::BondedMesh) -> bool {
    let (x, b) = (&m.bodies[c.bodies[0]], c.bodies[1]);
    let mut seen: alloc::collections::BTreeMap<u32, volmesh_core::Vec3> = Default::default();
    c.mu.is_some()
        && x.mesh.boundary.iter().filter(|t| x.glued.contains(&(t.face, b))).any(|t| {
            let Some(f) = x.mesh.body.faces.iter().find(|f| f.id == t.face) else { return false };
            t.nodes[..3].iter().any(|&n| {
                let (u, v) = f.surface.uv_raw(x.mesh.nodes[n as usize]);
                let Ok(way) = f.surface.normal(u, v).map(|w| if f.reversed { -w } else { w }) else { return false };
                seen.insert(n, way).is_some_and(|o| o.dot(way) < 0.5)
            })
        })
}

/// How many corners the contact faces of `s` have on its mesh `m` and how long a load they cannot hold may take to be refused, said before they
/// are worked out; nothing of a study without steps or friction round an edge.
pub(super) fn corners_words(s: &StudyOut, m: &volmesh_core::BondedMesh) -> String {
    let edge = s.contacts.iter().any(|c| edged(&c.1, m));
    if !s.stepped() && !edge {
        return String::new();
    }
    let on = |c: &fea_core::contact::Contact| -> usize {
        let [a, b] = c.bodies;
        let x = &m.bodies[a];
        let mut at: Vec<u32> = x.mesh.boundary.iter().filter(|t| x.glued.contains(&(t.face, b))).flat_map(|t| t.nodes[..3].iter().copied()).collect();
        at.sort_unstable();
        at.dedup();
        at.len()
    };
    let corners: usize = s.contacts.iter().map(|c| on(&c.1)).sum();
    let steps = if s.stepped() { alloc::format!(", {} steps", s.last_step()) } else { ", worked out by themselves for the edge where two of them meet".into() };
    let long = if s.contacts.iter().any(|c| c.1.mu.is_some()) {
        alloc::format!("; a load past what friction holds is refused after {} sweeps of them at most, about {:.0} s here", fea_core::contact::MOST_SWEEPS, corners as f64 * SWEEP_SECONDS)
    } else {
        String::new()
    };
    use fea_core::contact::{MOST_ROUNDS, MOST_SWEEPS, PARTS};
    let swing = if s.stepped() && s.cycle.is_some() {
        let secs = corners as f64 * SWEEP_SECONDS * (2 * MOST_ROUNDS * (PARTS + 2 * PARTS) * SWING_SWEEPS) as f64 / MOST_SWEEPS as f64;
        alloc::format!("; the last step is put on and taken back until the joint comes back to where it was, most joints in a few rounds, {MOST_ROUNDS} at the most, about {secs:.0} s here, else it is refused")
    } else {
        String::new()
    };
    alloc::format!("; {corners} corners on the contact faces{steps}{long}{swing}")
}
