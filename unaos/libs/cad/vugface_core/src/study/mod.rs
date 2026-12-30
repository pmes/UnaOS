// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! THE STUDY SCREEN (VUGSTUDYFACE, LEDGER SR1443-SR1447; the owed F4): a person sets up, runs and reads a linear static
//! study of the body in the face. ONE core: its state, rows, words, colours, picks and frame layers live here; a face
//! (vug-view on the host, the UnaOS face later) paints the frame `raster::render` returns, forwards input, and runs the
//! [`Job`] this screen leaves on a thread of its own through [`execute`] (doc_core's SR1409 watch / stop seam). The core
//! never solves inside an input, holds no clock (the face passes the seconds) and no thread.
//!
//! * SETUP: every study statement the document can hold (`study`, `material`, the seven support kinds, the six load
//!   kinds) is made, edited and removed by keys and picks: a face, a point, a material, a kind are PICKED, never typed;
//!   only numbers are typed. Each finished row is ONE statement committed through the journal (undo, save).
//! * RUNNING: `r` leaves a [`Job`]; the face runs [`execute`] and hands back each [`Progress`] ([`Screen::progress`]) and
//!   the outcome ([`finish`]); Escape (or closing the screen) asks the stop ([`Screen::wants_stop`]). One job at a time.
//! * THE RESULT: von Mises per vertex on the boundary (each T6 as four triangles), interpolated, in [`CIVIDIS`] between
//!   the result's own minimum and top; the legend in MPa; the peak marked; fea_core's `PeakTrust` sentences verbatim;
//!   the factor of safety in words no stronger than the estimate ([`safety_words`]); hover reads a point, a click pins it.
//! * A SINGULAR PEAK'S NUMBER APPEARS NOWHERE (MEASURE C1): the colour top is the highest nodal value outside the
//!   [`zone`] (the nodes of the elements holding the peak node: fea_core's "within one element"), the zone is painted the
//!   top colour, the legend's top label reads `above <top> MPa`, the marker carries no number, a reading inside the zone
//!   answers the sentence, and the safety line gives no factor that governs there.
//! * STALE: a result is painted only on the study it ran, while the document's text is the text it ran on (C8).

use alloc::format;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

use brep_core::Id;
use doc_core::{Doc, HeatKind, KindAnswer, KindCheck, KindSolved, Limits, LoadKind, Progress, Solved, Stmt, StudyFault, StudyOut, SupportKind};
use alloc::boxed::Box;
use fea_core::{Check, PeakTrust};

use crate::math::Vec3;
use crate::model::Model;
use crate::raster::{self, Frame, rgba};
use crate::sketch::{FieldKey, field_char};
use crate::view::{Face, View};

// VUGFACE-STUDY-SPLIT (SR1507): the screen in files by what each part is; every item reachable as before.
mod rows;
mod keys;
mod run;
mod result;
pub(crate) mod paint;
mod bonded; // FEA-MULTIMATERIAL (SR1588)
mod kinds;
pub mod fatigue; // FEA-FATIGUE (SR1733)
mod heat; // FEA-CONDUCTION (SR1736)
pub mod joint; // FEA-BOLT (SR1843)
pub use rows::*;
pub use keys::*;
pub use run::*;
pub use result::*;
pub use paint::*;
pub use kinds::*;

/// cividis (Nuñez, Anderton & Renslow, "Optimizing colormaps with consideration for color vision deficiency", PLoS ONE
/// 13 (2018) e0199239; matplotlib's table sampled at nine stops), straight RGB, low to high. Monotone in lightness and
/// the same to deuteranopes and protanopes: never a rainbow.
pub const CIVIDIS: [[u8; 3]; 9] = [
    [0x00, 0x22, 0x4E],
    [0x12, 0x35, 0x70],
    [0x3B, 0x49, 0x6C],
    [0x57, 0x5D, 0x6D],
    [0x70, 0x71, 0x73],
    [0x8A, 0x87, 0x79],
    [0xA5, 0x9F, 0x74],
    [0xC3, 0xB8, 0x67],
    [0xFE, 0xE8, 0x38],
];

