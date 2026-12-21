// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The face decisions both Vug faces hold (VUGF2 C1, DESIGN §R2.6): what a file is by its name, where a document
//! opened from a mesh saves, the document opened over the ground quad, the save sequence and its claimed rule, the
//! title and its dirty mark, the save key, and the dirty-close sheet with its three answers. MOVED from
//! vessels/vug-view lib.rs (VUGFACESAVE SR534); the host face and the UnaOS face (user-vug's `vugcad`) call these,
//! so the two read one definition. The platform write is the face's [`DiskIo`]: the host's `.tmp` + rename, the
//! UnaOS face's ONE `PATH_W_REPLACE` call (`vein_ring3::files::replace`).
//!
//! Not moved in C1 (host only today): Save As's field and its typed-path rule, the key order around the host's `:`
//! line, and the photo statement's removal on open (`take_photo`; the host's photo line rides [`DiskIo::file_text`]).

use crate::journal::{self, Journal};
use crate::model::Model;
use crate::view::{Face, Preset, View};
use alloc::format;
use alloc::string::{String, ToString};
use doc_core::Doc;

/// Half the side of the ground quad a document opens over (mm): the photo paper's shape, a base model for the view.
pub const GROUND_MM: f64 = 50.0;

/// The size a face asks for when it opens (the host window's first size; the UnaOS face's wish to `SYS_WIN_CREATE`).
pub const OPEN_SIZE: (u32, u32) = (800, 600);

/// What a file is, by its name's extension (case-blind). A face that can sniff bytes may call an `Other` a photo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// `.vug`: a document, opened as itself and saved back over itself.
    Doc,
    /// `.stl` / `.ply` / `.obj`: a mesh, saved as a document beside it ([`save_target`]).
    Mesh,
    /// `.png` / `.jpg` / `.jpeg`: a photo (the host's photo road; the UnaOS face has none yet).
    Photo,
    /// Anything else.
    Other,
}

/// The extension of the last path component (after its last `.`, not a leading one), lower-cased.
fn ext(name: &str) -> String {
    let leaf = name.rsplit('/').next().unwrap_or(name);
    match leaf.rfind('.') {
        Some(i) if i > 0 => leaf[i + 1..].to_ascii_lowercase(),
        _ => String::new(),
    }
}

/// [`Kind`] of a file name.
pub fn kind_of(name: &str) -> Kind {
    match ext(name).as_str() {
        "vug" => Kind::Doc,
        "stl" | "ply" | "obj" => Kind::Mesh,
        "png" | "jpg" | "jpeg" => Kind::Photo,
        _ => Kind::Other,
    }
}

/// Where a document opened from `opened` (a mesh, a photo) saves: the same name with the extension `vug` (an
/// existing extension replaced, none added to), the host's `Path::with_extension("vug")` as a str rule over `/`.
pub fn save_target(opened: &str) -> String {
    let cut = opened.rfind('/').map_or(0, |i| i + 1);
    let leaf = &opened[cut..];
    match leaf.rfind('.') {
        Some(i) if i > 0 => format!("{}vug", &opened[..cut + i + 1]),
        _ => format!("{opened}.vug"),
    }
}

/// The ground quad a document opens over: two triangles, `GROUND_MM` each way from the origin at z = 0.
pub fn ground() -> Result<Model, String> {
    let g = GROUND_MM;
    Model::from_triangles(&[[-g, -g, 0.0], [g, -g, 0.0], [g, g, 0.0], [-g, g, 0.0]], &[[0, 1, 2], [0, 2, 3]])
}

/// A document as the face: regenerated through the journal (a replay failure named by line), over the ground quad;
/// the open sketch is the face, the solids the body, the camera homed on what is shown (else the ground). Clean.
/// Returns the view and the ground model the face draws under it.
pub fn open_doc<X: Face>(doc: Doc, size: (u32, u32), preset: Preset) -> Result<(View<X>, Model), String> {
    let ground = ground()?;
    let mut v: View<X> = View::new(&ground, size, preset);
    let r = v.design.journal.load(doc)?;
    v.design.face = r.face;
    v.design.body = r.body;
    match v.design.shown() {
        Some(m) => v.home(&m),
        None => v.home(&ground),
    }
    Ok((v, ground))
}

