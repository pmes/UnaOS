// SPDX-License-Identifier: LGPL-3.0-or-later
//! NOCUES-VISITED (LEDGER SR1534): a cue-less Matroska opened by its head (`cueless_lazy`) records the Clusters it has
//! walked; a stretch is answered exactly from the record once covered, "not yet" before, never partially. The whole walk
//! (`Demuxer::open_at`) is the oracle: after EVERY walk step, every stretch the record calls Whole holds exactly the walk's
//! pictures and keyframes, on every NOCUES fixture and on a fixture whose pictures reorder ACROSS a Cluster boundary.

mod spans_src;

use demux_core::build::{self, MediaTrack, MkvOptions, SampleSpec, TestPatternPacket, TrackSpec};
use demux_core::walk::Walked;
use demux_core::{Demuxer, Error, OpenOptions};
use spans_src::Src;

fn lazy() -> OpenOptions {
    OpenOptions { cueless_lazy: true, ..Default::default() }
}

fn film(o: &MkvOptions) -> Vec<u8> {
    let pcm: Vec<i16> = (0..480_000).map(|i| ((i as f64 * 0.03).sin() * 9000.0) as i16).collect();
    build::mkv(&[build::test_pattern_track(1, 160, 120, 25, 250, 25), build::pcm16_track(2, 48_000, 1, &pcm, 960)], o)
}

/// 10 s at 25 fps in OPEN GOPs of 4: decode order I3 B0 B1 B2 I7 B4 B5 B6 ... (each keyframe's leading pictures, presented
/// before it, decoded after it), three video blocks a Cluster: [I3 B0 B1] [B2 I7 B4] [B5 B6 I11] ..., so a picture
/// presented before a keyframe sits in the NEXT Cluster (B2 below Cluster 0's I3): a reorder ACROSS a Cluster boundary.
fn reordered() -> Vec<u8> {
    let spec = TrackSpec::test_pattern(1, 32, 24, 25);
    let mut samples = Vec::new();
    for g in 0..63i64 {
        for (k, d) in [(3i64, true), (0, false), (1, false), (2, false)] {
            let i = g * 4 + k;
            samples.push(SampleSpec { data: TestPatternPacket { frame: i as u32, width: 32, height: 24 }.encode(), dts: samples.len() as i64 * 1000, pts: i * 1000, duration: 1000, keyframe: d });
        }
    }
    build::mkv(&[MediaTrack { spec, samples }], &MkvOptions { cluster_blocks: 3, ..MkvOptions::default() })
}

fn fixtures() -> Vec<(&'static str, Vec<u8>)> {
    let d = MkvOptions::default();
    vec![
        ("plain", film(&d)),
        ("unknown-size Clusters", film(&MkvOptions { unknown_size_cluster: true, ..d.clone() })),
        ("unknown-size Segment", film(&MkvOptions { unknown_size_segment: true, ..d.clone() })),
        ("BlockGroups", film(&MkvOptions { block_groups: true, ..d.clone() })),
        ("laced audio", film(&MkvOptions { lace: 4, ..d.clone() })),
        ("no Duration", film(&MkvOptions { duration: false, ..d.clone() })),
        ("small Clusters", film(&MkvOptions { cluster_blocks: 7, ..d.clone() })),
        ("big Clusters", film(&MkvOptions { cluster_blocks: 120, ..d.clone() })),
        ("reordered across Clusters", reordered()),
    ]
}

/// The whole walk's video pictures: (pts ns sorted, keyframe pts ns sorted).
fn oracle(bytes: &[u8]) -> (Vec<i64>, Vec<i64>) {
    let d = Demuxer::open_at(Src::new(bytes.to_vec(), 32 * 1024), OpenOptions::default()).unwrap();
    let ti = d.tracks().iter().position(|t| t.kind == demux_core::TrackKind::Video).unwrap();
    let tb = d.tracks()[ti].timebase;
    let all: Vec<_> = d.try_track_samples(ti).map(|s| s.unwrap()).collect();
    let mut p: Vec<i64> = all.iter().map(|s| tb.to_ns(s.pts)).collect();
    let mut k: Vec<i64> = all.iter().filter(|s| s.keyframe).map(|s| tb.to_ns(s.pts)).collect();
    p.sort_unstable();
    k.sort_unstable();
    (p, k)
}

