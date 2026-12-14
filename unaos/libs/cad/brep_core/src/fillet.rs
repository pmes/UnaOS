//! CHARTER: Vug (CODEX §2, 3D) — shared-core: brep_core fillets and chamfers (VUG-BREP-3, LEDGER SR502): a
//! constant-radius rolling-ball fillet or a two-distance chamfer of straight edges between two planar faces, convex or
//! concave, every other case refused by name.
//!
//! The road, in order (each step's refusal is the answer; nothing is nudged):
//! 1. The input validates; r (or d1, d2) is positive and finite; the list is non-empty, without repeats, of edge Ids.
//! 2. VUGBREPCORNER (SR512): a vertex at the end of two or more listed edges is a CORNER. It is blended only when it
//!    is the standard convex box corner: all three of its edges listed (two refuse `CornerNotBlended { vertex,
//!    reason: "partial" }`: the two cylinders would meet along an ellipse on trimmed cylinders), degree 3 ("degree"),
//!    its three faces planes with mutually perpendicular normals within Tol.ang ("oblique"), each face's outward
//!    normal against the listed edge it does not hold ("concave": the seven-octant corner is
//!    VUG-BREP-3-CORNER-CONCAVE), and for a chamfer d1 == d2 within Tol.lin ("unequal-radii"; the fillet takes one r).
//!    Such a corner V with edge directions d0, d1, d2 (from V, list order) and setback s (r, or d) trims every edge
//!    back by s and every face to its trim vertex V + s (d_a + d_b); the fillet's patch is the sphere octant centred
//!    at c = V + r (d0 + d1 + d2) in the frame z = -d2, x = -d0 (or -d1, so y is minus the other), u and v in
//!    [0, pi/2]: a uv rectangle whose equator and meridians are the three cylinders' end arcs and whose pole is the
//!    trim vertex of the face holding e0 and e1 (a corner plan's arcs take alpha = pi/2 exactly, so tess.rs cuts the
//!    arcs and the sphere's u and v into the same pieces); the chamfer's patch is the planar mitre triangle through
//!    the three trim vertices (normal -(d0 + d1 + d2)). Every other vertex carries at most one listed edge; all
//!    listed edges are planned against the INPUT before anything is built.
//! 3. Per edge e (v0 -> v1 along its line direction t): F1 is the face whose co-edge runs along t, F2 the other; both
//!    must be planes (`NotClosedForm` by pair name; the closed plane / cylinder circle edge takes the ring road below,
//!    VUGBREP3TORUS SR519).
//!    The in-face direction w_i = n_i x d_i (the face lies left of its loop about its outward normal n_i); the edge
//!    is convex when n1 . w2 < 0, concave when > 0. phi = acos(w1 . w2). A fillet of radius r sets each face back by
//!    r / tan(phi / 2) and its ball centre sits on the bisector at r / sin(phi / 2) (the cylinder blend: its axis
//!    parallel to the edge); a chamfer sets F1 back by d1 and F2 by d2 and joins the trim lines with a plane.
//! 4. Per end vertex: exactly three edges (more is VUG-BREP-3-DEGREE, owed; two refuse "only two faces meet",
//!    SR1348); the end face E (the third face) a plane;
//!    for a fillet E perpendicular to the edge (an oblique end is an ellipse on a trimmed curved face: VUG-BREP-SSI);
//!    the neighbours a (in F1) and b (in F2) lines. The trim points lie on a and b.
//! 5. `RadiusTooLarge { edge, max }`, `max` in the operation's own parameter (r; for a chamfer d1 at the given d2/d1),
//!    the smallest closed-form bound, refused when the parameter is within Tol.lin of it or past it: (i) each
//!    neighbour edge's trims, summed over every listed edge, stay inside its length; (ii) each changed region (the
//!    strip v0 v1 Q P in F1 / F2, the corner triangle V P1 P2 in E, which the arc stays inside) holds no other vertex
//!    of that face and no point of a circle edge of it. A line edge enters a region only through a vertex (it cannot
//!    cross a, b or e), so vertices and circle extremes are the whole test. (iii) Two listed edges' regions on one
//!    face that meet refuse `Contact { what: "fillet regions meet", a, b }`.
//! 6. Topology on a CLONE of the input, through the arena's own mint (so every untouched vertex, edge and face keeps
//!    its Id and Name, and the counter stays above every Id): the trim vertices, the two trim lines, the two end edges
//!    (arcs for a fillet, in the blend cylinder's own frame and u range so tess.rs's uv grid snaps onto them), the
//!    blend face; the neighbours shortened in place; e and its two vertices dropped and the arena rebuilt compacted
//!    (tess.rs and mass.rs walk every face); `validate` judges the result.
//!
//! Names: `OpKind::Fillet` / `OpKind::Chamfer` with `a` = the source edge's Id: the blend face `Role::Blend` b 0, the
//! end edges `Role::Blend` b 1 / 2, the trim lines `Role::Trim` b 1 (on F1) / 2 (on F2), the trim vertices
//! `Role::Trim` b 0 (P1) 1 (P2) 2 (Q1) 3 (Q2). The blend is found by `faces_named`. A corner (SR512) names by the
//! corner VERTEX's Id: its patch `Role::Blend` b 0, its shared trim vertices `Role::Trim` b 0 / 1 / 2 in mint order
//! (Ids are unique across vertices, edges and faces, so no corner Name meets an edge's). VUGNAMES (LEDGER SR1331): a
//! blend face's `src` is `Source::Blend { op, edge }` with the replaced edge's reference read on the INPUT (its two
//! faces), a corner patch's `Source::Corner { op, vertex }`, a ring's blend `Source::Blend`; every other face keeps its
//! src through the clone; an input edge or vertex whose reference does not mint leaves the face's `Source::Name`.
//!
//! VUGBREP3TORUS (SR519), the ring road: a listed CLOSED circle edge e (one vertex V, span TAU) between a plane P and a
//! coaxial cylinder C of the same radius R (a uv box of u span TAU, the circle at one v end, V the end of C's one seam
//! line and nothing else) is a ring; `plan` keeps every other edge. With n P's outward normal, es the unit direction
//! from the centre c0 to V, sc = +1 when C is not reversed (a boss) else -1 (a hole), h = +1 when C runs from P along
//! +n else -1 (convex iff h = -1: a boss top or a hole rim; concave: a boss base or a pocket floor), and rho the
//! parameter (r; a chamfer's d1 on the plane, d2 on the cylinder): P is trimmed to the circle rp = R + h sc rho, C by
//! r (d2) away from P. The fillet's patch is the torus in the frame (c0 + n h r, z = n, x = es), major rp, minor r,
//! u in [0, TAU] and v the exact quarter between the plane contact -h pi/2 and the cylinder contact (0 when h sc = -1,
//! else pi); the chamfer's the cone frustum (c0, z = h n, x = es), r0 = rp, k = (R - rp) / d2, v in [0, d2]; each
//! reversed when its normal opposes the sum of P's and C's outward normals. `RadiusTooLarge { edge, max }`: a shrinking
//! ring max = R and R less the furthest other edge of P from c0, a growing ring the nearest less R, and C's length
//! over its listed circles (in d1 for a chamfer); two rings, or a ring and a straight edge's region, meeting on one
//! plane refuse `Contact "fillet regions meet"`. Names by e's Id: the patch `Role::Blend` b 0, its seam (the meridian
//! circle, t = the torus v; the chamfer's line) `Role::Blend` b 1, the trim circles `Role::Trim` b 1 (on P) / 2 (on C),
//! the trim vertices `Role::Trim` b 0 (on P) / 1 (on C); C's seam is shortened in place and keeps its Id.

