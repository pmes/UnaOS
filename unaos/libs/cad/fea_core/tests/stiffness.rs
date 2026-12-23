// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGFEAELEMENT (LEDGER SR1330): one element's stiffness. Reference (theory, e.g. Zienkiewicz, Taylor & Zhu 6th ed.
//! §6, Cook et al., Concepts and Applications of Finite Element Analysis 4th ed. §6.9): a free 3D element's Ke is
//! symmetric positive semi-definite with exactly six zero eigenvalues, the rigid-body modes (three translations, three
//! infinitesimal rotations u = ω × x), and Ke annihilates each. Eigenvalues by geom_core's jacobi_sym.

mod common;

use common::s235;
use fea_core::{FeaError, Order, T10_EDGES, constitutive, stiffness};
use geom_core::linalg::jacobi_sym;
use geom_core::{Tol, Vec3};
use material_core::{Field, Library, MaterialError};

fn t4() -> Vec<Vec3> {
    vec![Vec3::new(0.1, 0.0, -0.05), Vec3::new(1.2, 0.1, 0.0), Vec3::new(0.2, 0.9, 0.1), Vec3::new(0.05, 0.15, 1.1)]
}

fn t10(x: &[Vec3]) -> Vec<Vec3> {
    let mut v = x.to_vec();
    for &(a, b) in T10_EDGES.iter() {
        v.push((x[a] + x[b]) * 0.5);
    }
    v
}

fn curved() -> Vec<Vec3> {
    let mut v = t10(&t4());
    v[5] += Vec3::new(0.05, 0.04, -0.02);
    v[7] += Vec3::new(-0.04, 0.02, 0.0);
    v
}

#[test]
fn six_rigid_modes_and_symmetry() {
    let d = constitutive(&s235(), None).unwrap().value;
    for (order, coords) in [(Order::T4, t4()), (Order::T10, t10(&t4())), (Order::T10, curved())] {
        let ke = stiffness(order, &coords, &d, 0, Tol::DEFAULT).unwrap();
        let n = ke.n;
        for i in 0..n {
            for j in 0..n {
                assert_eq!(ke.k[i * n + j].to_bits(), ke.k[j * n + i].to_bits(), "Ke not bitwise symmetric");
            }
        }
        let (vals, _) = jacobi_sym(&ke.k, n);
        let max = vals[n - 1];
        let zeros = vals.iter().filter(|v| v.abs() < 1e-10 * max).count();
        let zero_ratio = vals[..6].iter().fold(0.0f64, |m, v| m.max(v.abs())) / max;
        let pos_ratio = vals[6] / max;
        // The rigid modes: translations and rotations ω × x.
        let norm = ke.k.iter().map(|v| v * v).sum::<f64>().sqrt();
        let mut worst = 0.0f64;
        for mode in 0..6 {
            let u: Vec<f64> = coords
                .iter()
                .flat_map(|&x| {
                    let v = match mode {
                        0 => Vec3::X,
                        1 => Vec3::Y,
                        2 => Vec3::Z,
                        3 => Vec3::X.cross(x),
                        4 => Vec3::Y.cross(x),
                        _ => Vec3::Z.cross(x),
                    };
                    [v.x, v.y, v.z]
                })
                .collect();
            let un = u.iter().map(|v| v * v).sum::<f64>().sqrt();
            let ku: f64 = (0..n).map(|i| (0..n).map(|j| ke.k[i * n + j] * u[j]).sum::<f64>().powi(2)).sum::<f64>().sqrt();
            worst = worst.max(ku / (norm * un));
        }
        println!(
            "{:?} {} ({}): zero eigenvalues {} (largest |zero| / max {:.2e}), smallest positive / max {:.2e}, |Ke u_rigid| / (|Ke| |u|) {:.2e}",
            order, ke.rule.name, coords.len(), zeros, zero_ratio, pos_ratio, worst
        );
        assert_eq!(zeros, 6);
        // Measured: largest |zero| / max 6.6e-17, |Ke u_rigid| / (|Ke| |u|) 3.1e-17, smallest positive / max 5.4e-3
        // (T10, TET4); pinned.
        assert!(pos_ratio > 1e-3);
        assert!(zero_ratio <= 1e-15);
        assert!(worst <= 1e-15);
    }
}

