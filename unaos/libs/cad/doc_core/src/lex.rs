// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The reader: a byte cursor over one line at a time (pdf_core `Lexer`'s shape: a position, comments to the end of the
//! line, backslash escapes inside strings) producing `<verb> <id>? key=value...`, then the typing of each statement
//! by its verb (timeline_core `edl::parse`'s shape: line-numbered, every refusal named). References are checked HERE
//! only for existence, order (declared on an earlier line), sketch membership and statement kind; whether an entity is
//! of the kind a constraint needs is sketch_core's `Constraint::check`, reported by replay.

use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use make_core::{Aabb3, Axis, Feeds, Fixture, Op, Power, SliceParams, Stock, StockShape, Tool, Vec2, Vec3};

use crate::{
    AXES, Cons, Doc, FACE_DIRS, FORMAT, KINEMATICS, MACHINE_KINDS, MAX_PATTERN_COUNT, MachineStmt, POWER_KINDS, PRef, PatternKind, Pose, Refusal, SIDES, Stmt, YESNO,
    TOOL_KINDS, Tol, UNITS, VERSION, What, of_word,
};
use crate::replay::{Look, read_word, spell_word}; // VUGDOCNAMES (SR1339): THE word road (brep_core's grammar)
use crate::{Lib, MachineLib}; // VUGMAKEMACHINELIB (SR544)
use crate::{BOOL_OPS, COMBINES}; // VUGDOCBOOL (SR1332)
use crate::Slot; // VUGDOCPARAM (SR1334)
use crate::{HeatKind, LOAD_KEYS, LoadKind, SupportKind}; // VUGSTUDY (SR1370), FEA-CONDUCTION (SR1736)
use crate::expr::{self, Bad}; // VUGDOCPARAM (SR1334)
use alloc::boxed::Box; // VUGMAKEMACHINELIB (SR544)

/// Read a document. The first statement is the header; every later line is one statement or blank / comment. A
/// `machine <id> lib=<name>` refuses `UnknownLib` here: [`read_with`] takes the resolver (VUGMAKEMACHINELIB, SR544).
pub fn read(text: &str) -> Result<Doc, Refusal> {
    read_with(text, &NoLib)
}

/// VUGMAKEMACHINELIB (SR544): [`read`] with the caller's library lookup for `machine <id> lib=<name>`.
pub fn read_with(text: &str, lib: &dyn Lib) -> Result<Doc, Refusal> {
    read_in(text, lib, &BTreeMap::new())
}

/// VUGDOCPARAM (SR1334): THE reader with param overrides (id -> value): an overridden param takes the override (its
/// expression parsed and resolved, never evaluated, and kept), every later expression reads it. [`crate::replay_with`]'s.
pub(crate) fn read_in(text: &str, lib: &dyn Lib, overrides: &BTreeMap<String, f64>) -> Result<Doc, Refusal> {
    let mut doc: Option<Doc> = None;
    let mut st = State { decls: BTreeMap::new(), machine: false, stock: false, setup: false, side: false, fresh: false, photo: false, bodies: BTreeMap::new(), params: BTreeMap::new(), overrides: overrides.clone(), ents: BTreeMap::new(), at: 0, combining: BTreeMap::new(), lin: 0.0, materials: BTreeMap::new(), kinds: BTreeMap::new(), cycled: Vec::new(), touching: Vec::new(), ordered: BTreeMap::new(), standing: Vec::new(), heated: Vec::new(), heat_steps: BTreeMap::new(), warmed: BTreeMap::new(), sources: BTreeMap::new() }; // VUGDOCNAMES (SR1339): ents, at // VUGDOCPHOTOREF (SR652): photo; VUGDOCBOOL (SR1332): bodies; VUGDOCPARAM (SR1334): params
    for (n, raw) in text.split('\n').enumerate() {
        let line = n as u32 + 1;
        let raw = raw.strip_suffix('\r').unwrap_or(raw);
        // DEBUG-NAMES (SR1758): the reader counts bytes; a person's editor counts characters.
        let seen = |r: Refusal| Refusal { col: raw.get(..(r.col as usize).saturating_sub(1)).map_or(r.col, |s| s.chars().count() as u32 + 1), ..r };
        let Some(t) = lex_line(raw, line).map_err(seen)? else { continue };
        if let Some(d) = doc.as_mut() {
            st.at = d.stmts.len() as u32; // VUGDOCNAMES (SR1339): this statement's index
            let s = statement(t, line, &mut st, lib).map_err(seen)?;
            d.stmts.push(s);
            d.lines.push(line);
        } else {
            let d = header(t, line).map_err(seen)?;
            st.lin = d.tol.lin; // VUGPATTERN (SR1351): the whole-number band of an integer slot's expression
            doc = Some(d);
        }
    }
    st.settled()?;
    doc.ok_or(Refusal { line: 1, col: 1, what: What::NoHeader })
}