use crate::Refusal;
use crate::build::Seg2;
use crate::classify::{Where, area2, plane_frame, to2, where2};
use crate::curve::{Curve, Frame};
use crate::names::Source;
use crate::surface::{Surface, SurfaceKind};
use crate::topo::{Brep, CoEdge, Entity, Id, Loop, Name, OpKind, Role, UvBox};
use crate::validate::validate;
use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;
use core::f64::consts::{FRAC_PI_2, PI, TAU};
use geom_core::{SegSeg2, Segment2, Tol, Vec2, Vec3, segment_segment2};

/// Fillet each listed edge with radius `r` (the cylinder blend of a plane / plane edge; VUGBREP3TORUS (SR519): the
/// torus blend of a closed plane / cylinder circle edge).
pub fn fillet(b: &Brep, edges: &[Id], r: f64, tol: Tol) -> Result<Brep, Refusal> {
    if !(r > 0.0) || !r.is_finite() {
        return Err(Refusal::BadParam("fillet radius"));
    }
    edit(b, edges, Kind::Fillet { r }, tol)
}

/// Chamfer each listed edge: `d1` back along the face whose co-edge runs along the edge's own direction, `d2` along
/// the other face; the two trim lines joined by a plane (VUGBREP3TORUS (SR519): a closed plane / cylinder circle edge
/// takes `d1` on the plane, `d2` on the cylinder, joined by a cone frustum).
pub fn chamfer(b: &Brep, edges: &[Id], d1: f64, d2: f64, tol: Tol) -> Result<Brep, Refusal> {
    if !(d1 > 0.0) || !d1.is_finite() || !(d2 > 0.0) || !d2.is_finite() {
        return Err(Refusal::BadParam("chamfer distance"));
    }
    edit(b, edges, Kind::Chamfer { d1, d2 }, tol)
}

#[derive(Clone, Copy)]
enum Kind {
    Fillet { r: f64 },
    Chamfer { d1: f64, d2: f64 },
}

/// One end of a listed edge.
struct End {
    /// The vertex.
    v: u32,
    /// The end face E.
    face: u32,
    /// The neighbour edge on the F1 side, on the F2 side.
    adj: [u32; 2],
    /// Unit directions from the vertex along each neighbour.
    dir: [Vec3; 2],
    /// Distance along each neighbour per unit of the parameter.
    k: [f64; 2],
    /// VUGBREPCORNER (SR512): the vertex is a blended corner (no end face: `face` is u32::MAX and never read).
    corner: bool,
}

/// One listed edge, measured against the input.
struct Plan {
    e: u32,
    id: Id,
    /// F1, F2.
    f: [u32; 2],
    /// The in-face directions w1, w2.
    w: [Vec3; 2],
    t: Vec3,
    len: f64,
    convex: bool,
    phi: f64,
    /// Setback per unit of the parameter in F1, F2.
    kappa: [f64; 2],
    ends: [End; 2],
}

impl Plan {
    /// The trim point at end `j` on side `i` for parameter `rho`.
    fn point(&self, b: &Brep, j: usize, i: usize, rho: f64) -> Vec3 {
        let end = &self.ends[j];
        let p = b.vertices[end.v as usize].p + end.dir[i] * (end.k[i] * rho);
        // VUGBREPCORNER (SR512): at a corner the edge is trimmed back by the setback too (equal and perpendicular).
        if end.corner { p + self.t * (if j == 0 { rho } else { -rho }) } else { p }
    }
}

fn kind_of(b: &Brep, f: u32) -> SurfaceKind {
    b.faces[f as usize].surface.kind()
}

fn wrap(a: f64) -> f64 {
    let r = libm::fmod(a, TAU);
    if r < 0.0 { r + TAU } else { r }
}

fn edit(b: &Brep, ids: &[Id], kind: Kind, tol: Tol) -> Result<Brep, Refusal> {
    validate(b, tol)?;
    if ids.is_empty() {
        return Err(Refusal::BadParam("no edges"));
    }
    let mut es: Vec<u32> = Vec::new();
    for (i, id) in ids.iter().enumerate() {
        if ids[..i].contains(id) {
            return Err(Refusal::BadParam("an edge listed twice"));
        }
        match b.find(*id) {
            Some(Entity::Edge(e)) => es.push(e),
            _ => return Err(Refusal::BadRef { what: "fillet edge" }),
        }
    }
    // Each edge's (face, co-edge) uses and each vertex's edge count.
    let mut uses: Vec<Vec<(u32, u32)>> = vec![Vec::new(); b.edges.len()];
    for (ci, c) in b.coedges.iter().enumerate() {
        uses[c.edge as usize].push((b.loops[c.loop_ as usize].face, ci as u32));
    }
    let mut degree = vec![0u32; b.vertices.len()];
    for e in &b.edges {
        degree[e.v[0] as usize] += 1;
        if e.v[1] != e.v[0] {
            degree[e.v[1] as usize] += 1;
        }
    }

    let corner_at = corners(b, &uses, &degree, &es, kind, tol)?;
    let mut plans = Vec::new();
    // VUGBREP3TORUS (SR519): a closed plane / cylinder circle edge is a ring; every other edge is `plan`'s.
    let mut rings = Vec::new();
    for &e in &es {
        match ring(b, &uses, &degree, e, tol)? {
            Some(g) => rings.push(g),
            None => plans.push(plan(b, &uses, &degree, &corner_at, e, kind, tol)?),
        }
    }
    let rho = match kind {
        Kind::Fillet { r } => r,
        Kind::Chamfer { d1, .. } => d1,
    };
    size(b, &plans, rho, tol)?;
    ring_size(b, &rings, kind, rho, tol)?;
    meet(b, &plans, rho, tol)?;
    ring_meet(b, &rings, &plans, rho, tol)?;
    build(b, &plans, &rings, kind, rho, tol)
}

