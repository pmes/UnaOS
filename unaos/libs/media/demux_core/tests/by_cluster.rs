// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! DEMUXSIZE (LEDGER SR10603): a Matroska held a Cluster at a time (`OpenOptions::by_cluster`) answers as the whole walk does, with Cues,
//! without them and with Cues that lie; with a window smaller than the way back to a keyframe; and begins again when it is rewound.

mod spans_src;

use demux_core::build::{self, MkvOptions};
use demux_core::{Demuxer, First, Near, Next, OpenOptions, Packet};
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

const CLUSTER_ID: [u8; 4] = [0x1F, 0x43, 0xB6, 0x75];

fn clusters(f: &[u8]) -> Vec<usize> {
    (0..f.len() - 4).filter(|&i| f[i..i + 4] == CLUSTER_ID).collect()
}

fn held(f: Vec<u8>) -> Demuxer {
    let d = Demuxer::open_indexed_at(Src::new(f, 32 << 10), opts(1 << 12)).expect("opens");
    assert!(d.by_cluster());
    d
}

fn hurt(d: &Demuxer) -> bool {
    d.damage().expect("by Cluster").any()
}

/// Damage in the middle: the film goes on at the next good Cluster, says so once it was met, and is not an error; a seek past it lands.
#[test]
fn a_damaged_cluster_is_passed_over_and_said() {
    for o in [MkvOptions { cluster_blocks: 25, ..Default::default() }, MkvOptions { cluster_blocks: 25, cues: true, ..Default::default() }, MkvOptions { cluster_blocks: 25, unknown_size_cluster: true, unknown_size_segment: true, duration: false, ..Default::default() }] {
        let good = film(&o, 25);
        let at = clusters(&good);
        let all = packets(&mut held(good.clone()), usize::MAX);
        let k = at.len() / 2;
        // a Block's size in Cluster k: past the Cluster's end
        let whole = Demuxer::open(good.clone()).expect("opens");
        let block = whole.samples().iter().find(|s| s.track_index == 1 && s.offset as usize > at[k + 1] - 9000).expect("a block").offset as usize - 7;
        let mut size = good.clone();
        assert_eq!(size[block], 0xA3);
        size[block + 1..block + 3].copy_from_slice(&[0x7F, 0xF0]);
        // zeros over the edge between two Clusters; and over a Cluster's head alone
        let mut edge = good.clone();
        edge[at[k] - 300..at[k] + 300].fill(0);
        let mut head = good.clone();
        head[at[k]..at[k] + 12].fill(0);
        for (name, f) in [("a size", size), ("an edge", edge), ("a head", head)] {
            let mut d = held(f);
            let got = packets(&mut d, usize::MAX);
            assert!(got.len() >= all.len() - 60 && got.len() < all.len(), "{name}: {} of {}", got.len(), all.len());
            assert_eq!(got.last(), all.last(), "{name}");
            // the zeros over an edge lie in the bytes of one packet too, and a Block that runs on into Clusters of no stated end is one
            let other = got.iter().filter(|p| !all.iter().any(|q| (q.pts, q.track, &q.data) == (p.pts, p.track, &p.data))).count();
            assert!(other <= usize::from(name == "an edge" || name == "a size" && o.unknown_size_cluster), "{name}: {other} packets that are not the film's");
            assert!(hurt(&d), "{name}");
            assert!(d.try_next_packet().expect("the end").is_none());
            for t in [9_500_000_000i64, 1_500_000_000, 8_000_000_000] {
                assert_eq!(d.try_seek_track(0, t), Ok(Some(t / 1_000_000_000 * 1_000_000_000)), "{name}");
                assert_eq!(d.try_next_packet().expect("reads").map(|p| p.pts / 1_000_000_000), Some(t / 1_000_000_000), "{name}");
            }
        }
        let mut d = held(good);
        packets(&mut d, usize::MAX);
        assert!(!hurt(&d));
    }
}

/// A recording cut inside its last Cluster, no Duration: it opens, and plays to the cut.
#[test]
fn a_recording_cut_in_its_last_cluster_plays_to_the_cut() {
    let f = film(&MkvOptions { unknown_size_cluster: true, unknown_size_segment: true, duration: false, ..Default::default() }, 25);
    let last = *clusters(&f).last().expect("a Cluster");
    let all = packets(&mut held(f.clone()), usize::MAX);
    for cut in [last + 40, last + 1000, last + 5000, f.len() - 7] {
        let mut d = held(f[..cut].to_vec());
        let got = packets(&mut d, usize::MAX);
        assert!(got.len() > all.len() - 40 && got.len() < all.len() && got.iter().zip(&all).all(|(a, b)| a.data == b.data), "cut at {cut} of {}: {} of {}", f.len(), got.len(), all.len());
        assert!(d.duration_ns() > 9_000_000_000);
    }
}

