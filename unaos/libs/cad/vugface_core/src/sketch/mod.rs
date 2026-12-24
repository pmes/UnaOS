// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Vug — shared-core (the face core; moved from vessels/vug-view by VUGFACECORE2, SR1327) — the sketch face (VUGFACE2, LEDGER SR485): input
//! to sketch_core entities and constraints on a plane, the inference, the glyphs; holds no geometry (the Sketch is sketch_core's).
//!
//! "A sketch should feel like drawing" (docs/dev/USERLAND/VUG.md §3.2, §4.1 item 7). A sketch opens on the planar
//! body face under the cursor, else on the world plane (XY / XZ / YZ) most facing the camera, with a fixed origin
//! point to snap to. One key per tool — `l` line, `c` circle, `a` arc, `p` point (inside a sketch; outside, `p` stays
//! the next preset), Esc back to select — and the cursor is the tool: a bare left press places, a drag moves the
//! entity live through `sketch_core::drag`, a release applies what was inferred on hover (a point within 8 px:
//! Coincident; a line's midpoint: Midpoint; a line within 3° of the plane's x / y: Horizontal / Vertical; a line
//! touching a circle within 8 px: TangentLineCircle; a circle's rim on a point: PointOnCircle) as sketch_core
//! Constraints, then solves. A refused solve removes exactly the constraints just inferred and names the refusal; a
//! redundant one is removed (inference never silently over-defines). Every solve re-reads `dof` and `profiles`; the
//! profiles are tinted, the constraints drawn as glyphs, the dof in the corner. `e` pulls the profile under the cursor
//! along the plane normal (extrude.rs), a click commits it.
//!
//! VUGFACEDIMENSION (LEDGER SR494): `d` is the dimension tool — a line gives its length, two points their distance, a
//! point and a line their distance, two lines their angle, a circle its diameter and an arc its radius (`d` again
//! toggles, the SolidWorks / Onshape defaults); the dimension is placed at the cursor and editable at once: the typed
//! value becomes the sketch_core Constraint on Enter, a refusal rolls back exactly that one and shows its name at the
//! dimension. A pull takes a typed distance the same way (type-to-override, Enter commits).
//!
//! The plane hit: the view's camera widened to f64 (`View::ray_f64`), geom_core's `line_plane`, the frame's local
//! coordinates; `to_screen` is the exact inverse (`View::project_f64`).

use crate::extrude::{self, Body, Pull};
use crate::model::Model;
use crate::raster::{self, Frame as Raster, rgba};
use crate::view::{Action, Button, CLICK_PX, Face, View};
use brep_core::Frame;
use sketch_core::{Constraint, ConstraintId, Entity, EntityId, Loop, PointRef, Profile, Sketch, Tol, Vec2};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use core::f64::consts::{FRAC_PI_2, TAU};

// VUGFACE-FILE-CAP SR1513: the sketch in files by what each part is; every item reachable as before.
mod dimension;
mod field;
mod photo;
pub use dimension::*;
pub use field::*;

/// The snap radius, surface pixels.
pub const SNAP_PX: f64 = 8.0;
/// A line within this many degrees of the plane's x (y) axis is inferred Horizontal (Vertical).
pub const HV_DEG: f64 = 3.0;

/// Sketch ink: `text.primary`, dark; the selection and the live gesture in the accent; the profile tint moss; glyphs
/// in the warning ochre; the dof label red while a refusal stands.
pub const INK: u32 = palette_core::TEXT_PRIMARY.1;
pub const ACTIVE: u32 = palette_core::ACCENTS[0];
pub const TINT: u32 = palette_core::ACCENTS[2];
pub const GLYPH: u32 = palette_core::ACCENTS[3];
pub const REFUSED: u32 = palette_core::STATUS_CRITICAL;

/// The tools; one key each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Select,
    Line,
    Circle,
    Arc,
    Point,
    // VUGFACEDIMENSION (SR494): the dimension tool (`d`).
    Dimension,
}

/// What a cursor snapped to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Snap {
    Point(EntityId),
    Midpoint(EntityId),
}

/// A constraint mark drawn in the raster.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Horizontal,
    Vertical,
    Equal,
    Perpendicular,
    Tangent,
    Midpoint,
    Coincident,
}

impl Mark {
    /// The glyph raster's bitmap font draws for the mark.
    pub fn ch(self) -> char {
        match self {
            Mark::Horizontal => 'H',
            Mark::Vertical => 'V',
            Mark::Equal => '=',
            Mark::Perpendicular => '⟂',
            Mark::Tangent => 'T',
            Mark::Midpoint => 'M',
            Mark::Coincident => 'o',
        }
    }
}

/// A mark at a surface position.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glyph {
    pub at: (f32, f32),
    pub mark: Mark,
}

/// The cursor on the plane and what would be inferred there (shown before the release applies it).
#[derive(Clone, Debug, PartialEq)]
pub struct Hover {
    pub at: Vec2,
    pub screen: (f64, f64),
    pub snap: Option<Snap>,
    pub marks: Vec<Mark>,
}

/// A press in progress.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Gesture {
    /// A placing tool's press before it moved `CLICK_PX`: nothing is created yet (lazy: a bare click creates nothing).
    Armed { tool: Tool, start: Vec2, snap: Option<Snap>, screen: (f64, f64) },
    /// A line from `a` (placed) to `b` (dragged).
    Line { a: EntityId, b: EntityId, line: EntityId, snap_a: Option<Snap> },
    /// VUGSKETCHERASE (SR495): a circle's rim being dragged; the circle exists and grows live through
    /// `Sketch::set_radius` (its constraints are inferred on release).
    Circle { centre: EntityId, circle: EntityId, snap_c: Option<Snap> },
    /// An arc's start being dragged (radius and start angle).
    ArcStart { arc: EntityId, centre: EntityId, snap_c: Option<Snap> },
    /// An arc's end following the cursor on its circle until a click.
    ArcEnd { arc: EntityId },
    /// A placed point being dragged.
    Point { p: EntityId },
    /// Select: a sketch point dragged.
    Move { p: EntityId },
}

