// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Kernel — fs-core
//!
//! NATIVEFILE — what a native program's handle on a file or folder is (`handle.rs` has the table and the calls).
//!
//! It holds a pin on the object (`openobj.rs`), never a path: the file was authorized once, at the open, as the caller, and
//! a rename, a removal or another file under the name does not change what the handle reaches. A write asks the volume's
//! rule again while the file has a name. A disk that is busy is waited for (`diskwait`); -EAGAIN is answered only when
//! nothing was changed.

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::{Acquire, Relaxed, Release}};

use una_abi::*;

use crate::fs::attrsys::errno_of;
use crate::fs::diskflush::{self, Failed, Reached, Which};
use crate::fs::openobj::{self, ObjKey, ObjRef, Pin};
use crate::fs::pathauth::{self, Intent};
use crate::fs::vfs::{DirEnt, Keep, MountTable, NodeKind, VfsError};
use crate::fs::{diskwait, filelock, ns_bump};
use crate::handle::{self, Caller, Object, Turn, Using};

/// One open file or folder.
pub struct OpenFile {
    pub pin: ObjRef,
    read: bool,
    write: bool,
    append: bool,
    dir: AtomicBool,
    /// Moved only by who holds `moving`.
    pos: AtomicU64,
    moving: AtomicU64,
    /// The disk's count of lost writes at the open, or at the last sync ([`diskflush::run_since`]).
    lost: AtomicU32,
    /// What it is to `SYS_FILE_LOCK`.
    locker: filelock::Owner,
    /// A folder's names, last first, from the first [`list`](Self::list) on.
    names: crate::sync::Mutex<Option<Vec<DirEnt>>>,
}

impl Object for OpenFile {
    fn kind(&self) -> u32 {
        if self.is_dir() { FILE_KIND_FOLDER } else { FILE_KIND_FILE }
    }
    fn read(&self, _: &Caller, len: usize, out: &mut dyn FnMut(&[u8]) -> Result<(), i64>) -> Result<usize, i64> {
        self.read_at(FILE_AT_POS, len, out)
    }
    fn write(&self, _: &Caller, data: &[u8]) -> Result<usize, i64> {
        self.write_at(FILE_AT_POS, data)
    }
    fn left(&self, task: u64) {
        Turn::left(&self.moving, task);
        self.locker.left(&self.pin, task);
    }
    fn as_file(&self) -> Option<&OpenFile> {
        Some(self)
    }
}

/// The path a program names, from `/`: absolute as written, or from `base`. `.` and `..` go by the text.
pub fn full_path(base: impl FnOnce() -> String, p: &str) -> Result<String, i64> {
    if p.is_empty() {
        return Err(ENOENT);
    }
    if p.contains('\0') || p.len() > FILE_PATH_MAX {
        return Err(EINVAL);
    }
    let mut parts: Vec<&str> = Vec::new();
    let from = if p.starts_with('/') { String::new() } else { base() };
    for c in from.split('/').chain(p.split('/')) {
        match c {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            c => parts.push(c),
        }
    }
    let mut out = String::from("/");
    out.push_str(&parts.join("/"));
    if out.len() > FILE_PATH_MAX { Err(EINVAL) } else { Ok(out) }
}

/// `exists` and `not-empty` have errnos of their own here: a program must know them from a disk error.
pub fn errno(e: &VfsError) -> i64 {
    match e {
        VfsError::Backend("exists") => EEXIST,
        VfsError::Backend("not-empty") => ENOTEMPTY,
        VfsError::Backend("loop") => EINVAL, // a folder into itself
        VfsError::Backend("two-volumes") => EXDEV,
        e => errno_of(e),
    }
}

/// What a refusal tells `who`: a name that is not there only where the caller may look; and -ENOTDIR for one below a file, which a
/// UnaFS lookup calls absent.
fn told(mt: &MountTable, path: &str, who: &str, e: VfsError) -> i64 {
    match pathauth::absent(mt, path, who, errno(&e)) {
        (ENOENT, true) => ENOTDIR,
        (e, _) => e,
    }
}

