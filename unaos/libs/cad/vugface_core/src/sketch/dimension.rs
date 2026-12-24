// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The sketch face: the dimension tool, the typed value, the typed pull (VUGFACE-FILE-CAP SR1513: moved whole from sketch.rs).

use super::*;

// ---- VUGFACEDIMENSION (SR494): the dimension tool, the typed value, the typed pull ----

/// A click within this many surface pixels of a placed dimension's value re-opens it.
pub const REOPEN_PX: f64 = 12.0;

/// What a dimension measures: the sketch_core constraint it becomes on Enter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dim {
    /// A line's length: `Distance` between its two points.
    Length(EntityId),
    /// Two points' distance.
    Points(PointRef, PointRef),
    /// A point's distance to a line (on the side it is drawn).
    PointLine(PointRef, EntityId),
    /// The angle between two lines (typed in degrees, kept with the sign of the drawn CCW angle).
    Angle(EntityId, EntityId),
    Radius(EntityId),
    Diameter(EntityId),
}

/// A placed dimension: its constraint, what it measures, where its value sits on the plane (mm).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dimension {
    pub constraint: ConstraintId,
    pub dim: Dim,
    pub anchor: Vec2,
}

/// The dimension being edited: the typed text, the dimension it re-opened (an index in `dims`), the refusal's name
/// after a refused Enter, a sentence (cleared by the next key).
#[derive(Clone, Debug, PartialEq)]
pub struct DimEdit {
    pub dim: Dim,
    pub anchor: Vec2,
    pub buffer: String,
    pub reopened: Option<usize>,
    pub refusal: Option<String>,
}

/// A dimension as drawn, beside the inference glyphs: the value (or the typed text, or the refusal's name) at the
/// anchor and a leader to the foot on the measured geometry (surface pixels).
#[derive(Clone, Debug, PartialEq)]
pub struct DimensionGlyph {
    pub constraint: Option<ConstraintId>,
    pub anchor: (f32, f32),
    pub foot: (f32, f32),
    pub text: String,
    pub editing: bool,
    pub refused: bool,
}

fn line_ends(sk: &Sketch, l: EntityId) -> Option<(Vec2, Vec2)> {
    match sk.entity(l)? {
        Entity::Line { a, b } => Some((sk.point(PointRef::Point(*a))?, sk.point(PointRef::Point(*b))?)),
        _ => None,
    }
}

fn midway(p: Vec2, q: Vec2) -> Vec2 {
    Vec2::new(0.5 * (p.x + q.x), 0.5 * (p.y + q.y))
}

/// The signed CCW angle from line `l1` to line `l2` (radians), as sketch_core's `Angle` measures it.
fn ccw(sk: &Sketch, l1: EntityId, l2: EntityId) -> Option<f64> {
    let (a1, b1) = line_ends(sk, l1)?;
    let (a2, b2) = line_ends(sk, l2)?;
    let (u, v) = (sub(b1, a1), sub(b2, a2));
    Some(libm::atan2(u.x * v.y - u.y * v.x, u.x * v.x + u.y * v.y))
}

/// A value as drawn: three decimals, trailing zeros dropped ("16", "10.5").
pub fn fmt_value(v: f64) -> String {
    let s = format!("{v:.3}");
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s };
    if s == "-0" { "0".to_string() } else { s }
}

/// A typed key into a number's text: digits, one `.`, a leading `-`, Backspace. False when the key is none of them.
pub fn type_into(buf: &mut String, ch: Option<char>, back: bool) -> bool { // VUGFACETREE (SR513): the row edit's buffer road
    if back {
        buf.pop();
        return true;
    }
    match ch {
        Some(c) if c.is_ascii_digit() => buf.push(c),
        Some('.') => {
            if !buf.contains('.') {
                buf.push('.');
            }
        }
        Some('-') => {
            if buf.is_empty() {
                buf.push('-');
            }
        }
        _ => return false,
    }
    true
}

