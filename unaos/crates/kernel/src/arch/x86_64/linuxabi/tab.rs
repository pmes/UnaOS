// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — driver
//!
//! LINUXMEM (LEDGER SR11131): a table in the order of its keys that can say no. `BTreeMap` asks the heap for its nodes and has no way to refuse: when the
//! heap has nothing the kernel stops. Here the caller is told, and its own caller gets an errno. It is one list: a look is a search by halves, and
//! who joins or goes moves the rest along, 16 bytes each, some microseconds at a thousand.

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

/// A copy of `v`; `None`: the heap has nothing. A `T` asks for nothing when it is copied: a number, an `Arc`.
#[must_use]
pub fn copied<T: Clone>(v: &[T]) -> Option<Vec<T>> {
    let mut c = Vec::new();
    c.try_reserve_exact(v.len()).ok()?;
    c.extend_from_slice(v);
    Some(c)
}

/// The same of a text.
#[must_use]
pub fn copied_str(s: &str) -> Option<String> {
    let mut c = String::new();
    c.try_reserve_exact(s.len()).ok()?;
    c.push_str(s);
    Some(c)
}

/// A place for a `T` that is to come: taken while a caller can still be refused. An `Arc` that is refused drops what was to go in.
pub struct Place<T>(Arc<core::mem::MaybeUninit<T>>);

impl<T> Place<T> {
    pub fn take() -> Option<Self> {
        Arc::try_new_uninit().ok().map(Place)
    }

    pub fn fill(mut self, v: T) -> Arc<T> {
        Arc::get_mut(&mut self.0).expect("a place has one owner").write(v);
        // SAFETY: written in the line before.
        unsafe { self.0.assume_init() }
    }
}

pub struct Tab<K, V>(Vec<(K, V)>);

impl<K: Ord + Copy, V> Tab<K, V> {
    pub const fn new() -> Self {
        Tab(Vec::new())
    }

    fn at(&self, k: K) -> Result<usize, usize> {
        self.0.binary_search_by(|e| e.0.cmp(&k))
    }

    /// Is there room for one more? Then the next [`put`](Self::put) is not refused.
    pub fn room(&mut self) -> bool {
        self.0.try_reserve(1).is_ok()
    }

    /// `v` is what `k` has from now on. `false`: the heap has nothing, and the table is as it was.
    #[must_use]
    pub fn put(&mut self, k: K, v: V) -> bool {
        match self.at(k) {
            Ok(i) => self.0[i].1 = v,
            Err(i) => {
                if !self.room() {
                    return false;
                }
                self.0.insert(i, (k, v));
            }
        }
        true
    }

    pub fn get(&self, k: K) -> Option<&V> {
        self.at(k).ok().map(|i| &self.0[i].1)
    }

    pub fn get_mut(&mut self, k: K) -> Option<&mut V> {
        self.at(k).ok().map(|i| &mut self.0[i].1)
    }

    pub fn remove(&mut self, k: K) -> Option<V> {
        self.at(k).ok().map(|i| self.0.remove(i).1)
    }

    /// Those from `lo` on, in order.
    pub fn from(&self, lo: K) -> impl Iterator<Item = (K, &V)> {
        self.0[self.at(lo).unwrap_or_else(|i| i)..].iter().map(|(k, v)| (*k, v))
    }

    /// Those of `[lo, hi)`, in order.
    pub fn range(&self, lo: K, hi: K) -> impl Iterator<Item = (K, &V)> {
        self.from(lo).take_while(move |(k, _)| *k < hi)
    }

    pub fn values(&self) -> impl Iterator<Item = &V> {
        self.0.iter().map(|(_, v)| v)
    }

    pub fn values_mut(&mut self) -> impl Iterator<Item = &mut V> {
        self.0.iter_mut().map(|(_, v)| v)
    }

    pub fn retain(&mut self, mut f: impl FnMut(K) -> bool) {
        self.0.retain(|(k, _)| f(*k));
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn clear(&mut self) {
        self.0 = Vec::new();
    }
}

/// A mark that one task has at a time, only ever tried for, and that no dead task keeps (SR11159). It does not matter how the task died, or whether the
/// kernel's list of locks knew of it: who has the mark is kept (`diskwait::kept`) from before it until after it, so it has a slot in the table of
/// who waits, and one that has none any more is dead (`sync::release_task` gives the slot back first of all).
pub struct Sole(AtomicU64);

/// It is the caller's until this is dropped.
pub struct Has<'a>(&'a AtomicU64, u64);

impl Sole {
    /// The low bits are the task's number, the rest counts the takings: a mark given back and taken again is another. All ones = the kernel before
    /// there were tasks.
    const TASK: u64 = (1 << 40) - 1;

    pub const fn new() -> Self {
        Sole(AtomicU64::new(0))
    }

    pub fn take(&self) -> Option<Has<'_>> {
        static TAKEN: AtomicU64 = AtomicU64::new(1 << 40);
        let has = self.0.load(Ordering::SeqCst);
        if has != 0 && (has & Self::TASK == Self::TASK || crate::drivers::parktab::of(has & Self::TASK).is_some()) {
            return None;
        }
        let me = TAKEN.fetch_add(Self::TASK + 1, Ordering::Relaxed) & !Self::TASK | crate::arch::sched::current_id().map_or(Self::TASK, |t| t & Self::TASK);
        self.0.compare_exchange(has, me, Ordering::SeqCst, Ordering::SeqCst).ok()?;
        Some(Has(&self.0, me))
    }
}

impl Drop for Has<'_> {
    fn drop(&mut self) {
        let _ = self.0.compare_exchange(self.1, 0, Ordering::SeqCst, Ordering::SeqCst);
    }
}
