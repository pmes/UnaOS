//! The study half of replay, moved whole from replay.rs (VUGSHELL SR1551, a pure move under the file cap).

use super::*;

// ---- VUGSTUDY (SR1370, plan arc D4): the study in the document ----

/// The studies on the FINAL bodies (step 3's table, `Replay::bodies`). Each `material` resolves in material_core's
/// library (`Fault::Material` by its own name). Each `study` needs its body live (else `Upstream(<body>)`) and the
/// body's material replayed (else `Upstream(<material>)`); a body that still is its opening extrude / revolve carries
/// that sweep (the swept road). Each support / load needs its study (else `Upstream(<study>)`) and its face word
/// resolved on the body by brep_core's `Brep::resolve_face`: a refusal is a `Failure` at the statement's line by
/// [`name_fault`] (`NoSuchFace`, `AmbiguousFace`, `SourceGone`, `WrongKind`), never a drop, and the study is then not
/// in `Replay::studies`.
pub(super) fn studies(r: &mut Replay, doc: &Doc, by_id: &BTreeMap<String, usize>, work: &[Work], tol: Tol, ids: &Ids) {
    let lib = material_core::Library::builtin();
    let mut mats: BTreeMap<String, (String, String, Option<material_core::Material>)> = BTreeMap::new();
    for (i, s) in doc.stmts.iter().enumerate() {
        if let Stmt::Material { id, of, lib: l } = s.plain() {
            let m = match lib.get(l) {
                Ok(m) => Some(m.clone()),
                Err(e) => {
                    fail(r, doc.line(i), id, Fault::Material(e));
                    None
                }
            };
            mats.insert(of.clone(), (id.clone(), l.clone(), m));
        }
    }
    let mut outs: Vec<(StudyOut, bool)> = Vec::new();
    for (i, s) in doc.stmts.iter().enumerate() {
        let line = doc.line(i);
        match s.plain() {
            Stmt::Study { id, of, h, elements, budget, quarter, kind, modes, cycle, until } => {
                let Some(body) = r.bodies.iter().find(|b| b.id == *of).cloned() else {
                    fail(r, line, id, Fault::Upstream(of.clone()));
                    continue;
                };
                let (material_id, lib_id, material) = match mats.get(of) {
                    Some((mid, l, Some(m))) => (mid.clone(), l.clone(), m.clone()),
                    Some((mid, _, None)) => {
                        fail(r, line, id, Fault::Upstream(mid.clone()));
                        continue;
                    }
                    None => {
                        fail(r, line, id, Fault::Upstream(of.clone()));
                        continue;
                    }
                };
                let sweep = if body.at == body.id { study_sweep(doc, of, by_id, work, tol, ids) } else { None };
                let out = StudyOut {
                    id: id.clone(),
                    line,
                    of: of.clone(),
                    body: body.brep,
                    sweep,
                    material_id,
                    lib: lib_id,
                    material,
                    h: *h,
                    elements: *elements,
                    budget: *budget,
                    quarter: *quarter,
                    kind: crate::StudyKind::fea(*kind, *modes),
                    cycle: *cycle,
                    until: *until,
                    stands: Vec::new(),
                    threads: r.threads.iter().filter(|t| t.on == *of || s.more().contains(&t.on)).map(|t| t.text.clone()).collect(),
                    supports: Vec::new(),
                    loads: Vec::new(),
                    entities: ids.names.clone(),
                    others: Vec::new(),
                    support_on: Vec::new(),
                    support_stands: Vec::new(),
                    bolts: Vec::new(),
                    bolt_threads: Vec::new(),
                    load_steps: Vec::new(),
                    heat_step: 0,
                    support_steps: Vec::new(),
                    load_on: Vec::new(),
                    contacts: Vec::new(),
                    follows: Vec::new(),
                    heats: Vec::new(),
                    heat_on: Vec::new(),
                };
                match others(r, s.more(), &mats) {
                    Ok(o) => outs.push((StudyOut { sweep: if o.is_empty() { out.sweep.clone() } else { None }, others: o, ..out }, true)),
                    Err(up) => fail(r, line, id, Fault::Upstream(up)),
                }
            }
            Stmt::Support { id, study, face, .. } | Stmt::Load { id, study, face, .. } => {
                let Some(k) = outs.iter().position(|(o, _)| o.id == *study) else {
                    fail(r, line, id, Fault::Upstream(study.clone()));
                    continue;
                };
                let mut on = 0;
                let rf = match face {
                    None => None,
                    Some(w) => match face_on(&outs[k].0, w, s.more().first(), i, ids, tol) {
                        Ok((b, rf)) => {
                            on = b;
                            Some(rf)
                        }
                        Err(f) => {
                            fail(r, line, id, f);
                            outs[k].1 = false;
                            continue;
                        }
                    },
                };
                let item = StudyItem { id: id.clone(), line, face: face.clone() };
                // FEA-BOLT (SR1843): 0 until every load is read ([`order`]).
                let step = match s.plain() {
                    Stmt::Load { step, .. } | Stmt::Support { step, .. } => step.unwrap_or(0) as usize,
                    _ => 0,
                };
                if let (Stmt::Load { kind: crate::LoadKind::Preload { force, thread, pitch }, .. }, Some(face)) = (s.plain(), &rf) {
                    let (name, brep) = core::iter::once((&outs[k].0.of, &outs[k].0.body)).chain(outs[k].0.others.iter().map(|p| (&p.of, &p.body))).nth(on).unwrap_or((&outs[k].0.of, &outs[k].0.body));
                    let shank = brep.resolve_face(face).ok().map(|f| &brep.faces[f as usize]);
                    let note = shank.and_then(|f| r.threads.iter().find(|t| t.on == *name && t.face == f.id)).map(|t| t.pitch);
                    let of = crate::ThreadOf::new(*thread, *pitch, note, shank, tol);
                    outs[k].0.bolt_threads.push(of);
                    outs[k].0.bolts.push((item, fea_core::contact::Bolt { body: on, face: face.clone(), force: *force, step: step.max(1) }));
                    continue;
                }
                let built = match s.plain() {
                    Stmt::Support { kind, .. } => fea_support(kind, rf).map(|x| outs[k].0.supports.push((item, x))),
                    Stmt::Load { kind, .. } => fea_load(kind, rf).map(|x| outs[k].0.loads.push((item, x))),
                    _ => Some(()),
                };
                if built.is_none() {
                    // Only a Doc built in code can hold a face kind with no face word (the reader requires `face=`).
                    fail(r, line, id, Fault::BadFaceWord { name: String::new(), what: "no face word" });
                    outs[k].1 = false;
                } else if matches!(s.plain(), Stmt::Support { .. }) {
                    outs[k].0.support_on.push(on);
                    outs[k].0.support_steps.push(step);
                    outs[k].0.support_stands.push(matches!(s.plain(), Stmt::Support { stands: true, .. }));
                } else {
                    outs[k].0.load_on.push(on);
                    outs[k].0.load_steps.push(step);
                    outs[k].0.stands.push(matches!(s.plain(), Stmt::Load { stands: true, .. }));
                }
            }
            // FEA-CONDUCTION (SR1736)
            Stmt::Heat { id, study, kind, face, step } => {
                let Some(k) = outs.iter().position(|(o, _)| o.id == *study) else {
                    fail(r, line, id, Fault::Upstream(study.clone()));
                    continue;
                };
                // One step for them all: the reader saw to it.
                outs[k].0.heat_step = outs[k].0.heat_step.max(step.unwrap_or(0) as usize);
                // HEAT-REST (SR1797): no face of its own.
                let on = if face == crate::REST {
                    let body = s.more().first();
                    match body.map(|b| outs[k].0.bodies().iter().position(|n| n == b)) {
                        None => Ok((0, None)),
                        Some(Some(b)) => Ok((b, None)),
                        Some(None) => Err(Fault::NotInStudy { body: body.cloned().unwrap_or_default(), study: study.clone() }),
                    }
                } else {
                    face_on(&outs[k].0, face, s.more().first(), i, ids, tol).map(|(b, f)| (b, Some(f)))
                };
                match on {
                    Ok((b, None)) => {
                        let crate::HeatKind::Film { film, air } = *kind else {
                            fail(r, line, id, Fault::BadFaceWord { name: face.clone(), what: "only heat lost to air is on the rest of the faces" });
                            outs[k].1 = false;
                            continue;
                        };
                        outs[k].0.heats.push((StudyItem { id: id.clone(), line, face: Some(face.clone()) }, fea_core::Heat::Rest { h: film, air, every: s.more().is_empty() }));
                        outs[k].0.heat_on.push(b);
                    }
                    Ok((b, Some(face_ref))) => {
                        let heat = match *kind {
                            crate::HeatKind::Held(at) => fea_core::Heat::Held { face: face_ref, at },
                            crate::HeatKind::Power(watts) => fea_core::Heat::Power { face: face_ref, watts },
                            crate::HeatKind::Film { film, air } => fea_core::Heat::Film { face: face_ref, h: film, air },
                        };
                        outs[k].0.heats.push((StudyItem { id: id.clone(), line, face: Some(face.clone()) }, heat));
                        outs[k].0.heat_on.push(b);
                    }
                    Err(f) => {
                        fail(r, line, id, f);
                        outs[k].1 = false;
                    }
                }
            }
            // FEA-CONTACT (SR1636): both bodies must be the study's.
            Stmt::Contact { id, study, of, slides, mu, interference, clearance, conductance, at: follows } => {
                let Some(k) = outs.iter().position(|(o, _)| o.id == *study) else {
                    fail(r, line, id, Fault::Upstream(study.clone()));
                    continue;
                };
                let names = outs[k].0.bodies();
                let at = |b: &String| names.iter().position(|n| n == b);
                let (Some(a), Some(b)) = (at(&of[0]), at(&of[1])) else {
                    let body = of.iter().find(|b| at(b).is_none()).cloned().unwrap_or_default();
                    fail(r, line, id, Fault::NotInStudy { body, study: study.clone() });
                    outs[k].1 = false;
                    continue;
                };
                // The diameter's figure, half of it on the radius.
                let over = 0.5 * (interference.unwrap_or(0.0) - clearance.unwrap_or(0.0));
                let c = fea_core::contact::Contact { bodies: [a, b], slides: *slides, mu: *mu, over, crown: None, conductance: *conductance };
                outs[k].0.contacts.push((StudyItem { id: id.clone(), line, face: None }, c));
                outs[k].0.follows.push(*follows);
            }
            _ => {}
        }
    }
    outs.iter_mut().for_each(|(o, _)| order(o));
    r.studies = outs.into_iter().filter(|(_, ok)| *ok).map(|(o, _)| o).collect();
}

