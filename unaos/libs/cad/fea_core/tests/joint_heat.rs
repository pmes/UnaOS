// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-JOINT-HEAT (SR1904): the heat a joint lets across follows what presses it, h = h0 (p / p0)^0.95, and none crosses where it is open.
//! * TWO BARS end to end at three pressures: three resistances in a row.
//! * A STIFF BLOCK ON A THIN SOFT LAYER, pressed off its middle: the pressure is a triangle, by statics alone, and the heat its integral.
//! * A STIFF RING ON A THIN SOFT RING, pressed evenly and then tipped until half of it is off: the pressure grows as the distance from the middle.
//! * THE TURNS: warm bars bow at their ends and press unevenly, which takes more than two; a rod that shuts its gap by its own warmth has none.

mod bench;
mod bonded_common;
use bench::name_where;
use bonded_common::*;
use fea_core::bonded::{BondedStudy, MOST_TURNS, POWER, TURN_REL, run_warmed, temperatures};
use fea_core::contact::Contact;
use fea_core::{FeaError, Heat, Load, Support, Temperatures};
use geom_core::Vec3;
use material_core::{Basis, Field, Material, Model, Provenance, Sourced, Unit};
use sketch_core::Profile;
use std::f64::consts::PI;

/// `id` of the library with this stiffness (MPa) and ratio, and next to no growth when warm.
fn still(id: &str, young: f64, poisson: f64) -> Material {
    let mut m = lib(id);
    let Model::Isotropic(i) = &mut m.model else { panic!() };
    let of = |x: f64, u: Unit| Sourced::new(x, u, Basis::Typical, "made up for a test", Provenance::Recalled).ok();
    (i.young, i.poisson, i.expansion) = (of(young, Unit::MPa), of(poisson, Unit::One), of(1e-9, Unit::MicroPerK));
    m
}

/// N/(s K).
fn k(m: &Material) -> f64 {
    m.field(Field::Conductivity).unwrap().value()
}

fn touch(slides: bool, h0: f64) -> Contact {
    Contact { bodies: [0, 1], slides, mu: None, over: 0.0, crown: None, conductance: Some(h0) }
}

fn held(p: &Pieces, b: usize, at: f64, on: impl Fn(Vec3) -> bool) -> (usize, Heat) {
    (b, Heat::Held { face: name_where(&p.mesh[b], on), at })
}

fn bars(n: usize) -> Pieces {
    let zs: Vec<f64> = steps(0.0, 15.0, 2).into_iter().chain(steps(15.0, 40.0, 3).into_iter().skip(1)).collect();
    let g = steps(0.0, 10.0, n);
    pieces(vec![boxb([0.0; 3], [10.0, 10.0, 15.0]), boxb([0.0, 0.0, 15.0], [10.0, 10.0, 40.0])], [&g, &g, &zs], |c| (c.z > 15.0) as usize, |x| x)
}

/// The lower bar on a floor, both free to swell, `press` MPa on the upper one's end; 90 K below and 0 above; 4000 W/(m2 K) at 5 MPa.
fn end_to_end<'a>(p: &'a Pieces, m: [&'a Material; 2], press: f64) -> (BondedStudy<'a>, Vec<(usize, Heat)>) {
    let mut s = p.study(&m);
    s.supports = vec![(0, Support::Roller { face: name_where(&p.mesh[0], |x| x.z == 0.0) })];
    for b in 0..2 {
        for on in [(|x: Vec3| x.x == 0.0) as fn(Vec3) -> bool, |x| x.y == 0.0] {
            s.supports.push((b, Support::Roller { face: name_where(&p.mesh[b], on) }));
        }
    }
    s.loads = vec![(1, Load::Pressure { face: name_where(&p.mesh[1], |x| x.z == 40.0), p: press })];
    s.contacts = vec![touch(true, 4000.0)];
    s.follows = vec![Some(5.0)];
    (s, vec![held(p, 0, 90.0, |x| x.z == 0.0), held(p, 1, 0.0, |x| x.z == 40.0)])
}

