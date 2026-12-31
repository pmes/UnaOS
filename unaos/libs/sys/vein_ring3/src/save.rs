// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SAFESAVE: how a UnaOS program writes a person's file. No program has another way.
//!
//! **A save** ([`save`], or [`Saving`] piece by piece). The new contents are written to `.<name>.saving` in the same folder and
//! forced to the disk; that file then takes the name in one step (`SYS_PATH_RENAME`) and the folder is forced too. The file is never
//! written over: whenever the power goes, or the disk refuses, the name has the whole old contents or the whole new. The owner and
//! the grants stay with the name (the kernel's part), the tags are carried here.
//!
//! **Two windows that save one file at one moment.** `.<name>.saving` is locked by the save that writes it. The second waits up to
//! [`BUSY_RETRY_MS`](crate::files::BUSY_RETRY_MS) for it and saves then; after that it answers `EBUSY`, "another window is saving
//! it". A `.saving` file that nobody has locked was left by a cut: the next save of that file removes it.
//!
//! **An append** ([`append`]): one write at the end the file has at that moment, forced to the disk. A cut costs at most the record
//! that was being written. What it may leave of that record is closed by the next append, so that no two records run together.

use crate::files::retry_busy;
use crate::sys::sys;
use alloc::string::String;
use alloc::vec::Vec;
use una_abi::*;

const NAME_MAX: usize = 255;
const TAIL: &str = ".saving";

/// What a save answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Save {
    /// The new contents are on the disk. `tags_lost`: a tag of the old file could not be set on them.
    Saved { tags_lost: bool },
    /// The disk stopped answering at the last step: the file is whole, the old one or the new one.
    InDoubt,
    /// Not saved; the file is what it was.
    Errno(i64),
}

impl Save {
    pub fn is_saved(self) -> bool {
        matches!(self, Save::Saved { .. })
    }
    /// 0, or -errno.
    pub fn code(self) -> i64 {
        match self {
            Save::Saved { .. } => 0,
            Save::InDoubt => EIO,
            Save::Errno(e) => e,
        }
    }
}

/// THE sentence for a save, the same in every program: `Ok` when saved, `Err` when not. `name`: the file's, as the person knows it.
pub fn save_sentence(s: Save, name: &str) -> Result<String, String> {
    let why = match s {
        Save::Saved { tags_lost: false } => return Ok(alloc::format!("Saved {name}.")),
        Save::Saved { tags_lost: true } => return Ok(alloc::format!("Saved {name}, but not all of its tags could be kept.")),
        Save::InDoubt => return Err(alloc::format!("The disk stopped answering. {name} is whole, but it may be the old one: save again.")),
        Save::Errno(EINVAL) => return Err(alloc::format!("Not saved: {name} is not a valid file name.")),
        Save::Errno(EISDIR) => return Err(alloc::format!("Not saved: {name} is a folder.")),
        Save::Errno(EBUSY) => "another window is saving it",
        Save::Errno(EACCES | EPERM) => "you may not write there",
        Save::Errno(ENOSPC) => "the disk is full",
        Save::Errno(ENOMEM) => "there is not enough memory",
        Save::Errno(EAGAIN) => "the disk stayed busy",
        Save::Errno(EIO) => "the disk reported an error",
        Save::Errno(ENOTSUP) => "this disk cannot replace a file safely",
        Save::Errno(e) => return Err(alloc::format!("Not saved: error {e}. {name} is unchanged.")),
    };
    Err(alloc::format!("Not saved: {why}. {name} is unchanged."))
}

/// `path` gets `data`, or keeps what it had. Missing folders are made.
pub fn save(path: &str, data: &[u8]) -> Save {
    let mut s = match Saving::begin(path) {
        Ok(s) => s,
        Err(e) => return Save::Errno(e),
    };
    match s.write_at(0, data) {
        Ok(()) => s.commit(),
        Err(e) => Save::Errno(e),
    }
}

