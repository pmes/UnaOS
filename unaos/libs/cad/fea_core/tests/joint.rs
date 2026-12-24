// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-BOLT (SR1840): a bolt tightened first and loaded after, against the joint diagram and mu F.
//! * THE JOINT DIAGRAM: bolt and clamped parts are two springs, so a load P on a joint tightened to F puts P kb / (kb + kc) more on the bolt,
//!   opens the joint at F / (1 - kb / (kb + kc)), and is all on the bolt after that.
//! * TWO PLATES pressed together by F hold a pull along them up to mu F.
//! * THE TWO ROADS, the passes of crate::contact and the joint reduced to its corners, give one answer wherever both settle.

mod bench;
mod bonded_common;
use bench::{iso_nu, name_where, quarter_annulus};
use bonded_common::*;
use fea_core::bonded::{BondedResult, BondedStudy, run, run_swung, run_watched};
use fea_core::contact::{Bolt, Contact};
use fea_core::{Cycle, FeaError, Load, Progress, Stage, Support};
use geom_core::Vec3;
use material_core::Material;

const HALF: f64 = std::f64::consts::PI;

fn polar(x: Vec3) -> Vec3 {
    let (c, s) = if x.y == 0.0 { (1.0, 0.0) } else if x.y == HALF / 2.0 { (0.0, 1.0) } else if x.y == HALF { (-1.0, 0.0) } else { (x.y.cos(), x.y.sin()) };
    Vec3::new(x.x * c, x.x * s, x.z)
}

fn ring(a: f64, b: f64, lo: f64, hi: f64) -> fea_core::VolMesh {
    body(&quarter_annulus(a, b), lo, hi)
}

fn touch(bodies: [usize; 2], mu: Option<f64>) -> Contact {
    Contact { bodies, slides: mu.is_none(), mu, over: 0.0, crown: None, conductance: None }
}

/// A quarter of a joint: a shank of radii 5 to 7 and 22 long between two stiff heads, a sleeve of 8 to 12 and 20 long under them on stiff pads.
fn sleeve() -> Pieces {
    sleeve_of(4)
}

/// `n` steps round the quarter.
fn sleeve_of(n: usize) -> Pieces {
    let zs: Vec<f64> = [-5.0, -1.0].into_iter().chain(steps(0.0, 20.0, 2)).chain([21.0, 25.0]).collect();
    pieces(
        vec![ring(5.0, 7.0, -1.0, 21.0), ring(5.0, 12.0, 21.0, 25.0), ring(5.0, 12.0, -5.0, -1.0), ring(8.0, 12.0, 0.0, 20.0), ring(8.0, 12.0, 20.0, 21.0), ring(8.0, 12.0, -1.0, 0.0)],
        [&[5.0, 7.0, 8.0, 12.0], &steps(0.0, HALF / 2.0, n), &zs],
        |c| if c.z > 21.0 { 1 } else if c.z < -1.0 { 2 } else if c.x < 7.0 { 0 } else if c.x < 8.0 { NONE } else if c.z > 20.0 { 4 } else if c.z < 0.0 { 5 } else { 3 },
        polar,
    )
}

/// The share of an outside load the shank takes: 24 / 22 against 80 / 20, areas over lengths.
const SHARE: f64 = (24.0 / 22.0) / (24.0 / 22.0 + 80.0 / 20.0);

fn tightened<'a>(p: &'a Pieces, m: &'a Material, stiff: &'a Material, mu: Option<f64>, force: f64) -> BondedStudy<'a> {
    let mut s = p.study(&[m, stiff, stiff, m, stiff, stiff]);
    for b in 0..6 {
        for on in [(|x: Vec3| x.x == 0.0) as fn(Vec3) -> bool, |x| x.y == 0.0] {
            s.supports.push((b, Support::Roller { face: name_where(&p.mesh[b], on) }));
        }
    }
    s.supports.push((2, Support::Roller { face: name_where(&p.mesh[2], |x| x.z == -5.0) }));
    s.contacts = vec![touch([4, 3], mu), touch([5, 3], mu)];
    s.bolts = vec![Bolt { body: 0, face: name_where(&p.mesh[0], |x| (x.x.hypot(x.y) - 7.0).abs() < 1e-9), force, step: 1 }];
    s
}

