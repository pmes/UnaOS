// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-FATIGUE (SR1733) on the study screen: `c` says how the loads swing (the document's `cycle=`), and a stress result then says
//! how long that would last, by fea_core's `fatigue`, in words that say what is not in it.

use super::*;
use doc_core::SwingAnswer;
use fea_core::{Beside, Cycle, End, Life};

/// Said with every figure: what it is, and what it leaves out, each way.
pub const ESTIMATE: &str = "an estimate from the stress read, not a life to expect";
pub const LESS: &str = "what makes a real part last less, none of it counted here: surface finish, size, welds, corrosion, a steady load beside the swinging one";
pub const MORE: &str = "what makes it last more: a sharp notch counts for less in fatigue than its full stress, and a place that is pressed is counted here as if it were pulled";

/// [`LESS`] where a steady load is counted (SR1761).
pub const LESS_BESIDE: &str = "what makes a real part last less, none of it counted here: surface finish, size, welds, corrosion";
/// [`MORE`] where a load stands beside the swinging ones.
pub const MORE_BESIDE: &str = "what makes it last more: a sharp notch counts for less in fatigue than its full stress, and a push is counted here as if it were a pull, one that stands as well as one that swings";
/// MATERIAL-BOLTS (SR1912): said wherever the endurance is worked out from the ultimate.
pub const HALF: &str = "what it bears swinging is taken as half its ultimate: a rule of thumb for polished steel bars, not a test of this steel";

fn thumb(m: &material_core::Material) -> Option<String> {
    let derived = m.field(material_core::Field::Endurance).is_ok_and(|e| matches!(e.provenance(), material_core::Provenance::Derived { .. }));
    derived.then(|| HALF.to_string())
}
/// The tail of a load's row that stands.
pub(super) const STANDS: &str = ", stands while the others swing";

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

const NO_STRESS: &str = "it holds no stress (above)";

/// 1e6, 5e8: a figure's own cycles.
fn cycles(n: f64) -> String {
    format!("{n:e}")
}

/// The sentences of one body (`Said`) under the swing `c`; the factor never without the places it is read away from.
pub(super) fn lines(s: &Said, m: &material_core::Material, c: Cycle, st: &StudyOut, beside: Option<&SwingAnswer>, joint: Option<&doc_core::SolvedJoint>) -> Vec<String> {
    if let Some(w) = beside {
        return beside_lines(s, m, c, st, w, joint);
    }
    let head = format!("fatigue, {}", swing_words(c));
    if s.settled.is_some_and(|x| x.free.is_some()) {
        return vec![format!("{head}: not given: {NO_STRESS}")]; // FEA-WARM-SHARE (SR1907)
    }
    if s.at_singular || s.trust.singular.is_some() || s.settled.is_some_and(|x| x.silent().is_some()) {
        return vec![format!("{head}: not given: the stress it would be read from is not a reliable number (above)")];
    }
    let f = match fea_core::fatigue(m, c, s.peak) {
        Ok(f) => f,
        Err(e) => return vec![not_given(&head, &e, s.lib)],
    };
    let Some(n) = f.factor else { return vec![format!("{head}: nothing is stressed")] };
    let places = s.settled.filter(|x| !x.places.is_empty());
    let figure = places.map_or_else(|| num(n), |x| x.away_words(&num(n), s.face));
    let mut out = vec![line_words(&head, &figure, &f, m, s.lib)];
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
    out.extend(thumb(m));
    out
}

