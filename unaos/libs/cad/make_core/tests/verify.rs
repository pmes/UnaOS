// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! MAKE-VERIFY (LEDGER SR1955): a program held against its setup and its finished part.

use make_core::*;

const T: Tol = Tol::DEFAULT;

fn axis(id: AxisId) -> Axis {
    Axis { id, min: -200.0, max: 200.0, max_feed: 3000.0, max_accel: 100.0, rapid: 6000.0 }
}

fn tool(number: u32, kind: ToolKind, dc: f64) -> Tool {
    let sig = if kind == ToolKind::Drill { 118.0f64.to_radians() } else { 0.0 };
    Tool { number, kind, dc, lf: 30.0, apmx: 3.0, nof: 2, sig, ramp_deg: None, centre_cutting: None }
}

fn mill(lo: Vec3, hi: Vec3) -> Machine {
    Machine {
        kind: MachineKind::Mill3,
        kinematics: Kinematics::Cartesian,
        axes: vec![axis(AxisId::X), axis(AxisId::Y), axis(AxisId::Z)],
        power: Power { kind: PowerKind::Spindle, max: 24000.0, ask_above: 18000.0 },
        envelope: Aabb3 { min: Vec3::new(-100.0, -100.0, -100.0), max: Vec3::new(100.0, 100.0, 100.0) },
        safe_z: 50.0,
        units: Units::Mm,
        tools: vec![tool(1, ToolKind::FlatEnd, 6.0), tool(2, ToolKind::BallEnd, 6.0), tool(3, ToolKind::Drill, 6.0)],
        stock: Some(Stock { shape: StockShape::Box { size: hi - lo }, origin: lo }),
        fixtures: vec![],
        loaded: Some(1),
    }
}

/// A closed box, its triangles facing out.
fn block(lo: Vec3, hi: Vec3) -> Vec<[Vec3; 3]> {
    let v = |i: usize| Vec3::new(if i & 1 == 0 { lo.x } else { hi.x }, if i & 2 == 0 { lo.y } else { hi.y }, if i & 4 == 0 { lo.z } else { hi.z });
    let q = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]];
    q.iter().flat_map(|f| [[v(f[0]), v(f[1]), v(f[2])], [v(f[0]), v(f[2]), v(f[3])]]).collect()
}

fn limits() -> Limits {
    Limits { cell: Some(0.75), max_cells: 1 << 24, max_work: 1 << 34, part_err: 0.0, of: None }
}

fn prog(moves: Vec<Move>) -> Program {
    Program { units: Units::Mm, moves }
}

/// The nick `g` deep of one kind, the part and the path moved by `s` in the stock.
fn nick(kind: &str, g: f64, s: Vec3) -> (Program, Machine, Vec<[Vec3; 3]>) {
    let (lo, hi) = (Vec3::new(0.0, 0.0, 0.0) + s, Vec3::new(20.0, 20.0, 6.0) + s);
    // The stock stands still, the part moves in it: the lattice stands on the stock.
    let mut m = mill(Vec3::new(-8.0, -8.0, 0.0), Vec3::new(30.0, 30.0, 12.0));
    m.tools[0].centre_cutting = Some(true); // what is asked here is the part, not the way in
    let at = |x: f64, y: f64, z: f64| Vec3::new(x, y, z) + s;
    let (t, path) = match kind {
        "face" => (1, vec![at(-3.0, 10.0, 6.0 - g), at(23.0, 10.0, 6.0 - g)]),
        "wall" => (1, vec![at(-3.0 + g, -4.0, 2.0), at(-3.0 + g, 24.0, 2.0)]),
        "edge" => (1, vec![at(-3.0 + g, -4.0, 6.0 - g), at(-3.0 + g, 24.0, 6.0 - g)]),
        "ball" => (2, vec![at(-3.0, 10.0, 6.0 - g), at(23.0, 10.0, 6.0 - g)]),
        "point" => (3, vec![at(10.0, 10.0, 6.0 - g)]),
        // The disc's rim, on the corner's diagonal, `g` past the corner; its floor `g` under the top.
        _ => {
            let c = -(3.0 - g) / 2f64.sqrt();
            (1, vec![at(c, -7.0, 6.0 - g), at(c, c, 6.0 - g)])
        }
    };
    let mut mv = vec![Move::ToolChange { tool: t }, Move::Rapid { to: Vec3::new(path[0].x, path[0].y, 50.0) }];
    mv.extend(path.iter().map(|q| Move::Linear { to: *q, feed: 300.0 }));
    (prog(mv), m, block(lo, hi))
}

