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

use crate::budget::words;
use crate::{budget, sys, Line, FILE_CAP};

/// `FileAt::fault`: the file changed under the open (no errno is positive).
pub const CHANGED: i64 = 1;

/// The blocks one file keeps: a picture's cursors (at most four runs) and the sound's, each in its own place.
const BLOCKS: usize = 8;

/// STRIATABLECAP (SR10301; DEMUXSIZE SR10602, SR10603): no film's length is refused: a long MP4's table stays in the file, a Matroska
/// is held a Cluster at a time. The samples of one its window keeps (229 KB; a minute of film):
const WINDOW: u32 = 1 << 12;
/// and the longest Matroska whose table is built in memory when no Cluster of it can be found by its head.
const EXPANDED_MAX: u64 = 12 << 20;
/// The bytes an open reads of a Matroska film: it is made on the window's thread. (Its sound's own reads 8 MiB more, its picture rate 2.)
const FILM_READ: u64 = 20 << 20;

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
        let d = OpenOptions::default();
        let opts = OpenOptions { head_max: d.head_max.min(room as u64 / 2), by_cluster: true, whole_max: EXPANDED_MAX, window_max: WINDOW, open_read: FILM_READ, ..d };
        let mut h = [0u8; 4];
        if self.at.read_at(0, &mut h).map_err(demux_core::Error::Read)? == 4 && h == [0x1A, 0x45, 0xDF, 0xA3] {
            return Demuxer::open_indexed_at(self.at.clone(), opts);
        }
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

/// The heap sample tables take, by class. `copies`: the demuxers held over one open (`Demuxer::share` clones an expanded
/// table whole; a paged open's stays in the file, each demuxer holding a
/// fragment of a long fragmented film; a Matroska's holds its window of Clusters). `sounds`: the sound decoders held; each collects its
/// track's samples into a list of its own (audio_core container.rs `units_of`), but on a paged open for AAC and for PCM of one size
/// of sample, whose units it asks of the table, and on a Matroska held by Cluster, whose packets it reads as they come.
/// It is asked of an OPEN demuxer: the first table is already allocated when it is admitted.
pub fn table_cost(d: &Demuxer, copies: usize, sounds: usize) -> usize {
    let bytes = |n: u64| usize::try_from(n).ok().and_then(|n| budget::mul(n, core::mem::size_of::<demux_core::Sample>())).map_or(usize::MAX, budget::class);
    let all = d.tracks().iter().fold(0u64, |n, t| n.saturating_add(t.sample_count));
    let table = if d.paged() || d.indexed() { usize::try_from(d.window_bytes()).unwrap_or(usize::MAX) } else { bytes(all) };
    let list = d.audio_track().filter(|_| !d.indexed()).map_or(0, |t| {
        let even = matches!(t.codec, demux_core::Codec::Pcm { .. }) && d.track_index(t.id).is_some_and(|i| d.one_size(i).is_some());
        if even || d.paged() && t.codec == demux_core::Codec::Aac { 0 } else { bytes(t.sample_count) }
    });
    copies.saturating_mul(table).saturating_add(sounds.saturating_mul(list))
}

/// Seek `d` to track `i`'s keyframe at or before `ns`. `Ok(None)`: the track has no keyframe (the cursor at the top).
/// A table or a Cluster that would not read is the `Err`.
pub fn seek(d: &mut Demuxer, i: usize, ns: i64) -> Result<Option<i64>, demux_core::Error> {
    d.try_seek_track(i, ns)
}

/// A read of `file` failed: asked first, for then nothing else that is wrong is to be believed of the file.
fn unread(file: Option<&FileAt>) -> bool {
    file.is_some_and(|f| f.fault() != 0)
}

/// Why a container did not open, for the person: the wire line has the demuxer's own words.
pub fn say(file: Option<&FileAt>, e: &demux_core::Error) -> &'static str {
    use demux_core::Why;
    match e.why() {
        _ if unread(file) => words::OPEN_READ,
        Why::Unread => words::OPEN_READ,
        Why::Memory => words::OPEN_ROOM,
        Why::TooLarge => words::OPEN_LONG,
        Why::TooMany => words::OPEN_PARTS,
        Why::Damaged => words::OPEN_DAMAGED,
        Why::Kind => words::OPEN_OTHER,
        Why::Missing => words::OPEN_NOTHING,
    }
}

/// Why a file that is no container did not open as a sound: whether it is a damaged one, nobody can tell.
pub fn say_bare(file: Option<&FileAt>, why: demux_core::Why) -> &'static str {
    use demux_core::Why;
    match why {
        _ if unread(file) => words::OPEN_READ,
        Why::Unread => words::OPEN_READ,
        Why::Memory => words::OPEN_ROOM,
        _ => words::OPEN_KIND,
    }
}

/// Why a container with no pictures does not open, `say` being what a film would say of its sound.
pub fn say_alone(file: Option<&FileAt>, say: &'static str) -> &'static str {
    match say {
        _ if unread(file) => words::OPEN_READ,
        words::FILM_MUTE | words::SOUND_NOT_FOUND => words::OPEN_NOTHING,
        w => w,
    }
}

/// Why the pictures of a film that was playing stopped.
pub fn say_stop(e: &demux_core::Error) -> &'static str {
    use demux_core::Why;
    match e.why() {
        Why::Unread => words::PICTURES_READ,
        Why::Memory => words::PICTURES_ROOM,
        Why::TooLarge => words::PICTURES_LARGE,
        Why::TooMany => words::PICTURES_PARTS,
        Why::Damaged | Why::Kind | Why::Missing => words::PICTURES_DAMAGED,
    }
}

/// Why the sound of a film does not play.
pub fn say_sound(e: &audio_core::Error) -> &'static str {
    use demux_core::Why;
    match audio_core::container::why(e) {
        Why::Unread => words::SOUND_READ,
        Why::Memory => words::SOUND_ROOM,
        Why::TooLarge => words::SOUND_LARGE,
        Why::TooMany => words::SOUND_PARTS,
        Why::Damaged => words::SOUND_DAMAGED,
        Why::Kind => words::FILM_MUTE,
        Why::Missing => words::SOUND_NOT_FOUND,
    }
}

/// Why a sound that was playing stopped.
pub fn say_sound_stop(e: &audio_core::Error) -> &'static str {
    use demux_core::Why;
    match audio_core::container::why(e) {
        Why::Unread => words::SOUND_STOP_READ,
        Why::Memory => words::SOUND_STOP_ROOM,
        Why::TooLarge => words::SOUND_STOP_LARGE,
        Why::TooMany => words::SOUND_STOP_PARTS,
        Why::Damaged | Why::Kind | Why::Missing => words::SOUND_STOP_DAMAGED,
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
