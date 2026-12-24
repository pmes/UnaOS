// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-COULOMB-EDGE (SR1796): friction where two pressed faces meet square at an edge.
//! * A BLOCK IN A SQUARE CORNER, pressed by P on one wall and Q on the other and pulled along the edge, lets go at mu (P + Q).
//! * A SLEEVE ON A SHAFT AGAINST ITS SHOULDER: pulled off it at mu N of the round face; TWISTED, at mu times what presses either face, each
//!   place by its radius.
//! * WHAT THE EDGE ITSELF HOLDS falls as the mesh is made finer.

mod bench;
mod bonded_common;
use bench::{name_where, quarter_annulus};
use bonded_common::*;
use fea_core::bonded::{BondedResult, BondedStudy, run};
use fea_core::contact::Contact;
use fea_core::{FeaError, Load, Support};
use geom_core::{Vec2, Vec3};
use material_core::Material;
use sketch_core::Profile;
use std::f64::consts::PI;

fn touch(mu: Option<f64>, over: f64) -> Vec<Contact> {
    vec![Contact { bodies: [0, 1], slides: mu.is_none(), mu, over, crown: None, conductance: None }]
}

/// A block of 10 x 10 x 20 in the corner of an angle.
fn corner(n: usize) -> Pieces {
    let angle = Profile { outer: bench::lines(&[(0.0, 0.0), (20.0, 0.0), (20.0, 10.0), (10.0, 10.0), (10.0, 20.0), (0.0, 20.0), (0.0, 10.0)]), holes: vec![] };
    let g: Vec<f64> = [0.0].into_iter().chain(steps(10.0, 20.0, n)).collect();
    pieces(vec![body(&angle, 0.0, 20.0), boxb([10.0, 10.0, 0.0], [20.0, 20.0, 20.0])], [&g, &g, &steps(0.0, 20.0, n.max(3))], |c| (c.x > 10.0 && c.y > 10.0) as usize, |x| x)
}

/// Pressed by `p` on the wall at x 10 and `q` on the floor at y 10, then pulled along the edge.
fn drawn<'a>(b: &'a Pieces, m: &'a Material, mu: f64, [p, q]: [f64; 2], pull: f64) -> BondedStudy<'a> {
    let mut s = b.study(&[m, m]);
    let on = |i: usize, f: fn(Vec3) -> bool| name_where(&b.mesh[i], f);
    s.supports = vec![(0, Support::Fixed { face: on(0, |x| x.y == 0.0) }), (0, Support::Fixed { face: on(0, |x| x.x == 0.0) })];
    let put = [(on(1, |x| x.x == 20.0), Vec3::X * -p), (on(1, |x| x.y == 20.0), Vec3::Y * -q), (on(1, |x| x.z == 20.0), Vec3::Z * pull)];
    s.loads = put.into_iter().filter(|x| x.1 != Vec3::ZERO).map(|(face, total)| (1, Load::Force { face, total })).collect();
    s.load_steps = vec![1; s.loads.len() - 1]; // The pull is the last.
    s.load_steps.push(2);
    s.contacts = touch(Some(mu), 0.0);
    s
}

/// How much too much a refusal says is asked, %.
fn by(e: &FeaError) -> f64 {
    println!("{e}");
    let FeaError::ContactSlips { by: Some(by), .. } = e else { panic!("{e}") };
    100.0 * by
}

#[test]
fn a_block_in_a_corner_holds_mu_p_and_mu_q() {
    let st = lib("steel-s235");
    let b = corner(4);
    for (mu, on) in [(0.2, [3000.0, 3000.0]), (0.2, [1000.0, 5000.0]), (0.2, [5000.0, 1000.0]), (0.5, [3000.0, 3000.0])] {
        let most = mu * (on[0] + on[1]);
        let r = run(&drawn(&b, &st, mu, on, 0.999 * most)).unwrap();
        let (x, rub) = (r.history.as_ref().unwrap().steps[1][0], r.contacts[0].rub.unwrap());
        println!("mu {mu}, {on:?}: {:.3} N held of {most}, {:?} sweeps, the edge {:.4} of it", x.side.z, r.history.as_ref().unwrap().sweeps, rub.edge.unwrap() / rub.used);
        assert!((x.side.z + 0.999 * most).abs() < 1e-6 * most && rub.used <= rub.most * (1.0 + 1e-6));
        // Past it: refused, and by how much. (The sweeps are cut short: the whole 20,000 say the same.)
        for past in [1.001, 1.1] {
            let mut s = drawn(&b, &st, mu, on, past * most);
            s.most_sweeps = 2000;
            let asked = 100.0 * (past - 1.0);
            assert!((by(&run(&s).unwrap_err()) - asked).abs() < 0.05 + 0.2 * asked, "{past}");
        }
    }
}

