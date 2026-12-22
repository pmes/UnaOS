// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The feature tree: the BadRef fix and the held solid faults (VUGFACE-FILE-CAP SR1513: moved whole from journal.rs).

use super::*;

// ---- VUGFACEJOURNALFAULTFIXREF (LEDGER SR590): a BadRef offers the live entities of the kind its slot wanted ----
// doc_core's `Fault::BadRef` names the refused id and the kind its slot wanted (`RefKind`, read from the statement in
// sketch_core's check order). The fixes are the statements of the same sketch BEFORE the faulted one (replay reads in
// document order) of that kind (`RefKind::holds`, THE kind table), not themselves faulted, not already referenced by the
// faulted statement: each is the faulted statement with the refused id re-named (photo.rs `renamed`, on the writer's
// line, read back by `Doc::reread`), entered by [`Journal::replace`] (ONE snapshot). One fix is SR578's; several are
// SR584's card. NoProfile / NoSuchEdge / AmbiguousEdge carry their candidates too (doc_core) but never reach `faults`.

impl Journal {
    /// THE statement replace: statement `i` replaced by `s` through [`Journal::adopt`] (a refusal names its line and
    /// nothing changes). A row value's Enter and a Replace fix both enter here.
    pub(super) fn replace(&mut self, i: usize, s: Stmt) -> Result<Regen, String> {
        let mut cand = self.doc.clone();
        cand.lines.clear();
        cand.stmts[i] = s;
        self.adopt(cand)
    }

    /// The fixes for statement `i`'s BadRef on `bad` (wanted `kind`), on document line `line`; None with none to offer.
    pub(super) fn ref_fixes(&self, i: usize, bad: &str, kind: doc_core::RefKind, line: u32) -> Option<Vec<Fix>> {
        let stmt = self.doc.stmts.get(i)?;
        let refs = stmt.refs();
        let sketch = *refs.first()?;
        let faulted = |id: &str| self.faults.iter().any(|f| f.id == id);
        let text = doc_core::write(&self.doc);
        let lines: Vec<&str> = text.lines().collect();
        let own = lines.get(i + 1)?.to_string();
        let mut out = Vec::new();
        for s in &self.doc.stmts[..i] {
            let Some(id) = s.id() else { continue };
            if !kind.holds(bare(s)) || s.refs().first() != Some(&sketch) || faulted(id) || refs.contains(&id) { // VUGFACEBODIES (SR1340): a driven entity is its kind
                continue;
            }
            let new = renamed(&own, &[(bad.to_string(), id.to_string())]);
            let Some(fixed) = self.retyped(i, &text, &new) else { continue }; // VUGFACEJOURNALSOLIDFAULTFIX (SR598): THE reread, lifted
            out.push(Fix { line, text: stmt_text(&fixed), road: FixRoad::Replace(i, fixed) });
        }
        if out.is_empty() { None } else { Some(out) }
    }
}

// ---- VUGFACEPATHBESIDE (LEDGER SR594): THE typed-path rule `beside` stays in the host face (std::path, the Viewer's
// opened file): vessels/vug-view journal.rs. ----

// ---- VUGFACEJOURNALSOLIDFAULTFIX (LEDGER SR598): ONE solid fault is held, its statement unapplied, its fix offered ----
// doc_core's replay already skips a failed feature and keeps building: the failed solid is not built, whatever stands on
// it fails `Upstream(<its id>)`, every other solid is built. SR572's refusal kept the painted Body from being a solid
// stack with a hole nobody named; [`hold`] names it instead when the solid half is ONE root fault whose data a fix
// chooses from (NoProfile: the closed loops; NoSuchEdge / AmbiguousEdge: the `on` solid's resolving edge names) and only
// its `Upstream` chain: those failures join the carried ones (`Journal::faults`, the rows painted by `faulted`), and the
// Body is the solids of the [`standing`] document (the held statements dropped, so a held fillet's `on` solid keeps its
// slot and [`Journal::record_edit`]'s index rule matches the Body). A Conflicting / Diverged / BadRef in a named
// sketch, a Brep refusal (SR528's RadiusTooLarge) still refuse by the first line: one card restores ONE statement in
// ONE snapshot; two or more roots are held together, the card on the first (VUGFACEJOURNALHOLDMANY, SR609, below) that has a fix (VUGFACEJOURNALHOLDREST, SR611).
// The hold is regenerate's, so load / adopt / step share it (an edit that newly breaks an edge name is held with its
// card, not refused). The choices ride SR584's card and SR590's Replace road through [`Journal::retyped`].

