// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The feature tree: an edge edit enters the document, the solid statements, the pair road (VUGFACE-FILE-CAP SR1513: moved whole from journal.rs).

use super::*;

// ---- VUGFACETREEFILLET (SR518): an edge edit enters the document ----

// VUGFACEBODIES (SR1340): `live_solids` / `live_outs` / `live_breps` (THE body-index rule SR518 / SR558 kept here) are
// retired: the Body's order and each body's standing statement are doc_core's `Replay::bodies` ([`live_bodies`]).

// ---- VUGFACEDEVIATIONLIVE (SR558): the solid statements, for the deviation map too ----

/// SWEEP-PATH (SR1629): the sketches a feature (read through `bare`) is made from: an extrude's or revolve's outline, a sweep's
/// outline and its path; none for any other statement. THE rule for "a feature uses this sketch".
pub(super) fn sketches_of(s: &Stmt) -> Vec<&str> {
    match s {
        Stmt::Extrude { sketch, .. } | Stmt::Revolve { sketch, .. } => [sketch.as_str()].to_vec(),
        Stmt::Sweep { sketch, path, .. } => [sketch.as_str(), path.as_str()].to_vec(),
        _ => Vec::new(),
    }
}

/// The statements doc_core's `replay` feeds into solids, in document order: every extrude / revolve and fillet /
/// chamfer, and each sketch an extrude / revolve names with its entities and constraints (its solve, its profiles and
/// its frame). An Op (replay feeds it to the Program only), the machine, a scan and a sketch no feature names are not:
/// an edit of those changes no solid (deviation.rs `follow` re-measures only when this list, or the Tol, changes).
pub fn solid_stmts(doc: &Doc) -> Vec<Stmt> {
    // VUGFACEBODIES (SR1340): a combining / driven feature names its sketch too; SWEEP-PATH (SR1629): a sweep its path as well.
    let named: Vec<&str> = doc.stmts.iter().flat_map(|s| sketches_of(bare(s))).collect();
    doc.stmts
        .iter()
        .filter(|s| match bare(s) { // VUGFACEBODIES (SR1340): a cut, a join, a boolean and a driven feature feed a solid
            Stmt::Extrude { .. } | Stmt::Revolve { .. } | Stmt::Sweep { .. } | Stmt::Fillet { .. } | Stmt::Chamfer { .. } | Stmt::Boolean { .. } => true,
            Stmt::Pattern { .. } | Stmt::Mirror { .. } => true, // VUGPATTERN (SR1351): a refused count names its line and keeps the body
            Stmt::Shell { .. } | Stmt::Hole { .. } => true, // SHELL (SR1552): an edit that feeds a solid; VUG-HOLE-FEATURE (SR1560)
            Stmt::Sketch { id: sk, .. }
            | Stmt::Point { sketch: sk, .. }
            | Stmt::Line { sketch: sk, .. }
            | Stmt::Circle { sketch: sk, .. }
            | Stmt::Arc { sketch: sk, .. }
            | Stmt::Constraint { sketch: sk, .. } => named.contains(&sk.as_str()),
            _ => false,
        })
        .cloned()
        .collect()
}

impl Journal {
    /// A committed edge edit of the face: `stmt` (a `Fillet` / `Chamfer`, its `id` and `on` left empty) gets `on` =
    /// the document id of the Body's solid `brep` ([`live_solids`]) and a free id (`f<n>` / `c<n>`), and is inserted
    /// after the frozen features (an open sketch stays the tail) as a snapshot; the cursor moves to its row. Returns
    /// the id; None when the Body's solid is not the document's (a body set from outside) or `stmt` is no edit.
    pub fn record_edit(&mut self, brep: u32, stmt: Stmt) -> Option<String> {
        let on = live_bodies(&self.doc, &self.faults, None).get(brep as usize)?.at.clone(); // VUGFACEBODIES (SR1340): the Body's index is doc_core's body table, `on` the statement standing in it; VUGFACEJOURNALSOLIDFAULTFIX (SR598): over the standing document
        let at = self.closed.min(self.doc.stmts.len());
        let mut stmts = self.doc.stmts.clone();
        let mut stmt = stmt;
        let new_id = match bare(&stmt) { // VUGFACECUT (SR1343): a source-word edit (`Referenced`) too
            Stmt::Fillet { .. } => free(&stmts, |n| format!("f{n}")),
            Stmt::Chamfer { .. } => free(&stmts, |n| format!("c{n}")),
            Stmt::Shell { .. } => free(&stmts, |n| format!("sh{n}")), // SHELL (SR1553): sh, apart from the sketches' s
            _ => return None,
        };
        let slot: &mut Stmt = match &mut stmt {
            Stmt::Referenced { edit, .. } => edit.as_mut(),
            s => s,
        };
        match slot {
            Stmt::Fillet { id, on: o, .. } | Stmt::Chamfer { id, on: o, .. } | Stmt::Shell { id, on: o, .. } => {
                *id = new_id.clone();
                *o = on;
            }
            _ => return None,
        }
        stmts.insert(at, stmt);
        self.closed = at + 1;
        self.commit(Doc { tol: self.doc.tol, stmts, lines: Vec::new() });
        self.cursor = at;
        Some(new_id)
    }

