// SPDX-License-Identifier: GPL-3.0-or-later
//! CHARTER: Stria — the host face's file arm of demux_core's `ReadAt` (DEMUX-READ-SPANS, LEDGER SR1427): a reel is read
//! through its open file, never into memory whole. The ring-3 face's arm is the bench's (`SYS_STAT` + `SYS_PATH_READ`).
//!
//! The contract kept: `len()` is the file's length AT OPEN and never moves. Every read first asks the open file for its
//! metadata: a file that shrank or grew, or was rewritten in place (its modification time moved), since the open is
//! refused by name as `Gone` — never read as stale or mixed bytes presented as a frame. A file replaced by a rename keeps
//! reading the file that was opened (the inode the handle holds, whole and consistent with its length); the face's watch
//! reopens the new one. `WouldBlock` and `Interrupted` are `Busy` (ask again); every other error is `Gone`, its words kept.

use std::path::Path;
use std::sync::Arc;
use std::time::SystemTime;

use crate::dsp::demux::{ReadAt, ReadFault};

/// One reel's open file.
pub struct FileAt {
    file: std::fs::File,
    len: u64,
    modified: Option<SystemTime>,
}

/// Open `path` as a source demux_core reads through.
pub fn open(path: &Path) -> std::io::Result<Arc<FileAt>> {
    from_file(std::fs::File::open(path)?)
}

/// AMBERTHUMBS (SR1485): a source over a file the caller has ALREADY opened (and checked: Matrix's thumbnail worker
/// opens with `O_NOFOLLOW | O_NONBLOCK` and compares `fstat` with its `lstat`), so the path is never opened twice.
pub fn from_file(file: std::fs::File) -> std::io::Result<Arc<FileAt>> {
    let m = file.metadata()?;
    Ok(Arc::new(FileAt { file, len: m.len(), modified: m.modified().ok() }))
}

/// Fill `buf` from `offset` of `src`, demux_core's own loop rule: `Ok(0)` inside the length, or more bytes than asked,
/// is `Gone` by name; a read past the length is `Gone` too (the caller asked for bytes the source does not hold).
pub fn read_exact(src: &dyn ReadAt, offset: u64, buf: &mut [u8]) -> Result<(), ReadFault> {
    if offset.checked_add(buf.len() as u64).is_none_or(|end| end > src.len()) {
        return Err(ReadFault::Gone(format!("a read of {} B at {offset} runs past the source's {} B", buf.len(), src.len())));
    }
    let mut done = 0;
    while done < buf.len() {
        let ask = buf.len() - done;
        match src.read_at(offset + done as u64, &mut buf[done..])? {
            0 => return Err(ReadFault::Gone(String::from("the source returned no bytes inside its length"))),
            n if n > ask => return Err(ReadFault::Gone(String::from("the source claimed more bytes than asked"))),
            n => done += n,
        }
    }
    Ok(())
}

fn fault(e: std::io::Error) -> ReadFault {
    match e.kind() {
        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::Interrupted => ReadFault::Busy(e.to_string()),
        _ => ReadFault::Gone(e.to_string()),
    }
}

impl ReadAt for FileAt {
    fn len(&self) -> u64 {
        self.len
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<usize, ReadFault> {
        let m = self.file.metadata().map_err(fault)?;
        if m.len() != self.len {
            return Err(ReadFault::Gone(format!("the file changed since it was opened (length {} B, now {} B)", self.len, m.len())));
        }
        if m.modified().ok() != self.modified {
            return Err(ReadFault::Gone(String::from("the file was rewritten since it was opened")));
        }
        if offset >= self.len || buf.is_empty() {
            return Ok(0);
        }
        let n = buf.len().min((self.len - offset) as usize);
        #[cfg(unix)]
        let r = std::os::unix::fs::FileExt::read_at(&self.file, &mut buf[..n], offset);
        #[cfg(windows)]
        let r = std::os::windows::fs::FileExt::seek_read(&self.file, &mut buf[..n], offset);
        r.map_err(fault)
    }
}

// ---- DEMUX-READ-SPANS-PLAYER (LEDGER SR1435): THE one audio_core byte source over a `ReadAt` (named tail block) ----

/// SR1435: the read fault that ended a [`Reader`]'s read, kept by name for its owner: audio_core's `Error::Io` carries
/// no words, so the owner takes them from here when a decode fails.
pub type FaultSlot = Arc<std::sync::Mutex<Option<ReadFault>>>;

/// SR1435: how many times in a row a [`Reader`] asks again after `Busy` before it names the read `Gone` (audio_core's
/// decoders do not promise to resume after a failed read, so a Busy is answered here, never handed to them).
pub const BUSY_RETRIES: u32 = 8;

/// SR1435: the ONE `audio_core::io::Read` over a `ReadAt` (a bare audio file read through its open file, never whole):
/// forward reads at `pos`, `seek` moves `pos`, `len` is the source's. A fault is kept in its [`FaultSlot`] and read
/// as `Error::Io`.
pub struct Reader {
    src: Arc<dyn ReadAt>,
    pos: u64,
    fault: FaultSlot,
}

impl Reader {
    pub fn new(src: Arc<dyn ReadAt>, fault: FaultSlot) -> Reader {
        Reader { src, pos: 0, fault }
    }
}

impl crate::dsp::audio::Read for Reader {
    fn read(&mut self, buf: &mut [u8]) -> crate::dsp::audio::Result<usize> {
        let len = self.src.len();
        if self.pos >= len || buf.is_empty() {
            return Ok(0);
        }
        let n = buf.len().min((len - self.pos) as usize);
        let mut busy = 0;
        let got = loop {
            match self.src.read_at(self.pos, &mut buf[..n]) {
                Ok(0) => break Err(ReadFault::Gone(String::from("the source returned no bytes inside its length"))),
                Ok(k) if k > n => break Err(ReadFault::Gone(String::from("the source claimed more bytes than asked"))),
                Ok(k) => break Ok(k),
                Err(ReadFault::Busy(_)) if busy < BUSY_RETRIES => busy += 1,
                Err(ReadFault::Busy(w)) => break Err(ReadFault::Gone(format!("busy {} times in a row: {w}", BUSY_RETRIES + 1))),
                Err(e) => break Err(e),
            }
        };
        match got {
            Ok(k) => {
                self.pos += k as u64;
                Ok(k)
            }
            Err(f) => {
                if let Ok(mut s) = self.fault.lock() {
                    *s = Some(f);
                }
                Err(crate::dsp::audio::Error::Io)
            }
        }
    }
    fn seek(&mut self, off: u64) -> crate::dsp::audio::Result<bool> {
        self.pos = off.min(self.src.len());
        Ok(true)
    }
    fn len(&self) -> Option<u64> {
        Some(self.src.len())
    }
}
