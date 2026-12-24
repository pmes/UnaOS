// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The feature tree: a faulted line, its fix and the fix card (VUGFACE-FILE-CAP SR1513: moved whole from journal.rs).

use super::*;

// ---- VUGFACEJOURNALSOLIDFAULT (LEDGER SR572): a document whose failures no solid reads opens; a fault line is picked ----
// [`regenerate`] refuses only on a failure SR565's rule puts in a solid's chain (deviation.rs `split_faults` over
// [`solid_stmts`]); every other failure (an Op naming no machine, an unnamed sketch's conflict) is carried in
// `Regen::faults` and `Journal::faults` (set by `adopt` / `step` / `load`, left by `record`), and the panel paints a row
// whose statement id a carried failure names in the refusal colour (by id: a record moves lines, never ids). A click on
// the deviation corner's `fault line N` (deviation.rs `fault_click`) selects line N through the panel's one select road,
// the cursor: the panel's scroll and tint follow it.

impl Journal {
    /// Statement `i` is named by a carried failure (its id; a failure with no id names no row).
    pub fn faulted(&self, i: usize) -> bool {
        let Some(id) = self.doc.stmts.get(i).and_then(Stmt::id) else { return false };
        self.faults.iter().any(|f| !f.id.is_empty() && f.id == id)
    }

    /// Select the statement on document line `line`: the panel shown, its cursor on that row, a row edit closed. False
    /// (nothing changes) when no statement is on that line.
    pub fn select_line(&mut self, line: u32) -> bool {
        let Some(i) = (0..self.doc.stmts.len()).find(|&i| self.doc.line(i) == line) else { return false };
        self.cursor = i;
        self.panel = true;
        self.edit = None;
        true
    }
}

// ---- VUGFACEJOURNALFAULTFIX (LEDGER SR578): a fix offered on the faulted line, entered only on the person's key ----
// With the panel shown and its cursor on a row a carried failure names ([`Journal::faulted`]), [`Journal::offered`] is the
// ONE unambiguous fix for that failure, computed on demand from the document, the carried failures and the undo
// snapshots (nothing cached): `NoMachine` (an Op) offers the ONE distinct machine statement the undo snapshots hold (a
// document with a NoMachine fault holds none: doc_core's `machine_of` reads the whole document and the reader refuses a
// second machine and an orphan axis / tool), inserted as a statement (its held library with it) at the first Op's index;
// `Conflicting` (a constraint of a sketch no feature names) offers removing the NEWEST `fix` among that sketch's
// conflicting constraints, never the origin's (at [0 0]). Every other failure offers nothing (a choice: owed
// VUG-FACE-JOURNAL-FAULT-FIX-MANY). Enter enters it through the journal's existing roads, [`Journal::adopt`] (the
// insert) or [`Journal::delete`] (the removal), each ONE snapshot, so one `u` takes it back; Escape declines it until
// the next commit. The photo road's Offer is not used: it needs an open photo and judges against its measurement.

/// How an offered fix enters the document.
#[derive(Clone, Debug, PartialEq)]
pub enum FixRoad {
    /// The statement inserted at this index, through [`Journal::adopt`].
    Insert(usize, Stmt),
    /// The statement at this index removed, through the panel's [`Journal::delete`].
    Remove(usize),
    /// VUGFACEJOURNALFAULTFIXREF (SR590): the statement at this index replaced, through [`Journal::replace`].
    Replace(usize, Stmt),
}

/// A fix offered on a faulted row: the document line it is offered on, its text (the writer's line, or `remove <id>`)
/// and its road.
#[derive(Clone, Debug, PartialEq)]
pub struct Fix {
    pub line: u32,
    pub text: String,
    pub road: FixRoad,
}

/// The panel's left edge on a frame `width` wide: the right quarter is the panel ([`overlay`]; deviation.rs
/// `corner_origin` moves the corner left of it).
pub fn panel_x0(width: u32) -> f32 {
    libm::floorf(width as f32 * 0.75)
}

/// One statement as the writer writes it (its line, the header dropped).
pub(super) fn stmt_text(s: &Stmt) -> String {
    let mut d = Doc::new(Tol::DEFAULT);
    d.stmts = vec![s.clone()];
    doc_core::write(&d).lines().nth(1).unwrap_or_default().to_string()
}

