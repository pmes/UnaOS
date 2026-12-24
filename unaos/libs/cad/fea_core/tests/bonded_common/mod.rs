// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! FEA-MULTIMATERIAL (SR1586): hand-built conforming meshes of several bodies: a grid of cells, each split into the six
//! Kuhn tetrahedra (the split conforms across cells, so across bodies too), T10 by one mid node per edge in the grid's own
//! space, then mapped (the identity for boxes, polar for rings: every mid node ON its cylinder). Each cell belongs to one
//! body; a body's boundary triangles are tagged with its own brep body's face Ids by the surface they lie on, and a face
//! two bodies' triangles share is glued.
#![allow(dead_code)]

use fea_core::bonded::{BondedBody, BondedStudy};
use fea_core::{Id, T10_EDGES, T10_FACES, VolMesh};
use geom_core::{Tol, Vec3};
use material_core::{Library, Material, Process};
use sketch_core::Profile;
use std::collections::BTreeMap;
use volmesh_core::{BoundaryTri, Frame, MeshParams, Sweep, mesh_sweep};

pub const T: Tol = Tol::DEFAULT;

pub struct Pieces {
    pub mesh: Vec<VolMesh>,
    pub nodes: Vec<Vec<u32>>,
    pub glued: Vec<Vec<(Id, usize)>>,
    pub total: usize,
}

pub fn lib(id: &str) -> Material {
    Library::builtin().get(id).unwrap().clone()
}

/// `n` equal steps from a to b, both ends included.
pub fn steps(a: f64, b: f64, n: usize) -> Vec<f64> {
    (0..=n).map(|i| if i == n { b } else { a + (b - a) * i as f64 / n as f64 }).collect()
}

/// `p` extruded from z0 to z1: its brep body on a throwaway mesh.
pub fn body(p: &Profile, z0: f64, z1: f64) -> VolMesh {
    let sw = Sweep::Extrude { profile: p, frame: Frame::WORLD.moved(Vec3::new(0.0, 0.0, z0)), dir: Vec3::Z, length: z1 - z0 };
    mesh_sweep(&sw, &MeshParams { h: 4.0, max_elements: 10_000_000 }, T).expect("the body").mesh
}

pub fn boxb(lo: [f64; 3], hi: [f64; 3]) -> VolMesh {
    let p = Profile { outer: super::bench::lines(&[(lo[0], lo[1]), (hi[0], lo[1]), (hi[0], hi[1]), (lo[0], hi[1])]), holes: vec![] };
    body(&p, lo[2], hi[2])
}

/// No body's: the cell is left out.
pub const NONE: usize = usize::MAX;

