// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! BUDGETCORE (LEDGER SR10636, SR10637): what one reader of a stranger's file may make, hold and do. The file is
//! attacker-shaped, so no number read from it sizes a buffer or a loop before it is held to the caller's [`Budget`], by a
//! [`Meter`]. Past it the answer is a [`Refused`], which says which limit.
//!
//! HOW TO ADOPT IT (this runs as a test):
//!
//! ```
//! use budget_core::{Budget, Meter, Refused, bytes_of};
//!
//! #[derive(Debug, PartialEq)]
//! enum Error { Short, Refused(Refused) }            // 1. your error carries which limit
//! impl From<Refused> for Error { fn from(r: Refused) -> Error { Error::Refused(r) } }
//!
//! const ROW: u64 = 3;                               // 2. your costs are counts, constants of your crate: units a sample
//!
//! struct Reader { kept: Vec<u16>, m: Meter }        // 3. made with its caller's budget, no other way; the meter LAST:
//!                                                   //    fields drop in order, and room goes back after its buffers
//! impl Reader {
//!     fn new(b: Budget) -> Reader { Reader { kept: Vec::new(), m: Meter::new(b) } }
//!
//!     fn read(&mut self, file: &[u8]) -> Result<&[u16], Error> {
//!         self.m.begin(bytes_of(&self.kept))?;      // 4. each call says what the reader still holds, in bytes
//!         let r = self.decode(file);
//!         self.m.release_to(bytes_of(&self.kept));  // 5. and gives the rest back when it ends, by an error too: a reader
//!         r?;                                       //    that waits for its next file keeps nobody else's room
//!         Ok(&self.kept)
//!     }
//!
//!     fn decode(&mut self, file: &[u8]) -> Result<(), Error> {
//!         let &[w, h, x, ..] = file else { return Err(Error::Short) };
//!         let (w, h) = (w as usize, h as usize);
//!         self.m.output((w * h) as u64)?;               // 6. the thing asked for is allowed at all
//!         let mut line = self.m.filled(w, 0u16)?;       // 7. every buffer comes from the meter, and asks
//!         let mut out = self.m.room(w * h)?;
//!         for y in self.m.steps(h, w as u64 * ROW) {    // 8. every row is paid for before it is done
//!             line.fill(x as u16 ^ y? as u16);
//!             out.extend_from_slice(&line);
//!         }
//!         self.m.give_back(line);                       // 9. a buffer that goes while the call lasts
//!         self.m.give_back(core::mem::replace(&mut self.kept, out));
//!         Ok(())
//!     }
//! }
//!
//! let (max_output, max_bytes, max_work) = (1 << 16, 60, 1 << 20);
//! let mut r = Reader::new(Budget::new(max_output, max_bytes, max_work));
//! assert_eq!(r.read(&[4, 2, 9]).unwrap(), [9, 9, 9, 9, 8, 8, 8, 8]);
//! assert_eq!(r.m.held(), 16);
//! assert_eq!(r.read(&[4]), Err(Error::Short));
//! for _ in 0..100 {
//!     assert_eq!(r.read(&[9, 9, 9]), Err(Error::Refused(Refused::Bytes))); // too large, however often it is tried
//!     assert_eq!(r.m.held(), 16);                                          // and nothing of it stays counted
//! }
//! assert_eq!(r.read(&[4, 2, 7]).unwrap()[0], 7);                           // and a good file is read after it
//! ```
//!
//! WHICH CALL COUNTS WHAT. A whole job begins with [`Meter::begin`] (its work from nothing, its bytes as told), and one that
//! plays again with [`Meter::restart`] (the work alone). A part of a job that may fail alone, a glyph or an object, has a
//! [`Meter::lap`] of its own: work refused stands until the next lap, and that of a whole job until [`Meter::set`], so a font
//! that lives as long as its program needs a lap or a `set` for each glyph. A buffer the meter makes counts itself; one that
//! other code makes is counted by [`Meter::hold_more`] and [`Meter::let_go`]. [`Meter::hold_total`] and
//! [`Meter::release_to`] speak of everything held, all told.
//!
//! ONLY A `Vec` HAS A METERED ROAD. A String is a metered `Vec<u8>` and then `String::from_utf8`. A map, an `Rc` or a `Box` is
//! counted with [`Meter::hold_more`], and its own allocation still aborts when the heap is empty: keep them few and small.
//!
//! ONE METER, ONE THREAD. A [`Meter`] may move to another thread and not be shared (it is not `Sync`): each thread has its
//! own, over one [`Account`].
//!
//! THE RULE BESIDE IT: in the source of a crate that links this one, a line that makes or grows a buffer without the meter
//! (`vec!`, `push`, `extend`, `resize`, `clone`, `format!`, `collect`, `Box::new`: the test has the list) says
//! `// bounded: <by what>`. A crate with lines still to do says how many in its Cargo.toml (`# budget_core: open 9`). This crate's own test `buffers_beside_the_meter_say_their_bound` reads all that such a crate under
//! `unaos/libs` ships.
//!
//! WHAT IT DOES NOT BOUND: how deep a thing is nested. Work and bytes end a long file, and the stack may end first: a tree
//! of elements, a dictionary in a dictionary, a glyph made of glyphs need a limit on depth of their own.
//!
//! THERE IS NO DEFAULT. Every caller states its room: the kernel and a ring-3 program with a [`Live`] heap
//! ([`Budget::on_live`]), a host program with `Budget::for_host` (the `std` feature).
//!
//! THE UNIT OF WORK IS A COUNT, NOT A TIME. One unit is one basic step on one item: one sample, coefficient or decoded
//! symbol is read, has one addition, multiplication, comparison or table look-up done to it, and is written; or eight plain
//! bytes are cleared or copied. In other readers one unit is:
//! - XML, SVG: one byte of the text read, once for each time it is read (an entity put in again is read again);
//! - a font: one point of an outline moved by one table (a variation's delta, a hint, a composite's matrix);
//! - PDF: one operand or one operator of a content stream read; what the operator then paints is counted in samples.
//!
//! A core states what each of its pieces counts (a macroblock, a filtered block, a byte in) as constants, its dearest tools
//! assumed. They are fixed: a faster or slower build does not change them, so a file is refused alike on every machine. How
//! many units a machine does in a second is that machine's own measure. A caller that means a time has a clock and
//! [`Budget::stop`].
//!
//! THE STOP RULE. A reader asks [`Meter::charge`] at least every [`STEP`] units, so whoever stops it is answered soon. A loop
//! over rows or blocks takes them from [`Meter::steps`], which has each paid for before it is handed out. A buffer made is
//! one step however long it is. Each core tests [`Meter::widest`].

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

