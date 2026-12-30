// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! VUGSTUDYSOLVE (LEDGER SR1371, plan arc D4): a replayed study ([`StudyOut`]) meshed and solved: the one road from the
//! document to a result, which both faces call (vugface_core F4, off the UI thread).
//!
//! THE LIMITS. A document opens and solves on a machine with a 64 MiB window and on a workstation without being edited:
//! the limits that always apply are the CALLER's ([`Limits`]: the largest element count the mesher may make, the bytes
//! the mesh and the study may hold together); a study statement's `elements=` / `budget=` are OPTIONAL caps a person may
//! write, and the smaller of the two applies. A refusal for size is [`StudyFault::TooLarge`], naming which limit refused
//! (the machine's or the document's) and the figure the study needs. The byte limit holds the mesh too: the mesh's heap
//! (`VolMesh::heap_bytes`, its body included) is taken off before fea_core's own budget (`Cost.bytes` bounds the study's
//! own heap, SR1349's rule).
//!
//! THE MESH. A body that still is its opening extrude / revolve is meshed by volmesh_core's swept road against the
//! document's body (`mesh_body_sized`, the profile restamped to the document's ids); any other body by the general road
//! (`mesh_general`); `quarter=` is the size field's curvature rule. Every face a support or load names is resolved again
//! on the body the mesh carries (fea_core, the one resolver), so a word replay resolved names the same face here.

use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

use crate::Tol;
use crate::replay::{StudyOut, StudySweep};
use fea_core::{Companion, FeaError, Level, PeakTrust, SolveRefusal, Study, StudyResult, Unchecked, peak_trust};
use volmesh_core::{BodyMesh, GeneralOptions, MeshParams, Refusal as MeshRefusal, SizeField, Sweep, VolMesh};

/// FEAROUNDHOLE (LEDGER SR1409): the grade a study meshes the GENERAL road at (volmesh_core's `DEFAULT_GRADE` 1.3 stays
/// the swept road's and every direct caller's). Measured on the cantilever with one round hole r 2 (h 5, 4 per quarter
/// turn, SR1408's octree): grade 1.3 20,851 tetrahedra, 1.6 11,823 (release: mesh 0.70 s + PCG IC(0) 5.9 s; dev 50 s),
/// 2.0 WORSE (more quality insertions); against the finer mesh the strain energy moved −0.024 % and the peak von Mises
/// +2.4 %, inside the study's own estimate (doc_core tests/study_round_fine.rs).
pub const STUDY_GENERAL_GRADE: f64 = 1.6;

/// FEAROUNDHOLE (LEDGER SR1409): the stage of a study being solved, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum StudyStage {
    Meshing,
    Assembling,
    Factoring,
    Iterating,
    Recovering,
    /// FEA-PEAK-ESTIMATE (LEDGER SR1428): the same study on a coarser mesh, after the study's own result is whole.
    CheckingPeak,
    /// FEA-KINDS (SR1492): the natural modes' eigen search.
    Modes,
    /// FEA-KINDS (SR1493): the buckling modes' eigen search.
    Buckles,
    /// FEA-KINDS (SR1494): a natural-frequency or buckling study on a coarser mesh, after the study's own is whole.
    CheckingKind,
    /// FEA-CONDUCTION (SR1736): the temperatures, before the stress.
    Heating,
}

impl StudyStage {
    /// The stage in the words a face shows.
    pub fn words(&self) -> &'static str {
        match self {
            StudyStage::Meshing => "meshing",
            StudyStage::Assembling => "assembling the stiffness",
            StudyStage::Factoring => "factoring the stiffness (the direct solve)",
            StudyStage::Iterating => "solving (iterating)",
            StudyStage::Recovering => "recovering the stresses and the error estimate",
            StudyStage::CheckingPeak => "checking the peak on a coarser mesh",
            StudyStage::Modes => "finding the mode shapes",
            StudyStage::Buckles => "finding the buckling modes",
            StudyStage::CheckingKind => "checking on a coarser mesh",
            StudyStage::Heating => "finding the temperatures",
        }
    }
    fn of(s: fea_core::Stage) -> StudyStage {
        match s {
            fea_core::Stage::Assembling => StudyStage::Assembling,
            fea_core::Stage::Factoring => StudyStage::Factoring,
            fea_core::Stage::Iterating => StudyStage::Iterating,
            fea_core::Stage::Recovering => StudyStage::Recovering,
            fea_core::Stage::Modes { .. } => StudyStage::Modes,
            fea_core::Stage::Buckles { .. } => StudyStage::Buckles,
            fea_core::Stage::Heating => StudyStage::Heating,
            fea_core::Stage::Reducing | fea_core::Stage::Stepping { .. } => StudyStage::Factoring, // FEA-BOLT (SR1840)
        }
    }
    /// The share of the whole study a stage spans (a face's one bar): meshing 0..0.1, assembling 0.1..0.2, the solve
    /// 0.2..0.9, recovering 0.9..1; the check of the peak comes after the study is whole and holds the bar at 1 (its own
    /// stage in words).
    fn span(&self) -> (f64, f64) {
        match self {
            StudyStage::Meshing => (0.0, 0.1),
            StudyStage::Heating => (0.1, 0.1),
            StudyStage::Assembling => (0.1, 0.2),
            StudyStage::Factoring | StudyStage::Iterating | StudyStage::Modes | StudyStage::Buckles => (0.2, 0.9),
            StudyStage::Recovering => (0.9, 1.0),
            StudyStage::CheckingPeak | StudyStage::CheckingKind => (1.0, 1.0),
        }
    }
}

/// FEAROUNDHOLE (LEDGER SR1409): what [`solve_study_watched`] tells its caller: the stage, the whole study's fraction
/// (never decreasing), and the stage in words with its own detail (the mesher's round and step; fea_core's percentage
/// and, on the direct road, its predicted work stated before the factor starts).
#[derive(Clone, Debug, PartialEq)]
pub struct Progress {
    pub stage: StudyStage,
    pub fraction: f64,
    pub words: String,
}

/// The machine's limits, the caller's: the largest element count the mesher may make and the bytes the mesh and the
/// study may hold together; FEA-PEAK-ESTIMATE (LEDGER SR1428): the largest coarser mesh, in degrees of freedom, whose
/// check of the peak runs by itself after a study ([`CHECK_DOFS`] by [`Limits::new`]; 0: never by itself; a larger mesh
/// is checked on request, [`check_peak`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub elements: u64,
    pub bytes: usize,
    pub check_dofs: u64,
}

/// FEA-PEAK-ESTIMATE (LEDGER SR1428): the default of [`Limits::check_dofs`]. Measured in release: the coarser meshes of
/// the Lamé, Kirsch, lug and round-hole studies at 1,530 to 11,028 degrees of freedom solved in 0.05 to 0.68 s, 5 to 33 %
/// of their studies; 20,000 keeps the check near a second in release (about ten times that in the unoptimised profile).
pub const CHECK_DOFS: u64 = 20_000;

impl Limits {
    /// The machine's element and byte limits with the default automatic check ([`CHECK_DOFS`]).
    pub const fn new(elements: u64, bytes: usize) -> Limits {
        Limits { elements, bytes, check_dofs: CHECK_DOFS }
    }
}

/// Whose limit refused a study for size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Whose {
    /// The caller's [`Limits`] (the machine's).
    Machine,
    /// The study statement's own `elements=` / `budget=` cap (the document's).
    Document,
}

/// A solved study: the mesh (its road and statistics) and fea_core's result; FEA-PEAK-ESTIMATE (LEDGER SR1428): how far
/// its peak can be trusted (fea_core `peak_trust`, its sentences built there), a result property: nothing is written
/// in the document.
#[derive(Clone, Debug)]
pub struct Solved {
    pub mesh: BodyMesh,
    pub result: StudyResult,
    pub peak: PeakTrust,
    /// FEA-REACTIONS (SR1517): each support's force and moment as fea_core says them (`fea_core::reaction`), read from
    /// the result after it is whole; a frequency or buckling study is a [`KindSolved`] and has none.
    pub reactions: Result<fea_core::reaction::Reactions, fea_core::FeaError>,
    /// FEA-MULTIMATERIAL (SR1588): each body of a study over several, its own answer (empty: one body, everything above);
    /// with it `mesh` and `result` are the bodies side by side as a face draws them (crate::study_bonded).
    pub bodies: Vec<SolvedBody>,
    /// SAFETY-OTHER-CORNER (SR1589): the figures away from the places whose stress does not settle (fea_core `settled`),
    /// for one body; None when no place is named, and `result` and `peak` are the answer as they stand (they are the raw
    /// field's either way). A body of several carries its own (`answer.settled`).
    pub away: Option<Away>,
    /// FEA-CONTACT (SR1636): what each contact of the study carries, in the document's order.
    pub contacts: Vec<SolvedContact>,
    /// Two of its bodies are glued (a touch no contact names).
    pub glued: bool,
    /// FEA-CONDUCTION (SR1736): how warm each place is, of a study with heat.
    pub heat: Option<HeatAnswer>,
    /// SR1761: where some loads stand while the others swing, how each body lasts (one body: one).
    pub swing: Vec<SwingAnswer>,
    /// FEA-BOLT (SR1843): how a study in steps came to its answer.
    pub joint: Option<SolvedJoint>,
    /// MATERIAL-HOT (SR1913): each body as it is judged.
    pub judged: Vec<Judged>,
}

/// [`Solved::away`]: the settled figures and how far THEIR peak can be trusted.
#[derive(Clone, Debug)]
pub struct Away {
    pub settled: fea_core::Settled,
    pub peak: PeakTrust,
}

