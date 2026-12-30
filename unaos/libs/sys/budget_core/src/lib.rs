// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! BUDGETCORE (LEDGER SR10636, SR10637): what one reader of a stranger's file may make, hold and do. The file is
//! attacker-shaped, so no number read from it sizes a buffer or a loop before it is held to the caller's [`Budget`], by a
//! [`Meter`]. Past it the answer is a [`Refused`], which says which limit.
//!
//! THERE IS NO DEFAULT. Every caller states its room: the kernel and a ring-3 program with a [`Live`] heap of their own, a
//! host program with `Budget::for_host` (the `std` feature).
//!
//! THE UNIT OF WORK IS A COUNT, NOT A TIME. One unit is one basic step on one item: one sample, coefficient or decoded
//! symbol is read, has one addition, multiplication, comparison or table look-up done to it, and is written; or eight plain
//! bytes are cleared or copied. A core states what each of its pieces counts (a macroblock, a filtered block, a byte in) as
//! constants, its dearest tools assumed. They are fixed: a faster or slower build does not change them, so a file is refused
//! alike on every machine. How many units a machine does in a second is that machine's own measure. A caller that means a
//! time has a clock and [`Budget::stop`].
//!
//! THE STOP RULE. A reader asks [`Meter::charge`] at least every [`STEP`] units, so whoever stops it is answered soon. A loop
//! over rows or blocks takes them from [`Meter::steps`], which has each paid for before it is handed out. A buffer made is
//! one step however long it is. Each core tests [`Meter::widest`].
//!
//! HOW A READER USES IT:
//!
//! ```
//! use budget_core::{Budget, Meter, Refused};
//!
//! const ROW: u64 = 3; // units a sample
//!
//! fn read(m: &Meter, file: &[u8]) -> Result<Vec<u8>, Refused> {
//!     m.begin()?;                                       // a new call: its work is counted from nothing
//!     let (w, h) = (file[0] as usize, file[1] as usize);
//!     m.pixels((w * h) as u64)?;                        // the picture is allowed at all
//!     m.hold_total((w * h + w) as u64)?;                // early: all it will hold, before any of it is made
//!     let mut line = m.filled(w, 0u8)?;                 // each buffer asks too, whatever was held
//!     let mut out = m.room(w * h)?;
//!     for y in m.steps(h, w as u64 * ROW) {             // a row is paid for before it is done
//!         line.fill(file[2] ^ y? as u8);
//!         out.extend_from_slice(&line);
//!     }
//!     m.give_back(line);                                // a buffer that goes before the call ends
//!     m.release_to(out.capacity() as u64);              // the end: what is still held
//!     Ok(out)
//! }
//!
//! let m = Meter::new(Budget::new(1 << 16, 1 << 20, 1 << 20));
//! assert_eq!(read(&m, &[4, 2, 9]).unwrap(), [9, 9, 9, 9, 8, 8, 8, 8]);
//! let small = Meter::new(Budget::new(1 << 16, 7, 1 << 20));
//! assert_eq!(read(&small, &[4, 2, 9]), Err(Refused::Bytes));
//! ```

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

use alloc::vec::Vec;
use core::cell::Cell;
use core::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// The most units between two asks.
pub const STEP: u64 = 10_000_000;

/// The most one reader may make, hold and do.
#[derive(Clone, Copy, Debug)]
pub struct Budget {
    /// Samples (pixels) of one frame, or of a still's whole output.
    pub max_pixels: u64,
    /// Bytes held at one moment by everything the reader keeps, its output included and the file itself not.
    pub max_bytes: u64,
    /// Units of work of one call (a packet, a still, a step of an animation). Counted before each piece is done.
    pub max_work: u64,
    /// The heap others take from too.
    pub live: Option<Live>,
    /// Asked as work is counted: `true` ends the call with [`Refused::Stopped`]. For a reader whose caller may stop waiting.
    pub stop: Option<fn() -> bool>,
}

/// A heap others take from too. The `account` is drawn on first; `free` (what the heap has now) is asked again at each
/// allocation, and `keep` bytes of it stay free whatever was promised.
#[derive(Clone, Copy, Debug)]
pub struct Live {
    pub free: fn() -> usize,
    pub keep: u64,
    pub account: Option<&'static Account>,
}