/// FEA-BOLT (SR1843): what is given no step goes on in the one after the last tightening.
fn order(o: &mut StudyOut) {
    let after = o.bolts.iter().map(|b| b.1.step).max().map_or(1, |k| k + 1);
    let moves = o.supports.iter().map(|x| x.1.moves());
    o.support_steps.iter_mut().zip(moves).filter(|x| *x.0 == 0).for_each(|(k, moves)| *k = if moves { after } else { 1 });
    o.load_steps.iter_mut().filter(|k| **k == 0).for_each(|k| *k = after);
    if o.heat_step == 0 {
        o.heat_step = if o.heats.is_empty() { 1 } else { after };
    }
}

/// FEA-MULTIMATERIAL (SR1587): a study's bodies after its first, each live with its material; `Err(w)` waits on `w`.
fn others(r: &Replay, more: &[String], mats: &BTreeMap<String, (String, String, Option<material_core::Material>)>) -> Result<Vec<StudyPart>, String> {
    more.iter()
        .map(|of| {
            let body = r.bodies.iter().find(|b| b.id == *of).ok_or_else(|| of.clone())?;
            match mats.get(of) {
                Some((mid, l, Some(m))) => {
                    Ok(StudyPart { of: of.clone(), body: body.brep.clone(), material_id: mid.clone(), lib: l.clone(), material: m.clone() })
                }
                Some((mid, ..)) => Err(mid.clone()),
                None => Err(of.clone()),
            }
        })
        .collect()
}

