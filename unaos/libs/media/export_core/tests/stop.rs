// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! STRIAEXPORT (SR1377): what a stopped export leaves, by WHY it stopped (the seat's one rule, both faces), for the
//! three causes x {PNG sequence, raw, H.264 MP4, H.264 Matroska, WAV, AAC in MP4}: the person stopped it and a codec
//! refused leave every file whole as it stands (a finished frame's PNG, the raw file's whole frames, the WAV) and remove
//! the muxed movie that has no moov / Tracks; a failed write removes everything the export created.

mod common;
use common::*;

use export_core::{AudioOut, Container, DriveFail, Encoder, Export, Fail, H264Encoder, PngSequence, RawSequence, Why};

/// The six outputs: (name, encoder, audio, container).
fn outputs() -> Vec<(&'static str, fn() -> Box<dyn Encoder>, AudioOut, Container)> {
    vec![
        ("png", || Box::new(PngSequence), AudioOut::None, Container::Mp4),
        ("raw", || Box::new(RawSequence), AudioOut::None, Container::Mp4),
        ("h264-mp4", || Box::new(H264Encoder::new(26, 10)), AudioOut::Mp4, Container::Mp4),
        ("h264-mkv", || Box::new(H264Encoder::new(26, 10)), AudioOut::Mp4, Container::Mkv),
        ("png-wav", || Box::new(PngSequence), AudioOut::Wav, Container::Mp4),
        ("h264-aac", || Box::new(H264Encoder::new(26, 10)), AudioOut::Aac(128), Container::Mp4),
    ]
}

/// One export of the fixture stopped by `why` (Cancelled: progress false after frame 6; Failed: the encoder refuses at
/// frame 7; WriteFailed: a volume of 3000 bytes, the failure met in the drive or at finish, as the faces meet it), then
/// [`Export::stop`] by the cause: the files left, the Left.
fn stopped(why: Why, enc: fn() -> Box<dyn Encoder>, audio: AudioOut, c: Container) -> (MemFiles, export_core::Left) {
    let tl = timeline();
    let files = MemFiles::default();
    if why == Why::WriteFailed {
        files.1.set(Some(3000));
    }
    let video: Box<dyn Encoder> = if why == Why::Failed { Box::new(FailAt(enc(), 6, 0)) } else { enc() };
    let mut src = Synth::default();
    let mut r = renderer(&tl, &src);
    let mut x = Export::new(files.clone(), opts(video, audio, c), tl.tb);
    let e = match export_core::drive(&mut r, &mut src, &mut x, &mut |done, _| why != Why::Cancelled || done < 6) {
        Err(e) => e,
        Ok(()) => DriveFail::Export(x.finish().expect_err("the export cannot finish")),
    };
    match (why, &e) {
        (Why::Cancelled, DriveFail::Stopped) | (Why::Failed, DriveFail::Export(Fail::Codec(_))) | (Why::WriteFailed, DriveFail::Export(Fail::Write(_))) => {}
        _ => panic!("{why:?}: the drive stopped by {e}"),
    }
    assert_eq!(e.why(), why);
    let left = x.stop(e.why()).unwrap();
    (files, left)
}

/// Cancelled and Failed: the whole files stay (and read back), the muxed movie without its moov / Tracks goes.
#[test]
fn striaexport_stop_leaves_the_whole_files() {
    for why in [Why::Cancelled, Why::Failed] {
        for (name, enc, audio, c) in outputs() {
            let (files, left) = stopped(why, enc, audio, c);
            assert_eq!(files.names(), { let mut k = left.kept.clone(); k.sort(); k }, "{why:?} {name}: the files on the volume are the kept ones");
            let muxed = left.removed.iter().chain(left.kept.iter()).filter(|n| n.ends_with(".mp4") || n.ends_with(".mkv")).count();
            assert!(left.kept.iter().all(|n| !n.ends_with(".mp4") && !n.ends_with(".mkv")), "{why:?} {name}: no muxed file without its index is left: {left:?}");
            match name {
                "png" | "png-wav" => {
                    let pngs: Vec<_> = left.kept.iter().filter(|n| n.ends_with(".png")).collect();
                    assert_eq!(pngs.len(), 6, "{why:?} {name}: the six finished frames: {left:?}");
                    for p in pngs {
                        assert!(pixel_core::facts_of(&files.get(p)).is_some(), "{why:?} {name}: {p} reads back as a PNG");
                    }
                }
                "raw" => assert_eq!(files.get("video.rgba").len(), 6 * (W * H * 4) as usize, "{why:?}: six whole raw frames"),
                _ => assert_eq!(muxed, 1, "{why:?} {name}: the movie was begun, and removed: {left:?}"),
            }
            if name == "png-wav" {
                assert!(left.kept.contains(&"audio.wav".to_string()), "{why:?}: the WAV stays");
                let d = demux_core::Demuxer::open_wav(files.get("audio.wav")).unwrap();
                let frames: u64 = d.track_samples(0).map(|s| d.sample_data(s).len() as u64 / 4).sum();
                assert!(frames > 0, "{why:?}: the WAV reads to its end with its header unpatched ({frames} frames)");
            }
            assert_eq!(left.words(), if left.kept.is_empty() { "nothing was left".to_string() } else { format!("{} partial file{} left", left.kept.len(), if left.kept.len() == 1 { "" } else { "s" }) });
        }
    }
}

/// WriteFailed: everything the export created is removed, and the words say how much had been written and that nothing
/// was left (STRIAEXPORT-FIT SR1459, ruling (c): was "nothing was left" alone).
#[test]
fn striaexport_stop_after_a_failed_write_leaves_nothing() {
    for (name, enc, audio, c) in outputs() {
        let (files, left) = stopped(Why::WriteFailed, enc, audio, c);
        assert!(files.names().is_empty(), "{name}: the volume holds nothing of the export: {:?}", files.names());
        assert!(left.kept.is_empty() && !left.removed.is_empty(), "{name}: {left:?}");
        let b = left.written_removed.expect("the bytes the stop removed");
        assert!(b <= 3000, "{name}: {b} bytes on a 3000-byte volume");
        let want = if b > 0 { format!("{} had been written and was removed; nothing was left", fit_core::size(b)) } else { String::from("nothing was left") }; // a file the volume refused before its first byte: nothing had been written
        assert_eq!(left.words(), want, "{name}");
    }
}
