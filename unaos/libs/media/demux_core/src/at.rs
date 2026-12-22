// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Stria — shared-core. DEMUX-READ-SPANS (LEDGER SR1423-SR1427): the reader reads a file through a source the
//! face supplies, never needing it as one slice.
//!
//! The face supplies only [`ReadAt`]: the source's length and a positional read. The host's is a `std::fs::File`
//! (`libs/gneiss_pal/src/dsp/file_at.rs`, re-exported as `stria::file_at`); ring 3's is `SYS_STAT` + `SYS_PATH_READ` at an offset. A `Vec<u8>` is one too
//! (a memory open: the `Vec` opens are adapters over the same code). The core decides what to read and when, through
//! ONE bounded window ([`Fetch`], a parse's own) and ONE loop over the contract ([`read_exact`]).
//!
//! - **Reads.** A walk over the top level of a file (MP4 boxes, Matroska Segment and Cluster children, WAV chunks)
//!   reads headers through the window. A sequential request refills it with [`READ_AHEAD`] (32 KiB, one ring-3
//!   `SYS_PATH_READ`), and a jump past a payload or to an index position refills it with [`PEEK`] (512 B). Inside a Matroska
//!   Cluster, where every block is a jump or none, a refill grows while the walk goes on (SR1681, `WALK_START`). A whole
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
/// DEMUX-MKV-WALK-READS (LEDGER SR1681): a refill after a jump inside a Matroska Cluster. While the walk then goes on (from
/// inside the window, or from at most this far past it) each refill is twice the last, to [`READ_AHEAD`].
///
/// Whole plays, calls / bytes / times the file's size (docs/dev/evidence/wave36-seat/thumbheic/mkv-reads.txt):
/// | file | the rule before | starting at 512 B | at 2 KiB | at 4 KiB |
/// |---|---|---|---|---|
/// | H.264 12 Mb/s + AAC | 2,471 / 70.1 MB / 2.17 | 3,026 / 33.6 / 1.04 | 2,440 / 33.9 / 1.05 | 2,437 / 35.1 / 1.09 |
/// | H.264 1.5 Mb/s + Opus | 396 / 11.9 MB / 2.92 | 784 / 5.7 / 1.39 | 782 / 6.6 / 1.62 | 515 / 8.2 / 2.00 |
/// | Opus alone | 12,010 / 9.7 MB / 2.73 | 585 / 8.3 / 2.33 | 440 / 8.1 / 2.28 | 440 / 8.1 / 2.28 |
/// The low bit rate makes 39 calls a second for 20: a loss where one call costs more than about 5 ms.
pub(crate) const WALK_START: usize = 2 * 1024;
/// How much larger each refill of a walk that goes on is than the last.
const WALK_GROWS: usize = 2;
/// The first ask of a block's head: its track, time and flags, and a lace's count (12 B at most). A lace table behind it is
/// asked for again, to [`PEEK`] and then to its cap. Asked for as [`PEEK`] it ended past the window at every small block
/// (Opus alone: one call a packet).
pub(crate) const BLOCK_HEAD: usize = 16;
/// How many samples ahead [`crate::Demuxer`]'s packets look for the end of what one refill of [`READ_AHEAD`] will serve
/// (the smallest packets there are, 128 B, fill it).
const REFILL_LOOK: usize = 256;
/// The default cap on one header element read whole (moov, moof, sidx, mfra, Cues, ...): a 2-hour film's moov is
/// 6.2 MB.
pub const HEAD_MAX: u64 = 64 << 20;
/// STRIATABLECAP (LEDGER SR1580): the default [`OpenOptions::table_max`]: 256 MiB, 4,793,490 samples. CHOSEN, not derived: a
/// 2-hour film holds 517,500 samples (29 MB), and 12 hours of 60 fps picture with 48 kHz AAC (107 samples a second) hold
/// 4,617,000 (259 MB), inside it.
pub const TABLE_CAP: u64 = 256 << 20;