/// One room several readers share: each [`Meter`] draws what its reader holds, and gives it back when the reader holds less
/// or is dropped; anything else held is a [`Held`]. Counted bytes, so nobody is promised what another has.
#[derive(Debug, Default)]
pub struct Account {
    size: AtomicU64,
    out: AtomicU64,
}

impl Account {
    /// An account with nothing in it.
    pub const fn new() -> Account {
        Account { size: AtomicU64::new(0), out: AtomicU64::new(0) }
    }

    /// `left` bytes may be drawn from now on, beside what is out already. For a heap that says what it has left.
    pub fn refill(&self, left: u64) {
        self.size.store(self.out().saturating_add(left), Relaxed);
    }

    /// [`refill`](Self::refill), but only while nothing is out. For a host, whose free memory still counts what was drawn
    /// and not yet written to.
    pub fn refill_idle(&self, left: u64) {
        if self.out() == 0 {
            self.size.store(left, Relaxed);
        }
    }

    /// Bytes drawn and not given back.
    pub fn out(&self) -> u64 {
        self.out.load(Relaxed)
    }

    pub fn left(&self) -> u64 {
        self.size.load(Relaxed).saturating_sub(self.out())
    }

    /// `n` bytes for something no [`Meter`] counts, until the guard is dropped. `None`: they are not there.
    pub fn hold(&'static self, n: u64) -> Option<Held> {
        self.draw(n).then(|| Held { n, of: self })
    }

    /// `n` bytes drawn, or none.
    fn draw(&self, n: u64) -> bool {
        let size = self.size.load(Relaxed);
        self.out.try_update(Relaxed, Relaxed, |o| o.checked_add(n).filter(|&t| t <= size)).is_ok()
    }

    fn give(&self, n: u64) {
        let was = self.out.fetch_sub(n, Relaxed);
        debug_assert!(was >= n, "more given back than was drawn");
    }
}

/// Bytes of an [`Account`], given back when it is dropped.
#[derive(Debug)]
pub struct Held {
    n: u64,
    of: &'static Account,
}

impl Drop for Held {
    fn drop(&mut self) {
        self.of.give(self.n);
    }
}

impl Budget {
    /// All three limits; no live heap and nobody to stop it.
    pub const fn new(max_pixels: u64, max_bytes: u64, max_work: u64) -> Budget {
        Budget { max_pixels, max_bytes, max_work, live: None, stop: None }
    }

    /// A still out of a heap with `free` bytes free: half of them, or what is over `keep`, or `cap`, the least of them; four
    /// bytes a pixel of output. The caller's own policy says `keep`, `cap` and `max_work`.
    pub const fn of_free(free: u64, keep: u64, cap: u64, max_work: u64) -> Budget {
        let over = free.saturating_sub(keep);
        let n = if over < free / 2 { over } else { free / 2 };
        let n = if n > cap { cap } else { n };
        Self::new(n / 4, n, max_work)
    }

    /// A host's, `available` bytes of memory being free: half of them, 12 GiB at most; 2^28 pixels; and the work of the
    /// dearest single unit any film core here takes four times over (AV1's: its `limits.rs`). A caller that knows the size
    /// of its picture states less work.
    pub const fn for_host_of(available: u64) -> Budget {
        let half = available / 2;
        Self::new(1 << 28, if half > 12 << 30 { 12 << 30 } else { half }, 5 << 35)
    }

    /// [`for_host_of`](Self::for_host_of) what the machine says is available now (a container's own limit counts), or 2 GiB
    /// where it cannot be asked.
    #[cfg(feature = "std")]
    pub fn for_host() -> Budget {
        Self::for_host_of(host::available().unwrap_or(2 << 30))
    }

    pub const fn with_pixels(self, max_pixels: u64) -> Budget {
        Budget { max_pixels, ..self }
    }

    pub const fn with_bytes(self, max_bytes: u64) -> Budget {
        Budget { max_bytes, ..self }
    }

    pub const fn with_work(self, max_work: u64) -> Budget {
        Budget { max_work, ..self }
    }

