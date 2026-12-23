// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Vug — shared-core (the face core) — the grid tool (MODEL-KEYS, LEDGER SR1649): a hole, a pocket or a boss repeated in a row
//! or in rows. Holds no geometry: doc_core's `pattern` statement repeats it, its sentences say why not.
//!
//! `g` opens the tool on the hole, cut or join whose wall is under the cursor (the wall's word names the statement that made it); a
//! click re-picks. Typed: how many and the spacing in mm (`4,20`), then for rows how many and their spacing (`4,20,3,15`); a minus sign
//! on a spacing goes the other way. The first runs along x of the sketch the feature was placed in, the rows along its y: the x and y
//! its `at=` or its points are read in. Enter commits ONE `pattern p<n>`; a refusal is a sentence, the body unchanged and the tool left
//! open; Esc cancels. SLOT (LEDGER SR1754): a count alone (`6`) is a ring, that many shared round the full turn: about the middle of the
//! largest round edge of the flat the feature stands on that is not the feature's own, or about the shaft when it stands on one.

use crate::model::Model;
use crate::raster::{self, Frame as Raster, rgba};
use crate::shell::{PickedFace, face_at};
use crate::sketch::{ACTIVE, FieldKey, field_char};
use crate::view::{Action, Button, Face, View};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use brep_core::{Brep, Curve, Entity, Surface, Vec3};
use doc_core::{Doc, MAX_PATTERN_COUNT, PatternKind, Rows, Stmt};

/// What the grid repeats: the statement, and the x and y it is laid out in.
#[derive(Clone, Debug, PartialEq)]
pub struct Of {
    pub id: String,
    pub x: Vec3,
    pub y: Vec3,
    /// A hole in a round face: only along the shaft.
    pub round: bool,
    pub at: PickedFace,
}

/// The open grid tool: what it repeats, the typed figures, the last refusal's sentence.
#[derive(Clone, Debug, PartialEq)]
pub struct GridTool {
    pub of: Option<Of>,
    pub buffer: String,
    pub note: Option<String>,
}

const POINT: &str = "point at the wall of a hole, a pocket or a boss made by a cut, a join or a hole";

/// The feature whose wall is under (x, y), or the sentence for a face that is no such wall.
fn pick<X: Face>(view: &View<X>, model: &Model, x: f64, y: f64) -> Option<Result<Of, String>> {
    let body = view.design.body.as_ref()?;
    let at = face_at(view, model, body, x, y)?;
    let b = body.breps.get(at.brep as usize)?;
    let Some(Entity::Face(f)) = b.find(at.face) else { return None };
    let doc = &view.design.journal.doc;
    let of = || -> Option<Of> {
        let word = b.face_ref(f).or_else(|_| b.piece_ref(f)).ok().and_then(|r| doc_core::face_word(doc, &r))?;
        // The wall's own source: `[swept <op> <entity>]`, a hole's entity `<hole>.<part>`.
        let entity = word.rsplit("[swept ").next().filter(|_| word.contains("[swept "))?.split([' ', ']']).nth(1)?;
        let id = |s: &Stmt| s.id().map(ToString::to_string);
        let plain = |s: &Stmt| crate::journal::bare(s).clone();
        if let Some((hole, _)) = entity.split_once('.') {
            let s = doc.stmts.iter().map(plain).find(|s| s.id() == Some(hole) && matches!(s, Stmt::Hole { .. }))?;
            let Stmt::Hole { on, .. } = &s else { return None };
            // The bore's wall stands in the frame it was cut in: x its seam, its axis the hole's.
            let wall = b.faces[f as usize].surface;
            let fr = match wall {
                Surface::Cylinder { f, .. } | Surface::Cone { f, .. } => f,
                // A slot's flat side (SR1754): one of its round ends says the same.
                Surface::Plane { .. } => walls_of(doc, b, hole).into_iter().find_map(|k| if let Surface::Cylinder { f, .. } = b.faces[k as usize].surface { Some(f) } else { None })?,
                _ => return None,
            };
            let round = doc_core::hole::on_round(doc, &s, b);
            let [x, y] = doc_core::hole::layout(doc, on, fr.x, fr.z);
            return Some(Of { id: hole.to_string(), x, y, round, at: at.clone() });
        }
        let sketch = doc.stmts.iter().map(plain).find(|s| s.id() == Some(entity)).and_then(|s| match s {
            Stmt::Line { sketch, .. } | Stmt::Circle { sketch, .. } | Stmt::Arc { sketch, .. } => Some(sketch),
            _ => None,
        })?;
        let feature = doc.stmts.iter().find(|s| {
            matches!(s.plain(), Stmt::Combined { .. }) && matches!(crate::journal::bare(s), Stmt::Extrude { sketch: k, .. } | Stmt::Revolve { sketch: k, .. } if *k == sketch)
        })?;
        let Some(Stmt::Sketch { z, x, .. }) = doc.stmts.iter().map(plain).find(|s| s.id() == Some(sketch.as_str())) else { return None };
        let v = |a: [f64; 3]| Vec3::new(a[0], a[1], a[2]);
        let fr = brep_core::Frame::new(Vec3::ZERO, v(z), v(x)).ok()?;
        Some(Of { id: id(feature)?, x: fr.x, y: fr.y, round: false, at: at.clone() })
    };
    Some(of().ok_or_else(|| format!("that face is not a feature a grid repeats; {POINT}")))
}

