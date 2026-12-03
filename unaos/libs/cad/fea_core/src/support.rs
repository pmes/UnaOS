// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! Supports into per-node frames, the connectivity check and THE RIGID-MODE CHECK (plan §3.2, §3.3 `Unconstrained`).
//!
//! Each active node carries the unit directions its supports hold (Fixed: x, y, z; Roller: the face normal; Point: the
//! flagged axes), made orthonormal by Gram-Schmidt (a direction whose remainder is at most `Tol.ang` long is dependent).
//! The rigid-mode check projects the six rigid motions (three translations, three rotations about the centre c of the
//! active nodes' bounding box, rotations scaled by its diagonal L) onto every held (node, direction): row
//! [d, ((x − c) × d) / L]; G = Σ rowᵀ row is 6x6 and its eigenvectors (geom_core `jacobi_sym`) with an eigenvalue at
//! most `Tol.ang` times the largest span the motions the supports leave free (the threshold's reasoning is on
//! [`crate::free_modes`]).

use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

use geom_core::linalg::jacobi_sym;
use geom_core::{Mat3, Tol, Vec3};

use crate::FeaError;
use crate::study::{Active, Load, Study, Support};

/// A rigid motion the supports leave free.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FreeMode {
    /// Free to translate in every direction (three slides).
    TranslateAny,
    /// Free to slide in the plane normal to `normal` (two slides).
    SlidePlane { normal: Vec3 },
    /// Free to slide along `along`.
    Slide { along: Vec3 },
    /// Free to rotate about the axis along `axis` through `through` (mm).
    Rotate { axis: Vec3, through: Vec3 },
    /// Free to rotate about every axis through `through` (three rotations).
    RotateAny { through: Vec3 },
}

impl FreeMode {
    /// How many of the six rigid motions this names.
    pub fn count(&self) -> usize {
        match self {
            FreeMode::TranslateAny | FreeMode::RotateAny { .. } => 3,
            FreeMode::SlidePlane { .. } => 2,
            FreeMode::Slide { .. } | FreeMode::Rotate { .. } => 1,
        }
    }
}

/// "x", "-y" for an exact axis (directions are snapped to an axis within `Tol.ang` when built), else the unit vector.
struct Dir(Vec3);

impl fmt::Display for Dir {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let v = self.0;
        for (axis, name) in [(Vec3::X, "x"), (Vec3::Y, "y"), (Vec3::Z, "z")] {
            if v == axis {
                return write!(f, "{}", name);
            }
            if v == -axis {
                return write!(f, "-{}", name);
            }
        }
        write!(f, "({:.4}, {:.4}, {:.4})", v.x, v.y, v.z)
    }
}

impl fmt::Display for FreeMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            FreeMode::TranslateAny => write!(f, "free to translate in any direction"),
            FreeMode::SlidePlane { normal } => write!(f, "free to slide in the plane normal to {}", Dir(normal)),
            FreeMode::Slide { along } => write!(f, "free to slide along {}", Dir(along)),
            FreeMode::Rotate { axis, through } => write!(
                f,
                "free to rotate about the axis along {} through ({:.3}, {:.3}, {:.3})",
                Dir(axis),
                through.x,
                through.y,
                through.z
            ),
            FreeMode::RotateAny { through } => {
                write!(f, "free to rotate about any axis through ({:.3}, {:.3}, {:.3})", through.x, through.y, through.z)
            }
        }
    }
}

/// Snap a unit vector to ±axis when within `tol.ang` of it (so frames and words are exact on axis-aligned faces).
fn snap(v: Vec3, tol: Tol) -> Vec3 {
    for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
        if (v - axis).mag() <= tol.ang {
            return axis;
        }
        if (v + axis).mag() <= tol.ang {
            return -axis;
        }
    }
    v
}

/// A free direction's sign is not physical: make the first non-zero component positive so the words are stable.
fn canon(v: Vec3) -> Vec3 {
    let first = if v.x != 0.0 { v.x } else if v.y != 0.0 { v.y } else { v.z };
    if first < 0.0 { -v } else { v }
}

/// The held directions of one node (orthonormal, `n` of them) and the first support that holds it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct NodeFrame {
    pub n: usize,
    pub d: [Vec3; 3],
    pub owner: usize,
    /// Held by a Fixed face or a Point support (where the stress may be singular), not only by rollers (an exact
    /// symmetry plane or frictionless contact, which makes no singularity).
    pub hard: bool,
    /// On a singular-suspect roller edge ([`roller_edges`]); kept in the frame's padding, so it costs no byte.
    pub edge: bool,
}

