// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Vug (CODEX §2), seam shared-core — an operation that takes its figures from the feature it is on (MAKE-FOLLOW, LEDGER
//! SR1957; BP-vug-3).
//!
//! | statement | what it takes from the design at replay |
//! |---|---|
//! | `drill <id> on=<hole, or a pattern of one> peck= tool= feed= plunge= rpm=` | every hole's place, and how deep |
//! | `pocket <id> on=<cut extrude, hole or slot, or a pattern of one> stepover= chord= climb= tool= ..` | its outline, what stands in it, how deep |
//! | `contour <id> on=<body, or any step on it> chord= tool= ..` | the body's outline where it is widest, its whole height |
//!
//! None of these has `points=`, `outline=`, `profile=`, `top=` or `depth=`; with any of them the statement is the typed form, which is
//! read, written and made as ever. An older build refuses the short form by its missing key.
//!
//! `turn` ([`crate::turning`]) is the lathe's, and says its own rules.
//!
//! What is up is up: the machine's Z is the design's. A feature that does not open upwards is refused, as is one that no longer stands
//! on the body. A pattern's places are taken in its own order: number 1 first, a grid row by row; nothing is sorted, so a count that
//! grows adds at the end. Every cut starts at the stock's top. A round outline becomes short straight sides that lie, by at most `chord`,
//! on the side where metal is left; a contour's stands off by `chord` more.

use alloc::string::String;
use alloc::vec::Vec;

use crate::hole::{Head, Holes};
use crate::replay::Fault;
use crate::{BodyOut, Doc, PatternKind, Stmt, Tol, f64_text};
use brep_core::{Brep, Frame, Surface, Vec3};
use make_core::{Feeds, Machine, Op, Side, ToolKind, Vec2};
use sketch_core::{Edge, Loop, Profile};

/// An operation without the figures its feature has.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FromOp {
    Drill { peck: f64, tool: u32, feeds: Feeds },
    Pocket { stepover: f64, chord: f64, climb: bool, tool: u32, feeds: Feeds },
    Contour { chord: f64, tool: u32, feeds: Feeds },
    /// MAKE-SINK-BEVEL (SR1965): [`crate::rims`]; `bore`: the counterbore, else the countersink.
    Sink { bore: bool, tool: u32, feeds: Feeds },
    Bevel { tool: u32, feeds: Feeds },
    /// MAKE-PRINT (SR1961): `slice <id> on=<body> <a slice's figures> chord= [overhang=<deg>] [air=<mm2>] [up=[x y z]]`: the body meshed
    /// within `chord`, `up` of the design upwards, its lowest point on the bed and its box in the bed's middle.
    Slice { chord: f64, up: [f64; 3], print: make_core::print::Print },
    /// MAKE-TURN (SR1959): [`crate::turning`]. Feeds are mm a turn.
    Turn { step: f64, leave: f64, chord: f64, from: Option<f64>, to: Option<f64>, flip: bool, tool: u32, feed: f64, finish: f64, rpm: f64 },
    /// MAKE-TURN-INSIDE (SR1966): a drill on a lathe's centre line, and the hole bored.
    Centre { to: f64, peck: f64, flip: bool, tool: u32, feed: f64, rpm: f64 },
    /// MAKE-THREAD-CUT (SR1968): a thread the document names, its run-in and run-out.
    CutThread { lead: f64, out: f64, flip: bool, tool: u32, rpm: f64 },
    /// MAKE-PART-OFF (SR1967): the part cut off its bar.
    PartOff { stub: Option<f64>, past: Option<f64>, flip: bool, tool: u32, feed: f64, rpm: f64 },
    Bore { step: f64, leave: f64, chord: f64, to: Option<f64>, flip: bool, tool: u32, feed: f64, finish: f64, rpm: f64 },
}

/// How far a printed wall may lean from upright, and how much of a layer may hang, where the document does not say: degrees, mm2.
pub const OVERHANG: f64 = 45.0;
pub const AIR: f64 = 1.0;

