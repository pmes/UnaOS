//! UnaOS files, over the kernel's whole-path calls (`SYS_STAT`, `SYS_PATH_READ`, `SYS_PATH_WRITE`).
//!
//! There is no open-file handle behind a `File`: it is a path, a position and what it was opened
//! for. A file renamed or replaced while open is found by its name again. What the kernel cannot do
//! is answered "unsupported" here: making or removing a folder, cutting a file to a length other
//! than zero, links, locks, permissions, setting times, a flush to the disk that can be waited for,
//! and a rename onto a file that exists (`AlreadyExists`).
use unaos_abi::*;

use crate::ffi::OsString;
use crate::fmt;
use crate::fs::TryLockError;
use crate::io::{self, BorrowedCursor, IoSlice, IoSliceMut, SeekFrom};
use crate::path::{Path, PathBuf};
use crate::sync::Arc;
use crate::sync::atomic::Ordering::Relaxed;
use crate::sync::atomic::{Atomic, AtomicU64};
pub use crate::sys::fs::common::{Dir, ExtraHomeDirs, ExtraMediaDirs, copy, exists};
use crate::sys::pal::path::{Abs, absolute};
use crate::sys::pal::{call, cvt, os_err, retry_busy, unsupported, unsupported_err};
use crate::sys::time::SystemTime;

fn request(path: &str, flags: u16, offset: u64, data: &[u8]) -> Vec<u8> {
    let mut q = Vec::with_capacity(PATH_IO_HDR_LEN + path.len() + data.len());
    q.extend_from_slice(&(path.len() as u16).to_le_bytes());
    q.extend_from_slice(&flags.to_le_bytes());
    q.extend_from_slice(&0u32.to_le_bytes());
    q.extend_from_slice(&offset.to_le_bytes());
    q.extend_from_slice(path.as_bytes());
    q.extend_from_slice(data);
    q
}

fn read_call(path: &str, flags: u16, offset: u64, out: &mut [u8]) -> io::Result<usize> {
    let q = request(path, flags, offset, &[]);
    let cap = out.len().min(PATH_IO_MAX);
    // SAFETY: `q` is readable and `out` writable for the lengths given.
    let r = retry_busy(|| unsafe {
        call(SYS_PATH_READ, q.as_ptr() as u64, q.len() as u64, out.as_mut_ptr() as u64, cap as u64)
    });
    cvt(r).map(|n| n as usize)
}

/// One write request. The answer is the raw one: `File::write` looks at the errno.
fn write_call(path: &str, flags: u16, offset: u64, data: &[u8]) -> i64 {
    let q = request(path, flags, offset, data);
    // SAFETY: `q` is readable for its length.
    let once = || unsafe { call(SYS_PATH_WRITE, q.as_ptr() as u64, q.len() as u64, 0, 0) };
    // A rename or unlink that landed but answered "busy" must not be asked twice.
    if flags & (PATH_W_RENAME | PATH_W_UNLINK) != 0 { once() } else { retry_busy(once) }
}

fn stat_call(path: &str) -> io::Result<FileAttr> {
    let mut s = UserStat::default();
    // SAFETY: `path` is readable for its length and `s` is a writable UserStat.
    cvt(retry_busy(|| unsafe {
        call(SYS_STAT, path.as_ptr() as u64, path.len() as u64, (&raw mut s) as u64, 0)
    }))?;
    Ok(FileAttr {
        size: s.size,
        kind: FileType { dir: s.kind == 1 },
        modified: (s.flags & STAT_HAS_MTIME != 0).then(|| SystemTime::from_unix(s.mtime)),
    })
}

fn stat_abs(abs: &Abs) -> io::Result<FileAttr> {
    let a = stat_call(&abs.path)?;
    if abs.folder && !a.kind.dir { Err(os_err(ENOTDIR)) } else { Ok(a) }
}

