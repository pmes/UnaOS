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
//! It runs in a page fault, when the kernel heap may have nothing: no allocation. A set of processes has a bit for each record of the table
//! (`who.rs`), and what is reckoned for each node lies in a [`Room`] that is made with the books. All sums are the books' (`holders.rs`): frames and
//! page tables. The kernel heap does not come back as pages.
//!
//! Each program is asked once or twice what comes back with it, some microseconds each: a choice among a thousand takes some milliseconds
//! (SR11121; the table of times is in `VICTIM-RULE.md`).

use super::{holders, proc::Procs, who::{Who, MOST}, PAGE};
use alloc::vec::Vec;
use core::sync::atomic::Ordering::{Acquire, Relaxed};

/// So much has to come back.
pub const F: u64 = 128 << 20;
const N: usize = MOST;
/// The node of the first program, which is there also when none of it is among those to choose from.
const FIRST: usize = N;
const FIRST_PID: u32 = 1;

/// Which record has a number: a table half empty of indexes + 1, searched on from where the number's hash says.
struct Index(Vec<u16>);

impl Index {
    fn fill(&mut self, of: impl Iterator<Item = (u32, usize)>, number: impl Fn(usize) -> u32) {
        self.0.fill(0);
        for (u, k) in of {
            let i = self.place(u, &number);
            if self.0[i] == 0 {
                self.0[i] = k as u16 + 1; // the first that has it
            }
        }
    }

    fn place(&self, u: u32, number: impl Fn(usize) -> u32) -> usize {
        let mut i = (u.wrapping_mul(0x9E37_79B9) >> 16) as usize % self.0.len();
        while self.0[i] != 0 && number(self.0[i] as usize - 1) != u {
            i = (i + 1) % self.0.len();
        }
        i
    }

    fn find(&self, u: u32, number: impl Fn(usize) -> u32) -> Option<usize> {
        (self.0[self.place(u, number)] as usize).checked_sub(1)
    }
}

/// What is reckoned for each node in one choice: 280 KiB, made once.
struct Room {
    /// The records by their node: those to choose from, and all.
    of: [Index; 2],
    /// The id of each record's node, as it was when the choice began.
    unit: Vec<u32>,
    group: Vec<u32>,
    members: Vec<Who>,
    branch: Vec<Who>,
    over: Vec<usize>,
}

static ROOM: crate::sync::Mutex<Option<Room>> = crate::sync::Mutex::new(None);

/// Make the room. `false` = no memory.
pub(super) fn ready() -> bool {
    fn of<T: Clone>(n: usize, v: T) -> Option<Vec<T>> {
        let mut x = Vec::new();
        x.try_reserve_exact(n).ok()?;
        x.resize(n, v);
        Some(x)
    }
    let made = || Some(Room {
        of: [Index(of(2 * N + 1, 0)?), Index(of(2 * N + 1, 0)?)], unit: of(N, 0)?, group: of(N + 1, 0)?,
        members: of(N + 1, Who::NONE)?, branch: of(N + 1, Who::NONE)?, over: of(N + 1, FIRST)?,
    });
    if in_room(|r| r.is_some()) {
        return true;
    }
    let Some(new) = made() else { return false };
    let spare = in_room(|r| if r.is_some() { Some(new) } else { *r = Some(new); None });
    drop(spare); // another program was first
    true
}

fn in_room<R>(f: impl FnOnce(&mut Option<Room>) -> R) -> R {
    crate::arch::without_interrupts(|| f(&mut ROOM.lock()))
}

/// Who may be chosen, and how they hang together. A node goes by the index of its first process.
struct World<'a> {
    all: &'a Procs,
    /// The spaces of those that are ending already, and what these give by themselves.
    going: Who,
    base: u64,
    r: &'a mut Room,
}

