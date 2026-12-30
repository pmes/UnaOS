// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU Lesser General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU Lesser General Public License for more details.

//! The gate-invariant test battery for the machine gate (VUGHELM, LEDGER SR475).
//!
//! Every invariant G1–G10 from `helm::machine`'s module doc gets its own named test below. Every job is a program make_core's real
//! `verify` passed (HELM-CHECKED, LEDGER SR1962), on a mill in make_core's own test fixture shape: there is no other way to have one.
//! G9 reviews one program on two machines (VUG-HELM-BIND-MACHINE, LEDGER SR498).

use helm::machine::{Approved, Checked, Level, Policy, Verdict, approve, gate};
use make_core::{
    Aabb3, Ask, Axis, AxisId, Fixture, Kinematics, Limits, Machine, MachineKind, Move, Power, PowerKind, Program, Refusal,
    Setup, Spin, Stock, StockShape, Tol, Tool, ToolKind, Units, Vec3, review, verify,
};

const T: Tol = Tol::DEFAULT;
const LEVELS: [Level; 3] = [Level::Never, Level::Ask, Level::Pass];

fn axis(id: AxisId, min: f64, max: f64) -> Axis {
    Axis { id, min, max, max_feed: 3000.0, max_accel: 100.0, rapid: 6000.0 }
}

/// make_core's test mill: spindle asks above 18000 rpm, tools 1 (drill) and 2 (flat end), a vise jaw keep-out.
fn mill() -> Machine {
    Machine {
        kind: MachineKind::Mill3,
        kinematics: Kinematics::Cartesian,
        axes: vec![axis(AxisId::X, -50.0, 200.0), axis(AxisId::Y, -50.0, 200.0), axis(AxisId::Z, -50.0, 60.0)],
        power: Power { kind: PowerKind::Spindle, max: 24000.0, ask_above: 18000.0 },
        envelope: Aabb3 { min: Vec3::new(-20.0, -20.0, -20.0), max: Vec3::new(100.0, 100.0, 50.0) },
        safe_z: 5.0,
        units: Units::Mm,
        tools: vec![
            Tool { number: 1, kind: ToolKind::Drill, dc: 3.0, lf: 30.0, apmx: 3.0, nof: 2, sig: 2.0944, ramp_deg: None, centre_cutting: None },
            Tool { number: 2, kind: ToolKind::FlatEnd, dc: 4.0, lf: 20.0, apmx: 2.0, nof: 3, sig: 0.0, ramp_deg: None, centre_cutting: Some(true) },
        ],
        stock: Some(Stock { shape: StockShape::Box { size: Vec3::new(50.0, 50.0, 10.0) }, origin: Vec3::new(0.0, 0.0, -10.0) }),
        fixtures: vec![Fixture {
            name: "vise jaw".to_string(),
            keepout: vec![Aabb3 { min: Vec3::new(60.0, 0.0, -10.0), max: Vec3::new(70.0, 50.0, 10.0) }],
        }],
        loaded: Some(1),
    }
}

fn prog(moves: Vec<Move>) -> Program {
    let mut p = Program::new(Units::Mm);
    p.moves = moves;
    p
}

/// A short slot at 10000 rpm (below the ask threshold): no refusal, the one FirstRun ask.
fn safe(x_end: f64) -> Program {
    prog(vec![
        Move::Spindle(Spin::Cw(10000.0)),
        Move::Rapid { to: Vec3::new(20.0, 20.0, 5.0) },
        Move::Linear { to: Vec3::new(20.0, 20.0, -1.0), feed: 100.0 },
        Move::Linear { to: Vec3::new(x_end, 20.0, -1.0), feed: 600.0 },
        Move::Rapid { to: Vec3::new(x_end, 20.0, 5.0) },
        Move::Spindle(Spin::Off),
    ])
}