/// The drawing the diagram had, two steps round the quarter: a corner of its rim has next to no area, and the answer says how many such there are.
#[test]
fn a_ring_drawn_too_coarse_says_so() {
    let m = iso_nu(200_000.0, 0.0);
    let p = sleeve_of(2);
    for (kind, slides, mu) in [("grips", false, None), ("slides", true, None), ("friction", false, Some(0.2))] {
        let mut s = tightened(&p, &m, &m, mu, 1000.0);
        s.contacts.iter_mut().for_each(|c| c.slides = slides);
        let r = run(&s).unwrap();
        let thin: Vec<usize> = r.contacts.iter().map(|c| c.thin).collect();
        println!("{kind}: {thin:?} corners without area, {:?} pressed", r.contacts.iter().map(|c| c.pressed / c.area).collect::<Vec<_>>());
        assert!(thin.iter().all(|&n| n > 0), "{kind}");
        // FEA-THREAD (SR1902): a quarter of a hollow bolt is no whole round bar: nothing is said of a thread on it.
        let b = &r.history.unwrap().bolts[0];
        assert!((b.d - 14.0).abs() < 1e-9 && b.shank.is_none(), "{} mm", b.d);
    }
}

fn pulled(s: &mut BondedStudy, p: &Pieces, by: f64) {
    s.loads = vec![(1, Load::Force { face: name_where(&p.mesh[1], |x| x.z == 25.0), total: Vec3::Z * by })];
    s.load_steps = vec![2];
}

/// The shank's mean stress over its area (N).
fn shank(r: &BondedResult) -> f64 {
    let s = &r.bodies[0].result.nodal_stress;
    s.iter().map(|t| t[2]).sum::<f64>() / s.len() as f64 * HALF / 4.0 * 24.0
}

/// MEASURED: shut, 5.5e-5 to 9.7e-5 high with heads a thousand times as stiff, a thousandth of that with heads a million times: what the
/// heads give is the whole of it. Open, to 5e-8.
#[test]
fn the_joint_diagram() {
    let m = iso_nu(200_000.0, 0.0);
    let p = sleeve();
    let f = 1000.0;
    let opens = f / (1.0 - SHARE);
    for (times, off) in [(1e3, 1.1e-4), (1e6, 2e-7)] {
        let stiff = iso_nu(200_000.0 * times, 0.0);
        for (mu, share) in [(None, 0.5), (None, 0.99), (None, 1.01), (None, 1.5), (Some(0.2), 0.5), (Some(0.2), 1.5)] {
            if times == 1e6 && mu.is_some() {
                continue;
            }
            let by = share * opens;
            let mut s = tightened(&p, &m, &stiff, mu, f);
            pulled(&mut s, &p, by);
            let r = run(&s).unwrap_or_else(|e| panic!("{share}, mu {mu:?}: {e}"));
            let h = r.history.as_deref().unwrap();
            let b = &h.bolts[0];
            let want = if share < 1.0 { f + SHARE * by } else { by };
            let clamp = h.steps[1][0].force;
            assert_eq!(h.steps[1][0].back, 0.0);
            println!("heads {times:e}, mu {mu:?}, {share} of {opens:.2} N: {:.6} then {:.6} N, by hand {want:.6} ({:+.1e}); clamp {:.4} then {clamp:.4}; {:?} sweeps", b.forces[0], b.forces[1], b.forces[1] / want - 1.0, h.steps[0][0].force, h.sweeps);
            assert!((b.forces[0] / f - 1.0).abs() < 1e-8 && b.asked == f && (h.steps[0][0].force / f - 1.0).abs() < 1e-6);
            assert!((b.forces[1] / want - 1.0).abs() < if share < 1.0 { off } else { 1e-7 });
            assert!((clamp - (b.forces[1] - by)).abs() < 1e-6 * f);
            assert_eq!(r.contacts[0].force < 1e-6 * f, share > 1.0, "it opens at F / (1 - share)");
            // The shank's own stress is what it carries over its area.
            assert!((shank(&r) / b.forces[1] - 1.0).abs() < 2e-3, "{} N", shank(&r));
        }
    }
}

/// What makes a bolt last: the swing it feels is its share of the load's, while the joint is shut.
#[test]
fn a_tight_bolt_feels_its_share_of_the_swing() {
    let (m, stiff) = (iso_nu(200_000.0, 0.0), iso_nu(2e11, 0.0));
    let p = sleeve();
    for (mu, cycle) in [(None, Cycle::ZeroToMax), (None, Cycle::Reversed), (Some(0.2), Cycle::ZeroToMax)] {
        let mut s = tightened(&p, &m, &stiff, mu, 1000.0);
        pulled(&mut s, &p, 600.0);
        let (on, off) = run_swung(&s, cycle, &mut |_| true).unwrap();
        let want = SHARE * if cycle == Cycle::Reversed { 1200.0 } else { 600.0 };
        println!("mu {mu:?} {cycle:?}: {:.4} to {:.4} N in the shank, a swing of {:.4}, by hand {want:.4}; {} rounds", shank(&off), shank(&on), shank(&on) - shank(&off), on.history.as_ref().unwrap().rounds);
        assert!(((shank(&on) - shank(&off)) / want - 1.0).abs() < 1e-3);
        let b = &on.history.as_ref().unwrap().bolts[0];
        assert!(((b.forces[1] - b.other.unwrap()) / want - 1.0).abs() < 1e-4, "{b:?}");
        assert!((2..=8).contains(&on.history.as_ref().unwrap().rounds));
    }
    // Loose, it feels all of it.
    let mut s = tightened(&p, &m, &stiff, None, 1.0);
    pulled(&mut s, &p, 600.0);
    let r = run(&s).unwrap();
    let got = r.history.unwrap().bolts[0].forces[1];
    println!("tightened to 1 N, loaded with 600: {got:.8} N");
    assert!((got / 600.0 - 1.0).abs() < 1e-5);
}

