//! One kernel handle: a file, a folder, an end of a pipe or the console.
#![unstable(reason = "not public", issue = "none", feature = "fd")]

use unaos_abi::{self as abi, FILE_AT_POS, FileStat};

use super::cvt;
use crate::io::{self, BorrowedCursor, IoSlice, IoSliceMut, Read};
use crate::mem::ManuallyDrop;
use crate::os::unaos::io::{
    AsHandle, AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle, RawHandle,
};
use crate::sys::{FromInner, IntoInner};

#[derive(Debug)]
pub struct Handle(OwnedHandle);

impl Handle {
    /// The handle in a call's answer.
    pub fn from_answer(r: i64) -> io::Result<Handle> {
        // SAFETY: the kernel has just made it for us.
        cvt(r).map(|h| Handle(unsafe { OwnedHandle::from_raw_handle(h) }))
    }

    pub fn raw(&self) -> RawHandle {
        self.0.as_raw_handle()
    }

    /// One of the handles every program starts with. They are never closed.
    pub fn standard(n: RawHandle) -> ManuallyDrop<Handle> {
        // SAFETY: it is open, and what is made here does not close it.
        ManuallyDrop::new(Handle(unsafe { OwnedHandle::from_raw_handle(n) }))
    }

    pub fn try_clone(&self) -> io::Result<Handle> {
        self.0.try_clone().map(Handle)
    }

    pub fn read(&self, buf: &mut [u8]) -> io::Result<usize> {
        // SAFETY: `buf` is writable for its length.
        let r = unsafe { abi::read(self.raw(), buf.as_mut_ptr(), buf.len(), FILE_AT_POS) };
        cvt(r).map(|n| n as usize)
    }

    pub fn read_buf(&self, cursor: BorrowedCursor<'_, u8>) -> io::Result<()> {
        io::default_read_buf(|b| self.read(b), cursor)
    }

    pub fn read_vectored(&self, bufs: &mut [IoSliceMut<'_>]) -> io::Result<usize> {
        io::default_read_vectored(|b| self.read(b), bufs)
    }

    pub fn is_read_vectored(&self) -> bool {
        false
    }

    pub fn read_to_end(&self, buf: &mut Vec<u8>) -> io::Result<usize> {
        Read::read_to_end(&mut &*self, buf)
    }

    pub fn write(&self, buf: &[u8]) -> io::Result<usize> {
        cvt(abi::write(self.raw(), buf, FILE_AT_POS)).map(|n| n as usize)
    }

    pub fn write_vectored(&self, bufs: &[IoSlice<'_>]) -> io::Result<usize> {
        io::default_write_vectored(|b| self.write(b), bufs)
    }

    pub fn is_write_vectored(&self) -> bool {
        false
    }

    pub fn stat(&self) -> io::Result<FileStat> {
        let mut s = FileStat::default();
        cvt(abi::stat(self.raw(), &mut s))?;
        Ok(s)
    }
}

impl Read for &Handle {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        (**self).read(buf)
    }

    fn read_buf(&mut self, cursor: BorrowedCursor<'_, u8>) -> io::Result<()> {
        (**self).read_buf(cursor)
    }
}

impl AsHandle for Handle {
    fn as_handle(&self) -> BorrowedHandle<'_> {
        self.0.as_handle()
    }
}

impl IntoInner<OwnedHandle> for Handle {
    fn into_inner(self) -> OwnedHandle {
        self.0
    }
}

impl FromInner<OwnedHandle> for Handle {
    fn from_inner(handle: OwnedHandle) -> Handle {
        Handle(handle)
    }
}