impl<'a> World<'a> {
    fn new(all: &'a Procs, r: &'a mut Room, on: Who, going: Who) -> Self {
        r.members.fill(Who::NONE);
        r.branch.fill(Who::NONE);
        r.over.fill(FIRST);
        r.unit.iter_mut().zip(all.iter()).for_each(|(u, i)| *u = i.unit.load(Acquire));
        let Room { of: [mine, any], unit, group, members, branch, over } = &mut *r;
        mine.fill(on.iter().map(|k| (unit[k], k)), |k| unit[k]);
        any.fill((0..all.len()).map(|k| (unit[k], k)), |k| unit[k]);
        // The node with this id: where it is, if one of `on` is in it.
        let at = |u: u32| if u == FIRST_PID { Some(FIRST) } else { mine.find(u, |k| unit[k]) };
        for k in on.iter() {
            members[at(unit[k]).unwrap_or(FIRST)].add(k);
        }
        for k in on.iter().filter(|k| at(unit[*k]) == Some(*k)) {
            // Up to the nearest that has a process here. Of one that has none here, a record that is ending says what is above it.
            let mut a = all.get(k).map_or(0, |i| i.above.load(Acquire));
            for _ in 0..N {
                if let Some(o) = at(a) {
                    over[k] = o;
                    break;
                }
                a = any.find(a, |k| unit[k]).and_then(|k| all.get(k)).map_or(FIRST_PID, |i| i.above.load(Acquire));
            }
        }
        for k in (0..all.len()).filter(|k| !members[*k].is_empty()) {
            let mut o = k;
            for _ in 0..N {
                branch[o] = branch[o] | members[k];
                if o == FIRST {
                    break;
                }
                o = over[o];
            }
            group[k] = all.by_pid(unit[k]).or(all.get(k)).map_or(0, |i| i.pgid.load(Acquire));
        }
        branch[FIRST] = on;
        World { all, going, base: frames(going), r }
    }

    /// Bytes that come back if `m` end beside those that are ending.
    fn back(&self, m: Who) -> u64 {
        gives(self.all, m, self.going, self.base)
    }

    fn id(&self, n: usize) -> u32 {
        if n == FIRST { FIRST_PID } else { self.r.unit[n] }
    }

    fn own(&self, n: usize) -> u64 {
        self.back(self.r.members[n])
    }

    /// What hangs under `n`.
    fn under(&self, n: usize) -> Who {
        self.r.branch[n].but(self.r.members[n])
    }

    fn kids(&self, n: usize) -> impl Iterator<Item = usize> + '_ {
        (0..self.all.len()).filter(move |k| self.r.over[*k] == n && !self.r.members[*k].is_empty())
    }

    /// The largest branch under `n`: `(bytes, id, node)`.
    fn largest(&self, n: usize) -> Option<(u64, u32, usize)> {
        self.kids(n).map(|k| (self.back(self.r.branch[k]), self.id(k), k)).max()
    }

    /// The two largest copies in `n`, who heads it left out: `(bytes, process)`.
    fn copies(&self, n: usize) -> [Option<(u64, usize)>; 2] {
        let mut c = [None; 2];
        for k in self.r.members[n].iter().filter(|k| self.all.get(*k).is_some_and(|i| i.pid != self.id(n))) {
            let x = Some((self.back(Who::one(k)), k));
            if x > c[0] {
                c = [x, c[0]];
            } else if x > c[1] {
                c[1] = x;
            }
        }
        c
    }

    /// One copy that holds twice what any other of its node does. It is measured against its like, not against the program.
    fn odd(&self, n: usize) -> Option<Who> {
        let [a, b] = self.copies(n);
        a.filter(|a| a.0 >= F && b.is_none_or(|b| a.0 >= 2 * b.0)).map(|a| Who::one(a.1))
    }

    /// What hangs under `n` holds as much as it and is of several process groups: that of `k`, which hangs there.
    fn apart(&self, n: usize, k: usize) -> Option<Who> {
        let g = self.of_group(n, self.r.group[k]);
        (g != self.under(n) && self.swarm(n)).then_some(g)
    }

    fn of_group(&self, n: usize, group: u32) -> Who {
        self.kids(n).filter(|o| self.r.group[*o] == group).fold(Who::NONE, |m, o| m | self.r.branch[o])
    }

    fn swarm(&self, n: usize) -> bool {
        self.back(self.under(n)) >= self.own(n)
    }

    /// The largest of these groups; of two alike the one with the higher number.
    fn group(&self, n: usize) -> Option<Who> {
        let mut best: Option<(u64, u32, Who)> = None;
        if !self.swarm(n) {
            return None;
        }
        // From the lowest number up, each once.
        let mut last = None;
        while let Some(id) = self.kids(n).map(|k| self.r.group[k]).filter(|g| last.is_none_or(|l| *g > l)).min() {
            last = Some(id);
            let g = self.of_group(n, id);
            if g == self.under(n) {
                return None; // the only one
            }
            let b = self.back(g);
            if best.is_none_or(|x| b >= x.0) {
                best = Some((b, id, g));
            }
        }
        best.map(|x| x.2)
    }
}

