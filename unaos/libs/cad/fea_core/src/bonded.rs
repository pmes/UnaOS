// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Vug (CODEX §2, 3D) — shared-core: BONDED BODIES (FEA-MULTIMATERIAL, LEDGER SR1586): one static study over
//! bodies of different materials glued where they touch.
//!
//! * THE MESH. Each body brings its own [`VolMesh`] (its names, its boundary, its own body) and the number of each of its
//!   nodes in the whole; bodies share the nodes of a glued face, so the displacement is one field across it and no tie
//!   constraint exists. `glued` names the body faces that are bonds. T10 only.
//! * THE SOLVE is `crate::study`'s own road on the whole, each element with its body's stiffness, density and expansion:
//!   one load vector, one rigid-motion check, one set of reactions, one balance.
//! * THE STRESS IS PER BODY. Nothing is averaged across a bond (the stress jumps there): each body's Gauss points, nodal
//!   average, recovered field, estimate and factor of safety are formed on its own elements with its own material, so a
//!   node on a bond carries one stress per body. [`BodyResult::result`] is a whole [`StudyResult`], so what reads one
//!   (`peak_trust`, a face's paint) reads a body; its reactions, balance and cost are the WHOLE study's.
//! * THE BOND'S EDGE. Where a bond between unlike materials ends at a free surface or turns a corner, linear elasticity's
//!   stress is singular (Bogy, J. Appl. Mech. 38 (1971) 377-386, recalled): it grows with every refinement. It is one of
//!   the places crate::settled leaves out and names, with each body's own sharp corners; bodies of one material (the same
//!   stiffness and expansion) have no such edge, and a corner their bond fills is none, but one they make between them is.
//! * NOT MODELLED, AND SAID ([`GLUED`]): the strength of the glue. Bodies that slide, open or grip by a press fit are
//!   [`BondedStudy::contacts`] (crate::contact, SR1634): each has its own nodes there.

use alloc::collections::BTreeMap;
use alloc::vec;
use alloc::vec::Vec;

use geom_core::linalg::{Precond, SymCsr};
use geom_core::{Mat3, Tol, Vec3};
use material_core::{Material, Process};
use volmesh_core::{Id, Ref, VolMesh};

use crate::FeaError;
use crate::assemble::Mats;
use crate::coarse::{MeshTooCoarse, coarse};
use crate::contact::{self, Contact, ContactResult, Contacts};
use crate::reaction::Reactions;
use crate::settled::{Bonds, Settled};
use crate::result::{self, Balance, Cost, Peak, StudyResult, Work};
use crate::solve::Solved;
use crate::heat::warming::{Until, Warming};
use crate::heat::{Heat, Joint, Temperatures};
use crate::study::{Active, Load, Progress, Road, Study, Support, active};
use crate::support::{Frames, centre};
use crate::thermal::Warm;
use crate::{Stage, element};

#[path = "steps.rs"]
mod steps; // FEA-BOLT (SR1840)
pub use steps::run_swung;
#[path = "turns.rs"]
mod turns; // FEA-JOINT-HEAT (SR1904)
pub use turns::{MOST_TURNS, POWER, POWER_SOURCE, TURN_REL, Turns, run_warmed};

/// What every bonded result says.
pub const GLUED: &str = "the bodies are glued where they touch: no sliding and no gap; the strength of the glue itself is not judged";

/// One body of a bonded study.
#[derive(Clone, Copy, Debug)]
pub struct BondedBody<'a> {
    pub mesh: &'a VolMesh,
    /// Each node of `mesh` in the whole's numbering.
    pub nodes: &'a [u32],
    /// The body's glued faces, each with the index of the body it is glued to.
    pub glued: &'a [(Id, usize)],
    pub material: &'a Material,
    pub build: Option<Mat3>,
    pub process: Process,
}

