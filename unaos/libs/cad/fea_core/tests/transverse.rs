// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGFEASTATIC (LEDGER SR1333): benchmark (g), a transversely isotropic (printed) bar loaded along and across its
//! build axis.
//!
//! Set-up: a 10 x 10 section extruded 20 along z; the end z = 0 on a roller, the in-plane slides and the turn about z
//! removed by two Point supports at its corners (the lateral contraction is free, so the stress is uniaxial); a total
//! force F = 100 N along +z on the end z = 20. The material is fea_core's transversely isotropic fixture (E_xy 3000,
//! E_z 2000, nu_xy 0.35, nu_xz 0.3, G_xz 900 MPa). Study 1: build orientation none (the build axis is the part's z, the
//! load ALONG it). Study 2: the build orientation rotating the material z onto the part x (a quarter turn about y), so
//! the part's z lies in the layer plane (the load ACROSS the build axis).
//!
//! Reference (uniaxial stress in a transversely isotropic solid; Jones, Mechanics of Composite Materials, 2nd ed. §2.4):
//! epsilon_zz = sigma / E along the load, E = E_z in study 1 and E_xy in study 2, so the elongation F L / (A E) gives the
//! ratio delta_along / delta_across = E_xy / E_z = 1.5. A uniform stress is exactly representable by T10 (and T4), so
//! the ratio and each elongation are exact to rounding.

mod bench;

use bench::{T, both_roads, face_mean, mesh, name_where, rect, ti_fixture, timed};
use fea_core::{Load, Study, Support};
use geom_core::{Mat3, Vec3};

#[test]
fn elongation_ratio_is_the_modulus_ratio() {
    let mat = ti_fixture();
    let m = mesh(&rect(10.0, 10.0), 20.0, 5.0);
    let start = name_where(&m, |x| x.z == 0.0);
    let end = name_where(&m, |x| x.z == 20.0);
    let mut s = Study::new(&m, &mat, T);
    s.supports = vec![
        Support::Point { at: Vec3::ZERO, axes: [true, true, false] },
        Support::Point { at: Vec3::new(10.0, 0.0, 0.0), axes: [false, true, false] },
        Support::Roller { face: start.clone() },
    ];
    s.loads = vec![Load::Force { face: end.clone(), total: Vec3::new(0.0, 0.0, 100.0) }];
    let (along, _, x) = both_roads("transverse along the build axis", &s);
    assert!(x <= 1e-9, "roads {}", x);
    let mut s2 = s.clone();
    // A quarter turn about y: material x -> part −z, material z -> part x (columns are the images of the material axes).
    s2.build = Some(Mat3::from_cols(Vec3::new(0.0, 0.0, -1.0), Vec3::Y, Vec3::X));
    let (across, _) = timed("transverse across the build axis", &s2);
    let da = face_mean(&m, &end, &along).z;
    let dc = face_mean(&m, &end, &across).z;
    let (ea, ec) = (100.0 * 20.0 / (100.0 * 2000.0), 100.0 * 20.0 / (100.0 * 3000.0));
    let ratio = da / dc;
    println!(
        "transverse: along {:.12e} mm (closed form {:.12e}), across {:.12e} mm ({:.12e}), ratio {:.15} (E_xy / E_z = 1.5), rel {:.2e}",
        da, ea, dc, ec, ratio, (ratio / 1.5 - 1.0).abs()
    );
    assert!(along.recalled && across.recalled);
    assert!((ratio / 1.5 - 1.0).abs() <= PIN_RATIO);
    assert!((da / ea - 1.0).abs() <= PIN_RATIO && (dc / ec - 1.0).abs() <= PIN_RATIO);
}

/// Measured (printed above), pinned with margin. Target 1e-10.
const PIN_RATIO: f64 = 1e-10;
