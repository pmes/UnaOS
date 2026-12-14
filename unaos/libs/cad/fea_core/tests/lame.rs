// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGFEASTATIC (LEDGER SR1333): benchmark (d), the thick-walled cylinder under internal pressure, and the oblique
//! roller check (the same study rotated rigidly).
//!
//! Set-up: the quarter annulus r_i 10, r_o 20 extruded 10 along z, E 200 GPa, nu 0.3; symmetry rollers on x = 0 and
//! y = 0, a roller on the end z = 0, the other end free: OPEN ENDS (sigma_zz = 0). A pressure p = 100 MPa on the inner
//! cylinder face (positive into the body). For open ends the plane-stress Lamé field IS the exact 3D solution (sigma_zz =
//! 0, epsilon_zz uniform, so the roller end z = 0 is consistent with it).
//!
//! Reference (Lamé; Timoshenko & Goodier, Theory of Elasticity, 3rd ed. §33; Roark, 7th ed. Table 13.5 case 1b):
//! sigma_theta(r) = p r_i² / (r_o² − r_i²) (1 + r_o² / r²) = 166.67 MPa at r_i, 66.67 at r_o; sigma_r(r_i) = −p,
//! sigma_r(r_o) = 0; u_r(r) = p r_i² / (E (r_o² − r_i²)) ((1 − nu) r + (1 + nu) r_o² / r). Sampled as the mean over each
//! face's nodes of the polar components of the recovered nodal stress and of the displacement.

mod bench;

use bench::{T, both_roads, face_nodes, iso_fixture, mean, mesh, name_where, quarter_annulus, timed};
use fea_core::{Load, Order, Study, StudyResult, Support, VolMesh};
use geom_core::{Mat3, Quat, Vec3};

const RI: f64 = 10.0;
const RO: f64 = 20.0;
const P: f64 = 100.0;
const E: f64 = 200000.0;
const NU: f64 = 0.3;

fn hoop(s: &[f64; 6], x: Vec3) -> f64 {
    let r2 = x.x * x.x + x.y * x.y;
    (s[0] * x.y * x.y - 2.0 * s[5] * x.x * x.y + s[1] * x.x * x.x) / r2
}

fn radial_stress(s: &[f64; 6], x: Vec3) -> f64 {
    let r2 = x.x * x.x + x.y * x.y;
    (s[0] * x.x * x.x + 2.0 * s[5] * x.x * x.y + s[1] * x.y * x.y) / r2
}

fn ur(u: Vec3, x: Vec3) -> f64 {
    (u.x * x.x + u.y * x.y) / (x.x * x.x + x.y * x.y).sqrt()
}

fn on_r(m: &VolMesh, r: f64) -> fea_core::Ref {
    name_where(m, |x| ((x.x * x.x + x.y * x.y).sqrt() - r).abs() <= 1e-9)
}

fn lame_study<'a>(m: &'a VolMesh, mat: &'a material_core::Material, at: &dyn Fn(Vec3) -> Vec3) -> Study<'a> {
    // Faces are found on the UNROTATED geometry through `at` (identity, or the rotation of the rotated copy).
    let f = |pred: &dyn Fn(Vec3) -> bool| name_where(m, |x| pred(at(x)));
    let mut s = Study::new(m, mat, T);
    s.supports = vec![
        Support::Roller { face: f(&|x| x.x.abs() <= 1e-9) },
        Support::Roller { face: f(&|x| x.y.abs() <= 1e-9) },
        Support::Roller { face: f(&|x| x.z.abs() <= 1e-9) },
    ];
    s.loads = vec![Load::Pressure { face: f(&|x| ((x.x * x.x + x.y * x.y).sqrt() - RI).abs() <= 1e-9), p: P }];
    s
}

struct Lame {
    hoop_i: f64,
    hoop_o: f64,
    sr_i: f64,
    sr_o: f64,
    u_i: f64,
    u_o: f64,
}

fn sample(m: &VolMesh, r: &StudyResult) -> Lame {
    let ni = face_nodes(m, &on_r(m, RI), Order::T10);
    let no = face_nodes(m, &on_r(m, RO), Order::T10);
    Lame {
        hoop_i: mean(&ni, |k| hoop(&r.nodal_stress[k], m.nodes[k])),
        hoop_o: mean(&no, |k| hoop(&r.nodal_stress[k], m.nodes[k])),
        sr_i: mean(&ni, |k| radial_stress(&r.nodal_stress[k], m.nodes[k])),
        sr_o: mean(&no, |k| radial_stress(&r.nodal_stress[k], m.nodes[k])),
        u_i: mean(&ni, |k| ur(r.displacement[k], m.nodes[k])),
        u_o: mean(&no, |k| ur(r.displacement[k], m.nodes[k])),
    }
}

