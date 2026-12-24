// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! NEW-WINDOW FRAMES (LEDGER SR1859): what the first frames of a new window cost, on the face's own thread. A measure, not a gate:
//! ignored, it prints and asserts no time. Run in release: `--test open_cost -- --ignored --nocapture`. `OPEN_ONE=grid`, `list`:
//! one window of 1920 x 1000 alone, for a process that has shown nothing yet.

use std::time::Duration;

use bandy::SMessage;
use matrix::face::FinderFace;
use usage_core::model::Config;

fn cpu() -> Duration {
    let t = rustix::time::clock_gettime(rustix::time::ClockId::ThreadCPUTime);
    Duration::new(t.tv_sec as u64, t.tv_nsec as u32)
}

/// Pages this thread has touched for the first time.
fn faults() -> u64 {
    let s = std::fs::read_to_string("/proc/thread-self/stat").unwrap();
    s.rsplit_once(") ").unwrap().1.split(' ').nth(7).unwrap().parse().unwrap()
}

#[test]
#[ignore = "a measurement: the first frames of a new window"]
fn newwindow_measure() {
    let d = tempfile::tempdir().unwrap();
    for i in 0..5000 {
        std::fs::write(d.path().join(format!("Holiday at the lake house {i:04} (edited copy).jpg")), "x").unwrap();
    }
    let config = Config { now: 2_000_000_000, old_days: None, old_min_blocks: 0, whole_volume: false };
    let one = std::env::var("OPEN_ONE").ok();
    for grid in [false, true].into_iter().filter(|&g| one.as_ref().is_none_or(|o| (o == "grid") == g)) {
        for (w, h) in [(900, 600), (1920, 1000)].into_iter().filter(|s| one.is_none() || s.0 == 1920) {
            // Of each of the first six frames that drew: its times and pages, window after window in one process.
            let mut all: Vec<Vec<(f64, u64)>> = vec![Vec::new(); 6];
            for _ in 0..if one.is_some() { 1 } else { 15 } {
                let mut f = FinderFace::open(d.path().to_path_buf(), config, w, h).unwrap();
                if grid {
                    f.on(&SMessage::BrowserKey("g".into()));
                }
                let mut n = 0;
                for _ in 0..200 {
                    let (c, p) = (cpu(), faults());
                    let drew = f.frame();
                    if drew.is_some() {
                        all[n].push(((cpu() - c).as_secs_f64() * 1e3, faults() - p));
                        n += 1;
                    }
                    if n == all.len() {
                        break;
                    }
                    f.on(&SMessage::SurfaceResend { url: matrix::face::SURFACE.into() });
                }
            }
            // KEY-PAGES (LEDGER SR1862): to the last of the 5,000 and back, a screen's worth of names never seen each time.
            let mut f = FinderFace::open(d.path().to_path_buf(), config, w, h).unwrap();
            if grid {
                f.on(&SMessage::BrowserKey("g".into()));
            }
            (0..6).for_each(|_| drop(f.frame()));
            let mut longest = 0.0f64;
            for k in ["End", "Page_Up", "Page_Up", "Home", "Page_Down", "End", "Home"] {
                f.on(&SMessage::BrowserKey(k.into()));
                for _ in 0..8 {
                    let c = cpu();
                    f.frame();
                    longest = longest.max((cpu() - c).as_secs_f64() * 1e3);
                }
            }
            println!("MEASURE {} {w}x{h}, End, Page Up, Home and so on in 5,000: the longest frame {longest:.1} ms", if grid { "grid" } else { "list" });
            for (k, v) in all.iter_mut().enumerate() {
                print!("MEASURE {} {w}x{h} frame {}: the process's first window {:.1} ms, {} pages;", if grid { "grid" } else { "list" }, k + 1, v[0].0, v[0].1);
                let mut v = v.split_off(1);
                if v.is_empty() {
                    println!();
                    continue;
                }
                v.sort_by(|a, b| a.0.total_cmp(&b.0));
                println!(" later ones middle {:.1} longest {:.1} ms, {} pages", v[v.len() / 2].0, v[v.len() - 1].0, v[v.len() / 2].1);
            }
        }
    }
}
