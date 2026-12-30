//! CHARTER: Vug (CODEX §2, 3D) — shared-core: brep_core fillets and chamfers (VUG-BREP-3, LEDGER SR502): a
//! constant-radius rolling-ball fillet or a two-distance chamfer of straight edges between two planar faces, convex or
//! concave, every other case refused by name.
//!
//! The road, in order (each step's refusal is the answer; nothing is nudged):
//! 1. The input validates; r (or d1, d2) is positive and finite; the list is non-empty, without repeats, of edge Ids.
//! 2. VUGBREPCORNER (SR512): a vertex at the end of two or more listed edges is a CORNER. It is blended only when it
//!    is the standard convex box corner: all three of its edges listed (two that follow each other round a flat face whose walls stand
//!    square to it take the chain road's mitre, SR1690; any other two refuse `CornerNotBlended { vertex, reason: "partial" }`), degree 3 ("degree"),
//!    its three faces planes with mutually perpendicular normals within Tol.ang ("oblique"), each face's outward
//!    normal against the listed edge it does not hold, or, in a pocket's corner, each along it (SR1601: the same patch
//!    about the same centre, facing the void; "concave" names a corner whose three edges are mixed), and for a chamfer d1 == d2 within Tol.lin ("unequal-radii"; the fillet takes one r).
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
//!    FOOT-ROUND (LEDGER SR1650): on an inside edge one of them may run back from the vertex (the foot of a wall narrower than its
//!    plate): it is lengthened to its trim point instead of shortened, and E grows by the round's end.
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
    let kind = Kind::Fillet { r };
    cut_guard(b, edges, true, tol).and_then(|_| edit(b, edges, kind, tol)).or_else(|e| foot::instead(b, edges, kind, e, tol))
}

/// Chamfer each listed edge: `d1` back along the face whose co-edge runs along the edge's own direction, `d2` along
/// the other face; the two trim lines joined by a plane (VUGBREP3TORUS (SR519): a closed plane / cylinder circle edge
/// takes `d1` on the plane, `d2` on the cylinder, joined by a cone frustum).
pub fn chamfer(b: &Brep, edges: &[Id], d1: f64, d2: f64, tol: Tol) -> Result<Brep, Refusal> {
    if !(d1 > 0.0) || !d1.is_finite() || !(d2 > 0.0) || !d2.is_finite() {
        return Err(Refusal::BadParam("chamfer distance"));
    }
    let kind = Kind::Chamfer { d1, d2 };
    cut_guard(b, edges, false, tol).and_then(|_| edit(b, edges, kind, tol)).or_else(|e| foot::instead(b, edges, kind, e, tol))
}

/// CUT-CURVED (SR1559): the refusal of a fillet or chamfer along a cut cylinder face (a keyway's, a slot's or a part-way
/// flat's edge on the shaft): the blend roads take a cylinder face only as its whole uv rectangle.
pub const FILLET_CUT: &str = "the edge runs along a round face that has been cut or joined to, and a rounding or a chamfer does not follow it there; leave it square, or, where the edge is already there before that cut, ease it first";

/// Where neither the keyway nor the slot is to blame (LEDGER SR1817): a branch's saddle on a pipe, a cross hole's mouth, a flat's edge on a ring.
pub const EDGE_BENDS: &str = "a rounding or a chamfer runs along a straight edge or a round one, and this edge is neither; leave it square";

