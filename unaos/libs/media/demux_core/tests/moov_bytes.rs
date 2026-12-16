// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! DEMUX-STREAM-TABLE (LEDGER SR1396): the bytes both MP4 writers write, pinned on the tree BEFORE the moov writer and the
//! sample table moved (every digest below was measured on c14639468, the pins committed before `build/moov.rs` existed).
//! The one-shot `build::mp4_with` over a matrix of options and extras, the streamed `build::Mp4Stream` with and without B
//! pictures, an AAC respec, chapters, and a file past 4 GiB whose chunk offsets step by exactly 2^32 - 1 and 2^32 (the
//! compact table's escape boundary). A digest that moves is a file that moved.

use demux_core::build::{self, MediaTrack, Mp4Extras, Mp4Options, Mp4Stream, SampleSpec, Sink};
use demux_core::colour::Colour;
use demux_core::Timebase;
use std::cell::RefCell;
use std::rc::Rc;

fn fnv(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &x| (h ^ x as u64).wrapping_mul(0x0000_0100_0000_01b3))
}

/// avc1 at 1/25, `n` units in decode order with B pictures when `b` (pts = dts + 1 on anchors, dts - 1 on the B between),
/// a keyframe every 10, sizes 40..89.
fn video(n: i64, b: bool) -> MediaTrack {
    let tb = Timebase { num: 1, den: 25 };
    let units = (0..n).map(move |i| {
        let pts = if !b || i == 0 { i } else if i % 2 == 1 { i + 1 } else { i - 1 };
        (i % 10 == 0, vec![(i * 7) as u8; 40 + (i as usize * 13) % 50], i, pts)
    });
    build::coded_video_track(build::coded_video_spec(1, *b"avc1", Some(*b"avcC"), vec![1, 0x42, 0xc0, 0x1e], 64, 48, tb), tb, units)
}

fn pcm(id: u32) -> MediaTrack {
    let pcm: Vec<i16> = (0..48_000 * 2 * 30 / 25 + 2 * 300).map(|i| (i % 1777) as i16 - 888).collect();
    build::pcm16_track(id, 48_000, 2, &pcm, 1024)
}

fn aac(id: u32) -> MediaTrack {
    let aus: Vec<Vec<u8>> = (0..40u32).map(|i| vec![i as u8; 10 + (i as usize * 37) % 200]).collect();
    build::mp4a_track(id, 48_000, 2, &[0x11, 0x90], aus, 128_000)
}

fn colour() -> Colour {
    Colour { primaries: 1, transfer: 1, matrix: 1, full_range: Some(false), mastering: None, light: None }
}

fn chapters() -> Vec<(i64, String, Option<i64>)> {
    vec![(0, String::from("Intro"), None), (400_000_000, String::from("Act 1"), Some(900_000_000))]
}

/// The one-shot matrix: (name, tracks, options, extras).
fn one_shots() -> Vec<(&'static str, Vec<MediaTrack>, Mp4Options, Mp4Extras)> {
    let d = Mp4Options::default;
    let e = Mp4Extras::default;
    let vb = || video(30, true);
    let sdtp: Vec<u8> = (0..30u8).map(|i| if i % 10 == 0 { 0x20 } else { 0x10 | (i & 0x0c) }).collect();
    vec![
        ("progressive", vec![vb(), pcm(2)], d(), e()),
        ("no_b", vec![video(30, false), pcm(2)], d(), e()),
        ("chunk3", vec![vb(), pcm(2)], Mp4Options { chunk: 3, ..d() }, e()),
        ("co64", vec![vb(), pcm(2)], Mp4Options { co64: true, ..d() }, e()),
        ("movie_ts", vec![vb(), aac(2)], Mp4Options { movie_timescale: 90_000, ..d() }, e()),
        ("edits", vec![vb(), pcm(2)], Mp4Options { edits: vec![(1, 120, 0), (2, 0, 64)], ..d() }, e()),
        ("edit_lists", vec![vb(), aac(2)], d(), Mp4Extras { edit_lists: vec![build::mp4a_edit_list(2, 48_000, 1024, 40 * 1024 - 1024)], ..e() }),
        ("sdtp", vec![vb()], d(), Mp4Extras { sdtp: vec![(1, sdtp.clone())], ..e() }),
        ("colour_btrt", vec![vb(), aac(2)], d(), Mp4Extras { colour: vec![(1, colour())], btrt: vec![(1, (5_000, 40_000, 39_000))], ..e() }),
        ("chapters", vec![vb(), pcm(2)], d(), Mp4Extras { chapters: chapters(), ..e() }),
        ("empty", vec![], d(), e()),
        ("fragmented", vec![vb(), pcm(2)], Mp4Options { fragment: 4, ..d() }, e()),
        ("fragmented_sidx_mfra", vec![vb(), pcm(2)], Mp4Options { fragment: 4, ..d() }, Mp4Extras { sidx: true, mfra: true, sdtp: vec![(1, sdtp)], chapters: chapters(), ..e() }),
    ]
}

