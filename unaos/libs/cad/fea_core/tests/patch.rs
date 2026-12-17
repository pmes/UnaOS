// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGFEAELEMENT (LEDGER SR1330): the PATCH TEST (Irons & Razzaque, "Experience with the patch test for convergence of
//! finite elements", 1972; Zienkiewicz, Taylor & Zhu 6th ed. §9). A linear displacement field imposed on the boundary
//! nodes of a patch of distorted elements must be reproduced exactly at every interior node after the solve, and the
//! stress must be the constant D ε everywhere. Run on T4, straight T10 and curved (isoparametric) T10, solved by
//! geom_core's envelope road with the PCG block-Jacobi road as the cross-check.

mod common;

use common::{Mesh, box_t4, d_times, linear, rel_vec, s235, solve_dirichlet, strain_of, to_t10};
use fea_core::{assemble, constitutive, gauss_stress};
use geom_core::{Tol, Vec3};

const A: Vec3 = Vec3 { x: 1.0e-3, y: -2.0e-3, z: 0.5e-3 };
const G: [[f64; 3]; 3] = [[1.0e-3, 2.0e-4, -3.0e-4], [4.0e-4, -5.0e-4, 1.0e-4], [-2.0e-4, 3.0e-4, 7.0e-4]];

/// (interior displacement error, stress error, envelope vs PCG) — each relative.
fn run(mesh: &Mesh) -> (f64, f64, f64) {
    let d = constitutive(&s235(), None).unwrap();
    let tol = Tol::DEFAULT;
    let asm = assemble(mesh.order, &mesh.nodes, &mesh.cells, &d, tol, usize::MAX).unwrap();
    let exact: Vec<f64> = mesh.nodes.iter().flat_map(|&p| {
        let u = linear(A, &G, p);
        [u.x, u.y, u.z]
    }).collect();
    let fixed: Vec<Option<f64>> = (0..asm.dofs)
        .map(|dof| if mesh.on_boundary(mesh.nodes[dof / 3]) { Some(exact[dof]) } else { None })
        .collect();
    let interior = fixed.iter().filter(|f| f.is_none()).count() / 3;
    let (u, pcg) = solve_dirichlet(&asm.k, &fixed, &vec![0.0; asm.dofs], true);
    let free: Vec<usize> = (0..asm.dofs).filter(|&i| fixed[i].is_none()).collect();
    let pick = |v: &[f64]| free.iter().map(|&i| v[i]).collect::<Vec<f64>>();
    let eu = rel_vec(&pick(&u), &pick(&exact));
    let ep = rel_vec(&pick(&pcg.unwrap()), &pick(&u));
    let sig = d_times(&d.value, &strain_of(&G));
    let mut es = 0.0f64;
    for e in 0..mesh.elements() {
        for gs in gauss_stress(mesh.order, &mesh.coords(e), &d.value, &mesh.gather(e, &u), e, tol).unwrap() {
            es = es.max(rel_vec(&gs.stress, &sig));
        }
    }
    println!(
        "{:?}: {} elements, {} nodes ({} interior), {} DOF: interior u error {:.2e}, stress error {:.2e}, PCG vs envelope {:.2e}",
        mesh.order,
        mesh.elements(),
        mesh.nodes.len(),
        interior,
        asm.dofs,
        eu,
        es,
        ep
    );
    (eu, es, ep)
}

#[test]
fn patch_test_t4_and_t10_on_a_distorted_cube() {
    let h = 1.0 / 3.0;
    let t4 = box_t4([3, 3, 3], [1.0, 1.0, 1.0], 0.1, 0x9a7c);
    let t10 = to_t10(&t4, 0.0, h, 0);
    let t10c = to_t10(&t4, 0.08, h, 0xc0ffee);
    let mut worst = (0.0f64, 0.0f64, 0.0f64);
    for m in [&t4, &t10, &t10c] {
        let (a, b, c) = run(m);
        worst = (worst.0.max(a), worst.1.max(b), worst.2.max(c));
    }
    // Measured (worst of T4, straight T10, curved T10): interior displacement 4.1e-15, stress 6.0e-14, PCG vs envelope
    // 1.7e-14; the plan's target is 1e-10, pinned at 1e-12.
    assert!(worst.0 <= 1e-12 && worst.1 <= 1e-12);
    assert!(worst.2 <= 1e-12);
}
