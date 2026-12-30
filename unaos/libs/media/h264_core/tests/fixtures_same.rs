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
    let mut dec = h264_core::Decoder::with_budget(h264_core::Budget::for_host_of(16 << 30));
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

/// What no film of the tree has, by h264enc_core: CAVLC and CABAC, the 8x8 transform, B pictures with temporal and spatial
/// direct, implicit and explicit weights. Pinned at 48f9cd707 too.
#[test]
fn made_streams_decode_as_before() {
    use h264enc_core::{BiPred, Config, Encoder, Entropy, Yuv420};
    let (w, h) = (96usize, 80usize);
    let hash = |entropy, transform8x8, bframes, direct_temporal, bipred| {
        let cfg = Config { width: w as u32, height: h as u32, gop: 30, qp: 24, entropy, transform8x8, bframes, direct_temporal, bipred, deblock: true, ..Config::default() };
        let (mut e, mut units) = (Encoder::new(cfg).unwrap(), Vec::new());
        for t in 0..10 {
            let at = |x: usize, y: usize, k: usize| ((x * 5 + y * 3 + t * k) ^ (x * y / 7)) as u8;
            let y: Vec<u8> = (0..w * h).map(|i| at(i % w, i / w, 9)).collect();
            let c: Vec<u8> = (0..w * h / 4).map(|i| at(i % (w / 2), i / (w / 2), 4) / 2 + 60).collect();
            let f = Yuv420 { width: w as u32, height: h as u32, y: &y, u: &c, v: &c, y_stride: w, uv_stride: w / 2 };
            units.extend(e.push(&f).unwrap().into_iter().flat_map(|a| a.nals));
        }
        units.extend(e.flush().unwrap().into_iter().flat_map(|a| a.nals));
        let mut d = h264_core::Decoder::with_budget(h264_core::Budget::for_host_of(16 << 30));
        units.iter().for_each(|u| d.decode_nal(u).unwrap());
        d.flush();
        let f = d.take_frames();
        assert_eq!(f.len(), 10);
        let h = f.iter().flat_map(|f| f.i420()).fold(0xcbf2_9ce4_8422_2325u64, |a, x| (a ^ x as u64).wrapping_mul(0x0000_0100_0000_01b3));
        format!("{h:016x}")
    };
    let got = [
        hash(Entropy::Cavlc, false, 0, false, BiPred::Average),
        hash(Entropy::Cavlc, true, 2, true, BiPred::Implicit),
        hash(Entropy::Cabac, true, 3, false, BiPred::Explicit),
    ];
    assert_eq!(got, ["a481ff8b3cde8d9d", "40bb0f3a02ed238c", "a84b3dcfd106eed0"]);
}
