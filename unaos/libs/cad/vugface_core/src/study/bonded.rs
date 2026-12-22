// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The study screen over SEVERAL BODIES glued where they touch (FEA-MULTIMATERIAL, LEDGER SR1588): the words of its
//! result, one body at a time and each against its own strength; the zone each body's peak leaves out; which body a picked
//! face is on; and the key that glues one more body in. THE RULE: no factor of safety is ever said for the assembly; the
//! lowest is said with the body it is of.

use super::*;
use doc_core::SolvedBody;

/// The bodies of study `id` after its first.
pub(super) fn more(doc: &Doc, id: &str) -> Vec<String> {
    doc.stmts.iter().find(|s| matches!(s.plain(), Stmt::Study { .. }) && s.id() == Some(id)).map(|s| s.more().to_vec()).unwrap_or_default()
}

/// The study row's bodies: the one, or `a, b, c glued together`.
pub(super) fn names(doc: &Doc, id: &str, of: &str) -> String {
    let m = more(doc, id);
    if m.is_empty() { of.to_string() } else { format!("{of}, {} glued together", m.join(", ")) }
}

/// The material row's tail: each further body's own material.
pub(super) fn materials(doc: &Doc, id: &str) -> String {
    more(doc, id).iter().map(|b| match material_of(doc, b) {
        Some((_, mid, lib)) => format!("; {b} has {mid}: {}", material_line(&lib)),
        None => format!("; {b} has none"),
    }).collect()
}

/// ` of <body>` where a support's or load's statement names its body.
pub(super) fn on_body(s: &Stmt) -> String {
    s.more().first().map(|b| format!(" of {b}")).unwrap_or_default()
}

/// The id of the drawn body `k`, for a face picked on it in a study over several bodies.
pub(super) fn picked_on<X: Face>(view: &View<X>, k: u32) -> Option<String> {
    let (_, id, ..) = current(view)?;
    if more(&view.design.journal.doc, &id).is_empty() {
        return None;
    }
    cache(view)?.bodies.get(k as usize).cloned()
}

/// `g`: glue the next body that has a material into the study (after the last, back to its first body alone).
pub(super) fn glue_next<X: Face>(view: &mut View<X>) -> bool {
    let doc = view.design.journal.doc.clone();
    let Some((i, id, of, ..)) = current(view) else {
        view.study.status = Some(("no study yet: Enter makes one, then g glues a body to it".into(), true));
        return true;
    };
    let Some(bodies) = cache(view).map(|c| c.bodies.clone()) else { return false };
    let mut held = more(&doc, &id);
    let free: Vec<String> = bodies.into_iter().filter(|b| *b != of && !held.contains(b)).collect();
    match free.iter().find(|b| material_of(&doc, b).is_some()) {
        Some(b) => held.push(b.clone()),
        None if held.is_empty() => {
            view.study.status = Some(match free.first() {
                Some(b) => (format!("body {b} has no material: write `material <id> of={b} lib=<library id>` in the document, then g glues it in"), true),
                None => ("there is no other body to glue in".into(), true),
            });
            return true;
        }
        None => held.clear(),
    }
    let Stmt::Study { .. } = doc.stmts[i].plain() else { return false };
    let mut stmts = doc.stmts.clone();
    // The statement's own values kept, expressions too: only its bodies change.
    stmts[i] = match doc.stmts[i].clone() {
        Stmt::Driven { stmt, exprs } => {
            let inner = match *stmt {
                Stmt::Bodies { stmt, .. } => *stmt,
                s => s,
            };
            Stmt::Driven { stmt: alloc::boxed::Box::new(inner.with_more(held)), exprs }
        }
        Stmt::Bodies { stmt, .. } => (*stmt).with_more(held),
        s => s.with_more(held),
    };
    let r = commit(view, stmts);
    after_commit(view, r)
}

/// The nodes drawn at the top colour and never read as a figure: every body's own (`left_out`).
pub(super) fn zone(s: &Solved) -> Vec<bool> {
    let mut out = Vec::new();
    for b in &s.bodies {
        let r = &b.answer.result;
        match &b.answer.settled {
            Some(x) => out.extend(left_out(&b.mesh, x, &b.peak)),
            None if b.peak.singular.is_some() => {
                let n = r.worst.node as u32;
                let mut z = vec![false; b.mesh.nodes.len()];
                b.mesh.tets.iter().filter(|t| t.contains(&n)).for_each(|t| t.iter().for_each(|&k| z[k as usize] = true));
                out.extend(z);
            }
            None => out.extend(core::iter::repeat_n(false, b.mesh.nodes.len())),
        }
    }
    out
}

/// The body holding drawn node `n`, and `n` on that body's own mesh.
fn at(s: &Solved, mut n: usize) -> Option<(&SolvedBody, usize)> {
    for b in &s.bodies {
        if n < b.mesh.nodes.len() {
            return Some((b, n));
        }
        n -= b.mesh.nodes.len();
    }
    None
}

/// Why node `n` carries no figure.
pub(super) fn zone_words<X: Face>(view: &View<X>, s: &Solved, n: usize) -> String {
    let Some((b, k)) = at(s, n) else { return String::new() };
    let why = match b.answer.settled.as_ref().filter(|x| x.skip[k]) {
        Some(x) => no_figure(x, &|id| face_said(view, &b.mesh, id)),
        None => b.peak.sentences().into_iter().next().unwrap_or_default(),
    };
    format!("{}: {why}", b.of)
}

