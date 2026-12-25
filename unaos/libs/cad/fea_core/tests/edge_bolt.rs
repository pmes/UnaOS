// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-EDGE-BOLT (SR1903): a bolt whose own faces meet at an edge the friction reaches. A SLEEVE ON A SHOULDERED BOLT, between its shoulder and its nut, on
//! its round shank: three faces, two square edges, one contact. Tightened by F the ends press by F each and the shank lets go of the bore (the
//! sleeve swells, the shank thins), so the sleeve is turned against mu F R at either end, R = 2 / 3 (b^3 - a^3) / (b^2 - a^2) of an even pressure.
//! * TURNED: 2 mu F R.
//! * THE CLAMP SWINGING from end to end by a push along the sleeve, a steady turn on it (tests/walk.rs's bar, wound round a shaft): it stands while the
//!   light end can hold half of it, and walks past that.

mod bench;
mod bonded_common;
use bench::name_where;
use bonded_common::*;
use fea_core::bonded::{BondedResult, BondedStudy, run, run_swung};
use fea_core::contact::{Bolt, Contact};
use fea_core::{Cycle, FeaError, Load, Support};
use geom_core::{Vec2, Vec3};
use material_core::Material;
use sketch_core::Profile;
use std::f64::consts::PI;

const MU: f64 = 0.15;
const F: f64 = 8000.0;
const R: f64 = 2.0 / 3.0 * (729.0 - 512.0) / (81.0 - 64.0);

fn polar(x: Vec3) -> Vec3 {
    let (c, s) = if x.y == 0.0 || x.y == 2.0 * PI { (1.0, 0.0) } else { (x.y.cos(), x.y.sin()) };
    Vec3::new(x.x * c, x.x * s, x.z)
}

/// A hollow bolt, its shank 6 to 8, nut and shoulder to 9 at z 0 to 4 and 14 to 18; the sleeve 8 to 9 between them, `n` steps round and `along` cells long.
fn sleeve(n: usize, along: usize) -> Pieces {
    let zs: Vec<f64> = [0.0].into_iter().chain(steps(4.0, 14.0, along)).chain([18.0]).collect();
    let prof = Profile { outer: bench::lines(&[(6.0, 0.0), (9.0, 0.0), (9.0, 4.0), (8.0, 4.0), (8.0, 14.0), (9.0, 14.0), (9.0, 18.0), (6.0, 18.0)]), holes: vec![] };
    let f = volmesh_core::Frame { o: Vec3::ZERO, x: Vec3::X, y: Vec3::Z, z: Vec3::Y * -1.0 };
    let sw = volmesh_core::Sweep::Revolve { profile: &prof, frame: f, axis_o: Vec2::ZERO, axis_d: Vec2::Y, angle: 2.0 * PI };
    let bolt = volmesh_core::mesh_sweep(&sw, &volmesh_core::MeshParams { h: 4.0, max_elements: 10_000_000 }, bench::T).expect("the bolt").mesh;
    let round = Profile { outer: bench::circle(0.0, 0.0, 9.0, 2.0 * PI, 0), holes: vec![bench::circle(0.0, 0.0, 8.0, -2.0 * PI, 1)] };
    pieces(vec![bolt, body(&round, 4.0, 14.0)], [&[6.0, 8.0, 8.5, 9.0], &steps(0.0, 2.0 * PI, n), &zs], |c| (c.z > 4.0 && c.z < 14.0 && c.x > 8.0) as usize, polar)
}

/// Tightened, and turned by `turn` in step 2; with `along`, pushed along the axis by it in step 3.
fn turned<'a>(p: &'a Pieces, m: &'a Material, turn: f64, along: f64) -> BondedStudy<'a> {
    let mut s = p.study(&[m, m]);
    s.supports.push((0, Support::Fixed { face: name_where(&p.mesh[0], |x| x.z == 18.0) }));
    let rim = || name_where(&p.mesh[1], |x: Vec3| (x.x.hypot(x.y) - 9.0).abs() < 1e-9);
    s.loads = vec![(1, Load::Moment { face: rim(), moment: Vec3::Z * turn })];
    s.load_steps = vec![2];
    if along != 0.0 {
        s.loads.push((1, Load::Force { face: rim(), total: Vec3::Z * along }));
        s.load_steps.push(3);
    }
    s.contacts = vec![Contact { bodies: [0, 1], slides: false, mu: Some(MU), over: 0.0, crown: None, conductance: None }];
    s.bolts = vec![Bolt { body: 0, face: name_where(&p.mesh[0], |x| (x.x.hypot(x.y) - 8.0).abs() < 1e-9), force: F, step: 1 }];
    s.most_sweeps = 3000;
    s
}