/// What replay lends: the document, the body as it stands, the holes as placed, and an extrude's solved profile with its frame.
pub(crate) struct Lent<'a> {
    pub doc: &'a Doc,
    pub bodies: &'a [BodyOut],
    pub holes: &'a Holes,
    pub profile: &'a dyn Fn(&Stmt) -> Result<(Profile, Frame), Fault>,
    /// MAKE-SIDES (SR1964): the motion from the design into a later side's frame, which `bodies` stand in already; None: the first side's,
    /// the design's own.
    pub turn: Option<brep_core::Transform>,
    /// The threads the document names, where they stand in the design (MAKE-THREAD-CUT SR1968).
    pub threads: &'a [crate::thread::ThreadOut],
}

impl Lent<'_> {
    fn way(&self, v: Vec3) -> Vec3 {
        self.turn.map_or(v, |t| t.apply_vector(v))
    }
    fn point(&self, p: Vec3) -> Vec3 {
        self.turn.map_or(p, |t| t.apply_point(p))
    }
    /// How a hole stands on this side: its mouth, the way into the body and the way a slot points.
    pub(crate) fn stands<'p>(&self, p: &'p crate::hole::Placed) -> (Vec3, Vec3, Vec3, &'p crate::hole::Hole) {
        let (mouth, into, way, h) = p.stands();
        (self.point(mouth), self.way(into), self.way(way), h)
    }
}

pub(crate) fn no(s: String) -> Fault {
    Fault::Follow(s)
}

pub(crate) fn mm(v: f64) -> String {
    f64_text(libm::round(v * 1e4) / 1e4 + 0.0)
}

/// Where a pattern carries its feature, number 1 (the feature itself) first.
fn places(kind: &PatternKind, count: u32) -> Vec<alloc::boxed::Box<dyn Fn(Vec3) -> Vec3>> {
    let v = |a: &[f64; 3]| Vec3::new(a[0], a[1], a[2]);
    let unit = |a: Vec3| a * (1.0 / a.mag());
    let mut out: Vec<alloc::boxed::Box<dyn Fn(Vec3) -> Vec3>> = Vec::new();
    match *kind {
        PatternKind::Linear { dir, spacing, rows } => {
            let d = unit(v(&dir)) * spacing;
            let (e, n) = rows.map_or((Vec3::ZERO, 1), |r| (unit(v(&r.dir)) * r.spacing, r.count));
            for j in 0..n {
                for i in 0..count {
                    let t = d * i as f64 + e * j as f64;
                    out.push(alloc::boxed::Box::new(move |p| p + t));
                }
            }
        }
        PatternKind::Circular { axis_o, axis_d, angle } => {
            let (o, w) = (v(&axis_o), unit(v(&axis_d)));
            let step = angle.unwrap_or(core::f64::consts::TAU / count as f64);
            for k in 0..count {
                let (s, c) = libm::sincos(step * k as f64);
                out.push(alloc::boxed::Box::new(move |p| {
                    let q = p - o;
                    o + q * c + w.cross(q) * s + w * (w.dot(q) * (1.0 - c))
                }));
            }
        }
    }
    out
}

/// The round bore of diameter `d` upright through `at` as it is on the body now: from its lowest point to its highest; None where no
/// wall of it is left.
fn bore(b: &Brep, at: Vec3, d: f64, tol: Tol) -> Option<(f64, f64)> {
    let near = 10.0 * tol.lin;
    b.faces.iter().filter_map(|f| {
        let (Surface::Cylinder { f: c, r }, true, Some(uv)) = (&f.surface, f.reversed, f.uv) else { return None };
        let upright = libm::hypot(c.z.x, c.z.y) <= 10.0 * tol.ang;
        if !upright || libm::fabs(r - 0.5 * d) > near || libm::hypot(c.o.x - at.x, c.o.y - at.y) > near {
            return None;
        }
        let (a, e) = (c.o.z + c.z.z * uv.v0, c.o.z + c.z.z * uv.v1);
        Some((a.min(e), a.max(e)))
    }).reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
}

