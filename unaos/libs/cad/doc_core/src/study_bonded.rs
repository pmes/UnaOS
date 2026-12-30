//! A STUDY OVER SEVERAL BODIES (FEA-MULTIMATERIAL, LEDGER SR1588): glued where they touch (volmesh_core `bonded`), solved
//! as one (fea_core `bonded`), each body answered against its own material.
//!
//! The road is `solve_study`'s: the same caps, stages, forecast sentence and refusals by statement. What a face draws is
//! one [`Solved`] whose mesh and result are the bodies SIDE BY SIDE, each on its own nodes (a glued face is left out: it
//! cannot be seen), so a colour or a reading is one body's own stress and nothing is averaged across a bond; its boundary
//! triangles' Ids say their body (volmesh_core `body_of_id`). `peak` and `result.safety` there are the body's with the
//! lowest factor of safety; [`Solved::bodies`] holds every body's own.
//!
//! THE CHECK of the peaks on a coarser mesh is one solve of the whole, read body by body.

use super::*;
use fea_core::bonded::{BodyResult, BondedBody, BondedResult, BondedStudy};
use fea_core::contact::{ContactResult, Lame, lame};
use volmesh_core::bonded::{arena_id, body_of_id};
use volmesh_core::{BondRefusal, BondedMesh, GeneralMesh, bonded_forecast, mesh_bonded_watched};

/// One body of a solved study over several.
#[derive(Clone, Debug)]
pub struct SolvedBody {
    /// The body's id and its material's library id.
    pub of: String,
    pub lib: String,
    /// Its own mesh and answer (`answer.result` on `mesh`'s numbering).
    pub mesh: VolMesh,
    pub answer: BodyResult,
    /// How far its own peak can be trusted.
    pub peak: PeakTrust,
}

/// FEA-CONTACT (SR1636): one contact of a solved study.
#[derive(Clone, Debug)]
pub struct SolvedContact {
    /// Its statement's id, and its two bodies as the statement names them.
    pub id: String,
    pub of: [String; 2],
    pub answer: ContactResult,
    /// The mean and the highest pressure on the coarser mesh, when one was checked.
    pub coarse: Option<[f64; 2]>,
    /// A plain sleeve on a plain shaft: what Lame's equations say of its interference alone, ends free, no friction.
    pub lame: Option<Lame>,
    /// FEA-GRIP (SR1735): the friction coefficient the worst place of a gripping face needs not to slip, and where, away from the places
    /// whose stress does not settle; None where none is left (the whole face's is `answer.need`).
    pub worst: Option<(f64, brep_core::geom_core::Vec3)>,
}

/// [`check_bodies`]'s answer: every body's trust in the study's order, and each contact's [`SolvedContact::coarse`].
#[derive(Clone, Debug)]
pub struct CheckedBodies {
    pub peaks: Vec<PeakTrust>,
    pub contacts: Vec<Option<[f64; 2]>>,
    /// FEA-CONDUCTION (SR1736): `Temperatures::values` on the coarser mesh, of a study with heat.
    pub heat: Option<[f64; 4]>,
    /// SR1761: each body's fatigue factors on the coarser mesh ([`SwingAnswer`]), where some loads stand.
    pub swing: Vec<[Option<f64>; 2]>,
}

/// The body whose peak and safety the whole's result carries: the lowest factor of safety, else the highest stress.
pub(super) fn shown(bodies: &[SolvedBody]) -> usize {
    let low = (0..bodies.len()).filter_map(|i| bodies[i].answer.factor().map(|f| (i, f))).min_by(|a, b| a.1.total_cmp(&b.1));
    let high = || (0..bodies.len()).max_by(|&a, &b| bodies[a].answer.result.worst.von_mises.total_cmp(&bodies[b].answer.result.worst.von_mises));
    low.map(|x| x.0).or_else(high).unwrap_or(0)
}

/// FACE-CONTACT-KEY (SR1658): two bodies of a study that touch.
#[derive(Clone, Debug, PartialEq)]
pub struct Touch {
    /// The two in the study's order.
    pub bodies: [usize; 2],
    /// Each face they share, by its Id on either body.
    pub faces: Vec<[brep_core::Id; 2]>,
    /// One of them is round: an interference or a clearance has a diameter to be measured on.
    pub round: bool,
}