fn header(t: Toks, line: u32) -> Result<Doc, Refusal> {
    if t.verb != FORMAT {
        return Err(Refusal { line, col: t.vcol, what: What::NoHeader });
    }
    if let Some((_, col)) = t.id {
        return Err(Refusal { line, col, what: What::Trailing });
    }
    let mut f = Fields { line, vcol: t.vcol, items: t.items, lin: 0.0 };
    let vv = f.req("version")?;
    let version = int(&vv, "version", line, 0.0)?;
    if version != VERSION as u64 {
        return Err(Refusal { line, col: vv.col, what: What::Version(version.min(u32::MAX as u64) as u32) });
    }
    let lin = f.f64("lin")?;
    let ang = f.f64("ang")?;
    f.done()?;
    Ok(Doc::new(Tol { lin, ang }))
}

/// One statement by its verb.
fn statement(t: Toks, line: u32, st: &mut State, lib: &dyn Lib) -> Result<Stmt, Refusal> {
    let Toks { verb, vcol, id: tid, mut items } = t;
    // VUGDOCPARAM (SR1334): an unknown verb refuses before any value is evaluated (the same refusal as before); then
    // every `(<expr>)` value is evaluated in document order and its slot recorded (a `param` evaluates its own value).
    if !VERBS.contains(&verb.as_str()) && !CONS_VERBS.contains(&verb.as_str()) {
        return Err(Refusal { line, col: vcol, what: What::UnknownVerb(verb.clone()) });
    }
    let slots = if verb == "param" { BTreeMap::new() } else { drive(&mut items, line, st)? };
    let more = words::several(&verb, tid.as_ref(), &mut items, line, st)?; // FEA-MULTIMATERIAL (SR1587)
    let mut f = Fields { line, vcol, items, lin: st.lin };
    let s = match verb.as_str() {
        "sketch" => {
            let id = need_id(tid, line, vcol)?;
            let o = f.nums::<3>("o")?;
            let z = f.nums::<3>("z")?;
            let x = f.nums::<3>("x")?;
            f.done()?;
            Stmt::Sketch { id: st.declare(id, line, Kind::Sketch, None)?, o, z, x }
        }
        "point" | "line" | "circle" | "arc" => {
            let id = need_id(tid, line, vcol)?;
            let sketch = f.target(st, "sketch", Kind::Sketch)?;
            let s = match verb.as_str() {
                "point" => {
                    let x = f.f64("x")?;
                    let y = f.f64("y")?;
                    Stmt::Point { id: String::new(), sketch: sketch.clone(), at: [x, y] }
                }
                "line" => {
                    let a = f.entity(st, "a", &sketch)?;
                    let b = f.entity(st, "b", &sketch)?;
                    Stmt::Line { id: String::new(), sketch: sketch.clone(), a, b }
                }
                "circle" => {
                    let centre = f.entity(st, "centre", &sketch)?;
                    let r = f.f64("r")?;
                    Stmt::Circle { id: String::new(), sketch: sketch.clone(), centre, r }
                }
                _ => {
                    let centre = f.entity(st, "centre", &sketch)?;
                    let r = f.f64("r")?;
                    let start = f.f64("start")?;
                    let end = f.f64("end")?;
                    Stmt::Arc { id: String::new(), sketch: sketch.clone(), centre, r, start, end }
                }
            };
            f.done()?;
            let name = st.declare(id, line, Kind::Entity, Some(sketch))?;
            st.ents.insert(name.clone(), st.at); // VUGDOCNAMES (SR1339)
            with_id(s, name)
        }
        "extrude" | "revolve" | "sweep" => {
            let id = need_id(tid, line, vcol)?;
            let sketch = f.target(st, "sketch", Kind::Sketch)?;
            let outer = f.entity(st, "outer", &sketch)?;
            let s = if verb == "extrude" {
                let dir = f.nums::<3>("dir")?;
                let length = f.f64("length")?;
                let taper = match f.opt("taper") {
                    Some(v) => Some(num(&v, "taper", line)?), // EXTRUDE-TAPER (SR1628)
                    None => None,
                };
                Stmt::Extrude { id: String::new(), sketch, outer, dir, length, taper }
            } else if verb == "sweep" {
                let path = f.target(st, "path", Kind::Sketch)?; // SWEEP-PATH (SR1629)
                Stmt::Sweep { id: String::new(), sketch, outer, path }
            } else {
                let axis_o = f.nums::<2>("axis_o")?;
                let axis_d = f.nums::<2>("axis_d")?;
                let angle = f.f64("angle")?;
                Stmt::Revolve { id: String::new(), sketch, outer, axis_o, axis_d, angle }
            };
            // VUGDOCBOOL (SR1332): `as=new|join|cut|common` (absent = new) and `into=<body>` (only beside a combine).
            let op = match f.opt("as") {
                None => None,
                Some(v) => match &v.val {
                    Val::Word(w) if w == "new" => None,
                    _ => Some(pick(&v, "as", line, &COMBINES)?),
                },
            };
            let into = match (op, f.opt("into")) {
                (None, Some(iv)) => return Err(Refusal { line, col: iv.col - 5, what: What::IntoOnNew }),
                (Some(_), None) => return Err(Refusal { line, col: vcol, what: What::MissingKey("into") }),
                (Some(_), Some(iv)) => Some(st.body(&iv, "into", line)?),
                (None, None) => None,
            };
            f.done()?;
            let name = st.declare(id, line, Kind::Feature, None)?;
            if let Stmt::Sweep { sketch, path, .. } = &s {
                let of = |k: &str| st.ents.iter().filter(|(e, _)| matches!(st.decls.get(*e), Some((Kind::Entity, Some(x))) if x == k)).map(|(e, i)| (e.clone(), *i)).collect::<Vec<_>>();
                for (w, k) in crate::sweep::words(&of(sketch), &of(path)) {
                    st.ents.insert(w, k); // the sweep's walls are words from here on
                }
            }
            match (op, into) {
                (Some(op), Some(into)) => {
                    st.combining.insert(name.clone(), into.clone()); // VUGPATTERN (SR1351): a pattern may name it
                    Stmt::Combined { feature: alloc::boxed::Box::new(with_id(s, name)), op, into }
                }
                _ => {
                    st.bodies.insert(name.clone(), None);
                    with_id(s, name)
                }
            }
        }
        // VUGDOCBOOL (SR1332): `boolean <id> op=union|difference|intersection a=<body> b=<body>`; both consumed.
        "boolean" => {
            let id = need_id(tid, line, vcol)?;
            let op = f.pick("op", &BOOL_OPS)?;
            let av = f.req("a")?;
            let a = st.body(&av, "a", line)?;
            let bv = f.req("b")?;
            let b = st.body(&bv, "b", line)?;
            if a == b {
                return Err(Refusal { line, col: bv.col, what: What::SameBody(b) });
            }
            f.done()?;
            let name = st.declare(id, line, Kind::Feature, None)?;
            for k in [&a, &b] {
                st.bodies.insert(k.clone(), Some(name.clone()));
            }
            st.bodies.insert(name.clone(), None);
            st.sources.insert(name.clone(), alloc::vec![a.clone(), b.clone()]); // VUGSTUDY (SR1370)
            Stmt::Boolean { id: name, op, a, b }
        }
        // VUG-HOLE-FEATURE (SR1560): hole.rs's grammar.
        "hole" => {
            let id = need_id(tid, line, vcol)?;
            let ov = f.req("on")?;
            let on = st.body(&ov, "on", line)?;
            let face = face_word(&f.req("face")?, "face", line, st)?;
            let hole = hole_fields(&mut f)?;
            f.done()?;
            let id = st.declare(id, line, Kind::Feature, None)?;
            st.combining.insert(id.clone(), on.clone()); // a pattern may name it
            for (w, k) in crate::hole::words(&id, st.at as usize, &hole) {
                st.ents.insert(w, k); // the hole's faces are words from here on
            }
            Stmt::Hole { id, on, face, hole }
        }
        // THREAD-CALLOUT (SR1671): thread.rs's grammar.
        "thread" => {
            let id = need_id(tid, line, vcol)?;
            let ov = f.req("on")?;
            let on = st.body(&ov, "on", line)?;
            let face = face_word(&f.req("face")?, "face", line, st)?;
            let thread = thread_fields(&mut f)?;
            f.done()?;
            Stmt::Thread { id: st.declare(id, line, Kind::Analysis, None)?, on, face, thread }
        }
        // VUGPATTERN (SR1351): the module doc's table.
        "pattern" => {
            let id = need_id(tid, line, vcol)?;
            let ov = f.req("of")?;
            let of = st.pattern_of(&ov, line)?;
            let kv = f.req("kind")?;
            let kind = match &kv.val {
                Val::Word(w) if w == "linear" => PatternKind::Linear { dir: f.nums::<3>("dir")?, spacing: f.f64("spacing")?, rows: None },
                Val::Word(w) if w == "circular" => {
                    let axis_o = f.nums::<3>("axis_o")?;
                    let axis_d = f.nums::<3>("axis_d")?;
                    let av = f.req("angle")?;
                    let angle = match &av.val {
                        Val::Word(w) if w == "full" => None,
                        _ => Some(num(&av, "angle", line)?),
                    };
                    PatternKind::Circular { axis_o, axis_d, angle }
                }
                _ => return Err(bad(&kv, "kind", line)),
            };
            let cv = f.req("count")?;
            let n = int(&cv, "count", line, f.lin)?;
            if n == 0 {
                return Err(bad(&cv, "count", line));
            }
            if n > MAX_PATTERN_COUNT as u64 {
                return Err(Refusal { line, col: cv.col, what: What::TooManyInstances { count: n, max: MAX_PATTERN_COUNT } });
            }
            // PATTERN-GRID (SR1630): the second direction's three keys go together; the whole grid counts against the cap.
            let mut kind = kind;
            if let (PatternKind::Linear { rows, .. }, Some(dv)) = (&mut kind, f.opt("dir2")) {
                let dir = nums::<3>(&dv, "dir2", line)?;
                let spacing = f.f64("spacing2")?;
                let rv = f.req("count2")?;
                let m = int(&rv, "count2", line, f.lin)?;
                if m == 0 {
                    return Err(bad(&rv, "count2", line));
                }
                if n.saturating_mul(m) > MAX_PATTERN_COUNT as u64 {
                    return Err(Refusal { line, col: rv.col, what: What::TooManyInstances { count: n.saturating_mul(m), max: MAX_PATTERN_COUNT } });
                }
                *rows = Some(crate::Rows { dir, spacing, count: m as u32 });
            }
            f.done()?;
            let id = st.declare(id, line, Kind::Feature, None)?;
            Stmt::Pattern { id, of, kind, count: n as u32 }
        }
        // SHELL (SR1552): `shell <id> on=<feature> t=<mm> open=<face word>`; a feature itself, the face word the study's.
        "shell" => {
            let id = need_id(tid, line, vcol)?;
            let on = f.target(st, "on", Kind::Feature)?;
            let t = f.f64("t")?;
            let open = face_word(&f.req("open")?, "open", line, st)?;
            f.done()?;
            Stmt::Shell { id: st.declare(id, line, Kind::Feature, None)?, on, t, open }
        }
        "mirror" => {
            let id = need_id(tid, line, vcol)?;
            let ov = f.req("of")?;
            let of = st.body(&ov, "of", line)?;
            let plane_o = f.nums::<3>("plane_o")?;
            let plane_n = f.nums::<3>("plane_n")?;
            let join = match f.opt("as") {
                None => false,
                Some(v) => match &v.val {
                    Val::Word(w) if w == "new" => false,
                    Val::Word(w) if w == "join" => true,
                    _ => return Err(bad(&v, "as", line)),
                },
            };
            f.done()?;
            let id = st.declare(id, line, Kind::Feature, None)?;
            if !join {
                st.bodies.insert(id.clone(), None);
                st.sources.insert(id.clone(), alloc::vec![of.clone()]); // VUGSTUDY (SR1370)
            }
            Stmt::Mirror { id, of, plane_o, plane_n, join }
        }
        // VUGSTUDY (SR1370): the study statements (the module doc's study table).
        "material" => {
            let id = need_id(tid, line, vcol)?;
            let ov = f.req("of")?;
            let of = st.body(&ov, "of", line)?;
            let lv = f.req("lib")?;
            let lib = ref_word(&lv, "lib", line)?.to_string();
            f.done()?;
            if let Some((first, _)) = st.materials.get(&of) {
                return Err(Refusal { line, col: ov.col, what: What::SecondMaterial { body: of, first: first.clone() } });
            }
            let id = st.declare(id, line, Kind::Material, None)?;
            st.materials.insert(of.clone(), (id.clone(), lib.clone()));
            Stmt::Material { id, of, lib }
        }
        "study" => study::study(need_id(tid, line, vcol)?, f, st)?,
        "support" => study::support(need_id(tid, line, vcol)?, f, st)?,
        "load" => study::load(need_id(tid, line, vcol)?, f, st)?,
        "contact" => words::contact(need_id(tid, line, vcol)?, f, st)?, // FEA-CONTACT (SR1636)
        "heat" => words::heat(need_id(tid, line, vcol)?, f, st)?, // FEA-CONDUCTION (SR1736)
        "machine" => {
            let id = need_id(tid, line, vcol)?;
            // MAKE-SIDES (SR1964): a side may be cut on another machine.
            if st.machine && !core::mem::take(&mut st.fresh) {
                return Err(Refusal { line, col: vcol, what: What::SecondMachine });
            }
            let loaded = match f.opt("loaded") {
                Some(v) => Some(int_max(&v, "loaded", line, u32::MAX as u64, f.lin)? as u32),
                None => None,
            };
            // VUGMAKEMACHINELIB (SR544): `lib=<name>` takes the machine, its axes and tools from the library; the part
            // keeps its id and `loaded`, every other machine key is unknown beside it.
            if let Some(lv) = f.opt("lib") {
                f.done()?;
                let m = lib_machine(&lv, line, lib)?;
                st.machine = true;
                let id = st.declare(id, line, Kind::Machine, None)?;
                return Ok(Stmt::Machine(MachineStmt { id, loaded, ..m }));
            }
            let name = f.text("name")?;
            let kind = f.pick("kind", &MACHINE_KINDS)?;
            let kinematics = f.pick("kinematics", &KINEMATICS)?;
            let units = f.pick("units", &UNITS)?;
            let ev = f.req("envelope")?;
            let envelope = aabb(&ev, "envelope", line)?;
            let safe_z = f.f64("safe_z")?;
            let pk = f.pick("power", &POWER_KINDS)?;
            let max = f.f64("power_max")?;
            let ask_above = f.f64("ask_above")?;
            f.done()?;
            st.machine = true;
            let id = st.declare(id, line, Kind::Machine, None)?;
            Stmt::Machine(MachineStmt {
                id,
                name,
                kind,
                kinematics,
                units,
                envelope,
                safe_z,
                power: Power { kind: pk, max, ask_above },
                loaded,
                lib: None, // VUGMAKEMACHINELIB (SR544)
            })
        }
        "side" => ops::side(need_id(tid, line, vcol)?, f, st, vcol)?, // MAKE-SIDES (SR1964)
        "axis" | "tool" | "stock" | "fixture" | "setup" | "holder" | "nose" => {
            no_id(&tid, line)?;
            if !st.machine {
                return Err(Refusal { line, col: vcol, what: What::Orphan });
            }
            let s = match verb.as_str() {
                "axis" => Stmt::Axis(Axis {
                    id: f.pick("axis", &AXES)?,
                    min: f.f64("min")?,
                    max: f.f64("max")?,
                    max_feed: f.f64("max_feed")?,
                    max_accel: f.f64("max_accel")?,
                    rapid: f.f64("rapid")?,
                }),
                "setup" => setup_stmt(&mut f, st, vcol)?, // MAKE-VERIFY (SR1955)
                "tool" => tool_stmt(&mut f)?,
                "holder" => Stmt::Holder(ops::holder(&mut f)?), // MAKE-HOLDER (SR1963)
                "nose" => Stmt::Nose(ops::stack(&mut f)?),
                "stock" => {
                    if st.stock {
                        return Err(Refusal { line, col: vcol, what: What::SecondStock });
                    }
                    let sv = f.req("shape")?;
                    let shape = match &sv.val {
                        Val::Word(w) if w == "box" => StockShape::Box { size: f.vec3("size")? },
                        Val::Word(w) if w == "cylinder" => {
                            StockShape::Cylinder { radius: f.f64("radius")?, height: f.f64("height")? }
                        }
                        _ => return Err(bad(&sv, "shape", line)),
                    };
                    let origin = f.vec3("origin")?;
                    st.stock = true;
                    Stmt::Stock(Stock { shape, origin })
                }
                _ => {
                    let name = f.text("name")?;
                    let kv = f.req("keepout")?;
                    let mut keepout = Vec::new();
                    for b in list(&kv, "keepout", line)? {
                        keepout.push(aabb(b, "keepout", line)?);
                    }
                    Stmt::Fixture(Fixture { name, keepout })
                }
            };
            f.done()?;
            s
        }
        "drill" | "contour" | "pocket" | "face" | "print_layers" | "laser_cut" | "slice" | "rest" | "turn" | "bore" | "part_off" | "cut_thread" | "countersink" | "counterbore" | "bevel" => {
            let id = need_id(tid, line, vcol)?;
            // A thread is a note on a face, and no feature.
            let on = f.target(st, "on", if verb == "cut_thread" { Kind::Analysis } else { Kind::Feature })?;
            let op = op_stmt(&verb, &mut f)?;
            f.done()?;
            op.stmt(st.declare(id, line, Kind::Op, None)?, on)
        }
        // VUGFACEFILLET (SR511): `fillet <id> on=<feature> edges=[<word> ...] r=` / `chamfer ... d1= d2=`; a feature
        // itself, so an Op or a later edit may stand on it. VUGDOCNAMES (SR1339): every word index form -> the bare
        // statement (today's Doc); any source word -> `Stmt::Referenced`, every word canonical.
        "fillet" | "chamfer" => {
            let id = need_id(tid, line, vcol)?;
            let on = f.target(st, "on", Kind::Feature)?;
            let ev = f.req("edges")?;
            let words = edge_words(&ev, "edges", line, st)?;
            let vals = if verb == "fillet" { [f.f64("r")?, 0.0] } else { [f.f64("d1")?, f.f64("d2")?] };
            f.done()?;
            let id = st.declare(id, line, Kind::Feature, None)?;
            let edit = |edges: Vec<brep_core::Name>| {
                if verb == "fillet" {
                    Stmt::Fillet { id: id.clone(), on: on.clone(), edges, r: vals[0] }
                } else {
                    Stmt::Chamfer { id: id.clone(), on: on.clone(), edges, d1: vals[0], d2: vals[1] }
                }
            };
            match words {
                Words::Index(n) => edit(n),
                Words::Source(t) => Stmt::Referenced { edit: Box::new(edit(Vec::new())), edges: t },
            }
        }
        "scan" => {
            let id = need_id(tid, line, vcol)?;
            let path = f.text("path")?;
            let pv = f.req("pose")?;
            let pose = match &pv.val {
                Val::Word(w) if w == "identity" => Pose::Identity,
                Val::Word(w) if w == "turntable" => Pose::Turntable,
                Val::Word(w) if w == "file" => Pose::File(f.text("poses")?),
                Val::Word(w) if w == "icp" => Pose::Icp,
                _ => return Err(bad(&pv, "pose", line)),
            };
            let confidence = f.f64("confidence")?;
            f.done()?;
            Stmt::Scan { id: st.declare(id, line, Kind::Scan, None)?, path, pose, confidence }
        }
        // VUGDOCPHOTOREF (SR652): `photo path="<file>" pitch=<mm>` — no id, no reference, one per document, on any line
        // after the header (the face writes it first). An older build refuses the verb by name (`UnknownVerb`).
        "photo" => {
            no_id(&tid, line)?;
            if st.photo {
                return Err(Refusal { line, col: vcol, what: What::SecondPhoto });
            }
            let path = f.text("path")?;
            let pitch_mm = f.f64("pitch")?;
            let h = match f.opt("h") { Some(v) => Some(nums::<9>(&v, "h", line)?), None => None }; // VUGDOCPHOTOREFCROP (SR660): the optional frame, nine finite numbers
            f.done()?;
            st.photo = true;
            Stmt::Photo { path, pitch_mm, h }
        }
        // VUGDOCPARAM (SR1334): `param <id> value=<f64 | (expr)>`; declared after its value, so it cannot name itself.
        "param" => {
            let (id, icol) = need_id(tid, line, vcol)?;
            let b = id.as_bytes();
            if !(b[0].is_ascii_alphabetic() || b[0] == b'_') || !b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'_') {
                return Err(Refusal { line, col: icol, what: What::BadId });
            }
            let vv = f.req("value")?;
            f.done()?;
            let over = st.overrides.get(&id).copied();
            let at = |(col, what): Bad| Refusal { line, col, what };
            let (value, ex) = match &vv.val {
                Val::Expr { src, .. } => {
                    let n = expr::parse(src, vv.col + 1).map_err(at)?;
                    let look = |p: &str, c: u32| st.look(p, c);
                    let value = match over {
                        Some(o) => {
                            expr::resolve(&n, &look).map_err(at)?;
                            o
                        }
                        None => expr::eval(&n, &look).map_err(at)?,
                    };
                    (value, Some(expr::strip(n)))
                }
                _ => {
                    let lit = num(&vv, "value", line)?;
                    (over.unwrap_or(lit), None)
                }
            };
            let id = st.declare((id, icol), line, Kind::Param, None)?;
            st.params.insert(id.clone(), value);
            Stmt::Param { id, value, expr: ex }
        }
        _ => match constraint(&verb, &mut f, st)? {
            Some((sketch, c)) => {
                let id = need_id(tid, line, vcol)?;
                f.done()?;
                let name = st.declare(id, line, Kind::Constraint, Some(sketch.clone()))?;
                Stmt::Constraint { id: name, sketch, c }
            }
            None => return Err(Refusal { line, col: vcol, what: What::UnknownVerb(verb.clone()) }),
        },
    };
    let s = s.with_more(more);
    // VUGDOCPARAM (SR1334): a statement with an expression is wrapped, its own fields holding the values.
    Ok(if slots.is_empty() { s } else { Stmt::Driven { stmt: Box::new(s), exprs: slots } })
}

