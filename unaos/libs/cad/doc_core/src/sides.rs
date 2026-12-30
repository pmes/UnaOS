// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Vug (CODEX §2), seam shared-core — the document's Make, side by side: every operation in the setup it is cut in (MAKE-SIDES,
//! LEDGER SR1964).
//!
//! `side <id> down=<flat face's word> | up=[x y z] zero=[x y z] [x=[x y z]] [stop=<flat face's word>] [under=<mm>]`
//!
//! What stands after the line, until the next one, belongs to that side: operations, clamps, holders, and a machine of its own with its
//! axes and tools where it is cut on another. What stands before the first such line is the first side, whose frame is the design's own (a
//! lathe's or a printer's, its own). Without a machine line the machine of the side before goes on: its tools and their holders, not its
//! clamps.
//!
//! HOW THE PART IS SET DOWN. `down=` is the face it stands on, and nothing of it may reach lower; `up=` a way of the design that points up,
//! for a part with no flat face to stand on. `x=` is the way of the design that lies along the machine's X, laid flat; without it the
//! design's own x (its y, where x stands upright). `zero` is the point of the design where the machine is set to 0. That leaves nothing
//! open, and [`SideOut::said`] says it for a person: what is down, which way it lies, and how far the part reaches from zero on every
//! side. `stop=` names the face that goes against the stop or the fixed jaw; it must stand square to X or Y, and which side it is on is said.
//!
//! An operation reads its feature as the part stands: the body, the holes and the profiles are moved into the side's frame, and the code
//! that cuts the first side cuts this one. The arithmetic (floor, top, fast moves) is held to the box round the first side's stock as it
//! now lies; what is truly left in it is the check's to work out ([`crate::make::check_sides`]).

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use crate::follow::{Lent, mm, no};
use crate::hole::Holes;
use crate::replay::{BodyOut, Failure, Fault, Replay};
use crate::{Doc, Stmt, Tol};
use brep_core::{Brep, Frame, Surface, Vec3};
use brep_core::{Quat, Transform};
use make_core::{Carry, Machine, MachineKind, Move, Program, Setup, Stock, StockShape};
use sketch_core::Profile;

/// The statement's own fields.
#[derive(Clone, Debug, PartialEq)]
pub struct Side {
    pub id: String,
    /// The face it stands on, or the way that points up: one of the two.
    pub down: Option<String>,
    pub up: Option<[f64; 3]>,
    pub zero: [f64; 3],
    pub x: Option<[f64; 3]>,
    pub stop: Option<String>,
    pub under: f64,
}

/// A later side as replay made it.
#[derive(Clone, Debug)]
pub struct SideOut {
    pub id: String,
    pub line: u32,
    /// The machine with the box the first stock now lies in as its stock, and how the part stands.
    pub machine: Machine,
    pub setup: Setup,
    /// Some only when the side has an operation and every one was made.
    pub program: Option<Program>,
    pub op_moves: Vec<crate::make::OpMoves>,
    /// The machine's frame in the design.
    pub at: Frame,
    /// How the part is set down, in a sentence.
    pub said: String,
}

/// A side's own statements: its line (None: the first side) and the range of `Doc::stmts`.
pub(crate) fn ranges(doc: &Doc) -> Vec<(Option<&Side>, usize, usize)> {
    let mut out = alloc::vec![(None, 0, doc.stmts.len())];
    for (i, s) in doc.stmts.iter().enumerate() {
        if let Stmt::Side(d) = s.evaluated() {
            if let Some(l) = out.last_mut() {
                l.2 = i;
            }
            out.push((Some(d), i + 1, doc.stmts.len()));
        }
    }
    out
}

/// The motion that takes the design into `f`'s frame.
pub(crate) fn into(f: &Frame) -> Result<Transform, Fault> {
    // The rows of the turn are the frame's axes; its largest part first, so that nothing is divided by a small one.
    let m = [[f.x.x, f.x.y, f.x.z], [f.y.x, f.y.y, f.y.z], [f.z.x, f.z.y, f.z.z]];
    let t = [m[0][0] + m[1][1] + m[2][2], m[0][0] - m[1][1] - m[2][2], m[1][1] - m[0][0] - m[2][2], m[2][2] - m[0][0] - m[1][1]];
    let k = (1..4).fold(0, |k, i| if t[i] > t[k] { i } else { k });
    let (a, b, c) = (m[2][1] - m[1][2], m[0][2] - m[2][0], m[1][0] - m[0][1]);
    let (d, e, g) = (m[0][1] + m[1][0], m[0][2] + m[2][0], m[1][2] + m[2][1]);
    let [w, x, y, z] = [[1.0 + t[0], a, b, c], [a, 1.0 + t[1], d, e], [b, d, 1.0 + t[2], g], [c, e, g, 1.0 + t[3]]][k];
    let turn = Quat { x, y, z, w }.normalize().map_err(|_| no(String::from("this side's frame cannot be read")))?;
    Transform::new(turn, 1.0, -turn.rotate(f.o)).map_err(|_| no(String::from("this side's frame cannot be read")))
}

