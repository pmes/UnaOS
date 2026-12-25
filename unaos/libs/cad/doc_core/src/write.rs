// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The writer: a `Doc` to text, the same bytes for the same `Doc` (a fixed key order per verb, an Option key omitted
//! when None), with the ONE f64 form and the ONE string escape.

use alloc::format;
use alloc::string::String;
use core::fmt::Write as _;

use make_core::{Aabb3, Op, StockShape, Vec2, Vec3};

use crate::{
    AXES, Cons, Doc, FACE_DIRS, FORMAT, KINEMATICS, MACHINE_KINDS, POWER_KINDS, PRef, Pose, SIDES, Stmt, TOOL_KINDS, UNITS, VERSION, YESNO,
    word_of,
};
use crate::{BOOL_OPS, COMBINES}; // VUGDOCBOOL (SR1332)
use crate::{Expr, Slot}; // VUGDOCPARAM (SR1334)
use crate::PatternKind; // VUGPATTERN (SR1351)
use alloc::collections::BTreeMap;

/// The shortest text that parses back to the same bits: core::fmt's shortest round-trip digits (no ryu in the tree),
/// plain for 1e-5 <= |x| < 1e16 and exponent form otherwise; `0` / `-0`; `nan` / `inf` / `-inf` (written so the
/// writer is total; [`crate::read`] refuses them by name).
pub fn f64_text(x: f64) -> String {
    if x.is_nan() {
        return String::from("nan");
    }
    if x.is_infinite() {
        return String::from(if x > 0.0 { "inf" } else { "-inf" });
    }
    if x == 0.0 {
        return String::from(if x.is_sign_negative() { "-0" } else { "0" });
    }
    let a = if x < 0.0 { -x } else { x };
    if (1e-5..1e16).contains(&a) { format!("{}", x) } else { format!("{:e}", x) }
}

/// The ONE string escape, quotes included: `\` `"` LF CR TAB as `\\` `\"` `\n` `\r` `\t`, any other C0 control or
/// DEL as `\u{hex}`, everything else as its UTF-8.
pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 || c as u32 == 0x7f => {
                let _ = write!(out, "\\u{{{:x}}}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The document as text: the header, then one line per statement, each ended by LF.
pub fn write(doc: &Doc) -> String {
    let mut w = W::new();
    w.out.push_str(FORMAT);
    w.u("version", VERSION as u64);
    w.f("lin", doc.tol.lin);
    w.f("ang", doc.tol.ang);
    w.out.push('\n');
    for s in &doc.stmts {
        stmt(&mut w, s);
        w.out.push('\n');
    }
    w.out
}

/// VUGDOCPARAM (SR1334): `slots` are the expressions of the statement being written (a `Driven`'s), `key` / `at` the
/// key last opened and the index of the next number in it: [`W::num`] writes `(<expr>)` where a slot names that place.
struct W<'a> {
    out: String,
    slots: Option<&'a BTreeMap<Slot, Expr>>,
    key: String,
    at: u32,
    /// FEA-MULTIMATERIAL (SR1587): a study's bodies after its first, while its statement is written.
    more: &'a [String],
}

impl<'a> W<'a> {
    fn new() -> W<'a> {
        W { out: String::new(), slots: None, key: String::new(), at: 0, more: &[] }
    }
    /// VUGDOCPARAM (SR1334): THE number writer — the slot's expression in its canonical text, else [`f64_text`].
    fn num(&mut self, x: f64) {
        let slot = self.slots.and_then(|m| m.get(&Slot { key: self.key.clone(), at: self.at }));
        match slot {
            Some(e) => {
                self.out.push('(');
                self.out.push_str(&e.text());
                self.out.push(')');
            }
            None => self.out.push_str(&f64_text(x)),
        }
        self.at += 1;
    }
    fn head(&mut self, verb: &str, id: &str) {
        self.out.push_str(verb);
        self.out.push(' ');
        self.out.push_str(id);
    }
    fn key(&mut self, k: &str) {
        self.out.push(' ');
        self.out.push_str(k);
        self.out.push('=');
        self.key.clear();
        self.key.push_str(k);
        self.at = 0;
    }
    fn f(&mut self, k: &str, x: f64) {
        self.key(k);
        self.num(x);
    }
    /// VUGPATTERN (SR1351, VUG-DOC-PARAM-INT): an integer through THE slot table too — a driven integer writes its
    /// `(<expr>)` back; with no slot (every document before) the integer, byte for byte as before.
    fn u(&mut self, k: &str, n: u64) {
        self.key(k);
        let slot = self.slots.and_then(|m| m.get(&Slot { key: self.key.clone(), at: 0 }));
        match slot {
            Some(e) => {
                self.out.push('(');
                self.out.push_str(&e.text());
                self.out.push(')');
            }
            None => {
                let _ = write!(self.out, "{}", n);
            }
        }
        self.at += 1;
    }
    fn s(&mut self, k: &str, v: &str) {
        self.key(k);
        self.out.push_str(&escape(v));
    }
    fn w(&mut self, k: &str, word: &str) {
        self.key(k);
        self.out.push_str(word);
    }
    fn pref(&mut self, k: &str, p: &PRef) {
        self.key(k);
        match p {
            PRef::Point(id) => self.out.push_str(id),
            PRef::Centre(id) => {
                self.out.push_str(id);
                self.out.push_str(".centre")
            }
            PRef::Start(id) => {
                self.out.push_str(id);
                self.out.push_str(".start")
            }
            PRef::End(id) => {
                self.out.push_str(id);
                self.out.push_str(".end")
            }
        }
    }
    /// `[a b ...]` with no key.
    fn nums(&mut self, xs: &[f64]) {
        self.out.push('[');
        for (i, x) in xs.iter().enumerate() {
            if i > 0 {
                self.out.push(' ');
            }
            self.num(*x);
        }
        self.out.push(']');
    }
    fn arr(&mut self, k: &str, xs: &[f64]) {
        self.key(k);
        self.nums(xs);
    }
    fn v3(&mut self, k: &str, v: Vec3) {
        self.arr(k, &[v.x, v.y, v.z]);
    }
    fn bare_box(&mut self, b: &Aabb3) {
        self.out.push('[');
        self.nums(&[b.min.x, b.min.y, b.min.z]);
        self.out.push(' ');
        self.nums(&[b.max.x, b.max.y, b.max.z]);
        self.out.push(']');
    }
    fn stack(&mut self, stack: &[make_core::Section]) {
        self.key("stack");
        self.out.push('[');
        for (i, s) in stack.iter().enumerate() {
            if i > 0 {
                self.out.push(' ');
            }
            self.nums(&[s.d0, s.d1, s.h]);
        }
        self.out.push(']');
    }
    fn bare_pts(&mut self, pts: &[Vec2]) {
        self.out.push('[');
        for (i, p) in pts.iter().enumerate() {
            if i > 0 {
                self.out.push(' ');
            }
            self.nums(&[p.x, p.y]);
        }
        self.out.push(']');
    }
    fn bare_polys(&mut self, polys: &[alloc::vec::Vec<Vec2>]) {
        self.out.push('[');
        for (i, p) in polys.iter().enumerate() {
            if i > 0 {
                self.out.push(' ');
            }
            self.bare_pts(p);
        }
        self.out.push(']');
    }
    fn pts(&mut self, k: &str, pts: &[Vec2]) {
        self.key(k);
        self.bare_pts(pts);
    }
    fn polys(&mut self, k: &str, polys: &[alloc::vec::Vec<Vec2>]) {
        self.key(k);
        self.bare_polys(polys);
    }
}