/// THE WORKED NOTE: on the floor alone, the wall not pressed, the block holds a little MORE than mu Q. Its pull is not over the floor's friction,
/// so it turns the block against the wall, which then presses and holds too. mu Q is no limit it misses.
#[test]
fn a_pull_beside_the_floor_leans_on_the_wall() {
    let st = lib("steel-s235");
    let b = corner(4);
    let r = run(&drawn(&b, &st, 0.2, [0.0, 5000.0], 1001.0)).unwrap();
    let wall: f64 = r.contacts[0].corners.iter().filter(|c| c.closed).map(|c| c.pressure.unwrap() * c.area).sum::<f64>() - 5000.0;
    println!("1.001 of mu Q is held: the wall presses {wall:.2} N");
    assert!(wall > 1.0 && wall < 100.0);
    let mut s = drawn(&b, &st, 0.2, [0.0, 5000.0], 1010.0);
    s.most_sweeps = 2000;
    assert!(run(&s).is_err());
}

fn polar(x: Vec3) -> Vec3 {
    let (c, s) = if x.y == 0.0 || x.y == 2.0 * PI { (1.0, 0.0) } else if x.y == PI / 2.0 { (0.0, 1.0) } else { (x.y.cos(), x.y.sin()) };
    Vec3::new(x.x * c, x.x * s, x.z)
}

/// A shaft of 3 to 5 with a shoulder to 9 past z 10, a sleeve of 5 to 9 on it: a quarter, or the whole round.
fn shouldered(m: usize, round: Option<usize>) -> Pieces {
    let prof = Profile { outer: bench::lines(&[(3.0, 0.0), (5.0, 0.0), (5.0, 10.0), (9.0, 10.0), (9.0, 14.0), (3.0, 14.0)]), holes: vec![] };
    let turn = if round.is_some() { 2.0 * PI } else { PI / 2.0 };
    let f = volmesh_core::Frame { o: Vec3::ZERO, x: Vec3::X, y: Vec3::Z, z: Vec3::Y * -1.0 };
    let sw = volmesh_core::Sweep::Revolve { profile: &prof, frame: f, axis_o: Vec2::ZERO, axis_d: Vec2::Y, angle: turn };
    let shaft = volmesh_core::mesh_sweep(&sw, &volmesh_core::MeshParams { h: 4.0, max_elements: 10_000_000 }, bench::T).expect("the shaft").mesh;
    let rs: Vec<f64> = [3.0].into_iter().chain(steps(5.0, 9.0, 2 * m)).collect();
    let zs: Vec<f64> = steps(0.0, 10.0, 2 * m).into_iter().chain([14.0]).collect();
    let sleeve = if round.is_some() { Profile { outer: bench::circle(0.0, 0.0, 9.0, 2.0 * PI, 0), holes: vec![bench::circle(0.0, 0.0, 5.0, -2.0 * PI, 1)] } } else { quarter_annulus(5.0, 9.0) };
    pieces(vec![shaft, body(&sleeve, 0.0, 10.0)], [&rs, &steps(0.0, turn, round.unwrap_or(2)), &zs], |c| (c.z < 10.0 && c.x > 5.0) as usize, polar)
}

const MU: f64 = 0.15;