/// This side's points as the side `there` has them; None: that side's frame is the design's.
pub(crate) fn carry(here: &Frame, there: Option<&Frame>) -> Carry {
    let one = |p: Vec3| {
        there.map_or(p, |f| {
            let (x, y, z) = f.local(p);
            Vec3::new(x, y, z)
        })
    };
    let way = |v: Vec3| there.map_or(v, |f| Vec3::new(v.dot(f.x), v.dot(f.y), v.dot(f.z)));
    Carry { o: one(here.o), x: way(here.x), y: way(here.y), z: way(here.z) }
}

/// What replay lends to every side.
pub(crate) struct Whole<'a> {
    pub doc: &'a Doc,
    pub holes: &'a Holes,
    pub threads: &'a [crate::thread::ThreadOut],
    pub built: &'a dyn Fn(&str) -> bool,
    pub profile: &'a dyn Fn(&Stmt) -> Result<(Profile, Frame), Fault>,
    /// A face's place on a body by its word, as the statement at the index reads it.
    pub face: &'a dyn Fn(&Brep, &str, usize) -> Result<usize, Fault>,
}

fn fail(r: &mut Replay, line: u32, id: &str, fault: Fault) {
    r.failures.push(Failure { line, id: id.into(), fault });
}

/// The Make: every side's operations in order, each with the tool the one before left in the spindle.
pub(crate) fn make(r: &mut Replay, w: &Whole, tol: Tol) {
    let doc = w.doc;
    let first = crate::replay::machine_of(doc);
    let setup = crate::make::setup_of(doc);
    let all = ranges(doc);
    let mut at = None;
    let bodies = core::mem::take(&mut r.bodies);
    let lent = Lent { doc, bodies: &bodies, holes: w.holes, profile: w.profile, turn: None, threads: w.threads };
    let made = ops(r, &lent, w.built, first.clone(), &setup, (all[0].1, all[0].2), &mut at, tol);
    (r.program, r.op_moves, r.make_at) = (made.0, made.1, at);
    // The first stock, in the design.
    let stock = first.as_ref().and_then(|m| m.stock);
    let (mut machine, mut held) = (first, setup);
    for &(side, from, to) in &all[1..] {
        let Some(side) = side else { continue };
        let line = doc.line(from - 1);
        let own = crate::replay::machine_in(&doc.stmts[from..to]);
        let mut next = crate::make::setup_in(&doc.stmts[from..to]);
        next.under = side.under;
        if own.is_none() {
            // The holders stand on tools that go on; a line of this side for the same tool is said instead of the older one.
            let more: Vec<_> = held.holders.iter().filter(|k| !next.holders.iter().any(|n| n.tool == k.tool)).cloned().collect();
            next.holders.extend(more);
            if next.nose.is_empty() {
                next.nose = held.nose.clone();
            }
        }
        machine = own.or(machine).map(|mut m| {
            if let Some(more) = crate::replay::machine_more(&doc.stmts[from..to], &m) {
                m = more;
            }
            m
        });
        held = next.clone();
        let Some(m) = machine.as_mut() else {
            fail(r, line, &side.id, Fault::NoMachine);
            continue;
        };
        // What is in the spindle when another side is begun is not known here: every program loads its own, save where there is one tool.
        m.loaded = if let [one] = &m.tools[..] { Some(one.number) } else { None };
        let set = stand(side, from - 1, (from, to), w, &bodies, m, stock, r.make_at.as_ref(), tol);
        let (frame, said, turned) = match set {
            Ok(v) => v,
            Err(f) => {
                fail(r, line, &side.id, f);
                continue;
            }
        };
        let (mut none, turn) = (None, into(&frame).ok());
        let lent = Lent { doc, bodies: &turned, holes: w.holes, profile: w.profile, turn, threads: w.threads };
        let (program, op_moves) = ops(r, &lent, w.built, Some(m.clone()), &next, (from, to), &mut none, tol);
        r.later.push(SideOut { id: side.id.clone(), line, machine: m.clone(), setup: next, program, op_moves, at: frame, said });
    }
    r.bodies = bodies;
}