fn stmt<'a>(w: &mut W<'a>, s: &'a Stmt) {
    match s {
        Stmt::Sketch { id, o, z, x } => {
            w.head("sketch", id);
            w.arr("o", o);
            w.arr("z", z);
            w.arr("x", x);
        }
        Stmt::Point { id, sketch, at } => {
            w.head("point", id);
            w.w("sketch", sketch);
            w.f("x", at[0]);
            w.f("y", at[1]);
        }
        Stmt::Line { id, sketch, a, b } => {
            w.head("line", id);
            w.w("sketch", sketch);
            w.w("a", a);
            w.w("b", b);
        }
        Stmt::Circle { id, sketch, centre, r } => {
            w.head("circle", id);
            w.w("sketch", sketch);
            w.w("centre", centre);
            w.f("r", *r);
        }
        Stmt::Arc { id, sketch, centre, r, start, end } => {
            w.head("arc", id);
            w.w("sketch", sketch);
            w.w("centre", centre);
            w.f("r", *r);
            w.f("start", *start);
            w.f("end", *end);
        }
        Stmt::Constraint { id, sketch, c } => {
            w.head(c.verb(), id);
            w.w("sketch", sketch);
            cons(w, c);
        }
        Stmt::Extrude { id, sketch, outer, dir, length, taper } => {
            w.head("extrude", id);
            w.w("sketch", sketch);
            w.w("outer", outer);
            w.arr("dir", dir);
            w.f("length", *length);
            if let Some(t) = taper {
                w.f("taper", *t);
            }
        }
        Stmt::Sweep { id, sketch, outer, path } => {
            w.head("sweep", id);
            w.w("sketch", sketch);
            w.w("outer", outer);
            w.w("path", path);
        }
        Stmt::Revolve { id, sketch, outer, axis_o, axis_d, angle } => {
            w.head("revolve", id);
            w.w("sketch", sketch);
            w.w("outer", outer);
            w.arr("axis_o", axis_o);
            w.arr("axis_d", axis_d);
            w.f("angle", *angle);
        }
        // VUGMAKEMACHINELIB (SR544): a machine from a library writes the library's name, never its statements.
        Stmt::Machine(m) if m.lib.is_some() => {
            w.head("machine", &m.id);
            if let Some(l) = &m.lib {
                w.w("lib", &l.name);
            }
            if let Some(t) = m.loaded {
                w.u("loaded", t as u64);
            }
        }
        Stmt::Machine(m) => {
            w.head("machine", &m.id);
            w.s("name", &m.name);
            w.w("kind", word_of(&MACHINE_KINDS, m.kind));
            w.w("kinematics", word_of(&KINEMATICS, m.kinematics));
            w.w("units", word_of(&UNITS, m.units));
            w.key("envelope");
            w.bare_box(&m.envelope);
            w.f("safe_z", m.safe_z);
            w.w("power", word_of(&POWER_KINDS, m.power.kind));
            w.f("power_max", m.power.max);
            w.f("ask_above", m.power.ask_above);
            if let Some(t) = m.loaded {
                w.u("loaded", t as u64);
            }
        }
        Stmt::Axis(a) => {
            w.out.push_str("axis");
            w.w("axis", word_of(&AXES, a.id));
            w.f("min", a.min);
            w.f("max", a.max);
            w.f("max_feed", a.max_feed);
            w.f("max_accel", a.max_accel);
            w.f("rapid", a.rapid);
        }
        Stmt::Tool(t) => {
            w.out.push_str("tool");
            w.u("number", t.number as u64);
            w.w("kind", word_of(&TOOL_KINDS, t.kind));
            if matches!(t.kind, make_core::ToolKind::Turning | make_core::ToolKind::Boring) {
                // MAKE-TURN (SR1959), MAKE-TURN-INSIDE (SR1966): their own words.
                w.f("re", 0.5 * t.dc);
                w.f("lead", t.sig);
                w.f(if t.kind == make_core::ToolKind::Boring { "dmin" } else { "back" }, t.ramp_deg.unwrap_or(0.0));
                w.f("lf", t.lf);
                w.f("apmx", t.apmx);
                return;
            }
            if t.kind == make_core::ToolKind::Threading {
                // MAKE-THREAD-CUT (SR1968)
                w.f("angle", t.sig);
                w.f("width", t.dc);
                w.f("apmx", t.apmx);
                return;
            }
            if t.kind == make_core::ToolKind::Parting {
                // MAKE-PART-OFF (SR1967)
                w.f("width", t.dc);
                w.f("lf", t.lf);
                return;
            }
            w.f("dc", t.dc);
            if t.kind == make_core::ToolKind::Chamfer {
                // MAKE-SINK-BEVEL (SR1965): the angle in degrees as it was written, to the last figure that a turn keeps.
                w.f("tip", t.ramp_deg.unwrap_or(0.0));
                w.f("angle", crate::rims::written(t.sig));
                w.f("lf", t.lf);
                w.f("apmx", t.apmx);
                w.u("nof", t.nof as u64);
                if let Some(c) = t.centre_cutting {
                    w.w("cc", word_of(&YESNO, c));
                }
                return;
            }
            w.f("lf", t.lf);
            w.f("apmx", t.apmx);
            w.u("nof", t.nof as u64);
            w.f("sig", t.sig);
            // VUGMAKETOOLCC (SR538): written only when set, so a document without them writes byte-identical.
            if let Some(a) = t.ramp_deg {
                w.f("ramp", a);
            }
            if let Some(c) = t.centre_cutting {
                w.w("cc", word_of(&YESNO, c));
            }
        }
        Stmt::Stock(st) => {
            w.out.push_str("stock");
            match st.shape {
                StockShape::Box { size } => {
                    w.w("shape", "box");
                    w.v3("size", size);
                }
                StockShape::Cylinder { radius, height } => {
                    w.w("shape", "cylinder");
                    w.f("radius", radius);
                    w.f("height", height);
                }
            }
            w.v3("origin", st.origin);
        }
        Stmt::Fixture(fx) => {
            w.out.push_str("fixture");
            w.s("name", &fx.name);
            w.key("keepout");
            w.out.push('[');
            for (i, b) in fx.keepout.iter().enumerate() {
                if i > 0 {
                    w.out.push(' ');
                }
                w.bare_box(b);
            }
            w.out.push(']');
        }
        Stmt::Setup(u) => {
            w.out.push_str("setup");
            if u.under != 0.0 {
                w.f("under", u.under);
            }
            if u.chuck != 0.0 {
                w.f("chuck", u.chuck);
            }
        }
        // MAKE-HOLDER (SR1963)
        Stmt::Holder(k) => {
            w.out.push_str("holder");
            w.u("tool", k.tool as u64);
            if let Some(s) = k.shank {
                w.key("shank");
                w.nums(&[s.flutes, s.d]);
            }
            w.stack(&k.stack);
        }
        Stmt::Nose(s) => {
            w.out.push_str("nose");
            w.stack(s);
        }
        // MAKE-SIDES (SR1964)
        Stmt::Side(s) => {
            w.head("side", &s.id);
            if let Some(d) = &s.down {
                w.w("down", d);
            }
            if let Some(u) = &s.up {
                w.arr("up", u);
            }
            w.arr("zero", &s.zero);
            if let Some(x) = &s.x {
                w.arr("x", x);
            }
            if let Some(d) = &s.stop {
                w.w("stop", d);
            }
            if s.under != 0.0 {
                w.f("under", s.under);
            }
        }
        Stmt::Op { id, on, op } => write_op(w, id, on, op),
        // MAKE-FOLLOW (SR1957): the short form, its keys in the typed form's order.
        Stmt::From { id, on, op } => {
            use crate::follow::FromOp;
            if let FromOp::Slice { chord, up, print } = op {
                w.head("slice", id);
                w.w("on", on);
                write_slice(w, &print.params);
                w.f("chord", *chord);
                if print.overhang != crate::follow::OVERHANG {
                    w.f("overhang", print.overhang);
                }
                if print.air != crate::follow::AIR {
                    w.f("air", print.air);
                }
                if *up != [0.0, 0.0, 1.0] {
                    w.v3("up", make_core::Vec3::new(up[0], up[1], up[2]));
                }
                return;
            }
            if let FromOp::Turn { step, leave, chord, from, to, flip, tool, feed, finish, rpm } = op {
                w.head("turn", id);
                w.w("on", on);
                w.f("step", *step);
                w.f("leave", *leave);
                w.f("chord", *chord);
                for (k, v) in [("from", from), ("to", to)] {
                    if let Some(v) = v {
                        w.f(k, *v);
                    }
                }
                if *flip {
                    w.w("flip", "yes");
                }
                w.u("tool", *tool as u64);
                w.f("feed", *feed);
                w.f("finish", *finish);
                w.f("rpm", *rpm);
                return;
            }
            // MAKE-TURN-INSIDE (SR1966)
            if let FromOp::Centre { to, peck, flip, tool, feed, rpm } = op {
                w.head("drill", id);
                w.w("on", on);
                w.f("to", *to);
                w.f("peck", *peck);
                if *flip {
                    w.w("flip", "yes");
                }
                w.u("tool", *tool as u64);
                w.f("feed", *feed);
                w.f("rpm", *rpm);
                return;
            }
            // MAKE-THREAD-CUT (SR1968)
            if let FromOp::CutThread { lead, out, flip, tool, rpm } = op {
                w.head("cut_thread", id);
                w.w("on", on);
                w.f("in", *lead);
                w.f("out", *out);
                if *flip {
                    w.w("flip", "yes");
                }
                w.u("tool", *tool as u64);
                w.f("rpm", *rpm);
                return;
            }
            // MAKE-PART-OFF (SR1967)
            if let FromOp::PartOff { stub, past, flip, tool, feed, rpm } = op {
                w.head("part_off", id);
                w.w("on", on);
                for (k, v) in [("stub", stub), ("past", past)] {
                    if let Some(v) = v {
                        w.f(k, *v);
                    }
                }
                if *flip {
                    w.w("flip", "yes");
                }
                w.u("tool", *tool as u64);
                w.f("feed", *feed);
                w.f("rpm", *rpm);
                return;
            }
            if let FromOp::Bore { step, leave, chord, to, flip, tool, feed, finish, rpm } = op {
                w.head("bore", id);
                w.w("on", on);
                w.f("step", *step);
                w.f("leave", *leave);
                w.f("chord", *chord);
                if let Some(v) = to {
                    w.f("to", *v);
                }
                if *flip {
                    w.w("flip", "yes");
                }
                w.u("tool", *tool as u64);
                w.f("feed", *feed);
                w.f("finish", *finish);
                w.f("rpm", *rpm);
                return;
            }
            // MAKE-SINK-BEVEL (SR1965)
            if let FromOp::Sink { tool, feeds, .. } | FromOp::Bevel { tool, feeds } = op {
                w.head(match op { FromOp::Sink { bore: true, .. } => "counterbore", FromOp::Sink { .. } => "countersink", _ => "bevel" }, id);
                w.w("on", on);
                w.u("tool", *tool as u64);
                w.f("feed", feeds.feed);
                w.f("plunge", feeds.plunge);
                w.f("rpm", feeds.rpm);
                return;
            }
            let (verb, chord, tool, feeds) = match op {
                FromOp::Drill { tool, feeds, .. } => ("drill", None, tool, feeds),
                FromOp::Pocket { chord, tool, feeds, .. } => ("pocket", Some(chord), tool, feeds),
                FromOp::Contour { chord, tool, feeds } => ("contour", Some(chord), tool, feeds),
                FromOp::Turn { .. } | FromOp::Centre { .. } | FromOp::PartOff { .. } | FromOp::CutThread { .. } | FromOp::Bore { .. } | FromOp::Slice { .. } | FromOp::Sink { .. } | FromOp::Bevel { .. } => return,
            };
            w.head(verb, id);
            w.w("on", on);
            if let FromOp::Drill { peck, .. } = op {
                w.f("peck", *peck);
            }
            if let FromOp::Pocket { stepover, .. } = op {
                w.f("stepover", *stepover);
            }
            if let Some(c) = chord {
                w.f("chord", *c);
            }
            if let FromOp::Pocket { climb, .. } = op {
                w.w("climb", word_of(&YESNO, *climb));
            }
            w.u("tool", *tool as u64);
            w.f("feed", feeds.feed);
            w.f("plunge", feeds.plunge);
            w.f("rpm", feeds.rpm);
        }
        // VUGFACEFILLET (SR511): the edge edits.
        Stmt::Fillet { id, on, edges, r } => write_edit(w, "fillet", id, on, &index_words(edges), &[("r", *r)]),
        Stmt::Chamfer { id, on, edges, d1, d2 } => {
            write_edit(w, "chamfer", id, on, &index_words(edges), &[("d1", *d1), ("d2", *d2)])
        }
        // VUGDOCNAMES (SR1339): the edit's own line, its edges the stored canonical words.
        Stmt::Referenced { edit, edges } => match &**edit {
            Stmt::Fillet { id, on, r, .. } => write_edit(w, "fillet", id, on, edges, &[("r", *r)]),
            Stmt::Chamfer { id, on, d1, d2, .. } => write_edit(w, "chamfer", id, on, edges, &[("d1", *d1), ("d2", *d2)]),
            other => stmt(w, other),
        },
        Stmt::Scan { id, path, pose, confidence } => {
            w.head("scan", id);
            w.s("path", path);
            match pose {
                Pose::Identity => w.w("pose", "identity"),
                Pose::Turntable => w.w("pose", "turntable"),
                Pose::File(p) => {
                    w.w("pose", "file");
                    w.s("poses", p);
                }
                Pose::Icp => w.w("pose", "icp"),
            }
            w.f("confidence", *confidence);
        }
        // VUGDOCPHOTOREF (SR652): the photo under the document, id-less like `stock`.
        Stmt::Photo { path, pitch_mm, h } => {
            w.out.push_str("photo");
            w.s("path", path);
            w.f("pitch", *pitch_mm);
            if let Some(h) = h {
                w.arr("h", h); // VUGDOCPHOTOREFCROP (SR660): the frame, only when the document carries one
            }
        }
        // VUGDOCBOOL (SR1332): the feature's own line, then `as=` and `into=` (`as=new` is never written).
        Stmt::Combined { feature, op, into } => {
            stmt(w, feature);
            w.w("as", word_of(&COMBINES, *op));
            w.w("into", into);
        }
        Stmt::Boolean { id, op, a, b } => {
            w.head("boolean", id);
            w.w("op", word_of(&BOOL_OPS, *op));
            w.w("a", a);
            w.w("b", b);
        }
        // VUGDOCPARAM (SR1334): a param keeps its expression; a driven statement writes each slot's expression.
        Stmt::Param { id, value, expr } => {
            w.head("param", id);
            w.key("value");
            match expr {
                Some(e) => {
                    w.out.push('(');
                    w.out.push_str(&e.text());
                    w.out.push(')');
                }
                None => w.out.push_str(&f64_text(*value)),
            }
        }
        // VUGPATTERN (SR1351): the module doc's table; `as=new` never written, `angle=full` as the word.
        Stmt::Pattern { id, of, kind, count } => {
            w.head("pattern", id);
            w.w("of", of);
            match kind {
                PatternKind::Linear { dir, spacing, .. } => {
                    w.w("kind", "linear");
                    w.arr("dir", dir);
                    w.f("spacing", *spacing);
                }
                PatternKind::Circular { axis_o, axis_d, angle } => {
                    w.w("kind", "circular");
                    w.arr("axis_o", axis_o);
                    w.arr("axis_d", axis_d);
                    match angle {
                        Some(a) => w.f("angle", *a),
                        None => w.w("angle", "full"),
                    }
                }
            }
            w.u("count", *count as u64);
            if let PatternKind::Linear { rows: Some(r), .. } = kind {
                w.arr("dir2", &r.dir); // PATTERN-GRID (SR1630)
                w.f("spacing2", r.spacing);
                w.u("count2", r.count as u64);
            }
        }
        // SHELL (SR1552)
        Stmt::Shell { id, on, t, open } => {
            w.head("shell", id);
            w.w("on", on);
            w.f("t", *t);
            w.w("open", open);
        }
        // VUG-HOLE-FEATURE (SR1560)
        Stmt::Hole { id, on, face, hole } => {
            use crate::hole::{FITS, Head, Size};
            w.head("hole", id);
            w.w("on", on);
            w.w("face", face);
            w.arr("at", &hole.at);
            match hole.size {
                Size::Mm(d) => w.f("d", d),
                Size::Iso { thread, fit } => {
                    w.w("std", thread);
                    w.w("fit", word_of(&FITS, fit));
                }
            }
            match hole.depth {
                Some(z) => w.f("depth", z),
                None => w.w("depth", "thru"),
            }
            if let Some(t) = hole.tip {
                w.f("tip", t); // HOLE-DRILL-POINT (SR1603)
            }
            match hole.head {
                Head::Plain => {}
                Head::Cbore { d, h } => w.arr("cbore", &[d, h]),
                Head::Csink { d, deg } => w.arr("csink", &[d, deg]),
            }
            if let Some(s) = &hole.slot {
                w.arr("slot", s); // SLOT (SR1754)
            }
        }
        // THREAD-CALLOUT (SR1671)
        Stmt::Thread { id, on, face, thread } => {
            w.head("thread", id);
            w.w("on", on);
            w.w("face", face);
            w.w("std", thread.std);
            if let Some(p) = thread.pitch {
                w.f("pitch", p);
            }
            if let Some((l, at)) = &thread.length {
                w.f("length", *l);
                w.arr("at", at);
            }
            if let Some(c) = &thread.class {
                w.w("class", c);
            }
        }
        Stmt::Mirror { id, of, plane_o, plane_n, join } => {
            w.head("mirror", id);
            w.w("of", of);
            w.arr("plane_o", plane_o);
            w.arr("plane_n", plane_n);
            if *join {
                w.w("as", "join");
            }
        }
        // VUGSTUDY (SR1370): the study statements, keys in the reader's order; the optional caps written only when set.
        Stmt::Material { id, of, lib } => {
            w.head("material", id);
            w.w("of", of);
            w.w("lib", lib);
        }
        Stmt::Study { id, of, h, elements, budget, quarter, kind, modes, cycle, until } => {
            w.head("study", id);
            if w.more.is_empty() {
                w.w("of", of);
            } else {
                w.w("of", &format!("[{of} {}]", w.more.join(" ")));
            }
            w.f("h", *h);
            if let Some(n) = elements {
                w.u("elements", *n);
            }
            if let Some(n) = budget {
                w.u("budget", *n);
            }
            if let Some(n) = quarter {
                w.u("quarter", *n as u64);
            }
            // FEA-KINDS (SR1494): written only when set, so a static study's line is byte-identical.
            if let Some(k) = kind {
                w.w("kind", k.word());
            }
            if let Some(n) = modes {
                w.u("modes", *n as u64);
            }
            if let Some(c) = cycle {
                w.w("cycle", c.word()); // FEA-FATIGUE (SR1732)
            }
            // FEA-WARMING (SR1800)
            match until {
                Some(fea_core::heat::warming::Until::Time(t)) => w.f("time", *t),
                Some(fea_core::heat::warming::Until::Reach(k)) => w.f("reach", *k),
                None => {}
            }
        }
        Stmt::Support { id, study, kind, face, stands, step } => {
            use crate::SupportKind as K;
            w.head("support", id);
            w.w("study", study);
            w.w("kind", kind.word());
            if let Some(f) = face {
                w.w("face", f);
            }
            let yes = |b: bool| word_of(&YESNO, b);
            match kind {
                K::Fixed | K::Roller => {}
                K::Cylinder { radial, axial, tangential } => {
                    w.w("radial", yes(*radial));
                    w.w("axial", yes(*axial));
                    w.w("tangential", yes(*tangential));
                }
                K::Moved { by } => w.arr("by", by),
                K::CylinderMoved { radial, tangential, by } => {
                    w.w("radial", yes(*radial));
                    w.w("tangential", yes(*tangential));
                    w.arr("by", by);
                }
                K::Point { at, axes } | K::PointMoved { at, axes, .. } => {
                    w.arr("at", at);
                    let names: alloc::vec::Vec<&str> = ["x", "y", "z"].iter().zip(axes).filter(|(_, on)| **on).map(|(n, _)| *n).collect();
                    w.key("axes");
                    w.out.push('[');
                    w.out.push_str(&names.join(" "));
                    w.out.push(']');
                    if let K::PointMoved { by, .. } = kind {
                        w.arr("by", by);
                    }
                }
            }
            if *stands {
                w.w("swing", "no"); // SR1799
            }
            if let Some(n) = step {
                w.f("step", *n as f64); // SR1843
            }
        }
        Stmt::Load { id, study, kind, face, stands, step } => {
            use crate::LoadKind as K;
            w.head("load", id);
            w.w("study", study);
            if let Some(f) = face {
                w.w("face", f);
            }
            match kind {
                K::Force(v) => w.arr("force", v),
                K::Pressure(p) => w.f("pressure", *p),
                K::Bearing(v) => w.arr("bearing", v),
                K::Remote { force, at } => {
                    w.arr("remote", force);
                    w.arr("at", at);
                }
                K::Moment(v) => w.arr("moment", v),
                K::Gravity(v) => w.arr("gravity", v),
                K::Temperature(t) => w.f("temperature", *t),
                K::Preload { force, thread, pitch } => {
                    w.f("preload", *force);
                    if let Some(t) = thread {
                        w.w("thread", t.word()); // SR1902
                    }
                    if let Some(p) = pitch {
                        w.f("pitch", *p);
                    }
                }
            }
            if *stands {
                w.w("swing", "no"); // SR1761
            }
            if let Some(n) = step {
                w.f("step", *n as f64); // SR1843
            }
        }
        // FEA-CONDUCTION (SR1736)
        Stmt::Heat { id, study, kind, face, step } => {
            w.head("heat", id);
            w.w("study", study);
            w.w("face", face);
            match kind {
                crate::HeatKind::Held(t) => w.f("held", *t),
                crate::HeatKind::Power(p) => w.f("power", *p),
                crate::HeatKind::Film { film, air } => {
                    w.f("film", *film);
                    w.f("air", *air);
                }
            }
            if let Some(n) = step {
                w.f("step", *n as f64); // SR1905
            }
        }
        // FEA-CONTACT (SR1636)
        Stmt::Contact { id, study, of, slides, mu, interference, clearance, conductance, at } => {
            w.head("contact", id);
            w.w("study", study);
            w.w("of", &format!("[{}]", of.join(" ")));
            if *slides {
                w.w("kind", "slide");
            }
            if let Some(x) = mu {
                w.f("mu", *x);
            }
            if let Some(x) = interference {
                w.f("interference", *x);
            }
            if let Some(x) = clearance {
                w.f("clearance", *x);
            }
            if let Some(x) = conductance {
                w.f("conductance", *x);
            }
            if let Some(x) = at {
                w.f("at", *x); // SR1904
            }
        }
        // FEA-MULTIMATERIAL (SR1587): the study's bodies in its `of=`, a support's or load's body last.
        Stmt::Bodies { stmt: inner, more } => match &**inner {
            Stmt::Study { .. } => {
                w.more = more;
                stmt(w, inner);
                w.more = &[];
            }
            _ => {
                stmt(w, inner);
                more.iter().for_each(|b| w.w("body", b));
            }
        },
        Stmt::Driven { stmt: inner, exprs } => {
            let outer = w.slots.replace(exprs);
            stmt(w, inner);
            w.slots = outer;
        }
    }
}

