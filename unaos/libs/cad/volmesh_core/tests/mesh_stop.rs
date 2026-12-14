// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! FEAROUNDHOLE (LEDGER SR1408): the general road can be watched and stopped INSIDE a round. ONE test in its own binary
//! (a counting global allocator reads this process's heap; a parallel test would move it).
//!
//! The round-hole bar (tests/octree.rs's body), h 5, 4 per quarter turn: a full watched run reports every step of its
//! round, and a stop answered at the 3rd "inserting points" check (inside the round, past the surface) returns
//! `Refusal::Stopped { round: 1 }` within 0.5 s (dev profile), the watch is never asked again, and the heap is back to its
//! level before the call.

mod common;
use common::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Instant;
use volmesh_core::brep_core;
use volmesh_core::{Frame, GeneralOptions, MeshParams, Profile, Refusal, SizeField, Vec3, mesh_general_watched};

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

#[test]
fn a_mesh_stops_inside_a_round_promptly_and_holds_nothing() {
    let bar = Profile { outer: lines(&rect(0.0, 0.0, 10.0, 10.0)), holes: vec![] };
    let b = brep_core::extrude(&bar, &Frame::WORLD, Vec3::Z, 100.0, T).unwrap();
    let f = Frame { o: Vec3::new(0.0, 11.0, 0.0), x: Vec3::X, y: Vec3::Z, z: Vec3::new(0.0, -1.0, 0.0) };
    let disc = Profile { outer: circle(5.0, 50.0, 2.0, 2.0 * std::f64::consts::PI, 9), holes: vec![] };
    let cutter = brep_core::extrude(&disc, &f, Vec3::new(0.0, -1.0, 0.0), 12.0, T).unwrap();
    let body = brep_core::difference(&b, &cutter, T).unwrap();
    let p = MeshParams { h: 5.0, max_elements: 10_000_000 };
    let field = SizeField { per_quarter_turn: Some(4), faces: vec![], grade: volmesh_core::DEFAULT_GRADE };
    let mut steps: Vec<&'static str> = Vec::new();
    mesh_general_watched(&body, &p, &field, GeneralOptions::default(), T, &mut |m| {
        if steps.last() != Some(&m.step) {
            steps.push(m.step);
        }
        true
    })
    .unwrap();
    println!("the steps of a round: {steps:?}");
    for s in ["starting a round", "the surface", "inserting points", "quality", "quadratic nodes"] {
        assert!(steps.contains(&s), "{s}");
    }
    let before = CUR.load(Relaxed);
    let (mut seen, mut after, mut at) = (0usize, 0usize, None::<Instant>);
    let r = mesh_general_watched(&body, &p, &field, GeneralOptions::default(), T, &mut |m| {
        if at.is_some() {
            after += 1;
            return false;
        }
        if m.step == "inserting points" {
            seen += 1;
            if seen == 3 {
                at = Some(Instant::now());
                return false;
            }
        }
        true
    });
    let took = at.expect("stopped").elapsed().as_secs_f64();
    let held = CUR.load(Relaxed) as i64 - before as i64;
    println!("stopped inside round 1: returned {took:.4} s after the stop, asked again {after} times, heap {held:+} bytes");
    assert!(matches!(r, Err(Refusal::Stopped { round: 1 })), "{:?}", r.as_ref().err());
    assert_eq!(after, 0);
    assert!(took < 0.5);
    assert_eq!(held, 0);
}
