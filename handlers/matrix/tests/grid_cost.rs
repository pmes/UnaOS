// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! BROWSER-GRID (LEDGER SR1831): what the grid of pictures costs, through the window's own face as a vessel drives it. A measure,
//! not a gate: ignored, it prints and asserts no time. Run in release, one at a time; `GRID_HOME` is where its folders
//! are made (and removed). Two folders of 5,000 names: 153 separate detailed photos of 12 megapixels under many names, for
//! the first screen; and 5,000 separate plain ones of 12 megapixels, for the whole folder scrolled through.

#[path = "../../../unaos/libs/media/pixel_core/tests/common/jpeg_synth.rs"]
#[allow(dead_code)]
mod jpeg_synth;
#[path = "../../../unaos/libs/media/thumb_core/tests/common/embed.rs"]
#[allow(dead_code)]
mod embed;

use std::alloc::{GlobalAlloc, Layout, System};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

use bandy::SMessage;
use jpeg_synth::{S420, Spec, gradient, photo, write};
use matrix::face::FinderFace;
use matrix::thumbs::service;
use usage_core::browse::{Mode, content_h, visible};
use usage_core::grid::Cell;
use usage_core::model::Config;

struct Counting;
static NOW: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        PEAK.fetch_max(NOW.fetch_add(l.size(), Relaxed) + l.size(), Relaxed);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        NOW.fetch_sub(l.size(), Relaxed);
        unsafe { System.dealloc(p, l) }
    }
}
#[global_allocator]
static A: Counting = Counting;

fn cold(files: &[PathBuf]) {
    for p in files {
        let f = std::fs::File::open(p).unwrap();
        f.sync_all().unwrap();
        rustix::fs::fadvise(&f, 0, None, rustix::fs::Advice::DontNeed).unwrap();
    }
}
fn cpu() -> Duration {
    let t = rustix::time::clock_gettime(rustix::time::ClockId::ThreadCPUTime);
    Duration::new(t.tv_sec as u64, t.tv_nsec as u32)
}
fn load() -> String {
    std::fs::read_to_string("/proc/loadavg").unwrap().split(' ').next().unwrap().into()
}
/// `n` names over `of` separate files of `bytes`.
fn folder(home: &Path, name: &str, bytes: &[u8], of: usize, n: usize) -> (PathBuf, Vec<PathBuf>) {
    let d = home.join(name);
    std::fs::create_dir_all(&d).unwrap();
    let files: Vec<PathBuf> = (0..n).map(|i| d.join(format!("IMG_{i:04}.jpg"))).collect();
    for (i, p) in files.iter().enumerate() {
        if i < of { std::fs::write(p, bytes).unwrap() } else { std::fs::hard_link(&files[i % of], p).unwrap() }
    }
    (d, files[..of].to_vec())
}
fn open(d: &Path, (w, h): (i32, i32)) -> FinderFace {
    let mut f = FinderFace::open(d.to_path_buf(), Config { now: 2_000_000_000, old_days: None, old_min_blocks: 0, whole_volume: false }, w, h).unwrap();
    f.on(&SMessage::BrowserKey("g".into()));
    f
}
/// Pictures on the screen, and cells.
fn there(f: &FinderFace) -> (usize, usize) {
    let p = f.window.list();
    let v = visible(p.mode(), p.view(), p.rows().len());
    (v.clone().filter(|&i| matches!(p.cell(i), Cell::Picture(..))).count(), v.len())
}

/// The frames of a run: wall time and the thread's own processor time of each that drew.
#[derive(Default)]
struct Frames(Vec<(Duration, Duration)>);
impl Frames {
    fn one(&mut self, f: &mut FinderFace) {
        let (t, c) = (Instant::now(), cpu());
        if f.frame().is_some() {
            self.0.push((t.elapsed(), cpu() - c));
        }
    }
    fn say(&self) -> String {
        let of = |k: fn(&(Duration, Duration)) -> Duration| {
            let mut v: Vec<f64> = self.0.iter().map(|f| k(f).as_secs_f64() * 1e3).collect();
            v.sort_by(f64::total_cmp);
            let over = v.iter().filter(|&&m| m > 16.0).count();
            format!("middle {:.1} longest {:.1} ms, {over} over 16", v[v.len() / 2], v[v.len() - 1])
        };
        format!("{} frames drawn: by the clock {}; processor {}", self.0.len(), of(|f| f.0), of(|f| f.1))
    }
}

