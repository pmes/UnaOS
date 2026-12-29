// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Vug (CODEX §2, "CAD viewing, editing, and CAM/Slicing"), seam shared-core — what stands above a mill's tool: its holder and the
//! spindle's nose, as plain round shapes a person states (MAKE-HOLDER, LEDGER SR1963).
//!
//! A [`Section`] is a cone or a cylinder about the tool's axis. A tool's holder is a stack of them that begins where the tool ends, its
//! LF above the tip; the nose is a stack that begins where the holder ends. A tool with no holder stated has no place for the nose, so
//! neither is checked for it, and [`unchecked`] says so.
//!
//! - Against the clamps, by arithmetic ([`setup_check`]), at every edit: each section's widest radius against the clamp's box grown by it.
//!   At a box's upright corner this refuses a little early, as the tool's own test does.
//! - Against the metal, in the cutting itself ([`crate::sim`]): before a move takes its metal, every section swept along it is held
//!   against the metal that is there. Both are distances that change by no more than the way gone, so where the two touch, a node of the
//!   lattice within half a cell's diagonal is within that of both: a touch is never missed. The price is that two bodies up to a cell's
//!   diagonal apart may be refused as too near to tell ([`near`]), at an outside corner of the metal somewhat more.

use alloc::{format, string::String, vec::Vec};

use crate::geom::{Aabb3, Tol, Vec3, Xy, seg_aabb3};
use crate::machine::{Machine, MachineKind, Tool};
use crate::program::{Move, Program};
use crate::validate::Refusal;
use crate::verify::Setup;

/// A cone or a cylinder about the tool's axis: its width at the bottom and at the top, and its height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Section {
    pub d0: f64,
    pub d1: f64,
    pub h: f64,
}

/// A tool's holder, from the tool's end up.
#[derive(Clone, Debug, PartialEq)]
pub struct Holder {
    pub tool: u32,
    pub stack: Vec<Section>,
    /// MAKE-REACH (SR1969): where the tool stops cutting. Stated, the tool cuts with its flutes alone, its shank is held against the metal
    /// as the holder is, and the cut may go deeper than the tool is long: what stands above it answers for that. None: the tool cuts over
    /// its whole length, and goes no deeper.
    pub shank: Option<Shank>,
}

/// The tool above its flutes: they reach `flutes` up from the tip, and from there to the tool's end it is `d` wide and does not cut.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shank {
    pub flutes: f64,
    pub d: f64,
}

/// What of all that stands above the cutting edges.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Above {
    Shank,
    Holder,
    Nose,
}

/// A section where it stands: its bottom `z` above the tool's tip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Placed {
    pub z: f64,
    pub s: Section,
    pub what: Above,
}

/// What a move of tool `tool` brings too near metal at `at`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Touch {
    pub mv: usize,
    pub tool: u32,
    pub what: Above,
    pub at: Vec3,
}

/// How near a node must lie to both bodies for them to be taken to touch: half the diagonal of a cell of side `h`.
pub(crate) fn near(h: f64) -> f64 {
    0.5 * libm::sqrt(3.0) * h
}

/// What stands over `tool` on `m`: nothing where no holder is stated for it.
pub(crate) fn over(setup: &Setup, m: &Machine, tool: u32) -> Vec<Placed> {
    let (Some(k), Some(t)) = (setup.holders.iter().find(|k| k.tool == tool), m.tool(tool)) else { return Vec::new() };
    let mut z = t.lf;
    let mut out: Vec<Placed> = k.shank.iter().map(|s| Placed { z: s.flutes, s: Section { d0: s.d, d1: s.d, h: t.lf - s.flutes }, what: Above::Shank }).collect();
    for (stack, what) in [(&k.stack, Above::Holder), (&setup.nose, Above::Nose)] {
        for s in stack {
            out.push(Placed { z, s: *s, what });
            z += s.h;
        }
    }
    out
}

/// The tool as it cuts: no further up than its flutes, where a shank is stated.
pub(crate) fn cutting(setup: &Setup, t: &Tool) -> Tool {
    let flutes = setup.holders.iter().find(|k| k.tool == t.number).and_then(|k| k.shank).map(|s| s.flutes);
    Tool { lf: flutes.unwrap_or(t.lf), ..*t }
}

/// Whether what stands above `tool` is held against the metal all the way up from its flutes, so that nothing more is asked of its length.
pub(crate) fn reaches(setup: &Setup, tool: u32) -> bool {
    setup.holders.iter().any(|k| k.tool == tool && k.shank.is_some())
}

