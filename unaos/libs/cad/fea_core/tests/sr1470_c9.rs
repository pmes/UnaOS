// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-SCALE SR1470 (C9): EVERY EXISTING RESULT HOLDS. Each benchmark study on the product as it ships (Study::new's
//! defaults: Auto, smoothed aggregation, the floor-aware stop) against the SAME study on the road the product took
//! before SR1470: the envelope when its stated plan was at most 2e9 multiply-adds (SR1407's ENVELOPE_FLOPS), else
//! PCG + IC(0) on RCM. Energy within 1e-8 relative, the peak von Mises within 1e-6, PeakTrust's sentences the same.
//! The road each took is printed: the studies whose road moved (a plan between 7e8 and 2e9: envelope -> SA; past 2e9:
//! IC(0) -> SA) are the ones this measures. Release, about a minute:
//! `cargo test --release -p fea_core --test sr1470_c9 -- --ignored --nocapture`.

mod bench;
use std::f64::consts::PI;

use bench::{T, circle, extrude_sized, hole_at, iso_fixture, lines, mesh, name_where, quarter_annulus, quarter_plate, rect, two_hole_plate};
use fea_core::{Companion, Level, Load, Precond, Progress, Road, Stage, Study, Support, Unchecked, VolMesh, peak_trust, run, run_watched};
use geom_core::Vec3;
use sketch_core::Profile;

/// The planned envelope work, stated before the factor (the study stopped there).
fn plan(s: &Study) -> f64 {
    let mut e = s.clone();
    e.road = Road::Envelope;
    let mut work = f64::INFINITY;
    let _ = run_watched(&e, &mut |p: Progress| {
        if p.stage == Stage::Factoring && p.work.is_some() {
            work = p.work.unwrap();
            return false;
        }
        true
    });
    work
}

fn compare(label: &str, s: &Study) -> (f64, f64) {
    let w = plan(s);
    let mut old = s.clone();
    if w <= 2e9 {
        old.road = Road::Envelope;
    } else {
        old.road = Road::Pcg;
        old.precond = Precond::Ic0;
    }
    let ro = run(&old).expect("the old road answers");
    let rn = run(s).expect("the product answers");
    let de = ((rn.energy - ro.energy) / ro.energy).abs();
    let dp = ((rn.worst.von_mises - ro.worst.von_mises) / ro.worst.von_mises).abs();
    let po = peak_trust(Level { study: &old, result: &ro }, Companion::Unchecked(Unchecked::Off)).sentences();
    let pn = peak_trust(Level { study: s, result: &rn }, Companion::Unchecked(Unchecked::Off)).sentences();
    println!(
        "| {label} | {} | {w:.2e} | {} | {} | {de:.1e} | {dp:.1e} | {} |",
        rn.cost.dofs,
        if w <= 2e9 { "envelope" } else { "PCG + IC(0)" },
        rn.cost.road_words(),
        if po == pn { "same" } else { "DIFFERENT" }
    );
    assert!(de <= 1e-8, "{label}: energy {de:e}");
    assert!(dp <= 1e-6, "{label}: peak {dp:e}");
    assert_eq!(po, pn, "{label}: PeakTrust's sentences");
    (de, dp)
}

fn cantilever(m: &VolMesh, mat: &material_core::Material) -> Study<'static> {
    let mut s = Study::new(leak(m), leak(mat), T);
    s.supports = vec![Support::Fixed { face: name_where(m, |x| x.z == 0.0) }];
    s.loads = vec![Load::Force { face: name_where(m, |x| x.z == 100.0), total: Vec3::new(0.0, -100.0, 0.0) }];
    s
}

fn leak<T: Clone>(x: &T) -> &'static T {
    Box::leak(Box::new(x.clone()))
}