/// A sound that begins some Clusters in is found; one that is only declared is not; one that begins past what is read for it is late, and
/// silent from the film's beginning.
#[test]
fn a_late_sound_is_found() {
    let pcm: Vec<i16> = (0..48_000).map(|i| i as i16).collect();
    let mut late = build::pcm16_track(2, 48_000, 1, &pcm, 960);
    for s in late.samples.iter_mut() {
        s.pts += 6 * 48_000;
        s.dts += 6 * 48_000;
    }
    let mut none = late.clone();
    none.samples.clear();
    let of = |t: &build::MediaTrack, n| build::mkv(&[build::test_pattern_track(1, 160, 120, 25, 250, 25), t.clone()], &MkvOptions { cluster_blocks: n, ..Default::default() });
    let d = held(of(&late, 30));
    assert_eq!((d.first_met(1), d.first_pts(1)), (Ok(First::At(6_000_000_000)), Ok(Some(6_000_000_000))));
    let d = held(of(&none, 30));
    assert_eq!((d.first_met(1), d.first_pts(1)), (Ok(First::Never), Ok(None)));
    assert_eq!((d.first_met(9), d.first_pts(9)), (Ok(First::Never), Ok(None))); // no such track
    // a Cluster a picture: each costs a reader's window
    let d = held(of(&late, 1));
    assert_eq!((d.first_met(1), d.share().first_pts(1)), (Ok(First::Late(0)), Ok(Some(0))));
}

/// Two recordings joined, 0-100 s and 0-20 s: a time only the first has is found in the first, from a fresh open and after the second
/// was visited.
#[test]
fn joined_recordings_are_sought_in_the_one_that_has_the_time() {
    let of = |n, cues| build::mkv(&[build::test_pattern_track(1, 160, 120, 1, n, 5)], &MkvOptions { cluster_blocks: 5, unknown_size_segment: true, cues, ..Default::default() });
    for cues in [false, true] {
        let (a, b) = (of(100, cues), of(20, false));
        let f = [&a[..], &b[clusters(&b)[0]..]].concat();
        let mut one = held(f.clone());
        packets(&mut one, usize::MAX);
        for t in (7..33i64).rev().map(|i| i * 3) {
            let ns = t * 1_000_000_000;
            for (how, d) in [("fresh", &mut held(f.clone())), ("played", &mut one)] {
                assert_eq!(d.try_seek_track(0, ns), Ok(Some(t / 5 * 5_000_000_000)), "{how}, cues={cues}, to {t} s");
                let left = packets(d, usize::MAX).len() as i64;
                assert_eq!(left, 100 - t / 5 * 5 + 20, "{how}, cues={cues}, to {t} s");
            }
        }
        // to the end of the file, not of the first one
        one.try_seek_track(0, i64::MAX).expect("seeks");
        assert!(packets(&mut one, usize::MAX).len() <= 20);
    }
}

