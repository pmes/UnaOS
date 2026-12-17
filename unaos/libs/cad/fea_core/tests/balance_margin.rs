// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-BALANCE-PCG-MARGIN (LEDGER SR1472): a converged PCG answer is never refused `Unbalanced` by rounding. The case
//! SR1469 measured: the L-bracket (legs 60, 10 thick, 20 deep; the top of the vertical leg fixed, 1000 N down on the
//! horizontal leg's end) at h 4, 20,460 DOF, on PCG + IC(0): its first answer misses the 1e-9 balance by 1.02e-9 and
//! was refused. Now it is solved once more at the stop / BALANCE_MARGIN and answers, balanced, and says so.

mod bench;
use bench::{T, extrude_sized, iso_fixture, lines, name_where};
use fea_core::{BALANCE_MARGIN, BALANCE_REL, Load, Precond, Road, Study, Support, run};
use geom_core::Vec3;
use sketch_core::Profile;

#[test]
fn balancemargin_the_bracket_answers_balanced_on_pcg() {
    let p = Profile { outer: lines(&[(0.0, 0.0), (60.0, 0.0), (60.0, 10.0), (10.0, 10.0), (10.0, 60.0), (0.0, 60.0)]), holes: vec![] };
    let m = extrude_sized(&p, 20.0, 4.0, None);
    assert_eq!(3 * m.nodes.len(), 20_460, "the mesh SR1469 measured");
    let mat = iso_fixture();
    let mut s = Study::new(&m, &mat, T);
    s.supports = vec![Support::Fixed { face: name_where(&m, |x| x.y == 60.0) }];
    s.loads = vec![Load::Force { face: name_where(&m, |x| x.x == 60.0), total: Vec3::new(0.0, -1000.0, 0.0) }];
    s.road = Road::Pcg;
    s.precond = Precond::Ic0;
    let r = run(&s).expect("a converged PCG answer is not refused by rounding");
    assert!(r.cost.rebalanced, "this case's first answer misses the balance: the re-solve answered");
    assert_eq!((r.cost.road, BALANCE_MARGIN), (Road::Pcg, 10.0));
    let b = &r.balance;
    let fscale = 1000.0;
    assert!((b.applied_force + b.reaction_force).mag() / fscale <= BALANCE_REL, "balanced to the stated tolerance");
    assert!(r.cost.residual <= s.pcg_rel_tol / BALANCE_MARGIN, "the re-solve's stop: {}", r.cost.residual);
    // The same study on the envelope road: the same answer to the tolerance.
    let mut e = s.clone();
    e.road = Road::Envelope;
    let re = run(&e).unwrap();
    assert!(!re.cost.rebalanced);
    assert!(((r.energy - re.energy) / re.energy).abs() < 1e-8, "{} {}", r.energy, re.energy);
    println!("bracket 20,460 DOF: PCG re-solve {} iterations, residual {:.2e}; energy {} (envelope {})", r.cost.iterations, r.cost.residual, r.energy, re.energy);
}
