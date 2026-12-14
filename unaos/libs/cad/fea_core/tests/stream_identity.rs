// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGFEASTREAM (LEDGER SR1342): the streamed assembly is the triplet road, bit for bit.
//!
//! THE REFERENCE is SR1330's road rebuilt here from public parts: every element's full stiffness (`stiffness`) pushed as
//! (row, col, value) in element order, local (a, b) row-major, then geom_core's `SymCsr::from_full_triplets` at
//! rel_tol 0 (two stable counting sorts: each entry summed in element order, the diagonal from +0.0, an off-diagonal
//! from its first value). `assemble` must give the same columns and the same value BITS on every benchmark mesh the
//! suite runs (cantilever T10 and T4, the uniform and graded plate with a hole, the Lamé annulus) and on a mesh with
//! unused nodes; and no stored value is -0.0 (the streamed road starts off-diagonal slots at -0.0, the IEEE additive
//! identity; every slot it stores receives a contribution, so none may remain -0.0).
//!
//! THE STUDIES: the displacement of six studies on the envelope road and on PCG with block-Jacobi equal, bit for bit, the
//! ones measured at the cut 629f6cd40 (before this arc) by the arc's design probe: FNV-1a 64 over the displacement bits
//! (docs/dev/evidence/wave36-seat/vugfeastream/probe-sums.txt). So the constrained system built in place is the one the
//! triplet list built, on global frames and on oblique ones (the rigidly rotated Lamé study).

mod bench;

use bench::{T, iso_fixture, mesh, name_where, quarter_annulus, quarter_plate, rect};
use fea_core::{Load, Order, Precond, Road, Study, StudyResult, Support, T10_EDGES, VolMesh, assemble, constitutive, run, stiffness};
use geom_core::linalg::SymCsr;
use geom_core::{Mat3, Quat, Vec3};
use volmesh_core::{Frame, MeshParams, SizeField, Sweep, mesh_sweep_sized};

fn graded16() -> VolMesh {
    let p = quarter_plate();
    let sw = Sweep::Extrude { profile: &p, frame: Frame::WORLD, dir: Vec3::Z, length: 2.0 };
    let f = SizeField { per_quarter_turn: Some(16), faces: vec![], grade: volmesh_core::DEFAULT_GRADE };
    mesh_sweep_sized(&sw, &MeshParams { h: 10.0, max_elements: 10_000_000 }, &f, T).unwrap().mesh
}

/// The active nodes and connectivity of `m` for `order` (T4: the corners, the first four nodes of each element).
fn active(m: &VolMesh, order: Order) -> (Vec<Vec3>, Vec<usize>) {
    let (nn, k) = match order {
        Order::T10 => (m.nodes.len(), 10),
        Order::T4 => (m.corners as usize, 4),
    };
    (m.nodes[..nn].to_vec(), m.tets.iter().flat_map(|t| t[..k].iter().map(|&x| x as usize)).collect())
}

/// SR1330's triplet road.
fn reference(order: Order, nodes: &[Vec3], cells: &[usize]) -> SymCsr {
    let d = constitutive(&iso_fixture(), None).unwrap();
    let m = order.nodes();
    let em = 3 * m;
    let mut t = Vec::with_capacity(cells.len() / m * em * em);
    for (e, c) in cells.chunks(m).enumerate() {
        let coords: Vec<Vec3> = c.iter().map(|&i| nodes[i]).collect();
        let ke = stiffness(order, &coords, &d.value, e, T).unwrap();
        for a in 0..em {
            for b in 0..em {
                t.push((3 * c[a / 3] + a % 3, 3 * c[b / 3] + b % 3, ke.k[a * em + b]));
            }
        }
    }
    SymCsr::from_full_triplets(3 * nodes.len(), &t, 0.0, usize::MAX).unwrap()
}

/// Differing rows (columns) and values (bits) of `a` against `b`, and the stored -0.0 count of `a`.
fn differ(a: &SymCsr, b: &SymCsr) -> (usize, usize, usize) {
    let (mut rows, mut vals, mut neg) = (0, 0, 0);
    assert_eq!(a.n(), b.n());
    for r in 0..a.n() {
        let (ca, va) = a.row(r);
        let (cb, vb) = b.row(r);
        if ca != cb {
            rows += 1;
            continue;
        }
        vals += va.iter().zip(vb).filter(|(x, y)| x.to_bits() != y.to_bits()).count();
        neg += va.iter().filter(|x| x.to_bits() == (-0.0f64).to_bits()).count();
    }
    (rows, vals, neg)
}

