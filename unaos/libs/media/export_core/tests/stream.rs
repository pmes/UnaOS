// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! STRIAEXPORT (SR1365): the streamed road (A, B, F, K) and `abandon` (the seat's condition 4).

mod common;
use common::*;

use export_core::{AudioOut, Container, DriveFail, Export, Fail, H264Encoder, Mux, Options};

const TICKS: u64 = 30;

fn chapters() -> Vec<(i64, String, Option<i64>)> {
    vec![(0, String::from("Intro"), None), (400_000_000, String::from("Act 1"), Some(800_000_000))]
}

fn movie(mux: Mux, c: Container, audio: AudioOut) -> Vec<u8> {
    let tl = timeline();
    let o = Options { chapters: chapters(), reels: (1, 1), ..opts(Box::new(H264Encoder::new(26, 10).with_bframes(1)), audio, mux, c) };
    let (f, _, _) = run(&tl, &mut Synth::default(), o);
    f.get(&format!("movie.{}", c.ext()))
}

/// A: the streamed MP4 and Matroska parse back to the frames, the times, the sound's length, the colour and the chapters.
#[test]
fn striaexport_stream_parses() {
    for c in [Container::Mp4, Container::Mkv] {
        let file = movie(Mux::Stream, c, AudioOut::Mp4);
        let d = demux_core::Demuxer::open(file.clone()).unwrap();
        assert_eq!(d.tracks().len(), 2, "{c:?}");
        let v = samples(&file, 0);
        assert_eq!(v.len() as u64, TICKS, "{c:?}: one sample a frame");
        let keys: Vec<usize> = v.iter().enumerate().filter(|(_, s)| s.4).map(|(i, _)| i).collect();
        assert_eq!(keys, vec![0, 10, 20], "{c:?}: an IDR every 10 frames");
        assert!(v.iter().any(|s| s.1 != s.2) || c == Container::Mkv, "{c:?}: B pictures write composition offsets");
        let a = &d.tracks()[1];
        assert_eq!((a.sample_rate, a.channels), (RATE, 2), "{c:?}");
        let frames: u64 = samples(&file, 1).iter().map(|s| s.0.len() as u64 / 4).sum();
        assert_eq!(frames, TICKS * RATE as u64 / 25, "{c:?}: the range's sound, every frame");
        let ch = if c == Container::Mp4 { demux_core::mp4::chapters(&file) } else { demux_core::mkv::chapters(&file) };
        let want: Vec<_> = if c == Container::Mp4 { chapters().into_iter().map(|(t, s, _)| (t, s, None)).collect() } else { chapters() };
        assert_eq!(ch, want, "{c:?}: the chapters");
        if c == Container::Mp4 {
            assert_eq!(d.tracks()[0].colour, Some(demux_core::colour::Colour { primaries: 1, transfer: 1, ..BT601_LIMITED }), "the file colour, the reels' pair");
        }
    }
}

/// B: the same units through both roads parse to the same tracks (data, times, flags, entries); the bytes differ.
#[test]
fn striaexport_stream_and_at_finish_parse_to_the_same_tracks() {
    for c in [Container::Mp4, Container::Mkv] {
        let (s, f) = (movie(Mux::Stream, c, AudioOut::Mp4), movie(Mux::AtFinish, c, AudioOut::Mp4));
        let (ds, df) = (demux_core::Demuxer::open(s.clone()).unwrap(), demux_core::Demuxer::open(f.clone()).unwrap());
        for i in 0..2 {
            let strip = |v: Vec<(Vec<u8>, i64, i64, u64, bool, u64)>| v.into_iter().map(|s| (s.0, s.1, s.2, s.3, s.4)).collect::<Vec<_>>();
            assert_eq!(strip(samples(&s, i)), strip(samples(&f, i)), "{c:?} track {i}: the samples");
            let (a, b) = (&ds.tracks()[i], &df.tracks()[i]);
            assert_eq!((&a.codec, &a.config, a.width, a.height, a.sample_rate, a.channels, a.colour), (&b.codec, &b.config, b.width, b.height, b.sample_rate, b.channels, b.colour), "{c:?} track {i}: the entry");
        }
        assert_ne!(s, f, "{c:?}: the layouts differ (design §5)");
    }
}

