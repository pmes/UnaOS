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
use crate::{LOAD_KEYS, LoadKind, SupportKind}; // VUGSTUDY (SR1370)
use crate::expr::{self, Bad}; // VUGDOCPARAM (SR1334)
use alloc::boxed::Box; // VUGMAKEMACHINELIB (SR544)

/// A lexed value and the column it starts at.
#[derive(Clone, Debug)]
struct V {
    val: Val,
    col: u32,
}

#[derive(Clone, Debug)]
enum Val {
    Str(String),
    Word(String),
    List(Vec<V>),
    /// VUGDOCPARAM (SR1334): `(<expr>)` — the text between the parentheses (its first byte at the value's column + 1)
    /// and, once the statement's pre-pass evaluated it, its value (the header and `param` take it otherwise).
    Expr { src: String, value: Option<f64> },
}

struct Item {
    key: String,
    kcol: u32,
    v: V,
}

struct Toks {
    verb: String,
    vcol: u32,
    id: Option<(String, u32)>,
    items: Vec<Item>,
}

/// A word ends at white space or one of these.
fn is_stop(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'"' | b'[' | b']' | b'#' | b'=')
}

fn valid_verb(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty() && b[0].is_ascii_lowercase() && b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'_' || *c == b'-')
}

fn valid_key(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty() && b[0].is_ascii_lowercase() && b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'_')
}

fn valid_id(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
}

struct Cur<'a> {
    s: &'a str,
    pos: usize,
    line: u32,
}

impl<'a> Cur<'a> {
    fn peek(&self) -> Option<u8> {
        self.s.as_bytes().get(self.pos).copied()
    }
    fn col(&self) -> u32 {
        self.pos as u32 + 1
    }
    fn at(&self, col: u32, what: What) -> Refusal {
        Refusal { line: self.line, col, what }
    }
    fn ws(&mut self) {
        while matches!(self.peek(), Some(b' ') | Some(b'\t')) {
            self.pos += 1;
        }
    }
    /// The end of the statement: the end of the line or a comment.
    fn at_end(&self) -> bool {
        matches!(self.peek(), None | Some(b'#'))
    }
    fn word(&mut self) -> &'a str {
        let st = self.pos;
        while let Some(b) = self.peek() {
            if is_stop(b) {
                break;
            }
            self.pos += 1;
        }
        &self.s[st..self.pos]
    }
    /// A string, the cursor on its opening quote: the ONE escaping rule.
    fn string(&mut self) -> Result<String, Refusal> {
        let open = self.col();
        self.pos += 1;
        let mut out = String::new();
        loop {
            let Some(c) = self.s[self.pos..].chars().next() else {
                return Err(self.at(open, What::Unterminated));
            };
            match c {
                '"' => {
                    self.pos += 1;
                    return Ok(out);
                }
                '\\' => {
                    let ecol = self.col();
                    self.pos += 1;
                    let Some(e) = self.peek() else {
                        return Err(self.at(open, What::Unterminated));
                    };
                    self.pos += 1;
                    match e {
                        b'\\' => out.push('\\'),
                        b'"' => out.push('"'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            if self.peek() != Some(b'{') {
                                return Err(self.at(ecol, What::BadEscape));
                            }
                            self.pos += 1;
                            let st = self.pos;
                            while matches!(self.peek(), Some(h) if h.is_ascii_hexdigit()) {
                                self.pos += 1;
                            }
                            let hex = &self.s[st..self.pos];
                            if hex.is_empty() || hex.len() > 6 || self.peek() != Some(b'}') {
                                return Err(self.at(ecol, What::BadEscape));
                            }
                            self.pos += 1;
                            let ch = u32::from_str_radix(hex, 16).ok().and_then(char::from_u32);
                            match ch {
                                Some(ch) => out.push(ch),
                                None => return Err(self.at(ecol, What::BadEscape)),
                            }
                        }
                        _ => return Err(self.at(ecol, What::BadEscape)),
                    }
                }
                c => {
                    out.push(c);
                    self.pos += c.len_utf8();
                }
            }
        }
    }
    /// A value for `key`: a string, a list or a word.
    fn value(&mut self, key: &str) -> Result<V, Refusal> {
        let col = self.col();
        match self.peek() {
            Some(b'"') => Ok(V { val: Val::Str(self.string()?), col }),
            // VUGDOCPARAM (SR1334): `(` opens an expression that runs to its matching `)` on this line.
            Some(b'(') => {
                let b = self.s.as_bytes();
                let mut depth = 0u32;
                let mut close = None;
                for (i, &c) in b.iter().enumerate().skip(self.pos) {
                    match c {
                        b'(' => depth += 1,
                        b')' => {
                            depth -= 1;
                            if depth == 0 {
                                close = Some(i);
                                break;
                            }
                        }
                        _ => {}
                    }
                }
                let Some(close) = close else { return Err(self.at(col, What::Unterminated)) };
                let src = self.s[self.pos + 1..close].to_string();
                self.pos = close + 1;
                Ok(V { val: Val::Expr { src, value: None }, col })
            }
            Some(b'[') => {
                self.pos += 1;
                let mut items = Vec::new();
                loop {
                    self.ws();
                    match self.peek() {
                        None | Some(b'#') => return Err(self.at(col, What::Unterminated)),
                        Some(b']') => {
                            self.pos += 1;
                            return Ok(V { val: Val::List(items), col });
                        }
                        _ => items.push(self.value(key)?),
                    }
                }
            }
            _ => {
                let w = self.word();
                if w.is_empty() {
                    return Err(self.at(col, What::BadValue { key: key.to_string() }));
                }
                Ok(V { val: Val::Word(w.to_string()), col })
            }
        }
    }
}

