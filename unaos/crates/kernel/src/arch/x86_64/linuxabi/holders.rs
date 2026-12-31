// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — driver
//!
//! LINUXMEM (LEDGER SR10976): what comes back if some of the Linux programs end, known at any moment without a look at a page.
//!
//! * Each address space has a number below [`SPACES`]. Each frame has the id of its SET: which spaces hold it, and how many times each.
//!   Each set counts its frames. A space that takes or drops a page moves the frame from one set to another.
//! * What comes back if the spaces `who` end is the frames of all sets that lie within `who` ([`comes_back`]): exact for one program, for
//!   a program with its forks, for a whole branch. Who started whom is not in the sets, so a new parent or an `execve` changes nothing here.
//! * The cache of file pages is nobody: a page that only `who` map counts, for the cache gives it when it is asked. How often a frame is
//!   held in all is still `cow.rs`'s count, and no frame is freed by what is said here.
//! * 2 bytes for each 4 KiB, and [`SETS`] sets of 1,180 bytes (4.6 MiB), made once with `cow::ready`. Nothing here allocates afterwards.
//! * A move takes as long with a thousand spaces as with one: a set keeps where the last frame went, and is found by a sum over its holders.
//! * A page that one space holds once, and nobody else, is of a set of that space's own, which there is always: it is never refused, so what a
//!   program holds by itself is always known (SR11020). Only the sets of SHARED pages can run out; file pages leave the last quarter of them
//!   to the private ones. A frame that found none is of the [`UNKNOWN`] one until it is free, and each space counts what it holds of
//!   those: [`comes_back`] says beside what it knows how much more it may be at most, never 0 for what it does not know.

use super::{cow, who::{Who, MOST}, AddrSpace, ADDR, CANON_MAX, OWN, PAGE};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// Spaces at once: a run's records (`table.rs`) and what an earlier run left.
pub const SPACES: usize = MOST;
/// Sets of pages that are shared, or held twice.
const SETS: usize = 4096;
/// The set of nobody, which a free frame is in; and that of a frame whose holders are not known.
const NOBODY: u16 = 0;
const UNKNOWN: u16 = 1;
/// The set of what the space `s` alone holds, once, is `ALONE + s`; the first set for any other choice. Only the latter have a [`Set`].
const ALONE: u16 = 2;
const SHARED: usize = ALONE as usize + SPACES;
const ALL_SETS: usize = SHARED + SETS;
const HEADS: usize = 1024;

struct Set {
    /// The sum of [`mix`] over its holders, each as often as it holds a frame.
    sum: u64,
    /// The next set of the same hash, or the next unused one; 0 = none.
    next: u16,
}

/// Where the last frame that came to a set, or left it, went, and by whose move: a fork and an exit move thousands the same way.
type Last = [(u16, u16); 2];
const NOT_YET: Last = [(u16::MAX, NOBODY); 2];

struct All {
    lo: u64,
    of: Vec<u16>,
    /// Of each set of shared pages, by its number less [`SHARED`]: itself, how many times each space holds a frame of it ([`SPACES`] bytes each),
    /// and the spaces that do as bits.
    sets: Vec<Set>,
    keys: Vec<u8>,
    who: Vec<Who>,
    /// Of every set.
    frames: Vec<u32>,
    last: Vec<Last>,
    heads: [u16; HEADS],
    unused: u16,
    unused_n: usize,
    /// Asks refused since the last sweep, of private pages and of file pages.
    refused: [u32; 2],
    /// How many times each space holds a frame of the [`UNKNOWN`] set.
    lost: Vec<u64>,
    spaces: Who,
    /// Of a space that a fork is filling, whose program is in no table yet: the space it is copied from; else itself.
    maker: Vec<u16>,
    /// Frames each space had to itself at the last [`note`]; 0 for one made since.
    noted: Vec<u32>,
    /// The same some seconds ago, a new one in turn, and which was the last.
    ago: [Vec<u32>; 3],
    turn: usize,
}

static ALL: crate::sync::Mutex<Option<All>> = crate::sync::Mutex::new(None);
/// Moves that did not fit what was known: 0, or there is a mistake here.
pub static WRONG: AtomicU64 = AtomicU64::new(0);

fn all<R>(f: impl FnOnce(&mut All) -> R) -> Option<R> {
    x86_64::instructions::interrupts::without_interrupts(|| ALL.lock().as_mut().map(f))
}

