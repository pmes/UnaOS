//! The tokens are bytes in a pipe, as on Unix. A child gets only the handles that it is given, so
//! `configure` hands both ends on, under the numbers that they have here and that the environment
//! variable names.

use crate::FromEnvErrorInner;
use std::io::{self, PipeReader, PipeWriter, Read, Write};
use std::os::unaos::prelude::*;
use std::process::Command;
use std::sync::Arc;
use std::thread::{Builder, JoinHandle};
use unaos_abi::{FileStat, PollItem, FILE_KIND_PIPE, FUTEX_FOREVER, POLL_READ};

#[derive(Debug)]
pub struct Client {
    read: PipeReader,
    write: PipeWriter,
    /// A second handle for `read`, through which a read does not wait. That is a mode of the
    /// handle, not of the pipe, so nobody else's is changed.
    read_nowait: PipeReader,
}

#[derive(Debug)]
pub struct Acquired {
    byte: u8,
}

/// A call's answer: zero or more, or an errno as a negative number.
fn cvt(answer: i64) -> io::Result<i64> {
    if answer < 0 {
        Err(io::Error::from_raw_os_error(-answer as i32))
    } else {
        Ok(answer)
    }
}

impl Client {
    pub fn new(mut limit: usize) -> io::Result<Client> {
        const BUFFER: [u8; 128] = [b'|'; 128];
        let (read, mut write) = io::pipe()?;
        while limit > 0 {
            let n = limit.min(BUFFER.len());
            write.write_all(&BUFFER[..n])?;
            limit -= n;
        }
        Client::from_pipe(read, write)
    }

    fn from_pipe(read: PipeReader, write: PipeWriter) -> io::Result<Client> {
        let read_nowait = read.try_clone()?;
        read_nowait.set_nonblocking(true)?;
        Ok(Client {
            read,
            write,
            read_nowait,
        })
    }

    pub(crate) unsafe fn open(s: &str, check_pipe: bool) -> Result<Client, FromEnvErrorInner> {
        let parse = |s: &str| {
            s.parse::<RawHandle>().map_err(|e| {
                FromEnvErrorInner::CannotParse(format!("cannot parse a handle `{s}`: {e}"))
            })
        };
        let (read, write) = s.split_once(',').ok_or_else(|| {
            FromEnvErrorInner::CannotParse(format!("expected `<read>,<write>`, got `{s}`"))
        })?;
        let (read, write) = (parse(read)?, parse(write)?);
        let pipe = (
            inherited(read, check_pipe)?.into(),
            inherited(write, check_pipe)?.into(),
        );
        Client::from_pipe(pipe.0, pipe.1).map_err(|e| FromEnvErrorInner::CannotOpenFd(read, e))
    }

    pub fn acquire(&self) -> io::Result<Acquired> {
        let mut byte = [0];
        (&self.read).read_exact(&mut byte)?;
        Ok(Acquired { byte: byte[0] })
    }

    pub fn try_acquire(&self) -> io::Result<Option<Acquired>> {
        let mut byte = [0];
        match (&self.read_nowait).read_exact(&mut byte) {
            Ok(()) => Ok(Some(Acquired { byte: byte[0] })),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Waits for a token, or until the other end of `stop` is closed.
    fn acquire_unless(&self, stop: &PipeReader) -> io::Result<Option<Acquired>> {
        let item = |handle| PollItem {
            handle,
            want: POLL_READ,
            ready: 0,
        };
        loop {
            let mut items = [item(stop.as_raw_handle()), item(self.read.as_raw_handle())];
            cvt(unaos_abi::poll(&mut items, FUTEX_FOREVER))?;
            if items[0].ready != 0 {
                return Ok(None);
            }
            // Another client may have been faster.
            if let Some(data) = self.try_acquire()? {
                return Ok(Some(data));
            }
        }
    }

    pub fn release(&self, data: Option<&Acquired>) -> io::Result<()> {
        // The byte of a token goes back as it came; without one any byte will do.
        let byte = data.map_or(b'+', |d| d.byte);
        (&self.write).write_all(&[byte])
    }

    pub fn string_arg(&self) -> String {
        format!(
            "{},{}",
            self.read.as_raw_handle(),
            self.write.as_raw_handle()
        )
    }

    pub fn available(&self) -> io::Result<usize> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "UnaOS does not say how many bytes are in a pipe",
        ))
    }

    pub fn configure(&self, cmd: &mut Command) {
        for end in [self.read.as_handle(), self.write.as_handle()] {
            let copy = end
                .try_clone_to_owned()
                .expect("no room for one more handle, for the child's jobserver");
            cmd.handle(end.as_raw_handle(), copy);
        }
    }
}

/// A handle of our own for what this program was given as `handle`. That one stays open, so that a
/// second client can be made from the same variable.
fn inherited(handle: RawHandle, check_pipe: bool) -> Result<OwnedHandle, FromEnvErrorInner> {
    let mut stat = FileStat::default();
    cvt(unaos_abi::stat(handle, &mut stat))
        .map_err(|e| FromEnvErrorInner::CannotOpenFd(handle, e))?;
    if check_pipe && stat.kind != FILE_KIND_PIPE {
        return Err(FromEnvErrorInner::NotAPipe(handle, None));
    }
    // SAFETY: it is open, and borrowed for this one call.
    unsafe { BorrowedHandle::borrow_raw(handle) }
        .try_clone_to_owned()
        .map_err(|e| FromEnvErrorInner::CannotOpenFd(handle, e))
}

#[derive(Debug)]
pub struct Helper {
    thread: JoinHandle<()>,
    stop: PipeWriter,
}

pub(crate) fn spawn_helper(
    client: crate::Client,
    state: Arc<super::HelperState>,
    mut f: Box<dyn FnMut(io::Result<crate::Acquired>) + Send>,
) -> io::Result<Helper> {
    let (stopped, stop) = io::pipe()?;
    let thread = Builder::new().spawn(move || {
        state.for_each_request(|_| match client.inner.acquire_unless(&stopped) {
            Ok(Some(data)) => f(Ok(crate::Acquired {
                client: client.inner.clone(),
                data,
                disabled: false,
            })),
            Ok(None) => {}
            Err(e) => f(Err(e)),
        });
    })?;

    Ok(Helper { thread, stop })
}

impl Helper {
    pub fn join(self) {
        // If the thread waits for a request, `HelperThread` has just told it that there will be no
        // more. If it waits for a token, this ends the wait.
        drop(self.stop);
        drop(self.thread.join());
    }
}
