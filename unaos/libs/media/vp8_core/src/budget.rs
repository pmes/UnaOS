// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CODECSIZE (LEDGER SR10630, SR10635): what one picture decoder may make, hold and cost. ONE file for the four cores:
//! vp8_core owns it, and h264_core, av1_core and vp9_core compile the same file by `#[path]`. What differs between them
//! (the default, the costs, how bytes are counted) is each crate's own `limits.rs`.
//!
//! No number a stream states sizes a buffer or a loop before it is held to the caller's [`Budget`]. The words of a refusal
//! are a [`Refused`], so a face can tell a person which it was: `Error::refusal`.

use alloc::vec::Vec;
use core::cell::Cell;

/// The shape is pixel_core's: three limits, and the heap itself.
#[derive(Clone, Copy, Debug)]
pub struct Budget {
    /// Luma samples of one frame.
    pub max_pixels: u64,
    /// Bytes held at one moment by everything the decoder keeps: references, the frame being decoded with its records, the
    /// pictures not yet taken. The compressed data is not counted.
    pub max_bytes: u64,
    /// Units of work one call may cost (a packet, or whatever the caller hands over at once), a unit being about a
    /// nanosecond of an optimised host build. Counted before each piece is done, whatever road leads to it.
    pub max_work: u64,
    /// The heap others take from too, asked again at each allocation.
    pub live: Option<Live>,
}

/// `free` says what the heap has now; `keep` bytes stay free whatever the decoder was promised.
#[derive(Clone, Copy, Debug)]
pub struct Live {
    pub free: fn() -> usize,
    pub keep: u64,
}

impl Budget {
    /// At least four times the largest real use of this codec: the crate's `limits.rs` states it.
    pub const DEFAULT: Budget = crate::limits::DEFAULT;

    /// `bytes` in all, and the default's work; a frame cannot have more samples than bytes.
    pub const fn of_bytes(bytes: u64) -> Budget {
        Budget { max_pixels: bytes, max_bytes: bytes, max_work: Self::DEFAULT.max_work, live: None }
    }
}

impl Default for Budget {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Why a stream was refused that may be a good one: which limit it met.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// A frame of more samples than [`Budget::max_pixels`].
    Pixels,
    /// More than [`Budget::max_bytes`] would be held.
    Bytes,
    /// More than [`Budget::max_work`] would be done. It stands until [`Meter::set`]: a caller that goes on pays once.
    Work,
    /// The heap had no room, whatever the budget said.
    Memory,
}

/// [`Refused::Memory`]'s words.
pub const NO_MEMORY: &str = "out of memory";

impl Refused {
    pub const fn words(self) -> &'static str {
        match self {
            Refused::Pixels => "over the decode budget: pixels",
            Refused::Bytes => "over the decode budget: bytes held",
            Refused::Work => "over the decode budget: work",
            Refused::Memory => NO_MEMORY,
        }
    }

    /// The refusal these are the words of.
    pub fn of(words: &str) -> Option<Refused> {
        [Refused::Pixels, Refused::Bytes, Refused::Work, Refused::Memory].into_iter().find(|r| r.words() == words)
    }
}

/// A [`Budget`] and the running count against it. Every allocation and every piece of work asks it first.
#[derive(Clone, Debug, Default)]
pub struct Meter {
    budget: Budget,
    spent: Cell<u64>,
    spent_out: Cell<bool>,
}

impl Meter {
    pub fn new(budget: Budget) -> Meter {
        Meter { budget, ..Meter::default() }
    }

    pub fn budget(&self) -> Budget {
        self.budget
    }

    /// Another budget; one that had run out of work begins again.
    pub fn set(&mut self, budget: Budget) {
        *self = Meter::new(budget);
    }

    /// The work of the call going on, or of the last one.
    pub fn spent(&self) -> u64 {
        self.spent.get()
    }

    /// The caller's next call: its work is counted from nothing, unless an earlier one ran out.
    pub fn begin(&self) -> Result<(), Refused> {
        if self.spent_out.get() {
            return Err(Refused::Work);
        }
        self.spent.set(0);
        Ok(())
    }

    /// `n` things at `cost` each are about to be done.
    pub fn charge(&self, n: usize, cost: u64) -> Result<(), Refused> {
        let sum = self.spent.get().saturating_add((n as u64).saturating_mul(cost));
        if self.spent_out.get() || sum > self.budget.max_work {
            self.spent_out.set(true);
            return Err(Refused::Work);
        }
        self.spent.set(sum);
        Ok(())
    }

    /// A frame of `n` samples is about to be made.
    pub fn pixels(&self, n: u64) -> Result<(), Refused> {
        if n > self.budget.max_pixels { Err(Refused::Pixels) } else { Ok(()) }
    }

    /// `n` bytes are about to be held, all told.
    pub fn bytes(&self, n: u64) -> Result<(), Refused> {
        if n > self.budget.max_bytes { Err(Refused::Bytes) } else { Ok(()) }
    }

    /// `n` more bytes are about to be taken: the live heap keeps its own. (Under a page is not worth its lock.)
    pub fn take(&self, n: usize) -> Result<(), Refused> {
        match self.budget.live {
            Some(l) if n >= 4096 && ((l.free)() as u64) < (n as u64).saturating_add(l.keep) => Err(Refused::Memory),
            _ => Ok(()),
        }
    }

    /// Room for `n`, and nothing in it. The live heap is asked, and the filling is work (8 bytes a unit).
    pub fn room<T>(&self, n: usize) -> Result<Vec<T>, Refused> {
        let bytes = n.saturating_mul(size_of::<T>());
        self.charge(bytes / 8, 1)?;
        self.take(bytes)?;
        let mut o = Vec::new();
        o.try_reserve_exact(n).map_err(|_| Refused::Memory)?;
        Ok(o)
    }

    /// `n` times `v`.
    pub fn filled<T: Clone>(&self, n: usize, v: T) -> Result<Vec<T>, Refused> {
        let mut o = self.room(n)?;
        o.resize(n, v);
        Ok(o)
    }

    pub fn copied<T: Clone>(&self, s: &[T]) -> Result<Vec<T>, Refused> {
        let mut o = self.room(s.len())?;
        o.extend_from_slice(s);
        Ok(o)
    }
}
