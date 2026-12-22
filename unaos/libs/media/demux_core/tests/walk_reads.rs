// SPDX-License-Identifier: LGPL-3.0-or-later
//! DEMUX-MKV-WALK-READS (LEDGER SR1681): what playing a file reads. The packets are the memory open's, whole, after a seek to
//! the middle and after one to the last second, on every Matroska and WebM in the tree and every shape written here; the
//! calls and bytes are pinned, those of MP4 and WAV at what they were before.

mod spans_src;

use std::sync::Arc;

use demux_core::build::{self, Lacing, MkvOptions, Mp4Options};
use demux_core::testkit::Webm;
use demux_core::{Demuxer, OpenOptions, Packet};
use spans_src::Src;

const WPT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/wpt/");
fn wpt(n: &str) -> Vec<u8> {
    std::fs::read(format!("{WPT}{n}")).unwrap()
}
/// 12 s: 25 fps video of `size`-byte frames and 48 kHz mono sound in blocks of `audio` frames.
fn film(size: usize, audio: usize, o: &MkvOptions) -> Vec<u8> {
    build::mkv(&tracks(size, audio), o)
}
fn tracks(size: usize, audio: usize) -> [build::MediaTrack; 2] {
    let mut v = build::test_pattern_track(1, 160, 120, 25, 300, 25);
    for (i, s) in v.samples.iter_mut().enumerate() {
        s.data = (0..size + i * 7 % 900).map(|k| (k * 31 + i) as u8).collect();
    }
    let pcm: Vec<i16> = (0..48_000i64 * 12).map(|i| (i * 7919) as i16).collect();
    [v, build::pcm16_track(2, 48_000, 1, &pcm, audio)]
}
fn mkvs() -> Vec<(String, Vec<u8>)> {
    let d = || MkvOptions { cluster_blocks: 120, ..Default::default() };
    let mut v: Vec<(String, Vec<u8>)> = std::fs::read_dir(WPT).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).filter(|n| n.ends_with(".webm") || n.ends_with(".mkv")).map(|n| { let b = wpt(&n); (n, b) }).collect();
    v.sort();
    assert_eq!(v.len(), 2, "every Matroska and WebM in the tree");
    v.extend([
        ("large frames, Cues".into(), film(48_000, 480, &MkvOptions { cues: true, ..d() })),
        ("large frames, no Cues".into(), film(48_000, 480, &d())),
        ("small frames, Cues".into(), film(5_000, 240, &MkvOptions { cues: true, ..d() })),
        ("BlockGroups".into(), film(5_000, 240, &MkvOptions { cues: true, block_groups: true, ..d() })),
        ("laced, Xiph".into(), film(9_000, 48, &MkvOptions { cues: true, lace: 9, lacing: Lacing::Xiph, ..d() })),
        ("laced, EBML, no Cues".into(), film(9_000, 48, &MkvOptions { lace: 9, lacing: Lacing::Ebml, ..d() })),
        ("a lace table past a block's first bytes".into(), film(9_000, 4, &MkvOptions { cues: true, lace: 250, lacing: Lacing::Xiph, ..d() })),
        ("unknown sizes".into(), film(20_000, 480, &MkvOptions { unknown_size_cluster: true, unknown_size_segment: true, ..d() })),
        ("sound alone".into(), build::mkv(&tracks(1, 160)[1..], &MkvOptions { cluster_blocks: 500, ..Default::default() })),
    ]);
    v
}
fn index(src: Arc<Src>) -> Demuxer {
    Demuxer::open_indexed_at(src, OpenOptions { cueless_lazy: true, ..Default::default() }).unwrap()
}
fn all(d: &mut Demuxer) -> Vec<Packet> {
    std::iter::from_fn(|| d.try_next_packet().unwrap()).collect()
}

/// Every field and byte of the packets, FNV-1a 64.
fn digest(h: &mut u64, v: &[Packet]) {
    let mut eat = |b: &[u8]| b.iter().for_each(|&x| *h = (*h ^ x as u64).wrapping_mul(0x100_0000_01b3));
    for p in v {
        eat(format!("{} {} {} {} {} {} {}", p.track, p.pts, p.dts, p.duration, p.keyframe, p.discard_ns, p.data.len()).as_bytes());
        eat(&p.data);
    }
}

#[test]
fn walkreads_every_packet_whole_and_after_a_seek() {
    let mut seen = Vec::new();
    for (name, f) in mkvs() {
        let mut h = 0xcbf2_9ce4_8422_2325;
        // The open over bytes in hand (a file without Cues walked whole) reads nothing through a window: the one it must equal.
        let hand = || Demuxer::open_indexed(f.clone()).unwrap();
        let end = hand().duration_ns() as i64;
        for t in [None, Some(end / 2), Some(end - 1_000_000_000), Some(0)] {
            for ti in 0..hand().tracks().len() {
                let mut mem = hand();
                let at = t.map(|t| mem.seek_track(ti, t.max(0)));
                let want = all(&mut mem);
                digest(&mut h, &want);
                for max in [32 * 1024, 700] {
                    let mut d = index(Src::new(f.clone(), max));
                    assert_eq!(t.map(|t| d.seek_track(ti, t.max(0))), at, "{name}: track {ti} to {t:?}");
                    assert!(all(&mut d) == want, "{name}: track {ti} from {t:?}");
                }
            }
        }
        // The table gathered whole at the open, over a source and in hand.
        let want = all(&mut Demuxer::open(f.clone()).unwrap());
        digest(&mut h, &want);
        assert!(all(&mut Demuxer::open_at(Src::new(f.clone(), 32 * 1024), OpenOptions::default()).unwrap()) == want, "{name}: its table gathered");
        // One demuxer, back and forth.
        let (mut d, mut mem) = (index(Src::new(f.clone(), 32 * 1024)), hand());
        for t in [end - 1_000_000_000, end / 2, 0, end / 3] {
            assert_eq!(d.seek_track(0, t.max(0)), mem.seek_track(0, t.max(0)), "{name}");
            for _ in 0..40 {
                assert!(d.try_next_packet().unwrap() == mem.try_next_packet().unwrap(), "{name}: from {t}");
            }
        }
        seen.push(h);
    }
    // What the reader gave before SR1681, measured at its parent.
    let before = [
        0x2a9bd6ff5ee1047d, 0x3d841aa9c78eac12, 0x13a79b5d365af37f, 0x13a79b5d365af37f, 0x7876e4cab4b67553, 0x7876e4cab4b67553, 0xb9852dee4210a3fe,
        0xa0b3854d31ac251e, 0x87d6c07655b0eb6a, 0x6c5029b608253a13, 0x214b70e2fe8eab29,
    ];
    assert_eq!(seen, before);
}

