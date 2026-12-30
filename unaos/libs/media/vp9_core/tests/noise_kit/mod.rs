// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CODECSIZE (LEDGER SR10633): VP9 films of noise under frame headers that are in order: both depths' profiles, sizes that
//! change so references are scaled, segments, tiles, every filter. Film `n` is the same bytes on every machine.

use crate::mutate_kit::Rng;

#[derive(Default)]
struct Bits(Vec<u8>, usize);
impl Bits {
    fn u(&mut self, n: u32, v: usize) {
        for i in (0..n).rev() {
            if self.1 % 8 == 0 {
                self.0.push(0);
            }
            *self.0.last_mut().unwrap() |= ((v >> i & 1) as u8) << (7 - self.1 % 8);
            self.1 += 1;
        }
    }
}

/// One frame of noise; its size is drawn near the film's own, so that most references fit the ratios.
fn frame(r: &mut Rng, kind: usize, two: bool, size: (usize, usize)) -> Vec<u8> {
    let mut b = Bits::default();
    let resilient = r.below(4) == 0;
    b.u(2, 2);
    b.u(2, two as usize); // the profile's low bit, then its high one
    b.u(1, 0);
    b.u(1, (kind != 0) as usize);
    b.u(1, (kind != 2) as usize); // an intra-only frame is not shown
    b.u(1, resilient as usize);
    if kind == 2 {
        b.u(1, 1);
    }
    if kind != 0 && !resilient {
        b.u(2, r.below(4));
    }
    if kind != 1 {
        b.u(24, 0x49_83_42);
        if two {
            b.u(1, 0);
        }
        if two || kind == 0 {
            b.u(4, 0b0010);
        }
    }
    let (w, h) = (r.below(size.0) + size.0 * 3 / 4, r.below(size.1) + size.1 * 3 / 4);
    if kind != 0 {
        b.u(8, r.below(256));
    }
    if kind == 1 {
        for _ in 0..3 {
            b.u(3, r.below(8));
            b.u(1, r.below(2));
        }
        b.u(3, 0);
    }
    b.u(16, w);
    b.u(16, h);
    b.u(1, 0);
    if kind == 1 {
        b.u(1, r.below(2));
        let one = r.below(2);
        b.u(1, one);
        if one == 0 {
            b.u(2, r.below(4));
        }
    }
    if !resilient {
        b.u(2, r.below(4));
    }
    b.u(2, r.below(4));
    b.u(9, r.below(512)); // the loop filter
    b.u(1, 0);
    b.u(8, if r.below(6) == 0 { 0 } else { r.below(256) });
    b.u(3, 0);
    let seg = r.below(3) == 0;
    b.u(1, seg as usize);
    if seg {
        let map = r.below(3) != 0;
        b.u(1, map as usize);
        if map {
            for _ in 0..7 {
                b.u(1, 1);
                b.u(8, r.below(256));
            }
            let t = r.below(2);
            b.u(1, t);
            if t == 1 {
                for _ in 0..3 {
                    b.u(1, 1);
                    b.u(8, r.below(256));
                }
            }
        }
        b.u(1, 1);
        b.u(1, r.below(2));
        for _ in 0..8 {
            for (bits, sign) in [(8, 1), (6, 1), (2, 0), (0, 0)] {
                let on = r.below(5) == 0;
                b.u(1, on as usize);
                if on {
                    b.u(bits, r.below(1 << bits));
                    b.u(sign, r.below(2));
                }
            }
        }
    }
    let cols = (w + 8) / 8;
    if cols.div_ceil(8) >= 8 {
        b.u(1, 0);
    }
    let rows = r.below(3);
    if rows == 0 {
        b.u(1, 0);
    } else {
        b.u(2, 1 + rows);
    }
    let head = 100 + r.below(400);
    b.u(16, head);
    let noise = |r: &mut Rng, n: usize, zeros: usize| -> Vec<u8> {
        // Zeros keep the probabilities; a first byte under 128 is the marker.
        (0..n).map(|i| if i < zeros { 0 } else { r.below(256) as u8 & if i == 0 { 127 } else { 255 } }).collect()
    };
    let quiet = if r.below(2) == 0 { head } else { r.below(60) };
    let mut v = b.0;
    v.extend(noise(r, head, quiet));
    let tiles = [1, 2, 4][rows];
    for t in 0..tiles {
        let n = 200 + r.below(3000);
        if t + 1 < tiles {
            v.extend((n as u32).to_be_bytes());
        }
        v.extend(noise(r, n, 0));
    }
    v
}

pub fn noise(n: u64) -> Vec<Vec<u8>> {
    let mut r = Rng::new(n ^ 0x99);
    let (two, size) = (r.below(3) == 0, (r.below(180) + 1, r.below(120) + 1));
    (0..1 + r.below(8)).map(|i| {
        let kind = if i == 0 { 0 } else { [1, 1, 1, 1, 2, 0][r.below(6)] };
        frame(&mut r, kind, two, size)
    }).collect()
}
