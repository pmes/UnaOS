//! Fillet and chamfer: the opened rim (RIM-OPENED, LEDGER SR1752), a round edge between a flat square to an axis and a cylinder about it
//! that something has cut into arcs: a shaft's end after its keyway, a bore's mouth after the same, a cap's rim after its grooves, a
//! boss's foot where a rib stands against it.
//!
//! What a rounding or a chamfer takes off a whole rim is a ring: the corner between the flat, the wall and the blend, turned about the
//! axis. What it adds at a foot is the same ring in the corner's air. So the ring is made whole and taken by THE boolean, off the body on
//! an outside edge, onto it on an inside one: whatever opened the rim cuts the blend along the curves the boolean has, and the body is
//! the one that would have come of rounding first and cutting after.
//!
//! THE RIM, NOT AN ARC. The ring goes all the way round, so every arc of the rim is eased, whichever of them is listed ([`rim_of`]).
//!
//! THE GUARD. The ring's flat and its wall lie in the body's own, so where the corner is as it was they are printed on them and gone.
//! One of them left in the result means that the ring ran on where the corner is not one: inside metal that stands across an outside rim (a
//! fin, a key proud of its shaft), over the air of a pocket cut across a foot. That is refused, [`Refusal::RimBlocked`], with the face
//! that stands in the way. Metal set back behind the flat and the wall (the floor of a groove) is not in the way: it is cut as if the groove
//! had been made last.
//!
//! `RadiusTooLarge`: the wall is whole from the rim no farther than its nearest other edge that does not start at the rim, and a ring turned
//! inward stays off the axis.

use super::*;
use crate::boolean::{difference, union};
use crate::names::EdgeRef;
use geom_core::Arc2;
use sketch_core::{Edge as Seg, EntityId, Loop as Ring2, Profile};

/// A circle: its centre, its axis (the outward normal of the flat it bounds), its radius.
#[derive(Clone, Copy)]
struct Turn {
    o: Vec3,
    n: Vec3,
    r: f64,
}

/// The rim by its geometry and the words of its flat and wall: a boolean mints every Id afresh.
#[derive(Clone)]
pub(super) struct Rim {
    c: Turn,
    of: [Source; 2],
    id: Id,
}

impl Rim {
    pub(super) fn same(&self, m: &Rim, tol: Tol) -> bool {
        self.c.o.dist(m.c.o) <= tol.lin && self.c.n.dot(m.c.n) > 0.0 && libm::fabs(self.c.r - m.c.r) <= tol.lin && self.of == m.of
    }
}

/// A refusal on the working body `w`, its face named on the body `b` a person gave.
pub(super) fn said_of(b: &Brep, w: &Brep, e: Refusal) -> Refusal {
    let Refusal::RimBlocked { edge, by } = e else { return e };
    let here = w.faces.iter().find(|f| f.id == by).and_then(|f| b.faces.iter().find(|g| g.src == f.src && g.surface == f.surface));
    Refusal::RimBlocked { edge, by: here.map_or(by, |f| f.id) }
}

/// The arcs of `b` on `rim`'s circle: (edge, its flat, its wall). Not all need be the rim's ([`mine`]).
fn arcs(b: &Brep, rim: &Turn, tol: Tol) -> Vec<(u32, u32, u32)> {
    let mut uses: Vec<Vec<u32>> = vec![Vec::new(); b.edges.len()];
    for c in &b.coedges {
        uses[c.edge as usize].push(b.loops[c.loop_ as usize].face);
    }
    (0..b.edges.len() as u32).filter_map(|e| {
        let (Curve::Circle { f, r }, &[p, q]) = (&b.edges[e as usize].curve, &uses[e as usize][..]) else { return None };
        if f.o.dist(rim.o) > tol.lin || f.z.cross(rim.n).mag() > tol.ang || libm::fabs(r - rim.r) > tol.lin {
            return None;
        }
        let (p, q) = match (kind_of(b, p), kind_of(b, q)) {
            (SurfaceKind::Plane, SurfaceKind::Cylinder) => (p, q),
            (SurfaceKind::Cylinder, SurfaceKind::Plane) => (q, p),
            _ => return None,
        };
        let out = plane_frame(&b.faces[p as usize])?.z;
        (out.dot(rim.n) > 0.0 && out.cross(rim.n).mag() <= tol.ang).then_some((e, p, q))
    }).collect()
}