/// Make the empty file `path`, or `AlreadyExists`, in one step: an empty file under a random name
/// beside it, renamed to `path`, which the kernel refuses when `path` is there. Volumes without
/// rename answer `Unsupported`.
fn create_absent(path: &str) -> io::Result<()> {
    if exists(Path::new(path))? {
        return Err(os_err(EEXIST));
    }
    let mut r = [0u8; 8];
    crate::sys::random::fill_bytes(&mut r);
    let folder = &path[..path.rfind('/').map_or(0, |i| i + 1)];
    let temp = format!("{folder}.new-{:016x}", u64::from_ne_bytes(r));
    if temp.len() > PATH_IO_PATH_MAX {
        return Err(io::const_error!(
            io::ErrorKind::InvalidFilename,
            "the folder's path leaves no room to create a file safely",
        ));
    }
    cvt(write_call(&temp, PATH_W_TRUNC, 0, &[]))?;
    match cvt(write_call(&temp, PATH_W_RENAME, 0, path.as_bytes())) {
        Ok(_) => Ok(()),
        Err(e) => {
            write_call(&temp, PATH_W_UNLINK, 0, &[]);
            Err(e)
        }
    }
}

/// Zeros from `from` up to `to`, as a file grown past its end reads.
fn fill_zeros(path: &str, mut from: u64, to: u64) -> io::Result<()> {
    let zeros = vec![0u8; (to - from).min(PATH_IO_MAX as u64) as usize];
    while from < to {
        let n = (to - from).min(zeros.len() as u64) as usize;
        match cvt(write_call(path, 0, from, &zeros[..n]))? {
            0 => return Err(io::Error::WRITE_ALL_EOF),
            w => from += w,
        }
    }
    Ok(())
}

pub struct File(Arc<Open>);

/// Shared by a `File` and its `try_clone`s, which share one position.
struct Open {
    path: String,
    pos: Atomic<u64>,
    read: bool,
    write: bool,
    append: bool,
}

#[derive(Clone)]
pub struct FileAttr {
    size: u64,
    kind: FileType,
    modified: Option<SystemTime>,
}

pub struct ReadDir {
    root: PathBuf,
    names: crate::vec::IntoIter<String>,
}

pub struct DirEntry {
    root: PathBuf,
    name: String,
    kind: FileType,
}

#[derive(Clone, Debug)]
pub struct OpenOptions {
    read: bool,
    write: bool,
    append: bool,
    truncate: bool,
    create: bool,
    create_new: bool,
}

#[derive(Copy, Clone, Debug, Default)]
pub struct FileTimes {}

/// The kernel reports no permissions and has no read-only mark, so this always says "not
/// read-only".
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct FilePermissions {
    readonly: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct FileType {
    dir: bool,
}

#[derive(Debug)]
pub struct DirBuilder {}

impl FileAttr {
    pub fn size(&self) -> u64 {
        self.size
    }

    pub fn perm(&self) -> FilePermissions {
        FilePermissions { readonly: false }
    }

    pub fn file_type(&self) -> FileType {
        self.kind
    }

    pub fn modified(&self) -> io::Result<SystemTime> {
        self.modified.ok_or(io::const_error!(
            io::ErrorKind::Unsupported,
            "this volume keeps no modification time for the file",
        ))
    }

    pub fn accessed(&self) -> io::Result<SystemTime> {
        unsupported()
    }

    pub fn created(&self) -> io::Result<SystemTime> {
        unsupported()
    }
}

impl FilePermissions {
    pub fn readonly(&self) -> bool {
        self.readonly
    }

    pub fn set_readonly(&mut self, readonly: bool) {
        self.readonly = readonly;
    }
}

impl FileTimes {
    pub fn set_accessed(&mut self, _t: SystemTime) {}
    pub fn set_modified(&mut self, _t: SystemTime) {}
}

impl FileType {
    pub fn is_dir(&self) -> bool {
        self.dir
    }

    pub fn is_file(&self) -> bool {
        !self.dir
    }

    pub fn is_symlink(&self) -> bool {
        false
    }
}

impl ReadDir {
    pub fn dir(&self) -> io::Result<Dir> {
        Dir::open_for_traversal(&self.root)
    }
}

impl fmt::Debug for ReadDir {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.root, f)
    }
}

impl Iterator for ReadDir {
    type Item = io::Result<DirEntry>;

    fn next(&mut self) -> Option<io::Result<DirEntry>> {
        let mut name = self.names.next()?;
        let dir = name.ends_with('/');
        if dir {
            name.pop();
        }
        Some(Ok(DirEntry { root: self.root.clone(), name, kind: FileType { dir } }))
    }
}

impl DirEntry {
    pub fn path(&self) -> PathBuf {
        self.root.join(&self.name)
    }

    pub fn file_name(&self) -> OsString {
        OsString::from(&self.name)
    }

