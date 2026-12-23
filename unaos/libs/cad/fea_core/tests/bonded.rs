// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-MULTIMATERIAL (SR1586): bodies of different materials glued where they touch, against closed forms.
//! * SERIES: 10 x 10 x 25 of steel under 10 x 10 x 25 of aluminium, the sides on rollers (uniaxial strain, a linear field
//!   per body): sigma_zz = P / A in both, sigma_xx = nu / (1 - nu) sigma_zz by each nu, the end moves
//!   P / A (L1 / M1 + L2 / M2), M = E (1 - nu) / ((1 + nu)(1 - 2 nu)).
//! * PARALLEL: two bars side by side pulled by one moved end: sigma = E delta / L each, so the force divides by E A; a
//!   node on the bond carries BOTH stresses.
//! * BIMETAL: a steel and an aluminium strip under a temperature change against Timoshenko's curvature
//!   (J. Opt. Soc. Am. 11 (1925) 233-255).
//! * COMPOUND CYLINDER: an aluminium ring on a steel one under inner pressure, plane strain, against Lame's equations with
//!   the pressure between them from equal radial displacement.
//! * ONE MATERIAL TWICE is one body's answer; no bond edge, nothing left out.

mod bench;
mod bonded_common;
use bench::{iso_nu, name_where, quarter_annulus};
use bonded_common::*;
use fea_core::{FeaError, Load, Study, Support, run};
use geom_core::Vec3;
use material_core::{Field, Material};

fn figure(m: &Material, f: Field) -> f64 {
    m.field(f).unwrap().value()
}

fn bars(nz: usize) -> Pieces {
    let zs: Vec<f64> = steps(0.0, 25.0, nz).into_iter().chain(steps(25.0, 50.0, nz).into_iter().skip(1)).collect();
    let g = steps(0.0, 10.0, 2);
    pieces(vec![boxb([0.0; 3], [10.0, 10.0, 25.0]), boxb([0.0, 0.0, 25.0], [10.0, 10.0, 50.0])], [&g, &g, &zs], |c| (c.z > 25.0) as usize, |x| x)
}

/// The four sides of each bar and the bottom on rollers.
fn sides(p: &Pieces) -> Vec<(usize, Support)> {
    let mut v = vec![(0, Support::Roller { face: name_where(&p.mesh[0], |x| x.z == 0.0) })];
    for b in 0..2 {
        for on in [(|x: Vec3| x.x == 0.0) as fn(Vec3) -> bool, |x| x.x == 10.0, |x| x.y == 0.0, |x| x.y == 10.0] {
            v.push((b, Support::Roller { face: name_where(&p.mesh[b], on) }));
        }
    }
    v
}

#[test]
fn two_bars_in_series_carry_one_stress_and_move_by_each_modulus() {
    let p = bars(2);
    let (st, al) = (lib("steel-s235"), lib("al-6061-t6"));
    let mut s = p.study(&[&st, &al]);
    s.supports = sides(&p);
    let f = 10_000.0;
    s.loads = vec![(1, Load::Force { face: name_where(&p.mesh[1], |x| x.z == 50.0), total: Vec3::Z * f })];
    let r = fea_core::bonded::run(&s).unwrap();
    let sz = f / 100.0;
    let m = |x: &Material| {
        let (e, nu) = (figure(x, Field::Young), figure(x, Field::Poisson));
        (e * (1.0 - nu) / ((1.0 + nu) * (1.0 - 2.0 * nu)), nu / (1.0 - nu))
    };
    let end = sz * (25.0 / m(&st).0 + 25.0 / m(&al).0);
    println!("end {} against {end}", r.peak_displacement.value);
    assert!((r.peak_displacement.value - end).abs() < 1e-9 * end);
    for (b, mat) in [&st, &al].into_iter().enumerate() {
        let sx = m(mat).1 * sz;
        for q in &r.bodies[b].result.nodal_stress {
            assert!((q[2] - sz).abs() < 1e-6 * sz && (q[0] - sx).abs() < 1e-6 * sz, "body {b}: {q:?}");
        }
        // Safety against ITS OWN yield: von Mises = sigma_zz - sigma_xx.
        let want = figure(mat, Field::Yield) / (sz - sx);
        println!("body {b}: safety {:?} against {want}; {:?}", r.bodies[b].factor(), r.bodies[b].settled.as_ref().and_then(|x| x.left_out_words("the body")));
        assert!((r.bodies[b].factor().unwrap() - want).abs() < 1e-6 * want);
    }
    // A bond node: the axial stress is one, the side stress two (each body's own).
    for (i, j) in p.shared(0, 1) {
        let (a, b) = (r.bodies[0].result.nodal_stress[i], r.bodies[1].result.nodal_stress[j]);
        assert!((a[2] - b[2]).abs() < 1e-6 * sz && (a[0] - b[0]).abs() > 1.0);
    }
    assert_eq!(r.lowest().unwrap().0, 0, "the steel is nearer its yield");
    let (nf, nm) = r.reactions.residual();
    assert!(nf < 1e-5 && nm < 1e-3, "{nf} {nm}");
}

