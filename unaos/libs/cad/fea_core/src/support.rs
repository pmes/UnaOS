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
use crate::cylinder::{self, Cylinder};
use crate::study::{Active, Study, Support};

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

    /// [`NodeFrame::push`] carrying a PRESCRIBED value (VUGFEASUPPORTS): the constraint u · dir = `v`, with `w` the
    /// node's values along its orthonormal held directions. Against the held (d_k, w_k) the remainder r = dir − Σ (dir ·
    /// d_k) d_k; independent (|r| > `Tol.ang`): d_new = r / |r| (the same direction `push` makes) with w_new = (v − Σ
    /// (dir · d_k) w_k) / |r|, because u · dir = Σ (dir · d_k) w_k + |r| u · d_new. Dependent: u · dir is already fixed at
    /// Σ (dir · d_k) w_k, which must equal `v` within `Tol.lin`, else `Err((other, gap))` names the support that held it
    /// first and the gap (mm). A node at its third direction keeps checking.
    fn push_value(&mut self, w: &mut [f64; 3], dir: Vec3, v: f64, owner: usize, hard: bool, tol: Tol) -> Result<(), (usize, f64)> {
        self.hard |= hard;
        let mut r = dir;
        let mut implied = 0.0;
        for k in 0..self.n {
            let c = dir.dot(self.d[k]);
            r = r - self.d[k] * c;
            implied += c * w[k];
        }
        let m = r.mag();
        if self.n < 3 && m > tol.ang {
            let d = snap(r * (1.0 / m), tol);
            // The value along the stored (snapped) direction: u · d = (v − implied) / m up to the snap.
            w[self.n] = (v - implied) / m;
            self.d[self.n] = d;
            self.n += 1;
            if self.owner == usize::MAX {
                self.owner = owner;
            }
            return Ok(());
        }
        let gap = (v - implied).abs();
        if gap <= tol.lin { Ok(()) } else { Err((self.owner, gap)) }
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
#[derive(Default)]
pub(crate) struct Faces {
    pub loads: Vec<Vec<usize>>,
    /// The fitted cylinder of each Bearing load (None for every other load), by index (VUGFEASUPPORTS).
    pub fits: Vec<Option<Cylinder>>,
}

/// The per-node frames of a study and its resolved faces.
pub(crate) struct Frames {
    pub nodes: Vec<NodeFrame>,
    pub faces: Faces,
    /// The PRESCRIBED values (mm) along each node's held directions `d[k]`, allocated only when a support carries a
    /// non-zero `by` (a homogeneous study holds none: its frames are SR1333's, byte for byte).
    pub moved: Option<Vec<[f64; 3]>>,
    /// The fitted cylinder of each support that needs one (Cylinder, CylinderMoved, a Roller on a cylinder), by index.
    pub fits: Vec<Option<Cylinder>>,
}

/// One node frame's bytes (the resolution stage's pre-check).
pub(crate) const NODE_FRAME_BYTES: usize = core::mem::size_of::<NodeFrame>();

impl Frames {
    /// The bytes the frames hold (FEA-RESULT-BYTES): every vector's capacity, exact.
    pub fn bytes(&self) -> usize {
        const W: usize = core::mem::size_of::<usize>();
        let lists = self.faces.loads.iter().fold(self.faces.loads.capacity().saturating_mul(core::mem::size_of::<Vec<usize>>()), |s, v| {
            s.saturating_add(v.capacity().saturating_mul(W))
        });
        self.nodes
            .capacity()
            .saturating_mul(NODE_FRAME_BYTES)
            .saturating_add(self.moved.as_ref().map_or(0, |m| m.capacity().saturating_mul(core::mem::size_of::<[f64; 3]>())))
            .saturating_add(self.fits.capacity().saturating_mul(core::mem::size_of::<Option<Cylinder>>()))
            .saturating_add(self.faces.fits.capacity().saturating_mul(core::mem::size_of::<Option<Cylinder>>()))
            .saturating_add(lists)
    }

    /// The prescribed displacement of node `i` in the global frame: Σ w_k d_k (zero when nothing is prescribed).
    pub fn moved_at(&self, i: usize) -> Vec3 {
        match &self.moved {
            None => Vec3::ZERO,
            Some(w) => {
                let nf = &self.nodes[i];
                (0..nf.n).fold(Vec3::ZERO, |s, k| s + nf.d[k] * w[i][k])
            }
        }
    }
    /// Whether node `i` carries a non-zero prescribed value.
    pub fn is_moved(&self, i: usize) -> bool {
        self.moved.as_ref().is_some_and(|w| w[i].iter().any(|&x| x != 0.0))
    }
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
#[derive(Clone, Debug, PartialEq)]
pub struct RollerEdge {
    /// The roller support's index in the study.
    pub support: usize,
    /// The roller's face as its support names it, and the free face it meets by its body Id (VUGSTUDYNAMES, SR1364:
    /// `VolMesh::face_ref` spells it).
    pub roller: volmesh_core::Ref,
    pub free: volmesh_core::Id,
    /// The midpoint of the shared element edge (mm).
    pub at: Vec3,
    /// The interior dihedral angle there (degrees).
    pub degrees: f64,
}

/// Every element edge a roller face shares with a free face, with its interior angle, and the edge's corner and mid
/// node indices (mesh numbering). The angle uses the roller's plane normal and the free triangle's QUADRATIC surface
/// normal at the shared edge's mid node (the measured error on a true right angle: 0.81 degrees at 45-degree arc
/// pieces); the edge is convex when the free triangle's third corner lies inside the roller's plane.
///
/// VUGFEASUPPORTS: a frictionless support on a CYLINDER (a Roller on a cylindrical face, a radial-only `Cylinder`) is
/// the same frictionless contact on a curved face; its normal at the shared edge is the TRUE radial direction of the
/// fitted cylinder at the edge's mid node, oriented like the roller triangle's outward normal (a flat chord triangle's
/// normal would be off by up to half the arc it spans). `fits` holds each support's fitted cylinder (None: planar).
/// Every face support's face counts as held (not free); a planar roller's angle is computed exactly as before.
pub(crate) fn roller_edge_list(s: &Study, fits: &[Option<Cylinder>]) -> Vec<(RollerEdge, [usize; 3])> {
    use alloc::collections::BTreeMap;
    let m = s.mesh;
    // VUGSTUDYNAMES (SR1364): the held faces by body Id (`frames` refused every word that does not resolve first).
    let held: Vec<volmesh_core::Id> = s.supports.iter().enumerate().filter_map(|(i, sp)| s.face_id(sp.face()?, "support", i).ok()).collect();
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
        let face = match sp {
            Support::Roller { face } => face,
            Support::Cylinder { face, radial: true, axial: false, tangential: false } => face,
            _ => continue,
        };
        let Ok(fid) = s.face_id(face, "support", si) else { continue };
        let fit = fits.get(si).copied().flatten();
        for (&(p, q), tris) in &edges {
            for &tr in tris {
                let br = &m.boundary[tr];
                if br.face != fid {
                    continue;
                }
                let nr = (x(br.nodes[1]) - x(br.nodes[0])).cross(x(br.nodes[2]) - x(br.nodes[0]));
                if !(nr.mag() > 0.0) {
                    continue;
                }
                let nr = match fit {
                    None => nr * (1.0 / nr.mag()),
                    Some(c) => {
                        let e = c.radial((x(p) + x(q)) * 0.5);
                        if e.dot(nr) < 0.0 { -e } else { e }
                    }
                };
                for &tf in tris {
                    let bf = &m.boundary[tf];
                    if held.contains(&bf.face) {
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
                        RollerEdge { support: si, roller: face.clone(), free: bf.face, at: mid, degrees: alpha.to_degrees() },
                        [p as usize, q as usize, bf.nodes[km] as usize],
                    ));
                }
            }
        }
    }
    out
}

