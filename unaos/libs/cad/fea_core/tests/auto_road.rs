// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGFEASTREAM (LEDGER SR1342): the Auto road reaches PCG through a real study, at an exact boundary.
//!
//! Until this arc the assembly's element triplets were the peak of every study the suite can run (about 72 KB per T10
//! element, larger than the envelope factor), so no budget admitted a study's assembly and refused its envelope: Auto's
//! PCG branch was covered only by the pure `choose_road` unit test (VUGFEASTATIC's results). With the assembly streamed
//! the envelope factor is the study's largest stage, and a budget between the PCG road's peak and the envelope road's
//! sends Auto to PCG.
//!
//! THE DEFECT this arc found while measuring (it was masked by the assembly's peak): Auto counted the envelope FACTOR's
//! bytes but not the three n-vectors its solve then needs, so a budget inside those bytes chose the envelope and the study
//! refused `TooLarge` instead of taking PCG. `auto_takes_pcg_when_the_envelope_solve_vectors_do_not_fit` holds that
//! case; it fails on the cut's rule (the go-red in the arc's evidence).
//!
//! Set-up: the cantilever h 5 (5,043 DOF; Fixed root, 100 N at the tip), the default preconditioner.

mod bench;

use bench::{T, cross, iso_fixture, mesh, name_where, rect};
use fea_core::{FeaError, Load, Precond, Road, Study, StudyResult, Support, VolMesh, run};
use geom_core::Vec3;

fn cantilever<'a>(m: &'a VolMesh, mat: &'a material_core::Material, road: Road, budget: usize) -> Study<'a> {
    let mut s = Study::new(m, mat, T);
    s.supports = vec![Support::Fixed { face: name_where(m, |x| x.z == 0.0) }];
    s.loads = vec![Load::Force { face: name_where(m, |x| x.z == 100.0), total: Vec3::new(0.0, -100.0, 0.0) }];
    s.road = road;
    s.budget = budget;
    s
}

/// (B_env, B_pcg, the envelope result): the two roads' exact peaks under an unlimited budget.
fn peaks(m: &VolMesh, mat: &material_core::Material) -> (usize, usize, StudyResult) {
    let env = run(&cantilever(m, mat, Road::Envelope, usize::MAX)).unwrap();
    let pcg = run(&cantilever(m, mat, Road::Pcg, usize::MAX)).unwrap();
    let n = env.cost.dofs;
    println!(
        "cantilever h 5: {} DOF; envelope road peak {} bytes; PCG (IC(0)) road peak {} bytes; the envelope solve's vectors {} bytes",
        n, env.cost.bytes, pcg.cost.bytes, 3 * n * 8
    );
    assert!(pcg.cost.bytes < env.cost.bytes, "the window: PCG's peak below the envelope's");
    (env.cost.bytes, pcg.cost.bytes, env)
}

#[test]
fn auto_takes_pcg_when_the_envelope_solve_vectors_do_not_fit() {
    let mat = iso_fixture();
    let m = mesh(&rect(10.0, 10.0), 100.0, 5.0);
    let (b_env, b_pcg, env) = peaks(&m, &mat);
    let vectors = 3 * env.cost.dofs * 8;
    // Every budget from one byte short of the envelope road down to just inside its factor: the factor fits, its solve's
    // three vectors do not. The cut's rule chose the envelope here and refused TooLarge.
    for budget in [b_env - 1, b_env - vectors / 2, b_env - vectors] {
        assert!(budget >= b_pcg);
        let r = run(&cantilever(&m, &mat, Road::Auto, budget)).unwrap_or_else(|e| panic!("budget {budget}: {e}"));
        println!("Auto at {budget} ({} short of the envelope road): road {:?}, peak {}", b_env - budget, r.cost.road, r.cost.bytes);
        assert_eq!(r.cost.road, Road::Pcg);
        assert_eq!(r.cost.precond, Some(Precond::Sa), "the default preconditioner (smoothed aggregation since SR1470; IC(0) before)");
        assert!(r.cost.bytes <= budget);
        assert!(cross(&env, &r) <= 5e-10, "the roads agree as cantilever_study.rs pins them");
    }
}

#[test]
fn the_auto_boundary_is_exact_and_pcg_refuses_one_byte_short() {
    let mat = iso_fixture();
    let m = mesh(&rect(10.0, 10.0), 100.0, 5.0);
    let (b_env, b_pcg, _) = peaks(&m, &mat);
    let at = run(&cantilever(&m, &mat, Road::Auto, b_env)).unwrap();
    println!("Auto at the envelope road's peak {b_env}: road {:?}, peak {}", at.cost.road, at.cost.bytes);
    assert_eq!((at.cost.road, at.cost.bytes, at.cost.precond), (Road::Envelope, b_env, None), "the boundary admits the envelope");
    // The envelope road one byte short names its whole stage (the factor beside the solve's vectors); at the cut the
    // solve's refusal named only the vectors plus the held matrices, a figure below the budget it said it exceeded.
    match run(&cantilever(&m, &mat, Road::Envelope, b_env - 1)).unwrap_err() {
        FeaError::TooLarge { bytes, budget, .. } => assert_eq!((bytes, budget), (b_env, b_env - 1)),
        other => panic!("{other:?}"),
    }
    let r = run(&cantilever(&m, &mat, Road::Pcg, b_pcg)).unwrap();
    assert_eq!(r.cost.bytes, b_pcg);
    let e = run(&cantilever(&m, &mat, Road::Pcg, b_pcg - 1)).unwrap_err();
    println!("PCG at {}: {}", b_pcg - 1, e);
    match e {
        FeaError::TooLarge { bytes, budget, dofs, .. } => assert_eq!((bytes, budget, dofs), (b_pcg, b_pcg - 1, 3 * m.nodes.len())),
        other => panic!("{other:?}"),
    }
    assert!(matches!(run(&cantilever(&m, &mat, Road::Auto, b_pcg - 1)), Err(FeaError::TooLarge { .. })));
}