/// THE colour of a fraction `t` of the range (clamped to 0..1): linear between [`CIVIDIS`]'s stops, rounded per channel.
pub fn ramp(t: f64) -> [u8; 3] {
    let t = if t.is_finite() { t.clamp(0.0, 1.0) } else { 0.0 } * 8.0;
    let i = (libm::floor(t) as usize).min(7);
    let f = t - i as f64;
    core::array::from_fn(|k| libm::round(CIVIDIS[i][k] as f64 + (CIVIDIS[i + 1][k] as f64 - CIVIDIS[i][k] as f64) * f) as u8)
}

/// The support kinds, the chooser's order (doc_core `SupportKind::word`).
pub const SUPPORT_KINDS: [&str; 7] = ["fixed", "roller", "cylinder", "moved", "cylinder-moved", "point", "point-moved"];
/// The load kinds, the chooser's order (doc_core `LoadKind::key`).
pub const LOAD_KINDS: [&str; 7] = ["force", "pressure", "bearing", "remote", "moment", "gravity", "temperature"];
/// FEA-CONDUCTION (SR1736): what is known of the heat at a face, after the loads in their chooser (doc_core `HeatKind::key`).
pub const HEAT_KINDS: [&str; 3] = doc_core::HEAT_KEYS;
/// FEA-BOLT (SR1843): in that chooser between the loads and what is known of the heat: a body tightened to a force.
pub const BOLT_KIND: usize = LOAD_KINDS.len();
/// A point pick snaps to a body vertex or a straight edge's midpoint within this many surface pixels.
pub const SNAP_PX: f64 = 8.0;
/// The limits a face that names none runs under; vug-view sets its own (lib.rs `STUDY_LIMITS`), said in a refusal.
pub const DEFAULT_LIMITS: Limits = Limits::new(1_000_000, 1 << 30);
/// The screen's line height (surface pixels) and the font's advance.
pub const LINE_PX: f32 = 14.0;
const ADV: f32 = 8.0;

/// THE KEYS while the screen is open (the help shows these then; SHORTCUTS' `x` row says how to open it).
pub const KEYS: &[(&str, &str)] = &[
    ("x", "close the study screen (a running study stops)"),
    ("Up / Down", "move between the rows; in a list, between its choices (Tab too)"),
    ("Left / Right", "on the study row: the other studies; on a load or a moved support of a study whose loads swing: it stands, or swings; on a bolt: its thread cut, rolled or none; on a yes / no value: toggle it"),
    ("Enter", "edit the row (pick its face again, type its numbers), choose, confirm, make the first study"),
    ("Delete / BackSpace", "remove the row (u brings it back)"),
    ("r", "run the study (one at a time; Esc stops it)"),
    ("v", "the deformed shape on / off (its scale is said in the legend)"),
    ("n", "on a stress result: the force each support carries, in newtons, and their balance (n again: the stress)"),
    ("k / Shift+k", "check the peak on a coarser mesh / with a third level too"),
    ("g", "glue the next body that has a material into the study (after the last one: its first body alone)"),
    ("j", "glued, a press fit or a slide, for the two touching bodies under the pointer (j again: the next); type the interference in mm (a minus is a clearance), Enter sets it; m: they hold by friction, its coefficient typed"),
    ("c", "how the loads swing: they stand, swing equally both ways, or go on and off; a stress result then says how long that would last"),
    ("[ / ]", "on a natural-frequency or buckling result: the previous / next mode"),
    ("PageDown / PageUp", "the result's sentences, when they do not all fit (the last line says how many more)"),
    ("click", "pick the face or point asked for; on a result, pin the reading under the pointer"),
    ("pointer", "reads stress and displacement at the point, or names the face and its statement"),
    ("Esc", "cancel a pick or a value; stop a running study; unpin a reading; else close"),
    ("h 1 3 7 u U ?", "as always: the views, undo / redo, these keys"),
];