/// One line to its tokens, or None for a blank / comment-only line.
fn lex_line(s: &str, line: u32) -> Result<Option<Toks>, Refusal> {
    let mut c = Cur { s, pos: 0, line };
    c.ws();
    if c.at_end() {
        return Ok(None);
    }
    let vcol = c.col();
    let verb = c.word();
    if !valid_verb(verb) {
        return Err(c.at(vcol, What::BadVerb));
    }
    let mut t = Toks { verb: verb.to_string(), vcol, id: None, items: Vec::new() };
    loop {
        let before = c.pos;
        c.ws();
        if c.at_end() {
            break;
        }
        if c.pos == before {
            return Err(c.at(c.col(), What::Trailing));
        }
        let hcol = c.col();
        let head = c.word();
        if c.peek() == Some(b'=') {
            if !valid_key(head) {
                return Err(c.at(hcol, What::Trailing));
            }
            c.pos += 1;
            if t.items.iter().any(|i| i.key == head) {
                return Err(c.at(hcol, What::DuplicateKey(head.to_string())));
            }
            let v = c.value(head)?;
            t.items.push(Item { key: head.to_string(), kcol: hcol, v });
        } else {
            if head.is_empty() || t.id.is_some() || !t.items.is_empty() {
                return Err(c.at(hcol, What::Trailing));
            }
            if !valid_id(head) {
                return Err(c.at(hcol, What::BadId));
            }
            t.id = Some((head.to_string(), hcol));
        }
    }
    Ok(Some(t))
}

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
    let mut st = State { decls: BTreeMap::new(), machine: false, stock: false, photo: false, bodies: BTreeMap::new(), params: BTreeMap::new(), overrides: overrides.clone(), ents: BTreeMap::new(), at: 0, combining: BTreeMap::new(), lin: 0.0, materials: BTreeMap::new(), sources: BTreeMap::new() }; // VUGDOCNAMES (SR1339): ents, at // VUGDOCPHOTOREF (SR652): photo; VUGDOCBOOL (SR1332): bodies; VUGDOCPARAM (SR1334): params
    for (n, raw) in text.split('\n').enumerate() {
        let line = n as u32 + 1;
        let raw = raw.strip_suffix('\r').unwrap_or(raw);
        let Some(t) = lex_line(raw, line)? else { continue };
        if let Some(d) = doc.as_mut() {
            st.at = d.stmts.len() as u32; // VUGDOCNAMES (SR1339): this statement's index
            let s = statement(t, line, &mut st, lib)?;
            d.stmts.push(s);
            d.lines.push(line);
        } else {
            let d = header(t, line)?;
            st.lin = d.tol.lin; // VUGPATTERN (SR1351): the whole-number band of an integer slot's expression
            doc = Some(d);
        }
    }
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Sketch,
    Entity,
    Constraint,
    Feature,
    Machine,
    Op,
    Scan,
    /// VUGDOCPARAM (SR1334)
    Param,
    /// VUGSTUDY (SR1370): a `material`, a `study`, and a support or load (named by nothing).
    Material,
    Study,
    Analysis,
}

struct State {
    /// Every declared id: its kind and, for an entity or constraint, its sketch.
    decls: BTreeMap<String, (Kind, Option<String>)>,
    machine: bool,
    stock: bool,
    /// VUGDOCPHOTOREF (SR652): a `photo` statement was read (one per document).
    photo: bool,
    /// VUGDOCBOOL (SR1332): every body (opened by an extrude / revolve with `as=new`, or a boolean) and the boolean that
    /// consumed it, if one did.
    bodies: BTreeMap<String, Option<String>>,
    /// VUGDOCPARAM (SR1334): each param's value so far, and the overrides a [`crate::replay_with`] re-read carries.
    params: BTreeMap<String, f64>,
    overrides: BTreeMap<String, f64>,
    /// VUGDOCNAMES (SR1339): each entity id and the index of the statement that declared it (replay's `EntityId`), and
    /// the index of the statement being read.
    ents: BTreeMap<String, u32>,
    at: u32,
    /// VUGPATTERN (SR1351): each combining extrude / revolve and the body it combines into (what a pattern's `of=` may
    /// name), and the header's `lin` (an integer slot's whole-number band).
    combining: BTreeMap<String, String>,
    lin: f64,
    /// VUGSTUDY (SR1370): each body's material (body -> (material statement id, library id)), and the bodies a new body
    /// was made from (a boolean's `a` and `b`, a new mirror's `of`): what `NoMaterial` names.
    materials: BTreeMap<String, (String, String)>,
    sources: BTreeMap<String, Vec<String>>,
}

impl State {
    fn declare(&mut self, id: (String, u32), line: u32, kind: Kind, sketch: Option<String>) -> Result<String, Refusal> {
        if self.decls.contains_key(&id.0) {
            return Err(Refusal { line, col: id.1, what: What::DuplicateId(id.0) });
        }
        self.decls.insert(id.0.clone(), (kind, sketch));
        Ok(id.0)
    }

