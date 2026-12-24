// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! LINALG-BLOCK (LEDGER SR1844): one envelope factor, several right sides at once.

use super::{EnvelopeFactor, SolveRefusal};
use alloc::vec::Vec;

/// The right sides [`EnvelopeFactor::solve_block`] takes at once.
pub const BLOCK: usize = 8;

impl EnvelopeFactor {
    /// LINALG-BLOCK (LEDGER SR1844): [`EnvelopeFactor::solve`] for [`BLOCK`] right sides at once, `b` one row an unknown, answered in place. Both
    /// halves walk the factor row by row, where `solve`'s second half goes down its columns and waits for memory at every value. The sums of
    /// that half are taken in another order, so an answer differs from `solve`'s by rounding; no residual is worked out. Allocates as much
    /// again as `b` holds.
    pub fn solve_block(&self, b: &mut [[f64; BLOCK]]) -> Result<(), SolveRefusal> {
        let n = self.n;
        if b.len() != n {
            return Err(SolveRefusal::Dimension { what: "right-hand side", expected: n, got: b.len() });
        }
        let mut y: Vec<[f64; BLOCK]> = self.perm.iter().map(|&p| b[p]).collect();
        let row = |i: usize| self.l[self.start[i]..self.start[i] + i - self.first[i] + 1].split_last();
        for i in 0..n {
            let Some((d, left)) = row(i) else { continue };
            let mut s = y[i];
            for (l, v) in left.iter().zip(&y[self.first[i]..i]) {
                for c in 0..BLOCK {
                    s[c] -= l * v[c];
                }
            }
            y[i] = s.map(|x| x / d);
        }
        for i in (0..n).rev() {
            let Some((d, left)) = row(i) else { continue };
            let s = y[i].map(|x| x / d);
            y[i] = s;
            for (l, v) in left.iter().zip(&mut y[self.first[i]..i]) {
                for c in 0..BLOCK {
                    v[c] -= l * s[c];
                }
            }
        }
        self.perm.iter().zip(y).for_each(|(&p, v)| b[p] = v);
        Ok(())
    }
}
