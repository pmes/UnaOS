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
use doc_core::{Doc, KindCheck, KindSolved, Limits, LoadKind, Progress, Solved, Stmt, StudyFault, StudyOut, SupportKind};
use alloc::boxed::Box;
use fea_core::{Check, PeakTrust};

use crate::math::Vec3;
use crate::model::Model;
use crate::raster::{self, Frame, rgba};
use crate::sketch::{FieldKey, field_char};
use crate::view::{Face, View};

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
pub const LOAD_KINDS: [&str; 6] = ["force", "pressure", "bearing", "remote", "moment", "gravity"];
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
    ("Left / Right", "on the study row: the other studies; on a yes / no value: toggle it"),
    ("Enter", "edit the row (pick its face again, type its numbers), choose, confirm, make the first study"),
    ("Delete / BackSpace", "remove the row (u brings it back)"),
    ("r", "run the study (one at a time; Esc stops it)"),
    ("v", "the deformed shape on / off (its scale is said in the legend)"),
    ("k / Shift+k", "check the peak on a coarser mesh / with a third level too"),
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
    pub step: usize,
    pub text: String,
    pub flag: usize,
    pub replaces: Option<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Support(SupportKind),
    Load(LoadKind),
    /// The study row: h, then the segments per quarter turn; FEA-KINDS (SR1495): the kind and its modes.
    Study { h: f64, quarter: Option<u32>, kind: Option<doc_core::StudyKind>, modes: Option<u32> },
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
    Checked(PeakTrust),
    /// FEA-KINDS (SR1495).
    Kind(Result<Box<KindSolved>, StudyFault>),
    KindChecked(KindCheck),
}

