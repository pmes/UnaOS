// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGFEAELEMENT (LEDGER SR1330): T4 in bending, the documented bad example (plan §3.2: "T10 is the default; T4 is
//! kept only for the patch test and as the documented counter-example"), and MEASURE condition (c).
//!
//! Set-up (plan §3.3): L 100, b = h 10 mm, E 200 GPa, ν 0.3, tip load P = 100 N as a uniform shear traction on the tip
//! face, the root face fully held. References: Euler-Bernoulli PL³ / (3EI) = 0.2000 mm (I = bh³/12); Timoshenko adds
//! PL / (kGA), k = 5/6, G = E / (2 (1 + ν)): 0.20156 mm (Timoshenko & Gere, Mechanics of Materials; the shear
//! correction of Cowper 1966 for a rectangle is k = 10 (1 + ν) / (12 + 11 ν), which the plan rounds to 5/6). A fully
//! held root with ν > 0 is slightly stiffer than either beam theory (the root cannot contract laterally). The tip
//! deflection is the mean u_z over the tip face's grid vertices.

mod common;

use common::{Mesh, box_t4, iso, solve_dirichlet, to_t10};
use fea_core::{assemble, constitutive, face_traction};
use geom_core::{Tol, Vec3};

const L: f64 = 100.0;
const B: f64 = 10.0;
const H: f64 = 10.0;
const E: f64 = 200000.0;
const NU: f64 = 0.3;
const P: f64 = 100.0;

fn tip(mesh: &Mesh) -> (f64, usize) {
    let d = constitutive(&iso(E, NU, "test fixture (plan §3.3 cantilever figures)"), None).unwrap();
    let asm = assemble(mesh.order, &mesh.nodes, &mesh.cells, &d, Tol::DEFAULT, usize::MAX).unwrap();
    let mut f = vec![0.0; asm.dofs];
    for face in mesh.faces(|x| x.x == L) {
        let coords: Vec<Vec3> = face.iter().map(|&i| mesh.nodes[i]).collect();
        let fe = face_traction(&coords, Vec3::new(0.0, 0.0, -P / (B * H))).unwrap();
        for (k, &node) in face.iter().enumerate() {
            for a in 0..3 {
                f[3 * node + a] += fe[3 * k + a];
            }
        }
    }
    let fixed: Vec<Option<f64>> =
        (0..asm.dofs).map(|dof| if mesh.nodes[dof / 3].x == 0.0 { Some(0.0) } else { None }).collect();
    let (u, _) = solve_dirichlet(&asm.k, &fixed, &f, false);
    let tips: Vec<usize> = (0..mesh.vertices).filter(|&i| mesh.nodes[i].x == L).collect();
    let w = -tips.iter().map(|&i| u[3 * i + 2]).sum::<f64>() / tips.len() as f64;
    (w, asm.dofs)
}

#[test]
fn t4_locks_in_bending_and_t10_converges_to_timoshenko() {
    let i = B * H * H * H / 12.0;
    let g = E / (2.0 * (1.0 + NU));
    let eb = P * L * L * L / (3.0 * E * i);
    let timo = eb + P * L / (5.0 / 6.0 * g * B * H);
    println!("cantilever L {} b {} h {}, E {} nu {}, P {}: Euler-Bernoulli {:.5} mm, Timoshenko {:.5} mm", L, B, H, E, NU, P, eb, timo);
    let mut rows = Vec::new();
    for n in [[10usize, 1, 2], [20, 2, 4]] {
        let m4 = box_t4(n, [L, B, H], 0.0, 0);
        let m10 = to_t10(&m4, 0.0, H / n[2] as f64, 0);
        let (w4, d4) = tip(&m4);
        let (w10, d10) = tip(&m10);
        println!(
            "mesh {}x{}x{} cubes ({} tets, {} through h): T4 {:.5} mm = {:.3} x EB ({} DOF); T10 {:.5} mm = {:.4} x Timoshenko, {:+.2} % ({} DOF)",
            n[0], n[1], n[2], m4.elements(), n[2], w4, w4 / eb, d4, w10, w10 / timo, 100.0 * (w10 / timo - 1.0), d10
        );
        rows.push((w4, w10));
    }
    let (coarse, fine) = (rows[0], rows[1]);
    // T4 locks: far under both references, and worse than T10 on the same nodes.
    assert!(coarse.0 < coarse.1 && fine.0 < fine.1);
    // T10 converges: the fine mesh is closer to Timoshenko than the coarse one.
    assert!((fine.1 - timo).abs() < (coarse.1 - timo).abs());
    // Measured at 06d7d2f35 (printed above): T4 / EB 0.3673 (10x1x2) and 0.6791 (20x2x4); T10 / Timoshenko 0.9818 and
    // 0.9897. Pinned to +/- 5e-4.
    let pins = [(coarse.0 / eb, PIN_T4_COARSE), (fine.0 / eb, PIN_T4_FINE), (coarse.1 / timo, PIN_T10_COARSE), (fine.1 / timo, PIN_T10_FINE)];
    for (got, want) in pins {
        assert!((got - want).abs() <= 5e-4, "ratio {} vs pinned {}", got, want);
    }
    // The stated bound: the fine T10 within T10_BOUND of Timoshenko.
    assert!((fine.1 / timo - 1.0).abs() <= T10_BOUND);
}

const PIN_T4_COARSE: f64 = 0.3673;
const PIN_T4_FINE: f64 = 0.6791;
const PIN_T10_COARSE: f64 = 0.9818;
const PIN_T10_FINE: f64 = 0.9897;
/// The stated bound: T10 on the 20x2x4 mesh (four elements through the thickness) is within 1.1 % of Timoshenko
/// (measured -1.03 %; -1.82 % on 10x1x2), converging from below.
const T10_BOUND: f64 = 0.011;