impl NodeFrame {
    const FREE: NodeFrame = NodeFrame { n: 0, d: [Vec3::ZERO; 3], owner: usize::MAX, hard: false, edge: false };

    fn push(&mut self, dir: Vec3, owner: usize, hard: bool, tol: Tol) {
        self.hard |= hard;
        if self.n == 3 {
            return;
        }
        let mut r = dir;
        for k in 0..self.n {
            r = r - self.d[k] * r.dot(self.d[k]);
        }
        let m = r.mag();
        if m > tol.ang {
            self.d[self.n] = snap(r * (1.0 / m), tol);
            self.n += 1;
            if self.owner == usize::MAX {
                self.owner = owner;
            }
        }
    }

    /// True when every held direction is a coordinate axis (the node keeps the global frame, bitwise).
    pub fn axis_aligned(&self) -> bool {
        self.d[..self.n].iter().all(|v| [Vec3::X, Vec3::Y, Vec3::Z].iter().any(|a| *v == *a || *v == -*a))
    }

    /// The node's frame Q (columns: the held directions, then the completion), when it is not axis aligned.
    pub fn rotation(&self) -> Option<Mat3> {
        if self.n == 0 || self.n == 3 || self.axis_aligned() {
            return None;
        }
        let c1 = self.d[0];
        let (c2, c3) = if self.n == 2 {
            let c2 = self.d[1];
            (c2, c1.cross(c2))
        } else {
            // The axis least aligned with c1, made orthogonal to it.
            let mut e = Vec3::X;
            for a in [Vec3::Y, Vec3::Z] {
                if a.dot(c1).abs() < e.dot(c1).abs() {
                    e = a;
                }
            }
            let r = e - c1 * e.dot(c1);
            let c2 = r * (1.0 / r.mag());
            (c2, c1.cross(c2))
        };
        Some(Mat3::from_cols(c1, c2, c3))
    }

    /// Whether global component `c` is held (axis-aligned or fully held nodes only).
    pub fn holds_axis(&self, c: usize) -> bool {
        if self.n == 3 {
            return true;
        }
        let axis = [Vec3::X, Vec3::Y, Vec3::Z][c];
        self.d[..self.n].iter().any(|v| *v == axis || *v == -axis)
    }
}

/// The boundary triangles (indices into `Active::faces`) each support and load names.
pub(crate) struct Faces {
    pub loads: Vec<Vec<usize>>,
}

/// The per-node frames of a study and its resolved faces.
pub(crate) struct Frames {
    pub nodes: Vec<NodeFrame>,
    pub faces: Faces,
}

impl Frames {
    /// The node is on a Fixed face or at a Point support, or on a roller edge that meets a free face at more than 90
    /// degrees plus the study's `roller_edge_deg`: a stress there is singular-suspect.
    pub fn singular_suspect(&self, node: usize) -> bool {
        self.nodes[node].hard || self.nodes[node].edge
    }
}

/// The unit normal of the plane of the first triangle (its first three nodes, counter-clockwise from outside: outward)
/// and the largest distance of any listed node of any triangle from that plane (infinite for a degenerate first
/// triangle). One fn for the roller planarity check and the coarse-mesh test's curved face.
pub(crate) fn plane_deviation(points: &[Vec3], tris: &[&[usize]]) -> (Vec3, f64) {
    let f0 = tris[0];
    let (p0, p1, p2) = (points[f0[0]], points[f0[1]], points[f0[2]]);
    let nv = (p1 - p0).cross(p2 - p0);
    let m = nv.mag();
    let normal = if m > 0.0 { nv * (1.0 / m) } else { Vec3::ZERO };
    let mut deviation = if m > 0.0 { 0.0f64 } else { f64::INFINITY };
    for t in tris {
        for &node in t.iter() {
            deviation = deviation.max((points[node] - p0).dot(normal).abs());
        }
    }
    (normal, deviation)
}

/// An edge where a roller face meets a face no Fixed or Roller support holds at an interior dihedral angle past 90
/// degrees plus the study's `roller_edge_deg`: singular-suspect. The roller is a symmetry plane (or frictionless
/// contact), so the corner reflects to a free-free wedge of twice the angle, which is singular past 180 degrees
/// (Williams, J. Appl. Mech. 19 (1952) 526-528); a roller on part of a flat face (180 degrees) is the strongest case.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RollerEdge {
    /// The roller support's index in the study.
    pub support: usize,
    /// The roller's face and the free face it meets.
    pub roller: volmesh_core::Name,
    pub free: volmesh_core::Name,
    /// The midpoint of the shared element edge (mm).
    pub at: Vec3,
    /// The interior dihedral angle there (degrees).
    pub degrees: f64,
}