    /// A reference to an earlier statement of kind `want` (`sketch=`, `on=`).
    fn target(&self, v: &V, key: &str, line: u32, want: Kind) -> Result<String, Refusal> {
        let name = ref_word(v, key, line)?;
        match self.decls.get(name) {
            None => Err(Refusal { line, col: v.col, what: What::UnknownRef(name.to_string()) }),
            Some((k, _)) if *k != want => Err(Refusal { line, col: v.col, what: What::WrongTarget(name.to_string()) }),
            Some(_) => Ok(name.to_string()),
        }
    }

    /// An entity of sketch `sk` named by `name` (at `col`).
    fn entity_name(&self, name: &str, col: u32, line: u32, sk: &str) -> Result<String, Refusal> {
        match self.decls.get(name) {
            None => Err(Refusal { line, col, what: What::UnknownRef(name.to_string()) }),
            Some((Kind::Entity, Some(s))) if s == sk => Ok(name.to_string()),
            Some((Kind::Entity, _)) => Err(Refusal { line, col, what: What::CrossSketch(name.to_string()) }),
            Some(_) => Err(Refusal { line, col, what: What::WrongTarget(name.to_string()) }),
        }
    }

    /// VUGDOCBOOL (SR1332): a body reference (`into=`, `a=`, `b=`): declared on an earlier line (`UnknownRef`), a body
    /// (`WrongTarget`), not consumed by an earlier boolean (`Consumed`).
    fn body(&self, v: &V, key: &str, line: u32) -> Result<String, Refusal> {
        let name = ref_word(v, key, line)?;
        let at = |what| Err(Refusal { line, col: v.col, what });
        match (self.decls.contains_key(name), self.bodies.get(name)) {
            (false, _) => at(What::UnknownRef(name.to_string())),
            (true, None) => at(What::WrongTarget(name.to_string())),
            (true, Some(Some(by))) => at(What::Consumed { body: name.to_string(), by: by.clone() }),
            (true, Some(None)) => Ok(name.to_string()),
        }
    }

    /// VUGDOCPARAM (SR1334): an expression's identifier: an earlier param's value (`UnknownRef` for an undeclared,
    /// later or self reference, `WrongTarget` for another kind of statement), at its column.
    fn look(&self, name: &str, col: u32) -> Result<f64, Bad> {
        match self.decls.get(name) {
            None => Err((col, What::UnknownRef(name.to_string()))),
            Some((Kind::Param, _)) => Ok(self.params.get(name).copied().unwrap_or(0.0)),
            Some(_) => Err((col, What::WrongTarget(name.to_string()))),
        }
    }

    /// VUGPATTERN (SR1351): a pattern's `of=`: declared earlier (`UnknownRef`), a feature (`WrongTarget`), a combining
    /// extrude / revolve (`NotPatternable`), its body not consumed by a boolean since (`Consumed`).
    fn pattern_of(&self, v: &V, line: u32) -> Result<String, Refusal> {
        let name = ref_word(v, "of", line)?;
        let at = |what| Err(Refusal { line, col: v.col, what });
        match self.decls.get(name) {
            None => at(What::UnknownRef(name.to_string())),
            Some((Kind::Feature, _)) => match self.combining.get(name) {
                None => at(What::NotPatternable(name.to_string())),
                Some(body) => match self.bodies.get(body) {
                    Some(Some(by)) => at(What::Consumed { body: body.clone(), by: by.clone() }),
                    _ => Ok(name.to_string()),
                },
            },
            Some(_) => at(What::WrongTarget(name.to_string())),
        }
    }

    /// VUGSTUDY (SR1370): the materials of the bodies `body` was made from, recursively (a boolean of booleans), each
    /// (body, library id), in order; empty when none has one.
    fn near_materials(&self, body: &str) -> Vec<(String, String)> {
        let mut out = Vec::new();
        let mut todo: Vec<String> = self.sources.get(body).cloned().unwrap_or_default();
        let mut seen: Vec<String> = Vec::new();
        while !todo.is_empty() {
            let b = todo.remove(0);
            if seen.contains(&b) {
                continue;
            }
            seen.push(b.clone());
            match self.materials.get(&b) {
                Some((_, lib)) => out.push((b, lib.clone())),
                None => todo.extend(self.sources.get(&b).cloned().unwrap_or_default()),
            }
        }
        out
    }

    fn entity(&self, v: &V, key: &str, line: u32, sk: &str) -> Result<String, Refusal> {
        let name = ref_word(v, key, line)?;
        self.entity_name(name, v.col, line, sk)
    }

    fn pref(&self, v: &V, key: &str, line: u32, sk: &str) -> Result<PRef, Refusal> {
        let Val::Word(w) = &v.val else {
            return Err(Refusal { line, col: v.col, what: What::BadValue { key: key.to_string() } });
        };
        let (base, suffix) = match w.split_once('.') {
            Some((b, s)) => (b, Some(s)),
            None => (w.as_str(), None),
        };
        if !valid_id(base) {
            return Err(Refusal { line, col: v.col, what: What::BadValue { key: key.to_string() } });
        }
        let id = self.entity_name(base, v.col, line, sk)?;
        match suffix {
            None => Ok(PRef::Point(id)),
            Some("centre") => Ok(PRef::Centre(id)),
            Some("start") => Ok(PRef::Start(id)),
            Some("end") => Ok(PRef::End(id)),
            Some(_) => Err(Refusal { line, col: v.col, what: What::BadValue { key: key.to_string() } }),
        }
    }
}

