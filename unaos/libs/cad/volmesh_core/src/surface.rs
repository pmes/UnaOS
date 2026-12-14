//! CHARTER: Vug (CODEX §2, 3D) — shared-core: volmesh_core's exact boundary for the general road (VUGVOLGENERAL,
//! LEDGER SR1341).
//!
//! The surface the general mesh conforms to, built from the brep FIRST, so its sharp features are exact by construction:
//! 1. The body read: one solid, every face a plane or a cylinder uv-rectangle, every edge a line or a circle, every
//!    edge's two faces meeting at an angle between their half-planes of at least `MIN_EDGE_DIHEDRAL_DEG`, every face
//!    corner at least `MIN_CORNER_DEG`; each refused by name, naming the brep entity.
//! 2. The 3D size field `Field3`: the far field, per-face sizes by brep Name, the curvature rule on every cylinder face
//!    and circle edge, the restart point sources general.rs adds; h(x) = min(h_far, min over sources (h_s + (grade - 1)
//!    d(x, source))), d to a face max(its surface distance, its box distance) (never coarser than asked).
//! 3. Edge CHAINS: every brep edge divided by size.rs's boundary rule (`cumulative` / `count` / `invert`), node
//!    positions `curve.point(t)`, ends the brep vertices: one chain per edge, shared by its faces.
//! 4. FACE meshes by cdt.rs's `refine` (Ruppert, MIN_ANGLE_DEG) in each face's own 2D domain: a plane in its face frame
//!    (classify.rs's convention: z the outward normal, the outer loop counter-clockwise), a cylinder unrolled
//!    isometrically to (sigma r u, v) (sigma = -1 on a reversed face, so every loop has the material on its left). A
//!    boundary piece cdt.rs splits (always at its parametric midpoint) is read back as the dyadic midpoint in the edge's
//!    own parameter and added to the shared chain; every face is re-meshed until none splits a chain (`MAX_RECONCILE`).

use crate::cdt;
use crate::profile::{Curve as C2, Loops, Piece, Pieces, Seg};
use crate::size;
use crate::{Entity, MAX_ARC_STEP, MAX_RECONCILE, MIN_CORNER_DEG, MIN_EDGE_DIHEDRAL_DEG, Refusal, SizeField, Tri2};
use alloc::collections::BTreeMap;
use alloc::vec;
use alloc::vec::Vec;
use brep_core::{Brep, Curve, Frame, Surface};
use core::f64::consts::{FRAC_PI_2, PI, TAU};
use geom_core::{Tol, Vec2, Vec3};
use sketch_core::EntityId;

/// A face's 2D domain.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Dom {
    /// The face frame: z the outward normal.
    Plane { f: Frame },
    /// (sigma r u, v) on the cylinder of frame f and radius r.
    Cyl { f: Frame, r: f64, sigma: f64, surface: Surface },
}

impl Dom {
    pub fn lift(&self, q: Vec2) -> Vec3 {
        match *self {
            Dom::Plane { f } => f.o + f.x * q.x + f.y * q.y,
            Dom::Cyl { r, sigma, surface, .. } => surface.point(q.x / (sigma * r), q.y),
        }
    }
    fn to2(&self, p: Vec3) -> Vec2 {
        match *self {
            Dom::Plane { f } => {
                let d = p - f.o;
                Vec2::new(d.dot(f.x), d.dot(f.y))
            }
            Dom::Cyl { f, .. } => {
                let (_, _, c) = f.local(p);
                Vec2::new(0.0, c)
            }
        }
    }
}

/// One co-edge in its face's 2D domain: the brep edge, its traversal range (ta -> tb, edge parameters), and the map
/// between the edge parameter te and the 2D segment's parameter t2.
#[derive(Clone, Copy, Debug)]
pub(crate) struct CoMap {
    pub edge: u32,
    ta: f64,
    tb: f64,
    /// None: a 2D line, t2 the fraction 0..1 along the traversal; Some((start, s)): a 2D arc, t2 = start + (te - ta) s.
    arc: Option<(f64, f64)>,
}

impl CoMap {
    pub fn t2(&self, te: f64) -> f64 {
        match self.arc {
            None => (te - self.ta) / (self.tb - self.ta),
            Some((start, s)) => start + (te - self.ta) * s,
        }
    }
    fn te(&self, t2: f64) -> f64 {
        match self.arc {
            None => self.ta + t2 * (self.tb - self.ta),
            Some((start, s)) => self.ta + (t2 - start) / s,
        }
    }
}