/// Half of two plates on one another, rings of 7 to 12 and 6 thick, the lower one's rim held.
fn plates() -> Pieces {
    pieces(vec![ring(7.0, 12.0, 0.0, 6.0), ring(7.0, 12.0, 6.0, 12.0)], [&[7.0, 9.5, 12.0], &steps(0.0, HALF, 4), &steps(0.0, 12.0, 4)], |c| (c.z > 6.0) as usize, polar)
}

fn pressed<'a>(p: &'a Pieces, m: &'a Material, mu: f64, f: f64, pull: f64) -> BondedStudy<'a> {
    let rim = |b: usize| name_where(&p.mesh[b], |x| (x.x.hypot(x.y) - 12.0).abs() < 1e-9);
    let mut s = p.study(&[m, m]);
    for b in 0..2 {
        s.supports.push((b, Support::Roller { face: name_where(&p.mesh[b], |x| x.y == 0.0) }));
    }
    s.supports.push((0, Support::Fixed { face: rim(0) }));
    s.loads = vec![
        (1, Load::Force { face: name_where(&p.mesh[1], |x| x.z == 12.0), total: Vec3::Z * -f }),
        (0, Load::Force { face: name_where(&p.mesh[0], |x| x.z == 0.0), total: Vec3::Z * f }),
        (1, Load::Force { face: rim(1), total: Vec3::X * pull }),
    ];
    s.load_steps = vec![1, 1, 2];
    s.contacts = vec![touch([1, 0], Some(mu))];
    s
}

#[test]
fn two_plates_hold_mu_f() {
    let st = lib("steel-s235");
    let p = plates();
    let (mu, f) = (0.2, 5000.0);
    for share in [0.5, 0.99, 0.999] {
        let r = run(&pressed(&p, &st, mu, f, share * mu * f)).unwrap();
        let h = r.history.unwrap();
        println!("{share} of mu F: held, {:.3} N of friction, slid by {:.2e} mm, {:?} sweeps", h.steps[1][0].side.x, h.steps[1][0].far, h.sweeps);
        assert!((h.steps[1][0].side.x / (share * mu * f) - 1.0).abs() < 1e-6 && h.steps[0][0].side.x.abs() < 1e-6 * f);
        // Newton's leap: by sweeps alone 0.99 took 5,798.
        assert!(h.sweeps[1] <= 1024, "{:?}", h.sweeps);
    }
    let e = run(&pressed(&p, &st, mu, f, 1.001 * mu * f)).unwrap_err();
    println!("{e}");
    assert!(matches!(e, FeaError::ContactSlips { bodies: [1, 0], .. } | FeaError::JointNotSettled { step: 2, .. }), "{e}");
}