/// A Cue that names what looks like a Cluster inside a Block: the film from its start on is the film.
#[test]
fn a_cue_into_a_block_is_not_played_in_the_film() {
    let el = |id: &[u8], body: &[u8]| [id, &(0x4000 | body.len() as u16).to_be_bytes(), body].concat();
    let fake = [el(&CLUSTER_ID, &[el(&[0xE7], &[5, 220]), el(&[0xA3], &[0x81, 0, 0, 0x80, 1, 2, 3, 4])].concat()), CLUSTER_ID.to_vec()].concat();
    let mut pcm: Vec<i16> = (0..480_000).map(|i| i as i16).collect();
    // in every 5th block of the sound
    for b in (0..500).step_by(5) {
        for (i, c) in fake.chunks(2).enumerate() {
            pcm[b * 960 + 20 + i] = i16::from_le_bytes([c[0], c.get(1).copied().unwrap_or(0)]);
        }
    }
    let good = build::mkv(&[build::test_pattern_track(1, 160, 120, 25, 250, 25), build::pcm16_track(2, 48_000, 1, &pcm, 960)], &MkvOptions { cues: true, ..Default::default() });
    let cues = good.windows(4).rposition(|w| w == [0x1C, 0x53, 0xBB, 0x6B]).expect("Cues");
    let fakes: Vec<usize> = good.windows(fake.len()).enumerate().filter(|(_, w)| *w == fake).map(|x| x.0).collect();
    let seg = good.windows(4).position(|w| w == [0x18, 0x53, 0x80, 0x67]).expect("a Segment");
    let body = seg + 4 + good[seg + 4].leading_zeros() as usize + 1;
    let (mut f, mut n, mut p) = (good.clone(), 0, cues + 5);
    while p + 2 < f.len() {
        if f[p] == 0xF1 && (0x82..=0x84).contains(&f[p + 1]) {
            let w = (f[p + 1] & 15) as usize;
            let old = f[p + 2..p + 2 + w].iter().fold(0usize, |a, &b| a << 8 | b as usize);
            if let Some(at) = fakes.iter().map(|x| x - body).find(|&x| x > old && x < 1 << (8 * w)) {
                f[p + 2..p + 2 + w].copy_from_slice(&at.to_be_bytes()[8 - w..]);
                n += 1;
            }
            p += w + 1;
        }
        p += 1;
    }
    assert!(n >= 5, "{n} Cues of {} false Clusters", fakes.len());
    let want = packets(&mut held(good), usize::MAX);
    let mut d = held(f);
    for t in 0..10 {
        d.try_seek_track(0, t * 1_000_000_000).expect("seeks");
        packets(&mut d, 10);
    }
    d.rewind();
    assert!(packets(&mut d, usize::MAX) == want);
}

/// Blocks timed before their Cluster's own time.
#[test]
fn negative_relative_times_by_cluster_are_the_walks() {
    let mut f = film(&MkvOptions { cluster_blocks: 20, unknown_size_segment: true, ..Default::default() }, 25);
    let ends: Vec<usize> = clusters(&f).into_iter().skip(1).collect();
    for (i, &at) in ends.iter().enumerate() {
        // the Timestamp is the first child: 100 more there, 100 less in each Block
        let mut p = at + 4 + f[at + 4].leading_zeros() as usize + 1;
        let n = (f[p + 1] & 15) as usize;
        assert!(f[p] == 0xE7 && n > 0);
        let v = f[p + 2..p + 2 + n].iter().fold(0u64, |a, &b| a << 8 | b as u64) + 100;
        if v >> (8 * n) != 0 {
            continue;
        }
        f[p + 2..p + 2 + n].copy_from_slice(&v.to_be_bytes()[8 - n..]);
        p += 2 + n;
        let to = ends.get(i + 1).copied().unwrap_or(f.len());
        while p < to && f[p] == 0xA3 {
            let w = f[p + 1].leading_zeros() as usize + 1;
            let size = f[p + 1..p + 1 + w].iter().fold(0usize, |a, &b| a << 8 | b as usize) & ((1 << (7 * w)) - 1);
            let b = p + 1 + w;
            let rel = i16::from_be_bytes([f[b + 1], f[b + 2]]) - 100;
            f[b + 1..b + 3].copy_from_slice(&rel.to_be_bytes());
            p = b + size;
        }
    }
    let mut walk = Demuxer::open(f.clone()).expect("opens");
    let mut d = held(f);
    assert!(packets(&mut d, usize::MAX) == packets(&mut walk, usize::MAX));
    // a Cluster is found by its own time, so a key may be an earlier one than the walk's, and never a later one
    for t in (0..99).rev().map(|i| i * 100_000_000i64) {
        for ti in 0..2 {
            let (a, b) = (d.try_seek_track(ti, t).expect("seeks").expect("a key"), walk.seek_track(ti, t).expect("a key"));
            assert!(a <= b && b - a <= 1_000_000_000, "track {ti} to {t}: {a}, the walk {b}");
        }
    }
}

/// What a person is told comes from the cause, not from the error's kind: a lack of memory is no wrong kind of file.
#[test]
fn an_error_names_its_cause() {
    use demux_core::{Error, ReadFault, Why};
    let big = |what, asked, cap| Error::TooBig { what, asked, cap };
    for (e, why) in [
        (Error::Read(ReadFault::Busy("x".into())), Why::Unread),
        (Error::Truncated, Why::Damaged),
        (Error::Invalid("x"), Why::Damaged),
        (Error::Unsupported("too many false Clusters"), Why::Damaged),
        (Error::Unsupported("no memory for the file's tables"), Why::Memory),
        (big("Tracks", 5 << 20, 1 << 20), Why::Memory),
        (big("Tracks", 65 << 20, 64 << 20), Why::TooLarge),
        (big("count of Clusters", 5000, 4000), Why::TooMany),
        (Error::Unsupported("a sample table larger than 1 GiB"), Why::TooMany),
        (Error::Unsupported("encrypted Matroska track"), Why::Kind),
        (Error::UnknownFormat, Why::Kind),
    ] {
        assert_eq!(e.why(), why, "{e}");
    }
}