/// `record` at the end of `path` (made when it is not there, with its folders): the file's length after it, or -errno. A record
/// ends with a line break.
pub fn append(path: &str, record: &[u8]) -> Result<u64, i64> {
    append_on(Kernel, path, record)
}

fn append_on<D: Disk>(d: D, path: &str, record: &[u8]) -> Result<u64, i64> {
    let h = made(&d, path, &mut || d.retry(&mut || d.open(path, FILE_O_READ | FILE_O_WRITE | FILE_O_APPEND | FILE_O_CREATE)))?;
    let r = (|| {
        let size = d.size(h)?;
        let mut last = *b"\n";
        if size > 0 && ok(d.retry(&mut || d.read(h, &mut last, size - 1)))? != 1 {
            return Err(EIO);
        }
        let mut all = Vec::new();
        all.try_reserve_exact(record.len() + 1).map_err(|_| ENOMEM)?;
        if last != *b"\n" {
            all.push(b'\n'); // what a cut left of a record
        }
        all.extend_from_slice(record);
        write_all(&d, h, FILE_AT_POS, &all)?;
        ok(d.retry(&mut || d.sync(h)))?;
        d.size(h)
    })();
    d.close(h);
    r
}

/// The folder `path`, with those above it. One that is there is no error.
pub fn folder(path: &str) -> Result<(), i64> {
    made(&Kernel, path, &mut || match Kernel.retry(&mut || Kernel.mkdir(path)) {
        EEXIST => 0,
        r => r,
    })
    .map(|_| ())
}

/// Bytes into a scratch file that nobody needs after the program ends (a cache): written in place, not forced. Never for a person's.
pub fn scratch_write(path: &str, at: u64, data: &[u8]) -> Result<(), i64> {
    let d = Kernel;
    let h = made(&d, path, &mut || d.retry(&mut || d.open(path, FILE_O_WRITE | FILE_O_CREATE)))?;
    let r = write_all(&d, h, at, data);
    d.close(h);
    r
}

/// A save in pieces. Until [`Saving::commit`] the file is what it was, and it stays so when this is dropped without one.
pub struct Saving<D: Disk = Kernel> {
    d: D,
    path: String,
    beside: String,
    h: u64,
    /// `beside` is ours to remove.
    ours: bool,
}

impl Saving {
    pub fn begin(path: &str) -> Result<Saving, i64> {
        Saving::begin_on(Kernel, path)
    }
}

impl<D: Disk> Saving<D> {
    fn begin_on(d: D, path: &str) -> Result<Saving<D>, i64> {
        let beside = beside(path).ok_or(EINVAL)?;
        let mut held = false;
        let r = made(&d, &beside, &mut || {
            d.retry(&mut || {
                held = false;
                make(&d, &beside, &mut held)
            })
        });
        match r {
            Ok(h) => Ok(Saving { d, path: String::from(path), beside, h, ours: true }),
            Err(EAGAIN) if held => Err(EBUSY),
            Err(e) => Err(e),
        }
    }

    pub fn write_at(&mut self, at: u64, data: &[u8]) -> Result<(), i64> {
        write_all(&self.d, self.h, at, data)
    }

    /// How long the new contents are so far.
    pub fn len(&self) -> Result<u64, i64> {
        self.d.size(self.h)
    }

    /// The new contents take the name.
    pub fn commit(mut self) -> Save {
        let (d, h) = (&self.d, self.h);
        let kept = d.carry(&self.path, &self.beside);
        if let Err(e) = ok(d.retry(&mut || d.sync(h))) {
            return Save::Errno(e);
        }
        let r = d.retry(&mut || d.rename(&self.beside, &self.path));
        if r < 0 {
            match d.names(&self.path, h) {
                Ok(true) => {} // it landed all the same
                Ok(false) => return Save::Errno(r),
                Err(_) => {
                    self.ours = false; // it may be the file by now
                    return Save::InDoubt;
                }
            }
        }
        self.ours = false;
        if d.retry(&mut || d.sync(h)) < 0 {
            return Save::InDoubt;
        }
        Save::Saved { tags_lost: !kept }
    }
}