/// Every element edge a roller face shares with a free face, with its interior angle, and the edge's corner and mid
/// node indices (mesh numbering). The angle uses the roller's plane normal and the free triangle's QUADRATIC surface
/// normal at the shared edge's mid node (the measured error on a true right angle: 0.81 degrees at 45-degree arc
/// pieces); the edge is convex when the free triangle's third corner lies inside the roller's plane.
pub(crate) fn roller_edge_list(s: &Study) -> Vec<(RollerEdge, [usize; 3])> {
    use alloc::collections::BTreeMap;
    let m = s.mesh;
    let held: Vec<volmesh_core::Name> = s
        .supports
        .iter()
        .filter_map(|sp| match sp {
            Support::Fixed { face } | Support::Roller { face } => Some(*face),
            Support::Point { .. } => None,
        })
        .collect();
    let mut edges: BTreeMap<(u32, u32), Vec<usize>> = BTreeMap::new();
    for (ti, b) in m.boundary.iter().enumerate() {
        for k in 0..3 {
            let (p, q) = (b.nodes[k], b.nodes[(k + 1) % 3]);
            edges.entry((p.min(q), p.max(q))).or_default().push(ti);
        }
    }
    let x = |i: u32| m.nodes[i as usize];
    let mut out = Vec::new();
    for (si, sp) in s.supports.iter().enumerate() {
        let Support::Roller { face } = sp else { continue };
        for (&(p, q), tris) in &edges {
            for &tr in tris {
                let br = &m.boundary[tr];
                if br.name != *face {
                    continue;
                }
                let nr = (x(br.nodes[1]) - x(br.nodes[0])).cross(x(br.nodes[2]) - x(br.nodes[0]));
                if !(nr.mag() > 0.0) {
                    continue;
                }
                let nr = nr * (1.0 / nr.mag());
                for &tf in tris {
                    let bf = &m.boundary[tf];
                    if held.contains(&bf.name) {
                        continue;
                    }
                    let (Some(kp), Some(kq)) = ((0..3).find(|&k| bf.nodes[k] == p), (0..3).find(|&k| bf.nodes[k] == q)) else {
                        continue;
                    };
                    const C: [[f64; 2]; 3] = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]];
                    let st = [(C[kp][0] + C[kq][0]) * 0.5, (C[kp][1] + C[kq][1]) * 0.5];
                    let (_, dn) = crate::shape::face_shape(true, st);
                    let (mut xs, mut xt) = (Vec3::ZERO, Vec3::ZERO);
                    for j in 0..6 {
                        xs += x(bf.nodes[j]) * dn[j][0];
                        xt += x(bf.nodes[j]) * dn[j][1];
                    }
                    let nf = xs.cross(xt);
                    if !(nf.mag() > 0.0) {
                        continue;
                    }
                    let nf = nf * (1.0 / nf.mag());
                    let theta = libm::acos(nr.dot(nf).clamp(-1.0, 1.0));
                    let mid = (x(p) + x(q)) * 0.5;
                    let third = bf.nodes[3 - kp - kq];
                    let convex = (x(third) - mid).dot(nr) < 0.0;
                    let alpha = if convex { core::f64::consts::PI - theta } else { core::f64::consts::PI + theta };
                    // the mid node of the shared edge in the free triangle's own numbering: 3 (0,1), 4 (1,2), 5 (2,0)
                    let km = match (kp.min(kq), kp.max(kq)) {
                        (0, 1) => 3,
                        (1, 2) => 4,
                        _ => 5,
                    };
                    out.push((
                        RollerEdge { support: si, roller: *face, free: bf.name, at: mid, degrees: alpha.to_degrees() },
                        [p as usize, q as usize, bf.nodes[km] as usize],
                    ));
                }
            }
        }
    }
    out
}

fn tris_named(a: &Active, name: &volmesh_core::Name) -> Vec<usize> {
    a.faces.iter().enumerate().filter(|(_, (n, _))| n == name).map(|(i, _)| i).collect()
}

