// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The study screen: the rows, the drafts and committing them (VUGFACE-STUDY-SPLIT SR1507: moved whole from study.rs).

use super::*;

// ---- the rows ----

/// What a row is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKind {
    Empty,
    Study,
    Material,
    Support(usize),
    Load(usize),
    AddSupport,
    AddLoad,
}

/// One row: what it is, its words, and whether it carries a refusal.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub kind: RowKind,
    pub words: String,
    pub critical: bool,
}

pub(super) fn face_note<X: Face>(view: &View<X>, id: &str) -> String {
    let Some(c) = cache(view) else { return String::new() };
    let Some(&(_, k, fid)) = c.faces.iter().find(|(s, _, _)| s == id) else { return String::new() };
    match face_info(view, k, fid) {
        Some((kind, area)) => format!(" ({kind}, {} mm²)", num(area)),
        None => String::new(),
    }
}

/// A body face's kind (`plane`, `cylinder`, ...) and its area (mm², the drawn tessellation's).
pub fn face_info<X: Face>(view: &View<X>, k: u32, fid: Id) -> Option<(String, f64)> {
    let body = view.design.body.as_ref()?;
    let b = body.breps.get(k as usize)?;
    let f = b.faces.iter().find(|f| f.id == fid)?;
    let kind = format!("{:?}", f.surface.kind()).to_lowercase();
    let (pos, idx) = (body.model.positions(), body.model.indices());
    let p = |i: u32| {
        let q = i as usize * 3;
        Vec3::new(pos[q], pos[q + 1], pos[q + 2])
    };
    let mut area = 0.0f64;
    for (t, &(kk, id)) in body.face_of.iter().enumerate() {
        if kk == k && id == fid {
            let (a, b2, c) = (p(idx[t * 3]), p(idx[t * 3 + 1]), p(idx[t * 3 + 2]));
            area += (b2 - a).cross(c - a).magnitude() as f64 * 0.5;
        }
    }
    Some((kind, area))
}