#[test]
fn two_bars_side_by_side_share_the_force_by_stiffness_and_a_bond_node_has_two_stresses() {
    // nu 0: clamped ends change nothing across the bars, so the field is exactly linear.
    let (stiff, soft) = (iso_nu(210_000.0, 0.0), iso_nu(70_000.0, 0.0));
    let (xs, ys, zs) = (steps(0.0, 20.0, 4), steps(0.0, 10.0, 2), steps(0.0, 40.0, 4));
    let p = pieces(vec![boxb([0.0; 3], [10.0, 10.0, 40.0]), boxb([10.0, 0.0, 0.0], [20.0, 10.0, 40.0])], [&xs, &ys, &zs], |c| (c.x > 10.0) as usize, |x| x);
    let mut s = p.study(&[&stiff, &soft]);
    let d = 0.04;
    for b in 0..2 {
        s.supports.push((b, Support::Fixed { face: name_where(&p.mesh[b], |x| x.z == 0.0) }));
        s.supports.push((b, Support::Moved { face: name_where(&p.mesh[b], |x| x.z == 40.0), by: Vec3::Z * d }));
    }
    let r = fea_core::bonded::run(&s).unwrap();
    for (i, j) in p.shared(0, 1) {
        let (a, b) = (r.bodies[0].result.nodal_stress[i][2], r.bodies[1].result.nodal_stress[j][2]);
        assert!((a - 210.0).abs() < 1e-6 && (b - 70.0).abs() < 1e-6, "a bond node's two stresses {a} {b}");
    }
    let top: f64 = r.reactions.supports.iter().map(|x| x.force.z).filter(|&f| f > 0.0).sum();
    println!("the moved ends pull {top} N against {}", 28_000.0);
    assert!((top - 28_000.0).abs() < 1e-5);
    // Real figures: the force each bar carries at mid height, by its Gauss points' mean stress.
    let (st, al) = (lib("steel-s235"), lib("al-6061-t6"));
    let mut s = p.study(&[&st, &al]);
    for b in 0..2 {
        s.supports.push((b, Support::Fixed { face: name_where(&p.mesh[b], |x| x.z == 0.0) }));
        s.supports.push((b, Support::Moved { face: name_where(&p.mesh[b], |x| x.z == 40.0), by: Vec3::Z * d }));
    }
    let r = fea_core::bonded::run(&s).unwrap();
    let mean = |b: usize| {
        let g: Vec<f64> = r.bodies[b].result.gauss.iter().filter(|(_, g)| (10.0..30.0).contains(&g.point.z)).map(|(_, g)| g.stress[2]).collect();
        g.iter().sum::<f64>() / g.len() as f64
    };
    let share = mean(0) / (mean(0) + mean(1));
    let want = 210_000.0 / (210_000.0 + 68_900.0);
    println!("steel's share of the force {share:.5} against E A {want:.5}");
    assert!((share - want).abs() < 0.005 * want);
}

