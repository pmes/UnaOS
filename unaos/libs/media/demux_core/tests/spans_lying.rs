// SPDX-License-Identifier: LGPL-3.0-or-later
//! DEMUX-LYING (LEDGER SR1422): files that lie about their own numbers. Each case is a real container whose one field
//! claims what no byte backs (a count of 2^32 samples, an offset at the top of u64, a time at the top of i64, a lace
//! whose sizes add past usize). Every open kind must answer in bounded time with no single allocation above 1 GiB
//! (this binary's allocator refuses one, which aborts the run): the named refusal, or the samples the file does hold.
//! Measured against the reader at 33fc0ac51 before the fix (one abort, one hang, eight panics):
//! docs/dev/evidence/wave36-seat/demuxspans/logs/lying-today.txt.

use std::alloc::{GlobalAlloc, Layout, System};

mod spans_src;

use demux_core::build::{self, Mp4Extras, Mp4Options};
use demux_core::{Demuxer, Timebase};

/// One allocation above this is refused (null), which aborts the test binary: an over-allocation is a red run, never a
/// machine out of memory.
const CAP: usize = 1 << 30;
struct Capped;
unsafe impl GlobalAlloc for Capped {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        if l.size() > CAP { std::ptr::null_mut() } else { unsafe { System.alloc(l) } }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        if n > CAP { std::ptr::null_mut() } else { unsafe { System.realloc(p, l, n) } }
    }
}
#[global_allocator]
static A: Capped = Capped;