/// One sketch on one plane.
#[derive(Clone, Debug)]
pub struct SketchFace {
    pub sketch: Sketch,
    pub plane: Frame,
    pub tool: Tool,
    pub hover: Option<Hover>,
    pub selection: Option<EntityId>,
    pub gesture: Option<Gesture>,
    /// sketch_core's `profiles` after the last solve.
    pub profiles: Vec<Profile>,
    /// sketch_core's `dof` count after the last solve.
    pub dof: usize,
    /// The fixed origin point.
    pub origin: EntityId,
    /// One past the highest constraint id this face has added (the glyph walk's bound).
    pub issued: u32, // VUGFACETREE (SR513): the journal walks ConstraintId 0..issued
    // VUGFACEDIMENSION (SR494): the placed dimensions, the one being edited, a first point waiting for its second.
    pub dims: Vec<Dimension>,
    pub edit: Option<DimEdit>,
    pub pick: Option<PointRef>,
    /// DEBUG-NAMES (SR1758): the constraints the last refused one could not hold together with; empty after any other end.
    pub clash: Vec<ConstraintId>,
}

/// The design the view carries: the open sketch, the body, the pull in progress, the last refusal (named).
#[derive(Clone, Debug, Default)]
pub struct Design {
    pub face: Option<SketchFace>,
    pub body: Option<Body>,
    pub pull: Option<Pull>,
    pub refusal: Option<String>,
    // VUGFACEDIMENSION (SR494): the pull's typed distance (empty: the cursor drives it).
    pub pull_text: String,
    // VUGFACETREE (SR513): the document, its snapshots and the tree panel (journal.rs).
    pub journal: crate::journal::Journal,
    /// VUGFACECUT (SR1343): the open pull's operation (cut.rs): what its profile touches, the person's override, the
    /// last refusal of its candidate document; read only while `pull` is Some.
    pub combine: Option<crate::cut::Combine>,
    /// MODEL-KEYS (SR1649): the outline `v` keeps while its path is drawn (sweep.rs).
    pub outline: Option<crate::sweep::Outline>,
}

/// The three world planes as right-handed sketch frames: XY (normal +Z), XZ (the front plane, normal -Y), YZ (the
/// right plane, normal +X).
pub fn world_planes() -> [(&'static str, Frame); 3] {
    let v = |x: f64, y: f64, z: f64| geom_core::Vec3::new(x, y, z);
    let o = v(0.0, 0.0, 0.0);
    [
        ("XY", Frame { o, x: v(1.0, 0.0, 0.0), y: v(0.0, 1.0, 0.0), z: v(0.0, 0.0, 1.0) }),
        ("XZ", Frame { o, x: v(1.0, 0.0, 0.0), y: v(0.0, 0.0, 1.0), z: v(0.0, -1.0, 0.0) }),
        ("YZ", Frame { o, x: v(0.0, 1.0, 0.0), y: v(0.0, 0.0, 1.0), z: v(1.0, 0.0, 0.0) }),
    ]
}

fn sub(a: Vec2, b: Vec2) -> Vec2 {
    Vec2::new(a.x - b.x, a.y - b.y)
}

fn len(a: Vec2) -> f64 {
    libm::hypot(a.x, a.y)
}

fn snap_constraint(p: EntityId, s: Snap) -> Constraint {
    match s {
        Snap::Point(q) => Constraint::Coincident(PointRef::Point(p), PointRef::Point(q)),
        Snap::Midpoint(l) => Constraint::Midpoint(PointRef::Point(p), l),
    }
}

fn snap_mark(s: Snap) -> Mark {
    match s {
        Snap::Point(_) => Mark::Coincident,
        Snap::Midpoint(_) => Mark::Midpoint,
    }
}

/// A loop as a polygon in sketch coordinates (an arc sampled at 64 per turn).
pub(crate) fn polygon(l: &Loop) -> Vec<Vec2> {
    let mut out = Vec::new();
    for e in &l.edges {
        match e {
            sketch_core::Edge::Line { from, .. } => out.push(*from),
            sketch_core::Edge::Arc { arc, .. } => {
                let k = libm::ceil((arc.sweep.abs() / TAU) * 64.0).max(1.0) as usize;
                for i in 0..k {
                    let t = arc.start + arc.sweep * i as f64 / k as f64;
                    out.push(Vec2::new(arc.centre.x + arc.radius * libm::cos(t), arc.centre.y + arc.radius * libm::sin(t)));
                }
            }
        }
    }
    out
}

pub(crate) fn inside(poly: &[Vec2], p: Vec2) -> bool {
    let n = poly.len();
    let mut c = false;
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) {
            c = !c;
        }
    }
    c
}

/// The area centroid of a polygon (its vertex mean when the area vanishes).
pub(crate) fn centroid(poly: &[Vec2]) -> Vec2 {
    let n = poly.len();
    let (mut a, mut cx, mut cy) = (0.0, 0.0, 0.0);
    for i in 0..n {
        let (p, q) = (poly[i], poly[(i + 1) % n]);
        let w = p.x * q.y - q.x * p.y;
        a += w;
        cx += (p.x + q.x) * w;
        cy += (p.y + q.y) * w;
    }
    if a.abs() > 1e-300 {
        Vec2::new(cx / (3.0 * a), cy / (3.0 * a))
    } else {
        let k = n.max(1) as f64;
        Vec2::new(poly.iter().map(|p| p.x).sum::<f64>() / k, poly.iter().map(|p| p.y).sum::<f64>() / k)
    }
}

