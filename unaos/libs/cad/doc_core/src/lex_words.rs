//! The word road of the reader, moved whole from lex.rs (VUGSHELL SR1551, a pure move under the file cap): the edge
//! words of a fillet / chamfer and a face word, through brep_core.

use super::*;

// ---- VUGFACEFILLET (SR511): the edge words of a fillet / chamfer; VUGDOCNAMES (SR1339): brep_core's word road ----

/// The edge words of one statement: all index words (today's `Name`s), or the canonical text of every word.
pub(super) enum Words {
    Index(Vec<brep_core::Name>),
    Source(Vec<String>),
}

/// The lexed word `v` as text for brep_core's reader, and each token's byte offset in it with its column on the line;
/// an expression or a string inside a word refuses as before (`BadNumber` / `BadValue`).
fn render(v: &V, key: &str, line: u32, out: &mut String, cols: &mut Vec<(usize, u32)>) -> Result<(), Refusal> {
    match &v.val {
        Val::List(xs) => {
            cols.push((out.len(), v.col));
            out.push('[');
            for (i, x) in xs.iter().enumerate() {
                if i > 0 {
                    out.push(' ');
                }
                render(x, key, line, out, cols)?;
            }
            out.push(']');
            Ok(())
        }
        Val::Word(w) => {
            cols.push((out.len(), v.col));
            out.push_str(w);
            Ok(())
        }
        Val::Expr { .. } => Err(Refusal { line, col: v.col, what: What::BadNumber }),
        Val::Str(_) => Err(bad(v, key, line)),
    }
}

/// `[<word> ...]`: a non-empty list of brep_core edge words, each read by `Ref::from_word_with` (THE grammar; an index
/// word `[op role a b]` is `Ref::Name`) with each id word looked up among the entities declared on earlier lines (an id
/// declared earlier that is no entity refuses `WrongTarget`; an id not declared earlier reads as a source that is gone,
/// replay's `SourceGone`); brep_core's named reason maps to `BadNumber` (a bad number) or `BadValue { key }` at the
/// offending token's column.
pub(super) fn edge_words(v: &V, key: &str, line: u32, st: &State) -> Result<Words, Refusal> {
    let xs = list(v, key, line)?;
    if xs.is_empty() {
        return Err(bad(v, key, line));
    }
    let mut names = Vec::new();
    let mut texts = Vec::new();
    let mut index = true;
    for x in xs {
        let (n, text) = one_word(x, key, line, st)?;
        match n {
            Some(n) => names.push(n),
            None => index = false,
        }
        texts.push(text);
    }
    Ok(if index { Words::Index(names) } else { Words::Source(texts) })
}

/// THE read of ONE brep_core word (an edge word of `edges=`, VUGDOCNAMES SR1339; a face word of `face=`, VUGSTUDY
/// SR1370): `Ref::from_word_with` with each id word looked up among the entities declared on earlier lines; returns
/// the index `Name` when the word is the index form, and the canonical bracketed text spelled with the document's ids.
fn one_word(x: &V, key: &str, line: u32, st: &State) -> Result<(Option<brep_core::Name>, String), Refusal> {
    let look = |w: &str| match st.decls.get(w) {
        Some((Kind::Entity, _)) => st.ents.get(w).map(|&i| Look::Entity(i)).unwrap_or(Look::Gone),
        Some(_) => Look::Other,
        None => st.ents.get(w).map(|&i| Look::Entity(i)).unwrap_or(Look::Gone), // VUG-HOLE-FEATURE (SR1560): a hole's `<id>.bore`
    };
    let name = |i: u32| st.ents.iter().find(|(_, k)| **k == i).map(|(n, _)| n.clone());
    list(x, key, line)?;
    let mut text = String::new();
    let mut cols = Vec::new();
    render(x, key, line, &mut text, &mut cols)?;
    let col_of = |at: usize| cols.iter().rev().find(|(o, _)| *o <= at).map(|(_, c)| *c).unwrap_or(x.col);
    match read_word(&text, &look) {
        Ok((brep_core::Ref::Name(n), _)) => Ok((Some(n), alloc::format!("[{}]", n.to_word()))),
        Ok((r, gone)) => Ok((None, spell_word(&r, &gone, &name).ok_or_else(|| bad(x, key, line))?)),
        Err((e, other)) => {
            let col = col_of(e.at);
            let what = match (e.what, other) {
                ("unknown entity", Some(id)) => st.wrong(&id, Kind::Entity.words()),
                ("bad number", _) => What::BadNumber,
                _ => What::BadValue { key: key.to_string() },
            };
            Err(Refusal { line, col, what })
        }
    }
}

/// VUGSTUDY (SR1370): a `face=` value: ONE brep_core word through [`one_word`], its canonical text.
pub(super) fn face_word(v: &V, key: &str, line: u32, st: &State) -> Result<String, Refusal> {
    Ok(one_word(v, key, line, st)?.1)
}