fn seen(kind: &str, g: f64, s: Vec3, l: &Limits) -> bool {
    let (p, m, part) = nick(kind, g, s);
    match verify(&p, &m, &Setup::default(), &part, l, T) {
        Err(Refusal::Gouge { deep, .. }) => {
            assert!(deep <= g + 1e-6, "{kind}: said {deep}, cut {g}");
            true
        }
        // The steps into the metal beside the part are not what is asked here.
        Ok(_) => false,
        Err(e) => panic!("{kind} {g} {s:?}: {e:?}"),
    }
}

#[test]
#[ignore = "measures"]
fn measure_what_is_seen() {
    let l = limits();
    let h = 0.75;
    for kind in ["face", "wall", "edge", "ball", "point", "corner"] {
        let mut worst = 0.0f64;
        for i in 0..5 {
            for j in 0..(if matches!(kind, "point" | "corner") { 5 } else { 1 }) {
                for k in 0..5 {
                    let s = Vec3::new(h * (i as f64 + 0.013) / 5.0, h * (j as f64 + 0.021) / 5.0, h * (k as f64 + 0.017) / 5.0);
                    let (mut a, mut b) = (0.0, 3.0 * h);
                    while b - a > 0.01 * h {
                        let c = 0.5 * (a + b);
                        if seen(kind, c, s, &l) { b = c } else { a = c }
                    }
                    worst = worst.max(b / h);
                }
            }
        }
        println!("{kind}: seen from {worst:.3} of a cell, whatever the phase");
    }
}

/// A nick at the figure said is seen whatever the lattice's phase; under it, some phase does not see it. Into a face the figure is
/// [`Checked::sees_face`], at an edge or a corner [`Checked::sees`].
#[test]
fn a_gouge_just_over_the_figure_is_seen_and_one_just_under_is_not() {
    let (l, h) = (limits(), 0.75);
    let (p, m, part) = nick("face", 0.0, Vec3::ZERO);
    let ok = verify(&p, &m, &Setup::default(), &part, &l, T).expect("a cut on the face itself is no gouge");
    assert!((ok.sees_face() - 7.51e-4).abs() < 1e-12, "{}", ok.sees_face());
    assert!((ok.sees() - 0.45).abs() < 1e-12, "{}", ok.sees());
    assert!(ok.unchecked()[0].contains("0.001 mm") && ok.unchecked()[0].contains("0.45 mm"), "{}", ok.unchecked()[0]);
    let mut missed = [0; 2];
    for i in 0..4 {
        for k in 0..4 {
            let s = Vec3::new(h * (i as f64 + 0.013) / 4.0, h * (k as f64 + 0.021) / 4.0, h * (k as f64 + 0.017) / 4.0);
            for kind in ["face", "wall"] {
                assert!(seen(kind, 7.6e-4, s, &l), "{kind} {s:?}");
                assert!(!seen(kind, 7.4e-4, s, &l), "{kind} {s:?}");
            }
            for (n, kind) in ["edge", "corner"].iter().enumerate() {
                assert!(seen(kind, 0.4501, s, &l), "{kind} {s:?}");
                missed[n] += !seen(kind, 0.25, s, &l) as u32;
            }
        }
    }
    assert!(missed.iter().all(|n| *n > 0), "a third of a cell is missed at some phase: {missed:?}");
}

/// The block 20 x 20 x 6 cut out of a block 8 wider all round, whole depth, over a spoil board 1 thick.
fn cut_out() -> (Program, Machine, Vec<[Vec3; 3]>) {
    let (lo, hi) = (Vec3::ZERO, Vec3::new(20.0, 20.0, 6.0));
    let m = mill(lo - Vec3::new(8.0, 8.0, 0.0), hi + Vec3::new(8.0, 8.0, 0.0));
    let profile = vec![Vec2::new(0.0, 0.0), Vec2::new(20.0, 0.0), Vec2::new(20.0, 20.0), Vec2::new(0.0, 20.0)];
    let op = Op::Contour { profile, top: 6.0, depth: 6.0, side: Side::Outside, tool: 1, feeds: Feeds { feed: 600.0, plunge: 120.0, rpm: 9000.0 } };
    let p = generate(&op, &m, T).expect("contour");
    (p, m, block(lo, hi))
}

