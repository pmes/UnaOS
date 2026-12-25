// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Vug (CODEX §2, "CAD viewing, editing, and CAM/Slicing"), seam shared-core — a program held against its setup and its
//! finished part before anybody runs it (MAKE-VERIFY, LEDGER SR1955).
//!
//! Two halves:
//!
//! - [`setup_check`], by arithmetic, one pass over the moves: what [`crate::validate::check`] says (travel, feed, clamps, a fast move
//!   low over the stock), the tip never below the stock's floor except where the setup says something is free under it, and never
//!   deeper below the stock's top than the tool is long. A document's replay runs it at every edit.
//! - [`verify`], by [`crate::sim`], twice on one lattice. First the stock is cut: a fast move that cuts, and a tool that does not cut
//!   at its centre fed straight down into material, are refused. Then THE FINISHED PART is cut by the same program: whatever that
//!   takes away is a gouge. How deep is read from the lattice's distances, not from its volume (`sim::Bite`): never more than the
//!   true depth, so no cut is called a gouge that is none, past the error of the part's own mesh.
//!
//! What it sees: on a face, a gouge deeper than [`Checked::sees_face`]; at an edge or a corner, where a nick can lie between the
//! lattice's nodes, one deeper than [`Checked::sees`] (`SEES_EDGE` of the cell; measured, tests/verify.rs). Nothing is claimed below.
//! A [`Checked`] is made here and nowhere else, and it carries in words what was not checked.

use alloc::{collections::BTreeMap, format, string::String, vec::Vec};

use crate::geom::{Length, Tol, Vec2, Vec3, Xy};
use crate::machine::{Machine, MachineKind, Stock, StockShape};
use crate::program::{Move, Program};
use crate::review::{Ask, Review, review};
use crate::side::After;
use crate::sim::{self, SimParams, SimRefusal, StockSdf};
use crate::validate::{Refusal, Stats, check};

/// The part of a cell a nick at an edge must be deeper than to be sure to be seen, whatever the lattice's phase (measured:
/// tests/verify.rs sweeps the phases).
pub const SEES_EDGE: f64 = 0.6;

/// How the stock stands on the machine, beyond what [`Machine`] says.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Setup {
    /// How far below the stock's floor a tip may go under the stock: a spoil board's thickness to spare, the gap between parallels.
    /// 0: not at all.
    pub under: f64,
    /// MAKE-TURN (SR1959): how much of the bar a lathe's chuck holds, from the bar's own end; 0: not said, and nothing is turned.
    pub chuck: f64,
    /// MAKE-PRINT (SR1961): the figures a printed part is held to; None: nothing is printed.
    pub print: Option<crate::print::Print>,
    /// MAKE-HOLDER (SR1963): the holders stated, a tool each, and the spindle's nose on top of them; a mill's only ([`crate::holder`]).
    pub holders: Vec<crate::holder::Holder>,
    pub nose: Vec<crate::holder::Section>,
}

/// What the caller allows a check to use. `cell` defaults to DC / 8 of the smallest tool. `part_err` is how far the part's triangles
/// may lie from the part (the chord it was meshed at).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limits {
    pub cell: Option<f64>,
    pub max_cells: u64,
    /// The most node distances worked out, both runs together ([`Forecast::work`]).
    pub max_work: u64,
    pub part_err: f64,
    /// HELM-CHECKED (SR1962): the digest of the document the program and the part were made from ([`crate::program::digest_of`]), kept by
    /// the [`Checked`]. None: a check that names no document, which Helm never passes.
    pub of: Option<u64>,
}

/// What a check would take, before it is made.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Forecast {
    pub cell: f64,
    /// The lattice's nodes; the check holds two lattices of 4 bytes a node, and 16 bytes a node while the part is laid on one.
    pub nodes: u64,
    /// Node distances: both runs, and the part laid on the lattice.
    pub work: u64,
}