/// How the part stands on this side: its frame, the sentence, and every body moved into it; the machine is given the box of stock.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn stand(side: &Side, index: usize, range: (usize, usize), w: &Whole, bodies: &[BodyOut], m: &mut Machine, stock: Option<Stock>, first: Option<&Frame>, tol: Tol) -> Result<(Frame, String, Vec<BodyOut>), Fault> {
    if m.kind != MachineKind::Mill3 {
        return Err(no(String::from("only a mill cuts a part again from another side here; a lathe or a printer is the first side, so put it before this line, or in a document of its own")));
    }
    let on = w.doc.stmts[range.0..range.1].iter().find_map(|s| if let Stmt::Op { on, .. } | Stmt::From { on, .. } = s { Some(on.as_str()) } else { None });
    let Some(on) = on else { return Err(no(String::from("nothing is cut on this side; add an operation after its line, or take the line out"))) };
    let home = crate::make::body_of(w.doc, on);
    let body = &bodies.iter().find(|b| b.id == home).ok_or(Fault::Upstream(home.into()))?.brep;
    let flat = |word: &str| -> Result<(Vec3, Vec3), Fault> {
        let f = &body.faces[(w.face)(body, word, index)?];
        match f.surface {
            Surface::Plane { f: p, .. } => Ok((p.o, if f.reversed { -p.z } else { p.z })),
            _ => Err(no(alloc::format!("{word} is not flat, and a part is set down or set against a flat face; name another, or say which way is up with up="))),
        }
    };
    let v = |a: &[f64; 3]| Vec3::new(a[0], a[1], a[2]);
    let (up, foot) = match (&side.down, &side.up) {
        (Some(word), _) => {
            let (o, n) = flat(word)?;
            (-n, Some(o))
        }
        (None, Some(u)) => (v(u), None),
        (None, None) => return Err(no(String::from("nothing says which way is up on this side"))),
    };
    if !(up.mag() > tol.lin) {
        return Err(no(String::from("up= is the way of the design that points up on this side, as [0 0 -1]; give it a length")));
    }
    let up = up * (1.0 / up.mag());
    let x = side.x.as_ref().map(v).unwrap_or_else(|| if libm::fabs(up.x) < 0.9 { Vec3::new(1.0, 0.0, 0.0) } else { Vec3::new(0.0, 1.0, 0.0) });
    if up.cross(x).mag() <= 1e-6 * x.mag().max(tol.lin) {
        return Err(no(String::from("x= is the way of the design that lies along the machine's X, and this one points up or down, or nowhere; give one that lies flat")));
    }
    let at = Frame::new(v(&side.zero), up, x).map_err(Fault::Brep)?;
    let turn = into(&at)?;
    let mut out = Vec::with_capacity(bodies.len());
    for b in bodies {
        out.push(BodyOut { id: b.id.clone(), at: b.at.clone(), brep: b.brep.transformed(&turn).map_err(Fault::Brep)? });
    }
    // How far it reaches, off its mesh: a round's middle can lie lower than any corner.
    let mesh = brep_core::tessellate(body, 0.1, tol).map_err(|_| no(String::from("the body cannot be laid out to see how it stands; change its shape a little")))?.mesh;
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in &mesh.positions {
        let (x, y, z) = at.local(*p);
        for (i, q) in [x, y, z].into_iter().enumerate() {
            (lo[i], hi[i]) = (lo[i].min(q), hi[i].max(q));
        }
    }
    // A circle's own furthest points, which its mesh falls short of. A straight round wall, a cone or a flat reaches furthest on an edge.
    for e in &body.edges {
        let brep_core::Curve::Circle { f, r } = &e.curve else { continue };
        for (i, a) in [at.x, at.y, at.z].into_iter().enumerate() {
            let t = libm::atan2(a.dot(f.y), a.dot(f.x));
            for t in [t, t + core::f64::consts::PI] {
                let on = t + core::f64::consts::TAU * libm::ceil((e.t0 - t) / core::f64::consts::TAU - 1e-12);
                if on <= e.t1 + 1e-12 {
                    let q = (f.at(r * libm::cos(on), r * libm::sin(on), 0.0) - at.o).dot(a);
                    (lo[i], hi[i]) = (lo[i].min(q), hi[i].max(q));
                }
            }
        }
    }
    let about = if body.faces.iter().any(|f| matches!(f.surface, Surface::Torus { .. } | Surface::Sphere { .. })) { "about " } else { "" };
    if let (Some(o), Some(word)) = (foot, &side.down) {
        let z = at.local(o).2;
        if lo[2] < z - 10.0 * tol.lin {
            return Err(no(alloc::format!("the part cannot stand on {word}: some of it reaches {} mm lower; name the face it stands on, or say which way is up with up=", mm(z - lo[2]))));
        }
    }
    let way = |a: Vec3, with: &str, not: &str| {
        let named = [("x", Vec3::new(1.0, 0.0, 0.0)), ("y", Vec3::new(0.0, 1.0, 0.0)), ("z", Vec3::new(0.0, 0.0, 1.0))];
        named.iter().find_map(|(n, w)| match a.dot(*w) {
            d if d > 1.0 - 1e-12 => Some(alloc::format!("{with} the drawing's {n}")),
            d if d < -1.0 + 1e-12 => Some(alloc::format!("{not} the drawing's {n}")),
            _ => None,
        }).unwrap_or_else(|| alloc::format!("{with} the drawing's way [{} {} {}]", mm(a.x), mm(a.y), mm(a.z)))
    };
    let mut said = match &side.down {
        Some(word) => alloc::format!("the face {word} down"),
        None => alloc::format!("lying with{} upwards", way(at.z, "", " the other way of")),
    };
    said.push_str(&alloc::format!(", the machine's X running {} and its Y {}", way(at.x, "along", "against"), way(at.y, "along", "against")));
    if let Some(word) = &side.stop {
        let n = flat(word)?.1;
        let (a, b) = (n.dot(at.x), n.dot(at.y));
        let square = |v: f64| libm::fabs(v) > 1.0 - 1e-9;
        let which = match (square(a), square(b)) {
            (true, _) => ("X", a),
            (_, true) => ("Y", b),
            _ => return Err(no(alloc::format!("{word} does not stand square to the machine's X or Y on this side, so nothing can be set against it; name another, or turn the part with x="))),
        };
        said.push_str(&alloc::format!(", the face {word} against the stop on the {} side of {}", if which.1 > 0.0 { "high" } else { "low" }, which.0));
    }
    let z = side.zero;
    said.push_str(&alloc::format!(
        ", zero at the drawing's {} {} {}; from there the part reaches {about}X {} to {}, Y {} to {}, Z {} to {} mm",
        mm(z[0]), mm(z[1]), mm(z[2]), mm(lo[0]), mm(hi[0]), mm(lo[1]), mm(hi[1]), mm(lo[2]), mm(hi[2])
    ));
    m.stock = stock.map(|s| lying(&s, &carry(&at, first)));
    Ok((at, said, out))
}

