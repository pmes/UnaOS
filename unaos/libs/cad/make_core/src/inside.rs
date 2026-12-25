// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Vug (CODEX §2, "CAD viewing, editing, and CAM/Slicing"), seam shared-core — the inside of a round part on a lathe: a hole
//! drilled on the centre line, and that hole bored to its outline (MAKE-TURN-INSIDE, LEDGER SR1966).
//!
//! The frame is [`crate::lathe`]'s. A boring bar ([`Tool::boring`]) has a turning tool's nose and leading edge; its program point is where the
//! nose touches the bore and a face. Behind the nose stands the bar: it is taken to fill the hole from the nose to the centre line and past
//! it, for as wide as the least hole it goes into (`dmin`), all the way out of the mouth. No real bar is wider, so what this passes clears.
//!
//! [`bore`] is [`crate::lathe::turn`]'s road on the outline seen from the metal's side: a radius `r` stands as `big - r`, and widening a hole
//! is then taking a shaft down. A hole wider inside than at its mouth has no such road and is refused, as the bar could not follow it.
//!
//! [`part_off`] (MAKE-PART-OFF, LEDGER SR1967) feeds a blade ([`ToolKind::Parting`]) in behind the part, its corner on the part's side running
//! down the part's own back face: to a stub the caller states, or past the centre line by a stated amount, never by more than half the
//! blade's width. Its program point is the corner on the chuck's side, the one that touches a faced end. Nothing holds the part after it, so nothing may
//! follow; and what stood behind it stays in the chuck, so a side cut later does not find it.

use libm::{fabs, sin, tan};

use crate::geom::{Length, Tol, Vec2, Vec3};
use crate::lathe::{bar, below, chain, clear, clip, to_segment};
use crate::machine::{Machine, MachineKind, Tool, ToolKind};
use crate::program::{Move, Program, Spin};
use crate::validate::Refusal;
use alloc::{format, string::String, vec::Vec};

/// A boring bar's shape: its nose's radius, its leading edge's angle in radians, square to the way in or leaning back from it (one that leans
/// ahead of the nose is not taken: how far ahead it reaches is not among its figures), and the width of the least hole it goes into.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Boring {
    pub nose: f64,
    pub lead: f64,
    pub dmin: f64,
}

impl Tool {
    /// A boring bar's shape (its fields read as [`ToolKind::Boring`] says), None for any other kind or for one that is no tool.
    pub fn boring(&self) -> Option<Boring> {
        if self.kind != ToolKind::Boring {
            return None;
        }
        let t = Boring { nose: 0.5 * self.dc, lead: self.sig.to_radians(), dmin: self.ramp_deg? };
        (t.nose > 0.0 && t.lead > core::f64::consts::FRAC_PI_2 - 1e-9 && t.lead < core::f64::consts::PI && t.dmin > self.dc).then_some(t)
    }
}

/// One boring step. `outline`: the hole's half outline as (z, radius), z falling from 0, the finished end; a hole with a floor ends on the
/// centre line.
#[derive(Clone, Debug, PartialEq)]
pub struct Bore {
    pub outline: Vec<Vec2>,
    /// How wide the hole is that stands there already.
    pub hole: f64,
    /// How far in, from the finished end.
    pub to: f64,
    /// As [`crate::lathe::Turn`]'s.
    pub step: f64,
    pub leave: f64,
    pub feed: f64,
    pub finish: f64,
    pub rpm: f64,
    pub tool: u32,
}

fn mm(m: &Machine) -> &'static str {
    if m.units == crate::Units::Inch { "inch" } else { "mm" }
}

fn head(m: &Machine, tool: u32, said: String, rpm: f64) -> Program {
    let mut p = Program::new(m.units);
    p.moves.push(Move::Lathe);
    p.moves.push(Move::Comment(format!("X is the radius in {}, Z runs along the bar from the finished end face, away from the chuck", mm(m))));
    p.moves.push(Move::Comment(said));
    if m.loaded != Some(tool) {
        p.moves.push(Move::ToolChange { tool });
    }
    p.moves.push(Move::Spindle(Spin::Cw(rpm)));
    p
}

