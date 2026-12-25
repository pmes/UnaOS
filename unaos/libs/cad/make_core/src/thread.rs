// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Vug (CODEX §2, "CAD viewing, editing, and CAM/Slicing"), seam shared-core — an outside thread cut on a lathe with a pointed tool
//! (MAKE-THREAD-CUT, LEDGER SR1968).
//!
//! Every pass is a move of the program ([`crate::Move::Thread`], LinuxCNC's G33), not a cycle the controller works out, so each one is held against the
//! machine and the tool here. A pass is the thread's own if the bar stands at the same place in its turn when the tool comes to the same place
//! along it, so all of them start from one Z, at one speed, with one pitch ([`index`]); that takes a spindle whose turning the controller reads.
//!
//! ONE PASS: down to its depth in the air, the stated run-in ahead of the thread, where the axis comes up to speed; along the thread at the pitch; then,
//! still at the pitch, up out of the metal over the stated run-out; only then fast out and back. The depths grow with the square root of the
//! pass, so each takes about the same metal; the first is the deepest and is no deeper than the tool takes (its apmx=).
//!
//! THE DEPTH is [`DEPTH`] of the pitch: 17/24 of the ISO triangle's height, sqrt(3) / 2 of the pitch. RECALLED, not looked up in the standard.
//!
//! WHAT IS HELD ([`crate::lathe`]'s check): the tool goes no deeper than that into the finished part, which carries no thread of its own (it is
//! the plain shaft), so a shoulder, a collar or bar that was not turned down is met as metal; every pass is no deeper than the last by more than
//! the tool takes; the fast way out starts clear of the metal. The thread itself is not cut there: no shape of it is claimed.

use alloc::{format, vec::Vec};
use libm::{ceil, fabs, floor, sqrt, tan};

use crate::geom::{Tol, Vec3};
use crate::lathe::{bar, clear};
use crate::machine::{AxisId, Machine, MachineKind, Tool, ToolKind};
use crate::program::{Move, Program, Spin};
use crate::validate::Refusal;

/// How deep an outside thread is cut, of its pitch. Recalled from the ISO 68-1 profile.
pub const DEPTH: f64 = 0.6134;

impl Tool {
    /// Half a threading tool's angle in radians and half its width; None for any other kind or for one that is no tool.
    pub fn threading(&self) -> Option<(f64, f64)> {
        let half = 0.5 * self.sig.to_radians();
        (self.kind == ToolKind::Threading && half > 0.0 && half < core::f64::consts::FRAC_PI_2 && self.dc > 0.0).then_some((half, 0.5 * self.dc))
    }
}

/// One outside thread, in the lathe's frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cut {
    /// Where it starts, the end the tool comes from, and where it is full to: z, falling.
    pub start: f64,
    pub end: f64,
    pub d: f64,
    pub pitch: f64,
    /// How far past `end` the part or the bar is no thicker than the thread.
    pub room: f64,
    /// The run-in ahead of `start`, the run-out past `end`.
    pub lead: f64,
    pub out: f64,
    pub tool: u32,
    pub rpm: f64,
}

/// How deep pass `n` of `of` goes, of a full depth `t`.
fn deep(n: usize, of: usize, t: f64) -> f64 {
    t * sqrt(n as f64 / of as f64)
}