/// Measured on c14639468 (before `build/moov.rs` and `build/table.rs`), in `one_shots` order.
const ONE_SHOT: [(&str, u64); 13] = [
    ("progressive", 0x1458_0b65_201a_7142),
    ("no_b", 0x7453_d59d_7b7c_853e),
    ("chunk3", 0x7bf3_ed0b_b889_7e02),
    ("co64", 0xc4a0_b381_9158_0acb),
    ("movie_ts", 0x3612_2ef0_5a75_8889),
    ("edits", 0x207f_ef9a_e153_e046),
    ("edit_lists", 0xea7f_222f_4e2f_0d41),
    ("sdtp", 0x9614_17ea_53fe_a1e5),
    ("colour_btrt", 0x5043_c983_43e7_88e5),
    ("chapters", 0xdd7f_6c1a_a1bb_9d8d),
    ("empty", 0xc2b5_2905_5a7d_0e0f),
    ("fragmented", 0x9119_794a_a023_8863),
    ("fragmented_sidx_mfra", 0x00bb_e9c7_e925_7b7d),
];

#[test]
fn demuxstreamtable_one_shot_bytes_unchanged() {
    let got: Vec<(&str, u64)> = one_shots().into_iter().map(|(n, t, o, x)| (n, fnv(&build::mp4_with(&t, &o, &x)))).collect();
    for (g, p) in got.iter().zip(ONE_SHOT.iter()) {
        println!("(\"{}\", {:#018x}),", g.0, g.1);
        assert_eq!(g.0, p.0);
    }
    assert_eq!(got, ONE_SHOT.to_vec(), "a one-shot file moved");
}

/// Track `ts` streamed: video sample i, then every other track's samples due by its end (dts in each track's ticks), the
/// rest after; `respec` restates the tracks' specs before finish (the AAC biggest unit).
fn streamed(ts: &[MediaTrack], respec: bool, o: &Mp4Options, x: &Mp4Extras) -> Vec<u8> {
    let mut st = Mp4Stream::begin(Vec::new()).unwrap();
    let ids: Vec<usize> = ts.iter().map(|t| st.track(t.spec.clone())).collect();
    let mut next = vec![0usize; ts.len()];
    for (k, s) in ts[0].samples.iter().enumerate() {
        st.push(ids[0], s.clone()).unwrap();
        for j in 1..ts.len() {
            let ts_j = ts[j].spec.timescale as i64;
            while next[j] < ts[j].samples.len() && ts[j].samples[next[j]].dts * 25 < (k as i64 + 1) * ts_j {
                st.push(ids[j], ts[j].samples[next[j]].clone()).unwrap();
                next[j] += 1;
            }
        }
    }
    for j in 1..ts.len() {
        for s in &ts[j].samples[next[j]..] {
            st.push(ids[j], s.clone()).unwrap();
        }
    }
    if respec {
        for (j, t) in ts.iter().enumerate() {
            st.respec(ids[j], t.spec.clone());
        }
    }
    let (f, n) = st.finish(o, x).unwrap();
    assert_eq!(n as usize, f.len());
    f
}

fn streams() -> Vec<(&'static str, Vec<u8>)> {
    let d = Mp4Options::default;
    let e = Mp4Extras::default;
    let mut a = aac(2);
    a.spec = build::mp4a_spec(2, 48_000, 2, &[0x11, 0x90], 1, 128_000); // declared small, restated at the end
    let aac_respec = {
        let mut st = Mp4Stream::begin(Vec::new()).unwrap();
        let (vi, ai) = (st.track(video(30, true).spec), st.track(a.spec.clone()));
        let v = video(30, true);
        for (k, s) in v.samples.into_iter().enumerate() {
            st.push(vi, s).unwrap();
            if k < a.samples.len() {
                st.push(ai, a.samples[k].clone()).unwrap();
            }
        }
        for s in a.samples.iter().skip(30) {
            st.push(ai, s.clone()).unwrap();
        }
        st.respec(ai, aac(2).spec);
        st.finish(&d(), &Mp4Extras { edit_lists: vec![build::mp4a_edit_list(2, 48_000, 1024, 39 * 1024)], ..e() }).unwrap().0
    };
    vec![
        ("stream_b_pcm", streamed(&[video(30, true), pcm(2)], false, &d(), &e())),
        ("stream_no_b_pcm", streamed(&[video(30, false), pcm(2)], false, &d(), &e())),
        ("stream_aac_respec", aac_respec),
        ("stream_chapters_colour_btrt", streamed(&[video(30, true), aac(2)], true, &d(), &Mp4Extras { chapters: chapters(), colour: vec![(1, colour())], btrt: vec![(1, (5_000, 40_000, 39_000))], ..e() })),
        ("stream_co64_movie_ts", streamed(&[video(30, true), pcm(2)], false, &Mp4Options { co64: true, movie_timescale: 600, ..d() }, &e())),
        ("stream_video_only", streamed(&[video(30, false)], false, &d(), &e())),
    ]
}

