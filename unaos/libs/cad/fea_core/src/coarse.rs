// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! MESH TOO COARSE (VUGFEAESTIMATE, LEDGER SR1335; plan §3.3): read from the mesh alone, the brep face Names its boundary
//! triangles carry, never from the brep. A FLAG with its numbers, not a refusal: SR1333 measured the Kirsch Kt −13.4 /
//! −6.5 / −3.6 % low at 2 / 3 / 4 element edges per quarter circle; at 4 the study's own Richardson estimate on the factor
//! of safety brackets the error (the arc's design: e 4.6 % against the true 3.6 %), so a refusal would withhold a result
//! whose uncertainty is printed beside it.
//!
//! Two measures per named face (six-node boundary triangles, whatever the study's order):
//! * ACROSS: the face's dominant normal n̄ (the top eigenvector of Σ area · n nᵀ over its triangles, geom_core
//!   `jacobi_sym`); the directions d ⟂ n̄ perpendicular to the face's own boundary edges; the narrowest extent of the face's
//!   nodes over those d (an over-estimate when the true minimum lies across a hull chord that is no boundary edge:
//!   lenient, never strict); then `have` = the fewest element edges (the face's corner-edge graph, breadth first) from the
//!   nodes within `Tol.lin` of the low extreme along d to those within `Tol.lin` of the high one.
//! * PER QUARTER TURN, for a curved face (a node more than `Tol.lin` off its first triangle's plane): the angle one element
//!   edge subtends from its own three nodes, φ = 4 atan(2 s / c), c the chord and s the mid node's distance from the chord
//!   midpoint (exact for an edge on a circle: volmesh_core places mid nodes by the sweep map at the parametric midpoint, so
//!   a circumferential edge is a true arc; an edge in another direction has the smaller normal curvature), and `have` =
//!   (π/2) / φ_max. Flagged when φ_max > (π/2) / want + `Tol.ang`.

use alloc::collections::{BTreeMap, VecDeque};
use alloc::vec;
use alloc::vec::Vec;

use geom_core::Vec3;
use geom_core::linalg::jacobi_sym;
use volmesh_core::{BoundaryTri, Id};

use crate::FeaError;
use crate::study::Study;
use crate::support::plane_deviation;

/// Which measure a face fails.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Measure {
    /// Element edges across the face's smallest extent.
    Across,
    /// Element edges per quarter turn of a curved face.
    PerQuarterTurn,
}

/// A face meshed more coarsely than the caller asked: `have` against `want`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeshTooCoarse {
    /// The body face (VUGSTUDYNAMES, SR1364: its Id on the mesh's body; `VolMesh::face_ref` spells it).
    pub face: Id,
    pub measure: Measure,
    pub have: f64,
    pub want: f64,
}

/// The coarse-mesh flags of the study's mesh at the study's `min_across` and `min_per_quarter`, faces in the order they
/// first appear on the boundary, Across before PerQuarterTurn. A threshold of 0 never flags.
pub fn coarse(s: &Study) -> Result<Vec<MeshTooCoarse>, FeaError> {
    let m = s.mesh;
    let tol = s.tol;
    for (i, x) in m.nodes.iter().enumerate() {
        if !x.is_finite() {
            return Err(FeaError::NonFinite { what: "node", index: i });
        }
    }
    for (t, b) in m.boundary.iter().enumerate() {
        if let Some(&n) = b.nodes.iter().find(|&&n| n as usize >= m.nodes.len()) {
            return Err(FeaError::NodeOutOfRange { element: b.element as usize, slot: t, node: n as usize, nodes: m.nodes.len() });
        }
    }
    let mut names: Vec<Id> = Vec::new();
    for b in &m.boundary {
        if !names.contains(&b.face) {
            names.push(b.face);
        }
    }
    let x = |i: u32| m.nodes[i as usize];
    let mut out = Vec::new();
    for name in names {
        let tris: Vec<&BoundaryTri> = m.boundary.iter().filter(|b| b.face == name).collect();
        // Across.
        if s.min_across > 0 {
            if let Some(hops) = across(&m.nodes, &tris, tol.lin) {
                if hops < s.min_across {
                    out.push(MeshTooCoarse { face: name, measure: Measure::Across, have: hops as f64, want: s.min_across as f64 });
                }
            }
        }
        // Per quarter turn, curved faces only.
        if s.min_per_quarter > 0 {
            let lists: Vec<Vec<usize>> = tris.iter().map(|t| t.nodes.iter().map(|&n| n as usize).collect()).collect();
            let refs: Vec<&[usize]> = lists.iter().map(|v| &v[..]).collect();
            let (_, dev) = plane_deviation(&m.nodes, &refs);
            if dev > tol.lin {
                let mut phi = 0.0f64;
                for t in &tris {
                    for k in 0..3 {
                        let (a, b, mm) = (x(t.nodes[k]), x(t.nodes[(k + 1) % 3]), x(t.nodes[3 + k]));
                        let c = a.dist(b);
                        if c > 0.0 {
                            phi = phi.max(4.0 * libm::atan(2.0 * mm.dist((a + b) * 0.5) / c));
                        }
                    }
                }
                let quarter = core::f64::consts::FRAC_PI_2;
                if phi > quarter / s.min_per_quarter as f64 + tol.ang {
                    out.push(MeshTooCoarse { face: name, measure: Measure::PerQuarterTurn, have: quarter / phi, want: s.min_per_quarter as f64 });
                }
            }
        }
    }
    Ok(out)
}