/// Measure one listed edge (steps 3 and 4 of the module doc).
fn plan(
    b: &Brep,
    uses: &[Vec<(u32, u32)>],
    degree: &[u32],
    corner_at: &[bool],
    e: u32,
    kind: Kind,
    tol: Tol,
) -> Result<Plan, Refusal> {
    let edge = &b.edges[e as usize];
    let u = &uses[e as usize];
    if u.len() != 2 {
        return Err(Refusal::CoEdgeCount { edge: edge.id, uses: u.len() as u32 });
    }
    let fwd = if !b.coedges[u[0].1 as usize].reversed { 0 } else { 1 };
    let (c1, c2) = (u[fwd], u[1 - fwd]);
    let f = [c1.0, c2.0];
    let (k1, k2) = (kind_of(b, f[0]), kind_of(b, f[1]));
    if k1 != SurfaceKind::Plane || k2 != SurfaceKind::Plane {
        return Err(Refusal::NotClosedForm { a: k1, b: k2 });
    }
    if f[0] == f[1] {
        return Err(Refusal::Unsupported("fillet of a seam edge"));
    }
    let Curve::Line { dir: t, .. } = edge.curve else {
        return Err(Refusal::Unsupported("fillet of a curved edge between planes"));
    };
    let len = edge.t1 - edge.t0;
    let n1 = plane_frame(&b.faces[f[0] as usize]).ok_or(Refusal::BadRef { what: "fillet face" })?.z;
    let n2 = plane_frame(&b.faces[f[1] as usize]).ok_or(Refusal::BadRef { what: "fillet face" })?.z;
    let w = [n1.cross(t), n2.cross(-t)];
    let fold = n1.dot(w[1]);
    if libm::fabs(fold) <= tol.ang {
        return Err(Refusal::Unsupported("fillet of a smooth edge"));
    }
    let convex = fold < 0.0;
    let phi = libm::acos(w[0].dot(w[1]).clamp(-1.0, 1.0));
    let kappa = match kind {
        Kind::Fillet { .. } => {
            let s = 1.0 / libm::tan(phi * 0.5);
            [s, s]
        }
        Kind::Chamfer { d1, d2 } => [1.0, d2 / d1],
    };
    let ce = [c1.1, c2.1];
    let mut ends: Vec<End> = Vec::new();
    for j in 0..2 {
        let v = edge.v[j];
        // VUGMERGEEDGE (SR1348): the text says what is true at each degree. A degree-2 vertex (two edges of one run,
        // two faces) no longer comes out of a boolean (bool.rs step 6c re-merges its edges); a hand-built or imported
        // body can still carry one.
        if degree[v as usize] > 3 {
            return Err(Refusal::Unsupported("fillet end vertex where more than three faces meet"));
        }
        if degree[v as usize] < 3 {
            return Err(Refusal::Unsupported("fillet end vertex where only two faces meet"));
        }
        let mut adj = [0u32; 2];
        let mut dir = [Vec3::ZERO; 2];
        let mut k = [0.0f64; 2];
        for i in 0..2 {
            let c = ce[i];
            let lp = &b.loops[b.coedges[c as usize].loop_ as usize].coedges;
            let n = lp.len();
            let pos = lp.iter().position(|&x| x == c).ok_or(Refusal::BadRef { what: "fillet loop" })?;
            let (s, _) = b.coedge_ends(c);
            let nb = if s == v { lp[(pos + n - 1) % n] } else { lp[(pos + 1) % n] };
            let a = b.coedges[nb as usize].edge;
            let ae = &b.edges[a as usize];
            if !matches!(ae.curve, Curve::Line { .. }) {
                return Err(Refusal::Unsupported("fillet end edge not a line"));
            }
            let far = if ae.v[0] == v { ae.v[1] } else { ae.v[0] };
            let d = (b.vertices[far as usize].p - b.vertices[v as usize].p).normalize()?;
            let along = d.dot(w[i]);
            if along <= tol.ang {
                return Err(Refusal::Unsupported("fillet end edge along the edge"));
            }
            adj[i] = a;
            dir[i] = d;
            k[i] = kappa[i] / along;
        }
        if corner_at[v as usize] {
            ends.push(End { v, face: u32::MAX, adj, dir, k, corner: true });
            continue;
        }
        // The end face: the neighbours' other face, the same one on both sides.
        let other = |a: u32, not: u32| uses[a as usize].iter().map(|x| x.0).find(|&x| x != not);
        let face = match (other(adj[0], f[0]), other(adj[1], f[1])) {
            (Some(x), Some(y)) if x == y && x != f[0] && x != f[1] => x,
            _ => return Err(Refusal::Unsupported("fillet end vertex where more than three faces meet")),
        };
        let ek = kind_of(b, face);
        if ek != SurfaceKind::Plane {
            let blend = match kind {
                Kind::Fillet { .. } => SurfaceKind::Cylinder,
                Kind::Chamfer { .. } => SurfaceKind::Plane,
            };
            return Err(Refusal::NotClosedForm { a: ek, b: blend });
        }
        if let Kind::Fillet { .. } = kind {
            let ne = plane_frame(&b.faces[face as usize]).ok_or(Refusal::BadRef { what: "fillet face" })?.z;
            if ne.cross(t).mag() > tol.ang {
                return Err(Refusal::Unsupported("fillet end face oblique to the edge"));
            }
        }
        ends.push(End { v, face, adj, dir, k, corner: false });
    }
    let e1 = ends.pop().ok_or(Refusal::BadRef { what: "fillet end" })?;
    let e0 = ends.pop().ok_or(Refusal::BadRef { what: "fillet end" })?;
    Ok(Plan { e, id: edge.id, f, w, t, len, convex, phi, kappa, ends: [e0, e1] })
}

/// The points of a face's edges other than `skip` that may enter a region: every edge end, and for a circle edge the
/// point of its arc furthest along `toward` (when that angle is inside the arc).
fn foreign(b: &Brep, face: u32, skip: &[u32], toward: Vec3, tol: Tol) -> Result<Vec<Vec3>, Refusal> {
    let mut out = Vec::new();
    for lp in b.face_loops(face) {
        for &ce in &b.loops[lp as usize].coedges {
            let ei = b.coedges[ce as usize].edge;
            if skip.contains(&ei) {
                continue;
            }
            let e = &b.edges[ei as usize];
            for v in e.v {
                out.push(b.vertices[v as usize].p);
            }
            match &e.curve {
                Curve::Line { .. } => {}
                Curve::Circle { f, r } => {
                    let d = toward - f.z * toward.dot(f.z);
                    if d.mag() <= tol.ang {
                        continue;
                    }
                    let th = libm::atan2(d.dot(f.y), d.dot(f.x));
                    if wrap(th - e.t0) <= e.t1 - e.t0 {
                        out.push(f.o + d.normalize()? * *r);
                    }
                }
                _ => return Err(Refusal::Unsupported("fillet beside an ellipse or NURBS edge")),
            }
        }
    }
    Ok(out)
}

fn cross2(a: Vec2, b: Vec2) -> f64 {
    a.x * b.y - a.y * b.x
}

/// RadiusTooLarge (step 5 (i) and (ii)): each plan's smallest bound, in list order.
fn size(b: &Brep, plans: &[Plan], rho: f64, tol: Tol) -> Result<(), Refusal> {
    let mut cons = vec![0.0f64; b.edges.len()];
    for p in plans {
        for end in p.ends.iter().filter(|x| !x.corner) {
            for i in 0..2 {
                cons[end.adj[i] as usize] += end.k[i];
            }
        }
    }
    for p in plans {
        let mut bound = f64::INFINITY;
        // VUGBREPCORNER (SR512): the edge outlasts its corner setbacks (s = the parameter at a corner).
        let nc = p.ends.iter().filter(|x| x.corner).count();
        if nc > 0 {
            bound = bound.min(p.len / nc as f64);
        }
        // (i) the neighbours' lengths.
        for end in p.ends.iter().filter(|x| !x.corner) {
            for i in 0..2 {
                let a = &b.edges[end.adj[i] as usize];
                bound = bound.min((a.t1 - a.t0) / cons[end.adj[i] as usize]);
            }
        }
        let v0 = b.vertices[p.ends[0].v as usize].p;
        // (ii) the strips in F1 and F2: (sigma, h) = ((q - v0) . t, (q - v0) . w_i).
        for i in 0..2 {
            let skip = [p.e, p.ends[0].adj[i], p.ends[1].adj[i]];
            let wi = p.w[i];
            let a2 = Vec2::new(p.ends[0].dir[i].dot(p.t), p.ends[0].dir[i].dot(wi));
            let c2 = Vec2::new(p.ends[1].dir[i].dot(p.t), p.ends[1].dir[i].dot(wi));
            let l2 = Vec2::new(p.len, 0.0);
            let sa = if cross2(a2, l2) >= 0.0 { 1.0 } else { -1.0 };
            let sc = if cross2(c2, -l2) >= 0.0 { 1.0 } else { -1.0 };
            for q in foreign(b, p.f[i], &skip, -wi, tol)? {
                let d = q - v0;
                let q2 = Vec2::new(d.dot(p.t), d.dot(wi));
                let between = cross2(a2, q2) * sa >= -tol.lin && cross2(c2, q2 - l2) * sc >= -tol.lin;
                if !between || q2.y < -tol.lin {
                    continue;
                }
                bound = bound.min(q2.y.max(0.0) / p.kappa[i]);
            }
        }
        // (ii) the corner triangles in E: q - V = alpha A + beta B with A, B the trim vectors per unit parameter.
        for end in p.ends.iter().filter(|x| !x.corner) {
            let vp = b.vertices[end.v as usize].p;
            let (aa, bb) = (end.dir[0] * end.k[0], end.dir[1] * end.k[1]);
            let ne = plane_frame(&b.faces[end.face as usize]).ok_or(Refusal::BadRef { what: "fillet face" })?.z;
            let mut m = ne.cross(bb - aa).normalize()?;
            if m.dot(aa) < 0.0 {
                m = -m;
            }
            let (a11, a12, a22) = (aa.dot(aa), aa.dot(bb), bb.dot(bb));
            let det = a11 * a22 - a12 * a12;
            if !(libm::fabs(det) > 0.0) {
                return Err(Refusal::Unsupported("fillet end edges parallel"));
            }
            let (ea, eb) = (tol.lin / libm::sqrt(a11), tol.lin / libm::sqrt(a22));
            for q in foreign(b, end.face, &end.adj, -m, tol)? {
                let d = q - vp;
                let (b1, b2) = (d.dot(aa), d.dot(bb));
                let al = (b1 * a22 - b2 * a12) / det;
                let be = (a11 * b2 - a12 * b1) / det;
                if al < -ea || be < -eb {
                    continue;
                }
                bound = bound.min((al + be).max(0.0));
            }
        }
        if rho > bound - tol.lin {
            return Err(Refusal::RadiusTooLarge { edge: p.id, max: bound });
        }
    }
    Ok(())
}

