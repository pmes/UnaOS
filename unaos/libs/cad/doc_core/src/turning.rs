// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Vug (CODEX §2), seam shared-core — `turn on=<revolve>`: a shaft turned from bar, its outline read from the body (MAKE-TURN,
//! LEDGER SR1959; the cutting itself is make_core's `lathe`).
//!
//! `turn <id> on=<revolve> step= leave= chord= [from=<mm>] [to=<mm>] [flip=yes] tool= feed= finish= rpm=`, feed and finish in mm a turn.
//! The free end is the one the revolve's axis points to, `flip=yes` the other. The lathe's Z is the axis, 0 at the free end's face, and
//! its X the radius; `stock shape=cylinder` is the bar in that frame, `setup chuck=<mm>` how much of it the chuck holds. `from=` and `to=`
//! are distances from the free end: a stretch, for a second tool or for the half before a wall that faces the chuck.
//!
//! The outline is the outermost of the body's round faces about that axis, as the body stands now: cylinders and cones as they are,
//! rounds in short sides that leave metal by at most `chord`. What another step cut into a round face, a keyway or a cross hole, is not
//! the lathe's; where no round face goes all the way along, the step is refused.

use alloc::string::String;
use alloc::vec::Vec;

use crate::follow::{FromOp, Lent, leaving, mm, no};
use crate::replay::Fault;
use crate::{Stmt, Tol};
use brep_core::{Brep, Frame, Surface};
use make_core::lathe::Turn;
use make_core::{Machine, Program, Vec2};
use sketch_core::{Arc2, Edge, EntityId, Loop};

/// Why two turning steps do not go into one document.
pub(crate) const ONE_SIDE: &str = "this step turns another end or another shaft than the one before it; a program holds one side of one part, so give this one a document of its own";

/// The outline of `b` about `fr.z` through `fr.o`, as (distance along the axis, radius), from its highest end down.
fn outline(b: &Brep, fr: &Frame, chord: f64, tol: Tol) -> Result<Vec<[f64; 2]>, Fault> {
    let near = 10.0 * tol.lin;
    let on = |c: &Frame, any: bool| {
        let q = c.o - fr.o;
        (q - fr.z * q.dot(fr.z)).mag() <= near && (any || c.z.cross(fr.z).mag() <= 10.0 * tol.ang)
    };
    let mut segs: Vec<[[f64; 2]; 2]> = Vec::new();
    for f in &b.faces {
        let Some(uv) = f.uv else { continue };
        let along = |v: f64| {
            let q = f.surface.point(uv.u0, v) - fr.o;
            let z = q.dot(fr.z);
            [z, (q - fr.z * z).mag()]
        };
        match &f.surface {
            Surface::Cylinder { f: c, .. } | Surface::Cone { f: c, .. } if on(c, false) && !f.reversed => segs.push([along(uv.v0), along(uv.v1)]),
            Surface::Torus { f: c, minor, .. } if on(c, false) => rounds(&mut segs, &along, uv.v0, uv.v1, *minor, chord),
            Surface::Sphere { f: c, r } if on(c, true) && c.z.cross(fr.z).mag() <= 10.0 * tol.ang => rounds(&mut segs, &along, uv.v0, uv.v1, *r, chord),
            _ => {}
        }
    }
    let mut z: Vec<f64> = segs.iter().flatten().map(|q| q[0]).collect();
    z.sort_unstable_by(|a, b| b.total_cmp(a));
    z.dedup_by(|a, b| *b - *a <= near);
    let mut out: Vec<[f64; 2]> = Vec::new();
    for w in z.windows(2) {
        let mut ends = [f64::NEG_INFINITY; 2];
        for s in &segs {
            let (a, b) = if s[0][0] >= s[1][0] { (s[0], s[1]) } else { (s[1], s[0]) };
            if a[0] < w[0] - near || b[0] > w[1] + near || a[0] - b[0] <= near {
                continue;
            }
            for (e, z) in ends.iter_mut().zip(w) {
                *e = e.max(a[1] + (b[1] - a[1]) * ((a[0] - z) / (a[0] - b[0])).clamp(0.0, 1.0));
            }
        }
        if ends[0] < 0.0 || ends[1] < 0.0 {
            return Err(no(alloc::format!("the body is not round all the way round between {} and {} mm along its axis, and a lathe makes only what is; mill that stretch, or turn the part before it with to=", mm(z[0] - w[0]), mm(z[0] - w[1]))));
        }
        for (z, r) in w.iter().zip(ends) {
            let r = r.max(0.0);
            // A point on the straight between its neighbours says nothing.
            if let [.., a, b] = out[..] {
                let (e, q) = ([z - a[0], r - a[1]], [b[0] - a[0], b[1] - a[1]]);
                if (b[0] - z).abs() + (b[1] - r).abs() <= near || (libm::fabs(e[0] * q[1] - e[1] * q[0]) <= near * libm::hypot(e[0], e[1]) && e[0] * q[0] + e[1] * q[1] > 0.0 && libm::hypot(q[0], q[1]) <= libm::hypot(e[0], e[1])) {
                    out.pop();
                }
            } else if out.last().is_some_and(|b| (b[0] - z).abs() + (b[1] - r).abs() <= near) {
                continue;
            }
            out.push([*z, r]);
        }
    }
    if out.len() < 2 {
        return Err(no(String::from("the body has no round outside about this axis")));
    }
    // Nothing of the body past the outline's ends.
    let (hi, lo) = b.vertices.iter().map(|v| (v.p - fr.o).dot(fr.z)).fold((f64::NEG_INFINITY, f64::INFINITY), |a, z| (a.0.max(z), a.1.min(z)));
    let (a, e) = (out[0][0], out[out.len() - 1][0]);
    if hi > a + near || lo < e - near {
        return Err(no(String::from("an end of the body is not round, and a lathe makes only what is; mill it, or turn the round stretch from a body of its own")));
    }
    Ok(out)
}

