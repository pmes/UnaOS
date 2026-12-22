// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! A picture's own Huffman table from its symbols' counts: T.81 Annex K.2 (Figures K.1-K.4), then Annex C's codes.

use alloc::vec::Vec;

/// Counts by symbol; the last is K.2's reserved one, which keeps the all-ones code out of the table.
pub(crate) type Freq = [u32; 257];

pub(crate) struct Table {
    /// BITS: how many codes of each length 1..=16.
    pub bits: [u8; 16],
    /// HUFFVAL: the symbols in order of code length.
    pub values: Vec<u8>,
    /// (code, length) by symbol; length 0 for a symbol the picture never uses.
    pub codes: [(u16, u8); 256],
}

pub(crate) fn optimal(mut freq: Freq) -> Table {
    freq[256] = 1;
    // Figure K.1: the two least frequent trees join until one is left.
    let mut size = [0usize; 257];
    let mut next = [usize::MAX; 257];
    loop {
        // The least non-zero count; of equal ones the larger symbol (K.2's rule, which keeps 256 the longest code).
        let least = |not: usize| (0..257).rev().filter(|&i| i != not && freq[i] > 0).min_by_key(|&i| freq[i]);
        let Some(a) = least(usize::MAX) else { break };
        let Some(b) = least(a) else { break };
        freq[a] += freq[b];
        freq[b] = 0;
        let mut i = a;
        loop {
            size[i] += 1;
            if next[i] == usize::MAX {
                break;
            }
            i = next[i];
        }
        next[i] = b;
        let mut i = b;
        loop {
            size[i] += 1;
            if next[i] == usize::MAX {
                break;
            }
            i = next[i];
        }
    }
    // Figure K.2: how many codes of each length (257 symbols can never need more than 256 bits).
    let mut bits = [0u32; 258];
    for &s in size.iter().filter(|&&s| s > 0) {
        bits[s] += 1;
    }
    // Figure K.3: no code longer than 16.
    for i in (17..258).rev() {
        while bits[i] > 0 {
            let mut j = i - 2;
            while bits[j] == 0 {
                j -= 1;
            }
            bits[i] -= 2;
            bits[i - 1] += 1;
            bits[j + 1] += 2;
            bits[j] -= 1;
        }
    }
    // The reserved symbol's code, the longest, goes.
    if let Some(i) = (1..=16).rev().find(|&i| bits[i] > 0) {
        bits[i] -= 1;
    }
    // Figure K.4: the symbols by the length the tree gave them, then by value.
    let mut values: Vec<u8> = (0..=255u8).filter(|&s| size[s as usize] > 0).collect();
    values.sort_by_key(|&s| size[s as usize]);
    // Annex C: codes in order.
    let mut codes = [(0u16, 0u8); 256];
    let (mut code, mut k) = (0u32, 0);
    for len in 1..=16u8 {
        for _ in 0..bits[len as usize] {
            codes[values[k] as usize] = (code as u16, len);
            code += 1;
            k += 1;
        }
        code <<= 1;
    }
    Table { bits: core::array::from_fn(|i| bits[i + 1] as u8), values, codes }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fibonacci counts ask for codes far past 16 bits: Figure K.3 brings every one within, the lengths still make a
    /// whole prefix code with the all-ones code left out, and no symbol is lost.
    #[test]
    fn jpegwrite_codes_never_pass_sixteen_bits() {
        let mut f: Freq = [0; 257];
        let (mut a, mut b) = (1u32, 1u32);
        for s in f.iter_mut().take(40) {
            *s = a;
            (a, b) = (b, a + b);
        }
        for freq in [f, { let mut one = [0; 257]; one[7] = 3; one }, [1; 257]] {
            let t = optimal(freq);
            let used = freq[..256].iter().filter(|&&n| n > 0).count();
            assert_eq!(t.values.len(), used);
            assert_eq!(t.bits.iter().map(|&n| n as usize).sum::<usize>(), used);
            let room: u32 = t.bits.iter().enumerate().map(|(i, &n)| (n as u32) << (15 - i)).sum();
            assert!(room < 1 << 16, "the all-ones code is in use");
            for s in (0..256).filter(|&s| freq[s] > 0) {
                let (code, len) = t.codes[s];
                assert!((1..=16).contains(&len) && (code as u32) < (1 << len) - 1, "symbol {s}: {code:b} of {len}");
            }
        }
    }
}
