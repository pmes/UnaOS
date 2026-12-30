// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// STRIAHOME (LEDGER SR10270; DEMUX-READ-SPANS SR1423): ring 3's arm of demux_core's `ReadAt` — a media file is read
// through `SYS_STAT` (its length, once) and `SYS_PATH_READ` at an offset, never held whole. The host's arm is
// `libs/gneiss_pal/src/dsp/file_at.rs`; the contract kept is the same:
//   * `len()` is the length at open. Every block read first asks SYS_STAT: a file whose length, id or mtime moved since the
//     open is refused as `Gone` (`changed`), never read as mixed bytes. (FAT's mtime moves in 2 s steps: a rewrite of the same
//     length inside one step is not seen.)
//   * the kernel's cost is per CALL, not per byte (each one builds the mount table and walks the path: x86 run18 in
//     runs-cut1.txt, whose live leg timed out on demux_core's 512 B peeks), so the file is read in blocks of
//     PATH_IO_MAX, the last BLOCKS of them kept, and every small read and every cursor is answered from those.
//   * a transient refusal is asked again HERE, by sys.rs's ONE rule (`while_busy`), and then is `Gone` with its code:
//     audio_core's decoders do not promise to resume after a failed read, so `Busy` never leaves this file.
//   * the first fault is kept (`FileAt::fault`) and said on the wire, so a sound decoder's wordless `Io` is still named.
// A kernel without SYS_PATH_READ or SYS_STAT (ENOSYS) has the file read whole through the handle verbs, as before: the
// bytes are then the source, and are counted whole by the admission (`Found::cost`).

use alloc::boxed::Box;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, AtomicI64, Ordering};

use demux_core::{Demuxer, OpenOptions, ReadAt, ReadFault};
use una_abi::{ENOSYS, PATH_IO_MAX};

use crate::{budget, sys, Line, FILE_CAP};

/// `FileAt::fault`: the file changed under the open (no errno is positive).
pub const CHANGED: i64 = 1;

/// The blocks one file keeps: a picture's cursors (at most four runs) and the sound's, each in its own place.
const BLOCKS: usize = 8;

/// STRIATABLECAP (SR10301): the most samples a container whose table is built in memory may state: Matroska / WebM and a
/// fragmented MP4 (a progressive MP4's table stays in the file). demux_core allocates that table before an open can be
/// admitted, up to its own TABLE_MAX of 1 GiB; the cloud's `OpenOptions` cap replaces this one when it comes. The file's
/// size bounds a Matroska table (EXPANDED_MAX: the kernel Player's own file limit), the runs' stated counts a fragmented one.
const TABLE_SAMPLES_MAX: u64 = (16 << 20) / core::mem::size_of::<demux_core::Sample>() as u64;
const EXPANDED_MAX: u64 = 96 << 20;

/// The kept blocks, the one read last at the end, and what reading them cost (the closing wire line).
struct BlockCache {
    blocks: Vec<(u64, Vec<u8>)>,
    reads: u64,
    ms: u64,
}

/// One media file, read by path at an offset.
pub struct FileAt {
    path: Vec<u8>,
    at_open: sys::Stat,
    /// The first fault: 0 none, [`CHANGED`], [`sys::SHORT`], or the errno.
    fault: AtomicI64,
    busy: AtomicBool,
    kept: UnsafeCell<BlockCache>,
}

// SAFETY: `kept` is reached only in `read_at` while `busy` is held, and in `drop`, which has the only reference.
unsafe impl Sync for FileAt {}

impl Drop for FileAt {
    fn drop(&mut self) {
        let k = self.kept.get_mut();
        let mut l = Line::new(b":: STRIA: reader path=");
        l.put(&self.path).put(b" blocks=").dec(k.reads as i64).put(b" ms=").dec(k.ms as i64).put(b" ::");
        l.wire();
    }
}

impl FileAt {
    pub fn fault(&self) -> i64 {
        self.fault.load(Ordering::Relaxed)
    }
    fn gone(&self, offset: u64, code: i64) -> ReadFault {
        if self.fault.compare_exchange(0, code, Ordering::Relaxed, Ordering::Relaxed).is_ok() {
            let mut l = Line::new(b":: STRIA: read fault path=");
            l.put(&self.path).put(b" offset=").dec(offset as i64);
            match code {
                CHANGED => l.put(b" code=changed ::"),
                sys::SHORT => l.put(b" code=no-bytes ::"),
                _ => l.put(b" code=").dec(code).put(b" ::"),
            };
            l.wire();
        }
        ReadFault::Gone(match code {
            CHANGED => String::from("the file changed since it was opened"),
            sys::SHORT => alloc::format!("the disk gave no bytes at {}", offset),
            _ => alloc::format!("code {} at byte {}", code, offset),
        })
    }
}