/// Measured on c14639468, in `streams` order.
const STREAM: [(&str, u64); 6] = [
    ("stream_b_pcm", 0x24e8_1070_8beb_e3c8),
    ("stream_no_b_pcm", 0xf6c3_2b0f_2645_1ab5),
    ("stream_aac_respec", 0x5d20_b147_be22_3276),
    ("stream_chapters_colour_btrt", 0xd97c_f070_14ce_c822),
    ("stream_co64_movie_ts", 0x9482_0545_2821_a6ef),
    ("stream_video_only", 0x7e28_bc91_397e_e50f),
];

#[test]
fn demuxstreamtable_stream_bytes_unchanged() {
    let got: Vec<(&str, u64)> = streams().into_iter().map(|(n, f)| (n, fnv(&f))).collect();
    for g in &got {
        println!("(\"{}\", {:#018x}),", g.0, g.1);
    }
    assert_eq!(got, STREAM.to_vec(), "a streamed file moved");
}

/// A file too big to hold: writes of 1 MiB or more (the filler samples) are counted, not kept; the rest are logged.
#[derive(Clone, Default)]
struct Big(Rc<RefCell<(u64, Vec<(u64, Vec<u8>)>)>>);

impl Sink for Big {
    type Error = std::convert::Infallible;
    fn write_at(&mut self, off: u64, bytes: &[u8]) -> Result<(), Self::Error> {
        let mut b = self.0.borrow_mut();
        b.0 = b.0.max(off + bytes.len() as u64);
        if bytes.len() < 1 << 20 {
            b.1.push((off, bytes.to_vec()));
        }
        Ok(())
    }
}

const FILL: usize = 1 << 26;

/// Filler samples of track `t` (64 MiB, zero pages never touched) totalling `n` bytes.
fn fill(st: &mut Mp4Stream<Big>, t: usize, mut n: u64, dts: &mut i64) {
    while n > 0 {
        let k = n.min(FILL as u64) as usize;
        st.push(t, SampleSpec { data: vec![0u8; k], dts: *dts, pts: *dts, duration: 1024, keyframe: true }).unwrap();
        *dts += 1024;
        n -= k as u64;
    }
}

/// The file past 4 GiB: video samples of one byte whose chunk offsets step by exactly 2^32 - 1, then 2^32, then 2^32 + 1
/// (audio fillers between them); the moov is then `co64` on its own. The digest is over the first 64 bytes (ftyp and the
/// patched mdat header) and the moov; the total length and the finish's writes are returned too.
fn past_4g() -> (u64, u64, Vec<(u64, usize)>) {
    let big = Big::default();
    let mut st = Mp4Stream::begin(big.clone()).unwrap();
    let tb = Timebase { num: 1, den: 25 };
    let v = st.track(build::coded_video_spec(1, *b"avc1", Some(*b"avcC"), vec![1, 0x42, 0xc0, 0x1e], 64, 48, tb));
    let a = st.track(build::pcm16_spec(2, 48_000, 2));
    let mut adts = 0i64;
    let key = |i: i64| build::coded_video_sample(tb, i == 0, vec![0xA0 + i as u8], i, i);
    st.push(v, key(0)).unwrap();
    for (i, step) in [(1i64, (1u64 << 32) - 1), (2, 1u64 << 32), (3, (1u64 << 32) + 1)] {
        fill(&mut st, a, step - 1, &mut adts);
        st.push(v, key(i)).unwrap();
    }
    let moov_at = st.len();
    let mark = big.0.borrow().1.len();
    let (_, total) = st.finish(&Mp4Options::default(), &Mp4Extras::default()).unwrap();
    let b = big.0.borrow();
    assert_eq!(b.0, total);
    let mut head = vec![0u8; 64];
    let mut tail = vec![0u8; (total - moov_at) as usize];
    for (off, bytes) in &b.1 {
        for (k, &x) in bytes.iter().enumerate() {
            let o = off + k as u64;
            if o < 64 {
                head[o as usize] = x;
            } else if o >= moov_at {
                tail[(o - moov_at) as usize] = x;
            }
        }
    }
    let writes: Vec<(u64, usize)> = b.1[mark..].iter().map(|(o, x)| (*o, x.len())).collect();
    // The video track's co64 (the first trak's): its four offsets step by 2^32 - 1, 2^32, 2^32 + 1 from the mdat's body.
    let p = tail.windows(4).position(|w| w == b"co64").expect("co64 past 4 GiB");
    let rd = |at: usize| u64::from_be_bytes(tail[at..at + 8].try_into().unwrap());
    assert_eq!(u32::from_be_bytes(tail[p + 8..p + 12].try_into().unwrap()), 4);
    let first = u32::from_be_bytes(head[0..4].try_into().unwrap()) as u64 + 16;
    let got: Vec<u64> = (0..4).map(|k| rd(p + 12 + 8 * k)).collect();
    assert_eq!(got, vec![first, first + (1 << 32) - 1, first + (1 << 32) - 1 + (1 << 32), first + (1 << 32) - 1 + (1 << 32) + (1 << 32) + 1]);
    (fnv(&[head, tail].concat()), total, writes)
}

