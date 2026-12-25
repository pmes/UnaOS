// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Vug (CODEX §2, "CAD viewing, editing, and CAM/Slicing"), seam shared-core — turning the outside of a round part from bar, and
//! holding a lathe's program against the bar, the chuck and the part (MAKE-TURN, LEDGER SR1959).
//!
//! THE LATHE'S FRAME. Z runs along the bar's axis, away from the chuck; 0 is the finished end face. X is a RADIUS. Y is always 0. The
//! stock is a bar: `StockShape::Cylinder`, its origin on the axis at the end in the chuck. A program's X and Z are the tool's
//! imaginary point: where the nose touches a diameter and where it touches a face, which is how a tool is set to zero.
//!
//! THE TOOL ([`Tool::turning`]). A nose, a quarter of a millimetre or so in radius, and two straight edges that leave it. Seen with the
//! chuck on the left and the axis below: the leading edge rises at `lead` degrees from the direction the tool is fed, toward the chuck
//! (95: it leans back 5 from a square shoulder), and the trailing edge rises at `back` degrees behind. Both edges are taken to run on
//! for ever, so a wall that would touch them further up is seen; the holder is not modelled.
//!
//! [`turn`]: face the end in steps, rough along the bar in steps to within `leave` of the outline, follow the outline once at `leave`,
//! then the finishing pass on it. The nose's middle runs on the outline set off by the nose's radius ([`crate::offset`], the one offset),
//! so a taper and a round come out as drawn. Rounds are short straight moves. The outline is one the caller has made of straight sides.
//!
//! [`verify`], through [`crate::verify::verify`]: arithmetic ([`setup_check`]), then the bar cut on a lattice of its half section, then the
//! finished part's surface held against the tool at every move. The third is exact in the tool and the move and sampled along the part.

use alloc::{collections::BTreeSet, string::String, vec::Vec};
use libm::{atan2, ceil, cos, fabs, hypot, sin, tan};

use crate::geom::{Length, Tol, Vec2, Vec3};
use crate::machine::{Machine, MachineKind, StockShape, Tool, ToolKind};
use crate::program::{Move, Program, Spin};
use crate::validate::Refusal;
use crate::verify::{Forecast, Limits, Setup};

/// How far a tool stands clear of the bar when it moves fast, in millimetres of the program (1 mm, or 0.04 inch).
pub(crate) fn clear(m: &Machine) -> f64 {
    if m.units == crate::Units::Inch { 0.04 } else { 1.0 }
}

/// A turning tool's shape: the nose's radius, and the two edges' angles in radians (see the head of this file).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Turning {
    pub nose: f64,
    pub lead: f64,
    pub back: f64,
}

impl Tool {
    /// A turning tool's shape (its fields read as [`ToolKind::Turning`] says), None for any other kind or for one that is no tool.
    pub fn turning(&self) -> Option<Turning> {
        if self.kind != ToolKind::Turning {
            return None;
        }
        let t = Turning { nose: 0.5 * self.dc, lead: self.sig.to_radians(), back: self.ramp_deg?.to_radians() };
        let fine = t.nose > 0.0 && t.back > 0.0 && t.lead > 0.0 && t.back + t.lead < core::f64::consts::PI && t.back < core::f64::consts::FRAC_PI_2;
        fine.then_some(t)
    }
}

/// One turning step. `outline`: the part's half outline as (z, radius), z falling from 0, the finished end; its last point is the
/// part's other end.
#[derive(Clone, Debug, PartialEq)]
pub struct Turn {
    pub outline: Vec<Vec2>,
    /// The stretch to cut, as distances from the finished end. A step that starts further in than 0 does not face, and starts where the
    /// outline is at its widest.
    pub from: f64,
    pub to: f64,
    /// The depth of a roughing cut, on the radius; what is left for the finishing pass.
    pub step: f64,
    pub leave: f64,
    /// Advance a turn, roughing and finishing; the spindle's speed.
    pub feed: f64,
    pub finish: f64,
    pub rpm: f64,
    pub tool: u32,
}

/// (z, r) of a program's position.
fn zr(v: Vec3) -> Vec2 {
    Vec2::new(v.z, v.x)
}

fn at(z: f64, x: f64) -> Vec3 {
    Vec3::new(x, 0.0, z)
}

fn lerp(a: Vec2, b: Vec2, t: f64) -> Vec2 {
    a + (b - a) * t
}