/// [`told`] of `name` in the folder `dir`: the nearest thing that is there answers, may the caller read it.
fn told_at(dir: &Pin, name: &str, who: &str, e: VfsError) -> i64 {
    let e = errno(&e);
    if (e != ENOENT && e != ENOTDIR) || who == crate::fs::vfs::KERNEL_PRINCIPAL {
        return e;
    }
    let mut at = name;
    loop {
        match diskwait::run(|| openobj::open_at(dir, at, true, false, who)) {
            Ok(pin) if e == ENOENT && at.len() < name.len() && matches!(diskwait::run(|| openobj::stat_obj(&pin)), Ok((false, ..))) => return ENOTDIR,
            Ok(_) => return e,
            Err(VfsError::NoSuchPath | VfsError::NotADirectory) if !at.is_empty() => at = at.rfind('/').map_or("", |i| &at[..i]),
            Err(VfsError::NoSuchPath) => return ENOENT, // the folder is gone; the caller had it open
            Err(e) if crate::fs::vfs::is_busy(&e) => return EAGAIN,
            Err(_) => return EACCES,
        }
    }
}

/// May `who` do this there? Asked before anything is said about the path (PATHAUTH2 1e).
fn may(mt: &MountTable, path: &str, who: &str, intent: Intent) -> Result<(), i64> {
    diskwait::run(|| pathauth::may_write(mt, path, who, intent)).map_err(|e| if crate::fs::vfs::is_busy(&e) { EAGAIN } else { EACCES })
}

/// Open `path` as `who`: a handle in `row`.
pub fn open(row: usize, path: &str, flags: u64, who: &str) -> Result<u64, i64> {
    let mt = crate::fs::bootdisk::live_table();
    opened(
        row,
        flags,
        || may(&mt, path, who, Intent::Object),
        || mt.create(path, NodeKind::File, who).map(|_| ()),
        |read, write| openobj::open_obj(path, read, write, who),
        |e| told(&mt, path, who, e),
    )
}

/// [`open`] of `name` in the folder that somebody holds; an empty name is that folder.
pub fn open_at(row: usize, dir: &Pin, name: &str, flags: u64, who: &str) -> Result<u64, i64> {
    let mt = crate::fs::bootdisk::live_table();
    opened(
        row,
        flags,
        || Ok(()), // asked of the object, in the hold that finds it
        || if name.is_empty() { Err(VfsError::Backend("exists")) } else { mt.create_at(dir, name, NodeKind::File, who) },
        |read, write| openobj::open_at(dir, name, read, write, who),
        |e| told_at(dir, name, who, e),
    )
}

/// The steps of every open: `may` it be written there, `make` the file, `bind` it (to read, to write), and what the caller is `told`.
fn opened(
    row: usize,
    flags: u64,
    may: impl FnOnce() -> Result<(), i64>,
    make: impl Fn() -> Result<(), VfsError>,
    bind: impl Fn(bool, bool) -> Result<ObjRef, VfsError>,
    told: impl Fn(VfsError) -> i64,
) -> Result<u64, i64> {
    let on = |f: u64| flags & f != 0;
    let (read, write) = (on(FILE_O_READ), on(FILE_O_WRITE));
    if flags & !FILE_O_ALL != 0 || !(read || write) || (!write && flags & !FILE_O_READ != 0) {
        return Err(EINVAL);
    }
    if write {
        may()?;
    }
    let make = || diskwait::run(&make);
    let bind = || diskwait::run(|| bind(read, write));
    let pin = if on(FILE_O_CREATE_NEW) {
        make().map_err(&told)?;
        bind()
    } else {
        // Another program may make or remove the name between two of these steps: then the other one is asked again.
        let mut tries = 0;
        loop {
            match bind() {
                Err(VfsError::NoSuchPath) if on(FILE_O_CREATE) && tries < 16 => {
                    tries += 1;
                    match make() {
                        Ok(()) | Err(VfsError::Backend("exists")) => {}
                        Err(e) => break Err(e),
                    }
                }
                r => break r,
            }
        }
    };
    let pin = pin.map_err(&told)?;
    let file = Arc::new(OpenFile {
        pin,
        read,
        write,
        append: on(FILE_O_APPEND),
        dir: AtomicBool::new(false),
        pos: AtomicU64::new(0),
        moving: AtomicU64::new(0),
        lost: AtomicU32::new(0),
        locker: filelock::Owner::new(),
        names: crate::sync::Mutex::new(None),
    });
    let _using = Using::new(row, file.clone(), Vec::new())?;
    let pin = &file.pin;
    let (dir, size, _) = diskwait::run(|| openobj::stat_obj(pin)).map_err(&told)?;
    file.dir.store(dir, Release);
    if dir && write {
        return Err(EISDIR);
    }
    if write {
        pathauth::changed(&pin.path);
    }
    if on(FILE_O_TRUNCATE) && size != 0 {
        ns_bump(diskwait::run(|| openobj::truncate_obj(pin, 0))).map_err(|e| errno(&e))?;
    }
    file.lost.store(diskflush::mark(disk_of(pin)), Release);
    handle::install(row, file.clone())
}