impl SketchFace {
    /// A sketch on `plane` with its origin point fixed at (0, 0).
    pub fn new(plane: Frame) -> SketchFace {
        let mut sketch = Sketch::new();
        let origin = sketch.add_point(0.0, 0.0);
        let fix = sketch.add(Constraint::Fix(PointRef::Point(origin), Vec2::new(0.0, 0.0)));
        let issued = fix.map(|id| id.0 + 1).unwrap_or(0);
        let mut f = SketchFace {
            sketch,
            plane,
            tool: Tool::Select,
            hover: None,
            selection: None,
            gesture: None,
            profiles: Vec::new(),
            dof: 0,
            origin,
            issued,
            // VUGFACEDIMENSION (SR494)
            dims: Vec::new(),
            edit: None,
            pick: None,
            clash: Vec::new(),
        };
        f.settle();
        f
    }

    /// Re-read sketch_core's dof and profiles (after every solve or drag).
    pub fn settle(&mut self) {
        self.dof = sketch_core::dof(&self.sketch).count;
        self.profiles = sketch_core::profiles(&self.sketch, Tol::DEFAULT);
    }

    /// sketch_core's `solve`, then `settle` (a script that adds a constraint by hand calls this).
    pub fn solve(&mut self) -> Result<sketch_core::Solved, sketch_core::Refusal> {
        let r = sketch_core::solve(&mut self.sketch, Tol::DEFAULT);
        self.settle();
        r
    }

    /// Add the inferred constraints and solve: a refusal removes exactly these again (the geometry stays as drawn)
    /// and is returned by name; a redundant one among them is removed.
    fn apply(&mut self, cs: Vec<Constraint>) -> Result<(), String> {
        self.apply_as(cs, false).map(|_| ())
    }

    /// VUGFACEDIMENSION (SR494): `apply`'s one road, returning the ids kept. With `refuse_redundant` (a typed
    /// dimension) a redundant one among the added is a refusal like a conflict: exactly the added ids are removed
    /// again and the refusal is returned as a sentence; without it (inference) the redundant ones are dropped.
    fn apply_as(&mut self, cs: Vec<Constraint>, refuse_redundant: bool) -> Result<Vec<ConstraintId>, String> {
        self.clash.clear();
        let mut ids: Vec<ConstraintId> = Vec::new();
        for c in cs {
            if let Ok(id) = self.sketch.add(c) {
                self.issued = self.issued.max(id.0 + 1);
                ids.push(id);
            }
        }
        let solved = match sketch_core::solve(&mut self.sketch, Tol::DEFAULT) {
            Ok(s) => {
                let red: Vec<ConstraintId> = s.redundant.iter().copied().filter(|id| ids.contains(id)).collect();
                if refuse_redundant && !red.is_empty() { Err(sketch_core::Refusal::Redundant(red)) } else { Ok(red) }
            }
            Err(e) => Err(e),
        };
        let out = match solved {
            Ok(red) => {
                for id in &red {
                    self.sketch.remove(*id);
                }
                Ok(ids.into_iter().filter(|id| !red.contains(id)).collect())
            }
            Err(e) => {
                for id in ids.iter().rev() {
                    self.sketch.remove(*id);
                }
                let _ = sketch_core::solve(&mut self.sketch, Tol::DEFAULT);
                if let sketch_core::Refusal::Conflicting(with) = &e {
                    self.clash = with.iter().copied().filter(|id| !ids.contains(id)).collect();
                }
                Err(crate::words::sketch(&e))
            }
        };
        self.settle();
        out
    }

    /// sketch_core's `drag`; false (and nothing moved) when it refuses.
    fn drag_to(&mut self, p: PointRef, to: Vec2) -> bool {
        let ok = sketch_core::drag(&mut self.sketch, p, to, Tol::DEFAULT).is_ok();
        if ok {
            self.settle();
        }
        ok
    }

    fn world(&self, q: Vec2) -> [f64; 3] {
        let w = self.plane.at(q.x, q.y, 0.0);
        [w.x, w.y, w.z]
    }

    /// The sketch point under surface point (x, y): the f64 cursor ray on the plane (`None` parallel, in-plane or
    /// behind the eye).
    pub fn unproject<X: Face>(&self, view: &View<X>, x: f64, y: f64) -> Option<Vec2> {
        let (o, d) = view.ray_f64(x, y);
        let g = |a: [f64; 3]| geom_core::Vec3::new(a[0], a[1], a[2]);
        let line = geom_core::Line::new(g(o), g(d)).ok()?;
        let plane = geom_core::Plane::from_point_normal(self.plane.o, self.plane.z).ok()?;
        match geom_core::line_plane(&line, &plane, geom_core::Tol::DEFAULT) {
            geom_core::LinePlane::Point { p, t } if t > 0.0 => {
                let (a, b, _) = self.plane.local(p);
                Some(Vec2::new(a, b))
            }
            _ => None,
        }
    }

    /// Where a sketch point lands on the surface (the exact inverse of `unproject`).
    pub fn to_screen<X: Face>(&self, view: &View<X>, q: Vec2) -> Option<(f64, f64)> {
        view.project_f64(self.world(q))
    }

    fn px_dist<X: Face>(&self, view: &View<X>, q: Vec2, x: f64, y: f64) -> Option<f64> {
        self.to_screen(view, q).map(|(sx, sy)| libm::hypot(sx - x, sy - y))
    }

    /// Millimetres per surface pixel on the plane at (x, y) (1 when the plane is not hit there).
    fn mm_per_px<X: Face>(&self, view: &View<X>, x: f64, y: f64) -> f64 {
        match (self.unproject(view, x, y), self.unproject(view, x + 1.0, y)) {
            (Some(a), Some(b)) if len(sub(b, a)) > 0.0 => len(sub(b, a)),
            _ => 1.0,
        }
    }

