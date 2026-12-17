// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! DEMUX-READ-SPANS-PLAYER (LEDGER SR1435): the host Player plays a file through its source (`stria::file_at`), opened
//! once (`stria::media_open::Opened`), never read into memory whole. A file opened from its path plays the frames, the
//! levels and the facts of the same file handed over as bytes (MP4, Matroska, a bare WAV); a file that shrinks, grows or
//! is rewritten under the session STOPS it by name with the editor's own sentence (`demux: read failed: ...`): nothing new
//! is presented after the stop and the frame already shown stays up (no blank); a `Busy` read is asked again on the next
//! tick and the stream resumes exactly; a file replaced by a rename keeps playing the file that was opened. Every file
//! lives in a directory this test creates (`tests/common::fresh_dir`).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use gneiss_pal::dsp::avsync::ManualTime;
use gneiss_pal::dsp::audio::AudioDecoder as _;
use gneiss_pal::dsp::demux::{ReadAt, ReadFault};
use gneiss_pal::dsp::video::TestPattern;
use stria::media::{Player, Tick};
use stria::media_open::Opened;
use timeline_core::render::FrameSink;
mod common;
use common::*;

/// Every presented frame: (pts, the counter the pattern carries, its size).
#[derive(Default)]
struct Shown(Vec<(i64, u32, u32, u32)>);
impl FrameSink for Shown {
    fn present(&mut self, pts_ns: i64, w: u32, h: u32, rgba: &[u8]) {
        let n = if w > 0 && h > 0 { TestPattern::read_counter(rgba, w, h).unwrap_or(u32::MAX) } else { u32::MAX };
        self.0.push((pts_ns, n, w, h));
    }
}

/// A movie whose payload outruns the read-ahead (4 s of 48 kHz stereo PCM beside 100 pattern frames), so reads go on
/// while it plays.
fn movie() -> Fixture {
    let pcm: Vec<i16> = (0..48_000 * 2 * 4).map(|i| ((i as f64 * 0.01).sin() * 9000.0) as i16).collect();
    Fixture::pattern(160, 120, 25, 100, 10).pcm16(48_000, 2, &pcm)
}

/// A bare RIFF/WAVE of `secs` seconds, 48 kHz stereo s16 (no container demuxer takes it: the Player's bare door).
fn wav(secs: u32) -> Vec<u8> {
    let frames = 48_000 * secs;
    let pcm: Vec<u8> = (0..frames * 2).flat_map(|i| ((((i * 37) % 50_000) as i32 - 25_000) as i16).to_le_bytes()).collect();
    let mut f = b"RIFF".to_vec();
    f.extend_from_slice(&(36 + pcm.len() as u32).to_le_bytes());
    f.extend_from_slice(b"WAVEfmt ");
    f.extend_from_slice(&16u32.to_le_bytes());
    f.extend_from_slice(&[1, 0, 2, 0]);
    f.extend_from_slice(&48_000u32.to_le_bytes());
    f.extend_from_slice(&192_000u32.to_le_bytes());
    f.extend_from_slice(&[4, 0, 16, 0]);
    f.extend_from_slice(b"data");
    f.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
    f.extend_from_slice(&pcm);
    f
}

fn write(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, bytes).unwrap();
    p
}

fn from_path(path: &Path, time: &ManualTime) -> Player {
    let o = Opened::from_source(stria::file_at::open(path).unwrap()).unwrap();
    Player::open_opened(o, Arc::new(time.clone()), None, 60).unwrap()
}

/// Play `ticks` display periods: what was shown, the meters' peaks, and the last tick.
fn play(p: &mut Player, time: &ManualTime, ticks: usize, mut each: impl FnMut(usize, &mut Player)) -> (Shown, Vec<[f32; 2]>, Tick) {
    let mut shown = Shown::default();
    let mut peaks = Vec::new();
    let mut last = Tick::Idle;
    p.play();
    for i in 0..ticks {
        each(i, p);
        last = p.tick(&mut shown);
        for (_, pk, _) in p.take_levels() {
            peaks.extend(pk);
        }
        if last == Tick::Ended {
            break;
        }
        time.advance(16_666_667);
    }
    (shown, peaks, last)
}