/// A LAP JOINT: two plates of [`plates`], a bolt through them with play all round, heads and all of steel. Friction between the plates and the
/// bolt's own bending carry the load between them: the plates slide whole between 1.00 and 1.01 of mu F here (measured), where friction
/// alone lets go at mu times the clamp that is left, 0.988 of mu F. (1.06 to 1.065 while the rims' ties carried some of it, SR1848.) What the bolt carries is read at its cut.
#[test]
fn a_bolt_carries_a_lap_joint_by_bending_too() {
    let st = lib("steel-s235");
    let zs = [-4.0, -1.0, 0.0, 3.0, 6.0, 9.0, 12.0, 13.0, 16.0];
    let p = pieces(
        vec![ring(4.0, 6.0, -1.0, 13.0), ring(4.0, 12.0, 13.0, 16.0), ring(4.0, 12.0, -4.0, -1.0), ring(7.0, 12.0, 0.0, 6.0), ring(7.0, 12.0, 6.0, 12.0), ring(7.0, 12.0, 12.0, 13.0), ring(7.0, 12.0, -1.0, 0.0)],
        [&[4.0, 5.0, 6.0, 7.0, 9.5, 12.0], &steps(0.0, HALF, 4), &zs],
        |c| if c.z > 13.0 { 1 } else if c.z < -1.0 { 2 } else if c.x < 6.0 { 0 } else if c.x < 7.0 { NONE } else if c.z > 12.0 { 5 } else if c.z < 0.0 { 6 } else if c.z < 6.0 { 3 } else { 4 },
        polar,
    );
    let round = |b: usize, r: f64| name_where(&p.mesh[b], move |x| (x.x.hypot(x.y) - r).abs() < 1e-9);
    let (mu, f) = (0.2, 5000.0);
    let mut s = p.study(&[&st; 7]);
    for b in 0..7 {
        s.supports.push((b, Support::Roller { face: name_where(&p.mesh[b], |x| x.y == 0.0) }));
    }
    s.supports.push((3, Support::Fixed { face: round(3, 12.0) }));
    s.contacts = [[5, 4], [4, 3], [3, 6]].map(|b| touch(b, Some(mu))).to_vec();
    s.bolts = vec![Bolt { body: 0, face: round(0, 6.0), force: f, step: 1 }];
    s.load_steps = vec![2];
    for (share, whole) in [(1.0, false), (1.07, true)] {
        s.loads = vec![(4, Load::Force { face: round(4, 12.0), total: Vec3::X * (share * mu * f) })];
        let r = run(&s).unwrap();
        let h = r.history.as_deref().unwrap();
        let (c, b) = (&h.steps[1][1], &h.bolts[0]);
        let full = r.contacts[1].rub.unwrap();
        println!("{share} of mu F: bolt {:.2} then {:.2} N; friction {:.3} N, bolt {:.3} N across; {:.3} of {:.3} used; {:?} sweeps", b.forces[0], b.forces[1], c.side.x.abs(), b.across[1], full.used, full.most, h.sweeps);
        assert!((b.forces[0] / f - 1.0).abs() < 1e-8 && b.forces[1] < f && b.forces[1] > 0.98 * f);
        assert_eq!(full.used > full.most * (1.0 - 1e-6), whole);
        // The symmetry plane's push is across y: along x the two carry all of it.
        assert!((c.side.x.abs() + b.across[1] - share * mu * f).abs() < 2e-3 * mu * f, "{}", c.side.x.abs() + b.across[1]);
    }
}

/// Both roads on one study: the largest difference of any displacement over the largest, and of what presses and what rubs over what presses
/// or, where nothing does, over `load`. A body nothing holds any more (`free`) may lie anywhere, and is left out.
fn both(what: &str, mut s: BondedStudy, load: f64, free: Option<usize>) -> [f64; 3] {
    s.reduced = false;
    let a = run(&s).unwrap_or_else(|e| panic!("{what}, the passes: {e}"));
    s.reduced = true;
    let b = run(&s).unwrap_or_else(|e| panic!("{what}, the corners: {e}"));
    assert!(a.history.is_none() && b.history.is_some());
    let held = (0..a.bodies.len()).filter(|i| Some(*i) != free);
    let moves = held.flat_map(|i| a.bodies[i].result.displacement.iter().zip(&b.bodies[i].result.displacement));
    let far = moves.map(|(x, y)| x.dist(*y)).fold(0.0, f64::max) / a.peak_displacement.value;
    let size = a.contacts.iter().map(|x| x.force).fold(load, f64::max);
    let press = a.contacts.iter().zip(&b.contacts).map(|(x, y)| (x.force - y.force).abs() / size).fold(0.0, f64::max);
    let rub = a.contacts.iter().zip(&b.contacts).filter_map(|(x, y)| Some((x.rub?.used - y.rub?.used).abs() / size)).fold(0.0, f64::max);
    println!("{what}: moves {far:.1e}, presses {press:.1e}, rubs {rub:.1e} apart; {} passes, {:?} sweeps", a.contacts[0].passes, b.history.unwrap().sweeps);
    [far, press, rub]
}