/// Step 5 (iii): two listed edges' regions on one face must not meet.
fn meet(b: &Brep, plans: &[Plan], rho: f64, tol: Tol) -> Result<(), Refusal> {
    // (face, plan, corners) per region.
    let mut regs: Vec<(u32, usize, Vec<Vec3>)> = Vec::new();
    for (pi, p) in plans.iter().enumerate() {
        let (v0, v1) = (b.vertices[p.ends[0].v as usize].p, b.vertices[p.ends[1].v as usize].p);
        for i in 0..2 {
            regs.push((p.f[i], pi, vec![v0, v1, p.point(b, 1, i, rho), p.point(b, 0, i, rho)]));
        }
        for (j, end) in p.ends.iter().enumerate() {
            if end.corner {
                continue;
            }
            let vp = b.vertices[end.v as usize].p;
            regs.push((end.face, pi, vec![vp, p.point(b, j, 0, rho), p.point(b, j, 1, rho)]));
        }
    }
    for x in 0..regs.len() {
        for y in x + 1..regs.len() {
            let (fx, px, cx) = (regs[x].0, regs[x].1, &regs[x].2);
            let (fy, py, cy) = (regs[y].0, regs[y].1, &regs[y].2);
            if fx != fy || px == py {
                continue;
            }
            // VUGBREPCORNER (SR512): two strips of one corner share its diagonal V - T by construction.
            let share = plans[px].ends.iter().any(|a| a.corner && plans[py].ends.iter().any(|c| c.corner && c.v == a.v));
            if share {
                continue;
            }
            let fr = plane_frame(&b.faces[fx as usize]).ok_or(Refusal::BadRef { what: "fillet face" })?;
            let px2: Vec<Vec2> = cx.iter().map(|q| to2(&fr, *q)).collect();
            let py2: Vec<Vec2> = cy.iter().map(|q| to2(&fr, *q)).collect();
            let hit = Refusal::Contact { what: "fillet regions meet", a: plans[px].id, b: plans[py].id };
            for i in 0..px2.len() {
                let s1 = Segment2::new(px2[i], px2[(i + 1) % px2.len()]);
                for k in 0..py2.len() {
                    let s2 = Segment2::new(py2[k], py2[(k + 1) % py2.len()]);
                    if segment_segment2(&s1, &s2, tol)? != SegSeg2::Disjoint {
                        return Err(hit);
                    }
                }
            }
            for (poly, pts) in [(&px2, &py2), (&py2, &px2)] {
                let segs = region(poly);
                for q in pts.iter() {
                    if where2(&segs, *q, tol)? != Where::Outside {
                        return Err(hit);
                    }
                }
            }
        }
    }
    Ok(())
}

/// A convex polygon as counter-clockwise line pieces.
fn region(poly: &[Vec2]) -> Vec<Seg2> {
    let n = poly.len();
    let segs: Vec<Seg2> = (0..n).map(|i| Seg2::Line(poly[i], poly[(i + 1) % n])).collect();
    if area2(&segs) >= 0.0 { segs } else { (0..n).rev().map(|i| Seg2::Line(poly[(i + 1) % n], poly[i])).collect() }
}

/// A straight edge from `a` to `q` between existing vertices.
fn line(w: &mut Brep, name: Name, a: Vec3, q: Vec3, va: u32, vb: u32) -> Result<u32, Refusal> {
    let d = q - a;
    let dir = d.normalize()?;
    Ok(w.add_edge(name, Curve::Line { o: a, dir }, 0.0, d.mag(), va, vb))
}

/// The (start, end) vertex of a use of an edge.
fn ends_of(w: &Brep, c: (u32, bool)) -> (u32, u32) {
    let e = &w.edges[c.0 as usize];
    if c.1 { (e.v[1], e.v[0]) } else { (e.v[0], e.v[1]) }
}

/// Order a face's co-edges into one closed loop by their vertices.
fn chain(w: &Brep, mut rest: Vec<(u32, bool)>) -> Result<Vec<(u32, bool)>, Refusal> {
    let bad = Refusal::BadRef { what: "fillet blend loop" };
    if rest.is_empty() {
        return Err(bad);
    }
    let mut out = vec![rest.remove(0)];
    while !rest.is_empty() {
        let (_, end) = ends_of(w, out[out.len() - 1]);
        let i = rest.iter().position(|&c| ends_of(w, c).0 == end).ok_or(bad)?;
        out.push(rest.remove(i));
    }
    if ends_of(w, out[out.len() - 1]).1 != ends_of(w, out[0]).0 {
        return Err(bad);
    }
    Ok(out)
}

