// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! THUMB-PDF-SPANS (LEDGER SR1683): a document read where its parts lie, never whole ([`Document::parse_at`]). A caller
//! that wants one page of a file of a hundred scans reads the cross-reference and that page's objects.
//!
//! - The end of the file ([`TAIL`]) holds `startxref`, and usually the cross-reference.
//! - A section elsewhere is read by a window that grows four-fold until the section ends inside it, at most
//!   [`SECTION_MAX`]; an xref stream is whole when its bytes are as many as it says.
//! - An object is read from its offset, [`TAIL`] bytes at first, and never past the next offset any section names but for
//!   a stream that states it is longer.
//! - Everything read comes to at most what the caller allows, checked before room is taken for it.
//!
//! What the whole-file road does and this one does not: search a file whose cross-reference is broken. Such a file is
//! an error here, and [`Document::strayed`] says that an object could not be found whole where the offsets put it (they
//! lie): the caller then takes [`Document::parse_within`], or refuses.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};

use super::{Body, Document};
use crate::lexer::{find, rfind};
use crate::object::{Object, Ref, parse_indirect};
use crate::xref::{self, Section, XrefEntry};
use crate::{Error, MAX_OBJECTS};

/// Where a document's bytes come from: a length that does not change, and any span of it.
pub trait Spans: Send {
    fn len(&self) -> u64;
    /// Fill `out` from `at`; `at + out.len()` never passes [`Spans::len`]. False: it will not read.
    fn read(&self, at: u64, out: &mut [u8]) -> bool;
}

/// The end of the file, read first; and a section's first window.
pub const TAIL: usize = 64 << 10;
/// The most of the file one cross-reference section may span (a table's rows are 20 bytes: 800,000 objects).
pub const SECTION_MAX: usize = 16 << 20;
/// An error this near a window's end may be the window's.
const EDGE: usize = 64;

pub(super) struct Source {
    src: Box<dyn Spans>,
    len: usize,
    tail: Vec<u8>,
    /// What may still be read.
    room: Cell<u64>,
    /// Every offset the cross-reference names, and its sections' own, in order.
    starts: RefCell<Vec<usize>>,
    strayed: Cell<bool>,
}

impl Source {
    fn open(src: Box<dyn Spans>, most: u64) -> Result<Source, Error> {
        let len = usize::try_from(src.len()).map_err(|_| Error::TooLarge)?;
        let mut s = Source { src, len, tail: Vec::new(), room: Cell::new(most), starts: RefCell::new(Vec::new()), strayed: Cell::new(false) };
        let n = len.min(TAIL);
        s.tail = s.bytes(len - n, n)?;
        Ok(s)
    }

    /// `n` bytes at `at`, inside the file.
    fn bytes(&self, at: usize, n: usize) -> Result<Vec<u8>, Error> {
        if let Some(i) = at.checked_sub(self.len - self.tail.len()).filter(|_| !self.tail.is_empty()) {
            return self.tail.get(i..i + n).map(<[u8]>::to_vec).ok_or(Error::Syntax("a span past the end", at));
        }
        let mut v = Vec::new();
        if n as u64 > self.room.get() || v.try_reserve_exact(n).is_err() {
            self.strayed.set(true);
            return Err(Error::TooLarge);
        }
        self.room.set(self.room.get() - n as u64);
        v.resize(n, 0);
        if n > 0 && !self.src.read(at as u64, &mut v) {
            self.strayed.set(true);
            return Err(Error::Syntax("the source did not read", at));
        }
        Ok(v)
    }

