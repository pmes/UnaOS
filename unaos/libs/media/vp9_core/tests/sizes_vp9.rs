// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SIZEREAD (LEDGER SR2072), cured by CODECSIZE (SR10633): a VP9 frame's stated size against the bytes it holds. The runner
//! is demux_core's `sizes_kit`; the ceiling is the kernel's whole heap on x86, 256 MiB.

#[path = "../../demux_core/tests/sizes_kit/mod.rs"]
mod sizes_kit;
use sizes_kit::within;
use vp9_core::Budget;
use vp9_core::{Decoder, Error};

#[global_allocator]
static A: sizes_kit::Capped = sizes_kit::Capped;

#[derive(Default)]
struct Bits(Vec<u8>, usize);
impl Bits {
    fn u(&mut self, n: u32, v: u32) -> &mut Bits {
        for i in (0..n).rev() {
            if self.1 % 8 == 0 {
                self.0.push(0);
            }
            *self.0.last_mut().unwrap() |= ((v >> i & 1) as u8) << (7 - self.1 % 8);
            self.1 += 1;
        }
        self
    }
}

/// A key frame of `w` by `h` whose compressed header and tiles are zeros.
fn key(w: u32, h: u32, log2_cols: u32) -> Vec<u8> {
    let mut b = Bits::default();
    b.u(8, 0b1000_0011).u(24, 0x49_83_42).u(4, 0b0010).u(16, w - 1).u(16, h - 1).u(1, 0); // error resilient, BT.601, own render size
    b.u(2, 0).u(10, 0).u(11, 0).u(1, 0); // context, loop filter, quantiser, segmentation
    b.u(if log2_cols > 0 { 1 } else { 0 }, 0).u(1, 0).u(16, 16);
    [&b.0[..], &[0; 80]].concat()
}

/// The control: the same writer, a small frame is read.
#[test]
fn a_small_frame_is_read() {
    within("a_small_frame_is_read", 10, 32, || key(64, 64, 0), |b| {
        let f = Decoder::with_budget(Budget::for_host_of(16 << 30)).decode(b).unwrap().unwrap();
        assert_eq!((f.width, f.height), (64, 64));
    });
}

#[test]
fn a_frame_past_every_level_is_refused() {
    within("a_frame_past_every_level_is_refused", 20, 256, || key(65_536, 65_536, 4), |b| {
        // No level is asked since SR10635: this is past the decoder's own default, whatever the caller has.
        assert!(matches!(Decoder::with_budget(Budget::for_host_of(16 << 30)).decode(b), Err(Error::Unsupported(_))));
    });
}

/// Two bytes of tile do not hold a frame of 4,096 by 2,176: the rest of it is not read from zeros.
#[test]
fn a_tile_ends_where_its_bytes_do() {
    let make = || {
        let mut b = key(4_096, 2_176, 1);
        b.truncate(b.len() - 62); // the compressed header's 16 bytes, and 2 of the tile's
        b
    };
    within("a_tile_ends_where_its_bytes_do", 20, 128, make, |b| assert_eq!(Decoder::with_budget(Budget::for_host_of(16 << 30)).decode(b), Err(Error::Truncated)));
}