    pub const fn with_live(self, live: Live) -> Budget {
        Budget { live: Some(live), ..self }
    }

    pub const fn with_stop(self, stop: fn() -> bool) -> Budget {
        Budget { stop: Some(stop), ..self }
    }

    /// This one with `n` bytes held by something else.
    pub fn less(self, n: u64) -> Budget {
        self.with_bytes(self.max_bytes.saturating_sub(n))
    }
}

#[cfg(feature = "std")]
mod host {
    use std::fs::read_to_string;
    use std::string::String;

    /// Bytes this process may still take: the machine's, or its control group's if that is less.
    pub fn available() -> Option<u64> {
        let machine = meminfo(&read_to_string("/proc/meminfo").ok()?)?;
        let group = read_to_string("/proc/self/cgroup").ok().and_then(|s| {
            let dir = String::from("/sys/fs/cgroup") + s.lines().find_map(|l| l.strip_prefix("0::"))?;
            let of = |f: &str| read_to_string(dir.clone() + f).ok()?.trim().parse::<u64>().ok();
            Some(of("/memory.max")?.saturating_sub(of("/memory.current")?))
        });
        Some(group.map_or(machine, |g| g.min(machine)))
    }

    pub fn meminfo(s: &str) -> Option<u64> {
        let kib: u64 = s.lines().find_map(|l| l.strip_prefix("MemAvailable:")?.trim().strip_suffix("kB")?.trim().parse().ok())?;
        kib.checked_mul(1024)
    }
}

/// The work of a whole film, held to the time it plays: each packet gets a share, out of an allowance the caller's clock
/// fills. So a million small packets are bounded as one large one is. The clock is the player's own, never a time read from
/// the file, which could say anything. A seek a person asked for begins anew ([`Allowance::new`]).
#[derive(Clone, Copy, Debug)]
pub struct Allowance {
    picture: u64,
    left: u64,
    /// The clock at the last packet, ms.
    at: Option<u64>,
}

impl Allowance {
    /// Pictures' work one packet may take: a packet may code a whole pyramid of frames and show one.
    pub const SHARE: u64 = 16;
    /// Shares in hand at the start, and the most kept.
    pub const BURST: u64 = 4;
    /// Pictures' work a second of the clock adds.
    pub const RATE: u64 = 480;

    /// `picture`: the work of one picture of the film's size (each core's `picture_work`).
    pub const fn new(picture: u64) -> Allowance {
        Allowance { picture, left: Self::most(picture), at: None }
    }

    const fn most(picture: u64) -> u64 {
        picture.saturating_mul(Self::SHARE * Self::BURST)
    }

    /// The work the next packet may take ([`Budget::max_work`]), the caller's clock reading `now_ms`. A clock that goes back
    /// adds nothing, and counts on from there.
    pub fn packet(&mut self, now_ms: u64) -> u64 {
        let gone = now_ms.saturating_sub(self.at.replace(now_ms).unwrap_or(now_ms));
        let more = (self.picture as u128 * Self::RATE as u128).saturating_mul(gone as u128) / 1_000;
        self.left = self.left.saturating_add(u64::try_from(more).unwrap_or(u64::MAX)).min(Self::most(self.picture));
        self.left.min(self.picture.saturating_mul(Self::SHARE))
    }

    /// What it took ([`Meter::spent`]).
    pub fn spent(&mut self, work: u64) {
        self.left = self.left.saturating_sub(work);
    }
}

/// Why a stream that may well be good was refused: the limit it met.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// A frame of more samples than [`Budget::max_pixels`].
    Pixels,
    /// More than [`Budget::max_bytes`] would be held.
    Bytes,
    /// More than [`Budget::max_work`] would be done. It stands until [`Meter::set`]: a caller that goes on pays once.
    Work,
    /// The account or the heap had no room, whatever the budget said.
    Memory,
    /// No limit: [`Budget::stop`] said that nobody waits for this call any more. The next call begins as usual.
    Stopped,
}

impl Refused {
    /// For a log, never for a person: a face has its own sentence for each case.
    pub const fn words(self) -> &'static str {
        match self {
            Refused::Pixels => "over the decode budget: pixels",
            Refused::Bytes => "over the decode budget: bytes held",
            Refused::Work => "over the decode budget: work",
            Refused::Memory => "out of memory",
            Refused::Stopped => "stopped by the caller",
        }
    }
}