/// THE ROWS of the panel for the study shown (or the empty state).
pub fn rows<X: Face>(view: &View<X>) -> Vec<Row> {
    let doc = &view.design.journal.doc;
    let row = |kind, words: String, critical| Row { kind, words, critical };
    let Some((_, id, of, h, quarter)) = current(view) else {
        let words = match view.design.body.is_some() {
            true => "no study of the body yet: Enter makes one (it asks for the material first)".to_string(),
            false => "nothing to study: make a body first".to_string(),
        };
        return vec![row(RowKind::Empty, words, false)];
    };
    let n = studies(doc).len();
    let failed = |sid: &str| cache(view).and_then(|c| c.failures.iter().find(|(f, _)| f == sid).map(|(_, w)| w.clone()));
    let mut out = Vec::new();
    let curves = match quarter {
        Some(q) => format!("{q} segments per quarter turn of a curve"),
        None => "curves at the mesher's own count".to_string(),
    };
    let others = if n > 1 { format!(" ({} of {n}; Left / Right: the others)", view.study.at.min(n - 1) + 1) } else { String::new() };
    let study_fail = failed(&id);
    // FEA-KINDS (SR1495): the kind said after the body only when the study names one (a stress study's row as before).
    let kind = match studies(doc).get(view.study.at.min(n.saturating_sub(1))).map(|x| x.0).and_then(|i| doc.stmts.get(i)).map(|s| s.plain()) {
        Some(Stmt::Study { kind: Some(k), modes, .. }) => format!(" {};", doc_core::StudyKind::fea(Some(*k), *modes).words()),
        Some(Stmt::Study { cycle: Some(c), .. }) => format!(" {};", fatigue::row_words(doc, &id, *c)), // FEA-FATIGUE (SR1733)
        Some(Stmt::Study { until: Some(u), .. }) => format!(" {};", heat::until_words(*u)), // FEA-WARMING (SR1800)
        _ => String::new(),
    };
    out.push(row(RowKind::Study, format!("study {id} of {}:{kind} element size h {} mm, {curves}{others}{}{}", bonded::names(doc, &id, &of), plain(h), bonded::contacts(doc, &id, &failed), study_fail.as_ref().map(|w| format!(" ! {w}")).unwrap_or_default()), study_fail.is_some()));
    out.push(match material_of(doc, &of) {
        Some((_, mid, lib)) => row(RowKind::Material, format!("material {mid}: {}{}", material_line(&lib), bonded::materials(doc, &id)), false),
        None => row(RowKind::Material, "material: none (Enter to choose)".into(), false),
    });
    let (sup, load) = items_of(doc, &id);
    for i in sup {
        if let Stmt::Support { id: sid, kind, face, stands, step, .. } = doc.stmts[i].plain() {
            let on = face.as_ref().map(|f| format!(" on {f}{}{}", bonded::on_body(&doc.stmts[i]), face_note(view, sid))).unwrap_or_default();
            let fail = failed(sid);
            out.push(row(RowKind::Support(i), format!("support {sid}: {}{on}{}{}{}", support_words(kind), if *stands { fatigue::STANDS } else { "" }, joint::step_words(*step), fail.as_ref().map(|w| format!(" ! {w}")).unwrap_or_default()), fail.is_some()));
        }
    }
    for i in load {
        if let Stmt::Load { id: lid, kind, face, stands, step, .. } = doc.stmts[i].plain() {
            let on = face.as_ref().map(|f| format!(" on {f}{}{}", bonded::on_body(&doc.stmts[i]), face_note(view, lid))).unwrap_or_default();
            let fail = failed(lid);
            out.push(row(RowKind::Load(i), format!("load {lid}: {}{on}{}{}{}", load_words(kind), if *stands { fatigue::STANDS } else { "" }, joint::thread_words(kind) + &joint::step_words(*step), fail.as_ref().map(|w| format!(" ! {w}")).unwrap_or_default()), fail.is_some()));
        }
    }
    out.extend(heat::rows(view, doc, &id, &failed));
    out.push(row(RowKind::AddSupport, "+ support".into(), false));
    out.push(row(RowKind::AddLoad, "+ load".into(), false));
    out
}

/// A library material in one line: its id, E, Poisson's ratio, yield and ultimate, each MPa, `recalled` where a figure
/// is not yet checked against its document.
pub fn material_line(lib: &str) -> String {
    let l = material_core::Library::builtin();
    let Ok(m) = l.get(lib) else { return format!("{lib} (not in the library)") };
    match &m.model {
        material_core::Model::Isotropic(i) => {
            // Each figure as its source publishes it, with the source's own unit (E in GPa, strengths in MPa).
            let fig = |v: &material_core::Sourced| {
                let u = v.unit().symbol();
                if u.is_empty() || u == "1" { plain(v.published()) } else { format!("{} {u}", plain(v.published())) }
            };
            let f = |s: &Option<material_core::Sourced>, name: &str| s.as_ref().map(|v| format!(", {name} {}", fig(v))).unwrap_or_default();
            let recalled = [&i.young, &i.poisson, &i.yield_strength, &i.ultimate].iter().any(|s| s.as_ref().is_some_and(|v| v.is_recalled()));
            // MATERIAL-BOLTS (SR1912)
            let of = i.of.map(|x| format!(", of {x}")).unwrap_or_default();
            format!("{lib} (E {}{}{}{}{of}{})", i.young.as_ref().map(fig).unwrap_or("none".into()), f(&i.poisson, "Poisson"), f(&i.yield_strength, "yield"), f(&i.ultimate, "ultimate"), if recalled { ", recalled" } else { "" })
        }
        _ => format!("{lib}"),
    }
}

// ---- drafts: the steps of each kind ----

