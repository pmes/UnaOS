// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Vug (CODEX §2), seam shared-core — what is cut round a hole's mouth and along an edge, each from its feature and with its own tool
//! (MAKE-SINK-BEVEL, LEDGER SR1965).
//!
//! | statement | what it cuts |
//! |---|---|
//! | `countersink <id> on=<hole, or a pattern of one> tool= feed= plunge= rpm=` | the hole's `csink=`, straight down |
//! | `counterbore <id> on=..` | the hole's `cbore=`, straight down |
//! | `bevel <id> on=<chamfer> tool= ..` | every edge the chamfer eased, a straight one or a whole circle |
//!
//! The tool must be the feature's own shape: a cone within [`ANGLE`] of the countersink's or the chamfer's, wide enough; a flat end exactly
//! as wide as the counterbore. What does not fit is refused with both figures.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::follow::{Lent, mm, no};
use crate::hole::Head;
use crate::replay::Fault;
use crate::{Stmt, Tol};
use brep_core::{Brep, OpKind, Role, Surface, Vec3};
use make_core::bevel::Edge;
use make_core::{Feeds, Machine, Op, Program, Tool, ToolKind, Vec2};

/// How far a tool's cone may be from the feature's, in degrees over the whole angle. A chamfer 10 mm wide is then 0.009 mm off at the most.
pub const ANGLE: f64 = 0.05;

fn deg(rad: f64) -> f64 {
    libm::round(rad.to_degrees() * 1e6) / 1e6
}

/// The degrees that read back as this very angle: the nearest round figure that does, else all of them.
pub(crate) fn written(rad: f64) -> f64 {
    let d = deg(rad);
    if d.to_radians() == rad { d } else { rad.to_degrees() }
}

/// The cone tool `n`, its whole angle `want` degrees within [`ANGLE`].
fn cone(m: &Machine, n: u32, want: f64, what: &str) -> Result<(Tool, f64), Fault> {
    let t = *m.tool(n).ok_or(Fault::Make(make_core::Refusal::UnknownTool { at: 0, tool: n }))?;
    let Some(tip) = t.tip() else {
        return Err(no(format!("tool {n} has no cone at its end; name one with kind=chamfer, its dc=, tip= and angle=")));
    };
    let has = deg(t.sig);
    if libm::fabs(has - want) > ANGLE {
        return Err(no(format!("{what} is {} degrees and tool {n} is {}; use a tool within {ANGLE} degrees of it, or change the drawing", mm(want), mm(has))));
    }
    Ok((t, tip))
}

