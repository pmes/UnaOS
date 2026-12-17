// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! PLAYERFACE (LEDGER SR1457): a LIVE session's cost, the old Player against the road, by the public API only (the same
//! file runs on the tree before the cut: measured old and new alternated in one session). `#[ignore]`: run by name.

use std::sync::Arc;

use gneiss_pal::dsp::avsync::ManualTime;
use gneiss_pal::dsp::demux::build::{self, Mp4Options};
use gneiss_pal::dsp::demux::fragment::Op;
use stria::media::{Player, Tick};
use stria::media_source::MediaSourceFeed;
use timeline_core::render::FrameSink;

struct Sink;
impl FrameSink for Sink {
    fn present(&mut self, _: i64, _: u32, _: u32, rgba: &[u8]) {
        std::hint::black_box(rgba[0]);
    }
}

fn op(o: Op) -> Vec<u8> {
    let mut b = Vec::new();
    o.encode(&mut b);
    b
}

fn segments(file: &[u8]) -> (Vec<u8>, Vec<Vec<u8>>) {
    let (mut p, mut init, mut media) = (0, Vec::new(), Vec::<Vec<u8>>::new());
    while p + 8 <= file.len() {
        let size = u32::from_be_bytes([file[p], file[p + 1], file[p + 2], file[p + 3]]) as usize;
        let bx = &file[p..p + size];
        match &file[p + 4..p + 8] {
            b"ftyp" | b"moov" => init.extend_from_slice(bx),
            b"moof" => media.push(bx.to_vec()),
            b"mdat" => media.last_mut().unwrap().extend_from_slice(bx),
            _ => {}
        }
        p += size;
    }
    (init, media)
}

/// ms per second of media: a live session fed a second at a time (each append refreshing it) and ended.
fn cost(init: &[u8], media: &[Vec<u8>], mime: &str) -> f64 {
    let t0 = std::time::Instant::now();
    let mut feed = MediaSourceFeed::new();
    feed.push_records(&op(Op::AddSourceBuffer { mime: mime.into() }));
    feed.push_records(&op(Op::Append { sb: 0, bytes: init.to_vec() }));
    feed.push_records(&op(Op::Append { sb: 0, bytes: media[0].clone() }));
    let time = ManualTime::new();
    let mut p = Player::open_live(feed.demuxer().unwrap(), Arc::new(time.clone()), None, 60).unwrap();
    p.refresh_live(feed.demuxer().unwrap(), feed.duration_ns(), feed.ended());
    p.play();
    let mut next = 1;
    for _ in 0..100_000 {
        if p.waiting() || p.clock_ns() > (next as i64 - 1) * 1_000_000_000 + 500_000_000 {
            if next < media.len() {
                feed.push_records(&op(Op::Append { sb: 0, bytes: media[next].clone() }));
                next += 1;
                if next == media.len() {
                    feed.push_records(&op(Op::EndOfStream { error: 0 }));
                }
                p.refresh_live(feed.demuxer().unwrap(), feed.duration_ns(), feed.ended());
            }
        }
        if p.tick(&mut Sink) == Tick::Ended {
            break;
        }
        time.advance(16_666_667);
    }
    t0.elapsed().as_secs_f64() * 1e3 / media.len() as f64
}

#[test]
#[ignore]
fn playerface_live_profile() {
    let profile = if cfg!(debug_assertions) { "dev" } else { "release" };
    let tone: Vec<i16> = (0..480_000).map(|i| ((i as f64 * 0.05).sin() * 12000.0) as i16).collect();
    let cases = [
        ("video 640x360 fmp4, 10 s", build::mp4(&[build::test_pattern_track(1, 640, 360, 25, 250, 25)], &Mp4Options { fragment: 25, ..Default::default() }), "video/mp4; codecs=\"utp1\""),
        ("video 320x240 + pcm 48k fmp4, 10 s", build::mp4(&[build::test_pattern_track(1, 320, 240, 25, 250, 25), build::pcm16_track(2, 48_000, 1, &tone, 1920)], &Mp4Options { fragment: 25, ..Default::default() }), "video/mp4; codecs=\"utp1,sowt\""),
    ];
    for (name, file, mime) in &cases {
        let (init, media) = segments(file);
        let best = (0..3).map(|_| cost(&init, &media, mime)).fold(f64::MAX, f64::min);
        println!("LIVEPROFILE {profile} {name}: {best:.3} ms per second of media (best of 3)");
    }
}