/// SAFETY-OTHER-CORNER (SR1589): the narrowest width (mm) of body face `f` of the mesh, `across`'s own direction; infinite
/// for a face with no usable boundary edge (a closed one).
pub(crate) fn width(m: &volmesh_core::VolMesh, f: Id, lin: f64) -> f64 {
    let tris: Vec<&BoundaryTri> = m.boundary.iter().filter(|b| b.face == f).collect();
    narrowest(&m.nodes, &tris, lin).map_or(f64::INFINITY, |(w, _)| w)
}

/// The direction in the face's mean plane, across one of its boundary edges, in which it is narrowest, and that width.
fn narrowest(nodes: &[Vec3], tris: &[&BoundaryTri], lin: f64) -> Option<(f64, Vec3)> {
    let x = |i: u32| nodes[i as usize];
    let mut nn = [0.0f64; 9];
    for t in tris {
        let v = (x(t.nodes[1]) - x(t.nodes[0])).cross(x(t.nodes[2]) - x(t.nodes[0]));
        let a = v.mag();
        if !(a > 0.0) {
            continue;
        }
        let u = [v.x / a, v.y / a, v.z / a];
        for i in 0..3 {
            for j in 0..3 {
                nn[3 * i + j] += a * u[i] * u[j];
            }
        }
    }
    let (_, ve) = jacobi_sym(&nn, 3);
    let nbar = Vec3::new(ve[2], ve[5], ve[8]);
    let mut count: BTreeMap<(u32, u32), usize> = BTreeMap::new();
    for t in tris {
        for k in 0..3 {
            let (a, b) = (t.nodes[k], t.nodes[(k + 1) % 3]);
            *count.entry((a.min(b), a.max(b))).or_default() += 1;
        }
    }
    let mut corners: Vec<u32> = tris.iter().flat_map(|t| t.nodes[..3].iter().copied()).collect();
    corners.sort_unstable();
    corners.dedup();
    let extent = |d: Vec3| corners.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &i| (lo.min(x(i).dot(d)), hi.max(x(i).dot(d))));
    let mut best: Option<(f64, Vec3)> = None;
    for (&(a, b), &c) in &count {
        if c != 1 {
            continue;
        }
        let e = x(b) - x(a);
        let ep = e - nbar * e.dot(nbar);
        let l = ep.mag();
        if !(l > lin) {
            continue;
        }
        let d = nbar.cross(ep * (1.0 / l));
        let (lo, hi) = extent(d);
        if best.map_or(true, |(w, _)| hi - lo < w) {
            best = Some((hi - lo, d));
        }
    }
    best
}

/// The fewest element edges across the face's narrowest extent (None for a face with no usable boundary edge).
fn across(nodes: &[Vec3], tris: &[&BoundaryTri], lin: f64) -> Option<usize> {
    let x = |i: u32| nodes[i as usize];
    let mut count: BTreeMap<(u32, u32), usize> = BTreeMap::new();
    for t in tris {
        for k in 0..3 {
            let (a, b) = (t.nodes[k], t.nodes[(k + 1) % 3]);
            *count.entry((a.min(b), a.max(b))).or_default() += 1;
        }
    }
    let mut corners: Vec<u32> = tris.iter().flat_map(|t| t.nodes[..3].iter().copied()).collect();
    corners.sort_unstable();
    corners.dedup();
    let extent = |d: Vec3| corners.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &i| (lo.min(x(i).dot(d)), hi.max(x(i).dot(d))));
    let (_, d) = narrowest(nodes, tris, lin)?;
    let (lo, hi) = extent(d);
    let mut adj: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for &(a, b) in count.keys() {
        adj.entry(a).or_default().push(b);
        adj.entry(b).or_default().push(a);
    }
    let index: BTreeMap<u32, usize> = corners.iter().enumerate().map(|(k, &n)| (n, k)).collect();
    let mut dist = vec![usize::MAX; corners.len()];
    let mut queue = VecDeque::new();
    for (k, &n) in corners.iter().enumerate() {
        if x(n).dot(d) <= lo + lin {
            dist[k] = 0;
            queue.push_back(n);
        }
    }
    while let Some(n) = queue.pop_front() {
        let dn = dist[index[&n]];
        for &j in &adj[&n] {
            let kj = index[&j];
            if dist[kj] == usize::MAX {
                dist[kj] = dn + 1;
                queue.push_back(j);
            }
        }
    }
    corners.iter().enumerate().filter(|&(_, &n)| x(n).dot(d) >= hi - lin).map(|(k, _)| dist[k]).min()
}