/// Every two bodies of `s` that touch, by the mesher's own reading of them before a mesh (`bonded_touching`), and its refusal.
pub fn touching(s: &StudyOut, tol: Tol) -> Result<Vec<Touch>, StudyFault> {
    let parts: Vec<&brep_core::Brep> = core::iter::once(&s.body).chain(s.others.iter().map(|p| &p.body)).collect();
    let mut out: Vec<Touch> = Vec::new();
    for (bodies, face) in volmesh_core::bonded_touching(&parts, tol).map_err(|e| fault(s, e))? {
        let at = out.iter().position(|t| t.bodies == bodies).unwrap_or_else(|| {
            out.push(Touch { bodies, faces: Vec::new(), round: false });
            out.len() - 1
        });
        out[at].faces.push(face);
        out[at].round |= parts[bodies[0]].faces.iter().any(|f| f.id == face[0] && f.surface.kind() == brep_core::SurfaceKind::Cylinder);
    }
    Ok(out)
}

/// `s` on the mesh `m` (its bodies in `s`'s order) under a byte budget.
fn study<'a>(s: &'a StudyOut, m: &'a BondedMesh, budget: usize, tol: Tol) -> BondedStudy<'a> {
    let mats = core::iter::once(&s.material).chain(s.others.iter().map(|p| &p.material));
    let bodies = m.bodies.iter().zip(mats).map(|(b, material)| BondedBody { mesh: &b.mesh, nodes: &b.nodes, glued: &b.glued, material, build: None, process: material_core::Process::Solid });
    let mut x = BondedStudy::new(bodies.collect(), tol);
    x.supports = s.support_on.iter().zip(&s.supports).map(|(&b, (_, k))| (b, k.clone())).collect();
    x.loads = s.load_on.iter().zip(&s.loads).map(|(&b, (_, k))| (b, k.clone())).collect();
    x.contacts = s.contacts.iter().map(|c| c.1).collect();
    x.follows = s.follows.clone();
    x.bolts = s.bolts.iter().map(|b| b.1.clone()).collect();
    (x.load_steps, x.support_steps) = (s.load_steps.clone(), s.support_steps.clone());
    x.heat_step = (!s.heats.is_empty()).then_some(s.heat_step);
    x.budget = budget;
    x
}

/// Body `b`'s own study beside its result, for the peak's trust.
fn trust(s: &StudyOut, m: &BondedMesh, r: &BondedResult, b: usize, tol: Tol, c: Companion) -> PeakTrust {
    let x = study(s, m, 0, tol);
    let t = peak_trust(Level { study: &x.body(b), result: &r.bodies[b].result }, c);
    match &r.bodies[b].settled {
        Some(z) => z.trusted(t),
        None => t,
    }
}

/// A refusal of the bodies' mesh in the document's words, at the study.
fn fault(s: &StudyOut, e: BondRefusal) -> StudyFault {
    let names = s.bodies();
    let one = |b: usize| -> StudyOut {
        let mut o = s.clone();
        if b > 0 {
            o.body = s.others[b - 1].body.clone();
        }
        o
    };
    let (refusal, said) = match e {
        // One body's own refusal says its entities as a study of that body does, the body named first.
        BondRefusal::Body { body, refusal } => match mesh_fault(&one(body), refusal) {
            StudyFault::Mesh { refusal, said, .. } => (refusal, alloc::format!("body {}: {said}", names[body])),
            f => return f,
        },
        BondRefusal::Mesh(MeshRefusal::ThinWall { faces, ids, gap, at, h, elements, budget }) => {
            let faces = [0, 1].map(|k| wall(s, &one, ids[k], &faces[k]));
            let r = MeshRefusal::ThinWall { faces, ids, gap, at, h, elements, budget };
            let said = alloc::format!("study {} (line {}) did not mesh: {r}", s.id, s.line);
            (r, said)
        }
        BondRefusal::Mesh(r) => {
            let said = alloc::format!("study {} (line {}) did not mesh: {r}", s.id, s.line);
            (r, said)
        }
        e => {
            let word = |b: usize, id: volmesh_core::Id| spell_id(&one(b), id);
            let mut said = alloc::format!("study {} (line {}) did not mesh: {}", s.id, s.line, e.words(&|b| names[b].clone(), &word));
            if let BondRefusal::PartContact { bodies: [a, b], .. } = &e {
                if s.contacts.iter().any(|c| c.1.bodies == [*a, *b] || c.1.bodies == [*b, *a]) {
                    said.push_str("; a contact needs the same outline too: draw a shaft that is longer than its sleeve as lengths glued end to end, one of them as long as the sleeve");
                }
            }
            return StudyFault::Glue { study: s.id.clone(), line: s.line, refusal: e, said };
        }
    };
    StudyFault::Mesh { study: s.id.clone(), line: s.line, refusal, said }
}