/// The save key: `Meta+s` always; a plain `s` when no edit, pull or gesture holds the keys and no edge tool is open.
pub fn save_key<X: Face>(v: &View<X>, k: &str) -> bool {
    k == "Meta+s" || (k == "s" && !journal::busy(&v.design) && v.fillet.is_none())
}

/// The face's platform write.
pub trait DiskIo {
    /// A file is at `path`.
    fn exists(&self, path: &str) -> bool;
    /// The bytes written for the journal's save `text` (the host adds its photo line; the default is the text).
    fn file_text(&self, _path: &str, _journal: &Journal, text: &str) -> String {
        text.to_string()
    }
    /// Replace the whole file at `path` with `bytes`: `Ok` the corner sentence of a save, `Err` the sentence of a
    /// refusal (the file unchanged, or as the sentence says).
    fn replace(&mut self, path: &str, bytes: &[u8]) -> Result<String, String>;
}

/// The save sequence: no target names "no file"; an existing file the face neither opened nor wrote is refused by
/// name; else the journal's save text (doc_core's upgrade and writer), the face's bytes for it, ONE replace, and on
/// success the text marked saved and the target claimed. The outcome is the journal's corner line (`disk`).
pub fn save_doc(j: &mut Journal, target: Option<&str>, claimed: &mut bool, io: &mut impl DiskIo) -> Result<(), String> {
    let out = (|| {
        let path = target.ok_or("no file: Cmd+Shift+S saves as")?;
        if !*claimed && io.exists(path) {
            return Err(format!("{path} exists: open it to change it"));
        }
        let text = j.save_text();
        let bytes = io.file_text(path, j, &text);
        let said = io.replace(path, bytes.as_bytes())?;
        j.mark_saved(text);
        *claimed = true;
        Ok(said)
    })();
    j.disk = Some(out.clone());
    out.map(|_| ())
}

/// The title: the bare name, with `*` while the document differs from the last saved text.
pub fn title(name: &str, j: &Journal) -> String {
    if j.dirty() { format!("{name}*") } else { name.to_string() }
}

/// The dirty-close (and dirty-open) sheet's message (VUGF2 §R2.11: DIALOG2 `BUS_VERB_SHEET`).
pub fn sheet_text(name: &str) -> String {
    format!("Save changes to {name}?")
}

/// The sheet's buttons, left to right; the default is the last (DIALOG2's rule).
pub const SHEET_BUTTONS: [&str; 3] = ["Don't Save", "Cancel", "Save"];

/// What a face does after the sheet's answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Then {
    /// Close (or open the other file): the document is saved, or the person chose not to save it.
    Proceed,
    /// Keep the window: Cancel, or a save that failed (its refusal is on the corner line).
    Stay,
}

/// One document's file side on a face: its target, whether the face opened or wrote it, its bare name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Session {
    pub target: Option<String>,
    pub claimed: bool,
    pub name: String,
}

impl Session {
    /// [`save_doc`] on this session's target.
    pub fn save(&mut self, j: &mut Journal, io: &mut impl DiskIo) -> Result<(), String> {
        save_doc(j, self.target.as_deref(), &mut self.claimed, io)
    }

    /// [`title`] of this session.
    pub fn title(&self, j: &Journal) -> String {
        title(&self.name, j)
    }

    /// A close (or an open over this document) must ask first: the document is dirty.
    pub fn must_ask(j: &Journal) -> bool {
        j.dirty()
    }

    /// The sheet's answer, `button` an index into [`SHEET_BUTTONS`]: Don't Save proceeds, Cancel stays, Save saves
    /// and proceeds only when the save landed (a failed save is Cancel with its refusal named). Any other index stays.
    pub fn answer(&mut self, j: &mut Journal, button: usize, io: &mut impl DiskIo) -> Then {
        match button {
            0 => Then::Proceed,
            2 if self.save(j, io).is_ok() => Then::Proceed,
            _ => Then::Stay,
        }
    }
}
