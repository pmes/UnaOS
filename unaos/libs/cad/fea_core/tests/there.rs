// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-PRESSURE-THERE (SR1908): the pressure AT a place of a contact, worked back from the means the corners' forces give, and a rim that begins to
//! lift between them.

mod bench;
mod bonded_common;
use bench::{iso_nu, name_where};
use bonded_common::*;
use fea_core::bonded::{BondedResult, run};
use fea_core::contact::{Contact, ContactResult};
use fea_core::{Load, Support, VolMesh};
use geom_core::Vec3;
use material_core::Material;
use sketch_core::Profile;
use std::f64::consts::PI;

const KINDS: [(&str, bool, Option<f64>, bool); 4] = [("grips", false, None, false), ("slides", true, None, false), ("friction", false, Some(0.2), false), ("friction in steps", false, Some(0.2), true)];

fn ring(a: f64, b: f64, lo: f64, hi: f64) -> VolMesh {
    body(&Profile { outer: bench::circle(0.0, 0.0, b, 2.0 * PI, 0), holes: vec![bench::circle(0.0, 0.0, a, -2.0 * PI, 1)] }, lo, hi)
}

/// A ring on a ring, its inner circles curved too, which no mesher's are.
fn stacked(a: f64, b: f64, cells: usize, n: usize) -> Pieces {
    let polar = |x: Vec3| {
        let (c, s) = if x.y == 0.0 || x.y == 2.0 * PI { (1.0, 0.0) } else { (x.y.cos(), x.y.sin()) };
        Vec3::new(x.x * c, x.x * s, x.z)
    };
    pieces(vec![ring(a, b, 0.0, 4.0), ring(a, b, 4.0, 8.0)], [&steps(a, b, cells), &steps(0.0, 2.0 * PI, n), &steps(0.0, 8.0, 2)], |c| (c.z > 4.0) as usize, polar)
}

/// The same two rings by the product's own mesher: `h` mm, `q` steps a quarter turn.
fn meshed(a: f64, b: f64, h: f64, q: u32) -> Pieces {
    let (lo, hi) = (ring(a, b, 0.0, 4.0).body, ring(a, b, 4.0, 8.0).body);
    let m = volmesh_core::mesh_bonded(&[&lo, &hi], &volmesh_core::MeshParams { h, max_elements: 200_000 }, &volmesh_core::SizeField { per_quarter_turn: Some(q), faces: vec![], grade: 1.6 }, T).unwrap();
    let mut out = Pieces { mesh: vec![], nodes: vec![], glued: vec![], total: m.nodes };
    for b in m.bodies {
        out.mesh.push(b.mesh);
        out.nodes.push(b.nodes);
        out.glued.push(b.glued);
    }
    out
}

/// The lower ring held below, the upper pressed by 1000 N and by a couple.
fn pressed(p: &Pieces, m: [&Material; 2], b: f64, (_, slides, mu, reduced): (&str, bool, Option<f64>, bool), couple: f64) -> BondedResult {
    let mut s = p.study(&m);
    s.supports = vec![(0, Support::Fixed { face: name_where(&p.mesh[0], |x| x.z == 0.0) })];
    if slides {
        for (x, axes) in [(b, [true, true, false]), (-b, [false, true, false])] {
            let at = p.mesh[1].nodes.iter().copied().filter(|q| q.z == 8.0).min_by(|p, q| (*p - Vec3::new(x, 0.0, 8.0)).mag().total_cmp(&(*q - Vec3::new(x, 0.0, 8.0)).mag())).unwrap();
            s.supports.push((1, Support::Point { at, axes }));
        }
    }
    let top = || name_where(&p.mesh[1], |x: Vec3| x.z == 8.0);
    s.loads = vec![(1, Load::Force { face: top(), total: Vec3::Z * -1000.0 }), (1, Load::Moment { face: top(), moment: Vec3::Y * couple })];
    s.contacts = vec![Contact { bodies: [0, 1], slides, mu, over: 0.0, crown: None, conductance: None }];
    s.reduced = reduced;
    run(&s).unwrap()
}

fn farthest(c: &ContactResult, want: impl Fn(Vec3) -> f64) -> f64 {
    c.corners.iter().filter(|x| x.closed).map(|x| (x.there.unwrap() - want(x.at)).abs()).fold(0.0, f64::max)
}

