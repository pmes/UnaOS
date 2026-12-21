// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGFEAESTIMATE (LEDGER SR1335): the recovery and the estimate do not raise a study's peak bytes.
//!
//! A counting global allocator (this test binary's only; the core allocates through `alloc` and knows nothing of it)
//! measures the heap peak of `run`. BEFORE: the same studies run at the cut 2d2d5901b (SR1333, no estimate) by the arc's
//! design probe with the same counting allocator: cantilever h 5 (envelope) 48,955,952 bytes, Lamé h 5 (envelope)
//! 11,949,056, Kirsch h 7.86 (PCG) 100,046,752; accounted `Cost.bytes` 69,442,784 / 16,942,112 / 141,839,456. AFTER: this
//! run, the estimate included (it runs once the assembly's triplets are freed; the assembly stays the peak).

mod bench;

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Instant;

use bench::{T, iso_fixture, mesh, name_where, quarter_annulus, quarter_plate, rect};
use fea_core::{Load, Road, Study, Support, run};
use geom_core::Vec3;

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
static COUNTING: Counting = Counting;

#[test]
fn the_estimate_keeps_the_peak_and_the_accounted_bytes() {
    let mat = iso_fixture();
    let bar = mesh(&rect(10.0, 10.0), 100.0, 5.0);
    let annulus = mesh(&quarter_annulus(10.0, 20.0), 10.0, 5.0);
    let plate = mesh(&quarter_plate(), 2.0, 7.86);
    let mut cant = Study::new(&bar, &mat, T);
    cant.road = Road::Envelope;
    cant.supports = vec![Support::Fixed { face: name_where(&bar, |x| x.z == 0.0) }];
    cant.loads = vec![Load::Force { face: name_where(&bar, |x| x.z == 100.0), total: Vec3::new(0.0, -100.0, 0.0) }];
    let mut lame = Study::new(&annulus, &mat, T);
    lame.road = Road::Envelope;
    lame.supports = vec![
        Support::Roller { face: name_where(&annulus, |x| x.x.abs() <= 1e-9) },
        Support::Roller { face: name_where(&annulus, |x| x.y.abs() <= 1e-9) },
        Support::Roller { face: name_where(&annulus, |x| x.z.abs() <= 1e-9) },
    ];
    lame.loads = vec![Load::Pressure { face: name_where(&annulus, |x| ((x.x * x.x + x.y * x.y).sqrt() - 10.0).abs() <= 1e-9), p: 100.0 }];
    let mut kirsch = Study::new(&plate, &mat, T);
    kirsch.road = Road::Pcg;
    kirsch.supports = vec![
        Support::Roller { face: name_where(&plate, |x| x.x.abs() <= 1e-9) },
        Support::Roller { face: name_where(&plate, |x| x.y.abs() <= 1e-9) },
        Support::Roller { face: name_where(&plate, |x| x.z.abs() <= 1e-9) },
    ];
    kirsch.loads = vec![Load::Force { face: name_where(&plate, |x| (x.x - 100.0).abs() <= 1e-9), total: Vec3::new(20000.0, 0.0, 0.0) }];
    println!("| study | heap peak before (2d2d5901b) | heap peak after | accounted bytes before | after | run time (ms) |");
    for (label, s, before, accounted) in [
        ("cantilever h 5 envelope", &cant, 48_955_952usize, 69_442_784usize),
        ("Lame h 5 envelope", &lame, 11_949_056, 16_942_112),
        ("Kirsch h 7.86 PCG", &kirsch, 100_046_752, 141_839_456),
    ] {
        let base = CUR.load(Relaxed);
        PEAK.store(base, Relaxed);
        let t = Instant::now();
        let r = run(s).unwrap();
        let ms = t.elapsed().as_secs_f64() * 1e3;
        let after = PEAK.load(Relaxed) - base;
        println!("| {} | {} | {} | {} | {} | {:.0} |", label, before, after, accounted, r.cost.bytes, ms);
        assert!(after <= before, "{}: the estimate raised the heap peak {} -> {}", label, before, after);
        // VUGFEASTREAM (SR1342): the accounted peak is no longer SR1333's triplet assembly; it is exact and smaller.
        let now = match label {
            "cantilever h 5 envelope" => ACCOUNTED_NOW[0],
            "Lame h 5 envelope" => ACCOUNTED_NOW[1],
            _ => ACCOUNTED_NOW[2],
        };
        assert!(r.cost.bytes < accounted, "{}: accounted {} not below SR1333's {}", label, r.cost.bytes, accounted);
        assert_eq!(r.cost.bytes, now, "{}: the exact accounted peak", label);
        drop(r);
    }
}

/// VUGFEASTREAM (SR1342): `Cost.bytes` of the three studies with the streamed assembly and IC(0) (measured, exact);
/// VUGFEASUPPORTS (SR1349, PIN EDIT 2 approved by the seat's MEASURE): FEA-RESULT-BYTES counts what SR1342's figure left
/// out (the active view, the frames, the load vector, the result's vectors, the estimate's fits, IC(0)'s permuted
/// right-hand side), so the figures grow from 11,624,952 / 2,716,200 / 15,394,864 to these, measured; the heap peaks
/// beside them (stream_peak.rs) are unchanged and now at or below them.
// VUGSTUDYNAMES (SR1364): the active boundary faces are keyed by their body face Id (8 bytes) where they were keyed by
// the four-field Name (12, padded): every figure 8 bytes per boundary triangle lower (352 / 154 / 1,440 triangles),
// moved from 12,106,019 / 2,856,158 / 16,678,902.
// FEA-SCALE SR1470 (a moved pin): the Kirsch study's PCG is smoothed aggregation by default, its exact figure
// 16,436,766 (IC(0)'s was 16,667,382; the heap peak beside it is still at or below the 2d2d5901b figure).
const ACCOUNTED_NOW: [usize; 3] = [12_103_203, 2_854_926, 16_436_766];
