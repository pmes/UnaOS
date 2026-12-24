// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! MAKE-TURN (LEDGER SR1959): turning the outside of a round part. The path is held against the part here by distances this file works out
//! for itself, and the metal taken off by Pappus.

use core::f64::consts::{PI, TAU};
use make_core::gcode::{self, Dialect};
use make_core::lathe::{Turn, turn};
use make_core::*;

const MM: Tol = Tol { lin: 1e-6, ang: 1e-9 };

/// A lathe with a bar of radius `r` that stands from `back` to `front`, a general tool (T1: nose 0.4, 95 and 32 degrees) and a pointed one
/// (T2: nose 0.2, 72.5 each side).
fn lathe(r: f64, back: f64, front: f64) -> Machine {
    let axis = |id, min, max| Axis { id, min, max, max_feed: 3000.0, max_accel: 500.0, rapid: 6000.0 };
    let tool = |number, dc, sig, ramp| Tool { number, kind: ToolKind::Turning, dc, lf: 25.0, apmx: 2.0, nof: 1, sig, ramp_deg: Some(ramp), centre_cutting: None };
    Machine {
        kind: MachineKind::Lathe2,
        kinematics: Kinematics::Cartesian,
        axes: vec![axis(AxisId::X, -5.0, 120.0), axis(AxisId::Z, -300.0, 100.0)],
        power: Power { kind: PowerKind::Spindle, max: 3000.0, ask_above: 2500.0 },
        envelope: Aabb3 { min: Vec3::new(-5.0, 0.0, -300.0), max: Vec3::new(120.0, 0.0, 100.0) },
        safe_z: 50.0,
        units: Units::Mm,
        tools: vec![tool(1, 0.8, 95.0, 32.0), tool(2, 0.4, 72.5, 72.5)],
        stock: Some(Stock { shape: StockShape::Cylinder { radius: r, height: front - back }, origin: Vec3::new(0.0, 0.0, back) }),
        fixtures: vec![],
        loaded: Some(1),
    }
}

fn o(p: &[[f64; 2]]) -> Vec<Vec2> {
    p.iter().map(|q| Vec2::new(q[0], q[1])).collect()
}

fn step(outline: &[Vec2]) -> Turn {
    Turn { outline: outline.to_vec(), from: 0.0, to: -outline.last().unwrap().x, step: 1.5, leave: 0.3, feed: 0.2, finish: 0.08, rpm: 1000.0, tool: 1 }
}

/// The solid of `outline`, `n` sides round, its corners on the true round.
fn solid(outline: &[Vec2], n: usize) -> Vec<[Vec3; 3]> {
    let mut l = vec![Vec2::new(outline[0].x, 0.0)];
    l.extend_from_slice(outline);
    l.push(Vec2::new(outline.last().unwrap().x, 0.0));
    let at = |q: Vec2, k: usize| {
        let a = TAU * (k % n) as f64 / n as f64;
        if q.y == 0.0 { Vec3::new(0.0, 0.0, q.x) } else { Vec3::new(q.y * a.cos(), q.y * a.sin(), q.x) }
    };
    let mut out = Vec::new();
    for w in l.windows(2) {
        for k in 0..n {
            let q = [at(w[0], k), at(w[1], k), at(w[1], k + 1), at(w[0], k + 1)];
            for t in [[q[0], q[1], q[2]], [q[0], q[2], q[3]]] {
                if t[0] != t[1] && t[1] != t[2] && t[0] != t[2] {
                    out.push(t);
                }
            }
        }
    }
    out
}

/// The metal of an outline between z = `lo` and 0, by Pappus side by side.
fn metal(outline: &[Vec2], lo: f64) -> f64 {
    outline.windows(2).map(|w| {
        let (z0, z1) = (w[0].x.max(lo), w[1].x.max(lo));
        let f = |z: f64| if w[0].x == w[1].x { w[0].y } else { w[0].y + (w[1].y - w[0].y) * (z - w[0].x) / (w[1].x - w[0].x) };
        let (a, b) = (f(z0), f(z1));
        PI * (z0 - z1) * (a * a + a * b + b * b) / 3.0
    }).sum()
}

