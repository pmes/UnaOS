// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! MAKE-PRINT (LEDGER SR1961): a printed part held against its body: what would start in the air, and the plastic laid.

use make_core::print::{Print, SHARE, standing};
use make_core::slice::{layers, slice};
use make_core::*;

const T: Tol = Tol::DEFAULT;

fn printer() -> Machine {
    let axis = |id, max| Axis { id, min: 0.0, max, max_feed: 12000.0, max_accel: 1500.0, rapid: 12000.0 };
    Machine {
        kind: MachineKind::Fdm3,
        kinematics: Kinematics::Cartesian,
        axes: vec![axis(AxisId::X, 200.0), axis(AxisId::Y, 200.0), axis(AxisId::Z, 180.0)],
        power: Power { kind: PowerKind::Extruder, max: 260.0, ask_above: 240.0 },
        envelope: Aabb3 { min: Vec3::new(0.0, 0.0, 0.0), max: Vec3::new(200.0, 200.0, 180.0) },
        safe_z: 20.0,
        units: Units::Mm,
        tools: vec![Tool { number: 1, kind: ToolKind::Nozzle, dc: 0.4, lf: 10.0, apmx: 0.3, nof: 1, sig: 0.0, ramp_deg: None, centre_cutting: None }],
        stock: None,
        fixtures: vec![],
        loaded: Some(1),
    }
}

/// The outline (x, z), counter-clockwise, drawn out along y from 50 to 50 + `w`.
fn drawn(l: &[[f64; 2]], tris: &[[usize; 3]], w: f64) -> Vec<[Vec3; 3]> {
    let at = |i: usize, y: f64| Vec3::new(50.0 + l[i][0], y, l[i][1]);
    let mut out = Vec::new();
    for t in tris {
        out.push(t.map(|i| at(i, 50.0)));
        out.push([at(t[0], 50.0 + w), at(t[2], 50.0 + w), at(t[1], 50.0 + w)]);
    }
    for i in 0..l.len() {
        let j = (i + 1) % l.len();
        out.push([at(i, 50.0), at(i, 50.0 + w), at(j, 50.0 + w)]);
        out.push([at(i, 50.0), at(j, 50.0 + w), at(j, 50.0)]);
    }
    out
}

fn block(x: f64, z: f64, w: f64) -> Vec<[Vec3; 3]> {
    drawn(&[[0.0, 0.0], [x, 0.0], [x, z], [0.0, z]], &[[0, 1, 2], [0, 2, 3]], w)
}

/// A stem 10 wide and 10 high, on it a plate that stands out 10 each side.
fn tee(w: f64) -> Vec<[Vec3; 3]> {
    let l = [[10.0, 0.0], [20.0, 0.0], [20.0, 10.0], [30.0, 10.0], [30.0, 14.0], [0.0, 14.0], [0.0, 10.0], [10.0, 10.0]];
    drawn(&l, &[[0, 1, 2], [0, 2, 7], [2, 3, 4], [7, 2, 4], [7, 4, 5], [7, 5, 6]], w)
}

/// A wall 10 thick and 10 high that leans `a` degrees from upright.
fn lean(a: f64) -> Vec<[Vec3; 3]> {
    let s = 10.0 * a.to_radians().tan();
    drawn(&[[0.0, 0.0], [10.0, 0.0], [10.0 + s, 10.0], [s, 10.0]], &[[0, 1, 2], [0, 2, 3]], 20.0)
}

fn print(density: f64) -> Print {
    Print { params: SliceParams { density, ..SliceParams::fdm(1) }, overhang: 45.0, air: 1.0 }
}

fn held(p: &Program, q: &Print, part: &[[Vec3; 3]]) -> Result<Checked, Refusal> {
    let setup = Setup { print: Some(*q), ..Setup::default() };
    verify(p, &printer(), &setup, part, &Limits { cell: None, max_cells: 1 << 24, max_work: 1 << 40, part_err: 0.01, of: None }, T)
}