type Split = (Vec<doc_core::Failure>, Vec<doc_core::Failure>);

/// deviation.rs `split_faults`'s (solid half, carried) with the solid half moved into the carried (re-sorted by line)
/// when every root is a NoProfile / NoSuchEdge / AmbiguousEdge with an id and every `Upstream` failure chains from a
/// root in line order (VUGFACEJOURNALHOLDMANY, SR609: one root or many); anything else unchanged (the caller refuses
/// on the solid half's first).
pub fn hold((on_solid, mut carried): Split) -> Split { // VUGFACEDEVIATIONHELD (SR600): the deviation map's road (deviation.rs `held_split`)
    let held = { // VUGFACEJOURNALHOLDMANY (SR609): every root held, each with its own Upstream chain
        let roots: Vec<&doc_core::Failure> = on_solid.iter().filter(|f| !matches!(f.fault, Fault::Upstream(_))).collect();
        let rooted = !roots.is_empty() && roots.iter().all(|r| !r.id.is_empty() && root_kind(&r.fault));
        let mut chain: Vec<&str> = roots.iter().map(|r| r.id.as_str()).collect();
        rooted
            && on_solid.iter().filter(|f| matches!(f.fault, Fault::Upstream(_))).all(|f| match &f.fault {
                Fault::Upstream(u) if !f.id.is_empty() && chain.contains(&u.as_str()) => {
                    chain.push(f.id.as_str());
                    true
                }
                _ => false,
            })
    };
    if !held {
        return (on_solid, carried);
    }
    carried.extend(on_solid);
    carried.sort_by_key(|f| f.line);
    (Vec::new(), carried)
}

/// `doc` without the statements a failure names: the Body's solids ([`live_solids`]) once the held chain is dropped. A
/// carried failure on a statement no solid reads (an Op, an unnamed sketch's) changes no live solid, so the whole list
/// is used.
pub fn standing(doc: &Doc, faults: &[doc_core::Failure]) -> Doc {
    let named = |s: &Stmt| s.id().is_some_and(|id| faults.iter().any(|f| !f.id.is_empty() && f.id == id));
    Doc { tol: doc.tol, stmts: doc.stmts.iter().filter(|s| !named(s)).cloned().collect(), lines: Vec::new() }
}

impl Journal {
    /// THE fix reread: the writer's `text` with statement `i`'s line replaced by `new`, read back by `Doc::reread`;
    /// statement `i` of the result, None when it does not read or the statement count moved. SR590's `ref_fixes` and
    /// [`Journal::solid_fixes`] both enter here.
    fn retyped(&self, i: usize, text: &str, new: &str) -> Option<Stmt> {
        let mut all: Vec<&str> = text.lines().collect();
        *all.get_mut(i + 1)? = new;
        let d = self.doc.reread(&(all.join("\n") + "\n")).ok()?;
        d.stmts.get(i).filter(|_| d.stmts.len() == self.doc.stmts.len()).cloned()
    }

