// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — driver
//!
//! LINUXMEM (LEDGER SR11121): a set of Linux programs, a bit for each: of records in the table (`table.rs`), or of address spaces (`holders.rs`).
//! It was one word, and with it there could be 64. It is as long as [`MOST`] says and is copied like a word; nothing is asked of the heap.

/// Programs at once, those included that have ended and still have their memory. What it costs: `holders.rs`.
pub const MOST: usize = 1024;
const WORDS: usize = MOST / 64;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Who([u64; WORDS]);

impl Who {
    pub const NONE: Who = Who([0; WORDS]);

    pub const fn one(k: usize) -> Who {
        let mut w = [0; WORDS];
        w[k / 64] = 1 << (k % 64);
        Who(w)
    }

    pub fn has(&self, k: usize) -> bool {
        k < MOST && self.0[k / 64] >> (k % 64) & 1 != 0
    }

    pub fn add(&mut self, k: usize) {
        self.0[k / 64] |= 1 << (k % 64);
    }

    pub fn is_empty(&self) -> bool {
        self.0.iter().all(|w| *w == 0)
    }

    /// Is everyone of it in `o`?
    pub fn within(&self, o: &Who) -> bool {
        self.0.iter().zip(&o.0).all(|(a, b)| a & !b == 0)
    }

    pub fn but(self, o: Who) -> Who {
        Who(core::array::from_fn(|i| self.0[i] & !o.0[i]))
    }

    /// The one it is, when it is one alone.
    pub fn only(&self) -> Option<usize> {
        let mut i = self.iter();
        i.next().filter(|_| i.next().is_none())
    }

    /// From the lowest up.
    pub fn iter(&self) -> impl Iterator<Item = usize> + '_ {
        self.0.iter().enumerate().flat_map(|(i, w)| {
            let mut w = *w;
            core::iter::from_fn(move || {
                let k = w.trailing_zeros() as usize;
                w &= w.wrapping_sub(1);
                (k < 64).then_some(i * 64 + k)
            })
        })
    }
}

impl core::ops::BitOr for Who {
    type Output = Who;
    fn bitor(self, o: Who) -> Who {
        Who(core::array::from_fn(|i| self.0[i] | o.0[i]))
    }
}

impl core::ops::BitAnd for Who {
    type Output = Who;
    fn bitand(self, o: Who) -> Who {
        Who(core::array::from_fn(|i| self.0[i] & o.0[i]))
    }
}

impl FromIterator<usize> for Who {
    fn from_iter<I: IntoIterator<Item = usize>>(it: I) -> Who {
        it.into_iter().fold(Who::NONE, |mut w, k| { w.add(k); w })
    }
}
