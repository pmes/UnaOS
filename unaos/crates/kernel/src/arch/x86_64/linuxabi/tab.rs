// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — driver
//!
//! LINUXMEM (LEDGER SR11131): a table in the order of its keys that can say no. `BTreeMap` asks the heap for its nodes and has no way to refuse: when the
//! heap has nothing the kernel stops. Here the caller is told, and its own caller gets an errno. It is one list: a look is a search by halves, and
//! who joins or goes moves the rest along, 16 bytes each, some microseconds at a thousand.

use alloc::vec::Vec;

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