/// A drill on the centre line, its point `to` past the finished end: a peck at a time, out fast and back in at the feed. `feed` a turn.
pub fn drill(to: f64, peck: f64, tool: u32, feed: f64, rpm: f64, m: &Machine, tol: Tol) -> Result<Program, Refusal> {
    let bad = |what| Refusal::BadParameter { what };
    if m.kind != MachineKind::Lathe2 {
        return Err(Refusal::NotThisMachine { at: 0, lathe: false });
    }
    let (big, _, front) = bar(m).ok_or(bad("no round bar"))?;
    let t = m.tool(tool).ok_or(Refusal::UnknownTool { at: 0, tool })?;
    if t.kind != ToolKind::Drill {
        return Err(bad("not a drill"));
    }
    if !(to > tol.lin) {
        return Err(Refusal::DepthAboveTop);
    }
    if !(feed > 0.0 && rpm > 0.0) {
        return Err(bad("feed or speed not positive"));
    }
    let c = clear(m);
    let mut p = head(m, tool, format!("tool {tool}: a drill {} {} wide on the centre line, zeroed at its point", crate::gcode::said(t.dc), mm(m)), rpm);
    let at = |z: f64, x: f64| Vec3::new(x, 0.0, z);
    let (ahead, out) = (front.max(0.0) + c, big + t.radius() + c);
    p.moves.push(Move::Rapid { to: at(ahead, out) });
    p.moves.push(Move::Rapid { to: at(ahead, 0.0) });
    let peck = if peck > tol.lin { peck } else { to + front.max(0.0) };
    let (mut z, mut last) = (front.max(0.0), None);
    loop {
        let next = if z - peck <= -to + tol.lin { -to } else { z - peck };
        if let Some(l) = last {
            p.moves.push(Move::Linear { to: at(l, 0.0), feed: feed * rpm });
        }
        p.moves.push(Move::Linear { to: at(next, 0.0), feed: feed * rpm });
        p.moves.push(Move::Rapid { to: at(ahead, 0.0) });
        if next <= -to {
            break;
        }
        (last, z) = (Some(next), next);
    }
    p.moves.push(Move::Rapid { to: at(ahead, out) });
    p.moves.push(Move::Spindle(Spin::Off));
    Ok(p)
}

/// How a part is cut off its bar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ends {
    /// A stub this wide is left for a person to break or saw.
    Stub(f64),
    /// The blade goes this far past the centre line.
    Past(f64),
}

/// How far past the centre line a blade `width` wide may go: half of itself. What is left of the metal there is behind its edge.
pub fn most_past(width: f64) -> f64 {
    0.5 * width
}

/// The part, `long` from its finished end, cut off the bar behind it. `feed` a turn.
pub fn part_off(long: f64, ends: Ends, tool: u32, feed: f64, rpm: f64, m: &Machine, tol: Tol) -> Result<Program, Refusal> {
    let bad = |what| Refusal::BadParameter { what };
    if m.kind != MachineKind::Lathe2 {
        return Err(Refusal::NotThisMachine { at: 0, lathe: false });
    }
    let (big, _, front) = bar(m).ok_or(bad("no round bar"))?;
    let t = m.tool(tool).ok_or(Refusal::UnknownTool { at: 0, tool })?;
    if t.kind != ToolKind::Parting || !(t.dc > tol.lin) {
        return Err(bad("not a parting tool"));
    }
    if !(feed > 0.0 && rpm > 0.0) {
        return Err(bad("feed or speed not positive"));
    }
    let x = match ends {
        Ends::Stub(d) if d > tol.lin && d < 2.0 * big => 0.5 * d,
        Ends::Stub(_) => return Err(bad("the stub")),
        Ends::Past(p) if p >= 0.0 && p <= most_past(t.dc) + tol.lin => -p,
        Ends::Past(_) => return Err(bad("past the centre")),
    };
    let c = clear(m);
    let said = |v: f64| crate::gcode::said(v);
    let mut p = head(m, tool, format!("tool {tool}: a parting blade {} {} wide, zeroed at its corner on the chuck's side", said(t.dc), mm(m)), rpm);
    p.moves.push(Move::Comment(match ends {
        Ends::Stub(d) => format!("a stub {} {} thick is left to hold the part", said(d), mm(m)),
        Ends::Past(_) => String::from("the part comes free at the end of this cut"),
    }));
    let (z, out) = (-long - t.dc, big + c);
    let at = |z: f64, x: f64| Vec3::new(x, 0.0, z);
    p.moves.push(Move::Rapid { to: at(front.max(0.0) + c, out) });
    p.moves.push(Move::Rapid { to: at(z, out) });
    p.moves.push(Move::Linear { to: at(z, x), feed: feed * rpm });
    p.moves.push(Move::Rapid { to: at(z, out) });
    p.moves.push(Move::Spindle(Spin::Off));
    Ok(p)
}

