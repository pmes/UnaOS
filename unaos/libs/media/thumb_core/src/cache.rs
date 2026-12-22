// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! The thumbnails a face has made, in MEMORY ONLY (nothing is written to disk: the scan must not change the volume it
//! measures), at most [`Cache::cap`] bytes of pictures. Keyed by path, length, modification time and the volume's change
//! number, so a file edited in place is a new key and gets a new picture; [`Cache::forget`] drops a path the scan no longer has. A refusal is kept
//! too (it costs [`NOTHING_BYTES`]), so a file that has no picture is not read again. The oldest goes first; the one
//! pinned (the card's item) never goes.

use alloc::collections::BTreeMap;
use alloc::string::String;

use crate::Thumb;

/// What a kept answer with no picture costs against the cap (its key and its slot).
pub const NOTHING_BYTES: usize = 64;

/// A file as the face last saw it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Key {
    pub path: String,
    pub len: u64,
    pub mtime_ns: i128,
    /// THUMB-CACHE (LEDGER SR1611): a number the volume moves on every write and a program cannot set back (a host's
    /// ctime; UnaFS's own once its version API stands). Length and modification time alone called a file rewritten to
    /// the same length with its old date restored the same picture.
    pub change: i128,
}

/// The cache.
pub struct Cache {
    cap: usize,
    used: usize,
    seq: u64,
    map: BTreeMap<Key, (u64, Thumb)>,
    pinned: Option<Key>,
}

fn cost(t: &Thumb) -> usize {
    t.bytes().max(NOTHING_BYTES)
}

impl Cache {
    pub fn new(cap: usize) -> Cache {
        Cache { cap, used: 0, seq: 0, map: BTreeMap::new(), pinned: None }
    }
    /// The cap, in bytes.
    pub fn cap(&self) -> usize {
        self.cap
    }
    /// Another cap (a face's room changed): the oldest go until it holds.
    pub fn set_cap(&mut self, cap: usize) {
        self.cap = cap;
        self.fit(0);
    }
    /// The bytes held.
    pub fn used(&self) -> usize {
        self.used
    }
    pub fn len(&self) -> usize {
        self.map.len()
    }
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
    /// The answer kept for `k` (the same path, length and time), marked as just used.
    pub fn get(&mut self, k: &Key) -> Option<&Thumb> {
        self.seq += 1;
        let s = self.seq;
        self.map.get_mut(k).map(|e| {
            e.0 = s;
            &e.1
        })
    }
    /// The one key never evicted (the card's item), or none.
    pub fn pin(&mut self, k: Option<Key>) {
        self.pinned = k;
    }
    /// Keep `t` for `k`: an older answer for the same path goes first (its file changed), then the oldest until the
    /// cap holds. An answer larger than the cap by itself is not kept.
    pub fn put(&mut self, k: Key, t: Thumb) {
        self.forget(&k.path);
        let c = cost(&t);
        if c > self.cap {
            return;
        }
        if !self.fit(c) {
            return;
        }
        self.seq += 1;
        self.used += c;
        self.map.insert(k, (self.seq, t));
    }
    /// The oldest go, never the pinned one, until `c` more bytes fit; false when they cannot.
    fn fit(&mut self, c: usize) -> bool {
        while self.used + c > self.cap {
            let old = self.map.iter().filter(|e| Some(e.0) != self.pinned.as_ref()).min_by_key(|e| (e.1).0).map(|e| e.0.clone());
            match old {
                Some(o) => {
                    if let Some((_, t)) = self.map.remove(&o) {
                        self.used -= cost(&t);
                    }
                }
                None => return false,
            }
        }
        true
    }
    /// Drop every answer for `path` (the scan no longer has it, or it changed).
    pub fn forget(&mut self, path: &str) {
        let gone: alloc::vec::Vec<Key> = self.map.keys().filter(|k| k.path == path).cloned().collect();
        for k in gone {
            if let Some((_, t)) = self.map.remove(&k) {
                self.used -= cost(&t);
            }
        }
    }
    /// Keep only the paths `keep` answers true for (a rescan's walk).
    pub fn retain(&mut self, mut keep: impl FnMut(&str) -> bool) {
        let gone: alloc::vec::Vec<Key> = self.map.keys().filter(|k| !keep(&k.path)).cloned().collect();
        for k in gone {
            if let Some((_, t)) = self.map.remove(&k) {
                self.used -= cost(&t);
            }
        }
    }
}