pub(crate) struct FaceDom {
    pub dom: Dom,
    pub loops: Loops,
    pub maps: Vec<Vec<CoMap>>,
}

/// A geometric size source.
#[derive(Clone, Copy, Debug)]
enum Src {
    Face { surface: Surface, lo: Vec3, hi: Vec3 },
    Circle { f: Frame, r: f64, lo: Vec3, hi: Vec3 },
}

fn box_dist(x: Vec3, lo: Vec3, hi: Vec3) -> f64 {
    let d = |v: f64, a: f64, b: f64| if v < a { a - v } else if v > b { v - b } else { 0.0 };
    let (dx, dy, dz) = (d(x.x, lo.x, hi.x), d(x.y, lo.y, hi.y), d(x.z, lo.z, hi.z));
    libm::sqrt(dx * dx + dy * dy + dz * dz)
}

impl Src {
    fn dist(&self, x: Vec3) -> f64 {
        match *self {
            Src::Face { surface, lo, hi } => surface.distance(x).max(box_dist(x, lo, hi)),
            Src::Circle { f, r, lo, hi } => {
                let (a, b, c) = f.local(x);
                let rho = libm::hypot(a, b);
                libm::hypot(rho - r, c).max(box_dist(x, lo, hi))
            }
        }
    }
}

/// The 3D size field of the general road.
#[derive(Clone, Debug)]
pub(crate) struct Field3 {
    pub h_far: f64,
    pub beta: f64,
    pub quarter: Option<u32>,
    src: Vec<(Src, f64)>,
    /// Restart point sources (position, size), bucketed in cubic cells of side `cell` (the far field).
    pts: BTreeMap<[i64; 3], Vec<(Vec3, f64)>>,
    cell: f64,
    /// The smallest restart size (infinity with none).
    pts_min: f64,
    /// The smallest size any source asks for (and the far field).
    pub min: f64,
}

impl Field3 {
    pub fn at(&self, x: Vec3) -> f64 {
        let mut h = self.h_far;
        for (s, hs) in &self.src {
            let v = hs + self.beta * s.dist(x);
            if v < h {
                h = v;
            }
        }
        if self.pts.is_empty() {
            return h;
        }
        // Rings of cells outward from x's: a source in ring r is at least (r - 1) cells away, so once
        // pts_min + beta (r - 1) cell reaches h no further ring can lower it (the same minimum, found exactly).
        let k = self.key(x);
        for r in 0i64..1_000_000 {
            if self.pts_min + self.beta * ((r - 1).max(0) as f64) * self.cell >= h {
                break;
            }
            for i in -r..=r {
                for j in -r..=r {
                    for l in -r..=r {
                        if i.abs().max(j.abs()).max(l.abs()) != r {
                            continue;
                        }
                        if let Some(v) = self.pts.get(&[k[0] + i, k[1] + j, k[2] + l]) {
                            for (p, hs) in v {
                                let w = hs + self.beta * (x - *p).mag();
                                if w < h {
                                    h = w;
                                }
                            }
                        }
                    }
                }
            }
        }
        h
    }
    fn key(&self, p: Vec3) -> [i64; 3] {
        let k = |v: f64| libm::floor(v / self.cell) as i64;
        [k(p.x), k(p.y), k(p.z)]
    }
    /// A restart source: the size `h` at `p`, dropped when the field already asks h or less there.
    pub fn add_point(&mut self, p: Vec3, h: f64) {
        if self.at(p) <= h {
            return;
        }
        let k = self.key(p);
        self.pts.entry(k).or_default().push((p, h));
        self.pts_min = self.pts_min.min(h);
        self.min = self.min.min(h);
    }
}