use alloc::vec::Vec;
use core::cell::Cell;
use core::fmt;
use core::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// The most units between two asks.
pub const STEP: u64 = 10_000_000;

/// The most one reader may make, hold and do.
#[derive(Clone, Copy, Debug)]
pub struct Budget {
    /// What one frame or one whole output has, in the reader's own items: samples (pixels) of a picture, elements of an XML
    /// tree, points of a glyph, bytes of a stream unpacked.
    pub max_output: u64,
    /// Bytes held at one moment by everything the reader keeps, its output included and the file itself not.
    pub max_bytes: u64,
    /// Units of work of one call (a packet, a still, a step of an animation). Counted before each piece is done.
    pub max_work: u64,
    /// The heap others take from too.
    pub live: Option<Live>,
    /// Asked as work is counted: `true` ends the call with [`Refused::Stopped`]. For a reader whose caller may stop waiting.
    /// A bare function: who is to stop is in a static or a thread-local of the caller's, so a budget stays plain data.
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
    pub const fn new(max_output: u64, max_bytes: u64, max_work: u64) -> Budget {
        Budget { max_output, max_bytes, max_work, live: None, stop: None }
    }

    /// One reader's part of a live heap: half of what is free now, or what is over the heap's `keep`, or what its account
    /// has left, or `cap`, the least of them. The heap stays attached, and is asked again at each allocation.
    pub fn on_live(max_output: u64, live: Live, cap: u64, max_work: u64) -> Budget {
        let free = (live.free)() as u64;
        let left = live.account.map_or(u64::MAX, Account::left);
        Self::new(max_output, (free / 2).min(free.saturating_sub(live.keep)).min(left).min(cap), max_work).with_live(live)
    }

    /// A host's, `available` bytes of memory being free: half of them, 12 GiB at most; an output of 2^28; and the work of the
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

    pub const fn with_output(self, max_output: u64) -> Budget {
        Budget { max_output, ..self }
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
/// the file, which could say anything. For film: a font or a page has laps ([`Meter::lap`]). A seek a person asked for begins anew ([`Allowance::new`]).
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
    /// A frame or an output larger than [`Budget::max_output`].
    Output,
    /// More than [`Budget::max_bytes`] would be held.
    Bytes,
    /// More than [`Budget::max_work`] would be done. It stands until [`Meter::set`] (a
    /// [`Meter::lap`]'s limit, until the next lap): a caller that goes on pays once.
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
            Refused::Output => "over the budget: size of the output",
            Refused::Bytes => "over the budget: bytes held",
            Refused::Work => "over the budget: work",
            Refused::Memory => "out of memory",
            Refused::Stopped => "stopped by the caller",
        }
    }
}

/// [`words`](Refused::words): for a log.
impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.words())
    }
}

/// A [`Budget`] and the running count against it. Every buffer and every piece of work asks it first.
///
/// Bytes are counted as they are asked for: [`hold_total`](Self::hold_total) sets some aside for buffers to come, a buffer
/// takes from those, and one past them asks for itself. So the early ask may be left out, or be too low, and nothing is held
/// that was not allowed. Whatever is freed is counted until [`give_back`](Self::give_back) or
/// [`release_to`](Self::release_to), which [`begin`](Self::begin) does.
#[derive(Debug)]
pub struct Meter {
    budget: Budget,
    spent: Cell<u64>,
    /// `spent` stops here until the next lap: `max_work` where there are no laps.
    until: Cell<u64>,
    /// Refused for work: until the next lap, and until another budget.
    lap_out: Cell<bool>,
    spent_out: Cell<bool>,
    widest: Cell<u64>,
    /// Bytes allowed, and drawn on the account.
    allowed: Cell<u64>,
    /// Of those, the bytes of the buffers made.
    made: Cell<u64>,
    most: Cell<u64>,
    /// Bytes taken in small pieces since the live heap was last asked.
    small: Cell<u64>,
}