#[test]
fn two_bars_pressed_end_to_end() {
    let (a, b) = (still("steel-s235", 210_000.0, 0.3), still("al-6061-t6", 68_900.0, 0.33));
    let p = bars(2);
    for press in [1.0, 5.0, 20.0] {
        let (s, heats) = end_to_end(&p, [&a, &b], press);
        let (r, t) = run_warmed(&s, &heats, &mut |_| true).unwrap();
        let h = 4000.0 * (press / 5.0f64).powf(POWER);
        let watts = 100.0 * 90.0 / (15.0 / k(&a) + 1.0 / (h * 1e-3) + 25.0 / k(&b)) / 1e3;
        let j = &t.joints[0];
        println!("{press} MPa: {:.6} W, by hand {watts:.6}; {} W/(m2 K), by hand {h}; {:?}\n  {}", j.watts, j.follows.unwrap()[1], t.turns.unwrap(), j.words("c1", &["low".into(), "high".into()]));
        assert!((j.watts / watts - 1.0).abs() < 1e-9 && (j.follows.unwrap()[1] / h - 1.0).abs() < 1e-9 && j.follows.unwrap()[2] == 0.0);
        assert!((j.drop / (watts * 1e3 / 100.0 / (h * 1e-3)) - 1.0).abs() < 1e-9 && (t.into[0] - j.watts).abs() < 1e-9);
        assert!((r.contacts[0].mean() / press - 1.0).abs() < 1e-9);
    }
}

/// Both parts all but at one temperature each (the joint lets so little by): what crosses is the conductance summed over the face.
fn all_through(t: &Temperatures, warm: f64) -> f64 {
    -t.joints[0].watts / (warm * 1e-6)
}

const SOFT: f64 = 100.0;

/// The upper body 1e4 times as stiff as the layer 0 under it, which does not swell sideways.
fn on_a_layer<'a>(p: &'a Pieces, m: &'a [Material; 2], slides: bool) -> BondedStudy<'a> {
    let mut s = p.study(&[&m[0], &m[1]]);
    s.supports = vec![(0, Support::Fixed { face: name_where(&p.mesh[0], |x| x.z == 0.0) })];
    s.contacts = vec![touch(slides, 1.0)];
    s.follows = vec![Some(2.0)];
    s
}

fn layered() -> [Material; 2] {
    [still("steel-s235", SOFT, 0.0), still("steel-s235", 1e4 * SOFT, 0.0)]
}

/// Off its middle by e past a sixth of its length L it presses 3 (L / 2 - e) of it, 2 P / (b 3 (L / 2 - e)) at the edge and nought where it lifts.
#[test]
fn a_block_half_off_lets_heat_through_where_it_presses() {
    let (len, wide, high) = (24.0, 4.0, 13.0);
    let p = pieces(vec![boxb([0.0; 3], [len, wide, 1.0]), boxb([0.0, 0.0, 1.0], [len, wide, high])], [&steps(0.0, len, 24), &[0.0, 4.0], &[0.0, 1.0, 7.0, high]], |c| (c.z > 1.0) as usize, |x| x);
    let m = layered();
    let heats = vec![held(&p, 0, 0.0, |x| x.z == 0.0), held(&p, 1, 50.0, |x| x.z == high)];
    let load = 300.0;
    for e in [0.0, 8.0] {
        let mut s = on_a_layer(&p, &m, true);
        for b in 0..2 {
            s.supports.push((b, Support::Roller { face: name_where(&p.mesh[b], |x| x.y == 0.0) }));
        }
        s.supports.push((1, Support::Point { at: Vec3::new(0.0, 0.0, high), axes: [true, false, false] }));
        let top = || name_where(&p.mesh[1], |x: Vec3| x.z == high);
        s.loads = vec![(1, Load::Force { face: top(), total: Vec3::Z * -load }), (1, Load::Moment { face: top(), moment: Vec3::Y * (load * e) })];
        let (r, t) = run_warmed(&s, &heats, &mut |_| true).unwrap();
        // The heat's own way through the layer and the block is a thousandth of the joint's.
        let hand = if e == 0.0 {
            (load / (len * wide) / 2.0f64).powf(POWER) * len * wide
        } else {
            let on = 3.0 * (len / 2.0 - e);
            let most = 2.0 * load / (wide * on);
            println!("pressed {:.4} of it, by hand {:.4}; the most {:.4} MPa, by hand {most:.4}", r.contacts[0].pressed / r.contacts[0].area, on / len, r.contacts[0].highest().unwrap().0);
            (most / 2.0).powf(POWER) * wide * on / (POWER + 1.0)
        };
        let (got, [_, _, open]) = (all_through(&t, 50.0), t.joints[0].follows.unwrap());
        println!("off by {e}: {got:.4} by hand {hand:.4} ({:+.2} %); {:.3} of the face apart; {:?}", 100.0 * (got / hand - 1.0), open, t.turns.unwrap());
        assert!((got / hand - 1.0).abs() < if e == 0.0 { 2e-3 } else { 0.01 });
        assert!((open - if e == 0.0 { 0.0 } else { 0.5 }).abs() < 0.05, "a cell pressed at one corner counts as pressed");
        // The whole face taken to conduct as its mean pressure does would let by much more.
        if e > 0.0 {
            assert!(t.joints[0].words("c1", &["layer".into(), "block".into()]).contains("of the face they are apart and nothing crosses: the air there lets a little by, which is left out, so what is behind reads hotter than it is"));
        }
    }
}

