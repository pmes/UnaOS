// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Vug — shared-core (the face core) — the shell tool (SHELL, LEDGER SR1553): a wall thickness from the body in
//! one command. Holds no geometry: brep_core's `shell` makes the solid, doc_core's `shell` statement records it.
//!
//! `w` (wall) opens the tool at the face under the cursor (the cursor ray's triangle names its brep face,
//! `Body::face_of`); a click re-picks the face; the wall is typed through the one pair road (journal.rs `type_pair`:
//! digits, one `.`, Backspace); Enter runs brep_core `shell` on the Body's Brep with that face open and re-tessellates;
//! Esc cancels. A refusal is shown at the face as the sentence a person acts on (brep_core `shell_words`, every face
//! spelled by its document word: "the rounded face [..] has radius 5.000 mm; a 5.000 mm wall leaves nothing inside it:
//! use a wall under 5.000 mm"), the body unchanged and the tool left open. The commit writes `shell sh<n> on=<feature>
//! t=<mm> open=<face word>` through journal.rs `Journal::record_edit`.

use crate::extrude::Body;
use crate::model::Model;
use crate::raster::{self, Frame as Raster, rgba};
use crate::sketch::{ACTIVE, REFUSED};
use crate::view::{Action, Button, Face, View};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use brep_core::{Brep, Entity, Id};

/// The picked face: the Brep it is in (an index in `Body::breps`), its Id, and a point on it (world mm) where the
/// typed wall and a refusal are drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct PickedFace {
    pub brep: u32,
    pub face: Id,
    pub at: [f64; 3],
}

/// The open shell tool: the face (none until one is picked), the typed wall, the last refusal's sentence.
#[derive(Clone, Debug, PartialEq)]
pub struct ShellTool {
    pub face: Option<PickedFace>,
    pub buffer: String,
    pub note: Option<String>,
}

/// The face under (x, y): the brep face of the triangle the ray hits on `model` (the shown model, the body's), at the
/// point the ray hits.
pub fn face_at<X: Face>(view: &View<X>, model: &Model, body: &Body, x: f64, y: f64) -> Option<PickedFace> {
    let (p, tri) = view.hit(model, x, y)?;
    let &(k, fid) = body.face_of.get(tri as usize)?;
    Some(PickedFace { brep: k, face: fid, at: [p.x as f64, p.y as f64, p.z as f64] })
}

/// The document word of face `id` of `b` (doc_core's spelling of brep_core's `face_ref`), else `face <n>`.
fn word_of(doc: &doc_core::Doc, b: &Brep, id: Id) -> String {
    let Some(Entity::Face(f)) = b.find(id) else { return format!("face {}", id.0) };
    b.face_ref(f).ok().and_then(|r| doc_core::face_word(doc, &r)).map(|w| String::from(w.trim_start_matches('[').trim_end_matches(']'))).unwrap_or_else(|| format!("face {}", id.0))
}

/// What the person reads for a refusal of `shell` on `b`: brep_core's `shell_words`, every face by its document word;
/// a refusal that is not the shell's own (the validator's) by its name.
pub fn refusal_words(doc: &doc_core::Doc, b: &Brep, r: &brep_core::Refusal) -> String {
    brep_core::shell_words(r, &|id| word_of(doc, b, id)).unwrap_or_else(|| crate::sketch::refusal_word(&format!("{r:?}")))
}

/// The view's key, first: `w` opens the tool at the face under the cursor (with a body and no pull); while it is open,
/// the typed wall, Backspace, Enter, Esc. Other keys fall through.
pub fn key<X: Face>(view: &mut View<X>, model: &Model, k: &str) -> Option<bool> {
    if k == "w" && view.shell.is_none() {
        if view.design.pull.is_some() {
            return None;
        }
        let body = view.design.body.as_ref()?;
        let (x, y) = view.cursor;
        let face = face_at(view, model, body, x, y);
        view.shell = Some(ShellTool { face, buffer: String::new(), note: None });
        return Some(true);
    }
    let tool = view.shell.as_mut()?;
    use crate::sketch::FieldKey;
    let fk = FieldKey::of(k);
    if fk == Some(FieldKey::Escape) {
        view.shell = None;
        return Some(true);
    }
    if fk == Some(FieldKey::Enter) {
        commit(view);
        return Some(true);
    }
    let back = fk == Some(FieldKey::Backspace);
    let ch = crate::sketch::field_char(k);
    if !crate::journal::type_pair(&mut tool.buffer, ch, back, false) {
        return None;
    }
    tool.note = None;
    Some(true)
}

