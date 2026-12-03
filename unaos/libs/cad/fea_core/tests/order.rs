// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGFEAELEMENT (LEDGER SR1330), MEASURE condition (a): the seam with volmesh_core. The C3D10 node order and the
//! outward 6-node face order are written out here as LITERALS. volmesh_core (arc A4) pins the same literals in its own
//! test, so a drift on either side reds on that side.
//!
//! C3D10 (Abaqus Analysis User's Guide, "Three-dimensional solid element library", the 10-node tetrahedron): corners
//! 0..3, mid-edge nodes 4:(0,1) 5:(1,2) 6:(2,0) 7:(0,3) 8:(1,3) 9:(2,3). A boundary triangle runs counter-clockwise
//! seen from OUTSIDE, corners 0, 1, 2 then mid-edge 3:(0,1) 4:(1,2) 5:(2,0).

use fea_core::{Order, T4_FACES, T10_EDGES, T10_FACES, shape};
use geom_core::Vec3;

const EDGES: [(usize, usize); 6] = [(0, 1), (1, 2), (2, 0), (0, 3), (1, 3), (2, 3)];
const FACES10: [[usize; 6]; 4] = [[0, 2, 1, 6, 5, 4], [0, 1, 3, 4, 8, 7], [1, 2, 3, 5, 9, 8], [0, 3, 2, 7, 9, 6]];
const FACES4: [[usize; 3]; 4] = [[0, 2, 1], [0, 1, 3], [1, 2, 3], [0, 3, 2]];

/// The hand-built reference T10 in C3D10 order.
fn element() -> [Vec3; 10] {
    [
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(1.0, 0.0, 0.0),
        Vec3::new(0.0, 1.0, 0.0),
        Vec3::new(0.0, 0.0, 1.0),
        Vec3::new(0.5, 0.0, 0.0),
        Vec3::new(0.5, 0.5, 0.0),
        Vec3::new(0.0, 0.5, 0.0),
        Vec3::new(0.0, 0.0, 0.5),
        Vec3::new(0.5, 0.0, 0.5),
        Vec3::new(0.0, 0.5, 0.5),
    ]
}

#[test]
fn c3d10_node_and_face_order_are_the_literals() {
    assert_eq!(T10_EDGES, EDGES);
    assert_eq!(T10_FACES, FACES10);
    assert_eq!(T4_FACES, FACES4);
    let x = element();
    // On the reference element ξ = x, so N_k at node j is δ_kj exactly when the order is the C3D10 order.
    for j in 0..10 {
        let s = shape(Order::T10, [x[j].x, x[j].y, x[j].z]);
        for k in 0..10 {
            assert_eq!(s.n[k], if j == k { 1.0 } else { 0.0 }, "N_{} at node {}", k, j);
        }
    }
    let centroid = (x[0] + x[1] + x[2] + x[3]) * 0.25;
    for f in FACES10 {
        // Outward: the right-hand normal of the corners points away from the element centroid.
        let n = (x[f[1]] - x[f[0]]).cross(x[f[2]] - x[f[0]]);
        let c = (x[f[0]] + x[f[1]] + x[f[2]]) * (1.0 / 3.0);
        assert!(n.dot(c - centroid) > 0.0, "face {:?} is not outward", f);
        // Face mid-nodes 3:(0,1) 4:(1,2) 5:(2,0) in the face's own numbering.
        for (m, (a, b)) in [(3, (0, 1)), (4, (1, 2)), (5, (2, 0))] {
            assert_eq!(x[f[m]], (x[f[a]] + x[f[b]]) * 0.5, "face {:?} mid {}", f, m);
        }
    }
}