/// The steps a statement of this kind is made in.
pub fn steps(w: &What) -> Vec<Step> {
    match w {
        What::Study { .. } => vec![
            Step::Number("element size h", "mm"),
            Step::Number("segments per quarter turn (0: the mesher's own)", ""),
            Step::Flags(&["natural frequencies", "buckling"]),
            Step::Number("modes (0: the default, 6 or 1)", ""),
        ],
        What::Contact { slides, mu, round, .. } => {
            let rub = mu.map(|_| Step::Number(bonded::MU, ""));
            let fit = (slides.is_some() && *round).then_some(Step::Number(bonded::FIT, "mm"));
            if rub.is_none() && fit.is_none() { vec![Step::Said] } else { rub.into_iter().chain(fit).collect() }
        }
        What::Support(k) => match k {
            SupportKind::Fixed | SupportKind::Roller => vec![Step::Face],
            SupportKind::Cylinder { .. } => vec![Step::Face, Step::Flags(&["radial", "axial", "tangential"])],
            SupportKind::Moved { .. } => vec![Step::Face, Step::Vector("moved by", "mm")],
            SupportKind::CylinderMoved { .. } => vec![Step::Face, Step::Flags(&["radial", "tangential"]), Step::Vector("moved by", "mm")],
            SupportKind::Point { .. } => vec![Step::Point, Step::Flags(&["x", "y", "z"])],
            SupportKind::PointMoved { .. } => vec![Step::Point, Step::Flags(&["x", "y", "z"]), Step::Vector("moved by", "mm")],
        },
        What::Load(k) => match k {
            LoadKind::Force(_) => vec![Step::Face, Step::Vector("force", "N")],
            LoadKind::Pressure(_) => vec![Step::Face, Step::Number("pressure (into the body)", "MPa")],
            LoadKind::Bearing(_) => vec![Step::Face, Step::Vector("bearing force", "N")],
            LoadKind::Remote { .. } => vec![Step::Face, Step::Vector("force", "N"), Step::Point],
            LoadKind::Moment(_) => vec![Step::Face, Step::Vector("moment", "N mm")],
            LoadKind::Gravity(_) => vec![Step::Vector("gravity", "mm/s²")],
            LoadKind::Temperature(_) => vec![Step::Number("temperature change (uniform)", "K")],
            LoadKind::Preload { .. } => vec![Step::Face, Step::Number("the force it is tightened to", "N")],
        },
        What::Heat(k) => heat::steps(k),
    }
}

pub(super) fn kind_default(choice: Choice, i: usize) -> What {
    match choice {
        Choice::Support => What::Support(match SUPPORT_KINDS[i] {
            "fixed" => SupportKind::Fixed,
            "roller" => SupportKind::Roller,
            "cylinder" => SupportKind::Cylinder { radial: true, axial: false, tangential: false },
            "moved" => SupportKind::Moved { by: [0.0; 3] },
            "cylinder-moved" => SupportKind::CylinderMoved { radial: true, tangential: false, by: [0.0; 3] },
            "point" => SupportKind::Point { at: [0.0; 3], axes: [true; 3] },
            _ => SupportKind::PointMoved { at: [0.0; 3], axes: [true; 3], by: [0.0; 3] },
        }),
        Choice::Load if i == BOLT_KIND => What::Load(LoadKind::Preload { force: 1000.0, thread: None, pitch: None }),
        _ if i > BOLT_KIND => What::Heat(heat::kind_default(i - BOLT_KIND - 1)),
        _ => What::Load(match LOAD_KINDS[i] {
            "force" => LoadKind::Force([0.0, 0.0, -100.0]),
            "pressure" => LoadKind::Pressure(1.0),
            "bearing" => LoadKind::Bearing([100.0, 0.0, 0.0]),
            "remote" => LoadKind::Remote { force: [0.0, 0.0, -100.0], at: [0.0; 3] },
            "moment" => LoadKind::Moment([0.0, 0.0, 1000.0]),
            "temperature" => LoadKind::Temperature(50.0),
            _ => LoadKind::Gravity([0.0, 0.0, -9810.0]),
        }),
    }
}

pub(super) fn flags_of(w: &What) -> Vec<bool> {
    match w {
        What::Support(SupportKind::Cylinder { radial, axial, tangential }) => vec![*radial, *axial, *tangential],
        What::Support(SupportKind::CylinderMoved { radial, tangential, .. }) => vec![*radial, *tangential],
        What::Support(SupportKind::Point { axes, .. }) | What::Support(SupportKind::PointMoved { axes, .. }) => axes.to_vec(),
        What::Study { kind, .. } => vec![*kind == Some(doc_core::StudyKind::Modal), *kind == Some(doc_core::StudyKind::Buckling)],
        _ => Vec::new(),
    }
}