/// A static study of bodies glued where they touch. Supports and loads each name the body they are on (the index is not
/// read for a gravity or a temperature: both act on every body). The parameters are [`Study`]'s.
#[derive(Clone, Debug)]
pub struct BondedStudy<'a> {
    pub bodies: Vec<BondedBody<'a>>,
    pub supports: Vec<(usize, Support)>,
    pub loads: Vec<(usize, Load)>,
    /// FEA-CONTACT (SR1634): the pairs of touching bodies that are NOT glued (crate::contact); empty: all are.
    pub contacts: Vec<Contact>,
    /// FEA-JOINT-HEAT (SR1904): of each of `contacts`, the pressure (MPa) its conductance is for, where it follows what presses the faces
    /// ([`run_warmed`]); None, or an empty list: it is the same all over.
    pub follows: Vec<Option<f64>>,
    /// FEA-BOLT (SR1840): bodies tightened to a force, and the step (from 1) each load, and each support that moves, is put on in, in their
    /// order; an empty list: all in step 1. With no bolt and all in step 1 nothing here is read.
    pub bolts: Vec<contact::Bolt>,
    pub load_steps: Vec<usize>,
    pub support_steps: Vec<usize>,
    /// Take the road of a study in steps though it has one: the answer is the same (crate::contact's joint).
    pub reduced: bool,
    /// The contact corners such a study may have before `JointTooLarge` ([`contact::MOST_CORNERS`]).
    pub most_corners: usize,
    /// The sweeps of one step before `JointNotSettled` ([`contact::MOST_SWEEPS`]).
    pub most_sweeps: usize,
    /// Start the passes from every contact open instead of closed: the settled answer is the same.
    pub start_open: bool,
    /// FEA-COULOMB (SR1795): start a contact with friction from every corner stuck instead of sliding: the settled answer is the same.
    pub start_stuck: bool,
    /// The passes before `ContactNotSettled` ([`contact::MOST_PASSES`]).
    pub most_passes: usize,
    /// Whether the passes after the first use its factor (CONTACT-PASS-COST, SR1635): the answer is the same, bit for bit.
    pub reuse: contact::Reuse,
    /// The iterative roads' cap where the caller sets one (None: [`Study`]'s own).
    pub most_iterations: Option<usize>,
    pub road: Road,
    pub precond: Precond,
    pub budget: usize,
    pub tol: Tol,
    /// FEA-CONDUCTION (SR1736): how warm each place is ([`temperatures`]).
    pub heat: Option<&'a Temperatures>,
    /// FEA-BOLT-HEAT (SR1905): the step that warmth goes on in, said also while the temperatures are not worked out yet; None: step 1.
    pub heat_step: Option<usize>,
}

impl<'a> BondedStudy<'a> {
    pub fn new(bodies: Vec<BondedBody<'a>>, tol: Tol) -> BondedStudy<'a> {
        BondedStudy { bodies, supports: Vec::new(), loads: Vec::new(), contacts: Vec::new(), follows: Vec::new(), bolts: Vec::new(), load_steps: Vec::new(), support_steps: Vec::new(), reduced: false, most_corners: contact::MOST_CORNERS, most_sweeps: contact::MOST_SWEEPS, start_open: false, start_stuck: false, most_passes: contact::MOST_PASSES, reuse: contact::Reuse::Cheaper, most_iterations: None, road: Road::Auto, precond: Precond::Sa, budget: usize::MAX, tol, heat: None, heat_step: None }
    }

    /// Body `i` as a study of its own (its mesh, material, supports and loads; the gravity and the temperature are every
    /// body's): what `peak_trust` and `richardson` read beside [`BodyResult::result`]. Never solved alone.
    pub fn body(&self, i: usize) -> Study<'a> {
        let b = &self.bodies[i];
        let mut s = Study::new(b.mesh, b.material, self.tol);
        s.build = b.build;
        s.process = b.process;
        s.supports = self.supports.iter().filter(|x| x.0 == i).map(|x| x.1.clone()).collect();
        s.loads = self.loads.iter().filter(|x| x.0 == i || x.1.face().is_none()).map(|x| x.1.clone()).collect();
        s.budget = self.budget;
        s.heat = self.heat.map(|h| h.body(i));
        s
    }
}

/// The bodies as the whole study's road reads them.
#[derive(Debug)]
pub(crate) struct Parts<'a> {
    pub bodies: &'a [BondedBody<'a>],
    /// Each element's body.
    pub of: Vec<u32>,
    /// What the whole holds beside the bodies' own meshes: its mesh and the element lists (two, one in the stiffnesses).
    pub bytes: usize,
    on_support: Vec<usize>,
    on_load: Vec<usize>,
}

/// Body `b`'s face `id` as the whole's boundary carries it (the bodies' Ids repeat: each mints from 1).
fn whole_id(b: usize, id: Id) -> Id {
    Id(((b as u64 + 1) << 40) | id.0)
}

/// The body of a face [`whole_id`] made.
pub(crate) fn body_of_face(id: Id) -> usize {
    (id.0 >> 40) as usize - 1
}

impl Parts<'_> {
    /// Whether node `i` of the whole is a node of the body item `index` is on.
    pub fn owns(&self, item: &'static str, index: usize, i: usize) -> bool {
        let on = if item == "load" { &self.on_load } else { &self.on_support };
        on.get(index).is_some_and(|&b| self.bodies[b].nodes.contains(&(i as u32)))
    }

    pub fn face_id(&self, r: &Ref, item: &'static str, index: usize) -> Result<Id, FeaError> {
        let on = if item == "load" { &self.on_load } else { &self.on_support };
        self.face_on(on[index], r, item, index)
    }

    /// The face `r` names on body `b`.
    pub fn face_on(&self, b: usize, r: &Ref, item: &'static str, index: usize) -> Result<Id, FeaError> {
        let id = crate::support::face_id(self.bodies[b].mesh, r, item, index)?;
        if let Some(&(_, to)) = self.bodies[b].glued.iter().find(|g| g.0 == id) {
            return Err(FeaError::GluedFace { face: r.clone(), item, index, to });
        }
        Ok(whole_id(b, id))
    }
}

