// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! PIXELSIZE (LEDGER SR10620): what ONE job over an untrusted file may make, hold and do. This file stands alone (`alloc` and
//! nothing else), to be copied into any crate that reads files.
//!
//! No number read from a file sizes a buffer or a loop before it is put to a [`Budget`]. The budget keeps the running sums
//! itself: every buffer is taken through it (small ones too) and given back to it, every piece of work is charged to it
//! BEFORE it is done, and past a limit the answer is [`Over`], which names the limit. One `Budget` is one job: pass it by
//! reference to everything the job calls, and make a new one for the next.
//!
//! What a unit of output or of work is, the crate that copies this says (pixel_core: a pixel, and about a nanosecond).

use alloc::vec::Vec;
use core::cell::Cell;
use core::mem::size_of;

/// The limit a job met.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Limit {
    /// What it makes.
    Pixels,
    /// What it holds at one moment.
    Bytes,
    /// What it does.
    Work,
    /// The machine's memory, which had no room now though the job was within its bytes.
    Memory,
    /// Not a limit: nobody wants the job any more ([`Budget::with_stop`]).
    Stopped,
}

/// The one error of this file: the job is over its budget, at this limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Over(pub Limit);

impl core::fmt::Display for Over {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self.0 {
            Limit::Pixels => "over budget: output",
            Limit::Bytes => "over budget: memory",
            Limit::Work => "over budget: work",
            Limit::Memory => "out of memory",
            Limit::Stopped => "stopped",
        })
    }
}

/// A heap others take from too.
#[derive(Clone, Copy, Debug)]
pub struct Heap {
    /// The bytes free now (it may take the heap's lock).
    pub free: fn() -> usize,
    /// The bytes that stay free whatever a job was promised.
    pub keep: u64,
    /// The most one job is promised.
    pub cap: u64,
}

/// `(free, keep, cap)`, for a heap's owner that does not name this type.
impl From<(fn() -> usize, u64, u64)> for Heap {
    fn from((free, keep, cap): (fn() -> usize, u64, u64)) -> Heap {
        Heap { free, keep, cap }
    }
}

impl Heap {
    /// What a job is promised now: half of what is free, or what is over `keep`, or `cap`, the least of them; but where there
    /// is little, a small job's [`SMALL`] while that leaves [`SMALL_KEEP`].
    pub fn share(&self) -> u64 {
        self.now((self.free)() as u64).1
    }
    /// The heap as a job begun with `free` bytes free has it, and its promise: a small job keeps less free as it goes on, too.
    fn now(&self, free: u64) -> (Heap, u64) {
        let large = (free / 2).min(free.saturating_sub(self.keep)).min(self.cap);
        let small = SMALL.min(free.saturating_sub(SMALL_KEEP));
        if small > large { (Heap { keep: SMALL_KEEP.min(self.keep), cap: SMALL.min(self.cap), ..*self }, small) } else { (*self, large) }
    }
}

/// A picture of 256 x 256 can be made in this, and is on a heap in use. (SR10620)
const SMALL: u64 = 1 << 20;
const SMALL_KEEP: u64 = 4 << 20;

/// The heap is asked again each time this many more bytes were taken.
const ASK_EACH: u64 = 64 << 10;
/// Whether to stop is asked each time this much more work was charged.
const LOOK_EACH: u64 = 1 << 20;

/// One job's limits and what it has used of them. See the file's own words.
#[derive(Debug)]
pub struct Budget {
    output: u64,
    bytes: u64,
    work: u64,
    heap: Option<Heap>,
    /// Asked while the job is done: does nobody want it any more?
    stop: Option<fn() -> bool>,
    /// Work charged since it was asked.
    unlooked: Cell<u64>,
    /// `spent` ends here until the next [`lap`](Self::lap).
    end: Cell<u64>,
    spent: Cell<u64>,
    /// Work was refused in this lap: all of it is, from there on.
    refused: Cell<bool>,
    held: Cell<u64>,
    most: Cell<u64>,
    unasked: Cell<u64>,
}

impl Budget {
    /// The limits a constructor of one limit gives the other two: 64 Mi units, 256 MiB, 4 Gi units.
    #[cfg(any(test, feature = "host"))]
    pub const OUTPUT: u64 = 1 << 26;
    #[cfg(any(test, feature = "host"))]
    pub const BYTES: u64 = 1 << 28;
    #[cfg(any(test, feature = "host"))]
    pub const WORK: u64 = 1 << 32;