/// `f` with `len` bytes of 0xFF where an element begins: read as an element of no stated size that covers all that follows.
fn ff(f: &[u8], at: usize, len: usize) -> Vec<u8> {
    let mut f = f.to_vec();
    f[at..at + len].fill(0xFF);
    f
}

/// D30 of the review of a42ea0561: 0xFF bytes over an element's head, `A3 FF`, and a Block whose size covers the next Clusters: the film goes
/// on, it is said, and seeks past the damage land, in the same open.
#[test]
fn ff_damage_does_not_end_the_film() {
    for unknown in [true, false] {
        let good = film(&MkvOptions { cluster_blocks: 25, unknown_size_cluster: unknown, unknown_size_segment: unknown, duration: !unknown, ..Default::default() }, 25);
        let at = clusters(&good);
        let all = packets(&mut held(good.clone()), usize::MAX);
        let k = at.len() / 2;
        let whole = Demuxer::open(good.clone()).expect("opens");
        let block = whole.samples().iter().find(|s| s.track_index == 1 && s.offset as usize > at[k] + 5000).expect("a block").offset as usize;
        let head = (block - 12..block).rev().find(|&i| good[i] == 0xA3).expect("its head");
        let mut one = good.clone();
        one[head + 1] = 0xFF;
        let mut swallows = good.clone(); // a size of 8 bytes that ends inside a Block three Clusters on
        swallows[head + 1..head + 9].copy_from_slice(&(0x0100_0000_0000_0000 | (at[k + 3] + 700 - head - 9) as u64).to_be_bytes());
        for (name, f) in [("an element's head", ff(&good, head, 2)), ("a sector", ff(&good, head, 512)), ("a Cluster's head", ff(&good, at[k], 64)), ("a Block of no size", one), ("a Block over Clusters", swallows)] {
            let name = format!("{name}, unknown sizes {unknown}");
            let mut d = held(f);
            let got = packets(&mut d, usize::MAX);
            assert!(got.len() >= all.len() - 60 && got.len() < all.len(), "{name}: {} of {}", got.len(), all.len());
            assert_eq!(got.last(), all.last(), "{name}");
            let other = got.iter().filter(|p| !all.iter().any(|q| (q.pts, q.track, &q.data) == (p.pts, p.track, &p.data))).count();
            assert!(other <= 1, "{name}: {other} packets that are not the film's");
            assert!(hurt(&d) && !d.damage().expect("by Cluster").much(), "{name}");
            for t in [9_500_000_000i64, 1_500_000_000, 8_000_000_000] {
                assert_eq!(d.try_seek_track(0, t), Ok(Some(t / 1_000_000_000 * 1_000_000_000)), "{name}");
                assert_eq!(d.try_next_packet().expect("reads").map(|p| p.pts / 1_000_000_000), Some(t / 1_000_000_000), "{name}");
            }
        }
        // every Cluster damaged but the first and the last ones: much of the file
        let mut f = good.clone();
        at[2..at.len() - 2].iter().for_each(|&a| f[a..a + 64].fill(0xFF));
        let mut d = held(f);
        assert_eq!(packets(&mut d, usize::MAX).last(), all.last());
        assert!(d.damage().expect("by Cluster").much());
    }
}

