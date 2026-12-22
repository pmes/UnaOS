//! Fillet: the chain road (FILLET-CHAIN, LEDGER SR1524). A tangent chain of line and arc edges, the whole loop of a planar
//! face F, each edge's other face a wall perpendicular to F (a line's a plane, an arc's its own cylinder about an axis
//! along F's normal), every wall on one side of F: the floor of a rounded pocket, the base of a rounded box, the rim of a
//! rounded boss.
//!
//! FOOT-ALL-ROUND (LEDGER SR1667): the foot of a post or a clip that stands on F, every side listed, may have sharp upright corners. F goes
//! on round the outside of such a corner V, so the ball that rounds one side rolls about V to the next: its centre runs a circle of
//! radius r about the upright edge, and the blend there is the torus patch about that edge, major = minor = r, u from one side's w_F to
//! the other's, v from F's contact (-pi/2) up to the point V + r w_W on the edge itself (-pi), where the patch closes. (A chamfer's is
//! the cone about the edge from radius d1 on F to its point d2 up.) F is trimmed there by the arc of radius r about V. A corner that
//! turns the other way (the foot of an inside corner, where two rounds would meet in a mitre) is not a chain and takes the edge road
//! as before; so does every convex loop with a sharp corner.
//!
//! With n F's outward normal, at a point of edge k (traversed as F's loop runs, direction d): w_F = n x d into F, w_W
//! = n_W x (-d) into the wall (the wall's loop runs the other way), w_W = +-n the same for every edge. The ball of
//! radius r rolls at C = p + r (w_F + w_W): F is trimmed to the chain offset by r into F (a line moved by r w_F, an arc
//! of radius R + s r, s = +1 when F lies outside the arc's circle), the walls to the chain moved by r w_W.
//! * A line's blend is the cylinder of radius r about the ball centres' line, in the frame (C at the line's start,
//!   z = w_W x w_F, x = -w_W): u in [0, pi/2] from F's contact to the wall's, v along z (the edge road's cylinder).
//! * An arc's blend is the torus patch about the arc's axis: centre c + r w_W, z = w_W, x the arc frame's x, major
//!   R + s r, minor r; u the arc's own parameter (its negative when the arc's frame turns against z), v the quarter
//!   from F's contact (-pi/2) to the wall's (0 when s = -1, -pi when s = +1).
//! * At each junction vertex V (tangent within Tol.ang, three edges: the chain's two and the wall seam, a line along n)
//!   ONE meridian edge, the quarter circle about C_V from F's trim vertex V + r w_F to the wall's V + r w_W, in the frame
//!   (C_V, w_W x w_F, -w_W): both blends meeting there take it, in opposite senses; the seam is shortened to the wall's
//!   trim vertex.
//! * Each chain edge is replaced in F by its offset (same parameters, same co-edge sense) and in its wall by its moved
//!   copy; a cylinder wall's uv box moves by r. The arena is rebuilt by the edge road's own `finish`.
//!
//! FILLET-CHAIN-CHAMFER (LEDGER SR1561): a chamfer of the chain takes d1 into F and d2 along the walls where the fillet
//! takes r both ways: F trimmed by d1, the walls moved by d2, a line's blend the plane through its two trim lines, an
//! arc's the cone frustum about the arc's axis (frame (c, w_W, the arc frame's x), r0 = R + s d1 on F, k = -s d1 / d2, v
//! in [0, d2]), each junction's meridian the straight ruling from F's trim vertex to the wall's.
//!
//! Refused by name: a wall not perpendicular to F or
//! an arc's wall not its own cylinder, walls on both sides of F, a seam that is not a line along n (`Unsupported`);
//! `RadiusTooLarge { edge, max }` in closed form (r, or d1 on F and d2 on a seam): a shrinking arc's R, a seam's length,
//! the distance from the chain to the nearest vertex of F off the chain.
//!
//! Names: by the chain edge's Id the blend `Role::Blend` b 0, F's trim `Role::Trim` b 1, the wall's b 2; by the
//! junction vertex's Id the meridian `Role::Blend` b 1, F's trim vertex `Role::Trim` b 0, the wall's b 1; at a sharp corner also the
//! patch `Role::Blend` b 0, the next side's meridian b 2 and trim vertex b 2, and F's arc `Role::Trim` b 3, the patch's source
//! `Source::Corner`. A blend's
//! source is `Source::Blend` with the chain edge's reference read on the input.