const SETUP: Setup = Setup { under: 0.0, chuck: 20.0, print: None, holders: Vec::new(), nose: Vec::new() };
fn limits() -> Limits {
    Limits { cell: None, max_cells: 1 << 22, max_work: 1 << 40, part_err: 0.02, of: None }
}

/// How deep the tool goes into the outline, by points of its nose and its edges at places along every move, and how near its nose comes to
/// each of `marks`. The tool's shape is drawn here from its three figures, and nothing of the crate's own is asked.
fn by_points(p: &Program, k: [f64; 3], outline: &[Vec2], marks: &[Vec2]) -> (f64, Vec<f64>) {
    let [nose, lead, back] = [k[0], k[1].to_radians(), k[2].to_radians()];
    let mut shape: Vec<[f64; 2]> = (0..360).map(|i| (i as f64).to_radians()).map(|a| [nose * a.cos(), nose * a.sin()]).collect();
    for i in 0..200 {
        let s = i as f64 * 0.1;
        // Where each edge leaves the nose, and along it.
        shape.push([nose * back.sin() + s * back.cos(), -nose * back.cos() + s * back.sin()]);
        shape.push([-nose * lead.sin() - s * lead.cos(), -nose * lead.cos() + s * lead.sin()]);
    }
    let height = |z: f64| -> f64 {
        outline.windows(2).filter(|w| w[1].x <= z && z <= w[0].x).map(|w| if w[0].x == w[1].x { w[0].y.min(w[1].y) } else { w[0].y + (w[1].y - w[0].y) * (z - w[0].x) / (w[1].x - w[0].x) }).fold(f64::MAX, f64::min)
    };
    // The metal's height at z, the least of it a hair either way: a point that runs along a wall or the end face is not in the metal.
    let height = |z: f64| height(z - 1e-6).min(height(z + 1e-6));
    let (mut deep, mut near) = (0.0f64, vec![f64::MAX; marks.len()]);
    let mut from: Option<Vec3> = None;
    for m in &p.moves {
        let (Move::Rapid { to } | Move::Linear { to, .. }) = m else { continue };
        if let Some(a) = from {
            let n = (((*to - a).x.hypot((*to - a).z)) / 0.1).ceil().max(1.0) as usize;
            for i in 0..=n {
                let c = a + (*to - a) * (i as f64 / n as f64);
                let (z, x) = (c.z + nose, c.x + nose);
                for s in &shape {
                    let h = height(z + s[0]);
                    if h < f64::MAX && x + s[1] > 0.0 && z + s[0] < -1e-6 {
                        deep = deep.max(h - (x + s[1]));
                    }
                }
                for (q, d) in marks.iter().zip(&mut near) {
                    *d = d.min((z - q.x).hypot(x - q.y) - nose);
                }
            }
        }
        from = Some(*to);
    }
    (deep, near)
}

/// The stepped shaft: r 8 for 30 mm, r 12 for 50.
fn shaft() -> Vec<Vec2> {
    o(&[[0.0, 8.0], [-30.0, 8.0], [-30.0, 12.0], [-80.0, 12.0]])
}

