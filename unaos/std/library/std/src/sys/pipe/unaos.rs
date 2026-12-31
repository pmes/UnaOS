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
use crate::sync::atomic::Ordering::Relaxed;
use crate::sync::atomic::{Atomic, AtomicBool};
use crate::sync::{Arc, Mutex};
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
}

/// A child's input that this program writes and whose end the child has not been told.
struct Input {
    pid: u64,
    /// The program still holds the writing `Pipe`.
    held: bool,
}

/// The kernel ends a child's input only when its parent says so. It does nothing for the child when
/// the parent ends, and refuses to pass the end on while the child's input is full or the child
/// holds the keyboard. So an end that was refused is owed here: whatever reads, writes, sleeps,
/// waits or starts a child tries again, and the program does not end before it is paid.
static INPUTS: Mutex<Vec<Input>> = Mutex::new(Vec::new());

/// One write to a child's input that does not wait. An empty one is the end of the input.
fn write_now(pid: u64, buf: &[u8]) -> i64 {
    // SAFETY: `buf` is readable for its length.
    unsafe { call(SYS_PIPE_WRITE, pid, buf.as_ptr() as u64, buf.len() as u64, 0) }
}

pub struct Pipe(End);

enum End {
    Read(Arc<Link>),
    Write(Arc<Link>),
}

impl Link {
    pub fn new(pid: u64) -> Arc<Link> {
        Arc::new(Link { pid, closed: AtomicBool::new(false), read_held: AtomicBool::new(false) })
    }

    /// Pay the ends that are owed. False if one still is.
    pub fn pay_ends() -> bool {
        let mut inputs = INPUTS.lock().unwrap();
        inputs.retain(|i| i.held || write_now(i.pid, &[]) == EAGAIN);
        inputs.iter().all(|i| i.held)
    }

    /// The program is ending, and with it every input it still writes: wait until each child has
    /// been told or has ended itself. A child that does neither holds this program here, in sight,
    /// instead of being left to wait for ever for a program that is gone.
    pub fn end_inputs() {
        // Taken already only if the program is aborting from inside this file.
        let Ok(mut inputs) = INPUTS.try_lock() else { return };
        loop {
            inputs.retain(|i| write_now(i.pid, &[]) == EAGAIN);
            if inputs.is_empty() {
                return;
            }
            sleep_ms(POLL_MS);
        }
    }

    pub fn reader(self: &Arc<Self>) -> Pipe {
        self.read_held.store(true, Relaxed);
        Pipe(End::Read(Arc::clone(self)))
    }

    pub fn writer(self: &Arc<Self>) -> Pipe {
        INPUTS.lock().unwrap().push(Input { pid: self.pid, held: true });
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

    /// Tell the child its input has ended, waiting at most `for_ms` for room in its ring.
    pub fn end_input(&self, for_ms: u64) -> io::Result<()> {
        let start = crate::sys::pal::ticks_ms();
        loop {
            match write_now(self.pid, &[]) {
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
            Link::pay_ends();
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
            Link::pay_ends();
            match write_now(link.pid, clean) {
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
            // Closing the child's input is how it learns the input ended. Not waited for here: the
            // child may be writing, and what this program does not read meanwhile is lost.
            End::Write(l) => {
                for i in INPUTS.lock().unwrap().iter_mut().filter(|i| i.pid == l.pid) {
                    i.held = false;
                }
                Link::pay_ends();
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