/// The same budget and count of work; what it holds is its own.
impl Clone for Meter {
    fn clone(&self) -> Meter {
        let m = Meter::new(self.budget);
        m.spent.set(self.spent.get());
        m.until.set(self.until.get());
        m.lap_out.set(self.lap_out.get());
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

/// What `v` holds, in bytes, whatever its items are: for [`Meter::begin`] and [`Meter::release_to`]. What the items hold
/// themselves is not in it.
pub fn bytes_of<T>(v: &Vec<T>) -> u64 {
    size::<T>(v.capacity())
}

impl Meter {
    pub fn new(budget: Budget) -> Meter {
        let n = || Cell::new(0);
        let (until, lap_out, spent_out) = (Cell::new(budget.max_work), Cell::new(false), Cell::new(false));
        Meter { budget, spent: n(), until, lap_out, spent_out, widest: n(), allowed: n(), made: n(), most: n(), small: n() }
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
        self.spent_out.set(false);
        self.restart();
    }

    /// The work of the call going on, or of the last one.
    pub fn spent(&self) -> u64 {
        self.spent.get()
    }

    /// The work that may still be done, before the next [`lap`](Self::lap) if there are laps.
    pub fn left_work(&self) -> u64 {
        if self.lap_out.get() || self.spent_out.get() { 0 } else { self.until.get().saturating_sub(self.spent.get()) }
    }

    /// The most units one [`charge`](Self::charge) or step paid for so far, in every call: a core's test holds it to
    /// [`STEP`]. It does not see [`prepay`](Self::prepay).
    pub fn widest(&self) -> u64 {
        self.widest.get()
    }

    fn stopped(&self) -> Result<(), Refused> {
        if self.budget.stop.is_some_and(|f| f()) { Err(Refused::Stopped) } else { Ok(()) }
    }

    /// The caller's next call. `held`: the bytes the reader still holds, all told; whatever else was counted has been
    /// dropped, by an error too, and goes back ([`release_to`](Self::release_to)). The work is counted from nothing, unless
    /// an earlier call ran out.
    pub fn begin(&self, held: u64) -> Result<(), Refused> {
        self.release_to(held);
        self.restart();
        if self.spent_out.get() { Err(Refused::Work) } else { self.stopped() }
    }

    /// The whole job's work counted from nothing, what is held as it was (an animation that plays again). A job that ran out
    /// stays out.
    pub fn restart(&self) {
        self.spent.set(0);
        self.until.set(self.budget.max_work);
        self.lap_out.set(false);
    }

    /// The next step of a job done in steps: it may do `n` units, and the whole job no more than its budget. A step that
    /// asks past its own `n` ends alone, however much it asked for; one that was given all the job had left ends the job.
    pub fn lap(&self, n: u64) -> Result<(), Refused> {
        if self.spent_out.get() {
            return Err(Refused::Work);
        }
        self.until.set(self.spent.get().saturating_add(n).min(self.budget.max_work));
        self.lap_out.set(false);
        self.stopped()
    }

    /// `n` things at `cost` each are about to be done, before the next ask: [`STEP`] units at most. `n` often comes from the
    /// file (a row's width): a row that may be over STEP has to be split into several asks. A debug build panics at one that
    /// is not, a release build answers a stop late; so a core tests [`widest`](Self::widest) with the widest file it takes.
    pub fn charge(&self, n: usize, cost: u64) -> Result<(), Refused> {
        let units = (n as u64).saturating_mul(cost);
        self.count(units)?;
        debug_assert!(units <= STEP, "{units} units in one step");
        self.widest.set(self.widest.get().max(units));
        Ok(())
    }

    /// The same for work that is done bit by bit between later asks (the bytes of a packet, read all through its decode).
    /// The stop is asked once, and [`widest`](Self::widest) does not see it: smaller asks have to follow while it is done.
    pub fn prepay(&self, n: usize, cost: u64) -> Result<(), Refused> {
        self.count((n as u64).saturating_mul(cost))
    }

    /// `0..n`, each step paid for (`cost` units) before it is handed out. `cost` is held to [`STEP`] as in
    /// [`charge`](Self::charge): the rows of a file that may be too wide are not one step each.
    pub fn steps(&self, n: usize, cost: u64) -> impl Iterator<Item = Result<usize, Refused>> + '_ {
        (0..n).map(move |i| self.charge(1, cost).map(|()| i))
    }

    fn count(&self, units: u64) -> Result<(), Refused> {
        let sum = self.spent.get().saturating_add(units);
        if self.spent_out.get() || self.lap_out.get() || sum > self.until.get() {
            // a step's own limit ends the step; only the job's ends the job
            if self.until.get() >= self.budget.max_work {
                self.spent_out.set(true);
            }
            self.lap_out.set(true);
            return Err(Refused::Work);
        }
        self.spent.set(sum);
        self.stopped()
    }

    /// An output of `n` (a frame's samples) is about to be made.
    pub fn output(&self, n: u64) -> Result<(), Refused> {
        if n > self.budget.max_output { Err(Refused::Output) } else { Ok(()) }
    }

    /// `n` bytes ALL TOLD will be held, what is held now among them: asked before the first of them is made, so that a file
    /// too large is refused early. The account is asked, and the live heap not: each buffer asks that when it is made.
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

    /// Bytes counted as held now, and the most at one moment.
    pub fn held(&self) -> u64 {
        self.made.get()
    }
    pub fn most_held(&self) -> u64 {
        self.most.get()
    }

    fn holds(&self, n: u64) {
        self.made.set(n);
        self.most.set(self.most.get().max(n));
    }

    /// Bytes that may still be taken, as everything stands now.
    pub fn left_bytes(&self) -> u64 {
        let own = self.budget.max_bytes.saturating_sub(self.made.get());
        let aside = self.allowed.get().saturating_sub(self.made.get());
        let shared = self.account().map_or(u64::MAX, |a| a.left().saturating_add(aside));
        let free = self.budget.live.map_or(u64::MAX, |l| ((l.free)() as u64).saturating_sub(l.keep));
        own.min(shared).min(free)
    }

    /// Would `n` more bytes fit now? Asked before work that would be lost if they did not; nothing is taken.
    pub fn fits(&self, n: u64) -> Result<(), Refused> {
        if n > self.budget.max_bytes.saturating_sub(self.made.get()) {
            Err(Refused::Bytes)
        } else if n > self.left_bytes() {
            Err(Refused::Memory)
        } else {
            Ok(())
        }
    }

    /// `n` more bytes are about to be held by a buffer that other code makes: counted as one of the meter's own, until
    /// [`let_go`](Self::let_go).
    pub fn hold_more(&self, n: u64) -> Result<(), Refused> {
        let was = self.allowed.get();
        self.ask(n).inspect_err(|_| self.undo(was))
    }

    /// `n` bytes of [`hold_more`](Self::hold_more) are free again.
    pub fn let_go(&self, n: u64) {
        self.made.set(self.made.get().saturating_sub(n));
    }

    /// Everything taken since [`held`](Self::held) answered `held` has been dropped: later buffers may have its room.
    pub fn back_to(&self, held: u64) {
        self.made.set(self.made.get().min(held));
    }

    /// `n` bytes ALL TOLD are held now, buffers that were given out not among them: the rest goes back.
    pub fn release_to(&self, n: u64) {
        self.holds(n);
        self.undo(n);
    }

    /// Allowed no more than `n`: what is over goes back to the account.
    fn undo(&self, n: u64) {
        let over = self.allowed.get().saturating_sub(n);
        if over > 0 {
            if let Some(a) = self.account() {
                a.give(over);
            }
            self.allowed.set(n);
        }
    }

    /// A buffer that goes before the call ends: later ones may have its room. It counts `v` alone: buffers inside its items
    /// are given back one by one.
    pub fn give_back<T>(&self, v: Vec<T>) {
        self.made.set(self.made.get().saturating_sub(size::<T>(v.capacity())));
    }

    /// The one ask: `new` more bytes beside what is held, of the budget, the account and the live heap; then their work.
    /// After a refusal the caller puts `allowed` back.
    fn ask(&self, new: u64) -> Result<(), Refused> {
        let sum = self.made.get().saturating_add(new);
        self.hold_total(sum)?;
        // small pieces are asked for a page at a time: the heap's lock is not worth more
        let asked = self.small.get().saturating_add(new);
        let page = asked >= 4096;
        if let Some(l) = self.budget.live.filter(|_| page) {
            if ((l.free)() as u64) < asked.saturating_add(l.keep) {
                return Err(Refused::Memory);
            }
        }
        self.count(new / 8)?; // cleared, copied or filled: eight bytes a unit
        self.small.set(if page { 0 } else { asked });
        self.holds(sum);
        Ok(())
    }

    /// The one road to a buffer: `v` has room for `more`, and all of it was asked for. A refusal leaves everything as it was.
    fn grow<T>(&self, v: &mut Vec<T>, more: usize, exact: bool) -> Result<(), Refused> {
        if v.capacity() - v.len() >= more {
            return Ok(());
        }
        let want = v.len().saturating_add(more);
        let to = if exact { want } else { want.max(v.capacity().saturating_mul(2)).max(4) };
        let (old, new, was, made) = (size::<T>(v.capacity()), size::<T>(to), self.allowed.get(), self.made.get());
        let done = self.ask(new).and_then(|()| v.try_reserve_exact(to - v.len()).map_err(|_| Refused::Memory));
        // both were held while it moved
        self.made.set(if done.is_ok() { made.saturating_add(new).saturating_sub(old) } else { made });
        done.inspect_err(|_| self.undo(was))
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

    pub fn zeroed(&self, n: usize) -> Result<Vec<u8>, Refused> {
        self.filled(n, 0)
    }

    pub fn copied<T: Copy>(&self, s: &[T]) -> Result<Vec<T>, Refused> {
        let mut o = self.room(s.len())?;
        o.extend_from_slice(s);
        Ok(o)
    }

    /// `s` at the end of a list whose length is not known before; it grows by doubling, to four at
    /// least. `v` is one of this meter's: another's is counted from here on, less what it had.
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

/// One test a rule of the crate.
#[cfg(test)]
mod tests {
    use super::*;
    use core::sync::atomic::{AtomicBool, AtomicUsize};

    fn plenty() -> usize {
        1 << 30
    }

    fn over(a: &'static Account, bytes: u64) -> Budget {
        Budget::new(1 << 20, bytes, 1 << 20).with_live(Live { free: plenty, keep: 0, account: Some(a) })
    }

    #[test]
    fn every_way_to_hold_more_asks_for_the_bytes() {
        // no early ask at all: 1,000 bytes is the limit whichever road is taken
        let m = || Meter::new(Budget::new(0, 1_000, 1 << 20));
        assert_eq!(m().room::<u16>(501), Err(Refused::Bytes));
        assert_eq!(m().filled(8_000, 0u8), Err(Refused::Bytes));
        assert_eq!(m().copied(&[0u32; 251]), Err(Refused::Bytes));
        assert_eq!(m().append(&mut Vec::new(), &[0u8; 1_001]), Err(Refused::Bytes));
        let (one, mut v) = (m(), Vec::new());
        let n = (0..2_000).take_while(|_| one.push(&mut v, 0u8).is_ok()).count();
        assert!((256..=1_000).contains(&n), "{n}");
        // and it is one count for all of them
        let one = m();
        let a = one.filled(400, 0u8).unwrap();
        let _b = one.copied(&[0u8; 400]).unwrap();
        assert_eq!(one.room::<u8>(201), Err(Refused::Bytes));
        one.give_back(a);
        assert_eq!(one.room::<u8>(601), Err(Refused::Bytes));
        one.room::<u8>(600).unwrap();
    }

    #[test]
    fn every_way_to_hold_more_draws_on_the_account() {
        static A: Account = Account::new();
        A.refill(1_000);
        let m = Meter::new(over(&A, u64::MAX));
        let a = m.filled(300, 0u8).unwrap();
        assert_eq!(A.out(), 300);
        m.hold_total(900).unwrap();
        let _b = m.filled(600, 0u8).unwrap();
        assert_eq!(A.out(), 900, "it was set aside");
        assert_eq!(m.filled(101, 0u8), Err(Refused::Memory));
        m.give_back(a);
        let _c = m.filled(300, 0u8).unwrap();
        assert_eq!(A.out(), 900);
        m.release_to(600);
        assert_eq!(A.out(), 600);
        drop(m);
        assert_eq!(A.out(), 0);
    }

    #[test]
    fn a_list_that_moves_is_held_twice_and_then_once() {
        let m = Meter::new(Budget::new(0, 300, 1 << 20));
        let mut v = m.filled(100, 1u8).unwrap();
        m.push(&mut v, 2).unwrap(); // 200 beside the 100
        assert_eq!((v.len(), v.capacity()), (101, 200));
        m.room::<u8>(100).unwrap();
        assert_eq!(m.room::<u8>(1), Err(Refused::Bytes));
    }

    #[test]
    fn readers_of_one_account_never_hold_more_than_it_has() {
        static A: Account = Account::new();
        A.refill(1000);
        let b = over(&A, 1 << 20);
        let (x, mut y) = (Meter::new(b), Meter::new(b));
        x.hold_total(700).unwrap();
        assert_eq!(y.hold_total(400), Err(Refused::Memory));
        assert_eq!((A.out(), A.left()), (700, 300), "a refusal draws nothing");
        x.release_to(500);
        y.hold_total(400).unwrap();
        assert_eq!(x.hold_total(700), Err(Refused::Memory), "what it gave back is another's now");
        y.set(b);
        assert_eq!(A.out(), 900, "another budget over the same account keeps what is held");
        let z = x.clone();
        drop(x);
        assert_eq!(A.out(), 400);
        z.hold_total(600).unwrap();
        A.refill(50);
        assert_eq!(A.left(), 50);
        drop((y, z));
        assert_eq!(A.out(), 0);
    }

    #[test]
    fn another_account_takes_over_what_is_held() {
        static A: Account = Account::new();
        static B: Account = Account::new();
        A.refill(100);
        B.refill(100);
        let mut m = Meter::new(over(&A, 1_000));
        let _v = m.filled(60, 0u8).unwrap();
        m.set(over(&B, 1_000));
        assert_eq!((A.out(), B.out()), (0, 0));
        let _w = m.filled(10, 0u8).unwrap();
        assert_eq!((A.out(), B.out()), (0, 70), "at the next ask");
        drop(m);
        assert_eq!(B.out(), 0);
    }

    #[test]
    fn a_guard_holds_until_it_is_dropped() {
        static A: Account = Account::new();
        A.refill(100);
        let h = A.hold(60).unwrap();
        assert!(A.hold(41).is_none() && A.hold(u64::MAX).is_none());
        A.refill_idle(500);
        assert_eq!(A.left(), 40, "not idle");
        drop(h);
        A.refill_idle(500);
        assert_eq!(A.left(), 500);
    }

    #[test]
    #[should_panic(expected = "more given back than was drawn")]
    #[cfg(debug_assertions)]
    fn a_gift_past_what_was_drawn_is_a_bug() {
        let a = Account::new();
        a.refill(10);
        a.draw(5);
        a.give(6);
    }

    #[cfg(feature = "std")]
    #[test]
    fn threads_share_an_account() {
        static A: Account = Account::new();
        A.refill(1_000);
        let most = AtomicU64::new(0);
        std::thread::scope(|s| {
            for _ in 0..8 {
                s.spawn(|| {
                    for i in 0..2_000u64 {
                        if let Some(_h) = A.hold(100 + i % 200) {
                            most.fetch_max(A.out(), Relaxed);
                        }
                    }
                });
            }
        });
        assert!(most.load(Relaxed) <= 1_000);
        assert_eq!(A.out(), 0);
    }

    #[test]
    fn work_is_paid_before_it_is_done() {
        let m = Meter::new(Budget::new(0, 1 << 20, 100));
        let done = m.steps(10, 30).take_while(Result::is_ok).count();
        assert_eq!((done, m.spent()), (3, 90));
        assert_eq!(m.widest(), 30);
        let m = Meter::new(Budget::new(0, 1 << 20, 100));
        m.prepay(4, 20).unwrap();
        assert_eq!((m.spent(), m.widest()), (80, 0));
        assert_eq!(m.filled(200, 0u8), Err(Refused::Work), "a buffer is work too: 25 units");
    }

    #[test]
    fn work_out_stays_out_and_a_stop_does_not() {
        static STOP: AtomicBool = AtomicBool::new(false);
        let b = Budget::new(10, 10, 100).with_stop(|| STOP.load(Relaxed));
        let mut m = Meter::new(b);
        m.charge(9, 10).unwrap();
        STOP.store(true, Relaxed);
        assert_eq!(m.charge(1, 1), Err(Refused::Stopped));
        assert_eq!(m.steps(5, 1).next(), Some(Err(Refused::Stopped)));
        assert_eq!(m.begin(0), Err(Refused::Stopped));
        STOP.store(false, Relaxed);
        m.begin(0).unwrap();
        assert_eq!(m.charge(usize::MAX, u64::MAX), Err(Refused::Work));
        assert_eq!(m.begin(0), Err(Refused::Work));
        assert_eq!(m.charge(0, 0), Err(Refused::Work));
        m.set(b);
        m.begin(0).unwrap();
        assert_eq!((m.output(11), m.hold_total(11)), (Err(Refused::Output), Err(Refused::Bytes)));
    }

    #[test]
    fn the_live_heap_is_asked_at_each_allocation() {
        static ASKED: AtomicUsize = AtomicUsize::new(0);
        fn free() -> usize {
            ASKED.fetch_add(1, Relaxed);
            10_000
        }
        let m = Meter::new(Budget::new(0, 1 << 20, 1 << 20).with_live(Live { free, keep: 2_000, account: None }));
        assert_eq!(m.filled(8_000, 0u8).unwrap().len(), 8_000);
        assert_eq!(m.filled(8_001, 0u8), Err(Refused::Memory));
        assert_eq!(m.append(&mut Vec::new(), &[0u8; 9_000]), Err(Refused::Memory));
        // small ones: a page at a time
        let was = ASKED.load(Relaxed);
        let all: Vec<_> = (0..64).map(|_| m.filled(256, 0u8).unwrap()).collect();
        assert_eq!((all.len(), ASKED.load(Relaxed) - was), (64, 4));
    }

    #[test]
    fn a_share_of_a_live_heap_is_capped_and_leaves_what_is_kept() {
        static A: Account = Account::new();
        A.refill(70);
        let of = |keep, cap, account| Budget::on_live(9, Live { free: || 100, keep, account }, cap, 7);
        assert_eq!((of(80, 1000, None).max_bytes, of(10, 1000, None).max_bytes, of(10, 30, None).max_bytes, of(200, 30, None).max_bytes), (20, 50, 30, 0));
        let b = of(10, 1000, Some(&A));
        assert_eq!((b.max_output, b.max_bytes, b.max_work), (9, 50, 7));
        A.refill(40);
        assert_eq!(of(10, 1000, Some(&A)).max_bytes, 40, "no more than the account has");
        let m = Meter::new(b);
        let _v = m.filled(40, 0u8).unwrap();
        assert_eq!((A.out(), m.filled(1, 0u8)), (40, Err(Refused::Memory)), "the heap stays attached");
        assert_eq!(Budget::for_host_of(8 << 30).max_bytes, 4 << 30);
        assert_eq!(Budget::for_host_of(u64::MAX).max_bytes, 12 << 30);
        assert_eq!(Budget::new(0, 100, 0).less(200).max_bytes, 0);
    }

    /// C30: the limit that is named is the one that was met, and only work stays refused.
    #[test]
    fn a_buffer_far_too_large_is_bytes_and_the_next_call_goes_on() {
        let m = Meter::new(Budget::new(0, 1 << 20, 1 << 20));
        assert_eq!(m.room::<u8>(1 << 30), Err(Refused::Bytes));
        assert_eq!(m.room::<u64>(usize::MAX), Err(Refused::Bytes));
        assert_eq!(m.spent(), 0);
        m.begin(0).unwrap();
        m.filled(1 << 20, 0u8).unwrap();
    }

    /// C31: what a failed call dropped is free again at the next.
    #[test]
    fn a_call_that_failed_leaves_nothing_counted() {
        static A: Account = Account::new();
        A.refill(1_000);
        let m = Meter::new(over(&A, 1_000));
        let kept = m.filled(100, 0u8).unwrap();
        for _ in 0..50 {
            m.begin(kept.len() as u64).unwrap();
            let _dropped = m.filled(800, 0u8).unwrap();
            assert_eq!(m.filled(200, 0u8), Err(Refused::Bytes));
        }
        m.begin(100).unwrap();
        assert_eq!((m.held(), A.out()), (100, 100));
    }

    /// C32: whichever ask refuses, the ones before it are taken back.
    #[test]
    fn a_refusal_draws_nothing() {
        static A: Account = Account::new();
        static FREE: AtomicUsize = AtomicUsize::new(0);
        A.refill(1 << 40);
        let live = Live { free: || FREE.load(Relaxed), keep: 0, account: Some(&A) };
        // the heap, at a buffer and at one that other code makes
        let m = Meter::new(Budget::new(0, u64::MAX, u64::MAX).with_live(live));
        assert_eq!((m.room::<u8>(8_000), m.hold_more(8_000)), (Err(Refused::Memory), Err(Refused::Memory)));
        assert_eq!((A.out(), m.held()), (0, 0));
        // the allocator
        FREE.store(usize::MAX, Relaxed);
        A.refill(u64::MAX);
        assert_eq!(m.room::<u8>(isize::MAX as usize), Err(Refused::Memory));
        assert_eq!((A.out(), m.held()), (0, 0));
        // the work; what was set aside before stays
        let m = Meter::new(Budget::new(0, u64::MAX, 10).with_live(live));
        m.hold_total(500).unwrap();
        assert_eq!(m.room::<u8>(8_000), Err(Refused::Work));
        assert_eq!((A.out(), m.held()), (500, 0));
    }

    #[test]
    fn bytes_left_are_the_least_of_every_limit() {
        static A: Account = Account::new();
        A.refill(1_000);
        let m = Meter::new(over(&A, 700));
        assert_eq!(m.left_bytes(), 700);
        m.hold_total(300).unwrap();
        let _v = m.filled(100, 0u8).unwrap();
        assert_eq!((m.held(), m.left_bytes()), (100, 600));
        let _other = A.hold(500).unwrap();
        assert_eq!(m.left_bytes(), 400, "200 on the account and 200 set aside");
        // `fits` says as much, names the limit, and takes nothing
        assert_eq!((m.fits(400), m.fits(401), m.fits(601)), (Ok(()), Err(Refused::Memory), Err(Refused::Bytes)));
        assert_eq!((A.out(), m.held()), (800, 100));
        let tight = Meter::new(Budget::new(0, 700, 1).with_live(Live { free: || 90, keep: 40, account: None }));
        assert_eq!((tight.left_bytes(), tight.fits(51)), (50, Err(Refused::Memory)));
    }

    #[test]
    fn the_most_held_is_kept() {
        let m = Meter::new(Budget::new(0, 1_000, 1 << 20));
        let a = m.zeroed(600).unwrap();
        m.give_back(a);
        let mut v = m.filled(100, 0u8).unwrap();
        assert_eq!((m.held(), m.most_held()), (100, 600));
        m.give_back(m.zeroed(500).unwrap());
        m.append(&mut v, &[0; 150]).unwrap();
        assert_eq!((m.held(), m.most_held()), (250, 600));
        m.begin(700).unwrap();
        assert_eq!(m.most_held(), 700);
    }

    #[test]
    fn a_buffer_of_other_code_asks_like_any() {
        static A: Account = Account::new();
        A.refill(900);
        let m = Meter::new(over(&A, 1_000));
        m.hold_more(600).unwrap();
        assert_eq!((m.held(), A.out()), (600, 600));
        assert_eq!((m.hold_more(401), m.hold_more(400)), (Err(Refused::Bytes), Err(Refused::Memory)));
        m.let_go(600);
        m.hold_more(900).unwrap();
        assert_eq!(A.out(), 900);
    }

    #[test]
    fn back_to_frees_what_came_since() {
        let m = Meter::new(Budget::new(0, 1_000, 1 << 20));
        let _a = m.zeroed(300).unwrap();
        let mark = m.held();
        drop((m.zeroed(300).unwrap(), m.zeroed(300).unwrap()));
        assert_eq!(m.zeroed(300), Err(Refused::Bytes));
        m.back_to(mark);
        m.back_to(5_000);
        assert_eq!(m.held(), 300);
        m.zeroed(700).unwrap();
    }

    #[test]
    fn a_lap_ends_alone_and_the_job_for_good() {
        let m = Meter::new(Budget::new(0, 0, 100));
        assert_eq!(m.left_work(), 100);
        m.lap(30).unwrap();
        m.charge(3, 10).unwrap();
        assert_eq!((m.left_work(), m.charge(1, 1), m.charge(0, 0)), (0, Err(Refused::Work), Err(Refused::Work)));
        m.lap(50).unwrap();
        m.charge(50, 1).unwrap();
        assert_eq!(m.spent(), 80);
        m.lap(50).unwrap();
        assert_eq!(m.left_work(), 20, "no lap gives more than the job has");
        // the job plays again from its start
        m.restart();
        assert_eq!((m.spent(), m.left_work()), (0, 100));
        assert_eq!(m.charge(101, 1), Err(Refused::Work));
        m.restart();
        assert_eq!((m.lap(1), m.left_work(), m.begin(0)), (Err(Refused::Work), 0, Err(Refused::Work)));
    }

    /// C42: a step that asks for more than the whole job has left is still one step.
    #[test]
    fn one_bad_step_is_not_the_job() {
        let m = Meter::new(Budget::new(0, 0, 100));
        m.lap(80).unwrap();
        m.charge(80, 1).unwrap();
        m.lap(10).unwrap();
        assert_eq!(m.charge(50, 1), Err(Refused::Work));
        assert_eq!(m.charge(usize::MAX, u64::MAX), Err(Refused::Work));
        m.lap(10).unwrap();
        m.charge(10, 1).unwrap();
        // and the job's own end is for good
        m.lap(50).unwrap();
        assert_eq!((m.left_work(), m.charge(11, 1), m.lap(1)), (10, Err(Refused::Work), Err(Refused::Work)));
    }

    /// C41: a lower budget is asked for what will be held, not for what an earlier one allowed.
    #[test]
    fn a_lower_budget_is_asked_for_what_is_held() {
        let mut m = Meter::new(Budget::new(0, 100, 1 << 20));
        m.hold_total(100).unwrap();
        let _a = m.zeroed(10).unwrap();
        m.set(Budget::new(0, 50, 1 << 20));
        let _b = m.zeroed(5).unwrap();
        assert_eq!((m.held(), m.zeroed(36)), (15, Err(Refused::Bytes)));
    }

    /// C44: whatever its items are.
    #[test]
    fn bytes_are_bytes() {
        let m = Meter::new(Budget::new(0, 1_000, 1 << 20));
        let v = m.filled(100, 0u32).unwrap();
        m.begin(bytes_of(&v)).unwrap();
        assert_eq!((m.held(), bytes_of(&Vec::<u64>::new())), (400, 0));
    }

    #[test]
    fn a_list_begins_with_four() {
        let (m, mut v) = (Meter::new(Budget::new(0, 1_000, 1 << 20)), Vec::new());
        m.push(&mut v, 1u16).unwrap();
        assert_eq!((v.capacity(), m.held()), (4, 8));
    }

    #[test]
    #[should_panic(expected = "units in one step")]
    #[cfg(debug_assertions)]
    fn a_step_too_wide_is_a_bug() {
        let _ = Meter::new(Budget::new(0, 0, u64::MAX)).charge(1, STEP + 1);
    }

    #[cfg(feature = "std")]
    #[test]
    fn a_refusal_prints_its_words() {
        use std::string::ToString;
        for r in [Refused::Output, Refused::Bytes, Refused::Work, Refused::Memory, Refused::Stopped] {
            assert_eq!(r.to_string(), r.words());
        }
    }

    /// The rule beside the meter (the crate's own words). A crate that has more to do says how many lines it still has,
    /// in a line of its Cargo.toml, `# budget_core: open 9`. The number is exact: a line more is red, and so is a line
    /// fewer until the number says so (C55). `unaos/scripts/buffers-check.sh` runs this test for `./arroyo gates`.
    #[cfg(feature = "std")]
    #[test]
    fn buffers_beside_the_meter_say_their_bound() {
        use std::{format, fs, path::{Path, PathBuf}, println, string::String};
        let within = |d: &Path| -> Vec<PathBuf> { fs::read_dir(d).map(|r| r.filter_map(|e| Some(e.ok()?.path())).collect()).unwrap_or_default() };
        let (mut read, mut over) = (0, Vec::new());
        let mut dirs = std::vec![Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")];
        while let Some(krate) = dirs.pop() {
            let Ok(toml) = fs::read_to_string(krate.join("Cargo.toml")) else {
                dirs.extend(within(&krate).into_iter().filter(|p| p.is_dir() && !p.ends_with("target")));
                continue;
            };
            let name = krate.file_name().unwrap().to_string_lossy().into_owned();
            let open = toml.lines().find_map(|l| l.strip_prefix("# budget_core: open ")?.trim().parse::<usize>().ok());
            // or the crate comes by another (hevc_core's by h264_core) and says so
            if !links(&toml) && open.is_none() {
                continue;
            }
            let (mut found, mut todo): (Vec<String>, _) = (Vec::new(), within(&krate.join("src")));
            while let Some(p) = todo.pop() {
                if p.is_dir() {
                    todo.extend(within(&p));
                } else if p.extension().is_some_and(|e| e == "rs") && !p.ends_with("tests.rs") {
                    let text = fs::read_to_string(&p).unwrap();
                    found.extend(unsaid(&text).into_iter().map(|i| format!("{}:{}: {}", p.display(), i + 1, text.lines().nth(i).unwrap_or("").trim())));
                }
            }
            read += 1;
            let may = open.unwrap_or(0);
            println!("{name}: {} of {may} lines without a bound", found.len());
            if found.len() < may {
                over.push(format!("{name}: {} lines are open and its Cargo.toml says {may}: write `# budget_core: open {}`", found.len(), found.len()));
            } else if found.len() > may {
                over.push(format!("{name}: {} lines are open and its Cargo.toml says {may}:", found.len()));
                over.extend(found);
            }
        }
        assert!(read >= 5, "only {read} crates read");
        assert!(over.is_empty(), "say `// bounded: <by what>`, or ask the meter:\n{}", over.join("\n"));
    }

    /// Is budget_core in `toml` as a dependency of what the crate ships, in any of the ways to write one?
    #[cfg(feature = "std")]
    fn links(toml: &str) -> bool {
        let mut ships = false;
        toml.lines().map(str::trim).any(|l| {
            if let Some(h) = l.strip_prefix('[') {
                let h = h.split(']').next().unwrap_or("");
                let own = |h: &str| h == "dependencies" || h.ends_with(".dependencies");
                ships = own(h) || h.rsplit_once('.').is_some_and(|(h, _)| own(h));
                return ships && h.ends_with("dependencies.budget_core");
            }
            let key = l.split(['=', '.']).next().unwrap_or("").trim().trim_matches('"');
            ships && !l.starts_with('#') && (key == "budget_core" || l.replace(' ', "").contains("package=\"budget_core\""))
        })
    }

    /// What makes or grows a buffer. `+=` with a borrow or a literal (blank by then) after it is a `String`'s.
    #[cfg(feature = "std")]
    const MAKES: &[&str] = &[
        "vec!", "format!", "write!(", "writeln!(", "with_capacity(", ".to_vec()", ".into_vec()", ".to_string()", ".to_owned()", ".into_owned()", ".into()",
        ".clone()", ".cloned()", ".clone_from(", ".clone_into(", ".collect(", ".collect::<", ".unzip(", ".unzip::<", ".partition(", ".partition::<",
        ".resize(", ".resize_with(", ".extend(", ".extend_from_slice(", ".extend_from_within(", ".append(", ".push(", ".push_str(", ".push_back(",
        ".push_front(", ".insert(", ".insert_str(", ".entry(", ".reserve(", ".reserve_exact(", ".try_reserve(", ".try_reserve_exact(", ".split_off(", ".splice(",
        ".concat()", ".join(", ".repeat(", ".replace(", ".replacen(", ".to_uppercase()", ".to_lowercase()", ".to_ascii_uppercase()", ".to_ascii_lowercase()",
        ".into_boxed_slice(", "::from_iter(", "String::from(", "Vec::from(", "Box::new(", "Box::from(", "Rc::new(", "Rc::from(", "Arc::new(", "Arc::from(",
        "Box::default(", "Rc::default(", "Arc::default(", "::new_uninit", "::new_zeroed", "::make_mut(", "+= &", "+=  ",
        // a method by its type's name: called so, or handed on (`.map(Vec::clone)`)
        "Vec::push", "Vec::append", "Vec::extend", "Vec::insert", "Vec::resize", "Vec::reserve", "VecDeque::push", "String::push", "String::insert", "String::extend",
        "::clone(", "::clone)", "::clone,", "::to_vec", "::to_owned", "::to_string", "::into)", "::into(", "Vec::from)", "String::from)", "Box::new)", "Rc::new)", "Arc::new)",
    ];

    /// The lines (from 0) of what `text` ships that make or grow a buffer, do not ask a meter, and do not say their bound.
    #[cfg(feature = "std")]
    fn unsaid(text: &str) -> Vec<usize> {
        let code = shipped(text);
        let word = |l: &str, w: &str| l.strip_suffix(w).is_some_and(|b| !b.ends_with(|c: char| c.is_alphanumeric() || c == '_'));
        // the meter's own two of those names take the list first; `a.append(&mut b)` is `Vec`'s (C55). And a line written to
        // the formatter of a `Display` is its caller's.
        let asks = |l: &str, at: usize, m: &str| match m {
            ".push(" | ".append(" => l[at + m.len()..].starts_with("&mut ") && (word(&l[..at], "m") || word(&l[..at], "meter")),
            "write!(" | "writeln!(" => l[at + m.len()..].starts_with("f,"),
            _ => false,
        };
        let makes = |l: &str| MAKES.iter().any(|m| l.match_indices(m).any(|(at, _)| !asks(l, at, m)));
        code.lines().zip(text.lines()).enumerate().filter(|(_, (c, l))| makes(c) && !l.contains("// bounded: ")).map(|(i, _)| i).collect()
    }

    /// `text` with its comments, its strings and every item under `#[cfg(test)]` or `#[cfg(all(test, ..` blank, line for line.
    #[cfg(feature = "std")]
    fn shipped(text: &str) -> std::string::String {
        let t = text.as_bytes();
        let mut o = t.to_vec();
        let blank = |o: &mut Vec<u8>, a: usize, b: usize| o[a..b].iter_mut().filter(|c| **c != b'\n').for_each(|c| *c = b' ');
        let find = |from: usize, what: &str| text.as_bytes()[from..].windows(what.len()).position(|w| w == what.as_bytes()).map_or(t.len(), |n| from + n);
        let mut i = 0;
        while i < t.len() {
            let rest = &t[i..];
            let word = i > 0 && (t[i - 1].is_ascii_alphanumeric() || t[i - 1] == b'_') && t[i - 1] != b'b';
            let hashes = rest.iter().skip(1).take_while(|c| **c == b'#').count();
            let end = if rest.starts_with(b"//") {
                find(i, "\n")
            } else if rest.starts_with(b"/*") {
                let (mut deep, mut j) = (1, i + 2);
                while j < t.len() && deep > 0 {
                    match &t[j..t.len().min(j + 2)] {
                        b"/*" => (deep, j) = (deep + 1, j + 2),
                        b"*/" => (deep, j) = (deep - 1, j + 2),
                        _ => j += 1,
                    }
                }
                j
            } else if rest[0] == b'r' && !word && rest.get(1 + hashes) == Some(&b'"') {
                let close = std::format!("\"{}", "#".repeat(hashes));
                find(i + hashes + 2, &close) + close.len()
            } else if rest[0] == b'"' {
                let mut j = i + 1;
                while j < t.len() && t[j] != b'"' {
                    j += if t[j] == b'\\' { 2 } else { 1 };
                }
                j + 1
            } else if rest.starts_with(b"'\\") {
                find(i + 3, "'") + 1
            } else if rest[0] == b'\'' {
                // a character, or a lifetime: a character ends with its quote
                let n = text[i + 1..].chars().next().map_or(1, char::len_utf8);
                if rest.get(1 + n) == Some(&b'\'') { i + n + 2 } else { i + 1 }
            } else {
                i += 1;
                continue;
            };
            let end = end.min(t.len());
            blank(&mut o, i, end);
            i = end;
        }
        let mut at = 0;
        while at < o.len() {
            if !(o[at..].starts_with(b"#[cfg(test)]") || o[at..].starts_with(b"#[cfg(all(test")) {
                at += 1;
                continue;
            }
            // to the end of the item: its `;` or `,`, or the brace that closes it
            let (mut deep, mut j) = (0, at);
            while j < o.len() {
                match o[j] {
                    b'(' | b'[' | b'{' => deep += 1,
                    b')' | b']' | b'}' => deep -= 1,
                    _ => {}
                }
                j += 1;
                if deep < 0 || deep == 0 && matches!(o[j - 1], b'}' | b';' | b',') {
                    break;
                }
            }
            blank(&mut o, at, j);
            at = j;
        }
        std::string::String::from_utf8_lossy(&o).into_owned()
    }

    /// C45: the gate itself, on a source with everything it once missed.
    #[cfg(feature = "std")]
    #[test]
    fn the_gate_reads_all_that_ships() {
        let src = "\
#[cfg(test)]
use x::y;
fn a() { v.resize(9, 0); }
#[cfg(all(test, unix))]
mod t { fn b() { vec![\"}\"] } }
fn c(m: &M) { m.push(&mut v, 1)?; v.push(1); }
fn d<'a>(x: &'a str) { x.to_string() } // vec![
/* vec![ /* .clone() */ */ const E: &str = r#\"format!(\"\"#;
fn f() { g().collect::<Result<Vec<_>, _>>() }
fn h() { ('\\'', '\"', b.clone()) } // bounded: so
fn i() { ('\\'', '\"', b.clone()) }
fn j() { Box::new(format!(\"{}\", 1)) }
";
        assert_eq!(unsaid(src), [2, 5, 6, 8, 10, 11]);
        // C55: each of these is a line of its own
        let grows = "all.append(&mut row)|sum.push(&mut x)|a.get(1).cloned()|i.unzip()|i.partition(f)|s.replace(a, b)|let s: String = t.into()|s.to_uppercase()\
            |write!(s, \"{x}\")|s += &t|s += \"t\"|Vec::push(&mut v, x)|i.map(Vec::clone)|Rc::make_mut(&mut r)|Arc::make_mut(&mut r)|Box::<[u8]>::new_uninit_slice(n)\
            |i.map(ToOwned::to_owned)|i.map(Into::into)|v.try_reserve(n)";
        for l in grows.split('|') {
            assert_eq!(unsaid(l), [0], "{l}");
        }
        for l in ["m.append(&mut a, &b)", "self.m.push(&mut a, 1)", "self.meter.push(&mut a, 1)", "write!(f, \"x\")", "n += 1", "core::mem::replace(&mut a, b)"] {
            assert!(unsaid(l).is_empty(), "{l}");
        }
        for t in ["[dependencies]\nbudget_core = { path = \"x\" }", "[dependencies.budget_core]\npath = \"x\"", "[dev-dependencies]\na = \"1\"\n[dependencies]\nbudget_core.path = \"x\"",
            "[target.'cfg(unix)'.dependencies]\nbudget_core = { path = \"x\" }", "[dependencies]\nmeter = { package = \"budget_core\", path = \"x\" }"] {
            assert!(links(t), "{t}");
        }
        for t in ["[dev-dependencies]\nbudget_core = { path = \"x\" }", "[dev-dependencies.budget_core]\npath = \"x\"", "[package]\nname = \"budget_core\"", "[dependencies]\n# budget_core = 1"] {
            assert!(!links(t), "{t}");
        }
    }

    #[cfg(feature = "std")]
    #[test]
    fn the_machine_is_asked_for_its_memory() {
        assert_eq!(host::meminfo("MemTotal: 9 kB\nMemAvailable:    2048 kB\n"), Some(2 << 20));
        assert_eq!(host::meminfo("MemTotal: 9 kB\n"), None);
        assert!(Budget::for_host().max_bytes > 0);
    }

    #[test]
    fn a_film_is_held_to_the_clock() {
        const P: u64 = 1_000;
        // no time goes by: the burst, and then nothing, however many packets
        let mut a = Allowance::new(P);
        let took = |a: &mut Allowance, t: u64| {
            let w = a.packet(t);
            a.spent(w);
            w
        };
        assert_eq!(took(&mut a, 5), 16 * P);
        assert_eq!((0..1000).map(|_| took(&mut a, 5)).sum::<u64>(), 48 * P);
        // a second is 480 pictures' work, at most the burst at once
        assert_eq!((1..=1000).map(|ms| took(&mut a, 5 + ms)).sum::<u64>(), 480 * P);
        // a clock that starts again adds nothing at that moment, and goes on adding
        assert_eq!(took(&mut a, 0), 0);
        assert_eq!(took(&mut a, 10), 48 * P / 10);
        assert_eq!(took(&mut a, u64::MAX), 16 * P);
        assert_eq!(a.left, 48 * P);
        assert_eq!(Allowance::new(u64::MAX).packet(0), u64::MAX);
        let mut a = Allowance::new(u64::MAX);
        a.packet(0);
        a.spent(u64::MAX);
        assert_eq!(a.packet(u64::MAX), u64::MAX, "no overflow");
    }
}
