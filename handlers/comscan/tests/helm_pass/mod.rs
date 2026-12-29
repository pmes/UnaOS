// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// COMSCAN-VERDICT-SEALED (LEDGER SR10576): the one place where Comscan's tests get a pass. It is Helm's own answer to make_core's own
// review of the program on the machine; a program that machine refuses gets none, and the test that asked for it ends here.

use helm::machine::{Approved, Policy, Verdict, approve, gate};
use make_core::{Machine, Program, Tol, review};

/// Helm's verdict on `p` for `m` when "una" has approved that very program: a pass, or the test fails with what Helm said instead.
#[track_caller]
pub fn pass_for(p: &Program, m: &Machine) -> Verdict {
    let mut known = Approved::default();
    approve(&mut known, p.digest(), "una", 1);
    let said = gate(&review(p, m, Tol::DEFAULT), &Policy::default(), &known);
    assert!(said.is_pass(), "Helm gives no pass for this program on this machine: {said:?}");
    said
}
