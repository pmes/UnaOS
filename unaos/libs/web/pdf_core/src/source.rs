// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! PDFRANGES (LEDGER SR10656): where the bytes of a document come from. A [`Source`] has a length and reads bytes at an offset;
//! a [`File`] is one with a few blocks of it kept. The cross-reference, the objects and the streams are read through it when they
//! are asked for, so what is held of a document does not grow with its file: a scan of 300 MB takes what one of its pages takes.
//!
//! A source that has all of its bytes in memory says so ([`Source::whole`]) and is read in place, its streams copied out as they
//! always were. Any other hands a stream out as a place in the file ([`Far`]), and the filters pull its bytes piece by piece
//! ([`Feed`]). Each byte that comes from the source is paid for ([`cost::READ`]), so a file whose offsets lead in circles is
//! read a bounded number of times, whatever its length.

use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};

use crate::Error;
use crate::budget::{Meter, cost};
use crate::crypt::StreamKey;
use crate::lexer::{find, is_delim, is_white};
use crate::object::Stream;

/// The bytes of one document.
pub trait Source {
    fn len(&self) -> u64;
    /// Fill `out` with the bytes at `at`, all of which are inside the length; `false`: they could not be read.
    fn read_at(&self, at: u64, out: &mut [u8]) -> bool;
    /// All of them, where they are in memory.
    fn whole(&self) -> Option<&[u8]> {
        None
    }
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl Source for Vec<u8> {
    fn len(&self) -> u64 {
        self.as_slice().len() as u64
    }
    fn read_at(&self, at: u64, out: &mut [u8]) -> bool {
        let from = usize::try_from(at).ok().and_then(|at| self.get(at..)?.get(..out.len()));
        from.is_some_and(|b| {
            out.copy_from_slice(b);
            true
        })
    }
    fn whole(&self) -> Option<&[u8]> {
        Some(self)
    }
}

/// The most read at once: a piece of a stream or of a table. It is read past the kept blocks, so that it does not push
/// everything else out.
pub(crate) const PIECE: usize = 32 << 10;
/// What is read for anything smaller, and how many such blocks are kept: an object is a few hundred bytes, its neighbours near.
const BLOCK: usize = 8 << 10;
const BLOCKS: usize = 64;
/// The first window an object is looked for in, and how much larger the next is when the object runs past it.
const WINDOW: usize = 4 << 10;
const WIDER: usize = 4;

struct Block {
    at: usize,
    used: u64,
    b: Vec<u8>,
}

/// A [`Source`] and the blocks of it that were read last.
pub struct File {
    src: Box<dyn Source>,
    len: usize,
    blocks: RefCell<Vec<Block>>,
    clock: Cell<u64>,
    read: Cell<u64>,
    failed: Cell<u32>,
}

impl core::fmt::Debug for File {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "File({} bytes)", self.len)
    }
}

/// Part of a file: `buf` begins at `base`; `end`: it runs to the end of the file.
pub(crate) struct Window<'a> {
    pub buf: &'a [u8],
    pub base: usize,
    pub end: bool,
}