impl Journal {
    /// VUGFACEJOURNALFAULTFIXMANY (SR584): the fixes for the carried failure on statement `i` (the table above), several
    /// when the failure has a choice: NoMachine every distinct machine the undo snapshots hold (newest first), else every
    /// machine of the shelf beside the part ([`Journal::shelf`], its id made free); None for a row no failure names, a
    /// failure with nothing to offer.
    fn fix_choices(&self, i: usize) -> Option<Vec<Fix>> {
        let id = self.doc.stmts.get(i)?.id()?;
        let f = self.faults.iter().find(|f| !f.id.is_empty() && f.id == id)?;
        let line = self.doc.line(i);
        match &f.fault {
            Fault::NoMachine => {
                let mut held: Vec<&Stmt> = Vec::new();
                for d in self.undo.iter().rev() {
                    for s in d.stmts.iter().filter(|s| matches!(bare(s), Stmt::Machine(_))) { // VUGFACEBODIES (SR1340)
                        if !held.contains(&s) {
                            held.push(s);
                        }
                    }
                }
                let mut held: Vec<Stmt> = held.into_iter().cloned().collect();
                if held.is_empty() {
                    held = self.shelf.iter().map(|s| self.shelf_id(s)).collect(); // VUGFACEJOURNALFAULTFIXMANY (SR584): the shelf when the history holds none
                }
                if held.is_empty() {
                    return None;
                }
                let at = self.doc.stmts.iter().position(|s| matches!(bare(s), Stmt::Op { .. } | Stmt::From { .. }))?; // VUGFACEBODIES (SR1340)
                Some(held.into_iter().map(|m| Fix { line, text: stmt_text(&m), road: FixRoad::Insert(at, m) }).collect())
            }
            Fault::Conflicting => {
                let Stmt::Constraint { sketch, .. } = bare(&self.doc.stmts[i]) else { return None }; // VUGFACEBODIES (SR1340)
                let conflicting = |k: &str| self.faults.iter().any(|f| f.fault == Fault::Conflicting && f.id == k);
                let k = (0..self.doc.stmts.len()).rev().find(|&k| {
                    matches!(bare(&self.doc.stmts[k]), Stmt::Constraint { id: kid, sketch: s, c: Cons::Fix(_, at) }
                        if s == sketch && !(at[0] == 0.0 && at[1] == 0.0) && conflicting(kid.as_str()))
                })?;
                let rid = self.doc.stmts[k].id()?;
                Some(vec![Fix { line, text: format!("remove {rid}"), road: FixRoad::Remove(k) }])
            }
            Fault::BadRef { id: bad, kind } => self.ref_fixes(i, bad, *kind, line), // VUGFACEJOURNALFAULTFIXREF (SR590): the live entities of the slot's kind
            Fault::NoProfile { .. } | Fault::NoSuchEdge { .. } | Fault::AmbiguousEdge { .. } | Fault::SourceGone { .. } | Fault::EditPast { .. } | Fault::NoEffect(_) if held_roots(&self.faults).iter().take_while(|r| r.as_str() != id).all(|r| !self.fixable(r)) => self.solid_fixes(i, &f.fault, line), // VUGFACEJOURNALSOLIDFAULTFIX (SR598): the loops / the edge names; VUGFACEJOURNALHOLDMANY (SR609): the first held root's card only; VUGFACEJOURNALHOLDREST (SR611): the first held root WITH a fix (no earlier held root has one)
            _ => None,
        }
    }

    /// The fix shown now: the panel shown, no row edit open, the cursor row's fix ([`Journal::fix_for`]) unless Escape
    /// declined it.
    pub fn offered(&self) -> Option<Fix> {
        if !self.panel || self.edit.is_some() {
            return None;
        }
        let id = self.doc.stmts.get(self.cursor)?.id()?;
        if self.declined.as_deref() == Some(id) {
            return None;
        }
        self.fix_for(self.cursor)
    }

    /// Enter on the offered fix: inserted through [`Journal::adopt`] or removed through [`Journal::delete`] (ONE
    /// snapshot either way; a refusal names its line and nothing changes); the note `fixed line N: <text>`.
    pub(super) fn accept_fix(&mut self) -> Result<Regen, String> {
        let f = self.offered().ok_or("no fix")?;
        let r = match f.road {
            FixRoad::Insert(at, s) => {
                let mut cand = self.doc.clone();
                cand.lines.clear();
                cand.stmts.insert(at, s);
                self.adopt(cand)?
            }
            FixRoad::Remove(k) => self.delete(k)?,
            FixRoad::Replace(k, s) => self.replace(k, s)?, // VUGFACEJOURNALFAULTFIXREF (SR590)
        };
        self.note = Some(format!("fixed line {}: {}", f.line, f.text)); self.to_held(); // VUGFACEJOURNALHOLDMANY (SR609): the next held root's card follows the fix
        Ok(r)
    }

    /// Escape on the offered fix: hidden for that statement until the next commit; the note `declined fix line N`.
    pub(super) fn decline_fix(&mut self) {
        let Some(f) = self.offered() else { return };
        self.declined = self.doc.stmts.get(self.cursor).and_then(Stmt::id).map(str::to_string);
        self.note = Some(format!("declined fix line {}", f.line));
    }
}

