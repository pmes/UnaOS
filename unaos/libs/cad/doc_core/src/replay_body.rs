//! EDIT-SIDE-BRANCH (LEDGER SR1654): the body table of a replay and the steps that change a body (combine, boolean,
//! pattern, mirror, hole), moved out of replay.rs under the file cap, with the two refusals that keep a statement from
//! doing nothing in silence: an edit typed on a body as it was ([`foothold`]) and a combine that changes nothing
//! ([`NoEffect`]).

use super::*;

/// A body under replay: `Err(w)` is held by the failed statement `w` (its dependants fail `Upstream(w)`). `past`: every
/// statement it stood at before `at` (a boolean's result carries both its bodies').
pub(super) struct Body {
    pub(super) id: String,
    pub(super) at: String,
    pub(super) brep: Result<Brep, String>,
    past: Vec<String>,
}

impl Body {
    pub(super) fn new(id: &str, brep: Result<Brep, String>) -> Body {
        Body { id: id.to_string(), at: id.to_string(), brep, past: Vec::new() }
    }
    /// The body stands at statement `id` from here on.
    fn step(&mut self, id: &str, brep: Brep) {
        self.past.push(core::mem::replace(&mut self.at, id.to_string()));
        self.brep = Ok(brep);
    }
}

/// The body is held by the failed statement `id` (a held body stays held by the first).
pub(super) fn hold(b: &mut Body, id: &str) {
    if b.brep.is_ok() {
        b.past.push(core::mem::replace(&mut b.at, id.to_string()));
        b.brep = Err(id.to_string());
    }
}

/// The id and `on` of an edit (a fillet, a chamfer, a shell), under a [`Stmt::Referenced`]; None for any other statement.
pub(super) fn edit_of(s: &Stmt) -> Option<(&String, &String)> {
    match s {
        Stmt::Fillet { id, on, .. } | Stmt::Chamfer { id, on, .. } | Stmt::Shell { id, on, .. } => Some((id, on)),
        Stmt::Referenced { edit, .. } => edit_of(edit),
        _ => None,
    }
}

/// Whether an edit on `on` has a body to stand in: the body whose standing statement is `on`. A body that has gone on from
/// `on` refuses it ([`Fault::EditPast`], naming where the body stands now); one held by a failed statement is waited on.
/// Err carries the body's index. Ok too when no body ever stood at `on` (it did not replay: [`edit_step`] says so).
pub(super) fn foothold(bodies: &[Body], on: &str) -> Result<(), (usize, Fault)> {
    let Some(k) = bodies.iter().position(|b| b.at == on || b.past.iter().any(|p| p == on)) else { return Ok(()) };
    match &bodies[k].brep {
        Err(w) => Err((k, Fault::Upstream(w.clone()))),
        Ok(_) if bodies[k].at == on => Ok(()),
        Ok(_) => Err((k, Fault::EditPast { on: on.to_string(), now: bodies[k].at.clone() })),
    }
}

/// [`Fault::EditPast`] as a sentence.
pub(crate) fn settle_words(on: &str, now: &str) -> String {
    alloc::format!("on={on} is the body as it was before {now}, so this edit would be left out; write on={now}")
}

/// EDIT-SIDE-BRANCH (SR1654): a statement that leaves the body `body` exactly as it was, said as a sentence.
#[derive(Clone, Debug, PartialEq)]
pub struct NoEffect {
    pub op: brep_core::Op,
    pub body: String,
}

impl core::fmt::Display for NoEffect {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let b = &self.body;
        match self.op {
            brep_core::Op::Union => write!(f, "it adds nothing to {b}: all of the added shape is already inside {b}"),
            brep_core::Op::Difference => write!(f, "it takes nothing off {b}: the shape taken away does not reach into {b}"),
            brep_core::Op::Intersection => write!(f, "it takes nothing off {b}: all of {b} lies inside the other shape"),
        }
    }
}

/// The settled result `res` of `op`, refused as [`NoEffect`] on `body` when it is `was`, operand `other` having no part in it.
fn effect(res: Brep, was: &Brep, other: u8, op: brep_core::Op, body: &str) -> Result<Brep, Fault> {
    if brep_core::unchanged(was, &res, other) { Err(Fault::NoEffect(NoEffect { op, body: body.to_string() })) } else { Ok(res) }
}