impl<D: Disk> Drop for Saving<D> {
    fn drop(&mut self) {
        if self.ours {
            self.d.retry(&mut || self.d.remove(&self.beside)); // while it is locked, so it is no other save's
        }
        self.d.close(self.h);
    }
}

/// `.<name>.saving` in `path`'s folder. `None`: `path` names no file.
fn beside(path: &str) -> Option<String> {
    let (dir, leaf) = path.split_at(path.rfind('/').map_or(0, |i| i + 1));
    if leaf.is_empty() || leaf == "." || leaf == ".." {
        return None;
    }
    let mut n = leaf.len().min(NAME_MAX - TAIL.len() - 1);
    while !leaf.is_char_boundary(n) {
        n -= 1;
    }
    Some(alloc::format!("{dir}.{}{TAIL}", &leaf[..n]))
}

/// The file `beside`, new, empty and locked: its handle. -EAGAIN: ask again; `held`, because another save has it.
fn make<D: Disk>(d: &D, beside: &str, held: &mut bool) -> i64 {
    let new = d.open(beside, FILE_O_READ | FILE_O_WRITE | FILE_O_CREATE_NEW);
    let h = if new == EEXIST { d.open(beside, FILE_O_READ | FILE_O_WRITE) } else { new };
    if h < 0 {
        return if new == EEXIST && h == ENOENT { EAGAIN } else { h };
    }
    let r = d.lock(h as u64);
    if r < 0 {
        *held = r == EAGAIN;
    } else {
        // The name may have gone to another file between the two calls.
        match d.names(beside, h as u64) {
            Ok(true) if new >= 0 => return h,
            Ok(true) => {
                let gone = d.remove(beside); // a cut left it
                if gone < 0 && gone != ENOENT {
                    d.close(h as u64);
                    return gone;
                }
            }
            Ok(false) => {}
            Err(e) => {
                d.close(h as u64);
                return e;
            }
        }
    }
    d.close(h as u64);
    if r < 0 { r } else { EAGAIN }
}

/// `open`, and once more with the folders of `path` made when one is missing.
fn made<D: Disk>(d: &D, path: &str, open: &mut dyn FnMut() -> i64) -> Result<u64, i64> {
    let mut h = open();
    if h == ENOENT {
        for (i, _) in path.match_indices('/').filter(|&(i, _)| i > 0) {
            let r = d.retry(&mut || d.mkdir(&path[..i]));
            if r < 0 && r != EEXIST && r != EACCES {
                return Err(r);
            }
        }
        h = open();
    }
    ok(h)
}

/// `at` [`FILE_AT_POS`]: at the handle's own place, in one call as far as one call goes.
fn write_all<D: Disk>(d: &D, h: u64, at: u64, data: &[u8]) -> Result<(), i64> {
    let mut done = 0;
    while done < data.len() {
        let piece = &data[done..data.len().min(done + FILE_IO_MAX)];
        let n = ok(d.retry(&mut || d.write(h, piece, if at == FILE_AT_POS { at } else { at + done as u64 })))?;
        if n == 0 || n as usize > piece.len() {
            return Err(EIO);
        }
        done += n as usize;
    }
    Ok(())
}

fn ok(r: i64) -> Result<u64, i64> {
    if r < 0 { Err(r) } else { Ok(r as u64) }
}

