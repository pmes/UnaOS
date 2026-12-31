// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — driver
//!
//! The table of the tasks that wait for a busy disk (`block::ParkScope`), one slot each, found by the task's id (BLKBUSY SR10274). A slot
//! is what keeps the scheduler from ending a task where it sleeps with its process's lock held ([`Slot::keep`]), so there is always one
//! more: the table grows by a block of [`BLOCK`] when fewer than [`SPARE`] are free behind the one just taken, and never shrinks (LEDGER
//! SR10957). It was 64 slots: the next task slept without one, and when it was ended there its lock and its memory were lost.
//!
//! A Linux task cannot do without: it waits with its process's lock held, and also yields to who holds one (`linuxabi/fd.rs`, `lk`). So there are as many
//! slots as there may be Linux tasks, over those that others use, before each is made ([`promise`]); else it is not made (LEDGER SR11152). No slot is
//! anybody's before it is taken: to have one means to wait, and a task that has one marked is not ended.
//!
//! Atomics only, for the scheduler asks with interrupts off; `take` alone may use the kernel heap, and does without when that is full.

use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, AtomicU64, AtomicUsize, Ordering};

pub const BLOCK: usize = 64;
/// So many are left when the heap first refuses a block: each later `take` asks again.
const SPARE: usize = 32;

pub struct Slot {
    pub tid: AtomicU64,
    /// In `arch::ms`; 0 = no refusal yet in this scope.
    pub deadline: AtomicU64,
    /// `arch::ms` at the scope's first refusal, and at its last park step.
    pub first: AtomicU64,
    pub last: AtomicU64,
    /// How many `NoPark` the task holds.
    pub nopark: AtomicU32,
    /// The task may hold a lock over its sleep (`block::park_keep`).
    pub keep: AtomicBool,
    /// It is counted in [`OTHERS`].
    other: AtomicBool,
}

impl Slot {
    const FREE: Slot = Slot {
        tid: AtomicU64::new(0),
        deadline: AtomicU64::new(0),
        first: AtomicU64::new(0),
        last: AtomicU64::new(0),
        nopark: AtomicU32::new(0),
        keep: AtomicBool::new(false),
        other: AtomicBool::new(false),
    };

    fn clear(&self) {
        self.deadline.store(0, Ordering::Release);
        self.first.store(0, Ordering::Relaxed);
        self.last.store(0, Ordering::Relaxed);
        self.nopark.store(0, Ordering::Release);
        self.keep.store(false, Ordering::Release);
    }

    /// The scope of task `tid` is over.
    pub fn give(&self, tid: u64) {
        self.clear();
        self.free(tid);
    }

    /// `true`: it was `tid`'s, and is nobody's now.
    fn free(&self, tid: u64) -> bool {
        // Only the one whose slot it is, or who ends that one, comes here with its number.
        let other = self.tid.load(Ordering::Acquire) == tid && self.other.swap(false, Ordering::AcqRel);
        let was = self.tid.compare_exchange(tid, 0, Ordering::AcqRel, Ordering::Relaxed).is_ok();
        if other {
            OTHERS.fetch_sub(1, Ordering::SeqCst);
        }
        was
    }
}

struct Block {
    slots: [Slot; BLOCK],
    next: AtomicPtr<Block>,
}

impl Block {
    const EMPTY: Block = Block { slots: [Slot::FREE; BLOCK], next: AtomicPtr::new(core::ptr::null_mut()) };

    fn next(&self) -> Option<&'static Block> {
        // SAFETY: null, or a block `grow` leaked: it is never freed, and only its atomics change.
        unsafe { self.next.load(Ordering::Acquire).as_ref() }
    }
}

static FIRST: Block = Block::EMPTY;
/// Slots that [`take_promised`] always finds: the most there were asked for at once. It does not go down, for the table does not shrink.
static PROMISED: AtomicUsize = AtomicUsize::new(0);
/// Slots taken by [`take`]: never more than [`size`] without [`PROMISED`].
static OTHERS: AtomicUsize = AtomicUsize::new(0);

