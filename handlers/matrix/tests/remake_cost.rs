// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! THUMB-REMAKE-COST (LEDGER SR1593): what a thumbnail costs to make, per kind and size, on this machine, from a COLD
//! file, and what a folder of 5,000 mixed files costs. A measure, not a gate: both tests are ignored, print their
//! table and assert no time. Run in release, one at a time, with `REMAKE_DIR` = the files
//! docs/dev/evidence/wave36-seat/thumbstore/make-fixtures.sh wrote (nothing fetched).
//!
//! Cold: the file is synced and its pages dropped (`posix_fadvise` DONTNEED, this file's only) before every run. The
//! peak is a counting allocator's, above what was held before the call. Bytes and reads are the worker's own source's.
//! `thumbfast_*` (LEDGER SR1608, SR1609, SR1611): folders of one kind, the screens left and come back to at each cache
//! size, and how long a making nobody wants any more still runs.
//! Its folder is hard links to a few files, which share one picture since THUMB-STORE-TRAIT (LEDGER SR1787): the figures of
//! a whole folder taken before that do not compare with those taken after.

#[path = "../../../unaos/libs/media/pixel_core/tests/common/jpeg_synth.rs"]
#[allow(dead_code)]
mod jpeg_synth;
#[path = "../../../unaos/libs/media/thumb_core/tests/common/embed.rs"]
#[allow(dead_code)]
mod embed;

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

/// THUMB-HEIC (LEDGER SR1680): the phone-shaped photos, put together from `heic/`'s HEVC pictures (thumbheic/make-heic.sh):
/// 4032 x 3024 in 48 tiles, turned as a phone held upright writes it, without and with its small picture.
fn heics(d: &Path) {
    use gneiss_pal::dsp::demux::heif::build::*;
    if d.join("phone-12mp-small.heic").exists() || !d.join("heic/thmb.hevc").exists() {
        return;
    }
    let item = |f: &str, w: u32, h: u32| {
        let b = std::fs::read(d.join("heic").join(f)).unwrap();
        let mut at: Vec<usize> = b.windows(3).enumerate().filter(|(_, w)| *w == [0, 0, 1]).map(|(i, _)| i).collect();
        at.push(b.len());
        let nals: Vec<&[u8]> = at.windows(2).map(|w| { let n = &b[w[0] + 3..w[1]]; &n[..n.len() - n.iter().rev().take_while(|&&x| x == 0).count()] }).collect();
        let kind = |n: &[u8]| n[0] >> 1 & 63;
        let sets: Vec<&[u8]> = nals.iter().copied().filter(|n| (32..=34).contains(&kind(n))).collect();
        let data = nals.iter().filter(|n| kind(n) < 32).flat_map(|n| [&(n.len() as u32).to_be_bytes()[..], *n].concat()).collect();
        ItemSpec { kind: *b"hvc1", data, props: vec![hvcc(&hvcc_record(&sets)), ispe(w, h)], ..Default::default() }
    };
    let mut v: Vec<ItemSpec> = (0..48).map(|i| item(&format!("t{i:02}.hevc"), 512, 512)).collect();
    v.push(ItemSpec { kind: *b"grid", data: grid_data(6, 8, 4032, 3024), props: vec![ispe(4032, 3024), irot(3)], dimg: (1..=48).collect(), construction: 1 });
    std::fs::write(d.join("phone-12mp.heic"), still(49, &v)).unwrap();
    v.push(item("thmb.hevc", 320, 240));
    std::fs::write(d.join("phone-12mp-small.heic"), still_with_small(49, &v, &[(50, 49)])).unwrap();
}

fn files(d: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(d).unwrap().map(|e| e.unwrap().path()).filter(|p| p.is_file()).collect();
    v.sort();
    v
}

fn says(t: &Thumb) -> String {
    match t {
        Thumb::Still { pic, .. } => format!("picture {}x{}", pic.w, pic.h),
        Thumb::Stored { pic, .. } => format!("the stored picture {}x{}", pic.w, pic.h),
        Thumb::Strip { peaks, .. } => format!("strip of {}", peaks.len()),
        o => format!("{o:?}"),
    }
}

