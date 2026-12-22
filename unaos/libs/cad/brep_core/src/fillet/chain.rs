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
//! turns the other way is a mitre.
//!
//! CHAIN-MITRE (LEDGER SR1690): where two sides meet at any other sharp corner V (the inside corner of a foot, the corners of a block's top,
//! of a pocket's mouth or floor), both rolling cylinders touch F and stand r off it, so their axes meet, over F's trim corner
//! M = V + r (w_a + w_b) / (1 + w_a . w_b), and the two cylinders of one radius meet in the plane that halves the corner: the quarter of an
//! ellipse from M up to V + r w_W on the seam, its short half-axis r, its long one |M - V|. Each blend is a cylinder face that ends on a
//! slope, as a mitred tube's wall does (SR1626). A chamfer's planes meet in the straight line between the same two points.
//! The sides listed need not be the whole loop: an open run's end V keeps the loop's next edge, which must leave square to the side; the
//! end face takes the quarter circle, and that edge gives up r, or grows by it (the foot of a wall that goes on, SR1650).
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
//! the distance from the chain to the nearest vertex of F off the chain; since SR1690, for every chain, the lowest thing in a flat wall (a
//! hole's edge) and half the way between two sides that face each other across F (a slot's), what a mitre leaves of a side, and at a
//! mitre F goes round the outside of the way to F's next edge over |M - V| / r. The last is on the safe side: it is measured all round V.
//!
//! Names: by the chain edge's Id the blend `Role::Blend` b 0, F's trim `Role::Trim` b 1, the wall's b 2; by the
//! junction vertex's Id the meridian `Role::Blend` b 1, F's trim vertex `Role::Trim` b 0, the wall's b 1; at a sharp corner also the
//! patch `Role::Blend` b 0, the next side's meridian b 2 and trim vertex b 2, and F's arc `Role::Trim` b 3, the patch's source
//! `Source::Corner`. A blend's
//! source is `Source::Blend` with the chain edge's reference read on the input.

use super::*;
use crate::classify::outward;

/// One junction of the chain: the vertex, F's direction into F there, the seam edge, and how the chain goes on.
struct Joint {
    v: u32,
    wf: Vec3,
    turn: Turn,
    seam: u32,
}

#[derive(Clone, Copy)]
enum Turn {
    /// The next edge leaves along this one's tangent.
    On,
    /// FOOT-ALL-ROUND (SR1667): the ball rolls round the corner, to the next link's direction into F.
    Round(Vec3),
    /// CHAIN-MITRE (SR1690): the two blends end on the plane that halves the corner; the next link's direction into F.
    Mitre(Vec3),
    /// CHAIN-MITRE (SR1690): the chain starts or ends here: the face it ends on, and that face's edge on F.
    End(u32, u32),
}

/// The co-edges of F's loop the road takes, in the loop's order; `closed` when they are the whole loop.
pub(super) struct Run {
    face: u32,
    pub(super) ces: Vec<u32>,
    closed: bool,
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
pub(super) fn chain_of(b: &Brep, es: &[u32], tol: Tol) -> Option<Run> {
    for l in &b.loops {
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
            return Some(Run { face, ces: l.coedges.clone(), closed: true });
        }
        // FOOT-ALL-ROUND (SR1667): only where the walls stand up from F.
        if chain && !tangent && l.coedges.iter().all(|&ce| rises(b, ce).is_some_and(|h| h > 0.0)) {
            return Some(Run { face, ces: l.coedges.clone(), closed: true });
        }
    }
    None
}

/// How F's co-edge `ce` finds its wall: the wall's own direction from the edge against F's outward normal, +1 where it stands up from F,
/// -1 where it goes down.
fn rises(b: &Brep, ce: u32) -> Option<f64> {
    let c = b.coedges[ce as usize];
    let face = b.loops[c.loop_ as usize].face;
    let p = b.vertices[b.edges[c.edge as usize].v[0] as usize].p;
    let wall = b.coedges.iter().find(|x| x.edge == c.edge && b.loops[x.loop_ as usize].face != face).map(|x| b.loops[x.loop_ as usize].face)?;
    let nw = outward(&b.faces[wall as usize], p).ok()?;
    Some(nw.cross(-dir_at(b, ce, c.reversed)?).dot(plane_frame(&b.faces[face as usize])?.z))
}

