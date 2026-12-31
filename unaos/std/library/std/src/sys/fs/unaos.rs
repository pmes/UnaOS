//! UnaOS files. A `File` is a kernel handle. What the kernel cannot do is answered "unsupported"
//! here: links and permissions.
mod dir;

use unaos_abi::{self as abi, *};

pub use self::dir::Dir;
use crate::ffi::{OsStr, OsString};
use crate::fmt;
use crate::fs::TryLockError;
use crate::io::{self, BorrowedCursor, IoSlice, IoSliceMut, SeekFrom};
use crate::os::unaos::io::{AsHandle, BorrowedHandle, OwnedHandle, RawHandle};
use crate::path::{Path, PathBuf};
use crate::sync::Arc;
use crate::sys::fs::common;
pub use crate::sys::fs::common::{ExtraHomeDirs, ExtraMediaDirs, copy, exists};
use crate::sys::helpers::ignore_notfound;
use crate::sys::pal::handle::Handle;
use crate::sys::pal::path::{Abs, absolute, relative};
use crate::sys::pal::{cvt, os_err, unsupported};
use crate::sys::time::SystemTime;
use crate::sys::{FromInner, IntoInner};
#[derive(Debug)]
pub struct File(Handle);

#[derive(Clone)]
pub struct FileAttr {
    size: u64,
    kind: FileType,
    volume: u64,
    id: u64,
    modified: Option<SystemTime>,
    accessed: Option<SystemTime>,
    created: Option<SystemTime>,
    owned: Option<bool>,
}

pub struct ReadDir {
    root: Arc<PathBuf>,
    /// `None` after the end or an error.
    folder: Option<Handle>,
    /// Whole records of the kernel's, and how far they are read.
    records: Vec<u8>,
    at: usize,
}

pub struct DirEntry {
    root: Arc<PathBuf>,
    name: OsString,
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
pub struct FileTimes {
    accessed: Option<SystemTime>,
    modified: Option<SystemTime>,
}

/// The kernel reports no permissions and has no read-only mark, so this always says "not
/// read-only".
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct FilePermissions {
    readonly: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct FileType(u32);

#[derive(Debug)]
pub struct DirBuilder {}

impl From<FileStat> for FileAttr {
    fn from(s: FileStat) -> FileAttr {
        let time =
            |has: u32, secs, ns| (s.flags & has != 0).then(|| SystemTime::from_unix(secs, ns));
        FileAttr {
            size: s.size,
            kind: FileType(s.kind),
            volume: s.volume,
            id: s.id,
            modified: time(STAT_HAS_MTIME, s.modified, s.modified_ns),
            accessed: time(STAT_HAS_ACCESSED, s.accessed, s.accessed_ns),
            created: time(STAT_HAS_CREATED, s.created, s.created_ns),
            owned: (s.flags & STAT_HAS_OWNER != 0).then_some(s.flags & STAT_OWNED != 0),
        }
    }
}

fn stat_abs(abs: &Abs) -> io::Result<FileAttr> {
    let mut s = FileStat::default();
    cvt(abi::path_stat(&abs.path, &mut s))?;
    if abs.folder && s.kind != FILE_KIND_FOLDER { Err(os_err(ENOTDIR)) } else { Ok(s.into()) }
}

impl FileAttr {
    pub fn size(&self) -> u64 {
        self.size
    }

    pub fn volume(&self) -> u64 {
        self.volume
    }

    pub fn file_id(&self) -> u64 {
        self.id
    }

    pub fn is_owned(&self) -> Option<bool> {
        self.owned
    }

    pub fn perm(&self) -> FilePermissions {
        FilePermissions { readonly: false }
    }

    pub fn file_type(&self) -> FileType {
        self.kind
    }

    pub fn modified(&self) -> io::Result<SystemTime> {
        self.modified.ok_or(NO_TIME)
    }

    pub fn accessed(&self) -> io::Result<SystemTime> {
        self.accessed.ok_or(NO_TIME)
    }

    pub fn created(&self) -> io::Result<SystemTime> {
        self.created.ok_or(NO_TIME)
    }
}

const NO_TIME: io::Error =
    io::const_error!(io::ErrorKind::Unsupported, "this volume does not keep that time of a file");

impl FilePermissions {
    pub fn readonly(&self) -> bool {
        self.readonly
    }

    pub fn set_readonly(&mut self, readonly: bool) {
        self.readonly = readonly;
    }
}

impl FileTimes {
    pub fn set_accessed(&mut self, t: SystemTime) {
        self.accessed = Some(t);
    }

    pub fn set_modified(&mut self, t: SystemTime) {
        self.modified = Some(t);
    }

    fn to_kernel(self) -> abi::FileTimes {
        let mut s = abi::FileTimes::default();
        if let Some(t) = self.accessed {
            (s.accessed, s.accessed_ns) = t.to_unix();
            s.flags |= STAT_HAS_ACCESSED;
        }
        if let Some(t) = self.modified {
            (s.modified, s.modified_ns) = t.to_unix();
            s.flags |= STAT_HAS_MTIME;
        }
        s
    }
}

impl FileType {
    pub fn is_dir(&self) -> bool {
        self.0 == FILE_KIND_FOLDER
    }

    pub fn is_file(&self) -> bool {
        self.0 == FILE_KIND_FILE
    }

    pub fn is_symlink(&self) -> bool {
        false
    }
}

impl ReadDir {
    fn new(root: PathBuf, folder: Handle) -> ReadDir {
        ReadDir { root: Arc::new(root), folder: Some(folder), records: Vec::new(), at: 0 }
    }

    pub fn dir(&self) -> io::Result<Dir> {
        match &self.folder {
            // Not a duplicate: that would share the place in the list.
            Some(folder) => {
                Handle::from_answer(abi::open_at(folder.raw(), "", FILE_O_READ)).map(Dir)
            }
            None => Dir::open_for_traversal(&self.root),
        }
    }
}

impl fmt::Debug for ReadDir {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&*self.root, f)
    }
}