#[test]
#[ignore]
fn thumbremakecost_per_kind() {
    let d = dir();
    if d.join("heic").exists() {
        heics(&d);
    } else {
        made_here(&d);
    }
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
                        PreviewKind::Page => Kind::Page,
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

// ---- THUMBFAST: one kind a folder, the cache, and what a dropped making still costs ----

fn load() -> String {
    std::fs::read_to_string("/proc/loadavg").unwrap().split(' ').next().unwrap().into()
}

/// A folder of `n` names over `copies` separate copies of `bytes`, and the copies.
fn folder_of(home: &Path, ext: &str, bytes: &[u8], copies: usize, n: usize) -> (PathBuf, Vec<Row>, Vec<PathBuf>) {
    let (store, folder) = (home.join(format!("store-{ext}")), home.join(format!("folder-{ext}")));
    std::fs::create_dir_all(&store).unwrap();
    std::fs::create_dir_all(&folder).unwrap();
    let ext = ext.rsplit('-').next().unwrap();
    let copies: Vec<PathBuf> = (0..copies)
        .map(|i| {
            let p = store.join(format!("{i:03}.{ext}"));
            std::fs::write(&p, bytes).unwrap();
            p
        })
        .collect();
    let rows = (0..n)
        .map(|i| {
            let name = format!("IMG_{i:04}.{ext}");
            std::fs::hard_link(&copies[i % copies.len()], folder.join(&name)).unwrap();
            Row { path: format!("/{name}"), name, kind: matrix_core::Kind::File, depth: 0 }
        })
        .collect();
    (folder, rows, copies)
}

/// Ask until every answer is final: when the first picture showed, when every cell showed one, when every one was the
/// real one.
fn screen(c: &mut ThumbClient, asks: &[Ask]) -> [f64; 3] {
    let t = Instant::now();
    let mut at = [None; 3];
    loop {
        c.pass();
        let (mut pending, mut first, mut any) = (0, 0, false);
        for a in asks {
            match c.preview(a) {
                Preview::Pending => pending += 1,
                Preview::Still { .. } => any = true,
                _ => {}
            }
            first += c.more(a) as u32;
        }
        let now = t.elapsed().as_secs_f64();
        for (k, done) in [any, pending == 0, pending == 0 && first == 0].into_iter().enumerate() {
            if done && at[k].is_none() {
                at[k] = Some(now);
            }
        }
        if let [Some(a), Some(b), Some(c)] = at {
            return [a, b, c];
        }
        std::thread::sleep(Duration::from_millis(4));
    }
}

const SCREENS: [(&str, Mode, View); 3] = [
    ("list 280x600", Mode::List, View { w: 280, h: 600, scroll: 0 }),
    ("grid 960x600", Mode::Grid, View { w: 960, h: 600, scroll: 0 }),
    ("grid 1920x1000", Mode::Grid, View { w: 1920, h: 1000, scroll: 0 }),
];

#[test]
#[ignore]
fn thumbfast_first_screens() {
    let d = dir();
    made_here(&d);
    let home = tempfile::tempdir_in(&d).unwrap();
    // REMAKE_ONLY: some of the folders (a-jpg,png); REMAKE_RUNS: how many times each screen (5).
    let only = std::env::var("REMAKE_ONLY").unwrap_or_default();
    let times: usize = std::env::var("REMAKE_RUNS").ok().and_then(|n| n.parse().ok()).unwrap_or(5);
    let read = |f: &str| std::fs::read(d.join(f)).unwrap();
    let small = jpeg_synth::write(&jpeg_synth::Spec::new(160, 120, jpeg_synth::S420, jpeg_synth::photo));
    let with_exif = embed::exif(&read("jpg-12mp.jpg"), 1, Some(&small));
    println!("REMAKE | a folder of 5,000 | screen | asks | first picture | every cell shows one | every one the real one | load |");
    for (what, ext, bytes, copies) in [
        ("12 MP JPEG, no small picture inside", "a-jpg", read("jpg-12mp.jpg"), 153),
        ("12 MP JPEG with one", "b-jpg", with_exif, 153),
        ("PNG screenshots", "png", read("png-screenshot.png"), 153),
        ("24 MP camera RAW", "arw", read("raw-24mp-craw.arw"), 40),
    ] {
        if !only.is_empty() && !only.split(',').any(|o| o == ext) {
            continue;
        }
        let (folder, rows, copies) = folder_of(home.path(), ext, &bytes, copies, 5000);
        for (screen_is, mode, view) in SCREENS {
            let mut runs: Vec<[f64; 3]> = Vec::new();
            let asks = browse::asks(&rows, mode, view);
            let l = load();
            for _ in 0..times {
                drop_pages(&copies);
                let mut c = ThumbService::new(Config::default()).client(folder.clone());
                runs.push(screen(&mut c, &asks));
            }
            let col = |k: usize| {
                let mut v: Vec<f64> = runs.iter().map(|r| r[k]).collect();
                v.sort_by(f64::total_cmp);
                format!("{:.2} s ({:.2}-{:.2})", v[times / 2], v[0], v[times - 1])
            };
            println!("REMAKE | {what} | {screen_is} | {} | {} | {} | {} | {l} |", asks.len(), col(0), col(1), col(2));
        }
        std::fs::remove_dir_all(&folder).unwrap();
        copies.iter().for_each(|p| std::fs::remove_file(p).unwrap());
    }
}

#[test]
#[ignore]
fn thumbfast_cache_sweep() {
    // Going down a folder a screen at a time and back up: how many of a screen's pictures are still in memory, by how
    // many screens ago it was left. The count depends on the cache and the screen alone, so small photos stand in.
    let home = tempfile::tempdir().unwrap();
    let small = jpeg_synth::write(&jpeg_synth::Spec::new(320, 240, jpeg_synth::S420, jpeg_synth::photo));
    let (folder, rows, _) = folder_of(home.path(), "jpg", &small, 1, 3200);
    println!("REMAKE | screen | cache | kept, of a screen left 1, 2, 3, ... 12 screens ago |");
    for (screen_is, w, h) in [("grid 960x600 (48)", 960, 600), ("grid 1920x1000 (153)", 1920, 1000)] {
        let step = (h + browse::CELL - 1) / browse::CELL * browse::CELL;
        for mb in [8usize, 16, 32, 64] {
            let svc = ThumbService::new(Config { cache_bytes: mb << 20, ..Config::default() });
            let mut c = svc.client(folder.clone());
            let asks = |k: i32| browse::asks(&rows, Mode::Grid, View { w, h, scroll: k * step });
            (0..13).for_each(|k| { screen(&mut c, &asks(k)); });
            let kept: Vec<String> = (1..=12)
                .map(|ago| {
                    // Each asked of a fresh walk's end: the walk back itself would refill the cache.
                    let svc = ThumbService::new(Config { cache_bytes: mb << 20, ..Config::default() });
                    let mut c = svc.client(folder.clone());
                    (0..13).for_each(|k| { screen(&mut c, &asks(k)); });
                    let before = svc.stats().cache_hits;
                    let a = asks(12 - ago);
                    screen(&mut c, &a);
                    format!("{}%", (svc.stats().cache_hits - before) as usize * 100 / a.len())
                })
                .collect();
            println!("REMAKE | {screen_is} | {mb} MB | {} |", kept.join(" "));
        }
    }
}

#[test]
#[ignore]
fn thumbfast_dropped_making_still_runs() {
    let d = dir();
    made_here(&d);
    println!("REMAKE | file | let go of 12 ms after it began, it still ran (median of 7, least-most) |");
    for f in ["jpg-12mp.jpg", "jpg-48mp.jpg", "png-screenshot.png", "png-6mp-photo.png", "film-h264-1080p-moov-end.mp4", "film-h264-4k-phone.mp4", "raw-24mp-craw.arw"] {
        let mut v: Vec<f64> = (0..7)
            .map(|_| {
                let svc = ThumbService::new(Config::default());
                let mut c = svc.client(d.clone());
                c.pass();
                c.preview(&Ask { path: format!("/{f}"), kind: kind_of(f).unwrap(), max_w: 96, max_h: 72, max_bytes: 2048, max_lines: 6 });
                while svc.started().is_empty() {
                    std::thread::yield_now();
                }
                std::thread::sleep(Duration::from_millis(12)); // into its decode
                c.pass();
                c.pass();
                let t = Instant::now();
                while !svc.idle() {
                    std::thread::yield_now();
                }
                t.elapsed().as_secs_f64() * 1e3
            })
            .collect();
        v.sort_by(f64::total_cmp);
        println!("REMAKE | {f} | {:.0} ms ({:.0}-{:.0}) |", v[3], v[0], v[6]);
    }
}