/// Shrunk on by 0.01, pushed at the shoulder with 3000 N (a quarter), then pulled off it by `off`.
fn pulled_off<'a>(p: &'a Pieces, m: &'a Material, off: f64) -> BondedStudy<'a> {
    let mut s = p.study(&[m, m]);
    for b in 0..2 {
        for on in [(|x: Vec3| x.x == 0.0) as fn(Vec3) -> bool, |x| x.y == 0.0] {
            s.supports.push((b, Support::Roller { face: name_where(&p.mesh[b], on) }));
        }
    }
    s.supports.push((0, Support::Roller { face: name_where(&p.mesh[0], |x| x.z == 14.0) }));
    let end = || name_where(&p.mesh[1], |x: Vec3| x.z == 0.0);
    s.loads = vec![(1, Load::Force { face: end(), total: Vec3::Z * 3000.0 }), (1, Load::Force { face: end(), total: Vec3::Z * (-3000.0 - off) })];
    s.load_steps = vec![2, 3];
    s.contacts = touch(Some(MU), 0.01);
    s
}

/// The sleeve comes off its shoulder and the round face alone holds it, on three meshes; and what the edge's own corners hold falls.
#[test]
fn a_sleeve_pulled_off_its_shoulder() {
    let st = lib("steel-s235");
    let (mut limit, mut edge): (Vec<f64>, Vec<f64>) = Default::default();
    for m in [1, 2, 4] {
        let p = shouldered(m, None);
        let at = |off: f64| run(&pulled_off(&p, &st, off));
        // What it holds is mu N, N as it is when all of it slides, a little less the harder it is pulled.
        let mut most = 1100.0;
        for _ in 0..3 {
            most = MU * at(0.99 * most).unwrap().contacts[0].force;
        }
        let r = at(0.99 * most).unwrap();
        let h = r.history.as_ref().unwrap();
        let rub = r.contacts[0].rub.unwrap();
        println!("mesh {m}: held to {most:.1} N; the edge holds {:.4} of it; steps {:?}", rub.edge.unwrap() / rub.used, h.steps.iter().map(|x| (x[0].force, x[0].side.z)).collect::<Vec<_>>());
        // Pushed on, the shoulder takes what the round face lets by; pulled, it presses nothing.
        let on_shoulder: f64 = r.contacts[0].corners.iter().filter(|c| c.at.z == 10.0 && c.at.x.hypot(c.at.y) > 5.0 + 1e-9).map(|c| c.pressure.unwrap() * c.area).sum();
        assert!(h.steps[1][0].force > h.steps[0][0].force + 1500.0 && on_shoulder == 0.0);
        let mut s = pulled_off(&p, &st, 1.01 * most);
        s.most_sweeps = 2000;
        assert!(matches!(run(&s).unwrap_err(), FeaError::ContactSlips { .. } | FeaError::JointNotSettled { .. }));
        limit.push(most);
        edge.push(rub.edge.unwrap() / rub.used);
    }
    println!("held {limit:?}\nat the edge {edge:?}");
    assert!((limit[2] - limit[1]).abs() < (limit[1] - limit[0]).abs() && edge[0] > edge[1] && edge[1] > edge[2]);
}

/// The torque both faces hold by hand: mu times what presses each place, by its radius.
fn torque(r: &BondedResult) -> [f64; 2] {
    let mut t = [0.0; 2];
    // A corner of the edge is in the answer twice, a face each.
    r.contacts[0].corners.iter().for_each(|c| t[(c.at.z == 10.0 && c.at.x.hypot(c.at.y) > 5.0 + 1e-9) as usize] += MU * c.pressure.unwrap() * c.area * c.at.x.hypot(c.at.y));
    t
}