    /// VUG-HOLE-FEATURE (SR1560): the hole tool's commit: a `hole h<n>` of the Body's solid `brep` after the frozen
    /// features, through [`Journal::adopt`] (one snapshot; a refusal changes nothing). `Err` is the sentence of the hole's
    /// own fault, else the first failure's.
    pub fn record_hole(&mut self, brep: u32, face: String, hole: doc_core::hole::Hole) -> Result<super::Regen, String> {
        let on = live_bodies(&self.doc, &self.faults, None).get(brep as usize).map(|b| b.id.clone()).ok_or("the body drawn is not the document's")?;
        let at = self.closed.min(self.doc.stmts.len());
        let mut stmts = self.doc.stmts.clone();
        let id = free(&stmts, |n| format!("h{}", n + 1));
        stmts.insert(at, Stmt::Hole { id: id.clone(), on, face, hole });
        self.adopt_new(id, at, stmts)
    }

    /// THREAD-CALLOUT (SR1671): the thread tool's commit: a `thread th<n>` on the Body's solid `brep` after the frozen features, as
    /// [`Journal::record_hole`].
    pub fn record_thread(&mut self, brep: u32, face: String, thread: doc_core::thread::Callout) -> Result<super::Regen, String> {
        let on = live_bodies(&self.doc, &self.faults, None).get(brep as usize).map(|b| b.id.clone()).ok_or("the body drawn is not the document's")?;
        let at = self.closed.min(self.doc.stmts.len());
        let mut stmts = self.doc.stmts.clone();
        let id = free(&stmts, |n| format!("th{}", n + 1));
        stmts.insert(at, Stmt::Thread { id: id.clone(), on, face, thread });
        self.adopt_new(id, at, stmts)
    }

    /// MODEL-KEYS (SR1649): the grid tool's commit: a `pattern p<n>` of the feature `of` after the frozen features, as
    /// [`Journal::record_hole`].
    pub fn record_grid(&mut self, of: String, kind: doc_core::PatternKind, count: u32) -> Result<super::Regen, String> {
        let at = self.closed.min(self.doc.stmts.len());
        let mut stmts = self.doc.stmts.clone();
        let id = free(&stmts, |n| format!("p{}", n + 1));
        stmts.insert(at, Stmt::Pattern { id: id.clone(), of, kind, count });
        self.adopt_new(id, at, stmts)
    }

    /// MODEL-KEYS (SR1649): the open sketch kept as it stands, closed with no feature, for a sweep's outline: its id and the name of
    /// `edge` in it. The document's text does not change; the next sketch opens after it.
    pub fn keep_sketch(&mut self, edge: EntityId) -> Option<(String, String)> {
        let open = self.open.take()?;
        self.closed = self.doc.stmts.len();
        Some((open.sketch.clone(), open.ent(edge)))
    }

    /// The open sketch's id.
    pub fn open_id(&self) -> Option<&str> {
        self.open.as_ref().map(|o| o.sketch.as_str())
    }

    /// MODEL-KEYS (SR1649): the sweep's commit: `sweep w<n> sketch= outer= path=<the open sketch>` behind the face's sketch, the path.
    pub fn record_sweep(&mut self, path: &SketchFace, sketch: &str, outer: &str) -> Result<super::Regen, String> {
        let (mut stmts, open, _) = self.compose(path, None)?;
        let id = free(&stmts, |n| format!("w{}", n + 1));
        stmts.push(Stmt::Sweep { id: id.clone(), sketch: sketch.to_string(), outer: outer.to_string(), path: open.sketch });
        let at = stmts.len() - 1;
        self.adopt_new(id, at, stmts)
    }