/// A wall's face as the document writes it, its body first.
fn wall(s: &StudyOut, one: &dyn Fn(usize) -> StudyOut, id: volmesh_core::Id, core: &str) -> String {
    let (b, own) = body_of_id(id);
    match s.bodies().get(b) {
        Some(n) => alloc::format!("{} of {n}", wall_word(&one(b), own, core)),
        None => String::from(core),
    }
}

/// fea_core's refusal in the document's words; a glued face says the body on its other side by its id.
fn solve_fault(s: &StudyOut, error: FeaError) -> StudyFault {
    // HEAT-JOINT (SR1798): the body by its id, at the study.
    if let FeaError::HeatLooseBody { body } = &error {
        let said = alloc::format!("HeatLooseBody: {}", fea_core::heat::loose_words(&s.bodies().get(*body).cloned().unwrap_or_default()));
        return StudyFault::Fea { id: s.id.clone(), line: s.line, error, said };
    }
    // FEA-CONTACT (SR1636): each body by its id, at the contact the refusal is about (the study where it names none).
    let names = s.bodies();
    if let Some(said) = error.contact_words(&|b| names.get(b).cloned().unwrap_or_default()) {
        let about = |x: &&(crate::StudyItem, fea_core::contact::Contact)| match &error {
            FeaError::Contact { bodies, .. } | FeaError::ContactSlid { bodies, .. } | FeaError::HeatNotPressed { bodies } | FeaError::GripsUnlike { bodies } | FeaError::ContactSlips { bodies, .. } | FeaError::FrictionNotSettled { bodies, .. } => x.1.bodies == *bodies,
            FeaError::SwingNotSettled { on: Some((bodies, _)), .. } => x.1.bodies == *bodies,
            _ => s.contacts.len() == 1 && !s.stepped(),
        };
        // Of two contacts between the same bodies the second is the one too many.
        // FEA-BOLT (SR1843): a bolt's at its preload.
        if let FeaError::Bolt { body, .. } | FeaError::BoltNotReached { body, .. } = &error {
            if let Some((i, _)) = s.bolts.iter().rfind(|b| b.1.body == *body) {
                return StudyFault::Fea { id: i.id.clone(), line: i.line, error, said };
            }
        }
        let (id, line) = s.contacts.iter().rfind(about).map_or((s.id.clone(), s.line), |(i, _)| (i.id.clone(), i.line));
        return StudyFault::Fea { id, line, error, said };
    }
    if let FeaError::GluedFace { item, index, to, .. } = &error {
        let list = match *item {
            "load" => s.loads.get(*index).map(|x| &x.0),
            "heat" => s.heats.get(*index).map(|x| &x.0),
            _ => s.supports.get(*index).map(|x| &x.0),
        };
        if let Some(i) = list {
            let said = alloc::format!(
                "GluedFace: {item} {} (line {}) is on the face {}, which {} {}: it is inside the assembly, so nothing outside can hold or push it",
                i.id, i.line, i.face.clone().unwrap_or_default(), if touches(s, item, *index, *to) { "touches" } else { "is glued to" }, s.bodies()[*to]
            );
            return StudyFault::Fea { id: i.id.clone(), line: i.line, error, said };
        }
    }
    fea_fault(s, error)
}

/// Whether the body `item` `index` is on and body `to` are in contact.
fn touches(s: &StudyOut, item: &str, index: usize, to: usize) -> bool {
    let on = if item == "load" { &s.load_on } else { &s.support_on };
    on.get(index).is_some_and(|&b| s.contacts.iter().any(|c| c.1.bodies == [b, to] || c.1.bodies == [to, b]))
}

type Tell<'t> = &'t mut dyn FnMut(StudyStage, Option<f64>, String) -> bool;

/// One mesh and one solve of `s` at `h` / `quarter` (`mesh_and_run`'s rules and refusals).
#[allow(clippy::too_many_arguments)]
fn once(s: &StudyOut, h: f64, quarter: Option<u32>, ecap: (u64, Whose), bcap: (u64, Whose), dofs: Option<u64>, tol: Tol, tell: Tell) -> Result<(BondedMesh, (BondedResult, super::heat::With<BondedResult>)), Level2> {
    once_with(s, h, quarter, ecap, bcap, dofs, tol, tell, &mut |x, w| super::heat::run_several(s, x, w))
}