/// Step 6: edit a clone through the arena's own mint, then rebuild it compacted and validate.
fn build(b: &Brep, plans: &[Plan], rings: &[Ring], kind: Kind, rho: f64, tol: Tol) -> Result<Brep, Refusal> {
    let op = match kind {
        Kind::Fillet { .. } => OpKind::Fillet,
        Kind::Chamfer { .. } => OpKind::Chamfer,
    };
    let (nv0, ne0) = (b.vertices.len(), b.edges.len());
    let mut w = b.clone();
    let mut lists: Vec<Vec<Vec<(u32, bool)>>> = (0..b.faces.len() as u32)
        .map(|fi| {
            b.face_loops(fi)
                .map(|lp| {
                    b.loops[lp as usize]
                        .coedges
                        .iter()
                        .map(|&ce| {
                            let c = b.coedges[ce as usize];
                            (c.edge, c.reversed)
                        })
                        .collect()
                })
                .collect()
        })
        .collect();
    let mut dead_v = vec![false; nv0];
    let mut dead_e = vec![false; ne0];
    // (neighbour edge, the vertex it leaves, the new vertex) for the shortening pass.
    let mut moves: Vec<(u32, u32, u32)> = Vec::new();
    let mut blends: Vec<(u32, u32)> = Vec::new();
    // VUGBREPCORNER (SR512): (corner vertex, face, trim vertex) minted once; per corner (vertex, the patch's co-edges,
    // the edge directions from the vertex in list order, a face of the corner for the shell).
    let mut cmap: Vec<(u32, u32, u32)> = Vec::new();
    let mut patches: Vec<(u32, Vec<(u32, bool)>, Vec<Vec3>, u32)> = Vec::new();
    for p in plans {
        let src = u32::try_from(p.id.0).map_err(|_| Refusal::BadParam("an Id past u32 in a fillet name"))?;
        let nm = |role: Role, k: u32| Name { op, role, a: src, b: k };
        let (p1, p2, q1, q2) = (p.point(b, 0, 0, rho), p.point(b, 0, 1, rho), p.point(b, 1, 0, rho), p.point(b, 1, 1, rho));
        // A corner end's trim vertex is the corner's, shared with the other plan trimming that face.
        let tv = |w: &mut Brep, cmap: &mut Vec<(u32, u32, u32)>, j: usize, i: usize, k: u32, q: Vec3| {
            let end = &p.ends[j];
            if end.corner {
                corner_vertex(w, cmap, op, b.vertices[end.v as usize].id, end.v, p.f[i], q)
            } else {
                Ok(w.add_vertex(nm(Role::Trim, k), q))
            }
        };
        let vp1 = tv(&mut w, &mut cmap, 0, 0, 0, p1)?;
        let vp2 = tv(&mut w, &mut cmap, 0, 1, 1, p2)?;
        let vq1 = tv(&mut w, &mut cmap, 1, 0, 2, q1)?;
        let vq2 = tv(&mut w, &mut cmap, 1, 1, 3, q2)?;
        let l1 = line(&mut w, nm(Role::Trim, 1), p1, q1, vp1, vq1)?;
        let l2 = line(&mut w, nm(Role::Trim, 2), p2, q2, vp2, vq2)?;
        let v0 = b.vertices[p.ends[0].v as usize].p;
        let (a0, a1, surface, reversed, uv) = match kind {
            Kind::Fillet { r } => {
                // VUGBREPCORNER (SR512): the axis is trimmed back by r at a corner end, and a corner plan's arcs
                // span exactly pi/2 (the corner is perpendicular within Tol.ang).
                let (s0, s1) = (if p.ends[0].corner { r } else { 0.0 }, if p.ends[1].corner { r } else { 0.0 });
                let cb = v0 + (p.w[0] + p.w[1]).normalize()? * (r / libm::sin(p.phi * 0.5));
                let c0 = cb + p.t * s0;
                let x = p1 - c0;
                let z = if (p2 - c0).dot(p.t.cross(x)) < 0.0 { -p.t } else { p.t };
                let f0 = Frame::new(c0, z, x)?;
                let (lx, ly, _) = f0.local(p2);
                let alpha = if s0 > 0.0 || s1 > 0.0 { FRAC_PI_2 } else { libm::atan2(ly, lx) };
                let c1 = cb + p.t * (p.len - s1);
                let a0 = w.add_edge(nm(Role::Blend, 1), Curve::Circle { f: f0, r }, 0.0, alpha, vp1, vp2);
                let a1 = w.add_edge(nm(Role::Blend, 2), Curve::Circle { f: f0.moved(c1), r }, 0.0, alpha, vq1, vq2);
                let vz = (c1 - c0).dot(f0.z);
                let uv = UvBox { u0: 0.0, u1: alpha, v0: vz.min(0.0), v1: vz.max(0.0) };
                (a0, a1, Surface::Cylinder { f: f0, r }, !p.convex, Some(uv))
            }
            Kind::Chamfer { .. } => {
                let a0 = line(&mut w, nm(Role::Blend, 1), p1, p2, vp1, vp2)?;
                let a1 = line(&mut w, nm(Role::Blend, 2), q1, q2, vq1, vq2)?;
                let mut n = p.t.cross(p2 - p1).normalize()?;
                if (n.dot(v0 - p1) > 0.0) != p.convex {
                    n = -n;
                }
                (a0, a1, Surface::Plane { f: Frame::new(p1, n, p.t)? }, false, None)
            }
        };
        // F1 / F2: the edge's co-edge becomes its trim line, in the same sense (F1's runs along t, F2's against).
        let sense = [false, true];
        for (i, li) in [l1, l2].into_iter().enumerate() {
            let lp = lists[p.f[i] as usize].iter_mut().flatten().find(|c| c.0 == p.e);
            let c = lp.ok_or(Refusal::BadRef { what: "fillet face loop" })?;
            *c = (li, sense[i]);
        }
        // E: the end edge between the co-edge that ends at the vertex and the one that starts there.
        let mut end_sense = [false; 2];
        for (j, aj) in [a0, a1].into_iter().enumerate() {
            let end = &p.ends[j];
            if end.corner {
                // VUGBREPCORNER (SR512): the corner patch takes the end face's role, in the sense the blend forces.
                end_sense[j] = j == 0;
                let d = if j == 0 { p.t } else { -p.t };
                match patches.iter_mut().find(|x| x.0 == end.v) {
                    Some(x) => {
                        x.1.push((aj, end_sense[j]));
                        x.2.push(d);
                    }
                    None => patches.push((end.v, vec![(aj, end_sense[j])], vec![d], p.f[0])),
                }
                continue;
            }
            let mut placed = false;
            for l in lists[end.face as usize].iter_mut() {
                let n = l.len();
                let at = (0..n).find(|&i| ends_of(&w, l[i]).1 == end.v && ends_of(&w, l[(i + 1) % n]).0 == end.v);
                if let Some(i) = at {
                    let rev = l[i].0 != end.adj[0];
                    l.insert(i + 1, (aj, rev));
                    end_sense[j] = rev;
                    placed = true;
                    break;
                }
            }
            if !placed {
                return Err(Refusal::BadRef { what: "fillet end face loop" });
            }
        }
        let lp = chain(&w, vec![(l1, !sense[0]), (a1, !end_sense[1]), (l2, !sense[1]), (a0, !end_sense[0])])?;
        let bf = w.add_face(nm(Role::Blend, 0), surface, reversed, uv, &[]);
        lists.push(vec![lp]);
        blends.push((bf, p.f[0]));
        for (j, (va, vb)) in [(vp1, vp2), (vq1, vq2)].into_iter().enumerate() {
            let end = &p.ends[j];
            if end.corner {
                continue;
            }
            moves.push((end.adj[0], end.v, va));
            moves.push((end.adj[1], end.v, vb));
        }
        dead_v[p.ends[0].v as usize] = true;
        dead_v[p.ends[1].v as usize] = true;
        dead_e[p.e as usize] = true;
    }
    // VUGNAMES (SR1331): the new faces' sources, named on the INPUT, in the order `blends` is pushed (one per plan,
    // then one per corner patch, then one per ring).
    let mut blend_src: Vec<Option<Source>> =
        plans.iter().map(|p| b.edge_key(p.e).ok().map(|edge| Source::Blend { op, edge: Box::new(edge) })).collect();
    blend_src.extend(patches.iter().map(|x| b.vertex_key(x.0).ok().map(|vertex| Source::Corner { op, vertex: Box::new(vertex) })));
    blend_src.extend(rings.iter().map(|g| b.edge_key(g.e).ok().map(|edge| Source::Blend { op, edge: Box::new(edge) })));
    corner_patches(b, &mut w, &mut lists, &mut blends, patches, kind, rho, op)?;
    // VUGBREP3TORUS (SR519): the rings, through the same clone, lists, moves and blends.
    ring_build(&mut w, &mut lists, &mut moves, &mut blends, &mut dead_v, &mut dead_e, rings, kind, rho, op)?;
    if blends.len() != blend_src.len() {
        return Err(Refusal::BadRef { what: "fillet blend sources" });
    }
    for (&(bf, _), src) in blends.iter().zip(blend_src) {
        if let Some(src) = src {
            w.faces[bf as usize].src = src;
        }
    }

    // Shorten the neighbours: the end at the dropped vertex moves to its trim vertex.
    for (a, old, new) in moves {
        let np = w.vertices[new as usize].p;
        let ed = &mut w.edges[a as usize];
        let Curve::Line { o, dir } = ed.curve else { return Err(Refusal::BadRef { what: "fillet neighbour" }) };
        let tp = (np - o).dot(dir);
        if ed.v[0] == old {
            ed.v[0] = new;
            ed.t0 = tp;
        } else {
            ed.v[1] = new;
            ed.t1 = tp;
        }
    }

    // Rebuild compacted: the dropped vertices and edges leave, co-edges and loops are rewritten from the lists.
    let mut out = w.clone();
    let mut vmap = vec![u32::MAX; w.vertices.len()];
    out.vertices.clear();
    for (i, v) in w.vertices.iter().enumerate() {
        if i < nv0 && dead_v[i] {
            continue;
        }
        vmap[i] = out.vertices.len() as u32;
        out.vertices.push(v.clone());
    }
    let mut emap = vec![u32::MAX; w.edges.len()];
    out.edges.clear();
    for (i, e) in w.edges.iter().enumerate() {
        if i < ne0 && dead_e[i] {
            continue;
        }
        let mut e = e.clone();
        for k in 0..2 {
            let m = vmap[e.v[k] as usize];
            if m == u32::MAX {
                return Err(Refusal::BadRef { what: "fillet dropped vertex" });
            }
            e.v[k] = m;
        }
        emap[i] = out.edges.len() as u32;
        out.edges.push(e);
    }
    out.coedges.clear();
    out.loops.clear();
    for (fi, lps) in lists.iter().enumerate() {
        let mut ls = Vec::new();
        for l in lps {
            let li = out.loops.len() as u32;
            let mut ces = Vec::new();
            for &(e, rev) in l {
                let m = emap[e as usize];
                if m == u32::MAX {
                    return Err(Refusal::BadRef { what: "fillet dropped edge" });
                }
                out.coedges.push(CoEdge { edge: m, reversed: rev, loop_: li });
                ces.push((out.coedges.len() - 1) as u32);
            }
            out.loops.push(Loop { coedges: ces, face: fi as u32 });
            ls.push(li);
        }
        let face = &mut out.faces[fi];
        face.outer = ls.first().copied().unwrap_or(u32::MAX);
        face.inner = ls.iter().skip(1).copied().collect();
    }
    for (bf, f1) in blends {
        let sh = out.shells.iter().position(|s| s.faces.contains(&f1)).ok_or(Refusal::BadRef { what: "fillet shell" })?;
        out.shells[sh].faces.push(bf);
    }
    validate(&out, tol)?;
    Ok(out)
}