/// The path of the nose's middle at `d` off the outline, from the front to the back; z never rises along it.
pub(crate) fn chain(outline: &[Vec2], d: f64, tol: Tol) -> Result<Vec<Vec2>, Refusal> {
    let (first, last) = (outline[0], outline[outline.len() - 1]);
    let deep = 10.0 * (outline.iter().map(|q| q.y).fold(0.0, f64::max) + d) + 1.0;
    let mut poly = alloc::vec![Vec2::new(first.x, -deep)];
    poly.extend_from_slice(outline);
    // On past the end, so that the nose clears it.
    poly.push(Vec2::new(last.x - 4.0 * d, last.y));
    poly.push(Vec2::new(last.x - 4.0 * d, -deep));
    let rings = crate::offset::rings(&crate::offset::side_loop(&poly, true, tol)?, d, tol)?;
    let size = |r: &Vec<crate::offset::El>| fabs(crate::offset::measure(r, tol).0);
    let ring = rings.iter().max_by(|a, b| size(a).total_cmp(&size(b))).ok_or(Refusal::NoRings)?;
    // Up the front, along the top toward the chuck, down the back.
    let mut pts = crate::offset::flatten(&crate::offset::reversed_ring(ring), (0.02 * d).max(10.0 * tol.lin), tol);
    if crate::geom::signed_area2(&pts) < 0.0 {
        pts.reverse();
    }
    let below = |q: &Vec2| q.y < -0.5 * deep;
    let k = (0..pts.len()).find(|&i| below(&pts[i]) && !below(&pts[(i + 1) % pts.len()])).ok_or(Refusal::NoRings)?;
    pts.rotate_left(k + 1);
    let mut top: Vec<Vec2> = pts.into_iter().take_while(|q| !below(q)).collect();
    // From where the outline's own first side starts: the corner before it is the faced end's.
    let e = outline[1] - outline[0];
    let s = outline[0] + Vec2::new(e.y, -e.x) * (d / e.length());
    if let Some(i) = (0..top.len()).min_by(|&i, &j| (top[i] - s).length().total_cmp(&(top[j] - s).length())) {
        top.drain(..i);
    }
    if top.windows(2).any(|w| w[1].x > w[0].x + tol.lin) {
        return Err(Refusal::NoRings);
    }
    Ok(top)
}

/// The part of `c` between z = `hi` and z = `lo`.
pub(crate) fn clip(c: &[Vec2], hi: f64, lo: f64, tol: Tol) -> Vec<Vec2> {
    let mut out: Vec<Vec2> = Vec::new();
    for w in c.windows(2) {
        let (a, b) = (w[0], w[1]);
        if b.x > hi + tol.lin || a.x < lo - tol.lin {
            continue;
        }
        let cut = |z: f64| if a.x - b.x > tol.lin { lerp(a, b, ((a.x - z) / (a.x - b.x)).clamp(0.0, 1.0)) } else { a };
        let p = if a.x > hi { cut(hi) } else { a };
        let q = if b.x < lo { cut(lo) } else { b };
        for v in [p, q] {
            if out.last().is_none_or(|l| (*l - v).length() > tol.lin) {
                out.push(v);
            }
        }
    }
    out
}

/// The stretches of `c` below height `x`: the points of `c` that lead down to it from the last height or the crest before it (one where
/// the stretch is open at the front), and where it ends.
pub(crate) fn below(c: &[Vec2], x: f64, last: f64, tol: Tol) -> Vec<(Option<Vec<Vec2>>, Vec2)> {
    let mut out = Vec::new();
    let mut way: Option<Option<Vec<Vec2>>> = if c[0].y < x - tol.lin { Some(None) } else { None };
    for i in 0..c.len() - 1 {
        let (a, b) = (c[i], c[i + 1]);
        if way.is_none() && b.y < x - tol.lin && a.y >= x - tol.lin {
            let p = lerp(a, b, if a.y - b.y > tol.lin { ((a.y - x) / (a.y - b.y)).clamp(0.0, 1.0) } else { 0.0 });
            let mut down = alloc::vec![p];
            let mut j = i;
            loop {
                let (q, r) = (c[j], *down.last().unwrap_or(&p));
                if q.y > last {
                    down.push(lerp(r, q, ((last - r.y) / (q.y - r.y)).clamp(0.0, 1.0)));
                    break;
                }
                down.push(q);
                if j == 0 || c[j - 1].y < q.y {
                    break;
                }
                j -= 1;
            }
            down.reverse();
            way = Some(Some(down));
        } else if way.is_some() && b.y > x + tol.lin {
            let p = if a.y >= x { a } else { lerp(a, b, (x - a.y) / (b.y - a.y)) };
            out.extend(way.take().map(|w| (w, p)));
        }
    }
    out.extend(way.map(|w| (w, c[c.len() - 1])));
    out
}

/// The bar: its radius, its end in the chuck and its free end.
pub(crate) fn bar(m: &Machine) -> Option<(f64, f64, f64)> {
    match m.stock?.shape {
        StockShape::Cylinder { radius, height } => m.stock.map(|s| (radius, s.origin.z, s.origin.z + height)),
        StockShape::Box { .. } => None,
    }
}

