// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Vug — shared-core (the face core) — the pull's operation (VUGFACECUT, LEDGER SR1343, plan lane F arc F3):
//! which body a profile drawn on a face belongs to, and whether its pull cuts into it, joins to it or makes a new body.
//! Holds no geometry: the face side of a sample is brep_core's own `point_in_solid`, the bodies are doc_core's
//! `Replay::bodies` (journal.rs `live_bodies`), the combine itself is written as doc_core's `Stmt::Combined` and built
//! by doc_core's replay (never a boolean of the face's own).
//!
//! THE RULE A PERSON SEES (the established modellers' default, recalled with no network: Fusion 360's Extrude cuts when
//! the profile lies on a body's face and is dragged into it, joins when dragged away, makes a new body when the sketch
//! touches no body; SketchUp's Push/Pull cuts when pushed into the solid):
//! 1. a profile on a body's face pulled INTO that body: cut (`as=cut into=<body>`);
//! 2. pulled AWAY from it: join (`as=join into=<body>`);
//! 3. a profile on no body (a sketch plane that is no body's face, or a profile beside every body): a new body;
//! 4. a profile on the faces of two or more bodies: a new body, and the pull says `on <n> bodies`;
//! 5. a profile only partly on the face: cut / join of the overlap (brep_core combines what overlaps);
//! 6. a body behind the one the profile is drawn on (a second body the pull passes into) is not touched: `into=` names
//!    the one body the profile is on.
//! `o` while pulling cycles new -> join -> cut -> common -> new (a profile on no body or on several: only new, the
//! refusal named).
//!
//! THE TEST ([`touch`]): body B is touched when (i) one of its PLANAR faces is coplanar with the sketch plane under the
//! one Tol (`|n x z| <= tol.ang`, `|(o - p) . n| <= tol.lin`) and (ii) at least one sample of the profile lies over B's
//! material on exactly one side: `point_in_solid` a [`probe_step`] above and below the plane gives Inside / Outside.
//! The samples are the profile's area centroid and the points c + k (v - c) for k in 1/4, 1/2, 3/4, 0.95 and v each
//! vertex of its outer loop (arcs at 64 per turn), kept only inside the profile. A body whose samples disagree on the
//! side is not touched. Nothing here reads an axis: the test is the same in any rigid frame.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use brep_core::{Brep, Frame, Surface, Vec3, Where};
use doc_core::BodyOut;
use geom_core::Tol;
use sketch_core::{Profile, Vec2};

/// The operation a pull writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PullOp {
    /// A new body (the bare extrude, today's pull).
    New,
    /// `as=join`: brep_core's union into the body.
    Join,
    /// `as=cut`: brep_core's difference from the body.
    Cut,
    /// `as=common`: brep_core's intersection with the body.
    Common,
}

impl PullOp {
    /// The override's cycle: new -> join -> cut -> common -> new.
    pub fn next(self) -> PullOp {
        match self {
            PullOp::New => PullOp::Join,
            PullOp::Join => PullOp::Cut,
            PullOp::Cut => PullOp::Common,
            PullOp::Common => PullOp::New,
        }
    }

    /// The document's `as=` word (`new` is never written).
    pub fn word(self) -> &'static str {
        match self {
            PullOp::New => "new",
            PullOp::Join => "join",
            PullOp::Cut => "cut",
            PullOp::Common => "common",
        }
    }

    /// brep_core's operation (None for a new body).
    pub fn op(self) -> Option<brep_core::Op> {
        match self {
            PullOp::New => None,
            PullOp::Join => Some(brep_core::Op::Union),
            PullOp::Cut => Some(brep_core::Op::Difference),
            PullOp::Common => Some(brep_core::Op::Intersection),
        }
    }
}

/// The body a profile is drawn on: its id (`BodyOut::id`, what `into=` names), the side of the sketch plane its
/// material is on (+1 along the sketch normal, -1 against it), and how far it reaches on that side from the plane (mm).
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub body: String,
    pub side: f64,
    pub far: f64,
}

/// What a profile touches.
#[derive(Clone, Debug, PartialEq)]
pub enum Touch {
    /// No body (rule 3).
    Free,
    /// Exactly one body (rules 1, 2, 5, 6).
    On(Target),
    /// Two or more bodies (rule 4): how many.
    Many(usize),
}

/// The step a face-side probe takes off the sketch plane: 100 x the linear Tol (named once, BP-vug-2).
pub fn probe_step(tol: Tol) -> f64 {
    100.0 * tol.lin
}

/// The sample points of a profile (sketch coordinates): its outer loop's area centroid and the points a quarter, half,
/// three quarters and 0.95 of the way from it to each outer vertex, each kept only inside the profile (inside the outer
/// loop, outside every hole).
pub fn samples(p: &Profile) -> Vec<Vec2> {
    let outer = crate::sketch::polygon(&p.outer);
    let holes: Vec<Vec<Vec2>> = p.holes.iter().map(crate::sketch::polygon).collect();
    let c = crate::sketch::centroid(&outer);
    let within = |q: Vec2| crate::sketch::inside(&outer, q) && !holes.iter().any(|h| crate::sketch::inside(h, q));
    let mut out = Vec::new();
    if within(c) {
        out.push(c);
    }
    for v in &outer {
        for k in [0.25, 0.5, 0.75, 0.95] {
            let q = Vec2::new(c.x + k * (v.x - c.x), c.y + k * (v.y - c.y));
            if within(q) {
                out.push(q);
            }
        }
    }
    out
}