/// TWISTED, which is what a shaft is for, the whole round: tight or loose on the shaft, pushed at its shoulder or not. MEASURED: held to between
/// 0.98 and 1.01 of the torque both faces hold by hand, of 12 steps round and of 24; it went on holding past 1.2 of it while a mid node on the
/// shoulder's rim read only its two corners.
#[test]
fn a_sleeve_twisted_against_its_shoulder() {
    let st = lib("steel-s235");
    let p = shouldered(1, Some(12));
    for (over, push) in [(0.01, 12000.0), (0.002, 12000.0), (0.0, 12000.0), (0.01, 0.0)] {
        let turned = |moment: f64| {
            let mut s = p.study(&[&st, &st]);
            s.supports.push((0, Support::Fixed { face: name_where(&p.mesh[0], |x| x.z == 14.0) }));
            let end = || name_where(&p.mesh[1], |x: Vec3| x.z == 0.0);
            s.loads = vec![(1, Load::Moment { face: end(), moment: Vec3::Z * moment })];
            s.load_steps = vec![2];
            if push > 0.0 {
                s.loads.push((1, Load::Force { face: end(), total: Vec3::Z * push }));
                s.load_steps.push(1);
            }
            s.contacts = touch(Some(MU), over);
            s.most_sweeps = 2000;
            run(&s)
        };
        let mut most = 3000.0;
        for _ in 0..3 {
            most = torque(&turned(0.95 * most).unwrap()).iter().sum::<f64>();
        }
        let r = turned(0.98 * most).unwrap();
        let [round, shoulder] = torque(&r);
        let own: f64 = r.contacts[0].corners.iter().map(|c| c.at.cross(c.side.unwrap()).z).sum();
        println!("shrunk by {over}, pushed with {push}: {:.1} N mm is held, the corners' friction carries {:.6} of it; by hand the faces hold {round:.1} + {shoulder:.1}", 0.98 * most, -own / (0.98 * most));
        // All of it is friction's: nothing else carries a turn.
        assert!((own / (0.98 * most) + 1.0).abs() < 1e-6 && 0.98 * most / (round + shoulder) > 0.97);
        // The most it can come to: as it turns, the shaft lets go along itself, and the shoulder is left with the whole push.
        let presses: f64 = r.contacts[0].corners.iter().filter(|c| c.at.z == 10.0 && c.at.x.hypot(c.at.y) > 5.0 + 1e-9).map(|c| MU * c.pressure.unwrap() * c.area).sum();
        println!("pushed whole on the shoulder: {round:.1} + {:.1}", if push > 0.0 { shoulder * MU * push / presses } else { 0.0 });
        let past = 1.02 * (round + if push > 0.0 { shoulder * (MU * push / presses).max(1.0) } else { 0.0 });
        assert!(by(&turned(past).unwrap_err()) > 0.5);
    }
}

/// What stays refused. (Three faces at one point, a fillet and a groove: doc_core tests/study_friction.rs, on the mesher's own pieces.)
#[test]
fn an_edge_that_is_not_square_is_refused() {
    let st = lib("steel-s235");
    let refused = |s: &BondedStudy, with: &str| {
        let e = run(s).unwrap_err();
        println!("{e}");
        assert!(matches!(e, FeaError::Contact { what, .. } if what.contains(with) && what.contains("split the part there")), "{e}");
    };
    // A wall that leans: x is moved by half of y - 10 on its face.
    let lean = |x: Vec3| Vec3::new(x.x + if x.x >= 10.0 { 0.25 * (x.y - 10.0).max(0.0) } else { 0.0 }, x.y, x.z);
    let angle = Profile { outer: bench::lines(&[(0.0, 0.0), (20.0, 0.0), (20.0, 10.0), (10.0, 10.0), (12.5, 20.0), (0.0, 20.0), (0.0, 10.0)]), holes: vec![] };
    let block = Profile { outer: bench::lines(&[(10.0, 10.0), (20.0, 10.0), (22.5, 20.0), (12.5, 20.0)]), holes: vec![] };
    let g = [0.0, 10.0, 15.0, 20.0];
    let p = pieces(vec![body(&angle, 0.0, 20.0), body(&block, 0.0, 20.0)], [&g, &g, &steps(0.0, 20.0, 2)], |c| (c.x > 10.0 && c.y > 10.0) as usize, lean);
    let mut s = p.study(&[&st, &st]);
    s.supports = vec![(0, Support::Fixed { face: name_where(&p.mesh[0], |x| x.y == 0.0) })];
    s.loads = vec![(1, Load::Force { face: name_where(&p.mesh[1], |x| x.y == 20.0), total: Vec3::Y * -300.0 })];
    s.contacts = touch(Some(0.3), 0.0);
    refused(&s, "at an edge that is not square");
}
