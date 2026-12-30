// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CODECSIZE (LEDGER SR10630): the pictures of the VP8 film already in the tree, hashed. The pin was taken at 48f9cd707,
//! before the decoder had a budget; reads no other machine.

use demux_core::{Codec, Demuxer};

const FILM: &[u8] = include_bytes!("../../demux_core/tests/data/wpt/test-av-384k-44100Hz-1ch-320x240-30fps-10kfr.webm");

#[test]
fn the_film_in_the_tree_decodes_as_before() {
    let mut d = Demuxer::open(FILM.to_vec()).unwrap();
    let t = d.video_track().unwrap().clone();
    assert_eq!(t.codec, Codec::Vp8);
    let (mut dec, mut h, mut n) = (vp8_core::Decoder::with_budget(vp8_core::Budget::for_host_of(16 << 30)), 0xcbf2_9ce4_8422_2325u64, 0u32);
    while let Some(p) = d.next_packet() {
        if p.track != t.id {
            continue;
        }
        if let Some(p) = dec.decode(&p.data).unwrap() {
            h = p.to_i420().iter().fold(h, |a, &x| (a ^ x as u64).wrapping_mul(0x0000_0100_0000_01b3));
            n += 1;
        }
    }
    assert_eq!((n, format!("{h:016x}").as_str()), (60, "1cf9f393b689319c"));
}
