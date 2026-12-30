// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! BALL-FACE-POLE (LEDGER SR1933): a ball face that holds a point the ball was turned about, or both, cut: a dome, a whole ball. Every figure is held to
//! caps, segments and bars.

#[path = "common/ball.rs"]
mod ball;

use ball::*;
use brep_core::*;
use core::f64::consts::{PI, TAU};

fn poses() -> Vec<(&'static str, Transform)> {
    let turn = |x: f64, y: f64, z: f64, a: f64| Transform::from_rotation(Quat::from_axis_angle(v(x, y, z), a).unwrap()).unwrap();
    vec![("upright", turn(0.0, 0.0, 1.0, 0.0)), ("on its side", turn(1.0, 0.0, 0.0, PI / 2.0)), ("upside down", turn(0.0, 1.0, 0.0, PI)), ("leaning", turn(0.3, 1.0, -0.6, 2.1))]
}

/// `a` less `b`: the volume and the area it should have, in four poses, mirrored in one, and with what `b` takes; meshed.
fn cut(what: &str, a: &Brep, b: &Brep, vol: f64, skin: Option<f64>) {
    let whole = volume(a).unwrap();
    for (pose, m) in poses() {
        let (a, b) = (a.transformed(&m).unwrap(), b.transformed(&m).unwrap());
        let what = format!("{what}, {pose}");
        let got = difference(&a, &b, T).unwrap_or_else(|e| panic!("{what}: {e:?} {}", e.words()));
        validate(&got, T).unwrap();
        near(volume(&got).unwrap(), vol, 1e-12, &what);
        if let Some(s) = skin {
            near(area(&got).unwrap(), s, 1e-12, &format!("{what}, area"));
        }
        let core = intersection(&a, &b, T).unwrap_or_else(|e| panic!("{what}, core: {e:?}"));
        near(volume(&core).unwrap(), whole - vol, 1e-11, &format!("{what}, core"));
        if pose == "leaning" {
            meshes(&got, &what);
            meshes(&core, &format!("{what}, core"));
            let k = got.mirrored(&Plane::from_point_normal(v(1.0, 2.0, 3.0), v(1.0, -0.4, 0.7)).unwrap()).unwrap();
            near(volume(&k).unwrap(), vol, 1e-12, &format!("{what}, mirrored"));
            meshes(&k, &format!("{what}, mirrored"));
        }
    }
}

#[test]
fn a_dome_is_cut() {
    for u in [0.0, 1.0] {
        let (d, full) = (dome(-20.0, u), segment(-20.0, R));
        let flat = 2.0 * PI * R * (R + 20.0) + PI * (R * R - 400.0);
        let c = |a: f64| (R * R - a * a).sqrt();
        // A hole through the middle, square to the line it was turned about.
        cut("a hole across", &d, &bar(Vec3::X * -40.0, Vec3::X, 7.0, 80.0, 0.3), full - through(7.0), Some(flat - 4.0 * PI * R * (R - c(7.0)) + 4.0 * PI * 7.0 * c(7.0)));
        // A flat that takes the top square, one that takes it leaning, one beside it.
        for n in [Vec3::Z, v(0.2, 0.1, 1.0), v(1.0, 0.3, 0.5)] {
            let n = n.normalize().unwrap();
            cut(&format!("a flat at {n:?}"), &d, &half(n * 22.0, n), full - cap(4.0), Some(flat - 2.0 * PI * R * 4.0 + PI * (R * R - 484.0)));
        }
    }
}