#[test]
fn the_stepped_shaft_is_turned_from_bar() {
    let m = lathe(13.5, -110.0, 3.0);
    let s = shaft();
    let (p, left) = turn(&step(&s), &m, MM).unwrap();
    // Two walls meet square: the nose's round is left there, (sqrt 2 - 1) of its radius.
    assert!((left - 0.4 * (2f64.sqrt() - 1.0)).abs() < 1e-6, "{left}");
    let c = verify(&p, &m, &SETUP, &solid(&s, 200), &limits(), MM).unwrap();
    // Pappus: the bar from the front to 0.4 past the part's end (the nose clears it), less the part and the 0.4.
    let bar = PI * 13.5 * 13.5 * (3.0 + 80.0);
    let past = PI * (13.5f64.powi(2) - 12.0 * 12.0) * 0.4;
    let want = bar - metal(&s, -80.0) + past;
    println!("MEASURED shaft: {} moves, removed {:.1} of {want:.1} mm3 by Pappus ({:+.3} %), at most {:.1} min", p.moves.len(), c.removed(), 100.0 * (c.removed() / want - 1.0), c.stats().time_s / 60.0);
    assert!((c.removed() / want - 1.0).abs() < 5e-3);
    let marks = o(&[[0.0, 5.0], [0.0, 0.0], [-10.0, 8.0], [-29.0, 8.0], [-30.0, 9.0], [-30.0, 11.9], [-50.0, 12.0], [-80.0, 12.0]]);
    let (deep, near) = by_points(&p, [0.4, 95.0, 32.0], &s, &marks);
    println!("MEASURED shaft: into the outline {deep:.2e}, the nose from its marks {near:.4?}");
    assert!(deep < 1e-6 && near.iter().all(|d| *d < 0.005 && *d > -1e-6));
}

#[test]
fn a_taper_a_round_and_a_groove_come_out_as_drawn() {
    // A chamfer, a taper of 1 in 5, a round of 3 made of sides that touch it, a hollow the trailing edge can go down into, a wall.
    let round: Vec<[f64; 2]> = (0..=8).map(|i| f64::from(i) * PI / 16.0).map(|a| [-25.0 - 3.0 * a.sin(), 14.0 - 3.0 * a.cos() + 0.0]).collect();
    let mut pts = vec![[0.0, 5.0], [-1.0, 6.0], [-20.0, 9.8], [-20.0, 11.0], [-25.0, 11.0]];
    pts.extend(round);
    pts.extend([[-40.0, 14.0], [-50.0, 9.0], [-55.0, 9.0], [-55.0, 14.5], [-70.0, 14.5]]);
    let s = o(&pts);
    let m = lathe(15.0, -110.0, 1.0);
    let (p, _) = turn(&step(&s), &m, MM).unwrap();
    let c = verify(&p, &m, &SETUP, &solid(&s, 200), &limits(), MM).unwrap();
    let marks = o(&[[-0.5, 5.5], [-10.0, 7.8], [-22.0, 11.0], [-35.0, 14.0], [-45.0, 11.5], [-52.5, 9.0], [-55.0, 12.0], [-60.0, 14.5]]);
    let (deep, near) = by_points(&p, [0.4, 95.0, 32.0], &s, &marks);
    println!("MEASURED mixed: {} moves, removed {:.1}, into the outline {deep:.2e}, marks {near:.4?}", p.moves.len(), c.removed());
    assert!(deep < 1e-6 && near.iter().all(|d| *d < 0.005 && *d > -1e-6));
    // The groove of a pulley, its walls at 71 degrees: the general tool cannot, the pointed one can, from the rim on.
    let v = o(&[[0.0, 40.0], [-6.0, 40.0], [-9.0, 31.29], [-13.0, 31.29], [-16.0, 40.0], [-20.0, 40.0]]);
    let big = lathe(41.0, -60.0, 0.0);
    let no = turn(&step(&v), &big, MM).unwrap_err();
    assert!(matches!(no, Refusal::WallTooSteep { z, wall, edge, back: true } if z == -6.0 && (wall - 70.99).abs() < 0.01 && edge == 32.0), "{no:?}");
    let t = Turn { tool: 2, from: 3.0, to: 18.0, step: 1.0, leave: 0.2, ..step(&v) };
    let rim = Turn { to: 4.0, ..step(&v) };
    let (mut a, _) = turn(&rim, &big, MM).unwrap();
    let whole = o(&[[0.0, 40.0], [-20.0, 40.0]]);
    let (outside, _) = turn(&step(&whole), &big, MM).unwrap();
    a.moves = outside.moves;
    a.moves.extend(turn(&t, &big, MM).unwrap().0.moves.into_iter().skip(1));
    let c = verify(&a, &big, &SETUP, &solid(&v, 200), &limits(), MM).unwrap();
    let want = PI * (41.0 * 41.0 * 20.0) - metal(&v, -20.0) + PI * (41.0 * 41.0 - 1600.0) * 0.4;
    println!("MEASURED pulley: removed {:.0} of {want:.0} mm3 ({:+.3} %)", c.removed(), 100.0 * (c.removed() / want - 1.0));
    assert!((c.removed() / want - 1.0).abs() < 0.02);
    // The same moves with a tool whose back stands lower: its edge runs into the rim, though its nose never does.
    let mut blunt = big.clone();
    blunt.tools[1].ramp_deg = Some(60.0);
    let e = verify(&a, &blunt, &SETUP, &solid(&v, 200), &limits(), MM).unwrap_err();
    assert!(matches!(e, Refusal::Gouge { deep, .. } if deep > 0.1), "{e:?}");
    blunt.tools[1] = Tool { sig: 60.0, ..big.tools[1] };
    assert!(matches!(verify(&a, &blunt, &SETUP, &solid(&v, 200), &limits(), MM), Err(Refusal::Gouge { .. })));
}