/// The box of an edge: its ends and, for a circle, 32 samples padded by their sagitta.
fn edge_box(c: &Curve, t0: f64, t1: f64) -> (Vec3, Vec3) {
    let p0 = c.point(t0);
    let (mut lo, mut hi) = (p0, p0);
    let n = if matches!(c, Curve::Line { .. }) { 1 } else { 32 };
    for i in 1..=n {
        let p = c.point(t0 + (t1 - t0) * i as f64 / n as f64);
        lo = Vec3::new(lo.x.min(p.x), lo.y.min(p.y), lo.z.min(p.z));
        hi = Vec3::new(hi.x.max(p.x), hi.y.max(p.y), hi.z.max(p.z));
    }
    let pad = match c {
        Curve::Circle { r, .. } => r * (1.0 - libm::cos(PI / 32.0)),
        _ => 0.0,
    };
    let v = Vec3::new(pad, pad, pad);
    (lo - v, hi + v)
}

fn face_box(b: &Brep, fi: usize) -> (Vec3, Vec3) {
    let mut out: Option<(Vec3, Vec3)> = None;
    for lp in b.face_loops(fi as u32) {
        for &ce in &b.loops[lp as usize].coedges {
            let e = &b.edges[b.coedges[ce as usize].edge as usize];
            let (lo, hi) = edge_box(&e.curve, e.t0, e.t1);
            out = Some(match out {
                None => (lo, hi),
                Some((a, c)) => (
                    Vec3::new(a.x.min(lo.x), a.y.min(lo.y), a.z.min(lo.z)),
                    Vec3::new(c.x.max(hi.x), c.y.max(hi.y), c.z.max(hi.z)),
                ),
            });
        }
    }
    out.unwrap_or((Vec3::ZERO, Vec3::ZERO))
}

/// The body read (module doc step 1).
pub(crate) fn check_body(b: &Brep, tol: Tol) -> Result<(), Refusal> {
    match b.solids.len() {
        0 => return Err(Refusal::EmptyBody),
        1 => {}
        n => return Err(Refusal::MultipleSolids { solids: n as u32 }),
    }
    brep_core::validate(b, tol)?;
    for f in &b.faces {
        match (f.surface, f.uv) {
            (Surface::Plane { .. }, _) | (Surface::Cylinder { .. }, Some(_)) => {}
            (s, _) => return Err(Refusal::UnsupportedSurface { face: f.id, kind: s.kind() }),
        }
    }
    for e in &b.edges {
        if !matches!(e.curve, Curve::Line { .. } | Curve::Circle { .. }) {
            return Err(Refusal::UnsupportedCurve { edge: e.id });
        }
    }
    Ok(())
}

/// The angle between each edge's two face half-planes (after the face corners: each refusal reachable on its own).
pub(crate) fn check_edges(b: &Brep, tol: Tol) -> Result<(), Refusal> {
    let mut uses: Vec<Vec<(u32, bool)>> = vec![Vec::new(); b.edges.len()];
    for (fi, _) in b.faces.iter().enumerate() {
        for lp in b.face_loops(fi as u32) {
            for &ce in &b.loops[lp as usize].coedges {
                let c = b.coedges[ce as usize];
                uses[c.edge as usize].push((fi as u32, c.reversed));
            }
        }
    }
    for (ei, e) in b.edges.iter().enumerate() {
        let u = &uses[ei];
        if u.len() != 2 || u[0].0 == u[1].0 {
            continue;
        }
        let tm = 0.5 * (e.t0 + e.t1);
        let p = e.curve.point(tm);
        let t = e.curve.tangent(tm).unwrap_or(Vec3::ZERO);
        let w = |(fi, rev): (u32, bool)| -> Result<Vec3, Refusal> {
            let face = &b.faces[fi as usize];
            let s = if face.reversed { -1.0 } else { 1.0 };
            let n = match face.surface {
                Surface::Plane { f } => f.z * s,
                Surface::Cylinder { f, .. } => {
                    let d = p - f.o;
                    (d - f.z * d.dot(f.z)).normalize().map_err(|_| Refusal::Undecidable)? * s
                }
                _ => return Err(Refusal::UnsupportedSurface { face: face.id, kind: face.surface.kind() }),
            };
            let dir = if rev { -t } else { t };
            n.cross(dir).normalize().map_err(|_| Refusal::Undecidable)
        };
        let (w1, w2) = (w(u[0])?, w(u[1])?);
        let degrees = libm::acos(w1.dot(w2).clamp(-1.0, 1.0)).to_degrees();
        if degrees < MIN_EDGE_DIHEDRAL_DEG - tol.ang.to_degrees() {
            return Err(Refusal::SharpEdge { edge: e.id, degrees });
        }
    }
    Ok(())
}