#[test]
fn a_whole_ball_is_cut() {
    let b = whole();
    let c = |a: f64| (R * R - a * a).sqrt();
    let holed = |a: f64| Some(4.0 * PI * R * R - 4.0 * PI * R * (R - c(a)) + 4.0 * PI * a * c(a));
    // Clear of both poles; along the line it was turned about, so that it takes both; leaning over both.
    for d in [Vec3::X, v(1.0, 0.4, 0.5), Vec3::Z, v(0.05, 0.02, 1.0)] {
        for a in [4.0, 9.0] {
            let n = d.normalize().unwrap();
            cut(&format!("a hole {a} along {d:?}"), &b, &bar(n * -40.0, d, a, 80.0, 0.3), BALL - through(a), holed(a));
        }
    }
    // Off to one side, over one pole, and over neither.
    for n in [Vec3::X, v(0.1, 0.0, -1.0), v(1.0, 1.0, 1.0)] {
        let n = n.normalize().unwrap();
        for h in [-10.0, 0.7, 15.0] {
            cut(&format!("a flat {h} from the middle along {n:?}"), &b, &half(n * h, n), BALL - cap(R - h), Some(2.0 * PI * R * (R + h) + PI * (R * R - h * h)));
        }
    }
}

/// A flat that holds the line the ball was turned about runs through both poles, along meridians: it builds, by the seam, across it, and twice.
#[test]
fn a_flat_through_the_poles_builds() {
    for (what, b, full) in [("ball", whole(), BALL), ("dome", dome(-20.0, 0.0), segment(-20.0, R))] {
        for a in [0.0f64, 0.6, 2.0, 5.0] {
            let n = v(a.cos(), a.sin(), 0.0);
            cut(&format!("a {what} halved at {a}"), &b, &half(Vec3::ZERO, n), full * 0.5, None);
        }
        let quarter = difference(&difference(&b, &half(Vec3::ZERO, v(1.0, 0.2, 0.0)), T).unwrap(), &half(Vec3::ZERO, v(-0.3, 1.0, 0.0)), T).unwrap();
        // The angle left between the two flats.
        let left = PI - (v(1.0, 0.2, 0.0).normalize().unwrap().dot(v(-0.3, 1.0, 0.0).normalize().unwrap())).acos();
        near(volume(&quarter).unwrap(), full * left / TAU, 1e-12, &format!("a wedge of a {what}"));
        meshes(&quarter, what);
    }
}

/// A dome's face with no edge to its pole, as other programs make it (step_core refuses it where it is read): a cut says what is missing, and no point is
/// placed by it.
#[test]
fn a_pole_no_edge_runs_to_is_refused() {
    let mut b = dome(-20.0, 0.0);
    let seam = b.edges.iter().position(|e| e.v[0] != e.v[1]).unwrap() as u32;
    let top = b.vertices.iter().position(|x| x.p.dist(v(0.0, 0.0, R)) < 1e-9).unwrap() as u32;
    let gone: Vec<bool> = b.coedges.iter().map(|c| c.edge == seam).collect();
    let less = |i: u32| i - gone[..i as usize].iter().filter(|x| **x).count() as u32;
    for l in &mut b.loops {
        l.coedges = l.coedges.iter().filter(|&&c| !gone[c as usize]).map(|&c| less(c)).collect();
    }
    b.coedges.retain(|c| c.edge != seam);
    b.edges.remove(seam as usize);
    b.vertices.remove(top as usize);
    for c in &mut b.coedges {
        c.edge -= (c.edge > seam) as u32;
    }
    for e in &mut b.edges {
        e.v = e.v.map(|x| x - (x > top) as u32);
    }
    for (what, tool) in [("a hole over the pole", bar(v(-4.0, 0.0, -40.0), v(0.1, 0.0, 1.0), 6.0, 90.0, 0.0)), ("a hole across", bar(Vec3::X * -40.0, Vec3::X, 7.0, 80.0, 0.3)), ("a scallop", bar(v(15.0, 0.0, -40.0), Vec3::Z, 6.0, 80.0, 0.0))] {
        let got = difference(&b, &tool, T).map(|g| volume(&g));
        println!("{what}: {got:?}");
        assert_eq!(got, Err(Refusal::Unsupported(trim::ON_POLE)), "{what}");
    }
}
