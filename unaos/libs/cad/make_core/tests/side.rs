// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! MAKE-SIDES (LEDGER SR1964): what a later side starts from is what the sides before it left.

use make_core::*;

const T: Tol = Tol::DEFAULT;

fn axis(id: AxisId) -> Axis {
    Axis { id, min: -200.0, max: 200.0, max_feed: 3000.0, max_accel: 100.0, rapid: 6000.0 }
}

fn mill(lo: Vec3, hi: Vec3) -> Machine {
    let tool = |number, kind, dc, lf| Tool { number, kind, dc, lf, apmx: 0.0, nof: 2, sig: if kind == ToolKind::Drill { 2.0 } else { 0.0 }, ramp_deg: None, centre_cutting: Some(true) };
    Machine {
        kind: MachineKind::Mill3,
        kinematics: Kinematics::Cartesian,
        axes: vec![axis(AxisId::X), axis(AxisId::Y), axis(AxisId::Z)],
        power: Power { kind: PowerKind::Spindle, max: 24000.0, ask_above: 18000.0 },
        envelope: Aabb3 { min: Vec3::new(-100.0, -100.0, -100.0), max: Vec3::new(100.0, 100.0, 100.0) },
        safe_z: 50.0,
        units: Units::Mm,
        tools: vec![tool(1, ToolKind::FlatEnd, 6.0, 10.0), tool(2, ToolKind::FlatEnd, 6.0, 60.0), tool(3, ToolKind::Drill, 6.0, 60.0)],
        stock: Some(Stock { shape: StockShape::Box { size: hi - lo }, origin: lo }),
        fixtures: vec![],
        loaded: Some(1),
    }
}

fn block(lo: Vec3, hi: Vec3) -> Vec<[Vec3; 3]> {
    let v = |i: usize| Vec3::new(if i & 1 == 0 { lo.x } else { hi.x }, if i & 2 == 0 { lo.y } else { hi.y }, if i & 4 == 0 { lo.z } else { hi.z });
    let q = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]];
    q.iter().flat_map(|f| [[v(f[0]), v(f[1]), v(f[2])], [v(f[0]), v(f[2]), v(f[3])]]).collect()
}

fn limits() -> Limits {
    Limits { cell: Some(0.75), max_cells: 1 << 24, max_work: 1 << 36, part_err: 0.0, of: None }
}

fn prog(moves: Vec<Move>) -> Program {
    Program { units: Units::Mm, moves }
}

const STILL: Carry = Carry { o: Vec3::ZERO, x: Vec3 { x: 1.0, y: 0.0, z: 0.0 }, y: Vec3 { x: 0.0, y: 1.0, z: 0.0 }, z: Vec3 { x: 0.0, y: 0.0, z: 1.0 } };

/// A program cut in two where nothing is turned: the second half against what the first left is the whole, to the last bit but the sums'.
#[test]
fn a_side_that_is_not_turned_goes_on_where_the_one_before_stopped() {
    let (lo, hi) = (Vec3::ZERO, Vec3::new(40.0, 30.0, 14.0));
    let m = mill(lo, hi);
    let slot = |y: f64, z: f64| vec![Move::Rapid { to: Vec3::new(-10.0, y, 50.0) }, Move::Linear { to: Vec3::new(-10.0, y, z + 3.0), feed: 300.0 }, Move::Linear { to: Vec3::new(20.0, y, z), feed: 300.0 }, Move::Arc { to: Vec3::new(20.0, y + 8.0, z), centre: Vec2::new(20.0, y + 4.0), cw: false, feed: 300.0 }, Move::Rapid { to: Vec3::new(20.0, y + 8.0, 50.0) }];
    let (mut a, mut b) = (vec![Move::ToolChange { tool: 2 }], vec![Move::ToolChange { tool: 2 }]);
    a.extend(slot(8.0, 8.0));
    a.extend([Move::ToolChange { tool: 3 }, Move::Rapid { to: Vec3::new(32.0, 24.0, 50.0) }, Move::Linear { to: Vec3::new(32.0, 24.0, 7.0), feed: 100.0 }, Move::Rapid { to: Vec3::new(32.0, 24.0, 50.0) }]);
    b.extend(slot(11.0, 7.0));
    let part = block(lo, Vec3::new(40.0, 30.0, 5.0));
    let one = |p: &Program| verify(p, &m, &Setup::default(), &part, &limits(), T).expect("checked");
    let whole = one(&prog(a.iter().chain(&b).cloned().collect()));
    let (first, second) = (prog(a), prog(b));
    let before = [Before { program: &first, machine: &m, setup: &Setup::default(), to: STILL }];
    let said = ["as said".to_string()];
    let after = After { before: &before, said: &said };
    let c = verify_after(&second, &m, &Setup::default(), &after, &part, &limits(), T, &mut |_| true).expect("checked");
    let (x, y) = (one(&first).removed() + c.removed(), whole.removed());
    assert!((x - y).abs() < 1e-6 && (c.left() - whole.left()).abs() < 1e-6, "{x} {y}, {} {}", c.left(), whole.left());
    assert!(c.removed() < one(&second).removed() - 100.0, "the second alone would have had more to take");
    assert_eq!((c.unchecked()[0].as_str(), c.unchecked().len()), ("as said", whole.unchecked().len() + 1));
    // The forecast counts what is cut again.
    let work = |a: &After| forecast_after(&second, &m, &Setup::default(), a, &part, &limits(), T).expect("forecast").work;
    assert!(work(&after) > work(&After::default()));
    // With nothing said of the sides before, or a frame that stretches, it is not checked at all.
    let bad = |a: &After| verify_after(&second, &m, &Setup::default(), a, &part, &limits(), T, &mut |_| true).err();
    assert_eq!(bad(&After { before: &before, said: &[] }), Some(Refusal::NotCheckable { what: "a later side" }));
    let long = [Before { to: Carry { x: Vec3::new(1.1, 0.0, 0.0), ..STILL }, ..before[0] }];
    assert_eq!(bad(&After { before: &long, said: &said }), Some(Refusal::NotCheckable { what: "a later side" }));
}