pub(super) fn set_flag(w: &mut What, i: usize) {
    match w {
        What::Support(SupportKind::Cylinder { radial, axial, tangential }) => {
            let f = [radial, axial, tangential];
            if let Some(b) = f.into_iter().nth(i) {
                *b = !*b;
            }
        }
        What::Support(SupportKind::CylinderMoved { radial, tangential, .. }) => {
            let f = [radial, tangential];
            if let Some(b) = f.into_iter().nth(i) {
                *b = !*b;
            }
        }
        What::Support(SupportKind::Point { axes, .. }) | What::Support(SupportKind::PointMoved { axes, .. }) => {
            if let Some(b) = axes.get_mut(i) {
                *b = !*b;
            }
        }
        // FEA-KINDS (SR1495): one kind at a most (neither: the static stress); a static study has no modes.
        What::Study { kind, modes, .. } => {
            let k = if i == 0 { doc_core::StudyKind::Modal } else { doc_core::StudyKind::Buckling };
            *kind = if *kind == Some(k) { None } else { Some(k) };
            if kind.is_none() {
                *modes = None;
            }
        }
        _ => {}
    }
}

/// The value a typed step starts from, as text.
pub(super) fn value_text(w: &What, step: Step) -> String {
    let v = |a: &[f64; 3]| format!("{} {} {}", plain(a[0]), plain(a[1]), plain(a[2]));
    match (w, step) {
        (What::Study { h, .. }, Step::Number(n, _)) if n.starts_with("element") => plain(*h),
        (What::Study { modes, .. }, Step::Number(n, _)) if n.starts_with("modes") => modes.map(|m| format!("{m}")).unwrap_or("0".into()),
        (What::Study { quarter, .. }, Step::Number(..)) => quarter.map(|q| format!("{q}")).unwrap_or("0".into()),
        (What::Support(SupportKind::Moved { by } | SupportKind::CylinderMoved { by, .. } | SupportKind::PointMoved { by, .. }), Step::Vector(..)) => v(by),
        (What::Load(LoadKind::Force(f) | LoadKind::Bearing(f) | LoadKind::Moment(f) | LoadKind::Gravity(f)), Step::Vector(..)) => v(f),
        (What::Load(LoadKind::Remote { force, .. }), Step::Vector(..)) => v(force),
        (What::Load(LoadKind::Pressure(p) | LoadKind::Temperature(p) | LoadKind::Preload { force: p, .. }), Step::Number(..)) => plain(*p),
        (What::Heat(k), Step::Number(n, _)) => plain(heat::value(k, n)),
        (What::Contact { mu: Some(mu), .. }, Step::Number(bonded::MU, _)) if *mu > 0.0 => plain(*mu),
        (What::Contact { .. }, Step::Number(bonded::MU, _)) => String::new(),
        (What::Contact { fit, .. }, Step::Number(..)) if *fit != 0.0 => plain(*fit),
        _ => String::new(),
    }
}

pub(super) fn parse_numbers(t: &str) -> Vec<f64> {
    t.split(|c: char| c == ' ' || c == ',').filter(|s| !s.is_empty()).map(|s| s.parse::<f64>().unwrap_or(f64::NAN)).collect()
}