/// Bytes that come back if `m` end beside the spaces `going`, which give `base` frames by themselves.
fn gives(all: &Procs, m: Who, going: Who, base: u64) -> u64 {
    let (mut who, mut tables) = (going, 0);
    for i in m.iter().filter_map(|k| all.get(k)) {
        who.add(i.answers().number as usize);
        tables += i.books.tables.load(Relaxed);
    }
    (frames(who).saturating_sub(base) + tables as u64) * PAGE
}

/// Do `m` give [`F`] beside those that are ending? By the same sum as the choice.
pub fn enough(all: &Procs, m: Who, going: Who) -> bool {
    gives(all, m, going, frames(going)) >= F
}

/// Frames, those that may come back counted too: rather one ends who gives less than it seems than that a large one is not seen.
fn frames(who: Who) -> u64 {
    let (known, more) = holders::comes_back(who);
    known + more
}

/// `(who ends now, who ends next if a page is lacking still)`, of the processes `on`. `going`: the spaces of those that are ending.
pub fn pick(all: &Procs, on: Who, going: Who) -> (Who, Who) {
    in_room(|r| r.as_mut().map_or((Who::NONE, Who::NONE), |r| of_world(&World::new(all, r, on, going))))
}

fn of_world(w: &World) -> (Who, Who) {
    let all = w.all;
    // The end of the first program is the end of the run. While it holds less than F the largest of its branches and copies goes, however small
    // (SR11035). It holds what does not come back when all of its copies end: what it shares with them too.
    let copies: Who = w.r.members[FIRST].iter().filter(|k| all.get(*k).is_some_and(|i| i.pid != FIRST_PID)).collect();
    let small = w.own(FIRST).saturating_sub(w.back(copies)) < F;
    if small && let Some(c) = w.copies(FIRST)[0] && w.largest(FIRST).is_none_or(|b| c.0 >= b.0) {
        return (Who::one(c.1), Who::NONE);
    }
    let mut top = FIRST;
    while let Some((a, _, k)) = w.largest(top) {
        if !(small && top == FIRST) && (a < w.own(top) || a < F) {
            break;
        }
        top = k;
    }
    if let Some(c) = w.odd(top) {
        return (c, Who::NONE);
    }
    let mut whole = w.r.branch[top];
    while let Some((_, _, k)) = w.largest(top).filter(|x| x.0 >= F) {
        whole = w.apart(top, k).unwrap_or(whole); // the other groups have nothing to do with it (SR11039)
        top = k;
        if let Some(c) = w.odd(top) {
            return (c, whole.but(c));
        }
    }
    if let Some(g) = w.group(top) {
        return (g, Who::NONE); // the others have nothing to do with it: nobody is next
    }
    let part = if w.back(w.under(top)) >= F { w.under(top) } else { w.r.branch[top] };
    (part, whole.but(part))
}

/// Of each of `on`: its record, the id of its node, and the id of the node that hangs over that.
#[cfg(test)]
pub fn tree(all: &Procs, on: Who) -> Vec<(usize, u32, u32)> {
    in_room(|r| {
        let w = World::new(all, r.as_mut().unwrap(), on, Who::NONE);
        let of = |k: usize| (0..=N).find(|n| w.r.members[*n].has(k)).unwrap();
        on.iter().map(|k| (k, w.id(of(k)), w.id(w.r.over[of(k)]))).collect()
    })
}
