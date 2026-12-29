//! A STUDY IN STEPS (FEA-BOLT, LEDGER SR1843): bolts tightened by `preload=`, loads put on by `step=`, as a solved study carries them.

use super::*;
use fea_core::bonded::{BondedResult, BondedStudy, run_swung};
use fea_core::contact::{BoltResult, History, StepContact};
use fea_core::root::{DEEP, Made, Notch, notch};
use brep_core::Surface;
use crate::{BoltThread, METRIC};

/// Where a bolt's pitch is from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PitchFrom {
    /// `pitch=` on its line.
    Line,
    /// A `thread` note on its shank.
    Note,
    /// The coarse one of its size.
    Coarse,
}

/// FEA-THREAD (SR1902): a bolt's thread, which is not drawn, as the document says it or as it is taken.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThreadOf {
    /// None: a plain rod.
    pub made: Option<Made>,
    /// `thread=` is written; else a cut one is taken.
    pub said: bool,
    /// The shank's diameter (mm), and its size in the table.
    pub d: f64,
    pub size: Option<&'static str>,
    /// None: nothing says it and the shank is no size of the table.
    pub pitch: Option<(f64, PitchFrom)>,
}

impl ThreadOf {
    pub(crate) fn new(thread: Option<BoltThread>, pitch: Option<f64>, note: Option<f64>, shank: Option<&brep_core::Face>, tol: Tol) -> ThreadOf {
        let d = match shank.map(|f| f.surface) {
            Some(Surface::Cylinder { r, .. }) => 2.0 * r,
            _ => 0.0,
        };
        let row = METRIC.iter().find(|t| (t.nominal_mm - d).abs() <= tol.lin);
        let pitch = pitch.map(|p| (p, PitchFrom::Line)).or(note.map(|p| (p, PitchFrom::Note))).or(row.map(|t| (t.pitch_mm, PitchFrom::Coarse)));
        let made = match thread {
            None => Some(Made::Cut),
            Some(BoltThread::Made(m)) => Some(m),
            Some(BoltThread::None) => None,
        };
        ThreadOf { made, said: thread.is_some(), d, size: row.map(|t| t.name), pitch }
    }

    /// What no figure can be given for; None: one can.
    fn wrong(&self) -> Option<&'static str> {
        let (Some(_), true) = (self.made, self.said) else { return self.pitch.filter(|p| DEEP * p.0 >= 0.5 * self.d && self.d > 0.0).map(|_| "its pitch is too coarse for so thin a shank") };
        match self.pitch {
            None => Some("thread= is written on it and nothing says its pitch: its shank is no size of the table (M1.6 to M30); give pitch= in mm, or thread=none for a plain rod"),
            Some((p, _)) if DEEP * p >= 0.5 * self.d && self.d > 0.0 => Some("its pitch is too coarse for so thin a shank"),
            _ => None,
        }
    }

    /// The thread as a drawing writes it: `M6 x 1`; `9 mm x 1.25`.
    pub fn text(&self) -> String {
        let size = self.size.map_or_else(|| alloc::format!("{} mm", crate::f64_text(self.d)), String::from);
        self.pitch.map_or_else(|| size.clone(), |p| alloc::format!("{size} x {}", crate::f64_text(p.0)))
    }
}

/// One bolt, by its preload's statement.
#[derive(Clone, Debug, PartialEq)]
pub struct SolvedBolt {
    pub id: String,
    pub of: String,
    pub answer: BoltResult,
    /// FEA-THREAD (SR1902): its thread, and what is read of it and of the fillet under its head; None: nothing can be.
    pub thread: ThreadOf,
    pub notches: Option<[Notch; 2]>,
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
    /// FEA-CREEP (SR1910): the contact that may creep by less than the mesh can tell.
    pub creeps: Option<fea_core::contact::Creep>,
}