#[test]
fn a_file_played_from_its_path_plays_as_the_same_file_handed_over_as_bytes() {
    let dir = fresh_dir("spans-player", "agree");
    for (name, bytes) in [("m.mp4", movie().mp4()), ("m.mkv", movie().mkv()), ("w.wav", wav(3))] {
        let path = write(&dir, name, &bytes);
        let (tm, ta) = (ManualTime::new(), ManualTime::new());
        let mut mem = Player::open(bytes.clone(), Arc::new(tm.clone()), None, 60).unwrap();
        let mut at = from_path(&path, &ta);
        let (a, b) = (mem.info().clone(), at.info().clone());
        assert_eq!(
            (a.duration_ns, a.width, a.height, &a.video, &a.audio, a.sample_rate, a.channels, &a.bitrate, &a.audio_bitrate, &a.audio_decoder),
            (b.duration_ns, b.width, b.height, &b.video, &b.audio, b.sample_rate, b.channels, &b.bitrate, &b.audio_bitrate, &b.audio_decoder),
            "{name}: the facts"
        );
        let (sm, pm, em) = play(&mut mem, &tm, 400, |_, _| {});
        let (sa, pa, ea) = play(&mut at, &ta, 400, |_, _| {});
        assert_eq!(em, Tick::Ended, "{name}: the bytes play to the end");
        assert_eq!(ea, Tick::Ended, "{name}: the file plays to the end");
        assert_eq!(sm.0, sa.0, "{name}: the same frames");
        assert_eq!(pm, pa, "{name}: the same meters");
        assert!(!pm.is_empty(), "{name}: sound played");
        assert_eq!(at.stopped(), None);
    }
}

/// Shrink `path` after `at` ticks: the session stops by name; nothing new after the stop; the frame on glass stays.
fn stops_by_name(path: &Path, at_tick: usize, change: impl Fn(&Path), want: &str) {
    let time = ManualTime::new();
    let mut p = from_path(path, &time);
    let mut stop_at = None;
    let mut ordinal_at_stop = None;
    let (shown, _, last) = play(&mut p, &time, 300, |i, p| {
        if i == at_tick {
            change(path);
        }
        if stop_at.is_none() && p.stopped().is_some() {
            stop_at = Some(i);
            ordinal_at_stop = Some(p.ordinal());
        }
    });
    assert_eq!(last, Tick::Stopped, "{}: the session stopped, it did not end", path.display());
    assert_eq!(p.stopped(), Some(want), "{}: the editor's sentence", path.display());
    let shown_before = shown.0.len();
    assert!(shown_before > 0, "frames were shown before the change");
    // C2: nothing new after the stop, and the glass is not blanked (no 0x0 / empty present; the last ordinal stands)
    let mut after = Shown::default();
    for _ in 0..30 {
        time.advance(16_666_667);
        assert_eq!(p.tick(&mut after), Tick::Stopped, "every later tick answers Stopped");
    }
    assert!(after.0.is_empty(), "nothing presented after the stop: {:?}", after.0);
    assert!(shown.0.iter().all(|f| f.2 > 0 && f.3 > 0), "no blank frame was presented");
    let at_stop = ordinal_at_stop.expect("the stop was seen before the run ended");
    assert!(at_stop.is_some(), "a frame was on glass at the stop");
    assert_eq!(p.ordinal(), at_stop, "the frame on glass is still the last one shown before the stop");
    p.seek(0);
    assert_eq!(p.tick(&mut after), Tick::Stopped, "a seek does not restart a stopped session");
    assert!(after.0.is_empty());
}

#[test]
fn a_file_that_shrinks_under_the_session_stops_it_by_name() {
    let dir = fresh_dir("spans-player", "shrink");
    let bytes = movie().mp4();
    let n = bytes.len() as u64;
    let path = write(&dir, "m.mp4", &bytes);
    let want = format!("demux: read failed: the file changed since it was opened (length {n} B, now {} B)", n / 2);
    stops_by_name(&path, 20, |p| std::fs::OpenOptions::new().write(true).open(p).unwrap().set_len(n / 2).unwrap(), &want);
}

