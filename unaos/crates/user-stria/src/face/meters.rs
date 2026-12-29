// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// STRIACUT (SR10301): the meters, moved from the kernel's vplay.rs (STRIAKMETER SR9016, whose own mixing of a crossfade's two
// sides goes: the renderer hands each track's own sum, `PcmSink::track`). The reading is audio_core's `Meter`; the holds,
// the latches and the paint are timeline_core's `MeterHold` and `paint_meters`.

use alloc::vec::Vec;
use audio_core::meter::Meter;
use timeline_core::view::{self, MeterHold, MeterLevel};

#[derive(Default)]
pub struct Meters {
    tracks: Vec<(usize, Meter)>,
    pub hold: MeterHold,
}

impl Meters {
    /// The readings start from silence (the sound opened again); holds and latches stay.
    pub fn open(&mut self) {
        self.tracks.clear();
    }

    /// Track `track`'s own sum, `ch` interleaved at `rate`.
    pub fn push(&mut self, track: usize, rate: u32, ch: usize, pcm: &[i16]) {
        let f: Vec<f32> = pcm.iter().map(|&v| v as f32 / 32768.0).collect();
        let i = match self.tracks.binary_search_by_key(&track, |(t, _)| *t) {
            Ok(i) => i,
            Err(i) => {
                self.tracks.insert(i, (track, Meter::new(rate)));
                i
            }
        };
        self.tracks[i].1.push(&f, ch.max(1));
    }

    pub fn levels(&self) -> Vec<MeterLevel> {
        self.tracks.iter().map(|(t, m)| MeterLevel { track: Some(*t), peak_db: m.peak_db(), rms_db: m.rms_db() }).collect()
    }

    /// One step of the holds, while playing.
    pub fn step(&mut self, fps: Option<u32>) {
        let l = self.levels();
        self.hold.step(Some(&l), view::meter_hold_ticks(fps));
    }
}
