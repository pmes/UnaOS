// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGFEAELEMENT (LEDGER SR1330): assembly into geom_core's SymCsr. The DOF numbering is node-major (dof = 3 node + c,
//! the block layout geom_core's `Precond::Jacobi3` reads); material_core's `recalled` reaches the assembled model; every
//! unsupported input is refused by name before any answer, the byte budget checked before the allocation it guards.

mod common;

use common::{box_t4, entry, s235};
use fea_core::{FeaError, Order, SolveRefusal, T10_EDGES, assemble, constitutive, stiffness};
use geom_core::{Tol, Vec3};
use material_core::{Basis, Isotropic, Material, Model, Provenance, Sourced, Unit};

fn t10() -> Vec<Vec3> {
    let x = [Vec3::new(0.1, 0.0, -0.05), Vec3::new(1.2, 0.1, 0.0), Vec3::new(0.2, 0.9, 0.1), Vec3::new(0.05, 0.15, 1.1)];
    let mut v = x.to_vec();
    for &(a, b) in T10_EDGES.iter() {
        v.push((x[a] + x[b]) * 0.5);
    }
    v
}

#[test]
fn one_element_lands_node_major_bit_for_bit() {
    let d = constitutive(&s235(), None).unwrap();
    let coords = t10();
    // Twelve nodes, two unused, the element's numbered out of order.
    let cell = [11usize, 3, 7, 0, 5, 9, 2, 8, 1, 6];
    let mut nodes = vec![Vec3::new(9.0, 9.0, 9.0); 12];
    for (l, &g) in cell.iter().enumerate() {
        nodes[g] = coords[l];
    }
    let asm = assemble(Order::T10, &nodes, &cell, &d, Tol::DEFAULT, usize::MAX).unwrap();
    let ke = stiffness(Order::T10, &coords, &d.value, 0, Tol::DEFAULT).unwrap();
    assert_eq!(asm.dofs, 36);
    assert_eq!(asm.elements, 1);
    for a in 0..30 {
        for b in 0..30 {
            let (ga, gb) = (3 * cell[a / 3] + a % 3, 3 * cell[b / 3] + b % 3);
            assert_eq!(entry(&asm.k, ga, gb).to_bits(), ke.k[a * 30 + b].to_bits());
        }
    }
    // The unused nodes 4 and 10 hold nothing but their explicit zero diagonal.
    assert_eq!(asm.k.row(12).0.len(), 1);
    assert_eq!(asm.k.row(12).1[0], 0.0);
}

#[test]
fn recalled_is_carried_to_the_assembled_model() {
    let coords = t10();
    let cells: Vec<usize> = (0..10).collect();
    let recalled = constitutive(&s235(), None).unwrap();
    assert!(recalled.recalled);
    assert!(assemble(Order::T10, &coords, &cells, &recalled, Tol::DEFAULT, usize::MAX).unwrap().recalled);
    let chk = || Provenance::Checked { by: "test fixture".into(), date: "2026-12-03".into() };
    let s = |v: f64, u: Unit| Sourced::new(v, u, Basis::Typical, "test fixture", chk()).ok();
    let checked = Material {
        id: "checked".into(),
        model: Model::Isotropic(Isotropic { young: s(1000.0, Unit::MPa), poisson: s(0.25, Unit::One), ..Isotropic::default() }),
    };
    let d = constitutive(&checked, None).unwrap();
    assert!(!d.recalled);
    assert!(!assemble(Order::T10, &coords, &cells, &d, Tol::DEFAULT, usize::MAX).unwrap().recalled);
}

#[test]
fn refusals_by_name_before_any_answer() {
    let d = constitutive(&s235(), None).unwrap();
    let tol = Tol::DEFAULT;
    let m = box_t4([2, 1, 1], [2.0, 1.0, 1.0], 0.0, 0);
    let ok = |cells: &[usize], nodes: &[Vec3], budget| assemble(Order::T4, nodes, cells, &d, tol, budget);
    assert_eq!(ok(&m.cells[..7], &m.nodes, usize::MAX), Err(FeaError::Connectivity { len: 7, stride: 4 }));
    let mut c = m.cells.clone();
    c[9] = 99;
    assert_eq!(
        ok(&c, &m.nodes, usize::MAX),
        Err(FeaError::NodeOutOfRange { element: 2, slot: 1, node: 99, nodes: m.nodes.len() })
    );
    let mut c = m.cells.clone();
    c[22] = c[20];
    assert_eq!(ok(&c, &m.nodes, usize::MAX), Err(FeaError::RepeatedNode { element: 5, node: c[20] }));
    let mut nodes = m.nodes.clone();
    nodes[4].z = f64::INFINITY;
    assert_eq!(ok(&m.cells, &nodes, usize::MAX), Err(FeaError::NonFinite { what: "node", index: 4 }));
    // Element 7 inverted inside a twelve-element mesh: the refusal names it.
    let mut c = m.cells.clone();
    c.swap(29, 30);
    assert!(matches!(ok(&c, &m.nodes, usize::MAX), Err(FeaError::ElementInverted { element: 7, .. })));
    // The budget (VUGFEASTREAM SR1342: the streamed assembly's exact figure, the larger of its two stages): the pattern
    // stage (incidence starts, incidence, stamps, row starts, then the columns) and the value stage (the matrix plus one
    // T4 element matrix, 12 x 12 values); refused with that figure one byte short, assembled at it.
    let n = 3 * m.nodes.len();
    let full = ok(&m.cells, &m.nodes, usize::MAX).unwrap();
    let w = core::mem::size_of::<usize>();
    let nnz = full.k.nnz();
    let pattern = (m.nodes.len() + 1 + m.cells.len() + m.nodes.len() + n + 1 + nnz) * w;
    let values = geom_core::linalg::SymCsr::csr_bytes(n, nnz) + 12 * 12 * 8;
    assert_eq!(full.bytes, pattern.max(values));
    assert_eq!(
        ok(&m.cells, &m.nodes, full.bytes - 1),
        Err(FeaError::Solve(SolveRefusal::TooLarge { n, bytes: full.bytes, budget: full.bytes - 1 }))
    );
    assert!(ok(&m.cells, &m.nodes, full.bytes).is_ok());
}