/// One body's answer.
#[derive(Clone, Debug, PartialEq)]
pub struct BodyResult {
    /// The body's own field, peak, safety and estimate (on its own mesh's numbering); `reactions`, `balance` and `cost`
    /// are the whole study's.
    pub result: StudyResult,
    /// Its figures away from the places where the stress does not settle (crate::settled): then `result`'s peak, safety and
    /// recovered peak ARE these. None: no such place, and `result` is read whole.
    pub settled: Option<Settled>,
}

impl BodyResult {
    /// The factor of safety against THIS body's strength (None: no verdict can be given, no strength figure, no stress);
    /// said only through [`Settled::away_words`] where places are named.
    pub fn factor(&self) -> Option<f64> {
        if self.settled.as_ref().is_some_and(|x| x.silent().is_some()) {
            return None;
        }
        self.result.safety.as_ref().ok()?.factor
    }
}

/// A bonded study's answer.
#[derive(Clone, Debug, PartialEq)]
pub struct BondedResult {
    /// One per body, in the study's order.
    pub bodies: Vec<BodyResult>,
    /// The displacement per node of the whole, and the largest.
    pub displacement: Vec<Vec3>,
    pub peak_displacement: Peak,
    pub reactions: Reactions,
    pub balance: Balance,
    /// Of all the bodies ([`StudyResult::energy`], each its own).
    pub energy: f64,
    pub work: Work,
    pub cost: Cost,
    /// The energy-norm error estimate over all the bodies: sqrt(Σ η²) / sqrt(|u|² + Σ η²); None where every body grows freely (SR1907).
    pub relative: Option<f64>,
    /// A figure of any body's material is recalled.
    pub recalled: bool,
    pub volume: f64,
    /// What each contact carries, in the study's order.
    pub contacts: Vec<ContactResult>,
    /// FEA-BOLT (SR1840): how a study with bolts or steps came to this answer.
    pub history: Option<alloc::boxed::Box<contact::History>>,
}

impl BondedResult {
    /// THE figure a person asks first: the lowest factor of safety of any body, and WHICH body.
    pub fn lowest(&self) -> Option<(usize, f64)> {
        self.bodies.iter().enumerate().filter_map(|(i, b)| b.factor().map(|f| (i, f))).min_by(|a, b| a.1.total_cmp(&b.1))
    }
}

/// The bodies as one mesh: nodes in the whole's numbering, the elements body by body, the boundary the faces that are not
/// glued. Refuses a body whose node list does not fit its mesh, a number no body fills, and a shared node whose places
/// differ (`BondNodes`).
fn whole(s: &BondedStudy) -> Result<(VolMesh, Vec<u32>), FeaError> {
    let bad = |body: usize, what: &'static str| FeaError::BondNodes { body, what };
    if s.bodies.is_empty() {
        return Err(bad(0, "there is no body"));
    }
    let n = s.bodies.iter().flat_map(|b| b.nodes.iter()).max().map_or(0, |&m| m as usize + 1);
    let mut nodes = vec![Vec3::splat(f64::NAN); n];
    let (mut tets, mut boundary, mut of, mut moved) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (bi, b) in s.bodies.iter().enumerate() {
        if b.nodes.len() != b.mesh.nodes.len() {
            return Err(bad(bi, "its node list is not as long as its mesh"));
        }
        for (&g, &x) in b.nodes.iter().zip(&b.mesh.nodes) {
            let at = &mut nodes[g as usize];
            if at.is_finite() && !(at.dist(x) <= s.tol.lin) {
                return Err(bad(bi, "a shared node is at two places"));
            }
            if !at.is_finite() {
                *at = x;
            }
        }
        let first = tets.len() as u32;
        let g = |i: u32| b.nodes.get(i as usize).copied().ok_or(bad(bi, "an element names a node past its mesh"));
        for t in &b.mesh.tets {
            let mut w = [0u32; 10];
            for (x, &i) in w.iter_mut().zip(t) {
                *x = g(i)?;
            }
            tets.push(w);
            of.push(bi as u32);
        }
        for t in &b.mesh.boundary {
            if b.glued.iter().any(|x| x.0 == t.face) {
                continue;
            }
            let mut w = *t;
            for x in &mut w.nodes {
                *x = g(*x)?;
            }
            w.element += first;
            w.face = whole_id(bi, t.face);
            boundary.push(w);
        }
        for m in &b.mesh.moved {
            moved.push(volmesh_core::OffSurface { node: g(m.node)?, ..*m });
        }
    }
    if nodes.iter().any(|x| !x.is_finite()) {
        return Err(bad(0, "a node of the whole belongs to no body"));
    }
    Ok((VolMesh { nodes, corners: 0, tets, boundary, body: s.bodies[0].mesh.body.clone(), moved }, of))
}