impl File {
    pub fn new(src: Box<dyn Source>) -> Result<Rc<File>, Error> {
        let len = usize::try_from(src.len()).ok().filter(|&n| n <= isize::MAX as usize).ok_or(Error::TooLarge)?;
        Ok(Rc::new(File { src, len, blocks: RefCell::new(Vec::new()), clock: Cell::new(0), read: Cell::new(0), failed: Cell::new(0) }))
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub(crate) fn whole(&self) -> Option<&[u8]> {
        self.src.whole()
    }

    /// It is all in memory: nothing is read from it.
    pub fn in_memory(&self) -> bool {
        self.whole().is_some()
    }

    /// The bytes read from the source so far, those read again counted again.
    pub fn read_bytes(&self) -> u64 {
        self.read.get()
    }

    /// The source did not give bytes that are inside its length.
    pub fn failed(&self) -> bool {
        self.failed.get() > 0
    }

    /// How often it did not: a call that began at another number than it ended at has not seen all it asked for.
    pub(crate) fn failures(&self) -> u32 {
        self.failed.get()
    }

    /// The bytes the blocks take at most.
    pub(crate) fn kept(&self) -> usize {
        if self.whole().is_some() { 0 } else { self.len.min(BLOCKS * BLOCK) }
    }

    fn fetch(&self, at: usize, out: &mut [u8], m: &Meter) -> Result<(), Error> {
        if !m.spend(cost::SEEK + out.len() as u64 * cost::READ) {
            return Err(Error::TooLarge);
        }
        self.read.set(self.read.get() + out.len() as u64);
        if self.src.read_at(at as u64, out) {
            return Ok(());
        }
        self.failed.set(self.failed.get().wrapping_add(1));
        Err(Error::Read)
    }

    /// Fill `out` from `at`; what is asked for past the end of the file is left out: how many bytes there were.
    pub(crate) fn read(&self, at: usize, out: &mut [u8], m: &Meter) -> Result<usize, Error> {
        let n = out.len().min(self.len.saturating_sub(at));
        if let Some(b) = self.whole() {
            out[..n].copy_from_slice(&b[at.min(b.len())..][..n]);
            return Ok(n);
        }
        if n > 2 * BLOCK {
            for (i, part) in out[..n].chunks_mut(PIECE).enumerate() {
                self.fetch(at + i * PIECE, part, m)?;
            }
            return Ok(n);
        }
        let mut done = 0;
        while done < n {
            let (no, from) = ((at + done) / BLOCK * BLOCK, (at + done) % BLOCK);
            let part = (BLOCK - from).min(n - done);
            self.block(no, m, |b| out[done..done + part].copy_from_slice(&b[from..from + part]))?;
            done += part;
        }
        Ok(n)
    }

    fn block(&self, at: usize, m: &Meter, f: impl FnOnce(&[u8])) -> Result<(), Error> {
        let mut all = self.blocks.borrow_mut();
        self.clock.set(self.clock.get() + 1);
        let i = match all.iter().position(|b| b.at == at) {
            Some(i) => i,
            None => {
                let n = BLOCK.min(self.len - at);
                // The one used longest ago gives its buffer.
                let old = if all.len() >= BLOCKS { (0..all.len()).min_by_key(|&i| all[i].used) } else { None };
                let mut b = old.map(|i| all.swap_remove(i).b).unwrap_or_default();
                b.clear();
                b.try_reserve_exact(n).map_err(|_| Error::TooLarge)?;
                b.resize(n, 0);
                self.fetch(at, &mut b, m)?;
                all.try_reserve(1).map_err(|_| Error::TooLarge)?;
                all.push(Block { at, used: 0, b });
                all.len() - 1
            }
        };
        all[i].used = self.clock.get();
        f(&all[i].b);
        Ok(())
    }

    /// The whole file where it is in memory, else `n` bytes from `at` in `buf`.
    pub(crate) fn window<'a>(&'a self, at: usize, n: usize, buf: &'a mut Vec<u8>, m: &Meter) -> Result<Window<'a>, Error> {
        if let Some(b) = self.whole() {
            return Ok(Window { buf: b, base: 0, end: true });
        }
        let n = n.min(self.len.saturating_sub(at));
        buf.clear();
        if !m.grow(buf, n) {
            return Err(Error::TooLarge);
        }
        buf.resize(n, 0);
        self.read(at, buf, m)?;
        Ok(Window { buf, base: at, end: at + n >= self.len })
    }

    /// `f` on a window that begins at `at`, a wider one each time it ran into the end of the last (`Ok(None)`). A window is a third
    /// of the memory at most.
    pub(crate) fn widening<T>(&self, at: usize, m: &Meter, mut f: impl FnMut(&Window<'_>) -> Result<Option<T>, Error>) -> Result<T, Error> {
        let mut n = WINDOW;
        let mut buf = Vec::new();
        loop {
            let w = self.window(at, n, &mut buf, m)?;
            let end = w.end;
            // The window and what is made from it live side by side.
            let _held = Held::new(m, if self.whole().is_some() { 0 } else { w.buf.len() })?;
            if let Some(v) = f(&w)? {
                return Ok(v);
            }
            if end || m.spent() || n >= m.budget.mem / 3 {
                return Err(Error::TooLarge);
            }
            n = n.saturating_mul(WIDER).min(m.budget.mem / 3);
        }
    }

    /// Whether the word at `at`, white space aside, is `word` ([`crate::lexer::word_at`]).
    pub(crate) fn word_at(&self, at: usize, word: &[u8], m: &Meter) -> Result<bool, Error> {
        let mut b = [0u8; 96];
        let n = self.read(at, &mut b, m)?;
        Ok(crate::lexer::word_at(&b[..n], 0, word).is_some())
    }

    /// The first place at or after `from` where one of `words` stands, and which. Each byte looked at is paid for.
    pub(crate) fn find(&self, words: &[&[u8]], from: usize, m: &Meter) -> Result<Option<(usize, usize)>, Error> {
        let most = words.iter().map(|w| w.len()).max().unwrap_or(1);
        let mut buf = Vec::new();
        let (mut at, mut step) = (from, 512);
        while at < self.len {
            // A little more than one step, for a word that lies across.
            buf.clear();
            if !m.grow(&mut buf, step + most) {
                return Err(Error::TooLarge);
            }
            buf.resize(step + most - 1, 0);
            let n = self.read(at, &mut buf, m)?;
            let hit = words.iter().enumerate().filter_map(|(i, w)| find(&buf[..n], w, 0).map(|p| (p, i))).min();
            let looked = hit.map_or(n, |(p, _)| p);
            if !m.spend_n(looked * words.len(), cost::FIND) {
                return Err(Error::TooLarge);
            }
            if let Some((p, i)) = hit {
                return Ok(Some((at + p, i)));
            }
            at += step;
            step = (step * 4).min(PIECE - most);
        }
        Ok(None)
    }

    /// The byte at `at` ends a word (or the file ends there).
    pub(crate) fn ends_word(&self, at: usize, m: &Meter) -> Result<bool, Error> {
        let mut b = [0u8; 1];
        Ok(self.read(at, &mut b, m)? == 0 || is_white(b[0]) || is_delim(b[0]))
    }
}

/// Bytes counted on a meter while this lives.
pub(crate) struct Held<'m>(&'m Meter, usize);

impl<'m> Held<'m> {
    pub fn new(m: &'m Meter, n: usize) -> Result<Held<'m>, Error> {
        if m.hold(n) { Ok(Held(m, n)) } else { Err(Error::TooLarge) }
    }
}

impl Drop for Held<'_> {
    fn drop(&mut self) {
        self.0.free(self.1);
    }
}

/// A stream's bytes, still in the file.
#[derive(Clone)]
pub struct Far {
    pub(crate) file: Rc<File>,
    pub at: usize,
    pub len: usize,
    /// How they are encrypted, when they are.
    pub(crate) key: Option<Rc<StreamKey>>,
}

impl core::fmt::Debug for Far {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "Far({} bytes at {})", self.len, self.at)
    }
}

