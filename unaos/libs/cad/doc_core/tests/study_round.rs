// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! FEAROUNDHOLE (LEDGER SR1410): the SR1371 cantilever with a ROUND hole, through the document, in a time a person waits
//! for. ONE test in its own binary (about 50 s in the dev profile; 60.3 s once it checks its own peak, FEA-PEAK-ESTIMATE
//! SR1429; the rest of doc_core's suite does not wait on it).
//!
//! The bar 10 x 10 x 100 steel-s235, the root fixed by `[extrude cap_start 0 0]`, a roller on its x = 0 side by the
//! source word `[swept extrude s1l4]`, 100 N down at the tip `[extrude cap_end 0 0]`; a hole r 2 drilled through it along
//! y at x 5, z 50; `h=5 quarter=4`. Every word as written. Asserted:
//! * the Auto road is PCG: the factor would cost 3.6e11 multiply-adds, past `ENVELOPE_FLOPS`, and the watch STOPS the
//!   study if it ever reports a factor (so a regression fails in seconds, not hours);
//! * the general road meshes it in at most 15,000 tetrahedra (SR1408's octree and SR1409's grade: 11,823 measured);
//! * the strain energy is above the plain bar's on the same road (removing material cannot stiffen it);
//! * the peak nodal von Mises within 5 mm of the hole is at least the net-section bending stress M c / I_net =
//!   100 N x 50 mm x 5 mm / ((10 − 4) 10³ / 12 mm⁴) = 50 MPa (SURE: beam theory on the net section, the hole's
//!   concentration only raises it). A plate-bending concentration bracket, (5 + 3ν) / (3 + ν) = 1.79 (Goodier 1936,
//!   recalled) toward 3 (Kirsch), on the net nominal 50 MPa, 89..150 MPa: RECALLED, DOES NOT MATCH, NOT USED (both the
//!   new mesh, 87.7 MPa, and SR1407's finer one, 86.4 MPa, read below its lower end; the floor above is what holds);
//! * the dev-profile wall time, printed with the machine's load, under a 120 s guard (twice the measured; not a
//!   benchmark: release measured 0.70 + 5.9 s).

use std::time::Instant;

use doc_core::{Limits, Solved, StudyOut, StudyStage, read, replay, solve_study_watched};
use fea_core::Road;

const LIM: Limits = Limits::new(50_000_000, 1 << 34);
const HEAD: &str = "vug-doc version=1 lin=1e-6 ang=1e-9\n";

fn rect(sk: &str, z: f64, x0: f64, y0: f64, x1: f64, y1: f64) -> String {
    format!(
        "sketch {sk} o=[0 0 {z}] z=[0 0 1] x=[1 0 0]\npoint {sk}a sketch={sk} x={x0} y={y0}\npoint {sk}b sketch={sk} x={x1} y={y0}\n\
         point {sk}c sketch={sk} x={x1} y={y1}\npoint {sk}d sketch={sk} x={x0} y={y1}\nline {sk}l1 sketch={sk} a={sk}a b={sk}b\n\
         line {sk}l2 sketch={sk} a={sk}b b={sk}c\nline {sk}l3 sketch={sk} a={sk}c b={sk}d\nline {sk}l4 sketch={sk} a={sk}d b={sk}a\n"
    )
}

/// The round hole r 2: a circle at (x 5, z 50) on the plane y = 11 (its sketch y is world z), cut down 12 through the bar.
pub const ROUND: &str = "sketch s2 o=[0 11 0] z=[0 -1 0] x=[1 0 0]\npoint s2p sketch=s2 x=5 y=50\ncircle s2o sketch=s2 centre=s2p r=2\n\
                         extrude hole sketch=s2 outer=s2o dir=[0 -1 0] length=12 as=cut into=bar\n";

