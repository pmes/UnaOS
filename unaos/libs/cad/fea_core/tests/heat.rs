// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-CONDUCTION (SR1736): steady heat, and the stress it makes, against closed forms.
//! * A SLAB, one face at T1, the other at T2: straight between them, k A (T1 - T2) / L watts; with a film to air the two
//!   resistances in series; with watts put in, P L / (k A) over the cold face.
//! * A TUBE held inside and out: Ti + (To - Ti) ln(r / a) / ln(b / a), 2 pi k L (Ti - To) / ln(b / a) watts; its thermal stress
//!   (Timoshenko and Goodier, Theory of Elasticity, recalled; checked here against the equilibrium d(r sr)/dr = st).
//! * A FREE BAR straight from 0 to dT across it bends to 1 / R = alpha dT / d and holds no stress.
//! * TWO METALS GLUED: the bond by the two resistances; one slab cut in two and glued is one slab.

mod bench;
mod bonded_common;
use bench::{extrude_sized, mesh, name_where, quarter_annulus, rect, s235, ti_fixture};
use bonded_common::{T, body, boxb, lib, pieces, steps};
use fea_core::contact::Contact;
use fea_core::{FeaError, Heat, Load, Road, Study, Support, Temperatures, VolMesh, bonded, run, temperatures};
use geom_core::Vec3;
use material_core::{Field, Material};

fn figure(m: &Material, f: Field) -> f64 {
    m.field(f).unwrap().value()
}

/// k in W/(mm K).
fn k_mm(m: &Material) -> f64 {
    figure(m, Field::Conductivity) * 1e-3
}

fn find(s: &Study, h: &[Heat]) -> Result<Temperatures, FeaError> {
    temperatures(s, h, &mut |_| true)
}

fn held(m: &VolMesh, at: f64, on: impl Fn(Vec3) -> bool) -> Heat {
    Heat::Held { face: name_where(m, on), at }
}

/// The farthest any node is from `want`.
fn miss(m: &VolMesh, t: &[f64], want: impl Fn(Vec3) -> f64) -> f64 {
    m.nodes.iter().zip(t).map(|(x, t)| (t - want(*x)).abs()).fold(0.0, f64::max)
}

#[test]
fn a_slab_is_straight_and_a_film_is_a_resistance_in_series() {
    let (mat, m) = (s235(), extrude_sized(&rect(10.0, 10.0), 20.0, 5.0, None));
    let s = Study::new(&m, &mat, T);
    let (k, a, l) = (k_mm(&mat), 100.0, 20.0);
    let t = find(&s, &[held(&m, 80.0, |x| x.z == 0.0), held(&m, 5.0, |x| x.z == 20.0)]).unwrap();
    let w = k * a * 75.0 / l;
    println!("slab: miss {:.1e} K, {:?} W for {w}, apart {:.1e} of {:.1e}", miss(&m, &t.at, |x| 80.0 - 75.0 * x.z / l), t.into, t.apart, t.allowed);
    assert!(miss(&m, &t.at, |x| 80.0 - 75.0 * x.z / l) < 1e-9);
    assert!((t.into[0] - w).abs() < 1e-9 && (t.into[1] + w).abs() < 1e-9 && (t.flows() - w).abs() < 1e-9);
    assert!((t.hottest.value, t.coldest.value) == (80.0, 5.0) && t.hottest.point.z == 0.0 && t.coldest.point.z == 20.0 && t.recalled);

    // h = 500 W/(m² K) to air 10 K up.
    let (h, air) = (500.0, 10.0);
    let film = Heat::Film { face: name_where(&m, |x| x.z == 20.0), h, air };
    let t = find(&s, &[held(&m, 80.0, |x| x.z == 0.0), film.clone()]).unwrap();
    let q = (80.0 - air) / (l / k + 1.0 / (h * 1e-6));
    println!("film: {:?} W for {}, its face {} for {}", t.into, q * a, t.coldest.value, air + q / (h * 1e-6));
    assert!(miss(&m, &t.at, |x| 80.0 - q / k * x.z) < 1e-9);
    assert!((t.into[0] - q * a).abs() < 1e-9 && (t.into[1] + q * a).abs() < 1e-9);

    // 12 W into the far face against a face kept at -4.
    let t = find(&s, &[Heat::Power { face: name_where(&m, |x| x.z == 20.0), watts: 12.0 }, held(&m, -4.0, |x| x.z == 0.0)]).unwrap();
    println!("power: hottest {} for {}, {:?} W", t.hottest.value, -4.0 + 12.0 * l / (k * a), t.into);
    assert!(miss(&m, &t.at, |x| -4.0 + 12.0 * x.z / (k * a)) < 1e-9 && (t.into[1] + 12.0).abs() < 1e-9);

    // Nothing flows in a part kept at one temperature: no nought over nought.
    let t = find(&s, &[held(&m, 80.0, |x| x.z == 0.0)]).unwrap();
    println!("one temperature: miss {:.1e}, {:.1e} W, apart {:.1e} of {:.1e}", miss(&m, &t.at, |_| 80.0), t.into[0], t.apart, t.allowed);
    assert!(miss(&m, &t.at, |_| 80.0) < 1e-10 && t.into[0].abs() < 1e-9);
}

