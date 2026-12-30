// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Vug (CODEX §2), seam shared-core — the document's Make held against the design (MAKE-VERIFY, LEDGER SR1955).
//!
//! `setup [under=<mm>]` says how the stock stands on the machine: `under`, how much is free beneath it (a spoil board to spare, the gap
//! between parallels), where a drill's point may come through; without it, nothing.
//!
//! Replay holds every operation against the machine and the setup by arithmetic (make_core's `setup_check`), at every edit. What takes
//! longer, cutting the stock and the finished part in simulation, is [`check_make`], which a caller runs under its own limits, as a
//! study is; only that gives a [`Checked`] program.

use alloc::string::String;
use alloc::vec::Vec;

use crate::replay::Replay;
use crate::{Doc, Stmt};
/// The types a face draws and shows (it names make_core through the document: no dependency of its own).
pub use make_core;
/// Where a side's frame stands in the design: what a face draws its program by.
pub use brep_core::Frame as Place;

use make_core::{Checked, Forecast, Limits, Machine, Op, Program, Refusal, Setup};

/// How finely [`check_make`] meshes the finished part, in mm: its [`Limits::part_err`] in [`limits`]. The meshing is brep_core's, neither
/// counted in the forecast nor stopped by the watch: at 0.02 the largest kept part (the hand wheel) takes it 8 s, at 0.01 it took 24.
pub const MAKE_CHORD: f64 = 0.02;

/// One operation's own moves in the document's program: its statement and `from..to` in `Replay::program`'s moves.
#[derive(Clone, Debug, PartialEq)]
pub struct OpMoves {
    pub line: u32,
    pub id: String,
    pub on: String,
    pub from: usize,
    pub to: usize,
}

/// Why the document's program is not checked: the operation at fault (line 0 and no name: no one operation's) and the refusal.
#[derive(Clone, Debug, PartialEq)]
pub struct MakeFault {
    pub line: u32,
    pub id: String,
    pub refusal: Refusal,
}

impl MakeFault {
    /// The refusal as a sentence, its operation named first.
    pub fn words(&self) -> String {
        let w = crate::words::make_words(&self.refusal);
        if self.id.is_empty() { w } else { alloc::format!("{}: {w}", self.id) }
    }
}

/// What a person is asked before the program is run, in sentences: the face that arms a program shows them (HELM-CHECKED SR1962).
pub fn ask_words(a: &make_core::Ask) -> Vec<String> {
    use make_core::Ask;
    let n = crate::follow::mm;
    match a {
        Ask::FirstRun { .. } => alloc::vec!["this program has not been run before; run it once in the air, above the work".into()],
        Ask::ToolChange { at, tool } => alloc::vec![alloc::format!("move {} changes to tool {tool}; have it ready, and its length measured", at + 1)],
        Ask::PowerAbove { at, value, threshold } => alloc::vec![alloc::format!("move {} asks for {}, above the {} this machine asks about; see that it can", at + 1, n(*value), n(*threshold))],
        Ask::NotChecked { what, .. } => core::iter::once("these were not checked, and are for you to see to:".into()).chain(what.iter().cloned()).collect(),
    }
}

/// The limits a check runs under when a caller has no reason for others: 16 million nodes (64 MB a lattice) and `work` node distances.
pub fn limits(work: u64) -> Limits {
    Limits { cell: None, max_cells: 1 << 24, max_work: work, part_err: MAKE_CHORD, of: None }
}

/// The document as Helm is asked about it (HELM-CHECKED, LEDGER SR1962): a digest of its whole text as [`crate::write`] gives it, every
/// statement, what cuts and what does not, of the lines the statements stand on, and of a machine library's own statements, which the
/// text only names. Any difference is another document, also one that changes no move. A comment at the end of a line is not in a document
/// once it is read, so it is not in this either.
pub fn source(doc: &Doc) -> u64 {
    let mut t = crate::write(doc);
    for l in &doc.lines {
        t.push_str(&alloc::format!(" {l}"));
    }
    for s in &doc.stmts {
        if let Stmt::Machine(m) = s.plain() {
            for l in m.lib.iter().flat_map(|l| l.stmts.iter()) {
                t.push_str(&crate::write::stmt_text(l));
                t.push('\n');
            }
        }
    }
    make_core::program::digest_of(t.as_bytes())
}

/// What makes a check take more than two seconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Long {
    /// Laying the part out in triangles, which hears no stop once begun.
    pub meshing: bool,
    /// The cutting, which does.
    pub cutting: bool,
}