/// The program that turns `t` on `m`, and what the nose leaves in the outline's sharpest inside corner, at most.
pub fn turn(t: &Turn, m: &Machine, tol: Tol) -> Result<(Program, f64), Refusal> {
    let bad = |what| Refusal::BadParameter { what };
    if m.kind != MachineKind::Lathe2 {
        return Err(Refusal::NotThisMachine { at: 0, lathe: false });
    }
    let (big, _, front) = bar(m).ok_or(bad("no round bar"))?;
    let tl = m.tool(t.tool).ok_or(Refusal::UnknownTool { at: 0, tool: t.tool })?;
    let k = tl.turning().ok_or(bad("not a turning tool"))?;
    let end = t.outline.last().map_or(0.0, |q| -q.x);
    if t.outline.len() < 2 || t.outline.windows(2).any(|w| w[1].x > w[0].x + tol.lin) || fabs(t.outline[0].x) > tol.lin || t.outline.iter().any(|q| q.y < -tol.lin) {
        return Err(bad("the outline"));
    }
    if !(t.step > tol.lin) || t.step > tl.apmx + tol.lin {
        return Err(bad("step"));
    }
    if !(t.leave > tol.lin) || t.leave > t.step {
        return Err(bad("leave"));
    }
    if !(t.from >= 0.0 && t.to > t.from + tol.lin && t.to <= end + tol.lin) {
        return Err(bad("the stretch to turn"));
    }
    if !(t.feed > 0.0 && t.finish > 0.0 && t.rpm > 0.0) {
        return Err(bad("feed or speed not positive"));
    }
    // The outline's own heights in the stretch, and its walls against the tool's edges.
    let within = clip(&t.outline, -t.from, -t.to, tol);
    let top = within.iter().map(|q| q.y).fold(0.0, f64::max);
    if t.from <= tol.lin && top > big + tol.lin {
        return Err(Refusal::BarTooThin { by: top - big });
    }
    if t.from <= tol.lin && front < -tol.lin {
        return Err(Refusal::BarTooShort { by: -front });
    }
    // (A wall that goes down right where the stretch ends is past it.)
    for w in within.windows(2).filter(|w| w[0].x > -t.to + tol.lin || w[1].y > w[0].y) {
        let (run, rise) = (w[0].x - w[1].x, w[1].y - w[0].y);
        let a = atan2(fabs(rise), run.max(0.0));
        let (can, back) = if rise > 0.0 { (k.lead, false) } else { (k.back, true) };
        if fabs(rise) > tol.lin && a > can + 1e-6 {
            return Err(Refusal::WallTooSteep { z: w[0].x, wall: a.to_degrees(), edge: can.to_degrees(), back });
        }
    }
    let facing = t.from <= tol.lin;
    if facing && front > tol.lin && k.lead < core::f64::consts::FRAC_PI_2 - 1e-9 {
        return Err(Refusal::WallTooSteep { z: 0.0, wall: 90.0, edge: k.lead.to_degrees(), back: false });
    }
    if !facing && within[0].y < top - tol.lin {
        return Err(bad("where the stretch starts"));
    }
    let (r, c) = (k.nose, clear(m));
    // The nose's middle goes from where the stretch starts to where it ends, its point a nose's radius past that; the path is set off the
    // whole outline, so what stands there is kept.
    let stop = -t.to;
    let path = |d: f64| -> Result<Vec<Vec2>, Refusal> {
        let p = clip(&chain(&t.outline, d, tol)?, if facing { f64::INFINITY } else { -t.from }, stop, tol);
        if p.len() < 2 { Err(bad("the stretch to turn")) } else { Ok(p) }
    };
    let (rough, fine) = (path(r + t.leave)?, path(r)?);
    // What the nose cannot reach: nothing but the round it leaves in an inside corner.
    let mut left = 0.0f64;
    for w in within.windows(2) {
        for q in [w[0], (w[0] + w[1]) * 0.5] {
            if q.x < stop + r || (!facing && q.x > -t.from - r) {
                continue;
            }
            let off = fine.windows(2).map(|s| to_segment(q, s[0], s[1])).fold(f64::INFINITY, f64::min) - r;
            left = left.max(off);
            if off > 0.5 * r {
                return Err(Refusal::GrooveTooNarrow { z: q.x, nose: r });
            }
        }
    }

    let mut p = Program::new(m.units);
    p.moves.push(Move::Lathe);
    let say = |v: f64| crate::gcode::said(v);
    let mm = if m.units == crate::Units::Inch { "inch" } else { "mm" };
    p.moves.push(Move::Comment(alloc::format!("X is the radius in {mm}, Z runs along the bar from the finished end face, away from the chuck")));
    p.moves.push(Move::Comment(alloc::format!("tool {}: nose radius {} {mm}, edges {} and {} degrees, zeroed where the nose touches a diameter and a face", t.tool, say(r), say(tl.sig), say(tl.ramp_deg.unwrap_or(0.0)))));
    p.moves.push(Move::Comment(alloc::format!("the spindle holds {} turns a minute at every diameter", say(t.rpm))));
    if m.loaded != Some(t.tool) {
        p.moves.push(Move::ToolChange { tool: t.tool });
    }
    p.moves.push(Move::Spindle(Spin::Cw(t.rpm)));
    let out = big + r + c;
    let ahead = front.max(0.0) + r + c + if k.lead < core::f64::consts::FRAC_PI_2 { big / tan(k.lead) } else { 0.0 };
    let (feed, finish) = (t.feed * t.rpm, t.finish * t.rpm);
    // Moves are of the nose's middle; the program names its point.
    let mut go = |z: f64, x: f64, f: Option<f64>| {
        let to = at(z - r, x - r);
        p.moves.push(match f {
            Some(feed) => Move::Linear { to, feed },
            None => Move::Rapid { to },
        });
    };
    go(ahead, out, None);
    if facing {
        let n = ceil((front / t.step) - 1e-9).max(0.0) as usize;
        for i in 1..=n {
            let z = (front - i as f64 * t.step).max(0.0) + r;
            go(z, out, None);
            go(z, 0.0, Some(feed));
            go(z + c, 0.0, Some(feed));
            go(z + c, out, None);
        }
    }
    // The corner a wall's foot is left by before the tool goes straight out: past what a leaning edge has left standing on it.
    let off = 0.2 * c + t.step * (-tan(core::f64::consts::FRAC_PI_2 - k.lead)).max(0.0);
    let base = big + r;
    let low = rough.iter().map(|q| q.y).fold(f64::INFINITY, f64::min);
    let mut i = 1;
    let mut last = base;
    while last - low > t.step + tol.lin {
        let x = base - i as f64 * t.step;
        for (way, q) in below(&rough, x, last, tol) {
            match way {
                // A stretch that starts further in is stepped down into where it starts.
                None if !facing => {
                    go(rough[0].x, out, None);
                    go(rough[0].x, x, Some(feed));
                    go(q.x, x, Some(feed));
                    go(q.x, out, Some(feed));
                }
                None => {
                    go(ahead, out, None);
                    go(ahead, x, None);
                    go(q.x, x, Some(feed));
                    if q.x + 2.0 * off < ahead {
                        go(q.x + off, x + off, Some(feed));
                        go(q.x + off, out, None);
                    } else {
                        go(q.x, out, Some(feed));
                    }
                }
                Some(down) => {
                    go(down[0].x, out, None);
                    for d in &down {
                        go(d.x, d.y, Some(feed));
                    }
                    go(q.x, x, Some(feed));
                    go(q.x, out, Some(feed));
                }
            }
        }
        last = x;
        i += 1;
    }
    for (way, f) in [(&rough, feed), (&fine, finish)] {
        if facing {
            go(ahead, out, None);
            go(ahead, way[0].y, None);
        } else {
            go(way[0].x, out, None);
        }
        for q in way {
            go(q.x, q.y, Some(f));
        }
        go(way[way.len() - 1].x, out, Some(f));
    }
    go(ahead, out, None);
    p.moves.push(Move::Spindle(Spin::Off));
    Ok((p, left))
}

