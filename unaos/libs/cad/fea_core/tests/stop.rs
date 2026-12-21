// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! FEAROUNDHOLE (LEDGER SR1407): a study can be watched and stopped (`run_watched`; no thread in the core, the caller's
//! closure is the only seam). ONE test in its own binary, because it reads this process's heap through a counting global
//! allocator and a parallel test would move it.
//!
//! * A full run reports the stages in order (assembling, factoring or iterating, recovering), each stage's fraction
//!   never decreasing, the iteration and factor fractions ending at 1, and the stage in words a face can show.
//! * A stop answered INSIDE each stage (assembly at its second check, the envelope factor past a third of its work,
//!   PCG past a third, the recovery at its first check) returns `Stopped { that stage }`: the watch is never asked again
//!   after it answered false, the call returns within 0.5 s of the stop (dev profile), no result exists, and the heap is
//!   back to its level before the run (every buffer dropped).

mod bench;

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Instant;

use bench::{T, iso_fixture, mesh, name_where, rect};
use fea_core::{FeaError, Load, Progress, Road, Stage, Study, Support, VolMesh, run_watched};
use geom_core::Vec3;

struct Counting;
static CUR: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(l) };
        if !p.is_null() {
            CUR.fetch_add(l.size(), Relaxed);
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

fn cantilever<'a>(m: &'a VolMesh, mat: &'a material_core::Material, road: Road) -> Study<'a> {
    let mut s = Study::new(m, mat, T);
    s.supports = vec![Support::Fixed { face: name_where(m, |x| x.z == 0.0) }];
    s.loads = vec![Load::Force { face: name_where(m, |x| x.z == 100.0), total: Vec3::new(0.0, -100.0, 0.0) }];
    s.road = road;
    s
}

#[test]
fn a_watched_study_reports_its_stages_and_stops_promptly_inside_each_holding_nothing() {
    let mat = iso_fixture();
    let m = mesh(&rect(10.0, 10.0), 100.0, 3.5);
    // A full run on each road: stages in order, fractions never decreasing within a stage.
    for road in [Road::Envelope, Road::Pcg] {
        let mut seen: Vec<Progress> = Vec::new();
        let r = run_watched(&cantilever(&m, &mat, road), &mut |p| {
            seen.push(p);
            true
        });
        assert!(r.is_ok(), "{road:?}: {:?}", r.err());
        for w in seen.windows(2) {
            assert!(w[0].stage <= w[1].stage, "{road:?}: the stages run in order: {:?} then {:?}", w[0].stage, w[1].stage);
            if w[0].stage == w[1].stage {
                assert!(w[1].fraction.unwrap_or(0.0) >= w[0].fraction.unwrap_or(0.0), "{road:?}: {:?} went backwards", w[0].stage);
            }
        }
        let middle = if road == Road::Envelope { Stage::Factoring } else { Stage::Iterating };
        let last_mid = seen.iter().rev().find(|p| p.stage == middle).unwrap();
        assert_eq!(last_mid.fraction, Some(1.0), "{road:?}: {middle:?} ends at 1");
        let stages: Vec<Stage> = seen.iter().map(|p| p.stage).collect();
        assert!(stages.contains(&Stage::Assembling) && stages.contains(&middle) && stages.contains(&Stage::Recovering));
        println!("{road:?}: {} progress calls; e.g. \"{}\"", seen.len(), seen[seen.len() / 2].words());
    }
    // A stop inside each stage.
    let cases: [(Road, Stage, f64); 4] = [
        (Road::Envelope, Stage::Assembling, 0.0),
        (Road::Envelope, Stage::Factoring, 0.33),
        (Road::Pcg, Stage::Iterating, 0.33),
        (Road::Pcg, Stage::Recovering, 0.0),
    ];
    for (road, stage, past) in cases {
        let s = cantilever(&m, &mat, road);
        let before = CUR.load(Relaxed);
        let (mut stopped_at, mut after) = (None::<Instant>, 0usize);
        let mut calls = 0usize;
        let r = run_watched(&s, &mut |p| {
            if stopped_at.is_some() {
                after += 1;
                return false;
            }
            if p.stage == stage {
                calls += 1;
                if p.fraction.unwrap_or(0.0) > past || (past == 0.0 && calls >= 2) || (stage == Stage::Recovering) {
                    stopped_at = Some(Instant::now());
                    return false;
                }
            }
            true
        });
        let took = stopped_at.expect("the stop was answered").elapsed().as_secs_f64();
        let held = CUR.load(Relaxed) as i64 - before as i64;
        println!("stop inside {stage:?} ({road:?}): returned {:.4} s after the stop, asked again {after} times, heap {held:+} bytes against before", took);
        assert!(matches!(r, Err(FeaError::Stopped { stage: s2 }) if s2 == stage), "{stage:?}: {:?}", r.as_ref().err());
        assert_eq!(after, 0, "the watch is never asked again after it answered false");
        assert!(took < 0.5, "{stage:?}: promptly ({took} s)");
        assert_eq!(held, 0, "{stage:?}: every buffer dropped");
    }
}