fn cons(w: &mut W, c: &Cons) {
    match c {
        Cons::Coincident(a, b) => {
            w.pref("a", a);
            w.pref("b", b);
        }
        Cons::PointOnLine(p, l) | Cons::Midpoint(p, l) => {
            w.pref("p", p);
            w.w("line", l);
        }
        Cons::PointOnCircle(p, c) => {
            w.pref("p", p);
            w.w("circle", c);
        }
        Cons::Horizontal(l) | Cons::Vertical(l) => w.w("line", l),
        Cons::Parallel(a, b)
        | Cons::Perpendicular(a, b)
        | Cons::TangentCircles(a, b)
        | Cons::EqualLength(a, b)
        | Cons::EqualRadius(a, b) => {
            w.w("a", a);
            w.w("b", b);
        }
        Cons::TangentLineCircle(l, c) => {
            w.w("line", l);
            w.w("circle", c);
        }
        Cons::Distance(a, b, d) => {
            w.pref("a", a);
            w.pref("b", b);
            w.f("d", *d);
        }
        Cons::DistancePointLine(p, l, d) => {
            w.pref("p", p);
            w.w("line", l);
            w.f("d", *d);
        }
        Cons::Angle(a, b, t) => {
            w.w("a", a);
            w.w("b", b);
            w.f("angle", *t);
        }
        Cons::Radius(c, r) => {
            w.w("circle", c);
            w.f("r", *r);
        }
        Cons::Diameter(c, d) => {
            w.w("circle", c);
            w.f("d", *d);
        }
        Cons::Fix(p, at) => {
            w.pref("p", p);
            w.arr("at", at);
        }
        Cons::Symmetric(a, b, l) => {
            w.pref("a", a);
            w.pref("b", b);
            w.w("line", l);
        }
    }
}

