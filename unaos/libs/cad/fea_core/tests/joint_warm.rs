// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-BOLT-HEAT (SR1905): a joint warmed after its bolt is tightened. A shank L_b long between stiff heads, a sleeve L_c long under them: warmed by
//! t_b and t_c they would grow apart by a_c t_c L_c - a_b t_b L_b, and the bolt pulls with that over 1/k_b + 1/k_c more.
//! * BOTH WAYS ROUND: the sleeve grows more (tighter), the bolt grows more (looser, and open at one temperature: held at 0.99 of it, off at 1.01).
//! * THE WARMTH that lets a TIPPED joint's curved rim lift, at both its sides.
//! * THE ORDER: tightened warm and then cooled; warmed and cooled again; heat that comes from one end; heat that crosses as it is pressed.

mod bench;
mod bonded_common;
use bench::{name_where, quarter_annulus};
use bonded_common::*;
use fea_core::bonded::{BondedStudy, POWER, run, run_swung, run_warmed, run_watched, temperatures};
use fea_core::contact::{Bolt, Contact};
use fea_core::{Cycle, FeaError, Heat, Load, Support};
use geom_core::Vec3;
use material_core::{Basis, Field, Material, Model, Provenance, Sourced, Unit};
use sketch_core::Profile;
use std::f64::consts::PI;

const HALF: f64 = PI;
const LB: f64 = 22.0;
const LC: f64 = 20.0;
const EB: f64 = 210_000.0;
const EC: f64 = 70_000.0;
/// What steel and aluminium grow by (1/K).
const LESS: f64 = 12e-6;
const MORE: f64 = 23.6e-6;

/// A made-up isotropic metal: E, no ratio, `grows` in 1e-6/K, and what it conducts.
fn made(young: f64, grows: f64, conducts: f64) -> Material {
    let mut m = lib("steel-s235");
    let of = |x: f64, u: Unit| Sourced::new(x, u, Basis::Typical, "made up for a test", Provenance::Recalled).ok();
    let Model::Isotropic(i) = &mut m.model else { panic!() };
    (i.young, i.poisson, i.expansion, i.conductivity) = (of(young, Unit::MPa), of(0.0, Unit::One), of(grows, Unit::MicroPerK), of(conducts, Unit::WPerMK));
    m
}

fn metals(ab: f64, ac: f64) -> [Material; 3] {
    [made(EB, ab * 1e6, 50.0), made(2e11, 1e-9, 1e9), made(EC, ac * 1e6, 200.0)]
}

fn polar(x: Vec3) -> Vec3 {
    let (c, s) = if x.y == 0.0 || x.y == 2.0 * PI { (1.0, 0.0) } else if x.y == HALF / 2.0 { (0.0, 1.0) } else { (x.y.cos(), x.y.sin()) };
    Vec3::new(x.x * c, x.x * s, x.z)
}

fn touch(bodies: [usize; 2], mu: Option<f64>) -> Contact {
    Contact { bodies, slides: mu.is_none(), mu, over: 0.0, crown: None, conductance: None }
}

