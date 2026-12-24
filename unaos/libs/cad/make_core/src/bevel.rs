// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Vug (CODEX §2, "CAD viewing, editing, and CAM/Slicing"), seam shared-core — the tool with a cone at its end, and the chamfer it
//! runs along an edge (MAKE-SINK-BEVEL, LEDGER SR1965).
//!
//! THE TOOL ([`ToolKind::Chamfer`]): `dc` wide at the most, `sig` the whole angle of its cone, a flat [`Tool::tip`] wide at its point (0: a
//! point). A countersink is the same tool. The cone lies along a chamfer when the chamfer leans from upright by half the tool's angle.
//!
//! THE WAY ([`bevel`]). The tool's axis runs beside the chamfer's lower edge, as far off it as the cone is wide there, its tip a little
//! under it, so that no part of the cone below touches the wall. It comes down past the edge's end, where there is nothing under it, runs
//! the edge and goes past the other end; round a circle it comes down on the ring. A chamfer deeper than the tool's `apmx` is cut in steps,
//! each with the tool higher, which keeps the cone out of the chamfer.

use crate::geom::{Tol, Vec2, Vec3};
use crate::machine::{Machine, Tool, ToolKind};
use crate::op::{Feeds, passes, prelude};
use crate::program::{Move, Program, Spin};
use crate::validate::Refusal;

impl Tool {
    /// How wide a chamfering tool's flat point is; None for any other tool, or for one whose cone is none.
    pub fn tip(&self) -> Option<f64> {
        let t = self.ramp_deg.unwrap_or(0.0);
        (self.kind == ToolKind::Chamfer && t >= 0.0 && t < self.dc && self.sig > 0.0 && self.sig < core::f64::consts::PI).then_some(t)
    }

    /// How high its cone is.
    pub fn cone(&self) -> f64 {
        0.5 * (self.dc - self.tip().unwrap_or(self.dc)) / libm::tan(0.5 * self.sig)
    }
}

/// The lower edge of one chamfer, seen from above.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Edge {
    /// From `a` to `b`, the part's metal on the left.
    Line { a: Vec2, b: Vec2 },
    /// A whole circle, round a boss, or with `inside` the rim of a hole.
    Circle { c: Vec2, r: f64, inside: bool },
}

/// The chamfer of `edges`, whose lower edge is at `low` and whose upper at `high`.
pub fn bevel(edges: &[Edge], low: f64, high: f64, tool: u32, f: &Feeds, m: &Machine, tol: Tol) -> Result<Program, Refusal> {
    let t = *m.tool(tool).ok_or(Refusal::UnknownTool { at: 0, tool })?;
    let bad = |what| Refusal::BadParameter { what };
    let tip = t.tip().ok_or(bad("not a chamfering tool"))?;
    let deep = high - low;
    if !(deep > tol.lin) {
        return Err(Refusal::DepthAboveTop);
    }
    let lean = libm::tan(0.5 * t.sig);
    // As far under the edge as a quarter of the cone that is to spare, and no further than the chamfer is deep.
    let spare = t.cone() - deep;
    if spare < 0.05 * deep {
        return Err(bad("the chamfer is wider than the tool"));
    }
    let under = (0.25 * spare).min(deep);
    let off = 0.5 * tip + under * lean;
    let past = off + deep * lean + 0.25 * t.dc;
    let (mut p, _) = prelude(m, tool, f.rpm)?;
    let n = passes(&t, deep, tol);
    for e in edges {
        for k in 1..=n {
            let z = low - under + deep * (1.0 - k as f64 / n as f64);
            let at = |q: Vec2, z: f64| Vec3::new(q.x, q.y, z);
            match *e {
                Edge::Line { a, b } => {
                    let d = b - a;
                    let d = d * (1.0 / libm::hypot(d.x, d.y));
                    let out = Vec2::new(d.y, -d.x) * off;
                    let (s, q) = (a + out - d * past, b + out + d * past);
                    p.moves.push(Move::Rapid { to: at(s, m.safe_z) });
                    p.moves.push(Move::Linear { to: at(s, z), feed: f.plunge });
                    p.moves.push(Move::Linear { to: at(q, z), feed: f.feed });
                    p.moves.push(Move::Rapid { to: at(q, m.safe_z) });
                }
                Edge::Circle { c, r, inside } => {
                    let ring = if inside { r - off } else { r + off };
                    if ring < -tol.lin {
                        return Err(bad("the chamfering tool is wider than the hole"));
                    }
                    let s = c + Vec2::new(ring.max(0.0), 0.0);
                    p.moves.push(Move::Rapid { to: at(s, m.safe_z) });
                    p.moves.push(Move::Linear { to: at(s, z), feed: f.plunge });
                    if ring > 1e-3 {
                        // Climbing: clockwise round what stands, the other way inside a hole.
                        p.moves.push(Move::Arc { to: at(s, z), centre: c, cw: !inside, feed: f.feed });
                    }
                    p.moves.push(Move::Rapid { to: at(s, m.safe_z) });
                }
            }
        }
    }
    p.moves.push(Move::Spindle(Spin::Off));
    Ok(p)
}