/// The part laid on its side: the holder of the second side passes where the first took the metal away, and is stopped where it did not.
#[test]
fn a_holder_on_a_later_side_meets_what_the_first_left() {
    // Side a: a block 40 x 20 x 14; its end past x = 33 is milled off, all 14 high. The part ends at 30.
    let hi = Vec3::new(40.0, 20.0, 14.0);
    let a = mill(Vec3::ZERO, hi);
    let mut off = vec![Move::ToolChange { tool: 2 }];
    for x in [40.0, 36.0] {
        off.extend([Move::Rapid { to: Vec3::new(x, -30.0, 60.0) }, Move::Linear { to: Vec3::new(x, -30.0, 0.0), feed: 300.0 }, Move::Linear { to: Vec3::new(x, 50.0, 0.0), feed: 300.0 }, Move::Rapid { to: Vec3::new(x, 50.0, 60.0) }]);
    }
    // Side b: turned a quarter about x, the drawing's y up: b's (x, y, z) is a's (x, 14 - y, z).. as a's y = b's z and a's z = 14 - b's y.
    let to = Carry { o: Vec3::new(0.0, 0.0, 14.0), x: Vec3::new(1.0, 0.0, 0.0), y: Vec3::new(0.0, 0.0, -1.0), z: Vec3::new(0.0, 1.0, 0.0) };
    let b = mill(Vec3::ZERO, Vec3::new(40.0, 14.0, 20.0));
    // Tool 1 is 10 long: its tip at 8 brings a holder 20 wide down to 18, beside the block's end at x = 46.
    let near = prog(vec![Move::ToolChange { tool: 1 }, Move::Rapid { to: Vec3::new(46.0, -30.0, 60.0) }, Move::Linear { to: Vec3::new(46.0, -30.0, 8.0), feed: 300.0 }, Move::Linear { to: Vec3::new(46.0, 40.0, 8.0), feed: 300.0 }]);
    let s = Setup { holders: vec![Holder { tool: 1, stack: vec![Section { d0: 20.0, d1: 20.0, h: 30.0 }], shank: None }], ..Setup::default() };
    let part = block(Vec3::ZERO, Vec3::new(30.0, 14.0, 20.0));
    let said = ["as said".to_string()];
    let go = |p: &Program| {
        let before = [Before { program: p, machine: &a, setup: &Setup::default(), to }];
        verify_after(&near, &b, &s, &After { before: &before, said: &said }, &part, &limits(), T, &mut |_| true)
    };
    assert!(go(&prog(off.clone())).is_ok(), "{:?}", go(&prog(off.clone())).err());
    // One pass only takes it off to x = 37: the holder reaches 36.
    match go(&prog(off[..5].to_vec())) {
        Err(Refusal::HolderInMetal { at: 3, what: Above::Holder, part: false, x, z, .. }) => assert!(x > 34.0 && x < 38.0 && z > 17.0, "{x} {z}"),
        v => panic!("{v:?}"),
    }
}