/// MEASURE C4: every key the open screen takes that a base row of SHORTCUTS also names, with the base meaning it
/// shadows while the screen is open (it returns when the screen closes). Checked against SHORTCUTS by a test.
pub const SHADOWS: &[(&str, &str)] = &[
    ("r", "on a photo: crop"),
    ("v", "in a sketch: the sweep (an open sketch takes its keys before the screen does)"), // MODEL-KEYS (SR1649)
    ("g", "in the modeller: the grid of holes, pockets or bosses (it does not open while the screen is open)"), // MODEL-KEYS (SR1649)
    ("c", "in a sketch: the circle (an open sketch takes its keys before the screen does)"), // FEA-FATIGUE (SR1733)
    ("Up / Down", "the tree panel's rows (the panel is not drawn while the screen is open)"),
    ("Delete / BackSpace", "the tree panel's delete"),
    ("Enter", "the tree panel's edit; a photo proposal's apply"),
    ("Esc", "back to select (no sketch is open while the screen takes keys)"),
    ("Tab", "a photo proposal's focus"),
    ("PageDown / PageUp", "a photo proposal card's pages"),
];

// ---- state ----

/// The screen's state (closed by default).
#[derive(Clone)]
pub struct Screen {
    pub open: bool,
    /// The study shown: its index among the document's `study` statements.
    pub at: usize,
    /// The cursor row (an index into [`rows`]).
    pub row: usize,
    pub mode: Mode,
    pub shown: Option<Shown>,
    /// FEA-KINDS (SR1495): a shown natural-frequency or buckling result (beside `shown`, the stress result).
    pub kind: Option<ShownKind>,
    pub running: Option<Running>,
    job: Option<Job>,
    /// The last word (true: a refusal, in the critical colour).
    pub status: Option<(String, bool)>,
    pub hover: Option<Reading>,
    pub pinned: Option<Reading>,
    /// While a face is being picked: the body face under the pointer (body index, face Id).
    pub hover_face: Option<(u32, Id)>,
    pub deformed: bool,
    /// FEA-REACTIONS (SR1517): the result's sentences are the supports' reactions (`n`), not the stress.
    pub forces: bool,
    /// The first line of the result's sentences shown when they do not all fit (PageDown / PageUp).
    pub page: usize,
    /// The machine's limits (the face's; vug-view sets them once).
    pub limits: Limits,
    cache: Option<Cache>,
}

impl Default for Screen {
    fn default() -> Screen {
        Screen {
            open: false,
            at: 0,
            row: 0,
            mode: Mode::Rows,
            shown: None,
            kind: None,
            running: None,
            job: None,
            status: None,
            hover: None,
            pinned: None,
            hover_face: None,
            deformed: false,
            forces: false,
            page: 0,
            limits: DEFAULT_LIMITS,
            cache: None,
        }
    }
}

impl fmt::Debug for Screen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Screen").field("open", &self.open).field("at", &self.at).field("row", &self.row).field("mode", &self.mode).field("shown", &self.shown.as_ref().map(|s| &s.id)).field("running", &self.running).field("status", &self.status).finish()
    }
}

/// What the keys are doing.
#[derive(Clone, Debug, PartialEq)]
pub enum Mode {
    Rows,
    /// A list: the material, a support kind or a load kind; `at` the highlighted choice.
    Choose { what: Choice, at: usize },
    /// A row being made or edited, at its step.
    Draft(Draft),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Material,
    Support,
    Load,
}

/// A statement under construction: its kind and values, its face word, the step reached, the typed text of a value
/// step, the flag the cursor is on, and the statement it replaces (an edit).
#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    pub what: What,
    pub face: Option<String>,
    /// FEA-MULTIMATERIAL (SR1588): the body the face is on, in a study over several (`body=`).
    pub on: Option<String>,
    pub step: usize,
    pub text: String,
    pub flag: usize,
    pub replaces: Option<usize>,
    /// FEA-BOLT (SR1843): the step a load or a moved support of a study in steps goes on in; None: the document says none, or none is asked.
    pub order: Option<u32>,
    /// It is asked: the study tightens a bolt, or the statement has one already.
    pub ordered: bool,
    /// FEA-WARMING-ASKED (SR1847): when a study's heat is read, and whether that is asked: the study has heat, or a time already.
    pub until: Option<fea_core::heat::warming::Until>,
    pub timed: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Support(SupportKind),
    Load(LoadKind),
    /// FEA-CONDUCTION (SR1736)
    Heat(HeatKind),
    /// The study row: h, then the segments per quarter turn; FEA-KINDS (SR1495): the kind and its modes.
    Study { h: f64, quarter: Option<u32>, kind: Option<doc_core::StudyKind>, modes: Option<u32> },
    /// FACE-CONTACT-KEY (SR1658): how two touching bodies hold each other: glued (`slides` None: no statement), gripping or
    /// sliding; `fit` the mm on the diameter of the `round` face they share (over zero an interference, under it a clearance).
    /// FEA-COULOMB (SR1795): `mu` the friction they grip with, None: whatever it takes.
    Contact { of: [String; 2], slides: Option<bool>, mu: Option<f64>, fit: f64, round: bool },
}

