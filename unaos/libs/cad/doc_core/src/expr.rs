// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Vug (CODEX §2, 3D) — shared-core: doc_core::expr, the parameter expression language (VUGDOCPARAM, SR1334).
//!
//! A numeric value of a statement may be written `(<expr>)`; `param <id> value=<expr>` names a value. The language, the
//! ONE table (plan gap G6, decision RD-5):
//!
//! | form | meaning |
//! |---|---|
//! | `12` `0.75` `1e-7` `2.5E3` | an f64 literal: digits [`.` digits] [`e`/`E` [`+`/`-`] digits], core's parse; a `-` directly before a literal is part of it (`-2` is the literal -2) |
//! | `w` | an EARLIER `param` by id (`[A-Za-z_][A-Za-z0-9_]*`); a later, unknown or self reference is `UnknownRef`, another kind of statement `WrongTarget` |
//! | `a+b` `a-b` | the lowest precedence, left-associative |
//! | `a*b` `a/b` | above `+` `-`, left-associative; a zero divisor refuses `DivisionByZero` |
//! | `-a` | unary minus, above `*` `/` (`-a*b` is `(-a)*b`; `-(a+b)` negates the sum) |
//! | `(e)` | grouping |
//! | `sqrt(x)` `abs(x)` `min(a,b)` `max(a,b)` | libm `sqrt` (x < 0 refuses `Domain`), `fabs`, `fmin`, `fmax` |
//! | `sin(x)` `cos(x)` `tan(x)` | libm; x in RADIANS, the document's angle unit (arc `start` / `end`, revolve `angle`, the `angle` constraint) |
//! | `asin(x)` `acos(x)` `atan2(y,x)` | libm; the result in radians (`asin` / `acos` of \|x\| > 1 refuses `Domain`) |
//! | `pi()` | `core::f64::consts::PI` |
//! | `deg(x)` | x degrees in radians: `x * (PI / 180.0)` |
//!
//! Every value is millimetres and radians (BP-vug-2: the document is always mm; display units are a face's Principia
//! preference, not the document's). A call carries `()` so a function name never shadows a param id. Any node whose
//! value is not finite refuses `NonFinite` at its column. No power operator, comparison or conditional.
//!
//! THE canonical spelling ([`Expr::text`]): no spaces; the fewest parentheses that re-read to the same tree (a child of
//! a binary operator is parenthesised when its precedence is lower, or, as the right child, equal; a negated binary or
//! literal is parenthesised: `-(a*b)`, `-(2)`); arguments joined by `,`; every number by [`crate::f64_text`]. One token
//! for the writer's key=value split, so [`crate::diff`] names an expression change with no code of its own.

use alloc::boxed::Box;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::f64::consts::PI;

use crate::What;
use crate::write::f64_text;

/// An expression tree, as the document keeps it (no columns: two spellings of one tree are equal).
#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    Num(f64),
    /// An earlier `param` by id.
    Param(String),
    Neg(Box<Expr>),
    Bin(BinOp, Box<Expr>, Box<Expr>),
    Call(Func, Vec<Expr>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
}

/// The named functions (the table above).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Func {
    Sqrt,
    Abs,
    Min,
    Max,
    Sin,
    Cos,
    Tan,
    Asin,
    Acos,
    Atan2,
    Pi,
    Deg,
}

/// The function table: name, function, argument count (ONE spelling each).
pub(crate) const FUNCS: [(&str, Func, u8); 12] = [
    ("sqrt", Func::Sqrt, 1),
    ("abs", Func::Abs, 1),
    ("min", Func::Min, 2),
    ("max", Func::Max, 2),
    ("sin", Func::Sin, 1),
    ("cos", Func::Cos, 1),
    ("tan", Func::Tan, 1),
    ("asin", Func::Asin, 1),
    ("acos", Func::Acos, 1),
    ("atan2", Func::Atan2, 2),
    ("pi", Func::Pi, 0),
    ("deg", Func::Deg, 1),
];