/// A [`Budget`] and the running count against it. Every buffer and every piece of work asks it first.
///
/// Bytes are counted as they are asked for: [`hold_total`](Self::hold_total) sets some aside for buffers to come, a buffer
/// takes from those, and one past them asks for itself. So the early ask may be left out, or be too low, and nothing is held
/// that was not allowed. Whatever is freed is counted until [`give_back`](Self::give_back) or
/// [`release_to`](Self::release_to).
#[derive(Debug)]
pub struct Meter {
    budget: Budget,
    spent: Cell<u64>,
    spent_out: Cell<bool>,
    widest: Cell<u64>,
    /// Bytes allowed, and drawn on the account.
    allowed: Cell<u64>,
    /// Of those, the bytes of the buffers made.
    made: Cell<u64>,
    /// Bytes taken in small pieces since the live heap was last asked.
    small: Cell<u64>,
}

/// The same budget and count of work; what it holds is its own.
impl Clone for Meter {
    fn clone(&self) -> Meter {
        let m = Meter::new(self.budget);
        m.spent.set(self.spent.get());
        m.spent_out.set(self.spent_out.get());
        m
    }
}

impl Drop for Meter {
    fn drop(&mut self) {
        self.release_to(0);
    }
}

fn size<T>(n: usize) -> u64 {
    n.saturating_mul(size_of::<T>()) as u64
}

impl Meter {
    pub fn new(budget: Budget) -> Meter {
        Meter { budget, spent: Cell::new(0), spent_out: Cell::new(false), widest: Cell::new(0), allowed: Cell::new(0), made: Cell::new(0), small: Cell::new(0) }
    }

    pub fn budget(&self) -> Budget {
        self.budget
    }