/// The 3D field (module doc step 2). With no curvature rule, a circle edge whose field size is past r x 45 degrees
/// refuses MeshTooCoarse (the swept road's rule).
pub(crate) fn resolve(b: &Brep, h: f64, field: &SizeField, tol: Tol) -> Result<Field3, Refusal> {
    let beta = field.grade - 1.0;
    let mut src: Vec<(Src, f64)> = Vec::new();
    for fs in &field.faces {
        let hit: Vec<usize> = (0..b.faces.len()).filter(|&i| b.faces[i].name == fs.name).collect();
        if hit.is_empty() {
            return Err(Refusal::NoSuchFace { name: fs.name });
        }
        for i in hit {
            let (lo, hi) = face_box(b, i);
            src.push((Src::Face { surface: b.faces[i].surface, lo, hi }, fs.h));
        }
    }
    if let Some(n) = field.per_quarter_turn {
        for (i, f) in b.faces.iter().enumerate() {
            if let Surface::Cylinder { r, .. } = f.surface {
                let hs = r * FRAC_PI_2 / n as f64;
                if !(hs > tol.lin) {
                    return Err(Refusal::SizeBelowTol { size: hs });
                }
                let (lo, hi) = face_box(b, i);
                src.push((Src::Face { surface: f.surface, lo, hi }, hs));
            }
        }
        for e in &b.edges {
            if let Curve::Circle { f, r } = e.curve {
                let hs = r * FRAC_PI_2 / n as f64;
                if !(hs > tol.lin) {
                    return Err(Refusal::SizeBelowTol { size: hs });
                }
                let (lo, hi) = edge_box(&e.curve, e.t0, e.t1);
                src.push((Src::Circle { f, r, lo, hi }, hs));
            }
        }
    }
    let min = src.iter().map(|s| s.1).fold(h, f64::min);
    let f3 = Field3 { h_far: h, beta, quarter: field.per_quarter_turn, src, pts: BTreeMap::new(), cell: h, pts_min: f64::INFINITY, min };
    if field.per_quarter_turn.is_none() {
        for e in &b.edges {
            if let Curve::Circle { r, .. } = e.curve {
                let at = f3.at(e.curve.point(0.5 * (e.t0 + e.t1)));
                let max_h = r * MAX_ARC_STEP;
                if at > max_h + tol.lin {
                    return Err(Refusal::MeshTooCoarse { entity: Entity::Edge { id: e.id }, h: at, max_h });
                }
            }
        }
    }
    Ok(f3)
}

/// An edge's chain parameters (module doc step 3), ascending, the ends exactly t0 and t1.
pub(crate) fn chain(c: &Curve, t0: f64, t1: f64, f: &Field3, tol: Tol) -> Vec<f64> {
    let (len, speed, arc) = match c {
        Curve::Circle { r, .. } => (r * (t1 - t0), *r, Some(t1 - t0)),
        _ => (t1 - t0, 1.0, None),
    };
    let cum = size::cumulative(len, speed, f.min, t0, t1, &|t| f.at(c.point(t)));
    let n = size::count(cum[cum.len() - 1], arc, f.quarter, tol);
    size::invert(&cum, n, t0, t1)
}

fn wrap_near(u: f64, lo: f64, hi: f64, tu: f64) -> Vec<f64> {
    let mut out = Vec::new();
    for k in -2..=2 {
        let c = u + TAU * k as f64;
        if c >= lo - tu && c <= hi + tu {
            out.push(c);
        }
    }
    out
}