/// The shank 0, the heads 1 (above) and 2, the sleeve 3, its stiff pads 4 (above) and 5. `whole`: all the way round; else a quarter.
fn parts(whole: Option<usize>) -> Pieces {
    // All the way round in 24 steps, the sleeve's wall in so many.
    let (n, wall) = (if whole.is_some() { 24 } else { 4 }, steps(8.0, 12.0, whole.unwrap_or(1)));
    let ring = |a: f64, b: f64, lo: f64, hi: f64| {
        let round = Profile { outer: bench::circle(0.0, 0.0, b, 2.0 * PI, 0), holes: vec![bench::circle(0.0, 0.0, a, -2.0 * PI, 1)] };
        body(&if whole.is_some() { round } else { quarter_annulus(a, b) }, lo, hi)
    };
    let zs: Vec<f64> = [-5.0, -1.0].into_iter().chain(steps(0.0, LC, 2)).chain([21.0, 25.0]).collect();
    pieces(
        vec![ring(5.0, 7.0, -1.0, 21.0), ring(5.0, 12.0, 21.0, 25.0), ring(5.0, 12.0, -5.0, -1.0), ring(8.0, 12.0, 0.0, 20.0), ring(8.0, 12.0, 20.0, 21.0), ring(8.0, 12.0, -1.0, 0.0)],
        [&[vec![5.0, 7.0], wall].concat(), &steps(0.0, if whole.is_some() { 2.0 * PI } else { HALF / 2.0 }, n), &zs],
        |c| if c.z > 21.0 { 1 } else if c.z < -1.0 { 2 } else if c.x < 7.0 { 0 } else if c.x < 8.0 { NONE } else if c.z > 20.0 { 4 } else if c.z < 0.0 { 5 } else { 3 },
        polar,
    )
}

/// A quarter, tightened to `force` in step 1.
fn quarter<'a>(p: &'a Pieces, m: &'a [Material; 3], mu: Option<f64>, force: f64) -> BondedStudy<'a> {
    quarter_of(p, [&m[0], &m[1], &m[1], &m[2], &m[1], &m[1]], mu, force)
}