/// What presses at the nut's end, at the shoulder's and on the shank (N); and the turn each end holds by hand, mu times that by its radius.
fn ends(r: &BondedResult) -> ([f64; 3], [f64; 2]) {
    let (mut n, mut t) = ([0.0; 3], [0.0; 2]);
    let c = &r.contacts[0].corners;
    for (i, x) in c.iter().enumerate() {
        // A corner of an edge is in the answer twice, on the flat face first and then on the round one.
        let flat = x.at.x.hypot(x.at.y) > 8.0 + 1e-9 || c[i + 1..].iter().any(|o| o.at == x.at);
        let k = if !flat { 2 } else if x.at.z == 4.0 { 0 } else { 1 };
        let f = x.pressure.unwrap_or(0.0) * x.area;
        n[k] += f;
        if k < 2 {
            t[k] += MU * f * x.at.x.hypot(x.at.y);
        }
    }
    (n, t)
}

/// The turn both ends hold by hand: mu times what the bolt pulls with now, by the mean radius of an even pressure, twice.
fn hand(r: &BondedResult) -> f64 {
    2.0 * MU * r.history.as_ref().unwrap().bolts[0].forces.last().unwrap() * R
}

/// What presses at the ends is what the bolt pulls with, but for what friction carries on the shank, which is at most mu times what presses there: on
/// a coarse mesh and a finer one. On the coarse one the ends were 294 N short until SR1903, where friction had 36 to give.
#[test]
fn the_ends_press_with_what_the_bolt_pulls() {
    let st = lib("steel-s235");
    for k in [2, 4] {
        let r = run(&turned(&sleeve(12, k), &st, 100.0, 0.0)).unwrap();
        let h = r.history.as_ref().unwrap();
        // The step's own sum has the corners too thin to show a pressure in it.
        let (on_shank, pull) = (ends(&r).0[2], h.bolts[0].forces[1]);
        let each = 0.5 * (h.steps[1][0].force - on_shank);
        println!("{k} cells along the shank: the bolt pulls with {pull:.1} N, each end presses with {each:.1}, the shank is pressed by {on_shank:.1}");
        assert!((each - pull).abs() < 0.5 * MU * on_shank + 1.0, "{k}");
    }
}

#[test]
fn a_sleeve_between_a_bolts_shoulder_and_its_nut_is_turned() {
    let st = lib("steel-s235");
    let p = sleeve(12, 4);
    let at = |turn: f64| run(&turned(&p, &st, turn, 0.0));
    let mut most = hand(&at(1000.0).unwrap());
    most = hand(&at(0.98 * most).unwrap());
    let r = at(0.99 * most).unwrap();
    let (n, own) = (ends(&r).0, r.contacts[0].corners.iter().map(|c| c.at.cross(c.side.unwrap()).z).sum::<f64>());
    println!("{:.0} N mm is held, 0.99 of {most:.0} by hand; the ends press {n:.1?} N; the corners' friction carries {:.6} of it", 0.99 * most, -own / (0.99 * most));
    assert!((own / (0.99 * most) + 1.0).abs() < 1e-6);
    for past in [1.01, 1.1] {
        let e = at(past * most).unwrap_err();
        println!("{past}: {e}");
        assert!(matches!(e, FeaError::ContactSlips { .. } | FeaError::JointNotSettled { .. }), "{past}: {e}");
    }
}

/// THE CLAMP SWINGS from end to end while a turn stands on it. A push along the sleeve, 4000 N each way, presses one end harder and lets the other
/// off; by the sleeve's own balance the light one has half of (both ends' press less the push). The turn stands while the two, each at its
/// lightest, can hold it between them, and past that the sleeve creeps round, a little each time.
#[test]
fn a_turn_on_a_clamp_that_swings_stands_or_walks() {
    let st = lib("steel-s235");
    let p = sleeve(12, 4);
    let along = 4000.0;
    let go = |turn: f64| run_swung(&turned(&p, &st, turn, along), Cycle::Reversed, &mut |_| true);
    let lightest = |r: &BondedResult| 0.5 * (r.contacts[0].force - ends(r).0[2] - along);
    let (on, off) = go(12_000.0).unwrap();
    let light = [lightest(&on), lightest(&off)];
    let most = MU * R * (light[0] + light[1]);
    println!("at their lightest the ends press {light:.1?} N: by hand they hold {most:.0} N mm between them");
    let (on, off) = go(0.99 * most).unwrap_or_else(|e| panic!("{e}"));
    println!("0.99 of it stands, after {} rounds, the ends at {:.1} and {:.1}", on.history.as_ref().unwrap().rounds, lightest(&on), lightest(&off));
    for past in [1.002, 1.01, 1.05] {
        let e = go(past * most).map(|_| ()).expect_err("it walks");
        println!("{past}: {e}");
        assert!(matches!(e, FeaError::SwingNotSettled { steady: true, on: Some(([0, 1], _)), .. }), "{e}");
    }
}