/// Whether an arc is of the rim's own flat and wall, each perhaps in several faces: two keyways that end at one height share a circle, not a rim.
fn mine(b: &Brep, rim: &Rim, a: &(u32, u32, u32)) -> bool {
    [a.1, a.2].iter().zip(&rim.of).all(|(&f, s)| b.faces[f as usize].src == *s)
}

/// The rim edge `e` is an arc of, when it is one: a part of a circle between a flat square to its axis and a cylinder about it.
pub(super) fn rim(b: &Brep, e: u32, tol: Tol) -> Option<Rim> {
    let ed = &b.edges[e as usize];
    let Curve::Circle { f, r } = ed.curve else { return None };
    if ed.v[0] == ed.v[1] {
        return None;
    }
    [f.z, -f.z].into_iter().find_map(|n| {
        let c = Turn { o: f.o, n, r };
        let &(_, p, q) = arcs(b, &c, tol).iter().find(|a| a.0 == e)?;
        Some(Rim { c, of: [p, q].map(|f| b.faces[f as usize].src.clone()), id: ed.id })
    })
}

/// Every arc of the rim that edge `id` is an arc of, itself among them; none for an edge that is no part of an opened rim. A rounding or a
/// chamfer of one is of all.
pub fn rim_of(b: &Brep, id: Id, tol: Tol) -> Vec<Id> {
    let Some(Entity::Edge(e)) = b.find(id) else { return Vec::new() };
    rim(b, e, tol).map_or(Vec::new(), |m| arcs(b, &m.c, tol).iter().filter(|a| mine(b, &m, a)).map(|a| b.edges[a.0 as usize].id).collect())
}

/// SEAM-SPLIT-RIM (LEDGER SR1931): every edge of the closed curve that edge `id` is a part of, itself among them, where those of its curve and its own two
/// faces (by their sources) join end to end into the whole turn: a neck's rim on a ball, or on a ring, that the ball's own seam parts. No name
/// tells such pieces apart, and none is wanted: to a person they are one edge. None where a piece is missing (something has cut the rim), or for an
/// edge that is whole.
pub fn turn_of(b: &Brep, id: Id, tol: Tol) -> Vec<Id> {
    let Some(Entity::Edge(e)) = b.find(id) else { return Vec::new() };
    let sides = |e: u32| {
        let mut s: Vec<&Source> = b.coedges.iter().filter(|c| c.edge == e).map(|c| &b.faces[b.loops[c.loop_ as usize].face as usize].src).collect();
        s.sort();
        s
    };
    let on = |a: &crate::topo::Edge, c: &crate::topo::Edge| [a.t0, (a.t0 + a.t1) * 0.5, a.t1].iter().all(|&t| crate::boolean::curve_dist(&c.curve, a.curve.point(t)) <= tol.lin);
    let (mine, of) = (&b.edges[e as usize], sides(e));
    let parts: Vec<u32> = (0..b.edges.len() as u32).filter(|&i| on(&b.edges[i as usize], mine) && on(mine, &b.edges[i as usize]) && sides(i) == of).collect();
    // From its end on, one piece at each corner, back to its start.
    let (mut turn, mut at) = (vec![e], mine.v[1]);
    while at != mine.v[0] {
        let next: Vec<u32> = parts.iter().copied().filter(|p| !turn.contains(p) && b.edges[*p as usize].v.contains(&at)).collect();
        let [n] = next[..] else { return Vec::new() };
        let v = b.edges[n as usize].v;
        at = if v[0] == at { v[1] } else { v[0] };
        turn.push(n);
    }
    if turn.len() < 2 {
        return Vec::new();
    }
    turn.sort_unstable();
    turn.into_iter().map(|e| b.edges[e as usize].id).collect()
}