/// After every one-Cluster step: every stretch the record calls Whole is the walk's, exactly; the covered time only
/// grows; each step adds at most one Cluster; once the walk is done the whole film is the walk's.
fn walks_to_the_walk(name: &str, bytes: &[u8]) -> usize {
    let (pics, keys) = oracle(bytes);
    let mut d = Demuxer::open_indexed_at(Src::new(bytes.to_vec(), 32 * 1024), lazy()).unwrap();
    assert!(d.cueless(), "{name}: opened by its head");
    let end = pics.last().copied().unwrap() + 1;
    assert!(matches!(d.walked(0, end), Walked::NotYet { .. }), "{name}: not yet walked at open");
    assert_eq!(d.walked_times(0, 0, end), None, "{name}: never a partial list");
    let step_ns = 40_000_000;
    let mut covered = i64::MIN;
    let mut steps = 0;
    loop {
        let before = d.walk_held().0;
        let w = d.walk(i64::MAX, 1).unwrap();
        steps += 1;
        assert!(d.walk_held().0 <= before + 1, "{name}: one Cluster a call at most");
        let now = match d.walked(0, i64::MAX) {
            Walked::Whole => i64::MAX,
            Walked::NotYet { at_ns } => at_ns,
        };
        assert!(now >= covered, "{name}: the covered time never goes back ({covered} -> {now})");
        covered = now;
        for a in (0..end).step_by(step_ns as usize / 2) {
            for b in [a + step_ns, a + 7 * step_ns, a + 31 * step_ns] {
                if d.walked(a, b) == Walked::Whole {
                    let want: Vec<i64> = pics.iter().copied().filter(|&p| p >= a && p < b).collect();
                    assert_eq!(d.walked_times(0, a, b).as_deref(), Some(&want[..]), "{name}: pictures in {a}..{b} after {steps} steps");
                    let k: Vec<i64> = keys.iter().copied().filter(|&p| p >= a && p < b).collect();
                    let tb = d.tracks()[0].timebase;
                    let mut got: Vec<i64> = d.walked_keys(0, a, b).unwrap().iter().map(|s| tb.to_ns(s.pts)).collect();
                    got.sort_unstable();
                    assert_eq!(got, k, "{name}: keyframes in {a}..{b} after {steps} steps");
                } else {
                    assert_eq!(d.walked_times(0, a, b), None, "{name}: not yet {a}..{b}: never a partial answer");
                }
            }
        }
        if w == Walked::Whole {
            break;
        }
        assert!(steps < 10_000, "{name}: the walk ends");
    }
    assert_eq!(d.walked_times(0, i64::MIN, i64::MAX).as_deref(), Some(&pics[..]), "{name}: walked whole: every picture is the walk's");
    assert!(d.index_trusted(), "{name}");
    steps
}

#[test]
fn a_walked_stretch_is_the_whole_walk_and_an_unwalked_one_is_not_yet() {
    for (name, f) in fixtures() {
        let steps = walks_to_the_walk(name, &f);
        assert!(steps > 2, "{name}: {steps} steps");
    }
}

#[test]
fn walks_resume_between_seeks_and_plays_on_the_same_open() {
    let f = film(&MkvOptions::default());
    let (pics, _) = oracle(&f);
    let mut walk = Demuxer::open_at(Src::new(f.clone(), 32 * 1024), OpenOptions::default()).unwrap();
    let mut d = Demuxer::open_indexed_at(Src::new(f.clone(), 32 * 1024), lazy()).unwrap();
    let mut i = 0i64;
    while d.walk(i64::MAX, 1).unwrap() != Walked::Whole {
        let t = (i * 1_370_000_000) % 10_000_000_000;
        assert_eq!(d.seek_track(0, t), walk.seek_track(0, t), "a seek to {t} between walk steps");
        for _ in 0..20 {
            let (a, b) = (d.try_next_packet().unwrap(), walk.try_next_packet().unwrap());
            assert_eq!(a.map(|p| (p.track, p.pts, p.data)), b.map(|p| (p.track, p.pts, p.data)), "the packets after it");
        }
        i += 1;
    }
    assert_eq!(d.walked_times(0, i64::MIN, i64::MAX).as_deref(), Some(&pics[..]));
}

/// The reads of one walk step, pinned on the plain fixture: a Cluster and its duration peek.
#[test]
fn a_walk_step_reads_one_cluster() {
    let f = film(&MkvOptions::default());
    let src = Src::new(f, 32 * 1024);
    let mut d = Demuxer::open_indexed_at(src.clone(), lazy()).unwrap();
    let mut per = Vec::new();
    for _ in 0..4 {
        let (c, b) = (src.calls(), src.read());
        d.walk(i64::MAX, 1).unwrap();
        per.push((src.calls() - c, src.read() - b));
    }
    assert_eq!(per, PLAIN_STEPS.to_vec(), "calls and bytes of the first four steps");
    let (c, _) = (src.calls(), src.read());
    d.walk(i64::MAX, 3).unwrap();
    assert!(src.calls() - c <= 3 * per.iter().map(|x| x.0).max().unwrap(), "three loads read three Clusters' worth");
}
const PLAIN_STEPS: [(u64, u64); 4] = [(3, 45_056), (7, 62_976), (7, 62_976), (7, 62_976)]; // SR1681; (2, 65_536) and (6, 67_584) before