/// VUGSTUDYNAMES (SR1364): THE face lookup of a study: the durable word `r` resolved on the mesh's body by
/// `VolMesh::face` (brep_core's `resolve_face`), the face's Id returned; `Ambiguous` is `AmbiguousFace` with the
/// count, every other refusal `NoSuchFace` with brep_core's reason; `item` / `index` name the support or load.
pub(crate) fn face_id(m: &volmesh_core::VolMesh, r: &volmesh_core::Ref, item: &'static str, index: usize) -> Result<volmesh_core::Id, FeaError> {
    let slot = m.face(r).map_err(|why| match why {
        volmesh_core::NameRefusal::Ambiguous { count, .. } => FeaError::AmbiguousFace { face: r.clone(), item, index, count },
        why => FeaError::NoSuchFace { face: r.clone(), item, index, why },
    })?;
    Ok(m.body.faces[slot as usize].id)
}

/// The active boundary faces (indices into `Active::faces`) on the body face `id`.
fn tris_of(a: &Active, id: volmesh_core::Id) -> Vec<usize> {
    a.faces.iter().enumerate().filter(|(_, (f, _))| *f == id).map(|(i, _)| i).collect()
}

/// A face that resolves but carries no boundary triangle of this mesh.
fn no_tris(r: &volmesh_core::Ref, item: &'static str, index: usize) -> FeaError {
    FeaError::NoSuchFace { face: r.clone(), item, index, why: volmesh_core::NameRefusal::NoSuch { kind: volmesh_core::RefKind::Face } }
}

