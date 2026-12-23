// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Vug — shared-core (the face core) — the hole tool (VUG-HOLE-FEATURE, LEDGER SR1560): a hole in one command.
//! Holds no geometry: doc_core's `hole` statement places and cuts it, its sentences say why not.
//!
//! `b` (bore) opens the tool at the face under the cursor, flat or round, its centre the nearest half millimetre (on a round
//! face, along its axis, and the nearest 5 degrees about it) in the frame the statement's `at=` is read in (doc_core `hole::at_of`); a click re-picks. Typed: the diameter in mm (`6.6`) or a thread
//! (`M6`: the ISO 273 medium clearance hole, said to be recalled), then optionally a comma and the depth; with none the hole
//! goes through. SLOT (SR1754): an `x` and a length draws it out (`6.6x20`: 6.6 wide, 20 long over all, along x), a second `x` and an angle
//! turns it (`6.6x20x90`); on a round face it lies along the shaft. Enter commits ONE `hole h<n>` statement through journal/edit.rs `Journal::record_hole`; a refusal is the
//! sentence doc_core says, the body unchanged and the tool left open; Esc cancels. A counterbore, a countersink or another
//! series is typed in the document (`cbore=`, `csink=`, `fit=`), and so is a drill's point (`tip=`).

use crate::raster::{self, Frame as Raster, rgba};
use crate::model::Model;
use crate::shell::{PickedFace, face_at};
use crate::sketch::{ACTIVE, FieldKey, field_char};
use crate::view::{Action, Button, Face, View};
use alloc::format;
use alloc::string::String;
use brep_core::{Entity, Surface, Vec3};
use doc_core::hole::{Head, Hole, Size, at_of};
use doc_core::{Class, METRIC};

/// The centre's grid (mm): a cursor places to the pixel, a person means a round figure.
pub const SNAP_MM: f64 = 0.5;
/// The angle's grid on a round face (degrees): 0, 45 and 90 are on it.
pub const SNAP_DEG: f64 = 5.0;

/// The open hole tool: the face, the hole's `at=`, the typed size, the last refusal's sentence.
#[derive(Clone, Debug, PartialEq)]
pub struct HoleTool {
    pub face: Option<PickedFace>,
    pub at: [f64; 2],
    pub buffer: String,
    pub note: Option<String>,
}

/// The face under (x, y), flat or the outside of a round one (CUT-CROSS, SR1562), and the snapped `at=` there; Err the
/// sentence for a face that takes no hole.
fn pick<X: Face>(view: &View<X>, model: &Model, x: f64, y: f64) -> Option<Result<(PickedFace, [f64; 2]), String>> {
    let body = view.design.body.as_ref()?;
    let p = face_at(view, model, body, x, y)?;
    let b = body.breps.get(p.brep as usize)?;
    let Some(Entity::Face(f)) = b.find(p.face) else { return None };
    let fc = &b.faces[f as usize];
    let round = matches!(fc.surface, Surface::Cylinder { .. });
    if !(matches!(fc.surface, Surface::Plane { .. }) || round && !fc.reversed) {
        return Some(Err(String::from("that face takes no hole; pick a flat face or the outside of a round one")));
    }
    let doc = &view.design.journal.doc;
    let on = crate::journal::live_bodies(doc, &view.design.journal.faults, None).get(p.brep as usize)?.id.clone();
    let at = at_of(doc, &on, b, f, Vec3::new(p.at[0], p.at[1], p.at[2]))?;
    // On a round face the second figure is an angle about its axis.
    let snap = [SNAP_MM, if round { SNAP_DEG } else { SNAP_MM }];
    Some(Ok((p, [0, 1].map(|i| libm::round(at[i] / snap[i]) * snap[i] + 0.0))))
}

/// The typed size and depth: `<mm>` or `M<size>`, then `,<depth>`; None while it is not one yet.
pub fn parse(buf: &str) -> Option<(Size, Option<f64>)> {
    let (a, b) = match buf.split_once(',') {
        Some((a, b)) => (a, Some(b)),
        None => (buf, None),
    };
    let size = match a.strip_prefix(['M', 'm']) {
        Some(n) => Size::Iso { thread: METRIC.iter().find(|t| t.name[1..] == *n)?.name, fit: Class::Medium },
        None => Size::Mm(a.parse::<f64>().ok()?),
    };
    Some((size, match b {
        Some(z) => Some(z.parse::<f64>().ok()?),
        None => None,
    }))
}

/// SLOT (LEDGER SR1754): the typed text without its `x<length>` or `x<length>x<degrees>`, and those two (the angle 0 when not typed). None
/// for a figure that does not read.
pub fn drawn_out(buf: &str) -> Option<(String, Option<[f64; 2]>)> {
    let (a, depth) = buf.split_once(',').map_or((buf, None), |(a, d)| (a, Some(d)));
    let mut p = a.split(['x', 'X']);
    let size = p.next()?;
    let slot = match (p.next(), p.next(), p.next()) {
        (None, ..) => None,
        (Some(l), deg, None) => Some([l.parse::<f64>().ok()?, deg.map_or(Some(0.0), |d| d.parse().ok())?]),
        _ => return None,
    };
    Some((depth.map_or(String::from(size), |d| format!("{size},{d}")), slot))
}