/// The same slot after a tool change to 2 at 20000 rpm: FirstRun, ToolChange at 0, PowerAbove at 1.
fn busy() -> Program {
    let mut moves = vec![Move::ToolChange { tool: 2 }, Move::Spindle(Spin::Cw(20000.0))];
    moves.extend(safe(30.0).moves.into_iter().skip(1));
    prog(moves)
}

/// A rapid outside the envelope: one refusal, plus its FirstRun ask.
fn bad() -> Program {
    prog(vec![Move::Rapid { to: Vec3::new(150.0, 0.0, 20.0) }])
}

/// The document every program here is made for.
const OF: u64 = 7;

/// The finished part under every slot here: the stock from 2 under its top down.
fn part() -> Vec<[Vec3; 3]> {
    let v = |i: usize| Vec3::new(if i & 1 == 0 { 0.0 } else { 50.0 }, if i & 2 == 0 { 0.0 } else { 50.0 }, if i & 4 == 0 { -10.0 } else { -2.0 });
    let q = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]];
    q.iter().flat_map(|f| [[v(f[0]), v(f[1]), v(f[2])], [v(f[0]), v(f[2]), v(f[3])]]).collect()
}

fn checked_for(p: &Program, m: &Machine, of: Option<u64>) -> Result<Checked, Refusal> {
    verify(p, m, &Setup::default(), &part(), &Limits { cell: Some(1.0), max_cells: 1 << 24, max_work: 1 << 34, part_err: 0.0, of }, T)
}

fn checked(p: &Program) -> Checked {
    checked_for(p, &mill(), Some(OF)).expect("checked")
}

/// What the check of `p` did not look at, as it is asked.
fn not(p: &Program) -> Ask {
    checked(p).review().asks.last().cloned().expect("asked")
}

/// `p`'s own digest and its list's, approved.
fn agreed(ps: &[&Program]) -> Approved {
    let mut a = Approved::default();
    for p in ps {
        approve(&mut a, p.digest(), "peter", 1);
        let Ask::NotChecked { digest, .. } = not(p) else { panic!("the last ask is what was not checked") };
        approve(&mut a, digest, "peter", 1);
    }
    a
}

/// The program and the machine a pass names; None for every other answer.
fn named(v: &Verdict) -> Option<(u64, u64)> {
    v.pass().map(|p| (p.digest(), p.machine()))
}

fn every_policy() -> Vec<Policy> {
    let mut v = Vec::new();
    for first_run in LEVELS {
        for tool_change in LEVELS {
            for power_above in LEVELS {
                v.push(Policy { first_run, tool_change, power_above });
            }
        }
    }
    v
}

// ---------------------------------------------------------------------------
// G1 — refusal-wins: a check that is not of this document is Refuse under every policy, approved or not; and what the machine cannot
// do never comes as far as the gate.
// ---------------------------------------------------------------------------
#[test]
fn g1_a_refusal_cannot_be_passed_by_any_policy() {
    // The program that leaves the machine's reach: `verify` does not make a `Checked` of it, and the gate takes nothing else.
    let p = bad();
    assert!(matches!(review(&p, &mill(), T).refusals[..], [Refusal::OutsideEnvelope { at: 0, .. }]));
    assert!(matches!(checked_for(&p, &mill(), Some(OF)), Err(Refusal::OutsideEnvelope { at: 0, .. })));
    // A good one checked for the document as it was, for another, or for none.
    let p = safe(30.0);
    let approved = agreed(&[&p]);
    let policies = every_policy();
    assert_eq!(policies.len(), 27);
    let none = checked_for(&p, &mill(), None).expect("checked");
    let was = checked(&p);
    for pol in &policies {
        for a in [&Approved::default(), &approved] {
            for (job, of) in [(&was, OF + 1), (&none, OF), (&none, 0)] {
                match gate(job, of, pol, a) {
                    Verdict::Refuse { refusals, .. } => assert_eq!(refusals, vec![Refusal::CheckStale]),
                    v => panic!("{pol:?} let a refusal through as {v:?}"),
                }
            }
        }
    }
    assert!(gate(&was, OF, &Policy::default(), &approved).is_pass(), "for its own document it passes");
}