/// D38 of the review of 2784ecb04: recordings put end to end with `cat`, from a browser (no sizes, no Duration) and from a muxer (sizes,
/// Cues): the second one's pictures and sound go on from where the first ended, in the length, in play and in a seek; so does a third.
#[test]
fn a_recording_put_behind_another_is_played() {
    let bare = MkvOptions { unknown_size_cluster: true, unknown_size_segment: true, duration: false, ..Default::default() };
    for (name, o) in [("no sizes", bare.clone()), ("sizes", MkvOptions::default()), ("sizes, no Cues", MkvOptions { cues: false, ..Default::default() })] {
        let one = film(&o, 25);
        let all = packets(&mut held(one.clone()), usize::MAX);
        let what = |v: &[Packet], by: i64| v.iter().map(|p| (p.track, p.pts + by, p.data.clone())).collect::<Vec<_>>();
        for n in [2, 3] {
            let f = one.repeat(n);
            let mut d = held(f.clone());
            assert_eq!(d.duration_ns(), n as u64 * 10_000_000_000, "{name}");
            let got = packets(&mut d, usize::MAX);
            assert_eq!(got.len(), n * all.len(), "{name}");
            for k in 0..n {
                assert!(what(&got[k * all.len()..][..all.len()], 0) == what(&all, k as i64 * 10_000_000_000), "{name}: recording {k} of {n}");
            }
            assert!(!hurt(&d), "{name}");
            // sought in the open that played it, and in a new one
            for d in [&mut d, &mut held(f)] {
                for t in [15i64, 3, 10, 19, 9, 0] {
                    for ti in 0..2 {
                        assert_eq!(d.try_seek_track(ti, t * 1_000_000_000), Ok(Some(t * 1_000_000_000)), "{name}: track {ti} to {t} s");
                    }
                    assert_eq!(packets(d, usize::MAX).last(), got.last(), "{name}: from {t} s");
                }
            }
        }
    }
    // a short one behind a long one is met as the film is played
    let pcm: Vec<i16> = (0..48_000).map(|i| i as i16).collect();
    let short = build::mkv(&[build::test_pattern_track(1, 160, 120, 25, 25, 25), build::pcm16_track(2, 48_000, 1, &pcm, 960)], &bare);
    let long = film(&bare, 25);
    let mut d = held([&long[..], &short, &long, &short].concat());
    let got = packets(&mut d, usize::MAX);
    for track in [1, 2] {
        let t: Vec<i64> = got.iter().filter(|p| p.track == track).map(|p| p.pts).collect();
        assert!(t.windows(2).all(|w| (1..=41_000_000).contains(&(w[1] - w[0]))), "track {track}");
        assert!(*t.last().unwrap() > 21_900_000_000);
    }
}

/// D39 of the same review: one Cluster's Timestamp is a false one, far too late, a minute too late, or too early: its pictures and its sound
/// are at the times its neighbours give, and nothing after it is moved.
#[test]
fn a_false_time_is_put_right_by_the_clusters_around_it() {
    for unknown in [true, false] {
        let good = film(&MkvOptions { cluster_blocks: 25, unknown_size_cluster: unknown, unknown_size_segment: unknown, duration: !unknown, ..Default::default() }, 25);
        let all = packets(&mut held(good.clone()), usize::MAX);
        let at = clusters(&good);
        for k in [at.len() - 5, at.len() / 2] {
            // the Timestamp's own bytes
            let e7 = (at[k] + 4..at[k] + 16).find(|&i| good[i] == 0xE7 && (0x81..=0x88).contains(&good[i + 1])).expect("a Timestamp");
            let n = (good[e7 + 1] & 15) as usize;
            assert!(n >= 2);
            let was = good[e7 + 2..e7 + 2 + n].iter().fold(0u64, |a, &b| a << 8 | b as u64);
            for t in [was + 40_000, was | 0x8000, 0] {
                let name = format!("unknown sizes {unknown}, Cluster {k}: {was} as {t}");
                if was < 6_000 && t == 0 {
                    continue; // so little is not told from a slip
                }
                let mut f = good.clone();
                f[e7 + 2..e7 + 2 + n].copy_from_slice(&t.to_be_bytes()[8 - n..]);
                let mut d = held(f);
                let got = packets(&mut d, usize::MAX);
                assert_eq!(got.len(), all.len(), "{name}");
                for (a, b) in got.iter().zip(&all) {
                    assert!((a.track, &a.data) == (b.track, &b.data) && a.pts.abs_diff(b.pts) <= 60_000_000, "{name}: {} is {}", b.pts, a.pts);
                }
                for s in [2_000_000_000i64, 9_000_000_000] {
                    assert_eq!(d.try_seek_track(0, s), Ok(Some(s)), "{name}");
                }
            }
        }
    }
}

/// A tag some tool put behind the film is not part of it.
#[test]
fn a_short_tail_is_no_damage() {
    let mut f = film(&MkvOptions { unknown_size_cluster: true, unknown_size_segment: true, ..Default::default() }, 25);
    let all = packets(&mut held(f.clone()), usize::MAX);
    f.extend([&b"TAG"[..], &[0x20; 125]].concat());
    let mut d = held(f);
    assert!(packets(&mut d, usize::MAX) == all);
    assert!(!hurt(&d));
}

