// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGFEASTATIC (LEDGER SR1333): benchmark (a), the cantilever bar under an end load, and (f), the T4 counter-example on
//! the same meshes.
//!
//! Set-up (plan §3.3): volmesh_core's bar, a 10 x 10 section extruded 100 along z (L 100, b = h 10 mm), E 200 GPa,
//! nu 0.3; the root face (z = 0, CapStart) Fixed; a total force P = 100 N along −y on the tip face (z = 100, CapEnd),
//! spread as a uniform traction. h = 10, 5, 10/3 mm (one, two, three elements through the depth).
//!
//! References. Euler-Bernoulli: tip deflection P L³ / (3 E I) = 0.2000 mm, I = b h³ / 12 = 833.33 mm⁴. Timoshenko adds
//! the shear deflection P L / (k G A), G = E / (2 (1 + nu)), k = 5/6 for a rectangle (Timoshenko & Gere, Mechanics of
//! Materials): 0.20156 mm; Cowper's coefficient (J. Appl. Mech. 33 (1966) 335) k = 10 (1 + nu) / (12 + 11 nu) = 0.850 is
//! printed beside. The tip deflection is the area-weighted mean u_y over the tip face (the displacement work-conjugate to
//! the uniform traction). Bending stress sigma_zz = M c / I = P (L − z) c / I = 30 MPa at mid-span z = 50 on the outer
//! fibre y = 10 (tension: the tip moves −y), sampled at mid-span because the fully held root face with nu > 0 has a
//! stress singularity along its edges (the root peak rises with refinement, printed, and the worst point is ON the root
//! support, asserted) and Saint-Venant confines both end effects to about one section depth.

mod bench;

use bench::{T, both_roads, face_mean, face_nodes, iso_fixture, mean, mesh, name_where, rect, timed};
use fea_core::{Load, Order, Study, Support};
use geom_core::Vec3;

const L: f64 = 100.0;
const B: f64 = 10.0;
const H: f64 = 10.0;
const E: f64 = 200000.0;
const NU: f64 = 0.3;
const P: f64 = 100.0;

