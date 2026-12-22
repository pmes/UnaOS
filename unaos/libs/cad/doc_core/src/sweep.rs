// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SWEEP-PATH (LEDGER SR1629): the `sweep` statement's own half: `sweep <id> sketch=<s> outer=<entity> path=<sketch>`.
//!
//! The path is a sketch: every line and arc in it, in any order, one open chain (points and constraints are free to stand beside
//! them). The outline's sketch stands across one end of it, facing along it. brep_core's `sweep` carries it.
//!
//! THE WORDS. The wall that outline entity `e` makes along path entity `p` is `[swept sweep p.e]`: an EntityId of its own
//! ([`wall_id`]), made from the statements that declare the two, spelled in the document's one id map as a hole's faces are. A
//! dotted word is no statement id, so none collides; a run added to the path before it leaves the word as it is.

use crate::{Doc, Stmt, Tol};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use brep_core::{Brep, Frame, Refusal};
use core::f64::consts::TAU;
use sketch_core::{Arc2, Edge, Entity, EntityId, PointRef, Profile, Sketch};

/// Above every hole's segment ids, below the gone placeholders.
pub(crate) const BASE: u32 = 1 << 31;
/// The statements an entity may be declared among for a sweep to name its walls.
const SPAN: u32 = (1 << 15) - 1;

pub const TOO_FAR: &str = "a sweep names its walls by its sketches' statements, which must be among the first 32,767 of the document";
pub const NO_CIRCLE: &str = "the path has a circle in it, which has no end to start from; a path is lines and arcs (use a revolve for a ring)";

/// The EntityId of the wall outline statement `e` makes along path statement `p`.
pub fn wall_id(p: u32, e: u32) -> u32 {
    BASE | (p.min(SPAN) << 15) | e.min(SPAN)
}

/// The later of the two statements a wall's id is made from.
pub(crate) fn declared_at(i: u32) -> usize {
    (((i - BASE) >> 15).max(i & SPAN)) as usize
}

/// The entities of sketch `sk` with the statements that declare them.
pub(crate) fn entities(doc: &Doc, sk: &str) -> Vec<(String, u32)> {
    doc.stmts
        .iter()
        .enumerate()
        .filter_map(|(i, s)| match s.plain() {
            Stmt::Line { id, sketch, .. } | Stmt::Circle { id, sketch, .. } | Stmt::Arc { id, sketch, .. } if sketch == sk => Some((id.clone(), i as u32)),
            _ => None,
        })
        .collect()
}

/// Every wall a sweep of the outline's entities along the path's could make, each with its word and EntityId.
pub(crate) fn words(outline: &[(String, u32)], path: &[(String, u32)]) -> Vec<(String, u32)> {
    path.iter().flat_map(|(p, i)| outline.iter().map(move |(e, j)| (format!("{p}.{e}"), wall_id(*i, *j)))).collect()
}

/// The solid: `p` (its segments' sources the declaring statements) placed by `frame`, along every line and arc of `path` placed by
/// `pf`; `doc_id` the statement that declares one of the path's entities.
pub(crate) fn build(p: &Profile, frame: &Frame, path: &Sketch, pf: &Frame, doc_id: &dyn Fn(EntityId) -> Option<u32>, tol: Tol) -> Result<Brep, Refusal> {
    let mut edges = Vec::new();
    for (i, e) in path.entities().iter().enumerate() {
        let id = EntityId(i as u32);
        let at = |r: PointRef| path.point(r).ok_or(Refusal::BadRef { what: "path point" });
        let src = EntityId(doc_id(id).unwrap_or(u32::MAX));
        match e {
            Entity::Line { .. } => edges.push(Edge::Line { from: at(PointRef::Start(id))?, to: at(PointRef::End(id))?, src }),
            Entity::Arc { r, .. } => {
                // The arc's own radius and angles, as sketch_core's `profiles` reads them: counter-clockwise, up to a turn.
                let x = path.params();
                let turn = x[r + 2] - x[r + 1];
                let sweep = turn - TAU * libm::floor(turn / TAU);
                let arc = Arc2 { centre: at(PointRef::Centre(id))?, radius: x[*r], start: x[r + 1], sweep: if sweep > 0.0 { sweep } else { TAU } };
                edges.push(Edge::Arc { arc, src });
            }
            Entity::Circle { .. } => return Err(Refusal::Unsupported(NO_CIRCLE)),
            _ => {}
        }
    }
    let far = |e: &Edge| e.src().0 >= SPAN;
    if edges.iter().chain(&p.outer.edges).chain(p.holes.iter().flat_map(|h| &h.edges)).any(far) {
        return Err(Refusal::Unsupported(TOO_FAR));
    }
    brep_core::sweep(p, frame, &edges, pf, &|e, r| EntityId(wall_id(r.0, e.0)), tol)
}

/// The word of the wall outline entity `e` makes along path entity `p`.
pub fn wall_word(p: &str, e: &str) -> String {
    format!("[swept sweep {p}.{e}]")
}
