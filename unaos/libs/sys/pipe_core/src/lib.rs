// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! PIPECORE: one pipe between programs. A [`Pipe`] keeps the bytes in order and counts who still holds each end; it says
//! when a caller has to wait and who has to be woken. It does neither itself: the kernel holds it under a lock, puts the
//! caller to sleep on [`Read::Wait`] / [`Write::Wait`] and asks again after a wake.
//!
//! The rules:
//! * No byte is dropped. A writer with no room waits.
//! * Any bytes, not only text.
//! * A reader waits for at least one byte. It is told [`Read::End`] when the pipe is empty and nobody holds the write end.
//! * A writer is told [`Write::Broken`] when nobody holds the read end; what is still in the pipe is lost with its reader.
//! * A write of at most [`WHOLE`] bytes goes in as one piece or waits, so lines of two writers do not mix. A longer one
//!   takes what fits and says how much.
//!
//! Whom to wake: after [`Read::Got`] the writers, after [`Write::Took`] the readers, after a close that answers `true` the
//! other end. All of them, not one: a small room may be too little for the first writer and enough for the second.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::boxed::Box;

/// The longest write that is never split, POSIX's PIPE_BUF on Linux.
pub const WHOLE: usize = 4096;

/// One end of a pipe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Read,
    Write,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Read {
    /// So many bytes were taken. 0 only for a caller that asked for none.
    Got(usize),
    /// Empty, and no writer is left.
    End,
    /// Empty: wait for a writer.
    Wait,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Write {
    /// So many bytes are in the pipe. 0 only for a caller that brought none.
    Took(usize),
    /// No reader is left.
    Broken,
    /// No room: wait for a reader.
    Wait,
}

/// What a caller would not have to wait for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ready {
    /// This end's read or write would answer at once, if only with the end or an error.
    pub now: bool,
    /// Nobody holds the other end.
    pub over: bool,
}

pub struct Pipe {
    ring: Box<[u8]>,
    head: usize,
    len: usize,
    /// Bytes taken so far.
    taken: u64,
    readers: u32,
    writers: u32,
}

impl Pipe {
    /// A pipe over `ring`, with one holder of each end. `None` if the ring is too small for a [`WHOLE`] write, which could
    /// then never go in.
    pub fn new(ring: Box<[u8]>) -> Option<Pipe> {
        (ring.len() >= WHOLE).then_some(Pipe { ring, head: 0, len: 0, taken: 0, readers: 1, writers: 1 })
    }

    fn holders(&mut self, end: End) -> &mut u32 {
        match end {
            End::Read => &mut self.readers,
            End::Write => &mut self.writers,
        }
    }

    /// One more holder of `end`. `false`: nobody holds it, so there is nothing to duplicate, or it cannot be counted.
    #[must_use]
    pub fn dup(&mut self, end: End) -> bool {
        let n = self.holders(end);
        match n.checked_add(1) {
            Some(more) if *n > 0 => {
                *n = more;
                true
            }
            _ => false,
        }
    }

    /// A holder of `end` is gone, however it went. `true`: it was the last, so wake everyone at the other end.
    #[must_use]
    pub fn close(&mut self, end: End) -> bool {
        let n = self.holders(end);
        let last = *n == 1;
        *n = n.saturating_sub(1);
        last
    }

    /// Nobody holds either end: the pipe can go.
    pub fn unheld(&self) -> bool {
        self.readers == 0 && self.writers == 0
    }

    fn room(&self) -> usize {
        self.ring.len() - self.len
    }

    /// Take the oldest bytes, at most `out.len()`.
    pub fn read(&mut self, out: &mut [u8]) -> Read {
        if out.is_empty() {
            return Read::Got(0);
        }
        let (place, n) = self.peek(out);
        match self.look() {
            Read::Got(_) if self.take(place, n) => Read::Got(n),
            other => other,
        }
    }

    /// How many bytes there are, [`Read::End`] or [`Read::Wait`]. Takes none.
    pub fn look(&self) -> Read {
        match self.len {
            0 if self.writers == 0 => Read::End,
            0 => Read::Wait,
            n => Read::Got(n),
        }
    }

    /// Copy the oldest bytes without taking them: where they are, for [`Pipe::take`], and how many. With the two a reader
    /// can hand the bytes on without the pipe's lock, and they are still here if that fails.
    pub fn peek(&self, out: &mut [u8]) -> (u64, usize) {
        let n = out.len().min(self.len);
        let first = n.min(self.ring.len() - self.head);
        out[..first].copy_from_slice(&self.ring[self.head..self.head + first]);
        out[first..n].copy_from_slice(&self.ring[..n - first]);
        (self.taken, n)
    }

    /// Take the `n` bytes [`Pipe::peek`] gave at `place`. `false`: another reader took some meanwhile; look again.
    #[must_use]
    pub fn take(&mut self, place: u64, n: usize) -> bool {
        let here = place == self.taken && n <= self.len;
        if here {
            self.head = (self.head + n) % self.ring.len();
            self.len -= n;
            self.taken += n as u64;
        }
        here
    }

    /// Put bytes in: all of them if there are at most [`WHOLE`], else as many as fit.
    pub fn write(&mut self, bytes: &[u8]) -> Write {
        if bytes.is_empty() {
            return Write::Took(0);
        }
        if self.readers == 0 {
            return Write::Broken;
        }
        if self.room() < bytes.len().min(WHOLE) {
            return Write::Wait;
        }
        let n = bytes.len().min(self.room());
        let at = (self.head + self.len) % self.ring.len();
        let first = n.min(self.ring.len() - at);
        self.ring[at..at + first].copy_from_slice(&bytes[..first]);
        self.ring[..n - first].copy_from_slice(&bytes[first..n]);
        self.len += n;
        Write::Took(n)
    }

    /// Whether a caller at `end` would have to wait. A writer is ready when a [`WHOLE`] write fits.
    pub fn ready(&self, end: End) -> Ready {
        let (over, now) = match end {
            End::Read => (self.writers == 0, self.len > 0),
            End::Write => (self.readers == 0, self.room() >= WHOLE),
        };
        Ready { now: now || over, over }
    }
}