/// A closed loop, the cut on the left of its run, as straight sides that leave metal, by at most `chord`: an arc about a centre on the
/// cut's side by points on it, one about a centre in the metal by the sides that touch it.
pub fn leaving(l: &Loop, chord: f64) -> Vec<sketch_core::Vec2> {
    let mut out = Vec::new();
    for e in &l.edges {
        let Edge::Arc { arc, .. } = e else {
            out.push(e.start());
            continue;
        };
        let (r, inside) = (arc.radius, arc.sweep > 0.0);
        let half = if inside { libm::acos((1.0 - chord / r).max(-1.0)) } else { libm::acos(r / (r + chord)) };
        let n = libm::ceil(libm::fabs(arc.sweep) / (2.0 * half)).max(if libm::fabs(arc.sweep) > 3.2 { 3.0 } else { 1.0 }) as usize;
        let step = arc.sweep / n as f64;
        let at = |t: f64, r: f64| sketch_core::Vec2::new(arc.centre.x + r * libm::cos(t), arc.centre.y + r * libm::sin(t));
        if inside {
            out.extend((0..n).map(|k| at(arc.start + step * k as f64, r)));
        } else {
            // A whole circle has no corner of its own to start from.
            if libm::fabs(arc.sweep) < core::f64::consts::TAU - 1e-9 {
                out.push(e.start());
            }
            let far = r / libm::cos(0.5 * step);
            out.extend((0..n).map(|k| at(arc.start + step * (k as f64 + 0.5), far)));
        }
    }
    out
}

/// Whether the closed outline `l` goes round `p`.
fn holds(l: &[Vec2], p: Vec2) -> bool {
    (0..l.len()).filter(|&i| {
        let (a, b) = (l[i], l[(i + 1) % l.len()]);
        (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x)
    }).count() % 2 == 1
}

/// The outline of `b` seen from above where a level cut through it is largest, standing `chord` or less off it all round.
fn outline(b: &Brep, chord: f64, tol: Tol) -> Result<(Vec<Vec2>, f64, f64), Fault> {
    let shape = |_| no(String::from("the body's outline cannot be laid out for this step; change its shape a little, or type profile=, top=, depth= and side="));
    let m = brep_core::tessellate(b, chord, tol).map_err(|_| shape(()))?.mesh;
    let tris: Vec<[Vec3; 3]> = m.triangles.iter().map(|t| [m.positions[t[0] as usize], m.positions[t[1] as usize], m.positions[t[2] as usize]]).collect();
    let mut z: Vec<f64> = m.positions.iter().map(|p| p.z).collect();
    z.sort_unstable_by(f64::total_cmp);
    let (lo, hi) = (*z.first().ok_or(shape(()))?, *z.last().ok_or(shape(()))?);
    z.dedup_by(|a, b| *a - *b <= 10.0 * tol.lin);
    let mt = make_core::Tol { lin: tol.lin, ang: tol.ang };
    let mut best: Option<(f64, Vec<make_core::Island>)> = None;
    for w in z.windows(2) {
        let mut isl = make_core::slice::islands(make_core::slice::section(&tris, 0.5 * (w[0] + w[1]), 0).map_err(|_| shape(()))?);
        // A piece that stands inside another's hole is not on the outside.
        let within: Vec<bool> = isl.iter().enumerate().map(|(i, a)| isl.iter().enumerate().any(|(j, b)| i != j && holds(&b.outer, a.outer[0]))).collect();
        let mut k = within.iter();
        isl.retain(|_| !k.next().copied().unwrap_or(false));
        let a: f64 = isl.iter().map(|i| libm::fabs(make_core::geom::signed_area2(&i.outer))).sum();
        if best.as_ref().is_none_or(|b| a > b.0 + tol.lin) {
            best = Some((a, isl));
        }
    }
    let isl = best.ok_or(shape(()))?.1;
    let [one] = &isl[..] else {
        return Err(no(String::from("where the body is widest it stands in several pieces, and a contour goes round one; type the outline of one with profile=")));
    };
    let grown = make_core::op::grown(&one.outer, chord, mt).map_err(Fault::Make)?;
    if m.positions.iter().any(|p| !holds(&grown, Vec2::new(p.x, p.y))) {
        return Err(no(String::from("some of the body stands out past its outline where it is widest, so one contour cannot go round it; type the outline to cut with profile=")));
    }
    Ok((grown, lo, hi))
}

