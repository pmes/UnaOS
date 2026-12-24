// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! FILMS (LEDGER SR1860): what a folder of films costs the file window: each film's picture alone, a screen of them, and how soon a film
//! being made makes way. A measure, not a gate: ignored, it prints and asserts no time. `FILMS` is a folder of films, `FILMS_HOME`
//! where 153 copies of them can lie for a while.

use std::alloc::{GlobalAlloc, Layout, System};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

use bandy::SMessage;
use matrix::face::FinderFace;
use matrix::thumbs::{Config, HostDecoders, ThumbService, open_regular};
use thumb_core::{Caps, Kind, ReadAt, ReadFault, Thumb, make};
use usage_core::browse::visible;
use usage_core::card::{Ask, Preview, PreviewKind, Previews};
use usage_core::grid::Cell;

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

struct Src(std::fs::File, u64, AtomicUsize, AtomicUsize);
impl ReadAt for Src {
    fn len(&self) -> u64 {
        self.1
    }
    fn read_at(&self, o: u64, b: &mut [u8]) -> Result<usize, ReadFault> {
        self.2.fetch_add(1, Relaxed);
        self.3.fetch_add(b.len(), Relaxed);
        std::os::unix::fs::FileExt::read_at(&self.0, b, o).map_err(|e| ReadFault::Gone(e.to_string().into()))
    }
}
fn cpu() -> Duration {
    let t = rustix::time::clock_gettime(rustix::time::ClockId::ThreadCPUTime);
    Duration::new(t.tv_sec as u64, t.tv_nsec as u32)
}
fn load() -> String {
    std::fs::read_to_string("/proc/loadavg").unwrap().split(' ').next().unwrap().into()
}
fn films() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(std::env::var("FILMS").expect("FILMS: a folder of films")).unwrap().flatten().map(|e| e.path()).collect();
    v.sort();
    v
}

#[test]
#[ignore = "a measurement: FILMS"]
fn films_alone() {
    for p in films() {
        let (f, m) = open_regular(&p).unwrap();
        let src = Arc::new(Src(f, m.len(), Default::default(), Default::default()));
        let (mut ms, mut t) = (vec![], None);
        for _ in 0..5 {
            (src.2.store(0, Relaxed), src.3.store(0, Relaxed));
            PEAK.store(NOW.load(Relaxed), Relaxed);
            let c = cpu();
            t = Some(make(Kind::Film, src.clone(), &Caps::HOST, &Default::default(), &mut HostDecoders));
            ms.push((cpu() - c).as_secs_f64() * 1e3);
        }
        ms.sort_by(f64::total_cmp);
        let peak = PEAK.load(Relaxed) >> 20;
        let light = match &t {
            Some(Thumb::Still { pic, of, .. }) => {
                let y: u64 = pic.rgba.chunks_exact(4).map(|p| (p[0] as u64 * 54 + p[1] as u64 * 183 + p[2] as u64 * 19) >> 8).sum();
                format!("{of:?}, light {} of 255", y / (pic.w * pic.h) as u64)
            }
            t => format!("{t:?}"),
        };
        println!("MEASURE {}: {:.0} ms of processor (middle of 5), {} reads, {} KB of {} MB, {peak} MB held; {light}", p.file_name().unwrap().display(), ms[2], src.2.load(Relaxed), src.3.load(Relaxed) / 1000, src.1 / 1_000_000);
    }
}

fn there(f: &FinderFace) -> (usize, usize) {
    let p = f.window.list();
    let v = visible(p.mode(), p.view(), p.rows().len());
    (v.clone().filter(|&i| matches!(p.cell(i), Cell::Picture(..))).count(), v.len())
}

