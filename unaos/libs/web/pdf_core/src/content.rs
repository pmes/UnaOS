// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The content-stream tokenizer (ISO 32000-1 §7.8.2): a sequence of operands followed by an operator. It
//! interprets nothing — PDF2 does. Inline images (§8.9.7, `BI` key/value pairs `ID` data `EI`) become one
//! [`Op`] whose operator is `BI` and whose operands are the image dictionary and the raw data.
//! A malformed token is skipped: a viewer draws what it can.

use alloc::vec::Vec;

use crate::budget::{Meter, cost};
use crate::lexer::{Lexer, Token, find, is_white};
use crate::object::{Dict, Object, parse_from};

/// One operator and its operands.
#[derive(Debug, Clone, PartialEq)]
pub struct Op {
    pub operands: Vec<Object>,
    pub operator: Vec<u8>,
}

/// Tokenize a content stream.
pub fn ops(data: &[u8]) -> Vec<Op> {
    each(data).collect()
}

/// The operators of a content stream one at a time: nothing but the one being read is held.
pub fn each(data: &[u8]) -> Ops<'_> {
    Ops { lx: Lexer::new(data), m: None }
}

/// [`each`], its tokens and operands paid for by `m`; the stream ends where the work does.
pub fn each_in<'a>(data: &'a [u8], m: &'a Meter) -> Ops<'a> {
    Ops { lx: Lexer::metered(data, 0, m), m: Some(m) }
}

/// See [`each`].
pub struct Ops<'a> {
    lx: Lexer<'a>,
    m: Option<&'a Meter>,
}

impl Iterator for Ops<'_> {
    type Item = Op;
    fn next(&mut self) -> Option<Op> {
        let mut operands = Vec::new();
        // The bytes counted are those of this operator's operands.
        self.lx = match self.m {
            Some(m) => Lexer::metered(self.lx.buf, self.lx.pos, m),
            None => Lexer::at(self.lx.buf, self.lx.pos),
        };
        let lx = &mut self.lx;
        while let Some(tok) = lx.next() {
            match tok {
                Token::Keyword(b"BI") => {
                    operands.clear();
                    if let Some(op) = inline_image(lx) {
                        return Some(op);
                    }
                }
                Token::Keyword(k) if !matches!(k, b"true" | b"false" | b"null") => {
                    return Some(Op { operands, operator: k.to_vec() });
                }
                t => {
                    if let Ok(o) = parse_from(t, lx, 0) {
                        // Operands no operator takes: past the memory there is, they are dropped.
                        if lx.node(0) && lx.slot(&mut operands) {
                            operands.push(o);
                        }
                    }
                }
            }
        }
        None
    }
}

/// After `BI`: the dictionary up to `ID`, one white-space byte, the data, `EI`.
fn inline_image(lx: &mut Lexer<'_>) -> Option<Op> {
    let mut pairs = Vec::new();
    loop {
        match lx.next()? {
            Token::Keyword(b"ID") => break,
            Token::Name(k) => {
                let t = lx.next()?;
                if let Ok(v) = parse_from(t, lx, 1) {
                    if !lx.node(k.len()) || !lx.slot(&mut pairs) {
                        return None;
                    }
                    pairs.push((k, v));
                }
            }
            _ => {}
        }
    }
    let dict = Dict::from_pairs(pairs);
    let buf = lx.buf;
    let start = (lx.pos + 1).min(buf.len());
    // A declared length (/L, /Length) is used when `EI` follows it.
    let declared = dict.get(b"L").or_else(|| dict.get(b"Length")).and_then(Object::as_int);
    if let Some(len) = declared {
        if len >= 0 && (len as u64) <= (buf.len() - start) as u64 {
            let end = start + len as usize;
            let mut after = Lexer::at(buf, end);
            if after.next() == Some(Token::Keyword(b"EI")) {
                lx.pos = after.pos;
                return image_op(lx, dict, &buf[start..end]);
            }
        }
    }
    // Else: the first `EI` with white space before and after it (or the end of the data), followed by bytes that
    // look like content (ASCII), not more image data.
    let mut from = start;
    while let Some(p) = find(buf, b"EI", from) {
        if !paid(lx, p + 1 - from) {
            return None;
        }
        from = p + 1;
        let before = p > start && is_white(buf[p - 1]);
        let after = buf.get(p + 2).is_none_or(|&b| is_white(b));
        if !(before && after) {
            continue;
        }
        let tail = &buf[(p + 2).min(buf.len())..(p + 10).min(buf.len())];
        if tail.iter().any(|&b| !(b.is_ascii_graphic() || is_white(b))) {
            continue;
        }
        lx.pos = p + 2;
        return image_op(lx, dict, &buf[start..p - 1]);
    }
    if !paid(lx, buf.len() - from) {
        return None;
    }
    lx.pos = buf.len();
    image_op(lx, dict, &buf[start..])
}

fn paid(lx: &Lexer<'_>, n: usize) -> bool {
    lx.meter().is_none_or(|m| m.spend_n(n, cost::FIND))
}

fn image_op(lx: &mut Lexer<'_>, dict: Dict, data: &[u8]) -> Option<Op> {
    if !lx.node(data.len()) || !paid(lx, data.len() / 16) {
        return None;
    }
    Some(Op { operands: alloc::vec![Object::Dict(dict), Object::String(data.to_vec())], operator: b"BI".to_vec() })
}