/// About 15 ns each on the machine it was measured on: two seconds of node distances.
const TWO_SECONDS: u64 = 130_000_000;
/// The places on a face round both ways past which a cut across it takes brep_core seconds: 8064 took 30 s and 14256 34 s, 2268 a tenth
/// of one, and without a cut across it 8064 took 1.4 (tests/make_check.rs, `measure_the_meshing_of_every_kept_part`).
const CUT_ACROSS: usize = 3000;

/// Whether the check will take more than two seconds, said before it is begun: read off the body's faces and the program's moves, with
/// neither meshing nor cutting done.
pub fn long(doc: &Doc, r: &Replay, limits: &Limits) -> Long {
    use brep_core::{Curve, Surface};
    let n = |r: f64, span: f64| libm::ceil(libm::fabs(span) / (2.0 * libm::acos(1.0 - (0.5 * MAKE_CHORD / r).min(1.0)))) as usize;
    let slow = |b: &brep_core::Brep| {
        b.faces.iter().any(|f| {
            let Some(uv) = f.uv else { return false };
            let plain = |ce: &u32| matches!(b.edges[b.coedges[*ce as usize].edge as usize].curve, Curve::Line { .. } | Curve::Circle { .. });
            let crossed = core::iter::once(&f.outer).chain(&f.inner).any(|l| !b.loops[*l as usize].coedges.iter().all(plain));
            let (u, v) = (uv.u1 - uv.u0, uv.v1 - uv.v0);
            let places = match f.surface {
                Surface::Torus { major, minor, .. } => n(major + minor, u) * n(minor, v),
                Surface::Sphere { r, .. } => n(r, u) * n(r, v),
                _ => 0,
            };
            crossed && places > CUT_ACROSS
        })
    };
    let homes: Vec<&str> = r.op_moves.iter().chain(r.later.iter().flat_map(|s| &s.op_moves)).map(|o| body_of(doc, &o.on)).collect();
    let cutting = match (&r.program, crate::machine_of(doc)) {
        (Some(p), Some(m)) => make_core::forecast(p, &m, &setup_of(doc), &[], limits, doc.tol).is_ok_and(|f| f.work > TWO_SECONDS),
        _ => false,
    };
    let cutting = cutting || (0..r.later.len()).any(|k| later(doc, r, k, &mut |p, m, u, a| make_core::forecast_after(p, m, u, a, &[], limits, doc.tol)).is_some_and(|f| f.is_ok_and(|f| f.work > TWO_SECONDS)));
    Long { meshing: r.bodies.iter().any(|b| homes.contains(&b.id.as_str()) && slow(&b.brep)), cutting }
}

/// The document's `setup` (all of it absent: nothing free under the stock).
pub fn setup_of(doc: &Doc) -> Setup {
    // MAKE-SIDES (SR1964): the first side's.
    setup_in(&doc.stmts[..crate::sides::ranges(doc)[0].2])
}

/// The setup one side's own statements make.
pub(crate) fn setup_in(stmts: &[Stmt]) -> Setup {
    let mut u = stmts.iter().find_map(|s| if let Stmt::Setup(u) = s.evaluated() { Some(u.clone()) } else { None }).unwrap_or_default();
    // MAKE-HOLDER (SR1963).
    for s in stmts {
        match s.evaluated() {
            Stmt::Holder(k) => u.holders.push(k.clone()),
            Stmt::Nose(n) => u.nose.extend(n),
            _ => {}
        }
    }
    // MAKE-PRINT (SR1961): what a printed part is held to stands on the slice itself.
    u.print = stmts.iter().find_map(|s| if let Stmt::From { op: crate::follow::FromOp::Slice { print, .. }, .. } = s.evaluated() { Some(*print) } else { None });
    u
}

/// The body the statement `id` stands in now: the statement that opened it, or the boolean that took it.
pub(crate) fn body_of<'d>(doc: &'d Doc, id: &'d str) -> &'d str {
    let mut at = id;
    // Every step goes to an earlier statement, or from a body to the one later boolean that took it.
    for _ in 0..2 * doc.stmts.len() + 1 {
        let Some(s) = doc.stmts.iter().map(|s| s.evaluated()).find(|s| s.id() == Some(at)) else { return at };
        let next = match s {
            Stmt::Combined { into, .. } => Some(into),
            Stmt::Referenced { edit, .. } => match &**edit {
                Stmt::Fillet { on, .. } | Stmt::Chamfer { on, .. } => Some(on),
                _ => None,
            },
            Stmt::Fillet { on, .. } | Stmt::Chamfer { on, .. } | Stmt::Shell { on, .. } | Stmt::Hole { on, .. } => Some(on),
            Stmt::Pattern { of, .. } | Stmt::Mirror { of, join: true, .. } => Some(of),
            Stmt::Thread { on, .. } => Some(on), // MAKE-THREAD-CUT (SR1968)
            _ => None,
        };
        let taken = || doc.stmts.iter().find_map(|s| match s.evaluated() {
            Stmt::Boolean { id, a, b, .. } if a == at || b == at => Some(id),
            _ => None,
        });
        match next.or_else(taken) {
            Some(n) => at = n,
            None => return at,
        }
    }
    at
}