impl PartialEq for Far {
    fn eq(&self, o: &Far) -> bool {
        (self.at, self.len) == (o.at, o.len) && Rc::ptr_eq(&self.file, &o.file)
    }
}

/// A stream's encoded bytes, one after the other: from its own copy, or from the file a block at a time, decrypted on the way.
pub(crate) struct Feed<'a> {
    here: &'a [u8],
    i: usize,
    m: &'a Meter,
    far: Option<Pull<'a>>,
    err: Option<Error>,
}

struct Pull<'a> {
    far: &'a Far,
    /// How much of the stream was read, and what of it is in `buf`.
    read: usize,
    buf: Vec<u8>,
    open: Option<crate::crypt::Opening>,
    _held: Held<'a>,
}

impl<'a> Feed<'a> {
    pub fn of(b: &'a [u8], m: &'a Meter) -> Feed<'a> {
        Feed { here: b, i: 0, m, far: None, err: None }
    }

    pub fn new(s: &'a Stream, m: &'a Meter) -> Result<Feed<'a>, Error> {
        let Some(far) = &s.far else { return Ok(Feed::of(&s.data, m)) };
        let n = far.len.min(PIECE);
        let held = Held::new(m, n)?;
        let mut buf = Vec::new();
        buf.try_reserve_exact(n).map_err(|_| Error::TooLarge)?;
        let mut f = Feed { here: &[], i: 0, m, far: Some(Pull { far, read: 0, buf, open: None, _held: held }), err: None };
        f.rewind();
        Ok(f)
    }

    /// From the first byte again.
    pub fn rewind(&mut self) {
        self.i = 0;
        if let Some(p) = &mut self.far {
            p.read = 0;
            p.buf.clear();
            p.open = p.far.key.as_ref().map(|k| k.opening());
        }
    }

    #[inline]
    pub fn next(&mut self) -> Option<u8> {
        loop {
            let b = match &self.far {
                None => self.here,
                Some(p) => &p.buf,
            };
            if let Some(&v) = b.get(self.i) {
                self.i += 1;
                return Some(v);
            }
            if !self.more() {
                return None;
            }
        }
    }

    /// What is there without another read, none at the end: the caller takes some of it with [`Feed::took`].
    pub fn chunk(&mut self) -> &[u8] {
        loop {
            let n = self.far.as_ref().map_or(self.here.len(), |p| p.buf.len());
            if self.i < n || !self.more() {
                break;
            }
        }
        let b = self.far.as_ref().map_or(self.here, |p| &p.buf);
        &b[self.i.min(b.len())..]
    }

    pub fn took(&mut self, n: usize) {
        self.i += n;
    }

    /// Why the bytes ended before the stream did.
    pub fn failed(&mut self) -> Option<Error> {
        self.err.take()
    }

    fn more(&mut self) -> bool {
        let Some(p) = &mut self.far else { return false };
        let left = p.far.len - p.read;
        if left == 0 || self.err.is_some() {
            return false;
        }
        let at = p.far.at + p.read;
        // At whole pieces of the file, but for the first and the last.
        let n = (PIECE - at % PIECE).min(left);
        p.buf.clear();
        p.buf.resize(n, 0);
        let r = p.far.file.read(at, &mut p.buf, self.m).map(|_| ());
        let paid = p.open.is_none() || self.m.spend_n(n, crate::crypt::BYTE_WORK);
        if let Err(e) = r.and(if paid { Ok(()) } else { Err(Error::TooLarge) }) {
            p.buf.clear();
            self.i = 0;
            self.err = Some(e);
            return false;
        }
        p.read += n;
        if let Some(o) = &mut p.open {
            if !o.open(&mut p.buf, p.read == p.far.len, self.m) {
                p.buf.clear();
                self.i = 0;
                self.err = Some(Error::TooLarge);
                return false;
            }
        }
        self.i = 0;
        true
    }
}