/// A face's 2D domain and loops (module doc step 4).
pub(crate) fn face_dom(b: &Brep, fi: usize, tol: Tol) -> Result<FaceDom, Refusal> {
    let face = &b.faces[fi];
    let s = if face.reversed { -1.0 } else { 1.0 };
    let mut loops: Loops = Vec::new();
    let mut maps: Vec<Vec<CoMap>> = Vec::new();
    let vpos = |v: u32| b.vertices[v as usize].p;
    match (face.surface, face.uv) {
        (Surface::Plane { f }, _) => {
            let fr = Frame { o: f.o, x: f.x, y: f.y * s, z: f.z * s };
            let dom = Dom::Plane { f: fr };
            for (li, lp) in b.face_loops(fi as u32).enumerate() {
                let mut row = Vec::new();
                let mut mrow = Vec::new();
                for (si, &ce) in b.loops[lp as usize].coedges.iter().enumerate() {
                    let c = b.coedges[ce as usize];
                    let e = &b.edges[c.edge as usize];
                    let (ta, tb) = b.coedge_range(ce);
                    let (va, vb) = b.coedge_ends(ce);
                    let (pa, pb) = (dom.to2(vpos(va)), dom.to2(vpos(vb)));
                    let (curve, arc) = match e.curve {
                        Curve::Circle { f: cf, r } => {
                            let sg = if cf.z.dot(fr.z) > 0.0 { 1.0 } else { -1.0 };
                            let cc = dom.to2(cf.o);
                            let d = pa - cc;
                            let start = libm::atan2(d.y, d.x);
                            (C2::Arc { c: cc, r, start, sweep: (tb - ta) * sg }, Some((start, sg)))
                        }
                        _ => (C2::Line { from: pa, to: pb }, None),
                    };
                    row.push(Seg { curve, src: EntityId(c.edge), loop_: li as u32, index: si as u32 });
                    mrow.push(CoMap { edge: c.edge, ta, tb, arc });
                }
                loops.push(row);
                maps.push(mrow);
            }
            Ok(FaceDom { dom, loops, maps })
        }
        (Surface::Cylinder { f, r }, Some(uv)) => {
            let sigma = s;
            let dom = Dom::Cyl { f, r, sigma, surface: face.surface };
            let tu = tol.lin / r;
            let uraw = |p: Vec3| {
                let (a, bb, _) = f.local(p);
                libm::atan2(bb, a)
            };
            for (li, lp) in b.face_loops(fi as u32).enumerate() {
                let ces = &b.loops[lp as usize].coedges;
                // Per co-edge: its u candidates at the start, its u advance, its v at both ends.
                let mut info = Vec::new();
                for &ce in ces {
                    let c = b.coedges[ce as usize];
                    let e = &b.edges[c.edge as usize];
                    let (ta, tb) = b.coedge_range(ce);
                    let (va, vb) = b.coedge_ends(ce);
                    let du = match e.curve {
                        Curve::Circle { f: cf, .. } => (tb - ta) * if cf.z.dot(f.z) > 0.0 { 1.0 } else { -1.0 },
                        _ => 0.0,
                    };
                    let cand = wrap_near(uraw(vpos(va)), uv.u0, uv.u1, tu);
                    info.push((c.edge, ta, tb, du, cand, dom.to2(vpos(va)).y, dom.to2(vpos(vb)).y));
                }
                let mut starts: Option<Vec<f64>> = None;
                for &u0 in &info[0].4 {
                    let mut cur = u0;
                    let mut st = Vec::new();
                    let mut ok = true;
                    for it in &info {
                        if !it.4.iter().any(|&c| libm::fabs(c - cur) <= tu) {
                            ok = false;
                            break;
                        }
                        st.push(cur);
                        cur += it.3;
                    }
                    if ok && libm::fabs(cur - u0) <= tu {
                        starts = Some(st);
                        break;
                    }
                }
                let starts = starts.ok_or(Refusal::BadParam("cylinder face loop does not close in its uv box"))?;
                let mut row = Vec::new();
                let mut mrow = Vec::new();
                for (si, it) in info.iter().enumerate() {
                    let (edge, ta, tb, du, _, ya, yb) = *it;
                    let a2 = Vec2::new(sigma * r * starts[si], ya);
                    let b2 = Vec2::new(sigma * r * (starts[si] + du), yb);
                    row.push(Seg { curve: C2::Line { from: a2, to: b2 }, src: EntityId(edge), loop_: li as u32, index: si as u32 });
                    mrow.push(CoMap { edge, ta, tb, arc: None });
                }
                loops.push(row);
                maps.push(mrow);
            }
            Ok(FaceDom { dom, loops, maps })
        }
        (s, _) => Err(Refusal::UnsupportedSurface { face: face.id, kind: s.kind() }),
    }
}

