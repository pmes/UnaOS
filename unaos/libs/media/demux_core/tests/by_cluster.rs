// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! DEMUXSIZE (LEDGER SR10603): a Matroska held a Cluster at a time (`OpenOptions::by_cluster`) answers as the whole walk does, with Cues,
//! without them and with Cues that lie; with a window smaller than the way back to a keyframe; and begins again when it is rewound.

mod spans_src;

use demux_core::build::{self, MkvOptions};
use demux_core::{Demuxer, OpenOptions, Packet};
use spans_src::Src;

fn opts(window_max: u32) -> OpenOptions {
    OpenOptions { by_cluster: true, whole_max: 0, window_max, ..Default::default() }
}

/// 10 s: 25 pictures a second, a keyframe every `gop`; 48 kHz mono sound, 50 blocks a second.
fn film(o: &MkvOptions, gop: u32) -> Vec<u8> {
    let pcm: Vec<i16> = (0..480_000).map(|i| i as i16).collect();
    build::mkv(&[build::test_pattern_track(1, 160, 120, 25, 250, gop), build::pcm16_track(2, 48_000, 1, &pcm, 960)], o)
}

fn packets(d: &mut Demuxer, n: usize) -> Vec<Packet> {
    let mut v = Vec::new();
    while v.len() < n {
        let Some(p) = d.try_next_packet().expect("reads") else { break };
        v.push(p);
    }
    v
}

fn as_the_walk(name: &str, f: &[u8], window: u32) {
    let mut walk = Demuxer::open_at(Src::new(f.to_vec(), 32 << 10), OpenOptions::default()).expect("opens");
    let mut held = Demuxer::open_indexed_at(Src::new(f.to_vec(), 32 << 10), opts(window)).expect("opens");
    assert!(held.by_cluster(), "{name}");
    assert_eq!(held.duration_ns(), walk.duration_ns(), "{name}");
    for ti in 0..2 {
        assert_eq!(held.first_pts(ti), walk.first_pts(ti), "{name}: track {ti}");
    }
    assert!(packets(&mut held, usize::MAX) == packets(&mut walk, usize::MAX), "{name}: from the start");
    // DEMUXSIZE (SR10608): the window has let its front go
    held.rewind();
    walk.rewind();
    assert!(packets(&mut held, usize::MAX) == packets(&mut walk, usize::MAX), "{name}: rewound");
    let end = walk.duration_ns() as i64;
    for i in (0..24).rev().chain([5, 23, 0, 12]) {
        let t = end * i / 22 + 13_000_000;
        for ti in 0..2 {
            assert_eq!(held.key_time(ti, t), Ok(walk.keyframe_at_or_before(ti, t).expect("reads").map(|k| k.1)), "{name}: the key of track {ti} at {t}");
            assert_eq!(held.try_seek_track(ti, t), Ok(walk.seek_track(ti, t)), "{name}: track {ti} to {t}");
            // the walk begins with every track's packet of that time; by Cluster, with those of the Cluster the key is in
            let mine = |v: Vec<Packet>| v.into_iter().filter(|p| ti == 0 || p.track == 2).take(55).collect::<Vec<_>>();
            assert!(mine(packets(&mut held, 90)) == mine(packets(&mut walk, 90)), "{name}: after track {ti} to {t}");
        }
        // one track alone, the other passed over
        held.try_seek_track(1, t).expect("seeks");
        walk.seek_track(1, t);
        for _ in 0..40 {
            assert_eq!(held.try_next_of(1), walk.try_next_of(1), "{name}: the sound from {t}");
        }
    }
}

#[test]
fn a_matroska_by_cluster_plays_and_seeks_as_its_whole_walk() {
    let o = MkvOptions::default;
    for (name, o) in [
        ("with Cues", MkvOptions { cues: true, ..o() }),
        ("small Clusters with Cues", MkvOptions { cues: true, cluster_blocks: 7, ..o() }),
        ("without", o()),
        ("no Duration", MkvOptions { duration: false, ..o() }),
        ("unknown sizes", MkvOptions { unknown_size_cluster: true, unknown_size_segment: true, ..o() }),
        ("groups", MkvOptions { block_groups: true, cues: true, ..o() }),
    ] {
        for (gop, window) in [(25, 1 << 12), (25, 40), (250, 64), (250, 1)] {
            as_the_walk(&format!("{name}, {gop} pictures a key, {window} held"), &film(&o, gop), window);
        }
    }
}

/// Every CueClusterPosition moved, and every CueTime: where a seek begins to look is wrong, what it finds is not.
#[test]
fn cues_that_lie_cost_a_search_not_the_film() {
    let good = film(&MkvOptions { cues: true, cluster_blocks: 20, ..Default::default() }, 25);
    let cues = good.windows(4).rposition(|w| w == [0x1C, 0x53, 0xBB, 0x6B]).expect("Cues");
    for (name, id) in [("positions", 0xF1u8), ("times", 0xB3)] {
        for by in [1u8, 3, 0x80] {
            let mut f = good.clone();
            let mut n = 0;
            let mut p = cues + 5;
            while p + 2 < f.len() {
                if f[p] == id && (0x81..=0x88).contains(&f[p + 1]) {
                    let last = p + 1 + (f[p + 1] & 15) as usize;
                    f[last] ^= by;
                    n += 1;
                    p = last;
                }
                p += 1;
            }
            assert!(n >= 10, "{name}: {n} changed");
            as_the_walk(&format!("{name} ^ {by}"), &f, 1 << 12);
        }
    }
}

/// `whole_max`: a file of no Cluster that can be found is read whole up to it, and refused by name past it.
#[test]
fn a_file_without_a_cluster_is_refused_past_its_limit() {
    let f = film(&MkvOptions::default(), 25);
    let head = f.windows(4).position(|w| w == [0x1F, 0x43, 0xB6, 0x75]).expect("a Cluster");
    let mut none = f[..head].to_vec();
    none.extend([0xEC, 0x84, 0, 0, 0, 0]);
    let open = |whole_max| Demuxer::open_indexed_at(Src::new(none.clone(), 32 << 10), OpenOptions { whole_max, ..opts(1 << 12) });
    assert!(open(0).is_err());
    let whole = Demuxer::open_at(Src::new(none.clone(), 32 << 10), OpenOptions::default());
    assert_eq!(open(1 << 20).map(|d| d.duration_ns()), whole.map(|d| d.duration_ns()));
}
