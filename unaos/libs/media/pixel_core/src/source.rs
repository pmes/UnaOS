// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! PIXELSIZE (LEDGER SR10620): a file read by ranges, so its size is not its picture's cost. A [`Feed`] is a decoder's view of
//! it, one window at a time; of bytes in memory it is those bytes.

use alloc::vec::Vec;

use crate::{Budget, Error, cost};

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

/// What is read at once, at most, and where the place is a new one.
const WINDOW: usize = 256 << 10;
const FIRST: usize = 4 << 10;
/// A picture reads its file a few times over at the most (its scans, a smaller size when one does not fit): this often, and this
/// much for a small one.
const TIMES: u64 = 16;
const MORE: u64 = 16 << 20;

/// The bytes `at..at + len` of a source.
///
/// The window follows the reader: it doubles while it is left at its end, or at its beginning (a BMP's rows are stored from the
/// last to the first), and begins small at any other place. What is read is charged to the budget, and past [`TIMES`] the
/// source's length it is refused: the reader sees an end, and [`Budget::go_on`] has the error.
pub(crate) struct Feed<'a> {
    src: &'a dyn Source,
    whole: Option<&'a [u8]>,
    at: u64,
    len: usize,
    win: Vec<u8>,
    /// What of the feed is in `win`.
    base: usize,
    have: usize,
    budget: &'a Budget,
    /// What may still be read.
    left: u64,
}

impl<'a> Feed<'a> {
    pub(crate) fn new(src: &'a dyn Source, budget: &'a Budget) -> Result<Self, Error> {
        Self::part(src, 0, src.len(), budget)
    }
    pub(crate) fn part(src: &'a dyn Source, at: u64, len: u64, budget: &'a Budget) -> Result<Self, Error> {
        if at.checked_add(len).is_none_or(|end| end > src.len()) {
            return Err(Error::Truncated);
        }
        let n = usize::try_from(len).map_err(|_| Error::TooLarge)?;
        let whole = match src.whole() {
            Some(w) => Some(w.get(at as usize..at as usize + n).ok_or(Error::Truncated)?),
            None => None,
        };
        let win = if whole.is_some() { Vec::new() } else { budget.zeroed(WINDOW.min(n))? };
        Ok(Feed { src, whole, at, len: n, win, base: 0, have: 0, budget, left: len.saturating_mul(TIMES).saturating_add(MORE) })
    }
    pub(crate) fn len(&self) -> usize {
        self.len
    }
    #[inline]
    pub(crate) fn get(&mut self, i: usize) -> Option<u8> {
        match self.whole {
            Some(w) => w.get(i).copied(),
            None if i.wrapping_sub(self.base) < self.have => Some(self.win[i - self.base]),
            None => self.turn(i, 1).then(|| self.win[i - self.base]),
        }
    }
    /// A window with `need` bytes from `i` in it (no more than the window holds, and all in the feed).
    #[cold]
    fn turn(&mut self, i: usize, need: usize) -> bool {
        let Some(rest) = self.len.checked_sub(i).filter(|r| *r >= need && need > 0) else { return false };
        let back = self.have > 0 && i + need == self.base;
        let n = if back || i == self.base + self.have { self.have * 2 } else { 0 }.max(FIRST).max(need).min(self.win.len());
        let (from, n) = if back { ((i + need).saturating_sub(n), n.min(i + need)) } else { (i, n.min(rest)) };
        self.have = 0;
        if self.left < n as u64 {
            self.budget.refuse();
            return false;
        }
        if self.budget.spend(cost::READ + n as u64 * cost::READ_BYTE).is_err() || !self.src.read(self.at + from as u64, &mut self.win[..n]) {
            return false;
        }
        self.left -= n as u64;
        (self.base, self.have) = (from, n);
        true
    }
    /// Bytes `at..` into `out`, as many as there are; their number.
    pub(crate) fn copy(&mut self, at: usize, out: &mut [u8]) -> usize {
        let n = out.len().min(self.len.saturating_sub(at));
        if n == 0 {
            return 0;
        }
        let mut end = n;
        if let Some(w) = self.whole {
            out[..n].copy_from_slice(&w[at..at + n]);
            return n;
        }
        // The window begins inside of it: its tail first, for what is before it takes the window's place.
        if at < self.base && at + n > self.base && at + n <= self.base + self.have {
            end = self.base - at;
            out[end..n].copy_from_slice(&self.win[..n - end]);
        }
        let mut k = 0;
        while k < end {
            let i = at + k;
            if i.wrapping_sub(self.base) >= self.have && !self.turn(i, (end - k).min(self.win.len())) {
                return k;
            }
            let from = i - self.base;
            let m = (end - k).min(self.have - from);
            out[k..k + m].copy_from_slice(&self.win[from..from + m]);
            k += m;
        }
        n
    }
    pub(crate) fn close(self, budget: &Budget) {
        budget.free(self.win);
    }
}