#[test]
fn thick_cylinder_open_ends_lame() {
    let k = P * RI * RI / (RO * RO - RI * RI);
    let st = |r: f64| k * (1.0 + RO * RO / (r * r));
    let u = |r: f64| P * RI * RI / (E * (RO * RO - RI * RI)) * ((1.0 - NU) * r + (1.0 + NU) * RO * RO / r);
    println!("Lame: hoop {:.4} / {:.4} MPa, radial {:.1} / 0, u_r {:.6e} / {:.6e} mm", st(RI), st(RO), -P, u(RI), u(RO));
    println!("| h | hoop r_i | hoop r_o | sigma_r r_i (MPa) | sigma_r r_o (MPa) | u_r r_i | u_r r_o |");
    let mat = iso_fixture();
    let p = quarter_annulus(RI, RO);
    let mut out = Vec::new();
    for h in [5.0, 2.5] {
        let m = mesh(&p, 10.0, h);
        let s = lame_study(&m, &mat, &|x| x);
        let r = if h == 5.0 {
            let (re, _, x) = both_roads("lame h 5", &s);
            assert!(x <= PIN_ROADS, "roads {}", x);
            let again = timed("lame determinism", &{
                let mut d = s.clone();
                d.road = fea_core::Road::Envelope;
                d
            })
            .0;
            assert_eq!(bench::bits(&again), bench::bits(&re));
            re
        } else {
            timed("lame h 2.5", &s).0
        };
        let l = sample(&m, &r);
        let e = [l.hoop_i / st(RI) - 1.0, l.hoop_o / st(RO) - 1.0, l.u_i / u(RI) - 1.0, l.u_o / u(RO) - 1.0];
        println!(
            "| {} | {:+.4} % | {:+.4} % | {:.3} | {:.3} | {:+.4} % | {:+.4} % |",
            h, 100.0 * e[0], 100.0 * e[1], l.sr_i, l.sr_o, 100.0 * e[2], 100.0 * e[3]
        );
        out.push(e);
    }
    for (k, e) in out.iter().enumerate() {
        for j in 0..4 {
            assert!((e[j] - PIN_LAME[k][j]).abs() <= 5e-5, "level {} quantity {}: {} vs {}", k, j, e[j], PIN_LAME[k][j]);
        }
    }
}

/// The oblique roller: the whole Lamé study rotated rigidly by R (every roller plane oblique, the pressure following the
/// rotated face) gives R u and the same polar stresses.
#[test]
fn a_rigidly_rotated_study_gives_the_rotated_answer() {
    let mat = iso_fixture();
    let m = mesh(&quarter_annulus(RI, RO), 10.0, 5.0);
    let q = Quat::from_axis_angle(Vec3::new(0.3, -0.5, 0.8), 0.7).unwrap();
    let rot = Mat3::from_quat(q).unwrap();
    let back = rot.transpose();
    let mut mr = m.clone();
    for x in &mut mr.nodes {
        *x = rot.mul_vec3(*x);
    }
    let a = timed("lame unrotated", &lame_study(&m, &mat, &|x| x)).0;
    let b = timed("lame rotated", &lame_study(&mr, &mat, &|x| back.mul_vec3(x))).0;
    let um = a.displacement.iter().fold(0.0f64, |s, v| s.max(v.mag()));
    let du = a.displacement.iter().zip(&b.displacement).fold(0.0f64, |s, (ua, ub)| s.max((rot.mul_vec3(*ua) - *ub).mag()));
    let vm = a.nodal_von_mises.iter().zip(&b.nodal_von_mises).fold(0.0f64, |s, (x, y)| s.max((x - y).abs())) / a.worst.von_mises;
    println!("rotated study: max |R u - u_rot| / max |u| = {:.2e}; max |von Mises difference| / peak = {:.2e}", du / um, vm);
    assert!(b.cost.constrained == a.cost.constrained);
    assert!(du / um <= PIN_ROTATED && vm <= PIN_ROTATED);
}

/// Measured relative errors (hoop r_i, hoop r_o, u_r r_i, u_r r_o) per level (printed), pinned +/- 5e-5. Target 1 %:
/// hoop at r_i -1.091 % at h 5 (MISS at the coarse level), -0.437 % at h 2.5 (MET); the rest MET at both levels.
const PIN_LAME: [[f64; 4]; 2] = [[-0.010912, -0.003705, -0.000804, -0.000540], [-0.004374, -0.000528, -0.000065, -0.000040]];
/// Roads measured 2.6e-10 (h 5).
const PIN_ROADS: f64 = 1e-9;
/// Rotated study measured 7.9e-14 (displacement) and 5.9e-14 (von Mises); pinned with margin.
const PIN_ROTATED: f64 = 1e-12;