    /// The fixes for a held solid fault on statement `i` (document line `line`): NoProfile one per closed loop (its
    /// entity into `outer=`, photo.rs `renamed`), NoSuchEdge / AmbiguousEdge one per resolving edge name the statement
    /// does not already name (`[<words>]` into the refused name's place on the writer's line); each a Replace.
    pub(super) fn solid_fixes(&self, i: usize, fault: &Fault, line: u32) -> Option<Vec<Fix>> {
        if let Fault::SourceGone { source, entity, .. } = fault {
            return self.gone_fix(i, source, entity.as_deref(), line).map(|f| vec![f]); // VUGFACECUT (SR1343)
        }
        if let Fault::NoEffect(w) = fault {
            let id = self.doc.stmts.get(i)?.id()?; // EDIT-SIDE-BRANCH (SR1654): the one fix is to take it out; a person who meant it moves it
            return Some(vec![Fix { line, text: format!("remove {id}: {w}"), road: FixRoad::Remove(i) }]);
        }
        let text = doc_core::write(&self.doc);
        let own = text.lines().nth(i + 1)?.to_string();
        let news: Vec<String> = match fault {
            Fault::NoProfile { loops } => {
                let (Stmt::Extrude { outer, .. } | Stmt::Revolve { outer, .. } | Stmt::Sweep { outer, .. }) = bare(self.doc.stmts.get(i)?) else { return None }; // VUGFACEBODIES (SR1340)
                loops.iter().filter(|l| *l != outer).map(|l| renamed(&own, &[(outer.clone(), l.clone())])).collect()
            }
            Fault::NoSuchEdge { name, edges } | Fault::AmbiguousEdge { name, edges, .. } => {
                let bad = format!("[{name}]");
                if !own.contains(bad.as_str()) {
                    return None;
                }
                edges.iter().filter(|e| !own.contains(format!("[{e}]").as_str())).map(|e| own.replacen(bad.as_str(), &format!("[{e}]"), 1)).collect()
            }
            Fault::EditPast { on, now } => vec![own.replacen(&format!(" on={on} "), &format!(" on={now} "), 1)], // EDIT-SIDE-BRANCH (SR1654)
            _ => return None,
        };
        let out: Vec<Fix> = news
            .iter()
            .filter(|n| **n != own)
            .filter_map(|n| self.retyped(i, &text, n))
            .map(|s| Fix { line, text: stmt_text(&s), road: FixRoad::Replace(i, s) })
            .collect();
        if out.is_empty() { None } else { Some(out) }
    }
}

// ---- VUGFACECUT (LEDGER SR1343): a fillet whose edge's source is gone, in words ----
// doc_core replays a source word naming an entity no longer declared as `Fault::SourceGone { source, entity }` at the
// edit's line. [`hold`] holds it as a root (the body it stood in draws without it) and its card offers the ONE fix the
// document allows without a guess: remove the edit (`FixRoad::Remove`, `Journal::delete`, one snapshot); the card's text
// says what went in words, the kind read from the newest undo snapshot that still declares the entity.

impl Journal {
    /// The fix for a held `SourceGone` on statement `i`: `remove <id>: the sketch <kind> <entity> this <fillet |
    /// chamfer>'s edge came from was deleted` (`the source <source> ...` when the word names no entity).
    fn gone_fix(&self, i: usize, source: &str, entity: Option<&str>, line: u32) -> Option<Fix> {
        let s = self.doc.stmts.get(i)?;
        let id = s.id()?;
        let what = match bare(s) {
            Stmt::Chamfer { .. } => "chamfer",
            _ => "fillet",
        };
        let gone = match entity {
            Some(e) => format!("the sketch {} {e}", self.kind_of(e)),
            None => format!("the source {source}"),
        };
        Some(Fix { line, text: format!("remove {id}: {gone} this {what}'s edge came from was deleted"), road: FixRoad::Remove(i) })
    }

    /// The kind of the entity `id` as the newest undo snapshot that declares it wrote it: `line`, `circle`, `arc`,
    /// `point`; `entity` when no snapshot holds it.
    fn kind_of(&self, id: &str) -> &'static str {
        for d in self.undo.iter().rev() {
            if let Some(s) = d.stmts.iter().find(|s| s.id() == Some(id)) {
                return match bare(s) {
                    Stmt::Line { .. } => "line",
                    Stmt::Circle { .. } => "circle",
                    Stmt::Arc { .. } => "arc",
                    Stmt::Point { .. } => "point",
                    _ => "entity",
                };
            }
        }
        "entity"
    }
}

// ---- VUGFACEJOURNALHOLDMANY (LEDGER SR609): every independent solid root is held, the card on the first ----
// SR598's [`hold`] took ONE root; a document with two or more independent roots refused, though `standing` already drops
// every named statement. Now every root (NoProfile / NoSuchEdge / AmbiguousEdge with an id) and its own `Upstream` chain
// is held. An `Upstream` joins the chain holding its source: doc_core names ONE source statement, so the chain is
// unique; were a source reachable from two roots, it follows the EARLIER root in line order. The card is offered for
// the FIRST held root in line order only ([`held_roots`]; a later root's row is marked by `faulted` and offers nothing),
// the cursor is put on it when a document opens held ([`Journal::load`]) and after a fix lands ([`Journal::accept_fix`]):
// each fix ONE Replace, ONE snapshot, ONE root restored, the next card following. deviation.rs `held_split` names the
// same list on the corner, `held=<a>,<b>`. VUGFACEJOURNALHOLDREST (SR611): a first root whose card offers nothing (no loop to
// offer, no resolving edge name) blocked every later card; now the card is offered for the first held root WITH a fix
// ([`Journal::fixable`]: [`Journal::solid_fixes`] non-empty, a parse-only retype, computed lazily in line order up to the
// first fixable root), the cursor put on it by `load` and after `accept_fix`; the roots before it stay held and marked
// and come first on the corner (`held=` is the same list, unchanged). No root with a fix: held, no card, the cursor on the
// first held root (SR609's rule).

