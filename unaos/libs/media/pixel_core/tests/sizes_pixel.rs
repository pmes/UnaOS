// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SIZEREAD (LEDGER SR2065): the picture readers against a count of the FILE that multiplies the picture: scans, frames, a refined
//! coefficient. The files are bytes from here; the runner is demux_core's (`sizes_kit`: a child, a memory ceiling, a clock).

#[path = "../../demux_core/tests/sizes_kit/mod.rs"]
mod sizes_kit;
use pixel_core::Error;
use sizes_kit::within;

#[global_allocator]
static A: sizes_kit::Capped = sizes_kit::Capped;

fn seg(m: u8, b: &[u8]) -> Vec<u8> {
    [&[0xFF, m][..], &(b.len() as u16 + 2).to_be_bytes(), b].concat()
}
/// SOI, one table of ones, an AC Huffman table (0x03 = `0`, 0x01 = `10`) and a one-component progressive frame.
fn progressive(w: u16, h: u16) -> Vec<u8> {
    let sof = [&[8][..], &h.to_be_bytes(), &w.to_be_bytes(), &[1, 1, 0x11, 0]].concat();
    let dht = [&[0x10, 1, 1][..], &[0; 14], &[3, 1]].concat();
    [vec![0xFF, 0xD8], seg(0xDB, &[&[0][..], &[1; 64]].concat()), seg(0xC4, &dht), seg(0xC2, &sof)].concat()
}
fn scan(ah_al: u8, se: u8, data: &[u8]) -> Vec<u8> {
    [seg(0xDA, &[1, 1, 0, 1, se, ah_al]), data.to_vec()].concat()
}
/// A GIF of `n` one-pixel images over a canvas of `side` squared.
fn gif(side: u16, n: usize) -> Vec<u8> {
    let head = [&b"GIF89a"[..], &side.to_le_bytes(), &side.to_le_bytes(), &[0x80, 0, 0], &[0, 0, 0, 255, 255, 255]].concat();
    let one = [0x2C, 0, 0, 0, 0, 1, 0, 1, 0, 0, 2, 2, 0x44, 1, 0];
    [head, one.repeat(n), vec![0x3B]].concat()
}

/// The control: a two-frame GIF through the same runner.
#[test]
fn a_small_animation_is_read() {
    within("a_small_animation_is_read", 10, 16, || gif(8, 2), |b| {
        assert_eq!(pixel_core::decode(b).unwrap().frames.map(|f| f.len()), Some(2));
    });
}

#[test]
#[ignore = "SR2065 open: every empty progressive scan walks every block of the frame, and scans have no cap"]
fn empty_scans_do_not_walk_the_picture_each() {
    let make = || [progressive(8192, 8192), scan(0, 63, &[]).repeat(50_000), vec![0xFF, 0xD9]].concat();
    within("empty_scans_do_not_walk_the_picture_each", 10, 1200, make, |b| {
        let _ = pixel_core::decode(b);
    });
}

#[test]
#[ignore = "SR2065 open: decode() keeps a whole canvas per frame, and frames times canvas has no cap"]
fn frames_times_the_canvas_is_refused_by_name() {
    within("frames_times_the_canvas_is_refused_by_name", 30, 256, || gif(1024, 200), |b| {
        let r = pixel_core::decode(b).map(|i| i.width);
        assert_ne!(r, Err(Error::OutOfMemory), "the memory ran out before a cap spoke");
    });
}

#[test]
#[ignore = "SR2065 open: a refined AC coefficient is added to without a check"]
fn a_refined_coefficient_stays_in_its_type() {
    let make = || [progressive(8, 8), scan(0x0D, 1, &[0x3F]), scan(0xDC, 1, &[0xBF]), vec![0xFF, 0xD9]].concat();
    within("a_refined_coefficient_stays_in_its_type", 5, 16, make, |b| {
        let _ = pixel_core::decode(b);
    });
}
