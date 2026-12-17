// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! RENDER-SIZE-FROM-PICTURE (LEDGER SR1538): a video track that states no size (PixelWidth / PixelHeight 0) over a codec a
//! real decoder takes plays at its bitstream's size, in the Player and the editor, where it was refused at open ("no video
//! source to size the frame"). The fixture is made here (the in-tree H.264 encoder, demux_core's build): nothing fetched.

use std::sync::Arc;

use gneiss_pal::dsp::avsync::ManualTime;
use gneiss_pal::dsp::demux::{build, Demuxer, TrackKind};
use stria::media::{Player, Tick};
use timeline_core::render::FrameSink;
mod common;
use common::*;

/// 1 s of the test pattern at 160 x 120 through the H.264 export, remuxed into a Matroska whose video track states 0 x 0.
fn sizeless_h264_mkv() -> Vec<u8> {
    use stria::nle_export::{export, AudioOut, H264Encoder};
    let file = pattern_mp4(160, 120, 25, 25, 25);
    let mut tl = timeline_core::Timeline::new(25);
    let mut src = stria::nle::Sources::new(&tl);
    src.add(timeline_core::SourceId(0), file).unwrap();
    let d = timeline_core::SourceIndex::duration(&src, timeline_core::SourceId(0)).unwrap();
    let s = tl.add_source("P", d);
    let t = tl.add_track(timeline_core::Kind::Video);
    tl.tracks[t].clips = vec![timeline_core::Clip::new(s, 0, d, 0)];
    let dir = fresh_dir("render-size", "h264");
    export(&tl, 0..d, &src, &dir, Box::new(H264Encoder::new(26, 25)), AudioOut::None).unwrap();
    let mp4 = ["video.mp4", "movie.mp4"].iter().find_map(|n| std::fs::read(dir.join(n)).ok()).expect("the exported mp4");
    let d = Demuxer::open(mp4).unwrap();
    let vi = d.tracks().iter().position(|t| t.kind == TrackKind::Video).unwrap();
    let t = &d.tracks()[vi];
    let spec = build::TrackSpec { codec_id: "V_MPEG4/ISO/AVC", ..build::coded_video_spec(1, *b"avc1", Some(*b"avcC"), t.config.clone(), 0, 0, t.timebase) };
    let units: Vec<_> = d.samples().iter().filter(|x| x.track_index == vi).map(|x| (x.keyframe, d.sample_data(x).to_vec(), x.dts, x.pts)).collect();
    let mkv = build::mkv(&[build::coded_video_track(spec, t.timebase, units)], &build::MkvOptions::default());
    let d = Demuxer::open(mkv.clone()).unwrap();
    let v = d.tracks().iter().find(|t| t.kind == TrackKind::Video).expect("a video track");
    assert_eq!((v.width, v.height), (0, 0), "the track states no size");
    mkv
}

#[derive(Default)]
struct Sizes(Vec<(u32, u32)>);
impl FrameSink for Sizes {
    fn present(&mut self, _: i64, w: u32, h: u32, _: &[u8]) {
        self.0.push((w, h));
    }
}

#[test]
fn a_track_that_states_no_size_plays_at_its_pictures_size() {
    let file = sizeless_h264_mkv();
    let time = ManualTime::new();
    let mut p = Player::open(file.clone(), Arc::new(time.clone()), None, 50).expect("the Player opens it (was refused: no video source to size the frame)");
    p.play();
    let mut s = Sizes::default();
    for _ in 0..80 {
        if p.tick(&mut s) == Tick::Ended {
            break;
        }
        time.advance(20_000_000);
    }
    assert_eq!(s.0.len(), 25, "every picture shown");
    assert!(s.0.iter().all(|&x| x == (160, 120)), "at the bitstream's size: {:?}", &s.0[..3]);
    // the editor: the same reel renders at its pictures' size
    let (tl, src) = stria::nle::Sources::from_media("A", &file, 25).unwrap().expect("a reel");
    #[derive(Default)]
    struct Frames(Vec<(u32, u32)>);
    impl stria::nle::RenderSink for Frames {
        fn frame(&mut self, _: i64, w: u32, h: u32, _: &[u8]) {
            self.0.push((w, h));
        }
        fn pcm(&mut self, _: i64, _: u32, _: u16, _: &[f32]) {}
    }
    let mut f = Frames::default();
    stria::nle::render(&tl, 0..tl.end_playing(), &src, &mut f).expect("the editor renders it");
    assert!(!f.0.is_empty() && f.0.iter().all(|&x| x == (160, 120)), "{:?}", &f.0[..f.0.len().min(3)]);
}

/// A hostile size: bounded as the decoders bound it (h264_core refuses a side over 16,384 samples).
#[test]
fn a_hostile_picture_size_sizes_nothing() {
    use stria::nle::{picture_side_bound, PICTURE_SIDE_MAX};
    assert_eq!(PICTURE_SIDE_MAX, 16_384);
    assert_eq!(picture_side_bound(16_384, 16_384), Some((16_384, 16_384)));
    assert_eq!(picture_side_bound(16_385, 120), None);
    assert_eq!(picture_side_bound(160, u32::MAX), None);
    assert_eq!(picture_side_bound(0, 120), None);
}

// ---- MEDIAINFO-SIZE-FROM-PICTURE (LEDGER SR1547): the open's facts show the size it plays at (named tail block) ----

/// SR1547: the Player's `MediaInfo` (the open line, the info panel) for a track stating 0 x 0 shows its first picture's
/// size, the size it plays at (was 0 x 0).
#[test]
fn mediainfo_shows_the_decoded_size_of_a_track_that_states_none() {
    let p = Player::open(sizeless_h264_mkv(), Arc::new(ManualTime::new()), None, 50).expect("the Player opens it");
    let i = p.info();
    assert_eq!((i.width, i.height), (160, 120), "the decoded size, not the stated 0 x 0");
    assert!(i.real_video && i.has_video, "a real decoder took it");
}