// ---------------------------------------------------------------------------
// G2 — first-run remembered: an approved digest passes; a changed program asks again.
// ---------------------------------------------------------------------------
#[test]
fn g2_an_approved_digest_passes_and_a_changed_program_does_not() {
    let pol = Policy::default();
    let mut approved = Approved::default();
    let p = safe(30.0);
    let r = checked(&p);
    assert_eq!(gate(&r, OF, &pol, &approved), Verdict::Ask(vec![Ask::FirstRun { digest: p.digest() }, not(&p)]));
    assert!(approve(&mut approved, p.digest(), "peter", 1_000));
    assert_eq!(gate(&r, OF, &pol, &approved), Verdict::Ask(vec![not(&p)]), "the program approved, the list is still asked");
    let approved = agreed(&[&p]);
    assert_eq!(named(&gate(&r, OF, &pol, &approved)), Some((p.digest(), mill().digest())));
    // The same program reviewed again still passes.
    assert!(gate(&checked(&safe(30.0)), OF, &pol, &approved).is_pass());
    // One move changed: a new digest, asked again.
    let q = safe(31.0);
    assert_ne!(p.digest(), q.digest());
    assert_eq!(gate(&checked(&q), OF, &pol, &approved), Verdict::Ask(vec![Ask::FirstRun { digest: q.digest() }, not(&q)]));
}

// ---------------------------------------------------------------------------
// G3 — never-by-name: an ask at Level::Never refuses, carrying the ask.
// ---------------------------------------------------------------------------
#[test]
fn g3_never_refuses_the_ask_by_name() {
    let pol = Policy { tool_change: Level::Never, ..Policy::default() };
    let p = busy();
    let r = checked(&p);
    assert_eq!(
        gate(&r, OF, &pol, &Approved::default()),
        Verdict::Refuse { refusals: vec![], never: vec![Ask::ToolChange { at: 0, tool: 2 }] }
    );
    // Approval of the digests does not lift a Never.
    assert!(matches!(gate(&r, OF, &pol, &agreed(&[&p])), Verdict::Refuse { .. }));
    // Beside a refusal, both are named.
    let pol = Policy { first_run: Level::Never, ..Policy::default() };
    assert_eq!(
        gate(&r, OF + 1, &pol, &Approved::default()),
        Verdict::Refuse { refusals: vec![Refusal::CheckStale], never: vec![Ask::FirstRun { digest: p.digest() }] }
    );
}

// ---------------------------------------------------------------------------
// G4 — pass-level drops: an ask at Level::Pass is not asked.
// ---------------------------------------------------------------------------
#[test]
fn g4_pass_level_drops_the_ask() {
    let pol = Policy { first_run: Level::Pass, tool_change: Level::Pass, power_above: Level::Pass };
    assert_eq!(gate(&checked(&busy()), OF, &pol, &Approved::default()), Verdict::Ask(vec![not(&busy())]), "and what was not checked still is");
    assert_eq!(named(&gate(&checked(&busy()), OF, &pol, &agreed(&[&busy()]))), Some((busy().digest(), mill().digest())));
    let pol = Policy { tool_change: Level::Pass, ..Policy::default() };
    let p = busy();
    assert_eq!(
        gate(&checked(&p), OF, &pol, &Approved::default()),
        Verdict::Ask(vec![
            Ask::FirstRun { digest: p.digest() },
            Ask::PowerAbove { at: 1, value: 20000.0, threshold: 18000.0 },
            not(&p),
        ])
    );
}

// ---------------------------------------------------------------------------
// G5 — default asks all, in review order.
// ---------------------------------------------------------------------------
#[test]
fn g5_the_default_policy_asks_every_ask_in_order() {
    let p = busy();
    let r = checked(&p);
    assert_eq!(
        gate(&r, OF, &Policy::default(), &Approved::default()),
        Verdict::Ask(vec![
            Ask::FirstRun { digest: p.digest() },
            Ask::ToolChange { at: 0, tool: 2 },
            Ask::PowerAbove { at: 1, value: 20000.0, threshold: 18000.0 },
            not(&p),
        ])
    );
}