/// FEA-MULTIMATERIAL (SR1587): the body of the study a support's or load's face word is on and its reference: on one body
/// [`study_face`] alone; on several, the body `want` names (`NotInStudy` when it is none of them), else the ONE body
/// whose face the word names (`FaceOnSeveral`, `FaceOnNone` by the bodies' names otherwise).
fn face_on(o: &StudyOut, w: &str, want: Option<&String>, at: usize, ids: &Ids, tol: Tol) -> Result<(usize, brep_core::Ref), Fault> {
    let all: Vec<(&str, &Brep)> = core::iter::once((o.of.as_str(), &o.body)).chain(o.others.iter().map(|p| (p.of.as_str(), &p.body))).collect();
    if let Some(want) = want {
        let b = all.iter().position(|(n, _)| n == want).ok_or_else(|| Fault::NotInStudy { body: want.clone(), study: o.id.clone() })?;
        return Ok((b, study_face(all[b].1, w, at, ids, tol)?));
    }
    if all.len() == 1 {
        return Ok((0, study_face(&o.body, w, at, ids, tol)?));
    }
    let bodies = |on: &[usize]| on.iter().map(|&b| all[b].0.to_string()).collect::<Vec<String>>();
    let (mut found, mut split, mut hit) = (Vec::new(), None, Vec::new());
    for (b, (_, brep)) in all.iter().enumerate() {
        match study_face(brep, w, at, ids, tol) {
            Ok(rf) => {
                found.push((b, rf));
                hit.push(b);
            }
            Err(f @ Fault::AmbiguousFace { .. }) => {
                split = Some(f);
                hit.push(b);
            }
            Err(f @ Fault::BadFaceWord { .. }) => return Err(f),
            Err(_) => {}
        }
    }
    match (hit.len(), split) {
        (1, None) => Ok(found.remove(0)),
        (1, Some(f)) => Err(f),
        (0, _) => Err(Fault::FaceOnNone { name: unbracket(w), bodies: bodies(&(0..all.len()).collect::<Vec<_>>()) }),
        _ => Err(Fault::FaceOnSeveral { name: unbracket(w), bodies: bodies(&hit) }),
    }
}