/// The disk an open file is on.
fn disk_of(pin: &Pin) -> Which {
    match pin.key {
        ObjKey::Native(_) => Which::Root,
        ObjKey::Fat { source, .. } => Which::Of(source),
        ObjKey::Path(_) => Which::All,
    }
}

impl Drop for OpenFile {
    fn drop(&mut self) {
        self.locker.closed(&self.pin); // while the pin keeps the file's number its own
    }
}

impl OpenFile {
    /// The folder it is, for names that start there.
    pub fn folder(&self) -> Option<ObjRef> {
        self.is_dir().then(|| self.pin.clone())
    }

    fn is_dir(&self) -> bool {
        self.dir.load(Acquire)
    }

    /// Up to `len` bytes at `off`, or at the position; `out` takes them, and only then the position moves.
    pub fn read_at(&self, off: u64, len: usize, out: &mut dyn FnMut(&[u8]) -> Result<(), i64>) -> Result<usize, i64> {
        if !self.read {
            return Err(EBADF);
        }
        if self.is_dir() {
            return Err(EISDIR);
        }
        let m = (off == FILE_AT_POS).then(|| Turn::take(&self.moving));
        let at = if m.is_some() { self.pos.load(Relaxed) } else { off };
        let b = diskwait::run(|| openobj::read_obj(&self.pin, at, len.min(FILE_IO_MAX))).map_err(|e| errno(&e))?;
        out(&b)?;
        if m.is_some() {
            self.pos.store(at + b.len() as u64, Relaxed);
        }
        Ok(b.len())
    }

    /// Write `data` at the end (append), or else at `off` or the position. How many bytes went in.
    pub fn write_at(&self, off: u64, data: &[u8]) -> Result<usize, i64> {
        if !self.write {
            return Err(EBADF);
        }
        let data = &data[..data.len().min(FILE_IO_MAX)];
        let m = (off == FILE_AT_POS).then(|| Turn::take(&self.moving));
        if data.is_empty() {
            return Ok(0);
        }
        let (at, n) = if self.append {
            diskwait::run(|| openobj::append_obj(&self.pin, data))
        } else {
            let at = if m.is_some() { self.pos.load(Relaxed) } else { off };
            at.checked_add(data.len() as u64).ok_or(EINVAL)?;
            self.put(at, data).map(|n| (at, n))
        }
        .map_err(|e| errno(&e))?;
        let _ = ns_bump(Ok::<(), ()>(()));
        if m.is_some() {
            self.pos.store(at + n as u64, Relaxed);
        }
        Ok(n)
    }

    fn put(&self, at: u64, data: &[u8]) -> Result<usize, VfsError> {
        // A FAT has no holes: the file is made long enough first.
        if !matches!(self.pin.key, ObjKey::Native(_)) && self.size()? < at {
            diskwait::run(|| openobj::truncate_obj(&self.pin, at))?;
        }
        diskwait::run(|| openobj::write_obj(&self.pin, at, data))
    }

    fn size(&self) -> Result<u64, VfsError> {
        diskwait::run(|| openobj::stat_obj(&self.pin)).map(|s| s.1)
    }

    pub fn seek(&self, off: i64, whence: u64) -> Result<u64, i64> {
        if self.is_dir() {
            if (off, whence) != (0, FILE_SEEK_START) {
                return Err(EINVAL);
            }
            let _m = Turn::take(&self.moving);
            *self.names.lock() = None;
            return Ok(0);
        }
        let _m = Turn::take(&self.moving);
        let from = match whence {
            FILE_SEEK_START => 0,
            FILE_SEEK_CURRENT => self.pos.load(Relaxed),
            FILE_SEEK_END => self.size().map_err(|e| errno(&e))?,
            _ => return Err(EINVAL),
        };
        let to = from.checked_add_signed(off).filter(|t| *t <= i64::MAX as u64).ok_or(EINVAL)?;
        self.pos.store(to, Relaxed);
        Ok(to)
    }

