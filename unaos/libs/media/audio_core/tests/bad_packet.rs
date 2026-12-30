// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VORBIS-BAD-PACKET-TIME (LEDGER SR1581): a damaged Vorbis packet inside Matroska / WebM costs its own time, never the time
//! of what follows it: the sound after it stays where the clean file has it, and the stream is as long as its info says.

use audio_core::container::open_demuxed;
use audio_core::{Codec, Pcm};
use demux_core::Demuxer;

const FILM: &[u8] = include_bytes!("../../demux_core/tests/data/wpt/test-av-384k-44100Hz-1ch-320x240-30fps-10kfr.webm");

/// The whole sound of channel 0, and the frames the info states.
fn play(bytes: Vec<u8>, from: Option<u64>) -> (Vec<f32>, u64, u64) {
    let mut s = open_demuxed(Demuxer::open(bytes).unwrap()).unwrap();
    assert_eq!(s.info().codec, Codec::Vorbis);
    let at = from.map_or(0, |t| s.seek(t).unwrap().unwrap().sample);
    let (mut pcm, mut out) = (Pcm::default(), Vec::new());
    while s.block(&mut pcm).unwrap() {
        out.extend_from_slice(&pcm.flt[0][..pcm.frames]);
    }
    (out, s.info().frames.unwrap(), at)
}

/// Frames `clean` leads `got` by over their last `n` frames before the end of `clean`: the shift at which they are equal.
fn shift(clean: &[f32], got: &[f32]) -> Option<i64> {
    let tail = &clean[clean.len() - 8192..clean.len() - 4096];
    assert!(tail.iter().any(|v| v.abs() > 1e-3), "the tail is not silence");
    (-4096..=4096i64).find(|d| {
        let at = clean.len() as i64 - 8192 - d;
        at >= 0 && got.get(at as usize..at as usize + 4096).is_some_and(|g| g == tail)
    })
}

#[test]
fn a_damaged_packet_costs_its_own_time_only() {
    let d = Demuxer::open(FILM.to_vec()).unwrap();
    let i = d.tracks().iter().position(|t| t.codec == demux_core::Codec::Vorbis).unwrap();
    let units: Vec<_> = d.track_samples(i).copied().collect();
    let (clean, frames, _) = play(FILM.to_vec(), None);
    assert_eq!(clean.len() as u64, frames);
    let rate = d.tracks()[i].sample_rate as f64;
    let mut wrong = Vec::new();
    for k in [20usize, 40, 60] {
        // the packet-type bit set (not an audio packet), and the packet two in a row
        for run in [1usize, 2] {
            let mut b = FILM.to_vec();
            for u in &units[k..k + run] {
                b[u.offset as usize] |= 1;
            }
            let (got, said, _) = play(b.clone(), None);
            let lead = shift(&clean, &got);
            println!("packet {k} x{run}: {} frames played, info says {said}, clean {}; the tail is early by {lead:?} frames ({:.1} ms)", got.len(), clean.len(), lead.unwrap_or(0) as f64 * 1000.0 / rate);
            if got.len() != clean.len() || said != frames || lead != Some(0) {
                wrong.push((k, run, got.len(), said, lead));
            }
            // a seek past the damage lands where a play from the top has it
            let t = clean.len() as u64 - 9000;
            let (after, _, at) = play(b, Some(t));
            println!("  a seek to {t} says it lands at {at}; {} frames follow of {}", after.len(), clean.len() as u64 - at.min(clean.len() as u64));
            if after[..] != clean[at as usize..] {
                wrong.push((k, run, after.len(), at, None));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}
