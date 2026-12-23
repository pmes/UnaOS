// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The feature tree: the rules moved from the host, the param and driven rows, the expression edit (VUGFACE-FILE-CAP SR1513: moved whole from journal.rs).

use super::*;

// ---- moved by VUGFACECORE2 (SR1327): the two rules the journal reads that lived in the host's other files ----
// split_faults: VUGFACEDEVIATIONSOLIDFAULT (SR565), from vessels/vug-view deviation.rs; renamed: VUGFACEJOURNALFAULTFIXREF
// (SR590), from vessels/vug-view photo.rs. Both host files now call these.

/// `failures` split into (those on a statement a solid reads, the rest), each in replay's (line) order. A failure with
/// no id counts as a solid's.
pub fn split_faults(doc: &Doc, failures: Vec<doc_core::Failure>) -> (Vec<doc_core::Failure>, Vec<doc_core::Failure>) {
    let solid = solid_stmts(doc);
    failures.into_iter().partition(|f| f.id.is_empty() || solid.iter().any(|s| s.id() == Some(f.id.as_str())))
}

/// `stmt` with its own id (the second word) and every `key=value` head (before a `.`) that `names` maps re-written to
/// the mapped name; the input untouched when nothing maps.
pub fn renamed(stmt: &str, names: &[(String, String)]) -> String { // VUGFACEJOURNALFAULTFIXREF (SR590): the fix card re-names through it
    let look = |n: &str| names.iter().find(|(a, b)| a == n && a != b).map(|(_, b)| b.clone());
    let mut changed = false;
    let words: Vec<String> = stmt
        .split_whitespace()
        .enumerate()
        .map(|(k, w)| {
            let new = if k == 1 {
                look(w)
            } else if let Some((key, v)) = w.split_once('=') {
                let (head, tail) = v.split_once('.').map_or((v, None), |(h, t)| (h, Some(t)));
                look(head).map(|n| match tail {
                    Some(t) => format!("{key}={n}.{t}"),
                    None => format!("{key}={n}"),
                })
            } else {
                None
            };
            changed |= new.is_some();
            new.unwrap_or_else(|| w.to_string())
        })
        .collect();
    if changed { words.join(" ") } else { stmt.to_string() }
}

// ---- VUGFACEBODIES (LEDGER SR1340): the param and driven rows, the expression edit, the param preview ----
// THE TREE: a param row reads `param <id> = <expr> = <value>` (a literal param `param <id> = <value>`); a driven row is
// the writer's line (its expressions as written) then ` = ` and each driven slot's evaluated value in Slot order; an
// ANGLE row (a revolve's, an angle constraint's) shows its angle in degrees on the glass: a literal as `<deg>°`, a
// stored `deg(X)` as `(X)°`, any other stored expression verbatim with `rad` after it. Every other row is the writer's.
// THE ENTRY RULE: a row edit's buffer takes `type_pair`'s keys while it holds a number (today's rows unchanged), past that
// every printable character (it is a field: the tool keys type into it); Enter reads a number or a chamfer pair as a
// LITERAL, anything else WHOLE through doc_core's `Expr::parse` (`w/2` and `(w/2)` are one tree; a bare number tree is a
// literal); in an angle row what the person types is DEGREES: a literal is converted as today, an expression is stored
// `(deg(<typed>))`. The commit is ONE line (the writer's line with the value key's token replaced) through doc_core's
// `apply` (the same id replaces in place, THE reader re-evaluates every dependant, any refusal returns no document)
// then `adopt` (regenerate first, one snapshot). A param row's buffer previews through `replay_with`; the document is
// not touched until Enter.

/// A row's statement is an angle row: its value is an angle (degrees on the glass, radians in the document).
fn angle_row(s: &Stmt) -> bool {
    matches!(bare(s), Stmt::Revolve { .. } | Stmt::Constraint { c: Cons::Angle(..), .. })
}

/// A stored angle expression `deg(X)` (or `-deg(X)`, a negative angle constraint's) as (negated, X).
fn deg_arg(e: &Expr) -> Option<(bool, &Expr)> {
    match e {
        Expr::Call(doc_core::Func::Deg, a) if a.len() == 1 => Some((false, &a[0])),
        Expr::Neg(x) => match &**x {
            Expr::Call(doc_core::Func::Deg, a) if a.len() == 1 => Some((true, &a[0])),
            _ => None,
        },
        _ => None,
    }
}

