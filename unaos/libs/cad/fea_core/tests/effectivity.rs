// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGFEAESTIMATE (LEDGER SR1335): the effectivity θ = η / ‖e‖ of the Zienkiewicz-Zhu estimate where the exact answer
//! is known, ‖e‖² = Σ_e ∫ (σ_exact − σ_h) : S : (σ_exact − σ_h) dV by the estimator's own quadrature (`energy_error`).
//!
//! * The Lamé cylinder (SR1333's benchmark (d): quarter annulus r_i 10, r_o 20, extruded 10, symmetry rollers on x = 0,
//!   y = 0, z = 0, p = 100 MPa inside, open ends; Timoshenko & Goodier, Theory of Elasticity, 3rd ed. §33): a closed form
//!   that is NOT in the element space (1/r²), h 10 / 5 / 2.5. Literature (Zienkiewicz & Zhu, IJNME 33 (1992) 1365-1382;
//!   Ainsworth & Oden 2000 ch. 4): θ tends to 1 for a superconvergent recovery. Also: the recovered field against today's
//!   average at the four Lamé sample points (the decision table: it stands BESIDE), and Richardson on the inner hoop mean
//!   and on the three reported quantities.
//! * The bar hung by a traction equal to its weight (the closed form's own boundary conditions, T&G §97, 3-2-1 point
//!   supports; runnable since FEA-BALANCE-SELFEQ): sigma_zz = rho g z is IN the T10 stress space, so η and ‖e‖ are both
//!   rounding residues and θ is their ratio, printed and pinned as such — it is not evidence of the estimate's quality.
//! * SR1333's hanging bar held on a ROLLER top: the closed form's top face bulges by nu rho g r² / (2E), the roller holds it
//!   flat, so the error against rho g z contains that model difference (it sits in the top element layer and does not
//!   shrink); the estimate rightly does not see it, so θ against the closed form falls. Printed beside θ against the
//!   finest mesh.
//!
//! The pinned θ band is therefore evidence from ONE case with a non-polynomial exact field (Lamé), the traction-hung bar
//! confirming only that a field in the element space estimates to rounding.

mod bench;

use bench::{G, T, face_nodes, iso_fixture, mean, mesh, name_where, quarter_annulus, rect, s235, timed};
use fea_core::{Extrapolated, Level, Load, Order, Study, StudyResult, Support, UNCONVERGED, VolMesh, energy_error, extrapolate, richardson};
use geom_core::Vec3;

const RI: f64 = 10.0;
const RO: f64 = 20.0;
const P: f64 = 100.0;

fn hoop(s: &[f64; 6], x: Vec3) -> f64 {
    let r2 = x.x * x.x + x.y * x.y;
    (s[0] * x.y * x.y - 2.0 * s[5] * x.x * x.y + s[1] * x.x * x.x) / r2
}
fn radial(s: &[f64; 6], x: Vec3) -> f64 {
    let r2 = x.x * x.x + x.y * x.y;
    (s[0] * x.x * x.x + 2.0 * s[5] * x.x * x.y + s[1] * x.y * x.y) / r2
}
fn lame_exact(x: Vec3) -> [f64; 6] {
    let k = P * RI * RI / (RO * RO - RI * RI);
    let r = (x.x * x.x + x.y * x.y).sqrt();
    let (c, s) = (x.x / r, x.y / r);
    let (a, b) = (k * (1.0 - RO * RO / (r * r)), k * (1.0 + RO * RO / (r * r)));
    [a * c * c + b * s * s, a * s * s + b * c * c, 0.0, 0.0, 0.0, (a - b) * s * c]
}
fn lame_study<'a>(m: &'a VolMesh, mat: &'a material_core::Material) -> Study<'a> {
    let mut s = Study::new(m, mat, T);
    s.supports = vec![
        Support::Roller { face: name_where(m, |x| x.x.abs() <= 1e-9) },
        Support::Roller { face: name_where(m, |x| x.y.abs() <= 1e-9) },
        Support::Roller { face: name_where(m, |x| x.z.abs() <= 1e-9) },
    ];
    s.loads = vec![Load::Pressure { face: name_where(m, |x| ((x.x * x.x + x.y * x.y).sqrt() - RI).abs() <= 1e-9), p: P }];
    s
}
fn true_error(s: &Study, r: &StudyResult, f: &dyn Fn(Vec3) -> [f64; 6]) -> (f64, Vec<f64>) {
    let per = energy_error(s, r, f).unwrap();
    (per.iter().sum::<f64>().sqrt(), per)
}