#[test]
fn a_file_rewritten_in_place_under_the_session_stops_it_by_name() {
    let dir = fresh_dir("spans-player", "rewrite");
    let bytes = movie().mkv();
    let path = write(&dir, "m.mkv", &bytes);
    let rewrite = |p: &Path| {
        let f = std::fs::OpenOptions::new().write(true).open(p).unwrap();
        let t = f.metadata().unwrap().modified().unwrap() + std::time::Duration::from_secs(5);
        f.set_modified(t).unwrap(); // the same length, a new modification time: rewritten in place
    };
    stops_by_name(&path, 20, rewrite, "demux: read failed: the file was rewritten since it was opened");
}

#[test]
fn a_bare_audio_file_that_shrinks_under_the_session_stops_it_by_name() {
    let dir = fresh_dir("spans-player", "bare");
    let bytes = wav(6);
    let n = bytes.len() as u64;
    let path = write(&dir, "w.wav", &bytes);
    let time = ManualTime::new();
    let mut p = from_path(&path, &time);
    let (_, peaks, last) = play(&mut p, &time, 600, |i, _| {
        if i == 10 {
            std::fs::OpenOptions::new().write(true).open(&path).unwrap().set_len(n / 3).unwrap();
        }
    });
    assert!(!peaks.is_empty(), "sound played before the change");
    assert_eq!(last, Tick::Stopped, "the bare session stopped by name, not as an end");
    let want = format!("demux: read failed: the file changed since it was opened (length {n} B, now {} B)", n / 3);
    assert_eq!(p.stopped(), Some(want.as_str()), "the Reader keeps the file's words");
}

#[test]
fn a_file_replaced_by_a_rename_keeps_playing_the_file_that_was_opened() {
    let dir = fresh_dir("spans-player", "rename");
    let bytes = movie().mp4();
    let path = write(&dir, "m.mp4", &bytes);
    let other = write(&dir, "other.mp4", &movie().mkv());
    let clean = {
        let time = ManualTime::new();
        play(&mut from_path(&path, &time), &time, 400, |_, _| {}).0
    };
    let time = ManualTime::new();
    let mut p = from_path(&path, &time);
    let (shown, _, last) = play(&mut p, &time, 400, |i, _| {
        if i == 20 {
            std::fs::rename(&other, &path).unwrap();
        }
    });
    if cfg!(unix) {
        assert_eq!(last, Tick::Ended, "{:?}", p.stopped());
        assert_eq!(shown.0, clean.0, "the opened file, whole");
    }
}

