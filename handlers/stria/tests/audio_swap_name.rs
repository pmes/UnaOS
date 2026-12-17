// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! AUDIO-SWAP-NAME-ROAD (LEDGER SR1537): when the road's audio run swaps to the stand-in mid-stream (its decoder refused a
//! packet), the Player's `MediaInfo.audio_decoder` names the stand-in while it plays, and the real decoder again once the
//! run swaps back: the sound's decoder named as the picture's is (`OwnedHost::shown`).

use std::sync::Arc;

use gneiss_pal::dsp::avsync::ManualTime;
use stria::media::{Player, Tick};
use timeline_core::render::FrameSink;
mod common;

struct Drop0;
impl FrameSink for Drop0 {
    fn present(&mut self, _: i64, _: u32, _: u32, _: &[u8]) {}
}

/// 4 s of pattern and PCM16 mono (960 frames a packet); packets `bad` cut to an odd length, which the PCM decoder refuses
/// ("not whole 2-byte frames": a mid-stream refusal; AAC and Opus conceal a damaged packet by design).
fn reel(bad: std::ops::Range<usize>) -> Vec<u8> {
    let tone: Vec<i16> = (0..192_000).map(|i| ((i as f32 * 0.0577).sin() * 9_000.0) as i16).collect();
    let mut f = common::Fixture::pattern(160, 120, 25, 100, 25).pcm16(48_000, 1, &tone);
    for s in &mut f.tracks[1].samples[bad] {
        s.data.truncate(1_001);
    }
    f.mp4()
}

/// Play to the end: each distinct `audio_decoder` MediaInfo showed, in order.
fn names(file: Vec<u8>) -> Vec<String> {
    let time = ManualTime::new();
    let mut p = Player::open(file, Arc::new(time.clone()), None, 50).unwrap();
    p.play();
    let mut seen = vec![p.info().audio_decoder.clone()];
    for _ in 0..400 {
        let t = p.tick(&mut Drop0);
        if seen.last() != Some(&p.info().audio_decoder) {
            seen.push(p.info().audio_decoder.clone());
        }
        if t == Tick::Ended || t == Tick::Stopped {
            break;
        }
        time.advance(20_000_000);
    }
    seen
}

#[test]
fn the_players_audio_decoder_names_the_stand_in_while_it_plays() {
    let clean = names(reel(0..0));
    assert_eq!(clean, vec!["pcm".to_string()], "a clean stream names its decoder only");
    common::log_lines("");
    let swapped = names(reel(80..100));
    println!("AUDIO SWAP names: {swapped:?} log {:?}", common::log_lines("swapped"));
    assert_eq!(swapped, vec!["pcm".to_string(), "stand-in".into(), "pcm".into()], "the stand-in named while it plays, then the real decoder again");
}