#[test]
fn lame_effectivity_rates_recovery_and_richardson() {
    let mat = iso_fixture();
    let p = quarter_annulus(RI, RO);
    let k = P * RI * RI / (RO * RO - RI * RI);
    let st = |r: f64| k * (1.0 + RO * RO / (r * r));
    let vm_exact = fea_core::von_mises(&lame_exact(Vec3::new(RI, 0.0, 0.0)));
    let fos_exact = 235.0 / vm_exact;
    let meshes: Vec<VolMesh> = [10.0, 5.0, 2.5].iter().map(|&h| mesh(&p, 10.0, h)).collect();
    let studies: Vec<Study> = meshes.iter().map(|m| lame_study(m, &mat)).collect();
    let results: Vec<StudyResult> = studies.iter().enumerate().map(|(i, s)| timed(&format!("lame h {}", [10.0, 5.0, 2.5][i]), s).0).collect();
    println!("Lame effectivity: | h | size | eta | true | theta | relative (estimate) | relative (true) | patches |");
    let mut thetas = Vec::new();
    let mut etas = Vec::new();
    let mut trues = Vec::new();
    for (i, (s, r)) in studies.iter().zip(&results).enumerate() {
        let (tr, _) = true_error(s, r, &lame_exact);
        let e = &r.estimate;
        let theta = e.eta / tr;
        println!(
            "| {} | {:.4} | {:.6e} | {:.6e} | {:.4} | {:.4e} | {:.4e} | {:?} |",
            [10.0, 5.0, 2.5][i], r.size, e.eta, tr, theta, e.relative.unwrap(), tr / (e.energy_norm * e.energy_norm + tr * tr).sqrt(), e.patches
        );
        thetas.push(theta);
        etas.push(e.eta);
        trues.push(tr);
    }
    let rate = |a: f64, b: f64, ha: f64, hb: f64| (a / b).ln() / (ha / hb).ln();
    let (re1, re2) = (rate(etas[0], etas[1], 10.0, 5.0), rate(etas[1], etas[2], 5.0, 2.5));
    let (rt1, rt2) = (rate(trues[0], trues[1], 10.0, 5.0), rate(trues[1], trues[2], 5.0, 2.5));
    println!("rates (in h): eta {:.4}, {:.4}; true {:.4}, {:.4}", re1, re2, rt1, rt2);
    for (j, t) in thetas.iter().enumerate() {
        assert!((t - PIN_THETA[j]).abs() <= 1e-3, "theta level {}: {} vs {}", j, t, PIN_THETA[j]);
        assert!(*t >= PIN_BAND.0 && *t <= PIN_BAND.1, "theta {} outside the measured band {:?}", t, PIN_BAND);
    }
    assert!(etas[2] < etas[1] && etas[1] < etas[0], "the estimate falls under refinement");
    for (got, pin) in [re1, re2, rt1, rt2].iter().zip(PIN_RATES) {
        assert!((got - pin).abs() <= 1e-3, "rate {} vs {}", got, pin);
    }

    // The recovered field beside the average at the SR1333 sample points (relative errors; sigma_r in MPa).
    println!("recovery at the Lame sample points: | h | field | hoop r_i | hoop r_o | sigma_r r_i | sigma_r r_o |");
    let mut rows = Vec::new();
    for (i, (m, r)) in meshes.iter().zip(&results).enumerate() {
        let on_r = |rr: f64| name_where(m, |x| ((x.x * x.x + x.y * x.y).sqrt() - rr).abs() <= 1e-9);
        let (ni, no) = (face_nodes(m, &on_r(RI), Order::T10), face_nodes(m, &on_r(RO), Order::T10));
        for (label, f) in [("average", &r.nodal_stress), ("recovered", &r.estimate.recovered)] {
            let v = [
                mean(&ni, |k| hoop(&f[k], m.nodes[k])) / st(RI) - 1.0,
                mean(&no, |k| hoop(&f[k], m.nodes[k])) / st(RO) - 1.0,
                mean(&ni, |k| radial(&f[k], m.nodes[k])),
                mean(&no, |k| radial(&f[k], m.nodes[k])),
            ];
            println!("| {} | {} | {:+.4} % | {:+.4} % | {:.3} | {:.3} |", [10.0, 5.0, 2.5][i], label, 100.0 * v[0], 100.0 * v[1], v[2], v[3]);
            rows.push(v);
        }
        println!("  peaks h {}: reported {:.4} at {:?}, recovered {:.4} at {:?}, gap {:+.4} %", [10.0, 5.0, 2.5][i], r.worst.von_mises, r.worst.point, r.estimate.recovered_worst.von_mises, r.estimate.recovered_worst.point, 100.0 * r.estimate.peak_gap);
    }
    for (row, pin) in rows.iter().zip(PIN_RECOVERY.iter()) {
        for j in 0..4 {
            let tol = if j < 2 { 5e-5 } else { 2e-3 };
            assert!((row[j] - pin[j]).abs() <= tol, "recovery row {:?} vs {:?}", row, pin);
        }
    }
    // The decision table: the recovered field is NOT no worse everywhere (hoop r_i at h 10, hoop r_o at h 2.5).
    assert!(rows[1][0].abs() > rows[0][0].abs(), "h 10 hoop r_i: recovered worse than the average");
    assert!(rows[5][1].abs() > rows[4][1].abs(), "h 2.5 hoop r_o: recovered worse than the average");

    // Richardson on the inner hoop mean (a scalar the closed form gives) and on the reported quantities.
    let q: Vec<f64> = rows.iter().step_by(2).map(|v| (1.0 + v[0]) * st(RI)).collect();
    let h: Vec<f64> = results.iter().map(|r| r.size).collect();
    let two = extrapolate((q[2], h[2]), (q[1], h[1]), None, 2.0);
    let three = extrapolate((q[2], h[2]), (q[1], h[1]), Some((q[0], h[0])), 2.0);
    for (label, x) in [("two levels", two), ("three levels", three)] {
        let Extrapolated::Bound { error, p, observed, extrapolated, .. } = x else { panic!("bound") };
        let truth = (q[2] - st(RI)).abs();
        println!("Richardson inner hoop, {}: e {:.4} MPa, p {:.4} (observed {}), extrapolated {:.4}, true error {:.4}, true / e {:.4}", label, error, p, observed, extrapolated, truth, truth / error);
        let pin = if observed { PIN_HOOP_FACTOR.1 } else { PIN_HOOP_FACTOR.0 };
        assert!((truth / error - pin).abs() <= 1e-3, "{}: factor {} vs {}", label, truth / error, pin);
    }
    let lv = |i: usize| Level { study: &studies[i], result: &results[i] };
    let rich = richardson(lv(2), lv(1), Some(lv(0)), UNCONVERGED).unwrap();
    println!("Richardson Lame (h 2.5, 5, 10): ratio {:.4} / {:?}", rich.ratio, rich.ratio_third);
    for (label, x, exact) in [("peak von Mises", rich.peak_von_mises, vm_exact), ("factor of safety", rich.min_safety, fos_exact)] {
        let Extrapolated::Bound { fine, error, relative, p, observed, .. } = x else { panic!("{}: {:?}", label, x) };
        let truth = (fine - exact).abs();
        println!("  {}: {:.5} +/- {:.5} ({:.3} %), p {:.4} observed {}, closed form {:.5}, true / e {:.4}", label, fine, error, 100.0 * relative, p, observed, exact, truth / error);
        assert!(truth <= error * PIN_PEAK_FACTOR, "{}: true error inside e x {}", label, PIN_PEAK_FACTOR);
    }
    println!("  peak displacement: {:?}; unconverged {}", rich.peak_displacement, rich.unconverged);
    assert!(!rich.unconverged, "the T10 Lame factor of safety is converged at 10 %");
}

