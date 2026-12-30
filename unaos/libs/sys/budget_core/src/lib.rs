// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! BUDGETCORE (LEDGER SR10636): what one reader of a stranger's file may make, hold and do. The file is attacker-shaped, so
//! no number read from it sizes a buffer or a loop before it is held to the caller's [`Budget`], by a [`Meter`]. Past it the
//! answer is a [`Refused`], which says which limit, so a face can tell a person the truth.
//!
//! THERE IS NO DEFAULT. Every caller states its room: the kernel and a ring-3 program with a live heap ([`Budget::of_live`], or
//! a [`Live`] of their own), a host program with `Budget::for_host` (the `std` feature).
//!
//! THE UNIT OF WORK is one nanosecond of an optimised x86_64 host build on one desktop core, vector instructions allowed.
//! Each core measures its costs in it and rounds up. A soft-float kernel build takes several times as long for the same count: a
//! caller that means a time multiplies, and a core never states a second unit.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

use alloc::vec::Vec;
use core::cell::Cell;
use core::sync::atomic::{AtomicU64, Ordering::Relaxed};

const MIB: u64 = 1 << 20;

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
/// or is dropped. Counted bytes, so nobody is promised what another has.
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

    /// `left` bytes may be drawn from now on, beside what is out already.
    pub fn refill(&self, left: u64) {
        self.size.store(self.out.load(Relaxed).saturating_add(left), Relaxed);
    }

    /// Bytes drawn and not given back.
    pub fn out(&self) -> u64 {
        self.out.load(Relaxed)
    }

    pub fn left(&self) -> u64 {
        self.size.load(Relaxed).saturating_sub(self.out())
    }

    /// `n` bytes drawn, or none.
    pub fn draw(&self, n: u64) -> bool {
        let size = self.size.load(Relaxed);
        self.out.try_update(Relaxed, Relaxed, |o| o.checked_add(n).filter(|&t| t <= size)).is_ok()
    }

    pub fn give(&self, n: u64) {
        let _ = self.out.try_update(Relaxed, Relaxed, |o| Some(o.saturating_sub(n)));
    }
}

/// What a machine keeps free and the most one still takes: a heap of 256 MiB, or (aarch64) of 48.
const KEEP: u64 = if cfg!(target_arch = "aarch64") { 16 * MIB } else { 64 * MIB };
const CAP: u64 = if cfg!(target_arch = "aarch64") { 16 * MIB } else { 128 * MIB };

impl Budget {
    /// The work of a kernel's still, and of one step of its animation (within the desktop's own pass).
    pub const STILL_WORK: u64 = 3 << 29;
    pub const STEP_WORK: u64 = 1 << 27;
    /// The pixels of an animation a kernel plays: 1920 x 1088 and a little.
    pub const STEP_PIXELS: u64 = 1 << 21;

    /// All three limits, and no live heap.
    pub const fn new(max_pixels: u64, max_bytes: u64, max_work: u64) -> Budget {
        Budget { max_pixels, max_bytes, max_work, live: None, stop: None }
    }

    /// `n` bytes of a kernel's still: the output may be all of them, at four bytes a pixel.
    pub const fn of_bytes(n: u64) -> Budget {
        Self::new(n / 4, n, Self::STILL_WORK)
    }

    /// Of `free` bytes: half, or what is over `keep`, or `cap`, the least of them.
    pub const fn of_free(free: u64, keep: u64, cap: u64) -> Budget {
        let over = free.saturating_sub(keep);
        let n = if over < free / 2 { over } else { free / 2 };
        Self::of_bytes(if n > cap { cap } else { n })
    }

    /// A kernel's, its heap having `free` bytes free: [`of_free`](Self::of_free) with 64 MiB kept and 128 at most, on
    /// aarch64 16 and 16.
    pub const fn of_heap(free: usize) -> Budget {
        Self::of_free(free as u64, KEEP, CAP)
    }

    /// [`of_heap`](Self::of_heap) of what `free` answers now, and asked again at each allocation: what is kept stays free
    /// though others take from the heap meanwhile.
    pub fn of_live(free: fn() -> usize) -> Budget {
        Self::of_heap(free()).with_live(Live { free, keep: KEEP, account: None })
    }