/// The token after ` <key>=` on a writer's line, its number `at` in a list (`dir=[0 0 10]` is `dir` 2).
fn slot_token(line: &str, slot: &Slot) -> Option<String> {
    let head = format!(" {}=", slot.key);
    let rest = &line[line.find(head.as_str())? + head.len()..];
    match rest.strip_prefix('[') {
        Some(r) => r[..r.find(']')?].split(' ').filter(|t| !t.is_empty()).nth(slot.at as usize).map(String::from),
        None => (slot.at == 0).then(|| rest.split(' ').next().unwrap_or_default().to_string()),
    }
}

/// Radians text as the glass's degrees, `<deg>°` (the text unchanged when it is no number).
fn degrees(t: &str) -> String {
    t.parse::<f64>().map(|r| format!("{}°", doc_core::f64_text(r.to_degrees()))).unwrap_or_else(|_| t.to_string())
}

/// VUGFACECUT (SR1343, VUG-FACE-ANGLE-ROWS): the keys of a row whose value is an angle (degrees on the glass under R1,
/// radians in the document): a revolve's and an angle constraint's `angle`, an arc's `start` and `end`.
fn angle_keys(s: &Stmt) -> &'static [&'static str] {
    match bare(s) {
        Stmt::Revolve { .. } | Stmt::Constraint { c: Cons::Angle(..), .. } => &["angle"],
        Stmt::Arc { .. } => &["start", "end"],
        Stmt::Pattern { kind: doc_core::PatternKind::Circular { .. }, .. } => &["angle"], // VUGPATTERN (SR1351): `full` shown as the word
        _ => &[],
    }
}

/// An angle word's value as the glass shows it (R1): a stored `deg(X)` as `(X)°` (`-(X)°` negated), any other stored
/// expression `(<e>)rad`, a literal `<deg>°`.
fn angle_shown(t: &str, e: Option<&Expr>) -> String {
    match e {
        Some(e) => match deg_arg(e) {
            Some((neg, x)) => format!("{}({})°", if neg { "-" } else { "" }, x.text()),
            None => format!("({})rad", e.text()),
        },
        None => degrees(t),
    }
}

/// THE row of statement `s` whose writer's line is `line` (before the panel upper-cases it).
pub fn row_text(line: &str, s: &Stmt) -> String {
    if let Stmt::Param { id, value, expr } = s {
        return match expr {
            Some(e) => format!("param {id} = {} = {}", e.text(), doc_core::f64_text(*value)),
            None => format!("param {id} = {}", doc_core::f64_text(*value)),
        };
    }
    let exprs = match s {
        Stmt::Driven { exprs, .. } => Some(exprs),
        _ => None,
    };
    let angles = angle_keys(s);
    let words: Vec<String> = line
        .split(' ')
        .map(|w| match w.split_once('=') {
            Some((k, t)) if angles.contains(&k) => {
                let slot = Slot { key: k.to_string(), at: 0 };
                format!("{k}={}", angle_shown(t, exprs.and_then(|m| m.get(&slot))))
            }
            _ => w.to_string(),
        })
        .collect();
    // VUGFACECUT (SR1343, D2): a combining feature reads operation first: `<verb> <id> = <op> into <body>, <key> <value>`.
    let mut out = match combined_head(s, line, &words) {
        Some(h) => h,
        None => words.join(" "),
    };
    // VUG-HOLE-FEATURE (SR1560): a table size says its diameter, the standard by number and that it is recalled.
    if let Stmt::Hole { hole: doc_core::hole::Hole { size: size @ doc_core::hole::Size::Iso { .. }, .. }, .. } = bare(s) {
        out.push_str(&format!(" = {}", size.words()));
    }
    // THREAD-CALLOUT (SR1671): so does a thread, whose table is the standard's too.
    if let Stmt::Thread { thread, .. } = bare(s) {
        out.push_str(&format!(" = {}", thread.words()));
    }
    if let Some(m) = exprs {
        let plain = stmt_text(s.plain());
        let vals: Vec<String> = m
            .keys()
            .filter_map(|k| {
                let v = slot_token(&plain, k)?;
                let name = if k.at == 0 { k.key.clone() } else { format!("{}.{}", k.key, k.at) };
                Some(if angles.contains(&k.key.as_str()) { format!("{name}={}", degrees(&v)) } else { format!("{name}={v}") })
            })
            .collect();
        if !vals.is_empty() {
            out.push_str(" = ");
            out.push_str(&vals.join(" "));
        }
    }
    out
}