/// VUGDOCPARAM (SR1334): every verb `statement` types besides the constraints (an unknown one is `UnknownVerb`).
const VERBS: [&str; 49] = [
    "sketch", "point", "line", "circle", "arc", "extrude", "revolve", "boolean", "machine", "axis", "tool", "stock",
    "fixture", "drill", "contour", "pocket", "face", "print_layers", "laser_cut", "slice", "rest", "turn", "fillet", "chamfer",
    "scan", "photo", "param", "pattern", "mirror", // VUGPATTERN (SR1351)
    "material", "study", "support", "load", // VUGSTUDY (SR1370)
    "shell", // SHELL (SR1552)
    "hole", // VUG-HOLE-FEATURE (SR1560)
    "contact", // FEA-CONTACT (SR1636)
    "heat", // FEA-CONDUCTION (SR1736)
    "sweep", // SWEEP-PATH (SR1629)
    "thread", // THREAD-CALLOUT (SR1671)
    "setup", // MAKE-VERIFY (SR1955)
    "side", // MAKE-SIDES (SR1964)
    "countersink", "counterbore", "bevel", "bore", "part_off", "cut_thread", // MAKE-SINK-BEVEL (SR1965), MAKE-TURN-INSIDE (SR1966), MAKE-PART-OFF (SR1967), MAKE-THREAD-CUT (SR1968)
    "holder", "nose", // MAKE-HOLDER (SR1963)
];