fn polar(x: Vec3) -> Vec3 {
    let (c, s) = if x.y == 0.0 || x.y == 2.0 * PI { (1.0, 0.0) } else { (x.y.cos(), x.y.sin()) };
    Vec3::new(x.x * c, x.x * s, x.z)
}

/// A curved rim: 6 to 16. Half of it off (tipped a little beside the corners of the mesh, which would else lie on the line it lifts at), p = c x where x > 0: P = c 2/3 (R^3 - r^3), M = c pi / 8 (R^4 - r^4).
#[test]
#[ignore = "release: 10,725 DOF, four cases with their turns"]
fn a_ring_pressed_evenly_and_then_tipped() {
    let (a, b) = (6.0f64, 16.0f64);
    let ring = || Profile { outer: bench::circle(0.0, 0.0, b, 2.0 * PI, 0), holes: vec![bench::circle(0.0, 0.0, a, -2.0 * PI, 1)] };
    let p = pieces(vec![body(&ring(), 0.0, 1.0), body(&ring(), 1.0, 9.0)], [&steps(a, b, 5), &steps(0.0, 2.0 * PI, 32), &[0.0, 1.0, 9.0]], |c| (c.z > 1.0) as usize, polar);
    let m = layered();
    let heats = vec![held(&p, 0, 0.0, |x| x.z == 0.0), held(&p, 1, 50.0, |x| x.z == 9.0)];
    let load = 2000.0;
    let arm = PI / 8.0 * (b.powi(4) - a.powi(4)) / (2.0 / 3.0 * (b.powi(3) - a.powi(3)));
    let area = PI * (b * b - a * a);
    // The integral of cos^n over the half turn.
    let turn: f64 = (0..20_000).map(|i| (-PI / 2.0 + (i as f64 + 0.5) * PI / 20_000.0).cos().powf(POWER) * PI / 20_000.0).sum();
    for slides in [true, false] {
        for tipped in [false, true] {
            let mut s = on_a_layer(&p, &m, slides);
            let top = || name_where(&p.mesh[1], |x: Vec3| x.z == 9.0);
            if slides {
                s.supports.push((1, Support::Point { at: Vec3::new(b, 0.0, 9.0), axes: [true, true, false] }));
                s.supports.push((1, Support::Point { at: Vec3::new(-b, 0.0, 9.0), axes: [false, true, false] }));
            }
            s.loads = vec![(1, Load::Force { face: top(), total: Vec3::Z * -load })];
            if tipped {
                s.loads.push((1, Load::Moment { face: top(), moment: Vec3::new(-0.1f64.sin(), 0.1f64.cos(), 0.0) * (load * arm) }));
            }
            if !slides {
                // FEA-GRIPS-UNLIKE (SR1909): gripped whatever it takes, a joint with heat across it is refused; with a friction it is answered.
                assert!(matches!(run_warmed(&s, &heats, &mut |_| true), Err(FeaError::GripsUnlike { bodies: [0, 1] })));
                s.contacts[0].mu = Some(0.2);
            }
            let (_, t) = run_warmed(&s, &heats, &mut |_| true).unwrap();
            let hand = if tipped {
                let c = load / (2.0 / 3.0 * (b.powi(3) - a.powi(3)));
                (c / 2.0).powf(POWER) * turn * (b.powf(POWER + 2.0) - a.powf(POWER + 2.0)) / (POWER + 2.0)
            } else {
                (load / area / 2.0).powf(POWER) * area
            };
            let (got, [_, _, open]) = (all_through(&t, 50.0), t.joints[0].follows.unwrap());
            println!("slides {slides}, tipped {tipped}: {got:.4} by hand {hand:.4} ({:+.2} %); {open:.3} of the face apart; {:?}", 100.0 * (got / hand - 1.0), t.turns.unwrap());
            assert!((got / hand - 1.0).abs() < if tipped { 0.015 } else { 0.004 });
            assert!((open - if tipped { 0.5 } else { 0.0 }).abs() < 0.07);
        }
    }
}