impl Iterator for ReadDir {
    type Item = io::Result<DirEntry>;

    fn next(&mut self) -> Option<io::Result<DirEntry>> {
        if self.at == self.records.len() {
            let folder = self.folder.as_ref()?;
            self.records.resize(8 * 1024, 0);
            self.at = 0;
            let n = cvt(abi::list(folder.raw(), &mut self.records));
            self.records.truncate(*n.as_ref().unwrap_or(&0) as usize);
            if self.records.is_empty() {
                self.folder = None;
                return n.err().map(Err);
            }
        }
        let Some((entry, name)) = record(&self.records[self.at..]) else {
            self.folder = None;
            self.at = self.records.len();
            return Some(Err(io::const_error!(
                io::ErrorKind::InvalidData,
                "the kernel's list of the folder was not understood",
            )));
        };
        self.at += entry.size as usize;
        // SAFETY: on this target an OsStr is any bytes.
        let name = unsafe { OsStr::from_encoded_bytes_unchecked(name) }.to_owned();
        Some(Ok(DirEntry { root: Arc::clone(&self.root), name, kind: FileType(entry.kind) }))
    }
}

/// The first of the kernel's records in `b`, and its name.
fn record(b: &[u8]) -> Option<(ListEntry, &[u8])> {
    const HEADER: usize = size_of::<ListEntry>();
    let header = b.first_chunk::<HEADER>()?;
    // SAFETY: a ListEntry is plain numbers without padding.
    let entry = unsafe { header.as_ptr().cast::<ListEntry>().read_unaligned() };
    let name = b.get(..entry.size as usize)?.get(HEADER..)?.get(..entry.name_len as usize)?;
    Some((entry, name))
}

impl DirEntry {
    pub fn path(&self) -> PathBuf {
        self.root.join(&self.name)
    }

    pub fn file_name(&self) -> OsString {
        self.name.clone()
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

    fn flags(&self) -> io::Result<u64> {
        let writing = self.write || self.append;
        let making = self.truncate || self.create || self.create_new;
        // The combinations std documents as errors.
        if !(self.read || writing)
            || (making && !writing)
            || (self.append && self.truncate && !self.create_new)
        {
            return Err(os_err(EINVAL));
        }
        let mut flags = 0;
        for (asked, flag) in [
            (self.read, FILE_O_READ),
            (writing, FILE_O_WRITE),
            (self.append, FILE_O_APPEND),
            (self.create_new, FILE_O_CREATE_NEW),
            (self.create && !self.create_new, FILE_O_CREATE),
            (self.truncate && !self.create_new, FILE_O_TRUNCATE),
        ] {
            if asked {
                flags |= flag;
            }
        }
        Ok(flags)
    }
}

impl AsHandle for File {
    fn as_handle(&self) -> BorrowedHandle<'_> {
        self.0.as_handle()
    }
}

impl IntoInner<OwnedHandle> for File {
    fn into_inner(self) -> OwnedHandle {
        self.0.into_inner()
    }
}

impl FromInner<OwnedHandle> for File {
    fn from_inner(handle: OwnedHandle) -> File {
        File(FromInner::from_inner(handle))
    }
}

