//! UnaOS: a pipe exists only between a program and a child it started with one (`SPAWN_PIPE`).
//! `io::pipe()` is unsupported.
//!
//! The kernel keeps at most `PIPE_RING_BYTES` the parent has not read and DROPS what does not fit,
//! counting it. The read end asks for that count before every read and answers an error once it is
//! not zero: bytes are never missing in silence. Asking first is enough. Bytes are dropped only
//! while the ring is full, so a read after a drop finds bytes and cannot be the end of file.
use unaos_abi::*;

use crate::fmt;
use crate::io::{self, BorrowedCursor, IoSlice, IoSliceMut};
use crate::sync::Arc;
use crate::sync::atomic::Ordering::Relaxed;
use crate::sync::atomic::{Atomic, AtomicBool};
use crate::sys::pal::{call, cvt, os_err, sleep_ms};

/// The kernel has no waiting read or write on a pipe, so an empty (or full) one is asked again
/// after this long.
const POLL_MS: u64 = 2;

pub fn pipe() -> io::Result<(Pipe, Pipe)> {
    Err(io::Error::UNSUPPORTED_PLATFORM)
}

/// The kernel's one pipe to a child, named by the child's pid. Its table entry is given back when
/// it is read to the end after the child has ended.
pub struct Link {
    pub pid: u64,
    /// Read to the end: the kernel has forgotten this pipe.
    closed: Atomic<bool>,
    /// A `Pipe` that reads it is still held.
    read_held: Atomic<bool>,
    /// The parent has closed the child's input and the child has not been told yet.
    end_owed: Atomic<bool>,
}

pub struct Pipe(End);

enum End {
    Read(Arc<Link>),
    Write(Arc<Link>),
}

impl Link {
    pub fn new(pid: u64) -> Arc<Link> {
        Arc::new(Link {
            pid,
            closed: AtomicBool::new(false),
            read_held: AtomicBool::new(false),
            end_owed: AtomicBool::new(false),
        })
    }

    pub fn reader(self: &Arc<Self>) -> Pipe {
        self.read_held.store(true, Relaxed);
        Pipe(End::Read(Arc::clone(self)))
    }

    pub fn writer(self: &Arc<Self>) -> Pipe {
        Pipe(End::Write(Arc::clone(self)))
    }

    /// One read that does not wait. `Ok(0)` is the end; `-EAGAIN` means nothing yet.
    fn read_now(&self, buf: &mut [u8]) -> io::Result<usize> {
        if self.closed.load(Relaxed) || buf.is_empty() {
            return Ok(0);
        }
        // SAFETY: `buf` is writable for its length.
        let n = cvt(unsafe {
            call(SYS_PIPE_READ, self.pid, buf.as_mut_ptr() as u64, buf.len() as u64, 0)
        })?;
        if n == 0 {
            self.closed.store(true, Relaxed);
        }
        Ok(n as usize)
    }

    fn dropped(&self) -> io::Result<u64> {
        if self.closed.load(Relaxed) {
            return Ok(0);
        }
        // SAFETY: a zero length reads nothing.
        cvt(unsafe { call(SYS_PIPE_READ, self.pid, 0, 0, 0) })
    }

    /// Nobody will read this pipe: take what is there, so that a child that has ended leaves no
    /// entry behind.
    pub fn give_back(&self) {
        if !self.read_held.load(Relaxed) {
            let mut b = [0u8; 512];
            while matches!(self.read_now(&mut b), Ok(1..)) {}
        }
    }

    /// One write that does not wait. An empty one is the end of the child's input.
    fn write_now(&self, buf: &[u8]) -> i64 {
        // SAFETY: `buf` is readable for its length.
        unsafe { call(SYS_PIPE_WRITE, self.pid, buf.as_ptr() as u64, buf.len() as u64, 0) }
    }

