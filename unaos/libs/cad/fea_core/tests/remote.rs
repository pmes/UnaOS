// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGFEASUPPORTS (LEDGER SR1349): benchmark (e), a cantilever loaded by a force acting at a point BEYOND its tip
//! (`Load::Remote`), and by the couple alone (`Load::Moment`).
//!
//! Set-up: cantilever_study.rs's bar (10 x 10 x 100, E 200 GPa, nu 0.3, root Fixed); on the tip face
//! `Remote { force (0, −P, 0), at (5, 5, 100 + a) }`, P 100 N, a 50 mm: statically the force P at the tip plus the couple
//! P a; and `Moment { (P a, 0, 0) }` alone.
//!
//! Reference (beam theory, the same as cantilever_study.rs: Euler-Bernoulli bending plus Timoshenko's shear term,
//! k 5/6, Timoshenko & Gere, Mechanics of Materials): tip deflection P L³ / (3 E I) + (P a) L² / (2 E I) + P L / (k G A) =
//! 0.20000 + 0.15000 + 0.00156 = 0.35156 mm; the couple alone M L² / (2 E I) = 0.15000 mm (no shear). Sampled as
//! cantilever_study.rs does (the area-weighted mean u_y over the tip face). Compared with SR1333's measured band for the
//! same meshes (the force alone: tip / Timoshenko 0.989187 at h 5, 0.991179 at h 10/3).
//! The applied resultants, read back from the assembled nodal loads (the balance's applied force and moment): the force
//! F, and the moment about `at` zero, to 1e-12 relative (rounding).

mod bench;

use bench::{T, both_roads, face_mean, iso_fixture, mesh, name_where, rect, timed};
use fea_core::{Load, Road, Study, StudyResult, Support};
use geom_core::Vec3;

const L: f64 = 100.0;
const P: f64 = 100.0;
const A: f64 = 50.0;

fn resultants(r: &StudyResult, force: Vec3, at: Vec3) -> (f64, f64) {
    let fa = r.balance.applied_force;
    // The moment about `at`: M_at = M_c + (c − at) × F.
    let m_at = r.balance.applied_moment + (r.balance.centre - at).cross(fa);
    ((fa - force).mag() / P, m_at.mag() / (P * A))
}

#[test]
fn a_force_beyond_the_tip_and_a_couple_load_the_cantilever_as_beam_theory_says() {
    let (e, nu, b, h) = (200000.0, 0.3, 10.0, 10.0);
    let i = b * h * h * h / 12.0;
    let g = e / (2.0 * (1.0 + nu));
    let shear = P * L / (5.0 / 6.0 * g * b * h);
    let remote = P * L * L * L / (3.0 * e * i) + P * A * L * L / (2.0 * e * i) + shear;
    let couple = P * A * L * L / (2.0 * e * i);
    println!("remote: closed {:.6} mm (force at the tip 0.2 + couple {:.4} + shear {:.6}); couple alone {:.6} mm", remote, couple, shear, couple);
    let mat = iso_fixture();
    let band: [f64; 2] = [0.989187 - 1.0, 0.991179 - 1.0];
    println!("| h | Remote tip / closed - 1 | Moment tip / closed - 1 | SR1333 force-only band | |F - F_applied| / P | |M about at| / (P a) |");
    let mut out = Vec::new();
    for (k, hh) in [5.0, 10.0 / 3.0].into_iter().enumerate() {
        let m = mesh(&rect(b, h), L, hh);
        let root = name_where(&m, |x| x.z == 0.0);
        let tip = name_where(&m, |x| x.z == L);
        let force = Vec3::new(0.0, -P, 0.0);
        let at = Vec3::new(5.0, 5.0, L + A);
        let mut s = Study::new(&m, &mat, T);
        s.supports = vec![Support::Fixed { face: root.clone() }];
        s.loads = vec![Load::Remote { face: tip.clone(), force, at }];
        let mut sm = s.clone();
        sm.loads = vec![Load::Moment { face: tip.clone(), moment: Vec3::new(P * A, 0.0, 0.0) }];
        let (rr, rm) = if k == 0 {
            let (re, _, x) = both_roads("remote h 5", &s);
            assert!(x <= PIN_ROADS, "roads {x}");
            let (me, _, y) = both_roads("moment h 5", &sm);
            assert!(y <= PIN_ROADS, "roads {y}");
            (re, me)
        } else {
            s.road = Road::Pcg;
            sm.road = Road::Pcg;
            (timed("remote h 3.333", &s).0, timed("moment h 3.333", &sm).0)
        };
        let wr = -face_mean(&m, &tip, &rr).y;
        let wm = -face_mean(&m, &tip, &rm).y;
        let (fr, mr) = resultants(&rr, force, at);
        let (fm, mm) = resultants(&rm, Vec3::ZERO, at);
        println!(
            "| {:.3} | {:+.4} % | {:+.4} % | {:+.4} % | {:.2e} / {:.2e} | {:.2e} / {:.2e} |",
            hh,
            100.0 * (wr / remote - 1.0),
            100.0 * (wm / couple - 1.0),
            100.0 * band[k],
            fr,
            fm,
            mr,
            // the couple's moment is the same about every point: |M_at − M| / (P a)
            (rm.balance.applied_moment - Vec3::new(P * A, 0.0, 0.0)).mag() / (P * A)
        );
        assert!(fr <= 1e-12 && mr <= 1e-12, "Remote resultants");
        assert!(fm <= 1e-12 && (rm.balance.applied_moment - Vec3::new(P * A, 0.0, 0.0)).mag() / (P * A) <= 1e-12, "Moment resultants");
        let _ = mm;
        assert!((wr / remote - 1.0).abs() <= band[k].abs() && (wm / couple - 1.0).abs() <= band[k].abs(), "within SR1333's band");
        out.push([wr / remote - 1.0, wm / couple - 1.0]);
    }
    for k in 0..2 {
        for q in 0..2 {
            assert!((out[k][q] - PIN_REMOTE[k][q]).abs() <= 5e-5, "level {k} quantity {q}: {} vs {}", out[k][q], PIN_REMOTE[k][q]);
        }
    }
}

/// Measured (Remote, Moment) tip relative errors per level (printed), pinned +/- 5e-5: −0.9218 / −0.7075 % at h 5,
/// −0.7519 / −0.5769 % at h 10/3; both within SR1333's force-only band for the same meshes (−1.081 / −0.882 %): MET.
/// (The couple's part converges faster than the shear's: pure bending is in the T10's span away from the clamp.)
const PIN_REMOTE: [[f64; 2]; 2] = [[-0.009218, -0.007075], [-0.007519, -0.005769]];
/// Roads (printed); SR1342's cantilever pin.
const PIN_ROADS: f64 = 5e-10;