/// The active boundary faces on the body face `id` that `r` names; none is `NoSuchFace`.
pub(crate) fn tris_on(a: &Active, id: volmesh_core::Id, r: &volmesh_core::Ref, item: &'static str, index: usize) -> Result<Vec<usize>, FeaError> {
    let on = tris_of(a, id);
    if on.is_empty() { Err(no_tris(r, item, index)) } else { Ok(on) }
}

/// The distinct active nodes of the triangles `tris` (indices into `Active::faces`) and their corner triangles, re-indexed.
fn tri_points(a: &Active, tris: &[usize]) -> (Vec<Vec3>, Vec<[usize; 3]>) {
    let mut ids: Vec<usize> = tris.iter().flat_map(|&t| a.faces[t].1[..a.face_nodes].iter().copied()).collect();
    ids.sort_unstable();
    ids.dedup();
    let at = |n: usize| ids.binary_search(&n).unwrap_or(0);
    let local = tris.iter().map(|&t| {
        let f = &a.faces[t].1;
        [at(f[0]), at(f[1]), at(f[2])]
    });
    let local = local.collect();
    (ids.iter().map(|&i| a.nodes[i]).collect(), local)
}

/// Resolve every support and load face (`NoSuchFace`), refuse a load on a held face (`LoadOnSupport`), a roller on a
/// face neither planar nor cylindrical (`RollerNotPlanar`), a cylinder support on a face that is not a cylinder
/// (`NotCylindrical`), a point on no node (`NoSuchNode`), a non-finite `by` (`NonFinite { "support" }`), a moved
/// cylinder's `by` off its axis (`MovedOffAxis`), a moved point's `by` on a free axis (`MovedFree`) and two supports
/// prescribing different displacements at one node (`SupportsConflict`), and build the node frames.
pub(crate) fn frames(s: &Study, a: &Active) -> Result<Frames, FeaError> {
    let tol = s.tol;
    let mut nodes = vec![NodeFrame::FREE; a.nodes.len()];
    let mut sup_tris: Vec<Vec<usize>> = Vec::with_capacity(s.supports.len());
    for (si, sup) in s.supports.iter().enumerate() {
        match sup.face() {
            Some(face) => {
                let t = tris_of(a, s.face_id(face, "support", si)?);
                if t.is_empty() {
                    return Err(no_tris(face, "support", si));
                }
                sup_tris.push(t);
            }
            None => sup_tris.push(Vec::new()),
        }
    }
    let mut load_tris = Vec::with_capacity(s.loads.len());
    for (li, load) in s.loads.iter().enumerate() {
        match load.face() {
            Some(face) => {
                let id = s.face_id(face, "load", li)?;
                let t = tris_of(a, id);
                if t.is_empty() {
                    return Err(no_tris(face, "load", li));
                }
                // VUGSTUDYNAMES (SR1364): one FACE, however its words are spelled (two words, one face, are caught).
                for (si, sup) in s.supports.iter().enumerate() {
                    if let Some(sf) = sup.face() {
                        if s.face_id(sf, "support", si)? == id {
                            return Err(FeaError::LoadOnSupport { load: li, support: si, face: face.clone() });
                        }
                    }
                }
                load_tris.push(t);
            }
            None => load_tris.push(Vec::new()),
        }
    }
    // A bearing names a cylinder and pushes across its axis only: both refused here, before any solve.
    // Allocated at the first bearing only (no study without one allocates a byte more than SR1342's).
    let mut load_fits: Vec<Option<Cylinder>> = Vec::new();
    for (li, load) in s.loads.iter().enumerate() {
        if let crate::study::Load::Bearing { face, total } = load {
            let total = *total;
            if !total.is_finite() {
                return Err(FeaError::NonFinite { what: "load", index: li });
            }
            let (pts, tr) = tri_points(a, &load_tris[li]);
            let c = cylinder::fit(&pts, &tr, tol)
                .map_err(|deviation| FeaError::NotCylindrical { face: face.clone(), item: "load", index: li, deviation })?;
            let axial = total.dot(c.axis);
            if !(axial.abs() <= tol.ang * total.mag()) {
                return Err(FeaError::BearingAlongAxis { load: li, face: face.clone(), axial });
            }
            if load_fits.is_empty() {
                load_fits = vec![None; s.loads.len()];
            }
            load_fits[li] = Some(c);
        }
    }
    // Prescribed values exist only when some support moves (a homogeneous study allocates nothing for them).
    let mut moved: Option<Vec<[f64; 3]>> = None;
    for (si, sup) in s.supports.iter().enumerate() {
        let by = match *sup {
            Support::Moved { by, .. } | Support::CylinderMoved { by, .. } | Support::PointMoved { by, .. } => by,
            _ => continue,
        };
        if !by.is_finite() {
            return Err(FeaError::NonFinite { what: "support", index: si });
        }
        if by != Vec3::ZERO && moved.is_none() {
            moved = Some(vec![[0.0f64; 3]; a.nodes.len()]);
        }
    }
    // Allocated at the first fitted cylinder only: a study without one keeps SR1342's heap to the byte (stream_peak.rs
    // pins it; one Option<Cylinder> per support measured +72 bytes there).
    let mut fits: Vec<Option<Cylinder>> = Vec::new();
    let nsup = s.supports.len();
    let keep = |fits: &mut Vec<Option<Cylinder>>, si: usize, c: Cylinder| {
        if fits.is_empty() {
            *fits = vec![None; nsup];
        }
        fits[si] = Some(c);
    };
    let conflict = |node: usize, si: usize, (other, gap): (usize, f64)| FeaError::SupportsConflict { node, support: si, other, gap };
    // One push: the value-carrying one when anything is prescribed, SR1333's otherwise (the same directions).
    let mut push = |nodes: &mut [NodeFrame], node: usize, dir: Vec3, v: f64, si: usize, hard: bool| -> Result<(), FeaError> {
        match moved.as_mut() {
            None => {
                nodes[node].push(dir, si, hard, tol);
                Ok(())
            }
            Some(w) => nodes[node].push_value(&mut w[node], dir, v, si, hard, tol).map_err(|c| conflict(node, si, c)),
        }
    };
    for (si, sup) in s.supports.iter().enumerate() {
        let face_nodes = |t: &[usize]| -> Vec<usize> {
            let mut v: Vec<usize> = t.iter().flat_map(|&t| a.faces[t].1[..a.face_nodes].iter().copied()).collect();
            v.sort_unstable();
            v.dedup();
            v
        };
        match *sup {
            Support::Fixed { .. } => {
                for &t in &sup_tris[si] {
                    for &node in &a.faces[t].1[..a.face_nodes] {
                        for d in [Vec3::X, Vec3::Y, Vec3::Z] {
                            push(&mut nodes, node, d, 0.0, si, true)?;
                        }
                    }
                }
            }
            Support::Moved { by, .. } => {
                for &t in &sup_tris[si] {
                    for &node in &a.faces[t].1[..a.face_nodes] {
                        for d in [Vec3::X, Vec3::Y, Vec3::Z] {
                            push(&mut nodes, node, d, by.dot(d), si, true)?;
                        }
                    }
                }
            }
            Support::Roller { ref face } => {
                let tris: Vec<&[usize]> = sup_tris[si].iter().map(|&t| &a.faces[t].1[..a.face_nodes]).collect();
                let (normal, deviation) = plane_deviation(a.nodes, &tris);
                if deviation <= tol.lin {
                    let normal = snap(normal, tol);
                    for &t in &sup_tris[si] {
                        for &node in &a.faces[t].1[..a.face_nodes] {
                            push(&mut nodes, node, normal, 0.0, si, false)?;
                        }
                    }
                } else {
                    let (pts, tr) = tri_points(a, &sup_tris[si]);
                    let c = cylinder::fit(&pts, &tr, tol).map_err(|_| FeaError::RollerNotPlanar { support: si, face: face.clone(), deviation })?;
                    keep(&mut fits, si, c);
                    for node in face_nodes(&sup_tris[si]) {
                        push(&mut nodes, node, snap(c.radial(a.nodes[node]), tol), 0.0, si, false)?;
                    }
                }
            }
            Support::Cylinder { ref face, radial, axial, tangential } => {
                let (pts, tr) = tri_points(a, &sup_tris[si]);
                let c = cylinder::fit(&pts, &tr, tol)
                    .map_err(|deviation| FeaError::NotCylindrical { face: face.clone(), item: "support", index: si, deviation })?;
                keep(&mut fits, si, c);
                let hard = axial || tangential;
                for node in face_nodes(&sup_tris[si]) {
                    let er = snap(c.radial(a.nodes[node]), tol);
                    for (on, d) in [(radial, er), (axial, c.axis), (tangential, snap(c.axis.cross(er), tol))] {
                        if on {
                            push(&mut nodes, node, d, 0.0, si, hard)?;
                        }
                    }
                }
            }
            Support::CylinderMoved { ref face, radial, tangential, by } => {
                let (pts, tr) = tri_points(a, &sup_tris[si]);
                let c = cylinder::fit(&pts, &tr, tol)
                    .map_err(|deviation| FeaError::NotCylindrical { face: face.clone(), item: "support", index: si, deviation })?;
                let bm = by.mag();
                if bm > 0.0 {
                    let angle = libm::acos((by.dot(c.axis).abs() / bm).min(1.0));
                    if !(angle <= tol.ang) {
                        return Err(FeaError::MovedOffAxis { support: si, angle });
                    }
                }
                keep(&mut fits, si, c);
                for node in face_nodes(&sup_tris[si]) {
                    let er = snap(c.radial(a.nodes[node]), tol);
                    if radial {
                        push(&mut nodes, node, er, 0.0, si, true)?;
                    }
                    if tangential {
                        push(&mut nodes, node, snap(c.axis.cross(er), tol), 0.0, si, true)?;
                    }
                    push(&mut nodes, node, c.axis, by.dot(c.axis), si, true)?;
                }
            }
            Support::Point { at, axes } | Support::PointMoved { at, axes, .. } => {
                let by = match *sup {
                    Support::PointMoved { by, .. } => by,
                    _ => Vec3::ZERO,
                };
                for (c, v) in [by.x, by.y, by.z].into_iter().enumerate() {
                    if !axes[c] && v != 0.0 {
                        return Err(FeaError::MovedFree { support: si, axis: c });
                    }
                }
                let mut best = (f64::INFINITY, usize::MAX);
                for (i, x) in a.nodes.iter().enumerate() {
                    let d = x.dist(at);
                    // Bodies in contact have a node each at one place: the support's own body's (SR1634).
                    if d < best.0 || d == best.0 && s.parts.is_some_and(|p| p.owns("support", si, i)) {
                        best = (d, i);
                    }
                }
                if !(best.0 <= tol.lin) {
                    return Err(FeaError::NoSuchNode { support: si, at });
                }
                for (c, &on) in axes.iter().enumerate() {
                    if on {
                        push(&mut nodes, best.1, [Vec3::X, Vec3::Y, Vec3::Z][c], [by.x, by.y, by.z][c], si, true)?;
                    }
                }
            }
        }
    }
    for (re, ns) in roller_edge_list(s, &fits) {
        if re.degrees > 90.0 + s.roller_edge_deg {
            for n in ns {
                if n < nodes.len() {
                    nodes[n].edge = true;
                }
            }
        }
    }
    Ok(Frames { nodes, faces: Faces { loads: load_tris, fits: load_fits }, moved, fits })
}