/// One step of a draft.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Face,
    Point,
    /// Yes / no values, named.
    Flags(&'static [&'static str]),
    /// Three numbers and their unit, named.
    Vector(&'static str, &'static str),
    /// One number and its unit, named.
    Number(&'static str, &'static str),
    /// Nothing to type: Enter takes what the prompt says.
    Said,
}

/// A running job as the screen shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Running {
    pub id: String,
    pub words: String,
    pub fraction: f64,
    /// The stop was asked.
    pub stopping: bool,
}

/// What the face runs off its input path: a solve of the study, or the check of a shown result's peak.
#[derive(Clone, Debug)]
pub struct Job {
    pub id: String,
    pub text: String,
    pub tol: doc_core::Tol,
    pub limits: Limits,
    pub study: StudyOut,
    pub work: Work,
}

#[derive(Clone, Debug)]
pub enum Work {
    Solve,
    Check { solved: Solved, third: bool },
    /// FEA-KINDS (SR1495): a natural-frequency or buckling study, and its check on a coarser mesh.
    SolveKind,
    CheckKind { solved: Box<KindSolved>, third: bool },
}

/// What a job gave.
#[derive(Clone, Debug)]
pub enum Outcome {
    Solved(Result<Solved, StudyFault>),
    /// The trust in the peak, and in the peak read away from the places left out (SR1589).
    Checked(doc_core::PeakCheck),
    /// FEA-MULTIMATERIAL (SR1588): each body's, of a study over several.
    CheckedBodies(doc_core::CheckedBodies),
    /// FEA-KINDS (SR1495).
    Kind(Result<Box<KindSolved>, StudyFault>),
    KindChecked(KindCheck),
}

/// THE ONE RUN of a job: doc_core's `solve_study_watched` or `check_peak` with the face's `watch` (false stops it).
/// Pure of the screen: vug-view calls it on its worker thread, [`run_here`] on the caller's.
pub fn execute(job: &Job, watch: &mut dyn FnMut(&Progress) -> bool) -> Outcome {
    match &job.work {
        Work::Solve => Outcome::Solved(doc_core::solve_study_watched(&job.study, job.limits, job.tol, watch)),
        Work::Check { solved, third } if !solved.bodies.is_empty() => Outcome::CheckedBodies(doc_core::check_bodies(&job.study, solved, job.limits, job.tol, *third, watch)),
        Work::Check { solved, third } => Outcome::Checked(doc_core::check_peak(&job.study, solved, job.limits, job.tol, *third, watch)),
        Work::SolveKind => Outcome::Kind(doc_core::solve_kind_watched(&job.study, job.limits, job.tol, watch).map(Box::new)),
        Work::CheckKind { solved, third } => Outcome::KindChecked(doc_core::check_kind(&job.study, solved, job.limits, job.tol, *third, watch)),
    }
}

/// A shown result: the study and the document text it ran on, the solve, its surface (each boundary T6 as four
/// triangles on the mesh's own node numbering), each node's colour, the singular zone, the colour range, the deformed
/// scale and surface, the seconds the face measured.
#[derive(Clone)]
pub struct Shown {
    pub id: String,
    pub text: String,
    pub solved: Solved,
    pub secs: f64,
    pub surface: Arc<Model>,
    pub deformed: Option<Arc<Model>>,
    /// The body face (on the study's body) each surface triangle lies on.
    pub tri_face: Vec<Id>,
    pub colours: Vec<[u8; 3]>,
    pub zone: Vec<bool>,
    pub lo: f64,
    pub top: f64,
    pub singular: bool,
    pub scale: f64,
}

/// A reading at a point: where (mm) and the words.
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    pub at: [f64; 3],
    pub words: String,
}

/// What a replay of the document said about the studies: keyed by the text.
#[derive(Clone)]
struct Cache {
    text: String,
    studies: Vec<StudyOut>,
    failures: Vec<(String, String)>,
    /// Each live body's id (the design Body's breps are in this order).
    bodies: Vec<String>,
    /// Each support / load statement id and the body face it resolves to (body index, face Id).
    faces: Vec<(String, u32, Id)>,
}