/// The operations `how` on the feature `on` comes to, and what a person should know of them.
pub(crate) fn follow(lent: &Lent, how: &FromOp, on: &str, m: &Machine, tol: Tol) -> Result<(Vec<Op>, Vec<String>), Fault> {
    let find = |id: &str| lent.doc.stmts.iter().map(|s| s.evaluated()).find(|s| s.id() == Some(id));
    let one: Vec<alloc::boxed::Box<dyn Fn(Vec3) -> Vec3>> = alloc::vec![alloc::boxed::Box::new(|p| p)];
    let (name, feature, at) = match find(on) {
        Some(Stmt::Pattern { of, kind, count, .. }) => (of.as_str(), find(of), places(kind, *count)),
        f => (on, f, one),
    };
    let at = match lent.turn {
        Some(t) => at.into_iter().map(|g| crate::sides::turned(g, t)).collect::<Result<Vec<_>, _>>()?,
        None => at,
    };
    let home = crate::make::body_of(lent.doc, on);
    let body = &lent.bodies.iter().find(|b| b.id == home).ok_or(Fault::Upstream(home.into()))?.brep;
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for v in &body.vertices {
        (lo, hi) = (lo.min(v.p.z), hi.max(v.p.z));
    }
    let top = m.stock.map_or(hi, |s| s.aabb().max.z.max(hi));
    let up = |w: Vec3| libm::hypot(w.x, w.y) <= 10.0 * tol.ang * w.mag();
    let turned = |what: &str| no(alloc::format!("{name} does not open upwards, so this machine cannot reach it from above; turn the part over or on its side, which is a second setup: {what}"));
    let far = "put this step after a side line (side <id> down=<the face it then stands on> zero=[x y z])";
    match how {
        FromOp::Drill { peck, tool, feeds } => {
            let Some(p) = lent.holes.get(name) else {
                return Err(no(alloc::format!("{on} is not a hole; drill a hole or a pattern of one, or type points=, top= and depth=")));
            };
            let (mouth, into, _, h) = lent.stands(p);
            let t = m.tool(*tool).ok_or(Fault::Make(make_core::Refusal::UnknownTool { at: 0, tool: *tool }))?;
            let d = h.size.mm();
            if t.kind != ToolKind::Drill {
                return Err(no(alloc::format!("tool {tool} is not a drill; name a drill, or cut {name} with pocket")));
            }
            if h.slot.is_some() {
                return Err(no(alloc::format!("{name} is a slot, and a drill makes a round hole; cut it with pocket")));
            }
            if libm::fabs(t.dc - d) > tol.lin {
                return Err(no(alloc::format!("{name} is {} mm wide and tool {tool} is {} mm; use a drill of {} mm, or type points=, top= and depth= to drill it another size first", mm(d), mm(t.dc), mm(d))));
            }
            if !up(into) || (h.depth.is_some() && into.z > 0.0) {
                return Err(turned(far));
            }
            let point = |sig: f64| if sig > tol.ang && sig < core::f64::consts::PI - tol.ang { 0.5 * d / libm::tan(0.5 * sig) } else { 0.0 };
            let mut tips: Vec<(Vec2, f64)> = Vec::new();
            for g in &at {
                let q = g(mouth);
                if !up(g(mouth + into) - q) {
                    return Err(turned(far));
                }
                let Some((floor, _)) = bore(body, q, d, tol) else {
                    return Err(no(alloc::format!("the hole {name} at {} {} is not on the body any more; a later step took its wall away, so take this one out or change that one", mm(q.x), mm(q.y))));
                };
                // Through: the point clear of the far side. Blind: no deeper than the hole, its own point allowed for.
                let tip = match h.depth {
                    None => floor - point(t.sig),
                    Some(_) => (floor - h.tip.map_or(0.0, |deg| point(deg.to_radians()))).max(floor - point(t.sig)),
                };
                tips.push((Vec2::new(q.x, q.y), tip));
            }
            let mut notes = Vec::new();
            // A step of its own on the same feature cuts the head.
            let cut = |bored: bool| lent.doc.stmts.iter().any(|s| matches!(s.evaluated(), Stmt::From { on: o, op: FromOp::Sink { bore, .. }, .. } if o == on && *bore == bored));
            match h.head {
                Head::Plain => {}
                Head::Cbore { .. } if cut(true) => {}
                Head::Csink { .. } if cut(false) => {}
                Head::Cbore { .. } => notes.push(alloc::format!("only the bore of {name} is drilled; its counterbore is still to cut, with pocket on={on}")),
                Head::Csink { .. } => notes.push(alloc::format!("only the bore of {name} is drilled; its countersink is still to cut, with countersink on={on} and a tool of kind=chamfer")),
            }
            if h.depth.is_some() && h.tip.is_none() && point(t.sig) > tol.lin {
                notes.push(alloc::format!("{name} has a flat floor and the drill a point, so metal is left round its floor; the drill goes no deeper than the floor"));
            }
            // One operation for each run of holes of one depth, in the pattern's order.
            let mut ops: Vec<Op> = Vec::new();
            for (q, tip) in tips {
                match ops.last_mut() {
                    Some(Op::Drill { points, depth, .. }) if libm::fabs(top - *depth - tip) <= tol.lin => points.push(q),
                    _ => ops.push(Op::Drill { points: alloc::vec![q], top, depth: top - tip, peck: *peck, tool: *tool, feeds: *feeds }),
                }
            }
            Ok((ops, notes))
        }
        FromOp::Pocket { stepover, chord, climb, tool, feeds } => {
            if !(*chord > tol.lin) {
                return Err(Fault::Make(make_core::Refusal::BadParameter { what: "chord not positive" }));
            }
            // The loops where the feature stands, and the heights it runs between.
            let (loops, ends): (Vec<Vec<Vec3>>, [Vec3; 2]) = if let Some(p) = lent.holes.get(name) {
                let (mouth, into, way, h) = lent.stands(p);
                // The counterbore where there is one, the bore being a drill's; else the bore.
                let (d, deep) = match h.head {
                    Head::Plain => (h.size.mm(), h.depth),
                    Head::Cbore { d, h } => (d, Some(h)),
                    Head::Csink { .. } => return Err(no(alloc::format!("{name} has a countersink, and an end mill cuts no sloped wall; drill its bore with drill on={on}, and cut the countersink with countersink on={on}"))),
                };
                let across = into.cross(way);
                let r = 0.5 * d;
                let run = h.slot.map_or(0.0, |s| 0.5 * (s[0] - h.size.mm()));
                let half = libm::acos((1.0 - chord / r).max(0.0));
                let n = libm::ceil(core::f64::consts::PI / (2.0 * half)).max(2.0) as usize;
                let mut lp = Vec::new();
                for (c, a0) in [(run, -0.5), (-run, 0.5)] {
                    for k in 0..=n {
                        let (s, co) = libm::sincos(core::f64::consts::PI * (a0 + k as f64 / n as f64));
                        lp.push(mouth + way * (c + r * co) + across * (r * s));
                    }
                }
                let low = if deep.is_none() { Vec3::new(mouth.x, mouth.y, if into.z < 0.0 { lo } else { hi }) } else { mouth + into * deep.unwrap_or(0.0) };
                if deep.is_some() && into.z > 0.0 {
                    return Err(turned(far));
                }
                (alloc::vec![lp], [mouth, low])
            } else {
                let cut = match feature {
                    Some(Stmt::Combined { feature, op: brep_core::Op::Difference, .. }) => Some(&**feature),
                    // A body a boolean took away from another.
                    Some(f @ Stmt::Extrude { .. }) if lent.doc.stmts.iter().any(|s| matches!(s.evaluated(), Stmt::Boolean { op: brep_core::Op::Difference, b, .. } if b == name)) => Some(f),
                    _ => None,
                };
                let Some(f @ Stmt::Extrude { dir, length, taper, .. }) = cut else {
                    return Err(no(alloc::format!("{on} is not a cut with upright walls; pocket an extrude with as=cut, a hole or a slot, or type outline=, islands=, top= and depth=")));
                };
                if taper.is_some_and(|t| t != 0.0) {
                    return Err(no(alloc::format!("the walls of {name} lean, and this step cuts upright ones; take taper= out, or cut it another way")));
                }
                let (p, fr) = (lent.profile)(f)?;
                let fr = Frame { o: lent.point(fr.o), x: lent.way(fr.x), y: lent.way(fr.y), z: lent.way(fr.z) };
                let world = |l: &Loop| leaving(l, *chord).iter().map(|q| fr.at(q.x, q.y, 0.0)).collect::<Vec<_>>();
                let d = lent.way(Vec3::new(dir[0], dir[1], dir[2]));
                if !up(fr.z) {
                    return Err(turned(far));
                }
                (core::iter::once(&p.outer).chain(&p.holes).map(world).collect(), [fr.o, fr.o + d * (*length / d.mag())])
            };
            let mut ops = Vec::new();
            for g in &at {
                let e = ends.map(|q| g(q));
                if !up(e[1] - e[0]) {
                    return Err(turned(far));
                }
                let (a, b) = (e[0].z.min(e[1].z), e[0].z.max(e[1].z));
                let floor = a.max(lo);
                if b < hi - tol.lin && covered(body, &loops[0], g, b, tol) {
                    return Err(turned(far));
                }
                let flat: Vec<Vec<Vec2>> = loops.iter().map(|l| l.iter().map(|q| { let q = g(*q); Vec2::new(q.x, q.y) }).collect()).collect();
                let outline = flat.first().cloned().unwrap_or_default();
                ops.push(Op::Pocket2_5D { outline, islands: flat[1..].to_vec(), top, depth: top - floor, stepover: *stepover, chord: *chord, climb: *climb, tool: *tool, feeds: *feeds });
            }
            Ok((ops, Vec::new()))
        }
        FromOp::Sink { bore, tool, feeds } => crate::rims::sink(lent, name, &at, *bore, *tool, feeds, m, top, tol),
        FromOp::Turn { .. } | FromOp::Centre { .. } | FromOp::PartOff { .. } | FromOp::CutThread { .. } | FromOp::Bore { .. } | FromOp::Slice { .. } | FromOp::Bevel { .. } => Err(Fault::NotSweep),
        FromOp::Contour { chord, tool, feeds } => {
            if !(*chord > tol.lin) {
                return Err(Fault::Make(make_core::Refusal::BadParameter { what: "chord not positive" }));
            }
            let (profile, low, _) = outline(body, *chord, tol)?;
            Ok((alloc::vec![Op::Contour { profile, top, depth: top - low, side: Side::Outside, tool: *tool, feeds: *feeds }], Vec::new()))
        }
    }
}

