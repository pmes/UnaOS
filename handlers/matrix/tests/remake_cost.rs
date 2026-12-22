// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! THUMB-REMAKE-COST (LEDGER SR1593): what a thumbnail costs to make, per kind and size, on this machine, from a COLD
//! file, and what a folder of 5,000 mixed files costs. A measure, not a gate: both tests are ignored, print their
//! table and assert no time. Run in release, one at a time, with `REMAKE_DIR` = the files
//! docs/dev/evidence/wave36-seat/thumbstore/make-fixtures.sh wrote (nothing fetched).
//!
//! Cold: the file is synced and its pages dropped (`posix_fadvise` DONTNEED, this file's only) before every run. The
//! peak is a counting allocator's, above what was held before the call. Bytes and reads are the worker's own source's.

#[path = "../../../unaos/libs/media/pixel_core/tests/common/jpeg_synth.rs"]
#[allow(dead_code)]
mod jpeg_synth;

use std::alloc::{GlobalAlloc, Layout, System};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

use gneiss_pal::dsp::file_at;
use matrix::thumbs::{Config, HostDecoders, ThumbClient, ThumbService, open_regular};
use thumb_core::{Caps, Counted, Kind, ReadAt, Thumb, make};
use usage_core::browse::{self, Mode, Row, View};
use usage_core::card::{Ask, Preview, PreviewKind, Previews, kind_of};

struct Counting;
static NOW: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let n = NOW.fetch_add(l.size(), Relaxed) + l.size();
        PEAK.fetch_max(n, Relaxed);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        NOW.fetch_sub(l.size(), Relaxed);
        unsafe { System.dealloc(p, l) }
    }
}
#[global_allocator]
static A: Counting = Counting;

fn dir() -> PathBuf {
    PathBuf::from(std::env::var("REMAKE_DIR").expect("REMAKE_DIR: the fixtures' folder"))
}

/// Drop this file's pages (written back first), so the next read is the disk's.
fn cold(p: &Path) {
    let f = std::fs::File::open(p).unwrap();
    f.sync_all().unwrap();
    rustix::fs::fadvise(&f, 0, None, rustix::fs::Advice::DontNeed).unwrap();
}

/// A 24-megapixel ARW (6016 x 4000) by raw_core's writer, its embedded preview a 1616 x 1080 JPEG as a Sony's is:
/// the JPEG is appended and IFD0's and IFD1's tags 513 / 514 pointed at it.
fn arw(path: &Path, coding: raw_core::synth::Coding) {
    use jpeg_synth::*;
    let (w, h) = (6016u32, 4000u32);
    let max = if coding == raw_core::synth::Coding::Craw { 2047 } else { 16383 };
    let samples: Vec<u16> = (0..h).flat_map(|y| (0..w).map(move |x| ((photo(0, x as usize, y as usize, w as usize, h as usize) as u32 * max / 255) as u16).max(64))).collect();
    let mut b = raw_core::synth::arw(w, h, &samples, coding);
    let jpg = jpeg_synth::write(&Spec::new(1616, 1080, S422, photo));
    let (at, len) = (b.len() as u32, jpg.len() as u32);
    let u16_at = |b: &[u8], o: usize| u16::from_le_bytes([b[o], b[o + 1]]);
    let mut ifd = u32::from_le_bytes(b[4..8].try_into().unwrap()) as usize;
    while ifd != 0 {
        let n = u16_at(&b, ifd) as usize;
        for k in 0..n {
            let e = ifd + 2 + 12 * k;
            match u16_at(&b, e) {
                513 => b[e + 8..e + 12].copy_from_slice(&at.to_le_bytes()),
                514 => b[e + 8..e + 12].copy_from_slice(&len.to_le_bytes()),
                _ => {}
            }
        }
        let next = ifd + 2 + 12 * n;
        ifd = u32::from_le_bytes(b[next..next + 4].try_into().unwrap()) as usize;
    }
    b.extend_from_slice(&jpg);
    std::fs::write(path, b).unwrap();
}

/// The files the test writes itself (once).
fn made_here(d: &Path) {
    use jpeg_synth::*;
    let p = d.join("raw-24mp-craw.arw");
    if !p.exists() {
        arw(&p, raw_core::synth::Coding::Craw);
        arw(&d.join("raw-24mp-14bit.arw"), raw_core::synth::Coding::Plain14);
        let s = Spec { progressive: true, ..Spec::new(4000, 3000, S420, photo) };
        std::fs::write(d.join("jpg-12mp-progressive.jpg"), jpeg_synth::write(&s)).unwrap();
    }
}