    /// The nearest sketch point within `SNAP_PX` of (x, y) (ties: the lower id), else (with `midpoints`) the nearest
    /// line midpoint; entities in `skip` (and lines with an end in it) are not candidates.
    pub fn snap_at<X: Face>(&self, view: &View<X>, x: f64, y: f64, skip: &[EntityId], midpoints: bool) -> Option<(Snap, Vec2)> {
        let mut best: Option<(f64, Snap, Vec2)> = None;
        for pass in 0..2 {
            if pass == 1 && (best.is_some() || !midpoints) {
                break;
            }
            for (i, e) in self.sketch.entities().iter().enumerate() {
                let id = EntityId(i as u32);
                if skip.contains(&id) {
                    continue;
                }
                let cand = match (pass, *e) {
                    (0, Entity::Point { .. }) => self.sketch.point(PointRef::Point(id)).map(|p| (Snap::Point(id), p)),
                    (1, Entity::Line { a, b }) if !skip.contains(&a) && !skip.contains(&b) => {
                        match (self.sketch.point(PointRef::Point(a)), self.sketch.point(PointRef::Point(b))) {
                            (Some(p), Some(q)) => Some((Snap::Midpoint(id), Vec2::new(0.5 * (p.x + q.x), 0.5 * (p.y + q.y)))),
                            _ => None,
                        }
                    }
                    _ => None,
                };
                let Some((s, p)) = cand else { continue };
                let Some(d) = self.px_dist(view, p, x, y) else { continue };
                if d <= SNAP_PX && best.map_or(true, |(d0, _, _)| d < d0) {
                    best = Some((d, s, p));
                }
            }
        }
        best.map(|(_, s, p)| (s, p))
    }

    /// What a line from `a` to `b` infers by its direction and its contact with the circles: Horizontal / Vertical
    /// within `HV_DEG`, and the first circle or arc it touches within `SNAP_PX` (TangentLineCircle).
    fn line_marks<X: Face>(&self, view: &View<X>, x: f64, y: f64, line: EntityId, a: EntityId, b: EntityId) -> Vec<(Mark, Constraint)> {
        let mut out = Vec::new();
        let (Some(p), Some(q)) = (self.sketch.point(PointRef::Point(a)), self.sketch.point(PointRef::Point(b))) else { return out };
        let d = sub(q, p);
        let l = len(d);
        if !(l > Tol::DEFAULT.lin) {
            return out;
        }
        let ang = libm::atan2(d.y.abs(), d.x.abs()).to_degrees();
        if ang <= HV_DEG {
            out.push((Mark::Horizontal, Constraint::Horizontal(line)));
        } else if ang >= 90.0 - HV_DEG {
            out.push((Mark::Vertical, Constraint::Vertical(line)));
        }
        let reach = SNAP_PX * self.mm_per_px(view, x, y);
        for (i, e) in self.sketch.entities().iter().enumerate() {
            let id = EntityId(i as u32);
            if !matches!(e, Entity::Circle { .. } | Entity::Arc { .. }) {
                continue;
            }
            let (Some(c), Some(r)) = (self.sketch.point(PointRef::Centre(id)), self.sketch.radius(id)) else { continue };
            let dist = (d.x * (c.y - p.y) - d.y * (c.x - p.x)).abs() / l;
            if (dist - r).abs() <= reach {
                out.push((Mark::Tangent, Constraint::TangentLineCircle(line, id)));
                break;
            }
        }
        out
    }

    /// The glyphs: each constraint's mark at its entity, then the hover's candidates beside the cursor.
    pub fn glyphs<X: Face>(&self, view: &View<X>) -> Vec<Glyph> {
        let mut out = Vec::new();
        let scr = |q: Option<Vec2>| q.and_then(|q| self.to_screen(view, q)).map(|(x, y)| (x as f32, y as f32));
        let mid = |l: EntityId| match self.sketch.entity(l) {
            Some(Entity::Line { a, b }) => match (self.sketch.point(PointRef::Point(*a)), self.sketch.point(PointRef::Point(*b))) {
                (Some(p), Some(q)) => Some(Vec2::new(0.5 * (p.x + q.x), 0.5 * (p.y + q.y))),
                _ => None,
            },
            _ => None,
        };
        for i in 0..self.issued {
            let Some(c) = self.sketch.constraint(ConstraintId(i)) else { continue };
            let (at, mark) = match *c {
                Constraint::Horizontal(l) => (scr(mid(l)), Mark::Horizontal),
                Constraint::Vertical(l) => (scr(mid(l)), Mark::Vertical),
                Constraint::EqualLength(l, _) => (scr(mid(l)), Mark::Equal),
                Constraint::EqualRadius(c, _) => (scr(self.sketch.point(PointRef::Centre(c))), Mark::Equal),
                Constraint::Perpendicular(l, _) => (scr(mid(l)), Mark::Perpendicular),
                Constraint::TangentLineCircle(l, _) => (scr(mid(l)).map(|(x, y)| (x, y + 10.0)), Mark::Tangent),
                Constraint::Midpoint(p, _) => (scr(self.sketch.point(p)), Mark::Midpoint),
                Constraint::Coincident(p, _) | Constraint::PointOnCircle(p, _) => (scr(self.sketch.point(p)), Mark::Coincident),
                _ => continue,
            };
            if let Some((x, y)) = at {
                out.push(Glyph { at: (x + 5.0, y - 14.0), mark });
            }
        }
        if let Some(h) = &self.hover {
            for (k, m) in h.marks.iter().enumerate() {
                out.push(Glyph { at: (h.screen.0 as f32 + 12.0 + 9.0 * k as f32, h.screen.1 as f32 + 8.0), mark: *m });
            }
        }
        out
    }

