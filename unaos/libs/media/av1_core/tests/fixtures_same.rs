// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CODECSIZE (LEDGER SR10632): the pictures of the AV1 film already in the tree, hashed. The pin was taken at 48f9cd707,
//! before the decoder had a budget; reads no other machine.

use av1_core::image::StreamDecoder;
use demux_core::{Codec, Demuxer};

const FILM: &[u8] = include_bytes!("../../demux_core/tests/data/wpt/av1.mp4");

#[test]
fn the_film_in_the_tree_decodes_as_before() {
    let mut d = Demuxer::open(FILM.to_vec()).unwrap();
    let t = d.video_track().unwrap().clone();
    assert_eq!(t.codec, Codec::Av1);
    let mut dec = StreamDecoder::with_budget(&t.config, av1_core::Budget::for_host_of(16 << 30)).unwrap();
    let (mut h, mut n) = (0xcbf2_9ce4_8422_2325u64, 0u32);
    while let Some(p) = d.next_packet() {
        if p.track == t.id {
            for f in dec.decode_temporal_unit_all(&p.data).unwrap() {
                h = f.y.iter().chain(&f.u).chain(&f.v).fold(h, |a, &x| (a ^ x as u64).wrapping_mul(0x0000_0100_0000_01b3));
                n += 1;
            }
        }
    }
    assert_eq!((n, format!("{h:016x}").as_str()), (10, "ec49405d17a65e40"));
}