    /// A host's, `available` bytes of memory being free: half of them, 12 GiB at most; 2^28 pixels; and the work of the
    /// dearest single unit any film core here takes four times over (AV1's: its `limits.rs`).
    pub const fn for_host_of(available: u64) -> Budget {
        let half = available / 2;
        Self::new(1 << 28, if half > 12 << 30 { 12 << 30 } else { half }, 5 << 35)
    }

    /// [`for_host_of`](Self::for_host_of) what the machine says is available now, or 8 GiB where it cannot be asked.
    #[cfg(feature = "std")]
    pub fn for_host() -> Budget {
        let said = std::fs::read_to_string("/proc/meminfo").ok();
        let kib = said.as_deref().and_then(|s| s.lines().find_map(|l| l.strip_prefix("MemAvailable:")?.trim().strip_suffix("kB")?.trim().parse::<u64>().ok()));
        Self::for_host_of(kib.map_or(8 << 30, |k| k.saturating_mul(1024)))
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

    /// For an animation the desktop's own pass steps: a screen's pixels, and little work a step.
    pub fn stepped(self) -> Budget {
        Budget { max_pixels: self.max_pixels.min(Self::STEP_PIXELS), max_work: self.max_work.min(Self::STEP_WORK), ..self }
    }

    /// This one with `n` bytes held by something else.
    pub fn less(self, n: u64) -> Budget {
        self.with_bytes(self.max_bytes.saturating_sub(n))
    }
}

/// The work of a whole film, held to its length: each packet gets a share, out of an allowance that film time fills. So a
/// million small packets are bounded as one large one is. A seek a person asked for begins anew ([`Allowance::new`]); one
/// the program makes for itself does not, or a film could earn work by being late.
#[derive(Clone, Copy, Debug)]
pub struct Allowance {
    picture: u64,
    left: u64,
    /// The latest packet time seen, ns.
    high: Option<i64>,
}

impl Allowance {
    /// Pictures' work one packet may take: a packet may code a whole pyramid of frames and show one.
    pub const SHARE: u64 = 16;
    /// Shares in hand at the start, and the most kept.
    pub const BURST: u64 = 4;
    /// Pictures' work a second of film adds.
    pub const RATE: u64 = 480;

    /// `picture`: the work of one picture of the film's size (each core's `picture_work`).
    pub const fn new(picture: u64) -> Allowance {
        Allowance { picture, left: Self::most(picture), high: None }
    }

    const fn most(picture: u64) -> u64 {
        picture.saturating_mul(Self::SHARE * Self::BURST)
    }

    /// The work the packet at `pts_ns` may take ([`Budget::max_work`]). Times that go back add nothing.
    pub fn packet(&mut self, pts_ns: i64) -> u64 {
        let high = *self.high.get_or_insert(pts_ns);
        if pts_ns > high {
            let more = pts_ns.abs_diff(high) as u128 * (self.picture as u128 * Self::RATE as u128) / 1_000_000_000;
            self.left = self.left.saturating_add(u64::try_from(more).unwrap_or(u64::MAX)).min(Self::most(self.picture));
            self.high = Some(pts_ns);
        }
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

/// [`Refused::Memory`]'s words.
pub const NO_MEMORY: &str = "out of memory";

impl Refused {
    pub const fn words(self) -> &'static str {
        match self {
            Refused::Pixels => "over the decode budget: pixels",
            Refused::Bytes => "over the decode budget: bytes held",
            Refused::Work => "over the decode budget: work",
            Refused::Memory => NO_MEMORY,
            Refused::Stopped => "stopped by the caller",
        }
    }

    /// The refusal these are the words of.
    pub fn of(words: &str) -> Option<Refused> {
        [Refused::Pixels, Refused::Bytes, Refused::Work, Refused::Memory, Refused::Stopped].into_iter().find(|r| r.words() == words)
    }
}

/// A [`Budget`] and the running count against it. Every allocation and every piece of work asks it first.
#[derive(Debug)]
pub struct Meter {
    budget: Budget,
    spent: Cell<u64>,
    spent_out: Cell<bool>,
    /// Bytes drawn on the account.
    drawn: Cell<u64>,
}

/// The same budget and count; what it holds is its own.
impl Clone for Meter {
    fn clone(&self) -> Meter {
        Meter { budget: self.budget, spent: self.spent.clone(), spent_out: self.spent_out.clone(), drawn: Cell::new(0) }
    }
}

impl Drop for Meter {
    fn drop(&mut self) {
        self.held(0);
    }
}

impl Meter {
    pub fn new(budget: Budget) -> Meter {
        Meter { budget, spent: Cell::new(0), spent_out: Cell::new(false), drawn: Cell::new(0) }
    }

