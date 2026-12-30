// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! PIXELSIZE (LEDGER SR10620): a file read by ranges, so its size is not its picture's cost. A [`Feed`] is a decoder's view of
//! it, one window at a time; of bytes in memory it is those bytes.

use alloc::vec::Vec;

use crate::{Budget, Error};

/// A file, or bytes.
pub trait Source {
    fn len(&self) -> u64;
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// The bytes at `at`, all of `out`; false when they cannot be read.
    fn read(&self, at: u64, out: &mut [u8]) -> bool;
    /// The whole, when it is in memory.
    fn whole(&self) -> Option<&[u8]> {
        None
    }
}

impl Source for &[u8] {
    fn len(&self) -> u64 {
        (**self).len() as u64
    }
    fn read(&self, at: u64, out: &mut [u8]) -> bool {
        let from = usize::try_from(at).ok().and_then(|at| self.get(at..)).and_then(|s| s.get(..out.len()));
        from.map(|s| out.copy_from_slice(s)).is_some()
    }
    fn whole(&self) -> Option<&[u8]> {
        Some(self)
    }
}

/// What is read at once.
const WINDOW: usize = 256 << 10;

/// The bytes `at..at + len` of a source.
pub(crate) struct Feed<'a> {
    src: &'a dyn Source,
    whole: Option<&'a [u8]>,
    at: u64,
    len: usize,
    win: Vec<u8>,
    /// What of the feed is in `win`.
    base: usize,
    have: usize,
}

impl<'a> Feed<'a> {
    pub(crate) fn new(src: &'a dyn Source, budget: &Budget) -> Result<Self, Error> {
        Self::part(src, 0, src.len(), budget)
    }
    pub(crate) fn part(src: &'a dyn Source, at: u64, len: u64, budget: &Budget) -> Result<Self, Error> {
        if at.checked_add(len).is_none_or(|end| end > src.len()) {
            return Err(Error::Truncated);
        }
        let n = usize::try_from(len).map_err(|_| Error::TooLarge)?;
        let whole = match src.whole() {
            Some(w) => Some(w.get(at as usize..at as usize + n).ok_or(Error::Truncated)?),
            None => None,
        };
        let win = if whole.is_some() { Vec::new() } else { budget.zeroed(WINDOW.min(n))? };
        Ok(Feed { src, whole, at, len: n, win, base: 0, have: 0 })
    }
    pub(crate) fn len(&self) -> usize {
        self.len
    }
    #[inline]
    pub(crate) fn get(&mut self, i: usize) -> Option<u8> {
        match self.whole {
            Some(w) => w.get(i).copied(),
            None if i.wrapping_sub(self.base) < self.have => Some(self.win[i - self.base]),
            None => self.turn(i),
        }
    }
    /// The window that begins at `i`.
    #[cold]
    fn turn(&mut self, i: usize) -> Option<u8> {
        let n = self.win.len().min(self.len.checked_sub(i)?);
        self.have = 0;
        if n == 0 || !self.src.read(self.at + i as u64, &mut self.win[..n]) {
            return None;
        }
        (self.base, self.have) = (i, n);
        Some(self.win[0])
    }
    /// Bytes `at..` into `out`, as many as there are; their number.
    pub(crate) fn copy(&mut self, at: usize, out: &mut [u8]) -> usize {
        for (k, o) in out.iter_mut().enumerate() {
            match self.get(at + k) {
                Some(b) => *o = b,
                None => return k,
            }
        }
        out.len()
    }
    pub(crate) fn close(self, budget: &Budget) {
        budget.free(self.win);
    }
}