/// Why a study did not solve, by name, at the statement it is about.
#[derive(Clone, Debug, PartialEq)]
pub enum StudyFault {
    /// The study needs `needed` of `what` ("elements" or "bytes"), past `cap`, the smaller of the caller's limit and
    /// the document's; `whose` is the one that refused.
    TooLarge { study: String, line: u32, what: &'static str, needed: u64, cap: u64, whose: Whose },
    /// volmesh_core refused the body (a sharp corner, an unsupported surface, ...), by its own name; `said` the
    /// sentence, a sketch entity or a body edge named as the document writes it.
    Mesh { study: String, line: u32, refusal: MeshRefusal, said: String },
    /// fea_core refused the study at the support or load `id` (the study's own id when the refusal names none):
    /// `error` its own name, `said` the sentence with the statement ids and the face words as written.
    Fea { id: String, line: u32, error: FeaError, said: String },
    /// FEAROUNDHOLE (LEDGER SR1409): the caller's watch answered false while the study was in `stage`: no `Solved`, no
    /// partial field, nothing held.
    Stopped { study: String, line: u32, stage: StudyStage },
    /// FEA-MULTIMATERIAL (SR1587): the study is of `bodies` and the road asked is one body's, or a stress study's of a
    /// frequency or a buckling: never the first body answered alone.
    Several { study: String, line: u32, bodies: Vec<String> },
    /// FEA-MULTIMATERIAL (SR1588): the study's bodies are not glued to each other: volmesh_core's refusal by its own name
    /// (an overlap, a touch on part of a face, ...), `said` the sentence with the bodies and faces as the document writes them.
    Glue { study: String, line: u32, refusal: volmesh_core::BondRefusal, said: String },
}

impl fmt::Display for StudyFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StudyFault::TooLarge { study, line, what, needed, cap, whose } => {
                let key = if *what == "elements" { "elements" } else { "budget" };
                match whose {
                    Whose::Machine => write!(
                        f,
                        "TooLarge: study {study} (line {line}) needs {needed} {what}, past this machine's limit of {cap}; a coarser h asks for less"
                    ),
                    Whose::Document => write!(
                        f,
                        "TooLarge: study {study} (line {line}) needs {needed} {what}, past the document's {key}={cap}; raise or remove {key}="
                    ),
                }
            }
            StudyFault::Mesh { said, .. } | StudyFault::Fea { said, .. } | StudyFault::Glue { said, .. } => f.write_str(said),
            StudyFault::Several { study, line, bodies } => {
                write!(f, "Several: study {study} (line {line}) is of {} bodies ({}); this road takes one", bodies.len(), bodies.join(", "))
            }
            StudyFault::Stopped { study, line, stage } => {
                write!(f, "Stopped: study {study} (line {line}) was stopped while {}; it holds no result", stage.words())
            }
        }
    }
}

impl StudyOut {
    /// fea_core's study of this one on `mesh` (a mesh of `self.body`) under a byte `budget`, every other parameter
    /// fea_core's documented default.
    pub fn study<'a>(&'a self, mesh: &'a VolMesh, budget: usize, tol: Tol) -> Study<'a> {
        let mut s = Study::new(mesh, &self.material, tol);
        s.supports = self.supports.iter().map(|(_, x)| x.clone()).collect();
        s.loads = self.loads.iter().map(|(_, x)| x.clone()).collect();
        s.budget = budget;
        s.kind = self.kind;
        s
    }

    /// [`StudyOut::study`] with the temperatures its heat gave.
    fn warmed<'a>(&'a self, mesh: &'a VolMesh, tol: Tol, heat: Option<&'a HeatAnswer>) -> Study<'a> {
        let mut s = self.study(mesh, 0, tol);
        s.heat = heat.map(|h| h.temperatures.whole());
        s
    }

    /// FEA-MULTIMATERIAL (SR1587): the ids of the study's bodies, its first first.
    pub fn bodies(&self) -> Vec<String> {
        core::iter::once(&self.of).chain(self.others.iter().map(|p| &p.of)).cloned().collect()
    }
}

/// The smaller of the machine's limit and the document's optional cap, and whose it is.
fn cap(machine: u64, doc: Option<u64>) -> (u64, Whose) {
    match doc {
        Some(d) if d <= machine => (d, Whose::Document),
        _ => (machine, Whose::Machine),
    }
}

/// THE road from a replayed study to its result: mesh the body (the swept road when it still is one sweep, else the
/// general road) under the smaller element cap, take the mesh's heap off the smaller byte cap, run fea_core. Every
/// refusal by name at its statement ([`StudyFault`]).
pub fn solve_study(s: &StudyOut, limits: Limits, tol: Tol) -> Result<Solved, StudyFault> {
    solve_study_watched(s, limits, tol, &mut |_| true)
}

/// FEAROUNDHOLE (LEDGER SR1409): [`solve_study`] with the caller's `watch`, asked with a [`Progress`] at the mesher's
/// rounds, steps and every 1,024 insertions on the general road (the swept road reports its start and end only: it is
/// not watched inside), and at every fea_core check ([`fea_core::run_watched`]); false stops the study:
/// [`StudyFault::Stopped`], no result, nothing held. No thread: the closure is the only seam. A watch that always
/// continues is [`solve_study`], bit for bit. The general road meshes at [`STUDY_GENERAL_GRADE`].
///
/// FEA-PEAK-ESTIMATE (LEDGER SR1428): once the study's result is whole, the check of its peak ([`check_peak`] without a
/// third level) runs BY ITSELF when the coarser mesh has at most `limits.check_dofs` degrees of freedom (counted when it
/// is meshed, before it is solved; the mesher is capped at a third of that many elements, so a larger one stops at its
/// estimate), through the same watch as stage `CheckingPeak`; otherwise `Solved::peak` says why it did not run. A stop,
/// a refusal or a larger mesh in the check never changes the study's result and is never a fault of the study.
pub fn solve_study_watched(s: &StudyOut, limits: Limits, tol: Tol, watch: &mut dyn FnMut(&Progress) -> bool) -> Result<Solved, StudyFault> {
    s.in_order()?; // FEA-BOLT (SR1843)
    if !s.others.is_empty() {
        return bonded::solve(s, limits, tol, watch); // FEA-MULTIMATERIAL (SR1588)
    }
    let stopped = |stage: StudyStage| StudyFault::Stopped { study: s.id.clone(), line: s.line, stage };
    let mut reached = 0.0f64;
    let mut stopped_at: Option<StudyStage> = None;
    let (mesh, (result, heat::With { mut heat, swing })) = {
        let mut tell = |stage: StudyStage, inner: Option<f64>, words: String| -> bool {
            let (a, b) = stage.span();
            reached = reached.max(a + (b - a) * inner.unwrap_or(0.0).clamp(0.0, 1.0));
            let go = watch(&Progress { stage, fraction: reached, words });
            if !go {
                stopped_at = Some(stage);
            }
            go
        };
        if !tell(StudyStage::Meshing, Some(0.0), String::from("meshing")) {
            return Err(stopped(StudyStage::Meshing));
        }
        let ecap = cap(limits.elements, s.elements);
        let bcap = cap(limits.bytes as u64, s.budget);
        match mesh_and_run(s, s.h, s.quarter, ecap, bcap, None, tol, &mut tell) {
            Ok(x) => {
                let _ = tell(StudyStage::Recovering, Some(1.0), String::from("done"));
                x
            }
            Err(Level2::Fault(f)) => return Err(f),
            Err(Level2::Stopped(stage)) => return Err(stopped(stage)),
            Err(Level2::Dofs(_)) => unreachable!("the study's own mesh has no degree-of-freedom cap"),
        }
    };
    let settled = fea_core::settle(&s.warmed(mesh.mesh(), tol, heat.as_ref()), &result).map_err(|e| fea_fault(s, e))?;
    let mut swing = swing.map(|w| swing_of(s, &mesh, heat.as_ref(), (&result, settled.as_ref()), w)).transpose().map_err(|e| fea_fault(s, e))?;
    let levels = if limits.check_dofs == 0 {
        Err(Unchecked::Off)
    } else if stopped_at.is_some() {
        Err(Unchecked::Stopped)
    } else {
        levels(s, &mesh, &result, limits, tol, Some(limits.check_dofs), false, watch)
    };
    let (peak, away) = trusts(s, &mesh, &result, heat.as_ref(), settled.as_ref(), tol, &levels);
    if let Some(h) = &mut heat {
        h.coarse = coarse_heat(&levels);
    }
    if let Some(w) = &mut swing {
        w.checked(coarse_swing(&levels, tol));
    }
    let reactions = fea_core::reaction::reactions(&s.study(mesh.mesh(), 0, tol), &result);
    let away = settled.zip(away).map(|(settled, peak)| Away { settled, peak });
    let judged = s.judged(heat.as_ref().map(|h| &h.temperatures));
    Ok(Solved { mesh, result, peak, reactions, bodies: Vec::new(), away, contacts: Vec::new(), glued: false, heat, swing: swing.into_iter().collect(), joint: None, judged })
}

/// FEA-PEAK-ESTIMATE (LEDGER SR1428): THE CHECK OF A SOLVED STUDY'S PEAK, on request: the same study on a mesh at twice
/// the element size and half the segments per quarter turn (and, with `third`, at four times and a quarter), meshed
/// and solved under the same `limits` (the element and byte caps, the document's caps, fea_core's road rule) with the
/// study's own mesh and result held, then fea_core `peak_trust`. The watch is asked as stage `CheckingPeak`; false
/// stops the check (`Unchecked::Stopped`), holding nothing of it. Never a fault: every refusal is a sentence of the
/// returned statement. `solved` is not changed. SR1589: the second is the same statement of `solved.away`'s peak.
pub fn check_peak(s: &StudyOut, solved: &Solved, limits: Limits, tol: Tol, third: bool, watch: &mut dyn FnMut(&Progress) -> bool) -> PeakCheck {
    // FEA-MULTIMATERIAL (SR1588): over several bodies the one the result shows, the lowest factor of safety's.
    if !s.others.is_empty() {
        let mut all = check_bodies(s, solved, limits, tol, third, watch);
        return (all.peaks.swap_remove(bonded::shown(&solved.bodies)), None, all.heat, all.swing);
    }
    let levels = levels(s, &solved.mesh, &solved.result, limits, tol, None, third, watch);
    let (peak, away) = trusts(s, &solved.mesh, &solved.result, solved.heat.as_ref(), solved.away.as_ref().map(|a| &a.settled), tol, &levels);
    let swing = if s.some_stand() { alloc::vec![coarse_swing(&levels, tol)] } else { Vec::new() };
    (peak, away, coarse_heat(&levels), swing)
}

