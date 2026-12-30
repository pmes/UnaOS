// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The PDF object model (ISO 32000-1 §7.3) and its parser.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

use crate::budget::{Meter, NODE_BYTES, cost};
use crate::lexer::{Lexer, Token, find, word_at};
use crate::source::{Far, File};
use crate::{Error, MAX_DEPTH};

/// An indirect reference `num gen R` (§7.3.10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Ref {
    pub num: u32,
    pub generation: u16,
}

/// A dictionary (§7.3.7): keys without their `/`, in file order. A repeated key keeps its last value.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Dict(pub Vec<(Vec<u8>, Object)>);

impl Dict {
    pub fn new() -> Self {
        Dict(Vec::new())
    }
    pub fn get(&self, key: &[u8]) -> Option<&Object> {
        self.0.iter().find(|(k, _)| k.as_slice() == key).map(|(_, v)| v)
    }
    pub fn insert(&mut self, key: Vec<u8>, value: Object) {
        match self.0.iter_mut().find(|(k, _)| *k == key) {
            Some(slot) => slot.1 = value,
            None => self.0.push((key, value)),
        }
    }
    /// A dictionary from its pairs in file order: a repeated key keeps its first place and its last value, as
    /// [`Dict::insert`] one by one does, without looking through every key for each.
    pub fn from_pairs(mut pairs: Vec<(Vec<u8>, Object)>) -> Dict {
        let mut by: Vec<usize> = (0..pairs.len()).collect();
        by.sort_by(|&a, &b| pairs[a].0.cmp(&pairs[b].0)); // stable: equal keys stay in file order
        let mut dead = alloc::vec![false; pairs.len()];
        let mut i = 0;
        while i < by.len() {
            let mut j = i + 1;
            while j < by.len() && pairs[by[j]].0 == pairs[by[i]].0 {
                dead[by[j]] = true;
                j += 1;
            }
            if j > i + 1 {
                pairs[by[i]].1 = core::mem::replace(&mut pairs[by[j - 1]].1, Object::Null);
            }
            i = j;
        }
        let mut at = 0;
        pairs.retain(|_| {
            at += 1;
            !dead[at - 1]
        });
        Dict(pairs)
    }
    pub fn contains(&self, key: &[u8]) -> bool {
        self.get(key).is_some()
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn iter(&self) -> impl Iterator<Item = (&[u8], &Object)> {
        self.0.iter().map(|(k, v)| (k.as_slice(), v))
    }
    /// The value at `key` when it is a direct name.
    pub fn name(&self, key: &[u8]) -> Option<&[u8]> {
        self.get(key).and_then(Object::as_name)
    }
    /// The value at `key` when it is a direct number, as an integer.
    pub fn int(&self, key: &[u8]) -> Option<i64> {
        self.get(key).and_then(Object::as_int)
    }
}

/// What an object is made of ([`Object::weight`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Weight {
    pub nodes: usize,
    pub bytes: usize,
    /// How many of the objects are strings: each is decrypted under a key of its own.
    pub strings: usize,
}

impl Weight {
    /// The bytes it holds.
    pub fn held(&self) -> usize {
        self.nodes * NODE_BYTES + self.bytes
    }
    /// The work of copying it.
    pub fn work(&self) -> u64 {
        self.nodes as u64 * cost::COPY + self.bytes as u64 / 8
    }
}

impl Dict {
    fn weigh(&self, w: &mut Weight) {
        for (k, v) in &self.0 {
            w.bytes += k.len();
            v.weigh(w);
        }
    }
    pub fn weight(&self) -> Weight {
        let mut w = Weight { nodes: 1, ..Weight::default() };
        self.weigh(&mut w);
        w
    }
}

/// A stream (§7.3.8): its dictionary and its bytes, still encoded (`filters::decode` undoes /Filter).
#[derive(Debug, Clone, PartialEq)]
pub struct Stream {
    pub dict: Dict,
    pub data: Vec<u8>,
    /// Where they are instead, `data` empty, in a document read by ranges ([`crate::source`]).
    pub far: Option<Rc<Far>>,
}

