//! VUGVOLGRADED (SR1336): every element of every fixture mesh passes the T10 Jacobian sign test fea_core's
//! `ElementInverted` applies, computed HERE with no dependency on fea_core (fea_core depends on volmesh_core,
//! fea_core/Cargo.toml: "acyclic (volmesh_core never depends on fea_core)").
//!
//! Shape functions (the 10-node tetrahedron in volume coordinates L0..L3, Zienkiewicz, Taylor & Zhu, The Finite
//! Element Method: Its Basis and Fundamentals, 6th ed.): corner N_i = L_i (2 L_i - 1), edge node N_ij = 4 L_i L_j, in
//! the Abaqus C3D10 order (mids 4 (0,1), 5 (1,2), 6 (2,0), 7 (0,3), 8 (1,3), 9 (2,3)); natural coordinates x = L1,
//! y = L2, z = L3. det J is evaluated at the 4 corners and at fea_core's points: TET4 (Hammer, Marlowe & Stroud,
//! Math. Tables Aids Comput. 10 (1956) 130-137: a = (5 + 3 sqrt 5) / 20, b = (5 - sqrt 5) / 20) and TET11 (Keast,
//! CMAME 55 (1986) 339-348, rule 4: the centroid, (11/14, 1/14, 1/14, 1/14) and (a, a, b, b) with a = (1 +
//! sqrt(5/14)) / 4, b = (1 - sqrt(5/14)) / 4), the coordinates fea_core/src/quad.rs lists.

mod common;
use common::*;
use std::f64::consts::TAU;
use volmesh_core::{DEFAULT_GRADE, MeshParams, Profile, SizeField, Sweep, Vec3, VolMesh, mesh_sweep, mesh_sweep_sized};

const EDGES: [(usize, usize); 6] = [(0, 1), (1, 2), (2, 0), (0, 3), (1, 3), (2, 3)];

/// d N_k / d (x, y, z) at volume coordinates l (x = L1, y = L2, z = L3, L0 = 1 - x - y - z).
fn dn(l: [f64; 4]) -> [[f64; 3]; 10] {
    let dl: [[f64; 3]; 4] = [[-1.0, -1.0, -1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let mut g = [[0.0; 3]; 10];
    for i in 0..4 {
        for c in 0..3 {
            g[i][c] = (4.0 * l[i] - 1.0) * dl[i][c];
        }
    }
    for (k, &(i, j)) in EDGES.iter().enumerate() {
        for c in 0..3 {
            g[4 + k][c] = 4.0 * (l[i] * dl[j][c] + l[j] * dl[i][c]);
        }
    }
    g
}

fn det_j(x: &[Vec3; 10], l: [f64; 4]) -> f64 {
    let g = dn(l);
    let mut col = [Vec3::ZERO; 3];
    for k in 0..10 {
        for c in 0..3 {
            col[c] += x[k] * g[k][c];
        }
    }
    col[0].dot(col[1].cross(col[2]))
}

fn points() -> Vec<[f64; 4]> {
    let mut v = vec![[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];
    let (a, b) = ((5.0 + 3.0 * 5f64.sqrt()) / 20.0, (5.0 - 5f64.sqrt()) / 20.0);
    v.extend([[a, b, b, b], [b, a, b, b], [b, b, a, b], [b, b, b, a]]);
    v.push([0.25; 4]);
    let (c, d) = (11.0 / 14.0, 1.0 / 14.0);
    v.extend([[c, d, d, d], [d, c, d, d], [d, d, c, d], [d, d, d, c]]);
    let (e, f) = ((1.0 + (5.0f64 / 14.0).sqrt()) / 4.0, (1.0 - (5.0f64 / 14.0).sqrt()) / 4.0);
    v.extend([[e, e, f, f], [e, f, e, f], [e, f, f, e], [f, e, e, f], [f, e, f, e], [f, f, e, e]]);
    v
}

/// The smallest det J / (6 x corner volume) over every element and point (positive: none inverted).
fn worst(m: &VolMesh) -> f64 {
    let pts = points();
    let mut w = f64::INFINITY;
    for e in 0..m.tets.len() {
        let x = m.element(e);
        let v6 = (x[1] - x[0]).dot((x[2] - x[0]).cross(x[3] - x[0]));
        for &l in &pts {
            let d = det_j(&x, l);
            assert!(d > 0.0 && d.is_finite(), "element {e}: det J = {d} at {l:?}");
            w = w.min(d / v6);
        }
    }
    w
}

fn graded(s: &Sweep, h: f64, n: u32) -> VolMesh {
    let f = SizeField { per_quarter_turn: Some(n), faces: vec![], grade: DEFAULT_GRADE };
    mesh_sweep_sized(s, &MeshParams { h, max_elements: 5_000_000 }, &f, T).unwrap().mesh
}

#[test]
fn every_element_of_every_fixture_has_a_positive_jacobian() {
    // Go-red control: a straight T10 with one mid node pushed through the opposite face inverts.
    let c = [Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::Z];
    let mut x = [Vec3::ZERO; 10];
    x[..4].copy_from_slice(&c);
    for (k, &(i, j)) in EDGES.iter().enumerate() {
        x[4 + k] = (c[i] + c[j]) * 0.5;
    }
    assert!(points().iter().all(|&l| det_j(&x, l) > 0.0));
    x[7] = Vec3::new(0.6, 0.6, 0.5);
    assert!(points().iter().any(|&l| det_j(&x, l) <= 0.0), "the control must invert");
    let (pl, an, wa, sh, ba): (Profile, Profile, Profile, Profile, Profile) = (quarter_plate(), annulus(), wall(), shaft(), bar());
    let mut cases: Vec<(String, VolMesh)> = Vec::new();
    let u = |s: &Sweep, h: f64| mesh_sweep(s, &MeshParams { h, max_elements: 5_000_000 }, T).unwrap().mesh;
    for h in [7.86, 3.93] {
        cases.push((format!("uniform quarter plate h {h}"), u(&extrude_z(&pl, 2.0), h)));
        cases.push((format!("uniform annulus h {h}"), u(&extrude_z(&an, 10.0), h)));
        cases.push((format!("uniform wall revolved h {h}"), u(&revolve_y(&wa, TAU), h)));
        cases.push((format!("uniform shaft revolved h {h}"), u(&revolve_y(&sh, TAU), h)));
    }
    for h in [10.0, 5.0] {
        cases.push((format!("uniform bar h {h}"), u(&extrude_z(&ba, 100.0), h)));
    }
    for n in [2, 4, 8, 16] {
        cases.push((format!("graded quarter plate n {n}"), graded(&extrude_z(&pl, 2.0), 10.0, n)));
        cases.push((format!("graded annulus n {n}"), graded(&extrude_z(&an, 10.0), 8.0, n)));
        cases.push((format!("graded wall revolved n {n}"), graded(&revolve_y(&wa, TAU), 8.0, n)));
        if n <= 8 {
            // n 16 at far field 8 refuses Aspect (thin layers under a coarse field, tests/graded_refuse.rs).
            cases.push((format!("graded shaft revolved n {n}"), graded(&revolve_y(&sh, TAU), 8.0, n)));
        }
    }
    for (name, m) in &cases {
        let w = worst(m);
        println!("{name}: {} elements, smallest det J / 6V over corners, TET4 and TET11 points = {w:.4}", m.tets.len());
        assert!(w > 0.0);
    }
}
