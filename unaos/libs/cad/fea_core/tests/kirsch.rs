// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGFEASTATIC (LEDGER SR1333): benchmark (c), the plate with a central circular hole in uniaxial tension, on
//! volmesh_core's quarter model.
//!
//! Set-up: the quarter plate 100 x 100 with a quarter hole of radius 10 at the origin (the full plate W = 200, d = 20,
//! d / W = 0.1, length 200 = W), thickness 2, E 200 GPa, nu 0.3. Symmetry rollers on x = 0 and y = 0, a mid-plane
//! symmetry roller on z = 0 (the model is half of a 4 mm plate; Kt of a thin plate does not depend on the thickness to the
//! accuracy of this mesh), a total force sigma x 100 x 2 along +x on the far edge x = 100 (a uniform gross stress sigma =
//! 100 MPa). The far edge y = 100 is free.
//!
//! References. Kirsch (1898): Kt = 3 for the hole in an infinite plate (sigma_xx = 3 sigma at the hole edge on the axis
//! normal to the load, here the node (0, 10)). Finite width: Heywood's formula Kt_net = 2 + (1 − d/W)³ = 2.729 on the
//! net-section stress, so the gross Kt = Kt_net / (1 − d/W) = 3.032 (R. B. Heywood, Designing by Photoelasticity,
//! Chapman & Hall 1952, a fit to Howland's series solution, Phil. Trans. R. Soc. A 229 (1930) 49-86; both as given in
//! Pilkey & Pilkey, Peterson's Stress Concentration Factors, 3rd ed. 2008, chapter 4). The plate's finite length (the load
//! 9 radii from the hole) is not in either reference and is part of the measured difference.
//!
//! The mesh: volmesh_core's mesher takes one uniform h, and MAX_ARC_STEP (45 degrees) refuses h past 7.86 on the r 10
//! arc; h = 7.86, 5.24, 3.93 give 2, 3 and 4 element edges per quarter circle (the plan's target is 16, which needs a
//! graded mesh: owed VOLMESH-GRADED). The mid-edge nodes on the hole are measured ON the true circle (printed: the
//! largest |r − 10| over every hole-face node), so the hole is the T10 parabolic arcs through points of the circle.
//! The finest level runs on PCG explicitly: its envelope is 227 MB / 394 s in the dev profile (measured in the design),
//! kept out of the suite. (Auto would take the envelope here: the study's budget covers its peak, and at every size the
//! dev suite runs that peak is the assembly's full element triplets (about 72 KB per T10 element), larger than the
//! envelope, so no budget admits the assembly and refuses the envelope; the crossover is near 60-100k-DOF cube-like
//! bodies. Owed: FEA-ASSEMBLY-STREAM.)

mod bench;

use bench::{T, both_roads, face_nodes, iso_fixture, mean, mesh, name_where, quarter_plate, timed};
use fea_core::{Load, Order, Road, Study, Support};
use geom_core::Vec3;

const SIGMA: f64 = 100.0;

fn plate_study<'a>(m: &'a fea_core::VolMesh, mat: &'a material_core::Material) -> Study<'a> {
    let mut s = Study::new(m, mat, T);
    s.supports = vec![
        Support::Roller { face: name_where(m, |x| x.x.abs() <= 1e-9) },
        Support::Roller { face: name_where(m, |x| x.y.abs() <= 1e-9) },
        Support::Roller { face: name_where(m, |x| x.z.abs() <= 1e-9) },
    ];
    s.loads = vec![Load::Force { face: name_where(m, |x| (x.x - 100.0).abs() <= 1e-9), total: Vec3::new(SIGMA * 100.0 * 2.0, 0.0, 0.0) }];
    s
}

#[test]
fn hole_in_a_plate_kirsch_and_heywood() {
    let dw: f64 = 0.1;
    let heywood = (2.0 + (1.0 - dw).powi(3)) / (1.0 - dw);
    println!("plate with a hole: Kirsch 3, Heywood gross {:.4}", heywood);
    println!("| h | pieces per quarter circle | Kt (FE) | Kt / 3 - 1 | Kt / Heywood - 1 | worst point | on support |");
    let mat = iso_fixture();
    let p = quarter_plate();
    let mut kts = Vec::new();
    for (h, pieces) in [(7.86, 2), (5.24, 3), (3.93, 4)] {
        let m = mesh(&p, 2.0, h);
        let hole = name_where(&m, |x| ((x.x * x.x + x.y * x.y).sqrt() - 10.0).abs() <= 1e-9);
        let on_circle = face_nodes(&m, &hole, Order::T10)
            .iter()
            .map(|&k| ((m.nodes[k].x.powi(2) + m.nodes[k].y.powi(2)).sqrt() - 10.0).abs())
            .fold(0.0f64, f64::max);
        println!("  hole-face nodes (corners and mid-edge): largest |r - 10| = {:.2e} mm", on_circle);
        assert!(on_circle <= 1e-12, "the mid-edge nodes lie on the true circle");
        let s = plate_study(&m, &mat);
        let r = if h == 7.86 {
            let (re, _, x) = both_roads("kirsch h 7.86", &s);
            assert!(x <= PIN_ROADS, "roads {}", x);
            re
        } else {
            let mut sp = s.clone();
            sp.road = Road::Pcg;
            timed(&format!("kirsch h {} (pcg)", h), &sp).0
        };
        let edge: Vec<usize> = (0..r.displacement.len()).filter(|&k| m.nodes[k].x.abs() <= 1e-9 && (m.nodes[k].y - 10.0).abs() <= 1e-9).collect();
        assert!(!edge.is_empty());
        let kt = mean(&edge, |k| r.nodal_stress[k][0]) / SIGMA;
        let w = r.worst.point;
        println!(
            "| {} | {} | {:.4} | {:+.3} % | {:+.3} % | ({:.2}, {:.2}, {:.2}) | {} |",
            h, pieces, kt, 100.0 * (kt / 3.0 - 1.0), 100.0 * (kt / heywood - 1.0), w.x, w.y, w.z, r.worst.on_support
        );
        // The peak is at the hole edge on the axis normal to the load, away from every Fixed / Point support.
        assert!(w.x.abs() <= 1e-9 && (w.y - 10.0).abs() <= 1e-9, "worst at the hole edge");
        assert!(!r.worst.on_support);
        kts.push(kt);
    }
    assert!(kts[2] > kts[1] && kts[1] > kts[0], "Kt rises toward the reference as the hole is resolved");
    for (k, &kt) in kts.iter().enumerate() {
        assert!((kt - PIN_KT[k]).abs() <= 1e-4, "Kt {} vs pinned {}", kt, PIN_KT[k]);
    }
}

/// Kt measured per level (printed above, four decimals), pinned to +/- 1e-4. Target (plan §3.3): within 3 % of Heywood's
/// 3.032 with 16 elements per quarter circle. MEASURED: -13.37 %, -6.50 %, -3.57 % at 2, 3, 4 pieces per quarter circle:
/// a MISS at the finest level this uniform-h mesher reaches in the suite; the fix is a graded mesh (owed VOLMESH-GRADED).
const PIN_KT: [f64; 3] = [2.6269, 2.8351, 2.9239];
const PIN_ROADS: f64 = 1e-9;