    /// The hover at (x, y) for a gesture-free placing tool: the snap and its mark.
    /// The profile under the cursor, else the largest (what `e` pulls and `v` sweeps); None with none closed.
    pub(crate) fn profile_at<X: Face>(&self, view: &View<X>) -> Option<Profile> {
        let q = self.unproject(view, view.cursor.0, view.cursor.1);
        let holds = |p: &Profile| q.is_some_and(|q| inside(&polygon(&p.outer), q) && !p.holes.iter().any(|h| inside(&polygon(h), q)));
        let big = || {
            let mut best = 0;
            for (i, p) in self.profiles.iter().enumerate() {
                if p.outer.area.abs() > self.profiles[best].outer.area.abs() {
                    best = i;
                }
            }
            best
        };
        self.profiles.get(self.profiles.iter().position(holds).unwrap_or_else(big)).cloned()
    }

    fn hover_at<X: Face>(&self, view: &View<X>, x: f64, y: f64, q: Vec2) -> Hover {
        let snap = self.snap_at(view, x, y, &[], true);
        Hover { at: snap.map_or(q, |(_, p)| p), screen: (x, y), snap: snap.map(|(s, _)| s), marks: snap.map(|(s, _)| snap_mark(s)).into_iter().collect() }
    }
}

impl Design {
    /// The model the view draws and picks in place of the opened one: the pull's preview, else the body.
    pub fn shown(&self) -> Option<Arc<Model>> {
        self.pull.as_ref().and_then(|p| p.preview.as_ref()).or(self.body.as_ref()).map(|b| b.model.clone())
    }

    fn note(&mut self, r: Result<(), String>) {
        match r {
            Ok(()) => self.refusal = None,
            Err(e) => {
                self.refusal = Some(e);
            }
        }
    }

    /// The plane a new sketch opens on: the planar body face under the cursor, else the world plane most facing the
    /// camera. `model` is the shown model (the body's when there is one), so a pick's triangle indexes `face_of`.
    fn plane_at<X: Face>(&self, view: &View<X>, model: &Model) -> Frame {
        if let Some(body) = &self.body {
            let (x, y) = view.cursor;
            if let Some(f) = view.hit(model, x, y).and_then(|(_, tri)| body.face_frame(tri)) {
                return f;
            }
        }
        let f = view.camera.basis().2;
        let fw = [f.x as f64, f.y as f64, f.z as f64];
        let face = |fr: &Frame| (fw[0] * fr.z.x + fw[1] * fr.z.y + fw[2] * fr.z.z).abs();
        let planes = world_planes();
        let mut best = planes[0].1;
        for (_, p) in planes.iter().skip(1) {
            if face(p) > face(&best) {
                best = *p;
            }
        }
        best
    }

    fn key<X: Face>(&mut self, view: &View<X>, model: &Model, k: &str) -> Option<bool> {
        if let Some(r) = self.typed_key(k) { return Some(r); } // VUGFACEDIMENSION (SR494): an open edit / pull takes its keys first
        let tool = match k {
            _ if FieldKey::of(k) == Some(FieldKey::Escape) && self.face.is_none() && self.outline.is_some() => return self.sweep_drop(), // MODEL-KEYS (SR1649)
            _ if FieldKey::of(k) == Some(FieldKey::Escape) => { // VUGFACEFIELDKEYSREST (SR605): the table's Escape
                if self.pull.take().is_some() {
                    self.combine = None; // VUGFACECUT (SR1343): the pull's operation goes with it
                    return Some(true);
                }
                let face = self.face.as_mut()?;
                if face.tool != Tool::Select || face.gesture.is_some() {
                    face.tool = Tool::Select;
                    face.gesture = None;
                    face.hover = None;
                } else {
                    face.selection = None;
                }
                return Some(true);
            }
            "e" | "E" => return self.start_pull(view),
            "v" | "V" => return self.sweep_key(view), // MODEL-KEYS (SR1649)
            // VUGSKETCHERASE (SR495): Delete / Backspace removes the entity under the cursor.
            _ if matches!(FieldKey::of(k), Some(FieldKey::Backspace | FieldKey::Delete)) => return self.erase_at(view), // VUGFACEFIELDKEYSREST (SR605): the table's names (VUGFACE-KEYNAMES SR1467: the edge names the Cocoa and one-char forms)
            "l" | "L" => Tool::Line,
            "c" | "C" => Tool::Circle,
            "a" | "A" => Tool::Arc,
            // Outside a sketch `p` stays the next preset (the view's key).
            "p" | "P" if self.face.is_some() => Tool::Point,
            "d" | "D" if self.face.is_some() => Tool::Dimension, // VUGFACEDIMENSION (SR494)
            _ => return None,
        };
        if self.face.is_none() {
            self.face = Some(SketchFace::new(self.plane_at(view, model)));
        }
        let face = self.face.as_mut()?;
        face.tool = tool;
        face.gesture = None;
        face.hover = None;
        face.pick = None; // VUGFACEDIMENSION (SR494)
        Some(true)
    }

    /// `e`: pull the profile under the cursor (else the largest) along the plane's normal.
    fn start_pull<X: Face>(&mut self, view: &View<X>) -> Option<bool> {
        let face = self.face.as_ref()?;
        let Some(profile) = face.profile_at(view) else { return Some(false) };
        let (x, y) = view.cursor;
        let c = centroid(&polygon(&profile.outer));
        let centroid = face.world(c);
        // VUGFACECUT (SR1343): THE rule (cut.rs `touch`) over the document's bodies decides the pull's operation.
        let bodies = crate::journal::live_bodies(&self.journal.doc, &self.journal.faults, None);
        self.combine = Some(crate::cut::Combine::new(crate::cut::touch(&bodies, &face.plane, &profile, self.journal.doc.tol)));
        self.pull = Some(Pull { profile, plane: face.plane, centroid, distance: 0.0, taper: None, start: (x, y), preview: None });
        self.pull_text.clear(); // VUGFACEDIMENSION (SR494)
        Some(true)
    }