/// DEMUX-READ-SPANS (SR1423): what a face may bound on an open over a source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenOptions {
    /// The largest header element read whole, in bytes ([`HEAD_MAX`] by default). A face with a small window passes a
    /// smaller cap; a larger element is refused as [`Error::TooBig`] naming the size asked and the cap. A memory open
    /// borrows its elements and is never capped.
    pub head_max: u64,
    /// DEMUX-MKV-NOCUES (LEDGER SR1474): a Matroska / WebM without Cues opens by its head through
    /// [`crate::Demuxer::open_indexed_at`] (its Clusters found as they are visited) instead of the whole walk. OPT-IN
    /// (false by default, today's whole walk) until the editor's switch (NOCUES-EDITOR) is proven.
    pub cueless_lazy: bool,
    /// SR1475: the bytes one resync read scans for a Cluster ID while a cue-less seek probes ([`RESYNC_WINDOW`]).
    pub resync_window: u32,
    /// SR1475: the most bytes one resync scans; past it the load is refused by name ([`RESYNC_MAX`]).
    pub resync_max: u64,
    /// SR1474: the backward scan for the last Cluster when Info states no Duration ([`LAST_SCAN`]).
    pub last_scan: u64,
    /// DEMUX-READ-TABLE (LEDGER SR1476): a progressive MP4 opened by [`crate::Demuxer::open_at`] (or an index open that
    /// opens it whole) reads its sample table where it lies ([`crate::table_at`]) instead of expanding it: about 0.2 MB held
    /// for a 2-hour film instead of 29 MB. The DEFAULT (TABLE-DEFAULT, LEDGER SR1509: every caller outside this crate reads a
    /// table through the fallible twins, held by the source scan in tests/spans_table.rs); `false` is the explicit opt-out
    /// that expands the whole table, for a test that compares against it ([`crate::Demuxer::paged`]). A memory open
    /// (`Demuxer::open` over bytes) is unchanged by it: its table is in hand.
    pub paged_table: bool,
    /// STRIATABLECAP (LEDGER SR1580): the most bytes of sample table ([`crate::Sample`], 56 B each) an open holds expanded,
    /// ALL tracks together, checked before anything a stated count sizes is allocated; past it the open (or, on an indexed
    /// open, the read that would grow the window) is refused as [`Error::TooBig`] naming `sample table`. [`TABLE_CAP`] by
    /// default. A face with a small heap divides its room by the PEAK while the table is built (its lists grow, then are
    /// merged into one), in bytes asked of the heap (measured: tests/table_cap.rs): 1.0 x the table for one track and 2.0 x
    /// for several when a file states its counts at once; at most 3.1 x for a table gathered fragment by fragment or block
    /// by block. So `table_max = room / 4`; `room / 5` on a heap that rounds a block up to a power of two (by arithmetic).
    /// A paged table ([`OpenOptions::paged_table`]) is not held and is not charged. Above 1 GiB ([`crate::TABLE_MAX`]
    /// samples) it has no effect.
    pub table_max: u64,
    /// SR1476: the pages of 32 KiB a paged table keeps per list per track between reads ([`crate::table_at::PAGE_CACHE`]).
    pub page_cache: u32,
}

/// SR1475: the resync read's size (measured against 256 KiB and 1 MiB: tests/spans_heap.rs, the cue-less seek table).
pub const RESYNC_WINDOW: u32 = 32 * 1024;
/// SR1475: the most one resync scans (a Cluster of 16 MiB is 2 s at 64 Mb/s).
pub const RESYNC_MAX: u64 = 16 << 20;
/// SR1474: the backward scan for the last Cluster.
pub const LAST_SCAN: u64 = 8 << 20;

impl Default for OpenOptions {
    fn default() -> Self {
        OpenOptions { head_max: HEAD_MAX, cueless_lazy: false, resync_window: RESYNC_WINDOW, resync_max: RESYNC_MAX, last_scan: LAST_SCAN, paged_table: true, table_max: TABLE_CAP, page_cache: crate::table_at::PAGE_CACHE }
    }
}

