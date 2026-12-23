// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-BONDED-KINDS (SR1704): natural frequencies of bodies glued where they touch, against closed forms.
//! * TWO BARS END TO END, held at one end, the sides on rollers (so the bar's equation is exact, c^2 = M / rho by the constrained
//!   modulus M): the first frequency w is the least root of tan(w L1 / c1) tan(w L2 / c2) = (M1 / c1) / (M2 / c2).
//! * A SANDWICH, aluminium on both sides of steel, held at one end: Euler-Bernoulli by the transformed section, sum(E I) over sum(rho A).
//! * ONE MATERIAL TWICE is one body's answer on the same mesh; one body through the bonded road is the plain road, bit for bit.

mod bench;
mod bonded_common;
use bench::{iso_fixture, name_where, rel};
use bonded_common::*;
use fea_core::bonded::{BondedStudy, run_modal_watched};
use fea_core::contact::Contact;
use fea_core::kinds::modal_lines;
use fea_core::{FeaError, Load, Modal, Study, Support};
use geom_core::Vec3;
use material_core::{Field, Material};
use std::f64::consts::PI;

fn figure(m: &Material, f: Field) -> f64 {
    m.field(f).unwrap().value()
}

/// (the constrained modulus, the density).
fn stiff(m: &Material) -> (f64, f64) {
    let (e, nu) = (figure(m, Field::Young), figure(m, Field::Poisson));
    (e * (1.0 - nu) / ((1.0 + nu) * (1.0 - 2.0 * nu)), m.density().unwrap().value)
}

fn modal(s: &BondedStudy, modes: usize) -> Modal {
    run_modal_watched(s, modes, &mut |_| true).unwrap_or_else(|e| panic!("{e}"))
}

/// 10 x 10, the first `L1` long, the second `L2`, `n` cells each; `one`: the same mesh as one body.
const L1: f64 = 25.0;
const L2: f64 = 35.0;
fn bars(n: usize, one: bool) -> Pieces {
    let zs: Vec<f64> = steps(0.0, L1, n).into_iter().chain(steps(L1, L1 + L2, n).into_iter().skip(1)).collect();
    let g = steps(0.0, 10.0, 2);
    if one {
        return pieces(vec![boxb([0.0; 3], [10.0, 10.0, L1 + L2])], [&g, &g, &zs], |_| 0, |x| x);
    }
    pieces(vec![boxb([0.0; 3], [10.0, 10.0, L1]), boxb([0.0, 0.0, L1], [10.0, 10.0, L1 + L2])], [&g, &g, &zs], |c| (c.z > L1) as usize, |x| x)
}

/// The end z = 0 held along the bar, the four sides on rollers.
fn sides(p: &Pieces) -> Vec<(usize, Support)> {
    let mut v = vec![(0, Support::Roller { face: name_where(&p.mesh[0], |x| x.z == 0.0) })];
    for b in 0..p.mesh.len() {
        for on in [(|x: Vec3| x.x == 0.0) as fn(Vec3) -> bool, |x| x.x == 10.0, |x| x.y == 0.0, |x| x.y == 10.0] {
            v.push((b, Support::Roller { face: name_where(&p.mesh[b], on) }));
        }
    }
    v
}

/// The least root of the two-bar equation, in Hz.
fn two_bars(a: &Material, b: &Material) -> f64 {
    let ((m1, r1), (m2, r2)) = (stiff(a), stiff(b));
    let (c1, c2) = ((m1 / r1).sqrt(), (m2 / r2).sqrt());
    let (mut lo, mut hi) = (0.0, (PI * c1 / (2.0 * L1)).min(PI * c2 / (2.0 * L2)));
    for _ in 0..200 {
        let w = 0.5 * (lo + hi);
        if (w * L1 / c1).tan() * (w * L2 / c2).tan() < (m1 / c1) / (m2 / c2) { lo = w } else { hi = w }
    }
    lo / (2.0 * PI)
}

#[test]
fn two_bars_end_to_end_ring_at_the_least_root_of_their_equation() {
    let (st, al) = (lib("steel-s235"), lib("al-6061-t6"));
    for (what, a, b) in [("steel then aluminium", &st, &al), ("aluminium then steel", &al, &st), ("steel twice", &st, &st)] {
        let want = two_bars(a, b);
        let mut was = f64::INFINITY;
        for n in [2, 4] {
            let p = bars(n, false);
            let mut s = p.study(&[a, b]);
            s.supports = sides(&p);
            let r = modal(&s, 1);
            let e = (r.modes[0].hz - want) / want;
            println!("{what}, {n} cells a bar: {:.4} Hz against {want:.4}: {:+.2e}", r.modes[0].hz, e);
            // From above, and falling as the mesh is refined (the bound holds over a bond: one field, exact quadrature).
            assert!(r.straight && e > -1e-10 && e < was, "{what} {n}: {e:+.3e}");
            was = e;
            // Each body's own mass, and their sum.
            for (i, (m, l)) in [(a, L1), (b, L2)].into_iter().enumerate() {
                assert!(rel(r.masses[i].mass, 100.0 * l * m.density().unwrap().value) < 1e-12);
            }
            assert!(rel(r.mass_total, r.masses[0].mass + r.masses[1].mass) < 1e-15);
        }
        assert!(was < 1e-5, "{what}: {was:+.3e}");
    }
    // One material twice: a quarter wave in the whole length.
    let (m, rho) = stiff(&st);
    assert!(rel(two_bars(&st, &st), (m / rho).sqrt() / (4.0 * (L1 + L2))) < 1e-12);
}