/// Run the study: [`run_watched`] with no watch.
pub fn run(s: &BondedStudy) -> Result<BondedResult, FeaError> {
    run_watched(s, &mut |_| true)
}

/// Run the study under `watch` ([`crate::run_watched`]'s rules, stages and refusals).
pub fn run_watched(s: &BondedStudy, watch: &mut dyn FnMut(Progress) -> bool) -> Result<BondedResult, FeaError> {
    gripped_apart(s)?;
    if s.stepped() {
        return steps::run(s, watch);
    }
    if s.contacts.is_empty() {
        return run_on(s, None, watch);
    }
    // FEA-CONTACT (SR1634): each body its own nodes on a contact face, then the pairs, then the same road.
    let nodes = contact::split(s)?;
    let mut t = s.clone();
    t.bodies.iter_mut().zip(&nodes).for_each(|(b, n)| b.nodes = n);
    let mut c = Contacts::new(&t)?;
    if c.edged() {
        return steps::run(s, watch);
    }
    {
        let (mesh, of) = whole(&t)?;
        let parts = parts_of(&t, &mesh, of);
        let w = as_one(&t, &mesh, &parts);
        let a = active(&w)?;
        c.place(&a, &crate::support::frames(&w, &a)?, &parts.of, t.tol)?;
    }
    run_on(&t, Some(&c), watch)
}

/// FEA-GRIPS-UNLIKE (SR1909): two bodies that grip each other whatever it takes and grow by different amounts jam along the face, and read as
/// pressed when they have come loose. MEASURED: an aluminium bolt in steel, 1 % past the warmth that lets it go, pulled with 265 N, by hand 0; a
/// steel pin in aluminium, the same past its own, was pressed with 7.2 MPa. Warmed from place to place they always differ: heat that crosses a
/// contact drops there.
fn gripped_apart(s: &BondedStudy) -> Result<(), FeaError> {
    for c in s.contacts.iter().filter(|c| !c.slides && c.mu.is_none() && c.bodies.iter().all(|&b| b < s.bodies.len())) {
        let [a, b] = [Warm::of(&s.body(c.bodies[0]))?, Warm::of(&s.body(c.bodies[1]))?];
        if a.unlike(&b) || s.heat.is_some() && (a.grows() || b.grows()) {
            return Err(FeaError::GripsUnlike { bodies: c.bodies });
        }
    }
    Ok(())
}

/// FEA-CONDUCTION (SR1736): the temperatures of bodies glued where they touch, each heat on its body, each body its own
/// conductivity. Glued bodies share their nodes, so heat crosses a bond whole; bodies that only touch each have their own there
/// ([`contact::split`], the numbering [`run_watched`] makes again), and heat crosses by the contact's conductance (HEAT-JOINT, SR1798),
/// over the whole face whether pressed or open.
pub fn temperatures(s: &BondedStudy, heats: &[(usize, Heat)], watch: &mut dyn FnMut(Progress) -> bool) -> Result<Temperatures, FeaError> {
    temperatures_at(s, heats, None, watch)
}

/// [`temperatures`] with the contacts pressed as `on` says, for those whose conductance follows it.
fn temperatures_at(s: &BondedStudy, heats: &[(usize, Heat)], on: Option<&[ContactResult]>, watch: &mut dyn FnMut(Progress) -> bool) -> Result<Temperatures, FeaError> {
    hot(s, heats, on, &mut |w, joints, places, glued| {
        let mut t = crate::heat::solve(w, heats.to_vec(), joints, watch)?;
        t.bodies = places.iter().map(|b| b.iter().map(|&g| t.at[g as usize]).collect()).collect();
        t.glued = glued;
        Ok(t)
    })
}

/// FEA-WARMING (SR1800): [`temperatures`] over time, from one temperature all over.
pub fn warming(s: &BondedStudy, heats: &[(usize, Heat)], until: Until, watch: &mut dyn FnMut(Progress) -> bool) -> Result<Warming, FeaError> {
    hot(s, heats, None, &mut |w, joints, places, glued| {
        let mut t = crate::heat::warming::warm(w, heats.to_vec(), joints, until, watch)?;
        t.on_bodies(places, glued);
        Ok(t)
    })
}

/// The bodies as the one study their heat reads, their joints, each one's nodes in it, and whether two are glued.
type Hot<'f, R> = &'f mut dyn FnMut(&Study, &[Joint], Vec<Vec<u32>>, bool) -> Result<R, FeaError>;