use super::*;
use crate::classify::outward;

/// One junction of the chain: the vertex, F's direction into F there, the seam edge; at a sharp corner the next link's direction into F.
struct Joint {
    v: u32,
    wf: Vec3,
    next: Option<Vec3>,
    seam: u32,
}

/// One chain edge, in F's loop order: the edge, its co-edge sense in F, its wall face and that co-edge sense, the
/// joints at its traversal start and end (indices into the joints), and for an arc (centre, radius, s, frame).
struct Link {
    e: u32,
    rev_f: bool,
    wall: u32,
    rev_w: bool,
    start: usize,
    end: usize,
    arc: Option<(Vec3, f64, f64, Frame)>,
}

/// The chain on F's loop `lp` when the listed edges `es` are exactly that loop's edges, every junction tangent; None
/// otherwise (the edge road takes the edges).
pub(super) fn chain_of(b: &Brep, es: &[u32], tol: Tol) -> Option<(u32, u32)> {
    for (li, l) in b.loops.iter().enumerate() {
        if l.coedges.len() < 2 || l.coedges.len() != es.len() {
            continue;
        }
        let face = l.face;
        if !matches!(b.faces[face as usize].surface, Surface::Plane { .. }) {
            continue;
        }
        if !l.coedges.iter().all(|&ce| es.contains(&b.coedges[ce as usize].edge)) {
            continue;
        }
        let n = l.coedges.len();
        let round = l.coedges.iter().any(|&ce| matches!(b.edges[b.coedges[ce as usize].edge as usize].curve, Curve::Circle { .. }));
        let Some(up) = plane_frame(&b.faces[face as usize]).map(|f| f.z) else { continue };
        // Per junction: tangent, or a corner F goes round the outside of (its loop turns right there).
        let (mut tangent, mut chain) = (true, true);
        for k in 0..n {
            let (Some(x), Some(y)) = (dir_at(b, l.coedges[k], true), dir_at(b, l.coedges[(k + 1) % n], false)) else { return None };
            let t = x.cross(y);
            if !(x.dot(y) > 0.0 && t.magnitude() <= tol.ang) {
                tangent = false;
                chain &= t.dot(up) < -tol.ang;
            }
        }
        if tangent && round {
            return Some((face, li as u32));
        }
        // FOOT-ALL-ROUND (SR1667): only where the walls stand up from F.
        let stands = |ce: u32| {
            let e = b.coedges[ce as usize].edge;
            let p = b.vertices[b.edges[e as usize].v[0] as usize].p;
            let wall = b.coedges.iter().find(|c| c.edge == e && b.loops[c.loop_ as usize].face != face).map(|c| b.loops[c.loop_ as usize].face);
            wall.and_then(|w| outward(&b.faces[w as usize], p).ok()).zip(dir_at(b, ce, b.coedges[ce as usize].reversed)).is_some_and(|(nw, d)| nw.cross(-d).dot(up) > 0.0)
        };
        if chain && !tangent && l.coedges.iter().all(|&ce| stands(ce)) {
            return Some((face, li as u32));
        }
    }
    None
}

/// The unit traversal direction of co-edge `ce` at its end (`at_end`) or start (a circle's tangent is r long: normalised).
fn dir_at(b: &Brep, ce: u32, at_end: bool) -> Option<Vec3> {
    let c = b.coedges[ce as usize];
    let e = &b.edges[c.edge as usize];
    let t = if at_end != c.reversed { e.t1 } else { e.t0 };
    let d = e.curve.tangent(t)?.normalize().ok()?;
    Some(if c.reversed { -d } else { d })
}