/// A word that is a valid id.
fn ref_word<'v>(v: &'v V, key: &str, line: u32) -> Result<&'v str, Refusal> {
    match &v.val {
        Val::Word(w) if valid_id(w) => Ok(w),
        _ => Err(Refusal { line, col: v.col, what: What::BadValue { key: key.to_string() } }),
    }
}

fn bad(v: &V, key: &str, line: u32) -> Refusal {
    Refusal { line, col: v.col, what: What::BadValue { key: key.to_string() } }
}

fn num(v: &V, key: &str, line: u32) -> Result<f64, Refusal> {
    // VUGDOCPARAM (SR1334): an evaluated expression is its value; an unevaluated one (the header) is no value here.
    if let Val::Expr { value, .. } = &v.val {
        return value.ok_or_else(|| bad(v, key, line));
    }
    let Val::Word(w) = &v.val else { return Err(bad(v, key, line)) };
    let x: f64 = w.parse().map_err(|_| Refusal { line, col: v.col, what: What::BadNumber })?;
    if !x.is_finite() {
        return Err(Refusal { line, col: v.col, what: What::NonFinite });
    }
    Ok(x)
}

/// THE integer slot (every one: machine `loaded`, tool `number` / `nof`, the Ops' `tool` / `perimeters` / `top_layers` /
/// `bottom_layers` / `after` / `passes`, a pattern's `count`; the header's `version`). VUGPATTERN (SR1351,
/// VUG-DOC-PARAM-INT): an evaluated `(<expr>)` is its value w = round(v) (half away from zero) when |v - w| <= `lin`, the
/// document's one Tol (5.9999999999 is 6); else `NotAnInteger { key, value }` at the value's column (5.5); a negative w
/// is `BadNumber` (the literal `-1`'s refusal). An unevaluated expression (the header's: never driven) is `BadNumber`.
fn int(v: &V, key: &str, line: u32, lin: f64) -> Result<u64, Refusal> {
    if let Val::Expr { value, .. } = &v.val {
        let at = |what| Refusal { line, col: v.col, what };
        let Some(x) = *value else { return Err(at(What::BadNumber)) };
        let w = libm::round(x);
        if !(libm::fabs(x - w) <= lin) {
            return Err(at(What::NotAnInteger { key: key.to_string(), value: x }));
        }
        if w < 0.0 || w >= 18446744073709551616.0 {
            return Err(at(What::BadNumber));
        }
        return Ok(w as u64);
    }
    let Val::Word(w) = &v.val else { return Err(bad(v, key, line)) };
    w.parse::<u64>().map_err(|_| Refusal { line, col: v.col, what: What::BadNumber })
}

fn int_max(v: &V, key: &str, line: u32, max: u64, lin: f64) -> Result<u64, Refusal> {
    let n = int(v, key, line, lin)?;
    if n > max {
        return Err(Refusal { line, col: v.col, what: What::BadNumber });
    }
    Ok(n)
}

fn list<'v>(v: &'v V, key: &str, line: u32) -> Result<&'v [V], Refusal> {
    match &v.val {
        Val::List(xs) => Ok(xs),
        _ => Err(bad(v, key, line)),
    }
}

fn nums<const N: usize>(v: &V, key: &str, line: u32) -> Result<[f64; N], Refusal> {
    let xs = list(v, key, line)?;
    if xs.len() != N {
        return Err(bad(v, key, line));
    }
    let mut out = [0.0; N];
    for (o, x) in out.iter_mut().zip(xs) {
        *o = num(x, key, line)?;
    }
    Ok(out)
}

fn vec3(v: &V, key: &str, line: u32) -> Result<Vec3, Refusal> {
    let [x, y, z] = nums::<3>(v, key, line)?;
    Ok(Vec3 { x, y, z })
}

fn aabb(v: &V, key: &str, line: u32) -> Result<Aabb3, Refusal> {
    let xs = list(v, key, line)?;
    if xs.len() != 2 {
        return Err(bad(v, key, line));
    }
    Ok(Aabb3 { min: vec3(&xs[0], key, line)?, max: vec3(&xs[1], key, line)? })
}

fn pts(v: &V, key: &str, line: u32) -> Result<Vec<Vec2>, Refusal> {
    let mut out = Vec::new();
    for p in list(v, key, line)? {
        let [x, y] = nums::<2>(p, key, line)?;
        out.push(Vec2 { x, y });
    }
    Ok(out)
}

fn polys(v: &V, key: &str, line: u32) -> Result<Vec<Vec<Vec2>>, Refusal> {
    let mut out = Vec::new();
    for p in list(v, key, line)? {
        out.push(pts(p, key, line)?);
    }
    Ok(out)
}

fn text(v: &V, key: &str, line: u32) -> Result<String, Refusal> {
    match &v.val {
        Val::Str(s) => Ok(s.clone()),
        _ => Err(bad(v, key, line)),
    }
}