/// A program held against its setup and its part. Only [`verify`] makes one: the fields are private and there is no constructor.
///
/// ```compile_fail,E0451
/// fn forge(p: make_core::Program, stats: make_core::Stats) -> make_core::Checked {
///     let review = make_core::Review { stats: stats.clone(), refusals: Vec::new(), asks: Vec::new(), machine: 0 };
///     make_core::Checked { program: p, stats, removed: 0.0, left: 0.0, laid: 0.0, cell: 1.0, sees_face: 0.0, sees_edge: 0.0, unchecked: Vec::new(), review, of: None }
/// }
/// ```
#[derive(Clone, Debug)]
pub struct Checked {
    program: Program,
    stats: Stats,
    removed: f64,
    left: f64,
    laid: f64,
    cell: f64,
    sees_face: f64,
    /// The part of a cell a nick at an edge must be deeper than: `SEES_EDGE`, 0 where the part is held by its own surface.
    sees_edge: f64,
    unchecked: Vec<String>,
    review: Review,
    of: Option<u64>,
}

/// What a check measured, before it is a [`Checked`].
#[derive(Default)]
struct Found {
    removed: f64,
    left: f64,
    laid: f64,
    cell: f64,
    sees_face: f64,
    sees_edge: f64,
}

impl Checked {
    /// The one place a [`Checked`] is made, at the end of [`verify`]: the review of the program on the machine it was held against goes
    /// with it, what was not checked among what is asked.
    fn new(p: &Program, m: &Machine, stats: Stats, f: Found, unchecked: Vec<String>, of: Option<u64>, tol: Tol) -> Checked {
        let mut review = review(p, m, tol);
        review.asks.push(Ask::not_checked(p.digest(), &unchecked));
        Checked { program: p.clone(), stats, removed: f.removed, left: f.left, laid: f.laid, cell: f.cell, sees_face: f.sees_face, sees_edge: f.sees_edge, unchecked, review, of }
    }
    /// What Helm's gate reads: the program's review on the machine it was checked on.
    pub fn review(&self) -> &Review {
        &self.review
    }
    /// The document it was checked for ([`Limits::of`]).
    pub fn of(&self) -> Option<u64> {
        self.of
    }
    pub fn program(&self) -> &Program {
        &self.program
    }
    pub fn stats(&self) -> &Stats {
        &self.stats
    }
    /// The material the program takes off, and what it leaves on beyond the finished part, on the lattice (units cubed).
    pub fn removed(&self) -> f64 {
        self.removed
    }
    pub fn left(&self) -> f64 {
        self.left
    }
    /// The plastic a printer lays (units cubed); 0 where nothing is printed.
    pub fn laid(&self) -> f64 {
        self.laid
    }
    pub fn cell(&self) -> f64 {
        self.cell
    }
    /// A gouge into a face deeper than this is seen.
    pub fn sees_face(&self) -> f64 {
        self.sees_face
    }
    /// A nick at an edge or a corner deeper than this is seen.
    pub fn sees(&self) -> f64 {
        self.sees_face.max(self.sees_edge * self.cell)
    }
    /// What was NOT checked, a sentence each. A face that shows the program shows these.
    pub fn unchecked(&self) -> &[String] {
        &self.unchecked
    }
}

/// The plan distance by which a disc of radius `r` about `c` stands out of the stock's outline (0 when it lies inside), and whether it
/// covers any of it.
fn footprint(st: &Stock, c: Vec2, r: f64, tol: Tol) -> (f64, bool) {
    match st.shape {
        StockShape::Box { size } => {
            let (lo, hi) = (st.origin.xy(), st.origin.xy() + size.xy());
            let out = (lo.x - (c.x - r)).max(c.x + r - hi.x).max(lo.y - (c.y - r)).max(c.y + r - hi.y).max(0.0);
            let near = Vec2::new(c.x.clamp(lo.x, hi.x), c.y.clamp(lo.y, hi.y));
            (out, (c - near).length() < r - tol.lin)
        }
        StockShape::Cylinder { radius, .. } => {
            let d = (c - st.origin.xy()).length();
            ((d + r - radius).max(0.0), d < radius + r - tol.lin)
        }
    }
}

