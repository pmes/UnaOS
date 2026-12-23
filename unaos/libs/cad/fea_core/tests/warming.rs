// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-WARMING (SR1800): a part warmed or cooled from one temperature all over, against closed forms.
//! * A SMALL PART IN SLOW AIR is one temperature: air (1 − exp(−h A t / rho c V)), and the time to reach a temperature is its inverse.
//! * A SLAB COOLED ON BOTH FACES, Biot number 1: the series Σ A_n cos(z_n x / L) exp(−z_n² Fo), z tan z = Bi, A = 4 sin z / (2 z + sin 2 z); at a
//!   Fourier number of 1 its first term alone is good to 1e-6.
//! * WATTS INTO A PART THAT LOSES NONE: P t / (rho c V) on average, and every joule is in it.
//! * THE STRESS OF A PLATE THROWN IN COLD WATER: E alpha (T mean − T) / (1 − nu) away from its rim; highest on the way, not at the end.

mod bench;
mod bonded_common;
use bench::{extrude_sized, name_where, rect, s235};
use bonded_common::{T, boxb, lib, pieces, steps};
use fea_core::contact::Contact;
use fea_core::heat::warming::{Until, Warming};
use fea_core::heat::warming;
use fea_core::{FeaError, Heat, Study, Support, VolMesh, bonded, run};
use geom_core::Vec3;
use material_core::{Field, Material};

fn fig(m: &Material, f: Field) -> f64 {
    m.field(f).unwrap().published()
}

fn go(s: &Study, h: &[Heat], u: Until) -> Result<Warming, FeaError> {
    warming(s, h, u, &mut |_| true)
}

/// The first `n` roots of z tan z = bi.
fn roots(bi: f64, n: usize) -> Vec<f64> {
    (0..n)
        .map(|k| {
            let (mut lo, mut hi) = (k as f64 * std::f64::consts::PI + 1e-12, (k as f64 + 0.5) * std::f64::consts::PI - 1e-12);
            for _ in 0..200 {
                let m = 0.5 * (lo + hi);
                if m * m.tan() > bi { hi = m } else { lo = m }
            }
            0.5 * (lo + hi)
        })
        .collect()
}

/// How far the slab still is from the air, of 1 at first: at x / L, or on average.
fn left(z: &[f64], fo: f64, x: Option<f64>) -> f64 {
    z.iter().map(|z| 4.0 * z.sin() / (2.0 * z + (2.0 * z).sin()) * x.map_or(z.sin() / z, |x| (z * x).cos()) * (-z * z * fo).exp()).sum()
}

#[test]
fn a_small_part_in_slow_air() {
    let (al, m) = (lib("al-6061-t6"), extrude_sized(&rect(10.0, 10.0), 10.0, 5.0, None));
    let s = Study::new(&m, &al, T);
    let (h, air) = (20.0, 80.0);
    // m² and m³; Biot h (V / A) / k = 2e-4: early on a corner is 0.07 K before the middle.
    let tau = 2700.0 * fig(&al, Field::SpecificHeat) * 1e-6 / (h * 6e-4);
    let rest = [Heat::Rest { h, air, every: true }];
    let w = go(&s, &rest, Until::Time(tau)).unwrap();
    println!("tau {tau} s\n{:#?}", w.lines());
    for (t, x) in w.times().iter().zip(&w.seen).skip(20) {
        let want = air * (1.0 - (-t / tau).exp());
        assert!((x.hottest.value - want).abs() < 1e-3 * air && (x.coldest.value - want).abs() < 1e-3 * air, "{t}: {} and {} for {want}", x.coldest.value, x.hottest.value);
    }
    let last = w.seen.last().unwrap();
    println!("halved {}, outside {:?}; after one tau {} for {}", w.halved, w.outside, last.hottest.value, air * (1.0 - (-1.0f64).exp()));
    assert!((last.when, w.end, w.seen.len()) == (Some(tau), tau, 40) && w.halved < 0.05 && w.outside.unwrap() < 0.01);
    // What went in is what is kept.
    assert!((w.given - w.kept).abs() < 1e-6 * w.given && (w.given / (last.at.iter().sum::<f64>() / last.at.len() as f64 * 2700.0 * 896.0 * 1e-6) - 1.0).abs() < 1e-3);
    // How long until 50 K.
    let r = go(&s, &rest, Until::Reach(50.0)).unwrap();
    let want = -tau * (1.0f64 - 50.0 / air).ln();
    println!("50 K after {} s for {want}, {:?} s apart; {}", r.end, r.halved_end, r.lines()[0]);
    assert!((r.end / want - 1.0).abs() < 1e-3 && r.halved_end.unwrap() < 1e-3 * want && (r.seen.last().unwrap().coldest.value - 50.0).abs() < 0.01);
    let e = go(&s, &rest, Until::Reach(80.5)).unwrap_err();
    println!("{e}");
    assert!(matches!(e, FeaError::NeverReaches { .. }) && e.to_string().contains("the slowest settles at 80.00 K"));
}

