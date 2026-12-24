// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! OFFSET-STEP (LEDGER SR1960): an outline with a step shallower than the offset, which was refused, and which the slicer took for a layer
//! with nothing to fill. The path is held to distances and areas this file works out for itself.

use core::f64::consts::{PI, TAU};
use make_core::*;

const T: Tol = Tol::DEFAULT;

fn machine(kind: MachineKind, r: f64) -> Machine {
    let axis = |id| Axis { id, min: -50.0, max: 200.0, max_feed: 12000.0, max_accel: 1500.0, rapid: 12000.0 };
    let print = kind == MachineKind::Fdm3;
    Machine {
        kind,
        kinematics: Kinematics::Cartesian,
        axes: vec![axis(AxisId::X), axis(AxisId::Y), axis(AxisId::Z)],
        power: Power { kind: if print { PowerKind::Extruder } else { PowerKind::Spindle }, max: 10000.0, ask_above: 10000.0 },
        envelope: Aabb3 { min: Vec3::new(-50.0, -50.0, -50.0), max: Vec3::new(200.0, 200.0, 180.0) },
        safe_z: 20.0,
        units: Units::Mm,
        tools: vec![Tool { number: 1, kind: if print { ToolKind::Nozzle } else { ToolKind::FlatEnd }, dc: 2.0 * r, lf: 30.0, apmx: 3.0, nof: 2, sig: 0.0, ramp_deg: None, centre_cutting: Some(true) }],
        stock: None,
        fixtures: vec![],
        loaded: Some(1),
    }
}

/// 6 by 40, its long side at x = 6 stepped by `t` (out or in) between y = 17 and 23, the step's sides leaning by `slope`.
fn stepped(t: f64, slope: f64) -> Vec<Vec2> {
    let v = Vec2::new;
    let mut o = vec![v(0.0, 0.0), v(6.0, 0.0), v(6.0, 17.0), v(6.0 + t, 17.0 + slope), v(6.0 + t, 23.0 - slope), v(6.0, 23.0), v(6.0, 40.0), v(0.0, 40.0)];
    o.dedup();
    o
}

/// The ring a contour runs at its floor, as points, and the area inside it: straight pieces and arcs exactly.
fn ring(o: &[Vec2], side: Side, d: f64) -> (Vec<Vec2>, f64) {
    let op = Op::Contour { profile: o.to_vec(), top: 1.0, depth: 1.0, side, tool: 1, feeds: Feeds { feed: 600.0, plunge: 100.0, rpm: 100.0 } };
    let p = generate(&op, &machine(MachineKind::Mill3, d), T).unwrap_or_else(|e| panic!("{o:?}: {e:?}"));
    let (mut from, mut path, mut area) = (None::<Vec3>, vec![], 0.0);
    for mv in &p.moves {
        let (to, arc) = match mv {
            Move::Linear { to, .. } | Move::Rapid { to } => (*to, None),
            Move::Arc { to, centre, cw, .. } => (*to, Some((*centre, *cw))),
            _ => continue,
        };
        if let Some(a) = from.filter(|a: &Vec3| a.z == 0.0 && to.z == 0.0) {
            area += 0.5 * (a.x * to.y - a.y * to.x);
            let (mut r, mut a0, mut w) = (0.0, 0.0, 0.0);
            if let Some((c, cw)) = arc {
                (r, a0) = ((a.x - c.x).hypot(a.y - c.y), (a.y - c.y).atan2(a.x - c.x));
                w = (to.y - c.y).atan2(to.x - c.x) - a0;
                w += if cw && w > 0.0 { -TAU } else if !cw && w < 0.0 { TAU } else { 0.0 };
                area += 0.5 * r * r * (w - w.sin());
            }
            for k in 0..=100 {
                let s = f64::from(k) / 100.0;
                path.push(match arc {
                    None => Vec2::new(a.x + (to.x - a.x) * s, a.y + (to.y - a.y) * s),
                    Some((c, _)) => Vec2::new(c.x + r * (a0 + w * s).cos(), c.y + r * (a0 + w * s).sin()),
                });
            }
        }
        from = Some(to);
    }
    (path, area.abs())
}

