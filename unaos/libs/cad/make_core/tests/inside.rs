// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! MAKE-TURN-INSIDE (LEDGER SR1966): programs written by hand that a boring bar or a drill on a lathe would spoil something with.

use core::f64::consts::{PI, TAU};
use make_core::*;

const MM: Tol = Tol { lin: 1e-6, ang: 1e-9 };

/// A bar of r 20 from -80 to 0; T1 a drill of 14, T2 a boring bar for holes from 11, its leading edge at `lead`.
fn lathe(lead: f64) -> Machine {
    let axis = |id, min, max| Axis { id, min, max, max_feed: 3000.0, max_accel: 500.0, rapid: 6000.0 };
    let tool = |number, kind, dc, sig, lf, ramp_deg| Tool { number, kind, dc, lf, apmx: 1.5, nof: 1, sig, ramp_deg, centre_cutting: None };
    Machine {
        kind: MachineKind::Lathe2,
        kinematics: Kinematics::Cartesian,
        axes: vec![axis(AxisId::X, -5.0, 120.0), axis(AxisId::Z, -300.0, 100.0)],
        power: Power { kind: PowerKind::Spindle, max: 3000.0, ask_above: 2500.0 },
        envelope: Aabb3 { min: Vec3::new(-5.0, 0.0, -300.0), max: Vec3::new(120.0, 0.0, 100.0) },
        safe_z: 50.0,
        units: Units::Mm,
        tools: vec![tool(1, ToolKind::Drill, 14.0, PI, 60.0, None), tool(2, ToolKind::Boring, 0.8, lead, 50.0, Some(11.0))],
        stock: Some(Stock { shape: StockShape::Cylinder { radius: 20.0, height: 80.0 }, origin: Vec3::new(0.0, 0.0, -80.0) }),
        fixtures: vec![],
        loaded: Some(1),
    }
}

/// A sleeve r 20 by 40, its hole r 8 for `deep` and r 7 past that.
fn sleeve(deep: f64) -> Vec<[Vec3; 3]> {
    let l = [[0.0, 20.0], [-40.0, 20.0], [-40.0, 7.0], [-deep, 7.0], [-deep, 8.0], [0.0, 8.0]];
    let n = 180;
    let at = |q: [f64; 2], k: usize| { let a = TAU * (k % n) as f64 / n as f64; Vec3::new(q[1] * a.cos(), q[1] * a.sin(), q[0]) };
    (0..l.len()).flat_map(|i| (0..n).map(move |k| (i, k))).flat_map(|(i, k)| {
        let (a, b) = (l[i], l[(i + 1) % l.len()]);
        let q = [at(a, k), at(b, k), at(b, k + 1), at(a, k + 1)];
        [[q[0], q[1], q[2]], [q[0], q[2], q[3]]]
    }).collect()
}

/// Drill to 42, then the bar's point through `way`, (z, x) and whether fast.
fn run(m: &Machine, deep: f64, way: &[(f64, f64, bool)]) -> Result<Checked, Refusal> {
    let mut p = make_core::inside::drill(42.0, 0.0, 1, 0.1, 800.0, m, MM).unwrap();
    p.moves.push(Move::ToolChange { tool: 2 });
    p.moves.push(Move::Spindle(Spin::Cw(1000.0)));
    p.moves.extend(way.iter().map(|&(z, x, fast)| {
        let to = Vec3::new(x, 0.0, z);
        if fast { Move::Rapid { to } } else { Move::Linear { to, feed: 100.0 } }
    }));
    let lim = Limits { cell: None, max_cells: 1 << 22, max_work: 1 << 40, part_err: 0.02, of: None };
    verify(&p, m, &Setup { chuck: 20.0, ..Setup::default() }, &sleeve(deep), &lim, MM)
}

