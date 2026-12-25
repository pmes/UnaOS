// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-WALK (SR1901): a joint that slides on a little each time its load comes and goes, for ever. Its forces repeat from the second round on, so
//! until SR1901 it was said to have come back to where it was, and was given a life.
//! * THE BAR ON TWO PADS. One pad is let off while the other is pressed harder, turn and turn about, and a steady push Q goes along the bar. The light
//!   pad holds c = mu N_light. While Q <= 2 c each pad can carry its half always, and the bar comes to rest. Past that each pad in its turn is
//!   slid over by what the other holds too much, and the bar goes on by (Q - 2 c) / k a round, k = E A / L of the bar between the pads.
//! * A BLOCK THAT ROCKS, one end lifting after the other.

mod bench;
mod bonded_common;
use bench::{iso_nu, name_where};
use bonded_common::*;
use fea_core::bonded::{BondedStudy, run, run_swung};
use fea_core::contact::{Contact, MOST_ROUNDS};
use fea_core::{Cycle, FeaError, Load, Support};
use geom_core::Vec3;
use material_core::Material;

const MU: f64 = 0.2;

fn rubs(bodies: [usize; 2], mu: f64) -> Contact {
    Contact { bodies, slides: false, mu: Some(mu), over: 0.0, crown: None, conductance: None }
}

/// A bar 64 long, 4 wide and 0.75 thick, with a foot 2 long under either end (one a little deeper, so that they are two faces), on two pads. Its top
/// stays level, as half of one held from both sides: it does not bend.
fn bar() -> Pieces {
    use geom_core::Vec3 as V;
    let under = [(0.0, -1.25), (64.0, -1.25), (64.0, 0.5), (62.0, 0.5), (62.0, -0.5), (2.0, -0.5), (2.0, 0.0), (0.0, 0.0)];
    let p = sketch_core::Profile { outer: bench::lines(&under), holes: vec![] };
    let sw = volmesh_core::Sweep::Extrude { profile: &p, frame: volmesh_core::Frame { o: V::ZERO, x: V::X, y: -V::Z, z: V::Y }, dir: V::Y, length: 4.0 };
    let strip = volmesh_core::mesh_sweep(&sw, &volmesh_core::MeshParams { h: 4.0, max_elements: 1_000_000 }, T).expect("the bar").mesh;
    let xs: Vec<f64> = [0.0, 1.0, 2.0].into_iter().chain(steps(12.0, 52.0, 4)).chain([62.0, 63.0, 64.0]).collect();
    pieces(
        vec![strip, boxb([0.0, 0.0, -1.5], [2.0, 4.0, 0.0]), boxb([62.0, 0.0, -1.5], [64.0, 4.0, -0.5])],
        [&xs, &[0.0, 4.0], &[-1.5, -0.5, 0.0, 0.5, 1.25]],
        |c| if c.z > 0.5 { 0 } else if c.x < 2.0 { if c.z > 0.0 { 0 } else { 1 } } else if c.x > 62.0 { if c.z > -0.5 { 0 } else { 2 } } else { NONE },
        |x| x,
    )
}

/// Each pad pressed by `n`; `q` along the bar, half at either end; then `by` more on the first pad and less on the second, for the swing.
fn on_pads<'a>(p: &'a Pieces, m: &'a Material, stiff: &'a Material, n: f64, q: f64, by: f64) -> BondedStudy<'a> {
    let mut s = p.study(&[m, stiff, stiff]);
    for b in 0..3 {
        for y in [0.0, 4.0] {
            s.supports.push((b, Support::Roller { face: name_where(&p.mesh[b], |x| x.y == y) }));
        }
    }
    s.supports.push((0, Support::Roller { face: name_where(&p.mesh[0], |x| x.z == 1.25) }));
    for (b, xs) in [(1, [0.0, 2.0]), (2, [62.0, 64.0])] {
        for x in xs {
            s.supports.push((b, Support::Roller { face: name_where(&p.mesh[b], |v| v.x == x) }));
        }
    }
    s.contacts = vec![rubs([0, 1], 1.0), rubs([0, 2], 1.0)];
    let up = |b: usize, f: f64| (b, Load::Force { face: name_where(&p.mesh[b], |x| x.z == -1.5), total: Vec3::Z * f });
    let along = |x: f64| (0, Load::Force { face: name_where(&p.mesh[0], |v| v.x == x), total: Vec3::X * (0.5 * q) });
    s.loads = vec![up(1, n), up(2, n), along(0.0), along(64.0), up(1, by), up(2, -by)];
    s.load_steps = vec![1, 1, 2, 2, 3, 3];
    s
}

#[test]
fn a_bar_on_two_pads_stands_up_to_twice_what_the_light_one_holds() {
    let (m, stiff, p) = (iso_nu(200_000.0, 0.0), iso_nu(2e8, 0.0), bar());
    let (n, by) = (1000.0, 600.0);
    let c = n - by;
    let k = 200_000.0 * 3.0 / 62.0;
    let go = |share: f64| run_swung(&on_pads(&p, &m, &stiff, n, share * 2.0 * c, by), Cycle::Reversed, &mut |_| true);
    for share in [0.5, 0.9, 0.99] {
        let h = go(share).unwrap_or_else(|e| panic!("{share}: {e}")).0.history.unwrap();
        println!("{share} of 2 c = {:.1} N: at rest after {} rounds", 2.0 * c, h.rounds);
        assert!(h.rounds < MOST_ROUNDS);
    }
    for share in [1.002, 1.005, 1.01, 1.1, 1.5, 2.0] {
        let e = go(share).map(|_| ()).expect_err("it walks");
        let FeaError::SwingNotSettled { rounds, on: Some((bodies, mm)), stroke, .. } = e else { panic!("{share}: {e}") };
        // Its feet do not swing back at all: no creep is too small to be told from that (SR1910).
        assert!(mm > 0.1 * stroke && !e.to_string().contains("coarse mesh"), "{stroke}");
        let hand = (share - 1.0) * 2.0 * c / k;
        println!("{share}: {mm:.4e} mm a round, by hand {hand:.4e} ({:+.2} %), seen after {rounds}; {e}", 100.0 * (mm / hand - 1.0));
        // MEASURED: the slope 1.4 % over the hand's (the feet give a little too), the threshold 0.08 % of 2 c over it.
        assert!((mm - hand).abs() < 0.02 * hand + 1e-3 * 2.0 * c / k, "{share}");
        assert!(rounds <= 8 && matches!(bodies, [0, 1] | [0, 2]));
        assert!(e.to_string().contains("works itself loose: each time the load comes and goes body ") && e.to_string().contains("Tighten it more, let the load swing less"));
    }
}

