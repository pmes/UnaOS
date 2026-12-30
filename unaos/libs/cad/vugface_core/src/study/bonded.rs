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
    match (m.is_empty(), contact_of(doc, id).next().is_some()) {
        (true, _) => of.to_string(),
        (_, false) => format!("{of}, {} glued together", m.join(", ")),
        (_, true) => format!("{of}, {}", m.join(", ")),
    }
}

/// The contact statements of study `id` (FEA-CONTACT, SR1637): each's id, its bodies and its words.
fn contact_of<'d>(doc: &'d Doc, id: &'d str) -> impl Iterator<Item = (&'d str, String)> + 'd {
    doc.stmts.iter().filter_map(move |s| match s.plain() {
        Stmt::Contact { id: c, study, of: [a, b], slides, mu, interference, clearance, conductance, at } if study == id => {
            let fit = match (interference, clearance) {
                (Some(x), _) => format!(", {} mm of interference on the diameter", plain(*x)),
                (_, Some(x)) => format!(", {} mm of clearance on the diameter", plain(*x)),
                _ => String::new(),
            };
            let how = match mu {
                _ if *slides => "slide on each other".to_string(),
                Some(mu) => format!("hold each other by friction, coefficient {}", plain(*mu)),
                None => "grip each other".to_string(),
            };
            // HEAT-JOINT (SR1798)
            let hot = doc.stmts.iter().any(|s| matches!(s.plain(), Stmt::Heat { study, .. } if study == id));
            let across = conductance.map(|h| format!(", lets {} W/(m² K) of heat across{}{}", plain(h), at.map(|p| format!(" where {} MPa presses, more where more does", plain(p))).unwrap_or_default(), if hot { "" } else { " (not read: the study has no heat)" })).unwrap_or_default();
            Some((c.as_str(), format!("contact {c}: {a} and {b} {how}{fit}{across}")))
        }
        _ => None,
    })
}

/// The study row's tail: every contact, with why one did not read.
pub(super) fn contacts(doc: &Doc, id: &str, failed: &dyn Fn(&str) -> Option<String>) -> String {
    contact_of(doc, id).map(|(c, w)| format!("; {w}{}", failed(c).map(|w| format!(" ! {w}")).unwrap_or_default())).collect()
}

/// THE LINES of a contact: what presses it, where it is open, how it holds, how far the figures can be trusted, and for a
/// plain sleeve on a plain shaft Lame's figure beside them.
fn contact_lines(c: &doc_core::SolvedContact, in_steps: bool) -> Vec<String> {
    let (r, [a, b], id) = (&c.answer, &c.of, &c.id);
    let share = r.pressed / r.area.max(f64::MIN_POSITIVE);
    let mut out = Vec::new();
    let (Some((lo, _)), Some((hi, at))) = (r.lowest(), r.highest()) else {
        return vec![format!("contact {id}: {a} and {b} do not press each other anywhere")];
    };
    let whole = share > 1.0 - 1e-9;
    let open = r.corners.iter().map(|k| k.gap).fold(0.0, f64::max);
    let part = if let Some(w) = lifting(r) { format!("the whole face is pressed, but {w}") } else if whole { "the whole face is pressed".to_string() } else { format!("{} of the face is pressed and the rest has opened, by {} mm at most", fea_core::peak::percent(share, false), num(open)) };
    out.push(format!(
        "contact {id} between {a} and {b}: {part}; pressure {} MPa on average, {} to {} MPa along the pressed part, highest at ({}, {}, {}) mm; {} N in all",
        num(r.mean()), num(lo), num(hi), num(at.x), num(at.y), num(at.z), num(r.force)
    ));
    out.extend(places(r, id));
    // FEA-RIM-AREA (SR1852)
    if r.thin > 0 {
        out.push(format!("{} of the face at {id} {} too thin to show a pressure; refine the face (a smaller element size, or more segments per quarter turn)", if r.thin == 1 { "1 corner".to_string() } else { format!("{} corners", r.thin) }, if r.thin == 1 { "is" } else { "are" }));
    }
    match r.slides {
        _ if r.rub.is_some() => out.extend(r.rub.iter().flat_map(|x| friction_lines(c, x, in_steps))), // FEA-COULOMB (SR1795)
        true => out.push(format!("contact {id} slides without friction, and only by a little: its nodes stay with the ones they are drawn on")),
        false => out.extend(grip_lines(c)), // FEA-GRIP (SR1735)
    }
    if let Some(l) = &c.lame {
        let (shaft, sleeve) = (&c.of[l.shaft], &c.of[1 - l.shaft]);
        out.push(format!(
            "to compare, Lame's figure for the interference of {id} alone, ends free and no friction: {} MPa everywhere, hoop stress {} MPa in {shaft} and {} MPa at the inside of {sleeve}",
            num(l.pressure), num(l.shaft_hoop), num(l.sleeve_hoop)
        ));
    }
    let by = |old: f64, new: f64| fea_core::peak::percent(((old - new) / new).abs(), true);
    out.push(match c.coarse {
        Some([mean, high]) => format!("on the coarser mesh the average pressure of {id} was {} MPa ({} away) and its highest {} MPa ({} away)", num(mean), by(mean, r.mean()), num(high), by(high, hi)),
        None => format!("no coarser mesh was checked for the pressure of {id}"),
    });
    out
}