/// FEA-BONDED-KINDS (SR1706): one mesh and one frequency or buckling run of `s`, drawn as [`assemble`] draws a stress: the bodies side
/// by side, each shape on that numbering.
pub(super) fn kind(s: &StudyOut, ecap: (u64, Whose), bcap: (u64, Whose), dofs: Option<u64>, tol: Tol, tell: Tell) -> Result<(BodyMesh, KindAnswer), Level2> {
    let (m, mut answer) = once_with(s, s.h, s.quarter, ecap, bcap, dofs, tol, tell, &mut |x, w| match s.kind {
        fea_core::Kind::Modal { modes } => fea_core::bonded::run_modal_watched(x, modes, w).map(KindAnswer::Modal),
        fea_core::Kind::Buckling { modes } => fea_core::bonded::run_buckling_watched(x, modes, w).map(KindAnswer::Buckling),
        fea_core::Kind::Static => match super::heat::of_several(s, x, w)? {
            Some(h) => Ok(KindAnswer::Heat(h)),
            None => Err(FeaError::Modes { asked: 0, max: fea_core::MODES_MAX }),
        },
    })?;
    let on = |shape: &mut Vec<brep_core::geom_core::Vec3>| *shape = m.bodies.iter().flat_map(|b| b.nodes.iter().map(|&n| shape[n as usize])).collect();
    match &mut answer {
        KindAnswer::Modal(a) => a.modes.iter_mut().for_each(|x| on(&mut x.shape)),
        KindAnswer::Buckling(a) => a.modes.iter_mut().for_each(|x| on(&mut x.shape)),
        KindAnswer::Heat(_) => {}
    }
    let mesh = side_by_side(s, &m.bodies.iter().map(|b| (&b.mesh, b.glued.iter().map(|g| g.0).collect())).collect::<Vec<_>>());
    Ok((BodyMesh::General(GeneralMesh { mesh, stats: m.stats, log: m.log }), answer))
}

/// What a bonded study is run by.
type Run<'r, R> = &'r mut dyn FnMut(&BondedStudy, &mut dyn FnMut(fea_core::Progress) -> bool) -> Result<R, FeaError>;