// ---------------------------------------------------------------------------
// G6 — approval is per digest only: ToolChange and PowerAbove are asked every run.
// ---------------------------------------------------------------------------
#[test]
fn g6_an_approval_never_drops_a_tool_change_or_a_power_ask() {
    let p = busy();
    let approved = agreed(&[&p]);
    assert_eq!(
        gate(&checked(&p), OF, &Policy::default(), &approved),
        Verdict::Ask(vec![
            Ask::ToolChange { at: 0, tool: 2 },
            Ask::PowerAbove { at: 1, value: 20000.0, threshold: 18000.0 },
        ])
    );
}

// ---------------------------------------------------------------------------
// G7 — approve is idempotent: one record per digest, the first person kept.
// ---------------------------------------------------------------------------
#[test]
fn g7_approve_is_idempotent() {
    let d = safe(30.0).digest();
    let mut approved = Approved::default();
    assert!(approve(&mut approved, d, "peter", 10));
    assert!(!approve(&mut approved, d, "una", 20));
    assert_eq!(approved.digests.len(), 1);
    assert_eq!(approved.digests[0].who, "peter");
    assert_eq!(approved.digests[0].when_us, 10);
    assert!(approved.covers(d));
    assert!(!approved.covers(d ^ 1));
}

// ---------------------------------------------------------------------------
// G8 — a pass names its program (VUG-HELM-BIND, SR489): the digest of the program reviewed; the digest of the program reviewed.
// ---------------------------------------------------------------------------
#[test]
fn g8_a_pass_names_the_program_it_passed() {
    let pol = Policy::default();
    let (p, q) = (safe(30.0), safe(31.0));
    assert_ne!(p.digest(), q.digest());
    let approved = agreed(&[&p, &q]);
    // The same asks on two programs: each pass names its own program, and the two passes differ.
    let (vp, vq) = (gate(&checked(&p), OF, &pol, &approved), gate(&checked(&q), OF, &pol, &approved));
    assert_eq!(named(&vp), Some((p.digest(), mill().digest())));
    assert_eq!(named(&vq), Some((q.digest(), mill().digest())));
    assert_ne!(vp, vq, "a pass for one program is not a pass for another");
    // A pass at the all-Pass levels still names the program it was issued for.
    let all = Policy { first_run: Level::Pass, tool_change: Level::Pass, power_above: Level::Pass };
    let b = busy();
    assert_eq!(named(&gate(&checked(&b), OF, &all, &agreed(&[&b]))), Some((b.digest(), mill().digest())));
}

// ---------------------------------------------------------------------------
// G9 — a pass names its machine (VUG-HELM-BIND-MACHINE, SR498): the same program passed on two machines is two passes;
// the machine's identity ignores its setup and state.
// ---------------------------------------------------------------------------

/// A 100 mm desktop router: the mill's tools and spindle, a smaller envelope that still holds the `safe` slot.
fn router() -> Machine {
    Machine {
        axes: vec![axis(AxisId::X, -10.0, 110.0), axis(AxisId::Y, -10.0, 110.0), axis(AxisId::Z, -30.0, 40.0)],
        envelope: Aabb3 { min: Vec3::new(0.0, 0.0, -20.0), max: Vec3::new(100.0, 100.0, 30.0) },
        ..mill()
    }
}