/// The fault kinds a hold takes as a root: each carries the data its fix chooses from.
fn root_kind(f: &Fault) -> bool {
    matches!(f, Fault::NoProfile { .. } | Fault::NoSuchEdge { .. } | Fault::AmbiguousEdge { .. } | Fault::SourceGone { .. } | Fault::EditPast { .. } | Fault::NoEffect(_)) // EDIT-SIDE-BRANCH (SR1654): the last two, each with its card; VUGFACECUT (SR1343): a gone source is held (its fix: remove the edit), never a vanished body
}

/// The held roots' ids in the failures' (line) order: the root-kind failures with an id. Only [`hold`] carries one
/// (an extrude / revolve / fillet / chamfer is always a solid's statement), so this is the held list; the first is the
/// root whose card is offered (VUGFACEJOURNALHOLDREST, SR611: the first that [`Journal::fixable`] holds).
pub fn held_roots(faults: &[doc_core::Failure]) -> Vec<String> {
    faults.iter().filter(|f| !f.id.is_empty() && root_kind(&f.fault)).map(|f| f.id.clone()).collect()
}

impl Journal {
    /// The cursor on the first held root with a fix (its card is the one offered; VUGFACEJOURNALHOLDREST, SR611), else on
    /// the first held root (no card); unchanged when nothing is held.
    pub(super) fn to_held(&mut self) {
        let roots = held_roots(&self.faults);
        let Some(id) = roots.iter().find(|r| self.fixable(r)).or(roots.first()) else { return };
        if let Some(i) = self.doc.stmts.iter().position(|s| s.id() == Some(id.as_str())) {
            self.cursor = i;
        }
    }

    /// VUGFACEJOURNALHOLDREST (SR611): held root `id` has a fix: its row's carried failure gives [`Journal::solid_fixes`]
    /// at least one choice (NoProfile: a loop; NoSuchEdge / AmbiguousEdge: a resolving edge name; each rereads). A parse
    /// per candidate, no replay.
    pub(super) fn fixable(&self, id: &str) -> bool {
        let Some(i) = self.doc.stmts.iter().position(|s| s.id() == Some(id)) else { return false };
        let Some(f) = self.faults.iter().find(|f| !f.id.is_empty() && f.id == id) else { return false };
        self.solid_fixes(i, &f.fault, self.doc.line(i)).is_some()
    }
}

// ---- VUGFACEJOURNALHOLDNOFIXWORD (LEDGER SR630): the note row says when no held root has a fix ----
// SR611 left a document whose held roots ALL offer nothing with marked rows, no card and no word why. The note row's
// ONE sayer is [`Journal::note_row`]: the note ([`Journal::note`]) unchanged while nothing is held or any held root has
// a fix ([`Journal::fixable`]), else the held list ([`held_roots`], line order, comma-joined as deviation.rs names it on
// the map's corner) and `no fix`, after the note with one space or alone: `fixed line 7: ... held=round no fix`,
// `held=round no fix`. `overlay` paints it in the note's style; `fix_overlay` puts a card one row above it. No field, no
// cache, no second row; deviation.rs `held_split` / `held_line` untouched.

impl Journal {
    /// The panel's note row: [`Journal::note`], plus `held=<a>,<b> no fix` when roots are held and none has a fix
    /// (VUGFACEJOURNALHOLDNOFIXWORD, SR630); None when there is neither.
    pub fn note_row(&self) -> Option<String> {
        let roots = held_roots(&self.faults);
        if roots.is_empty() || roots.iter().any(|r| self.fixable(r)) {
            return self.note.clone();
        }
        let word = format!("held={} no fix", roots.join(","));
        Some(match &self.note {
            Some(n) => format!("{n} {word}"),
            None => word,
        })
    }
}