/// The document's program with the machine and the part's triangles, or why there is none to check.
fn taken(doc: &Doc, r: &Replay) -> Result<(Machine, Program, Vec<[make_core::Vec3; 3]>), MakeFault> {
    let p = r.program.clone().ok_or(none("no program"))?;
    let m = crate::machine_of(doc).ok_or(none("no program"))?;
    Ok((m, p, part(doc, r, &r.op_moves, r.make_at)?))
}

fn none(what: &'static str) -> MakeFault {
    MakeFault { line: 0, id: String::new(), refusal: Refusal::NotCheckable { what } }
}

/// The finished part the operations `ops` cut, as triangles in the frame `at`; None: the design's.
fn part(doc: &Doc, r: &Replay, ops: &[OpMoves], frame: Option<brep_core::Frame>) -> Result<Vec<[make_core::Vec3; 3]>, MakeFault> {
    let mut bodies: Vec<&str> = ops.iter().map(|o| body_of(doc, &o.on)).collect();
    bodies.sort_unstable();
    bodies.dedup();
    let [one] = bodies[..] else { return Err(none("several parts")) };
    let b = r.bodies.iter().find(|b| b.id == one).ok_or(none("no part"))?;
    let t = brep_core::tessellate(&b.brep, MAKE_CHORD, doc.tol).map_err(|_| none("part not meshed"))?;
    // In the program's own frame, where it has one.
    let at = |i: u32| {
        let q = t.mesh.positions[i as usize];
        frame.map_or(q, |f| {
            let (x, y, z) = f.local(q);
            brep_core::Vec3::new(x, y, z)
        })
    };
    Ok(t.mesh.triangles.iter().map(|t| [at(t[0]), at(t[1]), at(t[2])]).collect())
}

/// MAKE-SIDES (SR1964): `f` told the later side `k`: its program, its machine, its setup and what it stands on. None where a side before
/// it, or it, has no program.
fn later<T>(doc: &Doc, r: &Replay, k: usize, f: &mut dyn FnMut(&Program, &Machine, &Setup, &make_core::After) -> T) -> Option<T> {
    let side = &r.later[k];
    let first = (crate::machine_of(doc)?, setup_of(doc));
    let mut before = Vec::new();
    // (A first side with nothing to cut leaves its stock as it is.)
    let still = Program::new(first.0.units);
    let program = match &r.program {
        Some(p) => p,
        None if r.op_moves.is_empty() && !r.failures.iter().any(|f| f.line < side.line) => &still,
        None => return None,
    };
    before.push(make_core::Before { program, machine: &first.0, setup: &first.1, to: crate::sides::carry(&side.at, r.make_at.as_ref()) });
    for b in &r.later[..k] {
        before.push(make_core::Before { program: b.program.as_ref()?, machine: &b.machine, setup: &b.setup, to: crate::sides::carry(&side.at, Some(&b.at)) });
    }
    let names: Vec<&str> = core::iter::once("the first side").chain(r.later[..k].iter().map(|s| s.id.as_str())).collect();
    let said = [alloc::format!("{} is taken to have been run to its end, and the part to be set down for side {} just so: {}", names.join(", then "), side.id, side.said)];
    Some(f(side.program.as_ref()?, &side.machine, &side.setup, &make_core::After { before: &before, said: &said }))
}

/// Every side held in turn, the first as [`check_make`] holds it, each later one against what the ones before it left (MAKE-SIDES SR1964): a
/// [`Checked`] each, in order, or the first refusal. A document of one side gives one.
pub fn check_sides(doc: &Doc, r: &Replay, limits: &Limits, watch: &mut dyn FnMut(f64) -> bool) -> Result<Vec<Checked>, MakeFault> {
    let n = 1.0 + r.later.len() as f64;
    let mut out = Vec::new();
    // A first side that cuts nothing has nothing to check.
    if r.program.is_some() || r.later.is_empty() || !r.op_moves.is_empty() || !r.failures.is_empty() {
        out.push(check_make_watched(doc, r, limits, &mut |f| watch(f / n))?);
    }
    let limits = &Limits { of: Some(source(doc)), ..*limits };
    // A side whose line itself was refused is not among them: what would be cut after it is not known.
    if r.later.len() + 1 != crate::sides::ranges(doc).len() {
        return Err(none("no program"));
    }
    for (k, side) in r.later.iter().enumerate() {
        let part = part(doc, r, &side.op_moves, Some(side.at))?;
        let done = |f: f64| (1.0 + k as f64 + f) / n;
        let c = later(doc, r, k, &mut |p, m, u, a| make_core::verify_after(p, m, u, a, &part, limits, doc.tol, &mut |f| watch(done(f)))).ok_or(none("no program"))?;
        out.push(c.map_err(|e| blamed(&side.op_moves, e))?);
    }
    Ok(out)
}

