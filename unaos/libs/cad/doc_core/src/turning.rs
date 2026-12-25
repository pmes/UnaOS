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
//!
//! MAKE-TURN-INSIDE (SR1966): `drill <id> on=<revolve> to=<mm> peck= [flip=yes] tool= feed= rpm=` on the centre line, `to=` where its point
//! stops, from the free end; then `bore <id> on=<revolve> step= leave= chord= [to=<mm>] [flip=yes] tool= feed= finish= rpm=`, the hole in the
//! middle read from the body as the outside is, with a tool of `kind=boring re= lead= dmin= lf= apmx=`.
//!
//! MAKE-PART-OFF (SR1967): `part_off <id> on=<revolve> stub=<mm> | past=<mm> [flip=yes] tool= feed= rpm=`, the last step of its side, with a tool of
//! `kind=parting width= lf=`: the blade runs down the part's back face.
//!
//! MAKE-THREAD-CUT (SR1968): `cut_thread <id> on=<thread> in=<mm> out=<mm> [flip=yes] tool= rpm=`, a thread line's own thread on an outside, the run-in ahead of
//! it and the run-out past it stated, with a tool of `kind=threading angle=60 width= apmx=`.

use alloc::string::String;
use alloc::vec::Vec;

use crate::follow::{FromOp, Lent, leaving, mm, no};
use crate::replay::Fault;
use crate::{Stmt, Tol};
use brep_core::{Brep, Frame, Surface};
use make_core::lathe::Turn;
use make_core::{Machine, Program, Vec2};
use sketch_core::{Arc2, Edge, EntityId, Loop};

/// Why no step comes after a part is cut off its bar (MAKE-PART-OFF, LEDGER SR1967).
pub(crate) const PARTED: &str = "the step before it cuts the part off its bar, and nothing holds it after that; put this one before it, or on a side of its own";

/// Why two turning steps do not go into one document.
pub(crate) const ONE_SIDE: &str = "this step stands the part another way than the one before it; a program holds one side of one part, so give this one a document of its own";

/// The outline of `b` about `fr.z` through `fr.o`, as (distance along the axis, radius), from its highest end down.
fn outline(b: &Brep, fr: &Frame, chord: f64, tol: Tol) -> Result<Vec<[f64; 2]>, Fault> {
    round(b, fr, None, chord, tol)
}

/// The outline of the hole in the middle of `b` from its highest end to where the hole ends, on the centre line where it has a floor
/// (MAKE-TURN-INSIDE, LEDGER SR1966).
fn hole(b: &Brep, fr: &Frame, chord: f64, tol: Tol) -> Result<Vec<[f64; 2]>, Fault> {
    let wide = b.vertices.iter().map(|v| (v.p - fr.o).cross(fr.z).mag()).fold(1.0, f64::max);
    let mut out = round(b, fr, Some(2.0 * wide), chord, tol)?;
    for q in &mut out {
        q[1] = (2.0 * wide - q[1]).max(0.0);
    }
    Ok(out)
}