#[test]
fn a_bar_that_would_spoil_something_is_refused() {
    let m = lathe(95.0);
    let good = [(2.0, 8.0, true), (-20.0, 8.0, false), (-19.8, 7.2, false), (2.0, 7.2, true)];
    let c = run(&m, 20.0, &good).unwrap();
    assert!((c.removed() / (PI * 49.0 * 42.0 + PI * 15.0 * 20.0) - 1.0).abs() < 0.01, "{}", c.removed());
    let with = |i: usize, q| { let mut w = good; w[i] = q; w };
    // Too wide by 0.1, and too deep by 0.1.
    assert!(matches!(run(&m, 20.0, &[(2.0, 8.1, true), (-20.0, 8.1, false)]), Err(Refusal::Gouge { deep, .. }) if deep > 0.05 && deep <= 0.12));
    assert!(matches!(run(&m, 19.9, &good), Err(Refusal::Gouge { deep, .. }) if deep > 0.05 && deep <= 0.12));
    // The bar behind the nose rubs a hole that is narrower at its mouth than where the nose cuts.
    let rub = [(9.0, 7.0, true), (-10.0, 7.0, false), (-20.0, 8.0, false)];
    let c = run(&m, 20.0, &rub).unwrap();
    assert!((c.removed() / (PI * 49.0 * 42.0 + PI * 15.0 * 20.0) - 1.0).abs() < 0.01, "{}", c.removed());
    // One that leans ahead of its nose is no tool here.
    assert!(lathe(60.0).tools[1].boring().is_none() && run(&lathe(60.0), 20.0, &good).is_err());
    // Fast into the metal by arithmetic; out of a cut fast, the wall still beside it.
    assert!(matches!(run(&m, 20.0, &with(1, (-20.0, 8.0, true))), Err(Refusal::RapidIntoStock { .. })));
    // So near the middle that the bar's back is in the other side.
    assert!(matches!(run(&m, 20.0, &[good[0], good[1], (-19.8, 5.0, false), (2.0, 5.0, true)]), Err(Refusal::BarTooWide { tool: 2, across, dmin, .. }) if across == 10.0 && dmin == 11.0));
    // Deeper than it is long.
    assert!(matches!(run(&m, 20.0, &[(2.0, 7.0, true), (-50.5, 7.0, false)]), Err(Refusal::TooDeepForTool { tool: 2, deep, lf, .. }) if deep == 50.5 && lf == 50.0));
    // A drill beside the centre line.
    let mut p = make_core::inside::drill(42.0, 0.0, 1, 0.1, 800.0, &m, MM).unwrap();
    for mv in &mut p.moves {
        if let Move::Rapid { to } | Move::Linear { to, .. } = mv { to.x = to.x.max(0.5); }
    }
    let mut bad = Vec::new();
    setup_check(&p, &m, &Setup { chuck: 20.0, ..Setup::default() }, MM, &mut bad);
    assert!(bad.contains(&Refusal::NotCheckable { what: "a drill off the centre" }), "{bad:?}");
}

/// MAKE-PART-OFF (SR1967): a blade past the centre, deeper than it reaches, into the part, and anything at all after it.
#[test]
fn a_blade_that_would_spoil_something_is_refused() {
    let mut m = lathe(95.0);
    m.tools.push(Tool { number: 3, kind: ToolKind::Parting, dc: 3.0, lf: 22.0, apmx: 22.0, nof: 1, sig: 0.0, ramp_deg: None, centre_cutting: None });
    m.loaded = Some(3);
    // The sleeve is 40 long, its bar held 20 at -80: the blade's corner on the chuck's side at -43.
    let run = |m: &Machine, way: &[(f64, f64, bool)]| {
        let mut p = Program::new(Units::Mm);
        p.moves.extend([Move::Lathe, Move::Spindle(Spin::Cw(600.0))]);
        p.moves.extend(way.iter().map(|&(z, x, fast)| {
            let to = Vec3::new(x, 0.0, z);
            if fast { Move::Rapid { to } } else { Move::Linear { to, feed: 30.0 } }
        }));
        let lim = Limits { cell: None, max_cells: 1 << 22, max_work: 1 << 40, part_err: 0.02, of: None };
        verify(&p, m, &Setup { chuck: 20.0, ..Setup::default() }, &sleeve(20.0), &lim, MM)
    };
    let good = [(-43.0, 21.0, true), (-43.0, -1.5, false), (-43.0, 21.0, true)];
    let c = run(&m, &good).unwrap();
    assert!((c.removed() / (PI * 400.0 * 3.0) - 1.0).abs() < 0.01, "{}", c.removed());
    // The solid middle of what came free is left on, and none of the bar.
    assert!((c.left() / (PI * (64.0 * 20.0 + 49.0 * 20.0)) - 1.0).abs() < 0.01, "{}", c.left());
    let at = |i: usize, q| { let mut w = good; w[i] = q; run(&m, &w) };
    assert!(matches!(at(1, (-43.0, -1.6, false)), Err(Refusal::PastCentre { past, .. }) if (past - 0.1).abs() < 1e-9));
    m.tools[2].lf = 21.0;
    assert!(matches!(run(&m, &good), Err(Refusal::TooDeepForTool { tool: 3, deep, .. }) if deep == 21.5));
    m.tools[2].lf = 22.0;
    assert!(matches!(run(&m, &[(-42.9, 21.0, true), (-42.9, -1.0, false)]), Err(Refusal::Gouge { deep, .. }) if deep > 0.05 && deep <= 0.12));
    assert!(matches!(run(&m, &[(-60.5, 21.0, true), (-60.5, -1.0, false)]), Err(Refusal::InChuck { .. })));
    let mut more = good.to_vec();
    more.extend([(-50.0, 21.0, true), (-50.0, 15.0, false)]);
    assert!(matches!(run(&m, &more), Err(Refusal::PartedOff { at: 6 })), "{:?}", run(&m, &more).err());
}
