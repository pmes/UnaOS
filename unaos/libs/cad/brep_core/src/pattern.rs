//! CHARTER: Vug (CODEX §2, 3D) — shared-core: brep_core patterns (VUGPATTERN, LEDGER SR1350; plan arc M4): a tool body
//! repeated along a line or about an axis and combined into a target, instance by instance, through THE boolean.
//!
//! THE ROAD. For k in `from..count`, instance k is the tool moved by k steps (`Brep::transformed`; instance 0 is the
//! tool itself, never moved) with its face sources wrapped `Source::Instance { k, .. }` (k >= 1), combined into the
//! accumulated body by [`combine`] — the one boolean, so the coincident-face road (SR1337) and the regularise (SR1348)
//! apply to every step: instances that overlap merge, a shared wall goes. Each step is judged on its own result:
//! a boolean refusal is `Instance { k, Boolean(e) }` (brep_core's own words, e.g. Contact "tangent faces" for two
//! instances that touch, Unsupported "partial cut across a curved face" for through cutters that overlap: both
//! measured, owed VUG-BREP-PATTERN-OVERLAP with the trimmed-face arcs), no solid `Empty`, more than one solid `Split`,
//! and an instance that contributes no face to the result (src or `also` of operand 1) `Missed`: refused, never
//! skipped, because a pattern that says six and draws five is the document lying about the count.
//!
//! THE NAMING RULE. The boolean of instance 0 wraps the target as operand 0 (it is the feature's own boolean, run here
//! when `from` is 0, or already run by the document when it is 1). Every later step's result has each `Operand { 0, x }`
//! source (and `also` entry) replaced by `x`, so the result reads as ONE boolean of the target with every instance as
//! operand 1: a target face `[operand 0 s]`, instance k's `[operand 1 [instance k s]]`, instance 0's `[operand 1 s]`.
//! The depth of a name never depends on the count: the third hole's wall is the same word at count 6 and at count 8,
//! and at count 2 it resolves to nothing (`SourceGone`, naming the instance). A pattern of one is the plain `combine`.
//!
//! COST: `count - from` booleans, each over the body accumulated so far; a step's cost grows with the instances already
//! in the body, so the whole is quadratic (measured at the cut, dev profile: 6 holes 0.068 s, 24 0.93 s, 96 16.0 s).
//! One boolean against all instances at once is owed (VUG-BREP-PATTERN-BATCH).

use crate::Refusal;
use crate::boolean::{Op, Regularised, combine};
use crate::names::Source;
use crate::topo::Brep;
use alloc::boxed::Box;
use core::f64::consts::TAU;
use geom_core::{Quat, Tol, Transform, Vec3};

/// The angle between consecutive instances of a circular pattern.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    /// A full turn shared by the count: TAU / count (instance k at TAU * k / count).
    Full,
    /// This many radians from one instance to the next (right-handed about the axis; the sign is the sense).
    Angle(f64),
}

/// Where the instances go. Instance 0 is the tool where it stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Layout {
    /// Instance k translated by k * spacing along `dir` (normalized; a negative spacing runs the other way).
    Linear { dir: Vec3, spacing: f64, count: u32 },
    /// Instance k rotated by k steps about the axis through `axis_o` along `axis_d`.
    Circular { axis_o: Vec3, axis_d: Vec3, step: Step, count: u32 },
    /// PATTERN-GRID (LEDGER SR1630): `count` columns along `dir` and `count2` rows along `dir2`: the instance in column i of row j
    /// translated by i spacing along dir and j spacing2 along dir2, the rows one after another. Its number, and its word, is
    /// j [`ROW`] + i, so changing either count renames nothing.
    Grid { dir: Vec3, spacing: f64, count: u32, dir2: Vec3, spacing2: f64, count2: u32 },
}

/// PATTERN-GRID (SR1630): what a row adds to a grid instance's number; a row holds fewer instances than this.
pub const ROW: u32 = 1000;

impl Layout {
    pub fn count(&self) -> u32 {
        match self {
            Layout::Linear { count, .. } | Layout::Circular { count, .. } => *count,
            Layout::Grid { count, count2, .. } => count.saturating_mul(*count2),
        }
    }

    /// The number the `n`th instance is named by (`n` itself but in a grid).
    pub fn number(&self, n: u32) -> u32 {
        match self {
            Layout::Grid { count, .. } => n / count * ROW + n % count,
            _ => n,
        }
    }
}

/// A pattern's result: the body, the instances combined, and the regularise's merges summed over the steps.
#[derive(Clone, Debug, PartialEq)]
pub struct Patterned {
    pub brep: Brep,
    pub instances: u32,
    pub regularised: Regularised,
}

/// What went wrong with one instance's boolean.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum InstanceFault {
    /// The boolean's own refusal, by its own name.
    Boolean(Refusal),
    /// The result holds no solid.
    Empty,
    /// The result is this many solids (a cut that splits the body, a join of an instance in the air).
    Split { solids: u32 },
    /// The instance changed nothing: no face of it is in the result (a hole off the plate, a boss inside the body).
    Missed,
}

/// Why a pattern was not made.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PatternRefusal {
    /// The layout itself (count 0, a zero direction or axis, a spacing or angle at or below the Tol, non-finite).
    Layout(Refusal),
    /// A circular step whose instances would reach a full turn: `max` is the largest count that fits.
    FullTurn { max: u32 },
    /// Instance `k`'s boolean.
    Instance { k: u32, why: InstanceFault },
}