/// The program that bores `t` on `m`, and what the nose leaves in the outline's sharpest inside corner, at most.
pub fn bore(t: &Bore, m: &Machine, tol: Tol) -> Result<(Program, f64), Refusal> {
    let bad = |what| Refusal::BadParameter { what };
    if m.kind != MachineKind::Lathe2 {
        return Err(Refusal::NotThisMachine { at: 0, lathe: false });
    }
    let (big, _, front) = bar(m).ok_or(bad("no round bar"))?;
    let tl = m.tool(t.tool).ok_or(Refusal::UnknownTool { at: 0, tool: t.tool })?;
    let k = tl.boring().ok_or(bad("not a boring tool"))?;
    let end = t.outline.last().map_or(0.0, |q| -q.x);
    if t.outline.len() < 2 || t.outline.windows(2).any(|w| w[1].x > w[0].x + tol.lin) || fabs(t.outline[0].x) > tol.lin || t.outline.iter().any(|q| q.y < -tol.lin) {
        return Err(bad("the outline"));
    }
    if t.hole < k.dmin - tol.lin {
        return Err(Refusal::HoleTooNarrow { tool: t.tool, hole: t.hole, dmin: k.dmin });
    }
    if !(t.step > tol.lin) || t.step > tl.apmx + tol.lin {
        return Err(bad("step"));
    }
    if !(t.leave > tol.lin) || t.leave > t.step {
        return Err(bad("leave"));
    }
    if !(t.to > tol.lin && t.to <= end + tol.lin) {
        return Err(bad("the stretch to turn"));
    }
    if !(t.feed > 0.0 && t.finish > 0.0 && t.rpm > 0.0) {
        return Err(bad("feed or speed not positive"));
    }
    let within = clip(&t.outline, 0.0, -t.to, tol);
    for w in within.windows(2) {
        if w[1].y > w[0].y + tol.lin {
            return Err(Refusal::Undercut { z: w[0].x });
        }
    }
    // The outline from the metal's side: `y` is `big` less the radius, and the hole that is there is a bar of `big - hole / 2`.
    let side: Vec<Vec2> = t.outline.iter().map(|q| Vec2::new(q.x, big - q.y)).collect();
    let (r, c) = (k.nose, clear(m));
    let base = big - 0.5 * t.hole + r;
    let stop = -t.to;
    let path = |d: f64| -> Result<Vec<Vec2>, Refusal> {
        let all = clip(&chain(&side, d, tol)?, f64::INFINITY, stop, tol);
        // As far as the hole that is there: past that there is nothing to cut.
        let mut p: Vec<Vec2> = Vec::new();
        for q in all {
            if q.y >= base - tol.lin {
                if let Some(&a) = p.last() {
                    if q.y - a.y > tol.lin {
                        p.push(a + (q - a) * ((base - a.y) / (q.y - a.y)).clamp(0.0, 1.0));
                    }
                }
                break;
            }
            p.push(q);
        }
        if p.len() < 2 { Err(bad("nothing to bore")) } else { Ok(p) }
    };
    let (rough, fine) = (path(r + t.leave)?, path(r)?);
    let mut left = 0.0f64;
    for w in clip(&side, 0.0, stop, tol).windows(2) {
        for q in [w[0], (w[0] + w[1]) * 0.5] {
            if q.x < stop + r || q.y > base - 2.0 * r {
                continue;
            }
            let off = fine.windows(2).map(|s| to_segment(q, s[0], s[1])).fold(f64::INFINITY, f64::min) - r;
            left = left.max(off);
            if off > 0.5 * r {
                return Err(Refusal::GrooveTooNarrow { z: q.x, nose: r });
            }
        }
    }

    let say = |v: f64| crate::gcode::said(v);
    let mut p = head(m, t.tool, format!("tool {}: a boring bar, nose radius {} {}, leading edge {} degrees, for holes from {} {}, zeroed where the nose touches the bore and a face", t.tool, say(r), mm(m), say(tl.sig), say(k.dmin), mm(m)), t.rpm);
    let ahead = front.max(0.0) + r + c;
    let (feed, finish) = (t.feed * t.rpm, t.finish * t.rpm);
    let mut go = |z: f64, y: f64, f: Option<f64>| {
        let to = Vec3::new(big - y + r, 0.0, z - r);
        p.moves.push(match f {
            Some(feed) => Move::Linear { to, feed },
            None => Move::Rapid { to },
        });
    };
    // Away from the wall by a little, and never so far that the bar's back comes to the other side.
    let most = base + 0.25 * (t.hole - k.dmin);
    let off = 0.2 * c + t.step * (-tan(core::f64::consts::FRAC_PI_2 - k.lead)).max(0.0);
    let back = |y: f64| (y + 0.2 * c).min(most.max(y));
    let park = -(r + c) + r;
    go(ahead, park, None);
    let low = rough.iter().map(|q| q.y).fold(f64::INFINITY, f64::min);
    let (mut i, mut last) = (1, base);
    while last - low > t.step + tol.lin {
        let x = base - i as f64 * t.step;
        for (way, q) in below(&rough, x, last, tol) {
            if way.is_some() {
                return Err(Refusal::NoRings);
            }
            go(ahead, x, None);
            go(q.x, x, Some(feed));
            go((q.x + off).min(ahead), back(x), Some(feed));
            go(ahead, back(x), None);
        }
        last = x;
        i += 1;
    }
    for (way, f) in [(&rough, feed), (&fine, finish)] {
        go(ahead, way[0].y, None);
        for q in way {
            go(q.x, q.y, Some(f));
        }
        let q = way[way.len() - 1];
        go((q.x + off).min(ahead), back(q.y), Some(f));
        go(ahead, back(q.y), None);
    }
    go(ahead, park, None);
    p.moves.push(Move::Spindle(Spin::Off));
    Ok((p, left))
}