impl Func {
    pub fn name(self) -> &'static str {
        FUNCS.iter().find(|(_, f, _)| *f == self).map(|(n, _, _)| *n).unwrap_or("?")
    }
    pub fn arity(self) -> u8 {
        FUNCS.iter().find(|(_, f, _)| *f == self).map(|(_, _, a)| *a).unwrap_or(0)
    }
}

/// DEBUG-NAMES (SR1758): every function's name, as a person reads a list.
pub(crate) fn function_names() -> String {
    let n = FUNCS.map(|(n, _, _)| n);
    let (last, rest) = n.split_last().unwrap_or((&"", &[]));
    alloc::format!("{} and {last}", rest.join(", "))
}

/// Nesting deeper than this refuses `BadExpr` at the opening that passes it (a hostile line never overflows the stack).
pub const MAX_DEPTH: u32 = 64;

impl Expr {
    /// THE canonical text, without the enclosing parentheses the writer adds.
    pub fn text(&self) -> String {
        let mut s = String::new();
        put(self, &mut s);
        s
    }

    /// The param ids the expression names, left to right (repeats kept).
    pub fn params(&self) -> Vec<&str> {
        let mut v = Vec::new();
        names(self, &mut v);
        v
    }

    /// Parse `src` (an expression without its enclosing parentheses); a refusal carries the 1-based byte column in
    /// `src` and the reader's name for the fault. References are not resolved here.
    pub fn parse(src: &str) -> Result<Expr, (u32, What)> {
        parse(src, 1).map(strip)
    }
}

fn names<'a>(e: &'a Expr, v: &mut Vec<&'a str>) {
    match e {
        Expr::Num(_) => {}
        Expr::Param(p) => v.push(p),
        Expr::Neg(x) => names(x, v),
        Expr::Bin(_, a, b) => {
            names(a, v);
            names(b, v);
        }
        Expr::Call(_, xs) => xs.iter().for_each(|x| names(x, v)),
    }
}

fn prec(e: &Expr) -> u8 {
    match e {
        Expr::Bin(BinOp::Add | BinOp::Sub, ..) => 1,
        Expr::Bin(BinOp::Mul | BinOp::Div, ..) => 2,
        Expr::Neg(_) => 3,
        _ => 4,
    }
}

fn put(e: &Expr, s: &mut String) {
    match e {
        Expr::Num(x) => s.push_str(&f64_text(*x)),
        Expr::Param(p) => s.push_str(p),
        Expr::Neg(x) => {
            s.push('-');
            let wrap = matches!(**x, Expr::Bin(..) | Expr::Num(_));
            wrapped(x, wrap, s);
        }
        Expr::Bin(op, a, b) => {
            let p = prec(e);
            wrapped(a, prec(a) < p, s);
            s.push(match op {
                BinOp::Add => '+',
                BinOp::Sub => '-',
                BinOp::Mul => '*',
                BinOp::Div => '/',
            });
            wrapped(b, prec(b) <= p, s);
        }
        Expr::Call(f, xs) => {
            s.push_str(f.name());
            s.push('(');
            for (i, x) in xs.iter().enumerate() {
                if i > 0 {
                    s.push(',');
                }
                put(x, s);
            }
            s.push(')');
        }
    }
}

fn wrapped(e: &Expr, wrap: bool, s: &mut String) {
    if wrap {
        s.push('(');
    }
    put(e, s);
    if wrap {
        s.push(')');
    }
}

// ---- the spanned tree the reader evaluates (each node keeps the column a refusal names) ----

pub(crate) enum Node {
    Num(f64, u32),
    Param(String, u32),
    Neg(Box<Node>),
    Bin(BinOp, Box<Node>, Box<Node>, u32),
    Call(Func, Vec<Node>, u32),
}

pub(crate) type Bad = (u32, What);

struct P<'a> {
    b: &'a [u8],
    pos: usize,
    col0: u32,
    depth: u32,
}