/// [`check_peak`]'s answer: the trust in the peak, in the settled peak where one is, and the coarser mesh's temperatures (SR1736:
/// `Temperatures::values`) of a study with heat, and (SR1761) each body's fatigue factors there where some loads stand.
pub type PeakCheck = (PeakTrust, Option<PeakTrust>, Option<[f64; 4]>, Vec<[Option<f64>; 2]>);

fn coarse_heat(levels: &Result<(Solo, Option<Solo>), Unchecked>) -> Option<[f64; 4]> {
    levels.as_ref().ok()?.0.3.heat.as_ref().map(|h| h.temperatures.values())
}

/// SR1761: one body's answer where some loads stand: `w` the study's answer to the swinging ones alone.
fn swing_of(s: &StudyOut, mesh: &BodyMesh, heat: Option<&HeatAnswer>, all: (&StudyResult, Option<&fea_core::Settled>), w: StudyResult) -> Result<SwingAnswer, FeaError> {
    let x = s.warmed(mesh.mesh(), Tol::DEFAULT, heat);
    let st = fea_core::swinging(&x, &s.stands, &s.support_stands)?;
    let own = fea_core::settle(&st, &w)?;
    Ok(SwingAnswer::new(&fea_core::thermal::judged(&x), &st, all, (&w, own.as_ref())))
}

/// SR1761: the coarser mesh's fatigue factors.
fn coarse_swing(levels: &Result<(Solo, Option<Solo>), Unchecked>, tol: Tol) -> [Option<f64>; 2] {
    let one = |l: &Solo| -> Option<[Option<f64>; 2]> {
        let own = fea_core::settle(&l.0.warmed(l.1.mesh(), tol, l.3.heat.as_ref()), &l.2).ok()?;
        Some(swing_of(&l.0, &l.1, l.3.heat.as_ref(), (&l.2, own.as_ref()), l.3.swing.clone()?).ok()?.factors())
    };
    levels.as_ref().ok().and_then(|x| one(&x.0)).unwrap_or_default()
}

/// What one mesh-and-solve did not return.
enum Level2 {
    Fault(StudyFault),
    Stopped(StudyStage),
    /// The mesh has this many degrees of freedom, past the caller's cap: not solved.
    Dofs(u64),
}

/// ONE mesh and solve of `s` at `h` / `quarter` under the element cap `ecap` and the byte cap `bcap` (each with whose),
/// and, when given, a cap on the mesh's degrees of freedom checked before the solve; the progress through `tell`.
#[allow(clippy::too_many_arguments)]
fn mesh_and_run(
    s: &StudyOut,
    h: f64,
    quarter: Option<u32>,
    ecap: (u64, Whose),
    bcap: (u64, Whose),
    dof_cap: Option<u64>,
    tol: Tol,
    tell: &mut dyn FnMut(StudyStage, Option<f64>, String) -> bool,
) -> Result<(BodyMesh, (StudyResult, heat::With<StudyResult>)), Level2> {
    mesh_and_run_with(s, h, quarter, ecap, bcap, dof_cap, tol, tell, &mut |st, w| heat::run_one(s, st, w))
}

/// FEA-KINDS (SR1494): [`mesh_and_run`] with the fea_core run the study's kind takes (`run_watched` for the static
/// stress, `run_modal_watched` / `run_buckling_watched`), the same mesh, caps, progress and refusals.
#[allow(clippy::too_many_arguments)]
fn mesh_and_run_with<R>(
    s: &StudyOut,
    h: f64,
    quarter: Option<u32>,
    ecap: (u64, Whose),
    bcap: (u64, Whose),
    dof_cap: Option<u64>,
    tol: Tol,
    tell: &mut dyn FnMut(StudyStage, Option<f64>, String) -> bool,
    run: &mut dyn FnMut(&Study, &mut dyn FnMut(fea_core::Progress) -> bool) -> Result<R, FeaError>,
) -> Result<(BodyMesh, R), Level2> {
    if !s.others.is_empty() {
        return Err(Level2::Fault(StudyFault::Several { study: s.id.clone(), line: s.line, bodies: s.bodies() }));
    }
    let ((ecap, ewhose), (bcap, bwhose)) = (ecap, bcap);
    let too = |what: &'static str, needed: u64, cap: u64, whose: Whose| Level2::Fault(StudyFault::TooLarge { study: s.id.clone(), line: s.line, what, needed, cap, whose });
    let params = MeshParams { h, max_elements: ecap };
    let field = SizeField { per_quarter_turn: quarter, faces: Vec::new(), grade: volmesh_core::DEFAULT_GRADE };
    let meshed = match &s.sweep {
        Some(StudySweep::Extrude { profile, frame, dir, length }) => {
            let sw = Sweep::Extrude { profile, frame: *frame, dir: *dir, length: *length };
            volmesh_core::mesh_body_sized(&s.body, &sw, &params, &field, tol)
        }
        Some(StudySweep::Revolve { profile, frame, axis_o, axis_d, angle }) => {
            let sw = Sweep::Revolve { profile, frame: *frame, axis_o: *axis_o, axis_d: *axis_d, angle: *angle };
            volmesh_core::mesh_body_sized(&s.body, &sw, &params, &field, tol)
        }
        None => {
            let general = SizeField { grade: STUDY_GENERAL_GRADE, ..field.clone() };
            // VOLMESH-FORECAST (SR1542): what the mesh will cost, said before its first round; past the cap, refused here
            // naming the thinnest wall (volmesh_core `ThinWall`).
            // The forecast's own cost: one surface mesh, measured 0.1 .. 1.7 s in release on the SR1520 parts (the filleted
            // enclosure the most), about ten times that unoptimised: said before it starts.
            if !tell(StudyStage::Meshing, Some(0.0), String::from("meshing: reading the walls")) {
                return Err(Level2::Stopped(StudyStage::Meshing));
            }
            if let Some(refusal) = unread(&s.body) {
                return Err(Level2::Fault(mesh_fault(s, refusal)));
            }
            match volmesh_core::general_forecast(&s.body, &params, &general, tol) {
                Ok(fc) => {
                    if !tell(StudyStage::Meshing, Some(0.0), forecast_said(&spelled_forecast(s, fc), None, s.some_stand())) {
                        return Err(Level2::Stopped(StudyStage::Meshing));
                    }
                }
                Err(MeshRefusal::TooLarge { elements, budget }) => return Err(too("elements", elements, budget, ewhose)),
                Err(refusal) => return Err(Level2::Fault(mesh_fault(s, refusal))),
            }
            let mut mw = |m: volmesh_core::MeshProgress| tell(StudyStage::Meshing, None, alloc::format!("meshing (round {}: {})", m.round, m.step));
            volmesh_core::mesh_general_watched(&s.body, &params, &general, GeneralOptions::default(), tol, &mut mw).map(BodyMesh::General)
        }
    };
    let mesh = match meshed {
        Ok(m) => m,
        Err(MeshRefusal::TooLarge { elements, budget }) => return Err(too("elements", elements, budget, ewhose)),
        Err(MeshRefusal::Stopped { .. }) => return Err(Level2::Stopped(StudyStage::Meshing)),
        Err(refusal) => return Err(Level2::Fault(mesh_fault(s, refusal))),
    };
    let held = mesh.mesh().heap_bytes() as u64;
    if held > bcap {
        return Err(too("bytes", held, bcap, bwhose));
    }
    if !tell(StudyStage::Meshing, Some(1.0), meshed_words(&mesh) + &heat::way_words(s)) {
        return Err(Level2::Stopped(StudyStage::Meshing));
    }
    let study = s.study(mesh.mesh(), (bcap - held) as usize, tol);
    if let Some(c) = dof_cap {
        let m = mesh.mesh();
        let active = if study.order == fea_core::Order::T10 { m.nodes.len() } else { m.corners as usize };
        let dofs = 3 * active as u64;
        if dofs > c {
            return Err(Level2::Dofs(dofs));
        }
    }
    let mut fw = |p: fea_core::Progress| tell(StudyStage::of(p.stage), p.fraction, p.words());
    match run(&study, &mut fw) {
        Ok(result) => Ok((mesh, result)),
        Err(FeaError::Stopped { stage }) => Err(Level2::Stopped(StudyStage::of(stage))),
        Err(FeaError::TooLarge { bytes, .. }) | Err(FeaError::Solve(SolveRefusal::TooLarge { bytes, .. })) => {
            Err(too("bytes", held.saturating_add(bytes as u64), bcap, bwhose))
        }
        Err(error) => Err(Level2::Fault(fea_fault(s, error))),
    }
}

/// A level the check solved: its study, mesh, result and what comes with it.
type Solo = (StudyOut, BodyMesh, StudyResult, heat::With<StudyResult>);

