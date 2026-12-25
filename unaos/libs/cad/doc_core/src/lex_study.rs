//! The study statements of the reader, moved whole from lex.rs (SR2025, a pure move under the file cap).
//! `study`, `support` and `load`; `contact` and `heat` are lex_words.rs's.

use super::*;

/// VUGSTUDY (SR1370): `study <id> of=<body> h=`, its kind, its cycle and its time.
pub(super) fn study(id: (String, u32), mut f: Fields, st: &mut State) -> Result<Stmt, Refusal> {
    let line = f.line;
    let ov = f.req("of")?;
    let of = st.body(&ov, "of", line)?;
    if !st.materials.contains_key(&of) {
        let near = st.near_materials(&of);
        return Err(Refusal { line, col: ov.col, what: What::NoMaterial { study: id.0, body: of, near } });
    }
    let h = f.f64("h")?;
    let opt_int = |f: &mut Fields, k: &'static str| -> Result<Option<u64>, Refusal> {
        match f.opt(k) {
            None => Ok(None),
            Some(v) => Ok(Some(int(&v, k, line, f.lin)?)),
        }
    };
    let elements = opt_int(&mut f, "elements")?;
    let budget = opt_int(&mut f, "budget")?;
    let quarter = match f.opt("quarter") {
        None => None,
        Some(v) => Some(int_max(&v, "quarter", line, u32::MAX as u64, f.lin)? as u32),
    };
    // FEA-KINDS (SR1494): kind= and modes=.
    let kind = match f.opt("kind") {
        None => None,
        Some(kv) => match &kv.val {
            Val::Word(w) if w == "modal" => Some(crate::StudyKind::Modal),
            Val::Word(w) if w == "buckling" => Some(crate::StudyKind::Buckling),
            _ => return Err(bad(&kv, "kind", line)),
        },
    };
    let modes = match f.opt("modes") {
        None => None,
        Some(mv) => {
            let n = int(&mv, "modes", line, f.lin)?;
            if kind.is_none() {
                return Err(Refusal { line, col: mv.col, what: What::ModesOnStatic { study: id.0.clone() } });
            }
            if n == 0 || n > fea_core::kinds::MODES_MAX as u64 {
                return Err(Refusal { line, col: mv.col, what: What::Modes { study: id.0.clone(), asked: n } });
            }
            Some(n as u32)
        }
    };
    // FEA-FATIGUE (SR1732)
    let cycle = match f.opt("cycle") {
        None => None,
        Some(cv) => {
            let Some(c) = (if let Val::Word(w) = &cv.val { fea_core::Cycle::of(w) } else { None }) else { return Err(bad(&cv, "cycle", line)) };
            if let Some(k) = kind {
                return Err(Refusal { line, col: cv.col, what: What::CycleOnKind { study: id.0.clone(), kind: k.word().into() } });
            }
            Some(c)
        }
    };
    // FEA-WARMING (SR1800)
    let until = {
        use fea_core::heat::warming::Until;
        let (time, reach) = (f.opt("time"), f.opt("reach"));
        if let (Some(_), Some(v)) = (&time, &reach) {
            return Err(Refusal { line, col: v.col, what: What::TimeAndReach { study: id.0.clone() } });
        }
        let until = match (&time, &reach) {
            (Some(v), _) => Some((v, "time", Until::Time(num(v, "time", line)?), true)),
            (_, Some(v)) => Some((v, "reach", Until::Reach(num(v, "reach", line)?), false)),
            _ => None,
        };
        match until {
            None => None,
            Some((v, key, until, over)) => {
                if !matches!(until, Until::Time(x) | Until::Reach(x) if x.is_finite() && x != 0.0 && (x > 0.0 || !over)) {
                    return Err(bad(v, key, line));
                }
                let with = if cycle.is_some() { Some("cycle=".to_string()) } else { kind.map(|k| alloc::format!("kind={}", k.word())) };
                if let Some(with) = with {
                    return Err(Refusal { line, col: v.col, what: What::TimeOnOther { study: id.0.clone(), with } });
                }
                Some(until)
            }
        }
    };
    f.done()?;
    let id = st.declare(id, line, Kind::Study, None)?;
    if cycle.is_some() {
        st.cycled.push(id.clone());
    }
    if let Some(k) = kind {
        st.kinds.insert(id.clone(), k.word());
    }
    Ok(Stmt::Study { id, of, h, elements, budget, quarter, kind, modes, cycle, until })
}