/// What a person is told where a container did not open for `e`: a read that failed comes first, for then nothing it says of the
/// file is to be believed; then a table over the room; else it is the file.
pub fn unopened(file: Option<&FileAt>, e: &demux_core::Error) -> &'static str {
    use crate::budget::words;
    match e {
        _ if file.is_some_and(|f| f.fault() != 0) => words::OPEN_READ,
        demux_core::Error::Read(_) => words::OPEN_READ,
        demux_core::Error::TooBig { .. } => words::OPEN_ROOM,
        _ => words::OPEN_KIND,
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
        // the pictures' worker (ahead.rs) and the sound read one file: the holder may be waiting for the disk
        while self.busy.swap(true, Ordering::Acquire) {
            sys::leave_if_ended();
            sys::sleep_ms(1);
        }
        let r = self.from_kept(unsafe { &mut *self.kept.get() }, offset, buf);
        self.busy.store(false, Ordering::Release);
        r
    }
}

impl FileAt {
    /// The bytes at `offset` (inside the file) out of its block, read first when it is not kept.
    fn from_kept(&self, kept: &mut BlockCache, offset: u64, buf: &mut [u8]) -> Result<usize, ReadFault> {
        let base = offset - offset % PATH_IO_MAX as u64;
        let b = match kept.blocks.iter().position(|b| b.0 == base) {
            Some(i) => kept.blocks.remove(i),
            None => {
                let t = sys::now_ms();
                let mut b = if kept.blocks.len() >= BLOCKS { kept.blocks.remove(0).1 } else { Vec::new() };
                b.resize((self.at_open.size - base).min(PATH_IO_MAX as u64) as usize, 0);
                self.fill(base, &mut b)?;
                kept.reads += 1;
                kept.ms += sys::now_ms().saturating_sub(t);
                (base, b)
            }
        };
        let from = (offset - base) as usize;
        let n = buf.len().min(b.1.len() - from);
        buf[..n].copy_from_slice(&b.1[from..from + n]);
        kept.blocks.push(b);
        Ok(n)
    }
    /// One whole block of the file as it was at open, or the fault.
    fn fill(&self, base: u64, b: &mut [u8]) -> Result<(), ReadFault> {
        match self.fault() {
            0 => {}
            code => return Err(self.gone(base, code)), // it failed for good: not waited for again
        }
        match sys::stat(&self.path) {
            Ok(now) if now == self.at_open => {}
            Ok(_) => return Err(self.gone(base, CHANGED)),
            Err(e) => return Err(self.gone(base, e)),
        }
        let mut n = 0;
        while n < b.len() {
            let at = base + n as u64;
            // no bytes inside the length is a fault of its own (`SHORT`), never a shorter file
            n += sys::read_inside(&self.path, at, &mut b[n..]).map_err(|e| self.gone(at, e))?;
        }
        Ok(())
    }
}

/// A reel already open that an EDL open shares instead of reading again (the self-test's): its path, its demuxer and the
/// file under it, whose fault the open still asks.
pub type Given<'a> = (&'a str, &'a Demuxer, Option<&'a Arc<FileAt>>);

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
    /// `Err(code)`: the stat's refusal, or -E2BIG over [`FILE_CAP`] when the file has to be held whole.
    pub fn new(path: &str) -> Result<Found, i64> {
        let path = Vec::from(path.as_bytes());
        let stat = match sys::stat(&path) {
            Ok(s) => Some(s),
            Err(e) if e == ENOSYS => None,
            Err(e) => return Err(e),
        };
        let whole = match stat {
            None => true,
            Some(s) => s.size > 0 && sys::read_chunk(&path, 0, &mut [0u8; 1]) == ENOSYS,
        };
        if whole && stat.is_some_and(|s| s.size > FILE_CAP as u64) {
            return Err(una_abi::E2BIG);
        }
        Ok(Found { path, stat, whole })
    }
    /// The heap an open takes before any decoder: the sound's cursor, and the kept blocks or the held bytes' class.
    pub fn cost(&self) -> usize {
        let held = if self.whole { budget::class(self.stat.map_or(FILE_CAP, |s| s.size as usize)) } else { BLOCKS * PATH_IO_MAX };
        held.saturating_add(budget::CURSOR)
    }
    /// A file SYS_STAT says holds nothing.
    pub fn empty(&self) -> bool {
        self.stat.is_some_and(|s| s.size == 0)
    }
    pub fn open(self) -> Result<Src, i64> {
        match self.stat {
            Some(at_open) if !self.whole => {
                let f = Arc::new(FileAt { path: self.path, at_open, fault: AtomicI64::new(0), busy: AtomicBool::new(false), kept: UnsafeCell::new(BlockCache { blocks: Vec::new(), reads: 0, ms: 0 }) });
                Ok(Src { at: f.clone(), file: Some(f) })
            }
            _ => Ok(Src { at: Arc::new(sys::read_file(&self.path, FILE_CAP)?), file: None }),
        }
    }
}