pub(crate) fn to_segment(p: Vec2, a: Vec2, b: Vec2) -> f64 {
    let e = b - a;
    let l = e.dot(e);
    let t = if l > 0.0 { ((p - a).dot(e) / l).clamp(0.0, 1.0) } else { 0.0 };
    (p - (a + e * t)).length()
}

// ---- The tool's shape, moved ----

/// A lathe's tool as the check has it.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Cutter {
    Turn(Turning),
    /// MAKE-TURN-INSIDE (SR1966): a boring bar; a drill on the centre line, its radius and how high its point is.
    Bore(crate::inside::Boring),
    Drill { r: f64, cone: f64 },
    /// MAKE-PART-OFF (SR1967): a blade, how wide.
    Part { w: f64 },
    /// MAKE-THREAD-CUT (SR1968): a threading point: half its angle, half its width.
    Thread { half: f64, wide: f64 },
}

/// How a tool goes over a move.
#[derive(Clone, Copy, Debug, PartialEq)]
enum How {
    Fast,
    Feed,
    /// In step with the spindle, this far a turn.
    Thread(f64),
}

impl Cutter {
    pub(crate) fn of(t: &Tool) -> Option<Cutter> {
        match t.kind {
            ToolKind::Turning => t.turning().map(Cutter::Turn),
            ToolKind::Boring => t.boring().map(Cutter::Bore),
            ToolKind::Drill if t.dc > 0.0 => {
                let flat = !(t.sig > 1e-9 && t.sig < core::f64::consts::PI - 1e-9);
                Some(Cutter::Drill { r: t.radius(), cone: if flat { 0.0 } else { t.radius() / tan(0.5 * t.sig) } })
            }
            ToolKind::Parting if t.dc > 0.0 => Some(Cutter::Part { w: t.dc }),
            ToolKind::Threading => t.threading().map(|(half, wide)| Cutter::Thread { half, wide }),
            _ => None,
        }
    }
    /// The nose's radius, None where it has none.
    fn nose(&self) -> Option<f64> {
        match self {
            Cutter::Turn(k) => Some(k.nose),
            Cutter::Bore(k) => Some(k.nose),
            Cutter::Drill { .. } | Cutter::Part { .. } | Cutter::Thread { .. } => None,
        }
    }
    /// The middle of the nose, or the drill's point, where the program's point is `v`.
    fn mid(&self, v: Vec3) -> Vec2 {
        zr(v) + match self {
            Cutter::Turn(k) => Vec2::new(k.nose, k.nose),
            Cutter::Bore(k) => Vec2::new(k.nose, -k.nose),
            Cutter::Drill { .. } | Cutter::Part { .. } | Cutter::Thread { .. } => Vec2::new(0.0, 0.0),
        }
    }
    fn over(&self, a: Vec2, b: Vec2) -> Sweep {
        match self {
            Cutter::Turn(k) => Sweep::Wedge(Swept::new(k, a, b)),
            Cutter::Bore(k) => Sweep::Hull(crate::inside::Hull::boring(k, a, b)),
            Cutter::Drill { r, cone } => Sweep::Hull(crate::inside::Hull::drill(*r, *cone, a, b)),
            Cutter::Part { w } => Sweep::Hull(crate::inside::Hull::blade(*w, a, b)),
            Cutter::Thread { half, wide } => Sweep::Hull(crate::inside::Hull::point(*half, *wide, a, b)),
        }
    }
    /// The least radius it comes to on the way.
    fn low(&self, a: Vec2, b: Vec2) -> f64 {
        match self {
            Cutter::Turn(k) => a.y.min(b.y) - k.nose,
            Cutter::Part { .. } | Cutter::Thread { .. } => a.y.min(b.y),
            _ => 0.0,
        }
    }
}

/// A tool over one straight move.
pub(crate) enum Sweep {
    Wedge(Swept),
    Hull(crate::inside::Hull),
}