/// Inside 100 K, outside 0, a 10, b 20: the temperature, the watts and the stress on finer and finer meshes.
#[test]
fn a_tube_answers_the_logarithm_and_its_stress_settles_as_the_mesh_gets_finer() {
    let mat = s235();
    let (a, b, len, ti) = (10.0f64, 20.0f64, 4.0, 100.0);
    let ln = (b / a).ln();
    let r = |x: Vec3| x.x.hypot(x.y);
    let want = |x: Vec3| ti * (1.0 - (r(x) / a).ln() / ln);
    let watts = 0.25 * 2.0 * std::f64::consts::PI * k_mm(&mat) * len * ti / ln;
    let (e, nu, al) = (figure(&mat, Field::Young), figure(&mat, Field::Poisson), figure(&mat, Field::Expansion));
    let c = al * e * ti / (2.0 * (1.0 - nu) * ln);
    let q = a * a / (b * b - a * a) * ln;
    let sr = |r: f64| c * (-(b / r).ln() - q * (1.0 - b * b / r / r));
    let st = |r: f64| c * (1.0 - (b / r).ln() - q * (1.0 + b * b / r / r));
    assert!(sr(a).abs() < 1e-9 && sr(b).abs() < 1e-9);
    let d = 1e-5;
    assert!((((15.0 + d) * sr(15.0 + d) - (15.0 - d) * sr(15.0 - d)) / (2.0 * d) - st(15.0)).abs() < 1e-4, "equilibrium");
    let (mut was, mut lost) = ([f64::INFINITY; 3], f64::INFINITY);
    for h in [4.0, 2.0, 1.0] {
        let m = mesh(&quarter_annulus(a, b), len, h);
        let mut s = Study::new(&m, &mat, T);
        let t = find(&s, &[held(&m, ti, |x| (r(x) - a).abs() < 1e-9), held(&m, 0.0, |x| (r(x) - b).abs() < 1e-9)]).unwrap();
        for on in [(|x: Vec3| x.x.abs() < 1e-9) as fn(Vec3) -> bool, |x| x.y == 0.0, |x| x.z == 0.0, |x| x.z == 4.0] {
            s.supports.push(Support::Roller { face: name_where(&m, on) });
        }
        s.heat = Some(t.whole());
        let z = run(&s).unwrap();
        let (mut worst, mut axial) = (0.0f64, 0.0f64);
        let (mut bore, mut outer) = ((0.0, 0), (0.0, 0));
        for (x, g) in m.nodes.iter().zip(&z.nodal_stress) {
            if x.y == 0.0 {
                worst = worst.max((g[1] - st(x.x)).abs()).max((g[0] - sr(x.x)).abs());
                axial = axial.max((g[2] - (nu * (sr(x.x) + st(x.x)) - e * al * want(*x))).abs());
                if (x.x - a).abs() < 1e-9 {
                    bore = (bore.0 + g[1], bore.1 + 1);
                }
                if (x.x - b).abs() < 1e-9 {
                    outer = (outer.0 + g[1], outer.1 + 1);
                }
            }
        }
        let now = [miss(&m, &t.at, want), (t.into[0] - watts).abs() / watts, worst];
        println!(
            "h {h}: {} nodes, {:?} {} its; {:.2e} K, watts {:.6} for {watts:.6} ({:.1e}), apart {:.1e} of {:.1e} W; hoop at the bore {:.3} for {:.3}, outside {:.3} for {:.3}; worst {worst:.3}, axial {axial:.3} MPa; estimate {:.4}",
            m.nodes.len(), t.road, t.iterations, now[0], t.into[0], now[1], t.apart, t.allowed, bore.0 / bore.1 as f64, st(a), outer.0 / outer.1 as f64, st(b), z.estimate.relative.expect("it is stressed")
        );
        assert!((0..3).all(|i| now[i] < was[i]), "{now:?} after {was:?}");
        // Losing heat to air outside: the metal's resistance and the film's in series, on a round face.
        let hb = 500.0 * 1e-6 * b;
        let f = find(&s, &[held(&m, ti, |x| (r(x) - a).abs() < 1e-9), Heat::Film { face: name_where(&m, |x| (r(x) - b).abs() < 1e-9), h: 500.0, air: 20.0 }]).unwrap();
        let per = (ti - 20.0) / (ln / k_mm(&mat) + 1.0 / hb);
        let w = 0.25 * 2.0 * std::f64::consts::PI * len * per;
        let outside = m.nodes.iter().zip(&f.at).filter(|x| (r(*x.0) - b).abs() < 1e-9).map(|x| (x.1 - 20.0 - per / hb).abs()).fold(0.0, f64::max);
        // What the stress leaves out shrinks with the square of the element, and it is what the sentence says.
        println!("  {}", t.stress_line(None));
        assert!(t.stress_line(Some([0.0, 0.0, 0.0, 9.0])).contains(" K off (up to 9.000 K on the coarser mesh"));
        assert!(t.straight < lost, "{} after {lost}", t.straight);
        lost = t.straight;
        println!("  film: watts {:.7} for {w:.7}, its face within {outside:.1e} K of {:.4}", f.into[0], 20.0 + per / hb);
        assert!((f.into[0] - w).abs() < 1e-4 * w && outside < 0.01);
        was = now;
    }
    assert!(was[0] < 0.02 && was[1] < 1e-4 && was[2] < 0.03 * st(b).abs().max(st(a).abs()), "{was:?}");
}