/// How many pieces a person sees the rim of edge `id` in: its arcs, two that meet end to end (at a seam) counted once; 0 for no opened rim.
pub fn rim_pieces(b: &Brep, id: Id, tol: Tol) -> usize {
    let ends: Vec<u32> = rim_of(b, id, tol).iter().filter_map(|i| b.edges.iter().find(|e| e.id == *i)).flat_map(|e| e.v).collect();
    let met = (0..ends.len()).filter(|&i| ends[..i].contains(&ends[i])).count();
    ends.len() / 2 - met
}

/// The rim eased (module doc).
pub(super) fn opened(b: &Brep, rim: &Rim, kind: Kind, tol: Tol) -> Result<Brep, Refusal> {
    let c = rim.c;
    let at = arcs(b, &c, tol);
    if let Some(a) = at.iter().find(|a| !mine(b, rim, a)) {
        return Err(Refusal::RimBlocked { edge: rim.id, by: b.faces[a.1 as usize].id });
    }
    let &(_, flat, wall) = at.first().ok_or(Refusal::BadRef { what: "fillet rim" })?;
    let Surface::Cylinder { f: wf, .. } = b.faces[wall as usize].surface else { return Err(Refusal::BadRef { what: "fillet rim wall" }) };
    let uv = b.faces[wall as usize].uv.ok_or(Refusal::BadRef { what: "fillet rim wall" })?;
    let v = wf.local(c.o).2;
    // Which way the wall runs from the flat, along its outward normal; and the flat from the wall, along the radius.
    let along = if libm::fabs(uv.v0 - v) < libm::fabs(uv.v1 - v) { wf.z } else { -wf.z }.dot(c.n).signum();
    let boss = if b.faces[wall as usize].reversed { -1.0 } else { 1.0 };
    let (convex, across) = (along < 0.0, boss * along);
    let (op, a, d) = match kind {
        Kind::Fillet { r } => (OpKind::Fillet, r, r),
        Kind::Chamfer { d1, d2 } => (OpKind::Chamfer, d1, d2),
    };
    let mut long = f64::INFINITY;
    for &(_, _, w) in &at {
        long = long.min(crate::trim::whole_from(b, w, v_on(b, w, c.o), tol)?);
    }
    let mut max = long * a / d;
    if across < 0.0 {
        max = max.min(c.r);
    }
    if a > max - tol.lin {
        return Err(Refusal::RadiusTooLarge { edge: rim.id, max });
    }
    // The corner in the half-plane (radius, height over the flat), counter-clockwise.
    let (p, q, s) = (Vec2::new(c.r, 0.0), Vec2::new(c.r + across * a, 0.0), Vec2::new(c.r, along * d));
    let turn = (q - p).cross(s - p) > 0.0;
    let line = |from: Vec2, to: Vec2, k: u32| Seg::Line { from, to, src: EntityId(k) };
    let blend = |from: Vec2, to: Vec2| match kind {
        Kind::Chamfer { .. } => line(from, to, BLEND),
        Kind::Fillet { r } => {
            let m = Vec2::new(q.x, s.y);
            let ang = |x: Vec2| libm::atan2(x.y - m.y, x.x - m.x);
            let start = ang(from);
            Seg::Arc { arc: Arc2 { centre: m, radius: r, start, sweep: libm::remainder(ang(to) - start, TAU) }, src: EntityId(BLEND) }
        }
    };
    let edges = if turn { vec![line(p, q, 0), blend(q, s), line(s, p, 1)] } else { vec![line(p, s, 1), blend(s, q), line(q, p, 0)] };
    let area = match kind {
        Kind::Chamfer { .. } => a * d * 0.5,
        Kind::Fillet { r } => (1.0 - PI * 0.25) * r * r,
    };
    let x = gap(b, &c, &at)?;
    let half = Frame::new(c.o, x.cross(c.n), x)?;
    let ring = crate::build::revolve(&Profile { outer: Ring2 { edges, area }, holes: Vec::new() }, &half, Vec2::ZERO, Vec2::new(0.0, 1.0), TAU, tol)?;
    let mut out = if convex { difference(b, &ring, tol) } else { union(b, &ring, tol) }?;
    let mut key = [b.faces[flat as usize].src.clone(), b.faces[wall as usize].src.clone()];
    key.sort();
    let src = Source::Blend { op, edge: Box::new(EdgeRef { faces: key.clone(), ends: None }) };
    let from = u32::try_from(rim.id.0).map_err(|_| Refusal::BadParam("an Id past u32 in a fillet name"))?;
    for fi in 0..out.faces.len() {
        let Source::Operand { k: 1, of } = &out.faces[fi].src else { continue };
        if !matches!(**of, Source::Swept { entity: EntityId(BLEND), .. }) {
            return Err(Refusal::RimBlocked { edge: rim.id, by: beside(&out, fi as u32, &key).map_or(rim.id, |k| was(b, &out, k)) });
        }
        out.faces[fi].src = src.clone();
        out.faces[fi].name = Name { op, role: Role::Blend, a: from, b: 0 };
    }
    if out.solids.len() != b.solids.len() {
        return Err(Refusal::RadiusTooLarge { edge: rim.id, max: a });
    }
    crate::pattern::unwrap_first(&mut out);
    Ok(out)
}