#[test]
fn a_slab_cooled_on_both_faces() {
    let (st, m) = (s235(), extrude_sized(&rect(10.0, 10.0), 20.0, 2.5, None));
    let s = Study::new(&m, &st, T);
    let (k, l, bi, air) = (fig(&st, Field::Conductivity), 0.010, 1.0, -100.0);
    let (h, alpha) = (bi * k / l, k / (7850.0 * fig(&st, Field::SpecificHeat)));
    let heats = [0.0, 20.0].map(|z| Heat::Film { face: name_where(&m, move |x| x.z == z), h, air });
    let z = roots(bi, 30);
    assert!((z[0] - 0.8603).abs() < 1e-4);
    let mut worst = (0.0f64, 0.0);
    let w = go(&s, &heats, Until::Time(l * l / alpha)).unwrap();
    for t in &w.seen {
        let fo = t.when.unwrap() * alpha / (l * l);
        for (x, got) in m.nodes.iter().zip(&t.at) {
            let miss = (got - air * (1.0 - left(&z, fo, Some((x.z - 10.0) / 10.0)))).abs();
            if fo > 0.01 && miss > worst.0 {
                worst = (miss, fo);
            }
        }
    }
    let end = w.seen.last().unwrap();
    let middle = m.nodes.iter().position(|x| x.z == 10.0).unwrap();
    let one = air * (1.0 - left(&z[..1], 1.0, Some(0.0)));
    println!("the middle at Fo 1: {} for {one} by the first term; worst anywhere past Fo 0.01 {:.4} K at Fo {:.3}; halved {:.4} K, outside {:?}", end.at[middle], worst.0, worst.1, w.halved, w.outside);
    assert!((end.at[middle] - one).abs() < 0.01 && worst.0 < 0.25 && w.halved < 0.1);
    // How long until the middle, the slowest, has cooled past half of it: the first term turned round.
    let r = go(&s, &heats, Until::Reach(-50.0)).unwrap();
    let a = 4.0 * z[0].sin() / (2.0 * z[0] + (2.0 * z[0]).sin());
    let want = (a / 0.5).ln() / (z[0] * z[0]) * l * l / alpha;
    println!("half way after {} s for {want}: {}", r.end, r.lines()[0]);
    assert!((r.end / want - 1.0).abs() < 2e-3 && r.lines()[0].starts_with("every place has cooled past -50.00 K after "));
}

#[test]
fn watts_into_a_part_that_loses_none() {
    let (st, m) = (s235(), extrude_sized(&rect(10.0, 10.0), 20.0, 5.0, None));
    let s = Study::new(&m, &st, T);
    let heats = [Heat::Power { face: name_where(&m, |x| x.z == 0.0), watts: 30.0 }];
    assert!(matches!(fea_core::temperatures(&s, &heats, &mut |_| true), Err(FeaError::HeatLoose)), "it never settles");
    let w = go(&s, &heats, Until::Time(60.0)).unwrap();
    let c = 7850.0 * fig(&st, Field::SpecificHeat) * 2e-6;
    // Past its start the whole rises together, the far end behind the near one by P L / 2 k A.
    let end = w.seen.last().unwrap();
    println!("{} J in, {} kept; {} to {} K for {} on average", w.given, w.kept, end.coldest.value, end.hottest.value, 1800.0 / c);
    assert!((w.given - 1800.0).abs() < 1e-9 && (w.kept - 1800.0).abs() < 1e-6 && w.outside.is_none());
    assert!((end.hottest.value - end.coldest.value - 30.0 * 0.020 / (2.0 * 53.3 * 1e-4)).abs() < 0.01);
    assert!((end.coldest.value - (1800.0 / c - 30.0 * 0.020 / (6.0 * 53.3 * 1e-4))).abs() < 0.01);
    assert!(go(&s, &heats, Until::Reach(-5.0)).is_err(), "it warms, and never cools");
    for bad in [Until::Time(0.0), Until::Time(f64::NAN), Until::Reach(0.0)] {
        assert!(go(&s, &heats, bad).is_err());
    }
    let e = go(&Study::new(&m, &lib("steel-a36"), T), &heats, Until::Time(1.0)).unwrap_err();
    println!("{e}");
    assert!(e.to_string().contains("steel-a36 has no sourced"));
    assert!(matches!(warming(&s, &heats, Until::Time(1.0), &mut |_| false), Err(FeaError::Stopped { .. })));
    let mut small = s.clone();
    small.budget = 200_000;
    assert!(matches!(go(&small, &heats, Until::Time(1.0)), Err(FeaError::TooLarge { .. })));
}

