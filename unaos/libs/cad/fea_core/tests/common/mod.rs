// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! Test-only fixtures (VUGFEAELEMENT, LEDGER SR1330). There is no mesher in this arc (volmesh_core is arc A4), so the
//! tests build their meshes here: a box of cubes, each split into the six Kuhn tetrahedra about its main diagonal
//! (Kuhn 1960; Freudenthal 1942: the split is conforming across cubes), T10 by one node per unique edge in the C3D10
//! order, and a Dirichlet helper that solves the assembled system on geom_core's envelope road with the prescribed DOFs
//! eliminated (test code: supports are arc A5's).

#![allow(dead_code)]

use std::collections::BTreeMap;

use fea_core::{Order, T4_FACES, T10_EDGES, T10_FACES};
use geom_core::Vec3;
use geom_core::linalg::{EnvelopeFactor, Pcg, Precond, SplitMix64, SymCsr, solve_pcg};
use material_core::{Basis, Isotropic, Library, Material, Model, Provenance, Sourced, Unit, Voigt6};

pub struct Mesh {
    pub order: Order,
    pub nodes: Vec<Vec3>,
    pub cells: Vec<usize>,
    pub size: [f64; 3],
    /// The grid vertices are nodes 0..vertices (T10 mid-edge nodes follow).
    pub vertices: usize,
}

impl Mesh {
    pub fn elements(&self) -> usize {
        self.cells.len() / self.order.nodes()
    }
    pub fn cell(&self, e: usize) -> &[usize] {
        let m = self.order.nodes();
        &self.cells[e * m..(e + 1) * m]
    }
    pub fn coords(&self, e: usize) -> Vec<Vec3> {
        self.cell(e).iter().map(|&i| self.nodes[i]).collect()
    }
    /// A node on the box's boundary (a coordinate exactly 0 or exactly the box size: the generator keeps boundary nodes
    /// on the grid).
    pub fn on_boundary(&self, x: Vec3) -> bool {
        let c = [x.x, x.y, x.z];
        (0..3).any(|a| c[a] == 0.0 || c[a] == self.size[a])
    }
    /// The element's displacements (3 x nodes, node-major) out of the global vector.
    pub fn gather(&self, e: usize, u: &[f64]) -> Vec<f64> {
        self.cell(e).iter().flat_map(|&i| [u[3 * i], u[3 * i + 1], u[3 * i + 2]]).collect()
    }
    /// Every element face (outward order) whose corner nodes all satisfy `on`, as global node lists.
    pub fn faces(&self, on: impl Fn(Vec3) -> bool) -> Vec<Vec<usize>> {
        let mut out = Vec::new();
        for e in 0..self.elements() {
            let c = self.cell(e);
            let lists: Vec<Vec<usize>> = match self.order {
                Order::T4 => T4_FACES.iter().map(|f| f.to_vec()).collect(),
                Order::T10 => T10_FACES.iter().map(|f| f.to_vec()).collect(),
            };
            for f in lists {
                if f[..3].iter().all(|&l| on(self.nodes[c[l]])) {
                    out.push(f.iter().map(|&l| c[l]).collect());
                }
            }
        }
        out
    }
}

fn det(a: Vec3, b: Vec3, c: Vec3, d: Vec3) -> f64 {
    (b - a).dot((c - a).cross(d - a))
}

