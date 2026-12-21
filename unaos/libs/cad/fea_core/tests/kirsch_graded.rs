// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGVOLGRADED (LEDGER SR1336): the proof the size field was for. SR1333's plate with a hole (kirsch.rs) missed its
//! 3 % target at 4 element edges per quarter circle, the finest one uniform h the suite could afford; here volmesh_core's
//! graded mesh puts 4, 8 and 16 element edges on the quarter circle under one coarse far field.
//!
//! Set-up (kirsch.rs, unchanged): the quarter plate 100 x 100 with a quarter hole r 10 (W 200, d 20, d / W = 0.1),
//! thickness 2, E 200 GPa, nu 0.3; rollers on x = 0, y = 0 and the mid-plane z = 0; a total force sigma x 100 x 2
//! along +x on x = 100 (sigma = 100 MPa); y = 100 free. Kt = the mean sigma_xx over the nodes at (0, 10) / sigma.
//! References: Kirsch (1898) Kt = 3 (infinite plate); Heywood's finite-width fit Kt_net = 2 + (1 - d/W)^3, gross
//! 3.0322 at d/W 0.1 (R. B. Heywood, Designing by Photoelasticity, 1952, to Howland's series, Phil. Trans. R. Soc. A
//! 229 (1930) 49-86; as given in Pilkey & Pilkey, Peterson's Stress Concentration Factors, 3rd ed. 2008, ch. 4).
//! Beside each level: SR1333's uniform rows (docs/dev/evidence/wave36-seat/vugfeastatic/results.md, cost table and
//! (c)): h 7.86 (2 per quarter circle) 12,366 DOF, 141.8 MB, 6,219 ms PCG, -13.368 %; h 5.24 (3) 27,441 DOF, 320.6 MB,
//! 17,714 ms, -6.499 %; h 3.93 (4) 49,167 DOF, 578.6 MB, 37,244 ms, -3.571 %; its envelope at 3.93 227 MB / 394 s.
//!
//! Also the Lamé quarter annulus (lame.rs's set-up: r_i 10, r_o 20, length 10, p 100 MPa on the bore, open ends)
//! graded toward the bore: per_quarter_turn 8 and the bore face sized at a quarter turn / 16, against Lamé
//! (Timoshenko & Goodier, Theory of Elasticity, 3rd ed. §33) and beside lame.rs's uniform h 2.5 row (-0.4374 % hoop at
//! r_i, 9,801 DOF, 140.6 MB, 17,564 ms envelope).

mod bench;

use std::f64::consts::FRAC_PI_2;
use std::time::Instant;

use bench::{T, both_roads, face_nodes, iso_fixture, mean, name_where, quarter_annulus, quarter_plate, timed};
use fea_core::{Load, Order, Road, Study, StudyResult, Support, VolMesh};
use geom_core::Vec3;
use sketch_core::Profile;
use volmesh_core::{FaceSize, MeshParams, OpKind, Refusal, SizeField, Sweep, mesh_sweep_sized};

const SIGMA: f64 = 100.0;

fn graded(p: &Profile, length: f64, h_far: f64, n: u32, faces: Vec<FaceSize>) -> Result<VolMesh, Refusal> {
    let sw = Sweep::Extrude { profile: p, frame: volmesh_core::Frame::WORLD, dir: Vec3::Z, length };
    let f = SizeField { per_quarter_turn: Some(n), faces, grade: volmesh_core::DEFAULT_GRADE };
    mesh_sweep_sized(&sw, &MeshParams { h: h_far, max_elements: 10_000_000 }, &f, T).map(|m| m.mesh)
}

fn plate_study<'a>(m: &'a VolMesh, mat: &'a material_core::Material) -> Study<'a> {
    let mut s = Study::new(m, mat, T);
    s.supports = vec![
        Support::Roller { face: name_where(m, |x| x.x.abs() <= 1e-9) },
        Support::Roller { face: name_where(m, |x| x.y.abs() <= 1e-9) },
        Support::Roller { face: name_where(m, |x| x.z.abs() <= 1e-9) },
    ];
    s.loads = vec![Load::Force { face: name_where(m, |x| (x.x - 100.0).abs() <= 1e-9), total: Vec3::new(SIGMA * 100.0 * 2.0, 0.0, 0.0) }];
    s
}

