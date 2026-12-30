// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! PLAYERFACE stage 5 (LEDGER SR1457): the LIVE (MSE) golden, recorded FROM THE OLD PLAYER before the live session moves
//! onto the editor's renderer, never regenerated from the new path (C1). Each scenario feeds fragmented-MP4 segments through
//! the `MediaSourceFeed`, plays on a manual 60 Hz clock and records: the frames (ordinal, pts, size, md5), the ticks with
//! whether the Player waits (run-length), the clock at each hold, the heard PCM (md5 per second) and the meters.
//! Record (only from the old Player): `PLAYERFACE_LIVE_RECORD=1 cargo test -p stria --test playerface_live`.
#[path = "../../../unaos/libs/test_fetch.rs"]
mod test_fetch;

use std::fmt::Write as _;
use std::sync::{Arc, Mutex};

use gneiss_pal::dsp::audio::md5::md5;
use gneiss_pal::dsp::avsync::ManualTime;
use gneiss_pal::dsp::demux::build::{self, Mp4Options};
use gneiss_pal::dsp::demux::fragment::Op;
use stria::media::{AudioOut, Player, Tick};
use stria::media_source::MediaSourceFeed;
use timeline_core::render::FrameSink;
mod common;

const PERIOD_NS: u64 = 16_666_667;

fn hex(d: [u8; 16]) -> String {
    d.iter().map(|b| format!("{b:02x}")).collect()
}

#[derive(Default)]
struct Dev {
    held: Vec<f32>,
    heard: Vec<f32>,
    consumed: u64,
    paused: bool,
}
#[derive(Clone)]
struct Cap(Arc<Mutex<Dev>>);
impl AudioOut for Cap {
    fn push(&mut self, stereo: &[f32]) -> usize {
        let mut d = self.0.lock().unwrap();
        let room = 48_000usize.saturating_sub(d.held.len());
        let n = stereo.len().min(room) / 2 * 2;
        d.held.extend_from_slice(&stereo[..n]);
        n
    }
    fn consumed(&self) -> u64 {
        self.0.lock().unwrap().consumed
    }
    fn flush(&mut self) {
        self.0.lock().unwrap().held.clear();
    }
    fn set_paused(&mut self, paused: bool) {
        self.0.lock().unwrap().paused = paused;
    }
}
impl Cap {
    /// One 60 Hz period of playing: 800 frames at 48 kHz, or what is held; nothing while paused.
    fn play(&self) {
        let mut d = self.0.lock().unwrap();
        if d.paused {
            return;
        }
        let k = 1600.min(d.held.len());
        let played: Vec<f32> = d.held.drain(..k).collect();
        d.heard.extend(played);
        d.consumed += (k / 2) as u64;
    }
}

struct Rgba<'a>(&'a mut Vec<String>);
impl FrameSink for Rgba<'_> {
    fn present(&mut self, pts_ns: i64, w: u32, h: u32, rgba: &[u8]) {
        self.0.push(format!("{pts_ns} {w}x{h} {}", hex(md5(rgba))));
    }
}

fn fmp4_segments(file: &[u8]) -> (Vec<u8>, Vec<Vec<u8>>) {
    let (mut p, mut init, mut media) = (0, Vec::new(), Vec::<Vec<u8>>::new());
    while p + 8 <= file.len() {
        let size = u32::from_be_bytes([file[p], file[p + 1], file[p + 2], file[p + 3]]) as usize;
        let bx = &file[p..p + size];
        match &file[p + 4..p + 8] {
            b"ftyp" | b"moov" => init.extend_from_slice(bx),
            b"moof" => media.push(bx.to_vec()),
            b"mdat" => media.last_mut().expect("moof before mdat").extend_from_slice(bx),
            _ => {}
        }
        p += size;
    }
    (init, media)
}

fn op(o: Op) -> Vec<u8> {
    let mut b = Vec::new();
    o.encode(&mut b);
    b
}

/// One live session's recording.
struct Session {
    p: Player,
    time: ManualTime,
    cap: Option<Cap>,
    feed: MediaSourceFeed,
    ticks: Vec<(String, u32)>,
    frames: Vec<String>,
    levels: Vec<String>,
}