/// D44 of the review of 2784ecb04: 5 KiB, and 60, of another program's data behind a whole film are no damage; a film whose last part is
/// wrecked is damaged.
#[test]
fn a_tail_behind_a_whole_film_is_no_damage() {
    let junk: Vec<u8> = (0..60_000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8).collect();
    for duration in [true, false] {
        for unknown in [true, false] {
            let good = film(&MkvOptions { cluster_blocks: 25, unknown_size_cluster: unknown, unknown_size_segment: true, duration, ..Default::default() }, 25);
            let all = packets(&mut held(good.clone()), usize::MAX);
            for n in [5 << 10, junk.len()] {
                let mut d = held([&good[..], &junk[..n]].concat());
                let got = packets(&mut d, usize::MAX);
                assert!(got.len() == all.len() && !hurt(&d), "{n} B, a Duration {duration}, unknown sizes {unknown}: {} of {}", got.len(), all.len());
            }
            let at = clusters(&good);
            let mut f = good.clone();
            let from = at[at.len() * 2 / 3];
            f[from..].iter_mut().zip(junk.iter().cycle()).for_each(|(a, b)| *a = *b);
            let mut d = held(f);
            packets(&mut d, usize::MAX);
            // with no Duration stated, a third of the file is more than a tail
            assert!(hurt(&d), "a Duration {duration}, unknown sizes {unknown}");
        }
    }
}

/// A track that ended long before: a search that goes back `within` bytes at most says so, its cursor in the target's Cluster; and the
/// search forward stops at the time asked.
#[test]
fn a_track_that_ended_is_not_looked_for_through_the_film() {
    let pcm: Vec<i16> = (0..48_000).map(|i| i as i16).collect();
    let f = build::mkv(&[build::test_pattern_track(1, 160, 120, 25, 250, 25), build::pcm16_track(2, 48_000, 1, &pcm, 960)], &MkvOptions { cluster_blocks: 10, ..Default::default() });
    let mut d = held(f);
    let near = d.try_seek_near(1, 9_000_000_000, 200).expect("reads");
    assert_eq!(near, Near::Far);
    assert!((8_000_000_000..=9_000_000_000).contains(&d.try_next_packet().expect("reads").expect("a picture").pts));
    let Next::Later(t) = d.try_next_until(1, 9_100_000_000).expect("reads") else { panic!("no sound is there") };
    assert!(t > 9_100_000_000 && t < 10_000_000_000);
    assert_eq!(d.try_next_until(1, i64::MAX), Ok(Next::End));
    let Near::Key(k) = d.try_seek_near(1, 9_000_000_000, u64::MAX).expect("reads") else { panic!("a sound") };
    assert!((900_000_000..1_000_000_000).contains(&k));
    assert!(matches!(d.try_next_until(1, 0), Ok(Next::Sample(_))));
}