/// A box `size` of n[0] x n[1] x n[2] cubes, six Kuhn tetrahedra each (T4), interior vertices moved by up to `distort`
/// of the local spacing per coordinate (SplitMix64 from `seed`). Every element is asserted positively oriented.
pub fn box_t4(n: [usize; 3], size: [f64; 3], distort: f64, seed: u64) -> Mesh {
    let id = |i: usize, j: usize, k: usize| i + (n[0] + 1) * (j + (n[1] + 1) * k);
    let mut rng = SplitMix64::new(seed);
    let mut grid = Vec::new();
    let mut nodes = Vec::new();
    for k in 0..=n[2] {
        for j in 0..=n[1] {
            for i in 0..=n[0] {
                let g = Vec3::new(
                    size[0] * i as f64 / n[0] as f64,
                    size[1] * j as f64 / n[1] as f64,
                    size[2] * k as f64 / n[2] as f64,
                );
                grid.push(g);
                let interior = i > 0 && i < n[0] && j > 0 && j < n[1] && k > 0 && k < n[2];
                let mut x = g;
                if interior && distort > 0.0 {
                    let h = [size[0] / n[0] as f64, size[1] / n[1] as f64, size[2] / n[2] as f64];
                    x.x += (2.0 * rng.next_f64() - 1.0) * distort * h[0];
                    x.y += (2.0 * rng.next_f64() - 1.0) * distort * h[1];
                    x.z += (2.0 * rng.next_f64() - 1.0) * distort * h[2];
                }
                nodes.push(x);
            }
        }
    }
    const PERMS: [[usize; 3]; 6] = [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]];
    let mut cells = Vec::new();
    for k in 0..n[2] {
        for j in 0..n[1] {
            for i in 0..n[0] {
                let c = |b: usize| id(i + (b & 1), j + ((b >> 1) & 1), k + ((b >> 2) & 1));
                for p in PERMS {
                    let e = [1usize, 2, 4];
                    let mut t = [c(0), c(e[p[0]]), c(e[p[0]] | e[p[1]]), c(7)];
                    if det(grid[t[0]], grid[t[1]], grid[t[2]], grid[t[3]]) < 0.0 {
                        t.swap(1, 2);
                    }
                    assert!(det(nodes[t[0]], nodes[t[1]], nodes[t[2]], nodes[t[3]]) > 0.0, "distortion inverted an element");
                    cells.extend_from_slice(&t);
                }
            }
        }
    }
    let vertices = nodes.len();
    Mesh { order: Order::T4, nodes, cells, size, vertices }
}

/// The T10 mesh on the same vertices: one node per unique edge at its midpoint (C3D10 order); interior mid-nodes
/// (a midpoint strictly inside the box) moved by up to `curve` of the smallest spacing per coordinate when `curve` > 0.
pub fn to_t10(m: &Mesh, curve: f64, hmin: f64, seed: u64) -> Mesh {
    let mut rng = SplitMix64::new(seed);
    let mut nodes = m.nodes.clone();
    let mut edges: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    let mut cells = Vec::new();
    for e in 0..m.elements() {
        let c = m.cell(e).to_vec();
        cells.extend_from_slice(&c);
        for &(a, b) in T10_EDGES.iter() {
            let key = (c[a].min(c[b]), c[a].max(c[b]));
            let idx = *edges.entry(key).or_insert_with(|| {
                let mut x = (m.nodes[key.0] + m.nodes[key.1]) * 0.5;
                if curve > 0.0 && !m.on_boundary(x) {
                    x.x += (2.0 * rng.next_f64() - 1.0) * curve * hmin;
                    x.y += (2.0 * rng.next_f64() - 1.0) * curve * hmin;
                    x.z += (2.0 * rng.next_f64() - 1.0) * curve * hmin;
                }
                nodes.push(x);
                nodes.len() - 1
            });
            cells.push(idx);
        }
    }
    Mesh { order: Order::T10, nodes, cells, size: m.size, vertices: m.vertices }
}

/// Read entry (i, j) of a SymCsr (0 when not stored).
pub fn entry(k: &SymCsr, i: usize, j: usize) -> f64 {
    let (r, c) = if i <= j { (i, j) } else { (j, i) };
    let (cols, vals) = k.row(r);
    match cols.binary_search(&c) {
        Ok(p) => vals[p],
        Err(_) => 0.0,
    }
}