/// [`once`] with the run its kind takes.
#[allow(clippy::too_many_arguments)]
fn once_with<R>(s: &StudyOut, h: f64, quarter: Option<u32>, (ecap, ewhose): (u64, Whose), (bcap, bwhose): (u64, Whose), dofs: Option<u64>, tol: Tol, tell: Tell, run: Run<R>) -> Result<(BondedMesh, R), Level2> {
    let too = |what: &'static str, needed: u64, cap: u64, whose: Whose| Level2::Fault(StudyFault::TooLarge { study: s.id.clone(), line: s.line, what, needed, cap, whose });
    let refuse = |e: BondRefusal| match e {
        BondRefusal::Mesh(MeshRefusal::TooLarge { elements, budget }) => too("elements", elements, budget, ewhose),
        BondRefusal::Mesh(MeshRefusal::Stopped { .. }) => Level2::Stopped(StudyStage::Meshing),
        e => Level2::Fault(fault(s, e)),
    };
    let bodies: Vec<&brep_core::Brep> = core::iter::once(&s.body).chain(s.others.iter().map(|p| &p.body)).collect();
    let params = MeshParams { h, max_elements: ecap };
    let field = SizeField { per_quarter_turn: quarter, faces: Vec::new(), grade: STUDY_GENERAL_GRADE };
    if !tell(StudyStage::Meshing, Some(0.0), String::from("meshing: reading the walls")) {
        return Err(Level2::Stopped(StudyStage::Meshing));
    }
    if let Some((body, refusal)) = bodies.iter().enumerate().find_map(|(i, b)| Some((i, super::unread(b)?))) {
        return Err(refuse(BondRefusal::Body { body, refusal }));
    }
    let mut fc = bonded_forecast(&bodies, &params, &field, tol).map_err(refuse)?;
    let one = |b: usize| {
        let mut o = s.clone();
        if b > 0 {
            o.body = s.others[b - 1].body.clone();
        }
        o
    };
    for w in &mut fc.walls {
        w.faces = [0, 1].map(|k| wall(s, &one, w.ids[k], &w.faces[k]));
    }
    let holds = (!s.contacts.is_empty()).then(|| if s.stepped() { Holds::Steps(s.last_step()) } else if s.contacts.iter().any(|c| c.1.mu.is_some()) { Holds::Rubs } else { Holds::Fast });
    if !tell(StudyStage::Meshing, Some(0.0), forecast_said(&fc, holds, s.some_stand())) {
        return Err(Level2::Stopped(StudyStage::Meshing));
    }
    let mut mw = |m: volmesh_core::MeshProgress| tell(StudyStage::Meshing, None, alloc::format!("meshing (round {}: {})", m.round, m.step));
    let m = mesh_bonded_watched(&bodies, &params, &field, GeneralOptions::default(), tol, &mut mw).map_err(refuse)?;
    // The bodies' meshes are held twice: their own, and side by side in the result.
    let held = 2 * m.bodies.iter().map(|b| b.mesh.heap_bytes() as u64).sum::<u64>();
    if held > bcap {
        return Err(too("bytes", held, bcap, bwhose));
    }
    if !tell(StudyStage::Meshing, Some(1.0), alloc::format!("meshed: {} bodies {}, {} elements", m.bodies.len(), if s.contacts.is_empty() { "glued" } else { "touching" }, m.stats.elements) + &super::heat::way_words(s) + &super::heat::turn_words(s) + &super::joint::corners_words(s, &m)) {
        return Err(Level2::Stopped(StudyStage::Meshing));
    }
    let n = 3 * m.nodes as u64;
    if dofs.is_some_and(|c| n > c) {
        return Err(Level2::Dofs(n));
    }
    let r = run(&study(s, &m, (bcap - held) as usize, tol), &mut |p| tell(StudyStage::of(p.stage), p.fraction, p.words()));
    match r {
        Ok(r) => Ok((m, r)),
        Err(FeaError::Stopped { stage }) => Err(Level2::Stopped(StudyStage::of(stage))),
        Err(FeaError::TooLarge { bytes, .. }) | Err(FeaError::Solve(SolveRefusal::TooLarge { bytes, .. })) => Err(too("bytes", held.saturating_add(bytes as u64), bcap, bwhose)),
        Err(e) => Err(Level2::Fault(solve_fault(s, e))),
    }
}

/// `solve_study_watched` of a study over several bodies.
pub(super) fn solve(s: &StudyOut, limits: Limits, tol: Tol, watch: &mut dyn FnMut(&Progress) -> bool) -> Result<Solved, StudyFault> {
    if s.kind != fea_core::Kind::Static {
        return Err(StudyFault::Several { study: s.id.clone(), line: s.line, bodies: s.bodies() });
    }
    let mut reached = 0.0f64;
    let mut going = true;
    let mut tell = |stage: StudyStage, inner: Option<f64>, words: String| -> bool {
        let (a, b) = stage.span();
        reached = reached.max(a + (b - a) * inner.unwrap_or(0.0).clamp(0.0, 1.0));
        going = watch(&Progress { stage, fraction: reached, words });
        going
    };
    let (m, (mut r, super::heat::With { mut heat, swing })) = match once(s, s.h, s.quarter, cap(limits.elements, s.elements), cap(limits.bytes as u64, s.budget), None, tol, &mut tell) {
        Ok(x) => x,
        Err(Level2::Fault(f)) => return Err(f),
        Err(Level2::Stopped(stage)) => return Err(StudyFault::Stopped { study: s.id.clone(), line: s.line, stage }),
        Err(Level2::Dofs(_)) => unreachable!("the study's own mesh has no degree-of-freedom cap"),
    };
    let _ = tell(StudyStage::Recovering, Some(1.0), String::from("done"));
    let trusts = if limits.check_dofs == 0 {
        unchecked(s, &m, &r, tol, Unchecked::Off)
    } else if !going {
        unchecked(s, &m, &r, tol, Unchecked::Stopped)
    } else {
        check(s, &m, &r, limits, tol, Some(limits.check_dofs), false, watch)
    };
    if let Some(h) = &mut heat {
        h.coarse = trusts.heat;
    }
    let judged = s.judged(heat.as_ref().map(|h| &h.temperatures));
    // SR1796: friction round an edge comes the same way with nothing in steps: then there is no order to tell.
    let joint = r.history.take().filter(|_| s.stepped()).map(|h| SolvedJoint::of(s, *h, &judged));
    let mut swing = swing.map(|w| swings(s, &m, &r, &w, tol, &judged)).transpose().map_err(|e| solve_fault(s, e))?.unwrap_or_default();
    swing.iter_mut().zip(&trusts.swing).for_each(|(w, c)| w.checked(*c));
    let mut out = assemble(s, m, r, tol, trusts, heat);
    out.swing = swing;
    out.joint = joint;
    out.judged = judged;
    Ok(out)
}