impl Sweep {
    pub(crate) fn dist(&self, p: Vec2) -> f64 {
        match self {
            Sweep::Wedge(s) => s.dist(p),
            Sweep::Hull(h) => h.dist(p),
        }
    }
}

/// A turning tool over one straight move: every point the wedge between its edges, rounded by the nose, passes over.
pub(crate) struct Swept {
    a: Vec2,
    b: Vec2,
    nose: f64,
    /// The edges' directions, and the sides that bound the wedge moved from `a` to `b`: a normal and its height.
    edges: [Vec2; 2],
    sides: [(Vec2, f64); 3],
}

impl Swept {
    /// From the nose's middle `a` to `b`.
    fn new(k: &Turning, a: Vec2, b: Vec2) -> Swept {
        // Angles from +Z toward +X: the trailing edge at `back`, the leading one at 180 - `lead`.
        let (u, v) = (Vec2::new(cos(k.back), sin(k.back)), Vec2::new(-cos(k.lead), sin(k.lead)));
        let (nu, nv) = (Vec2::new(u.y, -u.x), Vec2::new(-v.y, v.x));
        let side = |n: Vec2| (n, n.dot(a).max(n.dot(b)));
        let e = b - a;
        let l = e.length();
        // The side the move itself draws, where one of its two normals looks away from both edges.
        let third = [Vec2::new(e.y, -e.x), Vec2::new(-e.y, e.x)].into_iter().find(|n| l > 0.0 && n.dot(u) < 0.0 && n.dot(v) < 0.0);
        let third = third.map_or(side(nu), |n| side(n * (1.0 / l)));
        Swept { a, b, nose: k.nose, edges: [u, v], sides: [side(nu), side(nv), third] }
    }

    /// The signed distance of `p` from it: negative inside, by at least how deep.
    pub(crate) fn dist(&self, p: Vec2) -> f64 {
        let s = self.sides.iter().map(|(n, h)| n.dot(p) - h).fold(f64::NEG_INFINITY, f64::max);
        if s <= 0.0 {
            return s - self.nose;
        }
        let mut d = to_segment(p, self.a, self.b);
        for q in [self.a, self.b] {
            for e in self.edges {
                let t = (p - q).dot(e).max(0.0);
                d = d.min((p - (q + e * t)).length());
            }
        }
        d - self.nose
    }
}

// ---- Arithmetic ----

/// What [`crate::validate::check`] asks of a fast move on a lathe in place of the safe Z: that it stays clear of the bar as it was put in,
/// or goes straight out: of the metal beside it, or of the hole it is in. `t`: the tool; None: taken as a point.
pub(crate) fn rapid_clear(m: &Machine, t: Option<&Tool>, from: Vec3, to: Vec3, tol: Tol) -> bool {
    let Some((big, _, front)) = bar(m) else { return true };
    let k = match t.and_then(Cutter::of) {
        Some(Cutter::Turn(k)) => Some(k),
        Some(Cutter::Part { .. }) | None => None,
        Some(Cutter::Thread { wide, .. }) => {
            let ahead = |q: Vec3| q.z - wide >= front - tol.lin;
            let beside = |q: Vec3| q.x >= big - tol.lin;
            return (beside(from) && beside(to)) || (ahead(from) && ahead(to)) || (fabs(to.z - from.z) <= tol.lin && to.x >= from.x);
        }
        Some(_) => {
            // Nothing of it is ahead of its point.
            let ahead = |q: Vec3| q.z >= front - tol.lin;
            return (ahead(from) && ahead(to)) || (fabs(to.x - from.x) <= tol.lin && to.z >= from.z);
        }
    };
    let lean = k.map_or(0.0, |k| if k.lead < core::f64::consts::FRAC_PI_2 { 1.0 / tan(k.lead) } else { 0.0 });
    let beside = |q: Vec3| q.x >= big - tol.lin;
    let ahead = |q: Vec3| q.z - (big - q.x).max(0.0) * lean >= front - tol.lin;
    (beside(from) && beside(to)) || (ahead(from) && ahead(to)) || (fabs(to.z - from.z) <= tol.lin && to.x >= from.x)
}