#[test]
#[ignore = "a measurement: 5,000 photos as a grid"]
fn browsergrid_measure() {
    let home = PathBuf::from(std::env::var("GRID_HOME").expect("GRID_HOME: a folder with 4 GB free"));
    let home = tempfile::tempdir_in(home).unwrap();
    let detailed = write(&Spec::new(4000, 3000, S420, photo));
    let small = write(&Spec::new(160, 120, S420, photo));
    let with = embed::exif(&detailed, 1, Some(&small));
    println!("MEASURE a detailed photo is {} KB", detailed.len() / 1000);
    for (what, bytes) in [("nothing inside", &detailed), ("a small one inside", &with)] {
        let (d, files) = folder(home.path(), "first", bytes, 153, 5000);
        for size in [(900, 600), (1920, 1000)] {
            let (mut runs, mut warm) = (Vec::new(), Vec::new());
            for run in 0..3 {
                // Files the service has not seen: each run's folder is touched, so its identities are new.
                let when = std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000 + run + size.0 as u64);
                files.iter().for_each(|p| std::fs::File::options().write(true).open(p).unwrap().set_modified(when).unwrap());
                cold(&files);
                let mut screen = || {
                    let t = Instant::now();
                    let mut f = open(&d, size);
                    let (mut frames, mut first, mut any) = (Frames::default(), None, None);
                    loop {
                        frames.one(&mut f);
                        let (n, of) = there(&f);
                        if n > 0 && any.is_none() {
                            any = Some(t.elapsed().as_secs_f64());
                        }
                        if n == of && first.is_none() {
                            first = Some(t.elapsed().as_secs_f64());
                        }
                        if first.is_some() && !f.waits() {
                            return (any.unwrap(), first.unwrap(), of);
                        }
                        std::thread::sleep(Duration::from_millis(2));
                    }
                };
                runs.push(screen());
                warm.push(screen());
            }
            let mid = |v: &[(f64, f64, usize)], k: usize| {
                let mut x: Vec<f64> = v.iter().map(|r| if k == 0 { r.0 } else { r.1 }).collect();
                x.sort_by(f64::total_cmp);
                format!("{:.2} s ({:.2}-{:.2})", x[1], x[0], x[2])
            };
            println!("MEASURE first screen, {what}, {}x{}: {} pictures; cold: the first {}, all {}; opened again: all {}; load {}", size.0, size.1, runs[0].2, mid(&runs, 0), mid(&runs, 1), mid(&warm, 1), load());
        }
        std::fs::remove_dir_all(&d).unwrap();
    }
    let plain = write(&Spec { quality: 30, ..Spec::new(4000, 3000, S420, gradient) });
    println!("MEASURE a plain photo is {} KB", plain.len() / 1000);
    let (d, files) = folder(home.path(), "whole", &plain, 5000, 5000);
    cold(&files);
    for size in [(900, 600), (1920, 1000)] {
        for (how, per_second) in [("steady, 500 px a second for 20 s", 500), ("a fling, 6000 px a second, resting half a second every 2 s, to the end", 6000)] {
            PEAK.store(NOW.load(Relaxed), Relaxed);
            let mut f = open(&d, size);
            let before = service().stats();
            let (t, mut frames, mut empty, mut cells) = (Instant::now(), Frames::default(), 0, 0);
            let end = content_h(Mode::Grid, size.0, 5000) - (size.1 - 22);
            let mut gone = 0.0;
            let mut last = Instant::now();
            loop {
                let rest = per_second > 1000 && t.elapsed().as_millis() % 2500 > 2000;
                let dt = last.elapsed().as_secs_f64();
                last = Instant::now();
                if !rest {
                    gone += dt * per_second as f64;
                    let dy = gone.floor();
                    gone -= dy;
                    f.on(&SMessage::BrowserScroll(0.0, dy, 0));
                }
                frames.one(&mut f);
                let (n, of) = there(&f);
                if !rest {
                    empty += of - n;
                    cells += of;
                }
                if f.window.list().view().scroll >= end || (per_second == 500 && t.elapsed() > Duration::from_secs(20)) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(16).saturating_sub(last.elapsed()));
            }
            let (s, secs) = (service().stats(), t.elapsed().as_secs_f64());
            println!("MEASURE scroll {}x{}, {how}: {}; {:.0} pictures made a second; {}% of cells without theirs while it moved; the most memory held {} MB; load {}", size.0, size.1, frames.say(), (s.runs - before.runs) as f64 / secs, empty * 100 / cells.max(1), PEAK.load(Relaxed) >> 20, load());
        }
    }
    // What a frame is made of, on a full screen: the words apart.
    for size in [(900, 600), (1920, 1000)] {
        let mut f = open(&d, size);
        while there(&f).0 < there(&f).1 {
            f.frame();
        }
        let c = cpu();
        (0..50).for_each(|_| drop(std::hint::black_box(f.window.paint(None))));
        println!("MEASURE a full screen {}x{} without its words: {:.1} ms of processor", size.0, size.1, (cpu() - c).as_secs_f64() * 20.0);
    }
    // Every one of the 5,000 looked at: a screen, then the next.
    let mut f = open(&d, (900, 600));
    let (t, before) = (Instant::now(), service().stats());
    PEAK.store(NOW.load(Relaxed), Relaxed);
    loop {
        while there(&f).0 < there(&f).1 {
            f.frame();
            std::thread::sleep(Duration::from_millis(1));
        }
        let at = f.window.list().view().scroll;
        f.on(&SMessage::BrowserScroll(0.0, 560.0, 0));
        if f.window.list().view().scroll == at {
            break;
        }
    }
    let n = service().stats().runs - before.runs;
    println!("MEASURE all 5,000, a screen after another: {n} made in {:.1} s, {:.0} a second; the most memory held {} MB; load {}", t.elapsed().as_secs_f64(), n as f64 / t.elapsed().as_secs_f64(), PEAK.load(Relaxed) >> 20, load());
}