impl Session {
    fn open(init: Vec<u8>, first: Vec<u8>, mime: &str, sound: bool) -> Session {
        let mut feed = MediaSourceFeed::new();
        feed.push_records(&op(Op::AddSourceBuffer { mime: mime.into() }));
        feed.push_records(&op(Op::Append { sb: 0, bytes: init }));
        feed.push_records(&op(Op::Append { sb: 0, bytes: first }));
        let time = ManualTime::new();
        let cap = sound.then(|| Cap(Arc::new(Mutex::new(Dev::default()))));
        let aout: Option<Box<dyn AudioOut>> = cap.clone().map(|c| Box::new(c) as Box<dyn AudioOut>);
        let mut p = Player::open_live(feed.demuxer().unwrap(), Arc::new(time.clone()), aout, 60).expect("the live session opens");
        p.refresh_live(feed.demuxer().unwrap(), feed.duration_ns(), feed.ended());
        p.play();
        Session { p, time, cap, feed, ticks: Vec::new(), frames: Vec::new(), levels: Vec::new() }
    }
    fn refresh(&mut self) {
        self.p.refresh_live(self.feed.demuxer().unwrap(), self.feed.duration_ns(), self.feed.ended());
    }
    fn append(&mut self, seg: Vec<u8>) {
        self.feed.push_records(&op(Op::Append { sb: 0, bytes: seg }));
        self.refresh();
    }
    fn end(&mut self) {
        self.feed.push_records(&op(Op::EndOfStream { error: 0 }));
        self.refresh();
    }
    /// `n` refreshes (or to Ended); the ticks run-length with `W` where the Player waits.
    fn run(&mut self, n: usize) -> bool {
        for _ in 0..n {
            let mut shown = Vec::new();
            let t = self.p.tick(&mut Rgba(&mut shown));
            for s in shown {
                self.frames.push(format!("f {} {s}", self.p.ordinal().map_or("-".into(), |o| o.to_string())));
            }
            for (t0, peaks, rms) in self.p.take_levels() {
                for (i, (pk, r)) in peaks.iter().zip(&rms).enumerate() {
                    self.levels.push(format!("l {} {:?} {:?} {:?} {:?}", t0 + i as i64 * 50_000_000, pk[0], pk[1], r[0], r[1]));
                }
            }
            let k = format!("{t:?}{}", if self.p.waiting() { "W" } else { "" });
            match self.ticks.last_mut() {
                Some((x, n)) if *x == k => *n += 1,
                _ => self.ticks.push((k, 1)),
            }
            if t == Tick::Ended {
                return true;
            }
            if let Some(c) = &self.cap {
                c.play();
            }
            self.time.advance(PERIOD_NS);
        }
        false
    }
    fn mark(&mut self, out: &mut String, what: &str) {
        writeln!(out, "at {what}: clock {} waiting {}", self.p.clock_ns(), self.p.waiting()).unwrap();
    }
    fn finish(self, out: &mut String) {
        writeln!(out, "frames {}", self.frames.len()).unwrap();
        for f in &self.frames {
            writeln!(out, "{f}").unwrap();
        }
        if let Some(c) = &self.cap {
            let d = c.0.lock().unwrap();
            writeln!(out, "heard {} frames", d.heard.len() / 2).unwrap();
            for (k, chunk) in d.heard.chunks(96_000).enumerate() {
                let b: Vec<u8> = chunk.iter().flat_map(|x| x.to_le_bytes()).collect();
                writeln!(out, "p {k} {}", hex(md5(&b))).unwrap();
            }
        }
        writeln!(out, "levels {}", self.levels.len()).unwrap();
        for l in &self.levels {
            writeln!(out, "{l}").unwrap();
        }
        writeln!(out, "ticks {}", self.ticks.iter().map(|(t, n)| format!("{t}x{n}")).collect::<Vec<_>>().join(" ")).unwrap();
    }
}

fn tone(n: usize) -> Vec<i16> {
    (0..n).map(|i| ((i as f64 * 0.05).sin() * 12000.0) as i16).collect()
}