/// The view's key: `b` opens the tool (with a body and no pull); while it is open, the typed size, Backspace, Enter, Esc.
pub fn key<X: Face>(view: &mut View<X>, model: &Model, k: &str) -> Option<bool> {
    if k == "b" && view.hole.is_none() {
        if view.design.pull.is_some() || view.shell.is_some() || view.fillet.is_some() || view.study.open || view.design.body.is_none() {
            return None;
        }
        let (x, y) = view.cursor;
        let mut tool = HoleTool { face: None, at: [0.0; 2], buffer: String::new(), note: None };
        match pick(view, model, x, y) {
            Some(Ok((f, at))) => (tool.face, tool.at) = (Some(f), at),
            Some(Err(n)) => tool.note = Some(n),
            None => {}
        }
        view.hole = Some(tool);
        return Some(true);
    }
    let tool = view.hole.as_mut()?;
    match FieldKey::of(k) {
        Some(FieldKey::Escape) => view.hole = None,
        Some(FieldKey::Enter) => commit(view),
        Some(FieldKey::Backspace) => {
            tool.buffer.pop();
            tool.note = None;
        }
        _ => {
            let c = field_char(k)?;
            if matches!(c, 'f' | 'F' | 'w') {
                return Some(false); // the edge and the shell tools stay shut under this one
            }
            if !(c.is_ascii_digit() || matches!(c, '.' | ',' | 'M' | 'm' | 'x' | 'X')) {
                return None;
            }
            tool.buffer.push(c);
            tool.note = None;
        }
    }
    Some(true)
}

/// The view's press: with the tool open, a bare pick re-picks the face and the centre.
pub fn press<X: Face>(view: &mut View<X>, model: &Model, button: Button, mods: u8, x: f64, y: f64) -> Option<bool> {
    view.hole.as_ref()?;
    if view.preset.resolve(button, mods) != Action::Pick {
        return None;
    }
    let got = pick(view, model, x, y);
    let tool = view.hole.as_mut()?;
    match got {
        Some(Ok((f, at))) => {
            (tool.face, tool.at) = (Some(f), at);
            tool.note = None;
        }
        Some(Err(n)) => tool.note = Some(n),
        None => return Some(false),
    }
    Some(true)
}

/// Enter: the statement recorded and the body drawn from the document's replay, or the sentence.
fn commit<X: Face>(view: &mut View<X>) {
    let Some(tool) = view.hole.clone() else { return };
    let typed = drawn_out(&tool.buffer).and_then(|(b, slot)| parse(&b).map(|(size, depth)| (size, depth, slot)));
    let said = match (&tool.face, typed) {
        (None, _) => Err(String::from("pick the flat face the hole goes into")),
        (_, None) => Err(String::from("type the diameter in mm (6.6) or a thread from M1.6 to M30 (M6), then a comma and the depth if it does not go through; for a slot an x and its whole length (6.6x20), and another x and its angle (6.6x20x90)")),
        (Some(f), Some((size, depth, slot))) => {
            let doc = &view.design.journal.doc;
            let word = view.design.body.as_ref().and_then(|b| b.breps.get(f.brep as usize)).and_then(|b| match b.find(f.face) {
                Some(Entity::Face(k)) => b.face_ref(k).or_else(|_| b.piece_ref(k)).ok().and_then(|r| doc_core::face_word(doc, &r)),
                _ => None,
            });
            match word {
                None => Err(String::from("no word names that face alone in this document; pick another face")),
                Some(w) => view.design.journal.record_hole(f.brep, w, Hole { at: tool.at, size, depth, tip: None, head: Head::Plain, slot }),
            }
        }
    };
    match said {
        Ok(r) => {
            view.design.body = r.body;
            view.picked = None;
            view.hole = None;
        }
        Err(n) => {
            if let Some(t) = view.hole.as_mut() {
                t.note = Some(n);
            }
        }
    }
}

/// The typed size at the hole's centre with what it reads as, a refusal's sentence under it.
pub fn overlay<X: Face>(view: &View<X>, fr: &mut Raster) {
    let Some(tool) = view.hole.as_ref() else { return };
    let col = rgba(ACTIVE);
    let Some(at) = tool.face.as_ref().and_then(|f| view.project_f64(f.at)) else {
        raster::text(fr, "PICK THE FLAT FACE THE HOLE GOES INTO", 6.0, 20.0, col);
        crate::shell::sentence(fr, tool.note.as_deref());
        return;
    };
    let (x, y) = (at.0 as f32 + 6.0, at.1 as f32);
    // The font is capitals; a hole's own text stays as it was typed.
    let (what, typed) = if tool.buffer.contains(['x', 'X']) { ("SLOT", tool.buffer.to_uppercase()) } else { ("HOLE", tool.buffer.clone()) };
    raster::text(fr, &format!("{what}={typed} AT {} {}", doc_core::f64_text(tool.at[0]), doc_core::f64_text(tool.at[1])), x, y - 14.0, col);
    if let Some((size @ Size::Iso { .. }, _)) = drawn_out(&tool.buffer).and_then(|(b, _)| parse(&b)) {
        raster::text(fr, &size.words().to_uppercase(), 6.0, 20.0, col); // whole from the left edge: "recalled" is never cut off
    }
    crate::shell::sentence(fr, tool.note.as_deref());
}