/// The sentences: every figure with its unit, where the conductivity comes from, what is not modelled.
#[test]
fn the_temperatures_are_said_in_words() {
    let (mat, m) = (s235(), extrude_sized(&rect(10.0, 10.0), 20.0, 5.0, None));
    let s = Study::new(&m, &mat, T);
    let of = |to: f64| find(&s, &[held(&m, 80.0, |x| x.z == 0.0), Heat::Film { face: name_where(&m, |x| x.z == 20.0), h: 500.0, air: to }]).unwrap();
    let names = ["h1".to_string(), "h2".to_string()];
    let t = of(10.0);
    let said = t.lines(&names, &[(mat.id.to_string(), &mat)]);
    println!("{said:#?}\n{}\n{}", t.stress_line(None), t.check_line([80.0, 68.0, 3.0, 0.0]));
    assert!(said[0].starts_with("hottest 80.00 K at (") && said[0].contains(", 0.000) mm, coldest 68.94 K at (") && said[0].ends_with("the temperature the part was made at"));
    assert!(said[1].starts_with("heat h1 puts 2.947 W into the part; heat h2 takes 2.947 W out of it; what goes in is what comes out, to 1e-12 W"));
    assert!(said[2].starts_with("steel-s235 conducts 53.3 W/(m K) (recalled, EN 1993-1-2"), "{}", said[2]);
    assert!(said[3].contains("not how long that takes"));
    assert!(t.stress_line(None).ends_with("here nothing is lost by that"));
    assert!(t.check_line([80.0, 68.0, 3.0, 0.0]).ends_with("apart from this by 0 K, 0.94 K and 0.053 W (1.80 %)"));
    assert!(t.check_line(t.values()).ends_with("apart from this by 0 K, 0 K and 0 W"));
    // Many: the five that carry most, and the rest together.
    let mut many = t.clone();
    many.into = vec![0.5, -4.0, 3.0, -0.25, 6.0, -5.0, -0.25];
    let ids: Vec<String> = (1..8).map(|i| format!("q{i}")).collect();
    let l = &many.lines(&ids, &[])[1];
    println!("{l}");
    assert!(l.starts_with("heat q5 puts 6.000 W into the part; heat q6 takes 5.000 W out of it; heat q2 ") && l.contains("; the other 2 heats put 0 W in and take 0.5000 W out; what goes in"));
    assert!(of(80.0).lines(&names, &[])[1].starts_with("heat h1 passes nothing; heat h2 passes nothing"));
}

