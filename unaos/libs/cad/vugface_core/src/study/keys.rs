// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The study screen: the keys (VUGFACE-STUDY-SPLIT SR1507: moved whole from study.rs).

use super::*;

// ---- keys ----

/// The screen yields to a sketch, a pull, an open field edit, the edge tool and Save As (MEASURE C4).
pub(super) fn yields<X: Face>(view: &View<X>) -> bool {
    let d = &view.design;
    d.face.is_some() || d.pull.is_some() || d.journal.edit.is_some() || d.journal.save_as.is_some() || view.fillet.is_some()
}

/// THE STUDY'S KEYS (view.rs `View::key` asks first, after an open edit and the edge tool): None when the key is not
/// the screen's (it passes to the base keys).
pub fn key<X: Face>(view: &mut View<X>, k: &str) -> Option<bool> {
    if yields(view) {
        return None;
    }
    if !view.study.open {
        if k == "x" {
            view.study.open = true;
            view.study.mode = Mode::Rows;
            refresh(view);
            frame_now(view);
            return Some(true);
        }
        return None;
    }
    refresh(view);
    let fk = FieldKey::of(k);
    match view.study.mode.clone() {
        Mode::Choose { what, at } => Some(choose_key(view, what, at, k, fk)),
        Mode::Draft(d) => Some(draft_key(view, d, k, fk)),
        Mode::Rows => rows_key(view, k, fk),
    }
}

pub(super) fn choose_key<X: Face>(view: &mut View<X>, what: Choice, at: usize, k: &str, fk: Option<FieldKey>) -> bool {
    let n = match what {
        Choice::Material => material_core::Library::builtin().len(),
        Choice::Support => SUPPORT_KINDS.len(),
        Choice::Load => BOLT_KIND + 1 + HEAT_KINDS.len(),
    };
    match fk {
        Some(FieldKey::Up) => view.study.mode = Mode::Choose { what, at: (at + n - 1) % n },
        Some(FieldKey::Down) => view.study.mode = Mode::Choose { what, at: (at + 1) % n },
        Some(FieldKey::Escape) => view.study.mode = Mode::Rows,
        Some(FieldKey::Enter) => match what {
            Choice::Material => {
                let lib = material_core::Library::builtin().iter().nth(at).map(|m| m.id.to_string()).unwrap_or_default();
                view.study.mode = Mode::Rows;
                if current(view).is_none() {
                    return make_study(view, Some(&lib));
                }
                let doc = view.design.journal.doc.clone();
                let Some((_, _, of, _, _)) = current(view) else { return true };
                let mut stmts = doc.stmts.clone();
                match material_of(&doc, &of) {
                    Some((i, id, _)) => stmts[i] = Stmt::Material { id, of, lib },
                    None => stmts.push(Stmt::Material { id: fresh_id(&doc, "m"), of, lib }),
                }
                let r = commit(view, stmts);
                return after_commit(view, r);
            }
            c => {
                let what = kind_default(c, at);
                view.study.mode = Mode::Draft(Draft { what, face: None, on: None, step: 0, text: String::new(), flag: 0, replaces: None, order: None, ordered: false, until: None, timed: false });
                ask_order(view);
                enter_step(view);
            }
        },
        _ if k == "Tab" => view.study.mode = Mode::Choose { what, at: (at + 1) % n },
        _ => return false,
    }
    true
}

/// Prepare the step the draft is on (a typed step starts from its value).
pub(super) fn enter_step<X: Face>(view: &mut View<X>) {
    if let Mode::Draft(d) = &mut view.study.mode {
        let st = d.steps();
        if let Some(s) = st.get(d.step) {
            d.text = match s {
                Step::Number(joint::ORDER, _) => d.order.map(|n| n.to_string()).unwrap_or_default(),
                Step::Number(n @ (heat::TIME | heat::REACH), _) => d.time_text(n),
                s => value_text(&d.what, *s),
            };
            d.flag = 0;
        }
    }
}

