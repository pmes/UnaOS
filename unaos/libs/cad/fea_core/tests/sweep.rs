// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! A SWEEP FOR WRONG ANSWERS (SR1908): every kind of contact under every kind of load, on faces with a curved rim and on round ones, where the load
//! turns, tilts, opens, swings and warms, each against a sum by hand.

mod bench;
mod bonded_common;
use bench::{iso_nu, name_where};
use bonded_common::*;
use fea_core::bonded::{BondedResult, BondedStudy, run, run_swung};
use fea_core::contact::Contact;
use fea_core::{Cycle, FeaError, Load, Support, VolMesh};
use geom_core::Vec3;
use material_core::{Field, Material};
use sketch_core::Profile;
use std::f64::consts::PI;

const MU: f64 = 0.2;

fn polar(x: Vec3) -> Vec3 {
    let (c, s) = if x.y == 0.0 || x.y == 2.0 * PI { (1.0, 0.0) } else { (x.y.cos(), x.y.sin()) };
    Vec3::new(x.x * c, x.x * s, x.z)
}

fn ring(a: f64, b: f64, lo: f64, hi: f64) -> VolMesh {
    body(&Profile { outer: bench::circle(0.0, 0.0, b, 2.0 * PI, 0), holes: vec![bench::circle(0.0, 0.0, a, -2.0 * PI, 1)] }, lo, hi)
}

/// A ring of `a` to `b` on another, 4 thick each.
fn stacked(a: f64, b: f64, cells: usize, n: usize) -> Pieces {
    pieces(vec![ring(a, b, 0.0, 4.0), ring(a, b, 4.0, 8.0)], [&steps(a, b, cells), &steps(0.0, 2.0 * PI, n), &steps(0.0, 8.0, 2)], |c| (c.z > 4.0) as usize, polar)
}

/// A hub 8 to 11 round a pin 5.5 to 8, 8 long.
fn pinned(n: usize) -> Pieces {
    pieces(vec![ring(8.0, 11.0, 0.0, 8.0), ring(5.5, 8.0, 0.0, 8.0)], [&[5.5, 8.0, 9.5, 11.0], &steps(0.0, 2.0 * PI, n), &steps(0.0, 8.0, 3)], |c| (c.x < 8.0) as usize, polar)
}