/// Make the books for the `n` frames from `lo` on. `false` = no memory.
pub(super) fn ready(lo: u64, n: usize) -> bool {
    if !super::choice::ready() {
        return false;
    }
    if all(|_| ()).is_some() {
        return true;
    }
    fn of<T: Clone>(n: usize, v: T) -> Option<Vec<T>> {
        let mut x = Vec::new();
        x.try_reserve_exact(n).ok()?;
        x.resize(n, v);
        Some(x)
    }
    let made = || {
        let mut sets = Vec::new();
        sets.try_reserve_exact(SETS).ok()?;
        sets.resize_with(SETS, || Set { sum: 0, next: 0 });
        let mut maker = of(SPACES, 0)?;
        maker.iter_mut().enumerate().for_each(|(s, m)| *m = s as u16);
        Some(All {
            lo, of: of(n, NOBODY)?, sets, keys: of(SETS * SPACES, 0)?, who: of(SETS, Who::NONE)?, frames: of(ALL_SETS, 0)?, last: of(ALL_SETS, NOT_YET)?,
            heads: [0; HEADS], unused: 0, unused_n: 0, refused: [0; 2], lost: of(SPACES, 0)?, spaces: Who::NONE, maker,
            noted: of(SPACES, 0)?, ago: [of(SPACES, 0)?, of(SPACES, 0)?, of(SPACES, 0)?], turn: 0,
        })
    };
    let Some(mut a) = made() else { return false };
    a.sweep();
    let more = x86_64::instructions::interrupts::without_interrupts(|| {
        let mut l = ALL.lock();
        if l.is_some() { Some(a) } else { *l = Some(a); None }
    });
    drop(more); // another program was first
    true
}

/// A number for a new space; `None` = all are in use, and it is not made.
pub(super) fn join() -> Option<u16> {
    all(|a| {
        let s = (0..SPACES).find(|s| !a.spaces.has(*s))?;
        a.spaces.add(s);
        a.noted[s] = 0;
        a.ago.iter_mut().for_each(|x| x[s] = 0);
        Some(s as u16)
    })?
}

/// The space `s` holds nothing more: its number is the next one's.
pub(super) fn leave(s: u16) {
    all(|a| {
        let lost = core::mem::take(&mut a.lost[s as usize]);
        if lost != 0 || a.frames[(ALONE + s) as usize] != 0 || a.shared().any(|(w, _)| w.has(s as usize)) {
            WRONG.fetch_add(1, Relaxed);
        }
        a.spaces = a.spaces.but(Who::one(s as usize));
        a.maker[s as usize] = s;
    });
}

/// A fork fills `s` with the pages of `from`: what both have comes back with `from`, until `s` is [`made`] a program's.
pub(super) fn under_way(s: u16, from: u16) {
    all(|a| a.maker[s as usize] = from);
}
pub(super) fn made(s: u16) {
    all(|a| a.maker[s as usize] = s);
}

/// The space `s` holds `f` once more.
pub(super) fn hold(s: u16, f: u64) {
    all(|a| a.shift(s, f, true));
}

/// The space `s` holds `f` once less.
pub(super) fn drop_one(s: u16, f: u64) {
    all(|a| a.shift(s, f, false));
}

/// `f` is free: whoever has it next is known again.
pub(super) fn freed(f: u64) {
    all(|a| {
        let Some(i) = a.at(f) else { return };
        match a.of[i] {
            NOBODY => return,
            UNKNOWN => {}
            _ => { WRONG.fetch_add(1, Relaxed); }
        }
        a.frames[a.of[i] as usize] -= 1;
        a.of[i] = NOBODY;
    });
}

/// The frames that come back if the spaces `who` end; what the cache keeps of them is given when it is asked. `(those that
/// are known, how many more it may be at most)`: the second is 0 unless the sets of shared pages have run out.
/// One pass over the sets that have frames: some microseconds.
pub fn comes_back(who: Who) -> (u64, u64) {
    all(|a| {
        let who = a.maker.iter().enumerate().filter(|(s, m)| **m as usize != *s && who.has(**m as usize)).fold(who, |mut w, (s, _)| { w.add(s); w });
        let alone: u64 = who.iter().map(|s| a.frames[ALONE as usize + s] as u64).sum();
        let shared: u64 = a.shared().filter(|(w, _)| w.within(&who)).map(|(_, n)| n as u64).sum();
        let lost: u64 = who.iter().map(|s| a.lost[s]).sum();
        (alone + shared, lost.min(a.frames[UNKNOWN as usize] as u64))
    }).unwrap_or((0, 0))
}

/// What each space has to itself, into `n`. One pass over the sets.
fn alone(a: &All, n: &mut [u32]) {
    n.copy_from_slice(&a.frames[ALONE as usize..SHARED]);
    for (w, k) in a.shared() {
        if let Some(s) = w.only() {
            n[s] += k;
        }
    }
}

/// Keep that, for [`noted`]: the room is small.
pub(super) fn note() {
    all(|a| {
        let mut n = core::mem::take(&mut a.noted);
        alone(a, &mut n);
        a.noted = n;
    });
}