impl Dim {
    /// The value now: mm, or degrees (the magnitude) for an angle; None when an entity it names is gone.
    pub fn measure(self, sk: &Sketch) -> Option<f64> {
        match self {
            Dim::Length(l) => line_ends(sk, l).map(|(p, q)| len(sub(q, p))),
            Dim::Points(a, b) => Some(len(sub(sk.point(b)?, sk.point(a)?))),
            Dim::PointLine(p, l) => {
                let pp = sk.point(p)?;
                let (a, b) = line_ends(sk, l)?;
                let d = sub(b, a);
                let n = len(d);
                if !(n > 0.0) {
                    return None;
                }
                Some((d.x * (pp.y - a.y) - d.y * (pp.x - a.x)).abs() / n)
            }
            Dim::Angle(l1, l2) => ccw(sk, l1, l2).map(|t| t.abs().to_degrees()),
            Dim::Radius(c) => sk.radius(c),
            Dim::Diameter(c) => sk.radius(c).map(|r| 2.0 * r),
        }
    }

    /// The constraint for the typed value `v` (mm, or degrees): a length not above `Tol.lin` or a non-finite value is
    /// refused in a sentence (words.rs `NO_LENGTH`, `NO_FIGURE`).
    pub fn constraint(self, v: f64, sk: &Sketch) -> Result<Constraint, String> {
        let invalid = || String::from(crate::words::NOTHING_TO_MEASURE);
        if !v.is_finite() {
            return Err(String::from(crate::words::NO_FIGURE));
        }
        let pos = |v: f64| if v > Tol::DEFAULT.lin { Ok(v) } else { Err(String::from(crate::words::NO_LENGTH)) };
        match self {
            Dim::Angle(l1, l2) => {
                let th = v.to_radians();
                let th = if ccw(sk, l1, l2).ok_or_else(invalid)? < 0.0 { -th } else { th };
                Ok(Constraint::Angle(l1, l2, th))
            }
            Dim::Length(l) => match sk.entity(l) {
                Some(Entity::Line { a, b }) => Ok(Constraint::Distance(PointRef::Point(*a), PointRef::Point(*b), pos(v)?)),
                _ => Err(invalid()),
            },
            Dim::Points(a, b) => Ok(Constraint::Distance(a, b, pos(v)?)),
            Dim::PointLine(p, l) => Ok(Constraint::DistancePointLine(p, l, pos(v)?)),
            Dim::Radius(c) => Ok(Constraint::Radius(c, pos(v)?)),
            Dim::Diameter(c) => Ok(Constraint::Diameter(c, pos(v)?)),
        }
    }

    /// The leader's end on the measured geometry: a segment's midpoint, the point, the rim toward the anchor.
    pub fn foot(self, sk: &Sketch, anchor: Vec2) -> Option<Vec2> {
        match self {
            Dim::Length(l) | Dim::Angle(l, _) => line_ends(sk, l).map(|(p, q)| midway(p, q)),
            Dim::Points(a, b) => Some(midway(sk.point(a)?, sk.point(b)?)),
            Dim::PointLine(p, _) => sk.point(p),
            Dim::Radius(c) | Dim::Diameter(c) => {
                let (o, r) = (sk.point(PointRef::Centre(c))?, sk.radius(c)?);
                let d = sub(anchor, o);
                let n = len(d);
                Some(if n > 0.0 { Vec2::new(o.x + d.x / n * r, o.y + d.y / n * r) } else { Vec2::new(o.x + r, o.y) })
            }
        }
    }

    /// The dimension a sketch_core constraint is, when it is one.
    pub fn of(c: &Constraint) -> Option<Dim> {
        match *c {
            Constraint::Distance(a, b, _) => Some(Dim::Points(a, b)),
            Constraint::DistancePointLine(p, l, _) => Some(Dim::PointLine(p, l)),
            Constraint::Angle(a, b, _) => Some(Dim::Angle(a, b)),
            Constraint::Radius(c, _) => Some(Dim::Radius(c)),
            Constraint::Diameter(c, _) => Some(Dim::Diameter(c)),
            _ => None,
        }
    }

    /// The value as drawn: "16", "R5", "D10", "90°".
    pub fn label(self, v: f64) -> String {
        let n = fmt_value(v);
        match self {
            Dim::Radius(_) => format!("R{n}"),
            Dim::Diameter(_) => format!("D{n}"),
            Dim::Angle(..) => format!("{n}°"),
            _ => n,
        }
    }
}