/// The rest of the arithmetic, for a lathe: the chuck, the centre line, and that every move is one a lathe makes.
pub(crate) fn setup_check(p: &Program, m: &Machine, setup: &Setup, tol: Tol, out: &mut Vec<Refusal>) {
    let Some((big, base, front)) = bar(m) else {
        out.push(Refusal::BadParameter { what: "no round bar" });
        return;
    };
    if !(setup.chuck > tol.lin) {
        out.push(Refusal::ChuckNotSaid);
        return;
    }
    let jaws = base + setup.chuck;
    let mut tool = m.loaded.and_then(|n| m.tool(n));
    crate::thread::index(p, tol, out);
    let mut was: Option<Vec3> = None;
    let mut parted: Option<f64> = None;
    for (i, mv) in p.moves.iter().enumerate() {
        let to = match mv {
            Move::Rapid { to } | Move::Linear { to, .. } | Move::Thread { to, .. } => *to,
            Move::ToolChange { tool: n } => {
                tool = m.tool(*n);
                continue;
            }
            _ => continue,
        };
        // The leading edge leans toward the chuck where it is less than square.
        let k = tool.and_then(|t| t.turning());
        let nose = k.map_or(0.0, |k| k.nose);
        if to.z < jaws - tol.lin {
            out.push(Refusal::InChuck { at: i, past: jaws - to.z });
        }
        let over = match tool.and_then(Cutter::of) {
            Some(Cutter::Part { w }) => crate::inside::most_past(w),
            _ => nose,
        };
        if to.x < -over - tol.lin {
            out.push(Refusal::PastCentre { at: i, past: -over - to.x });
        }
        // MAKE-PART-OFF (SR1967): nothing holds the part once a blade has been in the bar; it only comes out again.
        if parted.is_some_and(|x| to.x < x - tol.lin || !matches!(mv, Move::Rapid { .. })) {
            out.push(Refusal::PartedOff { at: i });
        }
        if let (Some(Cutter::Part { .. }), Move::Linear { .. }, true) = (tool.and_then(Cutter::of), mv, to.x < big) {
            parted = Some(to.x);
        }
        // MAKE-TURN-INSIDE (SR1966): a tool that goes into the end of the bar, no deeper than it is long; a drill on the centre line, a boring
        // bar no nearer to it than its own width leaves room for.
        let ends = [was.replace(to).unwrap_or(to), to];
        if let Some((t, Cutter::Part { .. })) = tool.and_then(|t| Cutter::of(t).map(|c| (t, c))) {
            let deep = big - ends[0].x.min(ends[1].x);
            if deep > t.lf + tol.lin {
                out.push(Refusal::TooDeepForTool { at: i, tool: t.number, deep, lf: t.lf });
            }
        }
        let low = ends[0].z.min(ends[1].z);
        if let (Some(t), true) = (tool, low < front - tol.lin) {
            let narrow = ends[0].x.min(ends[1].x);
            match Cutter::of(t) {
                Some(Cutter::Bore(k)) if 2.0 * narrow < k.dmin - tol.lin => out.push(Refusal::BarTooWide { at: i, tool: t.number, across: 2.0 * narrow, dmin: k.dmin }),
                Some(Cutter::Drill { .. }) if ends.iter().any(|q| fabs(q.x) > tol.lin) => out.push(Refusal::NotCheckable { what: "a drill off the centre" }),
                Some(Cutter::Bore(_) | Cutter::Drill { .. }) if front - low > t.lf + tol.lin => {
                    out.push(Refusal::TooDeepForTool { at: i, tool: t.number, deep: front - low, lf: t.lf });
                }
                _ => {}
            }
        }
    }
}

/// MAKE-SIDES (SR1964): every move's sweep in the half section (z, radius), and the least radius it comes to.
pub(crate) fn sweeps(p: &Program, m: &Machine) -> Result<Vec<(Sweep, f64)>, Refusal> {
    let moves = runs(p, m)?;
    // (A thread is not cut in the check: the side after it finds the plain shaft.)
    let mut out: Vec<(Sweep, f64)> = moves.iter().filter(|r| !matches!(r.4, How::Thread(_))).map(|(_, k, a, b, _, _)| (k.over(*a, *b), k.low(*a, *b))).collect();
    // What stood behind the cut stays in the chuck (MAKE-PART-OFF SR1967).
    out.extend(parted_at(&moves, m).map(|z| (Sweep::Hull(crate::inside::Hull::behind(z)), f64::NEG_INFINITY)));
    Ok(out)
}

/// Where the program cuts the part off the bar: the blade's side toward the chuck; None where it does not.
fn parted_at(moves: &[(usize, Cutter, Vec2, Vec2, How, u32)], m: &Machine) -> Option<f64> {
    let (big, ..) = bar(m)?;
    moves.iter().rev().find(|(_, k, a, b, how, _)| *how == How::Feed && matches!(k, Cutter::Part { .. }) && a.y.min(b.y) < big).map(|(_, _, _, b, _, _)| b.x)
}

// ---- The simulation ----

/// The bar's half section as signed distances on a lattice that tiles it.
struct Half {
    /// (z of the chuck end, cell in z, cell in r, nodes in z, nodes in r)
    base: f64,
    hz: f64,
    hr: f64,
    nz: usize,
    nr: usize,
    s: Vec<f32>,
}

impl Half {
    fn at(&self, i: usize, j: usize) -> Vec2 {
        Vec2::new(self.base + (i as f64 + 0.5) * self.hz, (j as f64 + 0.5) * self.hr)
    }
    /// The metal, each node a ring.
    fn volume(&self) -> f64 {
        let mut v = 0.0;
        for i in 0..self.nz {
            for j in 0..self.nr {
                let part = (0.5 - self.s[i * self.nr + j] as f64 / self.hz.max(self.hr)).clamp(0.0, 1.0);
                v += core::f64::consts::TAU * (j as f64 + 0.5) * self.hr * self.hr * self.hz * part;
            }
        }
        v
    }
}