/// A listed edge one of whose faces is a cut cylinder face refuses [`FILLET_CUT`] or [`EDGE_BENDS`], but for a rim still whole round (SR1691) or one opened into arcs (SR1752), or a ball's round to be
/// rounded (SR1932).
fn cut_guard(b: &Brep, edges: &[Id], round: bool, tol: Tol) -> Result<(), Refusal> {
    for &id in edges {
        let Some(ei) = b.edges.iter().position(|e| e.id == id) else { continue };
        // RIM-AFTER-CUT (SR1691): a rim that is still a whole circle takes its road, which asks how far its wall is whole from there.
        if matches!(b.edges[ei].curve, Curve::Circle { .. }) && b.edges[ei].v[0] == b.edges[ei].v[1] {
            continue;
        }
        // RIM-OPENED (SR1752): so does one the cut has opened.
        if rim(b, ei as u32, tol).is_some() || round && ball::root(b, ei as u32, tol).is_some() || along::along(b, ei as u32, tol).is_some() {
            continue;
        }
        for c in b.coedges.iter().filter(|c| c.edge as usize == ei) {
            if crate::trim::is_cut(b, b.loops[c.loop_ as usize].face) {
                let plain = matches!(b.edges[ei].curve, Curve::Line { .. } | Curve::Circle { .. });
                return Err(Refusal::Unsupported(if plain { FILLET_CUT } else { EDGE_BENDS }));
            }
        }
    }
    Ok(())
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

    // ROOT-ON-BALL (SR1932): the rims between a ball and a round wall about a line through its middle, each by its geometry.
    if let Kind::Fillet { r } = kind {
        let mut roots: Vec<ball::Root> = Vec::new();
        let mut rest: Vec<Id> = Vec::new();
        for &e in &es {
            match ball::root(b, e, tol) {
                Some(m) if roots.iter().any(|x| x.same(&m, tol)) => {}
                Some(m) => roots.push(m),
                None => rest.push(b.edges[e as usize].id),
            }
        }
        if !roots.is_empty() {
            let mut w = if rest.is_empty() { b.clone() } else { edit(b, &rest, kind, tol)? };
            for m in &roots {
                w = ball::rounded(&w, m, r, tol)?;
            }
            return Ok(w);
        }
    }
    // ROOT-ON-ROUND (SR1938): the straight edges between a flat and a round, after the rest and one after another, each by its geometry.
    let straight: Vec<Along> = es.iter().filter_map(|&e| along::along(b, e, tol)).collect();
    if !straight.is_empty() {
        let rest: Vec<Id> = es.iter().filter(|&&e| along::along(b, e, tol).is_none()).map(|&e| b.edges[e as usize].id).collect();
        let mut w = if rest.is_empty() { b.clone() } else { edit(b, &rest, kind, tol)? };
        for m in &straight {
            w = along::eased(&w, m, kind, tol)?;
        }
        return Ok(w);
    }
    // LATHE-RIM (SR1650): the rims between two faces turned about one axis first, one after another; the rest as before (the edges
    // an operation does not touch keep their Ids).
    let (turned, rest): (Vec<Id>, Vec<Id>) = es.iter().map(|&e| b.edges[e as usize].id).partition(|id| match b.find(*id) {
        Some(Entity::Edge(e)) => is_lathe(b, &uses, e),
        _ => false,
    });
    if !turned.is_empty() {
        let mut w = b.clone();
        for id in turned {
            w = lathe(&w, id, kind, tol)?;
        }
        return if rest.is_empty() { Ok(w) } else { edit(&w, &rest, kind, tol) };
    }
    // FILLET-CHAIN (SR1524): the listed edges the whole tangent loop of a planar face take the chain road.
    if let Some(run) = chain_of(b, &es, tol) {
        return fillet_chain(b, run, kind, tol);
    }
    // CHAIN-MITRE (SR1690): so does each run of sides that meet at a corner, one after another.
    if let Some(run) = run_of(b, &es, tol) {
        // RIM-PARTED (SR1998): arcs of one opened rim, that its wall's own seam parts and that do not end square: refused here, they are the rim's road's, below.
        let m: Vec<Option<Rim>> = run.ces.iter().map(|&c| rim(b, b.coedges[c as usize].edge, tol)).collect();
        let one_rim = m.iter().all(|x| x.as_ref().zip(m[0].as_ref()).is_some_and(|(x, y)| x.same(y, tol)));
        let rest: Vec<Id> = es.iter().filter(|&&e| !run.ces.iter().any(|&c| b.coedges[c as usize].edge == e)).map(|&e| b.edges[e as usize].id).collect();
        match fillet_chain(b, run, kind, tol) {
            Err(_) if one_rim => {}
            w => return if rest.is_empty() { w } else { edit(&w?, &rest, kind, tol) },
        }
    }
    // RIM-OPENED (SR1752): the rims something has cut into arcs last, one after another, each by its geometry: a boolean mints every Id anew.
    let mut rims: Vec<Rim> = Vec::new();
    let mut rest: Vec<Id> = Vec::new();
    for &e in &es {
        match rim(b, e, tol) {
            Some(m) => {
                if !rims.iter().any(|x| x.same(&m, tol)) {
                    rims.push(m);
                }
            }
            None => rest.push(b.edges[e as usize].id),
        }
    }
    if !rims.is_empty() {
        let mut w = if rest.is_empty() { b.clone() } else { edit(b, &rest, kind, tol)? };
        for m in &rims {
            w = opened(&w, m, kind, tol).map_err(|e| opened::said_of(b, &w, e))?;
        }
        return Ok(w);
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
            // FOOT-ROUND (SR1650): at the end of an inside edge a neighbour may run back from it, along the face the round spreads
            // over: the foot of a wall that stops short of its plate's side. Its end moves out along its own line instead (k < 0).
            let back = along < -tol.ang && !convex;
            if along <= tol.ang && !back {
                return Err(Refusal::Unsupported("fillet end edge along the edge"));
            }
            adj[i] = a;
            dir[i] = d;
            k[i] = kappa[i] / along;
        }
        if k[0] < 0.0 && k[1] < 0.0 {
            return Err(Refusal::Unsupported("fillet end edge along the edge"));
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

/// FOOT-ROUND (SR1650): the least height along `w`, from 0 up, at which an edge of `face` other than `skip` crosses the strip that stands
/// on [v0, v0 + len t]: a line's lowest point over the strip, a circle's where it crosses the strip's two sides (its lowest point
/// between them is [`foreign`]'s).
fn across(b: &Brep, face: u32, skip: &[u32], v0: Vec3, t: Vec3, w: Vec3, len: f64) -> Result<f64, Refusal> {
    let mut low = f64::INFINITY;
    let at = |p: Vec3| ((p - v0).dot(t), (p - v0).dot(w));
    for ce in b.face_loops(face).flat_map(|lp| b.loops[lp as usize].coedges.iter()) {
        let ei = b.coedges[*ce as usize].edge;
        if skip.contains(&ei) {
            continue;
        }
        let e = &b.edges[ei as usize];
        let mut take = |h: f64| {
            if h >= 0.0 {
                low = low.min(h);
            }
        };
        match &e.curve {
            Curve::Line { .. } => {
                let ((s0, h0), (s1, h1)) = (at(e.curve.point(e.t0)), at(e.curve.point(e.t1)));
                for s in [0.0, len] {
                    if (s0 - s) * (s1 - s) < 0.0 {
                        take(h0 + (h1 - h0) * (s - s0) / (s1 - s0));
                    }
                }
            }
            Curve::Circle { f, r } => {
                let ((sc, _), (a, c)) = (at(f.o), (f.x.dot(t) * r, f.y.dot(t) * r));
                let m = libm::hypot(a, c);
                for s in [0.0, len] {
                    let q = (s - sc) / m;
                    if m > 0.0 && libm::fabs(q) < 1.0 {
                        for u in [libm::acos(q), -libm::acos(q)].map(|u| libm::atan2(c, a) + u) {
                            if wrap(u - e.t0) <= e.t1 - e.t0 {
                                take(at(e.curve.point(u)).1);
                            }
                        }
                    }
                }
            }
            _ => return Err(Refusal::Unsupported("fillet beside an ellipse or NURBS edge")),
        }
    }
    Ok(low)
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
                cons[end.adj[i] as usize] += end.k[i].max(0.0); // a lengthened neighbour gives nothing up (SR1650)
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
                if end.k[i] > 0.0 {
                    bound = bound.min((a.t1 - a.t0) / cons[end.adj[i] as usize]);
                }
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
            // FOOT-ROUND (SR1650): past a lengthened neighbour the strip is bounded by no edge of its own, so one of the face's may
            // cross it with neither end inside (the plate's side).
            if p.ends.iter().any(|x| !x.corner && x.k[i] < 0.0) {
                bound = bound.min(across(b, p.f[i], &skip, v0, p.t, wi, p.len)? / p.kappa[i]);
            }
        }
        // (ii) the corner triangles in E: q - V = alpha A + beta B with A, B the trim vectors per unit parameter.
        for end in p.ends.iter().filter(|x| !x.corner) {
            bound = bound.min(corner_room(b, end.face, &end.adj, end.v, end.dir[0] * end.k[0], end.dir[1] * end.k[1], tol)?);
        }
        if rho > bound - tol.lin {
            return Err(Refusal::RadiusTooLarge { edge: p.id, max: bound });
        }
    }
    Ok(())
}

