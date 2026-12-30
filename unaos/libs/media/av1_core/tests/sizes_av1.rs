// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SIZEREAD (LEDGER SR2071): an AV1 stream's stated tile group, grain points and frame sizes against what the frame can
//! be. The runner is demux_core's `sizes_kit`.

mod common;
#[path = "../../demux_core/tests/sizes_kit/mod.rs"]
mod sizes_kit;
use av1_core::image::StreamDecoder;
use common::BitWriter;
use sizes_kit::within;

#[global_allocator]
static A: sizes_kit::Capped = sizes_kit::Capped;

fn obu(t: u8, payload: &[u8]) -> Vec<u8> {
    let n = payload.len();
    [&[t << 3 | 2, n as u8 | 0x80, (n >> 7) as u8][..], payload].concat()
}

/// A plain sequence header: 8-bit grey, every tool off, 16-bit frame sizes.
fn seq(w: u32, h: u32, grain: bool) -> Vec<u8> {
    let mut b = BitWriter::default();
    b.put(3 + 1 + 1 + 1 + 1 + 5 + 12 + 5, 0); // profile, still, reduced, timing, display delay, one operating point, its idc and level
    b.put(8, 0xFF);
    b.put(16, w as u64 - 1);
    b.put(16, h as u64 - 1);
    b.put(1 + 1 + 2 + 5 + 2 + 3, 0); // frame ids, sb128, intra tools, inter tools with order hint, screen content, superres / cdef / restoration
    b.put(4, 0b0100); // 8 bits, monochrome, no colour description, studio range
    b.flag(grain);
    b.trailing();
    obu(1, &b.bytes)
}

/// A shown frame of quantiser 0 (lossless): a key frame, or an inter frame of its own size over slot 0; then `tile`.
fn frame(inter: Option<(u32, u32)>, tiles: &[(u32, u64)], grain: &[(u32, u64)], tile: &[u8]) -> Vec<u8> {
    let mut b = BitWriter::default();
    b.flag(false); // show_existing_frame
    b.put(2, inter.is_some() as u64);
    b.flag(true); // show_frame
    if inter.is_some() {
        b.flag(true); // error_resilient_mode
    }
    b.flag(true); // disable_cdf_update
    b.flag(inter.is_some()); // frame_size_override_flag
    if let Some((w, h)) = inter {
        b.put(8, 0); // refresh_frame_flags
        b.put(21, 0); // ref_frame_idx
        b.put(16, w as u64 - 1);
        b.put(16, h as u64 - 1);
    }
    b.flag(false); // render size
    if inter.is_some() {
        b.put(5, 0); // high precision, filter not switchable, filter 0, motion mode
    }
    for &(n, v) in tiles {
        b.put(n, v);
    }
    b.put(8 + 1 + 1 + 1, 0); // base_q_idx, delta dc, matrices, segmentation
    if inter.is_some() {
        b.flag(false); // reference_select
    }
    b.flag(false); // reduced_tx_set
    if inter.is_some() {
        b.put(7, 0); // global motion
    }
    for &(n, v) in grain {
        b.put(n, v);
    }
    while b.nbits % 8 != 0 {
        b.put(1, 0);
    }
    b.bytes.extend_from_slice(tile);
    obu(6, &b.bytes)
}

fn read(b: &[u8]) -> Result<av1_core::image::Planes, av1_core::Error> {
    StreamDecoder::new(&[]).unwrap().decode_temporal_unit(b)
}

/// The control: the same writer, one tile, no grain, is read.
#[test]
fn a_small_frame_is_read() {
    within("a_small_frame_is_read", 20, 32, || [seq(64, 64, false), frame(None, &[(1, 1)], &[], &[0; 32])].concat(), |b| {
        let p = read(b).unwrap();
        assert_eq!((p.width, p.height), (64, 64));
    });
}

#[test]
#[ignore = "SR2071 open: tg_end is not held to the frame's tiles, and three tiles leave a fourth number"]
fn a_tile_group_past_the_last_tile_is_refused() {
    // three columns of one superblock: ns(3), ns(2) and nothing; one group says 0 to 3, and the next one ends the frame
    let tiles = [(1, 0), (1, 0), (1, 0), (2, 0), (2, 0)];
    let group = |head: u8| [&[head][..], &[7, 0, 0, 0, 0, 0, 0, 0, 0].repeat(4)].concat();
    let make = || [seq(192, 64, false), frame(None, &tiles, &[], &group(0b1_00_11_000)), obu(4, &group(0b1_00_10_000))].concat();
    within("a_tile_group_past_the_last_tile_is_refused", 20, 32, make, |b| {
        assert!(read(b).is_err());
    });
}

#[test]
#[ignore = "SR2071 open: two grain points of one value divide by nothing"]
fn grain_points_that_do_not_rise_are_refused() {
    // apply, seed, two luma points at 9; scaling 0, lag 0, shifts 0, overlap, clip
    let grain = [(1, 1), (16, 7), (4, 2), (8, 9), (8, 1), (8, 9), (8, 1), (2, 0), (2, 0), (2, 0), (2, 0), (2, 0)];
    within("grain_points_that_do_not_rise_are_refused", 20, 32, || [seq(64, 64, true), frame(None, &[(1, 1)], &grain, &[0; 32])].concat(), |b| {
        assert!(read(b).is_err());
    });
}

#[test]
#[ignore = "SR2071 open: a frame is held to no size at all, and 65,536 by 65,536 is asked for"]
fn a_frame_past_every_level_is_refused() {
    within("a_frame_past_every_level_is_refused", 20, 512, || [seq(65_536, 65_536, false), frame(None, &[(32, 1 << 31)], &[], &[0; 32])].concat(), |b| {
        assert!(read(b).is_err());
    });
}

#[test]
#[ignore = "SR2071 open: a reference may be any number of times the frame, and the filter's rows are counted by it"]
fn a_reference_of_another_scale_is_refused() {
    let make = || [seq(64, 65_536, false), frame(None, &[(1, 1), (1, 0)], &[], &[0; 32]), frame(Some((64, 1)), &[(1, 1)], &[], &[0x55; 64])].concat();
    within("a_reference_of_another_scale_is_refused", 20, 512, make, |b| {
        assert!(read(b).is_err());
    });
}