#[test]
fn what_a_lathe_cannot_do_is_refused() {
    let m = lathe(13.5, -110.0, 3.0);
    let no = |t: Turn, m: &Machine| turn(&t, m, MM).unwrap_err();
    // A wall that faces the chuck.
    let back = o(&[[0.0, 12.0], [-20.0, 12.0], [-20.0, 8.0], [-50.0, 8.0]]);
    assert_eq!(no(step(&back), &m), Refusal::WallTooSteep { z: -20.0, wall: 90.0, edge: 32.0, back: true });
    // Only as far as that wall: nothing is asked of it.
    turn(&Turn { to: 20.0, ..step(&back) }, &m, MM).unwrap();
    // A slot narrower than the nose.
    let slot = o(&[[0.0, 12.0], [-20.0, 12.0], [-20.3, 11.9], [-20.4, 11.9], [-20.7, 12.0], [-50.0, 12.0]]);
    turn(&step(&slot), &m, MM).unwrap();
    let deep = o(&[[0.0, 12.0], [-20.0, 12.0], [-20.1, 11.0], [-20.3, 11.0], [-20.4, 12.0], [-50.0, 12.0]]);
    assert!(matches!(no(Turn { tool: 2, from: 5.0, ..step(&deep) }, &m), Refusal::WallTooSteep { .. }));
    let sharp = o(&[[0.0, 12.0], [-20.0, 12.0], [-20.4, 11.0], [-20.41, 11.0], [-20.81, 12.0], [-50.0, 12.0]]);
    assert!(matches!(no(Turn { tool: 2, from: 5.0, ..step(&sharp) }, &m), Refusal::GrooveTooNarrow { nose, .. } if nose == 0.2));
    // The bar.
    assert!(matches!(no(step(&shaft()), &lathe(11.0, -110.0, 3.0)), Refusal::BarTooThin { by } if (by - 1.0).abs() < 1e-9));
    assert!(matches!(no(step(&shaft()), &lathe(13.0, -110.0, -2.0)), Refusal::BarTooShort { by } if (by - 2.0).abs() < 1e-9));
    assert_eq!(no(Turn { step: 2.5, ..step(&shaft()) }, &m), Refusal::BadParameter { what: "step" });
    // Another machine.
    let mut mill = m.clone();
    mill.kind = MachineKind::Mill3;
    assert_eq!(no(step(&shaft()), &mill), Refusal::NotThisMachine { at: 0, lathe: false });
    let (p, _) = turn(&step(&shaft()), &m, MM).unwrap();
    assert!(p.validate(&m, MM).is_ok());
    assert!(matches!(p.validate(&mill, MM), Err(Refusal::NotThisMachine { lathe: false, .. })));
    let mut drill = p.clone();
    drill.moves.remove(0);
    assert_eq!(drill.validate(&m, MM), Err(Refusal::NotThisMachine { at: 0, lathe: true }));
}