/// Straight down on every hole's mouth.
pub(crate) fn sink(lent: &Lent, name: &str, at: &[alloc::boxed::Box<dyn Fn(Vec3) -> Vec3>], bore: bool, n: u32, feeds: &Feeds, m: &Machine, top: f64, tol: Tol) -> Result<(Vec<Op>, Vec<String>), Fault> {
    let verb = if bore { "counterbore" } else { "countersink" };
    let Some(p) = lent.holes.get(name) else {
        return Err(no(format!("{name} is not a hole; {verb} a hole that has one, or a pattern of it")));
    };
    let (mouth, into, _, h) = lent.stands(p);
    let r = 0.5 * h.size.mm();
    // How far below the mouth the tip goes.
    let deep = match h.head {
        Head::Csink { d, deg: want } if !bore => {
            let (t, tip) = cone(m, n, want, &format!("the countersink of {name}"))?;
            if t.dc < d - tol.lin {
                return Err(no(format!("the countersink of {name} is {} mm wide and tool {n} is {}; use one as wide or wider", mm(d), mm(t.dc))));
            }
            if tip > 2.0 * r + tol.lin {
                return Err(no(format!("tool {n} is {} mm wide at its flat point, and the hole of {name} is {} mm: the point would cut a step into it; use a tool with a smaller tip=", mm(tip), mm(2.0 * r))));
            }
            0.5 * (d - tip) / libm::tan(0.5 * t.sig)
        }
        Head::Cbore { d, h: deep } if bore => {
            let t = m.tool(n).ok_or(Fault::Make(make_core::Refusal::UnknownTool { at: 0, tool: n }))?;
            if h.slot.is_some() {
                return Err(no(format!("{name} is a slot, and its counterbore is one too; cut it with pocket on={name}")));
            }
            if t.kind != ToolKind::FlatEnd || libm::fabs(t.dc - d) > tol.lin {
                return Err(no(format!("the counterbore of {name} is {} mm wide with a flat floor, and tool {n} is not a flat end of {} mm; name one that is, or cut it with a narrower one by pocket on={name}", mm(d), mm(d))));
            }
            if t.centre_cutting != Some(true) {
                return Err(no(format!("a counterbore is fed straight down, and tool {n} is not said to cut at its centre; write cc=yes on its line if it does, or cut the counterbore with pocket on={name}")));
            }
            deep
        }
        _ => return Err(no(format!("{name} has no {verb}; give the hole {}, or take this step out", if bore { "cbore=[width depth]" } else { "csink=[width angle]" }))),
    };
    let up = |w: Vec3| libm::hypot(w.x, w.y) <= 10.0 * tol.ang * w.mag() && w.z < 0.0;
    let mut points = Vec::new();
    let mut z = None;
    for g in at {
        let q = g(mouth);
        if !up(g(mouth + into) - q) {
            return Err(no(format!("{name} does not open upwards, so this machine cannot reach it from above; put this step after a side line (side <id> down=<the face it then stands on> zero=[x y z])")));
        }
        if z.is_some_and(|z: f64| libm::fabs(z - q.z) > tol.lin) {
            return Err(no(format!("the holes of this pattern open at different heights; {verb} each on its own")));
        }
        z = Some(q.z);
        points.push(Vec2::new(q.x, q.y));
    }
    let depth = top - z.unwrap_or(top) + deep;
    Ok((alloc::vec![Op::Drill { points, top, depth, peck: 0.0, tool: n, feeds: *feeds }], Vec::new()))
}

/// The chamfers of the statement `on` as they are on the body now, each with its lower and upper height, and how many do not face up.
fn strips(b: &Brep, on: &str, d: [f64; 2], tol: Tol) -> Result<(Vec<(Edge, f64, f64, f64)>, usize), Fault> {
    let near = 10.0 * tol.lin;
    let same = |a: f64, b: f64| (libm::fabs(a - d[0]) <= near && libm::fabs(b - d[1]) <= near) || (libm::fabs(a - d[1]) <= near && libm::fabs(b - d[0]) <= near);
    let (mut out, mut aside) = (Vec::new(), 0);
    for f in &b.faces {
        if f.name.op != OpKind::Chamfer || f.name.role != Role::Blend {
            continue;
        }
        let corners = || core::iter::once(&f.outer).chain(&f.inner).flat_map(|l| &b.loops[*l as usize].coedges).flat_map(|c| b.edges[b.coedges[*c as usize].edge as usize].v).map(|v| b.vertices[v as usize].p);
        match &f.surface {
            Surface::Plane { f: p, .. } => {
                let n = if f.reversed { -p.z } else { p.z };
                let flat = libm::hypot(n.x, n.y);
                let (lo, hi) = corners().fold((f64::INFINITY, f64::NEG_INFINITY), |a, q| (a.0.min(q.z), a.1.max(q.z)));
                if n.z <= 10.0 * tol.ang || flat <= 10.0 * tol.ang {
                    aside += 1;
                    continue;
                }
                if !same(hi - lo, (hi - lo) * n.z / flat) {
                    continue;
                }
                if corners().any(|q| q.z > lo + near && q.z < hi - near) {
                    return Err(no(format!("an edge {on} eases does not lie level on this side, or another cut ends in it, and the tool runs level; chamfer that one by hand, or on a side where it lies level")));
                }
                // Along the edge with the metal on the left: the face looks to the right.
                let way = Vec2::new(-n.y / flat, n.x / flat);
                let run = |q: Vec3| q.x * way.x + q.y * way.y;
                let (a, e) = corners().fold((f64::INFINITY, f64::NEG_INFINITY), |s, q| (s.0.min(run(q)), s.1.max(run(q))));
                let low = corners().find(|q| q.z <= lo + near).unwrap_or(p.o);
                let at = |s: f64| Vec2::new(low.x + way.x * (s - run(low)), low.y + way.y * (s - run(low)));
                out.push((Edge::Line { a: at(a), b: at(e) }, lo, hi, 2.0 * libm::atan2(n.z, flat).to_degrees()));
            }
            Surface::Cone { f: c, r0, k } => {
                let Some(uv) = f.uv else { continue };
                if libm::hypot(c.z.x, c.z.y) > 10.0 * tol.ang {
                    aside += 1;
                    continue;
                }
                let end = |v: f64| (c.o.z + c.z.z * v, r0 + k * v);
                let (lo, hi) = if end(uv.v0).0 < end(uv.v1).0 { (end(uv.v0), end(uv.v1)) } else { (end(uv.v1), end(uv.v0)) };
                // Eased from above a boss narrows upwards and a hole widens.
                if (hi.1 < lo.1) == f.reversed {
                    aside += 1;
                    continue;
                }
                if !same(hi.0 - lo.0, libm::fabs(hi.1 - lo.1)) {
                    continue;
                }
                if uv.u1 - uv.u0 < core::f64::consts::TAU - 1e-6 {
                    return Err(no(format!("a round edge {on} eases goes only part of the way round, and this step runs whole circles and straight edges; cut that one by hand")));
                }
                let lean = libm::atan2(libm::fabs(hi.1 - lo.1), hi.0 - lo.0);
                out.push((Edge::Circle { c: Vec2::new(c.o.x, c.o.y), r: lo.1, inside: f.reversed }, lo.0, hi.0, 2.0 * lean.to_degrees()));
            }
            _ => {}
        }
    }
    Ok((out, aside))
}

