// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The cross-reference: where each object lives (ISO 32000-1 §7.5.4 tables, §7.5.8 streams, §7.5.6 incremental
//! updates) and the reconstruction scan for files whose xref is broken.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::rc::Rc;
use alloc::vec::Vec;

use crate::budget::{ENTRY_BYTES, Meter, cost};
use crate::filters;
use crate::lexer::{Lexer, Token, find, is_delim, is_white, rfind};
use crate::object::{Dict, Object, parse_indirect_file, parse_indirect_in, parse_object};
use crate::source::{Bytes, File, Held};
use crate::{Error, MAX_OBJECTS};

/// Where one object lives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum XrefEntry {
    /// Free (or deleted by an update): resolves to null.
    Free,
    /// An indirect object at a byte offset.
    InFile { offset: usize, generation: u16 },
    /// Object `idx` of the object stream `stm` (§7.5.7).
    InStream { stm: u32, idx: u32 },
}

/// How the cross-reference was obtained.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum XrefKind {
    /// The newest section is a classic `xref` table.
    Table,
    /// The newest section is an xref stream.
    Stream,
    /// The xref was broken and the file was scanned for objects.
    Rebuilt,
}

impl XrefKind {
    pub fn as_str(self) -> &'static str {
        match self {
            XrefKind::Table => "table",
            XrefKind::Stream => "stream",
            XrefKind::Rebuilt => "rebuilt",
        }
    }
}

/// A loaded cross-reference: every section merged, newest first.
#[derive(Debug, Clone)]
pub struct Loaded {
    pub entries: BTreeMap<u32, XrefEntry>,
    pub trailer: Dict,
    pub kind: XrefKind,
    /// There was no room for all of it: an object that is not in `entries` may be in the file.
    pub short: bool,
}

/// The offset after the last `startxref` in the file's last 1024 bytes.
pub fn find_startxref(buf: &[u8]) -> Option<usize> {
    startxref(&buf[buf.len().saturating_sub(1024)..], buf.len())
}

/// [`find_startxref`] in `tail`, the last bytes of a file of `len`.
fn startxref(tail: &[u8], len: usize) -> Option<usize> {
    let at = rfind(tail, b"startxref")?;
    match Lexer::at(tail, at + 9).next() {
        Some(Token::Int(n)) if n >= 0 && (n as u64) < len as u64 => Some(n as usize),
        _ => None,
    }
}

/// The most sections one /Prev chain may hold.
const MAX_SECTIONS: usize = 4096;

/// There is room for the entries of a map of `len` beside `beside` others: three quarters of the reading memory at most, so
/// that there is some to read what they name.
pub(crate) fn entries_fit(m: &Meter, len: usize, beside: usize) -> bool {
    let n = (len + beside).saturating_mul(ENTRY_BYTES);
    n <= m.budget.mem / 4 * 3 && m.room(n)
}

