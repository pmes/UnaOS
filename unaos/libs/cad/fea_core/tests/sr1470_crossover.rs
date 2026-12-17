// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-SCALE SR1470 (C6): THE CROSSOVER, measured. Each study on the envelope road (its planned multiply-adds, stated
//! before the factor, and its wall time) and on PCG with smoothed aggregation (its wall time); the ratio says which
//! road is faster at that cost. `ENVELOPE_FLOPS` is re-derived from this table (solve.rs). Release only, seconds to a
//! minute: `cargo test --release -p fea_core --test sr1470_crossover -- --ignored --nocapture`.

mod bench;
use bench::{T, circle, extrude_sized, iso_fixture, lines, name_where, rect};
use fea_core::{Load, Progress, Road, Study, Support, run_watched};
use geom_core::Vec3;
use sketch_core::Profile;
use std::f64::consts::PI;
use std::time::Instant;

fn timed(s: &Study) -> (f64, Option<f64>, usize) {
    let mut work = None;
    let t = Instant::now();
    let r = run_watched(s, &mut |p: Progress| {
        if p.work.is_some() {
            work = p.work;
        }
        true
    })
    .unwrap();
    (t.elapsed().as_secs_f64(), work, r.cost.iterations)
}

#[test]
#[ignore]
fn sr1470_crossover() {
    let mat = iso_fixture();
    let bar = rect(10.0, 10.0);
    let lug = Profile { outer: lines(&[(0.0, 0.0), (60.0, 0.0), (60.0, 20.0), (0.0, 20.0)]), holes: vec![circle(10.0, 10.0, 5.0, -2.0 * PI, 4)] };
    let brk = Profile { outer: lines(&[(0.0, 0.0), (60.0, 0.0), (60.0, 10.0), (10.0, 10.0), (10.0, 60.0), (0.0, 60.0)]), holes: vec![] };
    println!("| study | DOF | envelope plan (multiply-adds) | envelope s | SA s (iterations) | envelope / SA |");
    println!("|---|---|---|---|---|---|");
    let mut cases: Vec<(&str, f64)> = vec![("cantilever", 6.0), ("cantilever", 5.0), ("cantilever", 4.0), ("cantilever", 3.5), ("cantilever", 3.1), ("cantilever", 2.6), ("lug", 7.0), ("lug", 5.0), ("lug", 4.0), ("bracket", 7.0), ("bracket", 5.0), ("bracket", 4.0)];
    // SR_CANT: only these cantilever sizes (finding the boundary meshes road_cost.rs pins).
    if let Ok(v) = std::env::var("SR_CANT") {
        cases = v.split(',').map(|h| ("cantilever", h.parse().unwrap())).collect();
    }
    for (name, h) in cases {
        let m = match name {
            "cantilever" => extrude_sized(&bar, 100.0, h, None),
            "lug" => extrude_sized(&lug, 10.0, h, Some(4)),
            _ => extrude_sized(&brk, 20.0, h, None),
        };
        let mut s = Study::new(&m, &mat, T);
        match name {
            "cantilever" => {
                s.supports = vec![Support::Fixed { face: name_where(&m, |x| x.z == 0.0) }];
                s.loads = vec![Load::Force { face: name_where(&m, |x| x.z == 100.0), total: Vec3::new(0.0, -100.0, 0.0) }];
            }
            "lug" => {
                s.supports = vec![Support::Fixed { face: name_where(&m, |x| x.x == 60.0) }];
                s.loads = vec![Load::Bearing { face: name_where(&m, |x| ((x.x - 10.0).hypot(x.y - 10.0) - 5.0).abs() <= 1e-6), total: Vec3::new(-2000.0, 0.0, 0.0) }];
            }
            _ => {
                s.supports = vec![Support::Fixed { face: name_where(&m, |x| x.y == 60.0) }];
                s.loads = vec![Load::Force { face: name_where(&m, |x| x.x == 60.0), total: Vec3::new(0.0, -1000.0, 0.0) }];
            }
        }
        let mut e = s.clone();
        e.road = Road::Envelope;
        let mut p = s.clone();
        p.road = Road::Pcg;
        let (te, work, _) = timed(&e);
        let (tp, _, it) = timed(&p);
        println!("| {name} h {h} | {} | {:.3e} | {te:.2} | {tp:.2} ({it}) | {:.2} |", 3 * m.nodes.len(), work.unwrap_or(f64::NAN), te / tp);
    }
}