/// Every live scenario, in order: the golden's whole text.
fn record() -> String {
    let mut out = String::from("# PLAYERFACE LIVE golden (LEDGER SR1457): the OLD Player's live (MSE) session, recorded before it moves. Never regenerated from the new path.\n");
    // 1: a video stream, 1 s appended: the hold at the buffered end, the next second, endOfStream
    let file = build::mp4(&[build::test_pattern_track(1, 160, 120, 25, 50, 25)], &Mp4Options { fragment: 25, ..Default::default() });
    let (init, media) = fmp4_segments(&file);
    let mut s = Session::open(init.clone(), media[0].clone(), "video/mp4; codecs=\"utp1\"", false);
    writeln!(out, "== video fmp4, one second, then the next, then endOfStream").unwrap();
    s.run(90);
    s.mark(&mut out, "the buffered end");
    s.append(media[1].clone());
    s.run(10);
    s.end();
    s.run(120);
    s.mark(&mut out, "the end");
    s.finish(&mut out);
    // 2: a picture and sound (pcm 48 kHz mono) through a device: the hold holds the device too
    let av = build::mp4(&[build::test_pattern_track(1, 160, 120, 25, 50, 25), build::pcm16_track(2, 48_000, 1, &tone(96_000), 1920)], &Mp4Options { fragment: 25, ..Default::default() });
    let (init, media) = fmp4_segments(&av);
    let mut s = Session::open(init.clone(), media[0].clone(), "video/mp4; codecs=\"utp1,sowt\"", true);
    writeln!(out, "== video + pcm fmp4, one second, then the next, then endOfStream").unwrap();
    s.run(90);
    s.mark(&mut out, "the buffered end");
    s.append(media[1].clone());
    s.run(10);
    s.end();
    s.run(150);
    s.mark(&mut out, "the end");
    s.finish(&mut out);
    // 3: everything appended, then a seek back while live (before endOfStream), then endOfStream
    let (init, media) = fmp4_segments(&file);
    let mut s = Session::open(init, media[0].clone(), "video/mp4; codecs=\"utp1\"", false);
    s.append(media[1].clone());
    writeln!(out, "== video fmp4, both seconds, a seek back to 0.5 s while live, then endOfStream").unwrap();
    s.run(40);
    s.p.seek(500_000_000);
    s.run(30);
    s.mark(&mut out, "after the seek");
    s.end();
    s.run(120);
    s.mark(&mut out, "the end");
    s.finish(&mut out);
    out
}

fn golden_path() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/playerface-live.txt")
}

#[test]
fn playerface_live_golden_old_player() {
    let got = record();
    let path = golden_path();
    if std::env::var("PLAYERFACE_LIVE_RECORD").is_ok_and(|v| v == "1") {
        std::fs::write(&path, &got).unwrap();
        test_fetch::skipped("it was told to write its record, not to judge by it");
        return;
    }
    let want = std::fs::read_to_string(&path).expect("tests/golden/playerface-live.txt (record it from the OLD Player: PLAYERFACE_LIVE_RECORD=1)");
    let (g, w): (Vec<&str>, Vec<&str>) = (got.lines().collect(), want.lines().collect());
    let first = g.iter().zip(&w).position(|(a, b)| a != b).or((g.len() != w.len()).then_some(g.len().min(w.len())));
    assert!(first.is_none(), "the live Player differs from its golden at line {:?}:\n got: {:?}\nwant: {:?}", first.map(|i| i + 1), first.and_then(|i| g.get(i)), first.and_then(|i| w.get(i)));
}

