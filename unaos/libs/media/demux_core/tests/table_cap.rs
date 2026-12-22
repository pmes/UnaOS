// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! STRIATABLECAP (LEDGER SR1580): the sample table an open may hold (`OpenOptions::table_max`). A file states its sample
//! counts in a few bytes (a `trun` with no per-sample field, an `stsz` with one size, a lace of empty frames), so the count is
//! refused by name before anything it sizes is allocated; the heap an accepted table peaks at is measured and pinned, so a
//! face can divide its room by it. Measured by a counting allocator, per thread, in this binary of its own.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::Arc;

use demux_core::build::{self, MkvOptions, Mp4Extras, Mp4Options};
use demux_core::{Demuxer, Error, OpenOptions, ReadAt, Sample, SAMPLE_TABLE};

mod spans_src;
use spans_src::Src;

thread_local! {
    static LIVE: Cell<isize> = const { Cell::new(0) };
    static PEAK: Cell<isize> = const { Cell::new(0) };
}
struct Counting;
fn add(n: isize) {
    let _ = LIVE.try_with(|l| {
        l.set(l.get() + n);
        let _ = PEAK.try_with(|p| p.set(p.get().max(l.get())));
    });
}
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        add(l.size() as isize);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        add(-(l.size() as isize));
        unsafe { System.dealloc(p, l) }
    }
}
#[global_allocator]
static A: Counting = Counting;

const S: usize = std::mem::size_of::<Sample>();

/// `f`'s answer and the heap it peaked at above what was live before it.
fn peak<T>(f: impl FnOnce() -> T) -> (T, usize) {
    let base = LIVE.with(|l| l.get());
    PEAK.with(|p| p.set(base));
    let r = f();
    (r, (PEAK.with(|p| p.get()) - base) as usize)
}

fn bx(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    [&((body.len() + 8) as u32).to_be_bytes()[..], kind, body].concat()
}
fn w(x: &[u32]) -> Vec<u8> {
    x.iter().flat_map(|v| v.to_be_bytes()).collect()
}
fn moov(stbls: &[Vec<u8>]) -> Vec<u8> {
    let mut mv = bx(b"mvhd", &w(&[0, 0, 0, 1000, 0]));
    for (i, stbl) in stbls.iter().enumerate() {
        let mdia = bx(b"mdia", &[bx(b"mdhd", &w(&[0, 0, 0, 1000, 0])), bx(b"minf", &bx(b"stbl", stbl))].concat());
        mv.extend(bx(b"trak", &[bx(b"tkhd", &w(&[0, 0, 0, i as u32 + 1])), mdia].concat()));
    }
    [bx(b"ftyp", b"isom"), bx(b"moov", &mv)].concat()
}
/// A fragmented MP4 whose one moof states `counts[i]` samples of no bytes on track i + 1: 12 bytes a track say it.
fn frag(counts: &[u32]) -> Vec<u8> {
    let trafs: Vec<u8> = counts.iter().enumerate().flat_map(|(i, &n)| bx(b"traf", &[bx(b"tfhd", &w(&[0, i as u32 + 1])), bx(b"trun", &w(&[0, n]))].concat())).collect();
    [moov(&vec![Vec::new(); counts.len()]), bx(b"moof", &trafs)].concat()
}
/// A progressive MP4 whose `stsz` states `counts[i]` samples of one byte each, all in one chunk.
fn progressive(counts: &[u32]) -> Vec<u8> {
    let stbl = |&n: &u32| [bx(b"stsz", &w(&[0, 1, n])), bx(b"stco", &w(&[0, 1, 0])), bx(b"stsc", &w(&[0, 1, 1, n, 1])), bx(b"stts", &w(&[0, 1, n, 1]))].concat();
    moov(&counts.iter().map(stbl).collect::<Vec<_>>())
}
/// A WebM of `blocks` SimpleBlocks, each a fixed lace of 256 empty frames: 7 bytes state 14,336 bytes of table.
fn laced(blocks: usize) -> Vec<u8> {
    let el = |id: &[u8], b: &[u8]| [id, &(b.len() as u64 | 1 << 56).to_be_bytes()[..], b].concat();
    let te = [el(&[0xD7], &[1]), el(&[0x83], &[1]), el(&[0x86], b"V_VP8")].concat();
    let cl = [el(&[0xE7], &[0]), [0xA3, 0x85, 0x81, 0, 0, 0x84, 255].repeat(blocks)].concat();
    let seg = [el(&[0x16, 0x54, 0xAE, 0x6B], &el(&[0xAE], &te)), el(&[0x1F, 0x43, 0xB6, 0x75], &cl)].concat();
    [el(&[0x1A, 0x45, 0xDF, 0xA3], &el(&[0x42, 0x82], b"webm")), el(&[0x18, 0x53, 0x80, 0x67], &seg)].concat()
}
fn open(file: Vec<u8>, opts: OpenOptions) -> (Result<Demuxer, Error>, usize) {
    let src = Src::new(file, 32 * 1024);
    peak(|| Demuxer::open_at(src, opts))
}
fn whole() -> OpenOptions {
    OpenOptions { paged_table: false, ..Default::default() }
}
fn cap(n: usize) -> OpenOptions {
    OpenOptions { table_max: (n * S) as u64, ..whole() }
}
fn refused(r: &Result<Demuxer, Error>, asked: usize, cap: u64) {
    match r {
        Err(e) => assert_eq!(e, &Error::TooBig { what: SAMPLE_TABLE, asked: (asked * S) as u64, cap }),
        Ok(d) => panic!("opened with {} samples", d.samples().len()),
    }
}

