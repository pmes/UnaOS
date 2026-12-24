// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! MAKERS (LEDGER SR1921): a first screen of 48 films and one of 153 photos of 12 megapixels, by one picture maker, two, three and four: the time by
//! the clock, the processor's, and the most memory held. A measure, not a gate: ignored, it prints and asserts no time. `FILMS` is a folder of
//! films, `FILMS_HOME` where copies of them and the photos can lie for a while.

#[path = "../../../unaos/libs/media/pixel_core/tests/common/jpeg_synth.rs"]
#[allow(dead_code)]
mod jpeg_synth;

use std::alloc::{GlobalAlloc, Layout, System};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

use jpeg_synth::{S420, Spec, photo, write};
use matrix::thumbs::{Config, ThumbService};
use usage_core::card::{Ask, Preview, PreviewKind, Previews};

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

fn load() -> String {
    std::fs::read_to_string("/proc/loadavg").unwrap().split(' ').next().unwrap().into()
}
fn used() -> f64 {
    let t = rustix::time::clock_gettime(rustix::time::ClockId::ProcessCPUTime);
    Duration::new(t.tv_sec as u64, t.tv_nsec as u32).as_secs_f64()
}
/// How much processor there was for one busy thread meanwhile: what this machine had left.
fn spare() -> f64 {
    let (t, c) = (Instant::now(), used());
    while t.elapsed() < Duration::from_millis(200) {
        std::hint::spin_loop();
    }
    (used() - c) / 0.2
}

fn screen(what: &str, dir: &Path, names: &[String], kind: PreviewKind) {
    // By turns, so that what else the machine does meets each alike.
    let mut all: Vec<Vec<(f64, f64, usize, u64)>> = vec![vec![]; 5];
    for _ in 0..5 {
        for workers in [1, 2, 3, 4] {
            let had = NOW.load(Relaxed);
            PEAK.store(had, Relaxed);
            let svc = ThumbService::new(Config { workers, ..Config::default() });
            let mut c = svc.client(dir.into());
            let (t, was) = (Instant::now(), used());
            loop {
                c.pass();
                let left = names.iter().filter(|n| c.preview(&Ask { path: n.to_string(), kind, max_w: 96, max_h: 72, max_bytes: 0, max_lines: 0 }) == Preview::Pending || c.more(&Ask { path: n.to_string(), kind, max_w: 96, max_h: 72, max_bytes: 0, max_lines: 0 })).count();
                if left == 0 {
                    break;
                }
                std::thread::sleep(Duration::from_millis(8));
            }
            all[workers].push((t.elapsed().as_secs_f64(), used() - was, PEAK.load(Relaxed) - had, svc.held().0));
        }
    }
    for (workers, mut runs) in all.into_iter().enumerate().skip(1) {
        runs.sort_by(|a, b| a.0.total_cmp(&b.0));
        let most = runs.iter().map(|r| r.2).max().unwrap() >> 20;
        println!("MEASURE {what}, {workers} makers: {:.2} s (of 5: {:.2} to {:.2}), {:.2} s of processor, {most} MB held at most, {} MB said; a spare core gave {:.2}; load {}", runs[2].0, runs[0].0, runs[4].0, runs[2].1, runs.iter().map(|r| r.3).max().unwrap() >> 20, spare(), load());
    }
}

#[test]
#[ignore = "a measurement: FILMS, FILMS_HOME"]
fn makers_measure() {
    let home = tempfile::tempdir_in(std::env::var("FILMS_HOME").expect("FILMS_HOME")).unwrap();
    let mut films: Vec<PathBuf> = std::fs::read_dir(std::env::var("FILMS").expect("FILMS: a folder of films")).unwrap().flatten().map(|e| e.path()).collect();
    films.sort();
    for (what, big) in [("48 films of 1080p", false), ("48 films, one in five of them 4K", true)] {
        let some: Vec<&PathBuf> = films.iter().filter(|p| big || !p.to_string_lossy().contains("4k")).collect();
        let dir = home.path().join(if big { "big" } else { "films" });
        std::fs::create_dir(&dir).unwrap();
        let names: Vec<String> = (0..48).map(|i| format!("{i:03}.{}", some[i % some.len()].extension().unwrap().display())).collect();
        names.iter().enumerate().for_each(|(i, n)| drop(std::fs::copy(some[i % some.len()], dir.join(n)).unwrap()));
        screen(what, &dir, &names, PreviewKind::Film);
    }
    let dir = home.path().join("photos");
    std::fs::create_dir(&dir).unwrap();
    let bytes = write(&Spec::new(4000, 3000, S420, photo));
    let names: Vec<String> = (0..153).map(|i| format!("{i:03}.jpg")).collect();
    names.iter().for_each(|n| std::fs::write(dir.join(n), &bytes).unwrap());
    screen("153 photos of 12 megapixels", &dir, &names, PreviewKind::Picture);
}