/// fea_core's statement of the study's peak on `levels` (or why there are none): of the raw result, and of the result read
/// away from `settled`'s places, each level's own by the same rule.
fn trusts(s: &StudyOut, mesh: &BodyMesh, result: &StudyResult, heat: Option<&HeatAnswer>, settled: Option<&fea_core::Settled>, tol: Tol, levels: &Result<(Solo, Option<Solo>), Unchecked>) -> (PeakTrust, Option<PeakTrust>) {
    let study = s.warmed(mesh.mesh(), tol, heat);
    let raw = Level { study: &study, result };
    let (c, t) = match levels {
        Ok((c, t)) => (c, t.as_ref()),
        Err(why) => {
            let one = |result: &StudyResult| peak_trust(Level { study: &study, result }, Companion::Unchecked(why.clone()));
            return (one(result), settled.map(|x| one(&x.result(result))));
        }
    };
    let on = |l: &'_ Solo| -> StudyResult {
        // A level where no place is named, or whose settled read fails as its own solve would have, is read whole.
        match fea_core::settle(&l.0.warmed(l.1.mesh(), tol, l.3.heat.as_ref()), &l.2) {
            Ok(Some(x)) => x.result(&l.2),
            _ => l.2.clone(),
        }
    };
    let (cs, ts) = (c.0.warmed(c.1.mesh(), tol, c.3.heat.as_ref()), t.map(|t| t.0.warmed(t.1.mesh(), tol, t.3.heat.as_ref())));
    let say = |fine: Level, c: &StudyResult, t: Option<&StudyResult>| {
        let third = ts.as_ref().zip(t).map(|(study, result)| Level { study, result });
        peak_trust(fine, Companion::Coarse { coarse: Level { study: &cs, result: c }, third })
    };
    let plain = say(raw, &c.2, t.map(|t| &t.2));
    let away = settled.map(|x| x.trusted(say(Level { study: &study, result: &x.result(result) }, &on(c), t.map(&on).as_ref())));
    (plain, away)
}

/// The study at `k` times its element size and 1 / `k` of its segments per quarter turn, or why there is none.
fn coarser(s: &StudyOut, k: u32) -> Result<StudyOut, Unchecked> {
    let mut c = s.clone();
    c.h = s.h * k as f64;
    if let Some(q) = s.quarter {
        if q / k < 2 {
            return Err(Unchecked::Refused {
                said: alloc::format!("a mesh at {k} times the element size would have {} element edges per quarter turn of a curve, under 2 (quarter={q})", q / k),
            });
        }
        c.quarter = Some(q / k);
    }
    Ok(c)
}

/// THE CHECK: the coarser level (and with `third` the coarser still), each under the caller's caps less what is held
/// (the study's mesh, its result's byte bound, and the coarser level's mesh and result while the third is made), the
/// first under `auto`'s degree-of-freedom cap when automatic; [`trusts`] reads what came back.
#[allow(clippy::too_many_arguments)]
fn levels(
    s: &StudyOut,
    mesh: &BodyMesh,
    result: &StudyResult,
    limits: Limits,
    tol: Tol,
    auto: Option<u64>,
    third: bool,
    watch: &mut dyn FnMut(&Progress) -> bool,
) -> Result<(Solo, Option<Solo>), Unchecked> {
    let mut tell = |_: StudyStage, _: Option<f64>, words: String| -> bool {
        watch(&Progress { stage: StudyStage::CheckingPeak, fraction: 1.0, words: alloc::format!("checking the peak on a coarser mesh: {words}") })
    };
    if !tell(StudyStage::CheckingPeak, None, String::from("starting")) {
        return Err(Unchecked::Stopped);
    }
    let ecap = cap(limits.elements, s.elements);
    let bcap = cap(limits.bytes as u64, s.budget);
    let mut held = (mesh.mesh().heap_bytes() as u64).saturating_add(result.cost.bytes as u64);
    // Automatic: the mesher is capped at a third of the degree-of-freedom cap in elements (a T10 mesh has more nodes
    // than elements), so a mesh far past it stops at the mesher's estimate; the count itself is checked once meshed.
    let level = |c: &StudyOut, dof_cap: Option<u64>, held: u64, tell: &mut dyn FnMut(StudyStage, Option<f64>, String) -> bool| {
        let auto_elements = dof_cap.map(|d| (d / 3).max(1)).filter(|&a| a < ecap.0);
        let e = (auto_elements.unwrap_or(ecap.0), ecap.1);
        match mesh_and_run(c, c.h, c.quarter, e, (bcap.0.saturating_sub(held), bcap.1), dof_cap, tol, tell) {
            Ok(x) => Ok(x),
            Err(Level2::Stopped(_)) => Err(Unchecked::Stopped),
            Err(Level2::Dofs(d)) => Err(Unchecked::Larger { dofs: Some(d), limit: dof_cap.unwrap_or(0) }),
            Err(Level2::Fault(StudyFault::TooLarge { what: "elements", cap: refused_at, .. })) if Some(refused_at) == auto_elements => {
                Err(Unchecked::Larger { dofs: None, limit: dof_cap.unwrap_or(0) })
            }
            Err(Level2::Fault(StudyFault::TooLarge { what: "bytes", needed, cap: room, .. })) => Err(Unchecked::Refused {
                said: alloc::format!("that mesh needs {needed} bytes, past the {room} left under the limits while the study's own mesh and result are held"),
            }),
            Err(Level2::Fault(StudyFault::TooLarge { what, needed, cap: room, .. })) => Err(Unchecked::Refused {
                said: alloc::format!("that mesh needs {needed} {what}, past the limit of {room}"),
            }),
            Err(Level2::Fault(f)) => Err(Unchecked::Refused { said: alloc::format!("{f}") }),
        }
    };
    let c = coarser(s, 2)?;
    let (cmesh, (cresult, cheat)) = level(&c, auto, held, &mut tell)?;
    if !third {
        return Ok(((c, cmesh, cresult, cheat), None));
    }
    held = held.saturating_add(cmesh.mesh().heap_bytes() as u64).saturating_add(cresult.cost.bytes as u64);
    let third_refused = |u: Unchecked| match u {
        Unchecked::Refused { said } => Unchecked::Refused { said: alloc::format!("the third, still coarser mesh: {said}") },
        other => other,
    };
    let t = coarser(s, 4).map_err(third_refused)?;
    let (tmesh, (tresult, theat)) = level(&t, None, held, &mut tell).map_err(third_refused)?;
    Ok(((c, cmesh, cresult, cheat), Some((t, tmesh, tresult, theat))))
}

/// volmesh_core's refusal at the study: `MeshTooCoarse` names its sketch entity (or the body edge, by its durable word)
/// as the document writes it; every other refusal by volmesh_core's own sentence.
fn mesh_fault(s: &StudyOut, refusal: MeshRefusal) -> StudyFault {
    use volmesh_core::Entity;
    let said = match &refusal {
        MeshRefusal::MeshTooCoarse { entity, h, max_h } => {
            let what = match entity {
                Entity::Segment { src, .. } => alloc::format!("the sketch entity {}", s.entities.get(&src.0).cloned().unwrap_or_else(|| alloc::format!("{}", src.0))),
                Entity::Sweep => String::from("the revolve's widest circle"),
                Entity::Edge { id } => match s.body.edges.iter().position(|e| e.id == *id).and_then(|k| s.body.edge_ref(k as u32).ok()) {
                    Some(r) => alloc::format!("the edge {}", spell(s, &r)),
                    None => String::from("a circular edge of the body"),
                },
            };
            alloc::format!(
                "study {} (line {}) did not mesh: MeshTooCoarse: at h {h} {what} spans more than 45 degrees of its circle per element edge; h={max_h:.6} or quarter=<n> meshes it",
                s.id, s.line
            )
        }
        // VUGSTUDYLIFT (SR1387): every other refusal that names an entity of the body by its brep Id names it by its
        // durable word as the document writes it (a face by its source word, else its piece word).
        MeshRefusal::UnsupportedSurface { face, .. } if cut_ball(&s.body) == Some(refusal.clone()) => alloc::format!(
            "study {} (line {}) did not mesh: {} is a ball face with a cut in it (a neck on a ball, a cross hole through it, a flat on its side): this part can be modelled and exported but not yet studied",
            s.id, s.line, word_of(s, *face, "face")
        ),
        MeshRefusal::UnsupportedSurface { face, kind } => alloc::format!(
            "study {} (line {}) did not mesh: UnsupportedSurface: {} is a {kind:?}; {}",
            s.id, s.line, word_of(s, *face, "face"), volmesh_core::surfaces_taken(*kind)
        ),
        MeshRefusal::UnsupportedCurve { edge } => alloc::format!(
            "study {} (line {}) did not mesh: UnsupportedCurve: {} is {}; the mesher takes lines, circles and the edge a cut leaves on a cylinder or a cone{}",
            s.id, s.line, word_of(s, *edge, "edge"),
            curve_words(s, *edge).0, curve_words(s, *edge).1
        ),
        MeshRefusal::SharpEdge { edge, degrees } => alloc::format!(
            "study {} (line {}) did not mesh: SharpEdge: the faces at {} meet at {degrees:.2} degrees; the general mesher takes edges of at least {} degrees{}",
            s.id, s.line, word_of(s, *edge, "edge"), volmesh_core::MIN_EDGE_DIHEDRAL_DEG,
            // CUT-CURVED (SR1559): a cut wider than half the shaft (a usual keyway's 80 degrees meshes: SR1570).
            // CONIC-MESH (SR1673): a cone's (a countersink over an edge: half its own angle).
            if on_cone(&s.body, *edge) {
                String::from("; a cut runs out of a cone there and leaves a knife edge (a countersink that runs over an edge: half its own angle, so 80 degrees or wider is studied): this part can be modelled and exported but not yet studied")
            } else if cut_at(&s.body, *edge) {
                alloc::format!(
                    "; the cut's wall meets the shaft at {degrees:.2} degrees; the mesher takes convex edges of {} degrees or more: this part can be modelled and exported but not yet studied",
                    volmesh_core::MIN_EDGE_DIHEDRAL_DEG
                )
            } else {
                String::new()
            }
        ),
        MeshRefusal::SharpFaceCorner { face, vertex, degrees } => alloc::format!(
            "study {} (line {}) did not mesh: SharpFaceCorner: {} has a {degrees:.2} degree corner at {}; the general mesher takes face corners of at least {} degrees{}",
            s.id, s.line, word_of(s, *face, "face"), word_of(s, *vertex, "vertex"), volmesh_core::MIN_GENERAL_CORNER_DEG,
            if cut_at(&s.body, *vertex) {
                alloc::format!(
                    "; the cut into the shaft leaves a {degrees:.2} degree corner; the mesher takes face corners of {} degrees or more: this part can be modelled and exported but not yet studied",
                    volmesh_core::MIN_GENERAL_CORNER_DEG
                )
            } else {
                String::new()
            }
        ),
        MeshRefusal::NotSwept { id, op } => alloc::format!(
            "study {} (line {}) did not mesh: NotSwept: the body holds {}, which the {op:?} did not make",
            s.id, s.line, word_of(s, *id, "entity")
        ),
        // FORECAST-FACE-WORDS (LEDGER SR1564): the wall's two faces in the document's words, volmesh_core's sentence.
        MeshRefusal::ThinWall { faces, ids, gap, at, h, elements, budget } => {
            let faces = [wall_word(s, ids[0], &faces[0]), wall_word(s, ids[1], &faces[1])];
            let r = MeshRefusal::ThinWall { faces, ids: *ids, gap: *gap, at: *at, h: *h, elements: *elements, budget: *budget };
            alloc::format!("study {} (line {}) did not mesh: {r}", s.id, s.line)
        }
        other => alloc::format!("study {} (line {}) did not mesh: {other}", s.id, s.line),
    };
    StudyFault::Mesh { study: s.id.clone(), line: s.line, refusal, said }
}