#[test]
fn the_rule_switch_is_continuous_at_the_tolerance() {
    // MEASURE condition (b): one mid-node off its edge midpoint by 0.5 Tol (the straight road, TET4) and by 2 Tol (the
    // curved road, TET11): the two stiffness matrices agree to the bound below, so a mesh straddling the switch sees no
    // jump. The geometry differs by 1.5e-6 mm on a ~1 mm element, so a difference of that order is the geometry's own.
    let d = constitutive(&s235(), None).unwrap().value;
    let tol = Tol::DEFAULT;
    let base = t10(&t4());
    let off = |k: f64| {
        let mut v = base.clone();
        v[4] += Vec3::new(0.0, 0.0, k * tol.lin);
        v
    };
    let a = stiffness(Order::T10, &off(0.5), &d, 0, tol).unwrap();
    let b = stiffness(Order::T10, &off(2.0), &d, 0, tol).unwrap();
    let s = stiffness(Order::T10, &base, &d, 0, tol).unwrap();
    assert_eq!(a.rule.name, "TET4");
    assert_eq!(b.rule.name, "TET11");
    assert_eq!(s.rule.name, "TET4");
    let ab = common::rel_vec(&a.k, &b.k);
    let sb = common::rel_vec(&s.k, &b.k);
    println!("rule switch: |K(0.5 Tol, TET4) - K(2 Tol, TET11)| / |K| = {:.2e}; straight vs 2 Tol {:.2e}", ab, sb);
    // Measured 2.5e-6 (0.5 Tol vs 2 Tol) and 3.4e-6 (straight vs 2 Tol); pinned.
    assert!(ab <= 1e-5 && sb <= 1e-5);
}

#[test]
fn refusals_by_name() {
    let d = constitutive(&s235(), None).unwrap().value;
    let tol = Tol::DEFAULT;
    // Inverted: two corners swapped.
    let mut inv = t4();
    inv.swap(1, 2);
    assert!(matches!(stiffness(Order::T4, &inv, &d, 7, tol), Err(FeaError::ElementInverted { element: 7, .. })));
    // A mirrored T10 (consistently inverted).
    let mir: Vec<Vec3> = t10(&t4()).iter().map(|p| Vec3::new(-p.x, p.y, p.z)).collect();
    assert!(matches!(stiffness(Order::T10, &mir, &d, 3, tol), Err(FeaError::ElementInverted { element: 3, .. })));
    // Flat: node 3 in the plane of 0, 1, 2.
    let mut flat = t4();
    flat[3] = (flat[0] + flat[1] + flat[2]) * (1.0 / 3.0);
    assert!(matches!(stiffness(Order::T4, &flat, &d, 2, tol), Err(FeaError::ElementInverted { element: 2, point: 0, .. })));
    let mut nan = t4();
    nan[2].y = f64::NAN;
    assert_eq!(stiffness(Order::T4, &nan, &d, 0, tol), Err(FeaError::NonFinite { what: "node", index: 2 }));
    assert_eq!(
        stiffness(Order::T10, &t4(), &d, 0, tol),
        Err(FeaError::Dimension { what: "nodes", expected: 10, got: 4 })
    );
    // A material lacking Poisson's ratio: material_core's refusal passes through whole.
    let mut a36 = Library::builtin().get("steel-a36").unwrap().clone();
    // Every metal of the library has its ratio now (SR1738): this one without.
    if let material_core::Model::Isotropic(i) = &mut a36.model {
        i.poisson = None;
    }
    assert_eq!(
        constitutive(&a36, None),
        Err(FeaError::Material(MaterialError::MaterialField { id: "steel-a36".into(), field: Field::Poisson }))
    );
}