/// Pressed evenly it is the same at every place, and nothing lifts; and the means are what they were.
#[test]
fn an_even_pressure_is_even_at_every_place() {
    let st = lib("steel-s235");
    for (p, b) in [(stacked(5.0, 9.0, 2, 12), 9.0), (stacked(6.0, 16.0, 2, 12), 16.0)] {
        for (kind, slides, mu, reduced) in KINDS {
            let mut s = p.study(&[&st, &st]);
            s.supports = vec![(0, Support::Roller { face: name_where(&p.mesh[0], |x| x.z == 0.0) })];
            for (x, axes) in [(b, [true, true, false]), (-b, [false, true, false])] {
                s.supports.push((0, Support::Point { at: Vec3::new(x, 0.0, 0.0), axes }));
                s.supports.push((1, Support::Point { at: Vec3::new(x, 0.0, 8.0), axes }));
            }
            s.loads = vec![(1, Load::Pressure { face: name_where(&p.mesh[1], |x| x.z == 8.0), p: 10.0 })];
            s.contacts = vec![Contact { bodies: [0, 1], slides, mu, over: 0.0, crown: None, conductance: None }];
            s.reduced = reduced;
            let c = run(&s).unwrap().contacts.remove(0);
            println!("to {b}, {kind}: 10 MPa to {:.1e}, lifting {:?}, steep {:.1e}", farthest(&c, |_| 10.0), c.lifting, c.steep().unwrap());
            assert!(c.there && farthest(&c, |_| 10.0) < 1e-9 && c.lifting.is_none() && c.steep().unwrap() < 1e-9);
        }
    }
}

/// A stiff ring on a soft one, tipped: straight across the face, F / A + M x / I, to the couple F (a^2 + b^2) / 4 b that lifts the rim, and past it.
/// Three meshes of the product's own mesher and one drawn by hand.
fn tipped(meshes: &[(f64, u32)], kinds: &[(&str, bool, Option<f64>, bool)]) {
    let (soft, stiff) = (iso_nu(1000.0, 0.0), iso_nu(1e8, 0.0));
    let (a, b, f) = (5.0f64, 9.0f64, 1000.0);
    let lifts = f * (a * a + b * b) / 4.0 / b;
    let mean = f / PI / (b * b - a * a);
    // Part open by hand: p = k (x - x0) over the ring, by strips: the highest pressure.
    let hand = |tip: f64| -> (f64, f64, f64) {
        let width = |x: f64| 2.0 * ((b * b - x * x).max(0.0).sqrt() - (a * a - x * x).max(0.0).sqrt());
        let sums = |x0: f64| (0..20000).map(|i| x0 + (b - x0) * (i as f64 + 0.5) / 20000.0).fold([0.0f64; 3], |s, x| { let w = width(x) * (b - x0) / 20000.0; [s[0] + w * (x - x0), s[1] + w * (x - x0) * x, s[2] + w] });
        let (mut lo, mut hi) = (-b, 0.99 * b);
        for _ in 0..60 {
            let m = 0.5 * (lo + hi);
            let s = sums(m);
            if s[1] / s[0] < tip / f { lo = m } else { hi = m }
        }
        let s = sums(lo);
        (f / s[0] * (b - lo), s[2] / (PI * (b * b - a * a)), lo)
    };
    let of = |p: &Pieces, kind, share: f64| pressed(p, [&soft, &stiff], b, kind, share * lifts).contacts.remove(0);
    for &(h, q) in meshes {
        let p = meshed(a, b, h, q);
        for &kind in kinds {
            for share in [0.5, 0.99, 1.0] {
                let c = of(&p, kind, share);
                let (hi, lo) = (c.highest().unwrap().0, c.lowest().unwrap().0);
                let told = c.corners.iter().filter_map(|x| x.pressure).fold(0.0, f64::max);
                println!("{h} mm, {}, {share}: {hi:.4} MPa of {:.4} (its mean {told:.4}), least {lo:.4} of {:.4}, lifting {:?}, changes by {:.3}", kind.0, (1.0 + share) * mean, (1.0 - share) * mean, c.lifting, c.steep().unwrap());
                assert!(c.there && (hi / (1.0 + share) / mean - 1.0).abs() < 1e-3 && (lo - (1.0 - share) * mean).abs() < 1e-3 * mean);
                assert!(farthest(&c, |x| mean * (1.0 + share * x.x / b)) < 5e-3 * mean && c.lifting.is_none());
            }
            // Past it the corners are all pressed still, and it says that the rim is not.
            let c = of(&p, kind, 1.01);
            let (at, by) = c.lifting.expect("it lifts");
            println!("   1.01: {by:.4} MPa at ({:.2}, {:.2}), {:.4} pressed", at.x, at.y, c.pressed / c.area);
            assert!(c.pressed == c.area && (by / mean + 0.01).abs() < 2e-3 && (at.x + b).abs() < 0.05 * b && c.lowest().unwrap().0 == 0.0);
        }
        // Well open: the triangle by statics.
        for share in if h > 2.5 { &[1.2, 1.5][..] } else { &[1.2] } {
            let c = of(&p, kinds[0], *share);
            let (hi, h) = (c.highest().unwrap().0, hand(*share * lifts).0);
            println!("   {share}: {hi:.4} MPa, by hand {h:.4} ({:+.2} %)", 100.0 * (hi / h - 1.0));
            assert!((hi / h - 1.0).abs() < 0.03 && c.lifting.is_none());
        }
    }
}

