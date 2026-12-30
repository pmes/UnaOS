// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Vug — shared-core (the face core) — the make view (MAKE-VERIFY, LEDGER SR1955): the document's program drawn over the part,
//! what the check of it said, and what was not checked. Holds no geometry and no figure of its own: doc_core's `make` checks, make_core's
//! program is drawn as it stands.
//!
//! `q` opens it on the document's program and leaves one [`Job`], the check, which the face runs off its input path as it runs a study;
//! `q` again or Esc closes it and stops the check. A line down the left says how it stands; under it, a sentence each, what a passed
//! check did not look at. The model may be turned meanwhile. A document changed since says so instead of its old answer.
//!
//! The path: fast moves pale, cutting moves in the active colour, where the part hides them darker.

use crate::raster::{self, Frame as Raster, rgba};
use crate::sketch::{ACTIVE, FieldKey, INK, REFUSED};
use crate::study::paint::wrap;
use crate::view::{Face, View};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use doc_core::make::{Long, MakeFault, check_sides, limits, long};
use doc_core::{Doc, replay};
use doc_core::make::make_core::{self, Checked, Move, Refusal, Vec3};

/// The check to run: the document as it was when `q` was pressed, and how much it may take (node distances).
#[derive(Clone, Debug, PartialEq)]
pub struct Job {
    pub doc: Doc,
    pub work: u64,
}

/// How the program stands.
#[derive(Clone, Debug)]
pub enum Said {
    /// Being checked; the share done.
    Checking(f64),
    Checked(Checked),
    /// MAKE-SIDES (SR1964): a program a side, in order, each with the side's name.
    Sides(Vec<(String, Checked)>),
    Refused(String),
}

/// The open make view.
#[derive(Clone, Debug)]
pub struct Shown {
    pub doc: Doc,
    pub moves: Vec<Move>,
    /// Where a job's program is not what it was, in the document's own sentences.
    pub notes: Vec<String>,
    /// What of its check takes more than two seconds, said before it is begun (HELM-CHECKED SR1962).
    pub long: Long,
    pub said: Said,
}

/// The make view's place in the [`View`]: what is shown, the job it left, and what the face allows a check (node distances; set by the
/// host, [`WORK`] without one).
#[derive(Clone, Debug)]
pub struct Make {
    pub shown: Option<Shown>,
    job: Option<Job>,
    pub work: u64,
}

/// A check's allowance where the host sets none: about 15 ns each on the machine it was measured on, so half a minute.
pub const WORK: u64 = 1 << 31;

impl Default for Make {
    fn default() -> Make {
        Make { shown: None, job: None, work: WORK }
    }
}

impl Make {
    /// The check the view left, taken by the face that runs it.
    pub fn take_job(&mut self) -> Option<Job> {
        self.job.take()
    }

    /// Whether `job`'s answer is still waited for: the face stops a check nobody waits for.
    pub fn wants(&self, job: &Job) -> bool {
        self.shown.as_ref().is_some_and(|s| matches!(s.said, Said::Checking(_)) && s.doc == job.doc)
    }

    /// The share of the running check done.
    pub fn progress(&mut self, done: f64) {
        if let Some(Shown { said: Said::Checking(f), .. }) = &mut self.shown {
            *f = done;
        }
    }

    /// What `job` gave.
    pub fn finish(&mut self, job: &Job, out: Result<Vec<Checked>, MakeFault>) {
        if !self.wants(job) {
            return;
        }
        if let Some(s) = &mut self.shown {
            s.said = match out {
                Ok(mut c) if c.len() == 1 && names(&job.doc).len() == 1 => Said::Checked(c.remove(0)),
                // The last ones, where the first side cuts nothing.
                Ok(c) => {
                    let n = names(&job.doc);
                    Said::Sides(n[n.len() - c.len().min(n.len())..].iter().cloned().zip(c).collect())
                }
                Err(e) => Said::Refused(e.words()),
            };
        }
    }
}

/// THE CHECK, run wherever the face runs its jobs; `watch` hears the share done and stops it by saying no.
pub fn execute(job: &Job, watch: &mut dyn FnMut(f64) -> bool) -> Result<Vec<Checked>, MakeFault> {
    let r = replay(&job.doc, job.doc.tol);
    check_sides(&job.doc, &r, &limits(job.work), watch)
}

