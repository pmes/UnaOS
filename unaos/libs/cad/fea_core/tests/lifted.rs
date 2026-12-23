// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VOLMESH-PLATE-Q2 (LEDGER SR1567): the meshes whose untangled vertices are lifted to the 9-degree band, solved: the
//! plate 40 x 30 x 10 minus r 5 and the r 5 pocket at 2 elements per quarter turn, the bar 10 x 10 x 30 minus r 2 at 4,
//! the L 80 mm long filleted r 1 inside. Each answer stands against the one the mesh gave before the lift and must move
//! by less than the mesh's own error reading (the patch gap at the peak). Without the lift's Jacobian floor the L 80's peak
//! went to 68.50 MPa (from 47.27; its gap 15.6 %): this test is what saw it. The shafts and the enclosure are the
//! documents' own studies: doc_core tests/lifted.rs.

mod bench;

use bench::{T, name_where};
use fea_core::{Load, Study, Support, run};
use geom_core::{Arc2, Vec2, Vec3};
use sketch_core::{Edge, EntityId, Loop, Profile};
use std::f64::consts::{PI, TAU};
use volmesh_core::brep_core::{self, Brep};
use volmesh_core::{Frame, GeneralOptions, MeshParams, SizeField, mesh_general_watched};

fn poly(p: &[(f64, f64)]) -> Profile {
    let n = p.len();
    let edges = (0..n).map(|i| Edge::Line { from: Vec2::new(p[i].0, p[i].1), to: Vec2::new(p[(i + 1) % n].0, p[(i + 1) % n].1), src: EntityId(i as u32) }).collect();
    let area = (0..n).map(|i| 0.5 * (p[i].0 * p[(i + 1) % n].1 - p[(i + 1) % n].0 * p[i].1)).sum();
    Profile { outer: Loop { edges, area }, holes: vec![] }
}

fn up(p: &Profile, z0: f64, z1: f64) -> Brep {
    brep_core::extrude(p, &Frame::WORLD.moved(Vec3::new(0.0, 0.0, z0)), Vec3::Z, z1 - z0, T).unwrap()
}

fn cyl(x: f64, y: f64, r: f64, z0: f64, z1: f64) -> Brep {
    let arc = Arc2 { centre: Vec2::new(x, y), radius: r, start: 0.0, sweep: TAU };
    up(&Profile { outer: Loop { edges: vec![Edge::Arc { arc, src: EntityId(0) }], area: PI * r * r }, holes: vec![] }, z0, z1)
}

fn l_fillet() -> Brep {
    let b = up(&poly(&[(0.0, 0.0), (40.0, 0.0), (40.0, 2.0), (2.0, 2.0), (2.0, 20.0), (0.0, 20.0)]), 0.0, 80.0);
    let e = b.edges.iter().find(|e| e.name.role == brep_core::Role::Sweep && (b.vertices[e.v[0] as usize].p - Vec3::new(2.0, 2.0, 0.0)).mag() < 1e-9).unwrap().id;
    brep_core::fillet(&b, &[e], 1.0, T).unwrap()
}