/// VUGFACECUT (SR1343, D2): a `Combined` row's head, `<verb> <id> = <op> into <body>, <key> <value as shown>`, its op and
/// body the writer's own `as=` / `into=` words; None for every other statement.
fn combined_head(s: &Stmt, line: &str, words: &[String]) -> Option<String> {
    let Stmt::Combined { feature, .. } = s.plain() else { return None };
    let (verb, key) = match feature.plain() {
        Stmt::Extrude { .. } => ("extrude", "length"),
        Stmt::Revolve { .. } => ("revolve", "angle"),
        _ => return None,
    };
    let id = feature.id()?;
    let word = |k: &str| slot_token(line, &Slot { key: k.to_string(), at: 0 });
    let head = format!("{key}=");
    let value = words.iter().find_map(|w| w.strip_prefix(head.as_str()))?;
    Some(format!("{verb} {id} = {} into {}, {key} {value}", word("as")?, word("into")?))
}

/// What a row edit's buffer says at Enter.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Typed {
    /// A number, or a chamfer's pair.
    Literal(f64, Option<f64>),
    /// An expression (as typed: an angle row wraps it in `deg`).
    Expr(Expr),
}

/// THE entry rule's reading: a number or pair is a literal; anything else is parsed whole by `Expr::parse` (a bare
/// number tree is a literal); its refusal is the column and the reader's name.
pub(super) fn typed(buf: &str) -> Result<Typed, (u32, What)> {
    if let Some((v, w)) = parse_pair(buf) {
        return Ok(Typed::Literal(v, w));
    }
    match Expr::parse(buf)? {
        Expr::Num(v) => Ok(Typed::Literal(v, None)),
        e => Ok(Typed::Expr(e)),
    }
}

/// VUGFACECUT (SR1343, D3): an extrude / revolve row (bare, combining or driven): its row edit also takes the
/// operation and the target.
pub(super) fn sweep_row(s: &Stmt) -> bool {
    matches!(bare(s), Stmt::Extrude { .. } | Stmt::Revolve { .. })
}

/// The operation / target words a sweep row's buffer may hold: whitespace-separated tokens, each `new` / `join` / `cut`
/// / `common` (at most one) or `into=<id>` (at most one); None for anything else (a number, an expression: a param
/// named `cut` is typed `(cut)`).
#[derive(Clone, Debug, PartialEq)]
pub(super) struct OpWords {
    op: Option<String>,
    into: Option<String>,
}

pub(super) fn op_words(buf: &str) -> Option<OpWords> {
    let mut w = OpWords { op: None, into: None };
    let mut any = false;
    for t in buf.split_whitespace() {
        any = true;
        match t {
            "new" | "join" | "cut" | "common" if w.op.is_none() => w.op = Some(t.to_string()),
            _ => match t.strip_prefix("into=") {
                Some(b) if w.into.is_none() && !b.is_empty() => w.into = Some(b.to_string()),
                _ => return None,
            },
        }
    }
    any.then_some(w)
}