#[test]
fn g9_a_pass_names_the_machine_it_passed() {
    let (a, b) = (mill(), router());
    assert_ne!(a.digest(), b.digest(), "two machines, two identities");
    let p = safe(30.0);
    let approved = agreed(&[&p]);
    let on = |m: &Machine| checked_for(&p, m, Some(OF)).expect("checked");
    let (ra, rb) = (on(&a), on(&b));
    assert_eq!((ra.review().machine, rb.review().machine), (a.digest(), b.digest()), "the review names the machine it was made for");
    let pol = Policy::default();
    let (va, vb) = (gate(&ra, OF, &pol, &approved), gate(&rb, OF, &pol, &approved));
    assert_eq!(named(&va), Some((p.digest(), a.digest())));
    assert_eq!(named(&vb), Some((p.digest(), b.digest())));
    assert_ne!(va, vb, "a pass for one machine is not a pass for another");

    // The setup and the state are not the machine: the identity holds through them.
    let mut set = mill();
    set.stock = None;
    set.fixtures.clear();
    set.loaded = None;
    set.safe_z = 10.0;
    set.power.ask_above = 20000.0;
    assert_eq!(set.digest(), a.digest(), "stock, fixtures, loaded tool, safe Z and the ask threshold are not identity");
    // The identity is: an envelope, a tool or the power axis changed is another machine.
    let mut env = mill();
    env.envelope.max.x = 90.0;
    assert_ne!(env.digest(), a.digest());
    let mut tool = mill();
    tool.tools[1].dc = 6.0;
    assert_ne!(tool.digest(), a.digest());
    let mut power = mill();
    power.power.kind = PowerKind::Laser;
    assert_ne!(power.digest(), a.digest());
}

// ---------------------------------------------------------------------------
// G10 — what was not checked is asked (HELM-CHECKED, SR1962): no policy drops it, and only that very list approved for that very
// program does.
// ---------------------------------------------------------------------------
#[test]
fn g10_what_was_not_checked_is_asked_until_that_very_list_is_approved() {
    let p = safe(30.0);
    let job = checked(&p);
    let Ask::NotChecked { digest, what } = not(&p) else { panic!("asked") };
    assert_eq!(what, job.unchecked());
    assert!(what.len() >= 4 && what.iter().any(|w| w.contains("clamping holds")), "{what:?}");
    let mut program = Approved::default();
    approve(&mut program, p.digest(), "peter", 1);
    for pol in &every_policy() {
        let v = gate(&job, OF, pol, &program);
        assert!(!v.is_pass(), "{pol:?}");
        if let Verdict::Ask(asks) = v {
            assert!(asks.contains(&not(&p)), "{pol:?}");
        }
    }
    // The clamp taken out of the document: the same moves, one sentence more that nothing was checked against it.
    let mut bare = mill();
    bare.fixtures.clear();
    let longer = checked_for(&p, &bare, Some(OF)).expect("checked");
    assert_eq!(longer.program().digest(), p.digest());
    assert_eq!(longer.unchecked().len(), what.len() + 1);
    let approved = agreed(&[&p]);
    assert!(approved.covers(digest) && gate(&job, OF, &Policy::default(), &approved).is_pass());
    match gate(&longer, OF, &Policy::default(), &approved) {
        Verdict::Ask(asks) => assert!(matches!(&asks[..], [Ask::NotChecked { what, .. }] if what == longer.unchecked()), "{asks:?}"),
        v => panic!("an approval of the shorter list let the longer one by: {v:?}"),
    }
    // The same list for another program is another approval.
    let q = safe(31.0);
    assert_eq!(checked(&q).unchecked(), job.unchecked());
    let mut other = approved.clone();
    approve(&mut other, q.digest(), "peter", 2);
    assert_eq!(gate(&checked(&q), OF, &Policy::default(), &other), Verdict::Ask(vec![not(&q)]));
    // A list as long, letter for letter, with other figures in it: a check on a lattice half as fine.
    let fine = verify(&p, &mill(), &Setup::default(), &part(), &Limits { cell: Some(0.5), max_cells: 1 << 24, max_work: 1 << 34, part_err: 0.0, of: Some(OF) }, T).expect("checked");
    let sizes = |c: &Checked| c.unchecked().iter().map(String::len).collect::<Vec<_>>();
    assert!(sizes(&fine) == sizes(&job) && fine.unchecked() != job.unchecked(), "{:?}", fine.unchecked());
    assert!(!gate(&fine, OF, &Policy::default(), &approved).is_pass());
}