/// A bar 10 deep and 100 long, 0 K on one long side and 80 on the other: an arc, and no stress.
#[test]
fn a_free_bar_bends_with_no_stress() {
    let (mat, m) = (s235(), extrude_sized(&rect(10.0, 10.0), 100.0, 5.0, None));
    let mut s = Study::new(&m, &mat, T);
    let t = find(&s, &[held(&m, 0.0, |x| x.x == 0.0), held(&m, 80.0, |x| x.x == 10.0)]).unwrap();
    s.heat = Some(t.whole());
    s.supports = vec![
        Support::Point { at: Vec3::ZERO, axes: [true, true, true] },
        Support::Point { at: Vec3::new(0.0, 0.0, 100.0), axes: [true, true, false] },
        Support::Point { at: Vec3::new(0.0, 10.0, 0.0), axes: [true, false, false] },
    ];
    let z = run(&s).unwrap();
    let peak = z.nodal_von_mises.iter().cloned().fold(0.0, f64::max);
    // The side at 0 K keeps its length and becomes an arc of 1 / R = alpha dT / d: its middle stands L^2 / 8 R off its ends.
    let mid = m.nodes.iter().position(|x| (*x - Vec3::new(0.0, 0.0, 50.0)).mag() < 1e-9).unwrap();
    let want = figure(&mat, Field::Expansion) * 80.0 / 10.0 * 100.0 * 100.0 / 8.0;
    println!("peak {peak:.1e} MPa; bent {} for {want}", z.displacement[mid].x);
    assert!(peak < 1e-6 && (z.displacement[mid].x.abs() - want).abs() < 1e-9 * want.max(1.0), "{peak} {:?}", z.displacement[mid]);
}

