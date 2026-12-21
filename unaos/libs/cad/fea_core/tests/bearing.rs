// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGFEASUPPORTS (LEDGER SR1349): benchmark (d), a PIN-LOADED LUG: `Load::Bearing` on the hole of a plate strip.
//!
//! Set-up: the lug 60 x 20 x 2 (W 20, t 2) with a hole d 10 at (10, 10) (d / W 0.5, edge distance 10), E 200 GPa,
//! nu 0.3; the far end x = 60 Fixed; `Bearing { hole, (−F, 0, 0) }`, F 2,000 N: the pin pulls the lug toward its free
//! end, pressing the half of the wall at x < 10. Net-section stress σ_net = F / ((W − d) t) = 100 MPa.
//!
//! Asserted to rounding on every level: the assembled resultant equals F (the balance's applied force), and the applied
//! moment about the fitted axis is zero (the traction is radial). The peak bearing pressure p0 against the recalled
//! closed form of the cosine distribution, p0 = 4 F / (π d t) = 127.32 MPa (the integral ∫ p0 cos² θ r t dθ over
//! |θ| < π/2 = p0 π r t / 2 = F; Crews, Hong & Ramamurthy, NASA TP-1862 (1981), RECALLED, not checked against the
//! document), to the quadrature's accuracy on the meshed circle (printed and pinned).
//!
//! THE NET-SECTION Kt: I do not recall a published pin-loaded-lug factor I trust to quote (Peterson's Stress
//! Concentration Factors has lug charts; I cannot state their numbers reliably), and a cosine pressure is not a pin's
//! contact anyway, so no published number would be this problem's. VERIFIED BY CONVERGENCE instead (the brief's road):
//! three levels refined everywhere (h 10 / 5 / 2.5 with 2 / 4 / 8 element edges per quarter turn of the hole; a fourth,
//! h 1.25 / 16, measured once in the arc's run at 104,505 DOF and 475 s, is not a suite level: Kt_net 2.89332), Kt_net =
//! the mean σ_xx over the hole-wall nodes at the net section (x = 10, y = 5 and 15) / σ_net, SR1335's `extrapolate` with
//! the OBSERVED p (three levels, Celik et al. 2008). Target (the design's, not widened): the observed rate within
//! 1.5..3.5, the three levels monotone, and the estimate below 2 % at the finest. A miss is printed as a MISS.

mod bench;

use std::f64::consts::PI;

use bench::{T, both_roads, circle, extrude_sized, hole_at, iso_fixture, lines, name_where, timed};
use fea_core::{Extrapolated, Load, Order, Road, Study, Support, bearing_pressure, extrapolate};
use geom_core::Vec3;
use sketch_core::Profile;

const F: f64 = 2000.0;
const D: f64 = 10.0;
const TH: f64 = 2.0;
const W: f64 = 20.0;

fn lug() -> Profile {
    Profile { outer: lines(&[(0.0, 0.0), (60.0, 0.0), (60.0, W), (0.0, W)]), holes: vec![circle(10.0, 10.0, D / 2.0, -2.0 * PI, 4)] }
}