#[test]
fn the_streamed_stiffness_is_the_triplet_stiffness_bit_for_bit() {
    let d = constitutive(&iso_fixture(), None).unwrap();
    let bar = |h: f64| mesh(&rect(10.0, 10.0), 100.0, h);
    let cases: Vec<(&str, VolMesh, Order)> = vec![
        ("cantilever h 10", bar(10.0), Order::T10),
        ("cantilever h 5", bar(5.0), Order::T10),
        ("cantilever h 3.333", bar(10.0 / 3.0), Order::T10),
        ("cantilever h 3.333 T4", bar(10.0 / 3.0), Order::T4),
        ("Kirsch h 7.86", mesh(&quarter_plate(), 2.0, 7.86), Order::T10),
        ("Kirsch h 3.93", mesh(&quarter_plate(), 2.0, 3.93), Order::T10),
        ("Kirsch graded n 16", graded16(), Order::T10),
        ("Lame h 5", mesh(&quarter_annulus(10.0, 20.0), 10.0, 5.0), Order::T10),
        ("Lame h 2.5", mesh(&quarter_annulus(10.0, 20.0), 10.0, 2.5), Order::T10),
    ];
    println!("| mesh | DOF | stored entries | differing rows | differing value bits | stored -0.0 |");
    for (label, m, order) in &cases {
        let (nodes, cells) = active(m, *order);
        let k = assemble(*order, &nodes, &cells, &d, T, usize::MAX).unwrap().k;
        let r = reference(*order, &nodes, &cells);
        let (rows, vals, neg) = differ(&k, &r);
        println!("| {} | {} | {} | {} | {} | {} |", label, k.n(), k.nnz(), rows, vals, neg);
        assert_eq!((k.nnz(), rows, vals), (r.nnz(), 0, 0), "{label}: not the triplet road's matrix");
        assert_eq!(neg, 0, "{label}: a stored -0.0 (a slot no element reached)");
    }
}

#[test]
fn unused_nodes_keep_a_lone_positive_zero_diagonal() {
    // One T10 numbered out of order among fourteen nodes; nodes 0, 4, 10 and 13 are in no element (the shared-face
    // meshes above cover node sharing).
    let x = [Vec3::new(0.1, 0.0, -0.05), Vec3::new(1.2, 0.1, 0.0), Vec3::new(0.2, 0.9, 0.1), Vec3::new(0.05, 0.15, 1.1)];
    let mut coords = x.to_vec();
    for &(a, b) in T10_EDGES.iter() {
        coords.push((x[a] + x[b]) * 0.5);
    }
    let cell = [11usize, 3, 7, 12, 5, 9, 2, 8, 1, 6];
    let mut nodes = vec![Vec3::new(9.0, 9.0, 9.0); 14];
    for (l, &g) in cell.iter().enumerate() {
        nodes[g] = coords[l];
    }
    let d = constitutive(&iso_fixture(), None).unwrap();
    let k = assemble(Order::T10, &nodes, &cell, &d, T, usize::MAX).unwrap().k;
    let r = reference(Order::T10, &nodes, &cell);
    assert_eq!(differ(&k, &r), (0, 0, 0));
    for u in [0usize, 4, 10, 13] {
        for c in 0..3 {
            let (cols, vals) = k.row(3 * u + c);
            assert_eq!(cols, &[3 * u + c][..], "node {u} row {c}: a lone diagonal");
            assert_eq!(vals[0].to_bits(), 0.0f64.to_bits(), "node {u} row {c}: +0.0, not -0.0");
        }
    }
}

fn fnv(r: &StudyResult) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for u in &r.displacement {
        for b in [u.x.to_bits(), u.y.to_bits(), u.z.to_bits()] {
            for k in 0..8 {
                h ^= (b >> (8 * k)) & 0xff;
                h = h.wrapping_mul(0x100000001b3);
            }
        }
    }
    h
}