/// TABLE-DEFAULT (LEDGER SR1509): the options of an open over bytes in hand (`Demuxer::open*` over a `Vec`): the table is
/// expanded whole, as before the default turned paged (the bytes are held anyway; nothing to page).
/// STRIATABLECAP (SR1580): these opens take no options, so their table keeps the old ceiling, 1 GiB, now over all tracks.
pub(crate) fn mem_opts() -> OpenOptions {
    OpenOptions { paged_table: false, table_max: u64::MAX, ..OpenOptions::default() }
}

/// THE loop over the contract: `buf` filled from `offset`, in [`READ_AHEAD`] asks, short reads looped. The range is
/// checked against `len()` before any call (`Truncated`); an `Ok(0)` inside it or an answer above the ask is `Gone`.
/// Public since AMBERTHUMBS (SR1483): thumb_core reads a picture's head and body through it (one loop, not two).
pub fn read_exact(src: &dyn ReadAt, offset: u64, buf: &mut [u8]) -> Result<(), Error> {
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
    room: crate::Room,
    win_at: usize,
    win: Vec<u8>,
    /// SR1681: the size of the last refill of a Cluster's walk; None before the first Cluster and in every other format.
    walk: Option<usize>,
}

impl<'a> Fetch<'a> {
    /// Over bytes in hand (the slice API: chapters, probe).
    pub(crate) fn slice(b: &'a [u8]) -> Fetch<'a> {
        Fetch { src: None, mem: Some(b), len: b.len(), head_max: u64::MAX, room: crate::Room::new(0, u64::MAX), win_at: 0, win: Vec::new(), walk: None }
    }
    /// Over a source: borrowed when it is one slice, else through the window. `held`: the samples the demuxer already
    /// keeps while this parse adds more (STRIATABLECAP SR1580: the table's room is what is left).
    pub(crate) fn source(src: &'a dyn ReadAt, opts: &OpenOptions, held: usize) -> Result<Fetch<'a>, Error> {
        let (head_max, room) = (opts.head_max, crate::Room::new(held, opts.table_max));
        if let Some(b) = src.as_slice() {
            return Ok(Fetch { room, ..Fetch::slice(b) });
        }
        let len = usize::try_from(src.len()).map_err(|_| Error::TooBig { what: "file", asked: src.len(), cap: usize::MAX as u64 })?;
        Ok(Fetch { src: Some(src), mem: None, len, head_max, room, win_at: 0, win: Vec::new(), walk: None })
    }
    pub(crate) fn len(&self) -> usize {
        self.len
    }
    /// The open's cap on one element read whole.
    pub(crate) fn head_max(&self) -> u64 {
        self.head_max
    }
    /// STRIATABLECAP (SR1580): the room this parse has for samples.
    pub(crate) fn room(&self) -> crate::Room {
        self.room
    }
    /// True over bytes in hand: every check that costs a read stays eager there.
    pub(crate) fn is_mem(&self) -> bool {
        self.mem.is_some()
    }
    /// SR1681: from here on the file is walked by a Cluster's rule ([`WALK_START`]).
    pub(crate) fn walk_cluster(&mut self) {
        self.walk.get_or_insert(WALK_START);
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
            let refill = match &mut self.walk {
                None if sequential => READ_AHEAD,
                None => PEEK,
                Some(last) => {
                    let on = !self.win.is_empty() && off >= self.win_at && off <= win_end + WALK_START;
                    *last = if on { (*last * WALK_GROWS).min(READ_AHEAD) } else { WALK_START };
                    *last
                }
            };
            let want = refill.max(n).min(self.len - off);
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

// ---- DEMUX-READ-SPANS (LEDGER SR1425): a sample's bytes without the whole file (named tail block) ----

impl crate::Demuxer {
    /// DEMUX-READ-SPANS (SR1425): sample `s`'s payload into `out` (cleared first; no `frame_prefix`, as
    /// [`crate::Demuxer::sample_data`]), from either store. It allocates at most `s.size`, which the open checked against
    /// the file's length, so a read is bounded by the largest sample; reuse `out` across reads. A fault leaves `out` empty.
    pub fn read_sample(&self, s: &crate::Sample, out: &mut Vec<u8>) -> Result<(), Error> {
        out.clear();
        if let Some(d) = self.store.mem() {
            let o = usize::try_from(s.offset).map_err(|_| Error::Truncated)?;
            out.extend_from_slice(d.get(o..).and_then(|b| b.get(..s.size as usize)).ok_or(Error::Truncated)?);
            return Ok(());
        }
        out.resize(s.size as usize, 0);
        read_exact(self.store.src(), s.offset, out).inspect_err(|_| out.clear())
    }

    /// DEMUX-READ-SPANS (SR1426): true for a memory open (the `Vec` opens), whose [`crate::Demuxer::sample_data`],
    /// [`crate::Demuxer::bytes`] and [`crate::Demuxer::first_sample`] borrow the file; false for an `_at` open, whose
    /// callers read through [`crate::Demuxer::read_sample`] / [`crate::Demuxer::try_next_packet`].
    pub fn in_memory(&self) -> bool {
        self.store.mem().is_some()
    }

    /// DEMUX-READ-SPANS (SR1425): `buf.len()` bytes of the file at `offset` (audio_core's MP3 unit stream), from either store.
    pub fn read_range(&self, offset: u64, buf: &mut [u8]) -> Result<(), Error> {
        read_exact(self.store.src(), offset, buf)
    }

    /// DEMUX-READ-SPANS (SR1425): [`crate::Demuxer::packet_at`] that names a read fault (the `frame_prefix` prepended).
    pub fn try_packet_at(&self, s: &crate::Sample) -> Result<crate::Packet, Error> {
        if self.store.mem().is_some() {
            return Ok(self.packet_at(s));
        }
        let t = &self.tracks[s.track_index];
        let mut data = Vec::with_capacity(t.frame_prefix.len() + s.size as usize);
        data.extend_from_slice(&t.frame_prefix);
        let k = data.len();
        data.resize(k + s.size as usize, 0);
        read_exact(self.store.src(), s.offset, &mut data[k..])?;
        Ok(crate::Packet { track: t.id, pts: s.pts, dts: s.dts, duration: s.duration, keyframe: s.keyframe, data, discard_ns: s.discard_ns })
    }

    /// DEMUX-READ-SPANS (SR1425): the next packet of the cursor, naming a read fault: `Ok(None)` at the end; `Err` leaves
    /// the cursor where it was (a Busy is asked again by calling again). Over a face's source the cursor keeps one
    /// read-ahead of [`READ_AHEAD`] PER TRACK: a sample inside its track's is copied out, a sample of at most 32 KiB outside
    /// it refills it at the sample's offset, a larger sample is read straight into its packet. Of a Matroska, whose tracks lie
    /// interleaved, any track's read-ahead serves a sample inside it, and a refill ends with the last coming sample it
    /// holds whole (SR1681: it read 32 KiB of picture for every small packet of sound).
    pub fn try_next_packet(&mut self) -> Result<Option<crate::Packet>, Error> {
        if self.paged.is_some() {
            return self.paged_next(); // DEMUX-READ-TABLE (SR1476): the k-way merge over the paged tables
        }
        if self.pos >= self.order.len() && self.lazy.is_some() {
            self.load_next()?; // DEMUXSEEK (SR200): an indexed open reads the next span at the window's end
        }
        let Some(&s) = self.order.get(self.pos) else { return Ok(None) };
        let p = self.packet_of(s)?;
        self.pos += 1;
        Ok(Some(p))
    }

    /// Sample `s`'s packet through this cursor's per-track read-ahead (DEMUX-READ-TABLE SR1476: the paged cursor's too).
    pub(crate) fn packet_of(&mut self, s: crate::Sample) -> Result<crate::Packet, Error> {
        let p = match &self.store {
            Store::Mem(_) => self.packet_at(&s),
            Store::At(src) => {
                let src = alloc::sync::Arc::clone(src);
                let n = s.size as usize;
                if n > READ_AHEAD {
                    self.try_packet_at(&s)?
                } else {
                    if self.win.len() < self.tracks.len() {
                        self.win.resize_with(self.tracks.len(), || (0, Vec::new()));
                    }
                    let end = s.offset.checked_add(n as u64).ok_or(Error::Truncated)?;
                    let one = matches!(self.format, crate::Format::Matroska | crate::Format::WebM);
                    let held = |w: &(u64, Vec<u8>)| s.offset >= w.0 && end <= w.0 + w.1.len() as u64;
                    let track = if one { self.win.iter().position(held).unwrap_or(s.track_index) } else { s.track_index };
                    let coming = if one { self.order.get(self.pos..).unwrap_or(&[]) } else { &[] };
                    let (at, buf) = &mut self.win[track];
                    if s.offset < *at || end > *at + buf.len() as u64 {
                        let mut want = (READ_AHEAD as u64).min(src.len().saturating_sub(s.offset)).max(n as u64) as usize;
                        if one {
                            let fits = |x: &crate::Sample| (x.offset.checked_sub(s.offset)? as usize).checked_add(x.size as usize).filter(|&e| e <= want);
                            want = coming.iter().take(REFILL_LOOK).filter_map(fits).max().unwrap_or(0).max(n);
                        }
                        buf.clear();
                        buf.resize(want, 0);
                        *at = s.offset;
                        if let Err(e) = read_exact(&*src, s.offset, buf) {
                            buf.clear();
                            return Err(e);
                        }
                    }
                    let from = (s.offset - *at) as usize;
                    let t = &self.tracks[s.track_index];
                    let mut data = Vec::with_capacity(t.frame_prefix.len() + n);
                    data.extend_from_slice(&t.frame_prefix);
                    data.extend_from_slice(&buf[from..from + n]);
                    crate::Packet { track: t.id, pts: s.pts, dts: s.dts, duration: s.duration, keyframe: s.keyframe, data, discard_ns: s.discard_ns }
                }
            }
        };
        Ok(p)
    }

    /// The first sample of `track_index` in decode order, borrowed over bytes in hand ([`crate::Demuxer::first_sample`]
    /// exactly), read over a source (from the loaded table, else the first span); `None` when the track has none there.
    pub(crate) fn first_bytes(&self, track_index: usize) -> Result<Option<Cow<'_, [u8]>>, Error> {
        if self.store.mem().is_some() {
            return Ok(self.first_sample(track_index).map(Cow::Borrowed));
        }
        if self.paged() {
            // DEMUX-READ-TABLE (SR1477): the track's first sample read through its pages
            let Some(s) = self.sample(track_index, 0)? else { return Ok(None) };
            let mut v = Vec::new();
            self.read_sample(&s, &mut v)?;
            return Ok(Some(Cow::<[u8]>::Owned(v)).filter(|b| !b.is_empty()));
        }
        let s = match self.order.iter().find(|s| s.track_index == track_index) {
            Some(s) => *s,
            None if self.lazy.is_some() => match self.read_span(0, 0) {
                Ok(per) => match per.get(track_index).and_then(|v| v.first()) {
                    Some(s) => *s,
                    None => return Ok(None),
                },
                Err(e @ Error::Read(_)) => return Err(e),
                Err(_) => return Ok(None),
            },
            None => return Ok(None),
        };
        let mut v = Vec::new();
        self.read_sample(&s, &mut v)?;
        Ok(Some(Cow::<[u8]>::Owned(v)).filter(|b| !b.is_empty()))
    }
}