/// MEASURED: exactly the same where every corner is pressed and stuck (both are then one solve), 1.8e-7 at most else. What each road calls settled is all that parts them.
#[test]
fn the_two_roads_agree() {
    let (m, stiff, st, al) = (iso_nu(200_000.0, 0.0), iso_nu(2e8, 0.0), lib("steel-s235"), lib("al-6061-t6"));
    let p = sleeve();
    // Tightened by a jump of the faces, which the passes know too: alone, shut and open.
    for (what, by) in [("tightened alone", 0.0), ("shut", 600.0), ("open", 40_000.0)] {
        for mu in [None, Some(0.2)] {
            let mut s = tightened(&p, &m, &stiff, mu, 1.0);
            s.bolts.clear();
            s.contacts[0].crown = Some(|_| -0.01);
            if by > 0.0 {
                pulled(&mut s, &p, by);
                s.load_steps.clear();
            }
            let x = both(&format!("{what}, mu {mu:?}"), s, by, (what == "open").then_some(3));
            assert!(x.iter().all(|x| *x < 1e-6), "{x:?}");
        }
    }
    // Friction, a pin in a hole (tests/friction.rs), all in one step.
    let rs: Vec<f64> = steps(5.0, 10.0, 2).into_iter().chain([15.0, 20.0, 25.0, 30.0]).collect();
    let p = pieces(vec![ring(5.0, 10.0, 0.0, 3.0), ring(10.0, 30.0, 0.0, 3.0)], [&rs, &steps(0.0, HALF, 12), &[0.0, 3.0]], |x| (x.x > 10.0) as usize, polar);
    for over in [0.0, 0.002] {
        let mut s = p.study(&[&st, &al]);
        for b in 0..2 {
            for on in [(|x: Vec3| x.y == 0.0) as fn(Vec3) -> bool, |x| x.z == 0.0] {
                s.supports.push((b, Support::Roller { face: name_where(&p.mesh[b], on) }));
            }
        }
        let round = |b: usize, r: f64| name_where(&p.mesh[b], move |x| (x.x.hypot(x.y) - r).abs() < 1e-9);
        s.supports.push((1, Support::Fixed { face: round(1, 30.0) }));
        s.supports.push((0, Support::Moved { face: round(0, 5.0), by: Vec3::X * 0.02 }));
        s.contacts = vec![Contact { over, ..touch([0, 1], Some(0.1)) }];
        let x = both(&format!("a pin moved, over {over}"), s, 0.0, None);
        assert!(x.iter().all(|x| *x < 1e-6), "{x:?}");
    }
}

/// MINDLIN'S UNLOADING: Hertz's line contact pressed by P, pushed sideways by Q, then let back whole (D = Q). It sticks to a sqrt(1 - D / 2 mu P), and
/// what the push left in the middle stays: mu p0 times [f(a) - c / a f(c)] - 2 [f(a) - b / a f(b)], c the first push's stuck part, b the
/// way back's. With no history nothing would stay (0.48 of mu p0 does here, and 0.08, the mesh's own, put on at once). MEASURED: within 0.020 of mu p0 inside a / 2, 0.065 inside 0.7 a, where it turns within a cell.
const OVER: f64 = 0.035;

#[test]
fn hertz_let_back_keeps_what_mindlin_says() {
    let st = lib("steel-s235");
    let es = st.field(material_core::Field::Young).unwrap().value() / (2.0 * (1.0 - st.field(material_core::Field::Poisson).unwrap().value().powi(2)));
    let (w, h, t, mu) = (16.0, 16.0, 0.25, 0.3);
    let right: Vec<f64> = steps(0.0, 2.25, 9).into_iter().chain([3.5, 7.0, w]).collect();
    let xs: Vec<f64> = right.iter().skip(1).rev().map(|x| -x).chain(right.iter().copied()).collect();
    let d = [0.0, 0.25, 0.75, 1.75, 4.75, h];
    let zs: Vec<f64> = d.iter().rev().map(|x| h - x).chain(d.iter().skip(1).map(|x| h + x)).collect();
    let p = pieces(vec![boxb([-w, 0.0, 0.0], [w, t, h]), boxb([-w, 0.0, h], [w, t, 2.0 * h])], [&xs, &[0.0, t], &zs], |c| (c.z > h) as usize, |x| x);
    let top = name_where(&p.mesh[1], |x| x.z == 2.0 * h);
    let mut s = p.study(&[&st, &st]);
    for b in 0..2 {
        for y in [0.0, t] {
            s.supports.push((b, Support::Roller { face: name_where(&p.mesh[b], |x| x.y == y) }));
        }
    }
    s.supports.push((0, Support::Fixed { face: name_where(&p.mesh[0], |x| x.z == 0.0) }));
    // Pressed by an overlap under a top that stays level, so that it does not tip.
    s.supports.push((1, Support::Roller { face: top.clone() }));
    s.contacts = vec![Contact { crown: Some(|x| x.x * x.x / 200.0 - OVER), ..touch([0, 1], Some(mu)) }];
    s.reduced = true;
    let n = run(&s).unwrap().contacts[0].force;
    let (q, back) = (0.7 * mu * n, 0.7 * mu * n);
    let push = |x: f64| (1, Load::Force { face: name_where(&p.mesh[1], |x| x.x == w), total: Vec3::X * x });
    (s.loads, s.load_steps) = (vec![push(q), push(-back)], vec![2, 3]);
    let r = run(&s).unwrap();
    let now = &r.history.as_ref().unwrap().steps[2][0];
    println!("{:.1e} N of friction left in all", now.side.x);
    assert!(now.side.x.abs() < 1e-6 * q);
    let a = (4.0 * n / t * 100.0 / (HALF * es)).sqrt();
    let f = |x: f64, c: f64| (1.0 - x * x / c / c).max(0.0).sqrt();
    let (c, b) = (a * (1.0 - q / (mu * n)).sqrt(), a * (1.0 - back / (2.0 * mu * n)).sqrt());
    let high = mu * 2.0 * n / t / (HALF * a);
    let (mut worst, mut inner) = (0.0f64, 0.0f64);
    for k in r.contacts[0].corners.iter().filter(|k| k.closed && k.at.y == 0.0) {
        let x = k.at.x;
        let hand = (f(x, a) - c / a * f(x, c)) - 2.0 * (f(x, a) - b / a * f(x, b));
        // side is what holds the second body: against the first push.
        let got = -k.side.unwrap().x / k.area / high;
        println!("x {x:6.3}: {got:8.4} by hand {hand:8.4}");
        if x.abs() < 0.7 * a {
            worst = worst.max((got - hand).abs());
        }
        if x.abs() < 0.5 * a {
            inner = inner.max((got - hand).abs());
        }
    }
    println!("P {:.1} N/mm; pressed to {a:.4}, first stuck to {c:.4}, on the way back to {b:.4}; within {inner:.3} of mu p0 inside a / 2, {worst:.3} inside 0.7 a", n / t);
    assert!(inner < 0.025 && worst < 0.08);
    // The same end put on at once is another state: the order is what is being read.
    s.load_steps = vec![2, 2];
    let at_once = run(&s).unwrap();
    let locked = |r: &BondedResult| r.contacts[0].corners.iter().filter_map(|k| Some(k.side?.x.abs() / k.area / high)).fold(0.0, f64::max);
    println!("the most friction locked in, of mu p0: {:.3} in steps, {:.3} at once", locked(&r), locked(&at_once));
    assert!(locked(&r) > 0.45 && locked(&at_once) < 0.1);
}