    pub fn set_len(&self, len: u64) -> Result<(), i64> {
        if !self.write {
            return Err(EBADF);
        }
        ns_bump(diskwait::run(|| openobj::truncate_obj(&self.pin, len))).map_err(|e| errno(&e))
    }

    /// `FILE_LOCK_*`.
    pub fn lock(&self, op: u64) -> Result<(), i64> {
        self.locker.ask(&self.pin, op)
    }

    /// The times that `t.flags` names, for whoever may change the object, however it was opened. Which of them the volume kept.
    pub fn set_times(&self, t: &FileTimes) -> Result<u32, i64> {
        let of = |flag: u32, s: u64, ns: u32| match t.flags & flag {
            0 => Ok(None),
            _ if ns >= 1_000_000_000 => Err(EINVAL),
            _ => Ok(Some(s)),
        };
        let (m, a) = (of(STAT_HAS_MTIME, t.modified, t.modified_ns)?, of(STAT_HAS_ACCESSED, t.accessed, t.accessed_ns)?);
        if t.flags & !(STAT_HAS_MTIME | STAT_HAS_ACCESSED) != 0 || t.reserved != 0 {
            return Err(EINVAL);
        }
        if (m, a) == (None, None) {
            return Ok(0);
        }
        if !self.write {
            // Opened to read: the question a writer was asked at its open. An object without a name has no rule to ask.
            let path = diskwait::run(|| openobj::current_path(&self.pin)).map_err(|e| if crate::fs::vfs::is_busy(&e) { EAGAIN } else { EACCES })?;
            may(&crate::fs::bootdisk::live_table(), &path, &self.pin.who, Intent::Object)?;
        }
        let has_form = |s: u64| match self.pin.key {
            ObjKey::Fat { .. } => crate::fs::vfs::fat_when(s).is_some(),
            _ => s != 0, // UnaFS writes "not kept" so
        };
        if ![m, a].into_iter().flatten().all(has_form) {
            return Err(EINVAL);
        }
        ns_bump(diskwait::run(|| openobj::set_times_obj(&self.pin, m, a))).map(|kept| if kept { t.flags } else { 0 }).map_err(|e| match e {
            VfsError::Unsupported => ENOTSUP,
            e => errno(&e),
        })
    }

    /// `FILE_SYNC_*`. A lost write is told once to every handle that was open then.
    pub fn sync(&self) -> Result<i64, i64> {
        let was = self.lost.load(Acquire);
        let mut seen = was;
        let r = diskwait::run(|| match diskflush::run_since(disk_of(&self.pin), &mut seen) {
            Err(Failed::Busy) => Err(VfsError::Backend(crate::fs::vfs::BUSY)),
            r => Ok(r),
        });
        if seen != was {
            self.lost.store(seen, Release);
        }
        match r {
            Ok(Ok(Reached::Medium)) => Ok(FILE_SYNC_MEDIUM),
            Ok(Ok(Reached::Sent)) => Ok(FILE_SYNC_SENT),
            Ok(Err(_)) => Err(EIO),
            Err(e) => Err(errno(&e)),
        }
    }

    /// The next names of the folder, as whole `ListEntry` records of `len` bytes at most.
    pub fn list(&self, len: usize, out: &mut dyn FnMut(&[u8]) -> Result<(), i64>) -> Result<usize, i64> {
        if !self.is_dir() {
            return Err(ENOTDIR);
        }
        if !self.read {
            return Err(EBADF);
        }
        let _m = Turn::take(&self.moving);
        if self.names.lock().is_none() {
            let v = self.names_now()?;
            *self.names.lock() = Some(v);
        }
        let mut b = Vec::new();
        b.try_reserve(len.min(64 * 1024)).map_err(|_| ENOMEM)?;
        let mut n = 0;
        {
            let g = self.names.lock();
            let names = g.as_deref().unwrap_or(&[]);
            for e in names.iter().rev() {
                let size = (LIST_ENTRY_LEN + e.name.len()).next_multiple_of(8);
                if b.len() + size > len.min(64 * 1024) {
                    break;
                }
                let kind = if e.kind == NodeKind::Dir { FILE_KIND_FOLDER } else { FILE_KIND_FILE };
                b.extend_from_slice(&0u64.to_le_bytes());
                b.extend_from_slice(&(size as u16).to_le_bytes());
                b.extend_from_slice(&(e.name.len() as u16).to_le_bytes());
                b.extend_from_slice(&kind.to_le_bytes());
                b.extend_from_slice(e.name.as_bytes());
                b.resize(b.len().next_multiple_of(8), 0);
                n += 1;
            }
            if n == 0 && !names.is_empty() {
                return Err(EINVAL);
            }
        }
        out(&b)?;
        if let Some(v) = self.names.lock().as_mut() {
            v.truncate(v.len() - n);
        }
        Ok(b.len())
    }

