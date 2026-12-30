// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SIZEREAD (LEDGER SR2072): a VP8 frame's stated size against the bytes it holds. The runner is
//! demux_core's `sizes_kit`; the ceiling is the kernel's whole heap on x86, 256 MiB.

#[path = "../../demux_core/tests/sizes_kit/mod.rs"]
mod sizes_kit;
use vp8_core::Budget;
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
        assert!(Decoder::with_budget(Budget::for_host_of(16 << 30)).decode(b).is_ok());
    });
}

#[test]
fn a_frame_is_held_to_its_bytes() {
    within("a_frame_is_held_to_its_bytes", 20, 256, || key(16_383, 16_383, 64), |b| {
        assert!(Decoder::with_budget(Budget::for_host_of(16 << 30)).decode(b).is_err());
    });
}

/// CODECSIZE (SR10630): 8,192 by 8,192 is inside the budget (64 Mpx); the decoder makes one frame of it, not the five a film
/// may need (480 MB), and stops where the 64 bytes do.
#[test]
fn a_still_is_one_frame_and_ends_with_its_bytes() {
    within("a_still_is_one_frame_and_ends_with_its_bytes", 20, 160, || key(8_192, 8_192, 64), |b| {
        assert_eq!(vp8_core::decode_key_frame_within(b, &Budget::new(2 << 26, 6 << 26, 1 << 40)).map(|_| ()), Err(vp8_core::Error::Truncated));
        assert_eq!(Decoder::with_budget(Budget::for_host_of(16 << 30)).decode(b).map(|_| ()), Err(vp8_core::Error::Truncated));
    });
}

/// CODECSIZE (SR10630): the zeros past a partition's end are no picture: a heap too small is an answer too.
#[test]
fn a_partition_that_runs_out_is_refused() {
    within("a_partition_that_runs_out_is_refused", 10, 32, || key(640, 480, 64), |b| {
        assert_eq!(Decoder::with_budget(Budget::for_host_of(16 << 30)).decode(b).map(|_| ()), Err(vp8_core::Error::Truncated));
    });
}

/// CODECSIZE (SR10630): a heap with less than the budget says is an answer, not an abort.
#[test]
fn a_heap_that_is_full_is_an_answer() {
    within("a_heap_that_is_full_is_an_answer", 10, 32, || key(8_192, 8_192, 64), |b| {
        assert_eq!(Decoder::with_budget(Budget::for_host_of(16 << 30)).decode(b).map(|_| ()), Err(vp8_core::Refused::Memory.into()));
    });
}
