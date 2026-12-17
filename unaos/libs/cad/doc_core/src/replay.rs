// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! Replay: the document through the cores. sketch_core solves each sketch, brep_core builds each feature's solid,
//! make_core generates the Program. Nothing is dropped: a statement that fails to regenerate is reported by its line
//! ([`Failure`]) and whatever depends on it fails as `Upstream`, naming the statement it waited on.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use brep_core::{Brep, Frame};
use make_core::{Machine, Move, Program};
use sketch_core::{BadRef, Constraint, ConstraintId, EntityId, PointRef, Sketch, Solved};

use crate::{Cons, Doc, PRef, Stmt, Tol};
use crate::Refusal; // VUGDOCPARAM (SR1334)

/// A solved sketch, by its statement id.
#[derive(Clone, Debug)]
pub struct SketchOut {
    pub id: String,
    pub sketch: Sketch,
    pub solved: Solved,
}

/// A feature's solid, by its statement id.
#[derive(Clone, Debug)]
pub struct SolidOut {
    pub id: String,
    pub brep: Brep,
}

/// Why a statement did not regenerate. VUGFACEJOURNALFAULTFIXREF (SR590): `Debug` is written by hand at the tail (the
/// pre-SR590 words, the candidates left out).
#[derive(Clone, PartialEq)]
pub enum Fault {
    /// sketch_core refused the reference as the wrong kind of entity (`Constraint::check` / `Sketch::add_*`): the
    /// text id it named and the kind its slot wanted (VUGFACEJOURNALFAULTFIXREF, SR590).
    BadRef { id: String, kind: RefKind },
    /// sketch_core names this constraint among those that cannot all hold.
    Conflicting,
    /// The sketch's solve did not converge.
    Diverged,
    /// No profile of the solved sketch has the `outer` entity in its outer loop; `loops` names one entity of each closed
    /// profile's outer loop (VUGFACEJOURNALFAULTFIXREF, SR590).
    NoProfile { loops: Vec<String> },
    /// It depends on a statement that failed (that statement's id).
    Upstream(String),
    Brep(brep_core::Refusal),
    Make(make_core::Refusal),
    /// An Op in a document with no machine.
    NoMachine,
    // VUGFACEFILLET (SR511): an edge name of a fillet / chamfer that does not resolve on the replayed solid.
    /// No edge of the `on` solid carries this name (its four words): the reference no longer resolves. `edges`: the
    /// solid's names that resolve to one edge (VUGFACEJOURNALFAULTFIXREF, SR590).
    NoSuchEdge { name: String, edges: Vec<String> },
    /// More than one edge of the `on` solid carries this name (its four words); `edges` as for `NoSuchEdge`.
    /// VUGDOCNAMES (SR1339): `count` how many edges it names (index form: `Brep::edges_named`'s; source form:
    /// `Brep::resolve_edge`'s); for a source word `name` and `edges` are source words without their outer brackets.
    AmbiguousEdge { name: String, edges: Vec<String>, count: u32 },
    // VUGDOCBOOL (SR1332): a combine or boolean whose result is no one body.
    /// The result holds no solid (a cut that removes everything).
    EmptyBody,
    /// The result is this many solids (a cut that splits the body, a union of disjoint bodies): refused, a body is
    /// one solid named by one statement (keeping the pieces is VUG-DOC-BOOL-SPLIT, owed).
    MultipleSolids { solids: usize },
    /// A `Combined` whose feature is not an extrude / revolve (only a Doc built in code can hold one).
    NotSweep,
    // VUGFLUSHFOLD (SR1344): `Flush` (brep_core's coincident-face refusal with a hint) retired: SR1337 settles
    // coincident faces, so every boolean refusal is brep_core's own, carried as `Brep` by its own name.
    // VUGDOCNAMES (SR1339): brep_core's `NameRefusal`s on an edge word, by name; `name` the word without its outer
    // brackets.
    /// A source the word names is on no face of the `on` solid (brep_core `SourceGone`): `source` that source's word
    /// in the document's ids (outer brackets off, e.g. `swept extrude l3`), `entity` the sketch entity id it names, as
    /// written (the entity was deleted, misspelt, or no longer in the profile).
    SourceGone { name: String, source: String, entity: Option<String> },
    /// The word names another kind of entity (a face or a vertex in `edges=`).
    WrongKind { name: String, want: brep_core::RefKind, got: brep_core::RefKind },
    /// The walk around a vertex the word needs does not close.
    NotManifold { name: String, vertex: brep_core::Id },
    /// A stored word that does not read (only a Doc built in code can hold one): brep_core's named reason.
    BadEdgeWord { name: String, what: &'static str },
    // VUGPATTERN (SR1351): a pattern's instance and a circular step that reaches a full turn.
    /// Instance `k` of a pattern did not combine: `fault` is `Brep(e)` (brep_core's own words: two instances that touch
    /// are Contact "tangent faces", through cutters that overlap Unsupported "partial cut across a curved face"),
    /// `EmptyBody`, `MultipleSolids` or `Missed`.
    Instance { k: u32, fault: alloc::boxed::Box<Fault> },
    /// The instance changed nothing (no face of it is in the body: a hole off the part, a boss inside it); only inside
    /// `Instance`. Refused, never skipped: the count would draw short.
    Missed,
    /// A circular pattern's step whose instances would reach a full turn: the largest count that fits.
    FullTurn { max: u32 },
    // VUGSTUDY (SR1370): a study's material and its face words, by name (the edge words' shape, so the face's fix card
    // reads them the same way).
    /// material_core's refusal of a `material` statement's `lib=` (`UnknownMaterial`), passed through by its own name.
    Material(material_core::MaterialError),
    /// No face of the study's body is where the face word says (brep_core `NoSuch`): `name` the word without its outer
    /// brackets, `faces` the body's face words that resolve to one face (the fix card's choices: a face's source word,
    /// else a split piece's piece word, VUGSTUDYLIFT SR1387). VUGSTUDYLIFT (SR1387): `unsplit` is set for a piece word
    /// whose source is ONE face again (the split it was written for is gone): that face's word.
    NoSuchFace { name: String, faces: Vec<String>, unsplit: Option<String> },
    /// The face word names `count` faces of the body (a face a boolean split, or an index word two faces of the body's
    /// own lineage carry); `faces` as for `NoSuchFace`. VUGSTUDYLIFT (SR1387): `choices` are the `count` faces it names,
    /// each with its own word (a piece word for a split piece) and a hint a person can tell them apart by.
    AmbiguousFace { name: String, faces: Vec<String>, count: u32, choices: Vec<FaceChoice> },
    /// A stored face word that does not read (only a Doc built in code can hold one): brep_core's named reason.
    BadFaceWord { name: String, what: &'static str },
}

/// VUGSTUDYLIFT (SR1387): one face an ambiguous face word names, as a fix card offers it: its word (outer brackets
/// off; None when no word tells it apart: two pieces of one source touching the same faces), its area in mm^2 (the
/// tessellation's at 0.01 mm chord, exact on a planar face with straight edges), and the words (outer brackets off) of
/// the faces it shares an edge with that the other choices do not (what tells it apart where a person looks).
#[derive(Clone, Debug, PartialEq)]
pub struct FaceChoice {
    pub word: Option<String>,
    pub area: f64,
    pub touches: Vec<String>,
}

/// VUGDOCBOOL (SR1332): a live body after replay — `id` the statement that opened it (an extrude / revolve with
/// `as=new`, or a boolean), `at` the statement standing in it now (the last combine or edit), `brep` its solid.
#[derive(Clone, Debug)]
pub struct BodyOut {
    pub id: String,
    pub at: String,
    pub brep: Brep,
}

/// A body under replay: `Err(w)` is held by the failed statement `w` (its dependants fail `Upstream(w)`).
struct Body {
    id: String,
    at: String,
    brep: Result<Brep, String>,
}

/// A failing statement: its line, its id (empty for none) and why.
#[derive(Clone, Debug, PartialEq)]
pub struct Failure {
    pub line: u32,
    pub id: String,
    pub fault: Fault,
}

/// What replay regenerated, and every statement that did not (sorted by line).
#[derive(Clone, Debug, Default)]
pub struct Replay {
    pub sketches: Vec<SketchOut>,
    pub solids: Vec<SolidOut>,
    /// Some only when the document has a machine, at least one Op, and EVERY Op generated (a Program missing an Op is
    /// not the design's Make; the failures name each).
    pub program: Option<Program>,
    pub failures: Vec<Failure>,
    /// VUGDOCBOOL (SR1332): the bodies whose every step regenerated, in the order they opened (a boolean's result in
    /// its `a` body's place): what a face draws. A held body is absent; its failing statement is in `failures`.
    pub bodies: Vec<BodyOut>,
    /// VUGDOCPARAM (SR1334): every `param` in document order with its value (the parameter row a face draws).
    pub params: Vec<ParamOut>,
    /// VUGSTUDY (SR1370): every study whose body, material and EVERY support and load naming it replayed, in document
    /// order (like `program`: a study missing a support is not the design's test; each failing statement is in
    /// `failures` at its own line). What `solve_study` takes.
    pub studies: Vec<StudyOut>,
}

/// VUGSTUDY (SR1370): a support or load statement of a study: its id, its line and its face word as written (None for
/// gravity and the point supports).
#[derive(Clone, Debug, PartialEq)]
pub struct StudyItem {
    pub id: String,
    pub line: u32,
    pub face: Option<String>,
}

/// VUGSTUDY (SR1370): the one sweep a body still is (its opening extrude / revolve, nothing combined or edited since),
/// with the profile restamped to the document's entity ids, so volmesh_core's swept road replays exactly the body.
#[derive(Clone, Debug)]
pub enum StudySweep {
    Extrude { profile: sketch_core::Profile, frame: Frame, dir: brep_core::Vec3, length: f64 },
    Revolve { profile: sketch_core::Profile, frame: Frame, axis_o: brep_core::Vec2, axis_d: brep_core::Vec2, angle: f64 },
}

/// VUGSTUDY (SR1370): a replayed study, typed: everything `solve_study` needs and nothing it must look up again.
#[derive(Clone, Debug)]
pub struct StudyOut {
    pub id: String,
    pub line: u32,
    /// The body (its opening statement's id) and its final solid.
    pub of: String,
    pub body: Brep,
    /// The body's one sweep when it still is one (the swept road), else None (the general road).
    pub sweep: Option<StudySweep>,
    /// The `material` statement, its library id and the entry.
    pub material_id: String,
    pub lib: String,
    pub material: material_core::Material,
    pub h: f64,
    /// The document's optional caps (the caller's limits apply as well; the smaller wins).
    pub elements: Option<u64>,
    pub budget: Option<u64>,
    pub quarter: Option<u32>,
    /// FEA-KINDS (SR1494): what the study computes (`kind=` / `modes=`; Static when absent).
    pub kind: fea_core::Kind,
    /// Each support and load in document order with the statement it came from; every face named by its durable word.
    pub supports: Vec<(StudyItem, fea_core::Support)>,
    pub loads: Vec<(StudyItem, fea_core::Load)>,
    /// The document's entity ids by the index of the statement that declared each (the `EntityId` a swept face's source
    /// carries): how a refusal naming a sketch entity says it as written.
    pub entities: BTreeMap<u32, String>,
}

/// VUGDOCPARAM (SR1334): one evaluated parameter — its id, its value, its line, and whether a [`replay_with`]
/// override set it.
#[derive(Clone, Debug, PartialEq)]
pub struct ParamOut {
    pub id: String,
    pub value: f64,
    pub line: u32,
    pub overridden: bool,
}

/// VUGDOCPARAM (SR1334): why [`replay_with`] did not replay, by name.
#[derive(Clone, Debug, PartialEq)]
pub enum Overridden {
    /// The id names no `param` of the document (a sketch, a body, nothing).
    UnknownParam(String),
    /// The id is overridden twice.
    Duplicate(String),
    /// The override's value is not finite.
    NonFinite(String),
    /// The document refused under the overrides (a division by zero a value causes downstream): THE reader's refusal,
    /// its line the document's own, its column the canonical line's.
    Refused(Refusal),
}

/// VUGDOCPARAM (SR1334): the document replayed with its params overridden (id -> value) and its text untouched — the
/// design table's and a study sweep's ONE road: every id must name a `param`, none twice, every value finite; the
/// document's canonical text is re-read by THE reader (through the libraries the Doc holds, [`crate::HeldLib`]) with
/// the overrides, so every later expression is re-evaluated by the one evaluator, then [`replay`]ed. With no override
/// it is [`replay`] of the document.
pub fn replay_with(doc: &Doc, tol: Tol, overrides: &[(&str, f64)]) -> Result<Replay, Overridden> {
    let mut map: BTreeMap<String, f64> = BTreeMap::new();
    for &(id, v) in overrides {
        if !doc.stmts.iter().any(|s| matches!(s, Stmt::Param { id: p, .. } if p == id)) {
            return Err(Overridden::UnknownParam(id.to_string()));
        }
        if !v.is_finite() {
            return Err(Overridden::NonFinite(id.to_string()));
        }
        if map.insert(id.to_string(), v).is_some() {
            return Err(Overridden::Duplicate(id.to_string()));
        }
    }
    let text = crate::write::write(doc);
    let mut d = crate::lex::read_in(&text, &crate::HeldLib(doc), &map).map_err(|mut r| {
        if r.line >= 2 {
            r.line = doc.line((r.line - 2) as usize);
        }
        Overridden::Refused(r)
    })?;
    d.lines = doc.lines.clone();
    let mut r = replay(&d, tol);
    for p in r.params.iter_mut() {
        p.overridden = map.contains_key(&p.id);
    }
    Ok(r)
}

/// One sketch under construction.
struct Work {
    id: String,
    line: u32,
    frame: ([f64; 3], [f64; 3], [f64; 3]),
    sk: Sketch,
    ents: BTreeMap<String, EntityId>,
    cons: Vec<(ConstraintId, usize)>,
    solved: Option<Solved>,
}

impl Work {
    fn name_of(&self, e: EntityId) -> String {
        self.ents.iter().find(|(_, v)| **v == e).map(|(k, _)| k.clone()).unwrap_or_default()
    }
}

fn make_tol(t: Tol) -> make_core::Tol {
    make_core::Tol { lin: t.lin, ang: t.ang }
}

fn bv2(x: f64, y: f64) -> brep_core::Vec2 {
    brep_core::Vec2::new(x, y)
}

fn bv3(v: [f64; 3]) -> brep_core::Vec3 {
    brep_core::Vec3::new(v[0], v[1], v[2])
}

/// THE seam from sketch_core's profile to the one brep_core takes: since VUGBREPSWAP (SR492) brep_core takes
/// sketch_core's `Profile` itself, so this is the identity (kept public for callers that named it).
pub fn brep_profile(p: &sketch_core::Profile) -> brep_core::Profile {
    p.clone()
}

/// A text point reference to sketch_core's, or the id it waited on.
fn pref(p: &PRef, ents: &BTreeMap<String, EntityId>) -> Result<PointRef, String> {
    let get = |id: &String| ents.get(id).copied().ok_or_else(|| id.clone());
    Ok(match p {
        PRef::Point(id) => PointRef::Point(get(id)?),
        PRef::Centre(id) => PointRef::Centre(get(id)?),
        PRef::Start(id) => PointRef::Start(get(id)?),
        PRef::End(id) => PointRef::End(get(id)?),
    })
}

/// A text constraint to sketch_core's, or the id it waited on.
fn constraint(c: &Cons, ents: &BTreeMap<String, EntityId>) -> Result<Constraint, String> {
    let e = |id: &String| ents.get(id).copied().ok_or_else(|| id.clone());
    let v2 = |a: &[f64; 2]| sketch_core::Vec2::new(a[0], a[1]);
    Ok(match c {
        Cons::Coincident(a, b) => Constraint::Coincident(pref(a, ents)?, pref(b, ents)?),
        Cons::PointOnLine(p, l) => Constraint::PointOnLine(pref(p, ents)?, e(l)?),
        Cons::PointOnCircle(p, k) => Constraint::PointOnCircle(pref(p, ents)?, e(k)?),
        Cons::Horizontal(l) => Constraint::Horizontal(e(l)?),
        Cons::Vertical(l) => Constraint::Vertical(e(l)?),
        Cons::Parallel(a, b) => Constraint::Parallel(e(a)?, e(b)?),
        Cons::Perpendicular(a, b) => Constraint::Perpendicular(e(a)?, e(b)?),
        Cons::TangentLineCircle(l, k) => Constraint::TangentLineCircle(e(l)?, e(k)?),
        Cons::TangentCircles(a, b) => Constraint::TangentCircles(e(a)?, e(b)?),
        Cons::EqualLength(a, b) => Constraint::EqualLength(e(a)?, e(b)?),
        Cons::EqualRadius(a, b) => Constraint::EqualRadius(e(a)?, e(b)?),
        Cons::Distance(a, b, d) => Constraint::Distance(pref(a, ents)?, pref(b, ents)?, *d),
        Cons::DistancePointLine(p, l, d) => Constraint::DistancePointLine(pref(p, ents)?, e(l)?, *d),
        Cons::Angle(a, b, t) => Constraint::Angle(e(a)?, e(b)?, *t),
        Cons::Radius(k, r) => Constraint::Radius(e(k)?, *r),
        Cons::Diameter(k, d) => Constraint::Diameter(e(k)?, *d),
        Cons::Fix(p, at) => Constraint::Fix(pref(p, ents)?, v2(at)),
        Cons::Midpoint(p, l) => Constraint::Midpoint(pref(p, ents)?, e(l)?),
        Cons::Symmetric(a, b, l) => Constraint::Symmetric(pref(a, ents)?, pref(b, ents)?, e(l)?),
    })
}

fn fail(r: &mut Replay, line: u32, id: &str, fault: Fault) {
    r.failures.push(Failure { line, id: id.to_string(), fault });
}

/// Regenerate the document under `tol` (the header's `doc.tol`, or a tighter one to re-check).
pub fn replay(doc: &Doc, tol: Tol) -> Replay {
    // VUGDOCPARAM (SR1334): the statements under any `Driven` (their evaluated values), the lines kept; the params.
    let flat;
    let doc = if doc.stmts.iter().any(|s| matches!(s, Stmt::Driven { .. })) {
        flat = Doc { tol: doc.tol, stmts: doc.stmts.iter().map(|s| s.plain().clone()).collect(), lines: doc.lines.clone() };
        &flat
    } else {
        doc
    };
    let mut r = Replay::default();
    for (i, s) in doc.stmts.iter().enumerate() {
        if let Stmt::Param { id, value, .. } = s {
            r.params.push(ParamOut { id: id.clone(), value: *value, line: doc.line(i), overridden: false });
        }
    }

    // 1. Sketches: entities and constraints in document order.
    let mut work: Vec<Work> = Vec::new();
    let mut by_id: BTreeMap<String, usize> = BTreeMap::new();
    for (i, s) in doc.stmts.iter().enumerate() {
        let line = doc.line(i);
        let w = |sketch: &String, by_id: &BTreeMap<String, usize>| by_id.get(sketch).copied();
        match s {
            Stmt::Sketch { id, o, z, x } => {
                by_id.insert(id.clone(), work.len());
                work.push(Work {
                    id: id.clone(),
                    line,
                    frame: (*o, *z, *x),
                    sk: Sketch::new(),
                    ents: BTreeMap::new(),
                    cons: Vec::new(),
                    solved: None,
                });
            }
            Stmt::Point { id, sketch, at } => {
                if let Some(k) = w(sketch, &by_id) {
                    let e = work[k].sk.add_point(at[0], at[1]);
                    work[k].ents.insert(id.clone(), e);
                }
            }
            Stmt::Line { id, sketch, a, b } => {
                let Some(k) = w(sketch, &by_id) else { continue };
                let wk = &mut work[k];
                let (ea, eb) = match (wk.ents.get(a), wk.ents.get(b)) {
                    (Some(ea), Some(eb)) => (*ea, *eb),
                    (None, _) => {
                        fail(&mut r, line, id, Fault::Upstream(a.clone()));
                        continue;
                    }
                    (_, None) => {
                        fail(&mut r, line, id, Fault::Upstream(b.clone()));
                        continue;
                    }
                };
                match wk.sk.add_line(ea, eb) {
                    Ok(e) => {
                        wk.ents.insert(id.clone(), e);
                    }
                    Err(BadRef { id: e, kind }) => {
                        let n = wk.name_of(e);
                        fail(&mut r, line, id, Fault::BadRef { id: n, kind }); // VUGSKETCHBADREFKIND (SR604): the kind sketch_core's need_point named
                    }
                }
            }
            Stmt::Circle { id, sketch, centre, r: rad } | Stmt::Arc { id, sketch, centre, r: rad, .. } => {
                let Some(k) = w(sketch, &by_id) else { continue };
                let wk = &mut work[k];
                let Some(ec) = wk.ents.get(centre).copied() else {
                    fail(&mut r, line, id, Fault::Upstream(centre.clone()));
                    continue;
                };
                let got = match s {
                    Stmt::Arc { start, end, .. } => wk.sk.add_arc(ec, *rad, *start, *end),
                    _ => wk.sk.add_circle(ec, *rad),
                };
                match got {
                    Ok(e) => {
                        wk.ents.insert(id.clone(), e);
                    }
                    Err(BadRef { id: e, kind }) => {
                        let n = wk.name_of(e);
                        fail(&mut r, line, id, Fault::BadRef { id: n, kind }); // VUGSKETCHBADREFKIND (SR604): the kind sketch_core's need_point named
                    }
                }
            }
            Stmt::Constraint { id, sketch, c } => {
                let Some(k) = w(sketch, &by_id) else { continue };
                let wk = &mut work[k];
                match constraint(c, &wk.ents) {
                    Err(missing) => fail(&mut r, line, id, Fault::Upstream(missing)),
                    Ok(sc) => match wk.sk.add(sc) {
                        Ok(cid) => wk.cons.push((cid, i)),
                        Err(BadRef { id: e, kind }) => {
                            let n = wk.name_of(e);
                            fail(&mut r, line, id, Fault::BadRef { id: n, kind }); // VUGSKETCHBADREFKIND (SR604): the slot's kind, named by sketch_core's check
                        }
                    },
                }
            }
            _ => {}
        }
    }

    // 2. Solve each sketch; a refusal is named on the constraints sketch_core names, or on the sketch.
    for wk in work.iter_mut() {
        match sketch_core::solve(&mut wk.sk, tol) {
            Ok(s) => wk.solved = Some(s),
            Err(sketch_core::Refusal::Conflicting(ids)) => {
                for cid in ids {
                    if let Some((_, i)) = wk.cons.iter().find(|(c, _)| *c == cid) {
                        let id = doc.stmts[*i].id().unwrap_or("");
                        fail(&mut r, doc.line(*i), id, Fault::Conflicting);
                    }
                }
            }
            Err(_) => {
                fail(&mut r, wk.line, &wk.id, Fault::Diverged);
            }
        }
    }

    // 3. Features, in document order.
    let bt = tol; // VUGBREPSWAP (SR492): the document's Tol is brep_core's (geom_core's one Tol).
    let ids = Ids::of(doc); // VUGDOCNAMES (SR1339): one document id, one EntityId
    let mut built: BTreeSet<String> = BTreeSet::new();
    let mut bodies: Vec<Body> = Vec::new(); // VUGDOCBOOL (SR1332): the named bodies, in the order they opened
    for (i, s) in doc.stmts.iter().enumerate() {
        let line = doc.line(i); if edit_step(&mut r, &mut built, s, (line, i), bt, &ids) { stand(&mut bodies, s, &built, &r); continue; } // VUGFACEFILLET (SR511): fillet / chamfer after their feature; VUGDOCBOOL (SR1332): the edit stands in its body
        match s {
            Stmt::Combined { feature, op, into } => {
                combine(&mut r, &mut built, &mut bodies, (feature, *op, into), line, |f| sweep(f, &by_id, &work, bt, &ids), bt);
                continue;
            }
            Stmt::Boolean { id, op, a, b } => {
                boolean(&mut r, &mut built, &mut bodies, (id, *op, a, b), line, bt);
                continue;
            }
            // VUGPATTERN (SR1351)
            Stmt::Pattern { id, of, kind, count } => {
                let feature = doc.stmts.iter().map(|x| x.plain()).find(|x| x.id() == Some(of.as_str()));
                pattern_step(&mut r, &mut built, &mut bodies, (id, feature, of, kind, *count), line, |f| sweep(f, &by_id, &work, bt, &ids), bt);
                continue;
            }
            Stmt::Mirror { id, of, plane_o, plane_n, join } => {
                mirror_step(&mut r, &mut built, &mut bodies, (id, of, *plane_o, *plane_n, *join), line, bt);
                continue;
            }
            _ => {}
        }
        let id = match s {
            Stmt::Extrude { id, .. } | Stmt::Revolve { id, .. } => id,
            _ => continue,
        };
        match sweep(s, &by_id, &work, bt, &ids) {
            None => continue,
            Some(Ok(brep)) => {
                built.insert(id.clone());
                bodies.push(Body { id: id.clone(), at: id.clone(), brep: Ok(brep.clone()) });
                r.solids.push(SolidOut { id: id.clone(), brep });
            }
            Some(Err(f)) => fail(&mut r, line, id, f),
        }
    }
    r.bodies = bodies.into_iter().filter_map(|b| b.brep.ok().map(|brep| BodyOut { id: b.id, at: b.at, brep })).collect();
    studies(&mut r, doc, &by_id, &work, bt, &ids); // VUGSTUDY (SR1370): the studies on the final bodies

    // 4. The Make: the one machine, then each Op in order with the tool the previous Op left in the spindle.
    let machine: Option<Machine> = machine_of(doc); // VUGMAKEMACHINELIB (SR544): the one Machine assembly
    let mt = make_tol(tol);
    let mut program: Option<Program> = None;
    let mut all = true;
    let mut cur = machine.clone();
    for (i, s) in doc.stmts.iter().enumerate() {
        let Stmt::Op { id, on, op } = s else { continue };
        let line = doc.line(i);
        let Some(m) = cur.as_mut() else {
            fail(&mut r, line, id, Fault::NoMachine);
            all = false;
            continue;
        };
        if !built.contains(on) {
            fail(&mut r, line, id, Fault::Upstream(on.clone()));
            all = false;
            continue;
        }
        match make_core::generate(op, m, mt) {
            Ok(p) => {
                for mv in &p.moves {
                    if let Move::ToolChange { tool } = mv {
                        m.loaded = Some(*tool);
                    }
                }
                program.get_or_insert_with(|| Program::new(m.units)).moves.extend(p.moves);
            }
            Err(e) => {
                fail(&mut r, line, id, Fault::Make(e));
                all = false;
            }
        }
    }
    r.program = if all { program } else { None };

    // 5. The solved sketches move out last (the features above read them in place).
    for wk in work {
        if let Some(solved) = wk.solved {
            r.sketches.push(SketchOut { id: wk.id, sketch: wk.sk, solved });
        }
    }
    r.failures.sort_by_key(|f| f.line);
    r
}

// ---- VUGFACEFILLET (SR511): a fillet / chamfer replays onto its feature's solid ----

/// The fillet / chamfer statement `s` (true; any other statement is false and untouched): its `on` solid must have
/// replayed (else `Upstream(on)`); each edge word resolves to the ONE edge of that solid it names through brep_core's
/// `Brep::resolve_edge` (VUGDOCNAMES SR1339: an index word `[op role a b]` by today's exact-Name rule, `Ref::Name`; a
/// source word read by `Ref::from_word_with` against the entities declared before the statement), a refusal mapped by
/// name ([`name_fault`]), and brep_core's `fillet` / `chamfer` runs on the resolved Ids. The result is this statement's
/// own solid; the `on` solid stays.
fn edit_step(r: &mut Replay, built: &mut BTreeSet<String>, s: &Stmt, (line, at): (u32, usize), tol: Tol, ids: &Ids) -> bool {
    let (edit, words): (&Stmt, Vec<Word>) = match s {
        Stmt::Fillet { edges, .. } | Stmt::Chamfer { edges, .. } => (s, edges.iter().map(|n| Word::Index(*n)).collect()),
        Stmt::Referenced { edit, edges } => (edit, edges.iter().map(|w| Word::Text(w)).collect()),
        _ => return false,
    };
    let (id, on) = match edit {
        Stmt::Fillet { id, on, .. } | Stmt::Chamfer { id, on, .. } => (id, on),
        other => {
            let id = other.id().unwrap_or("");
            fail(r, line, id, Fault::BadEdgeWord { name: String::new(), what: "not a fillet or chamfer" });
            return true;
        }
    };
    let src = if built.contains(on) { r.solids.iter().rev().find(|o| o.id == *on).map(|o| o.brep.clone()) } else { None };
    let Some(src) = src else {
        fail(r, line, id, Fault::Upstream(on.clone()));
        return true;
    };
    let mut hits = Vec::new();
    for w in &words {
        let (rf, gone, name, index) = match w {
            Word::Index(n) => (brep_core::Ref::Name(*n), Vec::new(), n.to_word(), true),
            Word::Text(t) => match read_word(t, &|x: &str| ids.look(x, at)) {
                Ok((rf, gone)) => (rf, gone, unbracket(t), false),
                Err((e, _)) => {
                    fail(r, line, id, Fault::BadEdgeWord { name: unbracket(t), what: e.what });
                    return true;
                }
            },
        };
        match src.resolve_edge(&rf) {
            Ok(e) => hits.push(src.edges[e as usize].id),
            Err(e) => {
                let f = name_fault(e, name, index, &src, &gone, &|k| ids.name(k, usize::MAX));
                fail(r, line, id, f);
                return true;
            }
        }
    }
    let got = match edit {
        Stmt::Fillet { r: rad, .. } => brep_core::fillet(&src, &hits, *rad, tol),
        Stmt::Chamfer { d1, d2, .. } => brep_core::chamfer(&src, &hits, *d1, *d2, tol),
        _ => return false,
    };
    match got {
        Ok(brep) => {
            built.insert(id.clone());
            r.solids.push(SolidOut { id: id.clone(), brep });
        }
        Err(e) => fail(r, line, id, Fault::Brep(e)),
    }
    true
}

// ---- VUGDOCNAMES (SR1339, RD-2): the edge words, the document's ids, the upgrade ----

/// One edge word of a fillet / chamfer: an index `Name`, or a stored canonical word.
enum Word<'a> {
    Index(brep_core::Name),
    Text(&'a str),
}

/// A gone source's placeholder: `GONE - k` for the k-th id a word names that is no entity declared before it (every
/// statement index is far below it), spelled back as that id's own text.
pub(crate) const GONE: u32 = u32::MAX;

/// What an id word of an edge word names.
pub(crate) enum Look {
    /// The entity declared by statement `i` (its EntityId).
    Entity(u32),
    /// An id declared earlier that is no entity: the word refuses.
    Other,
    /// No entity declared before the statement: a source that is gone.
    Gone,
}

/// THE read of one edge word: brep_core's `Ref::from_word_with`, ids through `look`; the ids taken as gone in the
/// order met (placeholder `GONE - k`); a refusal with the id that is no entity, if that was the reason.
pub(crate) fn read_word(w: &str, look: &dyn Fn(&str) -> Look) -> Result<(brep_core::Ref, Vec<String>), (brep_core::WordRefusal, Option<String>)> {
    let gone: core::cell::RefCell<Vec<String>> = core::cell::RefCell::new(Vec::new());
    let other: core::cell::RefCell<Option<String>> = core::cell::RefCell::new(None);
    let ent = |x: &str| -> Option<EntityId> {
        match look(x) {
            Look::Entity(i) => Some(EntityId(i)),
            Look::Other => {
                *other.borrow_mut() = Some(x.to_string());
                None
            }
            Look::Gone => {
                let mut g = gone.borrow_mut();
                let k = match g.iter().position(|n| n == x) {
                    Some(k) => k,
                    None => {
                        g.push(x.to_string());
                        g.len() - 1
                    }
                };
                Some(EntityId(GONE - k as u32))
            }
        }
    };
    match brep_core::Ref::from_word_with(w, &ent) {
        Ok(r) => Ok((r, gone.into_inner())),
        Err(e) => Err((e, other.into_inner())),
    }
}

/// THE spelling of a reference: brep_core's `Ref::to_word_with`, an EntityId through `name` (a statement index) or
/// `gone` (a placeholder); None when an entity has no spelling.
pub(crate) fn spell_word(r: &brep_core::Ref, gone: &[String], name: &dyn Fn(u32) -> Option<String>) -> Option<String> {
    let ok = core::cell::Cell::new(true);
    let ent = |e: EntityId| -> String {
        let k = GONE - e.0;
        let got = if (k as usize) < gone.len() { Some(gone[k as usize].clone()) } else { name(e.0) };
        got.unwrap_or_else(|| {
            ok.set(false);
            String::new()
        })
    };
    let w = r.to_word_with(&ent);
    if ok.get() { Some(w) } else { None }
}

/// A word without its outer brackets (the `name` a fault carries, the four words for an index word).
fn unbracket(w: &str) -> String {
    let t = w.trim();
    t.strip_prefix('[').and_then(|x| x.strip_suffix(']')).unwrap_or(t).to_string()
}

/// The document's entity ids: entity statement `i` (point / line / circle / arc, through `Stmt::plain`) is
/// `EntityId(i)` — the one map replay stamps, the reader reads and [`upgrade`] / [`edge_word`] spell by.
pub(crate) struct Ids {
    ix: BTreeMap<String, u32>,
    names: BTreeMap<u32, String>,
}

impl Ids {
    pub(crate) fn of(doc: &Doc) -> Ids {
        let mut ids = Ids { ix: BTreeMap::new(), names: BTreeMap::new() };
        for (i, s) in doc.stmts.iter().enumerate() {
            if let Stmt::Point { id, .. } | Stmt::Line { id, .. } | Stmt::Circle { id, .. } | Stmt::Arc { id, .. } = s.plain() {
                ids.ix.insert(id.clone(), i as u32);
                ids.names.insert(i as u32, id.clone());
            }
        }
        ids
    }
    /// An id word of a statement at index `at`: an entity declared before it, else gone.
    fn look(&self, w: &str, at: usize) -> Look {
        match self.ix.get(w) {
            Some(&i) if (i as usize) < at => Look::Entity(i),
            _ => Look::Gone,
        }
    }
    /// The id of entity statement `i`, if it is declared before `before`.
    fn name(&self, i: u32, before: usize) -> Option<String> {
        if (i as usize) < before { self.names.get(&i).cloned() } else { None }
    }
}

/// A sketch_core profile with each segment's source restamped from its sketch-local EntityId to the document's
/// (the declaring statement's index), so a body swept from two sketches never carries two entities under one number.
fn restamp(mut p: sketch_core::Profile, wk: &Work, ids: &Ids) -> sketch_core::Profile {
    let doc_id = |e: EntityId| ids.ix.get(&wk.name_of(e)).map(|&i| EntityId(i)).unwrap_or(e);
    for l in core::iter::once(&mut p.outer).chain(p.holes.iter_mut()) {
        for e in l.edges.iter_mut() {
            match e {
                sketch_core::Edge::Line { src, .. } | sketch_core::Edge::Arc { src, .. } => *src = doc_id(*src),
            }
        }
    }
    p
}

/// The first sketch entity a source names (its swept entity, through operands, blends and corners).
fn entity_of(s: &brep_core::Source) -> Option<EntityId> {
    use brep_core::Source;
    match s {
        Source::Name(_) => None,
        Source::Swept { entity, .. } => Some(*entity),
        Source::Operand { of, .. } => entity_of(of),
        Source::Blend { edge, .. } => edge.faces.iter().find_map(entity_of),
        Source::Corner { vertex, .. } => vertex.ring.iter().find_map(entity_of),
        Source::Instance { of, .. } | Source::Mirror { of } => entity_of(of), // VUGPATTERN (SR1350): an instance's / a mirror's own source
    }
}

/// brep_core's `NameRefusal` on the word `name` as the replay fault, by name (index: the word is an index word).
fn name_fault(e: brep_core::NameRefusal, name: String, index: bool, src: &Brep, gone: &[String], spell: &dyn Fn(u32) -> Option<String>) -> Fault {
    use brep_core::NameRefusal as N;
    let cands = || if index { unique_edges(src) } else { minted_edges(src, spell) };
    match e {
        N::NoSuch { kind: brep_core::RefKind::Face } => Fault::NoSuchFace { name, faces: minted_faces(src, spell), unsplit: None }, // VUGSTUDY (SR1370)
        N::Ambiguous { kind: brep_core::RefKind::Face, count } => Fault::AmbiguousFace { name, faces: minted_faces(src, spell), count, choices: Vec::new() },
        N::NoSuch { .. } => Fault::NoSuchEdge { name, edges: cands() },
        N::Ambiguous { count, .. } => Fault::AmbiguousEdge { name, edges: cands(), count },
        N::SourceGone { src: s } => {
            let source = spell_word(&brep_core::Ref::Face(s.clone()), gone, spell).map(|w| unbracket(&w)).unwrap_or_default();
            let entity = entity_of(&s).and_then(|e| {
                let k = GONE - e.0;
                if (k as usize) < gone.len() { Some(gone[k as usize].clone()) } else { spell(e.0) }
            });
            Fault::SourceGone { name, source, entity }
        }
        N::WrongKind { want, got } => Fault::WrongKind { name, want, got },
        N::NotManifold { vertex } => Fault::NotManifold { name, vertex },
    }
}

/// The source words (outer brackets off) of every edge of `b` whose reference mints and spells, in edge order.
fn minted_edges(b: &Brep, spell: &dyn Fn(u32) -> Option<String>) -> Vec<String> {
    (0..b.edges.len() as u32).filter_map(|e| b.edge_ref(e).ok()).filter_map(|r| spell_word(&r, &[], spell)).map(|w| unbracket(&w)).collect()
}

/// VUGSTUDY (SR1370): the words (outer brackets off) of every face of `b` whose reference mints and spells, in face
/// order: a face fix card's choices. VUGSTUDYLIFT (SR1387): a face a boolean split mints no source word; its piece word
/// (`Brep::piece_ref`) stands in, so every piece a person can name is offered.
fn minted_faces(b: &Brep, spell: &dyn Fn(u32) -> Option<String>) -> Vec<String> {
    (0..b.faces.len() as u32).filter_map(|f| minted_face(b, f, spell)).collect()
}

/// VUGSTUDYLIFT (SR1387): the word (outer brackets off) of face slot `f`: its source word, else its piece word; None
/// when neither mints or an entity has no spelling.
fn minted_face(b: &Brep, f: u32, spell: &dyn Fn(u32) -> Option<String>) -> Option<String> {
    b.face_ref(f).or_else(|_| b.piece_ref(f)).ok().and_then(|r| spell_word(&r, &[], spell)).map(|w| unbracket(&w))
}

/// VUGSTUDYLIFT (SR1387): the slots of the faces face slot `f` shares an edge with (itself excluded), in slot order.
fn neighbours(b: &Brep, f: u32) -> Vec<u32> {
    let mut out: Vec<u32> = Vec::new();
    let Some(face) = b.faces.get(f as usize) else { return out };
    for &lp in core::iter::once(&face.outer).chain(face.inner.iter()) {
        let Some(l) = b.loops.get(lp as usize) else { continue };
        for &ce in &l.coedges {
            let Some(c) = b.coedges.get(ce as usize) else { continue };
            for (k, o) in b.coedges.iter().enumerate() {
                if o.edge == c.edge && k as u32 != ce {
                    if let Some(g) = b.loops.get(o.loop_ as usize).map(|x| x.face) {
                        if g != f && !out.contains(&g) {
                            out.push(g);
                        }
                    }
                }
            }
        }
    }
    out.sort();
    out
}

/// VUGSTUDYLIFT (SR1387): the fix card's choices for the faces `slots` an ambiguous word names ([`FaceChoice`]).
pub(crate) fn face_choices(b: &Brep, slots: &[u32], spell: &dyn Fn(u32) -> Option<String>, tol: Tol) -> Vec<FaceChoice> {
    let area = |f: u32| -> f64 {
        let Some(id) = b.faces.get(f as usize).map(|x| x.id) else { return 0.0 };
        match brep_core::tessellate(b, 0.01, tol) {
            Ok(t) => t
                .mesh
                .triangles
                .iter()
                .zip(t.face_of.iter())
                .filter(|(_, g)| **g == id)
                .map(|(tri, _)| {
                    let p = |k: usize| t.mesh.positions[tri[k] as usize];
                    0.5 * (p(1) - p(0)).cross(p(2) - p(0)).mag()
                })
                .sum(),
            Err(_) => 0.0,
        }
    };
    let rings: Vec<Vec<u32>> = slots.iter().map(|&f| neighbours(b, f)).collect();
    let word_of = |g: u32| -> String {
        minted_face(b, g, spell).unwrap_or_else(|| {
            spell_word(&brep_core::Ref::Face(b.faces[g as usize].src.clone()), &[], spell).map(|w| unbracket(&w)).unwrap_or_default()
        })
    };
    slots
        .iter()
        .zip(rings.iter())
        .map(|(&f, ring)| FaceChoice {
            word: minted_face(b, f, spell),
            area: area(f),
            touches: ring.iter().filter(|g| !rings.iter().all(|r| r.contains(g))).map(|&g| word_of(g)).collect(),
        })
        .collect()
}

/// VUGSTUDY (SR1370): the canonical word of a face a person picked on a body this document replayed (`Brep::face_ref`
/// of the slot, then the document's spelling): THE spelling road ([`spell_word`], the same as [`edge_word`]), or None
/// when an entity names no entity statement.
pub fn face_word(doc: &Doc, r: &brep_core::Ref) -> Option<String> {
    edge_word(doc, r)
}

/// VUGDOCNAMES (SR1339): the canonical word of a reference minted on a body this document replayed (each swept
/// entity spelled by the id of the statement that declared it), or None when an entity names no entity statement.
/// The face's edge tool: `brep.edge_ref(slot)`, then this, then a [`Stmt::Referenced`].
pub fn edge_word(doc: &Doc, r: &brep_core::Ref) -> Option<String> {
    let ids = Ids::of(doc);
    spell_word(r, &[], &|i| ids.name(i, usize::MAX))
}

/// VUGDOCNAMES (SR1339): the document with each INDEX edge word that resolves on its replayed `on` solid replaced by
/// the source word that edge mints (`Brep::edge_ref`), spelled with entities declared before the statement. A word
/// stays as written when the `on` solid did not replay, the word does not resolve today (it keeps faulting by today's
/// rule), the edge's reference does not mint (`Ambiguous`, `NotManifold`) or names an entity declared after the
/// statement; a source word is never rewritten. A statement with any source word is a [`Stmt::Referenced`]; one nothing
/// upgrades is returned unchanged. Pure: replays `doc` once under `tol`; [`crate::write`] of the result is the
/// upgraded text (the face's save).
pub fn upgrade(doc: &Doc, tol: Tol) -> Doc {
    let r = replay(doc, tol);
    let ids = Ids::of(doc);
    let mut out = doc.clone();
    for (i, s) in out.stmts.iter_mut().enumerate() {
        upgrade_stmt(s, i, &r, &ids);
    }
    out
}

fn upgrade_stmt(s: &mut Stmt, at: usize, r: &Replay, ids: &Ids) {
    if let Stmt::Driven { stmt, .. } = s {
        return upgrade_stmt(stmt, at, r, ids);
    }
    let (edit, words): (&Stmt, Vec<Result<brep_core::Name, String>>) = match &*s {
        Stmt::Fillet { edges, .. } | Stmt::Chamfer { edges, .. } => (&*s, edges.iter().map(|n| Ok(*n)).collect()),
        Stmt::Referenced { edit, edges } => (&**edit, edges.iter().map(|w| match read_word(w, &|_| Look::Gone) {
            Ok((brep_core::Ref::Name(n), _)) => Ok(n),
            _ => Err(w.clone()),
        }).collect()),
        _ => return,
    };
    let on = match edit {
        Stmt::Fillet { on, .. } | Stmt::Chamfer { on, .. } => on,
        _ => return,
    };
    let Some(src) = r.solids.iter().rev().find(|o| o.id == *on).map(|o| &o.brep) else { return };
    let mut changed = false;
    let out: Vec<String> = words
        .into_iter()
        .map(|w| match w {
            Err(t) => t,
            Ok(n) => {
                let up = src
                    .resolve_edge(&brep_core::Ref::Name(n))
                    .ok()
                    .and_then(|e| src.edge_ref(e).ok())
                    .and_then(|rf| spell_word(&rf, &[], &|i| ids.name(i, at)));
                match up {
                    Some(w) => {
                        changed = true;
                        w
                    }
                    None => alloc::format!("[{}]", n.to_word()),
                }
            }
        })
        .collect();
    if !changed {
        return;
    }
    let mut bare = edit.clone();
    if let Stmt::Fillet { edges, .. } | Stmt::Chamfer { edges, .. } = &mut bare {
        edges.clear();
    }
    *s = Stmt::Referenced { edit: alloc::boxed::Box::new(bare), edges: out };
}

// ---- VUGMAKEMACHINELIB (SR544): the one road from a document to make_core's Machine ----

/// The document's machine as make_core's `Machine` (None without a machine statement): the machine statement, then the
/// axis / tool / stock / fixture statements in order. A library machine's axes and tools fold in at the machine's own
/// line, so a part naming a library gives the SAME `Machine` (and `Machine::digest`) as the inline form. Replay's
/// step 4 reads it; a face or tool reviewing the Program reads it too.
pub fn machine_of(doc: &Doc) -> Option<Machine> {
    let mut machine: Option<Machine> = None;
    for s in &doc.stmts {
        fold_machine(&mut machine, s.plain()); // VUGDOCPARAM (SR1334): a driven machine / axis / tool / stock / fixture
    }
    machine
}

/// One statement into the machine under assembly (anything but the Make's statements is left alone).
fn fold_machine(machine: &mut Option<Machine>, s: &Stmt) {
    match s {
        Stmt::Machine(m) => {
            *machine = Some(Machine {
                kind: m.kind,
                kinematics: m.kinematics,
                axes: Vec::new(),
                power: m.power,
                envelope: m.envelope,
                safe_z: m.safe_z,
                units: m.units,
                tools: Vec::new(),
                stock: None,
                fixtures: Vec::new(),
                loaded: m.loaded,
            });
            for l in m.lib.iter().flat_map(|l| l.stmts.iter()) {
                fold_machine(machine, l);
            }
        }
        Stmt::Axis(a) => machine.iter_mut().for_each(|m| m.axes.push(*a)),
        Stmt::Tool(t) => machine.iter_mut().for_each(|m| m.tools.push(*t)),
        Stmt::Stock(st) => machine.iter_mut().for_each(|m| m.stock = Some(*st)),
        Stmt::Fixture(fx) => machine.iter_mut().for_each(|m| m.fixtures.push(fx.clone())),
        _ => {}
    }
}

// ---- VUGFACEJOURNALFAULTFIXREF (SR590): a fault carries what a fix would choose from ----
// A BadRef names the kind its slot wanted (VUGSKETCHBADREFKIND, SR604: sketch_core's `BadRef { id, kind }` names it at
// its `need_*`, so no second table of its check order lives here), a NoProfile the closed loops of its sketch, an edge
// reference the edge names of its `on` solid. The face (vug-view journal.rs) lists the candidates; it re-derives none.

/// The kind of sketch entity a reference slot wants: sketch_core's (VUGSKETCHBADREFKIND, SR604), re-exported.
pub use sketch_core::RefKind;

impl sketch_core::Declares for Stmt {
    /// THE kind table: this statement declares an entity of kind `k` (`RefKind::holds` reads it).
    fn declares(&self, k: RefKind) -> bool {
        matches!(
            (k, self),
            (RefKind::Point, Stmt::Point { .. })
                | (RefKind::Line, Stmt::Line { .. })
                | (RefKind::Round, Stmt::Circle { .. } | Stmt::Arc { .. })
                | (RefKind::Ends, Stmt::Line { .. } | Stmt::Arc { .. })
                | (RefKind::Arc, Stmt::Arc { .. })
                | (RefKind::Live, Stmt::Point { .. } | Stmt::Line { .. } | Stmt::Circle { .. } | Stmt::Arc { .. })
        )
    }
}

/// One text id per closed profile of the solved sketch: its outer loop's first edge entity.
fn loops_of(wk: &Work, tol: Tol) -> Vec<String> {
    sketch_core::profiles(&wk.sk, tol).iter().filter_map(|p| p.outer.edges.first().map(|e| wk.name_of(e.src()))).collect()
}

/// The edge names of `b` that resolve to exactly one edge, as their four words, in edge order.
fn unique_edges(b: &Brep) -> Vec<String> {
    b.edges.iter().filter(|e| b.edges_named(e.name).count() == 1).map(|e| e.name.to_word()).collect()
}

impl core::fmt::Debug for Fault {
    /// The pre-SR590 words: a refusal's text (deviation.rs `fault_text`, journal.rs `regenerate`, tools/scan) names the
    /// fault, never its candidates.
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Fault::BadRef { id, .. } => write!(f, "BadRef({:?})", id),
            Fault::Conflicting => f.write_str("Conflicting"),
            Fault::Diverged => f.write_str("Diverged"),
            Fault::NoProfile { .. } => f.write_str("NoProfile"),
            Fault::Upstream(u) => write!(f, "Upstream({:?})", u),
            Fault::Brep(e) => write!(f, "Brep({:?})", e),
            Fault::Make(e) => write!(f, "Make({:?})", e),
            Fault::NoMachine => f.write_str("NoMachine"),
            Fault::NoSuchEdge { name, .. } => write!(f, "NoSuchEdge({:?})", name),
            Fault::AmbiguousEdge { name, .. } => write!(f, "AmbiguousEdge({:?})", name),
            Fault::SourceGone { source, .. } => write!(f, "SourceGone({:?})", source), // VUGDOCNAMES (SR1339)
            Fault::WrongKind { name, .. } => write!(f, "WrongKind({:?})", name),
            Fault::NotManifold { name, .. } => write!(f, "NotManifold({:?})", name),
            Fault::BadEdgeWord { name, what } => write!(f, "BadEdgeWord({:?}: {})", name, what),
            Fault::EmptyBody => f.write_str("EmptyBody"), // VUGDOCBOOL (SR1332)
            Fault::MultipleSolids { solids } => write!(f, "MultipleSolids({})", solids),
            Fault::NotSweep => f.write_str("NotSweep"),
            Fault::Instance { k, fault } => write!(f, "Instance({}, {:?})", k, fault), // VUGPATTERN (SR1351)
            Fault::Missed => f.write_str("Missed"),
            Fault::FullTurn { max } => write!(f, "FullTurn(max {})", max),
            Fault::Material(e) => write!(f, "Material({:?})", e), // VUGSTUDY (SR1370)
            Fault::NoSuchFace { name, .. } => write!(f, "NoSuchFace({:?})", name),
            Fault::AmbiguousFace { name, .. } => write!(f, "AmbiguousFace({:?})", name),
            Fault::BadFaceWord { name, what } => write!(f, "BadFaceWord({:?}: {})", name, what),
        }
    }
}

