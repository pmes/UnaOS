// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGFEASUPPORTS (LEDGER SR1349): benchmark (a), a thick cylinder whose BORE is held radially by a cylinder support and
//! whose outside is pressurised.
//!
//! Set-up: r_i 10, r_o 20, length 10, E 200 GPa, nu 0.3; pressure p 100 MPa on the outside (positive into the body); a
//! roller on the end z = 0, the other end free (OPEN ENDS: σ_zz = 0 and, below, σ_r + σ_θ is constant, so ε_zz is
//! uniform and the plane-stress field is the exact 3D solution, the argument of lame.rs). Two models of one problem:
//! * FULL: the annulus (an outer circle with a hole, extruded), the bore `Cylinder { radial }` (a frictionless pin's
//!   condition u_r = 0), and one node at (20, 0, 0) held in y to stop the turn about z the pin leaves free (the
//!   axisymmetric field has no tangential load, so that node's reaction is zero to rounding);
//! * QUARTER: the quarter annulus with `Roller` on the bore (a roller on a CYLINDER: the radial direction, the brief's
//!   item 2) and symmetry rollers on x = 0 and y = 0.
//!
//! Reference (Lamé: u = A r + B / r, Timoshenko & Goodier, Theory of Elasticity, 3rd ed. §28 and §33, plane stress):
//! σ_r = E / (1 − ν²) [(1 + ν) A − (1 − ν) B / r²], σ_θ = E / (1 − ν²) [(1 + ν) A + (1 − ν) B / r²]. With u(r_i) = 0
//! (B = −A r_i²) and σ_r(r_o) = −p: A = −p (1 − ν²) / (E [(1 + ν) + (1 − ν) r_i² / r_o²]); then
//! σ_r(r) = E A / (1 − ν²) [(1 + ν) + (1 − ν) r_i² / r²], σ_θ(r) = E A / (1 − ν²) [(1 + ν) − (1 − ν) r_i² / r²],
//! u_r(r) = A (r − r_i² / r). Sampled as lame.rs does: the mean over each cylinder face's nodes of the polar components
//! of the recovered nodal stress and of the displacement.

mod bench;

use std::f64::consts::PI;

use bench::{T, both_roads, circle, extrude_sized, face_nodes, hole_at, iso_fixture, mean, mesh, name_where, quarter_annulus, timed};
use fea_core::{Load, Order, Road, Study, StudyResult, Support, VolMesh, roller_edges};
use geom_core::Vec3;
use sketch_core::Profile;

const RI: f64 = 10.0;
const RO: f64 = 20.0;
const P: f64 = 100.0;
const E: f64 = 200000.0;
const NU: f64 = 0.3;

fn a_coef() -> f64 {
    -P * (1.0 - NU * NU) / (E * ((1.0 + NU) + (1.0 - NU) * RI * RI / (RO * RO)))
}
fn sr(r: f64) -> f64 {
    E * a_coef() / (1.0 - NU * NU) * ((1.0 + NU) + (1.0 - NU) * RI * RI / (r * r))
}
fn st(r: f64) -> f64 {
    E * a_coef() / (1.0 - NU * NU) * ((1.0 + NU) - (1.0 - NU) * RI * RI / (r * r))
}
fn ur_exact(r: f64) -> f64 {
    a_coef() * (r - RI * RI / r)
}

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

fn full(h: f64, n: u32) -> VolMesh {
    let p = Profile { outer: circle(0.0, 0.0, RO, 2.0 * PI, 0), holes: vec![circle(0.0, 0.0, RI, -2.0 * PI, 1)] };
    extrude_sized(&p, 10.0, h, Some(n))
}

fn full_study<'a>(m: &'a VolMesh, mat: &'a material_core::Material) -> Study<'a> {
    let mut s = Study::new(m, mat, T);
    s.supports = vec![
        Support::Cylinder { face: hole_at(m, 0.0, 0.0, RI), radial: true, axial: false, tangential: false },
        Support::Roller { face: name_where(m, |x| x.z == 0.0) },
        Support::Point { at: Vec3::new(RO, 0.0, 0.0), axes: [false, true, false] },
    ];
    s.loads = vec![Load::Pressure { face: hole_at(m, 0.0, 0.0, RO), p: P }];
    s
}

fn quarter_study<'a>(m: &'a VolMesh, mat: &'a material_core::Material) -> Study<'a> {
    let mut s = Study::new(m, mat, T);
    s.supports = vec![
        Support::Roller { face: hole_at(m, 0.0, 0.0, RI) },
        Support::Roller { face: name_where(m, |x| x.x.abs() <= 1e-9) },
        Support::Roller { face: name_where(m, |x| x.y.abs() <= 1e-9) },
        Support::Roller { face: name_where(m, |x| x.z.abs() <= 1e-9) },
    ];
    s.loads = vec![Load::Pressure { face: hole_at(m, 0.0, 0.0, RO), p: P }];
    s
}

