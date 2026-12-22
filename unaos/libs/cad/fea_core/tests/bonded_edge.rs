// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-MULTIMATERIAL (SR1586): THE BOND'S EDGE under refinement, the measure behind `BOND_ZONE` (release, by name):
//! the bimetal strip 24 x 2 x (1 + 1) heated 100 K at 2, 3, 4 and 5 elements through each layer. The highest stress in the
//! elements left out grows; the peak read outside them settles; the curvature closes on one value.

mod bench;
mod bonded_common;
use bonded_common::*;
use fea_core::{Load, Support};
use geom_core::Vec3;

#[test]
#[ignore = "release measure: up to about 84,000 DOF, one solve at a time"]
fn the_peak_at_a_bond_edge_grows_and_the_peak_read_settles() {
    let (st, al) = (lib("steel-s235"), lib("al-6061-t6"));
    let l = 24.0;
    let mut rows = Vec::new();
    for n in [2usize, 3, 4, 5] {
        let zs: Vec<f64> = steps(0.0, 1.0, n).into_iter().chain(steps(1.0, 2.0, n).into_iter().skip(1)).collect();
        let xs = steps(0.0, l, 12 * n);
        let p = pieces(vec![boxb([0.0; 3], [l, 2.0, 1.0]), boxb([0.0, 0.0, 1.0], [l, 2.0, 2.0])], [&xs, &steps(0.0, 2.0, 2 * n), &zs], |c| (c.z > 1.0) as usize, |x| x);
        // Estimated before it is solved: about 3 KB a degree of freedom (feascale's 900 MB at 295,000).
        println!("n {n}: {} DOF, about {} MB", 3 * p.total, 3 * p.total * 3 / 1000);
        let mut s = p.study(&[&st, &al]);
        s.supports = vec![
            (0, Support::Point { at: Vec3::ZERO, axes: [true, true, true] }),
            (0, Support::Point { at: Vec3::new(l, 0.0, 0.0), axes: [false, true, true] }),
            (0, Support::Point { at: Vec3::new(0.0, 2.0, 0.0), axes: [false, false, true] }),
        ];
        s.loads = vec![(0, Load::Temperature { delta: 100.0 })];
        let r = fea_core::bonded::run(&s).unwrap();
        let w = |x: f64| r.bodies[0].result.displacement[p.mesh[0].nodes.iter().position(|q| q.dist(Vec3::new(x, 1.0, 1.0)) < 1e-9).unwrap()].z;
        let k = -(w(6.0) - 2.0 * w(12.0) + w(18.0)) / 36.0;
        let b = |i: usize| {
            let x = r.bodies[i].settled.as_ref().unwrap();
            (r.bodies[i].result.worst.von_mises, x.places.iter().filter(|p| p.kind == fea_core::settled::Kind::Bond).map(|p| p.highest).fold(0.0, f64::max), x.left_out)
        };
        println!("n {n}: curvature {k:.6e}; steel read {:.2} left out {:.2} ({:.3} of it); aluminium read {:.2} left out {:.2} ({:.3}); {} MB", b(0).0, b(0).1, b(0).2, b(1).0, b(1).1, b(1).2, r.cost.bytes / 1_000_000);
        rows.push((k, b(0), b(1)));
    }
    let (a, z) = (&rows[2], &rows[3]);
    assert!((a.0 / z.0 - 1.0).abs() < 1e-3, "the curvature is settled");
    for (p, q, f) in [(a.1, z.1, rows[0].1), (a.2, z.2, rows[0].2)] {
        assert!((p.0 / q.0 - 1.0).abs() < 0.05, "the peak read is settled: {} {}", p.0, q.0);
        assert!(q.1 > 1.05 * f.1, "the stress at the edge grows: {} {}", f.1, q.1);
    }
}