fn hot<R>(s: &BondedStudy, heats: &[(usize, Heat)], on: Option<&[ContactResult]>, f: Hot<R>) -> Result<R, FeaError> {
    if heats.iter().any(|h| h.0 >= s.bodies.len()) {
        return Err(FeaError::BondNodes { body: s.bodies.len(), what: "a heat is on a body past the list" });
    }
    let nodes = if s.contacts.is_empty() { Vec::new() } else { contact::split(s)? };
    let mut own = s.clone();
    own.bodies.iter_mut().zip(&nodes).for_each(|(b, n)| b.nodes = n);
    let s = &own;
    let joints = joints(s, on)?;
    let (mesh, of) = whole(s)?;
    let parts = parts_of(s, &mesh, of);
    let glued = s.bodies.iter().enumerate().any(|(i, b)| b.glued.iter().any(|g| !s.contacts.iter().any(|c| c.bodies == [i, g.1] || c.bodies == [g.1, i])));
    f(&as_one(s, &mesh, &parts), &joints, s.bodies.iter().map(|b| b.nodes.to_vec()).collect(), glued)
}

/// HEAT-JOINT (SR1798): the shared faces of each contact of `s`, its bodies' node lists parted.
fn joints(s: &BondedStudy, on: Option<&[ContactResult]>) -> Result<Vec<Joint>, FeaError> {
    s.contacts
        .iter()
        .enumerate()
        .map(|(ci, c)| {
            let [i, j] = c.bodies;
            if i == j || i >= s.bodies.len() || j >= s.bodies.len() {
                return Err(FeaError::Contact { bodies: c.bodies, what: "a contact is between two different bodies of the study" });
            }
            if c.conductance.is_some_and(|h| !(h > 0.0 && h.is_finite())) {
                return Err(FeaError::NonFinite { what: "conductance", index: ci });
            }
            let follows = s.follows.get(ci).copied().flatten().filter(|_| c.conductance.is_some());
            if follows.is_some_and(|p| !(p > 0.0 && p.is_finite())) {
                return Err(FeaError::NonFinite { what: "pressure of a conductance", index: ci });
            }
            if follows.is_some() && on.is_none() {
                return Err(FeaError::HeatNotPressed { bodies: c.bodies });
            }
            let (a, b) = (&s.bodies[i], &s.bodies[j]);
            let place = |x: &Vec3| [x.x, x.y, x.z].map(|v| (v + 0.0).to_bits());
            let there: BTreeMap<[u64; 3], u32> = b.mesh.nodes.iter().zip(b.nodes).map(|(x, &g)| (place(x), g)).collect();
            let mut tris = Vec::new();
            for t in a.mesh.boundary.iter().filter(|t| a.glued.iter().any(|g| *g == (t.face, j))) {
                let mut pair = [[0usize; 6]; 2];
                for (k, &n) in t.nodes.iter().enumerate() {
                    let other = there.get(&place(&a.mesh.nodes[n as usize])).ok_or(FeaError::Contact { bodies: c.bodies, what: "a node of the shared face is missing on the second body" })?;
                    pair[0][k] = a.nodes[n as usize] as usize;
                    pair[1][k] = *other as usize;
                }
                tris.push(pair);
            }
            if tris.is_empty() {
                return Err(FeaError::Contact { bodies: c.bodies, what: "the two bodies share no face" });
            }
            let press = follows.zip(on).map(|(p0, on)| (p0, turns::pressed(&on[ci], a.nodes, a.mesh, &tris)));
            Ok(Joint { bodies: c.bodies, h: c.conductance, press, tris })
        })
        .collect()
}

/// FEA-BONDED-KINDS (LEDGER SR1704): the bodies as the one study a frequency or a buckling reads, given to `f`. Glued bodies only
/// (`ContactInKind`): where two bodies touch without being glued, what is pressed changes with the load, so there is no one
/// stiffness.
fn as_kind<R>(s: &BondedStudy, kind: &'static str, f: &mut dyn FnMut(&Study) -> Result<R, FeaError>) -> Result<R, FeaError> {
    if !s.contacts.is_empty() {
        return Err(FeaError::ContactInKind { kind });
    }
    let (mesh, of) = whole(s)?;
    let parts = parts_of(s, &mesh, of);
    placed(s, &parts)?;
    f(&as_one(s, &mesh, &parts))
}

/// NATURAL FREQUENCIES of bodies glued where they touch, under [`crate::run_modal_watched`]'s rules: each element its own
/// body's stiffness and density. The shapes are on the whole's numbering.
pub fn run_modal_watched(s: &BondedStudy, modes: usize, watch: &mut dyn FnMut(Progress) -> bool) -> Result<crate::Modal, FeaError> {
    as_kind(s, "a frequency study", &mut |w| crate::run_modal_watched(w, modes, watch))
}

