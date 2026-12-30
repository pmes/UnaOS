// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGFEAESTIMATE (LEDGER SR1335): the estimate where no closed form for the whole field exists — the cantilever (a fully
//! held root face: a stress singularity along its edges) and the plate with a hole (Kirsch / Heywood at one point) —
//! against a reference from the finest affordable mesh: ‖e_h‖² ≈ |u_ref|_E² − |u_h|_E² (Galerkin orthogonality with
//! exact geometry and loads; the reference's own error biases θ high). A singular point defeats the bound: the error there
//! does not shrink like the estimate assumes, and the estimate says so only through `on_support`.
//!
//! Also printed: the recovered field beside the average at the SR1333 sample points ((a) mid-span sigma_zz, (c) Kt), the
//! top-5 elements of eta_e on Kirsch (at the hole: refinement there is owed FEA-ADAPT), and Richardson on the cantilever
//! tip mean (Timoshenko, Timoshenko & Gere) and on the reported quantities.

mod bench;

use bench::{T, face_mean, iso_fixture, mean, mesh, name_where, quarter_plate, rect, timed};
use fea_core::{Extrapolated, Level, Load, Road, Study, StudyResult, Support, UNCONVERGED, VolMesh, extrapolate, richardson};
use geom_core::Vec3;

fn centroid(m: &VolMesh, e: usize) -> Vec3 {
    m.element(e)[..4].iter().fold(Vec3::ZERO, |a, x| a + *x) * 0.25
}

#[test]
fn cantilever_against_its_finest_mesh() {
    let (l, b, h_, e_, nu, p) = (100.0, 10.0, 10.0, 200000.0, 0.3, 100.0);
    let i = b * h_ * h_ * h_ / 12.0;
    let timo = p * l * l * l / (3.0 * e_ * i) + p * l / (5.0 / 6.0 * e_ / (2.0 * (1.0 + nu)) * b * h_);
    let mat = iso_fixture();
    let pr = rect(b, h_);
    let hs = [10.0, 5.0, 10.0 / 3.0];
    let meshes: Vec<VolMesh> = hs.iter().map(|&h| mesh(&pr, l, h)).collect();
    let studies: Vec<Study> = meshes
        .iter()
        .map(|m| {
            let mut s = Study::new(m, &mat, T);
            s.supports = vec![Support::Fixed { face: name_where(m, |x| x.z == 0.0) }];
            s.loads = vec![Load::Force { face: name_where(m, |x| x.z == l), total: Vec3::new(0.0, -p, 0.0) }];
            s
        })
        .collect();
    let results: Vec<StudyResult> = studies.iter().enumerate().map(|(k, s)| timed(&format!("cantilever h {:.3}", hs[k]), s).0).collect();
    let uref = results[2].estimate.energy_norm.powi(2);
    println!("cantilever: | h | eta | relative | theta vs the finest | mid-span sigma_zz: average | recovered | peak gap | worst (reported) on_support |");
    let mut thetas = Vec::new();
    let mut rows = Vec::new();
    for (k, (m, r)) in meshes.iter().zip(&results).enumerate() {
        let est = &r.estimate;
        let reference = (uref - est.energy_norm.powi(2)).max(0.0).sqrt();
        let theta = if k < 2 { est.eta / reference } else { f64::NAN };
        let mids: Vec<usize> = (0..m.nodes.len()).filter(|&j| m.nodes[j].z == 50.0 && m.nodes[j].y == h_).collect();
        let sa = mean(&mids, |j| r.nodal_stress[j][2]) / 30.0 - 1.0;
        let sr = mean(&mids, |j| est.recovered[j][2]) / 30.0 - 1.0;
        println!(
            "| {:.3} | {:.4e} | {:.4e} | {:.4} | {:+.4} % | {:+.4} % | {:+.3} % | {} |",
            hs[k], est.eta, est.relative.unwrap(), theta, 100.0 * sa, 100.0 * sr, 100.0 * est.peak_gap, r.worst.on_support
        );
        if k < 2 {
            thetas.push(theta);
        }
        rows.push((sa, sr));
        assert!(r.worst.on_support && est.recovered_worst.on_support, "both fields' peaks are at the clamp singularity");
    }
    println!("A singular point defeats the bound: the clamp's peak rises with refinement and theta is read against a mesh that is itself in error.");
    for (t, pin) in thetas.iter().zip(PIN_CANT_THETA) {
        assert!((t - pin).abs() <= 1e-3, "theta {} vs {}", t, pin);
    }
    for ((sa, sr), pin) in rows.iter().zip(PIN_CANT_ROWS) {
        assert!((sa - pin.0).abs() <= 5e-5 && (sr - pin.1).abs() <= 5e-5, "rows {} {} vs {:?}", sa, sr, pin);
    }
    assert!(rows[0].1.abs() > rows[0].0.abs(), "h 10 mid-span: the recovered field is worse than the average (the decision table)");

    // Richardson on the tip mean against Timoshenko: the 3D clamped limit is not the beam's, which the factor carries.
    let tips: Vec<f64> = meshes.iter().zip(&results).map(|(m, r)| -face_mean(m, &name_where(m, |x| x.z == l), r).y).collect();
    let sz: Vec<f64> = results.iter().map(|r| r.size).collect();
    for (label, x) in [
        ("two levels (h 5, 10/3)", extrapolate((tips[2], sz[2]), (tips[1], sz[1]), None, 2.0)),
        ("three levels", extrapolate((tips[2], sz[2]), (tips[1], sz[1]), Some((tips[0], sz[0])), 2.0)),
    ] {
        let Extrapolated::Bound { error, p, observed, extrapolated, .. } = x else { panic!("bound") };
        let truth = (tips[2] - timo).abs();
        println!("Richardson tip, {}: e {:.4e} mm, p {:.4} (observed {}), extrapolated {:.6}, Timoshenko {:.6}, true / e {:.4}", label, error, p, observed, extrapolated, timo, truth / error);
        let pin = if observed { PIN_TIP_FACTOR.1 } else { PIN_TIP_FACTOR.0 };
        assert!((truth / error - pin).abs() <= 1e-2, "{}: factor {} vs {}", label, truth / error, pin);
    }
    let lv = |k: usize| Level { study: &studies[k], result: &results[k] };
    let rich = richardson(lv(2), lv(1), Some(lv(0)), UNCONVERGED).unwrap();
    println!("Richardson cantilever: von Mises {:?}; displacement {:?}; safety {:?}; unconverged {}", rich.peak_von_mises, rich.peak_displacement, rich.min_safety, rich.unconverged);
    assert!(matches!(rich.peak_von_mises, Extrapolated::OnSupport { .. }), "the peak is at the clamp: no number");
    assert!(matches!(rich.min_safety, Extrapolated::OnSupport { .. }));
    assert!(matches!(rich.peak_displacement, Extrapolated::Bound { .. }), "the tip face carries the peak displacement at every level");
    assert!(rich.unconverged, "a factor of safety at a singular point has no bound, so it is not shown converged");
}