fn pick<T: Copy>(v: &V, key: &str, line: u32, table: &[(&'static str, T)]) -> Result<T, Refusal> {
    match &v.val {
        Val::Word(w) => of_word(table, w).ok_or_else(|| bad(v, key, line)),
        _ => Err(bad(v, key, line)),
    }
}

/// The key=value items of one statement, taken by name; whatever is left is an unknown key.
struct Fields {
    line: u32,
    vcol: u32,
    items: Vec<Item>,
    /// VUGPATTERN (SR1351): the document's `lin`, THE integer slot's whole-number band.
    lin: f64,
}

impl Fields {
    fn opt(&mut self, k: &str) -> Option<V> {
        let i = self.items.iter().position(|it| it.key == k)?;
        Some(self.items.remove(i).v)
    }
    fn req(&mut self, k: &'static str) -> Result<V, Refusal> {
        self.opt(k).ok_or(Refusal { line: self.line, col: self.vcol, what: What::MissingKey(k) })
    }
    fn f64(&mut self, k: &'static str) -> Result<f64, Refusal> {
        let v = self.req(k)?;
        num(&v, k, self.line)
    }
    fn u32(&mut self, k: &'static str) -> Result<u32, Refusal> {
        let v = self.req(k)?;
        Ok(int_max(&v, k, self.line, u32::MAX as u64, self.lin)? as u32)
    }
    fn nums<const N: usize>(&mut self, k: &'static str) -> Result<[f64; N], Refusal> {
        let v = self.req(k)?;
        nums::<N>(&v, k, self.line)
    }
    fn vec3(&mut self, k: &'static str) -> Result<Vec3, Refusal> {
        let v = self.req(k)?;
        vec3(&v, k, self.line)
    }
    fn vec2(&mut self, k: &'static str) -> Result<Vec2, Refusal> {
        let [x, y] = self.nums::<2>(k)?;
        Ok(Vec2 { x, y })
    }
    fn pts(&mut self, k: &'static str) -> Result<Vec<Vec2>, Refusal> {
        let v = self.req(k)?;
        pts(&v, k, self.line)
    }
    fn polys(&mut self, k: &'static str) -> Result<Vec<Vec<Vec2>>, Refusal> {
        let v = self.req(k)?;
        polys(&v, k, self.line)
    }
    fn text(&mut self, k: &'static str) -> Result<String, Refusal> {
        let v = self.req(k)?;
        text(&v, k, self.line)
    }
    fn pick<T: Copy>(&mut self, k: &'static str, table: &[(&'static str, T)]) -> Result<T, Refusal> {
        let v = self.req(k)?;
        pick(&v, k, self.line, table)
    }
    fn target(&mut self, st: &State, k: &'static str, want: Kind) -> Result<String, Refusal> {
        let v = self.req(k)?;
        st.target(&v, k, self.line, want)
    }
    fn entity(&mut self, st: &State, k: &'static str, sk: &str) -> Result<String, Refusal> {
        let v = self.req(k)?;
        st.entity(&v, k, self.line, sk)
    }
    fn pref(&mut self, st: &State, k: &'static str, sk: &str) -> Result<PRef, Refusal> {
        let v = self.req(k)?;
        st.pref(&v, k, self.line, sk)
    }
    fn done(self) -> Result<(), Refusal> {
        match self.items.into_iter().next() {
            None => Ok(()),
            Some(it) => Err(Refusal { line: self.line, col: it.kcol, what: What::UnknownKey(it.key) }),
        }
    }
}

fn need_id(t_id: Option<(String, u32)>, line: u32, vcol: u32) -> Result<(String, u32), Refusal> {
    t_id.ok_or(Refusal { line, col: vcol, what: What::BadId })
}