fn strip(n: usize, w: usize, l: f64) -> Pieces {
    let zs: Vec<f64> = steps(0.0, 1.0, n).into_iter().chain(steps(1.0, 2.0, n).into_iter().skip(1)).collect();
    pieces(vec![boxb([0.0; 3], [l, 2.0, 1.0]), boxb([0.0, 0.0, 1.0], [l, 2.0, 2.0])], [&steps(0.0, l, (l * n as f64 / 2.0) as usize), &steps(0.0, 2.0, w), &zs], |c| (c.z > 1.0) as usize, |x| x)
}

/// The strip's curvature over its middle half, the solve's result beside it.
fn bent(p: &Pieces, l: f64) -> (f64, fea_core::bonded::BondedResult) {
    let (st, al) = (lib("steel-s235"), lib("al-6061-t6"));
    let mut s = p.study(&[&st, &al]);
    s.supports = vec![
        (0, Support::Point { at: Vec3::ZERO, axes: [true, true, true] }),
        (0, Support::Point { at: Vec3::new(l, 0.0, 0.0), axes: [false, true, true] }),
        (0, Support::Point { at: Vec3::new(0.0, 2.0, 0.0), axes: [false, false, true] }),
    ];
    s.loads = vec![(0, Load::Temperature { delta: 100.0 })];
    let r = fea_core::bonded::run(&s).unwrap();
    let w = |x: f64| {
        let i = p.mesh[0].nodes.iter().position(|q| q.dist(Vec3::new(x, 1.0, 1.0)) < 1e-9).expect("a node on the middle line");
        r.bodies[0].result.displacement[i].z
    };
    let a = l / 4.0;
    (-(w(a) - 2.0 * w(2.0 * a) + w(3.0 * a)) / (a * a), r)
}

/// Timoshenko 1925, eq. (4): the curvature of a strip of layers 1 (below) and 2 (above), m = t1 / t2, n = E1 / E2.
fn timoshenko(t1: f64, t2: f64, e1: f64, e2: f64, da_dt: f64) -> f64 {
    let (h, m, n) = (t1 + t2, t1 / t2, e1 / e2);
    6.0 * da_dt * (1.0 + m) * (1.0 + m) / (h * (3.0 * (1.0 + m) * (1.0 + m) + (1.0 + m * n) * (m * m + 1.0 / (m * n))))
}

#[test]
fn the_bimetal_strip_bends_as_timoshenko_says() {
    let (st, al) = (lib("steel-s235"), lib("al-6061-t6"));
    let da = (figure(&al, Field::Expansion) - figure(&st, Field::Expansion)) * 100.0;
    let want = timoshenko(1.0, 1.0, figure(&st, Field::Young), figure(&al, Field::Young), da);
    let (k, r) = bent(&strip(2, 2, 24.0), 24.0);
    println!("curvature {k:.6e} against {want:.6e} /mm: {:+.2} %", 100.0 * (k / want - 1.0));
    for b in &r.bodies {
        println!("  peak {:.1} MPa, safety {:?}; {:?}", b.result.worst.von_mises, b.factor(), b.settled.as_ref().and_then(|x| x.left_out_words("the body")));
    }
    assert!(k > 0.0, "the side that grows more is on the outside: hogging, the middle rises");
    assert!((k / want - 1.0).abs() < 0.03);
    // The bond holds each body's own expansion: with the steel's figure on both it only grows.
    let mut same = al.clone();
    if let material_core::Model::Isotropic(i) = &mut same.model {
        i.expansion = match &st.model {
            material_core::Model::Isotropic(x) => x.expansion.clone(),
            _ => None,
        };
    }
    let p = strip(2, 2, 24.0);
    let mut s = p.study(&[&st, &same]);
    s.supports = vec![
        (0, Support::Point { at: Vec3::ZERO, axes: [true, true, true] }),
        (0, Support::Point { at: Vec3::new(24.0, 0.0, 0.0), axes: [false, true, true] }),
        (0, Support::Point { at: Vec3::new(0.0, 2.0, 0.0), axes: [false, false, true] }),
    ];
    s.loads = vec![(0, Load::Temperature { delta: 100.0 })];
    let r = fea_core::bonded::run(&s).unwrap();
    assert!(r.bodies.iter().all(|b| b.result.worst.von_mises < 1e-6), "equal expansion: no stress");
}