/// One figure of a good program changed at a time.
#[test]
fn a_program_that_would_spoil_the_part_or_the_lathe_is_refused() {
    let m = lathe(13.5, -110.0, 3.0);
    let s = shaft();
    let part = solid(&s, 200);
    let (good, _) = turn(&step(&s), &m, MM).unwrap();
    let held = |p: &Program, setup: &Setup| verify(p, &m, setup, &part, &limits(), MM);
    let with = |f: &dyn Fn(&mut Vec<Move>)| {
        let mut p = good.clone();
        f(&mut p.moves);
        p
    };
    // The chuck: not said, and the bar held 30.1 mm, whose jaws end 0.5 short of where the nose clears the part: 80.4 of 110.
    assert_eq!(held(&good, &Setup::default()).unwrap_err(), Refusal::ChuckNotSaid);
    assert!(held(&good, &Setup { under: 0.0, chuck: 29.6, ..Setup::default() }).is_ok());
    assert!(matches!(held(&good, &Setup { under: 0.0, chuck: 29.7, ..Setup::default() }).unwrap_err(), Refusal::InChuck { past, .. } if (past - 0.1).abs() < 1e-9));
    // A fast move into the bar: by arithmetic, in the review Helm reads too.
    let k = good.moves.iter().rposition(|mv| matches!(mv, Move::Rapid { .. })).unwrap();
    let p = with(&|v| v.insert(k, Move::Rapid { to: Vec3::new(10.0, 0.0, -70.0) }));
    assert_eq!(held(&p, &SETUP).unwrap_err(), Refusal::RapidIntoStock { at: k });
    assert!(review(&p, &m, MM).refusals.contains(&Refusal::RapidIntoStock { at: k }));
    // A fast way straight out that cuts what a leaning edge left: seen by cutting. The move off a wall's foot is taken out.
    let k = (1..good.moves.len()).find(|&i| matches!((&good.moves[i - 1], &good.moves[i]), (Move::Linear { to: a, .. }, Move::Linear { to: b, .. }) if b.z > a.z && b.x > a.x && a.x > 1.0)).unwrap();
    let Move::Linear { to: foot, .. } = good.moves[k - 1] else { panic!() };
    let p = with(&|v| {
        v.remove(k);
        if let Move::Rapid { to } = &mut v[k] {
            to.z = foot.z;
        }
    });
    assert_eq!(held(&p, &SETUP).unwrap_err(), Refusal::RapidCuts { at: k, tool: 1 });
    // Past the centre line.
    let k = good.moves.iter().position(|mv| matches!(mv, Move::Linear { to, .. } if (to.x + 0.4).abs() < 1e-9)).unwrap();
    let p = with(&|v| {
        for q in [k, k + 1, k + 2] {
            if let Move::Linear { to, .. } = &mut v[q] {
                to.x = -0.5;
            }
        }
    });
    assert!(matches!(held(&p, &SETUP).unwrap_err(), Refusal::PastCentre { at, past } if at == k && (past - 0.1).abs() < 1e-9));
    // The finishing pass set too deep: under what is said to be seen it passes, over it it is named.
    let sees = held(&good, &SETUP).unwrap().sees();
    println!("MEASURED sees {sees:.4}");
    let into = |by: f64| {
        with(&|v| {
            let n = v.len();
            for mv in &mut v[n - 7..] {
                if let Move::Linear { to, .. } = mv {
                    to.x -= by;
                }
            }
        })
    };
    assert!(held(&into(0.8 * sees), &SETUP).is_ok());
    let e = held(&into(1.05 * sees), &SETUP).unwrap_err();
    assert!(matches!(e, Refusal::Gouge { deep, .. } if deep <= 1.05 * sees + 1e-9 && deep > sees), "{e:?}");
    // Straight in, in the middle of the bar, deeper than the tool cuts.
    let k = good.moves.iter().position(|mv| matches!(mv, Move::Linear { .. })).unwrap();
    let p = with(&|v| {
        let to = |x: f64| Vec3::new(x, 0.0, -40.0);
        v.splice(k - 1..k - 1, [Move::Rapid { to: to(15.0) }, Move::Linear { to: to(12.05), feed: 100.0 }, Move::Linear { to: to(15.0), feed: 100.0 }]);
    });
    assert!(held(&p, &SETUP).is_ok(), "{:?}", held(&p, &SETUP));
    let deep = Turn { step: 2.0, ..step(&o(&[[0.0, 5.0], [-30.0, 5.0], [-80.0, 5.0]])) };
    let (whole, _) = turn(&deep, &m, MM).unwrap();
    let mut two = whole.clone();
    // The first pass along the bar left out with its way back: the next is twice as deep.
    let passes: Vec<usize> = (0..two.moves.len()).filter(|&i| matches!((&whole.moves[i], whole.moves.get(i.wrapping_sub(1))), (Move::Linear { to, .. }, Some(Move::Rapid { to: a })) if (to.z + 80.0).abs() < 1.0 && a.z > 3.0)).collect();
    assert!(passes.len() >= 3);
    two.moves.drain(passes[0]..passes[0] + 3);
    let thin = solid(&deep.outline, 200);
    let e = verify(&two, &m, &SETUP, &thin, &limits(), MM);
    assert!(matches!(e, Err(Refusal::CutTooDeep { tool: 1, deep, max, .. }) if deep > 3.0 && max == 2.0), "{:?}", e.map(|c| c.removed()));
}