impl SketchFace {
    /// The line whose drawn segment passes within `SNAP_PX` of (x, y) (the nearest).
    fn line_at<X: Face>(&self, view: &View<X>, x: f64, y: f64) -> Option<EntityId> {
        let mut best: Option<(f64, EntityId)> = None;
        for (i, e) in self.sketch.entities().iter().enumerate() {
            let id = EntityId(i as u32);
            if !matches!(e, Entity::Line { .. }) {
                continue;
            }
            let Some((p, q)) = line_ends(&self.sketch, id) else { continue };
            let (Some(a), Some(b)) = (self.to_screen(view, p), self.to_screen(view, q)) else { continue };
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let l2 = dx * dx + dy * dy;
            let t = if l2 > 0.0 { (((x - a.0) * dx + (y - a.1) * dy) / l2).clamp(0.0, 1.0) } else { 0.0 };
            let d = libm::hypot(a.0 + t * dx - x, a.1 + t * dy - y);
            if d <= SNAP_PX && best.map_or(true, |(d0, _)| d < d0) {
                best = Some((d, id));
            }
        }
        best.map(|(_, id)| id)
    }

    /// The circle or arc whose rim passes within `SNAP_PX` of plane point `q` (the nearest; `line_marks`'s reach).
    fn round_at<X: Face>(&self, view: &View<X>, x: f64, y: f64, q: Vec2) -> Option<EntityId> {
        let reach = SNAP_PX * self.mm_per_px(view, x, y);
        let mut best: Option<(f64, EntityId)> = None;
        for (i, e) in self.sketch.entities().iter().enumerate() {
            let id = EntityId(i as u32);
            if !matches!(e, Entity::Circle { .. } | Entity::Arc { .. }) {
                continue;
            }
            let (Some(c), Some(r)) = (self.sketch.point(PointRef::Centre(id)), self.sketch.radius(id)) else { continue };
            let d = (len(sub(q, c)) - r).abs();
            if d <= reach && best.map_or(true, |(d0, _)| d < d0) {
                best = Some((d, id));
            }
        }
        best.map(|(_, id)| id)
    }

    /// A press on a placed dimension's value re-opens it for editing; false when none is there.
    pub(super) fn reopen_at<X: Face>(&mut self, view: &View<X>, x: f64, y: f64) -> bool {
        let hit = self.dims.iter().position(|d| {
            self.sketch.constraint(d.constraint).is_some() && self.px_dist(view, d.anchor, x, y).is_some_and(|p| p <= REOPEN_PX)
        });
        let Some(i) = hit else { return false };
        let d = self.dims[i];
        self.edit = Some(DimEdit { dim: d.dim, anchor: d.anchor, buffer: String::new(), reopened: Some(i), refusal: None });
        self.pick = None;
        true
    }

    /// The dimension tool's press: a point, else a line, else a rim. A fresh length not yet typed becomes the angle
    /// (a second line) or the point-to-line distance (a point), else is placed at the click; a first point waits for a
    /// second point (distance) or a line; a circle opens its diameter, an arc its radius, a line its length.
    pub(super) fn dim_press<X: Face>(&mut self, view: &View<X>, x: f64, y: f64, q: Vec2) -> bool {
        let point = match self.snap_at(view, x, y, &[], false) {
            Some((Snap::Point(id), _)) => Some(PointRef::Point(id)),
            _ => None,
        };
        let line = if point.is_none() { self.line_at(view, x, y) } else { None };
        let round = if point.is_none() && line.is_none() { self.round_at(view, x, y, q) } else { None };
        let fresh = match &self.edit {
            Some(DimEdit { dim: Dim::Length(l), reopened: None, buffer, refusal: None, .. }) if buffer.is_empty() => Some(*l),
            _ => None,
        };
        if let Some(l) = fresh {
            let dim = match (point, line) {
                (Some(p), _) => Some(Dim::PointLine(p, l)),
                (None, Some(l2)) if l2 != l => Some(Dim::Angle(l, l2)),
                _ => None,
            };
            if let Some(e) = self.edit.as_mut() {
                if let Some(d) = dim {
                    e.dim = d;
                }
                e.anchor = q;
            }
            return true;
        }
        let open = |dim: Dim| DimEdit { dim, anchor: q, buffer: String::new(), reopened: None, refusal: None };
        if let Some(p0) = self.pick.take() {
            let dim = match (point, line) {
                (Some(p), _) if p != p0 => Some(Dim::Points(p0, p)),
                (None, Some(l)) => Some(Dim::PointLine(p0, l)),
                _ => None,
            };
            self.edit = dim.map(open);
            return true;
        }
        let dim = match (point, line, round) {
            (Some(p), _, _) => {
                self.edit = None;
                self.pick = Some(p);
                return true;
            }
            (None, Some(l), _) => Some(Dim::Length(l)),
            (None, None, Some(c)) => Some(match self.sketch.entity(c) {
                Some(Entity::Circle { .. }) => Dim::Diameter(c),
                _ => Dim::Radius(c),
            }),
            _ => None,
        };
        self.edit = dim.map(open);
        true
    }