fn ring(nr: usize, nt: usize) -> Pieces {
    let rs: Vec<f64> = steps(10.0, 15.0, nr).into_iter().chain(steps(15.0, 20.0, nr).into_iter().skip(1)).collect();
    let q = std::f64::consts::FRAC_PI_2;
    let (ri, ro) = (quarter_annulus(10.0, 15.0), quarter_annulus(15.0, 20.0));
    pieces(vec![body(&ri, 0.0, 3.0), body(&ro, 0.0, 3.0)], [&rs, &steps(0.0, q, nt), &steps(0.0, 3.0, 1)], |c| (c.x > 15.0) as usize, |x| {
        // The axes exactly: cos of a rounded quarter turn is 6e-17, not 0.
        let (c, s) = if x.y == 0.0 { (1.0, 0.0) } else if x.y == q { (0.0, 1.0) } else { (x.y.cos(), x.y.sin()) };
        Vec3::new(x.x * c, x.x * s, x.z)
    })
}

#[test]
fn a_compound_cylinder_answers_lame() {
    let p = ring(5, 8);
    let (st, al) = (lib("steel-s235"), lib("al-6061-t6"));
    let mut s = p.study(&[&st, &al]);
    for b in 0..2 {
        for on in [(|x: Vec3| x.x == 0.0) as fn(Vec3) -> bool, |x| x.y == 0.0, |x| x.z == 0.0, |x| x.z == 3.0] {
            s.supports.push((b, Support::Roller { face: name_where(&p.mesh[b], on) }));
        }
    }
    let pi = 50.0;
    s.loads = vec![(0, Load::Pressure { face: name_where(&p.mesh[0], |x| (x.x.hypot(x.y) - 10.0).abs() < 1e-9), p: pi })];
    let r = fea_core::bonded::run(&s).unwrap();
    // Lame, plane strain: u(r) = (1 + nu) / E [(1 - 2 nu) A r + B / r], sigma = A -/+ B / r^2.
    let (a, c, b) = (10.0f64, 15.0f64, 20.0f64);
    let eg = |m: &Material| (figure(m, Field::Young), figure(m, Field::Poisson));
    let ((e1, n1), (e2, n2)) = (eg(&st), eg(&al));
    let u = |e: f64, n: f64, aa: f64, bb: f64, x: f64| (1.0 + n) / e * ((1.0 - 2.0 * n) * aa * x + bb / x);
    let inner = |q: f64| ((pi * a * a - q * c * c) / (c * c - a * a), (pi - q) * a * a * c * c / (c * c - a * a));
    let outer = |q: f64| (q * c * c / (b * b - c * c), q * c * c * b * b / (b * b - c * c));
    let gap = |q: f64| {
        let ((a1, b1), (a2, b2)) = (inner(q), outer(q));
        u(e1, n1, a1, b1, c) - u(e2, n2, a2, b2, c)
    };
    let q = gap(0.0) / (gap(0.0) - gap(1.0));
    let ((a1, b1), (a2, b2)) = (inner(q), outer(q));
    println!("between the rings {q:.4} MPa");
    let mut worst = [0.0f64; 3];
    for (i, (m, (aa, bb), (e, n))) in p.mesh.iter().zip([((a1, b1), (e1, n1)), ((a2, b2), (e2, n2))]).map(|(m, (x, y))| (m, x, y)).enumerate() {
        for (k, x) in m.nodes.iter().enumerate() {
            let rr = x.x.hypot(x.y);
            let d = r.bodies[i].result.displacement[k];
            worst[0] = worst[0].max(((d.x * x.x + d.y * x.y) / rr - u(e, n, aa, bb, rr)).abs() / u(e1, n1, a1, b1, a));
            if x.y == 0.0 {
                let t = r.bodies[i].result.nodal_stress[k];
                worst[1] = worst[1].max((t[1] - (aa + bb / rr / rr)).abs());
                worst[2] = worst[2].max((t[0] - (aa - bb / rr / rr)).abs());
            }
        }
    }
    println!("worst: displacement {:.2e} of the bore's, hoop {:.3} MPa, radial {:.3} MPa (hoop at the bore {:.2})", worst[0], worst[1], worst[2], a1 + b1 / 100.0);
    assert!(worst[0] < 1e-3 && worst[1] < 0.03 * (a1 + b1 / 100.0) && worst[2] < 0.03 * pi);
    // The hoop stress jumps at the bond: one node, two values.
    let (i, j) = p.shared(0, 1).into_iter().find(|&(i, _)| p.mesh[0].nodes[i].dist(Vec3::new(15.0, 0.0, 0.0)) < 1e-9).unwrap();
    let (h1, h2) = (r.bodies[0].result.nodal_stress[i][1], r.bodies[1].result.nodal_stress[j][1]);
    println!("hoop at the bond: steel {h1:.2} against {:.2}, aluminium {h2:.2} against {:.2}", a1 + b1 / 225.0, a2 + b2 / 225.0);
    assert!((h1 - (a1 + b1 / 225.0)).abs() < 1.0 && (h2 - (a2 + b2 / 225.0)).abs() < 1.0);
}