/// VUGSTUDY (SR1370): `support <id> study= kind= face=`.
pub(super) fn support(id: (String, u32), mut f: Fields, st: &mut State) -> Result<Stmt, Refusal> {
    let line = f.line;
    let study = f.target(st, "study", Kind::Study)?;
    let kv = f.req("kind")?;
    let Val::Word(k) = &kv.val else { return Err(bad(&kv, "kind", line)) };
    let kind = match k.as_str() {
        "fixed" => SupportKind::Fixed,
        "roller" => SupportKind::Roller,
        "cylinder" => SupportKind::Cylinder { radial: f.pick("radial", &YESNO)?, axial: f.pick("axial", &YESNO)?, tangential: f.pick("tangential", &YESNO)? },
        "moved" => SupportKind::Moved { by: f.nums::<3>("by")? },
        "cylinder-moved" => SupportKind::CylinderMoved { radial: f.pick("radial", &YESNO)?, tangential: f.pick("tangential", &YESNO)?, by: f.nums::<3>("by")? },
        "point" => SupportKind::Point { at: f.nums::<3>("at")?, axes: axes(&f.req("axes")?, line)? },
        "point-moved" => SupportKind::PointMoved { at: f.nums::<3>("at")?, axes: axes(&f.req("axes")?, line)?, by: f.nums::<3>("by")? },
        _ => return Err(bad(&kv, "kind", line)),
    };
    let face = if kind.on_face() { Some(face_word(&f.req("face")?, "face", line, st)?) } else { None };
    // MOVED-STANDS (SR1799)
    let stands = match f.opt("swing") {
        None => false,
        Some(v) if matches!(&v.val, Val::Word(w) if w == "no") => {
            let refuse = |what| Err(Refusal { line, col: v.col, what });
            if !kind.moves() {
                return refuse(What::SwingOnFixed { support: id.0 });
            }
            if !st.cycled.contains(&study) {
                return refuse(What::SwingOnStillSupport { study, support: id.0 });
            }
            true
        }
        Some(v) => return Err(bad(&v, "swing", line)),
    };
    let step = words::step(&mut f, line)?;
    if let (Some((_, col)), false) = (step, kind.moves()) {
        return Err(Refusal { line, col, what: What::StepOnFixed { support: id.0 } });
    }
    f.done()?;
    let col = id.1;
    let id = st.declare(id, line, Kind::Analysis, None)?;
    st.in_order(&study, &id, stands, step.is_some(), line, col);
    Ok(Stmt::Support { id, study, kind, face, stands, step: step.map(|x| x.0) })
}

/// VUGSTUDY (SR1370): `load <id> study=` and one of its kinds.
pub(super) fn load(id: (String, u32), mut f: Fields, st: &mut State) -> Result<Stmt, Refusal> {
    let (line, vcol) = (f.line, f.vcol);
    let study = f.target(st, "study", Kind::Study)?;
    let found: Vec<String> = f.items.iter().filter(|it| LOAD_KEYS.contains(&it.key.as_str())).map(|it| it.key.clone()).collect();
    if found.len() != 1 {
        return Err(Refusal { line, col: vcol, what: What::LoadKind { load: id.0, found } });
    }
    let kind = match found[0].as_str() {
        "force" => LoadKind::Force(f.nums::<3>("force")?),
        "pressure" => LoadKind::Pressure(f.f64("pressure")?),
        "bearing" => LoadKind::Bearing(f.nums::<3>("bearing")?),
        "remote" => LoadKind::Remote { force: f.nums::<3>("remote")?, at: f.nums::<3>("at")? },
        "moment" => LoadKind::Moment(f.nums::<3>("moment")?),
        "temperature" => {
            if st.heated.contains(&study) {
                return Err(Refusal { line, col: vcol, what: What::HeatAndTemperature { study, load: id.0 } });
            }
            st.warmed.insert(study.clone(), id.0.clone());
            LoadKind::Temperature(f.f64("temperature")?)
        }
        "preload" => words::preload(&mut f, line)?,
        _ => LoadKind::Gravity(f.nums::<3>("gravity")?),
    };
    let face = match kind {
        LoadKind::Gravity(_) | LoadKind::Temperature(_) => None,
        _ => Some(face_word(&f.req("face")?, "face", line, st)?),
    };
    let stands = match f.opt("swing") {
        None => false,
        Some(v) if matches!(&v.val, Val::Word(w) if w == "no") => {
            if !st.cycled.contains(&study) {
                return Err(Refusal { line, col: v.col, what: What::SwingOnStill { study, load: id.0 } });
            }
            true
        }
        Some(v) => return Err(bad(&v, "swing", line)),
    };
    let step = words::step(&mut f, line)?;
    f.done()?;
    let col = id.1;
    let id = st.declare(id, line, Kind::Analysis, None)?;
    st.in_order(&study, &id, stands, step.is_some() || matches!(kind, LoadKind::Preload { .. }), line, col);
    Ok(Stmt::Load { id, study, kind, face, stands, step: step.map(|x| x.0) })
}