// ---- The tools' shapes, moved ----

/// A tool of flat sides, its corners rounded by `nose`, over one straight move: the hull of it at both ends.
pub(crate) struct Hull {
    nose: f64,
    /// Round it, the inside on the left.
    pts: Vec<Vec2>,
}

/// As good as for ever, for a part a lathe holds.
const FAR: f64 = 1e4;

impl Hull {
    fn of(nose: f64, mut q: Vec<Vec2>) -> Hull {
        q.sort_unstable_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
        let half = |it: &mut dyn Iterator<Item = &Vec2>| {
            let mut h: Vec<Vec2> = Vec::new();
            for &p in it {
                while let [.., a, b] = h[..] {
                    if (b - a).cross(p - b) > 0.0 {
                        break;
                    }
                    h.pop();
                }
                h.push(p);
            }
            h.pop();
            h
        };
        let mut pts = half(&mut q.iter());
        pts.extend(half(&mut q.iter().rev()));
        Hull { nose, pts }
    }

    /// A boring bar, its nose's middle from `a` to `b`.
    pub(crate) fn boring(k: &Boring, a: Vec2, b: Vec2) -> Hull {
        let v = Vec2::new(-libm::cos(k.lead), -sin(k.lead));
        Hull::of(k.nose, [a, b].into_iter().flat_map(|c| [c, c + Vec2::new(FAR, 0.0), c + Vec2::new(FAR, -FAR), c + v * FAR]).collect())
    }

    /// A drill `r` in radius whose point is a cone `cone` high, its point from `a` to `b`.
    pub(crate) fn drill(r: f64, cone: f64, a: Vec2, b: Vec2) -> Hull {
        Hull::of(0.0, [a, b].into_iter().flat_map(|c| [c, c + Vec2::new(cone, r), c + Vec2::new(cone, -r), c + Vec2::new(FAR, r), c + Vec2::new(FAR, -r)]).collect())
    }

    /// A parting blade `w` wide, its corner on the chuck's side from `a` to `b`.
    pub(crate) fn blade(w: f64, a: Vec2, b: Vec2) -> Hull {
        Hull::of(0.0, [a, b].into_iter().flat_map(|c| [c, c + Vec2::new(w, 0.0), c + Vec2::new(0.0, FAR), c + Vec2::new(w, FAR)]).collect())
    }

    /// A threading point, half its angle `half` and half as wide as `wide`, from `a` to `b`.
    pub(crate) fn point(half: f64, wide: f64, a: Vec2, b: Vec2) -> Hull {
        let h = wide / tan(half);
        Hull::of(0.0, [a, b].into_iter().flat_map(|c| [c, c + Vec2::new(wide, h), c + Vec2::new(-wide, h), c + Vec2::new(wide, FAR), c + Vec2::new(-wide, FAR)]).collect())
    }

    /// Everything on the chuck's side of `z`.
    pub(crate) fn behind(z: f64) -> Hull {
        Hull::of(0.0, alloc::vec![Vec2::new(z, -FAR), Vec2::new(z, FAR), Vec2::new(-FAR, FAR), Vec2::new(-FAR, -FAR)])
    }

    /// The signed distance of `p`: negative inside, by at least how deep.
    pub(crate) fn dist(&self, p: Vec2) -> f64 {
        let n = self.pts.len();
        let side = |i: usize| (self.pts[i], self.pts[(i + 1) % n]);
        let mut s = f64::NEG_INFINITY;
        for i in 0..n {
            let (a, b) = side(i);
            let e = b - a;
            s = s.max(-e.cross(p - a) / e.length());
        }
        if s > 0.0 {
            s = (0..n).map(|i| side(i)).map(|(a, b)| to_segment(p, a, b)).fold(f64::INFINITY, f64::min);
        }
        s - self.nose
    }
}
