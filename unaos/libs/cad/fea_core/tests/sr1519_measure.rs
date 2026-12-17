// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-CHECK-CAP (SR1519) MEASURE, a test file only (ignored; release): what the direct check (SR1502) costs on this box
//! as the part grows, so its own cap `kinds::CHECK_FLOPS` is a measured figure. A rod 10 x 10 x 100 pulled 0.05 mm
//! between held ends (its forward search does not settle, so the check is made), at `SR1519_H` (comma separated, mm;
//! default 5,4,3,2.5), and `SR1519_SIDE` its side (default 10). Per study: the DOF, the seconds to the check's first
//! stated factor, every factor's stated multiply-adds and its seconds, the answer, and the stated bytes against the
//! counted heap. Every size is refused by the study's own byte budget `SR1519_BUDGET` (default 6e9) before it allocates.
//! `cargo test --release -p fea_core --test sr1519_measure -- --ignored --nocapture`.

mod bench;
use bench::{T, extrude_sized, name_where, rect, s235};
use fea_core::kinds::buckling_lines;
use fea_core::{Stage, Study, Support, run_buckling_watched};
use geom_core::Vec3;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Instant;

struct Counting;
static CUR: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
// SAFETY: forwards to the system allocator unchanged; the counters are relaxed atomics read only by this test.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(l) };
        if !p.is_null() {
            let c = CUR.fetch_add(l.size(), Relaxed) + l.size();
            PEAK.fetch_max(c, Relaxed);
        }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) };
        CUR.fetch_sub(l.size(), Relaxed);
    }
}
#[global_allocator]
static A: Counting = Counting;

fn env_list(k: &str, d: &str) -> Vec<f64> {
    std::env::var(k).unwrap_or_else(|_| d.to_string()).split(',').map(|x| x.trim().parse().unwrap()).collect()
}

#[test]
#[ignore = "release measure (SR1519)"]
fn sr1519_measure() {
    let mat = s235();
    let side = env_list("SR1519_SIDE", "10")[0];
    let budget = env_list("SR1519_BUDGET", "6e9")[0] as usize;
    println!("CHECK_FLOPS {:e}, ENVELOPE_FLOPS {:e}", fea_core::kinds::CHECK_FLOPS, fea_core::ENVELOPE_FLOPS);
    for h in env_list("SR1519_H", "5,4,3,2.5") {
        let m = extrude_sized(&rect(side, side), 100.0, h, None);
        let mut s = Study::new(&m, &mat, T);
        s.budget = budget;
        s.supports = vec![
            Support::Fixed { face: name_where(&m, |x| x.z == 0.0) },
            Support::Moved { face: name_where(&m, |x| x.z == 100.0), by: Vec3::new(0.0, 0.0, 0.05) },
        ];
        let base = CUR.load(Relaxed);
        PEAK.store(base, Relaxed);
        let t0 = Instant::now();
        let mut check_at: Option<f64> = None;
        let mut factors: Vec<(f64, f64)> = Vec::new(); // (stated multiply-adds, its start in s)
        let mut last_step = usize::MAX;
        let r = run_buckling_watched(&s, 1, &mut |p| {
            if let (Some(w), Stage::Buckles { step }) = (p.work, p.stage) {
                if step != last_step {
                    let at = t0.elapsed().as_secs_f64();
                    check_at.get_or_insert(at);
                    factors.push((w, at));
                    last_step = step;
                }
            }
            true
        });
        let total = t0.elapsed().as_secs_f64();
        let peak = PEAK.load(Relaxed).saturating_sub(base);
        println!("== rod {side} x {side} x 100 h {h}: {total:.2} s, counted heap {peak} B");
        match r {
            Ok(b) => {
                println!("  {} DOF, stated {} B ({:+.2} %), checked {:?}", b.dofs, b.bytes, (b.bytes as f64 / peak as f64 - 1.0) * 100.0, b.checked);
                if let Some(c) = check_at {
                    println!("  the forward search {c:.2} s; the check {:.2} s, {} factors", total - c, factors.len());
                }
                for (i, (w, at)) in factors.iter().enumerate() {
                    let end = factors.get(i + 1).map(|x| x.1).unwrap_or(total);
                    println!("  factor {i}: stated {w:.3e} multiply-adds, {:.3} s ({:.3e} a second)", end - at, w / (end - at));
                }
                println!("  {:#?}", buckling_lines(&b));
            }
            Err(e) => println!("  refused: {e}"),
        }
    }
}
