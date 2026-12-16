// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Stria — shared-core. DEMUX-READ-SPANS (LEDGER SR1423-SR1427): the reader reads a file through a source the
//! face supplies, never needing it as one slice.
//!
//! The face supplies only [`ReadAt`]: the source's length and a positional read. The host's is a `std::fs::File`
//! (`handlers/stria/src/file_at.rs`); ring 3's is `SYS_STAT` + `SYS_PATH_READ` at an offset. A `Vec<u8>` is one too
//! (a memory open: the `Vec` opens are adapters over the same code). The core decides what to read and when, through
//! ONE bounded window ([`Fetch`], a parse's own) and ONE loop over the contract ([`read_exact`]).
//!
//! - **Reads.** A walk over the top level of a file (MP4 boxes, Matroska Segment and Cluster children, WAV chunks)
//!   reads headers through the window. A sequential request refills it with [`READ_AHEAD`] (32 KiB, one ring-3
//!   `SYS_PATH_READ`), and a jump past a payload or to an index position refills it with [`PEEK`] (512 B). A whole
//!   header element (moov, a moof, sidx, mfra, Info, Tracks, Cues, ...) is read as one region, at most
//!   [`OpenOptions::head_max`] bytes, and parsed by the same slice parsers a memory open uses.
//! - **Faults.** A fault refuses the whole operation (an open, a span load, a packet): [`ReadFault::Busy`] is the face's
//!   "try again" (EAGAIN / EBUSY / WouldBlock), [`ReadFault::Gone`] its "will not read", both with the face's words.

use alloc::borrow::Cow;
use alloc::string::String;
use alloc::vec::Vec;

use crate::Error;

/// DEMUX-READ-SPANS (SR1423): what a face supplies so the reader can read a file it never holds whole.
///
/// The contract, closed:
/// - [`ReadAt::len`] is the source's length in bytes, FIXED for the life of an open (a file that grows is read to its
///   length at open; one that shrinks or is replaced answers its reads with a fault or a short read, never stale bytes
///   presented as whole).
/// - [`ReadAt::read_at`] reads up to `buf.len()` bytes at `offset`: `Ok(n)` with `1 <= n <= buf.len()` (a short read
///   is allowed and looped); `Ok(0)` only when `offset >= len()` or `buf` is empty; `Err` is the face's fault, its words
///   kept. The reader never asks past `len()`; an `Ok(0)` inside it, or an `n` above the ask, refuses as
///   [`ReadFault::Gone`].
/// - `&self`, `Send + Sync`: a positional read is stateless (pread, `SYS_PATH_READ` at an offset, a slice), so two
///   cursors of one demuxer ([`crate::Demuxer::share`]: the picture and the sound) read one source with no lock.
pub trait ReadAt: Send + Sync {
    /// The source's length in bytes, fixed for the life of an open.
    fn len(&self) -> u64;
    /// Read up to `buf.len()` bytes at `offset` (see the trait's contract).
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<usize, ReadFault>;
    /// The whole source as one slice when it already is one (a memory open): the reader borrows instead of reading.
    fn as_slice(&self) -> Option<&[u8]> {
        None
    }
}

/// DEMUX-READ-SPANS (SR1423): why a source did not read, in the face's words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadFault {
    /// Busy now: the same read may succeed if asked again (EAGAIN, EBUSY, WouldBlock). Nothing was kept.
    Busy(String),
    /// The source will not read (gone, shrunk, replaced, refused).
    Gone(String),
}

impl core::fmt::Display for ReadFault {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            ReadFault::Busy(w) => write!(f, "read busy (try again): {w}"),
            ReadFault::Gone(w) => write!(f, "read failed: {w}"),
        }
    }
}