/// The edge a cut makes that the mesher does not take yet: (what it is, what of the part and of its study).
fn curve_words(s: &StudyOut, id: volmesh_core::Id) -> (&'static str, &'static str) {
    match s.body.edges.iter().find(|e| e.id == id).map(|e| &e.curve) {
        // SPOKE (SR1755): owed RING-EDGE-MESH (SR1725).
        Some(brep_core::Curve::Spoke(_) | brep_core::Curve::Lean(_)) => (
            "where a round hole or bar meets a ring or a rounded edge",
            "; a round hole or bar meets a ring or a rounded edge there (a hand wheel's spoke, a cross hole in a shaft's rounded end): this part can be modelled and exported but not yet studied",
        ),
        // HALF-ROUND-KEY (SR1935, SR1936): the ones that are no whole turn; the others are taken.
        Some(brep_core::Curve::CylCyl(_)) => (
            "where a round cut is set part way into a round face",
            "; a round cut is set part way into a round face there (the seat of a half-round key): this part can be modelled and exported but not yet studied",
        ),
        Some(brep_core::Curve::ConeCyl(_)) => (
            "where a round cut is set part way into a taper",
            "; a round cut is set part way into a taper there (the seat of a half-round key): this part can be modelled and exported but not yet studied",
        ),
        // CUT-TORUS (SR1721): owed RING-EDGE-MESH (SR1725).
        Some(brep_core::Curve::Torus(_)) => (
            "where a cut crosses a rounded edge",
            "; a cut runs across a rounded edge there (a keyway into a shoulder's round, a hole through a foot's round): this part can be modelled and exported but not yet studied; to study it now, leave that rounding out",
        ),
        _ => ("a free-form curve", ""),
    }
}

/// VUGSTUDYLIFT (SR1387): the entity of the study's body carrying `id`, as `the face [word]` / `the edge [word]` /
/// `the vertex [word]` spelled with the document's ids (a face by its source word, else its piece word); one that no
/// word names alone (or an Id the body does not carry) is `a <kind> of the body no word names alone`.
fn word_of(s: &StudyOut, id: volmesh_core::Id, kind: &str) -> String {
    use brep_core::Entity;
    let what = match s.body.find(id) {
        Some(Entity::Face(_)) => "face",
        Some(Entity::Edge(_)) => "edge",
        Some(Entity::Vertex(_)) => "vertex",
        None => kind,
    };
    match spell_id(s, id) {
        Some(w) => alloc::format!("the {what} {w}"),
        None => alloc::format!("{} {what} of the body no word names alone", if what.starts_with(|c: char| "aeiou".contains(c)) { "an" } else { "a" }),
    }
}

/// THE spelling of an entity of the study's body by its `Id` ([`word_of`]'s and the walls'): its word with the document's
/// ids (a face by its source word, else its piece word), or None when no word names it alone.
fn spell_id(s: &StudyOut, id: volmesh_core::Id) -> Option<String> {
    use brep_core::Entity;
    let b = &s.body;
    let r = match b.find(id) {
        Some(Entity::Face(f)) => b.face_ref(f).or_else(|_| b.piece_ref(f)),
        Some(Entity::Edge(e)) => b.edge_ref(e),
        Some(Entity::Vertex(v)) => b.vertex_ref(v),
        None => return None,
    };
    r.ok().map(|r| spell(s, &r))
}

/// A reference spelled with the document's ids (an entity the document does not declare by its number).
fn spell(s: &StudyOut, r: &brep_core::Ref) -> String {
    r.to_word_with(&|e: volmesh_core::EntityId| s.entities.get(&e.0).cloned().unwrap_or_else(|| alloc::format!("{}", e.0)))
}

/// FORECAST-FACE-WORDS (LEDGER SR1564): a wall's face as the person can find it: [`spell_id`]'s word (a face a boolean
/// split by its piece word); a face no word names alone keeps volmesh_core's sentence, its source spelled with the
/// document's ids. `core` is volmesh_core's word, said when the body does not carry `id`.
fn wall_word(s: &StudyOut, id: volmesh_core::Id, core: &str) -> String {
    use brep_core::Entity;
    if let Some(w) = spell_id(s, id) {
        return w;
    }
    match s.body.find(id) {
        Some(Entity::Face(f)) => {
            let src = spell(s, &brep_core::Ref::Face(s.body.faces[f as usize].src.clone()));
            match s.body.face_ref(f) {
                Err(brep_core::NameRefusal::Ambiguous { count, .. }) => alloc::format!("{src} (one of the {count} faces that word names)"),
                _ => src,
            }
        }
        _ => String::from(core),
    }
}

/// FORECAST-FACE-WORDS (LEDGER SR1564): the forecast with each wall's faces in the document's words ([`wall_word`]).
fn spelled_forecast(s: &StudyOut, mut fc: volmesh_core::Forecast) -> volmesh_core::Forecast {
    for w in &mut fc.walls {
        w.faces = [wall_word(s, w.ids[0], &w.faces[0]), wall_word(s, w.ids[1], &w.faces[1])];
    }
    fc
}

/// fea_core's refusal at the statement it names: the support or load by its index, else the study; the sentence with
/// every `support <k>` / `load <k>` replaced by its statement id and every face word by the document's spelling.
fn fea_fault(s: &StudyOut, error: FeaError) -> StudyFault {
    let (kind, index) = match &error {
        FeaError::NoSuchFace { item, index, .. } | FeaError::AmbiguousFace { item, index, .. } | FeaError::NotCylindrical { item, index, .. } => (*item, *index),
        FeaError::NonFinite { what, index } if *what == "support" || *what == "load" || *what == "heat" => (*what, *index),
        FeaError::HeatFilm { heat } | FeaError::HeatConflict { heat, .. } | FeaError::HeatOnHeld { heat, .. } | FeaError::HeatTwice { heat, .. } | FeaError::HeatRestNone { heat } => ("heat", *heat),
        FeaError::LoadOnSupport { load, .. } | FeaError::BearingAlongAxis { load, .. } | FeaError::FaceSingular { load, .. } => ("load", *load),
        FeaError::RollerNotPlanar { support, .. }
        | FeaError::SupportsConflict { support, .. }
        | FeaError::MovedOffAxis { support, .. }
        | FeaError::MovedFree { support, .. }
        | FeaError::NoSuchNode { support, .. } => ("support", *support),
        _ => ("study", 0),
    };
    let item = match kind {
        "support" => s.supports.get(index).map(|(i, _)| i),
        "load" => s.loads.get(index).map(|(i, _)| i),
        "heat" => s.heats.get(index).map(|(i, _)| i),
        _ => None,
    };
    let (id, line) = item.map(|i| (i.id.clone(), i.line)).unwrap_or((s.id.clone(), s.line));
    let mut text = error.to_string();
    // Longest first, so `support 1` never rewrites inside `support 10`.
    let mut words: Vec<(String, String)> = Vec::new();
    for (k, (i, x)) in s.supports.iter().enumerate() {
        for p in ["support", "roller", "moved cylinder", "moved point", "point support"] {
            words.push((alloc::format!("{p} {k}"), alloc::format!("{p} {}", i.id)));
        }
        if let (Some(r), Some(w)) = (x.face(), &i.face) {
            words.push((r.to_word(), w.clone()));
        }
    }
    for (k, (i, x)) in s.loads.iter().enumerate() {
        for p in ["load", "bearing"] {
            words.push((alloc::format!("{p} {k}"), alloc::format!("{p} {}", i.id)));
        }
        if let (Some(r), Some(w)) = (x.face(), &i.face) {
            words.push((r.to_word(), w.clone()));
        }
    }
    for (k, (i, x)) in s.heats.iter().enumerate() {
        words.push((alloc::format!("heat {k}"), alloc::format!("heat {}", i.id)));
        words.extend(x.face().zip(i.face.as_ref()).map(|(r, w)| (r.to_word(), w.clone())));
    }
    words.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then(a.0.cmp(&b.0)));
    // Replace through placeholders so a replacement is never rewritten by a later pattern.
    let mut slots: Vec<String> = Vec::new();
    for (from, to) in &words {
        if text.contains(from.as_str()) {
            let mark = alloc::format!("\u{1}{}\u{1}", slots.len());
            text = text.replace(from.as_str(), &mark);
            slots.push(to.clone());
        }
    }
    for (k, to) in slots.iter().enumerate() {
        text = text.replace(&alloc::format!("\u{1}{k}\u{1}"), to);
    }
    let said = alloc::format!("{id} (line {line}): {text}");
    StudyFault::Fea { id: id.to_string(), line, error, said }
}

