// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FONTSIZE (LEDGER SR10610): what is remembered of a face that went over a budget, so a hostile font pays once and not at every
//! redraw. A glyph or a text that went over is a STRIKE and is not tried again; a face with [`STRIKES`] of them is not trusted for
//! as long as the engine lives, and every later question about it is answered without a look at the font. The budgets are at
//! least four times the largest need known of a real font, so a sound face has no strikes.
//!
//! A face can also stay inside every budget and make bitmaps so large, or so dear, that the cache cannot keep them: each redraw
//! would make them again. Only what no real glyph comes near counts ([`dear`], [`VAST_EM2`]), only when it is made AGAIN, and
//! glyphs drawn from the cache pay it back.

use alloc::vec::Vec;
use core::cell::{Cell, RefCell};

/// Times a face may go over a budget before it is not trusted.
pub const STRIKES: usize = 8;
/// Steps a face may spend on making dear things again: about a quarter of a second with software float.
const DEBT: u64 = 1 << 28;
/// What a glyph drawn from the cache pays back of them.
const HIT: u64 = 100_000;
/// The largest box a real glyph is known to have is some 11 square ems of the size asked for; past this, and the pixels of a small
/// one's margins, it is vast.
pub(crate) const VAST_EM2: f32 = 16.0;
pub(crate) const VAST_MARGIN: f32 = 1024.0;
/// Words of the set of dear things made, one bit each.
const SEEN: usize = 64;

/// One face's record. Shared by reference: asking is not changing the engine.
#[derive(Default)]
pub struct Trust {
    /// What went over, by [`key`]: at most [`STRIKES`].
    over: RefCell<Vec<u64>>,
    broken: Cell<bool>,
    debt: Cell<u64>,
    /// All it has been charged.
    pub(crate) paid: Cell<u64>,
    seen: RefCell<Vec<u64>>,
}

impl Trust {
    #[inline]
    pub fn trusted(&self) -> bool {
        !self.broken.get()
    }
    /// Went over before.
    #[inline]
    pub fn knows(&self, key: u64) -> bool {
        self.over.borrow().contains(&key)
    }
    pub fn strikes(&self) -> usize {
        self.over.borrow().len()
    }
    /// `key` went over a budget.
    pub fn strike(&self, key: u64) {
        let mut o = self.over.borrow_mut();
        if !o.contains(&key) && o.len() < STRIKES {
            o.push(key);
        }
        if o.len() >= STRIKES {
            self.broken.set(true);
        }
    }
    pub(crate) fn pay(&self, steps: u64) {
        self.paid.set(self.paid.get().saturating_add(steps));
    }
    /// Something dear was made for `steps`: free the first time.
    pub(crate) fn made(&self, key: u64, steps: u64) {
        let mut s = self.seen.borrow_mut();
        if s.is_empty() {
            s.resize(SEEN, 0);
        }
        let (w, b) = (&mut s[(key >> 6) as usize % SEEN], 1u64 << (key & 63));
        if *w & b != 0 {
            self.debt.set(self.debt.get().saturating_add(steps));
            if self.debt.get() > DEBT {
                self.broken.set(true);
            }
        }
        *w |= b;
    }
    #[inline]
    pub(crate) fn hit(&self) {
        if self.debt.get() != 0 {
            self.debt.set(self.debt.get().saturating_sub(HIT));
        }
    }
}

/// A quarter of the budget is the most a real font is known to need: more than that is dear.
pub(crate) fn dear(paid: u64, had: u64) -> bool {
    paid > had / 4
}

/// The name a thing is remembered by: FNV-1a over what it is asked with, mixed so its low bits are as good as its high ones.
pub fn key(parts: &[u64], text: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for b in parts.iter().flat_map(|p| p.to_le_bytes()).chain(text.iter().copied()) {
        h = (h ^ b as u64).wrapping_mul(0x100_0000_01b3);
    }
    h ^ h >> 32
}
