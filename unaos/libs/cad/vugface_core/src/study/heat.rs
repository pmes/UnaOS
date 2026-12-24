// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The study screen: heat (FEA-CONDUCTION, LEDGER SR1736): its rows, its values, the temperatures in colour.

use super::*;
use doc_core::HeatAnswer;

pub(super) const TITLE: &str = "temperature (K from the one the part was made at)";

/// The heat rows, after the loads.
pub(super) fn rows<X: Face>(view: &View<X>, doc: &Doc, study: &str, failed: &dyn Fn(&str) -> Option<String>) -> Vec<Row> {
    let (_, load) = items_of(doc, study);
    load.into_iter()
        .filter_map(|i| {
            let Stmt::Heat { id, kind, face, step, .. } = doc.stmts[i].plain() else { return None };
            let fail = failed(id);
            let on = if face == doc_core::REST { "every face no other heat names" } else { face };
            let words = format!("heat {id}: {} on {on}{}{}{}{}", heat_words(kind), bonded::on_body(&doc.stmts[i]), joint::step_words(*step), face_note(view, id), fail.as_ref().map(|w| format!(" ! {w}")).unwrap_or_default());
            Some(Row { kind: RowKind::Load(i), words, critical: fail.is_some() })
        })
        .collect()
}

/// The words of a kind in the chooser and in "click a face for the ...".
pub(super) fn name(k: &HeatKind) -> &'static str {
    match k {
        HeatKind::Held(_) => "heat: a face kept at a temperature",
        HeatKind::Power(_) => "heat: watts put into a face",
        HeatKind::Film { .. } => "heat: a face that loses heat to air",
    }
}

pub(super) fn kind_default(i: usize) -> HeatKind {
    match HEAT_KINDS[i] {
        "held" => HeatKind::Held(50.0),
        "power" => HeatKind::Power(10.0),
        _ => HeatKind::Film { film: 10.0, air: 0.0 },
    }
}

const AIR: &str = "the air's temperature, from the one the part was made at";

pub(super) fn steps(k: &HeatKind) -> Vec<Step> {
    match k {
        HeatKind::Held(_) => vec![Step::Face, Step::Number("temperature, from the one the part was made at", "K")],
        HeatKind::Power(_) => vec![Step::Face, Step::Number("heat put in (a minus takes it out)", "W")],
        HeatKind::Film { .. } => vec![Step::Face, Step::Number("heat lost to air (still air: about 5 to 10, recalled)", "W/(m² K)"), Step::Number(AIR, "K")],
    }
}

/// The value the step named `step` types.
pub(super) fn value(k: &HeatKind, step: &str) -> f64 {
    match k {
        HeatKind::Held(v) | HeatKind::Power(v) => *v,
        HeatKind::Film { air, .. } if step == AIR => *air,
        HeatKind::Film { film, .. } => *film,
    }
}

pub(super) fn set(k: &mut HeatKind, step: &str, v: f64) -> Result<(), String> {
    match k {
        HeatKind::Held(x) | HeatKind::Power(x) => *x = v,
        HeatKind::Film { air, .. } if step == AIR => *air = v,
        HeatKind::Film { .. } if !(v > 0.0) => return Err("heat lost to air: a figure above 0 W/(m² K)".into()),
        HeatKind::Film { film, .. } => *film = v,
    }
    Ok(())
}

/// The current result is temperatures alone.
pub(super) fn alone<X: Face>(view: &View<X>) -> bool {
    kind_current(view) && view.study.kind.as_ref().is_some_and(|k| matches!(k.solved.answer, KindAnswer::Heat(_)))
}

fn range(h: &HeatAnswer) -> (f64, f64) {
    (h.temperatures.coldest.value, h.temperatures.hottest.value)
}

/// Each drawn node's colour, the coldest to the hottest; None for a result that is no temperature.
pub(super) fn colours(a: &KindAnswer) -> Option<Vec<[u8; 3]>> {
    let KindAnswer::Heat(h) = a else { return None };
    let (lo, hi) = range(h);
    // One temperature all over (to rounding) is one colour, not the colours of its rounding.
    let span = if hi - lo > 1e-9 * hi.abs().max(lo.abs()) { hi - lo } else { f64::INFINITY };
    Some(h.drawn.iter().map(|t| ramp((t - lo) / span)).collect())
}