// ---- an MP4 box tree (32-bit sizes; the writer's files) ----
#[derive(Clone)]
struct Bx {
    kind: [u8; 4],
    body: Vec<u8>,
    kids: Option<Vec<Bx>>,
}
const CONT: [&[u8; 4]; 11] = [b"moov", b"trak", b"mdia", b"minf", b"stbl", b"edts", b"mvex", b"moof", b"traf", b"udta", b"dinf"];
fn parse(b: &[u8]) -> Vec<Bx> {
    let mut out = Vec::new();
    let mut p = 0;
    while p + 8 <= b.len() {
        let size = u32::from_be_bytes(b[p..p + 4].try_into().unwrap()) as usize;
        let kind: [u8; 4] = b[p + 4..p + 8].try_into().unwrap();
        let body = b[p + 8..p + size].to_vec();
        let kids = CONT.contains(&&kind).then(|| parse(&body));
        out.push(Bx { kind, body, kids });
        p += size;
    }
    out
}
fn ser(v: &[Bx]) -> Vec<u8> {
    let mut out = Vec::new();
    for b in v {
        let body = match &b.kids {
            Some(k) => ser(k),
            None => b.body.clone(),
        };
        out.extend_from_slice(&((body.len() + 8) as u32).to_be_bytes());
        out.extend_from_slice(&b.kind);
        out.extend_from_slice(&body);
    }
    out
}
fn at<'a>(v: &'a mut [Bx], path: &[&[u8; 4]]) -> &'a mut Bx {
    let b = v.iter_mut().find(|b| &b.kind == path[0]).expect("box on the path");
    if path.len() == 1 { b } else { at(b.kids.as_mut().unwrap(), &path[1..]) }
}
fn edit(file: &[u8], path: &[&[u8; 4]], f: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
    let mut t = parse(file);
    f(&mut at(&mut t, path).body);
    ser(&t)
}
fn pattern(opts: &Mp4Options) -> Vec<u8> {
    build::mp4(&[build::test_pattern_track(1, 16, 16, 25, 10, 5)], opts)
}
fn reordered() -> Vec<u8> {
    let tb = Timebase { num: 1, den: 25 };
    let units = (0..10).map(|k| (k % 5 == 0, vec![k as u8; 40], k as i64, k as i64 + if k % 2 == 1 { 2 } else { 0 }));
    let t = build::coded_video_track(build::coded_video_spec(1, *b"avc1", Some(*b"avcC"), vec![1, 0x64, 0, 0x28], 64, 64, tb), tb, units);
    build::mp4_with(&[t], &Mp4Options::default(), &Mp4Extras::default())
}
fn be32(v: &mut [u8], o: usize, x: u32) {
    v[o..o + 4].copy_from_slice(&x.to_be_bytes());
}
fn be64(v: &mut [u8], o: usize, x: u64) {
    v[o..o + 8].copy_from_slice(&x.to_be_bytes());
}
const STBL: [&[u8; 4]; 5] = [b"moov", b"trak", b"mdia", b"minf", b"stbl"];
fn stbl(kind: &'static [u8; 4]) -> Vec<&'static [u8; 4]> {
    let mut p = STBL.to_vec();
    p.push(kind);
    p
}
fn elst(entries: &[(u64, i64)]) -> Vec<u8> {
    let mut v = vec![1, 0, 0, 0];
    v.extend_from_slice(&(entries.len() as u32).to_be_bytes());
    for &(dur, mt) in entries {
        v.extend_from_slice(&dur.to_be_bytes());
        v.extend_from_slice(&mt.to_be_bytes());
        v.extend_from_slice(&0x10000u32.to_be_bytes());
    }
    v
}

// ---- Matroska by hand (8-byte sizes everywhere) ----
fn el(id: &[u8], body: &[u8]) -> Vec<u8> {
    let mut v = id.to_vec();
    v.push(0x01);
    v.extend_from_slice(&(body.len() as u64).to_be_bytes()[1..]);
    v.extend_from_slice(body);
    v
}
fn u(x: u64) -> Vec<u8> {
    x.to_be_bytes().to_vec()
}
fn mkv(scale: u64, dd: Option<u64>, clusters: &[Vec<u8>]) -> Vec<u8> {
    let mut f = el(&[0x1A, 0x45, 0xDF, 0xA3], &el(&[0x42, 0x82], b"webm"));
    let info = el(&[0x15, 0x49, 0xA9, 0x66], &el(&[0x2A, 0xD7, 0xB1], &u(scale)));
    let mut te = [el(&[0xD7], &u(1)), el(&[0x83], &u(1)), el(&[0x86], b"V_VP8")].concat();
    if let Some(d) = dd {
        te.extend(el(&[0x23, 0xE3, 0x83], &u(d)));
    }
    let tracks = el(&[0x16, 0x54, 0xAE, 0x6B], &el(&[0xAE], &te));
    let mut seg = [info, tracks].concat();
    for c in clusters {
        seg.extend_from_slice(c);
    }
    f.extend(el(&[0x18, 0x53, 0x80, 0x67], &seg));
    f
}
fn cluster(ts: u64, blocks: &[Vec<u8>]) -> Vec<u8> {
    let mut b = el(&[0xE7], &u(ts));
    for x in blocks {
        b.extend_from_slice(x);
    }
    el(&[0x1F, 0x43, 0xB6, 0x75], &b)
}
fn simple(rel: i16, flags: u8, rest: &[u8]) -> Vec<u8> {
    let mut b = vec![0x81];
    b.extend_from_slice(&rel.to_be_bytes());
    b.push(flags);
    b.extend_from_slice(rest);
    el(&[0xA3], &b)
}

/// Every lying case: (name, the file, what open / open_partial / open_indexed answer: `Ok(samples)` or the refusal's words).
pub fn cases() -> Vec<(&'static str, Vec<u8>, [Result<usize, &'static str>; 3])> {
    let d = Mp4Options::default;
    let frag = || Mp4Options { fragment: 5, ..Default::default() };
    let edited = || pattern(&Mp4Options { edits: vec![(1, 0, 0)], ..Default::default() });
    let all = |r: Result<usize, &'static str>| [r, r, r];
    let mut lace = vec![255u8];
    for _ in 0..255 {
        lace.extend_from_slice(&[0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFE]);
    }
    lace.extend_from_slice(&[9, 9, 9]);
    let mut seg_past = mkv(1_000_000, None, &[cluster(0, &[simple(0, 0x80, &[1])])]);
    let k = seg_past.windows(4).position(|w| w == [0x18, 0x53, 0x80, 0x67]).unwrap();
    seg_past[k + 4..k + 12].copy_from_slice(&[0x01, 0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFE]);
    let mut largesize = vec![0, 0, 0, 1, b'f', b't', b'y', b'p'];
    largesize.extend_from_slice(&(1u64 << 63).to_be_bytes());
    largesize.extend_from_slice(&pattern(&d())[8..]);
    vec![
        ("mp4-control", pattern(&d()), all(Ok(10))),
        (
            "mp4-top-largesize-2^63",
            largesize,
            [Err("invalid container: box size outside its parent"), Err("invalid container: no moov box"), Err("invalid container: box size outside its parent")],
        ),
        (
            "mp4-stsz-fixed1-count-u32max",
            edit(&pattern(&d()), &stbl(b"stsz"), |b| {
                be32(b, 4, 1);
                be32(b, 8, u32::MAX);
                b.truncate(12);
            }),
            all(Err("unsupported container feature: a sample table larger than 1 GiB")),
        ),
        (
            "mp4-co64-offset-u64max",
            edit(&pattern(&Mp4Options { co64: true, ..Default::default() }), &stbl(b"co64"), |b| be64(b, 8, u64::MAX - 4)),
            all(Err("invalid container: chunk offset overflows")),
        ),
        (
            "mp4-ctts-count-u32max",
            edit(&reordered(), &stbl(b"ctts"), |b| {
                let n = u32::from_be_bytes(b[4..8].try_into().unwrap()) as usize;
                for k in 0..n {
                    be32(b, 8 + 8 * k, u32::MAX);
                }
            }),
            all(Ok(10)),
        ),
        (
            "mp4-elst-empty-sum-overflow",
            edit(&edited(), &[b"moov", b"trak", b"edts", b"elst"], |b| *b = elst(&[(i64::MAX as u64, -1), (i64::MAX as u64, -1), (10, 0)])),
            all(Err("invalid container: edit list times overflow")),
        ),
        (
            "mp4-elst-media-time-i64min",
            edit(&edited(), &[b"moov", b"trak", b"edts", b"elst"], |b| *b = elst(&[(10, i64::MIN)])),
            all(Err("invalid container: presentation times overflow")),
        ),
        ("fmp4-control", pattern(&frag()), all(Ok(10))),
        (
            "fmp4-tfdt-near-i64max",
            edit(&pattern(&frag()), &[b"moof", b"traf", b"tfdt"], |b| {
                let mut v = vec![1, 0, 0, 0];
                v.extend_from_slice(&(i64::MAX as u64 - 4).to_be_bytes());
                *b = v;
            }),
            all(Err("invalid container: decode times overflow")),
        ),
        (
            "fmp4-tfhd-base-u64max",
            edit(&pattern(&frag()), &[b"moof", b"traf", b"tfhd"], |b| {
                let id = u32::from_be_bytes(b[4..8].try_into().unwrap());
                let mut v = vec![0, 0, 0, 1];
                v.extend_from_slice(&id.to_be_bytes());
                v.extend_from_slice(&(u64::MAX - 4).to_be_bytes());
                *b = v;
            }),
            all(Ok(10)),
        ),
        ("fmp4-trun-count-u32max", edit(&pattern(&frag()), &[b"moof", b"traf", b"trun"], |b| be32(b, 4, u32::MAX)), all(Err("truncated container"))),
        (
            "fmp4-trun-no-fields-count-u32max",
            edit(&pattern(&frag()), &[b"moof", b"traf", b"trun"], |b| *b = [0, 0, 0, 0].into_iter().chain(u32::MAX.to_be_bytes()).collect()),
            all(Err("unsupported container feature: a sample table larger than 1 GiB")),
        ),
        ("mkv-control", mkv(1_000_000, None, &[cluster(0, &[simple(0, 0x80, &[1, 2, 3]), simple(40, 0, &[4, 5])])]), all(Ok(2))),
        (
            "mkv-cluster-ts-i64max-plus-rel",
            mkv(1_000_000, None, &[cluster(i64::MAX as u64, &[simple(1, 0x80, &[1, 2, 3])])]),
            all(Err("invalid container: block times overflow")),
        ),
        ("mkv-ebml-lace-size-sum", mkv(1_000_000, None, &[cluster(0, &[simple(0, 0x80 | (3 << 1), &lace)])]), all(Err("invalid container: EBML lace sizes overflow"))),
        (
            "mkv-defaultduration-2^62-laced",
            mkv(1_000_000, Some(1 << 62), &[cluster(0, &[simple(0, 0x80 | (1 << 1), &[3, 1, 1, 1, 7, 7, 7, 7])])]),
            all(Err("invalid container: block times overflow")),
        ),
        ("mkv-pts-min-and-max-fill", mkv(1, None, &[cluster(1 << 63, &[simple(0, 0x80, &[1])]), cluster(i64::MAX as u64, &[simple(0, 0x80, &[2])])]), all(Ok(2))),
        ("mkv-segment-size-past-end", seg_past, all(Err("truncated container"))),
    ]
}