    /// VUGSKETCHERASE (SR495): remove the entity under the cursor through `Sketch::remove_entity` (the cascade takes
    /// what is built on it and every constraint naming it), then solve. A point is picked first, else a line by its
    /// midpoint (a circle or arc goes with its centre); the origin is the sketch's anchor and stays; nothing happens
    /// while a gesture is in progress.
    fn erase_at<X: Face>(&mut self, view: &View<X>) -> Option<bool> {
        let face = self.face.as_mut()?;
        if face.gesture.is_some() {
            return Some(false);
        }
        let (x, y) = view.cursor;
        let id = match face.snap_at(view, x, y, &[], true) {
            Some((Snap::Point(p), _)) => p,
            Some((Snap::Midpoint(l), _)) => l,
            None => return Some(false),
        };
        if id == face.origin {
            return Some(false);
        }
        let Ok(gone) = face.sketch.remove_entity(id) else { return Some(false) };
        if face.selection.is_some_and(|s| gone.entities.contains(&s)) {
            face.selection = None;
        }
        face.hover = None;
        let r = face.solve().map(|_| ()).map_err(|e| crate::words::sketch(&e));
        self.note(r);
        self.record_face(None); // VUGFACETREE (SR513): an erase commits; VUGFACEBODIES (SR1340): through the driven check
        Some(true)
    }

    /// The pull follows the cursor: the distance along the normal line through the centroid at the cursor ray's
    /// closest approach (screen dy times mm/px when the view looks along the normal), the preview rebuilt.
    fn pull_motion<X: Face>(&mut self, view: &View<X>, x: f64, y: f64) -> bool {
        // VUGFACEDIMENSION (SR494): a typed distance overrides the cursor.
        if !self.pull_text.is_empty() {
            return false;
        }
        let face_mm = self.face.as_ref().map(|f| f.mm_per_px(view, x, y));
        let Some(pull) = self.pull.as_mut() else { return false };
        let (o, d) = view.ray_f64(x, y);
        let dl = libm::sqrt(d[0] * d[0] + d[1] * d[1] + d[2] * d[2]);
        let d = d.map(|v| v / dl);
        let n = [pull.plane.z.x, pull.plane.z.y, pull.plane.z.z];
        let w = [o[0] - pull.centroid[0], o[1] - pull.centroid[1], o[2] - pull.centroid[2]];
        let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let (b, dd, e) = (dot(d, n), dot(d, w), dot(n, w));
        let denom = 1.0 - b * b;
        pull.distance = if denom > 1e-3 { (e - b * dd) / denom } else { -(y - pull.start.1) * face_mm.unwrap_or(1.0) };
        if let Some(c) = self.combine.as_ref() {
            // VUGFACECUT (SR1343): the through snap: a cut dragged past the far face stops at it.
            let (len, through) = c.depth(pull.distance, self.journal.doc.tol);
            if through {
                pull.distance = pull.distance.signum() * len;
            }
        }
        self.pull_preview();
        true
    }

    fn press<X: Face>(&mut self, view: &View<X>, button: Button, mods: u8, x: f64, y: f64) -> Option<bool> {
        if view.preset.resolve(button, mods) != Action::Pick {
            return None;
        }
        if self.pull.is_some() {
            // A click commits the pull (a pull that never left the plane is dropped).
            self.commit_pull();
            return Some(true);
        }
        let face = self.face.as_mut()?;
        let q = face.unproject(view, x, y)?;
        // VUGFACEDIMENSION (SR494): a click on a dimension's value re-opens it (the dimension and select tools).
        if matches!(face.tool, Tool::Select | Tool::Dimension) && face.reopen_at(view, x, y) {
            return Some(true);
        }
        match face.tool {
            Tool::Dimension => Some(face.dim_press(view, x, y, q)), // VUGFACEDIMENSION (SR494)
            Tool::Select => match face.snap_at(view, x, y, &[], false) {
                Some((Snap::Point(id), _)) => {
                    if let Some(n) = self.journal.driven_by(id) { // VUGFACEBODIES (SR1340): a driven point is edited in its row, never dragged
                        self.refusal = Some(n);
                        return Some(true);
                    }
                    face.selection = Some(id);
                    face.gesture = Some(Gesture::Move { p: id });
                    Some(true)
                }
                _ => {
                    face.selection = None;
                    None
                }
            },
            Tool::Arc if matches!(face.gesture, Some(Gesture::ArcEnd { .. })) => {
                face.gesture = None;
                face.hover = None;
                self.record_face(None); // VUGFACETREE (SR513): the arc's end click commits
                Some(true)
            }
            Tool::Point => {
                let at = face.snap_at(view, x, y, &[], true).map_or(q, |(_, p)| p);
                let p = face.sketch.add_point(at.x, at.y);
                face.gesture = Some(Gesture::Point { p });
                face.settle();
                Some(true)
            }
            tool => {
                let snap = face.snap_at(view, x, y, &[], true);
                let start = snap.map_or(q, |(_, p)| p);
                face.gesture = Some(Gesture::Armed { tool, start, snap: snap.map(|(s, _)| s), screen: (x, y) });
                Some(true)
            }
        }
    }