fn files(d: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(d).unwrap().map(|e| e.unwrap().path()).filter(|p| p.is_file()).collect();
    v.sort();
    v
}

fn says(t: &Thumb) -> String {
    match t {
        Thumb::Still { pic, .. } => format!("picture {}x{}", pic.w, pic.h),
        Thumb::Strip { peaks, .. } => format!("strip of {}", peaks.len()),
        o => format!("{o:?}"),
    }
}

#[test]
#[ignore]
fn thumbremakecost_per_kind() {
    let d = dir();
    made_here(&d);
    let caps = Caps::HOST;
    println!("REMAKE | file | bytes | shows | cold ms (median of 5, least-most) | bytes read | reads | peak MB |");
    for p in files(&d) {
        let name = p.file_name().unwrap().to_string_lossy().into_owned();
        let len = std::fs::metadata(&p).unwrap().len();
        let Some(kind) = kind_of(&name) else { continue };
        let (mut times, mut last) = (Vec::new(), String::new());
        let (mut read, mut reads, mut peak) = (0, 0, 0);
        for _ in 0..5 {
            cold(&p);
            let base = NOW.load(Relaxed);
            PEAK.store(base, Relaxed);
            let t = Instant::now();
            match kind {
                PreviewKind::Text => {
                    // The worker's text head: the ONE open, at most the card's bytes.
                    use std::io::Read;
                    let (f, _) = open_regular(&p).unwrap();
                    let mut b = Vec::new();
                    f.take(usage_core::card::MAX_BYTES as u64).read_to_end(&mut b).unwrap();
                    (read, reads, last) = (b.len() as u64, 1, format!("{} lines", String::from_utf8_lossy(&b).lines().take(6).count()));
                }
                k => {
                    let (f, _) = open_regular(&p).unwrap();
                    let src = Counted::new(file_at::from_file(f).unwrap(), u64::MAX, Arc::new(AtomicBool::new(false)));
                    let k = match k {
                        PreviewKind::Picture => Kind::Picture,
                        PreviewKind::Film => Kind::Film,
                        _ => Kind::Sound,
                    };
                    let t = make(k, src.clone() as Arc<dyn ReadAt>, &caps, &Arc::new(AtomicBool::new(false)), &mut HostDecoders);
                    (read, reads, last) = (src.bytes(), src.reads(), says(&t));
                }
            }
            times.push(t.elapsed());
            peak = peak.max(PEAK.load(Relaxed) - base);
        }
        times.sort();
        let ms = |d: Duration| d.as_secs_f64() * 1e3;
        println!("REMAKE | {name} | {len} | {last} | {:.1} ({:.1}-{:.1}) | {read} | {reads} | {:.1} |", ms(times[2]), ms(times[0]), ms(times[4]), peak as f64 / 1e6);
    }
}

/// The folder: 5,000 names, hard links to 132 separate files (each photo its own bytes on the disk), so a screen or a
/// batch of 64 asks never reads one file twice while its pages are warm; every page is dropped between batches.
const MIX: [(&str, usize, usize); 9] = [
    // (the fixture, separate copies of it, names in every hundred)
    ("jpg-12mp.jpg", 66, 62),
    ("png-screenshot.png", 14, 10),
    ("film-h264-1080p-moov-end.mp4", 8, 6),
    ("film-vp9-1080p.webm", 4, 2),
    ("raw-24mp-craw.arw", 4, 2),
    ("sound-4min.mp3", 6, 5),
    ("sound-4min.flac", 2, 1),
    ("text-300kb.txt", 14, 10),
    ("jpg-12mp-progressive.jpg", 14, 2),
];

fn drop_pages(uniques: &[PathBuf]) {
    for p in uniques {
        cold(p);
    }
}

/// Ask for `asks` until every one is answered; the time to the first picture and to the last answer.
fn fill(c: &mut ThumbClient, asks: &[Ask]) -> (Duration, Duration, usize) {
    let t = Instant::now();
    let (mut first, mut pictures);
    first = None;
    loop {
        c.pass();
        let mut pending = 0;
        pictures = 0;
        for a in asks {
            match c.preview(a) {
                Preview::Pending => pending += 1,
                Preview::Still { .. } => pictures += 1,
                _ => {}
            }
        }
        if pictures > 0 && first.is_none() {
            first = Some(t.elapsed());
        }
        if pending == 0 {
            return (first.unwrap_or_default(), t.elapsed(), pictures);
        }
        std::thread::sleep(Duration::from_millis(4));
    }
}

