// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// HELDMERGE (SR10493): pairings made or removed before the store's file was read.

use holocron_core::held::{merge, rule, Gone, Rec, BTBOND, MAX_GONE};

#[derive(Clone, Copy, PartialEq, Debug)]
struct R(u8, [u8; 37]);
impl Rec for R {
    fn class(&self) -> u8 {
        self.0
    }
    fn key(&self) -> &[u8] {
        &self.1[2..8]
    }
    fn body(&self) -> &[u8] {
        &self.1
    }
    fn body_mut(&mut self) -> &mut [u8] {
        &mut self.1
    }
}

/// Pairing `k`, last used at `used`, with a link key of `mark`.
fn r(k: u8, used: u32, mark: u8) -> R {
    let mut b = [0u8; 37];
    b[2..8].fill(k);
    b[8..24].fill(mark);
    b[33..].copy_from_slice(&used.to_le_bytes());
    R(BTBOND, b)
}
fn keys(v: &[R]) -> Vec<u8> {
    v.iter().map(|r| r.1[2]).collect()
}
fn used(r: &R) -> u32 {
    u32::from_le_bytes(r.1[33..].try_into().unwrap())
}

#[test]
fn a_removed_pairing_stays_removed() {
    let mut g = Gone::new();
    g.add(BTBOND, &[2; 6]);
    g.add(BTBOND, &[9; 6]); // not in the file
    let m = merge(&[r(1, 5, 0), r(2, 6, 0)], &[], &g, 7, 8);
    assert_eq!((keys(&m.recs), m.removed, m.left), (vec![1], 1, 0));
    // another class with the same key bytes is another record
    let other = R(2, r(2, 0, 0).1);
    assert_eq!(merge(&[other], &[], &g, 7, 8).recs, [other]);
}

#[test]
fn removed_and_then_paired_again_is_the_new_pairing() {
    let mut g = Gone::new();
    g.add(BTBOND, &[2; 6]);
    let m = merge(&[r(2, 6, 0)], &[r(2, 0, 0xAA)], &g, 7, 8);
    assert_eq!((keys(&m.recs), m.recs[0].1[8], used(&m.recs[0])), (vec![2], 0xAA, 7));
}

#[test]
fn the_limit_is_four_newest_first() {
    let file = [r(1, 10, 0), r(2, 40, 0), r(3, 20, 0), r(4, 30, 0)];
    let m = merge(&file, &[r(8, 0, 1), r(9, 0, 1)], &Gone::new(), 41, 8);
    assert_eq!(keys(&m.recs), [8, 9, 2, 4]); // 1 and 3 were used longest ago
    assert_eq!((m.left, rule(BTBOND).limit), (2, 4));
    assert!(m.recs[..2].iter().all(|r| used(r) == 41), "the held ones are the newest, so the next eviction spares them");
    // a file of a build with a larger limit
    let six: Vec<R> = (1..=6).map(|k| r(k, k as u32, 0)).collect();
    assert_eq!(keys(&merge(&six, &[r(9, 0, 1)], &Gone::new(), 3, 8).recs), [9, 6, 5, 4]);
    assert_eq!(used(&merge(&six, &[r(9, 0, 1)], &Gone::new(), 3, 8).recs[0]), 6);
}

#[test]
fn too_many_removals_to_remember_take_nothing_of_the_file() {
    let mut g = Gone::new();
    (0..MAX_GONE as u8).for_each(|k| g.add(BTBOND, &[k + 20; 6]));
    assert!(!g.holds(BTBOND, &[1; 6]));
    g.add(BTBOND, &[20; 6]); // known already
    assert!(!g.holds(BTBOND, &[1; 6]));
    g.add(BTBOND, &[99; 6]);
    assert_eq!(merge(&[r(1, 5, 0)], &[r(8, 0, 1)], &g, 7, 8).recs.len(), 1);
}