/// Whether the body stands over the cut's outline just above where the cut begins, on both sides of its wall: a cut nothing opens from above.
fn covered(b: &Brep, l: &[Vec3], g: &dyn Fn(Vec3) -> Vec3, z: f64, tol: Tol) -> bool {
    let (p, q) = (g(l[0]), g(l[1]));
    let (m, e) = ((p + q) * 0.5, q - p);
    let n = Vec3::new(-e.y, e.x, 0.0) * (1e-2 / e.mag());
    [m + n, m - n].iter().all(|q| matches!(brep_core::point_in_solid(b, Vec3::new(q.x, q.y, z + 1e-3), tol), Ok(brep_core::Where::Inside)))
}

/// The program of a short form, what a person should know of it, and where its frame stands where that is not the design's.
pub(crate) fn made(lent: &Lent, how: &FromOp, on: &str, m: &Machine, tol: Tol) -> Result<(make_core::Program, Vec<String>, Option<Frame>), Fault> {
    if let FromOp::Turn { .. } | FromOp::Centre { .. } | FromOp::PartOff { .. } | FromOp::CutThread { .. } | FromOp::Bore { .. } = how {
        return crate::turning::turned(lent, how, on, m, tol).map(|(p, n, at)| (p, n, Some(at)));
    }
    if let FromOp::Bevel { tool, feeds } = how {
        return crate::rims::bevel(lent, on, *tool, feeds, m, tol).map(|(p, n)| (p, n, None));
    }
    if let FromOp::Slice { chord, up, print } = how {
        return printed(lent, on, *chord, *up, print, m, tol).map(|(p, n, at)| (p, n, Some(at)));
    }
    let (ops, notes) = follow(lent, how, on, m, tol)?;
    let p = crate::make::generate_all(&ops, m, make_core::Tol { lin: tol.lin, ang: tol.ang }).map_err(Fault::Make)?;
    Ok((p, notes, None))
}