/// The shapes themselves, then every move's sections against the clamps.
pub(crate) fn setup_check(p: &Program, m: &Machine, setup: &Setup, tol: Tol, out: &mut Vec<Refusal>) {
    if setup.holders.is_empty() && setup.nose.is_empty() {
        return;
    }
    if m.kind != MachineKind::Mill3 {
        out.push(Refusal::BadParameter { what: "a holder on this machine" });
        return;
    }
    let ok = |v: f64| v.is_finite() && v > tol.lin;
    let fine = |s: &Vec<Section>| s.iter().all(|s| ok(s.d0) && ok(s.d1) && ok(s.h));
    if !fine(&setup.nose) || setup.holders.iter().any(|k| k.stack.is_empty() || !fine(&k.stack)) {
        out.push(Refusal::BadParameter { what: "a section of a holder or a nose" });
        return;
    }
    for (i, k) in setup.holders.iter().enumerate() {
        let Some(t) = m.tool(k.tool) else {
            out.push(Refusal::UnknownTool { at: 0, tool: k.tool });
            return;
        };
        if k.shank.is_some_and(|s| !(ok(s.flutes) && s.flutes < t.lf - tol.lin && ok(s.d))) {
            out.push(Refusal::BadParameter { what: "a shank" });
            return;
        }
        if setup.holders[..i].iter().any(|o| o.tool == k.tool) {
            out.push(Refusal::BadParameter { what: "two holders for one tool" });
            return;
        }
    }
    let mut tool = m.loaded.unwrap_or(0);
    let mut stack = over(setup, m, tool);
    let mut from: Option<Vec3> = None;
    for (at, mv) in p.moves.iter().enumerate() {
        let to = match mv {
            Move::Rapid { to } | Move::Linear { to, .. } | Move::Arc { to, .. } => *to,
            Move::ToolChange { tool: n } => {
                tool = *n;
                stack = over(setup, m, tool);
                continue;
            }
            Move::Home => {
                from = None;
                continue;
            }
            _ => continue,
        };
        let a = from.unwrap_or(to);
        let box_of = |c: &crate::Vec2, cw: bool| {
            let (lo, hi) = crate::plan::arc_bbox(a.xy(), to.xy(), *c, cw, tol);
            Aabb3 { min: Vec3::new(lo.x, lo.y, a.z.min(to.z)), max: Vec3::new(hi.x, hi.y, a.z.max(to.z)) }
        };
        'one: for q in &stack {
            let r = 0.5 * q.s.d0.max(q.s.d1);
            for fx in &m.fixtures {
                for b in &fx.keepout {
                    let grown = Aabb3 {
                        min: Vec3::new(b.min.x - r, b.min.y - r, b.min.z - (q.z + q.s.h)),
                        max: Vec3::new(b.max.x + r, b.max.y + r, b.max.z - q.z),
                    };
                    let hit = match mv {
                        Move::Arc { centre, cw, .. } => box_of(centre, *cw).intersect(grown).is_some(),
                        _ => seg_aabb3(a, to, &grown),
                    };
                    if hit {
                        out.push(Refusal::HolderHitsFixture { at, tool, what: q.what, fixture: fx.name.clone() });
                        break 'one;
                    }
                }
            }
        }
        from = Some(to);
    }
}

/// What of the holders and the nose was not held against anything, for the tools the program moves; one sentence.
pub(crate) fn unchecked(p: &Program, m: &Machine, setup: &Setup) -> String {
    if setup.holders.is_empty() && setup.nose.is_empty() {
        return String::from("the tool's holder and the spindle's nose are not checked: only the tool itself, as long as its lf=");
    }
    let mut tool = m.loaded;
    let mut bare: Vec<u32> = Vec::new();
    for mv in &p.moves {
        match mv {
            Move::ToolChange { tool: n } => tool = Some(*n),
            Move::Rapid { .. } | Move::Linear { .. } | Move::Arc { .. } => bare.extend(tool.filter(|n| !bare.contains(n) && !setup.holders.iter().any(|k| k.tool == *n))),
            _ => {}
        }
    }
    let taken = "the holders are taken to be the shapes the document says, each standing where its tool's lf= ends";
    if !bare.is_empty() {
        let each: Vec<String> = bare.iter().map(|n| format!("{n}")).collect();
        let (s, its) = if bare.len() == 1 { ("", "its holder and the spindle's nose over it are") } else { ("s", "their holders and the spindle's nose over them are") };
        return format!("no holder is stated for tool{s} {}, so {its} not checked; {taken}", each.join(" and "));
    }
    if setup.nose.is_empty() {
        return format!("the spindle's nose is not stated, so it is not checked; {taken}");
    }
    format!("{taken}, and the spindle's nose the shape it says on top of them; nothing above the nose is checked")
}