#[test]
fn hanging_bars_on_their_own_and_on_a_roller_top() {
    let mat = s235();
    let rho = mat.density().unwrap().value;
    let l = 100.0;
    let exact = |x: Vec3| [0.0, 0.0, rho * G * x.z, 0.0, 0.0, 0.0];
    let weight = rho * G * 100.0 * l;
    let p = rect(10.0, 10.0);
    println!("traction-hung (exact boundary conditions): | h | eta / |u|_E | true / |u|_E | theta (a ratio of rounding residues) |");
    for h in [10.0, 5.0] {
        let m = mesh(&p, l, h);
        let top = name_where(&m, |x| x.z == l);
        let mut s = Study::new(&m, &mat, T);
        s.supports = vec![
            Support::Point { at: Vec3::new(0.0, 0.0, l), axes: [true, true, true] },
            Support::Point { at: Vec3::new(10.0, 0.0, l), axes: [false, true, true] },
            Support::Point { at: Vec3::new(0.0, 10.0, l), axes: [false, false, true] },
        ];
        s.loads = vec![Load::Gravity { g: Vec3::new(0.0, 0.0, -G) }, Load::Force { face: top.clone(), total: Vec3::new(0.0, 0.0, weight) }];
        let (r, _) = timed(&format!("traction-hung h {}", h), &s);
        let (tr, _) = true_error(&s, &r, &exact);
        let e = &r.estimate;
        println!("| {} | {:.2e} | {:.2e} | {:.3} |", h, e.eta / e.energy_norm, tr / e.energy_norm, e.eta / tr);
        assert!(e.eta / e.energy_norm <= PIN_EXACT && tr / e.energy_norm <= PIN_EXACT, "both at rounding");
    }
    println!("roller top (SR1333's set-up): | h | eta | true vs rho g z | theta vs closed form | theta vs the finest | largest true-error element centroid z |");
    let mut rows = Vec::new();
    for h in [10.0, 5.0, 10.0 / 3.0] {
        let m = mesh(&p, l, h);
        let top = name_where(&m, |x| x.z == l);
        let mut s = Study::new(&m, &mat, T);
        s.supports = vec![
            Support::Point { at: Vec3::new(0.0, 0.0, l), axes: [true, true, false] },
            Support::Point { at: Vec3::new(10.0, 0.0, l), axes: [false, true, false] },
            Support::Roller { face: top.clone() },
        ];
        s.loads = vec![Load::Gravity { g: Vec3::new(0.0, 0.0, -G) }];
        let (r, _) = timed(&format!("hanging h {:.3}", h), &s);
        let (tr, per) = true_error(&s, &r, &exact);
        let big = (0..per.len()).fold(0usize, |b, e| if per[e] > per[b] { e } else { b });
        let zc = m.element(big)[..4].iter().map(|x| x.z).sum::<f64>() / 4.0;
        rows.push((h, r.estimate.eta, tr, 2.0 * r.energy, zc));
    }
    let uref = rows[2].3;
    let mut out = Vec::new();
    for &(h, eta, tr, u2, zc) in &rows {
        let reference = (uref - u2).max(0.0).sqrt();
        let tref = if reference > 0.0 { eta / reference } else { f64::NAN };
        println!("| {:.3} | {:.4e} | {:.4e} | {:.4} | {:.4} | {:.2} |", h, eta, tr, eta / tr, tref, zc);
        assert!(zc >= l - h, "the true error against the closed form sits in the top element layer (z {} at h {})", zc, h);
        out.push(eta / tr);
    }
    for (j, t) in out.iter().enumerate() {
        assert!((t - PIN_ROLLER_THETA[j]).abs() <= 1e-3, "roller-top theta {} vs {}", t, PIN_ROLLER_THETA[j]);
    }
    assert!(out[2] < out[1] && out[1] < out[0], "against a closed form the set-up does not meet, theta falls");
}

