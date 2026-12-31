//! One kernel handle: a file, a folder, an end of a pipe or the console. `File` and `Pipe` are this.
#![unstable(reason = "not public", issue = "none", feature = "fd")]

use unaos_abi::{self as abi, AT_POSITION, UserStat};

use super::{cvt, retry_busy};
use crate::io::{self, BorrowedCursor, IoSlice, IoSliceMut, Read};
use crate::mem::ManuallyDrop;

#[derive(Debug)]
pub struct Handle(u64);

impl Handle {
    /// The handle in a call's answer.
    pub fn from_answer(r: i64) -> io::Result<Handle> {
        cvt(r).map(Handle)
    }

    pub fn raw(&self) -> u64 {
        self.0
    }

    /// One of the handles every program starts with. They are never closed.
    pub const fn standard(n: u64) -> ManuallyDrop<Handle> {
        ManuallyDrop::new(Handle(n))
    }

    pub fn try_clone(&self) -> io::Result<Handle> {
        Handle::from_answer(abi::dup(self.0))
    }

    pub fn read(&self, buf: &mut [u8]) -> io::Result<usize> {
        // SAFETY: `buf` is writable for its length.
        let once = || unsafe { abi::read(self.0, buf.as_mut_ptr(), buf.len(), AT_POSITION) };
        cvt(retry_busy(once)).map(|n| n as usize)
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
        let mut me = self;
        me.read_to_end(buf)
    }

    pub fn write(&self, buf: &[u8]) -> io::Result<usize> {
        cvt(retry_busy(|| abi::write(self.0, buf, AT_POSITION))).map(|n| n as usize)
    }

    pub fn write_vectored(&self, bufs: &[IoSlice<'_>]) -> io::Result<usize> {
        io::default_write_vectored(|b| self.write(b), bufs)
    }

    pub fn is_write_vectored(&self) -> bool {
        false
    }

    pub fn stat(&self) -> io::Result<UserStat> {
        let mut s = UserStat::default();
        cvt(retry_busy(|| abi::stat(self.0, &mut s)))?;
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

impl Drop for Handle {
    fn drop(&mut self) {
        abi::close(self.0);
    }
}