// ---------------------------------------------------------------------------------------------------------------------
// FEA-KINDS (SR1494): natural frequencies and linear buckling through the same road.
// ---------------------------------------------------------------------------------------------------------------------

/// The automatic coarser check of a natural-frequency or buckling study runs when its coarser mesh has at most
/// `Limits::check_dofs` / this many degrees of freedom. MEASURED (FEA-KINDS MEASURE, release): six modes cost 4.75 s at
/// 17,451 DOF where a static solve costs about 0.5 s, nine to ten times as much; a quarter of the static figure (5,000 DOF
/// at the default 20,000) keeps the automatic check near the static check's second (about 1.4 s), and a larger one runs
/// on request (k).
pub const KIND_CHECK_SHARE: u64 = 4;

/// A natural-frequency or buckling study's answer (fea_core's), with what a face reads of it.
#[derive(Clone, Debug, PartialEq)]
pub enum KindAnswer {
    Modal(fea_core::Modal),
    Buckling(fea_core::Buckling),
    /// FEA-CONDUCTION (SR1736): the temperatures alone, of a study with heat and neither supports nor loads. It has no modes.
    Heat(HeatAnswer),
}

impl KindAnswer {
    /// FEA-BRACKET-FACE (SR1505): a mode shape to draw (fea_core's `draws`); false: the sentences only.
    pub fn draws(&self) -> bool {
        match self {
            KindAnswer::Modal(m) => m.draws(),
            KindAnswer::Buckling(b) => b.draws(),
            KindAnswer::Heat(_) => true,
        }
    }
    /// The modes shown (frequencies or factors).
    pub fn count(&self) -> usize {
        match self {
            KindAnswer::Modal(m) => m.modes.len(),
            KindAnswer::Buckling(b) => b.modes.len(),
            KindAnswer::Heat(_) => 0,
        }
    }
    /// The values compared across meshes: Hz, or factors, or `Temperatures::values`.
    pub fn values(&self) -> Vec<f64> {
        match self {
            KindAnswer::Modal(m) => m.modes.iter().map(|x| x.hz).collect(),
            KindAnswer::Buckling(b) => b.modes.iter().map(|x| x.factor).collect(),
            KindAnswer::Heat(h) => h.temperatures.values().to_vec(),
        }
    }
    /// Mode `j`'s shape (global, per node, its largest motion 1).
    pub fn shape(&self, j: usize) -> &[brep_core::geom_core::Vec3] {
        match self {
            KindAnswer::Modal(m) => &m.modes[j].shape,
            KindAnswer::Buckling(b) => &b.modes[j].shape,
            KindAnswer::Heat(_) => &[],
        }
    }
    /// The result's sentences (fea_core's).
    pub fn lines(&self) -> Vec<String> {
        match self {
            KindAnswer::Modal(m) => fea_core::kinds::modal_lines(m),
            KindAnswer::Buckling(b) => fea_core::kinds::buckling_lines(b),
            KindAnswer::Heat(h) => h.lines.clone(),
        }
    }
    /// Mode `j`'s own sentences (fea_core's).
    pub fn mode_lines(&self, j: usize) -> Vec<String> {
        match self {
            KindAnswer::Modal(m) => fea_core::kinds::mode_lines(m, j),
            KindAnswer::Buckling(b) => fea_core::kinds::buckle_lines(b, j),
            KindAnswer::Heat(_) => Vec::new(),
        }
    }
    /// The most bytes the study held (fea_core's stated figure).
    pub fn bytes(&self) -> usize {
        match self {
            KindAnswer::Modal(m) => m.bytes,
            KindAnswer::Buckling(b) => b.bytes,
            KindAnswer::Heat(h) => h.temperatures.bytes,
        }
    }
    pub fn dofs(&self) -> usize {
        match self {
            KindAnswer::Modal(m) => m.dofs,
            KindAnswer::Buckling(b) => b.dofs,
            KindAnswer::Heat(h) => h.temperatures.at.len(),
        }
    }
}

/// How far the values can be trusted against coarser meshes: the coarser (twice the element size) and, on request, the
/// coarser still (four times) values, or why there is none.
#[derive(Clone, Debug, PartialEq)]
pub struct KindCheck {
    pub coarse: Option<Vec<f64>>,
    pub third: Option<Vec<f64>>,
    pub why: Option<String>,
}

/// A solved natural-frequency or buckling study: its mesh, its answer, its check.
#[derive(Clone, Debug)]
pub struct KindSolved {
    pub mesh: BodyMesh,
    pub answer: KindAnswer,
    pub check: KindCheck,
    /// FEA-BONDED-KINDS (SR1706): of a study over several bodies glued together, each one's id and its material's library id; empty:
    /// one body. The mesh is then the bodies side by side, as [`Solved::mesh`] has them.
    pub bodies: Vec<[String; 2]>,
}

impl KindSolved {
    /// The result's sentences: fea_core's, and of several bodies each named, its mass, and that they are glued.
    pub fn lines(&self) -> Vec<String> {
        if self.bodies.is_empty() {
            return self.answer.lines();
        }
        let glued = String::from(fea_core::bonded::GLUED);
        match &self.answer {
            KindAnswer::Modal(m) => {
                let mut out = fea_core::kinds::modal_lines(m);
                let each: Vec<String> = m
                    .masses
                    .iter()
                    .zip(&self.bodies)
                    .map(|(b, [of, lib])| {
                        let g = b.mass * 1e6;
                        let said = if g < 1000.0 { alloc::format!("{} g", fea_core::kinds::sig4(g)) } else { alloc::format!("{} kg", fea_core::kinds::sig4(g / 1000.0)) };
                        alloc::format!("{of} {said} ({lib}{})", if b.density.recalled { ", density recalled" } else { "" })
                    })
                    .collect();
                let at = out.len() - 1;
                out.splice(at..at, [alloc::format!("the masses: {}", each.join(", ")), glued]);
                out
            }
            KindAnswer::Buckling(b) => {
                let mut out = fea_core::kinds::buckling_lines_of(b, &|i| self.bodies[i][0].clone());
                out.insert(out.len() - 2, glued);
                out
            }
            KindAnswer::Heat(h) => h.lines.clone(),
        }
    }
}

/// One mesh and one run of `s`'s kind: one body's, or the bodies' glued together (SR1706).
fn kind_once(
    s: &StudyOut,
    ecap: (u64, Whose),
    bcap: (u64, Whose),
    dof_cap: Option<u64>,
    tol: Tol,
    tell: &mut dyn FnMut(StudyStage, Option<f64>, String) -> bool,
) -> Result<(BodyMesh, KindAnswer), Level2> {
    if !s.others.is_empty() {
        return bonded::kind(s, ecap, bcap, dof_cap, tol, tell);
    }
    mesh_and_run_with(s, s.h, s.quarter, ecap, bcap, dof_cap, tol, tell, &mut |st, w| match heat::of_one(s, st, w)? {
        Some(h) if s.heat_alone() => Ok(KindAnswer::Heat(h)),
        _ => run_kind(s.kind, st, w),
    })
}

fn run_kind(kind: fea_core::Kind, st: &Study, w: &mut dyn FnMut(fea_core::Progress) -> bool) -> Result<KindAnswer, FeaError> {
    match kind {
        fea_core::Kind::Modal { modes } => fea_core::run_modal_watched(st, modes, w).map(KindAnswer::Modal),
        fea_core::Kind::Buckling { modes } => fea_core::run_buckling_watched(st, modes, w).map(KindAnswer::Buckling),
        fea_core::Kind::Static => Err(FeaError::Modes { asked: 0, max: fea_core::MODES_MAX }),
    }
}

/// A kind's refusal in its own words where the static words would mislead: a material with no density, a buckling
/// study with no load; every other refusal is [`fea_fault`]'s.
fn kind_fault(s: &StudyOut, f: StudyFault) -> StudyFault {
    match f {
        StudyFault::Fea { id, line, error: error @ FeaError::Material(material_core::MaterialError::MaterialField { field: material_core::Field::Density, .. }), .. } => {
            let said = alloc::format!(
                "{id} (line {line}): the material {} states no density (absent, not invented): a natural frequency needs the mass; choose a material that states one",
                core::iter::once((&s.material, &s.lib)).chain(s.others.iter().map(|p| (&p.material, &p.lib))).find(|p| p.0.density().is_err()).map_or(&s.lib, |p| p.1)
            );
            StudyFault::Fea { id, line, error, said }
        }
        StudyFault::Fea { id, line, error: FeaError::NoLoad, .. } if matches!(s.kind, fea_core::Kind::Buckling { .. }) => {
            let said = alloc::format!("{id} (line {line}): a buckling study needs a load: its factor multiplies the loads");
            StudyFault::Fea { id, line, error: FeaError::NoLoad, said }
        }
        other => other,
    }
}