/// A memory open: the bytes are the source.
impl ReadAt for Vec<u8> {
    fn len(&self) -> u64 {
        self.as_slice().len() as u64
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<usize, ReadFault> {
        let b: &[u8] = self;
        let Some(at) = usize::try_from(offset).ok().filter(|&o| o < b.len()) else { return Ok(0) };
        let n = buf.len().min(b.len() - at);
        buf[..n].copy_from_slice(&b[at..at + n]);
        Ok(n)
    }
    fn as_slice(&self) -> Option<&[u8]> {
        Some(self)
    }
}

/// A sequential refill: one ring-3 `SYS_PATH_READ` (una-abi `PATH_IO_MAX`).
pub const READ_AHEAD: usize = 32 * 1024;
/// A refill after a jump (past a payload, to an index position): enough for any header and a block's lace table head.
pub const PEEK: usize = 512;
/// The default cap on one header element read whole (moov, moof, sidx, mfra, Cues, ...): a 2-hour film's moov is
/// 6.2 MB.
pub const HEAD_MAX: u64 = 64 << 20;

/// DEMUX-READ-SPANS (SR1423): what a face may bound on an open over a source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenOptions {
    /// The largest header element read whole, in bytes ([`HEAD_MAX`] by default). A face with a small window passes a
    /// smaller cap; a larger element is refused as [`Error::TooBig`] naming the size asked and the cap. A memory open
    /// borrows its elements and is never capped.
    pub head_max: u64,
}

impl Default for OpenOptions {
    fn default() -> Self {
        OpenOptions { head_max: HEAD_MAX }
    }
}

/// THE loop over the contract: `buf` filled from `offset`, in [`READ_AHEAD`] asks, short reads looped. The range is
/// checked against `len()` before any call (`Truncated`); an `Ok(0)` inside it or an answer above the ask is `Gone`.
pub(crate) fn read_exact(src: &dyn ReadAt, offset: u64, buf: &mut [u8]) -> Result<(), Error> {
    let end = offset.checked_add(buf.len() as u64).ok_or(Error::Truncated)?;
    if end > src.len() {
        return Err(Error::Truncated);
    }
    let mut done = 0usize;
    while done < buf.len() {
        let want = (buf.len() - done).min(READ_AHEAD);
        let n = src.read_at(offset + done as u64, &mut buf[done..done + want]).map_err(Error::Read)?;
        if n == 0 {
            return Err(Error::Read(ReadFault::Gone(String::from("the source returned no bytes inside its length"))));
        }
        if n > want {
            return Err(Error::Read(ReadFault::Gone(String::from("the source claimed more bytes than asked"))));
        }
        done += n;
    }
    Ok(())
}

/// DEMUX-READ-SPANS (SR1423): a demuxer's file: the bytes in memory (a `Vec` open, zero-copy reads) or a face's source.
#[derive(Clone)]
pub(crate) enum Store {
    Mem(alloc::sync::Arc<Vec<u8>>),
    At(alloc::sync::Arc<dyn ReadAt>),
}

impl Store {
    pub(crate) fn src(&self) -> &dyn ReadAt {
        match self {
            Store::Mem(v) => &**v,
            Store::At(s) => &**s,
        }
    }
    /// The bytes, on a memory store only.
    pub(crate) fn mem(&self) -> Option<&[u8]> {
        match self {
            Store::Mem(v) => Some(v.as_slice()),
            Store::At(_) => None,
        }
    }
    /// The store's identity (one per open file; every [`crate::Demuxer::share`] keeps it).
    pub(crate) fn key(&self) -> usize {
        match self {
            Store::Mem(v) => alloc::sync::Arc::as_ptr(v) as *const u8 as usize,
            Store::At(s) => alloc::sync::Arc::as_ptr(s) as *const u8 as usize,
        }
    }
}

/// DEMUX-READ-SPANS (SR1423): ONE parse's view of a file — the source's bytes borrowed (a memory open) or read through a
/// bounded window (a face's source). Owned by the parse call; dropped with it.
pub(crate) struct Fetch<'a> {
    src: Option<&'a dyn ReadAt>,
    mem: Option<&'a [u8]>,
    len: usize,
    head_max: u64,
    win_at: usize,
    win: Vec<u8>,
}