/// Measured on c14639468: the head + moov digest and the file's length.
const PAST_4G: (u64, u64) = (0xefbb_d484_f55b_fc8b, 12_884_905_263);

#[test]
fn demuxstreamtable_past_4g_offsets_at_the_escape_boundary() {
    let (h, total, writes) = past_4g();
    println!("past_4g: ({:#018x}, {}), finish writes {:?}", h, total, writes);
    assert_eq!((h, total), PAST_4G, "the file past 4 GiB moved");
}

/// Every write's (offset, length), nothing kept.
#[derive(Clone, Default)]
struct Log(Rc<RefCell<Vec<(u64, usize)>>>);

impl Sink for Log {
    type Error = std::convert::Infallible;
    fn write_at(&mut self, off: u64, bytes: &[u8]) -> Result<(), Self::Error> {
        self.0.borrow_mut().push((off, bytes.len()));
        Ok(())
    }
}

/// DEMUX-STREAM-TABLE (SR1396, MEASURE condition 2): the 2-hour shape's finish (180,000 avc1 frames with an IDR every 25,
/// 337,500 AAC units): how many writes it makes, how many of them land below the end already written (a box size whose
/// header left the 64 KiB buffer, and the mdat size), and how far back the furthest reaches. Every sink in the tree
/// takes such a write: it is the kind the mdat size's patch has always been.
#[test]
fn demuxstreamtable_two_hour_finish_writes() {
    let log = Log::default();
    let mut st = Mp4Stream::begin(log.clone()).unwrap();
    let tb = Timebase { num: 1, den: 25 };
    let vi = st.track(build::coded_video_spec(1, *b"avc1", Some(*b"avcC"), vec![1, 0x64, 0, 0x28], 1920, 1080, tb));
    let ai = st.track(build::mp4a_spec(2, 48_000, 2, &[0x11, 0x90], 3, 128_000));
    let mut a = 0usize;
    for k in 0..180_000usize {
        st.push(vi, build::coded_video_sample(tb, k % 25 == 0, vec![k as u8; 1 + k % 3], k as i64, k as i64)).unwrap();
        while (a + 1) * 1024 <= (k + 1) * 1920 {
            st.push(ai, build::mp4a_sample(a as u64, vec![a as u8; 1 + a % 3])).unwrap();
            a += 1;
        }
    }
    assert_eq!(a, 337_500);
    let moov_at = st.len();
    let mark = log.0.borrow().len();
    let (_, total) = st.finish(&Mp4Options::default(), &Mp4Extras::default()).unwrap();
    let w = log.0.borrow()[mark..].to_vec();
    let mut end = moov_at;
    let (mut appends, mut patches, mut reach, mut biggest, mut mdat) = (0usize, 0usize, 0u64, 0usize, Vec::new());
    for &(off, n) in &w {
        if off >= end {
            assert_eq!(off, end, "the moov is written in order");
            appends += 1;
            biggest = biggest.max(n);
            end = off + n as u64;
        } else if off < moov_at {
            mdat.push((off, n));
        } else {
            assert_eq!(n, 4, "a box size");
            patches += 1;
            reach = reach.max(end - off);
        }
    }
    assert_eq!(end, total);
    assert_eq!(mdat, vec![(40u64, 8usize)], "the mdat's size, as before");
    println!("2 h finish: moov {} B, {} appends (largest {} B), {} box sizes written back, the furthest {} B back; the mdat size at 40", total - moov_at, appends, biggest, patches, reach);
    assert_eq!((total - moov_at, appends, biggest, patches, reach), TWO_HOUR_FINISH);
}