/// LINEAR BUCKLING of bodies glued where they touch, under [`crate::run_buckling_watched`]'s rules, on [`run_watched`]'s own answer:
/// each element its body's stiffness and stress. The yield figure is [`BondedResult::lowest`]'s, its body named.
pub fn run_buckling_watched(s: &BondedStudy, modes: usize, watch: &mut dyn FnMut(Progress) -> bool) -> Result<crate::Buckling, FeaError> {
    use crate::kinds;
    const KIND: &str = "a buckling study";
    if !s.contacts.is_empty() {
        return Err(FeaError::ContactInKind { kind: KIND });
    }
    kinds::asked(modes, s.loads.iter().any(|l| matches!(l.1, Load::Temperature { .. })) || s.heat.is_some())?;
    let r = run_watched(s, watch)?;
    let held = r.bodies.iter().map(|b| kinds::result_bytes(&b.result) + b.settled.as_ref().map_or(0, |x| x.skip.capacity())).sum::<usize>();
    let held = held.saturating_add(r.displacement.capacity().saturating_mul(core::mem::size_of::<Vec3>()));
    let mut b = as_kind(s, KIND, &mut |w| {
        let d = w.mats()?;
        // A sharp inside corner of one body that its bond fills is none; one that two bodies make between them is. The rest of a bond's
        // edge has no zone, between unlike materials either (owed): it runs the whole length of a layered column and says nothing of
        // where the bending is.
        let bonds = bonds_of(s, &d, &vec![Warm::MADE; s.bodies.len()]);
        let inside = || {
            let mut near = Vec::new();
            for (b, k) in s.bodies.iter().zip(&bonds) {
                let g = |i: &u32| b.nodes[*i as usize] as usize;
                for e in crate::settled::body_edges(b.mesh) {
                    if e.degrees > 180.0 + crate::peak::INSIDE_CORNER_DEG && !e.faces.iter().all(|f| k.glued.contains(f)) {
                        near.extend(e.nodes.iter().map(g));
                    }
                }
                near.extend(k.corners.iter().flat_map(|c| c.0.iter().map(g)));
            }
            near
        };
        kinds::pencil(w, modes, &kinds::Loaded { displacement: &r.displacement, held, most: r.cost.bytes, inside: &inside }, watch)
    })?;
    let low = r.lowest();
    (b.yield_factor, b.yield_body) = (low.map(|x| x.1), low.map(|x| x.0));
    b.yield_away = r.bodies.iter().any(|x| x.settled.is_some() || x.factor().is_none());
    Ok(b)
}

/// Every support and load is on a body of the study.
fn placed(s: &BondedStudy, parts: &Parts) -> Result<(), FeaError> {
    for (item, list) in [("support", &parts.on_support), ("load", &parts.on_load)] {
        if list.iter().any(|&b| b >= s.bodies.len()) {
            return Err(FeaError::BondNodes { body: s.bodies.len(), what: if item == "load" { "a load is on a body past the list" } else { "a support is on a body past the list" } });
        }
    }
    Ok(())
}

fn parts_of<'a>(s: &'a BondedStudy<'a>, mesh: &VolMesh, of: Vec<u32>) -> Parts<'a> {
    let bytes = mesh.heap_bytes().saturating_add(of.capacity().saturating_mul(2 * core::mem::size_of::<u32>()));
    Parts { bodies: &s.bodies, of, bytes, on_support: s.supports.iter().map(|x| x.0).collect(), on_load: s.loads.iter().map(|x| x.0).collect() }
}

/// The whole as the one study its road solves.
fn as_one<'a>(s: &BondedStudy<'a>, mesh: &'a VolMesh, parts: &'a Parts<'a>) -> Study<'a> {
    let mut w = Study::new(mesh, s.bodies[0].material, s.tol);
    w.supports = s.supports.iter().map(|x| x.1.clone()).collect();
    w.loads = s.loads.iter().map(|x| x.1.clone()).collect();
    w.road = s.road;
    w.precond = s.precond;
    if let Some(k) = s.most_iterations {
        (w.pcg_max_iter, w.sa_max_iter) = (k, k);
    }
    w.budget = s.budget;
    w.parts = Some(parts);
    w.heat = s.heat.map(|h| h.whole());
    w
}

fn run_on(s: &BondedStudy, contacts: Option<&Contacts>, watch: &mut dyn FnMut(Progress) -> bool) -> Result<BondedResult, FeaError> {
    let (mesh, of) = whole(s)?;
    let mut parts = parts_of(s, &mesh, of);
    parts.bytes = parts.bytes.saturating_add(contacts.map_or(0, |c| c.bytes));
    placed(s, &parts)?;
    let mut w = as_one(s, &mesh, &parts);
    w.contacts = contacts;
    crate::study::run_with(
        &w,
        watch,
        &|w: &Study, a: &Active, fr: &Frames, d: &Mats, f: &[f64], sv: Solved, rec: bool, base: usize, watch: &mut dyn FnMut(Progress) -> bool| {
            results(s, w, a, fr, d, f, &sv, None, rec, base, watch)
        },
        |r| &mut r.cost,
    )
    .map(|mut r| {
        // Each body carries the whole's cost, its fallbacks included (said after `results`).
        let cost = r.cost;
        r.bodies.iter_mut().for_each(|b| b.result.cost = cost);
        r
    })
}

