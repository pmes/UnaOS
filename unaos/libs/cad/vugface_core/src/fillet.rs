// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Vug — shared-core (the face core; moved from vessels/vug-view by VUGFACECORE2, SR1327) — the edge tool (VUGFACEFILLET, LEDGER SR511): an
//! edge of the body picked under the cursor, a typed radius (or two chamfer distances), brep_core's `fillet` / `chamfer` on Enter; holds no
//! geometry (the Breps are the design's Body, re-tessellated through extrude.rs `Body::from_breps`).
//!
//! The pick: the cursor ray's triangle (`View::hit` on the shown model) names its brep face (`Body::face_of`); every
//! edge of that face's loops is projected (`View::project_f64`: a line by its two vertices, a curve by 16 samples of
//! `Curve::point`) and the nearest within `SNAP_PX` (8 px) is the edge, kept by its `Id` and its persistent `Name` (the
//! Name is what doc_core's `fillet` statement writes). `f` opens Fillet at the edge under the cursor, Shift+f (`F`)
//! Chamfer; a click re-picks; the value is typed through the SR494 road (sketch.rs `type_into`: digits, one `.`, a
//! leading `-`, Backspace), a chamfer taking `d1,d2` (one value for both); Enter commits on the Body's Brep and
//! re-tessellates, Esc cancels. A refusal is shown in the words a document says it in, its place marked `!` at the
//! edge (a corner's at its vertex), the body unchanged and the tool left open. The commit writes `fillet f<n> on=<feature>
//! edges=[[..]] r=` (chamfer `c<n> d1= d2=`) through journal.rs `Journal::record_edit` (VUGFACETREEFILLET, SR518).

use crate::extrude::Body;
use crate::model::Model;
use crate::raster::{self, Frame as Raster, rgba};
use crate::sketch::{ACTIVE, REFUSED, SNAP_PX, refusal_word};
use crate::view::{Action, Button, Face, View};
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use brep_core::{Brep, Curve, Entity, Id, Name, Refusal};

/// Samples per curved edge for the pick and the highlight.
const SAMPLES: usize = 16;

/// Fillet (`f`) or chamfer (Shift+f).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Fillet,
    Chamfer,
}

/// The picked edge: the Brep it is in (an index in `Body::breps`), its Id and persistent Name, its points (world mm)
/// for the highlight.
#[derive(Clone, Debug, PartialEq)]
pub struct Picked {
    pub brep: u32,
    pub edge: Id,
    pub name: Name,
    pub pts: Vec<[f64; 3]>,
}

/// A refusal shown at a world point.
#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub text: String,
    pub at: [f64; 3],
}

/// The open edge tool: its mode, the edge (none until one is picked), the typed text, the last refusal.
#[derive(Clone, Debug, PartialEq)]
pub struct EdgeTool {
    pub mode: Mode,
    pub edge: Option<Picked>,
    pub buffer: String,
    pub note: Option<Note>,
}

fn xyz(p: brep_core::Vec3) -> [f64; 3] {
    [p.x, p.y, p.z]
}

/// An edge as points: a line by its two vertices, any other curve sampled over [t0, t1].
fn edge_points(b: &Brep, e: u32) -> Vec<[f64; 3]> {
    let ed = &b.edges[e as usize];
    match ed.curve {
        Curve::Line { .. } => vec![xyz(b.vertices[ed.v[0] as usize].p), xyz(b.vertices[ed.v[1] as usize].p)],
        _ => (0..=SAMPLES).map(|k| xyz(ed.curve.point(ed.t0 + (ed.t1 - ed.t0) * k as f64 / SAMPLES as f64))).collect(),
    }
}

/// The middle of an edge's points (a line's midpoint, a curve's middle sample).
fn midpoint(pts: &[[f64; 3]]) -> [f64; 3] {
    match pts.len() {
        0 => [0.0; 3],
        2 => [0, 1, 2].map(|k| 0.5 * (pts[0][k] + pts[1][k])),
        n => pts[n / 2],
    }
}

/// The distance in pixels from `p` to the segment a-b.
fn seg_dist(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l2 = dx * dx + dy * dy;
    let t = if l2 > 0.0 { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / l2).clamp(0.0, 1.0) } else { 0.0 };
    libm::hypot(p.0 - a.0 - t * dx, p.1 - a.1 - t * dy)
}