/// FEA-BOLT (SR1843): whether the draft is asked for the step it goes on in.
fn ask_order<X: Face>(view: &mut View<X>) {
    let Some((_, study, ..)) = current(view) else { return };
    if let Mode::Draft(d) = &view.study.mode {
        view.study.mode = Mode::Draft(d.clone().in_order(&view.design.journal.doc, &study));
    }
}

/// Move the draft to its next step, or finish it.
pub(super) fn next_step<X: Face>(view: &mut View<X>) -> bool {
    let Mode::Draft(mut d) = view.study.mode.clone() else { return false };
    d.step += 1;
    if d.step >= d.steps().len() {
        return finish_draft(view, d);
    }
    view.study.mode = Mode::Draft(d);
    enter_step(view);
    true
}

pub(super) fn draft_key<X: Face>(view: &mut View<X>, mut d: Draft, k: &str, fk: Option<FieldKey>) -> bool {
    if fk == Some(FieldKey::Escape) {
        view.study.mode = Mode::Rows;
        view.study.hover_face = None;
        return true;
    }
    let st = d.steps();
    let Some(step) = st.get(d.step).copied() else { return false };
    if k == "j" && matches!(d.what, What::Contact { .. }) {
        return bonded::next_joint(view, d, step);
    }
    if k == "m" && matches!(d.what, What::Contact { .. }) {
        return bonded::friction(view, d, step); // FEA-COULOMB (SR1795)
    }
    match step {
        Step::Said => fk == Some(FieldKey::Enter) && next_step(view),
        Step::Face | Step::Point => {
            if fk == Some(FieldKey::Enter) && d.replaces.is_some() {
                return next_step(view);
            }
            // HEAT-REST (SR1797)
            if k == "r" && step == Step::Face && matches!(d.what, What::Heat(HeatKind::Film { .. })) {
                (d.face, d.on) = (Some(doc_core::REST.into()), None);
                view.study.mode = Mode::Draft(d);
                return next_step(view);
            }
            false
        }
        Step::Flags(names) => {
            match fk {
                Some(FieldKey::Up) => d.flag = (d.flag + names.len() - 1) % names.len(),
                Some(FieldKey::Down) => d.flag = (d.flag + 1) % names.len(),
                Some(FieldKey::Left) | Some(FieldKey::Right) => set_flag(&mut d.what, d.flag),
                Some(FieldKey::Enter) => {
                    view.study.mode = Mode::Draft(d);
                    return next_step(view);
                }
                _ => return false,
            }
            view.study.mode = Mode::Draft(d);
            true
        }
        Step::Vector(..) | Step::Number(..) => {
            match (fk, field_char(k)) {
                (Some(FieldKey::Enter), _) => match match step {
                    Step::Number(joint::ORDER, _) => d.take_order(),
                    Step::Number(n @ (heat::TIME | heat::REACH), _) => d.take_time(n),
                    _ => apply_value(&mut d.what, step, &d.text.clone()),
                } {
                    Ok(()) => {
                        view.study.status = None;
                        view.study.mode = Mode::Draft(d);
                        return next_step(view);
                    }
                    Err(e) => view.study.status = Some((e, true)),
                },
                (Some(FieldKey::Backspace), _) => {
                    d.text.pop();
                }
                (None, Some(c)) if c.is_ascii_digit() || matches!(c, '.' | '-' | ' ' | 'e' | 'E' | '+') => d.text.push(c),
                _ => return false,
            }
            view.study.mode = Mode::Draft(d);
            true
        }
    }
}