/// The program's straight moves with the nose's middle (a drill's point) at each end, the move's index and its tool.
fn runs<'a>(p: &'a Program, m: &'a Machine) -> Result<Vec<(usize, Cutter, Vec2, Vec2, How, u32)>, Refusal> {
    let mut tool = m.loaded;
    let mut from: Option<Vec3> = None;
    let mut out = Vec::new();
    for (i, mv) in p.moves.iter().enumerate() {
        let (to, how) = match mv {
            Move::Rapid { to } => (*to, How::Fast),
            Move::Linear { to, .. } => (*to, How::Feed),
            Move::Thread { to, pitch } => (*to, How::Thread(*pitch)),
            Move::ToolChange { tool: n } => {
                tool = Some(*n);
                continue;
            }
            Move::Arc { .. } | Move::Extrude { .. } | Move::Home => return Err(Refusal::NotCheckable { what: "a move that cuts nothing" }),
            _ => continue,
        };
        let n = tool.unwrap_or(0);
        let k = Cutter::of(m.tool(n).ok_or(Refusal::UnknownTool { at: i, tool: n })?).ok_or(Refusal::NotCheckable { what: "a tool with no shape" })?;
        if let Some(a) = from {
            if matches!(how, How::Thread(_)) != matches!((k, how), (Cutter::Thread { .. }, How::Thread(_) | How::Feed)) {
                return Err(Refusal::NotCheckable { what: "a tool with no shape" });
            }
            out.push((i, k, k.mid(a), k.mid(to), how, n));
        }
        from = Some(to);
    }
    Ok(out)
}

/// The part's surface as points of the half section no more than `h` apart along every side of its triangles, each once.
fn surface(part: &[[Vec3; 3]], h: f64) -> Vec<Vec2> {
    let mut seen: BTreeSet<(i64, i64)> = BTreeSet::new();
    let mut out = Vec::new();
    for t in part {
        for i in 0..3 {
            let (a, b) = (t[i], t[(i + 1) % 3]);
            // Each side is met twice, once each way.
            if [a.z, a.x, a.y] > [b.z, b.x, b.y] {
                continue;
            }
            let n = ceil((b - a).length() / h).max(1.0) as usize;
            for k in 0..=n {
                let q = a + (b - a) * (k as f64 / n as f64);
                let q = Vec2::new(q.z, hypot(q.x, q.y));
                if seen.insert((libm::round(q.x * 1e5) as i64, libm::round(q.y * 1e5) as i64)) {
                    out.push(q);
                }
            }
        }
    }
    out
}

fn volume_of(part: &[[Vec3; 3]]) -> f64 {
    part.iter().map(|t| t[0].dot(t[1].cross(t[2])) / 6.0).sum()
}

/// The lattice's cell and size, and the work: every node and every surface point under every move, at most.
pub(crate) fn frame(p: &Program, m: &Machine, part: &[[Vec3; 3]], limits: &Limits, tol: Tol) -> Result<Forecast, Refusal> {
    let (big, base, front) = bar(m).ok_or(Refusal::NotCheckable { what: "no round bar" })?;
    let moves = runs(p, m)?;
    let nose = moves.iter().filter_map(|r| r.1.nose()).fold(f64::INFINITY, f64::min);
    let cell = match limits.cell {
        Some(c) if c > tol.lin && c.is_finite() => c,
        Some(_) => return Err(Refusal::BadParameter { what: "cell not above tol.lin" }),
        None => (nose / 4.0).clamp(big / 400.0, big / 40.0),
    };
    let nodes = ceil((front - base) / cell) * ceil(big / cell);
    if !(nodes >= 1.0 && nodes <= limits.max_cells as f64) {
        return Err(Refusal::CheckTooLarge { needs: nodes as u64, max: limits.max_cells });
    }
    let points: f64 = part.iter().flat_map(|t| (0..3).map(move |i| (t[(i + 1) % 3] - t[i]).length())).map(|l| 0.5 * l / cell + 1.0).sum();
    Ok(Forecast { cell, nodes: nodes as u64, work: ((nodes + points) * moves.len() as f64) as u64 })
}

/// What the simulation found: the volume taken off, what stays on beyond the part, and how deep a gouge must be to be seen.
pub(crate) struct Held {
    pub removed: f64,
    pub left: f64,
    pub sees: f64,
    /// Whether the part is cut off the bar; what is left is then the part's own.
    pub parted: bool,
    /// Whether it cuts a thread, which is held to its depth and not cut.
    pub thread: bool,
}