/// The edge under (x, y): the brep face of the triangle the ray hits on `model` (the shown model, the body's), then
/// the nearest edge of that face's loops within `SNAP_PX` on the surface.
pub fn edge_at<X: Face>(view: &View<X>, model: &Model, body: &Body, x: f64, y: f64) -> Option<Picked> {
    let (_, tri) = view.hit(model, x, y)?;
    let &(k, fid) = body.face_of.get(tri as usize)?;
    let b = body.breps.get(k as usize)?;
    let Some(Entity::Face(fi)) = b.find(fid) else { return None };
    let mut best: Option<(f64, u32)> = None;
    for l in b.face_loops(fi) {
        for &ce in &b.loops[l as usize].coedges {
            let e = b.coedges[ce as usize].edge;
            let scr: Option<Vec<(f64, f64)>> = edge_points(b, e).into_iter().map(|p| view.project_f64(p)).collect();
            let Some(scr) = scr else { continue };
            let d = scr.windows(2).map(|w| seg_dist((x, y), w[0], w[1])).fold(f64::INFINITY, f64::min);
            if d <= SNAP_PX && best.map_or(true, |(bd, _)| d < bd) {
                best = Some((d, e));
            }
        }
    }
    let (_, e) = best?;
    let ed = &b.edges[e as usize];
    Some(Picked { brep: k, edge: ed.id, name: ed.name, pts: edge_points(b, e) })
}

/// A brep_core refusal as a note: the sentence a document says for one too large (EDGE-TOOL-LETTERS, SR1694), a named contact's or
/// construction's own words, any other by its name; at the edge, a corner's at its vertex.
fn refusal_note(r: &Refusal, b: &Brep, e: &Picked) -> Note {
    let mid = midpoint(&e.pts);
    match *r {
        Refusal::RadiusTooLarge { max, .. } => Note { text: doc_core::too_large_words(max), at: mid },
        Refusal::CornerNotBlended { vertex, reason } => {
            // VUGBREPCORNER (SR512) composed: the corner's reason rides the note.
            let at = match b.find(vertex) {
                Some(Entity::Vertex(i)) => xyz(b.vertices[i as usize].p),
                _ => mid,
            };
            Note { text: format!("CornerNotBlended {reason}"), at }
        }
        Refusal::Unsupported(what) => Note { text: format!("Unsupported: {what}"), at: mid },
        Refusal::RimBlocked { .. } => Note { text: String::from(brep_core::RIM_BLOCKED), at: mid },
        Refusal::Contact { what, .. } => Note { text: r.sentence().unwrap_or_else(|| format!("Contact: {what}")), at: mid },
        _ => Note { text: refusal_word(&format!("{r:?}")), at: mid },
    }
}

/// The view's key, first (before the sketch face): `f` / `F` open the tool at the edge under the cursor (with a body
/// and no pull); while it is open, the typed value, `,` (chamfer), Backspace, Enter, Esc. Other keys fall through.
pub fn key<X: Face>(view: &mut View<X>, model: &Model, k: &str) -> Option<bool> {
    if matches!(k, "f" | "F") {
        if view.design.pull.is_some() {
            return None;
        }
        let body = view.design.body.as_ref()?;
        let (x, y) = view.cursor;
        let edge = edge_at(view, model, body, x, y);
        let mode = if k == "F" { Mode::Chamfer } else { Mode::Fillet };
        view.fillet = Some(EdgeTool { mode, edge, buffer: String::new(), note: None });
        return Some(true);
    }
    let tool = view.fillet.as_mut()?;
    use crate::sketch::FieldKey;
    let fk = FieldKey::of(k); // VUGFACEFIELDKEYSREST (SR605): the one key-name table, read once
    if fk == Some(FieldKey::Escape) {
        view.fillet = None;
        return Some(true);
    }
    if fk == Some(FieldKey::Enter) {
        commit(view);
        return Some(true);
    }
    let back = fk == Some(FieldKey::Backspace);
    let ch = crate::sketch::field_char(k); // VUGFACEFIELDKEYSREST (SR605): the one typed char
    // VUGFACETREEEDITR (SR528): THE pair road (journal.rs `type_pair`, the panel's too); a `,` is always consumed here.
    if !crate::journal::type_pair(&mut tool.buffer, ch, back, tool.mode == Mode::Chamfer) && ch != Some(',') {
        return None;
    }
    tool.note = None;
    Some(true)
}