#[test]
fn one_material_twice_is_one_body_and_one_body_is_the_plain_road() {
    let st = lib("steel-s235");
    let held = |p: &Pieces| Support::Fixed { face: name_where(&p.mesh[0], |x| x.z == 0.0) };
    let p = bars(3, false);
    let mut two = p.study(&[&st, &st]);
    two.supports = vec![(0, held(&p))];
    let q = bars(3, true);
    let mut plain = Study::new(&q.mesh[0], &st, T);
    plain.supports = vec![held(&q)];
    let (a, b) = (modal(&two, 4), fea_core::run_modal_watched(&plain, 4, &mut |_| true).unwrap());
    for (x, y) in a.modes.iter().zip(&b.modes) {
        println!("glued {} Hz, one body {} Hz: {:.1e}", x.hz, y.hz, rel(x.hz, y.hz));
        assert!(rel(x.hz, y.hz) < 1e-9);
        assert!((0..3).all(|d| (x.mass[d] - y.mass[d]).abs() < 1e-3), "{:?} {:?}", x.mass, y.mass);
    }
    assert_eq!(a.groups, b.groups);
    // One body given to the bonded road: every bit but the bytes it says (its bookkeeping).
    let own: Vec<u32> = (0..q.mesh[0].nodes.len() as u32).collect();
    let mut one = q.study(&[&st]);
    one.bodies[0].nodes = &own;
    one.supports = vec![(0, held(&q))];
    let mut c = modal(&one, 4);
    assert!(c.bytes > b.bytes);
    c.bytes = b.bytes;
    assert_eq!(c, b);
}

#[test]
fn a_sandwich_rings_by_its_transformed_section() {
    let (st, al) = (lib("steel-s235"), lib("al-6061-t6"));
    let (l, n) = (200.0, 20);
    let g = |x: f64| boxb([x, 0.0, 0.0], [x + if x == 2.5 { 5.0 } else { 2.5 }, 10.0, l]);
    let of = |c: Vec3| if c.x < 2.5 { 0 } else { 1 + (c.x > 7.5) as usize };
    let p = pieces(vec![g(0.0), g(2.5), g(7.5)], [&steps(0.0, 10.0, 4), &steps(0.0, 10.0, 2), &steps(0.0, l, n)], of, |x| x);
    let mut s = p.study(&[&al, &st, &al]);
    s.supports = (0..3).map(|b| (b, Support::Fixed { face: name_where(&p.mesh[b], |x| x.z == 0.0) })).collect();
    let r = modal(&s, 2);
    let (es, ea) = (figure(&st, Field::Young), figure(&al, Field::Young));
    let ra = 50.0 * (st.density().unwrap().value + al.density().unwrap().value);
    // Across the layers the steel is in the middle; along them the two share the depth.
    let across = es * 10.0 * 125.0 / 12.0 + ea * 10.0 * (1000.0 - 125.0) / 12.0;
    let along = (es + ea) * 5.0 * 1000.0 / 12.0;
    let f = |ei: f64| 1.875104069f64.powi(2) / (2.0 * PI * l * l) * (ei / ra).sqrt();
    for (m, ei) in r.modes.iter().zip([across, along]) {
        let e = (m.hz - f(ei)) / f(ei);
        println!("{:.3} Hz against {:.3}: {:+.3} %", m.hz, f(ei), 100.0 * e);
        // Measured +0.58 and +0.40 % on cells 10 mm long: the mesh and the clamp raise it, shear lowers it.
        assert!(e.abs() < 0.01, "{:+.3} %", 100.0 * e);
    }
    let lines = modal_lines(&r);
    assert!(lines[0].starts_with("mode 1: ") && lines[1].starts_with("mode 2: "), "{lines:?}");
}

#[test]
fn what_a_frequency_of_glued_bodies_refuses() {
    let st = lib("steel-s235");
    let p = bars(2, false);
    let mut s = p.study(&[&st, &st]);
    s.supports = sides(&p);
    let no = |s: &BondedStudy, modes: usize| run_modal_watched(s, modes, &mut |_| true).unwrap_err();
    assert!(matches!(no(&s, 0), FeaError::Modes { asked: 0, .. }));
    // A figure no source states is not invented, whichever body lacks it.
    let mut t = s.clone();
    let bare = iso_fixture();
    assert!(bare.density().is_err());
    t.bodies[1].material = &bare;
    println!("{}", no(&t, 1));
    assert!(matches!(no(&t, 1), FeaError::Material(_)));
    let mut t = s.clone();
    t.loads = vec![(0, Load::Temperature { delta: 5.0 })];
    assert!(matches!(no(&t, 1), FeaError::TemperatureInKind { .. }));
    let mut t = s.clone();
    t.contacts = vec![Contact { bodies: [0, 1], slides: true, mu: None, over: 0.0, crown: None, conductance: None }];
    let e = no(&t, 1);
    println!("{e}");
    assert!(matches!(e, FeaError::ContactInKind { .. }) && format!("{e}").contains("changes with the load, so there is no one stiffness"));
    // Stopped at the first word: nothing is held.
    assert!(matches!(run_modal_watched(&s, 1, &mut |_| false), Err(FeaError::Stopped { .. })));
    s.budget = 1 << 16;
    assert!(matches!(no(&s, 1), FeaError::TooLarge { .. }));
}
