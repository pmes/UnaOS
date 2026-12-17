// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEAROUNDHOLE (LEDGER SR1407): the envelope factor's PLAN (its cost before its values exist), the watched factor and
//! PCG (a caller's stop), and IC(0)'s explicit shift schedule.
//!
//! * The plan's profile equals `profile(a, rcm(a))` and its multiply-adds Σ w_i² / 2 are recounted here from that order;
//!   the factor made from the plan is the factor `EnvelopeFactor::factor` makes, value for value.
//! * A watch that answers false inside the factor or inside PCG stops it (`Stopped`) and is never asked again; a full
//!   run's fractions never decrease and end at 1.
//! * Kershaw's matrix (tests/sparse_parts.rs: SPD, yet IC(0) breaks down at row 3): `solve_pcg` still refuses
//!   `IcBreakdown` (no silent shift); `solve_pcg_watched` with a schedule holds at the first shift that factors, says
//!   which, and solves it.

use geom_core::linalg::{EnvelopeFactor, Pcg, Precond, SolveRefusal, SymCsr, profile, rcm, solve_pcg, solve_pcg_watched};

const ANY: usize = usize::MAX;

fn grid3(k: usize) -> SymCsr {
    let mut t = Vec::new();
    for l in 0..k {
        for j in 0..k {
            for i in 0..k {
                let v = i + k * (j + k * l);
                t.push((v, v, 6.0));
                if i + 1 < k {
                    t.push((v, v + 1, -1.0));
                }
                if j + 1 < k {
                    t.push((v, v + k, -1.0));
                }
                if l + 1 < k {
                    t.push((v, v + k * k, -1.0));
                }
            }
        }
    }
    SymCsr::from_triplets(k * k * k, &t, ANY).unwrap()
}

#[test]
fn the_plan_states_the_factors_cost_and_the_factor_from_it_is_the_factor() {
    let a = grid3(12);
    let plan = EnvelopeFactor::plan(&a, ANY).unwrap();
    let perm = rcm(&a, ANY).unwrap();
    assert_eq!(plan.profile, profile(&a, Some(&perm), ANY).unwrap());
    // The multiply-adds recounted from the same order: first_i over the permuted upper triangle.
    let n = a.n();
    let mut inv = vec![0usize; n];
    for (new, &old) in perm.iter().enumerate() {
        inv[old] = new;
    }
    let mut first: Vec<usize> = (0..n).collect();
    for r in 0..n {
        for &c in a.row(r).0 {
            let (x, y) = (inv[r], inv[c]);
            let (hi, lo) = if x > y { (x, y) } else { (y, x) };
            first[hi] = first[hi].min(lo);
        }
    }
    let w2: f64 = (0..n).map(|i| ((i - first[i]) as f64).powi(2) / 2.0).sum();
    println!("grid3(12): n {n}, profile {}, multiply-adds {:.6e}, factor bytes {}, plan bytes {}", plan.profile, plan.flops, plan.bytes, plan.plan_bytes);
    assert_eq!(plan.flops, w2);
    assert!(plan.plan_bytes < plan.bytes, "the plan holds no factor value");
    let direct = EnvelopeFactor::factor(&a, ANY).unwrap();
    let from_plan = EnvelopeFactor::factor_watched(&a, plan.clone(), ANY, &mut |_| true).unwrap();
    assert_eq!(direct, from_plan, "the same factor, value for value");
    assert_eq!(direct.bytes(), plan.bytes);
}

