// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! NOCUES-PLAYER (LEDGER SR1535): the Player opens a cue-less Matroska by its head and plays from the walk (media/walkgate.rs,
//! demux_core::walk through `nle::Sources::walk_source`). The oracle is the WHOLE walk (bytes in hand, `Player::open`: a
//! memory open, every Cluster read at open): ordinals and pts of every picture shown must be its own.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Arc;

use gneiss_pal::dsp::avsync::ManualTime;
use gneiss_pal::dsp::demux::{ReadAt, ReadFault};
use stria::media::{Player, Tick};
use stria::media_open::Opened;
use timeline_core::render::FrameSink;
use timeline_core::{SourceId, SourceIndex};
mod common;
use common::*;

const HZ: u32 = 50;
const PERIOD_NS: u64 = 20_000_000;

#[derive(Default)]
struct Shown(Vec<i64>);
impl FrameSink for Shown {
    fn present(&mut self, pts_ns: i64, _w: u32, _h: u32, _rgba: &[u8]) {
        self.0.push(pts_ns);
    }
}

/// A file through a source that counts its reads; optionally Busy once at the `busy_at`-th read.
struct Src {
    b: Vec<u8>,
    calls: AtomicU64,
    busy_at: AtomicU64,
}
impl ReadAt for Src {
    fn len(&self) -> u64 {
        self.b.len() as u64
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<usize, ReadFault> {
        let c = self.calls.fetch_add(1, Relaxed) + 1;
        if c == self.busy_at.load(Relaxed) {
            return Err(ReadFault::Busy("asked again".into()));
        }
        let o = (offset as usize).min(self.b.len());
        let n = buf.len().min(self.b.len() - o);
        buf[..n].copy_from_slice(&self.b[o..o + n]);
        Ok(n)
    }
}
fn src(b: &[u8]) -> Arc<Src> {
    Arc::new(Src { b: b.to_vec(), calls: Default::default(), busy_at: AtomicU64::new(u64::MAX) })
}

/// 60 s of test pattern at 25 fps, no Cues (the fixture's Matroska writes none).
fn long_mkv() -> Vec<u8> {
    Fixture::pattern(160, 120, 25, 1_500, 25).mkv()
}

/// The Player through the lazy door (`Opened::from_source`) or the whole walk (`Player::open`, bytes in hand).
fn lazy(file: &[u8], time: &ManualTime) -> Player {
    Player::open_opened(Opened::from_source(src(file)).expect("opens"), Arc::new(time.clone()), None, HZ).expect("plays")
}
fn whole(file: &[u8], time: &ManualTime) -> Player {
    Player::open(file.to_vec(), Arc::new(time.clone()), None, HZ).expect("plays")
}

/// Tick until a picture is shown (at most `n` ticks): (its ordinal, its pts, ticks taken, the waiting edges seen).
fn first_shown(p: &mut Player, time: &ManualTime, n: usize) -> (Option<u64>, Option<i64>, usize, Vec<bool>) {
    let mut edges = Vec::new();
    let mut was = p.waiting();
    for k in 0..n {
        let mut s = Shown::default();
        let t = p.tick(&mut s);
        if p.waiting() != was {
            was = p.waiting();
            edges.push(was);
        }
        if t == Tick::Stopped {
            return (None, None, k + 1, edges);
        }
        if let Some(&pts) = s.0.last() {
            return (p.ordinal(), Some(pts), k + 1, edges);
        }
        if !p.waiting() {
            time.advance(PERIOD_NS);
        }
    }
    (None, None, n, edges)
}

/// SR1528's probe made a test: the road's picture times over a cue-less source are "not yet" (None, never the 10 of the
/// first Cluster as if they were the film's) before the walk, and the whole walk's 50 after it.
#[test]
fn a_cueless_reel_answers_not_yet_until_walked_then_the_whole_walks_pictures() {
    let file = Fixture::pattern(320, 240, 25, 50, 25).pcm16(48_000, 1, &vec![0i16; 96_000]).mkv();
    let mut o = Opened::from_source(src(&file)).unwrap();
    let (_, s) = stria::nle::Sources::from_opened("P", &mut o).unwrap();
    assert!(s.walks(SourceId(0)), "a cue-less Matroska through the file door walks");
    assert_eq!(s.picture_times(SourceId(0), 0, 2_000_000_000), None, "not walked: not yet, never a partial list");
    assert_eq!(s.take_unwalked(SourceId(0)), Some(2_000_000_000), "the ask past the walk is noted on the reel");
    assert_eq!(s.take_unwalked(SourceId(0)), None, "taken once");
    let mut steps = 0;
    while s.walk_source(SourceId(0), i64::MAX, 1).unwrap().0 != gneiss_pal::dsp::demux::walk::Walked::Whole {
        steps += 1;
        assert!(steps < 100);
    }
    let mut ob = Opened::from_bytes(file.clone()).unwrap();
    let (_, sb) = stria::nle::Sources::from_opened("P", &mut ob).unwrap();
    let want = sb.picture_times(SourceId(0), 0, 2_000_000_000).unwrap();
    assert_eq!(want.len(), 50);
    assert_eq!(s.picture_times(SourceId(0), 0, 2_000_000_000), Some(want), "walked: the whole walk's pictures");
}

/// A seek far past the walk: the Player waits (`waiting()`, MediaWaiting's word: one edge each way), walks a bounded number of
/// Clusters a tick, then shows exactly the whole walk's picture (ordinal and pts).
#[test]
fn a_far_seek_waits_while_it_walks_then_shows_the_whole_walks_picture() {
    let file = long_mkv();
    let target = 55_000_000_000;
    let tw = ManualTime::new();
    let mut w = whole(&file, &tw);
    w.seek(target);
    w.play();
    let want = first_shown(&mut w, &tw, 50);
    assert!(want.1.is_some(), "the whole walk shows a picture");
    let tl = ManualTime::new();
    let mut p = lazy(&file, &tl);
    let open = p.walk_measure().expect("a cue-less open walks");
    p.seek(target);
    p.play();
    let got = first_shown(&mut p, &tl, 400);
    let m = p.walk_measure().unwrap();
    println!("FAR SEEK 60 s fixture: open {open:?}, seek walked {} ticks / {} Clusters, most a tick {}; shown after {} ticks", m.0 - open.0, m.1 - open.1, m.2, got.2);
    assert_eq!((got.0, got.1), (want.0, want.1), "the shown picture's ordinal and pts are the whole walk's");
    assert_eq!(got.3, vec![true, false], "MediaWaiting both edges, once each");
    assert!(got.2 >= 2, "it waited at least one tick");
    assert!(m.2 <= stria::media::WALK_LOADS_MAX, "a tick walks at most WALK_LOADS_MAX Clusters");
}

/// A newer seek replaces the target (the far walk is not finished first); a seek inside the walk shows at once.
#[test]
fn a_newer_seek_replaces_the_walks_target() {
    let file = long_mkv();
    let tl = ManualTime::new();
    let mut p = lazy(&file, &tl);
    p.seek(55_000_000_000);
    p.play();
    assert_eq!(p.tick(&mut Shown::default()), Tick::Idle);
    assert!(p.waiting(), "waiting for the far walk");
    p.seek(1_000_000_000);
    let got = first_shown(&mut p, &tl, 5);
    let tw = ManualTime::new();
    let mut w = whole(&file, &tw);
    w.seek(1_000_000_000);
    w.play();
    let want = first_shown(&mut w, &tw, 5);
    assert!(!p.waiting());
    assert_eq!((got.0, got.1), (want.0, want.1), "the newer seek's picture, the whole walk's");
    assert!(got.2 <= 2, "shown without waiting for the far walk ({} ticks)", got.2);
}

/// Condition 4: a Cluster that will not validate stops playback BY NAME; the wait ends.
#[test]
fn an_invalid_cluster_stops_the_wait_by_name() {
    let mut file = long_mkv();
    // break the Timestamp element ID (0xE7) at the start of a Cluster past the first stretch (~30 s in)
    let ids: Vec<usize> = file.windows(4).enumerate().filter(|(_, w)| *w == [0x1F, 0x43, 0xB6, 0x75]).map(|(i, _)| i).collect();
    let c = ids[ids.len() / 2];
    let ts = (c + 4..c + 16).find(|&i| file[i] == 0xE7).expect("the Cluster's Timestamp");
    file[ts] = 0x00;
    let tl = ManualTime::new();
    let mut p = lazy(&file, &tl);
    p.seek(55_000_000_000);
    p.play();
    let got = first_shown(&mut p, &tl, 400);
    assert_eq!(got.1, None, "nothing past an invalid Cluster is shown");
    let why = p.stopped().expect("stopped by name, never an endless wait");
    assert!(why.contains("walking the file"), "{why}");
    assert!(!p.waiting(), "the wait ended");
}

/// Condition 5: a Busy read during the walk is asked again (within BUSY_RETRIES): the picture is the whole walk's.
#[test]
fn a_busy_read_in_the_walk_is_asked_again() {
    let file = long_mkv();
    let s = src(&file);
    let o = Opened::from_source(s.clone()).unwrap();
    let tl = ManualTime::new();
    let mut p = Player::open_opened(o, Arc::new(tl.clone()), None, HZ).unwrap();
    s.busy_at.store(s.calls.load(Relaxed) + 3, Relaxed);
    p.seek(30_000_000_000);
    p.play();
    let got = first_shown(&mut p, &tl, 400);
    assert_eq!(p.stopped(), None);
    assert!(s.calls.load(Relaxed) > s.busy_at.load(Relaxed), "the Busy read was met (and asked again)");
    let tw = ManualTime::new();
    let mut w = whole(&file, &tw);
    w.seek(30_000_000_000);
    w.play();
    assert_eq!((got.0, got.1), { let x = first_shown(&mut w, &tw, 50); (x.0, x.1) });
}

/// WALK-LOADS-BY-TIME: the loads of a tick from the last walk's time per Cluster, the share, the bounds.
#[test]
fn the_walks_loads_follow_its_measured_time() {
    use stria::media::{walk_loads, WALK_LOADS_FIRST, WALK_LOADS_MAX, WALK_SHARE_PLAYING_NS as PLAY, WALK_SHARE_WAITING_NS as WAIT};
    assert_eq!(walk_loads(0, WAIT), WALK_LOADS_FIRST, "no measure yet");
    assert_eq!(walk_loads(833_000, WAIT), 12, "SR1534's 3.33 ms / 4 loads: 12 Clusters in 10 ms");
    assert_eq!(walk_loads(833_000, PLAY), 2, "while playing: 2 Clusters in 2 ms");
    assert_eq!(walk_loads(50_000_000, WAIT), 1, "at least one");
    assert_eq!(walk_loads(1_000, WAIT), WALK_LOADS_MAX, "bounded above");
}

// ---- measures (#[ignore], run by name in release; the figures go in docs/dev/evidence/wave36-seat/nocues/) ----

/// The Player's open on the testkit 2-hour WebM (no Cues) at 8 and 32 Mb/s: calls, bytes and ms; then (8 Mb/s) a seek to
/// its end: ticks waited, seconds of ticks at 50 Hz, the CPU, the most Clusters a tick walked.
#[test]
#[ignore]
fn measure_the_players_open_and_far_seek_on_the_two_hour_films() {
    for mbps in [8u64, 32] {
        let film = demux_core::testkit::Webm::new(mbps);
        let t0 = std::time::Instant::now();
        let o = Opened::from_source(film.clone()).unwrap();
        let time = ManualTime::new();
        let mut p = Player::open_opened(o, Arc::new(time.clone()), None, HZ).unwrap();
        let ms = t0.elapsed().as_secs_f64() * 1e3;
        println!("OPEN 2 h {mbps} Mb/s: {} calls, {} B, {ms:.1} ms, walk {:?}", film.calls.load(Relaxed), film.read.load(Relaxed), p.walk_measure());
        if mbps != 8 {
            continue;
        }
        let end = p.info().duration_ns as i64 - 1_000_000_000;
        let (c0, b0, m0) = (film.calls.load(Relaxed), film.read.load(Relaxed), p.walk_measure().unwrap());
        p.seek(end);
        p.play();
        let t1 = std::time::Instant::now();
        let (mut ticks, mut worst) = (0u64, std::time::Duration::ZERO);
        loop {
            let t = std::time::Instant::now();
            let mut s = Shown::default();
            let r = p.tick(&mut s);
            worst = worst.max(t.elapsed());
            ticks += 1;
            if !s.0.is_empty() || r == Tick::Stopped || ticks > 100_000 {
                break;
            }
            if !p.waiting() {
                time.advance(PERIOD_NS);
            }
        }
        let m = p.walk_measure().unwrap();
        println!(
            "SEEK-TO-END 2 h 8 Mb/s: {ticks} ticks (at 50 Hz: {:.1} s), {:.2} s CPU, longest tick {:.2} ms, {} Clusters walked, most a tick {}, longest walk call {:.2} ms, {} calls {} B, stopped {:?}",
            ticks as f64 / 50.0,
            t1.elapsed().as_secs_f64(),
            worst.as_secs_f64() * 1e3,
            m.1 - m0.1,
            m.2,
            m.3 as f64 / 1e6,
            film.calls.load(Relaxed) - c0,
            film.read.load(Relaxed) - b0,
            p.stopped()
        );
    }
}

/// Condition (a): the 8 Mb/s 2-hour film played from its start for 30 s of ticks: the lazy Player never waits, and its
/// presented / dropped / repeated are the whole walk's (`open_at`'s, the old door); the longest walk-ahead tick printed.
#[test]
#[ignore]
fn measure_play_from_the_start_never_waits_and_is_never_later() {
    // a PLAYABLE cue-less film at 8 Mb/s: the test pattern, each picture padded to 40,000 B (8 Mb/s at 25 fps), 60 s (the
    // testkit's 2-hour WebM carries generated bytes no VP9 decoder takes: it measures the walk, not playback)
    let mut f = Fixture::pattern(320, 240, 25, 1_500, 25);
    for s in f.tracks[0].samples.iter_mut() {
        s.data.resize(40_000, 0);
    }
    let file = f.mkv();
    let film = src(&file);
    let run = |p: &mut Player, time: &ManualTime| {
        p.play();
        let (mut waited, mut worst) = (0u32, std::time::Duration::ZERO);
        for _ in 0..1_450 {
            let t = std::time::Instant::now();
            p.tick(&mut Shown::default());
            worst = worst.max(t.elapsed());
            waited += p.waiting() as u32;
            time.advance(PERIOD_NS);
        }
        println!("RUN stopped {:?} ordinal {:?} clock {}", p.stopped(), p.ordinal(), p.clock_ns());
        (p.stats(), waited, worst)
    };
    log_lines("");
    let tl = ManualTime::new();
    let mut p = Player::open_opened(Opened::from_source(film.clone()).unwrap(), Arc::new(tl.clone()), None, HZ).unwrap();
    let lazy = run(&mut p, &tl);
    let tw = ManualTime::new();
    let mut w = whole(&file, &tw);
    let old = run(&mut w, &tw);
    for l in log_lines("[STRIA]").iter().filter(|l| !l.contains("open:")).take(12) {
        println!("LOG {l}");
    }
    println!("PLAY 29 s of a 60 s 8 Mb/s cue-less film: lazy {:?} waited {} ticks longest tick {:.2} ms walk {:?}; open_at {:?} longest tick {:.2} ms", lazy.0, lazy.1, lazy.2.as_secs_f64() * 1e3, p.walk_measure(), old.0, old.2.as_secs_f64() * 1e3);
    assert!(lazy.0.presented > 700, "it played");
    assert_eq!(lazy.1, 0, "never waits while playing from the start");
    assert_eq!((lazy.0.presented, lazy.0.dropped, lazy.0.repeated), (old.0.presented, old.0.dropped, old.0.repeated));
}

// ---- WALK-LOADS-BY-BYTES (LEDGER SR1550): the far seek over unequal Clusters (named tail block) ----

/// SR1550: 60 s at 25 fps, a Cluster every 30 pictures, the Cluster at 25 (pictures 750..780) 20 times the rest: the
/// file, and that Cluster's bytes and a small one's (as the fixture lays them, about 30 x 400,000 and 30 x 20,000).
fn unequal_mkv() -> (Vec<u8>, u64, u64) {
    let mut f = Fixture::pattern(64, 48, 25, 1_500, 25);
    for (i, s) in f.tracks[0].samples.iter_mut().enumerate() {
        s.data.resize(if (750..780).contains(&i) { 400_000 } else { 20_000 }, 0);
    }
    (f.mkv(), 30 * 400_000, 30 * 20_000)
}

/// SR1550: a far seek past the 20x Cluster walks it in calls that pass their byte budget by at most that one Cluster, and
/// no call passes the waiting share by more than that one Cluster's time (at the walk's own measured time per byte).
#[test]
fn a_far_seek_over_unequal_clusters_passes_the_share_by_at_most_one_cluster() {
    let (file, big, small) = unequal_mkv();
    let time = ManualTime::new();
    let mut p = Player::open_opened(Opened::from_source(src(&file)).unwrap(), Arc::new(time.clone()), None, HZ).unwrap();
    let m0 = p.walk_measure().unwrap();
    p.seek(55_000_000_000);
    p.play();
    let mut ticks = 0u64;
    loop {
        let mut s = Shown::default();
        let r = p.tick(&mut s);
        ticks += 1;
        if !s.0.is_empty() || r == Tick::Stopped || ticks > 10_000 {
            break;
        }
        if !p.waiting() {
            time.advance(PERIOD_NS);
        }
    }
    let m = p.walk_measure().unwrap();
    let (over, most, all_b, all_ns) = p.walk_bytes_measure().unwrap();
    let big_ns = (big as u128 * all_ns as u128 / all_b.max(1) as u128) as u64;
    println!(
        "WALK-BYTES far seek: {ticks} ticks, {} Clusters, most a tick {}, longest call {:.2} ms (share {:.0} ms, the 20x Cluster {:.2} ms at the walk's {:.3} ns/B), most bytes a call {most}, past a budget by at most {over} B (the 20x Cluster {big} B, a small one {small} B)",
        m.1 - m0.1, m.2, m.3 as f64 / 1e6, stria::media::WALK_SHARE_WAITING_NS as f64 / 1e6, big_ns as f64 / 1e6, all_ns as f64 / all_b.max(1) as f64
    );
    assert!(p.ordinal().is_some() || p.stopped().is_none(), "the seek landed");
    assert!(over <= big + small, "past the byte budget by at most one Cluster: {over} B");
    assert!(m.3 <= stria::media::WALK_SHARE_WAITING_NS + big_ns, "no call past the share by more than the 20x Cluster's time: {} ns, share + {big_ns} ns", m.3);
}