/// TWO BOLTS, ONE AFTER THE OTHER: the shank of [`sleeve`] and a second one round it, between the same stiff heads. While the
/// first is tightened to F1 the second, fixed to both heads, is a strut: it takes F1 k2 / (k2 + kc). Tightening it to F2 then lets the first off
/// by (F2 + that) k1 / (k1 + kc). Tightened together both reach what was asked.
#[test]
fn the_second_bolt_lets_the_first_off() {
    let (m, stiff) = (iso_nu(200_000.0, 0.0), iso_nu(2e11, 0.0));
    let zs: Vec<f64> = [-5.0, -1.0].into_iter().chain(steps(0.0, 20.0, 2)).chain([21.0, 25.0]).collect();
    let p = pieces(
        vec![ring(5.0, 7.0, -1.0, 21.0), ring(5.0, 15.0, 21.0, 25.0), ring(5.0, 15.0, -5.0, -1.0), ring(8.0, 12.0, 0.0, 20.0), ring(8.0, 12.0, 20.0, 21.0), ring(8.0, 12.0, -1.0, 0.0), ring(13.0, 15.0, -1.0, 21.0)],
        [&[5.0, 7.0, 8.0, 12.0, 13.0, 15.0], &steps(0.0, HALF / 2.0, 4), &zs],
        |c| if c.z > 21.0 { 1 } else if c.z < -1.0 { 2 } else if c.x < 7.0 { 0 } else if c.x > 13.0 { 6 } else if c.x < 8.0 || c.x > 12.0 { NONE } else if c.z > 20.0 { 4 } else if c.z < 0.0 { 5 } else { 3 },
        polar,
    );
    let mut s = p.study(&[&m, &stiff, &stiff, &m, &stiff, &stiff, &m]);
    for b in 0..7 {
        for on in [(|x: Vec3| x.x == 0.0) as fn(Vec3) -> bool, |x| x.y == 0.0] {
            s.supports.push((b, Support::Roller { face: name_where(&p.mesh[b], on) }));
        }
    }
    s.supports.push((2, Support::Roller { face: name_where(&p.mesh[2], |x| x.z == -5.0) }));
    s.contacts = vec![touch([4, 3], None), touch([5, 3], None)];
    let shank = |b: usize, r: f64| name_where(&p.mesh[b], move |x| (x.x.hypot(x.y) - r).abs() < 1e-9);
    s.bolts = vec![Bolt { body: 0, face: shank(0, 7.0), force: 1000.0, step: 1 }, Bolt { body: 6, face: shank(6, 15.0), force: 700.0, step: 2 }];
    let r = run(&s).unwrap();
    let b = &r.history.as_deref().unwrap().bolts;
    let strut = 1000.0 * (56.0 / 22.0) / (56.0 / 22.0 + 4.0);
    let want = 1000.0 - (700.0 + strut) * SHARE;
    println!("the first {:.6} then {:.6} N, by hand {want:.6}; the second {:?}", b[0].forces[0], b[0].forces[1], b[1].forces);
    assert!((b[0].forces[1] / want - 1.0).abs() < 5e-6 && (b[1].forces[0] / -strut - 1.0).abs() < 1e-5 && (b[1].forces[1] / 700.0 - 1.0).abs() < 1e-8);
    s.bolts[1].step = 1;
    let r = run(&s).unwrap();
    let h = r.history.unwrap();
    println!("together {:?} and {:?}, the sleeve pressed by {:.4}", h.bolts[0].forces, h.bolts[1].forces, h.steps[0][0].force);
    assert!((h.bolts[0].forces[0] / 1000.0 - 1.0).abs() < 1e-8 && (h.bolts[1].forces[0] / 700.0 - 1.0).abs() < 1e-8 && (h.steps[0][0].force / 1700.0 - 1.0).abs() < 1e-6);
}