/// How long one of brep_core's looks takes (`brep_core::meshwork`), in nanoseconds: measured 2026-12-30 on the cloud seat's machine, release, over 33 meshings of the kept
/// parts, 56 to 90 with the machine its own. The face's figure, and only for saying whether a person will wait.
pub const LOOK_NS: f64 = 75.0;

/// What the sides are called.
fn names(doc: &Doc) -> Vec<String> {
    let later = doc.stmts.iter().filter_map(|s| if let doc_core::Stmt::Side(s) = s.plain() { Some(format!("side {}", s.id)) } else { None });
    core::iter::once("the first side".to_string()).chain(later).collect()
}

/// A later side's moves where the part stands in the design, its arcs in short straight ways, begun by nothing drawn.
fn laid(moves: &[Move], f: &doc_core::make::Place) -> Vec<Move> {
    let mut out = alloc::vec![Move::Home];
    let mut from: Option<Vec3> = None;
    for mv in moves {
        match mv {
            Move::Rapid { to } => out.push(Move::Rapid { to: f.at(to.x, to.y, to.z) }),
            Move::Linear { to, feed } | Move::Arc { to, feed, .. } => {
                let ways = from.map_or(alloc::vec![*to, *to], |a| if matches!(mv, Move::Arc { .. }) { points(mv, a, *to) } else { alloc::vec![a, *to] });
                out.extend(ways[1..].iter().map(|q| Move::Linear { to: f.at(q.x, q.y, q.z), feed: *feed }));
            }
            Move::Thread { to, pitch } => out.push(Move::Thread { to: f.at(to.x, to.y, to.z), pitch: *pitch }),
            _ => continue,
        }
        if let Move::Rapid { to } | Move::Linear { to, .. } | Move::Arc { to, .. } | Move::Thread { to, .. } = mv {
            from = Some(*to);
        }
    }
    out
}

/// The view's keys: `q` opens the view (with no tool, pull, sketch or study open) or closes it; Esc closes it.
pub fn key<X: Face>(view: &mut View<X>, k: &str) -> Option<bool> {
    if view.make.shown.is_some() {
        if k == "q" || FieldKey::of(k) == Some(FieldKey::Escape) {
            view.make.shown = None;
            view.make.job = None;
            return Some(true);
        }
        return None;
    }
    let d = &view.design;
    if k != "q" || d.pull.is_some() || d.face.is_some() || view.shell.is_some() || view.fillet.is_some() || view.hole.is_some() || view.grid.is_some() || view.thread.is_some() || view.study.open {
        return None;
    }
    let doc = d.journal.doc.clone();
    let r = replay(&doc, doc.tol);
    let ops = |id: &str| doc.stmts.iter().any(|s| matches!(s.plain(), doc_core::Stmt::Op { id: o, .. } | doc_core::Stmt::From { id: o, .. } if o == id) || matches!(s.plain(), doc_core::Stmt::Side(d) if d.id == id));
    let mut notes: Vec<String> = r.notes.iter().filter(|n| ops(&n.1)).map(|n| format!("{}: {}", n.1, n.2)).collect();
    let long = long(&doc, &r, &limits(view.make.work));
    // MAKE-SIDES (SR1964): every side is made or none is shown; a first side may cut nothing.
    let sided = !r.later.is_empty() || names(&doc).len() > 1;
    let whole = r.program.filter(|_| !sided || !r.failures.iter().any(|f| ops(&f.id)));
    let whole = whole.or_else(|| (sided && r.op_moves.is_empty() && !r.failures.iter().any(|f| ops(&f.id))).then(|| make_core::Program::new(make_core::Units::Mm)));
    let (moves, said) = match whole {
        Some(p) => {
            view.make.job = Some(Job { doc: doc.clone(), work: view.make.work });
            // Drawn where the part stands.
            let mut moves = p.moves;
            if let Some(f) = r.make_at {
                for mv in &mut moves {
                    if let Some(to) = mv.place_mut() {
                        *to = f.at(to.x, to.y, to.z);
                    }
                }
            }
            let mut moves = few_layers(moves, &mut notes);
            for s in &r.later {
                moves.extend(laid(s.program.as_ref().map_or(&[], |p| &p.moves), &s.at));
            }
            (moves, Said::Checking(0.0))
        }
        None => {
            let why = r.failures.iter().find(|f| ops(&f.id)).map(|f| format!("{}: {}", f.id, f.fault.words()));
            let none = MakeFault { line: 0, id: String::new(), refusal: Refusal::NotCheckable { what: "no program" } };
            (Vec::new(), Said::Refused(why.unwrap_or_else(|| none.words())))
        }
    };
    view.make.shown = Some(Shown { doc, moves, notes, long, said });
    Some(true)
}