#[test]
#[ignore]
fn thumbremakecost_folder_of_5000() {
    let d = dir();
    made_here(&d);
    let home = tempfile::tempdir_in(&d).unwrap();
    let (store, folder) = (home.path().join("store"), home.path().join("folder"));
    std::fs::create_dir_all(&store).unwrap();
    std::fs::create_dir_all(&folder).unwrap();
    let mut by_kind: Vec<Vec<PathBuf>> = Vec::new();
    for (f, copies, _) in MIX {
        by_kind.push(
            (0..copies)
                .map(|i| {
                    let p = store.join(format!("{i:02}-{f}"));
                    std::fs::copy(d.join(f), &p).unwrap();
                    p
                })
                .collect(),
        );
    }
    assert_eq!(MIX.iter().map(|m| m.2).sum::<usize>(), 100);
    // Each hundred names holds the mix, spread by a stride coprime to 100.
    let hundred: Vec<usize> = MIX.iter().enumerate().flat_map(|(k, m)| std::iter::repeat_n(k, m.2)).collect();
    let mut next = [0usize; MIX.len()];
    let rows: Vec<Row> = (0..5000)
        .map(|i| {
            let k = hundred[(i * 37) % 100];
            let src = &by_kind[k][next[k] % by_kind[k].len()];
            next[k] += 1;
            let ext = src.extension().unwrap().to_str().unwrap();
            let name = format!("FILE_{i:04}.{ext}");
            std::fs::hard_link(src, folder.join(&name)).unwrap();
            Row { path: format!("/{name}"), name, kind: matrix_core::Kind::File, depth: 0 }
        })
        .collect();
    let uniques: Vec<PathBuf> = by_kind.concat();
    let bytes: u64 = rows.iter().map(|r| std::fs::metadata(folder.join(&r.name)).unwrap().len()).sum();
    println!("REMAKE folder: 5000 names, {} separate files, {:.1} GB as named", uniques.len(), bytes as f64 / 1e9);
    let grid = View { w: 960, h: 600, scroll: 0 };
    let list = View { w: 280, h: 600, scroll: 0 };
    for (what, mode, view) in [("list 280x600", Mode::List, list), ("grid 960x600", Mode::Grid, grid)] {
        drop_pages(&uniques);
        let mut c = ThumbService::new(Config::default()).client(folder.clone());
        let asks = browse::asks(&rows, mode, view);
        let (first, all, n) = fill(&mut c, &asks);
        println!("REMAKE first screen, {what}: {} asks, {n} pictures, first {first:?}, all {all:?}", asks.len());
        let (_, again, _) = fill(&mut c, &asks);
        println!("REMAKE the same screen again, still held: {again:?}");
    }
    // Every picture of the folder, a screen of the grid after another, as a person scrolling through it would ask.
    let svc = ThumbService::new(Config::default());
    let mut c = svc.client(folder.clone());
    let (t, mut asked, mut pictures) = (Instant::now(), 0, 0);
    let mut paused = Duration::ZERO;
    let lines = (5000 + 7) / 8;
    let mut line = 0;
    while line < lines {
        let p = Instant::now();
        drop_pages(&uniques);
        paused += p.elapsed();
        let asks = browse::asks(&rows, Mode::Grid, View { w: 960, h: 5 * browse::CELL, scroll: line * browse::CELL });
        let (_, _, n) = fill(&mut c, &asks);
        asked += asks.len();
        pictures += n;
        line += 5;
    }
    let s = svc.stats();
    println!("REMAKE every picture: {asked} asked, {pictures} pictures, {:?} (page drops {paused:?} left out), runs {} timed out {}, cache {:?}", t.elapsed() - paused, s.runs, s.timed_out, c.cache_bytes());
    // Back at the top: the memory cache is far smaller than the folder.
    drop_pages(&uniques);
    let asks = browse::asks(&rows, Mode::Grid, grid);
    let before = svc.stats().cache_hits;
    let (first, all, _) = fill(&mut c, &asks);
    println!("REMAKE back to the first screen: first {first:?}, all {all:?}, {} of {} from the memory cache", svc.stats().cache_hits - before, asks.len());
}
