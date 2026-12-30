// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// COMSCAN-VERDICT-SEALED (LEDGER SR10576): the one place where Comscan's tests get a pass. It is Helm's own answer to make_core's own
// check of the program on the machine (HELM-CHECKED, SR1962: Helm takes no less); a program that check or that machine refuses gets none,
// and the test that asked for it ends here.

use helm::machine::{Approved, Checked, Policy, Verdict, approve, gate};
use make_core::{Ask, Limits, Machine, Move, Program, Setup, Stock, StockShape, Tol, Vec3, verify};

/// The document every program here is made for.
const OF: u64 = 7;

/// `p` checked on `m`. The programs of these tests are for the wire and cut nothing: the stock is a 10 mm block beside them (none goes
/// left of -10) and 1 mm under their lowest point, and it is the finished part too. A stock is no part of a machine's identity.
#[track_caller]
fn checked(p: &Program, m: &Machine) -> Checked {
    let low = p.moves.iter().filter_map(|v| match v {
        Move::Rapid { to } | Move::Linear { to, .. } | Move::Arc { to, .. } => Some(to.z),
        _ => None,
    });
    let origin = Vec3::new(-30.0, 0.0, low.fold(0.0, f64::min) - 11.0);
    let mut on = m.clone();
    on.stock = Some(Stock { shape: StockShape::Box { size: Vec3::new(10.0, 10.0, 10.0) }, origin });
    assert_eq!(on.digest(), m.digest(), "the same machine, with a block on it");
    let v = |i: usize| origin + Vec3::new((i & 1) as f64, (i >> 1 & 1) as f64, (i >> 2) as f64) * 10.0;
    let faces = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]];
    let part: Vec<_> = faces.iter().flat_map(|f| [[v(f[0]), v(f[1]), v(f[2])], [v(f[0]), v(f[2]), v(f[3])]]).collect();
    let limits = Limits { cell: Some(1.0), max_cells: 1 << 20, max_work: 1 << 30, part_err: 0.0, of: Some(OF) };
    let c = verify(p, &on, &Setup::default(), &part, &limits, Tol::DEFAULT);
    c.unwrap_or_else(|why| panic!("make_core refuses this program on this machine: {why:?}"))
}

/// Helm's verdict on `p` for `m` when "una" has approved that very program and what its check did not look at: a pass, or the test fails
/// with what Helm said instead.
#[track_caller]
pub fn pass_for(p: &Program, m: &Machine) -> Verdict {
    let job = checked(p, m);
    let mut known = Approved::default();
    approve(&mut known, p.digest(), "una", 1);
    for ask in &job.review().asks {
        if let Ask::NotChecked { digest, .. } = ask {
            approve(&mut known, *digest, "una", 1);
        }
    }
    let said = gate(&job, OF, &Policy::default(), &known);
    assert!(said.is_pass(), "Helm gives no pass for this program on this machine: {said:?}");
    said
}