/// SR1333's uniform rows: (h, edges per quarter circle, DOF, bytes, ms, Kt / Heywood - 1).
const UNIFORM: [(f64, u32, usize, f64, f64, f64); 3] =
    [(7.86, 2, 12366, 141.8e6, 6219.0, -0.13368), (5.24, 3, 27441, 320.6e6, 17714.0, -0.06499), (3.93, 4, 49167, 578.6e6, 37244.0, -0.03571)];

struct Level {
    kt: f64,
    dofs: usize,
    bytes: usize,
    ms: f64,
}

fn kt_of(m: &VolMesh, r: &StudyResult) -> f64 {
    let edge: Vec<usize> = (0..r.displacement.len()).filter(|&k| m.nodes[k].x.abs() <= 1e-9 && (m.nodes[k].y - 10.0).abs() <= 1e-9).collect();
    assert!(!edge.is_empty());
    mean(&edge, |k| r.nodal_stress[k][0]) / SIGMA
}

fn level(label: &str, m: &VolMesh, mat: &material_core::Material, cross: bool) -> Level {
    let hole = name_where(m, |x| ((x.x * x.x + x.y * x.y).sqrt() - 10.0).abs() <= 1e-9);
    let on_circle = face_nodes(m, &hole, Order::T10)
        .iter()
        .map(|&k| ((m.nodes[k].x.powi(2) + m.nodes[k].y.powi(2)).sqrt() - 10.0).abs())
        .fold(0.0f64, f64::max);
    println!("  {label}: hole-face nodes (corners and mid-edge) largest |r - 10| = {:.2e} mm", on_circle);
    assert!(on_circle <= 1e-12, "the mid-edge nodes lie on the true circle");
    let s = plate_study(m, mat);
    let t = Instant::now();
    let r = if cross {
        let (re, _, x) = both_roads(label, &s);
        assert!(x <= PIN_ROADS, "roads {}", x);
        re
    } else {
        let mut sp = s.clone();
        sp.road = Road::Pcg;
        timed(&format!("{label} (pcg)"), &sp).0
    };
    let ms = t.elapsed().as_secs_f64() * 1e3;
    let w = r.worst.point;
    println!("  {label}: worst point ({:.3}, {:.3}, {:.3}) von Mises {:.2} MPa, on_support {}", w.x, w.y, w.z, r.worst.von_mises, r.worst.on_support);
    // The peak lies ON the hole at every level (measured at n 4: (1.951, 9.808), one node off the axis), at the edge
    // (0, 10) on the axis normal to the load from n 8.
    assert!(((w.x * w.x + w.y * w.y).sqrt() - 10.0).abs() <= 1e-9 && !r.worst.on_support, "the peak on the hole");
    Level { kt: kt_of(m, &r), dofs: r.cost.dofs, bytes: r.cost.bytes, ms }
}