    /// The folder's names now, last first, as its opener may see them: from the folder's own object. On a volume whose folders have no
    /// identity here a name is asked by path, and the listing counts only if the path is this folder's before and after it.
    fn names_now(&self) -> Result<Vec<DirEnt>, i64> {
        let mt = crate::fs::bootdisk::live_table();
        match diskwait::run(|| mt.list_at(&self.pin, &self.pin.who)) {
            Err(VfsError::Unsupported) => {}
            r => {
                let mut v = r.map_err(|e| errno(&e))?;
                v.reverse();
                return Ok(v);
            }
        }
        for _ in 0..16 {
            let path = diskwait::run(|| openobj::current_path(&self.pin)).map_err(|e| errno(&e))?;
            let r = diskwait::run(|| mt.list_as(&path, &self.pin.who));
            if diskwait::run(|| openobj::current_path(&self.pin)).is_ok_and(|p| p == path) {
                let mut v = r.map_err(|e| errno(&e))?;
                v.retain(|e| e.name != "." && e.name != "..");
                v.reverse();
                return Ok(v);
            }
        }
        Err(EAGAIN) // somebody renames it all the time
    }

    /// Of the volume it is on.
    pub fn volume_stat(&self) -> Result<VolumeStat, i64> {
        let r = diskwait::run(|| crate::fs::bootdisk::live_table().room_of(&self.pin)).map_err(|e| errno(&e))?;
        Ok(VolumeStat {
            total: r.total,
            free: r.free,
            available: if r.read_only { 0 } else { r.free },
            volume: volume_no(&self.pin),
            block: r.block,
            name_max: 255,
            flags: if r.read_only { VOLUME_READ_ONLY } else { 0 },
            ..VolumeStat::default()
        })
    }

    /// `who` asks: a handle can have come from a program of another principal.
    pub fn stat(&self, who: &str) -> Result<FileStat, i64> {
        stat_pin(&self.pin, who).map_err(|e| errno(&e))
    }
}

/// [`FileStat::volume`].
fn volume_no(pin: &Pin) -> u64 {
    pin.mk.vol ^ (pin.mk.inst as u64).rotate_left(32)
}

fn stat_pin(pin: &Pin, who: &str) -> Result<FileStat, VfsError> {
    let (dir, size, mut modified, mut accessed) = diskwait::run(|| openobj::stat_times_obj(pin))?;
    let mut created = 0;
    if matches!(pin.key, ObjKey::Fat { .. }) {
        let (m, c, a) = diskwait::run(|| openobj::fat_times(pin))?;
        (modified, created, accessed) = ((m != 0).then_some(m), c, a);
    }
    let mut flags = STAT_HAS_ID;
    if modified.is_some() {
        flags |= STAT_HAS_MTIME;
    }
    if created != 0 {
        flags |= STAT_HAS_CREATED;
    }
    if accessed != 0 {
        flags |= STAT_HAS_ACCESSED;
    }
    if let Some(owner) = diskwait::run(|| openobj::owner_obj(pin))? {
        flags |= STAT_HAS_OWNER | if owner == who { STAT_OWNED } else { 0 };
    }
    Ok(FileStat {
        kind: if dir { FILE_KIND_FOLDER } else { FILE_KIND_FILE },
        flags,
        size: if dir { 0 } else { size },
        id: if let ObjKey::Native(id) = pin.key { id } else { openobj::ino(pin) }, // the native one as `SYS_STAT` has it
        volume: volume_no(pin),
        modified: modified.unwrap_or(0),
        created,
        accessed,
        ..FileStat::default()
    })
}

