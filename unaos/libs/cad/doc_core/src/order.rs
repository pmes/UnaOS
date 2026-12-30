//! CHARTER: Vug (CODEX §2, 3D) — shared-core: a part joined before what it hangs from (JOIN-ORDER, LEDGER SR1992). A join that leaves its body in pieces is refused at its
//! line, for a body is one piece; where a later line would have held the two together, a person is told which line to move, and where to.
//!
//! The move is tried before it is told: the document as far as that later line, with the refused one after it, replayed. Nothing of a try is kept, and the document is not
//! touched. A replay itself never tries: only who shows a person the refusal asks here.

use crate::{Doc, Failure, Fault, Stmt, replay};
use alloc::string::{String, ToString};

/// The most later joins tried, nearest first.
pub const TRIES: usize = 8;

/// `f` as a person reads it: with the line to move, where moving one is all it takes to hold the body together there; else as it stands. `watch` is told the share of the
/// tries done before each, and stops them by saying no: it is said as it stands then.
pub fn said(doc: &Doc, f: &Failure, watch: &mut dyn FnMut(f64) -> bool) -> String {
    below(doc, f, watch).unwrap_or_else(|| f.to_string())
}

fn below(doc: &Doc, f: &Failure, watch: &mut dyn FnMut(f64) -> bool) -> Option<String> {
    let Fault::MultipleSolids { solids } = f.fault else { return None };
    let i = doc.stmts.iter().position(|s| s.id() == Some(f.id.as_str()))?;
    let joined = |s: &Stmt| if let Stmt::Combined { op: brep_core::Op::Union, into, .. } = s.evaluated() { Some(into.clone()) } else { None };
    let into = joined(&doc.stmts[i])?;
    // As far as the first line that reads the one to be moved.
    let end = (i + 1..doc.stmts.len()).find(|&j| doc.stmts[j].refs().contains(&f.id.as_str())).unwrap_or(doc.stmts.len());
    let later: alloc::vec::Vec<usize> = (i + 1..end).filter(|&j| joined(&doc.stmts[j]).as_ref() == Some(&into)).take(TRIES).collect();
    for (k, &j) in later.iter().enumerate() {
        if !watch(k as f64 / later.len() as f64) {
            return None;
        }
        let mut stmts = doc.stmts[..=j].to_vec();
        let moved = stmts.remove(i);
        stmts.push(moved);
        let r = replay(&Doc { tol: doc.tol, stmts, lines: alloc::vec::Vec::new() }, doc.tol);
        if r.failures.is_empty() && r.bodies.iter().any(|b| b.id == into && b.brep.solids.len() == 1) {
            let (here, there) = (doc.line(i), doc.line(j));
            return Some(alloc::format!(
                "line {here}, {}: it does not touch {into} yet, so the body would be in {solids} pieces; line {there}, {}, reaches both: move line {here} to below line {there}",
                f.id,
                doc.stmts[j].id().unwrap_or("")
            ));
        }
    }
    None
}
