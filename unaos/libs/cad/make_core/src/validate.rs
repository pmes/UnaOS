// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! A program checked against the machine: every refusal by name with the move index, and the planner's stats.

use alloc::{string::String, vec::Vec};
use libm::fabs;

use crate::gcode::Dialect;
use crate::geom::{Aabb3, Length, Tol, Vec3, Xy, seg_aabb3};
use crate::machine::{Machine, Units};
use crate::plan::{arc_bbox, arc_caps, caps, durations};
use crate::program::{Move, Program};

/// Every way make_core says no. `at` is the move index; `line` is a 1-based text line.
#[derive(Clone, Debug, PartialEq)]
pub enum Refusal {
    OutsideEnvelope { at: usize, x: f64, y: f64, z: f64 },
    FeedAboveMax { at: usize, feed: f64, max: f64 },
    /// A feed that is zero, negative or not finite.
    BadFeed { at: usize, feed: f64 },
    /// A rapid below the safe Z over the stock (a straight +Z retract is allowed).
    RapidIntoStock { at: usize },
    FixtureCollision { at: usize, fixture: String },
    UnknownTool { at: usize, tool: u32 },
    UnitsMismatch { program: Units, machine: Units },
    MachineInvalid { what: &'static str },
    /// An Op whose generator is owed, with the owed id.
    OpOwed { op: &'static str, owed: &'static str },
    ContourDegenerate { what: &'static str },
    ContourSelfIntersects,
    ToolTooLarge { tool: u32 },
    /// The cut's bottom is not below its top (depth not positive).
    DepthAboveTop,
    /// A move the dialect cannot say.
    Unsayable { dialect: Dialect, at: usize, what: &'static str },
    /// A word the reader does not take, by name.
    Unsupported { line: usize, word: String },
    Parse { line: usize, what: &'static str },
    // VUGMAKEPOCKET (SR479): the pocket and face generators' refusals.
    /// An island not strictly inside the outline, crossing it, or inside another island (`island` is its index).
    IslandOutsideOutline { island: usize },
    /// A pocket loop crosses itself, or one island crosses another.
    OutlineSelfIntersects,
    /// The offset's pieces did not chain into closed rings (refused, never an open toolpath).
    NoRings,
    /// No way into the cut: no room for the helix and the tool is not centre-cutting (the ramp entry is owed).
    NoEntry { tool: u32 },
    /// An Op parameter out of its range, by name.
    BadParameter { what: &'static str },
    // VUGMAKESLICE (SR483): a section whose segments do not close (the gap to the nearest free start; nothing is
    // bridged), and slice parameters or a machine the slicer cannot take.
    OpenLoop { layer: usize, gap: f64 },
    SliceInvalid { what: &'static str },
    /// The walls of the layer whose top is at `z` cannot be laid out (LEDGER SR1960).
    LayerNotFilled { z: f64 },
    // VUGMAKEREST (SR517): a stepover past the first tool's diameter leaves a core between every pair of rings; a rest
    // region the smaller tool has no way into (no ring reaches it, or every start of a closed path is in material and
    // the tool is not centre-cutting), by its index in `rest::regions`.
    StepoverLeavesCore { tool: u32 },
    RestNoEntry { region: usize, tool: u32 },
    // MAKE-VERIFY (SR1955): a program held against its setup and its finished part ([`crate::verify`]).
    /// The tip goes `past` below the stock's floor, where `under` is free beneath it.
    BelowFloor { at: usize, past: f64, under: f64 },
    /// The tip goes below the stock's floor beside the stock, where nothing is said to be free.
    BesideStock { at: usize, past: f64 },
    /// The cut is `deep` below the stock's top and the tool is `lf` long.
    TooDeepForTool { at: usize, tool: u32, deep: f64, lf: f64 },
    /// A tool that does not cut at its centre fed straight down into material.
    PlungeInMetal { at: usize, tool: u32 },
    /// A fast move that cuts.
    RapidCuts { at: usize, tool: u32 },
    /// The move cuts at least `deep` into the finished part, near `x y z`.
    Gouge { at: usize, deep: f64, x: f64, y: f64, z: f64 },
    /// The part stands `by` outside its stock.
    PartOutsideStock { by: f64 },
    /// The check would need more than the caller allows: node distances, or nodes.
    CheckTooLarge { needs: u64, max: u64 },
    /// The caller stopped the check.
    Stopped,
    /// HELM-CHECKED (SR1962): the check was made for the document as it was, and it has changed since, or none was named.
    CheckStale,
    // MAKE-HOLDER (SR1963): what stands above the tool.
    /// What stands above `tool`'s cutting edges runs into a clamp.
    HolderHitsFixture { at: usize, tool: u32, what: crate::holder::Above, fixture: String },
    /// The same comes to the metal that is there at that moment, near `x y z`, or so near that the check cannot tell them apart, for
    /// which it needs about `clear` between them; `part`: that metal is the finished part's.
    HolderInMetal { at: usize, tool: u32, what: crate::holder::Above, part: bool, clear: f64, x: f64, y: f64, z: f64 },
    // MAKE-TURN (SR1959): a lathe's.
    /// A lathe's program on another machine (`lathe` false), or a program for another machine on a lathe.
    NotThisMachine { at: usize, lathe: bool },
    /// Nothing says how much of the bar the chuck holds.
    ChuckNotSaid,
    /// The tool comes `past` into the length the chuck holds.
    InChuck { at: usize, past: f64 },
    /// The tool cuts `past` the centre line.
    PastCentre { at: usize, past: f64 },
    /// The outline's wall at `z` stands at `wall` degrees to the axis and the tool's edge clears `edge`; `back`: it faces the chuck.
    WallTooSteep { z: f64, wall: f64, edge: f64, back: bool },
    /// The tool's nose does not go into the outline at `z`.
    GrooveTooNarrow { z: f64, nose: f64 },
    /// The bar is thinner than the part, on the radius; the bar ends short of the part's end.
    BarTooThin { by: f64 },
    BarTooShort { by: f64 },
    /// One move cuts metal that lay `deep` under the surface, and the tool takes `max` at a pass.
    CutTooDeep { at: usize, tool: u32, deep: f64, max: f64 },
    // MAKE-TURN-INSIDE (SR1966): a boring bar's.
    /// The hole is `hole` wide and the bar goes into one of `dmin` or wider.
    HoleTooNarrow { tool: u32, hole: f64, dmin: f64 },
    /// The bar cuts at a width of `across` inside the bar of metal, less than the `dmin` it takes up itself.
    BarTooWide { at: usize, tool: u32, across: f64, dmin: f64 },
    /// The hole widens again at `z`, further in than its mouth.
    Undercut { z: f64 },
    /// MAKE-PART-OFF (SR1967): a move after the part was cut off the bar: nothing holds it.
    PartedOff { at: usize },
    // MAKE-THREAD-CUT (SR1968).
    /// The tool is `wide` and the thread's groove at its full depth is `needs`.
    ThreadToolNarrow { tool: u32, wide: f64, needs: f64 },
    /// The pitch at `rpm` is faster than the axis goes; `most` turns are not.
    ThreadTooFast { rpm: f64, most: f64 },
    /// The run-in ahead of the thread, too short to come up to speed in or to stand clear of the bar.
    ThreadRunIn { has: f64, needs: f64 },
    /// The run-out past the thread's end: itself shorter than a pitch, or (`room`) with a shoulder or the end of the part in its way.
    ThreadRunOut { has: f64, needs: f64, room: bool },
    /// A pass that does not start where the first did, or has another pitch or speed: it would cut across the thread.
    ThreadOffIndex { at: usize },
    // MAKE-PRINT (SR1961): a printed part's.
    /// The layer whose underside is at `z` hangs over `area` of its `of`.
    Hangs { z: f64, area: f64, of: f64 },
    /// The layer whose underside is at `z` is laid `laid` of plastic and holds `holds`.
    PlasticOff { z: f64, laid: f64, holds: f64 },
    /// The nozzle lays plastic outside the body, at the height `z`.
    PlasticOutside { at: usize, z: f64 },
    /// The program cannot be held against the part, by name.
    NotCheckable { what: &'static str },
}

/// The planner's numbers for a program.
#[derive(Clone, Debug, PartialEq)]
pub struct Stats {
    /// The sum of `durations` (an upper bound: see [`crate::plan`]).
    pub time_s: f64,
    pub durations: Vec<f64>,
    pub bbox: Option<Aabb3>,
    pub max_feed: f64,
    /// The loaded tool, then each tool changed to, once each in order.
    pub tools: Vec<u32>,
    pub untimed: u32,
}

/// One pass over the program: every refusal pushed to `out`, the stats returned.
pub fn check(p: &Program, m: &Machine, tol: Tol, out: &mut Vec<Refusal>) -> Stats {
    if p.units != m.units {
        out.push(Refusal::UnitsMismatch { program: p.units, machine: m.units });
    }
    if let Err(r) = m.check(tol) {
        out.push(r);
    }
    let (durs, untimed) = durations(p, m, tol);
    let stock = m.stock.map(|s| s.aabb());
    let mut tool = m.loaded.and_then(|n| m.tool(n));
    let mut tools: Vec<u32> = m.loaded.into_iter().collect();
    let mut bbox: Option<Aabb3> = None;
    let mut max_feed = 0.0f64;
    let mut pos: Option<Vec3> = None;
    // MAKE-TURN (SR1959): a lathe takes a lathe's program and nothing else does.
    let lathe = m.kind == crate::machine::MachineKind::Lathe2;
    let turned = p.moves.first() == Some(&Move::Lathe);
    if lathe != turned && !p.moves.is_empty() {
        out.push(Refusal::NotThisMachine { at: 0, lathe });
    }

    let mut turns = 0.0f64;
    for (i, mv) in p.moves.iter().enumerate() {
        if let Move::Spindle(s) = mv {
            turns = s.turns();
        }
        let (to, sweep_box, feed, rapid) = match mv {
            Move::Rapid { to } => (*to, None, None, true),
            Move::Linear { to, feed } | Move::Extrude { to, feed, .. } => (*to, None, Some(*feed), false),
            Move::Thread { to, pitch } => (*to, None, Some(pitch * turns), false), // MAKE-THREAD-CUT (SR1968)
            Move::Arc { to, centre, cw, feed } => {
                let s = pos.unwrap_or(*to);
                let (lo, hi) = arc_bbox(s.xy(), to.xy(), *centre, *cw, tol);
                let b = Aabb3 { min: Vec3::new(lo.x, lo.y, s.z.min(to.z)), max: Vec3::new(hi.x, hi.y, s.z.max(to.z)) };
                (*to, Some(b), Some(*feed), false)
            }
            Move::ToolChange { tool: n } => {
                match m.tool(*n) {
                    Some(t) => tool = Some(t),
                    None => out.push(Refusal::UnknownTool { at: i, tool: *n }),
                }
                if !tools.contains(n) {
                    tools.push(*n);
                }
                continue;
            }
            Move::Home => {
                pos = None;
                continue;
            }
            _ => continue,
        };
        let from = pos.unwrap_or(to);
        let swept = sweep_box.unwrap_or(Aabb3 { min: from, max: from }.union(Aabb3 { min: to, max: to }));

        // The envelope: the end point, then the arc's extremes.
        if !m.envelope.contains_point(to, tol) {
            out.push(Refusal::OutsideEnvelope { at: i, x: to.x, y: to.y, z: to.z });
        } else if let Some(b) = sweep_box {
            for c in [b.min, b.max] {
                if !m.envelope.contains_point(c, tol) {
                    out.push(Refusal::OutsideEnvelope { at: i, x: c.x, y: c.y, z: c.z });
                    break;
                }
            }
        }
        bbox = Some(match bbox {
            Some(b) => b.union(swept),
            None => swept,
        });

        // The feed against the directional limit.
        if let Some(f) = feed {
            if !(f > 0.0 && f.is_finite()) {
                out.push(Refusal::BadFeed { at: i, feed: f });
            } else {
                let cap = if sweep_box.is_some() {
                    arc_caps(m).0
                } else {
                    let d = to - from;
                    let l = d.length();
                    if l > tol.lin { caps(m, d * (1.0 / l), false).0 } else { f64::INFINITY }
                };
                if f > cap + tol.lin {
                    out.push(Refusal::FeedAboveMax { at: i, feed: f, max: cap });
                }
                max_feed = max_feed.max(f);
            }
        }

        // A rapid below the safe Z over the stock.
        if rapid && lathe {
            if !crate::lathe::rapid_clear(m, tool, from, to, tol) {
                out.push(Refusal::RapidIntoStock { at: i });
            }
        } else if rapid {
            if let Some(st) = stock {
                let low = from.z.min(to.z);
                let retract = fabs(to.x - from.x) <= tol.lin && fabs(to.y - from.y) <= tol.lin && to.z > from.z;
                if low < m.safe_z - tol.lin && !retract {
                    let foot = Aabb3 {
                        min: Vec3::new(st.min.x, st.min.y, low - 1.0),
                        max: Vec3::new(st.max.x, st.max.y, from.z.max(to.z) + 1.0),
                    };
                    if seg_aabb3(from, to, &foot) {
                        out.push(Refusal::RapidIntoStock { at: i });
                    }
                }
            }
        }

        // The tool (radius in XY, functional length upward from the tip) against every keep-out box.
        let (r, lf) = tool.map(|t| (t.radius(), t.lf)).unwrap_or((0.0, 0.0));
        'fx: for fx in &m.fixtures {
            for b in &fx.keepout {
                let mut grown = Aabb3 {
                    min: Vec3::new(b.min.x - r, b.min.y - r, b.min.z - lf),
                    max: Vec3::new(b.max.x + r, b.max.y + r, b.max.z),
                };
                if lathe {
                    // The tool reaches out from its point, away from the axis: whatever stands further out than its point is hit.
                    grown.min = Vec3::new(-1e9, -1e9, b.min.z - 2.0 * r);
                    grown.max = Vec3::new(b.max.x, 1e9, b.max.z);
                }
                let hit = match sweep_box {
                    Some(sb) => sb.intersect(grown).is_some(),
                    None => seg_aabb3(from, to, &grown),
                };
                if hit {
                    out.push(Refusal::FixtureCollision { at: i, fixture: fx.name.clone() });
                    break 'fx;
                }
            }
        }
        pos = Some(to);
    }

    Stats { time_s: durs.iter().sum(), durations: durs, bbox, max_feed, tools, untimed }
}

impl Program {
    /// The first refusal, or the stats of a program the machine can run.
    pub fn validate(&self, m: &Machine, tol: Tol) -> Result<Stats, Refusal> {
        let mut v = Vec::new();
        let s = check(self, m, tol, &mut v);
        match v.into_iter().next() {
            Some(r) => Err(r),
            None => Ok(s),
        }
    }
}

impl Refusal {
    /// The move the refusal names, to be counted again from another start (a document's operation: MAKE-VERIFY SR1955); None where it
    /// names none.
    pub fn at_mut(&mut self) -> Option<&mut usize> {
        match self {
            Refusal::OutsideEnvelope { at, .. }
            | Refusal::FeedAboveMax { at, .. }
            | Refusal::BadFeed { at, .. }
            | Refusal::RapidIntoStock { at }
            | Refusal::FixtureCollision { at, .. }
            | Refusal::UnknownTool { at, .. }
            | Refusal::Unsayable { at, .. }
            | Refusal::BelowFloor { at, .. }
            | Refusal::BesideStock { at, .. }
            | Refusal::TooDeepForTool { at, .. }
            | Refusal::PlungeInMetal { at, .. }
            | Refusal::HolderHitsFixture { at, .. }
            | Refusal::HolderInMetal { at, .. }
            | Refusal::RapidCuts { at, .. }
            | Refusal::NotThisMachine { at, .. }
            | Refusal::PlasticOutside { at, .. }
            | Refusal::InChuck { at, .. }
            | Refusal::PastCentre { at, .. }
            | Refusal::BarTooWide { at, .. }
            | Refusal::PartedOff { at }
            | Refusal::ThreadOffIndex { at }
            | Refusal::CutTooDeep { at, .. }
            | Refusal::Gouge { at, .. } => Some(at),
            _ => None,
        }
    }
}
