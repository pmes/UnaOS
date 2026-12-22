// SPDX-License-Identifier: LGPL-3.0-or-later
//! DEMUX-MKV-NOCUES (LEDGER SR1474 / SR1475): a Matroska / WebM without Cues, opened with `OpenOptions::cueless_lazy`,
//! opens by its head and finds its Clusters as they are visited; the whole walk (`Demuxer::open_at`) is the oracle: the
//! packets from the start and from every seek are the walk's, byte for byte, on every fixture (Cluster sizes known and
//! unknown, Segment size unknown, BlockGroups, laced audio, no Duration, a lying Duration, a Cluster ID planted in a
//! payload). A file WITH Cues opens exactly as before, in calls and packets.

mod spans_src;

use std::sync::Arc;

use demux_core::build::{self, MkvOptions};
use demux_core::{Demuxer, OpenOptions};
use spans_src::Src;

fn lazy() -> OpenOptions {
    OpenOptions { cueless_lazy: true, ..Default::default() }
}

/// 10 s: 25 fps pattern (a keyframe a second) and 48 kHz mono PCM in 960-sample units, `pcm` overriding the tone.
fn film(o: &MkvOptions, pcm: Option<Vec<i16>>) -> Vec<u8> {
    let pcm = pcm.unwrap_or_else(|| (0..480_000).map(|i| ((i as f64 * 0.03).sin() * 9000.0) as i16).collect());
    build::mkv(&[build::test_pattern_track(1, 160, 120, 25, 250, 25), build::pcm16_track(2, 48_000, 1, &pcm, 960)], o)
}

type P = (u32, i64, i64, u64, bool, u64, Vec<u8>);
fn packets(d: &mut Demuxer, n: usize) -> Vec<P> {
    let mut v = Vec::new();
    while v.len() < n {
        match d.try_next_packet().unwrap() {
            Some(p) => v.push((p.track, p.pts, p.dts, p.duration, p.keyframe, p.discard_ns, p.data)),
            None => break,
        }
    }
    v
}

fn fixtures() -> Vec<(&'static str, Vec<u8>)> {
    let d = MkvOptions::default();
    vec![
        ("plain", film(&d, None)),
        ("unknown-size Clusters", film(&MkvOptions { unknown_size_cluster: true, ..MkvOptions::default() }, None)),
        ("unknown-size Segment", film(&MkvOptions { unknown_size_segment: true, ..MkvOptions::default() }, None)),
        ("BlockGroups", film(&MkvOptions { block_groups: true, ..MkvOptions::default() }, None)),
        ("laced audio", film(&MkvOptions { lace: 4, ..MkvOptions::default() }, None)),
        ("no Duration", film(&MkvOptions { duration: false, ..MkvOptions::default() }, None)),
        ("small Clusters", film(&MkvOptions { cluster_blocks: 7, ..MkvOptions::default() }, None)),
        ("big Clusters", film(&MkvOptions { cluster_blocks: 120, ..MkvOptions::default() }, None)),
    ]
}

/// The probed open plays from the start and from every target exactly as the whole walk.
fn equal_to_the_walk(name: &str, bytes: &[u8], opts: OpenOptions) {
    let mut walk = Demuxer::open_at(Src::new(bytes.to_vec(), 32 * 1024), OpenOptions::default()).unwrap();
    let mut probed = Demuxer::open_indexed_at(Src::new(bytes.to_vec(), 32 * 1024), opts).unwrap();
    assert!(probed.indexed(), "{name}: opened by its head");
    assert!(probed.index().is_empty(), "{name}: a cue-less open states no index");
    assert_eq!(probed.duration_ns(), walk.duration_ns(), "{name}: the duration");
    let all_w = packets(&mut walk, usize::MAX);
    let all_p = packets(&mut probed, usize::MAX);
    assert_eq!(all_p.len(), all_w.len(), "{name}: as many packets");
    assert!(all_p == all_w, "{name}: the packets from the start");
    let dur = walk.duration_ns() as i64;
    let mut targets: Vec<i64> = (0..20).map(|i| dur * i / 20 + 13_000_000).collect();
    targets.extend([0, dur + 5_000_000_000]);
    for t in targets {
        let a = walk.seek_track(0, t);
        let b = probed.seek_track(0, t);
        assert_eq!(b, a, "{name}: seek to {t} lands on the walk's keyframe");
        assert!(packets(&mut probed, 60) == packets(&mut walk, 60), "{name}: the packets after a seek to {t}");
    }
    assert!(probed.index_trusted(), "{name}");
}

#[test]
fn a_cueless_file_opened_by_its_head_plays_and_seeks_as_the_whole_walk() {
    for (name, f) in fixtures() {
        equal_to_the_walk(name, &f, lazy());
        // C6: no Duration and no Cluster within the backward scan: the seek's own search finds the last Cluster
        equal_to_the_walk(name, &f, OpenOptions { last_scan: 16, ..lazy() });
        // C5: every resync window answers alike
        for w in [32 * 1024, 256 * 1024, 1 << 20] {
            equal_to_the_walk(name, &f, OpenOptions { resync_window: w, ..lazy() });
        }
    }
}