/// The calls a save makes: the kernel's, or a disk in memory (the tests).
pub trait Disk {
    fn open(&self, path: &str, flags: u64) -> i64;
    /// Exclusive, -EAGAIN at once when another holds it.
    fn lock(&self, h: u64) -> i64;
    /// Is `path` the file of `h`?
    fn names(&self, path: &str, h: u64) -> Result<bool, i64>;
    fn size(&self, h: u64) -> Result<u64, i64>;
    fn read(&self, h: u64, out: &mut [u8], at: u64) -> i64;
    fn write(&self, h: u64, data: &[u8], at: u64) -> i64;
    /// Everything written before it, and every name.
    fn sync(&self, h: u64) -> i64;
    fn close(&self, h: u64);
    fn rename(&self, from: &str, to: &str) -> i64;
    fn remove(&self, path: &str) -> i64;
    fn mkdir(&self, path: &str) -> i64;
    /// The tags of `from`, when it is there, set on `to`: all of them?
    fn carry(&self, from: &str, to: &str) -> bool;
    /// `call` again while it answers -EAGAIN, within the one bound.
    fn retry(&self, call: &mut dyn FnMut() -> i64) -> i64;
}

/// This system's.
pub struct Kernel;

impl Kernel {
    fn path(n: u64, path: &str) -> i64 {
        sys(n, path.as_ptr() as u64, path.len() as u64, 0, 0)
    }
    fn stat(h: u64) -> Result<FileStat, i64> {
        let mut s = FileStat::default();
        ok(retry_busy(|| sys(SYS_FILE_STAT, h, &mut s as *mut FileStat as u64, FILE_STAT_LEN as u64, 0))).map(|_| s)
    }
}

impl Disk for Kernel {
    fn open(&self, path: &str, flags: u64) -> i64 {
        sys(SYS_FILE_OPEN, path.as_ptr() as u64, path.len() as u64, flags, 0)
    }
    fn lock(&self, h: u64) -> i64 {
        sys(SYS_FILE_LOCK, h, FILE_LOCK_TRY_EXCLUSIVE, 0, 0)
    }
    fn names(&self, path: &str, h: u64) -> Result<bool, i64> {
        let mine = Self::stat(h)?;
        let mut s = FileStat::default();
        match retry_busy(|| sys(SYS_PATH_STAT, path.as_ptr() as u64, path.len() as u64, &mut s as *mut FileStat as u64, FILE_STAT_LEN as u64)) {
            ENOENT => Ok(false),
            r => ok(r).map(|_| (s.id, s.volume) == (mine.id, mine.volume)),
        }
    }
    fn size(&self, h: u64) -> Result<u64, i64> {
        Self::stat(h).map(|s| s.size)
    }
    fn read(&self, h: u64, out: &mut [u8], at: u64) -> i64 {
        sys(SYS_FILE_READ, h, out.as_mut_ptr() as u64, out.len() as u64, at)
    }
    fn write(&self, h: u64, data: &[u8], at: u64) -> i64 {
        sys(SYS_FILE_WRITE, h, data.as_ptr() as u64, data.len() as u64, at)
    }
    fn sync(&self, h: u64) -> i64 {
        sys(SYS_FILE_SYNC, h, 0, 0, 0)
    }
    fn close(&self, h: u64) {
        sys(SYS_FILE_CLOSE, h, 0, 0, 0);
    }
    fn rename(&self, from: &str, to: &str) -> i64 {
        sys(SYS_PATH_RENAME, from.as_ptr() as u64, from.len() as u64, to.as_ptr() as u64, to.len() as u64)
    }
    fn remove(&self, path: &str) -> i64 {
        Self::path(SYS_PATH_REMOVE, path)
    }
    fn mkdir(&self, path: &str) -> i64 {
        Self::path(SYS_FOLDER_MAKE, path)
    }
    fn carry(&self, from: &str, to: &str) -> bool {
        let Ok(rows) = attrs(from.as_bytes()).or_else(|e| if e == ENOENT || e == ENOTSUP { Ok(Vec::new()) } else { Err(e) }) else {
            return false;
        };
        let (mut rest, mut all) = (&rows[..], true);
        while !rest.is_empty() {
            let Some((key, wire, after)) = attr_row(rest) else { return false };
            if !systems_own(key) && set_attr(to.as_bytes(), key, wire) < 0 {
                all = false;
            }
            rest = after;
        }
        all
    }
    fn retry(&self, call: &mut dyn FnMut() -> i64) -> i64 {
        retry_busy(call)
    }
}