/// The largest parameter at which the triangle from `v` along `aa` and `bb` (both per unit of it) in the flat face `face` holds no point
/// of its edges but `adj`.
fn corner_room(b: &Brep, face: u32, adj: &[u32], v: u32, aa: Vec3, bb: Vec3, tol: Tol) -> Result<f64, Refusal> {
    let vp = b.vertices[v as usize].p;
    let ne = plane_frame(&b.faces[face as usize]).ok_or(Refusal::BadRef { what: "fillet face" })?.z;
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
    let mut bound = f64::INFINITY;
    for q in foreign(b, face, adj, -m, tol)? {
        let d = q - vp;
        let (b1, b2) = (d.dot(aa), d.dot(bb));
        let al = (b1 * a22 - b2 * a12) / det;
        let be = (a11 * b2 - a12 * b1) / det;
        if al < -ea || be < -eb {
            continue;
        }
        bound = bound.min((al + be).max(0.0));
    }
    Ok(bound)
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

// FILLET-FILE-CAP SR1524: the fillet in files by what each part is; every item reachable as before.
mod along; // ROOT-ON-ROUND (SR1938): a straight edge between a flat and a round
mod ball; // ROOT-ON-BALL (SR1932): the root of a neck on a ball, the mouth of a hole through one
mod build;
mod chain; // FILLET-CHAIN (SR1524): the chain road
mod corner;
pub use chain::LEANS;
pub use foot::{ROUND_AND_STRAIGHT, THIRD_ROUNDING};
mod foot; // WEB-FOOT (SR1989): the edges the edge road refuses for what stands at their ends
mod lathe; // LATHE-RIM (SR1650): a rim between two faces turned about one axis
mod opened; // RIM-OPENED (SR1752): a rim something has cut into arcs
mod ring;
use along::Along;
use build::*;
use chain::{chain_of, fillet_chain, run_of};
use corner::*;
use lathe::{is_lathe, lathe};
use opened::{Rim, opened, rim};
pub use opened::{rim_of, rim_pieces, turn_of};
use ring::*;
