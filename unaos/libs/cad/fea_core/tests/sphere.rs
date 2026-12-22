// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VOLMESH-SPHERE (LEDGER SR1566): stress on sphere faces against closed forms.
//! 1. LAME'S THICK SPHERE, ri 10, ro 20, a pressure p 100 MPa inside, one octant held by its three planes of symmetry:
//!    sigma_r = -p ri^3 (ro^3 / r^3 - 1) / (ro^3 - ri^3), sigma_t = p ri^3 (ro^3 / (2 r^3) + 1) / (ro^3 - ri^3), so at ri
//!    -100 and 71.4286 MPa, at ro 0 and 21.4286. Read as the mean over each sphere face's nodes, beside the mesh's own
//!    statement about its peak (fea_core::peak_trust).
//! 2. A BALL-ENDED PIN heated freely: u = alpha dT (p - A), no stress (curved_exact.rs's form); and pressed: a pressure on
//!    its ball end pushes along the axis with p pi r^2 whatever its shape, so mid-shaft carries -p.

mod bench;

use bench::{T, iso_fixture, name_where, s235};
use fea_core::{Companion, Level, Load, Study, Support, Unchecked, peak_trust, run};
use geom_core::{Arc2, Vec2, Vec3};
use material_core::Field;
use sketch_core::{Edge, EntityId, Loop, Profile};
use std::f64::consts::{FRAC_PI_2, TAU};
use volmesh_core::brep_core;
use volmesh_core::{Frame, GeneralMesh, MeshParams, SizeField, mesh_general};

type V = (f64, f64, Option<(f64, f64, f64, f64, f64)>);

fn turned(p: &[V], angle: f64) -> brep_core::Brep {
    let n = p.len();
    let (mut area, mut edges) = (0.0, Vec::new());
    for i in 0..n {
        let ((x0, y0, a), (x1, y1, _)) = (p[i], p[(i + 1) % n]);
        area += 0.5 * (x0 * y1 - x1 * y0);
        edges.push(match a {
            None => Edge::Line { from: Vec2::new(x0, y0), to: Vec2::new(x1, y1), src: EntityId(i as u32) },
            Some((cx, cy, radius, start, sweep)) => {
                area += 0.5 * radius * radius * (sweep - sweep.sin());
                Edge::Arc { arc: Arc2 { centre: Vec2::new(cx, cy), radius, start, sweep }, src: EntityId(i as u32) }
            }
        });
    }
    let xz = Frame::new(Vec3::ZERO, -Vec3::Y, Vec3::X).unwrap();
    brep_core::revolve(&Profile { outer: Loop { edges, area }, holes: vec![] }, &xz, Vec2::ZERO, Vec2::new(0.0, 1.0), angle, T).unwrap()
}

fn mesh(b: &brep_core::Brep, h: f64, q: u32) -> GeneralMesh {
    mesh_general(b, &MeshParams { h, max_elements: 400_000 }, &SizeField { per_quarter_turn: Some(q), faces: vec![], grade: 1.6 }, T).unwrap()
}

const RI: f64 = 10.0;
const RO: f64 = 20.0;
const P: f64 = 100.0;

/// The stress along unit `n` at a node (Voigt xx, yy, zz, yz, xz, xy as fea_core orders it, read from its own shear order).
fn along(s: &[f64; 6], n: Vec3) -> f64 {
    s[0] * n.x * n.x + s[1] * n.y * n.y + s[2] * n.z * n.z + 2.0 * (s[3] * n.y * n.z + s[4] * n.x * n.z + s[5] * n.x * n.y)
}

/// (radial at ri, hoop at ri, radial at ro, hoop at ro), the means over each sphere's nodes, and the least dihedral.
fn octant(h: f64, q: u32) -> [f64; 4] {
    let q90 = FRAC_PI_2;
    let b = turned(&[(RI, 0.0, None), (RO, 0.0, Some((0.0, 0.0, RO, 0.0, q90))), (0.0, RO, None), (0.0, RI, Some((0.0, 0.0, RI, q90, -q90)))], q90);
    let g = mesh(&b, h, q);
    let m = &g.mesh;
    let mat = iso_fixture();
    let mut s = Study::new(m, &mat, T);
    let flat = 1e-9;
    s.supports = vec![
        Support::Roller { face: name_where(m, |x| x.x.abs() < flat) },
        Support::Roller { face: name_where(m, |x| x.y.abs() < flat) },
        Support::Roller { face: name_where(m, |x| x.z.abs() < flat) },
    ];
    s.loads = vec![Load::Pressure { face: name_where(m, |x| (x.mag() - RI).abs() < flat), p: P }];
    let r = run(&s).unwrap();
    let at = |radius: f64| -> (f64, f64) {
        let ids: Vec<usize> = (0..m.nodes.len()).filter(|&i| (m.nodes[i].mag() - radius).abs() < flat).collect();
        let (mut sr, mut st) = (0.0, 0.0);
        for &i in &ids {
            let (n, v) = (m.nodes[i] / m.nodes[i].mag(), &r.nodal_stress[i]);
            let radial = along(v, n);
            sr += radial;
            // The hoop stress: half of what the trace leaves (both tangents carry the same).
            st += 0.5 * (v[0] + v[1] + v[2] - radial);
        }
        (sr / ids.len() as f64, st / ids.len() as f64)
    };
    let ((ri, ti), (ro, to)) = (at(RI), at(RO));
    println!(
        "octant h {h} q {q}: {} T10, {} DOF, least dihedral {:.2}; at ri radial {ri:.3} hoop {ti:.3}, at ro radial {ro:.3} hoop {to:.3} MPa",
        m.tets.len(), 3 * m.nodes.len(), g.stats.min_dihedral_deg
    );
    for w in peak_trust(Level { study: &s, result: &r }, Companion::Unchecked(Unchecked::Off)).sentences() {
        println!("  {w}");
    }
    [ri, ti, ro, to]
}

