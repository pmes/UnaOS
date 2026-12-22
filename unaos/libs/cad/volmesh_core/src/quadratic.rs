//! Quadratic elements: the 10-node tetrahedron and the 6-node triangle (node order in the crate doc), their
//! Jacobians, the element check, volume and area, and the mid-edge nodes of a swept mesh.
//!
//! Shape functions in barycentric coordinates: a corner N_i = L_i (2 L_i - 1), an edge node N_ij = 4 L_i L_j.

use crate::Refusal;
use crate::Tri2;
use crate::rule::{tet_points, tri_points};
use crate::sweep::{AXIS, Built, Map};
use alloc::collections::BTreeMap;
use alloc::vec::Vec;
use geom_core::{Vec2, Vec3};

/// The tetrahedron's edges in mid-node order: node 4 + k sits on `TET_EDGES[k]` (C3D10).
pub const TET_EDGES: [(usize, usize); 6] = [(0, 1), (1, 2), (2, 0), (0, 3), (1, 3), (2, 3)];
/// The triangle's edges in mid-node order: node 3 + k sits on `TRI_EDGES[k]` (STRI65).
pub const TRI_EDGES: [(usize, usize); 3] = [(0, 1), (1, 2), (2, 0)];

/// The local mid-node index of the tetrahedron edge (a, b), in either order.
pub fn tet_mid(a: usize, b: usize) -> usize {
    4 + TET_EDGES.iter().position(|&(i, j)| (i, j) == (a, b) || (i, j) == (b, a)).unwrap_or(0)
}

fn grad(l: [f64; 4]) -> [[f64; 3]; 10] {
    const DL: [[f64; 3]; 4] = [[-1.0, -1.0, -1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let mut g = [[0.0; 3]; 10];
    for i in 0..4 {
        for c in 0..3 {
            g[i][c] = (4.0 * l[i] - 1.0) * DL[i][c];
        }
    }
    for (k, &(i, j)) in TET_EDGES.iter().enumerate() {
        for c in 0..3 {
            g[4 + k][c] = 4.0 * (l[i] * DL[j][c] + l[j] * DL[i][c]);
        }
    }
    g
}

/// The Jacobian determinant of the 10-node map at barycentric point `l` (reference volume 1/6).
pub fn t10_det(x: &[Vec3; 10], l: [f64; 4]) -> f64 {
    let g = grad(l);
    let mut col = [Vec3::ZERO; 3];
    for n in 0..10 {
        for c in 0..3 {
            col[c] += x[n] * g[n][c];
        }
    }
    col[0].dot(col[1].cross(col[2]))
}

/// The element's volume: the 27-point rule over det J (exact: det J is a cubic polynomial).
pub fn t10_volume(x: &[Vec3; 10]) -> f64 {
    tet_points().iter().map(|&(l, w)| w * t10_det(x, l)).sum()
}

/// Check element `element`: det J > 0 at its four corners, at the 27 points of [`crate::rule::tet_points`] and
/// (MESH-QUADRIC, SR1522) at the solver's own points [`crate::rule::SOLVER_POINTS`], else [`Refusal::ElementInverted`];
/// returns its volume.
pub fn t10_check(element: u32, x: &[Vec3; 10]) -> Result<f64, Refusal> {
    let corners = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];
    for l in corners {
        if !(t10_det(x, l) > 0.0) {
            return Err(Refusal::ElementInverted { element });
        }
    }
    let mut v = 0.0;
    for (l, w) in tet_points() {
        let d = t10_det(x, l);
        if !(d > 0.0) {
            return Err(Refusal::ElementInverted { element });
        }
        v += w * d;
    }
    for l in crate::rule::SOLVER_POINTS {
        if !(t10_det(x, l) > 0.0) {
            return Err(Refusal::ElementInverted { element });
        }
    }
    Ok(v)
}

/// A T10's SCALED JACOBIAN: the least det J over its corners and every quadrature point of [`t10_check`]'s volume rule, over six
/// times its straight volume. 1 for a straight element, at or under 0 for an inverted one (-1 when even its corners are flat).
pub fn t10_scaled_jacobian(x: &[Vec3; 10]) -> f64 {
    let v6 = (x[1] - x[0]).dot((x[2] - x[0]).cross(x[3] - x[0]));
    if !(v6 > 0.0) {
        return -1.0;
    }
    let mut m = f64::INFINITY;
    for l in [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]] {
        m = m.min(t10_det(x, l));
    }
    for (l, _) in tet_points() {
        m = m.min(t10_det(x, l));
    }
    m / v6
}