fn no_id(t_id: &Option<(String, u32)>, line: u32) -> Result<(), Refusal> {
    match t_id {
        Some((_, col)) => Err(Refusal { line, col: *col, what: What::BadId }),
        None => Ok(()),
    }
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
        "extrude" | "revolve" => {
            let id = need_id(tid, line, vcol)?;
            let sketch = f.target(st, "sketch", Kind::Sketch)?;
            let outer = f.entity(st, "outer", &sketch)?;
            let s = if verb == "extrude" {
                let dir = f.nums::<3>("dir")?;
                let length = f.f64("length")?;
                Stmt::Extrude { id: String::new(), sketch, outer, dir, length }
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
        // VUGPATTERN (SR1351): the module doc's table.
        "pattern" => {
            let id = need_id(tid, line, vcol)?;
            let ov = f.req("of")?;
            let of = st.pattern_of(&ov, line)?;
            let kv = f.req("kind")?;
            let kind = match &kv.val {
                Val::Word(w) if w == "linear" => PatternKind::Linear { dir: f.nums::<3>("dir")?, spacing: f.f64("spacing")? },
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
            f.done()?;
            let id = st.declare(id, line, Kind::Feature, None)?;
            Stmt::Pattern { id, of, kind, count: n as u32 }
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
        "study" => {
            let id = need_id(tid, line, vcol)?;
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
            f.done()?;
            let id = st.declare(id, line, Kind::Study, None)?;
            Stmt::Study { id, of, h, elements, budget, quarter, kind, modes }
        }
        "support" => {
            let id = need_id(tid, line, vcol)?;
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
            f.done()?;
            let id = st.declare(id, line, Kind::Analysis, None)?;
            Stmt::Support { id, study, kind, face }
        }
        "load" => {
            let id = need_id(tid, line, vcol)?;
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
                "temperature" => LoadKind::Temperature(f.f64("temperature")?),
                _ => LoadKind::Gravity(f.nums::<3>("gravity")?),
            };
            let face = match kind {
                LoadKind::Gravity(_) | LoadKind::Temperature(_) => None,
                _ => Some(face_word(&f.req("face")?, "face", line, st)?),
            };
            f.done()?;
            let id = st.declare(id, line, Kind::Analysis, None)?;
            Stmt::Load { id, study, kind, face }
        }
        "machine" => {
            let id = need_id(tid, line, vcol)?;
            if st.machine {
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
        "axis" | "tool" | "stock" | "fixture" => {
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
                "tool" => {
                    let number = f.u32("number")?;
                    let kind = f.pick("kind", &TOOL_KINDS)?;
                    let dc = f.f64("dc")?;
                    let lf = f.f64("lf")?;
                    let apmx = f.f64("apmx")?;
                    let nv = f.req("nof")?;
                    let nof = int_max(&nv, "nof", line, u8::MAX as u64, f.lin)? as u8;
                    let sig = f.f64("sig")?;
                    // VUGMAKETOOLCC (SR538): `ramp=<deg>` and `cc=yes|no`, each absent = None (VUG-MAKE-RAMP-DOC); a ramp
                    // outside (0, 90) is kept as data, the pocket refusing it by name.
                    let ramp_deg = match f.opt("ramp") {
                        Some(v) => Some(num(&v, "ramp", line)?),
                        None => None,
                    };
                    let centre_cutting = match f.opt("cc") {
                        Some(v) => Some(pick(&v, "cc", line, &YESNO)?),
                        None => None,
                    };
                    Stmt::Tool(Tool { number, kind, dc, lf, apmx, nof, sig, ramp_deg, centre_cutting })
                }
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
        "drill" | "contour" | "pocket" | "face" | "print_layers" | "laser_cut" | "slice" | "rest" => {
            let id = need_id(tid, line, vcol)?;
            let on = f.target(st, "on", Kind::Feature)?;
            let op = op_stmt(&verb, &mut f)?;
            f.done()?;
            Stmt::Op { id: st.declare(id, line, Kind::Op, None)?, on, op }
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
    // VUGDOCPARAM (SR1334): a statement with an expression is wrapped, its own fields holding the values.
    Ok(if slots.is_empty() { s } else { Stmt::Driven { stmt: Box::new(s), exprs: slots } })
}

/// VUGDOCPARAM (SR1334): every verb `statement` types besides the constraints (an unknown one is `UnknownVerb`).
const VERBS: [&str; 32] = [
    "sketch", "point", "line", "circle", "arc", "extrude", "revolve", "boolean", "machine", "axis", "tool", "stock",
    "fixture", "drill", "contour", "pocket", "face", "print_layers", "laser_cut", "slice", "rest", "fillet", "chamfer",
    "scan", "photo", "param", "pattern", "mirror", // VUGPATTERN (SR1351)
    "material", "study", "support", "load", // VUGSTUDY (SR1370)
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
        | Stmt::Revolve { id, .. } => *id = name,
        _ => {}
    }
    s
}

/// A constraint verb's keys, or None when `verb` is no constraint.
const CONS_VERBS: [&str; 19] = [
    "coincident",
    "on_line",
    "on_circle",
    "horizontal",
    "vertical",
    "parallel",
    "perpendicular",
    "tangent_line_circle",
    "tangent_circles",
    "equal_length",
    "equal_radius",
    "distance",
    "distance_point_line",
    "angle",
    "radius",
    "diameter",
    "fix",
    "midpoint",
    "symmetric",
];

fn constraint(verb: &str, f: &mut Fields, st: &State) -> Result<Option<(String, Cons)>, Refusal> {
    if !CONS_VERBS.contains(&verb) {
        return Ok(None);
    }
    let sk = f.target(st, "sketch", Kind::Sketch)?;
    let s = sk.as_str();
    let c = match verb {
        "coincident" => Cons::Coincident(f.pref(st, "a", s)?, f.pref(st, "b", s)?),
        "on_line" => Cons::PointOnLine(f.pref(st, "p", s)?, f.entity(st, "line", s)?),
        "on_circle" => Cons::PointOnCircle(f.pref(st, "p", s)?, f.entity(st, "circle", s)?),
        "horizontal" => Cons::Horizontal(f.entity(st, "line", s)?),
        "vertical" => Cons::Vertical(f.entity(st, "line", s)?),
        "parallel" => Cons::Parallel(f.entity(st, "a", s)?, f.entity(st, "b", s)?),
        "perpendicular" => Cons::Perpendicular(f.entity(st, "a", s)?, f.entity(st, "b", s)?),
        "tangent_line_circle" => Cons::TangentLineCircle(f.entity(st, "line", s)?, f.entity(st, "circle", s)?),
        "tangent_circles" => Cons::TangentCircles(f.entity(st, "a", s)?, f.entity(st, "b", s)?),
        "equal_length" => Cons::EqualLength(f.entity(st, "a", s)?, f.entity(st, "b", s)?),
        "equal_radius" => Cons::EqualRadius(f.entity(st, "a", s)?, f.entity(st, "b", s)?),
        "distance" => Cons::Distance(f.pref(st, "a", s)?, f.pref(st, "b", s)?, f.f64("d")?),
        "distance_point_line" => Cons::DistancePointLine(f.pref(st, "p", s)?, f.entity(st, "line", s)?, f.f64("d")?),
        "angle" => Cons::Angle(f.entity(st, "a", s)?, f.entity(st, "b", s)?, f.f64("angle")?),
        "radius" => Cons::Radius(f.entity(st, "circle", s)?, f.f64("r")?),
        "diameter" => Cons::Diameter(f.entity(st, "circle", s)?, f.f64("d")?),
        "fix" => Cons::Fix(f.pref(st, "p", s)?, f.nums::<2>("at")?),
        "midpoint" => Cons::Midpoint(f.pref(st, "p", s)?, f.entity(st, "line", s)?),
        _ => Cons::Symmetric(f.pref(st, "a", s)?, f.pref(st, "b", s)?, f.entity(st, "line", s)?),
    };
    Ok(Some((sk, c)))
}

/// One Op by its verb (the compose site for VUGMAKEPOCKET / VUGMAKESLICE: a new field is a new key).
fn op_stmt(verb: &str, f: &mut Fields) -> Result<Op, Refusal> {
    let line = f.line;
    Ok(match verb {
        "drill" => Op::Drill {
            points: f.pts("points")?,
            top: f.f64("top")?,
            depth: f.f64("depth")?,
            peck: f.f64("peck")?,
            tool: f.u32("tool")?,
            feeds: Feeds { feed: f.f64("feed")?, plunge: f.f64("plunge")?, rpm: f.f64("rpm")? },
        },
        "contour" => Op::Contour {
            profile: f.pts("profile")?,
            top: f.f64("top")?,
            depth: f.f64("depth")?,
            side: f.pick("side", &SIDES)?,
            tool: f.u32("tool")?,
            feeds: Feeds { feed: f.f64("feed")?, plunge: f.f64("plunge")?, rpm: f.f64("rpm")? },
        },
        // The fold composed these onto VUGMAKEPOCKET (SR479) and VUGMAKESLICE (SR483): the pocket and face took top /
        // chord / climb / feeds and the face became a rectangle with a direction; `slice` is the new FDM Op.
        "pocket" => Op::Pocket2_5D {
            outline: f.pts("outline")?,
            islands: f.polys("islands")?,
            top: f.f64("top")?,
            depth: f.f64("depth")?,
            stepover: f.f64("stepover")?,
            chord: f.f64("chord")?,
            climb: f.pick("climb", &YESNO)?,
            tool: f.u32("tool")?,
            feeds: Feeds { feed: f.f64("feed")?, plunge: f.f64("plunge")?, rpm: f.f64("rpm")? },
        },
        "face" => Op::Face {
            lo: f.vec2("lo")?,
            hi: f.vec2("hi")?,
            top: f.f64("top")?,
            depth: f.f64("depth")?,
            stepover: f.f64("stepover")?,
            along: f.pick("along", &FACE_DIRS)?,
            tool: f.u32("tool")?,
            feeds: Feeds { feed: f.f64("feed")?, plunge: f.f64("plunge")?, rpm: f.f64("rpm")? },
        },
        "slice" => {
            let tv = f.req("triangles")?;
            let mut triangles = Vec::new();
            for t in list(&tv, "triangles", line)? {
                let parts = list(t, "triangles", line)?;
                if parts.len() != 3 {
                    return Err(bad(t, "triangles", line));
                }
                triangles.push([
                    vec3(&parts[0], "triangles", line)?,
                    vec3(&parts[1], "triangles", line)?,
                    vec3(&parts[2], "triangles", line)?,
                ]);
            }
            let params = SliceParams {
                tool: f.u32("tool")?,
                layer_h: f.f64("layer_h")?,
                first_layer: f.f64("first_layer")?,
                width: f.f64("width")?,
                perimeters: f.u32("perimeters")?,
                density: f.f64("density")?,
                top_layers: f.u32("top_layers")?,
                bottom_layers: f.u32("bottom_layers")?,
                filament: f.f64("filament")?,
                print_feed: f.f64("print_feed")?,
                first_layer_feed: f.f64("first_layer_feed")?,
                retract: f.f64("retract")?,
                retract_feed: f.f64("retract_feed")?,
                retract_min_travel: f.f64("retract_min_travel")?,
                z_hop: f.f64("z_hop")?,
                hotend_c: f.f64("hotend_c")?,
                bed_c: f.f64("bed_c")?,
            };
            Op::Slice { triangles, params }
        }
        "print_layers" => {
            let sv = f.req("slices")?;
            let mut slices = Vec::new();
            for s in list(&sv, "slices", line)? {
                let parts = list(s, "slices", line)?;
                if parts.len() != 2 {
                    return Err(bad(s, "slices", line));
                }
                slices.push((num(&parts[0], "slices", line)?, polys(&parts[1], "slices", line)?));
            }
            Op::PrintLayers { slices, tool: f.u32("tool")? }
        }
        "rest" => Op::Rest {
            outline: f.pts("outline")?,
            islands: f.polys("islands")?,
            top: f.f64("top")?,
            depth: f.f64("depth")?,
            after: f.u32("after")?,
            stepover: f.f64("stepover")?,
            climb: f.pick("climb", &YESNO)?,
            tool: f.u32("tool")?,
            feeds: Feeds { feed: f.f64("feed")?, plunge: f.f64("plunge")?, rpm: f.f64("rpm")? },
        }, // VUGMAKEREST (SR517)
        _ => Op::LaserCut { polylines: f.polys("polylines")?, passes: f.u32("passes")? },
    })
}

// ---- VUGFACEFILLET (SR511): the edge words of a fillet / chamfer; VUGDOCNAMES (SR1339): brep_core's word road ----

/// The edge words of one statement: all index words (today's `Name`s), or the canonical text of every word.
enum Words {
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
fn edge_words(v: &V, key: &str, line: u32, st: &State) -> Result<Words, Refusal> {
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
        None => Look::Gone,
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
                ("unknown entity", Some(id)) => What::WrongTarget(id),
                ("bad number", _) => What::BadNumber,
                _ => What::BadValue { key: key.to_string() },
            };
            Err(Refusal { line, col, what })
        }
    }
}

/// VUGSTUDY (SR1370): a `face=` value: ONE brep_core word through [`one_word`], its canonical text.
fn face_word(v: &V, key: &str, line: u32, st: &State) -> Result<String, Refusal> {
    Ok(one_word(v, key, line, st)?.1)
}

/// VUGSTUDY (SR1370): an `axes=` value: a list of distinct words among `x` `y` `z` (at least one).
fn axes(v: &V, line: u32) -> Result<[bool; 3], Refusal> {
    let xs = list(v, "axes", line)?;
    let mut out = [false; 3];
    if xs.is_empty() {
        return Err(bad(v, "axes", line));
    }
    for x in xs {
        let k = match &x.val {
            Val::Word(w) if w == "x" => 0,
            Val::Word(w) if w == "y" => 1,
            Val::Word(w) if w == "z" => 2,
            _ => return Err(bad(x, "axes", line)),
        };
        if out[k] {
            return Err(bad(x, "axes", line));
        }
        out[k] = true;
    }
    Ok(out)
}

// ---- VUGMAKEMACHINELIB (SR544): a machine from a library ----

/// The resolver that holds nothing: [`read`]'s, and a library's own (a library naming a library refuses).
struct NoLib;

impl Lib for NoLib {
    fn resolve(&self, _name: &str) -> Option<String> {
        None
    }
}

/// The `lib=<name>` value resolved and read by THE reader: the library machine's statement with its axes / tools held
/// in `lib` (the caller sets the part's id and `loaded`). The name is a word of the id charset (never a path); an
/// unresolved name is `UnknownLib`, a library that does not read or holds more than the machine is `BadLib`, both at
/// the part's line and the value's column.
fn lib_machine(lv: &V, line: u32, lib: &dyn Lib) -> Result<MachineStmt, Refusal> {
    let name = match &lv.val {
        Val::Word(w) if valid_id(w) => w.clone(),
        _ => return Err(bad(lv, "lib", line)),
    };
    let Some(text) = lib.resolve(&name) else {
        return Err(Refusal { line, col: lv.col, what: What::UnknownLib(name) });
    };
    let at = |r: Refusal| Refusal { line, col: lv.col, what: What::BadLib { name: name.clone(), at: Box::new(r) } };
    let not = |l: u32| at(Refusal { line: l, col: 1, what: What::NotLibrary });
    let d = read_with(&text, &NoLib).map_err(|r| at(r))?;
    let m = match d.stmts.first() {
        Some(Stmt::Machine(m)) if m.loaded.is_none() => m.clone(),
        Some(_) => return Err(not(d.line(0))),
        None => return Err(not(1)),
    };
    let mut stmts = Vec::new();
    for (i, s) in d.stmts.iter().enumerate().skip(1) {
        match s {
            Stmt::Axis(_) | Stmt::Tool(_) => stmts.push(s.clone()),
            _ => return Err(not(d.line(i))),
        }
    }
    Ok(MachineStmt { lib: Some(MachineLib { name, stmts }), ..m })
}

// ---- VUGMAKEMACHINELIBHELD (SR556): a re-read from the libraries the Doc holds ----

/// The resolver that answers from a document's own held libraries: `lib=<name>` resolves to the library the Doc's
/// machine already carries (`MachineStmt.lib`), written by THE writer as a library document (the machine without
/// `loaded`, then its axes / tools) and read back by THE reader in [`lib_machine`]; no file is opened (BP-vug-4).
/// A name the Doc does not hold resolves None (`UnknownLib` by line).
pub struct HeldLib<'a>(pub &'a Doc);

impl Lib for HeldLib<'_> {
    fn resolve(&self, name: &str) -> Option<String> {
        self.0.stmts.iter().find_map(|s| match s {
            Stmt::Machine(m) => m.lib.as_ref().filter(|l| l.name == name).map(|l| {
                let mut stmts = Vec::with_capacity(l.stmts.len() + 1);
                stmts.push(Stmt::Machine(MachineStmt { loaded: None, lib: None, ..m.clone() }));
                stmts.extend(l.stmts.iter().cloned());
                crate::write::write(&Doc { tol: self.0.tol, stmts, lines: Vec::new() })
            }),
            _ => None,
        })
    }
}

impl Doc {
    /// THE reader over `text` resolving `machine <id> lib=<name>` from the libraries this Doc holds ([`HeldLib`]): a
    /// re-read of the document's own text (an applied proposal, a deleted row) needs no filesystem and survives a
    /// Save As to another directory.
    pub fn reread(&self, text: &str) -> Result<Doc, Refusal> {
        read_with(text, &HeldLib(self))
    }
}