impl File {
    pub fn open(path: &Path, opts: &OpenOptions) -> io::Result<File> {
        File::open_by(abi::open, absolute(path)?, opts)
    }

    fn open_by(
        call: impl FnOnce(&str, u64) -> i64,
        abs: Abs,
        opts: &OpenOptions,
    ) -> io::Result<File> {
        let flags = opts.flags()?;
        if abs.folder && flags != FILE_O_READ {
            return Err(os_err(EISDIR));
        }
        let file = File(Handle::from_answer(call(&abs.path, flags))?);
        if abs.folder && !file.file_attr()?.kind.is_dir() {
            return Err(os_err(ENOTDIR));
        }
        Ok(file)
    }

    pub fn file_attr(&self) -> io::Result<FileAttr> {
        self.0.stat().map(Into::into)
    }

    pub fn fsync(&self) -> io::Result<()> {
        cvt(abi::sync(self.0.raw())).map(drop)
    }

    pub fn datasync(&self) -> io::Result<()> {
        self.fsync()
    }

    pub fn lock(&self) -> io::Result<()> {
        cvt(abi::lock(self.0.raw(), FILE_LOCK_EXCLUSIVE)).map(drop)
    }

    pub fn lock_shared(&self) -> io::Result<()> {
        cvt(abi::lock(self.0.raw(), FILE_LOCK_SHARED)).map(drop)
    }

    pub fn try_lock(&self) -> Result<(), TryLockError> {
        self.lock_now(FILE_LOCK_TRY_EXCLUSIVE)
    }

    pub fn try_lock_shared(&self) -> Result<(), TryLockError> {
        self.lock_now(FILE_LOCK_TRY_SHARED)
    }

    fn lock_now(&self, op: u64) -> Result<(), TryLockError> {
        match abi::lock(self.0.raw(), op) {
            EAGAIN => Err(TryLockError::WouldBlock),
            r => cvt(r).map(drop).map_err(TryLockError::Error),
        }
    }

    pub fn unlock(&self) -> io::Result<()> {
        cvt(abi::lock(self.0.raw(), FILE_LOCK_UNLOCK)).map(drop)
    }

    pub fn truncate(&self, size: u64) -> io::Result<()> {
        cvt(abi::set_len(self.0.raw(), size)).map(drop)
    }

    pub fn read(&self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.read(buf)
    }