/// The area of a 6-node triangle: the 9-point rule over |x_u x x_v| (exact for a flat triangle, whose area
/// element is a polynomial of degree 2; a curved one is approximated to the rule's error).
pub fn t6_area(x: &[Vec3; 6]) -> f64 {
    const DL: [[f64; 2]; 3] = [[-1.0, -1.0], [1.0, 0.0], [0.0, 1.0]];
    let mut a = 0.0;
    for (l, w) in tri_points() {
        let mut g = [[0.0; 2]; 6];
        for i in 0..3 {
            for c in 0..2 {
                g[i][c] = (4.0 * l[i] - 1.0) * DL[i][c];
            }
        }
        for (k, &(i, j)) in TRI_EDGES.iter().enumerate() {
            for c in 0..2 {
                g[3 + k][c] = 4.0 * (l[i] * DL[j][c] + l[j] * DL[i][c]);
            }
        }
        let (mut xu, mut xv) = (Vec3::ZERO, Vec3::ZERO);
        for n in 0..6 {
            xu += x[n] * g[n][0];
            xv += x[n] * g[n][1];
        }
        a += w * xu.cross(xv).mag();
    }
    a
}

/// The mid-edge nodes of a swept corner mesh, each the sweep map at its edge's PARAMETRIC midpoint (the curve
/// midpoint for a 2D boundary edge, the chord midpoint otherwise; the mean of the two layers, an axis node taking
/// the other node's), and every element checked. Returns (all node positions, the T10s, each element's volume).
pub(crate) fn complete(plane: &Tri2, map: &Map, built: &Built) -> Result<(Vec<Vec3>, Vec<[u32; 10]>, Vec<f64>), Refusal> {
    let mut bmid: BTreeMap<(u32, u32), Vec2> = BTreeMap::new();
    for e in &plane.boundary {
        bmid.insert((e.a.min(e.b), e.a.max(e.b)), e.mid);
    }
    let mut nodes = built.nodes.clone();
    let mut mids: BTreeMap<(u32, u32), u32> = BTreeMap::new();
    let mut tets = Vec::with_capacity(built.tets.len());
    let mut vols = Vec::with_capacity(built.tets.len());
    let nl = built.nl as f64;
    for (e, t4) in built.tets.iter().enumerate() {
        let k = built.tet_layer[e];
        // (2D node, sweep fraction or None on the axis) of each corner, in this prism's frame of layers.
        let par = |id: u32| -> (u32, Option<f64>) {
            let (p, layer) = built.info[id as usize];
            if layer == AXIS {
                (p, None)
            } else {
                (p, Some(if layer == k { k as f64 / nl } else { (k + 1) as f64 / nl }))
            }
        };
        let mut t = [0u32; 10];
        t[..4].copy_from_slice(t4);
        for (slot, &(a, b)) in TET_EDGES.iter().enumerate() {
            let (u, v) = (t4[a], t4[b]);
            let key = (u.min(v), u.max(v));
            let id = match mids.get(&key) {
                Some(&id) => id,
                None => {
                    let ((pu, su), (pv, sv)) = (par(u), par(v));
                    let s = match (su, sv) {
                        (Some(x), Some(y)) => 0.5 * (x + y),
                        (Some(x), None) | (None, Some(x)) => x,
                        (None, None) => k as f64 / nl,
                    };
                    let q = if pu == pv {
                        plane.nodes[pu as usize]
                    } else {
                        match bmid.get(&(pu.min(pv), pu.max(pv))) {
                            Some(&m) => m,
                            None => (plane.nodes[pu as usize] + plane.nodes[pv as usize]) * 0.5,
                        }
                    };
                    nodes.push(map.at(q, s));
                    let id = (nodes.len() - 1) as u32;
                    mids.insert(key, id);
                    id
                }
            };
            t[4 + slot] = id;
        }
        let x: [Vec3; 10] = core::array::from_fn(|i| nodes[t[i] as usize]);
        vols.push(t10_check(e as u32, &x)?);
        tets.push(t);
    }
    Ok((nodes, tets, vols))
}
