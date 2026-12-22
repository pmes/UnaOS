// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Vug — shared-core (the face core) — the thread tool and the thread's lines (THREAD-CALLOUT, LEDGER SR1671). Holds no
//! geometry: doc_core's `thread` statement notes it on a face, its sentences say why not.
//!
//! `m` (metric) opens the tool on the round shaft or hole under the cursor and offers the coarse thread it takes, if one: Enter alone
//! notes that. A click re-picks. Typed: another size (`M8`), a fine pitch behind an x (`M8x1`, or `x1` for the offered size), and a
//! length behind a comma when only part of the face is threaded (`M8,20`, or `,20`), which runs from the end nearer the click. Enter
//! commits ONE `thread th<n>` statement; a refusal is a sentence, the document unchanged and the tool left open; Esc cancels. A
//! tolerance class (`class=6g`) is typed in the document.
//!
//! The lines, as a drawing has them: at the basic minor diameter, a thin circle at each end of the thread and a thin line down each side,
//! `M8 X 1.25` beside them. They are laid over the shaded body, which is a plain cylinder there; what the body hides is not drawn.

use crate::model::Model;
use crate::raster::{self, Frame as Raster, rgba};
use crate::shell::{PickedFace, face_at};
use crate::sketch::{ACTIVE, FieldKey, INK, field_char};
use crate::view::{Action, Button, Face, View};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use brep_core::{Entity, Surface, Vec3};
use core::f64::consts::TAU;
use doc_core::METRIC;
use doc_core::thread::{Callout, ThreadOut, fits};

/// The open thread tool: the face, how wide it is and whether it is a hole's, the coarse thread it takes, what is typed, the last
/// refusal's sentence.
#[derive(Clone, Debug, PartialEq)]
pub struct ThreadTool {
    pub face: Option<PickedFace>,
    pub wide: f64,
    pub inside: bool,
    /// The end of the face nearer the click, on its axis.
    pub end: [f64; 3],
    pub offer: Option<&'static str>,
    pub buffer: String,
    pub note: Option<String>,
}

const POINT: &str = "point at the side of a round shaft or the wall of a round hole";

/// The round face under (x, y); Err the sentence for another face.
fn pick<X: Face>(view: &View<X>, model: &Model, x: f64, y: f64) -> Option<Result<ThreadTool, String>> {
    let body = view.design.body.as_ref()?;
    let p = face_at(view, model, body, x, y)?;
    let b = body.breps.get(p.brep as usize)?;
    let Some(Entity::Face(f)) = b.find(p.face) else { return None };
    let fc = &b.faces[f as usize];
    let (Surface::Cylinder { f: fr, r }, Some(uv)) = (fc.surface, fc.uv) else { return Some(Err(String::from(POINT))) };
    let v = (Vec3::new(p.at[0], p.at[1], p.at[2]) - fr.o).dot(fr.z);
    let e = fr.o + fr.z * if v - uv.v0 <= uv.v1 - v { uv.v0 } else { uv.v1 };
    // A figure a person would write: the last bits of a turned axis are not theirs.
    let end = [e.x, e.y, e.z].map(|c| libm::round(c * 1e9) / 1e9 + 0.0);
    let offer = fits(2.0 * r, fc.reversed, view.design.journal.doc.tol).map(|t| t.name);
    Some(Ok(ThreadTool { face: Some(p), wide: 2.0 * r, inside: fc.reversed, end, offer, buffer: String::new(), note: None }))
}

/// `[M<size>][x<pitch>][,<length>]`: the size (the offered one when none is typed), the pitch, the length; None while it is not one yet.
pub fn parse(buf: &str, offer: Option<&'static str>) -> Option<(&'static str, Option<f64>, Option<f64>)> {
    let num = |s: &str| s.parse::<f64>().ok().filter(|v| v.is_finite());
    let (head, length) = match buf.split_once(',') {
        Some((h, l)) => (h, Some(num(l)?)),
        None => (buf, None),
    };
    let (size, pitch) = match head.split_once(['x', 'X']) {
        Some((s, p)) => (s, Some(num(p)?)),
        None => (head, None),
    };
    let std = match size.strip_prefix(['M', 'm']) {
        Some(n) => METRIC.iter().find(|t| t.name[1..] == *n)?.name,
        None if size.is_empty() => offer?,
        None => return None,
    };
    Some((std, pitch, length))
}