/// How many of a printed part's layers are drawn at most.
const LAYERS: usize = 25;

/// A printed part's beads as they are drawn: one layer in several, no more than [`LAYERS`], the last one with them, and none of the ways
/// between beads. Any other program as it is.
fn few_layers(moves: Vec<Move>, notes: &mut Vec<String>) -> Vec<Move> {
    let starts: Vec<usize> = (0..moves.len()).filter(|&i| matches!(&moves[i], Move::Comment(c) if c.starts_with("layer "))).collect();
    if !moves.iter().any(|m| matches!(m, Move::Extrude { .. })) || starts.is_empty() {
        return moves;
    }
    let every = starts.len().div_ceil(LAYERS);
    if every > 1 {
        notes.push(format!("one layer in {every} is drawn, of {}", starts.len()));
    }
    let mut out = Vec::new();
    for (k, &a) in starts.iter().enumerate() {
        if (starts.len() - 1 - k) % every != 0 {
            continue;
        }
        // (The filament is drawn back where the layer below ended: before the first way, nothing.)
        let (mut from, mut here) = (None, false);
        for m in &moves[a..starts.get(k + 1).copied().unwrap_or(moves.len())] {
            match m {
                // The way to a bead: nothing is drawn to where it starts.
                Move::Rapid { to } => (from, here) = (Some(*to), true),
                Move::Extrude { .. } if here => {
                    if let Some(to) = from.take() {
                        out.extend([Move::Home, Move::Rapid { to }]);
                    }
                    out.push(m.clone());
                }
                _ => {}
            }
        }
        out.push(Move::Home);
    }
    out
}

/// The lines down the left: (the sentence, whether it is a refusal).
pub fn lines<X: Face>(view: &View<X>) -> Vec<(String, bool)> {
    let Some(s) = &view.make.shown else { return Vec::new() };
    if s.doc != view.design.journal.doc {
        return alloc::vec![("the document has changed since; q twice makes the program again".to_string(), true)];
    }
    let mut out = Vec::new();
    match &s.said {
        Said::Checking(f) => {
            out.push((format!("making: checking the program against the stock and the part, {} percent", (f * 100.0) as u32), false));
            if s.long.cutting {
                out.push(("this check takes more than two seconds; Esc stops it".to_string(), false));
            }
            if s.long.meshing as f64 * LOOK_NS > 2e9 {
                out.push(("laying this part out takes more than two seconds; Esc stops it".to_string(), false));
            }
        }
        Said::Refused(w) => out.push((format!("no program: {w}"), true)),
        Said::Checked(c) => passed(&mut out, c),
        Said::Sides(all) => {
            for (name, c) in all {
                out.push((format!("{name}:"), false));
                passed(&mut out, c);
            }
        }
    }
    out.extend(s.notes.iter().map(|n| (n.clone(), false)));
    out
}

/// What a passed check says, and what it did not look at.
fn passed(out: &mut Vec<(String, bool)>, c: &Checked) {
    let mm3 = |v: f64| doc_core::f64_text(libm::round(v));
    let min = libm::ceil(c.stats().time_s / 60.0).max(1.0);
    if c.laid() > 0.0 {
        out.push((format!("checked: {} moves, at most {min} min of moving, {} mm3 of plastic", c.program().moves.len(), mm3(c.laid())), false));
    } else {
    out.push((format!("checked: {} moves, at most {min} min of moving, {} mm3 off, {} mm3 left on beyond the part", c.program().moves.len(), mm3(c.removed()), mm3(c.left())), false));
    }
    out.push(("not checked:".to_string(), false));
    out.extend(c.unchecked().iter().map(|w| (format!("- {w}"), false)));
}