/// A Cluster that will not validate stops the walk BY NAME, on this call and every later one (never an endless "not
/// yet"); `index_trusted()` turns false.
#[test]
fn an_invalid_cluster_stops_the_walk_by_name() {
    let mut f = film(&MkvOptions::default());
    let ids: Vec<usize> = f.windows(4).enumerate().filter(|(_, w)| *w == [0x1F, 0x43, 0xB6, 0x75]).map(|(i, _)| i).collect();
    let ts = ids[3] + f[ids[3] + 4..].iter().position(|&b| b == 0xE7).unwrap() + 4;
    f[ts] = 0xE8; // the fourth Cluster's Timestamp ID broken
    let mut d = Demuxer::open_indexed_at(Src::new(f, 32 * 1024), lazy()).unwrap();
    let mut seen = None;
    for _ in 0..10 {
        match d.walk(i64::MAX, 1) {
            Ok(Walked::NotYet { .. }) => {}
            Ok(Walked::Whole) => panic!("walked past a broken Cluster"),
            Err(e) => {
                seen = Some(e);
                break;
            }
        }
    }
    let e = seen.expect("the walk refuses by name");
    assert!(matches!(e, Error::Invalid(m) if m.contains("no Cluster")), "named: {e}");
    assert_eq!(d.walk(i64::MAX, 1), Err(e.clone()), "every later call answers it");
    assert_eq!(d.walk_stopped(), Some(&e));
    assert!(!d.index_trusted());
}

/// A read fault during a walk is the answer; nothing of that Cluster is recorded and the next call reads it again (the
/// walk then ends as the whole walk's).
#[test]
fn a_read_fault_is_the_answer_and_the_walk_goes_on() {
    let f = film(&MkvOptions::default());
    let (pics, _) = oracle(&f);
    let probe = Src::new(f.clone(), 32 * 1024);
    Demuxer::open_indexed_at(probe.clone(), lazy()).unwrap();
    let at = probe.calls() + 1;
    for busy in [false, true] {
        let mut d = Demuxer::open_indexed_at(Src::failing(f.clone(), 32 * 1024, at, busy), lazy()).unwrap();
        let mut faults = 0;
        loop {
            match d.walk(i64::MAX, 1) {
                Ok(Walked::Whole) => break,
                Ok(_) => {}
                Err(Error::Read(_)) => faults += 1,
                Err(e) => panic!("{e}"),
            }
        }
        assert_eq!(faults, 1, "busy={busy}: one fault, answered once");
        assert_eq!(d.walked_times(0, i64::MIN, i64::MAX).as_deref(), Some(&pics[..]), "busy={busy}");
    }
}

/// SR1534: the record of the 2-hour testkit WebM walked to its end: 7,200 Clusters and 180,000 pictures; its heap is the
/// same at any bitrate (pictures, not bytes), pinned here at 1 Mb/s (the cheapest to walk), against the whole walk's
/// 30.2 MB table at 8 Mb/s (spans_heap, SR1531).
#[test]
fn the_two_hour_films_record_is_its_pictures_not_its_bytes() {
    let film = demux_core::testkit::Webm::new(1);
    let mut d = Demuxer::open_indexed_at(film.clone(), lazy()).unwrap();
    while d.walk(i64::MAX, 64).unwrap() != Walked::Whole {}
    let (clusters, held) = d.walk_held();
    assert_eq!(clusters, 7_200);
    assert_eq!(d.walked_times(0, i64::MIN, i64::MAX).map(|v| v.len()), Some(180_000));
    assert_eq!(held, RECORD_HELD, "the record holds {held} B");
    println!("RECORD 2 h: {clusters} Clusters, {held} B held");
}
const RECORD_HELD: usize = 2_016_000;