// VUGBREPCORNER (SR512): the corner classification, the shared trim vertex mint, the sphere octant and the chamfer
// mitre (module doc step 2).

/// Classify every vertex carrying two or more listed edges (in list order); the blended corners come back flagged.
fn corners(
    b: &Brep,
    uses: &[Vec<(u32, u32)>],
    degree: &[u32],
    es: &[u32],
    kind: Kind,
    tol: Tol,
) -> Result<Vec<bool>, Refusal> {
    let once = |e: u32| {
        // A closed edge (a cap circle) has one vertex at both ends: it is counted once.
        let ev = b.edges[e as usize].v;
        if ev[0] == ev[1] { vec![ev[0]] } else { vec![ev[0], ev[1]] }
    };
    let mut count = vec![0u32; b.vertices.len()];
    for &e in es {
        for v in once(e) {
            count[v as usize] += 1;
        }
    }
    let mut at = vec![false; b.vertices.len()];
    let mut done = vec![false; b.vertices.len()];
    for &e in es {
        for v in once(e) {
            if done[v as usize] || count[v as usize] < 2 {
                continue;
            }
            done[v as usize] = true;
            if count[v as usize] == 2 {
                return Err(Refusal::CornerNotBlended { vertex: b.vertices[v as usize].id, reason: "partial" });
            }
            corner(b, uses, degree, es, v, kind, tol)?;
            at[v as usize] = true;
        }
    }
    Ok(at)
}

/// The unit direction from `v` along the line edge `e`.
fn away(b: &Brep, e: u32, v: u32) -> Result<Vec3, Refusal> {
    let ev = b.edges[e as usize].v;
    let far = if ev[0] == v { ev[1] } else { ev[0] };
    Ok((b.vertices[far as usize].p - b.vertices[v as usize].p).normalize()?)
}

/// One corner with three or more listed edges: the box corner, or a refusal by reason.
fn corner(
    b: &Brep,
    uses: &[Vec<(u32, u32)>],
    degree: &[u32],
    es: &[u32],
    v: u32,
    kind: Kind,
    tol: Tol,
) -> Result<(), Refusal> {
    let refuse = |reason: &'static str| Refusal::CornerNotBlended { vertex: b.vertices[v as usize].id, reason };
    let at: Vec<u32> = es.iter().copied().filter(|&e| b.edges[e as usize].v.contains(&v)).collect();
    if degree[v as usize] != 3 || at.len() != 3 {
        return Err(refuse("degree"));
    }
    let mut faces: Vec<u32> = Vec::new();
    for &e in &at {
        for &(f, _) in &uses[e as usize] {
            if !faces.contains(&f) {
                faces.push(f);
            }
        }
    }
    if faces.len() != 3 {
        return Err(refuse("oblique"));
    }
    let mut n = [Vec3::ZERO; 3];
    for (k, &f) in faces.iter().enumerate() {
        n[k] = plane_frame(&b.faces[f as usize]).ok_or(refuse("oblique"))?.z;
    }
    for (x, y) in [(0, 1), (0, 2), (1, 2)] {
        if libm::fabs(n[x].dot(n[y])) > tol.ang {
            return Err(refuse("oblique"));
        }
    }
    for (k, &f) in faces.iter().enumerate() {
        let e = at.iter().copied().find(|&e| !uses[e as usize].iter().any(|u| u.0 == f)).ok_or(refuse("oblique"))?;
        if !(n[k].dot(away(b, e, v)?) < 0.0) {
            return Err(refuse("concave"));
        }
    }
    if let Kind::Chamfer { d1, d2 } = kind {
        if libm::fabs(d1 - d2) > tol.lin {
            return Err(refuse("unequal-radii"));
        }
    }
    Ok(())
}

/// The trim vertex of `face` at corner `v`, minted on first use and named by the corner vertex's Id.
fn corner_vertex(
    w: &mut Brep,
    cmap: &mut Vec<(u32, u32, u32)>,
    op: OpKind,
    src: Id,
    v: u32,
    face: u32,
    p: Vec3,
) -> Result<u32, Refusal> {
    if let Some(&(_, _, x)) = cmap.iter().find(|c| c.0 == v && c.1 == face) {
        return Ok(x);
    }
    let a = u32::try_from(src.0).map_err(|_| Refusal::BadParam("an Id past u32 in a fillet name"))?;
    let k = cmap.iter().filter(|c| c.0 == v).count() as u32;
    let x = w.add_vertex(Name { op, role: Role::Trim, a, b: k }, p);
    cmap.push((v, face, x));
    Ok(x)
}

/// Each corner's patch: the sphere octant (fillet) or the mitre triangle (chamfer), bounded by its three end edges.
#[allow(clippy::too_many_arguments)]
fn corner_patches(
    b: &Brep,
    w: &mut Brep,
    lists: &mut Vec<Vec<Vec<(u32, bool)>>>,
    blends: &mut Vec<(u32, u32)>,
    patches: Vec<(u32, Vec<(u32, bool)>, Vec<Vec3>, u32)>,
    kind: Kind,
    rho: f64,
    op: OpKind,
) -> Result<(), Refusal> {
    for (v, ces, d, f1) in patches {
        if ces.len() != 3 || d.len() != 3 {
            return Err(Refusal::BadRef { what: "fillet corner patch" });
        }
        let vx = &b.vertices[v as usize];
        let a = u32::try_from(vx.id.0).map_err(|_| Refusal::BadParam("an Id past u32 in a fillet name"))?;
        let lp = chain(w, ces)?;
        let (surface, uv) = match kind {
            Kind::Fillet { r } => {
                let c = vx.p + (d[0] + d[1] + d[2]) * r;
                let mut f = Frame::new(c, -d[2], -d[0])?;
                if f.y.dot(d[1]) > 0.0 {
                    f = Frame::new(c, -d[2], -d[1])?;
                }
                (Surface::Sphere { f, r }, Some(UvBox { u0: 0.0, u1: FRAC_PI_2, v0: 0.0, v1: FRAC_PI_2 }))
            }
            Kind::Chamfer { .. } => {
                let o = vx.p + (d[0] + d[1]) * rho;
                (Surface::Plane { f: Frame::new(o, -(d[0] + d[1] + d[2]), d[0] - d[1])? }, None)
            }
        };
        let pf = w.add_face(Name { op, role: Role::Blend, a, b: 0 }, surface, false, uv, &[]);
        lists.push(vec![lp]);
        blends.push((pf, f1));
    }
    Ok(())
}