#[test]
fn heat_crosses_a_bond_by_both_metals() {
    let zs: Vec<f64> = steps(0.0, 15.0, 2).into_iter().chain(steps(15.0, 40.0, 3).into_iter().skip(1)).collect();
    let g = steps(0.0, 10.0, 2);
    let p = pieces(vec![boxb([0.0; 3], [10.0, 10.0, 15.0]), boxb([0.0, 0.0, 15.0], [10.0, 10.0, 40.0])], [&g, &g, &zs], |c| (c.z > 15.0) as usize, |x| x);
    let (st, al) = (lib("steel-s235"), lib("al-6061-t6"));
    let hot = (0, held(&p.mesh[0], 90.0, |x| x.z == 0.0));
    let cold = (1, held(&p.mesh[1], 0.0, |x| x.z == 40.0));
    let mut s = p.study(&[&st, &al]);
    let t = bonded::temperatures(&s, &[hot.clone(), cold.clone()], &mut |_| true).unwrap();
    let q = 90.0 / (15.0 / k_mm(&st) + 25.0 / k_mm(&al));
    let (i, _) = p.shared(0, 1)[0];
    let bond = t.at[p.nodes[0][i] as usize];
    println!("bond {bond} for {}, {:?} W for {}", 90.0 - q * 15.0 / k_mm(&st), t.into, q * 100.0);
    assert!((bond - (90.0 - q * 15.0 / k_mm(&st))).abs() < 1e-9 && (t.into[0] - q * 100.0).abs() < 1e-9);
    // Each body's stress from its own share of it: the top free, no stress across the bar's length far from the ends.
    s.heat = Some(&t);
    s.supports = vec![(0, Support::Roller { face: name_where(&p.mesh[0], |x| x.z == 0.0) }), (1, Support::Roller { face: name_where(&p.mesh[1], |x| x.z == 40.0) })];
    for b in 0..2 {
        for on in [(|x: Vec3| x.x == 0.0) as fn(Vec3) -> bool, |x| x.x == 10.0, |x| x.y == 0.0, |x| x.y == 10.0] {
            s.supports.push((b, Support::Roller { face: name_where(&p.mesh[b], on) }));
        }
    }
    // Held on every side: eps_zz = sigma_zz / M + (1 + nu) / (1 - nu) alpha T, sigma_zz one along the bar, the ends held.
    let r = bonded::run(&s).unwrap();
    let m = |x: &Material| {
        let (e, nu) = (figure(x, Field::Young), figure(x, Field::Poisson));
        (e * (1.0 - nu) / ((1.0 + nu) * (1.0 - 2.0 * nu)), (1.0 + nu) / (1.0 - nu) * figure(x, Field::Expansion))
    };
    let tb = 90.0 - q * 15.0 / k_mm(&st);
    let grown = m(&st).1 * 15.0 * (90.0 + tb) / 2.0 + m(&al).1 * 25.0 * tb / 2.0;
    let sz = -grown / (15.0 / m(&st).0 + 25.0 / m(&al).0);
    let worst = r.bodies.iter().flat_map(|b| &b.result.nodal_stress).map(|g| (g[2] - sz).abs()).fold(0.0, f64::max);
    println!("along the bar {sz} MPa, worst miss {worst:.1e}");
    assert!(worst < 1e-6 * sz.abs());
    // One slab cut in two and glued is one slab.
    let two = bonded::temperatures(&p.study(&[&st, &st]), &[hot, cold], &mut |_| true).unwrap();
    let away = (0..2).flat_map(|b| p.nodes[b].iter().zip(&p.mesh[b].nodes)).map(|(&g, x)| (two.at[g as usize] - 90.0 * (1.0 - x.z / 40.0)).abs()).fold(0.0, f64::max);
    assert!(away < 1e-9, "{away}");
}

