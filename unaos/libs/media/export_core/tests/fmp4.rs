// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! STREAM-FMP4 (LEDGER SR1406): the export written as a FRAGMENTED MP4 (`Options::fragmented`) through `drive`.
//! - It holds the progressive export's samples: every unit, its times and its keyframes; the AAC priming shift; no
//!   gapless end (FMP4-GAPLESS-END owed).
//! - It takes an append-only volume.
//! - Stopped by WHY at every unit count of a 4 s export, it is KEPT whole up to its last fragment (Cancelled / Failed,
//!   opened by `Demuxer::open`, the words naming it and its time) or removed (before its first fragment, and on
//!   WriteFailed).

mod common;
use common::*;

use demux_core::build::Sink;
use demux_core::Demuxer;
use export_core::{AudioOut, Container, DriveFail, Encoder, Export, Fail, Files, H264Encoder, PngSequence, Why};
use timeline_core::{Clip, Kind, Timeline};

/// One clip on V1 and A1: 100 ticks (4 s at 25 fps), so the 1 s fragments cut three times.
fn long() -> Timeline {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 200);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    for ti in 0..2 {
        tl.tracks[ti].clips = vec![Clip::new(a, 0, 100, 0)];
    }
    tl
}

/// The outputs that write a muxed MP4: (name, encoder, audio, the muxed file's name).
fn outputs() -> Vec<(&'static str, fn() -> Box<dyn Encoder>, AudioOut, &'static str)> {
    vec![
        ("h264-aac", || Box::new(H264Encoder::new(26, 10)), AudioOut::Aac(128), "movie.mp4"),
        ("h264-pcm", || Box::new(H264Encoder::new(26, 10)), AudioOut::Mp4, "movie.mp4"),
        ("h264", || Box::new(H264Encoder::new(26, 10)), AudioOut::None, "video.mp4"),
        ("png-pcm", || Box::new(PngSequence), AudioOut::Mp4, "audio.mp4"),
    ]
}

fn export(enc: fn() -> Box<dyn Encoder>, audio: AudioOut, fragmented: bool) -> MemFiles {
    let tl = long();
    let mut src = Synth::default();
    let o = export_core::Options { fragmented, ..opts(enc(), audio, Container::Mp4) };
    run(&tl, &mut src, o).0
}

/// The fragmented export holds the progressive export's samples (data, pts, dts, duration, keyframe) on every track.
/// Its AAC track keeps the priming shift but not the gapless end (its edit's duration 0: FMP4-GAPLESS-END owed); the
/// progressive one states it.
#[test]
fn streamfmp4_export_holds_the_progressive_samples() {
    for (name, enc, audio, file) in outputs() {
        let (p, f) = (export(enc, audio, false).get(file), export(enc, audio, true).get(file));
        let (dp, df) = (Demuxer::open(p.clone()).unwrap(), Demuxer::open(f.clone()).unwrap());
        assert_eq!(dp.tracks().len(), df.tracks().len(), "{name}");
        let moofs = f.windows(4).filter(|w| w == b"moof").count();
        println!("{name}: progressive {} B, fragmented {} B, {moofs} fragments", p.len(), f.len());
        assert!(moofs >= 3, "{name}: 4 s in 1 s fragments");
        for i in 0..dp.tracks().len() {
            let strip = |v: Vec<(Vec<u8>, i64, i64, u64, bool, u64)>| v.into_iter().map(|(d, pts, dts, dur, k, _)| (d, pts, dts, dur, k)).collect::<Vec<_>>();
            assert_eq!(strip(samples(&p, i)), strip(samples(&f, i)), "{name}: track {i}");
            let (tp, tf) = (&dp.tracks()[i], &df.tracks()[i]);
            assert_eq!((tp.trim_start_ns, tp.colour.as_ref().map(|c| c.matrix)), (tf.trim_start_ns, tf.colour.as_ref().map(|c| c.matrix)), "{name}: track {i}");
            if name == "h264-aac" && i == 1 {
                assert!(tp.play_ns.is_some() && tf.play_ns.is_none(), "{name}: the progressive edit states the end, the fragmented one cannot");
            }
        }
    }
}

/// Files that refuse any write below a file's end.
#[derive(Clone, Default)]
struct AppendOnly(MemFiles);

struct AppendFile(common::MemFile, u64);

impl Sink for AppendFile {
    type Error = String;
    fn write_at(&mut self, off: u64, bytes: &[u8]) -> Result<(), String> {
        if off != self.1 {
            return Err(format!("write at {off} below the end {}", self.1));
        }
        self.1 += bytes.len() as u64;
        self.0.write_at(off, bytes)
    }
}

impl Files for AppendOnly {
    type Error = String;
    type File = AppendFile;
    fn create(&mut self, name: &str) -> Result<AppendFile, String> {
        Ok(AppendFile(self.0.create(name)?, 0))
    }
    fn remove(&mut self, name: &str) -> Result<(), String> {
        self.0.remove(name)
    }
}

