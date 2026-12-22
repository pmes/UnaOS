// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! Stepping over the AC codes of a block whose reduced IDCT reads its DC alone (THUMB-FIRST-SCREEN SR1616, THUMB-DC-ONLY
//! LEDGER SR1646): the bits and the refusals of the full decode, no value read.

use super::{Bits, Huffman, LOOKUP_BITS};
use crate::Error;

/// A step that places a coefficient.
const COEF: u32 = 1 << 5;
/// What AC code `rs` (run, size) advances by, in a [`Huffman::steps`] entry without its bits: 16 for sixteen zeros, 128 (past any block)
/// for the block's end, else the run and its coefficient.
fn step(rs: u32) -> u32 {
    match (rs >> 4, rs & 15) {
        (15, 0) => 16 << 8,
        (_, 0) => 128 << 8,
        (r, _) => (r + 1) << 8 | COEF,
    }
}

impl Huffman {
    /// THUMB-FIRST-SCREEN (SR1616): for each lookup prefix the whole step its AC code makes, no value read: bits 0..5
    /// the code's and its value's bits together, [`COEF`], bits 8.. the advance; 0 when the code is longer.
    pub(super) fn steps(&self, out: &mut [u16]) {
        for (o, &(l, rs)) in out.iter_mut().zip(&self.fast) {
            *o = if l == 0 { 0 } else { (step(rs as u32) | (l as u32 + (rs as u32 & 15))) as u16 };
        }
    }
}

/// The bits a many-code step looks at.
pub(super) const RUN_BITS: u32 = 12;

/// THUMB-DC-ONLY (LEDGER SR1646): from [`Huffman::steps`], for each prefix every whole step it holds taken as one: bits
/// 0..5 all their bits, [`COEF`] when the last ends the block, bits 8.. the places they advance; 0 when none is whole.
pub(super) fn runs(steps: &[u16], out: &mut [u16]) {
    for (i, o) in out.iter_mut().enumerate() {
        let (mut used, mut adv, mut end) = (0u32, 0u32, 0u32);
        while end == 0 {
            let e = steps[((i << used) & ((1 << RUN_BITS) - 1)) >> (RUN_BITS - LOOKUP_BITS)] as u32;
            if e == 0 || used + (e & 31) > RUN_BITS {
                break;
            }
            used += e & 31;
            if e >> 8 == 128 {
                end = COEF;
            } else {
                adv += e >> 8;
            }
        }
        *o = if adv > 63 { 0 } else { (adv << 8 | end | used) as u16 };
    }
}

impl Bits<'_> {
    /// THUMB-FIRST-SCREEN (SR1616): step over a sequential block's AC codes (F.2.2.2) keeping none: exactly the bits,
    /// the refusals of [`block`]'s loop, one table step a code ([`Huffman::steps`]), or several where none of them can
    /// pass the block's last place ([`runs`], SR1646). For a block whose reduced IDCT reads its DC alone.
    #[inline(always)]
    pub(super) fn skip_ac(&mut self, h: &Huffman, steps: &[u16; 1 << LOOKUP_BITS], runs: &[u16; 1 << RUN_BITS]) -> Result<(), Error> {
        let (mut k, mut e) = (1u32, 0u32);
        while k < 64 {
            if self.n < 16 {
                self.fill();
            }
            let m = runs[(self.buf >> (64 - RUN_BITS)) as usize] as u32;
            if m != 0 && k + (m >> 8) < 64 {
                self.buf <<= m & 31;
                self.n -= m & 31;
                if m & COEF != 0 {
                    return Ok(());
                }
                k += m >> 8;
                continue;
            }
            e = steps[(self.buf >> (64 - LOOKUP_BITS)) as usize] as u32;
            let mut bits = e & 31;
            if e == 0 || bits > self.n {
                // A code longer than the table's index, or its value past the bits in hand: the code, then its value.
                let rs = self.decode(h)? as u32;
                bits = rs & 15;
                e = step(rs);
                if self.n < bits {
                    self.fill();
                }
            }
            self.buf <<= bits;
            self.n -= bits;
            k += e >> 8;
        }
        // A coefficient placed past 63 is refused; a run of sixteen zeros or the block's end may pass it.
        if k > 64 && e & COEF != 0 { Err(Error::Malformed("AC run past 63")) } else { Ok(()) }
    }
}
