// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! The thumbnails a face has made, in MEMORY ONLY (nothing is written to disk: the scan must not change the volume it
//! measures): the [`Store`] of today, at most [`Cache::cap`] bytes of pictures. Keyed by a file's [`Identity`] and the
//! picture's [`Class`], so a file edited in place is a new key and gets a new picture; [`Store::forget`] drops a file the
//! scan no longer has. A refusal is kept too (it costs [`NOTHING_BYTES`]), so a file that has no picture is not read
//! again. The oldest goes first; the one pinned (the card's item) never goes.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use crate::Thumb;
use crate::store::{Class, Identity, Store};

/// What a kept answer with no picture costs against the cap (its key and its slot).
pub const NOTHING_BYTES: usize = 64;

type Key = (Identity, Class);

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
    pub fn len(&self) -> usize {
        self.map.len()
    }
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
    /// The one key never evicted (the card's item), or none.
    pub fn pin(&mut self, k: Option<Key>) {
        self.pinned = k;
    }
    /// The oldest go, never the pinned one, until `c` more bytes fit; false when they cannot.
    fn fit(&mut self, c: usize) -> bool {
        while self.used + c > self.cap {
            let old = self.map.iter().filter(|e| Some(e.0) != self.pinned.as_ref()).min_by_key(|e| (e.1).0).map(|e| *e.0);
            match old {
                Some(o) => self.drop_one(&o),
                None => return false,
            }
        }
        true
    }
    fn drop_one(&mut self, k: &Key) {
        if let Some((_, t)) = self.map.remove(k) {
            self.used -= cost(&t);
        }
    }
    fn drop_all(&mut self, gone: impl Fn(&Key) -> bool) {
        let gone: Vec<Key> = self.map.keys().filter(|k| gone(k)).copied().collect();
        gone.iter().for_each(|k| self.drop_one(k));
    }
}

impl Store for Cache {
    /// The answer kept, marked as just used.
    fn get(&mut self, id: &Identity, class: Class) -> Option<Thumb> {
        self.seq += 1;
        let e = self.map.get_mut(&(*id, class))?;
        e.0 = self.seq;
        Some(e.1.clone())
    }
    /// An older answer for the same file goes first (it changed), then the oldest until the cap holds. An answer larger
    /// than the cap by itself is not kept.
    fn put(&mut self, id: &Identity, class: Class, t: Thumb) {
        self.drop_all(|(o, c)| (o.volume, o.object, *c) == (id.volume, id.object, class));
        let c = cost(&t);
        if c > self.cap || !self.fit(c) {
            return;
        }
        self.seq += 1;
        self.used += c;
        self.map.insert((*id, class), (self.seq, t));
    }
    fn holds(&self, id: &Identity) -> bool {
        let least = Class { box_w: 0, box_h: 0, rule: 0 };
        self.map.range((*id, least)..).next().is_some_and(|e| e.0.0 == *id)
    }
    fn forget(&mut self, id: &Identity) {
        self.drop_all(|k| k.0 == *id);
    }
    /// Another cap (a face's room changed): the oldest go until it holds.
    fn set_cap(&mut self, cap: usize) {
        self.cap = cap;
        self.fit(0);
    }
    fn used(&self) -> (usize, usize) {
        (self.used, self.cap)
    }
}