/// CHAIN-MITRE (SR1690): the longest run of two or more listed edges one after another in one flat face's loop, each corner between them
/// having no third listed edge, every wall square to the face, and an open run ending square on a flat. `None`: the edge road's.
pub(super) fn run_of(b: &Brep, es: &[u32], tol: Tol) -> Option<Run> {
    let listed = |ce: u32| es.contains(&b.coedges[ce as usize].edge);
    let at = |v: u32| es.iter().filter(|&&e| b.edges[e as usize].v.contains(&v)).count();
    for l in &b.loops {
        let (face, n) = (l.face, l.coedges.len());
        if !matches!(b.faces[face as usize].surface, Surface::Plane { .. }) || n < 3 {
            continue;
        }
        let pair = |k: usize| listed(l.coedges[k % n]) && listed(l.coedges[(k + 1) % n]);
        let Some(first) = (0..n).find(|&k| pair(k)) else { continue };
        let closed = (0..n).all(pair);
        let mut from = first;
        while !closed && pair(from + n - 1) {
            from += n - 1;
        }
        let mut len = 2;
        while !closed && pair(from + len - 1) {
            len += 1;
        }
        let ces: Vec<u32> = (0..if closed { n } else { len }).map(|k| l.coedges[(from + k) % n]).collect();
        let m = ces.len();
        let ends = [b.coedge_ends(ces[0]).0, b.coedge_ends(ces[m - 1]).1];
        let inner = if closed { m } else { m - 1 };
        let same = |a: Option<f64>, c: Option<f64>| a.zip(c).is_some_and(|(a, c)| a * c > 0.0 && libm::fabs(a) >= 1.0 - tol.ang);
        let line = |ce: u32| matches!(b.edges[b.coedges[ce as usize].edge as usize].curve, Curve::Line { .. });
        let fits = (0..inner).all(|k| at(b.coedge_ends(ces[k]).1) == 2)
            && (closed || ends.iter().all(|&v| at(v) == 1))
            && ces.iter().all(|&ce| same(rises(b, ce), rises(b, ces[0])))
            && (0..inner).all(|k| {
                let (x, y) = (dir_at(b, ces[k], true), dir_at(b, ces[(k + 1) % m], false));
                x.zip(y).is_some_and(|(x, y)| x.dot(y) > 0.0 && x.cross(y).magnitude() <= tol.ang) || line(ces[k]) && line(ces[(k + 1) % m])
            });
        if fits {
            return Some(Run { face, ces, closed });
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

/// Fillet or chamfer the run (the module doc).
pub(super) fn fillet_chain(b: &Brep, run: Run, kind: Kind, tol: Tol) -> Result<Brep, Refusal> {
    let Run { face, ces, closed } = run;
    // FILLET-CHAIN-CHAMFER (LEDGER SR1561): a chamfer takes d1 into F and d2 along the walls where a fillet takes r both
    // ways; its blend is a plane per line and a cone frustum per arc, its junctions straight rulings.
    let (df, dw, op, round) = match kind {
        Kind::Fillet { r } => (r, r, OpKind::Fillet, true),
        Kind::Chamfer { d1, d2 } => (d1, d2, OpKind::Chamfer, false),
    };
    let unsupported = |why: &'static str| Refusal::Unsupported(why);
    let fface = &b.faces[face as usize];
    let n = outward(fface, b.vertices[b.edges[b.coedges[ces[0] as usize].edge as usize].v[0] as usize].p)?;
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
    // Junction j is the vertex where link j ends and link j + 1 starts; an open run's start is the last junction, m.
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
        if !closed && k == m - 1 {
            let (seam, turn) = end_at(b, face, ces[k], wall, end_v, wf, round, tol)?;
            seam_room(b, seam, dw, tol)?;
            joints.push(Joint { v: end_v, wf, turn, seam });
            links.push(Link { e: c.edge, rev_f: c.reversed, wall, rev_w, start: if k > 0 { k - 1 } else { m }, end: k, arc });
            break;
        }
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
        let sharp = d.dot(d2) <= 0.0 || d.cross(d2).magnitude() > tol.ang;
        // A round rolls about a corner F goes round the outside of, on walls that stand up; at every other corner the two meet in it.
        let turn = match sharp {
            false => Turn::On,
            true if w.dot(n) > 0.0 && d.cross(d2).dot(n) < 0.0 => Turn::Round(n.cross(d2)),
            true => Turn::Mitre(n.cross(d2)),
        };
        joints.push(Joint { v: end_v, wf, turn, seam });
        links.push(Link { e: c.edge, rev_f: c.reversed, wall, rev_w, start: if k > 0 { k - 1 } else if closed { m - 1 } else { m }, end: k, arc });
    }
    if !closed {
        let v = b.coedge_ends(ces[0]).0;
        let wf = n.cross(dir_at(b, ces[0], false).ok_or(unsupported("fillet chain: an edge with no tangent"))?);
        let (seam, turn) = end_at(b, face, ces[0], links[0].wall, v, wf, round, tol)?;
        seam_room(b, seam, dw, tol)?;
        joints.push(Joint { v, wf, turn, seam });
    }
    let ww = ww.ok_or(Refusal::BadRef { what: "fillet chain" })?;
    // No vertex of F off the chain within r of it.
    let on: Vec<u32> = joints.iter().map(|j| j.v).collect();
    let own: Vec<u32> = joints.iter().filter_map(|j| if let Turn::End(_, a) = j.turn { Some(a) } else { None }).collect();
    // An open run's straight side sees nothing behind it, nor past the flat it ends on: points all on the far side of one of these.
    let unseen = |k: &Link, ps: &[Vec3]| {
        let (p, q) = (b.vertices[joints[k.start].v as usize].p, b.vertices[joints[k.end].v as usize].p);
        let past = |j: usize, o: Vec3, d: Vec3| matches!(joints[j].turn, Turn::End(..)) && ps.iter().all(|x| (*x - o).dot(d) > tol.lin);
        !closed && k.arc.is_none() && (ps.iter().all(|x| (*x - q).dot(joints[k.end].wf) <= tol.lin) || past(k.start, p, p - q) || past(k.end, q, q - p))
    };
    let mut nearest = f64::INFINITY;
    for l in b.face_loops(face) {
        for &ce in &b.loops[l as usize].coedges {
            for &v in &b.edges[b.coedges[ce as usize].edge as usize].v {
                if on.contains(&v) {
                    continue;
                }
                let q = b.vertices[v as usize].p;
                for k in links.iter().filter(|k| !unseen(k, &[q])) {
                    nearest = nearest.min(dist_to(b, k.e, q));
                }
            }
            // FOOT-ALL-ROUND (SR1667): nor a side of F passing the chain, nor a hole beside it, whose vertices all stand farther off.
            let ei = b.coedges[ce as usize].edge;
            if ces.contains(&ce) || own.contains(&ei) {
                continue;
            }
            let ed = &b.edges[ei as usize];
            let ps = ed.v.map(|v| b.vertices[v as usize].p);
            for k in links.iter().filter(|k| !matches!(ed.curve, Curve::Line { .. }) || !unseen(k, &ps)) {
                nearest = nearest.min(apart(b, k.e, b.coedges[ce as usize].edge));
            }
        }
    }
    // CHAIN-MITRE (SR1690): at a mitre F goes round the outside of, its trim's corner stands farther out than df.
    for j in &joints {
        let Turn::Mitre(wn) = j.turn else { continue };
        let far = 1.0 / libm::sqrt((1.0 + j.wf.dot(wn)) * 0.5);
        for &ce in b.face_loops(face).flat_map(|l| &b.loops[l as usize].coedges) {
            let e = b.coedges[ce as usize].edge;
            if !ces.contains(&ce) && !b.edges[e as usize].v.contains(&j.v) {
                nearest = nearest.min(dist_to(b, e, b.vertices[j.v as usize].p) / far);
            }
        }
    }
    if nearest <= df + tol.lin {
        return Err(Refusal::RadiusTooLarge { edge: b.edges[links[0].e as usize].id, max: nearest });
    }

    // What is taken off a flat wall, or put on it, reaches none of its other edges; nor does an open run's end on its face.
    for k in &links {
        let up = b.vertices[b.edges[k.e as usize].v[0] as usize].p.dot(ww);
        if !matches!(b.faces[k.wall as usize].surface, Surface::Plane { .. }) {
            continue;
        }
        let seams = [joints[k.start].seam, joints[k.end].seam, k.e];
        let low = foreign(b, k.wall, &seams, -ww, tol)?.into_iter().map(|p| p.dot(ww) - up).filter(|h| *h > tol.lin).fold(f64::INFINITY, f64::min);
        if low <= dw + tol.lin {
            return Err(Refusal::RadiusTooLarge { edge: b.edges[k.e as usize].id, max: low * df / dw });
        }
    }
    for j in &joints {
        let Turn::End(ef, a) = j.turn else { continue };
        let room = corner_room(b, ef, &[a, j.seam], j.v, j.wf, ww * (dw / df), tol)?;
        if room <= df + tol.lin {
            return Err(Refusal::RadiusTooLarge { edge: b.edges[a as usize].id, max: room });
        }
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
        // At a mitre F is trimmed to where both sides' offsets meet.
        let into = if let Turn::Mitre(wn) = j.turn { (j.wf + wn) * (1.0 / (1.0 + j.wf.dot(wn))) } else { j.wf };
        let (pa, pq) = (vx.p + into * df, vx.p + ww * dw);
        let a = w.add_vertex(nm(Role::Trim, vx.id, 0)?, pa);
        let q = w.add_vertex(nm(Role::Trim, vx.id, 1)?, pq);
        if let (Turn::Mitre(_), true) = (j.turn, round) {
            // The quarter of the ellipse in the halving plane, from F's contact up to the wall's: its long half-axis is the way to the
            // corner of F's trim, its short one r.
            let x = pa - vx.p;
            let (long, c) = (x.magnitude(), pa + ww * df);
            let x = x * (-1.0 / long);
            mer.push(w.add_edge(nm(Role::Blend, vx.id, 1)?, Curve::Ellipse { f: Frame { o: c, x, y: ww, z: x.cross(ww) }, a: long, b: df }, -FRAC_PI_2, 0.0, a, q));
        } else if round {
            let f = Frame::new(vx.p + (j.wf + ww) * df, ww.cross(j.wf), -ww)?;
            mer.push(w.add_edge(nm(Role::Blend, vx.id, 1)?, Curve::Circle { f, r: df }, 0.0, FRAC_PI_2, a, q));
        } else {
            let len = (pq - pa).magnitude();
            mer.push(w.add_edge(nm(Role::Blend, vx.id, 1)?, Curve::Line { o: pa, dir: (pq - pa).normalize()? }, 0.0, len, a, q));
        }
        // FOOT-ALL-ROUND (SR1667): the corner's own patch, and what the next side starts from.
        if let Turn::Round(wn) = j.turn {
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
        // CHAIN-MITRE (SR1690): an open run's end: its face takes the meridian, and that face's edge on F moves to F's trim vertex.
        if let Turn::End(ef, ea) = j.turn {
            let l = lists[ef as usize].iter_mut().find(|l| l.iter().any(|c| c.0 == ea)).ok_or(Refusal::BadRef { what: "fillet chain end loop" })?;
            let k = l.len();
            let i = (0..k).find(|&i| ends_of(&w, l[i]).1 == j.v && ends_of(&w, l[(i + 1) % k]).0 == j.v).ok_or(Refusal::BadRef { what: "fillet chain end" })?;
            let rev = l[i].0 != ea;
            l.insert(i + 1, (*mer.last().ok_or(Refusal::BadRef { what: "fillet chain end" })?, rev));
            moves.push((ea, j.v, a));
        }
        dead_v[j.v as usize] = true;
    }
    // CHAIN-MITRE (SR1690): what a mitre takes off a side leaves some of it.
    for k in &links {
        let (p, q) = (w.vertices[pn[k.start] as usize].p, w.vertices[pf[k.end] as usize].p);
        let (o, u) = (b.vertices[joints[k.start].v as usize].p, b.vertices[joints[k.end].v as usize].p);
        if k.arc.is_none() && [k.start, k.end].iter().any(|&j| matches!(joints[j].turn, Turn::Mitre(_))) {
            let len = u.dist(o);
            let left = (q - p).dot((u - o) * (1.0 / len));
            if left <= tol.lin {
                return Err(Refusal::RadiusTooLarge { edge: b.edges[k.e as usize].id, max: df * len / (len - left) });
            }
        }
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
        // A mitred side's trim is longer or shorter than the side.
        let mitred = [k.start, k.end].iter().any(|&j| matches!(joints[j].turn, Turn::Mitre(_)));
        let (t0, t1) = match &ft_curve {
            Curve::Line { o, dir } if mitred => ((w.vertices[f0 as usize].p - *o).dot(*dir), (w.vertices[f1 as usize].p - *o).dot(*dir)),
            _ => (e.t0, e.t1),
        };
        let ft = w.add_edge(nm(Role::Trim, e.id, 1)?, ft_curve, t0, t1, f0, f1);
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
        let uv = match surface {
            // A mitred blend's box holds its four corners.
            Surface::Cylinder { f, .. } if mitred => {
                let z = [pn[k.start], pf[k.end], pw[k.start], pw[k.end]].map(|v| f.local(w.vertices[v as usize].p).2);
                UvBox { v0: z.iter().copied().fold(f64::INFINITY, f64::min), v1: z.iter().copied().fold(f64::NEG_INFINITY, f64::max), ..uv }
            }
            _ => uv,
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
    // Sides that face each other across F, a slot's: their trims stay apart.
    let fr = plane_frame(fface).ok_or(Refusal::BadRef { what: "fillet face" })?;
    let new: Vec<(u32, bool)> = lists[face as usize].iter().flatten().copied().filter(|c| c.0 as usize >= ne0).collect();
    for (i, x) in new.iter().enumerate() {
        for y in &new[i + 1..] {
            let ((a, c), (d, e)) = (ends_of(&w, *x), ends_of(&w, *y));
            if a == e || c == d {
                continue;
            }
            let seg = |c: &(u32, bool)| {
                let e = &w.edges[c.0 as usize];
                crate::classify::seg2(&fr, &e.curve, e.t0, e.t1)
            };
            if crate::sweep::touch(&seg(x)?, &seg(y)?, tol)? {
                let far = |i: usize, j: usize| links[i].start != links[j].end && links[i].end != links[j].start;
                let near = (0..m).flat_map(|i| (i + 1..m).map(move |j| (i, j))).filter(|&(i, j)| far(i, j)).map(|(i, j)| apart(b, links[i].e, links[j].e)).fold(2.0 * df, f64::min);
                return Err(Refusal::RadiusTooLarge { edge: b.edges[links[0].e as usize].id, max: near * 0.5 });
            }
        }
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

/// CHAIN-MITRE (SR1690): where an open run ends at `v` of its last side `ce`: the wall's seam there, the flat it ends on and that flat's edge on F,
/// which must leave V square to the side (either way: back along the foot of a wall that goes on, or out along F's own side).
#[allow(clippy::too_many_arguments)]
fn end_at(b: &Brep, face: u32, ce: u32, wall: u32, v: u32, wf: Vec3, round: bool, tol: Tol) -> Result<(u32, Turn), Refusal> {
    let bad = Refusal::CornerNotBlended { vertex: b.vertices[v as usize].id, reason: "partial" };
    let e = b.coedges[ce as usize].edge;
    let mut at: Vec<u32> = (0..b.edges.len() as u32).filter(|&x| x != e && b.edges[x as usize].v.contains(&v)).collect();
    let on = |x: u32| b.coedges.iter().filter(move |c| c.edge == x).map(|c| b.loops[c.loop_ as usize].face);
    if at.len() != 2 {
        return Err(bad);
    }
    if !on(at[0]).any(|f| f == face) {
        at.reverse();
    }
    let (a, seam) = (at[0], at[1]);
    let (Some(ef), true, true) = (on(a).find(|&f| f != face), on(a).any(|f| f == face), on(seam).any(|f| f == wall)) else { return Err(bad) };
    let x = &b.edges[a as usize];
    let (Curve::Line { dir, .. }, true, Some(fr)) = (&x.curve, on(seam).any(|f| f == ef), plane_frame(&b.faces[ef as usize])) else { return Err(bad) };
    if dir.cross(wf).magnitude() > tol.ang || round && fr.z.dot(wf).abs() > tol.ang {
        return Err(bad);
    }
    Ok((seam, Turn::End(ef, a)))
}

/// A wall's seam is a line longer than what is taken off it.
fn seam_room(b: &Brep, seam: u32, dw: f64, tol: Tol) -> Result<(), Refusal> {
    let x = &b.edges[seam as usize];
    if !matches!(x.curve, Curve::Line { .. }) {
        return Err(Refusal::Unsupported("fillet chain: a seam that is not a line along the normal"));
    }
    if x.t1 - x.t0 <= dw + tol.lin {
        return Err(Refusal::RadiusTooLarge { edge: x.id, max: x.t1 - x.t0 });
    }
    Ok(())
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
