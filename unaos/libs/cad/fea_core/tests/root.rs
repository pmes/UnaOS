// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-THREAD (SR1902): the table's factors, and one notch by the sum on paper. (On a bolt as drawn: doc_core tests/study_thread.rs.)

mod bonded_common;
mod bench;
use bonded_common::lib;
use fea_core::root::{HARDER, Made, Section, notch};
use fea_core::{Cycle, Life};
use geom_core::Vec3;
use std::f64::consts::PI;

#[test]
fn the_factors_are_the_tables() {
    for (made, su, want) in [(Made::Rolled, 360.0, [2.2, 2.1]), (Made::Cut, 520.0, [2.8, 2.1]), (Made::Rolled, HARDER, [3.0, 2.3]), (Made::Cut, 1040.0, [3.8, 2.3])] {
        assert_eq!(made.notch(su), want, "{made:?} at {su} MPa");
    }
}

#[test]
fn a_notch_by_the_sum_on_paper() {
    let m = lib("steel-s235");
    let cut = |pull: f64, bend: f64| Section { at: Vec3::ZERO, pull, across: Vec3::ZERO, bend: Vec3::Y * bend };
    let (a, z) = (PI * 25.0, PI * 1000.0 / 32.0);
    // 10 mm wide: 5000 to 7000 N, and 5 to 9 N m of bending with it.
    let n = notch(&m, 10.0, 2.5, &[cut(7000.0, 9000.0)], Some((Cycle::ZeroToMax, &[cut(5000.0, 5000.0)]))).unwrap();
    let (swing, stands) = (1000.0 / a + 2000.0 / z, 6000.0 / a + 7000.0 / z);
    assert!((n.amplitude / swing - 1.0).abs() < 1e-12 && (n.mean / stands - 1.0).abs() < 1e-12 && (n.highest / (swing + stands) - 1.0).abs() < 1e-12);
    let f = n.fatigue.unwrap().unwrap();
    assert!((f.factor.unwrap() * (2.5 * swing / 180.0 + stands / 360.0) - 1.0).abs() < 1e-12, "the notch counts what swings and not what stands");
    // The worst place is the one Goodman's line is lowest at; the highest stress may be at another.
    let on = [cut(9000.0, 0.0), cut(7000.0, 0.0)];
    let off = [cut(9000.0, 0.0), cut(1000.0, 0.0)];
    let n = notch(&m, 10.0, 2.5, &on, Some((Cycle::ZeroToMax, &off))).unwrap();
    assert!((n.highest * a / 9000.0 - 1.0).abs() < 1e-12 && (n.amplitude * a / 3000.0 - 1.0).abs() < 1e-12);
    // Pushed past yield it has no life.
    let n = notch(&m, 10.0, 2.5, &[cut(20_000.0, 0.0)], Some((Cycle::ZeroToMax, &[cut(0.0, 0.0)]))).unwrap();
    assert!(matches!(n.fatigue.unwrap().unwrap().life, Life::Yields(y) if y == 235.0) && n.against_yield.unwrap() < 1.0);
    // Nothing swings: only what stands.
    let n = notch(&m, 10.0, 2.5, &[cut(7000.0, 0.0)], None).unwrap();
    assert!(n.fatigue.is_none() && (n.highest * a / 7000.0 - 1.0).abs() < 1e-12);
}