/// PLAYERFACE (SR1457, PLAYER-GAP-RULE, decided): a GAP between buffered ranges STALLS, as HTML does: the clock holds at the
/// gap's start, the picture holds its frame, `waiting` is true, the sound is silent; an append that fills the gap resumes
/// it; every frame is shown once and in order. (The old Player ran its clock through a gap, padding silence.)
#[test]
fn playerface_live_a_gap_stalls_until_it_is_filled() {
    let file = build::mp4(&[build::test_pattern_track(1, 160, 120, 25, 75, 25)], &Mp4Options { fragment: 25, ..Default::default() });
    let (init, media) = fmp4_segments(&file);
    assert_eq!(media.len(), 3);
    let mut s = Session::open(init, media[0].clone(), "video/mp4; codecs=\"utp1\"", false);
    s.append(media[2].clone()); // seconds 0-1 and 2-3 buffered: a one-second hole at 1 s
    assert_eq!(s.feed.model.buffered(), vec![(0, 1_000_000_000), (2_000_000_000, 3_000_000_000)]);
    s.run(150);
    assert!(s.p.waiting(), "held at the gap");
    let held = s.p.clock_ns();
    assert!((1_000_000_000 - PERIOD_NS as i64..=1_000_000_000 + PERIOD_NS as i64).contains(&held), "the clock holds at the gap's start, within a refresh: {held}");
    assert_eq!(s.frames.len(), 25, "frames 0-24, then the hold");
    s.run(30);
    assert_eq!(s.p.clock_ns(), held, "the clock does not move in the gap");
    s.append(media[1].clone()); // the hole filled
    s.run(10);
    assert!(!s.p.waiting(), "resumed once the gap is filled");
    s.end();
    assert!(s.run(240), "ended after endOfStream");
    let ords: Vec<String> = s.frames.iter().map(|f| f.split(' ').nth(1).unwrap().to_string()).collect();
    assert_eq!(ords, (0..75).map(|k| k.to_string()).collect::<Vec<_>>(), "every frame once, in order, across the gap");
}

/// PLAYERFACE (SR1457): the bus says a live session's stall: `MediaWaiting { waiting: true }` once when it holds at its
/// buffered end, `{ waiting: false }` once when an append lets it play on; then the frames to `MediaEnded` after
/// endOfStream. Additive: every other message is as before.
#[test]
fn playerface_live_the_bus_says_waiting_then_playing() {
    use bandy::{SMessage, Synapse};
    use std::io::Write as _;
    use std::time::{Duration, Instant};
    let file = build::mp4(&[build::test_pattern_track(1, 160, 120, 25, 50, 25)], &Mp4Options { fragment: 25, ..Default::default() });
    let (init, media) = fmp4_segments(&file);
    let dir = common::fresh_dir("playerface-live", "bus");
    let journal = dir.join("ms.journal");
    let mut j = op(Op::AddSourceBuffer { mime: "video/mp4; codecs=\"utp1\"".into() });
    j.extend(op(Op::Append { sb: 0, bytes: init }));
    j.extend(op(Op::Append { sb: 0, bytes: media[0].clone() }));
    std::fs::write(&journal, &j).unwrap();
    let url = format!("mediasource:{}", journal.display());
    let synapse = Synapse::new();
    let mut rx = synapse.subscribe();
    stria::media_source::journals_in(&dir); // SR2018: said by the program around the browser
    let _svc = stria::media_bus::MediaService::spawn(synapse.clone(), 60, false);
    synapse.fire(SMessage::PlayMedia { url: url.clone(), title: String::new(), mime: "video/mp4".into() });
    let (mut got, mut fed, t0) = (Vec::new(), false, Instant::now());
    while t0.elapsed() < Duration::from_secs(20) {
        match rx.try_recv() {
            Ok(m) => {
                let waiting = matches!(&m, SMessage::MediaWaiting { waiting: true, .. });
                let end = matches!(&m, SMessage::MediaEnded { .. } | SMessage::MediaError { .. });
                if !matches!(m, SMessage::MediaFrame { .. }) {
                    got.push(m);
                }
                if waiting && !fed {
                    fed = true;
                    let mut f = std::fs::OpenOptions::new().append(true).open(&journal).unwrap();
                    f.write_all(&op(Op::Append { sb: 0, bytes: media[1].clone() })).unwrap();
                    f.write_all(&op(Op::EndOfStream { error: 0 })).unwrap();
                }
                if end {
                    break;
                }
            }
            Err(_) => std::thread::sleep(Duration::from_millis(2)),
        }
    }
    let says: Vec<String> = got
        .iter()
        .filter_map(|m| match m {
            SMessage::MediaWaiting { url: u, waiting } if *u == url => Some(format!("waiting {waiting}")),
            SMessage::MediaEnded { url: u, .. } if *u == url => Some("ended".into()),
            SMessage::MediaError { error, .. } => Some(format!("error {error}")),
            _ => None,
        })
        .collect();
    assert_eq!(says, vec!["waiting true", "waiting false", "ended"], "{got:?}");
}
