// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The feature tree: the save road's document side and the Save As field (VUGFACE-FILE-CAP SR1513: moved whole from journal.rs).

use super::*;

// ---- VUGFACESAVE (SR534): the save road's document side ----

/// A pull, a dimension edit or a gesture is open: the tree's keys wait (`key`'s guard).
pub(super) fn gesturing(d: &Design) -> bool {
    d.pull.is_some() || d.face.as_ref().is_some_and(|f| f.edit.is_some() || f.gesture.is_some())
}

/// [`gesturing`], or a row edit is open: a plain `s` belongs to the open edit (the save key in lib.rs).
pub fn busy(d: &Design) -> bool {
    gesturing(d) || d.journal.edit.is_some()
}

impl Journal {
    /// The document differs from the text last written or read (never saved: it holds a statement).
    pub fn dirty(&self) -> bool {
        match &self.saved {
            Some(t) => *t != doc_core::write(&self.doc),
            None => !self.doc.stmts.is_empty(),
        }
    }

    /// `text` (doc_core's writer's output) is on disk now.
    pub fn mark_saved(&mut self, text: String) {
        self.saved = Some(text);
    }

    /// An opened document: regenerated first (a replay failure names its line and nothing changes), then it is
    /// the face's truth with no snapshots, and clean (the saved text is the writer's, so comments in the file do
    /// not make it dirty).
    pub fn load(&mut self, doc: Doc) -> Result<Regen, String> {
        let mut r = regenerate(&doc)?;
        self.saved = Some(doc_core::write(&doc));
        self.doc = doc;
        self.rethread(); // THREAD-CALLOUT (SR1671)
        self.open = r.open.take();
        self.closed = r.closed; self.faults = r.faults.clone(); // VUGFACEJOURNALSOLIDFAULT (SR572): the carried failures
        self.undo.clear();
        self.redo.clear();
        self.cursor = self.doc.stmts.len().saturating_sub(1); self.to_held(); // VUGFACEJOURNALHOLDMANY (SR609): a held document opens on its first root
        self.edit = None;
        self.note = None;
        self.refused = None; // VUGFACEBODIES (SR1340)
        self.preview = None;
        Ok(r)
    }
}

/// The save's corner line, bottom right (one row up while the panel's note row is shown): upper-cased, an error in
/// the refusal colour.
pub(super) fn disk_overlay<X: Face>(view: &View<X>, fr: &mut Raster) {
    let j = &view.design.journal;
    let Some(d) = &j.disk else { return };
    let (text, col) = match d {
        Ok(t) => (t.to_uppercase(), rgba(INK)),
        Err(e) => (e.to_uppercase(), rgba(REFUSED)),
    };
    let (w, h) = (fr.width as f32, fr.height as f32);
    let cols = libm::floorf((w - 12.0) / 8.0).max(1.0) as usize;
    let text: String = text.chars().take(cols).collect();
    let x = (w - 6.0 - 8.0 * text.chars().count() as f32).max(6.0);
    let y = h - ROW_PX - if j.panel { ROW_PX } else { 0.0 };
    raster::text(fr, &text, x, y, col);
}

// ---- VUGFACESAVEAS (SR539): the Save As field ----

/// The Save As field: the typed path, and whether the existing file it names was refused once (the next Enter
/// overwrites; any edit to the text disarms it).
#[derive(Clone, Debug, Default)]
pub struct SaveAs {
    pub text: String,
    pub armed: bool,
    /// VUGFACESAVEASCARET (SR593): the caret, in chars of `text` (sketch.rs `type_text_at` / `caret_key`).
    pub caret: usize,
}

/// The open field, bottom left, one row above the corner line: `SAVE AS: <TEXT>` with the field's `_` at its caret
/// (upper-cased: the font's case), clipped to the frame's width.
pub(super) fn save_as_overlay<X: Face>(view: &View<X>, fr: &mut Raster) {
    let j = &view.design.journal;
    let Some(f) = &j.save_as else { return };
    field_line_at(fr, "SAVE AS:", &f.text, f.caret, j.panel); // VUGFACESAVEASCARET (SR593): the caret where it is; VUGFACEGDTREPORTOPEN (SR581): THE field painter, the command line's too
}