/// F: the streamed AAC track (encoded as the sound comes) is the one-shot's: units, esds, priming edit.
#[test]
fn striaexport_stream_aac_is_the_one_shot_track() {
    let (s, f) = (movie(Mux::Stream, Container::Mp4, AudioOut::Aac(128)), movie(Mux::AtFinish, Container::Mp4, AudioOut::Aac(128)));
    let strip = |v: Vec<(Vec<u8>, i64, i64, u64, bool, u64)>| v.into_iter().map(|s| (s.0, s.1, s.2)).collect::<Vec<_>>();
    assert_eq!(strip(samples(&s, 1)), strip(samples(&f, 1)), "the AAC units");
    let (ds, df) = (demux_core::Demuxer::open(s).unwrap(), demux_core::Demuxer::open(f).unwrap());
    assert_eq!(ds.tracks()[1].config, df.tracks()[1].config, "the esds (the biggest unit restated)");
    assert_eq!(ds.edit_list(1), df.edit_list(1), "the priming edit");
    assert!(!ds.edit_list(1).is_empty());
}

/// K: the streamed export holds no coded unit and less than a packet of sound before finish; the one-shot holds them all.
#[test]
fn striaexport_stream_holds_no_unit() {
    let tl = timeline();
    for (mux, units) in [(Mux::Stream, 0usize), (Mux::AtFinish, TICKS as usize)] {
        let mut src = Synth::default();
        let mut r = renderer(&tl, &src);
        let mut x = Export::new(MemFiles::default(), opts(Box::new(H264Encoder::new(26, 10)), AudioOut::Mp4, mux, Container::Mp4), tl.tb);
        export_core::drive(&mut r, &mut src, &mut x, &mut |_, _| true).unwrap();
        let (u, pcm) = x.held();
        assert_eq!(u, units, "{mux:?}: coded units held");
        if mux == Mux::Stream {
            assert!(pcm < 1024, "{mux:?}: under one packet held ({pcm})");
        }
    }
}

/// Condition 4: a stopped export and a refused one remove every file they created (Stream), and Discard removes nothing.
#[test]
fn striaexport_abandon_removes_what_it_created() {
    let tl = timeline();
    let files = MemFiles::default();
    let mut src = Synth::default();
    let mut r = renderer(&tl, &src);
    let mut x = Export::new(files.clone(), opts(Box::new(H264Encoder::new(26, 10)), AudioOut::Wav, Mux::Stream, Container::Mp4), tl.tb);
    let e = export_core::drive(&mut r, &mut src, &mut x, &mut |done, _| done < 12).unwrap_err();
    assert!(matches!(e, DriveFail::Stopped));
    assert_eq!(files.names(), vec!["audio.wav".to_string(), "video.mp4".to_string()], "the partial files");
    x.abandon().unwrap();
    assert!(files.names().is_empty(), "every created file removed");

    let refused = MemFiles::default();
    let mut src = Synth::default();
    let mut r = renderer(&tl, &src);
    let mut x = Export::new(refused.clone(), opts(Box::new(H264Encoder::new(26, 10)), AudioOut::Aac(600), Mux::Stream, Container::Mp4), tl.tb);
    let e = export_core::drive(&mut r, &mut src, &mut x, &mut |_, _| true).unwrap_err();
    assert!(matches!(e, DriveFail::Export(Fail::Codec(export_core::Codec::AacCap { .. }))), "{e}");
    x.abandon().unwrap();
    assert!(refused.names().is_empty());

    let mut src = Synth::default();
    let mut r = renderer(&tl, &src);
    let mut x = Export::new(export_core::Discard, opts(Box::new(H264Encoder::new(26, 10)), AudioOut::Mp4, Mux::Stream, Container::Mp4), tl.tb);
    let _ = export_core::drive(&mut r, &mut src, &mut x, &mut |done, _| done < 5);
    x.abandon().unwrap();
}