/// The id of the hole, cut or join that made face `f`: the statement its word's own source names.
fn maker(doc: &Doc, b: &Brep, f: u32) -> Option<String> {
    let word = b.face_ref(f).or_else(|_| b.piece_ref(f)).ok().and_then(|r| doc_core::face_word(doc, &r))?;
    let entity = word.rsplit("[swept ").next().filter(|_| word.contains("[swept "))?.split([' ', ']']).nth(1)?;
    if let Some((hole, _)) = entity.split_once('.') {
        return Some(hole.to_string());
    }
    let sketch = doc.stmts.iter().map(|s| s.plain()).find(|s| s.id() == Some(entity)).and_then(|s| match s {
        Stmt::Line { sketch, .. } | Stmt::Circle { sketch, .. } | Stmt::Arc { sketch, .. } => Some(sketch),
        _ => None,
    })?;
    doc.stmts.iter().find(|s| matches!(crate::journal::bare(s), Stmt::Extrude { sketch: k, .. } | Stmt::Revolve { sketch: k, .. } if k == sketch)).and_then(|s| s.id()).map(ToString::to_string)
}

/// The faces statement `id` made on `b`.
fn walls_of(doc: &Doc, b: &Brep, id: &str) -> Vec<u32> {
    (0..b.faces.len() as u32).filter(|&f| maker(doc, b, f).as_deref() == Some(id)).collect()
}

/// SLOT (LEDGER SR1754): the axis (a point, a direction) a ring of `of` goes about (module doc), or why there is none.
fn ring_axis(doc: &Doc, b: &Brep, of: &Of) -> Result<([f64; 3], [f64; 3]), String> {
    let own = walls_of(doc, b, &of.id);
    let faces_of = |e: u32| b.coedges.iter().filter(move |c| c.edge == e).map(|c| b.loops[c.loop_ as usize].face);
    let edges_of = |f: u32| b.face_loops(f).flat_map(|l| &b.loops[l as usize].coedges).map(|&c| b.coedges[c as usize].edge);
    let mut beside: Vec<u32> = own.iter().flat_map(|&f| edges_of(f)).flat_map(faces_of).filter(|f| !own.contains(f)).collect();
    beside.sort_unstable();
    beside.dedup();
    // A figure a person could have typed: no tail of rounding.
    let say = |v: Vec3| [v.x, v.y, v.z].map(|x| libm::round(x * 1e9) / 1e9 + 0.0);
    if of.round {
        let shaft = beside.iter().find_map(|&f| if let (Surface::Cylinder { f, .. }, false) = (b.faces[f as usize].surface, b.faces[f as usize].reversed) { Some(f) } else { None });
        return shaft.map(|f| (say(f.o), say(f.z))).ok_or_else(|| String::from(NO_ROUND));
    }
    let across = of.x.cross(of.y);
    let mut best: Option<(f64, Vec3, Vec3)> = None;
    for &f in beside.iter().filter(|&&f| matches!(b.faces[f as usize].surface, Surface::Plane { f } if f.z.cross(across).mag() < 1e-9)) {
        for e in edges_of(f).filter(|&e| !faces_of(e).any(|g| own.contains(&g))) {
            if let Curve::Circle { f, r } = b.edges[e as usize].curve {
                if best.is_none_or(|x| r > x.0 + 1e-9) {
                    best = Some((r, f.o, f.z));
                }
            }
        }
    }
    best.map(|(_, o, z)| (say(o), say(z))).ok_or_else(|| String::from(NO_ROUND))
}

const NO_ROUND: &str = "a ring goes round a round edge of the flat it is on, and that flat has none but its own; type how many and the spacing (4,20), or \
                        write the ring in the document (kind=circular)";

/// `count,spacing` or `count,spacing,count2,spacing2`; None while it is not one yet.
pub fn parse(buf: &str) -> Option<((u32, f64), Option<(u32, f64)>)> {
    let p: alloc::vec::Vec<&str> = buf.split(',').collect();
    let one = |n: &str, d: &str| Some((n.parse::<u32>().ok().filter(|n| *n > 0)?, d.parse::<f64>().ok().filter(|d| d.is_finite() && *d != 0.0)?));
    match p[..] {
        [n, d] => Some((one(n, d)?, None)),
        [n, d, m, e] => Some((one(n, d)?, Some(one(m, e)?))),
        _ => None,
    }
}

