// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! VUGFEASTREAM (SR1342): `SymCsr::from_parts`, the constructor fea_core's streamed assembly hands its exactly sized
//! upper-triangle CSR to. It must accept exactly the form `SymCsr::from_triplets` builds (and give the identical matrix),
//! and refuse every other form by name. Also: IC(0) breaking down on a symmetric positive-definite matrix (Kershaw's)
//! refuses `IcBreakdown`, while the envelope Cholesky of the same matrix succeeds.

use geom_core::linalg::{EnvelopeFactor, Pcg, Precond, SolveRefusal, SymCsr, solve_pcg};

const ANY: usize = usize::MAX;

/// The 7-point Laplacian (6 on the diagonal) on a k x k x k interior grid (tests/sparse.rs's grid3), as UPPER triplets,
/// with every off-diagonal value split into two duplicates and the list reversed, so from_triplets sums and sorts.
fn grid3_scrambled(k: usize) -> Vec<(usize, usize, f64)> {
    let mut t = Vec::new();
    for l in 0..k {
        for j in 0..k {
            for i in 0..k {
                let v = i + k * (j + k * l);
                t.push((v, v, 6.0));
                for (ok, w) in [(i + 1 < k, v + 1), (j + 1 < k, v + k), (l + 1 < k, v + k * k)] {
                    if ok {
                        t.push((v, w, -0.25));
                        t.push((v, w, -0.75));
                    }
                }
            }
        }
    }
    t.reverse();
    t
}

/// The parts of `a` read back through its public rows.
fn parts(a: &SymCsr) -> (Vec<usize>, Vec<usize>, Vec<f64>) {
    let mut rs = vec![0usize];
    let (mut c, mut v) = (Vec::new(), Vec::new());
    for r in 0..a.n() {
        let (cc, vv) = a.row(r);
        c.extend_from_slice(cc);
        v.extend_from_slice(vv);
        rs.push(c.len());
    }
    (rs, c, v)
}

#[test]
fn from_parts_gives_back_exactly_what_from_triplets_built() {
    // Duplicates and an unsorted input go through from_triplets; its parts rebuild the same matrix bit for bit.
    let t = grid3_scrambled(6);
    let a = SymCsr::from_triplets(216, &t, ANY).unwrap();
    let (rs, c, v) = parts(&a);
    let b = SymCsr::from_parts(216, rs, c, v).unwrap();
    assert_eq!(a, b);
    // A row absent from the triplets (row 2): from_triplets stores its explicit 0.0 diagonal; from_parts takes it.
    let a = SymCsr::from_triplets(4, &[(0, 0, 1.0), (0, 3, 2.0), (1, 1, 3.0), (3, 3, 4.0)], ANY).unwrap();
    assert_eq!(a.row(2), (&[2usize][..], &[0.0][..]));
    let (rs, c, v) = parts(&a);
    assert_eq!(SymCsr::from_parts(4, rs, c, v).unwrap(), a);
    // The 1 x 1 system: 4 x = 2.
    let one = SymCsr::from_parts(1, vec![0, 1], vec![0], vec![4.0]).unwrap();
    assert_eq!((one.n(), one.nnz()), (1, 1));
    let x = EnvelopeFactor::factor(&one, ANY).unwrap().solve(&one, &[2.0], ANY).unwrap().x;
    assert_eq!(x, vec![0.5]);
    // The empty matrix.
    assert_eq!(SymCsr::from_parts(0, vec![0], vec![], vec![]).unwrap().nnz(), 0);
    assert_eq!(SymCsr::csr_bytes(216, 1000), 8 * 217 + 16 * 1000);
    assert_eq!(SymCsr::csr_bytes(usize::MAX, usize::MAX), usize::MAX, "saturates");
}