// VUGBREP3TORUS (SR519): the ring road (module doc, the VUGBREP3TORUS paragraph): the closed plane / cylinder circle
// edge, its torus fillet and its cone-frustum chamfer.

/// One listed closed circle edge between a plane and a coaxial cylinder, measured against the input.
struct Ring {
    e: u32,
    id: Id,
    /// The plane face P, the cylinder face C, C's seam line, the circle's one vertex V.
    p: u32,
    c: u32,
    seam: u32,
    v: u32,
    /// The circle's centre and frame axis, P's outward normal, the unit direction from the centre to V.
    c0: Vec3,
    az: Vec3,
    n: Vec3,
    es: Vec3,
    /// The circle radius R; h = +1 when C runs from P along +n (concave) else -1; sc = +1 when C is not reversed.
    rr: f64,
    h: f64,
    sc: f64,
    /// The `reversed` of e's co-edge on P, on C.
    sense: [bool; 2],
    /// The circle is at C's uv v0 (else v1); C's uv length.
    at_v0: bool,
    len: f64,
}

impl Ring {
    /// The radius P is trimmed to.
    fn rp(&self, rho: f64) -> f64 {
        self.rr + self.h * self.sc * rho
    }
}

/// How far C is trimmed back: r, or a chamfer's d2.
fn cyl_trim(kind: Kind) -> f64 {
    match kind {
        Kind::Fillet { r } => r,
        Kind::Chamfer { d2, .. } => d2,
    }
}

/// The ring of edge `e`, `None` when e is not a circle between a plane and a cylinder (then `plan` answers).
fn ring(b: &Brep, uses: &[Vec<(u32, u32)>], degree: &[u32], e: u32, tol: Tol) -> Result<Option<Ring>, Refusal> {
    let edge = &b.edges[e as usize];
    let Curve::Circle { f: cf, r: rr } = edge.curve else { return Ok(None) };
    let u = &uses[e as usize];
    if u.len() != 2 {
        return Ok(None);
    }
    let (ip, ic) = match (kind_of(b, u[0].0), kind_of(b, u[1].0)) {
        (SurfaceKind::Plane, SurfaceKind::Cylinder) => (0, 1),
        (SurfaceKind::Cylinder, SurfaceKind::Plane) => (1, 0),
        _ => return Ok(None),
    };
    let (p, c) = (u[ip].0, u[ic].0);
    let sense = [b.coedges[u[ip].1 as usize].reversed, b.coedges[u[ic].1 as usize].reversed];
    let v = edge.v[0];
    if edge.v[1] != v || libm::fabs(edge.t1 - edge.t0 - TAU) > tol.ang {
        return Err(Refusal::Unsupported("fillet of a partial circle edge"));
    }
    let oblique = Refusal::Unsupported("oblique plane / cylinder edge");
    let partial = Refusal::Unsupported("partial cylinder face");
    let n = plane_frame(&b.faces[p as usize]).ok_or(Refusal::BadRef { what: "fillet face" })?.z;
    let (Surface::Cylinder { f: yf, r: yr }, Some(uv)) = (b.faces[c as usize].surface, b.faces[c as usize].uv) else {
        return Err(partial);
    };
    let az = cf.z;
    if n.cross(az).mag() > tol.ang || yf.z.cross(az).mag() > tol.ang || libm::fabs(yr - rr) > tol.lin {
        return Err(oblique);
    }
    let d = cf.o - yf.o;
    let along = d.dot(yf.z);
    if (d - yf.z * along).mag() > tol.lin {
        return Err(oblique);
    }
    if libm::fabs(uv.u1 - uv.u0 - TAU) > tol.ang {
        return Err(partial);
    }
    let at_v0 = if libm::fabs(along - uv.v0) <= tol.lin {
        true
    } else if libm::fabs(along - uv.v1) <= tol.lin {
        false
    } else {
        return Err(partial);
    };
    let other = if at_v0 { uv.v1 } else { uv.v0 };
    let h = if (yf.z * (other - along)).dot(n) > 0.0 { 1.0 } else { -1.0 };
    let sc = if b.faces[c as usize].reversed { -1.0 } else { 1.0 };
    if degree[v as usize] != 2 {
        return Err(Refusal::Unsupported("circle edge vertex past its seam"));
    }
    let mut seam = None;
    for lp in b.face_loops(c) {
        for &ce in &b.loops[lp as usize].coedges {
            let x = b.coedges[ce as usize].edge;
            let xe = &b.edges[x as usize];
            let ux = &uses[x as usize];
            let twice = ux.len() == 2 && ux.iter().all(|y| y.0 == c);
            if x != e && twice && xe.v.contains(&v) && matches!(xe.curve, Curve::Line { .. }) {
                seam = Some(x);
            }
        }
    }
    let seam = seam.ok_or(Refusal::Unsupported("cylinder face without one seam"))?;
    let es = (b.vertices[v as usize].p - cf.o).normalize()?;
    Ok(Some(Ring {
        e,
        id: edge.id,
        p,
        c,
        seam,
        v,
        c0: cf.o,
        az,
        n,
        es,
        rr,
        h,
        sc,
        sense,
        at_v0,
        len: uv.v1 - uv.v0,
    }))
}

/// The distance from `c` to the segment `a`-`q`.
fn seg_dist(c: Vec3, a: Vec3, q: Vec3) -> f64 {
    let d = q - a;
    let l = d.dot(d);
    let t = if l > 0.0 { ((c - a).dot(d) / l).clamp(0.0, 1.0) } else { 0.0 };
    (a + d * t).dist(c)
}

/// The nearest and furthest distance from `c0` over the edges of `face` other than `skip` (all in the face's plane):
/// a line's foot and ends, a circle arc's ends and its points toward and away from `c0` inside the arc.
fn radial_range(b: &Brep, face: u32, skip: u32, c0: Vec3, tol: Tol) -> Result<Option<(f64, f64)>, Refusal> {
    let (mut lo, mut hi, mut any) = (f64::INFINITY, f64::NEG_INFINITY, false);
    for lp in b.face_loops(face) {
        for &ce in &b.loops[lp as usize].coedges {
            let ei = b.coedges[ce as usize].edge;
            if ei == skip {
                continue;
            }
            any = true;
            let e = &b.edges[ei as usize];
            let mut pts: Vec<Vec3> = e.v.iter().map(|&x| b.vertices[x as usize].p).collect();
            match &e.curve {
                Curve::Line { .. } => lo = lo.min(seg_dist(c0, pts[0], pts[1])),
                Curve::Circle { f, .. } => {
                    let d = c0 - f.o;
                    let d = d - f.z * d.dot(f.z);
                    if d.mag() > tol.lin {
                        let th = libm::atan2(d.dot(f.y), d.dot(f.x));
                        for a in [th, th + PI] {
                            let dt = wrap(a - e.t0);
                            if dt <= e.t1 - e.t0 {
                                pts.push(e.curve.point(e.t0 + dt));
                            }
                        }
                    }
                }
                _ => return Err(Refusal::Unsupported("fillet beside an ellipse or NURBS edge")),
            }
            for q in pts {
                let dq = q.dist(c0);
                lo = lo.min(dq);
                hi = hi.max(dq);
            }
        }
    }
    Ok(if any { Some((lo, hi)) } else { None })
}