/// SR1761: each body's answer where some loads stand: `w` the bodies' answer to the swinging ones alone.
fn swings(s: &StudyOut, m: &BondedMesh, r: &BondedResult, w: &BondedResult, tol: Tol, judged: &[Judged]) -> Result<Vec<SwingAnswer>, FeaError> {
    // FEA-BOLT (SR1842): in steps `w` is half the way, or the whole way, between the swing's two ends.
    let st = if s.stepped() { study(s, m, 0, tol) } else { fea_core::swinging_bodies(&study(s, m, 0, tol), &s.stands, &s.support_stands)? };
    Ok((0..m.bodies.len())
        .map(|b| SwingAnswer::new(&judged[b].material, &st.body(b), (&r.bodies[b].result, r.bodies[b].settled.as_ref()), (&w.bodies[b].result, w.bodies[b].settled.as_ref())))
        .map(|mut w| {
            w.only = s.cycle.filter(|_| s.stepped());
            w
        })
        .collect())
}

fn unchecked(s: &StudyOut, m: &BondedMesh, r: &BondedResult, tol: Tol, why: Unchecked) -> CheckedBodies {
    let peaks = (0..m.bodies.len()).map(|b| trust(s, m, r, b, tol, Companion::Unchecked(why.clone()))).collect();
    CheckedBodies { peaks, contacts: alloc::vec![None; s.contacts.len()], heat: None, swing: Vec::new() }
}

/// The check of every body's peak on one coarser solve (and with `third` a coarser one still): `check`'s rules.
#[allow(clippy::too_many_arguments)]
fn check(s: &StudyOut, m: &BondedMesh, r: &BondedResult, limits: Limits, tol: Tol, auto: Option<u64>, third: bool, watch: &mut dyn FnMut(&Progress) -> bool) -> CheckedBodies {
    let mut tell = |_: StudyStage, _: Option<f64>, words: String| -> bool {
        watch(&Progress { stage: StudyStage::CheckingPeak, fraction: 1.0, words: alloc::format!("checking the peak on a coarser mesh: {words}") })
    };
    let (ecap, ewhose) = cap(limits.elements, s.elements);
    let (bcap, bwhose) = cap(limits.bytes as u64, s.budget);
    let held = (2 * m.bodies.iter().map(|b| b.mesh.heap_bytes()).sum::<usize>()).saturating_add(r.cost.bytes) as u64;
    let mut level = |k: u32, dofs: Option<u64>| -> Result<(StudyOut, BondedMesh, BondedResult, super::heat::With<BondedResult>), Unchecked> {
        let c = coarser(s, k)?;
        let e = dofs.map(|d| (d / 3).max(1)).filter(|&a| a < ecap);
        match once(&c, c.h, c.quarter, (e.unwrap_or(ecap), ewhose), (bcap.saturating_sub(held), bwhose), dofs, tol, &mut tell) {
            Ok((m, (r, with))) => Ok((c, m, r, with)),
            Err(Level2::Stopped(_)) => Err(Unchecked::Stopped),
            Err(Level2::Dofs(d)) => Err(Unchecked::Larger { dofs: Some(d), limit: dofs.unwrap_or(0) }),
            Err(Level2::Fault(StudyFault::TooLarge { what: "elements", .. })) if e.is_some() => Err(Unchecked::Larger { dofs: None, limit: dofs.unwrap_or(0) }),
            Err(Level2::Fault(f)) => Err(Unchecked::Refused { said: f.to_string() }),
        }
    };
    let (c, cm, cr, with) = match level(2, auto) {
        Ok(x) => x,
        Err(u) => return unchecked(s, m, r, tol, u),
    };
    let t = match if third { level(4, None).map(Some) } else { Ok(None) } {
        Ok(t) => t,
        Err(Unchecked::Refused { said }) => return unchecked(s, m, r, tol, Unchecked::Refused { said: alloc::format!("the third, still coarser mesh: {said}") }),
        Err(u) => return unchecked(s, m, r, tol, u),
    };
    let cx = study(&c, &cm, 0, tol);
    let tx = t.as_ref().map(|(o, tm, tr, _)| (study(o, tm, 0, tol), tr));
    let contacts = cr.contacts.iter().map(|c| c.highest().map(|h| [c.mean(), h.0])).collect();
    let peaks = (0..m.bodies.len())
        .map(|b| {
            let cs = cx.body(b);
            let coarse = Level { study: &cs, result: &cr.bodies[b].result };
            let ts = tx.as_ref().map(|(x, tr)| (x.body(b), &tr.bodies[b].result));
            let third = ts.as_ref().map(|(x, r)| Level { study: x, result: r });
            trust(s, m, r, b, tol, Companion::Coarse { coarse, third })
        })
        .collect();
    let judged = c.judged(with.heat.as_ref().map(|h| &h.temperatures));
    let swing = with.swing.and_then(|w| swings(&c, &cm, &cr, &w, tol, &judged).ok()).unwrap_or_default().iter().map(|w| w.factors()).collect();
    CheckedBodies { peaks, contacts, heat: with.heat.map(|h| h.temperatures.values()), swing }
}