/// The same every five seconds: the oldest of three is about ten seconds old.
pub(super) fn sample() {
    all(|a| {
        a.turn = (a.turn + 1) % 3;
        let mut n = core::mem::take(&mut a.ago[a.turn]);
        alone(a, &mut n);
        a.ago[a.turn] = n;
    });
}

/// Frames `s` had to itself `(about ten seconds ago, when the room was small first)`.
pub(super) fn noted(s: u16) -> (u64, u64) {
    all(|a| (a.ago[(a.turn + 1) % 3][s as usize] as u64, a.noted[s as usize] as u64)).unwrap_or((0, 0))
}

/// `(sets in use, frames whose holders are not known)`.
pub fn fill() -> (usize, u32) {
    all(|a| (a.frames.iter().skip(UNKNOWN as usize + 1).filter(|n| **n != 0).count(), a.frames[UNKNOWN as usize])).unwrap_or((0, 0))
}

/// A number for each space, all bits of which look like chance; two sets with one sum are told apart by their keys.
fn mix(s: u16) -> u64 {
    let x = (s as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let x = (x ^ x >> 30).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let x = (x ^ x >> 27).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ x >> 31
}

fn hash(sum: u64) -> usize {
    (sum >> 32) as usize % HEADS
}

impl All {
    fn at(&self, f: u64) -> Option<usize> {
        let i = (f.checked_sub(self.lo)? / PAGE) as usize;
        (i < self.of.len()).then_some(i)
    }

    /// The sets of shared pages that have frames: who holds them, and how many they are.
    fn shared(&self) -> impl Iterator<Item = (&Who, u32)> {
        self.frames[SHARED..].iter().zip(&self.who).filter(|(n, _)| **n != 0).map(|(n, w)| (w, *n))
    }

    /// The set `c` of shared pages: how often each space holds a frame of it.
    fn key(&self, c: u16) -> &[u8] {
        &self.keys[(c as usize - SHARED) * SPACES..][..SPACES]
    }

    /// So often the space `s` holds a frame of the set `c`, which is not [`UNKNOWN`].
    fn times(&self, c: u16, s: u16) -> u8 {
        if c as usize >= SHARED { self.key(c)[s as usize] } else { (c == ALONE + s) as u8 }
    }

    /// Who holds the frames of `c`.
    fn holders(&self, c: u16) -> Who {
        match c {
            NOBODY | UNKNOWN => Who::NONE,
            c if (c as usize) < SHARED => Who::one((c - ALONE) as usize),
            c => self.who[c as usize - SHARED],
        }
    }

    fn sum(&self, c: u16) -> u64 {
        match c {
            NOBODY | UNKNOWN => 0,
            c if (c as usize) < SHARED => mix(c - ALONE),
            c => self.sets[c as usize - SHARED].sum,
        }
    }

    fn shift(&mut self, s: u16, f: u64, more: bool) {
        let Some(i) = self.at(f) else { return };
        let old = self.of[i];
        if old == UNKNOWN {
            let n = &mut self.lost[s as usize];
            match if more { n.checked_add(1) } else { n.checked_sub(1) } {
                Some(m) => *n = m,
                None => { WRONG.fetch_add(1, Relaxed); }
            }
            return;
        }
        let last = self.last[old as usize][more as usize];
        let to = if last.0 == s {
            last.1
        } else {
            let n = self.times(old, s);
            match if more { n.checked_add(1) } else { n.checked_sub(1) } {
                Some(m) => self.find(old, more, s, m, f),
                None => {
                    WRONG.fetch_add(!more as u64, Relaxed);
                    UNKNOWN
                }
            }
        };
        if to == UNKNOWN {
            // From now on each space counts for itself what it holds of it.
            let had = self.holders(old);
            had.iter().for_each(|h| self.lost[h] += self.times(old, h as u16) as u64);
            let l = &mut self.lost[s as usize];
            *l = if more { *l + 1 } else { l.saturating_sub(1) };
        }
        if old != NOBODY {
            self.frames[old as usize] -= 1;
        }
        if to != NOBODY {
            self.frames[to as usize] += 1;
        }
        self.of[i] = to;
    }

    /// The set of the holders of `old` with `s` among them `m` times, made if need be, for the frame `f`, which leaves `old`.
    fn find(&mut self, old: u16, more: bool, s: u16, m: u8, f: u64) -> u16 {
        let others = self.holders(old).but(Who::one(s as usize));
        let c = match (others.only(), m) {
            _ if others.is_empty() && m == 0 => NOBODY,
            _ if others.is_empty() && m == 1 => ALONE + s,
            (Some(o), 0) if self.times(old, o as u16) == 1 => ALONE + o as u16,
            _ => {
                let c = self.find_shared(old, more, s, m, f);
                if c == UNKNOWN {
                    return UNKNOWN;
                }
                c
            }
        };
        self.last[old as usize][more as usize] = (s, c);
        c
    }

    fn find_shared(&mut self, old: u16, more: bool, s: u16, m: u8, f: u64) -> u16 {
        let sum = if more { self.sum(old).wrapping_add(mix(s)) } else { self.sum(old).wrapping_sub(mix(s)) };
        let same = |a: &All, c: u16| {
            a.sets[c as usize - SHARED].sum == sum && a.key(c)[s as usize] == m && {
                let (k, i) = (a.key(c), s as usize);
                match old as usize {
                    o if o >= SHARED => { let q = a.key(old); k[..i] == q[..i] && k[i + 1..] == q[i + 1..] }
                    _ => a.holders(c).but(Who::one(i)) == a.holders(old).but(Who::one(i)) && a.holders(old).iter().all(|o| o == i || k[o] == 1),
                }
            }
        };
        let h = hash(sum);
        let mut c = self.heads[h];
        while c != 0 && !same(self, c) {
            c = self.sets[c as usize - SHARED].next;
        }
        if c != 0 {
            return c;
        }
        let file = cow::is_kept(f);
        let floor = if file { SETS / 4 } else { 0 };
        if self.unused_n <= floor {
            // A sweep looks at every set: not for each frame when none is to be had.
            let r = &mut self.refused[file as usize];
            *r += 1;
            if *r % 1024 != 1 {
                return UNKNOWN;
            }
            self.sweep();
            if self.unused_n <= floor {
                return UNKNOWN;
            }
            self.refused[file as usize] = 0;
        }
        let c = self.unused;
        let i = c as usize - SHARED;
        (self.unused, self.unused_n) = (self.sets[i].next, self.unused_n - 1);
        self.sets[i] = Set { sum, next: core::mem::replace(&mut self.heads[h], c) };
        let mut who = self.holders(old).but(Who::one(s as usize));
        if old as usize >= SHARED {
            let from = (old as usize - SHARED) * SPACES;
            self.keys.copy_within(from..from + SPACES, i * SPACES);
        } else {
            self.keys[i * SPACES..][..SPACES].fill(0);
            who.iter().for_each(|o| self.keys[i * SPACES + o] = 1);
        }
        self.keys[i * SPACES + s as usize] = m;
        if m != 0 {
            who.add(s as usize);
        }
        self.who[i] = who;
        self.last[c as usize] = NOT_YET;
        c
    }

    /// The sets without a frame are unused again. One that a frame is just leaving still counts it.
    fn sweep(&mut self) {
        (self.heads, self.unused, self.unused_n) = ([0; HEADS], 0, 0);
        self.last.fill(NOT_YET); // it may name one of them
        for i in (0..SETS).rev() {
            let next = if self.frames[SHARED + i] == 0 {
                self.unused_n += 1;
                &mut self.unused
            } else {
                &mut self.heads[hash(self.sets[i].sum)]
            };
            self.sets[i].next = core::mem::replace(next, (SHARED + i) as u16);
        }
    }
}

/// Reckon it again by a walk over every page of the space `a`: how much of what the sets say of it is not so. Nothing of it may change
/// meanwhile, and it takes as long as the space is large: for the tests.
#[cfg(any(test, feature = "witness"))]
pub fn check(a: &AddrSpace) -> u64 {
    let s = a.books.number as usize;
    let mut seen: Vec<u64> = alloc::vec![0; ALL_SETS];
    let (mut bad, mut unknown) = (0, 0);
    for (_, e) in a.leaves(0, CANON_MAX).filter(|(_, e)| e & OWN != 0) {
        match all(|all| all.at(e & ADDR).map(|i| all.of[i])).flatten() {
            Some(UNKNOWN) => unknown += 1,
            Some(c) => seen[c as usize] += 1,
            None => {}
        }
    }
    all(|all| {
        for c in ALONE..ALL_SETS as u16 {
            bad += seen[c as usize].abs_diff(all.frames[c as usize] as u64 * all.times(c, s as u16) as u64);
        }
        bad += seen[NOBODY as usize] + all.lost[s].abs_diff(unknown);
    });
    bad + WRONG.load(Relaxed)
}

/// [`check`] of every space whose lock is free, each with interrupts off: `(spaces, what is not so)`.
#[cfg(feature = "witness")]
pub fn check_all() -> (u32, u64) {
    super::proc::snapshot().iter().fold((0, 0), |(n, bad), i| {
        x86_64::instructions::interrupts::without_interrupts(|| match i.lp.try_lock() {
            Some(p) if i.books.tables.load(Relaxed) != 0 => (n + 1, bad + check(&p.asp)),
            _ => (n, bad),
        })
    })
}