impl Journal {
    /// THE line a sweep row's operation / target edit commits: the writer's line with its `as=` / `into=` words replaced
    /// by the edit's (a word not typed keeps the row's own; `new` with no `into=` drops both). The reader refuses what
    /// does not read (`MissingKey(into)`, `IntoOnNew`, `UnknownRef`, `WrongTarget`, `Consumed`) through `apply`.
    pub(super) fn op_line(&self, i: usize, w: &OpWords) -> Result<String, String> {
        let s = self.doc.stmts.get(i).ok_or("no row")?;
        let own = stmt_text(s);
        let was = |k: &str| slot_token(&own, &Slot { key: k.to_string(), at: 0 });
        let op = w.op.clone().or_else(|| was("as")).unwrap_or_else(|| String::from("new"));
        let into = w.into.clone().or_else(|| if op == "new" { None } else { was("into") });
        let mut words: Vec<&str> = own.split(' ').filter(|t| !t.starts_with("as=") && !t.starts_with("into=")).collect();
        let tail_as = format!("as={op}");
        let tail_into = into.as_ref().map(|b| format!("into={b}"));
        if op != "new" || tail_into.is_some() {
            words.push(tail_as.as_str());
        }
        if let Some(t) = &tail_into {
            words.push(t.as_str());
        }
        Ok(words.join(" "))
    }

    /// VUGFACECUT (SR1343, VUG-FACE-EDGE-REF): the save's text: doc_core's `write` of doc_core's `upgrade` (every index
    /// edge word that resolves becomes the source word its edge mints). When the upgrade changes the document the journal
    /// holds the upgraded one (no snapshot: an upgrade is no design change, doc_core's `diff` compares edges upgraded), so
    /// the text a face marks saved is `write` of the journal's document and `dirty` is false after the save.
    pub fn save_text(&mut self) -> String {
        let up = doc_core::upgrade(&self.doc, self.doc.tol);
        if up != self.doc {
            self.doc = up;
        }
        doc_core::write(&self.doc)
    }
}

/// The keys a row's value is written under (a chamfer's both distances, the edge tool's one-value rule).
fn value_keys(s: &Stmt) -> &'static [&'static str] {
    match bare(s) {
        Stmt::Param { .. } => &["value"],
        Stmt::Constraint { c, .. } => match c {
            Cons::Distance(..) | Cons::DistancePointLine(..) | Cons::Diameter(..) => &["d"],
            Cons::Radius(..) => &["r"],
            Cons::Angle(..) => &["angle"],
            _ => &[],
        },
        Stmt::Extrude { .. } => &["length"],
        Stmt::Revolve { .. } => &["angle"],
        Stmt::Fillet { .. } => &["r"],
        Stmt::Chamfer { .. } => &["d1", "d2"],
        Stmt::Hole { hole: doc_core::hole::Hole { size: doc_core::hole::Size::Mm(_), .. }, .. } => &["d"], // VUG-HOLE-FEATURE (SR1560)
        // VUGPATTERN (SR1351): the count, then the pair's second value (a linear step in mm, a circular step in degrees).
        Stmt::Pattern { kind: doc_core::PatternKind::Linear { .. }, .. } => &["count", "spacing"],
        Stmt::Pattern { kind: doc_core::PatternKind::Circular { .. }, .. } => &["count", "angle"],
        _ => &[],
    }
}

fn proposal(line: &str) -> doc_core::Proposal {
    doc_core::Proposal { stmt: line.to_string(), confidence: 1.0, why: String::new(), shapes: Vec::new() }
}