/// A finished check: each body's trust put on it, the whole's from the body it shows.
pub(super) fn checked(s: &mut Solved, ts: Vec<PeakTrust>) {
    for (b, t) in s.bodies.iter_mut().zip(ts) {
        if b.answer.result.worst.von_mises == s.result.worst.von_mises && b.answer.result.worst.point == s.result.worst.point {
            s.peak = t.clone();
        }
        b.peak = t;
    }
}

/// THE LINES of a result over several bodies, in order: the lowest factor of safety with its body, that the bodies are
/// glued, then each body: its peak, how far to trust it, its safety against its own strength, what is left out near a
/// bond's edge; then what one solve says of all of them.
pub(super) fn lines<X: Face>(view: &View<X>, s: &Shown) -> Vec<String> {
    let r = &s.solved.result;
    let mut out = Vec::new();
    // Only a body whose peak can be trusted has a figure.
    let figure = |b: &SolvedBody| b.answer.factor().filter(|_| b.peak.singular.is_none());
    let low = s.solved.bodies.iter().filter_map(|b| figure(b).map(|f| (b, f))).min_by(|a, b| a.1.total_cmp(&b.1));
    let silent: Vec<&str> = s.solved.bodies.iter().filter(|b| figure(b).is_none()).map(|b| b.of.as_str()).collect();
    out.push(match low {
        Some((b, f)) => {
            let f = format!("{} in {}", num(f), b.of);
            format!(
                "the lowest factor of safety is {}{}",
                b.answer.settled.as_ref().map(|x| x.away_words(&f, &|id| face_said(view, &b.mesh, id))).unwrap_or(f),
                if silent.is_empty() { String::new() } else { format!("; none is given for {} (below)", silent.join(", ")) }
            )
        }
        None => "no body has a factor of safety that can be given (below)".to_string(),
    });
    out.push(fea_core::bonded::GLUED.to_string());
    out.extend(r.cost.floor_sentence());
    for b in &s.solved.bodies {
        let q = &b.answer.result;
        let own = |w: String| format!("{}: {w}", b.of);
        let x = b.answer.settled.as_ref();
        let silent = x.and_then(|x| x.silent());
        let singular = b.peak.singular.is_some();
        let face = |id: Id| face_said(view, &b.mesh, id);
        let said = Said { who: &b.of, lib: &b.lib, peak: q.worst.von_mises, safety: &q.safety, trust: &b.peak, settled: x, at_singular: singular, face: &face };
        // A peak too few elements are left for is no figure; one the mesh is too coarse at is said with its gap.
        if matches!(silent, None | Some(fea_core::settled::Silent::Gap)) {
            out.extend(said.peak_line().into_iter().chain(b.peak.sentences()).map(own));
        }
        out.extend(said.safety_lines().into_iter().map(own));
        if let Some(o) = q.outside_linear.as_ref().filter(|o| matches!(o.tripped, fea_core::Tripped::Strain | fea_core::Tripped::Both)) {
            // The linear model's test reads the whole field, the places left out with it.
            let at = match o.strain {
                Some(e) if e.at != q.worst.point => " at a place left out",
                _ if singular => " at the singular point",
                _ => "",
            };
            out.push(own(format!("beyond linear: the stress passes this body's yield strength{at}; a linear study says nothing past yield")));
        }
        out.extend(coarse_lines(view, &b.mesh, &q.coarse).into_iter().map(own));
    }
    out.extend(temperature(view, s));
    let moves = |b: &SolvedBody| b.answer.result.outside_linear.as_ref().filter(|o| matches!(o.tripped, fea_core::Tripped::Displacement | fea_core::Tripped::Both)).map(|o| o.displacement);
    if let Some(d) = s.solved.bodies.iter().filter_map(moves).max_by(|a, b| a.value.total_cmp(&b.value)) {
        out.push(format!("beyond linear: the largest displacement {} mm passes {} mm (a share of the bodies' size); a linear study assumes small ones", num(d.value), num(d.limit)));
    }
    out.push(format!("{} degrees of freedom, solved in {} s", r.cost.dofs, num(s.secs)));
    out
}

/// The line a temperature adds: each body's own expansion, and that strengths are at room temperature.
fn temperature<X: Face>(view: &View<X>, s: &Shown) -> Option<String> {
    let st = cache(view)?.studies.iter().find(|x| x.id == s.id)?;
    let dt: f64 = st.loads.iter().filter_map(|(_, l)| if let fea_core::Load::Temperature { delta } = l { Some(*delta) } else { None }).reduce(|a, b| a + b)?;
    let each: Vec<String> = core::iter::once((&st.of, &st.material, &st.lib))
        .chain(st.others.iter().map(|p| (&p.of, &p.material, &p.lib)))
        .map(|(of, m, lib)| match m.field(material_core::Field::Expansion) {
            Ok(a) => format!("{of} expanding {} per K ({lib}{})", a.value(), if a.is_recalled() { ", recalled" } else { "" }),
            Err(_) => format!("{of} by its expansions across and along its build axis ({lib})"),
        })
        .collect();
    Some(format!(
        "a uniform temperature change of {} K, {}: each factor of safety compares with the strength at room temperature; a lower strength when hot is not modelled",
        plain(dt),
        each.join(", ")
    ))
}