#[allow(clippy::too_many_arguments)]
fn results(
    s: &BondedStudy,
    w: &Study,
    a: &Active,
    fr: &Frames,
    d: &Mats,
    f: &[f64],
    sv: &Solved,
    history: Option<&contact::History>,
    recalled_in: bool,
    base: usize,
    watch: &mut dyn FnMut(Progress) -> bool,
) -> Result<BondedResult, FeaError> {
    let stop = FeaError::Stopped { stage: Stage::Recovering };
    if !watch(Progress { stage: Stage::Recovering, fraction: Some(0.0), work: None }) {
        return Err(stop);
    }
    // Each body's own view, and the bytes of all of them counted before any is formed.
    let held = base
        .saturating_add(SymCsr::csr_bytes(sv.u.len(), sv.k.nnz()))
        .saturating_add(sv.u.capacity().saturating_mul(core::mem::size_of::<f64>()));
    let studies: Vec<Study> = (0..s.bodies.len()).map(|i| s.body(i)).collect();
    let mut need = held.saturating_add(3 * sv.u.len() * core::mem::size_of::<f64>());
    let mut views = Vec::with_capacity(studies.len());
    for st in &studies {
        let v = active(st)?;
        let c = coarse(st)?;
        let gauss: usize = (0..v.elements()).map(|e| element::stiffness_rule(v.order, &v.coords(e), s.tol).points.len()).sum();
        need = result::result_bytes(st, &v, need.saturating_add(v.bytes()), gauss, c.capacity().saturating_mul(core::mem::size_of::<MeshTooCoarse>()));
        views.push((v, c, gauss));
    }
    if need > s.budget {
        return Err(FeaError::TooLarge { elements: a.elements(), dofs: a.dofs(), bytes: need, budget: s.budget });
    }
    let m = result::mechanics(w, a, fr, f, sv)?;
    let (displacement, peak_displacement) = result::displacement_of(a, &sv.u);
    let (_, diagonal) = centre(a);
    let cost = result::cost_of(sv, a.nodes.len(), need, m.floor);
    // Each on its body's own elements.
    let mut th = studies.iter().map(Warm::of).collect::<Result<Vec<_>, _>>()?;
    steps::pulled(history, &mut th);
    let bonds = bonds_of(s, d, &th);
    let contacts = match (w.contacts, &sv.contact) {
        (Some(c), Some(z)) => {
            let own: Vec<BTreeMap<u32, u32>> = s.bodies.iter().map(|b| b.nodes.iter().enumerate().map(|(k, &g)| (g, k as u32)).collect()).collect();
            contact::results(c, z, a, &sv.u, s.tol, &|b, g| own[b].get(&(g as u32)).copied().unwrap_or(u32::MAX))?
        }
        _ => Vec::new(),
    };
    let mut bodies = Vec::with_capacity(studies.len());
    let (mut eta2, mut held, mut volume, mut recalled) = (0.0f64, 0.0f64, 0.0f64, recalled_in);
    let count = studies.len() as f64;
    for (i, (st, (v, coarse, gauss))) in studies.iter().zip(views).enumerate() {
        if !watch(Progress { stage: Stage::Recovering, fraction: Some(i as f64 / count), work: None }) {
            return Err(stop);
        }
        let g = |n: usize| s.bodies[i].nodes[n] as usize;
        let di = &d.body(i).value;
        let u: Vec<f64> = (0..v.nodes.len()).flat_map(|n| [sv.u[3 * g(n)], sv.u[3 * g(n) + 1], sv.u[3 * g(n) + 2]]).collect();
        let r = result::field(&v, &u, di, &th[i], gauss, s.tol)?;
        let suspect = result::suspect_of(&v, &|n| fr.singular_suspect(g(n)));
        // ½ u_eᵀ K_e u_e: the body's own share of the strain energy.
        let mut energy = 0.0f64;
        for e in 0..v.elements() {
            let ke = element::stiffness(v.order, &v.coords(e), di, e, s.tol)?;
            let ue: Vec<f64> = v.cell(e).iter().flat_map(|&n| [u[3 * n], u[3 * n + 1], u[3 * n + 2]]).collect();
            energy += 0.5 * (0..ke.n).map(|p| ue[p] * (0..ke.n).map(|q| ke.k[p * ke.n + q] * ue[q]).sum::<f64>()).sum::<f64>();
        }
        let worst = result::worst_of(&v, &r.nodal_stress, &r.nodal_von_mises, &suspect, None);
        let rec = d.body(i).recalled || recalled_in;
        let safety = result::safety_of(st, &v, &r.nodal_stress, &r.nodal_von_mises, &suspect, &worst, None, rec);
        if let Ok(x) = &safety {
            recalled |= x.strength.recalled;
        }
        let (disp, pd) = result::displacement_of(&v, &u);
        let outside_linear = result::outside(st, &worst, &pd, diagonal);
        let (estimate, energy) = result::estimated(st, &v, &r.gauss, &disp, di, &th[i], energy, &worst, &suspect, None, rec)?;
        eta2 += estimate.eta * estimate.eta;
        held += energy;
        volume += r.volume;
        let elements = v.elements() as f64;
        let body_recalled = rec || safety.as_ref().is_ok_and(|x| x.strength.recalled);
        let mut result = StudyResult {
            order: v.order,
            displacement: disp,
            gauss: r.gauss,
            nodal_stress: r.nodal_stress,
            nodal_von_mises: r.nodal_von_mises,
            worst,
            peak_gauss: r.peak_gauss,
            safety,
            outside_linear,
            reactions: m.reactions.clone(),
            balance: m.balance,
            energy,
            work: m.work,
            cost,
            recalled: body_recalled,
            peak_displacement: pd,
            volume: r.volume,
            size: libm::cbrt(r.volume / elements),
            estimate,
            unbounded: !coarse.is_empty(),
            coarse,
        };
        let settled = crate::settled::settle_in(st, &result, &bonds[i], &th[i], &|n| fr.singular_suspect(g(n)))?;
        if let Some(x) = &settled {
            x.apply(&mut result);
        }
        bodies.push(BodyResult { result, settled });
    }
    let reactions = crate::reaction::said(w, &m.reactions, &m.balance)?;
    // FEA-WARM-SHARE (SR1907): the whole's own sum counts what grows freely; the bodies' do not.
    let energy = if th.iter().any(Warm::grows) { held } else { m.energy };
    let any = bodies.iter().any(|b| b.result.estimate.relative.is_some());
    let relative = any.then(|| libm::sqrt(eta2 / (2.0 * energy + eta2)));
    Ok(BondedResult { bodies, displacement, peak_displacement, reactions, balance: m.balance, energy, work: m.work, cost, relative, recalled, volume, contacts, history: history.map(|h| alloc::boxed::Box::new(h.clone())) })
}