#[test]
fn a_contour_that_starts_in_the_stock_goes_down_along_its_ring() {
    let (p, m, part) = cut_out();
    // Two passes of 3 mm at 1 in 20: no move goes straight down but into what is cut already.
    let mut at = Vec3::ZERO;
    let mut floor = 6.0;
    let mut ramps = 0;
    for mv in &p.moves {
        if let Move::Linear { to, .. } = mv {
            let (dx, dz) = (((to.x - at.x).powi(2) + (to.y - at.y).powi(2)).sqrt(), at.z - to.z);
            if dx < 1e-9 {
                assert!(to.z >= floor - 1e-9, "straight down to {} with metal from {floor}", to.z);
            } else if dz > 1e-9 {
                assert!((dz / dx - 0.05).abs() < 1e-9, "{}", dz / dx);
                ramps += 1;
            }
        }
        if let Move::Rapid { to } | Move::Linear { to, .. } | Move::Arc { to, .. } = mv {
            if matches!(mv, Move::Rapid { .. }) && at.z < 40.0 && ramps > 0 {
                floor = floor.min(at.z);
            }
            at = *to;
        }
    }
    assert!(ramps >= 2, "{ramps}");
    let c = verify(&p, &m, &Setup::default(), &part, &Limits { cell: Some(0.5), ..limits() }, T).expect("checked");
    // The slot: the ring 3 mm out, 6 wide: (20 + 12)^2 less the four corners' (4 - pi) 36 / 4, less the block.
    let want = (32.0 * 32.0 - (4.0 - core::f64::consts::PI) * 36.0 - 400.0) * 6.0;
    assert!((c.removed() / want - 1.0).abs() < 0.01, "removed {} of {want}", c.removed());
    // What it leaves on: the stock less the part less the slot.
    let left = (36.0 * 36.0 - 400.0) * 6.0 - want;
    assert!((c.left() / left - 1.0).abs() < 0.03, "left {} of {left}", c.left());
    // A tool said to cut at its centre plunges as before.
    let mut cc = m.clone();
    cc.tools[0].centre_cutting = Some(true);
    let profile = vec![Vec2::new(0.0, 0.0), Vec2::new(20.0, 0.0), Vec2::new(20.0, 20.0), Vec2::new(0.0, 20.0)];
    let op = Op::Contour { profile, top: 6.0, depth: 6.0, side: Side::Outside, tool: 1, feeds: Feeds { feed: 600.0, plunge: 120.0, rpm: 9000.0 } };
    let q = generate(&op, &cc, T).expect("contour");
    assert_eq!(q.moves.len(), 2 * (8 + 2) + 3);
    // Without a stock nothing says where the metal is: today's program, plunge and all, and no check passes it.
    let mut bare = m.clone();
    bare.stock = None;
    assert_eq!(generate(&op, &bare, T).expect("contour"), q);
    assert_eq!(verify(&q, &bare, &Setup::default(), &part, &limits(), T).err(), Some(Refusal::NotCheckable { what: "no stock" }));
    // And the plunge itself is refused of the tool that cannot.
    assert!(matches!(verify(&q, &m, &Setup::default(), &part, &limits(), T), Err(Refusal::PlungeInMetal { tool: 1, .. })));
}

/// The length and the time of every timed move, by a sum of its own: chords of a thousandth of a turn, and each axis' limit held by
/// stepping the speed up and down.
#[test]
fn the_length_and_the_time_by_a_second_sum() {
    let (p, m, part) = cut_out();
    let c = verify(&p, &m, &Setup::default(), &part, &limits(), T).expect("checked");
    let mut at: Option<Vec3> = None;
    let (mut length, mut time) = (0.0, 0.0);
    for mv in &p.moves {
        let (to, v) = match mv {
            Move::Rapid { to } => (*to, 6000.0 / 60.0),
            Move::Linear { to, feed } | Move::Arc { to, feed, .. } => (*to, feed / 60.0),
            _ => continue,
        };
        let Some(a) = at.replace(to) else { continue };
        let l = match mv {
            Move::Arc { centre, .. } => {
                let r = ((a.x - centre.x).powi(2) + (a.y - centre.y).powi(2)).sqrt();
                let chord = ((a.x - to.x).powi(2) + (a.y - to.y).powi(2)).sqrt();
                2.0 * r * (chord / (2.0 * r)).asin() // every arc here is a quarter turn
            }
            _ => ((a.x - to.x).powi(2) + (a.y - to.y).powi(2) + (a.z - to.z).powi(2)).sqrt(),
        };
        if l < 1e-6 {
            continue;
        }
        // The limit along the move: 100 mm/s2 and the rapid rate on every axis, by the axis that takes the largest share.
        let share = if matches!(mv, Move::Arc { .. }) { 1.0 } else { ((a.x - to.x).abs()).max((a.y - to.y).abs()).max((a.z - to.z).abs()) / l };
        let (acc, top) = (100.0 / share, if matches!(mv, Move::Rapid { .. }) { v / share } else { v });
        // Stepped: half the move, from rest.
        let (mut x, mut s, mut t, dt) = (0.0f64, 0.0f64, 0.0f64, 2e-5);
        while x < 0.5 * l {
            let n = (s + acc * dt).min(top);
            x += 0.5 * (s + n) * dt;
            s = n;
            t += dt;
        }
        time += 2.0 * t;
        length += l;
    }
    assert!((c.stats().time_s / time - 1.0).abs() < 1e-3, "said {} s, stepped {time} s", c.stats().time_s);
    // Two flat laps of 80 + 6 pi; two ramps of 60 along the plan, each finished to a whole lap (its rounds flattened); the ways down and up.
    let lap = 80.0 + 6.0 * core::f64::consts::PI;
    let slant = 60.0 * (1.0 + 0.05f64 * 0.05).sqrt();
    let ways = 44.0 + 47.0 + (50.0 - 3.0) + 50.0;
    // A ramped lap's rounds are gone round outside, four steps to a quarter: 8 r tan(pi / 16) for r pi / 2.
    let round = 4.0 * (24.0 * (core::f64::consts::PI / 16.0).tan() - 1.5 * core::f64::consts::PI);
    let want = 2.0 * lap + 2.0 * (slant + lap - 60.0 + round) + ways;
    assert!((length - want).abs() < 1e-3, "{length} against {want}");
}