    /// The refusal stays at the dimension: its name, the typed text cleared.
    fn refuse(&mut self, err: String) -> Result<(), String> {
        if let Some(e) = self.edit.as_mut() {
            e.refusal = Some(err.clone());
            e.buffer.clear();
        }
        Err(err)
    }

    /// Enter: the typed value (else the value now) as the edit's constraint through `apply_as` with redundancy
    /// refused; a re-opened dimension's old constraint is removed first and put back when the new one is refused.
    fn commit_edit(&mut self) -> Result<(), String> {
        let Some(e) = self.edit.clone() else { return Ok(()) };
        let v = if e.buffer.is_empty() { e.dim.measure(&self.sketch) } else { e.buffer.parse::<f64>().ok() };
        let c = match v.ok_or_else(|| String::from(crate::words::NO_FIGURE)).and_then(|v| e.dim.constraint(v, &self.sketch)) {
            Ok(c) => c,
            Err(w) => return self.refuse(w),
        };
        let old = e.reopened.and_then(|i| self.dims.get(i).copied()).and_then(|d| self.sketch.constraint(d.constraint).copied().map(|oc| (d.constraint, oc)));
        if let Some((id, _)) = old {
            self.sketch.remove(id);
        }
        let r = match self.apply_as(vec![c], true) {
            Ok(ids) if !ids.is_empty() => Ok(ids[0]),
            Ok(_) => Err(String::from(crate::words::NOTHING_TO_MEASURE)),
            Err(err) => Err(err),
        };
        match r {
            Ok(id) => {
                let d = Dimension { constraint: id, dim: e.dim, anchor: e.anchor };
                match e.reopened.and_then(|i| self.dims.get_mut(i)) {
                    Some(slot) => *slot = d,
                    None => self.dims.push(d),
                }
                self.edit = None;
                Ok(())
            }
            Err(err) => {
                if let Some((_, oc)) = old {
                    if let Ok(id) = self.sketch.add(oc) {
                        self.issued = self.issued.max(id.0 + 1);
                        if let Some(slot) = e.reopened.and_then(|i| self.dims.get_mut(i)) {
                            slot.constraint = id;
                        }
                    }
                    let _ = self.solve();
                }
                self.refuse(err)
            }
        }
    }