/// Solve K u = f with `fixed[dof] = Some(value)` prescribed: K_ff u_f = f_f − K_fp u_p on the envelope road. Returns the
/// full u, and when `pcg` the PCG Jacobi3 solution of the same reduced system (its free DOFs must come in whole nodes).
pub fn solve_dirichlet(k: &SymCsr, fixed: &[Option<f64>], f: &[f64], pcg: bool) -> (Vec<f64>, Option<Vec<f64>>) {
    let n = k.n();
    let mut map = vec![usize::MAX; n];
    let mut free = Vec::new();
    for d in 0..n {
        if fixed[d].is_none() {
            map[d] = free.len();
            free.push(d);
        }
    }
    let up: Vec<f64> = (0..n).map(|d| fixed[d].unwrap_or(0.0)).collect();
    let mut y = vec![0.0; n];
    k.mul(&up, &mut y).unwrap();
    let rhs: Vec<f64> = free.iter().map(|&d| f[d] - y[d]).collect();
    let mut t = Vec::new();
    for &r in &free {
        let (cols, vals) = k.row(r);
        for (&c, &v) in cols.iter().zip(vals) {
            if map[c] != usize::MAX {
                t.push((map[r], map[c], v));
            }
        }
    }
    let kff = SymCsr::from_triplets(free.len(), &t, usize::MAX).unwrap();
    let fac = EnvelopeFactor::factor(&kff, usize::MAX).unwrap();
    let sol = fac.solve(&kff, &rhs, usize::MAX).unwrap();
    let mut u = up.clone();
    for (i, &d) in free.iter().enumerate() {
        u[d] = sol.x[i];
    }
    let pc = if pcg {
        let p = Pcg { precond: Precond::Jacobi3, rel_tol: 1e-14, max_iter: 20_000 };
        let s = solve_pcg(&kff, &rhs, &p, usize::MAX).unwrap();
        let mut v = up;
        for (i, &d) in free.iter().enumerate() {
            v[d] = s.x[i];
        }
        Some(v)
    } else {
        None
    };
    (u, pc)
}

/// S235 from material_core's builtin library (E 210000 MPa, nu 0.3, EN 1993-1-1 §3.2.6).
pub fn s235() -> Material {
    Library::builtin().get("steel-s235").unwrap().clone()
}

/// An isotropic fixture (MPa), its figures labelled by `source`.
pub fn iso(e: f64, nu: f64, source: &'static str) -> Material {
    let s = |v: f64, u: Unit| Sourced::new(v, u, Basis::Typical, source, Provenance::Recalled).ok();
    Material {
        id: "iso-fixture".into(),
        model: Model::Isotropic(Isotropic { young: s(e, Unit::MPa), poisson: s(nu, Unit::One), ..Isotropic::default() }),
    }
}

/// max |a − b| / max |b|.
pub fn rel_vec(a: &[f64], b: &[f64]) -> f64 {
    let scale = b.iter().fold(0.0f64, |m, x| m.max(x.abs()));
    a.iter().zip(b).fold(0.0f64, |m, (x, y)| m.max((x - y).abs())) / scale
}

/// D ε.
pub fn d_times(d: &Voigt6, e: &[f64; 6]) -> [f64; 6] {
    let mut s = [0.0; 6];
    for r in 0..6 {
        s[r] = (0..6).map(|m| d[r][m] * e[m]).sum();
    }
    s
}

/// The engineering strain of the linear field u = a + G x: (G_xx, G_yy, G_zz, G_yz + G_zy, G_zx + G_xz, G_xy + G_yx),
/// with g[i][j] = ∂u_i / ∂x_j.
pub fn strain_of(g: &[[f64; 3]; 3]) -> [f64; 6] {
    [g[0][0], g[1][1], g[2][2], g[1][2] + g[2][1], g[2][0] + g[0][2], g[0][1] + g[1][0]]
}

pub fn linear(a: Vec3, g: &[[f64; 3]; 3], x: Vec3) -> Vec3 {
    let c = [x.x, x.y, x.z];
    let r = |i: usize| (0..3).map(|j| g[i][j] * c[j]).sum::<f64>();
    Vec3::new(a.x + r(0), a.y + r(1), a.z + r(2))
}
