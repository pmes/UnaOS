// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-MULTIMATERIAL (SR1585 under SR1586): the mesher's own glued meshes solved: two bars in series (a linear field in
//! each, so any conforming mesh is exact), the bimetal strip against Timoshenko, a sleeve pressed on from outside against
//! Lame's compound cylinder.

mod bench;
mod bonded_common;
use bench::{T, name_where};
use bonded_common::{boxb, lib};
use fea_core::bonded::{BondedBody, BondedResult, BondedStudy, run};
use fea_core::{Load, Support};
use geom_core::Vec3;
use material_core::{Field, Material, Process};
use volmesh_core::{BondedMesh, Brep, MeshParams, SizeField, brep_core, mesh_bonded};

fn mesh(bodies: &[&Brep], h: f64, q: Option<u32>) -> BondedMesh {
    let m = mesh_bonded(bodies, &MeshParams { h, max_elements: 60_000 }, &SizeField { per_quarter_turn: q, faces: vec![], grade: 1.6 }, T).unwrap();
    println!("{} DOF, about {} MB to solve", 3 * m.nodes, 3 * m.nodes * 3 / 1000);
    assert!(3 * m.nodes <= 12_000);
    m
}

fn study<'a>(m: &'a BondedMesh, mats: &[&'a Material]) -> BondedStudy<'a> {
    let bodies = m.bodies.iter().zip(mats).map(|(b, m)| BondedBody { mesh: &b.mesh, nodes: &b.nodes, glued: &b.glued, material: m, build: None, process: Process::Solid });
    BondedStudy::new(bodies.collect(), T)
}

fn figure(m: &Material, f: Field) -> f64 {
    m.field(f).unwrap().value()
}

#[test]
fn the_meshers_bars_in_series_are_exact() {
    let (a, b) = (boxb([0.0; 3], [10.0, 10.0, 25.0]).body, boxb([0.0, 0.0, 25.0], [10.0, 10.0, 50.0]).body);
    let m = mesh(&[&a, &b], 5.0, None);
    let (st, al) = (lib("steel-s235"), lib("al-6061-t6"));
    let mut s = study(&m, &[&st, &al]);
    s.supports.push((0, Support::Roller { face: name_where(&m.bodies[0].mesh, |x| x.z == 0.0) }));
    for i in 0..2 {
        for on in [(|x: Vec3| x.x == 0.0) as fn(Vec3) -> bool, |x| x.x == 10.0, |x| x.y == 0.0, |x| x.y == 10.0] {
            s.supports.push((i, Support::Roller { face: name_where(&m.bodies[i].mesh, on) }));
        }
    }
    s.loads = vec![(1, Load::Force { face: name_where(&m.bodies[1].mesh, |x| x.z == 50.0), total: Vec3::Z * 10_000.0 })];
    let r = run(&s).unwrap();
    let c = |x: &Material| {
        let (e, nu) = (figure(x, Field::Young), figure(x, Field::Poisson));
        e * (1.0 - nu) / ((1.0 + nu) * (1.0 - 2.0 * nu))
    };
    let end = 100.0 * (25.0 / c(&st) + 25.0 / c(&al));
    println!("end {} against {end}", r.peak_displacement.value);
    assert!((r.peak_displacement.value - end).abs() < 1e-7 * end);
    assert!(r.bodies.iter().all(|b| b.result.nodal_stress.iter().all(|q| (q[2] - 100.0).abs() < 1e-4)));
}

#[test]
fn the_meshers_bimetal_strip_bends_as_timoshenko_says() {
    let (a, b) = (boxb([0.0; 3], [24.0, 2.0, 1.0]).body, boxb([0.0, 0.0, 1.0], [24.0, 2.0, 2.0]).body);
    let m = mesh(&[&a, &b], 1.0, None);
    let (st, al) = (lib("steel-s235"), lib("al-6061-t6"));
    let mut s = study(&m, &[&st, &al]);
    s.supports = vec![
        (0, Support::Point { at: Vec3::ZERO, axes: [true, true, true] }),
        (0, Support::Point { at: Vec3::new(24.0, 0.0, 0.0), axes: [false, true, true] }),
        (0, Support::Point { at: Vec3::new(0.0, 2.0, 0.0), axes: [false, false, true] }),
    ];
    s.loads = vec![(0, Load::Temperature { delta: 100.0 })];
    let r: BondedResult = run(&s).unwrap();
    // The curvature by least squares over the middle half of the strip: w = c0 + c1 x - k x² / 2 (the mesh has no node row).
    let (mut n, mut y) = ([[0.0f64; 3]; 3], [0.0f64; 3]);
    for (x, d) in m.bodies[0].mesh.nodes.iter().zip(&r.bodies[0].result.displacement) {
        if (6.0..=18.0).contains(&x.x) && (x.z - 1.0).abs() < 1e-9 {
            let v = [1.0, x.x - 12.0, (x.x - 12.0) * (x.x - 12.0)];
            for i in 0..3 {
                y[i] += v[i] * d.z;
                (0..3).for_each(|j| n[i][j] += v[i] * v[j]);
            }
        }
    }
    let det = |m: &[[f64; 3]; 3]| m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0]) + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
    let mut c = n;
    (0..3).for_each(|i| c[i][2] = y[i]);
    let k = -2.0 * det(&c) / det(&n);
    let da = (figure(&al, Field::Expansion) - figure(&st, Field::Expansion)) * 100.0;
    let q = figure(&st, Field::Young) / figure(&al, Field::Young);
    let want = 24.0 * da / (2.0 * (12.0 + (1.0 + q) * (1.0 + 1.0 / q)));
    println!("curvature {k:.5e} against {want:.5e}: {:+.2} %; the energy error estimate {:.2} %", 100.0 * (k / want - 1.0), 100.0 * r.relative.expect("each holds the other back"));
    assert!((k / want - 1.0).abs() < 0.03);
}