impl Stream {
    pub fn new(dict: Dict, data: Vec<u8>) -> Stream {
        Stream { dict, data, far: None }
    }
}

/// A PDF object.
#[derive(Debug, Clone, PartialEq)]
pub enum Object {
    Null,
    Bool(bool),
    Int(i64),
    Real(f64),
    String(Vec<u8>),
    Name(Vec<u8>),
    Array(Vec<Object>),
    Dict(Dict),
    Stream(Stream),
    Ref(Ref),
}

impl Object {
    /// An integer, or a real truncated toward zero.
    pub fn as_int(&self) -> Option<i64> {
        match self {
            Object::Int(i) => Some(*i),
            Object::Real(r) => Some(*r as i64),
            _ => None,
        }
    }
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Object::Int(i) => Some(*i as f64),
            Object::Real(r) => Some(*r),
            _ => None,
        }
    }
    pub fn as_name(&self) -> Option<&[u8]> {
        match self {
            Object::Name(n) => Some(n),
            _ => None,
        }
    }
    pub fn as_str(&self) -> Option<&[u8]> {
        match self {
            Object::String(s) => Some(s),
            _ => None,
        }
    }
    /// A dictionary, or a stream's dictionary.
    pub fn as_dict(&self) -> Option<&Dict> {
        match self {
            Object::Dict(d) => Some(d),
            Object::Stream(s) => Some(&s.dict),
            _ => None,
        }
    }
    pub fn as_array(&self) -> Option<&[Object]> {
        match self {
            Object::Array(a) => Some(a),
            _ => None,
        }
    }
    pub fn as_ref(&self) -> Option<Ref> {
        match self {
            Object::Ref(r) => Some(*r),
            _ => None,
        }
    }
    pub fn as_stream(&self) -> Option<&Stream> {
        match self {
            Object::Stream(s) => Some(s),
            _ => None,
        }
    }
    pub fn is_null(&self) -> bool {
        matches!(self, Object::Null)
    }

    /// Its objects and the bytes of its strings, names, keys and stream: what a copy of it costs. Parsed objects nest
    /// to [`MAX_DEPTH`] at most.
    pub fn weight(&self) -> Weight {
        let mut w = Weight::default();
        self.weigh(&mut w);
        w
    }

    fn weigh(&self, w: &mut Weight) {
        w.nodes += 1;
        match self {
            Object::String(b) => {
                w.strings += 1;
                w.bytes += b.len();
            }
            Object::Name(b) => w.bytes += b.len(),
            Object::Array(a) => a.iter().for_each(|o| o.weigh(w)),
            Object::Dict(d) => d.weigh(w),
            Object::Stream(s) => {
                w.bytes += s.data.len();
                s.dict.weigh(w);
            }
            _ => {}
        }
    }
}

/// Parse one direct object at the lexer's position (no `stream` body: that needs the indirect wrapper).
pub fn parse_object(lx: &mut Lexer<'_>, depth: usize) -> Result<Object, Error> {
    let start = lx.pos;
    let tok = lx.next().ok_or(Error::Syntax("end of data where an object was expected", start))?;
    parse_from(tok, lx, depth)
}