/// What each body's bonds are to crate::settled: its glued faces, those glued to an unlike material (another stiffness or
/// free thermal strain), and the sharp inside corners two bodies of one material make where their bond meets the surface
/// (their interior angles there added up).
fn bonds_of(s: &BondedStudy, d: &Mats, th: &[Warm]) -> Vec<Bonds> {
    // The rim of a contact is a place of its own whatever the materials (SR1634).
    let touch = |i: usize, j: usize| s.contacts.iter().any(|c| c.bodies == [i, j] || c.bodies == [j, i]);
    let unlike = |i: usize, j: usize| d.body(i).value != d.body(j).value || th[i].unlike(&th[j]) || touch(i, j);
    let mut out: Vec<Bonds> = s
        .bodies
        .iter()
        .enumerate()
        .map(|(i, b)| Bonds {
            glued: b.glued.iter().map(|g| g.0).collect(),
            unlike: b.glued.iter().filter(|g| unlike(i, g.1)).map(|g| g.0).collect(),
            touch: b.glued.iter().filter(|g| touch(i, g.1)).map(|g| g.0).collect(),
            corners: Vec::new(),
        })
        .collect();
    // Each edge where a glued face meets a free one, by its nodes in the whole: (body, its nodes there, its angle, the free face).
    type On = Vec<(usize, [u32; 2], f64, Id)>;
    let mut at: BTreeMap<(u32, u32), On> = BTreeMap::new();
    for (i, b) in s.bodies.iter().enumerate() {
        for e in crate::settled::body_edges(b.mesh) {
            let [f, g] = e.faces;
            let (gf, gg) = (out[i].glued.contains(&f), out[i].glued.contains(&g));
            if gf != gg {
                let (p, q) = (b.nodes[e.nodes[0] as usize], b.nodes[e.nodes[1] as usize]);
                at.entry((p.min(q), p.max(q))).or_default().push((i, e.nodes, e.degrees, if gf { g } else { f }));
            }
        }
    }
    for on in at.values().filter(|on| on.len() > 1) {
        let degrees: f64 = on.iter().map(|x| x.2).sum();
        if degrees > 180.0 + crate::peak::INSIDE_CORNER_DEG && on.iter().all(|x| !unlike(on[0].0, x.0)) {
            for (i, nodes, _, free) in on {
                out[*i].corners.push((*nodes, degrees, vec![*free]));
            }
        }
    }
    out
}
