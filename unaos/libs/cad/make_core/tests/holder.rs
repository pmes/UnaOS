// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! MAKE-HOLDER (LEDGER SR1963): the tool's holder and the spindle's nose held against the clamps and against the metal there is.

use make_core::*;

const T: Tol = Tol::DEFAULT;
const H: f64 = 0.75;
/// What the check says it needs between two bodies to tell them apart: a cell's diagonal.
const CLEAR: f64 = 1.7320508075688772 * H;

fn axis(id: AxisId) -> Axis {
    Axis { id, min: -200.0, max: 200.0, max_feed: 3000.0, max_accel: 100.0, rapid: 6000.0 }
}

/// A 6 mm tool 10 long (1) and one 40 long (2) over a block from 0 to `hi`.
fn mill(hi: Vec3) -> Machine {
    let tool = |number, lf| Tool { number, kind: ToolKind::FlatEnd, dc: 6.0, lf, apmx: 0.0, nof: 2, sig: 0.0, ramp_deg: None, centre_cutting: Some(true) };
    Machine {
        kind: MachineKind::Mill3,
        kinematics: Kinematics::Cartesian,
        axes: vec![axis(AxisId::X), axis(AxisId::Y), axis(AxisId::Z)],
        power: Power { kind: PowerKind::Spindle, max: 24000.0, ask_above: 18000.0 },
        envelope: Aabb3 { min: Vec3::new(-100.0, -100.0, -100.0), max: Vec3::new(100.0, 100.0, 100.0) },
        safe_z: 50.0,
        units: Units::Mm,
        tools: vec![tool(1, 10.0), tool(2, 40.0)],
        stock: Some(Stock { shape: StockShape::Box { size: hi }, origin: Vec3::ZERO }),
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
    Limits { cell: Some(H), max_cells: 1 << 24, max_work: 1 << 36, part_err: 0.0, of: None }
}

fn sec(d0: f64, d1: f64, h: f64) -> Section {
    Section { d0, d1, h }
}

fn held(tool: u32, stack: Vec<Section>, nose: Vec<Section>) -> Setup {
    Setup { holders: vec![Holder { tool, stack, shank: None }], nose, ..Setup::default() }
}

fn prog(moves: Vec<Move>) -> Program {
    Program { units: Units::Mm, moves }
}

/// THE SECOND ROAD, sharing nothing with the lattice: the least distance between a stack on a tool `lf` long and the block, from the plain
/// shapes: the stack as discs a hundredth of a millimetre apart, at a thousand places along the way; a disc against a box by the plan
/// distance from its middle to the box's plan and by the height between them. Not more than 0.02 over the true one.
fn gap(stack: &[Section], lf: f64, way: &[Vec3], lo: Vec3, hi: Vec3) -> f64 {
    let mut least = f64::INFINITY;
    for w in way.windows(2) {
        for i in 0..=1000 {
            let c = w[0] + (w[1] - w[0]) * (i as f64 / 1000.0);
            let (dx, dy) = ((lo.x - c.x).max(c.x - hi.x).max(0.0), (lo.y - c.y).max(c.y - hi.y).max(0.0));
            let off = (dx * dx + dy * dy).sqrt();
            let mut z = c.z + lf;
            for s in stack {
                let n = (s.h / 0.01).ceil() as usize;
                // Only the discs near the block's heights can be nearest.
                for k in 0..=n {
                    let t = k as f64 / n as f64;
                    let (r, at) = (0.5 * (s.d0 + (s.d1 - s.d0) * t), z + s.h * t);
                    let up = (lo.z - at).max(at - hi.z).max(0.0);
                    let out = (off - r).max(0.0);
                    least = least.min((up * up + out * out).sqrt());
                    if at > hi.z + 5.0 {
                        break;
                    }
                }
                z += s.h;
            }
        }
    }
    least
}

/// One way past the block, `g` clear of it by the drawing.
fn past(kind: &str, g: f64, hi: Vec3) -> (Vec<Section>, Vec<Vec3>) {
    let z = hi.z - 14.0; // the holder's foot 4 under the block's top
    let cyl = vec![sec(20.0, 20.0, 30.0)];
    let p = Vec3::new;
    let x = hi.x + 10.0 + g;
    match kind {
        // Along the wall, straight down beside it, down a slope toward it, and round toward it, nearest at the end.
        "along" => (cyl, vec![p(x, -30.0, z), p(x, 45.0, z)]),
        "down" => (cyl, vec![p(x, 10.0, 40.0), p(x, 10.0, z)]),
        "slope" => (cyl, vec![p(80.0, 3.0, 30.0), p(x, 10.0, z)]),
        // The holder's flat underside over the top.
        "over" => (cyl, vec![p(60.0, 10.0, hi.z - 10.0 + g), p(20.0, 10.0, hi.z - 10.0 + g)]),
        // A cone leaning 45 degrees past the block's edge: at the edge's height it is 8 + 2 * 4 wide.
        _ => {
            let x = hi.x + 8.0 + g * 2f64.sqrt();
            (vec![sec(8.0, 28.0, 10.0), sec(28.0, 28.0, 20.0)], vec![p(x, -30.0, z), p(x, 45.0, z)])
        }
    }
}

fn run(kind: &str, g: f64, hi: Vec3) -> Result<Checked, Refusal> {
    let (stack, way) = past(kind, g, hi);
    let by = gap(&stack, 10.0, &way, Vec3::ZERO, hi);
    assert!(g < 0.0 && by < 0.02 || (by - g).abs() < 0.03, "{kind}: planted {g}, by the plain shapes {by}");
    // The way over the top cuts a groove: the part lies under it.
    let part = if kind == "over" { Vec3::new(hi.x, hi.y, hi.z - 10.5) } else { hi };
    let mut mv = vec![Move::Rapid { to: Vec3::new(way[0].x, way[0].y, 60.0) }];
    mv.extend(way.iter().map(|q| Move::Linear { to: *q, feed: 300.0 }));
    verify(&prog(mv), &mill(hi), &Setup { under: 5.0, ..held(1, stack, vec![]) }, &block(Vec3::ZERO, part), &limits(), T)
}

/// The lattice stands on the block's low corner, so blocks of other sizes put their walls and tops at other places in a cell.
#[test]
fn a_touch_is_never_missed_and_a_clearance_over_the_figure_is_let_by() {
    let mut early = 0;
    for kind in ["along", "down", "slope", "over", "cone"] {
        for i in 0..5 {
            for k in 0..3 {
                let hi = Vec3::new(40.0 + H * (i as f64 + 0.013) / 5.0, 20.0, 14.0 + H * (k as f64 + 0.017) / 3.0);
                for g in [-1e-3, -0.1, -2.0] {
                    match run(kind, g, hi) {
                        Err(Refusal::HolderInMetal { tool: 1, what: Above::Holder, part: true, clear, .. }) => assert!((clear - CLEAR).abs() < 1e-9, "{clear}"),
                        // Down onto the top: the tool's length says it first, by arithmetic.
                        Err(Refusal::TooDeepForTool { .. }) if kind == "over" => {}
                        v => panic!("{kind} {hi:?}: a touch of {g} was let by: {v:?}"),
                    }
                }
                // At an edge the lattice's distances run short, and it needs a quarter more.
                let sure = if kind == "cone" { 1.25 * CLEAR } else { CLEAR } + 0.01;
                assert!(run(kind, sure, hi).is_ok(), "{kind} {hi:?}: {:?}", run(kind, sure, hi).err());
                early += run(kind, 0.4 * CLEAR, hi).is_err() as u32;
            }
        }
    }
    // A fast move beside the wall is held as a cutting one is.
    let (hi, fast) = (Vec3::new(40.0, 20.0, 14.0), |x: f64| prog(vec![Move::Rapid { to: Vec3::new(x, -30.0, 0.0) }, Move::Rapid { to: Vec3::new(x, 45.0, 0.0) }]));
    let go = |x: f64| verify(&fast(x), &mill(hi), &held(1, vec![sec(20.0, 20.0, 30.0)], vec![]), &block(Vec3::ZERO, hi), &limits(), T);
    assert!(matches!(go(49.99), Err(Refusal::HolderInMetal { at: 1, .. })), "{:?}", go(49.99));
    assert!(go(50.0 + CLEAR + 0.01).is_ok());
    assert!(early > 20, "under the figure it is not sure, and refuses: {early}");
}

/// The metal is what is left at that moment: the same way is let by once a longer tool has taken the metal there, and not before; and what
/// is met is named: what is still to come off, or the part.
#[test]
fn the_metal_is_what_is_left_when_the_holder_comes() {
    let hi = Vec3::new(40.0, 20.0, 14.0);
    let m = mill(hi);
    // The part ends at x = 30; the holder of tool 1 comes to x = 36.
    let setup = Setup { under: 5.0, holders: vec![Holder { tool: 1, stack: vec![sec(20.0, 20.0, 30.0)], shank: None }, Holder { tool: 2, stack: vec![sec(20.0, 20.0, 30.0)], shank: None }], nose: vec![], ..Setup::default() };
    let at = |t: u32, x: f64, z: f64| {
        vec![Move::ToolChange { tool: t }, Move::Rapid { to: Vec3::new(x, -30.0, 60.0) }, Move::Linear { to: Vec3::new(x, -30.0, z), feed: 300.0 }, Move::Linear { to: Vec3::new(x, 50.0, z), feed: 300.0 }, Move::Rapid { to: Vec3::new(x, 50.0, 60.0) }]
    };
    let clear: Vec<Move> = [40.0, 36.0].iter().flat_map(|x| at(2, *x, 0.0)).collect();
    let near = at(1, 46.0, 0.0);
    let part = block(Vec3::ZERO, Vec3::new(30.0, 20.0, 14.0));
    let go = |mv: Vec<Move>, part: &[[Vec3; 3]]| verify(&prog(mv), &m, &setup, part, &limits(), T);
    let both = |a: &Vec<Move>, b: &Vec<Move>| a.iter().chain(b).cloned().collect::<Vec<_>>();
    assert!(go(both(&clear, &near), &part).is_ok(), "{:?}", go(both(&clear, &near), &part).err());
    match go(both(&near, &clear), &part) {
        Err(Refusal::HolderInMetal { at: 3, tool: 1, what: Above::Holder, part: false, x, z, .. }) => assert!(x > 35.0 && z > 9.0, "{x} {z}"),
        v => panic!("{v:?}"),
    }
    // Were that end the part's own, it says so.
    assert!(matches!(go(near.clone(), &block(Vec3::ZERO, hi)), Err(Refusal::HolderInMetal { part: true, .. })));
    // Without the holder stated nothing is looked at, and the answer says that.
    let c = verify(&prog(near.clone()), &m, &Setup { under: 5.0, ..Setup::default() }, &part, &limits(), T).expect("nothing stated");
    assert!(c.unchecked().iter().any(|w| w == "the tool's holder and the spindle's nose are not checked: only the tool itself, as long as its lf="));
}

/// The nose stands on the holder, and is said to be the nose; the forecast counts both; what is stated is no longer among what was not
/// checked, tool by tool.
#[test]
fn the_nose_stands_on_the_holder_and_what_is_stated_is_checked() {
    let hi = Vec3::new(40.0, 20.0, 14.0);
    let m = mill(hi);
    let part = block(Vec3::ZERO, hi);
    let way = |x: f64| prog(vec![Move::Rapid { to: Vec3::new(x, -40.0, 60.0) }, Move::Linear { to: Vec3::new(x, -40.0, 0.0), feed: 300.0 }, Move::Linear { to: Vec3::new(x, 60.0, 0.0), feed: 300.0 }]);
    // Tip at 0, tool to 10, holder to 12 and 12 wide, the nose from 12 and 60 wide: only the nose reaches the block from x = 60.
    let (h, n) = (vec![sec(12.0, 12.0, 2.0)], vec![sec(60.0, 60.0, 50.0)]);
    let go = |s: &Setup, x: f64| verify(&way(x), &m, &Setup { under: 5.0, ..s.clone() }, &part, &limits(), T);
    assert!(matches!(go(&held(1, h.clone(), n.clone()), 60.0), Err(Refusal::HolderInMetal { at: 2, tool: 1, what: Above::Nose, .. })));
    let said = |s: &Setup, x: f64| go(s, x).expect("checked").unchecked().iter().find(|w| w.contains("nose")).cloned().expect("said");
    assert_eq!(said(&held(1, h.clone(), n.clone()), 80.0), "the holders are taken to be the shapes the document says, each standing where its tool's lf= ends, and the spindle's nose the shape it says on top of them; nothing above the nose is checked");
    assert_eq!(said(&held(1, h.clone(), vec![]), 60.0), "the spindle's nose is not stated, so it is not checked; the holders are taken to be the shapes the document says, each standing where its tool's lf= ends");
    // A holder for a tool that is not the one that moves.
    assert_eq!(said(&held(2, h.clone(), n.clone()), 60.0), "no holder is stated for tool 1, so its holder and the spindle's nose over it are not checked; the holders are taken to be the shapes the document says, each standing where its tool's lf= ends");
    let work = |s: &Setup| forecast(&way(46.0), &m, s, &part, &limits(), T).expect("forecast").work;
    assert!(work(&Setup::default()) < work(&held(1, h.clone(), vec![])) && work(&held(1, h.clone(), vec![])) < work(&held(1, h, n)));
}

/// The clamps are held by arithmetic, exactly on a clamp's side: a thousandth on either side of it, for the holder and for the nose.
#[test]
fn a_clamp_is_met_by_arithmetic_and_the_shapes_are_judged() {
    let mut m = mill(Vec3::new(40.0, 20.0, 12.0));
    m.fixtures = vec![Fixture { name: "clamp".into(), keepout: vec![Aabb3 { min: Vec3::new(-20.0, 0.0, 0.0), max: Vec3::new(-10.0, 20.0, 25.0) }] }];
    // Tip at 13: the tool to 23, the holder 20 wide to 26, the nose 40 wide from there.
    let way = |x: f64, z: f64| prog(vec![Move::Rapid { to: Vec3::new(x, 10.0, 60.0) }, Move::Linear { to: Vec3::new(x, 10.0, z), feed: 300.0 }]);
    let first = |s: &Setup, x: f64, z: f64| {
        let mut v = Vec::new();
        setup_check(&way(x, z), &m, s, T, &mut v);
        v.into_iter().next()
    };
    let (h, n) = (vec![sec(16.0, 20.0, 3.0)], vec![sec(40.0, 40.0, 50.0)]);
    let s = held(1, h.clone(), n);
    assert_eq!(first(&s, -0.001, 13.0), Some(Refusal::HolderHitsFixture { at: 1, tool: 1, what: Above::Holder, fixture: "clamp".into() }));
    assert_eq!(first(&s, 0.001, 13.0), None);
    // Lower, the nose comes down beside it: at a tip of 11.999 its foot is at 24.999.
    assert_eq!(first(&s, 9.999, 11.999), Some(Refusal::HolderHitsFixture { at: 1, tool: 1, what: Above::Nose, fixture: "clamp".into() }));
    assert_eq!(first(&s, 9.999, 12.001), None);
    assert_eq!(first(&s, 10.001, 11.999), None);
    assert_eq!(first(&Setup::default(), -0.001, 13.0), None, "unstated, not looked at");
    // Round an arc: the arc's own box, as for the tool.
    let arc = prog(vec![Move::Rapid { to: Vec3::new(30.0, 10.0, 60.0) }, Move::Linear { to: Vec3::new(30.0, 10.0, 13.0), feed: 300.0 }, Move::Arc { to: Vec3::new(-0.001, 10.0, 13.0), centre: Vec2::new(14.9995, 10.0), cw: false, feed: 300.0 }]);
    let mut v = Vec::new();
    setup_check(&arc, &m, &s, T, &mut v);
    assert_eq!(v, vec![Refusal::HolderHitsFixture { at: 2, tool: 1, what: Above::Holder, fixture: "clamp".into() }]);
    // Shapes that are none, two for one tool, one for no tool, and a machine that has no holder here.
    let bad = |s: Setup| first(&s, 50.0, 40.0);
    assert_eq!(bad(held(1, vec![sec(0.0, 20.0, 5.0)], vec![])), Some(Refusal::BadParameter { what: "a section of a holder or a nose" }));
    assert_eq!(bad(held(1, vec![], vec![])), Some(Refusal::BadParameter { what: "a section of a holder or a nose" }));
    assert_eq!(bad(held(9, h.clone(), vec![])), Some(Refusal::UnknownTool { at: 0, tool: 9 }));
    let mut two = held(1, h.clone(), vec![]);
    two.holders.push(two.holders[0].clone());
    assert_eq!(bad(two), Some(Refusal::BadParameter { what: "two holders for one tool" }));
    m.kind = MachineKind::Fdm3;
    let mut v = Vec::new();
    setup_check(&way(50.0, 40.0), &m, &held(1, h, vec![]), T, &mut v);
    assert_eq!(v, vec![Refusal::BadParameter { what: "a holder on this machine" }]);
}

/// MAKE-REACH (SR1969): a tool whose flutes end 8 above its tip, 12 long, in a block 40 deep. Its holder is as slim as it is.
#[test]
fn a_short_tool_works_deep_where_there_is_room_and_not_in_a_slot_of_its_own_width() {
    let hi = Vec3::new(60.0, 60.0, 40.0);
    let mut m = mill(hi);
    m.tools[0].lf = 12.0;
    m.tools[1] = Tool { dc: 12.0, lf: 60.0, ..m.tools[1] };
    let long = |x: f64| vec![Move::Rapid { to: Vec3::new(x, 15.0, 60.0) }, Move::Linear { to: Vec3::new(x, 15.0, 10.0), feed: 300.0 }, Move::Linear { to: Vec3::new(x, 45.0, 10.0), feed: 300.0 }, Move::Rapid { to: Vec3::new(x, 45.0, 60.0) }];
    // The wide tool clears x 14 to 46, y 9 to 51, down to 10; the short one cuts a groove 4 deeper down its middle.
    let mut room = vec![Move::ToolChange { tool: 2 }];
    room.extend([20.0, 25.0, 30.0, 35.0, 40.0].iter().flat_map(|x| long(*x)));
    let short = vec![Move::ToolChange { tool: 1 }, Move::Rapid { to: Vec3::new(30.0, 20.0, 60.0) }, Move::Linear { to: Vec3::new(30.0, 20.0, 6.0), feed: 300.0 }, Move::Linear { to: Vec3::new(30.0, 40.0, 6.0), feed: 300.0 }, Move::Rapid { to: Vec3::new(30.0, 40.0, 60.0) }];
    let part = block(Vec3::ZERO, Vec3::new(60.0, 60.0, 5.0));
    let with = |shank: Option<Shank>| Setup { holders: vec![Holder { tool: 1, stack: vec![sec(6.0, 6.0, 60.0)], shank }], ..Setup::default() };
    let lim = Limits { cell: Some(0.75), ..limits() };
    let go = |mv: &[&Vec<Move>], s: &Setup| verify(&prog(mv.iter().flat_map(|v| v.iter().cloned()).collect()), &m, s, &part, &lim, T);
    let shank = Some(Shank { flutes: 8.0, d: 6.0 });
    let c = go(&[&room, &short], &with(shank)).expect("there is room");
    // The groove by its own sum: 6 wide, 4 deep, 20 long and a round at each end; and the pocket's 32 by 42 by 30 less its corners.
    let pi = core::f64::consts::PI;
    let want = 4.0 * (6.0 * 20.0 + 9.0 * pi) + 30.0 * (32.0 * 42.0 - (4.0 - pi) * 36.0);
    assert!((c.removed() / want - 1.0).abs() < 0.01, "{} of {want}", c.removed());
    // The same groove with nothing cleared: the flutes are 8 long and the shank rubs in the slot they cut.
    match go(&[&short], &with(shank)) {
        Err(Refusal::HolderInMetal { tool: 1, what: Above::Shank, clear, .. }) => assert!((clear - CLEAR).abs() < 1e-9),
        v => panic!("{v:?}"),
    }
    // With no shank stated nothing has changed: no deeper than the tool is long, holder or none.
    for s in [with(None), Setup::default()] {
        assert!(matches!(go(&[&room, &short], &s), Err(Refusal::TooDeepForTool { tool: 1, lf: 12.0, .. })));
    }
    // A shank that is none.
    for (flutes, d) in [(12.0, 6.0), (0.0, 6.0), (8.0, 0.0)] {
        assert_eq!(go(&[&room, &short], &with(Some(Shank { flutes, d }))).err(), Some(Refusal::BadParameter { what: "a shank" }));
    }
}

/// The shank does not cut: past the block's side with the flutes 0.6 into it and a slim shank well clear, what comes off is as high as the
/// flutes, and not as the tool.
#[test]
fn a_shank_takes_nothing_off() {
    let hi = Vec3::new(40.0, 20.0, 14.0);
    let mut m = mill(hi);
    m.tools[0].lf = 20.0;
    let x = hi.x + 2.4;
    let way = prog(vec![Move::Rapid { to: Vec3::new(x, -30.0, 2.0) }, Move::Linear { to: Vec3::new(x, 50.0, 2.0), feed: 300.0 }]);
    let s = |shank| Setup { holders: vec![Holder { tool: 1, stack: vec![sec(6.0, 6.0, 40.0)], shank }], ..Setup::default() };
    let go = |shank| verify(&way, &m, &s(shank), &block(Vec3::ZERO, Vec3::new(39.0, 20.0, 14.0)), &limits(), T).expect("clear").removed();
    let (short, whole) = (go(Some(Shank { flutes: 8.0, d: 1.5 })), go(None));
    assert!((short / (0.6 * 20.0 * 8.0) - 1.0).abs() < 0.03, "{short}");
    assert!((whole / (0.6 * 20.0 * 12.0) - 1.0).abs() < 0.03, "{whole}");
}