/// A stream that is still in the file, for a decoder that asks for its bytes by their place: a picture longer than the memory
/// there is to draw it with. Out of its cipher it comes from its first byte on, so going back costs the way again.
pub(crate) struct Placed<'a> {
    far: &'a Far,
    m: &'a Meter,
    /// The stream decrypted, and how far it was read.
    feed: Option<RefCell<(Feed<'a>, u64)>>,
    err: RefCell<Option<Error>>,
}

impl<'a> Placed<'a> {
    pub fn new(s: &'a Stream, m: &'a Meter) -> Result<Option<Placed<'a>>, Error> {
        let Some(far) = &s.far else { return Ok(None) };
        let feed = if far.key.is_some() { Some(RefCell::new((Feed::new(s, m)?, 0))) } else { None };
        Ok(Some(Placed { far, m, feed, err: RefCell::new(None) }))
    }

    /// Why bytes were not given.
    pub fn failed(&self) -> Option<Error> {
        self.err.take()
    }

    fn fill(&self, at: u64, mut out: &mut [u8]) -> Result<(), Error> {
        let Some(feed) = &self.feed else {
            let at = self.far.at + usize::try_from(at).map_err(|_| Error::TooLarge)?;
            return self.far.file.read(at, out, self.m).map(|_| ());
        };
        let (feed, now) = &mut *feed.borrow_mut();
        if at < *now {
            feed.rewind();
            *now = 0;
        }
        while !out.is_empty() {
            let b = feed.chunk();
            if b.is_empty() {
                // What the padding took off the end is past the picture's.
                out.fill(0);
                return feed.failed().map_or(Ok(()), Err);
            }
            // On the way to `at`, or there.
            let n = if *now < at {
                b.len().min(usize::try_from(at - *now).unwrap_or(usize::MAX))
            } else {
                let n = b.len().min(out.len());
                let (part, rest) = out.split_at_mut(n);
                part.copy_from_slice(&b[..n]);
                out = rest;
                n
            };
            feed.took(n);
            *now += n as u64;
        }
        Ok(())
    }
}