/// FEA-MULTIMATERIAL (SR1587): the words of an assembly, taken off the statement before its own fields are read: a study's
/// `of=[a b ...]` leaves `of=a` and returns the rest, each a body with its own material (`NoMaterial`), named once
/// (`SameBody`); `of=[a]` is `of=a`. A support's, a face load's or a heat's `body=<id>` returns
/// that body (whether it is one of the study's bodies is replay's to say). Nothing for every other statement.
pub(super) fn several(verb: &str, id: Option<&(String, u32)>, items: &mut Vec<Item>, line: u32, st: &State) -> Result<Vec<String>, Refusal> {
    let at = |k: &str, items: &[Item]| items.iter().position(|i| i.key == k);
    match verb {
        "study" => {
            let Some(i) = at("of", items) else { return Ok(Vec::new()) };
            let Val::List(xs) = &items[i].v.val else { return Ok(Vec::new()) };
            let mut of: Vec<String> = Vec::new();
            for x in xs {
                let b = st.body(x, "of", line)?;
                let refuse = |what| Err(Refusal { line, col: x.col, what });
                if of.contains(&b) {
                    return refuse(What::SameBody(b));
                }
                if !st.materials.contains_key(&b) {
                    let near = st.near_materials(&b);
                    return refuse(What::NoMaterial { study: id.map(|i| i.0.clone()).unwrap_or_default(), body: b, near });
                }
                of.push(b);
            }
            let v = &items[i].v;
            if of.is_empty() {
                return Err(bad(v, "of", line));
            }
            let more = of.split_off(1);
            items[i].v.val = Val::Word(of.remove(0));
            Ok(more)
        }
        "support" | "load" | "heat" if at("face", items).is_some() => match at("body", items) {
            None => Ok(Vec::new()),
            Some(i) => {
                let v = items.remove(i).v;
                Ok(alloc::vec![st.body(&v, "body", line)?])
            }
        },
        _ => Ok(Vec::new()),
    }
}

// ---- FEA-BOLT (SR1843): loads put on in an order ----

/// `step=` of a load or a support: a whole number from 1, and its column.
pub(super) fn step(f: &mut Fields, line: u32) -> Result<Option<(u32, u32)>, Refusal> {
    let Some(v) = f.opt("step") else { return Ok(None) };
    match int_max(&v, "step", line, u32::MAX as u64, f.lin)? as u32 {
        0 => Err(bad(&v, "step", line)),
        n => Ok(Some((n, v.col))),
    }
}

impl State {
    /// What item `id` of `study` says of the order the loads go on in.
    pub(super) fn in_order(&mut self, study: &str, id: &str, stands: bool, ordered: bool, line: u32, col: u32) {
        if ordered {
            self.ordered.entry(study.to_string()).or_insert((id.to_string(), line, col));
        }
        if stands {
            self.standing.push((study.to_string(), id.to_string(), line, col));
        }
    }
}

// ---- FEA-CONTACT (SR1636): two bodies that touch without being glued ----

/// FEA-BOLT (SR1843), FEA-THREAD (SR1902): `preload= [thread=] [pitch=]`; a rod with no thread has no pitch.
pub(super) fn preload(f: &mut Fields, line: u32) -> Result<LoadKind, Refusal> {
    let over = |v: V, key: &'static str| match num(&v, key, line)? {
        x if x > 0.0 => Ok(x),
        _ => Err(bad(&v, key, line)),
    };
    let force = over(f.req("preload")?, "preload")?;
    let thread = match f.opt("thread") {
        None => None,
        Some(v) => match &v.val {
            Val::Word(w) => Some(crate::BoltThread::of(w).ok_or_else(|| bad(&v, "thread", line))?),
            _ => return Err(bad(&v, "thread", line)),
        },
    };
    let pitch = match f.opt("pitch") {
        Some(v) if thread == Some(crate::BoltThread::None) => return Err(bad(&v, "pitch", line)),
        v => v.map(|v| over(v, "pitch")).transpose()?,
    };
    Ok(LoadKind::Preload { force, thread, pitch })
}