fn quarter_of<'a>(p: &'a Pieces, m: [&'a Material; 6], mu: Option<f64>, force: f64) -> BondedStudy<'a> {
    let mut s = p.study(&m);
    for b in 0..6 {
        for on in [(|x: Vec3| x.x == 0.0) as fn(Vec3) -> bool, |x| x.y == 0.0] {
            s.supports.push((b, Support::Roller { face: name_where(&p.mesh[b], on) }));
        }
    }
    s.supports.push((2, Support::Roller { face: name_where(&p.mesh[2], |x| x.z == -5.0) }));
    s.contacts = vec![touch([4, 3], mu), touch([5, 3], mu)];
    s.bolts = vec![bolt(p, force)];
    s
}

fn bolt(p: &Pieces, force: f64) -> Bolt {
    Bolt { body: 0, face: name_where(&p.mesh[0], |x| (x.x.hypot(x.y) - 7.0).abs() < 1e-9), force, step: 1 }
}

fn warmed(s: &mut BondedStudy, by: f64, step: usize) {
    s.loads.push((0, Load::Temperature { delta: by }));
    s.load_steps.push(step);
}

/// N/mm of the shank and the sleeve, `share` of the way round, drawn with `n` arcs of a parabola to a quarter: a ring has this much of a round one's area.
fn springs(share: f64, n: usize) -> [f64; 2] {
    let a = PI / 4.0 / n as f64;
    let drawn = share * PI * a.sin() * (1.0 + (1.0 - a.cos()) / 3.0) / a;
    [EB * drawn * 24.0 / LB, EC * drawn * 80.0 / LC]
}

/// How much more the bolt pulls with when the shank is `tb` and the sleeve `tc` warmer.
fn more(share: f64, [ab, ac]: [f64; 2], tb: f64, tc: f64) -> f64 {
    let [kb, kc] = springs(share, if share == 1.0 { 6 } else { 4 });
    (ac * tc * LC - ab * tb * LB) / (1.0 / kb + 1.0 / kc)
}

fn forces(s: &BondedStudy) -> Vec<f64> {
    run(s).unwrap_or_else(|e| panic!("{e}")).history.unwrap().bolts[0].forces.clone()
}

#[test]
fn warmed_both_ways_round() {
    let p = parts(None);
    let f = 1000.0;
    // The sleeve grows more: tighter as it warms, by as much looser as it cools.
    let m = metals(LESS, MORE);
    for (mu, by) in [(None, 20.0), (None, -20.0), (Some(0.2), 20.0)] {
        let mut s = quarter(&p, &m, mu, f);
        warmed(&mut s, by, 2);
        let r = run(&s).unwrap();
        let h = r.history.unwrap();
        let (got, hand) = (h.bolts[0].forces[1], f + more(0.25, [LESS, MORE], by, by));
        println!("steel in aluminium {by:+} K, mu {mu:?}: {got:.6} N, by hand {hand:.6}; the clamp {:.6}; the ends rub {:.2e} mm", h.steps[1][0].force, h.steps[1][0].far);
        assert!((got / hand - 1.0).abs() < 5e-6 && (h.steps[1][0].force / hand - 1.0).abs() < 5e-6, "{got} {hand}");
    }
    // The bolt grows more: it lets go at one temperature.
    let m = metals(MORE, LESS);
    let opens = -f / more(0.25, [MORE, LESS], 1.0, 1.0);
    for (share, mu) in [(0.5, None), (0.99, None), (1.01, None), (0.99, Some(0.2)), (1.01, Some(0.2))] {
        let mut s = quarter(&p, &m, mu, f);
        warmed(&mut s, share * opens, 2);
        let h = run(&s).unwrap_or_else(|e| panic!("{share}, {mu:?}: {e}")).history.unwrap();
        let got = h.bolts[0].forces[1];
        println!("aluminium in steel, {share} of {opens:.3} K, mu {mu:?}: {got:.6} N; the clamp {:.2e} and pressed over {:.1} mm2", h.steps[1][0].force, h.steps[1][0].pressed);
        if share < 1.0 {
            assert!((got - (1.0 - share) * f).abs() < 1e-5 * f, "{got}");
            assert!(h.steps[1][0].pressed > 60.0);
        } else {
            assert!(got.abs() < 1e-6 * f && h.steps[1][0].force < 1e-6 * f, "{got}");
        }
    }
    // All of one metal: a joint warmed all over grows as one and nothing changes, but for the pads' two millimetres, which do not grow.
    let m = metals(LESS, LESS);
    let mut s = quarter(&p, &m, None, f);
    warmed(&mut s, 50.0, 2);
    let (got, hand) = (forces(&s)[1], f + more(0.25, [LESS, LESS], 50.0, 50.0));
    println!("one metal, 50 K: {got:.6}, by hand {hand:.6}");
    assert!((got / hand - 1.0).abs() < 5e-6);
}

#[test]
fn the_order_tells() {
    let p = parts(None);
    let m = metals(LESS, MORE);
    let f = 1000.0;
    let dt = 30.0;
    let by = more(0.25, [LESS, MORE], dt, dt);
    // Warm, then tightened, then cooled: the bolt was drawn up on a sleeve that was longer, and loses that.
    let mut s = quarter(&p, &m, None, f);
    s.bolts[0].step = 2;
    warmed(&mut s, dt, 1);
    warmed(&mut s, -dt, 3);
    let got = forces(&s);
    println!("tightened warm: {got:.6?}, by hand {:.6} at the end", f - by);
    assert!((got[1] / f - 1.0).abs() < 1e-8 && (got[2] / (f - by) - 1.0).abs() < 5e-6);
    // Tightened, warmed, cooled: back where it was.
    let mut s = quarter(&p, &m, None, f);
    warmed(&mut s, dt, 2);
    warmed(&mut s, -dt, 3);
    let got = forces(&s);
    println!("there and back: {got:.6?}, by hand {:.6} between", f + by);
    assert!((got[1] / (f + by) - 1.0).abs() < 5e-6 && (got[2] / f - 1.0).abs() < 1e-6);
    // And a load after that is shared as in a cold joint: warm and tighter, it opens later.
    let [kb, kc] = springs(0.25, 4);
    let share = kb / (kb + kc);
    for times in [0.99, 1.01] {
        let mut s = quarter(&p, &m, None, f);
        warmed(&mut s, dt, 2);
        let up = times * (f + by) / (1.0 - share);
        s.loads.push((1, Load::Force { face: name_where(&p.mesh[1], |x| x.z == 25.0), total: Vec3::Z * up }));
        s.load_steps.push(3);
        let r = run(&s).unwrap();
        let h = r.history.unwrap();
        let hand = if times < 1.0 { f + by + share * up } else { up };
        println!("warm and pulled {times} of what opens it: {:.6} N, by hand {hand:.6}; the clamp {:.2e}", h.bolts[0].forces[2], h.steps[2][0].force);
        assert!((h.bolts[0].forces[2] / hand - 1.0).abs() < 1e-5 && (h.steps[2][0].force < 1e-6 * f) == (times > 1.0));
    }
    // What the bolt's own fatigue is read from: the swing is the cold joint's, the mean the warm one's.
    let mut s = quarter(&p, &m, None, f);
    warmed(&mut s, dt, 2);
    s.loads.push((1, Load::Force { face: name_where(&p.mesh[1], |x| x.z == 25.0), total: Vec3::Z * 600.0 }));
    s.load_steps.push(3);
    let (on, _) = run_swung(&s, Cycle::ZeroToMax, &mut |_| true).unwrap();
    let b = &on.history.as_ref().unwrap().bolts[0];
    println!("it swings from {:.6} to {:.6} N, by hand {:.6} to {:.6}", b.other.unwrap(), b.forces[2], f + by, f + by + share * 600.0);
    assert!((b.other.unwrap() / (f + by) - 1.0).abs() < 1e-5 && (b.forces[2] / (f + by + share * 600.0) - 1.0).abs() < 1e-5);
    // The warmth itself does not swing.
    s.loads.pop();
    s.load_steps.pop();
    let e = run_swung(&s, Cycle::ZeroToMax, &mut |_| true).unwrap_err();
    println!("{e}");
    assert!(matches!(e, FeaError::HeatSwings) && e.to_string().contains("a later step="));
}

/// TIPPED: a moment on the upper head presses one side of the sleeve's curved rim more and the other less, as each of shank and sleeve bends by its own
/// E I / L. The bolt grows more: there is one warmth at which the rim begins to lift. A corner shows what presses the metal round it, not the
/// rim's own line, so on a mesh the rim lifts late: by 3.4 % with two cells in
/// the wall and 2.1 % with four.
#[test]
#[ignore = "release: 16,170 and 23,814 DOF, four solves of each"]
fn the_warmth_that_lets_a_tipped_rim_lift() {
    let f = 8000.0;
    let m = metals(MORE, LESS);
    let turn = |e: f64, a: f64, b: f64, l: f64| e * PI / 4.0 * (b.powi(4) - a.powi(4)) / l;
    let (kb, kc) = (turn(EB, 5.0, 7.0, LB), turn(EC, 8.0, 12.0, LC));
    let (area, inertia) = (PI * 80.0, PI / 4.0 * (12.0f64.powi(4) - 8.0f64.powi(4)));
    let tip = 15_000.0;
    let edge = tip * kc / (kb + kc) * 12.0 / inertia;
    let lifts = (edge * area - f) / more(1.0, [MORE, LESS], 1.0, 1.0);
    let mut late = Vec::new();
    for wall in [2, 4] {
        let p = parts(Some(wall));
        // How much of the face is pressed, and the least and the most any corner is pressed with.
        let at = |share: f64| {
            let mut s = p.study(&[&m[0], &m[1], &m[1], &m[2], &m[1], &m[1]]);
            s.supports = vec![(2, Support::Fixed { face: name_where(&p.mesh[2], |x| x.z == -5.0) })];
            // Glued to a pad that does not grow, the sleeve would bend all the way up: it slides on both, held in the middle of its height.
            for (x, axes) in [(12.0, [true, true, false]), (-12.0, [false, true, false])] {
                s.supports.push((3, Support::Point { at: Vec3::new(x, 0.0, LC / 2.0), axes }));
            }
            s.contacts = vec![touch([4, 3], None), touch([5, 3], None)];
            s.bolts = vec![bolt(&p, f)];
            s.loads = vec![(1, Load::Moment { face: name_where(&p.mesh[1], |x| x.z == 25.0), moment: Vec3::new(-0.1f64.sin(), 0.1f64.cos(), 0.0) * tip })];
            s.load_steps = vec![2];
            warmed(&mut s, share * lifts, 3);
            let r = run(&s).unwrap_or_else(|e| panic!("{share}: {e}"));
            let c = &r.contacts[0];
            let (left, pull) = (f + share * lifts * more(1.0, [MORE, LESS], 1.0, 1.0), r.history.as_ref().unwrap().bolts[0].forces[2]);
            let least = c.corners.iter().filter_map(|k| k.pressure).fold(f64::INFINITY, f64::min);
            let (open, most) = (c.corners.iter().filter(|k| !k.closed).count(), c.highest().unwrap().0);
            println!("wall of {wall}, {share:.4} of {lifts:.2} K: the bolt {pull:.4} N, by hand {left:.4}; {open} corners open, {least:.4} to {most:.4} MPa, by hand {:.4} to {:.4}", left / area - edge, left / area + edge);
            assert!((pull / left - 1.0).abs() < if open == 0 { 1e-4 } else { 5e-3 });
            assert!((most / (left / area + edge) - 1.0).abs() < 0.045);
            (open, least)
        };
        let (cold, warm) = (at(0.0).1, at(0.9).1);
        let mine = 0.9 * cold / (cold - warm);
        assert_eq!(at(0.99 * mine).0, 0);
        assert!(at(1.01 * mine).0 > 0);
        late.push(mine);
    }
    println!("it lifts at {late:?} of what the hand says, at {:.4} drawn on to no cells", 2.0 * late[1] - late[0]);
    assert!(late[1] - 1.0 < 0.65 * (late[0] - 1.0) && (2.0 * late[1] - late[0] - 1.0).abs() < 0.015);
}

/// Heat put in at one head and taken out at the other: the shank is warm at one end and cold at the other, the sleeve as warm as the head it takes its
/// heat from. What they would grow by hangs on their mean temperatures alone.
#[test]
fn heat_that_comes_from_one_end() {
    let p = parts(None);
    let m = metals(LESS, MORE);
    let f = 1000.0;
    let hot = 60.0;
    let ends = |hot: f64| [(1, 25.0, hot), (2, -5.0, 0.0)].map(|(b, z, at)| (b, Heat::Held { face: name_where(&p.mesh[b], |x| x.z == z), at })).to_vec();
    for (upper, tc) in [(Some(1e5), hot), (None, 0.0)] {
        let mut s = quarter(&p, &m, None, f);
        // It takes its heat from one of them alone.
        s.contacts[if upper.is_some() { 0 } else { 1 }].conductance = Some(1e5);
        s.heat_step = Some(2);
        let t = temperatures(&s, &ends(hot), &mut |_| true).unwrap();
        let mut w = s.clone();
        w.heat = Some(&t);
        let got = forces(&w);
        let hand = f + more(0.25, [LESS, MORE], hot / 2.0, tc);
        println!("the sleeve at {tc} K, the shank at {} in the middle: {:.6} N, by hand {hand:.6}", hot / 2.0, got[1]);
        assert!((got[0] / f - 1.0).abs() < 1e-8 && (got[1] / hand - 1.0).abs() < 1e-5, "{got:?} {hand}");
    }
    // Through both ends of the sleeve, as each is pressed: h = h0 (p / p0)^0.95, p the bolt's pull over the ring, and that by the mean warmth of both.
    let mut s = quarter(&p, &m, None, f);
    for c in &mut s.contacts {
        c.conductance = Some(20_000.0);
    }
    s.follows = vec![Some(10.0); 2];
    s.heat_step = Some(2);
    let ring = PI * 20.0;
    // A sleeve warmer at one end than the other dishes its ends by a g r^2 / 2: one is pressed more at its bore, the other at its rim, and lets a little
    // more through than the other: the sleeve is no longer half as warm as the hot end, but by what it loses in the two.
    for (hot, off) in [(15.0, 5e-5), (60.0, 3e-4)] {
        let (r, t) = run_warmed(&s, &ends(hot), &mut |_| true).unwrap();
        let drops = [t.joints[0].drop, t.joints[1].drop].map(f64::abs);
        let pull = f + more(0.25, [LESS, MORE], hot / 2.0, (hot - drops[0] + drops[1]) / 2.0);
        let h = 20_000.0 * (pull / ring / 10.0f64).powf(POWER) * 1e-3;
        let watts = hot / (2.0 / (h * ring) + LC / (m[2].field(Field::Conductivity).unwrap().value() * ring)) / 1e3;
        let got = &r.history.as_ref().unwrap().bolts[0].forces;
        let c = &r.contacts[0];
        println!("as they are pressed, {hot} K: {:.6} N, by hand {pull:.6}; {:.6} W across, by hand {watts:.6}; {drops:.4?} K across the two; pressed over {:.3}; {:?}", got[1], t.joints[0].watts, c.pressed / c.area, t.turns.unwrap());
        assert!(r.contacts.iter().all(|c| c.corners.iter().all(|k| k.closed)));
        assert!((got[1] / pull - 1.0).abs() < off && (t.joints[0].watts.abs() / watts - 1.0).abs() < 2e-3);
    }
    // And where nothing else goes on in the heat's step, the step is not empty.
    assert!(run_watched(&s, &mut |_| true).is_ok());
}

/// SR1906: what a bolt's own shortening strains it by stresses nothing, and is no strain energy. A shank pulled evenly holds as much of it in the places left
/// out as of its volume; before, its share read 0.00 %, or 239 % of the whole when it was cold too, and a factor the rule withholds was given.
#[test]
fn what_is_left_out_of_a_bolt_is_its_share() {
    let p = parts(None);
    let m = metals(LESS, LESS);
    for by in [0.0, -40.0] {
        let mut s = quarter(&p, &m, None, 1000.0);
        if by != 0.0 {
            warmed(&mut s, by, 2);
        }
        let r = run(&s).unwrap();
        let x = r.bodies[0].settled.as_ref().expect("its ends are glued to another metal");
        println!("{by} K: {:.5} of the shank's volume left out, {:.5} of its strain energy", x.left_out, x.loaded_out);
        // Cold, its ends are held out of their own size as well, and they are what is left out.
        assert!(if by == 0.0 { (x.loaded_out / x.left_out - 1.0).abs() < 2e-3 } else { x.loaded_out > x.left_out && x.loaded_out <= 1.0 });
    }
}

/// FEA-WARM-SHARE (SR1907): a bolt's energy is that of its pull, N^2 L / (2 E A), and neither its shortening nor its warmth; one that has let go
/// holds none, and says so, and so does what it held.
#[test]
fn a_bolt_has_the_energy_of_its_pull() {
    let p = parts(None);
    let f = 1000.0;
    let [kb, kc] = springs(0.25, 4);
    // Heads and pads grow with the shank they are glued to, or they would stress it by holding it back across: 22 less the pads' 2, on 20.
    let (shank, clamped) = (made(EB, MORE * 1e6, 50.0), made(EC, LESS * 1e6, 50.0));
    let stiff = made(2e11, MORE * 1e6, 50.0);
    let opens = f * (1.0 / kb + 1.0 / kc) / ((MORE - LESS) * LC);
    for by in [None, Some(0.5), Some(1.01)] {
        let mut s = quarter_of(&p, [&shank, &stiff, &stiff, &clamped, &stiff, &stiff], None, f);
        if let Some(share) = by {
            warmed(&mut s, share * opens, 2);
        }
        let r = run(&s).unwrap();
        let n = *r.history.as_ref().unwrap().bolts[0].forces.last().unwrap();
        let hand = n * n / kb / 2.0;
        let (bolt, sleeve) = (&r.bodies[0], &r.bodies[3]);
        let free = |b: &fea_core::bonded::BodyResult| b.settled.as_ref().and_then(|x| x.free);
        println!("{by:?}: pulls {n:.6} N; energy {:.6e}, by hand {hand:.6e}; share {:?}; free {:?} {:?}", bolt.result.energy, bolt.result.estimate.relative, free(bolt), free(sleeve));
        if by == Some(1.01) {
            assert!(free(bolt) == Some(fea_core::settled::Free::Bolt) && free(sleeve) == Some(fea_core::settled::Free::Warm));
            assert!(bolt.factor().is_none() && sleeve.factor().is_none());
            let said = bolt.settled.as_ref().unwrap().silent_words(&|_| String::new()).unwrap();
            assert!(said.contains("it has come loose"), "{said}");
        } else {
            assert!((n - f * (1.0 - by.unwrap_or(0.0))).abs() < 1e-5 * f);
            assert!((bolt.result.energy / hand - 1.0).abs() < 1e-4 && free(bolt).is_none() && free(sleeve).is_none());
        }
    }
}

/// FEA-GRIPS-UNLIKE (SR1909): the same joint gripping whatever it takes jams along its faces: 36.6 K past what opens it, 0 by hand, it pulled with
/// 265 N, and 35 K gave 289 for 33. It is refused, both ways round and warmed or cooled; by friction and sliding it is on the hand's figure.
#[test]
fn gripped_whatever_it_takes_it_is_refused() {
    let p = parts(None);
    for (what, [ab, ac]) in [("steel in aluminium", [LESS, MORE]), ("aluminium in steel", [MORE, LESS])] {
        let m = metals(ab, ac);
        for by in [-20.0, 20.0, 35.0, 36.6, 60.0] {
            let hand = (1000.0 + more(0.25, [ab, ac], by, by)).max(0.0);
            for mu in [None, Some(0.2)] {
                let mut s = quarter(&p, &m, mu, 1000.0);
                warmed(&mut s, by, 2);
                let got = forces(&s)[1];
                assert!((got - hand).abs() < 5e-6 * hand.max(1000.0), "{what}, {by} K, {mu:?}: {got} for {hand}");
            }
            let mut s = quarter(&p, &m, None, 1000.0);
            s.contacts.iter_mut().for_each(|c| c.slides = false);
            warmed(&mut s, by, 2);
            let e = run(&s).unwrap_err();
            assert!(matches!(e, FeaError::GripsUnlike { bodies: [4, 3] }) && e.to_string().contains("come loose"), "{e}");
            // And with a lift coming and going after it.
            s.loads.push((1, Load::Force { face: name_where(&p.mesh[1], |x| x.z == 25.0), total: Vec3::Z * 10.0 }));
            s.load_steps.push(3);
            assert!(matches!(run_swung(&s, Cycle::ZeroToMax, &mut |_| true).unwrap_err(), FeaError::GripsUnlike { .. }));
        }
    }
    // Not warmed, or warmed by nought, it is answered as ever; and two of one metal are.
    let m = metals(LESS, MORE);
    for by in [None, Some(0.0)] {
        let mut s = quarter(&p, &m, None, 1000.0);
        s.contacts.iter_mut().for_each(|c| c.slides = false);
        by.into_iter().for_each(|b| warmed(&mut s, b, 2));
        assert!((*forces(&s).last().unwrap() / 1000.0 - 1.0).abs() < 1e-5);
    }
    let one = made(EB, 12.0, 50.0);
    let mut s = quarter_of(&p, [&one; 6], None, 1000.0);
    s.contacts.iter_mut().for_each(|c| c.slides = false);
    warmed(&mut s, 50.0, 2);
    assert!((forces(&s)[1] / 1000.0 - 1.0).abs() < 1e-5);
}
