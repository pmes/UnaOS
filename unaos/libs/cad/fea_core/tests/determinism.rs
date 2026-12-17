// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGFEAELEMENT (LEDGER SR1330): the same input gives the same bits (no hash, no address- or time-dependent value;
//! every sum in a fixed order): the assembled K, the loads and the Gauss-point stresses of a curved T10 mesh, twice.

mod common;

use common::{box_t4, s235, to_t10};
use fea_core::{T10_FACES, assemble, body_force, constitutive, face_pressure, gauss_stress};
use geom_core::{Tol, Vec3};

fn run() -> Vec<u64> {
    let t4 = box_t4([2, 2, 2], [1.0, 1.0, 1.0], 0.1, 3);
    let m = to_t10(&t4, 0.08, 0.5, 4);
    let d = constitutive(&s235(), None).unwrap();
    let tol = Tol::DEFAULT;
    let asm = assemble(m.order, &m.nodes, &m.cells, &d, tol, usize::MAX).unwrap();
    let mut bits = Vec::new();
    for r in 0..asm.dofs {
        let (c, v) = asm.k.row(r);
        bits.extend(c.iter().map(|&x| x as u64));
        bits.extend(v.iter().map(|x| x.to_bits()));
    }
    let u: Vec<f64> = (0..asm.dofs).map(|i| ((i * 7919) % 101) as f64 * 1e-5).collect();
    for e in 0..m.elements() {
        let x = m.coords(e);
        bits.extend(body_force(m.order, &x, Vec3::new(0.0, 0.0, -0.077), e, tol).unwrap().iter().map(|v| v.to_bits()));
        let f: Vec<Vec3> = T10_FACES[1].iter().map(|&l| x[l]).collect();
        bits.extend(face_pressure(&f, 1.5).unwrap().iter().map(|v| v.to_bits()));
        for gs in gauss_stress(m.order, &x, &d.value, &m.gather(e, &u), e, tol).unwrap() {
            bits.extend(gs.stress.iter().map(|v| v.to_bits()));
        }
    }
    bits
}

#[test]
fn same_input_same_bits() {
    let a = run();
    let b = run();
    println!("determinism: {} words compared", a.len());
    assert_eq!(a, b);
}