/// THE ONE RUN of a job: doc_core's `solve_study_watched` or `check_peak` with the face's `watch` (false stops it).
/// Pure of the screen: vug-view calls it on its worker thread, [`run_here`] on the caller's.
pub fn execute(job: &Job, watch: &mut dyn FnMut(&Progress) -> bool) -> Outcome {
    match &job.work {
        Work::Solve => Outcome::Solved(doc_core::solve_study_watched(&job.study, job.limits, job.tol, watch)),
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
            Stmt::Load { study: st, .. } if st == study => load.push(i),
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
        let Some(k) = bodies.iter().position(|b| *b == s.of) else { continue };
        let items = s.supports.iter().map(|(i, x)| (i, x.face())).chain(s.loads.iter().map(|(i, x)| (i, x.face())));
        for (item, r) in items {
            if let Some(r) = r {
                if let Ok(slot) = s.body.resolve_face(r) {
                    if let Some(f) = s.body.faces.get(slot as usize) {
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
    }
}

// ---- the rows ----

/// What a row is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKind {
    Empty,
    Study,
    Material,
    Support(usize),
    Load(usize),
    AddSupport,
    AddLoad,
}

/// One row: what it is, its words, and whether it carries a refusal.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub kind: RowKind,
    pub words: String,
    pub critical: bool,
}

fn face_note<X: Face>(view: &View<X>, id: &str) -> String {
    let Some(c) = cache(view) else { return String::new() };
    let Some(&(_, k, fid)) = c.faces.iter().find(|(s, _, _)| s == id) else { return String::new() };
    match face_info(view, k, fid) {
        Some((kind, area)) => format!(" ({kind}, {} mm²)", num(area)),
        None => String::new(),
    }
}

/// A body face's kind (`plane`, `cylinder`, ...) and its area (mm², the drawn tessellation's).
pub fn face_info<X: Face>(view: &View<X>, k: u32, fid: Id) -> Option<(String, f64)> {
    let body = view.design.body.as_ref()?;
    let b = body.breps.get(k as usize)?;
    let f = b.faces.iter().find(|f| f.id == fid)?;
    let kind = format!("{:?}", f.surface.kind()).to_lowercase();
    let (pos, idx) = (body.model.positions(), body.model.indices());
    let p = |i: u32| {
        let q = i as usize * 3;
        Vec3::new(pos[q], pos[q + 1], pos[q + 2])
    };
    let mut area = 0.0f64;
    for (t, &(kk, id)) in body.face_of.iter().enumerate() {
        if kk == k && id == fid {
            let (a, b2, c) = (p(idx[t * 3]), p(idx[t * 3 + 1]), p(idx[t * 3 + 2]));
            area += (b2 - a).cross(c - a).magnitude() as f64 * 0.5;
        }
    }
    Some((kind, area))
}

/// THE ROWS of the panel for the study shown (or the empty state).
pub fn rows<X: Face>(view: &View<X>) -> Vec<Row> {
    let doc = &view.design.journal.doc;
    let row = |kind, words: String, critical| Row { kind, words, critical };
    let Some((_, id, of, h, quarter)) = current(view) else {
        let words = match view.design.body.is_some() {
            true => "no study of the body yet: Enter makes one (it asks for the material first)".to_string(),
            false => "nothing to study: make a body first".to_string(),
        };
        return vec![row(RowKind::Empty, words, false)];
    };
    let n = studies(doc).len();
    let failed = |sid: &str| cache(view).and_then(|c| c.failures.iter().find(|(f, _)| f == sid).map(|(_, w)| w.clone()));
    let mut out = Vec::new();
    let curves = match quarter {
        Some(q) => format!("{q} segments per quarter turn of a curve"),
        None => "curves at the mesher's own count".to_string(),
    };
    let others = if n > 1 { format!(" ({} of {n}; Left / Right: the others)", view.study.at.min(n - 1) + 1) } else { String::new() };
    let study_fail = failed(&id);
    // FEA-KINDS (SR1495): the kind said after the body only when the study names one (a stress study's row as before).
    let kind = match studies(doc).get(view.study.at.min(n.saturating_sub(1))).map(|x| x.0).and_then(|i| doc.stmts.get(i)).map(|s| s.plain()) {
        Some(Stmt::Study { kind: Some(k), modes, .. }) => format!(" {};", doc_core::StudyKind::fea(Some(*k), *modes).words()),
        _ => String::new(),
    };
    out.push(row(RowKind::Study, format!("study {id} of {of}:{kind} element size h {} mm, {curves}{others}{}", plain(h), study_fail.as_ref().map(|w| format!(" ! {w}")).unwrap_or_default()), study_fail.is_some()));
    out.push(match material_of(doc, &of) {
        Some((_, mid, lib)) => row(RowKind::Material, format!("material {mid}: {}", material_line(&lib)), false),
        None => row(RowKind::Material, "material: none (Enter to choose)".into(), false),
    });
    let (sup, load) = items_of(doc, &id);
    for i in sup {
        if let Stmt::Support { id: sid, kind, face, .. } = doc.stmts[i].plain() {
            let on = face.as_ref().map(|f| format!(" on {f}{}", face_note(view, sid))).unwrap_or_default();
            let fail = failed(sid);
            out.push(row(RowKind::Support(i), format!("support {sid}: {}{on}{}", support_words(kind), fail.as_ref().map(|w| format!(" ! {w}")).unwrap_or_default()), fail.is_some()));
        }
    }
    for i in load {
        if let Stmt::Load { id: lid, kind, face, .. } = doc.stmts[i].plain() {
            let on = face.as_ref().map(|f| format!(" on {f}{}", face_note(view, lid))).unwrap_or_default();
            let fail = failed(lid);
            out.push(row(RowKind::Load(i), format!("load {lid}: {}{on}{}", load_words(kind), fail.as_ref().map(|w| format!(" ! {w}")).unwrap_or_default()), fail.is_some()));
        }
    }
    out.push(row(RowKind::AddSupport, "+ support".into(), false));
    out.push(row(RowKind::AddLoad, "+ load".into(), false));
    out
}

/// A library material in one line: its id, E, Poisson's ratio, yield and ultimate, each MPa, `recalled` where a figure
/// is not yet checked against its document.
pub fn material_line(lib: &str) -> String {
    let l = material_core::Library::builtin();
    let Ok(m) = l.get(lib) else { return format!("{lib} (not in the library)") };
    match &m.model {
        material_core::Model::Isotropic(i) => {
            // Each figure as its source publishes it, with the source's own unit (E in GPa, strengths in MPa).
            let fig = |v: &material_core::Sourced| {
                let u = v.unit().symbol();
                if u.is_empty() || u == "1" { plain(v.published()) } else { format!("{} {u}", plain(v.published())) }
            };
            let f = |s: &Option<material_core::Sourced>, name: &str| s.as_ref().map(|v| format!(", {name} {}", fig(v))).unwrap_or_default();
            let recalled = [&i.young, &i.yield_strength, &i.ultimate].iter().any(|s| s.as_ref().is_some_and(|v| v.is_recalled()));
            format!("{lib} (E {}{}{}{}{})", i.young.as_ref().map(fig).unwrap_or("none".into()), f(&i.poisson, "Poisson"), f(&i.yield_strength, "yield"), f(&i.ultimate, "ultimate"), if recalled { ", recalled" } else { "" })
        }
        _ => format!("{lib}"),
    }
}

// ---- drafts: the steps of each kind ----

/// The steps a statement of this kind is made in.
pub fn steps(w: &What) -> Vec<Step> {
    match w {
        What::Study { .. } => vec![
            Step::Number("element size h", "mm"),
            Step::Number("segments per quarter turn (0: the mesher's own)", ""),
            Step::Flags(&["natural frequencies", "buckling"]),
            Step::Number("modes (0: the default, 6 or 1)", ""),
        ],
        What::Support(k) => match k {
            SupportKind::Fixed | SupportKind::Roller => vec![Step::Face],
            SupportKind::Cylinder { .. } => vec![Step::Face, Step::Flags(&["radial", "axial", "tangential"])],
            SupportKind::Moved { .. } => vec![Step::Face, Step::Vector("moved by", "mm")],
            SupportKind::CylinderMoved { .. } => vec![Step::Face, Step::Flags(&["radial", "tangential"]), Step::Vector("moved by", "mm")],
            SupportKind::Point { .. } => vec![Step::Point, Step::Flags(&["x", "y", "z"])],
            SupportKind::PointMoved { .. } => vec![Step::Point, Step::Flags(&["x", "y", "z"]), Step::Vector("moved by", "mm")],
        },
        What::Load(k) => match k {
            LoadKind::Force(_) => vec![Step::Face, Step::Vector("force", "N")],
            LoadKind::Pressure(_) => vec![Step::Face, Step::Number("pressure (into the body)", "MPa")],
            LoadKind::Bearing(_) => vec![Step::Face, Step::Vector("bearing force", "N")],
            LoadKind::Remote { .. } => vec![Step::Face, Step::Vector("force", "N"), Step::Point],
            LoadKind::Moment(_) => vec![Step::Face, Step::Vector("moment", "N mm")],
            LoadKind::Gravity(_) => vec![Step::Vector("gravity", "mm/s²")],
        },
    }
}

fn kind_default(choice: Choice, i: usize) -> What {
    match choice {
        Choice::Support => What::Support(match SUPPORT_KINDS[i] {
            "fixed" => SupportKind::Fixed,
            "roller" => SupportKind::Roller,
            "cylinder" => SupportKind::Cylinder { radial: true, axial: false, tangential: false },
            "moved" => SupportKind::Moved { by: [0.0; 3] },
            "cylinder-moved" => SupportKind::CylinderMoved { radial: true, tangential: false, by: [0.0; 3] },
            "point" => SupportKind::Point { at: [0.0; 3], axes: [true; 3] },
            _ => SupportKind::PointMoved { at: [0.0; 3], axes: [true; 3], by: [0.0; 3] },
        }),
        _ => What::Load(match LOAD_KINDS[i] {
            "force" => LoadKind::Force([0.0, 0.0, -100.0]),
            "pressure" => LoadKind::Pressure(1.0),
            "bearing" => LoadKind::Bearing([100.0, 0.0, 0.0]),
            "remote" => LoadKind::Remote { force: [0.0, 0.0, -100.0], at: [0.0; 3] },
            "moment" => LoadKind::Moment([0.0, 0.0, 1000.0]),
            _ => LoadKind::Gravity([0.0, 0.0, -9810.0]),
        }),
    }
}

fn flags_of(w: &What) -> Vec<bool> {
    match w {
        What::Support(SupportKind::Cylinder { radial, axial, tangential }) => vec![*radial, *axial, *tangential],
        What::Support(SupportKind::CylinderMoved { radial, tangential, .. }) => vec![*radial, *tangential],
        What::Support(SupportKind::Point { axes, .. }) | What::Support(SupportKind::PointMoved { axes, .. }) => axes.to_vec(),
        What::Study { kind, .. } => vec![*kind == Some(doc_core::StudyKind::Modal), *kind == Some(doc_core::StudyKind::Buckling)],
        _ => Vec::new(),
    }
}

fn set_flag(w: &mut What, i: usize) {
    match w {
        What::Support(SupportKind::Cylinder { radial, axial, tangential }) => {
            let f = [radial, axial, tangential];
            if let Some(b) = f.into_iter().nth(i) {
                *b = !*b;
            }
        }
        What::Support(SupportKind::CylinderMoved { radial, tangential, .. }) => {
            let f = [radial, tangential];
            if let Some(b) = f.into_iter().nth(i) {
                *b = !*b;
            }
        }
        What::Support(SupportKind::Point { axes, .. }) | What::Support(SupportKind::PointMoved { axes, .. }) => {
            if let Some(b) = axes.get_mut(i) {
                *b = !*b;
            }
        }
        // FEA-KINDS (SR1495): one kind at a most (neither: the static stress); a static study has no modes.
        What::Study { kind, modes, .. } => {
            let k = if i == 0 { doc_core::StudyKind::Modal } else { doc_core::StudyKind::Buckling };
            *kind = if *kind == Some(k) { None } else { Some(k) };
            if kind.is_none() {
                *modes = None;
            }
        }
        _ => {}
    }
}

/// The value a typed step starts from, as text.
fn value_text(w: &What, step: Step) -> String {
    let v = |a: &[f64; 3]| format!("{} {} {}", plain(a[0]), plain(a[1]), plain(a[2]));
    match (w, step) {
        (What::Study { h, .. }, Step::Number(n, _)) if n.starts_with("element") => plain(*h),
        (What::Study { modes, .. }, Step::Number(n, _)) if n.starts_with("modes") => modes.map(|m| format!("{m}")).unwrap_or("0".into()),
        (What::Study { quarter, .. }, Step::Number(..)) => quarter.map(|q| format!("{q}")).unwrap_or("0".into()),
        (What::Support(SupportKind::Moved { by } | SupportKind::CylinderMoved { by, .. } | SupportKind::PointMoved { by, .. }), Step::Vector(..)) => v(by),
        (What::Load(LoadKind::Force(f) | LoadKind::Bearing(f) | LoadKind::Moment(f) | LoadKind::Gravity(f)), Step::Vector(..)) => v(f),
        (What::Load(LoadKind::Remote { force, .. }), Step::Vector(..)) => v(force),
        (What::Load(LoadKind::Pressure(p)), Step::Number(..)) => plain(*p),
        _ => String::new(),
    }
}

fn parse_numbers(t: &str) -> Vec<f64> {
    t.split(|c: char| c == ' ' || c == ',').filter(|s| !s.is_empty()).map(|s| s.parse::<f64>().unwrap_or(f64::NAN)).collect()
}

/// Apply a typed value to its step; Err names what is wrong.
fn apply_value(w: &mut What, step: Step, text: &str) -> Result<(), String> {
    let n = parse_numbers(text);
    match step {
        Step::Vector(name, unit) => {
            if n.len() != 3 || n.iter().any(|x| !x.is_finite()) {
                return Err(format!("{name}: type three numbers ({unit}), e.g. 0 -100 0"));
            }
            let a = [n[0], n[1], n[2]];
            match w {
                What::Support(SupportKind::Moved { by } | SupportKind::CylinderMoved { by, .. } | SupportKind::PointMoved { by, .. }) => *by = a,
                What::Load(LoadKind::Force(f) | LoadKind::Bearing(f) | LoadKind::Moment(f) | LoadKind::Gravity(f)) => *f = a,
                What::Load(LoadKind::Remote { force, .. }) => *force = a,
                _ => {}
            }
        }
        Step::Number(name, unit) => {
            if n.len() != 1 || !n[0].is_finite() {
                return Err(format!("{name}: type one number{}", if unit.is_empty() { String::new() } else { format!(" ({unit})") }));
            }
            match w {
                What::Study { h, .. } if name.starts_with("element") => {
                    if !(n[0] > 0.0) {
                        return Err("element size h: a size above 0 mm".into());
                    }
                    *h = n[0];
                }
                What::Study { kind, modes, .. } if name.starts_with("modes") => {
                    if n[0] < 0.0 || n[0] != libm::floor(n[0]) || n[0] > fea_core::MODES_MAX as f64 {
                        return Err(format!("modes: a whole number from 1 to {} (0: the default)", fea_core::MODES_MAX));
                    }
                    if kind.is_none() && n[0] > 0.0 {
                        return Err("modes: choose natural frequencies or buckling first (a stress study has no modes)".into());
                    }
                    *modes = if n[0] == 0.0 { None } else { Some(n[0] as u32) };
                }
                What::Study { quarter, .. } => {
                    if n[0] < 0.0 || n[0] != libm::floor(n[0]) {
                        return Err("segments per quarter turn: a whole number (0: the mesher's own)".into());
                    }
                    *quarter = if n[0] == 0.0 { None } else { Some(n[0] as u32) };
                }
                What::Load(LoadKind::Pressure(p)) => *p = n[0],
                _ => {}
            }
        }
        _ => {}
    }
    Ok(())
}

fn set_point(w: &mut What, p: [f64; 3]) {
    match w {
        What::Support(SupportKind::Point { at, .. } | SupportKind::PointMoved { at, .. }) => *at = p,
        What::Load(LoadKind::Remote { at, .. }) => *at = p,
        _ => {}
    }
}

/// The prompt a draft's step shows in the status row.
pub fn prompt(d: &Draft) -> String {
    let st = steps(&d.what);
    let Some(step) = st.get(d.step) else { return String::new() };
    let keep = if d.replaces.is_some() { " (Enter keeps it)" } else { "" };
    match step {
        Step::Face => format!("click a face for the {}{keep}; Esc cancels", draft_name(&d.what)),
        Step::Point => format!("click the point for the {} (it snaps to a corner or an edge's middle within {} px){keep}; Esc cancels", draft_name(&d.what), SNAP_PX as u32),
        Step::Flags(names) => {
            let f = flags_of(&d.what);
            let parts: Vec<String> = names.iter().enumerate().map(|(i, n)| format!("{}{n} {}", if i == d.flag { "> " } else { "" }, yes(f.get(i).copied().unwrap_or(false)))).collect();
            format!("{}: Up / Down choose, Left / Right toggle, Enter next", parts.join(", "))
        }
        Step::Vector(name, unit) => format!("{name} ({unit}, three numbers): {}_ ; Enter next, Esc cancels", d.text),
        Step::Number(name, unit) => format!("{name}{}: {}_ ; Enter next, Esc cancels", if unit.is_empty() { String::new() } else { format!(" ({unit})") }, d.text),
    }
}

fn draft_name(w: &What) -> String {
    match w {
        What::Support(k) => format!("{} support", k.word()),
        What::Load(k) => format!("{} load", k.key()),
        What::Study { .. } => "study".into(),
    }
}

// ---- committing ----

/// Make `stmts` the document through the journal (one snapshot: `u` undoes it); the text is written and read back,
/// so every statement carries its line and doc_core's reader judges it (its refusal is the words).
fn commit<X: Face>(view: &mut View<X>, stmts: Vec<Stmt>) -> Result<(), String> {
    let tol = view.design.journal.doc.tol;
    let text = doc_core::write(&Doc { tol, stmts, lines: Vec::new() });
    let doc = doc_core::read(&text).map_err(|r| r.to_string())?;
    let r = view.design.journal.adopt(doc)?;
    view.design.face = r.face;
    view.design.body = r.body;
    view.design.pull = None;
    view.design.refusal = None;
    refresh(view);
    Ok(())
}

fn finish_draft<X: Face>(view: &mut View<X>, d: Draft) -> bool {
    let doc = view.design.journal.doc.clone();
    if let What::Study { .. } = d.what {
        return finish_study(view, d);
    }
    let Some((_, sid, _, _, _)) = current(view) else { return false };
    let mut stmts = doc.stmts.clone();
    let stmt = match &d.what {
        What::Support(k) => {
            let id = d.replaces.and_then(|i| doc.stmts.get(i)).and_then(|s| s.id().map(String::from)).unwrap_or_else(|| fresh_id(&doc, "support"));
            Stmt::Support { id, study: sid.clone(), kind: k.clone(), face: if k.on_face() { d.face.clone() } else { None } }
        }
        What::Load(k) => {
            let id = d.replaces.and_then(|i| doc.stmts.get(i)).and_then(|s| s.id().map(String::from)).unwrap_or_else(|| fresh_id(&doc, "load"));
            Stmt::Load { id, study: sid.clone(), kind: k.clone(), face: if matches!(k, LoadKind::Gravity(_)) { None } else { d.face.clone() } }
        }
        What::Study { .. } => return false,
    };
    match d.replaces {
        Some(i) if i < stmts.len() => stmts[i] = stmt,
        _ => stmts.push(stmt),
    }
    let r = commit(view, stmts);
    after_commit(view, r)
}

fn finish_study<X: Face>(view: &mut View<X>, d: Draft) -> bool {
    let What::Study { h, quarter, kind, modes } = d.what else { return false };
    let doc = view.design.journal.doc.clone();
    let mut stmts = doc.stmts.clone();
    match d.replaces {
        Some(i) => {
            if let Some(Stmt::Study { id, of, elements, budget, .. }) = doc.stmts.get(i).map(|s| s.plain().clone()) {
                stmts[i] = Stmt::Study { id, of, h, elements, budget, quarter, kind, modes };
            }
        }
        None => return false,
    }
    let r = commit(view, stmts);
    after_commit(view, r)
}

fn after_commit<X: Face>(view: &mut View<X>, r: Result<(), String>) -> bool {
    view.study.mode = Mode::Rows;
    view.study.hover_face = None;
    view.study.status = r.err().map(|e| (format!("not changed: {e}"), true));
    true
}

/// The first study of the body: the chosen material (when the body has none) and `study t<n> of <body> h=<h>`, with h
/// the body's smallest extent / 2, at most its diagonal / 20, on a 1-2-5 step, and 4 segments per quarter turn when
/// it has a curved face; ONE snapshot.
fn make_study<X: Face>(view: &mut View<X>, lib: Option<&str>) -> bool {
    let doc = view.design.journal.doc.clone();
    refresh(view);
    let Some(body) = cache(view).and_then(|c| c.bodies.first().cloned()) else {
        view.study.status = Some(("nothing to study: make a body first".into(), true));
        return true;
    };
    let mut stmts = doc.stmts.clone();
    if material_of(&doc, &body).is_none() {
        let Some(lib) = lib else {
            view.study.mode = Mode::Choose { what: Choice::Material, at: 0 };
            return true;
        };
        stmts.push(Stmt::Material { id: fresh_id(&doc, "m"), of: body.clone(), lib: lib.into() });
    }
    let (h, curved) = match view.design.body.as_ref() {
        Some(b) => {
            let (lo, hi) = b.model.bounds();
            let ext: Vec<f64> = (0..3).map(|i| (hi[i] - lo[i]) as f64).collect();
            let diag = libm::sqrt(ext.iter().map(|e| e * e).sum());
            let small = ext.iter().cloned().fold(f64::INFINITY, f64::min);
            let curved = b.breps.iter().any(|br| br.faces.iter().any(|f| !matches!(f.surface.kind(), brep_core::SurfaceKind::Plane)));
            (step125((small / 2.0).min(diag / 20.0)), curved)
        }
        None => (5.0, false),
    };
    stmts.push(Stmt::Study { id: fresh_id(&doc, "t"), of: body, h, elements: None, budget: None, quarter: curved.then_some(4), kind: None, modes: None });
    let r = commit(view, stmts);
    view.study.at = studies(&view.design.journal.doc).len().saturating_sub(1);
    view.study.row = 0;
    after_commit(view, r)
}

/// The largest 1, 2 or 5 times a power of ten not above `x` (x > 0).
pub fn step125(x: f64) -> f64 {
    if !(x > 0.0) {
        return 1.0;
    }
    let e = libm::floor(libm::log10(x));
    let p = libm::pow(10.0, e);
    let m = x / p;
    p * if m >= 5.0 { 5.0 } else if m >= 2.0 { 2.0 } else { 1.0 }
}

// ---- keys ----

/// The screen yields to a sketch, a pull, an open field edit, the edge tool and Save As (MEASURE C4).
fn yields<X: Face>(view: &View<X>) -> bool {
    let d = &view.design;
    d.face.is_some() || d.pull.is_some() || d.journal.edit.is_some() || d.journal.save_as.is_some() || view.fillet.is_some()
}

/// THE STUDY'S KEYS (view.rs `View::key` asks first, after an open edit and the edge tool): None when the key is not
/// the screen's (it passes to the base keys).
pub fn key<X: Face>(view: &mut View<X>, k: &str) -> Option<bool> {
    if yields(view) {
        return None;
    }
    if !view.study.open {
        if k == "x" {
            view.study.open = true;
            view.study.mode = Mode::Rows;
            refresh(view);
            frame_now(view);
            return Some(true);
        }
        return None;
    }
    refresh(view);
    let fk = FieldKey::of(k);
    match view.study.mode.clone() {
        Mode::Choose { what, at } => Some(choose_key(view, what, at, k, fk)),
        Mode::Draft(d) => Some(draft_key(view, d, k, fk)),
        Mode::Rows => rows_key(view, k, fk),
    }
}

fn choose_key<X: Face>(view: &mut View<X>, what: Choice, at: usize, k: &str, fk: Option<FieldKey>) -> bool {
    let n = match what {
        Choice::Material => material_core::Library::builtin().len(),
        Choice::Support => SUPPORT_KINDS.len(),
        Choice::Load => LOAD_KINDS.len(),
    };
    match fk {
        Some(FieldKey::Up) => view.study.mode = Mode::Choose { what, at: (at + n - 1) % n },
        Some(FieldKey::Down) => view.study.mode = Mode::Choose { what, at: (at + 1) % n },
        Some(FieldKey::Escape) => view.study.mode = Mode::Rows,
        Some(FieldKey::Enter) => match what {
            Choice::Material => {
                let lib = material_core::Library::builtin().iter().nth(at).map(|m| m.id.to_string()).unwrap_or_default();
                view.study.mode = Mode::Rows;
                if current(view).is_none() {
                    return make_study(view, Some(&lib));
                }
                let doc = view.design.journal.doc.clone();
                let Some((_, _, of, _, _)) = current(view) else { return true };
                let mut stmts = doc.stmts.clone();
                match material_of(&doc, &of) {
                    Some((i, id, _)) => stmts[i] = Stmt::Material { id, of, lib },
                    None => stmts.push(Stmt::Material { id: fresh_id(&doc, "m"), of, lib }),
                }
                let r = commit(view, stmts);
                return after_commit(view, r);
            }
            c => {
                let what = kind_default(c, at);
                view.study.mode = Mode::Draft(Draft { what, face: None, step: 0, text: String::new(), flag: 0, replaces: None });
                enter_step(view);
            }
        },
        _ if k == "Tab" => view.study.mode = Mode::Choose { what, at: (at + 1) % n },
        _ => return false,
    }
    true
}

/// Prepare the step the draft is on (a typed step starts from its value).
fn enter_step<X: Face>(view: &mut View<X>) {
    if let Mode::Draft(d) = &mut view.study.mode {
        let st = steps(&d.what);
        if let Some(s) = st.get(d.step) {
            d.text = value_text(&d.what, *s);
            d.flag = 0;
        }
    }
}

/// Move the draft to its next step, or finish it.
fn next_step<X: Face>(view: &mut View<X>) -> bool {
    let Mode::Draft(mut d) = view.study.mode.clone() else { return false };
    d.step += 1;
    if d.step >= steps(&d.what).len() {
        return finish_draft(view, d);
    }
    view.study.mode = Mode::Draft(d);
    enter_step(view);
    true
}

fn draft_key<X: Face>(view: &mut View<X>, mut d: Draft, k: &str, fk: Option<FieldKey>) -> bool {
    if fk == Some(FieldKey::Escape) {
        view.study.mode = Mode::Rows;
        view.study.hover_face = None;
        return true;
    }
    let st = steps(&d.what);
    let Some(step) = st.get(d.step).copied() else { return false };
    match step {
        Step::Face | Step::Point => {
            if fk == Some(FieldKey::Enter) && d.replaces.is_some() {
                return next_step(view);
            }
            false
        }
        Step::Flags(names) => {
            match fk {
                Some(FieldKey::Up) => d.flag = (d.flag + names.len() - 1) % names.len(),
                Some(FieldKey::Down) => d.flag = (d.flag + 1) % names.len(),
                Some(FieldKey::Left) | Some(FieldKey::Right) => set_flag(&mut d.what, d.flag),
                Some(FieldKey::Enter) => {
                    view.study.mode = Mode::Draft(d);
                    return next_step(view);
                }
                _ => return false,
            }
            view.study.mode = Mode::Draft(d);
            true
        }
        Step::Vector(..) | Step::Number(..) => {
            match (fk, field_char(k)) {
                (Some(FieldKey::Enter), _) => match apply_value(&mut d.what, step, &d.text.clone()) {
                    Ok(()) => {
                        view.study.status = None;
                        view.study.mode = Mode::Draft(d);
                        return next_step(view);
                    }
                    Err(e) => view.study.status = Some((e, true)),
                },
                (Some(FieldKey::Backspace), _) => {
                    d.text.pop();
                }
                (None, Some(c)) if c.is_ascii_digit() || matches!(c, '.' | '-' | ' ' | 'e' | 'E' | '+') => d.text.push(c),
                _ => return false,
            }
            view.study.mode = Mode::Draft(d);
            true
        }
    }
}

fn rows_key<X: Face>(view: &mut View<X>, k: &str, fk: Option<FieldKey>) -> Option<bool> {
    let rs = rows(view);
    let r = view.study.row.min(rs.len().saturating_sub(1));
    let kind = rs.get(r).map(|x| x.kind).unwrap_or(RowKind::Empty);
    match (k, fk) {
        ("x", _) => {
            close(view);
            Some(true)
        }
        (_, Some(FieldKey::Escape)) => {
            if view.study.running.is_some() {
                stop(view);
            } else if view.study.pinned.is_some() {
                view.study.pinned = None;
            } else {
                close(view);
            }
            Some(true)
        }
        (_, Some(FieldKey::Up)) => {
            view.study.row = r.saturating_sub(1);
            Some(true)
        }
        (_, Some(FieldKey::Down)) => {
            view.study.row = (r + 1).min(rs.len().saturating_sub(1));
            Some(true)
        }
        (_, Some(FieldKey::Left)) | (_, Some(FieldKey::Right)) if kind == RowKind::Study => {
            let n = studies(&view.design.journal.doc).len();
            if n > 1 {
                let right = fk == Some(FieldKey::Right);
                view.study.at = if right { (view.study.at + 1) % n } else { (view.study.at + n - 1) % n };
                view.study.pinned = None;
                view.study.hover = None;
            }
            Some(true)
        }
        (_, Some(FieldKey::Enter)) => Some(enter_row(view, kind)),
        (_, Some(FieldKey::Delete)) | (_, Some(FieldKey::Backspace)) => Some(remove_row(view, kind)),
        ("r", _) => Some(run(view, None)),
        ("k", _) => Some(run(view, Some(false))),
        ("K", _) => Some(run(view, Some(true))),
        ("v", _) => Some(toggle_deformed(view)),
        // FEA-KINDS (SR1495): the previous / next mode of a natural-frequency or buckling result.
        ("[", _) | ("]", _) if kind_current(view) => {
            let (at, n) = view.study.kind.as_ref().map_or((0, 0), |k| (k.at, k.solved.answer.count()));
            if n > 0 {
                let next = if k == "]" { (at + 1) % n } else { (at + n - 1) % n };
                set_mode(view, next);
                view.study.page = 0;
            }
            Some(true)
        }
        ("Page_Down", _) if is_current(view) || kind_current(view) => {
            view.study.page += 1;
            Some(true)
        }
        ("Page_Up", _) if is_current(view) || kind_current(view) => {
            view.study.page = view.study.page.saturating_sub(1);
            Some(true)
        }
        _ => None,
    }
}

fn enter_row<X: Face>(view: &mut View<X>, kind: RowKind) -> bool {
    let doc = view.design.journal.doc.clone();
    match kind {
        RowKind::Empty => make_study(view, None),
        RowKind::Study => {
            let Some((i, _, _, h, quarter)) = current(view) else { return false };
            let (kind, modes) = match doc.stmts.get(i).map(|s| s.plain()) {
                Some(Stmt::Study { kind, modes, .. }) => (*kind, *modes),
                _ => (None, None),
            };
            view.study.mode = Mode::Draft(Draft { what: What::Study { h, quarter, kind, modes }, face: None, step: 0, text: String::new(), flag: 0, replaces: Some(i) });
            enter_step(view);
            true
        }
        RowKind::Material => {
            let at = current(view).and_then(|(_, _, of, _, _)| material_of(&doc, &of)).and_then(|(_, _, lib)| material_core::Library::builtin().iter().position(|m| m.id == lib)).unwrap_or(0);
            view.study.mode = Mode::Choose { what: Choice::Material, at };
            true
        }
        RowKind::AddSupport => {
            view.study.mode = Mode::Choose { what: Choice::Support, at: 0 };
            true
        }
        RowKind::AddLoad => {
            view.study.mode = Mode::Choose { what: Choice::Load, at: 0 };
            true
        }
        RowKind::Support(i) | RowKind::Load(i) => {
            let (what, face) = match doc.stmts[i].plain() {
                Stmt::Support { kind, face, .. } => (What::Support(kind.clone()), face.clone()),
                Stmt::Load { kind, face, .. } => (What::Load(kind.clone()), face.clone()),
                _ => return false,
            };
            view.study.mode = Mode::Draft(Draft { what, face, step: 0, text: String::new(), flag: 0, replaces: Some(i) });
            enter_step(view);
            true
        }
    }
}

fn remove_row<X: Face>(view: &mut View<X>, kind: RowKind) -> bool {
    let i = match kind {
        RowKind::Support(i) | RowKind::Load(i) => i,
        RowKind::Study => match current(view) {
            Some((i, ..)) => i,
            None => return false,
        },
        _ => return false,
    };
    match view.design.journal.delete(i) {
        Ok(r) => {
            view.design.face = r.face;
            view.design.body = r.body;
            view.study.status = None;
            refresh(view);
            let n = rows(view).len();
            view.study.row = view.study.row.min(n.saturating_sub(1));
        }
        Err(e) => view.study.status = Some((format!("not removed: {e}"), true)),
    }
    true
}

fn close<X: Face>(view: &mut View<X>) {
    if view.study.running.is_some() {
        stop(view);
    }
    view.study.open = false;
    view.study.mode = Mode::Rows;
    view.study.hover = None;
    view.study.hover_face = None;
}

fn stop<X: Face>(view: &mut View<X>) {
    if let Some(r) = &mut view.study.running {
        r.stopping = true;
        r.words = format!("stopping ({})", r.words);
    }
}

fn toggle_deformed<X: Face>(view: &mut View<X>) -> bool {
    if kind_current(view) && !view.study.kind.as_ref().is_some_and(|k| k.solved.answer.draws()) {
        view.study.status = Some(("no shape to draw: this result is said in words only".into(), false));
        return true;
    }
    if kind_current(view) {
        view.study.deformed = !view.study.deformed;
        let at = view.study.kind.as_ref().map_or(0, |k| k.at);
        set_mode(view, at);
        return true;
    }
    if !is_current(view) {
        view.study.status = Some(("no current result to deform: r runs the study".into(), false));
        return true;
    }
    view.study.deformed = !view.study.deformed;
    if view.study.deformed {
        if let Some(s) = &mut view.study.shown {
            if s.deformed.is_none() {
                s.deformed = deformed_model(&s.solved, s.scale).ok().map(Arc::new);
            }
        }
    }
    true
}

// ---- running ----

/// `r` (check None), `k` / `K` (check Some(third)): leave the job, or say why not.
fn run<X: Face>(view: &mut View<X>, check: Option<bool>) -> bool {
    if view.study.running.is_some() {
        view.study.status = Some(("a study is already running: Esc stops it, then r runs again".into(), true));
        return true;
    }
    let Some((_, id, of, _, _)) = current(view) else {
        view.study.status = Some(("nothing to run: Enter makes a study".into(), true));
        return true;
    };
    refresh(view);
    let text = text_of(view);
    let Some(c) = cache(view) else { return false };
    let Some(study) = c.studies.iter().find(|s| s.id == id).cloned() else {
        let doc = &view.design.journal.doc;
        let (sup, load) = items_of(doc, &id);
        let mut ids: Vec<String> = vec![id.clone()];
        ids.extend(sup.iter().chain(load.iter()).filter_map(|&i| doc.stmts[i].id().map(String::from)));
        if let Some((_, m, _)) = material_of(doc, &of) {
            ids.push(m);
        }
        let why = c.failures.iter().find(|(f, _)| ids.contains(f)).map(|(_, w)| w.clone()).unwrap_or_else(|| format!("study {id} did not replay"));
        view.study.status = Some((format!("cannot run: {why}"), true));
        return true;
    };
    let kinded = study.kind != fea_core::Kind::Static;
    let work = match (check, kinded) {
        (None, false) => Work::Solve,
        (None, true) => Work::SolveKind,
        (Some(third), true) => {
            let Some(k) = view.study.kind.as_ref().filter(|_| kind_current(view)) else {
                view.study.status = Some(("no current result to check: r runs the study first".into(), true));
                return true;
            };
            Work::CheckKind { solved: Box::new(k.solved.clone()), third }
        }
        (Some(third), false) => {
            let Some(s) = view.study.shown.as_ref().filter(|_| is_current(view)) else {
                view.study.status = Some(("no current result to check: r runs the study first".into(), true));
                return true;
            };
            Work::Check { solved: s.solved.clone(), third }
        }
    };
    let words = match work {
        Work::Solve | Work::SolveKind => "starting".to_string(),
        Work::Check { .. } => "checking the peak on a coarser mesh".to_string(),
        Work::CheckKind { .. } => "checking on a coarser mesh".to_string(),
    };
    view.study.job = Some(Job { id: id.clone(), text, tol: view.design.journal.doc.tol, limits: view.study.limits, study, work });
    view.study.running = Some(Running { id, words, fraction: 0.0, stopping: false });
    view.study.status = None;
    view.study.pinned = None;
    true
}

impl Screen {
    /// The job the screen left, taken by the face that runs it (one at a time: none is left while one runs).
    pub fn take_job(&mut self) -> Option<Job> {
        self.job.take()
    }
    /// The person asked the running job to stop (Escape, `x`): the face's watch answers false from now on.
    pub fn wants_stop(&self) -> bool {
        self.running.as_ref().is_some_and(|r| r.stopping)
    }
    /// One [`Progress`] of the running job: its words verbatim and the whole study's fraction.
    pub fn progress(&mut self, p: &Progress) {
        if let Some(r) = &mut self.running {
            if !r.stopping {
                r.words = p.words.clone();
            }
            r.fraction = p.fraction;
        }
    }
}

/// The face hands back what the job gave and the seconds it measured: a result is shown (the camera framed on it), a
/// refusal said in the cores' words with what to change, a checked peak put on the shown result.
pub fn finish<X: Face>(view: &mut View<X>, job: &Job, out: Outcome, secs: f64) {
    view.study.running = None;
    match out {
        Outcome::Solved(Ok(solved)) => match shown_of(job.id.clone(), job.text.clone(), solved, secs) {
            Ok(s) => {
                view.study.shown = Some(s);
                view.study.deformed = false;
                view.study.page = 0;
                view.study.status = None;
                view.study.pinned = None;
                view.study.hover = None;
                frame_now(view);
            }
            Err(e) => view.study.status = Some((format!("the result could not be drawn: {e}"), true)),
        },
        Outcome::Solved(Err(f)) => view.study.status = Some((refusal_words(&f), !matches!(f, StudyFault::Stopped { .. }))),
        Outcome::Checked(pt) => {
            if let Some(s) = &mut view.study.shown {
                if s.id == job.id {
                    s.solved.peak = pt;
                }
            }
        }
        Outcome::Kind(Ok(solved)) => match kind_of_shown(job.id.clone(), job.text.clone(), *solved, secs) {
            Ok(k) => {
                view.study.kind = Some(k);
                view.study.deformed = true;
                view.study.page = 0;
                view.study.status = None;
                view.study.pinned = None;
                view.study.hover = None;
                set_mode(view, 0);
                frame_now(view);
            }
            Err(e) => view.study.status = Some((format!("the result could not be drawn: {e}"), true)),
        },
        Outcome::Kind(Err(f)) => view.study.status = Some((refusal_words(&f), !matches!(f, StudyFault::Stopped { .. }))),
        Outcome::KindChecked(c) => {
            if let Some(k) = &mut view.study.kind {
                if k.id == job.id {
                    k.solved.check = c;
                }
            }
        }
    }
}

/// A refusal as the person reads it: the cores' own words, a lead, and what to change.
pub fn refusal_words(f: &StudyFault) -> String {
    match f {
        StudyFault::Stopped { .. } => format!("{f}"),
        StudyFault::TooLarge { .. } => format!("cannot run: {f} (Enter on the study row edits h)"),
        StudyFault::Fea { error: fea_core::FeaError::Unconstrained { .. }, .. } => format!("cannot run: {f}; add a support (fixed holds a face completely)"),
        StudyFault::Fea { error: fea_core::FeaError::NoLoad, .. } => format!("cannot run: {f}; add a load"),
        _ => format!("cannot run: {f}"),
    }
}

/// THE SYNCHRONOUS ROAD (the headless witness, the tests, a single-threaded face): take the job, [`execute`] it on this
/// thread with `watch` (asked after the screen took each progress; false stops), [`finish`] it with `secs()`.
pub fn run_here<X: Face>(view: &mut View<X>, secs: &mut dyn FnMut() -> f64, watch: &mut dyn FnMut(&Progress) -> bool) -> bool {
    let Some(job) = view.study.take_job() else { return false };
    let t0 = secs();
    let screen = &mut view.study;
    let out = execute(&job, &mut |p| {
        screen.progress(p);
        watch(p) && !screen.wants_stop()
    });
    let dt = secs() - t0;
    finish(view, &job, out, dt);
    true
}

// ---- the result ----

/// The nodes of the elements holding `node` (the singular zone: fea_core's "within one element" of the peak node).
pub fn zone(solved: &Solved) -> Vec<bool> {
    let m = solved.mesh.mesh();
    let mut z = vec![false; m.nodes.len()];
    let n = solved.result.worst.node as u32;
    for t in m.tets.iter().filter(|t| t.contains(&n)) {
        for &k in t {
            if let Some(b) = z.get_mut(k as usize) {
                *b = true;
            }
        }
    }
    z
}

/// A result made showable: its surface, each node's colour ([`ramp`] of (value − lo) / (top − lo), the zone at the top
/// colour), the range, the deformed scale.
pub fn shown_of(id: String, text: String, solved: Solved, secs: f64) -> Result<Shown, String> {
    let m = solved.mesh.mesh();
    let mut tris: Vec<[u32; 3]> = Vec::new();
    let mut tri_face = Vec::new();
    for b in &m.boundary {
        let n = b.nodes;
        for t in [[n[0], n[3], n[5]], [n[3], n[1], n[4]], [n[5], n[4], n[2]], [n[3], n[4], n[5]]] {
            tris.push(t);
            tri_face.push(b.face);
        }
    }
    let pos: Vec<[f64; 3]> = m.nodes.iter().map(|p| [p.x, p.y, p.z]).collect();
    let surface = Arc::new(Model::from_triangles(&pos, &tris)?);
    let vm = &solved.result.nodal_von_mises;
    let singular = solved.peak.singular.is_some();
    let z = if singular { zone(&solved) } else { vec![false; m.nodes.len()] };
    let lo = vm.iter().cloned().fold(f64::INFINITY, f64::min);
    let top = if singular { vm.iter().zip(&z).filter(|(_, inz)| !**inz).map(|(v, _)| *v).fold(f64::NEG_INFINITY, f64::max) } else { solved.result.worst.von_mises };
    let span = (top - lo).max(f64::MIN_POSITIVE);
    let colours = (0..m.nodes.len()).map(|i| if z[i] { ramp(1.0) } else { ramp((vm.get(i).copied().unwrap_or(lo) - lo) / span) }).collect();
    let scale = deformed_scale(&solved);
    Ok(Shown { id, text, solved, secs, surface, deformed: None, tri_face, colours, zone: z, lo, top, singular, scale })
}

/// The deformed shape's scale: the 1-2-5 number nearest below 5 % of the bounding diagonal over the largest
/// displacement (1 when nothing moves).
pub fn deformed_scale(solved: &Solved) -> f64 {
    let m = solved.mesh.mesh();
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in &m.nodes {
        for (k, v) in [p.x, p.y, p.z].into_iter().enumerate() {
            lo[k] = lo[k].min(v);
            hi[k] = hi[k].max(v);
        }
    }
    let diag = libm::sqrt((0..3).map(|k| (hi[k] - lo[k]) * (hi[k] - lo[k])).sum());
    let u = solved.result.peak_displacement.value;
    if !(u > 0.0) { 1.0 } else { step125(0.05 * diag / u).max(1.0) }
}

fn deformed_model(solved: &Solved, scale: f64) -> Result<Model, String> {
    let m = solved.mesh.mesh();
    let u = &solved.result.displacement;
    let pos: Vec<[f64; 3]> = m.nodes.iter().enumerate().map(|(i, p)| {
        let d = u.get(i).copied().unwrap_or(geom_core::Vec3::new(0.0, 0.0, 0.0));
        [p.x + d.x * scale, p.y + d.y * scale, p.z + d.z * scale]
    }).collect();
    let mut tris = Vec::new();
    for b in &m.boundary {
        let n = b.nodes;
        tris.extend([[n[0], n[3], n[5]], [n[3], n[1], n[4]], [n[5], n[4], n[2]], [n[3], n[4], n[5]]]);
    }
    Model::from_triangles(&pos, &tris)
}

/// The shown result is the open screen's study, on the document's text it ran on (MEASURE C8).
pub fn is_current<X: Face>(view: &View<X>) -> bool {
    let Some(s) = &view.study.shown else { return false };
    current(view).is_some_and(|(_, id, ..)| id == s.id) && s.text == text_of(view)
}

/// raster.rs `render`'s field: the drawn surface and each vertex's colour, while the screen is open on a current result.
pub fn field<X: Face>(view: &View<X>) -> Option<(Arc<Model>, &[[u8; 3]])> {
    if view.study.open && !yields(view) && kind_current(view) {
        let k = view.study.kind.as_ref()?;
        // SR1505: no mode shape (the core's `draws`): the part as designed, uncoloured.
        if !k.solved.answer.draws() {
            return None;
        }
        let m = if view.study.deformed { k.drawn.clone().unwrap_or_else(|| k.surface.clone()) } else { k.surface.clone() };
        return Some((m, &k.colours));
    }
    if !view.study.open || yields(view) || !is_current(view) {
        return None;
    }
    let s = view.study.shown.as_ref()?;
    let m = if view.study.deformed { s.deformed.clone().unwrap_or_else(|| s.surface.clone()) } else { s.surface.clone() };
    Some((m, &s.colours))
}

/// raster.rs `tri_colour`'s tint of a BODY triangle while the screen is open with no current result: the face being
/// picked in the accent, each support face moss, each load face clay.
pub fn albedo<X: Face>(view: &View<X>, tri: u32) -> Option<u32> {
    if !view.study.open || yields(view) || is_current(view) || kind_current(view) {
        return None;
    }
    let body = view.design.body.as_ref()?;
    let &(k, id) = body.face_of.get(tri as usize)?;
    if view.study.hover_face == Some((k, id)) {
        return Some(palette_core::ACCENTS[0]);
    }
    let c = cache(view)?;
    let (_, sid, ..) = current(view)?;
    let doc = &view.design.journal.doc;
    let (sup, load) = items_of(doc, &sid);
    let on = |i: &usize| doc.stmts[*i].id().is_some_and(|s| c.faces.iter().any(|(f, kk, ff)| f == s && *kk == k && *ff == id));
    if sup.iter().any(on) {
        return Some(palette_core::ACCENTS[2]);
    }
    if load.iter().any(on) {
        return Some(palette_core::ACCENTS[4]);
    }
    None
}

/// The model the screen's pointer reads: the shown surface (deformed when on) on a current result, else the body.
fn pointer_model<X: Face>(view: &View<X>) -> Option<Arc<Model>> {
    match field(view) {
        Some((m, _)) => Some(m),
        None => view.design.body.as_ref().map(|b| b.model.clone()),
    }
}

// ---- the pointer: hover reads, click pins (MEASURE C2) ----

/// THE READING at surface pixel (x, y): ONE BVH hit on the drawn model (the cost of a hover: one hit per pointer event).
pub fn reading_at<X: Face>(view: &View<X>, x: f64, y: f64) -> Option<Reading> {
    let m = pointer_model(view)?;
    let (p, tri) = view.hit(&m, x, y)?;
    let pf = [p.x as f64, p.y as f64, p.z as f64];
    if let (true, Some(k)) = (kind_current(view), view.study.kind.as_ref()) {
        return Some(Reading { at: pf, words: kind_reading(k, tri) });
    }
    if let (true, Some(s)) = (is_current(view) && field(view).is_some(), view.study.shown.as_ref()) {
        return Some(result_reading(view, s, &m, tri, pf));
    }
    let body = view.design.body.as_ref()?;
    let &(k, fid) = body.face_of.get(tri as usize)?;
    Some(Reading { at: pf, words: face_reading(view, k, fid) })
}

fn face_reading<X: Face>(view: &View<X>, k: u32, fid: Id) -> String {
    let named = statement_on(view, k, fid);
    let word = face_word(view, k, fid).unwrap_or_else(|| "a face".into());
    let info = face_info(view, k, fid).map(|(kind, a)| format!(": {kind}, {} mm²", num(a))).unwrap_or_default();
    match named {
        Some(n) => format!("{word}{info}; {n}"),
        None => format!("{word}{info}"),
    }
}

/// The durable word of body face (k, fid) as the document writes it.
pub fn face_word<X: Face>(view: &View<X>, k: u32, fid: Id) -> Option<String> {
    let b = view.design.body.as_ref()?.breps.get(k as usize)?;
    let slot = b.faces.iter().position(|f| f.id == fid)?;
    let r = b.face_ref(slot as u32).ok()?;
    doc_core::face_word(&view.design.journal.doc, &r)
}

/// The support or load statement of the shown study on body face (k, fid), in words.
fn statement_on<X: Face>(view: &View<X>, k: u32, fid: Id) -> Option<String> {
    let c = cache(view)?;
    let (_, sid, ..) = current(view)?;
    let doc = &view.design.journal.doc;
    let (sup, load) = items_of(doc, &sid);
    for i in sup.into_iter().chain(load) {
        let Some(id) = doc.stmts[i].id() else { continue };
        if c.faces.iter().any(|(f, kk, ff)| f == id && *kk == k && *ff == fid) {
            return Some(match doc.stmts[i].plain() {
                Stmt::Support { kind, .. } => format!("support {id}: {}", support_words(kind)),
                Stmt::Load { kind, .. } => format!("load {id}: {}", load_words(kind)),
                _ => continue,
            });
        }
    }
    None
}

/// The reading at point `p` (mm, on the drawn surface) of surface triangle `tri`: each value interpolated from the
/// triangle's three nodes by `p`'s barycentric weights (exact at a node); the sentence instead inside the singular zone.
pub fn result_reading<X: Face>(view: &View<X>, s: &Shown, m: &Model, tri: u32, p: [f64; 3]) -> Reading {
    let idx = m.indices();
    let pos = m.positions();
    let t = tri as usize * 3;
    let ns = [idx[t], idx[t + 1], idx[t + 2]];
    let q = |i: u32| {
        let k = i as usize * 3;
        [pos[k] as f64, pos[k + 1] as f64, pos[k + 2] as f64]
    };
    let w = bary(q(ns[0]), q(ns[1]), q(ns[2]), p);
    let mesh = s.solved.mesh.mesh();
    let x0: [f64; 3] = core::array::from_fn(|k| (0..3).map(|j| w[j] * [mesh.nodes[ns[j] as usize].x, mesh.nodes[ns[j] as usize].y, mesh.nodes[ns[j] as usize].z][k]).sum());
    let near = (0..3).max_by(|&a, &b| w[a].total_cmp(&w[b])).unwrap_or(0);
    let on = s.tri_face.get(tri as usize).and_then(|&fid| result_statement(view, s, fid)).map(|w| format!("; on {w}")).unwrap_or_default();
    let at = format!("at ({}, {}, {}) mm", num(x0[0]), num(x0[1]), num(x0[2]));
    if s.singular && s.zone.get(ns[near] as usize).copied().unwrap_or(false) {
        let sentence = s.solved.peak.sentences().into_iter().next().unwrap_or_default();
        return Reading { at: x0, words: format!("{at}: {sentence}{on}") };
    }
    let vm = &s.solved.result.nodal_von_mises;
    let u = &s.solved.result.displacement;
    let v: f64 = (0..3).map(|j| w[j] * vm.get(ns[j] as usize).copied().unwrap_or(0.0)).sum();
    let d: [f64; 3] = core::array::from_fn(|k| (0..3).map(|j| w[j] * u.get(ns[j] as usize).map(|x| [x.x, x.y, x.z][k]).unwrap_or(0.0)).sum());
    let mag = libm::sqrt(d[0] * d[0] + d[1] * d[1] + d[2] * d[2]);
    Reading { at: x0, words: format!("{at}: von Mises {} MPa, displacement {} mm {} mm{on}", num(v), num(mag), vec3n(&d)) }
}

fn result_statement<X: Face>(view: &View<X>, s: &Shown, fid: Id) -> Option<String> {
    let c = cache(view)?;
    let k = c.studies.iter().find(|x| x.id == s.id).and_then(|x| c.bodies.iter().position(|b| *b == x.of))? as u32;
    statement_on(view, k, fid)
}

/// The barycentric weights of `p` (on or near the triangle's plane) in triangle (a, b, c), clamped to the triangle.
pub fn bary(a: [f64; 3], b: [f64; 3], c: [f64; 3], p: [f64; 3]) -> [f64; 3] {
    let sub = |x: [f64; 3], y: [f64; 3]| [x[0] - y[0], x[1] - y[1], x[2] - y[2]];
    let dot = |x: [f64; 3], y: [f64; 3]| x[0] * y[0] + x[1] * y[1] + x[2] * y[2];
    let (v0, v1, v2) = (sub(b, a), sub(c, a), sub(p, a));
    let (d00, d01, d11, d20, d21) = (dot(v0, v0), dot(v0, v1), dot(v1, v1), dot(v2, v0), dot(v2, v1));
    let den = d00 * d11 - d01 * d01;
    if den.abs() < 1e-300 {
        return [1.0, 0.0, 0.0];
    }
    let v = (d11 * d20 - d01 * d21) / den;
    let w = (d00 * d21 - d01 * d20) / den;
    let mut r = [1.0 - v - w, v, w];
    for x in &mut r {
        *x = x.clamp(0.0, 1.0);
    }
    let s: f64 = r.iter().sum();
    r.map(|x| x / s)
}

/// view.rs `motion` (no drag): the reading and the face under the pointer; true when the frame changed.
pub fn hover<X: Face>(view: &mut View<X>, x: f64, y: f64) -> bool {
    if !view.study.open || yields(view) {
        return false;
    }
    refresh(view);
    let was = (view.study.hover.clone(), view.study.hover_face);
    view.study.hover = reading_at(view, x, y);
    view.study.hover_face = match &view.study.mode {
        Mode::Draft(d) if steps(&d.what).get(d.step) == Some(&Step::Face) => body_face_at(view, x, y),
        _ => None,
    };
    was != (view.study.hover.clone(), view.study.hover_face)
}

fn body_face_at<X: Face>(view: &View<X>, x: f64, y: f64) -> Option<(u32, Id)> {
    let body = view.design.body.as_ref()?;
    let (_, tri) = view.hit(&body.model, x, y)?;
    body.face_of.get(tri as usize).copied()
}

/// view.rs `release`'s Pick arm, first: a pick step takes the face / point; on a result the reading is pinned (a click
/// on nothing unpins). None when the screen is not open (the click is the base's).
pub fn click<X: Face>(view: &mut View<X>, x: f64, y: f64) -> Option<bool> {
    if !view.study.open || yields(view) {
        return None;
    }
    refresh(view);
    if let Mode::Draft(d) = view.study.mode.clone() {
        let st = steps(&d.what);
        match st.get(d.step) {
            Some(Step::Face) => {
                let Some((k, fid)) = body_face_at(view, x, y) else { return Some(false) };
                let Some(word) = face_word(view, k, fid) else {
                    view.study.status = Some(("that face has no durable word in this document".into(), true));
                    return Some(true);
                };
                if let Mode::Draft(dd) = &mut view.study.mode {
                    dd.face = Some(word);
                }
                return Some(next_step(view));
            }
            Some(Step::Point) => {
                let Some(p) = point_at(view, x, y) else { return Some(false) };
                if let Mode::Draft(dd) = &mut view.study.mode {
                    set_point(&mut dd.what, p);
                }
                return Some(next_step(view));
            }
            _ => return Some(false),
        }
    }
    view.study.pinned = reading_at(view, x, y);
    Some(true)
}

/// The picked point: the nearest body vertex or straight edge midpoint within [`SNAP_PX`] of the cursor, else the
/// surface point under it (mm).
pub fn point_at<X: Face>(view: &View<X>, x: f64, y: f64) -> Option<[f64; 3]> {
    let body = view.design.body.as_ref()?;
    let mut best: Option<(f64, [f64; 3])> = None;
    for b in &body.breps {
        let mut cands: Vec<[f64; 3]> = b.vertices.iter().map(|v| [v.p.x, v.p.y, v.p.z]).collect();
        for e in &b.edges {
            if matches!(e.curve, brep_core::Curve::Line { .. }) {
                let (p, q) = (b.vertices[e.v[0] as usize].p, b.vertices[e.v[1] as usize].p);
                cands.push([(p.x + q.x) * 0.5, (p.y + q.y) * 0.5, (p.z + q.z) * 0.5]);
            }
        }
        for c in cands {
            if let Some((px, py)) = view.project_f64(c) {
                let d = libm::hypot(px - x, py - y);
                if d <= SNAP_PX && best.is_none_or(|(bd, _)| d < bd) {
                    best = Some((d, c));
                }
            }
        }
    }
    if let Some((_, c)) = best {
        return Some(c);
    }
    let (p, _) = view.hit(&body.model, x, y)?;
    Some([p.x as f64, p.y as f64, p.z as f64])
}

// ---- the words of a result ----

/// Where the estimate E the safety band uses came from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EstimateFrom {
    /// The coarser mesh's check (fea_core `Check::Done`'s estimate).
    Check,
    /// The patch gap alone (no coarser mesh was checked).
    PatchGap,
}

/// MEASURE C3: THE SAFETY SENTENCE, one place. `factor` against `strength` (MPa, `field` "yield" or "ultimate") of
/// material `lib`, `e` the peak's estimate: within [1 / (1 + e), 1 / (1 - e)] it is "close to 1" and nothing is said
/// of yielding; below, "the part yields at the peak"; above, "the part does not yield". The band's figure is named.
pub fn safety_words(factor: f64, strength: f64, field: &str, lib: &str, recalled: bool, e: f64, from: EstimateFrom) -> String {
    let lo = 1.0 / (1.0 + e);
    let hi = if e < 1.0 { 1.0 / (1.0 - e) } else { f64::INFINITY };
    let est = match from {
        EstimateFrom::Check => format!("the estimate {}", fea_core::peak::percent(e, true)),
        EstimateFrom::PatchGap => format!("the patch gap {} (no coarser mesh was checked)", fea_core::peak::percent(e, true)),
    };
    let head = format!("factor of safety {} against {field} {} MPa ({lib}{})", num(factor), plain(strength), if recalled { ", recalled" } else { "" });
    if factor < lo {
        format!("{head}: below 1 by more than {est}: the part yields at the peak")
    } else if factor > hi {
        format!("{head}: above 1 by more than {est}: the part does not yield")
    } else {
        format!("{head}: close to 1: within {est}, it cannot be said whether the part yields")
    }
}

/// The result's sentences block, in order: fea_core's `PeakTrust` sentences verbatim, the rounding-floor line when the
/// answer stands there (FEA-SCALE SR1470, F2: fea_core `Cost::floor_sentence`, never on a study that met the tolerance),
/// the safety line, the outside-linear and coarse-mesh lines, the size. A singular peak's figure appears in none
/// (MEASURE C1).
pub fn result_lines<X: Face>(view: &View<X>, s: &Shown) -> Vec<String> {
    let r = &s.solved.result;
    let mut out = s.solved.peak.sentences();
    out.extend(r.cost.floor_sentence());
    let lib = cache(view).and_then(|c| c.studies.iter().find(|x| x.id == s.id).map(|x| x.lib.clone())).unwrap_or_default();
    let (e, from) = match &s.solved.peak.check {
        Check::Done { estimate, .. } => (*estimate, EstimateFrom::Check),
        _ => (s.solved.peak.patch_gap, EstimateFrom::PatchGap),
    };
    out.push(match &r.safety {
        Ok(sf) => {
            let at_singular = s.singular && (sf.on_support || s.zone.get(sf.node).copied().unwrap_or(false));
            match sf.factor {
                _ if at_singular => "factor of safety: not given: it governs at the same point as the peak, which is not a reliable number".to_string(),
                Some(f) => {
                    let field = match sf.strength.field {
                        material_core::Field::Yield => "yield",
                        material_core::Field::Ultimate => "ultimate strength",
                        _ => "strength",
                    };
                    safety_words(f, sf.strength.value, field, &lib, sf.recalled, e, from)
                }
                None => "no factor of safety: nothing is in tension".to_string(),
            }
        }
        Err(m) => format!("no factor of safety: {lib} states no strength ({m})"),
    });
    if let Some(o) = &r.outside_linear {
        let strain = matches!(o.tripped, fea_core::Tripped::Strain | fea_core::Tripped::Both);
        let disp = matches!(o.tripped, fea_core::Tripped::Displacement | fea_core::Tripped::Both);
        if strain {
            out.push(match s.singular {
                true => "beyond linear: the stress passes the yield strength at the singular point; a linear study says nothing past yield".to_string(),
                false => format!("beyond linear: the stress passes the yield strength {} MPa; a linear study says nothing past yield", plain(o.yield_strength)),
            });
        }
        if disp {
            out.push(format!("beyond linear: the largest displacement {} mm passes {} mm (a share of the body's size); a linear study assumes small ones", num(o.displacement.value), num(o.displacement.limit)));
        }
    }
    // The coarse-mesh flags, one sentence per (measure, have, want), its faces named.
    let mut groups: Vec<(fea_core::Measure, f64, f64, Vec<String>)> = Vec::new();
    for c in &r.coarse {
        let word = s.solved.mesh.mesh().face_ref(c.face).ok().and_then(|rf| doc_core::face_word(&view.design.journal.doc, &rf)).unwrap_or_else(|| "a face".into());
        match groups.iter_mut().find(|g| g.0 == c.measure && g.1 == c.have && g.2 == c.want) {
            Some(g) => g.3.push(word),
            None => groups.push((c.measure, c.have, c.want, vec![word])),
        }
    }
    for (m, have, want, faces) in groups {
        let what = match m {
            fea_core::Measure::Across => "across",
            fea_core::Measure::PerQuarterTurn => "per quarter turn",
        };
        out.push(format!("mesh coarser than asked: {} element edges {what} on {} ({} wanted)", count(have), faces.join(", "), count(want)));
    }
    out.push(format!("{} degrees of freedom, solved in {} s", r.cost.dofs, num(s.secs)));
    out
}

/// The legend's lines under the bar: the map, the zone (when singular), the shape.
pub fn legend_notes<X: Face>(view: &View<X>, s: &Shown) -> Vec<String> {
    let mut out = vec!["cividis: dark blue low, yellow high".to_string()];
    if s.singular {
        out.push("the top colour also marks the zone around the singular point".into());
    }
    out.push(match view.study.deformed {
        true => format!("shape: deformed, displacements drawn {} times their size", plain(s.scale)),
        false => "shape: as designed (v: deformed)".into(),
    });
    out
}

/// The legend's six labels top to bottom (MPa): the top `above <top> MPa` when the peak is singular.
pub fn legend_labels(s: &Shown) -> Vec<String> {
    (0..6)
        .map(|k| {
            let v = s.top - (s.top - s.lo) * k as f64 / 5.0;
            if k == 0 && s.singular { format!("above {} MPa", num(v)) } else { format!("{} MPa", num(v)) }
        })
        .collect()
}

// ---- layout and paint ----

/// The study panel's left edge (surface px): the right third, at least 240 px, at most half the width.
pub fn panel_x0(width: u32) -> f32 {
    let w = width as f32;
    w - (w * 0.34).max(240.0).min(w * 0.5)
}

/// The legend's column width (surface px): its notes wrap inside it, the model is framed right of it.
pub const LEGEND_PX: f32 = 176.0;

/// One run of text: where, the text (as drawn: upper-cased), its colour, and a dark halo.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub x: f32,
    pub y: f32,
    pub text: String,
    pub col: [u8; 4],
    pub halo: bool,
}

