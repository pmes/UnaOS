// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! FEAROUNDHOLE (LEDGER SR1410, seat condition 1): THE COARSER MESH MUST NOT LIE. SR1408's octree and SR1409's grade
//! mesh a round hole in fewer elements; the same study is solved here also on the FINER mesh SR1407's cut gave (grade
//! 1.3, `Octree::LowerBound`, a direct call to volmesh_core), and the study's OWN error estimate on the new mesh
//! (VUGFEAESTIMATE SR1335, `StudyResult::estimate`) must cover what the coarser mesh moved:
//! * the strain energy: |E_fine − E_new| / E_fine at most the estimate's relative energy error on the new mesh,
//!   η² / |u|²_E = ρ² / (1 − ρ²) with ρ = `estimate.relative` (Zienkiewicz & Zhu 1987: the energy-norm error squared is
//!   twice the energy deficit, relative to twice the energy);
//! * the peak nodal von Mises: PRINTED and recorded, NOT asserted (the seat's ruling on condition 1, option (c)). The
//!   peak difference |σ_fine − σ_new| / σ_new is printed beside |`estimate.peak_gap`|, which is a CONSISTENCY measure
//!   between the recovered and the reported peak, not a bound on the peak's mesh dependence: measured here, on the lug it
//!   reads 0.94 % where the two meshes differ by 1.09 % (on the round hole 27.0 % against 1.49 %). A sound statement of
//!   how far the peak can be trusted is the next arc's, FEA-PEAK-ESTIMATE (a two-level Richardson).
//! On the round-hole cantilever (tests/study_round.rs's document) and on the SR1349 lug through a document (60 x 20 x 2,
//! a hole d 10 at (10, 10) cut through, the far end fixed, 2,000 N through the pin). The energy estimate covered both
//! by a factor of about five (round hole) and eleven (lug).

use doc_core::{Limits, StudyOut, read, replay, solve_study};
use volmesh_core::{GeneralOptions, MeshParams, Octree, SizeField, mesh_general_watched};

const LIM: Limits = Limits { elements: 50_000_000, bytes: 1 << 34 };
const HEAD: &str = "vug-doc version=1 lin=1e-6 ang=1e-9\n";

fn rect(sk: &str, z: f64, x0: f64, y0: f64, x1: f64, y1: f64) -> String {
    format!(
        "sketch {sk} o=[0 0 {z}] z=[0 0 1] x=[1 0 0]\npoint {sk}a sketch={sk} x={x0} y={y0}\npoint {sk}b sketch={sk} x={x1} y={y0}\n\
         point {sk}c sketch={sk} x={x1} y={y1}\npoint {sk}d sketch={sk} x={x0} y={y1}\nline {sk}l1 sketch={sk} a={sk}a b={sk}b\n\
         line {sk}l2 sketch={sk} a={sk}b b={sk}c\nline {sk}l3 sketch={sk} a={sk}c b={sk}d\nline {sk}l4 sketch={sk} a={sk}d b={sk}a\n"
    )
}

fn study(text: &str) -> StudyOut {
    let d = read(text).unwrap();
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    r.studies[0].clone()
}

/// The study on the new road and on the finer mesh; the estimate on the new mesh must cover both differences.
fn covered(label: &str, s: &StudyOut) {
    let tol = brep_core::Tol::DEFAULT;
    let new = solve_study(s, LIM, tol).unwrap_or_else(|e| panic!("{label}: {e}"));
    let field = SizeField { per_quarter_turn: s.quarter, faces: vec![], grade: volmesh_core::DEFAULT_GRADE };
    let opts = GeneralOptions { octree: Octree::LowerBound, ..GeneralOptions::default() };
    let g = mesh_general_watched(&s.body, &MeshParams { h: s.h, max_elements: LIM.elements }, &field, opts, tol, &mut |_| true).unwrap();
    let fine = fea_core::run(&s.study(&g.mesh, usize::MAX, tol)).unwrap();
    let peak = |r: &fea_core::StudyResult| r.nodal_von_mises.iter().copied().fold(0.0, f64::max);
    let (e_new, e_fine) = (new.result.energy, fine.energy);
    let (p_new, p_fine) = (peak(&new.result), peak(&fine));
    let rho = new.result.estimate.relative;
    let energy_bound = rho * rho / (1.0 - rho * rho);
    let peak_bound = new.result.estimate.peak_gap.abs();
    let de = (e_fine - e_new).abs() / e_fine;
    let dp = (p_fine - p_new).abs() / p_new;
    println!(
        "{label}: new {} tets ({:?}), finer {} tets ({:?}); energy {e_new:.6} vs {e_fine:.6}: moved {:.3e}, the estimate's energy error {energy_bound:.3e} (rho {rho:.4}); peak {p_new:.3} vs {p_fine:.3} MPa: moved {:.3e}, the estimate's peak gap {peak_bound:.3e}",
        new.mesh.mesh().tets.len(),
        new.result.cost.road,
        g.mesh.tets.len(),
        fine.cost.road,
        de,
        dp
    );
    assert!(new.mesh.mesh().tets.len() < g.mesh.tets.len(), "{label}: the new mesh is the coarser");
    assert!(de <= energy_bound, "{label}: the energy moved {de:.3e}, past the estimate {energy_bound:.3e}");
    // The peak is printed and recorded only (see the module doc): peak_gap is no bound on it.
    println!("{label}: the peak moved {dp:.3e}; peak_gap {peak_bound:.3e} {} it (a consistency measure, not a bound)", if dp <= peak_bound { "happens to exceed" } else { "does NOT cover" });
}

#[test]
fn the_round_hole_cantilevers_estimate_covers_what_the_coarser_mesh_moved() {
    let text = format!(
        "{HEAD}{}extrude bar sketch=s1 outer=s1l1 dir=[0 0 1] length=100\nsketch s2 o=[0 11 0] z=[0 -1 0] x=[1 0 0]\npoint s2p sketch=s2 x=5 y=50\n\
         circle s2o sketch=s2 centre=s2p r=2\nextrude hole sketch=s2 outer=s2o dir=[0 -1 0] length=12 as=cut into=bar\nmaterial m1 of=bar lib=steel-s235\n\
         study t1 of=bar h=5 quarter=4\nsupport root study=t1 kind=fixed face=[extrude cap_start 0 0]\nsupport side study=t1 kind=roller face=[swept extrude s1l4]\n\
         load tip study=t1 face=[extrude cap_end 0 0] force=[0 -100 0]\n",
        rect("s1", 0.0, 0.0, 0.0, 10.0, 10.0)
    );
    covered("round-hole cantilever", &study(&text));
}

#[test]
fn the_lugs_estimate_covers_what_the_coarser_mesh_moved() {
    let text = format!(
        "{HEAD}{}extrude lug sketch=s1 outer=s1l1 dir=[0 0 1] length=2\nsketch s2 o=[0 0 -1] z=[0 0 1] x=[1 0 0]\npoint s2p sketch=s2 x=10 y=10\n\
         circle s2o sketch=s2 centre=s2p r=5\nextrude pin sketch=s2 outer=s2o dir=[0 0 1] length=4 as=cut into=lug\nmaterial m1 of=lug lib=steel-s235\n\
         study t1 of=lug h=5 quarter=4\nsupport end study=t1 kind=fixed face=[swept extrude s1l2]\nload pull study=t1 face=[operand 1 [swept extrude s2o]] bearing=[-2000 0 0]\n",
        rect("s1", 0.0, 0.0, 0.0, 60.0, 20.0)
    );
    covered("lug", &study(&text));
}