/// The roundest face at every place along the axis: the outermost, or with `from` the innermost of a hole's, its radius taken from that figure
/// so that the metal lies under both.
fn round(b: &Brep, fr: &Frame, from: Option<f64>, chord: f64, tol: Tol) -> Result<Vec<[f64; 2]>, Fault> {
    let near = 10.0 * tol.lin;
    let on = |c: &Frame, any: bool| {
        let q = c.o - fr.o;
        (q - fr.z * q.dot(fr.z)).mag() <= near && (any || c.z.cross(fr.z).mag() <= 10.0 * tol.ang)
    };
    let mut segs: Vec<[[f64; 2]; 2]> = Vec::new();
    // What stands in the middle, a pin in a ring's groove: a hole has none.
    let mut pins: Vec<[[f64; 2]; 2]> = Vec::new();
    for f in &b.faces {
        let Some(uv) = f.uv else { continue };
        let along = |v: f64| {
            let q = f.surface.point(uv.u0, v) - fr.o;
            let z = q.dot(fr.z);
            let r = (q - fr.z * z).mag();
            [z, from.map_or(r, |c| c - r)]
        };
        // Whether the metal is outside it: its way out points at the axis.
        let inward = || {
            let v = 0.5 * (uv.v0 + uv.v1);
            let q = f.surface.point(uv.u0, v) - fr.o;
            let n = f.surface.normal(uv.u0, v).map_or(0.0, |n| n.dot(q - fr.z * q.dot(fr.z)));
            if f.reversed { n > 0.0 } else { n < 0.0 }
        };
        if from.is_some() && !inward() {
            if matches!(&f.surface, Surface::Cylinder { f: c, .. } | Surface::Cone { f: c, .. } if on(c, false)) {
                pins.push([along(uv.v0), along(uv.v1)]);
            }
            continue;
        }
        match &f.surface {
            Surface::Cylinder { f: c, .. } | Surface::Cone { f: c, .. } if on(c, false) && (from.is_some() || !f.reversed) => segs.push([along(uv.v0), along(uv.v1)]),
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
        if from.is_some() {
            let mid = 0.5 * (w[0] + w[1]);
            let pin = pins.iter().any(|s| {
                let (z0, z1) = (s[0][0].min(s[1][0]), s[0][0].max(s[1][0]));
                z0 < mid && mid < z1 && s[0][1] + (s[1][1] - s[0][1]) * (mid - s[0][0]) / (s[1][0] - s[0][0]) > 0.5 * (ends[0] + ends[1])
            });
            if ends[0] < 0.0 || ends[1] < 0.0 || pin {
                break;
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
    let (hi, lo) = b.vertices.iter().map(|v| (v.p - fr.o).dot(fr.z)).fold((f64::NEG_INFINITY, f64::INFINITY), |a, z| (a.0.max(z), a.1.min(z)));
    if let Some(c) = from {
        if out.len() < 2 || out[0][0] < hi - near {
            return Err(no(String::from("there is no round hole in the middle of this end of the body; name the other end with flip=yes, or drill and bore only where there is one")));
        }
        // Where it stops short of the other end it has a floor.
        if let Some(&[z, _]) = out.last().filter(|q| q[0] > lo + near && q[1] < c - near) {
            out.push([z, c]);
        }
        return Ok(out);
    }
    if out.len() < 2 {
        return Err(no(String::from("the body has no round outside about this axis")));
    }
    // Nothing of the body past the outline's ends.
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
    let mt = make_core::Tol { lin: tol.lin, ang: tol.ang };
    let (step, leave, chord, from, to, flip, tool, feed, finish, rpm) = match *how {
        FromOp::Turn { step, leave, chord, from, to, flip, tool, feed, finish, rpm } => (step, leave, chord, from, to, flip, tool, feed, finish, rpm),
        FromOp::Centre { to, peck, flip, tool, feed, rpm } => {
            let (_, _, _, at) = stand(lent, on, flip, m)?;
            let p = make_core::inside::drill(to, peck, tool, feed, rpm, m, mt).map_err(Fault::Make)?;
            return Ok((p, Vec::new(), at));
        }
        FromOp::CutThread { lead, out, flip, tool, rpm } => return threaded(lent, on, (lead, out), flip, tool, rpm, m, tol),
        FromOp::PartOff { stub, past, flip, tool, feed, rpm } => {
            use make_core::inside::Ends;
            let ends = match (stub, past) {
                (Some(d), None) => Ends::Stub(d),
                (None, Some(p)) => Ends::Past(p),
                _ => return Err(no(String::from("say how the cut ends: stub=<how thick a stub is left to break or saw>, or past=<how far past the centre the blade goes>, one of the two"))),
            };
            let (body, axis, end, at) = stand(lent, on, flip, m)?;
            let back = body.vertices.iter().map(|v| (v.p - axis.o).dot(axis.z)).fold(f64::INFINITY, f64::min);
            let p = make_core::inside::part_off(end - back, ends, tool, feed, rpm, m, mt).map_err(Fault::Make)?;
            let notes = stub.map(|d| alloc::format!("a stub {} mm thick holds the part when the cut ends; break it or saw it, and dress the part's end", mm(d)));
            return Ok((p, notes.into_iter().collect(), at));
        }
        FromOp::Bore { step, leave, chord, to, flip, tool, feed, finish, rpm } => return bored(lent, on, Bored { step, leave, chord, to, flip, tool, feed, finish, rpm }, m, tol),
        _ => return Err(Fault::NotSweep),
    };
    if !(chord > tol.lin) {
        return Err(Fault::Make(make_core::Refusal::BadParameter { what: "chord not positive" }));
    }
    let (body, axis, _, _) = stand(lent, on, flip, m)?;
    let (o, w) = (axis.o, axis.z);
    let line = outline(body, &axis, chord, tol)?;
    let end = line[0][0];
    let at = Frame { o: o + w * end, ..axis };
    let outline: Vec<Vec2> = line.iter().map(|q| Vec2::new(q[0] - end + 0.0, q[1])).collect();
    let long = outline.last().map_or(0.0, |q| -q.x);
    let t = Turn { outline, from: from.unwrap_or(0.0), to: to.unwrap_or(long), step, leave, feed, finish, rpm, tool };
    let (p, left) = make_core::lathe::turn(&t, m, mt).map_err(Fault::Make)?;
    let mut notes = Vec::new();
    if left > 1e-3 {
        notes.push(alloc::format!("the tool's nose leaves a round in inside corners, {} mm of metal at most past the drawing", mm(left)));
    }
    if to.is_some_and(|t| t < long - tol.lin) {
        notes.push(alloc::format!("turned from {} to {} mm of the part's {} mm; the rest is another step's, or another setup's", mm(t.from), mm(t.to), mm(long)));
    }
    Ok((p, notes, at))
}

/// The body `on` stands in, the axis of that revolve in it with its Z to the free end, how far along it the body ends, and the lathe's frame.
fn stand<'a>(lent: &'a Lent, on: &str, flip: bool, m: &Machine) -> Result<(&'a Brep, Frame, f64, Frame), Fault> {
    if m.kind != make_core::MachineKind::Lathe2 {
        return Err(no(String::from("turning needs a lathe, and this document's machine is none; write kind=lathe2 on the machine's line, in a document of its own if the part is milled too")));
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
    let end = body.vertices.iter().map(|v| (v.p - o).dot(w)).fold(f64::NEG_INFINITY, f64::max);
    Ok((body, axis, end, Frame { o: o + w * end, ..axis }))
}

/// How far a threading tool's angle may be from the thread's 60 degrees.
const ANGLE: f64 = 0.05;

/// MAKE-THREAD-CUT (SR1968): the thread `on`, its size and where it runs from the document's own note of it.
#[allow(clippy::too_many_arguments)]
fn threaded(lent: &Lent, on: &str, (lead, out): (f64, f64), flip: bool, tool: u32, rpm: f64, m: &Machine, tol: Tol) -> Result<(Program, Vec<String>, Frame), Fault> {
    let t = lent.threads.iter().find(|t| t.id == on).ok_or_else(|| no(alloc::format!("{on} is no thread that stands on the part; name a thread line that gave no fault")))?;
    if t.inside {
        return Err(no(alloc::format!("{on} is in a hole, and only a thread on the outside is cut here; tap it, by hand or on its own machine")));
    }
    let home = crate::make::body_of(lent.doc, on);
    let (body, axis, end, at) = stand(lent, home, flip, m)?;
    let q = t.o - axis.o;
    let near = 10.0 * tol.lin;
    if t.z.cross(axis.z).mag() > 10.0 * tol.ang || (q - axis.z * q.dot(axis.z)).mag() > near {
        return Err(no(alloc::format!("{on} does not stand on the axis the part is turned about, so a lathe cannot cut it as the part is held")));
    }
    let k = m.tool(tool).ok_or(Fault::Make(make_core::Refusal::UnknownTool { at: 0, tool }))?;
    if k.kind == make_core::ToolKind::Threading && libm::fabs(k.sig - 60.0) > ANGLE {
        return Err(no(alloc::format!("an ISO metric thread's sides stand at 60 degrees and tool {tool}'s point is {}; use one within {ANGLE} degrees of 60", mm(k.sig))));
    }
    let along = [q.dot(axis.z) - end, (q + t.z * t.length).dot(axis.z) - end];
    let (start, stop) = (along[0].max(along[1]) + 0.0, along[0].min(along[1]));
    // Where the part is thicker than the thread, ahead of it and behind it; behind the part is the bar.
    let (r, mut room) = (0.5 * t.d, 0.0f64);
    for w in outline(body, &axis, 0.01 * t.pitch, tol)?.windows(2) {
        let (a, b) = ([w[0][0] - end, w[0][1]], [w[1][0] - end, w[1][1]]);
        if a[1].max(b[1]) <= r + near {
            room = stop - b[0];
        } else if b[0] >= start - near && a[1] > r + near {
            return Err(no(alloc::format!("the part is thicker than {on} between the free end and the thread, so the tool cannot come to it from there; cut it from the other end with flip=yes, on a side of its own")));
        } else if b[0] < stop - near || a[0] <= stop + near {
            // A slope is in the way from where it rises past the thread.
            let z = if a[1] <= r + near { a[0] + (b[0] - a[0]) * (r - a[1]) / (b[1] - a[1]) } else { a[0] };
            room = stop - z;
            break;
        }
    }
    let c = make_core::thread::Cut { start, end: stop, d: t.d, pitch: t.pitch, room: room.max(0.0), lead, out, tool, rpm };
    let p = make_core::thread::cut(&c, m, make_core::Tol { lin: tol.lin, ang: tol.ang }).map_err(Fault::Make)?;
    let notes = alloc::vec![alloc::format!("{} is cut {} mm deep, {} of its pitch: a figure recalled from the ISO profile, not looked up; try a nut or a gauge on the first one", t.text, mm(make_core::thread::DEPTH * t.pitch), make_core::thread::DEPTH)];
    Ok((p, notes, at))
}

struct Bored {
    step: f64,
    leave: f64,
    chord: f64,
    to: Option<f64>,
    flip: bool,
    tool: u32,
    feed: f64,
    finish: f64,
    rpm: f64,
}

/// MAKE-TURN-INSIDE (SR1966): the hole in the middle bored to the design's, from as wide as the widest drill the document runs there.
fn bored(lent: &Lent, on: &str, b: Bored, m: &Machine, tol: Tol) -> Result<(Program, Vec<String>, Frame), Fault> {
    if !(b.chord > tol.lin) {
        return Err(Fault::Make(make_core::Refusal::BadParameter { what: "chord not positive" }));
    }
    let (body, axis, end, at) = stand(lent, on, b.flip, m)?;
    let line = hole(body, &axis, b.chord, tol)?;
    let drilled = lent.doc.stmts.iter().filter_map(|s| match s.evaluated() {
        Stmt::From { on: o, op: FromOp::Centre { flip, tool, .. }, .. } if o == on && *flip == b.flip => m.tool(*tool).map(|t| t.dc),
        _ => None,
    }).fold(0.0, f64::max);
    if drilled <= 0.0 {
        return Err(no(alloc::format!("no hole is drilled for the boring bar to go into; put a drill <id> on={on} to=<how far in its point goes> before it")));
    }
    let outline: Vec<Vec2> = line.iter().map(|q| Vec2::new(q[0] - end + 0.0, q[1])).collect();
    let long = outline.last().map_or(0.0, |q| -q.x);
    let t = make_core::inside::Bore { outline, hole: drilled, to: b.to.unwrap_or(long), step: b.step, leave: b.leave, feed: b.feed, finish: b.finish, rpm: b.rpm, tool: b.tool };
    let (p, left) = make_core::inside::bore(&t, m, make_core::Tol { lin: tol.lin, ang: tol.ang }).map_err(Fault::Make)?;
    let mut notes = Vec::new();
    if left > 1e-3 {
        notes.push(alloc::format!("the tool's nose leaves a round in inside corners, {} mm of metal at most past the drawing", mm(left)));
    }
    if t.to < long - tol.lin {
        notes.push(alloc::format!("bored to {} mm of the hole's {} mm; the rest is another step's, or another setup's", mm(t.to), mm(long)));
    }
    Ok((p, notes, at))
}
