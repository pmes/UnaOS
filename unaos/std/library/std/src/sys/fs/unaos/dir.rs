use unaos_abi::{self as abi, *};

use super::{File, FileAttr, OpenOptions};
use crate::io;
use crate::os::unaos::io::{AsHandle, BorrowedHandle, OwnedHandle, RawHandle};
use crate::path::Path;
use crate::sys::pal::handle::Handle;
use crate::sys::pal::path::{Abs, absolute, relative};
use crate::sys::pal::{cvt, os_err};
use crate::sys::{FromInner, IntoInner};

/// A folder's handle, which stays with the folder when it is renamed.
#[derive(Debug)]
pub struct Dir(pub(super) Handle);

/// Where a path that was given with a `Dir` begins.
enum Start<'a> {
    Here(&'a Handle),
    /// The path was absolute.
    Top(Handle),
}

impl Start<'_> {
    fn raw(&self) -> RawHandle {
        match self {
            Start::Here(h) => h.raw(),
            Start::Top(h) => h.raw(),
        }
    }
}

impl Dir {
    pub fn open(path: &Path, opts: &OpenOptions) -> io::Result<Self> {
        Self::open_by(abi::open, absolute(path)?, opts)
    }

    pub fn open_for_traversal(path: &Path) -> io::Result<Self> {
        let mut opts = OpenOptions::new();
        opts.read(true);
        Self::open(path, &opts)
    }

    /// Folders can only be read, so with any other option nothing is opened or made.
    fn open_by(
        call: impl FnOnce(&str, u64) -> i64,
        abs: Abs,
        opts: &OpenOptions,
    ) -> io::Result<Self> {
        File::open_by(call, Abs { folder: true, ..abs }, opts).map(|f| Self(f.0))
    }

    /// The folder itself has no name here, and only a few things can be done with it.
    fn start(&self, path: &Path) -> io::Result<(Start<'_>, Abs)> {
        let start = if path.has_root() {
            Start::Top(Handle::from_answer(abi::open("/", FILE_O_READ))?)
        } else {
            Start::Here(&self.0)
        };
        Ok((start, relative(path)?))
    }

    pub fn duplicate(&self) -> io::Result<Self> {
        self.0.try_clone().map(Self)
    }

    pub fn open_file(&self, path: &Path, opts: &OpenOptions) -> io::Result<File> {
        let (start, name) = self.start(path)?;
        File::open_by(|name, flags| abi::open_at(start.raw(), name, flags), name, opts)
    }

    pub fn open_dir(&self, path: &Path, opts: &OpenOptions) -> io::Result<Self> {
        let (start, name) = self.start(path)?;
        Self::open_by(|name, flags| abi::open_at(start.raw(), name, flags), name, opts)
    }

    pub fn self_metadata(&self) -> io::Result<FileAttr> {
        self.0.stat().map(Into::into)
    }

    pub fn metadata(&self, path: &Path) -> io::Result<FileAttr> {
        let (start, name) = self.start(path)?;
        let mut s = FileStat::default();
        cvt(match name.path.as_str() {
            "" => abi::stat(start.raw(), &mut s),
            name => abi::stat_at(start.raw(), name, &mut s),
        })?;
        if name.folder && s.kind != FILE_KIND_FOLDER { Err(os_err(ENOTDIR)) } else { Ok(s.into()) }
    }

    pub fn symlink_metadata(&self, path: &Path) -> io::Result<FileAttr> {
        self.metadata(path)
    }

    pub fn remove_file(&self, path: &Path) -> io::Result<()> {
        if self.start(path)?.1.folder {
            self.metadata(path)?;
            return Err(os_err(EISDIR));
        }
        self.remove(path, REMOVE_FILE)
    }

    pub fn remove_dir(&self, path: &Path) -> io::Result<()> {
        self.remove(path, REMOVE_FOLDER)
    }

    fn remove(&self, path: &Path, what: u64) -> io::Result<()> {
        let (start, name) = self.start(path)?;
        cvt(abi::remove_at(start.raw(), &name.path, what)).map(drop)
    }

    pub fn create_dir(&self, path: &Path) -> io::Result<()> {
        let (start, name) = self.start(path)?;
        cvt(abi::make_folder_at(start.raw(), &name.path)).map(drop)
    }

    pub fn rename(&self, from: &Path, to_dir: &Self, to: &Path) -> io::Result<()> {
        let (from_start, from_name) = self.start(from)?;
        let (to_start, to_name) = to_dir.start(to)?;
        if (from_name.folder || to_name.folder) && !self.metadata(from)?.file_type().is_dir() {
            return Err(os_err(ENOTDIR));
        }
        let (from, to) = (from_start.raw(), to_start.raw());
        cvt(abi::rename_at(from, &from_name.path, to, &to_name.path, 0)).map(drop)
    }
}

impl AsHandle for Dir {
    fn as_handle(&self) -> BorrowedHandle<'_> {
        self.0.as_handle()
    }
}

impl IntoInner<OwnedHandle> for Dir {
    fn into_inner(self) -> OwnedHandle {
        self.0.into_inner()
    }
}

impl FromInner<OwnedHandle> for Dir {
    fn from_inner(handle: OwnedHandle) -> Dir {
        Dir(FromInner::from_inner(handle))
    }
}