#[test]
fn kirsch_against_its_finest_mesh_and_where_the_estimate_points() {
    let mat = iso_fixture();
    let pr = quarter_plate();
    let hs = [7.86, 5.24, 3.93];
    let meshes: Vec<VolMesh> = hs.iter().map(|&h| mesh(&pr, 2.0, h)).collect();
    let studies: Vec<Study> = meshes
        .iter()
        .map(|m| {
            let mut s = Study::new(m, &mat, T);
            s.road = Road::Pcg;
            s.supports = vec![
                Support::Roller { face: name_where(m, |x| x.x.abs() <= 1e-9) },
                Support::Roller { face: name_where(m, |x| x.y.abs() <= 1e-9) },
                Support::Roller { face: name_where(m, |x| x.z.abs() <= 1e-9) },
            ];
            s.loads = vec![Load::Force { face: name_where(m, |x| (x.x - 100.0).abs() <= 1e-9), total: Vec3::new(20000.0, 0.0, 0.0) }];
            s
        })
        .collect();
    let results: Vec<StudyResult> = studies.iter().enumerate().map(|(k, s)| timed(&format!("kirsch h {}", hs[k]), s).0).collect();
    let heywood = (2.0 + 0.9f64.powi(3)) / 0.9;
    let uref = results[2].estimate.energy_norm.powi(2);
    println!("Kirsch: | h | eta | relative | theta vs the finest | Kt average | Kt recovered | factor (reported) | factor (recovered) | peak gap |");
    let mut thetas = Vec::new();
    let mut rows = Vec::new();
    for (k, (m, r)) in meshes.iter().zip(&results).enumerate() {
        let est = &r.estimate;
        let reference = (uref - est.energy_norm.powi(2)).max(0.0).sqrt();
        let theta = if k < 2 { est.eta / reference } else { f64::NAN };
        let edge: Vec<usize> = (0..m.nodes.len()).filter(|&j| m.nodes[j].x.abs() <= 1e-9 && (m.nodes[j].y - 10.0).abs() <= 1e-9).collect();
        let ka = mean(&edge, |j| r.nodal_stress[j][0]) / 100.0;
        let kr = mean(&edge, |j| est.recovered[j][0]) / 100.0;
        let fa = r.safety.as_ref().unwrap().factor.unwrap();
        let fr = est.recovered_safety.as_ref().unwrap().factor.unwrap();
        println!(
            "| {} | {:.4e} | {:.4e} | {:.4} | {:.4} ({:+.3} %) | {:.4} ({:+.3} %) | {:.5} | {:.5} | {:+.3} % |",
            hs[k], est.eta, est.relative.unwrap(), theta, ka, 100.0 * (ka / heywood - 1.0), kr, 100.0 * (kr / heywood - 1.0), fa, fr, 100.0 * est.peak_gap
        );
        // The five largest eta_e.
        let mut idx: Vec<usize> = (0..est.eta_e.len()).collect();
        idx.sort_by(|a, b| est.eta_e[*b].partial_cmp(&est.eta_e[*a]).unwrap().then(a.cmp(b)));
        let top: Vec<(f64, Vec3)> = idx[..5].iter().map(|&e| { let c = centroid(m, e); ((c.x * c.x + c.y * c.y).sqrt(), c) }).collect();
        println!("  top-5 eta_e at h {}: {:?}", hs[k], top.iter().map(|(rr, c)| format!("({:.1}, {:.1}, {:.1}) r {:.1}", c.x, c.y, c.z, rr)).collect::<Vec<_>>());
        for (rr, _) in &top {
            assert!(*rr <= PIN_TOP_RADIUS, "the estimate points at the hole: r {} at h {}", rr, hs[k]);
        }
        if k < 2 {
            thetas.push(theta);
        }
        rows.push((ka / heywood - 1.0, kr / heywood - 1.0));
    }
    for (t, pin) in thetas.iter().zip(PIN_KIRSCH_THETA) {
        assert!((t - pin).abs() <= 1e-3, "theta {} vs {}", t, pin);
    }
    for ((a, r), pin) in rows.iter().zip(PIN_KIRSCH_ROWS) {
        assert!((a - pin.0).abs() <= 5e-5 && (r - pin.1).abs() <= 5e-5, "Kt rows {} {} vs {:?}", a, r, pin);
        assert!(r.abs() < a.abs(), "at the hole the recovered field is closer to Heywood than the average");
    }
    // Richardson on the factor of safety: h 3.93 against h 7.86 (one layer through the 2 mm plate: (V/N)^(1/3) reads the
    // ratio 1.6, not 2, a conservative e). The closed form's factor: S_y / (Heywood Kt x 100 MPa), the hole edge being in
    // uniaxial plane stress.
    let fos_true = 235.0 / (heywood * 100.0);
    let rich = richardson(Level { study: &studies[2], result: &results[2] }, Level { study: &studies[0], result: &results[0] }, None, UNCONVERGED).unwrap();
    let Extrapolated::Bound { fine, error, relative, p, .. } = rich.min_safety else { panic!("{:?}", rich.min_safety) };
    println!(
        "Richardson Kirsch (h 3.93 / 7.86, ratio {:.4}): factor {:.5} +/- {:.5} ({:.2} %), p {}, Heywood's factor {:.5}, true / e {:.4}; von Mises {:?}; unconverged {}",
        rich.ratio, fine, error, 100.0 * relative, p, fos_true, (fine - fos_true).abs() / error, rich.peak_von_mises, rich.unconverged
    );
    assert!((fine - fos_true).abs() <= error, "Heywood's factor of safety lies inside the estimate");
    assert!(!rich.unconverged);
}

/// Measured (printed above), pinned: theta against the finest mesh, cantilever h 10 / 5 and Kirsch h 7.86 / 5.24.
const PIN_CANT_THETA: [f64; 2] = [1.2222, 1.1261];
const PIN_KIRSCH_THETA: [f64; 2] = [1.1415, 1.3665];
/// Mid-span sigma_zz / 30 − 1, (average, recovered), per level.
const PIN_CANT_ROWS: [(f64, f64); 3] = [(0.024591, -0.052861), (0.002248, -0.004917), (0.001132, -0.001215)];
/// Kt / Heywood − 1, (average, recovered), per level.
const PIN_KIRSCH_ROWS: [(f64, f64); 3] = [(-0.13368, -0.08027), (-0.06499, -0.03391), (-0.03571, -0.01123)];
/// Richardson on the tip mean: |tip − Timoshenko| / e, theoretical p (two levels) and observed p (three levels).
const PIN_TIP_FACTOR: (f64, f64) = (5.7167, 5.1868);
/// The five largest eta_e lie within this radius of the hole's axis (the hole r 10; the plate 100), at every level.
const PIN_TOP_RADIUS: f64 = 15.0;
