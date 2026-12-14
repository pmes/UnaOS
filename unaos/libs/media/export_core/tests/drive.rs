// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! STRIAEXPORT (SR1365): `drive` is `render_all` in time order (D), the interleave is the frame's end, and two-pass
//! holds no film (H).

mod common;
use common::*;

use export_core::{AudioOut, Container, Discard, Export, H264Encoder, Mux, RawSequence};

/// D: at three project rates, `drive` hands the export the same RGBA frames and the byte-equal PCM stream `render_all`
/// makes (the raw stream and the WAV's data are the collector's).
#[test]
fn striaexport_drive_is_render_all() {
    let tl = timeline();
    for rate in [48_000u32, 44_100, 32_000] {
        let mk = |src: &Synth| {
            let end = tl.end_playing();
            timeline_core::render::Renderer::new(&tl, 0..end, src, src, timeline_core::render::Budget::UNBOUNDED, timeline_core::render::Options { rate: Some(rate), proxy: false, raster: None }).unwrap()
        };
        let mut src = Synth::default();
        let mut c = Collect::default();
        let mut pcm = Collect::default();
        mk(&src).render_all(&mut src, &mut c, Some(&mut pcm)).unwrap();
        let files = MemFiles::default();
        let mut src = Synth::default();
        let mut r = mk(&src);
        let mut x = Export::new(files.clone(), opts(Box::new(RawSequence), AudioOut::Wav, Mux::Stream, Container::Mp4), tl.tb);
        export_core::drive(&mut r, &mut src, &mut x, &mut |_, _| true).unwrap();
        x.finish().unwrap();
        let raw: Vec<u8> = c.frames.iter().flat_map(|f| f.1.clone()).collect();
        assert_eq!(files.get("video.rgba"), raw, "{rate}: the frames");
        let wav = files.get("audio.wav");
        let want: Vec<u8> = pcm.pcm.iter().flat_map(|s| s.to_le_bytes()).collect();
        assert_eq!(&wav[44..], &want[..], "{rate}: the PCM, byte for byte");
        assert_eq!(wav[..44], export_core::wav_header(rate, 2, want.len() as u64 / 4), "{rate}: the header");
    }
}

/// The interleave: PCM16 packet k is written after exactly the video frames whose end reaches its end,
/// ceil((k + 1) x 1024 / 1920) of them at 48 kHz and 25 fps.
#[test]
fn striaexport_drive_interleave_is_the_frame_end() {
    let tl = timeline();
    let (f, _, _) = run(&tl, &mut Synth::default(), opts(Box::new(H264Encoder::new(26, 10)), AudioOut::Mp4, Mux::Stream, Container::Mp4));
    let file = f.get("movie.mp4");
    let (v, a) = (samples(&file, 0), samples(&file, 1));
    let full = (30 * 1920) / 1024;
    for (k, s) in a.iter().enumerate().take(full) {
        let before = v.iter().filter(|x| x.5 < s.5).count();
        assert_eq!(before, ((k + 1) * 1024).div_ceil(1920), "packet {k}");
    }
}

/// H: a first pass into `Discard` writes nothing and keeps the per-picture records; the second pass planned from them
/// is the one planned from a first pass that wrote its whole film.
#[test]
fn striaexport_two_pass_holds_no_film() {
    let tl = timeline();
    let pass1 = |files: bool| {
        let enc = H264Encoder::new(26, 10).with_bitrate(300, 25, 1);
        let stats = enc.stats();
        let mut src = Synth::default();
        let mut r = renderer(&tl, &src);
        let o = opts(Box::new(enc), AudioOut::None, if files { Mux::AtFinish } else { Mux::Stream }, Container::Mp4);
        if files {
            let mut x = Export::new(MemFiles::default(), o, tl.tb);
            export_core::drive(&mut r, &mut src, &mut x, &mut |_, _| true).unwrap();
            x.finish().unwrap();
        } else {
            let mut x = Export::new(Discard, o, tl.tb);
            export_core::drive(&mut r, &mut src, &mut x, &mut |_, _| true).unwrap();
            assert_eq!(x.finish().unwrap().files, 1, "Discard: the file counted, nothing kept");
        }
        let v = stats.borrow().clone();
        v
    };
    let (s0, s1) = (pass1(false), pass1(true));
    assert_eq!(s0.len(), 30, "a record a picture");
    assert_eq!(s0, s1, "the records do not depend on the files");
    let pass2 = |stats| {
        let (f, _, _) = run(&tl, &mut Synth::default(), opts(Box::new(H264Encoder::new(26, 10).with_two_pass(300, 25, 1, stats)), AudioOut::None, Mux::Stream, Container::Mp4));
        f.get("video.mp4")
    };
    assert_eq!(pass2(s0), pass2(s1));
}
