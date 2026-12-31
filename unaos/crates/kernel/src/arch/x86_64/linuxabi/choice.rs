// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — driver
//!
//! LINUXMEM (LEDGER SR11028): who ends when Linux programs have no memory left. The rule as text, and what it was measured against:
//! `docs/dev/evidence/selfhost/VICTIM-RULE.md`. Here is the choice alone; asking, waiting, marking and ending is `oom.rs`.
//!
//! * A NODE is a program and its forks that run nothing else (`ProcInfo::unit`, kept by `table.rs`); it hangs under the node that started it.
//! * From the first program down into the largest branch, while that holds what its top holds and [`F`]: the branch that ends. One copy that
//!   holds [`F`] and twice what any other copy of its node does ends alone.
//! * It ends in two steps: first the deepest part of it that gives [`F`], then, if a page is lacking still, the rest.
//! * What hangs under one program and holds as much as it is no swarm when it is of several process groups: the largest group ends alone, and
//!   when one branch of it is chosen nobody of another group is next.
//!
//! It runs in a page fault, when the kernel heap may have nothing: no allocation. A set of processes is a word, a bit for each record of the
//! table. All sums are the books' (`holders.rs`): frames and page tables. The kernel heap does not come back as pages.

use super::{holders, proc::Procs, PAGE};
use core::sync::atomic::Ordering::{Acquire, Relaxed};

/// So much has to come back.
pub const F: u64 = 128 << 20;
const N: usize = 64;
/// The node of the first program, which is there also when none of it is among those to choose from.
const FIRST: usize = N;
const FIRST_PID: u32 = 1;

fn bits(mut m: u64) -> impl Iterator<Item = usize> {
    core::iter::from_fn(move || {
        let k = m.trailing_zeros() as usize;
        m &= m.wrapping_sub(1);
        (k < N).then_some(k)
    })
}

/// Who may be chosen, and how they hang together. A node goes by the index of its first process.
struct World<'a> {
    all: &'a Procs,
    /// The spaces of those that are ending already, and what these give by themselves.
    going: u64,
    base: u64,
    members: [u64; N + 1],
    branch: [u64; N + 1],
    over: [usize; N + 1],
}

impl<'a> World<'a> {
    fn new(all: &'a Procs, on: u64, going: u64) -> Self {
        let unit = |k: usize| all.get(k).map_or(0, |i| i.unit.load(Acquire));
        // The node with this id: where it is, if one of `on` is in it.
        let at = |u: u32| if u == FIRST_PID { Some(FIRST) } else { bits(on).find(|k| unit(*k) == u) };
        let mut w = World { all, going, base: frames(going), members: [0; N + 1], branch: [0; N + 1], over: [FIRST; N + 1] };
        for k in bits(on) {
            w.members[at(unit(k)).unwrap_or(FIRST)] |= 1 << k;
        }
        for k in bits(on).filter(|k| at(unit(*k)) == Some(*k)) {
            // Up to the nearest that has a process here. Of one that has none here, a record that is ending says what is above it.
            let mut a = all.get(k).map_or(0, |i| i.above.load(Acquire));
            for _ in 0..N {
                if let Some(o) = at(a) {
                    w.over[k] = o;
                    break;
                }
                a = all.iter().find(|i| i.unit.load(Acquire) == a).map_or(FIRST_PID, |i| i.above.load(Acquire));
            }
        }
        for k in (0..N).filter(|k| w.members[*k] != 0) {
            let mut o = k;
            for _ in 0..N {
                w.branch[o] |= w.members[k];
                if o == FIRST {
                    break;
                }
                o = w.over[o];
            }
        }
        w.branch[FIRST] = on;
        w
    }

    /// Bytes that come back if `m` end beside those that are ending.
    fn back(&self, m: u64) -> u64 {
        gives(self.all, m, self.going, self.base)
    }

    fn id(&self, n: usize) -> u32 {
        if n == FIRST { FIRST_PID } else { self.all.get(n).map_or(0, |i| i.unit.load(Acquire)) }
    }

    fn own(&self, n: usize) -> u64 {
        self.back(self.members[n])
    }

    /// What hangs under `n`.
    fn under(&self, n: usize) -> u64 {
        self.branch[n] & !self.members[n]
    }