#[test]
fn one_material_twice_is_one_body() {
    let p = bars(2);
    let st = lib("steel-s235");
    let mut s = p.study(&[&st, &st]);
    s.supports = vec![(0, Support::Fixed { face: name_where(&p.mesh[0], |x| x.z == 0.0) })];
    s.loads = vec![(1, Load::Force { face: name_where(&p.mesh[1], |x| x.z == 50.0), total: Vec3::new(500.0, 0.0, 1000.0) }), (0, Load::Gravity { g: Vec3::X * -9810.0 })];
    let r = fea_core::bonded::run(&s).unwrap();
    let g = steps(0.0, 10.0, 2);
    let one = pieces(vec![boxb([0.0; 3], [10.0, 10.0, 50.0])], [&g, &g, &steps(0.0, 50.0, 4)], |_| 0, |x| x);
    let mut o = Study::new(&one.mesh[0], &st, T);
    o.supports = vec![Support::Fixed { face: name_where(&one.mesh[0], |x| x.z == 0.0) }];
    o.loads = vec![Load::Force { face: name_where(&one.mesh[0], |x| x.z == 50.0), total: Vec3::new(500.0, 0.0, 1000.0) }, Load::Gravity { g: Vec3::X * -9810.0 }];
    let w = run(&o).unwrap();
    println!("energy {} / {}, move {} / {}", r.energy, w.energy, r.peak_displacement.value, w.peak_displacement.value);
    assert!((r.energy - w.energy).abs() < 1e-9 * w.energy && (r.peak_displacement.value - w.peak_displacement.value).abs() < 1e-9 * w.peak_displacement.value);
    let parts: f64 = r.bodies.iter().map(|b| b.result.energy).sum();
    assert!((parts - r.energy).abs() < 1e-9 * r.energy, "the bodies' energies add up");
    assert!(r.bodies.iter().all(|b| b.settled.as_ref().is_none_or(|x| !x.places.iter().any(|p| p.kind == fea_core::settled::Kind::Bond))));
    // The clamp is the highest place of both, and the same figure there (a node on the bond itself is averaged per body).
    let high = |x: &Option<fea_core::Settled>| x.as_ref().unwrap().places.iter().map(|p| p.highest).fold(0.0, f64::max);
    let one = fea_core::settle(&o, &w).unwrap();
    assert!((high(&r.bodies[0].settled) - high(&one)).abs() < 1e-9 * w.worst.von_mises && high(&one) == w.worst.von_mises);
}