#[test]
fn a_cueless_open_reads_its_head_only() {
    let f = film(&MkvOptions::default(), None);
    let src = Src::new(f.clone(), 32 * 1024);
    let d = Demuxer::open_indexed_at(src.clone(), lazy()).unwrap();
    assert!(d.indexed());
    assert!(src.calls() <= 2, "{} calls to open (Duration stated)", src.calls());
    let walk = Src::new(f, 32 * 1024);
    Demuxer::open_at(walk.clone(), OpenOptions::default()).unwrap();
    assert!(walk.calls() > src.calls(), "the walk reads more ({} calls)", walk.calls());
}

/// PCM whose little-endian bytes carry `plant` 100 bytes into every 960-sample unit (whole inside one block's payload: a
/// plant straddling a block's end could meet the next real Cluster at its claimed end, a complete fake no structural
/// rule refuses; the residual named in the evidence).
fn planted(plant: &[u8]) -> Vec<i16> {
    let mut b: Vec<u8> = (0..480_000).flat_map(|i: i32| (((i as f64 * 0.03).sin() * 9000.0) as i16).to_le_bytes()).collect();
    for unit in b.chunks_mut(1920) {
        if unit.len() >= 100 + plant.len() {
            unit[100..100 + plant.len()].copy_from_slice(plant);
        }
    }
    b.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect()
}

#[test]
fn a_cluster_id_planted_in_a_payload_is_never_taken_for_a_cluster() {
    // C4: each plant passes every check but one. A known-size claim: a Timestamp, then a SimpleBlock of declared track 1
    // filling the claimed size exactly, its claimed end followed by no Segment-level ID (the end check catches it). An
    // unknown-size claim: a Timestamp, then a SimpleBlock naming undeclared track 5 (the track check catches it). An ID
    // followed by noise (the structure catches it).
    let known = [&[0x1F, 0x43, 0xB6, 0x75, 0x89][..], &[0xE7, 0x81, 0x05][..], &[0xA3, 0x84, 0x81, 0, 0, 0x80][..], &[0, 0, 0, 0][..]].concat();
    let unknown = [&[0x1F, 0x43, 0xB6, 0x75, 0xFF][..], &[0xE7, 0x81, 0x05][..], &[0xA3, 0x84, 0x85, 0, 0, 0x80][..]].concat();
    let noise = [0x1F, 0x43, 0xB6, 0x75, 0x13, 0x77, 0x00, 0xFE];
    for (name, plant) in [("known-size claim", &known[..]), ("unknown-size claim", &unknown[..]), ("noise", &noise[..])] {
        // small Clusters: a seek probes through payload (the far path), so the resync meets the plants
        for o in [MkvOptions { cluster_blocks: 5, ..MkvOptions::default() }, MkvOptions { cluster_blocks: 5, unknown_size_cluster: true, ..MkvOptions::default() }] {
            let f = build::mkv(&[build::test_pattern_track(1, 32, 24, 25, 250, 25), build::pcm16_track(2, 48_000, 1, &planted(plant), 960)], &o);
            let hits = f.windows(4).filter(|w| *w == [0x1F, 0x43, 0xB6, 0x75]).count();
            assert!(hits > 400, "{name}: the plant is in the file ({hits} IDs)");
            equal_to_the_walk(name, &f, lazy());
            fresh_seeks(name, &f, lazy());
            fresh_seeks(name, &f, OpenOptions { resync_window: 1 << 20, ..lazy() });
        }
    }
}

/// Every seek from a fresh open (nothing visited but the first Cluster): each one probes through the payload.
fn fresh_seeks(name: &str, bytes: &[u8], opts: OpenOptions) {
    let mut walk = Demuxer::open_at(Src::new(bytes.to_vec(), 32 * 1024), OpenOptions::default()).unwrap();
    let dur = walk.duration_ns() as i64;
    for i in 0..40 {
        let t = dur * i / 40 + 7_000_000;
        let mut probed = Demuxer::open_indexed_at(Src::new(bytes.to_vec(), 32 * 1024), opts).unwrap();
        let b = probed.seek_track(0, t);
        assert_eq!(b, walk.seek_track(0, t), "{name}: a fresh seek to {t}");
        assert!(packets(&mut probed, 30) == packets(&mut walk, 30), "{name}: the packets after a fresh seek to {t}");
    }
}

#[test]
fn a_lying_duration_is_declared_but_seeks_and_playback_end_at_the_last_cluster() {
    let mut f = film(&MkvOptions::default(), None);
    let at = f.windows(3).position(|w| w == [0x44, 0x89, 0x88]).expect("Info/Duration");
    let d = f64::from_be_bytes(f[at + 3..at + 11].try_into().unwrap());
    f[at + 3..at + 11].copy_from_slice(&(d * 3.0).to_be_bytes());
    let src = Src::new(f.clone(), 32 * 1024);
    let mut probed = Demuxer::open_indexed_at(src, lazy()).unwrap();
    let mut walk = Demuxer::open_at(Src::new(f.clone(), 32 * 1024), OpenOptions::default()).unwrap();
    assert_eq!(probed.duration_ns(), walk.duration_ns(), "the declared Duration, as the walk says");
    assert_eq!(probed.duration_ns(), 30_000_000_000, "three times the film");
    let late = 25_000_000_000;
    assert_eq!(probed.seek_track(0, late), walk.seek_track(0, late), "a seek past the real end clamps to the last keyframe");
    let (a, b) = (packets(&mut probed, usize::MAX), packets(&mut walk, usize::MAX));
    assert!(a == b && !a.is_empty(), "playback ends at the last packet");
    equal_to_the_walk("lying Duration", &f, lazy());
}