// ---- reading the document ----

/// The document's `study` statements in order: (statement index, id, body, h, quarter).
pub fn studies(doc: &Doc) -> Vec<(usize, String, String, f64, Option<u32>)> {
    doc.stmts
        .iter()
        .enumerate()
        .filter_map(|(i, s)| match s.plain() {
            Stmt::Study { id, of, h, quarter, .. } => Some((i, id.clone(), of.clone(), *h, *quarter)),
            _ => None,
        })
        .collect()
}

fn material_of(doc: &Doc, body: &str) -> Option<(usize, String, String)> {
    doc.stmts.iter().enumerate().find_map(|(i, s)| match s.plain() {
        Stmt::Material { id, of, lib } if of == body => Some((i, id.clone(), lib.clone())),
        _ => None,
    })
}

fn items_of(doc: &Doc, study: &str) -> (Vec<usize>, Vec<usize>) {
    let (mut sup, mut load) = (Vec::new(), Vec::new());
    for (i, s) in doc.stmts.iter().enumerate() {
        match s.plain() {
            Stmt::Support { study: st, .. } if st == study => sup.push(i),
            Stmt::Load { study: st, .. } | Stmt::Heat { study: st, .. } if st == study => load.push(i),
            _ => {}
        }
    }
    (sup, load)
}

fn fresh_id(doc: &Doc, stem: &str) -> String {
    let ids: Vec<&str> = doc.stmts.iter().filter_map(|s| s.id()).collect();
    (1..).map(|k| format!("{stem}{k}")).find(|c| !ids.contains(&c.as_str())).unwrap_or_default()
}

fn text_of<X: Face>(view: &View<X>) -> String {
    doc_core::write(&view.design.journal.doc)
}

/// The study shown now: (statement index, id, body, h, quarter).
pub fn current<X: Face>(view: &View<X>) -> Option<(usize, String, String, f64, Option<u32>)> {
    let all = studies(&view.design.journal.doc);
    let k = view.study.at.min(all.len().saturating_sub(1));
    all.into_iter().nth(k)
}

/// Replay the document once per text (a key, a click, a hover: never a paint).
fn refresh<X: Face>(view: &mut View<X>) {
    let text = text_of(view);
    if view.study.cache.as_ref().is_some_and(|c| c.text == text) {
        return;
    }
    let doc = &view.design.journal.doc;
    let rep = doc_core::replay(doc, doc.tol);
    let bodies: Vec<String> = rep.bodies.iter().map(|b| b.id.clone()).collect();
    let mut faces = Vec::new();
    for s in &rep.studies {
        // FEA-MULTIMATERIAL (SR1588): each item on its own body of the study.
        let items = s.supports.iter().zip(&s.support_on).map(|((i, x), &b)| (i, x.face(), b)).chain(s.loads.iter().zip(&s.load_on).map(|((i, x), &b)| (i, x.face(), b)));
        let items = items.chain(s.heats.iter().zip(&s.heat_on).map(|((i, x), &b)| (i, x.face(), b))); // FEA-CONDUCTION (SR1736)
        for (item, r, b) in items {
            let (of, brep) = if b == 0 { (&s.of, &s.body) } else { (&s.others[b - 1].of, &s.others[b - 1].body) };
            let Some(k) = bodies.iter().position(|x| x == of) else { continue };
            if let Some(r) = r {
                if let Ok(slot) = brep.resolve_face(r) {
                    if let Some(f) = brep.faces.get(slot as usize) {
                        faces.push((item.id.clone(), k as u32, f.id));
                    }
                }
            }
        }
    }
    let failures = rep.failures.iter().map(|f| (f.id.clone(), f.to_string())).collect();
    view.study.cache = Some(Cache { text, studies: rep.studies, failures, bodies, faces });
}

fn cache<X: Face>(view: &View<X>) -> Option<&Cache> {
    let c = view.study.cache.as_ref()?;
    (c.text == text_of(view)).then_some(c)
}

// ---- numbers and units (MEASURE C6: a number is never without its unit) ----