#[test]
fn graded_hole_in_a_plate_meets_heywood() {
    let wall = Instant::now();
    let dw: f64 = 0.1;
    let heywood = (2.0 + (1.0 - dw).powi(3)) / (1.0 - dw);
    let mat = iso_fixture();
    let p = quarter_plate();
    let h_far = 10.0;
    // MEASURE condition 2: the far field used, and the largest the Aspect bound admits at 16 per quarter circle.
    let mut largest = 0.0;
    for h in [10.0, 12.5, 15.0, 20.0, 25.0, 30.0, 40.0] {
        match graded(&p, 2.0, h, 16, vec![]) {
            Ok(_) => largest = h,
            Err(e) => {
                println!("  far field {h} at 16 per quarter circle: {e}");
                break;
            }
        }
    }
    println!("plate with a hole, graded: far field used {h_far}; the largest the Aspect bound admitted at 16 per quarter circle (of 10, 12.5, 15, 20, 25, 30, 40): {largest}");
    assert!(largest >= h_far);
    println!("Kirsch 3, Heywood gross {:.4}", heywood);
    println!("| h far | edges per quarter circle | nodes | elements | DOF | bytes | road | iterations | residual | balance force / moment | ms | Kt | Kt / Heywood - 1 | Kt / 3 - 1 |");
    let mut out = Vec::new();
    for (k, n) in [4u32, 8, 16].into_iter().enumerate() {
        let m = graded(&p, 2.0, h_far, n, vec![]).unwrap();
        // Element edges on the quarter circle: the hole's corner nodes on z = 0, less one.
        let edges = (0..m.corners as usize)
            .filter(|&i| m.nodes[i].z == 0.0 && ((m.nodes[i].x.powi(2) + m.nodes[i].y.powi(2)).sqrt() - 10.0).abs() <= 1e-9)
            .count()
            - 1;
        let lv = level(&format!("graded n {n}"), &m, &mat, k == 0);
        // The full cost row from a second, PCG run's cost (the same study; `timed` printed it above).
        let mut s = plate_study(&m, &mat);
        s.road = Road::Pcg;
        let t = Instant::now();
        let r = fea_core::run(&s).unwrap();
        let ms = t.elapsed().as_secs_f64() * 1e3;
        let c = r.cost;
        println!(
            "| {h_far} | {edges} | {} | {} | {} | {} | {:?} | {} | {:.2e} | {:.1e} / {:.1e} | {:.0} | {:.4} | {:+.3} % | {:+.3} % |",
            c.nodes, c.elements, c.dofs, c.bytes, c.road, c.iterations, c.residual, r.balance.force_rel, r.balance.moment_rel, ms, lv.kt,
            100.0 * (lv.kt / heywood - 1.0), 100.0 * (lv.kt / 3.0 - 1.0)
        );
        assert!(edges >= n as usize);
        if n >= 8 {
            let w = r.worst.point;
            assert!(w.x.abs() <= 1e-9 && (w.y - 10.0).abs() <= 1e-9, "worst at (0, 10)");
        }
        out.push(lv);
    }
    // MEASURE condition 3: DOF, bytes and time against SR1333's uniform row of comparable (or worse) error.
    for (lv, n) in out.iter().zip([4, 8, 16]) {
        let err = lv.kt / heywood - 1.0;
        let u = UNIFORM.iter().min_by(|a, b| (a.5 - err).abs().total_cmp(&(b.5 - err).abs())).unwrap();
        println!(
            "  graded n {n}: {:+.3} % with {} DOF, {:.1} MB, {:.0} ms; uniform h {} ({} per quarter circle): {:+.3} % with {} DOF, {:.1} MB, {:.0} ms; DOF ratio {:.3}, bytes ratio {:.3}",
            100.0 * err, lv.dofs, lv.bytes as f64 / 1e6, lv.ms, u.0, u.1, 100.0 * u.5, u.2, u.3 / 1e6, u.4, lv.dofs as f64 / u.2 as f64, lv.bytes as f64 / u.3
        );
    }
    let e16 = out[2].kt / heywood - 1.0;
    if e16.abs() <= 0.03 {
        println!("TARGET 3 % of Heywood with 16 per quarter circle: MET ({:+.3} %)", 100.0 * e16);
    } else {
        println!("TARGET 3 % of Heywood with 16 per quarter circle: MISS ({:+.3} %)", 100.0 * e16);
    }
    // Where the remaining error lives was measured once (results.md, kirsch-graded-first.txt): n 16 under a far field
    // of 5 gave Kt 3.0814 (+1.621 %, 33,498 DOF) and n 32 under 10 gave 3.0867 (+1.798 %, 29,490 DOF): Kt has
    // converged near 3.08 to 3.09, so the +1.6 to 1.8 % against Heywood is the model (the finite 200 mm plate, 3D),
    // not the mesh; kept out of the suite for its time (71 s).
    for (k, lv) in out.iter().enumerate() {
        assert!((lv.kt - PIN_KT[k]).abs() <= 1e-4, "Kt {} vs pinned {}", lv.kt, PIN_KT[k]);
    }
    assert!(e16.abs() <= 0.03, "the 3 % target at 16 per quarter circle");
    println!("WALL graded_hole_in_a_plate_meets_heywood {:.1} s", wall.elapsed().as_secs_f64());
}

/// Kt measured (printed above) at n 4, 8, 16 under the far field 10: 2.9143 (-3.888 %), 3.0811 (+1.613 %), 3.0846
/// (+1.728 %, the 3 % target MET); pinned +/- 1e-4.
const PIN_KT: [f64; 3] = [2.9143, 3.0811, 3.0846];
const PIN_ROADS: f64 = 1e-9;

const RI: f64 = 10.0;
const RO: f64 = 20.0;
const P: f64 = 100.0;
const E: f64 = 200000.0;
const NU: f64 = 0.3;

fn hoop(s: &[f64; 6], x: Vec3) -> f64 {
    let r2 = x.x * x.x + x.y * x.y;
    (s[0] * x.y * x.y - 2.0 * s[5] * x.x * x.y + s[1] * x.x * x.x) / r2
}