/// Apply a typed value to its step; Err names what is wrong.
pub(super) fn apply_value(w: &mut What, step: Step, text: &str) -> Result<(), String> {
    let n = parse_numbers(text);
    match step {
        Step::Vector(name, unit) => {
            if n.len() != 3 || n.iter().any(|x| !x.is_finite()) {
                return Err(format!("{name}: type three numbers ({unit}), e.g. 0 -100 0"));
            }
            let a = [n[0], n[1], n[2]];
            match w {
                What::Support(SupportKind::Moved { by } | SupportKind::CylinderMoved { by, .. } | SupportKind::PointMoved { by, .. }) => *by = a,
                What::Load(LoadKind::Force(f) | LoadKind::Bearing(f) | LoadKind::Moment(f) | LoadKind::Gravity(f)) => *f = a,
                What::Load(LoadKind::Remote { force, .. }) => *force = a,
                _ => {}
            }
        }
        Step::Number(name, unit) => {
            if let (What::Contact { mu, .. }, bonded::MU) = (&mut *w, name) {
                return match n[..] {
                    [x] if x.is_finite() && x > 0.0 => {
                        *mu = Some(x);
                        Ok(())
                    }
                    _ => Err("the friction coefficient: one number over 0, for your own two surfaces (none is held here); m takes friction out".into()),
                };
            }
            if let (What::Contact { fit, .. }, true) = (&mut *w, n.is_empty()) {
                *fit = 0.0; // Nothing typed: neither tight nor loose.
                return Ok(());
            }
            if n.len() != 1 || !n[0].is_finite() {
                return Err(format!("{name}: type one number{}", if unit.is_empty() { String::new() } else { format!(" ({unit})") }));
            }
            match w {
                What::Study { h, .. } if name.starts_with("element") => {
                    if !(n[0] > 0.0) {
                        return Err("element size h: a size above 0 mm".into());
                    }
                    *h = n[0];
                }
                What::Study { kind, modes, .. } if name.starts_with("modes") => {
                    if n[0] < 0.0 || n[0] != libm::floor(n[0]) || n[0] > fea_core::MODES_MAX as f64 {
                        return Err(format!("modes: a whole number from 1 to {} (0: the default)", fea_core::MODES_MAX));
                    }
                    if kind.is_none() && n[0] > 0.0 {
                        return Err("modes: choose natural frequencies or buckling first (a stress study has no modes)".into());
                    }
                    *modes = if n[0] == 0.0 { None } else { Some(n[0] as u32) };
                }
                What::Study { quarter, .. } => {
                    if n[0] < 0.0 || n[0] != libm::floor(n[0]) {
                        return Err("segments per quarter turn: a whole number (0: the mesher's own)".into());
                    }
                    *quarter = if n[0] == 0.0 { None } else { Some(n[0] as u32) };
                }
                What::Load(LoadKind::Preload { .. }) if !(n[0] > 0.0) => return Err("a bolt is tightened to a force over 0 N".into()),
                What::Load(LoadKind::Pressure(p) | LoadKind::Temperature(p) | LoadKind::Preload { force: p, .. }) => *p = n[0],
                What::Heat(k) => heat::set(k, name, n[0])?,
                What::Contact { fit, .. } => *fit = n[0],
                _ => {}
            }
        }
        _ => {}
    }
    Ok(())
}

pub(super) fn set_point(w: &mut What, p: [f64; 3]) {
    match w {
        What::Support(SupportKind::Point { at, .. } | SupportKind::PointMoved { at, .. }) => *at = p,
        What::Load(LoadKind::Remote { at, .. }) => *at = p,
        _ => {}
    }
}

/// The prompt a draft's step shows in the status row.
pub fn prompt(d: &Draft) -> String {
    let st = d.steps();
    let Some(step) = st.get(d.step) else { return String::new() };
    if let What::Contact { .. } = d.what {
        return bonded::joint_prompt(d, *step);
    }
    let keep = if d.replaces.is_some() { " (Enter keeps it)" } else { "" };
    match step {
        Step::Face => format!("click a face for the {}{keep}{}; Esc cancels", draft_name(&d.what), if matches!(d.what, What::Heat(HeatKind::Film { .. })) { ", or r for every face no other heat names" } else { "" }),
        Step::Point => format!("click the point for the {} (it snaps to a corner or an edge's middle within {} px){keep}; Esc cancels", draft_name(&d.what), SNAP_PX as u32),
        Step::Flags(names) => {
            let f = flags_of(&d.what);
            let parts: Vec<String> = names.iter().enumerate().map(|(i, n)| format!("{}{n} {}", if i == d.flag { "> " } else { "" }, yes(f.get(i).copied().unwrap_or(false)))).collect();
            format!("{}: Up / Down choose, Left / Right toggle, Enter next", parts.join(", "))
        }
        Step::Vector(name, unit) => format!("{name} ({unit}, three numbers): {}_ ; Enter next, Esc cancels", d.text),
        Step::Said => String::new(),
        Step::Number(name, unit) => format!("{name}{}: {}_ ; Enter next, Esc cancels", if unit.is_empty() { String::new() } else { format!(" ({unit})") }, d.text),
    }
}