    /// All three limits.
    pub const fn new(output: u64, bytes: u64, work: u64) -> Budget {
        Budget { output, bytes, work, heap: None, stop: None, unlooked: Cell::new(0), end: Cell::new(work), spent: Cell::new(0), refused: Cell::new(false), held: Cell::new(0), most: Cell::new(0), unasked: Cell::new(0) }
    }
    /// `n` units of output; [`BYTES`](Self::BYTES) and [`WORK`](Self::WORK).
    #[cfg(any(test, feature = "host"))]
    pub const fn of_output(n: u64) -> Budget {
        Self::new(n, Self::BYTES, Self::WORK)
    }
    /// `n` bytes at one moment; [`OUTPUT`](Self::OUTPUT) and [`WORK`](Self::WORK).
    #[cfg(any(test, feature = "host"))]
    pub const fn of_bytes(n: u64) -> Budget {
        Self::new(Self::OUTPUT, n, Self::WORK)
    }
    /// `n` units of work; [`OUTPUT`](Self::OUTPUT) and [`BYTES`](Self::BYTES).
    #[cfg(any(test, feature = "host"))]
    pub const fn of_work(n: u64) -> Budget {
        Self::new(Self::OUTPUT, Self::BYTES, n)
    }
    /// For a program on a host with gigabytes and a person who can stop it, and for nothing else: 128 Mi units of output,
    /// 1.5 GiB, 64 Gi units of work. (The kernel builds this crate without the feature these four need.)
    #[cfg(any(test, feature = "host"))]
    pub const fn for_host() -> Budget {
        Self::new(1 << 27, 3 << 29, 1 << 36)
    }
    /// A job on `heap`: its bytes are what the heap promises now, and the heap is asked again as they are taken.
    pub fn on_heap(output: u64, heap: Heap, work: u64) -> Budget {
        let (heap, bytes) = heap.now((heap.free)() as u64);
        Budget { heap: Some(heap), ..Self::new(output, bytes, work) }
    }

    /// This job, `n` units of output.
    pub fn with_output(self, n: u64) -> Budget {
        Budget { output: n, ..self }
    }
    /// This job, ended when `stop` answers true (a person closed the window): [`Limit::Stopped`]. It is asked often, from the
    /// job's own thread, so it only looks at something.
    pub fn with_stop(self, stop: fn() -> bool) -> Budget {
        Budget { stop: Some(stop), ..self }
    }
    /// Ask it now: in a loop whose work was charged before it. (And whether work was refused where nobody could say so: a
    /// file's bytes that were not read look like its end.)
    pub fn go_on(&self) -> Result<(), Over> {
        self.unlooked.set(0);
        if self.refused.get() {
            return Err(Over(Limit::Work));
        }
        if self.stop.is_some_and(|s| s()) { Err(Over(Limit::Stopped)) } else { Ok(()) }
    }

    /// The job's stop flag, for a decoder with a budget of its own.
    pub fn stop(&self) -> Option<fn() -> bool> {
        self.stop
    }
    /// The heap the job is on, for the same.
    pub fn heap(&self) -> Option<Heap> {
        self.heap
    }
    /// Bytes this job may still take.
    pub fn room(&self) -> u64 {
        self.bytes.saturating_sub(self.held.get())
    }
    /// Bytes held now, and the most held at one moment.
    pub fn held(&self) -> u64 {
        self.held.get()
    }
    pub fn most_held(&self) -> u64 {
        self.most.get()
    }
    /// The work done, and what may still be done (before the next [`lap`](Self::lap)).
    pub fn spent(&self) -> u64 {
        self.spent.get()
    }
    pub fn left(&self) -> u64 {
        self.end.get().saturating_sub(self.spent.get())
    }

    /// Charge `n` units of work, before they are done.
    #[inline]
    pub fn spend(&self, n: u64) -> Result<(), Over> {
        let sum = self.spent.get().saturating_add(n);
        if sum > self.end.get() || self.refused.get() {
            return Err(self.refuse());
        }
        self.spent.set(sum);
        let u = self.unlooked.get().saturating_add(n);
        self.unlooked.set(u);
        if u >= LOOK_EACH { self.go_on() } else { Ok(()) }
    }
    /// No more work in this lap.
    pub(crate) fn refuse(&self) -> Over {
        self.refused.set(true);
        Over(Limit::Work)
    }
    /// Begin a step of a job done in steps: it may do `n` units, and the whole job no more than its own work.
    pub fn lap(&self, n: u64) {
        self.end.set(self.spent.get().saturating_add(n).min(self.work));
        self.refused.set(false);
    }
    /// Begin the whole job's work again (an animation that plays from its start).
    pub fn restart(&self) {
        self.spent.set(0);
        self.end.set(self.work);
        self.refused.set(false);
    }