/// [`check_peak`] of a solved study over several bodies.
pub fn check_bodies(s: &StudyOut, solved: &Solved, limits: Limits, tol: Tol, third: bool, watch: &mut dyn FnMut(&Progress) -> bool) -> CheckedBodies {
    let (m, r) = apart(solved);
    check(s, &m, &r, limits, tol, None, third, watch)
}

/// The solved bodies as the check reads them: their own meshes and results (the whole's numbering is not read there).
fn apart(solved: &Solved) -> (BondedMesh, BondedResult) {
    let BodyMesh::General(g) = &solved.mesh else { unreachable!("bodies are glued by the general road") };
    let bodies = solved.bodies.iter().map(|b| volmesh_core::BodyPart { mesh: b.mesh.clone(), nodes: Vec::new(), glued: Vec::new() }).collect();
    let r = &solved.result;
    let whole = BondedResult {
        bodies: solved.bodies.iter().map(|b| b.answer.clone()).collect(),
        displacement: Vec::new(),
        peak_displacement: r.peak_displacement,
        reactions: fea_core::reaction::Reactions { supports: Vec::new(), shared: Vec::new(), balance: r.balance },
        balance: r.balance,
        energy: r.energy,
        work: r.work,
        cost: r.cost,
        relative: r.estimate.relative,
        recalled: r.recalled,
        volume: r.volume,
        contacts: Vec::new(),
        history: None,
    };
    (BondedMesh { bodies, nodes: 0, stats: g.stats.clone(), log: Vec::new() }, whole)
}

/// The bodies side by side: each on its own nodes, its free faces only (`parts`: each mesh and its glued faces).
fn side_by_side(s: &StudyOut, parts: &[(&VolMesh, Vec<volmesh_core::Id>)]) -> VolMesh {
    let mut mesh = VolMesh { nodes: Vec::new(), corners: 0, tets: Vec::new(), boundary: Vec::new(), body: s.body.clone(), moved: Vec::new() };
    for (b, (x, glued)) in parts.iter().enumerate() {
        let (n, e) = (mesh.nodes.len() as u32, mesh.tets.len() as u32);
        mesh.nodes.extend_from_slice(&x.nodes);
        mesh.tets.extend(x.tets.iter().map(|t| t.map(|i| i + n)));
        mesh.boundary.extend(x.boundary.iter().filter(|t| !glued.contains(&t.face)).map(|t| volmesh_core::BoundaryTri {
            nodes: t.nodes.map(|i| i + n),
            element: t.element + e,
            face: arena_id(b, t.face),
            src: None,
        }));
        mesh.moved.extend(x.moved.iter().map(|o| volmesh_core::OffSurface { node: o.node + n, ..*o }));
    }
    mesh
}

