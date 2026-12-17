// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! Shape functions in volume coordinates L0 = 1 − ξ − η − ζ, L1 = ξ, L2 = η, L3 = ζ (Zienkiewicz, Taylor & Zhu, The
//! Finite Element Method: Its Basis and Fundamentals, 6th ed., §6.5).
//!
//! * T4: N_i = L_i.
//! * T10, the C3D10 node order (the order volmesh_core emits; tests/order.rs pins it by literal arrays): corners
//!   N_i = L_i (2 L_i − 1), i = 0..3; mid-edge N_k = 4 L_a L_b for (a, b) = [`T10_EDGES`][k − 4].
//! * Faces: Tri3 (linear) and Tri6 in area coordinates L0 = 1 − s − t, L1 = s, L2 = t, corners 0, 1, 2 then mid-edge
//!   3:(0,1) 4:(1,2) 5:(2,0); a face's nodes ordered counter-clockwise seen from OUTSIDE (the right-hand normal points
//!   out), which is how [`T4_FACES`] / [`T10_FACES`] list them for a positively oriented element.

/// The element order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    /// 4-node linear tetrahedron (constant strain).
    T4,
    /// 10-node quadratic tetrahedron (linear strain), C3D10 node order.
    T10,
}

impl Order {
    /// Nodes per element.
    pub fn nodes(self) -> usize {
        match self {
            Order::T4 => 4,
            Order::T10 => 10,
        }
    }
}

/// The corner pair of each T10 mid-edge node 4..9 (C3D10).
pub const T10_EDGES: [(usize, usize); 6] = [(0, 1), (1, 2), (2, 0), (0, 3), (1, 3), (2, 3)];

/// The four faces of a positively oriented T4, each counter-clockwise seen from outside (opposite node 3, 2, 0, 1).
pub const T4_FACES: [[usize; 3]; 4] = [[0, 2, 1], [0, 1, 3], [1, 2, 3], [0, 3, 2]];

/// The four faces of a positively oriented T10 as 6-node faces: the T4 corners, then the mid-edge nodes of the face's
/// edges (0,1), (1,2), (2,0) in the face's own numbering.
pub const T10_FACES: [[usize; 6]; 4] = [[0, 2, 1, 6, 5, 4], [0, 1, 3, 4, 8, 7], [1, 2, 3, 5, 9, 8], [0, 3, 2, 7, 9, 6]];

/// Shape function values and their derivatives with respect to (ξ, η, ζ); the first `count` entries are used.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub n: [f64; 10],
    pub dn: [[f64; 3]; 10],
    pub count: usize,
}

/// ∂L_i / ∂(ξ, η, ζ).
const DL: [[f64; 3]; 4] = [[-1.0, -1.0, -1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

/// The shape functions of `order` at natural coordinates `xi` = (ξ, η, ζ).
pub fn shape(order: Order, xi: [f64; 3]) -> Shape {
    let l = [1.0 - xi[0] - xi[1] - xi[2], xi[0], xi[1], xi[2]];
    let mut s = Shape { n: [0.0; 10], dn: [[0.0; 3]; 10], count: order.nodes() };
    match order {
        Order::T4 => {
            for i in 0..4 {
                s.n[i] = l[i];
                s.dn[i] = DL[i];
            }
        }
        Order::T10 => {
            for i in 0..4 {
                s.n[i] = l[i] * (2.0 * l[i] - 1.0);
                let g = 4.0 * l[i] - 1.0;
                s.dn[i] = [g * DL[i][0], g * DL[i][1], g * DL[i][2]];
            }
            for (k, &(a, b)) in T10_EDGES.iter().enumerate() {
                s.n[4 + k] = 4.0 * l[a] * l[b];
                for j in 0..3 {
                    s.dn[4 + k][j] = 4.0 * (l[b] * DL[a][j] + l[a] * DL[b][j]);
                }
            }
        }
    }
    s
}

/// The face shape functions at area coordinates (s, t) and their derivatives with respect to (s, t): `quadratic` false
/// is the 3-node face (entries 0..3), true the 6-node face (entries 0..6).
pub fn face_shape(quadratic: bool, st: [f64; 2]) -> ([f64; 6], [[f64; 2]; 6]) {
    let l = [1.0 - st[0] - st[1], st[0], st[1]];
    const D: [[f64; 2]; 3] = [[-1.0, -1.0], [1.0, 0.0], [0.0, 1.0]];
    let mut n = [0.0; 6];
    let mut dn = [[0.0; 2]; 6];
    if !quadratic {
        for i in 0..3 {
            n[i] = l[i];
            dn[i] = D[i];
        }
        return (n, dn);
    }
    for i in 0..3 {
        n[i] = l[i] * (2.0 * l[i] - 1.0);
        let g = 4.0 * l[i] - 1.0;
        dn[i] = [g * D[i][0], g * D[i][1]];
    }
    const E: [(usize, usize); 3] = [(0, 1), (1, 2), (2, 0)];
    for (k, &(a, b)) in E.iter().enumerate() {
        n[3 + k] = 4.0 * l[a] * l[b];
        for j in 0..2 {
            dn[3 + k][j] = 4.0 * (l[b] * D[a][j] + l[a] * D[b][j]);
        }
    }
    (n, dn)
}
