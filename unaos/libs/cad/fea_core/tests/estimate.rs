// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGFEAESTIMATE (LEDGER SR1335): the estimator's identities.
//!
//! * A uniform stress is in the T10 (and T4) stress space, so the recovered field equals it and the Zienkiewicz-Zhu
//!   estimate is zero to rounding: the transverse bar of SR1333 (10 x 10 x 20, CapStart roller + two point supports, an end
//!   force), isotropic, and transversely isotropic loaded across its build axis.
//! * The part-frame compliance is the inverse of the part-frame stiffness: S' D' = I (fea_core `compliance` by the Reuter
//!   identity on material_core's `rotate_stiffness`; `constitutive` for D').
//! * With f = 0, `energy_error` integrates σ_h : S : σ_h = uᵀ K u = 2 x the strain energy (the estimator's quadrature,
//!   compliance and σ_h against the assembled stiffness).
//! * Determinism: the same study gives the same estimate bits.

mod bench;

use bench::{T, iso_fixture, mesh, name_where, rect, ti_fixture, timed};
use fea_core::{Load, Order, Study, Support, compliance, constitutive, energy_error};
use geom_core::{Mat3, Quat, Vec3};

fn transverse<'a>(m: &'a fea_core::VolMesh, mat: &'a material_core::Material) -> Study<'a> {
    let start = name_where(m, |x| x.z == 0.0);
    let end = name_where(m, |x| x.z == 20.0);
    let mut s = Study::new(m, mat, T);
    s.supports = vec![
        Support::Point { at: Vec3::ZERO, axes: [true, true, false] },
        Support::Point { at: Vec3::new(10.0, 0.0, 0.0), axes: [false, true, false] },
        Support::Roller { face: start.clone() },
    ];
    s.loads = vec![Load::Force { face: end.clone(), total: Vec3::new(0.0, 0.0, 100.0) }];
    s
}

#[test]
fn a_uniform_stress_has_a_zero_estimate_and_is_recovered_exactly() {
    let m = mesh(&rect(10.0, 10.0), 20.0, 5.0);
    let iso = iso_fixture();
    let ti = ti_fixture();
    println!("| case | eta / |u|_E | max |sigma* - sigma| / sigma | patches |");
    let mut cases = Vec::new();
    for (label, mat, order, build) in [
        ("isotropic T10", &iso, Order::T10, None),
        ("isotropic T4", &iso, Order::T4, None),
        ("transverse T10, across the build axis", &ti, Order::T10, Some(Mat3::from_cols(Vec3::new(0.0, 0.0, -1.0), Vec3::Y, Vec3::X))),
    ] {
        let mut s = transverse(&m, mat);
        s.order = order;
        s.build = build;
        let (r, _) = timed(label, &s);
        let e = &r.estimate;
        // sigma_zz = F / A = 1 MPa, every other component zero.
        let err = e.recovered.iter().map(|v| (v[2] - 1.0).abs().max(v[0].abs()).max(v[1].abs()).max(v[3].abs()).max(v[4].abs()).max(v[5].abs())).fold(0.0f64, f64::max);
        println!("| {} | {:.2e} | {:.2e} | {:?} |", label, e.eta / e.energy_norm, err, e.patches);
        cases.push((e.eta / e.energy_norm, err));
    }
    for (rel, err) in cases {
        assert!(rel <= PIN_ZERO, "the estimate of a uniform stress is zero to rounding: {}", rel);
        assert!(err <= PIN_RECOVERED, "the recovered field is the uniform stress: {}", err);
    }
}

#[test]
fn the_part_frame_compliance_inverts_the_part_frame_stiffness() {
    let q = Mat3::from_quat(Quat::from_axis_angle(Vec3::new(0.3, -0.5, 0.8), 0.7).unwrap()).unwrap();
    let iso = iso_fixture();
    let ti = ti_fixture();
    println!("| material, build | max |S' D' - I| |");
    for (label, mat, build) in [("isotropic, none", &iso, None), ("transverse, none", &ti, None), ("transverse, rotated", &ti, Some(q)), ("isotropic, rotated", &iso, Some(q))] {
        let s = compliance(mat, build.as_ref()).unwrap().value;
        let d = constitutive(mat, build.as_ref()).unwrap().value;
        let mut worst = 0.0f64;
        for i in 0..6 {
            for j in 0..6 {
                let v: f64 = (0..6).map(|k| s[i][k] * d[k][j]).sum();
                worst = worst.max((v - if i == j { 1.0 } else { 0.0 }).abs());
            }
        }
        println!("| {} | {:.2e} |", label, worst);
        assert!(worst <= PIN_INVERSE, "{}: {}", label, worst);
    }
}

#[test]
fn the_energy_integral_of_the_stress_is_the_assembled_energy() {
    let mat = iso_fixture();
    let m = mesh(&rect(10.0, 10.0), 100.0, 10.0);
    let mut s = Study::new(&m, &mat, T);
    s.supports = vec![Support::Fixed { face: name_where(&m, |x| x.z == 0.0) }];
    s.loads = vec![Load::Force { face: name_where(&m, |x| x.z == 100.0), total: Vec3::new(0.0, -100.0, 0.0) }];
    let (r, _) = timed("cantilever h 10", &s);
    let w: f64 = energy_error(&s, &r, &|_| [0.0; 6]).unwrap().iter().sum();
    let rel = (w / (2.0 * r.energy) - 1.0).abs();
    println!("sum int sigma_h : S : sigma_h = {:.12e}; u'Ku = {:.12e}; relative {:.2e}", w, 2.0 * r.energy, rel);
    assert!(rel <= PIN_ENERGY, "{}", rel);
    // The same study again: the estimate is a function of the input alone.
    let (again, _) = timed("cantilever h 10 again", &s);
    let bits = |e: &fea_core::ErrorEstimate| -> Vec<u64> {
        let mut v: Vec<u64> = e.recovered.iter().flat_map(|x| x.iter().map(|y| y.to_bits())).collect();
        v.extend(e.eta_e.iter().map(|y| y.to_bits()));
        v.push(e.eta.to_bits());
        v
    };
    assert_eq!(bits(&r.estimate), bits(&again.estimate), "the same study gives the same estimate bits");
}

/// Measured (printed above) and pinned with margin: eta / |u|_E of a uniform stress (the arc's design probe: 2.0e-14),
/// the recovered field's largest error (8.7e-13 MPa on 1 MPa), S' D' = I, the energy identity (measured 1.48e-11 on
/// the cantilever h 10, 1.6e-14 to 4.2e-14 on the hanging bar in the probe: the rounding of u'Ku over K's large entries).
const PIN_ZERO: f64 = 1e-12;
const PIN_RECOVERED: f64 = 1e-10;
const PIN_INVERSE: f64 = 1e-12;
const PIN_ENERGY: f64 = 1e-10;