/// A planar face of `b` lies in the sketch plane under `tol` (either orientation).
fn coplanar(b: &Brep, plane: &Frame, tol: Tol) -> bool {
    b.faces.iter().any(|f| match f.surface {
        Surface::Plane { f: pf } => pf.z.cross(plane.z).mag() <= tol.ang && (plane.o - pf.o).dot(pf.z).abs() <= tol.lin,
        _ => false,
    })
}

/// How far `b` reaches from the plane on `side` (the max over its vertices of `side (v - o) . z`).
fn far(b: &Brep, plane: &Frame, side: f64) -> f64 {
    b.vertices.iter().map(|v| side * (v.p - plane.o).dot(plane.z)).fold(0.0, f64::max)
}

/// The material side of `b` at world point `w` on the plane: +1 / -1, None when the two probes do not straddle it.
fn side_at(b: &Brep, w: Vec3, z: Vec3, s: f64, tol: Tol) -> Option<f64> {
    let up = brep_core::point_in_solid(b, w + z * s, tol).ok()?;
    let dn = brep_core::point_in_solid(b, w - z * s, tol).ok()?;
    match (up, dn) {
        (Where::Inside, Where::Outside) => Some(1.0),
        (Where::Outside, Where::Inside) => Some(-1.0),
        _ => None,
    }
}

/// THE test (the module's rule): which of `bodies` the profile drawn on `plane` lies on.
pub fn touch(bodies: &[BodyOut], plane: &Frame, profile: &Profile, tol: Tol) -> Touch {
    let pts = samples(profile);
    let s = probe_step(tol);
    let mut on: Vec<Target> = Vec::new();
    for b in bodies {
        if !coplanar(&b.brep, plane, tol) {
            continue;
        }
        let mut side: Option<f64> = None;
        let mut agree = true;
        for q in &pts {
            let Some(sd) = side_at(&b.brep, plane.at(q.x, q.y, 0.0), plane.z, s, tol) else { continue };
            match side {
                Some(x) if x != sd => {
                    agree = false;
                    break;
                }
                _ => side = Some(sd),
            }
        }
        if let (Some(sd), true) = (side, agree) {
            on.push(Target { body: b.id.clone(), side: sd, far: far(&b.brep, plane, sd) });
        }
    }
    match on.len() {
        0 => Touch::Free,
        1 => Touch::On(on.remove(0)),
        n => Touch::Many(n),
    }
}

/// A pull's operation while it is open: what its profile touches, the person's override (`o`), the last refusal of its
/// candidate document (shown at the pull).
#[derive(Clone, Debug, PartialEq)]
pub struct Combine {
    pub touch: Touch,
    pub chosen: Option<PullOp>,
    pub refused: Option<String>,
}

impl Combine {
    pub fn new(touch: Touch) -> Combine {
        Combine { touch, chosen: None, refused: None }
    }

    /// The body it combines into (None on no body or several).
    pub fn target(&self) -> Option<&Target> {
        match &self.touch {
            Touch::On(t) => Some(t),
            _ => None,
        }
    }

    /// The operation at signed pull distance `d` (along the sketch normal): the override, else the rule (into the
    /// body's material: cut; away: join; on no body or several, or no distance: new).
    pub fn op(&self, d: f64) -> PullOp {
        if let Some(c) = self.chosen {
            return c;
        }
        match &self.touch {
            Touch::On(t) if d * t.side > 0.0 => PullOp::Cut,
            Touch::On(_) if d != 0.0 => PullOp::Join,
            _ => PullOp::New,
        }
    }

    /// `o`: the next operation after the one shown at `d`; refused by name on no body (`no body under the profile`) or
    /// on several (`on <n> bodies`), nothing changed.
    pub fn cycle(&mut self, d: f64) -> Result<PullOp, String> {
        match &self.touch {
            Touch::Free => Err(String::from("no body under the profile")),
            Touch::Many(n) => Err(format!("on {n} bodies")),
            Touch::On(_) => {
                let next = self.op(d).next();
                self.chosen = Some(next);
                Ok(next)
            }
        }
    }

    /// The length written for signed distance `d` and whether it is THROUGH: a cut into the body's material at least
    /// its far extent less `tol.lin` deep is through, written as exactly the far extent (a deeper pull never writes a
    /// tool longer than the body); every other pull writes `|d|`.
    pub fn depth(&self, d: f64, tol: Tol) -> (f64, bool) {
        match (self.op(d), self.target()) {
            (PullOp::Cut, Some(t)) if d * t.side > 0.0 && d.abs() >= t.far - tol.lin => (t.far, true),
            _ => (d.abs(), false),
        }
    }

    /// What the pull says beside its length: `cut into plate 4`, `cut through into plate`, `join into plate 6`, `new 5`,
    /// `on 2 bodies new 5` (lower case: the raster's text road upper-cases it with the rest).
    pub fn label(&self, d: f64, tol: Tol) -> String {
        let op = self.op(d);
        let (len, through) = self.depth(d, tol);
        let n = crate::sketch::fmt_value(len);
        let head = match &self.touch {
            Touch::Many(k) => format!("on {k} bodies "),
            _ => String::new(),
        };
        match (op, self.target()) {
            (PullOp::New, _) | (_, None) => format!("{head}new {n}"),
            (_, Some(t)) if through => format!("{} through into {}", op.word(), t.body),
            (_, Some(t)) => format!("{} into {} {n}", op.word(), t.body),
        }
    }
}