/// Fillet the chain on F's loop `lp` with radius `r` (the module doc).
pub(super) fn fillet_chain(b: &Brep, face: u32, lp: u32, kind: Kind, tol: Tol) -> Result<Brep, Refusal> {
    // FILLET-CHAIN-CHAMFER (LEDGER SR1561): a chamfer takes d1 into F and d2 along the walls where a fillet takes r both
    // ways; its blend is a plane per line and a cone frustum per arc, its junctions straight rulings.
    let (df, dw, op, round) = match kind {
        Kind::Fillet { r } => (r, r, OpKind::Fillet, true),
        Kind::Chamfer { d1, d2 } => (d1, d2, OpKind::Chamfer, false),
    };
    let unsupported = |why: &'static str| Refusal::Unsupported(why);
    let fface = &b.faces[face as usize];
    let n = outward(fface, b.vertices[b.edges[b.coedges[b.loops[lp as usize].coedges[0] as usize].edge as usize].v[0] as usize].p)?;
    let ces = b.loops[lp as usize].coedges.clone();
    let m = ces.len();
    // The wall face and co-edge of each chain edge.
    let other = |e: u32| -> Result<(u32, bool), Refusal> {
        let mut found = None;
        for (ci, c) in b.coedges.iter().enumerate() {
            let f = b.loops[c.loop_ as usize].face;
            if c.edge == e && f != face {
                found = Some((f, c.reversed, ci));
            }
        }
        found.map(|x| (x.0, x.1)).ok_or(Refusal::BadRef { what: "fillet chain wall" })
    };
    // Junction j is the vertex where link j ends and link j + 1 starts.
    let mut links: Vec<Link> = Vec::with_capacity(m);
    let mut joints: Vec<Joint> = Vec::with_capacity(m);
    let mut ww: Option<Vec3> = None;
    for k in 0..m {
        let c = b.coedges[ces[k] as usize];
        let e = &b.edges[c.edge as usize];
        let (wall, rev_w) = other(c.edge)?;
        let end_v = if c.reversed { e.v[0] } else { e.v[1] };
        let d = dir_at(b, ces[k], true).ok_or(unsupported("fillet chain: an edge with no tangent"))?;
        let p = b.vertices[end_v as usize].p;
        let wf = n.cross(d);
        let nw = outward(&b.faces[wall as usize], p)?;
        let w = nw.cross(-d);
        if libm::fabs(w.dot(n)) < 1.0 - tol.ang {
            return Err(unsupported("fillet chain: a wall not perpendicular to the face"));
        }
        let w = if w.dot(n) > 0.0 { n } else { -n };
        match ww {
            None => ww = Some(w),
            Some(x) if x.dot(w) < 0.0 => return Err(unsupported("fillet chain: walls on both sides of the face")),
            _ => {}
        }
        let arc = match (&e.curve, b.faces[wall as usize].surface) {
            (Curve::Line { .. }, Surface::Plane { .. }) => None,
            (&Curve::Circle { f, r: rr }, Surface::Cylinder { f: cf, r: cr }) => {
                let axis_off = (f.o - cf.o) - cf.z * (f.o - cf.o).dot(cf.z);
                if libm::fabs(rr - cr) > tol.lin || axis_off.magnitude() > tol.lin || f.z.cross(n).magnitude() > tol.ang {
                    return Err(unsupported("fillet chain: an arc's wall not its own cylinder"));
                }
                let s = if wf.dot(p - f.o) > 0.0 { 1.0 } else { -1.0 };
                if s < 0.0 && df >= rr - tol.lin {
                    return Err(Refusal::RadiusTooLarge { edge: e.id, max: rr });
                }
                Some((f.o, rr, s, f))
            }
            (Curve::Line { .. }, _) => return Err(unsupported("fillet chain: a line's wall not a plane")),
            _ => return Err(unsupported("fillet chain: an arc's wall not its own cylinder")),
        };
        // The junction at the end of link k: its seam, the third edge there, a line along n longer than r.
        let seam = (0..b.edges.len() as u32)
            .find(|&s| {
                let x = &b.edges[s as usize];
                (x.v[0] == end_v || x.v[1] == end_v) && ces.iter().all(|&ce| b.coedges[ce as usize].edge != s)
            })
            .ok_or(unsupported("fillet chain: a junction without a seam"))?;
        let sx = &b.edges[seam as usize];
        let Curve::Line { dir, .. } = sx.curve else { return Err(unsupported("fillet chain: a seam that is not a line along the normal")) };
        if dir.cross(n).magnitude() > tol.ang {
            return Err(unsupported("fillet chain: a seam that is not a line along the normal"));
        }
        if sx.t1 - sx.t0 <= dw + tol.lin {
            return Err(Refusal::RadiusTooLarge { edge: sx.id, max: sx.t1 - sx.t0 });
        }
        let d2 = dir_at(b, ces[(k + 1) % m], false).ok_or(unsupported("fillet chain: an edge with no tangent"))?;
        let next = (d.dot(d2) <= 0.0 || d.cross(d2).magnitude() > tol.ang).then(|| n.cross(d2));
        joints.push(Joint { v: end_v, wf, next, seam });
        links.push(Link { e: c.edge, rev_f: c.reversed, wall, rev_w, start: (k + m - 1) % m, end: k, arc });
    }
    let ww = ww.ok_or(Refusal::BadRef { what: "fillet chain" })?;
    // No vertex of F off the chain within r of it.
    let on: Vec<u32> = joints.iter().map(|j| j.v).collect();
    let mut nearest = f64::INFINITY;
    for l in b.face_loops(face) {
        for &ce in &b.loops[l as usize].coedges {
            for &v in &b.edges[b.coedges[ce as usize].edge as usize].v {
                if on.contains(&v) {
                    continue;
                }
                let q = b.vertices[v as usize].p;
                for k in &links {
                    nearest = nearest.min(dist_to(b, k.e, q));
                }
            }
            // FOOT-ALL-ROUND (SR1667): nor a side of F passing the chain, nor a hole beside it, whose vertices all stand farther off.
            if ces.contains(&ce) {
                continue;
            }
            for k in &links {
                nearest = nearest.min(apart(b, k.e, b.coedges[ce as usize].edge));
            }
        }
    }
    if nearest <= df + tol.lin {
        return Err(Refusal::RadiusTooLarge { edge: b.edges[links[0].e as usize].id, max: nearest });
    }

    let (nv0, ne0) = (b.vertices.len(), b.edges.len());
    let mut w = b.clone();
    let mut lists: Vec<Vec<Vec<(u32, bool)>>> = (0..b.faces.len() as u32)
        .map(|fi| b.face_loops(fi).map(|l| b.loops[l as usize].coedges.iter().map(|&ce| (b.coedges[ce as usize].edge, b.coedges[ce as usize].reversed)).collect()).collect())
        .collect();
    let mut dead_v = vec![false; nv0];
    let mut dead_e = vec![false; ne0];
    let mut moves: Vec<(u32, u32, u32)> = Vec::new();
    let mut blends: Vec<(u32, u32)> = Vec::new();
    let mut srcs: Vec<Option<Source>> = Vec::new();
    let mut corners: Vec<(u32, Option<Source>)> = Vec::new();
    let nm = |role: Role, a: Id, k: u32| -> Result<Name, Refusal> {
        Ok(Name { op, role, a: u32::try_from(a.0).map_err(|_| Refusal::BadParam("an Id past u32 in a fillet name"))?, b: k })
    };
    // The joints' trim vertices and meridians; `pf` and `mer` as the link that ends there has them, `pn` and `men` as the one that starts.
    let mut pf = Vec::with_capacity(m);
    let mut pw = Vec::with_capacity(m);
    let mut mer = Vec::with_capacity(m);
    let (mut pn, mut men) = (Vec::with_capacity(m), Vec::with_capacity(m));
    for j in &joints {
        let vx = &b.vertices[j.v as usize];
        let (pa, pq) = (vx.p + j.wf * df, vx.p + ww * dw);
        let a = w.add_vertex(nm(Role::Trim, vx.id, 0)?, pa);
        let q = w.add_vertex(nm(Role::Trim, vx.id, 1)?, pq);
        if round {
            let f = Frame::new(vx.p + (j.wf + ww) * df, ww.cross(j.wf), -ww)?;
            mer.push(w.add_edge(nm(Role::Blend, vx.id, 1)?, Curve::Circle { f, r: df }, 0.0, FRAC_PI_2, a, q));
        } else {
            let len = (pq - pa).magnitude();
            mer.push(w.add_edge(nm(Role::Blend, vx.id, 1)?, Curve::Line { o: pa, dir: (pq - pa).normalize()? }, 0.0, len, a, q));
        }
        // FOOT-ALL-ROUND (SR1667): the corner's own patch, and what the next side starts from.
        if let Some(wn) = j.next {
            let pc = vx.p + wn * df;
            let c = w.add_vertex(nm(Role::Trim, vx.id, 2)?, pc);
            let other = if round {
                w.add_edge(nm(Role::Blend, vx.id, 2)?, Curve::Circle { f: Frame::new(vx.p + (wn + ww) * df, ww.cross(wn), -ww)?, r: df }, 0.0, FRAC_PI_2, c, q)
            } else {
                w.add_edge(nm(Role::Blend, vx.id, 2)?, Curve::Line { o: pc, dir: (pq - pc).normalize()? }, 0.0, (pq - pc).magnitude(), c, q)
            };
            // About the edge, up from F: from this side's w_F the short way to the next's.
            let z = if j.wf.cross(wn).dot(ww) > 0.0 { ww } else { -ww };
            let turn = libm::atan2(j.wf.cross(wn).magnitude(), j.wf.dot(wn));
            let arc = w.add_edge(nm(Role::Trim, vx.id, 3)?, Curve::Circle { f: Frame::new(vx.p, z, j.wf)?, r: df }, 0.0, turn, a, c);
            let up = z.dot(ww) > 0.0;
            let f = Frame::new(vx.p + if round { ww * df } else { Vec3::ZERO }, ww, j.wf)?;
            let (u0, u1) = if up { (0.0, turn) } else { (-turn, 0.0) };
            let (surface, uv) = if round {
                (Surface::Torus { f, major: df, minor: df }, UvBox { u0, u1, v0: -PI, v1: -FRAC_PI_2 })
            } else {
                (Surface::Cone { f, r0: df, k: -df / dw }, UvBox { u0, u1, v0: 0.0, v1: dw })
            };
            // Outward is F's side and away from the edge.
            let (um, vm) = (0.5 * (u0 + u1), 0.5 * (uv.v0 + uv.v1));
            let reversed = surface.normal(um, vm)?.dot(n + (j.wf + wn).normalize()?) < 0.0;
            // F's loop runs from this side's trim to the next's along the arc; the patch runs it back.
            let of = &mut lists[face as usize];
            let l = of.iter_mut().find(|l| l.iter().any(|c| c.0 == b.coedges[ces[0] as usize].edge)).ok_or(Refusal::BadRef { what: "fillet chain loop" })?;
            let at = l.iter().position(|c| ends_of(&w, *c).1 == j.v).ok_or(Refusal::BadRef { what: "fillet chain corner" })?;
            l.insert(at + 1, (arc, false));
            let mine = w.edges.len() as u32 - 3;
            let pat = w.add_face(nm(Role::Blend, vx.id, 0)?, surface, reversed, Some(uv), &[]);
            lists.push(vec![vec![(arc, true), (mine, false), (other, true)]]);
            corners.push((pat, b.vertex_key(j.v).ok().map(|vertex| Source::Corner { op, vertex: Box::new(vertex) })));
            pn.push(c);
            men.push(other);
        } else {
            pn.push(a);
            men.push(w.edges.len() as u32 - 1);
        }
        pf.push(a);
        pw.push(q);
        moves.push((j.seam, j.v, q));
        dead_v[j.v as usize] = true;
    }
    for k in &links {
        let e = b.edges[k.e as usize].clone();
        // Joint index of the edge's own v[0] / v[1].
        let (j0, j1) = if k.rev_f { (k.end, k.start) } else { (k.start, k.end) };
        let (ft_curve, wt_curve) = match (e.curve, k.arc) {
            (Curve::Line { o, dir }, None) => {
                let wf = joints[k.end].wf;
                (Curve::Line { o: o + wf * df, dir }, Curve::Line { o: o + ww * dw, dir })
            }
            (Curve::Circle { f, r: rr }, Some((_, _, s, _))) => (Curve::Circle { f, r: rr + s * df }, Curve::Circle { f: f.moved(f.o + ww * dw), r: rr }),
            _ => return Err(Refusal::BadRef { what: "fillet chain curve" }),
        };
        let (f0, f1) = if k.rev_f { (pf[k.end], pn[k.start]) } else { (pn[k.start], pf[k.end]) };
        let ft = w.add_edge(nm(Role::Trim, e.id, 1)?, ft_curve, e.t0, e.t1, f0, f1);
        let wt = w.add_edge(nm(Role::Trim, e.id, 2)?, wt_curve, e.t0, e.t1, pw[j0], pw[j1]);
        for (fc, new, rev) in [(face, ft, k.rev_f), (k.wall, wt, k.rev_w)] {
            let c = lists[fc as usize].iter_mut().flatten().find(|c| c.0 == k.e).ok_or(Refusal::BadRef { what: "fillet chain loop" })?;
            *c = (new, rev);
        }
        // A cylinder wall's uv box: the end at the old edge moves by r along the wall.
        if let (Surface::Cylinder { f: cf, .. }, Some(uv)) = (w.faces[k.wall as usize].surface, w.faces[k.wall as usize].uv) {
            let v_old = (b.vertices[e.v[0] as usize].p - cf.o).dot(cf.z);
            let v_new = v_old + dw * ww.dot(cf.z);
            let mut nu = uv;
            if libm::fabs(uv.v0 - v_old) <= tol.lin {
                nu.v0 = v_new;
            } else if libm::fabs(uv.v1 - v_old) <= tol.lin {
                nu.v1 = v_new;
            } else {
                return Err(unsupported("fillet chain: an arc not at its wall's end"));
            }
            w.faces[k.wall as usize].uv = Some(nu);
        }
        // The blend surface.
        let (surface, uv) = match k.arc {
            // FILLET-CHAIN-CHAMFER (SR1561): the plane through the two trim lines; the cone through the two trim circles.
            None if !round => {
                let wf = joints[k.end].wf;
                let p0 = b.vertices[e.v[0] as usize].p;
                let Curve::Line { dir, .. } = b.edges[k.e as usize].curve else { return Err(Refusal::BadRef { what: "chamfer chain line" }) };
                let z = dir.cross(ww * dw - wf * df).normalize()?;
                (Surface::Plane { f: Frame::new(p0 + wf * df, z, dir)? }, UvBox { u0: 0.0, u1: 0.0, v0: 0.0, v1: 0.0 })
            }
            Some((c, rr, s, af)) if !round => {
                let along = af.z.dot(ww) > 0.0;
                let cf = Frame::new(c, ww, af.x)?;
                let (u0, u1) = if along { (e.t0, e.t1) } else { (-e.t1, -e.t0) };
                (Surface::Cone { f: cf, r0: rr + s * df, k: -s * df / dw }, UvBox { u0, u1, v0: 0.0, v1: dw })
            }
            None => {
                let wf = joints[k.end].wf;
                let c0 = b.vertices[e.v[0] as usize].p + (wf + ww) * df;
                let f0 = Frame::new(c0, ww.cross(wf), -ww)?;
                let len = (b.vertices[e.v[1] as usize].p - b.vertices[e.v[0] as usize].p).dot(f0.z);
                (Surface::Cylinder { f: f0, r: df }, UvBox { u0: 0.0, u1: FRAC_PI_2, v0: len.min(0.0), v1: len.max(0.0) })
            }
            Some((c, rr, s, af)) => {
                let along = af.z.dot(ww) > 0.0;
                let tf = Frame::new(c + ww * df, ww, af.x)?;
                let (u0, u1) = if along { (e.t0, e.t1) } else { (-e.t1, -e.t0) };
                let (v0, v1) = if s < 0.0 { (-FRAC_PI_2, 0.0) } else { (-PI, -FRAC_PI_2) };
                (Surface::Torus { f: tf, major: rr + s * df, minor: df }, UvBox { u0, u1, v0, v1 })
            }
        };
        let (um, vm) = (0.5 * (uv.u0 + uv.u1), 0.5 * (uv.v0 + uv.v1));
        let flat = matches!(surface, Surface::Plane { .. });
        let pm = if flat { b.vertices[e.v[0] as usize].p + (joints[k.end].wf * df + ww * dw) * 0.5 } else { surface.point(um, vm) };
        let toward = outward(&b.faces[face as usize], pm)? + outward(&b.faces[k.wall as usize], b.vertices[e.v[0] as usize].p)?;
        let reversed = surface.normal(um, vm)?.dot(toward) < 0.0;
        // The blend's loop: F's trim and the wall's trim against their senses there, the meridians between.
        let ft_use = (ft, !k.rev_f);
        let at_end = ends_of(&w, ft_use).1;
        let (first, last) = if at_end == pf[k.end] { (mer[k.end], men[k.start]) } else { (men[k.start], mer[k.end]) };
        let lp = super::chain(&w, vec![ft_use, (first, false), (wt, !k.rev_w), (last, true)])?;
        let bf = w.add_face(nm(Role::Blend, e.id, 0)?, surface, reversed, if flat { None } else { Some(uv) }, &[]);
        lists.push(vec![lp]);
        blends.push((bf, face));
        srcs.push(b.edge_key(k.e).ok().map(|edge| Source::Blend { op, edge: Box::new(edge) }));
        dead_e[k.e as usize] = true;
    }
    for (pat, src) in corners {
        blends.push((pat, face));
        srcs.push(src);
    }
    for (&(bf, _), src) in blends.iter().zip(srcs) {
        if let Some(src) = src {
            w.faces[bf as usize].src = src;
        }
    }
    finish(w, &lists, &moves, &blends, &dead_v, &dead_e, nv0, ne0, tol)
}