/// brep_core's boolean by `op`, settled into ONE body: brep_core's refusal passed through by its own name as `Brep`
/// (never renamed or wrapped: SR1337's names, e.g. `boolean::SLIVER`, say what to do themselves; VUGFLUSHFOLD SR1344),
/// no solid `EmptyBody`, several `MultipleSolids`.
fn settle(a: &Brep, b: &Brep, op: brep_core::Op, tol: Tol) -> Result<Brep, Fault> {
    let got = match op {
        brep_core::Op::Union => brep_core::union(a, b, tol),
        brep_core::Op::Difference => brep_core::difference(a, b, tol),
        brep_core::Op::Intersection => brep_core::intersection(a, b, tol),
    };
    match got {
        Err(e) => Err(Fault::Brep(e)),
        Ok(r) if r.solids.is_empty() => Err(Fault::EmptyBody),
        Ok(r) if r.solids.len() > 1 => Err(Fault::MultipleSolids { solids: r.solids.len() }),
        Ok(r) => Ok(r),
    }
}

/// The live solid of body `name`, or the id it waits on (absent: its opener, which never regenerated; held: the
/// statement that held it).
fn live(bodies: &[Body], name: &str) -> Result<(usize, Brep), String> {
    match bodies.iter().position(|b| b.id == name) {
        None => Err(name.to_string()),
        Some(k) => match &bodies[k].brep {
            Ok(b) => Ok((k, b.clone())),
            Err(w) => Err(w.clone()),
        },
    }
}

/// `Combined`: the feature's solid (THE `sweep`) combined into its body; success stands the statement in the body and
/// pushes its solid (the combined body, which an Op or edit `on=` it reads); any failure holds the body.
pub(super) fn combine(
    r: &mut Replay,
    built: &mut BTreeSet<String>,
    bodies: &mut [Body],
    (feature, op, into): (&Stmt, brep_core::Op, &String),
    line: u32,
    build: impl Fn(&Stmt) -> Result<Brep, Fault>,
    tol: Tol,
) {
    let id = feature.id().unwrap_or("").to_string();
    let (k, base) = match live(bodies, into) {
        Ok(kb) => kb,
        Err(w) => return fail(r, line, &id, Fault::Upstream(w)),
    };
    let got = build(feature).and_then(|tool| settle(&base, &tool, op, tol)).and_then(|b| effect(b, &base, 1, op, into));
    match got {
        Ok(res) => {
            bodies[k].step(&id, res.clone());
            built.insert(id.clone());
            r.solids.push(SolidOut { id, brep: res });
        }
        Err(f) => {
            bodies[k].brep = Err(id.clone());
            fail(r, line, &id, f);
        }
    }
}

/// `Boolean`: `a` combined with `b`; the result takes `a`'s place under the boolean's id, `b` leaves the table (held
/// under the boolean's id on any failure).
pub(super) fn boolean(
    r: &mut Replay,
    built: &mut BTreeSet<String>,
    bodies: &mut Vec<Body>,
    (id, op, a, b): (&String, brep_core::Op, &String, &String),
    line: u32,
    tol: Tol,
) {
    let got = match (live(bodies, a), live(bodies, b)) {
        (Err(w), _) | (_, Err(w)) => Err(Fault::Upstream(w)),
        (Ok((_, ba)), Ok((_, bb))) => settle(&ba, &bb, op, tol).and_then(|x| effect(x, &ba, 1, op, a)).and_then(|x| effect(x, &bb, 0, op, b)),
    };
    let brep = match got {
        Ok(res) => {
            built.insert(id.clone());
            r.solids.push(SolidOut { id: id.clone(), brep: res.clone() });
            Ok(res)
        }
        Err(f) => {
            fail(r, line, id, f);
            Err(id.clone())
        }
    };
    let mut body = Body::new(id, brep);
    for x in bodies.iter().filter(|x| x.id == *a || x.id == *b) {
        body.past.extend(x.past.iter().chain([&x.at]).cloned());
    }
    match bodies.iter().position(|x| x.id == *a) {
        Some(ka) => bodies[ka] = body,
        None => bodies.push(body),
    }
    bodies.retain(|x| x.id != *b);
}