fn cantilever<'a>(m: &'a VolMesh, mat: &'a material_core::Material) -> Study<'a> {
    let mut s = Study::new(m, mat, T);
    s.supports = vec![Support::Fixed { face: name_where(m, |x| x.z == 0.0) }];
    s.loads = vec![Load::Force { face: name_where(m, |x| x.z == 100.0), total: Vec3::new(0.0, -100.0, 0.0) }];
    s
}

fn rollers<'a>(m: &'a VolMesh, mat: &'a material_core::Material, back: Mat3, load: Load) -> Study<'a> {
    let mut s = Study::new(m, mat, T);
    s.supports = vec![
        Support::Roller { face: name_where(m, |x| back.mul_vec3(x).x.abs() <= 1e-9) },
        Support::Roller { face: name_where(m, |x| back.mul_vec3(x).y.abs() <= 1e-9) },
        Support::Roller { face: name_where(m, |x| back.mul_vec3(x).z.abs() <= 1e-9) },
    ];
    s.loads = vec![load];
    s
}

/// The checksums at the cut 629f6cd40: (study, envelope, PCG block-Jacobi).
const AT_THE_CUT: [(&str, u64, u64); 6] = [
    ("cantilever h 10", 0xca2b295a7b1355ac, 0xaaa84442b9b5b3e3),
    ("cantilever h 5", 0x6c8e5ac02e5d441f, 0xaebfb722e8444754),
    ("cantilever h 5 T4", 0x41bef05cbfcb31e9, 0x83276a91867acf2e),
    ("Lame h 5", 0x62a4f10bdc245a06, 0x4177a24fdcc82a3d),
    ("Kirsch h 7.86", 0xb1c7a1d0683389ed, 0x7843b2a3ac824e79),
    ("Lame h 5 rigidly rotated", 0x58ebe66981265d89, 0x03fd9a6f6d8dd252),
];

#[test]
fn envelope_and_block_jacobi_studies_are_the_cuts_bit_for_bit() {
    let mat = iso_fixture();
    let bar10 = mesh(&rect(10.0, 10.0), 100.0, 10.0);
    let bar5 = mesh(&rect(10.0, 10.0), 100.0, 5.0);
    let ann = mesh(&quarter_annulus(10.0, 20.0), 10.0, 5.0);
    let plate = mesh(&quarter_plate(), 2.0, 7.86);
    let rot = Mat3::from_quat(Quat::from_axis_angle(Vec3::new(0.3, -0.5, 0.8), 0.7).unwrap()).unwrap();
    let back = rot.transpose();
    let mut annr = ann.clone();
    for x in &mut annr.nodes {
        *x = rot.mul_vec3(*x);
    }
    let bore = |m: &VolMesh, back: Mat3| {
        name_where(m, |x| {
            let y = back.mul_vec3(x);
            ((y.x * y.x + y.y * y.y).sqrt() - 10.0).abs() <= 1e-9
        })
    };
    let id = Mat3::IDENTITY;
    let mut t4 = cantilever(&bar5, &mat);
    t4.order = Order::T4;
    let studies = [
        cantilever(&bar10, &mat),
        cantilever(&bar5, &mat),
        t4,
        rollers(&ann, &mat, id, Load::Pressure { face: bore(&ann, id), p: 100.0 }),
        rollers(&plate, &mat, id, Load::Force { face: name_where(&plate, |x| (x.x - 100.0).abs() <= 1e-9), total: Vec3::new(20000.0, 0.0, 0.0) }),
        rollers(&annr, &mat, back, Load::Pressure { face: bore(&annr, back), p: 100.0 }),
    ];
    for ((label, env, jac), s) in AT_THE_CUT.iter().zip(studies) {
        let mut e = s.clone();
        e.road = Road::Envelope;
        let mut p = s.clone();
        p.road = Road::Pcg;
        p.precond = Precond::Jacobi3;
        let (re, rp) = (run(&e).unwrap(), run(&p).unwrap());
        println!("{label}: envelope {:016x} (cut {:016x}), block-Jacobi {:016x} (cut {:016x})", fnv(&re), env, fnv(&rp), jac);
        assert_eq!(fnv(&re), *env, "{label}: envelope displacement moved");
        assert_eq!(fnv(&rp), *jac, "{label}: block-Jacobi displacement moved");
        assert_eq!((re.cost.precond, rp.cost.precond), (None, Some(Precond::Jacobi3)));
    }
}
