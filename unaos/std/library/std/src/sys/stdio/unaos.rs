//! UnaOS: the three handles a program starts with. Nothing is read ahead and nothing is held back.
use unaos_abi::{self as abi, EBADF, EINVAL, ENOSYS};

use crate::io::{self, BorrowedCursor, IoSlice, IoSliceMut};
use crate::sys::pal::handle::Handle;
use crate::sys::pal::os_err;

pub struct Stdin;
pub struct Stdout;
pub struct Stderr;

impl Stdin {
    pub const fn new() -> Stdin {
        Stdin
    }
}

impl io::Read for Stdin {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        Handle::standard(0).read(buf)
    }

    fn read_buf(&mut self, cursor: BorrowedCursor<'_, u8>) -> io::Result<()> {
        Handle::standard(0).read_buf(cursor)
    }

    fn read_vectored(&mut self, bufs: &mut [IoSliceMut<'_>]) -> io::Result<usize> {
        Handle::standard(0).read_vectored(bufs)
    }
}

fn write(handle: u64, buf: &[u8]) -> io::Result<usize> {
    match Handle::standard(handle).write(buf) {
        // A kernel without handles still has its console, which takes only text.
        Err(e) if e.raw_os_error() == Some(-ENOSYS as i32) => {
            let text = match buf.utf8_chunks().next() {
                Some(c) if !c.valid().is_empty() => c.valid(),
                Some(_) => return Err(os_err(EINVAL)),
                None => "",
            };
            crate::sys::pal::cvt(abi::write_console(text.as_bytes())).map(|n| n as usize)
        }
        r => r,
    }
}

impl Stdout {
    pub const fn new() -> Stdout {
        Stdout
    }
}

impl io::Write for Stdout {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        write(1, buf)
    }

    fn write_vectored(&mut self, bufs: &[IoSlice<'_>]) -> io::Result<usize> {
        io::default_write_vectored(|b| self.write(b), bufs)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Stderr {
    pub const fn new() -> Stderr {
        Stderr
    }
}

impl io::Write for Stderr {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        write(2, buf)
    }

    fn write_vectored(&mut self, bufs: &[IoSlice<'_>]) -> io::Result<usize> {
        io::default_write_vectored(|b| self.write(b), bufs)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub const STDIN_BUF_SIZE: usize = crate::sys::io::DEFAULT_BUF_SIZE;

pub fn is_ebadf(err: &io::Error) -> bool {
    err.raw_os_error() == Some(-EBADF as i32)
}

pub fn panic_output() -> Option<impl io::Write> {
    Some(Stderr::new())
}