#[test]
fn what_heat_refuses() {
    let (mat, m) = (s235(), extrude_sized(&rect(10.0, 10.0), 20.0, 5.0, None));
    let s = Study::new(&m, &mat, T);
    let on = |z: f64| name_where(&m, move |x| x.z == z);
    let hot = Heat::Held { face: on(0.0), at: 80.0 };
    let side = Heat::Held { face: name_where(&m, |x| x.x == 0.0), at: 10.0 };
    let power = |z: f64| Heat::Power { face: on(z), watts: 5.0 };
    let said = |s: &Study, h: &[Heat]| {
        let e = format!("{}", find(s, h).unwrap_err());
        println!("{e}");
        e
    };
    assert!(said(&s, &[power(0.0)]).starts_with("HeatLoose: nothing says how hot"));
    assert!(said(&s, &[hot.clone(), side]).starts_with("HeatConflict: heat 1 and heat 0"));
    assert!(said(&s, &[power(0.0), hot.clone()]).starts_with("HeatOnHeld: heat 1 and heat 0"));
    assert!(said(&s, &[Heat::Film { face: on(0.0), h: 0.0, air: 0.0 }]).starts_with("HeatFilm: heat 0"));
    assert!(said(&s, &[Heat::Held { face: on(0.0), at: f64::NAN }]).starts_with("NonFinite: heat 0"));
    let a36 = lib("steel-a36");
    assert_eq!(said(&Study::new(&m, &a36, T), std::slice::from_ref(&hot)), "MaterialField: steel-a36 has no sourced conductivity");
    assert!(said(&Study::new(&m, &ti_fixture(), T), std::slice::from_ref(&hot)).starts_with("HeatPrinted:"));
    // Two that keep one temperature where they meet are no conflict.
    assert!(find(&s, &[hot.clone(), Heat::Held { face: name_where(&m, |x| x.x == 0.0), at: 80.0 }]).is_ok());
    // A stop.
    assert!(matches!(temperatures(&s, &[hot.clone()], &mut |_| false), Err(FeaError::Stopped { stage: fea_core::Stage::Heating })));
    // The study's own refusals.
    let t = find(&s, &[hot.clone(), power(20.0)]).unwrap();
    let mut w = Study::new(&m, &mat, T);
    w.supports = vec![Support::Fixed { face: on(0.0) }];
    w.heat = Some(t.whole());
    assert!(matches!(fea_core::run_modal_watched(&w, 1, &mut |_| true), Err(FeaError::TemperatureInKind { .. })));
    assert!(matches!(fea_core::run_buckling_watched(&w, 1, &mut |_| true), Err(FeaError::TemperatureInKind { .. })));
    w.loads = vec![Load::Temperature { delta: 5.0 }];
    assert!(matches!(run(&w), Err(FeaError::HeatAndTemperature)));
    let zero = [held(&m, 0.0, |x| x.z == 0.0)];
    let cold = find(&s, &zero).unwrap();
    (w.loads, w.heat) = (vec![], Some(cold.whole()));
    assert!(matches!(run(&w), Err(FeaError::NoLoad)), "nothing warms it");
    // A room too small for it.
    let mut small = s.clone();
    small.budget = 50_000;
    assert!(matches!(find(&small, &[hot]), Err(FeaError::TooLarge { .. })));
}

/// THE BALANCE IS A REFUSAL: an iteration stopped early leaves heat nowhere, and no temperature is given.
#[test]
fn heat_that_does_not_add_up_is_no_answer() {
    let mat = s235();
    let m = mesh(&quarter_annulus(10.0, 20.0), 4.0, 2.0);
    let r = |x: Vec3| x.x.hypot(x.y);
    let heats = [held(&m, 100.0, |x| (r(x) - 10.0).abs() < 1e-9), Heat::Film { face: name_where(&m, |x| (r(x) - 20.0).abs() < 1e-9), h: 50.0, air: 0.0 }];
    let mut s = Study::new(&m, &mat, T);
    let direct = find(&s, &heats).unwrap();
    s.road = Road::Pcg;
    let t = find(&s, &heats).unwrap();
    let apart = t.at.iter().zip(&direct.at).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
    println!("{:?} against {:?} in {} steps: {apart:.1e} K; {:.1e} of {:.1e} W", direct.road, t.road, t.iterations, t.apart, t.allowed);
    assert!(direct.road == Road::Envelope && t.road == Road::Pcg && apart < 1e-6);
    s.pcg_rel_tol = 1e-3;
    let e = find(&s, &heats).unwrap_err();
    println!("{e}");
    assert!(matches!(e, FeaError::HeatUnbalanced { .. }) && format!("{e}").ends_with("no temperature is given"));
}