/// `(calls, bytes)` of the open and of the whole play.
fn costs(name: &str, f: &[u8], open: impl Fn(Arc<Src>) -> Demuxer) -> [(u64, u64); 2] {
    let src = Src::new(f.to_vec(), 32 * 1024);
    let mut d = open(src.clone());
    let o = (src.calls(), src.read());
    let n = all(&mut d).len();
    let c = [o, (src.calls(), src.read())];
    println!("WALKREADS {name}: {} B, {n} packets, open {} / {}, played {} / {}, {:.2} times the file", f.len(), o.0, o.1, c[1].0, c[1].1, c[1].1 as f64 / f.len() as f64);
    c
}

/// MP4 and WAV are read as before: measured at the parent of SR1681.
#[test]
fn walkreads_mp4_and_wav_as_before() {
    let t = tracks(20_000, 480);
    let mp4 = |o: Mp4Options| build::mp4(&t, &o);
    let files = [
        ("vp9.mp4", wpt("vp9.mp4")),
        ("av1.mp4", wpt("av1.mp4")),
        ("test-v-128k.mp4", wpt("test-v-128k-320x240-24fps-8kfr.mp4")),
        ("written", mp4(Default::default())),
        ("fragmented", mp4(Mp4Options { fragment: 25, ..Default::default() })),
    ];
    let mut got: Vec<[(u64, u64); 2]> = Vec::new();
    for (name, f) in &files {
        got.push(costs(name, f, |s| Demuxer::open_at(s, OpenOptions::default()).unwrap()));
        got.push(costs(&format!("{name}, table in hand"), f, |s| Demuxer::open_at(s, OpenOptions { paged_table: false, ..Default::default() }).unwrap()));
        got.push(costs(&format!("{name}, by the index"), f, |s| Demuxer::open_indexed_at(s, Default::default()).unwrap()));
    }
    let mut wav = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xBB\0\0\0\x77\x01\0\x02\0\x10\0data".to_vec();
    wav.extend((t[1].samples.len() as u32 * 960).to_le_bytes());
    t[1].samples.iter().for_each(|s| wav.extend(&s.data));
    let n = wav.len() as u32 - 8;
    wav[4..8].copy_from_slice(&n.to_le_bytes());
    got.push(costs("a WAV", &wav, |s| Demuxer::open_wav_at(s, Default::default()).unwrap()));
    let before = [
        [(2, 6163), (5, 12322)], [(1, 6159), (2, 12274)], [(3, 12322), (6, 18481)],
        [(2, 4023), (5, 8038)], [(1, 4019), (2, 7990)], [(3, 8042), (6, 12057)],
        [(1, 32768), (3, 71592)], [(1, 32768), (3, 71592)], [(1, 32768), (4, 104360)],
        [(3, 38768), (484, 15654096)], [(1, 32768), (478, 15636096)], [(4, 71536), (485, 15686864)],
        [(91, 1010918), (431, 12120230)], [(91, 1010918), (431, 12120230)], [(93, 1043702), (433, 12153014)],
        [(2, 32780), (38, 1184780)],
    ];
    assert_eq!(got, before);
}

#[test]
fn walkreads_matroska_costs() {
    let mut got = Vec::new();
    for (name, f) in mkvs() {
        got.push(costs(&name, &f, index)[1]);
    }
    // The 2 hour cue-less film at 8 Mb/s: its first minute.
    let film = Webm::new(8);
    let mut d = Demuxer::open_indexed_at(film.clone(), OpenOptions { cueless_lazy: true, ..Default::default() }).unwrap();
    while d.try_next_packet().unwrap().unwrap().pts < 60_000_000_000 {}
    let c = (film.calls.load(std::sync::atomic::Ordering::Relaxed), film.read.load(std::sync::atomic::Ordering::Relaxed));
    println!("WALKREADS 2 h WebM at 8 Mb/s, its first minute: {} / {}, {:.2} times that minute", c.0, c.1, c.1 as f64 / (60 * film.cluster) as f64);
    got.push(c);
    // (before, now), calls and bytes of the whole play.
    let pins = [
        ((4, 90143), (3, 67802)),
        ((24, 323249), (24, 196775)),
        ((1249, 34214916), (1516, 17593203)),
        ((1286, 34620859), (1550, 17629165)),
        ((341, 8162030), (685, 4713924)),
        ((468, 10755840), (1300, 5912340)),
        ((381, 11640825), (762, 5898473)),
        ((413, 11702412), (804, 5941603)),
        ((397, 11651282), (1176, 6023423)),
        ((649, 20087140), (936, 9218977)),
        ((3559, 3047673), (118, 2599667)),
        ((6451, 155408416), (7796, 69708236)),
    ];
    assert_eq!(got, pins.map(|p| p.1));
}