/// The smallest corner of a face (degrees) and the vertex there, from its 2D loops (material on the left).
pub(crate) fn sharpest_corner(fd: &FaceDom) -> Option<(f64, u32, u32)> {
    let tan = |s: &Seg, at_end: bool| -> Vec2 {
        match s.curve {
            C2::Line { from, to } => to - from,
            C2::Arc { r, start, sweep, .. } => {
                let t = if at_end { start + sweep } else { start };
                Vec2::new(-libm::sin(t), libm::cos(t)) * (r * sweep.signum())
            }
        }
    };
    let mut best: Option<(f64, u32, u32)> = None;
    for l in &fd.loops {
        let n = l.len();
        if n < 2 {
            continue;
        }
        for i in 0..n {
            let (a, b) = (&l[i], &l[(i + 1) % n]);
            let (tin, tout) = (tan(a, true), tan(b, false));
            let turn = libm::atan2(tin.cross(tout), tin.dot(tout));
            let deg = (PI - turn).to_degrees();
            if best.map_or(true, |x| deg < x.0) {
                best = Some((deg, b.loop_, b.index));
            }
        }
    }
    best
}

/// The face corner check (MIN_CORNER_DEG), naming the face and the brep vertex.
pub(crate) fn check_corners(b: &Brep, doms: &[FaceDom]) -> Result<(), Refusal> {
    for (fi, fd) in doms.iter().enumerate() {
        if let Some((deg, li, si)) = sharpest_corner(fd) {
            if deg < MIN_CORNER_DEG {
                let lp = b.face_loops(fi as u32).nth(li as usize).unwrap_or(0);
                let ce = b.loops[lp as usize].coedges[si as usize];
                let (v, _) = b.coedge_ends(ce);
                return Err(Refusal::SharpFaceCorner { face: b.faces[fi].id, vertex: b.vertices[v as usize].id, degrees: deg });
            }
        }
    }
    Ok(())
}

/// The surface mesh: every node (brep vertices first, then chain nodes, then face-interior nodes), every face triangle,
/// the chain segments with their curve parameters.
pub(crate) struct SurfMesh {
    pub pos: Vec<Vec3>,
    /// (face, three node ids), counter-clockwise in the face's 2D domain.
    pub tris: Vec<(u32, [u32; 3])>,
    /// (min, max) node ids -> (edge, the two parameters).
    pub segs: BTreeMap<(u32, u32), (u32, f64, f64)>,
    pub min_angle: f64,
    pub reconcile: u32,
}

/// The dyadic snap of a 2D parameter cdt.rs produced by halving: its edge parameter (module doc step 4).
fn snap(m: &CoMap, ts: &[f64], t2: f64) -> f64 {
    let approx = m.te(t2);
    // The chain interval around it, in traversal order.
    let mut lo = 0;
    while lo + 1 < ts.len() && ts[lo + 1] <= approx {
        lo += 1;
    }
    let hi = (lo + 1).min(ts.len() - 1);
    let (mut a, mut b) = (ts[lo], ts[hi]);
    let (mut a2, mut b2) = (m.t2(a), m.t2(b));
    if a2 > b2 {
        core::mem::swap(&mut a, &mut b);
        core::mem::swap(&mut a2, &mut b2);
    }
    for _ in 0..64 {
        let mid2 = 0.5 * (a2 + b2);
        let mid = 0.5 * (a + b);
        if mid2 == t2 {
            return mid;
        }
        if t2 < mid2 {
            b = mid;
            b2 = mid2;
        } else {
            a = mid;
            a2 = mid2;
        }
    }
    approx
}