    pub fn read_vectored(&self, bufs: &mut [IoSliceMut<'_>]) -> io::Result<usize> {
        self.0.read_vectored(bufs)
    }

    pub fn is_read_vectored(&self) -> bool {
        self.0.is_read_vectored()
    }

    pub fn read_buf(&self, cursor: BorrowedCursor<'_, u8>) -> io::Result<()> {
        self.0.read_buf(cursor)
    }

    pub fn write(&self, buf: &[u8]) -> io::Result<usize> {
        self.0.write(buf)
    }

    pub fn write_vectored(&self, bufs: &[IoSlice<'_>]) -> io::Result<usize> {
        self.0.write_vectored(bufs)
    }

    pub fn is_write_vectored(&self) -> bool {
        self.0.is_write_vectored()
    }

    /// Nothing is held back in the program.
    pub fn flush(&self) -> io::Result<()> {
        Ok(())
    }

    pub fn seek(&self, to: SeekFrom) -> io::Result<u64> {
        let (offset, from) = match to {
            SeekFrom::Start(n) => (i64::try_from(n).map_err(|_| os_err(EINVAL))?, FILE_SEEK_START),
            SeekFrom::Current(d) => (d, FILE_SEEK_CURRENT),
            SeekFrom::End(d) => (d, FILE_SEEK_END),
        };
        cvt(abi::seek(self.0.raw(), offset, from))
    }

    pub fn size(&self) -> Option<io::Result<u64>> {
        Some(self.file_attr().map(|a| a.size))
    }

    pub fn tell(&self) -> io::Result<u64> {
        self.seek(SeekFrom::Current(0))
    }

    pub fn duplicate(&self) -> io::Result<File> {
        self.0.try_clone().map(File)
    }

    pub fn set_permissions(&self, perm: FilePermissions) -> io::Result<()> {
        if perm.readonly { unsupported() } else { Ok(()) }
    }

    pub fn set_times(&self, times: FileTimes) -> io::Result<()> {
        let times = times.to_kernel();
        let kept = cvt(abi::set_times(self.0.raw(), &times))? as u32;
        // A volume may not keep one of them.
        if kept & times.flags == times.flags { Ok(()) } else { unsupported() }
    }
}

impl DirBuilder {
    pub fn new() -> DirBuilder {
        DirBuilder {}
    }

    pub fn mkdir(&self, p: &Path) -> io::Result<()> {
        cvt(abi::make_folder(&absolute(p)?.path)).map(drop)
    }
}

pub fn readdir(p: &Path) -> io::Result<ReadDir> {
    let abs = absolute(p)?;
    if !stat_abs(&abs)?.kind.is_dir() {
        return Err(os_err(ENOTDIR));
    }
    let folder = Handle::from_answer(abi::open(&abs.path, FILE_O_READ))?;
    Ok(ReadDir::new(p.to_owned(), folder))
}

pub fn unlink(p: &Path) -> io::Result<()> {
    let abs = absolute(p)?;
    if abs.folder {
        stat_abs(&abs)?;
        return Err(os_err(EISDIR));
    }
    cvt(abi::remove(&abs.path)).map(drop)
}

fn rename_by(call: fn(&str, &str) -> i64, old: &Path, new: &Path) -> io::Result<()> {
    let (old, new) = (absolute(old)?, absolute(new)?);
    if (old.folder || new.folder) && !stat_abs(&old)?.kind.is_dir() {
        return Err(os_err(ENOTDIR));
    }
    cvt(call(&old.path, &new.path)).map(drop)
}

pub fn rename(old: &Path, new: &Path) -> io::Result<()> {
    rename_by(abi::rename, old, new)
}

pub fn rename_noreplace(old: &Path, new: &Path) -> io::Result<()> {
    rename_by(abi::rename_new, old, new)
}

pub fn rmdir(p: &Path) -> io::Result<()> {
    cvt(abi::remove_folder(&absolute(p)?.path)).map(drop)
}

pub fn remove_dir_all(p: &Path) -> io::Result<()> {
    match remove_dir_all_recursive(None, &absolute(p)?.path) {
        // A kernel without the calls from a folder's handle, which has them all or none, or a
        // volume whose folders cannot be held, such as exFAT. The files that
        // are gone already do no harm.
        Err(e) if [Some(-ENOSYS as i32), Some(-ENOTSUP as i32)].contains(&e.raw_os_error()) => {
            common::remove_dir_all(p)
        }
        r => r,
    }
}

/// Never by a whole path below the first folder: whoever puts another folder in the place of one
/// that is being emptied must not have that one's files removed.
///
/// `parent` being `None` indicates that this is the root where we start. In that case, `name` is a
/// whole path, and will only be deleted if it is a folder. Otherwise, this will delete anything.
fn remove_dir_all_recursive(parent: Option<RawHandle>, name: &str) -> io::Result<()> {
    let folder = Handle::from_answer(match parent {
        Some(parent) => abi::open_at(parent, name, FILE_O_READ),
        None => abi::open(name, FILE_O_READ),
    })?;
    if folder.stat()?.kind != FILE_KIND_FOLDER {
        return match parent {
            Some(parent) => cvt(abi::remove_at(parent, name, REMOVE_FILE)).map(drop),
            None => Err(os_err(ENOTDIR)),
        };
    }
    // It stays open until the list has ended. The root is needed only for whole paths.
    let raw = folder.raw();
    for child in ReadDir::new(PathBuf::new(), folder) {
        let result: io::Result<()> = try {
            let child = child?;
            let name = relative(child.name.as_ref())?.path;
            if child.kind.is_dir() {
                remove_dir_all_recursive(Some(raw), &name)?;
            } else {
                cvt(abi::remove_at(raw, &name, REMOVE_FILE))?;
            }
        };
        // Someone else may have been faster.
        if let Err(e) = &result
            && e.kind() != io::ErrorKind::NotFound
        {
            return result;
        }
    }
    ignore_notfound(
        cvt(match parent {
            Some(parent) => abi::remove_at(parent, name, REMOVE_FOLDER),
            None => abi::remove_folder(name),
        })
        .map(drop),
    )
}

pub fn set_perm(p: &Path, perm: FilePermissions) -> io::Result<()> {
    stat(p)?;
    if perm.readonly { unsupported() } else { Ok(()) }
}

pub fn set_perm_nofollow(p: &Path, perm: FilePermissions) -> io::Result<()> {
    set_perm(p, perm)
}

pub fn set_times(p: &Path, times: FileTimes) -> io::Result<()> {
    let mut opts = OpenOptions::new();
    opts.read(true);
    File::open(p, &opts)?.set_times(times)
}

pub fn set_times_nofollow(p: &Path, times: FileTimes) -> io::Result<()> {
    set_times(p, times)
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