#[test]
fn the_setup_is_refused_by_arithmetic() {
    let (_, m, part) = cut_out();
    let set = |u: f64| Setup { under: u, chuck: 0.0, ..Setup::default() };
    let hole = |x: f64, z: f64| prog(vec![Move::ToolChange { tool: 3 }, Move::Rapid { to: Vec3::new(x, 10.0, 50.0) }, Move::Linear { to: Vec3::new(x, 10.0, z), feed: 60.0 }]);
    let first = |p: &Program, s: Setup| {
        let mut v = Vec::new();
        setup_check(p, &m, &s, T, &mut v);
        v.into_iter().next()
    };
    // A 6 mm drill's point is 1.8026 long: to clear a hole through to the floor it must pass it by that.
    let through = hole(24.5, -1.8026);
    assert_eq!(first(&through, set(0.0)), Some(Refusal::BelowFloor { at: 2, past: 1.8026, under: 0.0 }));
    assert_eq!(first(&through, set(1.5)), Some(Refusal::BelowFloor { at: 2, past: 1.8026, under: 1.5 }));
    assert_eq!(first(&through, set(2.0)), None);
    // Free under the stock is not free beside it.
    assert_eq!(first(&hole(26.0, -1.0), set(2.0)), Some(Refusal::BesideStock { at: 2, past: 1.0 }));
    // Longer than the tool: 30 of tool, 36 of cut.
    assert_eq!(first(&hole(10.0, -30.0), set(40.0)), Some(Refusal::TooDeepForTool { at: 2, tool: 3, deep: 36.0, lf: 30.0 }));
    // The same through verify, before any lattice is made.
    let small = Limits { max_cells: 1, ..limits() };
    assert_eq!(verify(&through, &m, &set(0.0), &part, &small, T).err(), Some(Refusal::BelowFloor { at: 2, past: 1.8026, under: 0.0 }));
}

#[test]
fn what_cannot_be_checked_is_refused_never_passed() {
    let (p, m, part) = cut_out();
    let go = |part: &[[Vec3; 3]], l: Limits| verify(&p, &m, &Setup::default(), part, &l, T).err();
    let f = forecast(&p, &m, &Setup::default(), &part, &limits(), T).expect("forecast");
    // 36 / 0.75 and 6 / 0.75 cells, a node in the middle of each, and three beyond at each end.
    assert_eq!(f.nodes, (48 + 6) * (48 + 6) * (8 + 6));
    assert_eq!(go(&part, Limits { max_cells: f.nodes - 1, ..limits() }), Some(Refusal::CheckTooLarge { needs: f.nodes, max: f.nodes - 1 }));
    assert_eq!(go(&part, Limits { max_work: f.work - 1, ..limits() }), Some(Refusal::CheckTooLarge { needs: f.work, max: f.work - 1 }));
    assert_eq!(go(&part, Limits { max_cells: f.nodes, max_work: f.work, ..limits() }), None);
    assert_eq!(go(&part[..11], limits()), Some(Refusal::NotCheckable { what: "part not closed" }));
    assert_eq!(go(&[], limits()), Some(Refusal::NotCheckable { what: "no part" }));
    assert_eq!(go(&block(Vec3::ZERO, Vec3::new(20.0, 20.0, 6.5)), limits()), Some(Refusal::PartOutsideStock { by: 0.5 }));
    // A fast move through the stock below the machine's safe height is refused by arithmetic, and one a low safe height lets by, by the cut.
    let mut low = m.clone();
    low.safe_z = 1.0;
    let fast = prog(vec![Move::Rapid { to: Vec3::new(-20.0, -5.0, 3.0) }, Move::Rapid { to: Vec3::new(40.0, -5.0, 3.0) }]);
    assert_eq!(verify(&fast, &low, &Setup::default(), &part, &limits(), T).err(), Some(Refusal::RapidCuts { at: 1, tool: 1 }));
}
