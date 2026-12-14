// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! FEAROUNDHOLE (LEDGER SR1409): a study in the document is watched and stopped through `solve_study_watched` (no
//! thread: the caller's closure is the only seam). ONE test in its own binary: a counting global allocator reads this
//! process's heap, and a parallel test would move it.
//!
//! * A full solve of the cantilever with a square hole through the web (the general road) reports the stages in order
//!   (meshing, assembling, the solve, recovering), the whole study's fraction never decreasing and ending at 1, and the
//!   stage in words ("meshing (round 1: the surface)", "solving (iterating), 42 %", ...).
//! * The worst two places to stop: INSIDE a mesher round (the first "inserting points" check) and INSIDE the envelope
//!   factor (the plain cantilever on the swept road, past a third of the factor's work). Each returns
//!   `StudyFault::Stopped` naming its stage, the watch is never asked again, the call returns within 0.5 s of the stop
//!   (dev profile), and the heap is back to its level before the call.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Instant;

use doc_core::{Limits, Progress, StudyFault, StudyOut, StudyStage, read, replay, solve_study_watched};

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

const LIM: Limits = Limits { elements: 50_000_000, bytes: 1 << 34 };

fn rect(sk: &str, z: f64, x0: f64, y0: f64, x1: f64, y1: f64) -> String {
    format!(
        "sketch {sk} o=[0 0 {z}] z=[0 0 1] x=[1 0 0]\npoint {sk}a sketch={sk} x={x0} y={y0}\npoint {sk}b sketch={sk} x={x1} y={y0}\n\
         point {sk}c sketch={sk} x={x1} y={y1}\npoint {sk}d sketch={sk} x={x0} y={y1}\nline {sk}l1 sketch={sk} a={sk}a b={sk}b\n\
         line {sk}l2 sketch={sk} a={sk}b b={sk}c\nline {sk}l3 sketch={sk} a={sk}c b={sk}d\nline {sk}l4 sketch={sk} a={sk}d b={sk}a\n"
    )
}

/// The SR1371 cantilever at h 5 with `features` after the bar.
fn study(features: &str) -> StudyOut {
    let text = format!(
        "vug-doc version=1 lin=1e-6 ang=1e-9\n{}extrude bar sketch=s1 outer=s1l1 dir=[0 0 1] length=100\n{features}material m1 of=bar lib=steel-s235\n\
         study t1 of=bar h=5\nsupport root study=t1 kind=fixed face=[extrude cap_start 0 0]\nload tip study=t1 face=[extrude cap_end 0 0] force=[0 -100 0]\n",
        rect("s1", 0.0, 0.0, 0.0, 10.0, 10.0)
    );
    let d = read(&text).unwrap();
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    r.studies[0].clone()
}

#[test]
fn a_study_reports_its_stages_and_stops_inside_a_mesher_round_and_inside_the_factor_holding_nothing() {
    let tol = brep_core::Tol::DEFAULT;
    // The square hole through the web (study_lift.rs's HOLE): the general road.
    let hole = "sketch s2 o=[0 11 0] z=[0 -1 0] x=[1 0 0]\npoint s2a sketch=s2 x=3 y=48\npoint s2b sketch=s2 x=7 y=48\npoint s2c sketch=s2 x=7 y=52\n\
                point s2d sketch=s2 x=3 y=52\nline s2l1 sketch=s2 a=s2a b=s2b\nline s2l2 sketch=s2 a=s2b b=s2c\nline s2l3 sketch=s2 a=s2c b=s2d\n\
                line s2l4 sketch=s2 a=s2d b=s2a\nextrude hole sketch=s2 outer=s2l1 dir=[0 -1 0] length=12 as=cut into=bar\n";
    let general = study(hole);
    assert!(general.sweep.is_none());
    let mut seen: Vec<Progress> = Vec::new();
    solve_study_watched(&general, LIM, tol, &mut |p| {
        seen.push(p.clone());
        true
    })
    .unwrap();
    assert!(seen.windows(2).all(|w| w[1].fraction >= w[0].fraction && w[1].stage >= w[0].stage), "never backwards");
    assert_eq!(seen.last().unwrap().fraction, 1.0);
    let words: Vec<&str> = seen.iter().map(|p| p.words.as_str()).collect();
    for w in ["meshing (round 1: the surface)", "meshing (round 1: inserting points)", "assembling the stiffness, 0 %"] {
        assert!(words.contains(&w), "{w} among {:?}", &words[..8]);
    }
    assert!(words.iter().any(|w| w.starts_with("factoring the stiffness") || w.starts_with("solving (iterating)")));
    assert!(words.iter().any(|w| w.starts_with("recovering the stresses")));
    println!("{} progress calls, e.g. {:?}", seen.len(), [words[1], words[words.len() / 2], words[words.len() - 2]]);
    // The two stops.
    let swept = study("");
    assert!(swept.sweep.is_some());
    for (s, stage, past, label) in [(&general, StudyStage::Meshing, 0.0, "inside a mesher round"), (&swept, StudyStage::Factoring, 0.0, "inside the envelope factor")] {
        let before = CUR.load(Relaxed);
        let (mut at, mut after, mut inner) = (None::<Instant>, 0usize, 0usize);
        let r = solve_study_watched(s, LIM, tol, &mut |p| {
            if at.is_some() {
                after += 1;
                return false;
            }
            let inside = match stage {
                StudyStage::Meshing => p.words == "meshing (round 1: inserting points)",
                _ => p.stage == stage && {
                    inner += 1;
                    inner >= 3
                },
            };
            if inside && p.fraction >= past {
                at = Some(Instant::now());
                return false;
            }
            true
        });
        let took = at.expect("the stop was answered").elapsed().as_secs_f64();
        // The heap is read BEFORE anything is printed (the harness's captured output is itself a heap buffer): first with
        // the refusal still held (the study's id), then with it dropped, when nothing of the study may remain.
        let with_refusal = CUR.load(Relaxed) as i64 - before as i64;
        let stopped_at = match &r {
            Err(StudyFault::Stopped { stage: s2, .. }) => Some(*s2),
            _ => None,
        };
        let said = r.as_ref().err().map(|e| e.to_string()).unwrap_or_default();
        drop(r);
        let held = CUR.load(Relaxed) as i64 - before as i64 - said.capacity() as i64;
        println!("stop {label}: \"{said}\"; returned {took:.4} s after it, asked again {after} times, heap {with_refusal:+} bytes with the refusal held, {held:+} once dropped");
        assert_eq!(stopped_at, Some(stage), "{label}: {said}");
        assert_eq!(after, 0, "{label}");
        assert!(took < 0.5, "{label}: {took}");
        assert_eq!(held, 0, "{label}: every buffer dropped");
    }
}