/// Lamé theta per level (printed above), pinned +/- 1e-3; the band is [min, max] of the three, the estimate's measured
/// effectivity on the one case with a non-polynomial exact field.
const PIN_THETA: [f64; 3] = [1.0321, 1.0195, 0.9807];
const PIN_BAND: (f64, f64) = (0.9807 - 1e-3, 1.0321 + 1e-3);
/// The rates of eta and of the true error in h (10 -> 5, 5 -> 2.5), pinned +/- 1e-3.
const PIN_RATES: [f64; 4] = [1.667, 1.732, 1.649, 1.676];
/// (hoop r_i, hoop r_o) relative and (sigma_r r_i, sigma_r r_o) MPa, average then recovered, per level.
const PIN_RECOVERY: [[f64; 4]; 6] = [
    [-0.046047, -0.016754, -103.291, -0.204],
    [-0.089653, -0.014031, -110.000, -0.199],
    [-0.010912, -0.003705, -98.913, 0.325],
    [-0.010452, 0.003595, -98.285, 0.171],
    [-0.004374, -0.000528, -99.299, 0.051],
    [-0.000533, 0.000785, -99.624, 0.050],
];
/// Richardson on the inner hoop mean: true error / e with the theoretical p (two levels) and the observed p (three).
const PIN_HOOP_FACTOR: (f64, f64) = (2.0756, 4.0364);
/// The true error of the peak von Mises and of the factor of safety lies inside e x this: measured true / e 0.842 and
/// 0.804 with the observed p (1.450, 1.394) from h 2.5 / 5 / 10.
const PIN_PEAK_FACTOR: f64 = 1.0;
/// The traction-hung bar: eta and the true error against |u|_E, both rounding.
const PIN_EXACT: f64 = 1e-12;
/// SR1333's roller-top bar: theta against the closed form per level.
const PIN_ROLLER_THETA: [f64; 3] = [0.8021, 0.4297, 0.2483];