#[test]
#[ignore]
fn sr1470_every_result_holds() {
    let mat = iso_fixture();
    println!("| study | DOF | plan (multiply-adds) | before | now | energy diff | peak diff | PeakTrust |");
    println!("|---|---|---|---|---|---|---|---|");
    let mut worst = (0.0f64, 0.0f64);
    let mut keep = |x: (f64, f64)| worst = (worst.0.max(x.0), worst.1.max(x.1));
    for h in [5.0, 4.0, 3.7, 3.1, 2.6] {
        let m = mesh(&rect(10.0, 10.0), 100.0, h);
        keep(compare(&format!("cantilever h {h}"), &cantilever(&m, &mat)));
    }
    // Kirsch: the quarter plate with rollers, 20 kN on x = 100.
    for h in [7.86, 5.0] {
        let m = leak(&mesh(&quarter_plate(), 2.0, h));
        let mut s = Study::new(m, leak(&mat), T);
        s.supports = vec![
            Support::Roller { face: name_where(m, |x| x.x.abs() <= 1e-9) },
            Support::Roller { face: name_where(m, |x| x.y.abs() <= 1e-9) },
            Support::Roller { face: name_where(m, |x| x.z.abs() <= 1e-9) },
        ];
        s.loads = vec![Load::Force { face: name_where(m, |x| (x.x - 100.0).abs() <= 1e-9), total: Vec3::new(20000.0, 0.0, 0.0) }];
        keep(compare(&format!("Kirsch h {h}"), &s));
    }
    // Lame: the quarter annulus with rollers, 100 MPa inside.
    for h in [5.0, 2.5] {
        let m = leak(&mesh(&quarter_annulus(10.0, 20.0), 10.0, h));
        let mut s = Study::new(m, leak(&mat), T);
        s.supports = vec![
            Support::Roller { face: name_where(m, |x| x.x.abs() <= 1e-9) },
            Support::Roller { face: name_where(m, |x| x.y.abs() <= 1e-9) },
            Support::Roller { face: name_where(m, |x| x.z.abs() <= 1e-9) },
        ];
        s.loads = vec![Load::Pressure { face: name_where(m, |x| ((x.x * x.x + x.y * x.y).sqrt() - 10.0).abs() <= 1e-9), p: 100.0 }];
        keep(compare(&format!("Lame h {h}"), &s));
    }
    // The SR1349 lug (60 x 20 x 2, bearing 2,000 N) and the thick lug (x 10).
    let lugp = Profile { outer: lines(&[(0.0, 0.0), (60.0, 0.0), (60.0, 20.0), (0.0, 20.0)]), holes: vec![circle(10.0, 10.0, 5.0, -2.0 * PI, 4)] };
    for (t, h, q) in [(2.0, 5.0, 4), (10.0, 5.0, 4), (10.0, 4.0, 4), (10.0, 2.5, 8)] {
        let m = leak(&extrude_sized(&lugp, t, h, Some(q)));
        let mut s = Study::new(m, leak(&mat), T);
        s.supports = vec![Support::Fixed { face: name_where(m, |x| x.x == 60.0) }];
        s.loads = vec![Load::Bearing { face: hole_at(m, 10.0, 10.0, 5.0), total: Vec3::new(-2000.0, 0.0, 0.0) }];
        keep(compare(&format!("lug {t} thick h {h} q {q}"), &s));
    }
    // The two-hole plate, 1,000 N on its far end.
    let m = leak(&extrude_sized(&two_hole_plate(), 5.0, 5.0, Some(4)));
    let mut s = Study::new(m, leak(&mat), T);
    s.supports = vec![Support::Fixed { face: name_where(m, |x| x.x.abs() <= 1e-9) }];
    let far = m.nodes.iter().fold(f64::NEG_INFINITY, |a, p| a.max(p.x));
    s.loads = vec![Load::Force { face: name_where(m, |x| (x.x - far).abs() <= 1e-9), total: Vec3::new(1000.0, 0.0, 0.0) }];
    keep(compare("two-hole plate h 5", &s));
    // The L-bracket (the sharp inside corner), at h 5 and h 4.
    let brk = Profile { outer: lines(&[(0.0, 0.0), (60.0, 0.0), (60.0, 10.0), (10.0, 10.0), (10.0, 60.0), (0.0, 60.0)]), holes: vec![] };
    for h in [5.0, 4.0] {
        let m = leak(&extrude_sized(&brk, 20.0, h, None));
        let mut s = Study::new(m, leak(&mat), T);
        s.supports = vec![Support::Fixed { face: name_where(m, |x| x.y == 60.0) }];
        s.loads = vec![Load::Force { face: name_where(m, |x| x.x == 60.0), total: Vec3::new(0.0, -1000.0, 0.0) }];
        keep(compare(&format!("bracket h {h}"), &s));
    }
    println!("worst: energy {:.1e}, peak {:.1e}", worst.0, worst.1);
}