    pub fn budget(&self) -> Budget {
        self.budget
    }

    /// Another budget; one that had run out of work begins again. What is held stays drawn when the account is the same.
    pub fn set(&mut self, budget: Budget) {
        let account = |b: &Budget| b.live.and_then(|l| l.account).map(core::ptr::from_ref);
        if account(&self.budget) != account(&budget) {
            self.held(0);
        }
        self.budget = budget;
        self.spent.set(0);
        self.spent_out.set(false);
    }

    /// The work of the call going on, or of the last one.
    pub fn spent(&self) -> u64 {
        self.spent.get()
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

    /// `n` things at `cost` each are about to be done.
    pub fn charge(&self, n: usize, cost: u64) -> Result<(), Refused> {
        let sum = self.spent.get().saturating_add((n as u64).saturating_mul(cost));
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

    /// `n` bytes are about to be held, all told: the account is drawn on up to that.
    pub fn bytes(&self, n: u64) -> Result<(), Refused> {
        if n > self.budget.max_bytes {
            return Err(Refused::Bytes);
        }
        if let Some(a) = self.budget.live.and_then(|l| l.account)
            && n > self.drawn.get()
        {
            if !a.draw(n - self.drawn.get()) {
                return Err(Refused::Memory);
            }
            self.drawn.set(n);
        }
        self.held(n);
        Ok(())
    }

    /// No more than `n` bytes are held now: the rest goes back to the account.
    pub fn held(&self, n: u64) {
        if let Some(a) = self.budget.live.and_then(|l| l.account)
            && n < self.drawn.get()
        {
            a.give(self.drawn.get() - n);
            self.drawn.set(n);
        }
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

    /// `s` appended; the vector grows by doubling (at most three times its length is held while it moves).
    pub fn append<T: Copy>(&self, v: &mut Vec<T>, s: &[T]) -> Result<(), Refused> {
        self.grow(v, s.len())?;
        v.extend_from_slice(s);
        Ok(())
    }

    /// `x` pushed, as [`append`](Self::append).
    pub fn push<T>(&self, v: &mut Vec<T>, x: T) -> Result<(), Refused> {
        self.grow(v, 1)?;
        v.push(x);
        Ok(())
    }

    fn grow<T>(&self, v: &mut Vec<T>, more: usize) -> Result<(), Refused> {
        if v.capacity() - v.len() < more {
            let to = v.len().saturating_add(more).max(v.capacity().saturating_mul(2)).saturating_mul(size_of::<T>());
            self.charge(to / 8, 1)?;
            self.take(to)?;
        }
        v.try_reserve(more).map_err(|_| Refused::Memory)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::sync::atomic::AtomicBool;

    fn plenty() -> usize {
        1 << 30
    }

    #[test]
    fn readers_of_one_account_never_hold_more_than_it_has() {
        static A: Account = Account::new();
        A.refill(1000);
        let b = Budget::new(1 << 20, 1 << 20, 1 << 20).with_live(Live { free: plenty, keep: 0, account: Some(&A) });
        let (x, mut y) = (Meter::new(b), Meter::new(b));
        x.bytes(700).unwrap();
        assert_eq!(y.bytes(400), Err(Refused::Memory));
        assert_eq!((A.out(), A.left()), (700, 300), "a refusal draws nothing");
        x.held(500);
        y.bytes(400).unwrap();
        assert_eq!(x.bytes(700), Err(Refused::Memory), "what it gave back is another's now");
        y.set(b);
        assert_eq!(A.out(), 900, "another budget over the same account keeps what is held");
        let z = x.clone();
        drop(x);
        assert_eq!(A.out(), 400);
        z.bytes(600).unwrap();
        A.refill(50);
        assert_eq!(A.left(), 50);
        drop((y, z));
        assert_eq!(A.out(), 0);
    }

    #[test]
    fn work_out_stays_out_and_a_stop_does_not() {
        static STOP: AtomicBool = AtomicBool::new(false);
        let b = Budget::new(10, 10, 100).with_stop(|| STOP.load(Relaxed));
        let mut m = Meter::new(b);
        m.charge(9, 10).unwrap();
        STOP.store(true, Relaxed);
        assert_eq!(m.charge(1, 1), Err(Refused::Stopped));
        assert_eq!(m.begin(), Err(Refused::Stopped));
        STOP.store(false, Relaxed);
        m.begin().unwrap();
        assert_eq!(m.charge(usize::MAX, u64::MAX), Err(Refused::Work));
        assert_eq!(m.begin(), Err(Refused::Work));
        assert_eq!(m.charge(0, 0), Err(Refused::Work));
        m.set(b);
        m.begin().unwrap();
        assert_eq!((m.pixels(11), m.bytes(11)), (Err(Refused::Pixels), Err(Refused::Bytes)));
    }

    #[test]
    fn the_live_heap_is_asked_at_each_allocation() {
        let m = Meter::new(Budget::new(0, 1 << 20, 1 << 20).with_live(Live { free: || 10_000, keep: 2_000, account: None }));
        assert_eq!(m.filled(8_000, 0u8).unwrap().len(), 8_000);
        assert_eq!(m.filled(8_001, 0u8), Err(Refused::Memory));
        let mut v = Vec::new();
        assert_eq!(m.append(&mut v, &[0u8; 9_000]), Err(Refused::Memory));
        m.push(&mut v, 7).unwrap();
        assert_eq!(v, [7]);
    }

    #[test]
    fn a_room_leaves_what_is_kept() {
        assert_eq!(Budget::of_free(100, 80, 1000).max_bytes, 20);
        assert_eq!(Budget::of_free(100, 10, 1000).max_bytes, 50);
        assert_eq!(Budget::of_free(100, 10, 30).max_bytes, 30);
        assert_eq!(Budget::of_free(100, 200, 30).max_bytes, 0);
        assert_eq!(Budget::for_host_of(8 << 30).max_bytes, 4 << 30);
        assert_eq!(Budget::for_host_of(u64::MAX).max_bytes, 12 << 30);
        assert_eq!(Budget::of_bytes(100).less(200).max_bytes, 0);
    }

    #[test]
    fn a_film_is_held_to_its_length() {
        const P: u64 = 1_000;
        // no film time goes by: the burst, and then nothing, however many packets
        let mut a = Allowance::new(P);
        let took = |a: &mut Allowance, t: i64| {
            let w = a.packet(t);
            a.spent(w);
            w
        };
        assert_eq!(took(&mut a, 5), 16 * P);
        assert_eq!((0..1000).map(|_| took(&mut a, 5)).sum::<u64>(), 48 * P);
        assert_eq!(took(&mut a, i64::MIN), 0, "a time that goes back");
        // a second of film is 480 pictures' work, at most the burst at once
        assert_eq!((1..=1000).map(|ms| took(&mut a, 5 + ms * 1_000_000)).sum::<u64>(), 480 * P);
        assert_eq!(took(&mut a, i64::MAX), 16 * P);
        assert_eq!(a.left, 48 * P);
        // 120 pictures a second, each four times the dearest one counted: never short
        let mut a = Allowance::new(P);
        for i in 0..1200 {
            assert!(a.packet(i * 8_333_333) >= 4 * P, "{i}");
            a.spent(39 * P / 10);
        }
        assert_eq!(Allowance::new(u64::MAX).packet(0), u64::MAX);
    }

    #[test]
    fn a_refusal_is_known_by_its_words() {
        for r in [Refused::Pixels, Refused::Bytes, Refused::Work, Refused::Memory, Refused::Stopped] {
            assert_eq!(Refused::of(r.words()), Some(r));
        }
        assert_eq!(Refused::of("malformed"), None);
    }
}