/// An attribute the system writes about a file itself: it keeps it with the name, or makes it again.
fn systems_own(key: &[u8]) -> bool {
    use una_abi::attr_keys::{ATTRTIMES, FACTS_MTIME};
    key == b"owner" || key.starts_with(b"grants:") || key == FACTS_MTIME.as_bytes() || key == ATTRTIMES.as_bytes()
}

/// `path`'s attributes as SYS_ATTR_LIST's rows (`[key_len u16][key][value wire]`), or -errno (-ENOTSUP: a volume without
/// attributes; -ERANGE: more than one answer holds).
pub fn attrs(path: &[u8]) -> Result<Vec<u8>, i64> {
    let mut out = Vec::new();
    out.try_reserve_exact(ATTR_OUT_MAX).map_err(|_| ENOMEM)?;
    out.resize(ATTR_OUT_MAX, 0u8);
    let n = ok(retry_busy(|| sys(SYS_ATTR_LIST, path.as_ptr() as u64, path.len() as u64, out.as_mut_ptr() as u64, out.len() as u64)))?;
    out.truncate(n as usize);
    Ok(out)
}

/// The first of [`attrs`]' rows: its key, its value wire, the rows after it.
pub fn attr_row(rows: &[u8]) -> Option<(&[u8], &[u8], &[u8])> {
    let k = u16::from_le_bytes([*rows.first()?, *rows.get(1)?]) as usize;
    let (key, wire) = (rows.get(2..2 + k)?, rows.get(2 + k..)?);
    let (_, _, used) = attr_wire_parse(wire).ok()?;
    Some((key, &wire[..used], &wire[used..]))
}

/// Set attribute `key` of `path` to `wire` (one value wire). 0 or -errno.
pub fn set_attr(path: &[u8], key: &[u8], wire: &[u8]) -> i64 {
    let mut req = alloc::vec![0u8; ATTR_REQ_HDR_LEN + path.len() + key.len() + wire.len()];
    match attr_req_build(path, key, wire, &mut req) {
        Some(n) => retry_busy(|| sys(SYS_ATTR_SET, req.as_ptr() as u64, n as u64, 0, 0)),
        None => EINVAL,
    }
}

#[cfg(test)]
mod tests {
    //! A disk in memory whose k-th call, and every one after it, is refused, or finds the power gone.
    use super::*;
    use alloc::collections::BTreeMap;
    use core::cell::{Cell, RefCell};

    #[derive(Default)]
    struct Mem {
        names: RefCell<BTreeMap<String, usize>>,
        files: RefCell<Vec<Vec<u8>>>,
        /// Each handle's file.
        opened: RefCell<Vec<usize>>,
        /// The handles that hold a lock.
        locked: RefCell<Vec<u64>>,
        calls: Cell<u32>,
        fail_at: Cell<Option<u32>>,
        /// The rename lands and answers an error.
        rename_lies: Cell<bool>,
        asked: Cell<u32>,
    }

    impl Mem {
        fn put(&self, p: &str, b: &[u8]) {
            self.files.borrow_mut().push(b.to_vec());
            self.names.borrow_mut().insert(String::from(p), self.files.borrow().len() - 1);
        }
        fn get(&self, p: &str) -> Option<Vec<u8>> {
            self.names.borrow().get(p).map(|&i| self.files.borrow()[i].clone())
        }
        fn step(&self) -> Result<(), i64> {
            let n = self.calls.get();
            self.calls.set(n + 1);
            if self.fail_at.get().is_some_and(|k| n >= k) { Err(EIO) } else { Ok(()) }
        }
    }

    fn r(f: impl FnOnce() -> Result<i64, i64>) -> i64 {
        f().unwrap_or_else(|e| e)
    }