/// The middle of the gap after the first arc, where the ring's seam stands: no face of the blend is there for it to part.
fn gap(b: &Brep, c: &Turn, at: &[(u32, u32, u32)]) -> Result<Vec3, Refusal> {
    // Each arc's two ends, the one it leaves about `n` first.
    let ends = |e: u32| {
        let e = &b.edges[e as usize];
        let on = matches!(&e.curve, Curve::Circle { f, .. } if f.z.dot(c.n) > 0.0);
        let (p, q) = (e.curve.point(e.t0) - c.o, e.curve.point(e.t1) - c.o);
        if on { (p, q) } else { (q, p) }
    };
    let from = ends(at[0].0).1.normalize()?;
    let side = c.n.cross(from);
    let far = at.iter().map(|a| ends(a.0).0).map(|p| wrap(libm::atan2(p.dot(side), p.dot(from)))).fold(TAU, f64::min) * 0.5;
    Ok(from * libm::cos(far) + side * libm::sin(far))
}

/// The entity the blend is swept from; the flat's and the wall's sides are 0 and 1.
const BLEND: u32 = 2;

fn v_on(b: &Brep, wall: u32, p: Vec3) -> f64 {
    b.faces[wall as usize].surface.frame().local(p).2
}

/// A face of the body itself beside face `fi` of a result: what stands in the ring's way there.
pub(super) fn beside(out: &Brep, fi: u32, rim: &[Source; 2]) -> Option<u32> {
    let mine: Vec<u32> = out.face_loops(fi).flat_map(|l| &out.loops[l as usize].coedges).map(|&c| out.coedges[c as usize].edge).collect();
    // The rim's own flat and wall only when nothing else is.
    let of = |f: u32| if let Source::Operand { k: 0, of } = &out.faces[f as usize].src { Some(rim.contains(of)) } else { None };
    let near = || out.coedges.iter().filter(|c| mine.contains(&c.edge)).map(|c| out.loops[c.loop_ as usize].face).filter(|&f| f != fi);
    near().find(|&f| of(f) == Some(false)).or_else(|| near().find(|&f| of(f) == Some(true)))
}

/// The face of `b` that face `k` of the result is a part of, by its source and surface.
pub(super) fn was(b: &Brep, out: &Brep, k: u32) -> Id {
    let f = &out.faces[k as usize];
    let of = |x: &crate::topo::Face| matches!(&f.src, Source::Operand { k: 0, of } if **of == x.src) && x.surface == f.surface;
    b.faces.iter().find(|x| of(x)).map_or(f.id, |x| x.id)
}