/// A source over bytes that answers `Busy` once, at its `busy_at`-th read.
struct BusyOnce {
    bytes: Vec<u8>,
    calls: AtomicUsize,
    busy_at: usize,
}
impl ReadAt for BusyOnce {
    fn len(&self) -> u64 {
        self.bytes.len() as u64
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<usize, ReadFault> {
        if self.calls.fetch_add(1, Ordering::SeqCst) == self.busy_at {
            return Err(ReadFault::Busy(String::from("try again")));
        }
        self.bytes.read_at(offset, buf)
    }
}

#[test]
fn a_busy_read_is_asked_again_and_the_stream_resumes_exactly() {
    let bytes = movie().mp4();
    let clean = {
        let time = ManualTime::new();
        let mut p = Player::open(bytes.clone(), Arc::new(time.clone()), None, 60).unwrap();
        play(&mut p, &time, 400, |_, _| {}).0
    };
    let src = Arc::new(BusyOnce { bytes: bytes.clone(), calls: AtomicUsize::new(0), busy_at: usize::MAX });
    let opened = Opened::from_source(src.clone()).unwrap();
    let after_open = src.calls.load(Ordering::SeqCst);
    let src2 = Arc::new(BusyOnce { bytes, calls: AtomicUsize::new(0), busy_at: after_open + 3 });
    drop(opened);
    let time = ManualTime::new();
    let mut p = Player::open_opened(Opened::from_source(src2.clone()).unwrap(), Arc::new(time.clone()), None, 60).unwrap();
    let (shown, _, last) = play(&mut p, &time, 400, |_, _| {});
    assert!(src2.calls.load(Ordering::SeqCst) > after_open + 3, "the busy read happened while playing");
    assert_eq!(last, Tick::Ended, "{:?}", p.stopped());
    assert_eq!(shown.0, clean.0, "the same frames, none lost or repeated");
}

/// DEMUX-READ-SPANS-PLAYER (SR1436): the bus opens a file through its source (never `std::fs::read`): a file shrunk
/// under a playing bus session answers ONE `MediaError` carrying the editor's sentence, then nothing for that url (no
/// frame, no blank, no `MediaEnded`).
#[test]
fn the_bus_answers_a_file_failing_under_its_session_with_one_media_error_by_name() {
    use bandy::{SMessage, Synapse};
    use std::time::{Duration, Instant};
    let dir = fresh_dir("spans-player", "bus");
    let bytes = movie().mp4();
    let n = bytes.len() as u64;
    let path = write(&dir, "m.mp4", &bytes);
    let url = format!("file://{}", path.display());
    let synapse = Synapse::new();
    let mut rx = synapse.subscribe();
    let svc = stria::media_bus::MediaService::spawn(synapse.clone(), 120, false);
    synapse.fire(SMessage::PlayMedia { url: url.clone(), title: String::new(), mime: "video/mp4".into() });
    let mut got = Vec::new();
    let mut shrunk = false;
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(20) {
        match rx.try_recv() {
            Ok(m) => {
                let frame = matches!(&m, SMessage::MediaFrame { width, .. } if *width > 0);
                let error = matches!(&m, SMessage::MediaError { .. });
                got.push(m);
                if frame && !shrunk && got.iter().filter(|m| matches!(m, SMessage::MediaFrame { .. })).count() >= 5 {
                    std::fs::OpenOptions::new().write(true).open(&path).unwrap().set_len(n / 2).unwrap();
                    shrunk = true;
                }
                if error {
                    break;
                }
            }
            Err(_) => std::thread::sleep(Duration::from_millis(2)),
        }
    }
    std::thread::sleep(Duration::from_millis(300)); // a stopped session sends nothing more: wait and look
    while let Ok(m) = rx.try_recv() {
        got.push(m);
    }
    drop(svc);
    assert!(shrunk, "frames were shown before the change: {}", got.len());
    let want = format!("demux: read failed: the file changed since it was opened (length {n} B, now {} B)", n / 2);
    let at = got.iter().position(|m| matches!(m, SMessage::MediaError { .. })).expect("a MediaError");
    assert!(matches!(&got[at], SMessage::MediaError { url: u, error } if *u == url && *error == want), "{:?}", got[at]);
    let after: Vec<&SMessage> = got[at + 1..].iter().filter(|m| matches!(m, SMessage::MediaFrame { url: u, .. } | SMessage::MediaEnded { url: u, .. } | SMessage::MediaError { url: u, .. } if *u == url)).collect();
    assert!(after.is_empty(), "nothing for the url after the stop: {after:?}");
    assert!(!got.iter().any(|m| matches!(m, SMessage::MediaFrame { width: 0, .. })), "no blank frame for a video session");
}

// ---- DEMUX-READ-SPANS-PLAYER (LEDGER SR1437): the bare seek keeps today's accuracy and reads only what it needs ----

/// A bare AIFF of `frames` frames, 48 kHz stereo 16-bit big-endian.
fn aiff(frames: u32) -> Vec<u8> {
    let ssnd: Vec<u8> = (0..frames * 2).flat_map(|i| ((((i * 53) % 40_000) as i32 - 20_000) as i16).to_be_bytes()).collect();
    let mut comm = Vec::new();
    comm.extend_from_slice(&2u16.to_be_bytes());
    comm.extend_from_slice(&frames.to_be_bytes());
    comm.extend_from_slice(&16u16.to_be_bytes());
    comm.extend_from_slice(&[0x40, 0x0E, 0xBB, 0x80, 0, 0, 0, 0, 0, 0]); // 48000 as an 80-bit extended
    let mut body = b"AIFF".to_vec();
    body.extend_from_slice(b"COMM");
    body.extend_from_slice(&(comm.len() as u32).to_be_bytes());
    body.extend_from_slice(&comm);
    body.extend_from_slice(b"SSND");
    body.extend_from_slice(&(8 + ssnd.len() as u32).to_be_bytes());
    body.extend_from_slice(&[0; 8]);
    body.extend_from_slice(&ssnd);
    let mut f = b"FORM".to_vec();
    f.extend_from_slice(&(body.len() as u32).to_be_bytes());
    f.extend_from_slice(&body);
    f
}

fn in_tree(rel: &str) -> Vec<u8> {
    std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

/// The bare vectors, one per format and codec route the Player's door takes.
fn bare_vectors() -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("wav pcm", wav(3)),
        ("aiff pcm", aiff(48_000 * 2)),
        ("flac", in_tree("unaos/libs/media/audio_core/tests/data/aac/a01.ref.flac")),
        ("flac (chromium sfx)", in_tree("libs/gneiss_pal/tests/data/chromium/sfx.flac")),
        ("ogg vorbis", in_tree("unaos/libs/media/audio_core/tests/data/vorbis/v01.ogg")),
        ("adts aac", in_tree("unaos/libs/media/audio_core/tests/data/aac/a01.aac")),
        ("mp3 (chromium sfx)", in_tree("libs/gneiss_pal/tests/data/chromium/sfx.mp3")),
    ]
}

