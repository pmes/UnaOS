//! Mesh statistics a caller can print: counts, the smallest 2D angle, the dihedral angles of the corner
//! tetrahedra, and the volumes (the curved T10 sum, the straight corner sum, the replayed body's exact volume).

use crate::{Tri2, VolMesh};
use core::f64::consts::PI;
use core::fmt;
use geom_core::Vec3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stats {
    /// Every node (corners and mid-edge nodes).
    pub nodes: u32,
    pub corners: u32,
    /// 10-node tetrahedra.
    pub elements: u32,
    /// 6-node boundary triangles.
    pub boundary: u32,
    pub min_angle_2d_deg: f64,
    pub min_dihedral_deg: f64,
    pub max_dihedral_deg: f64,
    /// The sum of the curved elements' volumes (exact for each element's quadratic map).
    pub volume: f64,
    /// The sum of the corner tetrahedra's volumes.
    pub volume_linear: f64,
    /// brep_core's closed-form volume of the replayed body.
    pub body_volume: f64,
}

/// The six dihedral angles of a tetrahedron (radians), at edges (0,1), (1,2), (2,0), (0,3), (1,3), (2,3).
pub(crate) fn dihedrals(p: [Vec3; 4]) -> [f64; 6] {
    // The outward unit normal of the face opposite corner k.
    let normal = |k: usize| {
        let f = [[1, 2, 3], [0, 2, 3], [0, 1, 3], [0, 1, 2]][k];
        let (a, b, c) = (p[f[0]], p[f[1]], p[f[2]]);
        let mut n = (b - a).cross(c - a);
        if n.dot(p[k] - a) > 0.0 {
            n = -n;
        }
        let m = n.mag();
        if m > 0.0 { n / m } else { n }
    };
    let ns = [normal(0), normal(1), normal(2), normal(3)];
    // The edge (i, j) is shared by the faces opposite the other two corners.
    let pairs = [(0, 1), (1, 2), (2, 0), (0, 3), (1, 3), (2, 3)];
    let mut out = [0.0; 6];
    for (k, &(i, j)) in pairs.iter().enumerate() {
        let others: [usize; 2] = {
            let mut o = [0; 2];
            let mut n = 0;
            for c in 0..4 {
                if c != i && c != j {
                    o[n] = c;
                    n += 1;
                }
            }
            o
        };
        let c = ns[others[0]].dot(ns[others[1]]).clamp(-1.0, 1.0);
        out[k] = PI - libm::acos(c);
    }
    out
}

pub(crate) fn measure(mesh: &VolMesh, plane: &Tri2, vols: &[f64], body_volume: f64) -> Stats {
    let (mut dmin, mut dmax, mut vlin) = (PI, 0.0f64, 0.0);
    for t in &mesh.tets {
        let p = [mesh.nodes[t[0] as usize], mesh.nodes[t[1] as usize], mesh.nodes[t[2] as usize], mesh.nodes[t[3] as usize]];
        vlin += (p[1] - p[0]).dot((p[2] - p[0]).cross(p[3] - p[0])) / 6.0;
        for d in dihedrals(p) {
            dmin = dmin.min(d);
            dmax = dmax.max(d);
        }
    }
    Stats {
        nodes: mesh.nodes.len() as u32,
        corners: mesh.corners,
        elements: mesh.tets.len() as u32,
        boundary: mesh.boundary.len() as u32,
        min_angle_2d_deg: plane.min_angle_deg,
        min_dihedral_deg: dmin.to_degrees(),
        max_dihedral_deg: dmax.to_degrees(),
        volume: vols.iter().sum(),
        volume_linear: vlin,
        body_volume,
    }
}

impl fmt::Display for Stats {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "mesh: {} nodes ({} corners), {} T10, min 2D angle {:.2} deg, min dihedral {:.2} deg, volume {:.6} mm3 (body {:.6})",
            self.nodes, self.corners, self.elements, self.min_angle_2d_deg, self.min_dihedral_deg, self.volume, self.body_volume
        )
    }
}