#[test]
fn what_steps_refuse() {
    let (m, stiff, st) = (iso_nu(200_000.0, 0.0), iso_nu(2e8, 0.0), lib("steel-s235"));
    let p = sleeve();
    let made = |change: &dyn Fn(&mut BondedStudy)| {
        let mut s = tightened(&p, &m, &stiff, None, 1000.0);
        pulled(&mut s, &p, 500.0);
        change(&mut s);
        let e = run(&s).unwrap_err();
        println!("{e}");
        e
    };
    assert!(matches!(made(&|s| s.load_steps = vec![3]), FeaError::StepEmpty { step: 2, last: 3 }));
    assert!(matches!(made(&|s| s.load_steps = vec![0]), FeaError::StepEmpty { step: 0, .. }));
    assert!(matches!(made(&|s| s.bolts[0].force = 0.0), FeaError::Bolt { body: 0, what } if what.contains("over nought")));
    assert!(matches!(made(&|s| { let b = s.bolts[0].clone(); s.bolts.push(b) }), FeaError::Bolt { body: 0, what } if what.contains("twice")));
    assert!(matches!(made(&|s| s.most_corners = 5), FeaError::JointTooLarge { corners: 12.., most: 5 }));
    assert!(matches!(made(&|s| s.contacts.clear()), FeaError::StepsWithoutContact));
    assert!(matches!(made(&|s| s.heat_step = Some(4)), FeaError::StepEmpty { step: 3, last: 4 }));
    assert!(matches!(made(&|s| s.heat_step = Some(0)), FeaError::StepEmpty { step: 0, .. }));
    let flat = name_where(&p.mesh[0], |x| x.y == 0.0);
    assert!(matches!(made(&|s| s.bolts[0].face = flat.clone()), FeaError::NotCylindrical { .. }));
    // The clamped sleeve pulls on nothing: it is no bolt.
    let wall = name_where(&p.mesh[3], |x| (x.x.hypot(x.y) - 12.0).abs() < 1e-9);
    let e = made(&|s| (s.bolts[0].body, s.bolts[0].face) = (3, wall.clone()));
    assert!(matches!(e, FeaError::BoltNotReached { body: 3, .. } | FeaError::ContactLifts { .. } | FeaError::Bolt { body: 3, .. }), "{e}");
    // Nothing to swing: the last step tightens.
    let s = tightened(&p, &m, &stiff, None, 1000.0);
    assert!(matches!(run_swung(&s, Cycle::ZeroToMax, &mut |_| true), Err(FeaError::NothingSwings)));
    // Stopped where it is asked to; still going past what was expected, it says so.
    let q = plates();
    let s = pressed(&q, &st, 0.2, 5000.0, 999.9);
    let e = run_watched(&s, &mut |x| !matches!(x.stage, Stage::Reducing)).unwrap_err();
    println!("{e}");
    assert!(matches!(e, FeaError::Stopped { stage: Stage::Reducing }));
    let words = |sweeps| Progress { stage: Stage::Stepping { step: 2, of: 3, sweeps }, fraction: None, work: None }.words();
    println!("{}\n{}", words(64), words(2048));
    assert!(words(64).ends_with("step 2 of 3") && words(2048).contains("still going: 2048 sweeps where 2000") && words(2048).contains("20000"));
    let mut few = s.clone();
    few.most_sweeps = 5;
    let e = run(&few).unwrap_err();
    println!("{e}");
    assert!(matches!(e, FeaError::JointNotSettled { step: 1, sweeps: 5 }) && e.to_string().contains("tighten a little more"));
}