/// HEAT-REST (SR1797): air on every face no other heat names is the same faces each by its own statement, to the last bit; a face of no
/// watts is named, so it is left out; what is counted twice, or finds nothing, is refused.
#[test]
fn air_on_the_rest_is_air_on_each_of_them() {
    let (mat, m) = (s235(), extrude_sized(&rect(10.0, 10.0), 20.0, 5.0, None));
    let s = Study::new(&m, &mat, T);
    let on = |f: fn(Vec3) -> bool| name_where(&m, f);
    let rest = Heat::Rest { h: 40.0, air: 5.0, every: true };
    let given = [Heat::Power { face: on(|x| x.z == 0.0), watts: 12.0 }, Heat::Power { face: on(|x| x.z == 20.0), watts: 0.0 }];
    // The boundary's faces in the order the body numbers them.
    let mut left: Vec<fea_core::Id> = m.boundary.iter().map(|t| t.face).collect();
    left.sort();
    left.dedup();
    let named: Vec<Heat> = left
        .iter()
        .map(|&f| m.boundary.iter().find(|t| t.face == f).unwrap())
        .filter(|t| [0.0, 20.0].iter().all(|&z| t.nodes.iter().any(|&n| m.nodes[n as usize].z != z)))
        .map(|t| Heat::Film { face: m.body.face_ref(m.body.faces.iter().position(|f| f.id == t.face).unwrap() as u32).unwrap(), h: 40.0, air: 5.0 })
        .collect();
    assert_eq!(named.len(), 4);
    let (each, one) = (find(&s, &[&given[..], &named[..]].concat()).unwrap(), find(&s, &[&given[..], std::slice::from_ref(&rest)].concat()).unwrap());
    assert!(each.at.iter().zip(&one.at).all(|(a, b)| a.to_bits() == b.to_bits()));
    println!("{:?} W by {:?} faces", one.into, one.faces);
    assert!(one.faces == [1, 1, 4] && (one.into[2] + 12.0).abs() < 1e-9);
    let refused = |h: &[Heat]| {
        let e = find(&s, h).unwrap_err();
        println!("{e}");
        e
    };
    assert!(matches!(refused(&[rest.clone(), rest.clone()]), FeaError::HeatTwice { heat: 1, other: 0 }));
    assert!(matches!(refused(&[named[0].clone(), given[0].clone(), named[0].clone()]), FeaError::HeatTwice { heat: 2, other: 0 }));
    assert!(matches!(refused(&[&given[..], &named[..], std::slice::from_ref(&rest)].concat()), FeaError::HeatRestNone { heat: 6 }));
    // A face that is given watts and cooled as well is neither.
    assert!(find(&s, &[named[0].clone(), Heat::Power { face: named[0].face().unwrap().clone(), watts: 3.0 }]).is_ok());
}