/// The offered fix in the panel: `FIX: <TEXT> (ENTER)` in the accent, on the note row (the row above it while a note is
/// shown), clipped to the panel.
pub(super) fn fix_overlay(j: &Journal, fr: &mut Raster, x0: f32, h: f32, clip: &dyn Fn(&str) -> String) {
    let Some(f) = j.offered() else { return };
    let y = if j.note_row().is_some() { h - 2.0 * ROW_PX } else { h - ROW_PX }; // VUGFACEJOURNALHOLDNOFIXWORD (SR630): the fix one row above the word too
    let all = j.fixes_for(j.cursor); if all.len() > 1 { return fix_card(j, fr, x0, y, &all, &f, clip); } // VUGFACEJOURNALFAULTFIXMANY (SR584): a choice is a card
    raster::text(fr, &clip(&format!("FIX: {} (ENTER)", f.text.to_uppercase())), x0 + 4.0, y, rgba(ACTIVE));
}

// ---- VUGFACEJOURNALFAULTFIXMANY (LEDGER SR584): a fix with a choice, one card in the panel ----
// SR578's road with several fixes: [`Journal::fix_choices`] lists them (NoMachine: every distinct machine of the undo
// history, newest first, else the shelf beside the part), [`Journal::fix_for`] is the one Tab picked ([`Journal::pick`],
// keyed on the faulted statement, 0 on any other row), and Enter takes it through the unchanged [`Journal::accept_fix`]
// (ONE snapshot); Escape declines the whole card. photo.rs's card road is not used: a card there is a statement SET
// entered whole and judged against a photo's measurement; a fix card is a CHOICE of one with no measurement. A Make
// value has nothing to choose (the row's value is typed); BadRef is SR590's (below); NoProfile / an edge reference sit in
// a solid's chain, so `regenerate` refuses them and the journal never carries one (owed VUG-FACE-JOURNAL-SOLIDFAULT-FIX).

impl Journal {
    /// Every fix for the carried failure on statement `i`, in card order (empty: nothing to offer).
    pub fn fixes_for(&self, i: usize) -> Vec<Fix> {
        self.fix_choices(i).unwrap_or_default()
    }

    /// The fix offered for statement `i`: the choice Tab picked (the first until then; one choice is SR578's one fix).
    pub fn fix_for(&self, i: usize) -> Option<Fix> {
        let all = self.fixes_for(i);
        let k = self.pick_of(i, all.len());
        all.into_iter().nth(k)
    }

    /// The picked index on statement `i`'s card of `n` choices.
    fn pick_of(&self, i: usize, n: usize) -> usize {
        let id = self.doc.stmts.get(i).and_then(Stmt::id);
        match &self.pick {
            Some((p, k)) if n > 0 && Some(p.as_str()) == id => k % n,
            _ => 0,
        }
    }

    /// A card is offered: the panel's offered fix has more than one choice.
    pub fn choosing_fix(&self) -> bool {
        self.offered().is_some() && self.fixes_for(self.cursor).len() > 1
    }

    /// Tab on the offered card: the next choice (wrapping); false when no card is offered.
    pub(super) fn next_fix(&mut self) -> bool {
        if !self.choosing_fix() {
            return false;
        }
        let n = self.fixes_for(self.cursor).len();
        let k = (self.pick_of(self.cursor, n) + 1) % n;
        let Some(id) = self.doc.stmts.get(self.cursor).and_then(Stmt::id).map(str::to_string) else { return false };
        self.pick = Some((id, k));
        true
    }

    /// A shelf machine with an id free in the document: its own (the library's name), else `<id><n>`.
    fn shelf_id(&self, s: &Stmt) -> Stmt {
        let Stmt::Machine(m) = s else { return s.clone() };
        let id = free(&self.doc.stmts, |n| if n == 0 { m.id.clone() } else { format!("{}{n}", m.id) });
        Stmt::Machine(doc_core::MachineStmt { id, ..m.clone() })
    }
}

/// The panel offers a fix card (photo.rs yields Tab to it).
pub fn choosing(d: &Design) -> bool {
    d.journal.choosing_fix()
}

/// The fix card: a tinted block ending on the fix row `y`: the head `FIX: CHOOSE <k>/<n> (TAB, ENTER)`, then one row per
/// choice, the picked one `> ` in the accent, the others in ink; clipped to the panel.
fn fix_card(j: &Journal, fr: &mut Raster, x0: f32, y: f32, all: &[Fix], f: &Fix, clip: &dyn Fn(&str) -> String) {
    let n = all.len();
    let k = j.pick_of(j.cursor, n);
    let top = y - n as f32 * ROW_PX;
    let w = fr.width as f32;
    raster::tint(fr, &[vec![(x0, top - 2.0), (w, top - 2.0), (w, y + ROW_PX - 2.0), (x0, y + ROW_PX - 2.0)]], rgba(raster::BACKGROUND), 0.9);
    raster::text(fr, &clip(&format!("FIX: CHOOSE {}/{n} (TAB, ENTER)", k + 1)), x0 + 4.0, top, rgba(ACTIVE));
    for (r, c) in all.iter().enumerate() {
        let (mark, col) = if c == f { ("> ", rgba(ACTIVE)) } else { ("  ", rgba(INK)) };
        raster::text(fr, &clip(&format!("{mark}{}", c.text.to_uppercase())), x0 + 4.0, top + (r + 1) as f32 * ROW_PX, col);
    }
}
