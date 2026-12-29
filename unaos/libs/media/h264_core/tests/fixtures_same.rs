// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CODECSIZE (LEDGER SR10631): the pictures of the H.264 film already in the tree, hashed. The pin was taken at 48f9cd707,
//! before the decoder had a budget; reads no other machine.

use demux_core::{Codec, Demuxer};

const FILM: &[u8] = include_bytes!("../../demux_core/tests/data/wpt/test-v-128k-320x240-24fps-8kfr.mp4");

#[test]
fn the_film_in_the_tree_decodes_as_before() {
    let mut d = Demuxer::open(FILM.to_vec()).unwrap();
    let t = d.video_track().unwrap().clone();
    assert_eq!(t.codec, Codec::Avc);
    let mut dec = h264_core::Decoder::new();
    dec.configure_avcc(&t.config).unwrap();
    let (mut h, mut n) = (0xcbf2_9ce4_8422_2325u64, 0u32);
    let mut take = |dec: &mut h264_core::Decoder| {
        while let Some(f) = dec.next_frame() {
            h = f.i420().iter().fold(h, |a, &x| (a ^ x as u64).wrapping_mul(0x0000_0100_0000_01b3));
            n += 1;
        }
    };
    while let Some(p) = d.next_packet() {
        if p.track == t.id {
            dec.decode_sample(&p.data).unwrap();
            take(&mut dec);
        }
    }
    dec.flush();
    take(&mut dec);
    assert_eq!((n, format!("{h:016x}").as_str()), (48, "f09a60a440756d92"));
}