    impl Mem {
        fn of(&self, h: u64) -> usize {
            self.opened.borrow()[h as usize]
        }
        fn handle(&self, file: usize) -> i64 {
            self.opened.borrow_mut().push(file);
            self.opened.borrow().len() as i64 - 1
        }
    }

    impl Disk for &Mem {
        fn open(&self, p: &str, flags: u64) -> i64 {
            r(|| {
                self.step()?;
                let there = self.names.borrow().get(p).copied();
                match there {
                    Some(_) if flags & FILE_O_CREATE_NEW != 0 => Err(EEXIST),
                    Some(i) => Ok(self.handle(i)),
                    None if flags & (FILE_O_CREATE | FILE_O_CREATE_NEW) != 0 => {
                        self.put(p, b"");
                        let i = self.names.borrow()[p];
                        Ok(self.handle(i))
                    }
                    None => Err(ENOENT),
                }
            })
        }
        fn lock(&self, h: u64) -> i64 {
            if self.locked.borrow().iter().any(|&l| l != h && self.of(l) == self.of(h)) {
                return EAGAIN;
            }
            self.locked.borrow_mut().push(h);
            0
        }
        fn names(&self, p: &str, h: u64) -> Result<bool, i64> {
            self.step()?;
            Ok(self.names.borrow().get(p) == Some(&self.of(h)))
        }
        fn size(&self, h: u64) -> Result<u64, i64> {
            Ok(self.files.borrow()[self.of(h)].len() as u64)
        }
        fn read(&self, h: u64, out: &mut [u8], at: u64) -> i64 {
            out.copy_from_slice(&self.files.borrow()[self.of(h)][at as usize..][..out.len()]);
            out.len() as i64
        }
        fn write(&self, h: u64, data: &[u8], at: u64) -> i64 {
            r(|| {
                self.step()?;
                let f = &mut self.files.borrow_mut()[self.of(h)];
                let at = if at == FILE_AT_POS { f.len() } else { at as usize };
                let n = data.len().min(3); // a short answer is continued
                f.resize(f.len().max(at + n), 0);
                f[at..at + n].copy_from_slice(&data[..n]);
                Ok(n as i64)
            })
        }
        fn sync(&self, _: u64) -> i64 {
            r(|| self.step().map(|()| FILE_SYNC_SENT))
        }
        fn close(&self, h: u64) {
            self.locked.borrow_mut().retain(|&l| l != h);
        }
        fn rename(&self, a: &str, b: &str) -> i64 {
            r(|| {
                self.step()?;
                let i = self.names.borrow_mut().remove(a).ok_or(ENOENT)?;
                self.names.borrow_mut().insert(String::from(b), i);
                if self.rename_lies.get() { Err(EIO) } else { Ok(0) }
            })
        }
        fn remove(&self, p: &str) -> i64 {
            r(|| {
                self.step()?;
                self.names.borrow_mut().remove(p).map(|_| 0).ok_or(ENOENT)
            })
        }
        fn mkdir(&self, _: &str) -> i64 {
            0
        }
        fn carry(&self, _: &str, _: &str) -> bool {
            true
        }
        fn retry(&self, call: &mut dyn FnMut() -> i64) -> i64 {
            for _ in 0..5 {
                self.asked.set(self.asked.get() + 1);
                match call() {
                    EAGAIN => {}
                    r => return r,
                }
            }
            EAGAIN
        }
    }

    fn save_on(m: &Mem, p: &str, data: &[u8]) -> Save {
        match Saving::begin_on(m, p) {
            Err(e) => Save::Errno(e),
            Ok(mut s) => match s.write_at(0, data) {
                Ok(()) => s.commit(),
                Err(e) => Save::Errno(e),
            },
        }
    }