/// The box round the first side's stock as it lies on this one.
fn lying(s: &Stock, to: &Carry) -> Stock {
    let (c, half) = match s.shape {
        StockShape::Box { size } => {
            let h = size * 0.5;
            (s.origin + h, [&to.x, &to.y, &to.z].map(|a| libm::fabs(a.x) * h.x + libm::fabs(a.y) * h.y + libm::fabs(a.z) * h.z))
        }
        // A disc's reach along a way is its radius by how much of the way lies across it.
        StockShape::Cylinder { radius, height } => {
            (s.origin + Vec3::new(0.0, 0.0, 0.5 * height), [&to.x, &to.y, &to.z].map(|a| libm::fabs(a.z) * 0.5 * height + radius * libm::hypot(a.x, a.y)))
        }
    };
    let (c, h) = (to.back(c), Vec3::new(half[0], half[1], half[2]));
    Stock { shape: StockShape::Box { size: h * 2.0 }, origin: c - h }
}

/// One side's operations: its program where every one was made, and each one's own moves in it.
#[allow(clippy::too_many_arguments)]
fn ops(r: &mut Replay, lent: &Lent, built: &dyn Fn(&str) -> bool, mut cur: Option<Machine>, setup: &Setup, range: (usize, usize), at: &mut Option<Frame>, tol: Tol) -> (Option<Program>, Vec<crate::make::OpMoves>) {
    let doc = lent.doc;
    let mt = make_core::Tol { lin: tol.lin, ang: tol.ang };
    let (mut program, mut all, mut moves): (Option<Program>, bool, Vec<crate::make::OpMoves>) = (None, true, Vec::new());
    let mut parted = false;
    for i in range.0..range.1 {
        let s = &doc.stmts[i];
        let (id, on) = match s {
            Stmt::Op { id, on, .. } | Stmt::From { id, on, .. } => (id, on),
            _ => continue,
        };
        let line = doc.line(i);
        let Some(m) = cur.as_mut() else {
            fail(r, line, id, Fault::NoMachine);
            all = false;
            continue;
        };
        if !built(on) && !matches!(s, Stmt::From { op: crate::follow::FromOp::CutThread { .. }, .. }) {
            fail(r, line, id, Fault::Upstream(on.clone()));
            all = false;
            continue;
        }
        // MAKE-PART-OFF (SR1967): nothing holds the part after it.
        if parted {
            fail(r, line, id, Fault::Follow(String::from(crate::turning::PARTED)));
            all = false;
            continue;
        }
        parted = matches!(s, Stmt::From { op: crate::follow::FromOp::PartOff { .. }, .. });
        // MAKE-FOLLOW (SR1957): a short form's figures are the design's, as it stands now.
        let made: Result<(Program, Vec<String>, Option<Frame>), Fault> = match s {
            Stmt::Op { op, .. } => make_core::generate(op, m, mt).map(|p| (p, Vec::new(), None)).map_err(Fault::Make),
            Stmt::From { op, .. } => crate::follow::made(lent, op, on, m, tol),
            _ => continue,
        };
        // MAKE-TURN (SR1959): one side of one shaft a lathe's program.
        let made = made.and_then(|(p, n, f)| match (&*at, &f) {
            (Some(a), Some(b)) if (a.o - b.o).mag() > tol.lin || (a.z - b.z).mag() > tol.ang => Err(Fault::Follow(String::from(crate::turning::ONE_SIDE))),
            _ => {
                *at = at.or(f);
                r.notes.extend(n.into_iter().map(|w| (line, id.clone(), w)));
                Ok(p)
            }
        });
        match made {
            Ok(p) => {
                // MAKE-VERIFY (SR1955): held against the machine and the setup by arithmetic, here at every edit.
                let mut bad = Vec::new();
                make_core::setup_check(&p, m, setup, mt, &mut bad);
                if let Some(e) = bad.into_iter().next() {
                    fail(r, line, id, Fault::Make(e));
                    all = false;
                    continue;
                }
                if let Some(w) = if let Stmt::Op { op, .. } = s { crate::make::ramp_note(op, m, &p, mt) } else { None } {
                    r.notes.push((line, id.clone(), w));
                }
                for mv in &p.moves {
                    if let Move::ToolChange { tool } = mv {
                        m.loaded = Some(*tool);
                    }
                }
                let whole = program.get_or_insert_with(|| Program::new(m.units));
                let from = whole.moves.len();
                // A lathe's mode is said once, first (MAKE-TURN SR1959).
                whole.moves.extend(p.moves.into_iter().filter(|mv| from == 0 || *mv != Move::Lathe));
                moves.push(crate::make::OpMoves { line, id: id.clone(), on: on.clone(), from, to: whole.moves.len() });
            }
            Err(e) => {
                fail(r, line, id, e);
                all = false;
            }
        }
    }
    // MAKE-THREAD-CUT (SR1968): what the machine must have for a thread is said first of all.
    if let Some(p) = program.as_mut().filter(|p| p.moves.iter().any(|m| matches!(m, Move::Thread { .. }))) {
        p.moves.insert(1, Move::Comment(String::from(make_core::thread::SYNCHRONISED)));
        for (k, o) in moves.iter_mut().enumerate() {
            (o.from, o.to) = (if k == 0 { o.from } else { o.from + 1 }, o.to + 1);
        }
    }
    (if all { program } else { None }, moves)
}

/// A place of the design carried to the same place of a side's frame: `g` as the side has it.
pub(crate) fn turned(g: Box<dyn Fn(Vec3) -> Vec3>, t: Transform) -> Result<Box<dyn Fn(Vec3) -> Vec3>, Fault> {
    let back = t.invert().map_err(|_| no(String::from("this side's frame cannot be read")))?;
    Ok(Box::new(move |p| t.apply_point(g(back.apply_point(p)))))
}