/// THREAD-CALLOUT (SR1671): each `thread` on the FINAL body it names: the body live (else `Upstream`), its face word resolved by the study's
/// road, [`crate::thread::place`]'s sentence when it does not go on that face, and no two on one stretch.
pub(super) fn threads(r: &mut Replay, doc: &Doc, tol: Tol, ids: &Ids) {
    for (i, s) in doc.stmts.iter().enumerate() {
        let Stmt::Thread { id, on, face, thread } = s.plain() else { continue };
        let put = |r: &Replay| -> Result<crate::thread::ThreadOut, Fault> {
            let body = r.bodies.iter().find(|b| b.id == *on).ok_or_else(|| Fault::Upstream(on.clone()))?;
            let rf = study_face(&body.brep, face, i, ids, tol)?;
            let f = body.brep.resolve_face(&rf).map_err(|_| Fault::BadFaceWord { name: unbracket(face), what: "no one face" })?;
            let t = crate::thread::place(id, on, &body.brep, f, thread, tol).map_err(Fault::Thread)?;
            match r.threads.iter().find(|x| crate::thread::overlap(x, &t, tol)) {
                Some(x) => Err(Fault::Thread(alloc::format!("{} is on that stretch of the face already ({}); change that one, or delete it", x.text, x.id))),
                None => Ok(t),
            }
        };
        match put(r) {
            Ok(t) => r.threads.push(t),
            Err(f) => fail(r, doc.line(i), id, f),
        }
    }
}

/// The body `of`'s opening statement as a [`StudySweep`], when it is a bare extrude / revolve that replays.
fn study_sweep(doc: &Doc, of: &str, by_id: &BTreeMap<String, usize>, work: &[Work], tol: Tol, ids: &Ids) -> Option<StudySweep> {
    let s = doc.stmts.iter().map(|x| x.plain()).find(|x| x.id() == Some(of))?;
    let (profile, frame) = swept(s, by_id, work, tol, ids).ok()?;
    match s {
        Stmt::Extrude { dir, length, taper: None, .. } => Some(StudySweep::Extrude { profile, frame, dir: bv3(*dir), length: *length }),
        Stmt::Revolve { axis_o, axis_d, angle, .. } => {
            Some(StudySweep::Revolve { profile, frame, axis_o: bv2(axis_o[0], axis_o[1]), axis_d: bv2(axis_d[0], axis_d[1]), angle: *angle })
        }
        _ => None,
    }
}

