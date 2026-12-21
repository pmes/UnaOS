// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGFEAESTIMATE (LEDGER SR1335): the singular-suspect roller edge (owed by SR1333), detected from the mesh and the
//! supports alone (fea_core `roller_edges`).
//!
//! Mechanics: a roller is a symmetry plane (or frictionless contact); reflecting the body in it turns the corner where it
//! meets a free face at interior angle alpha into a free-free wedge of 2 alpha, singular when 2 alpha > 180 degrees
//! (Williams, J. Appl. Mech. 19 (1952) 526-528). So a roller on part of a flat face (180 degrees) or a side at 120 degrees
//! is singular-suspect; 90 degrees (every SR1333 symmetry roller) and 65 degrees are not. The study's `roller_edge_deg`
//! (default 5) is the margin past 90; the measured error of the angle on a true right angle is 0.81 degrees (quadratic
//! normal at a 45-degree arc piece).

mod bench;

use bench::{T, iso_fixture, lines, mesh, name_where, quarter_annulus, quarter_plate, rect, timed};
use fea_core::{Load, Road, Study, Support, roller_edges};
use geom_core::Vec3;
use sketch_core::Profile;

fn bottom_roller<'a>(m: &'a fea_core::VolMesh, mat: &'a material_core::Material, left_half: bool) -> Study<'a> {
    let mut s = Study::new(m, mat, T);
    s.supports = vec![Support::Roller { face: name_where(m, |x| x.y.abs() <= 1e-9 && (!left_half || x.x <= 5.0 + 1e-9)) }];
    s
}

#[test]
fn the_angle_decides_and_the_threshold_is_the_callers() {
    let mat = iso_fixture();
    println!("| profile | flagged edges | angles (degrees) |");
    for (label, pts, left, expect) in [
        ("trapezoid, side 65", vec![(0.0, 0.0), (10.0, 0.0), (10.0 - 4.663, 10.0), (4.663, 10.0)], false, 0usize),
        ("trapezoid, side 120", vec![(0.0, 0.0), (10.0, 0.0), (10.0 + 5.7735, 10.0), (-5.7735, 10.0)], false, 16),
        ("split bottom, roller on one half", vec![(0.0, 0.0), (5.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)], true, 8),
    ] {
        let m = mesh(&Profile { outer: lines(&pts), holes: vec![] }, 20.0, 2.5);
        let s = bottom_roller(&m, &mat, left);
        let e = roller_edges(&s).unwrap();
        let mut deg: Vec<f64> = e.iter().map(|x| x.degrees).collect();
        deg.sort_by(|a, b| a.partial_cmp(b).unwrap());
        deg.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
        println!("| {} | {} | {:?} |", label, e.len(), deg);
        assert_eq!(e.len(), expect, "{}", label);
        if label.contains("120") {
            // Both sides of the threshold: 120 > 90 + 29.9 is flagged, 120 < 90 + 30.1 is not.
            let mut a = bottom_roller(&m, &mat, false);
            a.roller_edge_deg = 29.9;
            let mut b = bottom_roller(&m, &mat, false);
            b.roller_edge_deg = 30.1;
            assert_eq!(roller_edges(&a).unwrap().len(), 16);
            assert!(roller_edges(&b).unwrap().is_empty());
            assert!(e.iter().all(|x| (x.degrees - 120.0).abs() <= PIN_ANGLE), "{:?}", deg);
        }
    }
    // No SR1333 benchmark roller is flagged: Kirsch, Lamé (all three rollers each), the hanging bar's top.
    let plate = mesh(&quarter_plate(), 2.0, 7.86);
    let annulus = mesh(&quarter_annulus(10.0, 20.0), 10.0, 10.0);
    for (label, m) in [("kirsch h 7.86", &plate), ("lame h 10", &annulus)] {
        let mut s = Study::new(m, &mat, T);
        s.supports = vec![
            Support::Roller { face: name_where(m, |x| x.x.abs() <= 1e-9) },
            Support::Roller { face: name_where(m, |x| x.y.abs() <= 1e-9) },
            Support::Roller { face: name_where(m, |x| x.z.abs() <= 1e-9) },
        ];
        s.roller_edge_deg = 0.0;
        let all = roller_edges(&s).unwrap();
        let worst = all.iter().map(|x| x.degrees - 90.0).fold(0.0f64, f64::max);
        println!("{}: at roller_edge_deg 0, {} edges past 90 degrees, the largest by {:.4} degrees", label, all.len(), worst);
        assert!(worst <= PIN_RIGHT_ANGLE, "{}", worst);
        s.roller_edge_deg = fea_core::ROLLER_EDGE_DEG;
        assert!(roller_edges(&s).unwrap().is_empty(), "{}: no flag at the default", label);
    }
    let bar = mesh(&rect(10.0, 10.0), 100.0, 5.0);
    let mut s = Study::new(&bar, &mat, T);
    s.supports = vec![Support::Roller { face: name_where(&bar, |x| x.z == 100.0) }];
    assert!(roller_edges(&s).unwrap().is_empty());
}