#[test]
fn cantilever_t10_converges_to_timoshenko_and_t4_locks() {
    let i = B * H * H * H / 12.0;
    let g = E / (2.0 * (1.0 + NU));
    let eb = P * L * L * L / (3.0 * E * i);
    let timo = eb + P * L / (5.0 / 6.0 * g * B * H);
    let kc = 10.0 * (1.0 + NU) / (12.0 + 11.0 * NU);
    let cowper = eb + P * L / (kc * g * B * H);
    let sigma = P * (L - 50.0) * (H / 2.0) / i;
    println!("cantilever: Euler-Bernoulli {:.5} mm, Timoshenko (k 5/6) {:.5} mm, Cowper (k {:.4}) {:.5} mm, mid-span sigma_zz {:.3} MPa", eb, timo, kc, cowper, sigma);
    let mat = iso_fixture();
    let p = rect(B, H);
    println!("| h | order | tip (mm) | tip / Timoshenko - 1 | mid-span sigma_zz / 30 - 1 | root peak von Mises (MPa) | worst point, von Mises | worst on support |");
    let mut rows = Vec::new();
    let mut first_bits = None;
    for h in [10.0, 5.0, 10.0 / 3.0] {
        let m = mesh(&p, L, h);
        let root = name_where(&m, |x| x.z == 0.0);
        let tip = name_where(&m, |x| x.z == L);
        let mut row = Vec::new();
        for order in [Order::T10, Order::T4] {
            let mut s = Study::new(&m, &mat, T);
            s.order = order;
            s.supports = vec![Support::Fixed { face: root.clone() }];
            s.loads = vec![Load::Force { face: tip.clone(), total: Vec3::new(0.0, -P, 0.0) }];
            let r = if order == Order::T10 {
                let (re, _rp, x) = both_roads(&format!("cantilever h {:.3} T10", h), &s);
                rows.push(("roads", h, x));
                if first_bits.is_none() {
                    let (again, _) = timed("cantilever determinism", &{
                        let mut d = s.clone();
                        d.road = fea_core::Road::Envelope;
                        d
                    });
                    first_bits = Some(bench::bits(&again) == bench::bits(&re));
                }
                re
            } else {
                timed(&format!("cantilever h {:.3} T4", h), &s).0
            };
            let w = -face_mean(&m, &tip, &r).y;
            let mids: Vec<usize> = (0..r.displacement.len()).filter(|&k| m.nodes[k].z == 50.0 && m.nodes[k].y == H).collect();
            assert!(!mids.is_empty(), "a node layer at z = 50 on y = 10");
            let szz = mean(&mids, |k| r.nodal_stress[k][2]);
            let roots: Vec<usize> = face_nodes(&m, &root, order);
            let peak = roots.iter().map(|&k| r.nodal_von_mises[k]).fold(0.0f64, f64::max);
            println!(
                "| {:.3} | {:?} | {:.5} | {:+.4} % | {:+.4} % | {:.2} | ({:.2}, {:.2}, {:.2}) {:.2} | {} |",
                h, order, w, 100.0 * (w / timo - 1.0), 100.0 * (szz / sigma - 1.0), peak,
                r.worst.point.x, r.worst.point.y, r.worst.point.z, r.worst.von_mises, r.worst.on_support
            );
            assert!(r.balance.force_rel <= fea_core::BALANCE_REL && r.balance.moment_rel <= fea_core::BALANCE_REL);
            row.push((w, szz, peak, r.worst.on_support, r.worst.point.z));
        }
        rows.push(("level", h, 0.0));
        rows.push(("t10", row[0].0, row[0].1));
        rows.push(("t4", row[1].0, row[1].1));
        // (f): T4 on the same mesh is stiffer (smaller tip deflection) than T10 at every level.
        assert!(row[1].0 < row[0].0, "T4 {} vs T10 {}", row[1].0, row[0].0);
        // The T10 worst point is the clamp singularity: on the root face or one element layer off it (z <= h), inside
        // the elements touching the fixed support, and flagged `on_support` (singular-suspect).
        assert!(row[0].4 <= h + 1e-9 && row[0].3, "worst at z {} flagged {}", row[0].4, row[0].3);
    }
    assert_eq!(first_bits, Some(true), "the same study gives the same bits");
    let t10: Vec<(f64, f64)> = rows.iter().filter(|r| r.0 == "t10").map(|r| (r.1, r.2)).collect();
    let t4: Vec<f64> = rows.iter().filter(|r| r.0 == "t4").map(|r| r.1).collect();
    let roads: Vec<f64> = rows.iter().filter(|r| r.0 == "roads").map(|r| r.2).collect();
    // Monotone convergence of the T10 tip deflection toward Timoshenko.
    assert!((t10[2].0 - timo).abs() < (t10[1].0 - timo).abs() && (t10[1].0 - timo).abs() < (t10[0].0 - timo).abs());
    for (k, &(w, s)) in t10.iter().enumerate() {
        assert!((w / timo - PIN_T10_TIP[k]).abs() <= PIN_TOL, "T10 tip ratio {} vs pinned {}", w / timo, PIN_T10_TIP[k]);
        assert!((s / sigma - PIN_T10_SZZ[k]).abs() <= PIN_TOL, "T10 sigma ratio {} vs pinned {}", s / sigma, PIN_T10_SZZ[k]);
        assert!((t4[k] / timo - PIN_T4_TIP[k]).abs() <= PIN_TOL, "T4 tip ratio {} vs pinned {}", t4[k] / timo, PIN_T4_TIP[k]);
    }
    for x in roads {
        assert!(x <= PIN_ROADS, "roads differ by {}", x);
    }
}

/// Measured ratios (printed above; tip / Timoshenko, mid-span sigma_zz / 30 MPa), pinned to +/- PIN_TOL. Targets (plan
/// §3.3): T10 tip within 1 % of Timoshenko at the finest level (measured -0.882 %: MET) and mid-span within 2 % (measured
/// +0.113 %: MET). The T10 tip converges from BELOW Timoshenko: the fully held root face cannot contract laterally.
const PIN_T10_TIP: [f64; 3] = [0.979375, 0.989187, 0.991179];
const PIN_T10_SZZ: [f64; 3] = [1.024591, 1.002248, 1.001132];
const PIN_T4_TIP: [f64; 3] = [0.274395, 0.559589, 0.738066];
const PIN_TOL: f64 = 5e-5;
/// Measured worst 1.70e-10 (h 10/3); pinned with margin.
const PIN_ROADS: f64 = 5e-10;
