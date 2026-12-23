// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-BONDED-KINDS (SR1705): linear buckling of bodies glued where they touch, against closed forms.
//! * A LAYERED COLUMN 10 x 10, aluminium 2.5 | steel 5 | aluminium 2.5, held at its foot, each layer pressed by its share of E A (one
//!   strain in all three): Euler's load by the transformed section, pi^2 sum(E I) / (4 L^2), across the layers and along them. (Two
//!   unlike layers bend as they are squeezed and have no such load.)
//! * ONE MATERIAL GLUED is one body's answer on the same mesh; one body through the bonded road is the plain road, bit for bit.
//! * THE YIELD FIGURE is the lowest of any body's, with its body; read away from places that do not settle it can say that a body
//!   yields first, never that none does.

mod bench;
mod bonded_common;
use bench::{name_where, rel};
use bonded_common::*;
use fea_core::bonded::{BondedStudy, run, run_buckling_watched};
use fea_core::contact::Contact;
use fea_core::kinds::buckling_lines_of;
use fea_core::{Buckling, FeaError, Load, Study, Support};
use geom_core::Vec3;
use material_core::{Field, Material};
use std::f64::consts::PI;

fn young(m: &Material) -> f64 {
    m.field(Field::Young).unwrap().value()
}

/// The column `l` long in `n` cells, as three layers, or as one body on the same mesh.
fn column(l: f64, n: usize, one: bool) -> Pieces {
    let grid = [&steps(0.0, 10.0, 4)[..], &steps(0.0, 10.0, 2)[..], &steps(0.0, l, n)[..]];
    if one {
        return pieces(vec![boxb([0.0; 3], [10.0, 10.0, l])], grid, |_| 0, |x| x);
    }
    let g = |a: f64, b: f64| boxb([a, 0.0, 0.0], [b, 10.0, l]);
    pieces(vec![g(0.0, 2.5), g(2.5, 7.5), g(7.5, 10.0)], grid, |c| if c.x < 2.5 { 0 } else { 1 + (c.x > 7.5) as usize }, |x| x)
}

