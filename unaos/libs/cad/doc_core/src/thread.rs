// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Vug (CODEX §2, 3D) — shared-core: doc_core, the cosmetic thread (THREAD-CALLOUT, LEDGER SR1671).
//!
//! `thread <id> on=<body> face=<word> std=M8 [pitch=<mm>] [length=<mm> at=[x y z]] [class=6g]`: a note that the round face `face` of
//! `on`'s finished body carries an ISO metric thread. NO GEOMETRY: the body, its volume, its mesh and its STEP file are the plain
//! cylinder's; a face draws the note as a fine line with its words beside it, and a study says that the thread is not modelled.
//!
//! WHAT IT CHECKS. A shaft must be the thread's own diameter d; a hole between the minor diameter and the tap drill ([`tap`]),
//! both counted; else it is refused with the figure wanted. TAP-DRILL (LEDGER SR1990): the tap drill is d - P, and where P is 1.25 the next tenth up, 6.8 mm for
//! M8, as the drill charts give it (recalled). The largest minor diameter a class allows (ISO 965) is not held here, so no hole is checked against it. The line stands at the BASIC MINOR DIAMETER of the ISO basic profile (its D1),
//! d - 2 (5/8) (sqrt(3) / 2) P = d - 1.0825 P: the crest of a nut's thread, not a bolt's root, which is deeper (d - 1.2269 P).
//! `pitch=` absent: the coarse pitch. A fine one is given in mm and is one of the size's own (THREADS-FINE, LEDGER SR1692: a table recalled
//! from ISO 261); any other is refused with the ones there are.
//! `length=`: how much of the face is threaded, from the end nearer the point `at`; absent, all of it.
//!
//! THE FIGURES (the sizes and pitches of [`crate::standards`], ISO 262 and ISO 261) are RECALLED, not checked against the documents, and
//! [`Callout::words`] says so.

use crate::{METRIC, Thread, f64_text};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use brep_core::{Brep, Id, Surface, SurfaceKind, Tol, Vec3};
use core::f64::consts::TAU;

/// The statement's own fields (its id, body and face stand beside it).
#[derive(Clone, Debug, PartialEq)]
pub struct Callout {
    /// A name of [`METRIC`].
    pub std: &'static str,
    /// The pitch (mm); None: the coarse one.
    pub pitch: Option<f64>,
    /// How long, and a point at the end it starts from; None: the whole face.
    pub length: Option<(f64, [f64; 3])>,
    /// The tolerance class as written (`6g`, `6H`, `5g6g`).
    pub class: Option<String>,
}

/// The basic minor diameter (D1) of a thread `d` wide of pitch `p`.
pub fn minor(d: f64, p: f64) -> f64 {
    d - 1.25 * (libm::sqrt(3.0) / 2.0) * p
}

/// The widest hole a thread `d` wide of pitch `p` is tapped in: d - p. That ends in .75 where the pitch is 1.25, which no chart gives: they round it up to the next
/// tenth (SR1990, recalled). Where d - p ends in .25 they round down, which is within it.
pub fn tap(d: f64, p: f64) -> f64 {
    d - p + if (p - 1.25).abs() <= 1e-9 { 0.05 } else { 0.0 }
}

/// The coarse thread a round face `d` wide takes: a shaft its own size, a hole the one whose minor diameter and tap drill it lies between.
pub fn fits(d: f64, inside: bool, tol: Tol) -> Option<&'static Thread> {
    METRIC.iter().find(|t| match inside {
        false => (t.nominal_mm - d).abs() <= tol.lin,
        true => d >= minor(t.nominal_mm, t.pitch_mm) - tol.lin && d <= tap(t.nominal_mm, t.pitch_mm) + tol.lin,
    })
}

/// Whether `s` spells a tolerance class: one or two of a digit and a letter, the letters all small (a shaft's) or all capital (a hole's).
pub(crate) fn class_reads(s: &str) -> bool {
    let b = s.as_bytes();
    let pair = |p: &[u8]| p[0].is_ascii_digit() && p[1].is_ascii_alphabetic();
    matches!(b.len(), 2 | 4) && b.chunks(2).all(pair) && b.iter().skip(1).step_by(2).all(|c| c.is_ascii_uppercase() == b[1].is_ascii_uppercase())
}

impl Callout {
    fn row(&self) -> Option<&'static Thread> {
        METRIC.iter().find(|t| t.name == self.std)
    }

    /// The nominal diameter and the pitch (mm).
    pub fn sizes(&self) -> (f64, f64) {
        self.row().map_or((0.0, 0.0), |t| (t.nominal_mm, self.pitch.unwrap_or(t.pitch_mm)))
    }

    /// What a drawing writes beside it: `M8 x 1.25`, `M8 x 1 - 6g`.
    pub fn text(&self) -> String {
        let class = self.class.as_ref().map(|c| format!(" - {c}")).unwrap_or_default();
        format!("{} x {}{class}", self.std, f64_text(self.sizes().1))
    }

    /// The same, and where its figures are from.
    pub fn words(&self) -> String {
        let (d, p) = self.sizes();
        let iso = if self.row().is_some_and(|t| t.pitch_mm == p) { "ISO 262" } else { "ISO 261" };
        format!("{}, minor diameter {} mm ({iso}; recalled, not checked against the standard)", self.text(), f64_text(libm::round(minor(d, p) * 1e3) / 1e3))
    }
}