    /// The section at `off`, by a growing window.
    fn section(&self, off: usize, left: &Cell<usize>) -> Result<Section, Error> {
        if off >= self.len {
            return Err(Error::Syntax("xref offset past the end", off));
        }
        let (mut buf, mut want) = (Vec::new(), TAIL);
        loop {
            let to = off.saturating_add(want).min(self.len);
            let have = off + buf.len();
            buf.extend(self.bytes(have, to - have)?);
            match xref::section_in(&buf, 0, left, to == self.len) {
                Ok(Some(s)) => {
                    let mut starts = self.starts.borrow_mut();
                    starts.push(off);
                    starts.extend(s.0.values().filter_map(|e| if let XrefEntry::InFile { offset, .. } = e { Some(*offset) } else { None }));
                    return if starts.len() > MAX_OBJECTS { Err(Error::TooLarge) } else { Ok(s) };
                }
                Ok(None) => {}
                Err(Error::Syntax(_, at)) if to < self.len && at + EDGE >= buf.len() => {}
                Err(e) => return Err(e),
            }
            if want >= SECTION_MAX {
                return Err(Error::TooLarge);
            }
            want *= 4;
        }
    }

    /// The indirect object at `offset`.
    pub(super) fn object(&self, offset: usize, len_of: &mut dyn FnMut(Ref) -> Option<i64>) -> Result<(Ref, Object), Error> {
        if offset >= self.len {
            return Err(Error::Syntax("object offset past the end", offset));
        }
        let next = {
            let s = self.starts.borrow();
            s.get(s.partition_point(|&x| x <= offset)).map_or(self.len, |&n| n.min(self.len))
        };
        // Its first bytes; then, by turns, to the length it states and to the next offset, while its own end is not in sight.
        let mut buf = self.bytes(offset, (next - offset).min(TAIL))?;
        loop {
            let got = parse_indirect(&buf, 0, len_of);
            let have = offset + buf.len();
            let (ends, more) = match &got {
                Ok((_, Object::Stream(s))) => {
                    let states = match s.dict.get(b"Length") {
                        Some(Object::Ref(r)) => len_of(*r),
                        l => l.and_then(Object::as_int),
                    };
                    let longer = states.and_then(|l| usize::try_from(l).ok()).filter(|&l| l > s.data.len() && l <= self.len - offset);
                    // `stream` lies at most the bytes in hand from the start: that many and the length hold its end.
                    let to = longer.map_or(0, |l| offset + (buf.len() - s.data.len()).saturating_add(l).saturating_add(EDGE)).min(self.len);
                    (to <= have && find(&buf, b"endstream", 0).is_some(), to)
                }
                _ => (rfind(&buf, b"endobj").is_some(), 0),
            };
            let to = if more > have { more } else { next };
            if ends || have >= self.len || to <= have {
                // Neither: the next offset lies inside it.
                if !ends && have < self.len {
                    self.strayed.set(true);
                }
                return got;
            }
            buf.extend(self.bytes(have, to - have)?);
        }
    }
}

impl Document {
    /// THUMB-PDF-SPANS (LEDGER SR1683): the document in `src`, opened without a password, read by its parts: at most
    /// `most_read` bytes over the document's life, its streams decoding to at most `most` as in
    /// [`Document::parse_within`]. An error for a file whose cross-reference does not lead to a catalog (it may still open
    /// whole); [`Error::Password`] and [`Error::Encrypted`] as there.
    pub fn parse_at(src: Box<dyn Spans>, most: usize, most_read: u64) -> Result<Document, Error> {
        let s = Source::open(src, most_read)?;
        let left = Cell::new(most);
        let start = xref::find_startxref_in(&s.tail, s.len).ok_or(Error::Syntax("no startxref", s.len))?;
        let loaded = xref::load_with(start, s.len, &mut |off| s.section(off, &left))?;
        {
            let mut starts = s.starts.borrow_mut();
            starts.sort_unstable();
            starts.dedup();
        }
        let version: String = Document::version_in(&s.bytes(0, s.len.min(1024))?);
        let mut doc = Document::new(Body::At(s), loaded.entries, loaded.trailer, loaded.kind, version, left);
        if doc.is_encrypted() {
            doc.open_crypt(b"")?;
        }
        if doc.catalog().is_none() { Err(Error::Missing) } else { Ok(doc) }
    }

    /// SR1683: true when an object was not whole where the cross-reference puts it, or was refused for what may be read: what
    /// this document answered is not to be trusted. Always false for one in hand.
    pub fn strayed(&self) -> bool {
        matches!(&self.body, Body::At(s) if s.strayed.get())
    }
}