/// Resolve every support and load face (`NoSuchFace`), refuse a load on a held face (`LoadOnSupport`), a roller on a
/// non-planar face (`RollerNotPlanar`) and a point on no node (`NoSuchNode`), and build the node frames.
pub(crate) fn frames(s: &Study, a: &Active) -> Result<Frames, FeaError> {
    let tol = s.tol;
    let mut nodes = vec![NodeFrame::FREE; a.nodes.len()];
    let mut sup_tris: Vec<Vec<usize>> = Vec::with_capacity(s.supports.len());
    for (si, sup) in s.supports.iter().enumerate() {
        match sup {
            Support::Fixed { face } | Support::Roller { face } => {
                let t = tris_named(a, face);
                if t.is_empty() {
                    return Err(FeaError::NoSuchFace { name: *face, item: "support", index: si });
                }
                sup_tris.push(t);
            }
            Support::Point { .. } => sup_tris.push(Vec::new()),
        }
    }
    let mut load_tris = Vec::with_capacity(s.loads.len());
    for (li, load) in s.loads.iter().enumerate() {
        match load {
            Load::Force { face, .. } | Load::Pressure { face, .. } => {
                let t = tris_named(a, face);
                if t.is_empty() {
                    return Err(FeaError::NoSuchFace { name: *face, item: "load", index: li });
                }
                for (si, sup) in s.supports.iter().enumerate() {
                    if let Support::Fixed { face: sf } | Support::Roller { face: sf } = sup {
                        if sf == face {
                            return Err(FeaError::LoadOnSupport { load: li, support: si, name: *face });
                        }
                    }
                }
                load_tris.push(t);
            }
            Load::Gravity { .. } => load_tris.push(Vec::new()),
        }
    }
    for (si, sup) in s.supports.iter().enumerate() {
        match *sup {
            Support::Fixed { .. } => {
                for &t in &sup_tris[si] {
                    for &node in &a.faces[t].1[..a.face_nodes] {
                        for d in [Vec3::X, Vec3::Y, Vec3::Z] {
                            nodes[node].push(d, si, true, tol);
                        }
                    }
                }
            }
            Support::Roller { face } => {
                let tris: Vec<&[usize]> = sup_tris[si].iter().map(|&t| &a.faces[t].1[..a.face_nodes]).collect();
                let (normal, deviation) = plane_deviation(a.nodes, &tris);
                if !(deviation <= tol.lin) {
                    return Err(FeaError::RollerNotPlanar { support: si, name: face, deviation });
                }
                let normal = snap(normal, tol);
                for &t in &sup_tris[si] {
                    for &node in &a.faces[t].1[..a.face_nodes] {
                        nodes[node].push(normal, si, false, tol);
                    }
                }
            }
            Support::Point { at, axes } => {
                let mut best = (f64::INFINITY, usize::MAX);
                for (i, x) in a.nodes.iter().enumerate() {
                    let d = x.dist(at);
                    if d < best.0 {
                        best = (d, i);
                    }
                }
                if !(best.0 <= tol.lin) {
                    return Err(FeaError::NoSuchNode { support: si, at });
                }
                for (c, &on) in axes.iter().enumerate() {
                    if on {
                        nodes[best.1].push([Vec3::X, Vec3::Y, Vec3::Z][c], si, true, tol);
                    }
                }
            }
        }
    }
    for (re, ns) in roller_edge_list(s) {
        if re.degrees > 90.0 + s.roller_edge_deg {
            for n in ns {
                if n < nodes.len() {
                    nodes[n].edge = true;
                }
            }
        }
    }
    Ok(Frames { nodes, faces: Faces { loads: load_tris } })
}

/// Refuse `Disconnected { pieces }` when the elements form more than one body (union-find over shared nodes).
pub(crate) fn connected(a: &Active) -> Result<(), FeaError> {
    let mut parent: Vec<usize> = (0..a.nodes.len()).collect();
    fn root(p: &mut [usize], mut i: usize) -> usize {
        while p[i] != i {
            p[i] = p[p[i]];
            i = p[i];
        }
        i
    }
    let mut used = vec![false; a.nodes.len()];
    for e in 0..a.elements() {
        let c = a.cell(e);
        used[c[0]] = true;
        for &n in &c[1..] {
            used[n] = true;
            let (x, y) = (root(&mut parent, c[0]), root(&mut parent, n));
            if x != y {
                parent[x.max(y)] = x.min(y);
            }
        }
    }
    let mut pieces = 0;
    for i in 0..a.nodes.len() {
        if used[i] && root(&mut parent, i) == i {
            pieces += 1;
        }
    }
    if pieces > 1 { Err(FeaError::Disconnected { pieces }) } else { Ok(()) }
}