/// The body `on` stands in, sliced (MAKE-PRINT SR1961).
fn printed(lent: &Lent, on: &str, chord: f64, up: [f64; 3], print: &make_core::print::Print, m: &Machine, tol: Tol) -> Result<(make_core::Program, Vec<String>, Frame), Fault> {
    let home = crate::make::body_of(lent.doc, on);
    let body = &lent.bodies.iter().find(|b| b.id == home).ok_or(Fault::Upstream(home.into()))?.brep;
    if !(chord > tol.lin) {
        return Err(Fault::Make(make_core::Refusal::BadParameter { what: "chord not positive" }));
    }
    let z = Vec3::new(up[0], up[1], up[2]);
    if !(z.mag() > tol.lin) {
        return Err(no(String::from("up= is the way of the design that stands upwards on the bed, as [0 0 1]; give it a length")));
    }
    let t = brep_core::tessellate(body, chord, tol).map_err(|_| no(String::from("the body cannot be laid out in triangles for the printer; change its shape a little")))?.mesh;
    // Turned with the design's x across the bed where it can be.
    let x = if libm::fabs(z.x) < 0.9 * z.mag() { Vec3::new(1.0, 0.0, 0.0) } else { Vec3::new(0.0, 1.0, 0.0) };
    let at = Frame::new(Vec3::ZERO, z, x).map_err(Fault::Brep)?;
    let (mut lo, mut hi) = (Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY), Vec3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY));
    for p in &t.positions {
        let (x, y, z) = at.local(*p);
        (lo, hi) = (Vec3::new(lo.x.min(x), lo.y.min(y), lo.z.min(z)), Vec3::new(hi.x.max(x), hi.y.max(y), hi.z.max(z)));
    }
    let (size, bed) = (hi - lo, m.envelope);
    let room = bed.max - bed.min;
    if size.x > room.x || size.y > room.y || size.z > bed.max.z {
        return Err(no(alloc::format!("the body stands {} by {} by {} mm on the bed, and the printer reaches {} by {} by {}; turn it with up=, split it, or use a larger printer", mm(size.x), mm(size.y), mm(size.z), mm(room.x), mm(room.y), mm(bed.max.z))));
    }
    // The bed's middle under the box's, the lowest point at 0.
    let (a, b) = ((lo + hi) * 0.5, (bed.min + bed.max) * 0.5);
    let at = Frame { o: at.at(a.x - b.x, a.y - b.y, lo.z), ..at };
    let q = |i: u32| {
        let (x, y, z) = at.local(t.positions[i as usize]);
        Vec3::new(x, y, z)
    };
    let tris: Vec<[Vec3; 3]> = t.triangles.iter().map(|t| [q(t[0]), q(t[1]), q(t[2])]).collect();
    let mt = make_core::Tol { lin: tol.lin, ang: tol.ang };
    let (p, ls) = make_core::slice::slice_standing(&tris, print, m, mt).map_err(Fault::Make)?;
    let mut notes = Vec::new();
    if let Some(l) = ls.iter().find(|l| l.degenerate.is_some()) {
        notes.push(alloc::format!("at {} mm the body is too thin for all its perimeters=, and fewer are laid there; ask for fewer, or use a smaller width=", mm(l.z)));
    }
    let short = size.z - ls.last().map_or(0.0, |l| l.z);
    if short > 0.1 * print.params.layer_h {
        notes.push(alloc::format!("the top {} mm are less than a layer and are not printed", mm(short)));
    }
    Ok((p, notes, at))
}