/// 1 kN down in all, each layer its share of E A; the foot held.
fn pressed<'a>(p: &'a Pieces, l: f64, mats: &[&'a Material]) -> BondedStudy<'a> {
    let mut s = p.study(mats);
    let ea: Vec<f64> = mats.iter().zip([2.5, 5.0, 2.5]).map(|(m, w)| young(m) * w).collect();
    let all: f64 = ea.iter().sum();
    for b in 0..mats.len() {
        s.supports.push((b, Support::Fixed { face: name_where(&p.mesh[b], |x| x.z == 0.0) }));
        s.loads.push((b, Load::Force { face: name_where(&p.mesh[b], |x| x.z == l), total: Vec3::Z * (-1000.0 * ea[b] / all) }));
    }
    s
}

fn buckle(s: &BondedStudy, modes: usize) -> Buckling {
    let b = run_buckling_watched(s, modes, &mut |_| true).unwrap_or_else(|e| panic!("{e}"));
    println!("{} DOF: factors {:?}, shares {:?}, yields {:?} in body {:?} (read away from places: {})", b.dofs, b.modes.iter().map(|m| m.factor).collect::<Vec<_>>(), b.modes.iter().map(|m| m.share).collect::<Vec<_>>(), b.yield_factor, b.yield_body, b.yield_away);
    b
}

const NAMES: [&str; 3] = ["left", "core", "right"];
fn said(b: &Buckling) -> Vec<String> {
    let l = buckling_lines_of(b, &|i| NAMES[i].to_string());
    println!("{l:#?}");
    l
}

#[test]
fn a_layered_column_buckles_at_eulers_load_of_its_transformed_section() {
    let (st, al) = (lib("steel-s235"), lib("al-6061-t6"));
    let l = 200.0;
    let p = column(l, 20, false);
    let s = pressed(&p, l, &[&al, &st, &al]);
    let b = buckle(&s, 2);
    let (es, ea) = (young(&st), young(&al));
    let across = es * 10.0 * 125.0 / 12.0 + ea * 10.0 * (1000.0 - 125.0) / 12.0;
    let along = (es + ea) * 5.0 * 1000.0 / 12.0;
    for (m, ei) in b.modes.iter().zip([across, along]) {
        let want = PI * PI * ei / (4.0 * l * l) / 1000.0;
        let e = (m.factor - want) / want;
        println!("{:.4} against Euler {want:.4}: {:+.3} %", m.factor, 100.0 * e);
        // As the one-body column of tests/kinds_buckling.rs, whose +-0.5 % holds shear (-0.16 %) and the clamp.
        assert!(e.abs() < 0.01, "{:+.3} %", 100.0 * e);
        assert!(!m.concentrated, "the bond's edge runs the whole length and is not where the bending is: {}", m.share);
    }
    // The lowest figure and its body are the stress study's own.
    let low = run(&s).unwrap().lowest();
    assert_eq!((b.yield_body, b.yield_factor), (low.map(|x| x.0), low.map(|x| x.1)));
    // Layers one cell thick: the places left out hold too much of each for a verdict, and none is made up.
    assert!(b.yield_away && b.yield_body.is_none(), "the clamp and the bonds between unlike metals do not settle");
    let lines = said(&b);
    assert!(lines.iter().any(|w| w.starts_with("it buckles at ") && w.ends_with("(a sharp corner, the edge of a held face or of a bond)")), "{lines:?}");
    assert!(!lines.iter().any(|w| w.contains("before it yields")));
}

/// Three layers of one steel: the bonds settle, so a verdict turns on the clamp alone, and on rollers on nothing.
#[test]
fn the_yield_is_said_with_its_body_and_never_past_what_is_known() {
    let st = lib("steel-s235");
    let said_of = |l: f64, n: usize| {
        let p = column(l, n, false);
        let s = pressed(&p, l, &[&st, &st, &st]);
        let b = buckle(&s, 1);
        assert!(b.yield_away, "the clamp");
        // The lowest figure is the stress study's own, and so is the body it is of (the core: not the first).
        let (body, factor) = run(&s).unwrap().lowest().unwrap();
        assert_eq!((b.yield_body, b.yield_factor), (Some(body), Some(factor)));
        assert_eq!(body, 1);
        (b.yield_factor.unwrap(), b.modes[0].factor, NAMES[b.yield_body.unwrap()], said(&b))
    };
    let (y, f, name, lines) = said_of(40.0, 6);
    assert!(y < f && lines.iter().any(|w| w.starts_with(&format!("yields first, in {name}: at ")) && w.contains("read away from the places where the stress does not settle")), "{lines:?}");
    let (y, f, name, lines) = said_of(200.0, 20);
    assert!(y > f && lines.iter().any(|w| w.starts_with("it buckles at ") && w.contains("whether it yields first cannot be said") && w.contains(&format!("away from such places the first to yield is {name}, at "))), "{lines:?}");
    // Half a 10 x 20 column on rollers (tests/kinds_buckling.rs `roller_base`): 10 MPa everywhere, nothing left out.
    let l = 200.0;
    let p = column(l, 20, false);
    let mut s = pressed(&p, l, &[&st, &st, &st]);
    s.supports.clear();
    for b in 0..3 {
        s.supports.push((b, Support::Roller { face: name_where(&p.mesh[b], |x| x.z == 0.0) }));
        s.supports.push((b, Support::Roller { face: name_where(&p.mesh[b], |x| x.y == 0.0) }));
    }
    s.supports.push((1, Support::Point { at: Vec3::new(5.0, 0.0, l), axes: [true, false, false] }));
    let b = buckle(&s, 1);
    assert!(!b.yield_away && (b.yield_factor.unwrap() - 23.5).abs() < 1e-3, "{:?}", b.yield_factor);
    let (lines, name) = (said(&b), NAMES[b.yield_body.unwrap()]);
    assert!(lines.iter().any(|w| w.starts_with("it buckles before it yields: ") && w.ends_with(&format!("23.50 times the loads, in {name}"))), "{lines:?}");
}

#[test]
fn one_material_glued_is_one_body_and_one_body_is_the_plain_road() {
    let st = lib("steel-s235");
    let l = 100.0;
    let (p, q) = (column(l, 10, false), column(l, 10, true));
    let a = buckle(&pressed(&p, l, &[&st, &st, &st]), 2);
    let mut plain = Study::new(&q.mesh[0], &st, T);
    plain.supports = vec![Support::Fixed { face: name_where(&q.mesh[0], |x| x.z == 0.0) }];
    plain.loads = vec![Load::Force { face: name_where(&q.mesh[0], |x| x.z == l), total: Vec3::Z * -1000.0 }];
    let b = fea_core::run_buckling_watched(&plain, 2, &mut |_| true).unwrap();
    for (x, y) in a.modes.iter().zip(&b.modes) {
        println!("glued {}, one body {}: {:.1e}", x.factor, y.factor, rel(x.factor, y.factor));
        assert!(rel(x.factor, y.factor) < 1e-9);
    }
    same_zone(&a, &b);
    let own: Vec<u32> = (0..q.mesh[0].nodes.len() as u32).collect();
    let mut one = q.study(&[&st]);
    one.bodies[0].nodes = &own;
    one.supports = plain.supports.iter().map(|x| (0, x.clone())).collect();
    one.loads = plain.loads.iter().map(|x| (0, x.clone())).collect();
    let c = buckle(&one, 2);
    assert_eq!((&c.modes, &c.groups, c.iterations, c.reversed), (&b.modes, &b.groups, b.iterations, b.reversed));
}

/// The share of each mode's bending close to the clamp: some, and the same however the shape is drawn.
fn same_zone(a: &Buckling, b: &Buckling) {
    for (x, y) in a.modes.iter().zip(&b.modes) {
        println!("share glued {}, one body {}", x.share, y.share);
        assert!(x.share > 0.01 && y.share > 0.01 && rel(x.share, y.share) < 1e-6);
    }
}

/// A plate 1 mm thick glued on a block 9 mm thick is the 10 mm part they make: its zone is that part's, 5 mm, not the plate's 0.5.
#[test]
fn a_thin_plate_on_a_block_has_the_zone_of_the_part_they_make() {
    let st = lib("steel-s235");
    let l = 60.0;
    let xs: Vec<f64> = [0.0, 1.0].into_iter().chain(steps(1.0, 10.0, 3).into_iter().skip(1)).collect();
    let (ys, zs) = (steps(0.0, 10.0, 2), steps(0.0, l, 12));
    let p = pieces(vec![boxb([0.0; 3], [1.0, 10.0, l]), boxb([1.0, 0.0, 0.0], [10.0, 10.0, l])], [&xs, &ys, &zs], |c| (c.x > 1.0) as usize, |x| x);
    let q = pieces(vec![boxb([0.0; 3], [10.0, 10.0, l])], [&xs, &ys, &zs], |_| 0, |x| x);
    let on = |p: &Pieces, share: &[f64]| {
        let v = vec![&st; p.mesh.len()];
        let mut s = p.study(&v);
        for (b, f) in share.iter().enumerate() {
            s.supports.push((b, Support::Fixed { face: name_where(&p.mesh[b], |x| x.z == 0.0) }));
            s.loads.push((b, Load::Force { face: name_where(&p.mesh[b], |x| x.z == l), total: Vec3::Z * (-1000.0 * f) }));
        }
        buckle(&s, 1)
    };
    let (a, b) = (on(&p, &[0.1, 0.9]), on(&q, &[1.0]));
    assert!(rel(a.modes[0].factor, b.modes[0].factor) < 1e-9);
    same_zone(&a, &b);
}

#[test]
fn what_a_buckling_of_glued_bodies_refuses() {
    let st = lib("steel-s235");
    let p = column(40.0, 4, false);
    let s = pressed(&p, 40.0, &[&st, &st, &st]);
    let no = |s: &BondedStudy, modes: usize| run_buckling_watched(s, modes, &mut |_| panic!("refused before anything is solved")).unwrap_err();
    assert!(matches!(no(&s, 0), FeaError::Modes { .. }));
    let mut t = s.clone();
    t.loads.push((0, Load::Temperature { delta: 5.0 }));
    assert!(matches!(no(&t, 1), FeaError::TemperatureInKind { .. }));
    let mut t = s.clone();
    t.contacts = vec![Contact { bodies: [0, 1], slides: false, mu: None, over: 0.0, crown: None, conductance: None }];
    assert!(matches!(no(&t, 1), FeaError::ContactInKind { kind: "a buckling study" }));
    let mut t = s.clone();
    t.loads.clear();
    assert!(matches!(run_buckling_watched(&t, 1, &mut |_| true), Err(FeaError::NoLoad)));
    assert!(matches!(run_buckling_watched(&s, 1, &mut |_| false), Err(FeaError::Stopped { .. })));
}