/// What `path` names now, for `who`: the same answer a handle on it gives.
pub fn stat_path(path: &str, who: &str) -> Result<FileStat, i64> {
    let mt = crate::fs::bootdisk::live_table();
    let r = diskwait::run(|| openobj::open_obj(path, true, false, who)).and_then(|pin| stat_pin(&pin, who));
    r.map_err(|e| told(&mt, path, who, e))
}

pub fn folder_make(path: &str, who: &str) -> Result<(), i64> {
    let mt = crate::fs::bootdisk::live_table();
    diskwait::run(|| mt.create(path, NodeKind::Dir, who).map(|_| ())).map_err(|e| told(&mt, path, who, e))
}

pub fn folder_remove(path: &str, who: &str) -> Result<(), i64> {
    let mt = crate::fs::bootdisk::live_table();
    diskwait::run(|| mt.remove_dir(path, who)).map_err(|e| told(&mt, path, who, e))
}

/// Remove a file. Who has it open keeps it (`openobj`).
pub fn remove(path: &str, who: &str) -> Result<(), i64> {
    let mt = crate::fs::bootdisk::live_table();
    diskwait::run(|| mt.unlink(path, who)).map_err(|e| told(&mt, path, who, e))
}

/// [`stat_path`] of `name` in the folder `dir`; an empty name is that folder.
pub fn stat_at(dir: &Pin, name: &str, who: &str) -> Result<FileStat, i64> {
    let r = diskwait::run(|| openobj::open_at(dir, name, true, false, who)).and_then(|pin| stat_pin(&pin, who));
    r.map_err(|e| told_at(dir, name, who, e))
}

pub fn folder_make_at(dir: &Pin, name: &str, who: &str) -> Result<(), i64> {
    let mt = crate::fs::bootdisk::live_table();
    diskwait::run(|| mt.create_at(dir, name, NodeKind::Dir, who)).map_err(|e| told_at(dir, name, who, e))
}

/// Remove a file, or an empty folder.
pub fn remove_at(dir: &Pin, name: &str, folder: bool, who: &str) -> Result<(), i64> {
    let mt = crate::fs::bootdisk::live_table();
    diskwait::run(|| mt.remove_at(dir, name, folder, who)).map_err(|e| told_at(dir, name, who, e))
}

/// [`rename`] between two folders that somebody holds, or [`rename_new`].
pub fn rename_at(from: &Pin, name: &str, to: &Pin, to_name: &str, who: &str, new: bool) -> Result<(), i64> {
    let mt = crate::fs::bootdisk::live_table();
    diskwait::run(|| mt.rename_at(from, name, to, to_name, who, new)).map_err(|e| told_at(from, name, who, e))
}

/// `from` takes the name `to`, which nothing may have, in one step.
pub fn rename_new(from: &str, to: &str, who: &str) -> Result<(), i64> {
    if from == to {
        return Err(stat_path(from, who).map_or_else(|e| e, |_| EEXIST));
    }
    let mt = one_volume(from, to, who)?;
    diskwait::run(|| mt.rename_new(from, to, who)).map_err(|e| told(&mt, from, who, e))
}

/// `from` takes the name `to`, and what had it goes, in one step.
pub fn rename(from: &str, to: &str, who: &str) -> Result<(), i64> {
    if from == to {
        return stat_path(from, who).map(|_| ());
    }
    let mt = one_volume(from, to, who)?;
    match diskwait::run(|| mt.rename_over(from, to, who, who, Keep::Program)) {
        // No such step on this volume: the plain rename, which refuses a name that is taken.
        Err(VfsError::Unsupported) => match diskwait::run(|| mt.rename(from, to, who)) {
            Err(VfsError::Backend("exists")) => Err(ENOTSUP),
            r => r.map_err(|e| told(&mt, from, who, e)),
        },
        r => r.map_err(|e| told(&mt, from, who, e)),
    }
}

/// The volume that a rename by paths stays on.
fn one_volume(from: &str, to: &str, who: &str) -> Result<MountTable, i64> {
    let mt = crate::fs::bootdisk::live_table();
    if to.strip_prefix(from).is_some_and(|r| r.starts_with('/')) {
        return Err(EINVAL); // into itself
    }
    // The two names on two volumes: said only of paths the caller may use.
    if !mt.same_volume(from, to).map_err(|e| told(&mt, from, who, e))? {
        may(&mt, from, who, Intent::Object)?;
        may(&mt, to, who, Intent::Create)?;
        return Err(EXDEV);
    }
    Ok(mt)
}