/// The centre of the active nodes' bounding box and its diagonal.
pub(crate) fn centre(a: &Active) -> (Vec3, f64) {
    let mut lo = Vec3::splat(f64::INFINITY);
    let mut hi = Vec3::splat(f64::NEG_INFINITY);
    for x in a.nodes {
        lo = Vec3::new(lo.x.min(x.x), lo.y.min(x.y), lo.z.min(x.z));
        hi = Vec3::new(hi.x.max(x.x), hi.y.max(x.y), hi.z.max(x.z));
    }
    ((lo + hi) * 0.5, (hi - lo).mag())
}

/// The free rigid motions of the body under its supports (empty: held). The threshold is `tol.ang` (see
/// [`crate::free_modes`]).
pub(crate) fn rigid_modes(a: &Active, fr: &Frames, tol: Tol) -> Vec<FreeMode> {
    let (c, l) = centre(a);
    let l = if l > 0.0 { l } else { 1.0 };
    let mut g = [0.0f64; 36];
    for (i, nf) in fr.nodes.iter().enumerate() {
        let r = a.nodes[i] - c;
        for d in &nf.d[..nf.n] {
            let m = r.cross(*d) * (1.0 / l);
            let row = [d.x, d.y, d.z, m.x, m.y, m.z];
            for p in 0..6 {
                for q in 0..6 {
                    g[6 * p + q] += row[p] * row[q];
                }
            }
        }
    }
    let (vals, vecs) = jacobi_sym(&g, 6);
    let lmax = vals[5];
    let free: Vec<[f64; 6]> = (0..6)
        .filter(|&j| !(vals[j] > tol.ang * lmax) || lmax <= 0.0)
        .map(|j| core::array::from_fn(|i| vecs[6 * i + j]))
        .collect();
    let k = free.len();
    if k == 0 {
        return Vec::new();
    }
    // Split the free space: combinations whose rotation part vanishes are slides.
    let mut gram = vec![0.0f64; k * k];
    for p in 0..k {
        for q in 0..k {
            gram[k * p + q] = (3..6).map(|i| free[p][i] * free[q][i]).sum();
        }
    }
    let (gv, gc) = jacobi_sym(&gram, k);
    let combo = |j: usize| -> [f64; 6] {
        let mut v = [0.0; 6];
        for (p, fv) in free.iter().enumerate() {
            for i in 0..6 {
                v[i] += gc[k * p + j] * fv[i];
            }
        }
        v
    };
    let mut slides = Vec::new();
    let mut turns = Vec::new();
    for j in 0..k {
        let v = combo(j);
        let t = Vec3::new(v[0], v[1], v[2]);
        let w = Vec3::new(v[3], v[4], v[5]) * (1.0 / l);
        if !(gv[j] > tol.ang) {
            slides.push(canon(snap(t * (1.0 / t.mag()), tol)));
        } else {
            turns.push((t, w));
        }
    }
    let mut out = Vec::new();
    match slides.len() {
        0 => {}
        1 => out.push(FreeMode::Slide { along: slides[0] }),
        2 => {
            let n = slides[0].cross(slides[1]);
            out.push(FreeMode::SlidePlane { normal: canon(snap(n * (1.0 / n.mag()), tol)) });
        }
        _ => out.push(FreeMode::TranslateAny),
    }
    if turns.len() == 3 {
        // The common point: least squares of ω × (x − c) = −t over the three motions.
        let mut nm = [[0.0f64; 3]; 3];
        let mut rhs = Vec3::ZERO;
        for &(t, w) in &turns {
            let ww = w.dot(w);
            let wv = [w.x, w.y, w.z];
            for i in 0..3 {
                for j in 0..3 {
                    nm[i][j] += if i == j { ww } else { 0.0 } - wv[i] * wv[j];
                }
            }
            // A = [ω]×, AᵀA = |ω|² I − ω ωᵀ, Aᵀ (−t) = ω × t.
            rhs = rhs + w.cross(t);
        }
        let m = Mat3::from_cols(
            Vec3::new(nm[0][0], nm[1][0], nm[2][0]),
            Vec3::new(nm[0][1], nm[1][1], nm[2][1]),
            Vec3::new(nm[0][2], nm[1][2], nm[2][2]),
        );
        let through = match m.inverse() {
            Ok(inv) => c + inv.mul_vec3(rhs),
            Err(_) => c,
        };
        out.push(FreeMode::RotateAny { through });
    } else {
        for (t, w) in turns {
            let ww = w.dot(w);
            let axis = canon(snap(w * (1.0 / libm::sqrt(ww)), tol));
            let through = c + w.cross(t) * (1.0 / ww);
            out.push(FreeMode::Rotate { axis, through });
        }
    }
    out
}