impl Journal {
    /// The ONE line a row edit commits: statement `i`'s writer's line with each value key's token replaced — a literal's
    /// token from the writer's line of `with_value` (today's degree / sign / chamfer rules), an expression as
    /// `(<text>)` (`(deg(<text>))` in an angle row, negated where the angle constraint's angle is).
    pub(super) fn edit_line(&self, i: usize, t: &Typed) -> Result<String, String> {
        let s = self.doc.stmts.get(i).ok_or("no row")?;
        let n = self.doc.line(i);
        let keys = value_keys(s);
        if keys.is_empty() {
            return Err(format!("line {n}: no value"));
        }
        let own = stmt_text(s);
        let toks: Vec<String> = match t {
            // VUGPATTERN (SR1351): a pattern row: `n` the count, `n,w` the count and the step (mm, or degrees written in
            // radians), an expression the count alone; a count that is no whole number is written as typed and refused
            // by THE reader (BadNumber) by name.
            _ if matches!(bare(s), Stmt::Pattern { .. }) => {
                let keep = |k: &str| slot_token(&own, &Slot { key: k.to_string(), at: 0 }).ok_or_else(|| format!("line {n}: no value"));
                let count = |v: f64| if v >= 0.0 && libm::trunc(v) == v && v < 4294967296.0 { format!("{}", v as u64) } else { doc_core::f64_text(v) };
                match t {
                    Typed::Literal(v, second) => {
                        let step = match second {
                            Some(w) if keys[1] == "angle" => doc_core::f64_text(w.to_radians()),
                            Some(w) => doc_core::f64_text(*w),
                            None => keep(keys[1])?,
                        };
                        vec![count(*v), step]
                    }
                    Typed::Expr(e) => vec![format!("({})", e.text()), keep(keys[1])?],
                }
            }
            Typed::Literal(v, second) if matches!(s, Stmt::Param { .. }) => {
                if second.is_some() {
                    return Err(format!("line {n}: this row takes one figure, and two are typed; keep one"));
                }
                vec![doc_core::f64_text(*v)]
            }
            Typed::Literal(v, second) => {
                let mut w = with_value(bare(s), *v).ok_or_else(|| format!("line {n}: no value"))?;
                match (&mut w, second) {
                    (Stmt::Chamfer { d2, .. }, Some(b)) => *d2 = *b,
                    (_, Some(_)) => return Err(format!("line {n}: this row takes one figure, and two are typed; keep one")),
                    _ => {}
                }
                let wl = stmt_text(&w);
                keys.iter().map(|k| slot_token(&wl, &Slot { key: k.to_string(), at: 0 })).collect::<Option<Vec<_>>>().ok_or_else(|| format!("line {n}: no value"))?
            }
            Typed::Expr(e) => {
                let e = if angle_row(s) {
                    let d = Expr::Call(doc_core::Func::Deg, vec![e.clone()]);
                    let neg = matches!(bare(s), Stmt::Constraint { c: Cons::Angle(_, _, a), .. } if *a < 0.0);
                    if neg { Expr::Neg(alloc::boxed::Box::new(d)) } else { d }
                } else {
                    e.clone()
                };
                vec![format!("({})", e.text()); keys.len()]
            }
        };
        let mut words: Vec<String> = own.split(' ').map(String::from).collect();
        for (k, tok) in keys.iter().zip(toks) {
            let head = format!("{k}=");
            let w = words.iter_mut().find(|w| w.starts_with(head.as_str())).ok_or_else(|| format!("line {n}: no value"))?;
            *w = format!("{head}{tok}");
        }
        Ok(words.join(" "))
    }

    /// `line` into the document through doc_core's `apply` (THE reader re-reads the whole document: the same id is
    /// replaced in place, every dependant re-evaluated), then [`Journal::adopt`]. A reader refusal names the statement on
    /// its line ([`Journal::refused`]) and returns `line N: <name>`; nothing changes on any refusal.
    pub(super) fn apply_line(&mut self, line: &str) -> Result<Regen, String> {
        match doc_core::apply(&self.doc, &proposal(line)) {
            Ok(d) => self.adopt(d),
            Err(doc_core::Reason::Lex(r)) => {
                // The candidate line appended past the document's last (the reader read it before it saw its id held) is the
                // edited statement itself; any other line is the statement on it (a dependant).
                let k = match (r.line as usize).checked_sub(2) {
                    Some(k) if k < self.doc.stmts.len() => Some(k),
                    Some(k) if k == self.doc.stmts.len() => Some(self.cursor),
                    _ => None,
                };
                if let Some(k) = k {
                    self.refused = Some((k, r.what.words()));
                }
                Err(format!("line {}: {}", k.map_or(r.line, |k| self.doc.line(k)), r.what.words()))
            }
            Err(e) => Err(format!("line {}: {}", self.doc.line(self.cursor), e.text())),
        }
    }

    /// The param row's typed value as THE reader gives it (a literal as typed; an expression through `apply` on a copy,
    /// the document untouched); None off a param row or for a buffer that does not read.
    fn preview_value(&self) -> Option<(String, f64)> {
        let Some(Stmt::Param { id, .. }) = self.doc.stmts.get(self.cursor) else { return None };
        let t = typed(self.edit.as_deref()?).ok()?;
        let v = match &t {
            Typed::Literal(v, None) => *v,
            Typed::Literal(_, Some(_)) => return None,
            Typed::Expr(_) => {
                let d = doc_core::apply(&self.doc, &proposal(&self.edit_line(self.cursor, &t).ok()?)).ok()?;
                match d.stmts.get(self.cursor)? {
                    Stmt::Param { value, .. } => *value,
                    _ => return None,
                }
            }
        };
        Some((id.clone(), v))
    }
}