/// The round of radius `r` a face's `v` runs over, as sides that leave metal: whatever stands over it is cut.
fn rounds(segs: &mut Vec<[[f64; 2]; 2]>, along: &dyn Fn(f64) -> [f64; 2], v0: f64, v1: f64, r: f64, chord: f64) {
    let q = |v: f64| sketch_core::Vec2::new(along(v)[0], along(v)[1]);
    let (a, m, b) = (q(v0), q(0.5 * (v0 + v1)), q(v1));
    let sweep = v1 - v0;
    // The middle of the circle, from its ends and the point half way.
    let e = m - (a + b) * 0.5;
    if libm::hypot(e.x, e.y) <= 1e-9 || r <= 0.0 {
        segs.push([[a.x, a.y], [b.x, b.y]]);
        return;
    }
    let c = m - e * (r / libm::hypot(e.x, e.y));
    let turn = (a - c).cross(m - c) > 0.0;
    // The air over the outline is on the left of a way that runs up the axis.
    let (from, sweep) = if a.x <= b.x { (a, if turn { sweep } else { -sweep }) } else { (b, if turn { -sweep } else { sweep }) };
    let arc = Arc2 { centre: c, radius: r, start: libm::atan2(from.y - c.y, from.x - c.x), sweep };
    let l = Loop { edges: alloc::vec![Edge::Arc { arc, src: EntityId(0) }], area: 0.0 };
    let mut p = leaving(&l, chord);
    p.push(if a.x <= b.x { b } else { a });
    segs.extend(p.windows(2).map(|w| [[w[0].x, w[0].y], [w[1].x, w[1].y]]));
}

/// The program of one turning step, the notes a person should read, and where the lathe's frame stands in the design.
pub(crate) fn turned(lent: &Lent, how: &FromOp, on: &str, m: &Machine, tol: Tol) -> Result<(Program, Vec<String>, Frame), Fault> {
    let FromOp::Turn { step, leave, chord, from, to, flip, tool, feed, finish, rpm } = *how else { return Err(Fault::NotSweep) };
    if m.kind != make_core::MachineKind::Lathe2 {
        return Err(no(String::from("turning needs a lathe, and this document's machine is none; write kind=lathe2 on the machine's line, in a document of its own if the part is milled too")));
    }
    if !(chord > tol.lin) {
        return Err(Fault::Make(make_core::Refusal::BadParameter { what: "chord not positive" }));
    }
    let rev = lent.doc.stmts.iter().map(|s| s.evaluated()).find(|s| s.id() == Some(on));
    let Some(f @ Stmt::Revolve { axis_o, axis_d, .. }) = rev else {
        return Err(no(alloc::format!("{on} is not a revolve, and turning reads its axis from one; name the revolve the part began as")));
    };
    let (_, sk) = (lent.profile)(f)?;
    let o = sk.at(axis_o[0], axis_o[1], 0.0);
    let w = sk.at(axis_o[0] + axis_d[0], axis_o[1] + axis_d[1], 0.0) - o;
    let w = w * ((if flip { -1.0 } else { 1.0 }) / w.mag());
    let home = crate::make::body_of(lent.doc, on);
    let body = &lent.bodies.iter().find(|b| b.id == home).ok_or(Fault::Upstream(home.into()))?.brep;
    let axis = Frame::new(o, w, if libm::fabs(w.dot(sk.z)) < 0.5 { sk.z } else { sk.x }).map_err(Fault::Brep)?;
    let line = outline(body, &axis, chord, tol)?;
    let end = line[0][0];
    let at = Frame { o: o + w * end, ..axis };
    let outline: Vec<Vec2> = line.iter().map(|q| Vec2::new(q[0] - end + 0.0, q[1])).collect();
    let long = outline.last().map_or(0.0, |q| -q.x);
    let t = Turn { outline, from: from.unwrap_or(0.0), to: to.unwrap_or(long), step, leave, feed, finish, rpm, tool };
    let (p, left) = make_core::lathe::turn(&t, m, make_core::Tol { lin: tol.lin, ang: tol.ang }).map_err(Fault::Make)?;
    let mut notes = Vec::new();
    if left > 1e-3 {
        notes.push(alloc::format!("the tool's nose leaves a round in inside corners, {} mm of metal at most past the drawing", mm(left)));
    }
    if to.is_some_and(|t| t < long - tol.lin) {
        notes.push(alloc::format!("turned from {} to {} mm of the part's {} mm; the rest is another step's, or another setup's", mm(t.from), mm(t.to), mm(long)));
    }
    Ok((p, notes, at))
}