/// D45 of the review of eb5fe3ca9: a recording of another kind put behind a film: the film ends there, in its length, in play and in every
/// seek, and says so; not one packet of the other is handed out. One whose head differs in nothing a decoder is opened with goes on.
#[test]
fn a_recording_of_another_kind_ends_the_film() {
    let pcm: Vec<i16> = (0..480_000).map(|i| i as i16).collect();
    let avc = |sps: u8, w: u16, id: u32| {
        let mut t = build::test_pattern_track(id, w, 120, 25, 250, 25);
        (t.spec.codec_id, t.spec.config) = ("V_MPEG4/ISO/AVC", vec![1, 100, 0, sps, 0xFF, 0xE1, 0, 1, 0x67, 1, 0, 1, 0x68]);
        t
    };
    let sound = |id| build::pcm16_track(id, 48_000, 1, &pcm, 960);
    let opus = |id| {
        let mut t = sound(id);
        (t.spec.codec_id, t.spec.config, t.spec.bit_depth) = ("A_OPUS", b"OpusHead\x01\x01\0\0\x80\xBB\0\0\0\0\0".to_vec(), 0);
        t
    };
    let mut stereo = build::pcm16_track(2, 48_000, 2, &pcm, 960);
    stereo.samples.truncate(200);
    let first = [avc(30, 160, 1), sound(2)];
    let others = [
        ("the same", vec![avc(30, 160, 1), sound(2)], true),
        ("other settings", vec![avc(31, 160, 1), sound(2)], false),
        ("another size", vec![avc(30, 320, 1), sound(2)], false),
        ("Opus", vec![avc(30, 160, 1), opus(2)], false),
        ("stereo", vec![avc(30, 160, 1), stereo], false),
        ("another rate", vec![avc(30, 160, 1), build::pcm16_track(2, 44_100, 1, &pcm, 960)], false),
        ("the numbers changed over", vec![sound(1), avc(30, 160, 2)], false),
        ("no sound", vec![avc(30, 160, 1)], false),
    ];
    let live = MkvOptions { unknown_size_cluster: true, unknown_size_segment: true, duration: false, ..Default::default() };
    for (way, o) in [("sizes", MkvOptions::default()), ("sizes, no Duration", MkvOptions { duration: false, ..Default::default() }), ("no sizes", live.clone()), ("no sizes, a Duration", MkvOptions { duration: true, ..live })] {
        let one = build::mkv(&first, &o);
        let all = packets(&mut held(one.clone()), usize::MAX);
        for (name, second, same) in &others {
            let name = format!("{name}, {way}");
            let two = build::mkv(second, &o);
            // behind it; behind it past some bytes that are nothing; and a short one, which the open does not find by the times
            let short = build::mkv(&second.iter().map(|t| build::MediaTrack { samples: t.samples[..20].to_vec(), ..t.clone() }).collect::<Vec<_>>(), &o);
            for (k, f) in [[&one[..], &two].concat(), [&one[..], &[0xFF; 300], &two].concat(), [&one[..], &short, &one].concat()].into_iter().enumerate() {
                if k == 1 && way.starts_with("sizes") {
                    continue; // the file is its Segment there, and what is behind that is not looked through
                }
                let mut d = held(f.clone());
                let mut late = d.share();
                let got = packets(&mut d, usize::MAX);
                if *same {
                    assert!(got.len() > all.len() && !d.damage().unwrap().other_kind(), "{name} {k}");
                    continue;
                }
                assert!(d.damage().unwrap().other_kind(), "{name} {k}: it is not said");
                assert!(got == all, "{name} {k}: {} packets of {}", got.len(), all.len());
                if way.starts_with("sizes") {
                    assert!(d.duration_ns().abs_diff(10_000_000_000) < 50_000_000, "{name} {k}: {}", d.duration_ns());
                }
                // once one reader has met it, every one keeps to the film; and so does a new open of a file that says its sizes
                let mut fresh = held(f);
                for d in [&mut d, &mut late, &mut fresh].into_iter().take(if way.starts_with("sizes") { 3 } else { 2 }) {
                    for t in [12i64, 25, 9, 3] {
                        let at = d.try_seek_track(0, t * 1_000_000_000).expect("seeks").expect("a key");
                        assert_eq!(at, t.min(9) * 1_000_000_000, "{name} {k}: {t} s");
                        assert_eq!(packets(d, usize::MAX).last(), all.last(), "{name} {k}: from {t} s");
                    }
                }
            }
        }
    }
}

/// A file of zeros with a few bytes in it, and the bytes read of it.
struct Holes(u64, Vec<(u64, Vec<u8>)>, std::sync::atomic::AtomicU64);

impl demux_core::ReadAt for Holes {
    fn len(&self) -> u64 {
        self.0
    }
    fn read_at(&self, at: u64, b: &mut [u8]) -> Result<usize, demux_core::ReadFault> {
        let n = b.len().min((self.0 - at) as usize);
        b[..n].fill(0);
        for (from, v) in &self.1 {
            let (lo, hi) = (at.max(*from), (at + n as u64).min(from + v.len() as u64));
            if lo < hi {
                b[(lo - at) as usize..(hi - at) as usize].copy_from_slice(&v[(lo - from) as usize..(hi - from) as usize]);
            }
        }
        self.2.fetch_add(n as u64, std::sync::atomic::Ordering::Relaxed);
        Ok(n)
    }
}

/// D48 of the same review: 4 GB of a Void between two Clusters are stepped over, by the pictures' reader and by the sound's.
#[test]
fn a_void_between_two_clusters_is_not_read() {
    let f = film(&MkvOptions { cues: false, unknown_size_segment: true, ..Default::default() }, 25);
    let all = packets(&mut held(f.clone()), usize::MAX);
    let at = clusters(&f);
    let cut = at[at.len() / 2];
    let gap = 4u64 << 30;
    let void = [&[0xEC][..], &(0x0100_0000_0000_0000 | (gap - 9)).to_be_bytes()].concat();
    let file = std::sync::Arc::new(Holes(f.len() as u64 + gap, vec![(0, f[..cut].to_vec()), (cut as u64, void), (cut as u64 + gap, f[cut..].to_vec())], Default::default()));
    let mut d = Demuxer::open_indexed_at(file.clone(), OpenOptions { open_read: 20 << 20, ..opts(1 << 12) }).expect("opens");
    let mut s = d.share();
    let got = packets(&mut d, usize::MAX);
    assert!(got == all && !hurt(&d), "{} of {}", got.len(), all.len());
    while s.try_next_of(1).expect("reads").is_some() {}
    let read = file.2.load(std::sync::atomic::Ordering::Relaxed);
    assert!(read < 32 << 20, "{read} B read of {} B that are the film", f.len());
    // a seek looks through no more than one probe's part of it
    for t in [2i64, 8, 5] {
        assert_eq!(d.try_seek_track(0, t * 1_000_000_000), Ok(Some(t * 1_000_000_000)));
    }
    let read = file.2.load(std::sync::atomic::Ordering::Relaxed) - read;
    assert!(read < 256 << 20, "{read} B read by three seeks");
}