    /// The dimension glyphs: every placed dimension whose constraint stands (the re-opened one as the edit), then
    /// the edit (its typed text, else its value now, else the refusal's name).
    pub fn dimension_glyphs<X: Face>(&self, view: &View<X>) -> Vec<DimensionGlyph> {
        let scr = |q: Vec2| self.to_screen(view, q).map(|(x, y)| (x as f32, y as f32));
        let mut out = Vec::new();
        let reopened = self.edit.as_ref().and_then(|e| e.reopened);
        // DEBUG-NAMES (SR1758): the placed ones the refused one contradicts are in the refusal's colour with it.
        let refused = self.edit.as_ref().is_some_and(|e| e.refusal.is_some());
        for (i, d) in self.dims.iter().enumerate() {
            if reopened == Some(i) || self.sketch.constraint(d.constraint).is_none() {
                continue;
            }
            let (Some(v), Some(f)) = (d.dim.measure(&self.sketch), d.dim.foot(&self.sketch, d.anchor)) else { continue };
            let (Some(a), Some(f)) = (scr(d.anchor), scr(f)) else { continue };
            out.push(DimensionGlyph { constraint: Some(d.constraint), anchor: a, foot: f, text: d.dim.label(v), editing: false, refused: refused && self.clash.contains(&d.constraint) });
        }
        if let Some(e) = &self.edit {
            if let (Some(a), Some(f)) = (scr(e.anchor), e.dim.foot(&self.sketch, e.anchor).and_then(scr)) {
                let text = match (&e.refusal, e.buffer.is_empty()) {
                    // DEBUG-NAMES (SR1758): refused, the value it has, in the refusal's colour; why stands whole at the top left (`sketch_overlay`).
                    (None, false) => e.buffer.clone(),
                    _ => e.dim.measure(&self.sketch).map(|v| e.dim.label(v)).unwrap_or_default(),
                };
                let constraint = e.reopened.and_then(|i| self.dims.get(i)).map(|d| d.constraint);
                out.push(DimensionGlyph { constraint, anchor: a, foot: f, text, editing: true, refused: e.refusal.is_some() });
            }
        }
        out
    }
}

impl Design {
    /// The keys an open pull or dimension edit takes first: digits, `.`, a leading `-`, Backspace, Enter, Esc (and `d`
    /// toggling a round dimension). Any other key closes an edit uncommitted and falls through.
    pub(super) fn typed_key(&mut self, k: &str) -> Option<bool> {
        let fk = FieldKey::of(k); // VUGFACEFIELDKEYSREST (SR605): the one key-name table (VUGFACE-KEYNAMES SR1467: names only)
        let enter = fk == Some(FieldKey::Enter);
        let back = fk == Some(FieldKey::Backspace);
        let ch = field_char(k);
        if self.pull.is_some() {
            if enter {
                self.commit_pull();
                return Some(true);
            }
            if matches!(k, "o" | "O") {
                // VUGFACECUT (SR1343): the override cycles the operation (refused by name on no body or several).
                let d = self.pull.as_ref().map_or(0.0, |p| p.distance);
                if let Some(c) = self.combine.as_mut() {
                    match c.cycle(d) {
                        Ok(_) => c.refused = None,
                        Err(e) => c.refused = Some(e),
                    }
                }
                self.pull_preview();
                return Some(true);
            }
            // MODEL-KEYS (SR1649): a comma after the distance starts the taper in degrees, by the edge tool's pair road.
            if !crate::journal::type_pair(&mut self.pull_text, ch, back, true) {
                return None;
            }
            if let Some((v, taper)) = crate::journal::parse_pair(&self.pull_text) {
                if v.is_finite() {
                    if let Some(p) = self.pull.as_mut() {
                        p.distance = v;
                        p.taper = taper;
                    }
                    self.pull_preview();
                }
            }
            return Some(true);
        }
        let face = self.face.as_mut()?;
        let edit = face.edit.as_mut()?;
        if fk == Some(FieldKey::Escape) { // VUGFACEFIELDKEYSREST (SR605)
            face.edit = None;
            return Some(true);
        }
        if enter {
            let r = face.commit_edit();
            self.note(r);
            self.record_face(None); // VUGFACETREE (SR513): a dimension's Enter commits
            return Some(true);
        }
        if matches!(k, "d" | "D") {
            let toggled = match edit.dim {
                Dim::Radius(c) => Some(Dim::Diameter(c)),
                Dim::Diameter(c) => Some(Dim::Radius(c)),
                _ => None,
            };
            if let Some(d) = toggled {
                edit.dim = d;
                edit.refusal = None;
                return Some(true);
            }
        }
        if type_into(&mut edit.buffer, ch, back) {
            edit.refusal = None;
            return Some(true);
        }
        face.edit = None;
        None
    }

    /// VUGFACEBODIES (SR1340): THE committed face action (a stroke, an arc's end, an erase, a dimension, a pull): the
    /// journal's record; a refused one (the face moved a statement the document holds driven) puts the face back as the
    /// document says and names the expression in the refusal. False when refused.
    pub(super) fn record_face(&mut self, pull: Option<&Pull>) -> bool {
        match self.journal.try_record(self.face.as_ref(), pull) {
            Ok(()) => true,
            Err(e) => {
                if let Ok(r) = self.journal.restore() {
                    self.face = r.face;
                }
                self.refusal = Some(e);
                false
            }
        }
    }