    /// A new feature's document made the journal's, or the sentence of the feature's own fault (else the first failure's).
    fn adopt_new(&mut self, id: String, at: usize, stmts: Vec<Stmt>) -> Result<super::Regen, String> {
        let cand = Doc { tol: self.doc.tol, stmts, lines: Vec::new() };
        if let Some(f) = doc_core::replay(&cand, cand.tol).failures.iter().find(|f| f.id == id) {
            return Err(match &f.fault {
                doc_core::Fault::Hole(w) => w.to_string(),
                doc_core::Fault::Thread(w) => w.clone(), // THREAD-CALLOUT (SR1671)
                doc_core::Fault::NoEffect(w) => w.to_string(), // EDIT-SIDE-BRANCH (SR1654)
                doc_core::Fault::Brep(r) if r.sentence().is_some() => r.sentence().unwrap_or_default(), // MODEL-KEYS (SR1649)
                doc_core::Fault::Brep(brep_core::Refusal::Unsupported(w)) => w.to_string(),
                doc_core::Fault::Instance { k, fault } => instance_words(*k, fault),
                _ => f.to_string(),
            });
        }
        let r = self.adopt(cand)?;
        self.cursor = at;
        Ok(r)
    }
}

/// MODEL-KEYS (SR1649): why instance `k` (1000 row + place, brep_core's numbering) of a pattern was not made, as a sentence.
fn instance_words(k: u32, fault: &doc_core::Fault) -> String {
    let (row, place) = (k / 1000 + 1, k % 1000 + 1);
    let which = if row > 1 { format!("number {place} in row {row}") } else { format!("number {place}") };
    match fault {
        doc_core::Fault::Missed => format!("{which} misses the body; have fewer of them, or bring them closer"),
        doc_core::Fault::MultipleSolids { solids } => format!("{which} leaves the body in {solids} pieces, and a body is one piece"),
        doc_core::Fault::EmptyBody => format!("{which} takes away the whole body"),
        doc_core::Fault::Brep(brep_core::Refusal::Contact { .. }) => format!("{which} only just touches another or an edge of the body; change the spacing a little"),
        doc_core::Fault::Brep(brep_core::Refusal::Unsupported(w)) => format!("{which}: {w}"),
        doc_core::Fault::Brep(r) if r.sentence().is_some() => format!("{which}: {}", r.sentence().unwrap_or_default()),
        f => format!("{which} could not be made ({f:?})"),
    }
}

// ---- VUGFACETREEEDITR (SR528): the fillet / chamfer row's value — THE pair road (the edge tool's and the panel's) ----

/// A value buffer's key: with `pair` (a chamfer) one `,` after a value starts `d2`, and Backspace over a trailing `,`
/// removes it; every other key is sketch.rs `type_into` on the segment after the comma (the whole text without one).
/// False for a key the buffer does not take (a `,` without `pair` included). fillet.rs's tool and the panel share it.
pub fn type_pair(buf: &mut String, ch: Option<char>, back: bool, pair: bool) -> bool {
    if ch == Some(',') {
        if pair && !buf.is_empty() && !buf.contains(',') {
            buf.push(',');
        }
        return pair;
    }
    if back && buf.ends_with(',') {
        buf.pop();
        return true;
    }
    let at = buf.rfind(',').map_or(0, |i| i + 1);
    let mut seg = buf[at..].to_string();
    if !type_into(&mut seg, ch, back) {
        return false;
    }
    buf.truncate(at);
    buf.push_str(&seg);
    true
}

/// A typed value or pair: `v` or `v,w` as f64s (the second None when there is no comma); None for anything else.
pub fn parse_pair(buf: &str) -> Option<(f64, Option<f64>)> {
    let mut it = buf.split(',');
    let a = it.next()?.parse::<f64>().ok()?;
    let b = match it.next() {
        Some(t) => Some(t.parse::<f64>().ok()?),
        None => None,
    };
    if it.next().is_some() {
        return None;
    }
    Some((a, b))
}
