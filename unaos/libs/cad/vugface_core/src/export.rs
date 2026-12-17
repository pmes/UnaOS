// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Vug (CODEX §2, 3D) — shared-core: EXPORT (LEDGER SR1523), a part leaving the program as a file another
//! program reads. Bytes only: no path is opened, no clock read (the caller hands the STEP time stamp), no host type in a
//! signature, so the host face (vessels/vug-view, which writes the bytes through gneiss_pal's one file writer) and the
//! UnaOS face (its own write call) call the same functions.
//!
//! * [`format_of`]: the format by the path's extension (`.step` / `.stp`: STEP AP214 by step_core; `.stl`: binary STL by
//!   mesh_core), any other refused [`Refusal::Extension`] by name.
//! * [`chosen`]: the body exported, the one under the picked triangle; with none picked the design's only body, else
//!   [`Refusal::NothingSelected`] naming how many there are; a design with none [`Refusal::NoBody`].
//! * [`export`]: the body validated first (brep_core `validate`: an open or invalid body is [`Refusal::Invalid`] with
//!   brep_core's reason), then its bytes and the words the face says, the unit always named. STEP carries the exact f64
//!   geometry (step_core's mm context); STL is triangles in f32 by its own format, tessellated by brep_core under the
//!   face's own chord rule (`extrude::chord_for`), the chord said in the words: the second f32 seam beside the render's
//!   (BP-vug-1), the file a format, never a geometry the program reads back as design.

use crate::extrude::Body;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use brep_core::{Brep, Tol};

/// A file format a part leaves as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// STEP AP214 (ISO 10303-21 clear text), millimetres.
    Step,
    /// Binary STL, millimetres (the format carries no unit: the words say it).
    Stl,
}

/// Why nothing was exported, by name.
#[derive(Clone, Debug, PartialEq)]
pub enum Refusal {
    /// The path's extension is none of .step, .stp, .stl.
    Extension { path: String },
    /// The design has no body.
    NoBody,
    /// Several bodies and none picked.
    NothingSelected { bodies: usize },
    /// The body is open or invalid (brep_core `validate`'s reason), or a writer refused it.
    Invalid { why: String },
}

impl core::fmt::Display for Refusal {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Refusal::Extension { path } => write!(f, "export {path}: the name must end .step, .stp or .stl"),
            Refusal::NoBody => write!(f, "export: the design has no body"),
            Refusal::NothingSelected { bodies } => write!(f, "export: nothing selected: click one of the {bodies} bodies first"),
            Refusal::Invalid { why } => write!(f, "export: the body is not a closed valid solid: {why}"),
        }
    }
}

/// The bytes and the words the face says after they are written (the unit always named).
#[derive(Clone, Debug, PartialEq)]
pub struct Exported {
    pub bytes: Vec<u8>,
    pub words: String,
}

/// The format of `path` by its extension (case ignored).
pub fn format_of(path: &str) -> Result<Format, Refusal> {
    let ext = path.rsplit_once('.').map(|(stem, e)| (stem, e.to_ascii_lowercase()));
    match ext {
        Some((stem, e)) if !stem.is_empty() && !stem.ends_with('/') && (e == "step" || e == "stp") => Ok(Format::Step),
        Some((stem, e)) if !stem.is_empty() && !stem.ends_with('/') && e == "stl" => Ok(Format::Stl),
        _ => Err(Refusal::Extension { path: path.to_string() }),
    }
}

/// The body exported: the Brep under the picked triangle `picked` of `body`, else the only one.
pub fn chosen(body: Option<&Body>, picked: Option<u32>) -> Result<&Brep, Refusal> {
    let Some(b) = body.filter(|b| !b.breps.is_empty()) else { return Err(Refusal::NoBody) };
    if let Some(i) = picked.and_then(|t| b.face_of.get(t as usize)).map(|&(i, _)| i as usize) {
        return b.breps.get(i).ok_or(Refusal::NoBody);
    }
    match b.breps.len() {
        1 => Ok(&b.breps[0]),
        n => Err(Refusal::NothingSelected { bodies: n }),
    }
}

/// `brep` as `format`'s bytes: `name` the STEP product name, `stamp` its ISO 8601 time stamp (the caller's clock).
pub fn export(brep: &Brep, format: Format, name: &str, stamp: &str, tol: Tol) -> Result<Exported, Refusal> {
    let invalid = |why: String| Refusal::Invalid { why };
    brep_core::validate(brep, tol).map_err(|e| invalid(format!("{e:?}")))?;
    match format {
        Format::Step => {
            let h = step_core::Header { name, timestamp: stamp, author: "", organization: "", originating_system: "UnaOS Vug", description: "" };
            let text = step_core::write(core::slice::from_ref(brep), &h, tol).map_err(|e| invalid(format!("{e:?}")))?;
            let words = format!("STEP AP214, millimetres, one solid, {} bytes", text.len());
            Ok(Exported { bytes: text.into_bytes(), words })
        }
        Format::Stl => {
            let chord = crate::extrude::chord_for(brep);
            let t = brep_core::tessellate(brep, chord, tol).map_err(|e| invalid(format!("{e:?}")))?;
            let m = &t.mesh;
            let p = |i: u32| m.positions[i as usize];
            let facets: Vec<mesh_core::stl::Facet> = m
                .triangles
                .iter()
                .map(|tr| {
                    let (a, b, c) = (p(tr[0]), p(tr[1]), p(tr[2]));
                    let n = (b - a).cross(c - a).normalize().unwrap_or(brep_core::Vec3::ZERO);
                    let f = |v: brep_core::Vec3| [v.x as f32, v.y as f32, v.z as f32];
                    mesh_core::stl::Facet { normal: f(n), v: [f(a), f(b), f(c)], attr: 0 }
                })
                .collect();
            let mut header = [0u8; 80];
            let note = b"UnaOS Vug binary STL, millimetres";
            header[..note.len()].copy_from_slice(note);
            let stl = mesh_core::stl::Stl { header, name: String::new(), facets };
            let bytes = mesh_core::stl::write_binary(&stl);
            let words = format!("STL binary, millimetres, {} triangles at a {:.3} mm chord, {} bytes", stl.facets.len(), chord, bytes.len());
            Ok(Exported { bytes, words })
        }
    }
}