/// Two slabs, a joint between them: nothing crosses at first, and in the end what crosses in the settled answer.
#[test]
fn two_bodies_warm_through_their_joint() {
    let g = steps(0.0, 10.0, 2);
    let p = pieces(vec![boxb([0.0; 3], [10.0, 10.0, 10.0]), boxb([0.0, 0.0, 10.0], [10.0, 10.0, 20.0])], [&g, &g, &steps(0.0, 20.0, 8)], |c| (c.z > 10.0) as usize, |x| x);
    let (st, al) = (lib("steel-s235"), lib("al-6061-t6"));
    let mut s = p.study(&[&st, &al]);
    s.contacts = vec![Contact { bodies: [0, 1], slides: true, mu: None, over: 0.0, crown: None, conductance: Some(3000.0) }];
    let on = |b: usize, z: f64| name_where(&p.mesh[b], move |x| x.z == z);
    let heats = [(0, Heat::Held { face: on(0, 0.0), at: 90.0 }), (1, Heat::Held { face: on(1, 20.0), at: 0.0 })];
    let settled = bonded::temperatures(&s, &heats, &mut |_| true).unwrap();
    let w = bonded::warming(&s, &heats, Until::Time(60.0), &mut |_| true).unwrap();
    let across = |k: usize| w.seen[k].joints[0].watts;
    println!("across: {} W, {} W, {} W at the end, {} W settled", across(0), across(20), across(39), settled.joints[0].watts);
    assert!(across(0) < 0.01 * across(39) && (across(39) / settled.joints[0].watts - 1.0).abs() < 1e-3);
    assert!(w.seen[39].side_by_side().len() == p.mesh.iter().map(|m| m.nodes.len()).sum::<usize>());
    let far = w.seen[39].at.iter().zip(&settled.at).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
    assert!(far < 0.1, "{far}");
}

/// A steel plate 10 thick, a quarter of it 25 x 25, its two faces cooled at once at a Biot number of 5 (free to shrink): the middle of the
/// face against E alpha (T mean − T) / (1 − nu) by the series, at every saved time, and the highest of them.
#[test]
fn a_quenched_plate_is_worst_on_the_way() {
    let st = s235();
    let (w, t) = (25.0, 5.0);
    let g = steps(0.0, w, 5);
    let p = pieces(vec![boxb([0.0; 3], [w, w, t])], [&g, &g, &[0.0, 1.25, 2.5, 3.5, 4.25, 5.0]], |_| 0, |x| x);
    let m: &VolMesh = &p.mesh[0];
    let mut s = Study::new(m, &st, T);
    let (k, l, bi, air) = (fig(&st, Field::Conductivity), 0.005, 5.0, -100.0);
    let alpha = k / (7850.0 * fig(&st, Field::SpecificHeat));
    let heats = [Heat::Film { face: name_where(m, |x| x.z == t), h: bi * k / l, air }];
    let x = go(&s, &heats, Until::Time(0.6 * l * l / alpha)).unwrap();
    s.supports = [(|x: Vec3| x.x == 0.0) as fn(Vec3) -> bool, |x| x.y == 0.0, |x| x.z == 0.0].map(|on| Support::Roller { face: name_where(m, on) }).into();
    let z = roots(bi, 40);
    let by = 210_000.0 * 12e-6 / 0.7 * 100.0;
    let corner = m.nodes.iter().position(|x| *x == Vec3::new(0.0, 0.0, t)).unwrap();
    let mut read = Vec::new();
    for i in (3..40).step_by(4) {
        let mut y = s.clone();
        y.heat = Some(x.seen[i].whole());
        let got = run(&y).unwrap().nodal_stress[corner][0];
        let fo = x.times()[i] * alpha / (l * l);
        let want = by * (left(&z, fo, None) - left(&z, fo, Some(1.0)));
        println!("Fo {fo:.4}: {got:.2} MPa for {want:.2}");
        read.push((fo, got, want));
    }
    let top = |f: fn(&(f64, f64, f64)) -> f64| read.iter().map(f).fold(0.0, f64::max);
    println!("highest {:.2} for {:.2}", top(|r| r.1), top(|r| r.2));
    assert!((top(|r| r.1) / top(|r| r.2) - 1.0).abs() < 0.02);
    assert!(read.last().unwrap().1 < 0.7 * top(|r| r.1), "less at the end than on the way");
    assert!(read.iter().filter(|r| r.0 > 0.02).all(|r| (r.1 - r.2).abs() < 0.03 * top(|r| r.2)));
}