/// The path over the part, then the lines.
pub fn overlay<X: Face>(view: &View<X>, fr: &mut Raster) {
    let Some(s) = &view.make.shown else { return };
    path(view, fr, &s.moves);
    let cols = (fr.width as usize * 2 / 3 / 8).max(24);
    let mut y = 20.0;
    for (w, bad) in lines(view) {
        for l in wrap(&w.to_uppercase(), cols) {
            raster::text(fr, &l, 6.0, y, rgba(if bad { REFUSED } else { INK }));
            y += 12.0;
        }
    }
}

fn path<X: Face>(view: &View<X>, fr: &mut Raster, moves: &[Move]) {
    let eye = [view.camera.eye.x as f64, view.camera.eye.y as f64, view.camera.eye.z as f64];
    let dim = |c: [u8; 4], n: u16, d: u16| [(c[0] as u16 * n / d) as u8, (c[1] as u16 * n / d) as u8, (c[2] as u16 * n / d) as u8, 255];
    let (feed, fast) = (rgba(ACTIVE), dim(rgba(INK), 2, 3));
    // One pixel's answer: whether the part is before the point there.
    let at = |p: Vec3| -> Option<((f32, f32), bool)> {
        let (x, y) = view.project_f64([p.x, p.y, p.z])?;
        if !(x >= 0.0 && y >= 0.0 && x < fr.width as f64 && y < fr.height as f64) {
            return Some(((x as f32, y as f32), false));
        }
        let (r, u) = (view.ray_f64(x, y).1, fr.inv_z[y as usize * fr.width as usize + x as usize] as f64);
        let v = [p.x - eye[0], p.y - eye[1], p.z - eye[2]];
        let depth = (v[0] * r[0] + v[1] * r[1] + v[2] * r[2]) / (r[0] * r[0] + r[1] * r[1] + r[2] * r[2]);
        Some(((x as f32, y as f32), u > 0.0 && depth > 1.0 / u + 1e-3 * depth))
    };
    let mut segs: Vec<((f32, f32), (f32, f32), [u8; 4])> = Vec::new();
    let mut from: Option<Vec3> = None;
    for mv in moves {
        let (to, col) = match mv {
            Move::Rapid { to } => (*to, fast),
            Move::Linear { to, .. } | Move::Arc { to, .. } | Move::Extrude { to, .. } | Move::Thread { to, .. } => (*to, feed),
            Move::Home => {
                from = None;
                continue;
            }
            _ => continue,
        };
        let Some(a) = from.replace(to) else { continue };
        let pts = points(mv, a, to);
        let mut last = at(pts[0]);
        for q in &pts[1..] {
            let next = at(*q);
            if let (Some((p, h0)), Some((q, h1))) = (last, next) {
                segs.push((p, q, if h0 && h1 { dim(col, 2, 5) } else { col }));
            }
            last = next;
        }
    }
    // What is hidden first, so that what is seen lies over it.
    for hidden in [true, false] {
        for (a, b, c) in &segs {
            if (*c == dim(feed, 2, 5) || *c == dim(fast, 2, 5)) == hidden {
                raster::line(fr, *a, *b, *c);
            }
        }
    }
}

/// The points a move is drawn through: a straight one in eighths, so that it is hidden where the part hides it; an arc every 7.5 degrees.
fn points(mv: &Move, a: Vec3, b: Vec3) -> Vec<Vec3> {
    if let Move::Arc { centre, cw, .. } = mv {
        let (dx, dy) = (a.x - centre.x, a.y - centre.y);
        let r = libm::hypot(dx, dy);
        let sweep = make_core::plan::arc_sweep(make_core::Vec2::new(a.x, a.y), make_core::Vec2::new(b.x, b.y), *centre, *cw, make_core::Tol::DEFAULT);
        let n = libm::ceil(sweep / 0.1309).max(1.0) as usize;
        let a0 = libm::atan2(dy, dx);
        let dir = if *cw { -1.0 } else { 1.0 };
        return (0..=n)
            .map(|k| {
                let t = k as f64 / n as f64;
                let (s, c) = libm::sincos(a0 + dir * sweep * t);
                Vec3::new(centre.x + r * c, centre.y + r * s, a.z + (b.z - a.z) * t)
            })
            .collect();
    }
    (0..=8).map(|k| a.lerp(b, k as f64 / 8.0)).collect()
}