/// Whether a tool of radius `r` standing at `c` with its tip at `z` stands in the stock as it was put on the machine.
pub(crate) fn in_stock(st: &Stock, c: Vec2, r: f64, z: f64, tol: Tol) -> bool {
    let b = st.aabb();
    z < b.max.z - tol.lin && footprint(st, c, r, tol).1
}

/// Everything arithmetic can say of `p` on `m` in `setup`: [`check`]'s refusals and stats, then the stock's floor and the tools' lengths.
/// Without a stock only [`check`]'s.
pub fn setup_check(p: &Program, m: &Machine, setup: &Setup, tol: Tol, out: &mut Vec<Refusal>) -> Stats {
    let stats = check(p, m, tol, out);
    crate::holder::setup_check(p, m, setup, tol, out);
    let Some(st) = m.stock else { return stats };
    if m.kind == MachineKind::Lathe2 {
        crate::lathe::setup_check(p, m, setup, tol, out);
        return stats;
    }
    let (floor, top) = (st.aabb().min.z, st.aabb().max.z);
    let mut tool = m.loaded.and_then(|n| m.tool(n));
    let mut from: Option<Vec3> = None;
    for (at, mv) in p.moves.iter().enumerate() {
        let to = match mv {
            Move::Rapid { to } | Move::Linear { to, .. } | Move::Arc { to, .. } => *to,
            Move::ToolChange { tool: n } => {
                tool = m.tool(*n);
                continue;
            }
            Move::Home => {
                from = None;
                continue;
            }
            _ => continue,
        };
        let Some(t) = tool else { continue };
        let a = from.unwrap_or(to);
        let low = a.z.min(to.z);
        let past = floor - low;
        if past > tol.lin {
            // Below the floor: only by what is free under the stock, and only under the stock.
            let ends = [a, to];
            if past > setup.under + tol.lin {
                out.push(Refusal::BelowFloor { at, past, under: setup.under });
            } else if matches!(mv, Move::Arc { .. }) || ends.iter().any(|q| q.z < floor - tol.lin && footprint(&st, q.xy(), t.radius(), tol).0 > tol.lin) {
                out.push(Refusal::BesideStock { at, past });
            }
        }
        let deep = top - low;
        if deep > t.lf + tol.lin && !crate::holder::reaches(setup, t.number) && [a, to].iter().any(|q| footprint(&st, q.xy(), t.radius(), tol).1) {
            out.push(Refusal::TooDeepForTool { at, tool: t.number, deep, lf: t.lf });
        }
        from = Some(to);
    }
    stats
}

fn cannot(e: SimRefusal) -> Refusal {
    match e {
        SimRefusal::UnknownTool { at, tool } => Refusal::UnknownTool { at, tool },
        SimRefusal::TooLarge { cells, max } => Refusal::CheckTooLarge { needs: cells, max },
        SimRefusal::NoMillingTool | SimRefusal::NoTool { .. } => Refusal::NotCheckable { what: "no cutting tool" },
        SimRefusal::ToolNotSimulated { .. } => Refusal::NotCheckable { what: "a tool with no shape" },
        SimRefusal::NotSimulated { .. } => Refusal::NotCheckable { what: "a move that cuts nothing" },
        SimRefusal::Stopped => Refusal::Stopped,
        SimRefusal::BadParameter { what } => Refusal::BadParameter { what },
    }
}

fn frame(p: &Program, m: &Machine, setup: &Setup, after: &After, part: &[[Vec3; 3]], limits: &Limits, tol: Tol) -> Result<(StockSdf, Forecast, SimParams), Refusal> {
    let st = m.stock.ok_or(Refusal::NotCheckable { what: "no stock" })?;
    let params = SimParams { cell: limits.cell, max_cells: limits.max_cells, ..SimParams::default() };
    let h = sim::cell_of(p, m, limits.cell, tol).map_err(cannot)?;
    let f = StockSdf::frame(&st, h, limits.max_cells, true).map_err(cannot)?;
    let nodes = f.dims().iter().map(|n| *n as u64).product();
    let work = sim::work(p, m, setup, &f, params, tol).map_err(cannot)?.saturating_mul(2).saturating_add(f.part_work(part));
    let work = if after.before.is_empty() { work } else { work.saturating_add(f.left_work(after.before, 0.25 * h, tol).map_err(cannot)?) };
    Ok((f, Forecast { cell: h, nodes, work }, params))
}