#[test]
fn a_file_with_cues_opens_exactly_as_before() {
    // C7: the opt-in changes nothing for a file with Cues: the same calls, the same index, the same packets
    let f = film(&MkvOptions { cues: true, ..MkvOptions::default() }, None);
    let (s0, s1) = (Src::new(f.clone(), 32 * 1024), Src::new(f.clone(), 32 * 1024));
    let mut a = Demuxer::open_indexed_at(s0.clone(), OpenOptions::default()).unwrap();
    let mut b = Demuxer::open_indexed_at(s1.clone(), lazy()).unwrap();
    assert_eq!(s1.calls(), s0.calls(), "calls at open");
    assert_eq!(b.index(), a.index());
    assert!(!a.index().is_empty());
    for t in [0, 3_000_000_000, 7_500_000_000] {
        assert_eq!(b.seek_track(0, t), a.seek_track(0, t));
        assert!(packets(&mut b, 80) == packets(&mut a, 80));
    }
    assert_eq!(s1.calls(), s0.calls(), "calls after seeks");
}

/// DEMUX-NOCUES-LOADMIN (LEDGER SR1532): a load for a time before the first Cluster (an opener's `load_at(i, i64::MIN)`:
/// stria `Media::from_demux`) reads the head's first Cluster and its duration peek, never a probe from the middle of the
/// file; from there the whole play is the walk's. The bytes are bounded by the first two Clusters (the peek's) and one window on
/// every fixture and pinned on the plain one and on the 2-hour 8 Mb/s WebM.
#[test]
fn a_load_before_the_first_cluster_reads_the_first_cluster_with_no_probe() {
    for (name, f) in fixtures() {
        let src = Src::new(f.clone(), 32 * 1024);
        let mut d = Demuxer::open_indexed_at(src.clone(), lazy()).unwrap();
        let (c0, b0) = (src.calls(), src.read());
        d.load_at(0, i64::MIN).unwrap();
        let (calls, bytes) = (src.calls() - c0, src.read() - b0);
        // the Cluster IDs in a plant-free fixture are the Clusters; the third starts where the second (the peek's) ends: the
        // load reads the first two Clusters, plus at most one 32 KiB window past them
        let ids: Vec<usize> = f.windows(4).enumerate().filter(|(_, w)| *w == [0x1F, 0x43, 0xB6, 0x75]).map(|(i, _)| i).collect();
        let bound = (ids.get(2).copied().unwrap_or(f.len()) - ids[0] + 32 * 1024) as u64;
        assert!(bytes > 0 && bytes <= bound, "{name}: {calls} calls / {bytes} B after the open (bound {bound})");
        if name == "plain" {
            assert_eq!((calls, bytes), (PLAIN_CALLS, PLAIN_BYTES), "{name}: the load's calls and bytes");
        }
        let mut walk = Demuxer::open_at(Src::new(f.clone(), 32 * 1024), OpenOptions::default()).unwrap();
        assert!(packets(&mut d, usize::MAX) == packets(&mut walk, usize::MAX), "{name}: the play from the load is the walk's");
    }
    let film = demux_core::testkit::Webm::new(8);
    let mut d = Demuxer::open_indexed_at(film.clone(), lazy()).unwrap();
    let (c0, b0) = (film.calls.load(std::sync::atomic::Ordering::Relaxed), film.read.load(std::sync::atomic::Ordering::Relaxed));
    d.load_at(0, i64::MIN).unwrap();
    let calls = film.calls.load(std::sync::atomic::Ordering::Relaxed) - c0;
    let bytes = film.read.load(std::sync::atomic::Ordering::Relaxed) - b0;
    assert!(bytes <= 2 * film.cluster, "2 h 8 Mb/s: {calls} calls / {bytes} B (a Cluster is {} B)", film.cluster);
    assert_eq!((calls, bytes), (WEBM8_CALLS, WEBM8_BYTES), "2 h 8 Mb/s: the load's calls and bytes");
    let first = d.try_next_packet().unwrap().unwrap();
    assert_eq!((first.track, first.pts, first.keyframe), (1, 0, true), "2 h 8 Mb/s: the cursor at the film's first picture");
}
const PLAIN_CALLS: u64 = 3;
const PLAIN_BYTES: u64 = 45_056;
const WEBM8_CALLS: u64 = 52;
const WEBM8_BYTES: u64 = 188_416; // SR1681; plain 2 / 65,536 and this 27 / 884,736 before