// ---- VUGDOCBOOL (SR1332, RD-4): the body model ----
// The face's rule (vessels/vug-view/src/journal.rs:566 `live_solids`, "an edit's solid stands in its on solid's
// place"), transcribed: bodies in the order they open; a combining feature or an edit replaces its target body's solid.

/// THE extrude / revolve build (step 3's arm, factored so the bare and the combining statement share one road): None
/// when the sketch is absent (a Doc built in code; the reader refuses it), else the solid or the fault on its line.
fn sweep(s: &Stmt, by_id: &BTreeMap<String, usize>, work: &[Work], tol: Tol, ids: &Ids) -> Option<Result<Brep, Fault>> {
    let (p, frame) = match swept(s, by_id, work, tol, ids)? {
        Ok(x) => x,
        Err(f) => return Some(Err(f)),
    };
    let got = match s {
        Stmt::Extrude { dir, length, .. } => brep_core::extrude(&p, &frame, bv3(*dir), *length, tol),
        Stmt::Revolve { axis_o, axis_d, angle, .. } => {
            brep_core::revolve(&p, &frame, bv2(axis_o[0], axis_o[1]), bv2(axis_d[0], axis_d[1]), *angle, tol)
        }
        _ => return Some(Err(Fault::NotSweep)),
    };
    Some(got.map_err(Fault::Brep))
}