/// `s`, a study statement under whatever wraps it, swinging as `c` says.
fn swung(s: Stmt, c: Option<Cycle>) -> Stmt {
    match s {
        Stmt::Driven { stmt, exprs } => Stmt::Driven { stmt: alloc::boxed::Box::new(swung(*stmt, c)), exprs },
        Stmt::Bodies { stmt, more } => Stmt::Bodies { stmt: alloc::boxed::Box::new(swung(*stmt, c)), more },
        Stmt::Study { id, of, h, elements, budget, quarter, kind, modes, until, .. } => Stmt::Study { id, of, h, elements, budget, quarter, kind, modes, cycle: c, until },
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
    // SR1761: a load marked to stand says so only while the others swing, so the study goes on swinging.
    let id = stmts[i].id().unwrap_or_default().to_string();
    let some_stand = stmts.iter().any(|s| matches!(s.plain(), Stmt::Load { study, stands: true, .. } | Stmt::Support { study, stands: true, .. } if *study == id));
    let next = match stmts[i].plain() {
        Stmt::Study { cycle: None, .. } => Some(Cycle::Reversed),
        Stmt::Study { cycle: Some(Cycle::Reversed), .. } => Some(Cycle::ZeroToMax),
        _ if some_stand => Some(Cycle::Reversed),
        _ => None,
    };
    // Where something stands the swinging loads are solved by themselves: a result without that is to be run again.
    let heat = stmts.iter().any(|s| matches!(s.plain(), Stmt::Heat { study, .. } if *study == id));
    // A study in steps is solved for the one way it swings (SR1842).
    let live = is_current(view) && view.study.shown.as_ref().is_none_or(|s| s.solved.joint.is_none()) && (!heat || next.is_none() || view.study.shown.as_ref().is_some_and(|s| !s.solved.swing.is_empty()));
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

fn not_given(head: &str, e: &fea_core::FeaError, lib: &str) -> String {
    match e {
        fea_core::FeaError::Material(material_core::MaterialError::MaterialField { field: material_core::Field::Endurance, .. }) => {
            format!("{head}: not given: the library holds no figure for how {lib} lasts under a swinging load")
        }
        e => format!("{head}: not given: {e}"),
    }
}

/// THE sentence of a factor: against which figures, where they come from, and the life.
fn line_words(head: &str, figure: &str, f: &fea_core::Fatigue, m: &material_core::Material, lib: &str) -> String {
    let origin = f.origin.as_ref().map(|o| format!(", {o}")).unwrap_or_default();
    let limit = if f.limit { String::new() } else { format!("; no endurance limit: figure is at {} cycles", cycles(f.cycles)) };
    let ultimate = m.field(material_core::Field::Ultimate).ok().and_then(|u| u.origin()).map(|o| format!(" ({o})")).unwrap_or_default();
    let life = match f.life {
        Life::Beyond(n) => format!("beyond {} cycles by this figure", cycles(n)),
        Life::About(n) => format!("about {} cycles by this figure", thousands(n)),
        Life::Few => "under 1,000 cycles, where this rule does not reach".to_string(),
        Life::Yields(y) => format!("no life is given: the stress passes the yield strength {} MPa the first time", plain(y)),
    };
    format!(
        "{head}: factor {figure} against {} MPa borne for {} cycles ({lib}{origin}{limit}), by Goodman's line to the ultimate {} MPa{ultimate}: {life}",
        num(f.endurance),
        cycles(f.cycles),
        num(f.ultimate)
    )
}

// ---- SR1761: some loads stand while the others swing ----

/// The study's row: how its loads swing, all of them or all but those that stand.
pub(super) fn row_words(doc: &Doc, study: &str, c: Cycle) -> String {
    let stands = |s: &Stmt| matches!(s.plain(), Stmt::Load { study: of, stands: true, .. } | Stmt::Support { study: of, stands: true, .. } | Stmt::Heat { study: of, .. } if of == study);
    match (doc.stmts.iter().any(stands), c) {
        (false, c) => swing_words(c).to_string(),
        (true, Cycle::Reversed) => "loads swinging equally both ways, but for what stands".to_string(),
        (true, Cycle::ZeroToMax) => "loads put on and taken off, but for what stands".to_string(),
    }
}

/// What swings and what stands, by the statements' ids.
fn who_swings(st: &StudyOut, c: Cycle) -> String {
    let pick = |stands: bool| -> Vec<String> { st.loads.iter().zip(&st.stands).filter(|x| *x.1 == stands).map(|x| x.0.0.id.clone()).collect() };
    let moved = |stands: bool| -> Vec<String> { st.supports.iter().zip(&st.support_stands).filter(|x| x.0.1.moves() && *x.1 == stands).map(|x| format!("the moved support {}", x.0.0.id)).collect() };
    let swing: Vec<String> = pick(false).into_iter().chain(moved(false)).collect();
    let stand: Vec<String> = pick(true).into_iter().chain(moved(true)).chain((!st.heats.is_empty()).then(|| "the heat".to_string())).collect();
    let how = match c {
        Cycle::Reversed => "swinging equally both ways",
        Cycle::ZeroToMax => "put on and taken off",
    };
    format!("{} {how}, {} standing", swing.join(", "), stand.join(", "))
}

fn beside_lines(s: &Said, m: &material_core::Material, c: Cycle, st: &StudyOut, w: &SwingAnswer, joint: Option<&doc_core::SolvedJoint>) -> Vec<String> {
    let joint = joint.filter(|_| w.only.is_some());
    let head = format!("fatigue, {}", joint.map_or_else(|| who_swings(st, c), |j| joint::who_swings(j, c)));
    let silent = |x: Option<&fea_core::Settled>| x.is_some_and(|x| x.silent().is_some());
    if s.settled.is_some_and(|x| x.free.is_some()) && w.settled.as_ref().is_some_and(|x| x.free.is_some()) {
        return vec![format!("{head}: not given: {NO_STRESS}")]; // FEA-WARM-SHARE (SR1907)
    }
    if s.at_singular || s.trust.singular.is_some() || w.singular || silent(s.settled) || silent(w.settled.as_ref()) {
        return vec![format!("{head}: not given: the stress it would be read from is not a reliable number")];
    }
    let b: &Beside = match w.read(c) {
        Ok(Some(b)) => b,
        Ok(None) => return vec![format!("{head}: not given: no place is left to read it at")],
        Err(e) => return vec![not_given(&head, e, s.lib)],
    };
    let f = &b.fatigue;
    let Some(n) = f.factor else { return vec![format!("{head}: nothing is stressed")] };
    // Every place left out of either answer.
    let places: Vec<String> = [s.settled, w.settled.as_ref()].into_iter().flatten().filter_map(|x| x.places_words(s.face)).fold(Vec::new(), |mut v, w| {
        if !v.contains(&w) {
            v.push(w);
        }
        v
    });
    // FEA-CREEP (SR1910): no life without what bounds it.
    let line_words = |head: &str, figure: &str, f: &fea_core::Fatigue, m: &material_core::Material, lib: &str| -> String {
        format!("{}{}", line_words(head, figure, f, m, lib), joint.and_then(joint::while_it_holds).unwrap_or_default())
    };
    let away = |x: String| if places.is_empty() { x } else { format!("{x} away from {}", places.join(", and from ")) };
    let at = |p: &geom_core::Vec3| format!("({}, {}, {}) mm", num(p.x), num(p.y), num(p.z));
    // FEA-THREAD (SR1902): a bolt lasts as long as the weakest of its shank, its thread and the fillet under its head.
    let bolt = joint.and_then(|j| j.bolts.iter().find(|b| b.of == s.who));
    let notches = bolt.and_then(|b| b.notches.as_ref()).zip(bolt.and_then(|b| b.thread.made));
    let of = |i: usize| notches.and_then(|(x, _)| x[i].fatigue.as_ref()?.as_ref().ok());
    let (thread, fillet) = (of(0).and_then(|f| f.factor), of(1).and_then(|f| f.factor));
    let mut out = Vec::new();
    let plain_n = n;
    let (mut n, mut lowest_yield) = (n, b.against_yield);
    if let (Some(t), Some(h), Some((x, made))) = (thread, fillet, notches) {
        let (low, place) = [(t, "in the thread"), (h, "under the head")].into_iter().fold((n, "in the plain shank"), |a, b| if b.0 < a.0 { b } else { a });
        out.push(format!("{head}: factor {} {place}, which governs: {} in the thread, {} under the head, {} in the plain shank{}", num(low), num(t), num(h), num(plain_n), joint.and_then(joint::while_it_holds).unwrap_or_default()));
        for (i, place, made) in [(0, "in the thread", format!(" ({} thread)", made.word())), (1, "under the head", String::new())] {
            if let Some(f) = of(i) {
                out.push(line_words(place, &num(f.factor.unwrap_or(f64::INFINITY)), f, m, s.lib));
                out.push(format!("{place} the stress swings by {} MPa about {} MPa, and what swings counts {} times{made}", num(x[i].amplitude), num(x[i].mean), num(x[i].kf)));
            }
        }
        n = low;
        lowest_yield = [x[0].against_yield, x[1].against_yield].into_iter().flatten().chain(lowest_yield).reduce(f64::min);
        out.push(line_words("in the plain shank", &away(num(plain_n)), f, m, s.lib));
    } else {
        out.push(line_words(&head, &away(num(plain_n)), f, m, s.lib));
    }
    out.push(format!("it is read at {}: the stress there swings by {} MPa about {} MPa", at(&b.at), num(f.amplitude), num(f.mean)));
    if let Some(y) = b.against_yield {
        let end = match (b.end, c) {
            (End::Loaded, _) => "with every load as written",
            (End::Other, Cycle::Reversed) => "at the other end of the swing, with the swinging loads turned round",
            (End::Other, Cycle::ZeroToMax) => "at the other end of the swing, with only what stands",
        };
        out.push(format!("the highest stress of the whole swing is {} MPa at {}, {end}: factor {} against yield", num(b.highest), at(&b.highest_at), away(num(y))));
        let y = lowest_yield.unwrap_or(y);
        let y_in = if notches.is_some() && y < b.against_yield.unwrap_or(y) { " in the thread" } else { "" };
        out.push(match y < n {
            true => format!("the lower of the two factors governs: {} against yield{y_in}, not {} in fatigue", num(y), num(n)),
            false => format!("the lower of the two factors governs: {} in fatigue, not {} against yield{y_in}", num(n), num(y)),
        });
    }
    out.extend(w.coarse(c).map(|x| format!("on the coarser mesh the {}factor in fatigue was {} ({} away)", if notches.is_some() { "plain shank's " } else { "" }, num(x), fea_core::peak::percent(((x - plain_n) / plain_n).abs(), true))));
    out.extend(joint.iter().flat_map(|j| joint::bolt_life(j, s.who)));
    out.push(ESTIMATE.to_string());
    out.push(LESS_BESIDE.to_string());
    out.push(MORE_BESIDE.to_string());
    if !places.is_empty() {
        out.push("a crack starts at just such places as those named: nothing is said of how long they last".to_string());
    }
    out.extend(thumb(m));
    out
}

/// A finished check: each body's factors on the coarser mesh.
pub(super) fn checked(s: &mut Solved, coarse: &[[Option<f64>; 2]]) {
    s.swing.iter_mut().zip(coarse).for_each(|(w, c)| w.checked(*c));
}

/// Left / Right on a load or a moved support (SR1799): it stands while the others swing, or swings with them.
pub(super) fn stand<X: Face>(view: &mut View<X>, kind: RowKind) -> bool {
    fn turned(s: Stmt) -> Stmt {
        match s {
            Stmt::Driven { stmt, exprs } => Stmt::Driven { stmt: alloc::boxed::Box::new(turned(*stmt)), exprs },
            Stmt::Bodies { stmt, more } => Stmt::Bodies { stmt: alloc::boxed::Box::new(turned(*stmt)), more },
            Stmt::Load { id, study, kind, face, stands, step } => Stmt::Load { id, study, kind, face, stands: !stands, step },
            Stmt::Support { id, study, kind, face, stands, step } => Stmt::Support { id, study, kind, face, stands: !stands, step },
            s => s,
        }
    }
    let (RowKind::Load(i) | RowKind::Support(i)) = kind else { return false };
    let mut stmts = view.design.journal.doc.stmts.clone();
    match stmts[i].plain() {
        Stmt::Heat { .. } => {
            view.study.status = Some(("heat always stands: it is steady".into(), false));
            return true;
        }
        Stmt::Load { .. } => {}
        Stmt::Support { kind, .. } if kind.moves() => {}
        _ => return false,
    }
    let swings = current(view).and_then(|(k, ..)| stmts.get(k)).is_some_and(|s| matches!(s.plain(), Stmt::Study { cycle: Some(_), .. }));
    if !swings {
        view.study.status = Some(("no load of this study swings (c says how they do): all of them stand".into(), false));
        return true;
    }
    stmts[i] = turned(stmts[i].clone());
    let r = commit(view, stmts);
    after_commit(view, r)
}