fn ur(u: Vec3, x: Vec3) -> f64 {
    (u.x * x.x + u.y * x.y) / (x.x * x.x + x.y * x.y).sqrt()
}

#[test]
fn graded_lame_toward_the_bore() {
    let wall = Instant::now();
    let k = P * RI * RI / (RO * RO - RI * RI);
    let st = |r: f64| k * (1.0 + RO * RO / (r * r));
    let u = |r: f64| P * RI * RI / (E * (RO * RO - RI * RI)) * ((1.0 - NU) * r + (1.0 + NU) * RO * RO / r);
    let mat = iso_fixture();
    let p = quarter_annulus(RI, RO);
    // The bore's Name, read off a mesh by where its nodes lie (the way a face picks it), then sized.
    let plain = graded(&p, 10.0, 5.0, 8, vec![]).unwrap();
    let bore: fea_core::Ref = name_where(&plain, |x| ((x.x * x.x + x.y * x.y).sqrt() - RI).abs() <= 1e-9);
    assert!(matches!(&bore, fea_core::Ref::Face(volmesh_core::brep_core::Source::Swept { op: OpKind::Extrude, .. })), "{bore:?}");
    let m = graded(&p, 10.0, 5.0, 8, vec![FaceSize { face: bore.clone(), h: RI * FRAC_PI_2 / 16.0 }]).unwrap();
    let on_r = |r: f64| name_where(&m, |x| ((x.x * x.x + x.y * x.y).sqrt() - r).abs() <= 1e-9);
    let mut s = Study::new(&m, &mat, T);
    s.supports = vec![
        Support::Roller { face: name_where(&m, |x| x.x.abs() <= 1e-9) },
        Support::Roller { face: name_where(&m, |x| x.y.abs() <= 1e-9) },
        Support::Roller { face: name_where(&m, |x| x.z.abs() <= 1e-9) },
    ];
    s.loads = vec![Load::Pressure { face: on_r(RI), p: P }];
    assert_eq!(on_r(RI), bore, "the sized face is the bore");
    s.road = Road::Pcg;
    let (r, ms) = timed("lame graded (pcg)", &s);
    let ni = face_nodes(&m, &on_r(RI), Order::T10);
    let no = face_nodes(&m, &on_r(RO), Order::T10);
    let e = [
        mean(&ni, |k| hoop(&r.nodal_stress[k], m.nodes[k])) / st(RI) - 1.0,
        mean(&no, |k| hoop(&r.nodal_stress[k], m.nodes[k])) / st(RO) - 1.0,
        mean(&ni, |k| ur(r.displacement[k], m.nodes[k])) / u(RI) - 1.0,
        mean(&no, |k| ur(r.displacement[k], m.nodes[k])) / u(RO) - 1.0,
    ];
    println!("| mesh | hoop r_i | hoop r_o | u_r r_i | u_r r_o | DOF | bytes | ms |");
    println!(
        "| graded n 8, bore 0.98, far 5 | {:+.4} % | {:+.4} % | {:+.4} % | {:+.4} % | {} | {} | {:.0} |",
        100.0 * e[0], 100.0 * e[1], 100.0 * e[2], 100.0 * e[3], r.cost.dofs, r.cost.bytes, ms
    );
    println!("| uniform h 2.5 (lame.rs, SR1333) | -0.4374 % | -0.0528 % | -0.0065 % | -0.0040 % | 9801 | 140600000 | 17564 |");
    println!("  target 1 % (plan §3.3) at r_i: {}", if e[0].abs() <= 0.01 && e[2].abs() <= 0.01 { "MET" } else { "MISS" });
    for j in 0..4 {
        assert!((e[j] - PIN_LAME[j]).abs() <= 5e-5, "quantity {}: {} vs {}", j, e[j], PIN_LAME[j]);
    }
    println!("WALL graded_lame_toward_the_bore {:.1} s", wall.elapsed().as_secs_f64());
}

/// Measured relative errors (hoop r_i, hoop r_o, u_r r_i, u_r r_o), pinned +/- 5e-5: -0.0738 %, -0.1292 %,
/// -0.0016 %, -0.0008 % (target 1 %: MET; the uniform h 2.5 hoop at r_i was -0.4374 %).
const PIN_LAME: [f64; 4] = [-0.000738, -0.001292, -0.000016, -0.000008];