    pub fn metadata(&self) -> io::Result<FileAttr> {
        stat(&self.path())
    }

    pub fn file_type(&self) -> io::Result<FileType> {
        Ok(self.kind)
    }
}

impl OpenOptions {
    pub fn new() -> OpenOptions {
        OpenOptions {
            read: false,
            write: false,
            append: false,
            truncate: false,
            create: false,
            create_new: false,
        }
    }

    pub fn read(&mut self, read: bool) {
        self.read = read;
    }
    pub fn write(&mut self, write: bool) {
        self.write = write;
    }
    pub fn append(&mut self, append: bool) {
        self.append = append;
    }
    pub fn truncate(&mut self, truncate: bool) {
        self.truncate = truncate;
    }
    pub fn create(&mut self, create: bool) {
        self.create = create;
    }
    pub fn create_new(&mut self, create_new: bool) {
        self.create_new = create_new;
    }

    /// The combinations std documents as errors.
    fn check(&self) -> io::Result<()> {
        let writing = self.write || self.append;
        let making = self.truncate || self.create || self.create_new;
        if !(self.read || writing)
            || (making && !writing)
            || (self.append && self.truncate && !self.create_new)
        {
            return Err(os_err(EINVAL));
        }
        Ok(())
    }
}

impl File {
    pub fn open(path: &Path, opts: &OpenOptions) -> io::Result<File> {
        opts.check()?;
        let abs = absolute(path)?;
        let writing = opts.write || opts.append;
        if writing && abs.folder {
            return Err(os_err(EISDIR));
        }
        let path = &*abs.path;
        let mut fresh = false;
        if opts.create_new {
            create_absent(path)?;
            fresh = true;
        } else {
            match stat_abs(&abs) {
                Ok(_) => {}
                Err(e) if e.kind() == io::ErrorKind::NotFound && opts.create => {
                    match create_absent(path) {
                        Ok(()) => fresh = true,
                        // Another program made it since the question: it is an existing file now.
                        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                        // No rename on this volume. TRUNC creates too, but would empty a file made
                        // in between.
                        Err(e) if e.kind() == io::ErrorKind::Unsupported => {
                            cvt(write_call(path, PATH_W_TRUNC, 0, &[]))?;
                            fresh = true;
                        }
                        Err(e) => return Err(e),
                    }
                }
                Err(e) => return Err(e),
            }
        }
        // Ask for each right now, so a refusal is `open`'s and not the first read's or write's.
        if writing && !fresh {
            let flags = if opts.truncate { PATH_W_TRUNC } else { 0 };
            cvt(write_call(path, flags, 0, &[]))?;
        }
        if opts.read {
            match read_call(path, 0, 0, &mut [0u8; 1]) {
                Ok(_) => {}
                // A folder may be opened for reading, as elsewhere; its bytes may not be read.
                Err(e) if e.kind() == io::ErrorKind::IsADirectory && !writing => {}
                Err(e) => return Err(e),
            }
        }
        Ok(File(Arc::new(Open {
            path: abs.path,
            pos: AtomicU64::new(0),
            read: opts.read,
            write: writing,
            append: opts.append,
        })))
    }

    pub fn file_attr(&self) -> io::Result<FileAttr> {
        stat_call(&self.0.path)
    }

    /// The kernel has no call that says "it is on the disk now", so this cannot promise it.
    pub fn fsync(&self) -> io::Result<()> {
        unsupported()
    }

    pub fn datasync(&self) -> io::Result<()> {
        unsupported()
    }

    pub fn lock(&self) -> io::Result<()> {
        unsupported()
    }

    pub fn lock_shared(&self) -> io::Result<()> {
        unsupported()
    }

    pub fn try_lock(&self) -> Result<(), TryLockError> {
        Err(TryLockError::Error(unsupported_err()))
    }

    pub fn try_lock_shared(&self) -> Result<(), TryLockError> {
        Err(TryLockError::Error(unsupported_err()))
    }

    pub fn unlock(&self) -> io::Result<()> {
        unsupported()
    }

    /// To nothing, or longer. The kernel cannot cut a file in the middle.
    pub fn truncate(&self, size: u64) -> io::Result<()> {
        if !self.0.write {
            return Err(os_err(EINVAL));
        }
        let now = stat_call(&self.0.path)?.size;
        match size {
            s if s == now => Ok(()),
            0 => cvt(write_call(&self.0.path, PATH_W_TRUNC, 0, &[])).map(drop),
            s if s > now => fill_zeros(&self.0.path, now, s),
            _ => unsupported(),
        }
    }

