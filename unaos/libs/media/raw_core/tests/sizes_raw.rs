// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SIZEREAD (LEDGER SR2067): a camera raw's stated size and slices against the bytes it holds. The runner is demux_core's
//! `sizes_kit`.

#[path = "../../demux_core/tests/sizes_kit/mod.rs"]
mod sizes_kit;
use raw_core::cr2::Plan;
use raw_core::{Error, SliceSource};
use sizes_kit::within;

#[global_allocator]
static A: sizes_kit::Capped = sizes_kit::Capped;

/// A lossless JPEG head of one component whose one-bit code says `cat`, then `pad` bytes of zero.
fn ljpeg(wide: u16, high: u16, cat: u8, pad: usize) -> Vec<u8> {
    let dht = [&[0xFF, 0xC4, 0, 20, 0, 1][..], &[0; 15], &[cat]].concat();
    let sof = [&[0xFF, 0xC3, 0, 11, 14][..], &high.to_be_bytes(), &wide.to_be_bytes(), &[1, 1, 0x11, 0]].concat();
    [&[0xFF, 0xD8][..], &dht, &sof, &[0xFF, 0xDA, 0, 8, 1, 1, 0, 1, 0, 0], &vec![0; pad]].concat()
}

/// The control: a small frame with its bytes is read whole.
#[test]
fn a_small_frame_is_read() {
    within("a_small_frame_is_read", 10, 16, || ljpeg(16, 16, 0, 64), |b| {
        let mut rows = 0;
        Plan::new(b, b.len() as u64, None).unwrap().stream(&mut SliceSource(b), usize::MAX, |_, _| rows += 1).unwrap();
        assert_eq!(rows, 16);
    });
}

#[test]
#[ignore = "SR2067 open: a frame past the end of its bytes is decoded on zeros to its stated size"]
fn a_frame_without_bytes_is_truncated() {
    within("a_frame_without_bytes_is_truncated", 5, 16, || ljpeg(65_535, 8191, 0, 0), |b| {
        let r = Plan::new(b, b.len() as u64, None).and_then(|p| p.stream(&mut SliceSource(b), usize::MAX, |_, _| ()));
        assert_eq!(r, Err(Error::Truncated));
    });
}

#[test]
#[ignore = "SR2067 open: every slice of a CR2 holds a 64 KiB window of its own"]
fn a_slice_does_not_hold_a_window_each() {
    within("a_slice_does_not_hold_a_window_each", 30, 64, || ljpeg(65_535, 1, 0, 128 << 10), |b| {
        let r = Plan::new(b, b.len() as u64, Some([65_534, 1, 1])).and_then(|p| p.stream(&mut SliceSource(b), usize::MAX, |_, _| ()));
        assert_ne!(r, Err(Error::OutOfMemory), "the memory ran out before a cap spoke");
    });
}

#[test]
#[ignore = "SR2067 open: a lossless JPEG's running prediction is summed without a check"]
fn a_prediction_stays_in_its_type() {
    within("a_prediction_stays_in_its_type", 60, 16, || ljpeg(8, 65_535, 16, 0), |b| {
        let _ = Plan::new(b, b.len() as u64, None).and_then(|p| p.stream(&mut SliceSource(b), usize::MAX, |_, _| ()));
    });
}

#[test]
#[ignore = "SR2067 open: four stated black levels are summed as u32"]
fn four_large_black_levels_have_a_mean() {
    let make = || {
        let head = [&b"II\x2a\0"[..], &8u32.to_le_bytes(), &1u16.to_le_bytes(), &0x7310u16.to_le_bytes(), &4u16.to_le_bytes(), &4u32.to_le_bytes(), &26u32.to_le_bytes(), &[0; 4]].concat();
        [head, vec![0xFF; 16]].concat()
    };
    within("four_large_black_levels_have_a_mean", 5, 16, make, |b| {
        let _ = raw_core::parse(b);
    });
}
