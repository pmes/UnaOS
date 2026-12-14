// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! STRIAEXPORT (SR1365, SR1377): the one file road (A, B, F, K): the streamed MP4 / Matroska parse back to the frames,
//! the times, the sound, the colour and the chapters, and to the same tracks demux_core's one-shot `build::mux` writes of
//! the same units; the stream holds no coded unit.

mod common;
use common::*;

use demux_core::build;
use export_core::{AudioOut, Container, Encoder, Export, H264Encoder, Options};

const TICKS: u64 = 30;

fn chapters() -> Vec<(i64, String, Option<i64>)> {
    vec![(0, String::from("Intro"), None), (400_000_000, String::from("Act 1"), Some(800_000_000))]
}

fn enc() -> H264Encoder {
    H264Encoder::new(26, 10).with_bframes(1)
}

/// The export's movie, streamed.
fn movie(c: Container, audio: AudioOut) -> Vec<u8> {
    let tl = timeline();
    let o = Options { chapters: chapters(), reels: (1, 1), ..opts(Box::new(enc()), audio, c) };
    let (f, _, _) = run(&tl, &mut Synth::default(), o);
    f.get(&format!("movie.{}", c.ext()))
}

/// demux_core's ONE-SHOT file of the same timeline: `render_all`'s frames through a fresh encoder, its PCM as PCM16
/// packets or through a fresh AAC encoder, `build::mux` with the same extras.
fn one_shot(c: Container, audio: AudioOut) -> Vec<u8> {
    let tl = timeline();
    let mut src = Synth::default();
    let mut frames = Collect::default();
    let mut pcm = Collect::default();
    renderer(&tl, &src).render_all(&mut src, &mut frames, Some(&mut pcm)).unwrap();
    let mut e = enc();
    let colour = e.colour((1, 1)).unwrap();
    let mut units = Vec::new();
    for (_, f) in &frames.frames {
        units.extend(e.encode(W, H, f).unwrap());
    }
    units.extend(e.flush().unwrap());
    let v = e.config();
    let spec = build::coded_video_spec(1, v.fourcc, v.config_box, v.config, W as u16, H as u16, tl.tb);
    let video = build::coded_video_track(spec, tl.tb, units.into_iter().map(|u| {
        let (d, p) = u.time.unwrap();
        (u.keyframe, u.data, d, p)
    }));
    let mut x = build::Mp4Extras { chapters: chapters(), ..build::Mp4Extras::default() };
    x.colour.push((1, colour));
    let audio = match audio {
        AudioOut::Aac(k) => {
            let mut a = audio_core::aac::enc::Encoder::new(RATE, 2, k * 1000).unwrap();
            let mut u = a.encode(&pcm.pcm);
            u.extend(a.flush());
            x.edit_lists.push(build::mp4a_edit_list(2, RATE, audio_core::aac::enc::PRIMING, pcm.pcm.len() as u64 / 2));
            build::mp4a_track(2, RATE, 2, &a.asc(), u.into_iter().map(|u| u.data).collect(), k * 1000)
        }
        _ => build::pcm16_track(2, RATE, 2, &pcm.pcm, 1024),
    };
    build::mux(&[video, audio], c, &x).unwrap()
}

/// A: the streamed MP4 and Matroska parse back to the frames, the times, the sound's length, the colour and the chapters.
#[test]
fn striaexport_stream_parses() {
    for c in [Container::Mp4, Container::Mkv] {
        let file = movie(c, AudioOut::Mp4);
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

/// B: the stream parses to the same tracks (sample data, times, flags, sample entries) as demux_core's one-shot of the
/// same units; the bytes differ (the layout).
#[test]
fn striaexport_stream_parses_as_the_one_shot() {
    for c in [Container::Mp4, Container::Mkv] {
        let (s, f) = (movie(c, AudioOut::Mp4), one_shot(c, AudioOut::Mp4));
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

/// F: the streamed AAC track (encoded as the sound comes) is the one-shot's: units, esds (the biggest unit restated),
/// priming edit.
#[test]
fn striaexport_stream_aac_is_the_one_shot_track() {
    let (s, f) = (movie(Container::Mp4, AudioOut::Aac(128)), one_shot(Container::Mp4, AudioOut::Aac(128)));
    let strip = |v: Vec<(Vec<u8>, i64, i64, u64, bool, u64)>| v.into_iter().map(|s| (s.0, s.1, s.2)).collect::<Vec<_>>();
    assert_eq!(strip(samples(&s, 1)), strip(samples(&f, 1)), "the AAC units");
    let (ds, df) = (demux_core::Demuxer::open(s).unwrap(), demux_core::Demuxer::open(f).unwrap());
    assert_eq!(ds.tracks()[1].config, df.tracks()[1].config, "the esds");
    assert_eq!(ds.edit_list(1), df.edit_list(1), "the priming edit");
    assert!(!ds.edit_list(1).is_empty());
}

/// K: the export holds no coded unit, and less than a packet of sound before finish.
#[test]
fn striaexport_stream_holds_no_unit() {
    let tl = timeline();
    let mut src = Synth::default();
    let mut r = renderer(&tl, &src);
    let mut x = Export::new(MemFiles::default(), opts(Box::new(H264Encoder::new(26, 10)), AudioOut::Mp4, Container::Mp4), tl.tb);
    export_core::drive(&mut r, &mut src, &mut x, &mut |_, _| true).unwrap();
    assert!(x.held() < 1024, "under one packet held ({})", x.held());
}
