// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SIZEREAD (LEDGER SR2071): an AV1 stream's stated tile group, grain points and frame sizes against what the frame can
//! be. The runner is demux_core's `sizes_kit`. The ones after `a_reference_of_another_scale_is_refused` are CODECSIZE's (SR10632).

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
    [&[t << 3 | 2, n as u8 | 0x80, (n >> 7) as u8 | 0x80, (n >> 14) as u8][..], payload].concat()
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
    StreamDecoder::with_budget(&[], av1_core::Budget::for_host_of(16 << 30)).unwrap().decode_temporal_unit(b)
}

/// The control: the same writer, one tile, no grain, is read.
#[test]
fn a_small_frame_is_read() {
    within("a_small_frame_is_read", 20, 32, || [seq(64, 64, false), frame(None, &[(1, 1)], &[], &[0xFF; 32])].concat(), |b| {
        let p = read(b).unwrap();
        assert_eq!((p.width, p.height), (64, 64));
    });
}

#[test]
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
fn grain_points_that_do_not_rise_are_refused() {
    // apply, seed, two luma points at 9; scaling 0, lag 0, shifts 0, overlap, clip
    let grain = [(1, 1), (16, 7), (4, 2), (8, 9), (8, 1), (8, 9), (8, 1), (2, 0), (2, 0), (2, 0), (2, 0), (2, 0)];
    within("grain_points_that_do_not_rise_are_refused", 20, 32, || [seq(64, 64, true), frame(None, &[(1, 1)], &grain, &[0; 32])].concat(), |b| {
        assert!(read(b).is_err());
    });
}

#[test]
fn a_frame_past_every_level_is_refused() {
    within("a_frame_past_every_level_is_refused", 20, 512, || [seq(65_536, 65_536, false), frame(None, &[(32, 1 << 31)], &[], &[0; 32])].concat(), |b| {
        assert!(read(b).is_err());
    });
}

#[test]
fn a_reference_of_another_scale_is_refused() {
    let make = || [seq(64, 65_536, false), frame(None, &[(1, 1), (1, 0)], &[], &[0xFF; 4096]), frame(Some((64, 1)), &[(1, 1)], &[], &[0x55; 64])].concat();
    within("a_reference_of_another_scale_is_refused", 20, 512, make, |b| {
        assert!(matches!(read(b), Err(av1_core::Error::Invalid(_))));
    });
}

/// CODECSIZE (SR10635): a still of 64 Mpx, past every level but 31 (no limit), opens: the caller's budget is the bound, and the
/// one a decoder has when nothing is said holds it four times.
#[test]
fn a_still_past_level_6_2_opens() {
    // Two columns and four rows of tiles, the fewest its size may have; the context's tile is the first, a size is 4 bytes.
    let tile = vec![0xFF; 1 << 14];
    let sized = [&(tile.len() as u32 - 1).to_le_bytes()[..], &tile].concat();
    let group = [vec![0], sized.repeat(7), tile].concat();
    let make = || [seq(8192, 8192, false), frame(None, &[(1, 1), (1, 0), (1, 0), (3, 0), (2, 3)], &[], &group)].concat();
    within("a_still_past_level_6_2_opens", 120, 1536, make, |b| {
        let p = read(b).unwrap();
        assert_eq!((p.width, p.height, p.y.len()), (8192, 8192, 1 << 26));
    });
}

/// A tile of one byte ends with its byte, not with the frame's last block.
#[test]
fn a_tile_ends_with_its_bytes() {
    let make = || [seq(4096, 2176, false), frame(None, &[(1, 1), (1, 0), (1, 0), (1, 0), (1, 0), (1, 0)], &[], &[0x5A])].concat();
    within("a_tile_ends_with_its_bytes", 20, 300, make, |b| {
        assert_eq!(read(b).unwrap_err(), av1_core::Error::Truncated);
    });
}

const THREE: [(u32, u64); 5] = [(1, 0), (1, 0), (1, 0), (2, 0), (2, 0)];

/// The first two of three tiles given again and again before the last one.
#[test]
fn a_tile_given_twice_is_refused() {
    let group = |head: u8, n| [&[head][..], &[7, 0, 0, 0, 0, 0, 0, 0, 0].repeat(n)].concat();
    let make = || [seq(192, 64, false), frame(None, &THREE, &[], &group(0b1_00_01_000, 2)), obu(4, &group(0b1_00_10_000, 3))].concat();
    within("a_tile_given_twice_is_refused", 20, 32, make, |b| {
        assert!(read(b).is_err());
    });
}

#[test]
fn a_cdf_tile_past_the_last_is_refused() {
    let mut tiles = THREE;
    tiles[3].1 = 3;
    let group = [&[0][..], &[7, 0, 0, 0, 0, 0, 0, 0, 0].repeat(3)].concat();
    within("a_cdf_tile_past_the_last_is_refused", 20, 32, || [seq(192, 64, false), frame(None, &tiles, &[], &group)].concat(), |b| {
        assert!(read(b).is_err());
    });
}