/// What [`check_make`] would take, before it is made.
pub fn forecast_make(doc: &Doc, r: &Replay, limits: &Limits) -> Result<Forecast, MakeFault> {
    let (m, p, part) = taken(doc, r)?;
    make_core::forecast(&p, &m, &setup_of(doc), &part, limits, doc.tol).map_err(|e| blame(r, e))
}

/// The document's program held against its stock, its setup and the finished part: every operation cuts one body, and its body is the
/// part as the document leaves it. The first refusal names the operation whose move it is.
pub fn check_make(doc: &Doc, r: &Replay, limits: &Limits) -> Result<Checked, MakeFault> {
    check_make_watched(doc, r, limits, &mut |_| true)
}

/// [`check_make`], its share done told to `watch`, which stops it by saying no (`Refusal::Stopped`).
pub fn check_make_watched(doc: &Doc, r: &Replay, limits: &Limits, watch: &mut dyn FnMut(f64) -> bool) -> Result<Checked, MakeFault> {
    let (m, p, part) = taken(doc, r)?;
    let limits = &Limits { of: Some(source(doc)), ..*limits };
    make_core::verify_watched(&p, &m, &setup_of(doc), &part, limits, doc.tol, watch).map_err(|e| blame(r, e))
}

/// `e` with the operation whose move it names, its moves counted from that operation's first.
fn blame(r: &Replay, e: Refusal) -> MakeFault {
    blamed(&r.op_moves, e)
}

fn blamed(ops: &[OpMoves], mut e: Refusal) -> MakeFault {
    let o = e.at_mut().and_then(|at| {
        let o = ops.iter().find(|o| (o.from..o.to).contains(at))?;
        *at -= o.from;
        Some(o)
    });
    MakeFault { line: o.map_or(0, |o| o.line), id: o.map_or(String::new(), |o| o.id.clone()), refusal: e }
}

/// What a person is told where a contour's way down is not the one it was before CONTOUR-RAMP (SR1955): a saved document whose tool says
/// nothing about its centre, its start in the stock.
pub(crate) fn ramp_note(op: &Op, m: &Machine, p: &Program, tol: make_core::Tol) -> Option<String> {
    let Op::Contour { tool, .. } = op else { return None };
    let mut cc = m.clone();
    let t = cc.tools.iter_mut().find(|t| t.number == *tool && t.centre_cutting.is_none())?;
    t.centre_cutting = Some(true);
    if make_core::generate(op, &cc, tol).ok()?.moves == p.moves {
        return None;
    }
    Some(alloc::format!(
        "tool {tool} goes down along the outline at a slope here, where it was once fed straight down: the start is in solid stock, and the tool is not said to cut at its centre; if it does, write cc=yes on the tool's line and it goes straight down again"
    ))
}

/// The moves of `ops` one after another, each with the tool the one before left in the spindle; where one tool does several, the spindle
/// runs through (MAKE-FOLLOW SR1957). One operation: make_core's own program of it.
pub(crate) fn generate_all(ops: &[Op], m: &Machine, tol: make_core::Tol) -> Result<Program, Refusal> {
    use make_core::Move;
    let mut whole = Program::new(m.units);
    let mut m = m.clone();
    for op in ops {
        let p = make_core::generate(op, &m, tol)?;
        for mv in &p.moves {
            if let Move::ToolChange { tool } = mv {
                m.loaded = Some(*tool);
            }
        }
        append(&mut whole, p);
    }
    Ok(whole)
}

/// `p` after `whole`; where one tool does both, the spindle runs through.
pub(crate) fn append(whole: &mut Program, mut p: Program) {
    use make_core::{Move, Spin};
    if whole.moves.last() == Some(&Move::Spindle(Spin::Off)) && matches!(p.moves.first(), Some(Move::Spindle(_))) {
        whole.moves.pop();
        p.moves.remove(0);
    }
    whole.moves.append(&mut p.moves);
}
