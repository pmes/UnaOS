// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! HELDMERGE (SR10493): classed records made or removed in memory before the store's file was read, laid over the file's.
//! What was removed stays removed; what was made in memory is newer than anything in the file; each class keeps its limit,
//! newest first.

use alloc::vec::Vec;

/// The Bluetooth pairings' class.
pub const BTBOND: u8 = 0x01;

/// How many records a class keeps, and where in its body the last use (LE `u32`, the store's write counter) sits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rule {
    /// The most records of this class.
    pub limit: usize,
    /// The offset of the last use.
    pub used_at: Option<usize>,
}

/// The rule of `class`. A class with none is bounded by the table alone.
pub const fn rule(class: u8) -> Rule {
    match class {
        BTBOND => Rule { limit: 4, used_at: Some(33) },
        _ => Rule { limit: usize::MAX, used_at: None },
    }
}

/// A record as the merge reads it.
pub trait Rec: Copy {
    /// Its class.
    fn class(&self) -> u8;
    /// Its key inside the body.
    fn key(&self) -> &[u8];
    /// The whole body.
    fn body(&self) -> &[u8];
    /// The body, to stamp the last use.
    fn body_mut(&mut self) -> &mut [u8];
}

fn used<R: Rec>(r: &R) -> u32 {
    let at = rule(r.class()).used_at.unwrap_or(usize::MAX);
    at.checked_add(4).and_then(|end| r.body().get(at..end)).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// The most removals remembered before the file is read.
pub const MAX_GONE: usize = 16;
/// The longest key remembered.
const MAX_KEY: usize = 16;

/// Keys removed before the file was read. No allocation: a removal happens under a driver's lock.
pub struct Gone {
    keys: [(u8, u8, [u8; MAX_KEY]); MAX_GONE],
    n: usize,
    all: bool,
}

impl Default for Gone {
    fn default() -> Self {
        Self::new()
    }
}

impl Gone {
    /// Nothing removed.
    pub const fn new() -> Self {
        Gone { keys: [(0, 0, [0; MAX_KEY]); MAX_GONE], n: 0, all: false }
    }
    fn at(&self, class: u8, key: &[u8]) -> Option<usize> {
        (0..self.n).find(|&i| self.keys[i].0 == class && self.keys[i].2.get(..self.keys[i].1 as usize) == Some(key))
    }
    /// `key` was removed. Past [`MAX_GONE`] different keys nothing of the file is taken: a removed record never comes back.
    pub fn add(&mut self, class: u8, key: &[u8]) {
        if self.at(class, key).is_some() {
            return;
        }
        if self.n == MAX_GONE || key.len() > MAX_KEY {
            self.all = true;
            return;
        }
        let mut k = [0; MAX_KEY];
        k[..key.len()].copy_from_slice(key);
        self.keys[self.n] = (class, key.len() as u8, k);
        self.n += 1;
    }
    /// Everything was removed.
    pub fn add_all(&mut self) {
        self.all = true;
    }
    /// Is `key` one of them?
    pub fn holds(&self, class: u8, key: &[u8]) -> bool {
        self.all || self.at(class, key).is_some()
    }
}

/// What [`merge`] answers.
pub struct Merged<R> {
    /// The table to keep, newest first inside a class.
    pub recs: Vec<R>,
    /// Records of the file that were removed before it was read.
    pub removed: usize,
    /// Records left out because their class or the table is full.
    pub left: usize,
}

/// `held` over `file`, at most `cap` records. `seq` is the file's write counter: the held records are stamped with it (or
/// with the file's highest last use), so the next eviction takes an older one.
pub fn merge<R: Rec>(file: &[R], held: &[R], gone: &Gone, seq: u32, cap: usize) -> Merged<R> {
    let stamp = file.iter().map(used).fold(seq, u32::max);
    let mut m: Merged<R> = Merged { recs: Vec::with_capacity(cap), removed: 0, left: 0 };
    let mut old: Vec<R> = Vec::with_capacity(file.len());
    for r in file {
        if held.iter().any(|h| h.class() == r.class() && h.key() == r.key()) {
            continue;
        }
        if gone.holds(r.class(), r.key()) {
            m.removed += 1;
        } else {
            old.push(*r);
        }
    }
    old.sort_by_key(|r| core::cmp::Reverse(used(r)));
    for (i, r) in held.iter().chain(old.iter()).enumerate() {
        let of_class = m.recs.iter().filter(|x| x.class() == r.class()).count();
        if m.recs.len() >= cap || of_class >= rule(r.class()).limit {
            m.left += 1;
            continue;
        }
        let mut r = *r;
        if i < held.len() {
            if let Some(b) = rule(r.class()).used_at.and_then(|at| r.body_mut().get_mut(at..at + 4)) {
                b.copy_from_slice(&stamp.to_le_bytes());
            }
        }
        m.recs.push(r);
    }
    old.iter_mut().for_each(|r| r.body_mut().fill(0)); // they hold keys
    m
}