impl SolvedJoint {
    /// `judged`: each body's material as strong as it is where it is warmest; what a notch counts for goes by the metal as it was made.
    pub(super) fn of(s: &StudyOut, h: History, judged: &[Judged]) -> SolvedJoint {
        let names = s.bodies();
        let bolts = s.bolts.iter().zip(&s.bolt_threads).zip(h.bolts).map(|(((i, _), &thread), answer)| {
            let made = if answer.body == 0 { &s.material } else { &s.others[answer.body - 1].material };
            let m = &judged[answer.body].material;
            let read = |how: Made, p: f64| -> Option<[Notch; 2]> {
                let [on, off] = answer.shank.as_ref()?;
                let kf = how.notch(made.field(material_core::Field::Ultimate).map_or(0.0, |u| u.value()));
                let swing = s.cycle.filter(|_| !off.is_empty()).map(|c| (c, &off[..]));
                Some([notch(m, answer.d - DEEP * p, kf[0], on, swing)?, notch(m, answer.d, kf[1], on, swing)?])
            };
            let notches = thread.made.zip(thread.pitch).and_then(|(made, p)| read(made, p.0));
            SolvedBolt { id: i.id.clone(), of: names[answer.body].clone(), answer, thread, notches }
        })
        .collect();
        let order = (1..=h.steps.len())
            .map(|k| {
                let bolts = s.bolts.iter().filter(|b| b.1.step == k).map(|b| b.0.id.clone());
                let moved = s.supports.iter().zip(&s.support_steps).filter(|x| x.0.1.moves() && *x.1 == k).map(|x| x.0.0.id.clone());
                let loads = s.loads.iter().zip(&s.load_steps).filter(|x| *x.1 == k).map(|x| x.0.0.id.clone());
                let heats = s.heats.iter().filter(|_| s.heat_step == k).map(|x| x.0.id.clone());
                bolts.chain(moved).chain(loads).chain(heats).collect()
            })
            .collect();
        SolvedJoint { bolts, order, steps: h.steps, corners: h.corners, sweeps: h.sweeps, rounds: h.rounds, let_go: h.let_go, parts: h.parts, creeps: h.creeps }
    }
}

impl StudyOut {
    /// Some of it is put on in an order.
    pub fn stepped(&self) -> bool {
        !self.bolts.is_empty() || self.load_steps.iter().chain(&self.support_steps).chain([&self.heat_step]).any(|&k| k != 1)
    }

    pub fn last_step(&self) -> usize {
        let steps = self.load_steps.iter().chain(&self.support_steps).chain([&self.heat_step]).copied();
        steps.chain(self.bolts.iter().map(|b| b.1.step)).max().unwrap_or(1)
    }

    /// Refused before a mesh is made: an order in a study with nothing in contact, or with heat over time, or whose warmth swings. (The rest fea_core refuses.)
    pub(super) fn in_order(&self) -> Result<(), StudyFault> {
        let refuse = |error: FeaError| Err(StudyFault::Fea { id: self.id.clone(), line: self.line, said: error.to_string(), error });
        if !self.stepped() {
            return Ok(());
        }
        if self.contacts.is_empty() {
            return refuse(FeaError::StepsWithoutContact);
        }
        // FEA-THREAD (SR1902)
        for ((i, b), t) in self.bolts.iter().zip(&self.bolt_threads) {
            if let Some(what) = t.wrong() {
                let error = FeaError::Bolt { body: b.body, what };
                let names = self.bodies();
                let said = error.contact_words(&|b| names.get(b).cloned().unwrap_or_default()).unwrap_or_default();
                return Err(StudyFault::Fea { id: i.id.clone(), line: i.line, said, error });
            }
        }
        // FEA-BOLT-HEAT (SR1905)
        if !self.heats.is_empty() && self.until.is_some() {
            return refuse(FeaError::HeatInSteps);
        }
        let last = self.last_step();
        let mut warm = self.loads.iter().zip(&self.load_steps).filter(|l| matches!(l.0.1, fea_core::Load::Temperature { .. })).map(|l| *l.1).chain((!self.heats.is_empty()).then_some(self.heat_step));
        if self.cycle.is_some() && warm.any(|k| k == last) {
            return refuse(FeaError::HeatSwings);
        }
        let moves = self.supports.iter().zip(&self.support_steps).filter(|x| x.0.1.moves()).map(|x| *x.1);
        let on: Vec<usize> = self.load_steps.iter().copied().chain(moves).chain(self.bolts.iter().map(|b| b.1.step)).chain((!self.heats.is_empty()).then_some(self.heat_step)).collect();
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