/// RadiusTooLarge for the rings, in list order (max in the parameter rho: r, or a chamfer's d1).
fn ring_size(b: &Brep, rings: &[Ring], kind: Kind, rho: f64, tol: Tol) -> Result<(), Refusal> {
    let kc = cyl_trim(kind) / rho;
    for g in rings {
        let mut bound = f64::INFINITY;
        let range = radial_range(b, g.p, g.e, g.c0, tol)?;
        if g.h * g.sc < 0.0 {
            bound = bound.min(g.rr);
            if let Some((_, hi)) = range {
                bound = bound.min(g.rr - hi);
            }
        } else if let Some((lo, _)) = range {
            bound = bound.min(lo - g.rr);
        }
        // The cylinder shorter than its trims (one per listed circle on it).
        let cnt = rings.iter().filter(|x| x.c == g.c).count() as f64;
        bound = bound.min(g.len / cnt / kc);
        if rho > bound - tol.lin {
            return Err(Refusal::RadiusTooLarge { edge: g.id, max: bound });
        }
    }
    Ok(())
}

/// Two rings, or a ring and a straight edge's region, that meet on one plane face.
fn ring_meet(b: &Brep, rings: &[Ring], plans: &[Plan], rho: f64, tol: Tol) -> Result<(), Refusal> {
    let hit = |x: Id, y: Id| Refusal::Contact { what: "fillet regions meet", a: x, b: y };
    for (i, g) in rings.iter().enumerate() {
        let (rp, grow) = (g.rp(rho), g.h * g.sc > 0.0);
        for k in rings.iter().skip(i + 1).filter(|k| k.p == g.p) {
            let (rk, gk) = (k.rp(rho), k.h * k.sc > 0.0);
            let d = g.c0.dist(k.c0);
            let meets = match (grow, gk) {
                (true, true) => d <= rp + rk + tol.lin,
                (false, true) => d + rk >= rp - tol.lin,
                (true, false) => d + rp >= rk - tol.lin,
                (false, false) => true,
            };
            if meets {
                return Err(hit(g.id, k.id));
            }
        }
        for p in plans {
            let (v0, v1) = (b.vertices[p.ends[0].v as usize].p, b.vertices[p.ends[1].v as usize].p);
            let mut polys: Vec<Vec<Vec3>> = Vec::new();
            for side in 0..2 {
                if p.f[side] == g.p {
                    polys.push(vec![v0, v1, p.point(b, 1, side, rho), p.point(b, 0, side, rho)]);
                }
            }
            for (j, end) in p.ends.iter().enumerate() {
                if !end.corner && end.face == g.p {
                    polys.push(vec![b.vertices[end.v as usize].p, p.point(b, j, 0, rho), p.point(b, j, 1, rho)]);
                }
            }
            for poly in polys {
                let m = poly.len();
                let meets = if grow {
                    (0..m).any(|x| seg_dist(g.c0, poly[x], poly[(x + 1) % m]) <= rp + tol.lin)
                } else {
                    poly.iter().any(|q| q.dist(g.c0) >= rp - tol.lin)
                };
                if meets {
                    return Err(hit(g.id, p.id));
                }
            }
        }
    }
    Ok(())
}

/// Each ring's topology on the clone (mint order: the trim vertices on P and C, the trim circles, the patch's seam, the
/// patch); the seam of C is shortened by `build`'s own pass through `moves`.
#[allow(clippy::too_many_arguments)]
fn ring_build(
    w: &mut Brep,
    lists: &mut Vec<Vec<Vec<(u32, bool)>>>,
    moves: &mut Vec<(u32, u32, u32)>,
    blends: &mut Vec<(u32, u32)>,
    dead_v: &mut [bool],
    dead_e: &mut [bool],
    rings: &[Ring],
    kind: Kind,
    rho: f64,
    op: OpKind,
) -> Result<(), Refusal> {
    let dc = cyl_trim(kind);
    for g in rings {
        let src = u32::try_from(g.id.0).map_err(|_| Refusal::BadParam("an Id past u32 in a fillet name"))?;
        let nm = |role: Role, k: u32| Name { op, role, a: src, b: k };
        let rp = g.rp(rho);
        let lift = g.n * (g.h * dc);
        let (pp, pc) = (g.c0 + g.es * rp, g.c0 + lift + g.es * g.rr);
        let vp = w.add_vertex(nm(Role::Trim, 0), pp);
        let vc = w.add_vertex(nm(Role::Trim, 1), pc);
        let ep = w.add_edge(nm(Role::Trim, 1), Curve::Circle { f: Frame::new(g.c0, g.az, g.es)?, r: rp }, 0.0, TAU, vp, vp);
        let fc = Frame::new(g.c0 + lift, g.az, g.es)?;
        let ec = w.add_edge(nm(Role::Trim, 2), Curve::Circle { f: fc, r: g.rr }, 0.0, TAU, vc, vc);
        let (seam, surface, uv) = match kind {
            Kind::Fillet { r } => {
                let o = g.c0 + g.n * (g.h * r);
                let vcy = if g.h * g.sc < 0.0 { 0.0 } else { PI };
                let vpl = -g.h * FRAC_PI_2;
                let vpl = if libm::fabs(vpl - vcy) > PI { vpl + TAU } else { vpl };
                let (lo, hi) = (vpl.min(vcy), vpl.max(vcy));
                // The meridian circle at u = 0: x = es, y = n, so its t is the torus's v.
                let mf = Frame::new(o + g.es * rp, g.es.cross(g.n), g.es)?;
                let (va, vb) = if vpl < vcy { (vp, vc) } else { (vc, vp) };
                let x = w.add_edge(nm(Role::Blend, 1), Curve::Circle { f: mf, r }, lo, hi, va, vb);
                let s = Surface::Torus { f: Frame::new(o, g.n, g.es)?, major: rp, minor: r };
                (x, s, UvBox { u0: 0.0, u1: TAU, v0: lo, v1: hi })
            }
            Kind::Chamfer { d2, .. } => {
                let x = line(w, nm(Role::Blend, 1), pp, pc, vp, vc)?;
                let s = Surface::Cone { f: Frame::new(g.c0, g.n * g.h, g.es)?, r0: rp, k: (g.rr - rp) / d2 };
                (x, s, UvBox { u0: 0.0, u1: TAU, v0: 0.0, v1: d2 })
            }
        };
        // At u = pi the point is toward -es: P's outward n plus C's outward -es sc.
        let vm = (uv.v0 + uv.v1) * 0.5;
        let want = g.n - g.es * g.sc;
        let reversed = surface.du(PI, vm).cross(surface.dv(PI, vm)).dot(want) < 0.0;
        // P and C: the circle's co-edge becomes the trim circle, in the same sense.
        for (face, new, s) in [(g.p, ep, g.sense[0]), (g.c, ec, g.sense[1])] {
            let at = lists[face as usize].iter_mut().flatten().find(|x| x.0 == g.e);
            let at = at.ok_or(Refusal::BadRef { what: "fillet ring loop" })?;
            *at = (new, s);
        }
        if let Some(bx) = w.faces[g.c as usize].uv.as_mut() {
            if g.at_v0 {
                bx.v0 += dc;
            } else {
                bx.v1 -= dc;
            }
        }
        // The patch loop in order (two co-edges start at the C side's vertex, so not `chain`): P's circle, the seam
        // from P to C, C's circle, the seam back.
        let up = w.edges[seam as usize].v[0] == vp;
        let lp = vec![(ep, !g.sense[0]), (seam, !up), (ec, !g.sense[1]), (seam, up)];
        let bf = w.add_face(nm(Role::Blend, 0), surface, reversed, Some(uv), &[]);
        lists.push(vec![lp]);
        blends.push((bf, g.p));
        moves.push((g.seam, g.v, vc));
        dead_v[g.v as usize] = true;
        dead_e[g.e as usize] = true;
    }
    Ok(())
}