impl P<'_> {
    fn col(&self) -> u32 {
        self.col0 + self.pos as u32
    }
    fn peek(&self) -> Option<u8> {
        self.b.get(self.pos).copied()
    }
    fn ws(&mut self) {
        while matches!(self.peek(), Some(b' ') | Some(b'\t')) {
            self.pos += 1;
        }
    }
    fn bad(&self) -> Bad {
        (self.col(), What::BadExpr)
    }
    fn deeper(&mut self) -> Result<(), Bad> {
        self.depth += 1;
        if self.depth > MAX_DEPTH { Err(self.bad()) } else { Ok(()) }
    }
    fn expr(&mut self) -> Result<Node, Bad> {
        let mut t = self.term()?;
        loop {
            self.ws();
            let op = match self.peek() {
                Some(b'+') => BinOp::Add,
                Some(b'-') => BinOp::Sub,
                _ => return Ok(t),
            };
            let c = self.col();
            self.pos += 1;
            let r = self.term()?;
            t = Node::Bin(op, Box::new(t), Box::new(r), c);
        }
    }
    fn term(&mut self) -> Result<Node, Bad> {
        let mut t = self.unary()?;
        loop {
            self.ws();
            let op = match self.peek() {
                Some(b'*') => BinOp::Mul,
                Some(b'/') => BinOp::Div,
                _ => return Ok(t),
            };
            let c = self.col();
            self.pos += 1;
            let r = self.unary()?;
            t = Node::Bin(op, Box::new(t), Box::new(r), c);
        }
    }
    fn unary(&mut self) -> Result<Node, Bad> {
        self.ws();
        if self.peek() != Some(b'-') {
            return self.primary();
        }
        let c = self.col();
        self.pos += 1;
        self.ws();
        if matches!(self.peek(), Some(d) if d.is_ascii_digit()) {
            let (x, _) = self.number()?;
            return Ok(Node::Num(-x, c));
        }
        self.deeper()?;
        let x = self.unary()?;
        self.depth -= 1;
        Ok(Node::Neg(Box::new(x)))
    }
    fn number(&mut self) -> Result<(f64, u32), Bad> {
        let c = self.col();
        let st = self.pos;
        let digits = |p: &mut Self| {
            while matches!(p.peek(), Some(d) if d.is_ascii_digit()) {
                p.pos += 1;
            }
        };
        digits(self);
        if self.peek() == Some(b'.') {
            self.pos += 1;
            digits(self);
        }
        if matches!(self.peek(), Some(b'e') | Some(b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+') | Some(b'-')) {
                self.pos += 1;
            }
            digits(self);
        }
        let t = core::str::from_utf8(&self.b[st..self.pos]).unwrap_or("");
        let x: f64 = t.parse().map_err(|_| (c, What::BadNumber))?;
        Ok((x, c))
    }
    fn primary(&mut self) -> Result<Node, Bad> {
        self.ws();
        match self.peek() {
            Some(d) if d.is_ascii_digit() => {
                let (x, c) = self.number()?;
                Ok(Node::Num(x, c))
            }
            Some(b'(') => {
                self.deeper()?;
                self.pos += 1;
                let e = self.expr()?;
                self.ws();
                if self.peek() != Some(b')') {
                    return Err(self.bad());
                }
                self.pos += 1;
                self.depth -= 1;
                Ok(e)
            }
            Some(a) if a.is_ascii_alphabetic() || a == b'_' => {
                let c = self.col();
                let st = self.pos;
                while matches!(self.peek(), Some(x) if x.is_ascii_alphanumeric() || x == b'_') {
                    self.pos += 1;
                }
                let name = core::str::from_utf8(&self.b[st..self.pos]).unwrap_or("").to_string();
                let save = self.pos;
                self.ws();
                if self.peek() != Some(b'(') {
                    self.pos = save;
                    return Ok(Node::Param(name, c));
                }
                let Some(&(_, f, want)) = FUNCS.iter().find(|(n, _, _)| *n == name) else {
                    return Err((c, What::UnknownFunction(name)));
                };
                self.deeper()?;
                self.pos += 1;
                let mut args = Vec::new();
                self.ws();
                if self.peek() == Some(b')') {
                    self.pos += 1;
                } else {
                    loop {
                        args.push(self.expr()?);
                        self.ws();
                        match self.peek() {
                            Some(b',') => self.pos += 1,
                            Some(b')') => {
                                self.pos += 1;
                                break;
                            }
                            _ => return Err(self.bad()),
                        }
                    }
                }
                self.depth -= 1;
                if args.len() != want as usize {
                    let got = args.len().min(u8::MAX as usize) as u8;
                    return Err((c, What::ArgCount { func: f.name(), want, got }));
                }
                Ok(Node::Call(f, args, c))
            }
            _ => Err(self.bad()),
        }
    }
}