    #[test]
    fn at_every_call_the_name_is_whole_old_or_whole_new() {
        for k in 0.. {
            let m = Mem::default();
            m.put("/d/a", b"old text");
            m.fail_at.set(Some(k));
            let s = save_on(&m, "/d/a", b"new contents");
            let now = m.get("/d/a").unwrap();
            match s {
                Save::Saved { .. } => assert_eq!(now, b"new contents"),
                Save::Errno(_) => assert_eq!(now, b"old text"),
                Save::InDoubt => assert!(now == b"new contents" || now == b"old text"),
            }
            assert!(m.locked.borrow().is_empty());
            if m.calls.get() <= k {
                assert_eq!(s, Save::Saved { tags_lost: false });
                assert_eq!(m.names.borrow().len(), 1);
                return;
            }
            // The next save finds what is left, and nothing stays beside the file.
            m.fail_at.set(None);
            assert!(save_on(&m, "/d/a", b"third").is_saved(), "after {k}");
            assert_eq!((m.get("/d/a").unwrap(), m.names.borrow().len()), (b"third".to_vec(), 1));
        }
    }

    #[test]
    fn a_rename_that_landed_and_answered_an_error_is_saved() {
        let m = Mem::default();
        m.put("a", b"old");
        m.rename_lies.set(true);
        assert!(save_on(&m, "a", b"new").is_saved());
        assert_eq!(m.get("a").unwrap(), b"new");
    }

    #[test]
    fn a_second_window_waits_and_is_then_told() {
        let m = Mem::default();
        m.put("a", b"old");
        let first = Saving::begin_on(&m, "a").ok().unwrap();
        m.asked.set(0);
        assert_eq!(save_on(&m, "a", b"second"), Save::Errno(EBUSY));
        assert_eq!(m.asked.get(), 5);
        assert_eq!(save_sentence(Save::Errno(EBUSY), "a").unwrap_err(), "Not saved: another window is saving it. a is unchanged.");
        assert!(first.commit().is_saved());
        assert!(save_on(&m, "a", b"second").is_saved());
        assert_eq!(m.get("a").unwrap(), b"second");
    }

    #[test]
    fn a_save_dropped_half_way_leaves_nothing() {
        let m = Mem::default();
        m.put("a", b"old");
        let mut s = Saving::begin_on(&m, "a").ok().unwrap();
        s.write_at(0, b"half").unwrap();
        drop(s);
        assert_eq!((m.get("a").unwrap(), m.names.borrow().len()), (b"old".to_vec(), 1));
    }

    #[test]
    fn an_append_closes_a_torn_record() {
        let m = Mem::default();
        assert_eq!(append_on(&m, "log", b"one\n"), Ok(4));
        assert_eq!(append_on(&m, "log", b"two\n"), Ok(8));
        m.put("log", b"one\ntw");
        assert_eq!(append_on(&m, "log", b"three\n"), Ok(13));
        assert_eq!(m.get("log").unwrap(), b"one\ntw\nthree\n");
    }

    #[test]
    fn the_name_beside() {
        assert_eq!(beside("/h/a.txt").unwrap(), "/h/.a.txt.saving");
        assert_eq!(beside("a").unwrap(), ".a.saving");
        assert_eq!((beside("/h/"), beside("/h/.."), beside("")), (None, None, None));
        let long = "é".repeat(127);
        let b = beside(&alloc::format!("/h/{long}")).unwrap();
        assert!(b.len() - 3 <= NAME_MAX && b.ends_with(".saving"));
    }

    #[test]
    fn a_refusal_names_the_file_and_says_it_is_unchanged() {
        for e in [EACCES, ENOSPC, EIO, EAGAIN, ENOTSUP, ENOMEM, EBUSY, -99] {
            let s = save_sentence(Save::Errno(e), "a.txt").unwrap_err();
            assert!(s.starts_with("Not saved: ") && s.ends_with(" a.txt is unchanged."), "{s}");
        }
        assert_eq!(save_sentence(Save::Saved { tags_lost: false }, "a.txt").unwrap(), "Saved a.txt.");
    }
}