impl<'a> Fetch<'a> {
    /// Over bytes in hand (the slice API: chapters, probe).
    pub(crate) fn slice(b: &'a [u8]) -> Fetch<'a> {
        Fetch { src: None, mem: Some(b), len: b.len(), head_max: u64::MAX, win_at: 0, win: Vec::new() }
    }
    /// Over a source: borrowed when it is one slice, else through the window.
    pub(crate) fn source(src: &'a dyn ReadAt, head_max: u64) -> Result<Fetch<'a>, Error> {
        if let Some(b) = src.as_slice() {
            return Ok(Fetch::slice(b));
        }
        let len = usize::try_from(src.len()).map_err(|_| Error::TooBig { what: "file", asked: src.len(), cap: usize::MAX as u64 })?;
        Ok(Fetch { src: Some(src), mem: None, len, head_max, win_at: 0, win: Vec::new() })
    }
    pub(crate) fn len(&self) -> usize {
        self.len
    }
    /// True over bytes in hand: every check that costs a read stays eager there.
    pub(crate) fn is_mem(&self) -> bool {
        self.mem.is_some()
    }
    /// `n` bytes at `off` (`n <= READ_AHEAD`); `Truncated` past the end.
    pub(crate) fn get(&mut self, off: usize, n: usize) -> Result<&[u8], Error> {
        let end = off.checked_add(n).filter(|&e| e <= self.len).ok_or(Error::Truncated)?;
        if let Some(b) = self.mem {
            return Ok(&b[off..end]);
        }
        let have = off >= self.win_at && end <= self.win_at + self.win.len();
        if !have {
            let win_end = self.win_at + self.win.len();
            // a request within READ_AHEAD past the window's end continues a walk: a whole refill; a jump peeks
            let sequential = self.win.is_empty() && off == 0 || off >= win_end && off - win_end <= READ_AHEAD;
            let want = if sequential { READ_AHEAD } else { PEEK }.max(n).min(self.len - off);
            self.win.clear();
            self.win.resize(want, 0);
            self.win_at = off;
            let src = self.src.ok_or(Error::Truncated)?;
            if let Err(e) = read_exact(src, off as u64, &mut self.win) {
                self.win.clear();
                return Err(e);
            }
        }
        let at = off - self.win_at;
        Ok(&self.win[at..at + n])
    }
    /// The whole element `[off, off + n)`: borrowed in memory, else read whole (at most `head_max`, else `TooBig`).
    pub(crate) fn region(&mut self, off: usize, n: usize, what: &'static str) -> Result<Cow<'a, [u8]>, Error> {
        let end = off.checked_add(n).filter(|&e| e <= self.len).ok_or(Error::Truncated)?;
        if let Some(b) = self.mem {
            return Ok(Cow::Borrowed(&b[off..end]));
        }
        if n as u64 > self.head_max {
            return Err(Error::TooBig { what, asked: n as u64, cap: self.head_max });
        }
        if off >= self.win_at && end <= self.win_at + self.win.len() {
            let at = off - self.win_at;
            return Ok(Cow::Owned(self.win[at..at + n].to_vec()));
        }
        let src = self.src.ok_or(Error::Truncated)?;
        let mut v = alloc::vec![0u8; n];
        read_exact(src, off as u64, &mut v)?;
        Ok(Cow::Owned(v))
    }
    /// True when every byte from `off` to the end is zero (DEMUX-TORN-MOOF's tail rule), read in window-sized steps.
    pub(crate) fn all_zero(&mut self, off: usize) -> Result<bool, Error> {
        if let Some(b) = self.mem {
            return Ok(b[off..].iter().all(|&x| x == 0));
        }
        let mut p = off;
        while p < self.len {
            let n = (self.len - p).min(READ_AHEAD);
            if !self.get(p, n)?.iter().all(|&x| x == 0) {
                return Ok(false);
            }
            p += n;
        }
        Ok(true)
    }
}
