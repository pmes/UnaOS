// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CODECSIZE (LEDGER SR10630): damaged films for the four decoder cores (used by each through `#[path]`). A run of a
//! fixture's packets is changed by a fixed seed, so round `n` is the same bytes on every machine, and is decoded in the
//! child process of demux_core's `sizes_kit`: a panic, an abort, a hang or a byte past the ceiling is a red line that names
//! the round. `UNAOS_MUTATE_SECS` makes the box longer, `UNAOS_MUTATE_FROM` starts at a later round.

#![allow(dead_code)]

use std::time::{Duration, Instant};

pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    pub fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) as usize % n.max(1)
    }
}

/// One to six edits of one packet, half of them in its first 48 bytes (where the headers are).
fn damage(r: &mut Rng, p: &mut Vec<u8>) {
    for _ in 0..1 + r.below(6) {
        if p.is_empty() {
            return;
        }
        let head = r.below(2) == 0;
        let at = r.below(if head { p.len().min(48) } else { p.len() });
        match r.below(16) {
            0..8 => p[at] ^= 1 << r.below(8),
            8..11 => p[at] = r.below(256) as u8,
            11 => p[at] = 0,
            12 => p[at] = 0xFF,
            13 => p.truncate(at),
            14 => {
                p.remove(at);
            }
            _ => p.insert(at, r.below(256) as u8),
        }
    }
}

/// The packets of round `n`: up to `run` in a row from a packet of `starts`, one or two of them damaged, now and then one
/// dropped or given twice.
pub fn round(n: u64, packets: &[Vec<u8>], starts: &[usize], run: usize) -> Vec<Vec<u8>> {
    let mut r = Rng::new(n + 1);
    let from = starts[r.below(starts.len())];
    let mut v: Vec<Vec<u8>> = packets[from..].iter().take(1 + r.below(run)).cloned().collect();
    for _ in 0..1 + r.below(2) {
        let i = r.below(v.len());
        damage(&mut r, &mut v[i]);
    }
    if v.len() > 2 && r.below(8) == 0 {
        let i = r.below(v.len());
        if r.below(2) == 0 {
            v.remove(i);
        } else {
            v.insert(i, v[i].clone());
        }
    }
    v
}

/// Rounds of `one` until the box of `secs` is full; at least one is run, and the count is printed.
pub fn rounds(secs: u64, mut one: impl FnMut(u64)) {
    let var = |k: &str| std::env::var(k).ok().and_then(|v| v.parse::<u64>().ok());
    let secs = var("UNAOS_MUTATE_SECS").unwrap_or(secs);
    let first = var("UNAOS_MUTATE_FROM").unwrap_or(0);
    let (t, mut n) = (Instant::now(), first);
    struct Say(u64);
    impl Drop for Say {
        fn drop(&mut self) {
            if std::thread::panicking() {
                eprintln!("MUTATE round {} ended it", self.0);
            }
        }
    }
    while n == first || t.elapsed() < Duration::from_secs(secs) {
        let say = Say(n);
        let t1 = Instant::now();
        one(n);
        if t1.elapsed() > Duration::from_secs(5) {
            eprintln!("MUTATE round {n} took {} ms", t1.elapsed().as_millis());
        }
        drop(say);
        n += 1;
    }
    eprintln!("MUTATE rounds={}", n - first);
}

/// The box's own time for [`rounds`]'s caller: the seconds and as much again for the child to end.
pub fn wall(secs: u64) -> u64 {
    std::env::var("UNAOS_MUTATE_SECS").ok().and_then(|v| v.parse::<u64>().ok()).unwrap_or(secs) + 30
}