#[test]
fn the_plastic_laid_is_the_plastic_the_body_holds() {
    let part = block(30.0, 5.0, 20.0);
    for density in [1.0, 0.2, 0.5] {
        let q = print(density);
        let p = slice(&part, &q.params, &printer(), T).unwrap();
        let c = held(&p, &q, &part).unwrap();
        // By hand: two walls of 0.4 all round, the bottom three and the top four of 25 layers full, the rest filled to `density`.
        let inside = (30.0 - 1.6) * (20.0 - 1.6);
        let want = 0.2 * (25.0 * 600.0 - 18.0 * (1.0 - density) * inside);
        println!("MEASURED block filled to {density}: {:.1} mm3 laid, {want:.1} by hand ({:+.2} %)", c.laid(), 100.0 * (c.laid() / want - 1.0));
        assert!((c.laid() / want - 1.0).abs() < 0.01);
        assert!(c.unchecked().iter().any(|w| w.contains("45 degrees")) && c.removed() == 0.0);
    }
    // One layer's plastic off by a little more than the share, and by a little less.
    let q = print(1.0);
    let p = slice(&part, &q.params, &printer(), T).unwrap();
    let marks: Vec<usize> = (0..p.moves.len()).filter(|&i| matches!(&p.moves[i], Move::Comment(c) if c.starts_with("layer "))).collect();
    let e_at = |i: usize| p.moves[..i].iter().rev().find_map(|m| if let Move::Extrude { e, .. } = m { Some(*e) } else { None }).unwrap_or(0.0);
    let (a, b) = (e_at(marks[7]), e_at(marks[8]));
    let more = |by: f64| {
        let mut p = p.clone();
        for (i, m) in p.moves.iter_mut().enumerate() {
            if let Move::Extrude { e, .. } = m {
                *e += if i > marks[8] { (b - a) * by } else if i > marks[7] { (*e - a) * by } else { 0.0 };
            }
        }
        held(&p, &q, &part)
    };
    assert!(more(0.9 * SHARE).is_ok() && more(-0.9 * SHARE).is_ok());
    for by in [1.2 * SHARE, -1.2 * SHARE] {
        assert!(matches!(more(by), Err(Refusal::PlasticOff { z, laid, holds }) if (z - 1.4).abs() < 1e-9 && ((laid / holds - 1.0) - by).abs() < 0.01), "{:?}", more(by).map(|c| c.laid()));
    }
    // A layer left out, and one bead laid beside the part.
    let mut gone = p.clone();
    gone.moves.drain(marks[9]..marks[10]);
    assert!(matches!(held(&gone, &q, &part), Err(Refusal::PlasticOff { .. } | Refusal::PlasticOutside { .. })));
    let mut astray = p.clone();
    let k = (marks[7]..marks[8]).find(|&i| matches!((&p.moves[i - 1], &p.moves[i]), (Move::Extrude { to: a, .. }, Move::Extrude { to: b, .. }) if (*b - *a).mag() > 5.0)).unwrap();
    if let Move::Extrude { to, .. } = &mut astray.moves[k] {
        to.x += 40.0;
    }
    assert!(matches!(held(&astray, &q, &part), Err(Refusal::PlasticOutside { at, .. }) if at == k));
    assert!(matches!(verify(&p, &printer(), &Setup::default(), &part, &Limits { cell: None, max_cells: 1 << 24, max_work: 1 << 40, part_err: 0.01, of: None }, T), Err(Refusal::NotCheckable { .. })));
}

#[test]
fn what_starts_in_the_air_is_refused_by_its_height_and_how_much() {
    let q = print(0.2);
    let ls = |part: &[[Vec3; 3]]| layers(part, &q.params, T).unwrap();
    // Two flaps of 10 by 20 less the 0.2 a layer may stand out.
    let e = standing(&ls(&tee(20.0)), &q).unwrap_err();
    println!("MEASURED tee: {e:?}");
    assert!(matches!(e, Refusal::Hangs { z, area, of } if (z - 10.0).abs() < 1e-9 && (area / 392.0 - 1.0).abs() < 0.01 && (of - 600.0).abs() < 1e-6));
    let Refusal::Hangs { area, .. } = e else { panic!() };
    standing(&ls(&tee(20.0)), &Print { air: 1.001 * area, ..q }).unwrap();
    assert!(standing(&ls(&tee(20.0)), &Print { air: 0.999 * area, ..q }).is_err());
    // A wall that leans less than is said, and one that leans more.
    for (a, limit) in [(44.0, 45.0), (30.0, 31.0), (59.0, 60.0)] {
        let r = |o: f64| standing(&ls(&lean(a)), &Print { overhang: o, air: 0.0, ..q });
        assert!(r(limit).is_ok(), "{a} under {limit}: {:?}", r(limit));
        assert!(matches!(r(a - 1.0), Err(Refusal::Hangs { z, .. }) if (z - 0.2).abs() < 1e-9));
    }
    // Upside down the tee stands.
    let turned: Vec<[Vec3; 3]> = tee(20.0).iter().map(|t| t.map(|v| Vec3::new(200.0 - v.x, v.y, 14.0 - v.z))).collect();
    standing(&ls(&turned), &q).unwrap();
    // Verify asks it again of the body itself.
    let p = slice(&tee(20.0), &q.params, &printer(), T).unwrap();
    assert!(matches!(held(&p, &q, &tee(20.0)), Err(Refusal::Hangs { .. })));
}