/// What [`verify`] would take in `setup`. Refused where the lattice alone passes `limits.max_cells`; `limits.max_work` is only read by [`verify`].
pub fn forecast(p: &Program, m: &Machine, setup: &Setup, part: &[[Vec3; 3]], limits: &Limits, tol: Tol) -> Result<Forecast, Refusal> {
    forecast_after(p, m, setup, &After::default(), part, limits, tol)
}

/// [`forecast`] of a later side ([`verify_after`]).
pub fn forecast_after(p: &Program, m: &Machine, setup: &Setup, after: &After, part: &[[Vec3; 3]], limits: &Limits, tol: Tol) -> Result<Forecast, Refusal> {
    if m.kind == MachineKind::Lathe2 {
        return crate::lathe::frame(p, m, part, limits, tol);
    }
    if m.kind == MachineKind::Fdm3 {
        // The printer's own figures: `Setup::print`, which a forecast without a setup does not have ([`verify`] forecasts with it).
        return Ok(Forecast { cell: limits.part_err, nodes: p.moves.len() as u64, work: 200 * p.moves.len() as u64 });
    }
    frame(p, m, setup, after, part, limits, tol).map(|f| f.1)
}

/// `p` held against `m`'s stock, clamps and tools in `setup`, and against the finished `part` (closed, its triangles facing out, in
/// the machine's coordinates): the first refusal, or the program [`Checked`].
pub fn verify(p: &Program, m: &Machine, setup: &Setup, part: &[[Vec3; 3]], limits: &Limits, tol: Tol) -> Result<Checked, Refusal> {
    verify_watched(p, m, setup, part, limits, tol, &mut |_| true)
}

/// [`verify`], its share done told to `watch` before every move of both runs; when that says no it is `Stopped`.
pub fn verify_watched(
    p: &Program,
    m: &Machine,
    setup: &Setup,
    part: &[[Vec3; 3]],
    limits: &Limits,
    tol: Tol,
    watch: &mut dyn FnMut(f64) -> bool,
) -> Result<Checked, Refusal> {
    verify_after(p, m, setup, &After::default(), part, limits, tol, watch)
}