/// Mesh every face against shared chains until no face splits a chain (module doc steps 3 and 4).
pub(crate) fn mesh_surface(b: &Brep, doms: &[FaceDom], f: &Field3, budget: u64, tol: Tol) -> Result<SurfMesh, Refusal> {
    let mut chains: Vec<Vec<f64>> = b.edges.iter().map(|e| chain(&e.curve, e.t0, e.t1, f, tol)).collect();
    let mut out: Vec<Tri2> = Vec::new();
    let mut reconcile = 0;
    loop {
        out.clear();
        let mut added: Vec<(u32, f64)> = Vec::new();
        for (fi, fd) in doms.iter().enumerate() {
            let pieces = pieces(fd, &chains);
            let dom = fd.dom;
            let size = |q: Vec2| f.at(dom.lift(q));
            let tri = cdt::refine(&fd.loops, &pieces, cdt::Size::Point(&size), budget, 1, tol)?;
            for be in &tri.boundary {
                let m = &fd.maps[be.loop_ as usize][be.segment as usize];
                let ts = &chains[m.edge as usize];
                for t2 in [be.t0, be.t1] {
                    if !ts.iter().any(|&t| m.t2(t) == t2) {
                        added.push((m.edge, snap(m, ts, t2)));
                    }
                }
            }
            let _ = fi;
            out.push(tri);
        }
        if added.is_empty() {
            break;
        }
        reconcile += 1;
        if reconcile > MAX_RECONCILE {
            let (e, t) = added[0];
            return Err(Refusal::NotConforming { rounds: reconcile, at: b.edges[e as usize].curve.point(t) });
        }
        for (e, t) in added {
            let ts = &mut chains[e as usize];
            if !ts.contains(&t) {
                ts.push(t);
                ts.sort_by(|x, y| x.total_cmp(y));
            }
        }
    }
    // Node ids: brep vertices, then chain interior nodes edge by edge, then face interiors.
    let mut pos: Vec<Vec3> = b.vertices.iter().map(|v| v.p).collect();
    let mut cid: Vec<Vec<u32>> = Vec::with_capacity(chains.len());
    let mut segs = BTreeMap::new();
    for (ei, ts) in chains.iter().enumerate() {
        let e = &b.edges[ei];
        let mut ids = Vec::with_capacity(ts.len());
        for (k, &t) in ts.iter().enumerate() {
            let id = if k == 0 {
                e.v[0]
            } else if k + 1 == ts.len() {
                e.v[1]
            } else {
                pos.push(e.curve.point(t));
                (pos.len() - 1) as u32
            };
            ids.push(id);
        }
        for k in 0..ts.len() - 1 {
            let (a, c) = (ids[k], ids[k + 1]);
            segs.insert((a.min(c), a.max(c)), (ei as u32, ts[k], ts[k + 1]));
        }
        cid.push(ids);
    }
    let mut tris = Vec::new();
    let mut min_angle: f64 = 180.0;
    for (fi, (fd, tri)) in doms.iter().zip(&out).enumerate() {
        let mut map = vec![u32::MAX; tri.nodes.len()];
        for be in &tri.boundary {
            let m = &fd.maps[be.loop_ as usize][be.segment as usize];
            let ts = &chains[m.edge as usize];
            for (node, t2) in [(be.a, be.t0), (be.b, be.t1)] {
                let k = ts.iter().position(|&t| m.t2(t) == t2).ok_or(Refusal::Undecidable)?;
                map[node as usize] = cid[m.edge as usize][k];
            }
        }
        for (k, &q) in tri.nodes.iter().enumerate() {
            if map[k] == u32::MAX {
                pos.push(fd.dom.lift(q));
                map[k] = (pos.len() - 1) as u32;
            }
        }
        for t in &tri.tris {
            tris.push((fi as u32, [map[t[0] as usize], map[t[1] as usize], map[t[2] as usize]]));
        }
        min_angle = min_angle.min(tri.min_angle_deg);
    }
    Ok(SurfMesh { pos, tris, segs, min_angle, reconcile })
}

/// The initial boundary pieces of a face from the chains: every chain node of every co-edge in traversal order.
fn pieces(fd: &FaceDom, chains: &[Vec<f64>]) -> Pieces {
    let mut nodes = Vec::new();
    let mut list = Vec::new();
    for (li, l) in fd.loops.iter().enumerate() {
        let first = nodes.len() as u32;
        let mut row: Vec<(u32, f64, f64)> = Vec::new();
        for (si, seg) in l.iter().enumerate() {
            let m = &fd.maps[li][si];
            let mut ts: Vec<f64> = chains[m.edge as usize].clone();
            if m.ta > m.tb {
                ts.reverse();
            }
            for w in ts.windows(2) {
                let (a2, b2) = (m.t2(w[0]), m.t2(w[1]));
                nodes.push(seg.at(a2));
                row.push((si as u32, a2, b2));
            }
        }
        let n = row.len() as u32;
        for (j, &(si, a2, b2)) in row.iter().enumerate() {
            let j = j as u32;
            list.push(Piece { a: first + j, b: first + (j + 1) % n, li: li as u32, si, t0: a2, t1: b2 });
        }
    }
    Pieces { nodes, list }
}
