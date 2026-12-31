// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CODECSIZE (LEDGER SR10631): H.264 films damaged by a fixed seed: never a panic, never past the budget. The film of the tree
//! is High with CABAC; h264enc_core writes the ones with CAVLC, B pictures, weights and the 8x8 transform.

#[path = "../../demux_core/tests/sizes_kit/mod.rs"]
mod sizes_kit;
#[path = "../../vp8_core/tests/mutate_kit/mod.rs"]
mod mutate_kit;

use h264_core::{Budget, Decoder};
use h264enc_core::{BiPred, Config, Encoder, Entropy, Yuv420};

#[global_allocator]
static A: sizes_kit::Capped = sizes_kit::Capped;

const FILM: &[u8] = include_bytes!("../../demux_core/tests/data/wpt/test-v-128k-320x240-24fps-8kfr.mp4");

/// The parameter sets, then a unit a packet.
fn film() -> Vec<Vec<u8>> {
    let mut d = demux_core::Demuxer::open(FILM.to_vec()).unwrap();
    let t = d.video_track().unwrap().clone();
    let c = h264_core::nal::parse_avcc(&t.config).unwrap();
    let mut v: Vec<Vec<u8>> = c.sps.iter().chain(&c.pps).cloned().collect();
    while let Some(p) = d.next_packet() {
        if p.track == t.id {
            v.extend(h264_core::nal::length_prefixed_units(&p.data, c.nal_length_size).unwrap().iter().map(|u| u.to_vec()));
        }
    }
    v
}

fn made(entropy: Entropy, transform8x8: bool, bframes: u8, direct_temporal: bool, bipred: BiPred) -> Vec<Vec<u8>> {
    let (w, h) = (64usize, 48usize);
    let cfg = Config { width: w as u32, height: h as u32, gop: 30, qp: 24, entropy, transform8x8, bframes, direct_temporal, bipred, deblock: true, ..Config::default() };
    let mut e = Encoder::new(cfg).unwrap();
    let mut v = Vec::new();
    for t in 0..8 {
        let at = |x: usize, y: usize, k: usize| ((x * 5 + y * 3 + t * k) ^ (x * y / 7)) as u8;
        let y: Vec<u8> = (0..w * h).map(|i| at(i % w, i / w, 9)).collect();
        let c: Vec<u8> = (0..w * h / 4).map(|i| at(i % (w / 2), i / (w / 2), 4) / 2 + 60).collect();
        let f = Yuv420 { width: w as u32, height: h as u32, y: &y, u: &c, v: &c, y_stride: w, uv_stride: w / 2 };
        v.extend(e.push(&f).unwrap().into_iter().flat_map(|a| a.nals));
    }
    v.extend(e.flush().unwrap().into_iter().flat_map(|a| a.nals));
    v
}

#[test]
fn damaged_films_stay_in_their_budget() {
    let secs = 5;
    let films = [
        film(),
        made(Entropy::Cavlc, false, 0, false, BiPred::Average),
        made(Entropy::Cavlc, true, 2, true, BiPred::Implicit),
        made(Entropy::Cabac, true, 3, false, BiPred::Explicit),
    ];
    sizes_kit::within("damaged_films_stay_in_their_budget", mutate_kit::wall(secs), 24, Vec::new, |_| {
        let budget = Budget { max_work: 1 << 27, ..Budget::new(1 << 28, 12 << 20, 5 << 35) };
        mutate_kit::rounds(secs, |n| {
            let film = &films[(n % 4) as usize];
            let mut d = Decoder::with_budget(budget);
            for p in mutate_kit::round(n, film, &[0], 12) {
                let _ = d.decode_nal(&p);
                assert!(d.held_bytes() <= budget.max_bytes, "held {}", d.held_bytes());
                assert!(d.work_done() <= budget.max_work);
                if n % 3 != 0 {
                    d.take_frames();
                }
            }
            d.flush();
        });
    });
}

/// The same films by the road of a file, a unit a sample: any of them marked, some empty, recovery points between, a seek now and then.
#[test]
fn damaged_samples_stay_in_their_budget() {
    let secs = 5;
    let films = [film(), made(Entropy::Cavlc, true, 2, true, BiPred::Implicit), made(Entropy::Cabac, true, 3, false, BiPred::Explicit)];
    sizes_kit::within("damaged_samples_stay_in_their_budget", mutate_kit::wall(secs), 24, Vec::new, |_| {
        let budget = Budget { max_work: 1 << 27, ..Budget::new(1 << 28, 12 << 20, 5 << 35) };
        mutate_kit::rounds(secs, |n| {
            let mut d = Decoder::with_budget(budget);
            let mut dice = n.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
            let (mut lost, mut led) = (0, 0);
            for p in mutate_kit::round(n, &films[(n % 3) as usize], &[0], 12) {
                dice ^= dice << 13;
                dice ^= dice >> 7;
                dice ^= dice << 17;
                let mut s = Vec::new();
                if dice % 11 == 0 {
                    // recovery_frame_cnt 0 to 6
                    s.extend([0, 0, 0, 5, 6, 6, 1, [0b1100_0100, 0b0101_0001, 0b0010_0100, 0b0011_1000][(dice >> 8) as usize % 4], 0x80]);
                }
                if dice % 13 != 0 {
                    s.extend((p.len() as u32).to_be_bytes().iter().chain(&p));
                }
                d.set_key(dice >> 16 & 3 == 0 || n % 5 == 0);
                let _ = d.decode_sample(&s);
                if dice % 97 == 0 {
                    d.reset();
                }
                assert!(d.held_bytes() <= budget.max_bytes, "held {}", d.held_bytes());
                assert!(d.work_done() <= budget.max_work);
                assert!(d.lost_pictures() >= lost && d.lead_in_pictures() >= led, "a count went back");
                (lost, led) = (d.lost_pictures(), d.lead_in_pictures());
                d.take_frames();
            }
            d.flush();
        });
    });
}