/// The motion of instance `k` (k >= 1), or the layout refusal.
fn motion(layout: &Layout, k: u32, tol: Tol) -> Result<Transform, PatternRefusal> {
    let bad = PatternRefusal::Layout;
    let along = |dir: Vec3, spacing: f64| {
        let d = dir.normalize().map_err(|e| bad(Refusal::Degenerate(e)))?;
        if !spacing.is_finite() || !(libm::fabs(spacing) > tol.lin) {
            return Err(bad(Refusal::BadParam("pattern spacing")));
        }
        Ok(d)
    };
    match *layout {
        Layout::Linear { dir, spacing, .. } => Ok(Transform::from_translation(along(dir, spacing)? * (spacing * k as f64))),
        Layout::Grid { dir, spacing, count, dir2, spacing2, .. } => {
            let (i, j) = (k % count, k / count);
            Ok(Transform::from_translation(along(dir, spacing)? * (spacing * i as f64) + along(dir2, spacing2)? * (spacing2 * j as f64)))
        }
        Layout::Circular { axis_o, axis_d, step, count } => {
            let a = match step {
                Step::Full => TAU * k as f64 / count as f64,
                Step::Angle(s) => s * k as f64,
            };
            let rot = Quat::from_axis_angle(axis_d, a).map_err(|e| bad(Refusal::Degenerate(e)))?;
            if !axis_o.is_finite() {
                return Err(bad(Refusal::Degenerate(geom_core::Degenerate::NonFinite)));
            }
            Ok(Transform { rot, scale: 1.0, trans: axis_o - rot.rotate(axis_o) })
        }
    }
}

/// The layout's own refusals, before any boolean.
fn check(layout: &Layout, tol: Tol) -> Result<(), PatternRefusal> {
    let bad = PatternRefusal::Layout;
    if layout.count() == 0 {
        return Err(bad(Refusal::BadParam("pattern count 0")));
    }
    if let Layout::Circular { axis_o, axis_d, step, count } = *layout {
        axis_d.normalize().map_err(|e| bad(Refusal::Degenerate(e)))?;
        if !axis_o.is_finite() {
            return Err(bad(Refusal::Degenerate(geom_core::Degenerate::NonFinite)));
        }
        if let Step::Angle(s) = step {
            if !s.is_finite() || !(libm::fabs(s) > tol.ang) {
                return Err(bad(Refusal::BadParam("pattern angle")));
            }
            // (n - 1) |s| < TAU - tol.ang: the largest n is ceil((TAU - tol.ang) / |s|).
            let m = (TAU - tol.ang) / libm::fabs(s);
            let max = libm::ceil(m).min(u32::MAX as f64) as u32;
            if count > max {
                return Err(PatternRefusal::FullTurn { max });
            }
        }
    } else {
        motion(layout, 1, tol)?;
    }
    if matches!(layout, Layout::Grid { count, .. } if *count >= ROW) {
        return Err(bad(Refusal::BadParam("a grid row of 1000 or more")));
    }
    Ok(())
}

fn wrap_instance(s: &Source, k: u32) -> Source {
    Source::Instance { k, of: Box::new(s.clone()) }
}

fn unwrap0(s: &Source) -> Source {
    match s {
        Source::Operand { k: 0, of } => (**of).clone(),
        x => x.clone(),
    }
}

/// Every face's first-operand wrapper taken off: a boolean that is one step of a larger operation leaves the body's own words.
pub(crate) fn unwrap_first(b: &mut Brep) {
    for f in b.faces.iter_mut() {
        f.src = unwrap0(&f.src);
        for a in f.also.iter_mut() {
            *a = unwrap0(a);
        }
        f.also.sort();
        f.also.dedup();
    }
}

/// EDIT-SIDE-BRANCH (SR1654): the boolean result `res` is the body `was` unchanged: no face of it, whole or merged, comes
/// from operand `other`, and it has as many faces as before (filling a closed void exactly leaves no face of the filling).
pub fn unchanged(was: &Brep, res: &Brep, other: u8) -> bool {
    let of = |s: &Source| matches!(s, Source::Operand { k, .. } if *k == other);
    res.faces.len() == was.faces.len() && !res.faces.iter().any(|f| of(&f.src) || f.also.iter().any(of))
}

/// `tool` repeated by `layout` and combined into `target` by `op`, instances `from..count` (0: the whole pattern; 1:
/// instance 0 is already in the target, the document's case), one boolean per instance (the module doc).
pub fn pattern(target: &Brep, tool: &Brep, op: Op, layout: &Layout, from: u32, tol: Tol) -> Result<Patterned, PatternRefusal> {
    check(layout, tol)?;
    let mut acc = target.clone();
    let mut reg = Regularised::default();
    let mut n = 0;
    for k in from..layout.count() {
        let inst = if k == 0 {
            tool.clone()
        } else {
            let mut t = tool.transformed(&motion(layout, k, tol)?).map_err(PatternRefusal::Layout)?;
            for f in t.faces.iter_mut() {
                f.src = wrap_instance(&f.src, layout.number(k));
                for a in f.also.iter_mut() {
                    *a = wrap_instance(a, layout.number(k));
                }
            }
            t
        };
        let fault = |why| PatternRefusal::Instance { k: layout.number(k), why };
        let (mut b, r) = combine(&acc, &inst, op, tol).map_err(|e| fault(InstanceFault::Boolean(e)))?;
        if b.solids.is_empty() {
            return Err(fault(InstanceFault::Empty));
        }
        if b.solids.len() > 1 {
            return Err(fault(InstanceFault::Split { solids: b.solids.len() as u32 }));
        }
        if unchanged(&acc, &b, 1) {
            return Err(fault(InstanceFault::Missed));
        }
        if k > 0 {
            unwrap_first(&mut b);
        }
        reg.passes += r.passes;
        reg.faces += r.faces;
        reg.edges += r.edges;
        n += 1;
        acc = b;
    }
    Ok(Patterned { brep: acc, instances: n, regularised: reg })
}