/// Words wrapped into lines of at most `cols` characters (a word longer than a line is cut).
pub fn wrap(s: &str, cols: usize) -> Vec<String> {
    let cols = cols.max(1);
    let mut out = Vec::new();
    let mut cur = String::new();
    for w in s.split(' ') {
        let mut w = w.to_string();
        while w.chars().count() > cols {
            if !cur.is_empty() {
                out.push(core::mem::take(&mut cur));
            }
            let head: String = w.chars().take(cols).collect();
            w = w.chars().skip(cols).collect();
            out.push(head);
        }
        if cur.is_empty() {
            cur = w;
        } else if cur.chars().count() + 1 + w.chars().count() <= cols {
            cur.push(' ');
            cur.push_str(&w);
        } else {
            out.push(core::mem::take(&mut cur));
            cur = w;
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// What the screen draws over the model, measured: every text run, the legend bar's box, the peak ring's centre.
#[derive(Clone, Debug, Default)]
pub struct Layout {
    pub runs: Vec<Run>,
    /// x, y, width, height of the legend's bar.
    pub bar: Option<(f32, f32, f32, f32)>,
    pub ring: Option<(f32, f32)>,
    pub pin: Option<(f32, f32)>,
    /// The cursor row's band (y, height) in the panel.
    pub band: Option<(f32, f32)>,
    /// The running job's bar (y, fraction).
    pub progress: Option<(f32, f64)>,
}

/// The panel's status lines: the running job, the step's prompt or the list, the pinned / hovered reading, the stale
/// rule, the last word.
pub fn status_lines<X: Face>(view: &View<X>) -> Vec<(String, bool)> {
    let st = &view.study;
    let mut out = Vec::new();
    if let Some(r) = &st.running {
        out.push((format!("solving: {} (Esc stops)", r.words), false));
    }
    match &st.mode {
        Mode::Draft(d) => out.push((prompt(d), false)),
        Mode::Choose { what, at } => {
            let items: Vec<String> = match what {
                Choice::Material => material_core::Library::builtin().iter().map(|m| material_line(&m.id)).collect(),
                Choice::Support => SUPPORT_KINDS.iter().map(|s| s.to_string()).collect(),
                Choice::Load => LOAD_KINDS.iter().map(|s| s.to_string()).collect(),
            };
            let name = match what {
                Choice::Material => "the material",
                Choice::Support => "the support's kind",
                Choice::Load => "the load's kind",
            };
            out.push((format!("choose {name} (Up / Down, Enter; Esc cancels):"), false));
            for (i, it) in items.iter().enumerate() {
                out.push((format!("{}{it}", if i == *at { "> " } else { "  " }), false));
            }
        }
        Mode::Rows => {}
    }
    // A reading is shown only while the result it read is current (a stale result shows no figure anywhere); a reading
    // of a face (no result) always.
    let result_shown = st.shown.is_some();
    let live = is_current(view) || !result_shown;
    if let Some(p) = st.pinned.as_ref().filter(|_| live) {
        out.push((format!("pinned {}", p.words), false));
    } else if let Some(h) = st.hover.as_ref().filter(|h| live || !h.words.contains(" MPa")) {
        out.push((h.words.clone(), false));
    }
    if st.shown.as_ref().is_some_and(|s| current(view).is_some_and(|(_, id, ..)| id == s.id)) && !is_current(view) {
        out.push(("the result is out of date: the model or the study changed after it ran; r runs it again".into(), false));
    }
    if let Some((w, c)) = &st.status {
        out.push((w.clone(), *c));
    }
    out
}

/// THE LAYOUT of the open screen at the view's size: the panel's rows and status (wrapped inside the panel), the legend
/// and the result's sentences (wrapped inside the free area, the sentences from the foot upward), the peak label.
pub fn layout<X: Face>(view: &View<X>) -> Layout {
    let mut l = Layout::default();
    if !view.study.open || yields(view) {
        return l;
    }
    let (w, h) = (view.size.0 as f32, view.size.1 as f32);
    let x0 = panel_x0(view.size.0);
    let ink = rgba(palette_core::TEXT_PRIMARY.1);
    let dim = rgba(palette_core::TEXT_SECONDARY.1);
    let bad = rgba(palette_core::STATUS_CRITICAL);
    let pcols = ((w - x0 - 12.0) / ADV) as usize;
    // The panel: rows from the top, the status after them.
    let mut y = 6.0;
    let rs = rows(view);
    let cursor = view.study.row.min(rs.len().saturating_sub(1));
    for (i, r) in rs.iter().enumerate() {
        let lines = wrap(&r.words.to_uppercase(), pcols);
        if i == cursor && view.study.mode == Mode::Rows {
            l.band = Some((y - 2.0, lines.len() as f32 * LINE_PX));
        }
        for line in lines {
            l.runs.push(Run { x: x0 + 6.0, y, text: line, col: if r.critical { bad } else if i == cursor { ink } else { dim }, halo: false });
            y += LINE_PX;
        }
    }
    y += LINE_PX * 0.5;
    if let Some(r) = &view.study.running {
        l.progress = Some((y, r.fraction));
        y += LINE_PX;
    }
    for (s, crit) in status_lines(view) {
        for line in wrap(&s.to_uppercase(), pcols) {
            l.runs.push(Run { x: x0 + 6.0, y, text: line, col: if crit { bad } else { ink }, halo: false });
            y += LINE_PX;
        }
    }
    // FEA-KINDS (SR1495): a natural-frequency or buckling result's legend and sentences.
    if kind_current(view) {
        if let Some(k) = view.study.kind.as_ref() {
            kind_free(view, k, &mut l);
        }
        return l;
    }
    // The free area: the legend and the sentences on a current result.
    if !is_current(view) {
        return l;
    }
    let Some(s) = view.study.shown.as_ref() else { return l };
    let fcols = ((x0 - 24.0) / ADV) as usize;
    let mut ly = 8.0;
    for line in wrap(&"von Mises stress (MPa)".to_uppercase(), fcols.min(((LEGEND_PX - 12.0) / ADV) as usize)) {
        l.runs.push(Run { x: 12.0, y: ly, text: line, col: ink, halo: true });
        ly += LINE_PX;
    }
    let bh = (h * 0.22).clamp(80.0, 240.0);
    let by = ly + 4.0;
    l.bar = Some((14.0, by, 14.0, bh));
    let labels = legend_labels(s);
    let lcols = ((x0 - 40.0) / ADV) as usize;
    for (k, lab) in labels.iter().enumerate() {
        let t: String = lab.to_uppercase().chars().take(lcols).collect();
        l.runs.push(Run { x: 34.0, y: by + bh * k as f32 / 5.0 - 5.0, text: t, col: ink, halo: true });
    }
    ly = by + bh + 10.0;
    let ncols = ((LEGEND_PX - 12.0) / ADV) as usize;
    for n in legend_notes(view, s) {
        for line in wrap(&n.to_uppercase(), ncols) {
            l.runs.push(Run { x: 12.0, y: ly, text: line, col: dim, halo: true });
            ly += LINE_PX;
        }
    }
    let (shown, top) = sentence_page(view, s, ly);
    let mut sy = top;
    for line in shown {
        l.runs.push(Run { x: 12.0, y: sy, text: line, col: ink, halo: true });
        sy += LINE_PX;
    }
    // The peak: a ring and its label (no number when singular), inside the free area.
    let wp = peak_point(view, s);
    if let Some((px, py)) = view.project_f64(wp) {
        let (px, py) = (px as f32, py as f32);
        if px >= 0.0 && px < x0 && py >= 0.0 && py < h {
            l.ring = Some((px, py));
            let label = match s.singular {
                true => "peak: not a reliable number (below)".to_string(),
                false => format!("peak {} MPa", num(s.solved.result.worst.von_mises)),
            }
            .to_uppercase();
            // Beside the ring when it fits right of it; else left of it, never into the legend's column; else under
            // it, wrapped to the room between the legend's column and the panel.
            let tw = ADV * label.chars().count() as f32;
            let white = rgba(palette_core::PURE_WHITE);
            if px + 14.0 + tw <= x0 - 4.0 {
                l.runs.push(Run { x: px + 14.0, y: (py - 5.0).clamp(0.0, h - 10.0), text: label, col: white, halo: true });
            } else if px - 14.0 - tw >= LEGEND_PX {
                l.runs.push(Run { x: px - 14.0 - tw, y: (py - 5.0).clamp(0.0, h - 10.0), text: label, col: white, halo: true });
            } else {
                let room = ((x0 - 4.0 - LEGEND_PX) / ADV).max(1.0) as usize;
                let lines = wrap(&label, room);
                let widest = lines.iter().map(|x| x.chars().count()).max().unwrap_or(0) as f32 * ADV;
                let lx = (px - widest * 0.5).clamp(LEGEND_PX, (x0 - 4.0 - widest).max(LEGEND_PX));
                let mut ly = (py + 12.0).min(h - 10.0 - LINE_PX * (lines.len() as f32 - 1.0));
                for line in lines {
                    l.runs.push(Run { x: lx, y: ly, text: line, col: white, halo: true });
                    ly += LINE_PX;
                }
            }
        }
    }
    if let Some(p) = &view.study.pinned {
        if let Some((px, py)) = view.project_f64(shown_point(view, s, p.at)) {
            l.pin = Some((px as f32, py as f32));
        }
    }
    l
}

/// The legend's foot (surface px): its title, bar and notes.
fn legend_foot<X: Face>(view: &View<X>, s: &Shown) -> f32 {
    let h = view.size.1 as f32;
    let tcols = (((panel_x0(view.size.0) - 24.0) / ADV) as usize).min(((LEGEND_PX - 12.0) / ADV) as usize);
    let ncols = ((LEGEND_PX - 12.0) / ADV) as usize;
    let title = wrap(&"von Mises stress (MPa)".to_uppercase(), tcols).len() as f32;
    let notes: usize = legend_notes(view, s).iter().map(|n| wrap(&n.to_uppercase(), ncols).len()).sum();
    8.0 + title * LINE_PX + 4.0 + (h * 0.22).clamp(80.0, 240.0) + 10.0 + notes as f32 * LINE_PX
}

/// THE SENTENCES SHOWN (MEASURE C5): every line, wrapped to the free area, from the foot upward down to the legend's
/// foot `ly`; when they do not all fit, the page from [`Screen::page`] and a last line naming what is left (PageDown /
/// PageUp). Never a line outside the frame, never a line dropped unsaid. Returns the lines and the first one's y.
pub fn sentence_page<X: Face>(view: &View<X>, s: &Shown, ly: f32) -> (Vec<String>, f32) {
    let h = view.size.1 as f32;
    let fcols = ((panel_x0(view.size.0) - 24.0) / ADV) as usize;
    let mut lines: Vec<String> = Vec::new();
    for sen in result_lines(view, s) {
        lines.extend(wrap(&sen.to_uppercase(), fcols));
    }
    let fit = libm::floorf((h - 6.0 - ly) / LINE_PX).max(2.0) as usize;
    if lines.len() <= fit {
        let top = h - 6.0 - LINE_PX * lines.len() as f32;
        return (lines, top);
    }
    let per = fit - 1;
    let pages = lines.len().div_ceil(per);
    let page = view.study.page.min(pages - 1);
    let first = page * per;
    let mut shown: Vec<String> = lines[first..(first + per).min(lines.len())].to_vec();
    let more = format!("lines {}-{} of {}: PageDown / PageUp", first + 1, first + shown.len(), lines.len());
    shown.extend(wrap(&more.to_uppercase(), fcols));
    let top = h - 6.0 - LINE_PX * shown.len() as f32;
    (shown, top)
}

fn peak_point<X: Face>(view: &View<X>, s: &Shown) -> [f64; 3] {
    let w = s.solved.result.worst.point;
    shown_point(view, s, [w.x, w.y, w.z])
}

/// A model point where it is drawn (moved by its nearest node's displacement times the scale when deformed).
fn shown_point<X: Face>(view: &View<X>, s: &Shown, p: [f64; 3]) -> [f64; 3] {
    if !view.study.deformed {
        return p;
    }
    let m = s.solved.mesh.mesh();
    let near = (0..m.nodes.len()).min_by(|&a, &b| {
        let d = |i: usize| (m.nodes[i].x - p[0]).powi(2) + (m.nodes[i].y - p[1]).powi(2) + (m.nodes[i].z - p[2]).powi(2);
        d(a).total_cmp(&d(b))
    });
    match near.and_then(|i| s.solved.result.displacement.get(i)) {
        Some(u) => [p[0] + u.x * s.scale, p[1] + u.y * s.scale, p[2] + u.z * s.scale],
        None => p,
    }
}

trait Powi {
    fn powi(self, n: i32) -> f64;
}
impl Powi for f64 {
    fn powi(self, n: i32) -> f64 {
        libm::pow(self, n as f64)
    }
}

/// THE PAINT (view.rs `overlay`, after the journal's panel, which is not drawn while the screen is open): the panel's
/// backdrop, band, bar and text; the legend's bar; the peak ring; the pinned ring; every run.
pub fn overlay<X: Face>(view: &View<X>, fr: &mut Frame) {
    if !view.study.open || yields(view) {
        return;
    }
    let l = layout(view);
    let x0 = panel_x0(fr.width) as u32;
    fill_rect(fr, x0, 0, fr.width - x0, fr.height, rgba(palette_core::SURFACE_SIDEBAR.1));
    fill_rect(fr, x0, 0, 1, fr.height, rgba(palette_core::LINE_STRONG.1));
    if let Some((y, hh)) = l.band {
        fill_rect(fr, x0 + 2, y.max(0.0) as u32, fr.width - x0 - 4, hh as u32, rgba(palette_core::SURFACE_RAISED.1));
    }
    if let Some((y, f)) = l.progress {
        let wbar = fr.width - x0 - 12;
        fill_rect(fr, x0 + 6, y as u32 + 3, wbar, 6, rgba(palette_core::LINE_STRONG.1));
        fill_rect(fr, x0 + 6, y as u32 + 3, (wbar as f64 * f.clamp(0.0, 1.0)) as u32, 6, rgba(palette_core::ACCENTS[0]));
    }
    if let Some((bx, by, bw, bh)) = l.bar {
        for yy in 0..bh as u32 {
            let c = ramp(1.0 - yy as f64 / (bh - 1.0).max(1.0) as f64);
            fill_rect(fr, bx as u32, by as u32 + yy, bw as u32, 1, [c[0], c[1], c[2], 255]);
        }
    }
    if let Some((px, py)) = l.ring {
        ring(fr, px, py, 8.0, rgba(raster::BACKGROUND));
        ring(fr, px, py, 6.0, rgba(raster::BACKGROUND));
        ring(fr, px, py, 7.0, rgba(palette_core::PURE_WHITE));
    }
    if let Some((px, py)) = l.pin {
        ring(fr, px, py, 5.0, rgba(raster::BACKGROUND));
        ring(fr, px, py, 4.0, rgba(palette_core::ACCENTS[0]));
    }
    for r in &l.runs {
        if r.halo {
            let dark = rgba(raster::BACKGROUND);
            for (dx, dy) in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0), (-1.0, -1.0), (1.0, 1.0), (-1.0, 1.0), (1.0, -1.0)] {
                raster::text(fr, &r.text, r.x + dx, r.y + dy, dark);
            }
        }
        raster::text(fr, &r.text, r.x, r.y, r.col);
    }
}

fn fill_rect(fr: &mut Frame, x: u32, y: u32, w: u32, h: u32, c: [u8; 4]) {
    for yy in y..(y + h).min(fr.height) {
        for xx in x..(x + w).min(fr.width) {
            let i = (yy * fr.width + xx) as usize * 4;
            fr.rgba[i..i + 4].copy_from_slice(&c);
        }
    }
}

fn ring(fr: &mut Frame, cx: f32, cy: f32, r: f32, c: [u8; 4]) {
    let n = 48;
    for k in 0..n {
        let (a, b) = (k as f32 / n as f32 * core::f32::consts::TAU, (k + 1) as f32 / n as f32 * core::f32::consts::TAU);
        raster::line(fr, (cx + r * libm::cosf(a), cy + r * libm::sinf(a)), (cx + r * libm::cosf(b), cy + r * libm::sinf(b)), c);
    }
}

/// Frame the shown model in the area left of the panel (MEASURE C5: nothing under the panel), keeping the view's
/// direction: its bounding sphere fitted to the free area, its centre at the free area's centre.
pub fn frame_now<X: Face>(view: &mut View<X>) {
    let Some(m) = field(view).map(|(m, _)| m).or_else(|| view.design.body.as_ref().map(|b| b.model.clone())) else { return };
    let (x0, y0, x1, y1) = model_rect(view);
    let (w, h) = (view.size.0 as f32, view.size.1 as f32);
    let fp = view.focal_px();
    // The sphere fitted to the rectangle's shorter half-extent, as seen at the focal length.
    let half = ((x1 - x0) * 0.5).min((y1 - y0) * 0.5).max(1.0);
    let dist = m.radius() * fp / half * 1.05;
    let (r, u, f) = view.camera.basis();
    let c = m.centre();
    let c = Vec3::new(c[0], c[1], c[2]);
    // The centre drawn at the rectangle's centre: the eye moves opposite to the screen shift wanted.
    let (sx, sy) = ((x0 + x1) * 0.5 - w * 0.5, (y0 + y1) * 0.5 - h * 0.5);
    view.camera.eye = c - f * dist - r * (sx * dist / fp) + u * (sy * dist / fp);
}

/// The rectangle the model is framed in (x0, y0, x1, y1): right of the legend's column when a result is shown, left of
/// the panel, above the result's sentences.
pub fn model_rect<X: Face>(view: &View<X>) -> (f32, f32, f32, f32) {
    let h = view.size.1 as f32;
    let x1 = panel_x0(view.size.0) - 8.0;
    if let (true, Some(k)) = (kind_current(view), view.study.kind.as_ref()) {
        let (_, top) = kind_page(view, k, kind_legend_foot(view, k));
        let y1 = (top - 8.0).max(h * 0.3);
        return (LEGEND_PX + 8.0, 8.0, x1.max(LEGEND_PX + 40.0), y1);
    }
    if !is_current(view) {
        return (8.0, 8.0, x1, h - 8.0);
    }
    let Some(s) = view.study.shown.as_ref() else { return (8.0, 8.0, x1, h - 8.0) };
    let (_, top) = sentence_page(view, s, legend_foot(view, s));
    let y1 = (top - 8.0).max(h * 0.3);
    (LEGEND_PX + 8.0, 8.0, x1.max(LEGEND_PX + 40.0), y1)
}

// ---- FEA-KINDS (SR1495): natural frequencies and buckling on the screen ----

/// A shown natural-frequency or buckling result: the study and the document text it ran on, the solve (doc_core's), the
/// seconds, the mode shown, the surface (each boundary T6 as four triangles), the shown mode drawn at `scale` (mm for
/// the shape's largest motion: fea_core `SHAPE_DRAWN` of the bounding diagonal; a mode has no size) and each node's
/// colour (the shown mode's motion relative to its largest: never stress).
#[derive(Clone)]
pub struct ShownKind {
    pub id: String,
    pub text: String,
    pub solved: KindSolved,
    pub secs: f64,
    pub at: usize,
    pub surface: Arc<Model>,
    pub tris: Vec<[u32; 3]>,
    pub drawn: Option<Arc<Model>>,
    pub colours: Vec<[u8; 3]>,
    pub scale: f64,
}

/// The shown kind result is the open screen's study, on the document's text it ran on.
pub fn kind_current<X: Face>(view: &View<X>) -> bool {
    let Some(k) = &view.study.kind else { return false };
    current(view).is_some_and(|(_, id, ..)| id == k.id) && k.text == text_of(view)
}

/// A kind result made showable.
pub fn kind_of_shown(id: String, text: String, solved: KindSolved, secs: f64) -> Result<ShownKind, String> {
    let m = solved.mesh.mesh();
    let mut tris: Vec<[u32; 3]> = Vec::new();
    for b in &m.boundary {
        let n = b.nodes;
        tris.extend([[n[0], n[3], n[5]], [n[3], n[1], n[4]], [n[5], n[4], n[2]], [n[3], n[4], n[5]]]);
    }
    let pos: Vec<[f64; 3]> = m.nodes.iter().map(|p| [p.x, p.y, p.z]).collect();
    let surface = Arc::new(Model::from_triangles(&pos, &tris).map_err(|e| format!("{e:?}"))?);
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in &m.nodes {
        for (k, v) in [p.x, p.y, p.z].into_iter().enumerate() {
            lo[k] = lo[k].min(v);
            hi[k] = hi[k].max(v);
        }
    }
    let diag = libm::sqrt((0..3).map(|k| (hi[k] - lo[k]) * (hi[k] - lo[k])).sum());
    let scale = step125(fea_core::kinds::SHAPE_DRAWN * diag).max(f64::MIN_POSITIVE);
    let n = m.nodes.len();
    Ok(ShownKind { id, text, solved, secs, at: 0, surface, tris, drawn: None, colours: vec![ramp(0.0); n], scale })
}

/// Show mode `j`: its relative colours and, when drawn, its shape.
fn set_mode<X: Face>(view: &mut View<X>, j: usize) {
    let deformed = view.study.deformed;
    let Some(k) = view.study.kind.as_mut() else { return };
    if j >= k.solved.answer.count() {
        k.colours = vec![ramp(0.0); k.colours.len()];
        k.drawn = None;
        return;
    }
    k.at = j;
    let shape = k.solved.answer.shape(j);
    k.colours = shape.iter().map(|u| ramp(u.mag())).collect();
    k.drawn = None;
    if deformed {
        let m = k.solved.mesh.mesh();
        let pos: Vec<[f64; 3]> = m.nodes.iter().zip(shape).map(|(p, u)| [p.x + u.x * k.scale, p.y + u.y * k.scale, p.z + u.z * k.scale]).collect();
        k.drawn = Model::from_triangles(&pos, &k.tris).ok().map(Arc::new);
    }
}

/// The pointer's reading on a mode: the motion there relative to the mode's largest (never MPa).
fn kind_reading(k: &ShownKind, tri: u32) -> String {
    let Some(t) = k.tris.get(tri as usize) else { return String::new() };
    if k.at >= k.solved.answer.count() {
        return String::new();
    }
    let shape = k.solved.answer.shape(k.at);
    let r = t.iter().map(|&i| shape.get(i as usize).map_or(0.0, |u| u.mag())).sum::<f64>() / 3.0;
    format!("relative motion {:.2} of the most (mode {})", r, k.at + 1)
}

/// The kind result's sentences in order: fea_core's result lines, the shown mode's own, its trust, how it is drawn, the
/// keys, the size.
pub fn kind_lines<X: Face>(view: &View<X>, k: &ShownKind) -> Vec<String> {
    let a = &k.solved.answer;
    let mut out = a.lines();
    if a.count() > 0 {
        out.extend(a.mode_lines(k.at));
        out.extend(doc_core::kind_trust_lines(&k.solved, k.at));
        let others = if a.count() > 1 { "; [ ] the other modes" } else { "" };
        out.push(match view.study.deformed {
            true => format!("drawn: its largest motion shown as {} mm (a mode has no size){others}", plain(k.scale)),
            false => format!("drawn: as designed (v: the shape){others}"),
        });
    }
    out.push(format!("{} degrees of freedom, solved in {} s", a.dofs(), num(k.secs)));
    out
}

const KIND_TITLE: &str = "relative motion (a mode has no size)";

fn kind_legend_foot<X: Face>(view: &View<X>, k: &ShownKind) -> f32 {
    if !k.solved.answer.draws() {
        return 8.0;
    }
    let h = view.size.1 as f32;
    let tcols = (((panel_x0(view.size.0) - 24.0) / ADV) as usize).min(((LEGEND_PX - 12.0) / ADV) as usize);
    let ncols = ((LEGEND_PX - 12.0) / ADV) as usize;
    let title = wrap(&KIND_TITLE.to_uppercase(), tcols).len() as f32;
    let notes: usize = kind_notes().iter().map(|n| wrap(&n.to_uppercase(), ncols).len()).sum();
    8.0 + title * LINE_PX + 4.0 + (h * 0.22).clamp(80.0, 240.0) + 10.0 + notes as f32 * LINE_PX
}

fn kind_notes() -> Vec<String> {
    vec!["not stress: the colours are the shown mode's motion against its largest".to_string()]
}

/// The kind sentences shown, paged as [`sentence_page`] pages the stress result's.
pub fn kind_page<X: Face>(view: &View<X>, k: &ShownKind, ly: f32) -> (Vec<String>, f32) {
    let h = view.size.1 as f32;
    let fcols = ((panel_x0(view.size.0) - 24.0) / ADV) as usize;
    let mut lines: Vec<String> = Vec::new();
    for sen in kind_lines(view, k) {
        lines.extend(wrap(&sen.to_uppercase(), fcols));
    }
    let fit = libm::floorf((h - 6.0 - ly) / LINE_PX).max(2.0) as usize;
    if lines.len() <= fit {
        let top = h - 6.0 - LINE_PX * lines.len() as f32;
        return (lines, top);
    }
    let per = fit - 1;
    let pages = lines.len().div_ceil(per);
    let page = view.study.page.min(pages - 1);
    let first = page * per;
    let mut shown: Vec<String> = lines[first..(first + per).min(lines.len())].to_vec();
    let more = format!("lines {}-{} of {}: PageDown / PageUp", first + 1, first + shown.len(), lines.len());
    shown.extend(wrap(&more.to_uppercase(), fcols));
    let top = h - 6.0 - LINE_PX * shown.len() as f32;
    (shown, top)
}

/// The kind result's free area: the relative legend, its notes, the sentences.
fn kind_free<X: Face>(view: &View<X>, k: &ShownKind, l: &mut Layout) {
    let h = view.size.1 as f32;
    let x0 = panel_x0(view.size.0);
    let ink = rgba(palette_core::TEXT_PRIMARY.1);
    let dim = rgba(palette_core::TEXT_SECONDARY.1);
    let fcols = ((x0 - 24.0) / ADV) as usize;
    let mut ly = 8.0;
    // SR1505: with no mode shape (the core's `draws`), the sentences only: no motion legend, no bar, no notes.
    if !k.solved.answer.draws() {
        let _ = (h, dim);
        let (shown, top) = kind_page(view, k, ly);
        let mut sy = top;
        for line in shown {
            l.runs.push(Run { x: 12.0, y: sy, text: line, col: ink, halo: true });
            sy += LINE_PX;
        }
        return;
    }
    for line in wrap(&KIND_TITLE.to_uppercase(), fcols.min(((LEGEND_PX - 12.0) / ADV) as usize)) {
        l.runs.push(Run { x: 12.0, y: ly, text: line, col: ink, halo: true });
        ly += LINE_PX;
    }
    let bh = (h * 0.22).clamp(80.0, 240.0);
    let by = ly + 4.0;
    l.bar = Some((14.0, by, 14.0, bh));
    let labels = ["1 the most", "0.8", "0.6", "0.4", "0.2", "0 none"];
    for (i, lab) in labels.iter().enumerate() {
        l.runs.push(Run { x: 34.0, y: by + bh * i as f32 / 5.0 - 5.0, text: lab.to_uppercase(), col: ink, halo: true });
    }
    ly = by + bh + 10.0;
    let ncols = ((LEGEND_PX - 12.0) / ADV) as usize;
    for n in kind_notes() {
        for line in wrap(&n.to_uppercase(), ncols) {
            l.runs.push(Run { x: 12.0, y: ly, text: line, col: dim, halo: true });
            ly += LINE_PX;
        }
    }
    let (shown, top) = kind_page(view, k, ly);
    let mut sy = top;
    for line in shown {
        l.runs.push(Run { x: 12.0, y: sy, text: line, col: ink, halo: true });
        sy += LINE_PX;
    }
}