/// FEA-WARM (SR1760): two metals alike in all but how they grow are one until something warms them.
#[test]
fn metals_that_differ_in_growth_alone_part_only_when_warmed() {
    let p = bars(2);
    let st = lib("steel-s235");
    let mut grows = st.clone();
    if let material_core::Model::Isotropic(i) = &mut grows.model {
        i.expansion = lib("al-6061-t6").field(Field::Expansion).ok().cloned();
    }
    let bond = |other: &Material, warmed: Option<f64>| {
        let mut s = p.study(&[&st, other]);
        s.supports = vec![(0, Support::Fixed { face: name_where(&p.mesh[0], |x| x.z == 0.0) })];
        s.loads = vec![(1, Load::Force { face: name_where(&p.mesh[1], |x| x.z == 50.0), total: Vec3::Z * 1000.0 })];
        s.loads.extend(warmed.map(|delta| (0, Load::Temperature { delta })));
        let r = fea_core::bonded::run(&s).unwrap();
        r.bodies.iter().any(|b| b.settled.as_ref().is_some_and(|x| x.places.iter().any(|q| q.kind == fea_core::settled::Kind::Bond)))
    };
    assert_eq!([bond(&grows, None), bond(&grows, Some(0.0)), bond(&grows, Some(80.0)), bond(&st, Some(80.0))], [false, false, true, false]);
}

#[test]
fn what_a_bonded_study_refuses() {
    let p = bars(1);
    let (st, al) = (lib("steel-s235"), lib("al-6061-t6"));
    let bond = name_where(&p.mesh[1], |x| x.z == 25.0);
    let foot = (0, Support::Fixed { face: name_where(&p.mesh[0], |x| x.z == 0.0) });
    let top = (1, Load::Pressure { face: name_where(&p.mesh[1], |x| x.z == 50.0), p: 1.0 });
    let mut s = p.study(&[&st, &al]);
    s.supports = vec![foot.clone()];
    s.loads = vec![top.clone(), (1, Load::Pressure { face: bond.clone(), p: 1.0 })];
    let e = fea_core::bonded::run(&s).unwrap_err();
    println!("{e}");
    assert!(matches!(e, FeaError::GluedFace { item: "load", index: 1, to: 0, .. }));
    s.loads.pop();
    s.supports.push((1, Support::Fixed { face: bond }));
    assert!(matches!(fea_core::bonded::run(&s).unwrap_err(), FeaError::GluedFace { item: "support", index: 1, to: 0, .. }));
    s.supports.pop();
    // Not held: the same rigid-motion words as one body.
    s.supports.clear();
    assert!(matches!(fea_core::bonded::run(&s).unwrap_err(), FeaError::Unconstrained { .. }));
    s.supports.push(foot);
    // A material without the figure it needs refuses by its own name.
    let pla = lib("pla");
    let mut b = p.study(&[&st, &pla]);
    b.supports = s.supports.clone();
    b.loads = vec![top];
    let e = fea_core::bonded::run(&b).unwrap_err();
    println!("{e}");
    assert!(format!("{e}").contains("pla has no sourced young"));
    // Two bodies that share no node are two pieces.
    let mut far = p.nodes[1].clone();
    let most = p.total as u32;
    let shared: Vec<u32> = p.shared(0, 1).iter().map(|x| p.nodes[0][x.0]).collect();
    for g in &mut far {
        if let Some(k) = shared.iter().position(|x| x == g) {
            *g = most + k as u32;
        }
    }
    let mut a = s.clone();
    a.bodies[1].nodes = &far;
    assert!(matches!(fea_core::bonded::run(&a).unwrap_err(), FeaError::Disconnected { pieces: 2 }));
    a.bodies[1].nodes = &far[1..];
    assert!(matches!(fea_core::bonded::run(&a).unwrap_err(), FeaError::BondNodes { body: 1, .. }));
}