/// Steel on aluminium as they are: a bar warm at one end bows its other end, and the two do not bow alike, so they press unevenly and the heat goes
/// where they press. More than two turns; and one more turn by hand from the answer changes nothing.
#[test]
fn warm_bars_take_their_turns() {
    let (a, b) = (lib("steel-s235"), lib("al-6061-t6"));
    let p = bars(4);
    let (s, heats) = end_to_end(&p, [&a, &b], 5.0);
    let (r, t) = run_warmed(&s, &heats, &mut |_| true).unwrap();
    let turns = t.turns.unwrap();
    let c = &r.contacts[0];
    println!("{turns:?}; pressed over {:.3} of it, up to {:.2} MPa; {}", c.pressed / c.area, c.highest().unwrap().0, t.joints[0].words("c1", &["low".into(), "high".into()]));
    assert!(turns.count > 2 && turns.count < MOST_TURNS && turns.warmth <= TURN_REL && turns.press <= TURN_REL);
    assert!(c.highest().unwrap().0 > 1.5 * 5.0, "the ends bow");
    assert!((c.force / 500.0 - 1.0).abs() < 1e-9 && t.apart < 1e-6);
}

/// A rod kept hot at one end that touches a cold wall only because it is warm: touching it cools and shrinks. Its turns swing for ever.
#[test]
fn a_joint_whose_turns_never_agree_is_refused() {
    let m = lib("al-6061-t6");
    let p = pieces(vec![boxb([0.0; 3], [4.0, 4.0, 50.0]), boxb([0.0, 0.0, 50.0], [4.0, 4.0, 54.0])], [&[0.0, 4.0], &[0.0, 4.0], &steps(0.0, 50.0, 5).into_iter().chain([54.0]).collect::<Vec<_>>()], |c| (c.z > 50.0) as usize, |x| x);
    let mut s = p.study(&[&m, &m]);
    s.supports = vec![(0, Support::Fixed { face: name_where(&p.mesh[0], |x| x.z == 0.0) }), (1, Support::Fixed { face: name_where(&p.mesh[1], |x| x.z == 54.0) })];
    // It would grow by 0.118 mm; the gap is 0.09.
    s.contacts = vec![Contact { crown: Some(|_| 0.09), ..touch(true, 50_000.0) }];
    s.follows = vec![Some(1.0)];
    let heats = vec![held(&p, 0, 100.0, |x| x.z == 0.0), held(&p, 1, 0.0, |x| x.z == 54.0)];
    let e = run_warmed(&s, &heats, &mut |_| true).unwrap_err();
    println!("{e}");
    assert!(matches!(e, FeaError::HeatTurns { turns: MOST_TURNS, warmth, .. } if warmth > 0.01) && !e.to_string().contains(" 0.00 %"), "{e}");
    assert!(e.to_string().contains("Such a joint can have no state it settles in"));
    // Heat alone has nothing that presses it.
    let e = temperatures(&s, &heats, &mut |_| true).unwrap_err();
    println!("{e}");
    assert!(matches!(e, FeaError::HeatNotPressed { bodies: [0, 1] }));
}

/// Without a pressure to follow nothing moves: the same bits as the two solves by themselves.
#[test]
fn a_conductance_that_follows_nothing_is_the_old_one() {
    let (a, b) = (lib("steel-s235"), lib("al-6061-t6"));
    let p = bars(2);
    let (mut s, heats) = end_to_end(&p, [&a, &b], 5.0);
    s.follows.clear();
    let t = temperatures(&s, &heats, &mut |_| true).unwrap();
    s.follows = vec![None];
    let u = temperatures(&s, &heats, &mut |_| true).unwrap();
    assert_eq!(t, u);
    let fnv = |h: u64, x: f64| x.to_bits().to_le_bytes().iter().fold(h, |h, b| (h ^ *b as u64).wrapping_mul(0x100000001b3));
    let d = t.at.iter().chain([&t.joints[0].watts, &t.joints[0].drop]).fold(0xcbf29ce484222325, |h, x| fnv(h, *x));
    // Taken on bc9f50eac, before any of this was written.
    assert_eq!(d, 0x4ba21d86bffe8d36, "{d:016x}");
}