/// The program that cuts `t`.
pub fn cut(t: &Cut, m: &Machine, tol: Tol) -> Result<Program, Refusal> {
    let bad = |what| Refusal::BadParameter { what };
    if m.kind != MachineKind::Lathe2 {
        return Err(Refusal::NotThisMachine { at: 0, lathe: false });
    }
    let (big, _, front) = bar(m).ok_or(bad("no round bar"))?;
    let tl = m.tool(t.tool).ok_or(Refusal::UnknownTool { at: 0, tool: t.tool })?;
    let (half, wide) = tl.threading().ok_or(bad("not a threading tool"))?;
    if !(t.pitch > tol.lin && t.end < t.start - tol.lin && t.d > 2.0 * DEPTH * t.pitch) {
        return Err(bad("a thread's size"));
    }
    if !(t.rpm > 0.0) {
        return Err(bad("feed or speed not positive"));
    }
    if !(tl.apmx > tol.lin) {
        return Err(bad("a threading tool's pass"));
    }
    let depth = DEPTH * t.pitch;
    if wide / tan(half) < depth {
        return Err(Refusal::ThreadToolNarrow { tool: t.tool, wide: 2.0 * wide, needs: 2.0 * depth * tan(half) });
    }
    let z = m.axis(AxisId::Z).ok_or(bad("no Z axis"))?;
    if t.pitch * t.rpm > z.max_feed + tol.lin {
        return Err(Refusal::ThreadTooFast { rpm: t.rpm, most: floor(z.max_feed / t.pitch) });
    }
    // The axis comes up to the pitch's speed over v^2 / 2a; twice that, a pitch at the least, and the tool's half width clear of the bar's end.
    let v = t.pitch * t.rpm / 60.0;
    let c = clear(m);
    let least = (v * v / z.max_accel).max(t.pitch);
    let needs = least.max(front - t.start + wide + 0.1 * c);
    if !(t.lead >= needs - tol.lin) {
        return Err(Refusal::ThreadRunIn { has: t.lead, needs });
    }
    if !(t.out >= t.pitch - tol.lin) {
        return Err(Refusal::ThreadRunOut { has: t.out, needs: t.pitch, room: false });
    }
    if t.room < t.out + wide - tol.lin {
        return Err(Refusal::ThreadRunOut { has: t.room, needs: t.out + wide, room: true });
    }
    let n = ceil((depth / tl.apmx) * (depth / tl.apmx) - 1e-9).max(1.0);
    if !(n <= 200.0) {
        return Err(bad("a threading tool's pass"));
    }
    let n = n as usize;

    let say = |v: f64| crate::gcode::said(v);
    let mm = if m.units == crate::Units::Inch { "inch" } else { "mm" };
    let mut p = Program::new(m.units);
    p.moves.push(Move::Lathe);
    p.moves.push(Move::Comment(format!("X is the radius in {mm}, Z runs along the bar from the finished end face, away from the chuck")));
    p.moves.push(Move::Comment(format!("tool {}: a threading point of {} degrees, zeroed where the point touches a diameter and at the middle of it along Z", t.tool, say(tl.sig))));
    p.moves.push(Move::Comment(format!("a thread of {} {mm} pitch on {} {mm}, {} deep in {n} passes", say(t.pitch), say(t.d), say(depth))));
    p.moves.push(Move::Comment(format!("the spindle must turn at {} a minute through every pass: do not change its speed or hold the feed in one", say(t.rpm))));
    if m.loaded != Some(t.tool) {
        p.moves.push(Move::ToolChange { tool: t.tool });
    }
    p.moves.push(Move::Spindle(Spin::Cw(t.rpm)));
    let at = |z: f64, x: f64| Vec3::new(x, 0.0, z);
    let (r, out, from, off) = (0.5 * t.d, big + c, t.start + t.lead, t.end - t.out);
    p.moves.push(Move::Rapid { to: at(from, out) });
    for k in 1..=n {
        let x = r - deep(k, n, depth);
        p.moves.push(Move::Rapid { to: at(from, x) });
        p.moves.push(Move::Thread { to: at(t.end, x), pitch: t.pitch });
        p.moves.push(Move::Thread { to: at(off, r + 0.2 * c), pitch: t.pitch });
        p.moves.push(Move::Rapid { to: at(off, out) });
        p.moves.push(Move::Rapid { to: at(from, out) });
    }
    p.moves.push(Move::Spindle(Spin::Off));
    Ok(p)
}

/// What the first lines of a program that cuts a thread say: a person reads them before the bar is in the chuck.
pub const SYNCHRONISED: &str = "THREAD: the spindle must be synchronised with the Z axis, by an encoder on it; a machine without one cannot cut this thread";

/// That the passes of one thread are one thread's: from the spindle's start to its stop every pass begins at one Z, with one pitch, at one speed.
pub(crate) fn index(p: &Program, tol: Tol, out: &mut Vec<Refusal>) {
    let mut first: Option<(f64, f64, f64)> = None;
    let (mut from, mut turns, mut on) = (None::<Vec3>, 0.0, false);
    for (at, mv) in p.moves.iter().enumerate() {
        let was = core::mem::replace(&mut on, matches!(mv, Move::Thread { .. }));
        match mv {
            Move::Spindle(Spin::Off) => first = None,
            Move::Spindle(Spin::Cw(r) | Spin::Ccw(r)) => turns = *r,
            Move::Rapid { to } | Move::Linear { to, .. } => from = Some(*to),
            Move::Thread { to, pitch } => {
                let here = (if was { first.map_or(to.z, |f| f.0) } else { from.map_or(to.z, |a| a.z) }, *pitch, turns);
                let one = *first.get_or_insert(here);
                if fabs(one.0 - here.0) > tol.lin || fabs(one.1 - here.1) > tol.lin || fabs(one.2 - here.2) > tol.lin {
                    out.push(Refusal::ThreadOffIndex { at });
                }
                from = Some(*to);
            }
            _ => {}
        }
    }
}