/// A STUD WITH NO HEAD, glued to a plate and only butting on the one above it: drawing it up takes it off that plate, and it never pulls. (That was said
/// of the plate, "the loads pull body 3 off the faces it rests on", until SR1900.)
#[test]
fn a_stud_without_a_head_is_never_tight() {
    let st = lib("steel-s235");
    let p = pieces(
        vec![ring(5.0, 7.0, 4.0, 24.0), ring(5.0, 12.0, 0.0, 4.0), ring(5.0, 12.0, 24.0, 28.0)],
        [&[5.0, 7.0, 12.0], &steps(0.0, HALF / 2.0, 4), &[0.0, 4.0, 14.0, 24.0, 28.0]],
        |c| if c.z < 4.0 { 1 } else if c.z > 24.0 { 2 } else if c.x < 7.0 { 0 } else { NONE },
        polar,
    );
    for mu in [None, Some(0.2)] {
        let mut s = p.study(&[&st; 3]);
        for b in 0..3 {
            for on in [(|x: Vec3| x.x == 0.0) as fn(Vec3) -> bool, |x| x.y == 0.0] {
                s.supports.push((b, Support::Roller { face: name_where(&p.mesh[b], on) }));
            }
        }
        s.supports.push((1, Support::Fixed { face: name_where(&p.mesh[1], |x| x.z == 0.0) }));
        s.supports.push((2, Support::Fixed { face: name_where(&p.mesh[2], |x| x.z == 28.0) }));
        s.contacts = vec![touch([0, 2], mu)];
        s.bolts = vec![Bolt { body: 0, face: name_where(&p.mesh[0], |x| (x.x.hypot(x.y) - 7.0).abs() < 1e-9), force: 1000.0, step: 1 }];
        let e = run(&s).unwrap_err();
        println!("{e}");
        assert!(matches!(e, FeaError::BoltNotReached { body: 0, asked: 1000.0, got } if got.abs() < 1e-6), "{e}");
        assert_eq!(e.to_string(), "BoltNotReached: body 1 cannot be tightened to 1000 N: however far it is drawn up it pulls with 0.0 N; see that its head and its nut each press on what it clamps, and that nothing else keeps them apart");
    }
}

/// A STAND-IN FOR A RIGID PART, too stiff: a block 1e11 times as stiff as the pad under it (it begins at 1e9). What presses is lost in its rounding,
/// and no figure is given. A hundred thousand times is as good as rigid and is answered.
#[test]
fn a_part_too_stiff_for_the_other_is_not_answered() {
    let p = pieces(vec![boxb([0.0, 0.0, 0.0], [20.0, 4.0, 6.0]), boxb([0.0, 0.0, 6.0], [20.0, 4.0, 12.0])], [&steps(0.0, 20.0, 8), &[0.0, 4.0], &steps(0.0, 12.0, 4)], |c| (c.z > 6.0) as usize, |x| x);
    let pad = iso_nu(100.0, 0.3);
    for (times, fine) in [(1e5, true), (1e11, false)] {
        let block = iso_nu(100.0 * times, 0.3);
        let mut s = p.study(&[&pad, &block]);
        for b in 0..2 {
            for y in [0.0, 4.0] {
                s.supports.push((b, Support::Roller { face: name_where(&p.mesh[b], |x| x.y == y) }));
            }
        }
        s.supports.push((0, Support::Fixed { face: name_where(&p.mesh[0], |x| x.z == 0.0) }));
        let top = name_where(&p.mesh[1], |x| x.z == 12.0);
        s.contacts = vec![touch([0, 1], Some(0.2))];
        // Pressed, pushed along by half of what friction holds, and tipped by a moment: its far end is all but off.
        s.loads = vec![(1, Load::Force { face: top.clone(), total: Vec3::Z * -1.0 }), (1, Load::Force { face: top.clone(), total: Vec3::X * 0.1 }), (1, Load::Moment { face: top, moment: Vec3::Y * 3.0 })];
        s.load_steps = vec![1, 2, 3];
        match run(&s) {
            Ok(r) => assert!(fine && (r.contacts[0].force - 1.0).abs() < 1e-7, "{times:e}: {}", r.contacts[0].force),
            Err(e) => {
                println!("{times:e}: {e}");
                assert!(!fine && matches!(e, FeaError::JointOffLaw { off } if off > 1e-5 && off < 1e-2), "{e}");
                assert!(e.to_string().starts_with("JointOffLaw: the answer breaks the contact's own rule by ") && e.to_string().contains("a hundred thousand times the other's stiffness, no more"));
            }
        }
    }
}