    /// The pull's preview at its distance: every Brep of the design plus this extrude (`pull_motion` and the typed
    /// pull, the one extrude road).
    pub(super) fn pull_preview(&mut self) {
        if self.combining() {
            // VUGFACECUT (SR1343): a combine previews the candidate document's replay (measured ~5 ms on the plate in the
            // dev profile, against 23.5 ms for the swept-solid road below); a refusal keeps the body and names it.
            let got = match (self.face.as_ref(), self.pull.as_ref(), self.combine.as_ref()) {
                (Some(f), Some(p), Some(c)) => self.journal.candidate_combined(f, p, c).and_then(|d| crate::journal::regenerate(&d)),
                _ => return,
            };
            let (body, refused) = match got {
                Ok(r) => (r.body, None),
                Err(e) => (None, Some(e)),
            };
            if let Some(p) = self.pull.as_mut() {
                p.preview = body;
            }
            if let Some(c) = self.combine.as_mut() {
                if refused.is_some() || c.refused.as_deref().is_some_and(|r| r.starts_with("line ")) {
                    c.refused = refused;
                }
            }
            return;
        }
        let mut all: Vec<brep_core::Brep> = self.body.as_ref().map(|b| b.breps.clone()).unwrap_or_default();
        let Some(pull) = self.pull.as_mut() else { return };
        pull.preview = match extrude::extrude_leaning(&pull.profile, &pull.plane, pull.distance, pull.taper, geom_core::Tol::DEFAULT) {
            Ok(b) => {
                if let Some(c) = self.combine.as_mut().filter(|_| pull.taper.is_some()) {
                    c.refused = None;
                }
                all.push(b);
                Body::from_breps(all, geom_core::Tol::DEFAULT).ok()
            }
            Err(r) => {
                // MODEL-KEYS (SR1649): a taper that closes the shape is said at the pull.
                if let Some(c) = self.combine.as_mut().filter(|_| pull.taper.is_some()) {
                    c.refused = Some(r.words());
                }
                None
            }
        };
    }

    /// Commit the pull (a click or Enter): its preview becomes the body and the sketch closes; a pull that never left
    /// the plane is dropped.
    /// VUGFACECUT (SR1343): the open pull combines into a body (its operation, by the rule or the override, is not new).
    fn combining(&self) -> bool {
        match (self.pull.as_ref(), self.combine.as_ref()) {
            (Some(p), Some(c)) => c.target().is_some() && c.op(p.distance) != crate::cut::PullOp::New,
            _ => false,
        }
    }

    pub(super) fn commit_pull(&mut self) {
        if self.combining() {
            // VUGFACECUT (SR1343): ONE statement set through `Journal::adopt` (regenerated first); a refusal keeps the
            // pull open with its name shown, nothing recorded.
            let (Some(face), Some(pull), Some(c)) = (self.face.as_ref(), self.pull.as_ref(), self.combine.as_ref()) else { return };
            let (face, pull, c) = (face.clone(), pull.clone(), c.clone());
            match self.journal.try_record_combined(&face, &pull, &c) {
                Ok(r) => {
                    self.body = r.body;
                    self.face = r.face;
                    self.pull = None;
                    self.combine = None;
                    self.refusal = None;
                    self.pull_text.clear();
                }
                Err(e) => {
                    if let Some(c) = self.combine.as_mut() {
                        c.refused = Some(e);
                    }
                }
            }
            return;
        }
        if self.pull.as_ref().is_some_and(|p| p.taper.is_some() && p.preview.is_none()) {
            return; // MODEL-KEYS (SR1649): refused in a sentence at the pull, which stays open
        }
        self.combine = None;
        if let Some(pull) = self.pull.take() {
            if pull.preview.is_some() && !self.record_face(Some(&pull)) { self.pull_text.clear(); return; } // VUGFACETREE (SR513): the pull's extrude; VUGFACEBODIES (SR1340): a refused record commits nothing
            if let Some(b) = pull.preview {
                self.body = Some(b);
                self.face = None;
                // VUGFACECUT (SR1343): the body drawn is the document's replay (doc_core's restamped sources), so the
                // edge tool's source word names the document's entities (the preview's sources are the face's slots).
                if let Ok(r) = self.journal.restore() {
                    self.body = r.body;
                    self.face = r.face;
                }
            }
        }
        self.pull_text.clear();
    }
}

