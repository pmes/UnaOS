// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! PLAYERFACE (LEDGER SR1456): a seek's cost (C3: not above today's), the old Player against the road, by the Player's
//! public API only (the same file runs on the tree before the cut: measured old and new alternated in one session).
//! A seek is timed from `seek` to the first picture shown at the target (the work a person waits for), over targets
//! spread through the file, forward and back. `#[ignore]`: run by name, dev and release, `--ignored --nocapture`.

use std::sync::Arc;

use gneiss_pal::dsp::avsync::ManualTime;
use stria::media::{Player, Tick};
use timeline_core::render::FrameSink;
mod common;
use common::*;

struct Sink(usize);
impl FrameSink for Sink {
    fn present(&mut self, _: i64, _: u32, _: u32, rgba: &[u8]) {
        self.0 += 1;
        std::hint::black_box(rgba[0]);
    }
}

/// ms per seek (best of three passes over the targets), paused: `seek`, then refreshes until a picture is shown.
fn seek_cost(file: &[u8], targets: &[i64]) -> f64 {
    let mut best = f64::MAX;
    for _ in 0..3 {
        let time = ManualTime::new();
        let mut p = Player::open(file.to_vec(), Arc::new(time.clone()), None, 50).unwrap();
        let mut s = Sink(0);
        p.tick(&mut s);
        let t0 = std::time::Instant::now();
        for &t in targets {
            p.seek(t);
            let before = s.0;
            for _ in 0..20 {
                let k = p.tick(&mut s);
                if s.0 > before || k == Tick::Ended {
                    break;
                }
            }
            assert!(s.0 > before, "a picture after the seek to {t}");
        }
        best = best.min(t0.elapsed().as_secs_f64() * 1e3 / targets.len() as f64);
    }
    best
}

fn h264(w: u16, h: u16, frames: u32) -> Vec<u8> {
    use stria::nle_export::{export, AudioOut, H264Encoder};
    let file = pattern_mp4(w, h, 25, frames, 25);
    let mut tl = timeline_core::Timeline::new(25);
    let mut src = stria::nle::Sources::new(&tl);
    src.add(timeline_core::SourceId(0), file).unwrap();
    let d = timeline_core::SourceIndex::duration(&src, timeline_core::SourceId(0)).unwrap();
    let s = tl.add_source("P", d);
    let t = tl.add_track(timeline_core::Kind::Video);
    tl.tracks[t].clips = vec![timeline_core::Clip::new(s, 0, d, 0)];
    let dir = fresh_dir("playerface-seek", &format!("h264-{w}x{h}-{frames}"));
    export(&tl, 0..d, &src, &dir, Box::new(H264Encoder::new(26, 25)), AudioOut::None).unwrap();
    ["video.mp4", "movie.mp4"].iter().find_map(|n| std::fs::read(dir.join(n)).ok()).expect("the exported mp4")
}

#[test]
#[ignore]
fn playerface_seek_profile() {
    let profile = if cfg!(debug_assertions) { "dev" } else { "release" };
    let tone: Vec<i16> = (0..2_880_000).map(|i| ((i as f64 * 0.05).sin() * 12000.0) as i16).collect();
    let cases: Vec<(&str, Vec<u8>, i64)> = vec![
        ("pattern 320x240 + pcm 48k mp4, 60 s", Fixture::pattern(320, 240, 25, 1500, 25).pcm16(48_000, 1, &tone).mp4(), 60),
        ("pattern 1280x720, 10 s", pattern_mp4(1280, 720, 25, 250, 25), 10),
        ("H.264 1280x720, 10 s", h264(1280, 720, 250), 10),
    ];
    for (name, file, secs) in &cases {
        // eleven targets through the file, forward then back, each inside a frame
        let mut targets: Vec<i64> = (0..6).map(|k| k * secs * 1_000_000_000 / 6 + 17_000_000).collect();
        targets.extend((0..5).rev().map(|k| k * secs * 1_000_000_000 / 5 + 33_000_000));
        println!("SEEKPROFILE {profile} {name}: {:.3} ms per seek to its first picture (best of 3, {} targets)", seek_cost(file, &targets), targets.len());
    }
}