/// The bar's six labels, top to bottom.
pub(super) fn labels(a: &KindAnswer) -> Option<Vec<String>> {
    let KindAnswer::Heat(h) = a else { return None };
    let (lo, hi) = range(h);
    Some((0..6).map(|k| format!("{} K", num(hi - (hi - lo) * k as f64 / 5.0))).collect())
}

/// The pointer's reading on a triangle of the drawn surface.
pub(super) fn reading(h: &HeatAnswer, t: &[u32; 3]) -> String {
    format!("{} K", num(t.iter().map(|&i| h.drawn.get(i as usize).copied().unwrap_or(0.0)).sum::<f64>() / 3.0))
}

/// FEA-WARMING-ASKED (SR1847): the study row's last questions, in a study with heat.
pub(super) const TIME: &str = "how its heat stands after how long (nothing typed: how long it takes comes next)";
pub(super) const REACH: &str = "how long until every place is so much warmer, under 0 cooler (nothing typed: once the heat has settled)";

/// When the study `i` reads its heat, and whether its row asks: it has heat and nothing a time cannot stand beside, or has a time already.
pub(super) fn asked(doc: &Doc, i: usize, study: &str) -> (Option<fea_core::heat::warming::Until>, bool) {
    let Some(Stmt::Study { until, kind, cycle, .. }) = doc.stmts.get(i).map(|s| s.plain()) else { return (None, false) };
    let heat = doc.stmts.iter().any(|s| matches!(s.plain(), Stmt::Heat { study: of, .. } if of == study));
    (*until, until.is_some() || heat && kind.is_none() && cycle.is_none())
}

impl Draft {
    /// The questions of its time: the second only where the first is answered with nothing.
    pub(super) fn times(&self) -> Vec<Step> {
        use fea_core::heat::warming::Until;
        let natural = matches!(self.what, What::Study { kind: Some(_), .. });
        match self.until {
            _ if !self.timed || natural && self.until.is_none() => Vec::new(),
            Some(Until::Time(_)) => vec![Step::Number(TIME, "s")],
            _ => vec![Step::Number(TIME, "s"), Step::Number(REACH, "K")],
        }
    }

    /// What the question starts from.
    pub(super) fn time_text(&self, of: &str) -> String {
        use fea_core::heat::warming::Until;
        match self.until {
            Some(Until::Time(t)) if of == TIME => plain(t),
            Some(Until::Reach(k)) if of == REACH => plain(k),
            _ => String::new(),
        }
    }

    /// The answer typed to it; Err says what is wrong.
    pub(super) fn take_time(&mut self, of: &str) -> Result<(), String> {
        use fea_core::heat::warming::Until;
        let t = self.text.trim();
        let x = t.parse::<f64>().ok().filter(|x| x.is_finite());
        self.until = match (of == TIME, x) {
            (true, _) if t.is_empty() => self.until.filter(|u| matches!(u, Until::Reach(_))),
            (false, _) if t.is_empty() => None,
            (true, Some(x)) if x > 0.0 => Some(Until::Time(x)),
            (false, Some(x)) if x != 0.0 => Some(Until::Reach(x)),
            (true, _) => return Err("how long: one number of seconds over 0, or nothing".into()),
            (false, _) => return Err("how much warmer: one number of kelvin, not 0 (under 0: cooler), or nothing".into()),
        };
        Ok(())
    }
}

/// FEA-WARMING (SR1800): what the study's row says of its time.
pub(super) fn until_words(u: fea_core::heat::warming::Until) -> String {
    use fea_core::heat::warming::Until;
    match u {
        Until::Time(t) => format!("as its heat stands after {} s", plain(t)),
        Until::Reach(k) if k < 0.0 => format!("until every place has cooled past {} K", plain(k)),
        Until::Reach(k) => format!("until every place has passed {} K", plain(k)),
    }
}