/// A support's / load's face word (statement index `at`) read with the entities declared before it (THE word road,
/// [`read_word`]) and resolved on `body` by brep_core's `resolve_face`; a refusal by name ([`name_fault`]).
pub(super) fn study_face(body: &Brep, w: &str, at: usize, ids: &Ids, tol: Tol) -> Result<brep_core::Ref, Fault> {
    let (rf, gone) = read_word(w, &|x: &str| ids.look(x, at)).map_err(|(e, _)| Fault::BadFaceWord { name: unbracket(w), what: e.what })?;
    let spell = |k: u32| ids.name(k, usize::MAX);
    match body.resolve_face(&rf) {
        Ok(_) => Ok(rf),
        Err(e) => Err(match name_fault(e, unbracket(w), matches!(rf, brep_core::Ref::Name(_)), body, &gone, &spell) {
            // VUGSTUDYLIFT (SR1387): the faces the word names, each with its word and a hint.
            Fault::AmbiguousFace { name, faces, count, .. } => {
                let slots = body.face_matches(&rf).unwrap_or_default();
                Fault::AmbiguousFace { name, faces, count, choices: face_choices(body, &slots, &spell, tol) }
            }
            // VUGSTUDYLIFT (SR1387): a piece word whose source is one face again: the split is gone; that face's word.
            Fault::NoSuchFace { name, faces, .. } => {
                let unsplit = match &rf {
                    brep_core::Ref::Piece { of, .. } => match body.face_matches(&brep_core::Ref::Face(of.clone())).as_deref() {
                        Ok([one]) => minted_face(body, *one, &spell),
                        _ => None,
                    },
                    _ => None,
                };
                Fault::NoSuchFace { name, faces, unsplit }
            }
            other => other,
        }),
    }
}

/// fea_core's support for a statement's kind and resolved face word; None for a face kind with no face (a Doc built in
/// code: the reader requires `face=`).
fn fea_support(k: &crate::SupportKind, face: Option<brep_core::Ref>) -> Option<fea_core::Support> {
    use crate::SupportKind as K;
    use fea_core::Support as S;
    Some(match (k, face) {
        (K::Point { at, axes }, _) => S::Point { at: bv3(*at), axes: *axes },
        (K::PointMoved { at, axes, by }, _) => S::PointMoved { at: bv3(*at), axes: *axes, by: bv3(*by) },
        (_, None) => return None,
        (K::Fixed, Some(face)) => S::Fixed { face },
        (K::Roller, Some(face)) => S::Roller { face },
        (K::Cylinder { radial, axial, tangential }, Some(face)) => S::Cylinder { face, radial: *radial, axial: *axial, tangential: *tangential },
        (K::Moved { by }, Some(face)) => S::Moved { face, by: bv3(*by) },
        (K::CylinderMoved { radial, tangential, by }, Some(face)) => S::CylinderMoved { face, radial: *radial, tangential: *tangential, by: bv3(*by) },
    })
}

/// fea_core's load for a statement's kind and resolved face word; None for a face kind with no face.
fn fea_load(k: &crate::LoadKind, face: Option<brep_core::Ref>) -> Option<fea_core::Load> {
    use crate::LoadKind as K;
    use fea_core::Load as L;
    Some(match (k, face) {
        (K::Gravity(v), _) => L::Gravity { g: bv3(*v) },
        (K::Temperature(t), _) => L::Temperature { delta: *t },
        (_, None) | (K::Preload { .. }, _) => return None, // A preload is no load of fea_core's: its body is a bolt.
        (K::Force(v), Some(face)) => L::Force { face, total: bv3(*v) },
        (K::Pressure(p), Some(face)) => L::Pressure { face, p: *p },
        (K::Bearing(v), Some(face)) => L::Bearing { face, total: bv3(*v) },
        (K::Remote { force, at }, Some(face)) => L::Remote { face, force: bv3(*force), at: bv3(*at) },
        (K::Moment(v), Some(face)) => L::Moment { face, moment: bv3(*v) },
    })
}

