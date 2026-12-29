// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CODECSIZE (LEDGER SR10630): the caller's budget: a frame past it is refused by name, before anything is taken.

use vp8_core::{Budget, Decoder, Error, decode_key_frame_within, yuv::to_rgba_within};

/// A key frame of `w` by `h` whose one partition is `n` zeros.
fn key(w: u16, h: u16, n: usize) -> Vec<u8> {
    let tag = (1u32 << 4 | (n as u32 / 2) << 5).to_le_bytes();
    [&tag[..3], &[0x9D, 0x01, 0x2A], &w.to_le_bytes(), &h.to_le_bytes(), &vec![0; n]].concat()
}

#[test]
fn a_frame_is_held_to_the_callers_bytes_and_pixels() {
    let b = key(64, 64, 512);
    let mut d = Decoder::new();
    d.decode(&b).unwrap();
    let held = d.held_bytes();
    let of = |max_pixels, max_bytes| Decoder::with_budget(Budget { max_pixels, max_bytes }).decode(&b).map(|p| p.is_some());
    assert_eq!(of(4096, held), Ok(true), "the bytes it holds are the bytes it counts");
    assert!(of(4096, held - 1).unwrap_err().over_budget());
    assert!(of(4095, held).unwrap_err().over_budget());
}

#[test]
fn a_refused_frame_leaves_no_reference() {
    let mut d = Decoder::with_budget(Budget::of_bytes(1 << 16));
    assert!(d.decode(&key(64, 64, 512)).is_ok());
    assert!(d.decode(&key(640, 480, 512)).unwrap_err().over_budget());
    assert_eq!((d.width(), d.held_bytes()), (0, 0));
    assert_eq!(d.decode(&[1 | 1 << 4 | 1 << 5, 0, 0, 0]).unwrap_err(), Error::Malformed("vp8 inter frame without a key frame"));
    assert!(d.decode(&key(64, 64, 512)).is_ok());
}

#[test]
fn a_still_and_its_rgba_are_held_to_one_budget() {
    let b = key(64, 48, 512);
    let y = decode_key_frame_within(&b, &Budget::DEFAULT).unwrap();
    assert_eq!((y.y.len(), y.u.len(), y.v.len()), (64 * 48, 32 * 24, 32 * 24));
    let all = (64 * 48 * 4 + y.y.capacity() + y.u.capacity() + y.v.capacity()) as u64;
    assert!(to_rgba_within(&y, &Budget::of_bytes(all - 1)).unwrap_err().over_budget());
    assert_eq!(to_rgba_within(&y, &Budget::of_bytes(all)).unwrap(), vp8_core::yuv::to_rgba(&y));
}