/// The bodies' answers as one [`Solved`] (module doc).
fn assemble(s: &StudyOut, m: BondedMesh, r: BondedResult, tol: Tol, checked: CheckedBodies, heat: Option<HeatAnswer>) -> Solved {
    let BondedMesh { bodies: parts, stats, log, .. } = m;
    let names = core::iter::once((&s.of, &s.lib)).chain(s.others.iter().map(|p| (&p.of, &p.lib)));
    let glued: Vec<Vec<volmesh_core::Id>> = parts.iter().map(|p| p.glued.iter().map(|g| g.0).collect()).collect();
    let touch = |a: usize, b: usize| s.contacts.iter().any(|c| c.1.bodies == [a, b] || c.1.bodies == [b, a]);
    let still = parts.iter().enumerate().any(|(i, p)| p.glued.iter().any(|g| !touch(i, g.1)));
    let bodies: Vec<SolvedBody> = parts
        .into_iter()
        .zip(r.bodies)
        .zip(checked.peaks)
        .zip(names)
        .map(|(((p, answer), peak), (of, lib))| SolvedBody { of: of.clone(), lib: lib.clone(), mesh: p.mesh, answer, peak })
        .collect();
    let at = shown(&bodies);
    let part = |b: usize| if b == 0 { (&s.body, &s.material) } else { (&s.others[b - 1].body, &s.others[b - 1].material) };
    let names = s.bodies();
    let contacts = s
        .contacts
        .iter()
        .zip(r.contacts)
        .zip(checked.contacts)
        .map(|(((i, c), answer), coarse)| {
            let [a, b] = c.bodies;
            let lame = if c.over > 0.0 { lame([part(a).0, part(b).0], [part(a).1, part(b).1], c.over, tol) } else { None };
            let skipped = |b: usize, n: u32| bodies[b].answer.settled.as_ref().is_some_and(|x| x.skip.get(n as usize).copied().unwrap_or(false));
            let worst = answer.worst_need(&|n| !skipped(a, n[0]) && !skipped(b, n[1]));
            SolvedContact { id: i.id.clone(), of: [names[a].clone(), names[b].clone()], answer, coarse, lame, worst }
        })
        .collect();
    let mesh = side_by_side(s, &bodies.iter().zip(glued).map(|(b, g)| (&b.mesh, g)).collect::<Vec<_>>());
    let (mut n, mut e) = (0, 0u32);
    let mut out = bodies[at].answer.result.clone();
    let (mut node0, mut el0) = (Vec::new(), Vec::new());
    out.displacement.clear();
    out.gauss.clear();
    out.nodal_stress.clear();
    out.nodal_von_mises.clear();
    out.estimate.recovered.clear();
    out.estimate.recovered_von_mises.clear();
    out.estimate.eta_e.clear();
    out.coarse.clear();
    for (b, x) in bodies.iter().enumerate() {
        node0.push(n);
        el0.push(e as usize);
        let q = &x.answer.result;
        out.displacement.extend_from_slice(&q.displacement);
        out.gauss.extend(q.gauss.iter().map(|(k, g)| (k + e, *g)));
        out.nodal_stress.extend_from_slice(&q.nodal_stress);
        out.nodal_von_mises.extend_from_slice(&q.nodal_von_mises);
        out.estimate.recovered.extend_from_slice(&q.estimate.recovered);
        out.estimate.recovered_von_mises.extend_from_slice(&q.estimate.recovered_von_mises);
        out.estimate.eta_e.extend_from_slice(&q.estimate.eta_e);
        out.coarse.extend(q.coarse.iter().map(|c| fea_core::MeshTooCoarse { face: arena_id(b, c.face), ..*c }));
        n += x.mesh.nodes.len();
        e += x.mesh.tets.len() as u32;
    }
    let shift = |s: &mut fea_core::Safety, k: usize| s.node += k;
    out.worst.node += node0[at];
    out.peak_gauss.0 += el0[at];
    out.estimate.recovered_worst.node += node0[at];
    if let Ok(x) = &mut out.safety {
        shift(x, node0[at]);
    }
    if let Ok(x) = &mut out.estimate.recovered_safety {
        shift(x, node0[at]);
    }
    let mut far = r.peak_displacement;
    far.node = out.displacement.iter().position(|d| d.mag() == far.value).unwrap_or(0);
    out.peak_displacement = far;
    out.energy = r.energy;
    out.volume = r.volume;
    out.size = libm::cbrt(r.volume / mesh.tets.len() as f64);
    out.recalled = r.recalled;
    out.estimate.relative = r.relative;
    out.estimate.eta = libm::sqrt(bodies.iter().map(|b| b.answer.result.estimate.eta * b.answer.result.estimate.eta).sum::<f64>());
    out.unbounded = !out.coarse.is_empty();
    let peak = bodies[at].peak.clone();
    Solved { mesh: BodyMesh::General(GeneralMesh { mesh, stats, log }), result: out, peak, reactions: Ok(r.reactions), bodies, away: None, contacts, glued: still, heat, swing: Vec::new(), joint: None, judged: Vec::new() }
}