    /// `n` units of output are asked for.
    pub fn makes(&self, n: u64) -> Result<(), Over> {
        if n > self.output { Err(Over(Limit::Pixels)) } else { Ok(()) }
    }
    /// Would `n` more bytes fit? Asked before work that would be lost if they did not.
    pub fn fits(&self, n: u64) -> Result<(), Over> {
        if n > self.room() { Err(Over(Limit::Bytes)) } else { Ok(()) }
    }

    /// Count `n` bytes held: before an allocation this file does not make itself.
    pub fn take(&self, n: u64) -> Result<(), Over> {
        self.fits(n)?;
        if let Some(h) = self.heap {
            let ask = self.unasked.get().saturating_add(n);
            self.unasked.set(ask);
            if ask >= ASK_EACH {
                if ((h.free)() as u64) < n.saturating_add(h.keep) {
                    return Err(Over(Limit::Memory));
                }
                self.unasked.set(0);
            }
        }
        self.made(n)
    }
    /// Count `n` bytes held that are allocated already: the heap gave them, and is not asked for them again.
    pub(crate) fn made(&self, n: u64) -> Result<(), Over> {
        self.fits(n)?;
        let held = self.held.get() + n;
        self.held.set(held);
        self.most.set(self.most.get().max(held));
        Ok(())
    }
    /// `n` bytes taken before are free again.
    pub fn give(&self, n: u64) {
        debug_assert!(n <= self.held.get(), "{n} bytes given back of {} held", self.held.get());
        self.held.set(self.held.get().saturating_sub(n));
    }
    /// Give back everything taken since [`held`](Self::held) answered `held` (all of it dropped already).
    pub fn give_to(&self, held: u64) {
        self.held.set(self.held.get().min(held));
    }
    /// Drop `v` and give its bytes back.
    pub fn free<T>(&self, v: Vec<T>) {
        self.give(bytes_of::<T>(v.capacity()));
    }

    /// Room for `n`, and nothing in it.
    pub fn empty<T>(&self, n: usize) -> Result<Vec<T>, Over> {
        self.take(bytes_of::<T>(n))?;
        let mut v = Vec::new();
        if v.try_reserve_exact(n).is_err() {
            self.give(bytes_of::<T>(n));
            return Err(Over(Limit::Memory));
        }
        Ok(v)
    }
    /// `n` times `x`.
    pub fn filled<T: Clone>(&self, n: usize, x: T) -> Result<Vec<T>, Over> {
        let mut v = self.empty(n)?;
        v.resize(n, x);
        Ok(v)
    }
    pub fn zeroed(&self, n: usize) -> Result<Vec<u8>, Over> {
        self.filled(n, 0)
    }
    pub fn copied<T: Copy>(&self, s: &[T]) -> Result<Vec<T>, Over> {
        let mut v = self.empty(s.len())?;
        v.extend_from_slice(s);
        Ok(v)
    }
    /// `x` pushed on a vector of this budget's; it grows by doubling, the old and the new held while it moves.
    pub fn push<T>(&self, v: &mut Vec<T>, x: T) -> Result<(), Over> {
        self.grow(v, 1)?;
        v.push(x);
        Ok(())
    }
    /// `s` appended, as [`push`](Self::push).
    pub fn append<T: Copy>(&self, v: &mut Vec<T>, s: &[T]) -> Result<(), Over> {
        self.grow(v, s.len())?;
        v.extend_from_slice(s);
        Ok(())
    }
    fn grow<T>(&self, v: &mut Vec<T>, more: usize) -> Result<(), Over> {
        let had = v.capacity();
        if had - v.len() >= more {
            return Ok(());
        }
        let n = v.len().saturating_add(more).max(had.saturating_mul(2)).max(4);
        self.take(bytes_of::<T>(n))?;
        let done = v.try_reserve_exact(n - v.len()).is_ok();
        self.give(bytes_of::<T>(if done { had } else { n }));
        if done { Ok(()) } else { Err(Over(Limit::Memory)) }
    }
}

fn bytes_of<T>(n: usize) -> u64 {
    (n as u64).saturating_mul(size_of::<T>() as u64)
}