/// VUGDOCPARAM (SR1334): the pre-pass — each `(<expr>)` leaf of every item, left to right, parsed at its column,
/// evaluated with the params declared so far, its value set in place and its expression recorded by `Slot { key, at }`
/// (`at` counts every leaf of the key's value, which in an f64 key is every number: the writer's count).
fn drive(items: &mut [Item], line: u32, st: &State) -> Result<BTreeMap<Slot, crate::Expr>, Refusal> {
    fn walk(v: &mut V, key: &str, at: &mut u32, line: u32, st: &State, out: &mut BTreeMap<Slot, crate::Expr>) -> Result<(), Refusal> {
        let col = v.col;
        match &mut v.val {
            Val::List(xs) => {
                for x in xs.iter_mut() {
                    walk(x, key, at, line, st, out)?;
                }
                return Ok(());
            }
            Val::Expr { src, value } => {
                let r = |(col, what): Bad| Refusal { line, col, what };
                let n = expr::parse(src, col + 1).map_err(r)?;
                *value = Some(expr::eval(&n, &|p: &str, c: u32| st.look(p, c)).map_err(r)?);
                out.insert(Slot { key: key.to_string(), at: *at }, expr::strip(n));
            }
            _ => {}
        }
        *at += 1;
        Ok(())
    }
    let mut out = BTreeMap::new();
    for it in items.iter_mut() {
        let mut at = 0u32;
        walk(&mut it.v, &it.key, &mut at, line, st, &mut out)?;
    }
    Ok(out)
}