/// (hoop r_i, hoop r_o, σ_r r_i, σ_r r_o, u_r r_o) relative errors and max |u_r(r_i)| (mm).
fn sample(m: &VolMesh, r: &StudyResult) -> ([f64; 5], f64) {
    let ni = face_nodes(m, &hole_at(m, 0.0, 0.0, RI), Order::T10);
    let no = face_nodes(m, &hole_at(m, 0.0, 0.0, RO), Order::T10);
    let e = [
        mean(&ni, |k| hoop(&r.nodal_stress[k], m.nodes[k])) / st(RI) - 1.0,
        mean(&no, |k| hoop(&r.nodal_stress[k], m.nodes[k])) / st(RO) - 1.0,
        mean(&ni, |k| radial_stress(&r.nodal_stress[k], m.nodes[k])) / sr(RI) - 1.0,
        mean(&no, |k| radial_stress(&r.nodal_stress[k], m.nodes[k])) / sr(RO) - 1.0,
        mean(&no, |k| ur(r.displacement[k], m.nodes[k])) / ur_exact(RO) - 1.0,
    ];
    let u0 = ni.iter().map(|&k| ur(r.displacement[k], m.nodes[k]).abs()).fold(0.0f64, f64::max);
    (e, u0)
}

#[test]
fn a_bore_held_by_a_pin_under_outside_pressure_is_lame() {
    println!(
        "Lame, bore held (u_r(r_i) = 0), outside p {}: hoop {:.4} / {:.4} MPa, sigma_r {:.4} / {:.4} MPa, u_r(r_o) {:.6e} mm",
        P,
        st(RI),
        st(RO),
        sr(RI),
        sr(RO),
        ur_exact(RO)
    );
    let mat = iso_fixture();
    println!("| model | level | hoop r_i | hoop r_o | sigma_r r_i | sigma_r r_o | u_r r_o | max |u_r(r_i)| (mm) | worst on support | flagged roller edges |");
    let mut rows = Vec::new();
    for (label, k) in [("full h 5 n 4", 0usize), ("full h 2.5 n 8", 1), ("quarter h 5", 2), ("quarter h 2.5", 3)] {
        let m = match k {
            0 => full(5.0, 4),
            1 => full(2.5, 8),
            2 => mesh(&quarter_annulus(RI, RO), 10.0, 5.0),
            _ => mesh(&quarter_annulus(RI, RO), 10.0, 2.5),
        };
        let s = if k < 2 { full_study(&m, &mat) } else { quarter_study(&m, &mat) };
        let r = if k == 0 || k == 2 {
            let (re, _, x) = both_roads(label, &s);
            println!("  roads {}: {:.2e}", label, x);
            assert!(x <= PIN_ROADS, "{label}: roads {x}");
            re
        } else {
            let mut p = s.clone();
            p.road = Road::Pcg;
            timed(label, &p).0
        };
        let (e, u0) = sample(&m, &r);
        let edges = roller_edges(&s).unwrap().len();
        println!(
            "| {} | {} | {:+.4} % | {:+.4} % | {:+.4} % | {:+.4} % | {:+.4} % | {:.2e} | {} | {} |",
            if k < 2 { "full, Cylinder radial" } else { "quarter, Roller on the bore" },
            label,
            100.0 * e[0],
            100.0 * e[1],
            100.0 * e[2],
            100.0 * e[3],
            100.0 * e[4],
            u0,
            r.worst.on_support,
            edges
        );
        assert!(u0 <= 1e-14, "{label}: the held bore moved radially {u0}");
        assert_eq!(edges, 0, "{label}: the bore rim meets the end faces at 90 degrees, not singular-suspect");
        assert!(r.balance.force_rel <= fea_core::BALANCE_REL && r.balance.moment_rel <= fea_core::BALANCE_REL);
        rows.push(e);
    }
    for (k, e) in rows.iter().enumerate() {
        for j in 0..5 {
            assert!((e[j] - PIN_LAME_BORE[k][j]).abs() <= 5e-5, "row {} quantity {}: {} vs {}", k, j, e[j], PIN_LAME_BORE[k][j]);
        }
    }
    // The finer level of each model meets the 1 % target on every sampled quantity.
    for k in [1usize, 3] {
        assert!(rows[k].iter().all(|e| e.abs() <= 0.01), "row {k}: {:?}", rows[k]);
    }
}

/// Measured relative errors (hoop r_i, hoop r_o, σ_r r_i, σ_r r_o, u_r r_o) per row (printed), pinned +/- 5e-5.
const PIN_LAME_BORE: [[f64; 5]; 4] = [
    [0.002738, 0.001084, -0.009106, -0.001417, 0.000043],
    [0.001830, 0.000198, -0.002681, -0.000231, -0.000001],
    [0.010167, 0.001024, -0.004139, -0.001154, 0.000038],
    [0.003637, 0.000157, -0.002387, -0.000180, 0.000005],
];
/// Roads measured 1.01e-9 on the full annulus h 5 (PCG stops at the true relative residual 1e-9, PCG_REL_TOL), pinned
/// with margin.
const PIN_ROADS: f64 = 2e-9;