fn off(o: &[Vec2], q: Vec2) -> f64 {
    (0..o.len()).map(|i| {
        let (a, b) = (o[i], o[(i + 1) % o.len()]);
        let e = b - a;
        (q - (a + e * ((q - a).dot(e) / e.dot(e)).clamp(0.0, 1.0))).mag()
    }).fold(f64::MAX, f64::min)
}

#[test]
fn a_step_shallower_than_the_offset_is_offset() {
    let d = 0.8;
    let mut worst = 0.0f64;
    for t in [-0.9, -0.79, -0.7, -0.3, -0.05, 0.05, 0.3, 0.7, 0.79, 0.9] {
        for slope in [0.0, 0.2, 2.5] {
            let o = stepped(t, slope);
            for side in [Side::Inside, Side::Outside] {
                let (path, area) = ring(&o, side, d);
                // Its radius from the outline everywhere: never nearer, and never further.
                for q in &path {
                    let e = off(&o, *q) - d;
                    assert!(e.abs() < 2e-6, "step {t} slope {slope} {side:?}: {e} at {q:?}");
                    worst = worst.max(e.abs());
                }
                if slope > 0.0 {
                    continue;
                }
                // The area by its closed sum. Without the step: the sides moved, round at the corners outside. The step's own strip moves
                // with it, wider or narrower at each end by the rounds about its two corners: S, the area of one of them up to the step.
                let s = t.abs();
                let u = s.min(d);
                let ends = 0.5 * d * d * (1.0 - u / d).acos() - 0.5 * (d - u) * (2.0 * d * u - u * u).sqrt() + (s - u) * d;
                let plain = if side == Side::Inside { (6.0 - 2.0 * d) * (40.0 - 2.0 * d) } else { 240.0 + 92.0 * d + PI * d * d };
                let want = plain + t.signum() * match (side, t > 0.0) {
                    (Side::Inside, true) | (Side::Outside, false) => 6.0 * s - 2.0 * ends,
                    _ => 6.0 * s + 2.0 * ends,
                };
                assert!((area - want).abs() < 1e-4, "step {t} {side:?}: {area} for {want}");
            }
        }
    }
    println!("MEASURED offset: {worst:.1e} mm off its radius at most");
}

/// A closed block, its triangles facing out, or in.
fn block(lo: [f64; 3], hi: [f64; 3], out: bool) -> Vec<[Vec3; 3]> {
    let v = |i: usize| Vec3::new(if i & 1 == 0 { lo[0] } else { hi[0] }, if i & 2 == 0 { lo[1] } else { hi[1] }, if i & 4 == 0 { lo[2] } else { hi[2] });
    [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]].iter().flat_map(|f: &[usize; 4]| {
        let t = [[v(f[0]), v(f[1]), v(f[2])], [v(f[0]), v(f[2]), v(f[3])]];
        if out { t } else { t.map(|t| [t[0], t[2], t[1]]) }
    }).collect()
}

/// Two blocks, one over the other's side from 2 mm up: there the walls cannot be laid out, and a layer is not left empty for it.
#[test]
fn a_layer_whose_walls_are_refused_stops_the_slice() {
    let m = machine(MachineKind::Fdm3, 0.2);
    let p = SliceParams::fdm(1);
    let mut t = block([0.0, 0.0, 0.0], [20.0, 20.0, 4.0], true);
    slice::slice(&t, &p, &m, T).unwrap();
    t.extend(block([15.0, 5.0, 2.0], [25.0, 15.0, 3.0], true));
    for e in [slice::slice(&t, &p, &m, T).map(|_| ()), slice::layers(&t, &p, T).map(|_| ())] {
        assert!(matches!(e, Err(Refusal::LayerNotFilled { z }) if (z - 2.2).abs() < 1e-9), "{e:?}");
    }
}
