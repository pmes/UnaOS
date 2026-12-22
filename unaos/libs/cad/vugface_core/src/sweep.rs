// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Vug — shared-core (the face core) — the sweep key (MODEL-KEYS, LEDGER SR1649): an outline carried along a path, by hand.
//! Holds no geometry: doc_core's `sweep` statement builds it, its sentences say why not.
//!
//! `v` (inside a sketch) keeps the outline under the cursor: the sketch closes as it stands, with no feature, and the document's
//! text does not change (an unused sketch is ordinary text). The next sketch drawn is the path, in any plane; `v` again writes ONE
//! `sweep w<n> sketch=<outline> outer=<edge> path=<path>` through journal/edit.rs `Journal::record_sweep`. A refusal is the
//! statement's sentence, the path left open to be mended. Esc before the path is begun gives the outline's sketch back. The operation
//! is a new body; `as=` and `into=` are typed on the row.

use crate::raster::{self, Frame as Raster, rgba};
use crate::sketch::{ACTIVE, Design, REFUSED};
use crate::view::{Face, View};
use alloc::string::String;

/// The outline kept: its sketch, an edge of it as the statement names it, and the last refusal.
#[derive(Clone, Debug, PartialEq)]
pub struct Outline {
    pub sketch: String,
    pub outer: String,
    pub note: Option<String>,
}

impl Design {
    /// Forget an outline whose sketch is gone or open again (an undo, a row deleted).
    fn sweep_check(&mut self) {
        let gone = self.outline.as_ref().is_some_and(|o| {
            !self.journal.doc.stmts.iter().any(|s| s.id() == Some(o.sketch.as_str())) || self.journal.open_id() == Some(o.sketch.as_str())
        });
        if gone {
            self.outline = None;
        }
    }

    /// `v`: the first keeps the outline under the cursor, the second sweeps it along the open sketch.
    pub(crate) fn sweep_key<X: Face>(&mut self, view: &View<X>) -> Option<bool> {
        self.sweep_check();
        let Some(face) = self.face.as_ref() else { return self.outline.as_ref().map(|_| false) };
        if face.gesture.is_some() {
            return Some(false);
        }
        if let Some(o) = self.outline.clone() {
            match self.journal.record_sweep(face, &o.sketch, &o.outer) {
                Ok(r) => {
                    self.body = r.body;
                    self.face = r.face;
                    self.outline = None;
                }
                Err(e) => self.outline = Some(Outline { note: Some(e), ..o }),
            }
            return Some(true);
        }
        let edge = face.profile_at(view)?.outer.edges.first()?.src();
        let (sketch, outer) = self.journal.keep_sketch(edge)?;
        self.outline = Some(Outline { sketch, outer, note: None });
        self.face = None;
        Some(true)
    }

    /// Esc with the outline kept and no path begun: its sketch opens again.
    pub(crate) fn sweep_drop(&mut self) -> Option<bool> {
        self.outline = None;
        if let Ok(r) = self.journal.restore() {
            self.body = r.body;
            self.face = r.face;
        }
        Some(true)
    }
}

/// What the kept outline waits for, and the last refusal.
pub fn overlay<X: Face>(view: &View<X>, fr: &mut Raster) {
    let Some(o) = view.design.outline.as_ref() else { return };
    let say = if view.design.face.is_some() { "SWEEP: V CARRIES THE OUTLINE ALONG THIS PATH" } else { "SWEEP: DRAW THE PATH FROM THE OUTLINE, THEN V" };
    raster::text(fr, say, 6.0, 20.0, rgba(if o.note.is_some() { REFUSED } else { ACTIVE }));
    crate::shell::sentence(fr, o.note.as_deref());
}