/// VUGSTUDY (SR1370): the first half of [`sweep`], shared with the study step: the extrude / revolve's restamped
/// profile and its sketch frame (None when the sketch is absent), or the fault.
fn swept(s: &Stmt, by_id: &BTreeMap<String, usize>, work: &[Work], tol: Tol, ids: &Ids) -> Option<Result<(sketch_core::Profile, Frame), Fault>> {
    let (sketch, outer) = match s {
        Stmt::Extrude { sketch, outer, .. } | Stmt::Revolve { sketch, outer, .. } => (sketch, outer),
        _ => return Some(Err(Fault::NotSweep)),
    };
    let wk = &work[*by_id.get(sketch)?];
    if wk.solved.is_none() {
        return Some(Err(Fault::Upstream(sketch.clone())));
    }
    let Some(eo) = wk.ents.get(outer).copied() else {
        return Some(Err(Fault::Upstream(outer.clone())));
    };
    let Some(p) = sketch_core::profiles(&wk.sk, tol).into_iter().find(|p| p.outer.edges.iter().any(|e| e.src() == eo)) else {
        return Some(Err(Fault::NoProfile { loops: loops_of(wk, tol) })); // VUGFACEJOURNALFAULTFIXREF (SR590): the closed loops
    };
    let p = restamp(p, wk, ids); // VUGDOCNAMES (SR1339): the segments' sources are the document's statements
    let (o, z, x) = wk.frame;
    match Frame::new(bv3(o), bv3(z), bv3(x)) {
        Ok(f) => Some(Ok((p, f))),
        Err(e) => Some(Err(Fault::Brep(e))),
    }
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
fn combine(
    r: &mut Replay,
    built: &mut BTreeSet<String>,
    bodies: &mut [Body],
    (feature, op, into): (&Stmt, brep_core::Op, &String),
    line: u32,
    build: impl Fn(&Stmt) -> Option<Result<Brep, Fault>>,
    tol: Tol,
) {
    let id = feature.id().unwrap_or("").to_string();
    let (k, base) = match live(bodies, into) {
        Ok(kb) => kb,
        Err(w) => return fail(r, line, &id, Fault::Upstream(w)),
    };
    let got = match build(feature) {
        None => Err(None),
        Some(Ok(tool)) => settle(&base, &tool, op, tol).map_err(Some),
        Some(Err(f)) => Err(Some(f)),
    };
    match got {
        Ok(res) => {
            bodies[k].brep = Ok(res.clone());
            bodies[k].at = id.clone();
            built.insert(id.clone());
            r.solids.push(SolidOut { id, brep: res });
        }
        Err(f) => {
            bodies[k].brep = Err(id.clone());
            if let Some(f) = f {
                fail(r, line, &id, f);
            }
        }
    }
}

/// `Boolean`: `a` combined with `b`; the result takes `a`'s place under the boolean's id, `b` leaves the table (held
/// under the boolean's id on any failure).
fn boolean(
    r: &mut Replay,
    built: &mut BTreeSet<String>,
    bodies: &mut Vec<Body>,
    (id, op, a, b): (&String, brep_core::Op, &String, &String),
    line: u32,
    tol: Tol,
) {
    let got = match (live(bodies, a), live(bodies, b)) {
        (Err(w), _) | (_, Err(w)) => Err(Fault::Upstream(w)),
        (Ok((_, ba)), Ok((_, bb))) => settle(&ba, &bb, op, tol),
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
    let body = Body { id: id.clone(), at: id.clone(), brep };
    match bodies.iter().position(|x| x.id == *a) {
        Some(ka) => bodies[ka] = body,
        None => bodies.push(body),
    }
    bodies.retain(|x| x.id != *b);
}

/// After `edit_step`: the live body whose standing statement is the edit's `on` takes the edit's solid and stands at
/// the edit, or is held by it when the edit failed (a held body stays held).
fn stand(bodies: &mut [Body], s: &Stmt, built: &BTreeSet<String>, r: &Replay) {
    let (id, on) = match s {
        Stmt::Fillet { id, on, .. } | Stmt::Chamfer { id, on, .. } => (id, on),
        Stmt::Referenced { edit, .. } => return stand(bodies, edit, built, r), // VUGDOCNAMES (SR1339)
        _ => return,
    };
    for b in bodies.iter_mut().filter(|b| b.at == *on && b.brep.is_ok()) {
        b.brep = match (built.contains(id), r.solids.last()) {
            (true, Some(o)) if o.id == *id => Ok(o.brep.clone()),
            _ => Err(id.clone()),
        };
        b.at = id.clone();
    }
}

// ---- VUGPATTERN (SR1351): a pattern and a mirror replay onto the body table ----

/// `Pattern`: the combining feature `of` (the statement `feature`; a Doc built in code may hold another: `NotSweep`) must
/// have replayed (else `Upstream(of)`), its body be live (else `Upstream`); its tool is rebuilt by THE `sweep` and
/// brep_core's `pattern` combines instances 1 .. count into the body with the feature's op (instance 0 is the feature
/// itself, already in it). Success stands the pattern in the body and pushes its solid; a refusal holds the body and is
/// the failure, by name: `Instance { k, Brep(e) | EmptyBody | MultipleSolids | Missed }`, `FullTurn { max }`, a bad
/// layout as `Brep(e)`.
fn pattern_step(
    r: &mut Replay,
    built: &mut BTreeSet<String>,
    bodies: &mut [Body],
    (id, feature, of, kind, count): (&String, Option<&Stmt>, &String, &crate::PatternKind, u32),
    line: u32,
    build: impl Fn(&Stmt) -> Option<Result<Brep, Fault>>,
    tol: Tol,
) {
    let Some(Stmt::Combined { feature, op, into }) = feature else { return fail(r, line, id, Fault::NotSweep) };
    if !built.contains(of) {
        return fail(r, line, id, Fault::Upstream(of.clone()));
    }
    let (k, base) = match live(bodies, into) {
        Ok(kb) => kb,
        Err(w) => return fail(r, line, id, Fault::Upstream(w)),
    };
    let tool = match build(feature) {
        Some(Ok(t)) => t,
        Some(Err(f)) => return fail(r, line, id, f),
        None => return fail(r, line, id, Fault::Upstream(of.clone())),
    };
    let layout = match kind {
        crate::PatternKind::Linear { dir, spacing } => brep_core::Layout::Linear { dir: bv3(*dir), spacing: *spacing, count },
        crate::PatternKind::Circular { axis_o, axis_d, angle } => brep_core::Layout::Circular {
            axis_o: bv3(*axis_o),
            axis_d: bv3(*axis_d),
            step: angle.map_or(brep_core::Step::Full, brep_core::Step::Angle),
            count,
        },
    };
    match brep_core::pattern(&base, &tool, *op, &layout, 1, tol) {
        Ok(p) => {
            bodies[k].brep = Ok(p.brep.clone());
            bodies[k].at = id.clone();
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
fn mirror_step(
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
    let got = if join { got.and_then(|m| settle(&base, &m, brep_core::Op::Union, tol)) } else { got };
    match got {
        Ok(res) => {
            built.insert(id.clone());
            r.solids.push(SolidOut { id: id.clone(), brep: res.clone() });
            if join {
                bodies[k].brep = Ok(res);
                bodies[k].at = id.clone();
            } else {
                bodies.push(Body { id: id.clone(), at: id.clone(), brep: Ok(res) });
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

// ---- VUGSTUDY (SR1370, plan arc D4): the study in the document ----

/// The studies on the FINAL bodies (step 3's table, `Replay::bodies`). Each `material` resolves in material_core's
/// library (`Fault::Material` by its own name). Each `study` needs its body live (else `Upstream(<body>)`) and the
/// body's material replayed (else `Upstream(<material>)`); a body that still is its opening extrude / revolve carries
/// that sweep (the swept road). Each support / load needs its study (else `Upstream(<study>)`) and its face word
/// resolved on the body by brep_core's `Brep::resolve_face`: a refusal is a `Failure` at the statement's line by
/// [`name_fault`] (`NoSuchFace`, `AmbiguousFace`, `SourceGone`, `WrongKind`), never a drop, and the study is then not
/// in `Replay::studies`.
fn studies(r: &mut Replay, doc: &Doc, by_id: &BTreeMap<String, usize>, work: &[Work], tol: Tol, ids: &Ids) {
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
            Stmt::Study { id, of, h, elements, budget, quarter, kind, modes } => {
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
                    supports: Vec::new(),
                    loads: Vec::new(),
                    entities: ids.names.clone(),
                };
                outs.push((out, true));
            }
            Stmt::Support { id, study, face, .. } | Stmt::Load { id, study, face, .. } => {
                let Some(k) = outs.iter().position(|(o, _)| o.id == *study) else {
                    fail(r, line, id, Fault::Upstream(study.clone()));
                    continue;
                };
                let rf = match face {
                    None => None,
                    Some(w) => match study_face(&outs[k].0.body, w, i, ids, tol) {
                        Ok(rf) => Some(rf),
                        Err(f) => {
                            fail(r, line, id, f);
                            outs[k].1 = false;
                            continue;
                        }
                    },
                };
                let item = StudyItem { id: id.clone(), line, face: face.clone() };
                let built = match s.plain() {
                    Stmt::Support { kind, .. } => fea_support(kind, rf).map(|x| outs[k].0.supports.push((item, x))),
                    Stmt::Load { kind, .. } => fea_load(kind, rf).map(|x| outs[k].0.loads.push((item, x))),
                    _ => Some(()),
                };
                if built.is_none() {
                    // Only a Doc built in code can hold a face kind with no face word (the reader requires `face=`).
                    fail(r, line, id, Fault::BadFaceWord { name: String::new(), what: "no face word" });
                    outs[k].1 = false;
                }
            }
            _ => {}
        }
    }
    r.studies = outs.into_iter().filter(|(_, ok)| *ok).map(|(o, _)| o).collect();
}

/// The body `of`'s opening statement as a [`StudySweep`], when it is a bare extrude / revolve that replays.
fn study_sweep(doc: &Doc, of: &str, by_id: &BTreeMap<String, usize>, work: &[Work], tol: Tol, ids: &Ids) -> Option<StudySweep> {
    let s = doc.stmts.iter().map(|x| x.plain()).find(|x| x.id() == Some(of))?;
    let (profile, frame) = swept(s, by_id, work, tol, ids)?.ok()?;
    match s {
        Stmt::Extrude { dir, length, .. } => Some(StudySweep::Extrude { profile, frame, dir: bv3(*dir), length: *length }),
        Stmt::Revolve { axis_o, axis_d, angle, .. } => {
            Some(StudySweep::Revolve { profile, frame, axis_o: bv2(axis_o[0], axis_o[1]), axis_d: bv2(axis_d[0], axis_d[1]), angle: *angle })
        }
        _ => None,
    }
}

/// A support's / load's face word (statement index `at`) read with the entities declared before it (THE word road,
/// [`read_word`]) and resolved on `body` by brep_core's `resolve_face`; a refusal by name ([`name_fault`]).
fn study_face(body: &Brep, w: &str, at: usize, ids: &Ids, tol: Tol) -> Result<brep_core::Ref, Fault> {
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
        (_, None) => return None,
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
            Fault::BadFaceWord { name, what } => write!(f, "BadFaceWord: the face word [{name}] does not read: {what}"),
            Fault::Material(e) => write!(f, "Material: {e}"),
            Fault::Upstream(u) => write!(f, "Upstream: waits on {u}, which did not replay"),
            other => write!(f, "{:?}", other),
        }
    }
}