/// (what it is, slides, mu, by the road of steps)
type Kind = (&'static str, bool, Option<f64>, bool);
const KINDS: [Kind; 4] = [("grips", false, None, false), ("slides", true, None, false), ("friction", false, Some(MU), false), ("friction in steps", false, Some(MU), true)];

fn on(s: &mut BondedStudy, k: Kind, over: f64) {
    s.contacts = vec![Contact { bodies: [0, 1], slides: k.1, mu: k.2, over, crown: None, conductance: None }];
    s.reduced = k.3;
    s.most_sweeps = 3000;
}

/// What the first body holds the second with where they press: its force, and its moment about the origin.
fn carried(r: &BondedResult) -> [Vec3; 2] {
    r.contacts[0].corners.iter().filter(|c| c.closed).fold([Vec3::ZERO; 2], |[f, m], c| {
        let t = c.normal * (c.pressure.unwrap_or(0.0) * c.area) + c.side.unwrap_or(Vec3::ZERO);
        [f + t, m + c.at.cross(t)]
    })
}

fn face(p: &Pieces, b: usize, on: impl Fn(Vec3) -> bool) -> fea_core::Ref {
    name_where(&p.mesh[b], on)
}

/// Each load with its force and its moment about the origin.
fn loads(p: &Pieces, density: f64) -> Vec<(&'static str, Vec<Load>, [Vec3; 2])> {
    let top = || face(p, 1, |x| x.z == 8.0);
    let side = || face(p, 1, |x| (x.x.hypot(x.y) - 9.0).abs() < 1e-9);
    let press = Load::Force { face: top(), total: Vec3::Z * -3000.0 };
    let at = Vec3::new(4.0, 3.0, 20.0);
    let of = |f: Vec3, at: Vec3| [f, at.cross(f)];
    let down = |x: [Vec3; 2]| [x[0] - Vec3::Z * 3000.0, x[1]];
    let volume = p.mesh[1].tets.iter().map(|t| {
        let c: Vec<Vec3> = t.iter().map(|&i| p.mesh[1].nodes[i as usize]).collect();
        fea_core::volume(fea_core::Order::T10, &c, 0, T).unwrap()
    }).sum::<f64>();
    let area = volume / 4.0;
    vec![
        ("a force", vec![press.clone()], [Vec3::Z * -3000.0, Vec3::ZERO]),
        ("a pressure", vec![Load::Pressure { face: top(), p: 20.0 }], [Vec3::Z * (-20.0 * area), Vec3::ZERO]),
        ("its weight at 1e6 g", vec![Load::Gravity { g: Vec3::Z * -9.81e9 }], [Vec3::Z * (-9.81e9 * density * volume), Vec3::ZERO]),
        ("a force off the middle", vec![Load::Remote { face: top(), force: Vec3::Z * -3000.0, at: Vec3::new(1.5, 0.0, 8.0) }], of(Vec3::Z * -3000.0, Vec3::new(1.5, 0.0, 0.0))),
        ("a force far off the middle: it opens", vec![Load::Remote { face: top(), force: Vec3::Z * -3000.0, at: Vec3::new(5.0, 2.0, 8.0) }], of(Vec3::Z * -3000.0, Vec3::new(5.0, 2.0, 0.0))),
        ("a couple that tilts", vec![press.clone(), Load::Moment { face: top(), moment: Vec3::new(3000.0, 4000.0, 0.0) }], down([Vec3::ZERO, Vec3::new(3000.0, 4000.0, 0.0)])),
        ("a couple that opens", vec![press.clone(), Load::Moment { face: top(), moment: Vec3::new(9000.0, 12000.0, 0.0) }], down([Vec3::ZERO, Vec3::new(9000.0, 12000.0, 0.0)])),
        // From here on it pushes along the face too.
        ("a couple that turns", vec![press.clone(), Load::Moment { face: top(), moment: Vec3::Z * 2000.0 }], down([Vec3::ZERO, Vec3::Z * 2000.0])),
        ("a pin's push on the round side", vec![press.clone(), Load::Bearing { face: side(), total: Vec3::X * 300.0 }], down(of(Vec3::X * 300.0, Vec3::Z * 6.0))),
        ("a push at the end of an arm", vec![press, Load::Remote { face: top(), force: Vec3::new(60.0, -80.0, -100.0), at }], down(of(Vec3::new(60.0, -80.0, -100.0), at))),
    ]
}

/// A ring on a ring: the contact carries what the load asks, to the last figure, whatever its kind and whether it opens.
/// The few that stay in the dev suite: tipped open, statics by every kind, and nothing held where it is open (SR1911); past its rim it tips off.
#[test]
fn a_ring_tipped_open_and_off() {
    let st = lib("steel-s235");
    let p = stacked(5.0, 9.0, 2, 12);
    for k in KINDS {
        let go = |e: f64| on_soft(&p, [&st, &st], k, vec![Load::Remote { face: face(&p, 1, |x| x.z == 8.0), force: Vec3::Z * -1000.0, at: Vec3::new(e, 0.0, 8.0) }]);
        let r = go(5.0).unwrap();
        let [f, m] = carried(&r);
        assert!((f - Vec3::Z * 1000.0).mag() < 1e-3 && (m - Vec3::new(0.0, -5000.0, 0.0)).mag() < 1e-2, "{}: {f:?} {m:?}", k.0);
        assert!(r.contacts[0].corners.iter().filter(|c| !c.closed).all(|c| c.side.unwrap_or(Vec3::ZERO) == Vec3::ZERO), "{}", k.0);
        let e = go(1.01 * 9.0).unwrap_err();
        assert!(matches!(e, FeaError::ContactLifts { body: 1 }), "{}: {e}", k.0);
    }
}

#[test]
#[ignore = "release: 37 solves"]
fn a_flat_ring_carries_what_statics_asks() {
    flat(12);
}

#[test]
#[ignore = "release: 24 steps round, 37 solves"]
fn a_flat_ring_carries_what_statics_asks_on_a_finer_mesh() {
    flat(24);
}

fn flat(n: usize) {
    let st = lib("steel-s235");
    let mut off = Vec::new();
    let p = stacked(5.0, 9.0, 2, n);
    for (what, load, [f, m]) in loads(&p, st.field(Field::Density).unwrap().value()) {
        for k in KINDS {
            let along = what.contains("turns") || what.contains("push");
            if along && k.1 {
                continue;
            }
            let mut s = p.study(&[&st, &st]);
            s.supports = vec![(0, Support::Fixed { face: face(&p, 0, |x| x.z == 0.0) })];
            if k.1 {
                s.supports.push((1, Support::Point { at: Vec3::new(9.0, 0.0, 8.0), axes: [true, true, false] }));
                s.supports.push((1, Support::Point { at: Vec3::new(-9.0, 0.0, 8.0), axes: [false, true, false] }));
            }
            s.loads = load.iter().map(|l| (1, l.clone())).collect();
            on(&mut s, k, 0.0);
            let r = run(&s).unwrap_or_else(|e| panic!("{what}, {}: {e}", k.0));
            let [cf, cm] = carried(&r);
            let left = r.contacts[0].corners.iter().filter(|c| !c.closed).map(|c| c.side.unwrap_or(Vec3::ZERO).mag()).fold(0.0, f64::max);
            if left > 0.0 {
                off.push(format!("{n}: {what}, {}: an open corner is said to hold {left} N", k.0));
            }
            let (df, dm) = ((cf + f).mag() / f.mag(), (cm + m).mag() / (f.mag() * 9.0));
            println!("{what}, {}: {:.3} pressed; off by {df:.1e} of the force and {dm:.1e} of it at the rim", k.0, r.contacts[0].pressed / r.contacts[0].area);
            if !(df < 1e-6 && dm < 1e-6) {
                off.push(format!("{n}: {what}, {}: {df:.2e} {dm:.2e}; {:?}; {:?}", k.0, cf + f, r.contacts[0].rub));
            }
        }
    }
    assert!(off.is_empty(), "{off:#?}");
}

/// A pin in a hub, tight: what pulls it, turns it, pushes it across and tilts it; nothing along a face that slides freely.
#[test]
#[ignore = "release: 22 solves, twice"]
fn a_round_face_carries_what_statics_asks() {
    round(12);
    round(24);
}

fn round(n: usize) {
    let st = lib("steel-s235");
    let mut off = Vec::new();
    let p = pinned(n);
    // A corner's figure has half of each mid node's beside it, whose normal is half a step round: added up with the corners' own normals, a push
    // across reads high by up to this much of itself.
    let chord = 1.0 - (PI / n as f64).cos();
    let top = || face(&p, 1, |x| x.z == 8.0);
    let force = |f: Vec3| (vec![Load::Force { face: top(), total: f }], [f, Vec3::Z.cross(f) * 8.0]);
    let couple = |m: Vec3| (vec![Load::Moment { face: top(), moment: m }], [Vec3::ZERO, m]);
    let bore = Vec3::new(0.0, 700.0, 0.0);
    let cases = [
        ("pulled", force(Vec3::Z * 500.0)),
        ("turned", couple(Vec3::Z * 3000.0)),
        ("pushed across at its end", force(Vec3::X * 800.0)),
        ("tilted", couple(Vec3::X * 4000.0)),
        ("pushed along its bore", (vec![Load::Bearing { face: face(&p, 1, |x| (x.x.hypot(x.y) - 5.5).abs() < 1e-9), total: bore }], [bore, Vec3::Z.cross(bore) * 4.0])),
        ("warmed", (vec![Load::Temperature { delta: 30.0 }], [Vec3::ZERO; 2])),
    ];
    for (what, (load, [f, m])) in cases {
        for (over, k) in [0.01, 0.0].into_iter().flat_map(|o| KINDS.map(|k| (o, k))) {
            let along = what == "pulled" || what == "turned";
            // Not tight, only a push across presses it.
            if along && k.1 || over == 0.0 && (what != "pushed along its bore" || k.2.is_some()) {
                continue;
            }
            let mut s = p.study(&[&st, &st]);
            s.supports = vec![(0, Support::Fixed { face: face(&p, 0, |x| (x.x.hypot(x.y) - 11.0).abs() < 1e-9) })];
            if k.1 || over == 0.0 {
                s.supports.push((1, Support::Point { at: Vec3::new(8.0, 0.0, 0.0), axes: [false, false, true] }));
                s.supports.push((1, Support::Point { at: Vec3::new(5.5, 0.0, 0.0), axes: [false, k.1, false] }));
            }
            s.loads = load.iter().map(|l| (1, l.clone())).collect();
            on(&mut s, k, over);
            let r = match run(&s) {
                Ok(r) => r,
                Err(e) => {
                    off.push(format!("{what}, {}, {over}: {e}", k.0));
                    continue;
                }
            };
            let [cf, cm] = carried(&r);
            // What the points that keep a free pin from wandering hold.
            let (mut hf, mut hm) = (Vec3::ZERO, Vec3::ZERO);
            for x in r.reactions.supports.iter().filter(|x| x.support > 0) {
                hf += x.force;
                hm += if x.support == 1 { Vec3::X * 8.0 } else { Vec3::X * 5.5 }.cross(x.force);
            }
            let size = r.contacts[0].force;
            let (df, dm) = ((cf + hf + f).mag() / size, (cm + hm + m).mag() / (size * 8.0));
            println!("{what}, {}, {over}: presses with {size:.1} N, off by {df:.1e} of it and {dm:.1e} at the radius; held by {hf:?}", k.0);
            // A free pin turns and slides along: its own friction is nought.
            let free = !k.1 || cm.z.abs() < 1e-6 * size * 8.0 && cf.z.abs() < 1e-6 * size;
            let most = 1e-6 + chord * (f.mag() * 8.0 + m.x.abs().max(m.y.abs())) / (size * 8.0);
            if !(df < most && dm < most && free) {
                off.push(format!("{what}, {}, {over}: {df:.2e} {dm:.2e}; {:?} {:?}, {:?}", k.0, cf + hf + f, cm + hm + m, r.contacts[0].rub));
            }
        }
    }
    assert!(off.is_empty(), "{off:#?}");
}

/// Of a turn and a push of `f` at the lever `e` along y, together: the least that slides, over every middle it can turn about (the
/// corners' own presses). f = min over c of sum mu N |x - c| / |e - c|.
fn least(r: &BondedResult, e: f64) -> f64 {
    let c = &r.contacts[0].corners;
    let at = |cx: f64| c.iter().filter(|x| x.closed).map(|x| MU * x.pressure.unwrap() * x.area * (x.at.x - cx).hypot(x.at.y)).sum::<f64>() / (e - cx).abs();
    (-40_000..40_000).map(|k| k as f64 * 0.005).filter(|cx| (e - cx).abs() > 1e-3).map(at).fold(f64::INFINITY, f64::min)
}

fn slips(e: &FeaError) -> bool {
    matches!(e, FeaError::ContactSlips { .. } | FeaError::JointNotSettled { .. } | FeaError::FrictionNotSettled { .. })
}

/// B. A flange pushed off its middle slides and turns at once.
#[test]
#[ignore = "release: 24 solves"]
fn a_ring_pushed_off_its_middle() {
    let st = lib("steel-s235");
    let mut off = Vec::new();
    for n in [12, 24] {
        let p = stacked(5.0, 9.0, 2, n);
        for (lever, k) in [4.0, 14.0].into_iter().flat_map(|l| [KINDS[2], KINDS[3]].map(|k| (l, k))) {
            let go = |f: f64| {
                let top = || face(&p, 1, |x| x.z == 8.0);
                let mut s = p.study(&[&st, &st]);
                s.supports = vec![(0, Support::Fixed { face: face(&p, 0, |x| x.z == 0.0) })];
                s.loads = vec![(1, Load::Force { face: top(), total: Vec3::Z * -3000.0 }), (1, Load::Remote { face: top(), force: Vec3::Y * f, at: Vec3::new(lever, 0.0, 4.0) })];
                on(&mut s, k, 0.0);
                run(&s)
            };
            let mut most = least(&go(50.0).unwrap(), lever);
            for _ in 0..2 {
                most = go(0.97 * most).map(|r| least(&r, lever)).unwrap_or(most);
            }
            let (held, gone) = (go(0.99 * most), go(1.01 * most));
            println!("{n}, {lever}, {}: slides at {most:.2} N by hand; 0.99 {}, 1.01 {}", k.0, held.is_ok(), gone.is_ok());
            if held.is_err() || !gone.is_err_and(|e| slips(&e)) {
                off.push(format!("{n}, {lever}, {}: {most}", k.0));
            }
        }
    }
    assert!(off.is_empty(), "{off:#?}");
}

/// The pin in its hub, tight, the hub's outside held.
fn fitted<'a>(p: &'a Pieces, m: [&'a Material; 2], k: Kind, over: f64, load: Vec<Load>) -> BondedStudy<'a> {
    let mut s = p.study(&m);
    s.supports = vec![(0, Support::Fixed { face: face(p, 0, |x| (x.x.hypot(x.y) - 11.0).abs() < 1e-9) })];
    s.loads = load.into_iter().map(|l| (1, l)).collect();
    on(&mut s, k, over);
    s
}

/// B. A press fit turned, pulled, and both at once: mu times what presses, along the way it goes.
#[test]
#[ignore = "release: 40 solves"]
fn a_press_fit_turned_and_pulled() {
    let st = lib("steel-s235");
    let mut off = Vec::new();
    for n in [12, 24] {
        let p = pinned(n);
        for ((turn, pull), k) in [(1.0, 0.0), (0.0, 1.0), (0.8, 0.6)].into_iter().flat_map(|w| [KINDS[2], KINDS[3]].map(|k| (w, k))) {
            let go = |by: f64| {
                let top = || face(&p, 1, |x| x.z == 8.0);
                run(&fitted(&p, [&st, &st], k, 0.002, vec![Load::Moment { face: top(), moment: Vec3::Z * (turn * by * 8.0) }, Load::Force { face: top(), total: Vec3::Z * (pull * by) }]))
            };
            // What presses goes straight down with the pull (it thins the pin): the load it goes at is where the two lines meet.
            let first = MU * go(0.0).unwrap().contacts[0].force;
            let there = MU * go(0.8 * first).unwrap().contacts[0].force;
            let most = first / (1.0 + (first - there) / (0.8 * first));
            let (held, gone) = (go(0.99 * most), go(1.01 * most));
            println!("{n}, turned {turn} pulled {pull}, {}: goes at {most:.1} N by hand; 0.99 {}, 1.01 {}", k.0, held.is_ok(), gone.is_ok());
            if held.is_err() || !gone.is_err_and(|e| slips(&e)) {
                off.push(format!("{n}, {turn} {pull}, {}: {most}", k.0));
            }
        }
    }
    assert!(off.is_empty(), "{off:#?}");
}

/// One ring on another that is held below, neither free to wander where the faces slide.
fn on_soft(p: &Pieces, m: [&Material; 2], k: Kind, load: Vec<Load>) -> Result<BondedResult, FeaError> {
    let mut s = p.study(&m);
    s.supports = vec![(0, Support::Fixed { face: face(p, 0, |x| x.z == 0.0) })];
    if k.1 {
        s.supports.push((1, Support::Point { at: Vec3::new(9.0, 0.0, 8.0), axes: [false, true, false] }));
        s.supports.push((1, Support::Point { at: Vec3::new(0.0, 9.0, 8.0), axes: [true, false, false] }));
        s.supports.push((1, Support::Point { at: Vec3::new(-9.0, 0.0, 8.0), axes: [false, true, false] }));
    }
    s.loads = load.into_iter().map(|l| (1, l)).collect();
    on(&mut s, k, 0.0);
    s.most_sweeps = fea_core::contact::MOST_SWEEPS;
    run(&s)
}

/// C. Pressed ever further off its middle, it tips off its rim: at the corner's own radius, and at the edge's middle halfway to the next.
#[test]
#[ignore = "release: 48 solves"]
fn a_ring_pressed_off_its_rim_tips() {
    let st = lib("steel-s235");
    let mut off = Vec::new();
    for n in [12, 24] {
        let p = stacked(5.0, 9.0, 2, n);
        let half = PI / n as f64;
        for ((turn, reach), k) in [(0.0, 9.0), (half, 9.0 * half.cos())].into_iter().flat_map(|w| KINDS.map(|k| (w, k))) {
            let go = |e: f64| {
                let at = Vec3::new(e * reach * f64::cos(turn), e * reach * f64::sin(turn), 8.0);
                on_soft(&p, [&st, &st], k, vec![Load::Remote { face: face(&p, 1, |x| x.z == 8.0), force: Vec3::Z * -1000.0, at }])
            };
            let (held, gone) = (go(0.99), go(1.01));
            println!("{n}, {turn:.2}, {}: 0.99 {:?}, 1.01 {:?}", k.0, held.as_ref().map(|r| r.contacts[0].pressed / r.contacts[0].area).map_err(|e| e.to_string()), gone.as_ref().map(|r| r.contacts[0].pressed).map_err(|e| e.to_string()));
            // The reason is the same for every kind (SR1911): it goes off the face, whatever friction has left to hold there.
            if held.is_err() || !gone.is_err_and(|e| matches!(e, FeaError::ContactLifts { body: 1 })) {
                off.push(format!("{n}, {turn}, {}", k.0));
            }
        }
    }
    assert!(off.is_empty(), "{off:#?}");
}

/// D. A turn that comes and goes over a standing clamp, alone and beside a standing push along the face. The push can be held where at every
/// corner some standing friction q leaves room for the turn's own +/- t: |q +/- t| <= mu N, t as the soft ring shares it out, by its radius.
#[test]
#[ignore = "release: swings"]
fn a_ring_twisted_to_and_fro_under_a_push() {
    let (soft, stiff) = (iso_nu(1000.0, 0.0), iso_nu(1e8, 0.0));
    let f = 1000.0;
    let mut off = Vec::new();
    for n in [12, 24] {
        let p = stacked(5.0, 9.0, 2, n);
        let top = || face(&p, 1, |x| x.z == 8.0);
        let go = |push: f64, turn: f64, c: Cycle| {
            let mut s = p.study(&[&soft, &stiff]);
            s.supports = vec![(0, Support::Fixed { face: face(&p, 0, |x| x.z == 0.0) })];
            s.loads = vec![(1, Load::Force { face: top(), total: Vec3::Z * -f }), (1, Load::Remote { face: top(), force: Vec3::X * push, at: Vec3::Z * 4.0 }), (1, Load::Moment { face: top(), moment: Vec3::Z * turn })];
            s.load_steps = vec![1, 2, 3];
            on(&mut s, KINDS[3], 0.0);
            run_swung(&s, c, &mut |_| true)
        };
        let press = go(0.0, 1.0, Cycle::Reversed).unwrap().0;
        let c = press.contacts[0].corners.clone();
        let holds = |x: &fea_core::contact::Corner| MU * x.pressure.unwrap() * x.area;
        let r = |x: &fea_core::contact::Corner| x.at.x.hypot(x.at.y);
        let all: f64 = c.iter().map(|x| holds(x) * r(x)).sum();
        // Alone.
        for (share, k) in [(0.99, Cycle::Reversed), (1.01, Cycle::Reversed), (0.99, Cycle::ZeroToMax), (1.01, Cycle::ZeroToMax)] {
            let z = go(0.0, share * all, k);
            println!("{n}: {share} of what turns it, {k:?}: {:?}", z.as_ref().map(|x| x.0.history.as_ref().unwrap().rounds).map_err(|e| e.to_string()));
            if z.is_ok() != (share < 1.0) {
                off.push(format!("{n} alone {share} {k:?}"));
            }
        }
        // Beside a push: the most of it, by the way x, of all q that leave room.
        // How the turn is shared while nothing slides: each corner's own, from a small one (a rim's corner has less than its radius says).
        let share_of: Vec<Vec3> = c.iter().map(|x| x.side.unwrap()).collect();
        let small: f64 = c.iter().zip(&share_of).map(|(x, t)| x.at.cross(*t).z).sum::<f64>().abs();
        for turn in [0.3, 0.6] {
            let most: f64 = c
                .iter()
                .zip(&share_of)
                .map(|(x, t)| {
                    let (m, w) = (holds(x), *t * (turn * all / small));
                    (0..720).map(|k| (k as f64 * PI / 360.0).sin_cos()).map(|(s, c)| {
                        // The farthest q this way with both |q + w| and |q - w| within m.
                        let d = (w.x * c + w.y * s).abs();
                        let room = (m * m - w.mag_sq() + d * d).max(0.0).sqrt() - d;
                        room * c
                    }).fold(0.0, f64::max)
                })
                .sum();
            for share in [0.95, 0.99, 1.002, 1.01, 1.05] {
                let z = go(share * most, turn * all, Cycle::Reversed);
                println!("{n}: twisted by {turn}, pushed by {share} of {most:.1} N ({:.3} of mu F): {:?}", most / MU / f, z.as_ref().map(|x| x.0.history.as_ref().unwrap().rounds).map_err(|e| e.to_string().chars().take(150).collect::<String>()));
                // Creeping by all of its stroke, no floor hides it (SR1910).
                if z.is_ok() != (share < 1.0) || z.is_err_and(|e| !matches!(e, FeaError::SwingNotSettled { on: Some((_, mm)), stroke, .. } if mm > 0.5 * stroke)) {
                    off.push(format!("{n} twisted {turn}, pushed {share}"));
                }
            }
        }
    }
    assert!(off.is_empty(), "{off:#?}");
}

/// D. Rocked to and fro until it opens at either side: with nothing pushing it along it goes nowhere, by its symmetry, and what the mesh makes of
/// that is told apart from a walk (SR1910): refused where it is over 1 % of the stroke, with what to do about it; under it answered, with
/// that as its bound, and never what one mesh read. Pushed by 2 % of what friction holds it walks, and is refused, on every mesh.
#[test]
#[ignore = "release: swings, up to 7,275 DOF"]
fn a_ring_rocked_until_it_opens() {
    let st = lib("steel-s235");
    for (n, stands) in [(12, [false, false]), (24, [true, false]), (48, [true, true])] {
        let p = stacked(5.0, 9.0, 2, n);
        let top = || face(&p, 1, |x| x.z == 8.0);
        let go = |tip: f64, push: f64| {
            let mut s = p.study(&[&st, &st]);
            s.supports = vec![(0, Support::Fixed { face: face(&p, 0, |x| x.z == 0.0) })];
            s.loads = vec![(1, Load::Force { face: top(), total: Vec3::Z * -3000.0 }), (1, Load::Moment { face: top(), moment: Vec3::Y * (tip * 3000.0 * 9.0) })];
            s.load_steps = vec![1, 3];
            s.loads.push((1, Load::Remote { face: top(), force: Vec3::X * (push * MU * 3000.0), at: Vec3::Z * 4.0 }));
            s.load_steps.push(2);
            on(&mut s, KINDS[3], 0.0);
            run_swung(&s, Cycle::Reversed, &mut |_| true)
        };
        for (tip, stands) in [0.6, 0.75].into_iter().zip(stands) {
            match go(tip, 0.0) {
                Ok((r, _)) => {
                    let k = r.history.as_ref().unwrap().creeps.expect("it cannot be told");
                    println!("{n}, rocked by {tip}: to and fro by {:.3e} mm, read to creep by {:.3e} ({:.2} %), {:.3e} at most, {} rounds", k.stroke, k.read, 100.0 * k.read / k.stroke, k.most(), k.rounds());
                    assert!(stands && k.contact == 0 && k.read <= k.most() && k.most() == fea_core::contact::CREEPS * k.stroke && k.rounds() == 100.0);
                }
                Err(e) => {
                    let FeaError::SwingNotSettled { on: Some((_, mm)), stroke, steady: true, .. } = e else { panic!("{e}") };
                    println!("{n}, rocked by {tip}: {mm:.3e} mm a round, {:.2} % of its stroke: refused", 100.0 * mm / stroke);
                    assert!(!stands && mm > fea_core::contact::CREEPS * stroke && e.to_string().contains("a coarse mesh alone can make so small a part of that"), "{e}");
                }
            }
            let Err(FeaError::SwingNotSettled { on: Some((_, mm)), stroke, .. }) = go(tip, 0.02) else { panic!("{n}, {tip}: pushed, it walks") };
            println!("   and pushed: {mm:.3e} mm a round, {:.2} %", 100.0 * mm / stroke);
        }
        // Rocked and never opened it stands, and nothing is said of a creep.
        assert!(go(0.3, 0.0).unwrap().0.history.unwrap().creeps.is_none());
    }
}

/// E. A ring that grows more than the one it presses slides out over it, and friction holds with mu F and no more.
#[test]
#[ignore = "release: 16 solves"]
fn a_ring_that_outgrows_its_seat_rubs_with_mu_f() {
    let (st, al) = (lib("steel-s235"), lib("al-6061-t6"));
    let a = |m: &Material| m.field(Field::Expansion).unwrap().value();
    for n in [12, 24] {
        let p = stacked(5.0, 9.0, 2, n);
        for (dt, k) in [20.0, 200.0, -200.0].into_iter().flat_map(|t| KINDS.map(|k| (t, k))) {
            let mut s = p.study(&[&st, &al]);
            s.supports = vec![(0, Support::Roller { face: face(&p, 0, |x| x.z == 0.0) })];
            for b in 0..2 {
                let z = 8.0 * b as f64;
                s.supports.push((b, Support::Point { at: Vec3::new(9.0, 0.0, z), axes: [false, true, false] }));
                s.supports.push((b, Support::Point { at: Vec3::new(-9.0, 0.0, z), axes: [false, true, false] }));
                s.supports.push((b, Support::Point { at: Vec3::new(0.0, 9.0, z), axes: [true, false, false] }));
            }
            s.loads = vec![(1, Load::Force { face: face(&p, 1, |x| x.z == 8.0), total: Vec3::Z * -300.0 }), (0, Load::Temperature { delta: dt })];
            on(&mut s, k, 0.0);
            let r = run(&s);
            if k.0 == "grips" {
                assert!(matches!(r, Err(FeaError::GripsUnlike { bodies: [0, 1] })));
                continue;
            }
            let c = r.unwrap().contacts.remove(0);
            assert!((c.pressed / c.area - 1.0).abs() < 1e-9 && (c.force / 300.0 - 1.0).abs() < 1e-6);
            let Some(x) = c.rub else { continue };
            // Every place slides out, or in, and has all its friction against it.
            let hand = (a(&al) - a(&st)) * dt.abs() * 9.0;
            println!("{n}: {dt} K, {}: friction {:.6} of {:.6} N, all of it sliding by up to {:.6} mm, {hand:.6} by hand if nothing gave", k.0, x.used, MU * 300.0, x.far);
            assert!((x.used / MU / 300.0 - 1.0).abs() < 1e-6 && (x.sliding / c.area - 1.0).abs() < 1e-9);
            // What gives is the elastic part, the same whatever the warmth.
            assert!(x.far < hand && hand - x.far < 2.5e-4, "{} {hand}", x.far);
        }
    }
}

/// E. A steel pin in an aluminium hub, warmed: the fit eases by (a_hub - a_pin) dT c, and lets go where that is all of it. Lame, ends free. Friction
/// holds the two along the fit as well, by what they rub with, and what each is squeezed or stretched by it moves the pressure: by hand, the
/// mean pull of a friction of mu q over the length to the middle, on the pin and on the hub, by their ratios.
#[test]
#[ignore = "release: 40 solves"]
fn a_shrink_fit_eases_with_the_warmth() {
    let (st, al) = (lib("steel-s235"), lib("al-6061-t6"));
    let v = |m: &Material, f: Field| m.field(f).unwrap().value();
    let (a, c, b, over, long) = (5.5f64, 8.0f64, 11.0f64, 0.01f64, 8.0);
    let ease = (v(&al, Field::Expansion) - v(&st, Field::Expansion)) * c;
    let per = 1.0 / (c / v(&al, Field::Young) * ((b * b + c * c) / (b * b - c * c) + v(&al, Field::Poisson)) + c / v(&st, Field::Young) * ((c * c + a * a) / (c * c - a * a) - v(&st, Field::Poisson)));
    let rub = |q: f64| MU * q * c * long * c * per * (v(&st, Field::Poisson) / v(&st, Field::Young) / (c * c - a * a) + v(&al, Field::Poisson) / v(&al, Field::Young) / (b * b - c * c));
    let mut off = Vec::new();
    for n in [12, 24] {
        let p = pinned(n);
        for (share, k) in [-0.5, 0.0, 0.5, 0.99, 1.01].into_iter().flat_map(|t| KINDS.map(|k| (t, k))) {
            let mut s = p.study(&[&al, &st]);
            for i in 0..2 {
                s.supports.push((i, Support::Roller { face: face(&p, i, |x| x.z == 0.0) }));
                let r = [11.0, 5.5][i];
                s.supports.push((i, Support::Point { at: Vec3::new(r, 0.0, 0.0), axes: [false, true, false] }));
                s.supports.push((i, Support::Point { at: Vec3::new(-r, 0.0, 0.0), axes: [false, true, false] }));
                s.supports.push((i, Support::Point { at: Vec3::new(0.0, r, 0.0), axes: [true, false, false] }));
            }
            s.loads = vec![(0, Load::Temperature { delta: share * over / ease })];
            on(&mut s, k, over);
            let lame = (1.0 - share).max(0.0) * over * per;
            let r = run(&s);
            if k.0 == "grips" && share != 0.0 {
                assert!(matches!(r, Err(FeaError::GripsUnlike { bodies: [0, 1] })), "{share}");
                continue;
            }
            // Which way it rubs: the hub is stretched by the pin where it would be the shorter one, as it is when it is squeezed in by its own fit.
            let hand = match k.2 {
                Some(_) => lame + if share <= 0.0 { rub(lame) } else { -rub(lame) },
                None => lame,
            };
            let got = r.unwrap().contacts[0].mean();
            println!("{n}: {share} of {:.1} K, {}: {got:.4} MPa, by hand {hand:.4} (Lame alone {lame:.4})", over / ease, k.0);
            let near = if k.0 == "grips" { 0.05 } else if k.2.is_some() { 0.003 } else { 0.0005 };
            if share > 1.0 && got != 0.0 || share <= 1.0 && (got / hand - 1.0).abs() > near {
                off.push(format!("{n} {share} {}: {got} for {hand}", k.0));
            }
        }
    }
    assert!(off.is_empty(), "{off:#?}");
}

/// How much more than friction has is asked, in words a person can use (SR1911): it was "about 4128935.23 % more of it".
#[test]
fn a_share_past_all_measure_is_said_in_words() {
    let said = |by: f64| FeaError::ContactSlips { bodies: [0, 1], mu: 0.2, by: Some(by) }.to_string();
    assert!(said(0.0107).contains("ask about 1.07 % more of it than it has"));
    assert!(said(2.5).contains("ask about 2.5 times more of it than it has"));
    assert!(said(41289.0).contains("ask a hundred times more of it, and over, than it has") && !said(41289.0).contains('%'));
}