/// VUGSTUDY (SR1370): a replay failure as one line a person reads: its line and statement id, then the study faults as
/// sentences naming the face word as written; every other fault by its name (`Debug`, the pre-SR590 words).
impl core::fmt::Display for Failure {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "line {}, {}: ", self.line, self.id)?;
        let list = |xs: &[String]| xs.iter().map(|x| alloc::format!("[{x}]")).collect::<Vec<_>>().join(", ");
        match &self.fault {
            Fault::NoSuchFace { name, faces, unsplit: Some(one) } => write!(
                f,
                "NoSuchFace: the piece [{name}] is not split off any more: its face is one face again, [{one}]; its faces are {}",
                list(faces)
            ),
            Fault::NoSuchFace { name, faces, .. } => {
                write!(f, "NoSuchFace: the face [{name}] is no face of the body; its faces are {}", list(faces))
            }
            Fault::AmbiguousFace { name, faces, count, choices } if !choices.is_empty() => {
                // VUGSTUDYLIFT (SR1387): the faces it names as a person's choice, each with its hint.
                let hint = |c: &FaceChoice| {
                    let t = if c.touches.is_empty() { String::new() } else { alloc::format!(", touches {}", list(&c.touches)) };
                    alloc::format!("{:.1} mm^2{t}", c.area)
                };
                let named: Vec<String> = choices
                    .iter()
                    .map(|c| match &c.word {
                        Some(w) => alloc::format!("[{w}] ({})", hint(c)),
                        None => alloc::format!("a face no word tells apart ({})", hint(c)),
                    })
                    .collect();
                let mut rest: Vec<String> = faces.clone();
                rest.retain(|x| !choices.iter().any(|c| c.word.as_deref() == Some(x.as_str())));
                write!(f, "AmbiguousFace: the face [{name}] is {count} faces of the body; choose one: {}", named.join(" or "))?;
                if choices.iter().all(|c| c.word.is_none()) {
                    write!(f, "; they have one source and touch the same faces, so no word tells them apart: change the model so they differ, or name another face")?;
                }
                write!(f, "; the body's other faces are {}", list(&rest))
            }
            Fault::AmbiguousFace { name, faces, count, .. } => write!(
                f,
                "AmbiguousFace: the face [{name}] is {count} faces of the body; name one by its source word: {}",
                list(faces)
            ),
            Fault::SourceGone { name, source, entity } => {
                let ent = entity.as_ref().map(|e| alloc::format!(" (entity {e})")).unwrap_or_default();
                let what = if name == source { alloc::format!("the word [{name}]{ent} is") } else { alloc::format!("the word [{name}] names [{source}]{ent}, which is") };
                write!(f, "SourceGone: {what} on no face of the body (a later edit removed it, or its entity is gone)")
            }
            Fault::FaceOnSeveral { name, bodies } => {
                write!(f, "FaceOnSeveral: the face [{name}] is a face of more than one of the study's bodies ({}); add body=<id> to say which", bodies.join(", "))
            }
            Fault::FaceOnNone { name, bodies } => write!(f, "FaceOnNone: the face [{name}] is a face of none of the study's bodies ({})", bodies.join(", ")),
            Fault::NotInStudy { body, study } => write!(f, "NotInStudy: body {body} is not one of study {study}'s bodies; add it to the study's of=[...]"),
            Fault::BadFaceWord { name, what } => write!(f, "BadFaceWord: the face word [{name}] does not read: {what}"),
            Fault::Hole(w) => write!(f, "Hole: {w}"), // VUG-HOLE-FEATURE (SR1560)
            Fault::Thread(w) => write!(f, "Thread: {w}"), // THREAD-CALLOUT (SR1671)
            Fault::Material(e) => write!(f, "Material: {e}"),
            Fault::Upstream(u) => write!(f, "Upstream: waits on {u}, which did not replay"),
            other => write!(f, "{:?}", other),
        }
    }
}