#[test]
fn every_malformed_form_is_refused_by_name() {
    // The good 3 x 3: rows [0: (0, 1)], [1: (1, 2)], [2: (2)].
    let good = || (vec![0usize, 2, 4, 5], vec![0usize, 1, 1, 2, 2], vec![2.0, -1.0, 2.0, -1.0, 2.0]);
    let (rs, c, v) = good();
    assert!(SymCsr::from_parts(3, rs, c, v).is_ok());
    let p = |why, row, entry| Err(SolveRefusal::Pattern { row, entry, why });
    let run = |f: &dyn Fn(&mut Vec<usize>, &mut Vec<usize>, &mut Vec<f64>)| {
        let (mut rs, mut c, mut v) = good();
        f(&mut rs, &mut c, &mut v);
        SymCsr::from_parts(3, rs, c, v)
    };
    assert_eq!(run(&|rs, _, _| rs.truncate(3)), Err(SolveRefusal::Dimension { what: "row_start", expected: 4, got: 3 }));
    assert_eq!(run(&|_, _, v| { v.pop(); }), Err(SolveRefusal::Dimension { what: "val", expected: 5, got: 4 }));
    assert_eq!(run(&|rs, _, _| rs[0] = 1), p("row starts", 0, 1));
    assert_eq!(run(&|rs, _, _| rs[2] = 1), p("row starts", 1, 1), "a decreasing start");
    assert_eq!(run(&|rs, _, _| rs[3] = 4), p("row starts", 3, 4), "the last start is not the column count");
    let empty = SymCsr::from_parts(3, vec![0, 2, 2, 3], vec![0, 1, 2], vec![2.0, -1.0, 2.0]);
    assert_eq!(empty, p("diagonal not first", 1, 2), "an empty row has no diagonal");
    assert_eq!(run(&|_, c, _| c[2] = 2), p("diagonal not first", 1, 2), "row 1 starts past its diagonal");
    assert_eq!(run(&|_, c, _| c[1] = 0), p("columns not ascending", 0, 1), "a duplicate column");
    let unsorted = SymCsr::from_parts(3, vec![0, 3, 4, 5], vec![0, 2, 1, 1, 2], vec![2.0, -1.0, -1.0, 2.0, 2.0]);
    assert_eq!(unsorted, p("columns not ascending", 0, 2), "an unsorted row");
    assert_eq!(run(&|_, c, _| c[3] = 0), Err(SolveRefusal::Lower { entry: 3, row: 1, col: 0 }));
    assert_eq!(run(&|_, c, _| c[1] = 7), Err(SolveRefusal::OutOfRange { entry: 1, row: 0, col: 7, n: 3 }));
    assert_eq!(run(&|_, _, v| v[3] = f64::NAN), Err(SolveRefusal::NonFinite { what: "value", index: 3 }));
}

/// Kershaw's matrix (D. S. Kershaw, "The incomplete Cholesky-conjugate gradient method for the iterative solution of
/// systems of linear equations", J. Comput. Phys. 26 (1978) 43-65; recalled): symmetric positive definite (its full
/// Cholesky pivots are 3, 5/3, 3/5, 1/3), yet the zero-fill incomplete Cholesky on its own pattern drops the fill at
/// (1, 3) and meets the pivot -5 at row 3 (computed independently of geom_core, in plain arithmetic, at the arc's design:
/// pivots 3, 5/3, 3/5, then -5.00000000000001).
#[test]
fn ic0_breaks_down_on_an_spd_matrix_and_says_so_by_name() {
    let a = SymCsr::from_parts(
        4,
        vec![0, 3, 5, 7, 8],
        vec![0, 1, 3, 1, 2, 2, 3, 3],
        vec![3.0, -2.0, 2.0, 3.0, -2.0, 3.0, -2.0, 3.0],
    )
    .unwrap();
    let b = [1.0, 2.0, 3.0, 4.0];
    let env = EnvelopeFactor::factor(&a, ANY).expect("Kershaw's matrix is SPD: the full Cholesky succeeds");
    let x = env.solve(&a, &b, ANY).unwrap();
    println!("Kershaw: envelope residual {:.2e}", x.residual);
    assert!(x.residual <= 1e-14);
    let r = solve_pcg(&a, &b, &Pcg { precond: Precond::Ic0, rel_tol: 1e-12, max_iter: 100 }, ANY);
    println!("Kershaw: IC(0) {:?}", r);
    match r {
        Err(SolveRefusal::IcBreakdown { pivot, value }) => {
            assert_eq!(pivot, 3);
            assert!((value + 5.0).abs() <= 1e-12, "the hand-computed pivot -5, got {}", value);
        }
        other => panic!("expected IcBreakdown, got {:?}", other),
    }
}