/// Parse one direct object whose first token has already been read.
pub fn parse_from(tok: Token<'_>, lx: &mut Lexer<'_>, depth: usize) -> Result<Object, Error> {
    if depth > MAX_DEPTH {
        return Err(Error::Depth);
    }
    match tok {
        Token::Int(n) => {
            // `num gen R`: two more tokens of lookahead.
            if (0..=u32::MAX as i64).contains(&n) {
                let mut look = lx.clone();
                if let Some(Token::Int(g)) = look.next() {
                    if (0..=u16::MAX as i64).contains(&g) {
                        if let Some(Token::Keyword(b"R")) = look.next() {
                            *lx = look;
                            return Ok(Object::Ref(Ref { num: n as u32, generation: g as u16 }));
                        }
                    }
                }
                lx.ended |= look.ended;
            }
            Ok(Object::Int(n))
        }
        Token::Real(r) => Ok(Object::Real(r)),
        Token::Str(s) => {
            if !lx.node(s.len()) {
                return Err(Error::TooLarge);
            }
            Ok(Object::String(s))
        }
        Token::Name(n) => {
            if !lx.node(n.len()) {
                return Err(Error::TooLarge);
            }
            Ok(Object::Name(n))
        }
        Token::ArrayOpen => {
            if !lx.level() {
                return Err(Error::Depth);
            }
            let mut items = Vec::new();
            loop {
                match lx.next() {
                    None | Some(Token::ArrayClose) => break,
                    Some(t) => {
                        if !lx.node(0) || !lx.slot(&mut items) {
                            return Err(Error::TooLarge);
                        }
                        items.push(parse_from(t, lx, depth + 1)?)
                    }
                }
            }
            Ok(Object::Array(items))
        }
        Token::DictOpen => {
            if !lx.level() {
                return Err(Error::Depth);
            }
            let mut d = Dict::new();
            loop {
                match lx.next() {
                    None | Some(Token::DictClose) => break,
                    Some(Token::Name(k)) => {
                        if !lx.node(k.len()) || !lx.slot(&mut d.0) {
                            return Err(Error::TooLarge);
                        }
                        match lx.next() {
                            None => break,
                            Some(Token::DictClose) => {
                                d.0.push((k, Object::Null));
                                break;
                            }
                            Some(t) => {
                                let v = parse_from(t, lx, depth + 1)?;
                                d.0.push((k, v));
                            }
                        }
                    }
                    // A value with no key: skipped, as other readers do.
                    Some(_) => continue,
                }
            }
            if lx.meter().is_some_and(|m| !m.spend_n(d.len(), cost::NODE)) {
                return Err(Error::TooLarge);
            }
            Ok(Object::Dict(Dict::from_pairs(d.0)))
        }
        Token::Keyword(k) => match k {
            b"true" => Ok(Object::Bool(true)),
            b"false" => Ok(Object::Bool(false)),
            b"null" => Ok(Object::Null),
            _ => Err(Error::Syntax("unexpected keyword", lx.pos)),
        },
        Token::ArrayClose | Token::DictClose => Err(Error::Syntax("unbalanced close", lx.pos)),
    }
}

/// Parse the indirect object `num gen obj ... endobj` at `pos`. A dictionary followed by `stream` becomes a
/// [`Stream`]: its length is /Length when that is right (`len_of` resolves an indirect /Length), else the bytes up to
/// `endstream`.
pub fn parse_indirect(
    buf: &[u8],
    pos: usize,
    len_of: &mut dyn FnMut(Ref) -> Option<i64>,
) -> Result<(Ref, Object), Error> {
    parse_indirect_at(Lexer::at(buf, pos), len_of)
}

/// [`parse_indirect`], paid for by `m`: the tokens, the search for a missing `endstream`, the copy of the stream.
pub fn parse_indirect_in(
    buf: &[u8],
    pos: usize,
    len_of: &mut dyn FnMut(Ref) -> Option<i64>,
    m: &Meter,
) -> Result<(Ref, Object), Error> {
    let r = parse_indirect_at(Lexer::metered(buf, pos, m), len_of);
    // An object cut short where the work ran out is not the file's object.
    if m.spent() { Err(Error::TooLarge) } else { r }
}

/// What stands at an object's place: the object, or the dictionary of a stream and where its bytes begin.
enum Head {
    Object(Object),
    Stream(Dict, usize),
}