#[test]
fn a_watch_stops_the_factor_and_pcg_inside_and_is_not_asked_again() {
    let a = grid3(15);
    let b: Vec<f64> = (0..a.n()).map(|i| 1.0 + (i % 7) as f64).collect();
    // The factor: fractions never decrease and end at 1; a stop past a third.
    let mut seen = Vec::new();
    EnvelopeFactor::factor_watched(&a, EnvelopeFactor::plan(&a, ANY).unwrap(), ANY, &mut |f| {
        seen.push(f);
        true
    })
    .unwrap();
    assert!(seen.windows(2).all(|w| w[1] >= w[0]) && *seen.last().unwrap() == 1.0, "{:?}", &seen[..4]);
    let (mut stopped, mut after) = (false, 0);
    let r = EnvelopeFactor::factor_watched(&a, EnvelopeFactor::plan(&a, ANY).unwrap(), ANY, &mut |f| {
        if stopped {
            after += 1;
            return false;
        }
        stopped = f > 0.33;
        !stopped
    });
    assert_eq!(r, Err(SolveRefusal::Stopped { at: "factor" }));
    assert_eq!(after, 0);
    // PCG: the same on both preconditioners.
    for pre in [Precond::Ic0, Precond::Jacobi3] {
        let p = Pcg { precond: pre, rel_tol: 1e-10, max_iter: 10_000 };
        let mut seen = Vec::new();
        let full = solve_pcg_watched(&a, &b, &p, &[0.0], ANY, &mut |f| {
            seen.push(f);
            true
        })
        .unwrap();
        assert_eq!(full, solve_pcg(&a, &b, &p, ANY).unwrap(), "{pre:?}: the watched road is the road, bit for bit");
        assert!(seen.windows(2).all(|w| w[1] >= w[0]) && *seen.last().unwrap() == 1.0);
        let (mut stopped, mut after) = (false, 0);
        let r = solve_pcg_watched(&a, &b, &p, &[0.0], ANY, &mut |f| {
            if stopped {
                after += 1;
                return false;
            }
            stopped = f > 0.33;
            !stopped
        });
        println!("{pre:?}: {} iterations, {} progress calls; stopped past a third: {:?}", full.iterations, seen.len(), r.as_ref().err());
        assert_eq!(r, Err(SolveRefusal::Stopped { at: "iterate" }));
        assert_eq!(after, 0);
    }
}

#[test]
fn ic0_breaks_down_unshifted_and_holds_at_the_first_shift_that_factors() {
    // Kershaw's matrix (tests/sparse_parts.rs): pivots of the full Cholesky 3, 5/3, 3/5, 1/3; IC(0) meets -5 at row 3.
    let a = SymCsr::from_parts(4, vec![0, 3, 5, 7, 8], vec![0, 1, 3, 1, 2, 2, 3, 3], vec![3.0, -2.0, 2.0, 3.0, -2.0, 3.0, -2.0, 3.0]).unwrap();
    let b = [1.0, 2.0, 3.0, 4.0];
    let p = Pcg { precond: Precond::Ic0, rel_tol: 1e-12, max_iter: 100 };
    assert!(matches!(solve_pcg(&a, &b, &p, ANY), Err(SolveRefusal::IcBreakdown { pivot: 3, .. })), "no silent shift");
    assert!(matches!(solve_pcg_watched(&a, &b, &p, &[0.0, 1e-3], ANY, &mut |_| true), Err(SolveRefusal::IcBreakdown { pivot: 3, .. })), "1e-3 is not enough here");
    let s = solve_pcg_watched(&a, &b, &p, &[0.0, 1e-3, 1e-2, 1e-1, 1.0], ANY, &mut |_| true).unwrap();
    println!("Kershaw: held at shift {}, {} iterations, residual {:.2e}", s.shift, s.iterations, s.residual);
    assert!(s.residual <= 1e-12);
    assert!(s.shift > 0.0);
    // The shift found is the first of the schedule whose factor holds: every earlier one breaks down.
    let k = [0.0, 1e-3, 1e-2, 1e-1, 1.0].iter().position(|&x| x == s.shift).unwrap();
    assert!(matches!(solve_pcg_watched(&a, &b, &p, &[0.0, 1e-3, 1e-2, 1e-1, 1.0][..k], ANY, &mut |_| true), Err(SolveRefusal::IcBreakdown { .. })));
    // An unshifted factor that holds reports 0.
    let g = grid3(6);
    let gb = vec![1.0; g.n()];
    assert_eq!(solve_pcg_watched(&g, &gb, &p, &[0.0, 1e-3], ANY, &mut |_| true).unwrap().shift, 0.0);
}