#[test]
#[ignore = "a measurement: FILMS as a folder of 153"]
fn films_a_screen_of_them() {
    let home = tempfile::tempdir_in(std::env::var("FILMS_HOME").expect("FILMS_HOME")).unwrap();
    let all: Vec<PathBuf> = films().into_iter().filter(|p| !p.to_string_lossy().contains("black") && std::fs::metadata(p).unwrap().len() < 9_000_000).collect();
    for i in 0..153 {
        let from = &all[i % all.len()];
        std::fs::copy(from, home.path().join(format!("{i:03}.{}", from.extension().unwrap().display()))).unwrap();
    }
    for (w, h) in [(900, 600), (1920, 1000)] {
        PEAK.store(NOW.load(Relaxed), Relaxed);
        let config = usage_core::model::Config { now: 2_000_000_000, old_days: None, old_min_blocks: 0, whole_volume: false };
        let t = Instant::now();
        let mut f = FinderFace::open(home.path().to_path_buf(), config, w, h).unwrap();
        f.on(&SMessage::BrowserKey("g".into()));
        let (mut any, mut longest) = (None, Duration::ZERO);
        loop {
            let c = cpu();
            f.frame();
            longest = longest.max(cpu() - c);
            let (n, of) = there(&f);
            if n > 0 && any.is_none() {
                any = Some(t.elapsed().as_secs_f64());
            }
            if n == of || t.elapsed() > Duration::from_secs(120) {
                println!("MEASURE {of} films of {} kinds in {w}x{h}: the first after {:.2} s, {n} after {:.2} s; longest frame {:.1} ms of the face's processor; the most memory held {} MB; load {}", all.len(), any.unwrap_or(f64::NAN), t.elapsed().as_secs_f64(), longest.as_secs_f64() * 1e3, PEAK.load(Relaxed) >> 20, load());
                break;
            }
            std::thread::sleep(Duration::from_millis(8));
        }
    }
}

/// One maker, at a film that is not on the screen; the screen wants a picture. How long until the maker is free for it.
#[test]
#[ignore = "a measurement: how soon a film makes way"]
fn films_make_way() {
    for p in films() {
        let dir: &Path = p.parent().unwrap();
        let name = p.file_name().unwrap().to_string_lossy().into_owned();
        let ask = Ask { path: name.clone(), kind: PreviewKind::Film, max_w: 96, max_h: 72, max_bytes: 0, max_lines: 0 };
        let whole = {
            let mut c = ThumbService::new(Config { workers: 1, ..Config::default() }).client(dir.into());
            let t = Instant::now();
            loop {
                c.pass();
                if c.preview(&ask) != Preview::Pending {
                    break t.elapsed();
                }
                std::thread::sleep(Duration::from_micros(300));
            }
        };
        let mut worst = Duration::ZERO;
        for part in [10u32, 30, 50, 70, 90] {
            let svc = ThumbService::new(Config { workers: 1, ..Config::default() });
            let mut c = svc.client(dir.into());
            c.pass();
            c.preview(&ask);
            while svc.started().is_empty() {
                std::thread::sleep(Duration::from_micros(100));
            }
            std::thread::sleep(whole * part / 100);
            let t = Instant::now();
            // Twice nobody asks for it: it is told to stop.
            c.pass();
            c.pass();
            while !svc.idle() {
                std::thread::sleep(Duration::from_micros(100));
            }
            worst = worst.max(t.elapsed());
        }
        println!("MEASURE {name}: made in {:.0} ms; told to stop at 10 to 90 % of it, the maker is free after {:.0} ms at most; load {}", whole.as_secs_f64() * 1e3, worst.as_secs_f64() * 1e3, load());
    }
}

/// The same 48 films by one maker, by two and by three: what the machine gives, apart from the window.
#[test]
#[ignore = "a measurement: makers"]
fn films_by_makers() {
    let home = tempfile::tempdir_in(std::env::var("FILMS_HOME").expect("FILMS_HOME")).unwrap();
    let all: Vec<PathBuf> = films().into_iter().filter(|p| std::fs::metadata(p).unwrap().len() < 9_000_000).collect();
    let names: Vec<String> = (0..48).map(|i| format!("{i:03}.{}", all[i % all.len()].extension().unwrap().display())).collect();
    names.iter().enumerate().for_each(|(i, n)| drop(std::fs::copy(&all[i % all.len()], home.path().join(n)).unwrap()));
    let total = || {
        let t = rustix::time::clock_gettime(rustix::time::ClockId::ProcessCPUTime);
        Duration::new(t.tv_sec as u64, t.tv_nsec as u32).as_secs_f64()
    };
    for workers in [1, 2, 3] {
        let svc = ThumbService::new(Config { workers, ..Config::default() });
        let mut c = svc.client(home.path().into());
        let (t, used) = (Instant::now(), total());
        loop {
            c.pass();
            let left = names.iter().filter(|n| c.preview(&Ask { path: n.to_string(), kind: PreviewKind::Film, max_w: 96, max_h: 72, max_bytes: 0, max_lines: 0 }) == Preview::Pending).count();
            if left == 0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(8));
        }
        println!("MEASURE 48 films, {workers} makers: {:.2} s by the clock, {:.2} s of processor in all, at most {} at once, {:?} MB said of {:?}; load {}", t.elapsed().as_secs_f64(), total() - used, svc.stats().max_running, svc.held().0 >> 20, svc.held().1 >> 20, load());
    }
}