#[test]
fn only_linuxcnc_is_told_and_it_is_told_aloud() {
    let m = lathe(13.5, -110.0, 3.0);
    let (p, _) = turn(&step(&shaft()), &m, MM).unwrap();
    let t = gcode::write(&p, Dialect::LinuxCnc).unwrap();
    let l: Vec<&str> = t.lines().collect();
    assert_eq!(l[..5], [
        "G21 G90 G18 G8 G95 G97 G40",
        "(X is the radius in mm, Z runs along the bar from the finished end face, away from the chuck)",
        "(tool 1: nose radius 0.4 mm, edges 95 and 32 degrees, zeroed where the nose touches a diameter and a face)",
        "(the spindle holds 1000 turns a minute at every diameter)",
        "M3 S1000",
    ]);
    assert!(l.iter().any(|w| w.ends_with(" F0.2")) && l.iter().any(|w| w.ends_with(" F0.08")) && *l.last().unwrap() == "M2");
    // A lathe has no Y.
    assert!(l[1..].iter().filter(|w| w.starts_with('G')).all(|w| !w.contains('Y')));
    // Read back: the same moves, on the writer's grid.
    let q = gcode::read(&t, Dialect::LinuxCnc).unwrap();
    assert_eq!((q.units, q.moves.len()), (p.units, p.moves.len()));
    for (a, b) in p.moves.iter().zip(&q.moves) {
        match (a, b) {
            (Move::Rapid { to: a }, Move::Rapid { to: b }) => assert!((*a - *b).x.abs() < 6e-5 && (*a - *b).z.abs() < 6e-5 && b.y == 0.0),
            (Move::Linear { to: a, feed: f }, Move::Linear { to: b, feed: g }) => assert!((*a - *b).x.abs() < 6e-5 && (*a - *b).z.abs() < 6e-5 && (f - g).abs() < 1e-9 * f.abs() + 0.06),
            _ => assert_eq!(a, b),
        }
    }
    for d in [Dialect::Grbl { laser: false }, Dialect::Grbl { laser: true }, Dialect::Marlin] {
        assert!(matches!(gcode::write(&p, d), Err(Refusal::Unsayable { at: 0, .. })));
    }
    // The mode said late, or an arc in it, is not said at all.
    let mut late = p.clone();
    late.moves.swap(0, 6);
    assert!(matches!(gcode::write(&late, Dialect::LinuxCnc), Err(Refusal::Unsayable { .. })));
}