/// Measured at SR1396 (moov bytes, appends, the largest append, box sizes written back, the furthest reach back).
const TWO_HOUR_FINISH: (u64, usize, usize, usize, u64) = (4_169_821, 64, 65_536, 14, 4_128_765);

/// STREAM-FMP4 (LEDGER SR1403): the one-shot's FRAGMENTED files, pinned on e7074884f BEFORE `mp4_fragmented` moved onto
/// the one fragment emitter (`build/frag.rs`): B pictures and not, AAC with its priming edit list, colour + btrt,
/// chapters, sdtp, sidx, mfra, a movie timescale, video only, and fragments of 1 and 7 samples.
fn fragmented() -> Vec<(&'static str, Vec<MediaTrack>, Mp4Options, Mp4Extras)> {
    let f = |n: usize| Mp4Options { fragment: n, ..Mp4Options::default() };
    let e = Mp4Extras::default;
    let vb = || video(30, true);
    let sdtp: Vec<u8> = (0..30u8).map(|i| if i % 10 == 0 { 0x20 } else { 0x10 | (i & 0x0c) }).collect();
    vec![
        ("frag_b_pcm", vec![vb(), pcm(2)], f(5), e()),
        ("frag_no_b_aac", vec![video(30, false), aac(2)], f(5), e()),
        ("frag_aac_edit", vec![vb(), aac(2)], f(5), Mp4Extras { edit_lists: vec![build::mp4a_edit_list(2, 48_000, 1024, 39 * 1024)], ..e() }),
        ("frag_colour_btrt", vec![vb(), aac(2)], f(5), Mp4Extras { colour: vec![(1, colour())], btrt: vec![(1, (5_000, 40_000, 39_000))], ..e() }),
        ("frag_chapters", vec![vb(), pcm(2)], f(5), Mp4Extras { chapters: chapters(), ..e() }),
        ("frag_sdtp", vec![vb()], f(5), Mp4Extras { sdtp: vec![(1, sdtp)], ..e() }),
        ("frag_sidx", vec![vb(), aac(2)], f(5), Mp4Extras { sidx: true, ..e() }),
        ("frag_mfra", vec![vb(), aac(2)], f(5), Mp4Extras { mfra: true, ..e() }),
        ("frag_movie_ts", vec![vb(), pcm(2)], Mp4Options { fragment: 5, movie_timescale: 90_000, ..Mp4Options::default() }, e()),
        ("frag_video_only", vec![video(30, false)], f(5), e()),
        ("frag_1", vec![vb(), aac(2)], f(1), Mp4Extras { mfra: true, ..e() }),
        ("frag_7", vec![vb(), pcm(2)], f(7), Mp4Extras { sidx: true, mfra: true, ..e() }),
    ]
}

/// Measured on e7074884f, in `fragmented` order.
const FRAGMENTED: [(&str, u64); 12] = [
    ("frag_b_pcm", 0x6541_6d5f_d553_0e9e),
    ("frag_no_b_aac", 0x0563_cd10_86ab_ddb4),
    ("frag_aac_edit", 0x2ae5_e1d9_7691_a410),
    ("frag_colour_btrt", 0xe59a_7057_6a45_d9f9),
    ("frag_chapters", 0xccee_5867_a8db_23bd),
    ("frag_sdtp", 0xd6f4_8f81_5c15_8a32),
    ("frag_sidx", 0x6ce3_e2d6_163d_9492),
    ("frag_mfra", 0xdf8b_f361_185f_3f82),
    ("frag_movie_ts", 0x2843_1a6c_e627_039b),
    ("frag_video_only", 0x5764_4f4c_bf4c_d209),
    ("frag_1", 0xa406_ebfc_ed67_4214),
    ("frag_7", 0x4aa9_5c20_60e9_1f74),
];

#[test]
fn streamfmp4_one_shot_fragmented_bytes_unchanged() {
    let got: Vec<(&str, u64)> = fragmented().into_iter().map(|(n, t, o, x)| (n, fnv(&build::mp4_with(&t, &o, &x)))).collect();
    for g in &got {
        println!("(\"{}\", {:#018x}),", g.0, g.1);
    }
    assert_eq!(got, FRAGMENTED.to_vec(), "a fragmented one-shot file moved");
}