impl pixel_core::Source for Placed<'_> {
    fn len(&self) -> u64 {
        self.far.len as u64
    }
    fn read(&self, at: u64, out: &mut [u8]) -> bool {
        match self.fill(at, out) {
            Ok(()) => true,
            Err(e) => {
                self.err.replace(Some(e));
                false
            }
        }
    }
}

impl Stream {
    /// How many bytes it is encoded in.
    pub fn coded_len(&self) -> usize {
        self.far.as_ref().map_or(self.data.len(), |f| f.len)
    }

    /// Its encoded bytes in one piece, paid for and made room for on `m`.
    pub fn coded(&self, m: &Meter) -> Result<Vec<u8>, Error> {
        let mut v = Vec::new();
        if !m.spend(self.coded_len() as u64 / 8) || !m.grow(&mut v, self.coded_len()) {
            return Err(Error::TooLarge);
        }
        let mut f = Feed::new(self, m)?;
        loop {
            let b = f.chunk();
            if b.is_empty() {
                break;
            }
            let n = b.len();
            v.extend_from_slice(b);
            f.took(n);
        }
        match f.failed() {
            Some(e) => Err(e),
            None => Ok(v),
        }
    }
}

/// A file as the cross-reference is read from: bytes a caller holds, or a [`File`].
#[derive(Clone, Copy)]
pub enum Bytes<'a> {
    Here(&'a [u8]),
    File(&'a Rc<File>),
}

impl<'a> From<&'a [u8]> for Bytes<'a> {
    fn from(b: &'a [u8]) -> Self {
        Bytes::Here(b)
    }
}

impl<'a> From<&'a Rc<File>> for Bytes<'a> {
    fn from(f: &'a Rc<File>) -> Self {
        f.whole().map_or(Bytes::File(f), Bytes::Here)
    }
}

impl Bytes<'_> {
    pub(crate) fn len(&self) -> usize {
        match self {
            Bytes::Here(b) => b.len(),
            Bytes::File(f) => f.len(),
        }
    }

    pub(crate) fn window<'b>(&'b self, at: usize, n: usize, buf: &'b mut Vec<u8>, m: &Meter) -> Result<Window<'b>, Error> {
        match self {
            Bytes::Here(b) => Ok(Window { buf: b, base: 0, end: true }),
            Bytes::File(f) => f.window(at, n, buf, m),
        }
    }

    /// `f` on the bytes from `at` ([`File::widening`]).
    pub(crate) fn widening<T>(&self, at: usize, m: &Meter, mut f: impl FnMut(&Window<'_>) -> Result<Option<T>, Error>) -> Result<T, Error> {
        match self {
            Bytes::Here(b) => f(&Window { buf: b, base: 0, end: true })?.ok_or(Error::TooLarge),
            Bytes::File(file) => file.widening(at, m, f),
        }
    }
}