/// THE ROAD for a natural-frequency or buckling study ([`StudyOut::kind`] not Static), or one of temperatures alone
/// ([`StudyOut::heat_alone`]): mesh and run as
/// [`solve_study_watched`] does (the same caps, the same progress, the stop holding nothing), then the coarser check BY
/// ITSELF when that mesh has at most `limits.check_dofs` / [`KIND_CHECK_SHARE`] degrees of freedom, else on request
/// ([`check_kind`]).
pub fn solve_kind_watched(s: &StudyOut, limits: Limits, tol: Tol, watch: &mut dyn FnMut(&Progress) -> bool) -> Result<KindSolved, StudyFault> {
    s.in_order()?; // FEA-BOLT (SR1843)
    let stopped = |stage: StudyStage| StudyFault::Stopped { study: s.id.clone(), line: s.line, stage };
    let mut reached = 0.0f64;
    let mut was_stopped = false;
    let (mesh, answer) = {
        let mut tell = |stage: StudyStage, inner: Option<f64>, words: String| -> bool {
            let (a, b) = stage.span();
            reached = reached.max(a + (b - a) * inner.unwrap_or(0.0).clamp(0.0, 1.0));
            let go = watch(&Progress { stage, fraction: reached, words });
            was_stopped |= !go;
            go
        };
        if !tell(StudyStage::Meshing, Some(0.0), String::from("meshing")) {
            return Err(stopped(StudyStage::Meshing));
        }
        let ecap = cap(limits.elements, s.elements);
        let bcap = cap(limits.bytes as u64, s.budget);
        match kind_once(s, ecap, bcap, None, tol, &mut tell) {
            Ok(x) => {
                let _ = tell(StudyStage::Recovering, Some(1.0), String::from("done"));
                x
            }
            Err(Level2::Fault(f)) => return Err(kind_fault(s, f)),
            Err(Level2::Stopped(stage)) => return Err(stopped(stage)),
            Err(Level2::Dofs(_)) => unreachable!("the study's own mesh has no degree-of-freedom cap"),
        }
    };
    let check = if limits.check_dofs == 0 {
        KindCheck { coarse: None, third: None, why: Some(String::from("the automatic check is off (k checks on a coarser mesh)")) }
    } else if was_stopped {
        KindCheck { coarse: None, third: None, why: Some(String::from("the check was stopped (k checks it)")) }
    } else {
        check_with(s, &mesh, &answer, limits, tol, Some(if s.heat_alone() { limits.check_dofs } else { (limits.check_dofs / KIND_CHECK_SHARE).max(1) }), false, watch)
    };
    let of = |o: &String, l: &String| [o.clone(), l.clone()];
    let bodies = if s.others.is_empty() { Vec::new() } else { core::iter::once(of(&s.of, &s.lib)).chain(s.others.iter().map(|p| of(&p.of, &p.lib))).collect() };
    Ok(KindSolved { mesh, answer, check, bodies })
}

/// The check of a solved natural-frequency or buckling study ON REQUEST: the same study at twice the element size (and,
/// with `third`, four times), under the same limits with the study's own mesh and answer held. Never a fault: a refusal is
/// the check's `why`.
pub fn check_kind(s: &StudyOut, solved: &KindSolved, limits: Limits, tol: Tol, third: bool, watch: &mut dyn FnMut(&Progress) -> bool) -> KindCheck {
    check_with(s, &solved.mesh, &solved.answer, limits, tol, None, third, watch)
}

#[allow(clippy::too_many_arguments)]
fn check_with(
    s: &StudyOut,
    mesh: &BodyMesh,
    answer: &KindAnswer,
    limits: Limits,
    tol: Tol,
    auto: Option<u64>,
    third: bool,
    watch: &mut dyn FnMut(&Progress) -> bool,
) -> KindCheck {
    let none = |why: String| KindCheck { coarse: None, third: None, why: Some(why) };
    let mut tell = |_: StudyStage, _: Option<f64>, words: String| -> bool {
        watch(&Progress { stage: StudyStage::CheckingKind, fraction: 1.0, words: alloc::format!("checking on a coarser mesh: {words}") })
    };
    if !tell(StudyStage::CheckingKind, None, String::from("starting")) {
        return none(String::from("the check was stopped (k checks it)"));
    }
    let ecap = cap(limits.elements, s.elements);
    let bcap = cap(limits.bytes as u64, s.budget);
    let mut held = (mesh.mesh().heap_bytes() as u64).saturating_add(answer.bytes() as u64);
    let level = |c: &StudyOut, finer: usize, dof_cap: Option<u64>, held: u64, tell: &mut dyn FnMut(StudyStage, Option<f64>, String) -> bool| -> Result<(u64, usize, Vec<f64>), String> {
        let auto_elements = dof_cap.map(|d| (d / 3).max(1)).filter(|&a| a < ecap.0);
        let e = (auto_elements.unwrap_or(ecap.0), ecap.1);
        match kind_once(c, e, (bcap.0.saturating_sub(held), bcap.1), dof_cap, tol, tell) {
            // SR1706: thin walls set the size whatever h asks, so the coarser mesh can be the same one again: its figures would agree to
            // every digit and say nothing. fea_core's own rule for a stress (`NotRefined`).
            Ok((m, a)) => {
                let n = m.mesh().tets.len();
                let ratio = libm::cbrt(finer as f64 / n as f64);
                if ratio < fea_core::MIN_RATIO {
                    return Err(alloc::format!(
                        "it came out nearly as fine as the one before it, its elements {ratio:.2} times as large ({} at least wanted), because thin walls or curves set their size; study with a finer h and the two can be compared",
                        fea_core::MIN_RATIO
                    ));
                }
                Ok(((m.mesh().heap_bytes() as u64).saturating_add(a.bytes() as u64), n, a.values()))
            }
            Err(Level2::Stopped(_)) => Err(String::from("the check was stopped (k checks it)")),
            Err(Level2::Dofs(d)) => Err(alloc::format!(
                "the coarser mesh has {d} degrees of freedom, past the {} checked by itself (k checks it)",
                dof_cap.unwrap_or(0)
            )),
            // SR1706: a thin wall that asks for more than that is the same answer (it said "raise the limit").
            Err(Level2::Fault(StudyFault::TooLarge { what: "elements", cap: at, .. } | StudyFault::Mesh { refusal: MeshRefusal::ThinWall { budget: at, .. }, .. })) if Some(at) == auto_elements => Err(alloc::format!(
                "the coarser mesh has more than the {} degrees of freedom checked by itself (k checks it)",
                dof_cap.unwrap_or(0)
            )),
            Err(Level2::Fault(f)) => Err(alloc::format!("the coarser mesh could not be solved: {f}")),
        }
    };
    let c = match coarser(s, 2) {
        Ok(c) => c,
        Err(_) => return none(String::from("no coarser mesh can be made of this study")),
    };
    let (cbytes, n, coarse) = match level(&c, mesh.mesh().tets.len(), auto, held, &mut tell) {
        Ok(x) => x,
        Err(w) => return none(w),
    };
    if !third {
        return KindCheck { coarse: Some(coarse), third: None, why: None };
    }
    held = held.saturating_add(cbytes);
    let t = match coarser(s, 4) {
        Ok(t) => t,
        Err(_) => return KindCheck { coarse: Some(coarse), third: None, why: Some(String::from("no third, still coarser mesh can be made")) },
    };
    match level(&t, n, None, held, &mut tell) {
        Ok((_, _, v)) => KindCheck { coarse: Some(coarse), third: Some(v), why: None },
        Err(w) => KindCheck { coarse: Some(coarse), third: None, why: Some(alloc::format!("the third, still coarser mesh: {w}")) },
    }
}

/// How far mode `j`'s value can be trusted, in words (fea_core `kinds::trust_lines`, built there).
pub fn kind_trust_lines(solved: &KindSolved, j: usize) -> Vec<String> {
    if let KindAnswer::Heat(h) = &solved.answer {
        let c = &solved.check;
        let read = c.coarse.as_ref().and_then(|v| <[f64; 4]>::try_from(&v[..]).ok()).map(|v| h.temperatures.check_line(v));
        return read.or_else(|| c.why.as_ref().map(|w| alloc::format!("how far the mesh moves these figures is not known: {w}"))).into_iter().collect();
    }
    let what = match solved.answer {
        KindAnswer::Modal(_) => "frequency",
        KindAnswer::Buckling(_) => "factor",
        KindAnswer::Heat(_) => "temperature",
    };
    let c = &solved.check;
    fea_core::kinds::trust_lines(what, &solved.answer.values(), c.coarse.as_deref(), c.third.as_deref(), c.why.as_deref(), j)
}

/// VOLMESH-FORECAST (LEDGER SR1542): the study bytes per element, measured in release on the SR1520 bracket (7.5 KB), the
/// stepped shaft (7.5 KB) and the enclosure (7.7 KB): `Cost.bytes` plus the mesh's heap over its T10 count. "About": the
/// exact check after meshing (the mesh's `heap_bytes` and `Cost.bytes` against the byte cap) is unchanged.
pub const FORECAST_BYTES_PER_ELEMENT: f64 = 8192.0;
/// VOLMESH-FORECAST (LEDGER SR1542): seconds per element to mesh and solve, the slowest measured in release (the enclosure:
/// 89 s for 68,991 T10; the bracket 0.41 ms, the shaft 0.45 ms); an unoptimised build is about ten times slower.
pub const FORECAST_SECONDS_PER_ELEMENT: f64 = 1.3e-3;
/// VOLMESH-FORECAST (LEDGER SR1542): how far the count made may lie from the forecast, either way: N / 2 to 2 N. FORECAST-LOW-
/// BOUND (LEDGER SR1617): the range holds on every pinned mesh (volmesh_core tests/forecast.rs, sphere.rs, thin_fillet.rs and
/// bonded.rs) and every studied document of the evidence (tests/study_thin.rs): made / forecast 0.51 .. 1.77 there.
pub const FORECAST_SPREAD: u64 = 2;