/// R7 of the review of 5ee63d501: a sound film whose tables are more than an open may read is too large, not damaged.
#[test]
fn tables_over_the_opens_read_are_too_large() {
    let mut t = build::test_pattern_track(1, 160, 120, 25, 50, 25);
    t.spec.config = vec![7; 300 << 10];
    let f = build::mkv(&[t], &MkvOptions::default());
    assert!(Demuxer::open_indexed_at(Src::new(f.clone(), 32 << 10), opts(1 << 12)).is_ok());
    let e = Demuxer::open_indexed_at(Src::new(f, 32 << 10), OpenOptions { open_read: 100 << 10, ..opts(1 << 12) }).map(drop).unwrap_err();
    assert_eq!(e.why(), demux_core::Why::TooLarge, "{e}");
}

/// R6 of the review of 5ee63d501: whose damage it is. A reader went past it only when a packet behind it, or the end, was handed out
/// since it was sought: not a reader of what lies before it (the window read ahead or not), nor one sought behind it, nor another's.
#[test]
fn damage_is_told_to_the_reader_that_went_past_it() {
    const S: i64 = 1_000_000_000;
    let good = film(&MkvOptions { cluster_blocks: 25, ..Default::default() }, 25);
    let at = clusters(&good);
    let k = at.len() / 2;
    let whole = Demuxer::open(good.clone()).expect("opens");
    let time = |s: &demux_core::Sample| whole.tracks()[s.track_index].to_ns(s.pts);
    // the head of a Block in the middle of a Cluster; and a Cluster's own
    let block = whole.samples().iter().find(|s| s.offset as usize > at[k] + 5000).expect("a block").offset as usize;
    let head = (block - 12..block).rev().find(|&i| good[i] == 0xA3).expect("its head");
    let last = whole.samples().iter().rfind(|s| (s.offset as usize) < at[k]).map(time).expect("one");
    let next = whole.samples().iter().find(|s| s.offset as usize > at[k + 1]).map(time).expect("one");
    for (name, f) in [("in a Cluster", ff(&good, head, 512)), ("a Cluster's head", ff(&good, at[k], 64))] {
        let d = held(f);
        let here = |d: &Demuxer| d.damage().expect("by Cluster").here();
        for ti in 0..2 {
            let run = |from: i64, to: i64| {
                let mut r = d.share();
                assert!(!here(&r), "{name}");
                r.try_seek_track(ti, from).expect("seeks").expect("a key");
                while let Some(s) = r.try_next_of(ti).expect("reads") {
                    if r.tracks()[ti].to_ns(s.pts) >= to {
                        break;
                    }
                }
                here(&r)
            };
            assert!(!run(0, last - S / 2), "{name}, track {ti}: before it");
            assert!(run(0, next + S), "{name}, track {ti}: over it");
            assert!(run(0, i64::MAX), "{name}, track {ti}: all of it");
            assert!(!run(next + S, i64::MAX), "{name}, track {ti}: behind it");
            assert!(!run(0, S), "{name}, track {ti}: before it, now that it is known");
        }
        assert!(hurt(&d) && !here(&d), "{name}: the open knows it, and its own cursor did not move");
        // one reader, sought over and over
        let mut r = d.share();
        packets(&mut r, usize::MAX);
        assert!(here(&r), "{name}");
        r.try_seek_track(0, next + S).expect("seeks");
        packets(&mut r, 20);
        assert!(!here(&r), "{name}: sought behind it");
        r.rewind();
        packets(&mut r, 20);
        assert!(!here(&r), "{name}: rewound");
        packets(&mut r, usize::MAX);
        assert!(here(&r), "{name}: and over it again");
    }
}