#[test]
#[ignore = "release: up to 36,732 DOF"]
fn a_tipped_rim_is_told_as_it_lifts_on_three_meshes() {
    tipped(&[(4.0, 2), (3.0, 2), (2.0, 3)], &KINDS[..1]);
    tipped(&[(3.0, 2)], &KINDS);
}

/// A step in the pressure inside the face, 10 MPa beside 0.5, through a layer thick enough to spread it over a cell and one far too thin: worked
/// back it swings past both, under nought where the step is sharp, and says how much; no place is said to lift.
/// And the lip 2 mm past a heavy load, which does curl up: a coarse mesh has it pressed and says it lifts, a finer one has it open.
#[test]
fn a_step_in_the_pressure_lifts_nothing() {
    let (soft, stiff) = (iso_nu(1000.0, 0.0), iso_nu(1e7, 0.0));
    for (n, t, step) in [(10, 1.0, 10.0), (20, 1.0, 10.0), (10, 1.0, 18.0), (20, 1.0, 18.0), (10, 0.25, 10.0), (10, 0.25, 15.0), (20, 0.25, 15.0)] {
        let outline = Profile { outer: bench::lines(&[(0.0, 4.0), (20.0, 4.0), (20.0, 4.0 + t), (step, 4.0 + t), (step, 4.0 + 2.0 * t), (0.0, 4.0 + 2.0 * t)]), holes: vec![] };
        let sweep = volmesh_core::Sweep::Extrude { profile: &outline, frame: volmesh_core::Frame::WORLD, dir: Vec3::Z, length: 2.0 };
        let upper = volmesh_core::mesh_sweep(&sweep, &volmesh_core::MeshParams { h: 0.5, max_elements: 1_000_000 }, T).unwrap().mesh;
        let p = pieces(vec![boxb([0.0; 3], [20.0, 4.0, 2.0]), upper], [&steps(0.0, 20.0, 2 * n), &[0.0, 4.0, 4.0 + t, 4.0 + 2.0 * t], &[0.0, 2.0]], |c| if c.y < 4.0 { 0 } else if c.y > 4.0 + t && c.x > step { NONE } else { 1 }, |x| x);
        let mut s = p.study(&[&stiff, &soft]);
        s.supports = vec![(0, Support::Fixed { face: name_where(&p.mesh[0], |x| x.y == 0.0) })];
        let press = |k: f64, by: f64| (1, Load::Pressure { face: name_where(&p.mesh[1], |x| (x.y - 4.0 - k * t).abs() < 1e-9), p: by });
        s.loads = vec![press(2.0, 10.0), press(1.0, 0.5)];
        s.contacts = vec![Contact { bodies: [0, 1], slides: false, mu: None, over: 0.0, crown: None, conductance: None }];
        let c = run(&s).unwrap().contacts.remove(0);
        let (lo, hi) = c.corners.iter().filter(|x| x.closed).map(|x| x.there.unwrap()).fold((f64::INFINITY, 0.0f64), |(l, h), x| (l.min(x), h.max(x)));
        println!("{n} cells, {t} thick, step at {step}: {lo:.3} to {hi:.3} MPa at the places, {:.4} pressed, lifting {:?}, changes by {:.3}", c.pressed / c.area, c.lifting, c.steep().unwrap());
        if step == 18.0 {
            assert!(if n == 10 { c.pressed == c.area && c.lifting.is_some_and(|x| x.0.x == 20.0) } else { c.pressed < c.area });
            continue;
        }
        assert!(c.lifting.is_none() && c.pressed == c.area && c.lowest().unwrap().0 >= 0.0);
        assert!(t == 1.0 || lo < -1.0 && c.steep().unwrap() > 0.1, "the sharp one swings, and tells");
    }
}