/// The view's key: `m` opens the tool (with a body and no pull or sketch); while it is open, what is typed, Backspace, Enter, Esc.
pub fn key<X: Face>(view: &mut View<X>, model: &Model, k: &str) -> Option<bool> {
    if k == "m" && view.thread.is_none() {
        let d = &view.design;
        if d.pull.is_some() || d.face.is_some() || view.shell.is_some() || view.fillet.is_some() || view.hole.is_some() || view.grid.is_some() || view.study.open || d.body.is_none() {
            return None;
        }
        let (x, y) = view.cursor;
        let empty = |note| ThreadTool { face: None, wide: 0.0, inside: false, end: [0.0; 3], offer: None, buffer: String::new(), note };
        view.thread = Some(match pick(view, model, x, y) {
            Some(Ok(t)) => t,
            Some(Err(n)) => empty(Some(n)),
            None => empty(None),
        });
        return Some(true);
    }
    let tool = view.thread.as_mut()?;
    match FieldKey::of(k) {
        Some(FieldKey::Escape) => view.thread = None,
        Some(FieldKey::Enter) => commit(view),
        Some(FieldKey::Backspace) => {
            tool.buffer.pop();
            tool.note = None;
        }
        _ => {
            let c = field_char(k)?;
            if matches!(c, 'f' | 'F' | 'w' | 'b' | 'g') {
                return Some(false); // the other tools stay shut under this one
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

/// The view's press: with the tool open, a bare pick re-picks the face; what was typed stays.
pub fn press<X: Face>(view: &mut View<X>, model: &Model, button: Button, mods: u8, x: f64, y: f64) -> Option<bool> {
    view.thread.as_ref()?;
    if view.preset.resolve(button, mods) != Action::Pick {
        return None;
    }
    let got = pick(view, model, x, y);
    let tool = view.thread.as_mut()?;
    match got {
        Some(Ok(t)) => *tool = ThreadTool { buffer: core::mem::take(&mut tool.buffer), ..t },
        Some(Err(n)) => tool.note = Some(n),
        None => return Some(false),
    }
    Some(true)
}

/// Enter: the statement recorded, or the sentence.
fn commit<X: Face>(view: &mut View<X>) {
    let Some(tool) = view.thread.clone() else { return };
    let said = match (&tool.face, parse(&tool.buffer, tool.offer)) {
        (None, _) => Err(String::from(POINT)),
        (_, None) => Err(String::from("type a size from M1.6 to M30 (M8), a fine pitch behind an x (M8x1), and a length behind a comma if only part is threaded (M8,20)")),
        (Some(f), Some((std, pitch, length))) => {
            let doc = &view.design.journal.doc;
            let word = view.design.body.as_ref().and_then(|b| b.breps.get(f.brep as usize)).and_then(|b| match b.find(f.face) {
                Some(Entity::Face(k)) => b.face_ref(k).or_else(|_| b.piece_ref(k)).ok().and_then(|r| doc_core::face_word(doc, &r)),
                _ => None,
            });
            match word {
                None => Err(String::from("no word names that face alone in this document; pick another face")),
                Some(w) => view.design.journal.record_thread(f.brep, w, Callout { std, pitch, length: length.map(|l| (l, tool.end)), class: None }),
            }
        }
    };
    match said {
        Ok(r) => {
            view.design.body = r.body;
            view.picked = None;
            view.thread = None;
        }
        Err(n) => {
            if let Some(t) = view.thread.as_mut() {
                t.note = Some(n);
            }
        }
    }
}

/// The threads of the document on the drawn body (under every tool's own marks), then the open tool's figures.
pub fn overlay<X: Face>(view: &View<X>, fr: &mut Raster) {
    if !view.study.open {
        for t in &view.design.journal.threads {
            lines(view, fr, t);
        }
    }
    let Some(tool) = view.thread.as_ref() else { return };
    let col = rgba(ACTIVE);
    match tool.face.as_ref().and_then(|f| view.project_f64(f.at)) {
        Some((x, y)) => {
            let what = if tool.inside { "HOLE" } else { "SHAFT" };
            let wide = doc_core::f64_text(libm::round(tool.wide * 1e3) / 1e3);
            raster::text(fr, &format!("THREAD={} ON A {what} {wide} WIDE", if tool.buffer.is_empty() { tool.offer.unwrap_or_default().to_string() } else { tool.buffer.to_uppercase() }), x as f32 + 6.0, y as f32 - 14.0, col);
            // What Enter notes, whole from the left edge: "recalled" is never cut off.
            let says = match parse(&tool.buffer, tool.offer) {
                Some((std, pitch, _)) => Callout { std, pitch, length: None, class: None }.words(),
                None if tool.buffer.is_empty() => "no coarse thread is that wide; type a size and its pitch (M8x1)".to_string(),
                None => String::new(),
            };
            raster::text(fr, &says.to_uppercase(), 6.0, 20.0, col);
        }
        None => raster::text(fr, "POINT AT THE SHAFT OR HOLE THE THREAD GOES ON", 6.0, 20.0, col),
    }
    crate::shell::sentence(fr, tool.note.as_deref());
}

/// What is drawn beside a thread: its size and pitch, in capitals, and its class as it is written (THREADS-FINE, SR1692), for a bolt's `6g`
/// in capitals is a hole's. A class with a letter the screen cannot draw is left out; the document has it.
pub fn drawn(t: &ThreadOut) -> (String, Option<&str>) {
    let (size, class) = t.text.split_once(" - ").map_or((t.text.as_str(), None), |(s, c)| (s, Some(c)));
    (size.to_uppercase(), class.filter(|c| raster::class_drawn(c)))
}

/// One thread's lines and its words.
fn lines<X: Face>(view: &View<X>, fr: &mut Raster, t: &ThreadOut) {
    let col = rgba(INK);
    let eye = Vec3::new(view.camera.eye.x as f64, view.camera.eye.y as f64, view.camera.eye.z as f64);
    let own = view.design.body.as_ref().map(|b| b.face_of.as_slice()).unwrap_or_default();
    let x = t.z.cross(if t.z.x.abs() < 0.7 { Vec3::X } else { Vec3::Y });
    let x = x * (1.0 / x.mag());
    let y = t.z.cross(x);
    let r = t.minor / 2.0;
    // Where a point lands, and whether the eye has it: nothing drawn before it or, round a shaft (whose line lies in the metal, under the
    // surface), the shaft's own side before it, on the half that faces the eye.
    let at = |p: Vec3, faces: bool| -> Option<((f32, f32), bool)> {
        let (px, py) = view.project_f64([p.x, p.y, p.z])?;
        if !(px >= 0.0 && py >= 0.0 && px < fr.width as f64 && py < fr.height as f64) {
            return None;
        }
        let i = py as usize * fr.width as usize + px as usize;
        let (r0, u0) = (view.ray_f64(px, py).1, fr.inv_z[i] as f64);
        let depth = (p.x - eye.x) * r0[0] + (p.y - eye.y) * r0[1] + (p.z - eye.z) * r0[2];
        let depth = depth / (r0[0] * r0[0] + r0[1] * r0[1] + r0[2] * r0[2]);
        let clear = u0 <= 0.0 || depth <= 1.0 / u0 + 0.02 * t.d;
        let skin = !t.inside && faces && own.get(fr.id[i] as usize).is_some_and(|x| x.1 == t.face);
        Some(((px as f32, py as f32), clear || skin))
    };
    let mut runs: Vec<Vec<(Vec3, bool)>> = Vec::new();
    for c in [t.o, t.o + t.z * t.length] {
        runs.push((0..=64).map(|k| {
            let (s, c0) = libm::sincos(TAU * k as f64 / 64.0);
            let n = x * c0 + y * s;
            (c + n * r, n.dot(eye - c) > 0.0)
        }).collect());
    }
    let mid = t.o + t.z * (t.length / 2.0);
    let side = t.z.cross(eye - mid);
    if side.mag() > 1e-3 * (eye - mid).mag() {
        let n = side * (1.0 / side.mag());
        for s in [1.0, -1.0] {
            runs.push((0..=32).map(|k| (t.o + t.z * (t.length * k as f64 / 32.0) + n * (s * r), true)).collect());
        }
    }
    let mut label: Option<(f32, f32)> = None;
    let mut seen: Vec<((f32, f32), (f32, f32))> = Vec::new();
    for run in &runs {
        let pts: Vec<_> = run.iter().map(|&(p, f)| at(p, f)).collect();
        for w in pts.windows(2) {
            if let (Some((a, true)), Some((b, true))) = (w[0], w[1]) {
                seen.push((a, b));
                // The words stand off the thread's rightmost seen point.
                if label.is_none_or(|l| b.0 > l.0) {
                    label = Some(b);
                }
            }
        }
    }
    for (a, b) in seen {
        raster::line(fr, a, b, col);
    }
    if let Some((x, y)) = label {
        let (size, class) = drawn(t);
        raster::text(fr, &size, x + 8.0, y - 4.0, col);
        if let Some(c) = class {
            raster::text(fr, " - ", x + 8.0 * (1 + size.len()) as f32, y - 4.0, col);
            raster::class_text(fr, c, x + 8.0 * (4 + size.len()) as f32, y - 4.0, col);
        }
    }
}