    pub fn read(&self, buf: &mut [u8]) -> io::Result<usize> {
        if !self.0.read {
            return Err(os_err(EBADF));
        }
        if buf.is_empty() {
            return Ok(0);
        }
        let pos = self.0.pos.load(Relaxed);
        let n = read_call(&self.0.path, 0, pos, buf)?;
        self.0.pos.store(pos + n as u64, Relaxed);
        Ok(n)
    }

    pub fn read_vectored(&self, bufs: &mut [IoSliceMut<'_>]) -> io::Result<usize> {
        io::default_read_vectored(|b| self.read(b), bufs)
    }

    pub fn is_read_vectored(&self) -> bool {
        false
    }

    pub fn read_buf(&self, cursor: BorrowedCursor<'_, u8>) -> io::Result<()> {
        io::default_read_buf(|b| self.read(b), cursor)
    }

    /// Appending asks for the size and then writes there: two calls, so two programs appending to
    /// one file at the same moment can write over each other.
    pub fn write(&self, buf: &[u8]) -> io::Result<usize> {
        let f = &*self.0;
        if !f.write {
            return Err(os_err(EBADF));
        }
        if buf.is_empty() {
            return Ok(0);
        }
        let pos = if f.append { stat_call(&f.path)?.size } else { f.pos.load(Relaxed) };
        let part = &buf[..buf.len().min(PATH_IO_MAX)];
        let mut r = write_call(&f.path, 0, pos, part);
        if r == EINVAL {
            // The kernel refuses a write that starts past the end; std's rule is that the gap reads
            // as zeros.
            let size = stat_call(&f.path)?.size;
            if size < pos {
                fill_zeros(&f.path, size, pos)?;
                r = write_call(&f.path, 0, pos, part);
            }
        }
        let n = cvt(r)?;
        f.pos.store(pos + n, Relaxed);
        Ok(n as usize)
    }

    pub fn write_vectored(&self, bufs: &[IoSlice<'_>]) -> io::Result<usize> {
        io::default_write_vectored(|b| self.write(b), bufs)
    }

    pub fn is_write_vectored(&self) -> bool {
        false
    }

    /// Nothing is held back in the program.
    pub fn flush(&self) -> io::Result<()> {
        Ok(())
    }

    pub fn seek(&self, to: SeekFrom) -> io::Result<u64> {
        let pos = match to {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::Current(d) => self.0.pos.load(Relaxed).checked_add_signed(d),
            SeekFrom::End(d) => stat_call(&self.0.path)?.size.checked_add_signed(d),
        };
        let pos = pos.ok_or(os_err(EINVAL))?;
        self.0.pos.store(pos, Relaxed);
        Ok(pos)
    }

    pub fn size(&self) -> Option<io::Result<u64>> {
        Some(self.file_attr().map(|a| a.size))
    }

    pub fn tell(&self) -> io::Result<u64> {
        Ok(self.0.pos.load(Relaxed))
    }

    pub fn duplicate(&self) -> io::Result<File> {
        Ok(File(Arc::clone(&self.0)))
    }

    pub fn set_permissions(&self, perm: FilePermissions) -> io::Result<()> {
        if perm.readonly { unsupported() } else { Ok(()) }
    }

    pub fn set_times(&self, _times: FileTimes) -> io::Result<()> {
        unsupported()
    }
}

impl fmt::Debug for File {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("File")
            .field("path", &self.0.path)
            .field("read", &self.0.read)
            .field("write", &self.0.write)
            .finish()
    }
}

impl DirBuilder {
    pub fn new() -> DirBuilder {
        DirBuilder {}
    }