/// The grid xs x ys x zs, each cell of the body `of(centre)` ([`NONE`]: empty), mapped by `map`.
pub fn pieces(bodies: Vec<VolMesh>, grid: [&[f64]; 3], of: impl Fn(Vec3) -> usize, map: impl Fn(Vec3) -> Vec3) -> Pieces {
    let [xs, ys, zs] = grid;
    let (nx, ny) = (xs.len(), ys.len());
    let id = |i: usize, j: usize, k: usize| i + nx * (j + ny * k);
    let mut raw: Vec<Vec3> = Vec::new();
    for &z in zs {
        for &y in ys {
            raw.extend(xs.iter().map(|&x| Vec3::new(x, y, z)));
        }
    }
    let mut mids: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    let mut cells: Vec<Vec<[usize; 10]>> = vec![Vec::new(); bodies.len()];
    for k in 0..zs.len() - 1 {
        for j in 0..ny - 1 {
            for i in 0..nx - 1 {
                let c = |b: usize| id(i + (b & 1), j + ((b >> 1) & 1), k + ((b >> 2) & 1));
                let b = of((raw[c(0)] + raw[c(7)]) * 0.5);
                if b == NONE {
                    continue;
                }
                for p in [[1usize, 2, 4], [1, 4, 2], [2, 1, 4], [2, 4, 1], [4, 1, 2], [4, 2, 1]] {
                    let mut t = [c(0), c(p[0]), c(p[0] | p[1]), c(7)];
                    if (raw[t[1]] - raw[t[0]]).dot((raw[t[2]] - raw[t[0]]).cross(raw[t[3]] - raw[t[0]])) < 0.0 {
                        t.swap(1, 2);
                    }
                    let mut e = [0usize; 10];
                    e[..4].copy_from_slice(&t);
                    for (s, &(a, z)) in T10_EDGES.iter().enumerate() {
                        let key = (t[a].min(t[z]), t[a].max(t[z]));
                        e[4 + s] = *mids.entry(key).or_insert_with(|| {
                            let m = (raw[key.0] + raw[key.1]) * 0.5;
                            raw.push(m);
                            raw.len() - 1
                        });
                    }
                    cells[b].push(e);
                }
            }
        }
    }
    let pos: Vec<Vec3> = raw.iter().map(|&x| map(x)).collect();
    // A map that brings two sides of the grid together (a whole turn) makes one node of each two that meet.
    let mut first: BTreeMap<[i64; 3], usize> = BTreeMap::new();
    let one: Vec<usize> = pos.iter().enumerate().map(|(i, x)| *first.entry([x.x, x.y, x.z].map(|v| (v * 1e7).round() as i64)).or_insert(i)).collect();
    cells.iter_mut().flatten().flatten().for_each(|n| *n = one[*n]);
    // Every body's own faces: a triangle one of its elements alone holds.
    let mut sides: Vec<BTreeMap<[usize; 3], (usize, [usize; 6], u32)>> = Vec::new();
    for cs in &cells {
        let mut m: BTreeMap<[usize; 3], (usize, [usize; 6], u32)> = BTreeMap::new();
        for (e, c) in cs.iter().enumerate() {
            for f in T10_FACES {
                let g = f.map(|l| c[l]);
                let mut key = [g[0], g[1], g[2]];
                key.sort();
                m.entry(key).or_insert((0, g, e as u32)).0 += 1;
            }
        }
        m.retain(|_, v| v.0 == 1);
        sides.push(m);
    }
    let mut out = Pieces { mesh: vec![], nodes: vec![], glued: vec![], total: pos.len() };
    for (b, mut m) in bodies.into_iter().enumerate() {
        let mut map: BTreeMap<usize, u32> = BTreeMap::new();
        let mut order = Vec::new();
        for slot in [0..4, 4..10] {
            for c in &cells[b] {
                for &g in &c[slot.clone()] {
                    map.entry(g).or_insert_with(|| {
                        order.push(g as u32);
                        order.len() as u32 - 1
                    });
                }
            }
        }
        m.corners = cells[b].iter().flat_map(|c| c[..4].iter()).map(|g| map[g]).max().unwrap() + 1;
        m.nodes = order.iter().map(|&g| pos[g as usize]).collect();
        m.tets = cells[b].iter().map(|c| c.map(|g| map[&g])).collect();
        m.boundary.clear();
        let mut glued: Vec<(Id, usize)> = Vec::new();
        for (key, (_, g, e)) in &sides[b] {
            let face = m.body.faces.iter().find(|f| g.iter().all(|&i| f.surface.distance(pos[i]) < 1e-9)).expect("a face under the triangle").id;
            if let Some(o) = (0..sides.len()).find(|&o| o != b && sides[o].contains_key(key)) {
                if !glued.contains(&(face, o)) {
                    glued.push((face, o));
                }
            }
            m.boundary.push(BoundaryTri { nodes: g.map(|i| map[&i]), element: *e, face, src: None });
        }
        out.mesh.push(m);
        out.nodes.push(order);
        out.glued.push(glued);
    }
    out
}

impl Pieces {
    pub fn study<'a>(&'a self, mats: &[&'a Material]) -> BondedStudy<'a> {
        let bodies = (0..self.mesh.len())
            .map(|i| BondedBody { mesh: &self.mesh[i], nodes: &self.nodes[i], glued: &self.glued[i], material: mats[i], build: None, process: Process::Solid })
            .collect();
        let s = BondedStudy::new(bodies, T);
        // THE MACHINE RULE: a dev solve stays under 10,000 DOF.
        println!("{} bodies, {} DOF", self.mesh.len(), 3 * self.total);
        assert!(3 * self.total <= 10_000 || !cfg!(debug_assertions));
        s
    }
    /// The nodes both bodies hold: (its number on `i`, its number on `j`).
    pub fn shared(&self, i: usize, j: usize) -> Vec<(usize, usize)> {
        let at: BTreeMap<u32, usize> = self.nodes[j].iter().enumerate().map(|(k, &g)| (g, k)).collect();
        self.nodes[i].iter().enumerate().filter_map(|(k, g)| at.get(g).map(|&l| (k, l))).collect()
    }
}