#[test]
fn a_half_supported_bar_peaks_on_the_roller_edge_and_says_so() {
    let mat = iso_fixture();
    let pr = Profile { outer: lines(&[(0.0, 0.0), (5.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]), holes: vec![] };
    println!("| h | worst von Mises (MPa) | at | on_support | max on the roller edge line x = 5, y = 0 |");
    let mut peaks = Vec::new();
    for h in [5.0, 2.5] {
        let m = mesh(&pr, 20.0, h);
        let mut s = Study::new(&m, &mat, T);
        s.road = Road::Envelope;
        s.supports = vec![
            Support::Roller { face: name_where(&m, |x| x.y.abs() <= 1e-9 && x.x <= 5.0 + 1e-9) },
            Support::Roller { face: name_where(&m, |x| x.z.abs() <= 1e-9) },
            Support::Roller { face: name_where(&m, |x| x.x.abs() <= 1e-9) },
        ];
        s.loads = vec![Load::Pressure { face: name_where(&m, |x| (x.y - 10.0).abs() <= 1e-9), p: 1.0 }];
        let (r, _) = timed(&format!("half roller h {}", h), &s);
        let line = (0..m.nodes.len()).filter(|&k| (m.nodes[k].x - 5.0).abs() <= 1e-9 && m.nodes[k].y.abs() <= 1e-9).map(|k| r.nodal_von_mises[k]).fold(0.0f64, f64::max);
        let w = r.worst;
        println!("| {} | {:.4} | ({:.3}, {:.3}, {:.3}) | {} | {:.4} |", h, w.von_mises, w.point.x, w.point.y, w.point.z, w.on_support, line);
        assert!(w.on_support, "the peak by the roller's edge is singular-suspect");
        if h == 2.5 {
            assert!((w.point.x - 5.0).abs() <= 1e-9 && w.point.y.abs() <= 1e-9, "the peak is on the roller edge");
        }
        peaks.push(w.von_mises);
    }
    assert!(peaks[1] > peaks[0], "the singular peak rises with refinement");
    for (p, pin) in peaks.iter().zip(PIN_PEAKS) {
        assert!((p - pin).abs() <= 1e-3, "peak {} vs {}", p, pin);
    }
    let _ = Vec3::ZERO;
}

/// The trapezoid's 120-degree edges read within this of 120 (measured 119.99999).
const PIN_ANGLE: f64 = 1e-3;
/// The largest excess over 90 degrees on the benchmark rollers at their coarsest level (measured 0.806).
const PIN_RIGHT_ANGLE: f64 = 0.81;
/// The half-supported bar's peak (MPa) at h 5 / 2.5 (the design probe: 1.8002 / 2.9764).
const PIN_PEAKS: [f64; 2] = [1.8002, 2.9764];
