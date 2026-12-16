// SPDX-License-Identifier: LGPL-3.0-or-later
//! DEMUX-READ-SPANS (LEDGER SR1423): the test sources — a file behind the `ReadAt` contract that never offers its bytes
//! as one slice, counts every call and byte, caps each call (a short read), and fails once at a chosen call.

#![allow(dead_code)]

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use demux_core::{Demuxer, ReadAt, ReadFault};

/// A counting source over bytes in hand.
pub struct Src {
    pub bytes: Vec<u8>,
    /// The most one call returns (a face's per-call ceiling; 1 = every read short).
    pub max: usize,
    /// Fail the call with this index once: `(index, busy)`.
    pub fail_at: Option<(u64, bool)>,
    /// Break the contract at this call: `true` answers more bytes than asked, `false` answers `Ok(0)` inside the length.
    pub lie_at: Option<(u64, bool)>,
    pub calls: AtomicU64,
    pub read: AtomicU64,
    pub biggest_ask: AtomicU64,
}

impl Src {
    pub fn new(bytes: Vec<u8>, max: usize) -> Arc<Src> {
        Arc::new(Src { bytes, max, fail_at: None, lie_at: None, calls: AtomicU64::new(0), read: AtomicU64::new(0), biggest_ask: AtomicU64::new(0) })
    }
    pub fn lying(bytes: Vec<u8>, at: u64, over: bool) -> Arc<Src> {
        Arc::new(Src { bytes, max: usize::MAX, fail_at: None, lie_at: Some((at, over)), calls: AtomicU64::new(0), read: AtomicU64::new(0), biggest_ask: AtomicU64::new(0) })
    }
    pub fn failing(bytes: Vec<u8>, max: usize, at: u64, busy: bool) -> Arc<Src> {
        Arc::new(Src { bytes, max, fail_at: Some((at, busy)), lie_at: None, calls: AtomicU64::new(0), read: AtomicU64::new(0), biggest_ask: AtomicU64::new(0) })
    }
    pub fn calls(&self) -> u64 {
        self.calls.load(Relaxed)
    }
    pub fn read(&self) -> u64 {
        self.read.load(Relaxed)
    }
}

impl ReadAt for Src {
    fn len(&self) -> u64 {
        self.bytes.len() as u64
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<usize, ReadFault> {
        let k = self.calls.fetch_add(1, Relaxed);
        self.biggest_ask.fetch_max(buf.len() as u64, Relaxed);
        if let Some((at, busy)) = self.fail_at {
            if k == at {
                return Err(if busy { ReadFault::Busy(format!("busy at call {k}")) } else { ReadFault::Gone(format!("gone at call {k}")) });
            }
        }
        if let Some((at, over)) = self.lie_at {
            if k == at {
                return Ok(if over { buf.len() + 1 } else { 0 });
            }
        }
        let o = offset as usize;
        if o >= self.bytes.len() {
            return Ok(0);
        }
        let n = buf.len().min(self.max).min(self.bytes.len() - o);
        buf[..n].copy_from_slice(&self.bytes[o..o + n]);
        self.read.fetch_add(n as u64, Relaxed);
        Ok(n)
    }
}

/// The three opens, over bytes and over a source.
#[derive(Clone, Copy, Debug)]
pub enum Kind {
    Open,
    Partial,
    Indexed,
}
pub const KINDS: [Kind; 3] = [Kind::Open, Kind::Partial, Kind::Indexed];

pub fn open_vec(k: Kind, b: Vec<u8>) -> Result<Demuxer, demux_core::Error> {
    match k {
        Kind::Open => Demuxer::open(b),
        Kind::Partial => Demuxer::open_partial(b),
        Kind::Indexed => Demuxer::open_indexed(b),
    }
}
pub fn open_src(k: Kind, s: Arc<Src>) -> Result<Demuxer, demux_core::Error> {
    let o = demux_core::OpenOptions::default();
    match k {
        Kind::Open => Demuxer::open_at(s, o),
        Kind::Partial => Demuxer::open_partial_at(s, o),
        Kind::Indexed => Demuxer::open_indexed_at(s, o),
    }
}

/// Everything an open says, as text: format, tracks (codec, config, colour, edit, ...), the table, the declared
/// duration, the index, every edit list, the survey, and the editor's two reads at a few times on every track.
pub fn dump(d: &Demuxer) -> String {
    let n = d.tracks().len();
    let mut s = format!(
        "{:?}\n{:?}\n{:?}\n{:?}\n{:?}\nindexed={}\n",
        d.format(),
        d.tracks(),
        d.samples(),
        d.declared_duration_ns(),
        d.index(),
        d.indexed()
    );
    for ti in 0..n {
        s += &format!("edits {ti} {:?}\n", d.edit_list(ti));
        for t in [i64::MIN, 0, 40_000_000, 200_000_000, 1_000_000_000, i64::MAX] {
            let reads: Vec<_> = d.samples_from(ti, t).collect();
            s += &format!("key {ti} {t} {:?} {:?}\n", d.keyframe_before(ti, t), reads);
        }
    }
    s + &format!("{:?}", d.survey())
}

/// An open's answer as text: the dump, or the refusal's words.
pub fn answer(r: &Result<Demuxer, demux_core::Error>) -> String {
    match r {
        Ok(d) => dump(d),
        Err(e) => format!("ERR {e}"),
    }
}