/// `num gen obj` and what follows it, up to a stream's first byte.
fn head(lx: &mut Lexer<'_>) -> Result<(Ref, Head), Error> {
    let (buf, pos) = (lx.buf, lx.pos);
    let num = match lx.next() {
        Some(Token::Int(n)) if (0..=u32::MAX as i64).contains(&n) => n as u32,
        _ => return Err(Error::Syntax("object number expected", pos)),
    };
    let generation = match lx.next() {
        Some(Token::Int(g)) if (0..=u16::MAX as i64).contains(&g) => g as u16,
        _ => return Err(Error::Syntax("generation number expected", pos)),
    };
    match lx.next() {
        Some(Token::Keyword(b"obj")) => {}
        _ => return Err(Error::Syntax("`obj` expected", pos)),
    }
    let r = Ref { num, generation };
    let at = lx.pos;
    let tok = match lx.next() {
        None => return Err(Error::Syntax("end of data inside an object", at)),
        Some(Token::Keyword(b"endobj")) => return Ok((r, Head::Object(Object::Null))),
        Some(t) => t,
    };
    let obj = parse_from(tok, lx, 0)?;
    let Object::Dict(dict) = obj else { return Ok((r, Head::Object(obj))) };
    let mut look = lx.clone();
    let stream = look.next() == Some(Token::Keyword(b"stream"));
    lx.ended |= look.ended;
    if !stream {
        return Ok((r, Head::Object(Object::Dict(dict))));
    }
    // §7.3.8.1: `stream` is followed by CR LF or LF (a bare CR is tolerated).
    let mut start = look.pos;
    if buf.get(start) == Some(&b'\r') {
        start += 1;
    }
    lx.ended |= start >= buf.len();
    if buf.get(start) == Some(&b'\n') {
        start += 1;
    }
    Ok((r, Head::Stream(dict, start)))
}

fn declared(dict: &Dict, len_of: &mut dyn FnMut(Ref) -> Option<i64>) -> Option<i64> {
    match dict.get(b"Length") {
        Some(Object::Ref(lr)) => len_of(*lr),
        Some(o) => o.as_int(),
        None => None,
    }
}

/// [`parse_indirect_in`] of an object in `file`: a stream's bytes stay there ([`Stream::far`]) unless the whole file is in memory.
/// Also where the object ends, as far as it was read.
pub fn parse_indirect_file(file: &Rc<File>, pos: usize, len_of: &mut dyn FnMut(Ref) -> Option<i64>, m: &Meter) -> Result<(Ref, Object, usize), Error> {
    if let Some(b) = file.whole() {
        let (r, o) = parse_indirect_in(b, pos, len_of, m)?;
        return Ok((r, o, pos));
    }
    let (r, h, end) = file.widening(pos, m, |w| {
        let mut lx = Lexer::metered(w.buf, pos - w.base, m);
        let h = head(&mut lx);
        if m.spent() {
            return Err(Error::TooLarge);
        }
        // What ran into the end of the window says nothing.
        if lx.ended && !w.end {
            return Ok(None);
        }
        h.map(|(r, h)| Some((r, h, w.base + lx.pos)))
    })?;
    let (dict, start) = match h {
        Head::Object(o) => return Ok((r, o, end)),
        Head::Stream(d, start) => (d, pos + start),
    };
    let said = declared(&dict, len_of).and_then(|n| usize::try_from(n).ok()).filter(|&n| n <= file.len().saturating_sub(start));
    let end = match said {
        Some(n) if file.word_at(start + n, b"endstream", m)? => start + n,
        _ => {
            let mut e = file.find(&[b"endstream"], start, m)?.map_or(file.len(), |(p, _)| p);
            // The end-of-line before `endstream` is not data.
            let from = e.saturating_sub(2).max(start);
            let mut b = [0u8; 2];
            let n = file.read(from, &mut b[..e - from], m)?;
            let mut eol = &b[..n];
            for c in [b'\n', b'\r'] {
                if let Some(rest) = eol.strip_suffix(&[c]) {
                    eol = rest;
                    e -= 1;
                }
            }
            e
        }
    };
    Ok((r, Object::Stream(Stream { dict, data: Vec::new(), far: Some(Rc::new(Far { file: file.clone(), at: start, len: end - start, key: None })) }), end))
}

