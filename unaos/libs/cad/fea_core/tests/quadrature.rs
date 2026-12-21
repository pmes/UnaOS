// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGFEAELEMENT (LEDGER SR1330): every Gauss rule's degree PROVEN by monomials, and shown to be its maximum.
//!
//! Reference (Eisenberg & Malvern, "On finite element integration in natural co-ordinates", IJNME 7 (1973) 574-575):
//! ∫_T L0^a L1^b L2^c L3^d dV = a! b! c! d! 3! V / (a+b+c+d+3)! on a tetrahedron, and ∫_T L0^a L1^b L2^c dA =
//! a! b! c! 2! A / (a+b+c+2)! on a triangle. Each rule's weights sum to 1, so Σ w f is the mean over the element.

use fea_core::quad::{Rule, TET4, TET11, tet_rules, tri_rules};

fn fact(n: u32) -> f64 {
    (1..=n).fold(1.0, |p, k| p * k as f64)
}

/// (largest error over monomials of degree <= rule.degree, largest error over monomials of degree rule.degree + 1).
fn errors(rule: &Rule, dims: usize) -> (f64, f64) {
    let (mut within, mut beyond) = (0.0f64, 0.0f64);
    let top = rule.degree + 1;
    let mut exps = Vec::new();
    for a in 0..=top {
        for b in 0..=top - a {
            for c in 0..=top - a - b {
                if dims == 4 {
                    for d in 0..=top - a - b - c {
                        exps.push([a, b, c, d]);
                    }
                } else {
                    exps.push([a, b, c, 0]);
                }
            }
        }
    }
    for e in exps {
        let s: u32 = e.iter().sum();
        let k = (dims - 1) as u32; // 3 for the tetrahedron, 2 for the triangle
        let exact = e.iter().map(|&x| fact(x)).product::<f64>() * fact(k) / fact(s + k);
        let got: f64 = rule
            .points
            .iter()
            .map(|(p, w)| w * (0..4).map(|i| p[i].powi(e[i] as i32)).product::<f64>())
            .sum();
        let err = (got - exact).abs() / exact;
        if s <= rule.degree {
            within = within.max(err);
        } else {
            beyond = beyond.max(err);
        }
    }
    (within, beyond)
}

/// Measured at 06d7d2f35: the largest relative error of any rule on its own degree is 3.6e-16 (TET11; round-off); the
/// smallest miss at degree + 1 is 4.2e-2 (TRI6). Pinned: within <= 2e-15, beyond >= 1e-2.
const WITHIN: f64 = 2e-15;
const BEYOND: f64 = 1e-2;

#[test]
fn tetrahedron_rules_integrate_their_degree_exactly_and_no_more() {
    for rule in tet_rules() {
        let (within, beyond) = errors(rule, 4);
        println!("{} degree {}: within {:.2e}, beyond {:.2e} ({})", rule.name, rule.degree, within, beyond, rule.source);
        assert!(within <= WITHIN, "{} within {}", rule.name, within);
        assert!(beyond >= BEYOND, "{} beyond {}", rule.name, beyond);
        for (p, _) in rule.points {
            assert!((p.iter().sum::<f64>() - 1.0).abs() <= 4.0 * f64::EPSILON, "{} point not barycentric", rule.name);
        }
    }
}

#[test]
fn triangle_rules_integrate_their_degree_exactly_and_no_more() {
    for rule in tri_rules() {
        let (within, beyond) = errors(rule, 3);
        println!("{} degree {}: within {:.2e}, beyond {:.2e} ({})", rule.name, rule.degree, within, beyond, rule.source);
        assert!(within <= WITHIN, "{} within {}", rule.name, within);
        assert!(beyond >= BEYOND, "{} beyond {}", rule.name, beyond);
        for (p, _) in rule.points {
            assert_eq!(p[3], 0.0);
            assert!((p.iter().sum::<f64>() - 1.0).abs() <= 4.0 * f64::EPSILON, "{} point not barycentric", rule.name);
        }
    }
}

/// MESH-QUADRIC (LEDGER SR1522): the mesher checks det J at the points this crate evaluates a 10-node tetrahedron's B at
/// (volmesh_core `rule::SOLVER_POINTS`, held there as data because this crate links volmesh_core): TET4's and TET11's
/// points, then each mid node (result.rs's nodal stress) in `shape::T10_EDGES` order, bit for bit and in order, so a
/// change to either rule or to the edge order reds here.
#[test]
fn the_meshers_check_points_are_the_solvers() {
    let mids = fea_core::shape::T10_EDGES.iter().map(|&(a, b)| {
        let mut l = [0.0; 4];
        l[a] = 0.5;
        l[b] = 0.5;
        l
    });
    let ours: Vec<[f64; 4]> = TET4.points.iter().chain(TET11.points.iter()).map(|p| p.0).chain(mids).collect();
    assert_eq!(ours.as_slice(), volmesh_core::rule::SOLVER_POINTS.as_slice());
}