/// After `edit_step`: the live body whose standing statement is the edit's `on` takes the edit's solid and stands at
/// the edit, or is held by it when the edit failed (a held body stays held).
pub(super) fn stand(bodies: &mut [Body], s: &Stmt, built: &BTreeSet<String>, r: &Replay) {
    let Some((id, on)) = edit_of(s) else { return };
    for b in bodies.iter_mut().filter(|b| b.at == *on && b.brep.is_ok()) {
        match (built.contains(id), r.solids.last()) {
            (true, Some(o)) if o.id == *id => b.step(id, o.brep.clone()),
            _ => hold(b, id),
        }
    }
}

// ---- VUGPATTERN (SR1351): a pattern and a mirror replay onto the body table ----

/// `Pattern`: the combining feature `of` (the statement `feature`; a Doc built in code may hold another: `NotSweep`) must
/// have replayed (else `Upstream(of)`), its body be live (else `Upstream`); its tool is rebuilt by THE `sweep` and
/// brep_core's `pattern` combines instances 1 .. count into the body with the feature's op (instance 0 is the feature
/// itself, already in it). Success stands the pattern in the body and pushes its solid; a refusal holds the body and is
/// the failure, by name: `Instance { k, Brep(e) | EmptyBody | MultipleSolids | Missed }`, `FullTurn { max }`, a bad
/// layout as `Brep(e)`.
pub(super) fn pattern_step(
    r: &mut Replay,
    built: &mut BTreeSet<String>,
    bodies: &mut [Body],
    (id, feature, of, kind, count): (&String, Option<&Stmt>, &String, &crate::PatternKind, u32),
    line: u32,
    build: impl Fn(&Stmt) -> Result<Brep, Fault>,
    holes: &crate::hole::Holes,
    tol: Tol,
) {
    let (feature, op, into) = match feature {
        Some(Stmt::Combined { feature, op, into }) => (&**feature, *op, into),
        Some(h @ Stmt::Hole { on, .. }) => (h, brep_core::Op::Difference, on), // VUG-HOLE-FEATURE (SR1560)
        _ => return fail(r, line, id, Fault::NotSweep),
    };
    if !built.contains(of) {
        return fail(r, line, id, Fault::Upstream(of.clone()));
    }
    let (k, base) = match live(bodies, into) {
        Ok(kb) => kb,
        Err(w) => return fail(r, line, id, Fault::Upstream(w)),
    };
    let again = holes.get(of).map(|h| h.cutter(&base, crate::hole::travel(kind, count), tol));
    let tool = match again.unwrap_or_else(|| build(feature)) {
        Ok(t) => t,
        Err(f) => return fail(r, line, id, f),
    };
    let layout = match kind {
        crate::PatternKind::Linear { dir, spacing, rows: None } => brep_core::Layout::Linear { dir: bv3(*dir), spacing: *spacing, count },
        crate::PatternKind::Linear { dir, spacing, rows: Some(r) } => {
            brep_core::Layout::Grid { dir: bv3(*dir), spacing: *spacing, count, dir2: bv3(r.dir), spacing2: r.spacing, count2: r.count } // PATTERN-GRID (SR1630)
        }
        crate::PatternKind::Circular { axis_o, axis_d, angle } => brep_core::Layout::Circular {
            axis_o: bv3(*axis_o),
            axis_d: bv3(*axis_d),
            step: angle.map_or(brep_core::Step::Full, brep_core::Step::Angle),
            count,
        },
    };
    match brep_core::pattern(&base, &tool, op, &layout, 1, tol) {
        Ok(p) => {
            bodies[k].step(id, p.brep.clone());
            built.insert(id.clone());
            r.solids.push(SolidOut { id: id.clone(), brep: p.brep });
        }
        Err(e) => {
            bodies[k].brep = Err(id.clone());
            use brep_core::{InstanceFault as I, PatternRefusal as P};
            let f = match e {
                P::Layout(b) => Fault::Brep(b),
                P::FullTurn { max } => Fault::FullTurn { max },
                P::Instance { k, why } => {
                    let inner = match why {
                        I::Boolean(b) => Fault::Brep(b),
                        I::Empty => Fault::EmptyBody,
                        I::Split { solids } => Fault::MultipleSolids { solids: solids as usize },
                        I::Missed => Fault::Missed,
                    };
                    Fault::Instance { k, fault: alloc::boxed::Box::new(inner) }
                }
            };
            fail(r, line, id, f);
        }
    }
}