#[test]
fn a_pin_loaded_lug_carries_its_bearing_load_exactly_and_its_kt_converges() {
    let mat = iso_fixture();
    let sigma_net = F / ((W - D) * TH);
    let p0_closed = 4.0 * F / (PI * D * TH);
    println!("lug: sigma_net {:.3} MPa, p0 = 4 F / (pi d t) {:.4} MPa (recalled)", sigma_net, p0_closed);
    println!("| level | h | per quarter turn | DOF | p0 / closed - 1 | p1 / p0 | resultant |F_applied - F| / F | axial moment / (F r) | Kt_net |");
    let mut levels = Vec::new();
    for (k, (h, n)) in [(10.0, 2u32), (5.0, 4), (2.5, 8)].into_iter().enumerate() {
        let m = extrude_sized(&lug(), TH, h, Some(n));
        let hole = hole_at(&m, 10.0, 10.0, D / 2.0);
        let total = Vec3::new(-F, 0.0, 0.0);
        let bp = bearing_pressure(&m, &hole, total, T).unwrap();
        let mut s = Study::new(&m, &mat, T);
        // IC(0) breaks down on this thin lug (measured at h 5: a pivot −1.65e6 at row 1472, refused `IcBreakdown` by
        // name with the way out it names); the lean preconditioner it names is the PCG road here.
        s.precond = fea_core::Precond::Jacobi3;
        s.supports = vec![Support::Fixed { face: name_where(&m, |x| x.x == 60.0) }];
        s.loads = vec![Load::Bearing { face: hole.clone(), total }];
        let r = if k == 0 {
            let (re, _, x) = both_roads("lug h 10", &s);
            assert!(x <= PIN_ROADS, "roads {x}");
            re
        } else {
            let mut p = s.clone();
            p.road = Road::Pcg;
            timed(&format!("lug h {h}"), &p).0
        };
        let fa = r.balance.applied_force;
        let fres = (fa - total).mag() / F;
        // The applied moment about the hole's axis: M_o = M_c + (c − o) × F, its component along the axis.
        let mo = r.balance.applied_moment + (r.balance.centre - bp.cylinder.point).cross(fa);
        let axial = mo.dot(bp.cylinder.axis) / (F * D / 2.0);
        let net: Vec<usize> = bench::face_nodes(&m, &hole, Order::T10)
            .into_iter()
            .filter(|&i| (m.nodes[i].x - 10.0).abs() <= 1e-9 && ((m.nodes[i].y - 10.0).abs() - 5.0).abs() <= 1e-9)
            .collect();
        assert!(!net.is_empty());
        let kt = net.iter().map(|&i| r.nodal_stress[i][0]).sum::<f64>() / net.len() as f64 / sigma_net;
        println!(
            "| {} | {} | {} | {} | {:+.4e} | {:.2e} | {:.2e} | {:.2e} | {:.5} |",
            k, h, n, r.cost.dofs, bp.p0 / p0_closed - 1.0, bp.p1 / bp.p0, fres, axial, kt
        );
        assert!(fres <= 1e-12, "the resultant is F to rounding: {fres}");
        assert!(axial.abs() <= 1e-12, "no moment about the axis: {axial}");
        assert!((bp.p0 / p0_closed - 1.0).abs() <= PIN_P0[k], "p0 level {k}: {}", bp.p0 / p0_closed - 1.0);
        levels.push((kt, r.size));
    }
    let e = extrapolate(levels[2], levels[1], Some(levels[0]), 2.0);
    let Extrapolated::Bound { fine, error, relative, p, observed, extrapolated, .. } = e else { panic!("{e:?}") };
    let monotone = (levels[0].0 - levels[1].0) * (levels[1].0 - levels[2].0) > 0.0;
    let met = observed && (1.5..=3.5).contains(&p) && monotone && relative < 0.02;
    println!(
        "Kt_net levels {:.5} / {:.5} / {:.5} (h measured {:.4} / {:.4} / {:.4}); observed p {:.4} ({}); extrapolated {:.5}, estimate {:.2e} ({:.3} %) on the finest {:.5}; monotone {}; {}",
        levels[0].0,
        levels[1].0,
        levels[2].0,
        levels[0].1,
        levels[1].1,
        levels[2].1,
        p,
        if observed { "observed" } else { "theoretical: the observed one was not usable" },
        extrapolated,
        error,
        100.0 * relative,
        fine,
        monotone,
        if met { "MET" } else { "MISS (target: observed p in 1.5..3.5, monotone, estimate < 2 %)" }
    );
    for k in 0..3 {
        assert!((levels[k].0 - PIN_KT[k]).abs() <= 5e-5, "Kt level {k}: {} vs {}", levels[k].0, PIN_KT[k]);
    }
    assert_eq!(met, PIN_MET, "the convergence verdict");
    // The fourth level the arc measured once (h 1.25, 16 per quarter turn, 104,505 DOF: Kt_net 2.89332) lies inside this
    // triple's bound: the estimate brackets what a finer mesh gives.
    println!("the measured h 1.25 level {:.5}: |extrapolated - it| = {:.4} against the estimate {:.4}", KT_FINER, (extrapolated - KT_FINER).abs(), error);
    assert!((extrapolated - KT_FINER).abs() <= error);
}

/// Roads (printed).
const PIN_ROADS: f64 = 1e-9;
/// |p0 / closed − 1| per level, measured 3.82e-4 / 2.43e-5 / 9.40e-7 (the quadrature on the meshed circle, falling about
/// 16 to 26 times per halving), pinned with margin.
const PIN_P0: [f64; 3] = [4e-4, 3e-5, 1e-6];
/// Kt_net per level (measured, printed), pinned +/- 5e-5: 2.21541 / 2.73243 / 2.86702; observed p 3.4288, extrapolated
/// 2.91885, estimate 1.808 % on the finest: MET (observed p in 1.5..3.5, monotone, estimate < 2 %). The finer triple
/// 5 / 2.5 / 1.25 (2.73243 / 2.86702 / 2.89332) measured observed p 4.7475, extrapolated 2.89457, estimate 0.043 %: a MISS
/// of the rate band (the band is not widened): the observed rate is not yet settled over these levels, which the
/// estimator's two extrapolations (2.919 and 2.895) show, the second inside the first's bound.
const PIN_KT: [f64; 3] = [2.21541, 2.73243, 2.86702];
/// The convergence verdict as measured on the suite's triple (true: MET).
const PIN_MET: bool = true;
/// Kt_net at h 1.25 / 16 per quarter turn, measured once in the arc's run (104,505 DOF, 475 s on PCG with block-Jacobi).
const KT_FINER: f64 = 2.89332;