/// The view's press, first: with the tool open, a bare pick re-picks the edge under the cursor (consumed).
pub fn press<X: Face>(view: &mut View<X>, model: &Model, button: Button, mods: u8, x: f64, y: f64) -> Option<bool> {
    view.fillet.as_ref()?;
    if view.preset.resolve(button, mods) != Action::Pick {
        return None;
    }
    let edge = view.design.body.as_ref().and_then(|b| edge_at(view, model, b, x, y));
    let tool = view.fillet.as_mut()?;
    let changed = edge.is_some() && edge != tool.edge;
    if edge.is_some() {
        tool.edge = edge;
        tool.note = None;
    }
    Some(changed)
}

/// Enter: parse r (or d1[,d2]), run brep_core's `fillet` / `chamfer` on the picked edge's Brep, and on success put the
/// re-tessellated Body in place (the tool closes, the stale triangle pick clears); a refusal is a note, the body kept.
fn commit<X: Face>(view: &mut View<X>) {
    let tol = geom_core::Tol::DEFAULT;
    let Some(tool) = view.fillet.as_ref() else { return };
    let Some(edge) = tool.edge.clone() else { return };
    let Some((d1, d2)) = crate::journal::parse_pair(&tool.buffer) else { return }; // VUGFACETREEEDITR (SR528): THE pair parse
    let vals: Vec<f64> = core::iter::once(d1).chain(d2).collect();
    let mode = tool.mode;
    let pieces; // RIM-OPENED (SR1752): how many pieces the picked rim is in
    let word: Result<String, String>; // VUGFACECUT (SR1343): minted on the source brep, below
    let outcome: Result<Body, Note> = {
        let Some(body) = view.design.body.as_ref() else { return };
        let Some(src) = body.breps.get(edge.brep as usize) else { return };
        word = source_word(&view.design.journal.doc, src, edge.edge);
        pieces = brep_core::rim_pieces(src, edge.edge, tol);
        let got = match mode {
            Mode::Fillet => brep_core::fillet(src, &[edge.edge], vals[0], tol),
            Mode::Chamfer => brep_core::chamfer(src, &[edge.edge], vals[0], *vals.get(1).unwrap_or(&vals[0]), tol),
        };
        match got {
            Ok(nb) => {
                let mut breps = body.breps.clone();
                breps[edge.brep as usize] = nb;
                Body::from_breps(breps, tol).map_err(|e| Note { text: e, at: midpoint(&edge.pts) })
            }
            Err(r) => {
                Err(refusal_note(&r, src, &edge))
            }
        }
    };
    match outcome {
        Ok(b) => {
            view.design.body = Some(b); if record(view, mode, &edge, &vals, word) { if pieces > 1 { view.design.journal.note = Some(doc_core::rim_words(pieces, mode == Mode::Chamfer)); } redraw(view); } // VUGFACETREEFILLET (SR518): the committed edit is a statement; VUGFACECUT (SR1343): its source word, and the body drawn is the document's replay
            view.picked = None;
            view.fillet = None;
        }
        Err(n) => {
            if let Some(t) = view.fillet.as_mut() {
                t.note = Some(n);
            }
        }
    }
}