/// HEAT-JOINT (SR1798): two slabs that touch: three resistances in a row, and the jump q / h between their faces.
#[test]
fn heat_crosses_a_joint_by_its_conductance() {
    let zs: Vec<f64> = steps(0.0, 15.0, 2).into_iter().chain(steps(15.0, 40.0, 3).into_iter().skip(1)).collect();
    let g = steps(0.0, 10.0, 2);
    let p = pieces(vec![boxb([0.0; 3], [10.0, 10.0, 15.0]), boxb([0.0, 0.0, 15.0], [10.0, 10.0, 40.0])], [&g, &g, &zs], |c| (c.z > 15.0) as usize, |x| x);
    let (st, al) = (lib("steel-s235"), lib("al-6061-t6"));
    let hot = (0, held(&p.mesh[0], 90.0, |x| x.z == 0.0));
    let cold = (1, held(&p.mesh[1], 0.0, |x| x.z == 40.0));
    let at = |conductance: Option<f64>, heats: &[(usize, Heat)]| {
        let mut s = p.study(&[&st, &al]);
        s.contacts = vec![Contact { bodies: [0, 1], slides: true, mu: None, over: 0.0, crown: None, conductance }];
        bonded::temperatures(&s, heats, &mut |_| true)
    };
    let both = [hot.clone(), cold.clone()];
    for h in [500.0, 5000.0] {
        let t = at(Some(h), &both).unwrap();
        let q = 90.0 / (15.0 / k_mm(&st) + 1.0 / (h * 1e-6) + 25.0 / k_mm(&al));
        let j = &t.joints[0];
        println!("{}; by hand {} W, {} K", j.words("c1", &["low".into(), "high".into()]), q * 100.0, q / (h * 1e-6));
        assert!((t.into[0] - q * 100.0).abs() < 1e-9 && (j.watts - q * 100.0).abs() < 1e-9 && (j.drop - q / (h * 1e-6)).abs() < 1e-9);
        assert!((t.into[0] + t.into[1]).abs() < 1e-9);
    }
    // So much that it is no joint: the glued answer.
    let glued = bonded::temperatures(&p.study(&[&st, &al]), &both, &mut |_| true).unwrap();
    let near = at(Some(1e9), &both).unwrap();
    println!("glued {} W, 1e9 W/(m2 K) {} W", glued.into[0], near.into[0]);
    assert!((near.into[0] / glued.into[0] - 1.0).abs() < 3e-6 && glued.joints.is_empty());
    // None said: none crosses, each body at its own temperature, and a body with no heat of its own is refused.
    let t = at(None, &both).unwrap();
    println!("{}", t.joints[0].words("c1", &["low".into(), "high".into()]));
    assert!(t.into.iter().all(|w| w.abs() < 1e-9) && (t.joints[0].drop - 90.0).abs() < 1e-9 && t.joints[0].watts == 0.0);
    let e = at(None, std::slice::from_ref(&hot)).unwrap_err();
    println!("{e}");
    assert!(matches!(e, FeaError::HeatLooseBody { body: 1 }) && e.to_string().contains("it only touches the others"));
    assert!((at(Some(5.0), &[hot.clone()]).unwrap().coldest.value - 90.0).abs() < 1e-9);
    assert!(at(Some(-1.0), &both).is_err());
    // Round: a ring in a ring, ln (c / a) / k1 + 1 / (h c) + ln (b / c) / k2.
    let q = std::f64::consts::FRAC_PI_2;
    let rs: Vec<f64> = steps(10.0, 15.0, 6).into_iter().chain(steps(15.0, 20.0, 6).into_iter().skip(1)).collect();
    let r = pieces(vec![body(&quarter_annulus(10.0, 15.0), 0.0, 3.0), body(&quarter_annulus(15.0, 20.0), 0.0, 3.0)], [&rs, &steps(0.0, q, 6), &steps(0.0, 3.0, 1)], |x| (x.x > 15.0) as usize, |x| {
        let (c, s) = if x.y == 0.0 { (1.0, 0.0) } else if x.y == q { (0.0, 1.0) } else { (x.y.cos(), x.y.sin()) };
        Vec3::new(x.x * c, x.x * s, x.z)
    });
    let mut s = r.study(&[&st, &al]);
    s.contacts = vec![Contact { bodies: [0, 1], slides: true, mu: None, over: 0.01, crown: None, conductance: Some(2000.0) }];
    let on = |b: usize, at: f64| Heat::Held { face: name_where(&r.mesh[b], move |x| (x.x.hypot(x.y) - if b == 0 { 10.0 } else { 20.0 }).abs() < 1e-9), at };
    let t = bonded::temperatures(&s, &[(0, on(0, 100.0)), (1, on(1, 0.0))], &mut |_| true).unwrap();
    let want = q * 3.0 * 100.0 / ((1.5f64).ln() / k_mm(&st) + 1.0 / (2000e-6 * 15.0) + (4.0f64 / 3.0).ln() / k_mm(&al));
    println!("rings: {} W for {want}", t.into[0]);
    assert!((t.into[0] / want - 1.0).abs() < 1e-3);
    // The stress reads them body by body: the contact's own numbering.
    s.heat = Some(&t);
    for b in 0..2 {
        for f in [(|x: Vec3| x.x == 0.0) as fn(Vec3) -> bool, |x| x.y == 0.0, |x| x.z == 0.0, |x| x.z == 3.0] {
            s.supports.push((b, Support::Roller { face: name_where(&r.mesh[b], f) }));
        }
    }
    let warm = bonded::run(&s).unwrap().contacts[0].mean();
    s.heat = None;
    let made = bonded::run(&s).unwrap().contacts[0].mean();
    println!("pressed with {warm:.2} MPa warm from inside, {made:.2} as made");
    assert!(warm > 1.5 * made);
}