    fn motion<X: Face>(&mut self, view: &View<X>, x: f64, y: f64) -> Option<bool> {
        if self.pull.is_some() {
            return Some(self.pull_motion(view, x, y));
        }
        let face = self.face.as_mut()?;
        let q = face.unproject(view, x, y);
        let Some(g) = face.gesture else {
            if face.tool == Tool::Select {
                return None;
            }
            let h = q.map(|q| face.hover_at(view, x, y, q));
            let changed = h != face.hover;
            face.hover = h;
            return Some(changed);
        };
        let Some(q) = q else { return Some(false) };
        let g = match g {
            Gesture::Armed { tool, start, snap, screen } => {
                if libm::hypot(x - screen.0, y - screen.1) < CLICK_PX {
                    return Some(false);
                }
                // The first real motion creates the entity (lazy: a bare click created nothing).
                let created = match tool {
                    Tool::Line => {
                        let a = face.sketch.add_point(start.x, start.y);
                        let b = face.sketch.add_point(start.x, start.y);
                        face.sketch.add_line(a, b).ok().map(|line| Gesture::Line { a, b, line, snap_a: snap })
                    }
                    Tool::Circle => {
                        let c = face.sketch.add_point(start.x, start.y);
                        face.sketch.add_circle(c, len(sub(q, start)).max(Tol::DEFAULT.lin * 10.0)).ok().map(|circle| Gesture::Circle { centre: c, circle, snap_c: snap })
                    }
                    Tool::Arc => {
                        let c = face.sketch.add_point(start.x, start.y);
                        let d = sub(q, start);
                        let ang = libm::atan2(d.y, d.x);
                        face.sketch.add_arc(c, len(d).max(Tol::DEFAULT.lin * 10.0), ang, ang + FRAC_PI_2).ok().map(|arc| Gesture::ArcStart { arc, centre: c, snap_c: snap })
                    }
                    _ => None,
                };
                face.gesture = created;
                match created {
                    Some(g) => g,
                    None => return Some(false),
                }
            }
            g => g,
        };
        match g {
            Gesture::Line { a, b, line, snap_a } => {
                let snap = face.snap_at(view, x, y, &[a, b], true);
                face.drag_to(PointRef::Point(b), snap.map_or(q, |(_, p)| p));
                let mut marks: Vec<Mark> = snap_a.into_iter().map(snap_mark).collect();
                marks.extend(snap.map(|(s, _)| snap_mark(s)));
                marks.extend(face.line_marks(view, x, y, line, a, b).into_iter().map(|(m, _)| m));
                face.hover = Some(Hover { at: q, screen: (x, y), snap: snap.map(|(s, _)| s), marks });
            }
            Gesture::Circle { centre, circle, .. } => {
                // VUGSKETCHERASE (SR495): the radius follows the rim live; no solve (nothing constrains it yet).
                let rim = face.snap_at(view, x, y, &[centre], false).map_or(q, |(_, p)| p);
                if let Some(c) = face.sketch.point(PointRef::Point(centre)) {
                    let _ = face.sketch.set_radius(circle, len(sub(rim, c)).max(Tol::DEFAULT.lin * 10.0));
                    face.settle();
                }
            }
            Gesture::ArcStart { arc, .. } => {
                face.drag_to(PointRef::Start(arc), q);
            }
            Gesture::ArcEnd { arc } => {
                // The end follows the cursor on the arc's circle (projected onto r, so r holds).
                if let (Some(c), Some(r)) = (face.sketch.point(PointRef::Centre(arc)), face.sketch.radius(arc)) {
                    let d = sub(q, c);
                    let l = len(d);
                    if l > 0.0 {
                        face.drag_to(PointRef::End(arc), Vec2::new(c.x + d.x / l * r, c.y + d.y / l * r));
                    }
                }
            }
            Gesture::Point { p } => {
                let at = face.snap_at(view, x, y, &[p], true).map_or(q, |(_, s)| s);
                face.drag_to(PointRef::Point(p), at);
            }
            Gesture::Move { p } => {
                face.drag_to(PointRef::Point(p), q);
            }
            Gesture::Armed { .. } => {}
        }
        Some(true)
    }

    fn release<X: Face>(&mut self, view: &View<X>, x: f64, y: f64) -> Option<bool> {
        if self.pull.is_some() {
            return Some(false);
        }
        let face = self.face.as_mut()?;
        let g = face.gesture?;
        let r = match g {
            Gesture::Armed { .. } => {
                face.gesture = None;
                return Some(false);
            }
            Gesture::Line { a, b, line, snap_a } => {
                let mut cs: Vec<Constraint> = snap_a.map(|s| snap_constraint(a, s)).into_iter().collect();
                if let Some((s, p)) = face.snap_at(view, x, y, &[a, b], true) {
                    face.drag_to(PointRef::Point(b), p);
                    cs.push(snap_constraint(b, s));
                }
                cs.extend(face.line_marks(view, x, y, line, a, b).into_iter().map(|(_, c)| c));
                face.gesture = None;
                face.apply(cs)
            }
            Gesture::Circle { centre, circle, snap_c } => {
                // VUGSKETCHERASE (SR495): the circle already exists; the release infers its constraints.
                face.gesture = None;
                let mut cs: Vec<Constraint> = snap_c.map(|s| snap_constraint(centre, s)).into_iter().collect();
                if let Some((Snap::Point(p), _)) = face.snap_at(view, x, y, &[centre], false) {
                    cs.push(Constraint::PointOnCircle(PointRef::Point(p), circle));
                }
                face.apply(cs)
            }
            Gesture::ArcStart { arc, centre, snap_c } => {
                face.gesture = Some(Gesture::ArcEnd { arc });
                face.apply(snap_c.map(|s| snap_constraint(centre, s)).into_iter().collect())
            }
            Gesture::ArcEnd { .. } => return Some(false),
            Gesture::Point { p } => {
                let cs: Vec<Constraint> = face.snap_at(view, x, y, &[p], true).map(|(s, _)| snap_constraint(p, s)).into_iter().collect();
                face.gesture = None;
                face.apply(cs)
            }
            Gesture::Move { .. } => {
                face.gesture = None;
                face.settle();
                Ok(())
            }
        };
        face.hover = None;
        self.note(r);
        self.record_face(None); // VUGFACETREE (SR513): a released gesture commits
        Some(true)
    }
}

/// Run `f` on the view's design with the view readable (the design is taken out for the call and put back).
fn with_design<R, X: Face>(view: &mut View<X>, f: impl FnOnce(&mut Design, &View<X>) -> R) -> R {
    let mut d = core::mem::take(&mut view.design);
    let r = f(&mut d, view);
    view.design = d;
    r
}