/// `contact <id> study= of=[a b] [kind=slide | mu=] [interference= | clearance=] [conductance= [at=]]` past its id: two bodies, different (`SameBody`,
/// `ContactBodies`); the fit one of the two and over zero (`ContactFit`, `BadValue`). Whether the study holds the bodies is
/// replay's to say.
pub(super) fn contact(id: (String, u32), mut f: Fields, st: &mut State) -> Result<Stmt, Refusal> {
    let line = f.line;
    let study = f.target(st, "study", Kind::Study)?;
    // A frequency or a buckling reads one stiffness (SR1706).
    if let Some(kind) = st.kinds.get(&study) {
        return Err(Refusal { line, col: id.1, what: What::KindOfSeveral { study, kind: kind.to_string(), contact: id.0 } });
    }
    if st.cycled.contains(&study) {
        st.touching.push((study.clone(), id.0.clone(), line, id.1));
    }
    let v = f.req("of")?;
    let Val::List(xs) = &v.val else { return Err(Refusal { line, col: v.col, what: What::ContactBodies { contact: id.0, found: 1 } }) };
    let of = xs.iter().map(|x| st.body(x, "of", line)).collect::<Result<Vec<_>, _>>()?;
    let found = of.len();
    let Ok(of) = <[String; 2]>::try_from(of) else { return Err(Refusal { line, col: v.col, what: What::ContactBodies { contact: id.0, found } }) };
    if of[0] == of[1] {
        return Err(Refusal { line, col: v.col, what: What::SameBody(of[0].clone()) });
    }
    let slides = match f.opt("kind") {
        None => false,
        Some(k) if matches!(&k.val, Val::Word(w) if w == "slide") => true,
        Some(k) => return Err(bad(&k, "kind", line)),
    };
    let col = f.items.iter().find(|x| x.key == "at").map_or(0, |x| x.v.col);
    let mut over_nought = |k: &'static str| -> Result<Option<f64>, Refusal> {
        let Some(v) = f.opt(k) else { return Ok(None) };
        let x = num(&v, k, line)?;
        if x > 0.0 { Ok(Some(x)) } else { Err(bad(&v, k, line)) }
    };
    let (mu, interference, clearance) = (over_nought("mu")?, over_nought("interference")?, over_nought("clearance")?);
    let conductance = over_nought("conductance")?;
    let at = over_nought("at")?;
    if at.is_some() && conductance.is_none() {
        return Err(Refusal { line, col, what: What::AtWithoutConductance { contact: id.0 } });
    }
    if slides && mu.is_some() {
        return Err(Refusal { line, col: id.1, what: What::SlidesWithFriction { contact: id.0 } });
    }
    if interference.is_some() && clearance.is_some() {
        return Err(Refusal { line, col: id.1, what: What::ContactFit { contact: id.0 } });
    }
    f.done()?;
    let id = st.declare(id, line, Kind::Analysis, None)?;
    Ok(Stmt::Contact { id, study, of, slides, mu, interference, clearance, conductance, at })
}

// ---- FEA-CONDUCTION (SR1736): what is known of the heat at one face ----

/// `heat <id> study= face= <held= | power= | film= air=> [step=]` past its id: one kind (`HeatKeys`), a film over zero; refused in words
/// where the study cannot take it (a kind, a temperature load). HEAT-REST (SR1797): `face=rest`, a film's alone.
pub(super) fn heat(id: (String, u32), mut f: Fields, st: &mut State) -> Result<Stmt, Refusal> {
    let line = f.line;
    let study = f.target(st, "study", Kind::Study)?;
    let refuse = |what| Err(Refusal { line, col: id.1, what });
    if let Some(kind) = st.kinds.get(&study) {
        return refuse(What::HeatOnKind { study, kind: kind.to_string() });
    }
    if let Some(load) = st.warmed.get(&study).cloned() {
        return refuse(What::HeatAndTemperature { study, load });
    }
    let found: Vec<String> = f.items.iter().filter(|it| crate::HEAT_KEYS.contains(&it.key.as_str())).map(|it| it.key.clone()).collect();
    let [key] = &found[..] else { return refuse(What::HeatKeys { heat: id.0.clone(), found }) };
    let kind = match key.as_str() {
        "held" => HeatKind::Held(f.f64("held")?),
        "power" => HeatKind::Power(f.f64("power")?),
        _ => {
            let v = f.req("film")?;
            let film = num(&v, "film", line)?;
            if !(film > 0.0) {
                return Err(bad(&v, "film", line));
            }
            HeatKind::Film { film, air: f.f64("air")? }
        }
    };
    let on = f.req("face")?;
    let face = match &on.val {
        Val::Word(w) if w == crate::REST => {
            if !matches!(kind, HeatKind::Film { .. }) {
                return Err(Refusal { line, col: on.col, what: What::HeatRest { heat: id.0 } });
            }
            crate::REST.to_string()
        }
        _ => face_word(&on, "face", line, st)?,
    };
    // FEA-BOLT-HEAT (SR1905)
    let step = step(&mut f, line)?;
    if let Some((n, col)) = step {
        let other = *st.heat_steps.entry(study.clone()).or_insert(n);
        if other != n {
            return Err(Refusal { line, col, what: What::HeatSteps { heat: id.0, step: n, other } });
        }
    }
    f.done()?;
    let id = st.declare(id, line, Kind::Analysis, None)?;
    st.heated.push(study.clone());
    if let Some((_, col)) = step {
        st.in_order(&study, &id, false, true, line, col);
    }
    Ok(Stmt::Heat { id, study, kind, face, step: step.map(|s| s.0) })
}