/// `Mirror`: the body `of` live (else `Upstream`), reflected by `Brep::mirrored` in the plane through `plane_o` normal to
/// `plane_n` (a zero normal: `Brep(Degenerate)`); `join` settles the union into the body and stands there (held on any
/// failure), else the reflection opens a new body named `id` after the others (absent on a failure, like an extrude's).
pub(super) fn mirror_step(
    r: &mut Replay,
    built: &mut BTreeSet<String>,
    bodies: &mut Vec<Body>,
    (id, of, plane_o, plane_n, join): (&String, &String, [f64; 3], [f64; 3], bool),
    line: u32,
    tol: Tol,
) {
    let (k, base) = match live(bodies, of) {
        Ok(kb) => kb,
        Err(w) => return fail(r, line, id, Fault::Upstream(w)),
    };
    let got = brep_core::Plane::from_point_normal(bv3(plane_o), bv3(plane_n))
        .map_err(|d| Fault::Brep(brep_core::Refusal::Degenerate(d)))
        .and_then(|p| base.mirrored(&p).map_err(Fault::Brep));
    let got = if join { got.and_then(|m| settle(&base, &m, brep_core::Op::Union, tol)).and_then(|x| effect(x, &base, 1, brep_core::Op::Union, of)) } else { got };
    match got {
        Ok(res) => {
            built.insert(id.clone());
            r.solids.push(SolidOut { id: id.clone(), brep: res.clone() });
            if join {
                bodies[k].step(id, res);
            } else {
                bodies.push(Body::new(id, Ok(res)));
            }
        }
        Err(f) => {
            if join {
                bodies[k].brep = Err(id.clone());
            }
            fail(r, line, id, f);
        }
    }
}

// ---- VUG-HOLE-FEATURE (SR1560): a hole replays onto its body ----

/// The hole statement: its body live (else `Upstream`), its face word resolved on the body as it stands here by the study's
/// road ([`study_face`]), then ONE cutter subtracted by [`settle`] (hole.rs). Success stands the hole in the body; a refusal
/// holds the body, like any combining feature's.
#[allow(clippy::too_many_arguments)]
pub(super) fn hole_step(
    r: &mut Replay,
    built: &mut BTreeSet<String>,
    bodies: &mut [Body],
    holes: &mut crate::hole::Holes,
    (id, on, face, hole): (&String, &String, &String, &crate::hole::Hole),
    (doc, at): (&Doc, usize),
    tol: Tol,
    ids: &Ids,
) {
    let line = doc.line(at);
    let (k, base) = match live(bodies, on) {
        Ok(kb) => kb,
        Err(w) => return fail(r, line, id, Fault::Upstream(w)),
    };
    let made = study_face(&base, face, at, ids, tol)
        .and_then(|rf| base.resolve_face(&rf).map_err(|_| Fault::BadFaceWord { name: unbracket(face), what: "no face" }))
        .and_then(|f| crate::hole::place(&base, f, &unbracket(face), crate::hole::opening_sketch(doc, on), hole, at, tol))
        .and_then(|p| {
            let cutter = p.cutter(&base, 0.0, tol)?;
            let res = settle(&base, &cutter, brep_core::Op::Difference, tol).map_err(|f| p.cut_fault(f))?;
            p.opened(&res)?;
            Ok((p, res))
        });
    match made {
        Ok((p, res)) => {
            holes.insert(id.clone(), p);
            bodies[k].step(id, res.clone());
            built.insert(id.clone());
            r.solids.push(SolidOut { id: id.clone(), brep: res });
        }
        Err(f) => {
            bodies[k].brep = Err(id.clone());
            fail(r, line, id, f);
        }
    }
}