/// One Op statement, verb per variant (the compose site for VUGMAKEPOCKET / VUGMAKESLICE: a new field is a new key).
fn write_op(w: &mut W, id: &str, on: &str, op: &Op) {
    match op {
        Op::Drill { points, top, depth, peck, tool, feeds } => {
            w.head("drill", id);
            w.w("on", on);
            w.pts("points", points);
            w.f("top", *top);
            w.f("depth", *depth);
            w.f("peck", *peck);
            w.u("tool", *tool as u64);
            w.f("feed", feeds.feed);
            w.f("plunge", feeds.plunge);
            w.f("rpm", feeds.rpm);
        }
        Op::Contour { profile, top, depth, side, tool, feeds } => {
            w.head("contour", id);
            w.w("on", on);
            w.pts("profile", profile);
            w.f("top", *top);
            w.f("depth", *depth);
            w.w("side", word_of(&SIDES, *side));
            w.u("tool", *tool as u64);
            w.f("feed", feeds.feed);
            w.f("plunge", feeds.plunge);
            w.f("rpm", feeds.rpm);
        }
        Op::Pocket2_5D { outline, islands, top, depth, stepover, chord, climb, tool, feeds } => {
            w.head("pocket", id);
            w.w("on", on);
            w.pts("outline", outline);
            w.polys("islands", islands);
            w.f("top", *top);
            w.f("depth", *depth);
            w.f("stepover", *stepover);
            w.f("chord", *chord);
            w.w("climb", word_of(&YESNO, *climb));
            w.u("tool", *tool as u64);
            w.f("feed", feeds.feed);
            w.f("plunge", feeds.plunge);
            w.f("rpm", feeds.rpm);
        }
        Op::Face { lo, hi, top, depth, stepover, along, tool, feeds } => {
            w.head("face", id);
            w.w("on", on);
            w.arr("lo", &[lo.x, lo.y]);
            w.arr("hi", &[hi.x, hi.y]);
            w.f("top", *top);
            w.f("depth", *depth);
            w.f("stepover", *stepover);
            w.w("along", word_of(&FACE_DIRS, *along));
            w.u("tool", *tool as u64);
            w.f("feed", feeds.feed);
            w.f("plunge", feeds.plunge);
            w.f("rpm", feeds.rpm);
        }
        Op::Slice { triangles, params } => {
            // VUGMAKESLICE (SR483), composed at the fold: the soup as [[x y z] [x y z] [x y z]] per triangle.
            w.head("slice", id);
            w.w("on", on);
            w.key("triangles");
            w.out.push('[');
            for (i, t) in triangles.iter().enumerate() {
                if i > 0 {
                    w.out.push(' ');
                }
                w.out.push('[');
                for (j, p) in t.iter().enumerate() {
                    if j > 0 {
                        w.out.push(' ');
                    }
                    w.nums(&[p.x, p.y, p.z]);
                }
                w.out.push(']');
            }
            w.out.push(']');
            write_slice(w, params);
        }
        Op::PrintLayers { slices, tool } => {
            w.head("print_layers", id);
            w.w("on", on);
            w.key("slices");
            w.out.push('[');
            for (i, (z, polys)) in slices.iter().enumerate() {
                if i > 0 {
                    w.out.push(' ');
                }
                w.out.push('[');
                w.num(*z); // VUGDOCPARAM (SR1334): through THE number writer
                w.out.push(' ');
                w.bare_polys(polys);
                w.out.push(']');
            }
            w.out.push(']');
            w.u("tool", *tool as u64);
        }
        // VUGMAKEREST (SR517): the rest a pocket with `after` at `stepover` left, cut with `tool`.
        Op::Rest { outline, islands, top, depth, after, stepover, climb, tool, feeds } => {
            w.head("rest", id);
            w.w("on", on);
            w.pts("outline", outline);
            w.polys("islands", islands);
            w.f("top", *top);
            w.f("depth", *depth);
            w.u("after", *after as u64);
            w.f("stepover", *stepover);
            w.w("climb", word_of(&YESNO, *climb));
            w.u("tool", *tool as u64);
            w.f("feed", feeds.feed);
            w.f("plunge", feeds.plunge);
            w.f("rpm", feeds.rpm);
        }
        Op::LaserCut { polylines, passes } => {
            w.head("laser_cut", id);
            w.w("on", on);
            w.polys("polylines", polylines);
            w.u("passes", *passes as u64);
        }
    }
}