const EXACT: [f64; 4] = [-100.0, 500.0 / 7.0, 0.0, 150.0 / 7.0];

fn off(got: [f64; 4]) -> [f64; 4] {
    // Every gap over the pressure (the exact radial stress at ro is 0).
    core::array::from_fn(|i| (got[i] - EXACT[i]) / P)
}

/// Dev size, under 10k DOF.
#[test]
fn lames_thick_sphere() {
    let e = off(octant(4.0, 4));
    println!("  gaps over p: {e:.4?}");
    assert!(e.iter().all(|x| x.abs() < PIN_LAME), "{e:?}");
}
const PIN_LAME: f64 = 0.03;

#[test]
#[ignore = "release: the octant at three sizes, the largest 673,860 DOF (about 2 GB by the 295k-DOF figure)"]
fn lames_thick_sphere_converges() {
    let e: Vec<[f64; 4]> = [(4.0, 4), (2.0, 8), (1.0, 16)].iter().map(|&(h, q)| off(octant(h, q))).collect();
    let worst: Vec<f64> = e.iter().map(|x| x.iter().fold(0.0f64, |a, b| a.max(b.abs()))).collect();
    println!("worst gap over p: {worst:.5?}");
    assert!(worst[2] < worst[1] && worst[1] < worst[0] && worst[2] < PIN_LAME_FINE, "{worst:?}");
}
const PIN_LAME_FINE: f64 = 0.003;

/// The pin r 5, 20 long, its ball end's pole at z 25.
fn pin() -> GeneralMesh {
    mesh(&turned(&[(0.0, 0.0, None), (5.0, 0.0, None), (5.0, 20.0, Some((0.0, 20.0, 5.0, 0.0, FRAC_PI_2))), (0.0, 25.0, None)], TAU), 4.0, 2)
}

#[test]
fn a_heated_free_ball_ended_pin_expands_without_stress() {
    let g = pin();
    let m = &g.mesh;
    let mat = s235();
    let k = mat.field(Field::Expansion).unwrap().value() * 100.0;
    let pick = |d: Vec3| *m.nodes.iter().max_by(|a, b| a.dot(d).total_cmp(&b.dot(d))).unwrap();
    let (a, b, c) = (pick(Vec3::Z), pick(-Vec3::Z + Vec3::X), pick(Vec3::Y - Vec3::Z));
    let mut s = Study::new(m, &mat, T);
    // 3-2-1: the pole held; one base node moved across the axis, another across, each by the free field's own value.
    s.supports = vec![
        Support::Point { at: a, axes: [true, true, true] },
        Support::PointMoved { at: b, axes: [true, true, false], by: Vec3::new((b.x - a.x) * k, (b.y - a.y) * k, 0.0) },
        Support::PointMoved { at: c, axes: [true, false, false], by: Vec3::new((c.x - a.x) * k, 0.0, 0.0) },
    ];
    s.loads = vec![Load::Temperature { delta: 100.0 }];
    let r = run(&s).unwrap();
    let scale = k * 25.0;
    let worst = m.nodes.iter().zip(&r.displacement).map(|(p, u)| (*u - (*p - a) * k).mag()).fold(0.0, f64::max);
    let peak = r.nodal_von_mises.iter().copied().fold(0.0, f64::max);
    println!("ball-ended pin: {} T10, {} DOF, least dihedral {:.2}; worst |u - alpha dT (p - A)| {worst:.2e} mm against {scale:.3e}; peak von Mises {peak:.2e} MPa", m.tets.len(), 3 * m.nodes.len(), g.stats.min_dihedral_deg);
    assert!(worst < 1e-7 * scale && peak < 1e-5 * mat.field(Field::Young).unwrap().value() * k, "{worst:e} {peak:e}");
}

#[test]
fn a_pressed_ball_end_puts_its_shaft_at_minus_p() {
    let g = pin();
    let m = &g.mesh;
    let mat = iso_fixture();
    let mut s = Study::new(m, &mat, T);
    s.supports = vec![Support::Fixed { face: name_where(m, |x| x.z == 0.0) }];
    let ball = name_where(m, |x| x.z >= 20.0 - 1e-9 && ((x - Vec3::new(0.0, 0.0, 20.0)).mag() - 5.0).abs() < 1e-9);
    s.loads = vec![Load::Pressure { face: ball, p: P }];
    let r = run(&s).unwrap();
    // The reaction along the axis is p pi r^2 (the T10 sphere's own projected area); mid-shaft, away from both ends.
    let mid: Vec<usize> = (0..m.nodes.len()).filter(|&i| (m.nodes[i].z - 10.0).abs() < 2.5).collect();
    let szz = mid.iter().map(|&i| r.nodal_stress[i][2]).sum::<f64>() / mid.len() as f64;
    println!("pressed pin: {} DOF; mean sigma_zz over {} mid-shaft nodes {szz:.3} MPa against {:.1}", 3 * m.nodes.len(), mid.len(), -P);
    assert!((szz / -P - 1.0).abs() < PIN_SHAFT, "{szz}");
    // SR1657: the highest stress is one the elements hold. Old: 692.5 MPa, read on the shaft at a mid node where an element's
    // map all but vanishes (det J 0.0112 of its mean).
    println!("highest: {:.3} MPa at a node, {:.3} at a Gauss point", r.worst.von_mises, r.peak_gauss.1);
    assert!(r.worst.von_mises < 1.25 * r.peak_gauss.1, "{}", r.worst.von_mises);
}
const PIN_SHAFT: f64 = 0.02;