/// The edge in the accent (two pixels wide), the typed value at it, a refusal's sentence at the top left and its place marked, in the
/// refusal colour. The bitmap font is capitals: every word drawn is one (SR1694).
pub fn overlay<X: Face>(view: &View<X>, fr: &mut Raster) {
    let Some(tool) = view.fillet.as_ref() else { return };
    let scr = |p: [f64; 3]| view.project_f64(p).map(|(x, y)| (x as f32, y as f32));
    let col = rgba(ACTIVE);
    match &tool.edge {
        Some(e) => {
            let pts: Option<Vec<(f32, f32)>> = e.pts.iter().map(|&p| scr(p)).collect();
            if let Some(pts) = pts {
                for w in pts.windows(2) {
                    raster::line(fr, w[0], w[1], col);
                    raster::line(fr, (w[0].0, w[0].1 + 1.0), (w[1].0, w[1].1 + 1.0), col);
                }
            }
            if let Some((x, y)) = scr(midpoint(&e.pts)) {
                let label = match tool.mode {
                    Mode::Fillet => format!("R={}", tool.buffer),
                    Mode::Chamfer => format!("D={}", tool.buffer),
                };
                raster::text(fr, &label, x + 6.0, y - 14.0, col);
            }
        }
        None => raster::text(fr, "PICK AN EDGE", 6.0, 20.0, col),
    }
    if let Some(n) = &tool.note {
        if let Some((x, y)) = scr(n.at) {
            raster::text(fr, "!", x + 6.0, y + 4.0, rgba(REFUSED));
        }
        crate::shell::sentence(fr, Some(&n.text));
    }
}

// ---- VUGFACETREEFILLET (SR518): the committed edit enters the document ----
// VUGFACECUT (LEDGER SR1343, VUG-FACE-EDGE-REF): the edge is recorded by its SOURCE word (doc_core's `edge_word` of
// brep_core's `Brep::edge_ref`, minted on the brep the edge was picked on), a `Stmt::Referenced`, so an upstream sketch
// edit keeps the edit on the edge the person put it on; the index word only when the reference cannot mint or spell
// (the journal's note says so: `index word: <why>`).

/// The source word of edge `id` of `b` in `doc`'s ids, or why there is none (`Ambiguous`, `NotManifold`, ..., `no
/// entity` when a source names no entity statement of the document).
pub fn source_word(doc: &doc_core::Doc, b: &Brep, id: Id) -> Result<String, String> {
    let Some(Entity::Edge(e)) = b.find(id) else { return Err(String::from("no edge")) };
    // RIM-OPENED (SR1752): one arc of a rim something has cut is the rim, and so is its word.
    if let Some(w) = b.rim_ref(e, geom_core::Tol::DEFAULT).and_then(|r| doc_core::edge_word(doc, &r)) {
        return Ok(w);
    }
    let r = b.edge_ref(e).map_err(|n| {
        let t = format!("{n:?}");
        String::from(t.split(|c: char| !c.is_ascii_alphanumeric()).next().unwrap_or_default())
    })?;
    doc_core::edge_word(doc, &r).ok_or_else(|| String::from("no entity"))
}

/// The committed fillet / chamfer as a doc_core statement on the picked edge (its source word, else its Name), handed
/// to the journal, which names its id and its `on` feature from the edge's Body index.
fn record<X: Face>(view: &mut View<X>, mode: Mode, edge: &Picked, vals: &[f64], word: Result<String, String>) -> bool {
    let Some(&d1) = vals.first() else { return false };
    let edit = |edges: Vec<Name>| match mode {
        Mode::Fillet => doc_core::Stmt::Fillet { id: String::new(), on: String::new(), edges, r: d1 },
        Mode::Chamfer => doc_core::Stmt::Chamfer { id: String::new(), on: String::new(), edges, d1, d2: *vals.get(1).unwrap_or(&d1) },
    };
    let (stmt, why) = match word {
        Ok(w) => (doc_core::Stmt::Referenced { edit: alloc::boxed::Box::new(edit(Vec::new())), edges: vec![w] }, None),
        Err(why) => (edit(vec![edge.name]), Some(why)),
    };
    if view.design.journal.record_edit(edge.brep, stmt).is_none() {
        return false;
    }
    if let Some(why) = why {
        view.design.journal.note = Some(format!("index word: {why}"));
    }
    true
}

/// VUGFACECUT (SR1343): after a commit through the face the bodies drawn are doc_core's `Replay::bodies` of the document
/// (the journal's regenerate), so every slot id a later edit reads is the document's; the edit's own Brep stays drawn
/// when the document does not regenerate (it then names the refusal in the note).
fn redraw<X: Face>(view: &mut View<X>) {
    let note = view.design.journal.note.clone();
    match view.design.journal.restore() {
        Ok(r) => view.design.body = r.body,
        Err(e) => view.design.journal.note = Some(e),
    }
    if view.design.journal.note.is_none() {
        view.design.journal.note = note;
    }
}