/// The most heap a refused open may touch: the small file's window, its header regions, its tracks (3,132 B measured).
const REFUSED_PEAK: usize = 8 * 1024;

#[test]
fn a_stated_count_is_refused_before_anything_it_sizes_is_allocated() {
    let d = OpenOptions::default().table_max;
    assert_eq!(d, 256 << 20);
    for counts in [&[10_000_000][..], &[u32::MAX], &[4_793_491], &[1_198_373, 1_198_373, 1_198_373, 1_198_373], &[4_793_490, 1]] {
        for (name, file) in [("trun", frag(counts)), ("stsz", progressive(counts))] {
            let len = file.len();
            let (r, p) = open(file, whole());
            println!("{name} {counts:?}: file {len} B, peak {p} B: {}", r.as_ref().err().unwrap());
            refused(&r, counts.iter().map(|&n| n as usize).sum(), d);
            assert!(p <= REFUSED_PEAK, "{name} {counts:?}: peak {p}");
        }
    }
    assert_eq!(open(frag(&[10_000_000]), whole()).0.err().unwrap().to_string(), "a sample table of 560000000 B is above the cap of 268435456 B");
}

#[test]
fn the_cap_is_exact_and_over_all_tracks() {
    assert_eq!(frag(&[1000]).len(), 180, "the file SR1580 measured");
    for make in [frag as fn(&[u32]) -> Vec<u8>, progressive] {
        let n = |c: &[u32], m: usize| open(make(c), OpenOptions { ..cap(m) }).0;
        // the progressive samples carry one byte each: only the count is under test, so the end check may refuse the file
        let fits = |r: Result<Demuxer, Error>| !matches!(r, Err(Error::TooBig { .. }));
        assert!(fits(n(&[1000], 1000)));
        refused(&n(&[1001], 1000), 1001, 1000 * S as u64);
        assert!(fits(n(&[600, 400], 1000)));
        refused(&n(&[600, 401], 1000), 1001, 1000 * S as u64);
    }
    assert_eq!(open(frag(&[600, 400]), cap(1000)).0.unwrap().samples().len(), 1000);
    assert_eq!(open(laced(4), cap(1024)).0.unwrap().samples().len(), 1024);
    refused(&open(laced(5), cap(1024)).0, 1280, 1024 * S as u64);
    // above 1 GiB the option has no effect, on a source and on bytes in hand
    refused(&open(frag(&[u32::MAX]), OpenOptions { table_max: u64::MAX, ..whole() }).0, u32::MAX as usize, 1 << 30);
    refused(&Demuxer::open(frag(&[u32::MAX])), u32::MAX as usize, 1 << 30);
}

/// The figures of `OpenOptions::table_max`'s doc: the peak over the table while it is built.
#[test]
fn the_heap_peak_over_the_table_is_what_the_option_says() {
    let many = |n: usize| [moov(&[Vec::new()]), bx(b"moof", &bx(b"traf", &[bx(b"tfhd", &w(&[0, 1])), bx(b"trun", &w(&[0, 100]))].concat())).repeat(n)].concat();
    let mut worst = (0.0f64, 0.0f64);
    for (name, file, stated) in [
        ("one run, one track", frag(&[1_000_000]), true),
        ("one run, four tracks", frag(&[250_000; 4]), true),
        ("one run, two uneven tracks", frag(&[999_000, 1_000]), true),
        ("5,243 fragments of 100 (just past a doubling)", many(5_243), false),
        ("laces, 524,288 (a full doubling)", laced(2_048), false),
        ("laces, 524,544 (just past it)", laced(2_049), false),
    ] {
        let (r, p) = open(file, whole());
        let n = r.unwrap().samples().len();
        let x = p as f64 / (n * S) as f64;
        println!("{name}: {n} samples, table {} B, peak {p} B = {x:.2} x", n * S);
        if stated { worst.0 = worst.0.max(x) } else { worst.1 = worst.1.max(x) }
    }
    assert!(worst.0 <= 2.01, "stated at once: {worst:?}");
    assert!(worst.1 <= 3.1, "gathered: {worst:?}");
}