pub(super) fn draft_name(w: &What) -> String {
    match w {
        What::Support(k) => format!("{} support", k.word()),
        What::Load(k) => format!("{} load", k.key()),
        What::Heat(k) => heat::name(k).into(),
        What::Study { .. } => "study".into(),
        What::Contact { .. } => "contact".into(),
    }
}

// ---- committing ----

/// Make `stmts` the document through the journal (one snapshot: `u` undoes it); the text is written and read back,
/// so every statement carries its line and doc_core's reader judges it (its refusal is the words).
pub(super) fn commit<X: Face>(view: &mut View<X>, stmts: Vec<Stmt>) -> Result<(), String> {
    let tol = view.design.journal.doc.tol;
    let text = doc_core::write(&Doc { tol, stmts, lines: Vec::new() });
    let doc = doc_core::read(&text).map_err(|r| r.to_string())?;
    let r = view.design.journal.adopt(doc)?;
    view.design.face = r.face;
    view.design.body = r.body;
    view.design.pull = None;
    view.design.refusal = None;
    refresh(view);
    Ok(())
}

pub(super) fn finish_draft<X: Face>(view: &mut View<X>, d: Draft) -> bool {
    let doc = view.design.journal.doc.clone();
    if let What::Study { .. } = d.what {
        return finish_study(view, d);
    }
    if let What::Contact { .. } = d.what {
        return bonded::finish_joint(view, d);
    }
    let Some((_, sid, _, _, _)) = current(view) else { return false };
    let mut stmts = doc.stmts.clone();
    // FEA-MULTIMATERIAL (SR1588): the picked face's body, said only in a study over several.
    let on: Vec<String> = d.on.iter().filter(|_| d.face.is_some() && !bonded::more(&doc, &sid).is_empty()).cloned().collect();
    let stmt = match &d.what {
        What::Support(k) => {
            let id = d.replaces.and_then(|i| doc.stmts.get(i)).and_then(|s| s.id().map(String::from)).unwrap_or_else(|| fresh_id(&doc, "support"));
            // MOVED-STANDS (SR1799): as a load below.
            let stands = d.replaces.and_then(|i| doc.stmts.get(i)).is_some_and(|s| matches!(s.plain(), Stmt::Support { stands: true, .. })) && k.moves();
            Stmt::Support { id, study: sid.clone(), kind: k.clone(), face: if k.on_face() { d.face.clone() } else { None }, stands, step: d.order.filter(|_| k.moves()) }
        }
        What::Load(k) => {
            let id = d.replaces.and_then(|i| doc.stmts.get(i)).and_then(|s| s.id().map(String::from)).unwrap_or_else(|| fresh_id(&doc, "load"));
            // SR1761: a load that stands goes on standing when it is edited.
            let stands = d.replaces.and_then(|i| doc.stmts.get(i)).is_some_and(|s| matches!(s.plain(), Stmt::Load { stands: true, .. }));
            Stmt::Load { id, study: sid.clone(), kind: k.clone(), face: if matches!(k, LoadKind::Gravity(_) | LoadKind::Temperature(_)) { None } else { d.face.clone() }, stands, step: d.order }
        }
        What::Heat(k) => {
            let id = d.replaces.and_then(|i| doc.stmts.get(i)).and_then(|s| s.id().map(String::from)).unwrap_or_else(|| fresh_id(&doc, "heat"));
            if d.ordered {
                stmts = stmts.into_iter().map(|s| joint::heat_in(s, &sid, d.order)).collect();
            }
            Stmt::Heat { id, study: sid.clone(), kind: k.clone(), face: d.face.clone().unwrap_or_default(), step: d.order }
        }
        What::Study { .. } | What::Contact { .. } => return false,
    };
    match d.replaces {
        Some(i) if i < stmts.len() => stmts[i] = stmt.with_more(on),
        _ => stmts.push(stmt.with_more(on)),
    }
    let r = commit(view, stmts);
    after_commit(view, r)
}