/// The words a finished mesh is said in: "meshed", and what the mesher had to do that a person should know. VOLMESH-THIN-
/// FILLET (SR1555): mid nodes moved off a curved face, with their figures. VOLMESH-LIP (SR1565): the boundary splits
/// withheld to settle the surface. SR1619: the elements folded past the mesher's floor.
pub fn meshed_words(mesh: &BodyMesh) -> String {
    let mut said = String::from("meshed");
    if let Some((n, off, share)) = fea_core::peak::moved_nodes_of(mesh.mesh()) {
        said += &alloc::format!("; {n} mid nodes moved off the surface, at most {off:.4} mm ({} of the fillet radius)", fea_core::peak::percent(share, true));
    }
    if let BodyMesh::General(g) = mesh
        && g.stats.frozen > 0
    {
        said += &alloc::format!("; {} boundary splits withheld to settle the surface", g.stats.frozen);
    }
    if let Some(f) = mesh.mesh().folded() {
        said += "; ";
        said += &fea_core::peak::folded_words(&f);
    }
    said
}

/// VOLMESH-FORECAST (LEDGER SR1542): the forecast in a person's words: "meshing: about N/2 to 2N elements, about A to B MB,
/// <seconds | minutes | tens of minutes or more>; the thinnest wall <gap> mm between <face> and <face> at (x, y, z)".
pub fn forecast_words(fc: &volmesh_core::Forecast) -> String {
    forecast_said(fc, None, false)
}

/// The most the direct solve of a contact study holds (CONTACT-PASS-COST, SR1635), on `n` elements: it is taken up to
/// `CONTACT_FLOPS` multiply-adds, the rows' widths squared and halved, so the widths add up to sqrt(2 x DOF x that) at the most
/// (Cauchy), or to half the square of the DOF; eight bytes each. With it the vectors its later passes read (fea_core `kept`).
fn direct_most(n: u64) -> f64 {
    let dofs = n as f64 * DOFS_PER_ELEMENT;
    8.0 * libm::sqrt(dofs * 2.0 * fea_core::CONTACT_FLOPS).min(0.5 * dofs * dofs) + 64.0 * dofs
}

/// SR1761: how much more time and memory a study takes that is solved again for the loads that swing. MEASURED on five meshes of 23,613 to
/// 300,105 degrees of freedom, release, a loaded machine: all but the meshing 1.80 to 2.35 times as long, the bytes 1.094 to 1.109 times.
const SWING_SECONDS: f64 = 2.0;
const SWING_BYTES: f64 = 1.11;

/// FEA-COULOMB (SR1795): how the bodies of a study that touch hold each other, for its forecast.
#[derive(Clone, Copy, PartialEq)]
enum Holds {
    Fast,
    /// By friction, with a coefficient.
    Rubs,
    /// FEA-BOLT (SR1843): in this many steps, reduced to its corners.
    Steps(usize),
}

/// The solves friction takes. MEASURED: 5 to 25 on the tests' joints and a document's of 28,188 degrees of freedom.
const FRICTION_SOLVES: (usize, usize) = (5, 25);

/// FEA-BOLT (SR1843): how much longer a study in steps takes than one glued: its joint is reduced to its corners first.
const STEPS_SECONDS: f64 = 12.0;

/// Degrees of freedom to a T10 element. MEASURED: 4.3 (30,060 elements) to 5.2 (675).
const DOFS_PER_ELEMENT: f64 = 5.2;

/// [`forecast_words`]; `contact`: the study may take the direct road of a contact, whose factor the upper figure then holds;
/// `twice` (SR1761): the study is solved again for the loads that swing.
fn forecast_said(fc: &volmesh_core::Forecast, contact: Option<Holds>, twice: bool) -> String {
    let (lo, hi) = (fc.elements / FORECAST_SPREAD, fc.elements.saturating_mul(FORECAST_SPREAD));
    let mb = |n: u64| libm::ceil(n as f64 * FORECAST_BYTES_PER_ELEMENT * if twice { SWING_BYTES } else { 1.0 } / 1048576.0) as u64;
    let rubs = contact == Some(Holds::Rubs);
    let secs = hi as f64 * FORECAST_SECONDS_PER_ELEMENT * if twice { SWING_SECONDS } else { 1.0 } * if rubs { FRICTION_SOLVES.1 as f64 } else if let Some(Holds::Steps(_)) = contact { STEPS_SECONDS } else { 1.0 };
    let class = if secs <= 10.0 {
        "seconds"
    } else if secs <= 600.0 {
        "minutes"
    } else {
        "tens of minutes or more"
    };
    let direct = if contact.is_some() { libm::ceil(direct_most(hi) / 1048576.0) as u64 } else { 0 };
    let with = if contact.is_some() { " with the direct solve a contact may take" } else { "" };
    let mut w = alloc::format!("meshing: about {lo} to {hi} elements, about {} to {} MB{with}, {class}", mb(lo), mb(hi) + direct);
    if twice {
        w.push_str(", solved a second time for the loads that swing");
    }
    if rubs {
        w.push_str(&alloc::format!(", solved {} to {} times over for the friction", FRICTION_SOLVES.0, FRICTION_SOLVES.1));
    }
    if let Some(Holds::Steps(n)) = contact {
        w.push_str(&alloc::format!(", its contact faces worked out by themselves for the {n} steps"));
    }
    if let Some(t) = fc.walls.first() {
        w.push_str(&alloc::format!(
            "; the thinnest wall {:.3} mm between {} and {} at ({:.3}, {:.3}, {:.3})",
            t.gap, t.faces[0], t.faces[1], t.at.x, t.at.y, t.at.z
        ));
    }
    w
}

/// VOLMESH-FORECAST (LEDGER SR1542): the forecast of a study's mesh with no element cap ([`forecast_words`] says it), as
/// the study road takes it before meshing; None when the body still is one sweep (the swept road refuses by its own
/// estimate before it allocates). FORECAST-FACE-WORDS (LEDGER SR1564): the walls' faces in the document's words.
pub fn forecast_study(s: &StudyOut, tol: Tol) -> Option<Result<volmesh_core::Forecast, MeshRefusal>> {
    if s.sweep.is_some() || !s.others.is_empty() {
        return None;
    }
    if let Some(r) = unread(&s.body) {
        return Some(Err(r));
    }
    let params = MeshParams { h: s.h, max_elements: u64::MAX };
    let field = SizeField { per_quarter_turn: s.quarter, faces: Vec::new(), grade: STUDY_GENERAL_GRADE };
    Some(volmesh_core::general_forecast(&s.body, &params, &field, tol).map(|fc| spelled_forecast(s, fc)))
}

// FEA-MULTIMATERIAL (SR1588): a study over several bodies, in its own file.
#[path = "study_heat.rs"]
mod heat;
pub use heat::HeatAnswer; // FEA-CONDUCTION (SR1736)
#[path = "study_hot.rs"]
mod hot;
pub use hot::{COLD_STRENGTH, Judged, SAME_SHARE, any_hot, strength_lines}; // MATERIAL-HOT (SR1913)
#[path = "study_swing.rs"]
mod swing;
pub use swing::SwingAnswer; // SR1761
#[path = "study_bonded.rs"]
mod bonded;
#[path = "study_joint.rs"]
mod joint;
pub use joint::{PitchFrom, SolvedBolt, SolvedJoint, ThreadOf}; // FEA-BOLT (SR1843)
pub use bonded::{CheckedBodies, SolvedBody, SolvedContact, Touch, check_bodies, touching};

/// CONIC-MESH (LEDGER SR1673): whether an edge of the body is a flat's across a cone, or a round hole's (SR1712): a countersink's knife edge is
/// half its own angle on both.
fn on_cone(b: &brep_core::Brep, id: brep_core::Id) -> bool {
    b.edges.iter().any(|e| e.id == id && matches!(e.curve, brep_core::Curve::Conic(_) | brep_core::Curve::ConeCyl(_)))
}

/// CUT-BALL-FACE (LEDGER SR1930): the first ball face of `b` with a cut in it, as the mesher's own refusal, asked before it is called: volmesh_core
/// reads every circle on a ball as one about its axis or through its poles, and would mesh another shape.
/// HALF-ROUND-KEY (LEDGER SR1935): and the first edge where two rounds cross and neither passes through the other: volmesh_core reads that curve as a whole turn.
fn unread(b: &brep_core::Brep) -> Option<MeshRefusal> {
    let part = |e: &&brep_core::Edge| matches!(&e.curve, brep_core::Curve::CylCyl(c) if c.open().is_some()) || matches!(&e.curve, brep_core::Curve::ConeCyl(c) if c.span.is_some());
    cut_ball(b).or_else(|| b.edges.iter().find(part).map(|e| MeshRefusal::UnsupportedCurve { edge: e.id }))
}

fn cut_ball(b: &brep_core::Brep) -> Option<MeshRefusal> {
    let kind = brep_core::SurfaceKind::Sphere;
    (0..b.faces.len()).find(|&i| b.faces[i].surface.kind() == kind && brep_core::trim::is_cut(b, i as u32)).map(|i| MeshRefusal::UnsupportedSurface { face: b.faces[i].id, kind })
}

/// CUT-CURVED (LEDGER SR1559): whether an edge, or a vertex, of the body bounds a cut cylinder face (a keyway's, a
/// slot's, a part-way flat's), so a mesher refusal there is said as what it means for the part today.
fn cut_at(b: &brep_core::Brep, id: brep_core::Id) -> bool {
    let edges: Vec<usize> = match b.edges.iter().position(|e| e.id == id) {
        Some(k) => alloc::vec![k],
        None => match b.vertices.iter().position(|v| v.id == id) {
            Some(v) => (0..b.edges.len()).filter(|&k| b.edges[k].v.contains(&(v as u32))).collect(),
            None => return false,
        },
    };
    b.coedges.iter().any(|c| edges.contains(&(c.edge as usize)) && brep_core::trim::is_cut(b, b.loops[c.loop_ as usize].face))
}