/// A source over bytes that counts the bytes it hands out.
struct Counted {
    bytes: Vec<u8>,
    read: AtomicUsize,
}
impl ReadAt for Counted {
    fn len(&self) -> u64 {
        self.bytes.len() as u64
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<usize, ReadFault> {
        let n = self.bytes.read_at(offset, buf)?;
        self.read.fetch_add(n, Ordering::SeqCst);
        Ok(n)
    }
}

#[test]
fn a_bare_seek_is_sample_exact_for_every_format_and_states_its_route() {
    use gneiss_pal::dsp::audio as ac;
    let mut table = Vec::new();
    for (name, bytes) in bare_vectors() {
        let (info, whole) = ac::decode_all(&bytes).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let ch = info.channels as usize;
        let frames = (whole.len() / ch) as u64;
        let src = stria::media_open::BareSrc::new(Arc::new(bytes.clone()));
        let mut routes = Vec::new();
        for target in [0, 7_919, frames / 3, frames * 2 / 3 - 1] {
            let (mut dec, at) = src.open_at_sample(target).unwrap_or_else(|e| panic!("{name} @{target}: {e:?}"));
            assert!(at == target || at == 0, "{name} @{target}: lands on the target or at the top, never between ({at})");
            let mut got = Vec::new();
            let mut buf = vec![0f32; 4096 * ch];
            while got.len() < 4096 * ch {
                let n = dec.next(&mut buf).unwrap();
                if n == 0 {
                    break;
                }
                got.extend_from_slice(&buf[..n * ch]);
            }
            let from = at as usize * ch;
            let want = &whole[from..(from + got.len()).min(whole.len())];
            assert_eq!(&got[..want.len()], want, "{name} @{target}: every sample from {at} is the whole decode's own");
            assert!(!got.is_empty(), "{name} @{target}: something decodes there");
            if target > 0 {
                routes.push(if at == target { "seek" } else { "top" });
            }
        }
        routes.dedup();
        table.push(format!("{name}: codec {:?}, route {}, exact", info.codec, routes.join("/")));
    }
    for l in &table {
        println!("SR1437 seek: {l}");
    }
    // the routes FILEFACTS's predicate promises, pinned where the vector settles it
    for (name, route) in [("wav pcm", "seek"), ("aiff pcm", "seek"), ("flac", "seek"), ("ogg vorbis", "seek")] {
        assert!(table.iter().any(|l| l.starts_with(&format!("{name}:")) && l.contains(&format!("route {route},"))), "{name}: {table:?}");
    }
}

#[test]
fn a_late_bare_seek_reads_what_the_restart_needs_not_the_file_up_to_it() {
    // the bound is pinned on a long file (a 6 s WAV); the in-tree Ogg (26,793 B) is too short to show a bisection's saving
    // (it re-reads pages), so its cost is printed as measured, not bounded
    for (name, bytes, target, bounded) in [("wav pcm", wav(6), 48_000u64 * 5, true), ("ogg vorbis", in_tree("unaos/libs/media/audio_core/tests/data/vorbis/v01.ogg"), 44_100 * 2, false)] {
        let n = bytes.len();
        let src = Arc::new(Counted { bytes, read: AtomicUsize::new(0) });
        let bare = stria::media_open::BareSrc::new(src.clone());
        let (mut dec, at) = bare.open_at_sample(target).unwrap();
        let mut buf = vec![0f32; 4096 * 2];
        let _ = dec.next(&mut buf).unwrap();
        let read = src.read.load(Ordering::SeqCst);
        println!("SR1437 seek cost: {name}: file {n} B, seek to sample {target} landed {at}, read {read} B");
        assert_eq!(at, target, "{name}: through the seek");
        if bounded {
            assert!(read < n / 8, "{name}: {read} B read of {n} B for a seek near the end");
        }
    }
}

#[test]
fn the_player_seeks_a_bare_file_from_its_path_to_the_same_sound_as_bytes() {
    let dir = fresh_dir("spans-player", "bareseek");
    for (name, bytes) in bare_vectors() {
        let path = write(&dir, "f.bin", &bytes);
        let (tm, ta) = (ManualTime::new(), ManualTime::new());
        let mut mem = Player::open(bytes.clone(), Arc::new(tm.clone()), None, 60).unwrap();
        let mut at = from_path(&path, &ta);
        let t = (mem.info().duration_ns / 2) as i64;
        mem.seek(t);
        at.seek(t);
        let (_, pm, em) = play(&mut mem, &tm, 600, |_, _| {});
        let (_, pa, ea) = play(&mut at, &ta, 600, |_, _| {});
        assert_eq!((em, ea), (Tick::Ended, Tick::Ended), "{name}");
        assert_eq!(pm, pa, "{name}: the same meters after the seek");
        assert!(!pa.is_empty(), "{name}: sound after the seek");
    }
}

/// PLAYERFACE (SR1454, C6): the Player's pictures come from the editor's renderer; a transient `Busy` read is "not yet"
/// there too (the road waits, the cursor kept, asked again next refresh), never the stop: a Busy at EACH of the first 60
/// reads after the open (the road's and the sound's alike) plays to Ended with the same frames, none lost or repeated.
#[test]
fn playerface_a_busy_read_anywhere_is_not_yet_on_the_road() {
    let bytes = movie().mp4();
    let clean = {
        let time = ManualTime::new();
        let mut p = Player::open(bytes.clone(), Arc::new(time.clone()), None, 60).unwrap();
        play(&mut p, &time, 400, |_, _| {}).0
    };
    let probe = Arc::new(BusyOnce { bytes: bytes.clone(), calls: AtomicUsize::new(0), busy_at: usize::MAX });
    let after_open = {
        let o = Opened::from_source(probe.clone()).unwrap();
        let n = probe.calls.load(Ordering::SeqCst);
        drop(o);
        n
    };
    for k in 1..=60 {
        let src = Arc::new(BusyOnce { bytes: bytes.clone(), calls: AtomicUsize::new(0), busy_at: after_open + k });
        let time = ManualTime::new();
        let mut p = Player::open_opened(Opened::from_source(src.clone()).unwrap(), Arc::new(time.clone()), None, 60).unwrap();
        let (shown, _, last) = play(&mut p, &time, 400, |_, _| {});
        assert_eq!(last, Tick::Ended, "busy at read {k}: {:?}", p.stopped());
        assert_eq!(shown.0, clean.0, "busy at read {k}: the same frames");
    }
}
