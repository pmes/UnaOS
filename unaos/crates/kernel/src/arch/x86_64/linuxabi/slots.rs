// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — driver
//!
//! LINUXMEM (LEDGER SR11120): what the scheduler looks up for a Linux task by a number, with no lock and in a few steps however many tasks there
//! are: its thread key (`thread.rs`), FS_BASE (`mod.rs`), the x87/SSE state (`fpu.rs`). Each was an array of 96 places, searched from the front.
//!
//! * A number has its place in one of [`HEADS`] lists. A place is made when none in its list is free, and is never given back to the heap: whoever
//!   looks may have it in hand. So there are as many as the most tasks there were at once, and about one
//!   more in each list.
//! * Only the running task's core asks for its number, with interrupts masked; the lists may grow on several cores at once.

use alloc::vec::Vec;
use core::sync::atomic::{AtomicPtr, AtomicU64, Ordering};

const HEADS: usize = 256;

pub struct Slot<T: 'static> {
    /// Whose it is; 0 = nobody's.
    key: AtomicU64,
    next: AtomicPtr<Slot<T>>,
    pub v: T,
}

impl<T> Slot<T> {
    pub fn is(&self, key: u64) -> bool {
        self.key.load(Ordering::Acquire) == key
    }

    pub fn free(&self) {
        self.key.store(0, Ordering::Release);
    }
}

pub struct Slots<T: 'static>([AtomicPtr<Slot<T>>; HEADS]);

fn at<T>(p: &AtomicPtr<Slot<T>>) -> Option<&'static Slot<T>> {
    // SAFETY: null, or a place that `take` leaked: it is never freed, and what changes in it is atomic or its owner's alone.
    unsafe { p.load(Ordering::Acquire).as_ref() }
}

impl<T> Slots<T> {
    pub const fn new() -> Self {
        Slots([const { AtomicPtr::new(core::ptr::null_mut()) }; HEADS])
    }

    /// Numbers are counted up, or are addresses of pages and a little more: both spread.
    fn head(&self, key: u64) -> &AtomicPtr<Slot<T>> {
        &self.0[((key ^ key >> 12).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 56) as usize]
    }

    fn list(&self, key: u64) -> impl Iterator<Item = &'static Slot<T>> {
        core::iter::successors(at(self.head(key)), |s| at(&s.next))
    }

    pub fn find(&self, key: u64) -> Option<&'static Slot<T>> {
        self.list(key).find(|s| key != 0 && s.is(key))
    }

    /// The place of `key`, or a free one that is its from now on, with what was in it last. `None`: there is none, and none is made here.
    pub fn have(&self, key: u64) -> Option<&'static Slot<T>> {
        self.find(key).or_else(|| self.list(key).find(|s| key != 0 && s.key.compare_exchange(0, key, Ordering::AcqRel, Ordering::Acquire).is_ok()))
    }

    /// The same; when there is none it is made, with `v` in it. `None`: the heap has nothing.
    pub fn take(&self, key: u64, v: T) -> Option<&'static Slot<T>> {
        if let Some(s) = self.have(key) {
            return Some(s);
        }
        let mut n: Vec<Slot<T>> = Vec::new();
        n.try_reserve_exact(1).ok()?;
        n.push(Slot { key: AtomicU64::new(key), next: AtomicPtr::new(core::ptr::null_mut()), v });
        let new: *mut Slot<T> = n.leak().first_mut()?;
        let mut end = self.head(key);
        while end.compare_exchange(core::ptr::null_mut(), new, Ordering::AcqRel, Ordering::Acquire).is_err() {
            end = &at(end)?.next; // never null here: it is only ever set once
        }
        self.find(key)
    }

    pub fn iter(&self) -> impl Iterator<Item = &'static Slot<T>> + '_ {
        self.0.iter().flat_map(|h| core::iter::successors(at(h), |s| at(&s.next)))
    }

    /// Places there are, and those in use.
    pub fn count(&self) -> (usize, usize) {
        self.iter().fold((0, 0), |(n, k), s| (n + 1, k + !s.is(0) as usize))
    }
}
