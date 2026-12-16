// SPDX-License-Identifier: LGPL-3.0-or-later
//! TABLE-CALLERS (LEDGER SR1487): `dsp::audio_track::Timing::of` reads a track's first pts through demux_core's
//! `first_pts` (TABLE-FIRST-PTS SR1486), so a PAGED table (whose `track_samples` is EMPTY) gives the gapless facts the
//! whole table gives: every audio track of every fixture (AAC vectors, an AAC and a PCM track beside video, an edit list
//! moving the media start before 0), paged == whole.

use std::sync::Arc;

use gneiss_pal::dsp::audio_track::Timing;
use gneiss_pal::dsp::demux::build::{self, Mp4Options};
use gneiss_pal::dsp::demux::{Demuxer, OpenOptions, ReadAt, ReadFault, TrackKind};

struct Src(Vec<u8>);
impl ReadAt for Src {
    fn len(&self) -> u64 {
        self.0.len() as u64
    }
    fn read_at(&self, off: u64, buf: &mut [u8]) -> Result<usize, ReadFault> {
        let o = off as usize;
        let n = buf.len().min(32 * 1024).min(self.0.len().saturating_sub(o));
        buf[..n].copy_from_slice(&self.0[o..o + n]);
        Ok(n)
    }
}

fn fixtures() -> Vec<(String, Vec<u8>)> {
    let mut v = Vec::new();
    for n in ["m01", "m04", "m10"] {
        let p = format!("{}/../../unaos/libs/media/audio_core/tests/data/aac/{n}.m4a", env!("CARGO_MANIFEST_DIR"));
        v.push((format!("{n}.m4a"), std::fs::read(&p).unwrap_or_else(|e| panic!("{p}: {e}"))));
    }
    let video = || build::test_pattern_track(1, 32, 24, 25, 50, 10);
    let pcm: Vec<i16> = (0..48_000).map(|i| (i % 500) as i16).collect();
    let audio = || build::pcm16_track(2, 48_000, 1, &pcm, 960);
    v.push(("pcm beside video".into(), build::mp4(&[video(), audio()], &Mp4Options { chunk: 3, ..Default::default() })));
    v.push(("pcm, media start moved before 0".into(), build::mp4(&[video(), audio()], &Mp4Options { edits: vec![(2, 0, 960)], ..Default::default() })));
    v.push(("pcm, an empty edit first".into(), build::mp4(&[video(), audio()], &Mp4Options { edits: vec![(2, 500, 0)], ..Default::default() })));
    v
}

#[test]
fn the_gapless_facts_of_a_paged_table_are_the_whole_tables() {
    let mut n = 0;
    for (name, f) in fixtures() {
        let whole = Demuxer::open(f.clone()).unwrap();
        let paged = Demuxer::open_at(Arc::new(Src(f)), OpenOptions { paged_table: true, ..Default::default() }).unwrap();
        assert!(paged.paged() && paged.samples().is_empty(), "{name}");
        for t in whole.tracks().iter().filter(|t| t.kind == TrackKind::Audio) {
            assert_eq!(Timing::of(&paged, t), Timing::of(&whole, t), "{name}: track {}", t.id);
            n += 1;
        }
    }
    assert!(n >= 6, "{n} audio tracks compared");
}