fn parse_indirect_at(mut lx: Lexer<'_>, len_of: &mut dyn FnMut(Ref) -> Option<i64>) -> Result<(Ref, Object), Error> {
    let (buf, meter) = (lx.buf, lx.meter());
    let (r, dict, start) = match head(&mut lx)? {
        (r, Head::Object(o)) => return Ok((r, o)),
        (r, Head::Stream(d, start)) => (r, d, start),
    };
    let declared = declared(&dict, len_of);
    let mut end = None;
    if let Some(len) = declared {
        if len >= 0 && (len as u64) <= (buf.len() - start) as u64 {
            let e = start + len as usize;
            end = word_at(buf, e, b"endstream").map(|_| e);
        }
    }
    let end = match end {
        Some(e) => e,
        None => {
            let mut e = find(buf, b"endstream", start).unwrap_or(buf.len());
            if meter.is_some_and(|m| !m.spend_n(e - start, cost::FIND)) {
                return Err(Error::TooLarge);
            }
            // The end-of-line before `endstream` is not data.
            if e > start && buf[e - 1] == b'\n' {
                e -= 1;
            }
            if e > start && buf[e - 1] == b'\r' {
                e -= 1;
            }
            e
        }
    };
    let mut data = Vec::new();
    let paid = meter.is_none_or(|m| m.room(end - start) && m.spend((end - start) as u64 / 8));
    if !paid || data.try_reserve_exact(end - start).is_err() {
        return Err(Error::TooLarge);
    }
    data.extend_from_slice(&buf[start..end]);
    Ok((r, Object::Stream(Stream::new(dict, data))))
}

/// PDFDocEncoding (§D.2) bytes 0x18..=0x1F.
const PDFDOC_18: [u16; 8] = [0x02D8, 0x02C7, 0x02C6, 0x02D9, 0x02DD, 0x02DB, 0x02DA, 0x02DC];
/// PDFDocEncoding bytes 0x80..=0xA0 (0x9F is undefined).
const PDFDOC_80: [u16; 33] = [
    0x2022, 0x2020, 0x2021, 0x2026, 0x2014, 0x2013, 0x0192, 0x2044, 0x2039, 0x203A, 0x2212, 0x2030, 0x201E, 0x201C,
    0x201D, 0x2018, 0x2019, 0x201A, 0x2122, 0xFB01, 0xFB02, 0x0141, 0x0152, 0x0160, 0x0178, 0x017D, 0x0131, 0x0142,
    0x0153, 0x0161, 0x017E, 0xFFFD, 0x20AC,
];

/// A text string (§7.9.2.2) as Rust text: UTF-16BE after a `FE FF` byte-order mark (surrogate pairs joined, a lone
/// surrogate becomes U+FFFD), UTF-8 after `EF BB BF` (PDF 2.0), else PDFDocEncoding.
pub fn text_string(b: &[u8]) -> String {
    if b.len() >= 2 && b[0] == 0xFE && b[1] == 0xFF {
        let units = b[2..].chunks(2).map(|c| (c[0] as u16) << 8 | *c.get(1).unwrap_or(&0) as u16);
        return core::char::decode_utf16(units).map(|r| r.unwrap_or('\u{FFFD}')).collect();
    }
    if b.len() >= 3 && b[..3] == [0xEF, 0xBB, 0xBF] {
        return String::from_utf8_lossy(&b[3..]).into_owned();
    }
    b.iter()
        .map(|&c| {
            let u = match c {
                0x18..=0x1F => PDFDOC_18[(c - 0x18) as usize] as u32,
                0x80..=0xA0 => PDFDOC_80[(c - 0x80) as usize] as u32,
                0x7F | 0xAD => 0xFFFD,
                _ => c as u32,
            };
            char::from_u32(u).unwrap_or('\u{FFFD}')
        })
        .collect()
}