/// A thread on its body: the statement read against the face it names.
#[derive(Clone, Debug, PartialEq)]
pub struct ThreadOut {
    pub id: String,
    /// The body (its opening statement's id) and the face on it.
    pub on: String,
    pub face: Id,
    /// [`Callout::text`].
    pub text: String,
    /// In a hole's wall (else round a shaft).
    pub inside: bool,
    /// The nominal and the basic minor diameter (mm).
    pub d: f64,
    pub minor: f64,
    pub pitch: f64,
    /// The axis where the thread starts, the way it runs and how far (mm).
    pub o: Vec3,
    pub z: Vec3,
    pub length: f64,
}

/// `c` on face `f` of `b`, or the sentence that says what does not fit.
pub(crate) fn place(id: &str, on: &str, b: &Brep, f: u32, c: &Callout, tol: Tol) -> Result<ThreadOut, String> {
    let face = &b.faces[f as usize];
    let (Surface::Cylinder { f: fr, r }, Some(uv)) = (face.surface, face.uv) else {
        let what = match face.surface.kind() {
            SurfaceKind::Plane => "flat",
            SurfaceKind::Cone => "tapered",
            _ => "curved both ways",
        };
        return Err(format!("a thread goes round a straight shaft or down a straight hole, and that face is {what}; name a round face of one width"));
    };
    if uv.u1 - uv.u0 < TAU - tol.ang {
        return Err("that face goes only part of the way round, and a thread needs all of it; name the wall of a shaft or a hole".to_string());
    }
    let Some(row) = c.row() else { return Err(format!("no size {} in the table (M1.6 to M30)", c.std)) };
    let (d, p) = c.sizes();
    if !core::iter::once(&row.pitch_mm).chain(row.fine()).any(|q| (q - p).abs() <= 1e-9) {
        let fine: Vec<String> = row.fine().iter().map(|q| f64_text(*q)).collect();
        return Err(format!(
            "{} has no pitch of {} mm; it has {} mm (coarse) and {} mm (fine, recalled from ISO 261, not checked against the standard)",
            c.std,
            f64_text(p),
            f64_text(row.pitch_mm),
            fine.join(", ")
        ));
    }
    let (inside, wide, low) = (face.reversed, 2.0 * r, minor(d, p));
    let mm = |x: f64| f64_text(libm::round(x * 1e3) / 1e3);
    let takes = || fits(wide, inside, tol).map(|t| format!(", or call it {}", t.name)).unwrap_or_default();
    if inside {
        if wide < low - tol.lin || wide > tap(d, p) + tol.lin {
            let (lo, hi) = (libm::ceil(low * 1e3 - 1e-6) / 1e3, tap(d, p));
            let why = if hi > d - p + tol.lin { format!(" ({} - {} is {}, and the drill charts give {})", mm(d), mm(p), mm(d - p), mm(hi)) } else { String::new() };
            return Err(format!("{} is tapped in a hole {} to {} mm wide{why}, and this one is {} mm; bore it {} mm{}", c.text(), f64_text(lo), mm(hi), mm(wide), mm(hi), takes()));
        }
    } else if (wide - d).abs() > tol.lin {
        return Err(format!("{} is cut on a shaft {} mm wide, and this one is {} mm; make it {} mm{}", c.text(), mm(d), mm(wide), mm(d), takes()));
    }
    if let Some(k) = &c.class {
        if k.bytes().any(|x| x.is_ascii_uppercase()) != inside {
            let (of, not) = if inside { ("shaft", "hole's are capital, such as 6H") } else { ("hole", "shaft's are small, such as 6g") };
            return Err(format!("class {k} is a {of}'s; a {not}"));
        }
    }
    let all = uv.v1 - uv.v0;
    let (from, up, length) = match c.length {
        None => (uv.v0, true, all),
        Some((l, at)) => {
            if !(l > 0.0) || l > all + tol.lin {
                return Err(format!("the thread is {} mm long and the face {} mm; give a length above 0 and no longer than the face", mm(l), mm(all)));
            }
            let v = (Vec3::new(at[0], at[1], at[2]) - fr.o).dot(fr.z);
            let up = (v - uv.v0).abs() <= (v - uv.v1).abs();
            (if up { uv.v0 } else { uv.v1 }, up, l)
        }
    };
    let z = if up { fr.z } else { -fr.z };
    Ok(ThreadOut { id: id.to_string(), on: on.to_string(), face: face.id, text: c.text(), inside, d, minor: low, pitch: p, o: fr.o + fr.z * from, z, length })
}

/// Whether two threads share a stretch of one face.
pub(crate) fn overlap(a: &ThreadOut, b: &ThreadOut, tol: Tol) -> bool {
    let at = |p: Vec3| (p - a.o).dot(a.z);
    let (x, y) = (at(b.o), at(b.o + b.z * b.length));
    a.on == b.on && a.face == b.face && x.max(y).min(a.length) - x.min(y).max(0.0) > tol.lin
}

/// What a study says of the threads its body carries; None without one.
pub fn study_words(threads: &[String]) -> Option<String> {
    let (one, many) = (threads.len() == 1, threads.join(" and "));
    (!threads.is_empty()).then(|| {
        format!("the {many} thread{} not modelled: the figures are for the plain cylinder, without the thread's notches, where a threaded part is weaker", if one { " is" } else { "s are" })
    })
}