pub(super) fn rows_key<X: Face>(view: &mut View<X>, k: &str, fk: Option<FieldKey>) -> Option<bool> {
    let rs = rows(view);
    let r = view.study.row.min(rs.len().saturating_sub(1));
    let kind = rs.get(r).map(|x| x.kind).unwrap_or(RowKind::Empty);
    match (k, fk) {
        ("x", _) => {
            close(view);
            Some(true)
        }
        (_, Some(FieldKey::Escape)) => {
            if view.study.running.is_some() {
                stop(view);
            } else if view.study.pinned.is_some() {
                view.study.pinned = None;
            } else {
                close(view);
            }
            Some(true)
        }
        (_, Some(FieldKey::Up)) => {
            view.study.row = r.saturating_sub(1);
            Some(true)
        }
        (_, Some(FieldKey::Down)) => {
            view.study.row = (r + 1).min(rs.len().saturating_sub(1));
            Some(true)
        }
        (_, Some(FieldKey::Left)) | (_, Some(FieldKey::Right)) if kind == RowKind::Study => {
            let n = studies(&view.design.journal.doc).len();
            if n > 1 {
                let right = fk == Some(FieldKey::Right);
                view.study.at = if right { (view.study.at + 1) % n } else { (view.study.at + n - 1) % n };
                view.study.pinned = None;
                view.study.hover = None;
            }
            Some(true)
        }
        // FEA-THREAD (SR1902): a bolt never swings, and its thread was made one way or another.
        (_, Some(way @ (FieldKey::Left | FieldKey::Right))) if joint::is_bolt(view, kind) => Some(joint::next_thread(view, kind, way == FieldKey::Right)),
        // SR1761: a load of a study that swings: it stands, or swings with the others.
        (_, Some(FieldKey::Left | FieldKey::Right)) if matches!(kind, RowKind::Load(_) | RowKind::Support(_)) => Some(fatigue::stand(view, kind)),
        (_, Some(FieldKey::Enter)) => Some(enter_row(view, kind)),
        (_, Some(FieldKey::Delete)) | (_, Some(FieldKey::Backspace)) => Some(remove_row(view, kind)),
        ("r", _) => Some(run(view, None)),
        ("k", _) => Some(run(view, Some(false))),
        ("K", _) => Some(run(view, Some(true))),
        ("v", _) => Some(toggle_deformed(view)),
        ("g", _) => Some(bonded::glue_next(view)), // FEA-MULTIMATERIAL (SR1588)
        ("j", _) => Some(bonded::join(view)), // FACE-CONTACT-KEY (SR1658)
        ("n", _) => Some(toggle_forces(view)),
        ("c", _) => Some(fatigue::next_swing(view)), // FEA-FATIGUE (SR1733)
        // FEA-KINDS (SR1495): the previous / next mode of a natural-frequency or buckling result.
        ("[", _) | ("]", _) if kind_current(view) => {
            let (at, n) = view.study.kind.as_ref().map_or((0, 0), |k| (k.at, k.solved.answer.count()));
            if n > 0 {
                let next = if k == "]" { (at + 1) % n } else { (at + n - 1) % n };
                set_mode(view, next);
                view.study.page = 0;
            }
            Some(true)
        }
        ("Page_Down", _) if is_current(view) || kind_current(view) => {
            view.study.page += 1;
            Some(true)
        }
        ("Page_Up", _) if is_current(view) || kind_current(view) => {
            view.study.page = view.study.page.saturating_sub(1);
            Some(true)
        }
        _ => None,
    }
}

pub(super) fn enter_row<X: Face>(view: &mut View<X>, kind: RowKind) -> bool {
    let doc = view.design.journal.doc.clone();
    match kind {
        RowKind::Empty => make_study(view, None),
        RowKind::Study => {
            let Some((i, study, _, h, quarter)) = current(view) else { return false };
            let (until, timed) = heat::asked(&doc, i, &study);
            let (kind, modes) = match doc.stmts.get(i).map(|s| s.plain()) {
                Some(Stmt::Study { kind, modes, .. }) => (*kind, *modes),
                _ => (None, None),
            };
            view.study.mode = Mode::Draft(Draft { what: What::Study { h, quarter, kind, modes }, face: None, on: None, step: 0, text: String::new(), flag: 0, replaces: Some(i), order: None, ordered: false, until, timed });
            enter_step(view);
            true
        }
        RowKind::Material => {
            let at = current(view).and_then(|(_, _, of, _, _)| material_of(&doc, &of)).and_then(|(_, _, lib)| material_core::Library::builtin().iter().position(|m| m.id == lib)).unwrap_or(0);
            view.study.mode = Mode::Choose { what: Choice::Material, at };
            true
        }
        RowKind::AddSupport => {
            view.study.mode = Mode::Choose { what: Choice::Support, at: 0 };
            true
        }
        RowKind::AddLoad => {
            view.study.mode = Mode::Choose { what: Choice::Load, at: 0 };
            true
        }
        RowKind::Support(i) | RowKind::Load(i) => {
            let (what, face) = match doc.stmts[i].plain() {
                Stmt::Support { kind, face, .. } => (What::Support(kind.clone()), face.clone()),
                Stmt::Load { kind, face, .. } => (What::Load(kind.clone()), face.clone()),
                Stmt::Heat { kind, face, .. } => (What::Heat(kind.clone()), Some(face.clone())),
                _ => return false,
            };
            let on = doc.stmts[i].more().first().cloned();
            view.study.mode = Mode::Draft(Draft { what, face, on, step: 0, text: String::new(), flag: 0, replaces: Some(i), order: None, ordered: false, until: None, timed: false });
            ask_order(view);
            enter_step(view);
            true
        }
    }
}