/// 65 columns of one superblock: each ns() is 0, and the format's most is 64.
#[test]
fn more_tile_columns_than_the_format_has_are_refused() {
    let mut tiles = vec![(1, 0)];
    tiles.extend((0..65u32).map(|s| ((65 - s).min(64).ilog2(), 0)));
    tiles.extend([(7, 0), (2, 0)]);
    let group = [&[0][..], &[7, 0, 0, 0, 0, 0, 0, 0, 0].repeat(65)].concat();
    within("more_tile_columns_than_the_format_has_are_refused", 20, 32, || [seq(65 * 64, 64, false), frame(None, &tiles, &[], &group)].concat(), |b| {
        assert!(read(b).is_err());
    });
}

#[test]
fn more_grain_points_than_the_format_has_are_refused() {
    let mut grain = vec![(1, 1), (16, 7), (4, 15)];
    grain.extend((0..15).flat_map(|i| [(8, 10 + i), (8, 1)]));
    grain.extend([(2, 0); 5]);
    within("more_grain_points_than_the_format_has_are_refused", 20, 32, || [seq(64, 64, true), frame(None, &[(1, 1)], &grain, &[0; 32])].concat(), |b| {
        assert!(read(b).is_err());
    });
}

/// Grain loaded from slot 5 by a frame whose references are all slot 0.
#[test]
fn grain_of_a_frame_that_is_no_reference_is_refused() {
    let make = || {
        let inter = frame(Some((64, 64)), &[(1, 1)], &[(1, 1), (16, 7), (1, 0), (3, 5)], &[0; 64]);
        [seq(64, 64, true), frame(None, &[(1, 1)], &[(1, 0)], &[0xFF; 32]), inter].concat()
    };
    within("grain_of_a_frame_that_is_no_reference_is_refused", 20, 32, make, |b| {
        assert!(matches!(read(b), Err(av1_core::Error::Invalid(_))));
    });
}

/// Three bytes show a kept frame again: 1,000 of them ask for 2 GB of pictures in one call.
#[test]
fn a_frame_shown_again_and_again_is_refused() {
    let make = || [seq(1024, 1024, false), frame(None, &[(1, 1), (1, 0), (1, 0)], &[], &[0xFF; 4096]), [3 << 3 | 2, 1, 0x80].repeat(1000)].concat();
    within("a_frame_shown_again_and_again_is_refused", 30, 256, make, |b| {
        assert!(matches!(StreamDecoder::with_budget(&[], av1_core::Budget::for_host_of(16 << 30)).unwrap().decode_temporal_unit_all(b), Err(av1_core::Error::Unsupported(_))));
    });
}

/// Four million OBUs of two bytes: the list of them was twenty times the stream.
#[test]
fn a_unit_of_empty_obus_is_walked_in_place() {
    within("a_unit_of_empty_obus_is_walked_in_place", 60, 16, || [15 << 3 | 2, 0].repeat(4 << 20), |b| {
        assert!(read(b).is_err());
        assert!(av1_core::image::sequence_codes(b).is_none());
    });
}

/// 4:2:2 has no chroma block for a luma block split in two columns: random tiles reach one soon.
#[test]
fn a_chroma_block_that_is_not_there_is_refused() {
    let make = || {
        let mut b = BitWriter::default();
        b.put(3, 2); // profile 2
        b.put(1 + 1 + 1 + 1 + 5 + 12 + 5, 0);
        b.put(8, 0x77);
        b.put(16, 63 << 8 | 63);
        b.put(1 + 1 + 2 + 5 + 2 + 3, 0);
        b.put(3, 0); // 8 bits, not mono, no description: 4:2:2
        b.put(3, 0); // studio range, one delta q for both, no grain
        b.trailing();
        obu(1, &b.bytes)
    };
    within("a_chroma_block_that_is_not_there_is_refused", 30, 32, make, |seq| {
        let (mut x, mut no) = (1u32, 0);
        for _ in 0..200 {
            let mut b = BitWriter::default();
            b.put(4, 0b0001); // key, shown
            b.put(1 + 1 + 1, 0b100); // disable_cdf_update, size, render size
            b.flag(true); // tile spacing
            b.put(8, 60); // base_q_idx
            b.put(1 + 1 + 1 + 1 + 1, 0); // delta dc, dc and ac of chroma, matrices, segmentation
            b.put(1, 0); // delta q
            b.put(6 + 6 + 3 + 1, 0); // loop filter levels, sharpness, deltas
            b.put(2, 0); // tx mode, reduced set: 40 bits in all
            for _ in 0..64 {
                x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                b.put(8, x as u64 >> 24);
            }
            no += matches!(read(&[seq, &obu(6, &b.bytes)].concat()), Err(av1_core::Error::Invalid("chroma block size"))) as u32;
        }
        assert!(no > 0);
    });
}