#[test]
fn a_window_past_the_cap_keeps_its_cursor_and_reads_on_with_more_room() {
    let t = || build::test_pattern_track(1, 16, 16, 25, 100, 10);
    let mp4 = build::mp4_with(&[t()], &Mp4Options { fragment: 10, ..Default::default() }, &Mp4Extras { sidx: true, ..Default::default() });
    let webm = build::mkv(&[t()], &MkvOptions { webm: true, cluster_blocks: 10, ..Default::default() });
    // a fragment states its run of 10 at once; a Cluster's blocks are asked one by one
    for (name, file, asked) in [("sidx", mp4, 30), ("cue-less", webm, 26)] {
        let all: Vec<i64> = {
            let mut d = Demuxer::open(file.clone()).unwrap();
            std::iter::from_fn(|| d.next_packet()).map(|p| p.pts).collect()
        };
        assert_eq!(all.len(), 100);
        let mut d = Demuxer::open_indexed_at(Src::new(file, 32 * 1024), OpenOptions { cueless_lazy: true, ..cap(25) }).unwrap();
        assert!(d.indexed(), "{name}");
        let mut got = Vec::new();
        let e = loop {
            match d.try_next_packet() {
                Ok(p) => got.push(p.expect("a refusal is never the end of the stream").pts),
                Err(e) => break e,
            }
        };
        assert_eq!((got.len(), &e), (20, &Error::TooBig { what: SAMPLE_TABLE, asked: asked * S as u64, cap: 25 * S as u64 }), "{name}");
        assert_eq!(d.try_next_packet().unwrap_err(), e, "{name}: asked again, answered alike");
        assert!(d.index_trusted(), "{name}: the face's cap is not the file's fault");
        d.set_table_max(1 << 20);
        while let Some(p) = d.try_next_packet().unwrap() {
            got.push(p.pts);
        }
        assert_eq!(got, all, "{name}");
    }
}

#[test]
fn a_walk_refused_by_the_cap_goes_on_with_more_room() {
    let file = build::mkv(&[build::test_pattern_track(1, 16, 16, 25, 100, 10)], &MkvOptions { webm: true, cluster_blocks: 10, ..Default::default() });
    let mut d = Demuxer::open_indexed_at(Src::new(file, 32 * 1024), OpenOptions { cueless_lazy: true, ..cap(5) }).unwrap();
    assert!(d.cueless());
    assert!(matches!(d.walk(i64::MAX, 100), Err(Error::TooBig { what: SAMPLE_TABLE, .. })));
    assert!(d.walk_stopped().is_none() && d.index_trusted());
    d.set_table_max(1 << 20);
    assert_eq!(d.walk(i64::MAX, 100).unwrap(), demux_core::walk::Walked::Whole);
}

/// A paged table is not held, so a long film opens in a small room; the same film's whole table is refused there.
#[test]
fn a_paged_film_opens_in_a_small_room() {
    let f = demux_core::testkit::film(false);
    let small = OpenOptions { table_max: 1 << 20, ..Default::default() };
    let (d, p) = peak(|| Demuxer::open_at(f.clone(), small).unwrap());
    let n: u64 = d.tracks().iter().map(|t| t.sample_count).sum();
    println!("2-hour film, paged: {n} samples, peak {p} B");
    assert!(d.paged() && n == 517_500 && p < 1 << 20);
    refused(&Demuxer::open_at(f.clone(), OpenOptions { paged_table: false, ..small }), 517_500, 1 << 20);
    assert_eq!(Demuxer::open_at(f, whole()).unwrap().samples().len(), 517_500, "whole under the default");
}

/// Every media file the tree tracks (and the staged audio vectors, when they are there) opens under the default.
#[test]
fn every_vector_and_evidence_file_fits_the_default() {
    fn walk(d: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let p = e.path();
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                if p.file_name().is_some_and(|n| n != "target" && n != "src") {
                    walk(&p, out);
                }
            } else if p.extension().is_some_and(|x| ["mp4", "m4a", "m4v", "mov", "mkv", "webm", "mka", "wav"].iter().any(|k| x == *k)) {
                out.push(p);
            }
        }
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../..");
    let mut files = Vec::new();
    for d in ["unaos/libs/media", "docs/dev/evidence", "handlers", "libs"] {
        walk(&root.join(d), &mut files);
    }
    let (mut opened, mut most) = (0, (0, String::new()));
    for p in &files {
        let src: Arc<dyn ReadAt> = Src::new(std::fs::read(p).unwrap(), 32 * 1024);
        let wav = demux_core::wav::is_wav_at(&*src).unwrap_or(false);
        let r = if wav { Demuxer::open_wav_at(src, whole()) } else { Demuxer::open_at(src, whole()) };
        match r {
            Ok(d) => {
                opened += 1;
                most = most.max((d.samples().len(), p.file_name().unwrap().to_string_lossy().into_owned()));
            }
            Err(e) => assert!(!matches!(e, Error::TooBig { .. }), "{}: {e}", p.display()),
        }
    }
    println!("{opened} of {} files opened; the longest table: {} samples ({})", files.len(), most.0, most.1);
    assert!(opened >= 9, "the tracked media are nine files: {opened}");
}