/// FEA-PRESSURE-THERE (SR1908): a face pressed at every place the mesh has, whose rim has begun to lift between them.
pub(super) fn lifting(r: &fea_core::contact::ContactResult) -> Option<String> {
    r.lifting.map(|(at, _)| format!("at its rim, at ({}, {}, {}) mm, it has just begun to lift", num(at.x), num(at.y), num(at.z)))
}

/// How far a contact's highest and lowest pressures can be trusted.
pub(super) fn places(r: &fea_core::contact::ContactResult, id: &str) -> Option<String> {
    let steep = r.steep().unwrap_or(0.0);
    match r.there {
        false => Some(format!("each pressure given at {id} is the mean of what presses round its place: at a rim or an edge the highest is higher than said, and a rim that begins to lift still reads as pressed")),
        true if steep > 0.05 => Some(format!("where it presses hardest, the pressure at {id} changes by {} within one element: that figure still moves with the mesh; make the elements there smaller", fea_core::peak::percent(steep, true))),
        true => None,
    }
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

// ---- FACE-CONTACT-KEY (SR1658): `j`, how two touching bodies hold each other. The document's `contact` is the only store. ----

/// What the figure is.
pub(super) const FIT: &str = "interference on the diameter";
pub(super) const MU: &str = "friction coefficient";

/// `j`: the pair under the pointer (of several it touches, the one whose shared face is nearest; the study's only pair wherever
/// the pointer is) taken into the number entry: a contact at its own figure, a glued pair as a press fit.
pub(super) fn join<X: Face>(view: &mut View<X>) -> bool {
    let no = |view: &mut View<X>, w: String| {
        view.study.status = Some((w, true));
        true
    };
    let doc = view.design.journal.doc.clone();
    let Some((_, id, ..)) = current(view) else { return no(view, "no study yet: Enter makes one, g glues a body to it, then j".into()) };
    if more(&doc, &id).is_empty() {
        return no(view, "the study holds one body: g glues the next one in, then j says how the two hold each other".into());
    }
    let Some(c) = cache(view) else { return false };
    let Some(s) = c.studies.iter().find(|s| s.id == id).cloned() else {
        // A statement of the study that does not read: said as it is.
        let mine = |f: &str| f == id || doc.stmts.iter().any(|s| s.id() == Some(f) && matches!(s.plain(), Stmt::Contact { study, .. } | Stmt::Support { study, .. } | Stmt::Load { study, .. } | Stmt::Heat { study, .. } if *study == id));
        let why = c.failures.iter().find(|(f, _)| mine(f)).map_or_else(|| format!("study {id} did not replay"), |(_, w)| w.clone());
        return no(view, format!("not changed: {why}"));
    };
    let mut touch = match doc_core::touching(&s, doc.tol) {
        Ok(t) => t,
        Err(e) => return no(view, format!("not changed: {}", refusal_words(&e).trim_start_matches("cannot run: "))),
    };
    let names = s.bodies();
    let (x, y) = view.cursor;
    let under = view.design.body.as_ref().and_then(|b| view.hit(&b.model, x, y).and_then(|(p, t)| Some((p, b.face_of.get(t as usize)?.0))));
    let on = under.and_then(|(p, k)| Some((p, k, names.iter().position(|n| Some(n) == c.bodies.get(k as usize))?)));
    let at = match on {
        Some((p, k, me)) => {
            touch.retain(|t| t.bodies.contains(&me));
            let side = |t: &doc_core::Touch| usize::from(t.bodies[1] == me);
            let far = |t: &doc_core::Touch| t.faces.iter().map(|f| from_face(view, k, f[side(t)], p)).fold(f64::INFINITY, f64::min);
            (0..touch.len()).min_by(|&a, &b| far(&touch[a]).total_cmp(&far(&touch[b])))
        }
        None => (touch.len() == 1).then_some(0),
    };
    let Some(t) = at.map(|i| touch.swap_remove(i)) else {
        return no(view, "point at one of two bodies that touch, then j says how they hold each other".into());
    };
    let pair = t.bodies.map(|b| names[b].clone());
    let held = doc.stmts.iter().enumerate().find_map(|(i, s)| match s.plain() {
        Stmt::Contact { study, of, slides, mu, interference, clearance, .. } if *study == id && of.iter().all(|b| pair.contains(b)) => {
            Some((i, of.clone(), *slides, *mu, interference.unwrap_or(0.0) - clearance.unwrap_or(0.0)))
        }
        _ => None,
    });
    let (of, slides, mu, fit, replaces) = match held {
        Some((i, of, slides, mu, fit)) => (of, slides, mu, fit, Some(i)),
        None => (pair, false, None, 0.0, None),
    };
    view.study.status = None;
    view.study.mode = Mode::Draft(Draft { what: What::Contact { of, slides: Some(slides), mu, fit, round: t.round }, face: None, on: None, step: 0, text: String::new(), flag: 0, replaces, order: None, ordered: false, until: None, timed: false });
    enter_step(view);
    true
}

/// How far `p` is from the drawn face `id` of body `k`, by its triangles' corners and middles (mm).
fn from_face<X: Face>(view: &View<X>, k: u32, id: Id, p: Vec3) -> f64 {
    let Some(b) = view.design.body.as_ref() else { return f64::INFINITY };
    let (pos, idx) = (b.model.positions(), b.model.indices());
    let v = |i: u32| Vec3::new(pos[3 * i as usize], pos[3 * i as usize + 1], pos[3 * i as usize + 2]);
    let mut out = f64::INFINITY;
    for t in (0..b.face_of.len()).filter(|&t| b.face_of[t] == (k, id)) {
        let c = [v(idx[3 * t]), v(idx[3 * t + 1]), v(idx[3 * t + 2])];
        for q in [c[0], c[1], c[2], (c[0] + c[1] + c[2]) * (1.0 / 3.0)] {
            out = out.min((q - p).magnitude() as f64);
        }
    }
    out
}

/// `j` in the entry: grip, slide, glued, grip again; what is typed goes along. Nothing is written before Enter.
pub(super) fn next_joint<X: Face>(view: &mut View<X>, mut d: Draft, step: Step) -> bool {
    if let Step::Number(..) = step {
        // What is typed of a friction goes with it.
        if let (true, Err(e)) = (step != Step::Number(MU, ""), apply_value(&mut d.what, step, &d.text.clone())) {
            view.study.status = Some((e, true));
            return true;
        }
    }
    d.step = 0;
    if let What::Contact { slides, mu, .. } = &mut d.what {
        *mu = None;
        *slides = match *slides {
            Some(false) => Some(true),
            Some(true) => None,
            None => Some(false),
        };
    }
    view.study.status = None;
    view.study.mode = Mode::Draft(d);
    enter_step(view);
    true
}

/// FEA-COULOMB (SR1795): `m` in the entry: the two hold each other by friction, its coefficient typed; `m` again: they grip whatever it takes.
/// The fit typed goes along.
pub(super) fn friction<X: Face>(view: &mut View<X>, mut d: Draft, step: Step) -> bool {
    if step == Step::Number(FIT, "mm") {
        if let Err(e) = apply_value(&mut d.what, step, &d.text.clone()) {
            view.study.status = Some((e, true));
            return true;
        }
    }
    d.step = 0;
    if let What::Contact { slides, mu, .. } = &mut d.what {
        (*slides, *mu) = (Some(false), if mu.is_some() { None } else { Some(0.0) });
    }
    view.study.status = None;
    view.study.mode = Mode::Draft(d);
    enter_step(view);
    true
}

/// The entry's line.
pub(super) fn joint_prompt(d: &Draft, step: Step) -> String {
    let What::Contact { of: [a, b], slides, mu, round, .. } = &d.what else { return String::new() };
    let (how, next) = match slides {
        Some(false) if mu.is_some() => ("hold each other by friction", "slide"),
        Some(false) => ("grip each other (a press fit)", "slide"),
        Some(true) => ("slide on each other and may part", "glued"),
        None => ("are glued", "a press fit"),
    };
    let figure = match step {
        Step::Number(MU, _) => format!("; {MU} (over 0, of your own two surfaces: none is held here): {}_", d.text),
        Step::Number(name, unit) => format!("; {name} ({unit}; a minus is a clearance, nothing typed is neither): {}_", d.text),
        _ if slides.is_some() && !round => "; the face they share is flat, so it has no diameter for an interference".to_string(),
        _ => String::new(),
    };
    let friction = match (slides, mu) {
        (Some(false), None) => ", m: friction",
        (Some(false), Some(_)) => ", m: a press fit",
        _ => "",
    };
    format!("{a} and {b} {how} where they touch{figure} ; Enter {}, j: {next}{friction}, Esc cancels", if steps(&d.what).len() > d.step + 1 { "next" } else { "sets it" })
}

/// Enter: the `contact` statement made, changed or (glued) taken out; ONE snapshot. A figure left as it was keeps the
/// expression it is written with.
pub(super) fn finish_joint<X: Face>(view: &mut View<X>, d: Draft) -> bool {
    let What::Contact { of, slides, mu, fit, .. } = d.what else { return false };
    let Some((_, study, ..)) = current(view) else { return false };
    let doc = view.design.journal.doc.clone();
    let mut stmts = doc.stmts.clone();
    let was = d.replaces.and_then(|i| doc.stmts.get(i).map(|s| (i, s.clone())));
    let Some(slides) = slides else {
        if let Some((i, _)) = was {
            stmts.remove(i);
            let r = commit(view, stmts);
            return after_commit(view, r);
        }
        return after_commit(view, Ok(()));
    };
    let id = was.as_ref().and_then(|(_, s)| s.id().map(String::from)).unwrap_or_else(|| fresh_id(&doc, "c"));
    let (conductance, at) = was.as_ref().map_or((None, None), |(_, s)| if let Stmt::Contact { conductance, at, .. } = s.plain() { (*conductance, *at) } else { (None, None) });
    let new = Stmt::Contact { id, study, of, slides, mu, interference: (fit > 0.0).then_some(fit), clearance: (fit < 0.0).then_some(-fit), conductance, at };
    match was {
        Some((i, Stmt::Driven { stmt, exprs })) if matches!((&*stmt, &new), (Stmt::Contact { mu: m, interference: a, clearance: b, .. }, Stmt::Contact { mu: n, interference: c, clearance: e, .. }) if m == n && a == c && b == e) => {
            stmts[i] = Stmt::Driven { stmt: alloc::boxed::Box::new(new), exprs };
        }
        Some((i, _)) => stmts[i] = new,
        None => stmts.push(new),
    }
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
pub(super) fn checked(s: &mut Solved, ts: doc_core::CheckedBodies) {
    if let Some(h) = &mut s.heat {
        h.coarse = ts.heat.or(h.coarse);
    }
    fatigue::checked(s, &ts.swing);
    for (c, x) in s.contacts.iter_mut().zip(ts.contacts) {
        c.coarse = x;
    }
    for (b, t) in s.bodies.iter_mut().zip(ts.peaks) {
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
    let study = cache(view).and_then(|c| c.studies.iter().find(|x| x.id == s.id));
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
    // FEA-THREAD (SR1902): no drawing has a thread, so no body's own figure knows of it.
    let threads = s.solved.joint.iter().flat_map(|j| &j.bolts).filter_map(|b| joint::notch_yield(b).map(|y| (b, y)));
    if let Some((b, y)) = threads.min_by(|a, b| a.1.total_cmp(&b.1)).filter(|x| low.is_none_or(|l| x.1 < l.1)) {
        out.push(format!("lower still in the thread of bolt {}, which is not drawn: {} against yield (below)", b.of, num(y)));
    }
    if s.solved.contacts.is_empty() {
        out.push(fea_core::bonded::GLUED.to_string());
    } else if s.solved.glued {
        out.push(format!("where no contact is named, {}", fea_core::bonded::GLUED));
    }
    out.extend(s.solved.joint.iter().flat_map(|j| joint::lines(&s.solved, j))); // FEA-BOLT (SR1843)
    let shut = |i: usize| s.solved.joint.as_ref().is_none_or(|j| !joint::opened(j, i));
    out.extend(s.solved.contacts.iter().enumerate().filter(|x| shut(x.0)).flat_map(|(_, c)| contact_lines(c, s.solved.joint.is_some())));
    out.extend(r.cost.floor_sentence());
    let swing = &s.solved.swing;
    for (i, b) in s.solved.bodies.iter().enumerate() {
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
        // FEA-FATIGUE (SR1733)
        if let Some((st, c)) = study.and_then(|x| Some((x, x.cycle?))) {
            let m = s.solved.judged_as(i, &st.material); // MATERIAL-HOT (SR1913)
            out.extend(fatigue::lines(&said, m, c, st, swing.get(i), s.solved.joint.as_ref()).into_iter().map(own));
        }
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
    if s.solved.heat.is_none() {
        out.extend(doc_core::strength_lines(&s.solved.judged)); // MATERIAL-HOT (SR1913)
    }
    out.extend(s.solved.heat.iter().flat_map(|h| h.stress_lines())); // FEA-CONDUCTION (SR1736)
    out.extend(s.solved.heat_over_gaps()); // HEAT-JOINT (SR1798)
    // THREAD-CALLOUT (SR1671): said here as it is of one body.
    out.extend(cache(view).and_then(|c| c.studies.iter().find(|x| x.id == s.id)).and_then(|x| doc_core::thread::study_words(&x.threads)));
    let moves = |b: &SolvedBody| b.answer.result.outside_linear.as_ref().filter(|o| matches!(o.tripped, fea_core::Tripped::Displacement | fea_core::Tripped::Both)).map(|o| o.displacement);
    if let Some(d) = s.solved.bodies.iter().filter_map(moves).max_by(|a, b| a.value.total_cmp(&b.value)) {
        out.push(format!("beyond linear: the largest displacement {} mm passes {} mm (a share of the bodies' size); a linear study assumes small ones", num(d.value), num(d.limit)));
    }
    out.push(match s.solved.contacts.first() {
        // FEA-BOLT (SR1843)
        Some(_) if s.solved.joint.is_some() => s.solved.joint.as_ref().map(|j| joint::cost(j, r.cost.dofs, s.secs)).unwrap_or_default(),
        // Which road ran, and how many solves it took (SR1637).
        Some(c) => format!("{} degrees of freedom, {}; the contact settled in {} pass{}; {} s in all", r.cost.dofs, r.cost.road_words(), c.answer.passes, if c.answer.passes == 1 { "" } else { "es" }, num(s.secs)),
        None => format!("{} degrees of freedom, solved in {} s", r.cost.dofs, num(s.secs)),
    });
    out
}

/// The line a temperature adds: each body's own expansion, and that strengths are at room temperature.
fn temperature<X: Face>(view: &View<X>, s: &Shown) -> Option<String> {
    let st = cache(view)?.studies.iter().find(|x| x.id == s.id)?;
    let changes: Vec<(f64, usize)> = st.loads.iter().zip(&st.load_steps).filter_map(|((_, l), k)| if let fea_core::Load::Temperature { delta } = l { Some((*delta, *k)) } else { None }).collect();
    let dt = changes.iter().map(|x| x.0).sum::<f64>();
    // FEA-BOLT-HEAT (SR1905): in steps, each with its own; and beside a bolt the heat's own warmth makes them grow too.
    let what = match (changes.is_empty(), st.stepped()) {
        (true, true) if !st.heats.is_empty() => String::from("each part grows as warm as it is"),
        (true, _) => return None,
        (false, false) => format!("a uniform temperature change of {} K", plain(dt)),
        (false, true) => format!("a uniform temperature change of {}, {} K in all", changes.iter().map(|(d, k)| format!("{} K in step {k}", plain(*d))).collect::<Vec<_>>().join(" and "), plain(dt)),
    };
    let from = |a: &material_core::Sourced| if st.stepped() { format!(", {}", a.source()) } else { String::new() };
    let each: Vec<String> = core::iter::once((&st.of, &st.material, &st.lib))
        .chain(st.others.iter().map(|p| (&p.of, &p.material, &p.lib)))
        .map(|(of, m, lib)| match m.field(material_core::Field::Expansion) {
            Ok(a) => format!("{of} expanding {} per K ({lib}{}{})", a.value(), from(a), if a.is_recalled() { ", recalled" } else { "" }),
            Err(_) => format!("{of} by its expansions across and along its build axis ({lib})"),
        })
        .collect();
    Some(match doc_core::any_hot(&s.solved.judged) {
        true => format!("{what}, {}", each.join(", ")), // MATERIAL-HOT (SR1913)
        false => format!("{what}, {}: each factor of safety {}", each.join(", "), doc_core::COLD_STRENGTH),
    })
}

/// FEA-GRIP (SR1735): THE LINES of a face that grips: the friction it needs, as a whole and at its worst place, and what that does
/// not say. No coefficient is held here: the person compares their own.
fn grip_lines(c: &doc_core::SolvedContact) -> Vec<String> {
    let id = &c.id;
    let whole = match c.answer.need {
        Some(m) if m < 5e-5 => format!("contact {id} grips: nothing pushes or twists it along its face"),
        Some(m) => format!("contact {id} grips: under a friction coefficient of {} the whole face slides", num(m)),
        None => format!("contact {id} grips: its face cannot slide as one, for the supports or its own shape stop it"),
    };
    let place = match c.worst {
        Some((m, _)) if m < 5e-5 => "no place needs any friction".to_string(),
        Some((m, at)) if m.is_finite() => format!("no place slips over {}, which the one at ({}, {}, {}) mm needs", num(m), num(at.x), num(at.y), num(at.z)),
        Some((_, at)) => format!("the place at ({}, {}, {}) mm slips whatever the friction: nothing presses it", num(at.x), num(at.y), num(at.z)),
        None => "no place far enough from its rim is left to read".to_string(),
    };
    vec![
        format!("{whole}; {place} (its rim left out: the stress there does not settle)"),
        format!("between the two, places slip and pass their load on; the study holds {id} fast and says nothing of what happens once it slips. Compare with the coefficient of your two surfaces: none is held here"),
    ]
}

/// FEA-COULOMB (SR1795): THE LINES of a face held by friction: how much of what would make it slide is used, where it slides already, what
/// friction carries, and what one loading does not say.
fn friction_lines(c: &doc_core::SolvedContact, x: &fea_core::contact::Rub, in_steps: bool) -> Vec<String> {
    let (id, share) = (&c.id, |v: f64| fea_core::peak::percent(v, false));
    let whole = match c.answer.need {
        Some(m) if m < 5e-5 => "nothing pushes or twists it along its face".to_string(),
        Some(m) => format!("it holds, with {} in hand: the whole face would slide under a coefficient of {}", share((1.0 - m / x.mu).max(0.0)), num(m)),
        None => "its face cannot slide as one, for the supports or its own shape stop it".to_string(),
    };
    let place = match x.worst {
        Some((at, _)) if x.sliding > 0.0 => {
            let part = if x.sliding > c.answer.pressed * (1.0 - 1e-9) { "all of what is pressed slides a little".to_string() } else { format!("{} of what is pressed slides a little and the rest sticks", share(x.sliding / c.answer.pressed)) };
            format!("{part}, the furthest {} mm at ({}, {}, {}) mm", num(x.far), num(at.x), num(at.y), num(at.z))
        }
        Some((at, most)) => format!("no place slides, the nearest to it at ({}, {}, {}) mm with {} of its friction used", num(at.x), num(at.y), num(at.z), share(most)),
        None => "nothing presses it".to_string(),
    };
    let mut out = vec![
        format!("contact {id} by friction, coefficient {}: {whole}; {place}", num(x.mu)),
        format!("friction carries {} N of the {} N it could at {id}, each place's own added up", num(x.used), num(x.most)),
    ];
    // FEA-COULOMB-EDGE (SR1796)
    if let Some(edge) = x.edge {
        out.push(format!("{} of what friction carries at {id} is held on the edge where two of its faces meet: pressed on both it can go along the edge only, and what one face holds across the other is counted as the other's pressure", share(if x.used > 0.0 { edge / x.used } else { 0.0 })));
    }
    if !in_steps {
        out.push(format!("the loads are put on once and all together: put on in another order, or taken off and on again, {id} may hold differently"));
    }
    out
}