#[test]
fn the_meshers_compound_cylinder_answers_lame() {
    // Solid shaft r 10 in a sleeve to 14, squeezed from outside by p: inside a solid shaft the stress is uniform, -q.
    let cyl = |r: f64, z0: f64, z1: f64| {
        let arc = geom_core::Arc2 { centre: geom_core::Vec2::new(0.0, 0.0), radius: r, start: 0.0, sweep: std::f64::consts::TAU };
        let p = sketch_core::Profile { outer: sketch_core::Loop { edges: vec![sketch_core::Edge::Arc { arc, src: sketch_core::EntityId(0) }], area: std::f64::consts::PI * r * r }, holes: vec![] };
        brep_core::extrude(&p, &volmesh_core::Frame::WORLD.moved(Vec3::new(0.0, 0.0, z0)), Vec3::Z, z1 - z0, T).unwrap()
    };
    let shaft = cyl(10.0, 0.0, 8.0);
    let sleeve = brep_core::difference(&cyl(14.0, 0.0, 8.0), &cyl(10.0, -1.0, 9.0), T).unwrap();
    let m = mesh(&[&shaft, &sleeve], 4.0, Some(4));
    let (st, al) = (lib("steel-s235"), lib("al-6061-t6"));
    let mut s = study(&m, &[&st, &al]);
    for i in 0..2 {
        for on in [(|x: Vec3| x.z == 0.0) as fn(Vec3) -> bool, |x| x.z == 8.0] {
            s.supports.push((i, Support::Roller { face: name_where(&m.bodies[i].mesh, on) }));
        }
    }
    s.supports.push((0, Support::Point { at: Vec3::new(10.0, 0.0, 0.0), axes: [false, true, false] }));
    let far = m.bodies[0].mesh.nodes.iter().copied().max_by(|a, b| a.y.total_cmp(&b.y)).unwrap();
    s.supports.push((0, Support::Point { at: far, axes: [true, false, false] }));
    let mid = m.bodies[0].mesh.nodes.iter().copied().min_by(|a, b| a.x.total_cmp(&b.x)).unwrap();
    s.supports.push((0, Support::Point { at: mid, axes: [false, true, false] }));
    let p = 30.0;
    s.loads = vec![(1, Load::Pressure { face: name_where(&m.bodies[1].mesh, |x| (x.x.hypot(x.y) - 14.0).abs() < 1e-6), p })];
    let r = run(&s).unwrap();
    let (e1, n1, e2, n2) = (figure(&st, Field::Young), figure(&st, Field::Poisson), figure(&al, Field::Young), figure(&al, Field::Poisson));
    let (c2, b2) = (100.0, 196.0);
    // u at the bond, plane strain: the shaft -q (1 + n1)(1 - 2 n1) c / E1; the sleeve A = (q c² - p b²) / (b² - c²), B = (q - p) c² b² / (b² - c²).
    let gap = |q: f64| {
        let (a, bb) = ((q * c2 - p * b2) / (b2 - c2), (q - p) * c2 * b2 / (b2 - c2));
        -q * (1.0 + n1) * (1.0 - 2.0 * n1) * 10.0 / e1 - (1.0 + n2) / e2 * ((1.0 - 2.0 * n2) * a * 10.0 + bb / 10.0)
    };
    let q = gap(0.0) / (gap(0.0) - gap(1.0));
    let g: Vec<f64> = r.bodies[0].result.gauss.iter().filter(|(_, g)| g.point.x.hypot(g.point.y) < 7.0).flat_map(|(_, g)| [g.stress[0], g.stress[1]]).collect();
    let mean = g.iter().sum::<f64>() / g.len() as f64;
    let worst = g.iter().map(|x| (x + q).abs()).fold(0.0, f64::max);
    println!("the shaft inside r 7: {mean:.3} MPa against {:.3}, worst {worst:.3}", -q);
    assert!((mean + q).abs() < 0.01 * q && worst < 0.05 * q);
}