/// Each node's piece of the mesh (union-find over shared nodes), numbered from 0 by its first node; `u32::MAX` in no element.
pub(crate) fn pieces(a: &Active) -> Vec<u32> {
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
    let mut out = vec![u32::MAX; a.nodes.len()];
    let mut next = 0;
    for i in 0..a.nodes.len() {
        if used[i] {
            // A root is the least node of its piece, so it is numbered first.
            let r = root(&mut parent, i);
            if r == i {
                out[i] = next;
                next += 1;
            } else {
                out[i] = out[r];
            }
        }
    }
    out
}

/// Refuse `Disconnected { pieces }` when the elements form more than one body.
pub(crate) fn connected(a: &Active) -> Result<(), FeaError> {
    let pieces = pieces(a).into_iter().filter(|&p| p != u32::MAX).max().map_or(0, |p| p as usize + 1);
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
    modes_of(fr.nodes.iter().enumerate().flat_map(|(i, nf)| nf.d[..nf.n].iter().map(move |d| (*d, a.nodes[i]))), c, l, tol)
}

/// [`rigid_modes`] of the held (direction, place) `rows` about `c` at the size `l`.
pub(crate) fn modes_of(rows: impl Iterator<Item = (Vec3, Vec3)>, c: Vec3, l: f64, tol: Tol) -> Vec<FreeMode> {
    let l = if l > 0.0 { l } else { 1.0 };
    let mut g = [0.0f64; 36];
    for (d, x) in rows {
        let m = (x - c).cross(d) * (1.0 / l);
        let row = [d.x, d.y, d.z, m.x, m.y, m.z];
        for p in 0..6 {
            for q in 0..6 {
                g[6 * p + q] += row[p] * row[q];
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