/// The block it was found on: 20 long, pressed by 5000 N, pushed along by 0.6 of what friction holds and rocked, both ways, by 0.6 of what tips it.
fn rocked<'a>(p: &'a Pieces, m: &'a Material, q: f64, tip: f64) -> BondedStudy<'a> {
    let f = 5000.0;
    let mut s = p.study(&[m, m]);
    for b in 0..2 {
        for y in [0.0, 4.0] {
            s.supports.push((b, Support::Roller { face: name_where(&p.mesh[b], |x| x.y == y) }));
        }
    }
    s.supports.push((0, Support::Fixed { face: name_where(&p.mesh[0], |x| x.z == 0.0) }));
    let top = || name_where(&p.mesh[1], |x: Vec3| x.z == 12.0);
    s.contacts = vec![rubs([0, 1], MU)];
    s.loads = vec![
        (1, Load::Force { face: top(), total: Vec3::Z * -f }),
        (1, Load::Force { face: top(), total: Vec3::X * (q * MU * f) }),
        (1, Load::Moment { face: top(), moment: Vec3::Y * (tip * f * 10.0) }),
    ];
    s.load_steps = vec![1, 2, 3];
    s
}

fn block() -> Pieces {
    pieces(vec![boxb([0.0, 0.0, 0.0], [20.0, 4.0, 6.0]), boxb([0.0, 0.0, 6.0], [20.0, 4.0, 12.0])], [&steps(0.0, 20.0, 8), &[0.0, 4.0], &steps(0.0, 12.0, 4)], |c| (c.z > 6.0) as usize, |x| x)
}

/// Here faces lift and land, and each stroke goes in parts ([`fea_core::contact::PARTS`]). The same rounds written out as steps, 32 to a stroke, go on
/// by as much: MEASURED 3.76e-3 mm both, where strokes in one part said 1.617e-3 (a corner that lands was held where it had hovered).
/// By hand only its size: Q L / E A, L the 12 between the middles of what presses at either end, is 1.4e-3 for the block alone.
#[test]
fn a_block_that_rocks_under_a_steady_push_walks() {
    let (st, p) = (lib("steel-s235"), block());
    let e = run_swung(&rocked(&p, &st, 0.6, 0.6), Cycle::Reversed, &mut |_| true).map(|_| ()).expect_err("it walks");
    let FeaError::SwingNotSettled { rounds, on: Some(([0, 1], mm)), .. } = e else { panic!("{e}") };
    println!("{mm:.4e} mm a round, seen after {rounds}\n{e}");
    let (top, parts) = (name_where(&p.mesh[1], |x: Vec3| x.z == 12.0), 32);
    let mut s = rocked(&p, &st, 0.6, 0.6);
    let mut far = Vec::new();
    for round in 0..4 {
        for k in 0..2 * parts {
            let by = 0.6 * 5000.0 * 20.0 / parts as f64;
            s.loads.push((1, Load::Moment { face: top.clone(), moment: Vec3::Y * if k < parts { -by } else { by } }));
            s.load_steps.push(4 + round * 2 * parts + k);
        }
        let r = run(&s).unwrap();
        far.push(r.bodies[1].result.displacement.iter().zip(&p.mesh[1].nodes).filter(|x| x.1.z == 6.0).map(|x| x.0.x).fold(f64::INFINITY, f64::min));
    }
    let by: Vec<f64> = far.windows(2).map(|w| w[1] - w[0]).collect();
    println!("written out: {by:.4?} mm more each round");
    assert!((by[2] / by[1] - 1.0).abs() < 1e-3 && (mm / by[2] - 1.0).abs() < 0.015);
}

/// It walks a little and STOPS: that is a joint that beds in, and it is answered, with the rounds it took (its places move by 0.6 of the round before).
/// One that never opens and is not pushed near its limit repeats at once.
#[test]
fn a_block_that_beds_in_is_answered() {
    let (st, p) = (lib("steel-s235"), block());
    for (q, tip, c, least, most) in [(0.6, 0.3, Cycle::ZeroToMax, 5, 20), (0.0, 0.6, Cycle::ZeroToMax, 5, 20), (0.3, 0.3, Cycle::Reversed, 2, 2)] {
        let (on, off) = run_swung(&rocked(&p, &st, q, tip), c, &mut |_| true).unwrap_or_else(|e| panic!("{q} {tip}: {e}"));
        let rounds = on.history.unwrap().rounds;
        println!("pushed by {q}, rocked by {tip}, {c:?}: at rest after {rounds} rounds, {:.2e} mm slid", off.contacts[0].rub.unwrap().far);
        assert!((least..=most).contains(&rounds), "{rounds}");
    }
}