/// [`verify_watched`] of a side that others were cut before (MAKE-SIDES, LEDGER SR1964): the metal is what they have left, not the stock, for
/// the tool, for its fast moves and for what stands above it. `m`'s stock is the box that metal lies in, which the arithmetic is held to.
/// A mill's only. What is taken for granted of the sides before goes first among what was not checked.
#[allow(clippy::too_many_arguments)]
pub fn verify_after(
    p: &Program,
    m: &Machine,
    setup: &Setup,
    after: &After,
    part: &[[Vec3; 3]],
    limits: &Limits,
    tol: Tol,
    watch: &mut dyn FnMut(f64) -> bool,
) -> Result<Checked, Refusal> {
    let later = !after.before.is_empty();
    if later && (m.kind != MachineKind::Mill3 || after.said.is_empty() || !after.before.iter().all(|b| b.to.rigid())) {
        return Err(Refusal::NotCheckable { what: "a later side" });
    }
    let mut bad = Vec::new();
    let stats = setup_check(p, m, setup, tol, &mut bad);
    if let Some(r) = bad.into_iter().next() {
        return Err(r);
    }
    if part.is_empty() {
        return Err(Refusal::NotCheckable { what: "no part" });
    }
    if !closed(part) {
        return Err(Refusal::NotCheckable { what: "part not closed" });
    }
    if m.kind == MachineKind::Fdm3 {
        let print = setup.print.ok_or(Refusal::NotCheckable { what: "no printing figures" })?;
        let fc = crate::print::frame(p, &print, part, limits)?;
        if fc.work > limits.max_work {
            return Err(Refusal::CheckTooLarge { needs: fc.work, max: limits.max_work });
        }
        let h = crate::print::hold(p, &print, part, tol, watch)?;
        let unchecked = crate::print::unchecked(&print);
        let f = Found { laid: h.laid, cell: fc.cell, sees_face: print.params.width, ..Found::default() };
        return Ok(Checked::new(p, m, stats, f, unchecked, limits.of, tol));
    }
    let st = m.stock.ok_or(Refusal::NotCheckable { what: "no stock" })?;
    let by = part.iter().flatten().map(|q| outside(&st, *q, tol)).fold(0.0, f64::max);
    if by > limits.part_err + tol.lin {
        return Err(Refusal::PartOutsideStock { by });
    }
    if m.kind == MachineKind::Lathe2 {
        let fc = crate::lathe::frame(p, m, part, limits, tol)?;
        if fc.work > limits.max_work {
            return Err(Refusal::CheckTooLarge { needs: fc.work, max: limits.max_work });
        }
        let h = crate::lathe::hold(p, m, part, limits, fc.cell, tol, watch)?;
        let unchecked = crate::lathe::unchecked(h.sees, fc.cell, h.parted);
        let f = Found { removed: h.removed, left: h.left, cell: fc.cell, sees_face: h.sees, ..Found::default() };
        return Ok(Checked::new(p, m, stats, f, unchecked, limits.of, tol));
    }
    let (f, fc, params) = frame(p, m, setup, after, part, limits, tol)?;
    if fc.work > limits.max_work {
        return Err(Refusal::CheckTooLarge { needs: fc.work, max: limits.max_work });
    }

    // The stock, cut.
    let stock = if later { f.clone().left(after.before, 0.25 * fc.cell, tol, &mut |s| watch(0.1 * s)).map_err(cannot)? } else { f.clone().filled(&st) };
    let from = if later { 0.1 } else { 0.0 };
    let (cut, taken_by, touch) = sim::run(p, m, stock, &[], setup, params, tol, &mut |f| watch(from + (0.4 - from) * f)).map_err(cannot)?;
    if let Some(t) = touch {
        // Whose metal it is: the finished part's, where that lies as near.
        let near = crate::holder::near(fc.cell);
        let body = f.of_part(part, tol, &mut |_| true).map_err(cannot)?.ok_or(Refusal::NotCheckable { what: "part not closed" })?;
        let part = body.sample(t.at) <= near + tol.lin;
        return Err(Refusal::HolderInMetal { at: t.mv, tool: t.tool, what: t.what, part, clear: 2.0 * near, x: t.at.x, y: t.at.y, z: t.at.z });
    }
    if let Some(c) = cut.rapid_cuts.first() {
        return Err(Refusal::RapidCuts { at: c.at, tool: tool_at(p, m, c.at) });
    }
    let cell3 = fc.cell * fc.cell * fc.cell;
    let mut from: Option<Vec3> = None;
    let mut taken = cut.per_move.iter().peekable();
    // A cone fed down on a hole's mouth cuts with its side; what may not be under it is metal at its middle (MAKE-SINK-BEVEL SR1965).
    if let Some(k) = taken_by.iter().position(|b| b.core) {
        let at = cut.per_move[k].at;
        let n = tool_at(p, m, at);
        if m.tool(n).is_some_and(|t| t.centre_cutting != Some(true)) {
            return Err(Refusal::PlungeInMetal { at, tool: n });
        }
    }
    for (at, mv) in p.moves.iter().enumerate() {
        let took = match taken.peek() {
            Some(t) if t.at == at => taken.next().map_or(0.0, |t| t.removed_mm3),
            _ => 0.0,
        };
        let to = match mv {
            Move::Rapid { to } | Move::Linear { to, .. } | Move::Arc { to, .. } => *to,
            Move::Home => {
                from = None;
                continue;
            }
            _ => continue,
        };
        let straight_down = from.is_some_and(|a| (to.xy() - a.xy()).length() <= tol.lin && to.z < a.z - tol.lin);
        if straight_down && matches!(mv, Move::Linear { .. }) && took > cell3 {
            let n = tool_at(p, m, at);
            if m.tool(n).is_some_and(|t| t.kind != crate::ToolKind::Chamfer && !crate::op::centre_cutting(t)) {
                return Err(Refusal::PlungeInMetal { at, tool: n });
            }
        }
        from = Some(to);
    }

    // The finished part, cut by the same program.
    let body = f.of_part(part, tol, &mut |s| watch(0.4 + 0.2 * s)).map_err(cannot)?.ok_or(Refusal::NotCheckable { what: "part not closed" })?;
    let part_volume = body.volume();
    let sees_face = limits.part_err + 1e-3 * fc.cell + tol.lin;
    let (spoiled, bites, touch) = sim::run(p, m, body, &[], setup, params, tol, &mut |f| watch(0.6 + 0.4 * f)).map_err(cannot)?;
    // The first move that cuts into the part.
    if let Some(k) = bites.iter().position(|b| b.deep > sees_face) {
        let b = bites[k];
        return Err(Refusal::Gouge { at: spoiled.per_move[k].at, deep: b.deep, x: b.at.x, y: b.at.y, z: b.at.z });
    }
    // The part lies in the metal that was left, so what stands above the tool has been held against it already; were it not, it is here.
    if let Some(t) = touch {
        return Err(Refusal::HolderInMetal { at: t.mv, tool: t.tool, what: t.what, part: true, clear: 2.0 * crate::holder::near(fc.cell), x: t.at.x, y: t.at.y, z: t.at.z });
    }
    let left = (cut.remaining_mm3() - part_volume).max(0.0);
    let f = Found { removed: cut.removed_mm3, left, laid: 0.0, cell: fc.cell, sees_face, sees_edge: SEES_EDGE };
    let mut unchecked = unchecked(&f, p, m, setup);
    unchecked.splice(0..0, after.said.iter().cloned());
    Ok(Checked::new(p, m, stats, f, unchecked, limits.of, tol))
}