/// Four significant figures, no exponent.
pub fn num(v: f64) -> String {
    if v == 0.0 {
        return "0".into();
    }
    let a = v.abs();
    let d = if a >= 1000.0 {
        0
    } else if a >= 100.0 {
        1
    } else if a >= 10.0 {
        2
    } else if a >= 1.0 {
        3
    } else if a >= 0.1 {
        4
    } else if a >= 0.01 {
        5
    } else {
        6
    };
    let s = format!("{v:.d$}");
    if s.starts_with('-') && s[1..].chars().all(|c| c == '0' || c == '.') { s[1..].to_string() } else { s }
}

/// A value as the document writes it (the shortest exact form): what the person typed reads back unchanged.
pub fn plain(v: f64) -> String {
    format!("{v}")
}

/// MATERIAL-HOT (SR1913): a strength (MPa) as its source has it, a worked-out one to four figures.
pub(crate) fn mpa(v: f64) -> String {
    let t = plain(v);
    if t.len() > 12 { num(v) } else { t }
}

/// A measured count: whole when it is within 1e-6 of a whole number, else four significant figures.
pub fn count(v: f64) -> String {
    if (v - libm::round(v)).abs() <= 1e-6 { format!("{}", libm::round(v) as i64) } else { num(v) }
}

fn vec3(v: &[f64; 3]) -> String {
    format!("[{} {} {}]", plain(v[0]), plain(v[1]), plain(v[2]))
}

fn vec3n(v: &[f64; 3]) -> String {
    format!("[{} {} {}]", num(v[0]), num(v[1]), num(v[2]))
}

fn yes(b: bool) -> &'static str {
    if b { "yes" } else { "no" }
}

fn axes_words(a: &[bool; 3]) -> String {
    let w: Vec<&str> = ["x", "y", "z"].iter().zip(a).filter(|(_, on)| **on).map(|(n, _)| *n).collect();
    w.join(" ")
}

/// The support kind in words, its values with their units.
pub fn support_words(k: &SupportKind) -> String {
    match k {
        SupportKind::Fixed => "fixed".into(),
        SupportKind::Roller => "roller".into(),
        SupportKind::Cylinder { radial, axial, tangential } => format!("cylinder (radial {}, axial {}, tangential {})", yes(*radial), yes(*axial), yes(*tangential)),
        SupportKind::Moved { by } => format!("moved by {} mm", vec3(by)),
        SupportKind::CylinderMoved { radial, tangential, by } => format!("cylinder moved by {} mm (radial {}, tangential {})", vec3(by), yes(*radial), yes(*tangential)),
        SupportKind::Point { at, axes } => format!("point at {} mm holding {}", vec3(at), axes_words(axes)),
        SupportKind::PointMoved { at, axes, by } => format!("point at {} mm moved by {} mm holding {}", vec3(at), vec3(by), axes_words(axes)),
    }
}

/// The load kind in words, its values with their units (N, MPa, mm, N mm, mm/s²).
pub fn load_words(k: &LoadKind) -> String {
    match k {
        LoadKind::Force(f) => format!("force {} N", vec3(f)),
        LoadKind::Pressure(p) => format!("pressure {} MPa", plain(*p)),
        LoadKind::Bearing(f) => format!("bearing {} N", vec3(f)),
        LoadKind::Remote { force, at } => format!("force {} N acting at {} mm", vec3(force), vec3(at)),
        LoadKind::Moment(m) => format!("moment {} N mm", vec3(m)),
        LoadKind::Gravity(g) => format!("gravity {} mm/s²", vec3(g)),
        LoadKind::Temperature(t) => format!("a uniform temperature change of {} K", plain(*t)),
        LoadKind::Preload { force, .. } => format!("a bolt tightened to {} N along", plain(*force)),
    }
}

/// FEA-CONDUCTION (SR1736): a heat's kind in words, its values with their units.
pub fn heat_words(k: &HeatKind) -> String {
    match k {
        HeatKind::Held(t) => format!("kept at {} K", plain(*t)),
        HeatKind::Power(p) if *p < 0.0 => format!("{} W taken out, evenly", plain(-p)),
        HeatKind::Power(p) => format!("{} W put in, evenly", plain(*p)),
        HeatKind::Film { film, air } => format!("loses {} W/(m² K) to air at {} K", plain(*film), plain(*air)),
    }
}