    fn kids(&self, n: usize) -> impl Iterator<Item = usize> + '_ {
        (0..N).filter(move |k| self.members[*k] != 0 && self.over[*k] == n)
    }

    /// The largest branch under `n`: `(bytes, id, node)`.
    fn largest(&self, n: usize) -> Option<(u64, u32, usize)> {
        self.kids(n).map(|k| (self.back(self.branch[k]), self.id(k), k)).max()
    }

    /// The two largest copies in `n`, who heads it left out: `(bytes, process)`.
    fn copies(&self, n: usize) -> [Option<(u64, usize)>; 2] {
        let mut c = [None; 2];
        for k in bits(self.members[n]).filter(|k| self.all.get(*k).is_some_and(|i| i.pid != self.id(n))) {
            let x = Some((self.back(1 << k), k));
            if x > c[0] {
                c = [x, c[0]];
            } else if x > c[1] {
                c[1] = x;
            }
        }
        c
    }

    /// One copy that holds twice what any other of its node does. It is measured against its like, not against the program.
    fn odd(&self, n: usize) -> Option<u64> {
        let [a, b] = self.copies(n);
        a.filter(|a| a.0 >= F && b.is_none_or(|b| a.0 >= 2 * b.0)).map(|a| 1 << a.1)
    }

    /// The process group of the node `k`.
    fn key(&self, k: usize) -> u32 {
        let id = self.id(k);
        self.all.iter().find(|i| i.pid == id).or(self.all.get(k)).map_or(0, |i| i.pgid.load(Acquire))
    }

    /// What hangs under `n` holds as much as it and is of several process groups: that of `k`, which hangs there.
    fn apart(&self, n: usize, k: usize) -> Option<u64> {
        let g = self.kids(n).filter(|o| self.key(*o) == self.key(k)).fold(0, |m, o| m | self.branch[o]);
        (g != self.under(n) && self.back(self.under(n)) >= self.own(n)).then_some(g)
    }

    /// The largest of these groups; of two alike the one with the higher number.
    fn group(&self, n: usize) -> Option<u64> {
        self.kids(n).filter_map(|k| Some((self.key(k), self.apart(n, k)?))).map(|(id, g)| (self.back(g), id, g)).max().map(|x| x.2)
    }
}

/// Bytes that come back if `m` end beside the spaces `going`, which give `base` frames by themselves.
fn gives(all: &Procs, m: u64, going: u64, base: u64) -> u64 {
    let who = bits(m).filter_map(|k| all.get(k)).fold(going, |w, i| w | 1 << i.answers().number);
    let tables: usize = bits(m).filter_map(|k| all.get(k)).map(|i| i.books.tables.load(Relaxed)).sum();
    (frames(who).saturating_sub(base) + tables as u64) * PAGE
}

/// Do `m` give [`F`] beside those that are ending? By the same sum as the choice.
pub fn enough(all: &Procs, m: u64, going: u64) -> bool {
    gives(all, m, going, frames(going)) >= F
}

/// Frames, those that may come back counted too: rather one ends who gives less than it seems than that a large one is not seen.
fn frames(who: u64) -> u64 {
    let (known, more) = holders::comes_back(who);
    known + more
}

/// `(who ends now, who ends next if a page is lacking still)`, of the processes `on`. `going`: the spaces of those that are ending.
pub fn pick(all: &Procs, on: u64, going: u64) -> (u64, u64) {
    let w = World::new(all, on, going);
    // The end of the first program is the end of the run. While it holds less than F the largest of its branches and copies goes, however small
    // (SR11035). It holds what does not come back when all of its copies end: what it shares with them too.
    let copies = bits(w.members[FIRST]).filter(|k| all.get(*k).is_some_and(|i| i.pid != FIRST_PID)).fold(0, |m, k| m | 1 << k);
    let small = w.own(FIRST).saturating_sub(w.back(copies)) < F;
    if small && let Some(c) = w.copies(FIRST)[0] && w.largest(FIRST).is_none_or(|b| c.0 >= b.0) {
        return (1 << c.1, 0);
    }
    let mut top = FIRST;
    while let Some((a, _, k)) = w.largest(top) {
        if !(small && top == FIRST) && (a < w.own(top) || a < F) {
            break;
        }
        top = k;
    }
    if let Some(c) = w.odd(top) {
        return (c, 0);
    }
    let mut whole = w.branch[top];
    while let Some((_, _, k)) = w.largest(top).filter(|x| x.0 >= F) {
        whole = w.apart(top, k).unwrap_or(whole); // the other groups have nothing to do with it (SR11039)
        top = k;
        if let Some(c) = w.odd(top) {
            return (c, whole & !c);
        }
    }
    if let Some(g) = w.group(top) {
        return (g, 0); // the others have nothing to do with it: nobody is next
    }
    let part = if w.back(w.under(top)) >= F { w.under(top) } else { w.branch[top] };
    (part, whole & !part)
}

/// Of each of `on`: its record, the id of its node, and the id of the node that hangs over that.
#[cfg(test)]
pub fn tree(all: &Procs, on: u64) -> alloc::vec::Vec<(usize, u32, u32)> {
    let w = World::new(all, on, 0);
    let of = |k: usize| (0..=N).find(|n| w.members[*n] >> k & 1 != 0).unwrap();
    bits(on).map(|k| (k, w.id(of(k)), w.id(w.over[of(k)]))).collect()
}