/// Whether every side of every triangle is run once each way (corners compared bit for bit: one body's mesh shares them).
fn closed(part: &[[Vec3; 3]]) -> bool {
    let key = |v: Vec3| [v.x + 0.0, v.y + 0.0, v.z + 0.0].map(f64::to_bits);
    let mut open: BTreeMap<([u64; 3], [u64; 3]), i32> = BTreeMap::new();
    for t in part {
        for i in 0..3 {
            let (a, b) = (key(t[i]), key(t[(i + 1) % 3]));
            if a <= b { *open.entry((a, b)).or_insert(0) += 1 } else { *open.entry((b, a)).or_insert(0) -= 1 }
        }
    }
    open.values().all(|n| *n == 0)
}

/// How far `q` stands out of the stock.
fn outside(st: &Stock, q: Vec3, tol: Tol) -> f64 {
    let b = st.aabb();
    footprint(st, q.xy(), 0.0, tol).0.max(b.min.z - q.z).max(q.z - b.max.z).max(0.0)
}

/// The number of the tool in the spindle at move `at` (0: none).
fn tool_at(p: &Program, m: &Machine, at: usize) -> u32 {
    let last = p.moves[..=at].iter().rev().find_map(|mv| if let Move::ToolChange { tool } = mv { Some(*tool) } else { None });
    last.or(m.loaded).unwrap_or(0)
}

fn unchecked(f: &Found, p: &Program, m: &Machine, setup: &Setup) -> Vec<String> {
    let mm = |v: f64| {
        let mut s = String::new();
        crate::gcode::num(&mut s, if v < 0.001 { 0.001 } else { libm::ceil(v * 1000.0) / 1000.0 });
        s
    };
    let mut out = alloc::vec![
        format!("a gouge into a face under {} mm, or a nick at an edge under {} mm, is not seen", mm(f.sees_face), mm(f.sees_face.max(f.sees_edge * f.cell))),
        crate::holder::unchecked(p, m, setup),
        String::from("whether the clamping holds, whether the tool bends, and whether the feed and the speed suit the metal are not checked"),
    ];
    if m.fixtures.is_empty() {
        out.push(String::from("no clamp is named in the document, so none is checked"));
    }
    out.push(String::from("each tool is taken to be exactly as wide and as long as the document says, and zero to be set exactly"));
    out
}
