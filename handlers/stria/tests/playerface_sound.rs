// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! PLAYERFACE (LEDGER SR1455): the SOUND's cost, the old Player against the road, by the Player's public API only (the
//! same file runs on the tree before the cut: the budget, C2, is measured old and new alternated in one session).
//! `#[ignore]`: run by name, dev and release, `--ignored --nocapture`.

use std::sync::{Arc, Mutex};

use gneiss_pal::dsp::avsync::ManualTime;
use stria::media::{AudioOut, Player, Tick};
use timeline_core::render::FrameSink;
mod common;
use common::*;

const HZ: u32 = 50;

#[derive(Default)]
struct Dev {
    held: usize,
    consumed: u64,
    cap: usize,
}
#[derive(Clone)]
struct Cap(Arc<Mutex<Dev>>);
impl AudioOut for Cap {
    fn push(&mut self, stereo: &[f32]) -> usize {
        let mut d = self.0.lock().unwrap();
        let n = (stereo.len() / 2).min(d.cap.saturating_sub(d.held));
        d.held += n;
        n * 2
    }
    fn consumed(&self) -> u64 {
        self.0.lock().unwrap().consumed
    }
    fn flush(&mut self) {
        self.0.lock().unwrap().held = 0;
    }
    fn set_paused(&mut self, _: bool) {}
}

struct Sink;
impl FrameSink for Sink {
    fn present(&mut self, _: i64, _: u32, _: u32, rgba: &[u8]) {
        std::hint::black_box(rgba[0]);
    }
}

/// ms of work per second of media: the whole play (open, ticks, the device fed) to Ended.
fn cost(file: &[u8], rate: u32) -> f64 {
    let t0 = std::time::Instant::now();
    let time = ManualTime::new();
    let cap = Cap(Arc::new(Mutex::new(Dev { cap: rate as usize / 2, ..Default::default() })));
    let mut p = Player::open(file.to_vec(), Arc::new(time.clone()), Some(Box::new(cap.clone())), HZ).unwrap();
    let secs = p.info().duration_ns as f64 / 1e9;
    p.play();
    for _ in 0..100_000 {
        if p.tick(&mut Sink) == Tick::Ended {
            break;
        }
        {
            let mut d = cap.0.lock().unwrap();
            let k = (rate / HZ) as usize;
            let k = k.min(d.held);
            d.held -= k;
            d.consumed += k as u64;
        }
        time.advance(1_000_000_000 / HZ as u64);
    }
    t0.elapsed().as_secs_f64() * 1e3 / secs
}

fn wav_stereo(rate: u32, frames: usize) -> Vec<u8> {
    let mut w = stria::nle_export::wav_header(rate, 2, frames as u64).to_vec();
    for i in 0..frames {
        for c in 0..2 {
            let v = (((i * (3 + c)) as f64 * 0.01).sin() * 15000.0) as i16;
            w.extend_from_slice(&v.to_le_bytes());
        }
    }
    w
}

#[test]
#[ignore]
fn playerface_sound_profile() {
    let profile = if cfg!(debug_assertions) { "dev" } else { "release" };
    let tone: Vec<i16> = (0..480_000).map(|i| ((i as f64 * 0.05).sin() * 12000.0) as i16).collect();
    let av = Fixture::pattern(320, 240, 25, 250, 25).pcm16(48_000, 1, &tone);
    let cases: Vec<(&str, Vec<u8>, u32)> = vec![
        ("wav stereo 48k, 10 s", wav_stereo(48_000, 480_000), 48_000),
        ("wav stereo 44.1k, 10 s", wav_stereo(44_100, 441_000), 44_100),
        ("pattern 320x240 + pcm mono 48k mp4, 10 s", av.mp4(), 48_000),
        ("pattern 320x240 + pcm mono 48k mkv, 10 s", av.mkv(), 48_000),
    ];
    for (name, file, rate) in &cases {
        let best = (0..3).map(|_| cost(file, *rate)).fold(f64::MAX, f64::min);
        println!("SOUNDPROFILE {profile} {name}: {best:.3} ms per second of media (best of 3)");
    }
}
