// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGFEASTREAM (LEDGER SR1342): PCG's preconditioner, chosen by measurement (FEA-PCG-STALL).
//!
//! `Study::precond` defaults to IC(0), the zero-fill incomplete Cholesky (Saad, Iterative Methods for Sparse Linear
//! Systems, 2nd ed. 2003, §10.3.2), run on the constrained system in the reverse Cuthill-McKee order of K's pattern;
//! `Precond::Jacobi3` (3x3 block-Jacobi in node order, SR1333's road) is the lean choice. The arc's design probe measured
//! the four larger systems (results.md): IC(0) after RCM 4.0 to 4.5 times fewer iterations and 1.2 to 2.2 times less time
//! than block-Jacobi, never breaking down, at one value per stored entry more. This table runs four systems the suite can
//! afford on the real study path, each against the envelope (exact to rounding) at the suite's own agreement pins
//! (cantilever_study.rs 5e-10, kirsch.rs / kirsch_graded.rs / lame.rs 1e-9), at the default stop 1e-9.
//!
//! THE STALL is not the preconditioner's: below about eps ||K|| ||u|| / ||f|| (6.8e-10 measured on the 17,568-DOF
//! cantilever, where the envelope's own residual is 7.9e-10) no road goes; the stop stays the caller's (study.rs).

mod bench;

use bench::{T, cross, iso_fixture, mesh, name_where, quarter_annulus, quarter_plate, rect, timed};
use fea_core::{FeaError, Load, Precond, Road, SolveRefusal, Study, StudyResult, Support, VolMesh};
use geom_core::Vec3;
use volmesh_core::{Frame, MeshParams, SizeField, Sweep, mesh_sweep_sized};

fn graded16() -> VolMesh {
    let p = quarter_plate();
    let sw = Sweep::Extrude { profile: &p, frame: Frame::WORLD, dir: Vec3::Z, length: 2.0 };
    let f = SizeField { per_quarter_turn: Some(16), faces: vec![], grade: volmesh_core::DEFAULT_GRADE };
    mesh_sweep_sized(&sw, &MeshParams { h: 10.0, max_elements: 10_000_000 }, &f, T).unwrap().mesh
}

fn rollers(m: &VolMesh) -> Vec<Support> {
    vec![
        Support::Roller { face: name_where(m, |x| x.x.abs() <= 1e-9) },
        Support::Roller { face: name_where(m, |x| x.y.abs() <= 1e-9) },
        Support::Roller { face: name_where(m, |x| x.z.abs() <= 1e-9) },
    ]
}

fn on<'a>(s: &Study<'a>, road: Road, p: Precond) -> Study<'a> {
    let mut x = s.clone();
    x.road = road;
    x.precond = p;
    x
}

#[test]
fn ic0_after_rcm_is_the_default_and_beats_block_jacobi_on_iterations() {
    let mat = iso_fixture();
    let bar = mesh(&rect(10.0, 10.0), 100.0, 5.0);
    let plate = mesh(&quarter_plate(), 2.0, 7.86);
    let graded = graded16();
    let annulus = mesh(&quarter_annulus(10.0, 20.0), 10.0, 2.5);
    let mut cant = Study::new(&bar, &mat, T);
    assert_eq!(cant.precond, Precond::Sa, "smoothed aggregation is the default since SR1470 (IC(0) before; this test names IC(0) where it compares it)");
    cant.supports = vec![Support::Fixed { face: name_where(&bar, |x| x.z == 0.0) }];
    cant.loads = vec![Load::Force { face: name_where(&bar, |x| x.z == 100.0), total: Vec3::new(0.0, -100.0, 0.0) }];
    let plate_load = |m: &VolMesh| vec![Load::Force { face: name_where(m, |x| (x.x - 100.0).abs() <= 1e-9), total: Vec3::new(20000.0, 0.0, 0.0) }];
    let mut kirsch = Study::new(&plate, &mat, T);
    kirsch.supports = rollers(&plate);
    kirsch.loads = plate_load(&plate);
    let mut kg = Study::new(&graded, &mat, T);
    kg.supports = rollers(&graded);
    kg.loads = plate_load(&graded);
    let mut lame = Study::new(&annulus, &mat, T);
    lame.supports = rollers(&annulus);
    lame.loads = vec![Load::Pressure { face: name_where(&annulus, |x| ((x.x * x.x + x.y * x.y).sqrt() - 10.0).abs() <= 1e-9), p: 100.0 }];
    let mut rows = Vec::new();
    for (label, s, pin) in [("cantilever h 5", &cant, 5e-10), ("Kirsch h 7.86", &kirsch, 1e-9), ("Kirsch graded n 16", &kg, 1e-9), ("Lame h 2.5", &lame, 1e-9)] {
        let (env, _) = timed(&format!("{label} envelope"), &on(s, Road::Envelope, Precond::Ic0));
        let (jac, tj) = timed(&format!("{label} block-Jacobi"), &on(s, Road::Pcg, Precond::Jacobi3));
        let (ic, ti) = timed(&format!("{label} IC(0)"), &on(s, Road::Pcg, Precond::Ic0));
        let (xj, xi) = (cross(&env, &jac), cross(&env, &ic));
        rows.push((label, env.cost.dofs, jac.cost.iterations, tj, jac.cost.residual, jac.cost.bytes, xj, ic.cost.iterations, ti, ic.cost.residual, ic.cost.bytes, xi));
        check(label, &jac, Precond::Jacobi3, xj, pin);
        check(label, &ic, Precond::Ic0, xi, pin);
        assert!(ic.cost.iterations < jac.cost.iterations, "{label}: IC(0) took {} iterations, block-Jacobi {}", ic.cost.iterations, jac.cost.iterations);
    }
    println!("| system | DOF | block-Jacobi it | ms | true residual | study bytes | vs envelope | IC(0)+RCM it | ms | true residual | study bytes | vs envelope |");
    for r in &rows {
        println!(
            "| {} | {} | {} | {:.0} | {:.2e} | {} | {:.2e} | {} | {:.0} | {:.2e} | {} | {:.2e} |",
            r.0, r.1, r.2, r.3, r.4, r.5, r.6, r.7, r.8, r.9, r.10, r.11
        );
    }
}

fn check(label: &str, r: &StudyResult, p: Precond, agreement: f64, pin: f64) {
    assert_eq!((r.cost.road, r.cost.precond), (Road::Pcg, Some(p)));
    assert!(r.cost.residual <= 1e-9, "{label} {p:?}: true residual {}", r.cost.residual);
    assert!(agreement <= pin, "{label} {p:?}: {agreement} from the envelope, pinned {pin}");
}

/// No study in the suite breaks IC(0) down (none of the benchmark systems does, measured); geom_core's own suite provokes
/// it on Kershaw's SPD matrix (tests/sparse_parts.rs). What a face shows verbatim when it happens names the way out.
#[test]
fn an_ic0_breakdown_names_the_way_out() {
    let e = FeaError::Solve(SolveRefusal::IcBreakdown { pivot: 3, value: -5.0 });
    let text = e.to_string();
    println!("{text}");
    assert!(text.contains("IcBreakdown") && text.contains("row 3") && text.contains("Jacobi3"));
}