    fn account(&self) -> Option<&'static Account> {
        self.budget.live.and_then(|l| l.account)
    }

    /// Another budget; one that had run out of work begins again. What is held stays counted; over another account, it is
    /// drawn there at the next ask.
    pub fn set(&mut self, budget: Budget) {
        let old = self.account();
        let held = self.allowed.get();
        if old.map(core::ptr::from_ref) != budget.live.and_then(|l| l.account).map(core::ptr::from_ref) {
            if let Some(a) = old {
                a.give(held);
            }
            self.allowed.set(0);
        }
        self.budget = budget;
        self.spent.set(0);
        self.spent_out.set(false);
    }

    /// The work of the call going on, or of the last one.
    pub fn spent(&self) -> u64 {
        self.spent.get()
    }

    /// The most units between two asks so far, in every call: a core's test holds it to [`STEP`].
    pub fn widest(&self) -> u64 {
        self.widest.get()
    }

    fn stopped(&self) -> Result<(), Refused> {
        if self.budget.stop.is_some_and(|f| f()) { Err(Refused::Stopped) } else { Ok(()) }
    }

    /// The caller's next call: its work is counted from nothing, unless an earlier one ran out.
    pub fn begin(&self) -> Result<(), Refused> {
        if self.spent_out.get() {
            return Err(Refused::Work);
        }
        self.spent.set(0);
        self.stopped()
    }

    /// `n` things at `cost` each are about to be done, before the next ask: [`STEP`] units at most.
    pub fn charge(&self, n: usize, cost: u64) -> Result<(), Refused> {
        let units = (n as u64).saturating_mul(cost);
        self.count(units)?;
        self.widest.set(self.widest.get().max(units));
        Ok(())
    }

    /// The same for work that is done bit by bit between later asks (the bytes of a packet, read all through its decode):
    /// no step of its own.
    pub fn prepay(&self, n: usize, cost: u64) -> Result<(), Refused> {
        self.count((n as u64).saturating_mul(cost))
    }

    /// `0..n`, each step paid for (`cost` units) before it is handed out.
    pub fn steps(&self, n: usize, cost: u64) -> impl Iterator<Item = Result<usize, Refused>> + '_ {
        (0..n).map(move |i| self.charge(1, cost).map(|()| i))
    }

    fn count(&self, units: u64) -> Result<(), Refused> {
        let sum = self.spent.get().saturating_add(units);
        if self.spent_out.get() || sum > self.budget.max_work {
            self.spent_out.set(true);
            return Err(Refused::Work);
        }
        self.spent.set(sum);
        self.stopped()
    }

    /// A frame of `n` samples is about to be made.
    pub fn pixels(&self, n: u64) -> Result<(), Refused> {
        if n > self.budget.max_pixels { Err(Refused::Pixels) } else { Ok(()) }
    }

    /// `n` bytes ALL TOLD will be held, what is held now among them: asked before the first of them is made, so that a file
    /// too large is refused early.
    pub fn hold_total(&self, n: u64) -> Result<(), Refused> {
        if n > self.budget.max_bytes {
            return Err(Refused::Bytes);
        }
        let more = n.saturating_sub(self.allowed.get());
        if more > 0 {
            if self.account().is_some_and(|a| !a.draw(more)) {
                return Err(Refused::Memory);
            }
            self.allowed.set(n);
        }
        Ok(())
    }

    /// `n` bytes ALL TOLD are held now, buffers that were given out not among them: the rest goes back.
    pub fn release_to(&self, n: u64) {
        self.made.set(n);
        let over = self.allowed.get().saturating_sub(n);
        if over > 0 {
            if let Some(a) = self.account() {
                a.give(over);
            }
            self.allowed.set(n);
        }
    }

    /// A buffer that goes before the call ends: later ones may have its room.
    pub fn give_back<T>(&self, v: Vec<T>) {
        self.made.set(self.made.get().saturating_sub(size::<T>(v.capacity())));
    }

    /// The one road to a buffer: `v` has room for `more`, and all of it was asked for.
    fn grow<T>(&self, v: &mut Vec<T>, more: usize, exact: bool) -> Result<(), Refused> {
        if v.capacity() - v.len() >= more {
            return Ok(());
        }
        let want = v.len().saturating_add(more);
        let to = if exact { want } else { want.max(v.capacity().saturating_mul(2)) };
        let (old, new) = (size::<T>(v.capacity()), size::<T>(to));
        self.count(new / 8)?; // cleared, copied or filled: eight bytes a unit
        // both are held while it moves
        let peak = self.made.get().saturating_add(new);
        self.hold_total(peak.max(self.allowed.get()))?;
        if let Some(l) = self.budget.live {
            // small pieces are asked for a page at a time: the heap's lock is not worth more
            let asked = self.small.get().saturating_add(new);
            if asked >= 4096 {
                if ((l.free)() as u64) < asked.saturating_add(l.keep) {
                    return Err(Refused::Memory);
                }
                self.small.set(0);
            } else {
                self.small.set(asked);
            }
        }
        v.try_reserve_exact(to - v.len()).map_err(|_| Refused::Memory)?;
        self.made.set(peak - old);
        Ok(())
    }

    /// Room for `n`, and nothing in it.
    pub fn room<T>(&self, n: usize) -> Result<Vec<T>, Refused> {
        let mut o = Vec::new();
        self.grow(&mut o, n, true)?;
        Ok(o)
    }

    /// `n` times `v`.
    pub fn filled<T: Copy>(&self, n: usize, v: T) -> Result<Vec<T>, Refused> {
        let mut o = self.room(n)?;
        o.resize(n, v);
        Ok(o)
    }

    pub fn copied<T: Copy>(&self, s: &[T]) -> Result<Vec<T>, Refused> {
        let mut o = self.room(s.len())?;
        o.extend_from_slice(s);
        Ok(o)
    }

    /// `s` at the end of a list whose length is not known before; it grows by doubling.
    pub fn append<T: Copy>(&self, v: &mut Vec<T>, s: &[T]) -> Result<(), Refused> {
        self.grow(v, s.len(), false)?;
        v.extend_from_slice(s);
        Ok(())
    }

    /// `x` at the end, as [`append`](Self::append).
    pub fn push<T>(&self, v: &mut Vec<T>, x: T) -> Result<(), Refused> {
        self.grow(v, 1, false)?;
        v.push(x);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
