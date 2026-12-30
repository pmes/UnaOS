// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CODECSIZE (LEDGER SR10633): the pictures of the two VP9 films already in the tree, hashed. The pins were taken at
//! 48f9cd707, before the decoder had a budget; reads no other machine.

#[path = "../../vp8_core/tests/mutate_kit/mod.rs"]
mod mutate_kit;
mod noise_kit;

use demux_core::{Codec, Demuxer};

fn hash(film: &[u8]) -> (u32, String) {
    let mut d = Demuxer::open(film.to_vec()).unwrap();
    let t = d.video_track().unwrap().clone();
    assert_eq!(t.codec, Codec::Vp9);
    let mut dec = vp9_core::Decoder::with_budget(vp9_core::Budget::for_host_of(16 << 30));
    let (mut h, mut n) = (0xcbf2_9ce4_8422_2325u64, 0u32);
    while let Some(p) = d.next_packet() {
        if p.track == t.id {
            if let Some(f) = dec.decode(&p.data).unwrap() {
                h = f.planes.iter().flatten().fold(h, |a, &x| (a ^ x as u64).wrapping_mul(0x0000_0100_0000_01b3));
                n += 1;
            }
        }
    }
    (n, format!("{h:016x}"))
}

#[test]
fn the_films_in_the_tree_decode_as_before() {
    let mp4 = hash(include_bytes!("../../demux_core/tests/data/wpt/vp9.mp4"));
    let webm = hash(include_bytes!("../../demux_core/tests/data/wpt/test-1s.webm"));
    assert_eq!([(mp4.0, mp4.1.as_str()), (webm.0, webm.1.as_str())], [(10, "4c2c545c7d5550c6"), (30, "acf6065022dc9857")]);
}

/// What no film of the tree has: 10 bits, frames that change size, segments, tiles. These are the films of noise that decode
/// whole; pinned at 48f9cd707 too.
#[test]
fn ten_bit_films_decode_as_before() {
    let (mut h, mut n) = (0xcbf2_9ce4_8422_2325u64, 0u32);
    for film in [36, 39, 42, 44, 49, 54, 70, 74, 86, 93, 94, 107, 134, 145, 155, 180] {
        let mut d = vp9_core::Decoder::with_budget(vp9_core::Budget::for_host_of(16 << 30));
        for p in noise_kit::noise(film) {
            let Some(f) = d.decode(&p).unwrap() else { continue };
            assert_eq!(f.bit_depth, 10);
            h = f.planes.iter().flatten().fold(h ^ f.width as u64, |a, &x| (a ^ x as u64).wrapping_mul(0x0000_0100_0000_01b3));
            n += 1;
        }
    }
    assert_eq!((n, format!("{h:016x}").as_str()), (70, "cff84a544be151a0"));
}