/// The statement with its declared id filled in.
fn with_id(mut s: Stmt, name: String) -> Stmt {
    match &mut s {
        Stmt::Point { id, .. }
        | Stmt::Line { id, .. }
        | Stmt::Circle { id, .. }
        | Stmt::Arc { id, .. }
        | Stmt::Extrude { id, .. }
        | Stmt::Sweep { id, .. }
        | Stmt::Revolve { id, .. } => *id = name,
        _ => {}
    }
    s
}

// VUGSHELL (SR1551): the word road lives in lex_words.rs (a pure move under the file cap).
#[path = "lex_words.rs"]
mod words;
use words::{Words, edge_words, face_word};

// SR2025: the tokens, the state, the values and the study statements live in their own files (pure moves).
#[path = "lex_tokens.rs"]
mod tokens;
#[path = "lex_state.rs"]
mod state;
#[path = "lex_fields.rs"]
mod fields;
#[path = "lex_study.rs"]
mod study;
use fields::*;
use state::{Kind, State};
use tokens::{Item, Toks, V, Val, lex_line, valid_id};

// VUGCUT (SR1560): the constraint / Op statements and the machine library live in lex_ops.rs and lex_lib.rs (pure moves).
#[path = "lex_ops.rs"]
mod ops;
use ops::{CONS_VERBS, constraint, hole_fields, op_stmt, setup_stmt, tool_stmt, thread_fields};
#[path = "lex_lib.rs"]
mod library;
pub use library::HeldLib;
use library::{NoLib, lib_machine};