    /// Tell the child its input has ended, if that is still owed. The kernel refuses while the
    /// child's input is full or the child holds the keyboard, so everything that waits for the
    /// child asks again.
    pub fn pay_end(&self) -> bool {
        if self.end_owed.load(Relaxed) && self.write_now(&[]) != EAGAIN {
            self.end_owed.store(false, Relaxed);
        }
        !self.end_owed.load(Relaxed)
    }

    /// Tell the child its input has ended, waiting at most `for_ms` for room in its ring.
    pub fn end_input(&self, for_ms: u64) -> io::Result<()> {
        let start = crate::sys::pal::ticks_ms();
        loop {
            match self.write_now(&[]) {
                EAGAIN if crate::sys::pal::ticks_ms() - start < for_ms => sleep_ms(POLL_MS),
                EPIPE | ENOSYS => return Ok(()), // the child has ended
                r => return cvt(r).map(drop),
            }
        }
    }
}

impl Pipe {
    pub fn try_clone(&self) -> io::Result<Self> {
        // Two owners could not agree on when the child's input ends or who empties the pipe.
        Err(io::Error::UNSUPPORTED_PLATFORM)
    }

    pub fn read(&self, buf: &mut [u8]) -> io::Result<usize> {
        let link = match &self.0 {
            End::Read(l) => l,
            End::Write(_) => return Err(os_err(EBADF)),
        };
        if buf.is_empty() {
            return Ok(0);
        }
        loop {
            link.pay_end();
            if link.dropped()? > 0 {
                return Err(io::const_error!(
                    io::ErrorKind::Other,
                    "the child wrote faster than it was read: some of its output is lost",
                ));
            }
            match link.read_now(buf) {
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => sleep_ms(POLL_MS),
                r => return r,
            }
        }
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
        let before = buf.len();
        let mut part = vec![0u8; 16 * 1024];
        loop {
            match self.read(&mut part)? {
                0 => return Ok(buf.len() - before),
                n => buf.extend_from_slice(&part[..n]),
            }
        }
    }

    /// The bytes reach the child as key presses, and byte 4 is how the kernel says "end of input"
    /// there, so it cannot be sent as data.
    pub fn write(&self, buf: &[u8]) -> io::Result<usize> {
        let End::Write(link) = &self.0 else { return Err(os_err(EBADF)) };
        let clean = match buf.iter().position(|&b| b == KEY_EOT) {
            Some(0) => {
                return Err(io::const_error!(
                    io::ErrorKind::InvalidData,
                    "UnaOS cannot send the byte 4 to a child's input",
                ));
            }
            Some(n) => &buf[..n],
            None => buf,
        };
        if clean.is_empty() {
            return Ok(0);
        }
        loop {
            match link.write_now(clean) {
                EAGAIN => sleep_ms(POLL_MS),
                // The pipe is gone: the child ended and was read out.
                ENOSYS => return Err(os_err(EPIPE)),
                r => return cvt(r).map(|n| n as usize),
            }
        }
    }

    pub fn write_vectored(&self, bufs: &[IoSlice<'_>]) -> io::Result<usize> {
        io::default_write_vectored(|b| self.write(b), bufs)
    }

    pub fn is_write_vectored(&self) -> bool {
        false
    }
}

impl Drop for Pipe {
    fn drop(&mut self) {
        match &self.0 {
            // Closing the child's input is how it learns the input ended. This cannot wait for a
            // child that is busy; reading its output or waiting for it goes on trying.
            End::Write(l) => {
                l.end_owed.store(true, Relaxed);
                l.pay_end();
            }
            End::Read(l) => {
                l.read_held.store(false, Relaxed);
                l.give_back();
            }
        }
    }
}

impl fmt::Debug for Pipe {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (end, pid) = match &self.0 {
            End::Read(l) => ("read", l.pid),
            End::Write(l) => ("write", l.pid),
        };
        f.debug_struct("Pipe").field("end", &end).field("child", &pid).finish()
    }
}