/// What one open kind answers, in this harness's words: `Ok(samples)` or the refusal's Display.
fn answer(r: Result<Demuxer, demux_core::Error>) -> Result<usize, String> {
    r.map(|d| d.samples().len()).map_err(|e| e.to_string())
}

#[test]
fn every_lying_file_is_answered_by_name_in_bounded_time_on_the_slice() {
    let cases = cases();
    assert_eq!(cases.len(), 18);
    for (name, file, want) in cases {
        let opens: [fn(Vec<u8>) -> Result<Demuxer, demux_core::Error>; 3] = [Demuxer::open, Demuxer::open_partial, Demuxer::open_indexed];
        for (k, open) in opens.iter().enumerate() {
            let t0 = std::time::Instant::now();
            let got = answer(open(file.clone()));
            let ms = t0.elapsed().as_millis();
            assert!(ms < 2_000, "{name} open kind {k}: {ms} ms");
            assert_eq!(got, want[k].map_err(String::from), "{name} open kind {k}");
        }
    }
}

#[test]
fn every_lying_file_is_answered_alike_over_a_source() {
    // DEMUX-READ-SPANS (SR1423): the same answers through the window, 32 KiB and 1-byte reads.
    for (name, file, want) in cases() {
        for (k, kind) in spans_src::KINDS.iter().enumerate() {
            for max in [32 * 1024, 1] {
                let t0 = std::time::Instant::now();
                let got = answer(spans_src::open_src(*kind, spans_src::Src::new(file.clone(), max)));
                assert!(t0.elapsed().as_millis() < 2_000, "{name} {kind:?} max={max}");
                assert_eq!(got, want[k].map_err(String::from), "{name} {kind:?} max={max}");
            }
        }
    }
}

#[test]
fn every_lying_file_is_answered_in_bounded_time_by_the_cueless_open() {
    // DEMUX-MKV-NOCUES (SR1474): the head-only open of a file without Cues, over a source: an answer (an open or a named
    // refusal) in bounded time, never a panic, and a stream that ends.
    // DEMUXSIZE (SR10603): the by-Cluster open too, its Cues hints
    let lazy = demux_core::OpenOptions { cueless_lazy: true, ..Default::default() };
    let held = demux_core::OpenOptions { by_cluster: true, window_max: 64, ..Default::default() };
    for (name, file, _) in cases() {
        for (max, o) in [(32 * 1024, lazy), (1, lazy), (32 * 1024, held), (1, held)] {
            let t0 = std::time::Instant::now();
            if let Ok(mut d) = Demuxer::open_indexed_at(spans_src::Src::new(file.clone(), max), o) {
                let mut n = 0;
                while let Ok(Some(_)) = d.try_next_packet() {
                    n += 1;
                    assert!(n < 1_000_000, "{name}: a stream that ends");
                }
                let _ = d.seek_track(0, 1_000_000_000);
            }
            assert!(t0.elapsed().as_millis() < 2_000, "{name} max={max}");
        }
    }
}