/// The distance from `q` to edge `e`'s curve over its parameter range (a line segment, a circle arc).
fn dist_to(b: &Brep, e: u32, q: Vec3) -> f64 {
    let x = &b.edges[e as usize];
    match x.curve {
        Curve::Line { o, dir } => {
            let t = (q - o).dot(dir).clamp(x.t0, x.t1);
            (q - (o + dir * t)).magnitude()
        }
        Curve::Circle { f, r } => {
            let (a, c, h) = f.local(q);
            let t = wrap(libm::atan2(c, a) - x.t0);
            if t <= x.t1 - x.t0 {
                libm::hypot(libm::hypot(a, c) - r, h)
            } else {
                (q - x.curve.point(x.t0)).magnitude().min((q - x.curve.point(x.t1)).magnitude())
            }
        }
        _ => 0.0,
    }
}

/// How far apart, at least, chain edge `e` and another edge `o` of the same flat face pass, apart from what their ends say: a line's nearest
/// point to the other's ends and centre, a circle's to the other's line or centre. Two edges of one face do not cross.
fn apart(b: &Brep, e: u32, o: u32) -> f64 {
    let (x, y) = (&b.edges[e as usize], &b.edges[o as usize]);
    let ends = |e: u32| b.edges[e as usize].v.map(|v| b.vertices[v as usize].p);
    let mut near = ends(e).into_iter().map(|p| dist_to(b, o, p)).fold(f64::INFINITY, f64::min);
    // A round edge comes nearest to another edge along the line from its centre.
    for (round, other) in [(x, o), (y, e)] {
        let Curve::Circle { f, r } = &round.curve else { continue };
        let foot = match &b.edges[other as usize].curve {
            Curve::Line { o, dir } => {
                let z = &b.edges[other as usize];
                *o + *dir * (f.o - *o).dot(*dir).clamp(z.t0, z.t1)
            }
            Curve::Circle { f: g, r: q } => {
                let d = g.o - f.o;
                let l = d.magnitude();
                if l <= *r {
                    continue; // one round the other: their ends and the other pairing answer
                }
                g.o - d * (q / l)
            }
            _ => return 0.0,
        };
        if dist_to(b, other, foot) > 1e-9 {
            continue;
        }
        let d = foot - f.o;
        let l = d.magnitude();
        let on = f.o + d * (r / l);
        if l > 0.0 && dist_to(b, if other == o { e } else { o }, on) <= 1e-9 {
            near = near.min(libm::fabs(l - r));
        }
    }
    near
}
