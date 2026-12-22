// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-FATIGUE (SR1733) on the study screen: `c` says how the loads swing (the document's `cycle=`), and a stress result then says
//! how long that would last, by fea_core's `fatigue`, in words that say what is not in it.

use super::*;
use fea_core::{Cycle, Life};

/// Said with every figure: what it is, and what it leaves out, each way.
pub const ESTIMATE: &str = "an estimate from the stress read, not a life to expect";
pub const LESS: &str = "what makes a real part last less, none of it counted here: surface finish, size, welds, corrosion, a steady load beside the swinging one";
pub const MORE: &str = "what makes it last more: a sharp notch counts for less in fatigue than its full stress, and a place that is pressed is counted here as if it were pulled";

/// The swing in a few words.
pub fn swing_words(c: Cycle) -> &'static str {
    match c {
        Cycle::Reversed => "all loads swinging equally both ways",
        Cycle::ZeroToMax => "all loads put on and taken off",
    }
}

/// `n` with a comma between thousands.
fn thousands(n: f64) -> String {
    let d = format!("{n:.0}");
    let mut out = String::new();
    for (i, c) in d.chars().enumerate() {
        if i > 0 && (d.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// 1e6, 5e8: a figure's own cycles.
fn cycles(n: f64) -> String {
    format!("{n:e}")
}

/// The sentences of one body (`Said`) under the swing `c`; the factor never without the places it is read away from.
pub(super) fn lines(s: &Said, m: &material_core::Material, c: Cycle) -> Vec<String> {
    let head = format!("fatigue, {}", swing_words(c));
    if s.at_singular || s.trust.singular.is_some() || s.settled.is_some_and(|x| x.silent().is_some()) {
        return vec![format!("{head}: not given: the stress it would be read from is not a reliable number (above)")];
    }
    let f = match fea_core::fatigue(m, c, s.peak) {
        Ok(f) => f,
        Err(fea_core::FeaError::Material(material_core::MaterialError::MaterialField { field: material_core::Field::Endurance, .. })) => {
            return vec![format!("{head}: not given: the library holds no figure for how {} lasts under a swinging load", s.lib)];
        }
        Err(e) => return vec![format!("{head}: not given: {e}")],
    };
    let Some(n) = f.factor else { return vec![format!("{head}: nothing is stressed")] };
    let places = s.settled.filter(|x| !x.places.is_empty());
    let figure = places.map_or_else(|| num(n), |x| x.away_words(&num(n), s.face));
    let origin = f.origin.as_ref().map(|o| format!(", {o}")).unwrap_or_default();
    let limit = if f.limit { String::new() } else { format!("; no endurance limit: figure is at {} cycles", cycles(f.cycles)) };
    let ultimate = m.field(material_core::Field::Ultimate).ok().and_then(|u| u.origin()).map(|o| format!(" ({o})")).unwrap_or_default();
    let life = match f.life {
        Life::Beyond(n) => format!("beyond {} cycles by this figure", cycles(n)),
        Life::About(n) => format!("about {} cycles by this figure", thousands(n)),
        Life::Few => "under 1,000 cycles, where this rule does not reach".to_string(),
        Life::Yields(y) => format!("no life is given: the stress passes the yield strength {} MPa the first time", plain(y)),
    };
    let mut out = vec![format!(
        "{head}: factor {figure} against {} MPa borne for {} cycles ({}{origin}{limit}), by Goodman's line to the ultimate {} MPa{ultimate}: {life}",
        num(f.endurance),
        cycles(f.cycles),
        s.lib,
        num(f.ultimate)
    )];
    if let Some(y) = s.safety.as_ref().ok().and_then(|x| x.factor) {
        out.push(match y < n {
            true => format!("the lower of the two factors governs: {} against a load that stands, not {} in fatigue", num(y), num(n)),
            false => format!("the lower of the two factors governs: {} in fatigue, not {} against a load that stands", num(n), num(y)),
        });
    }
    out.push(ESTIMATE.to_string());
    out.push(LESS.to_string());
    out.push(MORE.to_string());
    if places.is_some() {
        out.push("a crack starts at just such places as those named: nothing is said of how long they last".to_string());
    }
    out
}

/// `s`, a study statement under whatever wraps it, swinging as `c` says.
fn swung(s: Stmt, c: Option<Cycle>) -> Stmt {
    match s {
        Stmt::Driven { stmt, exprs } => Stmt::Driven { stmt: alloc::boxed::Box::new(swung(*stmt, c)), exprs },
        Stmt::Bodies { stmt, more } => Stmt::Bodies { stmt: alloc::boxed::Box::new(swung(*stmt, c)), more },
        Stmt::Study { id, of, h, elements, budget, quarter, kind, modes, .. } => Stmt::Study { id, of, h, elements, budget, quarter, kind, modes, cycle: c },
        s => s,
    }
}

/// `c`: the loads stand, swing both ways, go on and off, stand again. The stress does not change with it, so a result that was
/// current stays so and says the new figure at once.
pub(super) fn next_swing<X: Face>(view: &mut View<X>) -> bool {
    let Some((i, ..)) = current(view) else {
        view.study.status = Some(("no study yet: Enter makes one, then c says how its loads swing".into(), true));
        return true;
    };
    let mut stmts = view.design.journal.doc.stmts.clone();
    let next = match stmts[i].plain() {
        Stmt::Study { cycle: None, .. } => Some(Cycle::Reversed),
        Stmt::Study { cycle: Some(Cycle::Reversed), .. } => Some(Cycle::ZeroToMax),
        _ => None,
    };
    let live = is_current(view);
    stmts[i] = swung(stmts[i].clone(), next);
    let r = commit(view, stmts);
    if r.is_ok() && live {
        let text = text_of(view);
        if let Some(s) = view.study.shown.as_mut() {
            s.text = text;
        }
    }
    view.study.page = 0;
    after_commit(view, r)
}