/// VUGDOCDIFF (SR501): one statement as the writer's text, no header and no LF — the canonical `key=value` form
/// (a fixed key order per verb) that `diff` reads field by field, so the field diff needs no per-variant code.
pub(crate) fn stmt_text(s: &Stmt) -> String {
    let mut w = W::new();
    stmt(&mut w, s);
    w.out
}

/// VUGDOCNAMES (SR1339): index `Name`s as their bracketed words, brep_core's `Name::to_word` (the one table).
fn index_words(edges: &[brep_core::Name]) -> alloc::vec::Vec<String> {
    edges.iter().map(|n| format!("[{}]", n.to_word())).collect()
}

/// VUGFACEFILLET (SR511): `<verb> <id> on=<feature> edges=[<word> ...]` then the values in the given order; each word
/// bracketed (an index word `[op role a b]`, a source word as stored, VUGDOCNAMES SR1339).
fn write_edit(w: &mut W, verb: &str, id: &str, on: &str, edges: &[String], vals: &[(&str, f64)]) {
    w.head(verb, id);
    w.w("on", on);
    w.key("edges");
    w.out.push('[');
    for (i, e) in edges.iter().enumerate() {
        if i > 0 {
            w.out.push(' ');
        }
        w.out.push_str(e);
    }
    w.out.push(']');
    for (k, x) in vals {
        w.f(k, *x);
    }
}

/// A slice's figures, both forms'.
fn write_slice(w: &mut W, params: &make_core::SliceParams) {
    w.u("tool", params.tool as u64);
    w.f("layer_h", params.layer_h);
    w.f("first_layer", params.first_layer);
    w.f("width", params.width);
    w.u("perimeters", params.perimeters as u64);
    w.f("density", params.density);
    w.u("top_layers", params.top_layers as u64);
    w.u("bottom_layers", params.bottom_layers as u64);
    w.f("filament", params.filament);
    w.f("print_feed", params.print_feed);
    w.f("first_layer_feed", params.first_layer_feed);
    w.f("retract", params.retract);
    w.f("retract_feed", params.retract_feed);
    w.f("retract_min_travel", params.retract_min_travel);
    w.f("z_hop", params.z_hop);
    w.f("hotend_c", params.hotend_c);
    w.f("bed_c", params.bed_c);
}