/// The view's press, first: `Some` when the sketch face took it.
pub fn press<X: Face>(view: &mut View<X>, button: Button, mods: u8, x: f64, y: f64) -> Option<bool> {
    with_design(view, |d, v| d.press(v, button, mods, x, y))
}

/// The view's pointer motion (no navigation drag in progress), first.
pub fn motion<X: Face>(view: &mut View<X>, x: f64, y: f64) -> Option<bool> {
    with_design(view, |d, v| d.motion(v, x, y))
}

/// The view's release (no navigation drag in progress), first.
pub fn release<X: Face>(view: &mut View<X>, x: f64, y: f64) -> Option<bool> {
    with_design(view, |d, v| d.release(v, x, y))
}

/// The view's key, first: the tool keys, `e`, Esc.
pub fn key<X: Face>(view: &mut View<X>, model: &Model, k: &str) -> Option<bool> {
    with_design(view, |d, v| d.key(v, model, k))
}

/// The sketch overlay, drawn over the frame: the profile tint, the entities, the points, the live circle, the glyphs
/// and the dof label.
pub fn overlay<X: Face>(view: &View<X>, fr: &mut Raster) {
    let Some(face) = view.design.face.as_ref() else { return };
    let scr = |q: Vec2| face.to_screen(view, q).map(|(x, y)| (x as f32, y as f32));
    let ring = |poly: Vec<Vec2>| -> Option<Vec<(f32, f32)>> { poly.into_iter().map(scr).collect() };
    for p in &face.profiles {
        let rings: Option<Vec<Vec<(f32, f32)>>> = core::iter::once(&p.outer).chain(p.holes.iter()).map(|l| ring(polygon(l))).collect();
        if let Some(rings) = rings {
            raster::tint(fr, &rings, rgba(TINT), 0.3);
        }
    }
    let poly = |fr: &mut Raster, pts: &[Vec2], col: [u8; 4]| {
        for w in pts.windows(2) {
            if let (Some(a), Some(b)) = (scr(w[0]), scr(w[1])) {
                raster::line(fr, a, b, col);
            }
        }
    };
    let circle = |c: Vec2, r: f64, a0: f64, sweep: f64| -> Vec<Vec2> {
        let k = libm::ceil((sweep.abs() / TAU) * 64.0).max(2.0) as usize;
        (0..=k).map(|i| a0 + sweep * i as f64 / k as f64).map(|t| Vec2::new(c.x + r * libm::cos(t), c.y + r * libm::sin(t))).collect()
    };
    let ink = rgba(INK);
    for (i, e) in face.sketch.entities().iter().enumerate() {
        let id = EntityId(i as u32);
        match *e {
            Entity::Line { a, b } => {
                if let (Some(p), Some(q)) = (face.sketch.point(PointRef::Point(a)), face.sketch.point(PointRef::Point(b))) {
                    poly(fr, &[p, q], ink);
                }
            }
            Entity::Circle { .. } => {
                if let (Some(c), Some(r)) = (face.sketch.point(PointRef::Centre(id)), face.sketch.radius(id)) {
                    poly(fr, &circle(c, r, 0.0, TAU), ink);
                }
            }
            Entity::Arc { r, .. } => {
                let pr = face.sketch.params();
                if let Some(c) = face.sketch.point(PointRef::Centre(id)) {
                    let (s, e) = (pr[r + 1], pr[r + 2]);
                    let sweep = rem_euclid(e - s, TAU);
                    let sweep = if sweep == 0.0 { TAU } else { sweep };
                    poly(fr, &circle(c, pr[r], s, sweep), ink);
                }
            }
            Entity::Point { .. } => {
                if let Some((x, y)) = face.sketch.point(PointRef::Point(id)).and_then(scr) {
                    let col = if face.selection == Some(id) { rgba(ACTIVE) } else { ink };
                    raster::line(fr, (x - 2.0, y), (x + 2.0, y), col);
                    raster::line(fr, (x, y - 2.0), (x, y + 2.0), col);
                }
            }
            // VUGSKETCHERASE (SR495): a tombstone draws nothing.
            Entity::Removed => {}
        }
    }
    // VUGSKETCHERASE (SR495): the live circle in the accent.
    if let Some(Gesture::Circle { circle: live, .. }) = face.gesture {
        if let (Some(c), Some(r)) = (face.sketch.point(PointRef::Centre(live)), face.sketch.radius(live)) {
            poly(fr, &circle(c, r, 0.0, TAU), rgba(ACTIVE));
        }
    }
    if let Some(Hover { at, snap: Some(_), .. }) = &face.hover {
        if let Some((x, y)) = scr(*at) {
            raster::line(fr, (x - 4.0, y - 4.0), (x + 4.0, y + 4.0), rgba(ACTIVE));
            raster::line(fr, (x - 4.0, y + 4.0), (x + 4.0, y - 4.0), rgba(ACTIVE));
        }
    }
    for g in face.glyphs(view) {
        raster::glyph(fr, g.mark.ch(), g.at.0, g.at.1, rgba(GLYPH));
    }
    dimension_overlay(view, face, fr); // VUGFACEDIMENSION (SR494): the dimensions and the typed pull
    let label = if view.design.refusal.is_some() { rgba(REFUSED) } else { ink };
    raster::text(fr, &format!("dof {}", face.dof), 6.0, 6.0, label);
    crate::shell::sentence(fr, view.design.refusal.as_deref()); // DEBUG-NAMES (SR1758): why the label is red, whole
}

/// `f64::rem_euclid` (std's own body: `self % rhs`, plus `rhs.abs()` when negative) over `libm::fmod`, which is exact,
/// so the result is bit-identical to std's (no_std has no rem_euclid).
fn rem_euclid(x: f64, m: f64) -> f64 {
    let r = libm::fmod(x, m);
    if r < 0.0 { r + m.abs() } else { r }
}
