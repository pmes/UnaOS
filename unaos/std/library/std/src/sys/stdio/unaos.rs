//! UnaOS: output is the console (`SYS_WRITE` on 1), which a launcher's pipe copies. A program has
//! one output stream, so stderr is the same one. Input is the program's own input ring: the keys
//! typed to it, or the bytes a launcher writes to its pipe, ended by `KEY_EOT`.
use unaos_abi::*;

use crate::io;
use crate::sys::pal::{call, cvt, sleep_ms};

/// Bytes handed to the kernel in one call.
const WRITE_MAX: usize = 16 * 1024;

pub struct Stdin {
    /// The rest of a character that did not fit the caller's buffer.
    rest: [u8; 4],
    len: u8,
    ended: bool,
}

/// The console takes only UTF-8. std's buffer above this may cut a character between two writes, so
/// a cut one waits here for its other bytes, and `flush` is an error while it does.
pub struct Stdout {
    cut: [u8; 4],
    len: u8,
}

/// Nothing is buffered above this, so nothing waits here: a write that ends inside a character is
/// an error at once.
pub struct Stderr;

impl Stdin {
    pub const fn new() -> Stdin {
        Stdin { rest: [0; 4], len: 0, ended: false }
    }

    fn take_rest(&mut self, buf: &mut [u8]) -> usize {
        let n = buf.len().min(self.len as usize);
        buf[..n].copy_from_slice(&self.rest[..n]);
        self.rest.copy_within(n.., 0);
        self.len -= n as u8;
        n
    }
}

impl io::Read for Stdin {
    /// Waits for at least one byte. No echo and no line editing: the kernel delivers keys, not
    /// lines.
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let mut n = self.take_rest(buf);
        if crate::mem::take(&mut self.ended) && n == 0 {
            return Ok(0);
        }
        while n < buf.len() {
            // SAFETY: neither call takes a pointer.
            let ev = unsafe { call(SYS_INPUT_POLL, 0, 0, 0, 0) };
            if ev == EAGAIN {
                if n > 0 {
                    break;
                }
                if !crate::sys::pipe::Link::pay_ends() {
                    sleep_ms(2);
                    continue;
                }
                cvt(unsafe { call(SYS_INPUT_WAIT, 0, 0, 0, 0) })?;
                continue;
            }
            let ev = cvt(ev)?;
            let kind = (ev >> INPUT_EV_TYPE_SHIFT) & INPUT_EV_TYPE_MASK;
            if kind == INPUT_EV_KEY_DOWN {
                let b = ev as u8;
                if b == KEY_EOT {
                    self.ended = n > 0; // the bytes first, the end on the next read
                    break;
                }
                buf[n] = b;
                n += 1;
            } else if kind == INPUT_EV_CHAR
                && let Some(c) = char::from_u32(ev as u32)
            {
                self.len = c.encode_utf8(&mut self.rest).len() as u8;
                n += self.take_rest(&mut buf[n..]);
            }
            // Any other event (pointer, key release, window) is not input text.
        }
        Ok(n)
    }
}

/// Writes text, all of it unless the kernel refuses; the count is what it took.
fn console(text: &[u8]) -> io::Result<usize> {
    // SAFETY: `text` is readable for its length.
    cvt(unsafe { call(SYS_WRITE, 1, text.as_ptr() as u64, text.len() as u64, 0) })
        .map(|n| n as usize)
}

const NOT_TEXT: io::Error =
    io::const_error!(io::ErrorKind::InvalidData, "the UnaOS console takes UTF-8 text only");

impl Stdout {
    pub const fn new() -> Stdout {
        Stdout { cut: [0; 4], len: 0 }
    }
}

impl io::Write for Stdout {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        if self.len > 0 {
            // One byte at a time until the cut character is whole or is not one.
            self.cut[self.len as usize] = buf[0];
            let have = &self.cut[..self.len as usize + 1];
            match crate::str::from_utf8(have) {
                Ok(_) => {
                    let n = console(have)?;
                    self.len = 0;
                    if n == 0 {
                        return Ok(0);
                    }
                }
                Err(e) if e.error_len().is_none() => self.len += 1,
                Err(_) => {
                    self.len = 0;
                    return Err(NOT_TEXT);
                }
            }
            return Ok(1);
        }
        let part = &buf[..buf.len().min(WRITE_MAX)];
        match crate::str::from_utf8(part) {
            Ok(_) => console(part),
            Err(e) if e.valid_up_to() > 0 => console(&part[..e.valid_up_to()]),
            Err(e) if e.error_len().is_none() => {
                self.cut[..part.len()].copy_from_slice(part);
                self.len = part.len() as u8;
                Ok(part.len())
            }
            Err(_) => Err(NOT_TEXT),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        if self.len > 0 { Err(NOT_TEXT) } else { Ok(()) }
    }
}

impl Stderr {
    pub const fn new() -> Stderr {
        Stderr
    }
}

impl io::Write for Stderr {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let part = &buf[..buf.len().min(WRITE_MAX)];
        let text = match crate::str::from_utf8(part) {
            Ok(_) => part,
            Err(e) => &part[..e.valid_up_to()],
        };
        if text.is_empty() && !buf.is_empty() { Err(NOT_TEXT) } else { console(text) }
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub const STDIN_BUF_SIZE: usize = 1024;

pub fn is_ebadf(_err: &io::Error) -> bool {
    false
}

pub fn panic_output() -> Option<impl io::Write> {
    Some(Stderr::new())
}