/// Load the cross-reference from `startxref`, following /Prev and /XRefStm. A section already present in the
/// merged map keeps its newer entry. A broken newest section is an error (the caller reconstructs); a broken older
/// section ends the chain.
///
/// Paid for by `m`; no xref stream decodes to more than `most` bytes.
pub fn load_in<'a>(from: impl Into<Bytes<'a>>, m: &Meter, most: usize) -> Result<Loaded, Error> {
    let src = from.into();
    let len = src.len();
    let mut tail = Vec::new();
    let start = {
        let from = len.saturating_sub(1024);
        let w = src.window(from, 1024, &mut tail, m)?;
        startxref(&w.buf[w.buf.len().saturating_sub(1024)..], len)
    };
    let start = start.ok_or(Error::Syntax("no startxref", len))?;
    let mut entries = BTreeMap::new();
    let mut trailer = Dict::new();
    let mut kind = XrefKind::Table;
    let mut visited = BTreeSet::new();
    let mut next = Some(start);
    let mut first = true;
    let mut short = false;
    while let Some(off) = next {
        if !visited.insert(off) || visited.len() > MAX_SECTIONS {
            break;
        }
        let (mut map, tr, is_stream, cut) = match section(src, off, m, most, entries.len()) {
            Ok(s) => s,
            Err(e) if first || m.spent() => return Err(e),
            Err(_) => break,
        };
        short |= cut;
        // §7.5.8.4 hybrid file: the hidden xref stream supplies what the table leaves free.
        if let Some(x) = tr.int(b"XRefStm") {
            if x >= 0 && visited.insert(x as usize) {
                if let Ok((hidden, _, _, cut)) = section(src, x as usize, m, most, entries.len() + map.len()) {
                    short |= cut;
                    for (num, e) in hidden {
                        match map.get(&num) {
                            None | Some(XrefEntry::Free) => {
                                map.insert(num, e);
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
        let paid = m.spend_n(map.len(), cost::NODE) && m.spend_n(tr.len() * (trailer.len() + 1), cost::KEY);
        for (num, e) in map {
            entries.entry(num).or_insert(e);
        }
        if !paid || entries.len() > MAX_OBJECTS {
            return Err(Error::TooLarge);
        }
        if first {
            kind = if is_stream { XrefKind::Stream } else { XrefKind::Table };
        }
        // The newest trailer wins; older ones fill in keys it lacks.
        for (k, v) in tr.iter() {
            if !trailer.contains(k) && k != b"Prev" && k != b"XRefStm" {
                trailer.insert(k.to_vec(), v.clone());
            }
        }
        next = tr.int(b"Prev").filter(|&p| p >= 0 && (p as u64) < len as u64).map(|p| p as usize);
        first = false;
    }
    Ok(Loaded { entries, trailer, kind, short })
}

/// Its entries, its dictionary, whether it is a stream, and whether there was no room for some of its entries.
type Section = (BTreeMap<u32, XrefEntry>, Dict, bool, bool);

/// One section at `off`: a classic table and its trailer, or an xref stream and its dictionary.
fn section(src: Bytes<'_>, off: usize, m: &Meter, most: usize, beside: usize) -> Result<Section, Error> {
    if off >= src.len() {
        return Err(Error::Syntax("xref offset past the end", off));
    }
    let (at, is_table) = src.widening(off, m, |w| {
        let mut lx = Lexer::metered(w.buf, off - w.base, m);
        lx.skip_ws();
        if !m.spend_n(lx.pos - (off - w.base), cost::BYTE) {
            return Err(Error::TooLarge);
        }
        let rest = &w.buf[lx.pos..];
        Ok((w.end || rest.len() >= 4).then(|| (w.base + lx.pos, rest.starts_with(b"xref"))))
    })?;
    if is_table {
        let (map, tr, short) = table(src, at + 4, m, beside)?;
        return Ok((map, tr, false, short));
    }
    let obj = match src {
        Bytes::Here(b) => parse_indirect_in(b, at, &mut |_| None, m)?.1,
        Bytes::File(f) => parse_indirect_file(f, at, &mut |_| None, m)?.1,
    };
    let Object::Stream(s) = obj else { return Err(Error::Syntax("startxref names neither xref nor a stream", off)) };
    if s.dict.name(b"Type") != Some(&b"XRef"[..]) {
        return Err(Error::Syntax("xref stream without /Type /XRef", off));
    }
    let (map, short) = stream_entries(&s, m, most, beside)?;
    Ok((map, s.dict, true, short))
}

/// §7.5.4: subsections `start count`, then `count` entries `offset gen n|f`. Read as tokens, so 19- and 21-byte
/// rows (a wrong end-of-line) read like 20-byte ones.
///
/// A table of a hundred thousand rows is two megabytes: it is read through one window after another.
fn table(src: Bytes<'_>, at: usize, m: &Meter, beside: usize) -> Result<(BTreeMap<u32, XrefEntry>, Dict, bool), Error> {
    let mut map = BTreeMap::new();
    let mut short = false;
    // Of the subsection being read: its first number, its rows, and how many of them were read.
    let (mut start, mut count, mut i) = (0i64, 0i64, 0i64);
    let (mut at, mut wide) = (at, crate::source::PIECE);
    let mut buf = Vec::new();
    let trailer = 'windows: loop {
        let w = src.window(at, wide, &mut buf, m)?;
        let _held = Held::new(m, if w.base == 0 && w.end { 0 } else { w.buf.len() })?;
        let mut lx = Lexer::metered(w.buf, at - w.base, m);
        loop {
            let row = lx.pos;
            let cut = |lx: &Lexer<'_>| lx.ended && !w.end;
            if i == count {
                let head = (lx.next(), lx.peek());
                if m.spent() {
                    return Err(Error::TooLarge);
                }
                match head {
                    (Some(Token::Keyword(b"trailer")), _) if !cut(&lx) => break 'windows w.base + lx.pos,
                    (Some(Token::Int(first)), n) if !cut(&lx) => {
                        let mut look = lx.clone();
                        look.next();
                        if !cut(&look) {
                            let Some(Token::Int(c @ 0..)) = n else { return Err(Error::Syntax("xref subsection count", w.base + row)) };
                            if first < 0 || c as usize > MAX_OBJECTS {
                                return Err(Error::TooLarge);
                            }
                            lx = look;
                            (start, count, i) = (first, c, 0);
                            continue;
                        }
                    }
                    _ if !cut(&lx) => return Err(Error::Syntax("xref table", w.base + row)),
                    _ => {}
                }
            } else {
                if i % 256 == 0 {
                    if !m.spend(cost::RESOLVE) {
                        return Err(Error::TooLarge);
                    }
                    // The rest is read past: the trailer is behind it.
                    short |= !entries_fit(m, map.len() + 256, beside);
                }
                let r = (lx.next(), lx.next(), lx.next());
                if !cut(&lx) {
                    let (Some(Token::Int(o)), Some(Token::Int(g)), Some(Token::Keyword(k))) = r else {
                        return Err(Error::Syntax("xref row", w.base + row));
                    };
                    let e = match k {
                        b"n" if o > 0 => XrefEntry::InFile { offset: o as usize, generation: g.clamp(0, 65535) as u16 },
                        b"n" | b"f" => XrefEntry::Free,
                        _ => return Err(Error::Syntax("xref row type", w.base + row)),
                    };
                    let num = start.saturating_add(i);
                    if num <= u32::MAX as i64 && !short {
                        map.entry(num as u32).or_insert(e);
                    }
                    i += 1;
                    continue;
                }
                if m.spent() {
                    return Err(Error::TooLarge);
                }
            }
            // This row runs past the window: the next one begins with it, a wider one if this one did.
            if row + w.base == at {
                if wide >= m.budget.mem / 3 {
                    return Err(Error::TooLarge);
                }
                wide = wide.saturating_mul(4);
            }
            at = w.base + row;
            break;
        }
    };
    let tr = src.widening(trailer, m, |w| {
        let mut lx = Lexer::metered(w.buf, trailer - w.base, m);
        let o = parse_object(&mut lx, 0);
        if lx.ended && !w.end && !m.spent() { Ok(None) } else { o.map(|o| Some((o, w.base + lx.pos))) }
    })?;
    let (Object::Dict(tr), _) = tr else { return Err(Error::Syntax("trailer is not a dictionary", tr.1)) };
    Ok((map, tr, short))
}

/// §7.5.8.2-3: the rows of an xref stream (/W field widths, /Index subsections).
fn stream_entries(s: &crate::object::Stream, m: &Meter, most: usize, beside: usize) -> Result<(BTreeMap<u32, XrefEntry>, bool), Error> {
    let data = filters::decode_in(s, &|o| o.clone(), most, m)?.data;
    // Its bytes are held while the entries are made from them.
    let beside = beside + data.len() / ENTRY_BYTES;
    let w: Vec<usize> = s
        .dict
        .get(b"W")
        .and_then(Object::as_array)
        .map(|a| a.iter().map(|o| o.as_int().unwrap_or(-1)).filter(|&v| (0..=8).contains(&v)).map(|v| v as usize).collect())
        .unwrap_or_default();
    if w.len() != 3 || w.iter().sum::<usize>() == 0 {
        return Err(Error::Syntax("xref stream /W", 0));
    }
    let size = s.dict.int(b"Size").unwrap_or(0).max(0);
    let index: Vec<i64> = match s.dict.get(b"Index").and_then(Object::as_array) {
        Some(a) => a.iter().filter_map(Object::as_int).collect(),
        None => alloc::vec![0, size],
    };
    let width = w[0] + w[1] + w[2];
    let field = |row: &[u8], from: usize, n: usize| row[from..from + n].iter().fold(0u64, |acc, &b| acc << 8 | b as u64);
    let mut map = BTreeMap::new();
    let mut pos = 0usize;
    for pair in index.chunks(2) {
        let (start, count) = (pair[0], *pair.get(1).unwrap_or(&0));
        if start < 0 || count < 0 || count as usize > MAX_OBJECTS {
            return Err(Error::TooLarge);
        }
        for i in 0..count {
            if pos + width > data.len() {
                return Ok((map, false));
            }
            if i % 64 == 0 {
                if !m.spend(64 * cost::NODE + cost::RESOLVE) {
                    return Err(Error::TooLarge);
                }
                if !entries_fit(m, map.len() + 64, beside) {
                    return Ok((map, true));
                }
            }
            let row = &data[pos..pos + width];
            pos += width;
            let t = if w[0] == 0 { 1 } else { field(row, 0, w[0]) };
            let f2 = field(row, w[0], w[1]);
            let f3 = field(row, w[0] + w[1], w[2]);
            let num = start.saturating_add(i);
            if num > u32::MAX as i64 {
                break;
            }
            let e = match t {
                0 => XrefEntry::Free,
                1 => XrefEntry::InFile { offset: f2 as usize, generation: f3.min(65535) as u16 },
                2 => XrefEntry::InStream { stm: f2.min(u32::MAX as u64) as u32, idx: f3.min(u32::MAX as u64) as u32 },
                // §7.5.8.3: an unknown type is a reference to the null object.
                _ => continue,
            };
            map.entry(num as u32).or_insert(e);
        }
    }
    Ok((map, false))
}

/// How many times over the file's length its `trailer` dictionaries may be read. Each word is read on from where it
/// stands, so in a file of nothing but unclosed trailers every one of them runs to the end.
const TRAILER_PASSES: usize = 8;

/// The object and generation numbers before the word at `p`, and where they begin.
fn numbers(buf: &[u8], p: usize) -> Option<(usize, u32, u16)> {
    // White space is walked back over from this word to the one before it, never past that.
    let mut j = p;
    while j > 0 && is_white(buf[j - 1]) {
        j -= 1;
    }
    let ge = j;
    while j > 0 && buf[j - 1].is_ascii_digit() {
        j -= 1;
    }
    let gs = j;
    let mut k = j;
    while k > 0 && is_white(buf[k - 1]) {
        k -= 1;
    }
    let ne = k;
    while k > 0 && buf[k - 1].is_ascii_digit() {
        k -= 1;
    }
    let ns = k;
    if gs == ge || ne == gs || ns == ne || ge - gs > 5 || ne - ns > 10 {
        return None;
    }
    if ns > 0 && !(is_white(buf[ns - 1]) || is_delim(buf[ns - 1])) {
        return None;
    }
    let num = buf[ns..ne].iter().fold(0u64, |a, &d| a * 10 + (d - b'0') as u64);
    let generation = buf[gs..ge].iter().fold(0u64, |a, &d| a * 10 + (d - b'0') as u64);
    if num > u32::MAX as u64 || generation > 65535 {
        return None;
    }
    Some((ns, num as u32, generation as u16))
}

/// [`reconstruct_in`] of a file that is not in memory: once from its beginning to its end, for objects and trailers together. What
/// stands between an object's first word and the end of its stream is not looked through for others.
pub(crate) fn reconstruct_file(f: &Rc<File>, m: &Meter) -> (BTreeMap<u32, XrefEntry>, Dict, bool) {
    let mut entries = BTreeMap::new();
    let mut trailer = Dict::new();
    let r = scan(f, m, &mut entries, &mut trailer);
    trailer.0.retain(|(k, _)| k.as_slice() != b"Prev" && k.as_slice() != b"XRefStm");
    (entries, trailer, r.is_err())
}

fn scan(f: &Rc<File>, m: &Meter, entries: &mut BTreeMap<u32, XrefEntry>, trailer: &mut Dict) -> Result<(), Error> {
    let mut i = 0;
    while let Some((p, word)) = f.find(&[b"obj", b"trailer"], i, m)? {
        if word == 1 {
            i = p + 7;
            let d = f.widening(i, m, |w| {
                let mut lx = Lexer::metered(w.buf, i - w.base, m);
                let o = parse_object(&mut lx, 0);
                if lx.ended && !w.end && !m.spent() { Ok(None) } else { Ok(Some((o, w.base + lx.pos))) }
            });
            if m.spent() {
                return Err(Error::TooLarge);
            }
            if let Ok((Ok(Object::Dict(d)), end)) = d {
                i = end;
                if !m.spend_n(d.len() * (trailer.len() + 1), cost::KEY) {
                    return Err(Error::TooLarge);
                }
                d.0.into_iter().for_each(|(k, v)| trailer.insert(k, v));
            }
            continue;
        }
        i = p + 3;
        if p == 0 || !f.ends_word(i, m)? {
            continue;
        }
        // The two numbers before it: sixteen digits, and white space.
        let from = p.saturating_sub(BEFORE);
        let mut b = [0u8; BEFORE];
        let n = f.read(from, &mut b[..p - from], m)?;
        if !b[..n].last().is_some_and(|&c| is_white(c)) {
            continue;
        }
        let Some((at, num, generation)) = numbers(&b[..n], n).filter(|&(at, ..)| at > 0 || from == 0) else { continue };
        entries.insert(num, XrefEntry::InFile { offset: from + at, generation });
        if entries.len() > MAX_OBJECTS || !m.spend(cost::RESOLVE) || !entries_fit(m, entries.len() + 1, 0) {
            return Err(Error::TooLarge);
        }
        match parse_indirect_file(f, from + at, &mut |_| None, m) {
            Ok((_, Object::Stream(_), end)) => i = end.max(i),
            Err(e) if m.spent() || e == Error::Read => return Err(e),
            _ => {}
        }
    }
    Ok(())
}

/// How far before `obj` its numbers are looked for.
const BEFORE: usize = 96;

/// The file read from end to end for its objects and its trailers, paid for by `m`: where that runs out, what was found so far,
/// and `true`.
pub fn reconstruct_in(buf: &[u8], m: &Meter) -> (BTreeMap<u32, XrefEntry>, Dict, bool) {
    let mut entries = BTreeMap::new();
    let mut short = false;
    let mut i = 0;
    while let Some(p) = find(buf, b"obj", i) {
        if !m.spend_n(p + 3 - i, cost::FIND) {
            short = true;
            break;
        }
        i = p + 3;
        let after_ok = buf.get(p + 3).is_none_or(|&b| is_white(b) || is_delim(b));
        if !after_ok || p == 0 || !is_white(buf[p - 1]) {
            continue;
        }
        let Some((ns, num, generation)) = numbers(buf, p) else { continue };
        entries.insert(num, XrefEntry::InFile { offset: ns, generation });
        if entries.len() > MAX_OBJECTS || !m.spend(cost::RESOLVE) || !entries_fit(m, entries.len() + 1, 0) {
            short = true;
            break;
        }
    }
    let mut trailer = Dict::new();
    let mut t = 0;
    let mut again = buf.len().saturating_mul(TRAILER_PASSES);
    while let Some(p) = find(buf, b"trailer", t) {
        if !m.spend_n(p + 7 - t, cost::FIND) {
            break;
        }
        t = p + 7;
        let mut lx = Lexer::metered(buf, t, m);
        let d = parse_object(&mut lx, 0);
        // A dictionary cut off where the work ran out is not the file's.
        if m.spent() {
            break;
        }
        // The next word is looked for from here again (a closed string may have run over it) while the passes last,
        // then from where this one ended.
        match again.checked_sub(lx.pos - t) {
            Some(left) => again = left,
            None => t = lx.pos,
        }
        if let Ok(Object::Dict(d)) = d {
            if !m.spend_n(d.len() * (trailer.len() + 1), cost::KEY) {
                break;
            }
            for (k, v) in d.0 {
                trailer.insert(k, v);
            }
        }
    }
    trailer.0.retain(|(k, _)| k.as_slice() != b"Prev" && k.as_slice() != b"XRefStm");
    (entries, trailer, short)
}