/// The fragmented export takes an append-only volume (every write at the file's end); the progressive one cannot (its
/// mdat size and box sizes are written back).
#[test]
fn streamfmp4_export_takes_an_append_only_volume() {
    for fragmented in [true, false] {
        let tl = long();
        let mut src = Synth::default();
        let mut r = renderer(&tl, &src);
        let files = AppendOnly::default();
        let mut x = Export::new(files.clone(), export_core::Options { fragmented, ..opts(Box::new(H264Encoder::new(26, 10)), AudioOut::Aac(128), Container::Mp4) }, tl.tb);
        export_core::drive(&mut r, &mut src, &mut x, &mut |_, _| true).unwrap();
        let done = x.finish();
        assert_eq!(done.is_ok(), fragmented, "fragmented {fragmented}: {:?}", done.err().map(|e| e.to_string()));
        if fragmented {
            assert!(Demuxer::open(files.0.get("movie.mp4")).is_ok());
        }
    }
}

/// The export stopped by `why` once `at` units were asked (Cancelled: progress false; Failed: the encoder refuses;
/// WriteFailed: a full volume of `cap` bytes): the files, the Left.
fn stopped(why: Why, at: u64, enc: fn() -> Box<dyn Encoder>, audio: AudioOut, cap: usize) -> (MemFiles, export_core::Left) {
    let tl = long();
    let files = MemFiles::default();
    if why == Why::WriteFailed {
        files.1.set(Some(cap));
    }
    let video: Box<dyn Encoder> = if why == Why::Failed { Box::new(FailAt(enc(), at, 0)) } else { enc() };
    let mut src = Synth::default();
    let mut r = renderer(&tl, &src);
    let mut x = Export::new(files.clone(), export_core::Options { fragmented: true, ..opts(video, audio, Container::Mp4) }, tl.tb);
    let e = match export_core::drive(&mut r, &mut src, &mut x, &mut |done, _| why != Why::Cancelled || done < at) {
        Err(e) => e,
        Ok(()) => DriveFail::Export(x.finish().expect_err("the export cannot finish")),
    };
    match (why, &e) {
        (Why::Cancelled, DriveFail::Stopped) | (Why::Failed, DriveFail::Export(Fail::Codec(_))) | (Why::WriteFailed, DriveFail::Export(Fail::Write(_))) => {}
        _ => panic!("{why:?} at {at}: the drive stopped by {e}"),
    }
    let left = x.stop(e.why()).unwrap();
    (files, left)
}

/// Cancelled and Failed at EVERY unit count of the 4 s export: once a fragment is written the movie is KEPT and opens
/// with `Demuxer::open` (no torn fragment: the held one is dropped), its samples a prefix of the whole export's, the
/// words naming it and the time it holds; before that it is removed, as a progressive movie is.
#[test]
fn streamfmp4_stop_keeps_the_movie_whole_up_to_its_last_fragment() {
    for (name, enc, audio, file) in outputs().into_iter().filter(|o| o.0 != "png-pcm") {
        let whole = export(enc, audio, true).get(file);
        let all = samples(&whole, 0);
        let (mut kept, mut removed) = (0, 0);
        for why in [Why::Cancelled, Why::Failed] {
            for at in 1..100u64 {
                let (files, left) = stopped(why, at, enc, audio, 0);
                if left.kept.iter().any(|n| n == file) {
                    kept += 1;
                    let (n, ns) = left.movie.clone().expect("the kept movie named");
                    assert_eq!(n, file);
                    let got = samples(&files.get(file), 0);
                    assert!(!got.is_empty() && got.len() < all.len(), "{name} {why:?} at {at}: {} of {}", got.len(), all.len());
                    let strip = |v: &[(Vec<u8>, i64, i64, u64, bool, u64)]| v.iter().map(|s| (s.0.clone(), s.1, s.4)).collect::<Vec<_>>();
                    assert_eq!(strip(&got), strip(&all[..got.len()]), "{name} {why:?} at {at}: a prefix of the whole export");
                    assert_eq!(ns, got.len() as u64 * 40_000_000, "{name} {why:?} at {at}: the time the fragments hold");
                    assert!(left.words().ends_with(&format!("({file}: the first 0:0{})", ns / 1_000_000_000)), "{}", left.words());
                } else {
                    removed += 1;
                    assert!(left.removed.iter().any(|n| n == file) && left.movie.is_none(), "{name} {why:?} at {at}: {left:?}");
                }
            }
        }
        println!("{name}: kept at {kept} stop points, removed at {removed}");
        assert!(kept > 100 && removed > 20, "{name}: kept {kept}, removed {removed}");
    }
}

/// WriteFailed (the volume full mid-export): everything removed, fragments or not (R139).
#[test]
fn streamfmp4_failed_write_leaves_nothing() {
    for cap in [3_000, 30_000, 60_000] {
        let (files, left) = stopped(Why::WriteFailed, 0, || Box::new(H264Encoder::new(26, 10)), AudioOut::Aac(128), cap);
        assert!(files.names().is_empty(), "cap {cap}: {:?}", files.names());
        let want = match left.written_removed.unwrap_or(0) {
            0 => String::from("nothing was left"),
            b => format!("{} had been written and was removed; nothing was left", fit_core::size(b)), // STRIAEXPORT-FIT (SR1459, ruling c): it says how much it removed
        };
        assert!(left.movie.is_none() && left.words() == want, "cap {cap}: {left:?}");
    }
}