/// The view's press, first: with the tool open, a bare pick re-picks the face under the cursor (consumed).
pub fn press<X: Face>(view: &mut View<X>, model: &Model, button: Button, mods: u8, x: f64, y: f64) -> Option<bool> {
    view.shell.as_ref()?;
    if view.preset.resolve(button, mods) != Action::Pick {
        return None;
    }
    let face = view.design.body.as_ref().and_then(|b| face_at(view, model, b, x, y));
    let tool = view.shell.as_mut()?;
    let changed = face.is_some() && face != tool.face;
    if face.is_some() {
        tool.face = face;
        tool.note = None;
    }
    Some(changed)
}

/// Enter: parse t, run brep_core's `shell` on the picked face's Brep; on success the re-tessellated Body is put in place
/// and the statement recorded (the tool closes); a refusal is the tool's note, the body kept.
fn commit<X: Face>(view: &mut View<X>) {
    let tol = geom_core::Tol::DEFAULT;
    let Some(tool) = view.shell.as_ref() else { return };
    let Some(face) = tool.face.clone() else { return };
    let Some((t, _)) = crate::journal::parse_pair(&tool.buffer) else { return };
    let doc = &view.design.journal.doc;
    let outcome: Result<(Body, Option<String>), String> = {
        let Some(body) = view.design.body.as_ref() else { return };
        let Some(src) = body.breps.get(face.brep as usize) else { return };
        let open = match src.find(face.face) {
            Some(Entity::Face(f)) => src.face_ref(f).ok().and_then(|r| doc_core::face_word(doc, &r)),
            _ => None,
        };
        match brep_core::shell(src, face.face, t, tol) {
            Ok(nb) => {
                let mut breps = body.breps.clone();
                breps[face.brep as usize] = nb;
                Body::from_breps(breps, tol).map(|b| (b, open))
            }
            Err(r) => Err(refusal_words(doc, src, &r)),
        }
    };
    match outcome {
        Ok((b, open)) => {
            view.design.body = Some(b);
            let recorded = match open {
                Some(w) => view.design.journal.record_edit(face.brep, doc_core::Stmt::Shell { id: String::new(), on: String::new(), t, open: w }).is_some(),
                None => {
                    view.design.journal.note = Some(String::from("the open face has no word in this document: the shell is drawn, not recorded"));
                    false
                }
            };
            if recorded {
                redraw(view);
            }
            view.picked = None;
            view.shell = None;
        }
        Err(n) => {
            if let Some(tl) = view.shell.as_mut() {
                tl.note = Some(n);
            }
        }
    }
}

/// After a recorded commit the bodies drawn are doc_core's replay of the document (the journal's regenerate).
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

/// The typed wall at the face (`wall=<t>`, or "pick a face"), a refusal's sentence under it in the refusal colour.
pub fn overlay<X: Face>(view: &View<X>, fr: &mut Raster) {
    let Some(tool) = view.shell.as_ref() else { return };
    let col = rgba(ACTIVE);
    let at = tool.face.as_ref().and_then(|f| view.project_f64(f.at));
    // The bitmap font is capitals (the study screen paints the same way).
    match at {
        Some((x, y)) => raster::text(fr, &format!("WALL={}", tool.buffer), x as f32 + 6.0, y as f32 - 14.0, col),
        None => raster::text(fr, "PICK THE FACE TO OPEN", 6.0, 20.0, col),
    }
    sentence(fr, tool.note.as_deref());
}

/// A tool's refusal as the sentence it says (the shell tool's, the hole tool's SR1560).
pub(crate) fn sentence(fr: &mut Raster, note: Option<&str>) {
    let Some(n) = note else { return };
    // The sentence from the top left, wrapped at the frame's width (8 px a character), a line per clause.
    let cols = ((fr.width as usize).saturating_sub(12) / 8).max(20);
    let mut y = 36.0;
    for clause in n.to_uppercase().split("; ") {
        for line in wrap(clause, cols) {
            raster::text(fr, &line, 6.0, y, rgba(REFUSED));
            y += 14.0;
        }
    }
}

/// `s` broken at spaces into lines of at most `cols` characters (a longer word stands alone).
fn wrap(s: &str, cols: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    for w in s.split(' ') {
        if !cur.is_empty() && cur.chars().count() + 1 + w.chars().count() > cols {
            out.push(core::mem::take(&mut cur));
        }
        if !cur.is_empty() {
            cur.push(' ');
        }
        cur.push_str(w);
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}