impl Src {
    /// The source itself, for a demuxer opened another way (poster.rs).
    pub fn at(&self) -> Arc<dyn ReadAt> {
        self.at.clone()
    }

    /// The file's first bytes (at most `n`).
    pub fn head(&self, n: usize) -> Result<Vec<u8>, String> {
        self.part(0, n)
    }

    /// At most `n` bytes from `from`.
    pub fn part(&self, from: u64, n: usize) -> Result<Vec<u8>, String> {
        let mut b = alloc::vec![0u8; self.at.len().saturating_sub(from).min(n as u64) as usize];
        let mut k = 0;
        while k < b.len() {
            match self.at.read_at(from + k as u64, &mut b[k..]) {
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
        self.table_cap()?;
        let d = OpenOptions::default();
        let opts = OpenOptions { head_max: d.head_max.min(room as u64 / 2), ..d };
        if wav && demux_core::wav::is_wav_at(&*self.at)? {
            return Demuxer::open_wav_at(self.at.clone(), opts);
        }
        Demuxer::open_at(self.at.clone(), opts)
    }

    /// STRIATABLECAP: refuse a table this program will not hold, before demux_core builds it.
    fn table_cap(&self) -> Result<(), demux_core::Error> {
        let get = |at: u64, b: &mut [u8]| -> Result<bool, demux_core::Error> {
            let mut k = 0;
            while k < b.len() {
                match self.at.read_at(at + k as u64, &mut b[k..]).map_err(demux_core::Error::Read)? {
                    0 => return Ok(false),
                    n => k += n,
                }
            }
            Ok(true)
        };
        let too_long = Err(demux_core::Error::Unsupported("its sample table is larger than this program holds"));
        let len = self.at.len();
        let mut h = [0u8; 16];
        if !get(0, &mut h[..8])? {
            return Ok(()); // the demuxer says what is wrong with it
        }
        if h[..4] == [0x1A, 0x45, 0xDF, 0xA3] {
            return if len > EXPANDED_MAX { too_long } else { Ok(()) };
        }
        if &h[4..8] != b"ftyp" {
            return Ok(());
        }
        // the fragments' runs: every `moof` / `traf` / `trun`'s stated count, summed (a run may state samples no byte backs)
        let be = |b: &[u8]| u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as u64;
        let (mut n, mut at, mut ends) = (0u64, 0u64, Vec::new());
        while at + 8 <= len {
            while ends.last().is_some_and(|&e| at >= e) {
                ends.pop();
            }
            if !get(at, &mut h[..8])? {
                break;
            }
            let (mut size, mut head) = (be(&h), 8);
            if size == 1 {
                if !get(at + 8, &mut h[8..16])? {
                    break;
                }
                (size, head) = (be(&h[8..]) << 32 | be(&h[12..]), 16);
            }
            if size < head {
                break; // to the end of the file (0), or not a box
            }
            match &h[4..8] {
                b"moof" | b"traf" if ends.len() < 4 => {
                    ends.push(at.saturating_add(size));
                    at += head;
                    continue;
                }
                b"trun" if !ends.is_empty() => {
                    let mut c = [0u8; 8];
                    if get(at + head, &mut c)? {
                        n += be(&c[4..]);
                    }
                    if n > TABLE_SAMPLES_MAX {
                        return too_long;
                    }
                }
                _ => {}
            }
            at = at.saturating_add(size);
        }
        Ok(())
    }

    /// A bare sound file's decoder, reading forward through this source.
    pub fn sound(&self) -> audio_core::Result<audio_core::Decoder> {
        <audio_core::Decoder as audio_core::AudioDecoder>::open(Box::new(Reader { at: self.at.clone(), pos: 0 }))
    }
}

/// The heap sample tables take, by class. `copies`: the demuxers held over one open (`Demuxer::share` clones an expanded
/// table whole; a paged open's stays in the file and is shared, 0). `sounds`: the sound decoders held; each collects its
/// track's samples into a list of its own, on a paged open too (audio_core container.rs `units_of`).
/// It is asked of an OPEN demuxer: the first table is already allocated, up to STRIATABLECAP's bound, when it is admitted.
pub fn table_cost(d: &Demuxer, copies: usize, sounds: usize) -> usize {
    let bytes = |n: u64| usize::try_from(n).ok().and_then(|n| budget::mul(n, core::mem::size_of::<demux_core::Sample>())).map_or(usize::MAX, budget::class);
    let all = d.tracks().iter().fold(0u64, |n, t| n.saturating_add(t.sample_count));
    let table = if d.paged() { 0 } else { bytes(all) };
    let list = d.audio_track().map_or(0, |t| bytes(t.sample_count));
    copies.saturating_mul(table).saturating_add(sounds.saturating_mul(list))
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