fn slots() -> impl Iterator<Item = &'static Slot> {
    core::iter::successors(Some(&FIRST), |b| b.next()).flat_map(|b| b.slots.iter())
}

/// The slot of task `tid`.
pub fn of(tid: u64) -> Option<&'static Slot> {
    slots().find(|s| s.tid.load(Ordering::Acquire) == tid)
}

fn claim(tid: u64) -> Option<&'static Slot> {
    let s = slots().find(|s| s.tid.compare_exchange(0, tid, Ordering::AcqRel, Ordering::Relaxed).is_ok())?;
    s.clear();
    Some(s)
}

/// One of those that nobody is promised, for task `tid`, which has none. `None` = all are taken and the heap has refused a block [`SPARE`] times.
pub fn take(tid: u64) -> Option<&'static Slot> {
    // Counted first, then looked at, as `promise` does with its own: of two at once at least one sees the other, and that one goes back (SR11161).
    let more = || {
        OTHERS.fetch_add(1, Ordering::SeqCst);
        let room = OTHERS.load(Ordering::SeqCst) + PROMISED.load(Ordering::SeqCst) <= size();
        if !room {
            OTHERS.fetch_sub(1, Ordering::SeqCst);
        }
        room
    };
    if !more() && !(grow() && more()) {
        return None;
    }
    if OTHERS.load(Ordering::SeqCst) + PROMISED.load(Ordering::SeqCst) + SPARE > size() {
        grow();
    }
    let s = claim(tid);
    match s {
        Some(s) => s.other.store(true, Ordering::Release),
        None => _ = OTHERS.fetch_sub(1, Ordering::SeqCst), // one was given back behind the search, and another taken before it
    }
    s
}

/// One of the promised ones, for a task that was counted in a [`promise`].
pub fn take_promised(tid: u64) -> Option<&'static Slot> {
    // There is one. A search may miss it when others give and take meanwhile, so it is made again, but not for ever.
    (0..BLOCK).find_map(|_| claim(tid))
}

/// The most tasks at once that a slot is promised to.
pub fn promised() -> usize {
    PROMISED.load(Ordering::SeqCst)
}

/// From now on `n` tasks at once find a slot by [`take_promised`]. `false`: the heap has nothing for that, and it is as before. One caller at a time:
/// it has the table of the programs locked. Else a second one's number could be taken back with the first's.
#[must_use]
pub fn promise(n: usize) -> bool {
    let old = PROMISED.fetch_max(n, Ordering::SeqCst); // first: the others take no more than is left
    if old >= n {
        return true; // looked at when it was promised, and it is never less
    }
    while size() < n + OTHERS.load(Ordering::SeqCst) + SPARE && grow() {}
    let kept = size() >= n + OTHERS.load(Ordering::SeqCst);
    if !kept {
        let _ = PROMISED.compare_exchange(n, old, Ordering::SeqCst, Ordering::SeqCst);
    }
    kept
}

/// One block more. `false`: the heap has nothing.
fn grow() -> bool {
    let mut v: Vec<Block> = Vec::new();
    if v.try_reserve_exact(1).is_err() {
        return false;
    }
    v.push(Block::EMPTY);
    let Some(new) = v.leak().first_mut() else { return false };
    let mut at = &FIRST;
    // Another core may add one at the same time: both stay.
    while at.next.compare_exchange(core::ptr::null_mut(), new, Ordering::AcqRel, Ordering::Acquire).is_err() {
        let Some(b) = at.next() else { continue };
        at = b;
    }
    true
}

/// Task `tid` was ended: its slots are free again. How many there were.
pub fn dead(tid: u64) -> u32 {
    slots().filter(|s| tid != 0 && s.free(tid)).count() as u32
}

/// Slots there are.
pub fn size() -> usize {
    BLOCK * core::iter::successors(Some(&FIRST), |b| b.next()).count()
}