/// SR1534 / condition 2 (measured by name, release: `cargo test --release -p demux_core --test spans_walk -- --ignored
/// --nocapture`): a seek to the END of the 2-hour 8 Mb/s film on a cue-less open walks the whole film first, at the
/// Player's 4 loads a tick: calls, bytes, wall time, and the longest single tick (a newer seek or close is answered at the
/// next tick, so that is the longest it waits).
#[test]
#[ignore]
fn measure_a_seek_to_the_end_of_the_two_hour_8_mbps_film() {
    use std::sync::atomic::Ordering::Relaxed;
    let film = demux_core::testkit::Webm::new(8);
    let mut d = Demuxer::open_indexed_at(film.clone(), lazy()).unwrap();
    let (c0, b0) = (film.calls.load(Relaxed), film.read.load(Relaxed));
    let t0 = std::time::Instant::now();
    let (mut ticks, mut worst) = (0u64, std::time::Duration::ZERO);
    loop {
        let t = std::time::Instant::now();
        let w = d.walk(i64::MAX, 4).unwrap();
        worst = worst.max(t.elapsed());
        ticks += 1;
        if w == Walked::Whole {
            break;
        }
    }
    let all = t0.elapsed();
    println!(
        "SEEK-TO-END 2 h 8 Mb/s: {} calls, {} B read, {:.2} s walking, {ticks} ticks of 4 loads (at 50 Hz: {:.1} s of ticks), longest tick {:.2} ms, record {:?}",
        film.calls.load(Relaxed) - c0,
        film.read.load(Relaxed) - b0,
        all.as_secs_f64(),
        ticks as f64 / 50.0,
        worst.as_secs_f64() * 1e3,
        d.walk_held()
    );
}

// ---- WALK-LOADS-BY-BYTES (LEDGER SR1550): a walk call bounded by bytes (named tail block) ----

/// SR1550: 60 s of video at 25 fps, a Cluster a second (25 pictures of 20,000 B), the Cluster at 30 s 20 times the rest
/// (400,000 B a picture). Cluster spans in file order.
pub fn unequal() -> (Vec<u8>, Vec<u64>) {
    let mut t = build::test_pattern_track(1, 64, 48, 25, 1_500, 25);
    for (i, s) in t.samples.iter_mut().enumerate() {
        s.data.resize(if (750..775).contains(&i) { 400_000 } else { 20_000 }, 0);
    }
    let f = build::mkv(&[t], &MkvOptions { cluster_blocks: 25, ..MkvOptions::default() });
    let mut d = Demuxer::open_indexed_at(Src::new(f.clone(), usize::MAX), lazy()).unwrap();
    let mut spans = Vec::new();
    let mut at = 0;
    while d.walk(i64::MAX, 1).unwrap() != Walked::Whole {
        spans.push(d.walked_bytes() - at);
        at = d.walked_bytes();
    }
    spans.push(d.walked_bytes() - at);
    spans.retain(|&b| b > 0);
    (f, spans)
}

/// SR1550: `walk_bytes` stops after the Cluster that reaches the budget: every call's bytes are under the budget before
/// its last Cluster (so past it by at most that one Cluster), the 20x Cluster walked in a call of its own once the budget
/// is under it; with no limit (`walk`) the calls are the loads' as before.
#[test]
fn a_walk_call_passes_its_byte_budget_by_at_most_one_cluster() {
    let (f, spans) = unequal();
    let big = *spans.iter().max().unwrap();
    let small = spans[1];
    assert!(big >= 19 * small, "one Cluster about 20 times the rest: {big} vs {small}");
    let budget = 3 * small;
    let mut d = Demuxer::open_indexed_at(Src::new(f.clone(), usize::MAX), lazy()).unwrap();
    let (mut k, mut calls, mut worst_over) = (0usize, 0, 0u64);
    loop {
        let b0 = d.walked_bytes();
        let w = d.walk_bytes(i64::MAX, 64, budget).unwrap();
        let got = d.walked_bytes() - b0;
        // the Clusters this call walked, from the spans in order
        let mut sum = 0;
        let mut last = 0;
        while sum < got {
            last = spans[k];
            sum += last;
            k += 1;
        }
        assert_eq!(sum, got, "whole Clusters");
        assert!(got - last < budget, "call {calls}: {got} B, under the budget before its last Cluster ({last} B)");
        worst_over = worst_over.max(got.saturating_sub(budget));
        calls += 1;
        if w == Walked::Whole {
            break;
        }
    }
    assert!(worst_over <= big, "past the budget by at most one Cluster: {worst_over} B, the largest {big} B");
    let mut e = Demuxer::open_indexed_at(Src::new(f, usize::MAX), lazy()).unwrap();
    let mut whole_calls = 0;
    while e.walk(i64::MAX, 3).unwrap() != Walked::Whole {
        whole_calls += 1;
    }
    println!("WALK-BYTES: {} Clusters ({} B the largest, {} B the rest), budget {budget} B: {calls} calls, past it by at most {worst_over} B; walk(3 loads) {} calls", spans.len(), big, small, whole_calls + 1);
    assert_eq!(e.walked_bytes(), d.walked_bytes(), "the same prefix walked");
}
