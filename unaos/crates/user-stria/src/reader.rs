// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// STRIAHOME (LEDGER SR10270; DEMUX-READ-SPANS SR1423): ring 3's arm of demux_core's `ReadAt` — a media file is read
// through `SYS_STAT` (its length, once) and `SYS_PATH_READ` at an offset, never held whole. The host's arm is
// `libs/gneiss_pal/src/dsp/file_at.rs`; the contract kept is the same:
//   * `len()` is the length at open. Every read first asks SYS_STAT: a file whose length, id or mtime moved since the
//     open is refused as `Gone` (`changed`), never read as mixed bytes. (FAT's mtime moves in 2 s steps: a rewrite of the same
//     length inside one step is not seen.)
//   * a transient refusal is asked again HERE, by sys.rs's ONE rule (READ_RETRIES), and then is `Gone` with its code:
//     audio_core's decoders do not promise to resume after a failed read, so `Busy` never leaves this file.
//   * the first fault is kept (`FileAt::fault`) and said on the wire, so a sound decoder's wordless `Io` is still named.
// A kernel without SYS_PATH_READ or SYS_STAT (ENOSYS) has the file read whole through the handle verbs, as before: the
// bytes are then the source, and are counted whole by the admission (`Found::cost`).

use alloc::boxed::Box;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicI64, Ordering};

use demux_core::{Demuxer, OpenOptions, ReadAt, ReadFault};
use una_abi::ENOSYS;

use crate::{budget, sys, Line, FILE_CAP};

/// `FileAt::fault`: the file changed under the open (no errno is positive).
pub const CHANGED: i64 = 1;

/// One media file, read by path at an offset.
pub struct FileAt {
    path: Vec<u8>,
    at_open: sys::Stat,
    /// The first fault: 0 none, [`CHANGED`], or the errno.
    fault: AtomicI64,
}

impl FileAt {
    pub fn fault(&self) -> i64 {
        self.fault.load(Ordering::Relaxed)
    }
    fn gone(&self, offset: u64, code: i64) -> ReadFault {
        if self.fault.compare_exchange(0, code, Ordering::Relaxed, Ordering::Relaxed).is_ok() {
            let mut l = Line::new(b":: STRIA: read fault path=");
            l.put(&self.path).put(b" offset=").dec(offset as i64);
            if code == CHANGED { l.put(b" code=changed ::") } else { l.put(b" code=").dec(code).put(b" ::") };
            l.wire();
        }
        ReadFault::Gone(if code == CHANGED { String::from("the file changed since it was opened") } else { alloc::format!("code {} at byte {}", code, offset) })
    }
}

impl ReadAt for FileAt {
    fn len(&self) -> u64 {
        self.at_open.size
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<usize, ReadFault> {
        if offset >= self.at_open.size || buf.is_empty() {
            return Ok(0);
        }
        match sys::stat(&self.path) {
            Ok(now) if now == self.at_open => {}
            Ok(_) => return Err(self.gone(offset, CHANGED)),
            Err(e) => return Err(self.gone(offset, e)),
        }
        let n = buf.len().min((self.at_open.size - offset) as usize);
        match sys::read_chunk(&self.path, offset, &mut buf[..n]) {
            k if k > 0 => Ok(k as usize),
            0 => Err(self.gone(offset, una_abi::EIO)), // no bytes inside the length: never a shorter file
            e => Err(self.gone(offset, e)),
        }
    }
}

/// A file found by its path and not yet read: what an open is admitted by.
pub struct Found {
    path: Vec<u8>,
    stat: Option<sys::Stat>,
    whole: bool,
}

/// An opened source: what demux_core and audio_core read through.
#[derive(Clone)]
pub struct Src {
    pub at: Arc<dyn ReadAt>,
    /// The read-at arm (`None`: the bytes are held whole).
    pub file: Option<Arc<FileAt>>,
}

impl Found {
    /// `Err(code)`: the stat's refusal, or -E2BIG over [`FILE_CAP`].
    pub fn new(path: &str) -> Result<Found, i64> {
        let path = Vec::from(path.as_bytes());
        let stat = match sys::stat(&path) {
            Ok(s) if s.size > FILE_CAP as u64 => return Err(una_abi::E2BIG),
            Ok(s) => Some(s),
            Err(e) if e == ENOSYS => None,
            Err(e) => return Err(e),
        };
        let whole = match stat {
            None => true,
            Some(s) => s.size > 0 && sys::read_chunk(&path, 0, &mut [0u8; 1]) == ENOSYS,
        };
        Ok(Found { path, stat, whole })
    }
    /// The heap an open takes before any decoder: the sound's cursor and, when the bytes are held, their class.
    pub fn cost(&self) -> usize {
        let held = if self.whole { budget::class(self.stat.map_or(FILE_CAP, |s| s.size as usize)) } else { 0 };
        held.saturating_add(budget::CURSOR)
    }
    /// A file SYS_STAT says holds nothing.
    pub fn empty(&self) -> bool {
        self.stat.is_some_and(|s| s.size == 0)
    }
    pub fn open(self) -> Result<Src, i64> {
        match self.stat {
            Some(at_open) if !self.whole => {
                let f = Arc::new(FileAt { path: self.path, at_open, fault: AtomicI64::new(0) });
                Ok(Src { at: f.clone(), file: Some(f) })
            }
            _ => Ok(Src { at: Arc::new(sys::read_file(&self.path, FILE_CAP)?), file: None }),
        }
    }
}

impl Src {
    /// The file's first bytes (at most `n`).
    pub fn head(&self, n: usize) -> Result<Vec<u8>, String> {
        let mut b = alloc::vec![0u8; n.min(self.at.len() as usize)];
        let mut k = 0;
        while k < b.len() {
            match self.at.read_at(k as u64, &mut b[k..]) {
                Ok(0) => break,
                Ok(g) => k += g,
                Err(e) => return Err(alloc::format!("{}", e)),
            }
        }
        b.truncate(k);
        Ok(b)
    }