/// The dimensions (leader, tick, value; the edit underlined in the accent, a refusal in the refusal colour) and the
/// typed pull distance at the pulled centroid.
pub(super) fn dimension_overlay<X: Face>(view: &View<X>, face: &SketchFace, fr: &mut Raster) {
    for g in face.dimension_glyphs(view) {
        let col = rgba(if g.refused {
            REFUSED
        } else if g.editing {
            ACTIVE
        } else {
            INK
        });
        raster::line(fr, g.anchor, g.foot, col);
        let (dx, dy) = (g.foot.0 - g.anchor.0, g.foot.1 - g.anchor.1);
        let l = libm::hypotf(dx, dy);
        if l > 0.0 {
            let (nx, ny) = (-dy / l * 3.0, dx / l * 3.0);
            raster::line(fr, (g.foot.0 - nx, g.foot.1 - ny), (g.foot.0 + nx, g.foot.1 + ny), col);
        }
        let (tx, ty) = (g.anchor.0 + 3.0, g.anchor.1 - 5.0);
        raster::text(fr, &g.text, tx, ty, col);
        if g.editing {
            let w = 8.0 * g.text.chars().count().max(1) as f32;
            raster::line(fr, (tx, ty + 12.0), (tx + w, ty + 12.0), col);
        }
    }
    if let Some(p) = view.design.pull.as_ref() {
        if !view.design.pull_text.is_empty() {
            if let Some((x, y)) = view.project_f64(p.centroid) {
                raster::text(fr, &view.design.pull_text, x as f32 + 6.0, y as f32 - 14.0, rgba(ACTIVE));
            }
        }
        // VUGFACECUT (SR1343): the operation beside the pull (a profile on a body, or on several), a refusal after it.
        if let Some(t) = pull_label(view) {
            if let Some((x, y)) = view.project_f64(p.centroid) {
                let refused = view.design.combine.as_ref().is_some_and(|c| c.refused.is_some());
                let (x, y, col) = (x as f32 + 6.0, y as f32 - 28.0, rgba(if refused { REFUSED } else { ACTIVE }));
                // DEBUG-NAMES (SR1758): a refusal is a sentence, shown whole: past the frame's side it is wrapped, its rows growing upward, and moved
                // left until a row holds forty letters.
                let w = fr.width as f32;
                let rows = if refused && x + 8.0 * t.chars().count() as f32 > w {
                    crate::study::paint::wrap(&t, libm::floorf((w - 8.0 - x.min(w - 328.0).max(4.0)) / 8.0).max(1.0) as usize)
                } else {
                    alloc::vec![t]
                };
                let left = if rows.len() > 1 { x.min(w - 328.0).max(4.0) } else { x };
                for (k, row) in rows.iter().enumerate() {
                    raster::text(fr, row, left, y - 14.0 * (rows.len() - 1 - k) as f32, col);
                }
            }
        }
    }
}

/// VUGFACECUT (SR1343): the label beside an open pull, as drawn (upper case: the bitmap font's): the operation, its body
/// and depth (`CUT INTO PLATE 4`, `CUT THROUGH INTO PLATE`, `JOIN INTO PLATE 6`, `ON 2 BODIES NEW 4`), then ` ! <refusal>`;
/// None for a profile on no body with nothing refused (today's pull, unlabelled).
pub fn pull_label<X: Face>(view: &View<X>) -> Option<String> {
    let p = view.design.pull.as_ref()?;
    let c = view.design.combine.as_ref()?;
    if c.touch == crate::cut::Touch::Free && c.refused.is_none() {
        return None;
    }
    let mut t = c.label(p.distance, view.design.journal.doc.tol);
    if let Some(r) = &c.refused {
        t.push_str(" ! ");
        t.push_str(r);
    }
    Some(t.to_uppercase())
}
