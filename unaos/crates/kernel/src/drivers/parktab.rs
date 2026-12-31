// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — driver
//!
//! The table of the tasks that wait for a busy disk (`block::ParkScope`), one slot each, found by the task's id (BLKBUSY SR10274). A slot
//! is what keeps the scheduler from ending a task where it sleeps with its process's lock held ([`Slot::keep`]), so there is always one
//! more: the table grows by a block of [`BLOCK`] when fewer than [`SPARE`] are free behind the one just taken, and never shrinks (LEDGER
//! SR10957). It was 64 slots: the next task slept without one, and when it was ended there its lock and its memory were lost.
//! Atomics only, for the scheduler asks with interrupts off; `take` alone may use the kernel heap, and does without when that is full.

use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, AtomicU64, Ordering};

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
}

impl Slot {
    const FREE: Slot = Slot {
        tid: AtomicU64::new(0),
        deadline: AtomicU64::new(0),
        first: AtomicU64::new(0),
        last: AtomicU64::new(0),
        nopark: AtomicU32::new(0),
        keep: AtomicBool::new(false),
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
        let _ = self.tid.compare_exchange(tid, 0, Ordering::AcqRel, Ordering::Relaxed);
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

fn slots() -> impl Iterator<Item = &'static Slot> {
    core::iter::successors(Some(&FIRST), |b| b.next()).flat_map(|b| b.slots.iter())
}

/// The slot of task `tid`.
pub fn of(tid: u64) -> Option<&'static Slot> {
    slots().find(|s| s.tid.load(Ordering::Acquire) == tid)
}

/// A free slot for task `tid`, which has none. `None` = all are taken and the heap has refused a block [`SPARE`] times.
pub fn take(tid: u64) -> Option<&'static Slot> {
    let mine = slots().find(|s| s.tid.compare_exchange(0, tid, Ordering::AcqRel, Ordering::Relaxed).is_ok());
    if let Some(s) = mine {
        s.clear();
    }
    if slots().filter(|s| s.tid.load(Ordering::Relaxed) == 0).take(SPARE).count() < SPARE {
        grow();
        if mine.is_none() {
            return slots().find(|s| s.tid.compare_exchange(0, tid, Ordering::AcqRel, Ordering::Relaxed).is_ok());
        }
    }
    mine
}

fn grow() {
    let mut v: Vec<Block> = Vec::new();
    if v.try_reserve_exact(1).is_err() {
        return;
    }
    v.push(Block::EMPTY);
    let Some(new) = v.leak().first_mut() else { return };
    let mut at = &FIRST;
    // Another core may add one at the same time: both stay.
    while at.next.compare_exchange(core::ptr::null_mut(), new, Ordering::AcqRel, Ordering::Acquire).is_err() {
        let Some(b) = at.next() else { continue };
        at = b;
    }
}

/// Task `tid` was ended: its slots are free again. How many there were.
pub fn dead(tid: u64) -> u32 {
    slots().filter(|s| tid != 0 && s.tid.compare_exchange(tid, 0, Ordering::AcqRel, Ordering::Relaxed).is_ok()).count() as u32
}

/// Slots there are.
pub fn size() -> usize {
    slots().count()
}