pub(super) fn finish_study<X: Face>(view: &mut View<X>, d: Draft) -> bool {
    let What::Study { h, quarter, kind, modes } = d.what else { return false };
    let doc = view.design.journal.doc.clone();
    let mut stmts = doc.stmts.clone();
    match d.replaces {
        Some(i) => {
            if let Some(Stmt::Study { id, of, elements, budget, cycle, .. }) = doc.stmts.get(i).map(|s| s.plain().clone()) {
                // FEA-MULTIMATERIAL (SR1587): the study's other bodies stay.
                stmts[i] = Stmt::Study { id, of, h, elements, budget, quarter, kind, modes, cycle, until: d.until }.with_more(doc.stmts[i].more().to_vec());
            }
        }
        None => return false,
    }
    let r = commit(view, stmts);
    after_commit(view, r)
}

pub(super) fn after_commit<X: Face>(view: &mut View<X>, r: Result<(), String>) -> bool {
    view.study.mode = Mode::Rows;
    view.study.hover_face = None;
    view.study.status = r.err().map(|e| (format!("not changed: {e}"), true));
    true
}

/// The first study of the body: the chosen material (when the body has none) and `study t<n> of <body> h=<h>`, with h
/// the body's smallest extent / 2, at most its diagonal / 20, on a 1-2-5 step, and 4 segments per quarter turn when
/// it has a curved face; ONE snapshot.
pub(super) fn make_study<X: Face>(view: &mut View<X>, lib: Option<&str>) -> bool {
    let doc = view.design.journal.doc.clone();
    refresh(view);
    let Some(body) = cache(view).and_then(|c| c.bodies.first().cloned()) else {
        view.study.status = Some(("nothing to study: make a body first".into(), true));
        return true;
    };
    let mut stmts = doc.stmts.clone();
    if material_of(&doc, &body).is_none() {
        let Some(lib) = lib else {
            view.study.mode = Mode::Choose { what: Choice::Material, at: 0 };
            return true;
        };
        stmts.push(Stmt::Material { id: fresh_id(&doc, "m"), of: body.clone(), lib: lib.into() });
    }
    let (h, curved) = match view.design.body.as_ref() {
        Some(b) => {
            let (lo, hi) = b.model.bounds();
            let ext: Vec<f64> = (0..3).map(|i| (hi[i] - lo[i]) as f64).collect();
            let diag = libm::sqrt(ext.iter().map(|e| e * e).sum());
            let small = ext.iter().cloned().fold(f64::INFINITY, f64::min);
            let curved = b.breps.iter().any(|br| br.faces.iter().any(|f| !matches!(f.surface.kind(), brep_core::SurfaceKind::Plane)));
            (step125((small / 2.0).min(diag / 20.0)), curved)
        }
        None => (5.0, false),
    };
    stmts.push(Stmt::Study { id: fresh_id(&doc, "t"), of: body, h, elements: None, budget: None, quarter: curved.then_some(4), kind: None, modes: None, cycle: None, until: None });
    let r = commit(view, stmts);
    view.study.at = studies(&view.design.journal.doc).len().saturating_sub(1);
    view.study.row = 0;
    after_commit(view, r)
}

/// The largest 1, 2 or 5 times a power of ten not above `x` (x > 0).
pub fn step125(x: f64) -> f64 {
    if !(x > 0.0) {
        return 1.0;
    }
    let e = libm::floor(libm::log10(x));
    let p = libm::pow(10.0, e);
    let m = x / p;
    p * if m >= 5.0 { 5.0 } else if m >= 2.0 { 2.0 } else { 1.0 }
}