/// THE param preview: the drawn body is `replay_with` of the document with the typed value (its text untouched); a
/// buffer that does not read, or a value whose replay fails on a solid, shows the committed body (the note names a
/// failure). The committed body is held in [`Journal::preview`].
fn preview(d: &mut Design) {
    let Some((id, v)) = d.journal.preview_value() else { return restore_preview(d) };
    let j = &d.journal;
    let got: Result<Option<Body>, String> = match doc_core::replay_with(&j.doc, j.doc.tol, &[(id.as_str(), v)]) {
        Ok(r) => match split_faults(&j.doc, r.failures.clone()).0.first() {
            Some(f) => Err(f.to_string()),
            None => {
                let breps: Vec<brep_core::Brep> = r.bodies.into_iter().map(|b| b.brep).collect();
                if breps.is_empty() { Ok(None) } else { Body::from_breps(breps, j.doc.tol).map(Some) }
            }
        },
        // The id is the row's own and its value read: the document's refusal under it is what is left.
        Err(doc_core::Overridden::Refused(r)) => Err(format!("line {}: {}", r.line, r.what.words())),
        Err(_) => Err(String::from("that value does not go into the design; write a figure")),
    };
    match got {
        Ok(b) => {
            if d.journal.preview.is_none() {
                d.journal.preview = Some(d.body.take());
            }
            d.body = b;
            d.journal.note = None;
        }
        Err(e) => {
            restore_preview(d);
            d.journal.note = Some(format!("preview {e}"));
        }
    }
}

/// The committed body back in place of a preview (nothing when none stands).
fn restore_preview(d: &mut Design) {
    if let Some(b) = d.journal.preview.take() {
        d.body = b;
    }
}

/// A press while a row edit is open: the edit closes with nothing committed and a preview dropped (view.rs
/// `View::press`); no-op otherwise.
pub fn cancel_edit(d: &mut Design) {
    if d.journal.edit.take().is_some() {
        restore_preview(d);
    }
}

/// A key while a row edit is open: Enter commits (a refusal named, the committed body back), Escape closes it, a typed
/// key goes into the buffer ([`type_value`]) and a param row previews; any other key closes it and passes on (None).
pub(super) fn edit_key(d: &mut Design, enter: bool, esc: bool, back: bool, ch: Option<char>) -> Option<bool> {
    if enter {
        match d.journal.commit_value() {
            Ok(r) => {
                d.journal.preview = None;
                d.face = r.face;
                d.body = r.body;
                d.pull = None;
                d.refusal = None;
            }
            Err(e) => {
                restore_preview(d);
                d.journal.note = Some(e);
            }
        }
        return Some(true);
    }
    if esc {
        d.journal.edit = None;
        restore_preview(d);
        return Some(true);
    }
    let pair = matches!(d.journal.doc.stmts.get(d.journal.cursor).map(bare), Some(Stmt::Chamfer { .. } | Stmt::Pattern { .. })); // VUGFACETREEEDITR (SR528): a chamfer row takes d1,d2; VUGPATTERN (SR1351): a pattern row count,step
    let buf = d.journal.edit.as_mut()?;
    if type_value(buf, ch, back, pair) {
        d.journal.refused = None;
        preview(d);
        return Some(true);
    }
    d.journal.edit = None;
    restore_preview(d);
    None
}

/// THE row edit's buffer: `type_pair`'s keys while the buffer is a number (today's rows unchanged), past that every
/// printable character (an expression; Enter reads it through `Expr::parse` and names a refusal).
pub fn type_value(buf: &mut String, ch: Option<char>, back: bool, pair: bool) -> bool {
    let number = buf.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | '-'));
    if number && type_pair(buf, ch, back, pair) {
        return true;
    }
    if back {
        buf.pop();
        return true;
    }
    match ch {
        Some(c) if !c.is_control() => {
            buf.push(c);
            true
        }
        _ => false,
    }
}
