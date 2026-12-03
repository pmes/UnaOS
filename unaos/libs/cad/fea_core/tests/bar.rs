// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGFEAELEMENT (LEDGER SR1330): a uniaxial bar with free lateral faces. Reference (elementary elasticity, Timoshenko
//! & Goodier §1-§6): under an end load P on area A, σ_xx = P / A and the rest 0; u_x = σ x / E, u_y = −ν σ y / E,
//! u_z = −ν σ z / E. The field is linear, so both T4 and T10 reproduce it exactly (plan §3.3, "uniaxial bar: exact for
//! both elements"). The held DOFs remove the six rigid modes without restraining the Poisson contraction: u_x = 0 on
//! x = 0, u_y = u_z = 0 at the origin, u_y = 0 at (0, 0, c).

mod common;

use common::{box_t4, iso, rel_vec, solve_dirichlet, to_t10};
use fea_core::{assemble, constitutive, face_traction, gauss_stress};
use geom_core::{Tol, Vec3};

#[test]
fn uniaxial_bar_is_exact_for_t4_and_t10() {
    let (l, b, c) = (100.0, 10.0, 10.0);
    let (e, nu, p) = (200000.0, 0.3, 1000.0);
    let m = iso(e, nu, "test fixture (plan §3.3 bar figures)");
    let d = constitutive(&m, None).unwrap();
    let sigma = p / (b * c);
    let tol = Tol::DEFAULT;
    let t4 = box_t4([5, 1, 1], [l, b, c], 0.0, 0);
    let t10 = to_t10(&t4, 0.0, b, 0);
    let mut worst = (0.0f64, 0.0f64);
    for mesh in [&t4, &t10] {
        let asm = assemble(mesh.order, &mesh.nodes, &mesh.cells, &d, tol, usize::MAX).unwrap();
        let mut f = vec![0.0; asm.dofs];
        for face in mesh.faces(|x| x.x == l) {
            let coords: Vec<Vec3> = face.iter().map(|&i| mesh.nodes[i]).collect();
            let fe = face_traction(&coords, Vec3::new(sigma, 0.0, 0.0)).unwrap();
            for (k, &node) in face.iter().enumerate() {
                for a in 0..3 {
                    f[3 * node + a] += fe[3 * k + a];
                }
            }
        }
        let mut fixed = vec![None; asm.dofs];
        for (i, x) in mesh.nodes.iter().enumerate() {
            if x.x == 0.0 {
                fixed[3 * i] = Some(0.0);
                if x.y == 0.0 && x.z == 0.0 {
                    fixed[3 * i + 1] = Some(0.0);
                    fixed[3 * i + 2] = Some(0.0);
                }
                if x.y == 0.0 && x.z == c {
                    fixed[3 * i + 1] = Some(0.0);
                }
            }
        }
        let (u, _) = solve_dirichlet(&asm.k, &fixed, &f, false);
        let exact: Vec<f64> =
            mesh.nodes.iter().flat_map(|x| [sigma * x.x / e, -nu * sigma * x.y / e, -nu * sigma * x.z / e]).collect();
        let eu = rel_vec(&u, &exact);
        let mut es = 0.0f64;
        for el in 0..mesh.elements() {
            for gs in gauss_stress(mesh.order, &mesh.coords(el), &d.value, &mesh.gather(el, &u), el, tol).unwrap() {
                es = es.max(rel_vec(&gs.stress, &[sigma, 0.0, 0.0, 0.0, 0.0, 0.0]));
            }
        }
        println!(
            "{:?} bar ({} elements, {} DOF): tip u_x {:.6e} mm (exact {:.6e}), displacement error {:.2e}, stress error {:.2e}",
            mesh.order,
            mesh.elements(),
            asm.dofs,
            u[3 * 5], // vertex (5, 0, 0) is the tip corner at x = L
            sigma * l / e,
            eu,
            es
        );
        worst = (worst.0.max(eu), worst.1.max(es));
    }
    // Measured (worst of T4 and T10): displacement 1.7e-12 (T10), stress 2.7e-13 (T10); the plan's target is 1e-10,
    // pinned at 1e-11.
    assert!(worst.0 <= 1e-11 && worst.1 <= 1e-11);
}