/// The bar cut, then the finished part held against the tool at every move.
pub(crate) fn hold(p: &Program, m: &Machine, part: &[[Vec3; 3]], limits: &Limits, cell: f64, tol: Tol, watch: &mut dyn FnMut(f64) -> bool) -> Result<Held, Refusal> {
    let (big, base, front) = bar(m).ok_or(Refusal::NotCheckable { what: "no round bar" })?;
    let moves = runs(p, m)?;
    let (nz, nr) = (ceil((front - base) / cell) as usize, ceil(big / cell) as usize);
    let mut g = Half { base, hz: (front - base) / nz as f64, hr: big / nr as f64, nz, nr, s: Vec::with_capacity(nz * nr) };
    for i in 0..nz {
        for j in 0..nr {
            let q = g.at(i, j);
            g.s.push((q.y - big).max(base - q.x).max(q.x - front) as f32);
        }
    }
    let whole = g.volume();
    for (n, (at, k, a, b, how, tool)) in moves.iter().enumerate() {
        if !watch(0.5 * n as f64 / moves.len() as f64) {
            return Err(Refusal::Stopped);
        }
        let sw = k.over(*a, *b);
        let max = m.tool(*tool).map_or(0.0, |t| t.apmx);
        // MAKE-THREAD-CUT (SR1968): the thread's groove is not cut; no metal may lie deeper under the tool than the thread is.
        if let How::Thread(pitch) = how {
            let full = crate::thread::DEPTH * pitch;
            let mut bite = 0.0f64;
            for i in 0..nz {
                for j in ((k.low(*a, *b) / g.hr - 1.0).max(0.0) as usize)..nr {
                    if sw.dist(g.at(i, j)) < 0.0 {
                        bite = bite.max(-(g.s[i * nr + j] as f64));
                    }
                }
            }
            if bite > full + cell {
                return Err(Refusal::CutTooDeep { at: *at, tool: *tool, deep: bite, max: full });
            }
            continue;
        }
        // The rows under the tool down to two passes: how deep they lie now is what the next pass is measured by.
        let low = ((k.low(*a, *b) - 2.0 * max) / g.hr - 1.0).max(0.0) as usize;
        let (mut deep, mut bite) = (0.0f64, 0.0f64);
        for i in 0..nz {
            for j in low..nr {
                let q = g.at(i, j);
                let s = &mut g.s[i * nr + j];
                let was = *s as f64;
                let now = -sw.dist(q);
                if now <= was {
                    continue;
                }
                *s = now as f32;
                if was < 0.0 {
                    deep = deep.max(now.min(0.0) - was);
                }
                if now >= 0.0 {
                    bite = bite.max(-was);
                }
            }
        }
        if *how == How::Fast && deep > 0.05 * cell + tol.lin {
            return Err(Refusal::RapidCuts { at: *at, tool: *tool });
        }
        // How far under the metal's skin the cut reaches: the depth of a pass along the bar or across its end, and all of the way in of a
        // tool fed straight into it.
        // A drill and a blade cut their whole width at once.
        if bite > max + cell && !matches!(k, Cutter::Drill { .. } | Cutter::Part { .. }) {
            return Err(Refusal::CutTooDeep { at: *at, tool: *tool, deep: bite, max });
        }
    }
    let left_on = g.volume();
    let parted = parted_at(&moves, m);
    let freed = parted.map_or(left_on, |z| {
        let behind = crate::inside::Hull::behind(z);
        for i in 0..nz {
            for j in 0..nr {
                let d = -behind.dist(g.at(i, j)) as f32;
                let s = &mut g.s[i * nr + j];
                *s = s.max(d);
            }
        }
        g.volume()
    });
    let pts = surface(part, cell);
    let sees = limits.part_err + 0.02 * cell + tol.lin;
    // How deep the passes of the thread at hand have gone, and where they end.
    let mut held: Option<(f64, f64)> = None;
    for (n, (at, k, a, b, how, tool)) in moves.iter().enumerate() {
        if !watch(0.5 + 0.5 * n as f64 / moves.len() as f64) {
            return Err(Refusal::Stopped);
        }
        let sw = k.over(*a, *b);
        let floor = k.low(*a, *b);
        let worst = pts.iter().filter(|q| q.y >= floor).map(|q| (-sw.dist(*q), *q)).max_by(|a, b| a.0.total_cmp(&b.0));
        if let How::Thread(pitch) = how {
            let deep = worst.map_or(0.0, |w| w.0.max(0.0));
            let level = fabs(a.y - b.y) <= tol.lin;
            let was = held.filter(|h| !level || fabs(h.1 - b.x) <= tol.lin).map_or(0.0, |h| h.0);
            let max = m.tool(*tool).map_or(0.0, |t| t.apmx);
            if deep <= crate::thread::DEPTH * pitch + sees {
                if deep - was > max + sees {
                    return Err(Refusal::CutTooDeep { at: *at, tool: *tool, deep: deep - was, max });
                }
                if level {
                    held = Some((deep.max(was), b.x));
                }
                continue;
            }
        }
        if let Some((deep, q)) = worst.filter(|w| w.0 > sees) {
            return Err(Refusal::Gouge { at: *at, deep, x: q.y, y: 0.0, z: q.x });
        }
    }
    Ok(Held { removed: whole - left_on, left: (freed - volume_of(part)).max(0.0), sees, parted: parted.is_some(), thread: moves.iter().any(|r| matches!(r.4, How::Thread(_))) })
}

/// What a lathe's check did not look at.
pub(crate) fn unchecked(h: &Held, cell: f64) -> Vec<String> {
    let sees = h.sees;
    let mm = |v: f64| crate::gcode::said(ceil(v * 1000.0) / 1000.0);
    let mut said = alloc::vec![
        alloc::format!("a gouge under {} mm is not seen, nor a fast move that grazes less than {} mm", mm(sees), mm(cell)),
        String::from("the tool's holder, the turret and the tailstock are not checked, nor how far the jaws stand out from the bar: only the tool's nose and its two edges"),
        String::from("whether the bar is held firmly enough, runs true or whips at this speed, and whether the feed and the speed suit the metal are not checked"),
        String::from("the spindle keeps one speed, so the cutting speed falls toward the centre; which way it must turn for this tool's hand is for the person at the machine to see"),
        String::from("the tool is taken to stand exactly at the centre's height and to be exactly the shape the document says, and zero to be set exactly"),
        String::from(if h.parted { "the part comes free of the bar, or hangs by a stub: what catches it is not checked" } else { "the part is not cut off the bar" }),
    ];
    if h.thread {
        said.insert(0, alloc::format!("the thread itself is not cut here, so its shape, its fit and which hand it gets are not checked: only that no pass goes deeper than {} of the pitch, a figure recalled from the ISO profile and not looked up, nor deeper than the tool takes", crate::thread::DEPTH));
        said.insert(1, String::from("whether the spindle is read by the controller is not known: without an encoder on it the passes do not meet and the part is spoilt"));
    }
    said
}