/// The view's key: `g` opens the tool (with a body and no pull or sketch); while it is open, the figures, Backspace, Enter, Esc.
pub fn key<X: Face>(view: &mut View<X>, model: &Model, k: &str) -> Option<bool> {
    if k == "g" && view.grid.is_none() {
        let d = &view.design;
        if d.pull.is_some() || d.face.is_some() || view.shell.is_some() || view.fillet.is_some() || view.hole.is_some() || view.study.open || d.body.is_none() {
            return None;
        }
        let (x, y) = view.cursor;
        let mut tool = GridTool { of: None, buffer: String::new(), note: None };
        match pick(view, model, x, y) {
            Some(Ok(of)) => tool.of = Some(of),
            Some(Err(n)) => tool.note = Some(n),
            None => {}
        }
        view.grid = Some(tool);
        return Some(true);
    }
    let tool = view.grid.as_mut()?;
    match FieldKey::of(k) {
        Some(FieldKey::Escape) => view.grid = None,
        Some(FieldKey::Enter) => commit(view),
        Some(FieldKey::Backspace) => {
            tool.buffer.pop();
            tool.note = None;
        }
        _ => {
            let c = field_char(k)?;
            if matches!(c, 'f' | 'F' | 'w' | 'b') {
                return Some(false); // the edge, shell and hole tools stay shut under this one
            }
            if !(c.is_ascii_digit() || matches!(c, '.' | ',' | '-')) {
                return None;
            }
            tool.buffer.push(c);
            tool.note = None;
        }
    }
    Some(true)
}

/// The view's press: with the tool open, a bare pick re-picks what it repeats.
pub fn press<X: Face>(view: &mut View<X>, model: &Model, button: Button, mods: u8, x: f64, y: f64) -> Option<bool> {
    view.grid.as_ref()?;
    if view.preset.resolve(button, mods) != Action::Pick {
        return None;
    }
    let got = pick(view, model, x, y);
    let tool = view.grid.as_mut()?;
    match got {
        Some(Ok(of)) => (tool.of, tool.note) = (Some(of), None),
        Some(Err(n)) => tool.note = Some(n),
        None => return Some(false),
    }
    Some(true)
}

/// Enter: the statement recorded and the body drawn from the document's replay, or the sentence.
fn commit<X: Face>(view: &mut View<X>) {
    let Some(tool) = view.grid.clone() else { return };
    let said = match (&tool.of, parse(&tool.buffer)) {
        (None, _) => Err(String::from(POINT)),
        // SLOT (SR1754): a count alone is a ring.
        (Some(of), None) if tool.buffer.parse::<u32>().is_ok_and(|n| n >= 2) => {
            let n = tool.buffer.parse::<u32>().unwrap_or(2);
            let body = view.design.body.as_ref().and_then(|b| b.breps.get(of.at.brep as usize));
            match body.ok_or_else(|| String::from(POINT)).and_then(|b| ring_axis(&view.design.journal.doc, b, of)) {
                _ if n > MAX_PATTERN_COUNT => Err(format!("{n} of them; a pattern takes at most {MAX_PATTERN_COUNT}")),
                Err(e) => Err(e),
                Ok((axis_o, axis_d)) => view.design.journal.record_grid(of.id.clone(), PatternKind::Circular { axis_o, axis_d, angle: None }, n),
            }
        }
        (_, None) => Err(String::from("type how many and the spacing in mm (4,20), and for rows how many and theirs (4,20,3,15)")),
        (Some(of), Some((_, Some(_)))) if of.round => Err(String::from("a hole in a round face repeats along the shaft only; type how many and the spacing (4,20)")),
        (Some(of), Some(((n, d), rows))) => {
            let all = n as u64 * rows.map_or(1, |r| r.0) as u64;
            if all < 2 {
                Err(String::from("one is the feature itself; type how many there are to be, this one counted"))
            } else if all > MAX_PATTERN_COUNT as u64 {
                Err(format!("{all} of them; a pattern takes at most {MAX_PATTERN_COUNT}"))
            } else {
                // A minus sign turns the direction: the statement's spacing stays a length.
                let way = |v: Vec3, d: f64| {
                    let s = d.signum();
                    [v.x * s + 0.0, v.y * s + 0.0, v.z * s + 0.0]
                };
                let rows = rows.map(|(m, e)| Rows { dir: way(of.y, e), spacing: e.abs(), count: m });
                view.design.journal.record_grid(of.id.clone(), PatternKind::Linear { dir: way(of.x, d), spacing: d.abs(), rows }, n)
            }
        }
    };
    match said {
        Ok(r) => {
            view.design.body = r.body;
            view.picked = None;
            view.grid = None;
        }
        Err(n) => {
            if let Some(t) = view.grid.as_mut() {
                t.note = Some(n);
            }
        }
    }
}

/// The typed figures at the feature, a refusal's sentence under them.
pub fn overlay<X: Face>(view: &View<X>, fr: &mut Raster) {
    let Some(tool) = view.grid.as_ref() else { return };
    let col = rgba(ACTIVE);
    match tool.of.as_ref().and_then(|o| view.project_f64(o.at.at).map(|p| (o, p))) {
        Some((o, (x, y))) => raster::text(fr, &format!("GRID OF {} = {}", o.id.to_uppercase(), tool.buffer), x as f32 + 6.0, y as f32 - 14.0, col),
        None => raster::text(fr, "POINT AT WHAT THE GRID REPEATS", 6.0, 20.0, col),
    }
    crate::shell::sentence(fr, tool.note.as_deref());
}
