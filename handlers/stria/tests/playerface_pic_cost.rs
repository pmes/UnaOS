// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! PLAYERFACE-BUDGET (LEDGER SR1504): the Player's per-picture work under a profiler, by the public API only (the same
//! file runs on the tree before the cut, built in its own target dir). `#[ignore]`: run under callgrind by name.

use std::sync::Arc;

use gneiss_pal::dsp::avsync::ManualTime;
use stria::media::{Player, Tick};
use timeline_core::render::FrameSink;
mod common;
use common::*;

struct Sink;
impl FrameSink for Sink {
    fn present(&mut self, _: i64, _: u32, _: u32, rgba: &[u8]) {
        std::hint::black_box(rgba[0]);
    }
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
    let dir = fresh_dir("playerface-pic-cost", &format!("h264-{w}x{h}-{frames}"));
    export(&tl, 0..d, &src, &dir, Box::new(H264Encoder::new(26, 25)), AudioOut::None).unwrap();
    ["video.mp4", "movie.mp4"].iter().find_map(|n| std::fs::read(dir.join(n)).ok()).expect("the exported mp4")
}

/// Every picture of `file` played through the Player (a 50 Hz manual clock, no sound).
fn play(file: &[u8]) -> u32 {
    let time = ManualTime::new();
    let mut p = Player::open(file.to_vec(), Arc::new(time.clone()), None, 50).unwrap();
    p.play();
    let mut n = 0;
    for _ in 0..10_000 {
        match p.tick(&mut Sink) {
            Tick::Presented => n += 1,
            Tick::Ended => break,
            _ => {}
        }
        time.advance(20_000_000);
    }
    n
}

#[test]
#[ignore]
fn playerface_pic_cost_pattern_720p() {
    assert_eq!(play(&pattern_mp4(1280, 720, 25, 25, 25)), 25);
}

#[test]
#[ignore]
fn playerface_pic_cost_h264_720p() {
    // PICCOST_FILE: the fixture read from there (written there when absent), so a profiled run measures playing only
    let f = match std::env::var("PICCOST_FILE") {
        Ok(path) => std::fs::read(&path).unwrap_or_else(|_| {
            let f = h264(1280, 720, 25);
            std::fs::write(&path, &f).unwrap();
            f
        }),
        Err(_) => h264(1280, 720, 25),
    };
    let t0 = std::time::Instant::now();
    assert_eq!(play(&f), 25);
    eprintln!("played in {:?}", t0.elapsed());
}

/// The fixture `PICCOST_CASE` names (cached as a file under `PICCOST_DIR`): `pattern-720p`, `pattern-1080p`, `h264-720p`,
/// `h264-1080p`, 50 pictures each.
fn fixture() -> Vec<u8> {
    let case = std::env::var("PICCOST_CASE").expect("PICCOST_CASE");
    let dir = std::path::PathBuf::from(std::env::var("PICCOST_DIR").expect("PICCOST_DIR"));
    let path = dir.join(format!("{case}.mp4"));
    if let Ok(f) = std::fs::read(&path) {
        return f;
    }
    let f = match case.as_str() {
        "pattern-720p" => pattern_mp4(1280, 720, 25, 50, 25),
        "pattern-1080p" => pattern_mp4(1920, 1080, 25, 50, 25),
        "h264-720p" => h264(1280, 720, 50),
        "h264-1080p" => h264(1920, 1080, 50),
        c => panic!("no case {c}"),
    };
    std::fs::write(&path, &f).unwrap();
    f
}

/// The per-picture steady state of ONE fixture in its own process (no other road or Player beside it): ms per picture
/// after the first, the Player's RGBA sink.
#[test]
#[ignore]
fn playerface_pic_cost_steady() {
    let f = fixture();
    let time = ManualTime::new();
    let mut p = Player::open(f, Arc::new(time.clone()), None, 25).unwrap();
    p.play();
    let (mut n, mut t1) = (0u32, std::time::Instant::now());
    for _ in 0..10_000 {
        match p.tick(&mut Sink) {
            Tick::Presented => {
                n += 1;
                if n == 1 {
                    t1 = std::time::Instant::now();
                }
            }
            Tick::Ended => break,
            _ => {}
        }
        time.advance(40_000_000);
    }
    println!("PICSTEADY {:.3}", t1.elapsed().as_secs_f64() * 1e3 / (n - 1) as f64);
}
