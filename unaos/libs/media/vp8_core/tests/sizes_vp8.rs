// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SIZEREAD (LEDGER SR2072): a VP8 frame's stated size against the bytes it holds. The runner is
//! demux_core's `sizes_kit`; the ceiling is the kernel's whole heap on x86, 256 MiB.

#[path = "../../demux_core/tests/sizes_kit/mod.rs"]
mod sizes_kit;
use vp8_core::Decoder;
use sizes_kit::within;

#[global_allocator]
static A: sizes_kit::Capped = sizes_kit::Capped;

/// A key frame of `w` by `h` whose one partition is `n` zeros, the size of its first partition stated as half of them.
fn key(w: u16, h: u16, n: usize) -> Vec<u8> {
    let tag = (1u32 << 4 | (n as u32 / 2) << 5).to_le_bytes();
    [&tag[..3], &[0x9D, 0x01, 0x2A], &w.to_le_bytes(), &h.to_le_bytes(), &vec![0; n]].concat()
}

/// The control: the same writer, a small frame is read.
#[test]
fn a_small_frame_is_read() {
    within("a_small_frame_is_read", 10, 32, || key(32, 32, 64), |b| {
        assert!(Decoder::new().decode(b).is_ok());
    });
}

#[test]
#[ignore = "SR2072 open: a frame of 74 bytes may be 16,383 a side, and its planes are asked for before a byte is read"]
fn a_frame_is_held_to_its_bytes() {
    within("a_frame_is_held_to_its_bytes", 20, 256, || key(16_383, 16_383, 64), |b| {
        assert!(Decoder::new().decode(b).is_err());
    });
}