fn doc(features: &str) -> String {
    format!(
        "{HEAD}{}extrude bar sketch=s1 outer=s1l1 dir=[0 0 1] length=100\n{features}material m1 of=bar lib=steel-s235\n\
         study t1 of=bar h=5 quarter=4\nsupport root study=t1 kind=fixed face=[extrude cap_start 0 0]\n\
         support side study=t1 kind=roller face=[swept extrude s1l4]\nload tip study=t1 face=[extrude cap_end 0 0] force=[0 -100 0]\n",
        rect("s1", 0.0, 0.0, 0.0, 10.0, 10.0)
    )
}

fn study(text: &str) -> StudyOut {
    let d = read(text).unwrap();
    assert_eq!(doc_core::write(&d), text, "the text as written");
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{}", r.failures.iter().map(|f| f.to_string()).collect::<Vec<_>>().join("\n"));
    r.studies[0].clone()
}

/// Solve, refusing to wait on a direct factor: the watch stops the study at the first factor progress.
fn solve(s: &StudyOut) -> Solved {
    solve_study_watched(s, LIM, brep_core::Tol::DEFAULT, &mut |p| p.stage != StudyStage::Factoring).unwrap_or_else(|e| panic!("{e}"))
}

fn peak_near_hole(out: &Solved) -> f64 {
    let m = out.mesh.mesh();
    (0..m.nodes.len()).filter(|&k| (45.0..=55.0).contains(&m.nodes[k].z)).map(|k| out.result.nodal_von_mises[k]).fold(0.0, f64::max)
}

#[test]
fn a_round_hole_through_the_document_solves_on_pcg_in_a_coarser_true_mesh() {
    let load = std::fs::read_to_string("/proc/loadavg").unwrap_or_default();
    let t = Instant::now();
    let mut plain = study(&doc(""));
    plain.sweep = None;
    // The plain bar's factor is small (7.3e8 multiply-adds): Auto takes the envelope there, as it should.
    let base = doc_core::solve_study(&plain, LIM, brep_core::Tol::DEFAULT).unwrap();
    let s = study(&doc(ROUND));
    assert!(s.sweep.is_none(), "a cut body: the general road");
    let out = solve(&s);
    let secs = t.elapsed().as_secs_f64();
    let tets = out.mesh.mesh().tets.len();
    let peak = peak_near_hole(&out);
    let net = 100.0 * 50.0 * 5.0 / (6.0 * 1000.0 / 12.0);
    println!(
        "round hole r 2 (h 5, quarter 4): {tets} tets, {} DOF, road {:?} {:?} ({} iterations, shift {}), energy {:.6} N mm ({:+.3} % over the plain bar), peak von Mises near the hole {peak:.3} MPa (the net-section floor {net} MPa; a recalled plate-bending bracket {:.0}..{:.0} MPa: recalled, does not match, not used)",
        out.result.cost.dofs,
        out.result.cost.road,
        out.result.cost.precond,
        out.result.cost.iterations,
        out.result.cost.shift,
        out.result.energy,
        100.0 * (out.result.energy / base.result.energy - 1.0),
        1.79 * net,
        3.0 * net
    );
    println!("dev-profile wall time, the plain bar and the round hole together: {secs:.1} s (load at start: {})", load.trim());
    assert_eq!(out.result.cost.road, Road::Pcg);
    assert!(tets <= 15_000, "SR1408's octree and SR1409's grade: {tets}");
    assert!(out.result.energy > base.result.energy, "removing material cannot stiffen the bar");
    assert!(peak >= net, "at least the net-section stress: {peak}");
    // FEA-PEAK-ESTIMATE (SR1429): its coarser mesh (h 10, quarter 2) is under the default automatic limit: checked by itself.
    println!("the peak: {:?}", out.peak.check);
    for w in out.peak.sentences() {
        println!("  {w}");
    }
    assert!(matches!(out.peak.check, fea_core::Check::Done { .. }), "the round hole checks its own peak");
    assert!(secs < 120.0, "a guard twice the measured, not a benchmark: {secs} s");
}