    /// The container's demuxer over this source, no header element over half of `room` read whole (`TooBig` names it).
    /// `wav`: a RIFF/WAVE file opens as demux_core's one-track PCM table (a reel; the film road plays it bare).
    pub fn demux(&self, room: usize, wav: bool) -> Result<Demuxer, demux_core::Error> {
        let d = OpenOptions::default();
        let opts = OpenOptions { head_max: d.head_max.min(room as u64 / 2), ..d };
        if wav && demux_core::wav::is_wav_at(&*self.at)? {
            return Demuxer::open_wav_at(self.at.clone(), opts);
        }
        Demuxer::open_at(self.at.clone(), opts)
    }

    /// A bare sound file's decoder, reading forward through this source.
    pub fn sound(&self) -> audio_core::Result<audio_core::Decoder> {
        <audio_core::Decoder as audio_core::AudioDecoder>::open(Box::new(Reader { at: self.at.clone(), pos: 0 }))
    }
}

/// The heap a demuxer's expanded sample table takes, by class: 0 on a paged open (the table is read where it lies).
pub fn table_cost(d: &Demuxer) -> usize {
    if d.paged() {
        return 0;
    }
    let n = d.tracks().iter().fold(0u64, |n, t| n.saturating_add(t.sample_count));
    usize::try_from(n).ok().and_then(|n| budget::mul(n, core::mem::size_of::<demux_core::Sample>())).map_or(usize::MAX, budget::class)
}

/// Seek `d` to track `i`'s keyframe at or before `ns`. `Ok(None)`: the track has no keyframe (the cursor at the top).
/// demux_core's `seek_track` answers `None` for a table read that failed too, and leaves the cursor: that is the `Err`.
pub fn seek(d: &mut Demuxer, i: usize, ns: i64) -> Result<Option<i64>, demux_core::Error> {
    if let Some(k) = d.seek_track(i, ns) {
        return Ok(Some(k));
    }
    match d.keyframe_at_or_before(i, ns)? {
        None => {
            d.rewind();
            Ok(None)
        }
        Some(_) => Err(demux_core::Error::Read(ReadFault::Gone(String::from("the seek's table read failed")))),
    }
}

/// audio_core's byte source over a [`ReadAt`] (the host's is `file_at::Reader`, std). A fault is `Io` there; its words
/// are the source's (`FileAt::fault`).
struct Reader {
    at: Arc<dyn ReadAt>,
    pos: u64,
}

impl audio_core::Read for Reader {
    fn read(&mut self, buf: &mut [u8]) -> audio_core::Result<usize> {
        let n = self.at.read_at(self.pos, buf).map_err(|_| audio_core::Error::Io)?;
        self.pos += n as u64;
        Ok(n)
    }
    fn seek(&mut self, off: u64) -> audio_core::Result<bool> {
        self.pos = off.min(self.at.len());
        Ok(true)
    }
    fn len(&self) -> Option<u64> {
        Some(self.at.len())
    }
}