/// The program that runs a chamfering tool along every edge the chamfer `on` eased.
pub(crate) fn bevel(lent: &Lent, on: &str, n: u32, feeds: &Feeds, m: &Machine, tol: Tol) -> Result<(Program, Vec<String>), Fault> {
    let what = lent.doc.stmts.iter().map(|s| s.evaluated()).find(|s| s.id() == Some(on));
    let what = if let Some(Stmt::Referenced { edit, .. }) = what { Some(&**edit) } else { what };
    let edges = if let Some(Stmt::Referenced { edges, .. }) = lent.doc.stmts.iter().map(|s| s.evaluated()).find(|s| s.id() == Some(on)) { edges.len() } else { 0 };
    let Some(Stmt::Chamfer { d1, d2, edges: plain, .. }) = what else {
        return Err(no(format!("{on} is not a chamfer; bevel names the chamfer whose edges it runs along")));
    };
    let count = edges.max(plain.len());
    let home = crate::make::body_of(lent.doc, on);
    let body = &lent.bodies.iter().find(|b| b.id == home).ok_or(Fault::Upstream(home.into()))?.brep;
    let (found, aside) = strips(body, on, [*d1, *d2], tol)?;
    if found.is_empty() {
        return Err(no(if aside > 0 {
            format!("no edge {on} eases faces up on this side; put this step after a side line that turns it up (side <id> down=<the face it then stands on> zero=[x y z])")
        } else {
            format!("no edge {on} eased is on the body any more; a later step took it away, so take this one out")
        }));
    }
    let mt = make_core::Tol { lin: tol.lin, ang: tol.ang };
    let mut whole = Program::new(m.units);
    let mut m = m.clone();
    for &(e, lo, hi, want) in &found {
        cone(&m, n, want, &format!("the chamfer {on}, leaning {} from upright, wants a tool that", mm(0.5 * want)))?;
        let p = make_core::bevel::bevel(&[e], lo, hi, n, feeds, &m, mt).map_err(Fault::Make)?;
        m.loaded = Some(n);
        crate::make::append(&mut whole, p);
    }
    let mut notes = Vec::new();
    if aside > 0 {
        notes.push(format!("{aside} of the edges {on} eases do not face up on this side, and are still to cut"));
    }
    if found.len() > count && count > 0 {
        notes.push(format!("{} edges are cut and {on} names {count}: another chamfer of the same size is cut with it", found.len()));
    }
    Ok((whole, notes))
}