pub(super) fn remove_row<X: Face>(view: &mut View<X>, kind: RowKind) -> bool {
    let i = match kind {
        RowKind::Support(i) | RowKind::Load(i) => i,
        RowKind::Study => match current(view) {
            Some((i, ..)) => i,
            None => return false,
        },
        _ => return false,
    };
    match view.design.journal.delete(i) {
        Ok(r) => {
            view.design.face = r.face;
            view.design.body = r.body;
            view.study.status = None;
            refresh(view);
            let n = rows(view).len();
            view.study.row = view.study.row.min(n.saturating_sub(1));
        }
        Err(e) => view.study.status = Some((format!("not removed: {e}"), true)),
    }
    true
}

pub(super) fn close<X: Face>(view: &mut View<X>) {
    if view.study.running.is_some() {
        stop(view);
    }
    view.study.open = false;
    view.study.mode = Mode::Rows;
    view.study.hover = None;
    view.study.hover_face = None;
}

pub(super) fn stop<X: Face>(view: &mut View<X>) {
    if let Some(r) = &mut view.study.running {
        r.stopping = true;
        r.words = format!("stopping ({})", r.words);
    }
}

/// FEA-REACTIONS (SR1517): the reactions in place of the stress sentences, on a current stress result only; a frequency
/// or buckling result has no reactions and prints none.
pub(super) fn toggle_forces<X: Face>(view: &mut View<X>) -> bool {
    if heat::alone(view) {
        view.study.status = Some(("only temperatures were asked for: nothing holds the part, so nothing pushes on it".into(), false));
        return true;
    }
    if kind_current(view) {
        view.study.status = Some(("a frequency or buckling study carries no reactions: they belong to a stress study".into(), false));
        return true;
    }
    if !is_current(view) {
        view.study.status = Some(("no current result: r runs the study".into(), false));
        return true;
    }
    view.study.forces = !view.study.forces;
    view.study.page = 0;
    true
}

pub(super) fn toggle_deformed<X: Face>(view: &mut View<X>) -> bool {
    if heat::alone(view) {
        view.study.status = Some(("no shape to draw: only temperatures were asked for; a support that holds the part gives its shape and stress".into(), false));
        return true;
    }
    if kind_current(view) && !view.study.kind.as_ref().is_some_and(|k| k.solved.answer.draws()) {
        view.study.status = Some(("no shape to draw: this result is said in words only".into(), false));
        return true;
    }
    if kind_current(view) {
        view.study.deformed = !view.study.deformed;
        let at = view.study.kind.as_ref().map_or(0, |k| k.at);
        set_mode(view, at);
        return true;
    }
    if !is_current(view) {
        view.study.status = Some(("no current result to deform: r runs the study".into(), false));
        return true;
    }
    view.study.deformed = !view.study.deformed;
    if view.study.deformed {
        if let Some(s) = &mut view.study.shown {
            if s.deformed.is_none() {
                s.deformed = deformed_model(&s.solved, s.scale).ok().map(Arc::new);
            }
        }
    }
    true
}