    pub fn mkdir(&self, _p: &Path) -> io::Result<()> {
        unsupported()
    }
}

/// A folder's names as the kernel writes them. One call gives at most `PATH_IO_MAX` bytes, and the
/// kernel makes the listing afresh for each call, so a folder that changes between two calls would
/// give a listing it never had. A listing of more than one call is therefore read until two readings
/// in a row agree.
fn listing(path: &str) -> io::Result<Vec<u8>> {
    let mut part = vec![0u8; PATH_IO_MAX];
    let mut last = None;
    for _ in 0..8 {
        let mut all = Vec::new();
        let mut calls = 0;
        // An answer shorter than was asked for is the listing's end.
        loop {
            let n = read_call(path, PATH_R_LIST, all.len() as u64, &mut part)?;
            all.extend_from_slice(&part[..n]);
            calls += 1;
            if n < part.len() {
                break;
            }
        }
        if calls == 1 || last.as_ref() == Some(&all) {
            return Ok(all);
        }
        last = Some(all);
    }
    Err(io::const_error!(
        io::ErrorKind::ResourceBusy,
        "the folder kept changing while it was being listed",
    ))
}

pub fn readdir(p: &Path) -> io::Result<ReadDir> {
    let abs = absolute(p)?;
    if !stat_abs(&abs)?.kind.dir {
        return Err(os_err(ENOTDIR));
    }
    let all = listing(&abs.path)?;
    let all = String::from_utf8(all).map_err(|_| {
        io::const_error!(io::ErrorKind::InvalidData, "the folder's listing is not UTF-8")
    })?;
    let names: Vec<String> = all.split_terminator('\n').map(String::from).collect();
    // A name with a line break in it, made by another program, comes as several. The kernel does
    // not say so; these are the cases that can be told.
    let mut seen = crate::collections::BTreeSet::new();
    if !names.iter().all(|n| !n.is_empty() && n != "/" && seen.insert(n.trim_end_matches('/'))) {
        return Err(io::const_error!(
            io::ErrorKind::InvalidData,
            "the folder holds a name with a line break, which UnaOS cannot list",
        ));
    }
    drop(seen);
    Ok(ReadDir { root: p.to_owned(), names: names.into_iter() })
}

pub fn unlink(p: &Path) -> io::Result<()> {
    let abs = absolute(p)?;
    if abs.folder {
        stat_abs(&abs)?;
        return Err(os_err(EISDIR));
    }
    cvt(write_call(&abs.path, PATH_W_UNLINK, 0, &[])).map(drop)
}

/// The kernel's rename never replaces, so where std would, this answers `AlreadyExists` and changes
/// nothing.
pub fn rename(old: &Path, new: &Path) -> io::Result<()> {
    if absolute(old)?.path == absolute(new)?.path {
        return stat(old).map(drop); // std: a file renamed to itself is a success that does nothing
    }
    rename_noreplace(old, new)
}

pub fn rename_noreplace(old: &Path, new: &Path) -> io::Result<()> {
    let (old, new) = (absolute(old)?, absolute(new)?);
    if (old.folder || new.folder) && !stat_call(&old.path)?.kind.dir {
        return Err(os_err(ENOTDIR));
    }
    cvt(write_call(&old.path, PATH_W_RENAME, 0, new.path.as_bytes())).map(drop)
}

pub fn set_perm(p: &Path, perm: FilePermissions) -> io::Result<()> {
    stat(p)?;
    if perm.readonly { unsupported() } else { Ok(()) }
}

pub fn set_perm_nofollow(p: &Path, perm: FilePermissions) -> io::Result<()> {
    set_perm(p, perm)
}

pub fn set_times(_p: &Path, _times: FileTimes) -> io::Result<()> {
    unsupported()
}

pub fn set_times_nofollow(_p: &Path, _times: FileTimes) -> io::Result<()> {
    unsupported()
}

pub fn rmdir(_p: &Path) -> io::Result<()> {
    unsupported()
}

/// Refused whole: the files could be removed but the folders could not.
pub fn remove_dir_all(_p: &Path) -> io::Result<()> {
    unsupported()
}

/// Nothing on UnaOS is a link.
pub fn readlink(p: &Path) -> io::Result<PathBuf> {
    stat(p)?;
    Err(os_err(EINVAL))
}

pub fn symlink(_original: &Path, _link: &Path) -> io::Result<()> {
    unsupported()
}

pub fn link(_src: &Path, _dst: &Path) -> io::Result<()> {
    unsupported()
}

pub fn stat(p: &Path) -> io::Result<FileAttr> {
    stat_abs(&absolute(p)?)
}

pub fn lstat(p: &Path) -> io::Result<FileAttr> {
    stat(p)
}

pub fn canonicalize(p: &Path) -> io::Result<PathBuf> {
    let abs = absolute(p)?;
    stat_abs(&abs)?;
    Ok(PathBuf::from(abs.path))
}