/// (name, body, h, per quarter turn, grade, the held plane, the pulled plane, force, before: T10, energy, peak).
type Case = (&'static str, Brep, f64, u32, f64, fn(Vec3) -> bool, fn(Vec3) -> bool, Vec3, (usize, f64, f64));

fn cases() -> Vec<Case> {
    let block = |x: f64, y: f64, z: f64| up(&poly(&[(0.0, 0.0), (x, 0.0), (x, y), (0.0, y)]), 0.0, z);
    vec![
        ("plate minus r 5, q 2", brep_core::difference(&block(40.0, 30.0, 10.0), &cyl(20.0, 15.0, 5.0, -1.0, 11.0), T).unwrap(), 5.0, 2, 1.3, |x| x.x == 0.0, |x| x.x == 40.0, Vec3::new(30_000.0, 0.0, 0.0), BEFORE[0]),
        ("round pocket r 5, q 2", brep_core::difference(&block(40.0, 30.0, 10.0), &cyl(20.0, 15.0, 5.0, 4.0, 12.0), T).unwrap(), 5.0, 2, 1.3, |x| x.x == 0.0, |x| x.x == 40.0, Vec3::new(30_000.0, 0.0, 0.0), BEFORE[1]),
        ("bar minus r 2, q 4", brep_core::difference(&block(10.0, 10.0, 30.0), &cyl(5.0, 5.0, 2.0, -5.0, 35.0), T).unwrap(), 5.0, 4, 1.3, |x| x.z == 0.0, |x| x.z == 30.0, Vec3::new(1000.0, 0.0, 0.0), BEFORE[2]),
        ("L 80, q 2", l_fillet(), 4.0, 2, 1.6, |x| x.x == 40.0, |x| x.y == 20.0, Vec3::new(-100.0, 0.0, 0.0), BEFORE[3]),
    ]
}

/// Measured before the lift (de3e3961e, release): T10, energy N mm, peak nodal von Mises MPa.
const BEFORE: [(usize, f64, f64); 4] =
    [(2_894, 347.470007, 337.8657), (4_097, 312.727825, 303.4250), (50_923, 28.711064, 268.7197), (29_528, 6.533087, 47.2724)];

/// The most a peak or an energy moved, relative (measured 5.6e-4, the enclosure's peak), far inside every gap.
const PIN_MOVE: f64 = 1e-3;

#[test]
#[ignore = "release: four meshes solved, the largest 50,923 T10"]
fn a_lifted_mesh_gives_the_answer_it_gave() {
    for c in cases() {
        let (name, before) = (c.0, c.8);
        // The lift alone, then MEND (SR1618, SR1619) against it.
        let old = solved(&c, false);
        assert_eq!(old.0, before.0, "{name}");
        moved(name, (before.1, before.2), &old, PIN_MOVE);
        moved(&format!("{name}, mended"), (old.1, old.2), &solved(&c, true), PIN_MOVE);
    }
}

/// (T10, energy, peak, patch gap, least dihedral, least scaled Jacobian, where the peak is).
type Answer = (usize, f64, f64, f64, f64, f64, Vec3);

fn solved(c: &Case, mend: bool) -> Answer {
    solved_by(c, GeneralOptions { mend, ..GeneralOptions::default() })
}

fn solved_by((name, b, h, q, grade, held, pulled, force, _): &Case, opts: GeneralOptions) -> Answer {
    let field = SizeField { per_quarter_turn: Some(*q), faces: vec![], grade: *grade };
    let g = mesh_general_watched(b, &MeshParams { h: *h, max_elements: 2_000_000 }, &field, opts, T, &mut |_| true).unwrap_or_else(|e| panic!("{name}: {e}"));
    let m = &g.mesh;
    let lib = material_core::Library::builtin();
    let mut s = Study::new(m, lib.get("steel-s235").unwrap(), T);
    s.supports = vec![Support::Fixed { face: name_where(m, held) }];
    s.loads = vec![Load::Force { face: name_where(m, pulled), total: *force }];
    let r = run(&s).unwrap();
    let least = (0..m.tets.len()).map(|e| volmesh_core::t10_scaled_jacobian(&m.element(e))).fold(f64::INFINITY, f64::min);
    (m.tets.len(), r.energy, r.worst.von_mises, fea_core::peak::patch_gap(&s, &r), g.stats.min_dihedral_deg, least, r.worst.point)
}

/// The answer moved from `was` (energy, peak) by less than `most` and than the mesh's own patch gap.
fn moved(name: &str, was: (f64, f64), a: &Answer, most: f64) {
    let (de, dp) = (a.1 / was.0 - 1.0, a.2 / was.1 - 1.0);
    println!(
        "{name}: {} T10, least dihedral {:.2}, least scaled Jacobian {:.4}; energy {:.6} N mm ({de:+.1e}), peak {:.4} -> {:.4} MPa ({dp:+.1e}), patch gap {:.3} %",
        a.0, a.4, a.5, a.1, was.1, a.2, 100.0 * a.3
    );
    assert!(dp.abs() < most.min(a.3) && de.abs() < most.min(a.3), "{name}: the answer moved past the mesh's own gap: {de} {dp} against {}", a.3);
}

/// MEND (LEDGER SR1618, SR1619): the other pinned meshes it moves, solved with it and without it: the plate at 4 a quarter turn
/// and five sphere bodies (volmesh_core tests/sphere.rs). A peak may move by the patch gap the
/// mesh before it stated, no more, and no gap grows.
#[test]
#[ignore = "release: six meshes solved twice"]
fn a_mended_mesh_gives_the_answer_it_gave() {
    let block = up(&poly(&[(0.0, 0.0), (40.0, 0.0), (40.0, 30.0), (0.0, 30.0)]), 0.0, 10.0);
    let plate = brep_core::difference(&block, &cyl(20.0, 15.0, 5.0, -1.0, 11.0), T).unwrap();
    let q = std::f64::consts::FRAC_PI_2;
    let hole = turned(&[(0.0, 0.0, None), (12.0, 0.0, None), (12.0, 20.0, None), (5.0, 20.0, None), (5.0, 10.0, Some((0.0, 10.0, 5.0, 0.0, -q))), (0.0, 5.0, None)], TAU);
    let octant = turned(&[(10.0, 0.0, None), (20.0, 0.0, Some((0.0, 0.0, 20.0, 0.0, q))), (0.0, 20.0, None), (0.0, 10.0, Some((0.0, 0.0, 10.0, q, -q)))], q);
    let knob = |r: f64| {
        let c = -(100.0 - r * r).sqrt();
        let a = (c / 10.0).asin();
        turned(&[(0.0, c - 15.0, None), (r, c - 15.0, None), (r, c, Some((0.0, 0.0, 10.0, a, q - a))), (0.0, 10.0, None)], TAU)
    };
    let none = (0, 0.0, 0.0);
    let cases: Vec<Case> = vec![
        ("plate minus r 5, q 4", plate, 5.0, 4, 1.3, |x| x.x == 0.0, |x| x.x == 40.0, Vec3::new(30_000.0, 0.0, 0.0), none),
        ("round-bottomed hole", hole, 3.0, 4, 1.6, |x| x.z.abs() < 1e-9, |x| (x.z - 20.0).abs() < 1e-9, Vec3::new(0.0, 0.0, 10_000.0), none),
        ("octant h 3", octant.clone(), 3.0, 4, 1.6, |x| x.z.abs() < 1e-9, |x| (x.mag() - 20.0).abs() < 1e-9, Vec3::new(0.0, 0.0, -10_000.0), none),
        ("octant h 4", octant, 4.0, 4, 1.6, |x| x.z.abs() < 1e-9, |x| (x.mag() - 20.0).abs() < 1e-9, Vec3::new(0.0, 0.0, -10_000.0), none),
        ("ball on a rod r 3", knob(3.0), 3.0, 2, 1.6, |x| x.z < -24.0, |x| (x.mag() - 10.0).abs() < 1e-9, Vec3::new(0.0, 0.0, 1000.0), none),
        ("ball on a rod r 1", knob(1.0), 3.0, 2, 1.6, |x| x.z < -24.0, |x| (x.mag() - 10.0).abs() < 1e-9, Vec3::new(0.0, 0.0, 100.0), none),
    ];
    for c in &cases {
        let (old, new) = (solved(c, false), solved(c, true));
        println!(
            "{}: T10 {} -> {}, least dihedral {:.2} -> {:.2}, least scaled Jacobian {:.4} -> {:.4}; energy {:.6} -> {:.6} N mm, peak {:.4} -> {:.4} MPa, patch gap {:.2} -> {:.2} %, peak at z {:.3} -> {:.3}",
            c.0, old.0, new.0, old.4, new.4, old.5, new.5, old.1, new.1, old.2, new.2, 100.0 * old.3, 100.0 * new.3, old.6.z, new.6.z
        );
        assert!((new.2 / old.2 - 1.0).abs() < old.3 && (new.1 / old.1 - 1.0).abs() < 1e-3 && new.3 <= old.3 * 1.01, "{}", c.0);
    }
    // The thin rod's folded flaps held a false peak: 59.8 MPa halfway down the rod (z under -20), its own patch gap 50 %. Two cures, each
    // enough alone: mending, and FEA-ROUND-FACE-STRESS (SR1657), which reads no stress where an element's map vanishes. Without mending the peak
    // is 41.873 MPa at the neck too now, a sharp inside corner, where the mesh at 4 a quarter turn puts it.
    let mut fine = cases.into_iter().last().unwrap();
    let (unmended, neck) = (solved(&fine, false).6.z, solved(&fine, true).6.z);
    fine.3 = 4;
    let finer = solved(&fine, true).6.z;
    println!("ball on a rod r 1: the peak at z {unmended:.3}, mended {neck:.3}, at 4 a quarter turn {finer:.3}");
    assert!((unmended - neck).abs() < 0.5 && (neck - finer).abs() < 0.5);
}

/// SEAM-FLAP (LEDGER SR1672): the r 5 boss, 10 long on its plate, at 2 a quarter turn, pushed sideways with 500 N at its top.
/// The folded flap on its seam (0.0085) held the highest stress, 124.37 MPa halfway up, where a cantilever has half its root's. Two
/// cures, each enough alone: a point under it (0.229), and FEA-ROUND-FACE-STRESS (SR1657), which does not read a stress where an
/// element's map vanishes. Old -> new where they met: the mesh without the point, 124.37 -> 48.33 MPa. With both, and with either,
/// the peak is beside the root, 48.33 MPa (M / W there 50.93), and the point moves the energy by 3e-6.
#[test]
fn the_boss_s_peak_is_at_its_root() {
    let block = up(&poly(&[(0.0, 0.0), (40.0, 0.0), (40.0, 30.0), (0.0, 30.0)]), 0.0, 10.0);
    let body = brep_core::union(&block, &cyl(20.0, 15.0, 5.0, 5.0, 20.0), T).unwrap();
    let c: Case = ("boss", body, 5.0, 2, 1.3, |x| x.z == 0.0, |x| x.z == 20.0, Vec3::new(500.0, 0.0, 0.0), (0, 0.0, 0.0));
    let [flap, point] = [false, true].map(|points| {
        let a = solved_by(&c, GeneralOptions { points, ..GeneralOptions::default() });
        println!("points {points}: {} T10, energy {:.6}, peak {:.4} at z {:.3}, patch gap {:.2} %, least J {:.4}", a.0, a.1, a.2, a.6.z, 100.0 * a.3, a.5);
        a
    });
    let root = 500.0 * 10.0 / (PI * 125.0 / 4.0);
    assert!(flap.5 < 0.01 && point.5 > 0.2, "the flap is there without the point and not with it: {flap:?} {point:?}");
    for a in [&flap, &point] {
        assert!(a.6.z < 12.0 && (a.2 / root - 1.0).abs() < a.3 && a.3 < 0.2, "{a:?}");
    }
    assert!((point.1 / flap.1 - 1.0).abs() < 1e-5);
}

/// A profile (rho, z), each vertex with the arc (centre rho, centre z, r, start, sweep) that leaves it, turned about z.
fn turned(p: &[(f64, f64, Option<(f64, f64, f64, f64, f64)>)], angle: f64) -> Brep {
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