/// Parse `src` (the text between the value's parentheses), its first byte at column `col0`.
pub(crate) fn parse(src: &str, col0: u32) -> Result<Node, Bad> {
    let mut p = P { b: src.as_bytes(), pos: 0, col0, depth: 0 };
    let e = p.expr()?;
    p.ws();
    if p.pos < p.b.len() {
        return Err(p.bad());
    }
    Ok(e)
}

/// Every param reference resolved through `look` (which refuses an unknown / later / wrong-kind id), nothing evaluated.
pub(crate) fn resolve(n: &Node, look: &dyn Fn(&str, u32) -> Result<f64, Bad>) -> Result<(), Bad> {
    match n {
        Node::Num(..) => Ok(()),
        Node::Param(p, c) => look(p, *c).map(|_| ()),
        Node::Neg(x) => resolve(x, look),
        Node::Bin(_, a, b, _) => {
            resolve(a, look)?;
            resolve(b, look)
        }
        Node::Call(_, xs, _) => xs.iter().try_for_each(|x| resolve(x, look)),
    }
}

fn finite(x: f64, c: u32) -> Result<f64, Bad> {
    if x.is_finite() { Ok(x) } else { Err((c, What::NonFinite)) }
}

/// The value, every node checked (THE evaluator: the reader's, at read and at an override re-read).
pub(crate) fn eval(n: &Node, look: &dyn Fn(&str, u32) -> Result<f64, Bad>) -> Result<f64, Bad> {
    match n {
        Node::Num(x, c) => finite(*x, *c),
        Node::Param(p, c) => look(p, *c),
        Node::Neg(x) => Ok(-eval(x, look)?),
        Node::Bin(op, a, b, c) => {
            let (x, y) = (eval(a, look)?, eval(b, look)?);
            let v = match op {
                BinOp::Add => x + y,
                BinOp::Sub => x - y,
                BinOp::Mul => x * y,
                BinOp::Div => {
                    if y == 0.0 {
                        return Err((*c, What::DivisionByZero));
                    }
                    x / y
                }
            };
            finite(v, *c)
        }
        Node::Call(f, xs, c) => {
            let mut v = [0.0f64; 2];
            for (o, x) in v.iter_mut().zip(xs) {
                *o = eval(x, look)?;
            }
            let dom = |ok: bool| if ok { Ok(()) } else { Err((*c, What::Domain(f.name()))) };
            let r = match f {
                Func::Sqrt => {
                    dom(v[0] >= 0.0)?;
                    libm::sqrt(v[0])
                }
                Func::Abs => libm::fabs(v[0]),
                Func::Min => libm::fmin(v[0], v[1]),
                Func::Max => libm::fmax(v[0], v[1]),
                Func::Sin => libm::sin(v[0]),
                Func::Cos => libm::cos(v[0]),
                Func::Tan => libm::tan(v[0]),
                Func::Asin => {
                    dom((-1.0..=1.0).contains(&v[0]))?;
                    libm::asin(v[0])
                }
                Func::Acos => {
                    dom((-1.0..=1.0).contains(&v[0]))?;
                    libm::acos(v[0])
                }
                Func::Atan2 => libm::atan2(v[0], v[1]),
                Func::Pi => PI,
                Func::Deg => v[0] * (PI / 180.0),
            };
            finite(r, *c)
        }
    }
}

/// The tree without its columns.
pub(crate) fn strip(n: Node) -> Expr {
    match n {
        Node::Num(x, _) => Expr::Num(x),
        Node::Param(p, _) => Expr::Param(p),
        Node::Neg(x) => Expr::Neg(Box::new(strip(*x))),
        Node::Bin(op, a, b, _) => Expr::Bin(op, Box::new(strip(*a)), Box::new(strip(*b))),
        Node::Call(f, xs, _) => Expr::Call(f, xs.into_iter().map(strip).collect()),
    }
}
